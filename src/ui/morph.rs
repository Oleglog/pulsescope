use crate::render::sd_round_rect;
use crate::theme::WindowForm;
use std::f32::consts::{PI, TAU};

/// Maximum transient canvas area allowed for a single-HWND morph (fits up to 2560x1440+ monitors).
/// Cross-monitor transitions spanning more than this snap cleanly to avoid huge GDI allocations.
const MAX_MORPH_PIXELS: i64 = 4_800_000;

/// Screen-space rounded rectangle describing a form's visual silhouette (excluding transparent
/// subtitle headroom on `EdgeAura`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
}

impl FormRect {
    #[inline]
    pub(super) fn from_i32(x: i32, y: i32, w: i32, h: i32, r: f32) -> Self {
        let fw = w.max(1) as f32;
        let fh = h.max(1) as f32;
        Self {
            x: x as f32,
            y: y as f32,
            w: fw,
            h: fh,
            r: r.clamp(0.0, fw.min(fh) * 0.49),
        }
    }

    #[inline]
    pub(super) fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    #[inline]
    pub(super) fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    #[inline]
    pub(super) fn from_center(cx: f32, cy: f32, w: f32, h: f32, r: f32) -> Self {
        let cw = w.max(1.0);
        let ch = h.max(1.0);
        Self {
            x: cx - cw * 0.5,
            y: cy - ch * 0.5,
            w: cw,
            h: ch,
            r: r.clamp(0.0, cw.min(ch) * 0.49),
        }
    }
}

/// Instantaneous multi-body liquid-glass geometry sampled at normalized progress `t`.
#[derive(Clone, Copy, Debug)]
struct MorphScene {
    /// Primary liquid body (carries the incoming/outgoing silhouette and squash-stretch).
    body_a: FormRect,
    /// Trailing mercury bead joined to `body_a` via polynomial smooth-min (`smin`).
    body_b: Option<FormRect>,
    /// Smooth-union neck radius (`k`) fusing `body_a` and `body_b`.
    metaball_k: f32,
    /// Active shockwave crest sweeping outward along `EdgeAura` (impact X, wave half-width, strength).
    splash_wave: Option<(f32, f32, f32)>,
    /// Expanding glass settle ring (center x, center y, radius, alpha).
    settle_ring: Option<(f32, f32, f32, f32)>,
    /// Focal point driving the directional/radial content iris reveal.
    iris_origin: (f32, f32),
    /// Whether the iris expands horizontally along the bottom edge (`EdgeAura` splash) vs radially.
    iris_horizontal: bool,
    /// Normalized wave-front progress `0..=1` for the iris seam glow.
    iris_t: f32,
    /// Diagonal glossy sheen center position (`0..1` across diagonal).
    sheen_pos: f32,
    /// Optical glass envelope (`0` strictly at endpoints, `1` mid-flight).
    bell: f32,
    /// Vertical bump intensity for the splash crest dome.
    impact_flare: f32,
}

impl MorphScene {
    fn tight_bounds(self, pad: f32) -> (f32, f32, f32, f32) {
        let mut l = self.body_a.x;
        let mut t = self.body_a.y;
        let mut r = self.body_a.x + self.body_a.w;
        let mut b = self.body_a.y + self.body_a.h;
        if let Some(bb) = self.body_b {
            let k_pad = self.metaball_k * 0.55;
            l = l.min(bb.x - k_pad);
            t = t.min(bb.y - k_pad);
            r = r.max(bb.x + bb.w + k_pad);
            b = b.max(bb.y + bb.h + k_pad);
        }
        if let Some((cx, cy, rad, a)) = self.settle_ring {
            if a > 0.01 {
                let rp = rad + 10.0;
                l = l.min(cx - rp);
                t = t.min(cy - rp);
                r = r.max(cx + rp);
                b = b.max(cy + rp);
            }
        }
        if let Some((_, _, s)) = self.splash_wave {
            t -= s * 22.0;
        }
        (l - pad, t - pad, r + pad, b + pad)
    }

    #[inline]
    fn eval_sdf(self, px: f32, py: f32, scale_f: f32) -> f32 {
        let mut d = sd_round_rect(
            px,
            py,
            self.body_a.cx(),
            self.body_a.cy(),
            self.body_a.w * 0.5,
            self.body_a.h * 0.5,
            self.body_a.r,
        );
        if let Some(bb) = self.body_b {
            let db = sd_round_rect(px, py, bb.cx(), bb.cy(), bb.w * 0.5, bb.h * 0.5, bb.r);
            d = smin(d, db, self.metaball_k);
        }
        if let Some((impact_x, wave_hw, strength)) = self.splash_wave {
            if strength > 0.01 && wave_hw > 1.0 {
                // Organic liquid wave crests racing outward symmetrically from the impact point.
                let dx = (px - impact_x).abs();
                let crest_w = (46.0 * scale_f).max(20.0);
                let u = (dx - wave_hw * 0.88) / crest_w;
                let crest = (-u * u).exp() * strength;
                let top_mask = ((self.body_a.cy() - py) / self.body_a.h.max(12.0)).clamp(0.0, 1.0);
                d -= crest * (16.0 * scale_f) * top_mask;
            }
        }
        d
    }
}

/// Active transition between two `WindowForm` states rendered on a single fixed layered HWND.
pub(super) struct FormMorph {
    pub from_form: WindowForm,
    pub to_form: WindowForm,
    pub from_rect: FormRect,
    pub to_rect: FormRect,
    pub from_is_edge: bool,
    /// Bounding box in virtual screen pixels `(left, top, width, height)` for the morph canvas.
    pub union_rc: (i32, i32, i32, i32),
    pub elapsed: f32,
    pub duration: f32,
    pub glow_pad: i32,
    pub from_pixels: Vec<u32>,
    pub from_size: (usize, usize),
    pub prev_dirty: Option<(usize, usize, usize, usize)>,
}

impl FormMorph {
    #[inline]
    pub(super) fn progress(&self) -> f32 {
        if self.duration <= 1e-4 {
            1.0
        } else {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        }
    }

    #[inline]
    pub(super) fn advance(&mut self, dt: f32) {
        self.elapsed = (self.elapsed + dt.max(0.0)).min(self.duration);
    }

    #[inline]
    pub(super) fn is_done(&self) -> bool {
        self.elapsed >= self.duration - 1e-4
    }

    #[inline]
    pub(super) fn sample_rect(&self) -> FormRect {
        sample_morph_rect(
            self.from_form,
            self.to_form,
            self.from_rect,
            self.to_rect,
            self.progress(),
        )
    }
}

#[inline]
pub(super) fn morph_duration(from: WindowForm, to: WindowForm) -> f32 {
    match (from, to) {
        (WindowForm::Card, WindowForm::DynamicIsland)
        | (WindowForm::DynamicIsland, WindowForm::Card) => 0.54,
        (WindowForm::Card, WindowForm::EdgeAura) | (WindowForm::EdgeAura, WindowForm::Card) => 0.58,
        (WindowForm::DynamicIsland, WindowForm::EdgeAura)
        | (WindowForm::EdgeAura, WindowForm::DynamicIsland) => 0.62,
        _ => 0.44,
    }
}

#[inline]
fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-5 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = clamp01((x - edge0) / (edge1 - edge0));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - (u * u * u) * 0.5
    }
}

#[inline]
fn ease_out_expo(t: f32) -> f32 {
    let t = clamp01(t);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2.0f32.powf(-9.5 * t)
    }
}

#[inline]
fn ease_in_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    t * t * t
}

#[inline]
fn ease_in_out_quint(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 {
        16.0 * t * t * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - (u * u * u * u * u) * 0.5
    }
}

#[inline]
fn ease_window(t: f32, start: f32, end: f32) -> f32 {
    if end <= start + 1e-5 {
        return if t >= end { 1.0 } else { 0.0 };
    }
    clamp01((t - start) / (end - start))
}

/// Normalized underdamped spring curve (`f(0) = 0`, `f(1) = 1`, crisp ~5-7% elastic overshoot).
#[inline]
fn spring_settle(t: f32, freq: f32, decay: f32) -> f32 {
    let t = clamp01(t);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let raw = |u: f32| {
        1.0 - (-decay * u).exp() * ((freq * u).cos() + (decay / freq) * (freq * u).sin())
    };
    let end = raw(1.0).max(1e-4);
    raw(t) / end
}

/// Polynomial smooth minimum (Inigo Quilez) creating liquid metaball bridges between two SDFs.
#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.05 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}

#[inline]
fn quad_bezier(p0: f32, p1: f32, p2: f32, t: f32) -> f32 {
    let u = 1.0 - t;
    u * u * p0 + 2.0 * u * t * p1 + t * t * p2
}

#[inline]
fn arc_direction(src: FormRect, dst: FormRect) -> f32 {
    if (dst.cx() - src.cx()).abs() > 16.0 {
        if dst.cx() > src.cx() { 1.0 } else { -1.0 }
    } else {
        1.0
    }
}

/// Evaluates the full multi-body liquid-glass scene for any of the 6 form transitions.
fn sample_morph_scene(
    from: WindowForm,
    to: WindowForm,
    src: FormRect,
    dst: FormRect,
    t: f32,
    bass: f32,
) -> MorphScene {
    let t = clamp01(t);
    let bass_boost = 1.0 + bass.clamp(0.0, 1.0) * 0.55;
    if t <= 0.0 {
        return MorphScene {
            body_a: src,
            body_b: None,
            metaball_k: 0.0,
            splash_wave: None,
            settle_ring: None,
            iris_origin: (src.cx(), src.cy()),
            iris_horizontal: false,
            iris_t: 0.0,
            sheen_pos: -0.35,
            bell: 0.0,
            impact_flare: 0.0,
        };
    }
    if t >= 1.0 {
        return MorphScene {
            body_a: dst,
            body_b: None,
            metaball_k: 0.0,
            splash_wave: None,
            settle_ring: None,
            iris_origin: (dst.cx(), dst.cy()),
            iris_horizontal: false,
            iris_t: 1.0,
            sheen_pos: 1.35,
            bell: 0.0,
            impact_flare: 0.0,
        };
    }

    let bell = (PI * t).sin().clamp(0.0, 1.0);
    let sheen_pos = lerp(-0.35, 1.35, ease_in_out_cubic(ease_window(t, 0.08, 0.90)));
    let dir = arc_direction(src, dst);

    match (from, to) {
        // 1. DynamicIsland / Card -> EdgeAura:
        //    Phase 1: liquid mercury drop detaches, stretches vertically, arcs down to the bottom center.
        //    Phase 2: impacts bottom edge and explodes outward as a twin-crest shockwave ribbon.
        (WindowForm::DynamicIsland, WindowForm::EdgeAura)
        | (WindowForm::Card, WindowForm::EdgeAura) => {
            let is_card = from == WindowForm::Card;
            let impact_t = if is_card { 0.40 } else { 0.44 };
            let impact_x = dst.cx();
            let impact_y = dst.y + dst.h * 0.5;
            let arc_x = lerp(src.cx(), impact_x, 0.5) + dir * if is_card { 58.0 } else { 78.0 };
            let arc_y = lerp(src.cy(), impact_y, 0.36);

            let drop_p = ease_in_cubic(ease_window(t, 0.0, impact_t));
            let splash_p = ease_window(t, impact_t, 1.0);
            let splash_w_e = ease_out_expo(splash_p);

            let bead_w = if is_card { 96.0 } else { 62.0 };
            let bead_h = if is_card { 46.0 } else { 54.0 };
            let drop_cx = quad_bezier(src.cx(), arc_x, impact_x, drop_p);
            let drop_cy = quad_bezier(src.cy(), arc_y, impact_y, drop_p);

            let (body_a, body_b, k, splash_wave, impact_flare) = if t < impact_t {
                let speed = smoothstep(0.0, impact_t, t);
                let stretch_y = 1.0 + speed * if is_card { 0.25 } else { 0.85 };
                let squeeze_x = 1.0 - speed * 0.24;
                let w = lerp(src.w, bead_w, ease_in_out_cubic(drop_p)) * squeeze_x;
                let h = lerp(src.h, bead_h, ease_in_out_cubic(drop_p)) * stretch_y;
                let r = lerp(src.r, w.min(h) * 0.49, ease_in_out_cubic(drop_p));
                let a = FormRect::from_center(drop_cx, drop_cy, w, h, r);

                // Trailing mercury droplet joined by a gooey neck.
                let lag_p = ease_in_cubic(ease_window(t, 0.08, impact_t + 0.04));
                let bcx = quad_bezier(src.cx(), arc_x, impact_x, lag_p * 0.92);
                let bcy = quad_bezier(src.cy(), arc_y, impact_y, lag_p * 0.92);
                let bs = (0.34 + 0.26 * (1.0 - lag_p)).clamp(0.18, 0.62);
                let bw = lerp(src.w * 0.42, 34.0, lag_p);
                let bh = lerp(src.h * 0.52, 42.0, lag_p) * (0.85 + bs * 0.5);
                let b = FormRect::from_center(bcx, bcy, bw, bh, bw.min(bh) * 0.49);
                let k = (42.0 * (PI * drop_p).sin().max(0.0) * bass_boost).clamp(0.0, 72.0);
                (a, Some(b), k, None, 0.0)
            } else {
                // Impact squish followed by fast symmetric shockwave expansion to full monitor width.
                let squish = (-splash_p * 7.5).exp() * (splash_p * 12.0).sin().max(0.0);
                let w = lerp(bead_w * 1.45, dst.w, splash_w_e).max(bead_w);
                let h = lerp(dst.h * 1.55, dst.h, ease_out_expo(splash_p)) + squish * 10.0;
                let r = lerp(h * 0.48, dst.r, smoothstep(0.0, 0.55, splash_p));
                let cy = (dst.y + dst.h) - h * 0.5;
                let a = FormRect::from_center(impact_x, cy, w, h, r);

                // Central cooling dome lingers slightly behind the racing wave front.
                let dome_env = (1.0 - smoothstep(0.0, 0.55, splash_p)).max(0.0);
                let b = if dome_env > 0.02 {
                    let dw = lerp(bead_w * 1.5, dst.w * 0.28, splash_p);
                    let dh = dst.h + dome_env * 28.0 * bass_boost;
                    Some(FormRect::from_center(
                        impact_x,
                        (dst.y + dst.h) - dh * 0.5,
                        dw,
                        dh,
                        dh * 0.49,
                    ))
                } else {
                    None
                };
                let wave_s = (PI * splash_p).sin().max(0.0) * (1.0 - splash_p * 0.35) * bass_boost;
                let flare = (-((t - impact_t) / 0.14).powi(2)).exp();
                (a, b, 34.0 * dome_env * bass_boost, Some((impact_x, w * 0.5, wave_s)), flare)
            };

            let settle_ring = if t >= impact_t && t < 0.88 {
                let rp = ease_window(t, impact_t, 0.88);
                let rr = 18.0 + ease_out_expo(rp) * 240.0;
                let ra = (1.0 - rp).powi(2) * 0.72 * bass_boost.min(1.3);
                Some((impact_x, impact_y, rr, ra))
            } else {
                None
            };

            MorphScene {
                body_a,
                body_b,
                metaball_k: k,
                splash_wave,
                settle_ring,
                iris_origin: (impact_x, impact_y),
                iris_horizontal: true,
                iris_t: ease_out_expo(ease_window(t, impact_t - 0.04, 0.96)),
                sheen_pos,
                bell,
                impact_flare,
            }
        }

        // 2. EdgeAura -> DynamicIsland / Card:
        //    Phase 1: ribbon whips inward magnetically from both screen edges into a hot glowing core.
        //    Phase 2: core catapults upward along a sweeping arc with trailing bead & elastic spring pop.
        (WindowForm::EdgeAura, WindowForm::DynamicIsland)
        | (WindowForm::EdgeAura, WindowForm::Card) => {
            let is_card = to == WindowForm::Card;
            let gather_t = if is_card { 0.36 } else { 0.38 };
            let core_x = lerp(src.cx(), dst.cx(), 0.25);
            let core_y = src.y + src.h * 0.5;
            let arc_x = lerp(core_x, dst.cx(), 0.5) - dir * if is_card { 54.0 } else { 82.0 };
            let arc_y = lerp(core_y, dst.cy(), 0.42);

            let (body_a, body_b, k, splash_wave, impact_flare) = if t < gather_t {
                let gp = ease_in_out_quint(ease_window(t, 0.0, gather_t));
                let w = lerp(src.w, 118.0, gp);
                let h = lerp(src.h, if is_card { 58.0 } else { 44.0 }, gp);
                let r = lerp(src.r, h * 0.48, smoothstep(0.35, 1.0, gp));
                let cx = lerp(src.cx(), core_x, gp);
                let cy = (src.y + src.h) - h * 0.5;
                let a = FormRect::from_center(cx, cy, w, h, r);
                let wave_s = (PI * gp).sin().max(0.0) * 0.85 * bass_boost;
                let flare = smoothstep(0.55, 1.0, gp);
                (a, None, 0.0, Some((cx, w * 0.5, wave_s)), flare)
            } else {
                let lp = ease_window(t, gather_t, 1.0);
                let sp = spring_settle(lp, 6.4, 5.4);
                let pos_t = sp.clamp(0.0, 1.06);
                let cx = quad_bezier(core_x, arc_x, dst.cx(), pos_t);
                let cy = quad_bezier(core_y, arc_y, dst.cy(), pos_t);
                let stretch = (PI * lp).sin().max(0.0);
                let w = lerp(118.0, dst.w, sp) * (1.0 - stretch * 0.14);
                let h = lerp(if is_card { 58.0 } else { 44.0 }, dst.h, sp) * (1.0 + stretch * 0.18);
                let r = lerp(h.min(w) * 0.48, dst.r, ease_in_out_cubic(lp));
                let a = FormRect::from_center(cx, cy, w, h, r);

                // Trailing droplet chasing the ascending core and snapping back in via smin.
                let lag = ease_in_out_cubic(ease_window(lp, 0.06, 0.84));
                let bcx = quad_bezier(core_x, arc_x, dst.cx(), lag * 0.96);
                let bcy = quad_bezier(core_y, arc_y, dst.cy(), lag * 0.96);
                let b_env = (PI * lp).sin().max(0.0);
                let b = if b_env > 0.05 {
                    let bw = lerp(58.0, dst.w * 0.35, lag) * (0.45 + 0.55 * b_env);
                    let bh = lerp(38.0, dst.h * 0.42, lag) * (0.45 + 0.55 * b_env);
                    Some(FormRect::from_center(bcx, bcy, bw, bh, bw.min(bh) * 0.49))
                } else {
                    None
                };
                let k = (46.0 * b_env * bass_boost).clamp(0.0, 74.0);
                let flare = (-((t - gather_t) / 0.14).powi(2)).exp();
                (a, b, k, None, flare)
            };

            let settle_ring = if t >= gather_t && t < 0.96 {
                let rp = ease_window(t, 0.58, 0.96);
                if rp > 0.0 {
                    let rr = 20.0 + ease_out_expo(rp) * (dst.w.max(dst.h) * 0.65);
                    let ra = (1.0 - rp).powi(2) * 0.55 * bass_boost.min(1.25);
                    Some((dst.cx(), dst.cy(), rr, ra))
                } else {
                    None
                }
            } else {
                None
            };

            MorphScene {
                body_a,
                body_b,
                metaball_k: k,
                splash_wave,
                settle_ring,
                iris_origin: (body_a.cx(), body_a.cy()),
                iris_horizontal: false,
                iris_t: ease_in_out_cubic(ease_window(t, gather_t - 0.05, 0.92)),
                sheen_pos,
                bell,
                impact_flare,
            }
        }

        // 3. Card <-> DynamicIsland:
        //    Curved liquid-glass S-arc with metaball trailing bead, velocity pinch/stretch,
        //    crisp spring overshoot (~5-6%), and concentric settle ring on arrival.
        (WindowForm::Card, WindowForm::DynamicIsland)
        | (WindowForm::DynamicIsland, WindowForm::Card) => {
            let to_island = to == WindowForm::DynamicIsland;
            let arc_mag = if to_island { 88.0 } else { 72.0 };
            let arc_x = lerp(src.cx(), dst.cx(), 0.5) + dir * arc_mag;
            let arc_y = lerp(src.cy(), dst.cy(), 0.5) - if to_island { 36.0 } else { -24.0 };

            let sp_pos = spring_settle(t, 6.2, 5.5);
            let sp_w = spring_settle(ease_window(t, if to_island { 0.0 } else { 0.08 }, 1.0), 6.5, 5.6);
            let sp_h = spring_settle(ease_window(t, if to_island { 0.06 } else { 0.0 }, 1.0), 6.1, 5.4);

            let cx = quad_bezier(src.cx(), arc_x, dst.cx(), sp_pos.clamp(0.0, 1.05));
            let cy = quad_bezier(src.cy(), arc_y, dst.cy(), sp_pos.clamp(0.0, 1.05));
            let stretch = (PI * t).sin().max(0.0);
            let w = lerp(src.w, dst.w, sp_w) * (1.0 - stretch * if to_island { 0.14 } else { 0.08 });
            let h = lerp(src.h, dst.h, sp_h) * (1.0 + stretch * if to_island { 0.16 } else { 0.12 });
            let r = lerp(src.r, dst.r, ease_in_out_cubic(t));
            let body_a = FormRect::from_center(cx, cy, w, h, r);

            // Trailing liquid droplet chases `body_a` and snaps into it via `smin`.
            let lag_p = ease_in_out_cubic(ease_window(t, 0.08, 0.88));
            let bcx = quad_bezier(src.cx(), arc_x, dst.cx(), lag_p);
            let bcy = quad_bezier(src.cy(), arc_y, dst.cy(), lag_p);
            let b_env = (PI * t).sin().max(0.0);
            let bw = lerp(src.w * 0.34, dst.w * 0.36, lag_p) * (0.55 + 0.45 * b_env);
            let bh = lerp(src.h * 0.42, dst.h * 0.44, lag_p) * (0.55 + 0.45 * b_env);
            let body_b = Some(FormRect::from_center(bcx, bcy, bw, bh, bw.min(bh) * 0.49));
            let metaball_k = (54.0 * b_env * bass_boost).clamp(0.0, 82.0);

            let rp = ease_window(t, 0.56, 0.98);
            let settle_ring = if rp > 0.0 {
                let rr = 16.0 + ease_out_expo(rp) * (dst.w.max(dst.h) * 0.62);
                let ra = (1.0 - rp).powi(2) * 0.58 * bass_boost.min(1.25);
                Some((dst.cx(), dst.cy(), rr, ra))
            } else {
                None
            };

            MorphScene {
                body_a,
                body_b,
                metaball_k,
                splash_wave: None,
                settle_ring,
                iris_origin: (body_a.cx(), body_a.cy()),
                iris_horizontal: false,
                iris_t: ease_in_out_cubic(ease_window(t, 0.14, 0.88)),
                sheen_pos,
                bell,
                impact_flare: (PI * t).sin().powi(3) * 0.45,
            }
        }

        _ => {
            let e = ease_in_out_cubic(t);
            let body_a = FormRect::from_center(
                lerp(src.cx(), dst.cx(), e),
                lerp(src.cy(), dst.cy(), e),
                lerp(src.w, dst.w, e),
                lerp(src.h, dst.h, e),
                lerp(src.r, dst.r, e),
            );
            MorphScene {
                body_a,
                body_b: None,
                metaball_k: 0.0,
                splash_wave: None,
                settle_ring: None,
                iris_origin: (body_a.cx(), body_a.cy()),
                iris_horizontal: false,
                iris_t: e,
                sheen_pos,
                bell,
                impact_flare: 0.0,
            }
        }
    }
}

pub(super) fn sample_morph_rect(
    from: WindowForm,
    to: WindowForm,
    src: FormRect,
    dst: FormRect,
    t: f32,
) -> FormRect {
    sample_morph_scene(from, to, src, dst, t, 0.0).body_a
}

/// Computes the exact padded bounding box `(left, top, width, height)` enclosing the full
/// curved arc, trailing metaball droplet, spring overshoot, and wave halo.
pub(super) fn compute_morph_union_for_pair(
    from: WindowForm,
    to: WindowForm,
    from_rect: FormRect,
    to_rect: FormRect,
    glow_pad: i32,
) -> Option<(i32, i32, i32, i32)> {
    let pad = glow_pad.max(0) as f32;
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for i in 0..=24 {
        let t = i as f32 / 24.0;
        let scene = sample_morph_scene(from, to, from_rect, to_rect, t, 1.0);
        let (l, ty, r, b) = scene.tight_bounds(pad);
        min_x = min_x.min(l);
        min_y = min_y.min(ty);
        max_x = max_x.max(r);
        max_y = max_y.max(b);
    }

    let left = min_x.floor() as i32;
    let top = min_y.floor() as i32;
    let right = max_x.ceil() as i32;
    let bottom = max_y.ceil() as i32;
    let w = right - left;
    let h = bottom - top;
    if w <= 0 || h <= 0 {
        return None;
    }
    if (w as i64) * (h as i64) > MAX_MORPH_PIXELS {
        return None;
    }
    Some((left, top, w, h))
}

/// Copies rows `[crop_y0 .. crop_y0 + crop_h)` from a premultiplied `buf_w x buf_h` buffer.
pub(super) fn capture_from_pixels(
    buf: &[u32],
    buf_w: usize,
    buf_h: usize,
    crop_y0: usize,
    crop_h: usize,
) -> (Vec<u32>, usize, usize) {
    if buf_w == 0 || buf_h == 0 || crop_h == 0 || crop_y0 >= buf_h {
        return (Vec::new(), 0, 0);
    }
    let ch = crop_h.min(buf_h - crop_y0);
    let need = buf_w.saturating_mul(crop_y0.saturating_add(ch));
    if buf.len() < need {
        return (Vec::new(), 0, 0);
    }
    let start = crop_y0 * buf_w;
    let len = buf_w * ch;
    (buf[start..start + len].to_vec(), buf_w, ch)
}

/// Captures the current visual sub-rectangle from an active morph canvas so mid-flight retargets
/// stay continuous with zero visual jump.
pub(super) fn capture_subrect_from_canvas(
    canvas: &[u32],
    canvas_w: usize,
    canvas_h: usize,
    canvas_origin: (i32, i32),
    rect: FormRect,
) -> (Vec<u32>, usize, usize) {
    if canvas_w == 0 || canvas_h == 0 || canvas.len() < canvas_w.saturating_mul(canvas_h) {
        return (Vec::new(), 0, 0);
    }
    let x0 = (rect.x.floor() as i32 - canvas_origin.0).clamp(0, canvas_w as i32) as usize;
    let y0 = (rect.y.floor() as i32 - canvas_origin.1).clamp(0, canvas_h as i32) as usize;
    let x1 = ((rect.x + rect.w).ceil() as i32 - canvas_origin.0).clamp(0, canvas_w as i32) as usize;
    let y1 = ((rect.y + rect.h).ceil() as i32 - canvas_origin.1).clamp(0, canvas_h as i32) as usize;
    if x1 <= x0 || y1 <= y0 {
        return (Vec::new(), 0, 0);
    }
    let w = x1 - x0;
    let h = y1 - y0;
    let mut out = vec![0u32; w * h];
    for row in 0..h {
        let src_start = (y0 + row) * canvas_w + x0;
        let dst_start = row * w;
        out[dst_start..dst_start + w].copy_from_slice(&canvas[src_start..src_start + w]);
    }
    (out, w, h)
}

pub(super) struct MorphCompositeArgs<'a> {
    pub canvas_origin: (i32, i32),
    pub canvas_size: (usize, usize),
    pub from_form: WindowForm,
    pub to_form: WindowForm,
    pub from_rect: FormRect,
    pub to_rect: FormRect,
    pub t: f32,
    pub bass: f32,
    pub glow_pad: i32,
    pub from_pixels: &'a [u32],
    pub from_size: (usize, usize),
    pub from_is_edge: bool,
    pub to_pixels: &'a [u32],
    pub to_size: (usize, usize),
    pub to_is_edge: bool,
    pub stop_a: (u8, u8, u8),
    pub stop_b: (u8, u8, u8),
    pub stop_c: (u8, u8, u8),
    pub scale_f: f32,
}

#[inline]
fn sample_premul_bilinear(buf: &[u32], bw: usize, bh: usize, fx: f32, fy: f32) -> [f32; 4] {
    if bw == 0 || bh == 0 || buf.len() < bw * bh {
        return [0.0; 4];
    }
    if fx < -0.5 || fy < -0.5 || fx > (bw as f32) - 0.5 || fy > (bh as f32) - 0.5 {
        return [0.0; 4];
    }
    let x = fx.clamp(0.0, (bw - 1) as f32);
    let y = fy.clamp(0.0, (bh - 1) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(bw - 1);
    let y1 = (y0 + 1).min(bh - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let itx = 1.0 - tx;
    let ity = 1.0 - ty;

    let w00 = itx * ity;
    let w10 = tx * ity;
    let w01 = itx * ty;
    let w11 = tx * ty;

    let p00 = buf[y0 * bw + x0];
    let p10 = buf[y0 * bw + x1];
    let p01 = buf[y1 * bw + x0];
    let p11 = buf[y1 * bw + x1];

    let ch = |p: u32, s: u32| ((p >> s) & 0xFF) as f32;
    [
        ch(p00, 16) * w00 + ch(p10, 16) * w10 + ch(p01, 16) * w01 + ch(p11, 16) * w11,
        ch(p00, 8) * w00 + ch(p10, 8) * w10 + ch(p01, 8) * w01 + ch(p11, 8) * w11,
        ch(p00, 0) * w00 + ch(p10, 0) * w10 + ch(p01, 0) * w01 + ch(p11, 0) * w11,
        ch(p00, 24) * w00 + ch(p10, 24) * w10 + ch(p01, 24) * w01 + ch(p11, 24) * w11,
    ]
}

#[inline]
fn sample_layer_for_morph(
    buf: &[u32],
    size: (usize, usize),
    is_edge: bool,
    uv: (f32, f32),
    dst_h: f32,
) -> [f32; 4] {
    let (bw, bh) = size;
    if bw == 0 || bh == 0 {
        return [0.0; 4];
    }
    let fx = uv.0 * (bw as f32) - 0.5;
    let fy = if is_edge {
        let natural_h = bh as f32;
        let max_stretch_h = natural_h * 1.65;
        let eff_h = dst_h.min(max_stretch_h).max(1.0);
        let dist_from_bottom = (1.0 - uv.1) * dst_h;
        if dist_from_bottom > eff_h {
            return [0.0; 4];
        }
        let v_edge = 1.0 - dist_from_bottom / eff_h;
        v_edge * natural_h - 0.5
    } else {
        uv.1 * (bh as f32) - 0.5
    };
    sample_premul_bilinear(buf, bw, bh, fx, fy)
}

/// Evaluates an iridescent 3-stop cyclic palette gradient rotated by phase `phase`.
#[inline]
fn iridescent_color(
    a: (u8, u8, u8),
    b: (u8, u8, u8),
    c: (u8, u8, u8),
    angle: f32,
    phase: f32,
) -> (f32, f32, f32) {
    let p = ((angle + phase).rem_euclid(TAU)) / TAU;
    let seg = p * 3.0;
    let (c0, c1, f) = if seg < 1.0 {
        (a, b, seg)
    } else if seg < 2.0 {
        (b, c, seg - 1.0)
    } else {
        (c, a, seg - 2.0)
    };
    (
        lerp(c0.0 as f32, c1.0 as f32, f),
        lerp(c0.1 as f32, c1.1 as f32, f),
        lerp(c0.2 as f32, c1.2 as f32, f),
    )
}

#[inline]
fn pack_premul_clamped(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let ia = a.round().clamp(0.0, 255.0) as u32;
    if ia == 0 {
        return 0;
    }
    let max_c = ia as f32;
    let ir = r.round().clamp(0.0, max_c) as u32;
    let ig = g.round().clamp(0.0, max_c) as u32;
    let ib = b.round().clamp(0.0, max_c) as u32;
    (ia << 24) | (ir << 16) | (ig << 8) | ib
}

fn bounds_to_canvas(
    bounds: (f32, f32, f32, f32),
    origin: (i32, i32),
    canvas_size: (usize, usize),
) -> (usize, usize, usize, usize) {
    let (cw, ch) = canvas_size;
    let x0 = (bounds.0.floor() as i32 - origin.0).clamp(0, cw as i32) as usize;
    let y0 = (bounds.1.floor() as i32 - origin.1).clamp(0, ch as i32) as usize;
    let x1 = (bounds.2.ceil() as i32 - origin.0).clamp(0, cw as i32) as usize;
    let y1 = (bounds.3.ceil() as i32 - origin.1).clamp(0, ch as i32) as usize;
    (x0, y0, x1, y1)
}

/// Clears `prev_dirty`, renders the multi-body liquid-glass morph with metaball `smin`, optical
/// border refraction, chromatic prism dispersion, diagonal obsidian sheen, iridescent Fresnel rim,
/// directional liquid-iris content reveal, and shockwave rings.
pub(super) fn composite_morph_frame(
    canvas: &mut [u32],
    prev_dirty: &mut Option<(usize, usize, usize, usize)>,
    args: &MorphCompositeArgs<'_>,
) -> (usize, usize, usize, usize) {
    let (cw, ch) = args.canvas_size;
    if cw == 0 || ch == 0 || canvas.len() < cw.saturating_mul(ch) {
        return (0, 0, 0, 0);
    }

    if let Some((px0, py0, px1, py1)) = *prev_dirty {
        let ex0 = px0.min(cw);
        let ex1 = px1.min(cw);
        let ey0 = py0.min(ch);
        let ey1 = py1.min(ch);
        if ex1 > ex0 {
            for y in ey0..ey1 {
                let row = y * cw;
                canvas[row + ex0..row + ex1].fill(0);
            }
        }
    }

    let t = clamp01(args.t);
    let bass = args.bass.clamp(0.0, 1.0);
    let sc = args.scale_f.max(0.75);
    let scene = sample_morph_scene(
        args.from_form,
        args.to_form,
        args.from_rect,
        args.to_rect,
        t,
        bass,
    );

    let pad = args.glow_pad.max(8) as f32;
    let cur_dirty = bounds_to_canvas(scene.tight_bounds(pad), args.canvas_origin, (cw, ch));
    let (x0, y0, x1, y1) = cur_dirty;
    if x1 <= x0 || y1 <= y0 {
        let upload = prev_dirty.unwrap_or((0, 0, 0, 0));
        *prev_dirty = None;
        return upload;
    }

    let body_a = scene.body_a;
    let halo_w = (20.0 * sc).min(pad);
    let lens_w = 18.0 * sc;
    let rim_w = 2.0 * sc;
    let inv_w = 1.0 / body_a.w.max(1.0);
    let inv_h = 1.0 / body_a.h.max(1.0);
    let a_cx = body_a.cx();
    let a_cy = body_a.cy();
    let ox = args.canvas_origin.0 as f32;
    let oy = args.canvas_origin.1 as f32;
    let bass_boost = 1.0 + bass * 0.55;
    let irid_phase = t * 5.2 + bass * 0.8;

    // Max distance used by the liquid-iris wipe.
    let iris_span = if scene.iris_horizontal {
        (body_a.w * 0.54).max(40.0)
    } else {
        (body_a.w * body_a.w + body_a.h * body_a.h).sqrt() * 0.56
    };
    let iris_feather = (0.14 * iris_span).max(16.0 * sc);
    let iris_pos = scene.iris_t * (iris_span + iris_feather * 2.0) - iris_feather;

    let fast_deep_ok = scene.body_b.is_none() && scene.splash_wave.is_none() && scene.settle_ring.is_none();
    let deep_pad = lens_w + 2.0;

    for y in y0..y1 {
        let sy = oy + y as f32 + 0.5;
        let v = ((sy - body_a.y) * inv_h).clamp(0.0, 1.0);
        let row_off = y * cw;
        let dy_a = sy - a_cy;
        let dy_iris = sy - scene.iris_origin.1;
        let y_deep = fast_deep_ok
            && sy > body_a.y + body_a.r.max(deep_pad)
            && sy < body_a.y + body_a.h - body_a.r.max(deep_pad);

        for x in x0..x1 {
            let sx = ox + x as f32 + 0.5;
            let u = ((sx - body_a.x) * inv_w).clamp(0.0, 1.0);
            let dx_a = sx - a_cx;

            let (d, is_deep) = if y_deep && sx > body_a.x + body_a.r.max(deep_pad) && sx < body_a.x + body_a.w - body_a.r.max(deep_pad) {
                (-deep_pad - 2.0, true)
            } else {
                (scene.eval_sdf(sx, sy, sc), false)
            };

            let mut pr = 0.0f32;
            let mut pg = 0.0f32;
            let mut pb = 0.0f32;
            let mut pa = 0.0f32;

            // 1. Expanding concentric settle ring outside or over the silhouette.
            let mut ring_a = 0.0f32;
            let mut ring_col = (0.0f32, 0.0f32, 0.0f32);
            if let Some((rcx, rcy, rrad, ralpha)) = scene.settle_ring {
                if ralpha > 0.008 {
                    let rdist = ((sx - rcx) * (sx - rcx) + (sy - rcy) * (sy - rcy)).sqrt();
                    let band = (rdist - rrad).abs();
                    let rw = 6.5 * sc;
                    if band < rw {
                        let f = 1.0 - band / rw;
                        ring_a = f * f * ralpha;
                        ring_col = iridescent_color(
                            args.stop_a,
                            args.stop_b,
                            args.stop_c,
                            (sy - rcy).atan2(sx - rcx),
                            irid_phase * 1.35,
                        );
                    }
                }
            }

            if d > halo_w && ring_a <= 0.004 {
                continue;
            }

            let cov = if is_deep { 1.0 } else { (0.5 - d).clamp(0.0, 1.0) };
            let angle = dy_a.atan2(dx_a);
            let (ir, ig, ib) = iridescent_color(
                args.stop_a,
                args.stop_b,
                args.stop_c,
                angle,
                irid_phase,
            );

            if cov > 0.002 {
                // 2. Optical glass refraction + subtle chromatic RGB dispersion in the border lens.
                let (mut uv_from, mut uv_to) = ((u, v), (u, v));
                let mut chroma_px = 0.0f32;
                let mut nx = 0.0f32;
                let mut ny = 0.0f32;
                if !is_deep && scene.bell > 0.02 && d > -lens_w {
                    let eps = 1.5 * sc;
                    let gx = scene.eval_sdf(sx + eps, sy, sc) - d;
                    let gy = scene.eval_sdf(sx, sy + eps, sc) - d;
                    let glen = (gx * gx + gy * gy).sqrt().max(1e-4);
                    nx = gx / glen;
                    ny = gy / glen;
                    let fresnel = (1.0 - (-d / lens_w).clamp(0.0, 1.0)).powi(2) * scene.bell;
                    let bend = fresnel * 6.5 * sc * bass_boost.min(1.3);
                    let du = -nx * bend * inv_w;
                    let dv = -ny * bend * inv_h;
                    uv_from = ((u + du).clamp(0.0, 1.0), (v + dv).clamp(0.0, 1.0));
                    uv_to = ((u + du * 0.7).clamp(0.0, 1.0), (v + dv * 0.7).clamp(0.0, 1.0));
                    chroma_px = fresnel * 2.6 * sc * bass_boost.min(1.35);
                }

                // 3. Liquid-iris reveal between outgoing snapshot and live incoming frame.
                let mix = if t <= 0.0 {
                    0.0
                } else if t >= 1.0 {
                    1.0
                } else {
                    let dist = if scene.iris_horizontal {
                        (sx - scene.iris_origin.0).abs()
                    } else {
                        let dx_i = sx - scene.iris_origin.0;
                        (dx_i * dx_i + dy_iris * dy_iris).sqrt()
                    };
                    1.0 - smoothstep(iris_pos - iris_feather, iris_pos + iris_feather, dist)
                };
                let inv_mix = 1.0 - mix;

                let sample_blended = |off: f32| -> [f32; 4] {
                    let ox_u = nx * off * inv_w;
                    let oy_v = ny * off * inv_h;
                    let pf = sample_layer_for_morph(
                        args.from_pixels,
                        args.from_size,
                        args.from_is_edge,
                        ((uv_from.0 + ox_u).clamp(0.0, 1.0), (uv_from.1 + oy_v).clamp(0.0, 1.0)),
                        body_a.h,
                    );
                    let pt = sample_layer_for_morph(
                        args.to_pixels,
                        args.to_size,
                        args.to_is_edge,
                        ((uv_to.0 + ox_u).clamp(0.0, 1.0), (uv_to.1 + oy_v).clamp(0.0, 1.0)),
                        body_a.h,
                    );
                    [
                        pf[0] * inv_mix + pt[0] * mix,
                        pf[1] * inv_mix + pt[1] * mix,
                        pf[2] * inv_mix + pt[2] * mix,
                        pf[3] * inv_mix + pt[3] * mix,
                    ]
                };

                let base = sample_blended(0.0);
                if chroma_px > 0.25 {
                    let cr = sample_blended(chroma_px)[0];
                    let cb = sample_blended(-chroma_px)[2];
                    pr = lerp(base[0], cr, 0.72) * cov;
                    pg = base[1] * cov;
                    pb = lerp(base[2], cb, 0.72) * cov;
                    pa = base[3] * cov;
                } else {
                    pr = base[0] * cov;
                    pg = base[1] * cov;
                    pb = base[2] * cov;
                    pa = base[3] * cov;
                }

                // Luminous liquid seam glow right along the iris transition edge.
                if scene.bell > 0.02 && t > 0.02 && t < 0.98 {
                    let seam_f = (4.0 * mix * inv_mix).clamp(0.0, 1.0);
                    let sa = seam_f * seam_f * 0.22 * scene.bell * bass_boost.min(1.25) * cov;
                    pr = (pr + ir * sa).min(255.0);
                    pg = (pg + ig * sa).min(255.0);
                    pb = (pb + ib * sa).min(255.0);
                    pa = (pa + sa * 120.0).min(255.0);

                    // Diagonal obsidian glass specular sheen gliding across the form.
                    let diag = u * 0.72 + v * 0.28;
                    let sh_d = (diag - scene.sheen_pos) / 0.14;
                    let sh = (-sh_d * sh_d).exp() * 0.24 * scene.bell * cov;
                    if sh > 0.004 {
                        pr = (pr + 255.0 * sh).min(255.0);
                        pg = (pg + 255.0 * sh).min(255.0);
                        pb = (pb + 255.0 * sh).min(255.0);
                        pa = (pa + sh * 145.0).min(255.0);
                    }

                    // Impact flare when mercury drop hits EdgeAura or ribbon coils into launch core.
                    if scene.impact_flare > 0.01 {
                        let f_a = scene.impact_flare * 0.24 * cov;
                        pr = (pr + lerp(ir, 255.0, 0.35) * f_a).min(255.0);
                        pg = (pg + lerp(ig, 255.0, 0.35) * f_a).min(255.0);
                        pb = (pb + lerp(ib, 255.0, 0.35) * f_a).min(255.0);
                        pa = (pa + f_a * 160.0).min(255.0);
                    }
                }
            }

            // 4. Outer iridescent liquid bloom & crisp rotating Fresnel rim border.
            if scene.bell > 0.005 {
                if d > 0.0 && d <= halo_w {
                    let fall = (1.0 - d / halo_w).clamp(0.0, 1.0);
                    let ha = (fall * fall * fall * 0.42 * scene.bell * bass_boost.min(1.3)).clamp(0.0, 0.9);
                    let inv_ha = 1.0 - ha;
                    pr = ir * ha + pr * inv_ha;
                    pg = ig * ha + pg * inv_ha;
                    pb = ib * ha + pb * inv_ha;
                    pa = ha * 255.0 + pa * inv_ha;
                } else if d > -rim_w - 1.2 && cov > 0.002 {
                    let edge_f = (1.0 - (-d / (rim_w + 1.2)).clamp(0.0, 1.0)).powi(2);
                    let ra = (0.88 * scene.bell * edge_f * cov * bass_boost.min(1.2)).clamp(0.0, 0.98);
                    let inv_ra = 1.0 - ra;
                    pr = lerp(ir, 255.0, 0.28) * ra + pr * inv_ra;
                    pg = lerp(ig, 255.0, 0.28) * ra + pg * inv_ra;
                    pb = lerp(ib, 255.0, 0.28) * ra + pb * inv_ra;
                    pa = (ra * 255.0 + pa * inv_ra).max(pa);
                }
            }

            // 5. Additive-over concentric settle ring highlight.
            if ring_a > 0.004 {
                let ra = ring_a.clamp(0.0, 0.85);
                let inv_ra = 1.0 - ra;
                pr = ring_col.0 * ra + pr * inv_ra;
                pg = ring_col.1 * ra + pg * inv_ra;
                pb = ring_col.2 * ra + pb * inv_ra;
                pa = (ra * 255.0 + pa * inv_ra).max(pa);
            }

            canvas[row_off + x] = pack_premul_clamped(pr, pg, pb, pa);
        }
    }

    let upload = match *prev_dirty {
        Some((px0, py0, px1, py1)) => (px0.min(x0), py0.min(y0), px1.max(x1), py1.max(y1)),
        None => cur_dirty,
    };
    *prev_dirty = Some(cur_dirty);
    upload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card_rect() -> FormRect {
        FormRect::from_i32(630, 720, 660, 250, 18.0)
    }

    fn island_rect() -> FormRect {
        FormRect::from_i32(826, 10, 268, 42, 20.0)
    }

    fn edge_rect() -> FormRect {
        FormRect::from_i32(0, 1002, 1920, 30, 0.0)
    }

    #[test]
    fn all_six_transitions_match_endpoints_and_stay_bounded() {
        let forms = [
            (WindowForm::Card, card_rect()),
            (WindowForm::DynamicIsland, island_rect()),
            (WindowForm::EdgeAura, edge_rect()),
        ];
        for (ff, fr) in forms {
            for (tf, tr) in forms {
                if ff == tf {
                    continue;
                }
                assert_eq!(sample_morph_rect(ff, tf, fr, tr, 0.0), fr);
                assert_eq!(sample_morph_rect(ff, tf, fr, tr, 1.0), tr);
                let dur = morph_duration(ff, tf);
                assert!((0.40..=0.70).contains(&dur));
                for i in 1..24 {
                    let t = i as f32 / 24.0;
                    let sc = sample_morph_scene(ff, tf, fr, tr, t, 0.8);
                    let s = sc.body_a;
                    assert!(s.x.is_finite() && s.y.is_finite() && s.w >= 1.0 && s.h >= 1.0);
                    assert!(s.r >= 0.0 && s.r <= s.w.min(s.h) * 0.5);
                }
            }
        }
    }

    #[test]
    fn liquid_drop_splash_and_metaball_phases_activate() {
        let island = island_rect();
        let edge = edge_rect();
        let card = card_rect();

        // Island -> EdgeAura: mercury drop with trailing bead mid-fall, then shockwave splash on impact.
        let fall = sample_morph_scene(WindowForm::DynamicIsland, WindowForm::EdgeAura, island, edge, 0.28, 0.6);
        assert!(fall.body_b.is_some() && fall.metaball_k > 10.0);
        assert!(fall.splash_wave.is_none());
        let splash = sample_morph_scene(WindowForm::DynamicIsland, WindowForm::EdgeAura, island, edge, 0.62, 0.6);
        assert!(splash.splash_wave.is_some());
        assert!(splash.iris_horizontal);

        // Card -> Island: curved arc (not a straight center line) + trailing metaball bead.
        let mid = sample_morph_scene(WindowForm::Card, WindowForm::DynamicIsland, card, island, 0.45, 0.5);
        assert!(mid.body_b.is_some() && mid.metaball_k > 15.0);
        let straight_cx = lerp(card.cx(), island.cx(), 0.45);
        assert!((mid.body_a.cx() - straight_cx).abs() > 15.0);
    }

    #[test]
    fn union_bounds_enclose_arc_and_oversized_guard() {
        let u = compute_morph_union_for_pair(
            WindowForm::Card,
            WindowForm::DynamicIsland,
            card_rect(),
            island_rect(),
            28,
        );
        assert!(u.is_some());
        let (lx, ly, lw, lh) = u.unwrap_or((0, 0, 0, 0));
        assert!(lx <= 630 - 28);
        assert!(ly <= 10 - 28);
        assert!(lx + lw >= 630 + 660 + 28);
        assert!(ly + lh >= 720 + 250 + 28);

        let huge_a = FormRect::from_i32(0, 0, 3840, 2160, 0.0);
        let huge_b = FormRect::from_i32(3840, 0, 1920, 1080, 0.0);
        assert!(compute_morph_union_for_pair(
            WindowForm::Card,
            WindowForm::EdgeAura,
            huge_a,
            huge_b,
            28
        )
        .is_none());
    }

    #[test]
    fn composite_preserves_premul_invariant_and_clears_prev_dirty() {
        let cw = 260;
        let ch = 180;
        let mut canvas = vec![0u32; cw * ch];
        let from_rect = FormRect::from_i32(40, 16, 60, 28, 12.0);
        let to_rect = FormRect::from_i32(10, 136, 220, 22, 0.0);
        let from_px = vec![0xFF40_80C0u32; 60 * 28];
        let to_px = vec![0x8020_6070u32; 220 * 22];
        let mut prev_dirty = None;

        for t in [0.0f32, 0.25, 0.5, 0.72, 1.0] {
            let args = MorphCompositeArgs {
                canvas_origin: (0, 0),
                canvas_size: (cw, ch),
                from_form: WindowForm::DynamicIsland,
                to_form: WindowForm::EdgeAura,
                from_rect,
                to_rect,
                t,
                bass: 0.9,
                glow_pad: 24,
                from_pixels: &from_px,
                from_size: (60, 28),
                from_is_edge: false,
                to_pixels: &to_px,
                to_size: (220, 22),
                to_is_edge: true,
                stop_a: (90, 200, 255),
                stop_b: (120, 245, 210),
                stop_c: (190, 120, 255),
                scale_f: 1.0,
            };
            let dirty = composite_morph_frame(&mut canvas, &mut prev_dirty, &args);
            assert!(dirty.2 > dirty.0 && dirty.3 > dirty.1);
            for &px in &canvas {
                let a = (px >> 24) & 0xFF;
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                assert!(r <= a && g <= a && b <= a, "non-premul px={px:#010x} at t={t}");
            }
        }
        // Top-left droplet origin from t=0.0 must be completely cleared once settled on EdgeAura.
        assert_eq!(canvas[24 * cw + 55], 0);
    }

    #[test]
    fn mid_flight_capture_and_degenerate_inputs_do_not_panic() {
        let canvas = vec![0xFF11_2233u32; 100 * 80];
        let (cap, w, h) = capture_subrect_from_canvas(
            &canvas,
            100,
            80,
            (10, 20),
            FormRect::from_i32(25, 30, 40, 20, 8.0),
        );
        assert_eq!((w, h, cap.len()), (40, 20, 800));
        assert_eq!(cap[0], 0xFF11_2233);

        let (empty, ew, eh) = capture_from_pixels(&[], 0, 0, 0, 10);
        assert!(empty.is_empty() && ew == 0 && eh == 0);

        let mut tiny = Vec::new();
        let mut prev = None;
        let args = MorphCompositeArgs {
            canvas_origin: (0, 0),
            canvas_size: (0, 0),
            from_form: WindowForm::Card,
            to_form: WindowForm::DynamicIsland,
            from_rect: card_rect(),
            to_rect: island_rect(),
            t: 0.5,
            bass: 0.0,
            glow_pad: 24,
            from_pixels: &[],
            from_size: (0, 0),
            from_is_edge: false,
            to_pixels: &[],
            to_size: (0, 0),
            to_is_edge: false,
            stop_a: (255, 255, 255),
            stop_b: (150, 220, 255),
            stop_c: (100, 100, 255),
            scale_f: 1.0,
        };
        assert_eq!(composite_morph_frame(&mut tiny, &mut prev, &args), (0, 0, 0, 0));
    }
}
