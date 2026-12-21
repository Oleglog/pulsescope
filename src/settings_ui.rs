use crate::theme::{rgb, unpack_rgb, AppSettings, PaletteKind, VizMode};
use crate::ui;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HFONT, OUT_DEFAULT_PRECIS, PS_SOLID,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_SELECTED, TBM_SETPOS, TBM_SETRANGE, TBS_HORZ, TBS_NOTICKS,
};
use windows_sys::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, LoadCursorW, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK,
    BN_CLICKED, BS_AUTOCHECKBOX, BS_OWNERDRAW, CBN_SELCHANGE, CBS_DROPDOWNLIST, CB_ADDSTRING,
    CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_RESETCONTENT, CB_SETCURSEL, HMENU, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SW_HIDE, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_ERASEBKGND, WM_HSCROLL,
    WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_SYSMENU, WS_VISIBLE, WS_VSCROLL,
};

const TBM_GETPOS: u32 = 0x0400; // WM_USER
const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
const BASE_W: i32 = 420;
const BASE_H: i32 = 462;

const BG_COLOR: u32 = rgb((28, 29, 36));
const SURFACE_COLOR: u32 = rgb((42, 44, 54));
const SURFACE_PRESSED: u32 = rgb((58, 62, 76));
const BORDER_COLOR: u32 = rgb((68, 72, 88));
const TEXT_PRIMARY: u32 = rgb((244, 246, 252));
const TEXT_MUTED: u32 = rgb((164, 170, 188));
const ACCENT_COLOR: u32 = rgb((96, 205, 255));
const ACCENT_TEXT: u32 = rgb((10, 14, 22));

const ID_MODE_BARS: isize = 3001;
const ID_MODE_MIRROR: isize = 3002;
const ID_MODE_RADIAL: isize = 3003;

const ID_PAL_AURORA: isize = 3010;
const ID_PAL_CYBER: isize = 3011;
const ID_PAL_SOLAR: isize = 3012;
const ID_PAL_OCEAN: isize = 3013;
const ID_PAL_PRISM: isize = 3014;
const ID_PAL_CUSTOM: isize = 3015;

const ID_COLOR_A: isize = 3020;
const ID_COLOR_B: isize = 3021;
const ID_COLOR_C: isize = 3022;

const ID_SLIDER_ALPHA: isize = 3030;
const ID_LABEL_ALPHA: isize = 3031;

const ID_COMBO_SOURCE: isize = 3040;
const ID_CHK_MEDIA: isize = 3041;

const ID_CHK_TOPMOST: isize = 3050;
const ID_CHK_CLICK_THROUGH: isize = 3051;
const ID_CHK_MINI: isize = 3052;
const ID_BTN_EXIT: isize = 3060;

#[derive(Clone, Copy)]
struct SettingsHandles {
    hwnd: HWND,
    btn_modes: [HWND; 3],
    btn_pals: [HWND; 6],
    btn_swatches: [HWND; 3],
    slider_alpha: HWND,
    label_alpha: HWND,
    combo_source: HWND,
    chk_media: HWND,
    chk_topmost: HWND,
    chk_ct: HWND,
    chk_mini: HWND,
}

impl SettingsHandles {
    const fn empty() -> Self {
        Self {
            hwnd: ptr::null_mut(),
            btn_modes: [ptr::null_mut(); 3],
            btn_pals: [ptr::null_mut(); 6],
            btn_swatches: [ptr::null_mut(); 3],
            slider_alpha: ptr::null_mut(),
            label_alpha: ptr::null_mut(),
            combo_source: ptr::null_mut(),
            chk_media: ptr::null_mut(),
            chk_topmost: ptr::null_mut(),
            chk_ct: ptr::null_mut(),
            chk_mini: ptr::null_mut(),
        }
    }
}

#[derive(Clone, Copy)]
struct SettingsVisuals {
    bg_brush: HBRUSH,
    surface_brush: HBRUSH,
    font_reg: HFONT,
    font_semi: HFONT,
    dpi: i32,
}

impl SettingsVisuals {
    const fn empty() -> Self {
        Self {
            bg_brush: ptr::null_mut(),
            surface_brush: ptr::null_mut(),
            font_reg: ptr::null_mut(),
            font_semi: ptr::null_mut(),
            dpi: 96,
        }
    }
}

thread_local! {
    static HANDLES: Cell<SettingsHandles> = const { Cell::new(SettingsHandles::empty()) };
    static VISUALS: Cell<SettingsVisuals> = const { Cell::new(SettingsVisuals::empty()) };
    static CUSTOM_DIALOG_COLORS: Cell<[u32; 16]> = const { Cell::new([0u32; 16]) };
}

fn sh() -> SettingsHandles {
    HANDLES.with(Cell::get)
}

fn sv() -> SettingsVisuals {
    VISUALS.with(Cell::get)
}

fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn get_text(hwnd: HWND) -> String {
    let len = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW(
            hwnd,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn set_text(hwnd: HWND, text: &str) {
    if !hwnd.is_null() {
        let w = to_wide(text);
        unsafe {
            SetWindowTextW(hwnd, w.as_ptr());
        }
    }
}

fn create_font(px: i32, weight: i32, dpi: i32) -> HFONT {
    let face = to_wide("Segoe UI Variable Text");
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

fn apply_font(hwnd: HWND, font: HFONT) {
    if !hwnd.is_null() && !font.is_null() {
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
        }
    }
}

fn mode_index(m: VizMode) -> usize {
    match m {
        VizMode::Bars => 0,
        VizMode::Mirror => 1,
        VizMode::Radial => 2,
    }
}

fn palette_index(p: PaletteKind) -> usize {
    match p {
        PaletteKind::Aurora => 0,
        PaletteKind::Cyberpunk => 1,
        PaletteKind::Solar => 2,
        PaletteKind::Ocean => 3,
        PaletteKind::Prism => 4,
        PaletteKind::Custom => 5,
    }
}

pub fn sync_settings_ui() {
    let h = sh();
    if h.hwnd.is_null() {
        return;
    }

    let (settings, sources) = ui::current_settings_and_sources();

    unsafe {
        SendMessageW(
            h.slider_alpha,
            TBM_SETPOS,
            1,
            settings.opacity_pct as isize,
        );
        set_text(h.label_alpha, &format!("{}%", settings.opacity_pct));

        SendMessageW(h.chk_media, BM_SETCHECK, usize::from(settings.show_media), 0);
        SendMessageW(h.chk_topmost, BM_SETCHECK, usize::from(settings.topmost), 0);
        SendMessageW(h.chk_ct, BM_SETCHECK, usize::from(settings.click_through), 0);
        SendMessageW(h.chk_mini, BM_SETCHECK, usize::from(settings.mini_mode), 0);

        SendMessageW(h.combo_source, CB_RESETCONTENT, 0, 0);
        let auto_label = to_wide("Авто (активный)");
        SendMessageW(h.combo_source, CB_ADDSTRING, 0, auto_label.as_ptr() as LPARAM);

        let mut selected_idx = 0usize;
        for (i, name) in sources.iter().enumerate() {
            let w = to_wide(name);
            SendMessageW(h.combo_source, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            if !settings.preferred_source.is_empty()
                && name.eq_ignore_ascii_case(&settings.preferred_source)
            {
                selected_idx = i + 1;
            }
        }
        if !settings.preferred_source.is_empty() && selected_idx == 0 {
            let w = to_wide(&settings.preferred_source);
            SendMessageW(h.combo_source, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            selected_idx = sources.len() + 1;
        }
        SendMessageW(h.combo_source, CB_SETCURSEL, selected_idx, 0);

        for btn in h.btn_modes.iter().chain(h.btn_pals.iter()).chain(h.btn_swatches.iter()) {
            if !btn.is_null() {
                InvalidateRect(*btn, ptr::null(), 0);
            }
        }
    }
}

fn open_color_picker(owner: HWND, slot: usize) {
    let (settings, _) = ui::current_settings_and_sources();
    let current_tuple = match slot {
        0 => settings.custom_colors.stop_a,
        1 => settings.custom_colors.stop_b,
        _ => settings.custom_colors.stop_c,
    };

    let mut cust = CUSTOM_DIALOG_COLORS.with(Cell::get);
    let mut cc: CHOOSECOLORW = unsafe { std::mem::zeroed() };
    cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = owner;
    cc.rgbResult = rgb(current_tuple);
    cc.lpCustColors = cust.as_mut_ptr();
    cc.Flags = CC_FULLOPEN | CC_RGBINIT;

    let ok = unsafe { ChooseColorW(&mut cc) };
    CUSTOM_DIALOG_COLORS.with(|c| c.set(cust));

    if ok != 0 {
        let picked = unpack_rgb(cc.rgbResult);
        ui::set_custom_color(slot, picked);
        sync_settings_ui();
    }
}

unsafe fn draw_round_box(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    rc: &RECT,
    fill: u32,
    border: u32,
    radius: i32,
) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, border);
    let ob = SelectObject(hdc, brush);
    let op = SelectObject(hdc, pen);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    DeleteObject(brush);
    DeleteObject(pen);
}

unsafe fn draw_owner_button(dis: &DRAWITEMSTRUCT, settings: &AppSettings) {
    let vis = sv();
    let hdc = dis.hDC;
    FillRect(hdc, &dis.rcItem, vis.bg_brush);

    let id = dis.CtlID as isize;
    let pressed = (dis.itemState & ODS_SELECTED) != 0;
    let radius = scale(6, vis.dpi);

    if (ID_COLOR_A..=ID_COLOR_C).contains(&id) {
        let col = match id {
            ID_COLOR_A => settings.custom_colors.stop_a,
            ID_COLOR_B => settings.custom_colors.stop_b,
            _ => settings.custom_colors.stop_c,
        };
        let border = if pressed { TEXT_PRIMARY } else { BORDER_COLOR };
        draw_round_box(hdc, &dis.rcItem, rgb(col), border, radius);

        let luminance = col.0 as u32 * 299 + col.1 as u32 * 587 + col.2 as u32 * 114;
        let fg = if luminance > 140_000 {
            ACCENT_TEXT
        } else {
            TEXT_PRIMARY
        };
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, fg);
        let old_f = SelectObject(hdc, vis.font_semi);
        let label = to_wide(&get_text(dis.hwndItem));
        let mut rc = dis.rcItem;
        DrawTextW(
            hdc,
            label.as_ptr(),
            -1,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, old_f);
        return;
    }

    let active = match id {
        ID_MODE_BARS..=ID_MODE_RADIAL => (id - ID_MODE_BARS) as usize == mode_index(settings.mode),
        ID_PAL_AURORA..=ID_PAL_CUSTOM => {
            (id - ID_PAL_AURORA) as usize == palette_index(settings.palette)
        }
        _ => false,
    };

    let (fill, border, fg) = if active {
        (ACCENT_COLOR, ACCENT_COLOR, ACCENT_TEXT)
    } else if id == ID_BTN_EXIT {
        (
            if pressed { rgb((120, 40, 46)) } else { rgb((74, 30, 36)) },
            rgb((150, 56, 64)),
            TEXT_PRIMARY,
        )
    } else {
        (
            if pressed { SURFACE_PRESSED } else { SURFACE_COLOR },
            BORDER_COLOR,
            TEXT_PRIMARY,
        )
    };

    draw_round_box(hdc, &dis.rcItem, fill, border, radius);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, fg);
    let old_f = SelectObject(hdc, if active { vis.font_semi } else { vis.font_reg });
    let label = to_wide(&get_text(dis.hwndItem));
    let mut rc = dis.rcItem;
    DrawTextW(
        hdc,
        label.as_ptr(),
        -1,
        &mut rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(hdc, old_f);
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            let brush = sv().bg_brush;
            if !brush.is_null() {
                FillRect(hdc, &rc, brush);
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
            let ctrl = lparam as HWND;
            SetBkColor(hdc, BG_COLOR);
            if ctrl == sh().label_alpha {
                SetTextColor(hdc, ACCENT_COLOR);
            } else {
                SetTextColor(hdc, TEXT_MUTED);
            }
            sv().bg_brush as LRESULT
        }
        WM_CTLCOLORLISTBOX => {
            let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
            SetBkColor(hdc, SURFACE_COLOR);
            SetTextColor(hdc, TEXT_PRIMARY);
            sv().surface_brush as LRESULT
        }
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                let (settings, _) = ui::current_settings_and_sources();
                draw_owner_button(dis, &settings);
                return 1;
            }
            0
        }
        WM_HSCROLL => {
            let ctrl = lparam as HWND;
            if ctrl == sh().slider_alpha {
                let pos = SendMessageW(ctrl, TBM_GETPOS, 0, 0).clamp(35, 100) as u8;
                set_text(sh().label_alpha, &format!("{pos}%"));
                ui::set_opacity_pct(pos);
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as isize;
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            match (id, code) {
                (ID_MODE_BARS, BN_CLICKED) => {
                    ui::set_mode(VizMode::Bars);
                    sync_settings_ui();
                }
                (ID_MODE_MIRROR, BN_CLICKED) => {
                    ui::set_mode(VizMode::Mirror);
                    sync_settings_ui();
                }
                (ID_MODE_RADIAL, BN_CLICKED) => {
                    ui::set_mode(VizMode::Radial);
                    sync_settings_ui();
                }
                (ID_PAL_AURORA, BN_CLICKED) => {
                    ui::set_palette(PaletteKind::Aurora);
                    sync_settings_ui();
                }
                (ID_PAL_CYBER, BN_CLICKED) => {
                    ui::set_palette(PaletteKind::Cyberpunk);
                    sync_settings_ui();
                }
                (ID_PAL_SOLAR, BN_CLICKED) => {
                    ui::set_palette(PaletteKind::Solar);
                    sync_settings_ui();
                }
                (ID_PAL_OCEAN, BN_CLICKED) => {
                    ui::set_palette(PaletteKind::Ocean);
                    sync_settings_ui();
                }
                (ID_PAL_PRISM, BN_CLICKED) => {
                    ui::set_palette(PaletteKind::Prism);
                    sync_settings_ui();
                }
                (ID_PAL_CUSTOM, BN_CLICKED) => {
                    ui::set_palette(PaletteKind::Custom);
                    sync_settings_ui();
                }
                (ID_COLOR_A, BN_CLICKED) => open_color_picker(hwnd, 0),
                (ID_COLOR_B, BN_CLICKED) => open_color_picker(hwnd, 1),
                (ID_COLOR_C, BN_CLICKED) => open_color_picker(hwnd, 2),
                (ID_COMBO_SOURCE, CBN_SELCHANGE) => {
                    let idx = SendMessageW(sh().combo_source, CB_GETCURSEL, 0, 0);
                    if idx <= 0 {
                        ui::set_preferred_source(String::new());
                    } else {
                        let len = SendMessageW(sh().combo_source, CB_GETLBTEXTLEN, idx as usize, 0);
                        if len > 0 {
                            let mut buf = vec![0u16; len as usize + 1];
                            let copied = SendMessageW(
                                sh().combo_source,
                                CB_GETLBTEXT,
                                idx as usize,
                                buf.as_mut_ptr() as LPARAM,
                            );
                            if copied > 0 {
                                let name = String::from_utf16_lossy(&buf[..copied as usize]);
                                ui::set_preferred_source(name);
                            }
                        }
                    }
                }
                (ID_CHK_MEDIA, BN_CLICKED) => {
                    let checked = SendMessageW(sh().chk_media, BM_GETCHECK, 0, 0) != 0;
                    ui::set_show_media(checked);
                }
                (ID_CHK_TOPMOST, BN_CLICKED) => {
                    let checked = SendMessageW(sh().chk_topmost, BM_GETCHECK, 0, 0) != 0;
                    ui::set_topmost(checked);
                }
                (ID_CHK_CLICK_THROUGH, BN_CLICKED) => {
                    let checked = SendMessageW(sh().chk_ct, BM_GETCHECK, 0, 0) != 0;
                    ui::set_click_through(checked);
                }
                (ID_CHK_MINI, BN_CLICKED) => {
                    let checked = SendMessageW(sh().chk_mini, BM_GETCHECK, 0, 0) != 0;
                    ui::set_mini_mode(checked);
                }
                (ID_BTN_EXIT, BN_CLICKED) => {
                    ui::request_exit();
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DESTROY => {
            let vis = sv();
            if !vis.bg_brush.is_null() {
                DeleteObject(vis.bg_brush);
            }
            if !vis.surface_brush.is_null() {
                DeleteObject(vis.surface_brush);
            }
            if !vis.font_reg.is_null() {
                DeleteObject(vis.font_reg);
            }
            if !vis.font_semi.is_null() {
                DeleteObject(vis.font_semi);
            }
            VISUALS.with(|c| c.set(SettingsVisuals::empty()));
            HANDLES.with(|c| c.set(SettingsHandles::empty()));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn make_label(
    parent: HWND,
    hinst: HINSTANCE,
    text: &str,
    rect: (i32, i32, i32, i32),
    id: isize,
    font: HFONT,
) -> HWND {
    let cls = to_wide("STATIC");
    let t = to_wide(text);
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        t.as_ptr(),
        WS_CHILD | WS_VISIBLE,
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        parent,
        id as HMENU,
        hinst,
        ptr::null(),
    );
    apply_font(hwnd, font);
    hwnd
}

unsafe fn make_btn(
    parent: HWND,
    hinst: HINSTANCE,
    text: &str,
    rect: (i32, i32, i32, i32),
    id: isize,
) -> HWND {
    let cls = to_wide("BUTTON");
    let t = to_wide(text);
    CreateWindowExW(
        0,
        cls.as_ptr(),
        t.as_ptr(),
        WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        parent,
        id as HMENU,
        hinst,
        ptr::null(),
    )
}

unsafe fn create_settings_window(owner: HWND) -> HWND {
    let hinst: HINSTANCE = GetModuleHandleW(ptr::null());
    let cls_name = to_wide(SETTINGS_CLASS);
    let wc = WNDCLASSW {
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
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        cls_name.as_ptr(),
        title.as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        120,
        120,
        BASE_W,
        BASE_H,
        owner,
        ptr::null_mut(),
        hinst,
        ptr::null(),
    );
    if hwnd.is_null() {
        return ptr::null_mut();
    }

    let dpi = {
        let d = GetDpiForWindow(hwnd) as i32;
        if d > 0 { d } else { 96 }
    };
    let s = |v: i32| scale(v, dpi);

    let win_w = s(BASE_W);
    let win_h = s(BASE_H);
    SetWindowPos(hwnd, HWND_TOPMOST, 120, 120, win_w, win_h, SWP_NOACTIVATE);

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
    let border = BORDER_COLOR;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR as u32,
        &border as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let bg_brush = CreateSolidBrush(BG_COLOR);
    let surface_brush = CreateSolidBrush(SURFACE_COLOR);
    let font_reg = create_font(13, FW_NORMAL as i32, dpi);
    let font_semi = create_font(13, FW_SEMIBOLD as i32, dpi);
    VISUALS.with(|c| {
        c.set(SettingsVisuals {
            bg_brush,
            surface_brush,
            font_reg,
            font_semi,
            dpi,
        });
    });

    let pad = s(18);
    let inner_w = win_w - pad * 2 - s(14);
    let gap = s(8);
    let mut y = s(14);

    // 1. Mode section
    make_label(hwnd, hinst, "Режим визуализации", (pad, y, inner_w, s(20)), -1, font_semi);
    y += s(24);
    let mode_w = (inner_w - gap * 2) / 3;
    let btn_modes = [
        make_btn(hwnd, hinst, "Спектр", (pad, y, mode_w, s(32)), ID_MODE_BARS),
        make_btn(hwnd, hinst, "Волна", (pad + mode_w + gap, y, mode_w, s(32)), ID_MODE_MIRROR),
        make_btn(hwnd, hinst, "Пульс", (pad + (mode_w + gap) * 2, y, mode_w, s(32)), ID_MODE_RADIAL),
    ];
    y += s(44);

    // 2. Palette section
    make_label(hwnd, hinst, "Цветовая палитра", (pad, y, inner_w, s(20)), -1, font_semi);
    y += s(24);
    let pal_w = (inner_w - gap * 2) / 3;
    let btn_pals = [
        make_btn(hwnd, hinst, "Аврора", (pad, y, pal_w, s(30)), ID_PAL_AURORA),
        make_btn(hwnd, hinst, "Киберпанк", (pad + pal_w + gap, y, pal_w, s(30)), ID_PAL_CYBER),
        make_btn(hwnd, hinst, "Солнце", (pad + (pal_w + gap) * 2, y, pal_w, s(30)), ID_PAL_SOLAR),
        make_btn(hwnd, hinst, "Океан", (pad, y + s(36), pal_w, s(30)), ID_PAL_OCEAN),
        make_btn(hwnd, hinst, "Радуга", (pad + pal_w + gap, y + s(36), pal_w, s(30)), ID_PAL_PRISM),
        make_btn(hwnd, hinst, "Своя", (pad + (pal_w + gap) * 2, y + s(36), pal_w, s(30)), ID_PAL_CUSTOM),
    ];
    y += s(76);

    // Custom 3-stop swatches
    make_label(hwnd, hinst, "Свои цвета градиента (клик — выбрать)", (pad, y, inner_w, s(18)), -1, font_reg);
    y += s(22);
    let btn_swatches = [
        make_btn(hwnd, hinst, "Цвет 1", (pad, y, pal_w, s(30)), ID_COLOR_A),
        make_btn(hwnd, hinst, "Цвет 2", (pad + pal_w + gap, y, pal_w, s(30)), ID_COLOR_B),
        make_btn(hwnd, hinst, "Цвет 3", (pad + (pal_w + gap) * 2, y, pal_w, s(30)), ID_COLOR_C),
    ];
    y += s(42);

    // 3. Opacity slider
    make_label(hwnd, hinst, "Прозрачность окна", (pad, y, inner_w - s(56), s(20)), -1, font_semi);
    let label_alpha = make_label(hwnd, hinst, "92%", (pad + inner_w - s(50), y, s(50), s(20)), ID_LABEL_ALPHA, font_semi);
    y += s(24);
    let slider_cls = to_wide("msctls_trackbar32");
    let empty = to_wide("");
    let slider_alpha = CreateWindowExW(
        0,
        slider_cls.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE | TBS_HORZ | TBS_NOTICKS,
        pad,
        y,
        inner_w,
        s(28),
        hwnd,
        ID_SLIDER_ALPHA as HMENU,
        hinst,
        ptr::null(),
    );
    let range_lparam = (35isize) | (100isize << 16);
    SendMessageW(slider_alpha, TBM_SETRANGE, 1, range_lparam);
    y += s(38);

    // 4. Media source selector
    make_label(hwnd, hinst, "Источник трека (плеер)", (pad, y, inner_w, s(20)), -1, font_semi);
    y += s(24);
    let combo_cls = to_wide("COMBOBOX");
    let combo_source = CreateWindowExW(
        0,
        combo_cls.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        pad,
        y,
        inner_w,
        s(200),
        hwnd,
        ID_COMBO_SOURCE as HMENU,
        hinst,
        ptr::null(),
    );
    apply_font(combo_source, font_reg);
    y += s(36);

    let chk_cls = to_wide("BUTTON");
    let txt_media = to_wide("Показывать плеер и трек");
    let chk_media = CreateWindowExW(
        0,
        chk_cls.as_ptr(),
        txt_media.as_ptr(),
        WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX as u32,
        pad,
        y,
        inner_w,
        s(24),
        hwnd,
        ID_CHK_MEDIA as HMENU,
        hinst,
        ptr::null(),
    );
    apply_font(chk_media, font_reg);
    y += s(28);

    let txt_top = to_wide("Поверх всех окон");
    let chk_topmost = CreateWindowExW(
        0,
        chk_cls.as_ptr(),
        txt_top.as_ptr(),
        WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX as u32,
        pad,
        y,
        inner_w / 2,
        s(24),
        hwnd,
        ID_CHK_TOPMOST as HMENU,
        hinst,
        ptr::null(),
    );
    apply_font(chk_topmost, font_reg);

    let txt_ct = to_wide("Сквозные клики");
    let chk_ct = CreateWindowExW(
        0,
        chk_cls.as_ptr(),
        txt_ct.as_ptr(),
        WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX as u32,
        pad + inner_w / 2,
        y,
        inner_w / 2,
        s(24),
        hwnd,
        ID_CHK_CLICK_THROUGH as HMENU,
        hinst,
        ptr::null(),
    );
    apply_font(chk_ct, font_reg);
    y += s(28);

    let txt_mini = to_wide("Мини-режим (компактный, фикс. размер)");
    let chk_mini = CreateWindowExW(
        0,
        chk_cls.as_ptr(),
        txt_mini.as_ptr(),
        WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX as u32,
        pad,
        y,
        inner_w,
        s(24),
        hwnd,
        ID_CHK_MINI as HMENU,
        hinst,
        ptr::null(),
    );
    apply_font(chk_mini, font_reg);
    y += s(36);

    make_btn(hwnd, hinst, "Выход из PulseScope", (pad, y, inner_w, s(32)), ID_BTN_EXIT);

    HANDLES.with(|c| {
        c.set(SettingsHandles {
            hwnd,
            btn_modes,
            btn_pals,
            btn_swatches,
            slider_alpha,
            label_alpha,
            combo_source,
            chk_media,
            chk_topmost,
            chk_ct,
            chk_mini,
        });
    });

    hwnd
}

pub fn open_settings(owner: HWND) {
    let existing = sh().hwnd;
    let hwnd = if existing.is_null() {
        unsafe { create_settings_window(owner) }
    } else {
        existing
    };
    if hwnd.is_null() {
        return;
    }

    sync_settings_ui();
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

pub fn destroy_settings() {
    let hwnd = sh().hwnd;
    if !hwnd.is_null() {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }
}
