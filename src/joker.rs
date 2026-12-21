use crate::music_ai::{MusicMood, MusicTelemetry};
use crate::render::{add_px, blend_px};
use crate::theme::{lerp_rgb, Palette};
use std::f32::consts::TAU;
use std::sync::OnceLock;

const JOKER_W: usize = 120;
const JOKER_H: usize = 156;
static JOKER_RGB: &[u8] = include_bytes!("../assets/joker.rgb");

const JOKER_GREEN: (u8, u8, u8) = (68, 255, 118);
const JOKER_PURPLE: (u8, u8, u8) = (176, 82, 255);
const JOKER_MAGENTA: (u8, u8, u8) = (255, 64, 180);
const JOKER_CYAN: (u8, u8, u8) = (72, 232, 255);

const MAX_RINGS: usize = 4;
const MAX_SPARKS: usize = 28;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JokerStyle {
    DvdBounce,
    HeadbangCenter,
    OrbitChaos,
    BeatTeleport,
    PendulumSwing,
    PinballFrenzy,
}

#[derive(Clone, Copy)]
struct JokerRing {
    x: f32,
    y: f32,
    radius: f32,
    max_radius: f32,
    alpha: f32,
    color: (u8, u8, u8),
}

impl JokerRing {
    const fn empty() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            radius: 0.0,
            max_radius: 0.3,
            alpha: 0.0,
            color: JOKER_GREEN,
        }
    }
}

#[derive(Clone, Copy)]
struct JokerSpark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    max_life: f32,
    color: (u8, u8, u8),
}

impl JokerSpark {
    const fn empty() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            vx: 0.0,
            vy: 0.0,
            life: 0.0,
            max_life: 0.35,
            color: JOKER_GREEN,
        }
    }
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

fn style_pool(mood: MusicMood) -> &'static [JokerStyle] {
    match mood {
        MusicMood::Calm | MusicMood::Buildup => {
            &[JokerStyle::DvdBounce, JokerStyle::PendulumSwing]
        }
        MusicMood::Groove => &[
            JokerStyle::HeadbangCenter,
            JokerStyle::OrbitChaos,
            JokerStyle::PendulumSwing,
            JokerStyle::DvdBounce,
        ],
        MusicMood::Drop => &[
            JokerStyle::PinballFrenzy,
            JokerStyle::BeatTeleport,
            JokerStyle::OrbitChaos,
            JokerStyle::HeadbangCenter,
            JokerStyle::DvdBounce,
        ],
    }
}

#[derive(Clone, Copy)]
pub struct JokerState {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    speed_smooth: f32,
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
    headbang_nod: f32,
    glitch_amount: f32,
    flip_x: bool,
    mood: MusicMood,
    style: JokerStyle,
    style_timer: f32,
    style_seq: u32,
    teleport_cd: f32,
    orbit_phase: f32,
    pendulum_phase: f32,
    teleport_tx: f32,
    teleport_ty: f32,
    pinball_vy: f32,
    bob_dir: f32,
    angle: f32,
    ang_vel: f32,
    spin_boost: f32,
    squash: f32,
    squash_vel: f32,
    micro_x: f32,
    micro_y: f32,
    micro_vx: f32,
    micro_vy: f32,
    wall_bonk: f32,
    last_x_bounce: f32,
    last_y_bounce: f32,
    time: f32,
    shake_x: f32,
    shake_y: f32,
    trail: [(f32, f32, f32); 3],
    rings: [JokerRing; MAX_RINGS],
    sparks: [JokerSpark; MAX_SPARKS],
    spark_head: usize,
    ring_head: usize,
}

impl JokerState {
    pub fn new() -> Self {
        Self {
            x: 0.5,
            y: 0.54,
            vx: 0.78,
            vy: 0.62,
            speed_smooth: 0.18,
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
            headbang_nod: 0.0,
            glitch_amount: 0.0,
            flip_x: false,
            mood: MusicMood::Calm,
            style: JokerStyle::DvdBounce,
            style_timer: 0.0,
            style_seq: 0,
            teleport_cd: 0.0,
            orbit_phase: 0.0,
            pendulum_phase: 0.0,
            teleport_tx: 0.5,
            teleport_ty: 0.54,
            pinball_vy: 0.0,
            bob_dir: 1.0,
            angle: 0.0,
            ang_vel: 0.0,
            spin_boost: 0.0,
            squash: 0.0,
            squash_vel: 0.0,
            micro_x: 0.0,
            micro_y: 0.0,
            micro_vx: 0.0,
            micro_vy: 0.0,
            wall_bonk: 0.0,
            last_x_bounce: 10.0,
            last_y_bounce: 10.0,
            time: 0.0,
            shake_x: 0.0,
            shake_y: 0.0,
            trail: [(0.5, 0.54, 0.0); 3],
            rings: [JokerRing::empty(); MAX_RINGS],
            sparks: [JokerSpark::empty(); MAX_SPARKS],
            spark_head: 0,
            ring_head: 0,
        }
    }

    fn next_rand(&mut self) -> f32 {
        self.style_seq = self
            .style_seq
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        ((self.style_seq >> 8) as f32) / 16_777_215.0
    }

    fn accent_color(&self, seed: f32) -> (u8, u8, u8) {
        let pick = (self.aura_hue_phase * 0.4 + seed + self.brightness_smooth * 0.8).rem_euclid(4.0);
        if pick < 1.0 {
            JOKER_GREEN
        } else if pick < 2.0 {
            JOKER_PURPLE
        } else if pick < 3.0 {
            JOKER_MAGENTA
        } else {
            JOKER_CYAN
        }
    }

    fn spawn_ring(&mut self, x: f32, y: f32, max_radius: f32, alpha: f32, color: (u8, u8, u8)) {
        let idx = self.ring_head;
        self.ring_head = (self.ring_head + 1) % MAX_RINGS;
        self.rings[idx] = JokerRing {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
            radius: 0.02,
            max_radius: max_radius.max(0.12),
            alpha: alpha.clamp(0.0, 1.0),
            color,
        };
    }

    fn spawn_sparks(&mut self, x: f32, y: f32, count: usize, speed: f32) {
        for i in 0..count {
            let ang = self.next_rand() * TAU;
            let spd = speed * (0.45 + self.next_rand() * 0.90);
            let max_life = 0.22 + self.next_rand() * 0.28;
            let color = self.accent_color(i as f32 * 0.73);
            let idx = self.spark_head;
            self.spark_head = (self.spark_head + 1) % MAX_SPARKS;
            self.sparks[idx] = JokerSpark {
                x: x.clamp(0.0, 1.0),
                y: y.clamp(0.0, 1.0),
                vx: ang.cos() * spd,
                vy: ang.sin() * spd,
                life: max_life,
                max_life,
                color,
            };
        }
    }

    fn pick_next_style(&mut self, mood: MusicMood) {
        let pool = style_pool(mood);
        if pool.is_empty() {
            return;
        }
        let start = (self.style_seq as usize).wrapping_add(1);
        let mut chosen = pool[start % pool.len()];
        if pool.len() > 1 && chosen == self.style {
            chosen = pool[(start + 1) % pool.len()];
        }
        self.style_seq = self.style_seq.wrapping_add(1);
        self.enter_style(chosen);
    }

    fn enter_style(&mut self, next: JokerStyle) {
        self.style = next;
        self.style_timer = 0.0;
        match next {
            JokerStyle::OrbitChaos => {
                let s = ((self.x - 0.5) / 0.42).clamp(-1.0, 1.0);
                self.orbit_phase = s.asin();
            }
            JokerStyle::PinballFrenzy => {
                self.pinball_vy = -1.6;
                if self.vx.abs() < 0.35 {
                    self.vx = if self.bob_dir >= 0.0 { 0.85 } else { -0.85 };
                }
            }
            JokerStyle::BeatTeleport => {
                self.teleport_tx = self.x;
                self.teleport_ty = self.y;
                self.teleport_cd = 0.0;
            }
            JokerStyle::PendulumSwing => {
                let s = ((self.x - 0.5) / 0.36).clamp(-1.0, 1.0);
                self.pendulum_phase = s.asin();
            }
            JokerStyle::DvdBounce | JokerStyle::HeadbangCenter => {}
        }
    }

    fn pick_teleport_target(&mut self) {
        let cur_x = self.x;
        let cur_y = self.y;
        let mut tx = cur_x;
        let mut ty = cur_y;
        for _ in 0..5 {
            let cx = 0.08 + self.next_rand() * 0.84;
            let cy = 0.12 + self.next_rand() * 0.78;
            let dx = cx - cur_x;
            let dy = cy - cur_y;
            tx = cx;
            ty = cy;
            if (dx * dx + dy * dy).sqrt() >= 0.28 {
                break;
            }
        }
        self.teleport_tx = tx;
        self.teleport_ty = ty;
    }

    pub fn update(&mut self, dt: f32, t: &MusicTelemetry, active_audio: bool) {
        let dt = dt.clamp(0.001, 0.08);
        self.time += dt;
        self.style_timer += dt;
        self.teleport_cd = (self.teleport_cd - dt).max(0.0);
        self.last_x_bounce += dt;
        self.last_y_bounce += dt;

        self.beat_pulse *= (-8.5 * dt).exp();
        self.snare_pop *= (-11.5 * dt).exp();
        self.kick_surge *= (-5.8 * dt).exp();
        self.drop_flash *= (-3.4 * dt).exp();
        self.crash_flash *= (-4.8 * dt).exp();
        self.chord_glow *= (-4.2 * dt).exp();
        self.wall_bonk *= (-6.5 * dt).exp();
        self.glitch_amount *= (-6.2 * dt).exp();
        self.headbang_nod *= (-7.8 * dt).exp();

        let (mood, drop_target, buildup_target, energy, bpm, clarity, sub_target, roll_target, bright) =
            if active_audio {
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

        let drop_k = if drop_target > self.drop_level {
            1.0 - (-10.5 * dt).exp()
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

        // Instant explosive launch + VFX + new drop choreography on fresh drop eruption.
        let fresh_drop =
            active_audio && (t.drop_erupted || (mood == MusicMood::Drop && prev_mood != MusicMood::Drop));
        if fresh_drop {
            let hype = 1.25 + self.buildup_level * 0.85;
            self.spin_boost += self.bob_dir * TAU * hype;
            self.squash_vel += 10.0;
            self.drop_flash = 1.0;
            self.glitch_amount = 1.0;
            self.kick_surge = 1.0;
            self.headbang_nod = 1.0;
            self.speed_smooth = self
                .speed_smooth
                .max((1.45 + drop_target * 0.75) * tempo.max(0.95));

            let whip = 0.65 + (self.time * 13.7).sin() * 0.35;
            let cw = whip.cos();
            let sw = whip.sin();
            let nvx = self.vx * cw - self.vy * sw;
            let nvy = self.vx * sw + self.vy * cw;
            self.vx = nvx;
            self.vy = nvy;

            let c1 = self.accent_color(0.2);
            let c2 = self.accent_color(2.1);
            self.spawn_ring(self.x, self.y, 0.56, 0.95, c1);
            self.spawn_ring(self.x, self.y, 0.36, 0.78, c2);
            self.spawn_sparks(self.x, self.y, 14, 1.85);
            self.pick_next_style(MusicMood::Drop);
        } else if active_audio {
            let mood_changed = mood != prev_mood;
            let pool = style_pool(mood);
            let in_pool = pool.contains(&self.style);
            if (mood_changed && (!in_pool || self.style_timer >= 4.0))
                || (t.phrase_change && self.style_timer >= 3.5)
                || self.style_timer >= 9.5
            {
                self.pick_next_style(mood);
            }
        }

        // Kick drum: beat-locked punch, forward surge, downbeat ring, pinball/headbang impulse.
        if active_audio && t.kick_hit {
            let db_mult = if t.is_downbeat { 1.25 } else { 1.0 };
            let k = t.kick_strength.clamp(0.30, 1.0) * db_mult;
            self.beat_pulse = (0.72 * k + 0.32 * self.drop_level).min(1.0);
            self.bob_dir = -self.bob_dir;
            let rock = if in_drop {
                16.0 * k
            } else {
                (7.0 + energy * 4.8) * k
            };
            self.ang_vel += self.bob_dir * rock;
            self.squash_vel += if in_drop { 9.2 * k } else { 4.8 * k };
            self.micro_vy += 120.0 * k;
            self.kick_surge = (self.kick_surge + 0.55 * k).min(1.0);
            self.headbang_nod = (self.headbang_nod + 0.85 * k).min(1.25);

            if t.is_downbeat || in_drop {
                let col = self.accent_color(if t.is_downbeat { 0.8 } else { 0.0 });
                self.spawn_ring(
                    self.x,
                    self.y,
                    0.30 + self.drop_level * 0.16,
                    0.50 + 0.28 * self.drop_level,
                    col,
                );
            }
            if self.style == JokerStyle::PinballFrenzy {
                self.pinball_vy = -(1.75 + 0.70 * self.drop_level) * k.min(1.15);
                self.spawn_sparks(self.x, (self.y + 0.12).min(1.0), 5, 1.15);
            }
            if self.style == JokerStyle::OrbitChaos {
                self.orbit_phase += 0.35 * k;
            }
            if self.style == JokerStyle::BeatTeleport && self.teleport_cd <= 0.0 {
                self.spawn_sparks(self.x, self.y, 6, 1.3);
                self.pick_teleport_target();
                self.glitch_amount = self.glitch_amount.max(0.85);
                self.flip_x = !self.flip_x;
                self.teleport_cd = if in_drop { 0.16 } else { 0.28 };
            }
        }

        // Beat grid tick keeps HeadbangCenter, PinballFrenzy, and BeatTeleport locked to the pulse.
        if active_audio && t.beat_tick {
            if self.style == JokerStyle::HeadbangCenter {
                self.headbang_nod = self.headbang_nod.max(0.65);
            }
            if self.style == JokerStyle::PinballFrenzy && self.pinball_vy > -0.35 {
                self.pinball_vy = -(1.45 + 0.55 * self.drop_level);
            }
            if self.style == JokerStyle::BeatTeleport
                && (in_drop || in_groove)
                && self.teleport_cd <= 0.0
            {
                self.spawn_sparks(self.x, self.y, 6, 1.15);
                self.pick_teleport_target();
                self.glitch_amount = self.glitch_amount.max(0.72);
                self.flip_x = !self.flip_x;
                self.teleport_cd = if in_drop { 0.20 } else { 0.36 };
            }
        }

        // Snare / clap: opposite-direction head whip, horizontal snap, expressive flip.
        if active_audio && t.snare_hit {
            let s = t.snare_strength.clamp(0.30, 1.0);
            self.snare_pop = s;
            self.ang_vel += -self.bob_dir * (5.2 + self.drop_level * 6.0) * s;
            self.micro_vx += -self.bob_dir * 135.0 * s;
            self.squash_vel += 3.2 * s;
            if matches!(
                self.style,
                JokerStyle::HeadbangCenter | JokerStyle::OrbitChaos
            ) {
                self.flip_x = !self.flip_x;
            }
            if in_drop && self.style == JokerStyle::BeatTeleport && self.teleport_cd <= 0.0 {
                self.spawn_sparks(self.x, self.y, 6, 1.35);
                self.pick_teleport_target();
                self.glitch_amount = self.glitch_amount.max(0.85);
                self.flip_x = !self.flip_x;
                self.teleport_cd = 0.16;
            }
        }

        // Hi-hats & crash cymbal micro-reactions.
        if active_audio && t.hihat_hit {
            self.hihat_shiver = (self.hihat_shiver + 0.24).min(1.0);
            self.micro_x += (self.time * 91.0).sin() * 1.4;
        }
        if active_audio && t.crash_hit {
            self.crash_flash = 1.0;
            self.spin_boost += -self.bob_dir * TAU * 0.45;
            self.micro_vy -= 85.0;
            self.squash_vel += 4.5;
            self.glitch_amount = self.glitch_amount.max(0.55);
            let col = self.accent_color(3.1);
            self.spawn_ring(self.x, self.y, 0.46, 0.72, col);
            self.spawn_sparks(self.x, self.y, 10, 1.5);
        }

        // Melodic notes & 12-bin Chroma chord shifts.
        if active_audio {
            if t.melody_note_onset > 0.15 {
                let onset = t.melody_note_onset.clamp(0.0, 1.0);
                let dir = if t.melody_delta.abs() < 0.05 {
                    0.32
                } else {
                    t.melody_delta
                };
                self.micro_vy -= dir * 115.0 * onset;
                self.ang_vel += dir * 5.2 * onset;
                self.vy -= dir * 0.12 * onset;
            }
            let pitch_centered = t.melody_pitch.clamp(0.0, 1.0) - 0.5;
            let target_lean = pitch_centered * (0.20 + 0.14 * energy);
            self.note_lean += (target_lean - self.note_lean) * (1.0 - (-7.5 * dt).exp());
            let target_drift = -pitch_centered * 9.0;
            self.melody_drift += (target_drift - self.melody_drift) * (1.0 - (-5.0 * dt).exp());

            if t.chord_change > 0.15 {
                self.aura_hue_phase += t.chord_change * 2.4 * dt + t.chord_change * 0.18;
                self.chord_glow = self.chord_glow.max(t.chord_change * 0.55);
            }
        } else {
            self.note_lean *= (-5.0 * dt).exp();
            self.melody_drift *= (-5.0 * dt).exp();
        }

        // Target speed for DVD/horizontal travel.
        let target_speed = if in_drop {
            (1.25 + self.drop_level * 1.15) * tempo.max(0.92) + self.kick_surge * 0.65
        } else if in_buildup {
            if active_audio && t.pre_drop_armed {
                0.05
            } else {
                (0.14 + energy * 0.16) * (1.0 - self.buildup_level * 0.65)
            }
        } else if in_groove {
            (0.34 + energy * 0.42 + clarity * 0.14) * tempo + self.kick_surge * 0.25
        } else {
            0.14 + energy * 0.16
        };
        let speed_k = if target_speed > self.speed_smooth {
            1.0 - (-12.0 * dt).exp()
        } else {
            1.0 - (-5.5 * dt).exp()
        };
        self.speed_smooth += (target_speed - self.speed_smooth) * speed_k;

        // Normalize direction vector after melodic nudge.
        let mag = (self.vx * self.vx + self.vy * self.vy).sqrt().max(0.01);
        self.vx /= mag;
        self.vy /= mag;

        let mut hit_x = false;
        let mut hit_y = false;
        let mut style_angle_bias = 0.0f32;

        if in_buildup {
            // Pull gently toward center and coil tightly before the drop explodes.
            let pull = if active_audio && t.pre_drop_armed {
                1.0 - (-2.5 * dt).exp()
            } else {
                1.0 - (-3.8 * dt).exp()
            };
            self.x += (0.5 - self.x) * pull;
            self.y += (0.52 - self.y) * pull;
        } else {
            match self.style {
                JokerStyle::DvdBounce => {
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
                JokerStyle::HeadbangCenter => {
                    let tx = (0.5 + 0.14 * (self.time * 1.4).sin()).clamp(0.0, 1.0);
                    let ty = (0.56 + self.headbang_nod * 0.12).clamp(0.0, 1.0);
                    let k = 1.0 - (-7.5 * dt).exp();
                    self.x += (tx - self.x) * k;
                    self.y += (ty - self.y) * k;
                    style_angle_bias = self.bob_dir * self.headbang_nod * 0.24;
                }
                JokerStyle::OrbitChaos => {
                    let prev_cos = self.orbit_phase.cos();
                    let orbit_rate = (if in_drop { 3.1 } else { 1.45 }) * tempo;
                    self.orbit_phase += orbit_rate * dt;
                    if prev_cos.signum() != self.orbit_phase.cos().signum() {
                        self.flip_x = !self.flip_x;
                    }
                    let tx = (0.5 + 0.42 * self.orbit_phase.sin()).clamp(0.0, 1.0);
                    let ty = (0.50 + 0.36 * (2.0 * self.orbit_phase).sin()).clamp(0.0, 1.0);
                    let k = 1.0 - (-10.0 * dt).exp();
                    self.x += (tx - self.x) * k;
                    self.y += (ty - self.y) * k;
                    style_angle_bias = self.orbit_phase.cos() * (0.20 + 0.12 * self.drop_level);
                }
                JokerStyle::BeatTeleport => {
                    let k = 1.0 - (-22.0 * dt).exp();
                    self.x += (self.teleport_tx - self.x) * k;
                    self.y += (self.teleport_ty - self.y) * k;
                }
                JokerStyle::PendulumSwing => {
                    let swing_rate = (if in_groove { 2.4 } else { 1.25 }) * tempo;
                    self.pendulum_phase += swing_rate * dt;
                    let swing_amp = (0.30 + self.beat_pulse * 0.08 + energy * 0.08).min(0.45);
                    let s = self.pendulum_phase.sin();
                    let theta = swing_amp * 1.4 * s;
                    let tx = (0.5 + swing_amp * s).clamp(0.0, 1.0);
                    let ty = (0.52 + (1.0 - theta.cos()) * 0.85).clamp(0.0, 1.0);
                    let k = 1.0 - (-8.5 * dt).exp();
                    self.x += (tx - self.x) * k;
                    self.y += (ty - self.y) * k;
                    style_angle_bias = -theta * 0.85;
                }
                JokerStyle::PinballFrenzy => {
                    let horiz_speed = (self.speed_smooth * 0.82).max(0.45);
                    self.pinball_vy += 2.8 * dt;
                    self.x += self.vx * horiz_speed * dt;
                    self.y += self.pinball_vy * dt;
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
                        self.pinball_vy = self.pinball_vy.abs() * 0.88;
                        hit_y = true;
                    } else if self.y >= 1.0 {
                        self.y = 1.0;
                        self.pinball_vy = -(self.pinball_vy.abs() * 0.88).max(0.65);
                        hit_y = true;
                    }
                    style_angle_bias = (self.pinball_vy * 0.14).clamp(-0.35, 0.35);
                }
            }
        }

        self.x = self.x.clamp(0.0, 1.0);
        self.y = self.y.clamp(0.0, 1.0);

        if hit_x || hit_y {
            if self.style == JokerStyle::DvdBounce {
                let jitter = ((self.time * 19.3).sin() * 0.16).clamp(-0.20, 0.20);
                let cj = jitter.cos();
                let sj = jitter.sin();
                let nvx = self.vx * cj - self.vy * sj;
                let nvy = self.vx * sj + self.vy * cj;
                if nvx.abs() > 0.20 && nvy.abs() > 0.20 {
                    self.vx = nvx;
                    self.vy = nvy;
                }
            } else if self.style == JokerStyle::PinballFrenzy {
                self.spin_boost += self.bob_dir * TAU * 0.55;
                let col = self.accent_color(1.4);
                self.spawn_ring(self.x, self.y, 0.26, 0.55, col);
            }
            self.wall_bonk = 1.0;
            self.squash_vel += 3.2 + self.drop_level * 3.8;
            self.bob_dir = -self.bob_dir;
            self.ang_vel += self.bob_dir * (4.8 + self.drop_level * 6.5);
            self.spawn_sparks(self.x, self.y, 5, 1.15);
        }
        if hit_x {
            self.last_x_bounce = 0.0;
        }
        if hit_y {
            self.last_y_bounce = 0.0;
        }
        if (hit_x && self.last_y_bounce <= 0.14) || (hit_y && self.last_x_bounce <= 0.14) {
            self.spin_boost += TAU;
            self.spawn_sparks(self.x, self.y, 10, 1.5);
        }

        // Spring-damped micro offset for note hops, kick stomps, and snare whips.
        let micro_k = 145.0;
        let micro_damp = (-11.0 * dt).exp();
        self.micro_vx += -self.micro_x * micro_k * dt;
        self.micro_vy += (self.melody_drift - self.micro_y) * micro_k * dt;
        self.micro_vx *= micro_damp;
        self.micro_vy *= micro_damp;
        self.micro_x = (self.micro_x + self.micro_vx * dt).clamp(-18.0, 18.0);
        self.micro_y = (self.micro_y + self.micro_vy * dt).clamp(-18.0, 18.0);

        // PLL beat groove sway + melodic lean + style tilt + drop headbanging.
        let groove_sway = if in_groove && active_audio {
            (t.beat_phase * TAU).sin() * (0.07 + 0.08 * energy + 0.05 * clarity)
        } else {
            0.0
        };
        let target_angle = self.note_lean
            + groove_sway
            + style_angle_bias
            + self.bob_dir * (0.14 + 0.30 * self.drop_level) * self.beat_pulse;
        self.ang_vel += (target_angle - self.angle) * 68.0 * dt;
        self.ang_vel *= (-7.8 * dt).exp();
        self.angle += self.ang_vel * dt;
        self.spin_boost *= (-4.6 * dt).exp();

        // Cartoon squash & stretch spring.
        self.squash_vel += -self.squash * 105.0 * dt;
        self.squash_vel *= (-8.6 * dt).exp();
        self.squash = (self.squash + self.squash_vel * dt).clamp(-0.78, 0.88);

        // Multi-layer shake: 808 rumble + drop chaos + buildup tremble + hi-hat shiver.
        let rumble_amp = self.sub_rumble * (0.28 + 0.34 * self.drop_level);
        let hat_amp = self.hihat_shiver * (0.10 + 0.14 * self.drop_level);
        let (base_sx, base_sy) = if in_drop {
            let amp = (0.52 + self.drop_level * 1.10 + self.beat_pulse * 0.42 + self.drop_flash * 0.55)
                .min(2.05);
            (
                ((self.time * 53.0).sin() + 0.65 * (self.time * 89.0).cos()) * amp,
                ((self.time * 61.0).cos() + 0.65 * (self.time * 103.0).sin()) * amp,
            )
        } else if in_buildup {
            let amp = self.buildup_level * 0.44 + self.pre_drop_coil * 0.25;
            (
                (self.time * 78.0).sin() * amp,
                (self.time * 72.0).cos() * amp,
            )
        } else if self.beat_pulse > 0.55 || self.snare_pop > 0.60 {
            let amp = self.beat_pulse * 0.18 + self.snare_pop * 0.16;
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

        // Update expanding shockwave rings.
        for ring in &mut self.rings {
            if ring.alpha > 0.005 {
                ring.radius += dt * (0.72 + self.drop_level * 0.65);
                ring.alpha *= (-3.2 * dt).exp();
                if ring.radius >= ring.max_radius {
                    ring.alpha = 0.0;
                }
            }
        }

        // Update neon impact sparks.
        for spark in &mut self.sparks {
            if spark.life > 0.0 {
                spark.x += spark.vx * dt;
                spark.y += spark.vy * dt;
                spark.vx *= (-3.2 * dt).exp();
                spark.vy += 1.4 * dt;
                spark.life = (spark.life - dt).max(0.0);
            }
        }

        // Trailing neon ghosts chase current pose.
        let total_ang = self.angle + self.spin_boost;
        let k0 = 1.0 - (-22.0 * dt).exp();
        let k1 = 1.0 - (-12.5 * dt).exp();
        let k2 = 1.0 - (-7.8 * dt).exp();
        let prev0 = self.trail[0];
        let prev1 = self.trail[1];
        self.trail[0].0 += (self.x - self.trail[0].0) * k0;
        self.trail[0].1 += (self.y - self.trail[0].1) * k0;
        self.trail[0].2 += (total_ang - self.trail[0].2) * k0;

        self.trail[1].0 += (prev0.0 - self.trail[1].0) * k1;
        self.trail[1].1 += (prev0.1 - self.trail[1].1) * k1;
        self.trail[1].2 += (prev0.2 - self.trail[1].2) * k1;

        self.trail[2].0 += (prev1.0 - self.trail[2].0) * k2;
        self.trail[2].1 += (prev1.1 - self.trail[2].1) * k2;
        self.trail[2].2 += (prev1.2 - self.trail[2].2) * k2;
    }

    pub fn draw(&self, buf: &mut [u32], w: usize, h: usize, scale_f: f32, pal: Palette) {
        if w == 0 || h == 0 || buf.len() < w * h {
            return;
        }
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

        let to_px = |nx: f32, ny: f32| -> (f32, f32) {
            (
                min_cx + nx.clamp(0.0, 1.0) * (max_cx - min_cx),
                min_cy + ny.clamp(0.0, 1.0) * (max_cy - min_cy),
            )
        };

        let headbang_lunge = if self.style == JokerStyle::HeadbangCenter {
            self.headbang_nod * 0.16
        } else {
            0.0
        };
        let zoom = (1.0
            + self.beat_pulse * 0.13
            + self.sub_rumble * 0.09
            + self.buildup_level * 0.08
            + self.drop_level * 0.17
            + self.drop_flash * 0.12
            + headbang_lunge
            - self.pre_drop_coil * 0.09)
            .clamp(0.84, 1.54);
        let sx = zoom * (1.0 + self.squash * 0.24);
        let sy = zoom * (1.0 - self.squash * 0.20).max(0.65);

        let (cx0, cy0) = to_px(self.x, self.y);
        let micro_scale = if compact { 0.45 } else { 1.0 } * scale_f;
        let cx = (cx0 + self.micro_x * micro_scale + self.shake_x * 8.5 * scale_f)
            .clamp(pad_x + 8.0, wf - pad_x - 8.0);
        let cy = (cy0 + self.micro_y * micro_scale + self.shake_y * 8.5 * scale_f)
            .clamp(top_bound + 8.0, hf - bot_bound - 8.0);

        // Brightness-reactive neon aura behind Joker.
        let glow_strength = (self.drop_level * 0.48
            + self.drop_flash * 0.34
            + self.crash_flash * 0.26
            + self.snare_pop * 0.14
            + self.buildup_level * 0.22
            + self.chord_glow * 0.18
            + self.wall_bonk * 0.24
            + self.beat_pulse * 0.18)
            .min(0.84);
        if glow_strength > 0.04 {
            let phase_c =
                (self.time * (2.5 + self.drop_level * 6.5) + self.aura_hue_phase).sin();
            let hype_col = if self.drop_flash > 0.40 || self.crash_flash > 0.40 {
                (255, 240, 175)
            } else if self.brightness_smooth > 0.62 && phase_c > 0.1 {
                JOKER_CYAN
            } else if self.drop_level > 0.50 && phase_c > 0.35 {
                JOKER_MAGENTA
            } else if phase_c > 0.0 {
                JOKER_GREEN
            } else {
                JOKER_PURPLE
            };
            let aura_col = lerp_rgb(pal.accent, hype_col, 0.72);
            let rx = base_w * sx * 0.78;
            let ry = base_h * sy * 0.75;
            let gx0 = (cx - rx).floor().max(0.0) as i32;
            let gx1 = (cx + rx).ceil().min(wf - 1.0) as i32;
            let gy0 = (cy - ry).floor().max(0.0) as i32;
            let gy1 = (cy + ry).ceil().min(hf - 1.0) as i32;
            for py in gy0..=gy1 {
                let ny = (py as f32 + 0.5 - cy) / ry.max(1.0);
                let ny2 = ny * ny;
                for px in gx0..=gx1 {
                    let nx = (px as f32 + 0.5 - cx) / rx.max(1.0);
                    let d2 = nx * nx + ny2;
                    if d2 < 1.0 {
                        let f = 1.0 - d2;
                        let a = f * f * glow_strength * 0.52;
                        blend_px(buf, w, h, px, py, aura_col, a);
                    }
                }
            }
        }

        // Expanding additive shockwave rings.
        let min_dim = wf.min(hf);
        let ring_thick = (2.4 * scale_f).max(1.6);
        for ring in &self.rings {
            if ring.alpha > 0.01 {
                let (rx, ry) = to_px(ring.x, ring.y);
                draw_additive_ring(
                    buf,
                    w,
                    h,
                    rx,
                    ry,
                    ring.radius * min_dim,
                    ring_thick,
                    ring.color,
                    ring.alpha * 0.75,
                );
            }
        }

        // Contracting charge ring during buildup / pre-drop coil.
        if self.buildup_level > 0.22 && self.drop_level < 0.40 {
            let r_outer = base_h * 0.92;
            let r_inner = base_h * 0.44;
            let charge = (self.buildup_level * 0.75 + self.pre_drop_coil * 0.25).clamp(0.0, 1.0);
            let r_now = r_outer + (r_inner - r_outer) * charge;
            let ring_col = lerp_rgb(JOKER_CYAN, JOKER_MAGENTA, charge);
            draw_additive_ring(
                buf,
                w,
                h,
                cx,
                cy,
                r_now,
                (2.8 * scale_f).max(1.8),
                ring_col,
                0.28 + 0.50 * charge,
            );
        }

        // Neon impact spark streaks.
        for spark in &self.sparks {
            if spark.life > 0.0 {
                let frac = (spark.life / spark.max_life).clamp(0.0, 1.0);
                let (sx_px, sy_px) = to_px(spark.x, spark.y);
                let vx_px = spark.vx * (max_cx - min_cx).max(40.0) * 0.018;
                let vy_px = spark.vy * (max_cy - min_cy).max(30.0) * 0.018;
                for step in 0..3 {
                    let t_s = step as f32;
                    let px = (sx_px - vx_px * t_s).round() as i32;
                    let py = (sy_px - vy_px * t_s).round() as i32;
                    let a = frac * (0.90 - t_s * 0.26);
                    add_px(buf, w, h, px, py, spark.color, a);
                    if step == 0 && scale_f > 0.9 {
                        add_px(buf, w, h, px + 1, py, spark.color, a * 0.55);
                        add_px(buf, w, h, px, py + 1, spark.color, a * 0.55);
                    }
                }
            }
        }

        let mask = oval_alpha_mask();
        let total_ang = self.angle + self.spin_boost;

        // 3 translucent afterimage ghosts trailing during drops or fast teleports.
        if self.drop_level > 0.28 || self.style == JokerStyle::BeatTeleport {
            let strength = self.drop_level.max(if self.style == JokerStyle::BeatTeleport {
                0.45
            } else {
                0.0
            });
            let ghosts = [
                (self.trail[2], 0.16 * strength, JOKER_MAGENTA),
                (self.trail[1], 0.24 * strength, JOKER_PURPLE),
                (self.trail[0], 0.34 * strength, JOKER_GREEN),
            ];
            for (pose, alpha, tint) in ghosts {
                let (tx, ty) = to_px(pose.0, pose.1);
                draw_sprite_affine(
                    buf,
                    w,
                    h,
                    mask,
                    tx,
                    ty,
                    base_w,
                    base_h,
                    sx,
                    sy,
                    pose.2,
                    alpha,
                    Some(tint),
                    self.flip_x,
                );
            }
        }

        // Chromatic RGB glitch split on drops, teleports, and crash bursts.
        if self.glitch_amount > 0.06 {
            let off = (3.5 + self.glitch_amount * 11.5) * scale_f;
            let ga = (0.38 * self.glitch_amount).clamp(0.0, 0.42);
            draw_sprite_affine(
                buf,
                w,
                h,
                mask,
                cx - off,
                cy,
                base_w,
                base_h,
                sx,
                sy,
                total_ang,
                ga,
                Some(JOKER_MAGENTA),
                self.flip_x,
            );
            draw_sprite_affine(
                buf,
                w,
                h,
                mask,
                cx + off,
                cy,
                base_w,
                base_h,
                sx,
                sy,
                total_ang,
                ga,
                Some(JOKER_GREEN),
                self.flip_x,
            );
        }

        draw_sprite_affine(
            buf,
            w,
            h,
            mask,
            cx,
            cy,
            base_w,
            base_h,
            sx,
            sy,
            total_ang,
            0.96,
            None,
            self.flip_x,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_additive_ring(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    color: (u8, u8, u8),
    alpha: f32,
) {
    if radius <= 1.0 || alpha <= 0.01 {
        return;
    }
    let ext = radius + thickness + 1.0;
    let x0 = (cx - ext).floor().max(0.0) as i32;
    let x1 = (cx + ext).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (cy - ext).floor().max(0.0) as i32;
    let y1 = (cy + ext).ceil().min(h as f32 - 1.0) as i32;
    let inner_skip = ((radius - thickness - 1.0).max(0.0)) * std::f32::consts::FRAC_1_SQRT_2;

    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - cy;
        let dy_abs = dy.abs();
        let dy2 = dy * dy;
        let skip_y = dy_abs < inner_skip;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - cx;
            if skip_y && dx.abs() < inner_skip {
                continue;
            }
            let d = (dx * dx + dy2).sqrt();
            let dist = (d - radius).abs();
            if dist < thickness {
                let f = 1.0 - dist / thickness;
                add_px(buf, w, h, px, py, color, f * f * alpha);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sprite_affine(
    buf: &mut [u32],
    w: usize,
    h: usize,
    mask: &[u8],
    cx: f32,
    cy: f32,
    base_w: f32,
    base_h: f32,
    sx: f32,
    sy: f32,
    angle: f32,
    opacity: f32,
    tint: Option<(u8, u8, u8)>,
    flip_x: bool,
) {
    let dw = (base_w * sx).max(4.0);
    let dh = (base_h * sy).max(4.0);
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let hw = dw * 0.5;
    let hh = dh * 0.5;
    let ext_x = hw * cos_a.abs() + hh * sin_a.abs() + 2.0;
    let ext_y = hw * sin_a.abs() + hh * cos_a.abs() + 2.0;

    let x0 = (cx - ext_x).floor().max(0.0) as i32;
    let x1 = (cx + ext_x).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (cy - ext_y).floor().max(0.0) as i32;
    let y1 = (cy + ext_y).ceil().min(h as f32 - 1.0) as i32;

    let inv_dw = (JOKER_W as f32) / dw;
    let inv_dh = (JOKER_H as f32) / dh;
    let half_sw = JOKER_W as f32 * 0.5;
    let half_sh = JOKER_H as f32 * 0.5;

    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - cy;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - cx;
            let lx = dx * cos_a + dy * sin_a;
            let ly = -dx * sin_a + dy * cos_a;
            let u = lx * inv_dw + half_sw;
            let v = ly * inv_dh + half_sh;
            if u < 0.0 || v < 0.0 || u >= JOKER_W as f32 || v >= JOKER_H as f32 {
                continue;
            }
            let iu = if flip_x {
                JOKER_W - 1 - (u as usize)
            } else {
                u as usize
            };
            let iv = v as usize;
            let sidx = iv * JOKER_W + iu;
            let m = mask[sidx] as f32 / 255.0;
            if m <= 0.01 {
                continue;
            }
            let rgb_i = sidx * 3;
            let raw = (JOKER_RGB[rgb_i], JOKER_RGB[rgb_i + 1], JOKER_RGB[rgb_i + 2]);
            let col = match tint {
                Some(tc) => lerp_rgb(raw, tc, 0.45),
                None => raw,
            };
            blend_px(buf, w, h, px, py, col, m * opacity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{CustomColors, PaletteKind};

    #[test]
    fn joker_asset_size_matches_dimensions() {
        assert_eq!(JOKER_RGB.len(), JOKER_W * JOKER_H * 3);
        assert_eq!(oval_alpha_mask().len(), JOKER_W * JOKER_H);
    }

    #[test]
    fn joker_moods_and_drop_eruption() {
        let mut calm_j = JokerState::new();
        let calm = MusicTelemetry {
            mood: MusicMood::Calm,
            energy: 0.12,
            bpm: 90.0,
            ..Default::default()
        };
        for _ in 0..120 {
            calm_j.update(0.03, &calm, true);
            assert!((0.0..=1.0).contains(&calm_j.x));
            assert!((0.0..=1.0).contains(&calm_j.y));
        }
        assert!(calm_j.speed_smooth < 0.22);

        let mut drop_j = JokerState::new();
        let buildup = MusicTelemetry {
            mood: MusicMood::Buildup,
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
        let coil_speed = drop_j.speed_smooth;
        assert!(coil_speed < 0.12, "expected coiled slow speed, got {coil_speed}");

        let erupt = MusicTelemetry {
            mood: MusicMood::Drop,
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
        assert!(drop_j.speed_smooth > 1.8);
        assert!(drop_j.speed_smooth > coil_speed * 8.0);
        assert!(drop_j.shake_x.abs() > 0.0 || drop_j.shake_y.abs() > 0.0);
    }

    #[test]
    fn joker_micro_note_and_drum_reactions() {
        let mut j = JokerState::new();
        let note_up = MusicTelemetry {
            mood: MusicMood::Groove,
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
            mood: MusicMood::Groove,
            energy: 0.60,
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
        assert!(j.micro_vx.abs() > 50.0);
    }

    #[test]
    fn joker_rotates_styles_and_spawns_vfx() {
        let mut j = JokerState::new();
        let mut seen = Vec::new();
        let erupt = MusicTelemetry {
            mood: MusicMood::Drop,
            drop_intensity: 0.95,
            drop_erupted: true,
            energy: 0.90,
            bpm: 140.0,
            kick_hit: true,
            kick_strength: 1.0,
            is_downbeat: true,
            brightness: 0.80,
            ..Default::default()
        };
        j.update(0.02, &erupt, true);
        assert!(j.glitch_amount > 0.5);
        assert!(j.rings.iter().any(|r| r.alpha > 0.2));
        assert!(j.sparks.iter().any(|s| s.life > 0.0));
        seen.push(j.style);

        let sustain = MusicTelemetry {
            drop_erupted: false,
            kick_hit: false,
            is_downbeat: false,
            ..erupt
        };
        for _ in 0..5 {
            for _ in 0..160 {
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
            if !seen.contains(&j.style) {
                seen.push(j.style);
            }
        }
        assert!(seen.len() >= 3, "expected at least 3 styles, got {seen:?}");

        // Exercise every single style explicitly for bounds safety.
        for st in [
            JokerStyle::DvdBounce,
            JokerStyle::HeadbangCenter,
            JokerStyle::OrbitChaos,
            JokerStyle::BeatTeleport,
            JokerStyle::PendulumSwing,
            JokerStyle::PinballFrenzy,
        ] {
            j.enter_style(st);
            for i in 0u32..40 {
                let tick = MusicTelemetry {
                    mood: MusicMood::Drop,
                    drop_intensity: 0.9,
                    energy: 0.85,
                    bpm: 138.0,
                    beat_tick: i.is_multiple_of(10),
                    kick_hit: i.is_multiple_of(10),
                    kick_strength: 0.95,
                    snare_hit: i % 10 == 5,
                    snare_strength: 0.85,
                    ..Default::default()
                };
                j.update(0.025, &tick, true);
                assert!((0.0..=1.0).contains(&j.x));
                assert!((0.0..=1.0).contains(&j.y));
            }
        }
    }

    #[test]
    fn joker_draws_cleanly_at_normal_and_mini_sizes() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let mut j = JokerState::new();
        let all_styles = [
            JokerStyle::DvdBounce,
            JokerStyle::HeadbangCenter,
            JokerStyle::OrbitChaos,
            JokerStyle::BeatTeleport,
            JokerStyle::PendulumSwing,
            JokerStyle::PinballFrenzy,
        ];
        let drop = MusicTelemetry {
            mood: MusicMood::Drop,
            drop_intensity: 0.92,
            drop_erupted: true,
            energy: 0.88,
            sub_sustain: 0.80,
            kick_hit: true,
            kick_strength: 0.95,
            bpm: 140.0,
            brightness: 0.72,
            ..Default::default()
        };
        let sustain = MusicTelemetry {
            drop_erupted: false,
            kick_hit: false,
            ..drop
        };
        j.update(0.02, &drop, true);
        for st in all_styles {
            j.enter_style(st);
            j.flip_x = !j.flip_x;
            j.update(0.02, &sustain, true);
            for (w, h) in [(660usize, 250usize), (340usize, 116usize)] {
                let mut buf = vec![0xFF0B_0E16u32; w * h];
                let orig = buf.clone();
                j.draw(&mut buf, w, h, 1.0, pal);
                assert_ne!(buf, orig);
            }
        }
    }
}
