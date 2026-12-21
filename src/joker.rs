use crate::render::blend_px;
use crate::theme::{lerp_rgb, Palette};
use std::f32::consts::TAU;
use std::sync::OnceLock;

const JOKER_W: usize = 120;
const JOKER_H: usize = 156;
static JOKER_RGB: &[u8] = include_bytes!("../assets/joker.rgb");

const JOKER_GREEN: (u8, u8, u8) = (68, 255, 118);
const JOKER_PURPLE: (u8, u8, u8) = (176, 82, 255);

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
    avg_bass: f32,
    avg_energy: f32,
    beat_cooldown: f32,
    beat_pulse: f32,
    drop_meter: f32,
    drop_hold: f32,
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
            vx: 0.22,
            vy: 0.17,
            avg_bass: 0.12,
            avg_energy: 0.12,
            beat_cooldown: 0.0,
            beat_pulse: 0.0,
            drop_meter: 0.0,
            drop_hold: 0.0,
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

    pub fn update(&mut self, dt: f32, bass: f32, energy: f32, active_audio: bool) {
        let dt = dt.clamp(0.001, 0.08);
        self.time += dt;
        self.last_x_bounce += dt;
        self.last_y_bounce += dt;
        self.beat_cooldown = (self.beat_cooldown - dt).max(0.0);
        self.beat_pulse *= (-8.5 * dt).exp();
        self.wall_bonk *= (-6.5 * dt).exp();

        let avg_k = 1.0 - (-1.8 * dt).exp();
        self.avg_bass += (bass - self.avg_bass) * avg_k;
        self.avg_energy += (energy - self.avg_energy) * avg_k;

        // Beat detection: flip head-bob direction and add cartoon squash/stretch pop
        if active_audio && self.beat_cooldown <= 0.0 && bass > (self.avg_bass + 0.075).max(0.22) {
            self.beat_cooldown = 0.17;
            self.beat_pulse = 1.0;
            self.bob_dir = -self.bob_dir;
            self.ang_vel += self.bob_dir * (7.5 + bass * 9.5);
            self.squash_vel += 4.2 + bass * 5.0;
        }

        // Drop detection: sustained hype acceleration, spin burst, and screen shake
        let is_drop = active_audio
            && ((bass > 0.48 && bass > self.avg_bass * 1.42)
                || (energy > 0.46 && energy > self.avg_energy * 1.38)
                || (bass > 0.64 && energy > 0.52));
        if is_drop {
            if self.drop_meter < 0.45 {
                self.spin_boost += self.bob_dir * TAU;
                let nudge = (self.time * 13.7).sin() * 0.35;
                let cos_n = nudge.cos();
                let sin_n = nudge.sin();
                let nvx = self.vx * cos_n - self.vy * sin_n;
                let nvy = self.vx * sin_n + self.vy * cos_n;
                self.vx = nvx;
                self.vy = nvy;
            }
            self.drop_hold = 1.45;
            self.drop_meter = (self.drop_meter + dt * 5.5).min(1.0);
        } else {
            self.drop_hold = (self.drop_hold - dt).max(0.0);
            if self.drop_hold <= 0.0 {
                self.drop_meter = (self.drop_meter - dt * 1.4).max(0.0);
            }
        }

        // Normalize base direction so speed stays predictable even after nudges
        let base_mag = (self.vx * self.vx + self.vy * self.vy).sqrt().max(0.01);
        let target_base = 0.278;
        self.vx = self.vx / base_mag * target_base;
        self.vy = self.vy / base_mag * target_base;

        // DVD-screensaver cruise when calm -> hyper-speed chaotic ricochet on drops
        let speed_mul = if self.drop_meter > 0.05 {
            1.0 + self.drop_meter * 4.2 + self.beat_pulse * 0.7
        } else {
            0.85 + energy * 0.65 + self.beat_pulse * 0.25
        };

        self.x += self.vx * speed_mul * dt;
        self.y += self.vy * speed_mul * dt;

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
            // Slight deterministic perturbation so DVD trajectory never locks in a 1D loop
            let jitter = ((self.time * 19.3).sin() * 0.14).clamp(-0.18, 0.18);
            let cj = jitter.cos();
            let sj = jitter.sin();
            let nvx = self.vx * cj - self.vy * sj;
            let nvy = self.vx * sj + self.vy * cj;
            if nvx.abs() > 0.08 && nvy.abs() > 0.08 {
                self.vx = nvx;
                self.vy = nvy;
            }
            self.wall_bonk = 1.0;
            self.squash_vel += 3.2;
            self.bob_dir = -self.bob_dir;
            self.ang_vel += self.bob_dir * 5.0;
        }
        if hit_x {
            self.last_x_bounce = 0.0;
        }
        if hit_y {
            self.last_y_bounce = 0.0;
        }
        // DVD corner hit bonus celebratory spin!
        if (hit_x && self.last_y_bounce <= 0.12) || (hit_y && self.last_x_bounce <= 0.12) {
            self.spin_boost += TAU;
        }

        // Spring-damper rocking head-bob + decaying celebratory spin
        let target_angle = self.bob_dir * (0.14 + 0.24 * self.drop_meter) * self.beat_pulse;
        self.ang_vel += (target_angle - self.angle) * 58.0 * dt;
        self.ang_vel *= (-7.2 * dt).exp();
        self.angle += self.ang_vel * dt;
        self.spin_boost *= (-4.8 * dt).exp();

        // Cartoon squash & stretch spring
        self.squash_vel += -self.squash * 95.0 * dt;
        self.squash_vel *= (-8.5 * dt).exp();
        self.squash = (self.squash + self.squash_vel * dt).clamp(-0.75, 0.85);

        // High-frequency chaotic shake on beats and drops
        if self.drop_meter > 0.15 || self.beat_pulse > 0.55 {
            let amp = (self.drop_meter * (0.45 + bass * 0.9) + self.beat_pulse * 0.22).min(1.35);
            self.shake_x = ((self.time * 47.0).sin() + 0.6 * (self.time * 73.0).cos()) * amp;
            self.shake_y = ((self.time * 53.0).cos() + 0.6 * (self.time * 89.0).sin()) * amp;
        } else {
            self.shake_x = 0.0;
            self.shake_y = 0.0;
        }

        // Trailing ghosts smoothly chase current pose for drop afterimages
        let total_ang = self.angle + self.spin_boost;
        let k0 = 1.0 - (-22.0 * dt).exp();
        let k1 = 1.0 - (-12.0 * dt).exp();
        let k2 = 1.0 - (-7.5 * dt).exp();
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

        let zoom = 1.0 + self.beat_pulse * 0.13 + self.drop_meter * 0.14;
        let sx = zoom * (1.0 + self.squash * 0.24);
        let sy = zoom * (1.0 - self.squash * 0.20).max(0.65);

        let (cx0, cy0) = to_px(self.x, self.y);
        let cx = cx0 + self.shake_x * 8.5 * scale_f;
        let cy = cy0 + self.shake_y * 8.5 * scale_f;

        // Neon chaotic aura behind Joker on beats, wall bonks, and drops
        let glow_strength =
            (self.drop_meter * 0.42 + self.wall_bonk * 0.28 + self.beat_pulse * 0.18).min(0.65);
        if glow_strength > 0.04 {
            let aura_col = lerp_rgb(
                pal.accent,
                if (self.time * 4.0).sin() > 0.0 {
                    JOKER_GREEN
                } else {
                    JOKER_PURPLE
                },
                0.65,
            );
            let rx = base_w * sx * 0.72;
            let ry = base_h * sy * 0.70;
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
                        let a = f * f * glow_strength * 0.48;
                        blend_px(buf, w, h, px, py, aura_col, a);
                    }
                }
            }
        }

        let mask = oval_alpha_mask();

        // Translucent afterimages trailing behind during drops
        if self.drop_meter > 0.30 {
            let (tx1, ty1) = to_px(self.trail[1].0, self.trail[1].1);
            draw_sprite_affine(
                buf,
                w,
                h,
                mask,
                tx1,
                ty1,
                base_w,
                base_h,
                sx,
                sy,
                self.trail[1].2,
                0.18 * self.drop_meter,
                Some(JOKER_PURPLE),
            );
            let (tx0, ty0) = to_px(self.trail[0].0, self.trail[0].1);
            draw_sprite_affine(
                buf,
                w,
                h,
                mask,
                tx0,
                ty0,
                base_w,
                base_h,
                sx,
                sy,
                self.trail[0].2,
                0.30 * self.drop_meter,
                Some(JOKER_GREEN),
            );
        }

        // Main Joker sprite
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
            // Inverse rotation + scale into source sprite pixel coordinates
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
    fn joker_bounces_off_walls_and_triggers_drop_hype() {
        let mut j = JokerState::new();
        for _ in 0..180 {
            j.update(0.03, 0.12, 0.14, true);
            assert!((0.0..=1.0).contains(&j.x));
            assert!((0.0..=1.0).contains(&j.y));
        }

        // Trigger a sustained heavy drop
        for _ in 0..20 {
            j.update(0.025, 0.85, 0.78, true);
        }
        assert!(j.drop_meter > 0.6);
        assert!(j.shake_x.abs() > 0.0 || j.shake_y.abs() > 0.0);
    }

    #[test]
    fn joker_draws_cleanly_at_normal_and_mini_sizes() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let mut j = JokerState::new();
        for _ in 0..10 {
            j.update(0.02, 0.8, 0.72, true);
        }

        for (w, h) in [(660usize, 250usize), (340usize, 116usize)] {
            let mut buf = vec![0xFF0B_0E16u32; w * h];
            let orig = buf.clone();
            j.draw(&mut buf, w, h, 1.0, pal);
            assert_ne!(buf, orig);
        }
    }
}
