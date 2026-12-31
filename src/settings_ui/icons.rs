use crate::render::blend_px;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum IconId {
    TabScene,
    TabColor,
    TabHeroes,
    TabLyrics,
    TabWindow,
    TabHotkeys,
    TabUpdates,
    ModeBars,
    ModeWave,
    ModePulse,
    ModeSparks,
    ModeFerro,
    WinMin,
    WinMax,
    WinRestore,
    WinClose,
    CloseSm,
    Check,
    Refresh,
    External,
    ChevronLeft,
    ChevronRight,
}

impl IconId {
    pub(super) const fn for_tab(idx: usize) -> Self {
        match idx {
            0 => Self::TabScene,
            1 => Self::TabColor,
            2 => Self::TabHeroes,
            3 => Self::TabLyrics,
            4 => Self::TabWindow,
            5 => Self::TabHotkeys,
            _ => Self::TabUpdates,
        }
    }

    pub(super) const fn for_mode(idx: usize) -> Self {
        match idx {
            0 => Self::ModeBars,
            1 => Self::ModeWave,
            2 => Self::ModePulse,
            3 => Self::ModeSparks,
            _ => Self::ModeFerro,
        }
    }
}

thread_local! {
    static ICON_CACHE: RefCell<HashMap<(IconId, usize), Vec<u8>>> = RefCell::new(HashMap::new());
}

pub(super) fn draw_icon(
    buf: &mut [u32],
    dims: (usize, usize),
    id: IconId,
    center: (i32, i32),
    size_px: i32,
    col: (u8, u8, u8),
    alpha: f32,
) {
    let (w, h) = dims;
    draw_icon_clipped(
        buf,
        dims,
        id,
        center,
        size_px,
        (col, alpha),
        (0, 0, w as i32, h as i32),
    );
}

pub(super) fn draw_icon_clipped(
    buf: &mut [u32],
    dims: (usize, usize),
    id: IconId,
    center: (i32, i32),
    size_px: i32,
    col_alpha: ((u8, u8, u8), f32),
    clip: (i32, i32, i32, i32),
) {
    let (w, h) = dims;
    let (col, alpha) = col_alpha;
    let (cl, ct, cr, cb) = clip;
    let sz = size_px.clamp(8, 48) as usize;
    let a_clamped = alpha.clamp(0.0, 1.0);
    if a_clamped <= 0.004 || cl >= cr || ct >= cb {
        return;
    }
    let min_x = cl.max(0);
    let max_x = cr.min(w as i32);
    let min_y = ct.max(0);
    let max_y = cb.min(h as i32);
    ICON_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() > 256 {
            map.clear();
        }
        let mask = map.entry((id, sz)).or_insert_with(|| rasterize_icon(id, sz));
        let x0 = center.0 - (sz as i32) / 2;
        let y0 = center.1 - (sz as i32) / 2;
        for py in 0..sz {
            let dy = y0 + py as i32;
            if dy < min_y || dy >= max_y {
                continue;
            }
            let row = py * sz;
            for px in 0..sz {
                let dx = x0 + px as i32;
                if dx < min_x || dx >= max_x {
                    continue;
                }
                let m = mask[row + px];
                if m > 0 {
                    blend_px(buf, w, h, dx, dy, col, (m as f32 / 255.0) * a_clamped);
                }
            }
        }
    });
}

fn rasterize_icon(id: IconId, sz: usize) -> Vec<u8> {
    let mut out = vec![0u8; sz * sz];
    // 24x24 virtual viewBox, uniform optical stroke scaled softly for small pixel grids
    let inv = 24.0 / sz as f32;
    let aa = inv * 0.85;
    let stroke = (1.85_f32).max(inv * 1.15);
    let half_s = stroke * 0.5;
    for py in 0..sz {
        let vy = (py as f32 + 0.5) * inv;
        let row = py * sz;
        for px in 0..sz {
            let vx = (px as f32 + 0.5) * inv;
            let cov = sample_icon_cov(id, vx, vy, half_s, aa);
            out[row + px] = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

#[inline]
fn smooth_cov(sd: f32, aa: f32) -> f32 {
    (0.5 - sd / aa.max(0.01)).clamp(0.0, 1.0)
}

#[inline]
fn sd_seg(px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let vx = x2 - x1;
    let vy = y2 - y1;
    let wx = px - x1;
    let wy = py - y1;
    let denom = vx * vx + vy * vy;
    let t = if denom > 1e-6 {
        ((wx * vx + wy * vy) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    (dx * dx + dy * dy).sqrt() - r
}

#[inline]
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let rr = r.min(hw).min(hh).max(0.0);
    let qx = (px - cx).abs() - (hw - rr);
    let qy = (py - cy).abs() - (hh - rr);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rr
}

/// Distance to circular arc centered at (cx, cy) with radius `r`, angle span `[a_start, a_start + a_sweep]` in radians.
fn sd_arc(px: f32, py: f32, cx: f32, cy: f32, r: f32, a_start: f32, a_sweep: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    let mut ang = dy.atan2(dx) - a_start;
    while ang < 0.0 {
        ang += TAU;
    }
    while ang >= TAU {
        ang -= TAU;
    }
    if ang <= a_sweep {
        ((dx * dx + dy * dy).sqrt() - r).abs()
    } else {
        let p0x = cx + a_start.cos() * r;
        let p0y = cy + a_start.sin() * r;
        let p1 = a_start + a_sweep;
        let p1x = cx + p1.cos() * r;
        let p1y = cy + p1.sin() * r;
        let d0 = ((px - p0x).powi(2) + (py - p0y).powi(2)).sqrt();
        let d1 = ((px - p1x).powi(2) + (py - p1y).powi(2)).sqrt();
        d0.min(d1)
    }
}

fn sample_icon_cov(id: IconId, x: f32, y: f32, hs: f32, aa: f32) -> f32 {
    match id {
        // Equalizer audio-lines (5 rounded vertical bars)
        IconId::TabScene => {
            let mut d = f32::MAX;
            for (bx, top, bot) in [
                (4.0, 9.5, 14.5),
                (8.0, 6.0, 18.0),
                (12.0, 3.8, 20.2),
                (16.0, 7.5, 16.5),
                (20.0, 10.0, 14.0),
            ] {
                d = d.min(sd_seg(x, y, bx, top, bx, bot) - hs * 1.05);
            }
            smooth_cov(d, aa)
        }
        // Artist palette outline with 4 paint dots
        IconId::TabColor => {
            let outer = sd_circle(x, y, 12.0, 12.0, 9.0).abs() - hs * 0.92;
            let mut fill_d = f32::MAX;
            for (dx, dy) in [(8.5, 9.5), (12.0, 7.3), (15.8, 9.3), (8.6, 13.8)] {
                fill_d = fill_d.min(sd_circle(x, y, dx, dy, 1.35));
            }
            // Small thumb recess ring near lower right
            let notch = sd_circle(x, y, 14.8, 15.2, 2.0).abs() - hs * 0.72;
            smooth_cov(outer.min(fill_d).min(notch), aa)
        }
        // Clean user-round (connected head + rounded shoulders)
        IconId::TabHeroes => {
            let head = sd_circle(x, y, 12.0, 8.2, 4.1).abs() - hs;
            let shoulders = sd_arc(x, y, 12.0, 21.6, 7.6, PI * 1.12, PI * 0.76) - hs;
            smooth_cov(head.min(shoulders), aa)
        }
        // Music eighth-note + subtle lyric lines
        IconId::TabLyrics => {
            let head = sd_circle(x, y, 6.8, 16.8, 2.75);
            let stem = sd_seg(x, y, 9.1, 16.5, 9.1, 5.2) - hs * 0.95;
            let flag = sd_seg(x, y, 9.1, 5.2, 13.0, 7.4) - hs * 0.95;
            let l1 = sd_seg(x, y, 14.2, 11.2, 20.6, 11.2) - hs * 0.85;
            let l2 = sd_seg(x, y, 14.2, 15.4, 19.6, 15.4) - hs * 0.85;
            let l3 = sd_seg(x, y, 14.2, 19.4, 17.6, 19.4) - hs * 0.85;
            let note_cov = smooth_cov(head.min(stem).min(flag), aa);
            let lines_cov = smooth_cov(l1.min(l2).min(l3), aa) * 0.85;
            note_cov.max(lines_cov)
        }
        // App window with bottom EdgeAura ribbon bar
        IconId::TabWindow => {
            let frame = sd_round_rect(x, y, 12.0, 12.0, 8.6, 6.8, 2.4).abs() - hs * 0.95;
            let divider = sd_seg(x, y, 4.0, 14.2, 20.0, 14.2) - hs * 0.72;
            let pill = sd_seg(x, y, 7.4, 16.5, 16.6, 16.5) - hs * 0.95;
            smooth_cov(frame.min(divider).min(pill), aa)
        }
        // Crisp keyboard outline + balanced key grid + spacebar
        IconId::TabHotkeys => {
            let frame = sd_round_rect(x, y, 12.0, 12.0, 9.2, 6.4, 2.2).abs() - hs * 0.92;
            let mut keys = f32::MAX;
            for kx in [6.5, 10.2, 13.8, 17.5] {
                keys = keys.min(sd_circle(x, y, kx, 9.6, 0.95));
            }
            for kx in [8.2, 12.0, 15.8] {
                keys = keys.min(sd_circle(x, y, kx, 12.5, 0.95));
            }
            let space = sd_seg(x, y, 7.8, 15.4, 16.2, 15.4) - 0.85;
            smooth_cov(frame.min(keys).min(space), aa)
        }
        // Download arrow into rounded open tray
        IconId::TabUpdates => {
            let stem = sd_seg(x, y, 12.0, 4.2, 12.0, 14.2) - hs;
            let arm_l = sd_seg(x, y, 7.6, 10.2, 12.0, 14.6) - hs;
            let arm_r = sd_seg(x, y, 16.4, 10.2, 12.0, 14.6) - hs;
            let tray_l = sd_seg(x, y, 4.4, 15.8, 4.4, 18.8) - hs;
            let tray_b = sd_seg(x, y, 4.4, 18.8, 19.6, 18.8) - hs;
            let tray_r = sd_seg(x, y, 19.6, 15.8, 19.6, 18.8) - hs;
            smooth_cov(
                stem.min(arm_l).min(arm_r).min(tray_l).min(tray_b).min(tray_r),
                aa,
            )
        }
        // Spectrum capsule bars
        IconId::ModeBars => {
            let mut d = f32::MAX;
            for (bx, top, bot) in [
                (5.6, 11.2, 18.8),
                (9.9, 5.4, 18.8),
                (14.1, 8.8, 18.8),
                (18.4, 6.8, 18.8),
            ] {
                d = d.min(sd_seg(x, y, bx, top, bx, bot) - 1.35);
            }
            smooth_cov(d, aa)
        }
        // Smooth mirrored sine wave
        IconId::ModeWave => {
            let mut d = f32::MAX;
            let mut prev = (3.5_f32, 12.0_f32);
            for i in 1..=16 {
                let t = i as f32 / 16.0;
                let nx = 3.5 + t * 17.0;
                let env = (t * PI).sin();
                let ny = 12.0 - (t * TAU * 1.5).sin() * 6.5 * env;
                d = d.min(sd_seg(x, y, prev.0, prev.1, nx, ny) - hs * 1.05);
                prev = (nx, ny);
            }
            smooth_cov(d, aa)
        }
        // Concentric pulse radio rings + dot
        IconId::ModePulse => {
            let core = sd_circle(x, y, 12.0, 12.0, 2.1);
            let r1 = sd_circle(x, y, 12.0, 12.0, 5.6).abs() - hs * 0.85;
            let r2 = sd_arc(x, y, 12.0, 12.0, 9.0, -PI * 0.82, PI * 0.64)
                .min(sd_arc(x, y, 12.0, 12.0, 9.0, PI * 0.18, PI * 0.64))
                - hs * 0.85;
            smooth_cov(core.min(r1).min(r2), aa)
        }
        // 4-point sparkle star + 2 small companion sparkles
        IconId::ModeSparks => {
            let dx = (x - 10.6).abs();
            let dy = (y - 12.6).abs();
            let star = ((dx * dx).sqrt() + (dy * dy).sqrt())
                * 0.5
                - (4.8 / (1.0 + (dx.min(dy) * 0.95)));
            // Use crisp diamond star arms via narrow quadratic taper
            let main = if dx < 7.2 && dy < 7.2 {
                let arm_x = (dx / 7.0).powf(0.55) + (dy / 7.0).powf(0.55) - 1.0;
                arm_x * 4.5
            } else {
                star.max(1.0)
            };
            let s1 = sd_circle(x, y, 18.0, 6.8, 1.85);
            let s2 = sd_circle(x, y, 18.6, 15.8, 1.25);
            smooth_cov(main.min(s1).min(s2), aa)
        }
        // Smooth organic 5-lobe ferrofluid droplet
        IconId::ModeFerro => {
            let dx = x - 12.0;
            let dy = y - 12.0;
            let r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            let target_r = 6.2 + (ang * 5.0).sin() * 1.65 + (ang * 2.0 + 0.5).cos() * 0.45;
            let outer = r - target_r;
            let highlight = sd_circle(x, y, 10.0, 9.8, 1.65);
            // Solid blob with subtle cutout sheen dot
            let cov_outer = smooth_cov(outer, aa);
            let cov_hi = smooth_cov(highlight, aa) * 0.52;
            (cov_outer * (1.0 - cov_hi)).clamp(0.0, 1.0)
        }
        // Window control icons (identical visual weight & centered optical box)
        IconId::WinMin => {
            let d = sd_seg(x, y, 6.5, 12.5, 17.5, 12.5) - hs * 1.1;
            smooth_cov(d, aa)
        }
        IconId::WinMax => {
            let d = sd_round_rect(x, y, 12.0, 12.0, 5.4, 5.4, 1.3).abs() - hs * 1.05;
            smooth_cov(d, aa)
        }
        IconId::WinRestore => {
            let front = sd_round_rect(x, y, 10.4, 13.4, 4.4, 4.4, 1.0).abs() - hs * 0.98;
            let back_t = sd_seg(x, y, 9.4, 6.6, 17.8, 6.6) - hs * 0.95;
            let back_r = sd_seg(x, y, 17.8, 6.6, 17.8, 15.0) - hs * 0.95;
            smooth_cov(front.min(back_t).min(back_r), aa)
        }
        IconId::WinClose => {
            let d1 = sd_seg(x, y, 7.0, 7.0, 17.0, 17.0) - hs * 1.1;
            let d2 = sd_seg(x, y, 17.0, 7.0, 7.0, 17.0) - hs * 1.1;
            smooth_cov(d1.min(d2), aa)
        }
        IconId::CloseSm => {
            let d1 = sd_seg(x, y, 7.4, 7.4, 16.6, 16.6) - hs * 1.15;
            let d2 = sd_seg(x, y, 16.6, 7.4, 7.4, 16.6) - hs * 1.15;
            smooth_cov(d1.min(d2), aa)
        }
        IconId::Check => {
            let d1 = sd_seg(x, y, 5.6, 12.6, 10.0, 17.0) - hs * 1.35;
            let d2 = sd_seg(x, y, 10.0, 17.0, 18.6, 7.4) - hs * 1.35;
            smooth_cov(d1.min(d2), aa)
        }
        IconId::Refresh => {
            let arc = sd_arc(x, y, 12.0, 12.0, 6.9, -PI * 0.25, PI * 1.62) - hs * 1.05;
            let tip1 = sd_seg(x, y, 16.8, 7.2, 19.6, 7.2) - hs * 1.0;
            let tip2 = sd_seg(x, y, 19.6, 7.2, 19.6, 10.0) - hs * 1.0;
            smooth_cov(arc.min(tip1).min(tip2), aa)
        }
        IconId::External => {
            let top = sd_seg(x, y, 5.4, 7.0, 11.4, 7.0) - hs;
            let left = sd_seg(x, y, 5.4, 7.0, 5.4, 18.6) - hs;
            let bot = sd_seg(x, y, 5.4, 18.6, 17.0, 18.6) - hs;
            let right = sd_seg(x, y, 17.0, 12.6, 17.0, 18.6) - hs;
            let shaft = sd_seg(x, y, 11.0, 13.0, 18.6, 5.4) - hs;
            let ah1 = sd_seg(x, y, 14.2, 5.4, 18.6, 5.4) - hs;
            let ah2 = sd_seg(x, y, 18.6, 5.4, 18.6, 9.8) - hs;
            smooth_cov(
                top.min(left).min(bot).min(right).min(shaft).min(ah1).min(ah2),
                aa,
            )
        }
        IconId::ChevronLeft => {
            let d1 = sd_seg(x, y, 14.8, 6.5, 9.2, 12.0) - hs * 1.1;
            let d2 = sd_seg(x, y, 9.2, 12.0, 14.8, 17.5) - hs * 1.1;
            smooth_cov(d1.min(d2), aa)
        }
        IconId::ChevronRight => {
            let d1 = sd_seg(x, y, 9.2, 6.5, 14.8, 12.0) - hs * 1.1;
            let d2 = sd_seg(x, y, 14.8, 12.0, 9.2, 17.5) - hs * 1.1;
            smooth_cov(d1.min(d2), aa)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_rasterizes_cleanly_across_dpi_sizes() {
        let all = [
            IconId::TabScene,
            IconId::TabColor,
            IconId::TabHeroes,
            IconId::TabLyrics,
            IconId::TabWindow,
            IconId::TabHotkeys,
            IconId::TabUpdates,
            IconId::ModeBars,
            IconId::ModeWave,
            IconId::ModePulse,
            IconId::ModeSparks,
            IconId::ModeFerro,
            IconId::WinMin,
            IconId::WinMax,
            IconId::WinRestore,
            IconId::WinClose,
            IconId::CloseSm,
            IconId::Check,
            IconId::Refresh,
            IconId::External,
            IconId::ChevronLeft,
            IconId::ChevronRight,
        ];
        for id in all {
            for sz in [12usize, 16, 20, 24] {
                let mask = rasterize_icon(id, sz);
                assert_eq!(mask.len(), sz * sz);
                assert!(
                    mask.iter().any(|&v| v > 120),
                    "Icon {id:?} at {sz}px produced no crisp foreground pixels"
                );
            }
        }
    }
}
