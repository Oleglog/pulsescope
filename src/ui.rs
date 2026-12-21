use crate::audio::AudioCapture;
use crate::dsp::{SpectrumAnalyzer, FFT_SIZE, NUM_BANDS};
use crate::icon::create_tray_icon;
use crate::theme::{lerp_rgb, rgb, Palette, PaletteKind, VizMode};
use std::cell::{Cell, RefCell};
use std::f32::consts::PI;
use std::ffi::c_void;
use std::ptr;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    GetStockObject, InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode,
    SetTextColor, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL,
    FW_SEMIBOLD, HBITMAP, HDC, HFONT, NULL_BRUSH, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassW, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, GWL_EXSTYLE,
    HICON, HMENU, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};

pub const WM_SHOW_WIDGET: u32 = WM_APP + 2;
pub const WINDOW_CLASS_NAME: &str = "PulseScopeMainClass";

const WM_TRAYICON: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;
const FRAME_MS: u32 = 16;

const BASE_WIDTH: i32 = 640;
const BASE_HEIGHT: i32 = 240;

const ID_MENU_TOGGLE_VIS: usize = 1001;
const ID_MENU_MODE_BARS: usize = 1010;
const ID_MENU_MODE_MIRROR: usize = 1011;
const ID_MENU_MODE_RADIAL: usize = 1012;
const ID_MENU_PAL_CYAN: usize = 1020;
const ID_MENU_PAL_SUNSET: usize = 1021;
const ID_MENU_PAL_EMERALD: usize = 1022;
const ID_MENU_PAL_MONO: usize = 1023;
const ID_MENU_TOPMOST: usize = 1030;
const ID_MENU_CLICK_THROUGH: usize = 1031;
const ID_MENU_ALPHA_100: usize = 1040;
const ID_MENU_ALPHA_85: usize = 1041;
const ID_MENU_ALPHA_70: usize = 1042;
const ID_MENU_EXIT: usize = 1099;

struct AppState {
    audio: AudioCapture,
    analyzer: SpectrumAnalyzer,
    samples: [f32; FFT_SIZE],
    mode: VizMode,
    palette_kind: PaletteKind,
    topmost: bool,
    click_through: bool,
    alpha: u8,
    visible: bool,
    hovered: bool,
    active_audio: bool,
    status_label: String,
    last_tick: Instant,
    tray_icon: HICON,
    font_small: HFONT,
    font_title: HFONT,
}

impl AppState {
    fn new() -> Self {
        Self {
            audio: AudioCapture::start_loopback(),
            analyzer: SpectrumAnalyzer::new(),
            samples: [0.0; FFT_SIZE],
            mode: VizMode::Bars,
            palette_kind: PaletteKind::CyanNeon,
            topmost: true,
            click_through: false,
            alpha: 232,
            visible: true,
            hovered: false,
            active_audio: false,
            status_label: String::new(),
            last_tick: Instant::now(),
            tray_icon: ptr::null_mut(),
            font_small: ptr::null_mut(),
            font_title: ptr::null_mut(),
        }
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

fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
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

fn check_hovered(hwnd: HWND) -> bool {
    let mut pt = POINT { x: 0, y: 0 };
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetCursorPos(&mut pt) == 0 || GetWindowRect(hwnd, &mut rc) == 0 {
            return false;
        }
    }
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}

unsafe fn draw_bars(
    hdc: HDC,
    rc: &RECT,
    bands: &[f32; NUM_BANDS],
    peaks: &[f32; NUM_BANDS],
    pal: Palette,
    dpi: i32,
) {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let pad_x = scale(22, dpi);
    let pad_top = scale(34, dpi);
    let pad_bottom = scale(24, dpi);

    let area_w = (w - pad_x * 2).max(10);
    let area_h = (h - pad_top - pad_bottom).max(10);
    let base_y = h - pad_bottom;

    let slot_w = area_w as f32 / NUM_BANDS as f32;
    let gap = (slot_w * 0.24).max(1.0);
    let bar_w = (slot_w - gap).max(2.0).round() as i32;
    let radius = (bar_w / 2).clamp(2, scale(6, dpi));

    let null_pen = GetStockObject(NULL_PEN);
    let old_pen = SelectObject(hdc, null_pen);
    let peak_brush = CreateSolidBrush(rgb(pal.peak));
    let cap_h = scale(3, dpi).max(2);

    for b in 0..NUM_BANDS {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let color = lerp_rgb(pal.start, pal.end, t);
        let brush = CreateSolidBrush(rgb(color));
        let old_b = SelectObject(hdc, brush);

        let x = pad_x + (b as f32 * slot_w + gap * 0.5).round() as i32;
        let bar_h = (bands[b] * area_h as f32).round() as i32;
        let bar_h = bar_h.max(scale(4, dpi));
        let y_top = (base_y - bar_h).max(pad_top);

        RoundRect(hdc, x, y_top, x + bar_w, base_y, radius, radius);

        SelectObject(hdc, old_b);
        DeleteObject(brush);

        // Peak cap
        let peak_y = (base_y - (peaks[b] * area_h as f32).round() as i32 - cap_h - scale(2, dpi))
            .max(pad_top - cap_h);
        if peaks[b] > 0.08 && peak_y + cap_h < y_top {
            let old_pb = SelectObject(hdc, peak_brush);
            RoundRect(
                hdc,
                x,
                peak_y,
                x + bar_w,
                peak_y + cap_h,
                scale(2, dpi),
                scale(2, dpi),
            );
            SelectObject(hdc, old_pb);
        }
    }

    DeleteObject(peak_brush);
    SelectObject(hdc, old_pen);
}

unsafe fn draw_mirror(hdc: HDC, rc: &RECT, bands: &[f32; NUM_BANDS], pal: Palette, dpi: i32) {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let pad_x = scale(22, dpi);
    let pad_y = scale(32, dpi);
    let center_y = h / 2 + scale(4, dpi);
    let half_h = ((h / 2) - pad_y).max(10);
    let area_w = (w - pad_x * 2).max(10);

    let slot_w = area_w as f32 / NUM_BANDS as f32;
    let gap = (slot_w * 0.28).max(1.0);
    let bar_w = (slot_w - gap).max(2.0).round() as i32;
    let radius = (bar_w / 2).clamp(2, scale(6, dpi));

    let line_pen = CreatePen(PS_SOLID, 1, rgb(pal.border));
    let old_p = SelectObject(hdc, line_pen);
    MoveToEx(hdc, pad_x, center_y, ptr::null_mut());
    LineTo(hdc, w - pad_x, center_y);
    SelectObject(hdc, old_p);
    DeleteObject(line_pen);

    let null_pen = GetStockObject(NULL_PEN);
    let old_pen = SelectObject(hdc, null_pen);

    for b in 0..NUM_BANDS {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let color = lerp_rgb(pal.start, pal.end, t);
        let brush = CreateSolidBrush(rgb(color));
        let old_b = SelectObject(hdc, brush);

        // Mirror symmetrically from the center outward
        let idx = if b < NUM_BANDS / 2 {
            NUM_BANDS / 2 - 1 - b
        } else {
            b - NUM_BANDS / 2
        };
        let amp = bands[idx.min(NUM_BANDS - 1)];
        let span = (amp * half_h as f32).round() as i32;
        let span = span.max(scale(3, dpi));
        let x = pad_x + (b as f32 * slot_w + gap * 0.5).round() as i32;

        RoundRect(
            hdc,
            x,
            center_y - span,
            x + bar_w,
            center_y + span,
            radius,
            radius,
        );

        SelectObject(hdc, old_b);
        DeleteObject(brush);
    }

    SelectObject(hdc, old_pen);
}

unsafe fn draw_radial(
    hdc: HDC,
    rc: &RECT,
    bands: &[f32; NUM_BANDS],
    bass: f32,
    pal: Palette,
    dpi: i32,
) {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let cx = w / 2;
    let cy = h / 2 + scale(4, dpi);
    let min_dim = w.min(h) as f32;
    let base_r = min_dim * 0.24 + bass * scale(10, dpi) as f32;
    let max_len = min_dim * 0.21;

    // Subtle pulsing core halo
    let halo_r = (base_r * 1.12).round() as i32;
    let halo_brush = CreateSolidBrush(rgb(pal.glow));
    let null_pen = GetStockObject(NULL_PEN);
    let old_b = SelectObject(hdc, halo_brush);
    let old_p = SelectObject(hdc, null_pen);
    Ellipse(hdc, cx - halo_r, cy - halo_r, cx + halo_r, cy + halo_r);
    SelectObject(hdc, old_b);
    DeleteObject(halo_brush);

    // Dark inner circle
    let core_r = (base_r * 0.88).round() as i32;
    let core_brush = CreateSolidBrush(rgb(pal.bg));
    let core_pen = CreatePen(PS_SOLID, scale(2, dpi).max(1), rgb(pal.border));
    let old_cb = SelectObject(hdc, core_brush);
    let old_cp = SelectObject(hdc, core_pen);
    Ellipse(hdc, cx - core_r, cy - core_r, cx + core_r, cy + core_r);
    SelectObject(hdc, old_cb);
    SelectObject(hdc, old_cp);
    DeleteObject(core_brush);
    DeleteObject(core_pen);

    SelectObject(hdc, old_p);

    // Radial spokes
    let spoke_w = scale(3, dpi).max(2);
    for (b, &amp) in bands.iter().enumerate() {
        let t = b as f32 / (NUM_BANDS - 1) as f32;
        let angle = t * 2.0 * PI - PI * 0.5;
        let r0 = base_r;
        let r1 = base_r + (amp * max_len).max(scale(4, dpi) as f32);

        let x0 = cx + (angle.cos() * r0).round() as i32;
        let y0 = cy + (angle.sin() * r0).round() as i32;
        let x1 = cx + (angle.cos() * r1).round() as i32;
        let y1 = cy + (angle.sin() * r1).round() as i32;

        let color = lerp_rgb(pal.start, pal.end, t);
        let pen = CreatePen(PS_SOLID, spoke_w, rgb(color));
        let old_sp = SelectObject(hdc, pen);
        MoveToEx(hdc, x0, y0, ptr::null_mut());
        LineTo(hdc, x1, y1);
        SelectObject(hdc, old_sp);
        DeleteObject(pen);
    }

    let null_brush = GetStockObject(NULL_BRUSH);
    SelectObject(hdc, null_brush);
}

unsafe fn render_frame(hwnd: HWND, hdc_screen: HDC) {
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
    let mem_dc = CreateCompatibleDC(hdc_screen);
    let mem_bmp: HBITMAP = CreateCompatibleBitmap(hdc_screen, w, h);
    let old_bmp = SelectObject(mem_dc, mem_bmp);

    let snapshot = with_state(|state| {
        (
            state.analyzer.bands,
            state.analyzer.peaks,
            state.analyzer.bass,
            state.mode,
            state.palette_kind,
            state.hovered,
            state.active_audio,
            state.status_label.clone(),
            state.font_small,
            state.font_title,
        )
    });

    if let Some((bands, peaks, bass, mode, pal_kind, hovered, active, status, font_small, font_title)) =
        snapshot
    {
        let pal = pal_kind.colors();
        let bg_brush = CreateSolidBrush(rgb(pal.bg));
        FillRect(mem_dc, &rc, bg_brush);
        DeleteObject(bg_brush);

        match mode {
            VizMode::Bars => draw_bars(mem_dc, &rc, &bands, &peaks, pal, dpi),
            VizMode::Mirror => draw_mirror(mem_dc, &rc, &bands, pal, dpi),
            VizMode::Radial => draw_radial(mem_dc, &rc, &bands, bass, pal, dpi),
        }

        // Minimal top overlay bar (always shows subtle title on hover)
        if hovered {
            SetBkMode(mem_dc, TRANSPARENT as i32);
            let old_f = SelectObject(mem_dc, font_title);
            SetTextColor(mem_dc, rgb(pal.text));
            let title = to_wide("PulseScope");
            let mut left_rc = RECT {
                left: scale(18, dpi),
                top: scale(8, dpi),
                right: w / 2,
                bottom: scale(28, dpi),
            };
            DrawTextW(
                mem_dc,
                title.as_ptr(),
                -1,
                &mut left_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, font_small);
            SetTextColor(mem_dc, rgb(pal.muted));
            let state_text = if active { "LIVE" } else { "IDLE" };
            let right_text = to_wide(&format!(
                "{}  •  {}  •  {}  •  ПКМ — меню",
                mode.label_ru(),
                pal_kind.label_ru(),
                state_text
            ));
            let mut right_rc = RECT {
                left: scale(120, dpi),
                top: scale(8, dpi),
                right: w - scale(16, dpi),
                bottom: scale(28, dpi),
            };
            DrawTextW(
                mem_dc,
                right_text.as_ptr(),
                -1,
                &mut right_rc,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            if !status.is_empty() {
                let mut foot_rc = RECT {
                    left: scale(18, dpi),
                    top: h - scale(22, dpi),
                    right: w - scale(18, dpi),
                    bottom: h - scale(4, dpi),
                };
                let foot = to_wide(&status);
                DrawTextW(
                    mem_dc,
                    foot.as_ptr(),
                    -1,
                    &mut foot_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            }
            SelectObject(mem_dc, old_f);
        }
    }

    BitBlt(hdc_screen, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(mem_bmp);
    DeleteDC(mem_dc);
}

fn show_context_menu(hwnd: HWND) {
    let info = with_state(|s| (s.mode, s.palette_kind, s.topmost, s.click_through, s.alpha, s.visible));
    let Some((mode, pal_kind, topmost, click_through, alpha, visible)) = info else {
        return;
    };

    unsafe {
        let menu: HMENU = CreatePopupMenu();
        if menu.is_null() {
            return;
        }

        let check = |cond: bool| MF_STRING | if cond { MF_CHECKED } else { MF_UNCHECKED };

        let t_toggle = to_wide(if visible { "Скрыть виджет" } else { "Показать виджет" });
        AppendMenuW(menu, MF_STRING, ID_MENU_TOGGLE_VIS, t_toggle.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let m_bars = to_wide("Режим: Спектр (1)");
        let m_mirror = to_wide("Режим: Волна (2)");
        let m_radial = to_wide("Режим: Пульс (3)");
        AppendMenuW(menu, check(mode == VizMode::Bars), ID_MENU_MODE_BARS, m_bars.as_ptr());
        AppendMenuW(menu, check(mode == VizMode::Mirror), ID_MENU_MODE_MIRROR, m_mirror.as_ptr());
        AppendMenuW(menu, check(mode == VizMode::Radial), ID_MENU_MODE_RADIAL, m_radial.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let p_cyan = to_wide("Палитра: Неон");
        let p_sun = to_wide("Палитра: Закат");
        let p_em = to_wide("Палитра: Изумруд");
        let p_mono = to_wide("Палитра: Моно");
        AppendMenuW(menu, check(pal_kind == PaletteKind::CyanNeon), ID_MENU_PAL_CYAN, p_cyan.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Sunset), ID_MENU_PAL_SUNSET, p_sun.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Emerald), ID_MENU_PAL_EMERALD, p_em.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Mono), ID_MENU_PAL_MONO, p_mono.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let o_top = to_wide("Поверх всех окон (T)");
        let o_ct = to_wide("Сквозные клики (click-through)");
        AppendMenuW(menu, check(topmost), ID_MENU_TOPMOST, o_top.as_ptr());
        AppendMenuW(menu, check(click_through), ID_MENU_CLICK_THROUGH, o_ct.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let a_100 = to_wide("Прозрачность: 100%");
        let a_85 = to_wide("Прозрачность: 90%");
        let a_70 = to_wide("Прозрачность: 75%");
        AppendMenuW(menu, check(alpha == 255), ID_MENU_ALPHA_100, a_100.as_ptr());
        AppendMenuW(menu, check(alpha == 232), ID_MENU_ALPHA_85, a_85.as_ptr());
        AppendMenuW(menu, check(alpha == 192), ID_MENU_ALPHA_70, a_70.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let exit_t = to_wide("Выход (Esc)");
        AppendMenuW(menu, MF_STRING, ID_MENU_EXIT, exit_t.as_ptr());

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

fn handle_command(hwnd: HWND, cmd: usize) {
    match cmd {
        ID_MENU_TOGGLE_VIS => toggle_visibility(hwnd),
        ID_MENU_MODE_BARS => {
            with_state(|s| s.mode = VizMode::Bars);
        }
        ID_MENU_MODE_MIRROR => {
            with_state(|s| s.mode = VizMode::Mirror);
        }
        ID_MENU_MODE_RADIAL => {
            with_state(|s| s.mode = VizMode::Radial);
        }
        ID_MENU_PAL_CYAN | ID_MENU_PAL_SUNSET | ID_MENU_PAL_EMERALD | ID_MENU_PAL_MONO => {
            let kind = match cmd {
                ID_MENU_PAL_CYAN => PaletteKind::CyanNeon,
                ID_MENU_PAL_SUNSET => PaletteKind::Sunset,
                ID_MENU_PAL_EMERALD => PaletteKind::Emerald,
                _ => PaletteKind::Mono,
            };
            with_state(|s| s.palette_kind = kind);
            apply_dwm(hwnd, kind.colors());
        }
        ID_MENU_TOPMOST => {
            let next = with_state(|s| {
                s.topmost = !s.topmost;
                s.topmost
            })
            .unwrap_or(true);
            apply_topmost(hwnd, next);
        }
        ID_MENU_CLICK_THROUGH => {
            let next = with_state(|s| {
                s.click_through = !s.click_through;
                s.click_through
            })
            .unwrap_or(false);
            apply_click_through(hwnd, next);
        }
        ID_MENU_ALPHA_100 => {
            with_state(|s| s.alpha = 255);
            apply_alpha(hwnd, 255);
        }
        ID_MENU_ALPHA_85 => {
            with_state(|s| s.alpha = 232);
            apply_alpha(hwnd, 232);
        }
        ID_MENU_ALPHA_70 => {
            with_state(|s| s.alpha = 192);
            apply_alpha(hwnd, 192);
        }
        ID_MENU_EXIT => unsafe {
            PostQuitMessage(0);
        },
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == TIMER_ID {
                let hovered = check_hovered(hwnd);
                with_state(|state| {
                    let now = Instant::now();
                    let dt = now
                        .duration_since(state.last_tick)
                        .as_secs_f32()
                        .clamp(0.001, 0.1);
                    state.last_tick = now;
                    state.hovered = hovered;

                    let (sr, active, label) = state.audio.snapshot(&mut state.samples);
                    state.active_audio = active;
                    state.status_label = label;
                    state
                        .analyzer
                        .update(&state.samples, sr, dt, active);
                });
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            render_frame(hwnd, hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_LBUTTONDOWN => {
            let ct = with_state(|s| s.click_through).unwrap_or(false);
            if !ct {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            with_state(|s| s.mode = s.mode.next());
            0
        }
        WM_RBUTTONUP => {
            show_context_menu(hwnd);
            0
        }
        WM_KEYDOWN => {
            match wparam as u32 {
                0x31 => {
                    with_state(|s| s.mode = VizMode::Bars);
                }
                0x32 => {
                    with_state(|s| s.mode = VizMode::Mirror);
                }
                0x33 => {
                    with_state(|s| s.mode = VizMode::Radial);
                }
                0x20 | 0x09 => {
                    with_state(|s| s.mode = s.mode.next());
                }
                0x43 => {
                    let kind = with_state(|s| {
                        s.palette_kind = s.palette_kind.next();
                        s.palette_kind
                    });
                    if let Some(k) = kind {
                        apply_dwm(hwnd, k.colors());
                    }
                }
                0x54 => handle_command(hwnd, ID_MENU_TOPMOST),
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
                show_context_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            handle_command(hwnd, wparam & 0xFFFF);
            0
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_ID);
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..std::mem::zeroed()
            };
            Shell_NotifyIconW(NIM_DELETE, &nid);

            let res = with_state(|s| {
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
    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(AppState::new());
    });

    unsafe {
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
        let x = ((screen_w - BASE_WIDTH) / 2).max(20);
        let y = (screen_h - BASE_HEIGHT - 80).max(20);
        let title = to_wide("PulseScope");

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_VISIBLE,
            x,
            y,
            BASE_WIDTH,
            BASE_HEIGHT,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        MAIN_HWND.with(|c| c.set(hwnd));

        let dpi = {
            let d = GetDpiForWindow(hwnd) as i32;
            if d > 0 { d } else { 96 }
        };
        DPI_CELL.with(|c| c.set(dpi));

        let w = scale(BASE_WIDTH, dpi);
        let h = scale(BASE_HEIGHT, dpi);
        let x = ((screen_w - w) / 2).max(20);
        let y = (screen_h - h - scale(72, dpi)).max(20);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);

        let font_small = create_font(11, FW_NORMAL as i32, dpi);
        let font_title = create_font(13, FW_SEMIBOLD as i32, dpi);
        let tray_icon = create_tray_icon();

        let (pal, alpha) = with_state(|s| {
            s.font_small = font_small;
            s.font_title = font_title;
            s.tray_icon = tray_icon;
            (s.palette_kind.colors(), s.alpha)
        })
        .unwrap_or((PaletteKind::CyanNeon.colors(), 232));

        apply_dwm(hwnd, pal);
        apply_alpha(hwnd, alpha);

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

        SetTimer(hwnd, TIMER_ID, FRAME_MS, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
