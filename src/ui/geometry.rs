use super::{MIN_HEIGHT, MIN_WIDTH};
use crate::render::{edge_aura_ribbon_max_h, HoverButton};
use windows_sys::Win32::Foundation::RECT;

pub(super) fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

pub(super) fn format_mm_ss(ms: u64) -> String {
    let total_s = ms / 1000;
    let m = total_s / 60;
    let s = total_s % 60;
    format!("{m}:{s:02}")
}

const EDGE_SUBTITLE_STAGE_H: i32 = 96;

pub(super) fn edge_aura_total_height(base_h: i32, subs_active: bool, dpi: i32) -> i32 {
    let rib_max = edge_aura_ribbon_max_h(dpi).max(scale(base_h, dpi));
    if subs_active {
        rib_max + scale(EDGE_SUBTITLE_STAGE_H, dpi)
    } else {
        rib_max
    }
}

pub(super) fn edge_aura_hit_top_y(win_h: i32, hover_anim: f32, edge_h_px: u8, dpi: i32) -> i32 {
    let active_h = if hover_anim > 0.18 {
        edge_aura_ribbon_max_h(dpi) + scale(4, dpi)
    } else {
        scale(edge_h_px as i32 + 4, dpi)
    };
    (win_h - active_h).max(0)
}

pub(super) fn is_stretched_card_size(w: i32, h: i32, mon_w: i32, dpi: i32) -> bool {
    w >= mon_w - scale(60, dpi) && h <= scale(260, dpi)
}

pub(super) fn sanitize_card_geom(
    geom: Option<(i32, i32, i32, i32)>,
    work: RECT,
    mon_w: i32,
    dpi: i32,
    default_size: (i32, i32),
) -> (i32, i32, i32, i32) {
    let min_w = scale(MIN_WIDTH, dpi);
    let min_h = scale(MIN_HEIGHT, dpi);
    let work_w = (work.right - work.left).max(min_w);
    let work_h = (work.bottom - work.top).max(min_h);
    if let Some((gx, gy, gw, gh)) = geom {
        if !is_stretched_card_size(gw, gh, mon_w, dpi) && gw >= min_w && gh >= min_h {
            let dw = gw.clamp(min_w, work_w);
            let dh = gh.clamp(min_h, work_h);
            let dx = gx.clamp(work.left, (work.right - dw).max(work.left));
            let dy = gy.clamp(work.top, (work.bottom - dh).max(work.top));
            return (dx, dy, dw, dh);
        }
    }
    let dw = default_size.0.clamp(min_w, work_w);
    let dh = default_size.1.clamp(min_h, work_h);
    let dx = work.left + ((work_w - dw) / 2).max(0);
    let dy = (work.bottom - dh - scale(72, dpi)).clamp(work.top, (work.bottom - dh).max(work.top));
    (dx, dy, dw, dh)
}

pub(super) fn effective_topmost(desktop_topmost: bool, show_in_fullscreen: bool, fs_active: bool) -> bool {
    if fs_active {
        show_in_fullscreen
    } else {
        desktop_topmost
    }
}

pub(super) fn rect_covers_monitor(win: (i32, i32, i32, i32), mon: (i32, i32, i32, i32)) -> bool {
    let (wl, wt, wr, wb) = win;
    let (ml, mt, mr, mb) = mon;
    wl <= ml + 4 && wt <= mt + 4 && wr >= mr - 4 && wb >= mb - 4
}

pub(super) fn clamp_card_to_bounds(x: i32, y: i32, w: i32, h: i32, bounds: RECT) -> (i32, i32) {
    let max_x = (bounds.right - w).max(bounds.left);
    let max_y = (bounds.bottom - h).max(bounds.top);
    (x.clamp(bounds.left, max_x), y.clamp(bounds.top, max_y))
}

pub(super) fn resolve_edge_monitor(
    monitors: &[(RECT, RECT)],
    idx: Option<usize>,
    fallback: (RECT, RECT),
) -> (RECT, RECT) {
    if let Some(i) = idx {
        if let Some(&m) = monitors.get(i) {
            return m;
        }
    }
    fallback
}

pub(super) fn rescale_dpi_size(val: i32, old_dpi: i32, new_dpi: i32, min_val: i32) -> i32 {
    let o = old_dpi.max(72) as i64;
    let n = new_dpi.max(72) as i64;
    (((val.max(1) as i64) * n + o / 2) / o).max(min_val as i64) as i32
}

pub(super) fn format_bridge_status(count: usize, site: Option<&str>, playing: bool) -> String {
    if count == 0 {
        return "Мост браузера: ожидание (порт 47321)".to_string();
    }
    match site.filter(|s| !s.is_empty()) {
        Some(st) if playing => format!("Мост браузера: {st} (играет, {count} вкл.)"),
        Some(st) => format!("Мост браузера: {st} ({count} вкл.)"),
        None => format!("Мост браузера: подключён ({count} вкл.)"),
    }
}

pub(super) fn edge_aura_wants_click_through(
    is_edge: bool,
    dragging: bool,
    hover_btn: HoverButton,
    on_edge_seek: bool,
) -> bool {
    is_edge && !dragging && hover_btn == HoverButton::None && !on_edge_seek
}

pub(super) fn edge_aura_wants_raw_wheel(
    is_edge: bool,
    fs_active: bool,
    hovered: bool,
    visible: bool,
    fs_hidden: bool,
) -> bool {
    is_edge && fs_active && hovered && visible && !fs_hidden
}
