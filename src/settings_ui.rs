use crate::hotkeys::{is_pure_modifier_vk, HotkeyAction, HotkeyBind, RegStatus};
use crate::render::{apply_rounded_alpha_premul, blend_px, pack_px, sd_round_rect};
use crate::theme::{
    lerp_rgb, rgb, CustomColors, DancerKind, DancerSide, EdgeLayoutPreset, FpsCap, PaletteKind,
    SourceFilter, SttProvider, VizMode, WindowForm,
};
use crate::ui;
use crate::updater::{self, UpdateStatus};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_BACK,
    VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON,
    VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, LoadCursorW,
    RegisterClassW, SetForegroundWindow, SetWindowPos, ShowWindow, UpdateLayeredWindow, IDC_ARROW,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, ULW_ALPHA, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WNDCLASSW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
const BASE_W: i32 = 528;
const BASE_H: i32 = 828;

const BG_TOP: (u8, u8, u8) = (9, 9, 11);
const BG_BOT: (u8, u8, u8) = (9, 9, 11);
const CARD_BG: (u8, u8, u8) = (16, 16, 19);
const PILL_BG: (u8, u8, u8) = (24, 24, 28);
const PILL_HOVER: (u8, u8, u8) = (35, 35, 40);
const BORDER: (u8, u8, u8) = (34, 34, 39);
const BORDER_STRONG: (u8, u8, u8) = (56, 56, 64);
const ACCENT: (u8, u8, u8) = (228, 228, 232);
const TEXT_PRI: (u8, u8, u8) = (238, 238, 242);
const TEXT_MUTED: (u8, u8, u8) = (138, 138, 148);
const TEXT_DARK: (u8, u8, u8) = (10, 10, 12);
const EXIT_BG: (u8, u8, u8) = (34, 18, 20);
const EXIT_BG_HOVER: (u8, u8, u8) = (56, 24, 28);
const EXIT_BORDER: (u8, u8, u8) = (240, 113, 120);
const EXIT_TEXT: (u8, u8, u8) = (245, 159, 164);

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
    OffsetBox,
    SttProvider(usize),
    PasteKeyBtn,
    ClearKeyBtn,
    Form(usize),
    ResetIslandBtn,
    EdgePreset(usize),
    EdgeIntSlider,
    EdgeHeightSlider,
    DeskFps(usize),
    FsFps(usize),
    SourcePreset(usize),
    SourceBox,
    HotkeyRow(usize),
    HotkeyResetBtn,
    UpdateCheckBtn,
    UpdateInstallBtn,
    UpdateOpenPageBtn,
    ExitBtn,
}

#[derive(Clone, Copy)]
struct VisibleFlags {
    joker_on: bool,
    dancer_on: bool,
    lyrics_on: bool,
    stt_on: bool,
    form: WindowForm,
    update_ready: bool,
}

fn hit_hover(
    lay: &TabLayout,
    active_tab: usize,
    vis: VisibleFlags,
    win_w: i32,
    win_h: i32,
    x: i32,
    y: i32,
) -> HoverTarget {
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
            if lay.slider_rect.contains(x, y) {
                return HoverTarget::Slider;
            }
        }
        1 => {
            for (i, r) in lay.pals.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Palette(i);
                }
            }
        }
        2 => {
            if vis.joker_on {
                if lay.joker_pack_btn.contains(x, y) {
                    return HoverTarget::JokerPackBtn;
                }
                if lay.joker_reload_btn.contains(x, y) {
                    return HoverTarget::JokerReloadBtn;
                }
            }
            if vis.dancer_on {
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
        }
        3 => {
            if vis.lyrics_on && lay.offset_box.contains(x, y) {
                return HoverTarget::OffsetBox;
            }
            if vis.stt_on {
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
        }
        4 => {
            for (i, r) in lay.forms.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Form(i);
                }
            }
            if vis.form == WindowForm::DynamicIsland && lay.reset_island_btn.contains(x, y) {
                return HoverTarget::ResetIslandBtn;
            }
            if vis.form == WindowForm::EdgeAura {
                for (i, r) in lay.edge_presets.iter().enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::EdgePreset(i);
                    }
                }
                if lay.edge_int_slider.contains(x, y) {
                    return HoverTarget::EdgeIntSlider;
                }
                if lay.edge_h_slider.contains(x, y) {
                    return HoverTarget::EdgeHeightSlider;
                }
            }
            for (i, r) in lay.source_presets.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::SourcePreset(i);
                }
            }
            if lay.source_box.contains(x, y) {
                return HoverTarget::SourceBox;
            }
            for (i, r) in lay.desk_fps_btns.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::DeskFps(i);
                }
            }
            for (i, r) in lay.fs_fps_btns.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::FsFps(i);
                }
            }
            if lay.exit_btn.contains(x, y) {
                return HoverTarget::ExitBtn;
            }
        }
        5 => {
            for (i, r) in lay.hk_rows.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::HotkeyRow(i);
                }
            }
            if lay.hk_reset_btn.contains(x, y) {
                return HoverTarget::HotkeyResetBtn;
            }
        }
        _ => {
            if lay.update_check_btn.contains(x, y) {
                return HoverTarget::UpdateCheckBtn;
            }
            if vis.update_ready && lay.update_install_btn.contains(x, y) {
                return HoverTarget::UpdateInstallBtn;
            }
            if lay.update_open_btn.contains(x, y) {
                return HoverTarget::UpdateOpenPageBtn;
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
    EdgeIntensity,
    EdgeHeight,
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
    tabs: [BoxRc; 7],
    // Tab 0: Scene
    mode_card: BoxRc,
    modes: [BoxRc; 5],
    mode_desc_rc: BoxRc,
    tog_adaptive: BoxRc,
    adaptive_sub_rc: BoxRc,
    extras_card: BoxRc,
    tog_atmosphere: BoxRc,
    opacity_lbl_rc: BoxRc,
    slider_rect: BoxRc,
    // Tab 1: Colors (6-palette gallery)
    pal_card: BoxRc,
    pals: [BoxRc; 6],
    pal_hint_rc: BoxRc,
    // Tab 2: Characters
    joker_card: BoxRc,
    tog_joker: BoxRc,
    joker_desc_rc: BoxRc,
    joker_pack_btn: BoxRc,
    joker_reload_btn: BoxRc,
    dancer_card: BoxRc,
    tog_dancer: BoxRc,
    dancer_desc_rc: BoxRc,
    dancer_kind_btn: BoxRc,
    dancer_side_btn: BoxRc,
    dancer_pack_btn: BoxRc,
    dancer_reload_btn: BoxRc,
    heroes_tip_card: BoxRc,
    // Tab 3: Text & Speech
    lyrics_card: BoxRc,
    tog_lyrics: BoxRc,
    lyrics_desc_rc: BoxRc,
    tog_living_lyrics: BoxRc,
    offset_box: BoxRc,
    offset_minus: BoxRc,
    offset_plus: BoxRc,
    stt_card: BoxRc,
    tog_silero_vad: BoxRc,
    tog_stt: BoxRc,
    stt_desc_rc: BoxRc,
    stt_providers: [BoxRc; 2],
    key_status_rc: BoxRc,
    paste_key_btn: BoxRc,
    clear_key_btn: BoxRc,
    intel_status_rc: BoxRc,
    // Tab 4: Window & Forms
    source_card: BoxRc,
    source_presets: [BoxRc; 3],
    source_box: BoxRc,
    source_prev: BoxRc,
    source_next: BoxRc,
    tog_media: BoxRc,
    tog_media_ctrl: BoxRc,
    spatial_card: BoxRc,
    forms: [BoxRc; 3],
    form_desc_rc: BoxRc,
    tog_dock: BoxRc,
    reset_island_btn: BoxRc,
    edge_lbl_rc: BoxRc,
    edge_presets: [BoxRc; 3],
    edge_int_lbl_rc: BoxRc,
    edge_int_slider: BoxRc,
    edge_h_lbl_rc: BoxRc,
    edge_h_slider: BoxRc,
    win_card: BoxRc,
    tog_mini: BoxRc,
    tog_topmost: BoxRc,
    tog_autohide: BoxRc,
    desk_fps_lbl: BoxRc,
    desk_fps_btns: [BoxRc; 4],
    fs_fps_lbl: BoxRc,
    fs_fps_btns: [BoxRc; 4],
    exit_btn: BoxRc,
    // Tab 5: Hotkeys
    hk_top_card: BoxRc,
    tog_hk_global: BoxRc,
    tog_hk_fs: BoxRc,
    tog_hk_safe: BoxRc,
    hk_list_card: BoxRc,
    hk_rows: [BoxRc; 10],
    hk_reset_btn: BoxRc,
    hk_hint_rc: BoxRc,
    // Tab 6: Updates
    update_card: BoxRc,
    update_ver_rc: BoxRc,
    update_status_rc: BoxRc,
    update_notes_rc: BoxRc,
    update_check_btn: BoxRc,
    update_install_btn: BoxRc,
    update_open_btn: BoxRc,
    update_hint_rc: BoxRc,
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
        let tw = (inner - tab_pad * 2) / 7;
        let tabs = [
            BoxRc { l: tab_bar.l + tab_pad, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 2, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 2, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 3, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 3, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 4, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 4, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 5, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 5, t: tab_bar.t + tab_pad, r: tab_bar.l + tab_pad + tw * 6, b: tab_bar.b - tab_pad },
            BoxRc { l: tab_bar.l + tab_pad + tw * 6, t: tab_bar.t + tab_pad, r: tab_bar.r - tab_pad, b: tab_bar.b - tab_pad },
        ];

        let top = tab_bar.b + s(12);
        let m_inner = inner - s(24);
        let mx = pad + s(12);
        let m5w = (m_inner - gap * 4) / 5;
        let m3w = (m_inner - gap * 2) / 3;
        let hw = (m_inner - gap) / 2;

        // Tab 0: Scene (single clean row of 5 modes + 15s Auto + atmosphere & opacity)
        let mode_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(178) };
        let my1 = mode_card.t + s(34);
        let modes = [
            BoxRc { l: mx, t: my1, r: mx + m5w, b: my1 + s(34) },
            BoxRc { l: mx + m5w + gap, t: my1, r: mx + m5w * 2 + gap, b: my1 + s(34) },
            BoxRc { l: mx + (m5w + gap) * 2, t: my1, r: mx + m5w * 3 + gap * 2, b: my1 + s(34) },
            BoxRc { l: mx + (m5w + gap) * 3, t: my1, r: mx + m5w * 4 + gap * 3, b: my1 + s(34) },
            BoxRc { l: mx + (m5w + gap) * 4, t: my1, r: mx + m_inner, b: my1 + s(34) },
        ];
        let mode_desc_rc = BoxRc { l: mx, t: my1 + s(42), r: mx + m_inner, b: my1 + s(60) };
        let tog_adaptive = BoxRc { l: mx, t: mode_card.t + s(116), r: mx + m_inner, b: mode_card.t + s(144) };
        let adaptive_sub_rc = BoxRc { l: mx, t: tog_adaptive.b + s(2), r: mx + m_inner, b: mode_card.b - s(10) };

        let extras_card = BoxRc { l: pad, t: mode_card.b + s(14), r: pad + inner, b: mode_card.b + s(158) };
        let tog_atmosphere = BoxRc { l: mx, t: extras_card.t + s(34), r: mx + m_inner, b: extras_card.t + s(64) };
        let opacity_lbl_rc = BoxRc { l: mx, t: extras_card.t + s(86), r: mx + m_inner, b: extras_card.t + s(104) };
        let slider_rect = BoxRc { l: mx, t: extras_card.t + s(108), r: mx + m_inner, b: extras_card.t + s(128) };

        // Tab 1: Colors (clean 2x3 gallery for 6 palettes)
        let pal_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(362) };
        let py0 = pal_card.t + s(38);
        let ph = s(96);
        let pgap = s(10);
        let pals = [
            BoxRc { l: mx, t: py0, r: mx + hw, b: py0 + ph },
            BoxRc { l: mx + hw + gap, t: py0, r: mx + m_inner, b: py0 + ph },
            BoxRc { l: mx, t: py0 + ph + pgap, r: mx + hw, b: py0 + ph * 2 + pgap },
            BoxRc { l: mx + hw + gap, t: py0 + ph + pgap, r: mx + m_inner, b: py0 + ph * 2 + pgap },
            BoxRc { l: mx, t: py0 + (ph + pgap) * 2, r: mx + hw, b: py0 + ph * 3 + pgap * 2 },
            BoxRc { l: mx + hw + gap, t: py0 + (ph + pgap) * 2, r: mx + m_inner, b: py0 + ph * 3 + pgap * 2 },
        ];
        let pal_hint_rc = BoxRc { l: pad, t: pal_card.b + s(14), r: pad + inner, b: pal_card.b + s(34) };

        // Tab 2: Characters (with progressive disclosure when enabled)
        let joker_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(128) };
        let tog_joker = BoxRc { l: mx, t: joker_card.t + s(28), r: mx + m_inner, b: joker_card.t + s(54) };
        let joker_desc_rc = BoxRc { l: mx, t: tog_joker.b + s(2), r: mx + m_inner, b: tog_joker.b + s(22) };
        let joker_pack_btn = BoxRc { l: mx, t: joker_desc_rc.b + s(8), r: mx + hw, b: joker_desc_rc.b + s(38) };
        let joker_reload_btn = BoxRc { l: mx + hw + gap, t: joker_desc_rc.b + s(8), r: mx + m_inner, b: joker_desc_rc.b + s(38) };

        let dancer_card = BoxRc { l: pad, t: joker_card.b + s(12), r: pad + inner, b: joker_card.b + s(182) };
        let tog_dancer = BoxRc { l: mx, t: dancer_card.t + s(28), r: mx + m_inner, b: dancer_card.t + s(54) };
        let dancer_desc_rc = BoxRc { l: mx, t: tog_dancer.b + s(2), r: mx + m_inner, b: tog_dancer.b + s(22) };
        let dkw = (m_inner - gap) * 62 / 100;
        let dancer_kind_btn = BoxRc { l: mx, t: dancer_desc_rc.b + s(8), r: mx + dkw, b: dancer_desc_rc.b + s(38) };
        let dancer_side_btn = BoxRc { l: mx + dkw + gap, t: dancer_desc_rc.b + s(8), r: mx + m_inner, b: dancer_desc_rc.b + s(38) };
        let dancer_pack_btn = BoxRc { l: mx, t: dancer_kind_btn.b + s(8), r: mx + hw, b: dancer_kind_btn.b + s(38) };
        let dancer_reload_btn = BoxRc { l: mx + hw + gap, t: dancer_kind_btn.b + s(8), r: mx + m_inner, b: dancer_kind_btn.b + s(38) };

        let heroes_tip_card = BoxRc { l: pad, t: dancer_card.b + s(12), r: pad + inner, b: dancer_card.b + s(96) };

        // Tab 3: Text & Speech (pure lyrics + voice only)
        let lyrics_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(156) };
        let tog_lyrics = BoxRc { l: mx, t: lyrics_card.t + s(28), r: mx + m_inner, b: lyrics_card.t + s(54) };
        let lyrics_desc_rc = BoxRc { l: mx, t: tog_lyrics.b + s(1), r: mx + m_inner, b: tog_lyrics.b + s(19) };
        let tog_living_lyrics = BoxRc { l: mx, t: lyrics_desc_rc.b + s(4), r: mx + m_inner, b: lyrics_desc_rc.b + s(30) };
        let offset_box = BoxRc { l: mx, t: tog_living_lyrics.b + s(6), r: mx + m_inner, b: tog_living_lyrics.b + s(38) };
        let oaw = s(34);
        let offset_minus = BoxRc { l: offset_box.l, t: offset_box.t, r: offset_box.l + oaw, b: offset_box.b };
        let offset_plus = BoxRc { l: offset_box.r - oaw, t: offset_box.t, r: offset_box.r, b: offset_box.b };

        let stt_card = BoxRc { l: pad, t: lyrics_card.b + s(12), r: pad + inner, b: lyrics_card.b + s(266) };
        let tog_silero_vad = BoxRc { l: mx, t: stt_card.t + s(28), r: mx + m_inner, b: stt_card.t + s(54) };
        let tog_stt = BoxRc { l: mx, t: tog_silero_vad.b + s(4), r: mx + m_inner, b: tog_silero_vad.b + s(30) };
        let stt_desc_rc = BoxRc { l: mx, t: tog_stt.b + s(2), r: mx + m_inner, b: tog_stt.b + s(20) };
        let spy = stt_desc_rc.b + s(8);
        let stt_providers = [
            BoxRc { l: mx, t: spy, r: mx + hw, b: spy + s(30) },
            BoxRc { l: mx + hw + gap, t: spy, r: mx + m_inner, b: spy + s(30) },
        ];
        let key_status_rc = BoxRc { l: mx, t: stt_providers[0].b + s(10), r: mx + m_inner, b: stt_providers[0].b + s(38) };
        let kw = (m_inner - gap) * 2 / 3;
        let paste_key_btn = BoxRc { l: mx, t: key_status_rc.b + s(10), r: mx + kw, b: key_status_rc.b + s(42) };
        let clear_key_btn = BoxRc { l: mx + kw + gap, t: key_status_rc.b + s(10), r: mx + m_inner, b: key_status_rc.b + s(42) };
        let intel_status_rc = BoxRc { l: mx, t: paste_key_btn.b + s(6), r: mx + m_inner, b: stt_card.b - s(6) };

        // Tab 4: Window & Forms (Card | DynamicIsland | EdgeAura) + Source Presets
        let source_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(184) };
        let spy_src = source_card.t + s(30);
        let source_presets = [
            BoxRc { l: mx, t: spy_src, r: mx + m3w, b: spy_src + s(30) },
            BoxRc { l: mx + m3w + gap, t: spy_src, r: mx + m3w * 2 + gap, b: spy_src + s(30) },
            BoxRc { l: mx + (m3w + gap) * 2, t: spy_src, r: mx + m_inner, b: spy_src + s(30) },
        ];
        let source_box = BoxRc { l: mx, t: source_presets[0].b + s(8), r: mx + m_inner, b: source_presets[0].b + s(40) };
        let aw = s(34);
        let source_prev = BoxRc { l: source_box.l, t: source_box.t, r: source_box.l + aw, b: source_box.b };
        let source_next = BoxRc { l: source_box.r - aw, t: source_box.t, r: source_box.r, b: source_box.b };
        let tog_media = BoxRc { l: mx, t: source_box.b + s(10), r: mx + m_inner, b: source_box.b + s(38) };
        let tog_media_ctrl = BoxRc { l: mx, t: tog_media.b + s(4), r: mx + m_inner, b: tog_media.b + s(32) };

        let spatial_card = BoxRc { l: pad, t: source_card.b + s(12), r: pad + inner, b: source_card.b + s(274) };
        let fy = spatial_card.t + s(34);
        let forms = [
            BoxRc { l: mx, t: fy, r: mx + m3w, b: fy + s(34) },
            BoxRc { l: mx + m3w + gap, t: fy, r: mx + m3w * 2 + gap, b: fy + s(34) },
            BoxRc { l: mx + (m3w + gap) * 2, t: fy, r: mx + m_inner, b: fy + s(34) },
        ];
        let form_desc_rc = BoxRc { l: mx, t: forms[0].b + s(8), r: mx + m_inner, b: forms[0].b + s(28) };
        // Shared contextual slot for Card (dock toggle) / DynamicIsland (reset btn) / EdgeAura (presets + sliders)
        let tog_dock = BoxRc { l: mx, t: form_desc_rc.b + s(8), r: mx + m_inner, b: form_desc_rc.b + s(42) };
        let reset_island_btn = tog_dock;
        let edge_lbl_rc = BoxRc { l: mx, t: form_desc_rc.b + s(6), r: mx + m_inner, b: form_desc_rc.b + s(24) };
        let epy = edge_lbl_rc.b + s(4);
        let edge_presets = [
            BoxRc { l: mx, t: epy, r: mx + m3w, b: epy + s(30) },
            BoxRc { l: mx + m3w + gap, t: epy, r: mx + m3w * 2 + gap, b: epy + s(30) },
            BoxRc { l: mx + (m3w + gap) * 2, t: epy, r: mx + m_inner, b: epy + s(30) },
        ];
        let edge_int_lbl_rc = BoxRc { l: mx, t: edge_presets[0].b + s(10), r: mx + m_inner, b: edge_presets[0].b + s(28) };
        let edge_int_slider = BoxRc { l: mx, t: edge_int_lbl_rc.b + s(2), r: mx + m_inner, b: edge_int_lbl_rc.b + s(22) };
        let edge_h_lbl_rc = BoxRc { l: mx, t: edge_int_slider.b + s(8), r: mx + m_inner, b: edge_int_slider.b + s(26) };
        let edge_h_slider = BoxRc { l: mx, t: edge_h_lbl_rc.b + s(2), r: mx + m_inner, b: edge_h_lbl_rc.b + s(22) };

        let win_card = BoxRc { l: pad, t: spatial_card.b + s(12), r: pad + inner, b: spatial_card.b + s(196) };
        let wy = win_card.t + s(26);
        let tog_mini = BoxRc { l: mx, t: wy, r: mx + m_inner, b: wy + s(26) };
        let tog_topmost = BoxRc { l: mx, t: wy + s(28), r: mx + m_inner, b: wy + s(54) };
        let tog_autohide = BoxRc { l: mx, t: wy + s(56), r: mx + m_inner, b: wy + s(82) };
        let fbw = s(52);
        let fgap = s(4);
        let f_tot = fbw * 4 + fgap * 3;
        let fx0 = mx + m_inner - f_tot;
        let dfy = wy + s(88);
        let desk_fps_lbl = BoxRc { l: mx, t: dfy, r: fx0 - s(8), b: dfy + s(26) };
        let desk_fps_btns = std::array::from_fn(|i| {
            let bl = fx0 + i as i32 * (fbw + fgap);
            BoxRc { l: bl, t: dfy, r: bl + fbw, b: dfy + s(26) }
        });
        let ffy = wy + s(120);
        let fs_fps_lbl = BoxRc { l: mx, t: ffy, r: fx0 - s(8), b: ffy + s(26) };
        let fs_fps_btns = std::array::from_fn(|i| {
            let bl = fx0 + i as i32 * (fbw + fgap);
            BoxRc { l: bl, t: ffy, r: bl + fbw, b: ffy + s(26) }
        });

        let exit_btn = BoxRc { l: pad, t: h - pad - s(36), r: pad + inner, b: h - pad };

        // Tab 5: Hotkeys (smart global bindings)
        let hk_top_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(128) };
        let tog_hk_global = BoxRc { l: mx, t: hk_top_card.t + s(28), r: mx + m_inner, b: hk_top_card.t + s(56) };
        let tog_hk_fs = BoxRc { l: mx, t: tog_hk_global.b + s(4), r: mx + m_inner, b: tog_hk_global.b + s(32) };
        let tog_hk_safe = BoxRc { l: mx, t: tog_hk_fs.b + s(4), r: mx + m_inner, b: tog_hk_fs.b + s(32) };

        let hk_list_card = BoxRc { l: pad, t: hk_top_card.b + s(12), r: pad + inner, b: hk_top_card.b + s(350) };
        let hk_y0 = hk_list_card.t + s(28);
        let hk_rh = s(26);
        let hk_rgap = s(4);
        let hk_rows = std::array::from_fn(|i| {
            let rt = hk_y0 + i as i32 * (hk_rh + hk_rgap);
            BoxRc { l: mx, t: rt, r: mx + m_inner, b: rt + hk_rh }
        });
        let hk_reset_btn = BoxRc { l: pad, t: hk_list_card.b + s(12), r: pad + inner, b: hk_list_card.b + s(46) };
        let hk_hint_rc = BoxRc { l: pad, t: hk_reset_btn.b + s(6), r: pad + inner, b: hk_reset_btn.b + s(30) };

        // Tab 6: Updates from GitHub Releases
        let update_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(248) };
        let update_ver_rc = BoxRc { l: mx, t: update_card.t + s(36), r: mx + m_inner, b: update_card.t + s(64) };
        let update_status_rc = BoxRc { l: mx, t: update_ver_rc.b + s(4), r: mx + m_inner, b: update_ver_rc.b + s(28) };
        let update_notes_rc = BoxRc { l: mx, t: update_status_rc.b + s(6), r: mx + m_inner, b: update_status_rc.b + s(54) };
        let update_check_btn = BoxRc { l: mx, t: update_notes_rc.b + s(12), r: mx + hw, b: update_notes_rc.b + s(48) };
        let update_install_btn = BoxRc { l: mx + hw + gap, t: update_notes_rc.b + s(12), r: mx + m_inner, b: update_notes_rc.b + s(48) };
        let update_open_btn = BoxRc { l: mx, t: update_check_btn.b + s(10), r: mx + m_inner, b: update_check_btn.b + s(44) };
        let update_hint_rc = BoxRc { l: pad, t: update_card.b + s(14), r: pad + inner, b: update_card.b + s(38) };

        Self {
            pad,
            header_h,
            close_btn,
            tab_bar,
            tabs,
            mode_card,
            modes,
            mode_desc_rc,
            tog_adaptive,
            adaptive_sub_rc,
            extras_card,
            tog_atmosphere,
            opacity_lbl_rc,
            slider_rect,
            pal_card,
            pals,
            pal_hint_rc,
            joker_card,
            tog_joker,
            joker_desc_rc,
            joker_pack_btn,
            joker_reload_btn,
            dancer_card,
            tog_dancer,
            dancer_desc_rc,
            dancer_kind_btn,
            dancer_side_btn,
            dancer_pack_btn,
            dancer_reload_btn,
            heroes_tip_card,
            lyrics_card,
            tog_lyrics,
            lyrics_desc_rc,
            tog_living_lyrics,
            offset_box,
            offset_minus,
            offset_plus,
            stt_card,
            tog_silero_vad,
            tog_stt,
            stt_desc_rc,
            stt_providers,
            key_status_rc,
            paste_key_btn,
            clear_key_btn,
            intel_status_rc,
            source_card,
            source_presets,
            source_box,
            source_prev,
            source_next,
            tog_media,
            tog_media_ctrl,
            spatial_card,
            forms,
            form_desc_rc,
            tog_dock,
            reset_island_btn,
            edge_lbl_rc,
            edge_presets,
            edge_int_lbl_rc,
            edge_int_slider,
            edge_h_lbl_rc,
            edge_h_slider,
            win_card,
            tog_mini,
            tog_topmost,
            tog_autohide,
            desk_fps_lbl,
            desk_fps_btns,
            fs_fps_lbl,
            fs_fps_btns,
            exit_btn,
            hk_top_card,
            tog_hk_global,
            tog_hk_fs,
            tog_hk_safe,
            hk_list_card,
            hk_rows,
            hk_reset_btn,
            hk_hint_rc,
            update_card,
            update_ver_rc,
            update_status_rc,
            update_notes_rc,
            update_check_btn,
            update_install_btn,
            update_open_btn,
            update_hint_rc,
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
    font_mono: HFONT,
    active_tab: usize,
    tab_anim: f32,
    hover: HoverTarget,
    tog_anim: [f32; 22],
    drag: DragTarget,
    last_cover_rgb: CustomColors,
    last_update_rev: u64,
    capturing_hk: i32,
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
            font_mono: ptr::null_mut(),
            active_tab: 0,
            tab_anim: 0.0,
            hover: HoverTarget::None,
            tog_anim: [
                1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0,
                1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0,
            ],
            drag: DragTarget::None,
            last_cover_rgb: CustomColors {
                stop_a: (124, 58, 237),
                stop_b: (56, 189, 248),
                stop_c: (52, 211, 153),
            },
            last_update_rev: 0,
            capturing_hk: -1,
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

fn update_drag(lay: &TabLayout, x: i32, _y: i32, persist: bool) {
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
        DragTarget::EdgeIntensity => {
            let t = ((x - lay.edge_int_slider.l) as f32 / lay.edge_int_slider.w() as f32).clamp(0.0, 1.0);
            let pct = (20.0 + t * 140.0).round() as u8;
            ui::set_edge_intensity_pct(pct, persist);
            cur.dirty = true;
            set_st(cur);
        }
        DragTarget::EdgeHeight => {
            let t = ((x - lay.edge_h_slider.l) as f32 / lay.edge_h_slider.w() as f32).clamp(0.0, 1.0);
            let px = (12.0 + t * 44.0).round() as u8;
            ui::set_edge_height_px(px, persist);
            cur.dirty = true;
            set_st(cur);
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

        match cur.active_tab {
            0 => {
                // Unified mode selector + simple 15s Auto timer
                fill_round(buf, uw, uh, lay.mode_card, CARD_BG, BORDER, sc(12));
                for (i, &m) in mode_vals.iter().enumerate() {
                    let on = !settings.adaptive_mood && settings.mode == m;
                    let hov = cur.hover == HoverTarget::Mode(i);
                    let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.modes[i], fill, bcol, sc(8));
                }
                let mdiv_y = lay.mode_card.t + scale(106, cur.dpi);
                for x in lay.tog_adaptive.l..=lay.tog_adaptive.r {
                    blend_px(buf, uw, uh, x, mdiv_y, BORDER, 0.72);
                }
                draw_toggle_anim(buf, uw, uh, lay.tog_adaptive, cur.tog_anim[14], cur.dpi);

                // Atmosphere & Opacity card
                fill_round(buf, uw, uh, lay.extras_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_atmosphere, cur.tog_anim[13], cur.dpi);
                let div_y = lay.extras_card.t + scale(76, cur.dpi);
                for x in lay.tog_atmosphere.l..=lay.tog_atmosphere.r {
                    blend_px(buf, uw, uh, x, div_y, BORDER, 0.72);
                }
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
            }
            1 => {
                // Clean 6-palette visual gallery
                fill_round(buf, uw, uh, lay.pal_card, CARD_BG, BORDER, sc(12));
                let cov_cols = ui::current_cover_colors();
                for (i, &p) in pal_vals.iter().enumerate() {
                    let on = settings.palette == p;
                    let hov = cur.hover == HoverTarget::Palette(i);
                    let card = lay.pals[i];
                    let fill = if on || hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else if hov { BORDER_STRONG } else { BORDER };
                    fill_round(buf, uw, uh, card, fill, bcol, sc(10));
                    if on {
                        let dot_x = (card.r - scale(14, cur.dpi)) as f32;
                        let dot_y = (card.t + scale(22, cur.dpi)) as f32;
                        fill_circle(buf, uw, uh, (dot_x, dot_y), sc(4), ACCENT, ACCENT);
                    }
                    let strip = BoxRc {
                        l: card.l + scale(12, cur.dpi),
                        t: card.t + scale(62, cur.dpi),
                        r: card.r - scale(12, cur.dpi),
                        b: card.t + scale(82, cur.dpi),
                    };
                    fill_gradient_bar(buf, uw, uh, strip, p, cov_cols, sc(6));
                }
            }
            2 => {
                // Characters tab (progressive disclosure: pack buttons only when enabled)
                fill_round(buf, uw, uh, lay.joker_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_joker, cur.tog_anim[6], cur.dpi);
                if settings.joker_mode {
                    let jp_hov = cur.hover == HoverTarget::JokerPackBtn;
                    fill_round(buf, uw, uh, lay.joker_pack_btn, if jp_hov { PILL_HOVER } else { PILL_BG }, if jp_hov { ACCENT } else { BORDER }, sc(8));
                    let jr_hov = cur.hover == HoverTarget::JokerReloadBtn;
                    fill_round(buf, uw, uh, lay.joker_reload_btn, if jr_hov { PILL_HOVER } else { PILL_BG }, if jr_hov { ACCENT } else { BORDER }, sc(8));
                }

                fill_round(buf, uw, uh, lay.dancer_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_dancer, cur.tog_anim[9], cur.dpi);
                if settings.dancer_mode {
                    let dk_hov = cur.hover == HoverTarget::DancerKindBtn;
                    fill_round(buf, uw, uh, lay.dancer_kind_btn, if dk_hov { PILL_HOVER } else { PILL_BG }, if dk_hov { ACCENT } else { BORDER }, sc(8));
                    let ds_hov = cur.hover == HoverTarget::DancerSideBtn;
                    fill_round(buf, uw, uh, lay.dancer_side_btn, if ds_hov { PILL_HOVER } else { PILL_BG }, if ds_hov { ACCENT } else { BORDER }, sc(8));
                    let dp_hov = cur.hover == HoverTarget::DancerPackBtn;
                    fill_round(buf, uw, uh, lay.dancer_pack_btn, if dp_hov { PILL_HOVER } else { PILL_BG }, if dp_hov { ACCENT } else { BORDER }, sc(8));
                    let dr_hov = cur.hover == HoverTarget::DancerReloadBtn;
                    fill_round(buf, uw, uh, lay.dancer_reload_btn, if dr_hov { PILL_HOVER } else { PILL_BG }, if dr_hov { ACCENT } else { BORDER }, sc(8));
                }

                fill_round(buf, uw, uh, lay.heroes_tip_card, CARD_BG, BORDER, sc(12));
            }
            3 => {
                // Lyrics card
                fill_round(buf, uw, uh, lay.lyrics_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_lyrics, cur.tog_anim[4], cur.dpi);
                if settings.show_lyrics {
                    draw_toggle_anim(buf, uw, uh, lay.tog_living_lyrics, cur.tog_anim[15], cur.dpi);
                    let ohov = cur.hover == HoverTarget::OffsetBox;
                    fill_round(buf, uw, uh, lay.offset_box, if ohov { PILL_HOVER } else { PILL_BG }, if ohov { ACCENT } else { BORDER }, sc(8));
                }

                // Speech & STT card
                fill_round(buf, uw, uh, lay.stt_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_silero_vad, cur.tog_anim[7], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_stt, cur.tog_anim[5], cur.dpi);
                if settings.show_stt {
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
                    fill_round(buf, uw, uh, lay.clear_key_btn, if chov { EXIT_BG_HOVER } else { EXIT_BG }, EXIT_BORDER, sc(8));
                }
            }
            4 => {
                // Source card + filter presets
                fill_round(buf, uw, uh, lay.source_card, CARD_BG, BORDER, sc(12));
                let filters = [SourceFilter::Auto, SourceFilter::MusicOnly, SourceFilter::VideoOnly];
                for (i, &sf) in filters.iter().enumerate() {
                    let on = settings.source_filter == sf;
                    let hov = cur.hover == HoverTarget::SourcePreset(i);
                    let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.source_presets[i], fill, bcol, sc(8));
                }
                let sh = cur.hover == HoverTarget::SourceBox;
                fill_round(buf, uw, uh, lay.source_box, if sh { PILL_HOVER } else { PILL_BG }, BORDER, sc(8));
                draw_toggle_anim(buf, uw, uh, lay.tog_media, cur.tog_anim[0], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_media_ctrl, cur.tog_anim[12], cur.dpi);

                // Window form card (Card | DynamicIsland | EdgeAura)
                fill_round(buf, uw, uh, lay.spatial_card, CARD_BG, BORDER, sc(12));
                for (i, &fm) in form_vals.iter().enumerate() {
                    let on = settings.window_form == fm;
                    let hov = cur.hover == HoverTarget::Form(i);
                    let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.forms[i], fill, bcol, sc(8));
                }
                match settings.window_form {
                    WindowForm::Card => {
                        draw_toggle_anim(buf, uw, uh, lay.tog_dock, cur.tog_anim[18], cur.dpi);
                    }
                    WindowForm::DynamicIsland => {
                        let rh = cur.hover == HoverTarget::ResetIslandBtn;
                        fill_round(buf, uw, uh, lay.reset_island_btn, if rh { PILL_HOVER } else { PILL_BG }, if rh { ACCENT } else { BORDER }, sc(8));
                    }
                    WindowForm::EdgeAura => {
                        let presets = [
                            EdgeLayoutPreset::Center,
                            EdgeLayoutPreset::Left,
                            EdgeLayoutPreset::Right,
                        ];
                        for (i, &ep) in presets.iter().enumerate() {
                            let on = settings.edge_layout == ep;
                            let hov = cur.hover == HoverTarget::EdgePreset(i);
                            let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                            let bcol = if on { ACCENT } else { BORDER };
                            fill_round(buf, uw, uh, lay.edge_presets[i], fill, bcol, sc(8));
                        }
                        let th = scale(6, cur.dpi);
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
                            let track = BoxRc { l: rc.l, t: cy - th / 2, r: rc.r, b: cy + th / 2 };
                            let kx = track.l as f32 + frac * track.w() as f32;
                            fill_round(buf, uw, uh, track, PILL_BG, BORDER, th as f32 * 0.5);
                            let fill_tr = BoxRc { l: track.l, t: track.t, r: kx.round() as i32, b: track.b };
                            if fill_tr.r > fill_tr.l + 2 {
                                fill_round(buf, uw, uh, fill_tr, ACCENT, ACCENT, th as f32 * 0.5);
                            }
                            let kr = if active { sc(9) } else { sc(7) };
                            fill_circle(buf, uw, uh, (kx, cy as f32), kr, TEXT_PRI, ACCENT);
                        }
                    }
                }

                // Window behavior card (3 toggles + desktop & fullscreen FPS caps)
                fill_round(buf, uw, uh, lay.win_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_mini, cur.tog_anim[1], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_topmost, cur.tog_anim[2], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_autohide, cur.tog_anim[11], cur.dpi);
                for (i, &cap) in FpsCap::ALL.iter().enumerate() {
                    let on_d = settings.desktop_fps_cap == cap;
                    let hov_d = cur.hover == HoverTarget::DeskFps(i);
                    let fill_d = if on_d { ACCENT } else if hov_d { PILL_HOVER } else { PILL_BG };
                    let bord_d = if on_d { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.desk_fps_btns[i], fill_d, bord_d, sc(6));

                    let on_f = settings.fs_fps_cap == cap;
                    let hov_f = cur.hover == HoverTarget::FsFps(i);
                    let fill_f = if on_f { ACCENT } else if hov_f { PILL_HOVER } else { PILL_BG };
                    let bord_f = if on_f { ACCENT } else { BORDER };
                    fill_round(buf, uw, uh, lay.fs_fps_btns[i], fill_f, bord_f, sc(6));
                }

                let ehov = cur.hover == HoverTarget::ExitBtn;
                fill_round(buf, uw, uh, lay.exit_btn, if ehov { EXIT_BG_HOVER } else { EXIT_BG }, EXIT_BORDER, sc(8));
            }
            5 => {
                // Hotkeys tab
                fill_round(buf, uw, uh, lay.hk_top_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_global, cur.tog_anim[19], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_fs, cur.tog_anim[20], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_safe, cur.tog_anim[21], cur.dpi);

                fill_round(buf, uw, uh, lay.hk_list_card, CARD_BG, BORDER, sc(12));
                for (i, &rc) in lay.hk_rows.iter().enumerate() {
                    let cap = cur.capturing_hk == i as i32;
                    let hov = cur.hover == HoverTarget::HotkeyRow(i);
                    let action = HotkeyAction::ALL[i];
                    let st_reg = ui::hotkey_status(action);
                    let (rfill, rbord) = if cap {
                        (ACCENT, ACCENT)
                    } else if hov {
                        (PILL_HOVER, BORDER_STRONG)
                    } else if matches!(st_reg, RegStatus::Conflict | RegStatus::UnsafeBlocked) {
                        (EXIT_BG, EXIT_BORDER)
                    } else {
                        (PILL_BG, BORDER)
                    };
                    let pill = BoxRc {
                        l: rc.r - scale(152, cur.dpi),
                        t: rc.t + scale(1, cur.dpi),
                        r: rc.r,
                        b: rc.b - scale(1, cur.dpi),
                    };
                    fill_round(buf, uw, uh, pill, rfill, rbord, sc(6));
                }
                let rhov = cur.hover == HoverTarget::HotkeyResetBtn;
                fill_round(buf, uw, uh, lay.hk_reset_btn, if rhov { PILL_HOVER } else { PILL_BG }, if rhov { ACCENT } else { BORDER }, sc(8));
            }
            _ => {
                // Updates tab
                let snap = updater::snapshot();
                let ready = matches!(snap.status, UpdateStatus::Available { .. });
                fill_round(buf, uw, uh, lay.update_card, CARD_BG, BORDER, sc(12));
                let chov = cur.hover == HoverTarget::UpdateCheckBtn;
                fill_round(
                    buf,
                    uw,
                    uh,
                    lay.update_check_btn,
                    if chov { PILL_HOVER } else { PILL_BG },
                    if chov { ACCENT } else { BORDER },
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
            }
        }

        // Crisp outer 16px monochrome border
        let wr = sc(16).min((w.min(h) as f32) * 0.45);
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

        // ClearType text
        SetBkMode(surf.dc, TRANSPARENT as i32);
        draw_text(
            surf.dc,
            cur.font_title,
            "PulseScope",
            RECT { left: lay.pad, top: scale(8, cur.dpi), right: lay.pad + scale(92, cur.dpi), bottom: lay.header_h },
            TEXT_PRI,
            DT_LEFT,
        );
        draw_text(
            surf.dc,
            cur.font_mono,
            concat!("v", env!("CARGO_PKG_VERSION")),
            RECT { left: lay.pad + scale(86, cur.dpi), top: scale(10, cur.dpi), right: lay.close_btn.l - 8, bottom: lay.header_h },
            TEXT_MUTED,
            DT_LEFT,
        );
        draw_text(surf.dc, cur.font_semi, "×", lay.close_btn.to_rect(), TEXT_PRI, DT_CENTER);

        let tab_names = ["Сцена", "Цвет", "Герои", "Текст", "Окно", "Клавиши", "Обнов."];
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
                draw_text(surf.dc, cur.font_small, "Режим", RECT { left: lay.mode_card.l + scale(12, cur.dpi), top: lay.mode_card.t + scale(8, cur.dpi), right: lay.mode_card.r - scale(12, cur.dpi), bottom: lay.mode_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                for (i, &m) in mode_vals.iter().enumerate() {
                    let on = !settings.adaptive_mood && settings.mode == m;
                    draw_text(surf.dc, if on { cur.font_semi } else { cur.font_reg }, m.label(), lay.modes[i].to_rect(), if on { TEXT_DARK } else { TEXT_PRI }, DT_CENTER);
                }
                draw_text(surf.dc, cur.font_small, settings.mode.desc(), lay.mode_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Авто (смена каждые 15 с)", RECT { left: lay.tog_adaptive.l, top: lay.tog_adaptive.t, right: lay.tog_adaptive.r - scale(48, cur.dpi), bottom: lay.tog_adaptive.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let ad_status = ui::auto_status_label();
                draw_text(surf.dc, cur.font_mono, &ad_status, lay.adaptive_sub_rc.to_rect(), if settings.adaptive_mood { TEXT_PRI } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "Атмосфера и прозрачность", RECT { left: lay.extras_card.l + scale(12, cur.dpi), top: lay.extras_card.t + scale(8, cur.dpi), right: lay.extras_card.r - scale(12, cur.dpi), bottom: lay.extras_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Атмосфера и микропогода", RECT { left: lay.tog_atmosphere.l, top: lay.tog_atmosphere.t, right: lay.tog_atmosphere.r - scale(48, cur.dpi), bottom: lay.tog_atmosphere.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Прозрачность", RECT { left: lay.opacity_lbl_rc.l, top: lay.opacity_lbl_rc.t, right: lay.opacity_lbl_rc.r - scale(56, cur.dpi), bottom: lay.opacity_lbl_rc.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_mono, &format!("{}%", settings.opacity_pct), RECT { left: lay.opacity_lbl_rc.r - scale(56, cur.dpi), top: lay.opacity_lbl_rc.t, right: lay.opacity_lbl_rc.r, bottom: lay.opacity_lbl_rc.b }, TEXT_PRI, DT_RIGHT);
            }
            1 => {
                draw_text(surf.dc, cur.font_small, "Цветовая палитра", RECT { left: lay.pal_card.l + scale(12, cur.dpi), top: lay.pal_card.t + scale(8, cur.dpi), right: lay.pal_card.r - scale(12, cur.dpi), bottom: lay.pal_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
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
                            top: c.t + scale(12, cur.dpi),
                            right: c.r - scale(26, cur.dpi),
                            bottom: c.t + scale(32, cur.dpi),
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
                            top: c.t + scale(34, cur.dpi),
                            right: c.r - scale(12, cur.dpi),
                            bottom: c.t + scale(52, cur.dpi),
                        },
                        TEXT_MUTED,
                        DT_LEFT | DT_END_ELLIPSIS,
                    );
                }
                draw_text(surf.dc, cur.font_small, "При смене трека палитра «Обложка» обновляется плавно", lay.pal_hint_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
            2 => {
                draw_text(surf.dc, cur.font_small, "Джокер", RECT { left: lay.joker_card.l + scale(12, cur.dpi), top: lay.joker_card.t + scale(7, cur.dpi), right: lay.joker_card.r - scale(12, cur.dpi), bottom: lay.joker_card.t + scale(25, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Показать Джокера", RECT { left: lay.tog_joker.l, top: lay.tog_joker.t, right: lay.tog_joker.r - scale(48, cur.dpi), bottom: lay.tog_joker.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Танцует в такт, ловит дроп, можно таскать и кидать", lay.joker_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                if settings.joker_mode {
                    draw_text(surf.dc, cur.font_small, "Папка мем-пака", lay.joker_pack_btn.to_rect(), TEXT_PRI, DT_CENTER);
                    let pack_cnt = ui::joker_pack_count();
                    let reload_lbl = if pack_cnt == 0 {
                        "Обновить пак".to_string()
                    } else {
                        format!("Обновить ({pack_cnt}/5)")
                    };
                    draw_text(surf.dc, cur.font_small, &reload_lbl, lay.joker_reload_btn.to_rect(), TEXT_PRI, DT_CENTER);
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите, чтобы настроить свой мем-пак", RECT { left: lay.joker_pack_btn.l, top: lay.joker_pack_btn.t, right: lay.joker_reload_btn.r, bottom: lay.joker_pack_btn.b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_small, "Танцор в углу", RECT { left: lay.dancer_card.l + scale(12, cur.dpi), top: lay.dancer_card.t + scale(7, cur.dpi), right: lay.dancer_card.r - scale(12, cur.dpi), bottom: lay.dancer_card.t + scale(25, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Показать Танцора", RECT { left: lay.tog_dancer.l, top: lay.tog_dancer.t, right: lay.tog_dancer.r - scale(48, cur.dpi), bottom: lay.tog_dancer.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Синхронизация с битом и упругий отскок от Джокера", lay.dancer_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                if settings.dancer_mode {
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
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите, чтобы выбрать персонажа и пак GIF/WebP", RECT { left: lay.dancer_kind_btn.l, top: lay.dancer_kind_btn.t, right: lay.dancer_side_btn.r, bottom: lay.dancer_kind_btn.b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_small, "Подсказка", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(8, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(26, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Тяните мышкой Джокера или Танцора прямо в виджете.", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(32, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(52, cur.dpi) }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Быстрый бросок Джокера запускает рикошет и столкновения.", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(54, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(74, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
            }
            3 => {
                draw_text(surf.dc, cur.font_small, "Тексты песен (LRCLIB · без ключа)", RECT { left: lay.lyrics_card.l + scale(12, cur.dpi), top: lay.lyrics_card.t + scale(7, cur.dpi), right: lay.lyrics_card.r - scale(12, cur.dpi), bottom: lay.lyrics_card.t + scale(25, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Текст треков (синхронно)", RECT { left: lay.tog_lyrics.l, top: lay.tog_lyrics.t, right: lay.tog_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_lyrics.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Автопоиск текста песни без API-ключа", lay.lyrics_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                if settings.show_lyrics {
                    draw_text(surf.dc, cur.font_small, "Живая типографика и цветок в проигрыше", RECT { left: lay.tog_living_lyrics.l, top: lay.tog_living_lyrics.t, right: lay.tog_living_lyrics.r - scale(48, cur.dpi), bottom: lay.tog_living_lyrics.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                    draw_text(surf.dc, cur.font_semi, "‹", lay.offset_minus.to_rect(), TEXT_MUTED, DT_CENTER);
                    draw_text(surf.dc, cur.font_semi, "›", lay.offset_plus.to_rect(), TEXT_MUTED, DT_CENTER);
                    let off_label = if settings.lyrics_offset_ms == 0 {
                        "Сдвиг: 0.0 с".to_string()
                    } else {
                        format!("Сдвиг: {:+.1} с (клик — сброс)", settings.lyrics_offset_ms as f32 / 1000.0)
                    };
                    draw_text(surf.dc, cur.font_mono, &off_label, RECT { left: lay.offset_minus.r, top: lay.offset_box.t, right: lay.offset_plus.l, bottom: lay.offset_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите для настроек живых слов и сдвига", RECT { left: lay.tog_living_lyrics.l, top: lay.tog_living_lyrics.t, right: lay.tog_living_lyrics.r, bottom: lay.tog_living_lyrics.b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_small, "Речь и субтитры", RECT { left: lay.stt_card.l + scale(12, cur.dpi), top: lay.stt_card.t + scale(7, cur.dpi), right: lay.stt_card.r - scale(12, cur.dpi), bottom: lay.stt_card.t + scale(25, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Умное отличие речи от музыки (VAD)", RECT { left: lay.tog_silero_vad.l, top: lay.tog_silero_vad.t, right: lay.tog_silero_vad.r - scale(48, cur.dpi), bottom: lay.tog_silero_vad.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Субтитры речи (STT)", RECT { left: lay.tog_stt.l, top: lay.tog_stt.t, right: lay.tog_stt.r - scale(48, cur.dpi), bottom: lay.tog_stt.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Живая расшифровка голоса через Groq или Gemini", lay.stt_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                if settings.show_stt {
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
                    draw_text(surf.dc, cur.font_semi, "Очистить", lay.clear_key_btn.to_rect(), EXIT_TEXT, DT_CENTER);
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите STT, чтобы выбрать провайдера и ключ", RECT { left: lay.stt_providers[0].l, top: lay.stt_providers[0].t, right: lay.stt_providers[1].r, bottom: lay.stt_providers[0].b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }
                let hint = ui::intel_status_label();
                draw_text(surf.dc, cur.font_small, &hint, lay.intel_status_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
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
                        if on { TEXT_DARK } else { TEXT_PRI },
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
                draw_text(surf.dc, cur.font_semi, "‹", lay.source_prev.to_rect(), TEXT_MUTED, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, "›", lay.source_next.to_rect(), TEXT_MUTED, DT_CENTER);
                draw_text(surf.dc, cur.font_reg, src_text, RECT { left: lay.source_prev.r, top: lay.source_box.t, right: lay.source_next.l, bottom: lay.source_box.b }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Показывать название трека", RECT { left: lay.tog_media.l, top: lay.tog_media.t, right: lay.tog_media.r - scale(48, cur.dpi), bottom: lay.tog_media.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Кнопки плеера при наведении", RECT { left: lay.tog_media_ctrl.l, top: lay.tog_media_ctrl.t, right: lay.tog_media_ctrl.r - scale(48, cur.dpi), bottom: lay.tog_media_ctrl.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);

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
                                if on { TEXT_DARK } else { TEXT_PRI },
                                DT_CENTER,
                            );
                        }
                        let int_lbl = format!("Интенсивность градиента: {}%", settings.edge_intensity_pct);
                        draw_text(surf.dc, cur.font_small, &int_lbl, lay.edge_int_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
                        let h_lbl = format!("Высота кромки: {} px", settings.edge_height_px);
                        draw_text(surf.dc, cur.font_small, &h_lbl, lay.edge_h_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
                    }
                }

                draw_text(surf.dc, cur.font_small, "Поведение окна", RECT { left: lay.win_card.l + scale(12, cur.dpi), top: lay.win_card.t + scale(8, cur.dpi), right: lay.win_card.r - scale(12, cur.dpi), bottom: lay.win_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Мини-режим (фикс. размер)", RECT { left: lay.tog_mini.l, top: lay.tog_mini.t, right: lay.tog_mini.r - scale(48, cur.dpi), bottom: lay.tog_mini.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Поверх всех окон", RECT { left: lay.tog_topmost.l, top: lay.tog_topmost.t, right: lay.tog_topmost.r - scale(48, cur.dpi), bottom: lay.tog_topmost.b }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Скрывать в полноэкранных играх", RECT { left: lay.tog_autohide.l, top: lay.tog_autohide.t, right: lay.tog_autohide.r - scale(48, cur.dpi), bottom: lay.tog_autohide.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "FPS на рабочем столе", lay.desk_fps_lbl.to_rect(), TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "FPS в полноэкранном (фон)", lay.fs_fps_lbl.to_rect(), TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                for (i, &cap) in FpsCap::ALL.iter().enumerate() {
                    let on_d = settings.desktop_fps_cap == cap;
                    draw_text(
                        surf.dc,
                        if on_d { cur.font_semi } else { cur.font_reg },
                        cap.label(),
                        lay.desk_fps_btns[i].to_rect(),
                        if on_d { TEXT_DARK } else { TEXT_PRI },
                        DT_CENTER,
                    );
                    let on_f = settings.fs_fps_cap == cap;
                    draw_text(
                        surf.dc,
                        if on_f { cur.font_semi } else { cur.font_reg },
                        cap.label(),
                        lay.fs_fps_btns[i].to_rect(),
                        if on_f { TEXT_DARK } else { TEXT_PRI },
                        DT_CENTER,
                    );
                }

                draw_text(surf.dc, cur.font_semi, "Выход из PulseScope", lay.exit_btn.to_rect(), EXIT_TEXT, DT_CENTER);
            }
            5 => {
                draw_text(surf.dc, cur.font_small, "Умные глобальные клавиши", RECT { left: lay.hk_top_card.l + scale(12, cur.dpi), top: lay.hk_top_card.t + scale(8, cur.dpi), right: lay.hk_top_card.r - scale(12, cur.dpi), bottom: lay.hk_top_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Включить глобальные горячие клавиши", RECT { left: lay.tog_hk_global.l, top: lay.tog_hk_global.t, right: lay.tog_hk_global.r - scale(48, cur.dpi), bottom: lay.tog_hk_global.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Отключать в полноэкранных играх", RECT { left: lay.tog_hk_fs.l, top: lay.tog_hk_fs.t, right: lay.tog_hk_fs.r - scale(48, cur.dpi), bottom: lay.tog_hk_fs.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Только с Ctrl / Alt / Win (не мешать вводу)", RECT { left: lay.tog_hk_safe.l, top: lay.tog_hk_safe.t, right: lay.tog_hk_safe.r - scale(48, cur.dpi), bottom: lay.tog_hk_safe.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "Сочетания клавиш", RECT { left: lay.hk_list_card.l + scale(12, cur.dpi), top: lay.hk_list_card.t + scale(8, cur.dpi), right: lay.hk_list_card.r - scale(12, cur.dpi), bottom: lay.hk_list_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                for (i, &rc) in lay.hk_rows.iter().enumerate() {
                    let action = HotkeyAction::ALL[i];
                    let cap = cur.capturing_hk == i as i32;
                    let bind = settings.hotkeys.bind(action);
                    let st_reg = ui::hotkey_status(action);
                    let pill_rc = RECT {
                        left: rc.r - scale(152, cur.dpi),
                        top: rc.t,
                        right: rc.r,
                        bottom: rc.b,
                    };
                    draw_text(surf.dc, cur.font_small, action.label(), RECT { left: rc.l, top: rc.t, right: pill_rc.left - scale(8, cur.dpi), bottom: rc.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                    let (combo_txt, combo_col) = if cap {
                        ("Клавиша / мышь…".to_string(), TEXT_DARK)
                    } else {
                        match st_reg {
                            RegStatus::Conflict => (format!("{} · занято", bind.format_label()), EXIT_TEXT),
                            RegStatus::UnsafeBlocked => ("нужен Ctrl/Alt/Win".to_string(), EXIT_TEXT),
                            RegStatus::Disabled if bind.is_bound() => (bind.format_label(), TEXT_MUTED),
                            RegStatus::Unbound => ("Выкл".to_string(), TEXT_MUTED),
                            _ => (bind.format_label(), TEXT_PRI),
                        }
                    };
                    draw_text(surf.dc, cur.font_mono, &combo_txt, pill_rc, combo_col, DT_CENTER | DT_END_ELLIPSIS);
                }
                draw_text(surf.dc, cur.font_small, "Сбросить клавиши по умолчанию", lay.hk_reset_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_small, "Клавиша / мышь (ПКМ, СКМ, 4, 5) · Esc — отмена · Del — выкл", lay.hk_hint_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
            _ => {
                let snap = updater::snapshot();
                draw_text(surf.dc, cur.font_small, "Обновления GitHub (Oleglog/pulsescope)", RECT { left: lay.update_card.l + scale(12, cur.dpi), top: lay.update_card.t + scale(8, cur.dpi), right: lay.update_card.r - scale(12, cur.dpi), bottom: lay.update_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_mono, &format!("Текущая версия: v{}", snap.current), lay.update_ver_rc.to_rect(), TEXT_PRI, DT_LEFT);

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
                    draw_text(surf.dc, cur.font_small, &notes_line, lay.update_notes_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }
                draw_text(surf.dc, cur.font_semi, "Проверить", lay.update_check_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_semi, &install_lbl, lay.update_install_btn.to_rect(), install_fg, DT_CENTER | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Открыть страницу релизов GitHub", lay.update_open_btn.to_rect(), TEXT_PRI, DT_CENTER);
                draw_text(surf.dc, cur.font_small, "Перед заменой проверяется SHA256 и создаётся копия .bak", lay.update_hint_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
            }
        }

        // Smooth premultiplied alpha mask for silky-smooth rounded corners
        apply_rounded_alpha_premul(buf, uw, uh, sc(16));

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
    if updater::take_exit_request() {
        ui::request_exit();
        return;
    }

    let mut cur = st();
    if cur.hwnd.is_null() || !cur.visible {
        return;
    }

    let (settings, _) = ui::current_settings_and_sources();
    let k = 1.0 - (-18.0 * dt).exp();
    let mut needs_paint = cur.dirty;

    // Live-refresh the Cover palette card even when the settings window is unfocused
    if cur.active_tab == 1 {
        let cov_now = ui::current_cover_colors();
        if cov_now != cur.last_cover_rgb {
            cur.last_cover_rgb = cov_now;
            needs_paint = true;
        }
    }

    // Live-refresh the Updates tab when background GitHub check/download advances
    let upd_rev = updater::state_rev();
    if upd_rev != cur.last_update_rev {
        cur.last_update_rev = upd_rev;
        if cur.active_tab == 6 {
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
        if settings.show_stt { 1.0 } else { 0.0 },
        if settings.joker_mode { 1.0 } else { 0.0 },
        if settings.music_ai.silero_vad { 1.0 } else { 0.0 },
        0.0,
        if settings.dancer_mode { 1.0 } else { 0.0 },
        0.0,
        if settings.fullscreen_autohide { 1.0 } else { 0.0 },
        if settings.show_media_controls { 1.0 } else { 0.0 },
        if settings.atmosphere_fx { 1.0 } else { 0.0 },
        if settings.adaptive_mood { 1.0 } else { 0.0 },
        if settings.living_lyrics { 1.0 } else { 0.0 },
        0.0,
        0.0,
        if settings.dock_to_player { 1.0 } else { 0.0 },
        if settings.hotkeys.global_enabled { 1.0 } else { 0.0 },
        if settings.hotkeys.pause_in_fullscreen { 1.0 } else { 0.0 },
        if settings.hotkeys.require_safe_mods { 1.0 } else { 0.0 },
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
                let vis = VisibleFlags {
                    joker_on: settings.joker_mode,
                    dancer_on: settings.dancer_mode,
                    lyrics_on: settings.show_lyrics,
                    stt_on: settings.show_stt,
                    form: settings.window_form,
                    update_ready: matches!(updater::snapshot().status, UpdateStatus::Available { .. }),
                };
                let next_hover = hit_hover(&lay, cur.active_tab, vis, cur.win_w, cur.win_h, pt.x, pt.y);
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

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                let mods = read_mods();
                if mods != 0 {
                    finish_hotkey_capture(HotkeyBind::new(mods, VK_LBUTTON as u32));
                    return 0;
                }
            }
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
                    c.capturing_hk = -1;
                    c.dirty = true;
                    set_st(c);
                    return 0;
                }
            }

            match cur.active_tab {
                0 => {
                    let mode_vals = [
                        VizMode::Bars,
                        VizMode::Mirror,
                        VizMode::Radial,
                        VizMode::Particles,
                        VizMode::Ferrofluid,
                    ];
                    for (i, &m) in mode_vals.iter().enumerate() {
                        if lay.modes[i].contains(x, y) {
                            ui::set_mode(m);
                            sync_settings_ui();
                            return 0;
                        }
                    }
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_adaptive.contains(x, y) {
                        ui::set_adaptive_mood(!settings.adaptive_mood);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_atmosphere.contains(x, y) {
                        ui::set_atmosphere_fx(!settings.atmosphere_fx);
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
                }
                1 => {
                    let pal_vals = [
                        PaletteKind::Cover,
                        PaletteKind::Mono,
                        PaletteKind::Titanium,
                        PaletteKind::Solar,
                        PaletteKind::Ocean,
                        PaletteKind::Aurora,
                    ];
                    for (i, &p) in pal_vals.iter().enumerate() {
                        if lay.pals[i].contains(x, y) {
                            ui::set_palette(p);
                            sync_settings_ui();
                            return 0;
                        }
                    }
                }
                2 => {
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_joker.contains(x, y) {
                        ui::set_joker_mode(!settings.joker_mode);
                        sync_settings_ui();
                        return 0;
                    }
                    if settings.joker_mode {
                        if lay.joker_pack_btn.contains(x, y) {
                            ui::open_joker_pack_folder();
                            return 0;
                        }
                        if lay.joker_reload_btn.contains(x, y) {
                            let _ = ui::reload_joker_pack();
                            sync_settings_ui();
                            return 0;
                        }
                    }
                    if lay.tog_dancer.contains(x, y) {
                        ui::set_dancer_mode(!settings.dancer_mode);
                        sync_settings_ui();
                        return 0;
                    }
                    if settings.dancer_mode {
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
                }
                3 => {
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_lyrics.contains(x, y) {
                        ui::set_show_lyrics(!settings.show_lyrics);
                        sync_settings_ui();
                        return 0;
                    }
                    if settings.show_lyrics {
                        if lay.tog_living_lyrics.contains(x, y) {
                            ui::set_living_lyrics(!settings.living_lyrics);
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
                    }
                    if lay.tog_silero_vad.contains(x, y) {
                        ui::set_silero_vad(!settings.music_ai.silero_vad);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_stt.contains(x, y) {
                        ui::set_show_stt(!settings.show_stt);
                        sync_settings_ui();
                        return 0;
                    }
                    if settings.show_stt {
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
                    }
                }
                4 => {
                    let filters = [SourceFilter::Auto, SourceFilter::MusicOnly, SourceFilter::VideoOnly];
                    for (i, &sf) in filters.iter().enumerate() {
                        if lay.source_presets[i].contains(x, y) {
                            ui::set_source_filter(sf);
                            ui::set_preferred_source(String::new());
                            sync_settings_ui();
                            return 0;
                        }
                    }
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
                    if lay.tog_media_ctrl.contains(x, y) {
                        ui::set_show_media_controls(!settings.show_media_controls);
                        sync_settings_ui();
                        return 0;
                    }
                    let form_vals = [
                        WindowForm::Card,
                        WindowForm::DynamicIsland,
                        WindowForm::EdgeAura,
                    ];
                    for (i, &fm) in form_vals.iter().enumerate() {
                        if lay.forms[i].contains(x, y) {
                            ui::set_window_form(fm);
                            sync_settings_ui();
                            return 0;
                        }
                    }
                    match settings.window_form {
                        WindowForm::Card => {
                            if lay.tog_dock.contains(x, y) {
                                ui::set_dock_to_player(!settings.dock_to_player);
                                sync_settings_ui();
                                return 0;
                            }
                        }
                        WindowForm::DynamicIsland => {
                            if lay.reset_island_btn.contains(x, y) {
                                ui::reset_island_position();
                                sync_settings_ui();
                                return 0;
                            }
                        }
                        WindowForm::EdgeAura => {
                            let presets = [
                                EdgeLayoutPreset::Center,
                                EdgeLayoutPreset::Left,
                                EdgeLayoutPreset::Right,
                            ];
                            for (i, &ep) in presets.iter().enumerate() {
                                if lay.edge_presets[i].contains(x, y) {
                                    ui::set_edge_layout(ep);
                                    sync_settings_ui();
                                    return 0;
                                }
                            }
                            if lay.edge_int_slider.contains(x, y) {
                                let mut c = st();
                                c.drag = DragTarget::EdgeIntensity;
                                set_st(c);
                                SetCapture(hwnd);
                                update_drag(&lay, x, y, false);
                                return 0;
                            }
                            if lay.edge_h_slider.contains(x, y) {
                                let mut c = st();
                                c.drag = DragTarget::EdgeHeight;
                                set_st(c);
                                SetCapture(hwnd);
                                update_drag(&lay, x, y, false);
                                return 0;
                            }
                        }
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
                    if lay.tog_autohide.contains(x, y) {
                        ui::set_fullscreen_autohide(!settings.fullscreen_autohide);
                        sync_settings_ui();
                        return 0;
                    }
                    for (i, &rc) in lay.desk_fps_btns.iter().enumerate() {
                        if rc.contains(x, y) {
                            ui::set_desktop_fps_cap(FpsCap::ALL[i]);
                            sync_settings_ui();
                            return 0;
                        }
                    }
                    for (i, &rc) in lay.fs_fps_btns.iter().enumerate() {
                        if rc.contains(x, y) {
                            ui::set_fs_fps_cap(FpsCap::ALL[i]);
                            sync_settings_ui();
                            return 0;
                        }
                    }
                    if lay.exit_btn.contains(x, y) {
                        ui::request_exit();
                        return 0;
                    }
                }
                5 => {
                    let (settings, _) = ui::current_settings_and_sources();
                    if lay.tog_hk_global.contains(x, y) {
                        let mut hk = settings.hotkeys;
                        hk.global_enabled = !hk.global_enabled;
                        ui::set_hotkeys_config(hk);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_hk_fs.contains(x, y) {
                        let mut hk = settings.hotkeys;
                        hk.pause_in_fullscreen = !hk.pause_in_fullscreen;
                        ui::set_hotkeys_config(hk);
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.tog_hk_safe.contains(x, y) {
                        let mut hk = settings.hotkeys;
                        hk.require_safe_mods = !hk.require_safe_mods;
                        ui::set_hotkeys_config(hk);
                        sync_settings_ui();
                        return 0;
                    }
                    for (i, &rc) in lay.hk_rows.iter().enumerate() {
                        if rc.contains(x, y) {
                            let mut c = st();
                            c.capturing_hk = if c.capturing_hk == i as i32 { -1 } else { i as i32 };
                            c.dirty = true;
                            set_st(c);
                            return 0;
                        }
                    }
                    if lay.hk_reset_btn.contains(x, y) {
                        let mut c = st();
                        c.capturing_hk = -1;
                        c.dirty = true;
                        set_st(c);
                        ui::reset_hotkeys_default();
                        sync_settings_ui();
                        return 0;
                    }
                }
                _ => {
                    if lay.update_check_btn.contains(x, y) {
                        updater::check_for_updates();
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.update_install_btn.contains(x, y) {
                        updater::download_and_install();
                        sync_settings_ui();
                        return 0;
                    }
                    if lay.update_open_btn.contains(x, y) {
                        updater::open_releases_page();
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
                if matches!(drag, DragTarget::Opacity | DragTarget::EdgeIntensity | DragTarget::EdgeHeight) {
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
        WM_RBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                finish_hotkey_capture(HotkeyBind::new(read_mods(), VK_RBUTTON as u32));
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
            if vk == 0x1B {
                let mut c = st();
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
        tog_anim: [
            if settings.show_media { 1.0 } else { 0.0 },
            if settings.mini_mode { 1.0 } else { 0.0 },
            if settings.topmost { 1.0 } else { 0.0 },
            0.0,
            if settings.show_lyrics { 1.0 } else { 0.0 },
            if settings.show_stt { 1.0 } else { 0.0 },
            if settings.joker_mode { 1.0 } else { 0.0 },
            if settings.music_ai.silero_vad { 1.0 } else { 0.0 },
            0.0,
            if settings.dancer_mode { 1.0 } else { 0.0 },
            0.0,
            if settings.fullscreen_autohide { 1.0 } else { 0.0 },
            if settings.show_media_controls { 1.0 } else { 0.0 },
            if settings.atmosphere_fx { 1.0 } else { 0.0 },
            if settings.adaptive_mood { 1.0 } else { 0.0 },
            if settings.living_lyrics { 1.0 } else { 0.0 },
            0.0,
            0.0,
            if settings.dock_to_player { 1.0 } else { 0.0 },
            if settings.hotkeys.global_enabled { 1.0 } else { 0.0 },
            if settings.hotkeys.pause_in_fullscreen { 1.0 } else { 0.0 },
            if settings.hotkeys.require_safe_mods { 1.0 } else { 0.0 },
        ],
        drag: DragTarget::None,
        last_cover_rgb: ui::current_cover_colors(),
        last_update_rev: updater::state_rev(),
        capturing_hk: -1,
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
        let h = scale(BASE_H, 96);
        let lay = TabLayout::compute(w, h, 96);
        let center = |r: BoxRc| ((r.l + r.r) / 2, (r.t + r.b) / 2);
        let all_on = VisibleFlags {
            joker_on: true,
            dancer_on: true,
            lyrics_on: true,
            stt_on: true,
            form: WindowForm::DynamicIsland,
            update_ready: true,
        };
        let all_off = VisibleFlags {
            joker_on: false,
            dancer_on: false,
            lyrics_on: false,
            stt_on: false,
            form: WindowForm::Card,
            update_ready: false,
        };

        assert_eq!(hit_hover(&lay, 0, all_on, w, h, -10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, w + 10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, 4, 4), HoverTarget::None);

        let (cx, cy) = center(lay.close_btn);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, cx, cy), HoverTarget::Close);
        let (mx, my) = center(lay.modes[2]);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, mx, my), HoverTarget::Mode(2));
        let (sx, sy) = center(lay.slider_rect);
        assert_eq!(hit_hover(&lay, 0, all_on, w, h, sx, sy), HoverTarget::Slider);

        let (p5x, p5y) = center(lay.pals[5]);
        assert_eq!(hit_hover(&lay, 1, all_on, w, h, p5x, p5y), HoverTarget::Palette(5));

        let (jpx, jpy) = center(lay.joker_pack_btn);
        assert_eq!(hit_hover(&lay, 2, all_on, w, h, jpx, jpy), HoverTarget::JokerPackBtn);
        assert_eq!(hit_hover(&lay, 2, all_off, w, h, jpx, jpy), HoverTarget::None);
        let (dkx, dky) = center(lay.dancer_kind_btn);
        assert_eq!(hit_hover(&lay, 2, all_on, w, h, dkx, dky), HoverTarget::DancerKindBtn);
        assert_eq!(hit_hover(&lay, 2, all_off, w, h, dkx, dky), HoverTarget::None);

        let (ox, oy) = center(lay.offset_box);
        assert_eq!(hit_hover(&lay, 3, all_on, w, h, ox, oy), HoverTarget::OffsetBox);
        assert_eq!(hit_hover(&lay, 3, all_off, w, h, ox, oy), HoverTarget::None);
        let (p0x, p0y) = center(lay.stt_providers[0]);
        assert_eq!(hit_hover(&lay, 3, all_on, w, h, p0x, p0y), HoverTarget::SttProvider(0));
        assert_eq!(hit_hover(&lay, 3, all_off, w, h, p0x, p0y), HoverTarget::None);

        let (fmx, fmy) = center(lay.forms[2]);
        assert_eq!(hit_hover(&lay, 4, all_on, w, h, fmx, fmy), HoverTarget::Form(2));
        let (rix, riy) = center(lay.reset_island_btn);
        assert_eq!(hit_hover(&lay, 4, all_on, w, h, rix, riy), HoverTarget::ResetIslandBtn);
        assert_eq!(hit_hover(&lay, 4, all_off, w, h, rix, riy), HoverTarget::None);
        let (ex, ey) = center(lay.exit_btn);
        assert_eq!(hit_hover(&lay, 4, all_on, w, h, ex, ey), HoverTarget::ExitBtn);

        let (ucx, ucy) = center(lay.update_check_btn);
        assert_eq!(hit_hover(&lay, 6, all_on, w, h, ucx, ucy), HoverTarget::UpdateCheckBtn);
        let (uix, uiy) = center(lay.update_install_btn);
        assert_eq!(hit_hover(&lay, 6, all_on, w, h, uix, uiy), HoverTarget::UpdateInstallBtn);
        assert_eq!(hit_hover(&lay, 6, all_off, w, h, uix, uiy), HoverTarget::None);
        let (uox, uoy) = center(lay.update_open_btn);
        assert_eq!(hit_hover(&lay, 6, all_on, w, h, uox, uoy), HoverTarget::UpdateOpenPageBtn);
        let (hkx, hky) = center(lay.hk_rows[0]);
        assert_eq!(hit_hover(&lay, 5, all_on, w, h, hkx, hky), HoverTarget::HotkeyRow(0));
        let (hrx, hry) = center(lay.hk_reset_btn);
        assert_eq!(hit_hover(&lay, 5, all_on, w, h, hrx, hry), HoverTarget::HotkeyResetBtn);
        let (spx, spy) = center(lay.source_presets[1]);
        assert_eq!(hit_hover(&lay, 4, all_on, w, h, spx, spy), HoverTarget::SourcePreset(1));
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
                ("mode4", lay.modes[4]),
                ("mode_desc", lay.mode_desc_rc),
                ("tog_adaptive", lay.tog_adaptive),
                ("adaptive_sub", lay.adaptive_sub_rc),
                ("tog_atmosphere", lay.tog_atmosphere),
                ("opacity_lbl", lay.opacity_lbl_rc),
                ("slider", lay.slider_rect),
            ];
            for (n, r) in tab0 {
                assert_in_bounds(r, w, h, n);
            }
            assert_no_overlaps(&tab0);

            let tab1 = [
                ("close", lay.close_btn),
                ("tab_bar", lay.tab_bar),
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
                ("dancer_desc", lay.dancer_desc_rc),
                ("dancer_kind", lay.dancer_kind_btn),
                ("dancer_side", lay.dancer_side_btn),
                ("dancer_pack", lay.dancer_pack_btn),
                ("dancer_reload", lay.dancer_reload_btn),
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
                ("tog_silero_vad", lay.tog_silero_vad),
                ("tog_stt", lay.tog_stt),
                ("stt_desc", lay.stt_desc_rc),
                ("stt_prov0", lay.stt_providers[0]),
                ("stt_prov1", lay.stt_providers[1]),
                ("key_status", lay.key_status_rc),
                ("paste_key", lay.paste_key_btn),
                ("clear_key", lay.clear_key_btn),
                ("intel_status", lay.intel_status_rc),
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
                ("form0", lay.forms[0]),
                ("form1", lay.forms[1]),
                ("form2", lay.forms[2]),
                ("form_desc", lay.form_desc_rc),
                ("edge_lbl", lay.edge_lbl_rc),
                ("edge_p0", lay.edge_presets[0]),
                ("edge_p1", lay.edge_presets[1]),
                ("edge_p2", lay.edge_presets[2]),
                ("edge_int_lbl", lay.edge_int_lbl_rc),
                ("edge_int_sl", lay.edge_int_slider),
                ("edge_h_lbl", lay.edge_h_lbl_rc),
                ("edge_h_sl", lay.edge_h_slider),
                ("tog_mini", lay.tog_mini),
                ("tog_top", lay.tog_topmost),
                ("tog_autohide", lay.tog_autohide),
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
                ("exit", lay.exit_btn),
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
                ("upd_check", lay.update_check_btn),
                ("upd_install", lay.update_install_btn),
                ("upd_open", lay.update_open_btn),
                ("upd_hint", lay.update_hint_rc),
            ];
            for (n, r) in tab6 {
                assert_in_bounds(r, w, h, n);
            }
            assert_no_overlaps(&tab6);
        }
    }
}
