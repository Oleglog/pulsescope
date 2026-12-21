use crate::audio::AudioCapture;
use crate::dsp::{SpectrumAnalyzer, FFT_SIZE};
use crate::icon::create_tray_icon;
use crate::media::{MediaInfo, MediaMonitor};
use crate::render::{gear_button_rect, render_frame_pixels, FrameView};
use crate::settings_ui;
use crate::theme::{rgb, AppSettings, Palette, PaletteKind, VizMode};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmFlush, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRoundRectRgn,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, GetStockObject,
    ScreenToClient, SelectObject, SetBkMode, SetTextColor, SetWindowRgn, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT,
    NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetClientRect, GetCursorPos, GetDC, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, LoadCursorW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
    ReleaseDC, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, WaitMessage, GWL_EXSTYLE, HICON,
    HMENU, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, MF_SEPARATOR,
    MF_STRING, MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_PAINT, WM_QUIT, WM_RBUTTONUP, WM_SIZE,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_VISIBLE,
};

pub const WM_SHOW_WIDGET: u32 = WM_APP + 2;
pub const WINDOW_CLASS_NAME: &str = "PulseScopeMainClass";

const WM_TRAYICON: u32 = WM_APP + 1;
const BASE_WIDTH: i32 = 660;
const BASE_HEIGHT: i32 = 250;
const MINI_WIDTH: i32 = 340;
const MINI_HEIGHT: i32 = 116;

const ID_TRAY_TOGGLE: usize = 1001;
const ID_TRAY_SETTINGS: usize = 1002;
const ID_TRAY_EXIT: usize = 1099;

struct DibSurface {
    dc: HDC,
    bmp: HBITMAP,
    old_bmp: *mut c_void,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl DibSurface {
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
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        let dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0);
        if bmp.is_null() || bits_ptr.is_null() {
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
            bits: bits_ptr as *mut u32,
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

struct AppState {
    audio: AudioCapture,
    media_monitor: MediaMonitor,
    media_info: MediaInfo,
    available_sources: Vec<String>,
    analyzer: SpectrumAnalyzer,
    samples: [f32; FFT_SIZE],
    settings: AppSettings,
    settings_path: PathBuf,
    normal_size: (i32, i32),
    surface: Option<DibSurface>,
    visible: bool,
    hovered: bool,
    hover_anim: f32,
    gear_hovered: bool,
    active_audio: bool,
    fps_display: f32,
    last_tick: Instant,
    tray_icon: HICON,
    font_small: HFONT,
    font_title: HFONT,
}

impl AppState {
    fn new() -> Self {
        let settings_path = AppSettings::default_path();
        let settings = AppSettings::load_from_path(&settings_path);
        Self {
            audio: AudioCapture::start_loopback(),
            media_monitor: MediaMonitor::start(),
            media_info: MediaInfo::default(),
            available_sources: Vec::new(),
            analyzer: SpectrumAnalyzer::new(),
            samples: [0.0; FFT_SIZE],
            settings,
            settings_path,
            normal_size: (BASE_WIDTH, BASE_HEIGHT),
            surface: None,
            visible: true,
            hovered: false,
            hover_anim: 0.0,
            gear_hovered: false,
            active_audio: false,
            fps_display: 60.0,
            last_tick: Instant::now(),
            tray_icon: ptr::null_mut(),
            font_small: ptr::null_mut(),
            font_title: ptr::null_mut(),
        }
    }

    fn save(&self) {
        let _ = self.settings.save_to_path(&self.settings_path);
    }
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
    static MAIN_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static DPI_CELL: Cell<i32> = const { Cell::new(96) };
}

fn with_state<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP_STATE.with(|cell| cell.borrow_mut().as_mut().map(f))
}

fn main_hwnd() -> HWND {
    MAIN_HWND.with(Cell::get)
}

fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn current_settings_and_sources() -> (AppSettings, Vec<String>) {
    with_state(|s| (s.settings.clone(), s.available_sources.clone())).unwrap_or_default()
}

pub fn set_mode(mode: VizMode) {
    with_state(|s| {
        s.settings.mode = mode;
        s.save();
    });
}

pub fn set_palette(palette: PaletteKind) {
    let pal_colors = with_state(|s| {
        s.settings.palette = palette;
        s.save();
        s.settings.palette.colors_with_custom(s.settings.custom_colors)
    });
    if let Some(pal) = pal_colors {
        apply_dwm(main_hwnd(), pal);
    }
}

pub fn set_custom_color(slot: usize, color: (u8, u8, u8)) {
    let pal_colors = with_state(|s| {
        match slot {
            0 => s.settings.custom_colors.stop_a = color,
            1 => s.settings.custom_colors.stop_b = color,
            _ => s.settings.custom_colors.stop_c = color,
        }
        s.settings.palette = PaletteKind::Custom;
        s.save();
        s.settings.palette.colors_with_custom(s.settings.custom_colors)
    });
    if let Some(pal) = pal_colors {
        apply_dwm(main_hwnd(), pal);
    }
}

pub fn set_opacity_pct(pct: u8) {
    let alpha = with_state(|s| {
        s.settings.opacity_pct = pct.clamp(35, 100);
        s.save();
        s.settings.alpha_byte()
    });
    if let Some(a) = alpha {
        apply_alpha(main_hwnd(), a);
    }
}

pub fn set_show_media(show: bool) {
    with_state(|s| {
        s.settings.show_media = show;
        s.save();
    });
}

pub fn set_preferred_source(source: String) {
    with_state(|s| {
        s.settings.preferred_source = source;
        s.save();
    });
}

pub fn set_topmost(topmost: bool) {
    with_state(|s| {
        s.settings.topmost = topmost;
        s.save();
    });
    apply_topmost(main_hwnd(), topmost);
}

pub fn set_click_through(enabled: bool) {
    with_state(|s| {
        s.settings.click_through = enabled;
        s.save();
    });
    apply_click_through(main_hwnd(), enabled);
}

pub fn set_mini_mode(enabled: bool) {
    let hwnd = main_hwnd();
    let dpi = DPI_CELL.with(Cell::get);
    let mut cur_rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if !hwnd.is_null() {
        unsafe {
            GetWindowRect(hwnd, &mut cur_rc);
        }
    }

    let target = with_state(|s| {
        if enabled && !s.settings.mini_mode && cur_rc.right > cur_rc.left {
            s.normal_size = (cur_rc.right - cur_rc.left, cur_rc.bottom - cur_rc.top);
        }
        s.settings.mini_mode = enabled;
        s.save();
        if enabled {
            (scale(MINI_WIDTH, dpi), scale(MINI_HEIGHT, dpi))
        } else {
            s.normal_size
        }
    });

    if let Some((w, h)) = target {
        if !hwnd.is_null() {
            unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            apply_rounded_region(hwnd, w, h, dpi);
        }
    }
}

pub fn request_exit() {
    unsafe {
        PostQuitMessage(0);
    }
}

fn apply_rounded_region(hwnd: HWND, w: i32, h: i32, dpi: i32) {
    if hwnd.is_null() || w <= 0 || h <= 0 {
        return;
    }
    let r = scale(16, dpi) * 2;
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r);
        if !rgn.is_null() {
            SetWindowRgn(hwnd, rgn, 1);
        }
    }
}

fn create_font(px_height: i32, weight: i32, dpi: i32) -> HFONT {
    let face = to_wide("Segoe UI Variable Text");
    unsafe {
        CreateFontW(
            -scale(px_height, dpi),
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

fn apply_dwm(hwnd: HWND, pal: Palette) {
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let corner: i32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let border = rgb(pal.border);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &border as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

fn apply_topmost(hwnd: HWND, topmost: bool) {
    let insert_after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    unsafe {
        SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn apply_click_through(hwnd: HWND, enabled: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex = if enabled {
            ex | WS_EX_TRANSPARENT as isize
        } else {
            ex & !(WS_EX_TRANSPARENT as isize)
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn apply_alpha(hwnd: HWND, alpha: u8) {
    unsafe {
        SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
    }
}

fn toggle_visibility(hwnd: HWND) {
    let now_visible = with_state(|s| {
        s.visible = !s.visible;
        s.visible
    })
    .unwrap_or(true);
    unsafe {
        ShowWindow(hwnd, if now_visible { SW_SHOW } else { SW_HIDE });
    }
}

fn show_widget(hwnd: HWND) {
    with_state(|s| s.visible = true);
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn cursor_hover_state(hwnd: HWND, hover_anim: f32) -> (bool, bool) {
    let mut pt = POINT { x: 0, y: 0 };
    let mut wr = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetCursorPos(&mut pt) == 0 || GetWindowRect(hwnd, &mut wr) == 0 {
            return (false, false);
        }
    }
    let hovered = pt.x >= wr.left && pt.x < wr.right && pt.y >= wr.top && pt.y < wr.bottom;
    if !hovered {
        return (false, false);
    }

    let mut cpt = pt;
    let mut cr = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        ScreenToClient(hwnd, &mut cpt);
        GetClientRect(hwnd, &mut cr);
    }
    let w = cr.right - cr.left;
    let dpi = DPI_CELL.with(Cell::get);
    let (l, t, r, b) = gear_button_rect(w, dpi, hover_anim);
    let on_gear = cpt.x >= l && cpt.x <= r && cpt.y >= t && cpt.y <= b;
    (true, on_gear)
}

unsafe fn render_to_dc(hwnd: HWND, hdc_screen: HDC) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return;
    }

    let dpi = DPI_CELL.with(Cell::get);

    with_state(|state| {
        let needs_new = state
            .surface
            .as_ref()
            .map(|s| s.w != w || s.h != h)
            .unwrap_or(true);
        if needs_new {
            if let Some(old) = state.surface.take() {
                old.destroy();
            }
            state.surface = DibSurface::new(hdc_screen, w, h);
        }

        let Some(surf) = state.surface.as_ref() else {
            return;
        };

        let pixels = std::slice::from_raw_parts_mut(surf.bits, (w as usize) * (h as usize));
        let view = FrameView {
            bands: &state.analyzer.bands,
            peaks: &state.analyzer.peaks,
            bass: state.analyzer.bass,
            mode: state.settings.mode,
            palette: state.settings.palette,
            custom_colors: state.settings.custom_colors,
            phase: state.analyzer.phase(),
            dpi,
            hover_anim: state.hover_anim,
            gear_hovered: state.gear_hovered,
        };
        render_frame_pixels(pixels, w as usize, h as usize, &view);

        let pal = state
            .settings
            .palette
            .colors_with_custom(state.settings.custom_colors);
        SetBkMode(surf.dc, TRANSPARENT as i32);

        let (gear_left, _, _, _) = gear_button_rect(w, dpi, state.hover_anim);
        let right_edge = (gear_left - scale(10, dpi)).min(w - scale(14, dpi));
        let status_reserve = if state.hovered { scale(125, dpi) } else { 0 };
        let media_text = state.media_info.format_display();
        let show_np = state.settings.show_media && !media_text.is_empty();

        if show_np {
            let dot_r = scale(4, dpi).max(3);
            let dot_x = scale(20, dpi);
            let dot_y = scale(20, dpi);
            let dot_color = if state.media_info.is_playing {
                pal.accent
            } else {
                pal.muted
            };
            let dot_brush = CreateSolidBrush(rgb(dot_color));
            let null_pen = GetStockObject(NULL_PEN);
            let ob = SelectObject(surf.dc, dot_brush);
            let op = SelectObject(surf.dc, null_pen);
            Ellipse(
                surf.dc,
                dot_x - dot_r,
                dot_y - dot_r,
                dot_x + dot_r,
                dot_y + dot_r,
            );
            SelectObject(surf.dc, ob);
            SelectObject(surf.dc, op);
            DeleteObject(dot_brush);

            let old_f = SelectObject(surf.dc, state.font_title);
            SetTextColor(surf.dc, rgb(pal.text));
            let mut left_rc = RECT {
                left: scale(30, dpi),
                top: scale(8, dpi),
                right: (right_edge - status_reserve).max(scale(80, dpi)),
                bottom: scale(32, dpi),
            };
            let wide = to_wide(&media_text);
            DrawTextW(
                surf.dc,
                wide.as_ptr(),
                -1,
                &mut left_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(surf.dc, old_f);
        } else if state.hovered {
            let old_f = SelectObject(surf.dc, state.font_title);
            SetTextColor(surf.dc, rgb(pal.text));
            let mut left_rc = RECT {
                left: scale(18, dpi),
                top: scale(8, dpi),
                right: (right_edge - status_reserve).max(scale(80, dpi)),
                bottom: scale(32, dpi),
            };
            let title = to_wide("PulseScope");
            DrawTextW(
                surf.dc,
                title.as_ptr(),
                -1,
                &mut left_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(surf.dc, old_f);
        }

        if state.hovered && !state.settings.mini_mode {
            let old_f = SelectObject(surf.dc, state.font_small);
            SetTextColor(surf.dc, rgb(pal.muted));
            let state_text = if state.active_audio { "LIVE" } else { "IDLE" };
            let right_text = to_wide(&format!(
                "{} • {:.0} FPS • {}",
                state.settings.mode.label_ru(),
                state.fps_display,
                state_text
            ));
            let mut right_rc = RECT {
                left: (right_edge - status_reserve).max(scale(110, dpi)),
                top: scale(8, dpi),
                right: right_edge.max(scale(130, dpi)),
                bottom: scale(32, dpi),
            };
            DrawTextW(
                surf.dc,
                right_text.as_ptr(),
                -1,
                &mut right_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(surf.dc, old_f);
        }

        BitBlt(hdc_screen, 0, 0, w, h, surf.dc, 0, 0, SRCCOPY);
    });
}

fn tick_and_draw(hwnd: HWND) {
    let prev_anim = with_state(|s| s.hover_anim).unwrap_or(0.0);
    let (hovered, gear_hovered) = cursor_hover_state(hwnd, prev_anim);
    let visible = with_state(|state| {
        if !state.visible {
            return false;
        }
        let now = Instant::now();
        let raw_dt = now.duration_since(state.last_tick).as_secs_f32();
        let dt = raw_dt.clamp(0.001, 0.08);
        state.last_tick = now;
        if raw_dt > 0.0005 {
            let inst_fps = (1.0 / raw_dt).clamp(1.0, 480.0);
            state.fps_display += (inst_fps - state.fps_display) * 0.08;
        }
        state.hovered = hovered;
        state.gear_hovered = gear_hovered;

        let target_anim = if hovered { 1.0 } else { 0.0 };
        let k = 1.0 - (-16.0 * dt).exp();
        state.hover_anim += (target_anim - state.hover_anim) * k;

        let (sr, active, _) = state.audio.snapshot(&mut state.samples);
        state.active_audio = active;

        let pref = if state.settings.preferred_source.is_empty() {
            None
        } else {
            Some(state.settings.preferred_source.as_str())
        };
        let snap = state.media_monitor.snapshot(pref);
        state.media_info = snap.current;

        let mut names: Vec<String> = Vec::new();
        for sess in &snap.sessions {
            if !sess.app_name.is_empty()
                && !names.iter().any(|n| n.eq_ignore_ascii_case(&sess.app_name))
            {
                names.push(sess.app_name.clone());
            }
        }
        state.available_sources = names;

        state.analyzer.update(&state.samples, sr, dt, active);
        true
    })
    .unwrap_or(false);

    if visible {
        unsafe {
            let hdc = GetDC(hwnd);
            if !hdc.is_null() {
                render_to_dc(hwnd, hdc);
                ReleaseDC(hwnd, hdc);
            }
        }
    }
}

fn show_tray_menu(hwnd: HWND) {
    let visible = with_state(|s| s.visible).unwrap_or(true);
    unsafe {
        let menu: HMENU = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let t_toggle = to_wide(if visible {
            "Скрыть виджет"
        } else {
            "Показать виджет"
        });
        let t_settings = to_wide("Настройки...");
        let t_exit = to_wide("Выход");

        AppendMenuW(menu, MF_STRING, ID_TRAY_TOGGLE, t_toggle.as_ptr());
        AppendMenuW(menu, MF_STRING, ID_TRAY_SETTINGS, t_settings.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT, t_exit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(menu);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as i32;
            let h = ((lparam >> 16) & 0xFFFF) as i32;
            let dpi = DPI_CELL.with(Cell::get);
            apply_rounded_region(hwnd, w, h, dpi);
            0
        }
        WM_NCHITTEST => {
            let (mini, ct) = with_state(|s| (s.settings.mini_mode, s.settings.click_through))
                .unwrap_or((false, false));
            if mini || ct {
                return HTCLIENT as LRESULT;
            }
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let mut wr = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetWindowRect(hwnd, &mut wr);
            let grip = scale(6, DPI_CELL.with(Cell::get));
            let on_left = x < wr.left + grip;
            let on_right = x >= wr.right - grip;
            let on_top = y < wr.top + grip;
            let on_bottom = y >= wr.bottom - grip;

            let hit = match (on_left, on_right, on_top, on_bottom) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => HTCLIENT,
            };
            hit as LRESULT
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            render_to_dc(hwnd, hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_LBUTTONDOWN => {
            let (ct, anim) = with_state(|s| (s.settings.click_through, s.hover_anim))
                .unwrap_or((false, 0.0));
            if !ct {
                let (_, on_gear) = cursor_hover_state(hwnd, anim);
                if anim > 0.25 && on_gear {
                    settings_ui::open_settings(hwnd);
                } else {
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                }
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let next = with_state(|s| {
                s.settings.mode = s.settings.mode.next();
                s.save();
                s.settings.mode
            });
            if next.is_some() {
                settings_ui::sync_settings_ui();
            }
            0
        }
        WM_RBUTTONUP => {
            settings_ui::open_settings(hwnd);
            0
        }
        WM_KEYDOWN => {
            match wparam as u32 {
                0x31 => {
                    set_mode(VizMode::Bars);
                    settings_ui::sync_settings_ui();
                }
                0x32 => {
                    set_mode(VizMode::Mirror);
                    settings_ui::sync_settings_ui();
                }
                0x33 => {
                    set_mode(VizMode::Radial);
                    settings_ui::sync_settings_ui();
                }
                0x20 | 0x09 => {
                    let mode = with_state(|s| s.settings.mode.next()).unwrap_or(VizMode::Bars);
                    set_mode(mode);
                    settings_ui::sync_settings_ui();
                }
                0x43 => {
                    let pal =
                        with_state(|s| s.settings.palette.next()).unwrap_or(PaletteKind::Aurora);
                    set_palette(pal);
                    settings_ui::sync_settings_ui();
                }
                0x4D => {
                    let next = with_state(|s| !s.settings.show_media).unwrap_or(true);
                    set_show_media(next);
                    settings_ui::sync_settings_ui();
                }
                0x54 => {
                    let next = with_state(|s| !s.settings.topmost).unwrap_or(true);
                    set_topmost(next);
                    settings_ui::sync_settings_ui();
                }
                0x1B => PostQuitMessage(0),
                _ => {}
            }
            0
        }
        WM_SHOW_WIDGET => {
            show_widget(hwnd);
            0
        }
        WM_TRAYICON => {
            let event = lparam as u32;
            if event == WM_LBUTTONUP {
                toggle_visibility(hwnd);
            } else if event == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                ID_TRAY_TOGGLE => toggle_visibility(hwnd),
                ID_TRAY_SETTINGS => settings_ui::open_settings(hwnd),
                ID_TRAY_EXIT => PostQuitMessage(0),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        WM_DESTROY => {
            settings_ui::destroy_settings();
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..std::mem::zeroed()
            };
            Shell_NotifyIconW(NIM_DELETE, &nid);

            let res = with_state(|s| {
                if let Some(surf) = s.surface.take() {
                    surf.destroy();
                }
                let icon = s.tray_icon;
                let fs = s.font_small;
                let ft = s.font_title;
                s.tray_icon = ptr::null_mut();
                s.font_small = ptr::null_mut();
                s.font_title = ptr::null_mut();
                (icon, fs, ft)
            });
            if let Some((icon, fs, ft)) = res {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                if !fs.is_null() {
                    DeleteObject(fs);
                }
                if !ft.is_null() {
                    DeleteObject(ft);
                }
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run() {
    let initial = AppState::new();
    let initial_pal = initial
        .settings
        .palette
        .colors_with_custom(initial.settings.custom_colors);
    let initial_alpha = initial.settings.alpha_byte();
    let initial_topmost = initial.settings.topmost;
    let initial_ct = initial.settings.click_through;
    let initial_mini = initial.settings.mini_mode;

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(initial);
    });

    unsafe {
        timeBeginPeriod(1);

        let hinstance: HINSTANCE = GetModuleHandleW(ptr::null());
        let cursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
        let class_name = to_wide(WINDOW_CLASS_NAME);

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            hbrBackground: ptr::null_mut(),
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let title = to_wide("PulseScope");

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            100,
            100,
            BASE_WIDTH,
            BASE_HEIGHT,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            timeEndPeriod(1);
            return;
        }
        MAIN_HWND.with(|c| c.set(hwnd));

        let dpi = {
            let d = GetDpiForWindow(hwnd) as i32;
            if d > 0 { d } else { 96 }
        };
        DPI_CELL.with(|c| c.set(dpi));

        let normal_w = scale(BASE_WIDTH, dpi);
        let normal_h = scale(BASE_HEIGHT, dpi);
        with_state(|s| s.normal_size = (normal_w, normal_h));

        let (w, h) = if initial_mini {
            (scale(MINI_WIDTH, dpi), scale(MINI_HEIGHT, dpi))
        } else {
            (normal_w, normal_h)
        };
        let x = ((screen_w - w) / 2).max(20);
        let y = (screen_h - h - scale(72, dpi)).max(20);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        apply_rounded_region(hwnd, w, h, dpi);

        let font_small = create_font(11, FW_NORMAL as i32, dpi);
        let font_title = create_font(13, FW_SEMIBOLD as i32, dpi);
        let tray_icon = create_tray_icon();

        with_state(|s| {
            s.font_small = font_small;
            s.font_title = font_title;
            s.tray_icon = tray_icon;
        });

        apply_dwm(hwnd, initial_pal);
        apply_alpha(hwnd, initial_alpha);
        apply_topmost(hwnd, initial_topmost);
        if initial_ct {
            apply_click_through(hwnd, true);
        }

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: tray_icon,
            ..std::mem::zeroed()
        };
        let tip = to_wide("PulseScope — Аудио-визуализатор");
        let len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&tip[..len]);
        Shell_NotifyIconW(NIM_ADD, &nid);

        // VSync-paced message loop: automatically matches monitor's full refresh rate (60/120/144/240+ Hz)
        let mut msg: MSG = std::mem::zeroed();
        'main: loop {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break 'main;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let is_vis = with_state(|s| s.visible).unwrap_or(false);
            if is_vis {
                tick_and_draw(hwnd);
                let _ = DwmFlush();
            } else {
                WaitMessage();
            }
        }

        timeEndPeriod(1);
    }
}
