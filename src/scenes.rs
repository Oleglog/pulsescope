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
    pub ai: VizAiFx,
    pub reactivity: SceneReactivity,
    pub fx: &'a FxState,
}

/// Returns the clickable bounding box `(left, top, right, bottom)` for the Anticipation Timeline.
pub fn anticipation_timeline_rect(w: i32, h: i32, dpi: i32) -> (i32, i32, i32, i32) {
    let s = |v: i32| (v * dpi + 48) / 96;
    let pad_x = s(22);
    let bar_h = s(18).max(14);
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

/// Organic ferrofluid liquid core driven independently by sub, kick, snare, and hi-hat rolls.
pub fn draw_ferrofluid(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let wf = w as f32;
    let hf = h as f32;
    let compact = hf < 150.0 * ctx.scale_f;
    let cx = wf * 0.5;
    let cy = hf * if compact { 0.56 } else { 0.54 };
    let min_dim = wf.min(hf);

    let sub_boost = ctx.bass * 0.24 + ctx.ai.drop * 0.16;
    let kick_boost = ctx.ai.kick_pulse * 0.20 * ctx.reactivity.kick_scale;
    let snare_rip = ctx.ai.snare_ripple * ctx.reactivity.snare_ripple;
    let base_r = min_dim * (0.21 + sub_boost * 0.22 + kick_boost * 0.18);
    let max_r = base_r * 1.95;

    let step: usize = if min_dim > 360.0 { 2 } else { 1 };
    let x0 = ((cx - max_r).floor() as i32).max(0) as usize;
    let x1 = ((cx + max_r).ceil() as i32).min(w as i32 - 1).max(0) as usize;
    let y0 = ((cy - max_r).floor() as i32).max(0) as usize;
    let y1 = ((cy + max_r).ceil() as i32).min(h as i32 - 1).max(0) as usize;

    let t = ctx.phase;
    let lobe_amp = 0.11 + ctx.bass * 0.12 + snare_rip * 0.14 + ctx.ai.drop * 0.10;
    let spikes = 0.04 + ctx.ai.hihat_roll * 0.09 * ctx.reactivity.hihat_spark;
    let shift = ctx.ai.chord_shift * 0.35 * ctx.reactivity.chord_hue_shift;

    // Precompute polar radius LUT for ultra-fast inner loop
    let mut r_lut = [base_r; 128];
    for (i, slot) in r_lut.iter_mut().enumerate() {
        let ang = (i as f32 / 128.0) * TAU;
        let bi = ((i * NUM_BANDS) / 128).min(NUM_BANDS - 1);
        let band_v = ctx.bands[bi];
        let wave = (ang * 3.0 + t * 1.4).sin() * 0.45
            + (ang * 5.0 - t * 2.1).cos() * 0.32
            + (ang * 8.0 + t * 3.7).sin() * (0.18 + snare_rip * 0.28);
        let fine = (ang * 13.0 - t * 5.2).sin() * spikes;
        *slot = base_r * (1.0 + wave * lobe_amp + band_v * 0.24 + fine);
    }

    let c_a = ctx.palette.sample_base_color(ctx.custom_colors, (0.15 + shift.sin() * 0.15).rem_euclid(1.0), t);
    let c_b = ctx.palette.sample_base_color(ctx.custom_colors, (0.55 + shift.cos() * 0.15).rem_euclid(1.0), t);
    let c_c = ctx.palette.sample_base_color(ctx.custom_colors, (0.88 + shift.sin() * 0.12).rem_euclid(1.0), t);
    let dark_core = lerp_rgb((8, 10, 16), c_a, 0.22);

    let mut y = y0;
    while y <= y1 {
        let dy = y as f32 + 0.5 - cy;
        let mut x = x0;
        while x <= x1 {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < max_r {
                let ang = dy.atan2(dx).rem_euclid(TAU);
                let fi = (ang / TAU) * 128.0;
                let i0 = fi.floor() as usize & 127;
                let i1 = (i0 + 1) & 127;
                let frac = fi - fi.floor();
                let surf_r = r_lut[i0] * (1.0 - frac) + r_lut[i1] * frac;
                let sd = dist - surf_r;

                if sd < 0.8 {
                    let norm_r = (dist / surf_r.max(1.0)).clamp(0.0, 1.0);
                    let nz = (1.0 - norm_r * norm_r).max(0.0).sqrt();
                    let nx = dx / surf_r.max(1.0);
                    let ny = dy / surf_r.max(1.0);
                    let lx = -0.45f32;
                    let ly = -0.58f32;
                    let lz = 0.68f32;
                    let diff = (nx * lx + ny * ly + nz * lz).max(0.0);
                    let spec = ((nx * -0.26 + ny * -0.34 + nz * 0.90).max(0.0)).powf(18.0);
                    let fresnel = (1.0 - nz).powf(2.4);

                    let rim_col = lerp_rgb(c_b, c_c, (ang / TAU + 0.15).rem_euclid(1.0));
                    let mut col = lerp_rgb(dark_core, rim_col, fresnel * 0.92 + diff * 0.24);
                    col = lerp_rgb(col, (255, 255, 255), spec * 0.85);
                    let cov = (0.8 - sd).clamp(0.0, 1.0);
                    for sy in 0..step {
                        for sx in 0..step {
                            blend_px(buf, w, h, (x + sx) as i32, (y + sy) as i32, col, cov);
                        }
                    }
                } else if sd < 18.0 * ctx.scale_f {
                    let halo = (1.0 - sd / (18.0 * ctx.scale_f)).powf(2.3)
                        * (0.28 + ctx.bass * 0.24 + ctx.ai.drop_flash * 0.22);
                    let glow_col = lerp_rgb(c_a, c_c, (ang / TAU).rem_euclid(1.0));
                    for sy in 0..step {
                        for sx in 0..step {
                            add_px(buf, w, h, (x + sx) as i32, (y + sy) as i32, glow_col, halo);
                        }
                    }
                }
            }
            x += step;
        }
        y += step;
    }

    // Orbiting liquid droplets reacting to hi-hats and drops
    let drop_n = 10usize;
    for i in 0..drop_n {
        let fi = i as f32 / drop_n as f32;
        let ang = fi * TAU + t * (0.9 + (i % 3) as f32 * 0.35);
        let orbit = base_r * (1.28 + 0.16 * (t * 1.8 + fi * 9.0).sin())
            + ctx.ai.hihat_roll * 16.0 * ctx.scale_f * ctx.reactivity.hihat_spark;
        let px = cx + ang.cos() * orbit;
        let py = cy + ang.sin() * orbit;
        let dr = (2.2 + ctx.bands[(i * 4) % NUM_BANDS] * 4.5 + ctx.ai.drop * 1.8) * ctx.scale_f;
        let col = ctx.palette.sample_base_color(ctx.custom_colors, fi, t);
        let bx0 = (px - dr - 2.0).floor() as i32;
        let bx1 = (px + dr + 2.0).ceil() as i32;
        let by0 = (py - dr - 2.0).floor() as i32;
        let by1 = (py + dr + 2.0).ceil() as i32;
        for pyi in by0..=by1 {
            let ddy = pyi as f32 + 0.5 - py;
            for pxi in bx0..=bx1 {
                let ddx = pxi as f32 + 0.5 - px;
                let dd = (ddx * ddx + ddy * ddy).sqrt() - dr;
                if dd < 1.0 {
                    blend_px(buf, w, h, pxi, pyi, shade_color(col, 0.85), (0.8 - dd).clamp(0.0, 1.0) * 0.92);
                } else if dd < 3.5 {
                    add_px(buf, w, h, pxi, pyi, col, (1.0 - dd / 3.5) * 0.25);
                }
            }
        }
    }
}

/// Scrolling perspective elevation isolines driven by spectrum history, melody pitch, buildup, and drop crests.
pub fn draw_horizon(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let wf = w as f32;
    let hf = h as f32;
    let lift = ctx.ai.buildup * 0.08 + ctx.ai.drop * 0.05;
    let horizon_y = hf * (0.44 - lift).clamp(0.28, 0.56);
    let bottom_y = hf * 0.96;

    // Subtle glowing horizon sun
    let sun_x = wf * 0.5;
    let sun_y = horizon_y + 4.0 * ctx.scale_f;
    let sun_r = (wf.min(hf) * 0.19 + ctx.bass * 12.0 * ctx.scale_f).max(20.0);
    let sy0 = (sun_y - sun_r).floor().max(0.0) as i32;
    let sy1 = horizon_y.ceil().min(hf - 1.0) as i32;
    let sx0 = (sun_x - sun_r).floor().max(0.0) as i32;
    let sx1 = (sun_x + sun_r).ceil().min(wf - 1.0) as i32;
    for y in sy0..=sy1 {
        let dy = y as f32 - sun_y;
        let vt = ((sun_y - y as f32) / sun_r).clamp(0.0, 1.0);
        let col = lerp_rgb(ctx.pal.stop_a, ctx.pal.stop_c, vt);
        // Classic subtle horizontal slices near bottom of sun
        if ((y as f32 / (4.5 * ctx.scale_f)).floor() as i32).rem_euclid(3) == 0 && vt < 0.45 {
            continue;
        }
        for x in sx0..=sx1 {
            let dx = x as f32 - sun_x;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < sun_r {
                let aa = (sun_r - dist).clamp(0.0, 1.0);
                add_px(buf, w, h, x, y, col, aa * (0.35 + ctx.bass * 0.25 + ctx.ai.drop_flash * 0.2));
            }
        }
    }

    let layers = ctx.fx.horizon_rows.len().min(12);
    if layers == 0 {
        return;
    }
    let cols = 40usize;
    let melody_x = ctx.ai.melody_pitch.clamp(0.05, 0.95);
    let pad_x = wf * 0.04;
    let span_w = (wf - pad_x * 2.0).max(20.0);

    for layer in (0..layers).rev() {
        let depth = 1.0 - (layer as f32 / layers.max(1) as f32);
        let persp = depth.powf(1.45);
        let base_y = horizon_y + (bottom_y - horizon_y) * persp;
        let ridge_h = (22.0 + 46.0 * persp) * ctx.scale_f * (0.85 + ctx.ai.drop * 0.45);
        let row_data = &ctx.fx.horizon_rows[layer];
        let col_t = (1.0 - depth).clamp(0.0, 1.0);
        let line_col = shade_color(
            ctx.palette
                .sample_base_color(ctx.custom_colors, col_t, ctx.phase),
            0.35 + depth * 0.65,
        );
        let alpha = (0.28 + depth * 0.68).clamp(0.18, 0.96);

        let mut prev_pt = (pad_x, base_y);
        for c in 0..=cols {
            let u = c as f32 / cols as f32;
            let x = pad_x + u * span_w;
            let fidx = u * (NUM_BANDS - 1) as f32;
            let i0 = fidx.floor() as usize;
            let i1 = (i0 + 1).min(NUM_BANDS - 1);
            let frac = fidx - i0 as f32;
            let amp = row_data[i0] * (1.0 - frac) + row_data[i1] * frac;
            let peak_dist = (u - melody_x).abs();
            let melody_ridge = (-peak_dist * peak_dist * 32.0).exp() * (0.20 + ctx.ai.kick_pulse * 0.35);
            let edge_env = (u * PI).sin().powf(0.45);
            let y = (base_y - (amp * 0.90 + melody_ridge) * ridge_h * edge_env).clamp(4.0, hf - 2.0);
            let cur_pt = (x, y);
            if c > 0 {
                draw_line_aa(buf, (w, h), prev_pt, cur_pt, line_col, alpha, false);
                if depth > 0.45 {
                    draw_line_aa(
                        buf,
                        (w, h),
                        (prev_pt.0, prev_pt.1 + 1.0),
                        (cur_pt.0, cur_pt.1 + 1.0),
                        line_col,
                        alpha * 0.28,
                        true,
                    );
                }
            }
            prev_pt = cur_pt;
        }
    }
}

/// Real stereo XY vectorscope (L/R goniometer) layered over acoustic Chladni nodal patterns.
pub fn draw_chladni(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    let wf = w as f32;
    let hf = h as f32;
    let cx = wf * 0.5;
    let cy = hf * 0.54;
    let min_dim = wf.min(hf);
    let side = (min_dim * 0.80).max(60.0);
    let half = side * 0.5;

    let n = ctx.fx.chladni_n;
    let m = ctx.fx.chladni_m;
    let step: usize = if side > 260.0 { 2 } else { 1 };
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
    let line_w = 0.08 + ctx.bass * 0.08 + ctx.ai.drop * 0.05;

    let mut y = y0;
    while y <= y1 {
        let ny = (y as f32 + 0.5 - cy) / half;
        let mut x = x0;
        while x <= x1 {
            let nx = (x as f32 + 0.5 - cx) / half;
            let rad2 = nx * nx + ny * ny;
            if rad2 <= 1.0 {
                let f = (n * PI * nx).cos() * (m * PI * ny).cos()
                    - (m * PI * nx).cos() * (n * PI * ny).cos();
                let d = f.abs();
                if d < line_w {
                    let fade = (1.0 - rad2).powf(0.55);
                    let intensity = (1.0 - d / line_w) * fade * (0.34 + ctx.bass * 0.28 + ctx.ai.drop_flash * 0.24);
                    for sy in 0..step {
                        for sx in 0..step {
                            add_px(buf, w, h, (x + sx) as i32, (y + sy) as i32, base_col, intensity);
                        }
                    }
                }
            }
            x += step;
        }
        y += step;
    }

    // Subtle circular goniometer reticle
    let reticle_col = lerp_rgb(ctx.pal.border, ctx.pal.accent, 0.28);
    let segs = 72usize;
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * TAU;
        let rx = (cx + a.cos() * half).round() as i32;
        let ry = (cy + a.sin() * half).round() as i32;
        blend_px(buf, w, h, rx, ry, reticle_col, 0.28);
    }

    // Real stereo XY Lissajous trace rotated 45 deg so mono is vertical and stereo opens wide
    if ctx.stereo.len() >= 2 {
        let gain = half * (1.25 + ctx.bass * 0.45);
        let trace_col = shade_color(ctx.pal.accent, 0.92);
        let glow_col = ctx.pal.stop_c;
        let mut prev: Option<(f32, f32)> = None;
        let stride = (ctx.stereo.len() / 220).max(1);
        for (i, &(l, r)) in ctx.stereo.iter().step_by(stride).enumerate() {
            let side_v = (l - r) * FRAC_1_SQRT_2;
            let mid_v = (l + r) * FRAC_1_SQRT_2;
            let px = (cx + side_v * gain).clamp(cx - half, cx + half);
            let py = (cy - mid_v * gain).clamp(cy - half, cy + half);
            if let Some(p0) = prev {
                let age = i as f32 / (ctx.stereo.len() / stride).max(1) as f32;
                draw_line_aa(buf, (w, h), p0, (px, py), glow_col, 0.14 + age * 0.26, true);
                draw_line_aa(buf, (w, h), p0, (px, py), trace_col, 0.25 + age * 0.55, true);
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
        // Rising buildup sparks
        let alpha = (ctx.ai.buildup * 0.55 * intensity).clamp(0.0, 0.65);
        for (i, drop) in ctx.fx.rain.iter().enumerate() {
            let px = drop.0 * wf;
            let py = (1.0 - drop.1) * hf;
            let col = lerp_rgb(ctx.pal.accent, ctx.pal.stop_c, (i as f32 * 0.17).rem_euclid(1.0));
            draw_line_aa(buf, (w, h), (px, py), (px + 1.5, py + 7.0 * ctx.scale_f), col, alpha, true);
        }
    } else if ctx.ai.drop < 0.25 {
        // Calm gentle rain / floating atmospheric dust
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
        let burst = (ctx.ai.drop_flash * 0.16 * ctx.reactivity.drop_flash * intensity).clamp(0.0, 0.28);
        let flash_col = lerp_rgb(ctx.pal.accent, (255, 255, 255), 0.55);
        let cy = hf * 0.5;
        let cx = wf * 0.5;
        let r = wf.min(hf) * (0.18 + (1.0 - ctx.ai.drop_flash) * 0.42);
        let segs = 48usize;
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * TAU;
            let rx = (cx + a.cos() * r).round() as i32;
            let ry = (cy + a.sin() * r).round() as i32;
            add_px(buf, w, h, rx, ry, flash_col, burst);
        }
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
    let (w, h) = dims;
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
        for i in 0..24 {
            let a = (i as f32 / 24.0) * TAU;
            let x = (px + a.cos() * base_r * 0.45).round() as i32;
            let y = (py + a.sin() * base_r * 0.45).round() as i32;
            add_px(buf, w, h, x, y, col, 0.24 * f);
        }
    }
}

/// Draws the Anticipation Timeline (seismograph + chorus ribbons + drop markers + burning drop fuse).
pub fn draw_anticipation_timeline(
    buf: &mut [u32],
    w: usize,
    h: usize,
    dpi: i32,
    timeline: &TimelineSnapshot,
    ai: VizAiFx,
    pal: Palette,
) {
    if h < 110 {
        return;
    }
    let (l, t, r, b) = anticipation_timeline_rect(w as i32, h as i32, dpi);
    let tw = (r - l).max(1) as f32;
    let cy = (t + b) as f32 * 0.5;
    let half_h = ((b - t) as f32 * 0.46).max(3.0);
    let dur = timeline.duration_ms.max(ai.track_dur_ms).max(1) as f32;
    let play_frac = (ai.track_pos_ms as f32 / dur).clamp(0.0, 1.0);
    let play_x = l as f32 + play_frac * tw;

    // Track base groove
    for x in l..=r {
        blend_px(buf, w, h, x, cy as i32, pal.border, 0.34);
    }

    // Chorus highlight spans & subtle instrumental breaks
    for &(s, e) in &timeline.chorus_spans {
        let x0 = (l as f32 + (s as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        let x1 = (l as f32 + (e as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        for x in x0..=x1 {
            add_px(buf, w, h, x, cy as i32, pal.stop_b, 0.35);
            add_px(buf, w, h, x, cy as i32 - 1, pal.stop_b, 0.16);
            add_px(buf, w, h, x, cy as i32 + 1, pal.stop_b, 0.16);
        }
    }
    for &(s, e) in &timeline.instrumental_gaps {
        let x0 = (l as f32 + (s as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        let x1 = (l as f32 + (e as f32 / dur).clamp(0.0, 1.0) * tw).round() as i32;
        for x in x0..=x1 {
            blend_px(buf, w, h, x, cy as i32 + 2, pal.stop_c, 0.22);
        }
    }

    // Seismograph energy silhouette from persistent track memory
    let bins_len = timeline.bins.len();
    if bins_len > 0 {
        for x in l..=r {
            let u = (x - l) as f32 / tw;
            let idx = ((u * (bins_len - 1) as f32).round() as usize).min(bins_len - 1);
            let (e_u8, d_u8) = timeline.bins[idx];
            if e_u8 == 0 && d_u8 == 0 {
                continue;
            }
            let amp = (e_u8 as f32 / 255.0).max(0.10);
            let span = (amp * half_h).round() as i32;
            let passed = u <= play_frac;
            let col = if passed {
                pal.accent
            } else {
                lerp_rgb(pal.muted, pal.stop_c, d_u8 as f32 / 255.0)
            };
            let a = if passed { 0.72 } else { 0.38 };
            for dy in -span..=span {
                blend_px(buf, w, h, x, cy as i32 + dy, col, a);
            }
        }
    } else if play_x > l as f32 {
        // First-listen progress bar before memory accumulates
        for x in l..=(play_x as i32).min(r) {
            blend_px(buf, w, h, x, cy as i32, pal.accent, 0.75);
            blend_px(buf, w, h, x, cy as i32 - 1, pal.accent, 0.45);
        }
    }

    // Drop marker spikes
    for &dm in &timeline.drop_markers_ms {
        let u = (dm as f32 / dur).clamp(0.0, 1.0);
        let dx = (l as f32 + u * tw).round() as i32;
        let spike_col = lerp_rgb(pal.stop_c, (255, 255, 255), 0.45);
        for dy in -(half_h.ceil() as i32 + 2)..=(half_h.ceil() as i32 + 1) {
            add_px(buf, w, h, dx, cy as i32 + dy, spike_col, 0.75);
        }
    }

    // Burning anticipation fuse during the final 3.2s before a known drop
    if let Some(eta) = ai.drop_eta_sec {
        if (0.0..=3.2).contains(&eta) {
            let urgency = (1.0 - eta / 3.2).clamp(0.0, 1.0);
            let target_x = (play_x + (eta * 1000.0 / dur) * tw).clamp(l as f32, r as f32);
            let fx0 = play_x.min(target_x) as i32;
            let fx1 = play_x.max(target_x) as i32;
            let fuse_col = lerp_rgb(pal.stop_b, (255, 232, 160), urgency);
            for x in fx0..=fx1 {
                add_px(buf, w, h, x, cy as i32, fuse_col, 0.55 + urgency * 0.45);
                add_px(buf, w, h, x, cy as i32 - 1, fuse_col, 0.25 + urgency * 0.35);
                add_px(buf, w, h, x, cy as i32 + 1, fuse_col, 0.25 + urgency * 0.35);
            }
        }
    }

    // Playhead cursor dot
    let px_i = play_x.round() as i32;
    for dy in -3i32..=3 {
        blend_px(buf, w, h, px_i, cy as i32 + dy, (255, 255, 255), 0.92);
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
    let cy = hf * 0.48;
    let pad_x = wf * 0.14;
    let span_w = (wf - pad_x * 2.0).max(20.0);
    let voice_level = (ctx.ai.silero_prob * 0.7 + ctx.bass * 0.5 + 0.12).clamp(0.1, 1.0);

    // Subtle dark veil to calm music scene during speech morph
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

    // Minimal breathing vocal capsule bars
    let bars = 28usize;
    let slot = span_w / bars as f32;
    let max_h = (hf * 0.22).max(12.0 * ctx.scale_f);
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

/// Applies design-language styling overlays (`FieldInstrument`, `RetroCrt`, `EditorialGlass`).
pub fn draw_skin_overlay(
    buf: &mut [u32],
    w: usize,
    h: usize,
    skin: DesignSkin,
    ctx: &SceneDrawCtx<'_>,
) {
    match skin {
        DesignSkin::Default => {}
        DesignSkin::FieldInstrument => {
            // Subtle inner technical bezel + hardware analog VU meter arc when wide enough
            let frame = (92, 96, 108);
            let ins = (6.0 * ctx.scale_f).round() as i32;
            for x in ins..(w as i32 - ins) {
                blend_px(buf, w, h, x, ins, frame, 0.28);
                blend_px(buf, w, h, x, h as i32 - ins - 1, frame, 0.28);
            }
            // Corner micro fasteners
            for (fx, fy) in [
                (ins + 8, ins + 8),
                (w as i32 - ins - 9, ins + 8),
                (ins + 8, h as i32 - ins - 9),
                (w as i32 - ins - 9, h as i32 - ins - 9),
            ] {
                for oy in -2i32..=2 {
                    for ox in -2i32..=2 {
                        if ox * ox + oy * oy <= 4 {
                            blend_px(buf, w, h, fx + ox, fy + oy, (140, 146, 160), 0.35);
                        }
                    }
                }
            }
            // Analog VU needle dial on bottom-left (aesthetic instrument accent)
            if w as f32 >= 440.0 * ctx.scale_f && h as f32 >= 150.0 * ctx.scale_f {
                let dcx = 54.0 * ctx.scale_f;
                let dcy = h as f32 - 34.0 * ctx.scale_f;
                let r = 28.0 * ctx.scale_f;
                for i in 0..=30 {
                    let frac = i as f32 / 30.0;
                    let ang = -PI * 0.80 + frac * (PI * 0.60);
                    let col = if frac > 0.78 { (248, 113, 113) } else { (226, 232, 240) };
                    let x = (dcx + ang.cos() * r).round() as i32;
                    let y = (dcy + ang.sin() * r).round() as i32;
                    blend_px(buf, w, h, x, y, col, 0.52);
                }
                let vu = ((ctx.ai.lufs_db + 42.0) / 38.0).clamp(0.0, 1.0);
                let n_ang = -PI * 0.80 + vu * (PI * 0.60);
                draw_line_aa(
                    buf,
                    (w, h),
                    (dcx, dcy),
                    (dcx + n_ang.cos() * (r - 2.0), dcy + n_ang.sin() * (r - 2.0)),
                    (251, 146, 60),
                    0.92,
                    false,
                );
            }
        }
        DesignSkin::RetroCrt => {
            // Subtle CRT horizontal scanlines + warm phosphor corner vignette
            let step = (2.0 * ctx.scale_f).round().max(2.0) as usize;
            let mut y = 0usize;
            while y < h {
                let row = y * w;
                for px in &mut buf[row..row + w] {
                    let r = (((*px >> 16) & 0xFF) * 226) >> 8;
                    let g = (((*px >> 8) & 0xFF) * 232) >> 8;
                    let b = ((*px & 0xFF) * 222) >> 8;
                    *px = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                }
                y += step;
            }
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            let inv_w = 1.0 / cx.max(1.0);
            let inv_h = 1.0 / cy.max(1.0);
            for yy in 0..h {
                let dy = (yy as f32 - cy) * inv_h;
                let row = yy * w;
                for xx in 0..w {
                    let dx = (xx as f32 - cx) * inv_w;
                    let v = ((dx * dx + dy * dy) - 0.55).clamp(0.0, 1.0) * 0.34;
                    if v > 0.01 {
                        let px = buf[row + xx];
                        let k = 1.0 - v;
                        let r = (((px >> 16) & 0xFF) as f32 * k) as u32;
                        let g = (((px >> 8) & 0xFF) as f32 * k) as u32;
                        let b = ((px & 0xFF) as f32 * k) as u32;
                        buf[row + xx] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                    }
                }
            }
        }
        DesignSkin::EditorialGlass => {
            // Refined top glass sheen & delicate hairline under header
            let sheen_h = (h as f32 * 0.28).round().max(12.0) as usize;
            for y in 0..sheen_h.min(h) {
                let t = 1.0 - y as f32 / sheen_h.max(1) as f32;
                let a = t * t * 0.09;
                for x in 0..w {
                    add_px(buf, w, h, x as i32, y as i32, (255, 255, 255), a);
                }
            }
            let line_y = (36.0 * ctx.scale_f).round() as i32;
            if line_y < h as i32 - 20 {
                let pad = (22.0 * ctx.scale_f).round() as i32;
                for x in pad..(w as i32 - pad) {
                    blend_px(buf, w, h, x, line_y, ctx.pal.text, 0.14);
                }
            }
        }
    }
}

/// Ultra-thin Edge Aura ribbon anchored above taskbar (programmatic Ambilight).
pub fn draw_edge_aura(buf: &mut [u32], w: usize, h: usize, ctx: &SceneDrawCtx<'_>) {
    buf.fill(0);
    let wf = w as f32;
    let hf = h as f32;
    let pulse = (0.45 + ctx.bass * 0.45 + ctx.ai.drop * 0.35 + ctx.ai.drop_flash * 0.45).clamp(0.0, 1.0);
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
        let play_glow = if (u - play_u).abs() < 0.012 { 0.35 } else { 0.0 };
        let inten = ((0.22 + amp * 0.78) * pulse + play_glow).clamp(0.0, 1.0);

        for y in 0..h {
            let v = (y as f32 + 0.5) / hf;
            let cov = (v * v * inten).clamp(0.0, 1.0);
            let a = (cov * 255.0).round() as u32;
            let pr = (col.0 as f32 * cov).round() as u32;
            let pg = (col.1 as f32 * cov).round() as u32;
            let pb = (col.2 as f32 * cov).round() as u32;
            buf[y * w + x] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }
}

/// Converts opaque/black-background frame pixels to luminance-driven premultiplied alpha for Ghost mode.
pub fn apply_ghost_luminance_alpha(buf: &mut [u32], w: usize, h: usize) {
    let total = w * h;
    for px in buf.iter_mut().take(total) {
        let r = (*px >> 16) & 0xFF;
        let g = (*px >> 8) & 0xFF;
        let b = *px & 0xFF;
        let max_c = r.max(g).max(b);
        if max_c <= 4 {
            *px = 0;
        } else {
            let a = ((max_c as f32 / 255.0).powf(0.75) * 255.0).round().clamp(0.0, 255.0) as u32;
            let af = a as f32 / 255.0;
            let pr = (r as f32 * af).round().min(255.0) as u32;
            let pg = (g as f32 * af).round().min(255.0) as u32;
            let pb = (b as f32 * af).round().min(255.0) as u32;
            *px = (a << 24) | (pr << 16) | (pg << 8) | pb;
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
    fn new_scenes_render_without_panic() {
        let w = 480usize;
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
        draw_instrumental_bloom(&mut buf, (w, h), (240.0, 90.0), 1.0, 1.0, ctx.pal, 0.8);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::FieldInstrument, &ctx);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::RetroCrt, &ctx);
        draw_skin_overlay(&mut buf, w, h, DesignSkin::EditorialGlass, &ctx);

        let tl = TimelineSnapshot {
            track_key: "a||b".to_string(),
            duration_ms: 180_000,
            bins: vec![(140, 90); 180],
            drop_markers_ms: vec![46_400],
            chorus_spans: vec![(45_000, 75_000)],
            instrumental_gaps: vec![],
        };
        draw_anticipation_timeline(&mut buf, w, h, 96, &tl, ctx.ai, ctx.pal);
        draw_speech_capsule(&mut buf, w, h, &ctx, 0.5);

        let seek = timeline_seek_ms(240, h as i32 - 12, w as i32, h as i32, 96, 180_000);
        assert!(seek.is_some_and(|ms| (80_000..=100_000).contains(&ms)));
    }

    #[test]
    fn ghost_alpha_and_edge_aura_work() {
        let mut buf = vec![0u32; 320 * 16];
        let bands = [0.6f32; NUM_BANDS];
        let fx = FxState::new();
        let ctx = sample_ctx(&bands, &[], &fx);
        draw_edge_aura(&mut buf, 320, 16, &ctx);
        assert!((buf[15 * 320 + 160] >> 24) > 0);

        let mut ghost = vec![pack_px(0, 0, 0), pack_px(255, 128, 64)];
        apply_ghost_luminance_alpha(&mut ghost, 2, 1);
        assert_eq!(ghost[0], 0);
        assert_eq!((ghost[1] >> 24) & 0xFF, 255);
    }
}
