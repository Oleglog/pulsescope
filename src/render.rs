use crate::dsp::NUM_BANDS;
use crate::theme::{Palette, PaletteKind, VizMode};
use std::f32::consts::PI;

pub struct FrameView<'a> {
    pub bands: &'a [f32; NUM_BANDS],
    pub peaks: &'a [f32; NUM_BANDS],
    pub bass: f32,
    pub mode: VizMode,
    pub palette: PaletteKind,
    pub phase: f32,
    pub dpi: i32,
}

#[inline]
fn pack_px(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
fn blend_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
    if x < 0 || y < 0 || alpha <= 0.002 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= w || uy >= h {
        return;
    }
    let idx = uy * w + ux;
    let dst = buf[idx];
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let nr = (dr * inv + color.0 as f32 * a).round() as u8;
    let ng = (dg * inv + color.1 as f32 * a).round() as u8;
    let nb = (db * inv + color.2 as f32 * a).round() as u8;
    buf[idx] = pack_px(nr, ng, nb);
}

#[inline]
fn add_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
    if x < 0 || y < 0 || alpha <= 0.002 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= w || uy >= h {
        return;
    }
    let idx = uy * w + ux;
    let dst = buf[idx];
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let a = alpha.clamp(0.0, 1.0);
    let nr = (dr + color.0 as f32 * a).min(255.0).round() as u8;
    let ng = (dg + color.1 as f32 * a).min(255.0).round() as u8;
    let nb = (db + color.2 as f32 * a).min(255.0).round() as u8;
    buf[idx] = pack_px(nr, ng, nb);
}

#[inline]
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> (f32, f32) {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-5);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    ((dx * dx + dy * dy).sqrt(), h)
}

#[inline]
fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn draw_ambient_glow(buf: &mut [u32], w: usize, h: usize, pal: Palette, bass: f32, phase: f32) {
    let bg_px = pack_px(pal.bg.0, pal.bg.1, pal.bg.2);
    buf.fill(bg_px);

    let cx = w as f32 * (0.5 + 0.08 * (phase * 0.35).sin());
    let cy = h as f32 * 0.72;
    let max_r = (w as f32 * 0.62).max(100.0);
    let strength = (0.14 + bass * 0.24).clamp(0.0, 0.42);
    let glow_r = pal.glow.0 as f32;
    let glow_g = pal.glow.1 as f32;
    let glow_b = pal.glow.2 as f32;
    let inv_r2 = 1.0 / (max_r * max_r);

    for y in 0..h {
        let dy = y as f32 - cy;
        let dy2 = dy * dy;
        let row = y * w;
        for x in 0..w {
            let dx = x as f32 - cx;
            let d2 = (dx * dx + dy2) * inv_r2;
            if d2 < 1.0 {
                let falloff = (1.0 - d2) * (1.0 - d2) * strength;
                let idx = row + x;
                let r = (pal.bg.0 as f32 + glow_r * falloff).min(255.0) as u8;
                let g = (pal.bg.1 as f32 + glow_g * falloff).min(255.0) as u8;
                let b = (pal.bg.2 as f32 + glow_b * falloff).min(255.0) as u8;
                buf[idx] = pack_px(r, g, b);
            }
        }
    }
}

fn draw_bars(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32) {
    let pad_x = 22.0 * scale_f;
    let pad_top = 38.0 * scale_f;
    let pad_bottom = 30.0 * scale_f;
    let area_w = (w as f32 - pad_x * 2.0).max(20.0);
    let area_h = (h as f32 - pad_top - pad_bottom).max(20.0);
    let base_y = h as f32 - pad_bottom;

    let slot_w = area_w / NUM_BANDS as f32;
    let gap = (slot_w * 0.28).max(1.2);
    let bar_w = (slot_w - gap).max(2.0);
    let hw = bar_w * 0.5;
    let radius = hw.min(5.0 * scale_f).max(1.2);
    let cap_h = (3.0 * scale_f).max(2.0);
    let refl_max = 18.0 * scale_f;

    for b in 0..NUM_BANDS {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let cx = pad_x + (b as f32 + 0.5) * slot_w;
        let bar_h = (view.bands[b] * area_h).max(4.0 * scale_f);
        let hh = bar_h * 0.5;
        let cy = base_y - hh;
        let y_top = base_y - bar_h;

        let x0 = (cx - hw - 1.5).floor() as i32;
        let x1 = (cx + hw + 1.5).ceil() as i32;
        let y0 = (y_top - 1.5).floor() as i32;
        let y1 = (base_y + 1.5).ceil() as i32;

        for py in y0..=y1 {
            let fy = py as f32 + 0.5;
            let v = ((base_y - fy) / area_h).clamp(0.0, 1.0);
            let col = view.palette.sample_color(t, v, view.phase);
            for px in x0..=x1 {
                let d = sd_round_rect(px as f32 + 0.5, fy, cx, cy, hw, hh, radius);
                if d < 1.0 {
                    let cov = (0.75 - d).clamp(0.0, 1.0);
                    blend_px(buf, w, h, px, py, col, cov);
                }
            }
        }

        let refl_h = (bar_h * 0.28).min(refl_max);
        let ry0 = base_y.ceil() as i32;
        let ry1 = (base_y + refl_h).ceil() as i32;
        let refl_col = view.palette.sample_color(t, 0.25, view.phase);
        for py in ry0..=ry1 {
            let dy = py as f32 + 0.5 - base_y;
            if dy < 0.0 || dy > refl_h {
                continue;
            }
            let alpha = (1.0 - dy / refl_h).powf(1.8) * 0.24;
            for px in x0..=x1 {
                let dx = (px as f32 + 0.5 - cx).abs();
                if dx <= hw + 0.6 {
                    let edge = (hw + 0.6 - dx).clamp(0.0, 1.0);
                    add_px(buf, w, h, px, py, refl_col, alpha * edge);
                }
            }
        }

        let peak_y = (base_y - view.peaks[b] * area_h - cap_h - 3.0 * scale_f).max(pad_top - cap_h);
        if view.peaks[b] > 0.06 && peak_y + cap_h < y_top + 0.5 {
            let pc_y = peak_y + cap_h * 0.5;
            let peak_col = view.palette.sample_color(t, 0.95, view.phase);
            let py0 = (peak_y - 3.0).floor() as i32;
            let py1 = (peak_y + cap_h + 3.0).ceil() as i32;
            for py in py0..=py1 {
                for px in (x0 - 1)..=(x1 + 1) {
                    let d = sd_round_rect(
                        px as f32 + 0.5,
                        py as f32 + 0.5,
                        cx,
                        pc_y,
                        hw,
                        cap_h * 0.5,
                        (cap_h * 0.5).max(1.0),
                    );
                    if d < 0.8 {
                        blend_px(buf, w, h, px, py, peak_col, (0.8 - d).clamp(0.0, 1.0) * 0.95);
                    } else if d < 3.2 {
                        add_px(buf, w, h, px, py, peak_col, (1.0 - d / 3.2) * 0.22);
                    }
                }
            }
        }
    }
}

fn draw_mirror(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32) {
    let pad_x = 22.0 * scale_f;
    let pad_y = 36.0 * scale_f;
    let center_y = h as f32 * 0.52;
    let half_h = (h as f32 * 0.5 - pad_y).max(18.0);
    let area_w = (w as f32 - pad_x * 2.0).max(20.0);

    let mut sym = [0.0f32; NUM_BANDS];
    for (i, slot) in sym.iter_mut().enumerate() {
        let src = if i < NUM_BANDS / 2 {
            NUM_BANDS / 2 - 1 - i
        } else {
            i - NUM_BANDS / 2
        };
        *slot = view.bands[src.min(NUM_BANDS - 1)];
    }

    let x_start = pad_x.floor() as usize;
    let x_end = (pad_x + area_w).ceil().min(w as f32) as usize;

    for x in x_start..x_end {
        let t = ((x as f32 - pad_x) / area_w).clamp(0.0, 1.0);
        let fidx = t * (NUM_BANDS - 1) as f32;
        let i1 = fidx.floor() as usize;
        let frac = fidx - i1 as f32;
        let i0 = i1.saturating_sub(1);
        let i2 = (i1 + 1).min(NUM_BANDS - 1);
        let i3 = (i1 + 2).min(NUM_BANDS - 1);
        let amp = catmull_rom(sym[i0], sym[i1], sym[i2], sym[i3], frac).clamp(0.02, 1.0);
        let span = (amp * half_h).max(2.5 * scale_f);

        let y_top = (center_y - span - 4.0).max(0.0) as i32;
        let y_bot = (center_y + span + 4.0).min(h as f32 - 1.0) as i32;
        for y in y_top..=y_bot {
            let dy = (y as f32 + 0.5 - center_y).abs();
            let v = (dy / half_h).clamp(0.0, 1.0);
            let col = view.palette.sample_color(t, 0.25 + v * 0.75, view.phase);

            if dy <= span {
                let inner_alpha = 0.28 + (dy / span).powf(1.5) * 0.42;
                blend_px(buf, w, h, x as i32, y, col, inner_alpha);
            }

            let edge_dist = (dy - span).abs();
            if edge_dist < 1.8 {
                let bright = view.palette.sample_color(t, 0.96, view.phase);
                blend_px(buf, w, h, x as i32, y, bright, (1.0 - edge_dist / 1.8) * 0.92);
            } else if edge_dist < 5.0 {
                add_px(buf, w, h, x as i32, y, col, (1.0 - edge_dist / 5.0) * 0.22);
            }
        }
    }

    let cy_i = center_y.round() as i32;
    let axis_col = view.palette.colors().border;
    for x in x_start..x_end {
        blend_px(buf, w, h, x as i32, cy_i, axis_col, 0.45);
    }
}

fn draw_radial(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32) {
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.53;
    let min_dim = (w.min(h)) as f32;
    let base_r = min_dim * 0.23 + view.bass * 10.0 * scale_f;
    let max_len = min_dim * 0.22;
    let pal = view.palette.colors();

    let outer_halo = base_r + 14.0 * scale_f;
    let hx0 = (cx - outer_halo).floor().max(0.0) as i32;
    let hx1 = (cx + outer_halo).ceil().min(w as f32 - 1.0) as i32;
    let hy0 = (cy - outer_halo).floor().max(0.0) as i32;
    let hy1 = (cy + outer_halo).ceil().min(h as f32 - 1.0) as i32;
    for y in hy0..=hy1 {
        let dy = y as f32 + 0.5 - cy;
        for x in hx0..=hx1 {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let ring_d = (dist - base_r).abs();
            if ring_d < 1.6 {
                blend_px(buf, w, h, x, y, pal.accent, (1.0 - ring_d / 1.6) * 0.65);
            } else if ring_d < 10.0 * scale_f {
                let a = (1.0 - ring_d / (10.0 * scale_f)).powf(2.0) * (0.14 + view.bass * 0.16);
                add_px(buf, w, h, x, y, pal.glow, a);
            }
        }
    }

    let half_thick = (1.8 * scale_f).max(1.2);
    for (b, &amp) in view.bands.iter().enumerate() {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let angle = t * 2.0 * PI - PI * 0.5 + view.phase * 0.08;
        let dir_x = angle.cos();
        let dir_y = angle.sin();
        let r0 = base_r + 3.0 * scale_f;
        let r1 = r0 + (amp * max_len).max(4.0 * scale_f);
        let ax = cx + dir_x * r0;
        let ay = cy + dir_y * r0;
        let bx = cx + dir_x * r1;
        let by = cy + dir_y * r1;

        let pad = half_thick + 2.0;
        let sx0 = ax.min(bx) - pad;
        let sx1 = ax.max(bx) + pad;
        let sy0 = ay.min(by) - pad;
        let sy1 = ay.max(by) + pad;

        for y in (sy0.floor() as i32)..=(sy1.ceil() as i32) {
            for x in (sx0.floor() as i32)..=(sx1.ceil() as i32) {
                let (dist, seg_t) = sd_segment(x as f32 + 0.5, y as f32 + 0.5, ax, ay, bx, by);
                if dist < half_thick + 1.0 {
                    let cov = (half_thick + 0.6 - dist).clamp(0.0, 1.0);
                    let col = view.palette.sample_color(t, 0.2 + seg_t * 0.8, view.phase);
                    blend_px(buf, w, h, x, y, col, cov);
                } else if dist < half_thick + 3.0 {
                    let col = view.palette.sample_color(t, 0.65, view.phase);
                    add_px(buf, w, h, x, y, col, (1.0 - (dist - half_thick) / 3.0) * 0.16);
                }
            }
        }
    }
}

pub fn render_frame_pixels(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>) {
    if w == 0 || h == 0 || buf.len() < w * h {
        return;
    }
    let scale_f = (view.dpi.max(72) as f32) / 96.0;
    let pal = view.palette.colors();

    draw_ambient_glow(buf, w, h, pal, view.bass, view.phase);

    match view.mode {
        VizMode::Bars => draw_bars(buf, w, h, view, scale_f),
        VizMode::Mirror => draw_mirror(buf, w, h, view, scale_f),
        VizMode::Radial => draw_radial(buf, w, h, view, scale_f),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_modes_and_palettes_without_panic() {
        let w = 320usize;
        let h = 120usize;
        let mut buf = vec![0u32; w * h];
        let mut bands = [0.0f32; NUM_BANDS];
        let mut peaks = [0.0f32; NUM_BANDS];
        for i in 0..NUM_BANDS {
            bands[i] = ((i as f32) / NUM_BANDS as f32).sin().abs() * 0.85;
            peaks[i] = (bands[i] + 0.1).min(1.0);
        }

        let modes = [VizMode::Bars, VizMode::Mirror, VizMode::Radial];
        let pals = [
            PaletteKind::Aurora,
            PaletteKind::Cyberpunk,
            PaletteKind::Solar,
            PaletteKind::Ocean,
            PaletteKind::Prism,
        ];

        for mode in modes {
            for pal in pals {
                let view = FrameView {
                    bands: &bands,
                    peaks: &peaks,
                    bass: 0.5,
                    mode,
                    palette: pal,
                    phase: 1.2,
                    dpi: 96,
                };
                render_frame_pixels(&mut buf, w, h, &view);
                let bg = pal.colors().bg;
                let bg_px = pack_px(bg.0, bg.1, bg.2);
                assert!(buf.iter().any(|&px| px != bg_px));
            }
        }
    }
}
