use crate::dsp::MusicFeatures;
use crate::render::blend_px;
use crate::theme::{lerp_rgb, Palette};
use std::f32::consts::TAU;
use std::sync::OnceLock;

const JOKER_W: usize = 120;
const JOKER_H: usize = 156;
static JOKER_RGB: &[u8] = include_bytes!("../assets/joker.rgb");

const JOKER_GREEN: (u8, u8, u8) = (68, 255, 118);
const JOKER_PURPLE: (u8, u8, u8) = (176, 82, 255);
const JOKER_MAGENTA: (u8, u8, u8) = (255, 64, 180);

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
    beat_pulse: f32,
    snare_pop: f32,
    drop_level: f32,
    buildup_level: f32,
    note_lean: f32,
    prev_drop: bool,
    bob_dir: f32,
    angle: f32,
    ang_vel: f32,
    spin_boost: f32,
    squash: f32,
    squash_vel: f32,
    wall_bonk: f32,
    last_x_bounce: f32,
    last_y_bounce: f32,
    time: f32,
    shake_x: f32,
    shake_y: f32,
    trail: [(f32, f32, f32); 3],
}

impl JokerState {
    pub fn new() -> Self {
        Self {
            x: 0.5,
            y: 0.54,
            vx: 0.78,
            vy: 0.62,
            speed_smooth: 0.20,
            beat_pulse: 0.0,
            snare_pop: 0.0,
            drop_level: 0.0,
            buildup_level: 0.0,
            note_lean: 0.0,
            prev_drop: false,
            bob_dir: 1.0,
            angle: 0.0,
            ang_vel: 0.0,
            spin_boost: 0.0,
            squash: 0.0,
            squash_vel: 0.0,
            wall_bonk: 0.0,
            last_x_bounce: 10.0,
            last_y_bounce: 10.0,
            time: 0.0,
            shake_x: 0.0,
            shake_y: 0.0,
            trail: [(0.5, 0.54, 0.0); 3],
        }
    }

    pub fn update(&mut self, dt: f32, f: &MusicFeatures, active_audio: bool) {
        let dt = dt.clamp(0.001, 0.08);
        self.time += dt;
        self.last_x_bounce += dt;
        self.last_y_bounce += dt;
        self.beat_pulse *= (-8.5 * dt).exp();
        self.snare_pop *= (-11.0 * dt).exp();
        self.wall_bonk *= (-6.5 * dt).exp();

        let (drop_score, buildup, intensity, bpm) = if active_audio {
            (
                f.drop_score.clamp(0.0, 1.0),
                f.buildup.clamp(0.0, 1.0),
                f.intensity.clamp(0.0, 1.0),
                f.bpm.clamp(65.0, 185.0),
            )
        } else {
            (0.0, 0.0, 0.0, 110.0)
        };
        let tempo = (bpm / 120.0).clamp(0.70, 1.50);

        let drop_k = if drop_score > self.drop_level {
            1.0 - (-7.5 * dt).exp()
        } else {
            1.0 - (-2.2 * dt).exp()
        };
        self.drop_level += (drop_score - self.drop_level) * drop_k;
        self.buildup_level += (buildup - self.buildup_level) * (1.0 - (-4.0 * dt).exp());

        let in_drop = self.drop_level >= 0.45;
        let in_buildup = self.buildup_level > 0.40 && !in_drop;
        let in_groove = !in_drop && !in_buildup && intensity >= 0.34;

        // Fresh drop eruption (especially coming straight out of a buildup!)
        if in_drop && !self.prev_drop {
            let hype = 1.0 + self.buildup_level * 0.6;
            self.spin_boost += self.bob_dir * TAU * hype;
            self.squash_vel += 7.5;
            let nudge = (self.time * 17.3).sin() * 0.55;
            let cn = nudge.cos();
            let sn = nudge.sin();
            let nvx = self.vx * cn - self.vy * sn;
            let nvy = self.vx * sn + self.vy * cn;
            self.vx = nvx;
            self.vy = nvy;
        }
        self.prev_drop = in_drop;

        // Beat-locked reactions to kick, snare, and melodic pitch shifts
        if active_audio && f.kick_hit {
            self.beat_pulse = (0.75 + 0.35 * self.drop_level).min(1.0);
            self.bob_dir = -self.bob_dir;
            let rock = if in_drop { 14.5 } else { 7.2 + intensity * 4.5 };
            self.ang_vel += self.bob_dir * rock;
            self.squash_vel += if in_drop { 8.5 } else { 4.2 + intensity * 2.5 };
        }
        if active_audio && f.snare_hit {
            self.snare_pop = 1.0;
            self.ang_vel += -self.bob_dir * (4.0 + self.drop_level * 5.0);
            if in_drop {
                self.squash_vel += 3.5;
            }
        }

        // Melodic lean tracks dominant pitch across the song
        let target_lean = if active_audio {
            (f.dominant_note - 0.5) * (0.16 + 0.12 * f.note_change)
        } else {
            0.0
        };
        self.note_lean += (target_lean - self.note_lean) * (1.0 - (-6.0 * dt).exp());

        // Compute target DVD velocity for each of the 4 musical moods
        let target_speed = if in_drop {
            (0.92 + self.drop_level * 1.15) * tempo.max(0.88)
        } else if in_buildup {
            (0.20 + intensity * 0.25) * (1.0 - self.buildup_level * 0.55)
        } else if in_groove {
            (0.30 + intensity * 0.45) * tempo
        } else {
            0.14 + intensity * 0.18
        };
        let speed_k = if target_speed > self.speed_smooth {
            1.0 - (-7.5 * dt).exp()
        } else {
            1.0 - (-3.0 * dt).exp()
        };
        self.speed_smooth += (target_speed - self.speed_smooth) * speed_k;

        // Normalize direction vector
        let mag = (self.vx * self.vx + self.vy * self.vy).sqrt().max(0.01);
        self.vx /= mag;
        self.vy /= mag;

        self.x += self.vx * self.speed_smooth * dt;
        self.y += self.vy * self.speed_smooth * dt;

        let mut hit_x = false;
        let mut hit_y = false;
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

        if hit_x || hit_y {
            let jitter = ((self.time * 19.3).sin() * 0.16).clamp(-0.20, 0.20);
            let cj = jitter.cos();
            let sj = jitter.sin();
            let nvx = self.vx * cj - self.vy * sj;
            let nvy = self.vx * sj + self.vy * cj;
            if nvx.abs() > 0.20 && nvy.abs() > 0.20 {
                self.vx = nvx;
                self.vy = nvy;
            }
            self.wall_bonk = 1.0;
            self.squash_vel += 3.0 + self.drop_level * 3.5;
            self.bob_dir = -self.bob_dir;
            self.ang_vel += self.bob_dir * (4.5 + self.drop_level * 6.0);
        }
        if hit_x {
            self.last_x_bounce = 0.0;
        }
        if hit_y {
            self.last_y_bounce = 0.0;
        }
        // DVD corner hit bonus celebratory spin!
        if (hit_x && self.last_y_bounce <= 0.14) || (hit_y && self.last_x_bounce <= 0.14) {
            self.spin_boost += TAU;
        }

        // PLL groove sway + melodic lean + drop headbanging
        let groove_sway = if in_groove {
            (f.beat_phase * TAU).sin() * (0.08 + 0.08 * intensity)
        } else {
            0.0
        };
        let target_angle = self.note_lean
            + groove_sway
            + self.bob_dir * (0.12 + 0.28 * self.drop_level) * self.beat_pulse;
        self.ang_vel += (target_angle - self.angle) * 62.0 * dt;
        self.ang_vel *= (-7.4 * dt).exp();
        self.angle += self.ang_vel * dt;
        self.spin_boost *= (-4.8 * dt).exp();

        // Cartoon squash & stretch spring
        self.squash_vel += -self.squash * 98.0 * dt;
        self.squash_vel *= (-8.5 * dt).exp();
        self.squash = (self.squash + self.squash_vel * dt).clamp(-0.75, 0.85);

        // Tight buildup tremble OR violent chaotic drop shake
        if in_drop {
            let amp = (0.45 + self.drop_level * 0.95 + self.beat_pulse * 0.35).min(1.55);
            self.shake_x = ((self.time * 51.0).sin() + 0.65 * (self.time * 83.0).cos()) * amp;
            self.shake_y = ((self.time * 59.0).cos() + 0.65 * (self.time * 97.0).sin()) * amp;
        } else if in_buildup {
            let amp = self.buildup_level * 0.42;
            self.shake_x = (self.time * 74.0).sin() * amp;
            self.shake_y = (self.time * 68.0).cos() * amp;
        } else if self.beat_pulse > 0.60 || self.snare_pop > 0.70 {
            let amp = self.beat_pulse * 0.16 + self.snare_pop * 0.12;
            self.shake_x = (self.time * 43.0).sin() * amp;
            self.shake_y = (self.time * 49.0).cos() * amp;
        } else {
            self.shake_x = 0.0;
            self.shake_y = 0.0;
        }

        // Trailing ghosts smoothly chase current pose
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

        let zoom = 1.0
            + self.beat_pulse * 0.13
            + self.buildup_level * 0.08
            + self.drop_level * 0.16;
        let sx = zoom * (1.0 + self.squash * 0.24);
        let sy = zoom * (1.0 - self.squash * 0.20).max(0.65);

        let (cx0, cy0) = to_px(self.x, self.y);
        let cx = cx0 + self.shake_x * 8.5 * scale_f;
        let cy = cy0 + self.shake_y * 8.5 * scale_f;

        // Neon chaotic aura behind Joker on beats, buildups, wall bonks, and drops
        let glow_strength = (self.drop_level * 0.46
            + self.buildup_level * 0.20
            + self.wall_bonk * 0.26
            + self.beat_pulse * 0.18)
            .min(0.72);
        if glow_strength > 0.04 {
            let phase_c = (self.time * (2.5 + self.drop_level * 6.0)).sin();
            let hype_col = if self.drop_level > 0.55 && phase_c > 0.35 {
                JOKER_MAGENTA
            } else if phase_c > 0.0 {
                JOKER_GREEN
            } else {
                JOKER_PURPLE
            };
            let aura_col = lerp_rgb(pal.accent, hype_col, 0.70);
            let rx = base_w * sx * 0.74;
            let ry = base_h * sy * 0.72;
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
                        let a = f * f * glow_strength * 0.50;
                        blend_px(buf, w, h, px, py, aura_col, a);
                    }
                }
            }
        }

        let mask = oval_alpha_mask();

        // 3 translucent afterimage ghosts trailing during drops
        if self.drop_level > 0.30 {
            let ghosts = [
                (self.trail[2], 0.14 * self.drop_level, JOKER_MAGENTA),
                (self.trail[1], 0.22 * self.drop_level, JOKER_PURPLE),
                (self.trail[0], 0.32 * self.drop_level, JOKER_GREEN),
            ];
            for (pose, alpha, tint) in ghosts {
                let (tx, ty) = to_px(pose.0, pose.1);
                draw_sprite_affine(
                    buf, w, h, mask, tx, ty, base_w, base_h, sx, sy, pose.2, alpha, Some(tint),
                );
            }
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
            self.angle + self.spin_boost,
            0.96,
            None,
        );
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
            let iu = u as usize;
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
    fn joker_distinguishes_calm_buildup_and_drop_moods() {
        let mut calm_j = JokerState::new();
        let calm = MusicFeatures {
            intensity: 0.12,
            drop_score: 0.05,
            buildup: 0.0,
            bpm: 90.0,
            ..Default::default()
        };
        for _ in 0..120 {
            calm_j.update(0.03, &calm, true);
            assert!((0.0..=1.0).contains(&calm_j.x));
            assert!((0.0..=1.0).contains(&calm_j.y));
        }
        assert!(calm_j.speed_smooth < 0.25);

        let mut drop_j = JokerState::new();
        let buildup = MusicFeatures {
            buildup: 0.85,
            intensity: 0.45,
            drop_score: 0.10,
            bpm: 130.0,
            ..Default::default()
        };
        for _ in 0..25 {
            drop_j.update(0.025, &buildup, true);
        }
        assert!(drop_j.buildup_level > 0.4);
        let buildup_speed = drop_j.speed_smooth;

        let drop = MusicFeatures {
            drop_score: 0.95,
            intensity: 0.90,
            bpm: 145.0,
            kick_hit: true,
            ..Default::default()
        };
        for _ in 0..20 {
            drop_j.update(0.025, &drop, true);
        }
        assert!(drop_j.drop_level > 0.7);
        assert!(drop_j.speed_smooth > buildup_speed * 3.0);
        assert!(drop_j.shake_x.abs() > 0.0 || drop_j.shake_y.abs() > 0.0);
    }

    #[test]
    fn joker_draws_cleanly_at_normal_and_mini_sizes() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let mut j = JokerState::new();
        let drop = MusicFeatures {
            drop_score: 0.9,
            intensity: 0.85,
            kick_hit: true,
            bpm: 140.0,
            ..Default::default()
        };
        for _ in 0..12 {
            j.update(0.02, &drop, true);
        }

        for (w, h) in [(660usize, 250usize), (340usize, 116usize)] {
            let mut buf = vec![0xFF0B_0E16u32; w * h];
            let orig = buf.clone();
            j.draw(&mut buf, w, h, 1.0, pal);
            assert_ne!(buf, orig);
        }
    }
}
