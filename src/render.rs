use crate::dsp::NUM_BANDS;
use crate::scene_pack::SceneReactivity;
use crate::scenes::{
    draw_atmosphere, draw_default_frame_highlight, draw_edge_aura, draw_ferrofluid,
    draw_island_pill_bars, draw_progress_bar, SceneDrawCtx,
};
use crate::theme::{
    lerp_rgb, shade_color, CustomColors, Palette, PaletteKind, VizMode, WindowForm,
};
use std::f32::consts::PI;

const MAX_PARTICLES: usize = 52;
const MAX_RINGS: usize = 4;

#[derive(Clone, Copy)]
struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    hue_t: f32,
    alpha: f32,
}

#[derive(Clone, Copy)]
struct ShockRing {
    radius: f32,
    alpha: f32,
}

pub struct FxState {
    particles: [Particle; MAX_PARTICLES],
    rings: [ShockRing; MAX_RINGS],
    prev_bass: f32,
    ring_cooldown: f32,
    pub rain: [(f32, f32, f32); 28],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct VizAiFx {
    pub buildup: f32,
    pub drop: f32,
    pub kick_pulse: f32,
    pub drop_flash: f32,
    pub chord_shift: f32,
    pub snare_ripple: f32,
    pub hihat_roll: f32,
    pub melody_pitch: f32,
    pub track_pos_ms: u64,
    pub track_dur_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HoverButton {
    #[default]
    None,
    Gear,
    Mini,
    MediaPrev,
    MediaPlay,
    MediaStop,
    MediaNext,
}

impl FxState {
    pub fn new() -> Self {
        let mut particles = [Particle {
            x: 0.5,
            y: 0.5,
            vx: 0.0,
            vy: -0.1,
            size: 2.0,
            hue_t: 0.5,
            alpha: 0.5,
        }; MAX_PARTICLES];

        for (i, p) in particles.iter_mut().enumerate() {
            let fi = i as f32 / MAX_PARTICLES as f32;
            p.x = ((i * 73 + 17) % 1000) as f32 / 1000.0;
            p.y = ((i * 41 + 9) % 1000) as f32 / 1000.0;
            p.vx = (((i * 29) % 100) as f32 / 100.0 - 0.5) * 0.04;
            p.vy = -0.05 - fi * 0.14;
            p.size = 1.8 + ((i * 19) % 100) as f32 / 100.0 * 4.5;
            p.hue_t = fi;
            p.alpha = 0.25 + ((i * 37) % 100) as f32 / 100.0 * 0.55;
        }

        let mut rain = [(0.0f32, 0.0f32, 0.3f32); 28];
        for (i, d) in rain.iter_mut().enumerate() {
            d.0 = ((i * 67 + 13) % 1000) as f32 / 1000.0;
            d.1 = ((i * 113 + 29) % 1000) as f32 / 1000.0;
            d.2 = 0.22 + ((i * 37) % 100) as f32 / 1000.0 * 0.45;
        }

        Self {
            particles,
            rings: [ShockRing {
                radius: 0.0,
                alpha: 0.0,
            }; MAX_RINGS],
            prev_bass: 0.0,
            ring_cooldown: 0.0,
            rain,
        }
    }

    pub fn step_scene_state(&mut self, dt: f32, ai: VizAiFx) {
        for d in &mut self.rain {
            d.1 += d.2 * dt * (0.45 + ai.buildup * 1.45);
            if d.1 > 1.05 {
                d.1 = -0.05;
                d.0 = (d.0 + 0.31).rem_euclid(1.0);
            }
        }
    }

    pub fn update_with_ai(&mut self, dt: f32, bass: f32, energy: f32, ai: VizAiFx) {
        let boost = 1.0 + bass * 3.8 + energy * 1.4 + ai.drop * 1.6 + ai.kick_pulse * 0.9;
        for p in &mut self.particles {
            p.x += p.vx * dt * (1.0 + energy * 1.8 + ai.drop * 1.2);
            p.y += p.vy * dt * boost;
            if p.y < -0.06 {
                p.y = 1.06;
                p.x = (p.x + 0.37).rem_euclid(1.0);
            }
            if p.x < -0.05 {
                p.x = 1.05;
            } else if p.x > 1.05 {
                p.x = -0.05;
            }
        }

        self.ring_cooldown = (self.ring_cooldown - dt).max(0.0);
        let drop_trigger = ai.drop_flash > 0.85;
        if ((bass - self.prev_bass > 0.06 && bass > 0.28) || drop_trigger) && self.ring_cooldown <= 0.0
        {
            if let Some(slot) = self.rings.iter_mut().find(|r| r.alpha <= 0.01) {
                slot.radius = 0.0;
                slot.alpha = if drop_trigger {
                    0.92
                } else {
                    (0.45 + bass * 0.45).min(0.85)
                };
                self.ring_cooldown = if drop_trigger { 0.14 } else { 0.22 };
            }
        }
        self.prev_bass = bass;

        for r in &mut self.rings {
            if r.alpha > 0.005 {
                r.radius += dt * (1.1 + bass * 0.6);
                r.alpha = (r.alpha - dt * 1.25).max(0.0);
            }
        }
    }
}

pub struct FrameView<'a> {
    pub bands: &'a [f32; NUM_BANDS],
    pub peaks: &'a [f32; NUM_BANDS],
    pub stereo: &'a [(f32, f32)],
    pub bass: f32,
    pub mode: VizMode,
    pub window_form: WindowForm,
    pub palette: PaletteKind,
    pub custom_colors: CustomColors,
    pub phase: f32,
    pub dpi: i32,
    pub hover_anim: f32,
    pub hover_btn: HoverButton,
    pub show_media_controls: bool,
    pub is_playing: bool,
    pub mini_mode: bool,
    pub atmosphere_fx: bool,
    pub show_progress_bar: bool,
    pub timeline_hover: f32,
    pub timeline_hover_x: Option<i32>,
    pub reactivity: SceneReactivity,
    pub island_expand: f32,
    pub ai_fx: VizAiFx,
    pub fx: &'a FxState,
    pub joker: Option<&'a crate::joker::JokerState>,
    pub dancer: Option<&'a crate::dancer::DancerState>,
}

pub fn gear_button_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let top = (9.0 * scale_f).round() as i32;
    let margin = (13.0 * scale_f).round() as i32;
    let slide = ((1.0 - hover_anim.clamp(0.0, 1.0)) * (size as f32 * 6.2 + margin as f32)).round() as i32;
    let left = w - margin - size + slide;
    (left, top, left + size, top + size)
}

pub fn mini_button_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (6.0 * scale_f).round() as i32;
    let (gl, gt, _, gb) = gear_button_rect(w, dpi, hover_anim);
    let left = gl - gap - size;
    (left, gt, left + size, gb)
}

pub fn media_next_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (10.0 * scale_f).round() as i32;
    let (ml, mt, _, mb) = mini_button_rect(w, dpi, hover_anim);
    let left = ml - gap - size;
    (left, mt, left + size, mb)
}

pub fn media_play_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let (nl, nt, _, nb) = media_next_rect(w, dpi, hover_anim);
    let left = nl - gap - size;
    (left, nt, left + size, nb)
}

pub fn media_prev_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let (pl, pt, _, pb) = media_play_rect(w, dpi, hover_anim);
    let left = pl - gap - size;
    (left, pt, left + size, pb)
}

/// Returns `(prev, play_pause, stop, next)` hit rects anchored right inside expanded EdgeAura.
pub fn edge_aura_media_rects(
    w: i32,
    h: i32,
    dpi: i32,
) -> ((i32, i32, i32, i32), (i32, i32, i32, i32), (i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (28.0 * scale_f).round() as i32;
    let gap = (6.0 * scale_f).round() as i32;
    let margin = (18.0 * scale_f).round() as i32;
    let top = ((h - size) / 2 + (3.0 * scale_f).round() as i32).max(2);
    let bottom = top + size;
    let next_l = w - margin - size;
    let stop_l = next_l - gap - size;
    let play_l = stop_l - gap - size;
    let prev_l = play_l - gap - size;
    (
        (prev_l, top, prev_l + size, bottom),
        (play_l, top, play_l + size, bottom),
        (stop_l, top, stop_l + size, bottom),
        (next_l, top, next_l + size, bottom),
    )
}

pub fn draw_edge_aura_controls(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>) {
    let anim = ((view.hover_anim - 0.18) / 0.82).clamp(0.0, 1.0);
    if anim <= 0.02 || !view.show_media_controls || w < 220 {
        return;
    }
    let scale_f = (view.dpi.max(72) as f32) / 96.0;
    let pal = view.palette.colors_with_custom(view.custom_colors);
    let (prev_r, play_r, stop_r, next_r) = edge_aura_media_rects(w as i32, h as i32, view.dpi);

    let (vcx, vcy, vcol) = draw_hover_button_bg(
        buf,
        (w, h),
        prev_r,
        view.hover_btn == HoverButton::MediaPrev,
        false,
        anim,
        pal,
        scale_f,
    );
    draw_skip_icon(buf, (w, h), (vcx, vcy), -1.0, scale_f, vcol, anim);

    let (pcx, pcy, pcol) = draw_hover_button_bg(
        buf,
        (w, h),
        play_r,
        view.hover_btn == HoverButton::MediaPlay,
        view.is_playing,
        anim,
        pal,
        scale_f,
    );
    draw_play_pause_icon(buf, (w, h), (pcx, pcy), view.is_playing, scale_f, pcol, anim);

    let (scx, scy, scol) = draw_hover_button_bg(
        buf,
        (w, h),
        stop_r,
        view.hover_btn == HoverButton::MediaStop,
        false,
        anim,
        pal,
        scale_f,
    );
    draw_stop_icon(buf, (w, h), (scx, scy), scale_f, scol, anim);

    let (ncx, ncy, ncol) = draw_hover_button_bg(
        buf,
        (w, h),
        next_r,
        view.hover_btn == HoverButton::MediaNext,
        false,
        anim,
        pal,
        scale_f,
    );
    draw_skip_icon(buf, (w, h), (ncx, ncy), 1.0, scale_f, ncol, anim);
}

fn draw_stop_icon(
    buf: &mut [u32],
    dims: (usize, usize),
    center: (f32, f32),
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
) {
    let (w, h) = dims;
    let (cx, cy) = center;
    let hs = 4.1 * scale_f;
    let rad = 1.0 * scale_f;
    let r = (6.0 * scale_f).ceil() as i32;
    let y0 = (cy as i32 - r).max(0);
    let y1 = (cy as i32 + r).min(h as i32 - 1);
    let x0 = (cx as i32 - r).max(0);
    let x1 = (cx as i32 + r).min(w as i32 - 1);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d = sd_round_rect(dx, dy, 0.0, 0.0, hs, hs, rad);
            if d < 0.7 {
                blend_px(buf, w, h, x, y, col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95);
            }
        }
    }
}

#[inline]
pub fn pack_px(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn blend_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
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
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let inv = 256 - a;
    let nr = (dr * inv + color.0 as u32 * a + 128) >> 8;
    let ng = (dg * inv + color.1 as u32 * a + 128) >> 8;
    let nb = (db * inv + color.2 as u32 * a + 128) >> 8;
    buf[idx] = pack_px(nr.min(255) as u8, ng.min(255) as u8, nb.min(255) as u8);
}

#[inline]
pub fn add_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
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
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let nr = (dr + ((color.0 as u32 * a + 128) >> 8)).min(255);
    let ng = (dg + ((color.1 as u32 * a + 128) >> 8)).min(255);
    let nb = (db + ((color.2 as u32 * a + 128) >> 8)).min(255);
    buf[idx] = pack_px(nr as u8, ng as u8, nb as u8);
}

#[inline]
pub fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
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

/// Applies a silky sub-pixel anti-aliased rounded-rect alpha mask in premultiplied BGRA format
/// for `UpdateLayeredWindow`. Call AFTER all GDI `DrawTextW` calls (since GDI zeroes alpha).
pub fn apply_rounded_alpha_premul(buf: &mut [u32], w: usize, h: usize, radius: f32) {
    apply_rounded_alpha_premul_with_text_rows(buf, w, h, radius, h);
}

/// Restores opaque alpha only for the top `text_bottom_y` rows touched by GDI `DrawTextW`,
/// then applies sub-pixel premultiplied rounded-corner alpha only on the 4 corner squares.
pub fn apply_rounded_alpha_premul_with_text_rows(
    buf: &mut [u32],
    w: usize,
    h: usize,
    radius: f32,
    text_bottom_y: usize,
) {
    if w == 0 || h == 0 || buf.len() < w * h {
        return;
    }
    let text_rows = text_bottom_y.min(h);
    for y in 0..text_rows {
        let row = y * w;
        for px in &mut buf[row..row + w] {
            *px |= 0xFF00_0000;
        }
    }

    let r = radius.min((w.min(h) as f32) * 0.48);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let hw = w as f32 * 0.5;
    let hh = h as f32 * 0.5;
    let corner_band = (r + 2.0).ceil() as usize;
    let band_y = corner_band.min(h);
    let band_x = corner_band.min(w);

    let y_bot_start = h.saturating_sub(band_y).max(band_y);
    let x_right_start = w.saturating_sub(band_x).max(band_x);

    let mask_pixel = |buf: &mut [u32], x: usize, y: usize| {
        let idx = y * w + x;
        let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, r);
        let cov = (0.5 - d).clamp(0.0, 1.0);
        if cov >= 0.996 {
            buf[idx] |= 0xFF00_0000;
        } else if cov <= 0.004 {
            buf[idx] = 0;
        } else {
            let px = buf[idx];
            let a = (cov * 255.0).round() as u32;
            let pr = ((((px >> 16) & 0xFF) as f32) * cov).round() as u32;
            let pg = ((((px >> 8) & 0xFF) as f32) * cov).round() as u32;
            let pb = (((px & 0xFF) as f32) * cov).round() as u32;
            buf[idx] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
    };

    for y in (0..band_y).chain(y_bot_start..h) {
        for x in (0..band_x).chain(x_right_start..w) {
            mask_pixel(buf, x, y);
        }
    }
}

fn draw_ambient_glow(
    buf: &mut [u32],
    w: usize,
    h: usize,
    pal: Palette,
    bass: f32,
    phase: f32,
    ai: VizAiFx,
) {
    let bg_px = pack_px(pal.bg.0, pal.bg.1, pal.bg.2);

    let cx = w as f32 * (0.5 + 0.09 * (phase * 0.35).sin());
    let cy = h as f32 * 0.72;
    let max_r = (w as f32 * 0.64).max(100.0);
    let max_r2 = max_r * max_r;
    let strength = (0.14 + bass * 0.28 + ai.buildup * 0.12 + ai.drop * 0.14 + ai.drop_flash * 0.18)
        .clamp(0.0, 0.58);
    let shift = ai.chord_shift.sin() * 0.5 + 0.5;
    let shifted_glow = lerp_rgb(pal.glow, lerp_rgb(pal.accent, pal.stop_a, shift), (ai.drop * 0.35 + ai.buildup * 0.25).min(0.55));
    let glow_r = shifted_glow.0 as f32;
    let glow_g = shifted_glow.1 as f32;
    let glow_b = shifted_glow.2 as f32;
    let inv_r2 = 1.0 / max_r2;

    let mut lut = [bg_px; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let d2 = i as f32 / 255.0;
        let t = 1.0 - d2;
        let falloff = t * t * strength;
        let r = (pal.bg.0 as f32 + glow_r * falloff).min(255.0) as u8;
        let g = (pal.bg.1 as f32 + glow_g * falloff).min(255.0) as u8;
        let b = (pal.bg.2 as f32 + glow_b * falloff).min(255.0) as u8;
        *slot = pack_px(r, g, b);
    }

    for y in 0..h {
        let dy = y as f32 - cy;
        let dy2 = dy * dy;
        let row = y * w;
        if dy2 >= max_r2 {
            buf[row..row + w].fill(bg_px);
            continue;
        }
        let span = (max_r2 - dy2).sqrt();
        let x0 = (cx - span).floor().max(0.0) as usize;
        let x1 = (cx + span).ceil().min(w as f32) as usize;
        let x0 = x0.min(w);
        let x1 = x1.max(x0).min(w);

        if x0 > 0 {
            buf[row..row + x0].fill(bg_px);
        }
        for x in x0..x1 {
            let dx = x as f32 - cx;
            let d2 = (dx * dx + dy2) * inv_r2;
            let idx = (d2 * 255.0).min(255.0) as usize;
            buf[row + x] = lut[idx];
        }
        if x1 < w {
            buf[row + x1..row + w].fill(bg_px);
        }
    }
}

fn draw_bars(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32, timeline_reserve: f32) {
    let compact = (h as f32) < 150.0 * scale_f;
    let pad_x = if compact { 14.0 } else { 22.0 } * scale_f;
    let pad_top = if compact { 30.0 } else { 44.0 } * scale_f;
    let pad_bottom = (if compact { 14.0 } else { 28.0 }) * scale_f + timeline_reserve;
    let area_w = (w as f32 - pad_x * 2.0).max(20.0);
    let area_h = (h as f32 - pad_top - pad_bottom).max(20.0);
    let base_y = h as f32 - pad_bottom;

    let slot_w = area_w / NUM_BANDS as f32;
    let gap = (slot_w * 0.28).max(1.2);
    let bar_w = (slot_w - gap).max(2.0);
    let hw = bar_w * 0.5;
    let radius = hw.min(5.0 * scale_f).max(1.2);
    let cap_h = (3.0 * scale_f).max(2.0);

    let wi = w as i32;
    let hi = h as i32;

    if !compact {
        let mut smooth_e = *view.bands;
        for _ in 0..2 {
            let prev = smooth_e;
            for i in 0..NUM_BANDS {
                let l = prev[i.saturating_sub(1)];
                let r = prev[(i + 1).min(NUM_BANDS - 1)];
                smooth_e[i] = l * 0.25 + prev[i] * 0.50 + r * 0.25;
            }
        }

        let spread = (slot_w * 1.6).max(12.0 * scale_f);
        let fade_w = spread * 1.8;
        let x_start = (pad_x - spread).floor().max(0.0) as usize;
        let x_end = (pad_x + area_w + spread).ceil().min(w as f32) as usize;
        let x_end = x_end.max(x_start);

        let smoothstep = |u: f32| -> f32 {
            let c = u.clamp(0.0, 1.0);
            c * c * (3.0 - 2.0 * c)
        };

        let mut strip: Vec<((u8, u8, u8), f32)> = Vec::with_capacity(x_end - x_start);
        for x in x_start..x_end {
            let fx = x as f32 + 0.5;
            let t = ((fx - pad_x) / area_w).clamp(0.0, 1.0);
            let fidx = t * (NUM_BANDS - 1) as f32;
            let i0 = fidx.floor() as usize;
            let i1 = (i0 + 1).min(NUM_BANDS - 1);
            let frac = fidx - i0 as f32;
            let e = smooth_e[i0] * (1.0 - frac) + smooth_e[i1] * frac;

            let left_fade = smoothstep((fx - (pad_x - spread)) / fade_w);
            let right_fade = smoothstep(((pad_x + area_w + spread) - fx) / fade_w);
            let edge_fade = left_fade.min(right_fade);
            let col = shade_color(
                view.palette
                    .sample_base_color(view.custom_colors, t, view.phase),
                0.30,
            );
            strip.push((
                col,
                (0.06 + e * 0.24 + view.ai_fx.drop * 0.10 + view.ai_fx.kick_pulse * 0.08)
                    * edge_fade,
            ));
        }

        let up_h = 4.0 * scale_f;
        let down_h = 24.0 * scale_f;
        let gy0 = ((base_y - up_h).floor() as i32).max(0);
        let gy1 = ((base_y + down_h).ceil() as i32).min(hi - 1);
        for py in gy0..=gy1 {
            let dy = py as f32 + 0.5 - base_y;
            let v_fade = if dy < 0.0 {
                let u = (1.0 + dy / up_h).clamp(0.0, 1.0);
                u * u
            } else {
                let u = (1.0 - dy / down_h).clamp(0.0, 1.0);
                u * u * u
            };
            if v_fade <= 0.002 {
                continue;
            }
            for (i, &(col, inten)) in strip.iter().enumerate() {
                add_px(buf, w, h, (x_start + i) as i32, py, col, inten * v_fade);
            }
        }
    }

    for b in 0..NUM_BANDS {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let base_col = view.palette.sample_base_color(view.custom_colors, t, view.phase);
        let cx = pad_x + (b as f32 + 0.5) * slot_w;
        let punch = 1.0 + view.ai_fx.kick_pulse * 0.07 + view.ai_fx.drop_flash * 0.09;
        let bar_h = ((view.bands[b] * punch).min(1.0) * area_h).max(4.0 * scale_f);
        let hh = bar_h * 0.5;
        let cy = base_y - hh;
        let y_top = base_y - bar_h;

        let x0 = ((cx - hw - 1.5).floor() as i32).max(0);
        let x1 = ((cx + hw + 1.5).ceil() as i32).min(wi - 1);
        let y0 = ((y_top - 1.5).floor() as i32).max(0);
        let y1 = ((base_y + 1.5).ceil() as i32).min(hi - 1);
        let ix0 = ((cx - hw + 1.0).ceil() as i32).max(x0);
        let ix1 = ((cx + hw - 1.0).floor() as i32).min(x1);

        for py in y0..=y1 {
            let fy = py as f32 + 0.5;
            let v = ((base_y - fy) / area_h).clamp(0.0, 1.0);
            let col = shade_color(base_col, v);
            let packed = pack_px(col.0, col.1, col.2);
            let row = py as usize * w;

            if fy >= y_top + radius && fy <= base_y - radius && ix0 <= ix1 {
                for px in x0..ix0 {
                    let d = sd_round_rect(px as f32 + 0.5, fy, cx, cy, hw, hh, radius);
                    if d < 1.0 {
                        blend_px(buf, w, h, px, py, col, (0.75 - d).clamp(0.0, 1.0));
                    }
                }
                buf[row + ix0 as usize..=row + ix1 as usize].fill(packed);
                for px in (ix1 + 1)..=x1 {
                    let d = sd_round_rect(px as f32 + 0.5, fy, cx, cy, hw, hh, radius);
                    if d < 1.0 {
                        blend_px(buf, w, h, px, py, col, (0.75 - d).clamp(0.0, 1.0));
                    }
                }
            } else {
                for px in x0..=x1 {
                    let d = sd_round_rect(px as f32 + 0.5, fy, cx, cy, hw, hh, radius);
                    if d <= -0.25 {
                        buf[row + px as usize] = packed;
                    } else if d < 1.0 {
                        blend_px(buf, w, h, px, py, col, (0.75 - d).clamp(0.0, 1.0));
                    }
                }
            }
        }

        let peak_y = (base_y - view.peaks[b] * area_h - cap_h - 3.0 * scale_f).max(pad_top - cap_h);
        if view.peaks[b] > 0.06 && peak_y + cap_h < y_top + 0.5 {
            let pc_y = peak_y + cap_h * 0.5;
            let peak_col = shade_color(base_col, 0.95);
            let py0 = ((peak_y - 3.0).floor() as i32).max(0);
            let py1 = ((peak_y + cap_h + 3.0).ceil() as i32).min(hi - 1);
            let px0 = (x0 - 1).max(0);
            let px1 = (x1 + 1).min(wi - 1);
            for py in py0..=py1 {
                for px in px0..=px1 {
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

fn draw_mirror(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32, timeline_reserve: f32) {
    let avail_h = (h as f32 - timeline_reserve).max(40.0);
    let compact = avail_h < 140.0 * scale_f;
    let pad_x = if compact { 14.0 } else { 22.0 } * scale_f;
    let pad_y = if compact { 24.0 } else { 38.0 } * scale_f;
    let center_y = avail_h * if compact { 0.58 } else { 0.54 };
    let half_h = (avail_h * 0.5 - pad_y).max(16.0);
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
    let inv_span_scale = 1.0 / half_h;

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
        let echo_span = span * (0.62 + 0.12 * (t * 8.0 + view.phase * 1.4).sin());

        let base_col = view.palette.sample_base_color(view.custom_colors, t, view.phase);
        let echo_col = shade_color(
            view.palette
                .sample_base_color(view.custom_colors, (t + 0.22).rem_euclid(1.0), view.phase),
            0.85,
        );
        let bright_col = shade_color(base_col, 0.96);

        let y_top = (center_y - span - 5.0).max(0.0) as i32;
        let y_bot = (center_y + span + 5.0).min(h as f32 - 1.0) as i32;
        let inv_span = 1.0 / span;
        for y in y_top..=y_bot {
            let dy = (y as f32 + 0.5 - center_y).abs();
            let v = (dy * inv_span_scale).clamp(0.0, 1.0);
            let col = shade_color(base_col, 0.22 + v * 0.78);

            if dy <= span {
                let u = dy * inv_span;
                let inner_alpha = 0.24 + u * u.sqrt() * 0.44;
                blend_px(buf, w, h, x as i32, y, col, inner_alpha);
            }

            let echo_d = (dy - echo_span).abs();
            if echo_d < 1.5 {
                add_px(buf, w, h, x as i32, y, echo_col, (1.0 - echo_d / 1.5) * 0.35);
            }

            let edge_dist = (dy - span).abs();
            if edge_dist < 1.8 {
                blend_px(buf, w, h, x as i32, y, bright_col, (1.0 - edge_dist / 1.8) * 0.95);
            } else if edge_dist < 5.5 {
                add_px(buf, w, h, x as i32, y, col, (1.0 - edge_dist / 5.5) * 0.24);
            }
        }
    }

    let cy_i = center_y.round() as i32;
    let axis_col = view.palette.colors_with_custom(view.custom_colors).border;
    for x in x_start..x_end {
        blend_px(buf, w, h, x as i32, cy_i, axis_col, 0.45);
    }
}

fn draw_radial(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32, timeline_reserve: f32) {
    let avail_h = (h as f32 - timeline_reserve).max(40.0);
    let cx = w as f32 * 0.5;
    let cy = avail_h * 0.54;
    let min_dim = (w as f32).min(avail_h);
    let base_r = min_dim * 0.22 + view.bass * 10.0 * scale_f;
    let max_len = min_dim * 0.22;
    let pal = view.palette.colors_with_custom(view.custom_colors);

    // Expanding bass shockwave rings (skip empty interior chords)
    for ring in &view.fx.rings {
        if ring.alpha <= 0.01 {
            continue;
        }
        let rr = base_r + ring.radius * min_dim * 0.34;
        let r_out = rr + 2.2;
        let r_in = (rr - 2.2).max(0.0);
        let r_out2 = r_out * r_out;
        let r_in2 = r_in * r_in;
        let y0 = (cy - r_out).floor().max(0.0) as i32;
        let y1 = (cy + r_out).ceil().min(h as f32 - 1.0) as i32;
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            if dy2 >= r_out2 {
                continue;
            }
            let x_out = (r_out2 - dy2).sqrt();
            let lx0 = (cx - x_out).floor().max(0.0) as i32;
            let rx1 = (cx + x_out).ceil().min(w as f32 - 1.0) as i32;
            if dy2 < r_in2 {
                let x_in = (r_in2 - dy2).sqrt();
                let lx1 = (cx - x_in).ceil().min(w as f32 - 1.0) as i32;
                let rx0 = (cx + x_in).floor().max(0.0) as i32;
                for x in lx0..=lx1 {
                    let dx = x as f32 + 0.5 - cx;
                    let d = ((dx * dx + dy2).sqrt() - rr).abs();
                    if d < 2.2 {
                        add_px(buf, w, h, x, y, pal.accent, (1.0 - d / 2.2) * ring.alpha * 0.55);
                    }
                }
                for x in rx0..=rx1 {
                    let dx = x as f32 + 0.5 - cx;
                    let d = ((dx * dx + dy2).sqrt() - rr).abs();
                    if d < 2.2 {
                        add_px(buf, w, h, x, y, pal.accent, (1.0 - d / 2.2) * ring.alpha * 0.55);
                    }
                }
            } else {
                for x in lx0..=rx1 {
                    let dx = x as f32 + 0.5 - cx;
                    let d = ((dx * dx + dy2).sqrt() - rr).abs();
                    if d < 2.2 {
                        add_px(buf, w, h, x, y, pal.accent, (1.0 - d / 2.2) * ring.alpha * 0.55);
                    }
                }
            }
        }
    }

    // Core halo ring (skip empty interior chord)
    let halo_w = 11.0 * scale_f;
    let r_out = base_r + halo_w;
    let r_in = (base_r - halo_w).max(0.0);
    let r_out2 = r_out * r_out;
    let r_in2 = r_in * r_in;
    let inv_halo = 1.0 / halo_w;
    let halo_strength = 0.14 + view.bass * 0.18;
    let hy0 = (cy - r_out).floor().max(0.0) as i32;
    let hy1 = (cy + r_out).ceil().min(h as f32 - 1.0) as i32;
    for y in hy0..=hy1 {
        let dy = y as f32 + 0.5 - cy;
        let dy2 = dy * dy;
        if dy2 >= r_out2 {
            continue;
        }
        let x_out = (r_out2 - dy2).sqrt();
        let lx0 = (cx - x_out).floor().max(0.0) as i32;
        let rx1 = (cx + x_out).ceil().min(w as f32 - 1.0) as i32;

        let mut shade_pt = |x: i32| {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy2).sqrt();
            let ring_d = (dist - base_r).abs();
            if ring_d < 1.6 {
                blend_px(buf, w, h, x, y, pal.accent, (1.0 - ring_d / 1.6) * 0.72);
            } else if ring_d < halo_w {
                let u = 1.0 - ring_d * inv_halo;
                add_px(buf, w, h, x, y, pal.glow, u * u * halo_strength);
            }
        };

        if dy2 < r_in2 {
            let x_in = (r_in2 - dy2).sqrt();
            let lx1 = (cx - x_in).ceil().min(w as f32 - 1.0) as i32;
            let rx0 = (cx + x_in).floor().max(0.0) as i32;
            for x in lx0..=lx1 {
                shade_pt(x);
            }
            for x in rx0..=rx1 {
                shade_pt(x);
            }
        } else {
            for x in lx0..=rx1 {
                shade_pt(x);
            }
        }
    }

    let half_thick = (1.8 * scale_f).max(1.2);
    for (b, &amp) in view.bands.iter().enumerate() {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let base_col = view.palette.sample_base_color(view.custom_colors, t, view.phase);
        let glow_col = shade_color(base_col, 0.65);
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
        let sx0 = (ax.min(bx) - pad).floor().max(0.0) as i32;
        let sx1 = (ax.max(bx) + pad).ceil().min(w as f32 - 1.0) as i32;
        let sy0 = (ay.min(by) - pad).floor().max(0.0) as i32;
        let sy1 = (ay.max(by) + pad).ceil().min(h as f32 - 1.0) as i32;

        for y in sy0..=sy1 {
            for x in sx0..=sx1 {
                let (dist, seg_t) = sd_segment(x as f32 + 0.5, y as f32 + 0.5, ax, ay, bx, by);
                if dist < half_thick + 1.0 {
                    let cov = (half_thick + 0.6 - dist).clamp(0.0, 1.0);
                    let col = shade_color(base_col, 0.2 + seg_t * 0.8);
                    blend_px(buf, w, h, x, y, col, cov);
                } else if dist < half_thick + 3.0 {
                    add_px(buf, w, h, x, y, glow_col, (1.0 - (dist - half_thick) / 3.0) * 0.16);
                }
            }
        }
    }
}

fn draw_particles(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32, timeline_reserve: f32) {
    let wf = w as f32;
    let hf = h as f32;
    let avail_h = (hf - timeline_reserve).max(40.0);

    // Subtle glowing horizon wave along the bottom (above timeline when enabled)
    let base_y = avail_h * 0.88;
    let amp_h = avail_h * 0.28;
    for x in 0..w {
        let t = x as f32 / wf;
        let fidx = t * (NUM_BANDS - 1) as f32;
        let i0 = fidx.floor() as usize;
        let i1 = (i0 + 1).min(NUM_BANDS - 1);
        let frac = fidx - i0 as f32;
        let a = view.bands[i0] * (1.0 - frac) + view.bands[i1] * frac;
        let wy = base_y - a * amp_h;
        let col = view
            .palette
            .sample_color_with_custom(view.custom_colors, t, 0.85, view.phase);
        for dy in -2i32..=24 {
            let py = wy as i32 + dy;
            if dy < 0 {
                add_px(buf, w, h, x as i32, py, col, (1.0 + dy as f32 / 2.5) * 0.55);
            } else {
                add_px(buf, w, h, x as i32, py, col, (1.0 - dy as f32 / 24.0).powf(2.0) * 0.28);
            }
        }
    }

    // Neon bokeh particles pulsing with bass
    for p in &view.fx.particles {
        let px = p.x * wf;
        let py = p.y * hf;
        let r = (p.size * (0.9 + view.bass * 1.15)) * scale_f;
        let halo_r = r * 2.4;
        let col = view
            .palette
            .sample_color_with_custom(view.custom_colors, p.hue_t, 0.9, view.phase);
        let brightness = (p.alpha * (0.65 + view.bass * 0.85)).clamp(0.15, 1.0);

        let x0 = (px - halo_r).floor() as i32;
        let x1 = (px + halo_r).ceil() as i32;
        let y0 = (py - halo_r).floor() as i32;
        let y1 = (py + halo_r).ceil() as i32;
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - py;
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - px;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < r {
                    add_px(buf, w, h, x, y, (255, 255, 255), (1.0 - dist / r) * brightness * 0.5);
                    add_px(buf, w, h, x, y, col, brightness * 0.72);
                } else if dist < halo_r {
                    let f = 1.0 - (dist - r) / (halo_r - r);
                    add_px(buf, w, h, x, y, col, f * f * brightness * 0.34);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hover_button_bg(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: (i32, i32, i32, i32),
    hovered: bool,
    inverted: bool,
    anim: f32,
    pal: Palette,
    scale_f: f32,
) -> (f32, f32, (u8, u8, u8)) {
    let (w, h) = dims;
    let (left, top, right, bottom) = rc;
    let cx = (left + right) as f32 * 0.5;
    let cy = (top + bottom) as f32 * 0.5;
    let hw = (right - left) as f32 * 0.5;
    let hh = (bottom - top) as f32 * 0.5;
    let radius = 7.0 * scale_f;
    let (fill, border, icon_col, bg_alpha) = if inverted {
        (
            if hovered { (255, 255, 255) } else { (244, 244, 245) },
            if hovered { (255, 255, 255) } else { (244, 244, 245) },
            (9, 9, 11),
            0.96,
        )
    } else if hovered {
        ((38, 38, 43), (88, 88, 96), (255, 255, 255), 0.94)
    } else {
        ((20, 20, 23), (39, 39, 43), pal.text, 0.84)
    };

    for y in (top - 2)..=(bottom + 2) {
        let fy = y as f32 + 0.5;
        for x in (left - 2)..=(right + 2) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, radius);
            if d < 1.0 {
                let cov = (0.7 - d).clamp(0.0, 1.0) * anim;
                blend_px(buf, w, h, x, y, fill, cov * bg_alpha);
                if d.abs() < 1.0 {
                    blend_px(buf, w, h, x, y, border, (1.0 - d.abs()).clamp(0.0, 1.0) * anim * 0.9);
                }
            }
        }
    }
    (cx, cy, icon_col)
}

fn draw_hover_controls(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32) {
    let anim = view.hover_anim.clamp(0.0, 1.0);
    if anim <= 0.02 {
        return;
    }
    let pal = view.palette.colors_with_custom(view.custom_colors);

    // 1. Settings gear button
    let gr = gear_button_rect(w as i32, view.dpi, anim);
    let (gcx, gcy, gcol) = draw_hover_button_bg(
        buf,
        (w, h),
        gr,
        view.hover_btn == HoverButton::Gear,
        false,
        anim,
        pal,
        scale_f,
    );
    for y in (gr.1)..=(gr.3) {
        let dy = y as f32 + 0.5 - gcy;
        for x in (gr.0)..=(gr.2) {
            let dx = x as f32 + 0.5 - gcx;
            let r = (dx * dx + dy * dy).sqrt();
            let outer_r = 7.0 * scale_f;
            let inner_r = 5.1 * scale_f;
            let hole_r = 2.4 * scale_f;
            if r < outer_r + 1.5 {
                let ang = dy.atan2(dx);
                let tooth = ((ang * 8.0).cos() * 0.5 + 0.5).powf(2.2);
                let gear_r = inner_r + tooth * (outer_r - inner_r);
                let cov = (gear_r + 0.6 - r).clamp(0.0, 1.0) * (r - hole_r + 0.6).clamp(0.0, 1.0);
                if cov > 0.01 {
                    blend_px(buf, w, h, x, y, gcol, cov * anim * 0.95);
                }
            }
        }
    }

    // 2. Mini-mode toggle button (clean framed rectangle icon)
    let mr = mini_button_rect(w as i32, view.dpi, anim);
    let (mcx, mcy, mcol) = draw_hover_button_bg(
        buf,
        (w, h),
        mr,
        view.hover_btn == HoverButton::Mini,
        view.mini_mode,
        anim,
        pal,
        scale_f,
    );
    let (outer_hw, outer_hh) = (6.0 * scale_f, 4.5 * scale_f);
    for y in (mr.1)..=(mr.3) {
        let fy = y as f32 + 0.5;
        for x in (mr.0)..=(mr.2) {
            let fx = x as f32 + 0.5;
            let d = sd_round_rect(fx, fy, mcx, mcy, outer_hw, outer_hh, 1.8 * scale_f);
            if d.abs() < 1.05 {
                blend_px(buf, w, h, x, y, mcol, (1.0 - d.abs() / 1.05).clamp(0.0, 1.0) * anim * 0.92);
            }
            // Small filled inner corner pip indicating shrink/expand
            let pip_x = if view.mini_mode { mcx - 2.0 * scale_f } else { mcx + 2.2 * scale_f };
            let pip_y = if view.mini_mode { mcy - 1.0 * scale_f } else { mcy + 1.2 * scale_f };
            let pd = sd_round_rect(fx, fy, pip_x, pip_y, 2.0 * scale_f, 1.6 * scale_f, 0.8 * scale_f);
            if pd < 0.7 {
                blend_px(buf, w, h, x, y, mcol, (0.7 - pd).clamp(0.0, 1.0) * anim * 0.95);
            }
        }
    }

    // 3. Compact SMTC media controls (Prev / Play-Pause / Next)
    if view.show_media_controls && w >= (250.0 * scale_f).round() as usize {
        let nr = media_next_rect(w as i32, view.dpi, anim);
        let (ncx, ncy, ncol) = draw_hover_button_bg(
            buf,
            (w, h),
            nr,
            view.hover_btn == HoverButton::MediaNext,
            false,
            anim,
            pal,
            scale_f,
        );
        draw_skip_icon(buf, (w, h), (ncx, ncy), 1.0, scale_f, ncol, anim);

        let pr = media_play_rect(w as i32, view.dpi, anim);
        let (pcx, pcy, pcol) = draw_hover_button_bg(
            buf,
            (w, h),
            pr,
            view.hover_btn == HoverButton::MediaPlay,
            view.is_playing,
            anim,
            pal,
            scale_f,
        );
        draw_play_pause_icon(buf, (w, h), (pcx, pcy), view.is_playing, scale_f, pcol, anim);

        let vr = media_prev_rect(w as i32, view.dpi, anim);
        let (vcx, vcy, vcol) = draw_hover_button_bg(
            buf,
            (w, h),
            vr,
            view.hover_btn == HoverButton::MediaPrev,
            false,
            anim,
            pal,
            scale_f,
        );
        draw_skip_icon(buf, (w, h), (vcx, vcy), -1.0, scale_f, vcol, anim);
    }
}

fn draw_play_pause_icon(
    buf: &mut [u32],
    dims: (usize, usize),
    center: (f32, f32),
    is_playing: bool,
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
) {
    let (w, h) = dims;
    let (cx, cy) = center;
    let half_h = 4.5 * scale_f;
    let r = (6.0 * scale_f).ceil() as i32;
    let y0 = (cy as i32 - r).max(0);
    let y1 = (cy as i32 + r).min(h as i32 - 1);
    let x0 = (cx as i32 - r).max(0);
    let x1 = (cx as i32 + r).min(w as i32 - 1);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            if is_playing {
                let d1 = sd_round_rect(dx, dy, -2.2 * scale_f, 0.0, 1.35 * scale_f, half_h, 0.6 * scale_f);
                let d2 = sd_round_rect(dx, dy, 2.2 * scale_f, 0.0, 1.35 * scale_f, half_h, 0.6 * scale_f);
                let d = d1.min(d2);
                if d < 0.7 {
                    blend_px(buf, w, h, x, y, col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95);
                }
            } else {
                let tri_left = -3.0 * scale_f;
                let tri_right = 4.2 * scale_f;
                if dx >= tri_left - 0.8 && dx <= tri_right + 0.8 {
                    let t = ((dx - tri_left) / (tri_right - tri_left)).clamp(0.0, 1.0);
                    let lim = half_h * (1.0 - t);
                    let d = (dy.abs() - lim).max(tri_left - dx).max(dx - tri_right);
                    if d < 0.7 {
                        blend_px(buf, w, h, x, y, col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95);
                    }
                }
            }
        }
    }
}

fn draw_skip_icon(
    buf: &mut [u32],
    dims: (usize, usize),
    center: (f32, f32),
    dir: f32,
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
) {
    let (w, h) = dims;
    let (cx, cy) = center;
    let half_h = 4.2 * scale_f;
    let r = (7.0 * scale_f).ceil() as i32;
    let y0 = (cy as i32 - r).max(0);
    let y1 = (cy as i32 + r).min(h as i32 - 1);
    let x0 = (cx as i32 - r).max(0);
    let x1 = (cx as i32 + r).min(w as i32 - 1);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx) * dir;
            let tri_left = -4.2 * scale_f;
            let tri_right = 1.6 * scale_f;
            let t = ((dx - tri_left) / (tri_right - tri_left)).clamp(0.0, 1.0);
            let d_tri = (dy.abs() - half_h * (1.0 - t)).max(tri_left - dx).max(dx - tri_right);
            let d_bar = sd_round_rect(dx, dy, 3.0 * scale_f, 0.0, 0.95 * scale_f, half_h, 0.4 * scale_f);
            let d = d_tri.min(d_bar);
            if d < 0.7 {
                blend_px(buf, w, h, x, y, col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95);
            }
        }
    }
}

fn draw_rounded_border(buf: &mut [u32], w: usize, h: usize, pal: Palette, radius: f32, ai: VizAiFx) {
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let hw = w as f32 * 0.5 - 0.8;
    let hh = h as f32 * 0.5 - 0.8;
    let border_band = (radius + 3.0).ceil() as usize;
    let band_y = border_band.min(h);
    let band_x = border_band.min(w);
    let y_bot_start = h.saturating_sub(band_y).max(band_y);
    let x_right_start = w.saturating_sub(band_x).max(band_x);
    let accent_mix = (ai.drop_flash * 0.72 + ai.kick_pulse * 0.28 + ai.buildup * 0.22).clamp(0.0, 0.88);
    let border_col = lerp_rgb(pal.border, pal.accent, accent_mix);
    let base_alpha = 0.85 + accent_mix * 0.12;

    let mut shade_border = |x: usize, y: usize| {
        let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, radius);
        if d.abs() < 1.1 {
            let cov = (1.0 - d.abs() / 1.1).clamp(0.0, 1.0) * base_alpha;
            blend_px(buf, w, h, x as i32, y as i32, border_col, cov);
        }
    };

    for y in (0..band_y).chain(y_bot_start..h) {
        for x in (0..band_x).chain(x_right_start..w) {
            shade_border(x, y);
        }
    }
    let top_edge = 2.min(band_y);
    let bot_edge = h.saturating_sub(2).max(y_bot_start);
    for y in (0..top_edge).chain(bot_edge..h) {
        for x in band_x..x_right_start {
            shade_border(x, y);
        }
    }
    let left_edge = 2.min(band_x);
    let right_edge = w.saturating_sub(2).max(x_right_start);
    for y in band_y..y_bot_start {
        for x in (0..left_edge).chain(right_edge..w) {
            shade_border(x, y);
        }
    }
}

pub fn draw_bottom_scrim(buf: &mut [u32], w: usize, h: usize, pal: Palette, scale_f: f32) {
    let band_h = (36.0 * scale_f).round().max(1.0) as usize;
    let y0 = h.saturating_sub(band_h);
    let span = (h - y0).max(1) as f32;
    for y in y0..h {
        let t = (y - y0) as f32 / span;
        let alpha = if t < 0.45 {
            (t / 0.45) * 0.72
        } else {
            0.72 + ((t - 0.45) / 0.55) * 0.18
        };
        for x in 0..w {
            blend_px(buf, w, h, x as i32, y as i32, pal.bg, alpha);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn composite_text_mask(
    buf: &mut [u32],
    w: usize,
    h: usize,
    mask: &[u32],
    mw: usize,
    mh: usize,
    dst_y0: i32,
    clip_y0: i32,
    clip_y1: i32,
    scan_x0: usize,
    scan_x1: usize,
    color: (u8, u8, u8),
    alpha: f32,
    shadow_col: Option<(u8, u8, u8)>,
) {
    if alpha <= 0.005 || w == 0 || h == 0 || mw == 0 || mh == 0 {
        return;
    }
    let sx0 = scan_x0.min(mw);
    let sx1 = scan_x1.min(mw).min(w);
    if sx0 >= sx1 {
        return;
    }
    let c0 = clip_y0.max(0);
    let c1 = clip_y1.min(h as i32);
    if c0 >= c1 {
        return;
    }
    if let Some(scol) = shadow_col {
        for my in 0..mh {
            let dy = dst_y0 + my as i32 + 1;
            if dy < c0 || dy >= c1 {
                continue;
            }
            let mrow = my * mw;
            for mx in sx0..sx1 {
                let cov = (mask[mrow + mx] & 0xFF) as f32 / 255.0;
                if cov > 0.01 {
                    blend_px(buf, w, h, mx as i32 + 1, dy, scol, cov * 0.50 * alpha);
                }
            }
        }
    }
    for my in 0..mh {
        let dy = dst_y0 + my as i32;
        if dy < c0 || dy >= c1 {
            continue;
        }
        let mrow = my * mw;
        for mx in sx0..sx1 {
            let cov = (mask[mrow + mx] & 0xFF) as f32 / 255.0;
            if cov > 0.01 {
                blend_px(buf, w, h, mx as i32, dy, color, cov * alpha);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn composite_karaoke_mask(
    buf: &mut [u32],
    w: usize,
    h: usize,
    mask: &[u32],
    mw: usize,
    mh: usize,
    dst_y0: i32,
    clip_y0: i32,
    clip_y1: i32,
    text_left: f32,
    text_w: f32,
    progress: f32,
    enter: f32,
    scale_f: f32,
    pal: Palette,
) {
    if w == 0 || h == 0 || mw == 0 || mh == 0 || text_w <= 0.0 {
        return;
    }
    let c0 = clip_y0.max(0);
    let c1 = clip_y1.min(h as i32);
    if c0 >= c1 {
        return;
    }
    let p = progress.clamp(0.0, 1.0);
    let ent = enter.clamp(0.0, 1.0);
    let base_alpha = (0.28 * ent.max(0.45)).clamp(0.0, 1.0);
    let lit_alpha = (0.72 + 0.28 * ent).clamp(0.0, 1.0);
    let feather = (36.0 * scale_f).min(text_w * 0.24).max(12.0 * scale_f);
    let clear_x = text_left + (text_w + feather) * p;
    let glow_col = lerp_rgb(pal.text, pal.accent, 0.45);
    let lit_col = lerp_rgb(pal.text, (255, 255, 255), 0.35);

    let sx0 = (text_left.floor() as i32 - 2).clamp(0, mw as i32) as usize;
    let sx1 = ((text_left + text_w).ceil() as i32 + 2)
        .clamp(0, mw as i32)
        .min(w as i32) as usize;
    if sx0 >= sx1 {
        return;
    }

    // Pass 1: subtle drop shadow and soft glow halo on the sung portion
    for my in 0..mh {
        let dy = dst_y0 + my as i32;
        if dy < c0 - 1 || dy > c1 {
            continue;
        }
        let mrow = my * mw;
        for mx in sx0..sx1 {
            let cov = (mask[mrow + mx] & 0xFF) as f32 / 255.0;
            if cov <= 0.01 {
                continue;
            }
            let sdy = dy + 1;
            if sdy >= c0 && sdy < c1 {
                blend_px(buf, w, h, mx as i32 + 1, sdy, pal.bg, cov * 0.52);
            }
            if p > 0.001 {
                let lit_t = ((clear_x - (mx as f32 + 0.5)) / feather).clamp(0.0, 1.0);
                if lit_t > 0.01 {
                    let ga = 0.12 * ent * lit_t * cov;
                    for (ox, oy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                        let gy = dy + oy;
                        if gy >= c0 && gy < c1 {
                            add_px(buf, w, h, mx as i32 + ox, gy, glow_col, ga);
                        }
                    }
                }
            }
        }
    }

    // Pass 2: crisp foreground text with soft-feathered left-to-right sweep
    for my in 0..mh {
        let dy = dst_y0 + my as i32;
        if dy < c0 || dy >= c1 {
            continue;
        }
        let mrow = my * mw;
        for mx in sx0..sx1 {
            let cov = (mask[mrow + mx] & 0xFF) as f32 / 255.0;
            if cov <= 0.01 {
                continue;
            }
            let lit_t = if p > 0.001 {
                ((clear_x - (mx as f32 + 0.5)) / feather).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let col = lerp_rgb(pal.text, lit_col, lit_t);
            let a = base_alpha + (lit_alpha - base_alpha) * lit_t;
            blend_px(buf, w, h, mx as i32, dy, col, cov * a);
        }
    }
}

fn render_mode_layer(
    buf: &mut [u32],
    w: usize,
    h: usize,
    view: &FrameView<'_>,
    mode: VizMode,
    scale_f: f32,
    scene_ctx: &SceneDrawCtx<'_>,
) {
    let tr = scene_ctx.timeline_reserve;
    match mode {
        VizMode::Bars => draw_bars(buf, w, h, view, scale_f, tr),
        VizMode::Mirror => draw_mirror(buf, w, h, view, scale_f, tr),
        VizMode::Radial => draw_radial(buf, w, h, view, scale_f, tr),
        VizMode::Particles => draw_particles(buf, w, h, view, scale_f, tr),
        VizMode::Ferrofluid => draw_ferrofluid(buf, w, h, scene_ctx),
    }
}

#[cfg(test)]
pub fn render_frame_pixels(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>) {
    render_frame_pixels_with_crossfade(buf, w, h, view, None);
}

pub fn render_frame_pixels_with_crossfade(
    buf: &mut [u32],
    w: usize,
    h: usize,
    view: &FrameView<'_>,
    crossfade: Option<(VizMode, f32, &mut Vec<u32>)>,
) {
    if w == 0 || h == 0 || buf.len() < w * h {
        return;
    }
    let scale_f = (view.dpi.max(72) as f32) / 96.0;
    let pal = view.palette.colors_with_custom(view.custom_colors);
    let is_edge = view.window_form == WindowForm::EdgeAura;
    let island_collapsed =
        view.window_form == WindowForm::DynamicIsland && view.island_expand < 0.35;
    let timeline_reserve = if view.show_progress_bar && !is_edge && !island_collapsed && h >= 110 {
        10.0 * scale_f
    } else {
        0.0
    };
    let scene_ctx = SceneDrawCtx {
        bands: view.bands,
        stereo: view.stereo,
        bass: view.bass,
        phase: view.phase,
        palette: view.palette,
        custom_colors: view.custom_colors,
        pal,
        scale_f,
        timeline_reserve,
        ai: view.ai_fx,
        reactivity: view.reactivity,
        fx: view.fx,
    };

    if is_edge {
        draw_edge_aura(buf, w, h, &scene_ctx);
        return;
    }

    let radius = if view.window_form == WindowForm::DynamicIsland {
        (h as f32 * 0.48).min(24.0 * scale_f)
    } else {
        (18.0 * scale_f).min((w.min(h) as f32) * 0.45)
    };

    draw_ambient_glow(buf, w, h, pal, view.bass, view.phase, view.ai_fx);

    if island_collapsed {
        draw_island_pill_bars(buf, w, h, &scene_ctx);
        draw_default_frame_highlight(buf, w, h, &scene_ctx);
        draw_rounded_border(buf, w, h, pal, radius, view.ai_fx);
        return;
    }

    if let Some((prev_mode, prev_alpha, scratch)) = crossfade {
        let len = w * h;
        let a = prev_alpha.clamp(0.0, 1.0);
        if prev_mode != view.mode && a > 0.01 {
            if scratch.len() < len {
                scratch.resize(len, 0);
            }
            scratch[..len].copy_from_slice(&buf[..len]);
            render_mode_layer(&mut scratch[..len], w, h, view, prev_mode, scale_f, &scene_ctx);
            render_mode_layer(buf, w, h, view, view.mode, scale_f, &scene_ctx);
            let inv_a = 1.0 - a;
            for (d, &s) in buf[..len].iter_mut().zip(&scratch[..len]) {
                let dr = ((*d >> 16) & 0xFF) as f32;
                let dg = ((*d >> 8) & 0xFF) as f32;
                let db = (*d & 0xFF) as f32;
                let sr = ((s >> 16) & 0xFF) as f32;
                let sg = ((s >> 8) & 0xFF) as f32;
                let sb = (s & 0xFF) as f32;
                let r = (dr * inv_a + sr * a).min(255.0) as u32;
                let g = (dg * inv_a + sg * a).min(255.0) as u32;
                let b = (db * inv_a + sb * a).min(255.0) as u32;
                *d = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        } else {
            render_mode_layer(buf, w, h, view, view.mode, scale_f, &scene_ctx);
        }
    } else {
        render_mode_layer(buf, w, h, view, view.mode, scale_f, &scene_ctx);
    }

    if view.atmosphere_fx {
        draw_atmosphere(buf, w, h, &scene_ctx);
    }

    if let Some(joker) = view.joker {
        joker.draw(buf, w, h, scale_f, pal);
    }

    if let Some(dancer) = view.dancer {
        dancer.draw(buf, w, h, scale_f, pal);
    }

    if view.show_progress_bar {
        draw_progress_bar(
            buf,
            w,
            h,
            view.dpi,
            view.ai_fx.track_pos_ms,
            view.ai_fx.track_dur_ms,
            pal,
            view.timeline_hover,
            view.timeline_hover_x,
        );
    }

    draw_default_frame_highlight(buf, w, h, &scene_ctx);
    draw_hover_controls(buf, w, h, view, scale_f);
    draw_rounded_border(buf, w, h, pal, radius, view.ai_fx);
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
        let mut fx = FxState::new();
        fx.update_with_ai(0.016, 0.6, 0.5, VizAiFx::default());

        let modes = [
            VizMode::Bars,
            VizMode::Mirror,
            VizMode::Radial,
            VizMode::Particles,
            VizMode::Ferrofluid,
        ];
        let pals = [
            PaletteKind::Mono,
            PaletteKind::Titanium,
            PaletteKind::Aurora,
            PaletteKind::Solar,
            PaletteKind::Ocean,
            PaletteKind::Cover,
        ];
        let custom = CustomColors::default();

        for mode in modes {
            for pal in pals {
                let view = FrameView {
                    bands: &bands,
                    peaks: &peaks,
                    stereo: &[],
                    bass: 0.5,
                    mode,
                    window_form: WindowForm::Card,
                    palette: pal,
                    custom_colors: custom,
                    phase: 1.2,
                    dpi: 96,
                    hover_anim: 1.0,
                    hover_btn: HoverButton::Gear,
                    show_media_controls: true,
                    is_playing: true,
                    mini_mode: false,
                    atmosphere_fx: false,
                    show_progress_bar: false,
                    timeline_hover: 0.0,
                    timeline_hover_x: None,
                    reactivity: SceneReactivity::default(),
                    island_expand: 1.0,
                    ai_fx: VizAiFx::default(),
                    fx: &fx,
                    joker: None,
                    dancer: None,
                };
                render_frame_pixels(&mut buf, w, h, &view);
                apply_rounded_alpha_premul(&mut buf, w, h, 18.0);
                let corner_alpha = (buf[0] >> 24) & 0xFF;
                let center_alpha = (buf[(h / 2) * w + (w / 2)] >> 24) & 0xFF;
                assert_eq!(corner_alpha, 0);
                assert_eq!(center_alpha, 255);
            }
        }
    }

    #[test]
    fn large_frame_and_text_row_mask_are_valid() {
        let w = 1600usize;
        let h = 900usize;
        let mut buf = vec![0u32; w * h];
        let mut bands = [0.0f32; NUM_BANDS];
        let mut peaks = [0.0f32; NUM_BANDS];
        for i in 0..NUM_BANDS {
            bands[i] = ((i as f32) / NUM_BANDS as f32).cos().abs() * 0.9;
            peaks[i] = (bands[i] + 0.08).min(1.0);
        }
        let mut fx = FxState::new();
        fx.update_with_ai(0.016, 0.7, 0.6, VizAiFx::default());

        for mode in [
            VizMode::Bars,
            VizMode::Mirror,
            VizMode::Radial,
            VizMode::Particles,
            VizMode::Ferrofluid,
        ] {
            let view = FrameView {
                bands: &bands,
                peaks: &peaks,
                stereo: &[],
                bass: 0.7,
                mode,
                window_form: WindowForm::Card,
                palette: PaletteKind::Aurora,
                custom_colors: CustomColors::default(),
                phase: 0.8,
                dpi: 96,
                hover_anim: 1.0,
                hover_btn: HoverButton::Mini,
                show_media_controls: true,
                is_playing: false,
                mini_mode: false,
                atmosphere_fx: true,
                show_progress_bar: true,
                timeline_hover: 0.7,
                timeline_hover_x: Some(800),
                reactivity: SceneReactivity::default(),
                island_expand: 1.0,
                ai_fx: VizAiFx {
                    track_pos_ms: 45_000,
                    track_dur_ms: 180_000,
                    ..Default::default()
                },
                fx: &fx,
                joker: None,
                dancer: None,
            };
            render_frame_pixels(&mut buf, w, h, &view);
            // Simulate GDI zeroing alpha in top strip
            buf[10 * w + 100] &= 0x00FF_FFFF;
            apply_rounded_alpha_premul_with_text_rows(&mut buf, w, h, 18.0, 38);
            assert_eq!((buf[0] >> 24) & 0xFF, 0);
            assert_eq!((buf[10 * w + 100] >> 24) & 0xFF, 255);
            assert_eq!((buf[(h / 2) * w + (w / 2)] >> 24) & 0xFF, 255);
        }
    }

    #[test]
    fn karaoke_mask_and_soft_floor_shadow_render_cleanly() {
        let w = 240usize;
        let h = 160usize;
        let mut buf = vec![pack_px(10, 12, 18); w * h];
        let mut mask = vec![0u32; w * 24];
        for y in 4..20 {
            for x in 20..220 {
                mask[y * w + x] = 0x00FF_FFFF;
            }
        }
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        composite_karaoke_mask(
            &mut buf, w, h, &mask, w, 24, 30, 0, h as i32, 20.0, 200.0, 0.5, 1.0, 1.0, pal,
        );
        let luma = |px: u32| ((px >> 16) & 0xFF) + ((px >> 8) & 0xFF) + (px & 0xFF);
        assert!(luma(buf[40 * w + 40]) > luma(buf[40 * w + 200]) + 100);

        let mut bar_buf = vec![0u32; 400 * 200];
        let bands = [0.65f32; NUM_BANDS];
        let peaks = [0.75f32; NUM_BANDS];
        let fx = FxState::new();
        let view = FrameView {
            bands: &bands,
            peaks: &peaks,
            stereo: &[],
            bass: 0.6,
            mode: VizMode::Bars,
            window_form: WindowForm::Card,
            palette: PaletteKind::Solar,
            custom_colors: CustomColors::default(),
            phase: 0.2,
            dpi: 96,
            hover_anim: 0.0,
            hover_btn: HoverButton::None,
            show_media_controls: false,
            is_playing: false,
            mini_mode: false,
            atmosphere_fx: false,
            show_progress_bar: false,
            timeline_hover: 0.0,
            timeline_hover_x: None,
            reactivity: SceneReactivity::default(),
            island_expand: 1.0,
            ai_fx: VizAiFx::default(),
            fx: &fx,
            joker: None,
            dancer: None,
        };
        draw_ambient_glow(&mut bar_buf, 400, 200, pal, 0.6, 0.2, VizAiFx::default());
        let bg_sample = bar_buf[180 * 400 + 200];
        draw_bars(&mut bar_buf, 400, 200, &view, 1.0, 0.0);
        let glow_sample = bar_buf[180 * 400 + 200];
        assert_eq!((glow_sample >> 24) & 0xFF, 255);
        assert!(luma(glow_sample) > luma(bg_sample));
    }

    #[test]
    fn media_button_rects_fit_and_never_overlap() {
        for dpi in [96, 120, 144] {
            for base_w in [660, 340] {
                let w = (base_w * dpi + 48) / 96;
                let rects = [
                    media_prev_rect(w, dpi, 1.0),
                    media_play_rect(w, dpi, 1.0),
                    media_next_rect(w, dpi, 1.0),
                    mini_button_rect(w, dpi, 1.0),
                    gear_button_rect(w, dpi, 1.0),
                ];
                for &(l, t, r, b) in &rects {
                    assert!(l >= 0 && t >= 0 && r <= w && l < r && t < b);
                }
                for pair in rects.windows(2) {
                    assert!(pair[0].2 <= pair[1].0, "overlap between {pair:?}");
                }
            }
            let ew = (1920 * dpi + 48) / 96;
            let eh = (56 * dpi + 48) / 96;
            let (ep, epl, es, en) = edge_aura_media_rects(ew, eh, dpi);
            let erects = [ep, epl, es, en];
            for &(l, t, r, b) in &erects {
                assert!(l >= 0 && t >= 0 && r <= ew && b <= eh && l < r && t < b);
            }
            for pair in erects.windows(2) {
                assert!(pair[0].2 <= pair[1].0, "EdgeAura overlap between {pair:?}");
            }
        }
    }
}
