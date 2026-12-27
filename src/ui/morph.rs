use crate::render::sd_round_rect;
use crate::theme::WindowForm;
use std::f32::consts::PI;

/// Maximum transient canvas area allowed for a single-HWND morph (fits up to 2560x1440 monitors).
/// Cross-monitor transitions spanning more than this snap cleanly to avoid huge GDI allocations.
pub(super) const MAX_MORPH_PIXELS: i64 = 4_200_000;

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

/// Active transition between two `WindowForm` states rendered on a single fixed layered HWND.
pub(super) struct FormMorph {
    pub from_form: WindowForm,
    pub to_form: WindowForm,
    pub from_rect: FormRect,
    pub to_rect: FormRect,
    pub from_is_edge: bool,
    pub to_is_edge: bool,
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
        | (WindowForm::DynamicIsland, WindowForm::Card) => 0.40,
        (WindowForm::Card, WindowForm::EdgeAura) | (WindowForm::EdgeAura, WindowForm::Card) => 0.42,
        (WindowForm::DynamicIsland, WindowForm::EdgeAura)
        | (WindowForm::EdgeAura, WindowForm::DynamicIsland) => 0.46,
        _ => 0.36,
    }
}

#[inline]
fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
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
fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    1.0 - u * u * u
}

#[inline]
fn ease_out_quart(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    let u2 = u * u;
    1.0 - u2 * u2
}

/// Remaps normalized `t` into a delayed/compressed window `[start, end]` then applies cubic ease-in-out.
#[inline]
fn ease_window(t: f32, start: f32, end: f32) -> f32 {
    if end <= start + 1e-5 {
        return if t >= end { 1.0 } else { 0.0 };
    }
    ease_in_out_cubic(clamp01((t - start) / (end - start)))
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Asymmetric per-axis choreography so each transition flows like a physical object instead of a linear box slide:
/// - `Card -> Island`: pinches width quickly while gliding smoothly upward into a rounded pill.
/// - `Island -> EdgeAura`: drops downward first, then flares horizontally along the bottom edge.
/// - `EdgeAura -> Card`: gathers inward horizontally first, then lifts and opens into the card.
/// - Reverse paths mirror cleanly so cycling back feels equally intentional.
pub(super) fn sample_morph_rect(
    from: WindowForm,
    to: WindowForm,
    src: FormRect,
    dst: FormRect,
    t: f32,
) -> FormRect {
    let t = clamp01(t);
    if t <= 0.0 {
        return src;
    }
    if t >= 1.0 {
        return dst;
    }
    let (tx, ty, tw, th, tr) = match (from, to) {
        (WindowForm::Card, WindowForm::DynamicIsland) => (
            ease_in_out_cubic(t),
            ease_out_cubic(t),
            ease_out_quart(t),
            ease_window(t, 0.06, 0.96),
            ease_window(t, 0.0, 0.80),
        ),
        (WindowForm::DynamicIsland, WindowForm::Card) => (
            ease_in_out_cubic(t),
            ease_window(t, 0.04, 0.92),
            ease_window(t, 0.12, 1.0),
            ease_out_quart(t),
            ease_window(t, 0.10, 0.95),
        ),
        (WindowForm::DynamicIsland, WindowForm::EdgeAura) => (
            ease_window(t, 0.10, 1.0),
            ease_out_cubic(clamp01(t / 0.78)),
            ease_window(t, 0.24, 1.0),
            ease_window(t, 0.14, 0.92),
            ease_window(t, 0.22, 0.95),
        ),
        (WindowForm::EdgeAura, WindowForm::DynamicIsland) => (
            ease_window(t, 0.0, 0.74),
            ease_window(t, 0.18, 1.0),
            ease_window(t, 0.0, 0.68),
            ease_window(t, 0.12, 0.92),
            ease_window(t, 0.08, 0.86),
        ),
        (WindowForm::Card, WindowForm::EdgeAura) => (
            ease_window(t, 0.10, 1.0),
            ease_out_cubic(clamp01(t / 0.80)),
            ease_window(t, 0.20, 1.0),
            ease_out_quart(clamp01(t / 0.88)),
            ease_window(t, 0.16, 0.92),
        ),
        (WindowForm::EdgeAura, WindowForm::Card) => (
            ease_window(t, 0.0, 0.76),
            ease_window(t, 0.16, 1.0),
            ease_window(t, 0.0, 0.72),
            ease_window(t, 0.14, 0.96),
            ease_window(t, 0.10, 0.90),
        ),
        _ => {
            let e = ease_in_out_cubic(t);
            (e, e, e, e, e)
        }
    };
    let cx = lerp(src.cx(), dst.cx(), tx);
    let cy = lerp(src.cy(), dst.cy(), ty);
    let w = lerp(src.w, dst.w, tw);
    let h = lerp(src.h, dst.h, th);
    let r = lerp(src.r, dst.r, tr);
    FormRect::from_center(cx, cy, w, h, r)
}

#[inline]
fn crossfade_mix(t: f32) -> f32 {
    smoothstep(0.16, 0.84, t)
}

/// Computes the padded bounding box `(left, top, width, height)` containing both endpoints and
/// the transition glow halo. Returns `None` if the area exceeds `MAX_MORPH_PIXELS`.
pub(super) fn compute_morph_union(
    from_rect: FormRect,
    to_rect: FormRect,
    glow_pad: i32,
) -> Option<(i32, i32, i32, i32)> {
    let pad = glow_pad.max(0);
    let left = from_rect.x.min(to_rect.x).floor() as i32 - pad;
    let top = from_rect.y.min(to_rect.y).floor() as i32 - pad;
    let right = (from_rect.x + from_rect.w).max(to_rect.x + to_rect.w).ceil() as i32 + pad;
    let bottom = (from_rect.y + from_rect.h).max(to_rect.y + to_rect.h).ceil() as i32 + pad;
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
    pub rect: FormRect,
    pub t: f32,
    pub glow_pad: i32,
    pub from_pixels: &'a [u32],
    pub from_size: (usize, usize),
    pub from_is_edge: bool,
    pub to_pixels: &'a [u32],
    pub to_size: (usize, usize),
    pub to_is_edge: bool,
    pub accent: (u8, u8, u8),
    pub accent2: (u8, u8, u8),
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

    let mut out = [0.0f32; 4];
    let ch = |p: u32, s: u32| ((p >> s) & 0xFF) as f32;
    out[0] = ch(p00, 16) * w00 + ch(p10, 16) * w10 + ch(p01, 16) * w01 + ch(p11, 16) * w11;
    out[1] = ch(p00, 8) * w00 + ch(p10, 8) * w10 + ch(p01, 8) * w01 + ch(p11, 8) * w11;
    out[2] = ch(p00, 0) * w00 + ch(p10, 0) * w10 + ch(p01, 0) * w01 + ch(p11, 0) * w11;
    out[3] = ch(p00, 24) * w00 + ch(p10, 24) * w10 + ch(p01, 24) * w01 + ch(p11, 24) * w11;
    out
}

/// Samples a premultiplied layer mapped into the active morph rectangle.
/// For `EdgeAura`, pins vertically to the bottom edge so the aurora stays crisp instead of streaking vertically.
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
        // Keep ribbon unstretched near its natural height, anchored to the bottom of the morph rect.
        let natural_h = bh as f32;
        let max_stretch_h = natural_h * 1.6;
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

fn rect_to_canvas_bounds(
    rect: FormRect,
    pad: i32,
    origin: (i32, i32),
    canvas_size: (usize, usize),
) -> (usize, usize, usize, usize) {
    let (cw, ch) = canvas_size;
    let x0 = (rect.x.floor() as i32 - pad - origin.0).clamp(0, cw as i32) as usize;
    let y0 = (rect.y.floor() as i32 - pad - origin.1).clamp(0, ch as i32) as usize;
    let x1 = ((rect.x + rect.w).ceil() as i32 + pad - origin.0).clamp(0, cw as i32) as usize;
    let y1 = ((rect.y + rect.h).ceil() as i32 + pad - origin.1).clamp(0, ch as i32) as usize;
    (x0, y0, x1, y1)
}

/// Clears `prev_dirty`, renders the animated morph silhouette with Porter-Duff premultiplied
/// crossfade and an accent specular rim halo, and returns the combined upload dirty rect.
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

    let cur_dirty = rect_to_canvas_bounds(args.rect, args.glow_pad, args.canvas_origin, (cw, ch));
    let (x0, y0, x1, y1) = cur_dirty;
    if x1 <= x0 || y1 <= y0 {
        let upload = prev_dirty.unwrap_or((0, 0, 0, 0));
        *prev_dirty = None;
        return upload;
    }

    let t = clamp01(args.t);
    let mix = crossfade_mix(t);
    let inv_mix = 1.0 - mix;
    let bell = (PI * t).sin().clamp(0.0, 1.0);

    let sc = args.scale_f.max(0.75);
    let halo_w = (10.0 * sc).min(args.glow_pad.max(1) as f32);
    let rim_w = 1.65 * sc;

    let rect = args.rect;
    let local_x = rect.x - args.canvas_origin.0 as f32;
    let local_y = rect.y - args.canvas_origin.1 as f32;
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let cx = local_x + hw;
    let cy = local_y + hh;
    let r_shape = rect.r.clamp(0.0, hw.min(hh) * 0.98);
    let inv_w = 1.0 / rect.w.max(1.0);
    let inv_h = 1.0 / rect.h.max(1.0);

    // Fast interior box avoids calling sd_round_rect / sqrt inside deep opaque pixels.
    let safe_pad_x = r_shape + rim_w + 2.0;
    let safe_pad_y = r_shape.min(rim_w + 2.0) + 2.0;
    let inner_l = local_x + safe_pad_x;
    let inner_r = local_x + rect.w - safe_pad_x;
    let inner_t = local_y + safe_pad_y;
    let inner_b = local_y + rect.h - safe_pad_y;

    let a1r = args.accent.0 as f32;
    let a1g = args.accent.1 as f32;
    let a1b = args.accent.2 as f32;
    let a2r = args.accent2.0 as f32;
    let a2g = args.accent2.1 as f32;
    let a2b = args.accent2.2 as f32;

    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let v = ((py - local_y) * inv_h).clamp(0.0, 1.0);
        let row_off = y * cw;
        let in_y_deep = py > inner_t && py < inner_b && py > local_y + rim_w + 2.0 && py < local_y + rect.h - rim_w - 2.0;

        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let u = ((px - local_x) * inv_w).clamp(0.0, 1.0);

            if in_y_deep && px > inner_l && px < inner_r {
                let p_from = sample_layer_for_morph(
                    args.from_pixels,
                    args.from_size,
                    args.from_is_edge,
                    (u, v),
                    rect.h,
                );
                let p_to = sample_layer_for_morph(
                    args.to_pixels,
                    args.to_size,
                    args.to_is_edge,
                    (u, v),
                    rect.h,
                );
                let r = p_from[0] * inv_mix + p_to[0] * mix;
                let g = p_from[1] * inv_mix + p_to[1] * mix;
                let b = p_from[2] * inv_mix + p_to[2] * mix;
                let a = p_from[3] * inv_mix + p_to[3] * mix;
                canvas[row_off + x] = pack_premul_clamped(r, g, b, a);
                continue;
            }

            let d = sd_round_rect(px, py, cx, cy, hw, hh, r_shape);
            if d > halo_w {
                continue;
            }

            let gx = (u * 0.8 + v * 0.2).clamp(0.0, 1.0);
            let gr = lerp(a1r, a2r, gx);
            let gg = lerp(a1g, a2g, gx);
            let gb = lerp(a1b, a2b, gx);

            let cov = (0.5 - d).clamp(0.0, 1.0);
            let mut pr = 0.0f32;
            let mut pg = 0.0f32;
            let mut pb = 0.0f32;
            let mut pa = 0.0f32;

            if cov > 0.002 {
                let p_from = sample_layer_for_morph(
                    args.from_pixels,
                    args.from_size,
                    args.from_is_edge,
                    (u, v),
                    rect.h,
                );
                let p_to = sample_layer_for_morph(
                    args.to_pixels,
                    args.to_size,
                    args.to_is_edge,
                    (u, v),
                    rect.h,
                );
                pr = (p_from[0] * inv_mix + p_to[0] * mix) * cov;
                pg = (p_from[1] * inv_mix + p_to[1] * mix) * cov;
                pb = (p_from[2] * inv_mix + p_to[2] * mix) * cov;
                pa = (p_from[3] * inv_mix + p_to[3] * mix) * cov;
            }

            if bell > 0.004 {
                if d > 0.0 {
                    // Outer liquid accent bloom around the morphing silhouette (Porter-Duff over).
                    let fall = (1.0 - d / halo_w).clamp(0.0, 1.0);
                    let ha = fall * fall * 0.34 * bell;
                    let inv_ha = 1.0 - ha;
                    pr = gr * ha + pr * inv_ha;
                    pg = gg * ha + pg * inv_ha;
                    pb = gb * ha + pb * inv_ha;
                    pa = ha * 255.0 + pa * inv_ha;
                } else if d > -rim_w - 0.8 && cov > 0.002 {
                    // Crisp inner luminous border peaking at mid-transition.
                    let edge_f = (1.0 - (-d / (rim_w + 0.8)).clamp(0.0, 1.0)).powi(2);
                    let ra = (0.78 * bell * edge_f * cov).clamp(0.0, 1.0);
                    let inv_ra = 1.0 - ra;
                    pr = gr * ra + pr * inv_ra;
                    pg = gg * ra + pg * inv_ra;
                    pb = gb * ra + pb * inv_ra;
                    pa = (ra * 255.0 + pa * inv_ra).max(pa);
                }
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
                assert!((0.35..=0.55).contains(&dur));
                for i in 1..20 {
                    let t = i as f32 / 20.0;
                    let s = sample_morph_rect(ff, tf, fr, tr, t);
                    assert!(s.x.is_finite() && s.y.is_finite() && s.w >= 1.0 && s.h >= 1.0);
                    assert!(s.r >= 0.0 && s.r <= s.w.min(s.h) * 0.5);
                }
            }
        }
    }

    #[test]
    fn asymmetric_choreography_matches_intent() {
        let island = island_rect();
        let edge = edge_rect();
        let card = card_rect();

        // Island -> EdgeAura: drops downward faster than width expands at t = 0.30.
        let s1 = sample_morph_rect(WindowForm::DynamicIsland, WindowForm::EdgeAura, island, edge, 0.30);
        let y_prog = (s1.cy() - island.cy()) / (edge.cy() - island.cy());
        let w_prog = (s1.w - island.w) / (edge.w - island.w);
        assert!(y_prog > w_prog + 0.15, "y_prog={y_prog}, w_prog={w_prog}");

        // EdgeAura -> Card: gathers width faster than Y lifts off the bottom at t = 0.25.
        let s2 = sample_morph_rect(WindowForm::EdgeAura, WindowForm::Card, edge, card, 0.25);
        let w_gather = (s2.w - edge.w) / (card.w - edge.w);
        let y_lift = (s2.cy() - edge.cy()) / (card.cy() - edge.cy());
        assert!(w_gather > y_lift + 0.15, "w_gather={w_gather}, y_lift={y_lift}");
    }

    #[test]
    fn union_bounds_and_oversized_guard() {
        let u = compute_morph_union(card_rect(), island_rect(), 14);
        assert!(u.is_some());
        let (lx, ly, lw, lh) = u.unwrap_or((0, 0, 0, 0));
        assert!(lx <= 630 - 14);
        assert!(ly <= 10 - 14);
        assert!(lx + lw >= 630 + 660 + 14);
        assert!(ly + lh >= 720 + 250 + 14);

        let huge_a = FormRect::from_i32(0, 0, 3840, 2160, 0.0);
        let huge_b = FormRect::from_i32(3840, 0, 1920, 1080, 0.0);
        assert!(compute_morph_union(huge_a, huge_b, 14).is_none());
    }

    #[test]
    fn composite_preserves_premul_invariant_and_clears_prev_dirty() {
        let cw = 180;
        let ch = 120;
        let mut canvas = vec![0u32; cw * ch];
        let from_px = vec![0xFF40_80C0u32; 60 * 40];
        let to_px = vec![0x8020_6070u32; 80 * 20];
        let mut prev_dirty = None;

        for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let rect = FormRect::from_i32(
                (10.0 + t * 70.0) as i32,
                (15.0 + t * 50.0) as i32,
                (60.0 + t * 20.0) as i32,
                (40.0 - t * 20.0) as i32,
                10.0 * (1.0 - t),
            );
            let args = MorphCompositeArgs {
                canvas_origin: (0, 0),
                canvas_size: (cw, ch),
                rect,
                t,
                glow_pad: 12,
                from_pixels: &from_px,
                from_size: (60, 40),
                from_is_edge: false,
                to_pixels: &to_px,
                to_size: (80, 20),
                to_is_edge: true,
                accent: (90, 200, 255),
                accent2: (190, 120, 255),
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
        // Top-left pixel from t=0.0 rect must have been cleared once morph moved down-right.
        assert_eq!(canvas[20 * cw + 15], 0);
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
            rect: card_rect(),
            t: 0.5,
            glow_pad: 12,
            from_pixels: &[],
            from_size: (0, 0),
            from_is_edge: false,
            to_pixels: &[],
            to_size: (0, 0),
            to_is_edge: false,
            accent: (255, 255, 255),
            accent2: (100, 100, 255),
            scale_f: 1.0,
        };
        assert_eq!(composite_morph_frame(&mut tiny, &mut prev, &args), (0, 0, 0, 0));
    }
}
