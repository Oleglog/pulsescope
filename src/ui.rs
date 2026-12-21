use crate::audio::AudioCapture;
use crate::dsp::{SpectrumAnalyzer, FFT_SIZE};
use crate::icon::create_tray_icon;
use crate::media::{MediaInfo, MediaMonitor};
use crate::render::{render_frame_pixels, FrameView};
use crate::theme::{rgb, Palette, PaletteKind, VizMode};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, GetStockObject, InvalidateRect,
    SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE,
    FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SRCCOPY, TRANSPARENT,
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
const FRAME_MS: u32 = 12;

const BASE_WIDTH: i32 = 660;
const BASE_HEIGHT: i32 = 250;

const ID_MENU_TOGGLE_VIS: usize = 1001;
const ID_MENU_MODE_BARS: usize = 1010;
const ID_MENU_MODE_MIRROR: usize = 1011;
const ID_MENU_MODE_RADIAL: usize = 1012;
const ID_MENU_PAL_AURORA: usize = 1020;
const ID_MENU_PAL_CYBER: usize = 1021;
const ID_MENU_PAL_SOLAR: usize = 1022;
const ID_MENU_PAL_OCEAN: usize = 1023;
const ID_MENU_PAL_PRISM: usize = 1024;
const ID_MENU_MEDIA: usize = 1029;
const ID_MENU_TOPMOST: usize = 1030;
const ID_MENU_CLICK_THROUGH: usize = 1031;
const ID_MENU_ALPHA_100: usize = 1040;
const ID_MENU_ALPHA_90: usize = 1041;
const ID_MENU_ALPHA_75: usize = 1042;
const ID_MENU_EXIT: usize = 1099;

struct AppState {
    audio: AudioCapture,
    media_monitor: MediaMonitor,
    media_info: MediaInfo,
    analyzer: SpectrumAnalyzer,
    samples: [f32; FFT_SIZE],
    mode: VizMode,
    palette_kind: PaletteKind,
    show_media: bool,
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
            media_monitor: MediaMonitor::start(),
            media_info: MediaInfo::default(),
            analyzer: SpectrumAnalyzer::new(),
            samples: [0.0; FFT_SIZE],
            mode: VizMode::Bars,
            palette_kind: PaletteKind::Aurora,
            show_media: true,
            topmost: true,
            click_through: false,
            alpha: 236,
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

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        },
        bmiColors: [std::mem::zeroed()],
    };

    let mut bits_ptr: *mut c_void = ptr::null_mut();
    let mem_dc = CreateCompatibleDC(hdc_screen);
    let dib: HBITMAP = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0);
    if dib.is_null() || bits_ptr.is_null() {
        if !dib.is_null() {
            DeleteObject(dib);
        }
        DeleteDC(mem_dc);
        return;
    }
    let old_bmp = SelectObject(mem_dc, dib);

    let snapshot = with_state(|state| {
        (
            state.analyzer.bands,
            state.analyzer.peaks,
            state.analyzer.bass,
            state.analyzer.phase(),
            state.mode,
            state.palette_kind,
            state.show_media,
            state.media_info.clone(),
            state.hovered,
            state.active_audio,
            state.status_label.clone(),
            state.font_small,
            state.font_title,
        )
    });

    if let Some((
        bands,
        peaks,
        bass,
        phase,
        mode,
        pal_kind,
        show_media,
        media_info,
        hovered,
        active,
        status,
        font_small,
        font_title,
    )) = snapshot
    {
        let pixel_count = (w as usize) * (h as usize);
        let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, pixel_count);
        let view = FrameView {
            bands: &bands,
            peaks: &peaks,
            bass,
            mode,
            palette: pal_kind,
            phase,
            dpi,
        };
        render_frame_pixels(pixels, w as usize, h as usize, &view);

        let pal = pal_kind.colors();
        SetBkMode(mem_dc, TRANSPARENT as i32);

        let right_reserve = if hovered { scale(235, dpi) } else { scale(18, dpi) };
        let media_text = media_info.format_display();
        let show_np = show_media && !media_text.is_empty();

        if show_np {
            let dot_r = scale(4, dpi).max(3);
            let dot_x = scale(22, dpi);
            let dot_y = scale(18, dpi);
            let dot_color = if media_info.is_playing {
                pal.accent
            } else {
                pal.muted
            };
            let dot_brush = CreateSolidBrush(rgb(dot_color));
            let null_pen = GetStockObject(NULL_PEN);
            let ob = SelectObject(mem_dc, dot_brush);
            let op = SelectObject(mem_dc, null_pen);
            Ellipse(mem_dc, dot_x - dot_r, dot_y - dot_r, dot_x + dot_r, dot_y + dot_r);
            SelectObject(mem_dc, ob);
            SelectObject(mem_dc, op);
            DeleteObject(dot_brush);

            let old_f = SelectObject(mem_dc, font_title);
            SetTextColor(mem_dc, rgb(pal.text));
            let mut left_rc = RECT {
                left: scale(32, dpi),
                top: scale(7, dpi),
                right: (w - right_reserve).max(scale(100, dpi)),
                bottom: scale(29, dpi),
            };
            let wide = to_wide(&media_text);
            DrawTextW(
                mem_dc,
                wide.as_ptr(),
                -1,
                &mut left_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(mem_dc, old_f);
        } else if hovered {
            let old_f = SelectObject(mem_dc, font_title);
            SetTextColor(mem_dc, rgb(pal.text));
            let mut left_rc = RECT {
                left: scale(20, dpi),
                top: scale(7, dpi),
                right: (w - right_reserve).max(scale(100, dpi)),
                bottom: scale(29, dpi),
            };
            let title = to_wide("PulseScope");
            DrawTextW(
                mem_dc,
                title.as_ptr(),
                -1,
                &mut left_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(mem_dc, old_f);
        }

        if hovered {
            let old_f = SelectObject(mem_dc, font_small);
            SetTextColor(mem_dc, rgb(pal.muted));
            let state_text = if active { "LIVE" } else { "IDLE" };
            let right_text = to_wide(&format!(
                "{} • {} • {} • ПКМ — меню",
                mode.label_ru(),
                pal_kind.label_ru(),
                state_text
            ));
            let mut right_rc = RECT {
                left: (w - right_reserve).max(scale(120, dpi)),
                top: scale(7, dpi),
                right: w - scale(16, dpi),
                bottom: scale(29, dpi),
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
                    left: scale(20, dpi),
                    top: h - scale(22, dpi),
                    right: w - scale(20, dpi),
                    bottom: h - scale(4, dpi),
                };
                let foot = to_wide(&status);
                DrawTextW(
                    mem_dc,
                    foot.as_ptr(),
                    -1,
                    &mut foot_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(mem_dc, old_f);
        }
    }

    BitBlt(hdc_screen, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(dib);
    DeleteDC(mem_dc);
}

fn show_context_menu(hwnd: HWND) {
    let info = with_state(|s| {
        (
            s.mode,
            s.palette_kind,
            s.show_media,
            s.topmost,
            s.click_through,
            s.alpha,
            s.visible,
        )
    });
    let Some((mode, pal_kind, show_media, topmost, click_through, alpha, visible)) = info else {
        return;
    };

    unsafe {
        let menu: HMENU = CreatePopupMenu();
        if menu.is_null() {
            return;
        }

        let check = |cond: bool| MF_STRING | if cond { MF_CHECKED } else { MF_UNCHECKED };

        let t_toggle = to_wide(if visible {
            "Скрыть виджет"
        } else {
            "Показать виджет"
        });
        AppendMenuW(menu, MF_STRING, ID_MENU_TOGGLE_VIS, t_toggle.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let m_bars = to_wide("Режим: Спектр (1)");
        let m_mirror = to_wide("Режим: Волна (2)");
        let m_radial = to_wide("Режим: Пульс (3)");
        AppendMenuW(menu, check(mode == VizMode::Bars), ID_MENU_MODE_BARS, m_bars.as_ptr());
        AppendMenuW(menu, check(mode == VizMode::Mirror), ID_MENU_MODE_MIRROR, m_mirror.as_ptr());
        AppendMenuW(menu, check(mode == VizMode::Radial), ID_MENU_MODE_RADIAL, m_radial.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let p_aurora = to_wide("Палитра: Аврора");
        let p_cyber = to_wide("Палитра: Киберпанк");
        let p_solar = to_wide("Палитра: Солнце");
        let p_ocean = to_wide("Палитра: Океан");
        let p_prism = to_wide("Палитра: Радуга");
        AppendMenuW(menu, check(pal_kind == PaletteKind::Aurora), ID_MENU_PAL_AURORA, p_aurora.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Cyberpunk), ID_MENU_PAL_CYBER, p_cyber.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Solar), ID_MENU_PAL_SOLAR, p_solar.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Ocean), ID_MENU_PAL_OCEAN, p_ocean.as_ptr());
        AppendMenuW(menu, check(pal_kind == PaletteKind::Prism), ID_MENU_PAL_PRISM, p_prism.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let o_media = to_wide("Показывать плеер и трек (M)");
        let o_top = to_wide("Поверх всех окон (T)");
        let o_ct = to_wide("Сквозные клики (click-through)");
        AppendMenuW(menu, check(show_media), ID_MENU_MEDIA, o_media.as_ptr());
        AppendMenuW(menu, check(topmost), ID_MENU_TOPMOST, o_top.as_ptr());
        AppendMenuW(menu, check(click_through), ID_MENU_CLICK_THROUGH, o_ct.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        let a_100 = to_wide("Прозрачность: 100%");
        let a_90 = to_wide("Прозрачность: 92%");
        let a_75 = to_wide("Прозрачность: 78%");
        AppendMenuW(menu, check(alpha == 255), ID_MENU_ALPHA_100, a_100.as_ptr());
        AppendMenuW(menu, check(alpha == 236), ID_MENU_ALPHA_90, a_90.as_ptr());
        AppendMenuW(menu, check(alpha == 199), ID_MENU_ALPHA_75, a_75.as_ptr());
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
        ID_MENU_PAL_AURORA
        | ID_MENU_PAL_CYBER
        | ID_MENU_PAL_SOLAR
        | ID_MENU_PAL_OCEAN
        | ID_MENU_PAL_PRISM => {
            let kind = match cmd {
                ID_MENU_PAL_AURORA => PaletteKind::Aurora,
                ID_MENU_PAL_CYBER => PaletteKind::Cyberpunk,
                ID_MENU_PAL_SOLAR => PaletteKind::Solar,
                ID_MENU_PAL_OCEAN => PaletteKind::Ocean,
                _ => PaletteKind::Prism,
            };
            with_state(|s| s.palette_kind = kind);
            apply_dwm(hwnd, kind.colors());
        }
        ID_MENU_MEDIA => {
            with_state(|s| s.show_media = !s.show_media);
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
        ID_MENU_ALPHA_90 => {
            with_state(|s| s.alpha = 236);
            apply_alpha(hwnd, 236);
        }
        ID_MENU_ALPHA_75 => {
            with_state(|s| s.alpha = 199);
            apply_alpha(hwnd, 199);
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
                        .clamp(0.001, 0.08);
                    state.last_tick = now;
                    state.hovered = hovered;

                    let (sr, active, label) = state.audio.snapshot(&mut state.samples);
                    state.active_audio = active;
                    state.status_label = label;
                    state.media_info = state.media_monitor.snapshot();
                    state.analyzer.update(&state.samples, sr, dt, active);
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
                0x4D => handle_command(hwnd, ID_MENU_MEDIA),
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
            timeEndPeriod(1);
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
        .unwrap_or((PaletteKind::Aurora.colors(), 236));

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

        timeEndPeriod(1);
    }
}
