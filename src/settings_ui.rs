use crate::dancer;
use crate::hotkeys::{is_pure_modifier_vk, HotkeyAction, HotkeyBind, RegStatus};
use crate::render::{apply_rounded_alpha_premul, blend_px, pack_px, sd_round_rect};
use crate::theme::{
    lerp_rgb, rgb, CustomColors, DancerKind, DancerSide, EdgeLayoutPreset, FpsCap, PaletteKind,
    SourceFilter, VizMode, WindowForm,
};
use crate::ui;
use crate::updater::{self, UpdateStatus};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GetDC,
    GetMonitorInfoW, MonitorFromWindow, ReleaseDC, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
    MOD_WIN, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_LBUTTON,
    VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RETURN, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
    VK_XBUTTON1, VK_XBUTTON2,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, IsIconic,
    IsZoomed, LoadCursorW, RegisterClassW, SetCursor, SetForegroundWindow, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, CS_DBLCLKS, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT,
    HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDC_HAND, MINMAXINFO,
    SIZE_MAXIMIZED, SIZE_MINIMIZED, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, ULW_ALPHA,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOVE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_RBUTTONDOWN, WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WNDCLASSW,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
mod layout;
use layout::*;

const BUILTIN_HEROES: [(DancerKind, &str); 3] = [
    (DancerKind::Combo, "Комбо: Беззубик + Кот"),
    (DancerKind::Toothless, "Беззубик"),
    (DancerKind::Breakdance, "Кот-брейк"),
];

const BG_TOP: (u8, u8, u8) = (9, 9, 11);
const RAIL_BG: (u8, u8, u8) = (12, 12, 15);
const CARD_BG: (u8, u8, u8) = (16, 16, 19);
const PILL_BG: (u8, u8, u8) = (23, 23, 27);
const PILL_HOVER: (u8, u8, u8) = (33, 33, 39);
const SOFT_ACTIVE: (u8, u8, u8) = (35, 35, 42);
const BORDER: (u8, u8, u8) = (34, 34, 39);
const BORDER_SOFT_COL: (u8, u8, u8) = (46, 46, 54);
const BORDER_STRONG: (u8, u8, u8) = (56, 56, 64);
const BORDER_RIM: (u8, u8, u8) = (86, 86, 98);
const ACCENT: (u8, u8, u8) = (244, 244, 245);
const AMBER: (u8, u8, u8) = (229, 192, 123);
const TEXT_PRI: (u8, u8, u8) = (240, 240, 244);
const TEXT_MUTED: (u8, u8, u8) = (142, 142, 152);
const TEXT_DARK: (u8, u8, u8) = (9, 9, 11);
const EXIT_BG: (u8, u8, u8) = (29, 16, 18);
const EXIT_BG_HOVER: (u8, u8, u8) = (52, 23, 27);
const EXIT_BORDER: (u8, u8, u8) = (118, 56, 62);
const EXIT_BORDER_HOVER: (u8, u8, u8) = (240, 113, 120);
const EXIT_TEXT: (u8, u8, u8) = (245, 168, 173);

struct DibBuf {
    dc: HDC,
    bmp: HBITMAP,
    old_bmp: *mut c_void,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl DibBuf {
    unsafe fn new(screen_dc: HDC, w: i32, h: i32) -> Option<Self> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            bmiColors: [std::mem::zeroed()],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            if !bmp.is_null() {
                DeleteObject(bmp);
            }
            DeleteDC(dc);
            return None;
        }
        let old_bmp = SelectObject(dc, bmp);
        Some(Self {
            dc,
            bmp,
            old_bmp,
            bits: bits as *mut u32,
            w,
            h,
        })
    }

    unsafe fn destroy(self) {
        SelectObject(self.dc, self.old_bmp);
        DeleteObject(self.bmp);
        DeleteDC(self.dc);
    }
}

#[derive(Clone, Copy)]
struct SettingsState {
    hwnd: HWND,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    dpi: i32,
    visible: bool,
    maximized: bool,
    minimized: bool,
    dirty: bool,
    pos_dirty: bool,
    font_reg: HFONT,
    font_semi: HFONT,
    font_title: HFONT,
    font_small: HFONT,
    font_mono: HFONT,
    active_tab: usize,
    tab_anim: f32,
    hover: HoverTarget,
    pressed: HoverTarget,
    tog_anim: [f32; 23],
    drag: DragTarget,
    last_cover_rgb: CustomColors,
    last_update_rev: u64,
    hero_page: usize,
    capturing_hk: i32,
    dock_side: DockSide,
    dock_glow: f32,
    last_media_hash: u64,
    last_bridge_hash: u64,
    last_lyrics_hash: u64,
    meter_accum: f32,
    confirm_exit: bool,
    confirm_del_vis: i32,
    tracking_leave: bool,
    focused: HoverTarget,
    kb_focus_visible: bool,
    drag_restore_start: Option<(i32, i32)>,
}

impl SettingsState {
    const fn empty() -> Self {
        Self {
            hwnd: ptr::null_mut(),
            win_x: 160,
            win_y: 160,
            win_w: BASE_W,
            win_h: BASE_H,
            dpi: 96,
            visible: false,
            maximized: false,
            minimized: false,
            dirty: false,
            pos_dirty: false,
            font_reg: ptr::null_mut(),
            font_semi: ptr::null_mut(),
            font_title: ptr::null_mut(),
            font_small: ptr::null_mut(),
            font_mono: ptr::null_mut(),
            active_tab: 0,
            tab_anim: 0.0,
            hover: HoverTarget::None,
            pressed: HoverTarget::None,
            tog_anim: [
                1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0,
                1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0,
            ],
            drag: DragTarget::None,
            last_cover_rgb: CustomColors {
                stop_a: (124, 58, 237),
                stop_b: (56, 189, 248),
                stop_c: (52, 211, 153),
            },
            last_update_rev: 0,
            hero_page: 0,
            capturing_hk: -1,
            dock_side: DockSide::None,
            dock_glow: 0.0,
            last_media_hash: 0,
            last_bridge_hash: 0,
            last_lyrics_hash: 0,
            meter_accum: 0.0,
            confirm_exit: false,
            confirm_del_vis: -1,
            tracking_leave: false,
            focused: HoverTarget::None,
            kb_focus_visible: false,
            drag_restore_start: None,
        }
    }
}

fn layout_for_settings(w: i32, h: i32, dpi: i32, settings: &crate::theme::AppSettings) -> TabLayout {
    TabLayout::compute_with_flags(
        w,
        h,
        dpi,
        settings.joker_mode,
        settings.dancer_mode,
        settings.show_lyrics,
    )
}

type ThumbCache = std::collections::HashMap<String, Option<Vec<(u8, u8, u8, u8)>>>;

struct EdgePreviewParams {
    layout: EdgeLayoutPreset,
    palette: PaletteKind,
    custom: CustomColors,
    intensity_pct: u8,
    height_px: u8,
    show_subs: bool,
    dpi: i32,
}

thread_local! {
    static STATE: Cell<SettingsState> = const { Cell::new(SettingsState::empty()) };
    static LAST_TICK: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static SURFACE: std::cell::RefCell<Option<DibBuf>> = const { std::cell::RefCell::new(None) };
    static BACKUP_STATUS: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static THUMB_CACHE: std::cell::RefCell<ThumbCache> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn draw_hero_thumb_20(buf: &mut [u32], w: usize, h: usize, id: &str, x0: i32, y0: i32, sz: i32) {
    let thumb = THUMB_CACHE.with(|cell| {
        let mut map = cell.borrow_mut();
        if let Some(cached) = map.get(id) {
            return cached.clone();
        }
        let built = ui::hero_thumbnail_20(id);
        if map.len() > 64 {
            map.clear();
        }
        map.insert(id.to_string(), built.clone());
        built
    });
    let Some(pxs) = thumb else {
        return;
    };
    let draw_sz = sz.clamp(8, 28);
    for dy in 0..draw_sz {
        let sy = ((dy * 20) / draw_sz).min(19) as usize;
        for dx in 0..draw_sz {
            let sx = ((dx * 20) / draw_sz).min(19) as usize;
            let (r, g, b, a) = pxs[sy * 20 + sx];
            if a > 8 {
                blend_px(buf, w, h, x0 + dx, y0 + dy, (r, g, b), a as f32 / 255.0);
            }
        }
    }
}

fn invalidate_thumb(id: &str) {
    THUMB_CACHE.with(|cell| {
        cell.borrow_mut().remove(id);
    });
}

fn btn_fill(base: (u8, u8, u8), hover: (u8, u8, u8), target: HoverTarget, cur: &SettingsState) -> (u8, u8, u8) {
    if cur.pressed == target {
        lerp_rgb(base, BG_TOP, 0.35)
    } else if cur.hover == target {
        hover
    } else {
        base
    }
}

fn draw_toggle_hover(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, idx: usize, cur: &SettingsState, dpi: i32) {
    if cur.hover == HoverTarget::Toggle(idx) || cur.pressed == HoverTarget::Toggle(idx) {
        let pad_x = scale(5, dpi);
        let hrc = BoxRc { l: rc.l - pad_x, t: rc.t, r: rc.r + pad_x, b: rc.b };
        let fill = if cur.pressed == HoverTarget::Toggle(idx) { PILL_BG } else { (24, 24, 30) };
        fill_round(buf, w, h, hrc, fill, BORDER_SOFT_COL, scale(7, dpi) as f32);
    }
}

fn text_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn set_backup_status(msg: impl Into<String>) {
    BACKUP_STATUS.with(|c| *c.borrow_mut() = msg.into());
}

fn backup_status() -> String {
    BACKUP_STATUS.with(|c| c.borrow().clone())
}

fn st() -> SettingsState {
    STATE.with(Cell::get)
}

fn set_st(v: SettingsState) {
    STATE.with(|c| c.set(v));
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}


fn fill_round(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, fill: (u8, u8, u8), border: (u8, u8, u8), radius: f32) {
    let cx = (rc.l + rc.r) as f32 * 0.5;
    let cy = (rc.t + rc.b) as f32 * 0.5;
    let hw = rc.w() as f32 * 0.5;
    let hh = rc.h() as f32 * 0.5;
    let r = radius.min(hw).min(hh);
    for y in (rc.t - 1)..=(rc.b + 1) {
        let fy = y as f32 + 0.5;
        for x in (rc.l - 1)..=(rc.r + 1) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d < 1.0 {
                blend_px(buf, w, h, x, y, fill, (0.75 - d).clamp(0.0, 1.0));
                if d.abs() < 1.0 {
                    blend_px(buf, w, h, x, y, border, (1.0 - d.abs()).clamp(0.0, 1.0) * 0.85);
                }
            }
        }
    }
}

fn fill_circle(buf: &mut [u32], w: usize, h: usize, center: (f32, f32), r: f32, fill: (u8, u8, u8), border: (u8, u8, u8)) {
    let (cx, cy) = center;
    for y in ((cy - r - 2.0).floor() as i32)..=((cy + r + 2.0).ceil() as i32) {
        for x in ((cx - r - 2.0).floor() as i32)..=((cx + r + 2.0).ceil() as i32) {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() - r;
            if d < 1.0 {
                blend_px(buf, w, h, x, y, fill, (0.75 - d).clamp(0.0, 1.0));
                if d.abs() < 1.1 {
                    blend_px(buf, w, h, x, y, border, (1.0 - d.abs() / 1.1).clamp(0.0, 1.0));
                }
            }
        }
    }
}

fn fill_gradient_bar(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, pal: PaletteKind, custom: crate::theme::CustomColors, radius: f32) {
    let cx = (rc.l + rc.r) as f32 * 0.5;
    let cy = (rc.t + rc.b) as f32 * 0.5;
    let hw = rc.w() as f32 * 0.5;
    let hh = rc.h() as f32 * 0.5;
    let r = radius.min(hw).min(hh);
    for y in rc.t..=rc.b {
        let fy = y as f32 + 0.5;
        for x in rc.l..=rc.r {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d < 0.8 {
                let t = ((x - rc.l) as f32 / rc.w() as f32).clamp(0.0, 1.0);
                let col = pal.sample_color_with_custom(custom, t, 0.72, 0.5);
                blend_px(buf, w, h, x, y, col, (0.75 - d).clamp(0.0, 1.0));
            }
        }
    }
}

fn draw_toggle_anim(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, anim: f32, dpi: i32) {
    let tw = scale(34, dpi);
    let th = scale(18, dpi);
    let top = rc.t + (rc.h() - th) / 2;
    let pill = BoxRc { l: rc.r - tw, t: top, r: rc.r, b: top + th };
    let a = anim.clamp(0.0, 1.0);
    let fill = lerp_rgb(PILL_HOVER, ACCENT, a);
    let border = lerp_rgb(BORDER_STRONG, ACCENT, a);
    fill_round(buf, w, h, pill, fill, border, th as f32 * 0.5);
    let kr = th as f32 * 0.5 - scale(3, dpi) as f32;
    let x0 = pill.l as f32 + th as f32 * 0.5;
    let x1 = pill.r as f32 - th as f32 * 0.5;
    let kcx = x0 + (x1 - x0) * a;
    let kcol = lerp_rgb(TEXT_MUTED, TEXT_DARK, a);
    fill_circle(buf, w, h, (kcx, (pill.t + pill.b) as f32 * 0.5), kr, kcol, kcol);
}

fn fill_rect_solid(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, col: (u8, u8, u8), alpha: f32) {
    let x0 = rc.l.max(0);
    let x1 = rc.r.min(w as i32);
    let y0 = rc.t.max(0);
    let y1 = rc.b.min(h as i32);
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px(buf, w, h, x, y, col, alpha);
        }
    }
}

fn draw_top_sheen(buf: &mut [u32], w: usize, h: usize, x0: i32, x1: i32, y: i32, alpha: f32) {
    let span = (x1 - x0).max(1) as f32;
    for x in x0..=x1 {
        let u = (x - x0) as f32 / span;
        let a = (u * std::f32::consts::PI).sin() * alpha;
        if a > 0.01 {
            blend_px(buf, w, h, x, y, ACCENT, a);
        }
    }
}

fn draw_corner_ticks(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, dpi: i32) {
    let ins = scale(5, dpi);
    let len = scale(7, dpi);
    let col = BORDER_RIM;
    let a = 0.72;
    let (l, t, r, b) = (rc.l + ins, rc.t + ins, rc.r - ins, rc.b - ins);
    if r - l < len * 2 || b - t < len * 2 {
        return;
    }
    for i in 0..=len {
        blend_px(buf, w, h, l + i, t, col, a);
        blend_px(buf, w, h, l, t + i, col, a);
        blend_px(buf, w, h, r - i, t, col, a);
        blend_px(buf, w, h, r, t + i, col, a);
        blend_px(buf, w, h, l + i, b, col, a);
        blend_px(buf, w, h, l, b - i, col, a);
        blend_px(buf, w, h, r - i, b, col, a);
        blend_px(buf, w, h, r, b - i, col, a);
    }
}

fn draw_tab_icon(buf: &mut [u32], w: usize, h: usize, idx: usize, center: (i32, i32), col: (u8, u8, u8), dpi: i32) {
    let (cx, cy) = center;
    let u = |v: i32| scale(v, dpi);
    match idx {
        // Scene: 4 spectrum bars
        0 => {
            for (dx, hh) in [(-4, 3), (-1, 5), (2, 4), (5, 6)] {
                fill_rect_solid(
                    buf, w, h,
                    BoxRc { l: cx + u(dx), t: cy + u(5 - hh), r: cx + u(dx + 1) + 1, b: cy + u(5) },
                    col, 0.92,
                );
            }
        }
        // Color: ring + center dot
        1 => {
            let r_out = u(5) as f32;
            for dy in -u(6)..=u(6) {
                for dx in -u(6)..=u(6) {
                    let dist = ((dx * dx + dy * dy) as f32).sqrt();
                    if (dist - r_out).abs() < 1.05 {
                        blend_px(buf, w, h, cx + dx, cy + dy, col, (1.05 - (dist - r_out).abs()).clamp(0.0, 1.0));
                    } else if dist <= u(2) as f32 {
                        blend_px(buf, w, h, cx + dx, cy + dy, col, 0.9);
                    }
                }
            }
        }
        // Heroes: head + shoulders
        2 => {
            fill_circle(buf, w, h, (cx as f32, (cy - u(3)) as f32), u(2) as f32 + 0.5, col, col);
            let r_sh = u(5) as f32;
            for dy in 0..=u(5) {
                for dx in -u(5)..=u(5) {
                    let dist = ((dx * dx + (dy + u(1)) * (dy + u(1))) as f32).sqrt();
                    if (dist - r_sh).abs() < 1.05 {
                        blend_px(buf, w, h, cx + dx, cy + dy, col, 0.85);
                    }
                }
            }
        }
        // Text: 3 staggered lines
        3 => {
            for (dy, len) in [(-4, 10), (0, 7), (4, 5)] {
                fill_rect_solid(
                    buf, w, h,
                    BoxRc { l: cx - u(5), t: cy + u(dy), r: cx - u(5) + u(len), b: cy + u(dy) + 2 },
                    col, 0.92,
                );
            }
        }
        // Window: outlined box + bottom edge ribbon
        4 => {
            let rc = BoxRc { l: cx - u(5), t: cy - u(4), r: cx + u(5), b: cy + u(4) };
            for x in rc.l..=rc.r {
                blend_px(buf, w, h, x, rc.t, col, 0.9);
                blend_px(buf, w, h, x, rc.b, col, 0.9);
                blend_px(buf, w, h, x, rc.b - u(2), col, 0.72);
            }
            for y in rc.t..=rc.b {
                blend_px(buf, w, h, rc.l, y, col, 0.9);
                blend_px(buf, w, h, rc.r, y, col, 0.9);
            }
        }
        // Hotkeys: keycap outline + 2 key pips
        5 => {
            let rc = BoxRc { l: cx - u(6), t: cy - u(4), r: cx + u(6), b: cy + u(4) };
            for x in rc.l..=rc.r {
                blend_px(buf, w, h, x, rc.t, col, 0.9);
                blend_px(buf, w, h, x, rc.b, col, 0.9);
            }
            for y in rc.t..=rc.b {
                blend_px(buf, w, h, rc.l, y, col, 0.9);
                blend_px(buf, w, h, rc.r, y, col, 0.9);
            }
            fill_rect_solid(buf, w, h, BoxRc { l: cx - u(3), t: cy - 1, r: cx - u(1), b: cy + 1 }, col, 0.9);
            fill_rect_solid(buf, w, h, BoxRc { l: cx + u(1), t: cy - 1, r: cx + u(3), b: cy + 1 }, col, 0.9);
        }
        // Updates: download arrow + tray line
        _ => {
            fill_rect_solid(buf, w, h, BoxRc { l: cx, t: cy - u(5), r: cx + 2, b: cy + u(2) }, col, 0.92);
            for i in 0..=u(3) {
                blend_px(buf, w, h, cx - i, cy + u(2) - i, col, 0.92);
                blend_px(buf, w, h, cx + i + 1, cy + u(2) - i, col, 0.92);
            }
            fill_rect_solid(buf, w, h, BoxRc { l: cx - u(5), t: cy + u(4), r: cx + u(5), b: cy + u(5) + 1 }, col, 0.92);
        }
    }
}

fn draw_mode_glyph(buf: &mut [u32], w: usize, h: usize, idx: usize, center: (i32, i32), col: (u8, u8, u8), dpi: i32) {
    let (cx, cy) = center;
    let u = |v: i32| scale(v, dpi);
    match idx {
        // Bars
        0 => {
            for (dx, hh) in [(-6, 5), (-2, 10), (2, 7), (6, 9)] {
                fill_rect_solid(
                    buf, w, h,
                    BoxRc { l: cx + u(dx) - 1, t: cy + u(5 - hh), r: cx + u(dx) + 1, b: cy + u(5) },
                    col, 0.95,
                );
            }
        }
        // Mirror wave
        1 => {
            for dx in -u(8)..=u(8) {
                let t = dx as f32 / u(8).max(1) as f32;
                let a = ((1.0 - t * t).max(0.0) * (t * 4.5).cos().abs() * u(5) as f32).round() as i32;
                for dy in -a..=a {
                    blend_px(buf, w, h, cx + dx, cy + dy, col, 0.72);
                }
            }
        }
        // Radial ring
        2 => {
            let r = u(5) as f32;
            for dy in -u(7)..=u(7) {
                for dx in -u(7)..=u(7) {
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    if (d - r).abs() < 1.15 {
                        blend_px(buf, w, h, cx + dx, cy + dy, col, (1.15 - (d - r).abs()).clamp(0.0, 1.0));
                    }
                }
            }
        }
        // Particles
        3 => {
            for (dx, dy, r) in [(-6, 2, 1.5), (-1, -4, 2.0), (4, 1, 1.6), (7, -3, 1.3), (-3, 4, 1.2)] {
                fill_circle(buf, w, h, ((cx + u(dx)) as f32, (cy + u(dy)) as f32), r * (dpi as f32 / 96.0), col, col);
            }
        }
        // Ferrofluid blob
        _ => {
            for dy in -u(6)..=u(6) {
                for dx in -u(7)..=u(7) {
                    let fx = dx as f32;
                    let fy = dy as f32;
                    let ang = fy.atan2(fx);
                    let rr = u(4) as f32 + (ang * 5.0).sin() * (u(2) as f32 * 0.6);
                    if fx * fx + fy * fy <= rr * rr {
                        blend_px(buf, w, h, cx + dx, cy + dy, col, 0.9);
                    }
                }
            }
        }
    }
}

fn draw_mini_spectrum(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, pal: PaletteKind, custom: CustomColors, dpi: i32) {
    let heights: [f32; 12] = [0.36, 0.72, 0.54, 1.0, 0.62, 0.88, 0.44, 0.76, 0.92, 0.52, 0.68, 0.40];
    let gap = scale(3, dpi).max(2);
    let bw = ((rc.w() - gap * 11) / 12).max(2);
    let total_w = bw * 12 + gap * 11;
    let x0 = rc.l + (rc.w() - total_w) / 2;
    for (i, &hf) in heights.iter().enumerate() {
        let bh = ((rc.h() as f32 * hf).round() as i32).max(3);
        let bl = x0 + i as i32 * (bw + gap);
        let t = i as f32 / 11.0;
        let col = pal.sample_color_with_custom(custom, t, 0.78, 0.5);
        fill_round(buf, w, h, BoxRc { l: bl, t: rc.b - bh, r: bl + bw, b: rc.b }, col, col, 1.5);
    }
}

fn draw_edge_preview(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    p: EdgePreviewParams,
) {
    let EdgePreviewParams {
        layout,
        palette: pal,
        custom,
        intensity_pct,
        height_px,
        show_subs,
        dpi,
    } = p;
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(8, dpi) as f32);
    let h_frac = ((height_px as f32 - 12.0) / 44.0).clamp(0.0, 1.0);
    let max_rib_h = ((rc.h() as f32 * (0.38 + h_frac * 0.48)).round() as i32).clamp(scale(14, dpi), rc.h() - scale(4, dpi));
    let rib_t = (rc.b - 1 - max_rib_h).max(rc.t + 2);
    let gain = (intensity_pct as f32 / 100.0).clamp(0.2, 1.6);
    let dyn_k = 0.42 + 0.58 * gain;
    let alpha_k = 0.46 + 0.54 * (gain / (0.64 + 0.36 * gain));
    for x in (rc.l + 2)..(rc.r - 2) {
        let u = (x - rc.l) as f32 / rc.w().max(1) as f32;
        let sym = (u - 0.5).abs() * 2.0;
        let dome = (1.0 - sym * sym * 0.55).max(0.28);
        let wave = 1.0 / (1.0 + ((sym - 0.62) * 5.2).powi(2));
        let raw_e = (0.22 + (0.95 * dome + 0.62 * wave) * dyn_k).max(0.0);
        let inten = raw_e / (1.0 + raw_e);
        let col_h = ((max_rib_h as f32 * (0.50 + inten * 0.50)).round() as i32).max(scale(6, dpi));
        let col_t = (rc.b - 1 - col_h).max(rc.t + 2);
        let col = pal.sample_color_with_custom(custom, u, 0.78, 0.5);
        for y in col_t..(rc.b - 1) {
            let tf = ((y - col_t) as f32 / col_h.max(1) as f32).clamp(0.0, 1.0);
            let fall = 0.5 * tf * (1.0 + tf);
            let alpha = (fall * inten * alpha_k * 1.08).clamp(0.0, 0.90);
            blend_px(buf, w, h, x, y, col, alpha);
        }
    }
    if show_subs {
        let sub_w = (rc.w() as f32 * 0.34).round() as i32;
        let sub_l = rc.l + (rc.w() - sub_w) / 2;
        let sub_t = (rib_t - scale(10, dpi)).max(rc.t + scale(4, dpi));
        fill_round(
            buf,
            w,
            h,
            BoxRc { l: sub_l, t: sub_t, r: sub_l + sub_w, b: sub_t + scale(4, dpi) },
            TEXT_PRI,
            TEXT_PRI,
            2.0,
        );
        let s2_w = (sub_w as f32 * 0.65).round() as i32;
        let s2_l = rc.l + (rc.w() - s2_w) / 2;
        if sub_t + scale(7, dpi) < rib_t {
            fill_round(
                buf,
                w,
                h,
                BoxRc { l: s2_l, t: sub_t + scale(6, dpi), r: s2_l + s2_w, b: sub_t + scale(8, dpi) },
                TEXT_MUTED,
                TEXT_MUTED,
                1.0,
            );
        }
    }
    let cap_w = scale(86, dpi);
    let cap_h = scale(18, dpi);
    let cx0 = match layout {
        EdgeLayoutPreset::Left => rc.l + scale(14, dpi),
        EdgeLayoutPreset::Center => rc.l + (rc.w() - cap_w) / 2,
        EdgeLayoutPreset::Right => rc.r - cap_w - scale(14, dpi),
    };
    let cy = (rib_t + rc.b - 1 + scale(4, dpi)) / 2;
    let cap_rc = BoxRc {
        l: cx0,
        t: cy - cap_h / 2,
        r: cx0 + cap_w,
        b: cy + cap_h / 2,
    };
    let title_w = (cap_w as f32 * 0.86).round() as i32;
    let title_l = match layout {
        EdgeLayoutPreset::Left => cap_rc.l,
        EdgeLayoutPreset::Center => cap_rc.l + (cap_w - title_w) / 2,
        EdgeLayoutPreset::Right => cap_rc.r - title_w,
    };
    if cap_rc.t - scale(7, dpi) >= rc.t + 2 {
        fill_round(
            buf,
            w,
            h,
            BoxRc {
                l: title_l,
                t: cap_rc.t - scale(7, dpi),
                r: title_l + title_w,
                b: cap_rc.t - scale(4, dpi),
            },
            TEXT_PRI,
            TEXT_PRI,
            1.5,
        );
    }
    let p_col = pal.colors_with_custom(custom);
    let cap_fill = lerp_rgb(lerp_rgb((12, 13, 18), p_col.bg, 0.72), p_col.stop_b, 0.16);
    let cap_bord = lerp_rgb(p_col.border, p_col.accent, 0.45);
    fill_round(
        buf,
        w,
        h,
        cap_rc,
        cap_fill,
        cap_bord,
        (cap_h / 2) as f32,
    );
    let play_fill = lerp_rgb(cap_fill, p_col.accent, 0.36);
    let play_bord = lerp_rgb(p_col.accent, (255, 255, 255), 0.30);
    let btn_fill = lerp_rgb(cap_fill, p_col.accent, 0.12);
    let specs: [(i32, i32, (u8, u8, u8)); 5] = [
        (7, 10, TEXT_MUTED),
        (21, 13, ACCENT),
        (38, 10, TEXT_MUTED),
        (55, 10, TEXT_MUTED),
        (69, 10, TEXT_MUTED),
    ];
    for (ox, sw, col) in specs {
        let sh = if col == ACCENT { scale(12, dpi) } else { scale(9, dpi) };
        let pill = BoxRc {
            l: cx0 + scale(ox, dpi),
            t: cy - sh / 2,
            r: cx0 + scale(ox + sw, dpi),
            b: cy + sh / 2,
        };
        let fill = if col == ACCENT { play_fill } else { btn_fill };
        let bord = if col == ACCENT { play_bord } else { fill };
        fill_round(buf, w, h, pill, fill, bord, (sh / 2) as f32);
    }
    let div_x = cx0 + scale(51, dpi);
    let div_col = lerp_rgb(p_col.accent, (255, 255, 255), 0.38);
    for dy in -scale(4, dpi)..=scale(4, dpi) {
        blend_px(buf, w, h, div_x, cy + dy, div_col, 0.28);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_card_preview(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    pal: PaletteKind,
    custom: CustomColors,
    docked: bool,
    dpi: i32,
) {
    if rc.h() < scale(36, dpi) || rc.w() < scale(80, dpi) {
        return;
    }
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(8, dpi) as f32);
    let pw = (rc.w() as f32 * 0.44).round().clamp(scale(110, dpi) as f32, scale(210, dpi) as f32) as i32;
    let ph = (rc.h() as f32 * 0.68).round().clamp(scale(42, dpi) as f32, scale(96, dpi) as f32) as i32;
    let px = rc.l + (rc.w() - pw) / 2;
    let py = rc.t + (rc.h() - ph) / 2;
    let card = BoxRc { l: px, t: py, r: px + pw, b: py + ph };
    if docked {
        let pbox = BoxRc {
            l: (px - scale(38, dpi)).max(rc.l + scale(8, dpi)),
            t: py + scale(6, dpi),
            r: px - scale(4, dpi),
            b: py + ph - scale(6, dpi),
        };
        if pbox.r > pbox.l + scale(12, dpi) {
            fill_round(buf, w, h, pbox, PILL_BG, BORDER_STRONG, scale(5, dpi) as f32);
            for y in (pbox.t + scale(6, dpi))..(pbox.b - scale(6, dpi)) {
                blend_px(buf, w, h, pbox.r + 2, y, AMBER, 0.85);
            }
        }
    }
    fill_round(buf, w, h, card, CARD_BG, BORDER_RIM, scale(8, dpi) as f32);
    // Title stub + hover pips
    fill_round(
        buf, w, h,
        BoxRc { l: card.l + scale(10, dpi), t: card.t + scale(9, dpi), r: card.l + pw / 2, b: card.t + scale(13, dpi) },
        TEXT_PRI, TEXT_PRI, 2.0,
    );
    for i in 0..3 {
        let cx = (card.r - scale(12 + i * 10, dpi)) as f32;
        let cy = (card.t + scale(11, dpi)) as f32;
        fill_circle(buf, w, h, (cx, cy), scale(2, dpi) as f32 + 0.5, PILL_HOVER, BORDER_STRONG);
    }
    // Mini spectrum inside card preview
    let spec = BoxRc {
        l: card.l + scale(12, dpi),
        t: card.t + scale(22, dpi),
        r: card.r - scale(12, dpi),
        b: card.b - scale(10, dpi),
    };
    if spec.b > spec.t + 6 {
        draw_mini_spectrum(buf, w, h, spec, pal, custom, dpi);
    }
    // Progress line at bottom
    let pb_y = card.b - scale(5, dpi);
    let pb_l = card.l + scale(12, dpi);
    let pb_r = card.r - scale(12, dpi);
    let pb_mid = pb_l + ((pb_r - pb_l) * 3) / 5;
    for x in pb_l..pb_r {
        let col = if x < pb_mid { ACCENT } else { BORDER_STRONG };
        blend_px(buf, w, h, x, pb_y, col, if x < pb_mid { 0.85 } else { 0.55 });
    }
}

fn draw_island_preview(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    pal: PaletteKind,
    custom: CustomColors,
    dpi: i32,
) {
    if rc.h() < scale(36, dpi) || rc.w() < scale(80, dpi) {
        return;
    }
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(8, dpi) as f32);
    // Simulated top edge of monitor
    for x in (rc.l + scale(14, dpi))..(rc.r - scale(14, dpi)) {
        blend_px(buf, w, h, x, rc.t + scale(6, dpi), BORDER_STRONG, 0.45);
    }
    let pill_w = (rc.w() as f32 * 0.42).round().clamp(scale(116, dpi) as f32, scale(200, dpi) as f32) as i32;
    let pill_h = scale(26, dpi).min((rc.h() / 2).max(scale(18, dpi)));
    let px = rc.l + (rc.w() - pill_w) / 2;
    let py = rc.t + scale(14, dpi);
    let pill = BoxRc { l: px, t: py, r: px + pill_w, b: py + pill_h };
    fill_round(buf, w, h, pill, CARD_BG, BORDER_RIM, pill_h as f32 * 0.5);
    // Status dot
    fill_circle(
        buf, w, h,
        ((pill.l + scale(13, dpi)) as f32, (pill.t + pill.b) as f32 * 0.5),
        scale(3, dpi) as f32,
        pal.sample_color_with_custom(custom, 0.65, 0.85, 0.5),
        ACCENT,
    );
    // Title line stub
    fill_round(
        buf, w, h,
        BoxRc { l: pill.l + scale(22, dpi), t: (pill.t + pill.b) / 2 - 2, r: pill.r - scale(48, dpi), b: (pill.t + pill.b) / 2 + 2 },
        TEXT_PRI, TEXT_PRI, 2.0,
    );
    // Mini bars on right inside pill
    let spec = BoxRc {
        l: pill.r - scale(42, dpi),
        t: pill.t + scale(6, dpi),
        r: pill.r - scale(10, dpi),
        b: pill.b - scale(6, dpi),
    };
    if spec.r > spec.l + 8 && spec.b > spec.t + 4 {
        draw_mini_spectrum(buf, w, h, spec, pal, custom, dpi);
    }
    // Expanded outline hint underneath
    let exp_w = (pill_w as f32 * 1.45).round().min(rc.w() as f32 - scale(28, dpi) as f32) as i32;
    let exp_t = pill.b + scale(8, dpi);
    let exp_b = (rc.b - scale(10, dpi)).min(exp_t + scale(66, dpi));
    if exp_b - exp_t >= scale(24, dpi) {
        let ex = rc.l + (rc.w() - exp_w) / 2;
        let exp_rc = BoxRc { l: ex, t: exp_t, r: ex + exp_w, b: exp_b };
        fill_round(buf, w, h, exp_rc, (13, 13, 17), BORDER_SOFT_COL, scale(10, dpi) as f32);
        let spec2 = BoxRc {
            l: exp_rc.l + scale(18, dpi),
            t: exp_rc.t + scale(10, dpi),
            r: exp_rc.r - scale(18, dpi),
            b: exp_rc.b - scale(10, dpi),
        };
        if spec2.b > spec2.t + 6 {
            draw_mini_spectrum(buf, w, h, spec2, pal, custom, dpi);
        }
    }
}

fn draw_focus_ring(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, dpi: i32) {
    let pad = scale(2, dpi);
    let fr = BoxRc { l: rc.l - pad, t: rc.t - pad, r: rc.r + pad, b: rc.b + pad };
    let cx = (fr.l + fr.r) as f32 * 0.5;
    let cy = (fr.t + fr.b) as f32 * 0.5;
    let hw = fr.w() as f32 * 0.5;
    let hh = fr.h() as f32 * 0.5;
    let r = (scale(8, dpi) as f32).min(hw).min(hh);
    for y in (fr.t - 1)..=(fr.b + 1) {
        let fy = y as f32 + 0.5;
        for x in (fr.l - 1)..=(fr.r + 1) {
            let d = sd_round_rect(x as f32 + 0.5, fy, cx, cy, hw, hh, r);
            if d.abs() < 1.25 {
                blend_px(buf, w, h, x, y, AMBER, (1.0 - d.abs() / 1.25).clamp(0.0, 1.0) * 0.9);
            }
        }
    }
}

fn target_rect(lay: &TabLayout, target: HoverTarget) -> Option<BoxRc> {
    match target {
        HoverTarget::None => None,
        HoverTarget::Minimize => Some(lay.min_btn),
        HoverTarget::Maximize => Some(lay.max_btn),
        HoverTarget::Close => Some(lay.close_btn),
        HoverTarget::Tab(i) => lay.tabs.get(i).copied(),
        HoverTarget::RailExit => Some(lay.rail_exit_btn),
        HoverTarget::RailStatus => Some(lay.rail_status_btn),
        HoverTarget::Toggle(0) => Some(lay.tog_media),
        HoverTarget::Toggle(1) => Some(lay.tog_mini),
        HoverTarget::Toggle(2) => Some(lay.tog_topmost),
        HoverTarget::Toggle(4) => Some(lay.tog_lyrics),
        HoverTarget::Toggle(6) => Some(lay.tog_joker),
        HoverTarget::Toggle(9) => Some(lay.tog_dancer),
        HoverTarget::Toggle(11) => Some(lay.tog_autohide),
        HoverTarget::Toggle(12) => Some(lay.tog_media_ctrl),
        HoverTarget::Toggle(13) => Some(lay.tog_atmosphere),
        HoverTarget::Toggle(14) => Some(lay.tog_adaptive),
        HoverTarget::Toggle(15) => Some(lay.tog_living_lyrics),
        HoverTarget::Toggle(18) => Some(lay.tog_dock),
        HoverTarget::Toggle(19) => Some(lay.tog_hk_global),
        HoverTarget::Toggle(21) => Some(lay.tog_hk_safe),
        HoverTarget::Toggle(22) => Some(lay.tog_edge_subtitles),
        HoverTarget::Toggle(_) => None,
        HoverTarget::Mode(i) => lay.modes.get(i).copied(),
        HoverTarget::Palette(i) => lay.pals.get(i).copied(),
        HoverTarget::Slider => Some(lay.slider_rect),
        HoverTarget::JokerPackBtn => Some(lay.joker_pack_btn),
        HoverTarget::JokerReloadBtn => Some(lay.joker_reload_btn),
        HoverTarget::DancerAddBtn => Some(lay.dancer_add_btn),
        HoverTarget::DancerSideBtn => Some(lay.dancer_side_btn),
        HoverTarget::DancerPackBtn => Some(lay.dancer_pack_btn),
        HoverTarget::DancerPagePrev => Some(lay.dancer_page_prev),
        HoverTarget::DancerPageNext => Some(lay.dancer_page_next),
        HoverTarget::DancerHeroRow(i) => lay.dancer_list_rows.get(i).copied(),
        HoverTarget::DancerHeroDel(i) => lay.dancer_list_rows.get(i).and_then(|&rc| hero_row_parts(rc, lay.dpi, true).2),
        HoverTarget::OffsetMinus => Some(lay.offset_minus),
        HoverTarget::OffsetPlus => Some(lay.offset_plus),
        HoverTarget::OffsetReset => Some(lay.offset_box),
        HoverTarget::OffsetChip(i) => lay.offset_chips.get(i).copied(),
        HoverTarget::LyricsClearCacheBtn => Some(lay.lyrics_clear_cache_btn),
        HoverTarget::Form(i) => lay.forms.get(i).copied(),
        HoverTarget::ResetIslandBtn => Some(lay.reset_island_btn),
        HoverTarget::EdgePreset(i) => lay.edge_presets.get(i).copied(),
        HoverTarget::EdgeIntSlider => Some(lay.edge_int_slider),
        HoverTarget::EdgeHeightSlider => Some(lay.edge_h_slider),
        HoverTarget::EdgeMonBox => Some(lay.edge_mon_box),
        HoverTarget::DeskFps(i) => lay.desk_fps_btns.get(i).copied(),
        HoverTarget::FsFps(i) => lay.fs_fps_btns.get(i).copied(),
        HoverTarget::UiAccessBtn => Some(lay.uiaccess_btn),
        HoverTarget::SourcePreset(i) => lay.source_presets.get(i).copied(),
        HoverTarget::SourcePrev => Some(lay.source_prev),
        HoverTarget::SourceNext => Some(lay.source_next),
        HoverTarget::SourceBox => Some(lay.source_box),
        HoverTarget::HkFsLink => Some(lay.tog_hk_fs),
        HoverTarget::HotkeyRow(i) => lay.hk_rows.get(i).copied(),
        HoverTarget::HotkeyResetBtn => Some(lay.hk_reset_btn),
        HoverTarget::UpdateCheckBtn => Some(lay.update_check_btn),
        HoverTarget::UpdateInstallBtn => Some(lay.update_install_btn),
        HoverTarget::UpdateOpenPageBtn => Some(lay.update_open_btn),
        HoverTarget::ExportBtn => Some(lay.export_btn),
        HoverTarget::ImportBtn => Some(lay.import_btn),
        HoverTarget::OpenDataBtn => Some(lay.open_data_btn),
    }
}

fn focus_targets_for_tab(cur: &SettingsState, settings: &crate::theme::AppSettings) -> Vec<HoverTarget> {
    let mut v = vec![HoverTarget::Tab(cur.active_tab)];
    match cur.active_tab {
        0 => {
            for i in 0..5 { v.push(HoverTarget::Mode(i)); }
            v.push(HoverTarget::Toggle(14));
            v.push(HoverTarget::Toggle(13));
            v.push(HoverTarget::Slider);
        }
        1 => {
            for i in 0..6 { v.push(HoverTarget::Palette(i)); }
        }
        2 => {
            v.push(HoverTarget::Toggle(6));
            if settings.joker_mode {
                v.push(HoverTarget::JokerPackBtn);
                v.push(HoverTarget::JokerReloadBtn);
            }
            v.push(HoverTarget::Toggle(9));
            if settings.dancer_mode {
                v.push(HoverTarget::DancerAddBtn);
                v.push(HoverTarget::DancerSideBtn);
                v.push(HoverTarget::DancerPackBtn);
                let total = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                let (page, pages) = clamped_hero_page(cur.hero_page, total);
                if pages > 1 {
                    v.push(HoverTarget::DancerPagePrev);
                    v.push(HoverTarget::DancerPageNext);
                }
                let start = page * HEROES_PER_PAGE;
                let vis = total.saturating_sub(start).min(HEROES_PER_PAGE);
                for i in 0..vis {
                    v.push(HoverTarget::DancerHeroRow(i));
                }
            }
        }
        3 => {
            v.push(HoverTarget::Toggle(4));
            if settings.show_lyrics {
                v.push(HoverTarget::Toggle(15));
                v.push(HoverTarget::OffsetMinus);
                v.push(HoverTarget::OffsetPlus);
                v.push(HoverTarget::LyricsClearCacheBtn);
            }
            v.push(HoverTarget::Toggle(22));
        }
        4 => {
            for i in 0..3 { v.push(HoverTarget::SourcePreset(i)); }
            v.push(HoverTarget::SourceBox);
            v.push(HoverTarget::Toggle(0));
            v.push(HoverTarget::Toggle(12));
            v.push(HoverTarget::Toggle(1));
            v.push(HoverTarget::Toggle(2));
            v.push(HoverTarget::Toggle(11));
            if !updater::is_uiaccess_active() { v.push(HoverTarget::UiAccessBtn); }
            for i in 0..4 { v.push(HoverTarget::DeskFps(i)); }
            for i in 0..4 { v.push(HoverTarget::FsFps(i)); }
            for i in 0..3 { v.push(HoverTarget::Form(i)); }
            match settings.window_form {
                WindowForm::Card => v.push(HoverTarget::Toggle(18)),
                WindowForm::DynamicIsland => v.push(HoverTarget::ResetIslandBtn),
                WindowForm::EdgeAura => {
                    for i in 0..3 { v.push(HoverTarget::EdgePreset(i)); }
                    v.push(HoverTarget::EdgeIntSlider);
                    v.push(HoverTarget::EdgeHeightSlider);
                    v.push(HoverTarget::EdgeMonBox);
                }
            }
        }
        5 => {
            v.push(HoverTarget::Toggle(19));
            v.push(HoverTarget::Toggle(21));
            v.push(HoverTarget::HkFsLink);
            for i in 0..10 { v.push(HoverTarget::HotkeyRow(i)); }
            v.push(HoverTarget::HotkeyResetBtn);
        }
        _ => {
            v.push(HoverTarget::UpdateCheckBtn);
            if matches!(updater::snapshot().status, UpdateStatus::Available { .. }) {
                v.push(HoverTarget::UpdateInstallBtn);
            }
            v.push(HoverTarget::UpdateOpenPageBtn);
            v.push(HoverTarget::ExportBtn);
            v.push(HoverTarget::ImportBtn);
            v.push(HoverTarget::OpenDataBtn);
        }
    }
    v.push(HoverTarget::RailExit);
    v.push(HoverTarget::RailStatus);
    v
}

fn keycap_width(token: &str, dpi: i32) -> i32 {
    let chars = token.chars().count() as i32;
    let raw = chars * 7 + 12;
    scale(raw.max(24), dpi)
}

fn layout_keycaps(label: &str, right: i32, dpi: i32) -> Vec<(&str, BoxRc)> {
    let gap = scale(3, dpi);
    let tokens: Vec<&str> = label.split(" + ").collect();
    let mut out = Vec::with_capacity(tokens.len());
    let mut cursor_r = right;
    for tok in tokens.into_iter().rev() {
        let kw = keycap_width(tok, dpi);
        let rc = BoxRc { l: cursor_r - kw, t: 0, r: cursor_r, b: 0 };
        out.push((tok, rc));
        cursor_r -= kw + gap;
    }
    out.reverse();
    out
}


fn media_hash(title: &str, app: &str, playing: bool) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in title.bytes().chain(app.bytes()).chain(std::iter::once(playing as u8)) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn draw_check_mark(buf: &mut [u32], w: usize, h: usize, box_rc: BoxRc, color: (u8, u8, u8)) {
    let px_col = pack_px(color.0, color.1, color.2);
    let bw = (box_rc.r - box_rc.l).max(1) as f32;
    let bh = (box_rc.b - box_rc.t).max(1) as f32;
    let p0 = (box_rc.l as f32 + bw * 0.24, box_rc.t as f32 + bh * 0.52);
    let p1 = (box_rc.l as f32 + bw * 0.43, box_rc.t as f32 + bh * 0.72);
    let p2 = (box_rc.l as f32 + bw * 0.78, box_rc.t as f32 + bh * 0.30);
    let stroke = |buf: &mut [u32], a: (f32, f32), b: (f32, f32)| {
        let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) * 2.0).ceil() as i32;
        for s in 0..=steps {
            let t = if steps > 0 { s as f32 / steps as f32 } else { 0.0 };
            let x = (a.0 + (b.0 - a.0) * t).round() as i32;
            let y = (a.1 + (b.1 - a.1) * t).round() as i32;
            for oy in 0..=1 {
                for ox in 0..=1 {
                    let xx = x + ox;
                    let yy = y + oy;
                    if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                        buf[yy as usize * w + xx as usize] = px_col;
                    }
                }
            }
        }
    };
    stroke(buf, p0, p1);
    stroke(buf, p1, p2);
}


unsafe fn pick_settings_json(owner: HWND, save: bool) -> Option<std::path::PathBuf> {
    let filter_str = "Настройки JSON\0*.json\0Все файлы\0*.*\0\0";
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w = to_wide(if save {
        "Экспорт настроек PulseScope"
    } else {
        "Импорт настроек PulseScope"
    });
    let mut file_buf = vec![0u16; 1024];
    if save {
        let def: Vec<u16> = "pulsescope-settings.json".encode_utf16().collect();
        let n = def.len().min(file_buf.len() - 1);
        file_buf[..n].copy_from_slice(&def[..n]);
    }
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.Flags = if save {
        OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    } else {
        OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    };
    let ok = if save {
        GetSaveFileNameW(&mut ofn)
    } else {
        GetOpenFileNameW(&mut ofn)
    };
    if ok != 0 {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let mut s = String::from_utf16_lossy(&file_buf[..end]);
        if !s.is_empty() {
            if save && !s.to_ascii_lowercase().ends_with(".json") {
                s.push_str(".json");
            }
            return Some(std::path::PathBuf::from(s));
        }
    }
    None
}

unsafe fn pick_media_file(owner: HWND, title: &str) -> Option<std::path::PathBuf> {
    let filter_str = "Анимации и картинки\0*.gif;*.webp;*.png;*.jpg;*.jpeg;*.bmp\0GIF-анимации\0*.gif\0Все файлы\0*.*\0\0";
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w = to_wide(title);
    let mut file_buf = vec![0u16; 1024];
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if GetOpenFileNameW(&mut ofn) != 0 {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let s = String::from_utf16_lossy(&file_buf[..end]);
        if !s.is_empty() {
            return Some(std::path::PathBuf::from(s));
        }
    }
    None
}

fn draw_text(hdc: HDC, font: HFONT, text: &str, rc: RECT, color: (u8, u8, u8), flags: u32) {
    unsafe {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, rgb(color));
        let mut r = rc;
        let w = to_wide(text);
        DrawTextW(hdc, w.as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

fn draw_text_wrap(hdc: HDC, font: HFONT, text: &str, rc: RECT, color: (u8, u8, u8), flags: u32) {
    unsafe {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, rgb(color));
        let mut r = rc;
        let w = to_wide(text);
        DrawTextW(hdc, w.as_ptr(), -1, &mut r, flags | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

fn update_drag(lay: &TabLayout, x: i32, _y: i32, persist: bool) {
    let mut cur = st();
    match cur.drag {
        DragTarget::Header { grab_dx, grab_dy } => {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                GetCursorPos(&mut pt);
            }
            let raw_x = pt.x - grab_dx;
            let raw_y = pt.y - grab_dy;
            let (new_x, new_y, side) = compute_settings_dock(
                raw_x,
                raw_y,
                cur.win_w,
                cur.dpi,
                ui::main_widget_rect(),
            );
            if side != cur.dock_side {
                cur.dock_side = side;
                cur.dirty = true;
            }
            if side != DockSide::None {
                cur.dock_glow = 1.0;
            }
            if new_x != cur.win_x || new_y != cur.win_y {
                cur.win_x = new_x;
                cur.win_y = new_y;
                cur.pos_dirty = true;
            }
            set_st(cur);
        }
        DragTarget::Opacity => {
            let ins = scale(8, cur.dpi);
            let span = (lay.slider_rect.w() - ins * 2).max(1) as f32;
            let t = ((x - (lay.slider_rect.l + ins)) as f32 / span).clamp(0.0, 1.0);
            let pct = (35.0 + t * 65.0).round() as u8;
            ui::set_opacity_pct(pct, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::EdgeIntensity => {
            let ins = scale(8, cur.dpi);
            let span = (lay.edge_int_slider.w() - ins * 2).max(1) as f32;
            let t = ((x - (lay.edge_int_slider.l + ins)) as f32 / span).clamp(0.0, 1.0);
            let pct = (20.0 + t * 140.0).round() as u8;
            ui::set_edge_intensity_pct(pct, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::EdgeHeight => {
            let ins = scale(8, cur.dpi);
            let span = (lay.edge_h_slider.w() - ins * 2).max(1) as f32;
            let t = ((x - (lay.edge_h_slider.l + ins)) as f32 / span).clamp(0.0, 1.0);
            let px = (12.0 + t * 44.0).round() as u8;
            ui::set_edge_height_px(px, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::None => {}
    }
}

fn cycle_source(dir: isize) {
    let (settings, sources) = ui::current_settings_and_sources();
    let mut options: Vec<String> = Vec::with_capacity(sources.len() + 1);
    options.push(String::new());
    for name in sources {
        if !options.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
            options.push(name);
        }
    }
    let cur_idx = options
        .iter()
        .position(|o| o.eq_ignore_ascii_case(&settings.preferred_source))
        .unwrap_or(0) as isize;
    let next = (cur_idx + dir).rem_euclid(options.len() as isize) as usize;
    ui::set_preferred_source(options[next].clone());
}

unsafe fn present_settings() {
    let cur = st();
    if cur.hwnd.is_null() || !cur.visible {
        return;
    }
    let w = cur.win_w;
    let h = cur.win_h;
    if w <= 0 || h <= 0 {
        return;
    }
    let (settings, _) = ui::current_settings_and_sources();
    let lay = layout_for_settings(w, h, cur.dpi, &settings);

    let screen_dc = GetDC(ptr::null_mut());
    if screen_dc.is_null() {
        return;
    }

    SURFACE.with(|cell| {
        let mut opt = cell.borrow_mut();
        let needs_new = opt.as_ref().map(|s| s.w != w || s.h != h).unwrap_or(true);
        if needs_new {
            if let Some(old) = opt.take() {
                old.destroy();
            }
            *opt = DibBuf::new(screen_dc, w, h);
        }
        let Some(surf) = opt.as_ref() else {
            return;
        };

        let buf = std::slice::from_raw_parts_mut(surf.bits, (w * h) as usize);
        let uw = w as usize;
        let uh = h as usize;
        let sc = |v: i32| scale(v, cur.dpi) as f32;

        // Background + Left vertical rail + hairline dividers + specular top sheen
        let bg_px = pack_px(BG_TOP.0, BG_TOP.1, BG_TOP.2);
        buf.fill(bg_px);
        let rail_rc = lay.tab_bar;
        fill_rect_solid(buf, uw, uh, rail_rc, RAIL_BG, 1.0);
        // Right border of vertical rail
        for y in lay.header_h..h {
            blend_px(buf, uw, uh, rail_rc.r, y, BORDER, 0.9);
        }
        // Header bottom hairline
        for x in 0..w {
            blend_px(buf, uw, uh, x, lay.header_h, BORDER, 0.9);
        }
        draw_top_sheen(buf, uw, uh, scale(20, cur.dpi), w - scale(20, cur.dpi), 1, 0.24);

        // Mini logo mark in header
        let logo_rc = BoxRc {
            l: scale(14, cur.dpi),
            t: scale(10, cur.dpi),
            r: scale(40, cur.dpi),
            b: scale(36, cur.dpi),
        };
        fill_round(buf, uw, uh, logo_rc, CARD_BG, BORDER_STRONG, sc(7));
        let lcx = (logo_rc.l + logo_rc.r) / 2;
        let lcy = (logo_rc.t + logo_rc.b) / 2;
        for (dx, hh) in [(-5, 3), (-2, 6), (1, 4), (4, 5)] {
            fill_rect_solid(
                buf, uw, uh,
                BoxRc { l: lcx + scale(dx, cur.dpi), t: lcy + scale(3 - hh, cur.dpi), r: lcx + scale(dx + 1, cur.dpi) + 1, b: lcy + scale(4, cur.dpi) },
                ACCENT, 0.95,
            );
        }

        // Version pill in header
        let ver_pill = BoxRc {
            l: scale(134, cur.dpi),
            t: scale(13, cur.dpi),
            r: scale(196, cur.dpi),
            b: scale(33, cur.dpi),
        };
        fill_round(buf, uw, uh, ver_pill, PILL_BG, BORDER, sc(6));

        // Window caption buttons: Minimize, Maximize/Restore, Close (with pressed states)
        let min_fill = btn_fill(CARD_BG, PILL_HOVER, HoverTarget::Minimize, &cur);
        fill_round(buf, uw, uh, lay.min_btn, min_fill, BORDER, sc(8));
        let max_fill = btn_fill(CARD_BG, PILL_HOVER, HoverTarget::Maximize, &cur);
        fill_round(buf, uw, uh, lay.max_btn, max_fill, BORDER, sc(8));
        let close_fill = btn_fill(CARD_BG, EXIT_BG_HOVER, HoverTarget::Close, &cur);
        let close_bd = if cur.hover == HoverTarget::Close || cur.pressed == HoverTarget::Close { EXIT_BORDER } else { BORDER };
        fill_round(buf, uw, uh, lay.close_btn, close_fill, close_bd, sc(8));

        // Vertical rail hover + sliding secondary active pill + crisp 2.5px left white accent bar
        for (i, &trc) in lay.tabs.iter().enumerate() {
            if cur.hover == HoverTarget::Tab(i) && cur.active_tab != i {
                fill_round(buf, uw, uh, trc, PILL_BG, BORDER_SOFT_COL, sc(8));
            }
        }
        let step_y = (lay.tabs[1].t - lay.tabs[0].t) as f32;
        let pill_t = (lay.tabs[0].t as f32 + cur.tab_anim * step_y).round() as i32;
        let active_pill = BoxRc {
            l: lay.tabs[0].l,
            t: pill_t,
            r: lay.tabs[0].r,
            b: pill_t + lay.tabs[0].h(),
        };
        fill_round(buf, uw, uh, active_pill, SOFT_ACTIVE, BORDER_RIM, sc(8));
        // Left accent bar (2.5px equivalent)
        fill_round(
            buf,
            uw,
            uh,
            BoxRc {
                l: active_pill.l + scale(1, cur.dpi),
                t: active_pill.t + scale(8, cur.dpi),
                r: active_pill.l + scale(4, cur.dpi),
                b: active_pill.b - scale(8, cur.dpi),
            },
            ACCENT,
            ACCENT,
            1.5,
        );
        // Rail tab icons
        for (i, &trc) in lay.tabs.iter().enumerate() {
            let col = if cur.active_tab == i || cur.hover == HoverTarget::Tab(i) {
                TEXT_PRI
            } else {
                TEXT_MUTED
            };
            draw_tab_icon(
                buf,
                uw,
                uh,
                i,
                (trc.l + scale(17, cur.dpi), (trc.t + trc.b) / 2),
                col,
                cur.dpi,
            );
        }

        // Bottom Exit button (two-click confirm) + clickable widget visibility toggle chip
        let exit_base = if cur.confirm_exit { EXIT_BG_HOVER } else { EXIT_BG };
        let exit_hov = if cur.confirm_exit { (82, 26, 32) } else { EXIT_BG_HOVER };
        let exit_fill = btn_fill(exit_base, exit_hov, HoverTarget::RailExit, &cur);
        let exit_bord = if cur.confirm_exit || cur.hover == HoverTarget::RailExit { EXIT_BORDER_HOVER } else { EXIT_BORDER };
        fill_round(buf, uw, uh, lay.rail_exit_btn, exit_fill, exit_bord, sc(7));

        let rail_badge = lay.rail_status_btn;
        let rb_fill = btn_fill(CARD_BG, PILL_HOVER, HoverTarget::RailStatus, &cur);
        let rb_bord = if cur.hover == HoverTarget::RailStatus { BORDER_RIM } else { BORDER };
        fill_round(buf, uw, uh, rail_badge, rb_fill, rb_bord, sc(7));
        let status_dot_col = if ui::main_widget_rect().is_some() { (52, 211, 153) } else { TEXT_MUTED };
        fill_circle(
            buf,
            uw,
            uh,
            ((rail_badge.l + scale(11, cur.dpi)) as f32, (rail_badge.t + rail_badge.b) as f32 * 0.5),
            sc(3),
            status_dot_col,
            status_dot_col,
        );

        let cov_cols = ui::current_cover_colors();
        let (media_title, media_app, media_playing) = ui::current_media_summary();

        let pal_vals = [
            PaletteKind::Cover,
            PaletteKind::Mono,
            PaletteKind::Titanium,
            PaletteKind::Solar,
            PaletteKind::Ocean,
            PaletteKind::Aurora,
        ];
        let mode_vals = [
            VizMode::Bars,
            VizMode::Mirror,
            VizMode::Radial,
            VizMode::Particles,
            VizMode::Ferrofluid,
        ];
        let form_vals = [
            WindowForm::Card,
            WindowForm::DynamicIsland,
            WindowForm::EdgeAura,
        ];

        // Shared live track header on Scene & Color tabs
        if cur.active_tab == 0 || cur.active_tab == 1 {
            fill_round(buf, uw, uh, lay.live_card, CARD_BG, BORDER, sc(12));
            draw_top_sheen(buf, uw, uh, lay.live_card.l + scale(16, cur.dpi), lay.live_card.r - scale(16, cur.dpi), lay.live_card.t + 1, 0.16);
            let sw = BoxRc {
                l: lay.live_card.l + scale(12, cur.dpi),
                t: lay.live_card.t + scale(11, cur.dpi),
                r: lay.live_card.l + scale(44, cur.dpi),
                b: lay.live_card.t + scale(43, cur.dpi),
            };
            fill_gradient_bar(buf, uw, uh, sw, settings.palette, cov_cols, sc(8));
            let chip = BoxRc {
                l: lay.live_card.r - scale(86, cur.dpi),
                t: lay.live_card.t + scale(15, cur.dpi),
                r: lay.live_card.r - scale(12, cur.dpi),
                b: lay.live_card.t + scale(39, cur.dpi),
            };
            fill_round(buf, uw, uh, chip, PILL_BG, BORDER_STRONG, sc(7));
            // Compact live 8-bar audio meter directly inside the track banner
            let bars = ui::current_audio_bars_mini();
            let meter_r = chip.l - scale(10, cur.dpi);
            let bw = scale(3, cur.dpi);
            let bgap = scale(2, cur.dpi);
            let meter_w = 8 * bw + 7 * bgap;
            let mx0 = meter_r - meter_w;
            let max_bh = scale(20, cur.dpi) as f32;
            let bot_y = lay.live_card.t + scale(37, cur.dpi);
            for (bi, &val) in bars.iter().enumerate() {
                let bh = (2.0 + val.clamp(0.0, 1.0) * (max_bh - 2.0)).round() as i32;
                let bl = mx0 + bi as i32 * (bw + bgap);
                let col = settings.palette.sample_color_with_custom(cov_cols, bi as f32 / 7.0, 0.72, 0.5);
                fill_round(buf, uw, uh, BoxRc { l: bl, t: bot_y - bh, r: bl + bw, b: bot_y }, col, col, 1.0);
            }
        }

        match cur.active_tab {
            0 => {
                // Hero mode selector card with corner L-brackets + geometric glyphs
                fill_round(buf, uw, uh, lay.mode_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.mode_card, cur.dpi);
                for (i, &m) in mode_vals.iter().enumerate() {
                    let on = !settings.adaptive_mood && settings.mode == m;
                    let auto_on = settings.adaptive_mood && settings.mode == m;
                    let hov = cur.hover == HoverTarget::Mode(i);
                    let fill = if on {
                        ACCENT
                    } else if auto_on {
                        SOFT_ACTIVE
                    } else if hov {
                        PILL_HOVER
                    } else {
                        PILL_BG
                    };
                    let bcol = if on {
                        ACCENT
                    } else if auto_on {
                        BORDER_RIM
                    } else if hov {
                        BORDER_STRONG
                    } else {
                        BORDER
                    };
                    fill_round(buf, uw, uh, lay.modes[i], fill, bcol, sc(8));
                    let gcol = if on { TEXT_DARK } else { TEXT_PRI };
                    let mcy = (lay.modes[i].t + lay.modes[i].b) / 2;
                    draw_mode_glyph(
                        buf,
                        uw,
                        uh,
                        i,
                        ((lay.modes[i].l + lay.modes[i].r) / 2, mcy - scale(10, cur.dpi)),
                        gcol,
                        cur.dpi,
                    );
                }
                let mdiv_y = lay.mode_desc_rc.b + scale(6, cur.dpi);
                for x in lay.tog_adaptive.l..=lay.tog_adaptive.r {
                    blend_px(buf, uw, uh, x, mdiv_y, BORDER, 0.72);
                }
                draw_toggle_hover(buf, uw, uh, lay.tog_adaptive, 14, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_adaptive, cur.tog_anim[14], cur.dpi);

                // 2-column Bento row: Atmosphere | Opacity
                fill_round(buf, uw, uh, lay.extras_card, CARD_BG, BORDER, sc(12));
                draw_toggle_hover(buf, uw, uh, lay.tog_atmosphere, 13, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_atmosphere, cur.tog_anim[13], cur.dpi);
                fill_round(buf, uw, uh, lay.opacity_card, CARD_BG, BORDER, sc(12));
                let th = scale(6, cur.dpi);
                let ins = scale(8, cur.dpi);
                let cy = (lay.slider_rect.t + lay.slider_rect.b) / 2;
                let track = BoxRc {
                    l: lay.slider_rect.l + ins,
                    t: cy - th / 2,
                    r: (lay.slider_rect.r - ins).max(lay.slider_rect.l + ins + 4),
                    b: cy + th / 2,
                };
                let frac = ((settings.opacity_pct as f32 - 35.0) / 65.0).clamp(0.0, 1.0);
                let kx = track.l as f32 + frac * track.w() as f32;
                fill_round(buf, uw, uh, track, PILL_BG, BORDER, th as f32 * 0.5);
                let fill_tr = BoxRc { l: track.l, t: track.t, r: kx.round() as i32, b: track.b };
                if fill_tr.r > fill_tr.l + 2 {
                    fill_round(buf, uw, uh, fill_tr, ACCENT, ACCENT, th as f32 * 0.5);
                }
                let kr = if cur.drag == DragTarget::Opacity || cur.hover == HoverTarget::Slider {
                    sc(9)
                } else {
                    sc(7)
                };
                fill_circle(buf, uw, uh, (kx, cy as f32), kr, TEXT_PRI, BORDER_RIM);
            }
            1 => {
                // Clean 6-palette visual gallery with 12-bar live mini spectrums
                fill_round(buf, uw, uh, lay.pal_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.pal_card, cur.dpi);
                for (i, &p) in pal_vals.iter().enumerate() {
                    let on = settings.palette == p;
                    let hov = cur.hover == HoverTarget::Palette(i);
                    let card = lay.pals[i];
                    let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { BORDER_RIM } else if hov { BORDER_STRONG } else { BORDER };
                    fill_round(buf, uw, uh, card, fill, bcol, sc(10));
                    if on {
                        let dot_x = (card.r - scale(13, cur.dpi)) as f32;
                        let dot_y = (card.t + scale(20, cur.dpi)) as f32;
                        let dcol = p.sample_color_with_custom(cov_cols, 0.85, 0.85, 0.5);
                        fill_circle(buf, uw, uh, (dot_x, dot_y), sc(3) + 0.5, dcol, ACCENT);
                    }
                    let strip = BoxRc {
                        l: card.l + scale(12, cur.dpi),
                        t: card.t + scale(54, cur.dpi),
                        r: card.r - scale(12, cur.dpi),
                        b: (card.b - scale(12, cur.dpi)).max(card.t + scale(72, cur.dpi)),
                    };
                    draw_mini_spectrum(buf, uw, uh, strip, p, cov_cols, cur.dpi);
                }
            }
            2 => {
                // Characters tab (progressive disclosure: pack buttons only when enabled)
                fill_round(buf, uw, uh, lay.joker_card, CARD_BG, BORDER, sc(12));
                draw_toggle_hover(buf, uw, uh, lay.tog_joker, 6, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_joker, cur.tog_anim[6], cur.dpi);
                if settings.joker_mode {
                    let jp_fill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::JokerPackBtn, &cur);
                    fill_round(buf, uw, uh, lay.joker_pack_btn, jp_fill, if cur.hover == HoverTarget::JokerPackBtn { ACCENT } else { BORDER }, sc(8));
                    let jr_fill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::JokerReloadBtn, &cur);
                    fill_round(buf, uw, uh, lay.joker_reload_btn, jr_fill, if cur.hover == HoverTarget::JokerReloadBtn { ACCENT } else { BORDER }, sc(8));
                }

                fill_round(buf, uw, uh, lay.dancer_card, CARD_BG, BORDER, sc(12));
                draw_toggle_hover(buf, uw, uh, lay.tog_dancer, 9, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_dancer, cur.tog_anim[9], cur.dpi);
                if settings.dancer_mode {
                    let add_fill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::DancerAddBtn, &cur);
                    fill_round(buf, uw, uh, lay.dancer_add_btn, add_fill, if cur.hover == HoverTarget::DancerAddBtn { ACCENT } else { BORDER_STRONG }, sc(8));
                    let ds_fill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::DancerSideBtn, &cur);
                    fill_round(buf, uw, uh, lay.dancer_side_btn, ds_fill, if cur.hover == HoverTarget::DancerSideBtn { BORDER_RIM } else { BORDER }, sc(8));
                    let dp_fill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::DancerPackBtn, &cur);
                    fill_round(buf, uw, uh, lay.dancer_pack_btn, dp_fill, if cur.hover == HoverTarget::DancerPackBtn { BORDER_RIM } else { BORDER }, sc(8));

                    let entries = ui::dancer_library_entries();
                    let active_ids = ui::active_dancer_ids();
                    let total_items = BUILTIN_HEROES.len() + entries.len();
                    let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
                    if pages > 1 {
                        let ph = cur.hover == HoverTarget::DancerPagePrev;
                        fill_round(buf, uw, uh, lay.dancer_page_prev, if ph { PILL_HOVER } else { PILL_BG }, if ph { BORDER_RIM } else { BORDER }, sc(6));
                        let nh = cur.hover == HoverTarget::DancerPageNext;
                        fill_round(buf, uw, uh, lay.dancer_page_next, if nh { PILL_HOVER } else { PILL_BG }, if nh { BORDER_RIM } else { BORDER }, sc(6));
                    }

                    let start_idx = page * HEROES_PER_PAGE;
                    let vis_count = total_items.saturating_sub(start_idx).min(HEROES_PER_PAGE);
                    let cb_sz = scale(14, cur.dpi);
                    for (vis_i, &rc) in lay.dancer_list_rows.iter().enumerate().take(vis_count) {
                        let g_idx = start_idx + vis_i;
                        let (id_str, is_custom) = if g_idx < BUILTIN_HEROES.len() {
                            (BUILTIN_HEROES[g_idx].0.hero_id(), false)
                        } else {
                            (entries[g_idx - BUILTIN_HEROES.len()].id.as_str(), true)
                        };
                        let on = active_ids.iter().any(|x| x == id_str);
                        let row_hov = cur.hover == HoverTarget::DancerHeroRow(vis_i);
                        let fill = if on { SOFT_ACTIVE } else if row_hov { PILL_HOVER } else { PILL_BG };
                        let bord = if on { BORDER_RIM } else { BORDER };
                        fill_round(buf, uw, uh, rc, fill, bord, sc(8));

                        let cb_t = rc.t + (rc.b - rc.t - cb_sz) / 2;
                        let cb_rc = BoxRc {
                            l: rc.l + scale(8, cur.dpi),
                            t: cb_t,
                            r: rc.l + scale(8, cur.dpi) + cb_sz,
                            b: cb_t + cb_sz,
                        };
                        fill_round(
                            buf,
                            uw,
                            uh,
                            cb_rc,
                            if on { ACCENT } else { CARD_BG },
                            if on { ACCENT } else { BORDER_STRONG },
                            sc(4),
                        );
                        if on {
                            draw_check_mark(buf, uw, uh, cb_rc, BG_TOP);
                        }
                        let th_sz = scale(20, cur.dpi);
                        let th_x = cb_rc.r + scale(7, cur.dpi);
                        let th_y = rc.t + (rc.b - rc.t - th_sz) / 2;
                        draw_hero_thumb_20(buf, uw, uh, id_str, th_x, th_y, th_sz);

                        let (_, badge_rc, del_opt) = hero_row_parts(rc, cur.dpi, is_custom);
                        fill_round(buf, uw, uh, badge_rc, CARD_BG, BORDER, sc(5));
                        if let Some(del_rc) = del_opt {
                            let d_hov = cur.hover == HoverTarget::DancerHeroDel(vis_i);
                            let d_conf = cur.confirm_del_vis == vis_i as i32;
                            let dfill = if d_conf {
                                (160, 42, 48)
                            } else if d_hov {
                                (64, 24, 28)
                            } else {
                                CARD_BG
                            };
                            let dbord = if d_conf {
                                EXIT_BORDER_HOVER
                            } else if d_hov {
                                (180, 68, 76)
                            } else {
                                BORDER
                            };
                            fill_round(buf, uw, uh, del_rc, dfill, dbord, sc(5));
                        }
                    }
                }

                fill_round(buf, uw, uh, lay.heroes_tip_card, CARD_BG, BORDER, sc(12));
            }
            3 => {
                // Lyrics card (LRCLIB only — no STT / Gemini / Groq)
                fill_round(buf, uw, uh, lay.lyrics_card, CARD_BG, BORDER, sc(12));
                draw_toggle_hover(buf, uw, uh, lay.tog_lyrics, 4, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_lyrics, cur.tog_anim[4], cur.dpi);
                if settings.show_lyrics {
                    draw_toggle_hover(buf, uw, uh, lay.tog_living_lyrics, 15, &cur, cur.dpi);
                    draw_toggle_anim(buf, uw, uh, lay.tog_living_lyrics, cur.tog_anim[15], cur.dpi);
                    let obord = if cur.hover == HoverTarget::OffsetReset { BORDER_RIM } else { BORDER };
                    fill_round(buf, uw, uh, lay.offset_box, PILL_BG, obord, sc(8));
                    let m_fill = btn_fill(CARD_BG, PILL_HOVER, HoverTarget::OffsetMinus, &cur);
                    let m_bord = if cur.hover == HoverTarget::OffsetMinus { ACCENT } else { BORDER_STRONG };
                    fill_round(
                        buf, uw, uh,
                        BoxRc { l: lay.offset_minus.l + 2, t: lay.offset_minus.t + 2, r: lay.offset_minus.r - 1, b: lay.offset_minus.b - 2 },
                        m_fill, m_bord, sc(6),
                    );
                    let p_fill = btn_fill(CARD_BG, PILL_HOVER, HoverTarget::OffsetPlus, &cur);
                    let p_bord = if cur.hover == HoverTarget::OffsetPlus { ACCENT } else { BORDER_STRONG };
                    fill_round(
                        buf, uw, uh,
                        BoxRc { l: lay.offset_plus.l + 1, t: lay.offset_plus.t + 2, r: lay.offset_plus.r - 2, b: lay.offset_plus.b - 2 },
                        p_fill, p_bord, sc(6),
                    );
                    let overrides = ui::current_lyrics_offsets_list();
                    for (i, _) in overrides.iter().take(MAX_OFFSET_CHIPS).enumerate() {
                        let cfill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::OffsetChip(i), &cur);
                        let cbord = if cur.hover == HoverTarget::OffsetChip(i) { EXIT_BORDER_HOVER } else { BORDER };
                        fill_round(buf, uw, uh, lay.offset_chips[i], cfill, cbord, sc(6));
                    }
                    let ccf = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::LyricsClearCacheBtn, &cur);
                    fill_round(buf, uw, uh, lay.lyrics_clear_cache_btn, ccf, if cur.hover == HoverTarget::LyricsClearCacheBtn { BORDER_RIM } else { BORDER }, sc(7));
                }

                // EdgeAura subtitles card (single canonical toggle lives in Text tab)
                fill_round(buf, uw, uh, lay.edge_sub_card, CARD_BG, BORDER, sc(12));
                draw_toggle_hover(buf, uw, uh, lay.tog_edge_subtitles, 22, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_edge_subtitles, cur.tog_anim[22], cur.dpi);

                // Live lyrics status & preview card (fills lower area meaningfully)
                fill_round(buf, uw, uh, lay.lyrics_preview_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.lyrics_preview_card, cur.dpi);
            }
            4 => {
                // Source card + filter presets (left column)
                fill_round(buf, uw, uh, lay.source_card, CARD_BG, BORDER, sc(12));
                let filters = [SourceFilter::Auto, SourceFilter::MusicOnly, SourceFilter::VideoOnly];
                for (i, &sf) in filters.iter().enumerate() {
                    let on = settings.source_filter == sf;
                    let fill = if on { SOFT_ACTIVE } else { btn_fill(PILL_BG, PILL_HOVER, HoverTarget::SourcePreset(i), &cur) };
                    let bcol = if on { BORDER_RIM } else { BORDER };
                    fill_round(buf, uw, uh, lay.source_presets[i], fill, bcol, sc(8));
                }
                let sfill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::SourceBox, &cur);
                fill_round(buf, uw, uh, lay.source_box, sfill, if cur.hover == HoverTarget::SourceBox { BORDER_RIM } else { BORDER }, sc(8));
                if cur.hover == HoverTarget::SourcePrev || cur.pressed == HoverTarget::SourcePrev {
                    fill_round(
                        buf, uw, uh,
                        BoxRc { l: lay.source_prev.l + 2, t: lay.source_prev.t + 2, r: lay.source_prev.r - 1, b: lay.source_prev.b - 2 },
                        btn_fill(CARD_BG, PILL_HOVER, HoverTarget::SourcePrev, &cur), BORDER_STRONG, sc(6),
                    );
                }
                if cur.hover == HoverTarget::SourceNext || cur.pressed == HoverTarget::SourceNext {
                    fill_round(
                        buf, uw, uh,
                        BoxRc { l: lay.source_next.l + 1, t: lay.source_next.t + 2, r: lay.source_next.r - 2, b: lay.source_next.b - 2 },
                        btn_fill(CARD_BG, PILL_HOVER, HoverTarget::SourceNext, &cur), BORDER_STRONG, sc(6),
                    );
                }
                draw_toggle_hover(buf, uw, uh, lay.tog_media, 0, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_media, cur.tog_anim[0], cur.dpi);
                draw_toggle_hover(buf, uw, uh, lay.tog_media_ctrl, 12, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_media_ctrl, cur.tog_anim[12], cur.dpi);

                // Window form card (Card | DynamicIsland | EdgeAura + live preview)
                fill_round(buf, uw, uh, lay.spatial_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.spatial_card, cur.dpi);
                for (i, &fm) in form_vals.iter().enumerate() {
                    let on = settings.window_form == fm;
                    let fill = if on { ACCENT } else { btn_fill(PILL_BG, PILL_HOVER, HoverTarget::Form(i), &cur) };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.forms[i], fill, bcol, sc(8));
                }
                match settings.window_form {
                    WindowForm::Card => {
                        draw_toggle_hover(buf, uw, uh, lay.tog_dock, 18, &cur, cur.dpi);
                        draw_toggle_anim(buf, uw, uh, lay.tog_dock, cur.tog_anim[18], cur.dpi);
                        let pv = BoxRc {
                            l: lay.tog_dock.l,
                            t: lay.tog_dock.b + scale(10, cur.dpi),
                            r: lay.tog_dock.r,
                            b: lay.spatial_card.b - scale(14, cur.dpi),
                        };
                        draw_card_preview(buf, uw, uh, pv, settings.palette, cov_cols, settings.dock_to_player, cur.dpi);
                    }
                    WindowForm::DynamicIsland => {
                        let rfill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::ResetIslandBtn, &cur);
                        fill_round(buf, uw, uh, lay.reset_island_btn, rfill, if cur.hover == HoverTarget::ResetIslandBtn { BORDER_RIM } else { BORDER }, sc(8));
                        let pv = BoxRc {
                            l: lay.reset_island_btn.l,
                            t: lay.reset_island_btn.b + scale(10, cur.dpi),
                            r: lay.reset_island_btn.r,
                            b: lay.spatial_card.b - scale(14, cur.dpi),
                        };
                        draw_island_preview(buf, uw, uh, pv, settings.palette, cov_cols, cur.dpi);
                    }
                    WindowForm::EdgeAura => {
                        let presets = [
                            EdgeLayoutPreset::Center,
                            EdgeLayoutPreset::Left,
                            EdgeLayoutPreset::Right,
                        ];
                        for (i, &ep) in presets.iter().enumerate() {
                            let on = settings.edge_layout == ep;
                            let fill = if on { SOFT_ACTIVE } else { btn_fill(PILL_BG, PILL_HOVER, HoverTarget::EdgePreset(i), &cur) };
                            let bcol = if on { BORDER_RIM } else { BORDER };
                            fill_round(buf, uw, uh, lay.edge_presets[i], fill, bcol, sc(8));
                        }
                        draw_edge_preview(
                            buf,
                            uw,
                            uh,
                            lay.edge_preview_rc,
                            EdgePreviewParams {
                                layout: settings.edge_layout,
                                palette: settings.palette,
                                custom: cov_cols,
                                intensity_pct: settings.edge_intensity_pct,
                                height_px: settings.edge_height_px,
                                show_subs: settings.edge_show_subtitles,
                                dpi: cur.dpi,
                            },
                        );
                        let th = scale(6, cur.dpi);
                        let ins = scale(8, cur.dpi);
                        for (rc, frac, active) in [
                            (
                                lay.edge_int_slider,
                                ((settings.edge_intensity_pct as f32 - 20.0) / 140.0).clamp(0.0, 1.0),
                                cur.drag == DragTarget::EdgeIntensity || cur.hover == HoverTarget::EdgeIntSlider,
                            ),
                            (
                                lay.edge_h_slider,
                                ((settings.edge_height_px as f32 - 12.0) / 44.0).clamp(0.0, 1.0),
                                cur.drag == DragTarget::EdgeHeight || cur.hover == HoverTarget::EdgeHeightSlider,
                            ),
                        ] {
                            let cy = (rc.t + rc.b) / 2;
                            let track = BoxRc {
                                l: rc.l + ins,
                                t: cy - th / 2,
                                r: (rc.r - ins).max(rc.l + ins + 4),
                                b: cy + th / 2,
                            };
                            let kx = track.l as f32 + frac * track.w() as f32;
                            fill_round(buf, uw, uh, track, PILL_BG, BORDER, th as f32 * 0.5);
                            let fill_tr = BoxRc { l: track.l, t: track.t, r: kx.round() as i32, b: track.b };
                            if fill_tr.r > fill_tr.l + 2 {
                                fill_round(buf, uw, uh, fill_tr, ACCENT, ACCENT, th as f32 * 0.5);
                            }
                            let kr = if active { sc(9) } else { sc(7) };
                            fill_circle(buf, uw, uh, (kx, cy as f32), kr, TEXT_PRI, BORDER_RIM);
                        }
                        let mfill = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::EdgeMonBox, &cur);
                        fill_round(buf, uw, uh, lay.edge_mon_box, mfill, if cur.hover == HoverTarget::EdgeMonBox { BORDER_RIM } else { BORDER }, sc(8));
                    }
                }

                // Window behavior card (right column)
                fill_round(buf, uw, uh, lay.win_card, CARD_BG, BORDER, sc(12));
                draw_toggle_hover(buf, uw, uh, lay.tog_mini, 1, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_mini, cur.tog_anim[1], cur.dpi);
                draw_toggle_hover(buf, uw, uh, lay.tog_topmost, 2, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_topmost, cur.tog_anim[2], cur.dpi);
                draw_toggle_hover(buf, uw, uh, lay.tog_autohide, 11, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_autohide, cur.tog_anim[11], cur.dpi);
                let uia_on = updater::is_uiaccess_active();
                let uia_hov = cur.hover == HoverTarget::UiAccessBtn;
                let (uia_fill, uia_bord) = if uia_on {
                    (SOFT_ACTIVE, BORDER_RIM)
                } else if uia_hov {
                    (PILL_HOVER, BORDER_RIM)
                } else {
                    (PILL_BG, BORDER_STRONG)
                };
                fill_round(buf, uw, uh, lay.uiaccess_btn, uia_fill, uia_bord, sc(7));
                if uia_on {
                    fill_circle(
                        buf,
                        uw,
                        uh,
                        (
                            (lay.uiaccess_btn.l + scale(12, cur.dpi)) as f32,
                            ((lay.uiaccess_btn.t + lay.uiaccess_btn.b) / 2) as f32,
                        ),
                        sc(3),
                        ACCENT,
                        ACCENT,
                    );
                }
                for (i, &cap) in FpsCap::ALL.iter().enumerate() {
                    let on_d = settings.desktop_fps_cap == cap;
                    let hov_d = cur.hover == HoverTarget::DeskFps(i);
                    let fill_d = if on_d { SOFT_ACTIVE } else if hov_d { PILL_HOVER } else { PILL_BG };
                    let bord_d = if on_d { BORDER_RIM } else { BORDER };
                    fill_round(buf, uw, uh, lay.desk_fps_btns[i], fill_d, bord_d, sc(6));

                    let on_f = settings.fs_fps_cap == cap;
                    let hov_f = cur.hover == HoverTarget::FsFps(i);
                    let fill_f = if on_f { SOFT_ACTIVE } else if hov_f { PILL_HOVER } else { PILL_BG };
                    let bord_f = if on_f { BORDER_RIM } else { BORDER };
                    fill_round(buf, uw, uh, lay.fs_fps_btns[i], fill_f, bord_f, sc(6));
                }
            }
            5 => {
                // Hotkeys tab: grouped rows + individual keycap chips + quiet conflict dot
                fill_round(buf, uw, uh, lay.hk_top_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.hk_top_card, cur.dpi);
                draw_toggle_hover(buf, uw, uh, lay.tog_hk_global, 19, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_global, cur.tog_anim[19], cur.dpi);
                draw_toggle_hover(buf, uw, uh, lay.tog_hk_safe, 21, &cur, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_safe, cur.tog_anim[21], cur.dpi);

                fill_round(buf, uw, uh, lay.hk_list_card, CARD_BG, BORDER, sc(12));
                let div_y = lay.hk_hdr1_rc.t - scale(4, cur.dpi);
                for x in lay.hk_hdr1_rc.l..=lay.hk_hdr1_rc.r {
                    blend_px(buf, uw, uh, x, div_y, BORDER, 0.72);
                }
                for (i, &rc) in lay.hk_rows.iter().enumerate() {
                    let cap = cur.capturing_hk == i as i32;
                    let hov = cur.hover == HoverTarget::HotkeyRow(i);
                    let action = HotkeyAction::ALL[i];
                    let bind = settings.hotkeys.bind(action);
                    let st_reg = ui::hotkey_status(action);
                    let is_err = matches!(st_reg, RegStatus::Conflict | RegStatus::UnsafeBlocked);
                    if hov || cap {
                        fill_round(
                            buf,
                            uw,
                            uh,
                            rc,
                            if cap { SOFT_ACTIVE } else { PILL_BG },
                            if cap { BORDER_RIM } else { BORDER },
                            sc(6),
                        );
                    }
                    if cap {
                        let pill = BoxRc {
                            l: rc.r - scale(164, cur.dpi),
                            t: rc.t + scale(2, cur.dpi),
                            r: rc.r,
                            b: rc.b - scale(2, cur.dpi),
                        };
                        fill_round(buf, uw, uh, pill, ACCENT, ACCENT, sc(5));
                    } else {
                        let lbl = if bind.is_bound() {
                            bind.format_label()
                        } else {
                            "Выкл".to_string()
                        };
                        let caps = layout_keycaps(&lbl, rc.r, cur.dpi);
                        let left_edge = caps.first().map(|c| c.1.l).unwrap_or(rc.r);
                        if is_err {
                            let badge_w = if matches!(st_reg, RegStatus::UnsafeBlocked) {
                                scale(74, cur.dpi)
                            } else {
                                scale(52, cur.dpi)
                            };
                            let badge_rc = BoxRc {
                                l: left_edge - scale(6, cur.dpi) - badge_w,
                                t: rc.t + scale(3, cur.dpi),
                                r: left_edge - scale(6, cur.dpi),
                                b: rc.b - scale(3, cur.dpi),
                            };
                            fill_round(buf, uw, uh, badge_rc, EXIT_BG, EXIT_BORDER, sc(4));
                        }
                        for (_, mut kr) in caps {
                            kr.t = rc.t + scale(2, cur.dpi);
                            kr.b = rc.b - scale(2, cur.dpi);
                            let bd = if is_err { EXIT_BORDER } else { BORDER_STRONG };
                            fill_round(buf, uw, uh, kr, PILL_BG, bd, sc(5));
                            // Subtle keycap bottom edge depth
                            for x in (kr.l + scale(3, cur.dpi))..(kr.r - scale(3, cur.dpi)) {
                                blend_px(buf, uw, uh, x, kr.b - 1, BG_TOP, 0.72);
                            }
                        }
                    }
                }
                let rhov = cur.hover == HoverTarget::HotkeyResetBtn;
                fill_round(buf, uw, uh, lay.hk_reset_btn, if rhov { PILL_HOVER } else { PILL_BG }, if rhov { BORDER_RIM } else { BORDER }, sc(8));
            }
            _ => {
                // Updates tab: version hero + status badge + download progress track
                let snap = updater::snapshot();
                let ready = matches!(snap.status, UpdateStatus::Available { .. });
                fill_round(buf, uw, uh, lay.update_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.update_card, cur.dpi);

                let badge_rc = BoxRc {
                    l: lay.update_ver_rc.r + scale(6, cur.dpi),
                    t: lay.update_ver_rc.t + scale(5, cur.dpi),
                    r: lay.update_card.r - scale(14, cur.dpi),
                    b: lay.update_ver_rc.b - scale(5, cur.dpi),
                };
                let (b_fill, b_bord) = if ready {
                    ((36, 30, 18), AMBER)
                } else {
                    (PILL_BG, BORDER_STRONG)
                };
                fill_round(buf, uw, uh, badge_rc, b_fill, b_bord, sc(7));

                if let UpdateStatus::Downloading { pct, .. } = &snap.status {
                    fill_round(buf, uw, uh, lay.update_prog_rc, PILL_BG, BORDER, sc(4));
                    let frac = (*pct as f32 / 100.0).clamp(0.0, 1.0);
                    let pr = lay.update_prog_rc.l + (lay.update_prog_rc.w() as f32 * frac).round() as i32;
                    if pr > lay.update_prog_rc.l + 2 {
                        fill_round(
                            buf,
                            uw,
                            uh,
                            BoxRc { l: lay.update_prog_rc.l, t: lay.update_prog_rc.t, r: pr, b: lay.update_prog_rc.b },
                            ACCENT,
                            ACCENT,
                            sc(4),
                        );
                    }
                } else if matches!(snap.status, UpdateStatus::Installing { .. }) {
                    fill_round(buf, uw, uh, lay.update_prog_rc, ACCENT, ACCENT, sc(4));
                }

                let chov = cur.hover == HoverTarget::UpdateCheckBtn;
                fill_round(
                    buf,
                    uw,
                    uh,
                    lay.update_check_btn,
                    if chov { PILL_HOVER } else { PILL_BG },
                    if chov { BORDER_RIM } else { BORDER },
                    sc(8),
                );
                let ihov = ready && cur.hover == HoverTarget::UpdateInstallBtn;
                let (ifill, ibord) = if ready {
                    (ACCENT, if ihov { TEXT_PRI } else { ACCENT })
                } else {
                    (PILL_BG, BORDER)
                };
                fill_round(buf, uw, uh, lay.update_install_btn, ifill, ibord, sc(8));
                let ohov = cur.hover == HoverTarget::UpdateOpenPageBtn;
                fill_round(
                    buf,
                    uw,
                    uh,
                    lay.update_open_btn,
                    if ohov { PILL_HOVER } else { PILL_BG },
                    if ohov { BORDER_STRONG } else { BORDER },
                    sc(8),
                );

                fill_round(buf, uw, uh, lay.backup_card, CARD_BG, BORDER, sc(12));
                let ef = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::ExportBtn, &cur);
                fill_round(buf, uw, uh, lay.export_btn, ef, if cur.hover == HoverTarget::ExportBtn { BORDER_RIM } else { BORDER }, sc(8));
                let imf = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::ImportBtn, &cur);
                fill_round(buf, uw, uh, lay.import_btn, imf, if cur.hover == HoverTarget::ImportBtn { BORDER_RIM } else { BORDER }, sc(8));
                let odf = btn_fill(PILL_BG, PILL_HOVER, HoverTarget::OpenDataBtn, &cur);
                fill_round(buf, uw, uh, lay.open_data_btn, odf, if cur.hover == HoverTarget::OpenDataBtn { BORDER_RIM } else { BORDER }, sc(8));
            }
        }

        if cur.kb_focus_visible && cur.focused != HoverTarget::None {
            if let Some(frc) = target_rect(&lay, cur.focused) {
                draw_focus_ring(buf, uw, uh, frc, cur.dpi);
            }
        }

        // Amber magnetic dock seam highlight when docked flush beside the main widget
        if cur.dock_glow > 0.02 && cur.dock_side != DockSide::None {
            let seam_x = match cur.dock_side {
                DockSide::Left => w - 2,
                DockSide::Right => 1,
                DockSide::None => 0,
            };
            let a = (cur.dock_glow * 0.92).clamp(0.0, 1.0);
            for y in scale(24, cur.dpi)..(h - scale(24, cur.dpi)) {
                blend_px(buf, uw, uh, seam_x, y, AMBER, a);
                blend_px(buf, uw, uh, (seam_x - 1).max(0), y, AMBER, a * 0.45);
                blend_px(buf, uw, uh, (seam_x + 1).min(w - 1), y, AMBER, a * 0.45);
            }
        }

        // Crisp outer border (square edge-to-edge when maximized, 16px rounded when windowed)
        let wr = if cur.maximized {
            0.0
        } else {
            sc(16).min((w.min(h) as f32) * 0.45)
        };
        if cur.maximized {
            for x in 0..w {
                blend_px(buf, uw, uh, x, 0, BORDER_STRONG, 0.72);
                blend_px(buf, uw, uh, x, h - 1, BORDER_STRONG, 0.72);
            }
            for y in 0..h {
                blend_px(buf, uw, uh, 0, y, BORDER_STRONG, 0.72);
                blend_px(buf, uw, uh, w - 1, y, BORDER_STRONG, 0.72);
            }
        } else {
            let band = wr.ceil() as i32 + 2;
            for y in 0..h {
                if y > band && y < h - band {
                    blend_px(buf, uw, uh, 0, y, BORDER_STRONG, 0.72);
                    blend_px(buf, uw, uh, w - 1, y, BORDER_STRONG, 0.72);
                    continue;
                }
                for x in 0..w {
                    let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, w as f32 * 0.5, h as f32 * 0.5, w as f32 * 0.5 - 0.8, h as f32 * 0.5 - 0.8, wr);
                    if d.abs() < 1.1 {
                        blend_px(buf, uw, uh, x, y, BORDER_STRONG, (1.0 - d.abs() / 1.1).clamp(0.0, 1.0) * 0.78);
                    }
                }
            }
        }

        // ClearType text
        SetBkMode(surf.dc, TRANSPARENT as i32);
        draw_text(
            surf.dc,
            cur.font_title,
            "PulseScope",
            RECT { left: scale(48, cur.dpi), top: scale(8, cur.dpi), right: scale(132, cur.dpi), bottom: lay.header_h },
            TEXT_PRI,
            DT_LEFT,
        );
        draw_text(
            surf.dc,
            cur.font_mono,
            concat!("v", env!("CARGO_PKG_VERSION")),
            RECT { left: scale(134, cur.dpi), top: scale(13, cur.dpi), right: scale(196, cur.dpi), bottom: scale(33, cur.dpi) },
            TEXT_MUTED,
            DT_CENTER,
        );
        draw_text(surf.dc, cur.font_semi, "–", lay.min_btn.to_rect(), TEXT_PRI, DT_CENTER);
        draw_text(surf.dc, cur.font_small, if cur.maximized { "❐" } else { "□" }, lay.max_btn.to_rect(), TEXT_PRI, DT_CENTER);
        draw_text(surf.dc, cur.font_semi, "×", lay.close_btn.to_rect(), TEXT_PRI, DT_CENTER);

        let tab_names = ["Сцена", "Цвет", "Герои", "Текст", "Окно", "Клавиши", "Обновления"];
        for (i, name) in tab_names.iter().enumerate() {
            let on = cur.active_tab == i;
            let hov = cur.hover == HoverTarget::Tab(i);
            let tr = lay.tabs[i];
            draw_text(
                surf.dc,
                if on { cur.font_semi } else { cur.font_reg },
                name,
                RECT { left: tr.l + scale(32, cur.dpi), top: tr.t, right: tr.r - scale(6, cur.dpi), bottom: tr.b },
                if on || hov { TEXT_PRI } else { TEXT_MUTED },
                DT_LEFT | DT_END_ELLIPSIS,
            );
        }

        let exit_txt = if cur.confirm_exit { "Точно выйти?" } else { "Выход" };
        draw_text(surf.dc, cur.font_small, exit_txt, lay.rail_exit_btn.to_rect(), EXIT_TEXT, DT_CENTER);

        let rail_lbl = if ui::main_widget_rect().is_some() { "Виджет: вкл" } else { "Виджет: скрыт" };
        draw_text(
            surf.dc,
            cur.font_small,
            rail_lbl,
            RECT {
                left: lay.rail_status_btn.l + scale(20, cur.dpi),
                top: lay.rail_status_btn.t,
                right: lay.rail_status_btn.r - scale(6, cur.dpi),
                bottom: lay.rail_status_btn.b,
            },
            if ui::main_widget_rect().is_some() { TEXT_PRI } else { TEXT_MUTED },
            DT_LEFT | DT_END_ELLIPSIS,
        );

        // Shared live track banner text on Tabs 0 & 1
        if cur.active_tab == 0 || cur.active_tab == 1 {
            let chip_l = lay.live_card.r - scale(86, cur.dpi);
            let meter_reserve = scale(52, cur.dpi);
            draw_text(
                surf.dc,
                cur.font_semi,
                &media_title,
                RECT {
                    left: lay.live_card.l + scale(54, cur.dpi),
                    top: lay.live_card.t + scale(9, cur.dpi),
                    right: chip_l - meter_reserve,
                    bottom: lay.live_card.t + scale(29, cur.dpi),
                },
                TEXT_PRI,
                DT_LEFT | DT_END_ELLIPSIS,
            );
            let sub_meta = if media_playing {
                format!("{media_app} · играет")
            } else {
                format!("{media_app} · пауза")
            };
            draw_text(
                surf.dc,
                cur.font_small,
                &sub_meta,
                RECT {
                    left: lay.live_card.l + scale(54, cur.dpi),
                    top: lay.live_card.t + scale(29, cur.dpi),
                    right: chip_l - meter_reserve,
                    bottom: lay.live_card.t + scale(47, cur.dpi),
                },
                TEXT_MUTED,
                DT_LEFT | DT_END_ELLIPSIS,
            );
            let chip_txt = if settings.adaptive_mood { "Авто 15с" } else { settings.mode.label() };
            draw_text(
                surf.dc,
                cur.font_mono,
                chip_txt,
                RECT {
                    left: chip_l + scale(2, cur.dpi),
                    top: lay.live_card.t + scale(15, cur.dpi),
                    right: lay.live_card.r - scale(14, cur.dpi),
                    bottom: lay.live_card.t + scale(39, cur.dpi),
                },
                TEXT_PRI,
                DT_CENTER | DT_END_ELLIPSIS,
            );
        }

        match cur.active_tab {
            0 => {
                draw_text(surf.dc, cur.font_small, "Режим визуализатора", RECT { left: lay.mode_card.l + scale(12, cur.dpi), top: lay.mode_card.t + scale(8, cur.dpi), right: lay.mode_card.r - scale(96, cur.dpi), bottom: lay.mode_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_mono, if settings.adaptive_mood { "авто · 15с" } else { "5 · ручной" }, RECT { left: lay.mode_card.r - scale(96, cur.dpi), top: lay.mode_card.t + scale(8, cur.dpi), right: lay.mode_card.r - scale(12, cur.dpi), bottom: lay.mode_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_RIGHT);
                for (i, &m) in mode_vals.iter().enumerate() {
                    let on = !settings.adaptive_mood && settings.mode == m;
                    let mr = lay.modes[i];
                    let mcy = (mr.t + mr.b) / 2;
                    draw_text(
                        surf.dc,
                        if on { cur.font_semi } else { cur.font_small },
                        m.label(),
                        RECT { left: mr.l + 2, top: mcy + scale(4, cur.dpi), right: mr.r - 2, bottom: mcy + scale(20, cur.dpi) },
                        if on { TEXT_DARK } else { TEXT_PRI },
                        DT_CENTER | DT_END_ELLIPSIS,
                    );
                }
                draw_text(surf.dc, cur.font_small, settings.mode.desc(), lay.mode_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Авто (смена каждые 15 с)", RECT { left: lay.tog_adaptive.l, top: lay.tog_adaptive.t, right: lay.tog_adaptive.r - scale(48, cur.dpi), bottom: lay.tog_adaptive.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let ad_status = ui::auto_status_label();
                draw_text(surf.dc, cur.font_mono, &ad_status, lay.adaptive_sub_rc.to_rect(), if settings.adaptive_mood { TEXT_PRI } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);

                // Bento 2-column row: Atmosphere | Opacity (non-overlapping dedicated rects)
                draw_text(surf.dc, cur.font_small, "Атмосфера", lay.atmosphere_hdr_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Микропогода", RECT { left: lay.tog_atmosphere.l, top: lay.tog_atmosphere.t, right: lay.tog_atmosphere.r - scale(42, cur.dpi), bottom: lay.tog_atmosphere.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Пыль и частицы в такт треку", lay.atmosphere_sub_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "Прозрачность окна", lay.opacity_hdr_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_title, &format!("{}%", settings.opacity_pct), lay.opacity_lbl_rc.to_rect(), TEXT_PRI, DT_RIGHT);
            }
            1 => {
                draw_text(surf.dc, cur.font_small, "Цветовая палитра", RECT { left: lay.pal_card.l + scale(12, cur.dpi), top: lay.pal_card.t + scale(8, cur.dpi), right: lay.pal_card.r - scale(96, cur.dpi), bottom: lay.pal_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_mono, "6 пресетов", RECT { left: lay.pal_card.r - scale(96, cur.dpi), top: lay.pal_card.t + scale(8, cur.dpi), right: lay.pal_card.r - scale(12, cur.dpi), bottom: lay.pal_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_RIGHT);
                let pinfo = [
                    ("Обложка", "Цвета текущего трека"),
                    ("Монохром", "Чёрно-белый контраст"),
                    ("Титан", "Холодный металлик"),
                    ("Солнце", "Тёплый закатный"),
                    ("Океан", "Глубокий синий"),
                    ("Аврора", "Северное сияние"),
                ];
                for (i, (name, sub)) in pinfo.iter().enumerate() {
                    let c = lay.pals[i];
                    draw_text(
                        surf.dc,
                        cur.font_semi,
                        name,
                        RECT {
                            left: c.l + scale(12, cur.dpi),
                            top: c.t + scale(10, cur.dpi),
                            right: c.r - scale(24, cur.dpi),
                            bottom: c.t + scale(28, cur.dpi),
                        },
                        TEXT_PRI,
                        DT_LEFT,
                    );
                    draw_text(
                        surf.dc,
                        cur.font_small,
                        sub,
                        RECT {
                            left: c.l + scale(12, cur.dpi),
                            top: c.t + scale(30, cur.dpi),
                            right: c.r - scale(12, cur.dpi),
                            bottom: c.t + scale(48, cur.dpi),
                        },
                        TEXT_MUTED,
                        DT_LEFT | DT_END_ELLIPSIS,
                    );
                }
                draw_text(surf.dc, cur.font_small, "Палитра «Обложка» плавно меняется с треком (без обложки — Монохром)", lay.pal_hint_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
            2 => {
                draw_text(surf.dc, cur.font_small, "Джокер", RECT { left: lay.joker_card.l + scale(12, cur.dpi), top: lay.joker_card.t + scale(7, cur.dpi), right: lay.joker_card.r - scale(12, cur.dpi), bottom: lay.joker_card.t + scale(25, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Показать Джокера", RECT { left: lay.tog_joker.l, top: lay.tog_joker.t, right: lay.tog_joker.r - scale(48, cur.dpi), bottom: lay.tog_joker.b }, TEXT_PRI, DT_LEFT);
                if settings.joker_mode {
                    draw_text(surf.dc, cur.font_small, "Танцует в такт, ловит дроп, можно таскать и кидать", lay.joker_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_small, "Папка мем-пака", lay.joker_pack_btn.to_rect(), TEXT_PRI, DT_CENTER);
                    let pack_cnt = ui::joker_pack_count();
                    let reload_lbl = if pack_cnt == 0 {
                        "Обновить пак".to_string()
                    } else {
                        format!("Обновить ({pack_cnt}/5)")
                    };
                    draw_text(surf.dc, cur.font_small, &reload_lbl, lay.joker_reload_btn.to_rect(), TEXT_PRI, DT_CENTER);
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите, чтобы настроить мем-пак", lay.joker_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_small, "Танцор в углу", RECT { left: lay.dancer_card.l + scale(12, cur.dpi), top: lay.dancer_card.t + scale(6, cur.dpi), right: lay.dancer_card.r - scale(12, cur.dpi), bottom: lay.dancer_card.t + scale(24, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Показать Танцора", RECT { left: lay.tog_dancer.l, top: lay.tog_dancer.t, right: lay.tog_dancer.r - scale(48, cur.dpi), bottom: lay.tog_dancer.b }, TEXT_PRI, DT_LEFT);
                if settings.dancer_mode {
                    draw_text(surf.dc, cur.font_semi, "+ Добавить GIF", lay.dancer_add_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    let side_lbl = match settings.dancer_side {
                        DancerSide::Right => "Угол: прав.",
                        DancerSide::Left => "Угол: лев.",
                    };
                    draw_text(surf.dc, cur.font_small, side_lbl, lay.dancer_side_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_small, "Папка", lay.dancer_pack_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);

                    let entries = ui::dancer_library_entries();
                    let active_ids = ui::active_dancer_ids();
                    let total_items = BUILTIN_HEROES.len() + entries.len();
                    let lib_lbl = format!("Выбрано: {} · всего {total_items}", active_ids.len());
                    draw_text(surf.dc, cur.font_small, &lib_lbl, lay.dancer_lib_lbl_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                    let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
                    if pages > 1 {
                        draw_text(surf.dc, cur.font_small, "‹", lay.dancer_page_prev.to_rect(), TEXT_PRI, DT_CENTER);
                        draw_text(surf.dc, cur.font_mono, &format!("{}/{}", page + 1, pages), lay.dancer_page_lbl_rc.to_rect(), TEXT_MUTED, DT_CENTER);
                        draw_text(surf.dc, cur.font_small, "›", lay.dancer_page_next.to_rect(), TEXT_PRI, DT_CENTER);
                    }

                    let start_idx = page * HEROES_PER_PAGE;
                    let vis_count = total_items.saturating_sub(start_idx).min(HEROES_PER_PAGE);
                    for (vis_i, &rc) in lay.dancer_list_rows.iter().enumerate().take(vis_count) {
                        let g_idx = start_idx + vis_i;
                        let (name, badge, on, is_custom) = if g_idx < BUILTIN_HEROES.len() {
                            let (kind, lbl) = BUILTIN_HEROES[g_idx];
                            let active = active_ids.iter().any(|x| x == kind.hero_id());
                            (lbl, "БАЗА", active, false)
                        } else {
                            let entry = &entries[g_idx - BUILTIN_HEROES.len()];
                            let active = active_ids.iter().any(|x| x == &entry.id);
                            (entry.name.as_str(), "BPM", active, true)
                        };
                        let (sel_rc, badge_rc, del_opt) = hero_row_parts(rc, cur.dpi, is_custom);
                        let name_rc = RECT {
                            left: sel_rc.l + scale(56, cur.dpi),
                            top: sel_rc.t,
                            right: sel_rc.r,
                            bottom: sel_rc.b,
                        };
                        draw_text(
                            surf.dc,
                            if on { cur.font_semi } else { cur.font_small },
                            name,
                            name_rc,
                            if on { TEXT_PRI } else { TEXT_MUTED },
                            DT_LEFT | DT_END_ELLIPSIS,
                        );
                        draw_text(
                            surf.dc,
                            cur.font_mono,
                            badge,
                            badge_rc.to_rect(),
                            if on { TEXT_PRI } else { TEXT_MUTED },
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                        if let Some(del_rc) = del_opt {
                            let conf = cur.confirm_del_vis == vis_i as i32;
                            draw_text(
                                surf.dc,
                                if conf { cur.font_semi } else { cur.font_small },
                                if conf { "?" } else { "×" },
                                del_rc.to_rect(),
                                if conf { TEXT_PRI } else { TEXT_MUTED },
                                DT_CENTER,
                            );
                        }
                    }

                    let st_msg = dancer::status_text();
                    let status_line = if st_msg.is_empty() {
                        "Отмечайте галочкой любые GIF — все выбранные танцуют сразу"
                    } else {
                        st_msg.as_str()
                    };
                    draw_text(surf.dc, cur.font_small, status_line, lay.dancer_status_rc.to_rect(), if st_msg.is_empty() { TEXT_MUTED } else { TEXT_PRI }, DT_LEFT | DT_END_ELLIPSIS);
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите, чтобы отметить одного или нескольких танцоров", RECT { left: lay.tog_dancer.l, top: lay.tog_dancer.b + scale(4, cur.dpi), right: lay.tog_dancer.r, bottom: lay.dancer_card.b - scale(8, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_small, "Подсказка", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(6, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(22, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Перетащите GIF прямо в окно настроек или нажмите «+ Добавить GIF».", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(23, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(39, cur.dpi) }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Можно включить сразу сколько угодно GIF — все идут под BPM.", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(39, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(54, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
            }
            3 => {
                draw_text(surf.dc, cur.font_small, "Тексты песен (LRCLIB · без ключа)", RECT { left: lay.lyrics_card.l + scale(12, cur.dpi), top: lay.lyrics_card.t + scale(7, cur.dpi), right: lay.lyrics_card.r - scale(12, cur.dpi), bottom: lay.lyrics_card.t + scale(25, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Текст треков (синхронно)", RECT { left: lay.tog_lyrics.l, top: lay.tog_lyrics.t, right: lay.tog_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_lyrics.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Автопоиск текста песни без API-ключа", lay.lyrics_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                if settings.show_lyrics {
                    draw_text(surf.dc, cur.font_reg, "Живая типографика и цветок в проигрыше", RECT { left: lay.tog_living_lyrics.l, top: lay.tog_living_lyrics.t, right: lay.tog_living_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_living_lyrics.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_semi, "‹", lay.offset_minus.to_rect(), if cur.hover == HoverTarget::OffsetMinus { TEXT_PRI } else { TEXT_MUTED }, DT_CENTER);
                    draw_text(surf.dc, cur.font_semi, "›", lay.offset_plus.to_rect(), if cur.hover == HoverTarget::OffsetPlus { TEXT_PRI } else { TEXT_MUTED }, DT_CENTER);
                    let active_app = ui::active_media_app_name();
                    let eff_off = settings.effective_lyrics_offset_ms(&active_app);
                    let off_label = if active_app.trim().is_empty() {
                        if eff_off == 0 {
                            "Сдвиг (общий): 0.0 с".to_string()
                        } else {
                            format!("Сдвиг (общий): {:+.1} с · 2×клик сброс", eff_off as f32 / 1000.0)
                        }
                    } else if eff_off == 0 {
                        format!("Сдвиг · {active_app}: 0.0 с")
                    } else {
                        format!("Сдвиг · {active_app}: {:+.1} с · 2×клик сброс", eff_off as f32 / 1000.0)
                    };
                    draw_text(surf.dc, cur.font_mono, &off_label, RECT { left: lay.offset_minus.r + scale(4, cur.dpi), top: lay.offset_box.t, right: lay.offset_plus.l - scale(4, cur.dpi), bottom: lay.offset_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    let overrides = ui::current_lyrics_offsets_list();
                    if overrides.is_empty() {
                        draw_text(
                            surf.dc,
                            cur.font_small,
                            "Персональных сдвигов по плеерам нет (колёсико — ±0.1 с)",
                            RECT { left: lay.offset_chips[0].l, top: lay.offset_chips[0].t, right: lay.offset_chips[2].r, bottom: lay.offset_chips[0].b },
                            TEXT_MUTED,
                            DT_LEFT | DT_END_ELLIPSIS,
                        );
                    } else if overrides.len() > MAX_OFFSET_CHIPS {
                        for (i, (app, ms)) in overrides.iter().take(MAX_OFFSET_CHIPS - 1).enumerate() {
                            let chip_txt = format!("{app} {:+.1}с ×", *ms as f32 / 1000.0);
                            draw_text(surf.dc, cur.font_small, &chip_txt, lay.offset_chips[i].to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                        }
                        let extra = overrides.len() - (MAX_OFFSET_CHIPS - 1);
                        let more_txt = format!("+{extra} сбросить");
                        draw_text(surf.dc, cur.font_small, &more_txt, lay.offset_chips[MAX_OFFSET_CHIPS - 1].to_rect(), EXIT_TEXT, DT_CENTER | DT_END_ELLIPSIS);
                    } else {
                        for (i, (app, ms)) in overrides.iter().take(MAX_OFFSET_CHIPS).enumerate() {
                            let chip_txt = format!("{app} {:+.1}с ×", *ms as f32 / 1000.0);
                            draw_text(surf.dc, cur.font_small, &chip_txt, lay.offset_chips[i].to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                        }
                    }
                    let lstat = ui::current_lyrics_status().label();
                    draw_text(surf.dc, cur.font_small, lstat, lay.lyrics_status_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_small, "Очистить кэш", lay.lyrics_clear_cache_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_reg, "Субтитры в Кромке", RECT { left: lay.tog_edge_subtitles.l, top: lay.tog_edge_subtitles.t, right: lay.tog_edge_subtitles.r - scale(48, cur.dpi), bottom: lay.tog_edge_subtitles.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let edge_sub_desc = if settings.show_lyrics {
                    "Удобно отключать в играх, оставляя ленту Кромки"
                } else {
                    "Включите «Текст треков» выше, чтобы субтитры работали"
                };
                draw_text(surf.dc, cur.font_small, edge_sub_desc, lay.edge_sub_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                // Preview card content
                let lp = lay.lyrics_preview_card;
                draw_text(surf.dc, cur.font_small, "Предпросмотр и статус LRCLIB", RECT { left: lp.l + scale(12, cur.dpi), top: lp.t + scale(8, cur.dpi), right: lp.r - scale(12, cur.dpi), bottom: lp.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                let lstat = ui::current_lyrics_status().label();
                let preview_lines = ui::current_lyric_preview_lines();
                let mid_y = lp.t + lp.h() / 2;
                if let Some((prev_l, cur_l, next_l)) = preview_lines {
                    draw_text(surf.dc, cur.font_small, &prev_l, RECT { left: lp.l + scale(14, cur.dpi), top: mid_y - scale(28, cur.dpi), right: lp.r - scale(14, cur.dpi), bottom: mid_y - scale(10, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_title, &cur_l, RECT { left: lp.l + scale(14, cur.dpi), top: mid_y - scale(10, cur.dpi), right: lp.r - scale(14, cur.dpi), bottom: mid_y + scale(14, cur.dpi) }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_small, &next_l, RECT { left: lp.l + scale(14, cur.dpi), top: mid_y + scale(14, cur.dpi), right: lp.r - scale(14, cur.dpi), bottom: mid_y + scale(32, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                } else {
                    draw_text(surf.dc, cur.font_semi, &media_title, RECT { left: lp.l + scale(14, cur.dpi), top: mid_y - scale(14, cur.dpi), right: lp.r - scale(14, cur.dpi), bottom: mid_y + scale(8, cur.dpi) }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_small, lstat, RECT { left: lp.l + scale(14, cur.dpi), top: mid_y + scale(10, cur.dpi), right: lp.r - scale(14, cur.dpi), bottom: mid_y + scale(28, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                }
                draw_text(surf.dc, cur.font_small, "Колёсико над полем сдвига меняет задержку на ±0.1 с · двойной клик сбрасывает", RECT { left: lp.l + scale(12, cur.dpi), top: lp.b - scale(22, cur.dpi), right: lp.r - scale(12, cur.dpi), bottom: lp.b - scale(6, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
            4 => {
                draw_text(surf.dc, cur.font_small, "Источник трека", RECT { left: lay.source_card.l + scale(12, cur.dpi), top: lay.source_card.t + scale(8, cur.dpi), right: lay.source_card.r - scale(12, cur.dpi), bottom: lay.source_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                let filters = [SourceFilter::Auto, SourceFilter::MusicOnly, SourceFilter::VideoOnly];
                for (i, &sf) in filters.iter().enumerate() {
                    let on = settings.source_filter == sf;
                    draw_text(
                        surf.dc,
                        if on { cur.font_semi } else { cur.font_reg },
                        sf.label(),
                        lay.source_presets[i].to_rect(),
                        TEXT_PRI,
                        DT_CENTER | DT_END_ELLIPSIS,
                    );
                }
                let src_text = if settings.preferred_source.is_empty() {
                    match settings.source_filter {
                        SourceFilter::Auto => "Все (авто, приоритет музыки)",
                        SourceFilter::MusicOnly => "Все музыкальные плееры",
                        SourceFilter::VideoOnly => "Все браузеры / видео",
                    }
                } else {
                    settings.preferred_source.as_str()
                };
                draw_text(surf.dc, cur.font_semi, "‹", lay.source_prev.to_rect(), if cur.hover == HoverTarget::SourcePrev { TEXT_PRI } else { TEXT_MUTED }, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "›", lay.source_next.to_rect(), if cur.hover == HoverTarget::SourceNext { TEXT_PRI } else { TEXT_MUTED }, DT_CENTER);
                draw_text(surf.dc, cur.font_reg, src_text, RECT { left: lay.source_prev.r, top: lay.source_box.t, right: lay.source_next.l, bottom: lay.source_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Показывать название трека", RECT { left: lay.tog_media.l, top: lay.tog_media.t, right: lay.tog_media.r - scale(48, cur.dpi), bottom: lay.tog_media.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Кнопки плеера при наведении", RECT { left: lay.tog_media_ctrl.l, top: lay.tog_media_ctrl.t, right: lay.tog_media_ctrl.r - scale(48, cur.dpi), bottom: lay.tog_media_ctrl.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let bridge_lbl = ui::bridge_status_label();
                draw_text_wrap(surf.dc, cur.font_small, &bridge_lbl, lay.bridge_status_rc.to_rect(), TEXT_MUTED, DT_LEFT);

                draw_text(surf.dc, cur.font_small, "Форма окна", RECT { left: lay.spatial_card.l + scale(12, cur.dpi), top: lay.spatial_card.t + scale(8, cur.dpi), right: lay.spatial_card.r - scale(12, cur.dpi), bottom: lay.spatial_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                for (i, &fm) in form_vals.iter().enumerate() {
                    let on = settings.window_form == fm;
                    draw_text(surf.dc, if on { cur.font_semi } else { cur.font_reg }, fm.label(), lay.forms[i].to_rect(), if on { TEXT_DARK } else { TEXT_PRI }, DT_CENTER);
                }
                draw_text(surf.dc, cur.font_small, settings.window_form.desc(), lay.form_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                match settings.window_form {
                    WindowForm::Card => {
                        draw_text(surf.dc, cur.font_small, "Магнит к окну активного плеера", RECT { left: lay.tog_dock.l, top: lay.tog_dock.t, right: lay.tog_dock.r - scale(48, cur.dpi), bottom: lay.tog_dock.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                    }
                    WindowForm::DynamicIsland => {
                        draw_text(surf.dc, cur.font_small, "Вернуть остров в верхний центр", lay.reset_island_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    }
                    WindowForm::EdgeAura => {
                        draw_text(surf.dc, cur.font_small, "Раскладка кнопок Кромки", lay.edge_lbl_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                        let presets = [
                            EdgeLayoutPreset::Center,
                            EdgeLayoutPreset::Left,
                            EdgeLayoutPreset::Right,
                        ];
                        for (i, &ep) in presets.iter().enumerate() {
                            let on = settings.edge_layout == ep;
                            draw_text(
                                surf.dc,
                                if on { cur.font_semi } else { cur.font_reg },
                                ep.label(),
                                lay.edge_presets[i].to_rect(),
                                TEXT_PRI,
                                DT_CENTER,
                            );
                        }
                        let int_lbl = format!("Интенсивность градиента: {}%", settings.edge_intensity_pct);
                        draw_text(surf.dc, cur.font_small, &int_lbl, lay.edge_int_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
                        let h_lbl = format!("Высота кромки: {} px", settings.edge_height_px);
                        draw_text(surf.dc, cur.font_small, &h_lbl, lay.edge_h_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
                        let mon_lbl = ui::edge_monitor_label();
                        draw_text(surf.dc, cur.font_small, &mon_lbl, lay.edge_mon_box.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    }
                }

                draw_text(surf.dc, cur.font_small, "Поведение окна", RECT { left: lay.win_card.l + scale(10, cur.dpi), top: lay.win_card.t + scale(8, cur.dpi), right: lay.win_card.r - scale(10, cur.dpi), bottom: lay.win_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Мини-режим", RECT { left: lay.tog_mini.l, top: lay.tog_mini.t, right: lay.tog_mini.r - scale(42, cur.dpi), bottom: lay.tog_mini.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Поверх всех окон", RECT { left: lay.tog_topmost.l, top: lay.tog_topmost.t, right: lay.tog_topmost.r - scale(42, cur.dpi), bottom: lay.tog_topmost.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Показывать в играх", RECT { left: lay.tog_autohide.l, top: lay.tog_autohide.t, right: lay.tog_autohide.r - scale(42, cur.dpi), bottom: lay.tog_autohide.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                if updater::is_uiaccess_active() {
                    let lbl_rc = RECT {
                        left: lay.uiaccess_btn.l + scale(22, cur.dpi),
                        top: lay.uiaccess_btn.t,
                        right: lay.uiaccess_btn.r - scale(8, cur.dpi),
                        bottom: lay.uiaccess_btn.b,
                    };
                    draw_text(surf.dc, cur.font_small, "UIAccess активен (FSO)", lbl_rc, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                } else {
                    let st_msg = updater::uiaccess_status_message();
                    let btn_lbl = if st_msg.is_empty() {
                        "Включить UIAccess (игры)"
                    } else {
                        st_msg.as_str()
                    };
                    draw_text(surf.dc, cur.font_small, btn_lbl, lay.uiaccess_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                }
                draw_text(surf.dc, cur.font_small, "FPS стол", lay.desk_fps_lbl.to_rect(), TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "FPS игры", lay.fs_fps_lbl.to_rect(), TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                for (i, &cap) in FpsCap::ALL.iter().enumerate() {
                    let on_d = settings.desktop_fps_cap == cap;
                    draw_text(
                        surf.dc,
                        if on_d { cur.font_semi } else { cur.font_small },
                        cap.label(),
                        lay.desk_fps_btns[i].to_rect(),
                        TEXT_PRI,
                        DT_CENTER | DT_END_ELLIPSIS,
                    );
                    let on_f = settings.fs_fps_cap == cap;
                    draw_text(
                        surf.dc,
                        if on_f { cur.font_semi } else { cur.font_small },
                        cap.label(),
                        lay.fs_fps_btns[i].to_rect(),
                        TEXT_PRI,
                        DT_CENTER | DT_END_ELLIPSIS,
                    );
                }
            }
            5 => {
                draw_text(surf.dc, cur.font_small, "Умные глобальные клавиши", RECT { left: lay.hk_top_card.l + scale(12, cur.dpi), top: lay.hk_top_card.t + scale(8, cur.dpi), right: lay.hk_top_card.r - scale(12, cur.dpi), bottom: lay.hk_top_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Включить глобальные горячие клавиши", RECT { left: lay.tog_hk_global.l, top: lay.tog_hk_global.t, right: lay.tog_hk_global.r - scale(48, cur.dpi), bottom: lay.tog_hk_global.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Только с Ctrl / Alt / Win (не мешать вводу)", RECT { left: lay.tog_hk_safe.l, top: lay.tog_hk_safe.t, right: lay.tog_hk_safe.r - scale(48, cur.dpi), bottom: lay.tog_hk_safe.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(
                    surf.dc,
                    cur.font_small,
                    "В полноэкранном режиме — во вкладке «Окно» →",
                    lay.tog_hk_fs.to_rect(),
                    if cur.hover == HoverTarget::HkFsLink { TEXT_PRI } else { TEXT_MUTED },
                    DT_LEFT | DT_END_ELLIPSIS,
                );

                draw_text(surf.dc, cur.font_small, "Воспроизведение", lay.hk_hdr0_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Визуал и окно", lay.hk_hdr1_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                let hk_enabled = settings.hotkeys.global_enabled;
                for (i, &rc) in lay.hk_rows.iter().enumerate() {
                    let action = HotkeyAction::ALL[i];
                    let cap = cur.capturing_hk == i as i32;
                    let bind = settings.hotkeys.bind(action);
                    let st_reg = ui::hotkey_status(action);
                    if cap {
                        draw_text(surf.dc, cur.font_small, action.label(), RECT { left: rc.l, top: rc.t, right: rc.r - scale(172, cur.dpi), bottom: rc.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                        draw_text(
                            surf.dc,
                            cur.font_mono,
                            "Клавиша… (Esc / Del)",
                            RECT { left: rc.r - scale(164, cur.dpi), top: rc.t + scale(2, cur.dpi), right: rc.r, bottom: rc.b - scale(2, cur.dpi) },
                            TEXT_DARK,
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                    } else {
                        let lbl = if bind.is_bound() {
                            bind.format_label()
                        } else {
                            "Выкл".to_string()
                        };
                        let caps = layout_keycaps(&lbl, rc.r, cur.dpi);
                        let left_edge = caps.first().map(|c| c.1.l).unwrap_or(rc.r);
                        let is_err = matches!(st_reg, RegStatus::Conflict | RegStatus::UnsafeBlocked);
                        let label_r = if is_err {
                            let badge_w = if matches!(st_reg, RegStatus::UnsafeBlocked) {
                                scale(74, cur.dpi)
                            } else {
                                scale(52, cur.dpi)
                            };
                            let badge_rc = RECT {
                                left: left_edge - scale(6, cur.dpi) - badge_w,
                                top: rc.t + scale(3, cur.dpi),
                                right: left_edge - scale(6, cur.dpi),
                                bottom: rc.b - scale(3, cur.dpi),
                            };
                            let btxt = if matches!(st_reg, RegStatus::UnsafeBlocked) {
                                "Нужен мод."
                            } else {
                                "Занята"
                            };
                            draw_text(surf.dc, cur.font_small, btxt, badge_rc, EXIT_TEXT, DT_CENTER | DT_END_ELLIPSIS);
                            badge_rc.left - scale(6, cur.dpi)
                        } else {
                            left_edge - scale(8, cur.dpi)
                        };
                        draw_text(surf.dc, cur.font_small, action.label(), RECT { left: rc.l, top: rc.t, right: label_r.max(rc.l + 40), bottom: rc.b }, if hk_enabled { TEXT_PRI } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);
                        let col = if matches!(st_reg, RegStatus::Disabled | RegStatus::Unbound) {
                            TEXT_MUTED
                        } else {
                            TEXT_PRI
                        };
                        for (tok, kr) in caps {
                            draw_text(
                                surf.dc,
                                cur.font_mono,
                                tok,
                                RECT { left: kr.l, top: rc.t + scale(2, cur.dpi), right: kr.r, bottom: rc.b - scale(2, cur.dpi) },
                                col,
                                DT_CENTER,
                            );
                        }
                    }
                }
                draw_text(surf.dc, cur.font_small, "Сбросить клавиши по умолчанию", lay.hk_reset_btn.to_rect(), TEXT_PRI, DT_CENTER);
                let (hk_hint_txt, hk_hint_col) = if let HoverTarget::HotkeyRow(hi) = cur.hover {
                    match ui::hotkey_status(HotkeyAction::ALL[hi]) {
                        RegStatus::Conflict => ("Комбинация занята другим приложением", EXIT_TEXT),
                        RegStatus::UnsafeBlocked => ("Нужен Ctrl, Alt или Win (либо боковая кнопка мыши)", EXIT_TEXT),
                        _ => ("Клавиша / мышь (ПКМ, СКМ, 4, 5) · Esc — отмена · Del — выкл", TEXT_MUTED),
                    }
                } else {
                    ("Клавиша / мышь (ПКМ, СКМ, 4, 5) · Esc — отмена · Del — выкл", TEXT_MUTED)
                };
                draw_text(surf.dc, cur.font_small, hk_hint_txt, lay.hk_hint_rc.to_rect(), hk_hint_col, DT_CENTER | DT_END_ELLIPSIS);
            }
            _ => {
                let snap = updater::snapshot();
                draw_text(surf.dc, cur.font_small, "GitHub Releases · Oleglog/pulsescope", RECT { left: lay.update_card.l + scale(12, cur.dpi), top: lay.update_card.t + scale(8, cur.dpi), right: lay.update_card.r - scale(12, cur.dpi), bottom: lay.update_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_title, &format!("v{}", snap.current), lay.update_ver_rc.to_rect(), TEXT_PRI, DT_LEFT);
                let (badge_txt, badge_col) = match &snap.status {
                    UpdateStatus::Available { latest, .. } => (format!("→ v{latest}"), AMBER),
                    UpdateStatus::Checking => ("Проверка…".to_string(), TEXT_PRI),
                    UpdateStatus::Downloading { pct, .. } => (format!("{pct}%"), TEXT_PRI),
                    UpdateStatus::Installing { .. } => ("Установка".to_string(), AMBER),
                    UpdateStatus::UpToDate { .. } => ("Актуально".to_string(), TEXT_PRI),
                    UpdateStatus::Error(_) => ("Ошибка".to_string(), EXIT_TEXT),
                    UpdateStatus::Idle => ("Stable".to_string(), TEXT_MUTED),
                };
                draw_text(
                    surf.dc,
                    cur.font_mono,
                    &badge_txt,
                    RECT {
                        left: lay.update_ver_rc.r + scale(6, cur.dpi),
                        top: lay.update_ver_rc.t + scale(5, cur.dpi),
                        right: lay.update_card.r - scale(14, cur.dpi),
                        bottom: lay.update_ver_rc.b - scale(5, cur.dpi),
                    },
                    badge_col,
                    DT_CENTER | DT_END_ELLIPSIS,
                );

                let (status_line, notes_line, status_col, install_lbl, install_fg) = match &snap.status {
                    UpdateStatus::Idle => (
                        "Нажмите «Проверить», чтобы найти новый релиз".to_string(),
                        String::new(),
                        TEXT_MUTED,
                        "Скачать и обновить".to_string(),
                        TEXT_MUTED,
                    ),
                    UpdateStatus::Checking => (
                        "Проверка последнего релиза на GitHub…".to_string(),
                        String::new(),
                        TEXT_PRI,
                        "Проверка…".to_string(),
                        TEXT_MUTED,
                    ),
                    UpdateStatus::UpToDate { latest } => (
                        format!("Установлена актуальная версия (v{latest})"),
                        String::new(),
                        TEXT_PRI,
                        "Обновлений нет".to_string(),
                        TEXT_MUTED,
                    ),
                    UpdateStatus::Available { latest, notes, asset_size, .. } => {
                        let mb = *asset_size as f32 / (1024.0 * 1024.0);
                        (
                            format!("Доступно обновление: v{latest} ({mb:.1} МБ)"),
                            notes.clone(),
                            TEXT_PRI,
                            "Скачать и обновить".to_string(),
                            TEXT_DARK,
                        )
                    }
                    UpdateStatus::Downloading { latest, pct } => (
                        format!("Загрузка v{latest}: {pct}%"),
                        "После проверки SHA256 приложение перезапустится автоматически".to_string(),
                        TEXT_PRI,
                        format!("Загрузка {pct}%"),
                        TEXT_MUTED,
                    ),
                    UpdateStatus::Installing { latest } => (
                        format!("Установка v{latest} и перезапуск…"),
                        String::new(),
                        TEXT_PRI,
                        "Перезапуск…".to_string(),
                        TEXT_MUTED,
                    ),
                    UpdateStatus::Error(err) => (
                        format!("Ошибка: {err}"),
                        String::new(),
                        EXIT_TEXT,
                        "Повторить позже".to_string(),
                        TEXT_MUTED,
                    ),
                };

                draw_text(surf.dc, cur.font_semi, &status_line, lay.update_status_rc.to_rect(), status_col, DT_LEFT | DT_END_ELLIPSIS);
                if !notes_line.is_empty() {
                    draw_text_wrap(surf.dc, cur.font_small, &notes_line, lay.update_notes_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                }
                draw_text(surf.dc, cur.font_semi, "Проверить", lay.update_check_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, &install_lbl, lay.update_install_btn.to_rect(), install_fg, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Открыть страницу релизов GitHub", lay.update_open_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_small, "Перед заменой проверяется SHA256 и создаётся копия .bak", lay.update_hint_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "Резервная копия и данные", RECT { left: lay.backup_card.l + scale(12, cur.dpi), top: lay.backup_card.t + scale(8, cur.dpi), right: lay.backup_card.r - scale(12, cur.dpi), bottom: lay.backup_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_semi, "Экспорт…", lay.export_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "Импорт…", lay.import_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "Папка данных", lay.open_data_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                let bstat = backup_status();
                let btxt = if bstat.is_empty() {
                    "Горячие клавиши, палитры, пресеты Кромки и сдвиги текста"
                } else {
                    bstat.as_str()
                };
                let bcol = if bstat.is_empty() {
                    TEXT_MUTED
                } else if bstat.starts_with("Ошибка") {
                    EXIT_TEXT
                } else {
                    TEXT_PRI
                };
                draw_text_wrap(surf.dc, cur.font_small, btxt, lay.backup_status_rc.to_rect(), bcol, DT_CENTER);
            }
        }

        // Smooth premultiplied alpha mask (zero radius when maximized for edge-to-edge fill)
        if cur.maximized {
            for p in buf.iter_mut() {
                *p |= 0xFF00_0000;
            }
        } else {
            apply_rounded_alpha_premul(buf, uw, uh, sc(16));
        }

        let size = SIZE { cx: w, cy: h };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // Pass null pptDst so Windows owns window position during maximize, snap, and top/left edge resize.
        let _ = UpdateLayeredWindow(
            cur.hwnd,
            screen_dc,
            ptr::null(),
            &size,
            surf.dc,
            &pt_src,
            0,
            &blend,
            ULW_ALPHA,
        );
    });

    ReleaseDC(ptr::null_mut(), screen_dc);
}

pub fn is_active_visible() -> bool {
    let cur = st();
    !cur.hwnd.is_null() && cur.visible && !cur.minimized
}

pub fn tick_and_draw() {
    if updater::take_exit_request() {
        ui::request_exit();
        return;
    }

    let now = std::time::Instant::now();
    let dt = LAST_TICK.with(|c| {
        let prev = c.get().unwrap_or(now);
        c.set(Some(now));
        now.duration_since(prev).as_secs_f32().clamp(0.001, 0.1)
    });

    let mut cur = st();
    if cur.hwnd.is_null() || !cur.visible || cur.minimized {
        return;
    }

    let (settings, _) = ui::current_settings_and_sources();
    let k = 1.0 - (-18.0 * dt).exp();
    let mut needs_paint = cur.dirty;

    // Live-refresh the live track header + audio meter (Tabs 0 & 1) and Cover palette card even when unfocused
    if cur.active_tab == 0 || cur.active_tab == 1 {
        let (mt, ma, mp) = ui::current_media_summary();
        let mh = media_hash(&mt, &ma, mp);
        if mh != cur.last_media_hash {
            cur.last_media_hash = mh;
            needs_paint = true;
        }
        cur.meter_accum += dt;
        if cur.meter_accum >= 0.05 {
            cur.meter_accum = 0.0;
            let bars = ui::current_audio_bars_mini();
            if bars.iter().any(|&v| v > 0.01) {
                needs_paint = true;
            }
        }
    }
    if cur.active_tab == 1 {
        let cov_now = ui::current_cover_colors();
        if cov_now != cur.last_cover_rgb {
            cur.last_cover_rgb = cov_now;
            needs_paint = true;
        }
    }
    if cur.active_tab == 3 {
        let app = ui::active_media_app_name();
        let lstat = ui::current_lyrics_status().label();
        let ovs = ui::current_lyrics_offsets_list();
        let sig = format!("{app}|{lstat}|{ovs:?}");
        let lh = text_hash(&sig);
        if lh != cur.last_lyrics_hash {
            cur.last_lyrics_hash = lh;
            needs_paint = true;
        }
    }
    if cur.active_tab == 4 {
        let bsig = format!("{}|{}", ui::bridge_status_label(), ui::edge_monitor_label());
        let bh = text_hash(&bsig);
        if bh != cur.last_bridge_hash {
            cur.last_bridge_hash = bh;
            needs_paint = true;
        }
    }
    if cur.drag == DragTarget::None && cur.dock_glow > 0.01 {
        cur.dock_glow = (cur.dock_glow - dt * 2.2).max(0.0);
        needs_paint = true;
    }

    // Live-refresh Updates / Window tabs when background check/download/UIAccess status advances
    let upd_rev = updater::state_rev();
    if upd_rev != cur.last_update_rev {
        cur.last_update_rev = upd_rev;
        if cur.active_tab == 6 || cur.active_tab == 4 {
            needs_paint = true;
        }
    }

    let tab_target = cur.active_tab as f32;
    if (cur.tab_anim - tab_target).abs() > 0.002 {
        cur.tab_anim += (tab_target - cur.tab_anim) * k;
        needs_paint = true;
    } else {
        cur.tab_anim = tab_target;
    }

    let targets = [
        if settings.show_media { 1.0 } else { 0.0 },
        if settings.mini_mode { 1.0 } else { 0.0 },
        if settings.topmost { 1.0 } else { 0.0 },
        0.0,
        if settings.show_lyrics { 1.0 } else { 0.0 },
        0.0,
        if settings.joker_mode { 1.0 } else { 0.0 },
        0.0,
        0.0,
        if settings.dancer_mode { 1.0 } else { 0.0 },
        0.0,
        if settings.show_in_fullscreen() { 1.0 } else { 0.0 },
        if settings.show_media_controls { 1.0 } else { 0.0 },
        if settings.atmosphere_fx { 1.0 } else { 0.0 },
        if settings.adaptive_mood { 1.0 } else { 0.0 },
        if settings.living_lyrics { 1.0 } else { 0.0 },
        0.0,
        0.0,
        if settings.dock_to_player { 1.0 } else { 0.0 },
        if settings.hotkeys.global_enabled { 1.0 } else { 0.0 },
        if settings.show_in_fullscreen() { 0.0 } else { 1.0 },
        if settings.hotkeys.require_safe_mods { 1.0 } else { 0.0 },
        if settings.edge_show_subtitles { 1.0 } else { 0.0 },
    ];
    for (a, t) in cur.tog_anim.iter_mut().zip(targets.iter()) {
        if (*a - *t).abs() > 0.002 {
            *a += (*t - *a) * k;
            needs_paint = true;
        } else {
            *a = *t;
        }
    }

    // Hover is now event-driven via WM_MOUSEMOVE + WM_MOUSELEAVE (no polling lag or occluded leak).
    // Always persist updated timers/hashes (e.g. meter_accum) even when skipping repaint.
    if needs_paint {
        cur.dirty = false;
        cur.pos_dirty = false;
        set_st(cur);
        unsafe {
            present_settings();
        }
    } else if cur.pos_dirty {
        cur.pos_dirty = false;
        set_st(cur);
        unsafe {
            SetWindowPos(
                cur.hwnd,
                ptr::null_mut(),
                cur.win_x,
                cur.win_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    } else {
        set_st(cur);
    }
}

unsafe fn read_mods() -> u32 {
    let mut mods = 0u32;
    if GetKeyState(VK_CONTROL as i32) < 0 {
        mods |= MOD_CONTROL;
    }
    if GetKeyState(VK_MENU as i32) < 0 {
        mods |= MOD_ALT;
    }
    if GetKeyState(VK_SHIFT as i32) < 0 {
        mods |= MOD_SHIFT;
    }
    if GetKeyState(VK_LWIN as i32) < 0 || GetKeyState(VK_RWIN as i32) < 0 {
        mods |= MOD_WIN;
    }
    mods
}

fn finish_hotkey_capture(new_bind: HotkeyBind) {
    let cap_idx = st().capturing_hk;
    if cap_idx < 0 || (cap_idx as usize) >= HotkeyAction::ALL.len() {
        return;
    }
    let action = HotkeyAction::ALL[cap_idx as usize];
    let (settings, _) = ui::current_settings_and_sources();
    let mut hk = settings.hotkeys;
    hk.set_bind(action, new_bind);
    let mut c = st();
    c.capturing_hk = -1;
    c.dirty = true;
    set_st(c);
    ui::set_hotkeys_config(hk);
    sync_settings_ui();
}

unsafe fn activate_target(hwnd: HWND, target: HoverTarget) {
    let cur = st();
    let (settings, _) = ui::current_settings_and_sources();

    if target != HoverTarget::RailExit && cur.confirm_exit {
        let mut c = st();
        c.confirm_exit = false;
        c.dirty = true;
        set_st(c);
    }
    if !matches!(target, HoverTarget::DancerHeroDel(_)) && cur.confirm_del_vis >= 0 {
        let mut c = st();
        c.confirm_del_vis = -1;
        c.dirty = true;
        set_st(c);
    }

    match target {
        HoverTarget::None | HoverTarget::Slider | HoverTarget::EdgeIntSlider | HoverTarget::EdgeHeightSlider => {}
        HoverTarget::Minimize => {
            ShowWindow(hwnd, SW_MINIMIZE);
        }
        HoverTarget::Maximize => {
            ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
        }
        HoverTarget::Close => {
            let mut c = st();
            c.visible = false;
            c.confirm_exit = false;
            c.confirm_del_vis = -1;
            c.capturing_hk = -1;
            set_st(c);
            ShowWindow(hwnd, SW_HIDE);
        }
        HoverTarget::RailExit => {
            let mut c = st();
            if c.confirm_exit {
                c.confirm_exit = false;
                set_st(c);
                ui::request_exit();
            } else {
                c.confirm_exit = true;
                c.dirty = true;
                set_st(c);
            }
        }
        HoverTarget::RailStatus => {
            ui::toggle_main_visibility();
            sync_settings_ui();
        }
        HoverTarget::Tab(i) => {
            let mut c = st();
            if c.active_tab != i {
                if c.active_tab == 6 {
                    set_backup_status(String::new());
                }
                c.active_tab = i;
                c.focused = HoverTarget::Tab(i);
            }
            c.capturing_hk = -1;
            c.confirm_exit = false;
            c.confirm_del_vis = -1;
            c.dirty = true;
            set_st(c);
        }
        HoverTarget::Mode(i) => {
            let mode_vals = [
                VizMode::Bars,
                VizMode::Mirror,
                VizMode::Radial,
                VizMode::Particles,
                VizMode::Ferrofluid,
            ];
            if let Some(&m) = mode_vals.get(i) {
                ui::set_mode(m);
                sync_settings_ui();
            }
        }
        HoverTarget::Palette(i) => {
            let pal_vals = [
                PaletteKind::Cover,
                PaletteKind::Mono,
                PaletteKind::Titanium,
                PaletteKind::Solar,
                PaletteKind::Ocean,
                PaletteKind::Aurora,
            ];
            if let Some(&p) = pal_vals.get(i) {
                ui::set_palette(p);
                sync_settings_ui();
            }
        }
        HoverTarget::Toggle(idx) => {
            match idx {
                0 => ui::set_show_media(!settings.show_media),
                1 => ui::set_mini_mode(!settings.mini_mode),
                2 => ui::set_topmost(!settings.topmost),
                4 => ui::set_show_lyrics(!settings.show_lyrics),
                6 => ui::set_joker_mode(!settings.joker_mode),
                9 => ui::set_dancer_mode(!settings.dancer_mode),
                11 => ui::set_show_in_fullscreen(!settings.show_in_fullscreen()),
                12 => ui::set_show_media_controls(!settings.show_media_controls),
                13 => ui::set_atmosphere_fx(!settings.atmosphere_fx),
                14 => ui::set_adaptive_mood(!settings.adaptive_mood),
                15 => ui::set_living_lyrics(!settings.living_lyrics),
                18 => ui::set_dock_to_player(!settings.dock_to_player),
                19 => {
                    let mut hk = settings.hotkeys;
                    hk.global_enabled = !hk.global_enabled;
                    ui::set_hotkeys_config(hk);
                }
                21 => {
                    let mut hk = settings.hotkeys;
                    hk.require_safe_mods = !hk.require_safe_mods;
                    ui::set_hotkeys_config(hk);
                }
                22 => ui::set_edge_show_subtitles(!settings.edge_show_subtitles),
                _ => return,
            }
            sync_settings_ui();
        }
        HoverTarget::JokerPackBtn => ui::open_joker_pack_folder(),
        HoverTarget::JokerReloadBtn => {
            let _ = ui::reload_joker_pack();
            sync_settings_ui();
        }
        HoverTarget::DancerAddBtn => {
            if let Some(path) = pick_media_file(hwnd, "Добавить GIF") {
                match ui::add_custom_gif(&path) {
                    Ok(msg) => {
                        let total = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                        let mut c = st();
                        c.hero_page = total.saturating_sub(1) / HEROES_PER_PAGE;
                        c.dirty = true;
                        set_st(c);
                        dancer::set_status(msg);
                    }
                    Err(err) => dancer::set_status(err),
                }
                sync_settings_ui();
            }
        }
        HoverTarget::DancerSideBtn => {
            ui::toggle_dancer_side();
            sync_settings_ui();
        }
        HoverTarget::DancerPackBtn => ui::open_dancer_library_folder(),
        HoverTarget::DancerPagePrev => {
            let total_items = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
            let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
            if pages > 1 {
                let mut c = st();
                c.hero_page = page.saturating_sub(1);
                c.confirm_del_vis = -1;
                c.dirty = true;
                set_st(c);
            }
        }
        HoverTarget::DancerPageNext => {
            let total_items = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
            let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
            if pages > 1 {
                let mut c = st();
                c.hero_page = (page + 1).min(pages - 1);
                c.confirm_del_vis = -1;
                c.dirty = true;
                set_st(c);
            }
        }
        HoverTarget::DancerHeroRow(vis_i) => {
            let entries = ui::dancer_library_entries();
            let total_items = BUILTIN_HEROES.len() + entries.len();
            let (page, _) = clamped_hero_page(cur.hero_page, total_items);
            let g_idx = page * HEROES_PER_PAGE + vis_i;
            if g_idx < BUILTIN_HEROES.len() {
                ui::toggle_dancer_id(BUILTIN_HEROES[g_idx].0.hero_id());
                dancer::set_status(String::new());
                sync_settings_ui();
            } else if let Some(entry) = entries.get(g_idx - BUILTIN_HEROES.len()) {
                ui::toggle_dancer_id(&entry.id);
                dancer::set_status(String::new());
                sync_settings_ui();
            }
        }
        HoverTarget::DancerHeroDel(vis_i) => {
            let mut c = st();
            if c.confirm_del_vis != vis_i as i32 {
                c.confirm_del_vis = vis_i as i32;
                c.dirty = true;
                set_st(c);
                return;
            }
            c.confirm_del_vis = -1;
            set_st(c);
            let entries = ui::dancer_library_entries();
            let total_items = BUILTIN_HEROES.len() + entries.len();
            let (page, _) = clamped_hero_page(cur.hero_page, total_items);
            let g_idx = page * HEROES_PER_PAGE + vis_i;
            if g_idx >= BUILTIN_HEROES.len() {
                if let Some(entry) = entries.get(g_idx - BUILTIN_HEROES.len()) {
                    match ui::delete_custom_hero(&entry.id) {
                        Ok(msg) => {
                            let rem = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                            let (np, _) = clamped_hero_page(cur.hero_page, rem);
                            let mut c2 = st();
                            c2.hero_page = np;
                            c2.dirty = true;
                            set_st(c2);
                            invalidate_thumb(&entry.id);
                            dancer::set_status(msg);
                        }
                        Err(err) => dancer::set_status(err),
                    }
                    sync_settings_ui();
                }
            }
        }
        HoverTarget::OffsetMinus => {
            ui::adjust_lyrics_offset(-100);
            sync_settings_ui();
        }
        HoverTarget::OffsetPlus => {
            ui::adjust_lyrics_offset(100);
            sync_settings_ui();
        }
        // Single click on center does nothing (reset is double-click only to prevent accidental wipes)
        HoverTarget::OffsetReset => {}
        HoverTarget::OffsetChip(i) => {
            let overrides = ui::current_lyrics_offsets_list();
            if overrides.len() > MAX_OFFSET_CHIPS && i == MAX_OFFSET_CHIPS - 1 {
                for (app_key, _) in overrides.iter().skip(MAX_OFFSET_CHIPS - 1) {
                    ui::remove_lyrics_offset_for_app(app_key);
                }
                sync_settings_ui();
            } else if let Some((app_key, _)) = overrides.get(i) {
                ui::remove_lyrics_offset_for_app(app_key);
                sync_settings_ui();
            }
        }
        HoverTarget::LyricsClearCacheBtn => {
            let _ = ui::clear_lyrics_cache();
            sync_settings_ui();
        }
        HoverTarget::HkFsLink => {
            let mut c = st();
            if c.active_tab == 6 {
                set_backup_status(String::new());
            }
            c.active_tab = 4;
            c.capturing_hk = -1;
            c.dirty = true;
            set_st(c);
        }
        HoverTarget::SourcePreset(i) => {
            let filters = [SourceFilter::Auto, SourceFilter::MusicOnly, SourceFilter::VideoOnly];
            if let Some(&sf) = filters.get(i) {
                ui::set_source_filter(sf);
                ui::set_preferred_source(String::new());
                sync_settings_ui();
            }
        }
        HoverTarget::SourcePrev => {
            cycle_source(-1);
            sync_settings_ui();
        }
        HoverTarget::SourceNext | HoverTarget::SourceBox => {
            cycle_source(1);
            sync_settings_ui();
        }
        HoverTarget::Form(i) => {
            let form_vals = [WindowForm::Card, WindowForm::DynamicIsland, WindowForm::EdgeAura];
            if let Some(&fm) = form_vals.get(i) {
                ui::set_window_form(fm);
                sync_settings_ui();
            }
        }
        HoverTarget::ResetIslandBtn => {
            ui::reset_island_position();
            sync_settings_ui();
        }
        HoverTarget::EdgePreset(i) => {
            let presets = [EdgeLayoutPreset::Center, EdgeLayoutPreset::Left, EdgeLayoutPreset::Right];
            if let Some(&ep) = presets.get(i) {
                ui::set_edge_layout(ep);
                sync_settings_ui();
            }
        }
        HoverTarget::EdgeMonBox => {
            ui::cycle_edge_monitor(1);
            sync_settings_ui();
        }
        HoverTarget::UiAccessBtn => {
            if !updater::is_uiaccess_active() {
                updater::install_uiaccess_self();
                sync_settings_ui();
            }
        }
        HoverTarget::DeskFps(i) => {
            if let Some(&cap) = FpsCap::ALL.get(i) {
                ui::set_desktop_fps_cap(cap);
                sync_settings_ui();
            }
        }
        HoverTarget::FsFps(i) => {
            if let Some(&cap) = FpsCap::ALL.get(i) {
                ui::set_fs_fps_cap(cap);
                sync_settings_ui();
            }
        }
        HoverTarget::HotkeyRow(i) => {
            let mut c = st();
            c.capturing_hk = if c.capturing_hk == i as i32 { -1 } else { i as i32 };
            c.dirty = true;
            set_st(c);
        }
        HoverTarget::HotkeyResetBtn => {
            let mut c = st();
            c.capturing_hk = -1;
            c.dirty = true;
            set_st(c);
            ui::reset_hotkeys_default();
            sync_settings_ui();
        }
        HoverTarget::UpdateCheckBtn => {
            updater::check_for_updates();
            sync_settings_ui();
        }
        HoverTarget::UpdateInstallBtn => {
            if matches!(updater::snapshot().status, UpdateStatus::Available { .. }) {
                updater::download_and_install();
                sync_settings_ui();
            }
        }
        HoverTarget::UpdateOpenPageBtn => updater::open_releases_page(),
        HoverTarget::ExportBtn => {
            if let Some(p) = pick_settings_json(hwnd, true) {
                match ui::export_settings_to_path(&p) {
                    Ok(()) => set_backup_status("Настройки экспортированы"),
                    Err(e) => set_backup_status(format!("Ошибка экспорта: {e}")),
                }
                sync_settings_ui();
            }
        }
        HoverTarget::ImportBtn => {
            if let Some(p) = pick_settings_json(hwnd, false) {
                match ui::import_settings_from_path(&p) {
                    Ok(()) => set_backup_status("Настройки импортированы"),
                    Err(e) => set_backup_status(format!("Ошибка импорта: {e}")),
                }
                sync_settings_ui();
            }
        }
        HoverTarget::OpenDataBtn => ui::open_data_folder(),
    }
}

fn current_vis_flags(cur: &SettingsState, settings: &crate::theme::AppSettings) -> VisibleFlags {
    let entries = ui::dancer_library_entries();
    let total_items = BUILTIN_HEROES.len() + entries.len();
    let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
    let start_idx = page * HEROES_PER_PAGE;
    let rows_vis = total_items.saturating_sub(start_idx).min(HEROES_PER_PAGE);
    let custom_start = BUILTIN_HEROES.len().saturating_sub(start_idx);
    VisibleFlags {
        joker_on: settings.joker_mode,
        dancer_on: settings.dancer_mode,
        dancer_rows_vis: rows_vis,
        dancer_custom_start: custom_start,
        dancer_has_pages: pages > 1,
        lyrics_on: settings.show_lyrics,
        offset_chips_vis: ui::current_lyrics_offsets_list().len().min(MAX_OFFSET_CHIPS),
        form: settings.window_form,
        update_ready: matches!(updater::snapshot().status, UpdateStatus::Available { .. }),
        uiaccess_active: updater::is_uiaccess_active(),
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => {
            if wparam != 0 {
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let mmi = &mut *(lparam as *mut MINMAXINFO);
                let live_dpi = GetDpiForWindow(hwnd) as i32;
                let dpi = if live_dpi > 0 { live_dpi } else { st().dpi }.max(72);
                mmi.ptMinTrackSize.x = scale(MIN_W, dpi);
                mmi.ptMinTrackSize.y = scale(MIN_H, dpi);
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if !mon.is_null() {
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(mon, &mut mi) != 0 {
                        mmi.ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
                        mmi.ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
                        mmi.ptMaxSize.x = mi.rcWork.right - mi.rcWork.left;
                        mmi.ptMaxSize.y = mi.rcWork.bottom - mi.rcWork.top;
                    }
                }
            }
            0
        }
        WM_NCHITTEST => {
            if IsZoomed(hwnd) == 0 {
                let sx = (lparam as i32) as i16 as i32;
                let sy = ((lparam >> 16) as i32) as i16 as i32;
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetWindowRect(hwnd, &mut rc) != 0 {
                    let dpi = st().dpi.max(72);
                    let edge = scale(7, dpi);
                    let corner = scale(14, dpi);
                    let l = sx < rc.left + edge;
                    let r = sx >= rc.right - edge;
                    let t = sy < rc.top + edge;
                    let b = sy >= rc.bottom - edge;
                    let lc = sx < rc.left + corner;
                    let rc_c = sx >= rc.right - corner;
                    let tc = sy < rc.top + corner;
                    let bc = sy >= rc.bottom - corner;
                    if lc && tc && (l || t) {
                        return HTTOPLEFT as isize;
                    }
                    if rc_c && tc && (r || t) {
                        return HTTOPRIGHT as isize;
                    }
                    if lc && bc && (l || b) {
                        return HTBOTTOMLEFT as isize;
                    }
                    if rc_c && bc && (r || b) {
                        return HTBOTTOMRIGHT as isize;
                    }
                    if l {
                        return HTLEFT as isize;
                    }
                    if r {
                        return HTRIGHT as isize;
                    }
                    if t {
                        return HTTOP as isize;
                    }
                    if b {
                        return HTBOTTOM as isize;
                    }
                }
            }
            HTCLIENT as isize
        }
        WM_MOVE => {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetWindowRect(hwnd, &mut rc) != 0 {
                let mut c = st();
                c.win_x = rc.left;
                c.win_y = rc.top;
                set_st(c);
            }
            0
        }
        WM_SIZE => {
            let mut c = st();
            match wparam as u32 {
                SIZE_MINIMIZED => {
                    c.minimized = true;
                    c.maximized = false;
                }
                SIZE_MAXIMIZED => {
                    c.minimized = false;
                    c.maximized = true;
                    let nw = (lparam & 0xFFFF) as i32;
                    let nh = ((lparam >> 16) & 0xFFFF) as i32;
                    if nw > 0 && nh > 0 {
                        c.win_w = nw;
                        c.win_h = nh;
                    }
                    c.dirty = true;
                }
                _ => {
                    c.minimized = false;
                    c.maximized = IsZoomed(hwnd) != 0;
                    let nw = (lparam & 0xFFFF) as i32;
                    let nh = ((lparam >> 16) & 0xFFFF) as i32;
                    if nw > 0 && nh > 0 {
                        c.win_w = nw;
                        c.win_h = nh;
                    }
                    c.dirty = true;
                }
            }
            set_st(c);
            if !c.minimized && c.visible {
                present_settings();
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as i32).clamp(72, 384);
            let mut c = st();
            if new_dpi != c.dpi {
                let old_dpi = c.dpi.max(72);
                let old_fonts = [c.font_reg, c.font_semi, c.font_title, c.font_small, c.font_mono];
                for f in old_fonts {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
                }
                c.dpi = new_dpi;
                if lparam != 0 {
                    let rc = *(lparam as *const RECT);
                    c.win_x = rc.left;
                    c.win_y = rc.top;
                    c.win_w = (rc.right - rc.left).max(scale(MIN_W, new_dpi));
                    c.win_h = (rc.bottom - rc.top).max(scale(MIN_H, new_dpi));
                } else {
                    c.win_w = ((c.win_w as i64 * new_dpi as i64 + old_dpi as i64 / 2) / old_dpi as i64)
                        .max(scale(MIN_W, new_dpi) as i64) as i32;
                    c.win_h = ((c.win_h as i64 * new_dpi as i64 + old_dpi as i64 / 2) / old_dpi as i64)
                        .max(scale(MIN_H, new_dpi) as i64) as i32;
                }
                c.font_reg = create_font(12, FW_NORMAL as i32, new_dpi);
                c.font_semi = create_font(12, FW_SEMIBOLD as i32, new_dpi);
                c.font_title = create_font(14, FW_SEMIBOLD as i32, new_dpi);
                c.font_small = create_font(11, FW_NORMAL as i32, new_dpi);
                c.font_mono = create_font_face("Cascadia Mono", 11, FW_SEMIBOLD as i32, new_dpi);
                SURFACE.with(|cell| {
                    if let Some(old) = cell.borrow_mut().take() {
                        old.destroy();
                    }
                });
                c.dirty = true;
                set_st(c);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    c.win_x,
                    c.win_y,
                    c.win_w,
                    c.win_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) as u32 == 1 {
                let id = if st().hover.is_interactive() { IDC_HAND } else { IDC_ARROW };
                SetCursor(LoadCursorW(ptr::null_mut(), id));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let cur = st();
            let (settings, _) = ui::current_settings_and_sources();
            let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
            if y < lay.header_h
                && !lay.min_btn.contains(x, y)
                && !lay.max_btn.contains(x, y)
                && !lay.close_btn.contains(x, y)
            {
                ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
                return 0;
            }
            match cur.active_tab {
                0 if lay.slider_rect.contains(x, y) => {
                    ui::set_opacity_pct(94, true);
                    sync_settings_ui();
                    return 0;
                }
                3 if settings.show_lyrics
                    && lay.offset_box.contains(x, y)
                    && !lay.offset_minus.contains(x, y)
                    && !lay.offset_plus.contains(x, y) =>
                {
                    ui::reset_lyrics_offset();
                    sync_settings_ui();
                    return 0;
                }
                4 if settings.window_form == WindowForm::EdgeAura => {
                    if lay.edge_int_slider.contains(x, y) {
                        ui::set_edge_intensity_pct(100, true);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.edge_h_slider.contains(x, y) {
                        ui::set_edge_height_px(24, true);
                        sync_settings_ui();
                        return 0;
                    }
                }
                _ => {}
            }
            0
        }
        WM_DROPFILES => {
            let hdrop = wparam as HDROP;
            let count = DragQueryFileW(hdrop, u32::MAX, ptr::null_mut(), 0);
            let mut added = 0usize;
            let mut last_msg = String::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, ptr::null_mut(), 0);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                if got == 0 {
                    continue;
                }
                let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..got as usize]));
                match ui::add_custom_gif(&path) {
                    Ok(msg) => {
                        added += 1;
                        last_msg = msg;
                    }
                    Err(err) => {
                        last_msg = err;
                    }
                }
            }
            DragFinish(hdrop);
            if count > 0 {
                THUMB_CACHE.with(|cell| cell.borrow_mut().clear());
                if added > 1 {
                    dancer::set_status(format!("Добавлено GIF: {added}"));
                } else if !last_msg.is_empty() {
                    dancer::set_status(last_msg);
                }
                let mut c = st();
                if added > 0 {
                    let (settings, _) = ui::current_settings_and_sources();
                    if !settings.dancer_mode {
                        ui::set_dancer_mode(true);
                    }
                    c.active_tab = 2;
                }
                c.dirty = true;
                set_st(c);
                sync_settings_ui();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let cur = st();
            let (settings, _) = ui::current_settings_and_sources();
            let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
            let vis = current_vis_flags(&cur, &settings);
            let hit = hit_hover(&lay, cur.active_tab, vis, cur.win_w, cur.win_h, x, y);

            if cur.capturing_hk >= 0 {
                let mods = read_mods();
                if mods != 0 {
                    finish_hotkey_capture(HotkeyBind::new(mods, VK_LBUTTON as u32));
                    return 0;
                }
                if !matches!(hit, HoverTarget::HotkeyRow(_)) {
                    let mut c = st();
                    c.capturing_hk = -1;
                    c.dirty = true;
                    set_st(c);
                    if hit == HoverTarget::None {
                        return 0;
                    }
                }
            }

            // Immediate drag capture for header move (or maximized drag-to-restore) and sliders.
            if hit == HoverTarget::None && y < lay.header_h {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let mut c = st();
                c.kb_focus_visible = false;
                if IsZoomed(hwnd) != 0 {
                    c.drag_restore_start = Some((pt.x, pt.y));
                    c.drag = DragTarget::None;
                } else {
                    c.drag_restore_start = None;
                    c.drag = DragTarget::Header {
                        grab_dx: pt.x - c.win_x,
                        grab_dy: pt.y - c.win_y,
                    };
                }
                set_st(c);
                SetCapture(hwnd);
                return 0;
            }
            if matches!(hit, HoverTarget::Slider | HoverTarget::EdgeIntSlider | HoverTarget::EdgeHeightSlider) {
                let mut c = st();
                c.kb_focus_visible = false;
                c.pressed = hit;
                c.drag = match hit {
                    HoverTarget::Slider => DragTarget::Opacity,
                    HoverTarget::EdgeIntSlider => DragTarget::EdgeIntensity,
                    _ => DragTarget::EdgeHeight,
                };
                set_st(c);
                SetCapture(hwnd);
                update_drag(&lay, x, y, false);
                return 0;
            }

            // All buttons/tabs/toggles/destructive actions execute on WM_LBUTTONUP inside target.
            let mut c = st();
            c.kb_focus_visible = false;
            c.hover = hit;
            c.pressed = hit;
            if hit == HoverTarget::None {
                c.confirm_exit = false;
                c.confirm_del_vis = -1;
            }
            c.dirty = true;
            set_st(c);
            if hit != HoverTarget::None {
                SetCapture(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let mut cur = st();
            if !cur.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme) != 0 {
                    cur.tracking_leave = true;
                    set_st(cur);
                }
            }
            if let Some((sx0, sy0)) = cur.drag_restore_start {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                if (pt.x - sx0).abs() > 4 || (pt.y - sy0).abs() > 4 {
                    let frac = (x as f32 / cur.win_w.max(1) as f32).clamp(0.15, 0.85);
                    let cur_y_off = y.clamp(6, scale(38, cur.dpi));
                    cur.drag_restore_start = None;
                    set_st(cur);
                    ShowWindow(hwnd, SW_RESTORE);
                    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    GetWindowRect(hwnd, &mut rc);
                    let rw = (rc.right - rc.left).max(scale(MIN_W, cur.dpi));
                    let new_grab_dx = (rw as f32 * frac).round() as i32;
                    let nx = pt.x - new_grab_dx;
                    let ny = pt.y - cur_y_off;
                    SetWindowPos(hwnd, ptr::null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    let mut c2 = st();
                    c2.win_x = nx;
                    c2.win_y = ny;
                    c2.drag = DragTarget::Header { grab_dx: new_grab_dx, grab_dy: cur_y_off };
                    set_st(c2);
                }
                return 0;
            }
            let (settings, _) = ui::current_settings_and_sources();
            let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
            if cur.drag != DragTarget::None {
                update_drag(&lay, x, y, false);
                return 0;
            }
            let vis = current_vis_flags(&cur, &settings);
            let next_hover = hit_hover(&lay, cur.active_tab, vis, cur.win_w, cur.win_h, x, y);
            if next_hover != cur.hover {
                cur.hover = next_hover;
                cur.dirty = true;
                set_st(cur);
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut c = st();
            c.tracking_leave = false;
            if c.drag == DragTarget::None && c.hover != HoverTarget::None {
                c.hover = HoverTarget::None;
                c.dirty = true;
            }
            set_st(c);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let mut cur = st();
            let drag = cur.drag;
            let pressed = cur.pressed;
            let had_restore = cur.drag_restore_start.take().is_some();
            cur.drag = DragTarget::None;
            cur.pressed = HoverTarget::None;
            if pressed != HoverTarget::None || (drag != DragTarget::None && !matches!(drag, DragTarget::Header { .. })) {
                cur.dirty = true;
            }
            set_st(cur);
            if drag != DragTarget::None || had_restore || pressed != HoverTarget::None {
                ReleaseCapture();
            }
            if drag != DragTarget::None {
                if matches!(drag, DragTarget::Opacity | DragTarget::EdgeIntensity | DragTarget::EdgeHeight) {
                    ui::save_settings();
                }
                return 0;
            }
            if pressed != HoverTarget::None {
                let (settings, _) = ui::current_settings_and_sources();
                let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
                let vis = current_vis_flags(&cur, &settings);
                let release_hit = hit_hover(&lay, cur.active_tab, vis, cur.win_w, cur.win_h, x, y);
                if release_hit == pressed {
                    activate_target(hwnd, pressed);
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            let mut c = st();
            c.drag = DragTarget::None;
            c.drag_restore_start = None;
            if c.pressed != HoverTarget::None {
                c.pressed = HoverTarget::None;
                c.dirty = true;
            }
            set_st(c);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16;
            let dir = if delta > 0 { 1i32 } else if delta < 0 { -1i32 } else { 0 };
            if dir != 0 {
                let cur = st();
                let (settings, _) = ui::current_settings_and_sources();
                match cur.hover {
                    HoverTarget::Slider => {
                        let next = (settings.opacity_pct as i32 + dir * 2).clamp(35, 100) as u8;
                        ui::set_opacity_pct(next, true);
                        sync_settings_ui();
                        return 0;
                    }
                    HoverTarget::EdgeIntSlider => {
                        let next = (settings.edge_intensity_pct as i32 + dir * 5).clamp(20, 160) as u8;
                        ui::set_edge_intensity_pct(next, true);
                        sync_settings_ui();
                        return 0;
                    }
                    HoverTarget::EdgeHeightSlider => {
                        let next = (settings.edge_height_px as i32 + dir * 2).clamp(12, 56) as u8;
                        ui::set_edge_height_px(next, true);
                        sync_settings_ui();
                        return 0;
                    }
                    HoverTarget::OffsetMinus | HoverTarget::OffsetPlus | HoverTarget::OffsetReset
                        if settings.show_lyrics =>
                    {
                        ui::adjust_lyrics_offset(dir * 100);
                        sync_settings_ui();
                        return 0;
                    }
                    _ => {}
                }
                if cur.active_tab == 2 && settings.dancer_mode {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
                    if lay.dancer_card.contains(pt.x, pt.y) {
                        let total_items = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                        let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
                        if pages > 1 {
                            let next = if dir > 0 {
                                page.saturating_sub(1)
                            } else {
                                (page + 1).min(pages - 1)
                            };
                            if next != page {
                                let mut c = st();
                                c.hero_page = next;
                                c.confirm_del_vis = -1;
                                c.dirty = true;
                                set_st(c);
                            }
                            return 0;
                        }
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_RBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                let mods = read_mods();
                if mods == 0 {
                    let mut c = st();
                    c.capturing_hk = -1;
                    c.dirty = true;
                    set_st(c);
                } else {
                    finish_hotkey_capture(HotkeyBind::new(mods, VK_RBUTTON as u32));
                }
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                finish_hotkey_capture(HotkeyBind::new(read_mods(), VK_MBUTTON as u32));
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_XBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                let xb = ((wparam >> 16) & 0xFFFF) as u16;
                let vk = match xb {
                    1 => VK_XBUTTON1 as u32,
                    2 => VK_XBUTTON2 as u32,
                    _ => 0,
                };
                if vk != 0 {
                    finish_hotkey_capture(HotkeyBind::new(read_mods(), vk));
                    return 1;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as u32;
            let cap_idx = st().capturing_hk;
            if cap_idx >= 0 && (cap_idx as usize) < HotkeyAction::ALL.len() {
                if vk == VK_ESCAPE as u32 {
                    let mut c = st();
                    c.capturing_hk = -1;
                    c.dirty = true;
                    set_st(c);
                    return 0;
                }
                if is_pure_modifier_vk(vk) {
                    return 0;
                }
                let mods = read_mods();
                let new_bind = if mods == 0 && (vk == VK_BACK as u32 || vk == VK_DELETE as u32) {
                    HotkeyBind::unbound()
                } else {
                    HotkeyBind::new(mods, vk)
                };
                finish_hotkey_capture(new_bind);
                return 0;
            }
            let mods = read_mods();
            if (mods & MOD_CONTROL) != 0 {
                if vk == VK_TAB as u32 {
                    let step: isize = if (mods & MOD_SHIFT) != 0 { -1 } else { 1 };
                    let mut c = st();
                    if c.active_tab == 6 {
                        set_backup_status(String::new());
                    }
                    c.active_tab = (c.active_tab as isize + step).rem_euclid(TAB_COUNT as isize) as usize;
                    c.confirm_exit = false;
                    c.confirm_del_vis = -1;
                    c.dirty = true;
                    set_st(c);
                    return 0;
                }
                if (0x31..=0x37).contains(&vk) {
                    let mut c = st();
                    let nt = (vk - 0x31) as usize;
                    if c.active_tab == 6 && nt != 6 {
                        set_backup_status(String::new());
                    }
                    c.active_tab = nt;
                    c.confirm_exit = false;
                    c.confirm_del_vis = -1;
                    c.dirty = true;
                    set_st(c);
                    return 0;
                }
            } else if vk == VK_TAB as u32 {
                let mut c = st();
                let (settings, _) = ui::current_settings_and_sources();
                let list = focus_targets_for_tab(&c, &settings);
                if !list.is_empty() {
                    let cur_pos = list.iter().position(|&t| t == c.focused);
                    let next_pos = match cur_pos {
                        Some(p) => {
                            let step: isize = if (mods & MOD_SHIFT) != 0 { -1 } else { 1 };
                            (p as isize + step).rem_euclid(list.len() as isize) as usize
                        }
                        None => 0,
                    };
                    c.focused = list[next_pos];
                    c.kb_focus_visible = true;
                    c.dirty = true;
                    set_st(c);
                }
                return 0;
            } else if (vk == VK_SPACE as u32 || vk == VK_RETURN as u32) && st().kb_focus_visible {
                let target = st().focused;
                if target != HoverTarget::None {
                    activate_target(hwnd, target);
                }
                return 0;
            }
            if vk == 0x1B {
                let mut c = st();
                if c.confirm_exit || c.confirm_del_vis >= 0 {
                    c.confirm_exit = false;
                    c.confirm_del_vis = -1;
                    c.dirty = true;
                    set_st(c);
                    return 0;
                }
                c.visible = false;
                c.capturing_hk = -1;
                set_st(c);
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_CLOSE => {
            let mut c = st();
            c.visible = false;
            c.capturing_hk = -1;
            set_st(c);
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DESTROY => {
            SURFACE.with(|cell| {
                if let Some(old) = cell.borrow_mut().take() {
                    old.destroy();
                }
            });
            let cur = st();
            for f in [cur.font_reg, cur.font_semi, cur.font_title, cur.font_small, cur.font_mono] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
            set_st(SettingsState::empty());
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_font(px: i32, weight: i32, dpi: i32) -> HFONT {
    create_font_face("Segoe UI Variable Text", px, weight, dpi)
}

fn create_font_face(face_name: &str, px: i32, weight: i32, dpi: i32) -> HFONT {
    let face = to_wide(face_name);
    unsafe {
        CreateFontW(
            -scale(px, dpi),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }
}

unsafe fn create_settings_window(owner: HWND) -> HWND {
    let hinst: HINSTANCE = GetModuleHandleW(ptr::null());
    let cls_name = to_wide(SETTINGS_CLASS);
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst,
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
        hbrBackground: ptr::null_mut(),
        lpszClassName: cls_name.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);

    // Unowned, non-topmost resizable window: never inherits main visualizer's WS_EX_TOPMOST
    // and supports standard minimize-to-taskbar, maximize-to-work-area, and 8-edge resize.
    let title = to_wide("PulseScope — Настройки");
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED_FLAG,
        cls_name.as_ptr(),
        title.as_ptr(),
        WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
        160,
        160,
        BASE_W,
        base_h_for_tab(0),
        ptr::null_mut(),
        ptr::null_mut(),
        hinst,
        ptr::null(),
    );
    if hwnd.is_null() {
        return ptr::null_mut();
    }
    DragAcceptFiles(hwnd, 1);

    let dpi = {
        let d = GetDpiForWindow(hwnd) as i32;
        if d > 0 { d } else { 96 }
    };
    {
        let mut init_dpi = st();
        init_dpi.dpi = dpi;
        set_st(init_dpi);
    }
    let win_w = scale(BASE_W, dpi);
    let win_h = scale(base_h_for_tab(0), dpi);

    // Position neatly next to or above the owner window, clamped to its monitor work area.
    let mut orc = RECT { left: 200, top: 200, right: 860, bottom: 450 };
    if !owner.is_null() {
        GetWindowRect(owner, &mut orc);
    }
    let mon = MonitorFromWindow(if !owner.is_null() { owner } else { hwnd }, MONITOR_DEFAULTTONEAREST);
    let (mut win_x, mut win_y) = ((orc.right - win_w).max(20), (orc.top - win_h - scale(12, dpi)).max(20));
    if !mon.is_null() {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            let max_x = (mi.rcWork.right - win_w).max(mi.rcWork.left);
            let max_y = (mi.rcWork.bottom - win_h).max(mi.rcWork.top);
            win_x = win_x.clamp(mi.rcWork.left, max_x);
            win_y = win_y.clamp(mi.rcWork.top, max_y);
        }
    }
    SetWindowPos(
        hwnd,
        ptr::null_mut(),
        win_x,
        win_y,
        win_w,
        win_h,
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );

    let font_reg = create_font(12, FW_NORMAL as i32, dpi);
    let font_semi = create_font(12, FW_SEMIBOLD as i32, dpi);
    let font_title = create_font(14, FW_SEMIBOLD as i32, dpi);
    let font_small = create_font(11, FW_NORMAL as i32, dpi);
    let font_mono = create_font_face("Cascadia Mono", 11, FW_SEMIBOLD as i32, dpi);

    let (settings, _) = ui::current_settings_and_sources();
    set_st(SettingsState {
        hwnd,
        win_x,
        win_y,
        win_w,
        win_h,
        dpi,
        visible: true,
        maximized: false,
        minimized: false,
        dirty: true,
        pos_dirty: false,
        font_reg,
        font_semi,
        font_title,
        font_small,
        font_mono,
        active_tab: 0,
        tab_anim: 0.0,
        hover: HoverTarget::None,
        pressed: HoverTarget::None,
        tog_anim: [
            if settings.show_media { 1.0 } else { 0.0 },
            if settings.mini_mode { 1.0 } else { 0.0 },
            if settings.topmost { 1.0 } else { 0.0 },
            0.0,
            if settings.show_lyrics { 1.0 } else { 0.0 },
            0.0,
            if settings.joker_mode { 1.0 } else { 0.0 },
            0.0,
            0.0,
            if settings.dancer_mode { 1.0 } else { 0.0 },
            0.0,
            if settings.show_in_fullscreen() { 1.0 } else { 0.0 },
            if settings.show_media_controls { 1.0 } else { 0.0 },
            if settings.atmosphere_fx { 1.0 } else { 0.0 },
            if settings.adaptive_mood { 1.0 } else { 0.0 },
            if settings.living_lyrics { 1.0 } else { 0.0 },
            0.0,
            0.0,
            if settings.dock_to_player { 1.0 } else { 0.0 },
            if settings.hotkeys.global_enabled { 1.0 } else { 0.0 },
            if settings.show_in_fullscreen() { 0.0 } else { 1.0 },
            if settings.hotkeys.require_safe_mods { 1.0 } else { 0.0 },
            if settings.edge_show_subtitles { 1.0 } else { 0.0 },
        ],
        drag: DragTarget::None,
        last_cover_rgb: ui::current_cover_colors(),
        last_update_rev: updater::state_rev(),
        hero_page: 0,
        capturing_hk: -1,
        dock_side: DockSide::None,
        dock_glow: 0.0,
        last_media_hash: 0,
        last_bridge_hash: 0,
        last_lyrics_hash: 0,
        meter_accum: 0.0,
        confirm_exit: false,
        confirm_del_vis: -1,
        tracking_leave: false,
        focused: HoverTarget::None,
        kb_focus_visible: false,
        drag_restore_start: None,
    });
    hwnd
}

const WS_EX_LAYERED_FLAG: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED;

pub fn settings_hwnd() -> HWND {
    st().hwnd
}

pub fn sync_settings_ui() {
    let mut cur = st();
    if !cur.hwnd.is_null() {
        cur.dirty = true;
        set_st(cur);
    }
}

pub fn open_settings(owner: HWND) {
    let existing = st().hwnd;
    let hwnd = if existing.is_null() {
        unsafe { create_settings_window(owner) }
    } else {
        existing
    };
    if hwnd.is_null() {
        return;
    }
    let mut cur = st();
    cur.visible = true;
    cur.minimized = false;
    cur.dirty = true;
    set_st(cur);
    LAST_TICK.with(|c| c.set(Some(std::time::Instant::now())));
    unsafe {
        present_settings();
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
}

pub fn destroy_settings() {
    let hwnd = st().hwnd;
    if !hwnd.is_null() {
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}

pub fn is_capturing_hotkey() -> bool {
    st().capturing_hk >= 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_in_bounds(rc: BoxRc, w: i32, h: i32, name: &str) {
        assert!(
            rc.l >= 0 && rc.t >= 0 && rc.r <= w && rc.b <= h && rc.l < rc.r && rc.t < rc.b,
            "Rect {name} out of bounds: {rc:?} in {w}x{h}"
        );
    }

    fn assert_no_overlaps(items: &[(&str, BoxRc)]) {
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                assert!(
                    !items[i].1.overlaps(items[j].1),
                    "Overlap between {} ({:?}) and {} ({:?})",
                    items[i].0,
                    items[i].1,
                    items[j].0,
                    items[j].1
                );
            }
        }
    }

    #[test]
    fn hover_hit_ignores_outside_and_empty_space() {
        let w = scale(BASE_W, 96);
        let lay_for = |tab: usize| {
            let h = scale(base_h_for_tab(tab), 96);
            (h, TabLayout::compute(w, h, 96))
        };
        let center = |r: BoxRc| ((r.l + r.r) / 2, (r.t + r.b) / 2);
        let all_on = VisibleFlags {
            joker_on: true,
            dancer_on: true,
            dancer_rows_vis: 5,
            dancer_custom_start: 3,
            dancer_has_pages: true,
            lyrics_on: true,
            offset_chips_vis: 2,
            form: WindowForm::DynamicIsland,
            update_ready: true,
            uiaccess_active: false,
        };
        let all_off = VisibleFlags {
            joker_on: false,
            dancer_on: false,
            dancer_rows_vis: 0,
            dancer_custom_start: 3,
            dancer_has_pages: false,
            lyrics_on: false,
            offset_chips_vis: 0,
            form: WindowForm::Card,
            update_ready: false,
            uiaccess_active: true,
        };

        let (h0, lay0) = lay_for(0);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, -10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, w + 10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, 4, 4), HoverTarget::None);
        let (mnx, mny) = center(lay0.min_btn);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, mnx, mny), HoverTarget::Minimize);
        let (mxx, mxy) = center(lay0.max_btn);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, mxx, mxy), HoverTarget::Maximize);
        let (cx, cy) = center(lay0.close_btn);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, cx, cy), HoverTarget::Close);
        let (tx, ty) = center(lay0.tabs[3]);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, tx, ty), HoverTarget::Tab(3));
        let (rex, rey) = center(lay0.rail_exit_btn);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, rex, rey), HoverTarget::RailExit);
        let (rsx, rsy) = center(lay0.rail_status_btn);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, rsx, rsy), HoverTarget::RailStatus);
        let (atx, aty) = center(lay0.tog_adaptive);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, atx, aty), HoverTarget::Toggle(14));
        let (mx, my) = center(lay0.modes[2]);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, mx, my), HoverTarget::Mode(2));
        let (sx, sy) = center(lay0.slider_rect);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, sx, sy), HoverTarget::Slider);

        let (h1, lay1) = lay_for(1);
        let (p5x, p5y) = center(lay1.pals[5]);
        assert_eq!(hit_hover(&lay1, 1, all_on, w, h1, p5x, p5y), HoverTarget::Palette(5));

        let (h2, lay2) = lay_for(2);
        let (jpx, jpy) = center(lay2.joker_pack_btn);
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, jpx, jpy), HoverTarget::JokerPackBtn);
        assert_eq!(hit_hover(&lay2, 2, all_off, w, h2, jpx, jpy), HoverTarget::None);
        let (ax, ay) = center(lay2.dancer_add_btn);
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, ax, ay), HoverTarget::DancerAddBtn);
        assert_eq!(hit_hover(&lay2, 2, all_off, w, h2, ax, ay), HoverTarget::None);
        let (r0x, r0y) = center(lay2.dancer_list_rows[0]);
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, r0x, r0y), HoverTarget::DancerHeroRow(0));
        let (_, _, del_opt) = hero_row_parts(lay2.dancer_list_rows[3], 96, true);
        let (rx, ry) = center(del_opt.unwrap());
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, rx, ry), HoverTarget::DancerHeroDel(3));
        // Built-in row 0 has no delete button even at its far right edge
        assert_eq!(
            hit_hover(&lay2, 2, all_on, w, h2, lay2.dancer_list_rows[0].r - 8, r0y),
            HoverTarget::DancerHeroRow(0)
        );

        let (h3, lay3) = lay_for(3);
        let (ox, oy) = center(lay3.offset_box);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, ox, oy), HoverTarget::OffsetReset);
        assert_eq!(hit_hover(&lay3, 3, all_off, w, h3, ox, oy), HoverTarget::None);
        let (omx, omy) = center(lay3.offset_minus);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, omx, omy), HoverTarget::OffsetMinus);
        let (opx, opy) = center(lay3.offset_plus);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, opx, opy), HoverTarget::OffsetPlus);
        let (ocx, ocy) = center(lay3.offset_chips[1]);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, ocx, ocy), HoverTarget::OffsetChip(1));
        assert_eq!(hit_hover(&lay3, 3, all_off, w, h3, ocx, ocy), HoverTarget::None);
        let (ccx, ccy) = center(lay3.lyrics_clear_cache_btn);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, ccx, ccy), HoverTarget::LyricsClearCacheBtn);
        let (esx, esy) = center(lay3.tog_edge_subtitles);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, esx, esy), HoverTarget::Toggle(22));

        let (h4, lay4) = lay_for(4);
        let (fmx, fmy) = center(lay4.forms[2]);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, fmx, fmy), HoverTarget::Form(2));
        let (rix, riy) = center(lay4.reset_island_btn);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, rix, riy), HoverTarget::ResetIslandBtn);
        assert_eq!(hit_hover(&lay4, 4, all_off, w, h4, rix, riy), HoverTarget::Toggle(18));
        let (ux, uy) = center(lay4.uiaccess_btn);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, ux, uy), HoverTarget::UiAccessBtn);
        assert_eq!(hit_hover(&lay4, 4, all_off, w, h4, ux, uy), HoverTarget::None);
        let (spx, spy) = center(lay4.source_presets[1]);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, spx, spy), HoverTarget::SourcePreset(1));

        let (h5, lay5) = lay_for(5);
        let (hkx, hky) = center(lay5.hk_rows[0]);
        assert_eq!(hit_hover(&lay5, 5, all_on, w, h5, hkx, hky), HoverTarget::HotkeyRow(0));
        let (hrx, hry) = center(lay5.hk_reset_btn);
        assert_eq!(hit_hover(&lay5, 5, all_on, w, h5, hrx, hry), HoverTarget::HotkeyResetBtn);

        let (h6, lay6) = lay_for(6);
        let (ucx, ucy) = center(lay6.update_check_btn);
        assert_eq!(hit_hover(&lay6, 6, all_on, w, h6, ucx, ucy), HoverTarget::UpdateCheckBtn);
        let (uix, uiy) = center(lay6.update_install_btn);
        assert_eq!(hit_hover(&lay6, 6, all_on, w, h6, uix, uiy), HoverTarget::UpdateInstallBtn);
        assert_eq!(hit_hover(&lay6, 6, all_off, w, h6, uix, uiy), HoverTarget::None);
        let (uox, uoy) = center(lay6.update_open_btn);
        assert_eq!(hit_hover(&lay6, 6, all_on, w, h6, uox, uoy), HoverTarget::UpdateOpenPageBtn);
        let (odx, ody) = center(lay6.open_data_btn);
        assert_eq!(hit_hover(&lay6, 6, all_on, w, h6, odx, ody), HoverTarget::OpenDataBtn);
    }

    #[test]
    fn settings_layouts_fit_and_never_overlap_across_sizes() {
        let sizes = [
            (MIN_W, MIN_H),
            (BASE_W, BASE_H),
            (1024, 768),
            (1920, 1040),
        ];
        for dpi in [96, 120, 144] {
            for (bw, bh) in sizes {
                let w = scale(bw, dpi);
                let h = scale(bh, dpi);
                let lay = TabLayout::compute(w, h, dpi);

                let tab0 = [
                    ("min", lay.min_btn),
                    ("max", lay.max_btn),
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("live_card", lay.live_card),
                    ("mode0", lay.modes[0]),
                    ("mode1", lay.modes[1]),
                    ("mode2", lay.modes[2]),
                    ("mode3", lay.modes[3]),
                    ("mode4", lay.modes[4]),
                    ("mode_desc", lay.mode_desc_rc),
                    ("tog_adaptive", lay.tog_adaptive),
                    ("adaptive_sub", lay.adaptive_sub_rc),
                    ("atmo_hdr", lay.atmosphere_hdr_rc),
                    ("tog_atmosphere", lay.tog_atmosphere),
                    ("atmo_sub", lay.atmosphere_sub_rc),
                    ("opacity_hdr", lay.opacity_hdr_rc),
                    ("opacity_lbl", lay.opacity_lbl_rc),
                    ("slider", lay.slider_rect),
                ];
                for (n, r) in tab0 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab0);
                // Ensure Atmosphere subtitle fits full line height without vertical clipping
                assert!(lay.atmosphere_sub_rc.h() >= scale(14, dpi));

                let tab1 = [
                    ("min", lay.min_btn),
                    ("max", lay.max_btn),
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("live_card", lay.live_card),
                    ("pal0", lay.pals[0]),
                    ("pal1", lay.pals[1]),
                    ("pal2", lay.pals[2]),
                    ("pal3", lay.pals[3]),
                    ("pal4", lay.pals[4]),
                    ("pal5", lay.pals[5]),
                    ("pal_hint", lay.pal_hint_rc),
                ];
                for (n, r) in tab1 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab1);

                let tab2 = [
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("tog_joker", lay.tog_joker),
                    ("joker_desc", lay.joker_desc_rc),
                    ("joker_pack", lay.joker_pack_btn),
                    ("joker_reload", lay.joker_reload_btn),
                    ("tog_dancer", lay.tog_dancer),
                    ("dancer_add", lay.dancer_add_btn),
                    ("dancer_side", lay.dancer_side_btn),
                    ("dancer_pack", lay.dancer_pack_btn),
                    ("lib_lbl", lay.dancer_lib_lbl_rc),
                    ("page_prev", lay.dancer_page_prev),
                    ("page_lbl", lay.dancer_page_lbl_rc),
                    ("page_next", lay.dancer_page_next),
                    ("row0", lay.dancer_list_rows[0]),
                    ("row1", lay.dancer_list_rows[1]),
                    ("row2", lay.dancer_list_rows[2]),
                    ("row3", lay.dancer_list_rows[3]),
                    ("row4", lay.dancer_list_rows[4]),
                    ("row5", lay.dancer_list_rows[5]),
                    ("dancer_status", lay.dancer_status_rc),
                    ("tip", lay.heroes_tip_card),
                ];
                for (n, r) in tab2 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab2);

                let tab3 = [
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("tog_lyrics", lay.tog_lyrics),
                    ("lyrics_desc", lay.lyrics_desc_rc),
                    ("tog_living_lyrics", lay.tog_living_lyrics),
                    ("offset_box", lay.offset_box),
                    ("offset_chip0", lay.offset_chips[0]),
                    ("offset_chip1", lay.offset_chips[1]),
                    ("offset_chip2", lay.offset_chips[2]),
                    ("lyrics_status", lay.lyrics_status_rc),
                    ("lyrics_clear", lay.lyrics_clear_cache_btn),
                    ("tog_edge_subtitles", lay.tog_edge_subtitles),
                    ("edge_sub_desc", lay.edge_sub_desc_rc),
                ];
                for (n, r) in tab3 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab3);

                let tab4 = [
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("src_p0", lay.source_presets[0]),
                    ("src_p1", lay.source_presets[1]),
                    ("src_p2", lay.source_presets[2]),
                    ("src", lay.source_box),
                    ("tog_media", lay.tog_media),
                    ("tog_media_ctrl", lay.tog_media_ctrl),
                    ("bridge_status", lay.bridge_status_rc),
                    ("form0", lay.forms[0]),
                    ("form1", lay.forms[1]),
                    ("form2", lay.forms[2]),
                    ("form_desc", lay.form_desc_rc),
                    ("edge_lbl", lay.edge_lbl_rc),
                    ("edge_p0", lay.edge_presets[0]),
                    ("edge_p1", lay.edge_presets[1]),
                    ("edge_p2", lay.edge_presets[2]),
                    ("edge_preview", lay.edge_preview_rc),
                    ("edge_int_lbl", lay.edge_int_lbl_rc),
                    ("edge_int_sl", lay.edge_int_slider),
                    ("edge_h_lbl", lay.edge_h_lbl_rc),
                    ("edge_h_sl", lay.edge_h_slider),
                    ("edge_mon_box", lay.edge_mon_box),
                    ("tog_mini", lay.tog_mini),
                    ("tog_top", lay.tog_topmost),
                    ("tog_autohide", lay.tog_autohide),
                    ("uiaccess_btn", lay.uiaccess_btn),
                    ("desk_fps_lbl", lay.desk_fps_lbl),
                    ("desk_fps0", lay.desk_fps_btns[0]),
                    ("desk_fps1", lay.desk_fps_btns[1]),
                    ("desk_fps2", lay.desk_fps_btns[2]),
                    ("desk_fps3", lay.desk_fps_btns[3]),
                    ("fs_fps_lbl", lay.fs_fps_lbl),
                    ("fs_fps0", lay.fs_fps_btns[0]),
                    ("fs_fps1", lay.fs_fps_btns[1]),
                    ("fs_fps2", lay.fs_fps_btns[2]),
                    ("fs_fps3", lay.fs_fps_btns[3]),
                ];
                for (n, r) in tab4 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab4);

                let tab5 = [
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("tog_hk_global", lay.tog_hk_global),
                    ("tog_hk_fs", lay.tog_hk_fs),
                    ("tog_hk_safe", lay.tog_hk_safe),
                    ("hk_hdr0", lay.hk_hdr0_rc),
                    ("hk_hdr1", lay.hk_hdr1_rc),
                    ("hk0", lay.hk_rows[0]),
                    ("hk1", lay.hk_rows[1]),
                    ("hk2", lay.hk_rows[2]),
                    ("hk3", lay.hk_rows[3]),
                    ("hk4", lay.hk_rows[4]),
                    ("hk5", lay.hk_rows[5]),
                    ("hk6", lay.hk_rows[6]),
                    ("hk7", lay.hk_rows[7]),
                    ("hk8", lay.hk_rows[8]),
                    ("hk9", lay.hk_rows[9]),
                    ("hk_reset", lay.hk_reset_btn),
                    ("hk_hint", lay.hk_hint_rc),
                ];
                for (n, r) in tab5 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab5);

                let tab6 = [
                    ("close", lay.close_btn),
                    ("tab_bar", lay.tab_bar),
                    ("upd_ver", lay.update_ver_rc),
                    ("upd_status", lay.update_status_rc),
                    ("upd_notes", lay.update_notes_rc),
                    ("upd_prog", lay.update_prog_rc),
                    ("upd_check", lay.update_check_btn),
                    ("upd_install", lay.update_install_btn),
                    ("upd_open", lay.update_open_btn),
                    ("upd_hint", lay.update_hint_rc),
                    ("export_btn", lay.export_btn),
                    ("import_btn", lay.import_btn),
                    ("open_data_btn", lay.open_data_btn),
                    ("backup_status", lay.backup_status_rc),
                ];
                for (n, r) in tab6 {
                    assert_in_bounds(r, w, h, n);
                }
                assert_no_overlaps(&tab6);
            }
        }
    }

    #[test]
    fn settings_dock_snaps_within_threshold() {
        let widget = Some((100, 120, 760, 370, WindowForm::Card));
        let (x, y, side) = compute_settings_dock(780, 130, 616, 96, widget);
        assert_eq!((x, y, side), (768, 120, DockSide::Right));

        let (x2, y2, side2) = compute_settings_dock(100 - 8 - 616 + 10, 124, 616, 96, widget);
        assert_eq!((x2, y2, side2), (100 - 8 - 616, 120, DockSide::Left));

        let edge = Some((0, 900, 1920, 968, WindowForm::EdgeAura));
        assert_eq!(compute_settings_dock(100, 900, 616, 96, edge).2, DockSide::None);
    }
}
