use crate::dsp::NUM_BANDS;
use crate::render::{add_px, add_px_q8, blend_px, blend_px_q8, pack_px, sd_round_rect, FxState, VizAiFx};
use crate::scene_pack::SceneReactivity;
use crate::theme::{lerp_rgb, shade_color, CustomColors, Palette, PaletteKind};
use std::f32::consts::{PI, TAU};

pub struct SceneDrawCtx<'a> {
    pub bands: &'a [f32; NUM_BANDS],
    #[allow(dead_code)]
    pub stereo: &'a [(f32, f32)],
    pub bass: f32,
    pub phase: f32,
    pub palette: PaletteKind,
    pub custom_colors: CustomColors,
    pub pal: Palette,
    pub scale_f: f32,
    pub timeline_reserve: f32,
    pub ai: VizAiFx,
    pub reactivity: SceneReactivity,
    pub fx: &'a FxState,
    pub edge_intensity: f32,
}

/// Returns the clickable bounding box `(left, top, right, bottom)` for the minimal progress/seek bar.
pub fn progress_bar_rect(w: i32, h: i32, dpi: i32) -> (i32, i32, i32, i32) {
    let s = |v: i32| (v * dpi + 48) / 96;
    let pad_x = s(22);
    let bar_h = s(14).max(12);
    let bottom = h - s(10);
    let top = (bottom - bar_h).max(0);
    (pad_x, top, (w - pad_x).max(pad_x + 20), bottom)
}

pub fn edge_aura_progress_rect(w: i32, h: i32, dpi: i32) -> (i32, i32, i32, i32) {
    let s = |v: i32| (v * dpi + 48) / 96;
    let pad_x = s(24);
    let bar_h = s(14).max(12);
    let bottom = h - s(2);
    let top = (bottom - bar_h).max(0);
    (pad_x, top, (w - pad_x).max(pad_x + 20), bottom)
}

pub fn edge_aura_seek_ms(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dpi: i32,
    duration_ms: u64,
) -> Option<u64> {
    if duration_ms == 0 {
        return None;
    }
    let (l, t, r, b) = edge_aura_progress_rect(w, h, dpi);
    if x < l || x > r || y < t || y > b {
        return None;
    }
    let frac = ((x - l) as f64 / (r - l).max(1) as f64).clamp(0.0, 1.0);
    Some((frac * duration_ms as f64).round() as u64)
}

pub fn timeline_seek_ms(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dpi: i32,
    duration_ms: u64,
) -> Option<u64> {
    if duration_ms == 0 {
        return None;
    }
    let (l, t, r, b) = progress_bar_rect(w, h, dpi);
    if x < l || x > r || y < t || y > b {
        return None;
    }
    let frac = ((x - l) as f64 / (r - l).max(1) as f64).clamp(0.0, 1.0);
    Some((frac * duration_ms as f64).round() as u64)
}

fn draw_line_aa(
    buf: &mut [u32],
    dims: (usize, usize),
    a: (f32, f32),
    b: (f32, f32),
    col: (u8, u8, u8),
    alpha: f32,
    additive: bool,
) {
    let (w, h) = dims;
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    let inv = 1.0 / steps as f32;
    for i in 0..=steps {
        let t = i as f32 * inv;
        let x = (a.0 + dx * t).round() as i32;
        let y = (a.1 + dy * t).round() as i32;
        if additive {
            add_px(buf, w, h, x, y, col, alpha);
        } else {
            blend_px(buf, w, h, x, y, col, alpha);
        }
    }
}

struct CircleOutline {
    center: (f32, f32),
    r: f32,
    thick: f32,
    col: (u8, u8, u8),
    alpha: f32,
    additive: bool,
    premul: bool,
}

fn draw_circle_outline_aa(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: CircleOutline,
) {
    draw_circle_outline_aa_ex(buf, dims, spec);
}

fn draw_circle_outline_aa_ex(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: CircleOutline,
) {
    let CircleOutline { center, r, thick, col, alpha, additive, premul } = spec;
    let (w, h) = dims;
    let (cx, cy) = center;
    let r_out = r + thick + 1.0;
    let r_in = (r - thick - 1.0).max(0.0);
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
        let mut shade = |x: i32| {
            let dx = x as f32 + 0.5 - cx;
            let d = ((dx * dx + dy2).sqrt() - r).abs();
            if d < thick + 0.8 {
                let cov = (thick + 0.8 - d).clamp(0.0, 1.0) * alpha;
                if premul {
                    blend_premul_px(buf, w, h, x, y, col, cov);
                } else if additive {
                    add_px(buf, w, h, x, y, col, cov);
                } else {
                    blend_px(buf, w, h, x, y, col, cov);
                }
            }
        };
        if dy2 < r_in2 {
            let x_in = (r_in2 - dy2).sqrt();
            let lx1 = (cx - x_in).ceil().min(w as f32 - 1.0) as i32;
            let rx0 = (cx + x_in).floor().max(0.0) as i32;
            for x in lx0..=lx1 {
                shade(x);
            }
            for x in rx0..=rx1 {
                shade(x);
            }
        } else {
            for x in lx0..=rx1 {
                shade(x);
            }
        }
    }
}

#[inline]
fn fast_atan2_norm(y: f32, x: f32) -> f32 {
    // Returns angle in [0, 1) representing [0, TAU); max error < 0.0008 turns (~0.3 deg)
    let ax = x.abs();
    let ay = y.abs();
    let mn = ax.min(ay);
    let mx = ax.max(ay).max(1e-7);
    let a = mn / mx;
    let s = a * a;
    let mut r = ((-0.046_496_474 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    if ay > ax {
        r = 1.570_796_4 - r;
    }
    if x < 0.0 {
        r = std::f32::consts::PI - r;
    }
    if y < 0.0 {
        r = TAU - r;
    }
    (r * (1.0 / TAU)).rem_euclid(1.0)
}

/// Liquid-metal ferrofluid core with true polar-gradient normals, dual studio rim lighting,
/// tethered orbiting droplets, and flanking magnetic field arcs.
pub fn draw_ferrofluid(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let wf = w as f32;
    let hf = h as f32;
    let avail_h = (hf - ctx.timeline_reserve).max(60.0);
    let compact = avail_h < 140.0 * ctx.scale_f;
    let cx = wf * 0.5;
    let cy = avail_h * if compact { 0.57 } else { 0.54 };
    let min_dim = wf.min(avail_h);

    let sub_boost = ctx.bass * 0.22 + ctx.ai.drop * 0.14;
    let kick_boost = ctx.ai.kick_pulse * 0.18 * ctx.reactivity.kick_scale;
    let snare_rip = ctx.ai.snare_ripple * ctx.reactivity.snare_ripple;
    let base_r = min_dim * (0.215 + sub_boost * 0.18 + kick_boost * 0.16);
    let max_r = (base_r * 1.92).max(20.0);
    let max_r2 = max_r * max_r;

    let t = ctx.phase;
    let lobe_amp = 0.12 + ctx.bass * 0.11 + snare_rip * 0.14 + ctx.ai.drop * 0.09;
    let spikes = 0.045 + ctx.ai.hihat_roll * 0.10 * ctx.reactivity.hihat_spark;
    let shift = ctx.ai.chord_shift * 0.35 * ctx.reactivity.chord_hue_shift;

    // 256-entry polar radius LUT + derivative LUT + sin LUT (zero transcendentals in pixel loop)
    const LUT_N: usize = 256;
    let mut r_lut = [base_r; LUT_N];
    let mut dr_lut = [0.0f32; LUT_N];
    let mut sin_lut = [0.0f32; LUT_N];
    for i in 0..LUT_N {
        let ang = (i as f32 / LUT_N as f32) * TAU;
        sin_lut[i] = ang.sin() * 0.5 + 0.5;
        let fidx = (i as f32 / LUT_N as f32) * (NUM_BANDS - 1) as f32;
        let b0 = fidx.floor() as usize;
        let b1 = (b0 + 1).min(NUM_BANDS - 1);
        let bfrac = fidx - b0 as f32;
        let band_v = ctx.bands[b0] * (1.0 - bfrac) + ctx.bands[b1] * bfrac;
        let wave = (ang * 3.0 + t * 1.35).sin() * 0.42
            + (ang * 5.0 - t * 2.05).cos() * 0.30
            + (ang * 8.0 + t * 3.4).sin() * (0.20 + snare_rip * 0.28);
        let fine = (ang * 14.0 - t * 4.8).sin() * spikes;
        r_lut[i] = base_r * (1.0 + wave * lobe_amp + band_v * 0.20 + fine);
    }
    let inv_2dtheta = LUT_N as f32 / (2.0 * TAU);
    for i in 0..LUT_N {
        let prev = r_lut[(i + LUT_N - 1) & (LUT_N - 1)];
        let next = r_lut[(i + 1) & (LUT_N - 1)];
        dr_lut[i] = (next - prev) * inv_2dtheta;
    }

    let c_a = ctx.palette.sample_base_color(
        ctx.custom_colors,
        (0.12 + shift.sin() * 0.14).rem_euclid(1.0),
        t,
    );
    let c_b = ctx.palette.sample_base_color(
        ctx.custom_colors,
        (0.52 + shift.cos() * 0.14).rem_euclid(1.0),
        t,
    );
    let c_c = ctx.palette.sample_base_color(
        ctx.custom_colors,
        (0.86 + shift.sin() * 0.12).rem_euclid(1.0),
        t,
    );
    let dark_core = lerp_rgb((6, 8, 13), c_a, 0.14);
    let (dc_r, dc_g, dc_b) = (dark_core.0 as f32, dark_core.1 as f32, dark_core.2 as f32);
    let (ca_r, ca_g, ca_b) = (c_a.0 as f32, c_a.1 as f32, c_a.2 as f32);
    let (cb_r, cb_g, cb_b) = (c_b.0 as f32, c_b.1 as f32, c_b.2 as f32);
    let (cc_r, cc_g, cc_b) = (c_c.0 as f32, c_c.1 as f32, c_c.2 as f32);

    // Wide-window flanking magnetic field wave arcs so wide frames feel balanced
    if wf > avail_h * 1.45 {
        let side_pad = wf * 0.05;
        let arc_span = ((cx - base_r * 1.15) - side_pad).max(16.0);
        for side in [-1.0f32, 1.0f32] {
            for layer in 0..3usize {
                let ly = (layer as f32 - 1.0) * 14.0 * ctx.scale_f;
                let col = if layer == 1 { c_b } else { c_a };
                let la = (if layer == 1 { 0.34 } else { 0.17 }) * (0.65 + ctx.bass * 0.5);
                let mut prev_pt = None;
                let segs = 28usize;
                for s in 0..=segs {
                    let u = s as f32 / segs as f32;
                    let x = cx + side * (base_r * 1.08 + u * arc_span);
                    let su = (u * PI).sin().max(0.0);
                    let env = (1.0 - u) * su.sqrt();
                    let bi = ((u * (NUM_BANDS - 1) as f32) as usize).min(NUM_BANDS - 1);
                    let wave = (u * 8.0 - t * (2.6 + layer as f32 * 0.4)).sin()
                        * (ctx.bands[bi] * 24.0 + ctx.bass * 10.0)
                        * env
                        * ctx.scale_f;
                    let y = cy + ly * env + wave;
                    let cur = (x, y);
                    if let Some(p0) = prev_pt {
                        draw_line_aa(buf, (w, h), p0, cur, col, la * env.max(0.2), true);
                    }
                    prev_pt = Some(cur);
                }
            }
        }
    }

    // Soft outer magnetic induction rings
    for i in 0..2 {
        let rr = base_r * (1.28 + i as f32 * 0.28)
            + ctx.ai.kick_pulse * (8.0 + i as f32 * 6.0) * ctx.scale_f;
        let col = if i == 0 { c_b } else { c_c };
        draw_circle_outline_aa(
            buf,
            (w, h),
            CircleOutline {
                center: (cx, cy),
                r: rr,
                thick: 0.75 * ctx.scale_f,
                col,
                alpha: (0.11 - i as f32 * 0.04 + ctx.ai.drop * 0.08).max(0.03),
                additive: true,
                premul: false,
            },
        );
    }

    // Smooth liquid-metal core shading (row-clipped, zero per-pixel powf/atan2/sin)
    let y0 = ((cy - max_r).floor() as i32).max(0) as usize;
    let y1 = ((cy + max_r).ceil() as i32).min(h as i32 - 1).max(0) as usize;
    let halo_w = 22.0 * ctx.scale_f;
    let inv_halo = 1.0 / halo_w.max(1.0);
    let halo_strength = 0.30 + ctx.bass * 0.22 + ctx.ai.drop_flash * 0.22;
    let ripple_phase = (t * 3.2 / TAU).rem_euclid(1.0) * LUT_N as f32;
    let ripple_freq = 10.0 / TAU * LUT_N as f32;

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        let dy2 = dy * dy;
        if dy2 >= max_r2 {
            continue;
        }
        let span = (max_r2 - dy2).sqrt();
        let x0 = ((cx - span).floor() as i32).max(0) as usize;
        let x1 = ((cx + span).ceil() as i32).min(w as i32 - 1).max(0) as usize;
        let mut x = x0;
        while x <= x1 {
            let dx = x as f32 + 0.5 - cx;
            let dist2 = dx * dx + dy2;
            if dist2 >= max_r2 {
                x += 1;
                continue;
            }
            let dist = dist2.sqrt();
            let ang_u = fast_atan2_norm(dy, dx);
            let fi = ang_u * LUT_N as f32;
            let fi_fl = fi.floor();
            let i0 = fi_fl as usize & (LUT_N - 1);
            let i1 = (i0 + 1) & (LUT_N - 1);
            let frac = fi - fi_fl;
            let surf_r = r_lut[i0] + (r_lut[i1] - r_lut[i0]) * frac;
            let dr = dr_lut[i0] + (dr_lut[i1] - dr_lut[i0]) * frac;
            let sd = dist - surf_r;

            if sd < 0.9 {
                let inv_dist = 1.0 / dist.max(0.001);
                let norm_r = (dist / surf_r.max(1.0)).clamp(0.0, 1.0);
                let ca = dx * inv_dist;
                let sa = dy * inv_dist;
                let tx = ca * dr - sa * surf_r;
                let ty = sa * dr + ca * surf_r;
                let inv_tlen = 1.0 / (tx * tx + ty * ty).sqrt().max(0.001);
                let cnx = ty * inv_tlen;
                let cny = -tx * inv_tlen;
                let rim_slope = norm_r * norm_r.sqrt();
                let sc = 0.25 + 0.75 * norm_r;
                let nx = (ca * (1.0 - rim_slope * 0.45) + cnx * rim_slope * 0.95) * sc;
                let ny = (sa * (1.0 - rim_slope * 0.45) + cny * rim_slope * 0.95) * sc;
                let nz = (1.0 - (nx * nx + ny * ny).min(0.98)).sqrt();

                let key = (nx * -0.48 + ny * -0.62 + nz * 0.62).max(0.0);
                let fill = (nx * 0.62 + ny * 0.54 + nz * 0.56).max(0.0);
                let sk = (nx * -0.32 + ny * -0.40 + nz * 0.86).max(0.0);
                let sk2 = sk * sk;
                let sk4 = sk2 * sk2;
                let sk8 = sk4 * sk4;
                let sk16 = sk8 * sk8;
                let spec_key = sk16 * sk8 * sk4;
                let sr_v = (nx * 0.52 + ny * 0.48 + nz * 0.70).max(0.0);
                let sr2 = sr_v * sr_v;
                let sr4 = sr2 * sr2;
                let spec_rim = sr4 * sr4 * sr4 * sr2;
                let omnz = 1.0 - nz;
                let fresnel = omnz * omnz;
                let rip_idx = ((norm_r * ripple_freq - ripple_phase) as i32) & (LUT_N as i32 - 1);
                let ripple = sin_lut[rip_idx as usize];

                let rm_t = (ang_u + 0.12).rem_euclid(1.0);
                let rm_r = cb_r + (cc_r - cb_r) * rm_t;
                let rm_g = cb_g + (cc_g - cb_g) * rm_t;
                let rm_b = cb_b + (cc_b - cb_b) * rm_t;

                let k1 = ripple * 0.16 * norm_r;
                let mut r = dc_r + (ca_r - dc_r) * k1;
                let mut g = dc_g + (ca_g - dc_g) * k1;
                let mut b = dc_b + (ca_b - dc_b) * k1;

                let k2 = (fresnel * 0.95 + key * 0.22).clamp(0.0, 1.0);
                r += (rm_r - r) * k2;
                g += (rm_g - g) * k2;
                b += (rm_b - b) * k2;

                let k3 = fill * 0.26 * norm_r;
                r += (cc_r - r) * k3;
                g += (cc_g - g) * k3;
                b += (cc_b - b) * k3;

                let k4 = (spec_key * 0.95 + spec_rim * 0.42).clamp(0.0, 1.0);
                r += (255.0 - r) * k4;
                g += (255.0 - g) * k4;
                b += (255.0 - b) * k4;

                let col = (
                    r.clamp(0.0, 255.0) as u8,
                    g.clamp(0.0, 255.0) as u8,
                    b.clamp(0.0, 255.0) as u8,
                );
                if sd < -3.0 && x < x1 {
                    let px = pack_px(col.0, col.1, col.2);
                    let row = y * w;
                    buf[row + x] = px;
                    buf[row + x + 1] = px;
                    x += 2;
                    continue;
                }
                let cov_q8 = ((0.9 - sd).clamp(0.0, 1.0) * 256.0) as u32;
                blend_px_q8(buf, w, h, x as i32, y as i32, col, cov_q8);
            } else if sd < halo_w {
                let hu = 1.0 - sd * inv_halo;
                let halo_q8 = (hu * hu * hu * halo_strength * 256.0) as u32;
                if halo_q8 > 0 {
                    let glow_col = (
                        (ca_r + (cc_r - ca_r) * ang_u) as u8,
                        (ca_g + (cc_g - ca_g) * ang_u) as u8,
                        (ca_b + (cc_b - ca_b) * ang_u) as u8,
                    );
                    add_px_q8(buf, w, h, x as i32, y as i32, glow_col, halo_q8);
                }
            }
            x += 1;
        }
    }

    // Tethered liquid satellites linked to the main ferro core by subtle glowing filaments
    let drop_n = 6usize;
    for i in 0..drop_n {
        let fi = i as f32 / drop_n as f32;
        let ang = fi * TAU + t * (0.72 + (i % 3) as f32 * 0.28);
        let orbit = base_r * (1.30 + 0.14 * (t * 1.6 + fi * 9.0).sin())
            + ctx.ai.hihat_roll * 14.0 * ctx.scale_f * ctx.reactivity.hihat_spark;
        let (sa, ca) = ang.sin_cos();
        let px = cx + ca * orbit;
        let py = cy + sa * orbit;
        let anchor_x = cx + ca * (base_r * 0.92);
        let anchor_y = cy + sa * (base_r * 0.92);
        let col = ctx.palette.sample_base_color(ctx.custom_colors, fi, t);
        draw_line_aa(
            buf,
            (w, h),
            (anchor_x, anchor_y),
            (px, py),
            col,
            (0.18 + ctx.bass * 0.25 + ctx.ai.drop * 0.18).clamp(0.08, 0.55),
            true,
        );
        let dr = (3.0 + ctx.bands[(i * 6) % NUM_BANDS] * 4.5 + ctx.ai.drop * 1.6) * ctx.scale_f;
        let inv_dr = 1.0 / dr.max(0.5);
        let bx0 = (px - dr - 3.0).floor() as i32;
        let bx1 = (px + dr + 3.0).ceil() as i32;
        let by0 = (py - dr - 3.0).floor() as i32;
        let by1 = (py + dr + 3.0).ceil() as i32;
        for pyi in by0..=by1 {
            let ddy = pyi as f32 + 0.5 - py;
            for pxi in bx0..=bx1 {
                let ddx = pxi as f32 + 0.5 - px;
                let dist = (ddx * ddx + ddy * ddy).sqrt();
                let dd = dist - dr;
                if dd < 0.85 {
                    let nr = (dist * inv_dr).clamp(0.0, 1.0);
                    let sv = ((-ddx * inv_dr) * 0.45
                        + (-ddy * inv_dr) * 0.55
                        + (1.0 - nr * nr).max(0.0).sqrt() * 0.7)
                        .max(0.0);
                    let s2 = sv * sv;
                    let s4 = s2 * s2;
                    let spec = s4 * s4 * s2;
                    let c = lerp_rgb(
                        shade_color(col, 0.45 + 0.5 * (1.0 - nr)),
                        (255, 255, 255),
                        spec * 0.85,
                    );
                    blend_px(buf, w, h, pxi, pyi, c, (0.85 - dd).clamp(0.0, 1.0) * 0.96);
                } else if dd < 4.0 {
                    add_px(buf, w, h, pxi, pyi, col, (1.0 - dd * 0.25) * 0.28);
                }
            }
        }
    }
}

/// Subtle micro-weather atmosphere overlay (calm mist/rain, buildup embers, drop flash arc).
pub fn draw_atmosphere(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let intensity = ctx.reactivity.atmosphere_intensity;
    if intensity <= 0.02 || h < 80 {
        return;
    }
    let wf = w as f32;
    let hf = h as f32;

    if ctx.ai.buildup > 0.12 {
        let alpha = (ctx.ai.buildup * 0.55 * intensity).clamp(0.0, 0.65);
        for (i, drop) in ctx.fx.rain.iter().enumerate() {
            let px = drop.0 * wf;
            let py = (1.0 - drop.1) * hf;
            let col = lerp_rgb(ctx.pal.accent, ctx.pal.stop_c, (i as f32 * 0.17).rem_euclid(1.0));
            draw_line_aa(buf, (w, h), (px, py), (px + 1.5, py + 7.0 * ctx.scale_f), col, alpha, true);
        }
    } else if ctx.ai.drop < 0.25 {
        let calm_alpha = (0.14 * intensity).clamp(0.0, 0.28);
        for drop in &ctx.fx.rain {
            let px = drop.0 * wf;
            let py = drop.1 * hf;
            draw_line_aa(
                buf,
                (w, h),
                (px, py),
                (px - 1.5 * ctx.scale_f, py + 9.0 * ctx.scale_f),
                ctx.pal.text,
                calm_alpha,
                true,
            );
        }
    }

    if ctx.ai.drop_flash > 0.25 {
        let burst = (ctx.ai.drop_flash * 0.18 * ctx.reactivity.drop_flash * intensity).clamp(0.0, 0.30);
        let flash_col = lerp_rgb(ctx.pal.accent, (255, 255, 255), 0.55);
        let r = wf.min(hf) * (0.18 + (1.0 - ctx.ai.drop_flash) * 0.44);
        draw_circle_outline_aa(
            buf,
            (w, h),
            CircleOutline {
                center: (wf * 0.5, (hf - ctx.timeline_reserve) * 0.52),
                r,
                thick: 1.1 * ctx.scale_f,
                col: flash_col,
                alpha: burst,
                additive: true,
                premul: false,
            },
        );
    }
}

pub struct BloomSpec {
    pub center: (f32, f32),
    pub scale_f: f32,
    pub phase: f32,
    pub pal: Palette,
    pub open_factor: f32,
    pub opacity: f32,
    pub premul: bool,
}

/// Calm rotating geometric resonance ring during instrumental lyric gaps.
pub fn draw_instrumental_bloom(
    buf: &mut [u32],
    dims: (usize, usize),
    center: (f32, f32),
    scale_f: f32,
    phase: f32,
    pal: Palette,
    open_factor: f32,
) {
    draw_instrumental_bloom_ex(
        buf,
        dims,
        BloomSpec {
            center,
            scale_f,
            phase,
            pal,
            open_factor,
            opacity: 1.0,
            premul: false,
        },
    );
}

/// Premultiplied-alpha and opacity-aware variant of `draw_instrumental_bloom` (for EdgeAura).
pub fn draw_instrumental_bloom_ex(buf: &mut [u32], dims: (usize, usize), spec: BloomSpec) {
    let BloomSpec { center, scale_f, phase, pal, open_factor, opacity, premul } = spec;
    let (cx, cy) = center;
    let f = open_factor.clamp(0.0, 1.0);
    let op = opacity.clamp(0.0, 1.0);
    if f <= 0.02 || op <= 0.01 {
        return;
    }
    let base_r = (16.0 + f * 12.0) * scale_f;
    let petals = 6usize;
    for p in 0..petals {
        let ang = (p as f32 / petals as f32) * TAU + phase * 0.55;
        let px = cx + ang.cos() * base_r * 0.58;
        let py = cy + ang.sin() * base_r * 0.58;
        let col = if p.is_multiple_of(2) { pal.accent } else { pal.stop_c };
        draw_circle_outline_aa_ex(
            buf,
            dims,
            CircleOutline {
                center: (px, py),
                r: base_r * 0.45,
                thick: 0.7 * scale_f,
                col,
                alpha: 0.28 * f * op,
                additive: !premul,
                premul,
            },
        );
    }
}

/// Minimal honest playback progress/seek bar: hairline at rest, gently expands on hover.
pub struct ProgressBarSpec {
    pub dpi: i32,
    pub pos_ms: u64,
    pub dur_ms: u64,
    pub pal: Palette,
    pub anim: f32,
    pub hover_expand: f32,
    pub hover_x: Option<i32>,
}

pub fn draw_progress_bar(buf: &mut [u32], dims: (usize, usize), spec: ProgressBarSpec) {
    let (w, h) = dims;
    let ProgressBarSpec { dpi, pos_ms, dur_ms, pal, hover_expand, hover_x, .. } = spec;
    if h < 110 || dur_ms == 0 {
        return;
    }
    let scale_f = dpi.max(72) as f32 / 96.0;
    let exp = hover_expand.clamp(0.0, 1.0);
    let (l, _hit_t, r, b) = progress_bar_rect(w as i32, h as i32, dpi);
    let tw = (r - l).max(1) as f32;
    let cy = b as f32 - 4.0 * scale_f;
    let track_hh = (1.0 + exp * 1.8) * scale_f;
    let play_frac = (pos_ms as f32 / dur_ms.max(1) as f32).clamp(0.0, 1.0);
    let play_x = l as f32 + play_frac * tw;

    let y0 = (cy - track_hh - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + track_hh + 1.5).ceil().min(h as f32 - 1.0) as i32;
    let cx_all = (l + r) as f32 * 0.5;
    let hw_all = tw * 0.5;

    let played_col = pal.accent;
    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        for x in l..=r {
            let fx = x as f32 + 0.5;
            let d = sd_round_rect(fx, fy, cx_all, cy, hw_all, track_hh, track_hh);
            if d < 0.8 {
                let cov = (0.8 - d).clamp(0.0, 1.0);
                let edge_k = ((play_x - fx + 0.8) / 1.6).clamp(0.0, 1.0);
                let col = lerp_rgb((255, 255, 255), played_col, edge_k);
                let a = (0.18 + exp * 0.14) + (0.58 + exp * 0.20) * edge_k;
                blend_px(buf, w, h, x, y, col, cov * a.clamp(0.0, 0.96));
            }
        }
    }

    // Subtle DPI-scaled hover scrub hairline
    if let Some(hx) = hover_x {
        if hx >= l && hx <= r && exp > 0.1 {
            let sy0 = (cy - track_hh - 2.0 * scale_f).round() as i32;
            let sy1 = (cy + track_hh + 2.0 * scale_f).round() as i32;
            let hw_s = (scale_f.round() as i32).max(1);
            for xx in hx..(hx + hw_s).min(r + 1) {
                for yy in sy0..=sy1 {
                    blend_px(buf, w, h, xx, yy, (255, 255, 255), 0.50 * exp);
                }
            }
        }
    }

    // Playhead dot with dark halo so it pops cleanly even on Mono/Titanium bars
    if exp > 0.05 {
        let ph_r = (2.0 + exp * 2.2) * scale_f;
        let halo_r = ph_r + 1.5 * scale_f;
        let ph_x0 = (play_x - halo_r - 1.5).floor().max(0.0) as i32;
        let ph_x1 = (play_x + halo_r + 1.5).ceil().min(w as f32 - 1.0) as i32;
        let ph_y0 = (cy - halo_r - 1.5).floor().max(0.0) as i32;
        let ph_y1 = (cy + halo_r + 1.5).ceil().min(h as f32 - 1.0) as i32;
        for yy in ph_y0..=ph_y1 {
            let dy = yy as f32 + 0.5 - cy;
            for xx in ph_x0..=ph_x1 {
                let dx = xx as f32 + 0.5 - play_x;
                let dist = (dx * dx + dy * dy).sqrt();
                let dh = dist - halo_r;
                if dh < 0.8 {
                    blend_px(buf, w, h, xx, yy, (8, 8, 12), (0.8 - dh).clamp(0.0, 1.0) * 0.58 * exp);
                }
                let d = dist - ph_r;
                if d < 0.8 {
                    blend_px(buf, w, h, xx, yy, (255, 255, 255), (0.8 - d).clamp(0.0, 1.0) * 0.98 * exp);
                }
            }
        }
    }
}

/// Clean subtle top edge highlight for the widget frame.
pub fn draw_default_frame_highlight(
    buf: &mut [u32],
    w: usize,
    h: usize,
    ctx: &SceneDrawCtx<'_>,
) {
    let wi = w as i32;
    let pad = (16.0 * ctx.scale_f).round() as i32;
    for x in pad..(wi - pad) {
        let u = ((x - pad) as f32 / (wi - pad * 2).max(1) as f32) * PI;
        let a = u.sin() * 0.14;
        add_px(buf, w, h, x, 1, (255, 255, 255), a);
        add_px(buf, w, h, x, 2, ctx.pal.accent, a * 0.35);
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sample_cyclic_palette(pal: Palette, t: f32) -> (u8, u8, u8) {
    let s = t.rem_euclid(1.0) * 3.0;
    let ease = |k: f32| k * k * (3.0 - 2.0 * k);
    if s < 1.0 {
        lerp_rgb(pal.stop_a, pal.stop_b, ease(s))
    } else if s < 2.0 {
        lerp_rgb(pal.stop_b, pal.stop_c, ease(s - 1.0))
    } else {
        lerp_rgb(pal.stop_c, pal.stop_a, ease(s - 2.0))
    }
}

/// Minimal premultiplied playback progress/seek bar along the bottom edge of expanded EdgeAura.
pub fn draw_edge_aura_progress_bar(
    buf: &mut [u32],
    dims: (usize, usize),
    spec: ProgressBarSpec,
) {
    let (w, h) = dims;
    let ProgressBarSpec { dpi, pos_ms, dur_ms, pal, anim, hover_expand, hover_x } = spec;
    if anim <= 0.02 || dur_ms == 0 {
        return;
    }
    let scale_f = dpi.max(72) as f32 / 96.0;
    let exp = hover_expand.clamp(0.0, 1.0);
    let (l, _hit_t, r, b) = edge_aura_progress_rect(w as i32, h as i32, dpi);
    let tw = (r - l).max(1) as f32;
    let cy = b as f32 - 5.5 * scale_f;
    let track_hh = (1.5 + exp * 1.6) * scale_f;
    let play_frac = (pos_ms as f32 / dur_ms.max(1) as f32).clamp(0.0, 1.0);
    let play_x = l as f32 + play_frac * tw;

    let y0 = (cy - track_hh - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + track_hh + 1.5).ceil().min(h as f32 - 1.0) as i32;
    let cx_all = (l + r) as f32 * 0.5;
    let hw_all = tw * 0.5;

    let played_col = lerp_rgb(pal.accent, (255, 255, 255), 0.25);
    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        for x in l..=r {
            let fx = x as f32 + 0.5;
            let d = sd_round_rect(fx, fy, cx_all, cy, hw_all, track_hh, track_hh);
            if d < 0.8 {
                let cov = (0.8 - d).clamp(0.0, 1.0) * anim;
                let edge_k = ((play_x - fx + 0.8) / 1.6).clamp(0.0, 1.0);
                let col = lerp_rgb((255, 255, 255), played_col, edge_k);
                let a = (0.20 + exp * 0.16) + 0.62 * edge_k;
                blend_premul_px(buf, w, h, x, y, col, cov * a.clamp(0.0, 0.98));
            }
        }
    }

    if let Some(hx) = hover_x {
        if hx >= l && hx <= r && exp > 0.1 {
            let sy0 = (cy - track_hh - 2.0 * scale_f).round() as i32;
            let sy1 = (cy + track_hh + 2.0 * scale_f).round() as i32;
            for yy in sy0..=sy1 {
                blend_premul_px(buf, w, h, hx, yy, (255, 255, 255), 0.55 * exp * anim);
            }
        }
    }

    let ph_r = (2.8 + exp * 1.8) * scale_f;
    let ph_x0 = (play_x - ph_r - 1.5).floor().max(0.0) as i32;
    let ph_x1 = (play_x + ph_r + 1.5).ceil().min(w as f32 - 1.0) as i32;
    let ph_y0 = (cy - ph_r - 1.5).floor().max(0.0) as i32;
    let ph_y1 = (cy + ph_r + 1.5).ceil().min(h as f32 - 1.0) as i32;
    for yy in ph_y0..=ph_y1 {
        let dy = yy as f32 + 0.5 - cy;
        for xx in ph_x0..=ph_x1 {
            let dx = xx as f32 + 0.5 - play_x;
            let d = (dx * dx + dy * dy).sqrt() - ph_r;
            if d < 0.8 {
                blend_premul_px(
                    buf,
                    w,
                    h,
                    xx,
                    yy,
                    (255, 255, 255),
                    (0.8 - d).clamp(0.0, 1.0) * (0.72 + 0.28 * exp) * anim,
                );
            }
        }
    }
}

/// Vibrant Edge Aura ribbon anchored above the taskbar (programmatic Ambilight).
/// Uses soft-saturation and per-column vertical reach so heavy bass never clips into a flat band.
pub fn draw_edge_aura(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    if w == 0 || h == 0 || buf.len() < w * h {
        return;
    }
    let wf = w as f32;
    let hf = h as f32;
    let pulse_raw = ctx.bass * 0.62
        + ctx.ai.kick_pulse * 0.45
        + ctx.ai.drop * 0.45
        + ctx.ai.drop_flash * 0.55;
    let pulse = pulse_raw / (1.0 + pulse_raw * 0.45);
    let kick_p = ctx.ai.kick_pulse.clamp(0.0, 1.0);
    let has_wave = kick_p > 0.02;
    let wave_pos = (1.0 - kick_p).powf(0.65) * 1.12;
    let wave_env = if has_wave {
        kick_p * (1.0 - kick_p) * 3.6
    } else {
        0.0
    };
    let snare_r = ctx.ai.snare_ripple.clamp(0.0, 1.4);
    let hihat_r = ctx.ai.hihat_roll.clamp(0.0, 1.0);
    let dur = ctx.ai.track_dur_ms.max(1) as f32;
    let play_u = (ctx.ai.track_pos_ms as f32 / dur).clamp(0.0, 1.0);
    let pal = ctx.palette.colors_with_custom(ctx.custom_colors);
    let feather = 0.085;
    let gain = ctx.edge_intensity.clamp(0.2, 1.6);
    let dyn_k = 0.42 + 0.58 * gain;
    let alpha_k = 0.46 + 0.54 * (gain / (0.64 + 0.36 * gain));

    static SIN256: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let sin_lut = SIN256.get_or_init(|| {
        let mut t = [0.0f32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            *slot = ((i as f32 / 256.0) * TAU).sin();
        }
        t
    });
    let fast_sin = |rad: f32| -> f32 {
        let idx = ((rad * (256.0 / TAU)) as i32) & 255;
        sin_lut[idx as usize]
    };

    thread_local! {
        static COL_INTEN: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        static COL_TOP: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        static COL_INV_R: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        static COL_R: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        static COL_G: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        static COL_B: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    let gain_q8 = (alpha_k * 1.08 * 256.0) as u32;
    COL_INTEN.with(|ci_cell| {
        COL_TOP.with(|ct_cell| {
            COL_INV_R.with(|cir_cell| {
                COL_R.with(|cr_cell| {
                    COL_G.with(|cg_cell| {
                        COL_B.with(|cb_cell| {
                            let mut c_inten = ci_cell.borrow_mut();
                            let mut c_top = ct_cell.borrow_mut();
                            let mut c_inv_r = cir_cell.borrow_mut();
                            let mut c_r = cr_cell.borrow_mut();
                            let mut c_g = cg_cell.borrow_mut();
                            let mut c_b = cb_cell.borrow_mut();
                            c_inten.clear();
                            c_top.clear();
                            c_inv_r.clear();
                            c_r.clear();
                            c_g.clear();
                            c_b.clear();
                            c_inten.reserve(w);
                            c_top.reserve(w);
                            c_inv_r.reserve(w);
                            c_r.reserve(w);
                            c_g.reserve(w);
                            c_b.reserve(w);

                            let phase = ctx.phase;
                            let inv_wf = 1.0 / wf;
                            let p1 = phase * 2.5;
                            let p2 = phase * 3.4;
                            let drift_off = phase * 0.08 + ctx.ai.chord_shift * 0.06;
                            let sample_col = |x: usize| -> (u32, u32, u32, u32, u32, u32) {
                                let u = x as f32 * inv_wf;
                                let sym = (u - 0.5).abs() * 2.0;
                                // Slightly widen mids/highs across the bar so the whole ribbon breathes
                                let sym_band = sym.powf(0.80);
                                let fidx = sym_band * (NUM_BANDS - 1) as f32;
                                let i0 = (fidx as usize).min(NUM_BANDS - 1);
                                let i1 = (i0 + 1).min(NUM_BANDS - 1);
                                let frac = fidx - i0 as f32;
                                let amp = ctx.bands[i0] + (ctx.bands[i1] - ctx.bands[i0]) * frac;
                                let freq_boost = 0.88 + 0.54 * sym;

                                let wave = if has_wave {
                                    let dw = (sym - wave_pos) * 5.8;
                                    wave_env / (1.0 + dw * dw)
                                } else {
                                    0.0
                                };
                                let side_spark = (snare_r * 0.42 + hihat_r * 0.32)
                                    * (0.35 + 0.65 * sym)
                                    * (0.65 + 0.35 * fast_sin(u * 29.0 + p2));

                                let drift = u + drift_off + wave * 0.07;
                                let shimmer = 0.84
                                    + 0.16 * fast_sin(u * 13.0 - p1)
                                    + 0.08 * fast_sin(u * 27.0 + p2);
                                let col = sample_cyclic_palette(pal, drift);
                                let d_play = u - play_u;
                                let d2_p = d_play * d_play * 260.0;
                                let play_glow = if d2_p < 8.0 {
                                    let denom = 1.0 + d2_p * (1.0 + d2_p * (0.5 + d2_p * 0.166_667));
                                    0.28 / denom
                                } else {
                                    0.0
                                };
                                let played_k = 1.0 - smoothstep(play_u - feather, play_u + feather, u);
                                let base_floor = 0.18 + 0.08 * played_k;
                                let bass_dome = ctx.bass * 0.42 * (1.0 - sym * 0.48);
                                let raw_e = (base_floor
                                    + (amp * freq_boost * 1.90
                                        + wave * 0.62
                                        + side_spark * 0.52
                                        + bass_dome)
                                        * dyn_k)
                                    * (0.68 + 0.85 * pulse)
                                    * shimmer;
                                // Soft saturation strictly < 1.0 so heavy bass keeps visible motion & shimmer
                                let inten = ((raw_e / (1.0 + raw_e)) + play_glow * 0.45).clamp(0.0, 0.96);
                                let reach_q8 = (((0.50 + inten * 0.50).clamp(0.48, 1.0)) * 256.0) as u32;
                                let top_q8 = 256u32.saturating_sub(reach_q8);
                                let inv_r_q8 = (256 * 256) / reach_q8.max(64);
                                let col_mix = lerp_rgb(
                                    col,
                                    (255, 245, 228),
                                    (play_glow * 0.55 + amp * 0.18 + wave * 0.26).clamp(0.0, 0.72),
                                );
                                (
                                    (inten * 256.0) as u32,
                                    top_q8,
                                    inv_r_q8,
                                    col_mix.0 as u32,
                                    col_mix.1 as u32,
                                    col_mix.2 as u32,
                                )
                            };

                            // Evaluate smooth Ambilight ribbon every 4th pixel with exact quarter-step lerp
                            let mut prev = sample_col(0);
                            c_inten.push(prev.0);
                            c_top.push(prev.1);
                            c_inv_r.push(prev.2);
                            c_r.push(prev.3);
                            c_g.push(prev.4);
                            c_b.push(prev.5);
                            let mut x = 4usize;
                            while x < w {
                                let next = sample_col(x);
                                for k in 1..=3u32 {
                                    let ik = 4 - k;
                                    c_inten.push((prev.0 * ik + next.0 * k) >> 2);
                                    c_top.push((prev.1 * ik + next.1 * k) >> 2);
                                    c_inv_r.push((prev.2 * ik + next.2 * k) >> 2);
                                    c_r.push((prev.3 * ik + next.3 * k) >> 2);
                                    c_g.push((prev.4 * ik + next.4 * k) >> 2);
                                    c_b.push((prev.5 * ik + next.5 * k) >> 2);
                                }
                                c_inten.push(next.0);
                                c_top.push(next.1);
                                c_inv_r.push(next.2);
                                c_r.push(next.3);
                                c_g.push(next.4);
                                c_b.push(next.5);
                                prev = next;
                                x += 4;
                            }
                            while c_inten.len() < w {
                                let s = sample_col(c_inten.len());
                                c_inten.push(s.0);
                                c_top.push(s.1);
                                c_inv_r.push(s.2);
                                c_r.push(s.3);
                                c_g.push(s.4);
                                c_b.push(s.5);
                            }

                            let core_scale = 0.24 * (0.28 + 0.72 * pulse);
                            let ci_s = &c_inten[..w];
                            let ct_s = &c_top[..w];
                            let cir_s = &c_inv_r[..w];
                            let cr_s = &c_r[..w];
                            let cg_s = &c_g[..w];
                            let cb_s = &c_b[..w];

                            for y in 0..h {
                                let v = (y as f32 + 0.5) / hf;
                                let v_q8 = (v * 256.0) as u32;
                                let row_core_q8 =
                                    (((smoothstep(0.78, 1.0, v) * core_scale * 256.0) as u32) * gain_q8) >> 8;
                                let white_k = smoothstep(0.84, 1.0, v) * 0.34;
                                let inv_wk_q8 = ((1.0 - white_k) * 256.0) as u32;
                                let w_add_q8 = (255.0 * white_k * 256.0) as u32;
                                let dst_row = &mut buf[y * w..(y + 1) * w];

                                if w_add_q8 == 0 {
                                    for (x, px) in dst_row.iter_mut().enumerate() {
                                        let t = v_q8.saturating_sub(ct_s[x]);
                                        let vl = ((t * cir_s[x]) >> 8).min(256);
                                        let fall = (vl + ((vl * vl) >> 8)) >> 1;
                                        let ci = ci_s[x];
                                        let base_a = (((fall * ci) >> 8) * gain_q8) >> 8;
                                        let core_a = (row_core_q8 * ci) >> 8;
                                        let a = (base_a + core_a).min(255);
                                        let pr = (cr_s[x] * a) >> 8;
                                        let pg = (cg_s[x] * a) >> 8;
                                        let pb = (cb_s[x] * a) >> 8;
                                        *px = (a << 24) | (pr << 16) | (pg << 8) | pb;
                                    }
                                } else {
                                    for (x, px) in dst_row.iter_mut().enumerate() {
                                        let t = v_q8.saturating_sub(ct_s[x]);
                                        let vl = ((t * cir_s[x]) >> 8).min(256);
                                        let fall = (vl + ((vl * vl) >> 8)) >> 1;
                                        let ci = ci_s[x];
                                        let base_a = (((fall * ci) >> 8) * gain_q8) >> 8;
                                        let core_a = (row_core_q8 * ci) >> 8;
                                        let a = (base_a + core_a).min(255);
                                        let mr = ((cr_s[x] * inv_wk_q8 + w_add_q8) >> 8).min(255);
                                        let mg = ((cg_s[x] * inv_wk_q8 + w_add_q8) >> 8).min(255);
                                        let mb = ((cb_s[x] * inv_wk_q8 + w_add_q8) >> 8).min(255);
                                        let pr = (mr * a) >> 8;
                                        let pg = (mg * a) >> 8;
                                        let pb = (mb * a) >> 8;
                                        *px = (a << 24) | (pr << 16) | (pg << 8) | pb;
                                    }
                                }
                            }
                        });
                    });
                });
            });
        });
    });
}

/// Smooth obstacle-aware horizontal patrol for EdgeAura ribbon characters (never freezes or teleports).
pub(crate) fn advance_edge_patrol(
    edge_x: &mut f32,
    edge_dir: &mut f32,
    dt: f32,
    speed: f32,
    avoid_norm: Option<(f32, f32)>,
) {
    const MIN_X: f32 = 0.06;
    const MAX_X: f32 = 0.94;
    let dt = dt.clamp(0.0, 0.08);
    if dt <= 0.0 {
        return;
    }
    if *edge_dir == 0.0 {
        *edge_dir = 1.0;
    }
    if let Some((raw_l, raw_r)) = avoid_norm {
        let al = raw_l.clamp(MIN_X, MAX_X);
        let ar = raw_r.clamp(al, MAX_X);
        let left_room = al - MIN_X;
        let right_room = MAX_X - ar;
        if *edge_x > al + 0.0005 && *edge_x < ar - 0.0005 {
            let go_left = if left_room < 0.06 && right_room >= 0.06 {
                false
            } else if right_room < 0.06 && left_room >= 0.06 {
                true
            } else {
                (*edge_x - al) <= (ar - *edge_x)
            };
            let scurry = speed.max(0.28) * dt;
            if go_left {
                *edge_dir = -1.0;
                *edge_x = (*edge_x - scurry).max(al);
            } else {
                *edge_dir = 1.0;
                *edge_x = (*edge_x + scurry).min(ar);
            }
            return;
        }
        if speed <= 0.002 {
            return;
        }
        let next = *edge_x + *edge_dir * speed * dt;
        if *edge_dir > 0.0 && *edge_x <= al + 0.001 && next >= al {
            if left_room >= 0.06 {
                *edge_x = al;
                *edge_dir = -1.0;
            } else {
                *edge_x = next.min(MAX_X);
            }
            return;
        }
        if *edge_dir < 0.0 && *edge_x >= ar - 0.001 && next <= ar {
            if right_room >= 0.06 {
                *edge_x = ar;
                *edge_dir = 1.0;
            } else {
                *edge_x = next.max(MIN_X);
            }
            return;
        }
    }
    if speed <= 0.002 {
        return;
    }
    *edge_x += *edge_dir * speed * dt;
    if *edge_x > MAX_X {
        *edge_x = MAX_X;
        *edge_dir = -1.0;
    } else if *edge_x < MIN_X {
        *edge_x = MIN_X;
        *edge_dir = 1.0;
    }
}

#[inline(always)]
pub(crate) fn blend_premul_px_q8(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    col: (u8, u8, u8),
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
    let da = (dst >> 24) & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let oa = (a + ((da * inv + 128) >> 8)).min(255);
    let or = ((col.0 as u32 * a + dr * inv + 128) >> 8).min(255);
    let og = ((col.1 as u32 * a + dg * inv + 128) >> 8).min(255);
    let ob = ((col.2 as u32 * a + db * inv + 128) >> 8).min(255);
    buf[idx] = (oa << 24) | (or << 16) | (og << 8) | ob;
}

#[inline(always)]
pub(crate) fn blend_premul_px(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    col: (u8, u8, u8),
    alpha: f32,
) {
    if alpha <= 0.004 {
        return;
    }
    let a_q8 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    blend_premul_px_q8(buf, w, h, x, y, col, a_q8);
}

/// Compact pill header bars for collapsed Dynamic Island mode.
pub fn draw_island_pill_bars(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let bar_n = 12usize;
    let right_pad = (18.0 * ctx.scale_f).round() as i32;
    let bar_w = (2.5 * ctx.scale_f).max(2.0);
    let gap = (3.5 * ctx.scale_f).max(2.0);
    let total_w = bar_n as f32 * (bar_w + gap);
    let x0 = w as f32 - right_pad as f32 - total_w;
    let cy = h as f32 * 0.5;
    let max_h = (h as f32 * 0.34).max(6.0);
    for i in 0..bar_n {
        let bi = ((i * NUM_BANDS) / bar_n).min(NUM_BANDS - 1);
        let amp = ctx.bands[bi].clamp(0.08, 1.0);
        let hh = (amp * max_h).max(2.0);
        let cx = x0 + i as f32 * (bar_w + gap) + bar_w * 0.5;
        let col = ctx.palette.sample_base_color(
            ctx.custom_colors,
            i as f32 / bar_n.max(1) as f32,
            ctx.phase,
        );
        for y in (cy - hh).floor() as i32..=(cy + hh).ceil() as i32 {
            for x in (cx - bar_w * 0.5).floor() as i32..=(cx + bar_w * 0.5).ceil() as i32 {
                let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, bar_w * 0.5, hh, bar_w * 0.45);
                if d < 0.7 {
                    blend_px(buf, w, h, x, y, col, (0.7 - d).clamp(0.0, 1.0));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ctx<'a>(
        bands: &'a [f32; NUM_BANDS],
        stereo: &'a [(f32, f32)],
        fx: &'a FxState,
    ) -> SceneDrawCtx<'a> {
        let custom = CustomColors::default();
        let pal = PaletteKind::Aurora.colors_with_custom(custom);
        SceneDrawCtx {
            bands,
            stereo,
            bass: 0.65,
            phase: 1.0,
            palette: PaletteKind::Aurora,
            custom_colors: custom,
            pal,
            scale_f: 1.0,
            timeline_reserve: 22.0,
            ai: VizAiFx {
                buildup: 0.4,
                drop: 0.6,
                kick_pulse: 0.5,
                drop_flash: 0.7,
                chord_shift: 1.1,
                snare_ripple: 0.4,
                hihat_roll: 0.5,
                melody_pitch: 0.6,
                track_pos_ms: 45_000,
                track_dur_ms: 180_000,
            },
            reactivity: SceneReactivity::default(),
            fx,
            edge_intensity: 1.0,
        }
    }

    #[test]
    fn upgraded_scenes_skins_and_timeline_render_cleanly() {
        let w = 520usize;
        let h = 220usize;
        let mut buf = vec![0xFF0A_0C12; w * h];
        let bands = [0.55f32; NUM_BANDS];
        let stereo: Vec<(f32, f32)> = (0..256)
            .map(|i| {
                let t = i as f32 * 0.08;
                (t.sin() * 0.6, (t + 0.9).sin() * 0.6)
            })
            .collect();
        let fx = FxState::new();
        let ctx = sample_ctx(&bands, &stereo, &fx);

        draw_ferrofluid(&mut buf, w, h, &ctx);
        draw_atmosphere(&mut buf, w, h, &ctx);
        draw_instrumental_bloom(&mut buf, (w, h), (260.0, 90.0), 1.0, 1.0, ctx.pal, 0.8);
        draw_default_frame_highlight(&mut buf, w, h, &ctx);

        draw_progress_bar(
            &mut buf,
            (w, h),
            ProgressBarSpec {
                dpi: 96,
                pos_ms: 45_000,
                dur_ms: 180_000,
                pal: ctx.pal,
                anim: 1.0,
                hover_expand: 0.0,
                hover_x: None,
            },
        );
        draw_progress_bar(
            &mut buf,
            (w, h),
            ProgressBarSpec {
                dpi: 96,
                pos_ms: 45_000,
                dur_ms: 180_000,
                pal: ctx.pal,
                anim: 1.0,
                hover_expand: 1.0,
                hover_x: Some(260),
            },
        );

        let seek = timeline_seek_ms(260, h as i32 - 10, w as i32, h as i32, 96, 180_000);
        assert!(seek.is_some_and(|ms| (80_000..=100_000).contains(&ms)));
    }

    #[test]
    fn edge_aura_renders_beacon() {
        let mut buf = vec![0u32; 320 * 24];
        let bands = [0.6f32; NUM_BANDS];
        let fx = FxState::new();
        let ctx = sample_ctx(&bands, &[], &fx);
        draw_edge_aura(&mut buf, 320, 24, &ctx);
        assert!((buf[23 * 320 + 80] >> 24) > 0);
        assert!((buf[23 * 320 + 160] >> 24) > 0);

        let mut premul_buf = vec![0u32; 160 * 120];
        draw_instrumental_bloom_ex(
            &mut premul_buf,
            (160, 120),
            BloomSpec {
                center: (80.0, 60.0),
                scale_f: 1.0,
                phase: 0.7,
                pal: ctx.pal,
                open_factor: 0.9,
                opacity: 0.75,
                premul: true,
            },
        );
        let mut lit = 0usize;
        for &px in &premul_buf {
            let a = (px >> 24) & 0xFF;
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            assert!(r <= a && g <= a && b <= a, "invalid premul pixel {px:#010x}");
            if a > 0 {
                lit += 1;
            }
        }
        assert!(lit > 40);
    }

    #[test]
    fn edge_aura_progress_seek_and_silence_intensity_bounds() {
        let rc = edge_aura_progress_rect(1920, 164, 96);
        assert!(rc.2 > rc.0 && rc.3 > rc.1 && rc.3 <= 164);
        let mid_x = (rc.0 + rc.2) / 2;
        let mid_y = (rc.1 + rc.3) / 2;
        let seek_mid = edge_aura_seek_ms(mid_x, mid_y, 1920, 164, 96, 200_000).unwrap();
        assert!((90_000..=110_000).contains(&seek_mid));
        assert!(edge_aura_seek_ms(mid_x, 0, 1920, 164, 96, 200_000).is_none());

        let mut buf_quiet = vec![0u32; 200 * 24];
        let zero_bands = [0.0f32; NUM_BANDS];
        let fx = FxState::new();
        let mut qctx = sample_ctx(&zero_bands, &[], &fx);
        qctx.bass = 0.0;
        qctx.ai.buildup = 0.0;
        qctx.ai.drop = 0.0;
        qctx.ai.kick_pulse = 0.0;
        qctx.ai.drop_flash = 0.0;
        qctx.ai.snare_ripple = 0.0;
        qctx.ai.hihat_roll = 0.0;
        qctx.edge_intensity = 0.5;
        draw_edge_aura(&mut buf_quiet, 200, 24, &qctx);
        for &px in &buf_quiet {
            let a = (px >> 24) & 0xFF;
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            assert!(r <= a && g <= a && b <= a, "invalid premul pixel in silence {px:#010x}");
        }
        // In silence the center ribbon stays calm (well below saturated white/opaque ceiling)
        let quiet_mid_a = (buf_quiet[23 * 200 + 100] >> 24) & 0xFF;
        assert!(quiet_mid_a < 90, "expected calm silence alpha < 90, got {quiet_mid_a}");
    }

    #[test]
    fn edge_aura_soft_saturation_keeps_motion_under_heavy_bass_and_kick_wave() {
        let w = 320usize;
        let h = 36usize;
        let heavy_bands = [0.95f32; NUM_BANDS];
        let fx = FxState::new();

        let mut buf_lo = vec![0u32; w * h];
        let mut ctx_lo = sample_ctx(&heavy_bands, &[], &fx);
        ctx_lo.bass = 0.85;
        ctx_lo.edge_intensity = 1.6;
        ctx_lo.ai.kick_pulse = 0.0;
        draw_edge_aura(&mut buf_lo, w, h, &ctx_lo);

        let mut buf_kick = vec![0u32; w * h];
        let mut ctx_kick = sample_ctx(&heavy_bands, &[], &fx);
        ctx_kick.bass = 0.85;
        ctx_kick.edge_intensity = 1.6;
        ctx_kick.ai.kick_pulse = 0.55;
        draw_edge_aura(&mut buf_kick, w, h, &ctx_kick);

        // Even at max slider (160%) and heavy bass, middle and upper-mid rows stay strictly below flat 255 clipping
        let mid_a_lo = (buf_lo[18 * w + w / 2] >> 24) & 0xFF;
        let mid_a_kick = (buf_kick[18 * w + w / 2] >> 24) & 0xFF;
        assert!(mid_a_lo < 250 && mid_a_kick < 250, "flat clipped alpha: lo={mid_a_lo}, kick={mid_a_kick}");
        let hi_a_lo = (buf_lo[26 * w + w / 2] >> 24) & 0xFF;
        let hi_a_kick = (buf_kick[26 * w + w / 2] >> 24) & 0xFF;
        assert!(hi_a_lo < 250 && hi_a_kick < 250, "flat clipped upper-mid alpha: lo={hi_a_lo}, kick={hi_a_kick}");
        // Travelling kick wave visibly boosts outer mid-band brightness while moving away from center
        let wave_x = (w as f32 * 0.82) as usize;
        let side_lo = (buf_lo[22 * w + wave_x] >> 24) & 0xFF;
        let side_kick = (buf_kick[22 * w + wave_x] >> 24) & 0xFF;
        assert!(side_kick > side_lo, "expected kick wave boost at side: lo={side_lo}, kick={side_kick}");

        for &px in &buf_kick {
            let a = (px >> 24) & 0xFF;
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            assert!(r <= a && g <= a && b <= a, "invalid premul pixel {px:#010x}");
        }
    }
}
