use crate::render::{apply_rounded_alpha_premul, blend_px, pack_px, sd_round_rect};
use crate::theme::{
    hsv_to_rgb, lerp_rgb, rgb, rgb_to_hsv, DancerKind, DancerSide, PaletteKind, SttProvider,
    VizMode,
};
use crate::ui;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GetDC,
    ReleaseDC, ScreenToClient, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD,
    HBITMAP, HDC, HFONT, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, LoadCursorW,
    RegisterClassW, SetForegroundWindow, SetWindowPos, ShowWindow, UpdateLayeredWindow, IDC_ARROW,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, ULW_ALPHA, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
const BASE_W: i32 = 408;
const BASE_H: i32 = 610;

const BG_TOP: (u8, u8, u8) = (20, 22, 30);
const BG_BOT: (u8, u8, u8) = (15, 16, 23);
const CARD_BG: (u8, u8, u8) = (28, 31, 42);
const PILL_BG: (u8, u8, u8) = (38, 41, 56);
const PILL_HOVER: (u8, u8, u8) = (50, 54, 72);
const BORDER: (u8, u8, u8) = (56, 62, 82);
const ACCENT: (u8, u8, u8) = (96, 205, 255);
const TEXT_PRI: (u8, u8, u8) = (242, 245, 252);
const TEXT_MUTED: (u8, u8, u8) = (152, 160, 182);
const TEXT_DARK: (u8, u8, u8) = (10, 14, 22);
const EXIT_BG: (u8, u8, u8) = (68, 28, 36);
const EXIT_BORDER: (u8, u8, u8) = (146, 56, 68);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HoverTarget {
    None,
    Close,
    Mode(usize),
    Palette(usize),
    Slider,
    JokerPackBtn,
    JokerReloadBtn,
    DancerKindBtn,
    DancerSideBtn,
    DancerPackBtn,
    DancerReloadBtn,
    RandBtn,
    OffsetBox,
    SttProvider(usize),
    PasteKeyBtn,
    ClearKeyBtn,
    SourceBox,
    ExitBtn,
}

fn hit_hover(lay: &TabLayout, active_tab: usize, win_w: i32, win_h: i32, x: i32, y: i32) -> HoverTarget {
    if x < 0 || x >= win_w || y < 0 || y >= win_h {
        return HoverTarget::None;
    }
    if lay.close_btn.contains(x, y) {
        return HoverTarget::Close;
    }
    match active_tab {
        0 => {
            for (i, r) in lay.modes.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Mode(i);
                }
            }
            for (i, r) in lay.pals.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Palette(i);
                }
            }
            if lay.slider_rect.contains(x, y) {
                return HoverTarget::Slider;
            }
            if lay.joker_pack_btn.contains(x, y) {
                return HoverTarget::JokerPackBtn;
            }
            if lay.joker_reload_btn.contains(x, y) {
                return HoverTarget::JokerReloadBtn;
            }
            if lay.dancer_kind_btn.contains(x, y) {
                return HoverTarget::DancerKindBtn;
            }
            if lay.dancer_side_btn.contains(x, y) {
                return HoverTarget::DancerSideBtn;
            }
            if lay.dancer_pack_btn.contains(x, y) {
                return HoverTarget::DancerPackBtn;
            }
            if lay.dancer_reload_btn.contains(x, y) {
                return HoverTarget::DancerReloadBtn;
            }
        }
        1 => {
            if lay.rand_btn.contains(x, y) {
                return HoverTarget::RandBtn;
            }
        }
        2 => {
            if lay.offset_box.contains(x, y) {
                return HoverTarget::OffsetBox;
            }
            for (i, r) in lay.stt_providers.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::SttProvider(i);
                }
            }
            if lay.paste_key_btn.contains(x, y) {
                return HoverTarget::PasteKeyBtn;
            }
            if lay.clear_key_btn.contains(x, y) {
                return HoverTarget::ClearKeyBtn;
            }
        }
        _ => {
            if lay.source_box.contains(x, y) {
                return HoverTarget::SourceBox;
            }
            if lay.exit_btn.contains(x, y) {
                return HoverTarget::ExitBtn;
            }
        }
    }
    HoverTarget::None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    Header { grab_dx: i32, grab_dy: i32 },
    Opacity,
    ColorSv,
    ColorHue,
}

#[derive(Clone, Copy, Debug)]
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
    #[cfg(test)]
    fn overlaps(self, other: Self) -> bool {
        self.l < other.r && self.r > other.l && self.t < other.b && self.b > other.t
    }
}

struct TabLayout {
    pad: i32,
    header_h: i32,
    close_btn: BoxRc,
    tab_bar: BoxRc,
    tabs: [BoxRc; 4],
    // Tab 0: Effect
    mode_card: BoxRc,
    modes: [BoxRc; 4],
    tog_viz_ai: BoxRc,
    pal_card: BoxRc,
    pals: [BoxRc; 7],
    alpha_card: BoxRc,
    slider_rect: BoxRc,
    tog_joker: BoxRc,
    joker_pack_btn: BoxRc,
    joker_reload_btn: BoxRc,
    tog_dancer: BoxRc,
    dancer_kind_btn: BoxRc,
    dancer_side_btn: BoxRc,
    dancer_pack_btn: BoxRc,
    dancer_reload_btn: BoxRc,
    // Tab 1: Colors
    grad_preview: BoxRc,
    swatches: [BoxRc; 3],
    sv_rect: BoxRc,
    hue_rect: BoxRc,
    rand_btn: BoxRc,
    // Tab 2: Text (LRCLIB + STT: Groq Whisper / Gemini API)
    lyrics_card: BoxRc,
    tog_lyrics: BoxRc,
    offset_box: BoxRc,
    offset_minus: BoxRc,
    offset_plus: BoxRc,
    stt_card: BoxRc,
    tog_stt: BoxRc,
    stt_providers: [BoxRc; 2],
    key_status_rc: BoxRc,
    paste_key_btn: BoxRc,
    clear_key_btn: BoxRc,
    tog_silero_vad: BoxRc,
    tog_ai_profile: BoxRc,
    // Tab 3: Window
    source_card: BoxRc,
    source_box: BoxRc,
    source_prev: BoxRc,
    source_next: BoxRc,
    tog_media: BoxRc,
    win_card: BoxRc,
    tog_mini: BoxRc,
    tog_topmost: BoxRc,
    tog_ct: BoxRc,
    tog_autohide: BoxRc,
    tog_media_ctrl: BoxRc,
    exit_btn: BoxRc,
}

impl TabLayout {
    fn compute(w: i32, h: i32, dpi: i32) -> Self {
        let s = |v: i32| (v * dpi + 48) / 96;
        let pad = s(18);
        let inner = w - pad * 2;
        let gap = s(8);
        let header_h = s(44);
        let csz = s(26);
        let close_btn = BoxRc {
            l: w - pad - csz,
            t: s(9),
            r: w - pad,
            b: s(9) + csz,
        };

        let tab_bar = BoxRc {
            l: pad,
            t: header_h + s(2),
            r: pad + inner,
            b: header_h + s(34),
        };
        let tab_pad = s(3);
        let tw = (inner - tab_pad * 2) / 4;
        let tabs = [
            BoxRc { l: tab_bar.l + tab_pad, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 2, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 2, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 3, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 3, t: tab_bar.t + tab_pad, r: tab_bar.r - tab_pad, b: tab_bar.b - tab_pad },
        ];

        let top = tab_bar.b + s(12);

        // Tab 0: Effect
        let mode_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(138) };
        let m_inner = inner - s(24);
        let mw = (m_inner - gap) / 2;
        let mx = pad + s(12);
        let my = mode_card.t + s(28);
        let modes = [
            BoxRc { l: mx, t: my, r: mx + mw, b: my + s(30) },
            BoxRc { l: mx + mw + gap, t: my, r: mx + m_inner, b: my + s(30) },
            BoxRc { l: mx, t: my + s(36), r: mx + mw, b: my + s(66) },
            BoxRc { l: mx + mw + gap, t: my + s(36), r: mx + m_inner, b: my + s(66) },
        ];
        let tog_viz_ai = BoxRc { l: mx, t: my + s(74), r: mx + m_inner, b: my + s(102) };

        let pal_card = BoxRc { l: pad, t: mode_card.b + s(8), r: pad + inner, b: mode_card.b + s(154) };
        let pw = (m_inner - gap * 2) / 3;
        let py = pal_card.t + s(28);
        let pals = [
            BoxRc { l: mx, t: py, r: mx + pw, b: py + s(30) },
            BoxRc { l: mx + pw + gap, t: py, r: mx + pw * 2 + gap, b: py + s(30) },
            BoxRc { l: mx + (pw + gap) * 2, t: py, r: mx + m_inner, b: py + s(30) },
            BoxRc { l: mx, t: py + s(36), r: mx + pw, b: py + s(66) },
            BoxRc { l: mx + pw + gap, t: py + s(36), r: mx + pw * 2 + gap, b: py + s(66) },
            BoxRc { l: mx + (pw + gap) * 2, t: py + s(36), r: mx + m_inner, b: py + s(66) },
            BoxRc { l: mx, t: py + s(72), r: mx + m_inner, b: py + s(106) },
        ];

        let alpha_card = BoxRc { l: pad, t: pal_card.b + s(8), r: pad + inner, b: h - pad };
        let slider_rect = BoxRc {
            l: mx,
            t: alpha_card.t + s(28),
            r: mx + m_inner,
            b: alpha_card.t + s(48),
        };
        let tog_joker = BoxRc {
            l: mx,
            t: slider_rect.b + s(6),
            r: mx + m_inner,
            b: slider_rect.b + s(32),
        };
        let hw = (m_inner - gap) / 2;
        let joker_pack_btn = BoxRc {
            l: mx,
            t: tog_joker.b + s(4),
            r: mx + hw,
            b: tog_joker.b + s(28),
        };
        let joker_reload_btn = BoxRc {
            l: mx + hw + gap,
            t: tog_joker.b + s(4),
            r: mx + m_inner,
            b: tog_joker.b + s(28),
        };
        let tog_dancer = BoxRc {
            l: mx,
            t: joker_pack_btn.b + s(6),
            r: mx + m_inner,
            b: joker_pack_btn.b + s(32),
        };
        let dkw = (m_inner - gap) * 64 / 100;
        let dancer_kind_btn = BoxRc {
            l: mx,
            t: tog_dancer.b + s(4),
            r: mx + dkw,
            b: tog_dancer.b + s(28),
        };
        let dancer_side_btn = BoxRc {
            l: mx + dkw + gap,
            t: tog_dancer.b + s(4),
            r: mx + m_inner,
            b: tog_dancer.b + s(28),
        };
        let dancer_pack_btn = BoxRc {
            l: mx,
            t: dancer_kind_btn.b + s(4),
            r: mx + hw,
            b: dancer_kind_btn.b + s(28),
        };
        let dancer_reload_btn = BoxRc {
            l: mx + hw + gap,
            t: dancer_kind_btn.b + s(4),
            r: mx + m_inner,
            b: dancer_kind_btn.b + s(28),
        };

        // Tab 1: Colors
        let grad_preview = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(28) };
        let sw_w = (inner - gap * 2) / 3;
        let sw_y = grad_preview.b + s(10);
        let swatches = [
            BoxRc { l: pad, t: sw_y, r: pad + sw_w, b: sw_y + s(38) },
            BoxRc { l: pad + sw_w + gap, t: sw_y, r: pad + sw_w * 2 + gap, b: sw_y + s(38) },
            BoxRc { l: pad + (sw_w + gap) * 2, t: sw_y, r: pad + inner, b: sw_y + s(38) },
        ];
        let sv_rect = BoxRc { l: pad, t: sw_y + s(48), r: pad + inner, b: sw_y + s(200) };
        let hue_rect = BoxRc { l: pad, t: sv_rect.b + s(10), r: pad + inner, b: sv_rect.b + s(28) };
        let rand_btn = BoxRc { l: pad, t: h - pad - s(36), r: pad + inner, b: h - pad };

        // Tab 2: Text (LRCLIB + STT: Groq Whisper / Gemini API)
        let lyrics_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(104) };
        let tog_lyrics = BoxRc { l: mx, t: lyrics_card.t + s(28), r: mx + m_inner, b: lyrics_card.t + s(56) };
        let offset_box = BoxRc { l: mx, t: tog_lyrics.b + s(8), r: mx + m_inner, b: tog_lyrics.b + s(38) };
        let oaw = s(34);
        let offset_minus = BoxRc { l: offset_box.l, t: offset_box.t, r: offset_box.l + oaw, b: offset_box.b };
        let offset_plus = BoxRc { l: offset_box.r - oaw, t: offset_box.t, r: offset_box.r, b: offset_box.b };

        let stt_card = BoxRc { l: pad, t: lyrics_card.b + s(10), r: pad + inner, b: h - pad };
        let tog_stt = BoxRc { l: mx, t: stt_card.t + s(28), r: mx + m_inner, b: stt_card.t + s(56) };
        let spw = (m_inner - gap) / 2;
        let spy = tog_stt.b + s(8);
        let stt_providers = [
            BoxRc { l: mx, t: spy, r: mx + spw, b: spy + s(30) },
            BoxRc { l: mx + spw + gap, t: spy, r: mx + m_inner, b: spy + s(30) },
        ];
        let key_status_rc = BoxRc { l: mx, t: stt_providers[0].b + s(10), r: mx + m_inner, b: stt_providers[0].b + s(38) };
        let kw = (m_inner - gap) * 2 / 3;
        let paste_key_btn = BoxRc { l: mx, t: key_status_rc.b + s(10), r: mx + kw, b: key_status_rc.b + s(42) };
        let clear_key_btn = BoxRc { l: mx + kw + gap, t: key_status_rc.b + s(10), r: mx + m_inner, b: key_status_rc.b + s(42) };
        let tog_silero_vad = BoxRc { l: mx, t: paste_key_btn.b + s(8), r: mx + m_inner, b: paste_key_btn.b + s(34) };
        let tog_ai_profile = BoxRc { l: mx, t: tog_silero_vad.b + s(4), r: mx + m_inner, b: tog_silero_vad.b + s(30) };

        // Tab 3: Window
        let source_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(112) };
        let source_box = BoxRc { l: mx, t: source_card.t + s(32), r: mx + m_inner, b: source_card.t + s(64) };
        let aw = s(32);
        let source_prev = BoxRc { l: source_box.l, t: source_box.t, r: source_box.l + aw, b: source_box.b };
        let source_next = BoxRc { l: source_box.r - aw, t: source_box.t, r: source_box.r, b: source_box.b };
        let tog_media = BoxRc { l: mx, t: source_box.b + s(10), r: mx + m_inner, b: source_box.b + s(38) };

        let win_card = BoxRc { l: pad, t: source_card.b + s(10), r: pad + inner, b: source_card.b + s(212) };
        let wy = win_card.t + s(32);
        let tog_mini = BoxRc { l: mx, t: wy, r: mx + m_inner, b: wy + s(30) };
        let tog_topmost = BoxRc { l: mx, t: wy + s(34), r: mx + m_inner, b: wy + s(64) };
        let tog_ct = BoxRc { l: mx, t: wy + s(68), r: mx + m_inner, b: wy + s(98) };
        let tog_autohide = BoxRc { l: mx, t: wy + s(102), r: mx + m_inner, b: wy + s(132) };
        let tog_media_ctrl = BoxRc { l: mx, t: wy + s(136), r: mx + m_inner, b: wy + s(166) };

        let exit_btn = BoxRc { l: pad, t: h - pad - s(36), r: pad + inner, b: h - pad };

        Self {
            pad,
            header_h,
            close_btn,
            tab_bar,
            tabs,
            mode_card,
            modes,
            tog_viz_ai,
            pal_card,
            pals,
            alpha_card,
            slider_rect,
            tog_joker,
            joker_pack_btn,
            joker_reload_btn,
            tog_dancer,
            dancer_kind_btn,
            dancer_side_btn,
            dancer_pack_btn,
            dancer_reload_btn,
            grad_preview,
            swatches,
            sv_rect,
            hue_rect,
            rand_btn,
            lyrics_card,
            tog_lyrics,
            offset_box,
            offset_minus,
            offset_plus,
            stt_card,
            tog_stt,
            stt_providers,
            key_status_rc,
            paste_key_btn,
            clear_key_btn,
            tog_silero_vad,
            tog_ai_profile,
            source_card,
            source_box,
            source_prev,
            source_next,
            tog_media,
            win_card,
            tog_mini,
            tog_topmost,
            tog_ct,
            tog_autohide,
            tog_media_ctrl,
            exit_btn,
        }
    }
}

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
    dirty: bool,
    pos_dirty: bool,
    font_reg: HFONT,
    font_semi: HFONT,
    font_title: HFONT,
    font_small: HFONT,
    active_tab: usize,
    tab_anim: f32,
    active_swatch: usize,
    hue: f32,
    sat: f32,
    val: f32,
    hover: HoverTarget,
    tog_anim: [f32; 13],
    drag: DragTarget,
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
            dirty: false,
            pos_dirty: false,
            font_reg: ptr::null_mut(),
            font_semi: ptr::null_mut(),
            font_title: ptr::null_mut(),
            font_small: ptr::null_mut(),
            active_tab: 0,
            tab_anim: 0.0,
            active_swatch: 1,
            hue: 199.0,
            sat: 0.77,
            val: 0.97,
            hover: HoverTarget::None,
            tog_anim: [1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            drag: DragTarget::None,
        }
    }
}

thread_local! {
    static STATE: Cell<SettingsState> = const { Cell::new(SettingsState::empty()) };
    static SURFACE: std::cell::RefCell<Option<DibBuf>> = const { std::cell::RefCell::new(None) };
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
    let tw = scale(42, dpi);
    let th = scale(22, dpi);
    let top = rc.t + (rc.h() - th) / 2;
    let pill = BoxRc { l: rc.r - tw, t: top, r: rc.r, b: top + th };
    let a = anim.clamp(0.0, 1.0);
    let fill = lerp_rgb((50, 54, 70), ACCENT, a);
    let border = lerp_rgb(BORDER, ACCENT, a);
    fill_round(buf, w, h, pill, fill, border, th as f32 * 0.5);
    let kr = th as f32 * 0.5 - scale(3, dpi) as f32;
    let x0 = pill.l as f32 + th as f32 * 0.5;
    let x1 = pill.r as f32 - th as f32 * 0.5;
    let kcx = x0 + (x1 - x0) * a;
    let kcol = lerp_rgb(TEXT_PRI, TEXT_DARK, a);
    fill_circle(buf, w, h, (kcx, (pill.t + pill.b) as f32 * 0.5), kr, kcol, kcol);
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
    cur.dirty = true;
    set_st(cur);
}

fn update_drag(lay: &TabLayout, x: i32, y: i32, persist: bool) {
    let mut cur = st();
    match cur.drag {
        DragTarget::Header { grab_dx, grab_dy } => {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                GetCursorPos(&mut pt);
            }
            let new_x = pt.x - grab_dx;
            let new_y = pt.y - grab_dy;
            if new_x != cur.win_x || new_y != cur.win_y {
                cur.win_x = new_x;
                cur.win_y = new_y;
                cur.pos_dirty = true;
                set_st(cur);
            }
        }
        DragTarget::Opacity => {
            let t = ((x - lay.slider_rect.l) as f32 / lay.slider_rect.w() as f32).clamp(0.0, 1.0);
            let pct = (35.0 + t * 65.0).round() as u8;
            ui::set_opacity_pct(pct, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::ColorSv => {
            cur.sat = ((x - lay.sv_rect.l) as f32 / lay.sv_rect.w() as f32).clamp(0.0, 1.0);
            cur.val = 1.0 - ((y - lay.sv_rect.t) as f32 / lay.sv_rect.h() as f32).clamp(0.0, 1.0);
            let col = hsv_to_rgb(cur.hue, cur.sat, cur.val);
            let slot = cur.active_swatch;
            cur.dirty = true;
            set_st(cur);
            ui::set_custom_color(slot, col, persist);
        }
        DragTarget::ColorHue => {
            let t = ((x - lay.hue_rect.l) as f32 / lay.hue_rect.w() as f32).clamp(0.0, 1.0);
            cur.hue = t * 359.9;
            let col = hsv_to_rgb(cur.hue, cur.sat, cur.val);
            let slot = cur.active_swatch;
            cur.dirty = true;
            set_st(cur);
            ui::set_custom_color(slot, col, persist);
        }
        DragTarget::None => {}
    }
}

fn read_clipboard_text(hwnd: HWND) -> String {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return String::new();
        }
        let mut out = String::new();
        let hmem = GetClipboardData(CF_UNICODETEXT);
        if !hmem.is_null() {
            let ptr = GlobalLock(hmem) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 512 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = String::from_utf16_lossy(slice).trim().to_string();
                let _ = GlobalUnlock(hmem);
            }
        }
        CloseClipboard();
        out
    }
}

fn masked_key_label(provider: SttProvider, gemini_key: &str, groq_key: &str) -> String {
    match provider {
        SttProvider::Groq => {
            let t = groq_key.trim();
            if !t.is_empty() {
                let prefix: String = t.chars().take(4).collect();
                return format!("Groq ключ: {prefix}•••• (сохранён)");
            }
            if std::env::var("GROQ_API_KEY")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                return "Groq ключ: из GROQ_API_KEY".to_string();
            }
            "Groq ключ: не задан (console.groq.com)".to_string()
        }
        SttProvider::Gemini => {
            let t = gemini_key.trim();
            if !t.is_empty() {
                let prefix: String = t.chars().take(4).collect();
                return format!("Gemini ключ: {prefix}•••• (сохранён)");
            }
            if std::env::var("GEMINI_API_KEY")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                return "Gemini ключ: из GEMINI_API_KEY".to_string();
            }
            "Gemini ключ: не задан (Google AI Studio)".to_string()
        }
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
    let lay = TabLayout::compute(w, h, cur.dpi);
    let (settings, _) = ui::current_settings_and_sources();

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

        // Soft vertical gradient backdrop
        for y in 0..h {
            let t = y as f32 / h as f32;
            let px = pack_px(lerp_rgb(BG_TOP, BG_BOT, t).0, lerp_rgb(BG_TOP, BG_BOT, t).1, lerp_rgb(BG_TOP, BG_BOT, t).2);
            let row = y as usize * uw;
            buf[row..row + uw].fill(px);
        }

        // Close button
        let close_fill = if cur.hover == HoverTarget::Close { PILL_HOVER } else { CARD_BG };
        fill_round(buf, uw, uh, lay.close_btn, close_fill, BORDER, sc(8));

        // Segmented tab control with sliding accent pill
        fill_round(buf, uw, uh, lay.tab_bar, CARD_BG, BORDER, sc(10));
        let tab_w = lay.tabs[0].w() as f32;
        let pill_l = (lay.tabs[0].l as f32 + cur.tab_anim * tab_w).round() as i32;
        let active_pill = BoxRc {
            l: pill_l,
            t: lay.tabs[0].t,
            r: pill_l + lay.tabs[0].w(),
            b: lay.tabs[0].b,
        };
        fill_round(buf, uw, uh, active_pill, ACCENT, ACCENT, sc(8));

        let pal_vals = [
            PaletteKind::Aurora,
            PaletteKind::Cyberpunk,
            PaletteKind::Solar,
            PaletteKind::Ocean,
            PaletteKind::Prism,
            PaletteKind::Custom,
            PaletteKind::Cover,
        ];
        let mode_vals = [VizMode::Bars, VizMode::Mirror, VizMode::Radial, VizMode::Particles];

        match cur.active_tab {
            0 => {
                // Mode card
                fill_round(buf, uw, uh, lay.mode_card, CARD_BG, BORDER, sc(12));
                for (i, &m) in mode_vals.iter().enumerate() {
                    let on = settings.mode == m;
                    let hov = cur.hover == HoverTarget::Mode(i);
                    let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.modes[i], fill, bcol, sc(8));
                }
                draw_toggle_anim(buf, uw, uh, lay.tog_viz_ai, cur.tog_anim[10], cur.dpi);

                // Palette card with live mini gradient strips inside each pill
                fill_round(buf, uw, uh, lay.pal_card, CARD_BG, BORDER, sc(12));
                let cov_cols = ui::current_cover_colors();
                for (i, &p) in pal_vals.iter().enumerate() {
                    let on = settings.palette == p;
                    let hov = cur.hover == HoverTarget::Palette(i);
                    let fill = if on { (52, 62, 86) } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.pals[i], fill, bcol, sc(8));
                    let strip = BoxRc {
                        l: lay.pals[i].l + scale(8, cur.dpi),
                        t: lay.pals[i].b - scale(7, cur.dpi),
                        r: lay.pals[i].r - scale(8, cur.dpi),
                        b: lay.pals[i].b - scale(3, cur.dpi),
                    };
                    let grad_cols = if p == PaletteKind::Cover {
                        cov_cols
                    } else {
                        settings.custom_colors
                    };
                    fill_gradient_bar(buf, uw, uh, strip, p, grad_cols, sc(2));
                }

                // Opacity card
                fill_round(buf, uw, uh, lay.alpha_card, CARD_BG, BORDER, sc(12));
                let th = scale(6, cur.dpi);
                let cy = (lay.slider_rect.t + lay.slider_rect.b) / 2;
                let track = BoxRc { l: lay.slider_rect.l, t: cy - th / 2, r: lay.slider_rect.r, b: cy + th / 2 };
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
                fill_circle(buf, uw, uh, (kx, cy as f32), kr, TEXT_PRI, ACCENT);
                draw_toggle_anim(buf, uw, uh, lay.tog_joker, cur.tog_anim[6], cur.dpi);
                let jp_hov = cur.hover == HoverTarget::JokerPackBtn;
                fill_round(buf, uw, uh, lay.joker_pack_btn, if jp_hov { PILL_HOVER } else { PILL_BG }, if jp_hov { ACCENT } else { BORDER }, sc(8));
                let jr_hov = cur.hover == HoverTarget::JokerReloadBtn;
                fill_round(buf, uw, uh, lay.joker_reload_btn, if jr_hov { PILL_HOVER } else { PILL_BG }, if jr_hov { ACCENT } else { BORDER }, sc(8));
                draw_toggle_anim(buf, uw, uh, lay.tog_dancer, cur.tog_anim[9], cur.dpi);
                let dk_hov = cur.hover == HoverTarget::DancerKindBtn;
                fill_round(buf, uw, uh, lay.dancer_kind_btn, if dk_hov { PILL_HOVER } else { PILL_BG }, if dk_hov { ACCENT } else { BORDER }, sc(8));
                let ds_hov = cur.hover == HoverTarget::DancerSideBtn;
                fill_round(buf, uw, uh, lay.dancer_side_btn, if ds_hov { PILL_HOVER } else { PILL_BG }, if ds_hov { ACCENT } else { BORDER }, sc(8));
                let dp_hov = cur.hover == HoverTarget::DancerPackBtn;
                fill_round(buf, uw, uh, lay.dancer_pack_btn, if dp_hov { PILL_HOVER } else { PILL_BG }, if dp_hov { ACCENT } else { BORDER }, sc(8));
                let dr_hov = cur.hover == HoverTarget::DancerReloadBtn;
                fill_round(buf, uw, uh, lay.dancer_reload_btn, if dr_hov { PILL_HOVER } else { PILL_BG }, if dr_hov { ACCENT } else { BORDER }, sc(8));
            }
            1 => {
                // Live 3-stop gradient preview bar
                fill_gradient_bar(buf, uw, uh, lay.grad_preview, PaletteKind::Custom, settings.custom_colors, sc(9));

                let cols = [
                    settings.custom_colors.stop_a,
                    settings.custom_colors.stop_b,
                    settings.custom_colors.stop_c,
                ];
                for (i, &c) in cols.iter().enumerate() {
                    let bcol = if i == cur.active_swatch { TEXT_PRI } else { BORDER };
                    fill_round(buf, uw, uh, lay.swatches[i], c, bcol, sc(9));
                }

                // 2D SV square
                let sv_r = sc(10);
                let scx = (lay.sv_rect.l + lay.sv_rect.r) as f32 * 0.5;
                let scy = (lay.sv_rect.t + lay.sv_rect.b) as f32 * 0.5;
                for y in lay.sv_rect.t..lay.sv_rect.b {
                    let v = 1.0 - (y - lay.sv_rect.t) as f32 / lay.sv_rect.h() as f32;
                    for x in lay.sv_rect.l..lay.sv_rect.r {
                        let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, scx, scy, lay.sv_rect.w() as f32 * 0.5, lay.sv_rect.h() as f32 * 0.5, sv_r);
                        if d < 0.8 {
                            let s = (x - lay.sv_rect.l) as f32 / lay.sv_rect.w() as f32;
                            blend_px(buf, uw, uh, x, y, hsv_to_rgb(cur.hue, s, v), (0.75 - d).clamp(0.0, 1.0));
                        }
                    }
                }
                let px_sv = lay.sv_rect.l as f32 + cur.sat * lay.sv_rect.w() as f32;
                let py_sv = lay.sv_rect.t as f32 + (1.0 - cur.val) * lay.sv_rect.h() as f32;
                fill_circle(buf, uw, uh, (px_sv, py_sv), sc(7), hsv_to_rgb(cur.hue, cur.sat, cur.val), TEXT_PRI);

                // Hue slider
                let hr = lay.hue_rect.h() as f32 * 0.5;
                let hcx = (lay.hue_rect.l + lay.hue_rect.r) as f32 * 0.5;
                let hcy = (lay.hue_rect.t + lay.hue_rect.b) as f32 * 0.5;
                for y in lay.hue_rect.t..lay.hue_rect.b {
                    for x in lay.hue_rect.l..lay.hue_rect.r {
                        let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, hcx, hcy, lay.hue_rect.w() as f32 * 0.5, hr, hr);
                        if d < 0.8 {
                            let t = (x - lay.hue_rect.l) as f32 / lay.hue_rect.w() as f32;
                            blend_px(buf, uw, uh, x, y, hsv_to_rgb(t * 360.0, 0.9, 1.0), (0.75 - d).clamp(0.0, 1.0));
                        }
                    }
                }
                let hx = lay.hue_rect.l as f32 + (cur.hue / 360.0).clamp(0.0, 1.0) * lay.hue_rect.w() as f32;
                fill_circle(buf, uw, uh, (hx, hcy), sc(8), hsv_to_rgb(cur.hue, 0.9, 1.0), TEXT_PRI);

                let rhov = cur.hover == HoverTarget::RandBtn;
                fill_round(buf, uw, uh, lay.rand_btn, if rhov { PILL_HOVER } else { CARD_BG }, if rhov { ACCENT } else { BORDER }, sc(10));
            }
            2 => {
                // Lyrics card (LRCLIB)
                fill_round(buf, uw, uh, lay.lyrics_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_lyrics, cur.tog_anim[4], cur.dpi);
                let ohov = cur.hover == HoverTarget::OffsetBox;
                fill_round(buf, uw, uh, lay.offset_box, if ohov { PILL_HOVER } else { PILL_BG }, if ohov { ACCENT } else { BORDER }, sc(8));

                // STT card (Groq Whisper / Gemini API)
                fill_round(buf, uw, uh, lay.stt_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_stt, cur.tog_anim[5], cur.dpi);
                let provs = [SttProvider::Groq, SttProvider::Gemini];
                for (i, &p) in provs.iter().enumerate() {
                    let on = settings.stt_provider == p;
                    let hov = cur.hover == HoverTarget::SttProvider(i);
                    let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.stt_providers[i], fill, bcol, sc(8));
                }
                fill_round(buf, uw, uh, lay.key_status_rc, PILL_BG, BORDER, sc(8));

                let phov = cur.hover == HoverTarget::PasteKeyBtn;
                fill_round(buf, uw, uh, lay.paste_key_btn, if phov { PILL_HOVER } else { PILL_BG }, if phov { ACCENT } else { BORDER }, sc(9));
                let chov = cur.hover == HoverTarget::ClearKeyBtn;
                fill_round(buf, uw, uh, lay.clear_key_btn, if chov { (98, 36, 44) } else { EXIT_BG }, EXIT_BORDER, sc(9));
                draw_toggle_anim(buf, uw, uh, lay.tog_silero_vad, cur.tog_anim[7], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_ai_profile, cur.tog_anim[8], cur.dpi);
            }
            _ => {
                // Source card
                fill_round(buf, uw, uh, lay.source_card, CARD_BG, BORDER, sc(12));
                let sh = cur.hover == HoverTarget::SourceBox;
                fill_round(buf, uw, uh, lay.source_box, if sh { PILL_HOVER } else { PILL_BG }, BORDER, sc(8));
                draw_toggle_anim(buf, uw, uh, lay.tog_media, cur.tog_anim[0], cur.dpi);

                // Window card
                fill_round(buf, uw, uh, lay.win_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_mini, cur.tog_anim[1], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_topmost, cur.tog_anim[2], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_ct, cur.tog_anim[3], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_autohide, cur.tog_anim[11], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_media_ctrl, cur.tog_anim[12], cur.dpi);

                let ehov = cur.hover == HoverTarget::ExitBtn;
                fill_round(buf, uw, uh, lay.exit_btn, if ehov { (98, 36, 44) } else { EXIT_BG }, EXIT_BORDER, sc(10));
            }
        }

        // Crisp outer 18px border
        let wr = sc(18).min((w.min(h) as f32) * 0.45);
        let band = wr.ceil() as i32 + 2;
        for y in 0..h {
            if y > band && y < h - band {
                blend_px(buf, uw, uh, 0, y, BORDER, 0.85);
                blend_px(buf, uw, uh, w - 1, y, BORDER, 0.85);
                continue;
            }
            for x in 0..w {
                let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, w as f32 * 0.5, h as f32 * 0.5, w as f32 * 0.5 - 0.8, h as f32 * 0.5 - 0.8, wr);
                if d.abs() < 1.1 {
                    blend_px(buf, uw, uh, x, y, lerp_rgb(BORDER, ACCENT, 0.14), (1.0 - d.abs() / 1.1).clamp(0.0, 1.0) * 0.9);
                }
            }
        }

        // ClearType text
        SetBkMode(surf.dc, TRANSPARENT as i32);
        draw_text(
            surf.dc,
            cur.font_title,
            "PulseScope",
            RECT { left: lay.pad, top: scale(8, cur.dpi), right: lay.close_btn.l - 8, bottom: lay.header_h },
            TEXT_PRI,
            DT_LEFT,
        );
        draw_text(surf.dc, cur.font_semi, "×", lay.close_btn.to_rect(), TEXT_PRI, DT_CENTER);

        let tab_names = ["Эффект", "Цвета", "Текст", "Окно"];
        for (i, name) in tab_names.iter().enumerate() {
            let on = cur.active_tab == i;
            draw_text(
                surf.dc,
                if on { cur.font_semi } else { cur.font_reg },
                name,
                lay.tabs[i].to_rect(),
                if on { TEXT_DARK } else { TEXT_MUTED },
                DT_CENTER,
            );
        }

        match cur.active_tab {
            0 => {
                draw_text(surf.dc, cur.font_small, "РЕЖИМ ВИЗУАЛИЗАЦИИ", RECT { left: lay.mode_card.l + scale(12, cur.dpi), top: lay.mode_card.t + scale(6, cur.dpi), right: lay.mode_card.r - scale(12, cur.dpi), bottom: lay.mode_card.t + scale(24, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                let mnames = ["Спектр", "Волна", "Пульс", "Искры"];
                for (i, name) in mnames.iter().enumerate() {
                    let on = settings.mode == mode_vals[i];
                    draw_text(surf.dc, if on { cur.font_semi } else { cur.font_reg }, name, lay.modes[i].to_rect(), if on { TEXT_DARK } else { TEXT_PRI }, DT_CENTER);
                }
                draw_text(surf.dc, cur.font_small, "Реакция графиков на дроп/бит", RECT { left: lay.tog_viz_ai.l, top: lay.tog_viz_ai.t, right: lay.tog_viz_ai.r - scale(48, cur.dpi), bottom: lay.tog_viz_ai.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "ЦВЕТОВАЯ ПАЛИТРА", RECT { left: lay.pal_card.l + scale(12, cur.dpi), top: lay.pal_card.t + scale(6, cur.dpi), right: lay.pal_card.r - scale(12, cur.dpi), bottom: lay.pal_card.t + scale(24, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                let pnames = ["Аврора", "Киберпанк", "Солнце", "Океан", "Радуга", "Своя", "Обложка трека"];
                for (i, name) in pnames.iter().enumerate() {
                    let on = settings.palette == pal_vals[i];
                    let mut r = lay.pals[i].to_rect();
                    r.bottom -= scale(5, cur.dpi);
                    draw_text(surf.dc, if on { cur.font_semi } else { cur.font_reg }, name, r, if on { ACCENT } else { TEXT_PRI }, DT_CENTER);
                }

                draw_text(surf.dc, cur.font_small, "ПРОЗРАЧНОСТЬ", RECT { left: lay.alpha_card.l + scale(12, cur.dpi), top: lay.alpha_card.t + scale(6, cur.dpi), right: lay.alpha_card.r - scale(64, cur.dpi), bottom: lay.alpha_card.t + scale(24, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_semi, &format!("{}%", settings.opacity_pct), RECT { left: lay.alpha_card.r - scale(64, cur.dpi), top: lay.alpha_card.t + scale(6, cur.dpi), right: lay.alpha_card.r - scale(12, cur.dpi), bottom: lay.alpha_card.t + scale(24, cur.dpi) }, ACCENT, DT_RIGHT);
                draw_text(surf.dc, cur.font_reg, "Джокер (реакция на бит) [J]", RECT { left: lay.tog_joker.l, top: lay.tog_joker.t, right: lay.tog_joker.r - scale(48, cur.dpi), bottom: lay.tog_joker.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Папка мем-пака", lay.joker_pack_btn.to_rect(), TEXT_PRI, DT_CENTER);
                let pack_cnt = ui::joker_pack_count();
                let reload_lbl = if pack_cnt == 0 {
                    "Обновить пак".to_string()
                } else {
                    format!("Обновить ({pack_cnt}/5)")
                };
                draw_text(surf.dc, cur.font_small, &reload_lbl, lay.joker_reload_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_reg, "Танцор в углу [G]", RECT { left: lay.tog_dancer.l, top: lay.tog_dancer.t, right: lay.tog_dancer.r - scale(48, cur.dpi), bottom: lay.tog_dancer.b }, TEXT_PRI, DT_LEFT);
                let dancer_lbl = match settings.dancer_kind {
                    DancerKind::Combo => "Комбо: Беззубик+Кот",
                    DancerKind::Toothless => "Персонаж: Беззубик",
                    DancerKind::Breakdance => "Персонаж: Кот-брейк",
                };
                let side_lbl = match settings.dancer_side {
                    DancerSide::Right => "Угол: справа",
                    DancerSide::Left => "Угол: слева",
                };
                draw_text(surf.dc, cur.font_small, dancer_lbl, lay.dancer_kind_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, side_lbl, lay.dancer_side_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Папка танцора", lay.dancer_pack_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                let d_cnt = ui::dancer_pack_count();
                let d_reload_lbl = if d_cnt == 0 {
                    "Обновить".to_string()
                } else {
                    format!("Обновить ({d_cnt}/3)")
                };
                draw_text(surf.dc, cur.font_small, &d_reload_lbl, lay.dancer_reload_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
            }
            1 => {
                let stops = [
                    ("Старт", settings.custom_colors.stop_a),
                    ("Центр", settings.custom_colors.stop_b),
                    ("Финиш", settings.custom_colors.stop_c),
                ];
                for (i, (lbl, c)) in stops.iter().enumerate() {
                    let lum = c.0 as u32 * 299 + c.1 as u32 * 587 + c.2 as u32 * 114;
                    let fg = if lum > 140_000 { TEXT_DARK } else { TEXT_PRI };
                    let txt = format!("{lbl} #{:02X}{:02X}{:02X}", c.0, c.1, c.2);
                    draw_text(surf.dc, cur.font_small, &txt, lay.swatches[i].to_rect(), fg, DT_CENTER);
                }
                draw_text(surf.dc, cur.font_semi, "Случайная палитра", lay.rand_btn.to_rect(), TEXT_PRI, DT_CENTER);
            }
            2 => {
                draw_text(surf.dc, cur.font_small, "СУБТИТРЫ (LRCLIB · БЕЗ КЛЮЧА)", RECT { left: lay.lyrics_card.l + scale(12, cur.dpi), top: lay.lyrics_card.t + scale(7, cur.dpi), right: lay.lyrics_card.r - scale(12, cur.dpi), bottom: lay.lyrics_card.t + scale(25, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Текст треков (синхронно)", RECT { left: lay.tog_lyrics.l, top: lay.tog_lyrics.t, right: lay.tog_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_lyrics.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_semi, "‹", lay.offset_minus.to_rect(), TEXT_MUTED, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "›", lay.offset_plus.to_rect(), TEXT_MUTED, DT_CENTER);
                let off_label = if settings.lyrics_offset_ms == 0 {
                    "Сдвиг: 0.0 с".to_string()
                } else {
                    format!("Сдвиг: {:+.1} с (клик — сброс)", settings.lyrics_offset_ms as f32 / 1000.0)
                };
                draw_text(surf.dc, cur.font_small, &off_label, RECT { left: lay.offset_minus.r, top: lay.offset_box.t, right: lay.offset_plus.l, bottom: lay.offset_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "РАСПОЗНАВАНИЕ РЕЧИ", RECT { left: lay.stt_card.l + scale(12, cur.dpi), top: lay.stt_card.t + scale(7, cur.dpi), right: lay.stt_card.r - scale(12, cur.dpi), bottom: lay.stt_card.t + scale(25, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Только речь и разговоры", RECT { left: lay.tog_stt.l, top: lay.tog_stt.t, right: lay.tog_stt.r - scale(48, cur.dpi), bottom: lay.tog_stt.b }, TEXT_PRI, DT_LEFT);

                let prov_vals = [SttProvider::Groq, SttProvider::Gemini];
                let prov_names = ["Groq Whisper", "Gemini API"];
                for (i, name) in prov_names.iter().enumerate() {
                    let on = settings.stt_provider == prov_vals[i];
                    draw_text(
                        surf.dc,
                        if on { cur.font_semi } else { cur.font_reg },
                        name,
                        lay.stt_providers[i].to_rect(),
                        if on { TEXT_DARK } else { TEXT_PRI },
                        DT_CENTER,
                    );
                }

                let status = masked_key_label(
                    settings.stt_provider,
                    &settings.gemini_api_key,
                    &settings.groq_api_key,
                );
                draw_text(surf.dc, cur.font_small, &status, RECT { left: lay.key_status_rc.l + scale(10, cur.dpi), top: lay.key_status_rc.t, right: lay.key_status_rc.r - scale(10, cur.dpi), bottom: lay.key_status_rc.b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_semi, "Вставить ключ", lay.paste_key_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "Очистить", lay.clear_key_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_small, "Нейро-VAD Silero (речь/музыка)", RECT { left: lay.tog_silero_vad.l, top: lay.tog_silero_vad.t, right: lay.tog_silero_vad.r - scale(48, cur.dpi), bottom: lay.tog_silero_vad.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "ИИ-профиль трека (1 зап./трек)", RECT { left: lay.tog_ai_profile.l, top: lay.tog_ai_profile.t, right: lay.tog_ai_profile.r - scale(48, cur.dpi), bottom: lay.tog_ai_profile.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let hint = ui::intel_status_label();
                draw_text(surf.dc, cur.font_small, &hint, RECT { left: lay.paste_key_btn.l, top: lay.tog_ai_profile.b + scale(4, cur.dpi), right: lay.stt_card.r - scale(12, cur.dpi), bottom: lay.stt_card.b - scale(4, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
            _ => {
                draw_text(surf.dc, cur.font_small, "ИСТОЧНИК ТРЕКА", RECT { left: lay.source_card.l + scale(12, cur.dpi), top: lay.source_card.t + scale(8, cur.dpi), right: lay.source_card.r - scale(12, cur.dpi), bottom: lay.source_card.t + scale(28, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                let src_text = if settings.preferred_source.is_empty() {
                    "Авто (видимое окно)"
                } else {
                    settings.preferred_source.as_str()
                };
                draw_text(surf.dc, cur.font_semi, "‹", lay.source_prev.to_rect(), TEXT_MUTED, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "›", lay.source_next.to_rect(), TEXT_MUTED, DT_CENTER);
                draw_text(surf.dc, cur.font_reg, src_text, RECT { left: lay.source_prev.r, top: lay.source_box.t, right: lay.source_next.l, bottom: lay.source_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Показывать трек", RECT { left: lay.tog_media.l, top: lay.tog_media.t, right: lay.tog_media.r - scale(48, cur.dpi), bottom: lay.tog_media.b }, TEXT_PRI, DT_LEFT);

                draw_text(surf.dc, cur.font_small, "УПРАВЛЕНИЕ ОКНОМ", RECT { left: lay.win_card.l + scale(12, cur.dpi), top: lay.win_card.t + scale(8, cur.dpi), right: lay.win_card.r - scale(12, cur.dpi), bottom: lay.win_card.t + scale(28, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Мини-режим (фикс. размер) [F]", RECT { left: lay.tog_mini.l, top: lay.tog_mini.t, right: lay.tog_mini.r - scale(48, cur.dpi), bottom: lay.tog_mini.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Поверх всех окон [T]", RECT { left: lay.tog_topmost.l, top: lay.tog_topmost.t, right: lay.tog_topmost.r - scale(48, cur.dpi), bottom: lay.tog_topmost.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Сквозные клики", RECT { left: lay.tog_ct.l, top: lay.tog_ct.t, right: lay.tog_ct.r - scale(48, cur.dpi), bottom: lay.tog_ct.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Скрывать в полноэкранных играх", RECT { left: lay.tog_autohide.l, top: lay.tog_autohide.t, right: lay.tog_autohide.r - scale(48, cur.dpi), bottom: lay.tog_autohide.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Кнопки плеера при наведении", RECT { left: lay.tog_media_ctrl.l, top: lay.tog_media_ctrl.t, right: lay.tog_media_ctrl.r - scale(48, cur.dpi), bottom: lay.tog_media_ctrl.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_semi, "Выход из PulseScope", lay.exit_btn.to_rect(), TEXT_PRI, DT_CENTER);
            }
        }

        // Smooth premultiplied alpha mask for silky-smooth rounded corners
        apply_rounded_alpha_premul(buf, uw, uh, sc(18));

        let pt_dst = POINT { x: cur.win_x, y: cur.win_y };
        let size = SIZE { cx: w, cy: h };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            cur.hwnd,
            screen_dc,
            &pt_dst,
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

pub fn tick_and_draw(dt: f32) {
    let mut cur = st();
    if cur.hwnd.is_null() || !cur.visible {
        return;
    }

    let (settings, _) = ui::current_settings_and_sources();
    let k = 1.0 - (-18.0 * dt).exp();
    let mut needs_paint = cur.dirty;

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
        if settings.click_through { 1.0 } else { 0.0 },
        if settings.show_lyrics { 1.0 } else { 0.0 },
        if settings.show_stt { 1.0 } else { 0.0 },
        if settings.joker_mode { 1.0 } else { 0.0 },
        if settings.music_ai.silero_vad { 1.0 } else { 0.0 },
        if settings.music_ai.ai_track_profile { 1.0 } else { 0.0 },
        if settings.dancer_mode { 1.0 } else { 0.0 },
        if settings.viz_music_ai { 1.0 } else { 0.0 },
        if settings.fullscreen_autohide { 1.0 } else { 0.0 },
        if settings.show_media_controls { 1.0 } else { 0.0 },
    ];
    for (a, t) in cur.tog_anim.iter_mut().zip(targets.iter()) {
        if (*a - *t).abs() > 0.002 {
            *a += (*t - *a) * k;
            needs_paint = true;
        } else {
            *a = *t;
        }
    }

    // Track hover only when not dragging, and repaint only if the hovered control changed.
    if cur.drag == DragTarget::None {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            if GetCursorPos(&mut pt) != 0 && ScreenToClient(cur.hwnd, &mut pt) != 0 {
                let lay = TabLayout::compute(cur.win_w, cur.win_h, cur.dpi);
                let next_hover = hit_hover(&lay, cur.active_tab, cur.win_w, cur.win_h, pt.x, pt.y);
                if next_hover != cur.hover {
                    cur.hover = next_hover;
                    needs_paint = true;
                }
            }
        }
    }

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
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            let x = (lparam as i32) as i16 as i32;
            let y = ((lparam >> 16) as i32) as i16 as i32;
            let cur = st();
            let lay = TabLayout::compute(cur.win_w, cur.win_h, cur.dpi);

            if lay.close_btn.contains(x, y) {
                let mut c = st();
                c.visible = false;
                set_st(c);
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }

            if y < lay.header_h {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let mut c = st();
                c.drag = DragTarget::Header {
                    grab_dx: pt.x - c.win_x,
                    grab_dy: pt.y - c.win_y,
                };
                set_st(c);
                SetCapture(hwnd);
                return 0;
            }

            for (i, tab) in lay.tabs.iter().enumerate() {
                if tab.contains(x, y) {
                    let mut c = st();
                    c.active_tab = i;
                    c.dirty = true;
                    set_st(c);
                    return 0;
                }
            }

            match cur.active_tab {
                0 => {
                    let mode_vals = [VizMode::Bars, VizMode::Mirror, VizMode::Radial, VizMode::Particles];
                    for (i, &m) in mode_vals.iter().enumerate() {
                        if lay.modes[i].contains(x, y) {
                            ui::set_mode(m);
                            sync_settings_ui();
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
                        PaletteKind::Cover,
                    ];
                    for (i, &p) in pal_vals.iter().enumerate() {
                        if lay.pals[i].contains(x, y) {
                            ui::set_palette(p);
                            sync_settings_ui();
                            return 0;
                        }
                    }
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_viz_ai.contains(x, y) {
                        ui::set_viz_music_ai(!settings.viz_music_ai);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.slider_rect.contains(x, y) {
                        let mut c = st();
                        c.drag = DragTarget::Opacity;
                        set_st(c);
                        SetCapture(hwnd);
                        update_drag(&lay, x, y, false);
                        return 0;
                    }
                    if lay.tog_joker.contains(x, y) {
                        ui::set_joker_mode(!settings.joker_mode);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.joker_pack_btn.contains(x, y) {
                        ui::open_joker_pack_folder();
                        return 0;
                    }
                    if lay.joker_reload_btn.contains(x, y) {
                        let _ = ui::reload_joker_pack();
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_dancer.contains(x, y) {
                        ui::set_dancer_mode(!settings.dancer_mode);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.dancer_kind_btn.contains(x, y) {
                        ui::cycle_dancer_kind();
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.dancer_side_btn.contains(x, y) {
                        ui::toggle_dancer_side();
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.dancer_pack_btn.contains(x, y) {
                        ui::open_dancer_pack_folder();
                        return 0;
                    }
                    if lay.dancer_reload_btn.contains(x, y) {
                        let _ = ui::reload_dancer_pack();
                        sync_settings_ui();
                        return 0;
                    }
                }
                1 => {
                    for (i, sw) in lay.swatches.iter().enumerate() {
                        if sw.contains(x, y) {
                            load_hsv_from_swatch(i);
                            return 0;
                        }
                    }
                    if lay.sv_rect.contains(x, y) {
                        let mut c = st();
                        c.drag = DragTarget::ColorSv;
                        set_st(c);
                        SetCapture(hwnd);
                        update_drag(&lay, x, y, false);
                        return 0;
                    }
                    if lay.hue_rect.contains(x, y) {
                        let mut c = st();
                        c.drag = DragTarget::ColorHue;
                        set_st(c);
                        SetCapture(hwnd);
                        update_drag(&lay, x, y, false);
                        return 0;
                    }
                    if lay.rand_btn.contains(x, y) {
                        let seed = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_nanos() as u64)
                            .unwrap_or(42);
                        let colors = crate::theme::CustomColors::random_pleasant(seed);
                        ui::set_custom_palette(colors);
                        load_hsv_from_swatch(st().active_swatch);
                        return 0;
                    }
                }
                2 => {
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_lyrics.contains(x, y) {
                        ui::set_show_lyrics(!settings.show_lyrics);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.offset_minus.contains(x, y) {
                        ui::adjust_lyrics_offset(-100);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.offset_plus.contains(x, y) {
                        ui::adjust_lyrics_offset(100);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.offset_box.contains(x, y) {
                        ui::reset_lyrics_offset();
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_stt.contains(x, y) {
                        ui::set_show_stt(!settings.show_stt);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.stt_providers[0].contains(x, y) {
                        ui::set_stt_provider(SttProvider::Groq);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.stt_providers[1].contains(x, y) {
                        ui::set_stt_provider(SttProvider::Gemini);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.paste_key_btn.contains(x, y) {
                        let key = read_clipboard_text(hwnd);
                        if !key.is_empty() {
                            ui::set_stt_api_key(key);
                            sync_settings_ui();
                        }
                        return 0;
                    }
                    if lay.clear_key_btn.contains(x, y) {
                        ui::set_stt_api_key(String::new());
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_silero_vad.contains(x, y) {
                        ui::set_silero_vad(!settings.music_ai.silero_vad);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_ai_profile.contains(x, y) {
                        ui::set_ai_track_profile(!settings.music_ai.ai_track_profile);
                        sync_settings_ui();
                        return 0;
                    }
                }
                _ => {
                    if lay.source_prev.contains(x, y) {
                        cycle_source(-1);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.source_next.contains(x, y) || lay.source_box.contains(x, y) {
                        cycle_source(1);
                        sync_settings_ui();
                        return 0;
                    }
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_media.contains(x, y) {
                        ui::set_show_media(!settings.show_media);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_mini.contains(x, y) {
                        ui::set_mini_mode(!settings.mini_mode);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_topmost.contains(x, y) {
                        ui::set_topmost(!settings.topmost);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_ct.contains(x, y) {
                        ui::set_click_through(!settings.click_through);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_autohide.contains(x, y) {
                        ui::set_fullscreen_autohide(!settings.fullscreen_autohide);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_media_ctrl.contains(x, y) {
                        ui::set_show_media_controls(!settings.show_media_controls);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.exit_btn.contains(x, y) {
                        ui::request_exit();
                        return 0;
                    }
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            if st().drag != DragTarget::None {
                let x = (lparam as i32) as i16 as i32;
                let y = ((lparam >> 16) as i32) as i16 as i32;
                let cur = st();
                let lay = TabLayout::compute(cur.win_w, cur.win_h, cur.dpi);
                update_drag(&lay, x, y, false);
            }
            0
        }
        WM_LBUTTONUP => {
            let drag = st().drag;
            if drag != DragTarget::None {
                let mut cur = st();
                cur.drag = DragTarget::None;
                if !matches!(drag, DragTarget::Header { .. }) {
                    cur.dirty = true;
                }
                set_st(cur);
                ReleaseCapture();
                if matches!(drag, DragTarget::Opacity | DragTarget::ColorSv | DragTarget::ColorHue) {
                    ui::save_settings();
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            let mut c = st();
            c.drag = DragTarget::None;
            set_st(c);
            0
        }
        WM_KEYDOWN => {
            if wparam as u32 == 0x1B {
                let mut c = st();
                c.visible = false;
                set_st(c);
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_CLOSE => {
            let mut c = st();
            c.visible = false;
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
            for f in [cur.font_reg, cur.font_semi, cur.font_title, cur.font_small] {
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
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED_FLAG,
        cls_name.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        160,
        160,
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
    let win_w = scale(BASE_W, dpi);
    let win_h = scale(BASE_H, dpi);

    // Position neatly next to or above the owner window
    let mut orc = RECT { left: 200, top: 200, right: 860, bottom: 450 };
    if !owner.is_null() {
        GetWindowRect(owner, &mut orc);
    }
    let win_x = (orc.right - win_w).max(20);
    let win_y = (orc.top - win_h - scale(12, dpi)).max(20);

    let font_reg = create_font(12, FW_NORMAL as i32, dpi);
    let font_semi = create_font(12, FW_SEMIBOLD as i32, dpi);
    let font_title = create_font(14, FW_SEMIBOLD as i32, dpi);
    let font_small = create_font(10, FW_SEMIBOLD as i32, dpi);

    let (settings, _) = ui::current_settings_and_sources();
    set_st(SettingsState {
        hwnd,
        win_x,
        win_y,
        win_w,
        win_h,
        dpi,
        visible: true,
        dirty: true,
        pos_dirty: false,
        font_reg,
        font_semi,
        font_title,
        font_small,
        active_tab: 0,
        tab_anim: 0.0,
        active_swatch: 1,
        hue: 199.0,
        sat: 0.77,
        val: 0.97,
        hover: HoverTarget::None,
        tog_anim: [
            if settings.show_media { 1.0 } else { 0.0 },
            if settings.mini_mode { 1.0 } else { 0.0 },
            if settings.topmost { 1.0 } else { 0.0 },
            if settings.click_through { 1.0 } else { 0.0 },
            if settings.show_lyrics { 1.0 } else { 0.0 },
            if settings.show_stt { 1.0 } else { 0.0 },
            if settings.joker_mode { 1.0 } else { 0.0 },
            if settings.music_ai.silero_vad { 1.0 } else { 0.0 },
            if settings.music_ai.ai_track_profile { 1.0 } else { 0.0 },
            if settings.dancer_mode { 1.0 } else { 0.0 },
            if settings.viz_music_ai { 1.0 } else { 0.0 },
            if settings.fullscreen_autohide { 1.0 } else { 0.0 },
            if settings.show_media_controls { 1.0 } else { 0.0 },
        ],
        drag: DragTarget::None,
    });
    load_hsv_from_swatch(1);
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
    cur.dirty = true;
    set_st(cur);
    unsafe {
        present_settings();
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
        let h = scale(BASE_H, 96);
        let lay = TabLayout::compute(w, h, 96);
        let center = |r: BoxRc| ((r.l + r.r) / 2, (r.t + r.b) / 2);

        assert_eq!(hit_hover(&lay, 0, w, h, -10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay, 0, w, h, w + 10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay, 0, w, h, 4, 4), HoverTarget::None);

        let (cx, cy) = center(lay.close_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, cx, cy), HoverTarget::Close);
        let (mx, my) = center(lay.modes[2]);
        assert_eq!(hit_hover(&lay, 0, w, h, mx, my), HoverTarget::Mode(2));
        let (px, py) = center(lay.pals[4]);
        assert_eq!(hit_hover(&lay, 0, w, h, px, py), HoverTarget::Palette(4));
        let (sx, sy) = center(lay.slider_rect);
        assert_eq!(hit_hover(&lay, 0, w, h, sx, sy), HoverTarget::Slider);
        let (jpx, jpy) = center(lay.joker_pack_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, jpx, jpy), HoverTarget::JokerPackBtn);
        let (jrx, jry) = center(lay.joker_reload_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, jrx, jry), HoverTarget::JokerReloadBtn);
        let (dkx, dky) = center(lay.dancer_kind_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, dkx, dky), HoverTarget::DancerKindBtn);
        let (dsx, dsy) = center(lay.dancer_side_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, dsx, dsy), HoverTarget::DancerSideBtn);
        let (dpx, dpy) = center(lay.dancer_pack_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, dpx, dpy), HoverTarget::DancerPackBtn);
        let (drx, dry) = center(lay.dancer_reload_btn);
        assert_eq!(hit_hover(&lay, 0, w, h, drx, dry), HoverTarget::DancerReloadBtn);
        let (p6x, p6y) = center(lay.pals[6]);
        assert_eq!(hit_hover(&lay, 0, w, h, p6x, p6y), HoverTarget::Palette(6));
        let (rx, ry) = center(lay.rand_btn);
        assert_eq!(hit_hover(&lay, 1, w, h, rx, ry), HoverTarget::RandBtn);
        let (ox, oy) = center(lay.offset_box);
        assert_eq!(hit_hover(&lay, 2, w, h, ox, oy), HoverTarget::OffsetBox);
        let (p0x, p0y) = center(lay.stt_providers[0]);
        assert_eq!(hit_hover(&lay, 2, w, h, p0x, p0y), HoverTarget::SttProvider(0));
        let (p1x, p1y) = center(lay.stt_providers[1]);
        assert_eq!(hit_hover(&lay, 2, w, h, p1x, p1y), HoverTarget::SttProvider(1));
        let (pkx, pky) = center(lay.paste_key_btn);
        assert_eq!(hit_hover(&lay, 2, w, h, pkx, pky), HoverTarget::PasteKeyBtn);
        let (ckx, cky) = center(lay.clear_key_btn);
        assert_eq!(hit_hover(&lay, 2, w, h, ckx, cky), HoverTarget::ClearKeyBtn);
        let (bx, by) = center(lay.source_box);
        assert_eq!(hit_hover(&lay, 3, w, h, bx, by), HoverTarget::SourceBox);
        let (ex, ey) = center(lay.exit_btn);
        assert_eq!(hit_hover(&lay, 3, w, h, ex, ey), HoverTarget::ExitBtn);
    }

    #[test]
    fn settings_layouts_fit_and_never_overlap() {
        for dpi in [96, 120, 144] {
            let w = scale(BASE_W, dpi);
            let h = scale(BASE_H, dpi);
            let lay = TabLayout::compute(w, h, dpi);

            let tab0 = [
                ("close", lay.close_btn),
                ("tab_bar", lay.tab_bar),
                ("mode0", lay.modes[0]),
                ("mode1", lay.modes[1]),
                ("mode2", lay.modes[2]),
                ("mode3", lay.modes[3]),
                ("tog_viz_ai", lay.tog_viz_ai),
                ("pal0", lay.pals[0]),
                ("pal1", lay.pals[1]),
                ("pal2", lay.pals[2]),
                ("pal3", lay.pals[3]),
                ("pal4", lay.pals[4]),
                ("pal5", lay.pals[5]),
                ("pal6", lay.pals[6]),
                ("slider", lay.slider_rect),
                ("tog_joker", lay.tog_joker),
                ("joker_pack", lay.joker_pack_btn),
                ("joker_reload", lay.joker_reload_btn),
                ("tog_dancer", lay.tog_dancer),
                ("dancer_kind", lay.dancer_kind_btn),
                ("dancer_side", lay.dancer_side_btn),
                ("dancer_pack", lay.dancer_pack_btn),
                ("dancer_reload", lay.dancer_reload_btn),
            ];
            for (n, r) in tab0 {
                assert_in_bounds(r, w, h, n);
            }
            assert_no_overlaps(&tab0);

            let tab1 = [
                ("close", lay.close_btn),
                ("tab_bar", lay.tab_bar),
                ("grad", lay.grad_preview),
                ("sw0", lay.swatches[0]),
                ("sw1", lay.swatches[1]),
                ("sw2", lay.swatches[2]),
                ("sv", lay.sv_rect),
                ("hue", lay.hue_rect),
                ("rand", lay.rand_btn),
            ];
            for (n, r) in tab1 {
                assert_in_bounds(r, w, h, n);
            }
            assert_no_overlaps(&tab1);

            let tab2 = [
                ("close", lay.close_btn),
                ("tab_bar", lay.tab_bar),
                ("tog_lyrics", lay.tog_lyrics),
                ("offset_box", lay.offset_box),
                ("tog_stt", lay.tog_stt),
                ("stt_prov0", lay.stt_providers[0]),
                ("stt_prov1", lay.stt_providers[1]),
                ("key_status", lay.key_status_rc),
                ("paste_key", lay.paste_key_btn),
                ("clear_key", lay.clear_key_btn),
                ("tog_silero_vad", lay.tog_silero_vad),
                ("tog_ai_profile", lay.tog_ai_profile),
            ];
            for (n, r) in tab2 {
                assert_in_bounds(r, w, h, n);
            }
            assert_no_overlaps(&tab2);

            let tab3 = [
                ("close", lay.close_btn),
                ("tab_bar", lay.tab_bar),
                ("src", lay.source_box),
                ("tog_media", lay.tog_media),
                ("tog_mini", lay.tog_mini),
                ("tog_top", lay.tog_topmost),
                ("tog_ct", lay.tog_ct),
                ("tog_autohide", lay.tog_autohide),
                ("tog_media_ctrl", lay.tog_media_ctrl),
                ("exit", lay.exit_btn),
            ];
            for (n, r) in tab3 {
                assert_in_bounds(r, w, h, n);
            }
            assert_no_overlaps(&tab3);
        }
    }
}
