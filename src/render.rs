use crate::media::RepeatMode;
use crate::dsp::NUM_BANDS;
use crate::scene_pack::SceneReactivity;
use crate::scenes::{
    blend_premul_px, blend_premul_px_q8, draw_atmosphere, draw_default_frame_highlight,
    draw_edge_aura, draw_ferrofluid, draw_island_pill_bars, draw_progress_bar, ProgressBarSpec,
    SceneDrawCtx,
};
use crate::theme::{
    lerp_rgb, shade_color, CustomColors, EdgeLayoutPreset, Palette, PaletteKind, VizMode,
    WindowForm,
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
    MediaNext,
    MediaRepeat,
    VolumeMute,
    EdgeGear,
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
    pub edge_layout: EdgeLayoutPreset,
    pub edge_intensity_pct: u8,
    pub palette: PaletteKind,
    pub custom_colors: CustomColors,
    pub phase: f32,
    pub dpi: i32,
    pub hover_anim: f32,
    pub hover_btn: HoverButton,
    pub show_media_controls: bool,
    pub is_playing: bool,
    pub show_repeat: bool,
    pub repeat_mode: RepeatMode,
    pub mini_mode: bool,
    pub volume_level: f32,
    pub volume_muted: bool,
    pub vol_popup_open: bool,
    pub atmosphere_fx: bool,
    pub show_progress_bar: bool,
    pub timeline_hover: f32,
    pub timeline_hover_x: Option<i32>,
    pub reactivity: SceneReactivity,
    pub island_expand: f32,
    pub ai_fx: VizAiFx,
    pub fx: &'a FxState,
    pub joker: Option<&'a crate::joker::JokerState>,
    pub dancers: &'a [crate::dancer::DancerState],
}

pub fn gear_button_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let top = (9.0 * scale_f).round() as i32;
    let margin = (13.0 * scale_f).round() as i32;
    // Short subtle slide with fade-in instead of 237px sweep (stable hitboxes & text layout)
    let slide = ((1.0 - hover_anim.clamp(0.0, 1.0)) * (10.0 * scale_f)).round() as i32;
    let left = w - margin - size + slide;
    (left, top, left + size, top + size)
}

pub fn shift_btn_rect_x(rc: BtnRect, dx: i32) -> BtnRect {
    (rc.0 + dx, rc.1, rc.2 + dx, rc.3)
}

pub fn island_controls_shift_x(dpi: i32) -> i32 {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    (26.0 * scale_f).round() as i32 + (10.0 * scale_f).round() as i32
}

pub fn mini_button_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (6.0 * scale_f).round() as i32;
    let (gl, gt, _, gb) = gear_button_rect(w, dpi, hover_anim);
    let left = gl - gap - size;
    (left, gt, left + size, gb)
}

pub fn media_volume_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (10.0 * scale_f).round() as i32;
    let (ml, mt, _, mb) = mini_button_rect(w, dpi, hover_anim);
    let left = ml - gap - size;
    (left, mt, left + size, mb)
}

pub fn media_repeat_rect(w: i32, dpi: i32, hover_anim: f32) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let (vl, vt, _, vb) = media_volume_rect(w, dpi, hover_anim);
    let left = vl - gap - size;
    (left, vt, left + size, vb)
}

pub fn media_next_rect(
    w: i32,
    dpi: i32,
    hover_anim: f32,
    show_repeat: bool,
) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let (rl, rt, _, rb) = if show_repeat {
        media_repeat_rect(w, dpi, hover_anim)
    } else {
        media_volume_rect(w, dpi, hover_anim)
    };
    let left = rl - gap - size;
    (left, rt, left + size, rb)
}

pub fn media_play_rect(
    w: i32,
    dpi: i32,
    hover_anim: f32,
    show_repeat: bool,
) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let (nl, nt, _, nb) = media_next_rect(w, dpi, hover_anim, show_repeat);
    let left = nl - gap - size;
    (left, nt, left + size, nb)
}

pub fn media_prev_rect(
    w: i32,
    dpi: i32,
    hover_anim: f32,
    show_repeat: bool,
) -> (i32, i32, i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (26.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let (pl, pt, _, pb) = media_play_rect(w, dpi, hover_anim, show_repeat);
    let left = pl - gap - size;
    (left, pt, left + size, pb)
}

pub type BtnRect = (i32, i32, i32, i32);

pub fn show_edge_aura_time(w: i32, dpi: i32) -> bool {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    w >= (560.0 * scale_f).round() as i32
}

/// Height of the expanded bottom EdgeAura ribbon band (title + capsule controls + seek bar).
pub fn edge_aura_ribbon_max_h(dpi: i32) -> i32 {
    (88 * dpi + 48) / 96
}

/// Top/bottom Y bounds for the circular buttons row inside the floating EdgeAura capsule.
/// Anchors to the bottom ribbon band even when the layered window extends upward for subtitles.
pub fn edge_aura_top_row_y(h: i32, dpi: i32) -> (i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (30.0 * scale_f).round() as i32;
    let bottom_pad = (23.0 * scale_f).round() as i32;
    let bottom = (h - bottom_pad).max(size + 2);
    (bottom - size, bottom)
}

/// Top/bottom Y bounds for the track title row floating directly above the EdgeAura capsule.
pub fn edge_aura_title_row_y(h: i32, dpi: i32) -> (i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let (btn_t, _) = edge_aura_top_row_y(h, dpi);
    let cap_pad_y = (5.0 * scale_f).round() as i32;
    let gap = (6.0 * scale_f).round() as i32;
    let title_h = (20.0 * scale_f).round() as i32;
    let bottom = (btn_t - cap_pad_y - gap).max(title_h);
    (bottom - title_h, bottom)
}

pub fn edge_aura_gear_rect(w: i32, h: i32, dpi: i32) -> BtnRect {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (30.0 * scale_f).round() as i32;
    let pad_r = (24.0 * scale_f).round() as i32;
    let (top, bottom) = edge_aura_top_row_y(h, dpi);
    let right = w - pad_r;
    (right - size, top, right, bottom)
}

#[derive(Debug, Clone, Copy)]
pub struct EdgeAuraMediaRects {
    pub prev: BtnRect,
    pub play: BtnRect,
    pub next: BtnRect,
    pub repeat: Option<BtnRect>,
    pub volume: BtnRect,
}

/// Returns `(prev, play_pause, next, [repeat], volume)` hit rects inside the EdgeAura capsule.
pub fn edge_aura_media_rects(
    w: i32,
    h: i32,
    dpi: i32,
    show_repeat: bool,
    layout: EdgeLayoutPreset,
) -> EdgeAuraMediaRects {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let size = (30.0 * scale_f).round() as i32;
    let gap = (5.0 * scale_f).round() as i32;
    let div_gap = (13.0 * scale_f).round() as i32;
    let pad_x = (8.0 * scale_f).round() as i32;
    let count = if show_repeat { 5 } else { 4 };
    let total_w = size * count + gap * (count - 2) + div_gap;
    let pad_l = (24.0 * scale_f).round() as i32;
    let gr = edge_aura_gear_rect(w, h, dpi);
    let max_vol_r = (gr.0 - (16.0 * scale_f).round() as i32 - pad_x).max(pad_l + pad_x + total_w);
    let prev_l = match layout {
        EdgeLayoutPreset::Center => {
            ((w - total_w) / 2)
                .min(max_vol_r - total_w)
                .max(pad_l + pad_x)
        }
        EdgeLayoutPreset::Left => pad_l + pad_x,
        EdgeLayoutPreset::Right => {
            let reserve = if show_edge_aura_time(w, dpi) {
                (124.0 * scale_f).round() as i32
            } else {
                (16.0 * scale_f).round() as i32
            };
            (gr.0 - reserve - pad_x - total_w).max(pad_l + pad_x)
        }
    };
    let play_l = prev_l + size + gap;
    let next_l = play_l + size + gap;
    let (top, bottom) = edge_aura_top_row_y(h, dpi);
    let (repeat, vol_l) = if show_repeat {
        let rep_l = next_l + size + div_gap;
        (Some((rep_l, top, rep_l + size, bottom)), rep_l + size + gap)
    } else {
        (None, next_l + size + div_gap)
    };
    EdgeAuraMediaRects {
        prev: (prev_l, top, prev_l + size, bottom),
        play: (play_l, top, play_l + size, bottom),
        next: (next_l, top, next_l + size, bottom),
        repeat,
        volume: (vol_l, top, vol_l + size, bottom),
    }
}

/// Returns the active speaker icon rect in EdgeAura (part of the capsule or solo per preset).
pub fn edge_aura_volume_rect(
    w: i32,
    h: i32,
    dpi: i32,
    show_media_controls: bool,
    show_repeat: bool,
    layout: EdgeLayoutPreset,
) -> BtnRect {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    if show_media_controls && w >= (280.0 * scale_f).round() as i32 {
        edge_aura_media_rects(w, h, dpi, show_repeat, layout).volume
    } else {
        let size = (30.0 * scale_f).round() as i32;
        let pad_x = (8.0 * scale_f).round() as i32;
        let pad_l = (24.0 * scale_f).round() as i32;
        let (top, bottom) = edge_aura_top_row_y(h, dpi);
        let left = match layout {
            EdgeLayoutPreset::Center => (w - size) / 2,
            EdgeLayoutPreset::Left => pad_l + pad_x,
            EdgeLayoutPreset::Right => {
                let gr = edge_aura_gear_rect(w, h, dpi);
                let reserve = if show_edge_aura_time(w, dpi) {
                    (124.0 * scale_f).round() as i32
                } else {
                    (16.0 * scale_f).round() as i32
                };
                (gr.0 - reserve - pad_x - size).max(pad_l + pad_x)
            }
        };
        (left, top, left + size, bottom)
    }
}

/// Returns the outer floating glass capsule bounding box wrapping EdgeAura transport controls.
pub fn edge_aura_capsule_rect(
    w: i32,
    h: i32,
    dpi: i32,
    show_media_controls: bool,
    show_repeat: bool,
    layout: EdgeLayoutPreset,
) -> BtnRect {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let pad_x = (8.0 * scale_f).round() as i32;
    let pad_y = (5.0 * scale_f).round() as i32;
    if show_media_controls && w >= (280.0 * scale_f).round() as i32 {
        let m = edge_aura_media_rects(w, h, dpi, show_repeat, layout);
        (m.prev.0 - pad_x, m.prev.1 - pad_y, m.volume.2 + pad_x, m.volume.3 + pad_y)
    } else {
        let vr = edge_aura_volume_rect(w, h, dpi, false, show_repeat, layout);
        (vr.0 - pad_x, vr.1 - pad_y, vr.2 + pad_x, vr.3 + pad_y)
    }
}

pub fn vol_popup_size(dpi: i32) -> (i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    (
        (44.0 * scale_f).round() as i32,
        (140.0 * scale_f).round() as i32,
    )
}

/// Vertical track Y bounds inside the volume popup: `.0` = 100% (top), `.1` = 0% (bottom).
pub fn vol_popup_track_y(h: i32, dpi: i32) -> (i32, i32) {
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let top = (32.0 * scale_f).round() as i32;
    let bot = (h - (26.0 * scale_f).round() as i32).max(top + 20);
    (top, bot)
}

pub fn vol_frac_from_y(y: i32, top: i32, bot: i32) -> f32 {
    ((bot - y) as f32 / (bot - top).max(1) as f32).clamp(0.0, 1.0)
}

#[inline]
fn put_ui_px(
    buf: &mut [u32],
    dims: (usize, usize),
    pos: (i32, i32),
    color: (u8, u8, u8),
    alpha: f32,
    is_premul: bool,
) {
    if is_premul {
        blend_premul_px(buf, dims.0, dims.1, pos.0, pos.1, color, alpha);
    } else {
        blend_px(buf, dims.0, dims.1, pos.0, pos.1, color, alpha);
    }
}

struct SpeakerIconSpec {
    center: (f32, f32),
    level: f32,
    muted: bool,
    scale_f: f32,
    col: (u8, u8, u8),
    alpha: f32,
    is_premul: bool,
}

fn draw_speaker_icon(buf: &mut [u32], dims: (usize, usize), spec: SpeakerIconSpec) {
    let SpeakerIconSpec { center, level, muted, scale_f, col, alpha, is_premul } = spec;
    let (w, h) = dims;
    let (cx, cy) = center;
    let r = (7.5 * scale_f).ceil() as i32;
    let y0 = (cy as i32 - r).max(0);
    let y1 = (cy as i32 + r).min(h as i32 - 1);
    let x0 = (cx as i32 - r).max(0);
    let x1 = (cx as i32 + r).min(w as i32 - 1);
    let is_off = muted || level <= 0.001;
    let mute_col = if muted { (240, 110, 110) } else { col };
    for y in y0..=y1 {
        let dy = (y as f32 + 0.5 - cy) / scale_f;
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx) / scale_f;
            // Left speaker body box
            let d_box = sd_round_rect(dx, dy, -3.6, 0.0, 1.5, 2.0, 0.45);
            // Flared cone from x=-2.4..0.7
            let d_cone = if (-2.6..=1.1).contains(&dx) {
                let t = ((dx + 2.4) / 3.1).clamp(0.0, 1.0);
                let lim = 1.9 + t * 2.55;
                let inv_h = 1.0 / (1.0f32 + (2.55f32 / 3.1f32).powi(2)).sqrt();
                ((dy.abs() - lim) * inv_h).max(-2.4 - dx).max(dx - 0.7)
            } else {
                10.0
            };
            let d_body = d_box.min(d_cone) * scale_f;
            if d_body < 0.7 {
                put_ui_px(
                    buf,
                    (w, h),
                    (x, y),
                    col,
                    (0.7 - d_body).clamp(0.0, 1.0) * alpha * 0.95,
                    is_premul,
                );
            }

            if is_off {
                // Crisp diagonal X on the right side
                let ux = dx - 3.65;
                if ux.abs() <= 2.35 && dy.abs() <= 2.35 {
                    let d1 = (ux - dy).abs() * std::f32::consts::FRAC_1_SQRT_2 - 0.55;
                    let d2 = (ux + dy).abs() * std::f32::consts::FRAC_1_SQRT_2 - 0.55;
                    let d = d1.min(d2) * scale_f;
                    if d < 0.7 {
                        put_ui_px(
                            buf,
                            (w, h),
                            (x, y),
                            mute_col,
                            (0.7 - d).clamp(0.0, 1.0) * alpha * 0.95,
                            is_premul,
                        );
                    }
                }
            } else if dx > 1.2 {
                let dist = ((dx - 0.2).powi(2) + dy * dy).sqrt();
                let ang_ok = dy.abs() <= (dx - 0.2) * 1.15;
                if ang_ok {
                    let d1 = (dist - 2.65).abs() - 0.55;
                    let d2 = if level > 0.45 {
                        (dist - 4.75).abs() - 0.55
                    } else {
                        10.0
                    };
                    let d = d1.min(d2) * scale_f;
                    if d < 0.7 {
                        put_ui_px(
                            buf,
                            (w, h),
                            (x, y),
                            col,
                            (0.7 - d).clamp(0.0, 1.0) * alpha * 0.90,
                            is_premul,
                        );
                    }
                }
            }
        }
    }
}

/// Renders the premultiplied-alpha vertical volume popup (100% top, 0% bottom).
/// Returns `(top_label_cy, bot_label_cy)` for compositing live `%` and `0` text masks.
pub struct VolumePopupSpec {
    pub dpi: i32,
    pub level: f32,
    pub muted: bool,
    pub dragging: bool,
    pub anim: f32,
    pub pal: Palette,
}

pub fn draw_vertical_volume_popup(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: VolumePopupSpec,
) -> (i32, i32) {
    let VolumePopupSpec { dpi, level, muted, dragging, anim, pal } = spec;
    let (w, h) = dims;
    buf.fill(0);
    let a = anim.clamp(0.0, 1.0);
    let scale_f = (dpi.max(72) as f32) / 96.0;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let hw = (w as f32 * 0.5 - 1.5).max(8.0);
    let hh = (h as f32 * 0.5 - 1.5).max(16.0);
    let radius = hw;

    let border_w = 0.5 + 0.5 * scale_f.max(1.0);
    let pop_fill = lerp_rgb(lerp_rgb((12, 13, 18), pal.bg, 0.72), pal.stop_a, 0.14);
    let pop_border = lerp_rgb(pal.accent, (255, 255, 255), 0.26);
    for y in 0..h {
        let fy = y as f32 + 0.5;
        for x in 0..w {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, radius);
            if d < 0.8 {
                let cov = (0.8 - d).clamp(0.0, 1.0) * a;
                blend_premul_px(buf, w, h, x as i32, y as i32, pop_fill, cov * 0.94);
            }
            if d.abs() < border_w {
                blend_premul_px(
                    buf,
                    w,
                    h,
                    x as i32,
                    y as i32,
                    pop_border,
                    (1.0 - d.abs() / border_w).clamp(0.0, 1.0) * a * 0.34,
                );
            }
        }
    }

    let (track_top_i, track_bot_i) = vol_popup_track_y(h as i32, dpi);
    let track_top = track_top_i as f32;
    let track_bot = track_bot_i as f32;
    let track_h = (track_bot - track_top).max(1.0);
    let track_hw = 2.3 * scale_f;
    let eff = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    let fill_h = track_h * eff;
    let thumb_y = track_bot - fill_h;
    let thumb_r = if dragging { 6.0 * scale_f } else { 5.0 * scale_f };
    let fill_col = if muted {
        (115, 115, 125)
    } else {
        lerp_rgb(pal.accent, (255, 255, 255), 0.25)
    };

    let y0 = (track_top - thumb_r - 2.0).floor().max(0.0) as i32;
    let y1 = (track_bot + thumb_r + 2.0).ceil().min(h as f32 - 1.0) as i32;
    let x0 = (cx - thumb_r - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + thumb_r + 2.0).ceil().min(w as f32 - 1.0) as i32;
    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        for x in x0..=x1 {
            let fx = x as f32 + 0.5;
            let d_bg = sd_round_rect(
                fx,
                fy,
                cx,
                (track_top + track_bot) * 0.5,
                track_hw,
                track_h * 0.5,
                track_hw,
            );
            if d_bg < 0.7 {
                blend_premul_px(buf, w, h, x, y, (255, 255, 255), (0.7 - d_bg).clamp(0.0, 1.0) * a * 0.20);
            }
            if eff > 0.005 {
                let min_fh = (track_hw * 2.0).min(track_h);
                let fh = fill_h.clamp(min_fh, track_h);
                let d_fill = sd_round_rect(
                    fx,
                    fy,
                    cx,
                    track_bot - fh * 0.5,
                    track_hw,
                    fh * 0.5,
                    track_hw,
                );
                if d_fill < 0.7 {
                    blend_premul_px(buf, w, h, x, y, fill_col, (0.7 - d_fill).clamp(0.0, 1.0) * a * 0.96);
                }
            }
            let d_th = ((fx - cx).powi(2) + (fy - thumb_y).powi(2)).sqrt() - thumb_r;
            if d_th < 0.7 {
                blend_premul_px(
                    buf,
                    w,
                    h,
                    x,
                    y,
                    if muted { (190, 190, 200) } else { (255, 255, 255) },
                    (0.7 - d_th).clamp(0.0, 1.0) * a * 0.98,
                );
            }
        }
    }

    ((17.0 * scale_f).round() as i32, (h as f32 - 10.0 * scale_f).round() as i32)
}

/// Draws the floating Volume HUD pill background, speaker icon, and mini bar.
/// Returns `(text_left_x, pill_cy)` so caller can composite the text mask right inside.
pub struct VolumeHudPillSpec {
    pub center: (f32, f32),
    pub text_w: f32,
    pub level: f32,
    pub muted: bool,
    pub alpha: f32,
    pub pal: Palette,
    pub scale_f: f32,
    pub is_premul: bool,
}

pub fn draw_volume_hud_pill(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: VolumeHudPillSpec,
) -> (i32, i32) {
    let VolumeHudPillSpec { center, text_w, level, muted, alpha, pal, scale_f, is_premul } = spec;
    let (w, h) = dims;
    let compact = h < (48.0 * scale_f).round() as usize;
    let pill_h = if compact {
        ((h as f32) - 4.0).clamp(18.0, 28.0 * scale_f)
    } else {
        28.0 * scale_f
    };
    let pad_l = (if compact { 9.0 } else { 11.0 }) * scale_f;
    let icon_w = 14.0 * scale_f;
    let g1 = 7.0 * scale_f;
    let bar_w = (if compact { 44.0 } else { 58.0 }) * scale_f;
    let g2 = 8.0 * scale_f;
    let pad_r = (if compact { 10.0 } else { 12.0 }) * scale_f;
    let pill_w = (pad_l + icon_w + g1 + bar_w + g2 + text_w + pad_r).min(w as f32 - 8.0);
    let p_hw = pill_w * 0.5;
    let p_hh = pill_h * 0.5;
    let cx = center.0.clamp(p_hw + 4.0, (w as f32 - p_hw - 4.0).max(p_hw + 4.0));
    let cy = center.1.clamp(p_hh + 2.0, (h as f32 - p_hh - 2.0).max(p_hh + 2.0));

    let x0 = (cx - p_hw - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + p_hw + 1.5).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (cy - p_hh - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + p_hh + 1.5).ceil().min(h as f32 - 1.0) as i32;
    let bg_a = 0.90 * alpha.clamp(0.0, 1.0);
    let pill_bw = 0.5 + 0.45 * scale_f.max(1.0);
    for yy in y0..=y1 {
        let fy = yy as f32 + 0.5;
        for xx in x0..=x1 {
            let d = sd_round_rect(xx as f32 + 0.5, fy, cx, cy, p_hw, p_hh, p_hh);
            if d < 0.8 {
                put_ui_px(buf, (w, h), (xx, yy), (14, 14, 18), (0.8 - d).clamp(0.0, 1.0) * bg_a, is_premul);
            }
            if d.abs() < pill_bw {
                put_ui_px(
                    buf,
                    (w, h),
                    (xx, yy),
                    (78, 78, 88),
                    (1.0 - d.abs() / pill_bw).clamp(0.0, 1.0) * bg_a,
                    is_premul,
                );
            }
        }
    }

    let left = cx - p_hw;
    let icon_cx = left + pad_l + icon_w * 0.5;
    draw_speaker_icon(
        buf,
        (w, h),
        SpeakerIconSpec {
            center: (icon_cx, cy),
            level,
            muted,
            scale_f: scale_f * if compact { 0.88 } else { 0.96 },
            col: (244, 244, 248),
            alpha,
            is_premul,
        },
    );

    let bar_l = left + pad_l + icon_w + g1;
    let max_bar_r = (cx + p_hw - pad_r - text_w - g2).max(bar_l + 8.0);
    let bar_r = (bar_l + bar_w).min(max_bar_r);
    let actual_bw = bar_r - bar_l;
    let bar_hh = 2.0 * scale_f;
    let eff = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    let fill_col = if muted {
        (115, 115, 125)
    } else {
        lerp_rgb(pal.accent, (255, 255, 255), 0.25)
    };
    let by0 = (cy - bar_hh - 1.5).floor().max(0.0) as i32;
    let by1 = (cy + bar_hh + 1.5).ceil().min(h as f32 - 1.0) as i32;
    let bx0 = (bar_l - 1.5).floor().max(0.0) as i32;
    let bx1 = (bar_r + 1.5).ceil().min(w as f32 - 1.0) as i32;
    for yy in by0..=by1 {
        let fy = yy as f32 + 0.5;
        for xx in bx0..=bx1 {
            let fx = xx as f32 + 0.5;
            let d_bg = sd_round_rect(fx, fy, bar_l + actual_bw * 0.5, cy, actual_bw * 0.5, bar_hh, bar_hh);
            if d_bg < 0.7 {
                put_ui_px(
                    buf,
                    (w, h),
                    (xx, yy),
                    (255, 255, 255),
                    (0.7 - d_bg).clamp(0.0, 1.0) * alpha * 0.20,
                    is_premul,
                );
            }
            if eff > 0.005 {
                let min_fw = (bar_hh * 2.0).min(actual_bw);
                let fw = (actual_bw * eff).clamp(min_fw, actual_bw);
                let d_f = sd_round_rect(fx, fy, bar_l + fw * 0.5, cy, fw * 0.5, bar_hh, bar_hh);
                if d_f < 0.7 {
                    put_ui_px(
                        buf,
                        (w, h),
                        (xx, yy),
                        fill_col,
                        (0.7 - d_f).clamp(0.0, 1.0) * alpha * 0.96,
                        is_premul,
                    );
                }
            }
        }
    }

    ((bar_r + g2).round() as i32, cy.round() as i32)
}

struct GearIconSpec {
    rc: BtnRect,
    center: (f32, f32),
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
    is_premul: bool,
}

fn draw_gear_icon(buf: &mut [u32], dims: (usize, usize), spec: GearIconSpec) {
    let GearIconSpec { rc, center, scale_f, col, anim, is_premul } = spec;
    let (w, h) = dims;
    let (gcx, gcy) = center;
    let outer_r = 7.0 * scale_f;
    let inner_r = 5.1 * scale_f;
    let hole_r = 2.4 * scale_f;
    for y in rc.1.max(0)..=rc.3.min(h as i32 - 1) {
        let dy = y as f32 + 0.5 - gcy;
        for x in rc.0.max(0)..=rc.2.min(w as i32 - 1) {
            let dx = x as f32 + 0.5 - gcx;
            let r = (dx * dx + dy * dy).sqrt();
            if r < outer_r + 1.5 {
                let ang = dy.atan2(dx);
                let ct = (ang * 8.0).cos() * 0.5 + 0.5;
                let tooth = ct * ct;
                let gear_r = inner_r + tooth * (outer_r - inner_r);
                let cov = (gear_r + 0.6 - r).clamp(0.0, 1.0) * (r - hole_r + 0.6).clamp(0.0, 1.0);
                if cov > 0.01 {
                    put_ui_px(buf, (w, h), (x, y), col, cov * anim * 0.95, is_premul);
                }
            }
        }
    }
}

struct RepeatIconSpec {
    center: (f32, f32),
    mode: RepeatMode,
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
    is_premul: bool,
}

fn draw_repeat_icon(buf: &mut [u32], dims: (usize, usize), spec: RepeatIconSpec) {
    let RepeatIconSpec { center, mode, scale_f, col, anim, is_premul } = spec;
    let (w, h) = dims;
    let (cx, cy) = center;
    let rad = (8.0 * scale_f).ceil() as i32;
    let y0 = (cy as i32 - rad).max(0);
    let y1 = (cy as i32 + rad).min(h as i32 - 1);
    let x0 = (cx as i32 - rad).max(0);
    let x1 = (cx as i32 + rad).min(w as i32 - 1);
    let a = anim * if mode == RepeatMode::Off { 0.72 } else { 0.98 };
    for y in y0..=y1 {
        let dy = (y as f32 + 0.5 - cy) / scale_f;
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx) / scale_f;
            // Outer rounded-rectangle loop with tiny opposing breaks near the arrowheads
            let d_ring = sd_round_rect(dx, dy, 0.0, 0.0, 5.2, 3.6, 1.7).abs() - 0.58;
            let gap_top = dx > 1.8 && dx < 3.2 && dy < -2.2;
            let gap_bot = dx < -1.8 && dx > -3.2 && dy > 2.2;
            let mut d = if gap_top || gap_bot { 10.0 } else { d_ring };

            // Top arrowhead pointing right
            if (0.2..=3.2).contains(&dx) && (dy + 3.6).abs() <= 2.3 {
                let t = ((3.0 - dx) / 2.6).clamp(0.0, 1.0);
                let lim = t * 1.9;
                let inv_h = 1.0 / (1.0f32 + (1.9f32 / 2.6f32).powi(2)).sqrt();
                let da = (((dy + 3.6).abs() - lim) * inv_h).max(0.4 - dx).max(dx - 3.0);
                d = d.min(da);
            }
            // Bottom arrowhead pointing left
            if (-3.2..=-0.2).contains(&dx) && (dy - 3.6).abs() <= 2.3 {
                let t = ((dx + 3.0) / 2.6).clamp(0.0, 1.0);
                let lim = t * 1.9;
                let inv_h = 1.0 / (1.0f32 + (1.9f32 / 2.6f32).powi(2)).sqrt();
                let da = (((dy - 3.6).abs() - lim) * inv_h).max(-3.0 - dx).max(dx + 0.4);
                d = d.min(da);
            }
            // Legible "1" inside the widened loop when RepeatMode::One is active
            if mode == RepeatMode::One {
                let d_stem = sd_round_rect(dx, dy, 0.25, 0.0, 0.58, 2.25, 0.22);
                let d_serif = sd_round_rect(dx, dy, -0.35, -1.5, 0.65, 0.46, 0.20);
                let d_base = sd_round_rect(dx, dy, 0.15, 2.0, 1.05, 0.36, 0.18);
                d = d.min(d_stem).min(d_serif).min(d_base);
            }

            let ds = d * scale_f;
            if ds < 0.7 {
                put_ui_px(buf, (w, h), (x, y), col, (0.7 - ds).clamp(0.0, 1.0) * a, is_premul);
            }
        }
    }
}

#[inline]
fn sample_palette_span(pal: Palette, u: f32) -> (u8, u8, u8) {
    let t = u.clamp(0.0, 1.0);
    if t < 0.5 {
        lerp_rgb(pal.stop_a, pal.stop_b, t * 2.0)
    } else {
        lerp_rgb(pal.stop_b, pal.stop_c, (t - 0.5) * 2.0)
    }
}

fn draw_glass_capsule(
    buf: &mut [u32],
    dims: (usize, usize),
    rc: BtnRect,
    pal: Palette,
    anim: f32,
    scale_f: f32,
    is_premul: bool,
) {
    let (w, h) = dims;
    let cx = (rc.0 + rc.2) as f32 * 0.5;
    let cy = (rc.1 + rc.3) as f32 * 0.5;
    let hw = (rc.2 - rc.0) as f32 * 0.5;
    let hh = (rc.3 - rc.1) as f32 * 0.5;
    let inv_w = 1.0 / (rc.2 - rc.0).max(1) as f32;
    let base_dark = lerp_rgb((12, 13, 18), pal.bg, 0.72);
    let radius = hw.min(hh);
    let sh_pad = (6.0 * scale_f).ceil() as i32;
    let sh_off_y = 2.5 * scale_f;
    let border_w = 0.5 + 0.45 * scale_f.max(1.0);
    let y0 = (rc.1 - sh_pad).max(0);
    let y1 = (rc.3 + sh_pad + (sh_off_y.ceil() as i32)).min(h as i32 - 1);
    let x0 = (rc.0 - sh_pad).max(0);
    let x1 = (rc.2 + sh_pad).min(w as i32 - 1);
    let sh_span = (6.0 * scale_f).max(1.0);
    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        for x in x0..=x1 {
            let fx = x as f32 + 0.5;
            let d_sh = sd_round_rect(fx, fy - sh_off_y, cx, cy, hw, hh, radius);
            if d_sh < sh_span {
                let fall = (1.0 - (d_sh.max(0.0) / sh_span)).clamp(0.0, 1.0);
                put_ui_px(
                    buf,
                    (w, h),
                    (x, y),
                    (0, 0, 0),
                    fall * fall * 0.34 * anim,
                    is_premul,
                );
            }
            let d = sd_round_rect(fx, fy, cx, cy, hw, hh, radius);
            if d < 0.8 || d.abs() < border_w {
                let u = (fx - rc.0 as f32) * inv_w;
                let grad = sample_palette_span(pal, u);
                if d < 0.8 {
                    let cov = (0.8 - d).clamp(0.0, 1.0) * anim;
                    let fill = lerp_rgb(base_dark, grad, 0.16);
                    put_ui_px(buf, (w, h), (x, y), fill, cov * 0.86, is_premul);
                }
                if d.abs() < border_w {
                    let rim = lerp_rgb(grad, (255, 255, 255), 0.25);
                    put_ui_px(
                        buf,
                        (w, h),
                        (x, y),
                        rim,
                        (1.0 - d.abs() / border_w).clamp(0.0, 1.0) * anim * 0.34,
                        is_premul,
                    );
                }
            }
        }
    }
}

struct CapsuleBtnSpec {
    rc: BtnRect,
    pal: Palette,
    hovered: bool,
    primary: bool,
    active: bool,
    anim: f32,
    scale_f: f32,
    is_premul: bool,
}

fn draw_capsule_button_bg(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: CapsuleBtnSpec,
) -> (f32, f32, (u8, u8, u8)) {
    let CapsuleBtnSpec { rc, pal, hovered, primary, active, anim, scale_f, is_premul } = spec;
    let (w, h) = dims;
    let cx = (rc.0 + rc.2) as f32 * 0.5;
    let cy = (rc.1 + rc.3) as f32 * 0.5;
    let r = ((rc.2 - rc.0).min(rc.3 - rc.1) as f32 * 0.5).max(1.0);
    let border_w = 0.5 + 0.4 * scale_f.max(1.0);
    let tint_fill = lerp_rgb(pal.accent, (255, 255, 255), 0.22);
    let tint_rim = lerp_rgb(pal.accent, (255, 255, 255), 0.38);
    let (fill, fill_a, rim_a, icon_col) = if primary {
        (
            tint_fill,
            if hovered { 0.40 } else { 0.28 },
            if hovered { 0.54 } else { 0.36 },
            (255, 255, 255),
        )
    } else if active {
        (
            lerp_rgb(pal.accent, (255, 255, 255), 0.18),
            if hovered { 0.42 } else { 0.30 },
            if hovered { 0.62 } else { 0.48 },
            (255, 255, 255),
        )
    } else if hovered {
        (
            lerp_rgb(pal.accent, (255, 255, 255), 0.28),
            0.20,
            0.34,
            (255, 255, 255),
        )
    } else {
        (
            tint_fill,
            0.075,
            0.0,
            lerp_rgb(pal.text, pal.accent, 0.16),
        )
    };

    let y0 = (rc.1 - 2).max(0);
    let y1 = (rc.3 + 2).min(h as i32 - 1);
    let x0 = (rc.0 - 2).max(0);
    let x1 = (rc.2 + 2).min(w as i32 - 1);
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        let dy2 = dy * dy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d = (dx * dx + dy2).sqrt() - r;
            if d < 0.8 {
                let cov = (0.8 - d).clamp(0.0, 1.0) * anim;
                put_ui_px(buf, (w, h), (x, y), fill, cov * fill_a, is_premul);
            }
            if rim_a > 0.0 && d.abs() < border_w {
                put_ui_px(
                    buf,
                    (w, h),
                    (x, y),
                    tint_rim,
                    (1.0 - d.abs() / border_w).clamp(0.0, 1.0) * anim * rim_a,
                    is_premul,
                );
            }
        }
    }
    (cx, cy, icon_col)
}

pub fn draw_edge_aura_controls(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>) {
    let anim = ((view.hover_anim - 0.18) / 0.82).clamp(0.0, 1.0);
    if anim <= 0.02 {
        return;
    }
    let scale_f = (view.dpi.max(72) as f32) / 96.0;
    let pal = view.palette.colors_with_custom(view.custom_colors);
    let wi = w as i32;
    let hi = h as i32;
    let has_media = view.show_media_controls && w >= (280.0 * scale_f).round() as usize;
    let has_vol = w >= (260.0 * scale_f).round() as usize;

    if has_media || has_vol {
        let cap = edge_aura_capsule_rect(
            wi,
            hi,
            view.dpi,
            view.show_media_controls,
            view.show_repeat,
            view.edge_layout,
        );
        draw_glass_capsule(buf, (w, h), cap, pal, anim, scale_f, true);
    }

    if has_media {
        let m = edge_aura_media_rects(wi, hi, view.dpi, view.show_repeat, view.edge_layout);

        let (vcx, vcy, vcol) = draw_capsule_button_bg(
            buf,
            (w, h),
            CapsuleBtnSpec {
                rc: m.prev,
                pal,
                hovered: view.hover_btn == HoverButton::MediaPrev,
                primary: false,
                active: false,
                anim,
                scale_f,
                is_premul: true,
            },
        );
        draw_skip_icon(buf, (w, h), SkipIconSpec { center: (vcx, vcy), dir: -1.0, scale_f, col: vcol, anim, is_premul: true });

        let (pcx, pcy, pcol) = draw_capsule_button_bg(
            buf,
            (w, h),
            CapsuleBtnSpec {
                rc: m.play,
                pal,
                hovered: view.hover_btn == HoverButton::MediaPlay,
                primary: true,
                active: false,
                anim,
                scale_f,
                is_premul: true,
            },
        );
        draw_play_pause_icon(buf, (w, h), PlayPauseIconSpec { center: (pcx, pcy), is_playing: view.is_playing, scale_f, col: pcol, anim, is_premul: true });

        let (ncx, ncy, ncol) = draw_capsule_button_bg(
            buf,
            (w, h),
            CapsuleBtnSpec {
                rc: m.next,
                pal,
                hovered: view.hover_btn == HoverButton::MediaNext,
                primary: false,
                active: false,
                anim,
                scale_f,
                is_premul: true,
            },
        );
        draw_skip_icon(buf, (w, h), SkipIconSpec { center: (ncx, ncy), dir: 1.0, scale_f, col: ncol, anim, is_premul: true });

        // Subtle hairline vertical divider separating transport from Repeat / Volume
        let after_next_l = m.repeat.map(|r| r.0).unwrap_or(m.volume.0);
        let div_x = (m.next.2 + after_next_l) / 2;
        let div_hh = (8.0 * scale_f).round() as i32;
        let div_cy = (m.next.1 + m.next.3) / 2;
        let div_col = lerp_rgb(pal.accent, (255, 255, 255), 0.38);
        for yy in (div_cy - div_hh).max(0)..=(div_cy + div_hh).min(hi - 1) {
            put_ui_px(buf, (w, h), (div_x, yy), div_col, anim * 0.24, true);
        }

        if let Some(rep_r) = m.repeat {
            let rep_on = view.repeat_mode != RepeatMode::Off;
            let (rcx, rcy, rcol) = draw_capsule_button_bg(
                buf,
                (w, h),
                CapsuleBtnSpec {
                    rc: rep_r,
                    pal,
                    hovered: view.hover_btn == HoverButton::MediaRepeat,
                    primary: false,
                    active: rep_on,
                    anim,
                    scale_f,
                    is_premul: true,
                },
            );
            draw_repeat_icon(buf, (w, h), RepeatIconSpec { center: (rcx, rcy), mode: view.repeat_mode, scale_f, col: rcol, anim, is_premul: true });
        }
    }

    if has_vol {
        let vr = edge_aura_volume_rect(
            wi,
            hi,
            view.dpi,
            view.show_media_controls,
            view.show_repeat,
            view.edge_layout,
        );
        let (icx, icy, icol) = draw_capsule_button_bg(
            buf,
            (w, h),
            CapsuleBtnSpec {
                rc: vr,
                pal,
                hovered: view.hover_btn == HoverButton::VolumeMute,
                primary: false,
                active: view.vol_popup_open,
                anim,
                scale_f,
                is_premul: true,
            },
        );
        draw_speaker_icon(
            buf,
            (w, h),
            SpeakerIconSpec {
                center: (icx + 0.3 * scale_f, icy),
                level: view.volume_level,
                muted: view.volume_muted,
                scale_f,
                col: icol,
                alpha: anim,
                is_premul: true,
            },
        );
    }

    if w >= (260.0 * scale_f).round() as usize {
        let gr = edge_aura_gear_rect(wi, hi, view.dpi);
        let gpad = (4.0 * scale_f).round() as i32;
        let gcap = (gr.0 - gpad, gr.1 - gpad, gr.2 + gpad, gr.3 + gpad);
        let gpal = Palette {
            stop_a: pal.stop_c,
            stop_b: pal.stop_c,
            stop_c: pal.stop_c,
            ..pal
        };
        draw_glass_capsule(buf, (w, h), gcap, gpal, anim, scale_f, true);
        let (gcx, gcy, gcol) = draw_capsule_button_bg(
            buf,
            (w, h),
            CapsuleBtnSpec {
                rc: gr,
                pal: gpal,
                hovered: view.hover_btn == HoverButton::EdgeGear,
                primary: false,
                active: false,
                anim,
                scale_f,
                is_premul: true,
            },
        );
        draw_gear_icon(buf, (w, h), GearIconSpec { rc: gr, center: (gcx, gcy), scale_f, col: gcol, anim, is_premul: true });
    }
}

#[inline(always)]
pub fn pack_px(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline(always)]
pub(crate) fn blend_px_q8(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    color: (u8, u8, u8),
    a_q8: u32,
) {
    if x < 0 || y < 0 || a_q8 == 0 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= w || uy >= h {
        return;
    }
    let a = a_q8.min(256);
    let inv = 256 - a;
    let idx = uy * w + ux;
    let dst = buf[idx];
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let nr = (dr * inv + color.0 as u32 * a + 128) >> 8;
    let ng = (dg * inv + color.1 as u32 * a + 128) >> 8;
    let nb = (db * inv + color.2 as u32 * a + 128) >> 8;
    buf[idx] = pack_px(nr.min(255) as u8, ng.min(255) as u8, nb.min(255) as u8);
}

#[inline(always)]
pub fn blend_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
    if alpha <= 0.002 {
        return;
    }
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    blend_px_q8(buf, w, h, x, y, color, a);
}

#[inline(always)]
pub(crate) fn add_px_q8(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    color: (u8, u8, u8),
    a_q8: u32,
) {
    if x < 0 || y < 0 || a_q8 == 0 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= w || uy >= h {
        return;
    }
    let a = a_q8.min(256);
    let idx = uy * w + ux;
    let dst = buf[idx];
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let nr = (dr + ((color.0 as u32 * a + 128) >> 8)).min(255);
    let ng = (dg + ((color.1 as u32 * a + 128) >> 8)).min(255);
    let nb = (db + ((color.2 as u32 * a + 128) >> 8)).min(255);
    buf[idx] = pack_px(nr as u8, ng as u8, nb as u8);
}

#[inline(always)]
pub fn add_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
    if alpha <= 0.002 {
        return;
    }
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    add_px_q8(buf, w, h, x, y, color, a);
}

/// Software anti-aliased status dot (replaces per-frame GDI CreateSolidBrush/Ellipse/DeleteObject).
pub fn draw_status_dot(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    r: f32,
    color: (u8, u8, u8),
) {
    let x0 = (cx - r - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + r + 1.5).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (cy - r - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + r + 1.5).ceil().min(h as f32 - 1.0) as i32;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        let dy2 = dy * dy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let d = (dx * dx + dy2).sqrt() - r;
            if d < 0.8 {
                blend_px(buf, w, h, x, y, color, (0.8 - d).clamp(0.0, 1.0));
            }
        }
    }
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

thread_local! {
    static CORNER_MASK_CACHE: std::cell::RefCell<(u32, usize, Vec<u8>)> =
        const { std::cell::RefCell::new((u32::MAX, 0, Vec::new())) };
}

/// Restores opaque alpha only for the top `text_bottom_y` rows touched by GDI `DrawTextW`,
/// then applies sub-pixel premultiplied rounded-corner alpha using a cached 1-corner LUT
/// mirrored onto all 4 corners (zero per-frame `sd_round_rect` calls).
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
    let corner_band = (r + 2.0).ceil() as usize;
    if w >= corner_band * 2 && h >= corner_band * 2 && corner_band > 0 {
        let r_q4 = (r * 16.0).round() as u32;
        CORNER_MASK_CACHE.with(|cell| {
            let mut cache = cell.borrow_mut();
            if cache.0 != r_q4 || cache.1 != corner_band {
                let mut lut = vec![0u8; corner_band * corner_band];
                let r_eff = r_q4 as f32 / 16.0;
                for y in 0..corner_band {
                    let py = y as f32 + 0.5;
                    for x in 0..corner_band {
                        let px = x as f32 + 0.5;
                        // Exact corner SDF identical to sd_round_rect on all 4 symmetric quadrants
                        let dx = (r_eff - px).max(0.0);
                        let dy = (r_eff - py).max(0.0);
                        let d = if px < r_eff && py < r_eff {
                            (dx * dx + dy * dy).sqrt() - r_eff
                        } else {
                            -(px.min(py))
                        };
                        let cov = (0.5 - d).clamp(0.0, 1.0);
                        lut[y * corner_band + x] = if cov >= 0.996 {
                            255
                        } else if cov <= 0.004 {
                            0
                        } else {
                            (cov * 255.0).round() as u8
                        };
                    }
                }
                *cache = (r_q4, corner_band, lut);
            }
            let lut = &cache.2;
            let apply_cov = |buf: &mut [u32], idx: usize, cov: u8| {
                if cov == 255 {
                    buf[idx] |= 0xFF00_0000;
                } else if cov == 0 {
                    buf[idx] = 0;
                } else {
                    let c = cov as u32;
                    let px = buf[idx];
                    let pr = (((px >> 16) & 0xFF) * c + 128) >> 8;
                    let pg = (((px >> 8) & 0xFF) * c + 128) >> 8;
                    let pb = ((px & 0xFF) * c + 128) >> 8;
                    buf[idx] = (c << 24) | (pr << 16) | (pg << 8) | pb;
                }
            };
            for y in 0..corner_band {
                let row_top = y * w;
                let row_bot = (h - 1 - y) * w;
                let lrow = y * corner_band;
                for x in 0..corner_band {
                    let cov = lut[lrow + x];
                    if cov == 255 {
                        buf[row_top + x] |= 0xFF00_0000;
                        buf[row_top + (w - 1 - x)] |= 0xFF00_0000;
                        buf[row_bot + x] |= 0xFF00_0000;
                        buf[row_bot + (w - 1 - x)] |= 0xFF00_0000;
                    } else {
                        apply_cov(buf, row_top + x, cov);
                        apply_cov(buf, row_top + (w - 1 - x), cov);
                        apply_cov(buf, row_bot + x, cov);
                        apply_cov(buf, row_bot + (w - 1 - x), cov);
                    }
                }
            }
        });
        return;
    }

    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let hw = w as f32 * 0.5;
    let hh = h as f32 * 0.5;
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
            let a = (cov * 255.0) as u32;
            let pr = (((px >> 16) & 0xFF) as f32 * cov) as u32;
            let pg = (((px >> 8) & 0xFF) as f32 * cov) as u32;
            let pb = ((px & 0xFF) as f32 * cov) as u32;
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
    let strength_raw = (0.14 + bass * 0.28 + ai.buildup * 0.12 + ai.drop * 0.14 + ai.drop_flash * 0.18)
        .clamp(0.0, 0.58);
    let shift = ai.chord_shift.sin() * 0.5 + 0.5;
    let shifted_glow = lerp_rgb(pal.glow, lerp_rgb(pal.accent, pal.stop_a, shift), (ai.drop * 0.35 + ai.buildup * 0.25).min(0.55));
    let glow_r = shifted_glow.0 as f32;
    let glow_g = shifted_glow.1 as f32;
    let glow_b = shifted_glow.2 as f32;
    // Cap glow strength by luminance so Mono/Titanium/bright Cover never wash out text below AA
    let glow_luma = (0.299 * glow_r + 0.587 * glow_g + 0.114 * glow_b) / 255.0;
    let strength = strength_raw * (1.0 - 0.58 * glow_luma);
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
        let inv_r2_255 = inv_r2 * 255.0;
        let mut x = x0;
        while x + 1 < x1 {
            let dx = x as f32 + 0.5 - cx;
            let idx = ((dx * dx + dy2) * inv_r2_255).min(255.0) as usize;
            let c = lut[idx];
            buf[row + x] = c;
            buf[row + x + 1] = c;
            x += 2;
        }
        if x < x1 {
            let dx = x as f32 - cx;
            let idx = ((dx * dx + dy2) * inv_r2_255).min(255.0) as usize;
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

        type BarStripEntry = ((u8, u8, u8), f32);
        thread_local! {
            static BAR_STRIP: std::cell::RefCell<Vec<BarStripEntry>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        BAR_STRIP.with(|cell| {
            let mut strip = cell.borrow_mut();
            strip.clear();
            strip.reserve(x_end - x_start);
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
        });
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

fn particle_radial_lut() -> &'static [(u16, u16); 64] {
    static LUT: std::sync::OnceLock<[(u16, u16); 64]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        let mut arr = [(0u16, 0u16); 64];
        let core_t = 1.0f32 / 2.4;
        for (i, slot) in arr.iter_mut().enumerate() {
            let t = (i as f32 / 63.0).sqrt();
            if t < core_t {
                let wf = ((1.0 - t * 2.4) * 0.5 * 256.0).clamp(0.0, 256.0) as u16;
                let cf = (0.72 * 256.0) as u16;
                *slot = (wf, cf);
            } else {
                let f = (1.0 - (t - core_t) / (1.0 - core_t)).clamp(0.0, 1.0);
                let hf = (f * f * 0.34 * 256.0).clamp(0.0, 256.0) as u16;
                *slot = (0, hf);
            }
        }
        arr
    })
}

fn draw_particles(buf: &mut [u32], w: usize, h: usize, view: &FrameView<'_>, scale_f: f32, timeline_reserve: f32) {
    let wf = w as f32;
    let hf = h as f32;
    let avail_h = (hf - timeline_reserve).max(40.0);

    // Precomputed integer wave vertical falloff (dy = -2..=24)
    let wave_q8: [u32; 27] = std::array::from_fn(|k| {
        let dy = k as i32 - 2;
        let a = if dy < 0 {
            ((1.0 + dy as f32 * 0.4) * 0.55).max(0.0)
        } else {
            let u = 1.0 - dy as f32 * (1.0 / 24.0);
            u * u * 0.28
        };
        (a * 256.0) as u32
    });

    // Subtle glowing horizon wave along the bottom (above timeline when enabled)
    let base_y = avail_h * 0.88;
    let amp_h = avail_h * 0.28;
    let inv_wf = 1.0 / wf.max(1.0);
    for x in 0..w {
        let t = x as f32 * inv_wf;
        let fidx = t * (NUM_BANDS - 1) as f32;
        let i0 = fidx.floor() as usize;
        let i1 = (i0 + 1).min(NUM_BANDS - 1);
        let frac = fidx - i0 as f32;
        let a = view.bands[i0] * (1.0 - frac) + view.bands[i1] * frac;
        let wy_i = (base_y - a * amp_h) as i32;
        let col = view
            .palette
            .sample_color_with_custom(view.custom_colors, t, 0.85, view.phase);
        let xi = x as i32;
        for (k, &aq8) in wave_q8.iter().enumerate() {
            if aq8 > 0 {
                add_px_q8(buf, w, h, xi, wy_i + k as i32 - 2, col, aq8);
            }
        }
    }

    // Neon bokeh particles pulsing with bass (LUT-accelerated: zero per-pixel sqrt or float add)
    let lut = particle_radial_lut();
    let wi = w as i32;
    let hi = h as i32;
    for p in &view.fx.particles {
        let px = p.x * wf;
        let py = p.y * hf;
        let r = (p.size * (0.9 + view.bass * 1.15)) * scale_f;
        let halo_r = r * 2.4;
        if halo_r <= 0.5 {
            continue;
        }
        let halo_r2 = halo_r * halo_r;
        let inv_halo_r2 = 63.0 / halo_r2;
        let col = view
            .palette
            .sample_color_with_custom(view.custom_colors, p.hue_t, 0.9, view.phase);
        let brightness_q8 = ((p.alpha * (0.65 + view.bass * 0.85)).clamp(0.15, 1.0) * 256.0) as u32;

        let x0 = ((px - halo_r).floor() as i32).max(0);
        let x1 = ((px + halo_r).ceil() as i32).min(wi - 1);
        let y0 = ((py - halo_r).floor() as i32).max(0);
        let y1 = ((py + halo_r).ceil() as i32).min(hi - 1);
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - py;
            let dy2 = dy * dy;
            if dy2 >= halo_r2 {
                continue;
            }
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - px;
                let d2 = dx * dx + dy2;
                if d2 >= halo_r2 {
                    continue;
                }
                let idx = (d2 * inv_halo_r2).min(63.0) as usize;
                let (w_q8, c_q8) = lut[idx];
                if w_q8 > 0 {
                    add_px_q8(buf, w, h, x, y, (255, 255, 255), (w_q8 as u32 * brightness_q8) >> 8);
                }
                if c_q8 > 0 {
                    add_px_q8(buf, w, h, x, y, col, (c_q8 as u32 * brightness_q8) >> 8);
                }
            }
        }
    }
}

struct HoverBtnSpec {
    rc: (i32, i32, i32, i32),
    hovered: bool,
    inverted: bool,
    anim: f32,
    pal: Palette,
    scale_f: f32,
    is_premul: bool,
}

fn draw_hover_button_bg(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: HoverBtnSpec,
) -> (f32, f32, (u8, u8, u8)) {
    let HoverBtnSpec { rc, hovered, inverted, anim, pal, scale_f, is_premul } = spec;
    let (w, h) = dims;
    let (left, top, right, bottom) = rc;
    let cx = (left + right) as f32 * 0.5;
    let cy = (top + bottom) as f32 * 0.5;
    let hw = (right - left) as f32 * 0.5;
    let hh = (bottom - top) as f32 * 0.5;
    let radius = 7.0 * scale_f;
    let border_w = 0.5 + 0.5 * scale_f.max(1.0);
    let base_fill = lerp_rgb(pal.bg, (255, 255, 255), 0.06);
    let hov_fill = lerp_rgb(pal.bg, (255, 255, 255), 0.14);
    let hov_bord = lerp_rgb(pal.border, (255, 255, 255), 0.26);
    let (fill, border, icon_col, bg_alpha) = if inverted {
        (
            if hovered { (255, 255, 255) } else { (244, 244, 245) },
            if hovered { (255, 255, 255) } else { (244, 244, 245) },
            (9, 9, 11),
            0.96,
        )
    } else if hovered {
        (hov_fill, hov_bord, (255, 255, 255), 0.94)
    } else {
        (base_fill, pal.border, pal.text, 0.84)
    };

    for y in (top - 2)..=(bottom + 2) {
        let fy = y as f32 + 0.5;
        for x in (left - 2)..=(right + 2) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, radius);
            if d < 1.0 {
                let cov = (0.7 - d).clamp(0.0, 1.0) * anim;
                put_ui_px(buf, (w, h), (x, y), fill, cov * bg_alpha, is_premul);
                if d.abs() < border_w {
                    put_ui_px(
                        buf,
                        (w, h),
                        (x, y),
                        border,
                        (1.0 - d.abs() / border_w).clamp(0.0, 1.0) * anim * 0.9,
                        is_premul,
                    );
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
    let is_island = view.window_form == WindowForm::DynamicIsland;
    let dx = if is_island { island_controls_shift_x(view.dpi) } else { 0 };

    // 1. Settings gear button
    let gr = gear_button_rect(w as i32, view.dpi, anim);
    let (gcx, gcy, gcol) = draw_hover_button_bg(
        buf,
        (w, h),
        HoverBtnSpec { rc: gr, hovered: view.hover_btn == HoverButton::Gear, inverted: false, anim, pal, scale_f, is_premul: false },
    );
    draw_gear_icon(buf, (w, h), GearIconSpec { rc: gr, center: (gcx, gcy), scale_f, col: gcol, anim, is_premul: false });

    // 2. Mini-mode toggle button (hidden in DynamicIsland where Mini has no visual effect)
    if !is_island {
        let mr = mini_button_rect(w as i32, view.dpi, anim);
        let (mcx, mcy, mcol) = draw_hover_button_bg(
            buf,
            (w, h),
            HoverBtnSpec { rc: mr, hovered: view.hover_btn == HoverButton::Mini, inverted: view.mini_mode, anim, pal, scale_f, is_premul: false },
        );
        let (outer_hw, outer_hh) = (6.0 * scale_f, 4.5 * scale_f);
        let stroke_hw = 0.55 + 0.5 * scale_f.max(1.0);
        for y in (mr.1)..=(mr.3) {
            let fy = y as f32 + 0.5;
            for x in (mr.0)..=(mr.2) {
                let fx = x as f32 + 0.5;
                let d = sd_round_rect(fx, fy, mcx, mcy, outer_hw, outer_hh, 1.8 * scale_f);
                if d.abs() < stroke_hw {
                    blend_px(buf, w, h, x, y, mcol, (1.0 - d.abs() / stroke_hw).clamp(0.0, 1.0) * anim * 0.92);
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
    }

    // 3. Compact SMTC media controls (Prev / Play-Pause / Next / [Repeat for music players])
    if view.show_media_controls && w >= (250.0 * scale_f).round() as usize {
        if view.show_repeat {
            let rr = shift_btn_rect_x(media_repeat_rect(w as i32, view.dpi, anim), dx);
            let rep_on = view.repeat_mode != RepeatMode::Off;
            let (rcx, rcy, rcol) = draw_hover_button_bg(
                buf,
                (w, h),
                HoverBtnSpec { rc: rr, hovered: view.hover_btn == HoverButton::MediaRepeat, inverted: rep_on, anim, pal, scale_f, is_premul: false },
            );
            draw_repeat_icon(buf, (w, h), RepeatIconSpec { center: (rcx, rcy), mode: view.repeat_mode, scale_f, col: rcol, anim, is_premul: false });
        }

        let nr = shift_btn_rect_x(media_next_rect(w as i32, view.dpi, anim, view.show_repeat), dx);
        let (ncx, ncy, ncol) = draw_hover_button_bg(
            buf,
            (w, h),
            HoverBtnSpec { rc: nr, hovered: view.hover_btn == HoverButton::MediaNext, inverted: false, anim, pal, scale_f, is_premul: false },
        );
        draw_skip_icon(buf, (w, h), SkipIconSpec { center: (ncx, ncy), dir: 1.0, scale_f, col: ncol, anim, is_premul: false });

        let pr = shift_btn_rect_x(media_play_rect(w as i32, view.dpi, anim, view.show_repeat), dx);
        let (pcx, pcy, pcol) = draw_hover_button_bg(
            buf,
            (w, h),
            HoverBtnSpec { rc: pr, hovered: view.hover_btn == HoverButton::MediaPlay, inverted: false, anim, pal, scale_f, is_premul: false },
        );
        draw_play_pause_icon(buf, (w, h), PlayPauseIconSpec { center: (pcx, pcy), is_playing: view.is_playing, scale_f, col: pcol, anim, is_premul: false });

        let vr = shift_btn_rect_x(media_prev_rect(w as i32, view.dpi, anim, view.show_repeat), dx);
        let (vcx, vcy, vcol) = draw_hover_button_bg(
            buf,
            (w, h),
            HoverBtnSpec { rc: vr, hovered: view.hover_btn == HoverButton::MediaPrev, inverted: false, anim, pal, scale_f, is_premul: false },
        );
        draw_skip_icon(buf, (w, h), SkipIconSpec { center: (vcx, vcy), dir: -1.0, scale_f, col: vcol, anim, is_premul: false });
    }

    // 4. Volume icon button right next to playback controls (opens vertical slider on hover)
    if w >= (250.0 * scale_f).round() as usize {
        let vr = shift_btn_rect_x(media_volume_rect(w as i32, view.dpi, anim), dx);
        let (icx, icy, icol) = draw_hover_button_bg(
            buf,
            (w, h),
            HoverBtnSpec { rc: vr, hovered: view.hover_btn == HoverButton::VolumeMute, inverted: false, anim, pal, scale_f, is_premul: false },
        );
        draw_speaker_icon(
            buf,
            (w, h),
            SpeakerIconSpec {
                center: (icx + 0.3 * scale_f, icy),
                level: view.volume_level,
                muted: view.volume_muted,
                scale_f,
                col: icol,
                alpha: anim,
                is_premul: false,
            },
        );
    }
}

struct PlayPauseIconSpec {
    center: (f32, f32),
    is_playing: bool,
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
    is_premul: bool,
}

fn draw_play_pause_icon(buf: &mut [u32], dims: (usize, usize), spec: PlayPauseIconSpec) {
    let PlayPauseIconSpec { center, is_playing, scale_f, col, anim, is_premul } = spec;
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
                    put_ui_px(buf, (w, h), (x, y), col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95, is_premul);
                }
            } else {
                let tri_left = -3.0 * scale_f;
                let tri_right = 4.2 * scale_f;
                if dx >= tri_left - 0.8 && dx <= tri_right + 0.8 {
                    let t = ((dx - tri_left) / (tri_right - tri_left)).clamp(0.0, 1.0);
                    let lim = half_h * (1.0 - t);
                    let inv_h = 1.0 / (1.0f32 + (half_h / (tri_right - tri_left)).powi(2)).sqrt();
                    let d = ((dy.abs() - lim) * inv_h).max(tri_left - dx).max(dx - tri_right);
                    if d < 0.7 {
                        put_ui_px(buf, (w, h), (x, y), col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95, is_premul);
                    }
                }
            }
        }
    }
}

struct SkipIconSpec {
    center: (f32, f32),
    dir: f32,
    scale_f: f32,
    col: (u8, u8, u8),
    anim: f32,
    is_premul: bool,
}

fn draw_skip_icon(buf: &mut [u32], dims: (usize, usize), spec: SkipIconSpec) {
    let SkipIconSpec { center, dir, scale_f, col, anim, is_premul } = spec;
    let (w, h) = dims;
    let (cx, cy) = center;
    let half_h = 4.2 * scale_f;
    let r = (7.0 * scale_f).ceil() as i32;
    let y0 = (cy as i32 - r).max(0);
    let y1 = (cy as i32 + r).min(h as i32 - 1);
    let x0 = (cx as i32 - r).max(0);
    let x1 = (cx as i32 + r).min(w as i32 - 1);
    let inv_h = 1.0 / (1.0f32 + (half_h / (5.6 * scale_f)).powi(2)).sqrt();
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx) * dir;
            let tri_left = -4.5 * scale_f;
            let tri_right = 1.1 * scale_f;
            let t = ((dx - tri_left) / (tri_right - tri_left)).clamp(0.0, 1.0);
            let d_tri = ((dy.abs() - half_h * (1.0 - t)) * inv_h)
                .max(tri_left - dx)
                .max(dx - tri_right);
            let d_bar = sd_round_rect(dx, dy, 3.2 * scale_f, 0.0, 0.95 * scale_f, half_h, 0.4 * scale_f);
            let d = d_tri.min(d_bar);
            if d < 0.7 {
                put_ui_px(buf, (w, h), (x, y), col, (0.7 - d).clamp(0.0, 1.0) * anim * 0.95, is_premul);
            }
        }
    }
}

fn draw_rounded_border(buf: &mut [u32], w: usize, h: usize, pal: Palette, radius: f32, ai: VizAiFx, scale_f: f32) {
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let hw = w as f32 * 0.5 - 0.8;
    let hh = h as f32 * 0.5 - 0.8;
    let border_w = 0.55 + 0.55 * scale_f.max(1.0);
    let border_band = (radius + 3.0 + border_w).ceil() as usize;
    let band_y = border_band.min(h);
    let band_x = border_band.min(w);
    let y_bot_start = h.saturating_sub(band_y).max(band_y);
    let x_right_start = w.saturating_sub(band_x).max(band_x);
    let accent_mix = (ai.drop_flash * 0.72 + ai.kick_pulse * 0.28 + ai.buildup * 0.22).clamp(0.0, 0.88);
    let border_col = lerp_rgb(pal.border, pal.accent, accent_mix);
    let base_alpha = 0.85 + accent_mix * 0.12;

    let mut shade_border = |x: usize, y: usize| {
        let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, radius);
        if d.abs() < border_w {
            let cov = (1.0 - d.abs() / border_w).clamp(0.0, 1.0) * base_alpha;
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

#[inline(always)]
fn sample_mask_bilinear_q8(mask: &[u8], cw: usize, ch: usize, sx: f32, sy: f32) -> u32 {
    if sx <= -1.0 || sy <= -1.0 || sx >= cw as f32 || sy >= ch as f32 {
        return 0;
    }
    let ix0 = sx.floor() as i32;
    let iy0 = sy.floor() as i32;
    let fx = ((sx - ix0 as f32) * 16.0).clamp(0.0, 16.0) as u32;
    let fy = ((sy - iy0 as f32) * 16.0).clamp(0.0, 16.0) as u32;
    let ifx = 16 - fx;
    let ify = 16 - fy;
    let get = |x: i32, y: i32| -> u32 {
        if x >= 0 && y >= 0 && (x as usize) < cw && (y as usize) < ch {
            mask[y as usize * cw + x as usize] as u32
        } else {
            0
        }
    };
    let c00 = get(ix0, iy0);
    let c10 = get(ix0 + 1, iy0);
    let c01 = get(ix0, iy0 + 1);
    let c11 = get(ix0 + 1, iy0 + 1);
    (c00 * ifx * ify + c10 * fx * ify + c01 * ifx * fy + c11 * fx * fy + 128) >> 8
}

/// Soft feathered premultiplied backdrop behind hovered EdgeAura subtitles for crisp legibility.
pub struct SubtitleScrimSpec {
    pub center_x: f32,
    pub span_w: f32,
    pub y_bounds: (i32, i32),
    pub pal: Palette,
    pub alpha: f32,
    pub scale_f: f32,
}

pub fn draw_edge_subtitle_scrim(buf: &mut [u32], dims: (usize, usize), spec: SubtitleScrimSpec) {
    let SubtitleScrimSpec { center_x, span_w, y_bounds, pal, alpha, scale_f } = spec;
    let (w, h) = dims;
    let a = alpha.clamp(0.0, 0.55);
    if a <= 0.005 || w == 0 || h == 0 || span_w <= 4.0 {
        return;
    }
    let y0 = y_bounds.0.max(0);
    let y1 = y_bounds.1.min(h as i32);
    if y0 >= y1 {
        return;
    }
    let half_w = (span_w * 0.5 + 56.0 * scale_f).min(w as f32 * 0.48);
    let x0 = (center_x - half_w).floor().max(0.0) as i32;
    let x1 = (center_x + half_w).ceil().min(w as f32) as i32;
    if x0 >= x1 {
        return;
    }
    let inv_hw = 1.0 / half_w.max(1.0);
    let span_y = (y1 - y0).max(1) as f32;
    let col = lerp_rgb((7, 9, 14), pal.bg, 0.25);
    let a_256 = a * 256.0;
    for y in y0..y1 {
        let vy = (y - y0) as f32 / span_y;
        let v_fade = if vy < 0.28 {
            let t = vy / 0.28;
            t * t * (3.0 - 2.0 * t)
        } else if vy > 0.80 {
            let t = (1.0 - vy) / 0.20;
            t * t * (3.0 - 2.0 * t)
        } else {
            1.0
        };
        let row_a = v_fade * a_256;
        if row_a < 1.0 {
            continue;
        }
        for x in x0..x1 {
            let u = ((x as f32 + 0.5 - center_x).abs() * inv_hw).clamp(0.0, 1.0);
            let h_fade = 1.0 - u * u * (3.0 - 2.0 * u);
            let a_q8 = (row_a * h_fade) as u32;
            if a_q8 > 0 {
                blend_premul_px_q8(buf, w, h, x, y, col, a_q8);
            }
        }
    }
}

/// Premultiplied-alpha text compositor with smooth bilinear downscaling (for EdgeAura subtitles).
/// Uses an exact 1:1 integer fast path when `scale >= 0.996` for razor-sharp native GDI glyphs.
pub struct ScaledTextMaskSpec<'a> {
    pub mask: &'a [u8],
    pub crop: (usize, usize, usize, usize),
    pub pivot: (f32, f32),
    pub dst_center: (f32, f32),
    pub scale: f32,
    pub clip_y: (i32, i32),
    pub dst_clip_x: (i32, i32),
    pub color: (u8, u8, u8),
    pub alpha: f32,
    pub shadow: Option<((u8, u8, u8), f32)>,
}

pub fn composite_text_mask_premul_scaled_u8(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: ScaledTextMaskSpec<'_>,
) {
    let ScaledTextMaskSpec {
        mask,
        crop,
        pivot,
        dst_center,
        scale,
        clip_y,
        dst_clip_x,
        color,
        alpha,
        shadow,
    } = spec;
    let (w, h) = dims;
    let (mx0, my0, cw, ch) = crop;
    let sc = scale.clamp(0.25, 2.0);
    if alpha <= 0.005 || w == 0 || h == 0 || cw == 0 || ch == 0 {
        return;
    }
    let c0 = clip_y.0.max(0);
    let c1 = clip_y.1.min(h as i32);
    let cx0 = dst_clip_x.0.max(0);
    let cx1 = dst_clip_x.1.min(w as i32);
    if c0 >= c1 || cx0 >= cx1 {
        return;
    }
    let alpha_q8 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let (src_cx, src_cy) = pivot;
    let (dst_cx, dst_cy) = dst_center;

    if (sc - 1.0).abs() <= 0.004 {
        let off_x = (dst_cx - src_cx).round() as i32;
        let off_y = (dst_cy - src_cy).round() as i32;
        let rx0 = (cx0 - off_x - mx0 as i32).clamp(0, cw as i32) as usize;
        let rx1 = (cx1 - off_x - mx0 as i32).clamp(0, cw as i32) as usize;
        if rx0 >= rx1 {
            return;
        }
        if let Some((scol, smul)) = shadow {
            let s_alpha_q8 = (alpha.clamp(0.0, 1.0) * smul.clamp(0.0, 1.0) * 256.0) as u32;
            if s_alpha_q8 > 0 {
                for ry in 0..ch {
                    let dy = off_y + (my0 + ry) as i32 + 1;
                    if dy < c0 || dy >= c1 {
                        continue;
                    }
                    let mrow = ry * cw;
                    for rx in rx0..rx1 {
                        let cov = mask[mrow + rx] as u32;
                        if cov > 2 {
                            let dx = off_x + (mx0 + rx) as i32 + 1;
                            if dx >= cx0 && dx < cx1 {
                                blend_premul_px_q8(buf, w, h, dx, dy, scol, (cov * s_alpha_q8) >> 8);
                            }
                        }
                    }
                }
            }
        }
        for ry in 0..ch {
            let dy = off_y + (my0 + ry) as i32;
            if dy < c0 || dy >= c1 {
                continue;
            }
            let mrow = ry * cw;
            for rx in rx0..rx1 {
                let cov = mask[mrow + rx] as u32;
                if cov > 2 {
                    let dx = off_x + (mx0 + rx) as i32;
                    blend_premul_px_q8(buf, w, h, dx, dy, color, (cov * alpha_q8) >> 8);
                }
            }
        }
        return;
    }

    let inv_sc = 1.0 / sc;
    let dx_min = ((mx0 as f32 - src_cx) * sc + dst_cx).floor() as i32 - 1;
    let dx_max = (((mx0 + cw) as f32 - src_cx) * sc + dst_cx).ceil() as i32 + 1;
    let dy_min = ((my0 as f32 - src_cy) * sc + dst_cy).floor() as i32 - 1;
    let dy_max = (((my0 + ch) as f32 - src_cy) * sc + dst_cy).ceil() as i32 + 1;
    let x0 = dx_min.max(cx0);
    let x1 = dx_max.min(cx1);
    let y0 = dy_min.max(c0);
    let y1 = dy_max.min(c1);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let sx_start = (x0 as f32 + 0.5 - dst_cx) * inv_sc + src_cx - mx0 as f32 - 0.5;
    if let Some((scol, smul)) = shadow {
        let s_alpha_q8 = (alpha.clamp(0.0, 1.0) * smul.clamp(0.0, 1.0) * 256.0) as u32;
        if s_alpha_q8 > 0 {
            for dy in y0..y1 {
                let sy = (dy as f32 + 0.5 - dst_cy) * inv_sc + src_cy - my0 as f32 - 0.5;
                let sdy = dy + 1;
                if sdy < c0 || sdy >= c1 {
                    continue;
                }
                let mut sx = sx_start;
                for dx in x0..x1 {
                    let cov = sample_mask_bilinear_q8(mask, cw, ch, sx, sy);
                    if cov > 2 {
                        let sdx = dx + 1;
                        if sdx >= cx0 && sdx < cx1 {
                            blend_premul_px_q8(buf, w, h, sdx, sdy, scol, (cov * s_alpha_q8) >> 8);
                        }
                    }
                    sx += inv_sc;
                }
            }
        }
    }
    for dy in y0..y1 {
        let sy = (dy as f32 + 0.5 - dst_cy) * inv_sc + src_cy - my0 as f32 - 0.5;
        let mut sx = sx_start;
        for dx in x0..x1 {
            let cov = sample_mask_bilinear_q8(mask, cw, ch, sx, sy);
            if cov > 2 {
                blend_premul_px_q8(buf, w, h, dx, dy, color, (cov * alpha_q8) >> 8);
            }
            sx += inv_sc;
        }
    }
}

/// Premultiplied-alpha karaoke sweep compositor with smooth bilinear scale & opacity control.
pub struct ScaledKaraokeMaskSpec<'a> {
    pub mask: &'a [u8],
    pub crop: (usize, usize, usize, usize),
    pub pivot: (f32, f32),
    pub dst_center: (f32, f32),
    pub scale: f32,
    pub clip_y: (i32, i32),
    pub text_w: f32,
    pub progress: f32,
    pub enter: f32,
    pub opacity: f32,
    pub scale_f: f32,
    pub pal: Palette,
}

pub fn composite_karaoke_mask_premul_scaled_u8(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: ScaledKaraokeMaskSpec<'_>,
) {
    let ScaledKaraokeMaskSpec {
        mask,
        crop,
        pivot,
        dst_center,
        scale,
        clip_y,
        text_w,
        progress,
        enter,
        opacity,
        scale_f,
        pal,
    } = spec;
    let (w, h) = dims;
    let (mx0, my0, cw, ch) = crop;
    let sc = scale.clamp(0.25, 2.0);
    let op = opacity.clamp(0.0, 1.0);
    if w == 0 || h == 0 || cw == 0 || ch == 0 || text_w <= 0.0 || op <= 0.005 {
        return;
    }
    let c0 = clip_y.0.max(0);
    let c1 = clip_y.1.min(h as i32);
    if c0 >= c1 {
        return;
    }
    let (src_cx, src_cy) = pivot;
    let (dst_cx, dst_cy) = dst_center;
    let scaled_w = text_w * sc;
    let scaled_left = dst_cx - scaled_w * 0.5;
    let p = progress.clamp(0.0, 1.0);
    let ent = enter.clamp(0.0, 1.0);
    let base_alpha = (0.32 * ent.max(0.45) * op).clamp(0.0, 1.0);
    let lit_alpha = ((0.74 + 0.26 * ent) * op).clamp(0.0, 1.0);
    let feather = (36.0 * scale_f * sc).min(scaled_w * 0.24).max(10.0 * scale_f * sc);
    let inv_feather = 1.0 / feather;
    let clear_x = scaled_left + (scaled_w + feather) * p;
    let glow_col = lerp_rgb(pal.text, pal.accent, 0.45);
    let lit_col = lerp_rgb(pal.text, (255, 255, 255), 0.35);
    let shadow_col = (6, 8, 12);
    let shadow_q8 = (0.68 * op * 256.0) as u32;

    if (sc - 1.0).abs() <= 0.004 {
        let off_x = (dst_cx - src_cx).round() as i32;
        let off_y = (dst_cy - src_cy).round() as i32;
        let sx0 = ((scaled_left.floor() as i32 - 2).max(0) - off_x - mx0 as i32).clamp(0, cw as i32) as usize;
        let sx1 = (((scaled_left + scaled_w).ceil() as i32 + 2).min(w as i32) - off_x - mx0 as i32)
            .clamp(0, cw as i32) as usize;
        if sx0 >= sx1 {
            return;
        }
        // Pass 1: shadow + soft premultiplied glow halo
        for ry in 0..ch {
            let dy = off_y + (my0 + ry) as i32;
            if dy < c0 - 1 || dy > c1 {
                continue;
            }
            let mrow = ry * cw;
            for rx in sx0..sx1 {
                let cov = mask[mrow + rx] as u32;
                if cov <= 2 {
                    continue;
                }
                let dx = off_x + (mx0 + rx) as i32;
                let sdy = dy + 1;
                if sdy >= c0 && sdy < c1 {
                    let s_side = (cov * (shadow_q8 / 3)) >> 8;
                    let s_mid = (cov * (shadow_q8 / 2)) >> 8;
                    blend_premul_px_q8(buf, w, h, dx - 1, sdy, shadow_col, s_side);
                    blend_premul_px_q8(buf, w, h, dx, sdy, shadow_col, s_mid);
                    blend_premul_px_q8(buf, w, h, dx + 1, sdy, shadow_col, s_side);
                }
                if p > 0.001 {
                    let lit_t = ((clear_x - (dx as f32 + 0.5)) * inv_feather).clamp(0.0, 1.0);
                    if lit_t > 0.01 {
                        let ga_q8 = ((0.14 * ent * op * lit_t) * cov as f32) as u32;
                        if ga_q8 > 0 {
                            for (ox, oy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                                let gy = dy + oy;
                                if gy >= c0 && gy < c1 {
                                    blend_premul_px_q8(buf, w, h, dx + ox, gy, glow_col, ga_q8);
                                }
                            }
                        }
                    }
                }
            }
        }
        // Pass 2: crisp foreground text with feathered sweep
        for ry in 0..ch {
            let dy = off_y + (my0 + ry) as i32;
            if dy < c0 || dy >= c1 {
                continue;
            }
            let mrow = ry * cw;
            for rx in sx0..sx1 {
                let cov = mask[mrow + rx] as u32;
                if cov <= 2 {
                    continue;
                }
                let dx = off_x + (mx0 + rx) as i32;
                let lit_t = if p > 0.001 {
                    ((clear_x - (dx as f32 + 0.5)) * inv_feather).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let col = lerp_rgb(pal.text, lit_col, lit_t);
                let a_q8 = ((base_alpha + (lit_alpha - base_alpha) * lit_t) * cov as f32) as u32;
                blend_premul_px_q8(buf, w, h, dx, dy, col, a_q8);
            }
        }
        return;
    }

    let inv_sc = 1.0 / sc;
    let x0 = ((mx0 as f32 - src_cx) * sc + dst_cx)
        .floor()
        .max(scaled_left - 2.0)
        .max(0.0) as i32;
    let x1 = (((mx0 + cw) as f32 - src_cx) * sc + dst_cx)
        .ceil()
        .min(scaled_left + scaled_w + 2.0)
        .min(w as f32) as i32;
    let y0 = (((my0 as f32 - src_cy) * sc + dst_cy).floor() as i32 - 1).max(c0);
    let y1 = ((((my0 + ch) as f32 - src_cy) * sc + dst_cy).ceil() as i32 + 1).min(c1);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let sx_start = (x0 as f32 + 0.5 - dst_cx) * inv_sc + src_cx - mx0 as f32 - 0.5;

    // Pass 1: drop shadow + subtle glow halo
    for dy in y0..y1 {
        let sy = (dy as f32 + 0.5 - dst_cy) * inv_sc + src_cy - my0 as f32 - 0.5;
        let mut sx = sx_start;
        for dx in x0..x1 {
            let cov = sample_mask_bilinear_q8(mask, cw, ch, sx, sy);
            if cov > 2 {
                let sdy = dy + 1;
                if sdy >= c0 && sdy < c1 {
                    let s_side = (cov * (shadow_q8 / 3)) >> 8;
                    let s_mid = (cov * (shadow_q8 / 2)) >> 8;
                    blend_premul_px_q8(buf, w, h, dx - 1, sdy, shadow_col, s_side);
                    blend_premul_px_q8(buf, w, h, dx, sdy, shadow_col, s_mid);
                    blend_premul_px_q8(buf, w, h, dx + 1, sdy, shadow_col, s_side);
                }
                if p > 0.001 {
                    let lit_t = ((clear_x - (dx as f32 + 0.5)) * inv_feather).clamp(0.0, 1.0);
                    if lit_t > 0.01 {
                        let ga_q8 = ((0.12 * ent * op * lit_t) * cov as f32) as u32;
                        if ga_q8 > 0 {
                            for (ox, oy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                                let gy = dy + oy;
                                if gy >= c0 && gy < c1 {
                                    blend_premul_px_q8(buf, w, h, dx + ox, gy, glow_col, ga_q8);
                                }
                            }
                        }
                    }
                }
            }
            sx += inv_sc;
        }
    }
    // Pass 2: foreground scaled karaoke sweep
    for dy in y0..y1 {
        let sy = (dy as f32 + 0.5 - dst_cy) * inv_sc + src_cy - my0 as f32 - 0.5;
        let mut sx = sx_start;
        for dx in x0..x1 {
            let cov = sample_mask_bilinear_q8(mask, cw, ch, sx, sy);
            if cov > 2 {
                let lit_t = if p > 0.001 {
                    ((clear_x - (dx as f32 + 0.5)) * inv_feather).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let col = lerp_rgb(pal.text, lit_col, lit_t);
                let a_q8 = ((base_alpha + (lit_alpha - base_alpha) * lit_t) * cov as f32) as u32;
                blend_premul_px_q8(buf, w, h, dx, dy, col, a_q8);
            }
            sx += inv_sc;
        }
    }
}

/// Fast opaque-surface compositor for cropped u8 cached glyph alpha masks (zero GDI per frame).
pub struct TextMaskSpec<'a> {
    pub mask: &'a [u8],
    pub crop: (usize, usize, usize, usize),
    pub dst_y0: i32,
    pub clip_y: (i32, i32),
    pub scan_x: (usize, usize),
    pub color: (u8, u8, u8),
    pub alpha: f32,
    pub shadow_col: Option<(u8, u8, u8)>,
}

pub fn composite_text_mask_u8(buf: &mut [u32], dims: (usize, usize), spec: TextMaskSpec<'_>) {
    let TextMaskSpec { mask, crop, dst_y0, clip_y, scan_x, color, alpha, shadow_col } = spec;
    let (w, h) = dims;
    let (mx0, my0, cw, ch) = crop;
    if alpha <= 0.005 || w == 0 || h == 0 || cw == 0 || ch == 0 {
        return;
    }
    let sx0 = scan_x.0.max(mx0);
    let sx1 = scan_x.1.min(mx0 + cw).min(w);
    if sx0 >= sx1 {
        return;
    }
    let c0 = clip_y.0.max(0);
    let c1 = clip_y.1.min(h as i32);
    if c0 >= c1 {
        return;
    }
    let alpha_q8 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let rx0 = sx0 - mx0;
    let rx1 = sx1 - mx0;
    if let Some(scol) = shadow_col {
        let s_alpha_q8 = alpha_q8 >> 1;
        for ry in 0..ch {
            let dy = dst_y0 + (my0 + ry) as i32 + 1;
            if dy < c0 || dy >= c1 {
                continue;
            }
            let mrow = ry * cw;
            for rx in rx0..rx1 {
                let cov = mask[mrow + rx] as u32;
                if cov > 2 {
                    blend_px_q8(buf, w, h, (mx0 + rx + 1) as i32, dy, scol, (cov * s_alpha_q8) >> 8);
                }
            }
        }
    }
    for ry in 0..ch {
        let dy = dst_y0 + (my0 + ry) as i32;
        if dy < c0 || dy >= c1 {
            continue;
        }
        let mrow = ry * cw;
        for rx in rx0..rx1 {
            let cov = mask[mrow + rx] as u32;
            if cov > 2 {
                blend_px_q8(buf, w, h, (mx0 + rx) as i32, dy, color, (cov * alpha_q8) >> 8);
            }
        }
    }
}

/// Fast integer karaoke sweep compositor for cropped u8 cached glyph alpha masks.
pub struct KaraokeMaskSpec<'a> {
    pub mask: &'a [u8],
    pub crop: (usize, usize, usize, usize),
    pub dst_y0: i32,
    pub clip_y: (i32, i32),
    pub text_span: (f32, f32),
    pub progress: f32,
    pub enter: f32,
    pub scale_f: f32,
    pub pal: Palette,
}

pub fn composite_karaoke_mask_u8(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: KaraokeMaskSpec<'_>,
) {
    let KaraokeMaskSpec {
        mask,
        crop,
        dst_y0,
        clip_y,
        text_span,
        progress,
        enter,
        scale_f,
        pal,
    } = spec;
    let (w, h) = dims;
    let (mx0, my0, cw, ch) = crop;
    let (text_left, text_w) = text_span;
    if w == 0 || h == 0 || cw == 0 || ch == 0 || text_w <= 0.0 {
        return;
    }
    let c0 = clip_y.0.max(0);
    let c1 = clip_y.1.min(h as i32);
    if c0 >= c1 {
        return;
    }
    let p = progress.clamp(0.0, 1.0);
    let ent = enter.clamp(0.0, 1.0);
    let base_alpha = (0.28 * ent.max(0.45)).clamp(0.0, 1.0);
    let lit_alpha = (0.72 + 0.28 * ent).clamp(0.0, 1.0);
    let feather = (36.0 * scale_f).min(text_w * 0.24).max(12.0 * scale_f);
    let inv_feather = 1.0 / feather;
    let clear_x = text_left + (text_w + feather) * p;
    let glow_col = lerp_rgb(pal.text, pal.accent, 0.45);
    let lit_col = lerp_rgb(pal.text, (255, 255, 255), 0.35);

    let sx0 = ((text_left.floor() as i32 - 2).max(0) as usize).max(mx0);
    let sx1 = (((text_left + text_w).ceil() as i32 + 2).max(0) as usize)
        .min(mx0 + cw)
        .min(w);
    if sx0 >= sx1 {
        return;
    }
    let rx0 = sx0 - mx0;
    let rx1 = sx1 - mx0;

    // Pass 1: drop shadow + soft sung glow halo
    for ry in 0..ch {
        let dy = dst_y0 + (my0 + ry) as i32;
        if dy < c0 - 1 || dy > c1 {
            continue;
        }
        let mrow = ry * cw;
        for rx in rx0..rx1 {
            let cov = mask[mrow + rx] as u32;
            if cov <= 2 {
                continue;
            }
            let mx = mx0 + rx;
            let sdy = dy + 1;
            if sdy >= c0 && sdy < c1 {
                blend_px_q8(buf, w, h, mx as i32 + 1, sdy, pal.bg, (cov * 133) >> 8);
            }
            if p > 0.001 {
                let lit_t = ((clear_x - (mx as f32 + 0.5)) * inv_feather).clamp(0.0, 1.0);
                if lit_t > 0.01 {
                    let ga_q8 = ((0.12 * ent * lit_t) * cov as f32) as u32;
                    if ga_q8 > 0 {
                        for (ox, oy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                            let gy = dy + oy;
                            if gy >= c0 && gy < c1 {
                                add_px_q8(buf, w, h, mx as i32 + ox, gy, glow_col, ga_q8);
                            }
                        }
                    }
                }
            }
        }
    }

    // Pass 2: crisp foreground text with soft-feathered left-to-right sweep
    for ry in 0..ch {
        let dy = dst_y0 + (my0 + ry) as i32;
        if dy < c0 || dy >= c1 {
            continue;
        }
        let mrow = ry * cw;
        for rx in rx0..rx1 {
            let cov = mask[mrow + rx] as u32;
            if cov <= 2 {
                continue;
            }
            let mx = mx0 + rx;
            let lit_t = if p > 0.001 {
                ((clear_x - (mx as f32 + 0.5)) * inv_feather).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let col = lerp_rgb(pal.text, lit_col, lit_t);
            let a_q8 = ((base_alpha + (lit_alpha - base_alpha) * lit_t) * cov as f32) as u32;
            blend_px_q8(buf, w, h, mx as i32, dy, col, a_q8);
        }
    }
}

#[cfg(test)]
pub struct KaraokeMaskU32Spec<'a> {
    pub mask: &'a [u32],
    pub mw: usize,
    pub mh: usize,
    pub dst_y0: i32,
    pub clip_y0: i32,
    pub clip_y1: i32,
    pub text_left: f32,
    pub text_w: f32,
    pub progress: f32,
    pub enter: f32,
    pub scale_f: f32,
    pub pal: Palette,
}

#[cfg(test)]
pub fn composite_karaoke_mask(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: KaraokeMaskU32Spec<'_>,
) {
    let (w, h) = dims;
    let KaraokeMaskU32Spec {
        mask,
        mw,
        mh,
        dst_y0,
        clip_y0,
        clip_y1,
        text_left,
        text_w,
        progress,
        enter,
        scale_f,
        pal,
    } = spec;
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
        edge_intensity: (view.edge_intensity_pct as f32 / 100.0).clamp(0.2, 1.6),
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
        draw_rounded_border(buf, w, h, pal, radius, view.ai_fx, scale_f);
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

    for dancer in view.dancers {
        dancer.draw(buf, w, h, scale_f, pal);
    }

    if view.show_progress_bar {
        draw_progress_bar(
            buf,
            (w, h),
            ProgressBarSpec {
                dpi: view.dpi,
                pos_ms: view.ai_fx.track_pos_ms,
                dur_ms: view.ai_fx.track_dur_ms,
                pal,
                anim: 1.0,
                hover_expand: view.timeline_hover,
                hover_x: view.timeline_hover_x,
            },
        );
    }

    draw_default_frame_highlight(buf, w, h, &scene_ctx);
    draw_hover_controls(buf, w, h, view, scale_f);
    draw_rounded_border(buf, w, h, pal, radius, view.ai_fx, scale_f);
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
                    edge_layout: EdgeLayoutPreset::Center,
                    edge_intensity_pct: 100,
                    palette: pal,
                    custom_colors: custom,
                    phase: 1.2,
                    dpi: 96,
                    hover_anim: 1.0,
                    hover_btn: HoverButton::Gear,
                    show_media_controls: true,
                    is_playing: true,
                    show_repeat: true,
                    repeat_mode: RepeatMode::Off,
                    mini_mode: false,
                    volume_level: 0.65,
                    volume_muted: false,
                    vol_popup_open: false,
                    atmosphere_fx: false,
                    show_progress_bar: false,
                    timeline_hover: 0.0,
                    timeline_hover_x: None,
                    reactivity: SceneReactivity::default(),
                    island_expand: 1.0,
                    ai_fx: VizAiFx::default(),
                    fx: &fx,
                    joker: None,
                    dancers: &[],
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
                edge_layout: EdgeLayoutPreset::Center,
                edge_intensity_pct: 100,
                palette: PaletteKind::Aurora,
                custom_colors: CustomColors::default(),
                phase: 0.8,
                dpi: 96,
                hover_anim: 1.0,
                hover_btn: HoverButton::Mini,
                show_media_controls: true,
                is_playing: false,
                show_repeat: true,
                repeat_mode: RepeatMode::One,
                mini_mode: false,
                volume_level: 0.5,
                volume_muted: true,
                vol_popup_open: false,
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
                dancers: &[],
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
            &mut buf,
            (w, h),
            KaraokeMaskU32Spec {
                mask: &mask,
                mw: w,
                mh: 24,
                dst_y0: 30,
                clip_y0: 0,
                clip_y1: h as i32,
                text_left: 20.0,
                text_w: 200.0,
                progress: 0.5,
                enter: 1.0,
                scale_f: 1.0,
                pal,
            },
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
            edge_layout: EdgeLayoutPreset::Center,
            edge_intensity_pct: 100,
            palette: PaletteKind::Solar,
            custom_colors: CustomColors::default(),
            phase: 0.2,
            dpi: 96,
            hover_anim: 0.0,
            hover_btn: HoverButton::None,
            show_media_controls: false,
            is_playing: false,
            show_repeat: false,
            repeat_mode: RepeatMode::Off,
            mini_mode: false,
            volume_level: 0.8,
            volume_muted: false,
            vol_popup_open: false,
            atmosphere_fx: false,
            show_progress_bar: false,
            timeline_hover: 0.0,
            timeline_hover_x: None,
            reactivity: SceneReactivity::default(),
            island_expand: 1.0,
            ai_fx: VizAiFx::default(),
            fx: &fx,
            joker: None,
            dancers: &[],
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
            for base_w in [660, 492, 340, 250] {
                let w = (base_w * dpi + 48) / 96;
                let rects_music = [
                    media_prev_rect(w, dpi, 1.0, true),
                    media_play_rect(w, dpi, 1.0, true),
                    media_next_rect(w, dpi, 1.0, true),
                    media_repeat_rect(w, dpi, 1.0),
                    media_volume_rect(w, dpi, 1.0),
                    mini_button_rect(w, dpi, 1.0),
                    gear_button_rect(w, dpi, 1.0),
                ];
                for &(l, t, r, b) in &rects_music {
                    assert!(l >= 0 && t >= 0 && r <= w && l < r && t < b, "bounds failed on {base_w}@{dpi}: ({l}, {t}, {r}, {b})");
                }
                for pair in rects_music.windows(2) {
                    assert!(pair[0].2 <= pair[1].0, "overlap between {pair:?} on {base_w}@{dpi}");
                }
                let rects_nomusic = [
                    media_prev_rect(w, dpi, 1.0, false),
                    media_play_rect(w, dpi, 1.0, false),
                    media_next_rect(w, dpi, 1.0, false),
                    media_volume_rect(w, dpi, 1.0),
                ];
                for pair in rects_nomusic.windows(2) {
                    assert!(pair[0].2 <= pair[1].0, "nomusic overlap between {pair:?} on {base_w}@{dpi}");
                }
            }
            for base_ew in [560, 780, 1280, 1920] {
                let ew = (base_ew * dpi + 48) / 96;
                let eh = edge_aura_ribbon_max_h(dpi);
                let (tt, tb) = edge_aura_title_row_y(eh, dpi);
                for layout in [
                    EdgeLayoutPreset::Center,
                    EdgeLayoutPreset::Left,
                    EdgeLayoutPreset::Right,
                ] {
                    for show_rep in [true, false] {
                        let m = edge_aura_media_rects(ew, eh, dpi, show_rep, layout);
                        let cap = edge_aura_capsule_rect(ew, eh, dpi, true, show_rep, layout);
                        assert!(tt >= 0 && tb <= cap.1, "title row {tt}..{tb} must sit above capsule {cap:?}");
                        let mut erects = vec![m.prev, m.play, m.next];
                        if let Some(rr) = m.repeat {
                            erects.push(rr);
                        }
                        erects.push(m.volume);
                        for &(l, t, r, b) in &erects {
                            assert!(l >= cap.0 && t >= cap.1 && r <= cap.2 && b <= cap.3 && l < r && t < b);
                            assert!(l >= 0 && t >= 0 && r <= ew && b <= eh);
                        }
                        for pair in erects.windows(2) {
                            assert!(pair[0].2 <= pair[1].0, "EdgeAura overlap between {pair:?} ({layout:?})");
                        }
                        if layout == EdgeLayoutPreset::Center {
                            let center_x = (cap.0 + cap.2) / 2;
                            assert!((center_x - ew / 2).abs() <= 2, "EdgeAura center capsule must be centered");
                        }
                        let eg = edge_aura_gear_rect(ew, eh, dpi);
                        assert!(cap.2 <= eg.0 && eg.2 <= ew, "EdgeAura gear overlap on {base_ew}@{dpi} ({layout:?})");
                        if show_edge_aura_time(ew, dpi) {
                            let time_left = eg.0 - (116.0 * dpi as f32 / 96.0).round() as i32;
                            assert!(time_left >= cap.2, "EdgeAura time overlap on {base_ew}@{dpi} ({layout:?}): cap={cap:?} time_left={time_left}");
                        }
                    }
                }
            }
            let (pw, ph) = vol_popup_size(dpi);
            let (pt, pb) = vol_popup_track_y(ph, dpi);
            assert!(pw > 20 && ph > 80 && pt < pb && pb < ph);
            assert!((vol_frac_from_y(pt, pt, pb) - 1.0).abs() < 1e-6);
            assert!((vol_frac_from_y(pb, pt, pb) - 0.0).abs() < 1e-6);
            let mut pbuf = vec![0u32; (pw * ph) as usize];
            let pal = PaletteKind::Mono.colors_with_custom(CustomColors::default());
            draw_vertical_volume_popup(
                &mut pbuf,
                (pw as usize, ph as usize),
                VolumePopupSpec { dpi, level: 0.75, muted: false, dragging: false, anim: 1.0, pal },
            );
            assert_eq!((pbuf[0] >> 24) & 0xFF, 0);
            assert!((pbuf[(ph as usize / 2) * pw as usize + pw as usize / 2] >> 24) & 0xFF > 200);
        }
    }

    #[test]
    fn corner_alpha_cache_matches_symmetric_rounded_rect() {
        let w = 120usize;
        let h = 64usize;
        let mut buf = vec![0xFF33_6699u32; w * h];
        apply_rounded_alpha_premul_with_text_rows(&mut buf, w, h, 14.0, 0);
        // All 4 extreme outer corners must be fully transparent
        assert_eq!(buf[0], 0);
        assert_eq!(buf[w - 1], 0);
        assert_eq!(buf[(h - 1) * w], 0);
        assert_eq!(buf[(h - 1) * w + (w - 1)], 0);
        // Center pixel must remain fully opaque
        assert_eq!((buf[(h / 2) * w + w / 2] >> 24) & 0xFF, 255);
        // Check exact 4-way corner symmetry across the quadrant
        for y in 0..16 {
            for x in 0..16 {
                let a = (buf[y * w + x] >> 24) & 0xFF;
                assert_eq!(a, (buf[y * w + (w - 1 - x)] >> 24) & 0xFF);
                assert_eq!(a, (buf[(h - 1 - y) * w + x] >> 24) & 0xFF);
                assert_eq!(a, (buf[(h - 1 - y) * w + (w - 1 - x)] >> 24) & 0xFF);
            }
        }
        // Particle LUT sanity: brightest white core at index 0, fades to 0 at index 63
        let plut = particle_radial_lut();
        assert!(plut[0].0 > plut[10].0 && plut[63].0 == 0 && plut[63].1 == 0);
    }

    #[test]
    fn edge_aura_controls_anchor_to_bottom_ribbon_with_subtitle_stage() {
        for dpi in [96, 120, 144] {
            let rib_h = edge_aura_ribbon_max_h(dpi);
            let tall_h = rib_h + (128 * dpi + 48) / 96;
            let (t_short, b_short) = edge_aura_top_row_y(rib_h, dpi);
            let (t_tall, b_tall) = edge_aura_top_row_y(tall_h, dpi);
            assert_eq!(rib_h - b_short, tall_h - b_tall);
            assert_eq!(b_short - t_short, b_tall - t_tall);
            assert!(t_tall >= tall_h - rib_h);
        }
    }

    #[test]
    fn premul_scaled_subtitle_and_karaoke_preserve_invariants_and_scale() {
        let w = 260usize;
        let h = 100usize;
        let cw = 120usize;
        let ch = 20usize;
        let mask = vec![240u8; cw * ch];
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());

        let mut buf_small = vec![0u32; w * h];
        composite_karaoke_mask_premul_scaled_u8(
            &mut buf_small,
            (w, h),
            ScaledKaraokeMaskSpec {
                mask: &mask,
                crop: (70, 10, cw, ch),
                pivot: (130.0, 20.0),
                dst_center: (130.0, 50.0),
                scale: 0.72,
                clip_y: (0, h as i32),
                text_w: cw as f32,
                progress: 0.55,
                enter: 1.0,
                opacity: 0.46,
                scale_f: 1.0,
                pal,
            },
        );
        let mut buf_full = vec![0u32; w * h];
        draw_edge_subtitle_scrim(
            &mut buf_full,
            (w, h),
            SubtitleScrimSpec {
                center_x: 130.0,
                span_w: cw as f32,
                y_bounds: (20, 80),
                pal,
                alpha: 0.36,
                scale_f: 1.0,
            },
        );
        composite_karaoke_mask_premul_scaled_u8(
            &mut buf_full,
            (w, h),
            ScaledKaraokeMaskSpec {
                mask: &mask,
                crop: (70, 10, cw, ch),
                pivot: (130.0, 20.0),
                dst_center: (130.0, 50.0),
                scale: 1.0,
                clip_y: (0, h as i32),
                text_w: cw as f32,
                progress: 0.55,
                enter: 1.0,
                opacity: 1.0,
                scale_f: 1.0,
                pal,
            },
        );
        let mut buf_text = vec![0u32; w * h];
        composite_text_mask_premul_scaled_u8(
            &mut buf_text,
            (w, h),
            ScaledTextMaskSpec {
                mask: &mask,
                crop: (70, 10, cw, ch),
                pivot: (130.0, 20.0),
                dst_center: (130.0, 50.0),
                scale: 0.75,
                clip_y: (0, h as i32),
                dst_clip_x: (0, w as i32),
                color: pal.text,
                alpha: 0.65,
                shadow: Some(((6, 8, 12), 0.65)),
            },
        );

        let verify_premul = |buf: &[u32]| {
            for &px in buf {
                let a = (px >> 24) & 0xFF;
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                assert!(r <= a && g <= a && b <= a, "invalid premul {px:#010x}");
            }
        };
        verify_premul(&buf_small);
        verify_premul(&buf_full);
        verify_premul(&buf_text);

        // Sung center-left pixel must be significantly sharper (higher alpha) when hovered at full scale
        let small_a = (buf_small[50 * w + 100] >> 24) & 0xFF;
        let full_a = (buf_full[50 * w + 100] >> 24) & 0xFF;
        assert!(small_a > 40 && full_a > small_a + 60, "small_a={small_a}, full_a={full_a}");
        // Scaled-down text leaves far-edge pixels (130 - 54 = 76) transparent while full-scale fills them
        assert_eq!((buf_small[50 * w + 76] >> 24) & 0xFF, 0);
        assert!((buf_full[50 * w + 76] >> 24) & 0xFF > 150);
    }
}
