use crate::dsp::NUM_BANDS;
use crate::render::{add_px, blend_px, pack_px, sd_round_rect, FxState, VizAiFx};
use crate::scene_pack::SceneReactivity;
use crate::theme::{lerp_rgb, shade_color, CustomColors, DesignSkin, Palette, PaletteKind};
use crate::track_intel::TimelineSnapshot;
use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

pub struct SceneDrawCtx<'a> {
    pub bands: &'a [f32; NUM_BANDS],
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
}

/// Returns the generous clickable bounding box `(left, top, right, bottom)` for the Anticipation Timeline.
pub fn anticipation_timeline_rect(w: i32, h: i32, dpi: i32) -> (i32, i32, i32, i32) {
    let s = |v: i32| (v * dpi + 48) / 96;
    let pad_x = s(22);
    let bar_h = s(26).max(20);
    let bottom = h - s(6);
    let top = (bottom - bar_h).max(0);
    (pad_x, top, (w - pad_x).max(pad_x + 20), bottom)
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
    let (l, t, r, b) = anticipation_timeline_rect(w, h, dpi);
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

#[allow(clippy::too_many_arguments)]
fn draw_circle_outline_aa(
    buf: &mut [u32],
    dims: (usize, usize),
    center: (f32, f32),
    r: f32,
    thick: f32,
    col: (u8, u8, u8),
    alpha: f32,
    additive: bool,
) {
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
                if additive {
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

fn draw_diamond_aa(
    buf: &mut [u32],
    dims: (usize, usize),
    center: (f32, f32),
    r: f32,
    col: (u8, u8, u8),
    alpha: f32,
) {
    let (w, h) = dims;
    let (cx, cy) = center;
    let span = (r + 1.5).ceil() as i32;
    let y0 = (cy.round() as i32 - span).max(0);
    let y1 = (cy.round() as i32 + span).min(h as i32 - 1);
    let x0 = (cx.round() as i32 - span).max(0);
    let x1 = (cx.round() as i32 + span).min(w as i32 - 1);
    for y in y0..=y1 {
        let dy = (y as f32 + 0.5 - cy).abs();
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx).abs();
            let md = dx + dy;
            if md < r + 0.85 {
                let cov = (r + 0.85 - md).clamp(0.0, 1.0) * alpha;
                blend_px(buf, w, h, x, y, col, cov);
            }
        }
    }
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

    let t = ctx.phase;
    let lobe_amp = 0.12 + ctx.bass * 0.11 + snare_rip * 0.14 + ctx.ai.drop * 0.09;
    let spikes = 0.045 + ctx.ai.hihat_roll * 0.10 * ctx.reactivity.hihat_spark;
    let shift = ctx.ai.chord_shift * 0.35 * ctx.reactivity.chord_hue_shift;

    // 256-entry polar radius LUT + derivative LUT for real liquid-metal surface normals
    const LUT_N: usize = 256;
    let mut r_lut = [base_r; LUT_N];
    let mut dr_lut = [0.0f32; LUT_N];
    for (i, slot) in r_lut.iter_mut().enumerate() {
        let ang = (i as f32 / LUT_N as f32) * TAU;
        let fidx = (i as f32 / LUT_N as f32) * (NUM_BANDS - 1) as f32;
        let b0 = fidx.floor() as usize;
        let b1 = (b0 + 1).min(NUM_BANDS - 1);
        let bfrac = fidx - b0 as f32;
        let band_v = ctx.bands[b0] * (1.0 - bfrac) + ctx.bands[b1] * bfrac;
        let wave = (ang * 3.0 + t * 1.35).sin() * 0.42
            + (ang * 5.0 - t * 2.05).cos() * 0.30
            + (ang * 8.0 + t * 3.4).sin() * (0.20 + snare_rip * 0.28);
        let fine = (ang * 14.0 - t * 4.8).sin() * spikes;
        *slot = base_r * (1.0 + wave * lobe_amp + band_v * 0.20 + fine);
    }
    let dtheta = TAU / LUT_N as f32;
    for i in 0..LUT_N {
        let prev = r_lut[(i + LUT_N - 1) & (LUT_N - 1)];
        let next = r_lut[(i + 1) & (LUT_N - 1)];
        dr_lut[i] = (next - prev) / (2.0 * dtheta);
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
                    let env = (1.0 - u).powf(0.85) * (u * PI).sin().powf(0.35);
                    let bi = ((u * (NUM_BANDS - 1) as f32).round() as usize).min(NUM_BANDS - 1);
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
        let rr = base_r * (1.28 + i as f32 * 0.28) + ctx.ai.kick_pulse * (8.0 + i as f32 * 6.0) * ctx.scale_f;
        let col = if i == 0 { c_b } else { c_c };
        draw_circle_outline_aa(
            buf,
            (w, h),
            (cx, cy),
            rr,
            0.75 * ctx.scale_f,
            col,
            (0.11 - i as f32 * 0.04 + ctx.ai.drop * 0.08).max(0.03),
            true,
        );
    }

    // Smooth full-res liquid-metal core shading
    let x0 = ((cx - max_r).floor() as i32).max(0) as usize;
    let x1 = ((cx + max_r).ceil() as i32).min(w as i32 - 1).max(0) as usize;
    let y0 = ((cy - max_r).floor() as i32).max(0) as usize;
    let y1 = ((cy + max_r).ceil() as i32).min(h as i32 - 1).max(0) as usize;
    let halo_w = 22.0 * ctx.scale_f;

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dist2 = dx * dx + dy * dy;
            if dist2 >= max_r * max_r {
                continue;
            }
            let dist = dist2.sqrt();
            let ang = dy.atan2(dx).rem_euclid(TAU);
            let fi = (ang / TAU) * LUT_N as f32;
            let i0 = fi.floor() as usize & (LUT_N - 1);
            let i1 = (i0 + 1) & (LUT_N - 1);
            let frac = fi - fi.floor();
            let surf_r = r_lut[i0] * (1.0 - frac) + r_lut[i1] * frac;
            let dr = dr_lut[i0] * (1.0 - frac) + dr_lut[i1] * frac;
            let sd = dist - surf_r;

            if sd < 0.9 {
                let norm_r = (dist / surf_r.max(1.0)).clamp(0.0, 1.0);
                let ca = dx / dist.max(0.001);
                let sa = dy / dist.max(0.001);
                // Real outward normal of polar contour tilted by radial dome curvature
                let tx = ca * dr - sa * surf_r;
                let ty = sa * dr + ca * surf_r;
                let tlen = (tx * tx + ty * ty).sqrt().max(0.001);
                let cnx = ty / tlen;
                let cny = -tx / tlen;
                let rim_slope = norm_r.powf(1.45);
                let nx = (ca * (1.0 - rim_slope * 0.45) + cnx * rim_slope * 0.95) * (0.25 + 0.75 * norm_r);
                let ny = (sa * (1.0 - rim_slope * 0.45) + cny * rim_slope * 0.95) * (0.25 + 0.75 * norm_r);
                let nz = (1.0 - (nx * nx + ny * ny).min(0.98)).sqrt();

                // Two-point studio lighting (cool key top-left + warm/accent rim bottom-right)
                let key = (nx * -0.48 + ny * -0.62 + nz * 0.62).max(0.0);
                let fill = (nx * 0.62 + ny * 0.54 + nz * 0.56).max(0.0);
                let spec_key = (nx * -0.32 + ny * -0.40 + nz * 0.86).max(0.0).powf(28.0);
                let spec_rim = (nx * 0.52 + ny * 0.48 + nz * 0.70).max(0.0).powf(14.0);
                let fresnel = (1.0 - nz).powf(2.15);
                let ripple = (norm_r * 10.0 - t * 3.2).sin() * 0.5 + 0.5;

                let rim_mix = lerp_rgb(c_b, c_c, (ang / TAU + 0.12).rem_euclid(1.0));
                let mut col = lerp_rgb(dark_core, c_a, ripple * 0.16 * norm_r);
                col = lerp_rgb(col, rim_mix, (fresnel * 0.95 + key * 0.22).clamp(0.0, 1.0));
                col = lerp_rgb(col, c_c, fill * 0.26 * norm_r);
                col = lerp_rgb(col, (255, 255, 255), (spec_key * 0.95 + spec_rim * 0.42).clamp(0.0, 1.0));
                let cov = (0.9 - sd).clamp(0.0, 1.0);
                blend_px(buf, w, h, x as i32, y as i32, col, cov);
            } else if sd < halo_w {
                let halo = (1.0 - sd / halo_w).powf(2.4)
                    * (0.30 + ctx.bass * 0.22 + ctx.ai.drop_flash * 0.22);
                let glow_col = lerp_rgb(c_a, c_c, (ang / TAU).rem_euclid(1.0));
                add_px(buf, w, h, x as i32, y as i32, glow_col, halo);
            }
        }
    }

    // Tethered liquid satellites linked to the main ferro core by subtle glowing filaments
    let drop_n = 6usize;
    for i in 0..drop_n {
        let fi = i as f32 / drop_n as f32;
        let ang = fi * TAU + t * (0.72 + (i % 3) as f32 * 0.28);
        let orbit = base_r * (1.30 + 0.14 * (t * 1.6 + fi * 9.0).sin())
            + ctx.ai.hihat_roll * 14.0 * ctx.scale_f * ctx.reactivity.hihat_spark;
        let px = cx + ang.cos() * orbit;
        let py = cy + ang.sin() * orbit;
        let anchor_x = cx + ang.cos() * (base_r * 0.92);
        let anchor_y = cy + ang.sin() * (base_r * 0.92);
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
                    let nr = (dist / dr.max(0.5)).clamp(0.0, 1.0);
                    let spec = ((-ddx / dr.max(0.5)) * 0.45 + (-ddy / dr.max(0.5)) * 0.55 + (1.0 - nr * nr).max(0.0).sqrt() * 0.7).max(0.0).powf(10.0);
                    let c = lerp_rgb(shade_color(col, 0.45 + 0.5 * (1.0 - nr)), (255, 255, 255), spec * 0.85);
                    blend_px(buf, w, h, pxi, pyi, c, (0.85 - dd).clamp(0.0, 1.0) * 0.96);
                } else if dd < 4.0 {
                    add_px(buf, w, h, pxi, pyi, col, (1.0 - dd / 4.0) * 0.28);
                }
            }
        }
    }
}

/// 3D scrolling elevation landscape with true back-to-front layer occlusion, atmospheric sky glow,
/// perspective grid lines, and smooth glowing horizon ridges.
pub fn draw_horizon(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let wf = w as f32;
    let hf = h as f32;
    let lift = ctx.ai.buildup * 0.06 + ctx.ai.drop * 0.04;
    let bottom_y = (hf - 8.0 * ctx.scale_f - ctx.timeline_reserve).max(40.0);
    let horizon_y = (bottom_y * (0.40 - lift)).clamp(28.0 * ctx.scale_f, bottom_y - 34.0);

    // Smooth atmospheric sky dome glow above horizon
    let sun_x = wf * 0.5;
    let sun_y = horizon_y + 2.0 * ctx.scale_f;
    let sun_r = (wf.min(bottom_y) * 0.26 + ctx.bass * 12.0 * ctx.scale_f).max(24.0);
    let halo_r = sun_r * 2.1;
    let sy0 = (sun_y - halo_r).floor().max(0.0) as i32;
    let sy1 = horizon_y.ceil().min(hf - 1.0) as i32;
    let sx0 = (sun_x - halo_r).floor().max(0.0) as i32;
    let sx1 = (sun_x + halo_r).ceil().min(wf - 1.0) as i32;
    let inv_halo = 1.0 / halo_r.max(1.0);
    for y in sy0..=sy1 {
        let dy = y as f32 - sun_y;
        let vt = ((sun_y - y as f32) / sun_r).clamp(0.0, 1.0);
        let core_col = lerp_rgb(ctx.pal.stop_a, ctx.pal.stop_c, vt);
        // Soft atmospheric shimmer bands near base instead of hard cut holes
        let band_dim = if vt < 0.42 {
            0.78 + 0.22 * ((y as f32 / (5.5 * ctx.scale_f)).sin() * 0.5 + 0.5)
        } else {
            1.0
        };
        for x in sx0..=sx1 {
            let dx = x as f32 - sun_x;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < sun_r {
                let aa = (sun_r - dist).clamp(0.0, 1.0);
                let rim = (1.0 - dist / sun_r).powf(0.55);
                add_px(
                    buf,
                    w,
                    h,
                    x,
                    y,
                    lerp_rgb(core_col, (255, 240, 220), rim * 0.25),
                    aa * band_dim * (0.36 + ctx.bass * 0.24 + ctx.ai.drop_flash * 0.18),
                );
            } else if dist < halo_r {
                let g = (1.0 - dist * inv_halo).powf(2.2);
                add_px(
                    buf,
                    w,
                    h,
                    x,
                    y,
                    core_col,
                    g * (0.16 + ctx.bass * 0.14 + ctx.ai.drop_flash * 0.12),
                );
            }
        }
    }

    // Subtle crisp horizon glow rule
    let hy_i = horizon_y.round() as i32;
    for x in 0..w {
        let u = x as f32 / wf;
        let env = (u * PI).sin().powf(0.6);
        add_px(buf, w, h, x as i32, hy_i, ctx.pal.accent, env * 0.32);
    }

    // Perspective longitudinal grid lines converging toward horizon vanishing point
    let vanish_x = wf * 0.5;
    let grid_n = 14usize;
    let grid_col = lerp_rgb(ctx.pal.border, ctx.pal.accent, 0.35);
    for i in 0..=grid_n {
        let u = i as f32 / grid_n as f32 - 0.5;
        let bx = wf * 0.5 + u * wf * 1.45;
        let tx = vanish_x + u * wf * 0.24;
        draw_line_aa(buf, (w, h), (tx, horizon_y), (bx, bottom_y), grid_col, 0.14, true);
    }

    let layers = ctx.fx.horizon_rows.len().min(20);
    if layers == 0 {
        return;
    }
    const COLS: usize = 72;
    let melody_x = ctx.ai.melody_pitch.clamp(0.06, 0.94);
    let pad_x = wf * 0.025;
    let span_w = (wf - pad_x * 2.0).max(20.0);
    let bot_i = bottom_y.ceil().min(hf - 1.0) as i32;

    // Back-to-front draw with solid shaded occlusion under each ridge
    for layer in (0..layers).rev() {
        let depth = 1.0 - (layer as f32 / layers.max(1) as f32);
        let persp = depth.powf(1.55);
        let base_y = horizon_y + (bottom_y - horizon_y) * persp;
        let ridge_h = (16.0 + 48.0 * persp) * ctx.scale_f * (0.85 + ctx.ai.drop * 0.38);
        let row_data = &ctx.fx.horizon_rows[layer];
        let col_t = (1.0 - depth).clamp(0.0, 1.0);
        let crest_base = ctx
            .palette
            .sample_base_color(ctx.custom_colors, col_t, ctx.phase);
        let line_col = shade_color(crest_base, 0.38 + depth * 0.62);
        let fill_top = lerp_rgb(ctx.pal.bg, crest_base, 0.14 + depth * 0.12);
        let line_alpha = (0.30 + depth * 0.68).clamp(0.20, 0.96);

        let mut ys = [base_y; COLS + 1];
        for (c, y_slot) in ys.iter_mut().enumerate() {
            let u = c as f32 / COLS as f32;
            let fidx = u * (NUM_BANDS - 1) as f32;
            let i0 = fidx.floor() as usize;
            let i1 = (i0 + 1).min(NUM_BANDS - 1);
            let frac = fidx - i0 as f32;
            let amp = row_data[i0] * (1.0 - frac) + row_data[i1] * frac;
            let peak_dist = (u - melody_x).abs();
            let melody_ridge =
                (-peak_dist * peak_dist * 36.0).exp() * (0.16 + ctx.ai.kick_pulse * 0.28);
            let edge_env = (u * PI).sin().powf(0.42);
            *y_slot = (base_y - (amp * 0.88 + melody_ridge) * ridge_h * edge_env)
                .clamp(6.0, bottom_y);
        }

        // Occlusion fill + subtle atmospheric gradient underneath the ridge
        let x0_i = pad_x.floor().max(0.0) as i32;
        let x1_i = (pad_x + span_w).ceil().min(wf - 1.0) as i32;
        for x in x0_i..=x1_i {
            let u = ((x as f32 - pad_x) / span_w).clamp(0.0, 1.0);
            let fc = u * COLS as f32;
            let c0 = (fc.floor() as usize).min(COLS - 1);
            let c1 = (c0 + 1).min(COLS);
            let cf = fc - c0 as f32;
            let ry = ys[c0] * (1.0 - cf) + ys[c1] * cf;
            let y_top = ry.ceil() as i32;
            if y_top <= bot_i {
                let fill_span = (bot_i - y_top).max(1) as f32;
                let fade_h = (22.0 * ctx.scale_f).min(fill_span).max(1.0);
                for yy in y_top..=bot_i {
                    let dy = (yy - y_top) as f32;
                    let col = if dy < fade_h {
                        lerp_rgb(fill_top, ctx.pal.bg, dy / fade_h)
                    } else {
                        ctx.pal.bg
                    };
                    let idx = yy as usize * w + x as usize;
                    buf[idx] = pack_px(col.0, col.1, col.2);
                }
            }
        }

        // Crisp glowing ridge silhouette line
        let mut prev_pt = (pad_x, ys[0]);
        for (c, &yv) in ys.iter().enumerate().skip(1) {
            let u = c as f32 / COLS as f32;
            let cur_pt = (pad_x + u * span_w, yv);
            draw_line_aa(buf, (w, h), prev_pt, cur_pt, line_col, line_alpha, false);
            if depth > 0.35 {
                draw_line_aa(
                    buf,
                    (w, h),
                    (prev_pt.0, prev_pt.1 + 1.0),
                    (cur_pt.0, cur_pt.1 + 1.0),
                    crest_base,
                    line_alpha * 0.30,
                    true,
                );
            }
            prev_pt = cur_pt;
        }
    }
}

/// Precision stereo XY vectorscope (L/R goniometer) layered over smooth Gaussian Chladni resonance contours.
pub fn draw_chladni(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let wf = w as f32;
    let hf = h as f32;
    let avail_h = (hf - ctx.timeline_reserve).max(60.0);
    let cx = wf * 0.5;
    let cy = avail_h * 0.54;
    let min_dim = wf.min(avail_h);
    let half = (min_dim * 0.41).max(28.0);

    let n = ctx.fx.chladni_n;
    let m = ctx.fx.chladni_m;
    let x0 = ((cx - half).floor() as i32).max(0) as usize;
    let x1 = ((cx + half).ceil() as i32).min(w as i32 - 1).max(0) as usize;
    let y0 = ((cy - half).floor() as i32).max(0) as usize;
    let y1 = ((cy + half).ceil() as i32).min(h as i32 - 1).max(0) as usize;

    let shift = ctx.phase * 0.22 + ctx.ai.chord_shift * 0.25 * ctx.reactivity.chord_hue_shift;
    let base_col = ctx.palette.sample_base_color(
        ctx.custom_colors,
        (0.35 + shift.sin() * 0.25).rem_euclid(1.0),
        ctx.phase,
    );
    let line_w = 0.095 + ctx.bass * 0.07 + ctx.ai.drop * 0.05;
    let inv_w2 = 1.0 / (line_w * line_w).max(0.001);

    // Precompute 1D cosine LUTs along X and Y (fast full-resolution step=1, zero blockiness)
    let span_x = x1.saturating_sub(x0) + 1;
    let span_y = y1.saturating_sub(y0) + 1;
    let mut cnx_n = vec![0.0f32; span_x];
    let mut cnx_m = vec![0.0f32; span_x];
    let mut cny_n = vec![0.0f32; span_y];
    let mut cny_m = vec![0.0f32; span_y];
    let mut nx_sq = vec![0.0f32; span_x];
    let mut ny_sq = vec![0.0f32; span_y];

    for i in 0..span_x {
        let nx = ((x0 + i) as f32 + 0.5 - cx) / half;
        nx_sq[i] = nx * nx;
        cnx_n[i] = (n * PI * nx).cos();
        cnx_m[i] = (m * PI * nx).cos();
    }
    for j in 0..span_y {
        let ny = ((y0 + j) as f32 + 0.5 - cy) / half;
        ny_sq[j] = ny * ny;
        cny_n[j] = (n * PI * ny).cos();
        cny_m[j] = (m * PI * ny).cos();
    }

    let gain_c = 0.26 + ctx.bass * 0.22 + ctx.ai.drop_flash * 0.20;
    for j in 0..span_y {
        let ry2 = ny_sq[j];
        let yn = cny_n[j];
        let ym = cny_m[j];
        let py = (y0 + j) as i32;
        for i in 0..span_x {
            let rad2 = nx_sq[i] + ry2;
            if rad2 <= 1.0 {
                let f = cnx_n[i] * ym - cnx_m[i] * yn;
                let g = (-f * f * inv_w2).exp();
                if g > 0.04 {
                    let fade = (1.0 - rad2).powf(0.65);
                    add_px(buf, w, h, (x0 + i) as i32, py, base_col, g * fade * gain_c);
                }
            }
        }
    }

    // Continuous smooth goniometer reticle + crosshairs + cardinal ticks + L/R 45 deg axes
    let reticle_col = lerp_rgb(ctx.pal.border, ctx.pal.accent, 0.34);
    draw_circle_outline_aa(buf, (w, h), (cx, cy), half, 0.85 * ctx.scale_f, reticle_col, 0.45, false);
    draw_circle_outline_aa(buf, (w, h), (cx, cy), half * 0.55, 0.55 * ctx.scale_f, reticle_col, 0.16, false);

    let diag = half * FRAC_1_SQRT_2;
    draw_line_aa(buf, (w, h), (cx - diag, cy - diag), (cx + diag, cy + diag), reticle_col, 0.18, true);
    draw_line_aa(buf, (w, h), (cx - diag, cy + diag), (cx + diag, cy - diag), reticle_col, 0.18, true);
    draw_line_aa(buf, (w, h), (cx - half, cy), (cx + half, cy), reticle_col, 0.16, true);
    draw_line_aa(buf, (w, h), (cx, cy - half), (cx, cy + half), reticle_col, 0.16, true);
    for a in [0.0f32, PI * 0.5, PI, PI * 1.5] {
        let tx0 = cx + a.cos() * (half - 4.0 * ctx.scale_f);
        let ty0 = cy + a.sin() * (half - 4.0 * ctx.scale_f);
        let tx1 = cx + a.cos() * (half + 3.0 * ctx.scale_f);
        let ty1 = cy + a.sin() * (half + 3.0 * ctx.scale_f);
        draw_line_aa(buf, (w, h), (tx0, ty0), (tx1, ty1), ctx.pal.accent, 0.55, false);
    }

    // Wide-window flanking stereo L/R balance arcs so wide frames look engineered, not empty
    if wf > avail_h * 1.55 && ctx.stereo.len() >= 2 {
        let mut l_rms = 0.0f32;
        let mut r_rms = 0.0f32;
        let step = (ctx.stereo.len() / 64).max(1);
        let mut cnt = 0usize;
        for &(l, r) in ctx.stereo.iter().step_by(step) {
            l_rms += l * l;
            r_rms += r * r;
            cnt += 1;
        }
        let inv_n = 1.0 / cnt.max(1) as f32;
        let l_lvl = (l_rms * inv_n).sqrt().clamp(0.0, 1.0);
        let r_lvl = (r_rms * inv_n).sqrt().clamp(0.0, 1.0);
        for (side, lvl, col) in [(-1.0f32, l_lvl, ctx.pal.stop_a), (1.0f32, r_lvl, ctx.pal.stop_c)] {
            let arc_x = cx + side * (half + 26.0 * ctx.scale_f);
            let max_h = half * 0.72;
            let bar_h = (lvl * max_h).max(6.0 * ctx.scale_f);
            for dy in 0..=max_h.round() as i32 {
                let d = dy as f32;
                let a = if d <= bar_h { 0.75 } else { 0.14 };
                let c = if d <= bar_h { col } else { reticle_col };
                let px = (arc_x + side * ((d / max_h) * 8.0 * ctx.scale_f)).round() as i32;
                blend_px(buf, w, h, px, (cy - d).round() as i32, c, a);
                blend_px(buf, w, h, px, (cy + d).round() as i32, c, a);
                blend_px(buf, w, h, px + side as i32, (cy - d).round() as i32, c, a * 0.6);
                blend_px(buf, w, h, px + side as i32, (cy + d).round() as i32, c, a * 0.6);
            }
        }
    }

    // Phosphor-style dual-layer real stereo XY Lissajous trace
    if ctx.stereo.len() >= 2 {
        let gain = half * (1.28 + ctx.bass * 0.42);
        let trail_col = ctx.pal.stop_c;
        let core_col = lerp_rgb(ctx.pal.accent, (255, 255, 255), 0.45);
        let mut prev: Option<(f32, f32)> = None;
        let stride = (ctx.stereo.len() / 240).max(1);
        let total = (ctx.stereo.len() / stride).max(1) as f32;
        for (i, &(l, r)) in ctx.stereo.iter().step_by(stride).enumerate() {
            let side_v = (l - r) * FRAC_1_SQRT_2;
            let mid_v = (l + r) * FRAC_1_SQRT_2;
            let px = (cx + side_v * gain).clamp(cx - half + 2.0, cx + half - 2.0);
            let py = (cy - mid_v * gain).clamp(cy - half + 2.0, cy + half - 2.0);
            if let Some(p0) = prev {
                let age = (i as f32 / total).clamp(0.0, 1.0);
                let halo_a = 0.08 + age * age * 0.30;
                draw_line_aa(buf, (w, h), p0, (px, py), trail_col, halo_a, true);
                draw_line_aa(buf, (w, h), (p0.0, p0.1 + 0.8), (px, py + 0.8), trail_col, halo_a * 0.45, true);
                let head_col = lerp_rgb(ctx.pal.accent, core_col, age);
                draw_line_aa(buf, (w, h), p0, (px, py), head_col, 0.22 + age * 0.72, true);
            }
            prev = Some((px, py));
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
            (wf * 0.5, (hf - ctx.timeline_reserve) * 0.52),
            r,
            1.1 * ctx.scale_f,
            flash_col,
            burst,
            true,
        );
    }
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
    let (cx, cy) = center;
    let f = open_factor.clamp(0.0, 1.0);
    if f <= 0.02 {
        return;
    }
    let base_r = (16.0 + f * 12.0) * scale_f;
    let petals = 6usize;
    for p in 0..petals {
        let ang = (p as f32 / petals as f32) * TAU + phase * 0.55;
        let px = cx + ang.cos() * base_r * 0.58;
        let py = cy + ang.sin() * base_r * 0.58;
        let col = if p.is_multiple_of(2) { pal.accent } else { pal.stop_c };
        draw_circle_outline_aa(
            buf,
            dims,
            (px, py),
            base_r * 0.45,
            0.7 * scale_f,
            col,
            0.28 * f,
            true,
        );
    }
}

/// Sleek auto-minimal Anticipation Timeline: calm slim silhouette at rest, expands gracefully on hover
/// with diamond drop markers, glowing chorus ribbon, burning fuse, and interactive seek hairline.
#[allow(clippy::too_many_arguments)]
pub fn draw_anticipation_timeline(
    buf: &mut [u32],
    w: usize,
    h: usize,
    dpi: i32,
    timeline: &TimelineSnapshot,
    ai: VizAiFx,
    pal: Palette,
    hover_expand: f32,
    hover_x: Option<i32>,
) {
    if h < 110 {
        return;
    }
    let scale_f = dpi.max(72) as f32 / 96.0;
    let exp = hover_expand.clamp(0.0, 1.0);
    let (l, _hit_t, r, b) = anticipation_timeline_rect(w as i32, h as i32, dpi);
    let tw = (r - l).max(1) as f32;
    let vis_h = (7.0 + exp * 16.0) * scale_f;
    let bottom = b as f32 - 1.0 * scale_f;
    let top = (bottom - vis_h).max(0.0);
    let cy = (top + bottom) * 0.5;
    let half_h = (vis_h * 0.44).max(2.0);
    let dur = timeline.duration_ms.max(ai.track_dur_ms).max(1) as f32;
    let play_frac = (ai.track_pos_ms as f32 / dur).clamp(0.0, 1.0);
    let play_x = l as f32 + play_frac * tw;

    // Soft translucent pill container when hovered so timeline blends into the card naturally
    if exp > 0.03 {
        let p_cx = (l + r) as f32 * 0.5;
        let p_cy = cy;
        let p_hw = tw * 0.5 + 8.0 * scale_f;
        let p_hh = vis_h * 0.5 + 3.0 * scale_f;
        let pr = p_hh.min(10.0 * scale_f);
        let y0 = (p_cy - p_hh - 1.0).floor().max(0.0) as i32;
        let y1 = (p_cy + p_hh + 1.0).ceil().min(h as f32 - 1.0) as i32;
        let x0 = (p_cx - p_hw - 1.0).floor().max(0.0) as i32;
        let x1 = (p_cx + p_hw + 1.0).ceil().min(w as f32 - 1.0) as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, p_cx, p_cy, p_hw, p_hh, pr);
                if d < 0.8 {
                    blend_px(buf, w, h, x, y, pal.bg, (0.8 - d).clamp(0.0, 1.0) * 0.62 * exp);
                }
                if d.abs() < 0.8 {
                    blend_px(buf, w, h, x, y, pal.border, (1.0 - d.abs() / 0.8) * 0.36 * exp);
                }
            }
        }
    }

    // Subtle baseline groove
    for x in l..=r {
        blend_px(buf, w, h, x, cy.round() as i32, pal.border, 0.24 + exp * 0.16);
    }

    // Chorus highlight ribbon underneath the energy contour
    let rib_y = (bottom - 1.5 * scale_f).round() as i32;
    for &(s, e) in &timeline.chorus_spans {
        let x0 = (l as f32 + (s as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        let x1 = (l as f32 + (e as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        for x in x0..=x1 {
            add_px(buf, w, h, x, rib_y, pal.stop_b, 0.28 + exp * 0.26);
            if exp > 0.2 {
                add_px(buf, w, h, x, rib_y - 1, pal.stop_b, 0.16 * exp);
            }
        }
    }
    for &(s, e) in &timeline.instrumental_gaps {
        let x0 = (l as f32 + (s as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        let x1 = (l as f32 + (e as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        for x in (x0..=x1).step_by(3) {
            blend_px(buf, w, h, x, rib_y, pal.stop_c, 0.26 + exp * 0.20);
        }
    }

    // Smooth interpolated silhouette wave (replaces harsh picket-fence bars)
    let bins_len = timeline.bins.len();
    if bins_len >= 2 {
        let mut prev_top: Option<(f32, f32)> = None;
        let mut prev_bot: Option<(f32, f32)> = None;
        for x in l..=r {
            let u = (x - l) as f32 / tw;
            let fidx = u * (bins_len - 1) as f32;
            let i0 = fidx.floor() as usize;
            let i1 = (i0 + 1).min(bins_len - 1);
            let frac = fidx - i0 as f32;
            let im = i0.saturating_sub(1);
            let ip = (i1 + 1).min(bins_len - 1);
            let e_mid = timeline.bins[i0].0 as f32 * (1.0 - frac) + timeline.bins[i1].0 as f32 * frac;
            let e_sm = (timeline.bins[im].0 as f32 + e_mid * 2.0 + timeline.bins[ip].0 as f32) * 0.25;
            let d_val = (timeline.bins[i0].1 as f32 * (1.0 - frac) + timeline.bins[i1].1 as f32 * frac) / 255.0;
            let amp = (e_sm / 255.0).max(0.14);
            let span = amp * half_h;
            let passed = u <= play_frac;
            let col = if passed {
                pal.accent
            } else {
                lerp_rgb(pal.muted, pal.stop_c, d_val)
            };
            let fill_a = if passed { 0.34 + exp * 0.22 } else { 0.14 + exp * 0.12 };
            let sy0 = (cy - span).ceil() as i32;
            let sy1 = (cy + span).floor() as i32;
            for yy in sy0..=sy1 {
                let d_rel = ((yy as f32 - cy).abs() / span.max(1.0)).clamp(0.0, 1.0);
                blend_px(buf, w, h, x, yy, col, fill_a * (0.55 + d_rel * 0.45));
            }
            let cur_top = (x as f32, cy - span);
            let cur_bot = (x as f32, cy + span);
            if let (Some(pt), Some(pb)) = (prev_top, prev_bot) {
                let edge_a = if passed { 0.65 + exp * 0.22 } else { 0.25 + exp * 0.20 };
                draw_line_aa(buf, (w, h), pt, cur_top, col, edge_a, passed);
                draw_line_aa(buf, (w, h), pb, cur_bot, col, edge_a * 0.65, passed);
            }
            prev_top = Some(cur_top);
            prev_bot = Some(cur_bot);
        }
    } else if play_x > l as f32 {
        let px_end = (play_x as i32).min(r);
        let thick: i32 = if exp > 0.2 { 2 } else { 1 };
        for x in l..=px_end {
            for dy in -thick..=thick {
                let fall = 1.0 - (dy.abs() as f32 / (thick as f32 + 1.0));
                blend_px(buf, w, h, x, cy.round() as i32 + dy, pal.accent, 0.72 * fall);
            }
        }
    }

    // Glowing anticipation fuse connecting playhead to an upcoming drop (final 3.8 s)
    if let Some(eta) = ai.drop_eta_sec {
        if (0.0..=3.8).contains(&eta) {
            let urgency = (1.0 - eta / 3.8).clamp(0.0, 1.0);
            let target_x = (play_x + (eta * 1000.0 / dur) * tw).clamp(l as f32, r as f32);
            let fx0 = play_x.min(target_x) as i32;
            let fx1 = play_x.max(target_x) as i32;
            let fuse_col = lerp_rgb((229, 192, 123), (246, 222, 176), urgency);
            let cy_i = cy.round() as i32;
            for x in fx0..=fx1 {
                add_px(buf, w, h, x, cy_i, fuse_col, 0.55 + urgency * 0.45);
                add_px(buf, w, h, x, cy_i - 1, fuse_col, 0.30 + urgency * 0.38);
                add_px(buf, w, h, x, cy_i + 1, fuse_col, 0.30 + urgency * 0.38);
            }
        }
    }

    // Clean diamond markers for known drops (no jarring white spikes)
    for &dm in &timeline.drop_markers_ms {
        let u = (dm as f32 / dur).clamp(0.0, 1.0);
        let dx = l as f32 + u * tw;
        let diff_ms = dm as i64 - ai.track_pos_ms as i64;
        let upcoming = (0..=3_800).contains(&diff_ms);
        let dr = (if upcoming { 4.2 } else { 2.6 + exp * 1.1 }) * scale_f;
        let dcol = if upcoming {
            (246, 222, 176)
        } else {
            lerp_rgb(pal.stop_c, (244, 244, 245), 0.32)
        };
        if upcoming {
            draw_diamond_aa(buf, (w, h), (dx, cy), dr + 2.5 * scale_f, (229, 192, 123), 0.34);
        }
        draw_diamond_aa(buf, (w, h), (dx, cy), dr, dcol, if upcoming { 0.96 } else { 0.62 + exp * 0.25 });
    }

    // Hover seek hairline
    if let Some(hx) = hover_x {
        if hx >= l && hx <= r && exp > 0.1 {
            let y0 = (cy - half_h - 1.5 * scale_f).round() as i32;
            let y1 = (cy + half_h + 1.5 * scale_f).round() as i32;
            for yy in y0..=y1 {
                blend_px(buf, w, h, hx, yy, (255, 255, 255), 0.45 * exp);
            }
        }
    }

    // Sleek glowing playhead dot
    let ph_r = (2.6 + exp * 1.2) * scale_f;
    let ph_x0 = (play_x - ph_r - 2.0).floor() as i32;
    let ph_x1 = (play_x + ph_r + 2.0).ceil() as i32;
    let ph_y0 = (cy - ph_r - 2.0).floor() as i32;
    let ph_y1 = (cy + ph_r + 2.0).ceil() as i32;
    for yy in ph_y0..=ph_y1 {
        let dy = yy as f32 + 0.5 - cy;
        for xx in ph_x0..=ph_x1 {
            let dx = xx as f32 + 0.5 - play_x;
            let d = (dx * dx + dy * dy).sqrt() - ph_r;
            if d < 0.8 {
                blend_px(buf, w, h, xx, yy, (255, 255, 255), (0.8 - d).clamp(0.0, 1.0) * 0.95);
            } else if d < 2.8 {
                add_px(buf, w, h, xx, yy, pal.accent, (1.0 - d / 2.8) * 0.35);
            }
        }
    }
}

/// Speech Capsule visualization when voice/podcast/call is detected instead of music.
pub fn draw_speech_capsule(
    buf: &mut [u32],
    w: usize,
    h: usize,
    ctx: &SceneDrawCtx<'_>,
    morph: f32,
) {
    let m = morph.clamp(0.0, 1.0);
    if m <= 0.01 {
        return;
    }
    let wf = w as f32;
    let hf = h as f32;
    let cy = (hf - ctx.timeline_reserve) * 0.49;
    let pad_x = wf * 0.14;
    let span_w = (wf - pad_x * 2.0).max(20.0);
    let voice_level = (ctx.ai.silero_prob * 0.7 + ctx.bass * 0.5 + 0.12).clamp(0.1, 1.0);

    let bg = pack_px(ctx.pal.bg.0, ctx.pal.bg.1, ctx.pal.bg.2);
    let veil_a = m * 0.72;
    for y in 0..h {
        let row = y * w;
        for px in &mut buf[row..row + w] {
            let dr = (*px >> 16) & 0xFF;
            let dg = (*px >> 8) & 0xFF;
            let db = *px & 0xFF;
            let br = (bg >> 16) & 0xFF;
            let bgc = (bg >> 8) & 0xFF;
            let bb = bg & 0xFF;
            let nr = (dr as f32 * (1.0 - veil_a) + br as f32 * veil_a) as u32;
            let ng = (dg as f32 * (1.0 - veil_a) + bgc as f32 * veil_a) as u32;
            let nb = (db as f32 * (1.0 - veil_a) + bb as f32 * veil_a) as u32;
            *px = 0xFF00_0000 | (nr << 16) | (ng << 8) | nb;
        }
    }

    let bars = 28usize;
    let slot = span_w / bars as f32;
    let max_h = ((hf - ctx.timeline_reserve) * 0.22).max(12.0 * ctx.scale_f);
    for i in 0..bars {
        let u = i as f32 / (bars - 1) as f32;
        let env = (u * PI).sin().powf(0.85);
        let wave = ((u * 14.0 + ctx.phase * 4.2).sin().abs() * 0.65
            + (u * 23.0 - ctx.phase * 6.5).cos().abs() * 0.35)
            * voice_level;
        let half = (3.0 * ctx.scale_f + wave * max_h * env).round() as i32;
        let bx = (pad_x + (i as f32 + 0.5) * slot).round() as i32;
        let col = lerp_rgb(ctx.pal.muted, ctx.pal.accent, env * voice_level);
        for dy in -half..=half {
            blend_px(buf, w, h, bx, cy as i32 + dy, col, m * 0.90);
            blend_px(buf, w, h, bx + 1, cy as i32 + dy, col, m * 0.62);
        }
    }
}

/// Transformative design-language overlays for all 4 skins (`Default`, `FieldInstrument`, `RetroCrt`, `EditorialGlass`).
pub fn draw_skin_overlay(
    buf: &mut [u32],
    w: usize,
    h: usize,
    skin: DesignSkin,
    ctx: &SceneDrawCtx<'_>,
) {
    let wi = w as i32;
    let hi = h as i32;
    match skin {
        DesignSkin::Default => {
            // Refined clean frosted glass top edge highlight + subtle corner glow
            let pad = (16.0 * ctx.scale_f).round() as i32;
            for x in pad..(wi - pad) {
                let u = ((x - pad) as f32 / (wi - pad * 2).max(1) as f32) * PI;
                let a = u.sin() * 0.14;
                add_px(buf, w, h, x, 1, (255, 255, 255), a);
                add_px(buf, w, h, x, 2, ctx.pal.accent, a * 0.35);
            }
        }
        DesignSkin::FieldInstrument => {
            // Subtle brushed anodized horizontal texture
            for y in (0..h).step_by(2) {
                let grain = if (y * 17).is_multiple_of(5) { 1.035f32 } else { 0.975f32 };
                let row = y * w;
                for px in &mut buf[row..row + w] {
                    let r = (((*px >> 16) & 0xFF) as f32 * grain).min(255.0) as u32;
                    let g = (((*px >> 8) & 0xFF) as f32 * grain).min(255.0) as u32;
                    let b = ((*px & 0xFF) as f32 * grain).min(255.0) as u32;
                    *px = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                }
            }
            // Recessed machined bezel frame
            let ins = (6.0 * ctx.scale_f).round() as i32;
            let frame = (128, 134, 148);
            let dark_lip = (10, 12, 16);
            for x in ins..(wi - ins) {
                blend_px(buf, w, h, x, ins, frame, 0.36);
                blend_px(buf, w, h, x, ins + 1, dark_lip, 0.45);
                blend_px(buf, w, h, x, hi - ins - 1, frame, 0.34);
                blend_px(buf, w, h, x, hi - ins - 2, dark_lip, 0.40);
            }
            for y in ins..(hi - ins) {
                blend_px(buf, w, h, ins, y, frame, 0.28);
                blend_px(buf, w, h, wi - ins - 1, y, frame, 0.28);
            }
            // Cross-slotted corner fasteners
            for (fx, fy) in [
                (ins + 8, ins + 8),
                (wi - ins - 9, ins + 8),
                (ins + 8, hi - ins - 9),
                (wi - ins - 9, hi - ins - 9),
            ] {
                for oy in -3i32..=3 {
                    for ox in -3i32..=3 {
                        let d2 = ox * ox + oy * oy;
                        if d2 <= 9 {
                            let c = if d2 >= 6 { (72, 76, 86) } else { (154, 160, 174) };
                            blend_px(buf, w, h, fx + ox, fy + oy, c, 0.65);
                        }
                    }
                }
                draw_line_aa(buf, (w, h), (fx as f32 - 2.0, fy as f32 - 1.0), (fx as f32 + 2.0, fy as f32 + 1.0), (24, 26, 32), 0.72, false);
            }
            // Left/right subtle dB calibration ticks
            let ticks = 5usize;
            let ty_top = 48.0 * ctx.scale_f;
            let ty_bot = (hf_from(h) - 24.0 * ctx.scale_f - ctx.timeline_reserve).max(ty_top + 20.0);
            for i in 0..ticks {
                let u = i as f32 / (ticks - 1) as f32;
                let ty = (ty_top + u * (ty_bot - ty_top)).round() as i32;
                let len = if i == 0 || i == ticks - 1 { 6 } else { 4 };
                for dx in 0..len {
                    blend_px(buf, w, h, ins + 4 + dx, ty, (182, 188, 200), 0.30);
                    blend_px(buf, w, h, wi - ins - 5 - dx, ty, (182, 188, 200), 0.30);
                }
            }
            // Full precision analog VU meter (positioned cleanly ABOVE timeline_reserve)
            if w as f32 >= 390.0 * ctx.scale_f && (h as f32 - ctx.timeline_reserve) >= 138.0 * ctx.scale_f {
                let dcx = 62.0 * ctx.scale_f;
                let dcy = h as f32 - 24.0 * ctx.scale_f - ctx.timeline_reserve;
                let r = 34.0 * ctx.scale_f;
                let box_l = (dcx - r - 8.0 * ctx.scale_f).round() as i32;
                let box_r = (dcx + r + 8.0 * ctx.scale_f).round() as i32;
                let box_t = (dcy - r - 8.0 * ctx.scale_f).round() as i32;
                let box_b = (dcy + 10.0 * ctx.scale_f).round() as i32;
                let bcx = (box_l + box_r) as f32 * 0.5;
                let bcy = (box_t + box_b) as f32 * 0.5;
                let bhw = (box_r - box_l) as f32 * 0.5;
                let bhh = (box_b - box_t) as f32 * 0.5;
                for y in box_t..=box_b {
                    for x in box_l..=box_r {
                        let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, bcx, bcy, bhw, bhh, 8.0 * ctx.scale_f);
                        if d < 0.8 {
                            let glow_d = ((x as f32 - dcx).powi(2) + (y as f32 - (dcy - r * 0.35)).powi(2)).sqrt();
                            let glow = (1.0 - glow_d / (r * 1.4)).clamp(0.0, 1.0);
                            let face = lerp_rgb((18, 19, 22), (68, 48, 28), glow * 0.52);
                            blend_px(buf, w, h, x, y, face, (0.8 - d).clamp(0.0, 1.0) * 0.90);
                        }
                        if d.abs() < 0.9 {
                            blend_px(buf, w, h, x, y, (132, 138, 152), (1.0 - d.abs() / 0.9) * 0.65);
                        }
                    }
                }
                for i in 0u32..=20 {
                    let frac = i as f32 / 20.0;
                    let ang = -PI * 0.82 + frac * (PI * 0.64);
                    let major = i.is_multiple_of(5);
                    let r_in = r - if major { 6.0 } else { 3.5 } * ctx.scale_f;
                    let col = if frac > 0.72 { (248, 113, 113) } else { (236, 224, 198) };
                    draw_line_aa(
                        buf,
                        (w, h),
                        (dcx + ang.cos() * r_in, dcy + ang.sin() * r_in),
                        (dcx + ang.cos() * r, dcy + ang.sin() * r),
                        col,
                        if major { 0.85 } else { 0.52 },
                        false,
                    );
                }
                let vu = ((ctx.ai.lufs_db + 42.0) / 38.0).clamp(0.0, 1.0);
                let n_ang = -PI * 0.82 + vu * (PI * 0.64);
                let tip = (dcx + n_ang.cos() * (r - 2.0 * ctx.scale_f), dcy + n_ang.sin() * (r - 2.0 * ctx.scale_f));
                draw_line_aa(buf, (w, h), (dcx, dcy), tip, (244, 244, 245), 0.98, false);
                draw_line_aa(buf, (w, h), (dcx + 1.0, dcy), (tip.0 + 1.0, tip.1), (255, 255, 255), 0.35, true);
                // Pivot cap + peak LED dot
                for oy in -3i32..=3 {
                    for ox in -3i32..=3 {
                        if ox * ox + oy * oy <= 9 {
                            blend_px(buf, w, h, dcx.round() as i32 + ox, dcy.round() as i32 + oy, (212, 212, 216), 0.94);
                        }
                    }
                }
                let led_on = (ctx.ai.kick_pulse * 0.7 + ctx.ai.drop * 0.8).clamp(0.0, 1.0);
                let led_x = box_r - (10.0 * ctx.scale_f).round() as i32;
                let led_y = box_t + (8.0 * ctx.scale_f).round() as i32;
                let led_col = lerp_rgb((64, 28, 30), (240, 113, 120), led_on);
                for oy in -2i32..=2 {
                    for ox in -2i32..=2 {
                        if ox * ox + oy * oy <= 4 {
                            blend_px(buf, w, h, led_x + ox, led_y + oy, led_col, 0.95);
                        }
                    }
                }
                if led_on > 0.35 {
                    add_px(buf, w, h, led_x, led_y, (255, 120, 110), led_on * 0.45);
                }
            }
        }
        DesignSkin::RetroCrt => {
            // Phosphor scanlines + subtle RGB aperture grille + gentle rolling refresh bar
            let step = (2.0 * ctx.scale_f).round().max(2.0) as usize;
            let sweep_y = ((ctx.phase * 0.14).rem_euclid(1.0) * h as f32) as i32;
            let sweep_span = (18.0 * ctx.scale_f).max(10.0);
            for y in 0..h {
                let row = y * w;
                let scan_mul = if y.is_multiple_of(step) { 0.74f32 } else { 1.04f32 };
                let bar_d = (y as i32 - sweep_y).abs() as f32;
                let bar_boost = if bar_d < sweep_span {
                    1.0 + (1.0 - bar_d / sweep_span) * 0.14
                } else {
                    1.0
                };
                for x in 0..w {
                    let px = buf[row + x];
                    let mut r = ((px >> 16) & 0xFF) as f32 * scan_mul * bar_boost;
                    let mut g = ((px >> 8) & 0xFF) as f32 * scan_mul * bar_boost;
                    let mut b = (px & 0xFF) as f32 * scan_mul * bar_boost;
                    // Subtle aperture grille tint
                    match x % 3 {
                        0 => r *= 1.06,
                        1 => g *= 1.08,
                        _ => b *= 1.05,
                    }
                    buf[row + x] = 0xFF00_0000
                        | ((r.min(255.0) as u32) << 16)
                        | ((g.min(255.0) as u32) << 8)
                        | (b.min(255.0) as u32);
                }
            }
            // Pronounced curved CRT glass vignette + green phosphor rim echo
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            let inv_w = 1.0 / cx.max(1.0);
            let inv_h = 1.0 / cy.max(1.0);
            for yy in 0..h {
                let dy = (yy as f32 - cy) * inv_h;
                let row = yy * w;
                for xx in 0..w {
                    let dx = (xx as f32 - cx) * inv_w;
                    let r2 = dx * dx + dy * dy;
                    let v = ((r2 - 0.42) * 0.58).clamp(0.0, 0.58);
                    if v > 0.01 {
                        let px = buf[row + xx];
                        let k = 1.0 - v;
                        let r = (((px >> 16) & 0xFF) as f32 * k) as u32;
                        let g = (((px >> 8) & 0xFF) as f32 * (k + 0.04 * v)) as u32;
                        let b = ((px & 0xFF) as f32 * k) as u32;
                        buf[row + xx] = 0xFF00_0000 | (r << 16) | (g.min(255) << 8) | b;
                    }
                }
            }
            let ph_col = (110, 255, 168);
            for x in 12..(wi - 12) {
                add_px(buf, w, h, x, 2, ph_col, 0.16);
                add_px(buf, w, h, x, hi - 3, ph_col, 0.14);
            }
        }
        DesignSkin::EditorialGlass => {
            // Crisp diagonal frosted sheen across upper-left glass
            let wf = w as f32;
            let hf = h as f32;
            let sheen_h = (hf * 0.44).round().max(18.0) as usize;
            for y in 0..sheen_h.min(h) {
                let ty = 1.0 - y as f32 / sheen_h.max(1) as f32;
                for x in 0..w {
                    let tx = x as f32 / wf.max(1.0);
                    let band = (-((tx + (y as f32 / hf) * 0.65 - 0.38) * 4.5).powi(2)).exp();
                    let a = ty * ty * 0.13 + band * 0.065;
                    add_px(buf, w, h, x as i32, y as i32, (255, 255, 255), a.min(0.19));
                }
            }
            // Refined double hairline glass bevel inset
            let ins = (5.0 * ctx.scale_f).round() as i32;
            for x in ins..(wi - ins) {
                blend_px(buf, w, h, x, ins, (255, 255, 255), 0.16);
                blend_px(buf, w, h, x, hi - ins - 1, (255, 255, 255), 0.08);
            }
            for y in ins..(hi - ins) {
                blend_px(buf, w, h, ins, y, (255, 255, 255), 0.10);
                blend_px(buf, w, h, wi - ins - 1, y, (255, 255, 255), 0.07);
            }
            // Editorial header hairline divider with delicate center accent notch
            let line_y = (37.0 * ctx.scale_f).round() as i32;
            if line_y < hi - 20 {
                let pad = (22.0 * ctx.scale_f).round() as i32;
                let mid = wi / 2;
                let notch = (16.0 * ctx.scale_f).round() as i32;
                for x in pad..(wi - pad) {
                    let in_notch = (x - mid).abs() <= notch;
                    if in_notch {
                        blend_px(buf, w, h, x, line_y, ctx.pal.accent, 0.55);
                    } else {
                        blend_px(buf, w, h, x, line_y, ctx.pal.text, 0.18);
                    }
                }
            }
        }
    }
}

fn hf_from(h: usize) -> f32 {
    h as f32
}

/// Polished ultra-thin Edge Aura ribbon anchored above taskbar (programmatic Ambilight).
pub fn draw_edge_aura(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    buf.fill(0);
    let wf = w as f32;
    let hf = h as f32;
    let pre_drop = ctx
        .ai
        .drop_eta_sec
        .filter(|e| (0.0..=3.5).contains(e))
        .map(|e| 1.0 - e / 3.5)
        .unwrap_or(0.0);
    let pulse = (0.48 + ctx.bass * 0.42 + ctx.ai.drop * 0.30 + ctx.ai.drop_flash * 0.42 + pre_drop * 0.32).clamp(0.0, 1.0);
    let dur = ctx.ai.track_dur_ms.max(1) as f32;
    let play_u = (ctx.ai.track_pos_ms as f32 / dur).clamp(0.0, 1.0);

    for x in 0..w {
        let u = x as f32 / wf;
        let sym = (u - 0.5).abs() * 2.0;
        let fidx = sym * (NUM_BANDS - 1) as f32;
        let i0 = fidx.floor() as usize;
        let i1 = (i0 + 1).min(NUM_BANDS - 1);
        let frac = fidx - i0 as f32;
        let amp = ctx.bands[i0] * (1.0 - frac) + ctx.bands[i1] * frac;
        let col = ctx.palette.sample_base_color(ctx.custom_colors, u, ctx.phase);
        let d_play = (u - play_u).abs();
        let play_glow = (-d_play * d_play * 1600.0).exp() * (0.42 + pre_drop * 0.40);
        let played_floor = if u <= play_u { 0.14 } else { 0.0 };
        let inten = ((0.20 + amp * 0.78 + played_floor) * pulse + play_glow).clamp(0.0, 1.0);
        let col_mix = lerp_rgb(col, (255, 240, 200), (play_glow * 0.7).clamp(0.0, 0.8));

        for y in 0..h {
            let v = (y as f32 + 0.5) / hf;
            let cov = (v * v * inten).clamp(0.0, 1.0);
            let a = (cov * 255.0).round() as u32;
            let pr = (col_mix.0 as f32 * cov).round() as u32;
            let pg = (col_mix.1 as f32 * cov).round() as u32;
            let pb = (col_mix.2 as f32 * cov).round() as u32;
            buf[y * w + x] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }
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
                lufs_db: -12.0,
                drop_eta_sec: Some(1.4),
                track_pos_ms: 45_000,
                track_dur_ms: 180_000,
                ..Default::default()
            },
            reactivity: SceneReactivity::default(),
            fx,
        }
    }

    #[test]
    fn upgraded_scenes_skins_and_timeline_render_cleanly() {
        let w = 520usize;
        let h = 220usize;
        let mut buf = vec![pack_px(10, 12, 18); w * h];
        let bands = [0.55f32; NUM_BANDS];
        let stereo: Vec<(f32, f32)> = (0..256)
            .map(|i| {
                let t = i as f32 * 0.08;
                (t.sin() * 0.6, (t + 0.9).sin() * 0.6)
            })
            .collect();
        let mut fx = FxState::new();
        fx.push_horizon_snapshot(&bands);
        let ctx = sample_ctx(&bands, &stereo, &fx);

        draw_ferrofluid(&mut buf, w, h, &ctx);
        draw_horizon(&mut buf, w, h, &ctx);
        draw_chladni(&mut buf, w, h, &ctx);
        draw_atmosphere(&mut buf, w, h, &ctx);
        draw_instrumental_bloom(&mut buf, (w, h), (260.0, 90.0), 1.0, 1.0, ctx.pal, 0.8);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::Default, &ctx);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::FieldInstrument, &ctx);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::RetroCrt, &ctx);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::EditorialGlass, &ctx);

        let tl = TimelineSnapshot {
            track_key: "a||b".to_string(),
            duration_ms: 180_000,
            bins: vec![(140, 90); 180],
            drop_markers_ms: vec![46_400],
            chorus_spans: vec![(45_000, 75_000)],
            instrumental_gaps: vec![(80_000, 92_000)],
        };
        draw_anticipation_timeline(&mut buf, w, h, 96, &tl, ctx.ai, ctx.pal, 0.0, None);
        draw_anticipation_timeline(&mut buf, w, h, 96, &tl, ctx.ai, ctx.pal, 1.0, Some(260));
        draw_speech_capsule(&mut buf, w, h, &ctx, 0.5);

        let seek = timeline_seek_ms(260, h as i32 - 14, w as i32, h as i32, 96, 180_000);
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
    }
}
