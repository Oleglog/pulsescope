use crate::theme::{hsv_to_rgb, lerp_rgb, rgb, rgb_to_hsv, AppSettings, PaletteKind, VizMode};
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
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRoundRectRgn,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, InvalidateRect, SelectObject, SetBkMode,
    SetTextColor, SetWindowRgn, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE,
    FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, HTCAPTION, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SW_HIDE, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_PAINT, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
const BASE_W: i32 = 416;
const BASE_H: i32 = 602;

const BG: (u8, u8, u8) = (22, 24, 31);
const CARD: (u8, u8, u8) = (34, 36, 46);
const CARD_ACTIVE: (u8, u8, u8) = (96, 205, 255);
const BORDER: (u8, u8, u8) = (56, 60, 76);
const TEXT_PRI: (u8, u8, u8) = (242, 245, 252);
const TEXT_MUTED: (u8, u8, u8) = (152, 158, 178);
const TEXT_DARK: (u8, u8, u8) = (10, 14, 22);
const EXIT_BG: (u8, u8, u8) = (72, 30, 38);
const EXIT_BORDER: (u8, u8, u8) = (146, 56, 68);

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    Opacity,
    ColorSv,
    ColorHue,
}

#[derive(Clone, Copy)]
struct BoxRc {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}

impl BoxRc {
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.l && x <= self.r && y >= self.t && y <= self.b
    }
    fn w(self) -> i32 {
        (self.r - self.l).max(1)
    }
    fn h(self) -> i32 {
        (self.b - self.t).max(1)
    }
    fn to_rect(self) -> RECT {
        RECT {
            left: self.l,
            top: self.t,
            right: self.r,
            bottom: self.b,
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    w: i32,
    h: i32,
    dpi: i32,
    pad: i32,
    header_h: i32,
    close_btn: BoxRc,
    modes: [BoxRc; 3],
    pals: [BoxRc; 6],
    swatches: [BoxRc; 3],
    sv_rect: BoxRc,
    hue_rect: BoxRc,
    slider_rect: BoxRc,
    source_prev: BoxRc,
    source_box: BoxRc,
    source_next: BoxRc,
    toggles: [BoxRc; 4],
    exit_btn: BoxRc,
    y_mode_lbl: i32,
    y_pal_lbl: i32,
    y_swatch_lbl: i32,
    y_alpha_lbl: i32,
    y_source_lbl: i32,
}

impl Layout {
    fn compute(w: i32, h: i32, dpi: i32) -> Self {
        let s = |v: i32| (v * dpi + 48) / 96;
        let pad = s(20);
        let inner = w - pad * 2;
        let gap = s(8);
        let header_h = s(42);
        let close_sz = s(26);
        let close_btn = BoxRc {
            l: w - s(14) - close_sz,
            t: s(8),
            r: w - s(14),
            b: s(8) + close_sz,
        };

        let mut y = header_h + s(6);
        let y_mode_lbl = y;
        y += s(22);
        let mw = (inner - gap * 2) / 3;
        let modes = [
            BoxRc { l: pad, t: y, r: pad + mw, b: y + s(32) },
            BoxRc { l: pad + mw + gap, t: y, r: pad + mw * 2 + gap, b: y + s(32) },
            BoxRc { l: pad + (mw + gap) * 2, t: y, r: pad + inner, b: y + s(32) },
        ];
        y += s(44);

        let y_pal_lbl = y;
        y += s(22);
        let pw = (inner - gap * 2) / 3;
        let pals = [
            BoxRc { l: pad, t: y, r: pad + pw, b: y + s(30) },
            BoxRc { l: pad + pw + gap, t: y, r: pad + pw * 2 + gap, b: y + s(30) },
            BoxRc { l: pad + (pw + gap) * 2, t: y, r: pad + inner, b: y + s(30) },
            BoxRc { l: pad, t: y + s(36), r: pad + pw, b: y + s(66) },
            BoxRc { l: pad + pw + gap, t: y + s(36), r: pad + pw * 2 + gap, b: y + s(66) },
            BoxRc { l: pad + (pw + gap) * 2, t: y + s(36), r: pad + inner, b: y + s(66) },
        ];
        y += s(78);

        let y_swatch_lbl = y;
        y += s(20);
        let swatches = [
            BoxRc { l: pad, t: y, r: pad + pw, b: y + s(28) },
            BoxRc { l: pad + pw + gap, t: y, r: pad + pw * 2 + gap, b: y + s(28) },
            BoxRc { l: pad + (pw + gap) * 2, t: y, r: pad + inner, b: y + s(28) },
        ];
        y += s(36);

        let sv_rect = BoxRc { l: pad, t: y, r: pad + inner, b: y + s(86) };
        y += s(94);
        let hue_rect = BoxRc { l: pad, t: y, r: pad + inner, b: y + s(16) };
        y += s(28);

        let y_alpha_lbl = y;
        y += s(24);
        let slider_rect = BoxRc { l: pad, t: y, r: pad + inner, b: y + s(22) };
        y += s(32);

        let y_source_lbl = y;
        y += s(22);
        let source_box = BoxRc { l: pad, t: y, r: pad + inner, b: y + s(32) };
        let arrow_w = s(32);
        let source_prev = BoxRc { l: pad, t: y, r: pad + arrow_w, b: y + s(32) };
        let source_next = BoxRc { l: pad + inner - arrow_w, t: y, r: pad + inner, b: y + s(32) };
        y += s(44);

        let row_h = s(28);
        let toggles = [
            BoxRc { l: pad, t: y, r: pad + inner, b: y + row_h },
            BoxRc { l: pad, t: y + row_h + s(4), r: pad + inner, b: y + row_h * 2 + s(4) },
            BoxRc { l: pad, t: y + (row_h + s(4)) * 2, r: pad + inner, b: y + row_h * 3 + s(8) },
            BoxRc { l: pad, t: y + (row_h + s(4)) * 3, r: pad + inner, b: y + row_h * 4 + s(12) },
        ];
        let exit_btn = BoxRc {
            l: pad,
            t: h - pad - s(34),
            r: pad + inner,
            b: h - pad,
        };

        Self {
            w,
            h,
            dpi,
            pad,
            header_h,
            close_btn,
            modes,
            pals,
            swatches,
            sv_rect,
            hue_rect,
            slider_rect,
            source_prev,
            source_box,
            source_next,
            toggles,
            exit_btn,
            y_mode_lbl,
            y_pal_lbl,
            y_swatch_lbl,
            y_alpha_lbl,
            y_source_lbl,
        }
    }
}

#[derive(Clone, Copy)]
struct SettingsState {
    hwnd: HWND,
    font_reg: HFONT,
    font_semi: HFONT,
    font_title: HFONT,
    dpi: i32,
    active_swatch: usize,
    hue: f32,
    sat: f32,
    val: f32,
    drag: DragTarget,
}

impl SettingsState {
    const fn empty() -> Self {
        Self {
            hwnd: ptr::null_mut(),
            font_reg: ptr::null_mut(),
            font_semi: ptr::null_mut(),
            font_title: ptr::null_mut(),
            dpi: 96,
            active_swatch: 1,
            hue: 199.0,
            sat: 0.77,
            val: 0.97,
            drag: DragTarget::None,
        }
    }
}

thread_local! {
    static STATE: Cell<SettingsState> = const { Cell::new(SettingsState::empty()) };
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

fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

#[inline]
fn pack_px(c: (u8, u8, u8)) -> u32 {
    ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32)
}

#[inline]
fn blend_px(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, col: (u8, u8, u8), alpha: f32) {
    if x < 0 || y < 0 || alpha <= 0.002 {
        return;
    }
    let ux = x as usize;
    let uy = y as usize;
    if ux >= w || uy >= h {
        return;
    }
    let idx = uy * w + ux;
    let dst = buf[idx];
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    buf[idx] = pack_px((
        (dr * inv + col.0 as f32 * a).round() as u8,
        (dg * inv + col.1 as f32 * a).round() as u8,
        (db * inv + col.2 as f32 * a).round() as u8,
    ));
}

#[inline]
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

fn fill_round_rect(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
    radius: f32,
) {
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
                let cov = (0.75 - d).clamp(0.0, 1.0);
                blend_px(buf, w, h, x, y, fill, cov);
                if d.abs() < 1.0 {
                    blend_px(buf, w, h, x, y, border, (1.0 - d.abs()).clamp(0.0, 1.0) * 0.85);
                }
            }
        }
    }
}

fn fill_circle(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    r: f32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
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

fn draw_toggle(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rc: BoxRc,
    on: bool,
    dpi: i32,
) {
    let tw = scale(42, dpi);
    let th = scale(22, dpi);
    let top = rc.t + (rc.h() - th) / 2;
    let pill = BoxRc {
        l: rc.r - tw,
        t: top,
        r: rc.r,
        b: top + th,
    };
    let (fill, border) = if on {
        (CARD_ACTIVE, CARD_ACTIVE)
    } else {
        ((48, 52, 66), BORDER)
    };
    fill_round_rect(buf, w, h, pill, fill, border, th as f32 * 0.5);
    let knob_r = th as f32 * 0.5 - scale(3, dpi) as f32;
    let knob_cx = if on {
        pill.r as f32 - th as f32 * 0.5
    } else {
        pill.l as f32 + th as f32 * 0.5
    };
    let knob_col = if on { TEXT_DARK } else { TEXT_PRI };
    fill_circle(buf, w, h, knob_cx, (pill.t + pill.b) as f32 * 0.5, knob_r, knob_col, knob_col);
}

fn load_hsv_from_swatch(slot: usize) {
    let (settings, _) = ui::current_settings_and_sources();
    let col = match slot {
        0 => settings.custom_colors.stop_a,
        1 => settings.custom_colors.stop_b,
        _ => settings.custom_colors.stop_c,
    };
    let (h, s, v) = rgb_to_hsv(col);
    let mut cur = st();
    cur.active_swatch = slot;
    cur.hue = h;
    cur.sat = s;
    cur.val = v;
    set_st(cur);
}

fn apply_picker_color() {
    let cur = st();
    let col = hsv_to_rgb(cur.hue, cur.sat, cur.val);
    ui::set_custom_color(cur.active_swatch, col);
}

fn update_drag(lay: &Layout, x: i32, y: i32) {
    let mut cur = st();
    match cur.drag {
        DragTarget::Opacity => {
            let t = ((x - lay.slider_rect.l) as f32 / lay.slider_rect.w() as f32).clamp(0.0, 1.0);
            let pct = (35.0 + t * 65.0).round() as u8;
            ui::set_opacity_pct(pct);
        }
        DragTarget::ColorSv => {
            cur.sat = ((x - lay.sv_rect.l) as f32 / lay.sv_rect.w() as f32).clamp(0.0, 1.0);
            cur.val = 1.0 - ((y - lay.sv_rect.t) as f32 / lay.sv_rect.h() as f32).clamp(0.0, 1.0);
            set_st(cur);
            apply_picker_color();
        }
        DragTarget::ColorHue => {
            let t = ((x - lay.hue_rect.l) as f32 / lay.hue_rect.w() as f32).clamp(0.0, 1.0);
            cur.hue = t * 359.9;
            set_st(cur);
            apply_picker_color();
        }
        DragTarget::None => {}
    }
}

fn cycle_source(dir: isize) {
    let (settings, sources) = ui::current_settings_and_sources();
    let mut options: Vec<String> = Vec::with_capacity(sources.len() + 1);
    options.push(String::new()); // Auto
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

unsafe fn render_settings(hwnd: HWND, hdc_screen: HDC) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return;
    }

    let cur = st();
    let lay = Layout::compute(w, h, cur.dpi);
    let (settings, _) = ui::current_settings_and_sources();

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
    let mem_dc = CreateCompatibleDC(hdc_screen);
    let dib: HBITMAP =
        CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0);
    if dib.is_null() || bits_ptr.is_null() {
        if !dib.is_null() {
            DeleteObject(dib);
        }
        DeleteDC(mem_dc);
        return;
    }
    let old_bmp = SelectObject(mem_dc, dib);
    let buf = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (w * h) as usize);
    let uw = w as usize;
    let uh = h as usize;
    let sc = |v: i32| scale(v, cur.dpi) as f32;

    buf.fill(pack_px(BG));

    // Close button
    fill_round_rect(buf, uw, uh, lay.close_btn, CARD, BORDER, sc(8));

    // Mode buttons
    let mode_vals = [VizMode::Bars, VizMode::Mirror, VizMode::Radial];
    for (i, &m) in mode_vals.iter().enumerate() {
        let on = settings.mode == m;
        fill_round_rect(
            buf,
            uw,
            uh,
            lay.modes[i],
            if on { CARD_ACTIVE } else { CARD },
            if on { CARD_ACTIVE } else { BORDER },
            sc(8),
        );
    }

    // Palette buttons
    let pal_vals = [
        PaletteKind::Aurora,
        PaletteKind::Cyberpunk,
        PaletteKind::Solar,
        PaletteKind::Ocean,
        PaletteKind::Prism,
        PaletteKind::Custom,
    ];
    for (i, &p) in pal_vals.iter().enumerate() {
        let on = settings.palette == p;
        fill_round_rect(
            buf,
            uw,
            uh,
            lay.pals[i],
            if on { CARD_ACTIVE } else { CARD },
            if on { CARD_ACTIVE } else { BORDER },
            sc(8),
        );
    }

    // 3 custom swatches
    let swatch_cols = [
        settings.custom_colors.stop_a,
        settings.custom_colors.stop_b,
        settings.custom_colors.stop_c,
    ];
    for (i, &col) in swatch_cols.iter().enumerate() {
        let bcol = if i == cur.active_swatch { TEXT_PRI } else { BORDER };
        fill_round_rect(buf, uw, uh, lay.swatches[i], col, bcol, sc(8));
    }

    // 2D Saturation / Value square
    let sv_r = sc(8);
    let sv_cx = (lay.sv_rect.l + lay.sv_rect.r) as f32 * 0.5;
    let sv_cy = (lay.sv_rect.t + lay.sv_rect.b) as f32 * 0.5;
    for y in lay.sv_rect.t..lay.sv_rect.b {
        let v = 1.0 - (y - lay.sv_rect.t) as f32 / lay.sv_rect.h() as f32;
        for x in lay.sv_rect.l..lay.sv_rect.r {
            let d = sd_round_rect(
                x as f32 + 0.5,
                y as f32 + 0.5,
                sv_cx,
                sv_cy,
                lay.sv_rect.w() as f32 * 0.5,
                lay.sv_rect.h() as f32 * 0.5,
                sv_r,
            );
            if d < 0.8 {
                let sat = (x - lay.sv_rect.l) as f32 / lay.sv_rect.w() as f32;
                let col = hsv_to_rgb(cur.hue, sat, v);
                blend_px(buf, uw, uh, x, y, col, (0.75 - d).clamp(0.0, 1.0));
                if d.abs() < 1.0 {
                    blend_px(buf, uw, uh, x, y, BORDER, (1.0 - d.abs()).clamp(0.0, 1.0) * 0.8);
                }
            }
        }
    }
    let px_sv = lay.sv_rect.l as f32 + cur.sat * lay.sv_rect.w() as f32;
    let py_sv = lay.sv_rect.t as f32 + (1.0 - cur.val) * lay.sv_rect.h() as f32;
    fill_circle(
        buf,
        uw,
        uh,
        px_sv,
        py_sv,
        sc(6),
        hsv_to_rgb(cur.hue, cur.sat, cur.val),
        TEXT_PRI,
    );

    // Rainbow Hue bar
    let hr = lay.hue_rect.h() as f32 * 0.5;
    let hcx = (lay.hue_rect.l + lay.hue_rect.r) as f32 * 0.5;
    let hcy = (lay.hue_rect.t + lay.hue_rect.b) as f32 * 0.5;
    for y in lay.hue_rect.t..lay.hue_rect.b {
        for x in lay.hue_rect.l..lay.hue_rect.r {
            let d = sd_round_rect(
                x as f32 + 0.5,
                y as f32 + 0.5,
                hcx,
                hcy,
                lay.hue_rect.w() as f32 * 0.5,
                hr,
                hr,
            );
            if d < 0.8 {
                let t = (x - lay.hue_rect.l) as f32 / lay.hue_rect.w() as f32;
                let col = hsv_to_rgb(t * 360.0, 0.9, 1.0);
                blend_px(buf, uw, uh, x, y, col, (0.75 - d).clamp(0.0, 1.0));
            }
        }
    }
    let hx = lay.hue_rect.l as f32 + (cur.hue / 360.0).clamp(0.0, 1.0) * lay.hue_rect.w() as f32;
    fill_circle(buf, uw, uh, hx, hcy, sc(7), hsv_to_rgb(cur.hue, 0.9, 1.0), TEXT_PRI);

    // Opacity slider
    let track_h = scale(6, cur.dpi);
    let track_cy = (lay.slider_rect.t + lay.slider_rect.b) / 2;
    let track = BoxRc {
        l: lay.slider_rect.l,
        t: track_cy - track_h / 2,
        r: lay.slider_rect.r,
        b: track_cy + track_h / 2,
    };
    let frac = ((settings.opacity_pct as f32 - 35.0) / 65.0).clamp(0.0, 1.0);
    let knob_x = track.l as f32 + frac * track.w() as f32;
    fill_round_rect(buf, uw, uh, track, (48, 52, 66), BORDER, track_h as f32 * 0.5);
    let active_track = BoxRc {
        l: track.l,
        t: track.t,
        r: knob_x.round() as i32,
        b: track.b,
    };
    if active_track.r > active_track.l + 2 {
        fill_round_rect(buf, uw, uh, active_track, CARD_ACTIVE, CARD_ACTIVE, track_h as f32 * 0.5);
    }
    fill_circle(buf, uw, uh, knob_x, track_cy as f32, sc(8), TEXT_PRI, CARD_ACTIVE);

    // Source selector pill
    fill_round_rect(buf, uw, uh, lay.source_box, CARD, BORDER, sc(8));

    // Toggles
    draw_toggle(buf, uw, uh, lay.toggles[0], settings.show_media, cur.dpi);
    draw_toggle(buf, uw, uh, lay.toggles[1], settings.mini_mode, cur.dpi);
    draw_toggle(buf, uw, uh, lay.toggles[2], settings.topmost, cur.dpi);
    draw_toggle(buf, uw, uh, lay.toggles[3], settings.click_through, cur.dpi);

    // Exit button
    fill_round_rect(buf, uw, uh, lay.exit_btn, EXIT_BG, EXIT_BORDER, sc(8));

    // Outer 16px anti-aliased window border
    let wr = sc(16).min((w.min(h) as f32) * 0.45);
    for y in 0..h {
        for x in 0..w {
            if y > 18 && y < h - 18 && x > 2 && x < w - 2 {
                continue;
            }
            let d = sd_round_rect(
                x as f32 + 0.5,
                y as f32 + 0.5,
                w as f32 * 0.5,
                h as f32 * 0.5,
                w as f32 * 0.5 - 0.8,
                h as f32 * 0.5 - 0.8,
                wr,
            );
            if d.abs() < 1.1 {
                blend_px(buf, uw, uh, x, y, lerp_rgb(BORDER, CARD_ACTIVE, 0.12), (1.0 - d.abs() / 1.1).clamp(0.0, 1.0) * 0.9);
            }
        }
    }

    // ClearType labels
    SetBkMode(mem_dc, TRANSPARENT as i32);
    draw_text(
        mem_dc,
        cur.font_title,
        "Настройки PulseScope",
        RECT { left: lay.pad, top: scale(8, cur.dpi), right: lay.close_btn.l - 8, bottom: lay.header_h },
        TEXT_PRI,
        DT_LEFT,
    );
    draw_text(mem_dc, cur.font_semi, "×", lay.close_btn.to_rect(), TEXT_PRI, DT_CENTER);

    draw_text(
        mem_dc,
        cur.font_semi,
        "Режим визуализации",
        RECT { left: lay.pad, top: lay.y_mode_lbl, right: w - lay.pad, bottom: lay.y_mode_lbl + scale(20, cur.dpi) },
        TEXT_MUTED,
        DT_LEFT,
    );
    let mode_labels = ["Спектр", "Волна", "Пульс"];
    for (i, label) in mode_labels.iter().enumerate() {
        let on = settings.mode == mode_vals[i];
        draw_text(
            mem_dc,
            if on { cur.font_semi } else { cur.font_reg },
            label,
            lay.modes[i].to_rect(),
            if on { TEXT_DARK } else { TEXT_PRI },
            DT_CENTER,
        );
    }

    draw_text(
        mem_dc,
        cur.font_semi,
        "Цветовая палитра",
        RECT { left: lay.pad, top: lay.y_pal_lbl, right: w - lay.pad, bottom: lay.y_pal_lbl + scale(20, cur.dpi) },
        TEXT_MUTED,
        DT_LEFT,
    );
    let pal_labels = ["Аврора", "Киберпанк", "Солнце", "Океан", "Радуга", "Своя"];
    for (i, label) in pal_labels.iter().enumerate() {
        let on = settings.palette == pal_vals[i];
        draw_text(
            mem_dc,
            if on { cur.font_semi } else { cur.font_reg },
            label,
            lay.pals[i].to_rect(),
            if on { TEXT_DARK } else { TEXT_PRI },
            DT_CENTER,
        );
    }

    draw_text(
        mem_dc,
        cur.font_reg,
        "Свои цвета градиента (клик и тяни ниже)",
        RECT { left: lay.pad, top: lay.y_swatch_lbl, right: w - lay.pad, bottom: lay.y_swatch_lbl + scale(18, cur.dpi) },
        TEXT_MUTED,
        DT_LEFT,
    );
    let swatch_labels = ["Цвет 1", "Цвет 2", "Цвет 3"];
    for (i, label) in swatch_labels.iter().enumerate() {
        let c = swatch_cols[i];
        let lum = c.0 as u32 * 299 + c.1 as u32 * 587 + c.2 as u32 * 114;
        draw_text(
            mem_dc,
            cur.font_semi,
            label,
            lay.swatches[i].to_rect(),
            if lum > 140_000 { TEXT_DARK } else { TEXT_PRI },
            DT_CENTER,
        );
    }

    draw_text(
        mem_dc,
        cur.font_semi,
        "Прозрачность окна",
        RECT { left: lay.pad, top: lay.y_alpha_lbl, right: w - lay.pad - scale(56, cur.dpi), bottom: lay.y_alpha_lbl + scale(20, cur.dpi) },
        TEXT_MUTED,
        DT_LEFT,
    );
    draw_text(
        mem_dc,
        cur.font_semi,
        &format!("{}%", settings.opacity_pct),
        RECT { left: w - lay.pad - scale(56, cur.dpi), top: lay.y_alpha_lbl, right: w - lay.pad, bottom: lay.y_alpha_lbl + scale(20, cur.dpi) },
        CARD_ACTIVE,
        DT_RIGHT,
    );

    draw_text(
        mem_dc,
        cur.font_semi,
        "Источник трека (плеер)",
        RECT { left: lay.pad, top: lay.y_source_lbl, right: w - lay.pad, bottom: lay.y_source_lbl + scale(20, cur.dpi) },
        TEXT_MUTED,
        DT_LEFT,
    );
    let src_text = if settings.preferred_source.is_empty() {
        "Авто (видимое окно)"
    } else {
        settings.preferred_source.as_str()
    };
    draw_text(mem_dc, cur.font_semi, "‹", lay.source_prev.to_rect(), TEXT_MUTED, DT_CENTER);
    draw_text(mem_dc, cur.font_semi, "›", lay.source_next.to_rect(), TEXT_MUTED, DT_CENTER);
    draw_text(
        mem_dc,
        cur.font_reg,
        src_text,
        RECT {
            left: lay.source_prev.r,
            top: lay.source_box.t,
            right: lay.source_next.l,
            bottom: lay.source_box.b,
        },
        TEXT_PRI,
        DT_CENTER | DT_END_ELLIPSIS,
    );

    let toggle_labels = [
        "Показывать плеер и трек",
        "Мини-режим (фикс. размер)",
        "Поверх всех окон",
        "Сквозные клики (click-through)",
    ];
    for (i, label) in toggle_labels.iter().enumerate() {
        draw_text(
            mem_dc,
            cur.font_reg,
            label,
            RECT {
                left: lay.toggles[i].l,
                top: lay.toggles[i].t,
                right: lay.toggles[i].r - scale(50, cur.dpi),
                bottom: lay.toggles[i].b,
            },
            TEXT_PRI,
            DT_LEFT,
        );
    }

    draw_text(mem_dc, cur.font_semi, "Выход из PulseScope", lay.exit_btn.to_rect(), TEXT_PRI, DT_CENTER);

    BitBlt(hdc_screen, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(dib);
    DeleteDC(mem_dc);
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            render_settings(hwnd, hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(hwnd, &mut rc);
            let lay = Layout::compute(rc.right - rc.left, rc.bottom - rc.top, st().dpi);

            if lay.close_btn.contains(x, y) {
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
            if y < lay.header_h {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                return 0;
            }

            let mode_vals = [VizMode::Bars, VizMode::Mirror, VizMode::Radial];
            for (i, &m) in mode_vals.iter().enumerate() {
                if lay.modes[i].contains(x, y) {
                    ui::set_mode(m);
                    InvalidateRect(hwnd, ptr::null(), 0);
                    return 0;
                }
            }

            let pal_vals = [
                PaletteKind::Aurora,
                PaletteKind::Cyberpunk,
                PaletteKind::Solar,
                PaletteKind::Ocean,
                PaletteKind::Prism,
                PaletteKind::Custom,
            ];
            for (i, &p) in pal_vals.iter().enumerate() {
                if lay.pals[i].contains(x, y) {
                    ui::set_palette(p);
                    InvalidateRect(hwnd, ptr::null(), 0);
                    return 0;
                }
            }

            for i in 0..3 {
                if lay.swatches[i].contains(x, y) {
                    load_hsv_from_swatch(i);
                    InvalidateRect(hwnd, ptr::null(), 0);
                    return 0;
                }
            }

            if lay.sv_rect.contains(x, y) {
                let mut cur = st();
                cur.drag = DragTarget::ColorSv;
                set_st(cur);
                SetCapture(hwnd);
                update_drag(&lay, x, y);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.hue_rect.contains(x, y) {
                let mut cur = st();
                cur.drag = DragTarget::ColorHue;
                set_st(cur);
                SetCapture(hwnd);
                update_drag(&lay, x, y);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.slider_rect.contains(x, y) {
                let mut cur = st();
                cur.drag = DragTarget::Opacity;
                set_st(cur);
                SetCapture(hwnd);
                update_drag(&lay, x, y);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }

            if lay.source_prev.contains(x, y) {
                cycle_source(-1);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.source_next.contains(x, y) || lay.source_box.contains(x, y) {
                cycle_source(1);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }

            let (settings, _) = ui::current_settings_and_sources();
            if lay.toggles[0].contains(x, y) {
                ui::set_show_media(!settings.show_media);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.toggles[1].contains(x, y) {
                ui::set_mini_mode(!settings.mini_mode);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.toggles[2].contains(x, y) {
                ui::set_topmost(!settings.topmost);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.toggles[3].contains(x, y) {
                ui::set_click_through(!settings.click_through);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            if lay.exit_btn.contains(x, y) {
                ui::request_exit();
                return 0;
            }
            0
        }
        WM_MOUSEMOVE => {
            if st().drag != DragTarget::None {
                let x = (lparam as i32) as i16 as i32;
                let y = ((lparam >> 16) as i32) as i16 as i32;
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let lay = Layout::compute(rc.right - rc.left, rc.bottom - rc.top, st().dpi);
                update_drag(&lay, x, y);
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if st().drag != DragTarget::None {
                let mut cur = st();
                cur.drag = DragTarget::None;
                set_st(cur);
                ReleaseCapture();
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u32 == 0x1B {
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DESTROY => {
            let cur = st();
            for f in [cur.font_reg, cur.font_semi, cur.font_title] {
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
        WS_POPUP,
        140,
        140,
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
    let w = scale(BASE_W, dpi);
    let h = scale(BASE_H, dpi);
    SetWindowPos(hwnd, HWND_TOPMOST, 140, 140, w, h, SWP_NOACTIVATE);

    let r = scale(16, dpi) * 2;
    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r);
    if !rgn.is_null() {
        SetWindowRgn(hwnd, rgn, 1);
    }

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
    let bcol = rgb(BORDER);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR as u32,
        &bcol as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let font_reg = create_font(12, FW_NORMAL as i32, dpi);
    let font_semi = create_font(12, FW_SEMIBOLD as i32, dpi);
    let font_title = create_font(14, FW_SEMIBOLD as i32, dpi);

    set_st(SettingsState {
        hwnd,
        font_reg,
        font_semi,
        font_title,
        dpi,
        active_swatch: 1,
        hue: 199.0,
        sat: 0.77,
        val: 0.97,
        drag: DragTarget::None,
    });
    load_hsv_from_swatch(1);
    hwnd
}

pub fn sync_settings_ui() {
    let hwnd = st().hwnd;
    if !hwnd.is_null() {
        unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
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
    sync_settings_ui();
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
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
