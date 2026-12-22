use crate::music_ai::{MusicMood, MusicTelemetry};
use crate::render::blend_px;
use crate::theme::{lerp_rgb, DancerKind, DancerSide, Palette};
use image::codecs::gif::GifDecoder;
use image::AnimationDecoder;
use std::f32::consts::TAU;
use std::io::Cursor;
use std::sync::OnceLock;

static TOOTHLESS_GIF: &[u8] = include_bytes!("../assets/dancer_toothless.gif");
static BREAKDANCE_GIF: &[u8] = include_bytes!("../assets/dancer_breakdance.gif");

const BREAKDANCE_GROOVE_END: usize = 86;
const BREAKDANCE_DROP_ENTRY: usize = 88;
const BREAKDANCE_SPIN_START: usize = 95;
const SWAP_FADE_SEC: f32 = 0.12;
const DROP_HOLD_SEC: f32 = 1.6;
const FLIP_COOLDOWN_SEC: f32 = 0.55;
const ALPHA_THRESHOLD: u8 = 16;

struct SpriteFrame {
    rgba: Vec<u8>,
    delay_sec: f32,
}

struct SpriteAnim {
    width: usize,
    height: usize,
    frames: Vec<SpriteFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSprite {
    Toothless,
    Breakdance,
}

struct FloorGlowParams {
    anchor_x: f32,
    floor_y: f32,
    draw_w: f32,
    scale_f: f32,
    hop_y: f32,
    energy: f32,
    drop: f32,
    idle: f32,
}

struct SpriteBlit<'a> {
    anim: &'a SpriteAnim,
    frame_idx: usize,
    pivot_x: f32,
    pivot_y: f32,
    draw_w: f32,
    draw_h: f32,
    sx: f32,
    sy: f32,
    tilt_rad: f32,
    flipped: bool,
    desat: f32,
    opacity: f32,
}

static TOOTHLESS_ANIM: OnceLock<Option<SpriteAnim>> = OnceLock::new();
static BREAKDANCE_ANIM: OnceLock<Option<SpriteAnim>> = OnceLock::new();

fn decode_gif(bytes: &[u8]) -> Option<SpriteAnim> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let decoded = decoder.into_frames().collect_frames().ok()?;
    if decoded.is_empty() {
        return None;
    }

    let first_buf = decoded[0].buffer();
    let full_w = first_buf.width() as usize;
    let full_h = first_buf.height() as usize;
    if full_w == 0 || full_h == 0 {
        return None;
    }

    let mut min_x = full_w;
    let mut min_y = full_h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any_opaque = false;

    for frame in &decoded {
        let img = frame.buffer();
        let fw = img.width() as usize;
        let fh = img.height() as usize;
        if fw != full_w || fh != full_h {
            continue;
        }
        let raw = img.as_raw();
        for (px_idx, px) in raw.as_chunks::<4>().0.iter().enumerate() {
            if px[3] > ALPHA_THRESHOLD {
                let x = px_idx % full_w;
                let y = px_idx / full_w;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                any_opaque = true;
            }
        }
    }

    let (crop_x, crop_y, crop_w, crop_h) = if any_opaque && min_x <= max_x && min_y <= max_y {
        (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
    } else {
        (0, 0, full_w, full_h)
    };

    let mut frames = Vec::with_capacity(decoded.len());
    for frame in &decoded {
        let img = frame.buffer();
        if img.width() as usize != full_w || img.height() as usize != full_h {
            continue;
        }
        let raw = img.as_raw();
        let mut rgba = Vec::with_capacity(crop_w * crop_h * 4);
        let row_bytes = crop_w * 4;
        for row in crop_y..(crop_y + crop_h) {
            let start = (row * full_w + crop_x) * 4;
            rgba.extend_from_slice(&raw[start..start + row_bytes]);
        }
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = if den == 0 {
            40.0
        } else {
            (num as f32 / den as f32).clamp(16.0, 250.0)
        };
        frames.push(SpriteFrame {
            rgba,
            delay_sec: ms / 1000.0,
        });
    }

    if frames.is_empty() {
        return None;
    }

    Some(SpriteAnim {
        width: crop_w,
        height: crop_h,
        frames,
    })
}

fn toothless_anim() -> Option<&'static SpriteAnim> {
    TOOTHLESS_ANIM.get_or_init(|| decode_gif(TOOTHLESS_GIF)).as_ref()
}

fn breakdance_anim() -> Option<&'static SpriteAnim> {
    BREAKDANCE_ANIM.get_or_init(|| decode_gif(BREAKDANCE_GIF)).as_ref()
}

fn sprite_anim(sprite: ActiveSprite) -> Option<&'static SpriteAnim> {
    match sprite {
        ActiveSprite::Toothless => toothless_anim(),
        ActiveSprite::Breakdance => breakdance_anim(),
    }
}

pub struct DancerState {
    kind: DancerKind,
    side: DancerSide,
    active_sprite: ActiveSprite,
    frame_idx: usize,
    frame_accum: f32,
    prev_sprite: Option<ActiveSprite>,
    prev_frame_idx: usize,
    swap_fade: f32,
    idle_level: f32,
    buildup_level: f32,
    drop_level: f32,
    energy_smooth: f32,
    drop_active: bool,
    drop_hold_timer: f32,
    idle_timer: f32,
    idle_phase: f32,
    hop_y: f32,
    hop_vy: f32,
    squash_pulse: f32,
    flipped: bool,
    flip_cooldown: f32,
    tilt_rad: f32,
    jitter_phase: f32,
    jitter_x: f32,
}

impl Default for DancerState {
    fn default() -> Self {
        Self::new()
    }
}

impl DancerState {
    pub fn new() -> Self {
        Self {
            kind: DancerKind::Combo,
            side: DancerSide::Right,
            active_sprite: ActiveSprite::Toothless,
            frame_idx: 0,
            frame_accum: 0.0,
            prev_sprite: None,
            prev_frame_idx: 0,
            swap_fade: 0.0,
            idle_level: 1.0,
            buildup_level: 0.0,
            drop_level: 0.0,
            energy_smooth: 0.0,
            drop_active: false,
            drop_hold_timer: 0.0,
            idle_timer: 1.0,
            idle_phase: 0.0,
            hop_y: 0.0,
            hop_vy: 0.0,
            squash_pulse: 0.0,
            flipped: false,
            flip_cooldown: 0.0,
            tilt_rad: 0.0,
            jitter_phase: 0.0,
            jitter_x: 0.0,
        }
    }

    pub fn set_kind(&mut self, kind: DancerKind) {
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        let desired = self.desired_sprite();
        if desired != self.active_sprite {
            self.switch_sprite(desired);
        }
    }

    pub fn set_side(&mut self, side: DancerSide) {
        self.side = side;
    }

    fn desired_sprite(&self) -> ActiveSprite {
        match self.kind {
            DancerKind::Toothless => ActiveSprite::Toothless,
            DancerKind::Breakdance => ActiveSprite::Breakdance,
            DancerKind::Combo => {
                if self.drop_active {
                    ActiveSprite::Breakdance
                } else {
                    ActiveSprite::Toothless
                }
            }
        }
    }

    fn switch_sprite(&mut self, next: ActiveSprite) {
        if self.active_sprite == next {
            return;
        }
        self.prev_sprite = Some(self.active_sprite);
        self.prev_frame_idx = self.frame_idx;
        self.swap_fade = 1.0;
        self.active_sprite = next;
        self.frame_accum = 0.0;
        if next == ActiveSprite::Breakdance && self.drop_active {
            let last = breakdance_anim()
                .map(|a| a.frames.len().saturating_sub(1))
                .unwrap_or(0);
            self.frame_idx = BREAKDANCE_DROP_ENTRY.min(last);
        } else {
            self.frame_idx = 0;
        }
    }

    pub fn update(&mut self, dt: f32, tel: &MusicTelemetry, active_audio: bool) {
        let dt = dt.clamp(0.0, 0.08);
        if dt <= 0.0 {
            return;
        }

        let is_idle_now = !active_audio || tel.is_silent || tel.music_confidence < 0.28;
        if is_idle_now {
            self.idle_timer += dt;
        } else {
            self.idle_timer = 0.0;
        }

        let was_drop = self.drop_active;
        if !is_idle_now && (tel.mood == MusicMood::Drop || tel.drop_erupted || tel.drop_intensity >= 0.56) {
            self.drop_active = true;
            self.drop_hold_timer = DROP_HOLD_SEC;
        } else if !is_idle_now && (tel.mood == MusicMood::Drop || tel.drop_intensity >= 0.42) {
            self.drop_hold_timer = DROP_HOLD_SEC;
        } else {
            self.drop_hold_timer = (self.drop_hold_timer - dt).max(0.0);
            if self.idle_timer > 0.45 || self.drop_hold_timer <= 0.0 {
                self.drop_active = false;
            }
        }

        let target_idle = if is_idle_now { 1.0 } else { 0.0 };
        let k_idle = 1.0 - (-(if is_idle_now { 4.5 } else { 8.0 }) * dt).exp();
        self.idle_level += (target_idle - self.idle_level) * k_idle;

        let target_buildup = if !is_idle_now && (tel.mood == MusicMood::Buildup || tel.pre_drop_armed) {
            tel.buildup_charge.clamp(0.25, 1.0)
        } else {
            0.0
        };
        let k_build = 1.0 - (-8.0 * dt).exp();
        self.buildup_level += (target_buildup - self.buildup_level) * k_build;

        let target_drop = if !is_idle_now && self.drop_active {
            tel.drop_intensity.clamp(0.45, 1.0)
        } else {
            0.0
        };
        let k_drop = 1.0 - (-(if target_drop > self.drop_level { 14.0 } else { 4.5 }) * dt).exp();
        self.drop_level += (target_drop - self.drop_level) * k_drop;

        let target_energy = if is_idle_now { 0.0 } else { tel.energy.clamp(0.0, 1.0) };
        let k_energy = 1.0 - (-8.0 * dt).exp();
        self.energy_smooth += (target_energy - self.energy_smooth) * k_energy;

        let desired = self.desired_sprite();
        if desired != self.active_sprite {
            self.switch_sprite(desired);
        } else if self.active_sprite == ActiveSprite::Breakdance && was_drop != self.drop_active {
            self.prev_sprite = Some(ActiveSprite::Breakdance);
            self.prev_frame_idx = self.frame_idx;
            self.swap_fade = 1.0;
            self.frame_accum = 0.0;
            if self.drop_active {
                let last = breakdance_anim()
                    .map(|a| a.frames.len().saturating_sub(1))
                    .unwrap_or(0);
                self.frame_idx = BREAKDANCE_DROP_ENTRY.min(last);
            } else {
                self.frame_idx = 0;
            }
        }

        if self.swap_fade > 0.0 {
            self.swap_fade = (self.swap_fade - dt / SWAP_FADE_SEC).max(0.0);
            if self.swap_fade <= 0.001 {
                self.swap_fade = 0.0;
                self.prev_sprite = None;
            }
        }

        self.idle_phase = (self.idle_phase + dt * 2.1).rem_euclid(TAU);

        if self.idle_level > 0.65 {
            self.frame_idx = 0;
            self.frame_accum = 0.0;
        } else if let Some(anim) = sprite_anim(self.active_sprite) {
            let len = anim.frames.len();
            if len > 0 {
                let bpm_ratio = (tel.bpm / 120.0).clamp(0.68, 1.65);
                let speed = if self.drop_active {
                    match self.active_sprite {
                        ActiveSprite::Breakdance => {
                            ((1.25 + 0.65 * tel.drop_intensity) * bpm_ratio).clamp(1.10, 2.10)
                        }
                        ActiveSprite::Toothless => {
                            ((1.40 + 0.65 * tel.drop_intensity) * bpm_ratio).clamp(1.25, 2.15)
                        }
                    }
                } else if tel.mood == MusicMood::Buildup || tel.pre_drop_armed {
                    (1.10 + 0.35 * tel.buildup_charge) * bpm_ratio
                } else if tel.mood == MusicMood::Groove {
                    (0.95 + 0.40 * tel.energy) * bpm_ratio
                } else {
                    (0.75 + 0.30 * tel.energy) * bpm_ratio
                };

                self.frame_accum += dt * speed;
                let last = len - 1;
                let mut steps = 0usize;
                while steps < 6 {
                    let cur_idx = self.frame_idx.min(last);
                    let delay = anim.frames[cur_idx].delay_sec.max(0.016);
                    if self.frame_accum < delay {
                        break;
                    }
                    self.frame_accum -= delay;
                    steps += 1;
                    if self.active_sprite == ActiveSprite::Breakdance {
                        if self.drop_active {
                            let spin_start = BREAKDANCE_SPIN_START.min(last);
                            if self.frame_idx >= last {
                                self.frame_idx = spin_start;
                            } else {
                                self.frame_idx += 1;
                            }
                        } else {
                            let groove_len = BREAKDANCE_GROOVE_END.min(len).max(1);
                            self.frame_idx = (self.frame_idx + 1) % groove_len;
                        }
                    } else {
                        self.frame_idx = (self.frame_idx + 1) % len;
                    }
                }
            }
        }

        // In-place vertical kick hops (never moves horizontally across the window)
        if tel.drop_erupted && !is_idle_now {
            self.hop_vy = self.hop_vy.max(155.0);
            self.squash_pulse = 0.85;
        }
        if tel.kick_hit && tel.kick_strength > 0.28 && !is_idle_now && self.hop_y <= 2.0 {
            if self.drop_active {
                self.hop_vy = self.hop_vy.max(75.0 + 70.0 * tel.kick_strength);
                self.squash_pulse = self.squash_pulse.max(0.55 * tel.kick_strength);
            } else {
                self.hop_vy = self.hop_vy.max(22.0 + 26.0 * tel.kick_strength);
                self.squash_pulse = self.squash_pulse.max(0.28 * tel.kick_strength);
            }
        }

        if self.hop_y > 0.0 || self.hop_vy > 0.0 {
            self.hop_vy -= 680.0 * dt;
            self.hop_y += self.hop_vy * dt;
            if self.hop_y <= 0.0 {
                if self.hop_vy < -45.0 {
                    self.squash_pulse = self.squash_pulse.max((-self.hop_vy / 220.0).min(0.45));
                }
                self.hop_y = 0.0;
                self.hop_vy = 0.0;
            }
        }
        self.squash_pulse *= (-12.0 * dt).exp();

        // Snare horizontal mirror flip
        self.flip_cooldown = (self.flip_cooldown - dt).max(0.0);
        if !is_idle_now
            && tel.snare_hit
            && tel.snare_strength > 0.42
            && self.flip_cooldown <= 0.0
            && (self.drop_active || tel.energy > 0.45)
        {
            self.flipped = !self.flipped;
            self.flip_cooldown = FLIP_COOLDOWN_SEC;
        }

        // Beat tilt & melodic sway
        let target_tilt = if is_idle_now {
            0.0
        } else {
            let sway = (tel.beat_phase * TAU).sin() * (0.045 + 0.065 * self.drop_level);
            let melody = tel.melody_delta.clamp(-1.0, 1.0) * 0.04 * (1.0 - self.idle_level);
            (sway + melody).clamp(-0.18, 0.18)
        };
        let k_tilt = 1.0 - (-12.0 * dt).exp();
        self.tilt_rad += (target_tilt - self.tilt_rad) * k_tilt;

        // Buildup micro-jitter while crouching
        if !is_idle_now && self.buildup_level > 0.25 {
            self.jitter_phase = (self.jitter_phase + dt * 52.0).rem_euclid(TAU);
            self.jitter_x = self.jitter_phase.sin() * 1.8 * self.buildup_level;
        } else {
            self.jitter_x *= (-16.0 * dt).exp();
        }
    }

    fn compute_scale(&self) -> (f32, f32) {
        let breath = self.idle_phase.sin() * 0.018 * self.idle_level;
        let crouch_y = 1.0 - 0.08 * self.buildup_level;
        let crouch_x = 1.0 + 0.06 * self.buildup_level;
        let squash = self.squash_pulse * 0.16;
        let sx = (crouch_x + squash - breath * 0.5).clamp(0.75, 1.28);
        let sy = (crouch_y - squash + breath).clamp(0.72, 1.25);
        (sx, sy)
    }

    pub fn draw(&self, buf: &mut [u32], w: usize, h: usize, scale_f: f32, pal: Palette) {
        if w < 64 || h < 48 || buf.len() < w * h {
            return;
        }
        let Some(anim) = sprite_anim(self.active_sprite) else {
            return;
        };

        let compact = (h as f32) < 165.0 * scale_f;
        let target_h = if compact {
            (h as f32 * 0.54).clamp(44.0 * scale_f, 74.0 * scale_f)
        } else {
            (h as f32 * 0.44).clamp(64.0 * scale_f, 136.0 * scale_f)
        };
        let margin_x = 12.0 * scale_f;
        let floor_y = (h as f32) - (8.0 * scale_f);
        let aspect = (anim.width as f32 / anim.height.max(1) as f32).max(0.25);
        let draw_w = (target_h * aspect).min(w as f32 * 0.34);
        let draw_h = draw_w / aspect;
        let anchor_x = match self.side {
            DancerSide::Right => (w as f32) - margin_x - draw_w * 0.5,
            DancerSide::Left => margin_x + draw_w * 0.5,
        };

        let glow = FloorGlowParams {
            anchor_x,
            floor_y,
            draw_w,
            scale_f,
            hop_y: self.hop_y,
            energy: self.energy_smooth,
            drop: self.drop_level,
            idle: self.idle_level,
        };
        draw_floor_glow(buf, w, h, &glow, pal);

        let (sx, sy) = self.compute_scale();
        let pivot_x = anchor_x + self.jitter_x * scale_f;
        let pivot_y = floor_y - self.hop_y * scale_f;
        let desat = 0.38 * self.idle_level;

        if self.swap_fade > 0.01 {
            if let Some(prev_kind) = self.prev_sprite {
                if let Some(prev_anim) = sprite_anim(prev_kind) {
                    let prev_aspect = (prev_anim.width as f32 / prev_anim.height.max(1) as f32).max(0.25);
                    let prev_w = (target_h * prev_aspect).min(w as f32 * 0.34);
                    let prev_h = prev_w / prev_aspect;
                    let prev_blit = SpriteBlit {
                        anim: prev_anim,
                        frame_idx: self.prev_frame_idx,
                        pivot_x,
                        pivot_y,
                        draw_w: prev_w,
                        draw_h: prev_h,
                        sx,
                        sy,
                        tilt_rad: self.tilt_rad,
                        flipped: self.flipped,
                        desat,
                        opacity: self.swap_fade,
                    };
                    draw_sprite_blit(buf, w, h, &prev_blit);
                }
            }
        }

        let cur_opacity = if self.swap_fade > 0.01 && self.prev_sprite.is_some() {
            1.0 - self.swap_fade
        } else {
            1.0
        };
        let cur_blit = SpriteBlit {
            anim,
            frame_idx: self.frame_idx,
            pivot_x,
            pivot_y,
            draw_w,
            draw_h,
            sx,
            sy,
            tilt_rad: self.tilt_rad,
            flipped: self.flipped,
            desat,
            opacity: cur_opacity,
        };
        draw_sprite_blit(buf, w, h, &cur_blit);
    }
}

fn draw_floor_glow(buf: &mut [u32], w: usize, h: usize, p: &FloorGlowParams, pal: Palette) {
    let shadow_scale = (1.0 - (p.hop_y / 90.0).min(0.45)).max(0.5);
    let spot_rx = (p.draw_w * 0.56).min(w as f32 * 0.24).max(8.0);
    let spot_ry = ((8.0 + 3.5 * p.drop) * p.scale_f).max(3.0);
    let shad_rx = (p.draw_w * 0.40 * shadow_scale).max(5.0);
    let shad_ry = (4.5 * p.scale_f * shadow_scale).max(2.0);

    let y0 = (p.floor_y - spot_ry - 2.0).floor().max(0.0) as i32;
    let y1 = (p.floor_y + spot_ry + 2.0).ceil().min((h - 1) as f32) as i32;
    let x0 = (p.anchor_x - spot_rx - 2.0).floor().max(0.0) as i32;
    let x1 = (p.anchor_x + spot_rx + 2.0).ceil().min((w - 1) as f32) as i32;

    let glow_col = lerp_rgb(pal.glow, pal.accent, p.drop);
    let glow_strength = (0.10 + 0.16 * p.energy + 0.18 * p.drop) * (1.0 - 0.65 * p.idle);

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - p.floor_y;
        let ndy_spot = dy / spot_ry;
        let ndy_shad = dy / shad_ry;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - p.anchor_x;
            let d_spot = (dx / spot_rx) * (dx / spot_rx) + ndy_spot * ndy_spot;
            if d_spot < 1.0 && glow_strength > 0.005 {
                let falloff = (1.0 - d_spot).powf(1.8);
                blend_px(buf, w, h, x, y, glow_col, falloff * glow_strength);
            }
            let d_shad = (dx / shad_rx) * (dx / shad_rx) + ndy_shad * ndy_shad;
            if d_shad < 1.0 {
                let falloff = (1.0 - d_shad).powf(1.4);
                blend_px(buf, w, h, x, y, (6, 8, 14), falloff * 0.42 * shadow_scale);
            }
        }
    }
}

fn draw_sprite_blit(buf: &mut [u32], w: usize, h: usize, blit: &SpriteBlit<'_>) {
    if blit.opacity <= 0.005 || blit.anim.frames.is_empty() {
        return;
    }
    let sw = blit.anim.width;
    let sh = blit.anim.height;
    if sw == 0 || sh == 0 {
        return;
    }
    let frame_idx = blit.frame_idx.min(blit.anim.frames.len() - 1);
    let src = &blit.anim.frames[frame_idx].rgba;
    if src.len() < sw * sh * 4 {
        return;
    }

    let dw = (blit.draw_w * blit.sx).max(1.0);
    let dh = (blit.draw_h * blit.sy).max(1.0);
    let hw = dw * 0.5;
    let (sin_t, cos_t) = blit.tilt_rad.sin_cos();

    let corners = [(-hw, -dh), (hw, -dh), (-hw, 0.0), (hw, 0.0)];
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (cx, cy) in corners {
        let rx = blit.pivot_x + cx * cos_t - cy * sin_t;
        let ry = blit.pivot_y + cx * sin_t + cy * cos_t;
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }

    let x0 = (min_x.floor() as i32 - 2).max(0);
    let x1 = (max_x.ceil() as i32 + 2).min(w as i32 - 1);
    let y0 = (min_y.floor() as i32 - 2).max(0);
    let y1 = (max_y.ceil() as i32 + 2).min(h as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let max_sx = sw - 1;
    let max_sy = sh - 1;
    let inv_dw = 1.0 / dw;
    let inv_dh = 1.0 / dh;

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - blit.pivot_y;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - blit.pivot_x;
            let lx = dx * cos_t + dy * sin_t;
            let ly = -dx * sin_t + dy * cos_t;

            let mut u_norm = lx * inv_dw + 0.5;
            let v_norm = ly * inv_dh + 1.0;
            if !(0.0..1.0).contains(&u_norm) || !(0.0..1.0).contains(&v_norm) {
                continue;
            }
            if blit.flipped {
                u_norm = 1.0 - u_norm;
            }

            let fx = u_norm * max_sx as f32;
            let fy = v_norm * max_sy as f32;
            let ix0 = (fx.floor() as usize).min(max_sx);
            let iy0 = (fy.floor() as usize).min(max_sy);
            let ix1 = (ix0 + 1).min(max_sx);
            let iy1 = (iy0 + 1).min(max_sy);
            let tx = fx - ix0 as f32;
            let ty = fy - iy0 as f32;

            let w00 = (1.0 - tx) * (1.0 - ty);
            let w10 = tx * (1.0 - ty);
            let w01 = (1.0 - tx) * ty;
            let w11 = tx * ty;

            let i00 = (iy0 * sw + ix0) * 4;
            let i10 = (iy0 * sw + ix1) * 4;
            let i01 = (iy1 * sw + ix0) * 4;
            let i11 = (iy1 * sw + ix1) * 4;

            let wa00 = w00 * src[i00 + 3] as f32;
            let wa10 = w10 * src[i10 + 3] as f32;
            let wa01 = w01 * src[i01 + 3] as f32;
            let wa11 = w11 * src[i11 + 3] as f32;

            let a_sum = wa00 + wa10 + wa01 + wa11;
            if a_sum <= 1.0 {
                continue;
            }

            let inv_a = 1.0 / a_sum;
            let mut r = (wa00 * src[i00] as f32
                + wa10 * src[i10] as f32
                + wa01 * src[i01] as f32
                + wa11 * src[i11] as f32)
                * inv_a;
            let mut g = (wa00 * src[i00 + 1] as f32
                + wa10 * src[i10 + 1] as f32
                + wa01 * src[i01 + 1] as f32
                + wa11 * src[i11 + 1] as f32)
                * inv_a;
            let mut b = (wa00 * src[i00 + 2] as f32
                + wa10 * src[i10 + 2] as f32
                + wa01 * src[i01 + 2] as f32
                + wa11 * src[i11 + 2] as f32)
                * inv_a;

            if blit.desat > 0.005 {
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                r += (luma - r) * blit.desat;
                g += (luma - g) * blit.desat;
                b += (luma - b) * blit.desat;
            }

            let alpha = (a_sum / 255.0).clamp(0.0, 1.0) * blit.opacity;
            blend_px(
                buf,
                w,
                h,
                x,
                y,
                (
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                ),
                alpha,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{CustomColors, PaletteKind};

    fn has_bottom_row_opaque(anim: &SpriteAnim) -> bool {
        let row_start = (anim.height - 1) * anim.width * 4;
        let row_end = anim.height * anim.width * 4;
        anim.frames.iter().any(|f| {
            f.rgba[row_start..row_end]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[3] > ALPHA_THRESHOLD)
        })
    }

    #[test]
    fn embedded_gifs_decode_and_tight_crop() {
        let toothless = toothless_anim().expect("toothless gif should decode");
        let breakdance = breakdance_anim().expect("breakdance gif should decode");

        assert!(toothless.frames.len() >= 100);
        assert!(breakdance.frames.len() >= 100);
        assert!(toothless.width <= 128 && toothless.height <= 110);
        assert!(breakdance.width <= 60 && breakdance.height <= 56);
        assert!(has_bottom_row_opaque(toothless));
        assert!(has_bottom_row_opaque(breakdance));
    }

    #[test]
    fn idle_groove_and_combo_drop_transitions() {
        let mut dancer = DancerState::new();
        dancer.set_kind(DancerKind::Combo);

        let silent = MusicTelemetry {
            is_silent: true,
            music_confidence: 0.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..20 {
            dancer.update(0.05, &silent, false);
        }
        assert_eq!(dancer.active_sprite, ActiveSprite::Toothless);
        assert_eq!(dancer.frame_idx, 0);
        assert!(dancer.idle_level > 0.8);

        let groove = MusicTelemetry {
            mood: MusicMood::Groove,
            music_confidence: 0.85,
            energy: 0.6,
            bpm: 128.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..20 {
            dancer.update(0.05, &groove, true);
        }
        assert_eq!(dancer.active_sprite, ActiveSprite::Toothless);
        assert!(dancer.frame_idx > 0);

        let drop_hit = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.95,
            drop_erupted: true,
            drop_intensity: 0.9,
            kick_hit: true,
            kick_strength: 0.9,
            energy: 0.95,
            bpm: 140.0,
            ..MusicTelemetry::default()
        };
        dancer.update(0.02, &drop_hit, true);
        assert_eq!(dancer.active_sprite, ActiveSprite::Breakdance);
        assert!(dancer.frame_idx >= BREAKDANCE_DROP_ENTRY);
        assert!(dancer.hop_y > 0.0);

        let bd_len = breakdance_anim().unwrap().frames.len();
        let drop_sustain = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.95,
            drop_intensity: 0.85,
            energy: 0.9,
            bpm: 140.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..160 {
            dancer.update(0.04, &drop_sustain, true);
            assert!(dancer.frame_idx >= BREAKDANCE_DROP_ENTRY && dancer.frame_idx < bd_len);
        }

        let calm = MusicTelemetry {
            mood: MusicMood::Calm,
            music_confidence: 0.7,
            energy: 0.15,
            drop_intensity: 0.0,
            bpm: 110.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..50 {
            dancer.update(0.05, &calm, true);
        }
        assert_eq!(dancer.active_sprite, ActiveSprite::Toothless);
    }

    #[test]
    fn corner_render_stays_on_selected_side() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let bg = crate::render::pack_px(12, 14, 22);
        let sizes = [(660usize, 250usize), (340usize, 116usize)];

        for (w, h) in sizes {
            for side in [DancerSide::Right, DancerSide::Left] {
                let mut buf = vec![bg; w * h];
                let mut dancer = DancerState::new();
                dancer.set_side(side);
                dancer.set_kind(DancerKind::Toothless);
                dancer.draw(&mut buf, w, h, 1.0, pal);

                let mid = w / 2;
                let mut left_changed = 0usize;
                let mut right_changed = 0usize;
                for y in 0..h {
                    let row = y * w;
                    for x in 0..w {
                        if buf[row + x] != bg {
                            if x < mid {
                                left_changed += 1;
                            } else {
                                right_changed += 1;
                            }
                        }
                    }
                }
                match side {
                    DancerSide::Right => {
                        assert!(right_changed > 50);
                        assert_eq!(left_changed, 0);
                    }
                    DancerSide::Left => {
                        assert!(left_changed > 50);
                        assert_eq!(right_changed, 0);
                    }
                }
            }
        }
    }
}
