use super::icons::{draw_icon, IconId};
use super::layout::{scale, BoxRc, EdgeLayoutPreset, PaletteKind};
use crate::render::{blend_px, sd_round_rect};
use crate::theme::{lerp_rgb, CustomColors};

pub(super) const BG_TOP: (u8, u8, u8) = (9, 9, 11);
pub(super) const RAIL_BG: (u8, u8, u8) = (12, 12, 15);
pub(super) const CARD_BG: (u8, u8, u8) = (16, 16, 19);
pub(super) const CARD_INSET: (u8, u8, u8) = (13, 13, 16);
pub(super) const PILL_BG: (u8, u8, u8) = (23, 23, 27);
pub(super) const PILL_HOVER: (u8, u8, u8) = (33, 33, 39);
pub(super) const PILL_DISABLED: (u8, u8, u8) = (18, 18, 21);
pub(super) const SOFT_ACTIVE: (u8, u8, u8) = (35, 35, 42);
pub(super) const BORDER: (u8, u8, u8) = (34, 34, 39);
pub(super) const BORDER_DIM: (u8, u8, u8) = (27, 27, 32);
pub(super) const BORDER_SOFT_COL: (u8, u8, u8) = (46, 46, 54);
pub(super) const BORDER_STRONG: (u8, u8, u8) = (56, 56, 64);
pub(super) const BORDER_RIM: (u8, u8, u8) = (86, 86, 98);
pub(super) const ACCENT: (u8, u8, u8) = (244, 244, 245);
pub(super) const AMBER: (u8, u8, u8) = (229, 192, 123);
pub(super) const GREEN: (u8, u8, u8) = (52, 211, 153);
pub(super) const TEXT_PRI: (u8, u8, u8) = (240, 240, 244);
pub(super) const TEXT_LINK: (u8, u8, u8) = (196, 200, 214);
pub(super) const TEXT_MUTED: (u8, u8, u8) = (142, 142, 152);
pub(super) const TEXT_DISABLED: (u8, u8, u8) = (90, 90, 100);
pub(super) const TEXT_DARK: (u8, u8, u8) = (9, 9, 11);
pub(super) const EXIT_BG: (u8, u8, u8) = (29, 16, 18);
pub(super) const EXIT_BG_HOVER: (u8, u8, u8) = (52, 23, 27);
pub(super) const EXIT_BORDER: (u8, u8, u8) = (118, 56, 62);
pub(super) const EXIT_BORDER_HOVER: (u8, u8, u8) = (240, 113, 120);
pub(super) const EXIT_TEXT: (u8, u8, u8) = (245, 168, 173);

pub(super) struct EdgePreviewParams {
    pub(super) layout: EdgeLayoutPreset,
    pub(super) palette: PaletteKind,
    pub(super) custom: CustomColors,
    pub(super) intensity_pct: u8,
    pub(super) height_px: u8,
    pub(super) show_subs: bool,
    pub(super) dpi: i32,
}

pub(super) struct CardPreviewSpec {
    pub(super) palette: PaletteKind,
    pub(super) custom: CustomColors,
    pub(super) docked: bool,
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
    let cx = (rc.l + rc.r) as f32 * 0.5;
    let cy = (rc.t + rc.b) as f32 * 0.5;
    let hw = rc.w() as f32 * 0.5;
    let hh = rc.h() as f32 * 0.5;
    let r = radius.min(hw).min(hh);
    for y in (rc.t - 1)..=(rc.b + 1) {
        let fy = y as f32 + 0.5;
        for x in (rc.l - 1)..=(rc.r + 1) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d < 1.0 {
                blend_px(buf, w, h, x, y, fill, (0.75 - d).clamp(0.0, 1.0));
                if d.abs() < 1.0 {
                    blend_px(buf, w, h, x, y, border, (1.0 - d.abs()).clamp(0.0, 1.0) * 0.85);
                }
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
    for y in ((cy - r - 2.0).floor() as i32)..=((cy + r + 2.0).ceil() as i32) {
        for x in ((cx - r - 2.0).floor() as i32)..=((cx + r + 2.0).ceil() as i32) {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() - r;
            if d < 1.0 {
                blend_px(buf, w, h, x, y, fill, (0.75 - d).clamp(0.0, 1.0));
                if d.abs() < 1.1 {
                    blend_px(buf, w, h, x, y, border, (1.0 - d.abs() / 1.1).clamp(0.0, 1.0));
                }
            }
        }
    }
}

pub(super) fn fill_gradient_bar(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    pal: PaletteKind,
    custom: CustomColors,
    radius: f32,
) {
    let cx = (rc.l + rc.r) as f32 * 0.5;
    let cy = (rc.t + rc.b) as f32 * 0.5;
    let hw = rc.w() as f32 * 0.5;
    let hh = rc.h() as f32 * 0.5;
    let r = radius.min(hw).min(hh);
    for y in rc.t..=rc.b {
        let fy = y as f32 + 0.5;
        for x in rc.l..=rc.r {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d < 0.8 {
                let t = ((x - rc.l) as f32 / rc.w() as f32).clamp(0.0, 1.0);
                let col = pal.sample_color_with_custom(custom, t, 0.72, 0.5);
                blend_px(buf, w, h, x, y, col, (0.75 - d).clamp(0.0, 1.0));
            }
        }
    }
}

pub(super) fn draw_toggle_anim(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    anim: f32,
    dpi: i32,
) {
    let tw = scale(34, dpi);
    let th = scale(18, dpi);
    let top = rc.t + (rc.h() - th) / 2;
    let pill = BoxRc { l: rc.r - tw, t: top, r: rc.r, b: top + th };
    let a = anim.clamp(0.0, 1.0);
    let fill = lerp_rgb(PILL_HOVER, ACCENT, a);
    let border = lerp_rgb(BORDER_STRONG, ACCENT, a);
    fill_round(buf, w, h, pill, fill, border, th as f32 * 0.5);
    let kr = th as f32 * 0.5 - scale(3, dpi) as f32;
    let x0 = pill.l as f32 + th as f32 * 0.5;
    let x1 = pill.r as f32 - th as f32 * 0.5;
    let kcx = x0 + (x1 - x0) * a;
    let kcol = lerp_rgb(TEXT_MUTED, TEXT_DARK, a);
    fill_circle(buf, w, h, (kcx, (pill.t + pill.b) as f32 * 0.5), kr, kcol, kcol);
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
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px(buf, w, h, x, y, col, alpha);
        }
    }
}

pub(super) fn draw_top_sheen(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: i32,
    x1: i32,
    y: i32,
    alpha: f32,
) {
    let span = (x1 - x0).max(1) as f32;
    for x in x0..=x1 {
        let u = (x - x0) as f32 / span;
        let a = (u * std::f32::consts::PI).sin() * alpha;
        if a > 0.01 {
            blend_px(buf, w, h, x, y, ACCENT, a);
        }
    }
}

pub(super) fn draw_corner_ticks(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, dpi: i32) {
    let ins = scale(5, dpi);
    let len = scale(7, dpi);
    let col = BORDER_RIM;
    let a = 0.72;
    let (l, t, r, b) = (rc.l + ins, rc.t + ins, rc.r - ins, rc.b - ins);
    if r - l < len * 2 || b - t < len * 2 {
        return;
    }
    for i in 0..=len {
        blend_px(buf, w, h, l + i, t, col, a);
        blend_px(buf, w, h, l, t + i, col, a);
        blend_px(buf, w, h, r - i, t, col, a);
        blend_px(buf, w, h, r, t + i, col, a);
        blend_px(buf, w, h, l + i, b, col, a);
        blend_px(buf, w, h, l, b - i, col, a);
        blend_px(buf, w, h, r - i, b, col, a);
        blend_px(buf, w, h, r, b - i, col, a);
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

pub(super) fn draw_edge_preview(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    p: EdgePreviewParams,
) {
    let EdgePreviewParams {
        layout,
        palette: pal,
        custom,
        intensity_pct,
        height_px,
        show_subs,
        dpi,
    } = p;
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(8, dpi) as f32);
    let h_frac = ((height_px as f32 - 12.0) / 44.0).clamp(0.0, 1.0);
    let max_rib_h = ((rc.h() as f32 * (0.38 + h_frac * 0.48)).round() as i32)
        .clamp(scale(14, dpi), rc.h() - scale(4, dpi));
    let rib_t = (rc.b - 1 - max_rib_h).max(rc.t + 2);
    let gain = (intensity_pct as f32 / 100.0).clamp(0.2, 1.6);
    let dyn_k = 0.42 + 0.58 * gain;
    let alpha_k = 0.46 + 0.54 * (gain / (0.64 + 0.36 * gain));
    for x in (rc.l + 2)..(rc.r - 2) {
        let u = (x - rc.l) as f32 / rc.w().max(1) as f32;
        let sym = (u - 0.5).abs() * 2.0;
        let dome = (1.0 - sym * sym * 0.55).max(0.28);
        let wave = 1.0 / (1.0 + ((sym - 0.62) * 5.2).powi(2));
        let raw_e = (0.22 + (0.95 * dome + 0.62 * wave) * dyn_k).max(0.0);
        let inten = raw_e / (1.0 + raw_e);
        let col_h = ((max_rib_h as f32 * (0.50 + inten * 0.50)).round() as i32).max(scale(6, dpi));
        let col_t = (rc.b - 1 - col_h).max(rc.t + 2);
        let col = pal.sample_color_with_custom(custom, u, 0.78, 0.5);
        for y in col_t..(rc.b - 1) {
            let tf = ((y - col_t) as f32 / col_h.max(1) as f32).clamp(0.0, 1.0);
            let fall = 0.5 * tf * (1.0 + tf);
            let alpha = (fall * inten * alpha_k * 1.08).clamp(0.0, 0.90);
            blend_px(buf, w, h, x, y, col, alpha);
        }
    }
    if show_subs {
        let sub_w = (rc.w() as f32 * 0.34).round() as i32;
        let sub_l = rc.l + (rc.w() - sub_w) / 2;
        let sub_t = (rib_t - scale(10, dpi)).max(rc.t + scale(4, dpi));
        fill_round(
            buf,
            w,
            h,
            BoxRc { l: sub_l, t: sub_t, r: sub_l + sub_w, b: sub_t + scale(4, dpi) },
            TEXT_PRI,
            TEXT_PRI,
            2.0,
        );
        let s2_w = (sub_w as f32 * 0.65).round() as i32;
        let s2_l = rc.l + (rc.w() - s2_w) / 2;
        if sub_t + scale(7, dpi) < rib_t {
            fill_round(
                buf,
                w,
                h,
                BoxRc { l: s2_l, t: sub_t + scale(6, dpi), r: s2_l + s2_w, b: sub_t + scale(8, dpi) },
                TEXT_MUTED,
                TEXT_MUTED,
                1.0,
            );
        }
    }
    let cap_w = scale(86, dpi);
    let cap_h = scale(18, dpi);
    let cx0 = match layout {
        EdgeLayoutPreset::Left => rc.l + scale(14, dpi),
        EdgeLayoutPreset::Center => rc.l + (rc.w() - cap_w) / 2,
        EdgeLayoutPreset::Right => rc.r - cap_w - scale(14, dpi),
    };
    let cy = (rib_t + rc.b - 1 + scale(4, dpi)) / 2;
    let cap_rc = BoxRc { l: cx0, t: cy - cap_h / 2, r: cx0 + cap_w, b: cy + cap_h / 2 };
    let title_w = (cap_w as f32 * 0.86).round() as i32;
    let title_l = match layout {
        EdgeLayoutPreset::Left => cap_rc.l,
        EdgeLayoutPreset::Center => cap_rc.l + (cap_w - title_w) / 2,
        EdgeLayoutPreset::Right => cap_rc.r - title_w,
    };
    if cap_rc.t - scale(7, dpi) >= rc.t + 2 {
        fill_round(
            buf,
            w,
            h,
            BoxRc { l: title_l, t: cap_rc.t - scale(7, dpi), r: title_l + title_w, b: cap_rc.t - scale(4, dpi) },
            TEXT_PRI,
            TEXT_PRI,
            1.5,
        );
    }
    let p_col = pal.colors_with_custom(custom);
    let cap_fill = lerp_rgb(lerp_rgb((12, 13, 18), p_col.bg, 0.72), p_col.stop_b, 0.16);
    let cap_bord = lerp_rgb(p_col.border, p_col.accent, 0.45);
    fill_round(buf, w, h, cap_rc, cap_fill, cap_bord, (cap_h / 2) as f32);
    let play_fill = lerp_rgb(cap_fill, p_col.accent, 0.36);
    let play_bord = lerp_rgb(p_col.accent, (255, 255, 255), 0.30);
    let btn_fill = lerp_rgb(cap_fill, p_col.accent, 0.12);
    let specs: [(i32, i32, (u8, u8, u8)); 5] = [
        (7, 10, TEXT_MUTED),
        (21, 13, ACCENT),
        (38, 10, TEXT_MUTED),
        (55, 10, TEXT_MUTED),
        (69, 10, TEXT_MUTED),
    ];
    for (ox, sw, col) in specs {
        let sh = if col == ACCENT { scale(12, dpi) } else { scale(9, dpi) };
        let pill = BoxRc { l: cx0 + scale(ox, dpi), t: cy - sh / 2, r: cx0 + scale(ox + sw, dpi), b: cy + sh / 2 };
        let fill = if col == ACCENT { play_fill } else { btn_fill };
        let bord = if col == ACCENT { play_bord } else { fill };
        fill_round(buf, w, h, pill, fill, bord, (sh / 2) as f32);
    }
    let div_x = cx0 + scale(51, dpi);
    let div_col = lerp_rgb(p_col.accent, (255, 255, 255), 0.38);
    for dy in -scale(4, dpi)..=scale(4, dpi) {
        blend_px(buf, w, h, div_x, cy + dy, div_col, 0.28);
    }
}

pub(super) fn draw_card_preview(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BoxRc,
    spec: CardPreviewSpec,
) {
    let (w, h) = dims;
    let dpi = spec.dpi;
    if rc.h() < scale(36, dpi) || rc.w() < scale(80, dpi) {
        return;
    }
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(8, dpi) as f32);
    let pw = (rc.w() as f32 * 0.44).round().clamp(scale(110, dpi) as f32, scale(210, dpi) as f32) as i32;
    let ph = (rc.h() as f32 * 0.68).round().clamp(scale(42, dpi) as f32, scale(96, dpi) as f32) as i32;
    let px = rc.l + (rc.w() - pw) / 2;
    let py = rc.t + (rc.h() - ph) / 2;
    let card = BoxRc { l: px, t: py, r: px + pw, b: py + ph };
    if spec.docked {
        let pbox = BoxRc {
            l: (px - scale(38, dpi)).max(rc.l + scale(8, dpi)),
            t: py + scale(6, dpi),
            r: px - scale(4, dpi),
            b: py + ph - scale(6, dpi),
        };
        if pbox.r > pbox.l + scale(12, dpi) {
            fill_round(buf, w, h, pbox, PILL_BG, BORDER_STRONG, scale(5, dpi) as f32);
            for y in (pbox.t + scale(6, dpi))..(pbox.b - scale(6, dpi)) {
                blend_px(buf, w, h, pbox.r + 2, y, AMBER, 0.85);
            }
        }
    }
    fill_round(buf, w, h, card, CARD_BG, BORDER_RIM, scale(8, dpi) as f32);
    fill_round(
        buf,
        w,
        h,
        BoxRc { l: card.l + scale(10, dpi), t: card.t + scale(9, dpi), r: card.l + pw / 2, b: card.t + scale(13, dpi) },
        TEXT_PRI,
        TEXT_PRI,
        2.0,
    );
    for i in 0..3 {
        let cx = (card.r - scale(12 + i * 10, dpi)) as f32;
        let cy = (card.t + scale(11, dpi)) as f32;
        fill_circle(buf, w, h, (cx, cy), scale(2, dpi) as f32 + 0.5, PILL_HOVER, BORDER_STRONG);
    }
    let spec_rc = BoxRc {
        l: card.l + scale(12, dpi),
        t: card.t + scale(22, dpi),
        r: card.r - scale(12, dpi),
        b: card.b - scale(10, dpi),
    };
    if spec_rc.b > spec_rc.t + 6 {
        draw_mini_spectrum(buf, w, h, spec_rc, spec.palette, spec.custom, dpi);
    }
    let pb_y = card.b - scale(5, dpi);
    let pb_l = card.l + scale(12, dpi);
    let pb_r = card.r - scale(12, dpi);
    let pb_mid = pb_l + ((pb_r - pb_l) * 3) / 5;
    for x in pb_l..pb_r {
        let col = if x < pb_mid { ACCENT } else { BORDER_STRONG };
        blend_px(buf, w, h, x, pb_y, col, if x < pb_mid { 0.85 } else { 0.55 });
    }
}

pub(super) fn draw_island_preview(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    pal: PaletteKind,
    custom: CustomColors,
    dpi: i32,
) {
    if rc.h() < scale(36, dpi) || rc.w() < scale(80, dpi) {
        return;
    }
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(8, dpi) as f32);
    for x in (rc.l + scale(14, dpi))..(rc.r - scale(14, dpi)) {
        blend_px(buf, w, h, x, rc.t + scale(6, dpi), BORDER_STRONG, 0.45);
    }
    let pill_w = (rc.w() as f32 * 0.42).round().clamp(scale(116, dpi) as f32, scale(200, dpi) as f32) as i32;
    let pill_h = scale(26, dpi).min((rc.h() / 2).max(scale(18, dpi)));
    let px = rc.l + (rc.w() - pill_w) / 2;
    let py = rc.t + scale(14, dpi);
    let pill = BoxRc { l: px, t: py, r: px + pill_w, b: py + pill_h };
    fill_round(buf, w, h, pill, CARD_BG, BORDER_RIM, pill_h as f32 * 0.5);
    fill_circle(
        buf,
        w,
        h,
        ((pill.l + scale(13, dpi)) as f32, (pill.t + pill.b) as f32 * 0.5),
        scale(3, dpi) as f32,
        pal.sample_color_with_custom(custom, 0.65, 0.85, 0.5),
        ACCENT,
    );
    fill_round(
        buf,
        w,
        h,
        BoxRc { l: pill.l + scale(22, dpi), t: (pill.t + pill.b) / 2 - 2, r: pill.r - scale(48, dpi), b: (pill.t + pill.b) / 2 + 2 },
        TEXT_PRI,
        TEXT_PRI,
        2.0,
    );
    let spec = BoxRc {
        l: pill.r - scale(42, dpi),
        t: pill.t + scale(6, dpi),
        r: pill.r - scale(10, dpi),
        b: pill.b - scale(6, dpi),
    };
    if spec.r > spec.l + 8 && spec.b > spec.t + 4 {
        draw_mini_spectrum(buf, w, h, spec, pal, custom, dpi);
    }
    let exp_w = (pill_w as f32 * 1.45).round().min(rc.w() as f32 - scale(28, dpi) as f32) as i32;
    let exp_t = pill.b + scale(8, dpi);
    let exp_b = (rc.b - scale(10, dpi)).min(exp_t + scale(66, dpi));
    if exp_b - exp_t >= scale(24, dpi) {
        let ex = rc.l + (rc.w() - exp_w) / 2;
        let exp_rc = BoxRc { l: ex, t: exp_t, r: ex + exp_w, b: exp_b };
        fill_round(buf, w, h, exp_rc, CARD_INSET, BORDER_SOFT_COL, scale(10, dpi) as f32);
        let spec2 = BoxRc {
            l: exp_rc.l + scale(18, dpi),
            t: exp_rc.t + scale(10, dpi),
            r: exp_rc.r - scale(18, dpi),
            b: exp_rc.b - scale(10, dpi),
        };
        if spec2.b > spec2.t + 6 {
            draw_mini_spectrum(buf, w, h, spec2, pal, custom, dpi);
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
    let r = (scale(8, dpi) as f32).min(hw).min(hh);
    for y in (fr.t - 1)..=(fr.b + 1) {
        let fy = y as f32 + 0.5;
        for x in (fr.l - 1)..=(fr.r + 1) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d.abs() < 1.25 {
                blend_px(buf, w, h, x, y, AMBER, (1.0 - d.abs() / 1.25).clamp(0.0, 1.0) * 0.9);
            }
        }
    }
}

pub(super) fn draw_check_mark(buf: &mut [u32], w: usize, h: usize, box_rc: BoxRc, color: (u8, u8, u8)) {
    let sz = (box_rc.w().min(box_rc.h()) - 2).clamp(10, 18);
    draw_icon(
        buf,
        w,
        h,
        IconId::Check,
        ((box_rc.l + box_rc.r) / 2, (box_rc.t + box_rc.b) / 2),
        sz,
        color,
        1.0,
    );
}
