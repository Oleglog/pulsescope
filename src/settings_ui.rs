use crate::dancer;
use crate::hotkeys::{is_pure_modifier_vk, HotkeyAction, HotkeyBind, RegStatus};
use crate::render::{apply_rounded_alpha_premul, blend_px, pack_px, sd_round_rect};
use crate::scene_pack::ScenePreset;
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
    GetMonitorInfoW, GetTextExtentPoint32W, IntersectClipRect, MonitorFromWindow, ReleaseDC,
    RestoreDC, SaveDC, ScreenToClient, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
    FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, MONITORINFO,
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
    SIZE_MAXIMIZED, SIZE_MINIMIZED, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, ULW_ALPHA, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_GETOBJECT, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOVE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE, WM_NCHITTEST, WM_RBUTTONDOWN,
    WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WNDCLASSW,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
const WS_EX_LAYERED_FLAG: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED;

mod a11y;
pub(crate) use a11y::{invalidate_reduced_motion, is_reduced_motion};
mod draw;
mod icons;
mod layout;
use draw::*;
use icons::{draw_icon, draw_icon_clipped, IconId};
use layout::*;

const BUILTIN_HEROES: [(DancerKind, &str); 3] = [
    (DancerKind::Combo, "Комбо: Беззубик + Кот"),
    (DancerKind::Toothless, "Беззубик"),
    (DancerKind::Breakdance, "Кот-брейк"),
];

const MODE_VALS: [VizMode; 5] = [
    VizMode::Bars,
    VizMode::Mirror,
    VizMode::Radial,
    VizMode::Particles,
    VizMode::Ferrofluid,
];

const PAL_VALS: [PaletteKind; 6] = [
    PaletteKind::Cover,
    PaletteKind::Mono,
    PaletteKind::Titanium,
    PaletteKind::Solar,
    PaletteKind::Ocean,
    PaletteKind::Aurora,
];

const FORM_VALS: [WindowForm; 3] = [
    WindowForm::Card,
    WindowForm::DynamicIsland,
    WindowForm::EdgeAura,
];

const EDGE_VALS: [EdgeLayoutPreset; 3] = [
    EdgeLayoutPreset::Center,
    EdgeLayoutPreset::Left,
    EdgeLayoutPreset::Right,
];

const SRC_VALS: [SourceFilter; 3] = [
    SourceFilter::Auto,
    SourceFilter::MusicOnly,
    SourceFilter::VideoOnly,
];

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
        Some(Self { dc, bmp, old_bmp, bits: bits as *mut u32, w, h })
    }

    unsafe fn destroy(self) {
        SelectObject(self.dc, self.old_bmp);
        DeleteObject(self.bmp);
        DeleteDC(self.dc);
    }
}

#[derive(Clone, Copy)]
struct Fonts {
    reg: HFONT,
    semi: HFONT,
    title: HFONT,
    small: HFONT,
    mono: HFONT,
}

impl Fonts {
    const fn null() -> Self {
        Self {
            reg: ptr::null_mut(),
            semi: ptr::null_mut(),
            title: ptr::null_mut(),
            small: ptr::null_mut(),
            mono: ptr::null_mut(),
        }
    }

    fn create(dpi: i32) -> Self {
        Self {
            reg: create_font(12, FW_NORMAL as i32, dpi),
            semi: create_font(12, FW_SEMIBOLD as i32, dpi),
            title: create_font(18, FW_SEMIBOLD as i32, dpi),
            small: create_font(11, FW_NORMAL as i32, dpi),
            mono: create_font_face("Cascadia Mono", 11, FW_SEMIBOLD as i32, dpi),
        }
    }

    unsafe fn destroy(self) {
        for f in [self.reg, self.semi, self.title, self.small, self.mono] {
            if !f.is_null() {
                DeleteObject(f);
            }
        }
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
    fonts: Fonts,
    active_tab: usize,
    tab_anim: f32,
    tab_trans_t: f32,
    tab_dir: i8,
    mode_anim: f32,
    preset_anim: f32,
    form_anim: f32,
    edge_anim: f32,
    src_anim: f32,
    desk_fps_anim: f32,
    fs_fps_anim: f32,
    hover: HoverTarget,
    pressed: HoverTarget,
    tog_anim: [f32; 25],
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
    signal_paused: bool,
    vu_phase: f32,
    vu_l: f32,
    vu_r: f32,
    vu_peak_l: f32,
    vu_peak_r: f32,
    pulse_energy: f32,
    ro_flash: [f32; 4],
    last_ro_sig: (usize, usize, usize, u8),
    toast_t: f32,
    exit_holding: bool,
    exit_hold_t: f32,
    exit_triggered: bool,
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
            fonts: Fonts::null(),
            active_tab: 0,
            tab_anim: 0.0,
            tab_trans_t: 0.0,
            tab_dir: 0,
            mode_anim: 0.0,
            preset_anim: 1.0,
            form_anim: 0.0,
            edge_anim: 0.0,
            src_anim: 0.0,
            desk_fps_anim: 2.0,
            fs_fps_anim: 1.0,
            hover: HoverTarget::None,
            pressed: HoverTarget::None,
            tog_anim: [0.0; 25],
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
            signal_paused: false,
            vu_phase: 0.0,
            vu_l: 0.0,
            vu_r: 0.0,
            vu_peak_l: 0.0,
            vu_peak_r: 0.0,
            pulse_energy: 0.0,
            ro_flash: [0.0; 4],
            last_ro_sig: (0, 0, 1, 94),
            toast_t: 0.0,
            exit_holding: false,
            exit_hold_t: 0.0,
            exit_triggered: false,
            confirm_exit: false,
            confirm_del_vis: -1,
            tracking_leave: false,
            focused: HoverTarget::None,
            kb_focus_visible: false,
            drag_restore_start: None,
        }
    }
}

fn mode_index(m: VizMode) -> usize {
    MODE_VALS.iter().position(|&v| v == m).unwrap_or(0)
}
fn pal_index(p: PaletteKind) -> usize {
    PAL_VALS.iter().position(|&v| v == p).unwrap_or(0)
}
fn preset_index(s: ScenePreset) -> usize {
    ScenePreset::ALL.iter().position(|&v| v == s).unwrap_or(1)
}
fn form_index(f: WindowForm) -> usize {
    FORM_VALS.iter().position(|&v| v == f).unwrap_or(0)
}
fn edge_index(e: EdgeLayoutPreset) -> usize {
    EDGE_VALS.iter().position(|&v| v == e).unwrap_or(0)
}
fn src_index(s: SourceFilter) -> usize {
    SRC_VALS.iter().position(|&v| v == s).unwrap_or(0)
}
fn fps_index(c: FpsCap) -> usize {
    FpsCap::ALL.iter().position(|&v| v == c).unwrap_or(1)
}

fn layout_for_settings(w: i32, h: i32, dpi: i32, settings: &crate::theme::AppSettings) -> TabLayout {
    TabLayout::compute_with_flags(w, h, dpi, settings.joker_mode, settings.dancer_mode, settings.show_lyrics)
}

type ThumbCache = std::collections::HashMap<String, Option<Vec<(u8, u8, u8, u8)>>>;

thread_local! {
    static STATE: Cell<SettingsState> = const { Cell::new(SettingsState::empty()) };
    static LAST_TICK: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static LAST_PAINT: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static TAB3_POLL: Cell<(Option<std::time::Instant>, u64)> = const { Cell::new((None, 0)) };
    static TAB4_CACHE: std::cell::RefCell<(Option<std::time::Instant>, String, String)> =
        const { std::cell::RefCell::new((None, String::new(), String::new())) };
    static TAB_ROW_TMP: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    static SURFACE: std::cell::RefCell<Option<DibBuf>> = const { std::cell::RefCell::new(None) };
    static BACKUP_STATUS: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static TOAST_MSG: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static THUMB_CACHE: std::cell::RefCell<ThumbCache> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn invalidate_tab4_cache() {
    TAB4_CACHE.with(|c| {
        c.borrow_mut().0 = None;
    });
}

fn cached_tab4_labels() -> (String, String) {
    let now = std::time::Instant::now();
    TAB4_CACHE.with(|c| {
        let mut g = c.borrow_mut();
        let stale = g
            .0
            .map(|t| now.duration_since(t) >= std::time::Duration::from_millis(500))
            .unwrap_or(true);
        if stale {
            g.0 = Some(now);
            g.1 = ui::bridge_status_label();
            g.2 = ui::edge_monitor_label();
        }
        (g.1.clone(), g.2.clone())
    })
}

fn settled_index(anim: f32, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let clamped = anim.clamp(0.0, (count - 1) as f32);
    let r = clamped.round();
    if (clamped - r).abs() < 0.015 {
        Some((r as usize).min(count - 1))
    } else {
        None
    }
}

fn show_toast(msg: impl Into<String>) {
    TOAST_MSG.with(|c| *c.borrow_mut() = msg.into());
    let mut c = st();
    c.toast_t = 2.2;
    c.dirty = true;
    set_st(c);
}

fn toast_msg() -> String {
    TOAST_MSG.with(|c| c.borrow().clone())
}

fn trigger_pulse(strength: f32) {
    let mut c = st();
    c.pulse_energy = (c.pulse_energy + strength).min(1.4);
    c.dirty = true;
    set_st(c);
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
        lerp_rgb(base, BG_TOP, 0.32)
    } else if cur.hover == target {
        hover
    } else {
        base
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

fn target_rect(lay: &TabLayout, target: HoverTarget) -> Option<BoxRc> {
    match target {
        HoverTarget::None => None,
        HoverTarget::Minimize => Some(lay.min_btn),
        HoverTarget::Maximize => Some(lay.max_btn),
        HoverTarget::Close => Some(lay.close_btn),
        HoverTarget::InspSignalBtn => Some(lay.signal_btn),
        HoverTarget::Tab(i) => lay.tabs.get(i).copied(),
        HoverTarget::InspDropBtn => Some(lay.insp_drop_btn),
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
        HoverTarget::Toggle(23) => Some(lay.tog_bridge),
        HoverTarget::Toggle(24) => Some(lay.tog_min_restore),
        HoverTarget::Toggle(_) => None,
        HoverTarget::Mode(i) => lay.modes.get(i).copied(),
        HoverTarget::ScenePreset(i) => lay.scene_presets.get(i).copied(),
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
        HoverTarget::LyricsRetryBtn => Some(lay.lyrics_retry_btn),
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
        HoverTarget::BridgeExtBtn => Some(lay.bridge_ext_btn),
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
            for i in 0..5 {
                v.push(HoverTarget::Mode(i));
            }
            v.push(HoverTarget::Toggle(14));
            for i in 0..3 {
                v.push(HoverTarget::ScenePreset(i));
            }
            v.push(HoverTarget::Toggle(13));
            v.push(HoverTarget::Slider);
        }
        1 => {
            for i in 0..6 {
                v.push(HoverTarget::Palette(i));
            }
        }
        2 => {
            v.push(HoverTarget::Toggle(6));
            if settings.joker_mode {
                v.push(HoverTarget::JokerPackBtn);
                v.push(HoverTarget::JokerReloadBtn);
            }
            v.push(HoverTarget::Toggle(9));
            if settings.dancer_mode {
                v.push(HoverTarget::DancerSideBtn);
                v.push(HoverTarget::DancerPackBtn);
                v.push(HoverTarget::DancerAddBtn);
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
            if settings.show_lyrics && ui::current_lyric_preview_lines().is_none() {
                v.push(HoverTarget::LyricsRetryBtn);
            }
        }
        4 => {
            for i in 0..3 {
                v.push(HoverTarget::Form(i));
            }
            match settings.window_form {
                WindowForm::Card => v.push(HoverTarget::Toggle(18)),
                WindowForm::DynamicIsland => v.push(HoverTarget::ResetIslandBtn),
                WindowForm::EdgeAura => {
                    v.push(HoverTarget::EdgeIntSlider);
                    v.push(HoverTarget::EdgeHeightSlider);
                    for i in 0..3 {
                        v.push(HoverTarget::EdgePreset(i));
                    }
                    v.push(HoverTarget::EdgeMonBox);
                }
            }
            for i in 0..3 {
                v.push(HoverTarget::SourcePreset(i));
            }
            v.push(HoverTarget::SourceBox);
            v.push(HoverTarget::BridgeExtBtn);
            v.push(HoverTarget::Toggle(23));
            v.push(HoverTarget::Toggle(11));
            v.push(HoverTarget::Toggle(24));
            v.push(HoverTarget::Toggle(2));
            v.push(HoverTarget::Toggle(1));
            v.push(HoverTarget::Toggle(0));
            v.push(HoverTarget::Toggle(12));
            for i in 0..4 {
                v.push(HoverTarget::DeskFps(i));
            }
            for i in 0..4 {
                v.push(HoverTarget::FsFps(i));
            }
            if !updater::is_uiaccess_active() {
                v.push(HoverTarget::UiAccessBtn);
            }
        }
        5 => {
            v.push(HoverTarget::HotkeyResetBtn);
            v.push(HoverTarget::Toggle(19));
            v.push(HoverTarget::Toggle(21));
            v.push(HoverTarget::HkFsLink);
            for i in 0..10 {
                v.push(HoverTarget::HotkeyRow(i));
            }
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
    v.push(HoverTarget::InspDropBtn);
    v.push(HoverTarget::RailStatus);
    v.push(HoverTarget::RailExit);
    v
}

fn keycap_width(token: &str, dpi: i32) -> i32 {
    let chars = token.chars().count() as i32;
    scale((chars * 7 + 12).max(24), dpi)
}

fn layout_keycaps(label: &str, right: i32, dpi: i32) -> Vec<(&str, BoxRc)> {
    let gap = scale(4, dpi);
    let tokens: Vec<&str> = label.split(" + ").collect();
    let mut out = Vec::with_capacity(tokens.len());
    let mut cursor_r = right;
    for tok in tokens.into_iter().rev() {
        let kw = keycap_width(tok, dpi);
        out.push((tok, BoxRc { l: cursor_r - kw, t: 0, r: cursor_r, b: 0 }));
        cursor_r -= kw + gap;
    }
    out.reverse();
    out
}

fn media_hash(title: &str, app: &str, playing: bool) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in title.bytes().chain(app.bytes()).chain(std::iter::once(playing as u8)) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn fmt_offset(ms: i32) -> String {
    if ms == 0 {
        "0.0 с".to_string()
    } else if ms > 0 {
        format!("+{:.1} с", ms as f32 / 1000.0)
    } else {
        format!("−{:.1} с", (ms.abs() as f32) / 1000.0)
    }
}

unsafe fn pick_settings_json(owner: HWND, save: bool) -> Option<std::path::PathBuf> {
    let filter_str = "Настройки JSON\0*.json\0Все файлы\0*.*\0\0";
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w = to_wide(if save { "Экспорт настроек PulseScope" } else { "Импорт настроек PulseScope" });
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
    let ok = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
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

fn measure_text_w(hdc: HDC, font: HFONT, text: &str) -> i32 {
    unsafe {
        let old = SelectObject(hdc, font);
        let w_txt: Vec<u16> = text.encode_utf16().collect();
        let mut sz = SIZE { cx: 0, cy: 0 };
        let ok = GetTextExtentPoint32W(hdc, w_txt.as_ptr(), w_txt.len() as i32, &mut sz);
        SelectObject(hdc, old);
        if ok != 0 { sz.cx } else { (text.chars().count() as i32) * 7 }
    }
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

struct SegTextSpec<'a> {
    plate: BoxRc,
    rects: &'a [BoxRc],
    labels: &'a [&'a str],
    compact: bool,
    settled_idx: Option<usize>,
}

unsafe fn draw_seg_labels(dc: HDC, fonts: Fonts, spec: SegTextSpec<'_>) {
    let f_idle = if spec.compact { fonts.small } else { fonts.reg };
    let f_act = if spec.compact { fonts.small } else { fonts.semi };
    if let Some(active_idx) = spec.settled_idx {
        for (i, (rc, lbl)) in spec.rects.iter().zip(spec.labels.iter()).enumerate() {
            if i == active_idx {
                draw_text(dc, f_act, lbl, rc.to_rect(), TEXT_DARK, DT_CENTER | DT_END_ELLIPSIS);
            } else {
                draw_text(dc, f_idle, lbl, rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
        }
        return;
    }
    for (rc, lbl) in spec.rects.iter().zip(spec.labels.iter()) {
        draw_text(dc, f_idle, lbl, rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
    }
    let saved = SaveDC(dc);
    IntersectClipRect(dc, spec.plate.l, spec.plate.t, spec.plate.r, spec.plate.b);
    for (rc, lbl) in spec.rects.iter().zip(spec.labels.iter()) {
        draw_text(dc, f_act, lbl, rc.to_rect(), TEXT_DARK, DT_CENTER | DT_END_ELLIPSIS);
    }
    RestoreDC(dc, saved);
}

fn apply_tab_transition(buf: &mut [u32], dims: (usize, usize), region: BoxRc, t: f32, dir: i8) {
    let (w, h) = dims;
    let clamped = t.clamp(0.0, 1.0);
    if clamped <= 0.008 {
        return;
    }
    let dx = (clamped * 10.0 * dir as f32).round() as i32;
    let fade = (clamped * 0.68).clamp(0.0, 0.72);
    let x0 = region.l.max(0) as usize;
    let x1 = region.r.min(w as i32) as usize;
    let y0 = region.t.max(0) as usize;
    let y1 = region.b.min(h as i32) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let bg_px = pack_px(BG_TOP.0, BG_TOP.1, BG_TOP.2);
    let rw = x1 - x0;
    let inv = ((1.0 - fade) * 256.0 + 0.5) as u32;
    let fk = (fade * 256.0 + 0.5) as u32;
    let br = BG_TOP.0 as u32;
    let bg = BG_TOP.1 as u32;
    let bb = BG_TOP.2 as u32;

    TAB_ROW_TMP.with(|cell| {
        let mut row_tmp = cell.borrow_mut();
        if row_tmp.len() < rw {
            row_tmp.resize(rw, bg_px);
        }
        let dst_row = &mut row_tmp[..rw];
        for y in y0..y1 {
            let base = y * w;
            for (i, dst) in dst_row.iter_mut().enumerate() {
                let sx = i as i32 - dx;
                let src_px = if sx >= 0 && (sx as usize) < rw {
                    buf[base + x0 + sx as usize]
                } else {
                    bg_px
                };
                if src_px == bg_px {
                    *dst = bg_px;
                    continue;
                }
                let sr = (src_px >> 16) & 0xFF;
                let sg = (src_px >> 8) & 0xFF;
                let sb = src_px & 0xFF;
                let rr = (sr * inv + br * fk + 128) >> 8;
                let rg = (sg * inv + bg * fk + 128) >> 8;
                let rb = (sb * inv + bb * fk + 128) >> 8;
                *dst = 0xFF00_0000 | (rr << 16) | (rg << 8) | rb;
            }
            buf[base + x0..base + x1].copy_from_slice(dst_row);
        }
    });
}

fn pal_name(p: PaletteKind) -> &'static str {
    match p {
        PaletteKind::Cover => "Обложка",
        PaletteKind::Mono => "Монохром",
        PaletteKind::Titanium => "Титан",
        PaletteKind::Solar => "Солнце",
        PaletteKind::Ocean => "Океан",
        PaletteKind::Aurora => "Аврора",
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
            let (new_x, new_y, side) =
                compute_settings_dock(pt.x - grab_dx, pt.y - grab_dy, cur.win_w, cur.dpi, ui::main_widget_rect());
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
            let ins = scale(5, cur.dpi);
            let span = (lay.slider_rect.w() - ins * 2).max(1) as f32;
            let t = ((x - (lay.slider_rect.l + ins)) as f32 / span).clamp(0.0, 1.0);
            ui::set_opacity_pct((35.0 + t * 65.0).round() as u8, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::EdgeIntensity => {
            let ins = scale(5, cur.dpi);
            let span = (lay.edge_int_slider.w() - ins * 2).max(1) as f32;
            let t = ((x - (lay.edge_int_slider.l + ins)) as f32 / span).clamp(0.0, 1.0);
            ui::set_edge_intensity_pct((20.0 + t * 140.0).round() as u8, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::EdgeHeight => {
            let ins = scale(5, cur.dpi);
            let span = (lay.edge_h_slider.w() - ins * 2).max(1) as f32;
            let t = ((x - (lay.edge_h_slider.l + ins)) as f32 / span).clamp(0.0, 1.0);
            ui::set_edge_height_px((12.0 + t * 44.0).round() as u8, persist);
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
        let cov_cols = ui::current_cover_colors();
        let (media_title, media_app, media_playing) = ui::current_media_summary();
        let live_on = media_playing && !cur.signal_paused;

        // 1. Base chassis background
        buf.fill(pack_px(BG_TOP.0, BG_TOP.1, BG_TOP.2));
        SetBkMode(surf.dc, TRANSPARENT as i32);

        // 2. Render left pane shapes + text first so tab transition can slide+fade it cleanly!
        match cur.active_tab {
            0 => {
                // Dual-layer gliding brass 5-mode selector strip
                fill_round(buf, uw, uh, lay.mode_strip, BAY_BG, BORDER_CTRL, sc(6));
                for i in 1..5 {
                    let dx = lay.modes[i].l;
                    draw_vrule(buf, uw, uh, dx, lay.mode_strip.t + 1, lay.mode_strip.b - 1, BORDER_SOFT_COL);
                }
                let raw_mp = seg_plate_rect(&lay.modes, cur.mode_anim);
                let mp_pad_x = scale(2, cur.dpi);
                let mp_pad_y = scale(3, cur.dpi);
                let mplate = BoxRc {
                    l: (raw_mp.l + mp_pad_x).max(lay.mode_strip.l + mp_pad_x),
                    t: lay.mode_strip.t + mp_pad_y,
                    r: (raw_mp.r - mp_pad_x).min(lay.mode_strip.r - mp_pad_x),
                    b: lay.mode_strip.b - mp_pad_y,
                };
                fill_round(buf, uw, uh, mplate, ACCENT, ACCENT, sc(4));
                let mode_settled = settled_index(cur.mode_anim, 5);
                for (i, mr) in lay.modes.iter().enumerate() {
                    let hov = cur.hover == HoverTarget::Mode(i);
                    let mcx = (mr.l + mr.r) / 2;
                    let mcy = (mr.t + mr.b) / 2;
                    if mode_settled == Some(i) {
                        draw_icon(buf, (uw, uh), IconId::for_mode(i), (mcx, mcy - scale(10, cur.dpi)), scale(19, cur.dpi), TEXT_DARK, 0.98);
                    } else {
                        let ic_col = if hov { TEXT_PRI } else { TEXT_MUTED };
                        draw_icon(buf, (uw, uh), IconId::for_mode(i), (mcx, mcy - scale(10, cur.dpi)), scale(19, cur.dpi), ic_col, 0.96);
                        if mode_settled.is_none() {
                            draw_icon_clipped(
                                buf,
                                (uw, uh),
                                IconId::for_mode(i),
                                (mcx, mcy - scale(10, cur.dpi)),
                                scale(19, cur.dpi),
                                (TEXT_DARK, 0.98),
                                (mplate.l, mplate.t, mplate.r, mplate.b),
                            );
                        }
                    }
                }
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_adaptive.b + scale(2, cur.dpi), BORDER);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.scene_preset_row.b + scale(2, cur.dpi), BORDER);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_atmosphere.b + scale(2, cur.dpi), BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_adaptive, cur.tog_anim[14], cur.pressed == HoverTarget::Toggle(14), cur.dpi);
                let preset_plate = draw_seg_bar(buf, (uw, uh), lay.scene_preset_bar, &lay.scene_presets, cur.preset_anim, cur.dpi);
                draw_toggle_pult(buf, (uw, uh), lay.tog_atmosphere, cur.tog_anim[13], cur.pressed == HoverTarget::Toggle(13), cur.dpi);
                let frac = ((settings.opacity_pct as f32 - 35.0) / 65.0).clamp(0.0, 1.0);
                let sl_act = cur.drag == DragTarget::Opacity || cur.hover == HoverTarget::Slider;
                draw_slider_pult(buf, (uw, uh), lay.slider_rect, frac, sl_act, cur.dpi);

                // Tab 0 Text
                draw_text(surf.dc, cur.fonts.title, "Сцена визуализации", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                draw_text(
                    surf.dc,
                    cur.fonts.small,
                    if settings.adaptive_mood { "Автосмена каждые 15 с" } else { "Ручной выбор" },
                    lay.h1_note_rc.to_rect(),
                    TEXT_MUTED,
                    DT_RIGHT | DT_END_ELLIPSIS,
                );
                if let Some(act) = mode_settled {
                    for (i, (&m, mr)) in MODE_VALS.iter().zip(lay.modes.iter()).enumerate() {
                        let mcy = (mr.t + mr.b) / 2;
                        let (font, col) = if i == act {
                            (cur.fonts.semi, TEXT_DARK)
                        } else if cur.hover == HoverTarget::Mode(i) {
                            (cur.fonts.reg, TEXT_PRI)
                        } else {
                            (cur.fonts.reg, TEXT_MUTED)
                        };
                        draw_text(
                            surf.dc,
                            font,
                            m.label(),
                            RECT { left: mr.l + 2, top: mcy + scale(6, cur.dpi), right: mr.r - 2, bottom: mcy + scale(22, cur.dpi) },
                            col,
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                    }
                } else {
                    for (i, (&m, mr)) in MODE_VALS.iter().zip(lay.modes.iter()).enumerate() {
                        let mcy = (mr.t + mr.b) / 2;
                        let col = if cur.hover == HoverTarget::Mode(i) { TEXT_PRI } else { TEXT_MUTED };
                        draw_text(
                            surf.dc,
                            cur.fonts.reg,
                            m.label(),
                            RECT { left: mr.l + 2, top: mcy + scale(6, cur.dpi), right: mr.r - 2, bottom: mcy + scale(22, cur.dpi) },
                            col,
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                    }
                    let saved = SaveDC(surf.dc);
                    IntersectClipRect(surf.dc, mplate.l, mplate.t, mplate.r, mplate.b);
                    for (&m, mr) in MODE_VALS.iter().zip(lay.modes.iter()) {
                        let mcy = (mr.t + mr.b) / 2;
                        draw_text(
                            surf.dc,
                            cur.fonts.semi,
                            m.label(),
                            RECT { left: mr.l + 2, top: mcy + scale(6, cur.dpi), right: mr.r - 2, bottom: mcy + scale(22, cur.dpi) },
                            TEXT_DARK,
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                    }
                    RestoreDC(surf.dc, saved);
                }

                draw_text(surf.dc, cur.fonts.reg, settings.mode.desc(), lay.mode_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.fonts.small, "Поведение", lay.grp_beh_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.fonts.reg, "Автосмена режимов", RECT { left: lay.tog_adaptive.l, top: lay.tog_adaptive.t + scale(3, cur.dpi), right: lay.tog_adaptive.r - scale(48, cur.dpi), bottom: lay.tog_adaptive.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, &ui::auto_status_label(), lay.adaptive_sub_rc.to_rect(), if settings.adaptive_mood { ACCENT_HOV } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.fonts.reg, "Интенсивность реакции", RECT { left: lay.scene_preset_row.l, top: lay.scene_preset_row.t + scale(3, cur.dpi), right: lay.scene_preset_bar.l - scale(10, cur.dpi), bottom: lay.scene_preset_row.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.fonts.small, "Отклик на бочку, снейр и дроп", RECT { left: lay.scene_preset_row.l, top: lay.scene_preset_row.t + scale(22, cur.dpi), right: lay.scene_preset_bar.l - scale(10, cur.dpi), bottom: lay.scene_preset_row.b - scale(2, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_seg_labels(surf.dc, cur.fonts, SegTextSpec { plate: preset_plate, rects: &lay.scene_presets, labels: &["Спокойно", "Баланс", "Драйв"], compact: false, settled_idx: settled_index(cur.preset_anim, 3) });
                draw_text(surf.dc, cur.fonts.reg, "Микропогода и частицы", RECT { left: lay.tog_atmosphere.l, top: lay.tog_atmosphere.t + scale(3, cur.dpi), right: lay.tog_atmosphere.r - scale(48, cur.dpi), bottom: lay.tog_atmosphere.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "Фоновая пыль в такт динамике трека", lay.atmosphere_sub_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.fonts.reg, "Прозрачность окна", RECT { left: lay.opacity_row.l, top: lay.opacity_row.t + scale(4, cur.dpi), right: lay.slider_rect.l - scale(10, cur.dpi), bottom: lay.opacity_row.t + scale(22, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "Двойной клик по ползунку вернёт 94%", RECT { left: lay.opacity_row.l, top: lay.opacity_row.t + scale(24, cur.dpi), right: lay.slider_rect.l - scale(10, cur.dpi), bottom: lay.opacity_row.b - scale(2, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.fonts.semi, &format!("{}%", settings.opacity_pct), lay.opacity_lbl_rc.to_rect(), if cur.drag == DragTarget::Opacity { ACCENT_HOV } else { TEXT_PRI }, DT_RIGHT);
            }
            1 => {
                draw_text(surf.dc, cur.fonts.title, "Цветовая палитра", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "6 пресетов", lay.h1_note_rc.to_rect(), TEXT_MUTED, DT_RIGHT);
                draw_text(surf.dc, cur.fonts.small, "Режим «Обложка» подстраивается под трек и откатывается к Монохрому без обложки.", lay.pal_hint_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.pals[0].t, BORDER);
                let subs = [
                    "Цвета текущего трека",
                    "Чёрно-белый контраст",
                    "Холодный металлик",
                    "Тёплый закатный",
                    "Глубокий синий",
                    "Северное сияние",
                ];
                for (i, &p) in PAL_VALS.iter().enumerate() {
                    let prc = lay.pals[i];
                    let on = settings.palette == p;
                    let hov = cur.hover == HoverTarget::Palette(i);
                    if on {
                        fill_rect_solid(buf, uw, uh, prc, ELEV_BG, 1.0);
                    } else if hov {
                        fill_rect_solid(buf, uw, uh, prc, BAY_BG, 1.0);
                    }
                    draw_hrule(buf, uw, uh, prc.l, prc.r, prc.b, BORDER);
                    let rcy = (prc.t + prc.b) as f32 * 0.5;
                    let rcx = (prc.l + scale(16, cur.dpi)) as f32;
                    let rbd = if on { ACCENT } else { BORDER_CTRL };
                    fill_circle(buf, uw, uh, (rcx, rcy), sc(7), BG_TOP, rbd);
                    if on {
                        fill_circle(buf, uw, uh, (rcx, rcy), sc(3), ACCENT, ACCENT);
                    }
                    let strip_w = scale(136, cur.dpi);
                    let strip = BoxRc { l: prc.r - strip_w - scale(8, cur.dpi), t: prc.t + scale(16, cur.dpi), r: prc.r - scale(8, cur.dpi), b: prc.b - scale(16, cur.dpi) };
                    draw_mini_spectrum(buf, uw, uh, strip, p, cov_cols, cur.dpi);
                    if i == 0 {
                        let tw = measure_text_w(surf.dc, cur.fonts.semi, pal_name(p));
                        let bx = prc.l + scale(34, cur.dpi) + tw + scale(8, cur.dpi);
                        let brc = BoxRc { l: bx, t: prc.t + scale(11, cur.dpi), r: bx + scale(38, cur.dpi), b: prc.t + scale(27, cur.dpi) };
                        fill_round(buf, uw, uh, brc, BAY_BG, ACCENT, sc(4));
                        draw_text(surf.dc, cur.fonts.small, "авто", brc.to_rect(), ACCENT_HOV, DT_CENTER);
                    }
                    draw_text(surf.dc, cur.fonts.semi, pal_name(p), RECT { left: prc.l + scale(34, cur.dpi), top: prc.t + scale(9, cur.dpi), right: strip.l - scale(10, cur.dpi), bottom: prc.t + scale(27, cur.dpi) }, TEXT_PRI, DT_LEFT);
                    draw_text(surf.dc, cur.fonts.small, subs[i], RECT { left: prc.l + scale(34, cur.dpi), top: prc.t + scale(28, cur.dpi), right: strip.l - scale(10, cur.dpi), bottom: prc.b - scale(8, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }
            }
            2 => {
                draw_text(surf.dc, cur.fonts.title, "Персонажи", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.joker_row.b, BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_joker, cur.tog_anim[6], cur.pressed == HoverTarget::Toggle(6), cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Джокер", RECT { left: lay.mx, top: lay.joker_row.t + scale(4, cur.dpi), right: lay.joker_desc_rc.r, bottom: lay.joker_row.t + scale(22, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, if settings.joker_mode { "Ловит дроп, можно таскать и кидать" } else { "Включите, чтобы настроить мем-пак" }, lay.joker_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                if settings.joker_mode {
                    let pf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::JokerPackBtn, &cur);
                    fill_round(buf, uw, uh, lay.joker_pack_btn, pf, if cur.hover == HoverTarget::JokerPackBtn { BORDER_RIM } else { BORDER_CTRL }, sc(5));
                    draw_text(surf.dc, cur.fonts.small, "Папка", lay.joker_pack_btn.to_rect(), TEXT_PRI, DT_CENTER);
                    let rf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::JokerReloadBtn, &cur);
                    fill_round(buf, uw, uh, lay.joker_reload_btn, rf, if cur.hover == HoverTarget::JokerReloadBtn { BORDER_RIM } else { BORDER_CTRL }, sc(5));
                    let pc = ui::joker_pack_count();
                    let rl = if pc == 0 { "Обновить".to_string() } else { format!("Обновить ({pc}/5)") };
                    draw_text(surf.dc, cur.fonts.small, &rl, lay.joker_reload_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                }

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.dancer_row.b, BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_dancer, cur.tog_anim[9], cur.pressed == HoverTarget::Toggle(9), cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Танцоры в углу", RECT { left: lay.mx, top: lay.dancer_row.t + scale(4, cur.dpi), right: lay.tog_dancer.l - scale(8, cur.dpi), bottom: lay.dancer_row.t + scale(22, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "Синхронизация GIF под BPM и пауза", RECT { left: lay.mx, top: lay.dancer_row.t + scale(24, cur.dpi), right: lay.tog_dancer.l - scale(8, cur.dpi), bottom: lay.dancer_row.b - scale(2, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                if settings.dancer_mode {
                    let entries = ui::dancer_library_entries();
                    let active_ids = ui::active_dancer_ids();
                    let total_items = BUILTIN_HEROES.len() + entries.len();
                    let (page, pages) = clamped_hero_page(cur.hero_page, total_items);
                    draw_text(surf.dc, cur.fonts.small, &format!("Библиотека ({} из {total_items})", active_ids.len()), lay.dancer_lib_lbl_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                    if pages > 1 {
                        let pf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::DancerPagePrev, &cur);
                        fill_round(buf, uw, uh, lay.dancer_page_prev, pf, BORDER_CTRL, sc(4));
                        draw_icon(buf, (uw, uh), IconId::ChevronLeft, ((lay.dancer_page_prev.l + lay.dancer_page_prev.r) / 2, (lay.dancer_page_prev.t + lay.dancer_page_prev.b) / 2), scale(11, cur.dpi), TEXT_PRI, 0.92);
                        draw_text(surf.dc, cur.fonts.small, &format!("{}/{}", page + 1, pages), lay.dancer_page_lbl_rc.to_rect(), TEXT_MUTED, DT_CENTER);
                        let nf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::DancerPageNext, &cur);
                        fill_round(buf, uw, uh, lay.dancer_page_next, nf, BORDER_CTRL, sc(4));
                        draw_icon(buf, (uw, uh), IconId::ChevronRight, ((lay.dancer_page_next.l + lay.dancer_page_next.r) / 2, (lay.dancer_page_next.t + lay.dancer_page_next.b) / 2), scale(11, cur.dpi), TEXT_PRI, 0.92);
                    }
                    let sf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::DancerSideBtn, &cur);
                    fill_round(buf, uw, uh, lay.dancer_side_btn, sf, BORDER_CTRL, sc(5));
                    draw_text(surf.dc, cur.fonts.small, if settings.dancer_side == DancerSide::Right { "Угол: справа" } else { "Угол: слева" }, lay.dancer_side_btn.to_rect(), TEXT_PRI, DT_CENTER);
                    let pkf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::DancerPackBtn, &cur);
                    fill_round(buf, uw, uh, lay.dancer_pack_btn, pkf, BORDER_CTRL, sc(5));
                    draw_text(surf.dc, cur.fonts.small, "Папка", lay.dancer_pack_btn.to_rect(), TEXT_PRI, DT_CENTER);
                    let af = btn_fill(ACCENT, ACCENT_HOV, HoverTarget::DancerAddBtn, &cur);
                    fill_round(buf, uw, uh, lay.dancer_add_btn, af, af, sc(5));
                    draw_text(surf.dc, cur.fonts.semi, "Добавить GIF", lay.dancer_add_btn.to_rect(), TEXT_DARK, DT_CENTER);

                    draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.dancer_list_rows[0].t, BORDER);
                    let start_idx = page * HEROES_PER_PAGE;
                    let vis_count = total_items.saturating_sub(start_idx).min(HEROES_PER_PAGE);
                    let cb_sz = scale(15, cur.dpi);
                    for (vis_i, &rc) in lay.dancer_list_rows.iter().enumerate().take(vis_count) {
                        let g_idx = start_idx + vis_i;
                        let (id_str, name, badge, is_custom) = if g_idx < BUILTIN_HEROES.len() {
                            let (k, lbl) = BUILTIN_HEROES[g_idx];
                            (k.hero_id(), lbl, "встроен", false)
                        } else {
                            let e = &entries[g_idx - BUILTIN_HEROES.len()];
                            (e.id.as_str(), e.name.as_str(), "свой", true)
                        };
                        let on = active_ids.iter().any(|x| x == id_str);
                        if cur.hover == HoverTarget::DancerHeroRow(vis_i) {
                            fill_rect_solid(buf, uw, uh, rc, BAY_BG, 1.0);
                        }
                        draw_hrule(buf, uw, uh, rc.l, rc.r, rc.b, BORDER);
                        let cb_t = rc.t + (rc.h() - cb_sz) / 2;
                        let cb = BoxRc { l: rc.l + scale(4, cur.dpi), t: cb_t, r: rc.l + scale(4, cur.dpi) + cb_sz, b: cb_t + cb_sz };
                        fill_round(buf, uw, uh, cb, if on { ACCENT } else { BG_TOP }, if on { ACCENT } else { BORDER_CTRL }, sc(3));
                        if on {
                            draw_check_mark(buf, uw, uh, cb, TEXT_DARK);
                        }
                        let th_sz = scale(20, cur.dpi);
                        let th_x = cb.r + scale(10, cur.dpi);
                        let th_y = rc.t + (rc.h() - th_sz) / 2;
                        fill_round(buf, uw, uh, BoxRc { l: th_x - 2, t: th_y - 2, r: th_x + th_sz + 2, b: th_y + th_sz + 2 }, PREVIEW_BG, BORDER_SOFT_COL, sc(4));
                        draw_hero_thumb_20(buf, uw, uh, id_str, th_x, th_y, th_sz);

                        let (sel_rc, badge_rc, del_opt) = hero_row_parts(rc, cur.dpi, is_custom);
                        draw_text(surf.dc, if on { cur.fonts.semi } else { cur.fonts.reg }, name, RECT { left: th_x + th_sz + scale(10, cur.dpi), top: sel_rc.t, right: sel_rc.r, bottom: sel_rc.b }, if on { TEXT_PRI } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);
                        fill_round(buf, uw, uh, badge_rc, BAY_BG, BORDER_SOFT_COL, sc(4));
                        draw_text(surf.dc, cur.fonts.small, badge, badge_rc.to_rect(), TEXT_MUTED, DT_CENTER);
                        if let Some(drc) = del_opt {
                            let conf = cur.confirm_del_vis == vis_i as i32;
                            let dhov = cur.hover == HoverTarget::DancerHeroDel(vis_i);
                            fill_round(buf, uw, uh, drc, if conf { EXIT_FILL } else if dhov { EXIT_BG_HOVER } else { BAY_BG }, if conf || dhov { EXIT_BORDER_HOVER } else { BORDER_CTRL }, sc(4));
                            if conf {
                                draw_text(surf.dc, cur.fonts.small, "Точно?", drc.to_rect(), TEXT_PRI, DT_CENTER);
                            } else {
                                draw_icon(
                                    buf,
                                    (uw, uh),
                                    IconId::CloseSm,
                                    ((drc.l + drc.r) / 2, (drc.t + drc.b) / 2),
                                    scale(12, cur.dpi),
                                    if dhov { EXIT_TEXT } else { TEXT_MUTED },
                                    0.95,
                                );
                            }
                        }
                    }
                    let sm = dancer::status_text();
                    draw_text(surf.dc, cur.fonts.small, if sm.is_empty() { "Перетащите GIF прямо в окно настроек или нажмите «Добавить GIF»" } else { sm.as_str() }, lay.dancer_status_rc.to_rect(), if sm.is_empty() { TEXT_MUTED } else { ACCENT_HOV }, DT_LEFT | DT_END_ELLIPSIS);
                }
            }
            3 => {
                draw_text(surf.dc, cur.fonts.title, "Текст песен", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "LRCLIB без ключа", lay.h1_note_rc.to_rect(), TEXT_MUTED, DT_RIGHT);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_lyrics.b, BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_lyrics, cur.tog_anim[4], cur.pressed == HoverTarget::Toggle(4), cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Синхронный текст треков", RECT { left: lay.mx, top: lay.tog_lyrics.t + scale(3, cur.dpi), right: lay.tog_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_lyrics.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "Автопоиск текста и дисковый кэш до 30 дней", lay.lyrics_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                if settings.show_lyrics {
                    draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_living_lyrics.b, BORDER);
                    draw_toggle_pult(buf, (uw, uh), lay.tog_living_lyrics, cur.tog_anim[15], cur.pressed == HoverTarget::Toggle(15), cur.dpi);
                    draw_text(surf.dc, cur.fonts.reg, "Живая типографика", RECT { left: lay.mx, top: lay.tog_living_lyrics.t + scale(3, cur.dpi), right: lay.tog_living_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_living_lyrics.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT);
                    draw_text(surf.dc, cur.fonts.small, "Анимация слов и цветок-мандала в проигрышах", RECT { left: lay.mx, top: lay.tog_living_lyrics.t + scale(23, cur.dpi), right: lay.tog_living_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_living_lyrics.b - scale(2, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                    draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.offset_row.b, BORDER);
                    let active_app = ui::active_media_app_name();
                    let off_ms = settings.effective_lyrics_offset_ms(&active_app);
                    let app_lbl = if active_app.trim().is_empty() { "Сдвиг (общий)".to_string() } else { format!("Сдвиг для {active_app}") };
                    draw_text(surf.dc, cur.fonts.reg, &app_lbl, RECT { left: lay.mx, top: lay.offset_row.t + scale(3, cur.dpi), right: lay.offset_box.l - scale(10, cur.dpi), bottom: lay.offset_row.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.fonts.small, "Колёсико меняет на 0.1 с, двойной клик сбрасывает", RECT { left: lay.mx, top: lay.offset_row.t + scale(23, cur.dpi), right: lay.offset_box.l - scale(10, cur.dpi), bottom: lay.offset_row.b - scale(2, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                    fill_round(buf, uw, uh, lay.offset_box, BAY_BG, BORDER_CTRL, sc(5));
                    let mf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::OffsetMinus, &cur);
                    fill_round(buf, uw, uh, BoxRc { l: lay.offset_minus.l + 1, t: lay.offset_minus.t + 1, r: lay.offset_minus.r, b: lay.offset_minus.b - 1 }, mf, BORDER_SOFT_COL, sc(4));
                    draw_icon(buf, (uw, uh), IconId::ChevronLeft, ((lay.offset_minus.l + lay.offset_minus.r) / 2, (lay.offset_minus.t + lay.offset_minus.b) / 2), scale(11, cur.dpi), TEXT_PRI, 0.95);
                    let pf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::OffsetPlus, &cur);
                    fill_round(buf, uw, uh, BoxRc { l: lay.offset_plus.l, t: lay.offset_plus.t + 1, r: lay.offset_plus.r - 1, b: lay.offset_plus.b - 1 }, pf, BORDER_SOFT_COL, sc(4));
                    draw_icon(buf, (uw, uh), IconId::ChevronRight, ((lay.offset_plus.l + lay.offset_plus.r) / 2, (lay.offset_plus.t + lay.offset_plus.b) / 2), scale(11, cur.dpi), TEXT_PRI, 0.95);
                    draw_text(surf.dc, cur.fonts.semi, &fmt_offset(off_ms), RECT { left: lay.offset_minus.r, top: lay.offset_box.t, right: lay.offset_plus.l, bottom: lay.offset_box.b }, TEXT_PRI, DT_CENTER);

                    let ovs = ui::current_lyrics_offsets_list();
                    if ovs.is_empty() {
                        draw_text(surf.dc, cur.fonts.small, "Персональных сдвигов нет", lay.lyrics_status_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                    } else {
                        for (i, (app, ms)) in ovs.iter().take(MAX_OFFSET_CHIPS).enumerate() {
                            let cf = btn_fill(BAY_BG, EXIT_BG_HOVER, HoverTarget::OffsetChip(i), &cur);
                            fill_round(buf, uw, uh, lay.offset_chips[i], cf, BORDER_CTRL, sc(4));
                            draw_text(surf.dc, cur.fonts.small, &format!("{app} {} ×", fmt_offset(*ms)), lay.offset_chips[i].to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                        }
                    }
                    let ccf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::LyricsClearCacheBtn, &cur);
                    fill_round(buf, uw, uh, lay.lyrics_clear_cache_btn, ccf, BORDER_CTRL, sc(5));
                    draw_text(surf.dc, cur.fonts.small, "Очистить кэш", lay.lyrics_clear_cache_btn.to_rect(), TEXT_PRI, DT_CENTER);
                }

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_edge_subtitles.b, BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_edge_subtitles, cur.tog_anim[22], cur.pressed == HoverTarget::Toggle(22), cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Субтитры в Кромке", RECT { left: lay.mx, top: lay.tog_edge_subtitles.t + scale(3, cur.dpi), right: lay.tog_edge_subtitles.r - scale(48, cur.dpi), bottom: lay.tog_edge_subtitles.t + scale(21, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, if settings.show_lyrics { "Можно отключать в играх, сохраняя полосу" } else { "Сначала включите текст треков выше" }, lay.edge_sub_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                // Recessed lyrics preview bay (single brass top rule + subtle bottom rule)
                let lp = lay.lyrics_preview_rc;
                fill_rect_solid(buf, uw, uh, lp, BAY_BG, 1.0);
                draw_hrule(buf, uw, uh, lp.l, lp.r, lp.t, ACCENT);
                draw_hrule(buf, uw, uh, lp.l, lp.r, lp.b, BORDER);
                draw_text(surf.dc, cur.fonts.small, "Предпросмотр", RECT { left: lp.l + scale(14, cur.dpi), top: lp.t + scale(10, cur.dpi), right: lay.lyrics_badge_rc.l - scale(8, cur.dpi), bottom: lp.t + scale(30, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                fill_round(buf, uw, uh, lay.lyrics_badge_rc, BG_TOP, BORDER_SOFT_COL, sc(4));
                draw_text(surf.dc, cur.fonts.small, ui::current_lyrics_status().label(), lay.lyrics_badge_rc.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                let mid_y = (lp.t + lp.b) / 2 + scale(4, cur.dpi);
                if let Some((prev_l, cur_l, next_l)) = ui::current_lyric_preview_lines() {
                    draw_text(surf.dc, cur.fonts.small, &prev_l, RECT { left: lp.l + scale(16, cur.dpi), top: mid_y - scale(30, cur.dpi), right: lp.r - scale(16, cur.dpi), bottom: mid_y - scale(12, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.fonts.semi, &cur_l, RECT { left: lp.l + scale(16, cur.dpi), top: mid_y - scale(11, cur.dpi), right: lp.r - scale(16, cur.dpi), bottom: mid_y + scale(13, cur.dpi) }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.fonts.small, &next_l, RECT { left: lp.l + scale(16, cur.dpi), top: mid_y + scale(14, cur.dpi), right: lp.r - scale(16, cur.dpi), bottom: mid_y + scale(32, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                } else {
                    draw_text(surf.dc, cur.fonts.semi, &media_title, RECT { left: lp.l + scale(16, cur.dpi), top: mid_y - scale(26, cur.dpi), right: lp.r - scale(16, cur.dpi), bottom: mid_y - scale(6, cur.dpi) }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.fonts.small, if settings.show_lyrics { "Текст не найден, повторите поиск в LRCLIB" } else { "Включите текст треков выше" }, RECT { left: lp.l + scale(16, cur.dpi), top: mid_y - scale(4, cur.dpi), right: lp.r - scale(16, cur.dpi), bottom: mid_y + scale(14, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                    if settings.show_lyrics {
                        let rf = btn_fill(BG_TOP, ELEV_BG, HoverTarget::LyricsRetryBtn, &cur);
                        fill_round(buf, uw, uh, lay.lyrics_retry_btn, rf, BORDER_CTRL, sc(5));
                        draw_icon(buf, (uw, uh), IconId::Refresh, (lay.lyrics_retry_btn.l + scale(16, cur.dpi), (lay.lyrics_retry_btn.t + lay.lyrics_retry_btn.b) / 2), scale(12, cur.dpi), TEXT_PRI, 0.92);
                        draw_text(surf.dc, cur.fonts.small, "Повторить поиск", RECT { left: lay.lyrics_retry_btn.l + scale(22, cur.dpi), top: lay.lyrics_retry_btn.t, right: lay.lyrics_retry_btn.r - scale(6, cur.dpi), bottom: lay.lyrics_retry_btn.b }, TEXT_PRI, DT_CENTER);
                    }
                }
            }
            4 => {
                let (bridge_cached, edge_mon_cached) = cached_tab4_labels();
                draw_text(surf.dc, cur.fonts.title, "Окно и источники", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "Форма виджета", lay.form_grp_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                let form_plate = draw_seg_bar(buf, (uw, uh), lay.forms_bar, &lay.forms, cur.form_anim, cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Тип окна", RECT { left: lay.mx, top: lay.form_row.t + scale(2, cur.dpi), right: lay.forms_bar.l - scale(10, cur.dpi), bottom: lay.form_row.t + scale(19, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, settings.window_form.desc(), lay.form_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_seg_labels(surf.dc, cur.fonts, SegTextSpec { plate: form_plate, rects: &lay.forms, labels: &["Карточка", "Остров", "Кромка"], compact: false, settled_idx: settled_index(cur.form_anim, 3) });

                match settings.window_form {
                    WindowForm::Card => {
                        draw_toggle_pult(buf, (uw, uh), lay.tog_dock, cur.tog_anim[18], cur.pressed == HoverTarget::Toggle(18), cur.dpi);
                        draw_text(surf.dc, cur.fonts.reg, "Магнит к окну активного плеера", RECT { left: lay.mx, top: lay.tog_dock.t, right: lay.tog_dock.r - scale(48, cur.dpi), bottom: lay.tog_dock.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                    }
                    WindowForm::DynamicIsland => {
                        draw_text(surf.dc, cur.fonts.reg, "Положение острова", RECT { left: lay.mx, top: lay.reset_island_btn.t, right: lay.reset_island_btn.l - scale(10, cur.dpi), bottom: lay.reset_island_btn.b }, TEXT_PRI, DT_LEFT);
                        let rf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::ResetIslandBtn, &cur);
                        fill_round(buf, uw, uh, lay.reset_island_btn, rf, BORDER_CTRL, sc(5));
                        draw_text(surf.dc, cur.fonts.small, "Вернуть в верхний центр", lay.reset_island_btn.to_rect(), TEXT_PRI, DT_CENTER);
                    }
                    WindowForm::EdgeAura => {
                        let i_frac = ((settings.edge_intensity_pct as f32 - 20.0) / 140.0).clamp(0.0, 1.0);
                        let h_frac = ((settings.edge_height_px as f32 - 12.0) / 44.0).clamp(0.0, 1.0);
                        draw_text(surf.dc, cur.fonts.small, &format!("Интенсивность: {}%", settings.edge_intensity_pct), lay.edge_int_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
                        draw_text(surf.dc, cur.fonts.small, &format!("Высота полосы: {} px", settings.edge_height_px), lay.edge_h_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
                        draw_slider_pult(buf, (uw, uh), lay.edge_int_slider, i_frac, cur.drag == DragTarget::EdgeIntensity || cur.hover == HoverTarget::EdgeIntSlider, cur.dpi);
                        draw_slider_pult(buf, (uw, uh), lay.edge_h_slider, h_frac, cur.drag == DragTarget::EdgeHeight || cur.hover == HoverTarget::EdgeHeightSlider, cur.dpi);
                        let edge_plate = draw_seg_bar(buf, (uw, uh), lay.edge_presets_bar, &lay.edge_presets, cur.edge_anim, cur.dpi);
                        let edge_labels = [EDGE_VALS[0].label(), EDGE_VALS[1].label(), EDGE_VALS[2].label()];
                        draw_seg_labels(surf.dc, cur.fonts, SegTextSpec { plate: edge_plate, rects: &lay.edge_presets, labels: &edge_labels, compact: true, settled_idx: settled_index(cur.edge_anim, 3) });
                        let mf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::EdgeMonBox, &cur);
                        fill_round(buf, uw, uh, lay.edge_mon_box, mf, BORDER_CTRL, sc(5));
                        draw_text(surf.dc, cur.fonts.small, &edge_mon_cached, lay.edge_mon_box.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    }
                }

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.src_grp_rc.t - scale(5, cur.dpi), BORDER);
                draw_text(surf.dc, cur.fonts.small, "Источник и мост", lay.src_grp_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                let src_plate = draw_seg_bar(buf, (uw, uh), lay.source_presets_bar, &lay.source_presets, cur.src_anim, cur.dpi);
                let src_labels = [SRC_VALS[0].label(), SRC_VALS[1].label(), SRC_VALS[2].label()];
                draw_seg_labels(surf.dc, cur.fonts, SegTextSpec { plate: src_plate, rects: &lay.source_presets, labels: &src_labels, compact: true, settled_idx: settled_index(cur.src_anim, 3) });
                fill_round(buf, uw, uh, lay.source_box, BAY_BG, BORDER_CTRL, sc(5));
                draw_icon(buf, (uw, uh), IconId::ChevronLeft, ((lay.source_prev.l + lay.source_prev.r) / 2, (lay.source_prev.t + lay.source_prev.b) / 2), scale(11, cur.dpi), TEXT_MUTED, 0.95);
                draw_icon(buf, (uw, uh), IconId::ChevronRight, ((lay.source_next.l + lay.source_next.r) / 2, (lay.source_next.t + lay.source_next.b) / 2), scale(11, cur.dpi), TEXT_MUTED, 0.95);
                let src_txt = if settings.preferred_source.is_empty() {
                    match settings.source_filter {
                        SourceFilter::Auto => "Все (авто)",
                        SourceFilter::MusicOnly => "Музыкальные плееры",
                        SourceFilter::VideoOnly => "Браузеры / видео",
                    }
                } else {
                    settings.preferred_source.as_str()
                };
                draw_text(surf.dc, cur.fonts.small, src_txt, RECT { left: lay.source_prev.r, top: lay.source_box.t, right: lay.source_next.l, bottom: lay.source_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);

                draw_toggle_pult(buf, (uw, uh), lay.tog_bridge, cur.tog_anim[23], cur.pressed == HoverTarget::Toggle(23), cur.dpi);
                let bw = measure_text_w(surf.dc, cur.fonts.reg, "Мост браузера ");
                draw_text(surf.dc, cur.fonts.reg, "Мост браузера", RECT { left: lay.mx, top: lay.tog_bridge.t + scale(1, cur.dpi), right: lay.mx + bw + scale(4, cur.dpi), bottom: lay.tog_bridge.t + scale(19, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.mono, "127.0.0.1:47321", RECT { left: lay.mx + bw + scale(2, cur.dpi), top: lay.tog_bridge.t + scale(2, cur.dpi), right: lay.bridge_ext_btn.l - scale(6, cur.dpi), bottom: lay.tog_bridge.t + scale(19, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                let b_lbl = if settings.bridge_enabled { bridge_cached.as_str() } else { "Мост выключен" };
                draw_text(surf.dc, cur.fonts.small, b_lbl, lay.bridge_status_rc.to_rect(), if settings.bridge_enabled { TEXT_MUTED } else { TEXT_DISABLED }, DT_LEFT | DT_END_ELLIPSIS);
                let ef = btn_fill(BAY_BG, ELEV_BG, HoverTarget::BridgeExtBtn, &cur);
                fill_round(buf, uw, uh, lay.bridge_ext_btn, ef, BORDER_CTRL, sc(5));
                draw_text(surf.dc, cur.fonts.small, "Расширение", lay.bridge_ext_btn.to_rect(), TEXT_PRI, DT_CENTER);

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.win_grp_rc.t - scale(5, cur.dpi), BORDER);
                draw_text(surf.dc, cur.fonts.small, "Поведение и FPS", lay.win_grp_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                let pairs: [(BoxRc, usize, &str); 6] = [
                    (lay.tog_autohide, 11, "Показывать в играх"),
                    (lay.tog_min_restore, 24, "Звук в свёрнутом плеере"),
                    (lay.tog_topmost, 2, "Поверх всех окон"),
                    (lay.tog_mini, 1, "Мини-режим"),
                    (lay.tog_media, 0, "Название трека"),
                    (lay.tog_media_ctrl, 12, "Кнопки плеера"),
                ];
                for (rc, ti, lbl) in pairs {
                    draw_toggle_pult(buf, (uw, uh), rc, cur.tog_anim[ti], cur.pressed == HoverTarget::Toggle(ti), cur.dpi);
                    draw_text(surf.dc, cur.fonts.small, lbl, RECT { left: rc.l, top: rc.t, right: rc.r - scale(42, cur.dpi), bottom: rc.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.fonts.small, "FPS стол", lay.desk_fps_lbl.to_rect(), TEXT_PRI, DT_LEFT);
                let dfps_plate = draw_seg_bar(buf, (uw, uh), lay.desk_fps_bar, &lay.desk_fps_btns, cur.desk_fps_anim, cur.dpi);
                draw_seg_labels(surf.dc, cur.fonts, SegTextSpec { plate: dfps_plate, rects: &lay.desk_fps_btns, labels: &["15", "30", "60", "Макс"], compact: true, settled_idx: settled_index(cur.desk_fps_anim, 4) });
                draw_text(surf.dc, cur.fonts.small, "FPS игры", lay.fs_fps_lbl.to_rect(), TEXT_PRI, DT_LEFT);
                let ffps_plate = draw_seg_bar(buf, (uw, uh), lay.fs_fps_bar, &lay.fs_fps_btns, cur.fs_fps_anim, cur.dpi);
                draw_seg_labels(surf.dc, cur.fonts, SegTextSpec { plate: ffps_plate, rects: &lay.fs_fps_btns, labels: &["15", "30", "60", "Макс"], compact: true, settled_idx: settled_index(cur.fs_fps_anim, 4) });

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.uiaccess_row.t - scale(2, cur.dpi), BORDER);
                let uia_on = updater::is_uiaccess_active();
                let uia_lbl = if uia_on {
                    "UIAccess для полноэкранных игр (Band 2)".to_string()
                } else {
                    let uia_msg = updater::uiaccess_status_message();
                    if uia_msg.is_empty() {
                        "UIAccess для полноэкранных игр (Band 2)".to_string()
                    } else {
                        format!("UIAccess: {uia_msg}")
                    }
                };
                draw_text(surf.dc, cur.fonts.reg, &uia_lbl, RECT { left: lay.mx, top: lay.uiaccess_row.t, right: lay.uiaccess_btn.l - scale(8, cur.dpi), bottom: lay.uiaccess_row.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let ufill = if uia_on { ELEV_BG } else { btn_fill(ACCENT, ACCENT_HOV, HoverTarget::UiAccessBtn, &cur) };
                let ubd = if uia_on { BORDER_SOFT_COL } else { ufill };
                fill_round(buf, uw, uh, lay.uiaccess_btn, ufill, ubd, sc(5));
                draw_text(surf.dc, cur.fonts.small, if uia_on { "Активен" } else { "Включить" }, lay.uiaccess_btn.to_rect(), if uia_on { GREEN } else { TEXT_DARK }, DT_CENTER);
            }
            5 => {
                draw_text(surf.dc, cur.fonts.title, "Горячие клавиши", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                let rf_col = if cur.hover == HoverTarget::HotkeyResetBtn { ACCENT_HOV } else { ACCENT };
                draw_text(surf.dc, cur.fonts.reg, "Сбросить", lay.hk_reset_btn.to_rect(), rf_col, DT_RIGHT);
                let rlw = measure_text_w(surf.dc, cur.fonts.reg, "Сбросить");
                draw_hrule(buf, uw, uh, lay.hk_reset_btn.r - rlw, lay.hk_reset_btn.r, lay.hk_reset_btn.b - scale(3, cur.dpi), rf_col);

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_hk_global.b, BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_hk_global, cur.tog_anim[19], cur.pressed == HoverTarget::Toggle(19), cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Глобальные горячие клавиши", RECT { left: lay.mx, top: lay.tog_hk_global.t, right: lay.tog_hk_global.r - scale(48, cur.dpi), bottom: lay.tog_hk_global.b }, TEXT_PRI, DT_LEFT);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.tog_hk_safe.b, BORDER);
                draw_toggle_pult(buf, (uw, uh), lay.tog_hk_safe, cur.tog_anim[21], cur.pressed == HoverTarget::Toggle(21), cur.dpi);
                draw_text(surf.dc, cur.fonts.reg, "Только с Ctrl, Alt или Win (не мешать вводу)", RECT { left: lay.mx, top: lay.tog_hk_safe.t, right: lay.tog_hk_safe.r - scale(48, cur.dpi), bottom: lay.tog_hk_safe.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let link_txt = "Работа в полноэкранном режиме настраивается во вкладке «Окно»";
                let lcol = if cur.hover == HoverTarget::HkFsLink { ACCENT_HOV } else { ACCENT };
                draw_text(surf.dc, cur.fonts.small, link_txt, lay.tog_hk_fs.to_rect(), lcol, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.fonts.small, "Воспроизведение", lay.hk_hdr0_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.fonts.small, "Визуал и окно", lay.hk_hdr1_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.hk_hdr0_rc.b + 1, BORDER);
                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.hk_hdr1_rc.b + 1, BORDER);

                for (i, &rc) in lay.hk_rows.iter().enumerate() {
                    let action = HotkeyAction::ALL[i];
                    let cap = cur.capturing_hk == i as i32;
                    let hov = cur.hover == HoverTarget::HotkeyRow(i);
                    let bind = settings.hotkeys.bind(action);
                    let st_reg = ui::hotkey_status(action);
                    if cap {
                        fill_round(buf, uw, uh, rc, ACCENT, ACCENT, sc(4));
                    } else if hov {
                        fill_rect_solid(buf, uw, uh, rc, BAY_BG, 1.0);
                    }
                    draw_hrule(buf, uw, uh, rc.l, rc.r, rc.b, BORDER);
                    if cap {
                        draw_text(surf.dc, cur.fonts.semi, action.label(), RECT { left: rc.l + scale(6, cur.dpi), top: rc.t, right: rc.r - scale(180, cur.dpi), bottom: rc.b }, TEXT_DARK, DT_LEFT);
                        draw_text(surf.dc, cur.fonts.mono, "Нажмите клавишу (Esc / Del)", RECT { left: rc.r - scale(184, cur.dpi), top: rc.t, right: rc.r - scale(6, cur.dpi), bottom: rc.b }, TEXT_DARK, DT_RIGHT);
                    } else {
                        let lbl = if bind.is_bound() { bind.format_label() } else { "Выкл".to_string() };
                        let caps = layout_keycaps(&lbl, rc.r - scale(4, cur.dpi), cur.dpi);
                        let left_edge = caps.first().map(|c| c.1.l).unwrap_or(rc.r);
                        let is_err = matches!(st_reg, RegStatus::Conflict | RegStatus::UnsafeBlocked);
                        let label_r = if is_err {
                            let bw = if matches!(st_reg, RegStatus::UnsafeBlocked) { scale(76, cur.dpi) } else { scale(54, cur.dpi) };
                            let brc = BoxRc { l: left_edge - scale(6, cur.dpi) - bw, t: rc.t + scale(3, cur.dpi), r: left_edge - scale(6, cur.dpi), b: rc.b - scale(3, cur.dpi) };
                            fill_round(buf, uw, uh, brc, EXIT_BG, EXIT_BORDER, sc(4));
                            draw_text(surf.dc, cur.fonts.small, if matches!(st_reg, RegStatus::UnsafeBlocked) { "Нужен мод." } else { "Занята" }, brc.to_rect(), EXIT_TEXT, DT_CENTER);
                            brc.l - scale(6, cur.dpi)
                        } else {
                            left_edge - scale(8, cur.dpi)
                        };
                        draw_text(surf.dc, cur.fonts.reg, action.label(), RECT { left: rc.l + scale(4, cur.dpi), top: rc.t, right: label_r.max(rc.l + 40), bottom: rc.b }, if settings.hotkeys.global_enabled { TEXT_PRI } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);
                        for (tok, kr) in caps {
                            let krc = BoxRc { l: kr.l, t: rc.t + scale(3, cur.dpi), r: kr.r, b: rc.b - scale(3, cur.dpi) };
                            fill_round(buf, uw, uh, krc, ELEV_BG, if is_err { EXIT_BORDER_HOVER } else { BORDER_CTRL }, sc(4));
                            draw_hrule(buf, uw, uh, krc.l + 2, krc.r - 2, krc.b - 1, BG_TOP);
                            draw_text(surf.dc, cur.fonts.mono, tok, krc.to_rect(), if matches!(st_reg, RegStatus::Disabled | RegStatus::Unbound) { TEXT_MUTED } else { TEXT_PRI }, DT_CENTER);
                        }
                    }
                }
            }
            _ => {
                let snap = updater::snapshot();
                let ready = matches!(snap.status, UpdateStatus::Available { .. });
                draw_text(surf.dc, cur.fonts.title, "Обновления и резервная копия", lay.h1_rc.to_rect(), TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.fonts.title, &format!("PulseScope v{}", snap.current), lay.update_ver_rc.to_rect(), TEXT_PRI, DT_LEFT);
                let (st_line, notes_line, st_col) = match &snap.status {
                    UpdateStatus::Idle => (
                        "Канал Stable, GitHub Releases".to_string(),
                        "Официальные сборки Oleglog/pulsescope\nЦелостность: обязательная проверка SHA256 (fail-closed) перед заменой\nРезервная копия: предыдущий pulsescope.exe сохраняется как .bak\nUIAccess: переподпись при обновлении выполняется автоматически".to_string(),
                        TEXT_MUTED,
                    ),
                    UpdateStatus::Checking => ("Проверка последнего релиза…".to_string(), "Запрос метаданных и SHA256…".to_string(), TEXT_PRI),
                    UpdateStatus::UpToDate { latest } => (format!("Установлена актуальная версия (v{latest})"), "Канал Stable. Повторная проверка доступна в любой момент.".to_string(), GREEN),
                    UpdateStatus::Available { latest, notes, asset_size, .. } => (format!("Найдена v{latest} ({:.1} МБ)", *asset_size as f32 / (1024.0 * 1024.0)), notes.clone(), AMBER),
                    UpdateStatus::Downloading { latest, pct } => (format!("Загрузка v{latest}: {pct}%"), "После проверки SHA256 приложение перезапустится.".to_string(), ACCENT_HOV),
                    UpdateStatus::Installing { latest } => (format!("Установка v{latest}…"), String::new(), ACCENT_HOV),
                    UpdateStatus::Error(err) => (format!("Ошибка: {err}"), "Текущая версия не изменена.".to_string(), EXIT_TEXT),
                };
                draw_text(surf.dc, cur.fonts.small, &st_line, lay.update_status_rc.to_rect(), st_col, DT_LEFT | DT_END_ELLIPSIS);
                let cf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::UpdateCheckBtn, &cur);
                fill_round(buf, uw, uh, lay.update_check_btn, cf, BORDER_CTRL, sc(5));
                draw_text(surf.dc, cur.fonts.reg, "Проверить", lay.update_check_btn.to_rect(), TEXT_PRI, DT_CENTER);
                let ifill = if ready { btn_fill(ACCENT, ACCENT_HOV, HoverTarget::UpdateInstallBtn, &cur) } else { PILL_DISABLED };
                fill_round(buf, uw, uh, lay.update_install_btn, ifill, if ready { ifill } else { BORDER_SOFT_COL }, sc(5));
                draw_text(surf.dc, cur.fonts.semi, if ready { "Установить" } else { "Обновлений нет" }, lay.update_install_btn.to_rect(), if ready { TEXT_DARK } else { TEXT_DISABLED }, DT_CENTER | DT_END_ELLIPSIS);

                fill_round(buf, uw, uh, lay.update_prog_rc, SL_TRACK_BG, SL_TRACK_BD, sc(2));
                if let UpdateStatus::Downloading { pct, .. } = &snap.status {
                    let pr = lay.update_prog_rc.l + ((lay.update_prog_rc.w() as f32 * (*pct as f32 / 100.0)).round() as i32);
                    if pr > lay.update_prog_rc.l + 1 {
                        fill_round(buf, uw, uh, BoxRc { l: lay.update_prog_rc.l, t: lay.update_prog_rc.t, r: pr, b: lay.update_prog_rc.b }, ACCENT, ACCENT, sc(2));
                    }
                } else if matches!(snap.status, UpdateStatus::Installing { .. }) {
                    fill_round(buf, uw, uh, lay.update_prog_rc, ACCENT, ACCENT, sc(2));
                }

                fill_rect_solid(buf, uw, uh, lay.update_info_box, BAY_BG, 1.0);
                draw_hrule(buf, uw, uh, lay.update_info_box.l, lay.update_info_box.r, lay.update_info_box.t, ACCENT);
                draw_hrule(buf, uw, uh, lay.update_info_box.l, lay.update_info_box.r, lay.update_info_box.b, BORDER);
                draw_text_wrap(surf.dc, cur.fonts.small, &notes_line, lay.update_notes_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                let of = btn_fill(BG_TOP, ELEV_BG, HoverTarget::UpdateOpenPageBtn, &cur);
                fill_round(buf, uw, uh, lay.update_open_btn, of, BORDER_CTRL, sc(5));
                draw_icon(
                    buf,
                    (uw, uh),
                    IconId::External,
                    (lay.update_open_btn.r - scale(14, cur.dpi), (lay.update_open_btn.t + lay.update_open_btn.b) / 2),
                    scale(12, cur.dpi),
                    TEXT_MUTED,
                    0.95,
                );
                draw_text(
                    surf.dc,
                    cur.fonts.small,
                    "Открыть релизы GitHub",
                    RECT {
                        left: lay.update_open_btn.l + scale(8, cur.dpi),
                        top: lay.update_open_btn.t,
                        right: lay.update_open_btn.r - scale(26, cur.dpi),
                        bottom: lay.update_open_btn.b,
                    },
                    TEXT_PRI,
                    DT_CENTER,
                );
                draw_text(surf.dc, cur.fonts.small, "Перед заменой проверяется SHA256 и создаётся копия .bak", lay.update_hint_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                draw_hrule(buf, uw, uh, lay.mx, lay.mr, lay.backup_grp_rc.t - scale(6, cur.dpi), BORDER);
                draw_text(surf.dc, cur.fonts.small, "Перенос конфигурации", lay.backup_grp_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                let bstat = backup_status();
                draw_text_wrap(surf.dc, cur.fonts.small, if bstat.is_empty() { "Резервная копия JSON (токен моста исключается)" } else { bstat.as_str() }, lay.backup_status_rc.to_rect(), if bstat.starts_with("Ошибка") { EXIT_TEXT } else { TEXT_MUTED }, DT_LEFT);
                for (rc, lbl, target) in [
                    (lay.export_btn, "Экспорт", HoverTarget::ExportBtn),
                    (lay.import_btn, "Импорт", HoverTarget::ImportBtn),
                    (lay.open_data_btn, "Папка", HoverTarget::OpenDataBtn),
                ] {
                    fill_round(buf, uw, uh, rc, btn_fill(BAY_BG, ELEV_BG, target, &cur), BORDER_CTRL, sc(5));
                    draw_text(surf.dc, cur.fonts.small, lbl, rc.to_rect(), TEXT_PRI, DT_CENTER);
                }
            }
        }

        // Apply crisp directional slide + fade on tab switch (left pane only!)
        if cur.tab_trans_t > 0.008 && !a11y::is_reduced_motion() {
            apply_tab_transition(
                buf,
                (uw, uh),
                BoxRc { l: 0, t: lay.body_t, r: lay.main_r, b: h },
                cur.tab_trans_t,
                cur.tab_dir,
            );
        }

        // 3. Header + Top horizontal tab strip (drawn above left pane!)
        fill_rect_solid(buf, uw, uh, BoxRc { l: 0, t: 0, r: w, b: lay.body_t }, BAR_BG, 1.0);
        draw_hrule(buf, uw, uh, 0, w, lay.header_h, BORDER);
        draw_hrule(buf, uw, uh, 0, w, lay.body_t, BORDER);
        draw_brand_mark(buf, (uw, uh), (scale(18, cur.dpi), (lay.header_h - scale(14, cur.dpi)) / 2), cur.vu_phase, live_on, cur.pulse_energy, cur.dpi);
        let tw_name = measure_text_w(surf.dc, cur.fonts.semi, "PulseScope");
        draw_text(surf.dc, cur.fonts.semi, "PulseScope", RECT { left: scale(44, cur.dpi), top: 0, right: scale(44, cur.dpi) + tw_name + scale(6, cur.dpi), bottom: lay.header_h }, TEXT_PRI, DT_LEFT);
        draw_text(surf.dc, cur.fonts.small, concat!("v", env!("CARGO_PKG_VERSION")), RECT { left: scale(44, cur.dpi) + tw_name + scale(8, cur.dpi), top: 0, right: scale(44, cur.dpi) + tw_name + scale(66, cur.dpi), bottom: lay.header_h }, TEXT_MUTED, DT_LEFT);

        // Header signal status button
        let sig_hov = cur.hover == HoverTarget::InspSignalBtn;
        fill_round(buf, uw, uh, lay.signal_btn, if sig_hov { ELEV_BG } else { BAY_BG }, if sig_hov { BORDER_CTRL } else { BORDER }, sc(4));
        fill_circle(buf, uw, uh, ((lay.signal_btn.l + scale(11, cur.dpi)) as f32, (lay.signal_btn.t + lay.signal_btn.b) as f32 * 0.5), sc(3), if live_on { GREEN } else { AMBER }, if live_on { GREEN } else { AMBER });
        draw_text(surf.dc, cur.fonts.small, if live_on { "Сигнал активен" } else { "Пауза сигнала" }, RECT { left: lay.signal_btn.l + scale(20, cur.dpi), top: lay.signal_btn.t, right: lay.signal_btn.r - scale(6, cur.dpi), bottom: lay.signal_btn.b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

        // Caption buttons
        for (rc, target, ic) in [
            (lay.min_btn, HoverTarget::Minimize, IconId::WinMin),
            (lay.max_btn, HoverTarget::Maximize, if cur.maximized { IconId::WinRestore } else { IconId::WinMax }),
        ] {
            let f = btn_fill(BAR_BG, ELEV_BG, target, &cur);
            if cur.hover == target || cur.pressed == target {
                fill_round(buf, uw, uh, rc, f, f, sc(5));
            }
            draw_icon(buf, (uw, uh), ic, ((rc.l + rc.r) / 2, (rc.t + rc.b) / 2), scale(13, cur.dpi), if cur.hover == target { TEXT_PRI } else { TEXT_MUTED }, 0.95);
        }
        let chov = cur.hover == HoverTarget::Close || cur.pressed == HoverTarget::Close;
        if chov {
            fill_round(buf, uw, uh, lay.close_btn, EXIT_BG_HOVER, EXIT_BORDER_HOVER, sc(5));
        }
        draw_icon(buf, (uw, uh), IconId::WinClose, ((lay.close_btn.l + lay.close_btn.r) / 2, (lay.close_btn.t + lay.close_btn.b) / 2), scale(13, cur.dpi), if chov { EXIT_TEXT } else { TEXT_MUTED }, 0.95);

        // Top horizontal tabs + gliding brass underline
        let tab_names = ["Сцена", "Цвет", "Герои", "Текст", "Окно", "Клавиши", "Обновления"];
        for (i, (&trc, name)) in lay.tabs.iter().zip(tab_names.iter()).enumerate() {
            let on = cur.active_tab == i;
            let hov = cur.hover == HoverTarget::Tab(i);
            let col = if on || hov { TEXT_PRI } else { TEXT_MUTED };
            let ic_col = if on { ACCENT } else { col };
            draw_icon(buf, (uw, uh), IconId::for_tab(i), (trc.l + scale(14, cur.dpi), (trc.t + trc.b) / 2), scale(13, cur.dpi), ic_col, 0.96);
            draw_text(surf.dc, if on { cur.fonts.semi } else { cur.fonts.reg }, name, RECT { left: trc.l + scale(25, cur.dpi), top: trc.t, right: trc.r - scale(4, cur.dpi), bottom: trc.b }, col, DT_LEFT | DT_END_ELLIPSIS);
        }
        // Interpolate gliding underline X & width across variable-width tabs
        let ti = cur.tab_anim.clamp(0.0, (TAB_COUNT - 1) as f32);
        let i0 = ti.floor() as usize;
        let i1 = (i0 + 1).min(TAB_COUNT - 1);
        let ft = ti - i0 as f32;
        let inset = scale(8, cur.dpi) as f32;
        let ul_l = ((lay.tabs[i0].l as f32 + (lay.tabs[i1].l - lay.tabs[i0].l) as f32 * ft) + inset).round() as i32;
        let ul_r = ((lay.tabs[i0].r as f32 + (lay.tabs[i1].r - lay.tabs[i0].r) as f32 * ft) - inset).round() as i32;
        fill_rect_solid(buf, uw, uh, BoxRc { l: ul_l, t: lay.body_t - scale(2, cur.dpi), r: ul_r.max(ul_l + 8), b: lay.body_t }, ACCENT, 1.0);

        // 4. Persistent Right Live Inspector
        fill_rect_solid(buf, uw, uh, BoxRc { l: lay.insp_l, t: lay.body_t, r: w, b: h }, BAY_BG, 1.0);
        draw_vrule(buf, uw, uh, lay.insp_l, lay.body_t, h, BORDER);
        draw_text(surf.dc, cur.fonts.small, "Предпросмотр", lay.insp_hdr_rc.to_rect(), TEXT_MUTED, DT_LEFT);
        draw_text(surf.dc, cur.fonts.small, &format!("{} FPS", settings.desktop_fps_cap.label()), lay.insp_fps_rc.to_rect(), TEXT_MUTED, DT_RIGHT);

        let amp = if live_on {
            (0.68 * match settings.scene_preset { ScenePreset::Calm => 0.62, ScenePreset::Balanced => 0.94, ScenePreset::Drive => 1.28 } + cur.pulse_energy * 0.55).min(1.35)
        } else {
            0.18
        };
        draw_inspector_preview(
            buf,
            (uw, uh),
            lay.insp_preview_rc,
            &InspectorPreviewSpec {
                mode: settings.mode,
                form: settings.window_form,
                edge_layout: settings.edge_layout,
                palette: settings.palette,
                custom: cov_cols,
                opacity_pct: settings.opacity_pct,
                edge_intensity_pct: settings.edge_intensity_pct,
                edge_height_px: settings.edge_height_px,
                show_subs: settings.edge_show_subtitles && settings.show_lyrics,
                docked: settings.dock_to_player,
                phase: cur.vu_phase,
                amp,
                pulse: cur.pulse_energy,
                dpi: cur.dpi,
            },
        );

        // Stereo VU / Peak Meter
        draw_text(surf.dc, cur.fonts.small, "L", RECT { left: lay.insp_l + scale(16, cur.dpi), top: lay.insp_vu_l.t - scale(3, cur.dpi), right: lay.insp_vu_l.l - 2, bottom: lay.insp_vu_l.b + scale(3, cur.dpi) }, TEXT_MUTED, DT_LEFT);
        draw_text(surf.dc, cur.fonts.small, "R", RECT { left: lay.insp_l + scale(16, cur.dpi), top: lay.insp_vu_r.t - scale(3, cur.dpi), right: lay.insp_vu_r.l - 2, bottom: lay.insp_vu_r.b + scale(3, cur.dpi) }, TEXT_MUTED, DT_LEFT);
        draw_vu_rail(buf, (uw, uh), lay.insp_vu_l, cur.vu_l, cur.vu_peak_l, cur.dpi);
        draw_vu_rail(buf, (uw, uh), lay.insp_vu_r, cur.vu_r, cur.vu_peak_r, cur.dpi);

        draw_text(surf.dc, cur.fonts.semi, &media_title, lay.insp_track_rc.to_rect(), TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
        let sub_line = if live_on {
            format!("{media_app}, играет сейчас")
        } else {
            format!("{media_app}, на паузе")
        };
        draw_text(surf.dc, cur.fonts.small, &sub_line, lay.insp_sub_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

        draw_hrule(buf, uw, uh, lay.insp_hdr_rc.l, lay.insp_fps_rc.r, lay.insp_ro[0].t - scale(6, cur.dpi), BORDER);
        let ro_items: [(&str, String); 4] = [
            ("Режим", if settings.adaptive_mood { "Авто 15с".to_string() } else { settings.mode.label().to_string() }),
            ("Палитра", pal_name(settings.palette).to_string()),
            ("Реакция", settings.scene_preset.label().to_string()),
            ("Прозрачность", format!("{}%", settings.opacity_pct)),
        ];
        for (i, (k, v)) in ro_items.iter().enumerate() {
            let rc = lay.insp_ro[i];
            let vc = lerp_rgb(TEXT_PRI, ACCENT_HOV, cur.ro_flash[i].clamp(0.0, 1.0));
            draw_text(surf.dc, cur.fonts.small, k, RECT { left: rc.l, top: rc.t, right: rc.r, bottom: rc.t + scale(14, cur.dpi) }, TEXT_MUTED, DT_LEFT);
            draw_text(surf.dc, cur.fonts.semi, v, RECT { left: rc.l, top: rc.t + scale(15, cur.dpi), right: rc.r, bottom: rc.b }, vc, DT_LEFT | DT_END_ELLIPSIS);
        }

        draw_hrule(buf, uw, uh, lay.insp_hdr_rc.l, lay.insp_fps_rc.r, lay.insp_status_widget.t - scale(7, cur.dpi), BORDER);
        let w_on = ui::main_widget_rect().is_some();
        let b_on = settings.bridge_enabled;
        for (rc, on, lbl) in [
            (lay.insp_status_widget, w_on, if w_on { "Виджет виден" } else { "Виджет скрыт" }),
            (lay.insp_status_bridge, b_on, if b_on { "Мост подключён" } else { "Мост выключен" }),
        ] {
            let dc = if on { GREEN } else { TEXT_DISABLED };
            fill_circle(buf, uw, uh, ((rc.l + scale(4, cur.dpi)) as f32, (rc.t + rc.b) as f32 * 0.5), sc(3), dc, dc);
            draw_text(surf.dc, cur.fonts.reg, lbl, RECT { left: rc.l + scale(14, cur.dpi), top: rc.t, right: rc.r, bottom: rc.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
        }

        if cur.toast_t > 0.02 {
            let tmsg = toast_msg();
            if !tmsg.is_empty() {
                let ta = (cur.toast_t / 0.35).min(1.0);
                draw_text(surf.dc, cur.fonts.small, &tmsg, lay.insp_toast_rc.to_rect(), lerp_rgb(BAY_BG, ACCENT_HOV, ta), DT_LEFT | DT_END_ELLIPSIS);
            }
        }

        draw_hrule(buf, uw, uh, lay.insp_hdr_rc.l, lay.insp_fps_rc.r, lay.insp_drop_btn.t - scale(6, cur.dpi), BORDER);
        let df = btn_fill(BAY_BG, ELEV_BG, HoverTarget::InspDropBtn, &cur);
        fill_round(buf, uw, uh, lay.insp_drop_btn, df, if cur.hover == HoverTarget::InspDropBtn { ACCENT } else { BORDER_CTRL }, sc(5));
        draw_text(surf.dc, cur.fonts.small, "Тестовый импульс (дроп)", lay.insp_drop_btn.to_rect(), TEXT_PRI, DT_CENTER);

        let wf = btn_fill(BAY_BG, ELEV_BG, HoverTarget::RailStatus, &cur);
        fill_round(buf, uw, uh, lay.rail_status_btn, wf, if cur.hover == HoverTarget::RailStatus { BORDER_RIM } else { BORDER_CTRL }, sc(5));
        draw_text(surf.dc, cur.fonts.small, if w_on { "Скрыть виджет" } else { "Показать виджет" }, lay.rail_status_btn.to_rect(), TEXT_PRI, DT_CENTER);

        // Hold-to-exit asymmetric button
        draw_hold_exit_btn(buf, (uw, uh), lay.rail_exit_btn, cur.exit_hold_t, cur.hover == HoverTarget::RailExit, cur.dpi);
        let exit_idle_lbl = if cur.confirm_exit { "Подтвердить выход?" } else { "Удерживайте для выхода" };
        draw_text(surf.dc, cur.fonts.small, exit_idle_lbl, lay.rail_exit_btn.to_rect(), EXIT_TEXT, DT_CENTER | DT_END_ELLIPSIS);
        if cur.exit_hold_t > 0.04 {
            let fw = ((lay.rail_exit_btn.w() - 2) as f32 * cur.exit_hold_t.clamp(0.0, 1.0)).round() as i32;
            let saved = SaveDC(surf.dc);
            IntersectClipRect(surf.dc, lay.rail_exit_btn.l + 1, lay.rail_exit_btn.t + 1, lay.rail_exit_btn.l + 1 + fw, lay.rail_exit_btn.b - 1);
            draw_text(surf.dc, cur.fonts.semi, "Отпустите — отмена", lay.rail_exit_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
            RestoreDC(surf.dc, saved);
        }

        // Keyboard focus ring
        if cur.kb_focus_visible && cur.focused != HoverTarget::None {
            if let Some(frc) = target_rect(&lay, cur.focused) {
                draw_focus_ring(buf, uw, uh, frc, cur.dpi);
            }
        }

        // Magnetic dock seam glow
        if cur.dock_glow > 0.02 && cur.dock_side != DockSide::None {
            let seam_x = match cur.dock_side {
                DockSide::Left => w - 2,
                DockSide::Right => 1,
                DockSide::None => 0,
            };
            let a = (cur.dock_glow * 0.92).clamp(0.0, 1.0);
            for y in scale(24, cur.dpi)..(h - scale(24, cur.dpi)) {
                blend_px(buf, uw, uh, seam_x, y, AMBER, a);
            }
        }

        // Outer hardware frame (8px radius windowed, square edge-to-edge maximized)
        let wr = if cur.maximized { 0.0 } else { sc(8).min((w.min(h) as f32) * 0.4) };
        if cur.maximized {
            draw_hrule(buf, uw, uh, 0, w, 0, BORDER_FRAME);
            draw_hrule(buf, uw, uh, 0, w, h - 1, BORDER_FRAME);
            draw_vrule(buf, uw, uh, 0, 0, h, BORDER_FRAME);
            draw_vrule(buf, uw, uh, w - 1, 0, h, BORDER_FRAME);
            for p in buf.iter_mut() {
                *p |= 0xFF00_0000;
            }
        } else {
            let band = (wr.ceil() as i32 + 2).min(w / 2).min(h / 2);
            // Fast straight edges + corner-only SDF (zero sqrt across full frame width)
            draw_hrule(buf, uw, uh, band, w - band, 0, BORDER_FRAME);
            draw_hrule(buf, uw, uh, band, w - band, h - 1, BORDER_FRAME);
            draw_vrule(buf, uw, uh, 0, band, h - band, BORDER_FRAME);
            draw_vrule(buf, uw, uh, w - 1, band, h - band, BORDER_FRAME);
            let hwf = w as f32 * 0.5;
            let hhf = h as f32 * 0.5;
            for (y0, y1) in [(0, band), (h - band, h)] {
                for y in y0..y1 {
                    let fy = y as f32 + 0.5;
                    for (x0, x1) in [(0, band), (w - band, w)] {
                        for x in x0..x1 {
                            let d = sd_round_rect(x as f32 + 0.5, fy, hwf, hhf, hwf - 0.8, hhf - 0.8, wr);
                            if d.abs() < 1.1 {
                                blend_px(buf, uw, uh, x, y, BORDER_FRAME, (1.0 - d.abs() / 1.1).clamp(0.0, 1.0) * 0.92);
                            }
                        }
                    }
                }
            }
            apply_rounded_alpha_premul(buf, uw, uh, wr);
        }

        let size = SIZE { cx: w, cy: h };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(cur.hwnd, screen_dc, ptr::null(), &size, surf.dc, &pt_src, 0, &blend, ULW_ALPHA);
    });

    ReleaseDC(ptr::null_mut(), screen_dc);
}

pub fn is_active_visible() -> bool {
    let cur = st();
    !cur.hwnd.is_null() && cur.visible && !cur.minimized
}

fn step_anim(val: &mut f32, target: f32, k: f32, reduced: bool) -> bool {
    if reduced {
        if (*val - target).abs() > 0.002 {
            *val = target;
            return true;
        }
        return false;
    }
    if (*val - target).abs() > 0.002 {
        *val += (target - *val) * k;
        true
    } else {
        *val = target;
        false
    }
}

pub fn tick_and_draw() {
    if updater::take_exit_request() {
        ui::request_exit();
        return;
    }
    let now = std::time::Instant::now();

    let mut cur = st();
    if cur.hwnd.is_null() || !cur.visible || cur.minimized {
        return;
    }

    let (settings, _) = ui::current_settings_and_sources();
    let reduced = a11y::is_reduced_motion();
    let (mt, ma, mp) = ui::current_media_summary();
    let live_on = mp && !cur.signal_paused;

    let mut has_fast_anim = cur.tab_trans_t > 0.008
        || cur.exit_holding
        || cur.exit_hold_t > 0.005
        || cur.pulse_energy > 0.01
        || (cur.drag == DragTarget::None && cur.dock_glow > 0.01)
        || cur.ro_flash.iter().any(|&f| f > 0.01)
        || (cur.toast_t > 0.0 && cur.toast_t <= 0.40)
        || (cur.tab_anim - cur.active_tab as f32).abs() > 0.002
        || (cur.mode_anim - mode_index(settings.mode) as f32).abs() > 0.002
        || (cur.preset_anim - preset_index(settings.scene_preset) as f32).abs() > 0.002
        || (cur.form_anim - form_index(settings.window_form) as f32).abs() > 0.002
        || (cur.edge_anim - edge_index(settings.edge_layout) as f32).abs() > 0.002
        || (cur.src_anim - src_index(settings.source_filter) as f32).abs() > 0.002
        || (cur.desk_fps_anim - fps_index(settings.desktop_fps_cap) as f32).abs() > 0.002
        || (cur.fs_fps_anim - fps_index(settings.fs_fps_cap) as f32).abs() > 0.002;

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
        if settings.bridge_enabled { 1.0 } else { 0.0 },
        if settings.minimize_temp_restore { 1.0 } else { 0.0 },
    ];
    if !has_fast_anim {
        has_fast_anim = cur.tog_anim.iter().zip(targets.iter()).any(|(&a, &tgt)| (a - tgt).abs() > 0.002);
    }

    let ro_sig = (mode_index(settings.mode), pal_index(settings.palette), preset_index(settings.scene_preset), settings.opacity_pct);
    let mh = media_hash(&mt, &ma, mp);
    let upd_rev = updater::state_rev();
    let immediate = cur.dirty || ro_sig != cur.last_ro_sig || mh != cur.last_media_hash || upd_rev != cur.last_update_rev;

    // Throttle passive paints so Settings never burns CPU at 144-240 Hz alongside DwmFlush().
    if !immediate {
        let elapsed = LAST_PAINT.with(|c| {
            c.get()
                .map(|p| now.duration_since(p))
                .unwrap_or(std::time::Duration::from_secs(1))
        });
        let min_gap = if has_fast_anim {
            std::time::Duration::from_millis(15)
        } else if live_on && !reduced {
            std::time::Duration::from_millis(33)
        } else if cur.toast_t > 0.0 {
            std::time::Duration::from_millis(50)
        } else {
            std::time::Duration::from_millis(120)
        };
        if elapsed < min_gap {
            if cur.pos_dirty {
                cur.pos_dirty = false;
                set_st(cur);
                unsafe {
                    SetWindowPos(cur.hwnd, ptr::null_mut(), cur.win_x, cur.win_y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            return;
        }
    }

    let raw_dt = LAST_TICK.with(|c| {
        let prev = c.get().unwrap_or(now);
        c.set(Some(now));
        now.duration_since(prev).as_secs_f32()
    });
    // Avoid a 70% first-frame jump when waking from idle before an animation starts.
    let dt = if raw_dt > 0.065 {
        0.016
    } else {
        raw_dt.clamp(0.001, 0.05)
    };

    let k = 1.0 - (-24.0 * dt).exp();
    let mut needs_paint = cur.dirty;

    // Detect inspector readout changes -> flash changed tile brass
    if ro_sig != cur.last_ro_sig {
        if ro_sig.0 != cur.last_ro_sig.0 { cur.ro_flash[0] = 1.0; }
        if ro_sig.1 != cur.last_ro_sig.1 { cur.ro_flash[1] = 1.0; }
        if ro_sig.2 != cur.last_ro_sig.2 { cur.ro_flash[2] = 1.0; }
        if ro_sig.3 != cur.last_ro_sig.3 { cur.ro_flash[3] = 1.0; }
        cur.last_ro_sig = ro_sig;
        needs_paint = true;
    }
    for f in &mut cur.ro_flash {
        if *f > 0.01 {
            *f = (*f - dt * 2.8).max(0.0);
            needs_paint = true;
        }
    }

    if cur.toast_t > 0.0 {
        let prev_fade = cur.toast_t <= 0.40;
        cur.toast_t = (cur.toast_t - dt).max(0.0);
        if prev_fade || cur.toast_t <= 0.40 {
            needs_paint = true;
        }
    }
    if cur.pulse_energy > 0.01 {
        cur.pulse_energy = (cur.pulse_energy - dt * 2.4).max(0.0);
        needs_paint = true;
    }

    // Hold-to-exit asymmetric animation: 750ms linear forward, 180ms fast snapback
    if cur.exit_holding && !cur.exit_triggered {
        cur.exit_hold_t = (cur.exit_hold_t + dt / 0.75).min(1.0);
        needs_paint = true;
        if cur.exit_hold_t >= 1.0 {
            cur.exit_triggered = true;
            cur.exit_holding = false;
            set_st(cur);
            unsafe { ReleaseCapture(); }
            ui::request_exit();
            return;
        }
    } else if cur.exit_hold_t > 0.005 {
        cur.exit_hold_t = (cur.exit_hold_t - dt / 0.18).max(0.0);
        needs_paint = true;
    } else {
        cur.exit_hold_t = 0.0;
    }

    // Refresh hashes (with TTL caching for expensive Win32/Vec queries)
    if mh != cur.last_media_hash {
        cur.last_media_hash = mh;
        needs_paint = true;
    }
    let cov_now = ui::current_cover_colors();
    if cov_now != cur.last_cover_rgb {
        cur.last_cover_rgb = cov_now;
        if cur.active_tab == 1 || settings.palette == PaletteKind::Cover {
            needs_paint = true;
        }
    }
    if cur.active_tab == 3 {
        let poll_due = TAB3_POLL.with(|c| {
            let (t_opt, prev_h) = c.get();
            let due = immediate || t_opt.map(|t| now.duration_since(t) >= std::time::Duration::from_millis(250)).unwrap_or(true);
            if due {
                let sig = format!("{}|{}|{:?}", ui::active_media_app_name(), ui::current_lyrics_status().label(), ui::current_lyrics_offsets_list());
                let lh = text_hash(&sig);
                c.set((Some(now), lh));
                Some(lh)
            } else {
                let _ = prev_h;
                None
            }
        });
        if let Some(lh) = poll_due {
            if lh != cur.last_lyrics_hash { cur.last_lyrics_hash = lh; needs_paint = true; }
        }
    }
    if cur.active_tab == 4 {
        let (bl, em) = cached_tab4_labels();
        let bh = text_hash(&format!("{bl}|{em}"));
        if bh != cur.last_bridge_hash { cur.last_bridge_hash = bh; needs_paint = true; }
    }
    if upd_rev != cur.last_update_rev {
        cur.last_update_rev = upd_rev;
        if cur.active_tab == 6 || cur.active_tab == 4 { needs_paint = true; }
    }

    // Real-time stereo VU + preview animation
    let bars = ui::current_audio_bars_mini();
    let gain = match settings.scene_preset {
        ScenePreset::Calm => 0.65,
        ScenePreset::Balanced => 1.0,
        ScenePreset::Drive => 1.32,
    };
    let avg_l = (bars[0] + bars[1] + bars[2] + bars[3]) * 0.25;
    let avg_r = (bars[4] + bars[5] + bars[6] + bars[7]) * 0.25;
    if live_on && !reduced {
        cur.vu_phase += dt * (0.9 + gain * 0.65);
        needs_paint = true;
    }
    let target_l = if live_on { (avg_l * 1.35 * gain + cur.pulse_energy * 0.45).clamp(0.04, 1.0) } else { 0.03 };
    let target_r = if live_on { (avg_r * 1.35 * gain + cur.pulse_energy * 0.40).clamp(0.04, 1.0) } else { 0.03 };
    let vu_k = 1.0 - (-22.0 * dt).exp();
    cur.vu_l += (target_l - cur.vu_l) * vu_k;
    cur.vu_r += (target_r - cur.vu_r) * vu_k;
    cur.vu_peak_l = if cur.vu_l > cur.vu_peak_l { cur.vu_l } else { (cur.vu_peak_l - dt * 0.34).max(0.0) };
    cur.vu_peak_r = if cur.vu_r > cur.vu_peak_r { cur.vu_r } else { (cur.vu_peak_r - dt * 0.34).max(0.0) };

    if cur.drag == DragTarget::None && cur.dock_glow > 0.01 {
        cur.dock_glow = (cur.dock_glow - dt * 2.2).max(0.0);
        needs_paint = true;
    }

    // Gliding indicators & transitions
    needs_paint |= step_anim(&mut cur.tab_anim, cur.active_tab as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.tab_trans_t, 0.0, 1.0 - (-18.0 * dt).exp(), reduced);
    needs_paint |= step_anim(&mut cur.mode_anim, mode_index(settings.mode) as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.preset_anim, preset_index(settings.scene_preset) as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.form_anim, form_index(settings.window_form) as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.edge_anim, edge_index(settings.edge_layout) as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.src_anim, src_index(settings.source_filter) as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.desk_fps_anim, fps_index(settings.desktop_fps_cap) as f32, k, reduced);
    needs_paint |= step_anim(&mut cur.fs_fps_anim, fps_index(settings.fs_fps_cap) as f32, k, reduced);

    for (a, &tgt) in cur.tog_anim.iter_mut().zip(targets.iter()) {
        needs_paint |= step_anim(a, tgt, k, reduced);
    }

    if needs_paint {
        cur.dirty = false;
        cur.pos_dirty = false;
        set_st(cur);
        LAST_PAINT.with(|c| c.set(Some(now)));
        unsafe { present_settings(); }
    } else if cur.pos_dirty {
        cur.pos_dirty = false;
        set_st(cur);
        unsafe {
            SetWindowPos(cur.hwnd, ptr::null_mut(), cur.win_x, cur.win_y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    } else {
        set_st(cur);
    }
}

unsafe fn read_mods() -> u32 {
    let mut mods = 0u32;
    if GetKeyState(VK_CONTROL as i32) < 0 { mods |= MOD_CONTROL; }
    if GetKeyState(VK_MENU as i32) < 0 { mods |= MOD_ALT; }
    if GetKeyState(VK_SHIFT as i32) < 0 { mods |= MOD_SHIFT; }
    if GetKeyState(VK_LWIN as i32) < 0 || GetKeyState(VK_RWIN as i32) < 0 { mods |= MOD_WIN; }
    mods
}

fn finish_hotkey_capture(new_bind: HotkeyBind) {
    let cap_idx = st().capturing_hk;
    if cap_idx < 0 || (cap_idx as usize) >= HotkeyAction::ALL.len() { return; }
    let action = HotkeyAction::ALL[cap_idx as usize];
    let (settings, _) = ui::current_settings_and_sources();
    let mut hk = settings.hotkeys;
    hk.set_bind(action, new_bind);
    let mut c = st();
    c.capturing_hk = -1;
    c.dirty = true;
    set_st(c);
    ui::set_hotkeys_config(hk);
    show_toast(if new_bind.is_bound() { format!("Назначено: {}", new_bind.format_label()) } else { "Сочетание снято".to_string() });
}

fn switch_to_tab(next: usize) {
    let mut c = st();
    if c.active_tab != next && next < TAB_COUNT {
        if c.active_tab == 6 { set_backup_status(String::new()); }
        if next == 4 { invalidate_tab4_cache(); }
        c.tab_dir = if next > c.active_tab { 1 } else { -1 };
        c.tab_trans_t = if a11y::is_reduced_motion() { 0.0 } else { 1.0 };
        c.active_tab = next;
        c.focused = HoverTarget::Tab(next);
    }
    c.capturing_hk = -1;
    c.confirm_exit = false;
    c.confirm_del_vis = -1;
    c.dirty = true;
    set_st(c);
}

unsafe fn activate_target(hwnd: HWND, target: HoverTarget, via_kb: bool) {
    let cur = st();
    let (settings, _) = ui::current_settings_and_sources();

    if target != HoverTarget::RailExit && cur.confirm_exit {
        let mut c = st(); c.confirm_exit = false; c.dirty = true; set_st(c);
    }
    if !matches!(target, HoverTarget::DancerHeroDel(_)) && cur.confirm_del_vis >= 0 {
        let mut c = st(); c.confirm_del_vis = -1; c.dirty = true; set_st(c);
    }

    match target {
        HoverTarget::None | HoverTarget::Slider | HoverTarget::EdgeIntSlider | HoverTarget::EdgeHeightSlider => {}
        HoverTarget::Minimize => { ShowWindow(hwnd, SW_MINIMIZE); }
        HoverTarget::Maximize => { ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE }); }
        HoverTarget::Close => {
            let mut c = st(); c.visible = false; c.confirm_exit = false; c.confirm_del_vis = -1; c.capturing_hk = -1; set_st(c);
            ShowWindow(hwnd, SW_HIDE);
        }
        HoverTarget::InspSignalBtn => {
            let mut c = st(); c.signal_paused = !c.signal_paused; c.dirty = true; set_st(c);
            show_toast(if c.signal_paused { "Пауза предпросмотра" } else { "Сигнал возобновлён" });
        }
        HoverTarget::InspDropBtn => {
            let mut c = st(); c.signal_paused = false; set_st(c);
            trigger_pulse(1.1);
            show_toast("Импульс дропа отправлен");
        }
        HoverTarget::RailExit => {
            // Pointer exit uses hold-to-exit (handled in WM_LBUTTONDOWN + tick_and_draw).
            // Keyboard activation uses 2-press confirm so keyboard users can exit cleanly.
            if via_kb {
                let mut c = st();
                if c.confirm_exit {
                    c.confirm_exit = false; set_st(c); ui::request_exit();
                } else {
                    c.confirm_exit = true; c.dirty = true; set_st(c);
                }
            }
        }
        HoverTarget::RailStatus => {
            ui::toggle_main_visibility();
            show_toast(if ui::main_widget_rect().is_some() { "Виджет показан" } else { "Виджет скрыт" });
        }
        HoverTarget::Tab(i) => switch_to_tab(i),
        HoverTarget::Mode(i) => {
            if let Some(&m) = MODE_VALS.get(i) {
                ui::set_mode(m);
                trigger_pulse(0.65);
                show_toast(format!("Режим: {}", m.label()));
            }
        }
        HoverTarget::ScenePreset(i) => {
            if let Some(&sp) = ScenePreset::ALL.get(i) {
                ui::set_scene_preset(sp);
                trigger_pulse(0.5);
                show_toast(format!("Реакция: {}", sp.label()));
            }
        }
        HoverTarget::Palette(i) => {
            if let Some(&p) = PAL_VALS.get(i) {
                ui::set_palette(p);
                trigger_pulse(0.75);
                show_toast(format!("Палитра: {}", pal_name(p)));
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
                19 => { let mut hk = settings.hotkeys; hk.global_enabled = !hk.global_enabled; ui::set_hotkeys_config(hk); }
                21 => { let mut hk = settings.hotkeys; hk.require_safe_mods = !hk.require_safe_mods; ui::set_hotkeys_config(hk); }
                22 => ui::set_edge_show_subtitles(!settings.edge_show_subtitles),
                23 => { ui::set_bridge_enabled(!settings.bridge_enabled); invalidate_tab4_cache(); }
                24 => ui::set_minimize_temp_restore(!settings.minimize_temp_restore),
                _ => return,
            }
            sync_settings_ui();
        }
        HoverTarget::JokerPackBtn => ui::open_joker_pack_folder(),
        HoverTarget::JokerReloadBtn => { let n = ui::reload_joker_pack(); show_toast(format!("Мем-пак обновлён ({n}/5)")); }
        HoverTarget::DancerAddBtn => {
            if let Some(path) = pick_media_file(hwnd, "Добавить GIF") {
                match ui::add_custom_gif(&path) {
                    Ok(msg) => {
                        let total = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                        let mut c = st(); c.hero_page = total.saturating_sub(1) / HEROES_PER_PAGE; c.dirty = true; set_st(c);
                        dancer::set_status(msg.clone());
                        show_toast(msg);
                    }
                    Err(err) => dancer::set_status(err),
                }
                sync_settings_ui();
            }
        }
        HoverTarget::DancerSideBtn => { ui::toggle_dancer_side(); sync_settings_ui(); }
        HoverTarget::DancerPackBtn => ui::open_dancer_library_folder(),
        HoverTarget::DancerPagePrev => {
            let total = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
            let (page, pages) = clamped_hero_page(cur.hero_page, total);
            if pages > 1 { let mut c = st(); c.hero_page = page.saturating_sub(1); c.confirm_del_vis = -1; c.dirty = true; set_st(c); }
        }
        HoverTarget::DancerPageNext => {
            let total = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
            let (page, pages) = clamped_hero_page(cur.hero_page, total);
            if pages > 1 { let mut c = st(); c.hero_page = (page + 1).min(pages - 1); c.confirm_del_vis = -1; c.dirty = true; set_st(c); }
        }
        HoverTarget::DancerHeroRow(vis_i) => {
            let entries = ui::dancer_library_entries();
            let (page, _) = clamped_hero_page(cur.hero_page, BUILTIN_HEROES.len() + entries.len());
            let g_idx = page * HEROES_PER_PAGE + vis_i;
            if g_idx < BUILTIN_HEROES.len() {
                ui::toggle_dancer_id(BUILTIN_HEROES[g_idx].0.hero_id());
            } else if let Some(e) = entries.get(g_idx - BUILTIN_HEROES.len()) {
                ui::toggle_dancer_id(&e.id);
            }
            dancer::set_status(String::new());
            sync_settings_ui();
        }
        HoverTarget::DancerHeroDel(vis_i) => {
            let mut c = st();
            if c.confirm_del_vis != vis_i as i32 {
                c.confirm_del_vis = vis_i as i32; c.dirty = true; set_st(c); return;
            }
            c.confirm_del_vis = -1; set_st(c);
            let entries = ui::dancer_library_entries();
            let (page, _) = clamped_hero_page(cur.hero_page, BUILTIN_HEROES.len() + entries.len());
            let g_idx = page * HEROES_PER_PAGE + vis_i;
            if g_idx >= BUILTIN_HEROES.len() {
                if let Some(e) = entries.get(g_idx - BUILTIN_HEROES.len()) {
                    match ui::delete_custom_hero(&e.id) {
                        Ok(msg) => {
                            let rem = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                            let (np, _) = clamped_hero_page(cur.hero_page, rem);
                            let mut c2 = st(); c2.hero_page = np; c2.dirty = true; set_st(c2);
                            invalidate_thumb(&e.id);
                            dancer::set_status(msg.clone());
                            show_toast(msg);
                        }
                        Err(err) => dancer::set_status(err),
                    }
                    sync_settings_ui();
                }
            }
        }
        HoverTarget::OffsetMinus => { ui::adjust_lyrics_offset(-100); show_toast("Сдвиг −0.1 с"); }
        HoverTarget::OffsetPlus => { ui::adjust_lyrics_offset(100); show_toast("Сдвиг +0.1 с"); }
        HoverTarget::OffsetReset => {}
        HoverTarget::OffsetChip(i) => {
            let ovs = ui::current_lyrics_offsets_list();
            if let Some((app_key, _)) = ovs.get(i) { ui::remove_lyrics_offset_for_app(app_key); sync_settings_ui(); }
        }
        HoverTarget::LyricsClearCacheBtn => { let n = ui::clear_lyrics_cache(); show_toast(format!("Кэш очищен ({n})")); }
        HoverTarget::LyricsRetryBtn => { ui::retry_lyrics_search(); show_toast("Повторный поиск LRCLIB"); }
        HoverTarget::BridgeExtBtn => ui::open_extension_folder(),
        HoverTarget::HkFsLink => switch_to_tab(4),
        HoverTarget::SourcePreset(i) => {
            if let Some(&sf) = SRC_VALS.get(i) { ui::set_source_filter(sf); ui::set_preferred_source(String::new()); invalidate_tab4_cache(); sync_settings_ui(); }
        }
        HoverTarget::SourcePrev => { cycle_source(-1); invalidate_tab4_cache(); sync_settings_ui(); }
        HoverTarget::SourceNext | HoverTarget::SourceBox => { cycle_source(1); invalidate_tab4_cache(); sync_settings_ui(); }
        HoverTarget::Form(i) => {
            if let Some(&fm) = FORM_VALS.get(i) { ui::set_window_form(fm); trigger_pulse(0.6); show_toast(format!("Форма: {}", fm.label())); }
        }
        HoverTarget::ResetIslandBtn => { ui::reset_island_position(); show_toast("Остров возвращён в центр"); }
        HoverTarget::EdgePreset(i) => { if let Some(&ep) = EDGE_VALS.get(i) { ui::set_edge_layout(ep); sync_settings_ui(); } }
        HoverTarget::EdgeMonBox => { ui::cycle_edge_monitor(1); invalidate_tab4_cache(); sync_settings_ui(); }
        HoverTarget::UiAccessBtn => { if !updater::is_uiaccess_active() { updater::install_uiaccess_self(); sync_settings_ui(); } }
        HoverTarget::DeskFps(i) => { if let Some(&cap) = FpsCap::ALL.get(i) { ui::set_desktop_fps_cap(cap); sync_settings_ui(); } }
        HoverTarget::FsFps(i) => { if let Some(&cap) = FpsCap::ALL.get(i) { ui::set_fs_fps_cap(cap); sync_settings_ui(); } }
        HoverTarget::HotkeyRow(i) => {
            let mut c = st(); c.capturing_hk = if c.capturing_hk == i as i32 { -1 } else { i as i32 }; c.dirty = true; set_st(c);
        }
        HoverTarget::HotkeyResetBtn => {
            let mut c = st(); c.capturing_hk = -1; c.dirty = true; set_st(c);
            ui::reset_hotkeys_default(); show_toast("Клавиши сброшены");
        }
        HoverTarget::UpdateCheckBtn => { updater::check_for_updates(); sync_settings_ui(); }
        HoverTarget::UpdateInstallBtn => {
            if matches!(updater::snapshot().status, UpdateStatus::Available { .. }) { updater::download_and_install(); sync_settings_ui(); }
        }
        HoverTarget::UpdateOpenPageBtn => updater::open_releases_page(),
        HoverTarget::ExportBtn => {
            if let Some(p) = pick_settings_json(hwnd, true) {
                match ui::export_settings_to_path(&p) {
                    Ok(()) => { set_backup_status("Настройки экспортированы"); show_toast("Экспорт выполнен"); }
                    Err(e) => set_backup_status(format!("Ошибка экспорта: {e}")),
                }
                sync_settings_ui();
            }
        }
        HoverTarget::ImportBtn => {
            if let Some(p) = pick_settings_json(hwnd, false) {
                match ui::import_settings_from_path(&p) {
                    Ok(()) => { set_backup_status("Настройки импортированы"); show_toast("Импорт выполнен"); }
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
    VisibleFlags {
        joker_on: settings.joker_mode,
        dancer_on: settings.dancer_mode,
        dancer_rows_vis: total_items.saturating_sub(start_idx).min(HEROES_PER_PAGE),
        dancer_custom_start: BUILTIN_HEROES.len().saturating_sub(start_idx),
        dancer_has_pages: pages > 1,
        lyrics_on: settings.show_lyrics,
        lyrics_empty: ui::current_lyric_preview_lines().is_none(),
        offset_chips_vis: ui::current_lyrics_offsets_list().len().min(MAX_OFFSET_CHIPS),
        form: settings.window_form,
        update_ready: matches!(updater::snapshot().status, UpdateStatus::Available { .. }),
        uiaccess_active: updater::is_uiaccess_active(),
    }
}

unsafe extern "system" fn settings_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => if wparam != 0 { 0 } else { DefWindowProcW(hwnd, msg, wparam, lparam) },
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
                    let (l, r, t, b) = (sx < rc.left + edge, sx >= rc.right - edge, sy < rc.top + edge, sy >= rc.bottom - edge);
                    let (lc, rcc, tc, bc) = (sx < rc.left + corner, sx >= rc.right - corner, sy < rc.top + corner, sy >= rc.bottom - corner);
                    if lc && tc && (l || t) { return HTTOPLEFT as isize; }
                    if rcc && tc && (r || t) { return HTTOPRIGHT as isize; }
                    if lc && bc && (l || b) { return HTBOTTOMLEFT as isize; }
                    if rcc && bc && (r || b) { return HTBOTTOMRIGHT as isize; }
                    if l { return HTLEFT as isize; }
                    if r { return HTRIGHT as isize; }
                    if t { return HTTOP as isize; }
                    if b { return HTBOTTOM as isize; }
                }
            }
            HTCLIENT as isize
        }
        WM_MOVE => {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetWindowRect(hwnd, &mut rc) != 0 { let mut c = st(); c.win_x = rc.left; c.win_y = rc.top; set_st(c); }
            0
        }
        WM_SIZE => {
            let mut c = st();
            match wparam as u32 {
                SIZE_MINIMIZED => { c.minimized = true; c.maximized = false; }
                SIZE_MAXIMIZED => {
                    c.minimized = false; c.maximized = true;
                    let (nw, nh) = ((lparam & 0xFFFF) as i32, ((lparam >> 16) & 0xFFFF) as i32);
                    if nw > 0 && nh > 0 { c.win_w = nw; c.win_h = nh; }
                    c.dirty = true;
                }
                _ => {
                    c.minimized = false; c.maximized = IsZoomed(hwnd) != 0;
                    let (nw, nh) = ((lparam & 0xFFFF) as i32, ((lparam >> 16) & 0xFFFF) as i32);
                    if nw > 0 && nh > 0 { c.win_w = nw; c.win_h = nh; }
                    c.dirty = true;
                }
            }
            set_st(c);
            if !c.minimized && c.visible { present_settings(); }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as i32).clamp(72, 384);
            let mut c = st();
            if new_dpi != c.dpi {
                let old_dpi = c.dpi.max(72);
                c.fonts.destroy();
                c.dpi = new_dpi;
                if lparam != 0 {
                    let rc = *(lparam as *const RECT);
                    c.win_x = rc.left; c.win_y = rc.top;
                    c.win_w = (rc.right - rc.left).max(scale(MIN_W, new_dpi));
                    c.win_h = (rc.bottom - rc.top).max(scale(MIN_H, new_dpi));
                } else {
                    c.win_w = ((c.win_w as i64 * new_dpi as i64 + old_dpi as i64 / 2) / old_dpi as i64).max(scale(MIN_W, new_dpi) as i64) as i32;
                    c.win_h = ((c.win_h as i64 * new_dpi as i64 + old_dpi as i64 / 2) / old_dpi as i64).max(scale(MIN_H, new_dpi) as i64) as i32;
                }
                c.fonts = Fonts::create(new_dpi);
                SURFACE.with(|cell| { if let Some(old) = cell.borrow_mut().take() { old.destroy(); } });
                c.dirty = true;
                set_st(c);
                SetWindowPos(hwnd, ptr::null_mut(), c.win_x, c.win_y, c.win_w, c.win_h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) as u32 == 1 {
                SetCursor(LoadCursorW(ptr::null_mut(), if st().hover.is_interactive() { IDC_HAND } else { IDC_ARROW }));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = ((lparam as i32) as i16 as i32, ((lparam >> 16) as i32) as i16 as i32);
            let cur = st();
            let (settings, _) = ui::current_settings_and_sources();
            let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
            if y < lay.header_h && !lay.min_btn.contains(x, y) && !lay.max_btn.contains(x, y) && !lay.close_btn.contains(x, y) && !lay.signal_btn.contains(x, y) {
                ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
                return 0;
            }
            match cur.active_tab {
                0 if lay.slider_rect.contains(x, y) => { ui::set_opacity_pct(94, true); show_toast("Сброшено: 94%"); return 0; }
                3 if settings.show_lyrics && lay.offset_box.contains(x, y) && !lay.offset_minus.contains(x, y) && !lay.offset_plus.contains(x, y) => {
                    ui::reset_lyrics_offset(); show_toast("Сдвиг сброшен"); return 0;
                }
                4 if settings.window_form == WindowForm::EdgeAura => {
                    if lay.edge_int_slider.contains(x, y) { ui::set_edge_intensity_pct(100, true); show_toast("Сброшено: 100%"); return 0; }
                    if lay.edge_h_slider.contains(x, y) { ui::set_edge_height_px(24, true); show_toast("Сброшено: 24 px"); return 0; }
                }
                _ => {}
            }
            0
        }
        WM_DROPFILES => {
            let hdrop = wparam as HDROP;
            let count = DragQueryFileW(hdrop, u32::MAX, ptr::null_mut(), 0);
            let (mut added, mut last_msg) = (0usize, String::new());
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, ptr::null_mut(), 0);
                if len == 0 { continue; }
                let mut buf = vec![0u16; len as usize + 1];
                let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                if got == 0 { continue; }
                let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..got as usize]));
                match ui::add_custom_gif(&path) {
                    Ok(msg) => { added += 1; last_msg = msg; }
                    Err(err) => last_msg = err,
                }
            }
            DragFinish(hdrop);
            if count > 0 {
                THUMB_CACHE.with(|cell| cell.borrow_mut().clear());
                if added > 1 { dancer::set_status(format!("Добавлено GIF: {added}")); } else if !last_msg.is_empty() { dancer::set_status(last_msg.clone()); }
                if added > 0 {
                    let (settings, _) = ui::current_settings_and_sources();
                    if !settings.dancer_mode { ui::set_dancer_mode(true); }
                    switch_to_tab(2);
                    show_toast(if added > 1 { format!("Добавлено GIF: {added}") } else { last_msg });
                }
                sync_settings_ui();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lparam as i32) as i16 as i32, ((lparam >> 16) as i32) as i16 as i32);
            let cur = st();
            let (settings, _) = ui::current_settings_and_sources();
            let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
            let vis = current_vis_flags(&cur, &settings);
            let hit = hit_hover(&lay, cur.active_tab, vis, cur.win_w, cur.win_h, x, y);

            if cur.capturing_hk >= 0 {
                let mods = read_mods();
                if mods != 0 { finish_hotkey_capture(HotkeyBind::new(mods, VK_LBUTTON as u32)); return 0; }
                if !matches!(hit, HoverTarget::HotkeyRow(_)) {
                    let mut c = st(); c.capturing_hk = -1; c.dirty = true; set_st(c);
                    if hit == HoverTarget::None { return 0; }
                }
            }

            if hit == HoverTarget::None && y < lay.header_h {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let mut c = st();
                c.kb_focus_visible = false;
                if IsZoomed(hwnd) != 0 {
                    c.drag_restore_start = Some((pt.x, pt.y)); c.drag = DragTarget::None;
                } else {
                    c.drag_restore_start = None; c.drag = DragTarget::Header { grab_dx: pt.x - c.win_x, grab_dy: pt.y - c.win_y };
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
            let mut c = st();
            c.kb_focus_visible = false;
            c.hover = hit;
            c.pressed = hit;
            if hit == HoverTarget::RailExit {
                c.exit_holding = true;
                c.exit_triggered = false;
                c.confirm_exit = false;
            }
            if hit == HoverTarget::None {
                c.confirm_exit = false;
                c.confirm_del_vis = -1;
            }
            c.dirty = true;
            set_st(c);
            if hit != HoverTarget::None { SetCapture(hwnd); }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam as i32) as i16 as i32, ((lparam >> 16) as i32) as i16 as i32);
            let mut cur = st();
            if !cur.tracking_leave {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                if TrackMouseEvent(&mut tme) != 0 { cur.tracking_leave = true; set_st(cur); }
            }
            if let Some((sx0, sy0)) = cur.drag_restore_start {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                if (pt.x - sx0).abs() > 4 || (pt.y - sy0).abs() > 4 {
                    let frac = (x as f32 / cur.win_w.max(1) as f32).clamp(0.15, 0.85);
                    let cur_y_off = y.clamp(6, scale(38, cur.dpi));
                    cur.drag_restore_start = None; set_st(cur);
                    ShowWindow(hwnd, SW_RESTORE);
                    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    GetWindowRect(hwnd, &mut rc);
                    let rw = (rc.right - rc.left).max(scale(MIN_W, cur.dpi));
                    let new_grab_dx = (rw as f32 * frac).round() as i32;
                    let (nx, ny) = (pt.x - new_grab_dx, pt.y - cur_y_off);
                    SetWindowPos(hwnd, ptr::null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    let mut c2 = st(); c2.win_x = nx; c2.win_y = ny; c2.drag = DragTarget::Header { grab_dx: new_grab_dx, grab_dy: cur_y_off }; set_st(c2);
                }
                return 0;
            }
            let (settings, _) = ui::current_settings_and_sources();
            let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
            if cur.drag != DragTarget::None { update_drag(&lay, x, y, false); return 0; }
            let next_hover = hit_hover(&lay, cur.active_tab, current_vis_flags(&cur, &settings), cur.win_w, cur.win_h, x, y);
            if next_hover != cur.hover {
                if cur.exit_holding && next_hover != HoverTarget::RailExit { cur.exit_holding = false; }
                cur.hover = next_hover; cur.dirty = true; set_st(cur);
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut c = st();
            c.tracking_leave = false;
            c.exit_holding = false;
            if c.drag == DragTarget::None && c.hover != HoverTarget::None { c.hover = HoverTarget::None; c.dirty = true; }
            set_st(c);
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lparam as i32) as i16 as i32, ((lparam >> 16) as i32) as i16 as i32);
            let mut cur = st();
            let drag = cur.drag;
            let pressed = cur.pressed;
            let was_hold = cur.exit_holding;
            let had_restore = cur.drag_restore_start.take().is_some();
            cur.drag = DragTarget::None;
            cur.pressed = HoverTarget::None;
            cur.exit_holding = false;
            if pressed != HoverTarget::None || drag != DragTarget::None || was_hold { cur.dirty = true; }
            set_st(cur);
            if drag != DragTarget::None || had_restore || pressed != HoverTarget::None { ReleaseCapture(); }
            if drag != DragTarget::None {
                if matches!(drag, DragTarget::Opacity | DragTarget::EdgeIntensity | DragTarget::EdgeHeight) { ui::save_settings(); }
                return 0;
            }
            if pressed != HoverTarget::None && pressed != HoverTarget::RailExit {
                let (settings, _) = ui::current_settings_and_sources();
                let lay = layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings);
                if hit_hover(&lay, cur.active_tab, current_vis_flags(&cur, &settings), cur.win_w, cur.win_h, x, y) == pressed {
                    activate_target(hwnd, pressed, false);
                }
            } else if was_hold {
                show_toast("Удерживайте 0.75 с для выхода");
            }
            0
        }
        WM_CAPTURECHANGED => {
            let mut c = st();
            c.drag = DragTarget::None;
            c.drag_restore_start = None;
            c.exit_holding = false;
            if c.pressed != HoverTarget::None { c.pressed = HoverTarget::None; c.dirty = true; }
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
                    HoverTarget::Slider => { ui::set_opacity_pct((settings.opacity_pct as i32 + dir * 2).clamp(35, 100) as u8, true); sync_settings_ui(); return 0; }
                    HoverTarget::EdgeIntSlider => { ui::set_edge_intensity_pct((settings.edge_intensity_pct as i32 + dir * 5).clamp(20, 160) as u8, true); sync_settings_ui(); return 0; }
                    HoverTarget::EdgeHeightSlider => { ui::set_edge_height_px((settings.edge_height_px as i32 + dir * 2).clamp(12, 56) as u8, true); sync_settings_ui(); return 0; }
                    HoverTarget::OffsetMinus | HoverTarget::OffsetPlus | HoverTarget::OffsetReset if settings.show_lyrics => { ui::adjust_lyrics_offset(dir * 100); sync_settings_ui(); return 0; }
                    _ => {}
                }
                if cur.active_tab == 2 && settings.dancer_mode {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    if pt.x < layout_for_settings(cur.win_w, cur.win_h, cur.dpi, &settings).main_r {
                        let total = BUILTIN_HEROES.len() + ui::dancer_library_entries().len();
                        let (page, pages) = clamped_hero_page(cur.hero_page, total);
                        if pages > 1 {
                            let next = if dir > 0 { page.saturating_sub(1) } else { (page + 1).min(pages - 1) };
                            if next != page { let mut c = st(); c.hero_page = next; c.confirm_del_vis = -1; c.dirty = true; set_st(c); }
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
                if mods == 0 { let mut c = st(); c.capturing_hk = -1; c.dirty = true; set_st(c); } else { finish_hotkey_capture(HotkeyBind::new(mods, VK_RBUTTON as u32)); }
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MBUTTONDOWN => {
            if st().capturing_hk >= 0 { finish_hotkey_capture(HotkeyBind::new(read_mods(), VK_MBUTTON as u32)); return 0; }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_XBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                let vk = match ((wparam >> 16) & 0xFFFF) as u16 { 1 => VK_XBUTTON1 as u32, 2 => VK_XBUTTON2 as u32, _ => 0 };
                if vk != 0 { finish_hotkey_capture(HotkeyBind::new(read_mods(), vk)); return 1; }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as u32;
            let cap_idx = st().capturing_hk;
            if cap_idx >= 0 && (cap_idx as usize) < HotkeyAction::ALL.len() {
                if vk == VK_ESCAPE as u32 { let mut c = st(); c.capturing_hk = -1; c.dirty = true; set_st(c); return 0; }
                if is_pure_modifier_vk(vk) { return 0; }
                let mods = read_mods();
                let bind = if mods == 0 && (vk == VK_BACK as u32 || vk == VK_DELETE as u32) { HotkeyBind::unbound() } else { HotkeyBind::new(mods, vk) };
                finish_hotkey_capture(bind);
                return 0;
            }
            let mods = read_mods();
            if (mods & MOD_CONTROL) != 0 {
                if vk == VK_TAB as u32 {
                    let step: isize = if (mods & MOD_SHIFT) != 0 { -1 } else { 1 };
                    let nt = (st().active_tab as isize + step).rem_euclid(TAB_COUNT as isize) as usize;
                    switch_to_tab(nt);
                    return 0;
                }
                if (0x31..=0x37).contains(&vk) {
                    switch_to_tab((vk - 0x31) as usize);
                    return 0;
                }
            } else if vk == VK_TAB as u32 {
                let mut c = st();
                let (settings, _) = ui::current_settings_and_sources();
                let list = focus_targets_for_tab(&c, &settings);
                if !list.is_empty() {
                    let next_pos = match list.iter().position(|&t| t == c.focused) {
                        Some(p) => (p as isize + if (mods & MOD_SHIFT) != 0 { -1 } else { 1 }).rem_euclid(list.len() as isize) as usize,
                        None => 0,
                    };
                    c.focused = list[next_pos]; c.kb_focus_visible = true; c.dirty = true; set_st(c);
                }
                return 0;
            } else if (vk == VK_SPACE as u32 || vk == VK_RETURN as u32) && st().kb_focus_visible {
                let target = st().focused;
                if target != HoverTarget::None { activate_target(hwnd, target, true); }
                return 0;
            }
            if vk == 0x1B {
                let mut c = st();
                if c.confirm_exit || c.confirm_del_vis >= 0 { c.confirm_exit = false; c.confirm_del_vis = -1; c.dirty = true; set_st(c); return 0; }
                c.visible = false; c.capturing_hk = -1; set_st(c);
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_CLOSE => {
            let mut c = st(); c.visible = false; c.capturing_hk = -1; set_st(c);
            ShowWindow(hwnd, SW_HIDE); 0
        }
        WM_GETOBJECT => {
            let cur = st();
            let names = ["Сцена", "Цвет", "Герои", "Текст", "Окно", "Клавиши", "Обновления"];
            let name = format!("PulseScope Настройки — {}", names.get(cur.active_tab).copied().unwrap_or("Настройки"));
            if let Some(lr) = a11y::handle_wm_getobject(hwnd, wparam, lparam, name) { return lr; }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETTINGCHANGE => { a11y::invalidate_reduced_motion(); DefWindowProcW(hwnd, msg, wparam, lparam) }
        WM_DESTROY => {
            a11y::detach_uia_on_destroy(hwnd);
            SURFACE.with(|cell| { if let Some(old) = cell.borrow_mut().take() { old.destroy(); } });
            st().fonts.destroy();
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
            -scale(px, dpi), 0, 0, 0, weight, 0, 0, 0,
            DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, face.as_ptr(),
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

    let title = to_wide("PulseScope — Настройки");
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED_FLAG, cls_name.as_ptr(), title.as_ptr(),
        WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
        160, 160, BASE_W, base_h_for_tab(0),
        ptr::null_mut(), ptr::null_mut(), hinst, ptr::null(),
    );
    if hwnd.is_null() { return ptr::null_mut(); }
    DragAcceptFiles(hwnd, 1);

    let dpi = { let d = GetDpiForWindow(hwnd) as i32; if d > 0 { d } else { 96 } };
    let win_w = scale(BASE_W, dpi);
    let win_h = scale(base_h_for_tab(0), dpi);
    let mut orc = RECT { left: 200, top: 200, right: 860, bottom: 450 };
    if !owner.is_null() { GetWindowRect(owner, &mut orc); }
    let mon = MonitorFromWindow(if !owner.is_null() { owner } else { hwnd }, MONITOR_DEFAULTTONEAREST);
    let (mut win_x, mut win_y) = ((orc.right - win_w).max(20), (orc.top - win_h - scale(12, dpi)).max(20));
    if !mon.is_null() {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            win_x = win_x.clamp(mi.rcWork.left, (mi.rcWork.right - win_w).max(mi.rcWork.left));
            win_y = win_y.clamp(mi.rcWork.top, (mi.rcWork.bottom - win_h).max(mi.rcWork.top));
        }
    }
    SetWindowPos(hwnd, ptr::null_mut(), win_x, win_y, win_w, win_h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);

    let (settings, _) = ui::current_settings_and_sources();
    let mut init = SettingsState::empty();
    init.hwnd = hwnd;
    init.win_x = win_x;
    init.win_y = win_y;
    init.win_w = win_w;
    init.win_h = win_h;
    init.dpi = dpi;
    init.visible = true;
    init.dirty = true;
    init.fonts = Fonts::create(dpi);
    init.mode_anim = mode_index(settings.mode) as f32;
    init.preset_anim = preset_index(settings.scene_preset) as f32;
    init.form_anim = form_index(settings.window_form) as f32;
    init.edge_anim = edge_index(settings.edge_layout) as f32;
    init.src_anim = src_index(settings.source_filter) as f32;
    init.desk_fps_anim = fps_index(settings.desktop_fps_cap) as f32;
    init.fs_fps_anim = fps_index(settings.fs_fps_cap) as f32;
    init.last_ro_sig = (mode_index(settings.mode), pal_index(settings.palette), preset_index(settings.scene_preset), settings.opacity_pct);
    init.last_cover_rgb = ui::current_cover_colors();
    init.last_update_rev = updater::state_rev();
    init.tog_anim = [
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
        if settings.bridge_enabled { 1.0 } else { 0.0 },
        if settings.minimize_temp_restore { 1.0 } else { 0.0 },
    ];
    set_st(init);
    hwnd
}

pub fn settings_hwnd() -> HWND { st().hwnd }

pub fn sync_settings_ui() {
    let mut cur = st();
    if !cur.hwnd.is_null() { cur.dirty = true; set_st(cur); }
}

pub fn open_settings(owner: HWND) {
    let hwnd = if st().hwnd.is_null() { unsafe { create_settings_window(owner) } } else { st().hwnd };
    if hwnd.is_null() { return; }
    let mut cur = st(); cur.visible = true; cur.minimized = false; cur.dirty = true; cur.exit_holding = false; cur.exit_hold_t = 0.0; set_st(cur);
    invalidate_tab4_cache();
    LAST_TICK.with(|c| c.set(Some(std::time::Instant::now())));
    LAST_PAINT.with(|c| c.set(None));
    unsafe {
        present_settings();
        if IsIconic(hwnd) != 0 { ShowWindow(hwnd, SW_RESTORE); } else { ShowWindow(hwnd, SW_SHOW); }
        SetForegroundWindow(hwnd);
    }
}

pub fn destroy_settings() {
    let hwnd = st().hwnd;
    if !hwnd.is_null() { unsafe { DestroyWindow(hwnd); } }
}

pub fn is_capturing_hotkey() -> bool { st().capturing_hk >= 0 }

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_in_bounds(rc: BoxRc, w: i32, h: i32, name: &str) {
        assert!(rc.l >= 0 && rc.t >= 0 && rc.r <= w && rc.b <= h && rc.l < rc.r && rc.t < rc.b, "Rect {name} out of bounds: {rc:?} in {w}x{h}");
    }

    fn assert_no_overlaps(items: &[(&str, BoxRc)]) {
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                assert!(!items[i].1.overlaps(items[j].1), "Overlap between {} ({:?}) and {} ({:?})", items[i].0, items[i].1, items[j].0, items[j].1);
            }
        }
    }

    #[test]
    fn hover_hit_ignores_outside_and_empty_space() {
        let w = scale(BASE_W, 96);
        let h = scale(BASE_H, 96);
        let lay = TabLayout::compute(w, h, 96);
        let center = |r: BoxRc| ((r.l + r.r) / 2, (r.t + r.b) / 2);
        let all_on = VisibleFlags {
            joker_on: true, dancer_on: true, dancer_rows_vis: 5, dancer_custom_start: 3, dancer_has_pages: true,
            lyrics_on: true, lyrics_empty: true, offset_chips_vis: 2, form: WindowForm::EdgeAura, update_ready: true, uiaccess_active: false,
        };
        let all_off = VisibleFlags {
            joker_on: false, dancer_on: false, dancer_rows_vis: 0, dancer_custom_start: 3, dancer_has_pages: false,
            lyrics_on: false, lyrics_empty: false, offset_chips_vis: 0, form: WindowForm::Card, update_ready: false, uiaccess_active: true,
        };

        assert_eq!(hit_hover(&lay, 0, all_on, w, h, -10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, w + 10, 20), HoverTarget::None);
        let (sx, sy) = center(lay.signal_btn);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, sx, sy), HoverTarget::InspSignalBtn);
        let (dx, dy) = center(lay.insp_drop_btn);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, dx, dy), HoverTarget::InspDropBtn);
        let (rx, ry) = center(lay.rail_exit_btn);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, rx, ry), HoverTarget::RailExit);
        let (rsx, rsy) = center(lay.rail_status_btn);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, rsx, rsy), HoverTarget::RailStatus);
        let (tx, ty) = center(lay.tabs[3]);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, tx, ty), HoverTarget::Tab(3));
        let (mx, my) = center(lay.modes[2]);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, mx, my), HoverTarget::Mode(2));
        let (spx, spy) = center(lay.scene_presets[1]);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, spx, spy), HoverTarget::ScenePreset(1));
        let (slx, sly) = center(lay.slider_rect);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, slx, sly), HoverTarget::Slider);
        let (p5x, p5y) = center(lay.pals[5]);
        assert_eq!(hit_hover(&lay, 1, all_on, w, h, p5x, p5y), HoverTarget::Palette(5));
        let (jpx, jpy) = center(lay.joker_pack_btn);
        assert_eq!(hit_hover(&lay, 2, all_on, w, h, jpx, jpy), HoverTarget::JokerPackBtn);
        assert_eq!(hit_hover(&lay, 2, all_off, w, h, jpx, jpy), HoverTarget::None);
        let (_, _, del_opt) = hero_row_parts(lay.dancer_list_rows[3], 96, true);
        let (dlx, dly) = center(del_opt.unwrap());
        assert_eq!(hit_hover(&lay, 2, all_on, w, h, dlx, dly), HoverTarget::DancerHeroDel(3));
        let (omx, omy) = center(lay.offset_minus);
        assert_eq!(hit_hover(&lay, 3, all_on, w, h, omx, omy), HoverTarget::OffsetMinus);
        assert_eq!(hit_hover(&lay, 3, all_off, w, h, omx, omy), HoverTarget::None);
        let (rtx, rty) = center(lay.lyrics_retry_btn);
        assert_eq!(hit_hover(&lay, 3, all_on, w, h, rtx, rty), HoverTarget::LyricsRetryBtn);
        let (emx, emy) = center(lay.edge_mon_box);
        assert_eq!(hit_hover(&lay, 4, all_on, w, h, emx, emy), HoverTarget::EdgeMonBox);
        assert_eq!(hit_hover(&lay, 4, all_off, w, h, emx, emy), HoverTarget::None);
        let (brx, bry) = center(lay.bridge_ext_btn);
        assert_eq!(hit_hover(&lay, 4, all_on, w, h, brx, bry), HoverTarget::BridgeExtBtn);
        let (hkx, hky) = center(lay.hk_rows[0]);
        assert_eq!(hit_hover(&lay, 5, all_on, w, h, hkx, hky), HoverTarget::HotkeyRow(0));
        let (uix, uiy) = center(lay.update_install_btn);
        assert_eq!(hit_hover(&lay, 6, all_on, w, h, uix, uiy), HoverTarget::UpdateInstallBtn);
        assert_eq!(hit_hover(&lay, 6, all_off, w, h, uix, uiy), HoverTarget::None);
    }

    #[test]
    fn settings_layouts_fit_and_never_overlap_across_sizes() {
        let sizes = [(MIN_W, MIN_H), (BASE_W, BASE_H), (1024, 768), (1920, 1040)];
        for dpi in [96, 120, 144] {
            for (bw, bh) in sizes {
                let w = scale(bw, dpi);
                let h = scale(bh, dpi);
                let lay = TabLayout::compute(w, h, dpi);

                let chrome = [
                    ("signal", lay.signal_btn), ("min", lay.min_btn), ("max", lay.max_btn), ("close", lay.close_btn),
                    ("tab0", lay.tabs[0]), ("tab1", lay.tabs[1]), ("tab2", lay.tabs[2]), ("tab3", lay.tabs[3]),
                    ("tab4", lay.tabs[4]), ("tab5", lay.tabs[5]), ("tab6", lay.tabs[6]),
                    ("insp_hdr", lay.insp_hdr_rc), ("insp_fps", lay.insp_fps_rc), ("insp_prev", lay.insp_preview_rc),
                    ("vu_l", lay.insp_vu_l), ("vu_r", lay.insp_vu_r), ("track", lay.insp_track_rc), ("sub", lay.insp_sub_rc),
                    ("ro0", lay.insp_ro[0]), ("ro1", lay.insp_ro[1]), ("ro2", lay.insp_ro[2]), ("ro3", lay.insp_ro[3]),
                    ("st_w", lay.insp_status_widget), ("st_b", lay.insp_status_bridge), ("toast", lay.insp_toast_rc),
                    ("drop", lay.insp_drop_btn), ("status_btn", lay.rail_status_btn), ("exit_btn", lay.rail_exit_btn),
                ];
                for (n, r) in chrome { assert_in_bounds(r, w, h, n); }
                assert_no_overlaps(&chrome);

                let tab0 = [
                    ("mode0", lay.modes[0]), ("mode1", lay.modes[1]), ("mode2", lay.modes[2]), ("mode3", lay.modes[3]), ("mode4", lay.modes[4]),
                    ("mode_desc", lay.mode_desc_rc), ("grp_beh", lay.grp_beh_rc), ("tog_ad", lay.tog_adaptive),
                    ("sp_bar", lay.scene_preset_bar), ("tog_at", lay.tog_atmosphere), ("sl", lay.slider_rect), ("op_lbl", lay.opacity_lbl_rc),
                ];
                for (n, r) in tab0 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab0);

                let tab1 = [("hint", lay.pal_hint_rc), ("p0", lay.pals[0]), ("p1", lay.pals[1]), ("p2", lay.pals[2]), ("p3", lay.pals[3]), ("p4", lay.pals[4]), ("p5", lay.pals[5])];
                for (n, r) in tab1 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab1);

                let tab2 = [
                    ("j_row", lay.joker_row), ("d_row", lay.dancer_row), ("lib_lbl", lay.dancer_lib_lbl_rc),
                    ("p_prev", lay.dancer_page_prev), ("p_lbl", lay.dancer_page_lbl_rc), ("p_next", lay.dancer_page_next),
                    ("d_side", lay.dancer_side_btn), ("d_pack", lay.dancer_pack_btn), ("d_add", lay.dancer_add_btn),
                    ("r0", lay.dancer_list_rows[0]), ("r1", lay.dancer_list_rows[1]), ("r2", lay.dancer_list_rows[2]),
                    ("r3", lay.dancer_list_rows[3]), ("r4", lay.dancer_list_rows[4]), ("r5", lay.dancer_list_rows[5]),
                    ("d_st", lay.dancer_status_rc),
                ];
                for (n, r) in tab2 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab2);

                let tab3 = [
                    ("t_lyr", lay.tog_lyrics), ("t_liv", lay.tog_living_lyrics), ("off_row", lay.offset_row),
                    ("chip0", lay.offset_chips[0]), ("chip1", lay.offset_chips[1]), ("chip2", lay.offset_chips[2]),
                    ("clr", lay.lyrics_clear_cache_btn), ("t_es", lay.tog_edge_subtitles), ("lp", lay.lyrics_preview_rc),
                ];
                for (n, r) in tab3 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab3);

                let tab4 = [
                    ("f_grp", lay.form_grp_rc), ("f_row", lay.form_row), ("ei_lbl", lay.edge_int_lbl_rc), ("ei_sl", lay.edge_int_slider),
                    ("eh_lbl", lay.edge_h_lbl_rc), ("eh_sl", lay.edge_h_slider), ("ep_bar", lay.edge_presets_bar), ("em_box", lay.edge_mon_box),
                    ("s_grp", lay.src_grp_rc), ("sp_bar", lay.source_presets_bar), ("s_box", lay.source_box), ("t_br", lay.tog_bridge),
                    ("w_grp", lay.win_grp_rc), ("t_ah", lay.tog_autohide), ("t_mr", lay.tog_min_restore), ("t_top", lay.tog_topmost),
                    ("t_min", lay.tog_mini), ("t_med", lay.tog_media), ("t_mc", lay.tog_media_ctrl),
                    ("df_lbl", lay.desk_fps_lbl), ("df_bar", lay.desk_fps_bar), ("ff_lbl", lay.fs_fps_lbl), ("ff_bar", lay.fs_fps_bar),
                    ("uia_row", lay.uiaccess_row),
                ];
                for (n, r) in tab4 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab4);

                let tab5 = [
                    ("rst", lay.hk_reset_btn), ("g", lay.tog_hk_global), ("s", lay.tog_hk_safe), ("f", lay.tog_hk_fs),
                    ("h0", lay.hk_hdr0_rc), ("h1", lay.hk_hdr1_rc),
                    ("r0", lay.hk_rows[0]), ("r1", lay.hk_rows[1]), ("r2", lay.hk_rows[2]), ("r3", lay.hk_rows[3]), ("r4", lay.hk_rows[4]),
                    ("r5", lay.hk_rows[5]), ("r6", lay.hk_rows[6]), ("r7", lay.hk_rows[7]), ("r8", lay.hk_rows[8]), ("r9", lay.hk_rows[9]),
                ];
                for (n, r) in tab5 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab5);

                let tab6 = [
                    ("ver", lay.update_ver_rc), ("st", lay.update_status_rc), ("chk", lay.update_check_btn), ("ins", lay.update_install_btn),
                    ("prog", lay.update_prog_rc), ("info", lay.update_info_box), ("hint", lay.update_hint_rc),
                    ("bgrp", lay.backup_grp_rc), ("bst", lay.backup_status_rc), ("exp", lay.export_btn), ("imp", lay.import_btn), ("opn", lay.open_data_btn),
                ];
                for (n, r) in tab6 { assert_in_bounds(r, lay.main_r, h, n); }
                assert_no_overlaps(&tab6);
            }
        }
    }

    #[test]
    fn settings_dock_snaps_within_threshold() {
        let widget = Some((100, 120, 760, 370, WindowForm::Card));
        assert_eq!(compute_settings_dock(780, 130, 616, 96, widget), (768, 120, DockSide::Right));
        assert_eq!(compute_settings_dock(100 - 8 - 616 + 10, 124, 616, 96, widget), (100 - 8 - 616, 120, DockSide::Left));
        let edge = Some((0, 900, 1920, 968, WindowForm::EdgeAura));
        assert_eq!(compute_settings_dock(100, 900, 616, 96, edge).2, DockSide::None);
    }

    #[test]
    fn seg_plate_aligns_with_weighted_and_equal_rects() {
        for dpi in [96, 120, 144] {
            let lay = TabLayout::compute(scale(BASE_W, dpi), scale(BASE_H, dpi), dpi);
            let pad = scale(3, dpi);
            for (name, outer, rects) in [
                ("scene", lay.scene_preset_bar, &lay.scene_presets[..]),
                ("form", lay.forms_bar, &lay.forms[..]),
                ("edge", lay.edge_presets_bar, &lay.edge_presets[..]),
                ("src", lay.source_presets_bar, &lay.source_presets[..]),
                ("desk_fps", lay.desk_fps_bar, &lay.desk_fps_btns[..]),
                ("fs_fps", lay.fs_fps_bar, &lay.fs_fps_btns[..]),
            ] {
                for (i, expected) in rects.iter().enumerate() {
                    let got = seg_plate_rect(rects, i as f32);
                    assert_eq!(got.l, expected.l, "{name}[{i}] left mismatch at dpi={dpi}");
                    assert_eq!(got.r, expected.r, "{name}[{i}] right mismatch at dpi={dpi}");
                    assert_eq!(got.t, expected.t, "{name}[{i}] top mismatch at dpi={dpi}");
                    assert_eq!(got.b, expected.b, "{name}[{i}] bottom mismatch at dpi={dpi}");
                    assert!(got.l >= outer.l + pad && got.r <= outer.r - pad && got.t >= outer.t + pad && got.b <= outer.b - pad, "{name}[{i}] plate {got:?} too close to outer {outer:?}");
                }
                assert_eq!(settled_index(0.0, rects.len()), Some(0));
                assert_eq!(settled_index(0.5, rects.len()), None);
                assert_eq!(settled_index((rects.len() - 1) as f32, rects.len()), Some(rects.len() - 1));
            }
        }
    }
}
