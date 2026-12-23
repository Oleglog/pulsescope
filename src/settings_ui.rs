use crate::dancer;
use crate::hotkeys::{is_pure_modifier_vk, HotkeyAction, HotkeyBind, RegStatus};
use crate::render::{apply_rounded_alpha_premul, blend_px, pack_px, sd_round_rect};
use crate::theme::{
    lerp_rgb, rgb, CustomColors, CustomHeroMode, DancerKind, DancerSide, DancerSlotScheme,
    EdgeLayoutPreset, FpsCap, PaletteKind, SourceFilter, SttProvider, VizMode, WindowForm,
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
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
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
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const SETTINGS_CLASS: &str = "PulseScopeSettingsClass";
const BASE_W: i32 = 616;
const RAIL_W: i32 = 136;

fn base_h_for_tab(tab: usize) -> i32 {
    match tab {
        0 => 458,
        1 => 516,
        2 => 762,
        3 => 534,
        4 => 788,
        5 => 610,
        _ => 380,
    }
}

const HEROES_PER_PAGE: usize = 4;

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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HoverTarget {
    None,
    Close,
    Tab(usize),
    Mode(usize),
    Palette(usize),
    Slider,
    JokerPackBtn,
    JokerReloadBtn,
    DancerBuiltin(usize),
    DancerSideBtn,
    DancerPagePrev,
    DancerPageNext,
    DancerAddBtn(usize),
    DancerHeroRow(usize),
    DancerHeroBadge(usize),
    DancerHeroDel(usize),
    DancerSingleMode(usize),
    DancerReplaceBtn,
    DancerScheme(usize),
    DancerSlot(usize),
    DancerSplitBtn,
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
    dancer_scheme: DancerSlotScheme,
    dancer_view: u8, // 0 = built-in, 1 = single GIF, 2 = slotted pack
    dancer_rows_vis: usize,
    dancer_has_pages: bool,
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
    for (i, t) in lay.tabs.iter().enumerate() {
        if t.contains(x, y) {
            return HoverTarget::Tab(i);
        }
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
                for (i, r) in lay.dancer_builtins.iter().enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::DancerBuiltin(i);
                    }
                }
                if lay.dancer_side_btn.contains(x, y) {
                    return HoverTarget::DancerSideBtn;
                }
                if vis.dancer_has_pages {
                    if lay.dancer_page_prev.contains(x, y) {
                        return HoverTarget::DancerPagePrev;
                    }
                    if lay.dancer_page_next.contains(x, y) {
                        return HoverTarget::DancerPageNext;
                    }
                }
                for (i, r) in lay.dancer_add_btns.iter().enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::DancerAddBtn(i);
                    }
                }
                for (vis_i, &rc) in lay.dancer_list_rows.iter().take(vis.dancer_rows_vis).enumerate() {
                    if rc.contains(x, y) {
                        let (_sel_rc, badge_rc, del_rc) = hero_row_parts(rc, lay.dpi);
                        if del_rc.contains(x, y) {
                            return HoverTarget::DancerHeroDel(vis_i);
                        }
                        if badge_rc.contains(x, y) {
                            return HoverTarget::DancerHeroBadge(vis_i);
                        }
                        return HoverTarget::DancerHeroRow(vis_i);
                    }
                }
                match vis.dancer_view {
                    1 => {
                        for (i, r) in lay.dancer_single_modes.iter().enumerate() {
                            if r.contains(x, y) {
                                return HoverTarget::DancerSingleMode(i);
                            }
                        }
                        if lay.dancer_replace_btn.contains(x, y) {
                            return HoverTarget::DancerReplaceBtn;
                        }
                        if dancer_folder_btn_for(lay, 1).contains(x, y) {
                            return HoverTarget::DancerPackBtn;
                        }
                    }
                    2 => {
                        for (i, r) in lay.dancer_schemes.iter().enumerate() {
                            if r.contains(x, y) {
                                return HoverTarget::DancerScheme(i);
                            }
                        }
                        for (slot_idx, sr) in
                            dancer_slot_rects(lay.dancer_slots_area, vis.dancer_scheme)
                        {
                            if sr.contains(x, y) {
                                return HoverTarget::DancerSlot(slot_idx);
                            }
                        }
                        if lay.dancer_split_btn.contains(x, y) {
                            return HoverTarget::DancerSplitBtn;
                        }
                        if dancer_folder_btn_for(lay, 2).contains(x, y) {
                            return HoverTarget::DancerPackBtn;
                        }
                        if lay.dancer_reload_btn.contains(x, y) {
                            return HoverTarget::DancerReloadBtn;
                        }
                    }
                    _ => {
                        if dancer_folder_btn_for(lay, 0).contains(x, y) {
                            return HoverTarget::DancerPackBtn;
                        }
                    }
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DockSide {
    None,
    Left,
    Right,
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
    header_h: i32,
    close_btn: BoxRc,
    tab_bar: BoxRc,
    tabs: [BoxRc; 7],
    live_card: BoxRc,
    // Tab 0: Scene
    mode_card: BoxRc,
    modes: [BoxRc; 5],
    mode_desc_rc: BoxRc,
    tog_adaptive: BoxRc,
    adaptive_sub_rc: BoxRc,
    extras_card: BoxRc,
    opacity_card: BoxRc,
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
    dancer_builtins: [BoxRc; 3],
    dancer_side_btn: BoxRc,
    dancer_lib_lbl_rc: BoxRc,
    dancer_page_prev: BoxRc,
    dancer_page_lbl_rc: BoxRc,
    dancer_page_next: BoxRc,
    dancer_add_btns: [BoxRc; 4],
    dancer_list_rows: [BoxRc; HEROES_PER_PAGE],
    dancer_info_rc: BoxRc,
    dancer_single_modes: [BoxRc; 2],
    dancer_replace_btn: BoxRc,
    dancer_scheme_lbl_rc: BoxRc,
    dancer_schemes: [BoxRc; 3],
    dancer_slots_area: BoxRc,
    dancer_split_btn: BoxRc,
    dancer_pack_btn: BoxRc,
    dancer_reload_btn: BoxRc,
    dancer_status_rc: BoxRc,
    heroes_tip_card: BoxRc,
    dpi: i32,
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
    edge_preview_rc: BoxRc,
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
    hk_hdr0_rc: BoxRc,
    hk_hdr1_rc: BoxRc,
    hk_rows: [BoxRc; 10],
    hk_reset_btn: BoxRc,
    hk_hint_rc: BoxRc,
    // Tab 6: Updates
    update_card: BoxRc,
    update_ver_rc: BoxRc,
    update_status_rc: BoxRc,
    update_notes_rc: BoxRc,
    update_prog_rc: BoxRc,
    update_check_btn: BoxRc,
    update_install_btn: BoxRc,
    update_open_btn: BoxRc,
    update_hint_rc: BoxRc,
}

impl TabLayout {
    fn compute(w: i32, h: i32, dpi: i32) -> Self {
        let s = |v: i32| (v * dpi + 48) / 96;
        let rail_w = s(RAIL_W);
        let pad_r = s(16);
        let pad = rail_w + s(16);
        let inner = w - pad - pad_r;
        let gap = s(8);
        let header_h = s(46);
        let csz = s(26);
        let close_btn = BoxRc {
            l: w - pad_r - csz,
            t: s(10),
            r: w - pad_r,
            b: s(10) + csz,
        };

        // Left vertical rail navigation (zero truncation for all 7 Russian labels)
        let tab_bar = BoxRc {
            l: 0,
            t: header_h,
            r: rail_w,
            b: h,
        };
        let ty0 = header_h + s(14);
        let th = s(34);
        let tgap = s(4);
        let tabs = std::array::from_fn(|i| {
            let tt = ty0 + i as i32 * (th + tgap);
            BoxRc { l: s(10), t: tt, r: rail_w - s(10), b: tt + th }
        });

        let top = header_h + s(14);
        let m_inner = inner - s(24);
        let mx = pad + s(12);
        let m5w = (m_inner - gap * 4) / 5;
        let m3w = (m_inner - gap * 2) / 3;
        let hw = (m_inner - gap) / 2;

        // Shared live track strip (Tabs 0 & 1)
        let live_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(54) };

        // Tab 0: Scene (live header + 5 modes with geometric glyphs + 2-column Bento row)
        let mode_card = BoxRc { l: pad, t: live_card.b + s(12), r: pad + inner, b: live_card.b + s(190) };
        let my1 = mode_card.t + s(34);
        let modes = [
            BoxRc { l: mx, t: my1, r: mx + m5w, b: my1 + s(50) },
            BoxRc { l: mx + m5w + gap, t: my1, r: mx + m5w * 2 + gap, b: my1 + s(50) },
            BoxRc { l: mx + (m5w + gap) * 2, t: my1, r: mx + m5w * 3 + gap * 2, b: my1 + s(50) },
            BoxRc { l: mx + (m5w + gap) * 3, t: my1, r: mx + m5w * 4 + gap * 3, b: my1 + s(50) },
            BoxRc { l: mx + (m5w + gap) * 4, t: my1, r: mx + m_inner, b: my1 + s(50) },
        ];
        let mode_desc_rc = BoxRc { l: mx, t: my1 + s(56), r: mx + m_inner, b: my1 + s(74) };
        let tog_adaptive = BoxRc { l: mx, t: mode_card.t + s(122), r: mx + m_inner, b: mode_card.t + s(148) };
        let adaptive_sub_rc = BoxRc { l: mx, t: tog_adaptive.b + s(2), r: mx + m_inner, b: mode_card.b - s(8) };

        let bento_gap = s(10);
        let bento_w = (inner - bento_gap) / 2;
        let extras_card = BoxRc { l: pad, t: mode_card.b + s(12), r: pad + bento_w, b: mode_card.b + s(130) };
        let opacity_card = BoxRc { l: extras_card.r + bento_gap, t: mode_card.b + s(12), r: pad + inner, b: mode_card.b + s(130) };
        let tog_atmosphere = BoxRc { l: extras_card.l + s(12), t: extras_card.t + s(38), r: extras_card.r - s(12), b: extras_card.t + s(68) };
        let opacity_lbl_rc = BoxRc { l: opacity_card.l + s(12), t: opacity_card.t + s(38), r: opacity_card.r - s(12), b: opacity_card.t + s(66) };
        let slider_rect = BoxRc { l: opacity_card.l + s(12), t: opacity_card.t + s(76), r: opacity_card.r - s(12), b: opacity_card.t + s(98) };

        // Tab 1: Colors (live header + 2x3 palette gallery with mini spectrum bars)
        let pal_card = BoxRc { l: pad, t: live_card.b + s(12), r: pad + inner, b: live_card.b + s(360) };
        let py0 = pal_card.t + s(36);
        let ph = s(94);
        let pgap = s(10);
        let pals = [
            BoxRc { l: mx, t: py0, r: mx + hw, b: py0 + ph },
            BoxRc { l: mx + hw + gap, t: py0, r: mx + m_inner, b: py0 + ph },
            BoxRc { l: mx, t: py0 + ph + pgap, r: mx + hw, b: py0 + ph * 2 + pgap },
            BoxRc { l: mx + hw + gap, t: py0 + ph + pgap, r: mx + m_inner, b: py0 + ph * 2 + pgap },
            BoxRc { l: mx, t: py0 + (ph + pgap) * 2, r: mx + hw, b: py0 + ph * 3 + pgap * 2 },
            BoxRc { l: mx + hw + gap, t: py0 + (ph + pgap) * 2, r: mx + m_inner, b: py0 + ph * 3 + pgap * 2 },
        ];
        let pal_hint_rc = BoxRc { l: pad, t: pal_card.b + s(8), r: pad + inner, b: pal_card.b + s(28) };

        // Tab 2: Characters (progressive disclosure)
        let joker_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(132) };
        let tog_joker = BoxRc { l: mx, t: joker_card.t + s(28), r: mx + m_inner, b: joker_card.t + s(54) };
        let joker_desc_rc = BoxRc { l: mx, t: tog_joker.b + s(4), r: mx + m_inner, b: tog_joker.b + s(22) };
        let joker_pack_btn = BoxRc { l: mx, t: joker_desc_rc.b + s(10), r: mx + hw, b: joker_desc_rc.b + s(42) };
        let joker_reload_btn = BoxRc { l: mx + hw + gap, t: joker_desc_rc.b + s(10), r: mx + m_inner, b: joker_desc_rc.b + s(42) };

        let dancer_card = BoxRc { l: pad, t: joker_card.b + s(12), r: pad + inner, b: joker_card.b + s(488) };
        let tog_dancer = BoxRc { l: mx, t: dancer_card.t + s(26), r: mx + m_inner, b: dancer_card.t + s(52) };
        let by = tog_dancer.b + s(6);
        let d_side_w = s(92);
        let base_area_w = m_inner - gap - d_side_w;
        let bw = (base_area_w - gap * 2) / 3;
        let dancer_builtins = [
            BoxRc { l: mx, t: by, r: mx + bw, b: by + s(28) },
            BoxRc { l: mx + bw + gap, t: by, r: mx + bw * 2 + gap, b: by + s(28) },
            BoxRc { l: mx + (bw + gap) * 2, t: by, r: mx + base_area_w, b: by + s(28) },
        ];
        let dancer_side_btn = BoxRc { l: mx + base_area_w + gap, t: by, r: mx + m_inner, b: by + s(28) };

        let lib_y = by + s(38);
        let mr = mx + m_inner;
        let dancer_lib_lbl_rc = BoxRc { l: mx, t: lib_y, r: mr - s(82), b: lib_y + s(18) };
        let dancer_page_prev = BoxRc { l: mr - s(76), t: lib_y - s(1), r: mr - s(52), b: lib_y + s(19) };
        let dancer_page_lbl_rc = BoxRc { l: mr - s(50), t: lib_y, r: mr - s(26), b: lib_y + s(18) };
        let dancer_page_next = BoxRc { l: mr - s(24), t: lib_y - s(1), r: mr, b: lib_y + s(19) };

        let add_y = dancer_lib_lbl_rc.b + s(6);
        let aw = (m_inner - gap * 3) / 4;
        let dancer_add_btns = [
            BoxRc { l: mx, t: add_y, r: mx + aw, b: add_y + s(28) },
            BoxRc { l: mx + aw + gap, t: add_y, r: mx + aw * 2 + gap, b: add_y + s(28) },
            BoxRc { l: mx + (aw + gap) * 2, t: add_y, r: mx + aw * 3 + gap * 2, b: add_y + s(28) },
            BoxRc { l: mx + (aw + gap) * 3, t: add_y, r: mr, b: add_y + s(28) },
        ];

        let ly0 = add_y + s(36);
        let rh = s(28);
        let rg = s(4);
        let dancer_list_rows = [
            BoxRc { l: mx, t: ly0, r: mr, b: ly0 + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg), r: mr, b: ly0 + (rh + rg) + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg) * 2, r: mr, b: ly0 + (rh + rg) * 2 + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg) * 3, r: mr, b: ly0 + (rh + rg) * 3 + rh },
        ];

        let insp_top = dancer_list_rows[3].b + s(8);
        let d_fold_w = s(84);
        let dancer_info_rc = BoxRc { l: mx, t: insp_top + s(8), r: mr - d_fold_w - gap, b: insp_top + s(40) };
        let sm_w = s(92);
        let dancer_single_modes = [
            BoxRc { l: mx, t: insp_top + s(8), r: mx + sm_w, b: insp_top + s(38) },
            BoxRc { l: mx + sm_w + gap, t: insp_top + s(8), r: mx + sm_w * 2 + gap, b: insp_top + s(38) },
        ];
        let dancer_replace_btn = BoxRc { l: mx + sm_w * 2 + gap * 2, t: insp_top + s(8), r: mr - d_fold_w - gap, b: insp_top + s(38) };

        let dancer_scheme_lbl_rc = BoxRc { l: mx, t: insp_top, r: mr, b: insp_top + s(16) };
        let dsc_y = dancer_scheme_lbl_rc.b + s(4);
        let dancer_schemes = [
            BoxRc { l: mx, t: dsc_y, r: mx + m3w, b: dsc_y + s(28) },
            BoxRc { l: mx + m3w + gap, t: dsc_y, r: mx + m3w * 2 + gap, b: dsc_y + s(28) },
            BoxRc { l: mx + (m3w + gap) * 2, t: dsc_y, r: mr, b: dsc_y + s(28) },
        ];
        let dancer_slots_area = BoxRc { l: mx, t: dancer_schemes[0].b + s(8), r: mr, b: dancer_schemes[0].b + s(68) };
        let dsw = (m_inner - gap * 2) * 50 / 100;
        let dpw = (m_inner - gap * 2 - dsw) * 46 / 100;
        let dancer_split_btn = BoxRc { l: mx, t: dancer_slots_area.b + s(8), r: mx + dsw, b: dancer_slots_area.b + s(38) };
        let dancer_pack_btn = BoxRc { l: dancer_split_btn.r + gap, t: dancer_slots_area.b + s(8), r: dancer_split_btn.r + gap + dpw, b: dancer_slots_area.b + s(38) };
        let dancer_reload_btn = BoxRc { l: dancer_pack_btn.r + gap, t: dancer_slots_area.b + s(8), r: mr, b: dancer_slots_area.b + s(38) };
        let dancer_status_rc = BoxRc { l: mx, t: dancer_split_btn.b + s(6), r: mr, b: dancer_card.b - s(6) };

        let heroes_tip_card = BoxRc { l: pad, t: dancer_card.b + s(12), r: pad + inner, b: dancer_card.b + s(74) };

        // Tab 3: Text & Speech
        let lyrics_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(162) };
        let tog_lyrics = BoxRc { l: mx, t: lyrics_card.t + s(28), r: mx + m_inner, b: lyrics_card.t + s(54) };
        let lyrics_desc_rc = BoxRc { l: mx, t: tog_lyrics.b + s(2), r: mx + m_inner, b: tog_lyrics.b + s(20) };
        let tog_living_lyrics = BoxRc { l: mx, t: lyrics_desc_rc.b + s(6), r: mx + m_inner, b: lyrics_desc_rc.b + s(32) };
        let offset_box = BoxRc { l: mx, t: tog_living_lyrics.b + s(8), r: mx + m_inner, b: tog_living_lyrics.b + s(40) };
        let oaw = s(34);
        let offset_minus = BoxRc { l: offset_box.l, t: offset_box.t, r: offset_box.l + oaw, b: offset_box.b };
        let offset_plus = BoxRc { l: offset_box.r - oaw, t: offset_box.t, r: offset_box.r, b: offset_box.b };

        let stt_card = BoxRc { l: pad, t: lyrics_card.b + s(12), r: pad + inner, b: lyrics_card.b + s(294) };
        let tog_silero_vad = BoxRc { l: mx, t: stt_card.t + s(28), r: mx + m_inner, b: stt_card.t + s(54) };
        let tog_stt = BoxRc { l: mx, t: tog_silero_vad.b + s(6), r: mx + m_inner, b: tog_silero_vad.b + s(32) };
        let stt_desc_rc = BoxRc { l: mx, t: tog_stt.b + s(2), r: mx + m_inner, b: tog_stt.b + s(20) };
        let spy = stt_desc_rc.b + s(10);
        let stt_providers = [
            BoxRc { l: mx, t: spy, r: mx + hw, b: spy + s(32) },
            BoxRc { l: mx + hw + gap, t: spy, r: mx + m_inner, b: spy + s(32) },
        ];
        let key_status_rc = BoxRc { l: mx, t: stt_providers[0].b + s(10), r: mx + m_inner, b: stt_providers[0].b + s(40) };
        let kw = (m_inner - gap) * 2 / 3;
        let paste_key_btn = BoxRc { l: mx, t: key_status_rc.b + s(10), r: mx + kw, b: key_status_rc.b + s(42) };
        let clear_key_btn = BoxRc { l: mx + kw + gap, t: key_status_rc.b + s(10), r: mx + m_inner, b: key_status_rc.b + s(42) };
        let intel_status_rc = BoxRc { l: mx, t: paste_key_btn.b + s(8), r: mx + m_inner, b: stt_card.b - s(8) };

        // Tab 4: Window & Forms (Card | DynamicIsland | EdgeAura + mini ribbon preview)
        let source_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(182) };
        let spy_src = source_card.t + s(28);
        let source_presets = [
            BoxRc { l: mx, t: spy_src, r: mx + m3w, b: spy_src + s(30) },
            BoxRc { l: mx + m3w + gap, t: spy_src, r: mx + m3w * 2 + gap, b: spy_src + s(30) },
            BoxRc { l: mx + (m3w + gap) * 2, t: spy_src, r: mx + m_inner, b: spy_src + s(30) },
        ];
        let source_box = BoxRc { l: mx, t: source_presets[0].b + s(8), r: mx + m_inner, b: source_presets[0].b + s(40) };
        let aw = s(34);
        let source_prev = BoxRc { l: source_box.l, t: source_box.t, r: source_box.l + aw, b: source_box.b };
        let source_next = BoxRc { l: source_box.r - aw, t: source_box.t, r: source_box.r, b: source_box.b };
        let tog_media = BoxRc { l: mx, t: source_box.b + s(10), r: mx + m_inner, b: source_box.b + s(36) };
        let tog_media_ctrl = BoxRc { l: mx, t: tog_media.b + s(6), r: mx + m_inner, b: tog_media.b + s(32) };

        let spatial_card = BoxRc { l: pad, t: source_card.b + s(12), r: pad + inner, b: source_card.b + s(284) };
        let fy = spatial_card.t + s(30);
        let forms = [
            BoxRc { l: mx, t: fy, r: mx + m3w, b: fy + s(34) },
            BoxRc { l: mx + m3w + gap, t: fy, r: mx + m3w * 2 + gap, b: fy + s(34) },
            BoxRc { l: mx + (m3w + gap) * 2, t: fy, r: mx + m_inner, b: fy + s(34) },
        ];
        let form_desc_rc = BoxRc { l: mx, t: forms[0].b + s(6), r: mx + m_inner, b: forms[0].b + s(24) };
        let tog_dock = BoxRc { l: mx, t: form_desc_rc.b + s(8), r: mx + m_inner, b: form_desc_rc.b + s(42) };
        let reset_island_btn = tog_dock;
        let edge_lbl_rc = BoxRc { l: mx, t: form_desc_rc.b + s(4), r: mx + m_inner, b: form_desc_rc.b + s(22) };
        let epy = edge_lbl_rc.b + s(4);
        let edge_presets = [
            BoxRc { l: mx, t: epy, r: mx + m3w, b: epy + s(30) },
            BoxRc { l: mx + m3w + gap, t: epy, r: mx + m3w * 2 + gap, b: epy + s(30) },
            BoxRc { l: mx + (m3w + gap) * 2, t: epy, r: mx + m_inner, b: epy + s(30) },
        ];
        let edge_preview_rc = BoxRc { l: mx, t: edge_presets[0].b + s(8), r: mx + m_inner, b: edge_presets[0].b + s(34) };
        let edge_int_lbl_rc = BoxRc { l: mx, t: edge_preview_rc.b + s(6), r: mx + m_inner, b: edge_preview_rc.b + s(22) };
        let edge_int_slider = BoxRc { l: mx, t: edge_int_lbl_rc.b + s(2), r: mx + m_inner, b: edge_int_lbl_rc.b + s(20) };
        let edge_h_lbl_rc = BoxRc { l: mx, t: edge_int_slider.b + s(6), r: mx + m_inner, b: edge_int_slider.b + s(22) };
        let edge_h_slider = BoxRc { l: mx, t: edge_h_lbl_rc.b + s(2), r: mx + m_inner, b: edge_h_lbl_rc.b + s(20) };

        let win_card = BoxRc { l: pad, t: spatial_card.b + s(12), r: pad + inner, b: spatial_card.b + s(196) };
        let wy = win_card.t + s(26);
        let tog_mini = BoxRc { l: mx, t: wy, r: mx + m_inner, b: wy + s(24) };
        let tog_topmost = BoxRc { l: mx, t: wy + s(26), r: mx + m_inner, b: wy + s(50) };
        let tog_autohide = BoxRc { l: mx, t: wy + s(52), r: mx + m_inner, b: wy + s(76) };
        let fbw = s(48);
        let fgap = s(4);
        let f_tot = fbw * 4 + fgap * 3;
        let fx0 = mx + m_inner - f_tot;
        let dfy = wy + s(84);
        let desk_fps_lbl = BoxRc { l: mx, t: dfy, r: fx0 - s(8), b: dfy + s(26) };
        let desk_fps_btns = std::array::from_fn(|i| {
            let bl = fx0 + i as i32 * (fbw + fgap);
            BoxRc { l: bl, t: dfy, r: bl + fbw, b: dfy + s(26) }
        });
        let ffy = wy + s(116);
        let fs_fps_lbl = BoxRc { l: mx, t: ffy, r: fx0 - s(8), b: ffy + s(26) };
        let fs_fps_btns = std::array::from_fn(|i| {
            let bl = fx0 + i as i32 * (fbw + fgap);
            BoxRc { l: bl, t: ffy, r: bl + fbw, b: ffy + s(26) }
        });

        let exit_btn = BoxRc { l: pad, t: win_card.b + s(12), r: pad + inner, b: win_card.b + s(48) };

        // Tab 5: Hotkeys (grouped: Playback 0..7 + Visual/Window 7..10 with keycap chips)
        let hk_top_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(126) };
        let tog_hk_global = BoxRc { l: mx, t: hk_top_card.t + s(28), r: mx + m_inner, b: hk_top_card.t + s(54) };
        let tog_hk_fs = BoxRc { l: mx, t: tog_hk_global.b + s(4), r: mx + m_inner, b: tog_hk_global.b + s(30) };
        let tog_hk_safe = BoxRc { l: mx, t: tog_hk_fs.b + s(4), r: mx + m_inner, b: tog_hk_fs.b + s(30) };

        let hk_list_card = BoxRc { l: pad, t: hk_top_card.b + s(12), r: pad + inner, b: hk_top_card.b + s(346) };
        let hk_hdr0_rc = BoxRc { l: mx, t: hk_list_card.t + s(8), r: mx + m_inner, b: hk_list_card.t + s(24) };
        let hk_rh = s(24);
        let hk_rgap = s(4);
        let g0_y = hk_hdr0_rc.b + s(4);
        let hk_hdr1_rc = BoxRc { l: mx, t: g0_y + 7 * hk_rh + 6 * hk_rgap + s(6), r: mx + m_inner, b: g0_y + 7 * hk_rh + 6 * hk_rgap + s(22) };
        let g1_y = hk_hdr1_rc.b + s(4);
        let hk_rows = std::array::from_fn(|i| {
            let rt = if i < 7 {
                g0_y + i as i32 * (hk_rh + hk_rgap)
            } else {
                g1_y + (i - 7) as i32 * (hk_rh + hk_rgap)
            };
            BoxRc { l: mx, t: rt, r: mx + m_inner, b: rt + hk_rh }
        });
        let hk_reset_btn = BoxRc { l: pad, t: hk_list_card.b + s(10), r: pad + inner, b: hk_list_card.b + s(42) };
        let hk_hint_rc = BoxRc { l: pad, t: hk_reset_btn.b + s(4), r: pad + inner, b: hk_reset_btn.b + s(26) };

        // Tab 6: Updates (version hero + status badge + progress bar)
        let update_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(270) };
        let update_ver_rc = BoxRc { l: mx, t: update_card.t + s(34), r: mx + m_inner - s(92), b: update_card.t + s(68) };
        let update_status_rc = BoxRc { l: mx, t: update_ver_rc.b + s(6), r: mx + m_inner, b: update_ver_rc.b + s(30) };
        let update_notes_rc = BoxRc { l: mx, t: update_status_rc.b + s(4), r: mx + m_inner, b: update_status_rc.b + s(42) };
        let update_prog_rc = BoxRc { l: mx, t: update_notes_rc.b + s(4), r: mx + m_inner, b: update_notes_rc.b + s(12) };
        let update_check_btn = BoxRc { l: mx, t: update_prog_rc.b + s(8), r: mx + hw, b: update_prog_rc.b + s(44) };
        let update_install_btn = BoxRc { l: mx + hw + gap, t: update_prog_rc.b + s(8), r: mx + m_inner, b: update_prog_rc.b + s(44) };
        let update_open_btn = BoxRc { l: mx, t: update_check_btn.b + s(10), r: mx + m_inner, b: update_check_btn.b + s(44) };
        let update_hint_rc = BoxRc { l: pad, t: update_card.b + s(10), r: pad + inner, b: update_card.b + s(34) };

        Self {
            header_h,
            close_btn,
            tab_bar,
            tabs,
            live_card,
            mode_card,
            modes,
            mode_desc_rc,
            tog_adaptive,
            adaptive_sub_rc,
            extras_card,
            opacity_card,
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
            dancer_builtins,
            dancer_side_btn,
            dancer_lib_lbl_rc,
            dancer_page_prev,
            dancer_page_lbl_rc,
            dancer_page_next,
            dancer_add_btns,
            dancer_list_rows,
            dancer_info_rc,
            dancer_single_modes,
            dancer_replace_btn,
            dancer_scheme_lbl_rc,
            dancer_schemes,
            dancer_slots_area,
            dancer_split_btn,
            dancer_pack_btn,
            dancer_reload_btn,
            dancer_status_rc,
            heroes_tip_card,
            dpi,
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
            edge_preview_rc,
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
            hk_hdr0_rc,
            hk_hdr1_rc,
            hk_rows,
            hk_reset_btn,
            hk_hint_rc,
            update_card,
            update_ver_rc,
            update_status_rc,
            update_notes_rc,
            update_prog_rc,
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
    last_split_rev: u64,
    hero_page: usize,
    capturing_hk: i32,
    dock_side: DockSide,
    dock_glow: f32,
    last_media_hash: u64,
}

impl SettingsState {
    const fn empty() -> Self {
        Self {
            hwnd: ptr::null_mut(),
            win_x: 160,
            win_y: 160,
            win_w: BASE_W,
            win_h: 458,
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
            last_split_rev: 0,
            hero_page: 0,
            capturing_hk: -1,
            dock_side: DockSide::None,
            dock_glow: 0.0,
            last_media_hash: 0,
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

fn draw_edge_preview(buf: &mut [u32], w: usize, h: usize, rc: BoxRc, layout: EdgeLayoutPreset, colors: (PaletteKind, CustomColors), dpi: i32) {
    let (pal, custom) = colors;
    fill_round(buf, w, h, rc, BG_TOP, BORDER, scale(7, dpi) as f32);
    for y in (rc.t + 2)..(rc.b - 1) {
        let tf = (y - rc.t) as f32 / rc.h().max(1) as f32;
        let alpha = tf * tf * 0.42;
        for x in (rc.l + 2)..(rc.r - 2) {
            let u = (x - rc.l) as f32 / rc.w().max(1) as f32;
            let col = pal.sample_color_with_custom(custom, u, 0.72, 0.5);
            blend_px(buf, w, h, x, y, col, alpha);
        }
    }
    let cluster_w = scale(74, dpi);
    let cx0 = match layout {
        EdgeLayoutPreset::Left => rc.l + scale(12, dpi),
        EdgeLayoutPreset::Center => rc.l + (rc.w() - cluster_w) / 2,
        EdgeLayoutPreset::Right => rc.r - cluster_w - scale(12, dpi),
    };
    let cy = (rc.t + rc.b) / 2;
    let specs: [(i32, i32, (u8, u8, u8)); 5] = [
        (0, 10, TEXT_MUTED),
        (14, 14, ACCENT),
        (32, 10, TEXT_MUTED),
        (46, 10, TEXT_MUTED),
        (60, 10, TEXT_MUTED),
    ];
    for (ox, sw, col) in specs {
        let sh = if col == ACCENT { scale(8, dpi) } else { scale(5, dpi) };
        let pill = BoxRc {
            l: cx0 + scale(ox, dpi),
            t: cy - sh / 2,
            r: cx0 + scale(ox + sw, dpi),
            b: cy + sh / 2,
        };
        fill_round(buf, w, h, pill, col, col, 2.0);
    }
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

fn compute_settings_dock(
    new_x: i32,
    new_y: i32,
    win_w: i32,
    dpi: i32,
    widget: Option<(i32, i32, i32, i32, WindowForm)>,
) -> (i32, i32, DockSide) {
    let Some((wl, wt, wr, _wb, form)) = widget else {
        return (new_x, new_y, DockSide::None);
    };
    if form == WindowForm::EdgeAura {
        return (new_x, new_y, DockSide::None);
    }
    let gap = scale(8, dpi);
    let thr = scale(22, dpi);
    let align_y = (new_y - wt).abs() <= scale(120, dpi);
    if !align_y {
        return (new_x, new_y, DockSide::None);
    }
    let snap_y = if (new_y - wt).abs() <= scale(28, dpi) { wt } else { new_y };
    if (new_x - (wr + gap)).abs() <= thr {
        return (wr + gap, snap_y, DockSide::Right);
    }
    if ((new_x + win_w) - (wl - gap)).abs() <= thr {
        return (wl - gap - win_w, snap_y, DockSide::Left);
    }
    (new_x, new_y, DockSide::None)
}

fn media_hash(title: &str, app: &str, playing: bool) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in title.bytes().chain(app.bytes()).chain(std::iter::once(playing as u8)) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn hero_row_parts(rc: BoxRc, dpi: i32) -> (BoxRc, BoxRc, BoxRc) {
    let del_rc = BoxRc {
        l: rc.r - scale(24, dpi),
        t: rc.t + scale(3, dpi),
        r: rc.r - scale(3, dpi),
        b: rc.b - scale(3, dpi),
    };
    let badge_rc = BoxRc {
        l: del_rc.l - scale(60, dpi),
        t: rc.t + scale(4, dpi),
        r: del_rc.l - scale(4, dpi),
        b: rc.b - scale(4, dpi),
    };
    let sel_rc = BoxRc {
        l: rc.l,
        t: rc.t,
        r: badge_rc.l - scale(4, dpi),
        b: rc.b,
    };
    (sel_rc, badge_rc, del_rc)
}

fn active_custom_entry<'a>(
    entries: &'a [dancer::CustomHeroEntry],
    active_id: Option<&str>,
) -> Option<&'a dancer::CustomHeroEntry> {
    let aid = active_id?;
    entries.iter().find(|e| e.id == aid)
}

fn dancer_view_code(active: Option<&dancer::CustomHeroEntry>) -> u8 {
    match active.map(|e| e.mode) {
        None => 0,
        Some(CustomHeroMode::AlwaysLoop | CustomHeroMode::BpmSync) => 1,
        Some(CustomHeroMode::SlottedPack) => 2,
    }
}

fn dancer_folder_btn_for(lay: &TabLayout, view: u8) -> BoxRc {
    match view {
        1 => BoxRc {
            l: lay.dancer_replace_btn.r + scale(6, lay.dpi),
            t: lay.dancer_replace_btn.t,
            r: lay.dancer_slots_area.r,
            b: lay.dancer_replace_btn.b,
        },
        2 => lay.dancer_pack_btn,
        _ => BoxRc {
            l: lay.dancer_info_rc.r + scale(6, lay.dpi),
            t: lay.dancer_info_rc.t,
            r: lay.dancer_slots_area.r,
            b: lay.dancer_info_rc.b,
        },
    }
}

fn clamped_hero_page(page: usize, total: usize) -> (usize, usize) {
    let pages = total.div_ceil(HEROES_PER_PAGE).max(1);
    (page.min(pages - 1), pages)
}

fn dancer_slot_rects(area: BoxRc, scheme: DancerSlotScheme) -> Vec<(usize, BoxRc)> {
    let indices = scheme.slot_indices();
    let n = indices.len() as i32;
    if n == 0 {
        return Vec::new();
    }
    let gap = 6.min((area.w() / (n * 6)).max(2));
    let cw = (area.w() - gap * (n - 1)) / n;
    indices
        .iter()
        .enumerate()
        .map(|(k, &slot_idx)| {
            let l = area.l + k as i32 * (cw + gap);
            let r = if k as i32 == n - 1 { area.r } else { l + cw };
            (slot_idx, BoxRc { l, t: area.t, r, b: area.b })
        })
        .collect()
}

fn dancer_slot_meta(slot_idx: usize) -> (&'static str, &'static str) {
    match slot_idx {
        0 => ("Idle", "Пауза"),
        1 => ("Groove", "Грув"),
        2 => ("Build-up", "Нараст."),
        3 => ("Pre-drop", "Преддроп"),
        _ => ("Drop", "Дроп"),
    }
}

unsafe fn pick_media_file(owner: HWND, title: &str, gif_only: bool) -> Option<std::path::PathBuf> {
    let filter_str = if gif_only {
        "GIF-анимации\0*.gif\0Все файлы\0*.*\0\0"
    } else {
        "Анимации и картинки\0*.gif;*.webp;*.png;*.jpg;*.jpeg;*.bmp\0GIF-анимации\0*.gif\0Все файлы\0*.*\0\0"
    };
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

        // Close button
        let close_fill = if cur.hover == HoverTarget::Close { PILL_HOVER } else { CARD_BG };
        fill_round(buf, uw, uh, lay.close_btn, close_fill, BORDER, sc(8));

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

        // Bottom subtle status chip in vertical rail
        let rail_badge = BoxRc {
            l: scale(12, cur.dpi),
            t: h - scale(34, cur.dpi),
            r: scale(RAIL_W - 12, cur.dpi),
            b: h - scale(12, cur.dpi),
        };
        fill_round(buf, uw, uh, rail_badge, CARD_BG, BORDER, sc(7));
        let status_dot_col = if ui::main_widget_rect().is_some() { ACCENT } else { TEXT_MUTED };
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
        }

        match cur.active_tab {
            0 => {
                // Hero mode selector card with corner L-brackets + geometric glyphs
                fill_round(buf, uw, uh, lay.mode_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.mode_card, cur.dpi);
                for (i, &m) in mode_vals.iter().enumerate() {
                    let on = !settings.adaptive_mood && settings.mode == m;
                    let hov = cur.hover == HoverTarget::Mode(i);
                    let fill = if on { ACCENT } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { ACCENT } else if hov { BORDER_STRONG } else { BORDER };
                    fill_round(buf, uw, uh, lay.modes[i], fill, bcol, sc(8));
                    let gcol = if on { TEXT_DARK } else { TEXT_PRI };
                    draw_mode_glyph(
                        buf,
                        uw,
                        uh,
                        i,
                        ((lay.modes[i].l + lay.modes[i].r) / 2, lay.modes[i].t + scale(18, cur.dpi)),
                        gcol,
                        cur.dpi,
                    );
                }
                let mdiv_y = lay.mode_card.t + scale(114, cur.dpi);
                for x in lay.tog_adaptive.l..=lay.tog_adaptive.r {
                    blend_px(buf, uw, uh, x, mdiv_y, BORDER, 0.72);
                }
                draw_toggle_anim(buf, uw, uh, lay.tog_adaptive, cur.tog_anim[14], cur.dpi);

                // 2-column Bento row: Atmosphere | Opacity
                fill_round(buf, uw, uh, lay.extras_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_atmosphere, cur.tog_anim[13], cur.dpi);
                fill_round(buf, uw, uh, lay.opacity_card, CARD_BG, BORDER, sc(12));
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
                        t: card.t + scale(56, cur.dpi),
                        r: card.r - scale(12, cur.dpi),
                        b: card.t + scale(82, cur.dpi),
                    };
                    draw_mini_spectrum(buf, uw, uh, strip, p, cov_cols, cur.dpi);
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
                    let entries = ui::dancer_library_entries();
                    let active_entry = active_custom_entry(&entries, settings.active_custom_hero_id.as_deref());
                    let is_builtin = active_entry.is_none();
                    let builtin_kinds = [DancerKind::Combo, DancerKind::Toothless, DancerKind::Breakdance];
                    for (i, &rc) in lay.dancer_builtins.iter().enumerate() {
                        let on = is_builtin && settings.dancer_kind == builtin_kinds[i];
                        let hov = cur.hover == HoverTarget::DancerBuiltin(i);
                        let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                        let bord = if on { BORDER_RIM } else { BORDER };
                        fill_round(buf, uw, uh, rc, fill, bord, sc(8));
                    }
                    let ds_hov = cur.hover == HoverTarget::DancerSideBtn;
                    fill_round(buf, uw, uh, lay.dancer_side_btn, if ds_hov { PILL_HOVER } else { PILL_BG }, if ds_hov { BORDER_RIM } else { BORDER }, sc(8));

                    let (page, pages) = clamped_hero_page(cur.hero_page, entries.len());
                    if pages > 1 {
                        let ph = cur.hover == HoverTarget::DancerPagePrev;
                        fill_round(buf, uw, uh, lay.dancer_page_prev, if ph { PILL_HOVER } else { PILL_BG }, if ph { BORDER_RIM } else { BORDER }, sc(6));
                        let nh = cur.hover == HoverTarget::DancerPageNext;
                        fill_round(buf, uw, uh, lay.dancer_page_next, if nh { PILL_HOVER } else { PILL_BG }, if nh { BORDER_RIM } else { BORDER }, sc(6));
                    }

                    for (i, &rc) in lay.dancer_add_btns.iter().enumerate() {
                        let hov = cur.hover == HoverTarget::DancerAddBtn(i);
                        let bord = if hov { ACCENT } else if i == 2 { BORDER_STRONG } else { BORDER };
                        fill_round(buf, uw, uh, rc, if hov { PILL_HOVER } else { PILL_BG }, bord, sc(7));
                    }

                    let start_idx = page * HEROES_PER_PAGE;
                    if entries.is_empty() {
                        fill_round(buf, uw, uh, lay.dancer_list_rows[0], CARD_BG, BORDER, sc(8));
                    } else {
                        for (vis_i, entry) in entries.iter().skip(start_idx).take(HEROES_PER_PAGE).enumerate() {
                            let rc = lay.dancer_list_rows[vis_i];
                            let on = settings.active_custom_hero_id.as_deref() == Some(entry.id.as_str());
                            let row_hov = cur.hover == HoverTarget::DancerHeroRow(vis_i);
                            let fill = if on { SOFT_ACTIVE } else if row_hov { PILL_HOVER } else { PILL_BG };
                            let bord = if on { BORDER_RIM } else { BORDER };
                            fill_round(buf, uw, uh, rc, fill, bord, sc(8));
                            if on {
                                fill_circle(
                                    buf,
                                    uw,
                                    uh,
                                    ((rc.l + scale(11, cur.dpi)) as f32, ((rc.t + rc.b) / 2) as f32),
                                    sc(2) + 0.5,
                                    ACCENT,
                                    ACCENT,
                                );
                            }
                            let (_, badge_rc, del_rc) = hero_row_parts(rc, cur.dpi);
                            let b_hov = cur.hover == HoverTarget::DancerHeroBadge(vis_i);
                            fill_round(buf, uw, uh, badge_rc, if b_hov { PILL_HOVER } else { CARD_BG }, if b_hov { ACCENT } else { BORDER }, sc(5));
                            let d_hov = cur.hover == HoverTarget::DancerHeroDel(vis_i);
                            fill_round(buf, uw, uh, del_rc, if d_hov { (64, 24, 28) } else { CARD_BG }, if d_hov { (180, 68, 76) } else { BORDER }, sc(5));
                        }
                    }

                    match active_entry.map(|e| e.mode) {
                        Some(CustomHeroMode::AlwaysLoop | CustomHeroMode::BpmSync) => {
                            let cur_mode = active_entry.map(|e| e.mode).unwrap_or(CustomHeroMode::AlwaysLoop);
                            for (i, &rc) in lay.dancer_single_modes.iter().enumerate() {
                                let on = (i == 0 && cur_mode == CustomHeroMode::AlwaysLoop)
                                    || (i == 1 && cur_mode == CustomHeroMode::BpmSync);
                                let hov = cur.hover == HoverTarget::DancerSingleMode(i);
                                let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                                let bord = if on { BORDER_RIM } else { BORDER };
                                fill_round(buf, uw, uh, rc, fill, bord, sc(8));
                            }
                            let rh = cur.hover == HoverTarget::DancerReplaceBtn;
                            fill_round(buf, uw, uh, lay.dancer_replace_btn, if rh { PILL_HOVER } else { PILL_BG }, if rh { ACCENT } else { BORDER }, sc(8));
                            let dp_hov = cur.hover == HoverTarget::DancerPackBtn;
                            let fold_rc = dancer_folder_btn_for(&lay, 1);
                            fill_round(buf, uw, uh, fold_rc, if dp_hov { PILL_HOVER } else { PILL_BG }, if dp_hov { BORDER_RIM } else { BORDER }, sc(8));
                        }
                        Some(CustomHeroMode::SlottedPack) => {
                            let scheme = active_entry.map(|e| e.scheme).unwrap_or(settings.dancer_slot_scheme);
                            for (i, &sc_rc) in lay.dancer_schemes.iter().enumerate() {
                                let on = scheme == DancerSlotScheme::ALL[i];
                                let hov = cur.hover == HoverTarget::DancerScheme(i);
                                let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                                let bord = if on { BORDER_RIM } else { BORDER };
                                fill_round(buf, uw, uh, sc_rc, fill, bord, sc(7));
                            }
                            let fcounts = ui::dancer_slot_frame_counts();
                            for (slot_idx, sr) in dancer_slot_rects(lay.dancer_slots_area, scheme) {
                                let loaded = fcounts[slot_idx] > 0;
                                let hov = cur.hover == HoverTarget::DancerSlot(slot_idx);
                                let fill = if loaded { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                                let bord = if hov { ACCENT } else if loaded { BORDER_RIM } else { BORDER };
                                fill_round(buf, uw, uh, sr, fill, bord, sc(9));
                                if loaded {
                                    fill_circle(
                                        buf,
                                        uw,
                                        uh,
                                        ((sr.r - scale(9, cur.dpi)) as f32, (sr.t + scale(9, cur.dpi)) as f32),
                                        sc(2) + 0.5,
                                        ACCENT,
                                        ACCENT,
                                    );
                                }
                            }
                            let sp_hov = cur.hover == HoverTarget::DancerSplitBtn;
                            fill_round(buf, uw, uh, lay.dancer_split_btn, if sp_hov { PILL_HOVER } else { PILL_BG }, if sp_hov { ACCENT } else { BORDER_STRONG }, sc(8));
                            let dp_hov = cur.hover == HoverTarget::DancerPackBtn;
                            fill_round(buf, uw, uh, lay.dancer_pack_btn, if dp_hov { PILL_HOVER } else { PILL_BG }, if dp_hov { BORDER_RIM } else { BORDER }, sc(8));
                            let dr_hov = cur.hover == HoverTarget::DancerReloadBtn;
                            fill_round(buf, uw, uh, lay.dancer_reload_btn, if dr_hov { PILL_HOVER } else { PILL_BG }, if dr_hov { BORDER_RIM } else { BORDER }, sc(8));
                        }
                        None => {
                            let dp_hov = cur.hover == HoverTarget::DancerPackBtn;
                            let fold_rc = dancer_folder_btn_for(&lay, 0);
                            fill_round(buf, uw, uh, fold_rc, if dp_hov { PILL_HOVER } else { PILL_BG }, if dp_hov { BORDER_RIM } else { BORDER }, sc(8));
                        }
                    }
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
                        let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                        let bcol = if on { BORDER_RIM } else { BORDER };
                        fill_round(buf, uw, uh, lay.stt_providers[i], fill, bcol, sc(8));
                    }
                    fill_round(buf, uw, uh, lay.key_status_rc, PILL_BG, BORDER, sc(8));
                    let phov = cur.hover == HoverTarget::PasteKeyBtn;
                    fill_round(buf, uw, uh, lay.paste_key_btn, if phov { PILL_HOVER } else { PILL_BG }, if phov { BORDER_RIM } else { BORDER }, sc(9));
                    let chov = cur.hover == HoverTarget::ClearKeyBtn;
                    fill_round(buf, uw, uh, lay.clear_key_btn, if chov { EXIT_BG_HOVER } else { EXIT_BG }, if chov { EXIT_BORDER_HOVER } else { EXIT_BORDER }, sc(8));
                }
            }
            4 => {
                // Source card + filter presets (secondary active hierarchy)
                fill_round(buf, uw, uh, lay.source_card, CARD_BG, BORDER, sc(12));
                let filters = [SourceFilter::Auto, SourceFilter::MusicOnly, SourceFilter::VideoOnly];
                for (i, &sf) in filters.iter().enumerate() {
                    let on = settings.source_filter == sf;
                    let hov = cur.hover == HoverTarget::SourcePreset(i);
                    let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                    let bcol = if on { BORDER_RIM } else { BORDER };
                    fill_round(buf, uw, uh, lay.source_presets[i], fill, bcol, sc(8));
                }
                let sh = cur.hover == HoverTarget::SourceBox;
                fill_round(buf, uw, uh, lay.source_box, if sh { PILL_HOVER } else { PILL_BG }, BORDER, sc(8));
                draw_toggle_anim(buf, uw, uh, lay.tog_media, cur.tog_anim[0], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_media_ctrl, cur.tog_anim[12], cur.dpi);

                // Window form card (Card | DynamicIsland | EdgeAura + corner L-brackets)
                fill_round(buf, uw, uh, lay.spatial_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.spatial_card, cur.dpi);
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
                        fill_round(buf, uw, uh, lay.reset_island_btn, if rh { PILL_HOVER } else { PILL_BG }, if rh { BORDER_RIM } else { BORDER }, sc(8));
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
                            let fill = if on { SOFT_ACTIVE } else if hov { PILL_HOVER } else { PILL_BG };
                            let bcol = if on { BORDER_RIM } else { BORDER };
                            fill_round(buf, uw, uh, lay.edge_presets[i], fill, bcol, sc(8));
                        }
                        draw_edge_preview(
                            buf,
                            uw,
                            uh,
                            lay.edge_preview_rc,
                            settings.edge_layout,
                            (settings.palette, cov_cols),
                            cur.dpi,
                        );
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

                // Window behavior card (3 toggles + secondary-styled FPS caps)
                fill_round(buf, uw, uh, lay.win_card, CARD_BG, BORDER, sc(12));
                draw_toggle_anim(buf, uw, uh, lay.tog_mini, cur.tog_anim[1], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_topmost, cur.tog_anim[2], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_autohide, cur.tog_anim[11], cur.dpi);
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

                let ehov = cur.hover == HoverTarget::ExitBtn;
                fill_round(
                    buf,
                    uw,
                    uh,
                    lay.exit_btn,
                    if ehov { EXIT_BG_HOVER } else { EXIT_BG },
                    if ehov { EXIT_BORDER_HOVER } else { EXIT_BORDER },
                    sc(8),
                );
            }
            5 => {
                // Hotkeys tab: grouped rows + individual keycap chips + quiet conflict dot
                fill_round(buf, uw, uh, lay.hk_top_card, CARD_BG, BORDER, sc(12));
                draw_corner_ticks(buf, uw, uh, lay.hk_top_card, cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_global, cur.tog_anim[19], cur.dpi);
                draw_toggle_anim(buf, uw, uh, lay.tog_hk_fs, cur.tog_anim[20], cur.dpi);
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
                            BoxRc { l: rc.l - scale(4, cur.dpi), t: rc.t, r: rc.r + scale(4, cur.dpi), b: rc.b },
                            if cap { SOFT_ACTIVE } else { PILL_BG },
                            if cap { BORDER_RIM } else { BORDER },
                            sc(6),
                        );
                    }
                    if cap {
                        let pill = BoxRc {
                            l: rc.r - scale(140, cur.dpi),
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
                            fill_circle(
                                buf,
                                uw,
                                uh,
                                ((left_edge - scale(9, cur.dpi)) as f32, (rc.t + rc.b) as f32 * 0.5),
                                sc(3),
                                EXIT_BORDER_HOVER,
                                EXIT_BORDER_HOVER,
                            );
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

        let rail_lbl = if ui::main_widget_rect().is_some() { "Виджет актив." } else { "Виджет скрыт" };
        draw_text(
            surf.dc,
            cur.font_small,
            rail_lbl,
            RECT {
                left: scale(30, cur.dpi),
                top: h - scale(34, cur.dpi),
                right: scale(RAIL_W - 14, cur.dpi),
                bottom: h - scale(12, cur.dpi),
            },
            TEXT_MUTED,
            DT_LEFT | DT_END_ELLIPSIS,
        );

        // Shared live track banner text on Tabs 0 & 1
        if cur.active_tab == 0 || cur.active_tab == 1 {
            let chip_l = lay.live_card.r - scale(86, cur.dpi);
            draw_text(
                surf.dc,
                cur.font_semi,
                &media_title,
                RECT {
                    left: lay.live_card.l + scale(54, cur.dpi),
                    top: lay.live_card.t + scale(9, cur.dpi),
                    right: chip_l - scale(8, cur.dpi),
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
                    right: chip_l - scale(8, cur.dpi),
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
                    draw_text(
                        surf.dc,
                        if on { cur.font_semi } else { cur.font_small },
                        m.label(),
                        RECT { left: mr.l + 2, top: mr.t + scale(28, cur.dpi), right: mr.r - 2, bottom: mr.b - scale(4, cur.dpi) },
                        if on { TEXT_DARK } else { TEXT_PRI },
                        DT_CENTER | DT_END_ELLIPSIS,
                    );
                }
                draw_text(surf.dc, cur.font_small, settings.mode.desc(), lay.mode_desc_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_reg, "Авто (смена каждые 15 с)", RECT { left: lay.tog_adaptive.l, top: lay.tog_adaptive.t, right: lay.tog_adaptive.r - scale(48, cur.dpi), bottom: lay.tog_adaptive.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                let ad_status = ui::auto_status_label();
                draw_text(surf.dc, cur.font_mono, &ad_status, lay.adaptive_sub_rc.to_rect(), if settings.adaptive_mood { TEXT_PRI } else { TEXT_MUTED }, DT_LEFT | DT_END_ELLIPSIS);

                // Bento 2-column row: Atmosphere | Opacity
                draw_text(surf.dc, cur.font_small, "Атмосфера", RECT { left: lay.extras_card.l + scale(12, cur.dpi), top: lay.extras_card.t + scale(8, cur.dpi), right: lay.extras_card.r - scale(12, cur.dpi), bottom: lay.extras_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Микропогода", RECT { left: lay.tog_atmosphere.l, top: lay.tog_atmosphere.t, right: lay.tog_atmosphere.r - scale(42, cur.dpi), bottom: lay.tog_atmosphere.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Пыль и частицы в такт треку", RECT { left: lay.extras_card.l + scale(12, cur.dpi), top: lay.tog_atmosphere.b + scale(4, cur.dpi), right: lay.extras_card.r - scale(12, cur.dpi), bottom: lay.extras_card.b - scale(14, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);

                draw_text(surf.dc, cur.font_small, "Прозрачность окна", RECT { left: lay.opacity_card.l + scale(12, cur.dpi), top: lay.opacity_card.t + scale(8, cur.dpi), right: lay.opacity_card.r - scale(12, cur.dpi), bottom: lay.opacity_card.t + scale(26, cur.dpi) }, TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_title, &format!("{}%", settings.opacity_pct), lay.opacity_lbl_rc.to_rect(), TEXT_PRI, DT_LEFT);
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

                draw_text(surf.dc, cur.font_small, "Танцор в углу", RECT { left: lay.dancer_card.l + scale(12, cur.dpi), top: lay.dancer_card.t + scale(6, cur.dpi), right: lay.dancer_card.r - scale(12, cur.dpi), bottom: lay.dancer_card.t + scale(24, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_reg, "Показать Танцора", RECT { left: lay.tog_dancer.l, top: lay.tog_dancer.t, right: lay.tog_dancer.r - scale(48, cur.dpi), bottom: lay.tog_dancer.b }, TEXT_PRI, DT_LEFT);
                if settings.dancer_mode {
                    let entries = ui::dancer_library_entries();
                    let active_entry = active_custom_entry(&entries, settings.active_custom_hero_id.as_deref());
                    let is_builtin = active_entry.is_none();
                    let builtin_kinds = [DancerKind::Combo, DancerKind::Toothless, DancerKind::Breakdance];
                    let builtin_lbls = ["Комбо", "Беззубик", "Кот-брейк"];
                    for (i, &rc) in lay.dancer_builtins.iter().enumerate() {
                        let on = is_builtin && settings.dancer_kind == builtin_kinds[i];
                        draw_text(
                            surf.dc,
                            if on { cur.font_semi } else { cur.font_small },
                            builtin_lbls[i],
                            rc.to_rect(),
                            if on { TEXT_PRI } else { TEXT_MUTED },
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                    }
                    let side_lbl = match settings.dancer_side {
                        DancerSide::Right => "Угол: прав.",
                        DancerSide::Left => "Угол: лев.",
                    };
                    draw_text(surf.dc, cur.font_small, side_lbl, lay.dancer_side_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);

                    let lib_lbl = format!("Мои GIF ({}) — отдельно от базы", entries.len());
                    draw_text(surf.dc, cur.font_small, &lib_lbl, lay.dancer_lib_lbl_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                    let (page, pages) = clamped_hero_page(cur.hero_page, entries.len());
                    if pages > 1 {
                        draw_text(surf.dc, cur.font_small, "‹", lay.dancer_page_prev.to_rect(), TEXT_PRI, DT_CENTER);
                        draw_text(surf.dc, cur.font_mono, &format!("{}/{}", page + 1, pages), lay.dancer_page_lbl_rc.to_rect(), TEXT_MUTED, DT_CENTER);
                        draw_text(surf.dc, cur.font_small, "›", lay.dancer_page_next.to_rect(), TEXT_PRI, DT_CENTER);
                    }

                    let add_lbls = ["+ Обычная", "+ По BPM", "+ Авто", "+ Пак"];
                    for (i, &rc) in lay.dancer_add_btns.iter().enumerate() {
                        draw_text(surf.dc, cur.font_small, add_lbls[i], rc.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                    }

                    if entries.is_empty() {
                        draw_text(
                            surf.dc,
                            cur.font_small,
                            "Список пуст — добавьте свою GIF выше (база не перезапишется)",
                            lay.dancer_list_rows[0].to_rect(),
                            TEXT_MUTED,
                            DT_CENTER | DT_END_ELLIPSIS,
                        );
                    } else {
                        let start_idx = page * HEROES_PER_PAGE;
                        for (vis_i, entry) in entries.iter().skip(start_idx).take(HEROES_PER_PAGE).enumerate() {
                            let rc = lay.dancer_list_rows[vis_i];
                            let on = settings.active_custom_hero_id.as_deref() == Some(entry.id.as_str());
                            let (sel_rc, badge_rc, del_rc) = hero_row_parts(rc, cur.dpi);
                            let name_rc = RECT {
                                left: sel_rc.l + scale(if on { 20 } else { 10 }, cur.dpi),
                                top: sel_rc.t,
                                right: sel_rc.r,
                                bottom: sel_rc.b,
                            };
                            draw_text(
                                surf.dc,
                                if on { cur.font_semi } else { cur.font_small },
                                &entry.name,
                                name_rc,
                                if on { TEXT_PRI } else { TEXT_MUTED },
                                DT_LEFT | DT_END_ELLIPSIS,
                            );
                            draw_text(
                                surf.dc,
                                cur.font_mono,
                                entry.mode.short_badge(entry.scheme),
                                badge_rc.to_rect(),
                                TEXT_PRI,
                                DT_CENTER | DT_END_ELLIPSIS,
                            );
                            draw_text(surf.dc, cur.font_small, "×", del_rc.to_rect(), TEXT_MUTED, DT_CENTER);
                        }
                    }

                    let (_, split_busy, split_msg) = dancer::split_status_snapshot();
                    let default_hint = match active_entry.map(|e| e.mode) {
                        Some(CustomHeroMode::AlwaysLoop) => {
                            let fc = ui::dancer_main_frame_count();
                            let fold_rc = dancer_folder_btn_for(&lay, 1);
                            draw_text(surf.dc, cur.font_semi, "Обычная", lay.dancer_single_modes[0].to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, "По BPM", lay.dancer_single_modes[1].to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, &format!("Заменить ({fc} кд.)"), lay.dancer_replace_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, "Папка", fold_rc.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            "Играет ровно во время трека и останавливается на паузе"
                        }
                        Some(CustomHeroMode::BpmSync) => {
                            let fc = ui::dancer_main_frame_count();
                            let fold_rc = dancer_folder_btn_for(&lay, 1);
                            draw_text(surf.dc, cur.font_small, "Обычная", lay.dancer_single_modes[0].to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_semi, "По BPM", lay.dancer_single_modes[1].to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, &format!("Заменить ({fc} кд.)"), lay.dancer_replace_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, "Папка", fold_rc.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            "Подстраивает скорость под BPM и останавливается на паузе"
                        }
                        Some(CustomHeroMode::SlottedPack) => {
                            let scheme = active_entry.map(|e| e.scheme).unwrap_or(settings.dancer_slot_scheme);
                            draw_text(surf.dc, cur.font_small, "Схема состояний выбранного пака", lay.dancer_scheme_lbl_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                            for (i, &sc) in DancerSlotScheme::ALL.iter().enumerate() {
                                let on = scheme == sc;
                                draw_text(
                                    surf.dc,
                                    if on { cur.font_semi } else { cur.font_small },
                                    sc.label(),
                                    lay.dancer_schemes[i].to_rect(),
                                    if on { TEXT_PRI } else { TEXT_MUTED },
                                    DT_CENTER | DT_END_ELLIPSIS,
                                );
                            }
                            let fcounts = ui::dancer_slot_frame_counts();
                            let mut active_loaded = 0usize;
                            for (slot_idx, sr) in dancer_slot_rects(lay.dancer_slots_area, scheme) {
                                let (title, sub) = dancer_slot_meta(slot_idx);
                                let fc = fcounts[slot_idx];
                                if fc > 0 {
                                    active_loaded += 1;
                                }
                                draw_text(surf.dc, cur.font_semi, title, RECT { left: sr.l + 4, top: sr.t + scale(5, cur.dpi), right: sr.r - 4, bottom: sr.t + scale(22, cur.dpi) }, TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                                draw_text(surf.dc, cur.font_small, sub, RECT { left: sr.l + 4, top: sr.t + scale(22, cur.dpi), right: sr.r - 4, bottom: sr.t + scale(39, cur.dpi) }, TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
                                let badge = if fc > 0 { format!("{fc} кд.") } else { "Выбрать".to_string() };
                                draw_text(surf.dc, cur.font_mono, &badge, RECT { left: sr.l + 3, top: sr.t + scale(40, cur.dpi), right: sr.r - 3, bottom: sr.b - scale(4, cur.dpi) }, if fc > 0 { TEXT_PRI } else { TEXT_MUTED }, DT_CENTER | DT_END_ELLIPSIS);
                            }
                            let split_lbl = if split_busy {
                                "Анализ…".to_string()
                            } else {
                                format!("Автонарезка ({} сл.)", scheme.slot_count())
                            };
                            draw_text(surf.dc, cur.font_small, &split_lbl, lay.dancer_split_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, "Папка", lay.dancer_pack_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            let total_slots = scheme.slot_count();
                            let d_reload_lbl = if active_loaded == 0 {
                                "Обновить".to_string()
                            } else {
                                format!("{active_loaded}/{total_slots} · ↻")
                            };
                            draw_text(surf.dc, cur.font_small, &d_reload_lbl, lay.dancer_reload_btn.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            "ЛКМ по карточке — выбрать GIF · ПКМ — очистить · Авто — анализ движения"
                        }
                        None => {
                            let fold_rc = dancer_folder_btn_for(&lay, 0);
                            draw_text(surf.dc, cur.font_small, "Активна база (Беззубик / Кот). Свои GIF хранятся отдельно.", lay.dancer_info_rc.to_rect(), TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                            draw_text(surf.dc, cur.font_small, "Папка", fold_rc.to_rect(), TEXT_PRI, DT_CENTER | DT_END_ELLIPSIS);
                            "Выберите GIF из списка или добавьте новый кнопками выше"
                        }
                    };
                    let status_line = if split_msg.is_empty() {
                        default_hint
                    } else {
                        split_msg.as_str()
                    };
                    draw_text(surf.dc, cur.font_small, status_line, lay.dancer_status_rc.to_rect(), if split_msg.is_empty() { TEXT_MUTED } else { TEXT_PRI }, DT_LEFT | DT_END_ELLIPSIS);
                } else {
                    draw_text(surf.dc, cur.font_small, "Включите, чтобы выбрать базу или свой список GIF", RECT { left: lay.dancer_builtins[0].l, top: lay.dancer_builtins[0].t, right: lay.dancer_side_btn.r, bottom: lay.dancer_builtins[0].b }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
                }

                draw_text(surf.dc, cur.font_small, "Подсказка", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(7, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(23, cur.dpi) }, TEXT_PRI, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "«Авто» анализирует движение кадров и сам раскладывает их по слотам.", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(25, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(42, cur.dpi) }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                draw_text(surf.dc, cur.font_small, "Обычные и BPM GIF останавливаются вместе с паузой песни.", RECT { left: lay.heroes_tip_card.l + scale(12, cur.dpi), top: lay.heroes_tip_card.t + scale(42, cur.dpi), right: lay.heroes_tip_card.r - scale(12, cur.dpi), bottom: lay.heroes_tip_card.t + scale(58, cur.dpi) }, TEXT_MUTED, DT_LEFT | DT_END_ELLIPSIS);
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
                            TEXT_PRI,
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
                                TEXT_PRI,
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
                        TEXT_PRI,
                        DT_CENTER,
                    );
                    let on_f = settings.fs_fps_cap == cap;
                    draw_text(
                        surf.dc,
                        if on_f { cur.font_semi } else { cur.font_reg },
                        cap.label(),
                        lay.fs_fps_btns[i].to_rect(),
                        TEXT_PRI,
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

                draw_text(surf.dc, cur.font_small, "Воспроизведение", lay.hk_hdr0_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                draw_text(surf.dc, cur.font_small, "Визуал и окно", lay.hk_hdr1_rc.to_rect(), TEXT_MUTED, DT_LEFT);
                for (i, &rc) in lay.hk_rows.iter().enumerate() {
                    let action = HotkeyAction::ALL[i];
                    let cap = cur.capturing_hk == i as i32;
                    let bind = settings.hotkeys.bind(action);
                    let st_reg = ui::hotkey_status(action);
                    if cap {
                        draw_text(surf.dc, cur.font_small, action.label(), RECT { left: rc.l, top: rc.t, right: rc.r - scale(148, cur.dpi), bottom: rc.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
                        draw_text(
                            surf.dc,
                            cur.font_mono,
                            "Клавиша / мышь…",
                            RECT { left: rc.r - scale(140, cur.dpi), top: rc.t + scale(2, cur.dpi), right: rc.r, bottom: rc.b - scale(2, cur.dpi) },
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
                        let label_r = if matches!(st_reg, RegStatus::Conflict | RegStatus::UnsafeBlocked) {
                            left_edge - scale(18, cur.dpi)
                        } else {
                            left_edge - scale(8, cur.dpi)
                        };
                        draw_text(surf.dc, cur.font_small, action.label(), RECT { left: rc.l, top: rc.t, right: label_r.max(rc.l + 40), bottom: rc.b }, TEXT_PRI, DT_LEFT | DT_END_ELLIPSIS);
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
                draw_text(surf.dc, cur.font_small, "Клавиша / мышь (ПКМ, СКМ, 4, 5) · Esc — отмена · Del — выкл", lay.hk_hint_rc.to_rect(), TEXT_MUTED, DT_CENTER | DT_END_ELLIPSIS);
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

    // Live-refresh the live track header (Tabs 0 & 1) and Cover palette card even when unfocused
    if cur.active_tab == 0 || cur.active_tab == 1 {
        let (mt, ma, mp) = ui::current_media_summary();
        let mh = media_hash(&mt, &ma, mp);
        if mh != cur.last_media_hash {
            cur.last_media_hash = mh;
            needs_paint = true;
        }
    }
    if cur.active_tab == 1 {
        let cov_now = ui::current_cover_colors();
        if cov_now != cur.last_cover_rgb {
            cur.last_cover_rgb = cov_now;
            needs_paint = true;
        }
    }
    if cur.drag == DragTarget::None && cur.dock_glow > 0.01 {
        cur.dock_glow = (cur.dock_glow - dt * 2.2).max(0.0);
        needs_paint = true;
    }

    // Live-refresh the Updates tab when background GitHub check/download advances
    let upd_rev = updater::state_rev();
    if upd_rev != cur.last_update_rev {
        cur.last_update_rev = upd_rev;
        if cur.active_tab == 6 {
            needs_paint = true;
        }
    }

    // Live-refresh the Heroes tab when background auto-split completes or status changes
    let pending_id = dancer::take_pending_activate_id();
    if dancer::take_split_reload() || pending_id.is_some() {
        let _ = ui::reload_dancer_library(pending_id.as_deref());
        needs_paint = true;
    }
    let (split_rev, _, _) = dancer::split_status_snapshot();
    if split_rev != cur.last_split_rev {
        cur.last_split_rev = split_rev;
        if cur.active_tab == 2 {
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
                let entries = ui::dancer_library_entries();
                let active_entry = active_custom_entry(&entries, settings.active_custom_hero_id.as_deref());
                let (page, pages) = clamped_hero_page(cur.hero_page, entries.len());
                let rows_vis = entries.len().saturating_sub(page * HEROES_PER_PAGE).min(HEROES_PER_PAGE);
                let vis = VisibleFlags {
                    joker_on: settings.joker_mode,
                    dancer_on: settings.dancer_mode,
                    dancer_scheme: active_entry.map(|e| e.scheme).unwrap_or(settings.dancer_slot_scheme),
                    dancer_view: dancer_view_code(active_entry),
                    dancer_rows_vis: rows_vis,
                    dancer_has_pages: pages > 1,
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
                    if c.active_tab != i {
                        c.active_tab = i;
                        c.win_h = scale(base_h_for_tab(i), c.dpi);
                    }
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
                        let builtin_kinds = [DancerKind::Combo, DancerKind::Toothless, DancerKind::Breakdance];
                        for (i, &rc) in lay.dancer_builtins.iter().enumerate() {
                            if rc.contains(x, y) {
                                ui::select_builtin_dancer(builtin_kinds[i]);
                                dancer::set_pack_status(String::new());
                                sync_settings_ui();
                                return 0;
                            }
                        }
                        if lay.dancer_side_btn.contains(x, y) {
                            ui::toggle_dancer_side();
                            sync_settings_ui();
                            return 0;
                        }
                        let entries = ui::dancer_library_entries();
                        let (page, pages) = clamped_hero_page(cur.hero_page, entries.len());
                        if pages > 1 {
                            if lay.dancer_page_prev.contains(x, y) {
                                let mut c = st();
                                c.hero_page = page.saturating_sub(1);
                                c.dirty = true;
                                set_st(c);
                                return 0;
                            }
                            if lay.dancer_page_next.contains(x, y) {
                                let mut c = st();
                                c.hero_page = (page + 1).min(pages - 1);
                                c.dirty = true;
                                set_st(c);
                                return 0;
                            }
                        }
                        for (i, &rc) in lay.dancer_add_btns.iter().enumerate() {
                            if rc.contains(x, y) {
                                match i {
                                    0 => {
                                        if let Some(path) = pick_media_file(hwnd, "Добавить обычный GIF", false) {
                                            match ui::add_single_custom_hero(&path, CustomHeroMode::AlwaysLoop) {
                                                Ok(msg) => {
                                                    let new_len = ui::dancer_library_entries().len();
                                                    let mut c = st();
                                                    c.hero_page = new_len.saturating_sub(1) / HEROES_PER_PAGE;
                                                    c.dirty = true;
                                                    set_st(c);
                                                    dancer::set_pack_status(msg);
                                                }
                                                Err(err) => dancer::set_pack_status(err),
                                            }
                                            sync_settings_ui();
                                        }
                                    }
                                    1 => {
                                        if let Some(path) = pick_media_file(hwnd, "Добавить GIF с привязкой к BPM", false) {
                                            match ui::add_single_custom_hero(&path, CustomHeroMode::BpmSync) {
                                                Ok(msg) => {
                                                    let new_len = ui::dancer_library_entries().len();
                                                    let mut c = st();
                                                    c.hero_page = new_len.saturating_sub(1) / HEROES_PER_PAGE;
                                                    c.dirty = true;
                                                    set_st(c);
                                                    dancer::set_pack_status(msg);
                                                }
                                                Err(err) => dancer::set_pack_status(err),
                                            }
                                            sync_settings_ui();
                                        }
                                    }
                                    2 => {
                                        let scheme = settings.dancer_slot_scheme;
                                        let title = format!("Выберите GIF для автонарезки ({} сл.)", scheme.slot_count());
                                        if let Some(path) = pick_media_file(hwnd, &title, true) {
                                            dancer::auto_split_new_hero_async(path, scheme);
                                            sync_settings_ui();
                                        }
                                    }
                                    _ => {
                                        match ui::create_custom_slotted_hero(settings.dancer_slot_scheme) {
                                            Ok(msg) => {
                                                let new_len = ui::dancer_library_entries().len();
                                                let mut c = st();
                                                c.hero_page = new_len.saturating_sub(1) / HEROES_PER_PAGE;
                                                c.dirty = true;
                                                set_st(c);
                                                dancer::set_pack_status(msg);
                                            }
                                            Err(err) => dancer::set_pack_status(err),
                                        }
                                        sync_settings_ui();
                                    }
                                }
                                return 0;
                            }
                        }

                        let start_idx = page * HEROES_PER_PAGE;
                        for (vis_i, entry) in entries.iter().skip(start_idx).take(HEROES_PER_PAGE).enumerate() {
                            let rc = lay.dancer_list_rows[vis_i];
                            if rc.contains(x, y) {
                                let (_, badge_rc, del_rc) = hero_row_parts(rc, cur.dpi);
                                if del_rc.contains(x, y) {
                                    match ui::delete_custom_hero(&entry.id) {
                                        Ok(msg) => {
                                            let rem = ui::dancer_library_entries().len();
                                            let (np, _) = clamped_hero_page(cur.hero_page, rem);
                                            let mut c = st();
                                            c.hero_page = np;
                                            c.dirty = true;
                                            set_st(c);
                                            dancer::set_pack_status(msg);
                                        }
                                        Err(err) => dancer::set_pack_status(err),
                                    }
                                } else if badge_rc.contains(x, y) && entry.mode != CustomHeroMode::SlottedPack {
                                    match ui::set_custom_hero_mode(&entry.id, entry.mode.toggle_single()) {
                                        Ok(msg) => dancer::set_pack_status(msg),
                                        Err(err) => dancer::set_pack_status(err),
                                    }
                                } else {
                                    ui::select_custom_hero(&entry.id);
                                    dancer::set_pack_status(String::new());
                                }
                                sync_settings_ui();
                                return 0;
                            }
                        }

                        let active_entry = active_custom_entry(&entries, settings.active_custom_hero_id.as_deref());
                        match active_entry.map(|e| e.mode) {
                            Some(CustomHeroMode::AlwaysLoop | CustomHeroMode::BpmSync) => {
                                let aid = active_entry.map(|e| e.id.as_str()).unwrap_or("");
                                for (i, &rc) in lay.dancer_single_modes.iter().enumerate() {
                                    if rc.contains(x, y) {
                                        let m = if i == 0 { CustomHeroMode::AlwaysLoop } else { CustomHeroMode::BpmSync };
                                        match ui::set_custom_hero_mode(aid, m) {
                                            Ok(msg) => dancer::set_pack_status(msg),
                                            Err(err) => dancer::set_pack_status(err),
                                        }
                                        sync_settings_ui();
                                        return 0;
                                    }
                                }
                                if lay.dancer_replace_btn.contains(x, y) {
                                    if let Some(path) = pick_media_file(hwnd, "Заменить GIF", false) {
                                        match ui::replace_active_single_gif(&path) {
                                            Ok(msg) => dancer::set_pack_status(msg),
                                            Err(err) => dancer::set_pack_status(err),
                                        }
                                        sync_settings_ui();
                                    }
                                    return 0;
                                }
                                if dancer_folder_btn_for(&lay, 1).contains(x, y) {
                                    ui::open_active_dancer_folder();
                                    return 0;
                                }
                            }
                            Some(CustomHeroMode::SlottedPack) => {
                                let scheme = active_entry.map(|e| e.scheme).unwrap_or(settings.dancer_slot_scheme);
                                let aid = active_entry.map(|e| e.id.clone()).unwrap_or_default();
                                for (i, &sc_rc) in lay.dancer_schemes.iter().enumerate() {
                                    if sc_rc.contains(x, y) {
                                        ui::set_dancer_slot_scheme(DancerSlotScheme::ALL[i]);
                                        sync_settings_ui();
                                        return 0;
                                    }
                                }
                                for (slot_idx, sr) in dancer_slot_rects(lay.dancer_slots_area, scheme) {
                                    if sr.contains(x, y) {
                                        let (slot_title, _) = dancer_slot_meta(slot_idx);
                                        let title = format!("Выберите GIF для слота {slot_title}");
                                        if let Some(path) = pick_media_file(hwnd, &title, false) {
                                            match ui::assign_active_hero_slot(slot_idx, &path) {
                                                Ok(msg) => dancer::set_pack_status(msg),
                                                Err(err) => dancer::set_pack_status(err),
                                            }
                                            sync_settings_ui();
                                        }
                                        return 0;
                                    }
                                }
                                if lay.dancer_split_btn.contains(x, y) {
                                    let title = format!("Выберите GIF для автонарезки ({} сл.)", scheme.slot_count());
                                    if let Some(path) = pick_media_file(hwnd, &title, true) {
                                        dancer::auto_split_existing_hero_async(aid, path, scheme);
                                        sync_settings_ui();
                                    }
                                    return 0;
                                }
                                if lay.dancer_pack_btn.contains(x, y) {
                                    ui::open_active_dancer_folder();
                                    return 0;
                                }
                                if lay.dancer_reload_btn.contains(x, y) {
                                    let cnt = ui::reload_dancer_library(None);
                                    dancer::set_pack_status(format!("Перезагружено: {cnt} файл."));
                                    sync_settings_ui();
                                    return 0;
                                }
                            }
                            None => {
                                if dancer_folder_btn_for(&lay, 0).contains(x, y) {
                                    ui::open_active_dancer_folder();
                                    return 0;
                                }
                            }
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
        WM_MOUSEWHEEL => {
            let cur = st();
            if cur.active_tab == 2 {
                let entries = ui::dancer_library_entries();
                let (page, pages) = clamped_hero_page(cur.hero_page, entries.len());
                if pages > 1 {
                    let delta = ((wparam >> 16) as u16) as i16;
                    let next = if delta > 0 {
                        page.saturating_sub(1)
                    } else {
                        (page + 1).min(pages - 1)
                    };
                    if next != page {
                        let mut c = st();
                        c.hero_page = next;
                        c.dirty = true;
                        set_st(c);
                    }
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_RBUTTONDOWN => {
            if st().capturing_hk >= 0 {
                finish_hotkey_capture(HotkeyBind::new(read_mods(), VK_RBUTTON as u32));
                return 0;
            }
            let cur = st();
            if cur.active_tab == 2 {
                let x = (lparam as i32) as i16 as i32;
                let y = ((lparam >> 16) as i32) as i16 as i32;
                let lay = TabLayout::compute(cur.win_w, cur.win_h, cur.dpi);
                let (settings, _) = ui::current_settings_and_sources();
                if settings.dancer_mode {
                    let entries = ui::dancer_library_entries();
                    if let Some(entry) = active_custom_entry(&entries, settings.active_custom_hero_id.as_deref()) {
                        if entry.mode == CustomHeroMode::SlottedPack {
                            for (slot_idx, sr) in dancer_slot_rects(lay.dancer_slots_area, entry.scheme) {
                                if sr.contains(x, y) {
                                    match ui::clear_active_hero_slot(slot_idx) {
                                        Ok(msg) => dancer::set_pack_status(msg),
                                        Err(err) => dancer::set_pack_status(err),
                                    }
                                    sync_settings_ui();
                                    return 0;
                                }
                            }
                        }
                    }
                }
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
        base_h_for_tab(0),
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
    let win_h = scale(base_h_for_tab(0), dpi);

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
        last_split_rev: dancer::split_status_snapshot().0,
        hero_page: 0,
        capturing_hk: -1,
        dock_side: DockSide::None,
        dock_glow: 0.0,
        last_media_hash: 0,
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
        let lay_for = |tab: usize| {
            let h = scale(base_h_for_tab(tab), 96);
            (h, TabLayout::compute(w, h, 96))
        };
        let center = |r: BoxRc| ((r.l + r.r) / 2, (r.t + r.b) / 2);
        let all_on = VisibleFlags {
            joker_on: true,
            dancer_on: true,
            dancer_scheme: DancerSlotScheme::Slots4,
            dancer_view: 2,
            dancer_rows_vis: 2,
            dancer_has_pages: true,
            lyrics_on: true,
            stt_on: true,
            form: WindowForm::DynamicIsland,
            update_ready: true,
        };
        let all_off = VisibleFlags {
            joker_on: false,
            dancer_on: false,
            dancer_scheme: DancerSlotScheme::Slots4,
            dancer_view: 0,
            dancer_rows_vis: 0,
            dancer_has_pages: false,
            lyrics_on: false,
            stt_on: false,
            form: WindowForm::Card,
            update_ready: false,
        };

        let (h0, lay0) = lay_for(0);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, -10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, w + 10, 20), HoverTarget::None);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, 4, 4), HoverTarget::None);
        let (cx, cy) = center(lay0.close_btn);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, cx, cy), HoverTarget::Close);
        let (tx, ty) = center(lay0.tabs[3]);
        assert_eq!(hit_hover(&lay0, 0, all_on, w, h0, tx, ty), HoverTarget::Tab(3));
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
        let (dkx, dky) = center(lay2.dancer_builtins[1]);
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, dkx, dky), HoverTarget::DancerBuiltin(1));
        assert_eq!(hit_hover(&lay2, 2, all_off, w, h2, dkx, dky), HoverTarget::None);
        let (ax, ay) = center(lay2.dancer_add_btns[2]);
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, ax, ay), HoverTarget::DancerAddBtn(2));
        let (_, badge_rc, del_rc) = hero_row_parts(lay2.dancer_list_rows[0], 96);
        let (bx, by) = center(badge_rc);
        let (rx, ry) = center(del_rc);
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, bx, by), HoverTarget::DancerHeroBadge(0));
        assert_eq!(hit_hover(&lay2, 2, all_on, w, h2, rx, ry), HoverTarget::DancerHeroDel(0));

        let (h3, lay3) = lay_for(3);
        let (ox, oy) = center(lay3.offset_box);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, ox, oy), HoverTarget::OffsetBox);
        assert_eq!(hit_hover(&lay3, 3, all_off, w, h3, ox, oy), HoverTarget::None);
        let (p0x, p0y) = center(lay3.stt_providers[0]);
        assert_eq!(hit_hover(&lay3, 3, all_on, w, h3, p0x, p0y), HoverTarget::SttProvider(0));
        assert_eq!(hit_hover(&lay3, 3, all_off, w, h3, p0x, p0y), HoverTarget::None);

        let (h4, lay4) = lay_for(4);
        let (fmx, fmy) = center(lay4.forms[2]);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, fmx, fmy), HoverTarget::Form(2));
        let (rix, riy) = center(lay4.reset_island_btn);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, rix, riy), HoverTarget::ResetIslandBtn);
        assert_eq!(hit_hover(&lay4, 4, all_off, w, h4, rix, riy), HoverTarget::None);
        let (ex, ey) = center(lay4.exit_btn);
        assert_eq!(hit_hover(&lay4, 4, all_on, w, h4, ex, ey), HoverTarget::ExitBtn);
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
    }

    #[test]
    fn settings_layouts_fit_and_never_overlap() {
        for dpi in [96, 120, 144] {
            let w = scale(BASE_W, dpi);

            let h0 = scale(base_h_for_tab(0), dpi);
            let lay0 = TabLayout::compute(w, h0, dpi);
            let tab0 = [
                ("close", lay0.close_btn),
                ("tab_bar", lay0.tab_bar),
                ("live_card", lay0.live_card),
                ("mode0", lay0.modes[0]),
                ("mode1", lay0.modes[1]),
                ("mode2", lay0.modes[2]),
                ("mode3", lay0.modes[3]),
                ("mode4", lay0.modes[4]),
                ("mode_desc", lay0.mode_desc_rc),
                ("tog_adaptive", lay0.tog_adaptive),
                ("adaptive_sub", lay0.adaptive_sub_rc),
                ("tog_atmosphere", lay0.tog_atmosphere),
                ("opacity_lbl", lay0.opacity_lbl_rc),
                ("slider", lay0.slider_rect),
            ];
            for (n, r) in tab0 {
                assert_in_bounds(r, w, h0, n);
            }
            assert_no_overlaps(&tab0);

            let h1 = scale(base_h_for_tab(1), dpi);
            let lay1 = TabLayout::compute(w, h1, dpi);
            let tab1 = [
                ("close", lay1.close_btn),
                ("tab_bar", lay1.tab_bar),
                ("live_card", lay1.live_card),
                ("pal0", lay1.pals[0]),
                ("pal1", lay1.pals[1]),
                ("pal2", lay1.pals[2]),
                ("pal3", lay1.pals[3]),
                ("pal4", lay1.pals[4]),
                ("pal5", lay1.pals[5]),
                ("pal_hint", lay1.pal_hint_rc),
            ];
            for (n, r) in tab1 {
                assert_in_bounds(r, w, h1, n);
            }
            assert_no_overlaps(&tab1);

            let h2 = scale(base_h_for_tab(2), dpi);
            let lay2 = TabLayout::compute(w, h2, dpi);
            let tab2 = [
                ("close", lay2.close_btn),
                ("tab_bar", lay2.tab_bar),
                ("tog_joker", lay2.tog_joker),
                ("joker_desc", lay2.joker_desc_rc),
                ("joker_pack", lay2.joker_pack_btn),
                ("joker_reload", lay2.joker_reload_btn),
                ("tog_dancer", lay2.tog_dancer),
                ("builtin0", lay2.dancer_builtins[0]),
                ("builtin1", lay2.dancer_builtins[1]),
                ("builtin2", lay2.dancer_builtins[2]),
                ("dancer_side", lay2.dancer_side_btn),
                ("lib_lbl", lay2.dancer_lib_lbl_rc),
                ("page_prev", lay2.dancer_page_prev),
                ("page_lbl", lay2.dancer_page_lbl_rc),
                ("page_next", lay2.dancer_page_next),
                ("add0", lay2.dancer_add_btns[0]),
                ("add1", lay2.dancer_add_btns[1]),
                ("add2", lay2.dancer_add_btns[2]),
                ("add3", lay2.dancer_add_btns[3]),
                ("row0", lay2.dancer_list_rows[0]),
                ("row1", lay2.dancer_list_rows[1]),
                ("row2", lay2.dancer_list_rows[2]),
                ("row3", lay2.dancer_list_rows[3]),
                ("dancer_scheme_lbl", lay2.dancer_scheme_lbl_rc),
                ("dancer_scheme0", lay2.dancer_schemes[0]),
                ("dancer_scheme1", lay2.dancer_schemes[1]),
                ("dancer_scheme2", lay2.dancer_schemes[2]),
                ("dancer_slots", lay2.dancer_slots_area),
                ("dancer_split", lay2.dancer_split_btn),
                ("dancer_pack", lay2.dancer_pack_btn),
                ("dancer_reload", lay2.dancer_reload_btn),
                ("dancer_status", lay2.dancer_status_rc),
                ("tip", lay2.heroes_tip_card),
            ];
            for (n, r) in tab2 {
                assert_in_bounds(r, w, h2, n);
            }
            assert_no_overlaps(&tab2);
            let single_insp = [
                ("single0", lay2.dancer_single_modes[0]),
                ("single1", lay2.dancer_single_modes[1]),
                ("replace", lay2.dancer_replace_btn),
            ];
            for (n, r) in single_insp {
                assert_in_bounds(r, w, h2, n);
            }
            assert_no_overlaps(&single_insp);
            for scheme in DancerSlotScheme::ALL {
                let srects = dancer_slot_rects(lay2.dancer_slots_area, scheme);
                assert_eq!(srects.len(), scheme.slot_count());
                let named: Vec<(&str, BoxRc)> = srects.iter().map(|&(_, rc)| ("slot", rc)).collect();
                for &(_, rc) in &srects {
                    assert_in_bounds(rc, w, h2, "dancer_slot");
                }
                assert_no_overlaps(&named);
            }

            let h3 = scale(base_h_for_tab(3), dpi);
            let lay3 = TabLayout::compute(w, h3, dpi);
            let tab3 = [
                ("close", lay3.close_btn),
                ("tab_bar", lay3.tab_bar),
                ("tog_lyrics", lay3.tog_lyrics),
                ("lyrics_desc", lay3.lyrics_desc_rc),
                ("tog_living_lyrics", lay3.tog_living_lyrics),
                ("offset_box", lay3.offset_box),
                ("tog_silero_vad", lay3.tog_silero_vad),
                ("tog_stt", lay3.tog_stt),
                ("stt_desc", lay3.stt_desc_rc),
                ("stt_prov0", lay3.stt_providers[0]),
                ("stt_prov1", lay3.stt_providers[1]),
                ("key_status", lay3.key_status_rc),
                ("paste_key", lay3.paste_key_btn),
                ("clear_key", lay3.clear_key_btn),
                ("intel_status", lay3.intel_status_rc),
            ];
            for (n, r) in tab3 {
                assert_in_bounds(r, w, h3, n);
            }
            assert_no_overlaps(&tab3);

            let h4 = scale(base_h_for_tab(4), dpi);
            let lay4 = TabLayout::compute(w, h4, dpi);
            let tab4 = [
                ("close", lay4.close_btn),
                ("tab_bar", lay4.tab_bar),
                ("src_p0", lay4.source_presets[0]),
                ("src_p1", lay4.source_presets[1]),
                ("src_p2", lay4.source_presets[2]),
                ("src", lay4.source_box),
                ("tog_media", lay4.tog_media),
                ("tog_media_ctrl", lay4.tog_media_ctrl),
                ("form0", lay4.forms[0]),
                ("form1", lay4.forms[1]),
                ("form2", lay4.forms[2]),
                ("form_desc", lay4.form_desc_rc),
                ("edge_lbl", lay4.edge_lbl_rc),
                ("edge_p0", lay4.edge_presets[0]),
                ("edge_p1", lay4.edge_presets[1]),
                ("edge_p2", lay4.edge_presets[2]),
                ("edge_preview", lay4.edge_preview_rc),
                ("edge_int_lbl", lay4.edge_int_lbl_rc),
                ("edge_int_sl", lay4.edge_int_slider),
                ("edge_h_lbl", lay4.edge_h_lbl_rc),
                ("edge_h_sl", lay4.edge_h_slider),
                ("tog_mini", lay4.tog_mini),
                ("tog_top", lay4.tog_topmost),
                ("tog_autohide", lay4.tog_autohide),
                ("desk_fps_lbl", lay4.desk_fps_lbl),
                ("desk_fps0", lay4.desk_fps_btns[0]),
                ("desk_fps1", lay4.desk_fps_btns[1]),
                ("desk_fps2", lay4.desk_fps_btns[2]),
                ("desk_fps3", lay4.desk_fps_btns[3]),
                ("fs_fps_lbl", lay4.fs_fps_lbl),
                ("fs_fps0", lay4.fs_fps_btns[0]),
                ("fs_fps1", lay4.fs_fps_btns[1]),
                ("fs_fps2", lay4.fs_fps_btns[2]),
                ("fs_fps3", lay4.fs_fps_btns[3]),
                ("exit", lay4.exit_btn),
            ];
            for (n, r) in tab4 {
                assert_in_bounds(r, w, h4, n);
            }
            assert_no_overlaps(&tab4);

            let h5 = scale(base_h_for_tab(5), dpi);
            let lay5 = TabLayout::compute(w, h5, dpi);
            let tab5 = [
                ("close", lay5.close_btn),
                ("tab_bar", lay5.tab_bar),
                ("tog_hk_global", lay5.tog_hk_global),
                ("tog_hk_fs", lay5.tog_hk_fs),
                ("tog_hk_safe", lay5.tog_hk_safe),
                ("hk_hdr0", lay5.hk_hdr0_rc),
                ("hk_hdr1", lay5.hk_hdr1_rc),
                ("hk0", lay5.hk_rows[0]),
                ("hk1", lay5.hk_rows[1]),
                ("hk2", lay5.hk_rows[2]),
                ("hk3", lay5.hk_rows[3]),
                ("hk4", lay5.hk_rows[4]),
                ("hk5", lay5.hk_rows[5]),
                ("hk6", lay5.hk_rows[6]),
                ("hk7", lay5.hk_rows[7]),
                ("hk8", lay5.hk_rows[8]),
                ("hk9", lay5.hk_rows[9]),
                ("hk_reset", lay5.hk_reset_btn),
                ("hk_hint", lay5.hk_hint_rc),
            ];
            for (n, r) in tab5 {
                assert_in_bounds(r, w, h5, n);
            }
            assert_no_overlaps(&tab5);

            let h6 = scale(base_h_for_tab(6), dpi);
            let lay6 = TabLayout::compute(w, h6, dpi);
            let tab6 = [
                ("close", lay6.close_btn),
                ("tab_bar", lay6.tab_bar),
                ("upd_ver", lay6.update_ver_rc),
                ("upd_status", lay6.update_status_rc),
                ("upd_notes", lay6.update_notes_rc),
                ("upd_prog", lay6.update_prog_rc),
                ("upd_check", lay6.update_check_btn),
                ("upd_install", lay6.update_install_btn),
                ("upd_open", lay6.update_open_btn),
                ("upd_hint", lay6.update_hint_rc),
            ];
            for (n, r) in tab6 {
                assert_in_bounds(r, w, h6, n);
            }
            assert_no_overlaps(&tab6);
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
