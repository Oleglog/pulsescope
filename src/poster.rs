use crate::render::{blend_px, pack_px, sd_round_rect};
use crate::theme::{lerp_rgb, rgb, CustomColors, Palette};
use crate::track_intel::TimelineSnapshot;
use image::{ImageFormat, RgbaImage};
use std::env;
use std::f32::consts::{PI, TAU};
use std::ffi::c_void;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::ptr;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GetDC,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows_sys::Win32::Foundation::{GlobalFree, RECT};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

pub const POSTER_W: usize = 960;
pub const POSTER_H: usize = 1200;

pub struct PosterSpec {
    pub artist: String,
    pub title: String,
    pub genre: String,
    pub bpm: Option<f32>,
    pub peak_db: Option<f32>,
    pub duration_ms: u64,
    pub cover: CustomColors,
    pub palette: Palette,
    pub timeline: TimelineSnapshot,
}

pub fn posters_dir() -> PathBuf {
    if let Some(appdata) = env::var_os("APPDATA") {
        PathBuf::from(appdata).join("pulsescope").join("posters")
    } else {
        PathBuf::from("posters")
    }
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').replace(' ', "_");
    if trimmed.is_empty() {
        "pulsescope_track".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn sample_grad(cover: CustomColors, t: f32) -> (u8, u8, u8) {
    let k = t.clamp(0.0, 1.0);
    if k < 0.5 {
        lerp_rgb(cover.stop_a, cover.stop_b, k * 2.0)
    } else {
        lerp_rgb(cover.stop_b, cover.stop_c, (k - 0.5) * 2.0)
    }
}

fn format_duration(ms: u64) -> String {
    let sec = ms / 1000;
    format!("{}:{:02}", sec / 60, sec % 60)
}

fn is_mono_color(c: (u8, u8, u8)) -> bool {
    let hi = c.0.max(c.1).max(c.2) as i32;
    let lo = c.0.min(c.1).min(c.2) as i32;
    (hi - lo) <= 24
}

fn is_mono_poster(cover: CustomColors) -> bool {
    is_mono_color(cover.stop_a) && is_mono_color(cover.stop_b) && is_mono_color(cover.stop_c)
}

/// Pure CPU artwork rendering for the generative vinyl soundprint poster.
pub fn render_poster_canvas(spec: &PosterSpec) -> Vec<u32> {
    let w = POSTER_W;
    let h = POSTER_H;
    let mut buf = vec![pack_px(10, 12, 18); w * h];

    let mono_poster = is_mono_poster(spec.cover);
    let bg_top = if mono_poster {
        (9, 9, 11)
    } else {
        lerp_rgb((9, 10, 15), spec.cover.stop_a, 0.14)
    };
    let bg_bot = if mono_poster {
        (9, 9, 11)
    } else {
        lerp_rgb((6, 7, 11), spec.cover.stop_c, 0.10)
    };
    let cx = w as f32 * 0.5;
    let disc_cy = 486.0f32;
    let max_glow_r = 460.0f32;

    for y in 0..h {
        let vy = y as f32 / h as f32;
        let base_row = lerp_rgb(bg_top, bg_bot, vy);
        let dy = y as f32 - disc_cy;
        let row = y * w;
        for x in 0..w {
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let halo = (1.0 - (dist / max_glow_r).clamp(0.0, 1.0)).powf(2.2) * 0.34;
            let angle_t = (dy.atan2(dx) / TAU + 0.5).rem_euclid(1.0);
            let glow_col = sample_grad(spec.cover, angle_t);
            let c = lerp_rgb(base_row, glow_col, halo);
            buf[row + x] = pack_px(c.0, c.1, c.2);
        }
    }

    // Crisp outer editorial frame
    let frame_col = lerp_rgb(spec.palette.border, spec.cover.stop_b, 0.32);
    for y in 36..(h - 36) {
        for x in 36..(w - 36) {
            let d = sd_round_rect(
                x as f32 + 0.5,
                y as f32 + 0.5,
                cx,
                h as f32 * 0.5,
                w as f32 * 0.5 - 38.0,
                h as f32 * 0.5 - 38.0,
                28.0,
            );
            if d.abs() < 1.15 {
                blend_px(&mut buf, w, h, x as i32, y as i32, frame_col, (1.0 - d.abs() / 1.15) * 0.72);
            }
        }
    }

    // Generative soundprint vinyl disc
    let outer_r = 342.0f32;
    let label_r = 108.0f32;
    let hole_r = 16.0f32;
    let bin_len = spec.timeline.bins.len();

    let disc_y0 = (disc_cy - outer_r - 70.0).max(0.0) as usize;
    let disc_y1 = (disc_cy + outer_r + 70.0).min(h as f32 - 1.0) as usize;
    let disc_x0 = (cx - outer_r - 70.0).max(0.0) as usize;
    let disc_x1 = (cx + outer_r + 70.0).min(w as f32 - 1.0) as usize;

    for y in disc_y0..=disc_y1 {
        let dy = y as f32 + 0.5 - disc_cy;
        for x in disc_x0..=disc_x1 {
            let dx = x as f32 + 0.5 - cx;
            let r = (dx * dx + dy * dy).sqrt();
            if r > outer_r + 6.0 {
                continue;
            }
            let ang = dy.atan2(dx) + PI * 0.5;
            let t = (ang / TAU).rem_euclid(1.0);

            if r <= hole_r {
                blend_px(&mut buf, w, h, x as i32, y as i32, (8, 9, 14), 1.0);
                continue;
            }
            if r <= label_r {
                let lr = (r - hole_r) / (label_r - hole_r);
                let shaded = if mono_poster {
                    lerp_rgb((244, 244, 245), (218, 218, 224), lr * 0.65)
                } else {
                    let col = sample_grad(spec.cover, (t * 0.75 + lr * 0.25).rem_euclid(1.0));
                    lerp_rgb((16, 18, 28), col, 0.78 - lr * 0.22)
                };
                blend_px(&mut buf, w, h, x as i32, y as i32, shaded, 0.98);
                if (r - label_r).abs() < 1.5 {
                    blend_px(&mut buf, w, h, x as i32, y as i32, (250, 252, 255), 0.7);
                }
                continue;
            }

            // Vinyl body with subtle energy-modulated grooves
            let e = if bin_len > 0 {
                let idx = ((t * (bin_len - 1) as f32).round() as usize).min(bin_len - 1);
                spec.timeline.bins[idx].0 as f32 / 255.0
            } else {
                0.35 + 0.25 * (t * TAU * 7.0).sin().abs()
            };
            let groove_freq = (r - label_r) * (0.62 + e * 0.28);
            let groove = (groove_freq.sin() * 0.5 + 0.5).powf(5.0);
            let sheen = ((ang * 2.0 - 0.8).cos().abs()).powf(6.0) * 0.14;
            let groove_col = lerp_rgb((18, 20, 28), sample_grad(spec.cover, t), 0.16 + e * 0.42);
            let mut base = lerp_rgb((11, 13, 19), groove_col, groove * (0.35 + e * 0.55));
            base = lerp_rgb(base, (240, 245, 255), sheen);
            let edge_aa = (outer_r + 1.0 - r).clamp(0.0, 1.0);
            blend_px(&mut buf, w, h, x as i32, y as i32, base, edge_aa * 0.96);

            if (r - outer_r).abs() < 1.5 {
                let rim = sample_grad(spec.cover, t);
                blend_px(&mut buf, w, h, x as i32, y as i32, rim, 0.72);
            }
        }
    }

    // Chorus halo arcs around the vinyl disc
    let dur = spec.timeline.duration_ms.max(1) as f32;
    let chorus_r = outer_r + 14.0;
    for &(s, e) in &spec.timeline.chorus_spans {
        let t0 = (s as f32 / dur).clamp(0.0, 1.0);
        let t1 = (e as f32 / dur).clamp(t0, 1.0);
        let steps = ((t1 - t0) * 720.0).ceil().max(8.0) as usize;
        for i in 0..=steps {
            let t = t0 + (t1 - t0) * (i as f32 / steps as f32);
            let ang = t * TAU - PI * 0.5;
            let px = cx + ang.cos() * chorus_r;
            let py = disc_cy + ang.sin() * chorus_r;
            let col = sample_grad(spec.cover, t);
            for oy in -2i32..=2 {
                for ox in -2i32..=2 {
                    let d = ((ox * ox + oy * oy) as f32).sqrt();
                    if d <= 2.2 {
                        blend_px(
                            &mut buf,
                            w,
                            h,
                            px.round() as i32 + ox,
                            py.round() as i32 + oy,
                            col,
                            (1.0 - d / 2.4) * 0.85,
                        );
                    }
                }
            }
        }
    }

    // Radial soundprint waveform ring + glowing drop spikes
    let ring_base = outer_r + 24.0;
    let spike_count = 180usize;
    for i in 0..spike_count {
        let t = i as f32 / spike_count as f32;
        let (e, d) = if bin_len > 0 {
            let idx = ((t * (bin_len - 1) as f32).round() as usize).min(bin_len - 1);
            let b = spec.timeline.bins[idx];
            (b.0 as f32 / 255.0, b.1 as f32 / 255.0)
        } else {
            let wv = 0.25 + 0.35 * (t * TAU * 6.0).sin().abs();
            (wv, wv * 0.5)
        };
        let len = 8.0 + e * 32.0 + d * 18.0;
        let ang = t * TAU - PI * 0.5;
        let col = sample_grad(spec.cover, t);
        let steps = len.ceil() as usize;
        for s in 0..=steps {
            let rr = ring_base + s as f32;
            let px = (cx + ang.cos() * rr).round() as i32;
            let py = (disc_cy + ang.sin() * rr).round() as i32;
            let fade = 1.0 - (s as f32 / len.max(1.0)) * 0.35;
            blend_px(&mut buf, w, h, px, py, col, fade * 0.72);
            blend_px(&mut buf, w, h, px + 1, py, col, fade * 0.35);
        }
    }

    for &dm in &spec.timeline.drop_markers_ms {
        let t = (dm as f32 / dur).clamp(0.0, 1.0);
        let ang = t * TAU - PI * 0.5;
        let col = lerp_rgb(spec.cover.stop_c, (255, 255, 255), 0.55);
        for s in 0..64 {
            let rr = ring_base - 8.0 + s as f32;
            let px = (cx + ang.cos() * rr).round() as i32;
            let py = (disc_cy + ang.sin() * rr).round() as i32;
            let a = (1.0 - s as f32 / 64.0).powf(0.8);
            blend_px(&mut buf, w, h, px, py, col, a * 0.96);
            blend_px(&mut buf, w, h, px + 1, py, col, a * 0.65);
            blend_px(&mut buf, w, h, px, py + 1, col, a * 0.65);
        }
    }

    // Bottom seismograph ribbon
    let bar_l = 84usize;
    let bar_r = w - 84;
    let bar_w = bar_r - bar_l;
    let bar_cy = 918.0f32;
    let max_half = 42.0f32;
    for x in bar_l..bar_r {
        let t = (x - bar_l) as f32 / bar_w.max(1) as f32;
        let e = if bin_len > 0 {
            let idx = ((t * (bin_len - 1) as f32).round() as usize).min(bin_len - 1);
            (spec.timeline.bins[idx].0 as f32 / 255.0).max(0.06)
        } else {
            0.18 + 0.38 * (t * PI * 9.0).sin().abs()
        };
        if (x - bar_l) % 4 < 2 {
            let half = (e * max_half).round() as i32;
            let col = sample_grad(spec.cover, t);
            for dy in -half..=half {
                let u = 1.0 - (dy.abs() as f32 / max_half.max(1.0));
                blend_px(
                    &mut buf,
                    w,
                    h,
                    x as i32,
                    bar_cy as i32 + dy,
                    col,
                    0.42 + u * 0.50,
                );
            }
        }
    }

    buf
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn make_font(px: i32, weight: i32) -> HFONT {
    let face = to_wide("Segoe UI Variable Text");
    CreateFontW(
        -px,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_DONTCARE) as u32,
        face.as_ptr(),
    )
}

unsafe fn draw_gdi_line(dc: HDC, font: HFONT, text: &str, rc: RECT, col: (u8, u8, u8), flags: u32) {
    let old = SelectObject(dc, font);
    SetTextColor(dc, rgb(col));
    let mut r = rc;
    let w = to_wide(text);
    DrawTextW(
        dc,
        w.as_ptr(),
        -1,
        &mut r,
        flags | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, old);
}

fn render_poster_with_text(spec: &PosterSpec) -> Vec<u32> {
    let mut pixels = render_poster_canvas(spec);
    let mono_poster = is_mono_poster(spec.cover);
    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        if screen_dc.is_null() {
            return pixels;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: POSTER_W as i32,
                biHeight: -(POSTER_H as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            bmiColors: [std::mem::zeroed()],
        };
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        let dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0);
        if !bmp.is_null() && !bits_ptr.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            let dib = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, POSTER_W * POSTER_H);
            dib.copy_from_slice(&pixels);

            SetBkMode(dc, TRANSPARENT as i32);
            let f_stamp = make_font(16, FW_SEMIBOLD as i32);
            let f_title = make_font(44, FW_BOLD as i32);
            let f_artist = make_font(26, FW_SEMIBOLD as i32);
            let f_meta = make_font(18, FW_NORMAL as i32);

            let title = if spec.title.trim().is_empty() {
                "Untitled Track"
            } else {
                spec.title.trim()
            };
            let artist = if spec.artist.trim().is_empty() {
                "PulseScope Session"
            } else {
                spec.artist.trim()
            };
            let muted = if mono_poster {
                (180, 180, 188)
            } else {
                lerp_rgb((170, 178, 198), spec.cover.stop_b, 0.28)
            };
            let bright = (244, 244, 245);

            draw_gdi_line(
                dc,
                f_stamp,
                "PULSESCOPE  ·  TRACK SOUNDPRINT",
                RECT { left: 84, top: 64, right: POSTER_W as i32 - 84, bottom: 98 },
                muted,
                DT_CENTER,
            );
            draw_gdi_line(
                dc,
                f_title,
                title,
                RECT { left: 84, top: 978, right: POSTER_W as i32 - 84, bottom: 1036 },
                bright,
                DT_CENTER,
            );
            draw_gdi_line(
                dc,
                f_artist,
                artist,
                RECT { left: 84, top: 1038, right: POSTER_W as i32 - 84, bottom: 1076 },
                spec.cover.stop_b,
                DT_CENTER,
            );

            let bpm_txt = spec
                .bpm
                .map(|b| format!("{:.0} BPM", b))
                .unwrap_or_else(|| "-- BPM".to_string());
            let dur_txt = if spec.duration_ms > 0 {
                format_duration(spec.duration_ms)
            } else {
                "--:--".to_string()
            };
            let drops_txt = format!("{} DROPS", spec.timeline.drop_markers_ms.len());
            let peak_txt = spec
                .peak_db
                .map(|d| format!("{:.1} dB", d))
                .unwrap_or_else(|| "-- dB".to_string());

            draw_gdi_line(
                dc,
                f_meta,
                &format!("{bpm_txt}  ·  {dur_txt}  ·  {drops_txt}  ·  {peak_txt}"),
                RECT { left: 84, top: 1096, right: POSTER_W as i32 - 84, bottom: 1130 },
                muted,
                DT_LEFT,
            );
            if !spec.genre.trim().is_empty() {
                draw_gdi_line(
                    dc,
                    f_meta,
                    &spec.genre.to_uppercase(),
                    RECT { left: 84, top: 1096, right: POSTER_W as i32 - 84, bottom: 1130 },
                    spec.cover.stop_c,
                    DT_RIGHT,
                );
            }

            for px in dib.iter_mut() {
                *px |= 0xFF00_0000;
            }
            pixels.copy_from_slice(dib);

            for f in [f_stamp, f_title, f_artist, f_meta] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
    pixels
}

fn bgra_to_rgba(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for &px in pixels {
        out.push(((px >> 16) & 0xFF) as u8);
        out.push(((px >> 8) & 0xFF) as u8);
        out.push((px & 0xFF) as u8);
        out.push(255);
    }
    out
}

fn copy_bgra_dib_to_clipboard(pixels: &[u32], w: usize, h: usize) -> bool {
    const CF_DIB: u32 = 8;
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let row_bytes = w * 4;
    let total = hdr_size + row_bytes * h;

    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return false;
        }
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(hmem) as *mut u8;
        if dst.is_null() {
            let _ = GlobalFree(hmem);
            CloseClipboard();
            return false;
        }

        let header = BITMAPINFOHEADER {
            biSize: hdr_size as u32,
            biWidth: w as i32,
            biHeight: h as i32, // bottom-up for universal app paste compatibility
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: (row_bytes * h) as u32,
            ..std::mem::zeroed()
        };
        ptr::copy_nonoverlapping(&header as *const BITMAPINFOHEADER as *const u8, dst, hdr_size);

        let body = dst.add(hdr_size) as *mut u32;
        for y in 0..h {
            let src_row = &pixels[(h - 1 - y) * w..(h - y) * w];
            let dst_row = body.add(y * w);
            ptr::copy_nonoverlapping(src_row.as_ptr(), dst_row, w);
        }

        let _ = GlobalUnlock(hmem);
        let placed = SetClipboardData(CF_DIB, hmem);
        CloseClipboard();
        if placed.is_null() {
            let _ = GlobalFree(hmem);
            return false;
        }
        true
    }
}

pub fn generate_and_export_poster(spec: &PosterSpec) -> io::Result<(PathBuf, bool)> {
    let dir = posters_dir();
    fs::create_dir_all(&dir)?;
    let name = sanitize_filename(&format!("{} - {}", spec.artist, spec.title));
    let out_path = dir.join(format!("{name}.png"));

    let bgra = render_poster_with_text(spec);
    let rgba = bgra_to_rgba(&bgra);
    let img = RgbaImage::from_raw(POSTER_W as u32, POSTER_H as u32, rgba)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid poster buffer"))?;
    img.save_with_format(&out_path, ImageFormat::Png)
        .map_err(|e| io::Error::other(e.to_string()))?;

    let copied = copy_bgra_dib_to_clipboard(&bgra, POSTER_W, POSTER_H);
    Ok((out_path, copied))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poster_canvas_renders_vinyl_and_encodes_png() {
        let timeline = TimelineSnapshot {
            track_key: "dj||test".to_string(),
            duration_ms: 180_000,
            bins: (0..180)
                .map(|i| {
                    let e = if (60..90).contains(&i) { 230 } else { 90 };
                    let d = if i == 60 { 255 } else { 70 };
                    (e, d)
                })
                .collect(),
            drop_markers_ms: vec![60_000, 120_000],
            chorus_spans: vec![(60_000, 90_000)],
            instrumental_gaps: vec![],
        };
        let cover = CustomColors::default();
        let pal = crate::theme::PaletteKind::Aurora.colors_with_custom(cover);
        let spec = PosterSpec {
            artist: "Test Artist".to_string(),
            title: "Midnight Signal".to_string(),
            genre: "electronic".to_string(),
            bpm: Some(128.0),
            peak_db: Some(-6.2),
            duration_ms: 180_000,
            cover,
            palette: pal,
            timeline,
        };
        let buf = render_poster_canvas(&spec);
        assert_eq!(buf.len(), POSTER_W * POSTER_H);
        let center_px = buf[486 * POSTER_W + POSTER_W / 2];
        let rim_px = buf[486 * POSTER_W + POSTER_W / 2 + 240];
        assert_ne!(center_px, rim_px);

        let rgba = bgra_to_rgba(&buf);
        let img = RgbaImage::from_raw(POSTER_W as u32, POSTER_H as u32, rgba).unwrap();
        let path = env::temp_dir().join(format!("pulsescope_poster_{}.png", std::process::id()));
        img.save_with_format(&path, ImageFormat::Png).unwrap();
        let size = fs::metadata(&path).unwrap().len();
        let _ = fs::remove_file(&path);
        assert!(size > 10_000);
    }
}
