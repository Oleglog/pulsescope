use crate::music_ai::{MusicMood, MusicTelemetry};
use crate::render::blend_px_q8;
use crate::scenes::{advance_edge_patrol, blend_premul_px_q8};
use crate::theme::{lerp_rgb, JokerSwitchConfig, Palette};
use std::env;
use std::f32::consts::TAU;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const JOKER_W: usize = 120;
const JOKER_H: usize = 156;
static JOKER_MAIN_RGB: &[u8] = include_bytes!("../assets/joker.rgb");
static JOKER_IDLE_RGB: &[u8] = include_bytes!("../assets/joker_idle.rgb");
static JOKER_BUILDUP_RGB: &[u8] = include_bytes!("../assets/joker_buildup.rgb");
static JOKER_PREDROP_RGB: &[u8] = include_bytes!("../assets/joker_predrop.rgb");
static JOKER_DROP_RGB: &[u8] = include_bytes!("../assets/joker_drop.rgb");

const SLOT_NAMES: [&str; 5] = ["idle", "main", "buildup", "predrop", "drop"];
const PACK_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

const JOKER_GREEN: (u8, u8, u8) = (68, 255, 118);
const JOKER_PURPLE: (u8, u8, u8) = (176, 82, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JokerFace {
    Idle,
    Main,
    Buildup,
    PreDrop,
    Drop,
}

impl JokerFace {
    fn index(self) -> usize {
        match self {
            Self::Idle => 0,
            Self::Main => 1,
            Self::Buildup => 2,
            Self::PreDrop => 3,
            Self::Drop => 4,
        }
    }

    fn builtin_rgb(self) -> &'static [u8] {
        match self {
            Self::Idle => JOKER_IDLE_RGB,
            Self::Main => JOKER_MAIN_RGB,
            Self::Buildup => JOKER_BUILDUP_RGB,
            Self::PreDrop => JOKER_PREDROP_RGB,
            Self::Drop => JOKER_DROP_RGB,
        }
    }
}

pub fn joker_pack_dir() -> PathBuf {
    if let Some(appdata) = env::var_os("APPDATA") {
        PathBuf::from(appdata).join("pulsescope").join("joker_pack")
    } else {
        PathBuf::from("joker_pack")
    }
}

pub fn ensure_pack_dir_with_readme() -> io::Result<PathBuf> {
    let dir = joker_pack_dir();
    fs::create_dir_all(&dir)?;
    let readme = dir.join("README.txt");
    if !readme.exists() {
        let text = concat!(
            "PulseScope — свой мем-пак для Джокера\r\n",
            "=====================================\r\n\r\n",
            "Положите сюда изображения для нужных состояний и нажмите\r\n",
            "\"Обновить пак\" в настройках (вкладка \"Герои\").\r\n\r\n",
            "Поддерживаемые имена файлов (без учёта регистра):\r\n",
            "  idle     — пауза, тишина или речь\r\n",
            "  main     — спокойная музыка / грув\r\n",
            "  buildup  — нарастание перед дропом\r\n",
            "  predrop  — короткая пауза / напряжение прямо перед взрывом\r\n",
            "  drop     — дроп\r\n\r\n",
            "Форматы: .png, .jpg, .jpeg, .webp, .bmp\r\n",
            "Картинки автоматически обрезаются и подгоняются под 120x156.\r\n",
            "Если какой-то файл отсутствует, используется встроенный Джокер.\r\n"
        );
        fs::write(&readme, text)?;
    }
    Ok(dir)
}

fn load_and_fit_sprite(path: &Path) -> Option<Vec<u8>> {
    let img = image::open(path).ok()?.to_rgb8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let target_ratio = JOKER_W as f32 / JOKER_H as f32;
    let src_ratio = w as f32 / h as f32;
    let (cx, cy, cw, ch) = if src_ratio > target_ratio {
        let cw = ((h as f32 * target_ratio).round() as u32).clamp(1, w);
        ((w - cw) / 2, 0, cw, h)
    } else {
        let ch = ((w as f32 / target_ratio).round() as u32).clamp(1, h);
        (0, (h - ch) / 3, w, ch)
    };
    let cropped = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();
    let resized = image::imageops::resize(
        &cropped,
        JOKER_W as u32,
        JOKER_H as u32,
        image::imageops::FilterType::CatmullRom,
    );
    let raw = resized.into_raw();
    if raw.len() == JOKER_W * JOKER_H * 3 {
        Some(raw)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropPattern {
    TurboRicochet,
    FloorMosh,
}

#[derive(Clone, Copy)]
struct DeformParams {
    cx: f32,
    cy: f32,
    base_w: f32,
    base_h: f32,
    sx: f32,
    sy: f32,
    angle: f32,
    shear_x: f32,
    persp_y: f32,
    bulge: f32,
    opacity: f32,
    tint: Option<((u8, u8, u8), f32)>,
    flip_x: bool,
    desaturate: f32,
}

fn oval_alpha_mask() -> &'static [u8] {
    static MASK: OnceLock<Vec<u8>> = OnceLock::new();
    MASK.get_or_init(|| {
        let mut mask = vec![0u8; JOKER_W * JOKER_H];
        let cx = JOKER_W as f32 * 0.5;
        let cy = JOKER_H as f32 * 0.49;
        let rx = JOKER_W as f32 * 0.47;
        let ry = JOKER_H as f32 * 0.48;
        for y in 0..JOKER_H {
            let ny = (y as f32 + 0.5 - cy) / ry;
            for x in 0..JOKER_W {
                let nx = (x as f32 + 0.5 - cx) / rx;
                let d = (nx * nx + ny * ny).sqrt();
                let a = if d <= 0.78 {
                    1.0
                } else if d >= 1.0 {
                    0.0
                } else {
                    let t = 1.0 - (d - 0.78) / 0.22;
                    t * t * (3.0 - 2.0 * t)
                };
                mask[y * JOKER_W + x] = (a * 255.0).round() as u8;
            }
        }
        mask
    })
}

#[derive(Clone)]
pub struct JokerState {
    switch_cfg: JokerSwitchConfig,
    custom_sprites: [Option<Vec<u8>>; 5],
    current_face: JokerFace,
    prev_face: JokerFace,
    face_blend: f32,
    fade_duration: f32,
    idle_timer: f32,
    idle_sadness: f32,
    buildup_confirm_timer: f32,
    face_hold_timer: f32,
    switch_cooldown: f32,
    last_cycle_bar: u32,
    cam_zoom: f32,
    cam_zoom_vel: f32,
    cam_zoom_cd: f32,

    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    speed_smooth: f32,
    curve_dir: f32,
    pattern: DropPattern,
    pattern_timer: f32,
    mood: MusicMood,

    // Expressive elastic character springs
    shear_x: f32,
    shear_vel: f32,
    persp_y: f32,
    persp_vel: f32,
    bulge: f32,
    bulge_vel: f32,
    squash: f32,
    squash_vel: f32,
    angle: f32,
    ang_vel: f32,
    spin_boost: f32,
    micro_x: f32,
    micro_y: f32,
    micro_vx: f32,
    micro_vy: f32,

    // Musical reaction envelopes
    kick_surge: f32,
    sub_rumble: f32,
    hihat_shiver: f32,
    beat_pulse: f32,
    snare_pop: f32,
    drop_flash: f32,
    crash_flash: f32,
    aura_hue_phase: f32,
    chord_glow: f32,
    drop_level: f32,
    buildup_level: f32,
    pre_drop_coil: f32,
    note_lean: f32,
    melody_drift: f32,
    brightness_smooth: f32,
    novelty_smooth: f32,
    bob_dir: f32,
    flip_x: bool,
    flip_cd: f32,
    wall_bonk: f32,
    last_x_bounce: f32,
    last_y_bounce: f32,
    time: f32,
    bar_phase: f32,
    shake_x: f32,
    shake_y: f32,
    trail: [(f32, f32, f32); 2],

    grabbed: bool,
    grab_offset_x: f32,
    grab_offset_y: f32,
    grab_last_px: f32,
    grab_last_py: f32,
    grab_vel_x: f32,
    grab_vel_y: f32,
    grab_moved_px: f32,
    fling_timer: f32,
    fling_vx: f32,
    fling_vy: f32,
    edge_x: f32,
    edge_dir: f32,
    edge_patrol_speed: f32,
}

struct JokerBounds {
    min_cx: f32,
    max_cx: f32,
    min_cy: f32,
    max_cy: f32,
    base_w: f32,
    base_h: f32,
    pad_x: f32,
    top_bound: f32,
    bot_bound: f32,
    compact: bool,
}

fn layout_bounds(w: usize, h: usize, scale_f: f32) -> JokerBounds {
    let wf = w as f32;
    let hf = h as f32;
    let compact = hf < 150.0 * scale_f;
    let base_h = if compact {
        (hf * 0.62).clamp(44.0 * scale_f, 76.0 * scale_f)
    } else {
        (hf * 0.44).clamp(66.0 * scale_f, 168.0 * scale_f)
    };
    let base_w = base_h * (JOKER_W as f32 / JOKER_H as f32);

    let pad_x = (if compact { 8.0 } else { 14.0 }) * scale_f;
    let top_bound = (if compact { 20.0 } else { 32.0 }) * scale_f;
    let bot_bound = (if compact { 8.0 } else { 16.0 }) * scale_f;

    let min_cx = (pad_x + base_w * 0.5).min(wf * 0.5);
    let max_cx = (wf - pad_x - base_w * 0.5).max(min_cx);
    let min_cy = (top_bound + base_h * 0.5).min(hf * 0.5);
    let max_cy = (hf - bot_bound - base_h * 0.5).max(min_cy);
    JokerBounds {
        min_cx,
        max_cx,
        min_cy,
        max_cy,
        base_w,
        base_h,
        pad_x,
        top_bound,
        bot_bound,
        compact,
    }
}

impl JokerState {
    pub fn new() -> Self {
        Self {
            switch_cfg: JokerSwitchConfig::default(),
            custom_sprites: std::array::from_fn(|_| None),
            current_face: JokerFace::Idle,
            prev_face: JokerFace::Idle,
            face_blend: 1.0,
            fade_duration: 0.16,
            idle_timer: 0.0,
            idle_sadness: 0.0,
            buildup_confirm_timer: 0.0,
            face_hold_timer: 0.0,
            switch_cooldown: 0.0,
            last_cycle_bar: 0,
            cam_zoom: 0.0,
            cam_zoom_vel: 0.0,
            cam_zoom_cd: 0.0,
            x: 0.5,
            y: 0.54,
            vx: 0.78,
            vy: 0.62,
            speed_smooth: 0.16,
            curve_dir: 1.0,
            pattern: DropPattern::TurboRicochet,
            pattern_timer: 0.0,
            mood: MusicMood::Calm,
            shear_x: 0.0,
            shear_vel: 0.0,
            persp_y: 0.0,
            persp_vel: 0.0,
            bulge: 0.0,
            bulge_vel: 0.0,
            squash: 0.0,
            squash_vel: 0.0,
            angle: 0.0,
            ang_vel: 0.0,
            spin_boost: 0.0,
            micro_x: 0.0,
            micro_y: 0.0,
            micro_vx: 0.0,
            micro_vy: 0.0,
            kick_surge: 0.0,
            sub_rumble: 0.0,
            hihat_shiver: 0.0,
            beat_pulse: 0.0,
            snare_pop: 0.0,
            drop_flash: 0.0,
            crash_flash: 0.0,
            aura_hue_phase: 0.0,
            chord_glow: 0.0,
            drop_level: 0.0,
            buildup_level: 0.0,
            pre_drop_coil: 0.0,
            note_lean: 0.0,
            melody_drift: 0.0,
            brightness_smooth: 0.35,
            novelty_smooth: 0.0,
            bob_dir: 1.0,
            flip_x: false,
            flip_cd: 0.0,
            wall_bonk: 0.0,
            last_x_bounce: 10.0,
            last_y_bounce: 10.0,
            time: 0.0,
            bar_phase: 0.0,
            shake_x: 0.0,
            shake_y: 0.0,
            trail: [(0.5, 0.54, 0.0); 2],
            grabbed: false,
            grab_offset_x: 0.0,
            grab_offset_y: 0.0,
            grab_last_px: 0.0,
            grab_last_py: 0.0,
            grab_vel_x: 0.0,
            grab_vel_y: 0.0,
            grab_moved_px: 0.0,
            fling_timer: 0.0,
            fling_vx: 0.0,
            fling_vy: 0.0,
            edge_x: 0.84,
            edge_dir: -1.0,
            edge_patrol_speed: 0.0,
        }
    }

    pub fn is_grabbed(&self) -> bool {
        self.grabbed
    }

    pub fn screen_center_radius(&self, w: usize, h: usize, scale_f: f32) -> (f32, f32, f32) {
        let b = layout_bounds(w, h, scale_f);
        let cx = b.min_cx + self.x.clamp(0.0, 1.0) * (b.max_cx - b.min_cx);
        let cy = b.min_cy + self.y.clamp(0.0, 1.0) * (b.max_cy - b.min_cy);
        let zoom_pull = (self.cam_zoom * 0.45).clamp(0.0, 0.65);
        let cx = cx + (w as f32 * 0.5 - cx) * zoom_pull;
        let cy = cy + (h as f32 * 0.52 - cy) * zoom_pull;
        (cx, cy, b.base_w.max(b.base_h) * 0.48)
    }

    pub fn hit_test(&self, px: f32, py: f32, w: usize, h: usize, scale_f: f32) -> bool {
        let (cx, cy, r) = self.screen_center_radius(w, h, scale_f);
        let dx = px - cx;
        let dy = py - cy;
        dx * dx + dy * dy <= r * r
    }

    pub fn impact_power(&self) -> f32 {
        let fling_speed = if self.fling_timer > 0.0 {
            (self.fling_vx * self.fling_vx + self.fling_vy * self.fling_vy).sqrt() * 0.45
        } else {
            0.0
        };
        let grab_speed = if self.grabbed {
            (self.grab_vel_x * self.grab_vel_x + self.grab_vel_y * self.grab_vel_y).sqrt() / 700.0
        } else {
            0.0
        };
        self.speed_smooth
            .max(fling_speed)
            .max(grab_speed)
            .clamp(0.35, 1.5)
    }

    pub fn begin_grab(&mut self, px: f32, py: f32, w: usize, h: usize, scale_f: f32) {
        let (cx, cy, _) = self.screen_center_radius(w, h, scale_f);
        self.grabbed = true;
        self.fling_timer = 0.0;
        self.grab_offset_x = cx - px;
        self.grab_offset_y = cy - py;
        self.grab_last_px = px;
        self.grab_last_py = py;
        self.grab_vel_x = 0.0;
        self.grab_vel_y = 0.0;
        self.grab_moved_px = 0.0;
        self.squash_vel -= 3.5;
        self.bulge_vel += 2.5;
    }

    pub fn drag_to(&mut self, px: f32, py: f32, dt: f32, w: usize, h: usize, scale_f: f32) {
        if !self.grabbed {
            return;
        }
        let dt = dt.clamp(0.004, 0.08);
        let dx = px - self.grab_last_px;
        let dy = py - self.grab_last_py;
        self.grab_last_px = px;
        self.grab_last_py = py;
        self.grab_moved_px += (dx * dx + dy * dy).sqrt();

        let ivx = dx / dt;
        let ivy = dy / dt;
        self.grab_vel_x += (ivx - self.grab_vel_x) * 0.45;
        self.grab_vel_y += (ivy - self.grab_vel_y) * 0.45;

        let b = layout_bounds(w, h, scale_f);
        let span_x = (b.max_cx - b.min_cx).max(1.0);
        let span_y = (b.max_cy - b.min_cy).max(1.0);
        self.x = ((px + self.grab_offset_x - b.min_cx) / span_x).clamp(0.0, 1.0);
        self.y = ((py + self.grab_offset_y - b.min_cy) / span_y).clamp(0.0, 1.0);

        self.ang_vel -= (ivx * 0.004).clamp(-14.0, 14.0);
        self.shear_vel += (ivx * 0.0012).clamp(-6.0, 6.0);
        let speed_px = (ivx * ivx + ivy * ivy).sqrt();
        if speed_px > 900.0 {
            self.squash_vel += 3.2;
            self.bulge_vel += 2.4;
            self.wall_bonk = self.wall_bonk.max(0.7);
        }
    }

    pub fn end_grab(&mut self, w: usize, h: usize, scale_f: f32) {
        if !self.grabbed {
            return;
        }
        self.grabbed = false;
        if self.grab_moved_px < 6.0 * scale_f {
            // Quick click BONK
            self.squash_vel += 9.5;
            self.spin_boost += self.bob_dir * TAU;
            self.bulge_vel += 5.5;
            self.wall_bonk = 1.0;
            self.bob_dir = -self.bob_dir;
            self.flip_x = !self.flip_x;
            return;
        }
        let b = layout_bounds(w, h, scale_f);
        let span_x = (b.max_cx - b.min_cx).max(40.0);
        let span_y = (b.max_cy - b.min_cy).max(30.0);
        let nvx = (self.grab_vel_x / span_x).clamp(-5.5, 5.5);
        let nvy = (self.grab_vel_y / span_y).clamp(-5.5, 5.5);
        let mag = (nvx * nvx + nvy * nvy).sqrt();
        if mag > 0.35 {
            self.fling_vx = nvx;
            self.fling_vy = nvy;
            self.fling_timer = 1.35;
            self.vx = nvx / mag;
            self.vy = nvy / mag;
            self.speed_smooth = self.speed_smooth.max(mag.min(3.2));
            self.spin_boost += (if nvx >= 0.0 { 1.0 } else { -1.0 }) * TAU * (mag * 0.4).min(1.8);
            self.squash_vel -= (mag * 1.4).min(5.5);
        }
    }

    pub fn on_character_collision(&mut self, nx: f32, ny: f32, power: f32) {
        let nlen = (nx * nx + ny * ny).sqrt().max(0.001);
        let ux = nx / nlen;
        let uy = ny / nlen;
        let p = power.clamp(0.35, 1.5);

        let dot_v = self.vx * ux + self.vy * uy;
        if dot_v < 0.0 {
            self.vx -= 2.0 * dot_v * ux;
            self.vy -= 2.0 * dot_v * uy;
        } else {
            self.vx = ux;
            self.vy = uy;
        }
        let vm = (self.vx * self.vx + self.vy * self.vy).sqrt().max(0.001);
        self.vx /= vm;
        self.vy /= vm;

        if self.fling_timer > 0.0 {
            let dot_f = self.fling_vx * ux + self.fling_vy * uy;
            if dot_f < 0.0 {
                self.fling_vx = (self.fling_vx - 1.9 * dot_f * ux).clamp(-5.5, 5.5);
                self.fling_vy = (self.fling_vy - 1.9 * dot_f * uy).clamp(-5.5, 5.5);
            } else {
                self.fling_vx = (self.fling_vx + ux * (1.2 + p)).clamp(-5.5, 5.5);
                self.fling_vy = (self.fling_vy + uy * (1.2 + p)).clamp(-5.5, 5.5);
            }
            self.fling_timer = self.fling_timer.max(0.65);
        }

        self.x = (self.x + ux * 0.03).clamp(0.0, 1.0);
        self.y = (self.y + uy * 0.03).clamp(0.0, 1.0);
        self.wall_bonk = 1.0;
        self.spin_boost += self.bob_dir * TAU * (0.45 + 0.45 * p);
        self.squash_vel += 5.0 + 3.5 * p;
        self.bulge_vel += 4.5;
        self.bob_dir = -self.bob_dir;
    }

    pub fn set_switch_config(&mut self, cfg: JokerSwitchConfig) {
        self.switch_cfg = cfg;
    }

    fn face_rgb(&self, face: JokerFace) -> &[u8] {
        self.custom_sprites[face.index()]
            .as_deref()
            .unwrap_or_else(|| face.builtin_rgb())
    }

    pub fn reload_custom_pack(&mut self) -> usize {
        self.reload_custom_pack_from(&joker_pack_dir())
    }

    pub fn reload_custom_pack_from(&mut self, dir: &Path) -> usize {
        let mut loaded = 0usize;
        for (idx, name) in SLOT_NAMES.iter().enumerate() {
            let mut found = None;
            for ext in PACK_EXTS {
                let candidate = dir.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    if let Some(rgb) = load_and_fit_sprite(&candidate) {
                        found = Some(rgb);
                        break;
                    }
                }
            }
            if found.is_some() {
                loaded += 1;
            }
            self.custom_sprites[idx] = found;
        }
        loaded
    }

    #[cfg(test)]
    pub fn current_face(&self) -> JokerFace {
        self.current_face
    }

    fn switch_face(&mut self, next: JokerFace, fade_sec: f32, bar_count: u32) {
        if self.current_face == next {
            return;
        }
        self.prev_face = self.current_face;
        self.current_face = next;
        self.face_blend = 0.0;
        self.fade_duration = fade_sec.clamp(0.03, 1.0);
        self.face_hold_timer = 0.0;
        self.switch_cooldown = self.switch_cfg.switch_cooldown_sec;
        self.last_cycle_bar = bar_count;
    }

    fn update_face_machine(&mut self, dt: f32, t: &MusicTelemetry, active_audio: bool) {
        self.face_hold_timer += dt;
        self.switch_cooldown = (self.switch_cooldown - dt).max(0.0);
        if self.face_blend < 1.0 {
            self.face_blend = (self.face_blend + dt / self.fade_duration.max(0.03)).min(1.0);
        }

        let cfg = self.switch_cfg.clone();
        let is_hard_silence = !active_audio || t.is_silent;
        let is_idle_signal =
            is_hard_silence || (t.music_confidence < cfg.idle_exit_confidence && t.energy < 0.14);

        if is_idle_signal {
            self.idle_timer += dt;
            self.buildup_confirm_timer = 0.0;
            let enter_wait = if is_hard_silence {
                (cfg.idle_enter_sec * 0.55).max(0.45)
            } else {
                cfg.idle_enter_sec
            };
            if self.idle_timer >= enter_wait && self.current_face != JokerFace::Idle {
                self.switch_face(JokerFace::Idle, cfg.crossfade_sec, t.bar_count);
            }
            return;
        }

        let music_confident = t.music_confidence >= cfg.idle_exit_confidence;
        if music_confident {
            self.idle_timer = 0.0;
        }

        // Immediate Drop snap (bypasses cooldown for punchy sync!)
        if active_audio
            && (t.drop_erupted || t.drop_intensity >= cfg.drop_energy_threshold)
            && self.current_face != JokerFace::Drop
        {
            self.buildup_confirm_timer = 0.0;
            if self.face_hold_timer >= 0.45
                || self.current_face == JokerFace::Idle
                || self.current_face == JokerFace::PreDrop
                || t.drop_erupted
            {
                self.switch_face(JokerFace::Drop, 0.05, t.bar_count);
                return;
            }
        }

        // Instant PreDrop freeze face right before eruption
        if active_audio
            && !t.is_silent
            && t.pre_drop_armed
            && !t.drop_erupted
            && t.drop_intensity < cfg.drop_energy_threshold
            && self.current_face != JokerFace::PreDrop
        {
            self.buildup_confirm_timer = 0.0;
            self.switch_face(JokerFace::PreDrop, 0.06, t.bar_count);
            return;
        }

        // Exit Idle smoothly as soon as music is confirmed
        if self.current_face == JokerFace::Idle && music_confident {
            self.switch_face(JokerFace::Main, cfg.crossfade_sec, t.bar_count);
            return;
        }

        // Return cleanly from PreDrop if tension passed without dropping
        if self.current_face == JokerFace::PreDrop && !t.pre_drop_armed && self.face_hold_timer >= 0.45 {
            self.switch_face(JokerFace::Main, cfg.crossfade_sec, t.bar_count);
            return;
        }

        // Long-drop 8-bar variation between Drop and Main faces without flickering
        if self.current_face == JokerFace::Drop
            && t.drop_intensity >= cfg.drop_release_threshold
            && t.is_downbeat
            && cfg.bar_cycle_bars > 0
            && t.bar_count.saturating_sub(self.last_cycle_bar) >= cfg.bar_cycle_bars
            && self.switch_cooldown <= 0.0
        {
            self.switch_face(JokerFace::Main, cfg.crossfade_sec, t.bar_count);
            return;
        }
        if self.current_face == JokerFace::Main
            && t.drop_intensity >= cfg.drop_energy_threshold
            && t.is_downbeat
            && cfg.bar_cycle_bars > 0
            && t.bar_count.saturating_sub(self.last_cycle_bar) >= cfg.bar_cycle_bars
            && self.switch_cooldown <= 0.0
        {
            self.switch_face(JokerFace::Drop, 0.06, t.bar_count);
            return;
        }

        // Confirmed Buildup face
        if t.mood == MusicMood::Buildup && t.buildup_charge >= 0.44 {
            self.buildup_confirm_timer += dt;
            if self.buildup_confirm_timer >= cfg.buildup_hold_enter_sec
                && self.current_face != JokerFace::Buildup
                && self.switch_cooldown <= 0.0
                && self.face_hold_timer >= cfg.min_hold_sec * 0.5
            {
                self.switch_face(JokerFace::Buildup, cfg.crossfade_sec, t.bar_count);
            }
            return;
        }
        self.buildup_confirm_timer = (self.buildup_confirm_timer - dt * 1.8).max(0.0);

        // Return smoothly to Main when leaving Drop/Buildup after min hold & cooldown
        let leaving_drop =
            self.current_face == JokerFace::Drop && t.drop_intensity < cfg.drop_release_threshold;
        let leaving_buildup =
            self.current_face == JokerFace::Buildup && t.mood != MusicMood::Buildup;
        if (leaving_drop || leaving_buildup)
            && self.face_hold_timer >= cfg.min_hold_sec
            && self.switch_cooldown <= 0.0
        {
            self.switch_face(JokerFace::Main, cfg.crossfade_sec, t.bar_count);
        }
    }

    fn toggle_drop_pattern(&mut self) {
        self.pattern = match self.pattern {
            DropPattern::TurboRicochet => DropPattern::FloorMosh,
            DropPattern::FloorMosh => DropPattern::TurboRicochet,
        };
        self.pattern_timer = 0.0;
        self.curve_dir = -self.curve_dir;
        if self.pattern == DropPattern::FloorMosh {
            self.vy = self.vy.min(-1.1);
            if self.vx.abs() < 0.35 {
                self.vx = if self.bob_dir >= 0.0 { 0.85 } else { -0.85 };
            }
        }
    }

    pub fn is_settled(&self) -> bool {
        self.idle_sadness >= 0.98
            && !self.grabbed
            && self.fling_timer <= 0.0
            && self.speed_smooth <= 0.002
            && self.micro_vy.abs() < 1.0
    }

    pub fn update(&mut self, dt: f32, t: &MusicTelemetry, active_audio: bool) {
        let dt = dt.clamp(0.001, 0.08);
        if active_audio {
            self.time += dt;
        }
        self.pattern_timer += dt;
        self.flip_cd = (self.flip_cd - dt).max(0.0);
        self.cam_zoom_cd = (self.cam_zoom_cd - dt).max(0.0);
        self.last_x_bounce += dt;
        self.last_y_bounce += dt;

        self.update_face_machine(dt, t, active_audio);

        // Store patrol velocity for compact EdgeAura ribbon mode
        let idle_damp = if active_audio && !t.is_silent {
            (1.0 - self.idle_sadness * 0.90).clamp(0.08, 1.0)
        } else {
            0.0
        };
        self.edge_patrol_speed = (0.015 + 0.038 * t.energy + 0.05 * self.drop_level) * idle_damp;

        let is_hard_silence = !active_audio || t.is_silent;
        let is_idle_signal = is_hard_silence
            || (t.music_confidence < self.switch_cfg.idle_exit_confidence && t.energy < 0.14);
        if is_idle_signal {
            let tau = if is_hard_silence { 0.75 } else { 1.4 };
            self.idle_sadness += (1.0 - self.idle_sadness) * (1.0 - (-dt / tau).exp());
        } else if t.music_confidence >= self.switch_cfg.idle_exit_confidence || t.drop_erupted {
            if self.idle_sadness > 0.35 {
                self.squash_vel += 6.2;
                self.micro_vy -= 85.0;
                self.vy = -0.85;
                self.idle_sadness = 0.0;
            } else {
                self.idle_sadness *= (-16.0 * dt).exp();
            }
        } else {
            self.idle_sadness *= (-8.0 * dt).exp();
        }

        self.beat_pulse *= (-8.5 * dt).exp();
        self.snare_pop *= (-11.0 * dt).exp();
        self.kick_surge *= (-5.8 * dt).exp();
        self.drop_flash *= (-3.8 * dt).exp();
        self.crash_flash *= (-4.8 * dt).exp();
        self.chord_glow *= (-4.2 * dt).exp();
        self.wall_bonk *= (-6.5 * dt).exp();

        let (mood, drop_target, buildup_target, energy, bpm, clarity, sub_target, roll_target, bright) =
            if active_audio {
                self.bar_phase = t.bar_phase;
                (
                    t.mood,
                    t.drop_intensity.clamp(0.0, 1.0),
                    t.buildup_charge.clamp(0.0, 1.0),
                    t.energy.clamp(0.0, 1.0),
                    t.bpm.clamp(72.0, 185.0),
                    t.pulse_clarity.clamp(0.0, 1.0),
                    t.sub_sustain.clamp(0.0, 1.0),
                    t.hihat_roll.clamp(0.0, 1.0),
                    t.brightness.clamp(0.0, 1.0),
                )
            } else {
                (MusicMood::Calm, 0.0, 0.0, 0.0, 112.0, 0.0, 0.0, 0.0, 0.35)
            };
        let tempo = (bpm / 120.0).clamp(0.72, 1.54);

        self.brightness_smooth += (bright - self.brightness_smooth) * (1.0 - (-4.0 * dt).exp());
        let nov_target = if active_audio {
            t.structure_novelty.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.novelty_smooth += (nov_target - self.novelty_smooth) * (1.0 - (-3.5 * dt).exp());

        let drop_k = if drop_target > self.drop_level {
            1.0 - (-10.0 * dt).exp()
        } else {
            1.0 - (-3.8 * dt).exp()
        };
        self.drop_level += (drop_target - self.drop_level) * drop_k;
        self.buildup_level += (buildup_target - self.buildup_level) * (1.0 - (-4.5 * dt).exp());

        let sub_k = if sub_target > self.sub_rumble {
            1.0 - (-14.0 * dt).exp()
        } else {
            1.0 - (-5.5 * dt).exp()
        };
        self.sub_rumble += (sub_target - self.sub_rumble) * sub_k;

        let roll_k = if roll_target > self.hihat_shiver {
            1.0 - (-12.0 * dt).exp()
        } else {
            1.0 - (-6.5 * dt).exp()
        };
        self.hihat_shiver += (roll_target - self.hihat_shiver) * roll_k;

        let coil_target = if active_audio && t.pre_drop_armed {
            1.0
        } else {
            0.0
        };
        self.pre_drop_coil += (coil_target - self.pre_drop_coil) * (1.0 - (-9.0 * dt).exp());

        let prev_mood = self.mood;
        self.mood = mood;
        let in_drop = mood == MusicMood::Drop || self.drop_level >= 0.45;
        let in_buildup = mood == MusicMood::Buildup && !in_drop;
        let in_groove = mood == MusicMood::Groove && !in_drop && !in_buildup;

        let fresh_drop =
            active_audio && (t.drop_erupted || (mood == MusicMood::Drop && prev_mood != MusicMood::Drop));
        if fresh_drop {
            let hype = 1.15 + self.buildup_level * 0.75;
            self.spin_boost += self.bob_dir * TAU * hype;
            self.squash_vel += 9.5;
            self.persp_vel += 7.5;
            self.bulge_vel += 8.2;
            if self.switch_cfg.cam_zoom_enabled {
                let strength = self.switch_cfg.cam_zoom_strength.clamp(0.0, 1.5);
                self.cam_zoom_vel += 11.5 * strength;
                self.cam_zoom = self.cam_zoom.max(0.28 * strength);
                self.bulge_vel += 6.0 * strength;
                self.cam_zoom_cd = 2.6;
            }
            self.drop_flash = 1.0;
            self.kick_surge = 1.0;
            self.speed_smooth = self
                .speed_smooth
                .max((1.40 + drop_target * 0.72) * tempo.max(0.94));
            self.toggle_drop_pattern();

            let whip = 0.55 + (self.time * 13.7).sin() * 0.35;
            let cw = whip.cos();
            let sw = whip.sin();
            let nvx = self.vx * cw - self.vy * sw;
            let nvy = self.vx * sw + self.vy * cw;
            self.vx = nvx;
            self.vy = nvy;
        } else if active_audio && t.phrase_change {
            self.curve_dir = -self.curve_dir;
            if in_drop && self.pattern_timer >= 4.0 {
                self.toggle_drop_pattern();
            }
        }

        if active_audio && t.kick_hit {
            let db_mult = if t.is_downbeat { 1.25 } else { 1.0 };
            let k = t.kick_strength.clamp(0.30, 1.0) * db_mult;
            self.beat_pulse = (0.72 * k + 0.32 * self.drop_level).min(1.0);
            self.bob_dir = -self.bob_dir;
            let rock = if in_drop {
                14.0 * k
            } else {
                (6.5 + energy * 4.5) * k
            };
            self.ang_vel += self.bob_dir * rock;
            self.squash_vel += if in_drop { 8.5 * k } else { 4.4 * k };
            self.persp_vel += if in_drop { 6.6 * k } else { 4.2 * k };
            self.bulge_vel += if in_drop { 6.2 * k } else { 2.4 * k };
            self.micro_vy += 110.0 * k;
            self.kick_surge = (self.kick_surge + 0.52 * k).min(1.0);

            if in_drop && self.pattern == DropPattern::FloorMosh {
                self.vy = -(1.45 + 0.55 * self.drop_level) * k.min(1.15);
            }
            if in_drop
                && t.is_downbeat
                && t.kick_strength > 0.78
                && t.sub_sustain > 0.55
                && self.cam_zoom_cd <= 0.0
                && self.switch_cfg.cam_zoom_enabled
            {
                let strength = self.switch_cfg.cam_zoom_strength.clamp(0.0, 1.5);
                self.cam_zoom_vel += 7.5 * strength;
                self.cam_zoom_cd = 3.2;
            }
        }

        if active_audio && t.beat_tick {
            if in_groove || in_drop {
                self.persp_vel += 2.6 * (0.5 + 0.5 * clarity);
            }
            if in_drop && self.pattern == DropPattern::FloorMosh && self.vy > -0.30 {
                self.vy = -(1.30 + 0.45 * self.drop_level);
            }
        }

        if active_audio && t.snare_hit {
            let s = t.snare_strength.clamp(0.30, 1.0);
            self.snare_pop = s;
            self.shear_vel += -self.bob_dir * (4.4 + self.drop_level * 3.8) * s;
            self.ang_vel += -self.bob_dir * (4.8 + self.drop_level * 5.2) * s;
            self.micro_vx += -self.bob_dir * 125.0 * s;
            self.squash_vel += 3.0 * s;
            if in_drop && s > 0.65 && self.flip_cd <= 0.0 {
                self.flip_x = !self.flip_x;
                self.flip_cd = 0.45;
            }
        }

        if active_audio && t.hihat_hit {
            self.hihat_shiver = (self.hihat_shiver + 0.22).min(1.0);
            self.micro_x += (self.time * 91.0).sin() * 1.2;
        }
        if active_audio && t.crash_hit {
            self.crash_flash = 1.0;
            self.spin_boost += -self.bob_dir * TAU * 0.45;
            self.persp_vel += 4.5;
            self.bulge_vel += 4.2;
            self.micro_vy -= 80.0;
            self.squash_vel += 4.2;
        }

        if active_audio {
            if t.melody_note_onset > 0.15 {
                let onset = t.melody_note_onset.clamp(0.0, 1.0);
                let dir = if t.melody_delta.abs() < 0.05 {
                    0.32
                } else {
                    t.melody_delta
                };
                self.micro_vy -= dir * 108.0 * onset;
                self.ang_vel += dir * 4.8 * onset;
                self.shear_vel += dir * 1.8 * onset;
                if self.pattern != DropPattern::FloorMosh || !in_drop {
                    self.vy -= dir * 0.10 * onset;
                }
            }
            let pitch_centered = t.melody_pitch.clamp(0.0, 1.0) - 0.5;
            let target_lean = pitch_centered * (0.18 + 0.12 * energy);
            self.note_lean += (target_lean - self.note_lean) * (1.0 - (-7.5 * dt).exp());
            let target_drift = -pitch_centered * 8.5;
            self.melody_drift += (target_drift - self.melody_drift) * (1.0 - (-5.0 * dt).exp());

            if t.chord_change > 0.15 {
                self.aura_hue_phase += t.chord_change * 2.2 * dt + t.chord_change * 0.16;
                self.chord_glow = self.chord_glow.max(t.chord_change * 0.45);
            }
        } else {
            self.note_lean *= (-5.0 * dt).exp();
            self.melody_drift *= (-5.0 * dt).exp();
        }

        let motion_scale = if is_idle_signal {
            1.0
        } else {
            t.motion_scale.clamp(0.70, 1.30)
        };
        let target_speed = if !active_audio {
            0.0
        } else if is_idle_signal {
            0.035
        } else if in_drop {
            ((1.18 + self.drop_level * 1.05) * tempo.max(0.92) + self.kick_surge * 0.55) * motion_scale
        } else if in_buildup {
            if active_audio && t.pre_drop_armed {
                0.04
            } else {
                (0.13 + energy * 0.14) * (1.0 - self.buildup_level * 0.65) * motion_scale
            }
        } else if in_groove {
            ((0.30 + energy * 0.36 + clarity * 0.12) * tempo + self.kick_surge * 0.22) * motion_scale
        } else if self.current_face == JokerFace::Idle {
            0.09
        } else {
            (0.13 + energy * 0.14) * motion_scale
        };
        let speed_k = if is_idle_signal {
            1.0 - (-2.8 * dt).exp()
        } else if target_speed > self.speed_smooth {
            1.0 - (-12.0 * dt).exp()
        } else {
            1.0 - (-5.5 * dt).exp()
        };
        self.speed_smooth += (target_speed - self.speed_smooth) * speed_k;
        if !active_audio && self.speed_smooth < 0.01 {
            self.speed_smooth = 0.0;
        }

        let mut hit_x = false;
        let mut hit_y = false;

        if self.grabbed {
            // Position is driven directly by the user cursor while grabbed.
        } else if self.fling_timer > 0.0 {
            self.fling_timer = (self.fling_timer - dt).max(0.0);
            self.x += self.fling_vx * dt;
            self.y += self.fling_vy * dt;
            let drag = (-1.6 * dt).exp();
            self.fling_vx *= drag;
            self.fling_vy *= drag;
            if self.x <= 0.0 {
                self.x = 0.0;
                self.fling_vx = self.fling_vx.abs() * 0.86;
                hit_x = true;
            } else if self.x >= 1.0 {
                self.x = 1.0;
                self.fling_vx = -self.fling_vx.abs() * 0.86;
                hit_x = true;
            }
            if self.y <= 0.0 {
                self.y = 0.0;
                self.fling_vy = self.fling_vy.abs() * 0.86;
                hit_y = true;
            } else if self.y >= 1.0 {
                self.y = 1.0;
                self.fling_vy = -self.fling_vy.abs() * 0.86;
                hit_y = true;
            }
            let mag = (self.fling_vx * self.fling_vx + self.fling_vy * self.fling_vy).sqrt();
            if mag > 0.05 {
                self.vx = self.fling_vx / mag;
                self.vy = self.fling_vy / mag;
                self.speed_smooth = self.speed_smooth.max(mag.min(3.5));
            }
        } else if in_buildup {
            let pull = if active_audio && t.pre_drop_armed {
                1.0 - (-2.8 * dt).exp()
            } else {
                1.0 - (-3.8 * dt).exp()
            };
            self.x += (0.5 - self.x) * pull;
            self.y += (0.50 - self.y) * pull;
        } else if in_drop && self.pattern == DropPattern::FloorMosh {
            let horiz_speed = (self.speed_smooth * 0.78).max(0.45);
            let h_dir = if self.vx >= 0.0 { 1.0 } else { -1.0 };
            self.vy += 2.6 * dt;
            self.x += h_dir * horiz_speed * dt;
            self.y += self.vy * dt;
            if self.x <= 0.0 {
                self.x = 0.0;
                self.vx = self.vx.abs().max(0.6);
                hit_x = true;
            } else if self.x >= 1.0 {
                self.x = 1.0;
                self.vx = -self.vx.abs().max(0.6);
                hit_x = true;
            }
            if self.y <= 0.0 {
                self.y = 0.0;
                self.vy = self.vy.abs() * 0.85;
                hit_y = true;
            } else if self.y >= 1.0 {
                self.y = 1.0;
                self.vy = -(self.vy.abs() * 0.86).max(0.80);
                self.squash_vel += 5.5;
                hit_y = true;
            }
        } else {
            let mag = (self.vx * self.vx + self.vy * self.vy).sqrt().max(0.01);
            self.vx /= mag;
            self.vy /= mag;

            if in_groove || in_drop {
                let steer = self.curve_dir
                    * (if in_drop { 0.45 + 0.70 * self.drop_level } else { 0.28 })
                    * dt;
                let cs = steer.cos();
                let ss = steer.sin();
                let nvx = self.vx * cs - self.vy * ss;
                let nvy = self.vx * ss + self.vy * cs;
                self.vx = nvx;
                self.vy = nvy;
            }

            self.x += self.vx * self.speed_smooth * dt;
            self.y += self.vy * self.speed_smooth * dt;
            if self.x <= 0.0 {
                self.x = 0.0;
                self.vx = self.vx.abs();
                hit_x = true;
            } else if self.x >= 1.0 {
                self.x = 1.0;
                self.vx = -self.vx.abs();
                hit_x = true;
            }
            if self.y <= 0.0 {
                self.y = 0.0;
                self.vy = self.vy.abs();
                hit_y = true;
            } else if self.y >= 1.0 {
                self.y = 1.0;
                self.vy = -self.vy.abs();
                hit_y = true;
            }
        }

        self.x = self.x.clamp(0.0, 1.0);
        self.y = self.y.clamp(0.0, 1.0);
        if !self.grabbed && is_idle_signal && self.idle_sadness > 0.05 {
            self.y += (0.84 - self.y) * (1.0 - (-1.9 * dt).exp()) * self.idle_sadness;
            self.y = self.y.clamp(0.0, 1.0);
        }

        if hit_x || hit_y {
            if !(in_drop && self.pattern == DropPattern::FloorMosh) {
                let jitter = ((self.time * 19.3).sin() * 0.16).clamp(-0.20, 0.20);
                let cj = jitter.cos();
                let sj = jitter.sin();
                let nvx = self.vx * cj - self.vy * sj;
                let nvy = self.vx * sj + self.vy * cj;
                if nvx.abs() > 0.20 && nvy.abs() > 0.20 {
                    self.vx = nvx;
                    self.vy = nvy;
                }
            }
            self.wall_bonk = 1.0;
            self.squash_vel += 3.0 + self.drop_level * 3.4;
            self.bob_dir = -self.bob_dir;
            self.ang_vel += self.bob_dir * (4.4 + self.drop_level * 5.8);
            self.shear_vel += self.bob_dir * 2.4;
            if hit_x && self.flip_cd <= 0.0 {
                self.flip_x = !self.flip_x;
                self.flip_cd = 0.45;
            }
        }
        if hit_x {
            self.last_x_bounce = 0.0;
        }
        if hit_y {
            self.last_y_bounce = 0.0;
        }
        if (hit_x && self.last_y_bounce <= 0.14) || (hit_y && self.last_x_bounce <= 0.14) {
            self.spin_boost += TAU;
            self.bulge_vel += 4.5;
        }

        let micro_k = 145.0;
        let micro_damp = (-11.0 * dt).exp();
        self.micro_vx += -self.micro_x * micro_k * dt;
        self.micro_vy += (self.melody_drift - self.micro_y) * micro_k * dt;
        self.micro_vx *= micro_damp;
        self.micro_vy *= micro_damp;
        self.micro_x = (self.micro_x + self.micro_vx * dt).clamp(-18.0, 18.0);
        self.micro_y = (self.micro_y + self.micro_vy * dt).clamp(-18.0, 18.0);

        let shear_sway = if active_audio && (in_groove || in_drop) {
            (t.beat_phase * TAU).sin() * (0.12 + 0.14 * self.drop_level + 0.06 * clarity)
        } else {
            0.0
        };
        let target_shear = (shear_sway + self.note_lean * 0.45).clamp(-0.34, 0.34);
        self.shear_vel += (target_shear - self.shear_x) * 86.0 * dt;
        self.shear_vel *= (-8.5 * dt).exp();
        self.shear_x = (self.shear_x + self.shear_vel * dt).clamp(-0.42, 0.42);

        let target_persp = if in_buildup {
            -0.24 * self.buildup_level - 0.10 * self.pre_drop_coil
        } else {
            self.beat_pulse * (0.18 + 0.16 * self.drop_level) + self.idle_sadness * 0.18
        };
        self.persp_vel += (target_persp - self.persp_y) * 92.0 * dt;
        self.persp_vel *= (-8.8 * dt).exp();
        self.persp_y = (self.persp_y + self.persp_vel * dt).clamp(-0.38, 0.42);

        self.cam_zoom_vel += -self.cam_zoom * 28.0 * dt;
        self.cam_zoom_vel *= (-5.6 * dt).exp();
        self.cam_zoom = (self.cam_zoom + self.cam_zoom_vel * dt).clamp(0.0, 1.0);

        let target_bulge = (self.sub_rumble * (0.28 + 0.32 * self.drop_level) + self.drop_flash * 0.25)
            .clamp(0.0, 0.72);
        self.bulge_vel += (target_bulge - self.bulge) * 96.0 * dt;
        self.bulge_vel *= (-9.2 * dt).exp();
        self.bulge = (self.bulge + self.bulge_vel * dt).clamp(-0.18, 0.85);

        self.squash_vel += -self.squash * 105.0 * dt;
        self.squash_vel *= (-8.6 * dt).exp();
        self.squash = (self.squash + self.squash_vel * dt).clamp(-0.72, 0.82);

        let groove_sway = if in_groove && active_audio {
            (t.beat_phase * TAU).sin() * (0.06 + 0.07 * energy + 0.05 * clarity)
        } else {
            0.0
        };
        let target_angle = self.note_lean
            + groove_sway
            + self.bob_dir * (0.12 + 0.26 * self.drop_level) * self.beat_pulse;
        self.ang_vel += (target_angle - self.angle) * 68.0 * dt;
        self.ang_vel *= (-7.8 * dt).exp();
        self.angle += self.ang_vel * dt;
        self.spin_boost *= (-4.6 * dt).exp();

        let rumble_amp = self.sub_rumble * (0.24 + 0.32 * self.drop_level);
        let hat_amp = self.hihat_shiver * (0.07 + 0.10 * self.drop_level);
        let (base_sx, base_sy) = if in_drop {
            let amp = (0.42 + self.drop_level * 0.88 + self.beat_pulse * 0.34 + self.drop_flash * 0.42)
                .min(1.65);
            (
                ((self.time * 53.0).sin() + 0.65 * (self.time * 89.0).cos()) * amp,
                ((self.time * 61.0).cos() + 0.65 * (self.time * 103.0).sin()) * amp,
            )
        } else if in_buildup {
            let amp = self.buildup_level * 0.36 + self.pre_drop_coil * 0.22;
            (
                (self.time * 76.0).sin() * amp,
                (self.time * 70.0).cos() * amp,
            )
        } else if self.beat_pulse > 0.55 || self.snare_pop > 0.60 {
            let amp = self.beat_pulse * 0.15 + self.snare_pop * 0.14;
            (
                (self.time * 43.0).sin() * amp,
                (self.time * 49.0).cos() * amp,
            )
        } else {
            (0.0, 0.0)
        };
        self.shake_x = base_sx
            + (self.time * 34.0).sin() * rumble_amp
            + (self.time * 118.0).cos() * hat_amp;
        self.shake_y = base_sy
            + (self.time * 39.0).cos() * rumble_amp
            + (self.time * 127.0).sin() * hat_amp;

        let total_ang = self.angle + self.spin_boost;
        let k0 = 1.0 - (-20.0 * dt).exp();
        let k1 = 1.0 - (-10.5 * dt).exp();
        let prev0 = self.trail[0];
        self.trail[0].0 += (self.x - self.trail[0].0) * k0;
        self.trail[0].1 += (self.y - self.trail[0].1) * k0;
        self.trail[0].2 += (total_ang - self.trail[0].2) * k0;

        self.trail[1].0 += (prev0.0 - self.trail[1].0) * k1;
        self.trail[1].1 += (prev0.1 - self.trail[1].1) * k1;
        self.trail[1].2 += (prev0.2 - self.trail[1].2) * k1;
    }

    pub fn draw(&self, buf: &mut [u32], w: usize, h: usize, scale_f: f32, pal: Palette) {
        if w == 0 || h == 0 || buf.len() < w * h {
            return;
        }
        let wf = w as f32;
        let hf = h as f32;
        let b = layout_bounds(w, h, scale_f);
        let (base_w, base_h, compact) = (b.base_w, b.base_h, b.compact);
        let (pad_x, top_bound, bot_bound) = (b.pad_x, b.top_bound, b.bot_bound);
        let (min_cx, max_cx, min_cy, max_cy) = (b.min_cx, b.max_cx, b.min_cy, b.max_cy);

        let to_px = |nx: f32, ny: f32| -> (f32, f32) {
            (
                min_cx + nx.clamp(0.0, 1.0) * (max_cx - min_cx),
                min_cy + ny.clamp(0.0, 1.0) * (max_cy - min_cy),
            )
        };

        let bar_swell = (self.bar_phase * TAU).cos() * 0.025 * self.drop_level;
        let max_zoom = if compact { 1.48 } else { 1.95 };
        let zoom = (1.0
            + self.beat_pulse * 0.12
            + self.sub_rumble * 0.08
            + self.buildup_level * 0.14
            + self.drop_level * 0.16
            + self.drop_flash * 0.10
            + self.novelty_smooth * 0.05
            + self.cam_zoom * (if compact { 0.32 } else { 0.62 })
            + bar_swell
            - self.pre_drop_coil * 0.08
            - self.idle_sadness * 0.12)
            .clamp(0.76, max_zoom);
        let sx = zoom * (1.0 + self.squash * 0.22);
        let sy = zoom * (1.0 - self.squash * 0.18).max(0.66);

        let (cx0, cy0) = to_px(self.x, self.y);
        let micro_scale = if compact { 0.45 } else { 1.0 } * scale_f;
        let base_cx = (cx0 + self.micro_x * micro_scale + self.shake_x * 8.0 * scale_f)
            .clamp(pad_x + 8.0, wf - pad_x - 8.0);
        let base_cy = (cy0 + self.micro_y * micro_scale + self.shake_y * 8.0 * scale_f)
            .clamp(top_bound + 8.0, hf - bot_bound - 8.0);
        let zoom_pull = (self.cam_zoom * 0.45).clamp(0.0, 0.65);
        let cx = base_cx + (wf * 0.5 - base_cx) * zoom_pull;
        let cy = base_cy + (hf * 0.52 - base_cy) * zoom_pull;

        let glow_strength = (self.drop_level * 0.24
            + self.chord_glow * 0.14
            + self.beat_pulse * 0.12
            + self.crash_flash * 0.12
            + self.novelty_smooth * 0.08
            + self.wall_bonk * 0.10
            + self.buildup_level * 0.10)
            .min(0.36)
            * (1.0 - self.idle_sadness * 0.85).clamp(0.0, 1.0);
        if glow_strength > 0.03 {
            let phase_c = (self.aura_hue_phase + self.brightness_smooth * 1.4).sin() * 0.5 + 0.5;
            let mood_tint = lerp_rgb(JOKER_PURPLE, JOKER_GREEN, phase_c);
            let halo_col = lerp_rgb(pal.accent, mood_tint, 0.28);
            let rx = (base_w * sx * 0.80).max(1.0);
            let ry = (base_h * sy * 0.76).max(1.0);
            let inv_rx = 1.0 / rx;
            let inv_ry = 1.0 / ry;
            let gy0 = (cy - ry).floor().max(0.0) as i32;
            let gy1 = (cy + ry).ceil().min(hf - 1.0) as i32;
            let gs_256 = glow_strength * 256.0;
            for py in gy0..=gy1 {
                let ny = (py as f32 + 0.5 - cy) * inv_ry;
                let ny2 = ny * ny;
                if ny2 >= 1.0 {
                    continue;
                }
                let x_span = (1.0 - ny2).sqrt() * rx;
                let gx0 = (cx - x_span).floor().max(0.0) as i32;
                let gx1 = (cx + x_span).ceil().min(wf - 1.0) as i32;
                for px in gx0..=gx1 {
                    let nx = (px as f32 + 0.5 - cx) * inv_rx;
                    let d2 = nx * nx + ny2;
                    if d2 < 1.0 {
                        let f = 1.0 - d2;
                        blend_px_q8(buf, w, h, px, py, halo_col, (f * f * gs_256) as u32);
                    }
                }
            }
        }

        let mask = oval_alpha_mask();
        let total_ang = self.angle + self.spin_boost;
        let rgb_a = self.face_rgb(self.prev_face);
        let rgb_b = self.face_rgb(self.current_face);
        let mix_b = if self.prev_face == self.current_face {
            1.0
        } else {
            self.face_blend.clamp(0.0, 1.0)
        };
        let eff_bulge = (self.bulge + self.cam_zoom * 0.28).clamp(-0.18, 0.92);
        let desaturate = if self.switch_cfg.pause_desaturate {
            (self.idle_sadness * 0.82).clamp(0.0, 0.82)
        } else {
            0.0
        };

        // 2 subtle natural motion-blur ghosts ONLY during high speed / drops.
        if self.drop_level > 0.35 || self.speed_smooth > 0.95 {
            let ghosts = [(self.trail[1], 0.10), (self.trail[0], 0.20)];
            for (pose, alpha) in ghosts {
                let (tx, ty) = to_px(pose.0, pose.1);
                let gp = DeformParams {
                    cx: tx,
                    cy: ty,
                    base_w,
                    base_h,
                    sx,
                    sy,
                    angle: pose.2,
                    shear_x: self.shear_x * 0.7,
                    persp_y: self.persp_y * 0.7,
                    bulge: eff_bulge * 0.6,
                    opacity: alpha,
                    tint: Some((pal.accent, 0.20)),
                    flip_x: self.flip_x,
                    desaturate: 0.0,
                };
                draw_sprite_deformed(buf, (w, h), SpriteSrc { mask, rgb_a: rgb_b, rgb_b, mix_b: 1.0 }, gp, false);
            }
        }

        let main_params = DeformParams {
            cx,
            cy,
            base_w,
            base_h,
            sx,
            sy,
            angle: total_ang,
            shear_x: self.shear_x,
            persp_y: self.persp_y,
            bulge: eff_bulge,
            opacity: 0.97,
            tint: None,
            flip_x: self.flip_x,
            desaturate,
        };
        draw_sprite_deformed(buf, (w, h), SpriteSrc { mask, rgb_a, rgb_b, mix_b }, main_params, false);
    }

    /// Advances continuous EdgeAura patrol, bouncing off the hover control bar cleanly without teleporting.
    pub fn step_edge_patrol(
        &mut self,
        dt: f32,
        active_audio: bool,
        avoid_norm: Option<(f32, f32)>,
    ) {
        if !active_audio {
            return;
        }
        advance_edge_patrol(
            &mut self.edge_x,
            &mut self.edge_dir,
            dt,
            self.edge_patrol_speed,
            avoid_norm,
        );
    }

    /// Draws a compact floating Joker badge along the EdgeAura ribbon (premultiplied alpha safe).
    /// Returns the painted vertical row span `(y0, y1_exclusive)` for dirty-rect DWM upload.
    pub fn draw_edge_aura(
        &self,
        buf: &mut [u32],
        w: usize,
        h: usize,
        scale_f: f32,
        pal: Palette,
    ) -> Option<(usize, usize)> {
        if w < 120 || h < 28 || buf.len() < w * h {
            return None;
        }
        let base_h = (36.0 * scale_f).min((h as f32 - 8.0 * scale_f).max(18.0));
        let base_w = base_h * (JOKER_W as f32 / JOKER_H as f32);
        let pad_x = (base_w * 0.6 + 18.0 * scale_f).min(w as f32 * 0.25);
        let cx = pad_x + self.edge_x.clamp(0.0, 1.0) * (w as f32 - pad_x * 2.0).max(1.0);
        let bounce = (self.beat_pulse * 4.5 + self.drop_level * 3.0) * scale_f;
        let cy = (h as f32 - base_h * 0.56 - 4.0 * scale_f - bounce).max(base_h * 0.5);
        let zoom = (1.0 + self.beat_pulse * 0.08 + self.drop_level * 0.10 - self.idle_sadness * 0.08)
            .clamp(0.84, 1.24);

        let glow_strength = (self.drop_level * 0.20 + self.beat_pulse * 0.12)
            .min(0.28)
            * (1.0 - self.idle_sadness * 0.85).clamp(0.0, 1.0);
        let mut min_y = ((cy - base_h * zoom * 0.65 - 4.0).floor().max(0.0) as usize).min(h);
        if glow_strength > 0.03 {
            let rx = (base_w * zoom * 0.85).max(1.0);
            let ry = (base_h * zoom * 0.72).max(1.0);
            let inv_rx = 1.0 / rx;
            let inv_ry = 1.0 / ry;
            let gy0 = (cy - ry).floor().max(0.0) as i32;
            let gy1 = (cy + ry).ceil().min(h as f32 - 1.0) as i32;
            min_y = min_y.min(gy0.max(0) as usize);
            let gs_256 = glow_strength * 256.0;
            for py in gy0..=gy1 {
                let ny = (py as f32 + 0.5 - cy) * inv_ry;
                let ny2 = ny * ny;
                if ny2 >= 1.0 {
                    continue;
                }
                let x_span = (1.0 - ny2).sqrt() * rx;
                let gx0 = (cx - x_span).floor().max(0.0) as i32;
                let gx1 = (cx + x_span).ceil().min(w as f32 - 1.0) as i32;
                for px in gx0..=gx1 {
                    let nx = (px as f32 + 0.5 - cx) * inv_rx;
                    let d2 = nx * nx + ny2;
                    if d2 < 1.0 {
                        let f = 1.0 - d2;
                        blend_premul_px_q8(buf, w, h, px, py, pal.accent, (f * f * gs_256) as u32);
                    }
                }
            }
        }

        let mask = oval_alpha_mask();
        let rgb_a = self.face_rgb(self.prev_face);
        let rgb_b = self.face_rgb(self.current_face);
        let mix_b = if self.prev_face == self.current_face {
            1.0
        } else {
            self.face_blend.clamp(0.0, 1.0)
        };
        let params = DeformParams {
            cx,
            cy,
            base_w,
            base_h,
            sx: zoom,
            sy: zoom,
            angle: (self.angle * 0.45).clamp(-0.28, 0.28),
            shear_x: self.shear_x * 0.35,
            persp_y: 0.0,
            bulge: 0.0,
            opacity: 0.94,
            tint: None,
            flip_x: self.edge_dir > 0.0,
            desaturate: if self.switch_cfg.pause_desaturate {
                self.idle_sadness * 0.55
            } else {
                0.0
            },
        };
        draw_sprite_deformed(buf, (w, h), SpriteSrc { mask, rgb_a, rgb_b, mix_b }, params, true);
        Some((min_y, h))
    }
}

#[inline(always)]
fn sample_bilinear_rgb_q8(rgb: &[u8], idx: [usize; 4], w: [u32; 4]) -> (u32, u32, u32) {
    let r00 = idx[0] * 3;
    let r10 = idx[1] * 3;
    let r01 = idx[2] * 3;
    let r11 = idx[3] * 3;
    let rr = (rgb[r00] as u32 * w[0]
        + rgb[r10] as u32 * w[1]
        + rgb[r01] as u32 * w[2]
        + rgb[r11] as u32 * w[3]
        + 128)
        >> 8;
    let rg = (rgb[r00 + 1] as u32 * w[0]
        + rgb[r10 + 1] as u32 * w[1]
        + rgb[r01 + 1] as u32 * w[2]
        + rgb[r11 + 1] as u32 * w[3]
        + 128)
        >> 8;
    let rb = (rgb[r00 + 2] as u32 * w[0]
        + rgb[r10 + 2] as u32 * w[1]
        + rgb[r01 + 2] as u32 * w[2]
        + rgb[r11 + 2] as u32 * w[3]
        + 128)
        >> 8;
    (rr, rg, rb)
}

struct SpriteSrc<'a> {
    mask: &'a [u8],
    rgb_a: &'a [u8],
    rgb_b: &'a [u8],
    mix_b: f32,
}

fn draw_sprite_deformed(
    buf: &mut [u32],
    dims: (usize, usize),
    src: SpriteSrc<'_>,
    p: DeformParams,
    premul: bool,
) {
    let (w, h) = dims;
    let SpriteSrc { mask, rgb_a, rgb_b, mix_b } = src;
    let dw = (p.base_w * p.sx).max(4.0);
    let dh = (p.base_h * p.sy).max(4.0);
    let hw = dw * 0.5;
    let hh = dh * 0.5;
    let (sin_a, cos_a) = p.angle.sin_cos();

    let eff_hw = hw * (1.0 + p.persp_y.abs() * 0.55) + hh * p.shear_x.abs();
    let eff_hh = hh * (1.0 + p.bulge.max(0.0) * 0.15);
    let ext_x = eff_hw * cos_a.abs() + eff_hh * sin_a.abs() + 2.0;
    let ext_y = eff_hw * sin_a.abs() + eff_hh * cos_a.abs() + 2.0;

    let x0 = (p.cx - ext_x).floor().max(0.0) as i32;
    let x1 = (p.cx + ext_x).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (p.cy - ext_y).floor().max(0.0) as i32;
    let y1 = (p.cy + ext_y).ceil().min(h as f32 - 1.0) as i32;
    if x0 > x1 || y0 > y1 {
        return;
    }

    let inv_hw = 1.0 / hw;
    let inv_hh = 1.0 / hh;
    let half_sw = (JOKER_W - 1) as f32 * 0.5;
    let half_sh = (JOKER_H - 1) as f32 * 0.5;
    let max_u = (JOKER_W - 1) as f32;
    let max_v = (JOKER_H - 1) as f32;
    let crossfade = mix_b > 0.01 && mix_b < 0.99;
    let mix_b_q8 = (mix_b.clamp(0.0, 1.0) * 256.0) as u32;
    let mix_a_q8 = 256 - mix_b_q8;
    let use_a_only = mix_b <= 0.01;
    let do_desat = p.desaturate > 0.01;
    let desat_q8 = (p.desaturate.clamp(0.0, 1.0) * 256.0) as u32;
    let inv_desat_q8 = 256 - desat_q8;
    let op_q8 = (p.opacity.clamp(0.0, 1.0) * 256.0) as u32;
    let is_affine = p.persp_y.abs() < 1e-4 && p.bulge <= 0.005;

    let mut shade_uv = |px: i32, py: i32, u: f32, v: f32| {
        if u < 0.0 || v < 0.0 || u >= max_u || v >= max_v {
            return;
        }
        let iu0 = u as usize;
        let iv0 = v as usize;
        let row0 = iv0 * JOKER_W;
        let row1 = row0 + JOKER_W;
        let i00 = row0 + iu0;
        let i10 = i00 + 1;
        let i01 = row1 + iu0;
        let i11 = i01 + 1;

        let m00 = mask[i00] as u32;
        let m10 = mask[i10] as u32;
        let m01 = mask[i01] as u32;
        let m11 = mask[i11] as u32;
        if (m00 | m10 | m01 | m11) == 0 {
            return;
        }

        let fu = ((u - iu0 as f32) * 16.0) as u32;
        let fv = ((v - iv0 as f32) * 16.0) as u32;
        let ifu = 16 - fu;
        let ifv = 16 - fv;
        let w00 = ifu * ifv;
        let w10 = fu * ifv;
        let w01 = ifu * fv;
        let w11 = fu * fv;

        let m_q8 = (m00 * w00 + m10 * w10 + m01 * w01 + m11 * w11) >> 8;
        if m_q8 <= 2 {
            return;
        }

        let idx = [i00, i10, i01, i11];
        let weights = [w00, w10, w01, w11];
        let (mut rr, mut rg, mut rb) = if crossfade {
            let ca = sample_bilinear_rgb_q8(rgb_a, idx, weights);
            let cb = sample_bilinear_rgb_q8(rgb_b, idx, weights);
            (
                (ca.0 * mix_a_q8 + cb.0 * mix_b_q8) >> 8,
                (ca.1 * mix_a_q8 + cb.1 * mix_b_q8) >> 8,
                (ca.2 * mix_a_q8 + cb.2 * mix_b_q8) >> 8,
            )
        } else if use_a_only {
            sample_bilinear_rgb_q8(rgb_a, idx, weights)
        } else {
            sample_bilinear_rgb_q8(rgb_b, idx, weights)
        };

        if do_desat {
            let luma = (77 * rr + 150 * rg + 29 * rb) >> 8;
            rr = (rr * inv_desat_q8 + ((luma * 236) >> 8) * desat_q8) >> 8;
            rg = (rg * inv_desat_q8 + ((luma * 241) >> 8) * desat_q8) >> 8;
            rb = (rb * inv_desat_q8 + ((luma * 261) >> 8) * desat_q8) >> 8;
        }
        let raw = (rr.min(255) as u8, rg.min(255) as u8, rb.min(255) as u8);
        let col = match p.tint {
            Some((tc, amount)) => lerp_rgb(raw, tc, amount),
            None => raw,
        };
        let a_q8 = ((m_q8 * op_q8) >> 8).min(256);
        if premul {
            blend_premul_px_q8(buf, w, h, px, py, col, a_q8);
        } else {
            blend_px_q8(buf, w, h, px, py, col, a_q8);
        }
    };

    if is_affine {
        // Fast incremental affine loop (used 100% of the time on EdgeAura & calm Card/Island)
        let flip_sign = if p.flip_x { -1.0 } else { 1.0 };
        let du_dx = flip_sign * (cos_a * inv_hw + p.shear_x * sin_a * inv_hh) * half_sw;
        let dv_dx = -sin_a * inv_hh * half_sh;
        let dx0 = x0 as f32 + 0.5 - p.cx;
        for py in y0..=y1 {
            let dy = py as f32 + 0.5 - p.cy;
            let lx0 = dx0 * cos_a + dy * sin_a;
            let ly0 = -dx0 * sin_a + dy * cos_a;
            let ny0 = ly0 * inv_hh;
            let ux0 = lx0 * inv_hw - p.shear_x * ny0;
            let mut u = (flip_sign * ux0 + 1.0) * half_sw;
            let mut v = (ny0 + 1.0) * half_sh;
            for px in x0..=x1 {
                shade_uv(px, py, u, v);
                u += du_dx;
                v += dv_dx;
            }
        }
        return;
    }

    let has_persp = p.persp_y.abs() >= 1e-4;
    let has_bulge = p.bulge > 0.005;
    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - p.cy;
        let dy_sin = dy * sin_a;
        let dy_cos = dy * cos_a;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - p.cx;
            let lx = dx * cos_a + dy_sin;
            let ly = -dx * sin_a + dy_cos;

            let ny = ly * inv_hh;
            if ny.abs() > 1.25 {
                continue;
            }
            let nx = lx * inv_hw;
            let nx_p = if has_persp {
                nx / (1.0 - p.persp_y * ny).clamp(0.68, 1.45)
            } else {
                nx
            };
            let nx_s = nx_p - p.shear_x * ny;

            let (ux, vy) = if has_bulge {
                let r2 = nx_s * nx_s + ny * ny;
                if r2 < 1.0 {
                    let warp = 1.0 - p.bulge * 0.42 * (1.0 - r2);
                    (nx_s * warp, ny * warp)
                } else {
                    (nx_s, ny)
                }
            } else {
                (nx_s, ny)
            };

            let u_norm = if p.flip_x { -ux } else { ux };
            let u = (u_norm + 1.0) * half_sw;
            let v = (vy + 1.0) * half_sh;
            shade_uv(px, py, u, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{CustomColors, PaletteKind};

    #[test]
    fn joker_assets_all_match_dimensions() {
        let expected = JOKER_W * JOKER_H * 3;
        assert_eq!(JOKER_MAIN_RGB.len(), expected);
        assert_eq!(JOKER_IDLE_RGB.len(), expected);
        assert_eq!(JOKER_BUILDUP_RGB.len(), expected);
        assert_eq!(JOKER_PREDROP_RGB.len(), expected);
        assert_eq!(JOKER_DROP_RGB.len(), expected);
        assert_eq!(oval_alpha_mask().len(), JOKER_W * JOKER_H);
    }

    #[test]
    fn joker_moods_buildup_anticipation_and_drop_eruption() {
        let mut calm_j = JokerState::new();
        let calm = MusicTelemetry {
            mood: MusicMood::Calm,
            music_confidence: 0.72,
            energy: 0.12,
            bpm: 90.0,
            ..Default::default()
        };
        for _ in 0..120 {
            calm_j.update(0.03, &calm, true);
            assert!((0.0..=1.0).contains(&calm_j.x));
            assert!((0.0..=1.0).contains(&calm_j.y));
        }
        assert!(calm_j.speed_smooth < 0.20);

        let mut drop_j = JokerState::new();
        let buildup = MusicTelemetry {
            mood: MusicMood::Buildup,
            music_confidence: 0.75,
            buildup_charge: 0.85,
            pre_drop_armed: true,
            energy: 0.40,
            bpm: 132.0,
            ..Default::default()
        };
        for _ in 0..30 {
            drop_j.update(0.025, &buildup, true);
        }
        assert!(drop_j.pre_drop_coil > 0.7);
        assert!(drop_j.persp_y < -0.10, "expected buildup tilt-back, got {}", drop_j.persp_y);
        let coil_speed = drop_j.speed_smooth;
        assert!(coil_speed < 0.12, "expected coiled slow speed, got {coil_speed}");

        let erupt = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.92,
            drop_intensity: 0.98,
            drop_erupted: true,
            energy: 0.92,
            bpm: 145.0,
            sub_sustain: 0.85,
            kick_hit: true,
            kick_strength: 1.0,
            is_downbeat: true,
            ..Default::default()
        };
        drop_j.update(0.016, &erupt, true);
        let sustain = MusicTelemetry {
            drop_erupted: false,
            kick_hit: false,
            is_downbeat: false,
            ..erupt
        };
        for _ in 0..18 {
            drop_j.update(0.025, &sustain, true);
        }
        assert!(drop_j.drop_level > 0.80);
        assert!(drop_j.speed_smooth > 1.7);
        assert!(drop_j.speed_smooth > coil_speed * 8.0);
        assert!(drop_j.bulge > 0.20, "expected 808 fisheye bulge, got {}", drop_j.bulge);
        assert!(drop_j.shake_x.abs() > 0.0 || drop_j.shake_y.abs() > 0.0);
    }

    #[test]
    fn joker_micro_note_snare_and_drop_pattern_switching() {
        let mut j = JokerState::new();
        let note_up = MusicTelemetry {
            mood: MusicMood::Groove,
            music_confidence: 0.80,
            energy: 0.55,
            melody_pitch: 0.82,
            melody_note_onset: 0.9,
            melody_delta: 0.6,
            chord_change: 0.7,
            brightness: 0.75,
            ..Default::default()
        };
        j.update(0.02, &note_up, true);
        assert!(j.micro_vy < -40.0, "expected upward hop velocity, got {}", j.micro_vy);
        assert!(j.aura_hue_phase > 0.1);

        let snare = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.90,
            drop_intensity: 0.90,
            energy: 0.80,
            snare_hit: true,
            snare_strength: 0.95,
            hihat_hit: true,
            hihat_roll: 0.8,
            crash_hit: true,
            ..Default::default()
        };
        j.update(0.02, &snare, true);
        assert!(j.snare_pop > 0.7);
        assert!(j.crash_flash > 0.8);
        assert!(j.shear_vel.abs() > 1.0, "expected CatJAM snare counter-shear");

        let first_pattern = j.pattern;
        let sustain = MusicTelemetry {
            snare_hit: false,
            hihat_hit: false,
            crash_hit: false,
            ..snare
        };
        for _ in 0..170 {
            j.update(0.025, &sustain, true);
            assert!((0.0..=1.0).contains(&j.x));
            assert!((0.0..=1.0).contains(&j.y));
        }
        let phrase = MusicTelemetry {
            phrase_change: true,
            beat_tick: true,
            kick_hit: true,
            kick_strength: 0.9,
            ..sustain
        };
        j.update(0.025, &phrase, true);
        assert_ne!(j.pattern, first_pattern, "expected phrase change to toggle drop pattern");

        for _ in 0..60 {
            j.update(0.025, &sustain, true);
            assert!((0.0..=1.0).contains(&j.x));
            assert!((0.0..=1.0).contains(&j.y));
        }
    }

    #[test]
    fn joker_switches_faces_with_idle_buildup_drop_and_cooldown() {
        let mut j = JokerState::new();
        assert_eq!(j.current_face(), JokerFace::Idle);

        // Music resumes -> Main face
        let groove = MusicTelemetry {
            mood: MusicMood::Groove,
            music_confidence: 0.80,
            energy: 0.50,
            ..Default::default()
        };
        j.update(0.03, &groove, true);
        assert_eq!(j.current_face(), JokerFace::Main);

        // Wait past cooldown, then confirm Buildup
        for _ in 0..60 {
            j.update(0.03, &groove, true);
        }
        let buildup = MusicTelemetry {
            mood: MusicMood::Buildup,
            music_confidence: 0.78,
            buildup_charge: 0.72,
            energy: 0.45,
            ..Default::default()
        };
        for _ in 0..20 {
            j.update(0.03, &buildup, true);
        }
        assert_eq!(j.current_face(), JokerFace::Buildup);

        // Drop erupts -> instant switch to Drop face
        let drop = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.95,
            drop_intensity: 0.92,
            drop_erupted: true,
            energy: 0.90,
            ..Default::default()
        };
        j.update(0.02, &drop, true);
        assert_eq!(j.current_face(), JokerFace::Drop);

        // Brief calm dip must NOT immediately flicker back due to min_hold + cooldown
        j.update(0.05, &groove, true);
        assert_eq!(j.current_face(), JokerFace::Drop);

        // Sustained silence / speech -> switches back to Idle after idle_enter_sec
        let speech = MusicTelemetry {
            mood: MusicMood::Calm,
            music_confidence: 0.12,
            energy: 0.08,
            ..Default::default()
        };
        for _ in 0..55 {
            j.update(0.03, &speech, true);
        }
        assert_eq!(j.current_face(), JokerFace::Idle);
    }

    #[test]
    fn joker_single_pass_crossfade_draws_cleanly_normal_and_mini() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let mut j = JokerState::new();
        j.prev_face = JokerFace::Main;
        j.current_face = JokerFace::Drop;
        j.drop_level = 0.90;
        j.speed_smooth = 1.65;
        j.persp_y = 0.32;
        j.shear_x = -0.28;
        j.bulge = 0.55;
        j.flip_x = true;

        for mix in [0.0f32, 0.5, 1.0] {
            j.face_blend = mix;
            for (w, h) in [(660usize, 250usize), (340usize, 116usize)] {
                let mut buf = vec![0xFF0B_0E16u32; w * h];
                let orig = buf.clone();
                j.draw(&mut buf, w, h, 1.0, pal);
                assert_ne!(buf, orig);
            }
        }
    }

    #[test]
    fn joker_predrop_face_and_cam_zoom_on_eruption() {
        let mut j = JokerState::new();
        let predrop = MusicTelemetry {
            mood: MusicMood::Buildup,
            music_confidence: 0.80,
            buildup_charge: 0.78,
            pre_drop_armed: true,
            energy: 0.35,
            ..Default::default()
        };
        j.update(0.03, &predrop, true);
        assert_eq!(j.current_face(), JokerFace::PreDrop);

        let erupt = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.95,
            drop_intensity: 0.96,
            drop_erupted: true,
            energy: 0.92,
            sub_sustain: 0.85,
            kick_hit: true,
            kick_strength: 1.0,
            is_downbeat: true,
            ..Default::default()
        };
        j.update(0.02, &erupt, true);
        assert_eq!(j.current_face(), JokerFace::Drop);
        let sustain = MusicTelemetry {
            drop_erupted: false,
            kick_hit: false,
            ..erupt
        };
        let mut max_zoom = j.cam_zoom;
        for _ in 0..8 {
            j.update(0.02, &sustain, true);
            max_zoom = max_zoom.max(j.cam_zoom);
        }
        assert!(max_zoom > 0.35, "expected drop cam_zoom > 0.35, got {max_zoom}");
    }

    #[test]
    fn joker_dramatic_pause_sinks_desaturates_and_wakes_up() {
        let mut j = JokerState::new();
        let drop = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.92,
            drop_intensity: 0.90,
            drop_erupted: true,
            energy: 0.88,
            ..Default::default()
        };
        j.update(0.02, &drop, true);
        j.y = 0.28;

        let paused = MusicTelemetry {
            mood: MusicMood::Calm,
            is_silent: true,
            music_confidence: 0.0,
            energy: 0.0,
            ..Default::default()
        };
        for _ in 0..60 {
            j.update(0.03, &paused, false);
        }
        assert_eq!(j.current_face(), JokerFace::Idle);
        assert!(j.idle_sadness > 0.65, "expected idle_sadness > 0.65, got {}", j.idle_sadness);
        assert!(j.y > 0.68, "expected sad pause sink y > 0.68, got {}", j.y);

        let resume = MusicTelemetry {
            mood: MusicMood::Groove,
            music_confidence: 0.85,
            energy: 0.60,
            ..Default::default()
        };
        j.update(0.02, &resume, true);
        assert!(j.idle_sadness < 0.05, "expected wake-up reset, got {}", j.idle_sadness);
        assert_eq!(j.current_face(), JokerFace::Main);
    }

    #[test]
    fn joker_custom_pack_reloads_drop_override_only() {
        let dir = env::temp_dir().join(format!("pulsescope_joker_pack_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut img = image::RgbImage::new(30, 30);
        for px in img.pixels_mut() {
            *px = image::Rgb([12, 240, 180]);
        }
        img.save(dir.join("drop.png")).unwrap();

        let mut j = JokerState::new();
        let count = j.reload_custom_pack_from(&dir);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(count, 1);
        assert_ne!(j.face_rgb(JokerFace::Drop), JokerFace::Drop.builtin_rgb());
        assert_eq!(j.face_rgb(JokerFace::Idle), JokerFace::Idle.builtin_rgb());
    }

    #[test]
    fn grab_shake_fling_bonk_and_collision() {
        let mut j = JokerState::new();
        let (cx, cy, r) = j.screen_center_radius(660, 250, 1.0);
        assert!(j.hit_test(cx, cy, 660, 250, 1.0));
        assert!(!j.hit_test(cx + r * 2.5, cy, 660, 250, 1.0));

        // Quick click BONK
        let prev_flip = j.flip_x;
        j.begin_grab(cx, cy, 660, 250, 1.0);
        assert!(j.is_grabbed());
        j.end_grab(660, 250, 1.0);
        assert!(!j.is_grabbed());
        assert_eq!(j.flip_x, !prev_flip);
        assert!(j.spin_boost.abs() > 1.0);

        // Drag & fast fling
        let start_x = j.x;
        j.begin_grab(cx, cy, 660, 250, 1.0);
        j.drag_to(cx + 80.0, cy - 10.0, 0.02, 660, 250, 1.0);
        j.drag_to(cx + 160.0, cy - 20.0, 0.02, 660, 250, 1.0);
        j.end_grab(660, 250, 1.0);
        assert!(j.fling_timer > 0.5);
        assert!(j.x > start_x);

        let tel = MusicTelemetry {
            music_confidence: 0.8,
            ..Default::default()
        };
        let after_drag_x = j.x;
        j.update(0.03, &tel, true);
        assert!(j.x != after_drag_x);

        // Character collision pushes Joker away along normal
        j.fling_vx = -2.0;
        j.on_character_collision(1.0, 0.0, 1.0);
        assert!(j.vx > 0.0);
        assert!(j.fling_vx > 0.0);
        assert_eq!(j.wall_bonk, 1.0);
    }

    #[test]
    fn joker_edge_patrol_avoids_controls_without_teleport() {
        let mut j = JokerState::new();
        let tel = MusicTelemetry {
            mood: MusicMood::Groove,
            music_confidence: 0.9,
            energy: 0.7,
            ..Default::default()
        };
        j.edge_x = 0.64;
        j.edge_dir = -1.0;
        let avoid = Some((0.40, 0.60));
        let mut prev_x = j.edge_x;
        let mut bounced = false;
        for _ in 0..160 {
            j.update(0.016, &tel, true);
            j.step_edge_patrol(0.016, true, avoid);
            assert!((j.edge_x - prev_x).abs() < 0.02);
            if j.edge_dir > 0.0 {
                bounced = true;
            }
            prev_x = j.edge_x;
        }
        assert!(bounced, "expected Joker to bounce cleanly off right side of controls");
        assert!(j.edge_x >= 0.599);
    }
}
