use crate::music_ai::{MusicMood, MusicTelemetry};
use crate::render::blend_px;
use crate::theme::{lerp_rgb, Palette};
use std::f32::consts::TAU;
use std::sync::OnceLock;

const JOKER_W: usize = 120;
const JOKER_H: usize = 156;
static JOKER_RGB: &[u8] = include_bytes!("../assets/joker.rgb");

const JOKER_GREEN: (u8, u8, u8) = (68, 255, 118);
const JOKER_PURPLE: (u8, u8, u8) = (176, 82, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropPattern {
    TurboRicochet,
    FloorMosh,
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

#[derive(Clone, Copy)]
pub struct JokerState {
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
    bob_dir: f32,
    flip_x: bool,
    flip_cd: f32,
    wall_bonk: f32,
    last_x_bounce: f32,
    last_y_bounce: f32,
    time: f32,
    shake_x: f32,
    shake_y: f32,
    trail: [(f32, f32, f32); 2],
}

impl JokerState {
    pub fn new() -> Self {
        Self {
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
            bob_dir: 1.0,
            flip_x: false,
            flip_cd: 0.0,
            wall_bonk: 0.0,
            last_x_bounce: 10.0,
            last_y_bounce: 10.0,
            time: 0.0,
            shake_x: 0.0,
            shake_y: 0.0,
            trail: [(0.5, 0.54, 0.0); 2],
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

    pub fn update(&mut self, dt: f32, t: &MusicTelemetry, active_audio: bool) {
        let dt = dt.clamp(0.001, 0.08);
        self.time += dt;
        self.pattern_timer += dt;
        self.flip_cd = (self.flip_cd - dt).max(0.0);
        self.last_x_bounce += dt;
        self.last_y_bounce += dt;

        self.beat_pulse *= (-8.5 * dt).exp();
        self.snare_pop *= (-11.0 * dt).exp();
        self.kick_surge *= (-5.8 * dt).exp();
        self.drop_flash *= (-3.8 * dt).exp();
        self.crash_flash *= (-4.8 * dt).exp();
        self.chord_glow *= (-4.2 * dt).exp();
        self.wall_bonk *= (-6.5 * dt).exp();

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

        // Fresh drop eruption: elastic launch, 3D head slam, fisheye bass bulge, and drop pattern flip.
        let fresh_drop =
            active_audio && (t.drop_erupted || (mood == MusicMood::Drop && prev_mood != MusicMood::Drop));
        if fresh_drop {
            let hype = 1.15 + self.buildup_level * 0.75;
            self.spin_boost += self.bob_dir * TAU * hype;
            self.squash_vel += 9.5;
            self.persp_vel += 7.5;
            self.bulge_vel += 8.2;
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

        // Kick drum: 3D forward headbang nod, 808 bulge pop, squash bounce, FloorMosh launch.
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
        }

        // PLL beat tick keeps subtle rhythmic 3D nod & FloorMosh trampoline locked to groove.
        if active_audio && t.beat_tick {
            if in_groove || in_drop {
                self.persp_vel += 2.6 * (0.5 + 0.5 * clarity);
            }
            if in_drop && self.pattern == DropPattern::FloorMosh && self.vy > -0.30 {
                self.vy = -(1.30 + 0.45 * self.drop_level);
            }
        }

        // Snare / clap: crisp CatJAM counter-shear whip, horizontal snap, expressive flip in drops.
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

        // Hi-hats & crash cymbal micro-reactions.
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

        // Melodic notes & 12-bin Chroma chord shifts.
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

        // Organic movement velocity target across moods.
        let target_speed = if in_drop {
            (1.18 + self.drop_level * 1.05) * tempo.max(0.92) + self.kick_surge * 0.55
        } else if in_buildup {
            if active_audio && t.pre_drop_armed {
                0.04
            } else {
                (0.13 + energy * 0.14) * (1.0 - self.buildup_level * 0.65)
            }
        } else if in_groove {
            (0.30 + energy * 0.36 + clarity * 0.12) * tempo + self.kick_surge * 0.22
        } else {
            0.13 + energy * 0.14
        };
        let speed_k = if target_speed > self.speed_smooth {
            1.0 - (-12.0 * dt).exp()
        } else {
            1.0 - (-5.5 * dt).exp()
        };
        self.speed_smooth += (target_speed - self.speed_smooth) * speed_k;

        let mut hit_x = false;
        let mut hit_y = false;

        if in_buildup {
            // Wind-up pull toward center before drop slam.
            let pull = if active_audio && t.pre_drop_armed {
                1.0 - (-2.8 * dt).exp()
            } else {
                1.0 - (-3.8 * dt).exp()
            };
            self.x += (0.5 - self.x) * pull;
            self.y += (0.50 - self.y) * pull;
        } else if in_drop && self.pattern == DropPattern::FloorMosh {
            // Continuous gravity-assisted trampoline bouncing right above the visualizer bars.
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
            // Smooth curved TurboRicochet / Groove / Calm floating bounce.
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

        // Spring-damped micro offset for note hops, kick stomps, and snare whips.
        let micro_k = 145.0;
        let micro_damp = (-11.0 * dt).exp();
        self.micro_vx += -self.micro_x * micro_k * dt;
        self.micro_vy += (self.melody_drift - self.micro_y) * micro_k * dt;
        self.micro_vx *= micro_damp;
        self.micro_vy *= micro_damp;
        self.micro_x = (self.micro_x + self.micro_vx * dt).clamp(-18.0, 18.0);
        self.micro_y = (self.micro_y + self.micro_vy * dt).clamp(-18.0, 18.0);

        // CatJAM horizontal neck-shear spring locked to beat phase + melodic pitch.
        let shear_sway = if active_audio && (in_groove || in_drop) {
            (t.beat_phase * TAU).sin() * (0.12 + 0.14 * self.drop_level + 0.06 * clarity)
        } else {
            0.0
        };
        let target_shear = (shear_sway + self.note_lean * 0.45).clamp(-0.34, 0.34);
        self.shear_vel += (target_shear - self.shear_x) * 86.0 * dt;
        self.shear_vel *= (-8.5 * dt).exp();
        self.shear_x = (self.shear_x + self.shear_vel * dt).clamp(-0.42, 0.42);

        // 3D forward/backward headbang keystone spring (tilts back during buildup wind-up!).
        let target_persp = if in_buildup {
            -0.24 * self.buildup_level - 0.10 * self.pre_drop_coil
        } else {
            self.beat_pulse * (0.18 + 0.16 * self.drop_level)
        };
        self.persp_vel += (target_persp - self.persp_y) * 92.0 * dt;
        self.persp_vel *= (-8.8 * dt).exp();
        self.persp_y = (self.persp_y + self.persp_vel * dt).clamp(-0.38, 0.42);

        // 808 bass-boosted radial fisheye bulge spring.
        let target_bulge = (self.sub_rumble * (0.28 + 0.32 * self.drop_level) + self.drop_flash * 0.25)
            .clamp(0.0, 0.72);
        self.bulge_vel += (target_bulge - self.bulge) * 96.0 * dt;
        self.bulge_vel *= (-9.2 * dt).exp();
        self.bulge = (self.bulge + self.bulge_vel * dt).clamp(-0.18, 0.85);

        // Elastic squash & stretch spring.
        self.squash_vel += -self.squash * 105.0 * dt;
        self.squash_vel *= (-8.6 * dt).exp();
        self.squash = (self.squash + self.squash_vel * dt).clamp(-0.72, 0.82);

        // Smooth rotation spring.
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

        // Clean organic shake: subtle 808 rumble + fierce drop chaos + tight buildup anticipation.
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

        // 2 subtle motion-blur trail poses.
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

        let zoom = (1.0
            + self.beat_pulse * 0.12
            + self.sub_rumble * 0.08
            + self.buildup_level * 0.14
            + self.drop_level * 0.16
            + self.drop_flash * 0.10
            - self.pre_drop_coil * 0.08)
            .clamp(0.84, 1.50);
        let sx = zoom * (1.0 + self.squash * 0.22);
        let sy = zoom * (1.0 - self.squash * 0.18).max(0.66);

        let (cx0, cy0) = to_px(self.x, self.y);
        let micro_scale = if compact { 0.45 } else { 1.0 } * scale_f;
        let cx = (cx0 + self.micro_x * micro_scale + self.shake_x * 8.0 * scale_f)
            .clamp(pad_x + 8.0, wf - pad_x - 8.0);
        let cy = (cy0 + self.micro_y * micro_scale + self.shake_y * 8.0 * scale_f)
            .clamp(top_bound + 8.0, hf - bot_bound - 8.0);

        // Soft ambient palette halo (restrained, clean, never garish).
        let glow_strength = (self.drop_level * 0.24
            + self.chord_glow * 0.14
            + self.beat_pulse * 0.12
            + self.crash_flash * 0.12
            + self.wall_bonk * 0.10
            + self.buildup_level * 0.10)
            .min(0.34);
        if glow_strength > 0.03 {
            let phase_c = (self.aura_hue_phase + self.brightness_smooth * 1.4).sin() * 0.5 + 0.5;
            let mood_tint = lerp_rgb(JOKER_PURPLE, JOKER_GREEN, phase_c);
            let halo_col = lerp_rgb(pal.accent, mood_tint, 0.28);
            let rx = base_w * sx * 0.80;
            let ry = base_h * sy * 0.76;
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
                        blend_px(buf, w, h, px, py, halo_col, f * f * glow_strength);
                    }
                }
            }
        }

        let mask = oval_alpha_mask();
        let total_ang = self.angle + self.spin_boost;

        // 2 subtle natural motion-blur ghosts ONLY during high speed / drops.
        if self.drop_level > 0.35 || self.speed_smooth > 0.95 {
            let ghosts = [(self.trail[1], 0.10), (self.trail[0], 0.20)];
            for (pose, alpha) in ghosts {
                let (tx, ty) = to_px(pose.0, pose.1);
                draw_sprite_deformed(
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
                    self.shear_x * 0.7,
                    self.persp_y * 0.7,
                    self.bulge * 0.6,
                    alpha,
                    Some((pal.accent, 0.20)),
                    self.flip_x,
                );
            }
        }

        draw_sprite_deformed(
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
            self.shear_x,
            self.persp_y,
            self.bulge,
            0.97,
            None,
            self.flip_x,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sprite_deformed(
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
    shear_x: f32,
    persp_y: f32,
    bulge: f32,
    opacity: f32,
    tint: Option<((u8, u8, u8), f32)>,
    flip_x: bool,
) {
    let dw = (base_w * sx).max(4.0);
    let dh = (base_h * sy).max(4.0);
    let hw = dw * 0.5;
    let hh = dh * 0.5;
    let cos_a = angle.cos();
    let sin_a = angle.sin();

    let eff_hw = hw * (1.0 + persp_y.abs() * 0.55) + hh * shear_x.abs();
    let eff_hh = hh * (1.0 + bulge.max(0.0) * 0.15);
    let ext_x = eff_hw * cos_a.abs() + eff_hh * sin_a.abs() + 3.0;
    let ext_y = eff_hw * sin_a.abs() + eff_hh * cos_a.abs() + 3.0;

    let x0 = (cx - ext_x).floor().max(0.0) as i32;
    let x1 = (cx + ext_x).ceil().min(w as f32 - 1.0) as i32;
    let y0 = (cy - ext_y).floor().max(0.0) as i32;
    let y1 = (cy + ext_y).ceil().min(h as f32 - 1.0) as i32;

    let inv_hw = 1.0 / hw;
    let inv_hh = 1.0 / hh;
    let half_sw = (JOKER_W - 1) as f32 * 0.5;
    let half_sh = (JOKER_H - 1) as f32 * 0.5;
    let max_u = (JOKER_W - 1) as f32;
    let max_v = (JOKER_H - 1) as f32;

    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - cy;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - cx;
            let lx = dx * cos_a + dy * sin_a;
            let ly = -dx * sin_a + dy * cos_a;

            let ny = ly * inv_hh;
            if ny.abs() > 1.25 {
                continue;
            }
            let nx = lx * inv_hw;
            let persp_denom = (1.0 - persp_y * ny).clamp(0.68, 1.45);
            let nx_p = nx / persp_denom;
            let nx_s = nx_p - shear_x * ny;

            let (ux, vy) = if bulge > 0.005 {
                let r2 = nx_s * nx_s + ny * ny;
                if r2 < 1.0 {
                    let warp = 1.0 - bulge * 0.42 * (1.0 - r2);
                    (nx_s * warp, ny * warp)
                } else {
                    (nx_s, ny)
                }
            } else {
                (nx_s, ny)
            };

            let u_norm = if flip_x { -ux } else { ux };
            let u = (u_norm + 1.0) * half_sw;
            let v = (vy + 1.0) * half_sh;
            if u < 0.0 || v < 0.0 || u >= max_u || v >= max_v {
                continue;
            }

            let iu0 = u.floor() as usize;
            let iv0 = v.floor() as usize;
            let fu = u - iu0 as f32;
            let fv = v - iv0 as f32;
            let ifu = 1.0 - fu;
            let ifv = 1.0 - fv;
            let w00 = ifu * ifv;
            let w10 = fu * ifv;
            let w01 = ifu * fv;
            let w11 = fu * fv;

            let row0 = iv0 * JOKER_W;
            let row1 = (iv0 + 1) * JOKER_W;
            let i00 = row0 + iu0;
            let i10 = i00 + 1;
            let i01 = row1 + iu0;
            let i11 = i01 + 1;

            let m = (mask[i00] as f32 * w00
                + mask[i10] as f32 * w10
                + mask[i01] as f32 * w01
                + mask[i11] as f32 * w11)
                / 255.0;
            if m <= 0.01 {
                continue;
            }

            let r00 = i00 * 3;
            let r10 = i10 * 3;
            let r01 = i01 * 3;
            let r11 = i11 * 3;
            let rr = JOKER_RGB[r00] as f32 * w00
                + JOKER_RGB[r10] as f32 * w10
                + JOKER_RGB[r01] as f32 * w01
                + JOKER_RGB[r11] as f32 * w11;
            let rg = JOKER_RGB[r00 + 1] as f32 * w00
                + JOKER_RGB[r10 + 1] as f32 * w10
                + JOKER_RGB[r01 + 1] as f32 * w01
                + JOKER_RGB[r11 + 1] as f32 * w11;
            let rb = JOKER_RGB[r00 + 2] as f32 * w00
                + JOKER_RGB[r10 + 2] as f32 * w10
                + JOKER_RGB[r01 + 2] as f32 * w01
                + JOKER_RGB[r11 + 2] as f32 * w11;

            let raw = (
                rr.round().clamp(0.0, 255.0) as u8,
                rg.round().clamp(0.0, 255.0) as u8,
                rb.round().clamp(0.0, 255.0) as u8,
            );
            let col = match tint {
                Some((tc, amount)) => lerp_rgb(raw, tc, amount),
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
    fn joker_moods_buildup_anticipation_and_drop_eruption() {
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
        assert!(calm_j.speed_smooth < 0.20);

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
        assert!(drop_j.persp_y < -0.10, "expected buildup tilt-back, got {}", drop_j.persp_y);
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
    fn joker_bilinear_deformed_draws_cleanly_normal_and_mini() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let mut j = JokerState::new();
        j.drop_level = 0.90;
        j.speed_smooth = 1.65;
        j.persp_y = 0.32;
        j.shear_x = -0.28;
        j.bulge = 0.55;
        j.flip_x = true;

        for (w, h) in [(660usize, 250usize), (340usize, 116usize)] {
            let mut buf = vec![0xFF0B_0E16u32; w * h];
            let orig = buf.clone();
            j.draw(&mut buf, w, h, 1.0, pal);
            assert_ne!(buf, orig);
        }
    }
}
