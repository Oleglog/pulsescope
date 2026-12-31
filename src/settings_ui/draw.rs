use super::icons::{draw_icon, IconId};
use super::layout::{scale, BoxRc, EdgeLayoutPreset, PaletteKind};
use crate::render::{blend_px, blend_px_q8, pack_px, sd_round_rect};
use crate::theme::{lerp_rgb, CustomColors, VizMode};

// Studer / Nagra / Braun mastering console palette («Пульт»)
pub(super) const BG_TOP: (u8, u8, u8) = (21, 23, 21);        // #151715 chassis
pub(super) const BAR_BG: (u8, u8, u8) = (26, 29, 25);        // #1A1D19 header & tab strip
pub(super) const BAY_BG: (u8, u8, u8) = (28, 32, 27);        // #1C201B inspector & recessed controls
pub(super) const ELEV_BG: (u8, u8, u8) = (37, 42, 36);       // #252A24 active row / hover fill
pub(super) const PILL_DISABLED: (u8, u8, u8) = (24, 27, 23); // #181B17 disabled control
pub(super) const PREVIEW_BG: (u8, u8, u8) = (16, 18, 16);    // #101210 preview well
pub(super) const BORDER: (u8, u8, u8) = (44, 49, 43);        // #2C312B hairline rules
pub(super) const BORDER_SOFT_COL: (u8, u8, u8) = (58, 64, 56); // #3A4038 inner separators
pub(super) const BORDER_CTRL: (u8, u8, u8) = (95, 103, 92);  // #5F675C control outline (WCAG 1.4.11)
pub(super) const BORDER_FRAME: (u8, u8, u8) = (72, 79, 70);  // #484F46 outer frame
pub(super) const BORDER_RIM: (u8, u8, u8) = (128, 136, 124); // #80887C hover/focus rim
pub(super) const ACCENT: (u8, u8, u8) = (217, 155, 56);      // #D99B38 calibrated brass
pub(super) const ACCENT_HOV: (u8, u8, u8) = (229, 173, 78);  // #E5AD4E lit brass
pub(super) const AMBER: (u8, u8, u8) = (226, 185, 85);       // #E2B955 warn / focus
pub(super) const GREEN: (u8, u8, u8) = (120, 194, 141);      // #78C28D VU OK
pub(super) const VU_HOT: (u8, u8, u8) = (224, 109, 92);      // #E06D5C VU peak zone
pub(super) const VU_OFF: (u8, u8, u8) = (40, 45, 39);        // #282D27 VU unlit segment
pub(super) const TEXT_PRI: (u8, u8, u8) = (232, 223, 206);   // #E8DFCE warm ivory
pub(super) const TEXT_MUTED: (u8, u8, u8) = (163, 168, 156); // #A3A89C muted label
pub(super) const TEXT_DISABLED: (u8, u8, u8) = (127, 134, 121); // #7F8679 dim/disabled
pub(super) const TEXT_DARK: (u8, u8, u8) = (20, 19, 15);     // #14130F ink on brass
pub(super) const SW_OFF_BG: (u8, u8, u8) = (34, 38, 33);     // #222621 switch off track
pub(super) const SW_OFF_KNOB: (u8, u8, u8) = (183, 189, 176);// #B7BDB0 switch off knob
pub(super) const SL_TRACK_BG: (u8, u8, u8) = (36, 41, 35);   // #242923 slider rail
pub(super) const SL_TRACK_BD: (u8, u8, u8) = (61, 68, 59);   // #3D443B slider rail border
pub(super) const SL_TICK: (u8, u8, u8) = (71, 79, 69);       // #474F45 calibration ticks
pub(super) const EXIT_BG: (u8, u8, u8) = (40, 25, 22);       // subtle idle danger tint
pub(super) const EXIT_BG_HOVER: (u8, u8, u8) = (59, 32, 28); // #3B201C hover close/danger
pub(super) const EXIT_FILL: (u8, u8, u8) = (143, 57, 50);    // #8F3932 hold-to-exit sweep
pub(super) const EXIT_BORDER: (u8, u8, u8) = (110, 61, 54);  // #6E3D36
pub(super) const EXIT_BORDER_HOVER: (u8, u8, u8) = (138, 74, 65); // #8A4A41
pub(super) const EXIT_TEXT: (u8, u8, u8) = (240, 161, 149);  // #F0A195

pub(super) struct InspectorPreviewSpec {
    pub(super) mode: VizMode,
    pub(super) form: super::layout::WindowForm,
    pub(super) edge_layout: EdgeLayoutPreset,
    pub(super) palette: PaletteKind,
    pub(super) custom: CustomColors,
    pub(super) opacity_pct: u8,
    pub(super) edge_intensity_pct: u8,
    pub(super) edge_height_px: u8,
    pub(super) show_subs: bool,
    pub(super) docked: bool,
    pub(super) phase: f32,
    pub(super) amp: f32,
    pub(super) pulse: f32,
    pub(super) dpi: i32,
}

pub(super) fn fill_round(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
    radius: f32,
) {
    let x0 = rc.l.max(0);
    let y0 = rc.t.max(0);
    let x1 = rc.r.min(w as i32);
    let y1 = rc.b.min(h as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let rw = (rc.r - rc.l).max(1);
    let rh = (rc.b - rc.t).max(1);
    let cx = (rc.l + rc.r) as f32 * 0.5;
    let cy = (rc.t + rc.b) as f32 * 0.5;
    let hw = rw as f32 * 0.5;
    let hh = rh as f32 * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let hw_e = (hw - 0.5).max(0.0);
    let hh_e = (hh - 0.5).max(0.0);
    let r_e = (r - 0.5).max(0.0);
    let corner = (r.ceil() as i32 + 1).min((rw + 1) / 2).min((rh + 1) / 2);
    let has_bd = border != fill;
    let packed_fill = pack_px(fill.0, fill.1, fill.2);
    let mid_l = (rc.l + corner).clamp(x0, x1);
    let mid_r = (rc.r - corner).clamp(mid_l, x1);
    let top_band = rc.t + corner;
    let bot_band = rc.b - corner;

    for y in y0..y1 {
        let row = y as usize * w;
        if y >= top_band && y < bot_band {
            let il = (rc.l + 1).clamp(x0, x1) as usize;
            let ir = (rc.r - 1).clamp(il as i32, x1) as usize;
            if ir > il {
                buf[row + il..row + ir].fill(packed_fill);
            }
            if rc.l >= x0 && rc.l < x1 {
                blend_px_q8(buf, w, h, rc.l, y, fill, 192);
                if has_bd {
                    blend_px_q8(buf, w, h, rc.l, y, border, 230);
                }
            }
            let rx = rc.r - 1;
            if rx >= x0 && rx < x1 && rx != rc.l {
                blend_px_q8(buf, w, h, rx, y, fill, 192);
                if has_bd {
                    blend_px_q8(buf, w, h, rx, y, border, 230);
                }
            }
            continue;
        }

        let fy = y as f32 + 0.5;
        let is_edge_y = y == rc.t || y == rc.b - 1;
        if mid_r > mid_l {
            let ml = mid_l as usize;
            let mr = mid_r as usize;
            if is_edge_y {
                for x in mid_l..mid_r {
                    blend_px_q8(buf, w, h, x, y, fill, 192);
                    if has_bd {
                        blend_px_q8(buf, w, h, x, y, border, 230);
                    }
                }
            } else {
                buf[row + ml..row + mr].fill(packed_fill);
            }
        }
        // Left & right corner spans only (zero sqrt in the interior)
        for x in x0..mid_l {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw_e, hh_e, r_e);
            if d < 0.75 {
                let fa = ((0.75 - d).clamp(0.0, 1.0) * 256.0) as u32;
                blend_px_q8(buf, w, h, x, y, fill, fa);
                if has_bd && d.abs() < 1.0 {
                    let ba = ((1.0 - d.abs()).clamp(0.0, 1.0) * 230.0) as u32;
                    blend_px_q8(buf, w, h, x, y, border, ba);
                }
            }
        }
        for x in mid_r..x1 {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw_e, hh_e, r_e);
            if d < 0.75 {
                let fa = ((0.75 - d).clamp(0.0, 1.0) * 256.0) as u32;
                blend_px_q8(buf, w, h, x, y, fill, fa);
                if has_bd && d.abs() < 1.0 {
                    let ba = ((1.0 - d.abs()).clamp(0.0, 1.0) * 230.0) as u32;
                    blend_px_q8(buf, w, h, x, y, border, ba);
                }
            }
        }
    }
}

pub(super) fn fill_round_alpha(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    fill: (u8, u8, u8),
    alpha: f32,
    radius: f32,
) {
    let (w, h) = dims;
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 {
        return;
    }
    let x0 = rc.l.max(0);
    let y0 = rc.t.max(0);
    let x1 = rc.r.min(w as i32);
    let y1 = rc.b.min(h as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let a_q8 = (a * 256.0).round() as u32;
    let rw = (rc.r - rc.l).max(1);
    let rh = (rc.b - rc.t).max(1);
    let cx = (rc.l + rc.r) as f32 * 0.5;
    let cy = (rc.t + rc.b) as f32 * 0.5;
    let hw = rw as f32 * 0.5;
    let hh = rh as f32 * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let hw_e = (hw - 0.5).max(0.0);
    let hh_e = (hh - 0.5).max(0.0);
    let r_e = (r - 0.5).max(0.0);
    let corner = (r.ceil() as i32 + 1).min((rw + 1) / 2).min((rh + 1) / 2);
    let mid_l = (rc.l + corner).clamp(x0, x1);
    let mid_r = (rc.r - corner).clamp(mid_l, x1);
    let top_band = rc.t + corner;
    let bot_band = rc.b - corner;

    for y in y0..y1 {
        if y >= top_band && y < bot_band {
            for x in x0..x1 {
                blend_px_q8(buf, w, h, x, y, fill, a_q8);
            }
            continue;
        }
        let fy = y as f32 + 0.5;
        for x in mid_l..mid_r {
            blend_px_q8(buf, w, h, x, y, fill, a_q8);
        }
        for x in x0..mid_l {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw_e, hh_e, r_e);
            if d < 0.75 {
                let fa = ((0.75 - d).clamp(0.0, 1.0) * a * 256.0) as u32;
                blend_px_q8(buf, w, h, x, y, fill, fa);
            }
        }
        for x in mid_r..x1 {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw_e, hh_e, r_e);
            if d < 0.75 {
                let fa = ((0.75 - d).clamp(0.0, 1.0) * a * 256.0) as u32;
                blend_px_q8(buf, w, h, x, y, fill, fa);
            }
        }
    }
}

pub(super) fn fill_circle(
    buf: &mut [u32],
    w: usize,
    h: usize,
    center: (f32, f32),
    r: f32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    let (cx, cy) = center;
    let has_bd = border != fill;
    let max_d2 = (r + 1.5) * (r + 1.5);
    for y in ((cy - r - 1.5).floor() as i32)..=((cy + r + 1.5).ceil() as i32) {
        let dy = y as f32 + 0.5 - cy;
        let dy2 = dy * dy;
        for x in ((cx - r - 1.5).floor() as i32)..=((cx + r + 1.5).ceil() as i32) {
            let dx = x as f32 + 0.5 - cx;
            let d2 = dx * dx + dy2;
            if d2 > max_d2 {
                continue;
            }
            let d = d2.sqrt() - r;
            if d < 0.85 {
                blend_px_q8(buf, w, h, x, y, fill, ((0.75 - d).clamp(0.0, 1.0) * 256.0) as u32);
                if has_bd && d.abs() < 1.1 {
                    blend_px_q8(buf, w, h, x, y, border, ((1.0 - d.abs() / 1.1).clamp(0.0, 1.0) * 256.0) as u32);
                }
            }
        }
    }
}

pub(super) fn fill_rect_solid(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    col: (u8, u8, u8),
    alpha: f32,
) {
    let x0 = rc.l.max(0);
    let x1 = rc.r.min(w as i32);
    let y0 = rc.t.max(0);
    let y1 = rc.b.min(h as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    if alpha >= 0.996 {
        let px = pack_px(col.0, col.1, col.2);
        let ux0 = x0 as usize;
        let ux1 = x1 as usize;
        for y in y0..y1 {
            let row = y as usize * w;
            buf[row + ux0..row + ux1].fill(px);
        }
        return;
    }
    let a_q8 = (alpha.clamp(0.0, 1.0) * 256.0).round() as u32;
    if a_q8 == 0 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px_q8(buf, w, h, x, y, col, a_q8);
        }
    }
}

pub(super) fn draw_hrule(buf: &mut [u32], w: usize, h: usize, x0: i32, x1: i32, y: i32, col: (u8, u8, u8)) {
    if y < 0 || y >= h as i32 {
        return;
    }
    let lx = x0.max(0);
    let rx = x1.min(w as i32);
    for x in lx..rx {
        blend_px_q8(buf, w, h, x, y, col, 246);
    }
}

pub(super) fn draw_vrule(buf: &mut [u32], w: usize, h: usize, x: i32, y0: i32, y1: i32, col: (u8, u8, u8)) {
    if x < 0 || x >= w as i32 {
        return;
    }
    let ty = y0.max(0);
    let by = y1.min(h as i32);
    for y in ty..by {
        blend_px_q8(buf, w, h, x, y, col, 246);
    }
}

/// Tactile square-rounded console toggle switch with press-stretch detent.
pub(super) fn draw_toggle_pult(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    anim: f32,
    pressed: bool,
    dpi: i32,
) {
    let (w, h) = dims;
    let tw = scale(36, dpi);
    let th = scale(19, dpi);
    let top = rc.t + (rc.h() - th) / 2;
    let pill = BoxRc { l: rc.r - tw, t: top, r: rc.r, b: top + th };
    let a = anim.clamp(0.0, 1.0);
    let fill = lerp_rgb(SW_OFF_BG, ACCENT, a);
    let border = lerp_rgb(BORDER_CTRL, ACCENT, a);
    fill_round(buf, w, h, pill, fill, border, scale(4, dpi) as f32);

    let pad = scale(3, dpi);
    let base_kw = scale(12, dpi);
    let kw = if pressed { base_kw + scale(3, dpi) } else { base_kw };
    let travel = (tw - pad * 2 - kw).max(0) as f32;
    let kl = pill.l + pad + (travel * a).round() as i32;
    let kt = pill.t + pad;
    let kb = pill.b - pad;
    let kcol = lerp_rgb(SW_OFF_KNOB, TEXT_DARK, a);
    fill_round(
        buf,
        w,
        h,
        BoxRc { l: kl, t: kt, r: kl + kw, b: kb },
        kcol,
        kcol,
        scale(2, dpi) as f32,
    );
}

/// Precision horizontal fader slider with calibrated detent ticks and rectangular thumb.
pub(super) fn draw_slider_pult(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    frac: f32,
    active: bool,
    dpi: i32,
) {
    let (w, h) = dims;
    let f = frac.clamp(0.0, 1.0);
    let ins = scale(5, dpi);
    let th = scale(4, dpi).max(3);
    let cy = (rc.t + rc.b) / 2 - scale(2, dpi);
    let track = BoxRc {
        l: rc.l + ins,
        t: cy - th / 2,
        r: (rc.r - ins).max(rc.l + ins + 8),
        b: cy + (th - th / 2),
    };
    fill_round(buf, w, h, track, SL_TRACK_BG, SL_TRACK_BD, scale(2, dpi) as f32);
    let kx = (track.l as f32 + f * track.w() as f32).round() as i32;
    if kx > track.l + 1 {
        fill_round(
            buf,
            w,
            h,
            BoxRc { l: track.l, t: track.t, r: kx.min(track.r), b: track.b },
            ACCENT,
            ACCENT,
            scale(2, dpi) as f32,
        );
    }
    // 5 calibration ticks directly beneath the fader rail
    let tick_t = track.b + scale(4, dpi);
    let tick_b = tick_t + scale(4, dpi);
    if tick_b <= rc.b + scale(2, dpi) {
        for i in 0..5 {
            let tx = track.l + (track.w() * i) / 4;
            draw_vrule(buf, w, h, tx, tick_t, tick_b, SL_TICK);
        }
    }
    let kw = if active { scale(12, dpi) } else { scale(10, dpi) };
    let kh = if active { scale(18, dpi) } else { scale(15, dpi) };
    let thumb = BoxRc {
        l: kx - kw / 2,
        t: cy - kh / 2,
        r: kx + (kw - kw / 2),
        b: cy + (kh - kh / 2),
    };
    let tcol = if active { ACCENT_HOV } else { TEXT_PRI };
    fill_round(buf, w, h, thumb, tcol, BG_TOP, scale(2, dpi) as f32);
}

/// Computes the gliding brass plate rect by interpolating the actual segment button rects.
pub(super) fn seg_plate_rect(rects: &[BoxRc], anim_idx: f32) -> BoxRc {
    let n = rects.len();
    if n == 0 {
        return BoxRc { l: 0, t: 0, r: 0, b: 0 };
    }
    let idx_c = anim_idx.clamp(0.0, (n - 1) as f32);
    let i0 = idx_c.floor() as usize;
    let i1 = (i0 + 1).min(n - 1);
    let ft = idx_c - i0 as f32;
    let a = rects[i0];
    let b = rects[i1];
    let pl = (a.l as f32 + (b.l - a.l) as f32 * ft).round() as i32;
    let pr = (a.r as f32 + (b.r - a.r) as f32 * ft).round() as i32;
    BoxRc { l: pl, t: a.t, r: pr.max(pl + 4), b: a.b }
}

/// Gliding segmented control chassis and active brass plate. Returns the exact plate rect.
pub(super) fn draw_seg_bar(
    buf: &mut [u32],
    dims: (usize, usize),
    outer: BoxRc,
    rects: &[BoxRc],
    anim_idx: f32,
    dpi: i32,
) -> BoxRc {
    let (w, h) = dims;
    fill_round(buf, w, h, outer, BAY_BG, BORDER_CTRL, scale(6, dpi) as f32);
    let plate = seg_plate_rect(rects, anim_idx);
    if plate.r > plate.l && plate.b > plate.t {
        fill_round(buf, w, h, plate, ACCENT, ACCENT, scale(3, dpi) as f32);
    }
    plate
}

/// Animated 4-bar brass logo mark in the console header.
pub(super) fn draw_brand_mark(
    buf: &mut [u32],
    dims: (usize, usize),
    origin: (i32, i32),
    phase: f32,
    playing: bool,
    pulse: f32,
    dpi: i32,
) {
    let (w, h) = dims;
    let (x0, y0) = origin;
    let bw = scale(3, dpi).max(2);
    let gap = scale(2, dpi).max(1);
    let max_h = scale(14, dpi).max(10);
    let base: [f32; 4] = [0.46, 0.96, 0.66, 0.82];
    for (i, &bf) in base.iter().enumerate() {
        let mod_v = if playing {
            0.48 + 0.52 * (phase * 3.5 + i as f32 * 1.1).sin().abs()
        } else {
            0.65
        };
        let f = (bf * mod_v * (0.88 + pulse * 0.25)).clamp(0.22, 1.0);
        let bh = ((max_h as f32 * f).round() as i32).max(2);
        let bl = x0 + i as i32 * (bw + gap);
        fill_round(
            buf,
            w,
            h,
            BoxRc { l: bl, t: y0 + max_h - bh, r: bl + bw, b: y0 + max_h },
            ACCENT,
            ACCENT,
            1.0,
        );
    }
}

/// 16-segment calibrated stereo VU rail with peak hold tick.
pub(super) fn draw_vu_rail(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    level: f32,
    peak: f32,
    dpi: i32,
) {
    let (w, h) = dims;
    let n = 16usize;
    let gap = scale(2, dpi).max(1);
    let seg_w = ((rc.w() - gap * (n as i32 - 1)) / n as i32).max(2);
    let lit = (level.clamp(0.0, 1.0) * n as f32).round() as usize;
    let pk = (peak.clamp(0.0, 1.0) * n as f32).round() as isize - 1;
    for i in 0..n {
        let sx = rc.l + i as i32 * (seg_w + gap);
        let srect = BoxRc { l: sx, t: rc.t, r: sx + seg_w, b: rc.b };
        let col = if pk == i as isize && peak > 0.08 {
            TEXT_PRI
        } else if i < lit {
            if i >= 13 {
                VU_HOT
            } else if i >= 9 {
                ACCENT
            } else {
                GREEN
            }
        } else {
            VU_OFF
        };
        fill_rect_solid(buf, w, h, srect, col, 1.0);
    }
}

pub(super) fn draw_hold_exit_btn(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    hold_t: f32,
    hovered: bool,
    dpi: i32,
) {
    let (w, h) = dims;
    let base_bg = if hovered { EXIT_BG_HOVER } else { EXIT_BG };
    let bd = if hovered || hold_t > 0.02 { EXIT_BORDER_HOVER } else { EXIT_BORDER };
    fill_round(buf, w, h, rc, base_bg, bd, scale(5, dpi) as f32);
    let t = hold_t.clamp(0.0, 1.0);
    if t > 0.01 {
        let fw = ((rc.w() - 2) as f32 * t).round() as i32;
        if fw > 1 {
            fill_round(
                buf,
                w,
                h,
                BoxRc { l: rc.l + 1, t: rc.t + 1, r: (rc.l + 1 + fw).min(rc.r - 1), b: rc.b - 1 },
                EXIT_FILL,
                EXIT_FILL,
                scale(4, dpi) as f32,
            );
        }
    }
}

pub(super) fn draw_mini_spectrum(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    pal: PaletteKind,
    custom: CustomColors,
    dpi: i32,
) {
    let heights: [f32; 12] = [0.36, 0.72, 0.54, 1.0, 0.62, 0.88, 0.44, 0.76, 0.92, 0.52, 0.68, 0.40];
    let gap = scale(3, dpi).max(2);
    let bw = ((rc.w() - gap * 11) / 12).max(2);
    let total_w = bw * 12 + gap * 11;
    let x0 = rc.l + (rc.w() - total_w) / 2;
    for (i, &hf) in heights.iter().enumerate() {
        let bh = ((rc.h() as f32 * hf).round() as i32).max(3);
        let bl = x0 + i as i32 * (bw + gap);
        let t = i as f32 / 11.0;
        let col = pal.sample_color_with_custom(custom, t, 0.78, 0.5);
        fill_round(buf, w, h, BoxRc { l: bl, t: rc.b - bh, r: bl + bw, b: rc.b }, col, col, 1.5);
    }
}

fn draw_live_viz_bars(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    spec: &InspectorPreviewSpec,
) {
    let (w, h) = dims;
    let n = 16usize;
    let gap = scale(2, spec.dpi).max(1);
    let bw = ((rc.w() - gap * (n as i32 - 1)) / n as i32).max(2);
    let total = bw * n as i32 + gap * (n as i32 - 1);
    let x0 = rc.l + (rc.w() - total) / 2;
    let opacity = (spec.opacity_pct as f32 / 100.0).clamp(0.35, 1.0);
    for i in 0..n {
        let u = i as f32 / (n - 1) as f32;
        let env = 0.65 + 0.35 * (u * std::f32::consts::PI).sin();
        let wave = match spec.mode {
            VizMode::Mirror => 0.28 + 0.52 * (spec.phase * 3.1 + u * 8.0).sin().abs(),
            VizMode::Radial => 0.30 + 0.55 * ((spec.phase * 2.6 + (u - 0.5).abs() * 6.0).cos().abs()),
            VizMode::Particles => 0.18 + 0.68 * ((spec.phase * 4.0 + i as f32 * 1.7).sin().abs().powi(2)),
            VizMode::Ferrofluid => 0.35 + 0.48 * (0.5 + 0.5 * (spec.phase * 2.4 + u * 5.5).sin()),
            VizMode::Bars => 0.24 + 0.62 * (spec.phase * 2.8 + i as f32 * 0.48).sin().abs(),
        };
        let bh = ((rc.h() as f32 * (wave * env * spec.amp)).round() as i32)
            .clamp(scale(3, spec.dpi), rc.h());
        let bl = x0 + i as i32 * (bw + gap);
        let col = spec.palette.sample_color_with_custom(spec.custom, u, 0.80, 0.5);
        fill_round_alpha(
            buf,
            (w, h),
            BoxRc { l: bl, t: rc.b - bh, r: bl + bw, b: rc.b },
            col,
            opacity,
            1.5,
        );
    }
}

pub(super) fn draw_inspector_preview(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    spec: &InspectorPreviewSpec,
) {
    let (w, h) = dims;
    let dpi = spec.dpi;
    let frame_bd = lerp_rgb(BORDER_SOFT_COL, ACCENT, spec.pulse.clamp(0.0, 1.0));
    fill_round(buf, w, h, rc, PREVIEW_BG, frame_bd, scale(6, dpi) as f32);
    let opacity = (spec.opacity_pct as f32 / 100.0).clamp(0.35, 1.0);

    match spec.form {
        super::layout::WindowForm::EdgeAura => {
            let h_frac = ((spec.edge_height_px as f32 - 12.0) / 44.0).clamp(0.0, 1.0);
            let max_rib_h = ((rc.h() as f32 * (0.34 + h_frac * 0.48)).round() as i32)
                .clamp(scale(16, dpi), rc.h() - scale(14, dpi));
            let gain = (spec.edge_intensity_pct as f32 / 100.0).clamp(0.2, 1.6);
            let dyn_k = (0.50 + 0.50 * gain) * (0.85 + spec.pulse * 0.35);
            for x in (rc.l + 2)..(rc.r - 2) {
                let u = (x - rc.l) as f32 / rc.w().max(1) as f32;
                let dome = 0.42 + 0.58 * (u * std::f32::consts::PI).sin();
                let wave = 0.68 + 0.32 * (spec.phase * 3.1 + u * 8.0).sin();
                let col_h = ((max_rib_h as f32 * dome * wave * dyn_k).round() as i32)
                    .clamp(scale(6, dpi), rc.h() - scale(6, dpi));
                let col_t = (rc.b - 2 - col_h).max(rc.t + 2);
                let col = spec.palette.sample_color_with_custom(spec.custom, u, 0.80, 0.5);
                for y in col_t..(rc.b - 2) {
                    let tf = ((y - col_t) as f32 / col_h.max(1) as f32).clamp(0.0, 1.0);
                    let a_q8 = ((tf * tf * 0.68 * gain * opacity).clamp(0.0, 0.90) * 256.0) as u32;
                    blend_px_q8(buf, w, h, x, y, col, a_q8);
                }
            }
            // Subtle simulated taskbar hairline
            draw_hrule(buf, w, h, rc.l + 2, rc.r - 2, rc.b - 2, BORDER_SOFT_COL);
            if spec.show_subs {
                let sub_w = (rc.w() as f32 * 0.48).round() as i32;
                let sub_l = rc.l + (rc.w() - sub_w) / 2;
                let sub_t = (rc.b - max_rib_h - scale(14, dpi)).max(rc.t + scale(12, dpi));
                fill_round_alpha(
                    buf,
                    (w, h),
                    BoxRc { l: sub_l, t: sub_t, r: sub_l + sub_w, b: sub_t + scale(4, dpi) },
                    TEXT_PRI,
                    0.82 * opacity,
                    2.0,
                );
            }
            let cap_w = scale(96, dpi);
            let cap_h = scale(18, dpi);
            let cx0 = match spec.edge_layout {
                EdgeLayoutPreset::Left => rc.l + scale(12, dpi),
                EdgeLayoutPreset::Center => rc.l + (rc.w() - cap_w) / 2,
                EdgeLayoutPreset::Right => rc.r - cap_w - scale(12, dpi),
            };
            let cy = rc.b - scale(19, dpi);
            let p_col = spec.palette.colors_with_custom(spec.custom);
            let cap_bd = lerp_rgb(BORDER_CTRL, p_col.accent, 0.65);
            fill_round(
                buf,
                w,
                h,
                BoxRc { l: cx0, t: cy - cap_h / 2, r: cx0 + cap_w, b: cy + cap_h / 2 },
                (18, 20, 18),
                cap_bd,
                cap_h as f32 * 0.5,
            );
            for i in 0..5 {
                let dot_x = (cx0 + scale(14 + i * 17, dpi)) as f32;
                let is_play = i == 1;
                let col = if is_play { p_col.stop_c } else { TEXT_MUTED };
                let r = if is_play { scale(4, dpi) as f32 } else { scale(2, dpi) as f32 + 0.5 };
                fill_circle(buf, w, h, (dot_x, cy as f32), r, col, col);
            }
        }
        super::layout::WindowForm::DynamicIsland => {
            let pw = (rc.w() - scale(48, dpi)).max(scale(96, dpi));
            let ph = scale(22, dpi);
            let px = rc.l + (rc.w() - pw) / 2;
            let py = rc.t + scale(12, dpi);
            fill_round(buf, w, h, BoxRc { l: px, t: py, r: px + pw, b: py + ph }, BAR_BG, BORDER_RIM, ph as f32 * 0.5);
            fill_circle(
                buf,
                w,
                h,
                ((px + scale(12, dpi)) as f32, (py + ph / 2) as f32),
                scale(3, dpi) as f32 + 0.5,
                spec.palette.sample_color_with_custom(spec.custom, 0.55, 0.85, 0.5),
                ACCENT,
            );
            fill_round_alpha(
                buf,
                (w, h),
                BoxRc { l: px + scale(22, dpi), t: py + ph / 2 - 2, r: px + pw - scale(20, dpi), b: py + ph / 2 + 2 },
                TEXT_PRI,
                0.85,
                2.0,
            );
            let vz = BoxRc { l: rc.l + scale(18, dpi), t: py + ph + scale(10, dpi), r: rc.r - scale(18, dpi), b: rc.b - scale(12, dpi) };
            if vz.h() > 10 {
                draw_live_viz_bars(buf, (w, h), vz, spec);
            }
        }
        super::layout::WindowForm::Card => {
            let cw = rc.w() - scale(36, dpi);
            let ch = rc.h() - scale(24, dpi);
            let cx = rc.l + scale(18, dpi);
            let cy = rc.t + scale(12, dpi);
            if spec.docked {
                let dr = BoxRc { l: rc.l + scale(6, dpi), t: cy + scale(8, dpi), r: cx - scale(4, dpi), b: cy + ch - scale(8, dpi) };
                if dr.w() >= 4 {
                    fill_round(buf, w, h, dr, ELEV_BG, ACCENT, scale(2, dpi) as f32);
                }
            }
            fill_round(buf, w, h, BoxRc { l: cx, t: cy, r: cx + cw, b: cy + ch }, BG_TOP, BORDER_RIM, scale(6, dpi) as f32);
            let vz = BoxRc { l: cx + scale(10, dpi), t: cy + scale(14, dpi), r: cx + cw - scale(10, dpi), b: cy + ch - scale(10, dpi) };
            if vz.h() > 10 {
                draw_live_viz_bars(buf, (w, h), vz, spec);
            }
        }
    }
}

pub(super) fn draw_focus_ring(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, dpi: i32) {
    let pad = scale(2, dpi);
    let fr = BoxRc { l: rc.l - pad, t: rc.t - pad, r: rc.r + pad, b: rc.b + pad };
    let cx = (fr.l + fr.r) as f32 * 0.5;
    let cy = (fr.t + fr.b) as f32 * 0.5;
    let hw = fr.w() as f32 * 0.5;
    let hh = fr.h() as f32 * 0.5;
    let r = (scale(6, dpi) as f32).min(hw).min(hh);
    for y in (fr.t - 1)..=(fr.b + 1) {
        let fy = y as f32 + 0.5;
        for x in (fr.l - 1)..=(fr.r + 1) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d.abs() < 1.25 {
                blend_px(buf, w, h, x, y, ACCENT_HOV, (1.0 - d.abs() / 1.25).clamp(0.0, 1.0) * 0.92);
            }
        }
    }
}

pub(super) fn draw_check_mark(buf: &mut [u32], w: usize, h: usize, box_rc: BoxRc, color: (u8, u8, u8)) {
    let sz = (box_rc.w().min(box_rc.h()) - 2).clamp(10, 16);
    draw_icon(
        buf,
        (w, h),
        IconId::Check,
        ((box_rc.l + box_rc.r) / 2, (box_rc.t + box_rc.b) / 2),
        sz,
        color,
        1.0,
    );
}
