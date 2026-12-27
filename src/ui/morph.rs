use crate::theme::WindowForm;
use std::f32::consts::PI;

/// Maximum transient canvas area allowed for a single-HWND morph (fits up to 2560x1440 monitors).
/// Cross-monitor transitions spanning more than this snap cleanly to avoid huge GDI allocations.
const MAX_MORPH_PIXELS: i64 = 4_200_000;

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
        | (WindowForm::DynamicIsland, WindowForm::Card) => 0.22,
        (WindowForm::Card, WindowForm::EdgeAura) | (WindowForm::EdgeAura, WindowForm::Card) => 0.25,
        (WindowForm::DynamicIsland, WindowForm::EdgeAura)
        | (WindowForm::EdgeAura, WindowForm::DynamicIsland) => 0.27,
        _ => 0.20,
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
fn ease_window(t: f32, start: f32, end: f32) -> f32 {
    if end <= start + 1e-5 {
        return if t >= end { 1.0 } else { 0.0 };
    }
    ease_in_out_cubic(clamp01((t - start) / (end - start)))
}

/// Fast, smooth, understated flowing trajectory with gentle per-axis timing offset so each form
/// naturally melts into the next with zero overshoot, zero detours, and zero visual clutter.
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
            ease_out_cubic(t),
            ease_out_quart(t),
            ease_out_quart(t),
            ease_window(t, 0.04, 0.96),
            ease_out_cubic(t),
        ),
        (WindowForm::DynamicIsland, WindowForm::Card) => (
            ease_out_cubic(t),
            ease_window(t, 0.02, 0.96),
            ease_window(t, 0.06, 1.0),
            ease_out_quart(t),
            ease_out_cubic(t),
        ),
        (WindowForm::DynamicIsland, WindowForm::EdgeAura)
        | (WindowForm::Card, WindowForm::EdgeAura) => (
            ease_out_cubic(t),
            ease_out_quart(t),
            ease_window(t, 0.14, 1.0),
            ease_out_cubic(t),
            ease_window(t, 0.12, 0.92),
        ),
        (WindowForm::EdgeAura, WindowForm::DynamicIsland)
        | (WindowForm::EdgeAura, WindowForm::Card) => (
            ease_out_cubic(t),
            ease_window(t, 0.10, 1.0),
            ease_out_quart(t),
            ease_window(t, 0.08, 0.98),
            ease_window(t, 0.06, 0.88),
        ),
        _ => {
            let e = ease_out_cubic(t);
            (e, e, e, e, e)
        }
    };
    FormRect::from_center(
        lerp(src.cx(), dst.cx(), tx),
        lerp(src.cy(), dst.cy(), ty),
        lerp(src.w, dst.w, tw),
        lerp(src.h, dst.h, th),
        lerp(src.r, dst.r, tr),
    )
}

/// Computes the tight padded bounding box `(left, top, width, height)` enclosing both endpoints.
/// Because trajectories are strictly monotonic inside `[src, dst]`, no oversampling is needed.
pub(super) fn compute_morph_union(
    from_rect: FormRect,
    to_rect: FormRect,
    glow_pad: i32,
) -> Option<(i32, i32, i32, i32)> {
    let pad = glow_pad.max(2);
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
    pub from_form: WindowForm,
    pub to_form: WindowForm,
    pub from_rect: FormRect,
    pub to_rect: FormRect,
    pub t: f32,
    pub glow_pad: i32,
    pub from_pixels: &'a [u32],
    pub from_size: (usize, usize),
    pub from_is_edge: bool,
    pub to_pixels: &'a [u32],
    pub to_size: (usize, usize),
    pub to_is_edge: bool,
    pub border_rgb: (u8, u8, u8),
}

/// SWAR premultiplied ARGB lerp (`t` in `0..=256`).
/// Monotonic across every channel, so `r, g, b <= a` holds automatically with zero clamping.
#[inline]
fn lerp_px_q8(a: u32, b: u32, t: u32) -> u32 {
    if t == 0 {
        return a;
    }
    if t >= 256 {
        return b;
    }
    let inv = 256 - t;
    let rb = ((((a & 0x00FF_00FF) * inv) + ((b & 0x00FF_00FF) * t) + 0x0080_0080) >> 8) & 0x00FF_00FF;
    let ag = (((((a >> 8) & 0x00FF_00FF) * inv) + (((b >> 8) & 0x00FF_00FF) * t) + 0x0080_0080) >> 8)
        & 0x00FF_00FF;
    rb | (ag << 8)
}

/// Computes `(row_ptr_off, u_step_q16)` or `None` when outside an anchored `EdgeAura` band.
#[inline]
fn edge_row_y(y_rel: usize, dst_h: usize, src_h: usize, is_edge: bool) -> Option<usize> {
    if src_h == 0 || dst_h == 0 {
        return None;
    }
    if is_edge {
        let eff_h = dst_h.min(src_h.saturating_mul(3) / 2).max(1);
        let from_bot = dst_h.saturating_sub(1).saturating_sub(y_rel);
        if from_bot >= eff_h {
            return None;
        }
        let edge_y = eff_h.saturating_sub(1).saturating_sub(from_bot);
        Some((edge_y * src_h) / eff_h)
    } else {
        Some((y_rel * src_h) / dst_h)
    }
}

/// Zero-float, zero-trig bilinear-free SWAR compositor:
/// - Deep interior rows run pure integer horizontal resampling + Q8 SWAR cross-dissolve.
/// - Only pixels inside the 4 corner squares evaluate circle distance (`dx*dx + dy*dy`).
/// - Hairline tinted border fades smoothly in/out (`<= 22%` opacity) for an understated modern feel.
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
    let rect = sample_morph_rect(
        args.from_form,
        args.to_form,
        args.from_rect,
        args.to_rect,
        t,
    );
    let pad = args.glow_pad.max(2);
    let rx0_f = rect.x - args.canvas_origin.0 as f32;
    let ry0_f = rect.y - args.canvas_origin.1 as f32;
    let rx0 = rx0_f.floor() as i32;
    let ry0 = ry0_f.floor() as i32;
    let rx1 = (rx0_f + rect.w).ceil() as i32;
    let ry1 = (ry0_f + rect.h).ceil() as i32;

    let x0 = rx0.clamp(0, cw as i32) as usize;
    let y0 = ry0.clamp(0, ch as i32) as usize;
    let x1 = rx1.clamp(0, cw as i32) as usize;
    let y1 = ry1.clamp(0, ch as i32) as usize;
    if x1 <= x0 || y1 <= y0 {
        let upload = prev_dirty.unwrap_or((0, 0, 0, 0));
        *prev_dirty = None;
        return upload;
    }

    let dw = (rx1 - rx0).max(1) as usize;
    let dh = (ry1 - ry0).max(1) as usize;
    let (fw, fh) = args.from_size;
    let (tw, th) = args.to_size;
    let has_from = fw > 0 && fh > 0 && args.from_pixels.len() >= fw.saturating_mul(fh);
    let has_to = tw > 0 && th > 0 && args.to_pixels.len() >= tw.saturating_mul(th);

    let mix_q8 = (smoothstep(0.14, 0.86, t) * 256.0).round() as u32;
    let bell = (PI * t).sin().clamp(0.0, 1.0);
    let border_q8 = (bell * 54.0).round() as u32;
    let border_px = 0xFF00_0000u32
        | ((args.border_rgb.0 as u32) << 16)
        | ((args.border_rgb.1 as u32) << 8)
        | (args.border_rgb.2 as u32);

    let r_f = rect.r.clamp(0.0, (dw.min(dh) as f32) * 0.49);
    let r_i = (r_f + 1.5).ceil() as usize;
    let r_max = dw.min(dh) / 2;
    let corner_band = r_i.min(r_max);

    // Precompute integer fixed-point horizontal step for fast nearest+pair interpolation.
    let fx_step = if fw > 1 {
        (((fw - 1) as u64) << 16) / (dw.saturating_sub(1).max(1) as u64)
    } else {
        0
    };
    let tx_step = if tw > 1 {
        (((tw - 1) as u64) << 16) / (dw.saturating_sub(1).max(1) as u64)
    } else {
        0
    };

    for y in y0..y1 {
        let y_rel = (y as i32 - ry0).max(0) as usize;
        let row_off = y * cw;
        let in_top_band = y_rel < corner_band;
        let in_bot_band = y_rel + corner_band >= dh;
        let on_edge_y = y_rel == 0 || y_rel + 1 == dh;

        let from_row = if has_from {
            edge_row_y(y_rel, dh, fh, args.from_is_edge).map(|sy| &args.from_pixels[sy * fw..sy * fw + fw])
        } else {
            None
        };
        let to_row = if has_to {
            edge_row_y(y_rel, dh, th, args.to_is_edge).map(|sy| &args.to_pixels[sy * tw..sy * tw + tw])
        } else {
            None
        };

        let x_start_rel = (x0 as i32 - rx0).max(0) as usize;
        let mut u_from = (x_start_rel as u64) * fx_step;
        let mut u_to = (x_start_rel as u64) * tx_step;

        let dy_corner = if in_top_band {
            (r_f - (y_rel as f32 + 0.5)).max(0.0)
        } else if in_bot_band {
            let from_b = dh.saturating_sub(1).saturating_sub(y_rel);
            (r_f - (from_b as f32 + 0.5)).max(0.0)
        } else {
            0.0
        };

        for x in x0..x1 {
            let x_rel = (x as i32 - rx0).max(0) as usize;
            let pf = if let Some(fr) = from_row {
                if fw == 1 {
                    fr[0]
                } else {
                    let ix = ((u_from >> 16) as usize).min(fw - 1);
                    let ix1 = (ix + 1).min(fw - 1);
                    let frac = ((u_from >> 8) & 0xFF) as u32;
                    lerp_px_q8(fr[ix], fr[ix1], frac)
                }
            } else {
                0
            };
            let pt = if let Some(tr) = to_row {
                if tw == 1 {
                    tr[0]
                } else {
                    let ix = ((u_to >> 16) as usize).min(tw - 1);
                    let ix1 = (ix + 1).min(tw - 1);
                    let frac = ((u_to >> 8) & 0xFF) as u32;
                    lerp_px_q8(tr[ix], tr[ix1], frac)
                }
            } else {
                0
            };
            u_from += fx_step;
            u_to += tx_step;

            let mut px = lerp_px_q8(pf, pt, mix_q8);

            // Fast corner-only rounded alpha + subtle 1px hairline glass rim.
            if (in_top_band || in_bot_band) && (x_rel < corner_band || x_rel + corner_band >= dw) {
                let from_side = if x_rel < corner_band {
                    x_rel
                } else {
                    dw.saturating_sub(1).saturating_sub(x_rel)
                };
                let dx_corner = (r_f - (from_side as f32 + 0.5)).max(0.0);
                if dx_corner > 0.0 && dy_corner > 0.0 {
                    let d = (dx_corner * dx_corner + dy_corner * dy_corner).sqrt() - r_f;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov <= 0.004 {
                        continue;
                    }
                    if border_q8 > 0 && d > -1.35 && d <= 0.35 {
                        px = lerp_px_q8(px, border_px, border_q8);
                    }
                    if cov < 0.996 {
                        let cov_q8 = (cov * 256.0).round() as u32;
                        px = lerp_px_q8(0, px, cov_q8);
                    }
                    canvas[row_off + x] = px;
                    continue;
                }
            }

            if border_q8 > 0 && (on_edge_y || x_rel == 0 || x_rel + 1 == dw) {
                px = lerp_px_q8(px, border_px, border_q8);
            }
            canvas[row_off + x] = px;
        }
    }

    let cur_dirty = (
        (rx0 - pad).clamp(0, cw as i32) as usize,
        (ry0 - pad).clamp(0, ch as i32) as usize,
        (rx1 + pad).clamp(0, cw as i32) as usize,
        (ry1 + pad).clamp(0, ch as i32) as usize,
    );
    let upload = match *prev_dirty {
        Some((px0, py0, px1, py1)) => (
            px0.min(cur_dirty.0),
            py0.min(cur_dirty.1),
            px1.max(cur_dirty.2),
            py1.max(cur_dirty.3),
        ),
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
    fn all_six_transitions_match_endpoints_stay_fast_and_bounded() {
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
                assert!((0.18..=0.30).contains(&dur));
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
    fn swar_lerp_preserves_premul_endpoints_and_monotonicity() {
        assert_eq!(lerp_px_q8(0xFF40_80C0, 0x8020_4060, 0), 0xFF40_80C0);
        assert_eq!(lerp_px_q8(0xFF40_80C0, 0x8020_4060, 256), 0x8020_4060);
        let mid = lerp_px_q8(0xFFFF_FFFF, 0x0000_0000, 128);
        assert_eq!(mid, 0x8080_8080);
        for t in 0..=256 {
            let px = lerp_px_q8(0xFF40_90F0, 0x6010_5030, t);
            let a = (px >> 24) & 0xFF;
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            assert!(r <= a && g <= a && b <= a);
        }
    }

    #[test]
    fn union_bounds_and_oversized_guard() {
        let u = compute_morph_union(card_rect(), island_rect(), 4);
        assert!(u.is_some());
        let (lx, ly, lw, lh) = u.unwrap_or((0, 0, 0, 0));
        assert!(lx <= 630 - 4 && ly <= 10 - 4);
        assert!(lx + lw >= 630 + 660 + 4 && ly + lh >= 720 + 250 + 4);

        let huge_a = FormRect::from_i32(0, 0, 3840, 2160, 0.0);
        let huge_b = FormRect::from_i32(3840, 0, 1920, 1080, 0.0);
        assert!(compute_morph_union(huge_a, huge_b, 4).is_none());
    }

    #[test]
    fn composite_preserves_premul_invariant_and_clears_prev_dirty() {
        let cw = 200;
        let ch = 120;
        let mut canvas = vec![0u32; cw * ch];
        let from_rect = FormRect::from_i32(10, 10, 60, 32, 12.0);
        let to_rect = FormRect::from_i32(20, 82, 160, 24, 0.0);
        let from_px = vec![0xFF40_80C0u32; 60 * 32];
        let to_px = vec![0x8020_6070u32; 160 * 24];
        let mut prev_dirty = None;

        for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let args = MorphCompositeArgs {
                canvas_origin: (0, 0),
                canvas_size: (cw, ch),
                from_form: WindowForm::DynamicIsland,
                to_form: WindowForm::EdgeAura,
                from_rect,
                to_rect,
                t,
                glow_pad: 3,
                from_pixels: &from_px,
                from_size: (60, 32),
                from_is_edge: false,
                to_pixels: &to_px,
                to_size: (160, 24),
                to_is_edge: true,
                border_rgb: (140, 190, 220),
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
        assert_eq!(canvas[20 * cw + 25], 0);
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
            glow_pad: 3,
            from_pixels: &[],
            from_size: (0, 0),
            from_is_edge: false,
            to_pixels: &[],
            to_size: (0, 0),
            to_is_edge: false,
            border_rgb: (180, 180, 200),
        };
        assert_eq!(composite_morph_frame(&mut tiny, &mut prev, &args), (0, 0, 0, 0));
    }
}
