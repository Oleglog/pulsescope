use crate::audio::AudioCapture;
use crate::bridge::{BridgeSnapshot, MediaBridge};
use crate::dancer::{self, CustomHeroEntry, DancerLibrary, DancerState};
use crate::dsp::{SpectrumAnalyzer, FFT_SIZE};
use crate::hotkeys::{HotkeyAction, HotkeyManager, HotkeysConfig, RegStatus};
use crate::icon::create_tray_icon;
use crate::joker::JokerState;
use crate::lyrics::{LyricStructure, LyricsMonitor, LyricsWindow};
use crate::media::{is_music_player, MediaCommand, MediaInfo, MediaMonitor, RepeatMode};
use crate::music_ai::{MusicAi, MusicMood};
use crate::render::{
    apply_rounded_alpha_premul_with_text_rows, blend_px, blend_px_q8,
    composite_karaoke_mask_premul_scaled_u8, composite_karaoke_mask_u8,
    composite_text_mask_premul_scaled_u8, composite_text_mask_u8, draw_edge_aura_controls,
    draw_edge_subtitle_scrim, draw_status_dot, draw_vertical_volume_popup,
    draw_volume_hud_pill, edge_aura_capsule_rect, edge_aura_gear_rect, edge_aura_media_rects,
    edge_aura_ribbon_max_h, edge_aura_title_row_y, edge_aura_top_row_y, edge_aura_volume_rect,
    gear_button_rect, island_controls_shift_x, media_next_rect, media_play_rect, media_prev_rect,
    media_repeat_rect, media_volume_rect, mini_button_rect, render_frame_pixels_with_crossfade,
    sd_round_rect, shift_btn_rect_x, show_edge_aura_time, vol_frac_from_y, vol_popup_size,
    vol_popup_track_y, BtnRect, FrameView, FxState, HoverButton, KaraokeMaskSpec,
    ScaledKaraokeMaskSpec, ScaledTextMaskSpec, SubtitleScrimSpec, TextMaskSpec, VizAiFx,
    VolumeHudPillSpec, VolumePopupSpec,
};
use crate::scene_pack::ScenePreset;
use crate::scenes::{
    blend_premul_px, blend_premul_px_q8, draw_edge_aura_progress_bar, draw_instrumental_bloom,
    draw_instrumental_bloom_ex, edge_aura_progress_rect, edge_aura_seek_ms, progress_bar_rect,
    timeline_seek_ms, BloomSpec, ProgressBarSpec,
};
use crate::settings_ui;
use crate::theme::{
    lerp_rgb, AppSettings, CustomColors, DancerSide, EdgeLayoutPreset, FpsCap, Palette,
    PaletteKind, SourceFilter, VizMode, WindowForm,
};
use crate::track_intel::{normalize_track_key, TrackGuidance, TrackMemoryStore};
use crate::volume::{VolumeBackend, VolumeController};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, ScreenToClient,
    SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FF_MODERN, FIXED_PITCH, FW_BOLD,
    FW_SEMIBOLD, HBITMAP, HDC, HFONT,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateWaitableTimerExW, SetWaitableTimer};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorPos, GetDesktopWindow,
    GetForegroundWindow, GetShellWindow, GetSystemMetrics, GetWindow, GetWindowLongPtrW,
    GetWindowRect, IsIconic, IsWindowVisible, LoadCursorW, MsgWaitForMultipleObjects,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage,
    UpdateLayeredWindow, UpdateLayeredWindowIndirect, WaitMessage, CS_DBLCLKS,
    EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, GWL_EXSTYLE, GW_HWNDPREV, HICON, HMENU, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    MA_NOACTIVATE, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PM_REMOVE,
    RI_MOUSE_WHEEL, SM_CXSCREEN, SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RIGHTBUTTON, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_HOTKEY, WM_INPUT, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETTINGCHANGE, WHEEL_DELTA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

pub const WM_SHOW_WIDGET: u32 = WM_APP + 2;
pub const WINDOW_CLASS_NAME: &str = "PulseScopeMainClass";

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_FS_RECHECK: u32 = WM_APP + 3;
const BASE_WIDTH: i32 = 660;
const BASE_HEIGHT: i32 = 250;
const MINI_WIDTH: i32 = 340;
const MINI_HEIGHT: i32 = 116;
const MIN_WIDTH: i32 = 280;
const MIN_HEIGHT: i32 = 104;

const ID_TRAY_TOGGLE: usize = 1001;
const ID_TRAY_MINI: usize = 1002;
const ID_TRAY_SETTINGS: usize = 1003;
const ID_TRAY_FORM: usize = 1006;
const ID_TRAY_EXIT: usize = 1099;
const VOL_POPUP_CLASS: &str = "PulseScopeVolumePopup";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    None,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragAction {
    None,
    GrabJoker,
    GrabDancer(usize),
    VolumePopup,
    Seek { is_edge: bool },
    Move { grab_x: i32, grab_y: i32, start_x: i32, start_y: i32 },
    Resize {
        edge: ResizeEdge,
        grab_x: i32,
        grab_y: i32,
        start_x: i32,
        start_y: i32,
        start_w: i32,
        start_h: i32,
    },
}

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
    lyrics: LyricsMonitor,
    media_info: MediaInfo,
    lyric_window: LyricsWindow,
    lyric_trans: f32,
    lyric_out_prev: String,
    lyric_out_cur: String,
    available_sources: Vec<String>,
    analyzer: SpectrumAnalyzer,
    music_ai: MusicAi,
    volume: VolumeController,
    bridge: MediaBridge,
    hotkey_mgr: HotkeyManager,
    volume_level: f32,
    volume_muted: bool,
    volume_hud_timer: f32,
    vol_target_pid: Option<u32>,
    vol_target_app: String,
    repeat_seek_cd: f32,
    vol_popup_anim: f32,
    vol_popup_grace: f32,
    vol_popup_visible: bool,
    vol_popup_pos: (i32, i32, i32, i32),
    vol_popup_surface: Option<DibSurface>,
    vol_popup_scratch: Option<DibSurface>,
    track_memory: TrackMemoryStore,
    track_memory_dirty: bool,
    last_mem_record: Instant,
    last_mem_save: Instant,
    cached_lyric_struct: LyricStructure,
    cached_lyric_rev: u64,
    cached_track_artist: String,
    cached_track_title: String,
    cached_track_key: String,
    last_guidance_at: Instant,
    cached_guidance: TrackGuidance,
    last_mir_track_key: String,
    last_mir_pos_ms: u64,
    last_media_rev: u64,
    last_media_filter: (String, SourceFilter),
    last_mir_enabled: bool,
    cached_monitor: Option<(RECT, RECT)>,
    cached_edge_monitor: Option<(RECT, RECT)>,
    last_mon_check: Instant,
    edge_presented_geom: (i32, i32, i32, i32),
    prev_edge_dirty_top: usize,
    edge_surface_clean: bool,
    mir_scratch: Vec<f32>,
    last_click_through: Option<bool>,
    last_no_activate: Option<bool>,
    raw_wheel_registered: bool,
    last_present: Instant,
    force_redraw: bool,
    idle_settled: bool,
    prev_win_geom: (i32, i32, i32, i32),
    prev_cover_snap: [[u8; 3]; 3],
    prev_media_key: (String, String, bool, u64, RepeatMode),
    prev_media_pos_sec: u64,
    prev_vol_key: (u32, bool),
    prev_hover_key: (bool, HoverButton, Option<i32>),
    fx: FxState,
    joker: JokerState,
    dancers: Vec<DancerState>,
    dancer_library: DancerLibrary,
    joker_pack_count: usize,
    cover_f32: [[f32; 3]; 3],
    viz_ai_fx: VizAiFx,
    island_expand: f32,
    island_hover_delay: f32,
    tooltip_hover_btn: HoverButton,
    tooltip_timer: f32,
    edge_aura_h: f32,
    last_seek_send: Instant,
    timeline_hover: f32,
    timeline_hover_x: Option<i32>,
    instrumental_fade: f32,
    adaptive_mode_override: Option<VizMode>,
    adaptive_crossfade: Option<(VizMode, f32)>,
    crossfade_buf: Vec<u32>,
    form_morph: Option<FormMorph>,
    morph_canvas: Option<DibSurface>,
    morph_canvas_clean: bool,
    auto_timer_sec: f32,
    collision_cd: f32,
    samples: [f32; FFT_SIZE],
    settings: AppSettings,
    settings_path: PathBuf,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    card_clamped_from: Option<(i32, i32)>,
    normal_size: (i32, i32),
    surface: Option<DibSurface>,
    text_scratch: Option<DibSurface>,
    visible: bool,
    fs_hidden: bool,
    fs_active: bool,
    last_fs_check: Instant,
    hovered: bool,
    hover_anim: f32,
    hover_btn: HoverButton,
    drag: DragAction,
    last_drag_tick: Instant,
    active_audio: bool,
    last_tick: Instant,
    tray_icon: HICON,
    font_title: HFONT,
    font_lyric_active: HFONT,
    font_lyric_side: HFONT,
    font_mono: HFONT,
}

impl AppState {
    fn active_bridge(&self) -> Option<BridgeSnapshot> {
        self.bridge.active_tab(
            &self.media_info.app_name,
            &self.media_info.title,
            self.settings.source_filter,
        )
    }

    fn show_repeat_now(&self) -> bool {
        is_music_player(&self.media_info.app_name)
            || self.active_bridge().is_some_and(|b| b.can_repeat)
    }

    fn effective_repeat_mode(&self) -> RepeatMode {
        if let Some(b) = self.active_bridge().filter(|b| b.can_repeat) {
            b.repeat_mode
        } else {
            self.media_info.repeat_mode
        }
    }

    fn set_volume_level(&mut self, level: f32) {
        let (lvl, m) = if let Some(b) = self.active_bridge() {
            self.bridge.set_volume(&b.tab_id, level)
        } else {
            self.volume.set_level(level)
        };
        self.volume_level = lvl;
        self.volume_muted = m;
    }

    fn adjust_volume(&mut self, delta: f32) {
        let (lvl, m) = if let Some(b) = self.active_bridge() {
            self.bridge
                .adjust_volume(&b.tab_id, delta)
                .unwrap_or_else(|| self.volume.adjust(delta))
        } else {
            self.volume.adjust(delta)
        };
        self.volume_level = lvl;
        self.volume_muted = m;
    }

    fn toggle_volume_mute(&mut self) {
        let (lvl, m) = if let Some(b) = self.active_bridge() {
            self.bridge
                .toggle_mute(&b.tab_id)
                .unwrap_or_else(|| self.volume.toggle_mute())
        } else {
            self.volume.toggle_mute()
        };
        self.volume_level = lvl;
        self.volume_muted = m;
    }

    fn send_cycle_repeat(&mut self) {
        if let Some(b) = self.active_bridge().filter(|b| b.can_repeat) {
            if self.bridge.toggle_repeat(&b.tab_id) {
                return;
            }
        }
        let target = if self.media_info.app_name.is_empty() {
            None
        } else {
            Some(self.media_info.app_name.clone())
        };
        self.media_monitor
            .send_command(MediaCommand::CycleRepeat, target);
    }

    fn new() -> Self {
        let settings_path = AppSettings::default_path();
        let mut settings = AppSettings::load_from_path(&settings_path);
        let audio = AudioCapture::start_loopback();
        audio.set_mir_enabled(true);
        let volume = VolumeController::start();
        let (volume_level, volume_muted) = volume.snapshot();
        let track_memory = TrackMemoryStore::load_default();
        let mut music_ai = MusicAi::with_config(settings.music_ai.clone());
        music_ai.reset_track();
        let mut joker = JokerState::new();
        joker.set_switch_config(settings.joker_switch.clone());
        let joker_pack_count = joker.reload_custom_pack();
        let dancer_library = dancer::load_library();
        let mut dancers = Vec::new();
        rebuild_dancers_vec(&mut settings, &dancer_library, &mut dancers);
        let def_cov = CustomColors::default();
        let cover_f32 = [
            [def_cov.stop_a.0 as f32, def_cov.stop_a.1 as f32, def_cov.stop_a.2 as f32],
            [def_cov.stop_b.0 as f32, def_cov.stop_b.1 as f32, def_cov.stop_b.2 as f32],
            [def_cov.stop_c.0 as f32, def_cov.stop_c.1 as f32, def_cov.stop_c.2 as f32],
        ];
        let now = Instant::now();
        let past_now = now
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap_or(now);
        Self {
            audio,
            media_monitor: MediaMonitor::start(),
            lyrics: LyricsMonitor::start(),
            media_info: MediaInfo::default(),
            lyric_window: LyricsWindow::default(),
            lyric_trans: 1.0,
            lyric_out_prev: String::new(),
            lyric_out_cur: String::new(),
            available_sources: Vec::new(),
            analyzer: SpectrumAnalyzer::new(),
            music_ai,
            volume,
            bridge: {
                crate::bridge::set_enabled(settings.bridge_enabled);
                crate::bridge::set_token(&settings.bridge_token);
                crate::player_volume::set_minimize_temp_restore(settings.minimize_temp_restore);
                MediaBridge::start()
            },
            hotkey_mgr: HotkeyManager::new(),
            volume_level,
            volume_muted,
            volume_hud_timer: 0.0,
            vol_target_pid: None,
            vol_target_app: String::new(),
            repeat_seek_cd: 0.0,
            vol_popup_anim: 0.0,
            vol_popup_grace: 0.0,
            vol_popup_visible: false,
            vol_popup_pos: (0, 0, 0, 0),
            vol_popup_surface: None,
            vol_popup_scratch: None,
            track_memory,
            track_memory_dirty: false,
            last_mem_record: now,
            last_mem_save: now,
            cached_lyric_struct: LyricStructure::default(),
            cached_lyric_rev: 0,
            cached_track_artist: String::new(),
            cached_track_title: String::new(),
            cached_track_key: String::new(),
            last_guidance_at: past_now,
            cached_guidance: TrackGuidance::default(),
            last_mir_track_key: String::new(),
            last_mir_pos_ms: 0,
            last_media_rev: u64::MAX,
            last_media_filter: (settings.preferred_source.clone(), settings.source_filter),
            last_mir_enabled: true,
            cached_monitor: None,
            cached_edge_monitor: None,
            last_mon_check: past_now,
            edge_presented_geom: (0, 0, 0, 0),
            prev_edge_dirty_top: 0,
            edge_surface_clean: false,
            mir_scratch: Vec::with_capacity(4096),
            last_click_through: None,
            last_no_activate: None,
            raw_wheel_registered: false,
            last_present: past_now,
            force_redraw: true,
            idle_settled: false,
            prev_win_geom: (0, 0, 0, 0),
            prev_cover_snap: [[0; 3]; 3],
            prev_media_key: (String::new(), String::new(), false, 0, RepeatMode::Off),
            prev_media_pos_sec: u64::MAX,
            prev_vol_key: (0, false),
            prev_hover_key: (false, HoverButton::None, None),
            fx: FxState::new(),
            joker,
            dancers,
            dancer_library,
            joker_pack_count,
            cover_f32,
            viz_ai_fx: VizAiFx::default(),
            island_expand: 0.0,
            island_hover_delay: 0.0,
            tooltip_hover_btn: HoverButton::None,
            tooltip_timer: 0.0,
            edge_aura_h: 18.0,
            last_seek_send: now,
            timeline_hover: 0.0,
            timeline_hover_x: None,
            instrumental_fade: 0.0,
            adaptive_mode_override: None,
            adaptive_crossfade: None,
            crossfade_buf: Vec::new(),
            form_morph: None,
            morph_canvas: None,
            morph_canvas_clean: false,
            auto_timer_sec: 0.0,
            collision_cd: 0.0,
            samples: [0.0; FFT_SIZE],
            settings,
            settings_path,
            win_x: 200,
            win_y: 200,
            win_w: BASE_WIDTH,
            win_h: BASE_HEIGHT,
            card_clamped_from: None,
            normal_size: (BASE_WIDTH, BASE_HEIGHT),
            surface: None,
            text_scratch: None,
            visible: true,
            fs_hidden: false,
            fs_active: false,
            last_fs_check: now,
            hovered: false,
            hover_anim: 0.0,
            hover_btn: HoverButton::None,
            drag: DragAction::None,
            last_drag_tick: now,
            active_audio: false,
            last_tick: now,
            tray_icon: ptr::null_mut(),
            font_title: ptr::null_mut(),
            font_lyric_active: ptr::null_mut(),
            font_lyric_side: ptr::null_mut(),
            font_mono: ptr::null_mut(),
        }
    }

    fn save(&mut self) {
        self.force_redraw = true;
        self.idle_settled = false;
        let _ = self.settings.save_to_path(&self.settings_path);
    }

    fn cover_colors_smooth(&self) -> CustomColors {
        let to_rgb = |c: [f32; 3]| -> (u8, u8, u8) {
            (
                c[0].round().clamp(0.0, 255.0) as u8,
                c[1].round().clamp(0.0, 255.0) as u8,
                c[2].round().clamp(0.0, 255.0) as u8,
            )
        };
        CustomColors {
            stop_a: to_rgb(self.cover_f32[0]),
            stop_b: to_rgb(self.cover_f32[1]),
            stop_c: to_rgb(self.cover_f32[2]),
        }
    }
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
    static MAIN_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static VOL_POPUP_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static DPI_CELL: Cell<i32> = const { Cell::new(96) };
    static FG_EVENT_HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(ptr::null_mut()) };
    static MIN_EVENT_HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(ptr::null_mut()) };
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if (event == EVENT_SYSTEM_FOREGROUND || event == EVENT_SYSTEM_MINIMIZEEND)
        && id_object == 0
        && id_child == 0
    {
        let main = MAIN_HWND.with(Cell::get);
        if !main.is_null() {
            PostMessageW(main, WM_FS_RECHECK, 0, 0);
        }
    }
}

fn with_state<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP_STATE.with(|cell| cell.borrow_mut().as_mut().map(f))
}

fn main_hwnd() -> HWND {
    MAIN_HWND.with(Cell::get)
}

mod geometry;
use geometry::*;
mod morph;
use morph::*;


fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn current_settings_and_sources() -> (AppSettings, Vec<String>) {
    with_state(|s| (s.settings.clone(), s.available_sources.clone())).unwrap_or_default()
}

pub fn save_settings() {
    with_state(|s| s.save());
}


pub fn set_mode(mode: VizMode) {
    with_state(|s| {
        let prev = if s.settings.adaptive_mood {
            s.adaptive_mode_override.unwrap_or(s.settings.mode)
        } else {
            s.settings.mode
        };
        if prev != mode {
            s.adaptive_crossfade = Some((prev, 1.0));
        }
        s.settings.mode = mode;
        s.settings.adaptive_mood = false;
        s.adaptive_mode_override = None;
        s.auto_timer_sec = 0.0;
        s.save();
    });
}

pub fn set_scene_preset(preset: ScenePreset) {
    with_state(|s| {
        s.settings.scene_preset = preset;
        s.force_redraw = true;
        s.save();
    });
}

pub fn set_bridge_enabled(enabled: bool) {
    crate::bridge::set_enabled(enabled);
    with_state(|s| {
        s.settings.bridge_enabled = enabled;
        s.save();
    });
}

pub fn set_minimize_temp_restore(enabled: bool) {
    crate::player_volume::set_minimize_temp_restore(enabled);
    with_state(|s| {
        s.settings.minimize_temp_restore = enabled;
        s.save();
    });
}

pub fn retry_lyrics_search() {
    with_state(|s| {
        s.lyrics.retry_current_track();
        s.force_redraw = true;
    });
}

pub fn open_extension_folder() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let ext_dir = dir.join("browser-extension");
            if ext_dir.is_dir() {
                let _ = std::process::Command::new("explorer").arg(&ext_dir).spawn();
                return;
            }
        }
    }
    let cwd_ext = std::path::PathBuf::from("browser-extension");
    if cwd_ext.is_dir() {
        let _ = std::process::Command::new("explorer").arg(&cwd_ext).spawn();
        return;
    }
    crate::updater::open_releases_page();
}


fn monitor_work_and_width(hwnd: HWND) -> (RECT, i32) {
    unsafe {
        if !hwnd.is_null() {
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if !mon.is_null() {
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(mon, &mut mi) != 0 {
                    return (mi.rcWork, (mi.rcMonitor.right - mi.rcMonitor.left).max(320));
                }
            }
        }
        let sw = GetSystemMetrics(SM_CXSCREEN).max(320);
        let sh = GetSystemMetrics(SM_CYSCREEN).max(240);
        (RECT { left: 0, top: 0, right: sw, bottom: sh }, sw)
    }
}

fn cancel_form_morph(s: &mut AppState) {
    let had_morph = s.form_morph.take().is_some();
    if let Some(old) = s.morph_canvas.take() {
        unsafe { old.destroy() };
    }
    s.morph_canvas_clean = false;
    if had_morph {
        s.edge_surface_clean = false;
        s.prev_edge_dirty_top = 0;
        s.edge_presented_geom = (0, 0, 0, 0);
        s.force_redraw = true;
        s.idle_settled = false;
    }
}

fn resolve_form_monitors(hwnd: HWND, s: &AppState) -> ((RECT, RECT), (RECT, RECT)) {
    let fallback = s.cached_monitor.unwrap_or_else(|| unsafe {
        if !hwnd.is_null() {
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if !mon.is_null() {
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(mon, &mut mi) != 0 {
                    return (mi.rcWork, mi.rcMonitor);
                }
            }
        }
        let sw = GetSystemMetrics(SM_CXSCREEN).max(320);
        let sh = GetSystemMetrics(SM_CYSCREEN).max(240);
        let rc = RECT { left: 0, top: 0, right: sw, bottom: sh };
        (rc, rc)
    });
    let edge = s.cached_edge_monitor.unwrap_or_else(|| {
        if s.settings.edge_monitor_index.is_some() {
            let mons = enumerate_monitors();
            resolve_edge_monitor(&mons, s.settings.edge_monitor_index, fallback)
        } else {
            fallback
        }
    });
    (fallback, edge)
}

fn target_form_geometry(
    s: &AppState,
    form: WindowForm,
    fallback_mon: (RECT, RECT),
    edge_mon: (RECT, RECT),
    dpi: i32,
) -> (FormRect, (i32, i32, i32, i32)) {
    let (work, mon_rc) = fallback_mon;
    let mon_w = (mon_rc.right - mon_rc.left).max(320);
    let scale_f = dpi.max(72) as f32 / 96.0;
    match form {
        WindowForm::EdgeAura => {
            let (ework, emon_rc) = edge_mon;
            let edge_bounds = if s.fs_active { emon_rc } else { ework };
            let base_h = s.settings.edge_height_px as i32;
            let rib_h = scale(base_h, dpi);
            let subs_active = s.settings.edge_show_subtitles && s.settings.show_lyrics;
            let total_h = edge_aura_total_height(base_h, subs_active, dpi);
            let win_w = (edge_bounds.right - edge_bounds.left).max(200);
            let win_x = edge_bounds.left;
            let win_y = edge_bounds.bottom - total_h;
            let vis = FormRect::from_i32(win_x, edge_bounds.bottom - rib_h, win_w, rib_h, 0.0);
            (vis, (win_x, win_y, win_w, total_h))
        }
        WindowForm::DynamicIsland => {
            let bounds = if s.fs_active { mon_rc } else { work };
            let coll_w = scale(268, dpi);
            let coll_h = scale(42, dpi);
            let default_cx = bounds.left + (bounds.right - bounds.left) / 2;
            let default_y = bounds.top + scale(10, dpi);
            let (cx, ay) = s.settings.island_pos.unwrap_or((default_cx, default_y));
            let win_x = (cx - coll_w / 2)
                .clamp(bounds.left + 8, (bounds.right - coll_w - 8).max(bounds.left + 8));
            let win_y =
                ay.clamp(bounds.top + 8, (bounds.bottom - coll_h - 8).max(bounds.top + 8));
            let rad = (coll_h as f32 * 0.48).min(24.0 * scale_f);
            let vis = FormRect::from_i32(win_x, win_y, coll_w, coll_h, rad);
            (vis, (win_x, win_y, coll_w, coll_h))
        }
        WindowForm::Card => {
            let def_sz = (scale(BASE_WIDTH, dpi), scale(BASE_HEIGHT, dpi));
            let base_sz = if is_stretched_card_size(s.normal_size.0, s.normal_size.1, mon_w, dpi) {
                def_sz
            } else {
                s.normal_size
            };
            let (gx, gy, gw, gh) =
                sanitize_card_geom(s.settings.card_geom, work, mon_w, dpi, base_sz);
            let rad = (18.0 * scale_f).min((gw.min(gh) as f32) * 0.45);
            let vis = FormRect::from_i32(gx, gy, gw, gh, rad);
            (vis, (gx, gy, gw, gh))
        }
    }
}

struct FormSnapshot {
    rect: FormRect,
    pixels: Vec<u32>,
    size: (usize, usize),
    is_edge: bool,
}

fn current_visual_snapshot(s: &AppState, dpi: i32) -> Option<FormSnapshot> {
    let scale_f = dpi.max(72) as f32 / 96.0;
    if let (Some(morph), Some(canvas)) = (s.form_morph.as_ref(), s.morph_canvas.as_ref()) {
        if canvas.w > 0 && canvas.h > 0 && !canvas.bits.is_null() {
            let cur_rect = morph.sample_rect();
            let cw = canvas.w as usize;
            let ch = canvas.h as usize;
            let slice = unsafe { std::slice::from_raw_parts(canvas.bits, cw * ch) };
            let (px, pw, ph) = capture_subrect_from_canvas(
                slice,
                cw,
                ch,
                (morph.union_rc.0, morph.union_rc.1),
                cur_rect,
            );
            if !px.is_empty() {
                return Some(FormSnapshot {
                    rect: cur_rect,
                    pixels: px,
                    size: (pw, ph),
                    is_edge: false,
                });
            }
        }
    }
    let surf = s.surface.as_ref()?;
    if surf.w <= 0 || surf.h <= 0 || surf.bits.is_null() {
        return None;
    }
    let sw = surf.w as usize;
    let sh = surf.h as usize;
    let slice = unsafe { std::slice::from_raw_parts(surf.bits, sw * sh) };
    match s.settings.window_form {
        WindowForm::EdgeAura => {
            let rib_h = (s.edge_aura_h.round() as usize).clamp(12, sh);
            let crop_y0 = sh - rib_h;
            let (px, pw, ph) = capture_from_pixels(slice, sw, sh, crop_y0, rib_h);
            if px.is_empty() {
                return None;
            }
            let rect = FormRect::from_i32(
                s.win_x,
                s.win_y + crop_y0 as i32,
                s.win_w,
                rib_h as i32,
                0.0,
            );
            Some(FormSnapshot {
                rect,
                pixels: px,
                size: (pw, ph),
                is_edge: true,
            })
        }
        WindowForm::DynamicIsland => {
            let (px, pw, ph) = capture_from_pixels(slice, sw, sh, 0, sh);
            if px.is_empty() {
                return None;
            }
            let rad = (s.win_h as f32 * 0.48).min(24.0 * scale_f);
            let rect = FormRect::from_i32(s.win_x, s.win_y, s.win_w, s.win_h, rad);
            Some(FormSnapshot {
                rect,
                pixels: px,
                size: (pw, ph),
                is_edge: false,
            })
        }
        WindowForm::Card => {
            let (px, pw, ph) = capture_from_pixels(slice, sw, sh, 0, sh);
            if px.is_empty() {
                return None;
            }
            let rad = (18.0 * scale_f).min((s.win_w.min(s.win_h) as f32) * 0.45);
            let rect = FormRect::from_i32(s.win_x, s.win_y, s.win_w, s.win_h, rad);
            Some(FormSnapshot {
                rect,
                pixels: px,
                size: (pw, ph),
                is_edge: false,
            })
        }
    }
}

pub fn set_window_form(form: WindowForm) {
    let hwnd = main_hwnd();
    let dpi = DPI_CELL.with(Cell::get);
    let scale_f = dpi.max(72) as f32 / 96.0;
    let glow_pad = (3.0 * scale_f).ceil() as i32;
    let (_, mon_w) = monitor_work_and_width(hwnd);
    with_state(|s| {
        let prev_form = s.settings.window_form;
        if prev_form == form && s.form_morph.is_none() {
            return;
        }
        let want_morph =
            s.visible && !s.fs_hidden && !crate::settings_ui::is_reduced_motion();
        let snap = if want_morph {
            current_visual_snapshot(s, dpi)
        } else {
            None
        };

        if prev_form == WindowForm::Card
            && form != WindowForm::Card
            && !is_stretched_card_size(s.win_w, s.win_h, mon_w, dpi)
        {
            let (sx, sy) = s.card_clamped_from.unwrap_or((s.win_x, s.win_y));
            s.settings.card_geom = Some((sx, sy, s.win_w, s.win_h));
        }
        let (fallback_mon, edge_mon) = resolve_form_monitors(hwnd, s);
        let (to_rect, (tx, ty, tw, th)) =
            target_form_geometry(s, form, fallback_mon, edge_mon, dpi);

        s.win_x = tx;
        s.win_y = ty;
        s.win_w = tw;
        s.win_h = th;
        if form == WindowForm::Card && !s.settings.mini_mode {
            s.normal_size = (tw, th);
        }
        s.card_clamped_from = None;
        s.settings.window_form = form;
        s.edge_surface_clean = false;
        s.prev_edge_dirty_top = 0;
        s.edge_presented_geom = (0, 0, 0, 0);
        match form {
            WindowForm::EdgeAura => {
                s.edge_aura_h = scale(s.settings.edge_height_px as i32, dpi) as f32;
            }
            WindowForm::DynamicIsland => {
                s.island_expand = 0.0;
                s.island_hover_delay = 0.0;
            }
            WindowForm::Card => {
                s.island_expand = 1.0;
            }
        }
        s.drag = DragAction::None;
        s.hovered = false;
        s.hover_anim = 0.0;
        s.hover_btn = HoverButton::None;
        s.tooltip_hover_btn = HoverButton::None;
        s.tooltip_timer = 0.0;
        s.vol_popup_anim = 0.0;
        s.vol_popup_grace = 0.0;

        if let Some(old) = s.morph_canvas.take() {
            unsafe { old.destroy() };
        }
        s.morph_canvas_clean = false;
        s.form_morph = if let Some(from) = snap {
            compute_morph_union(from.rect, to_rect, glow_pad).map(|union_rc| FormMorph {
                from_form: prev_form,
                to_form: form,
                from_rect: from.rect,
                to_rect,
                from_is_edge: from.is_edge,
                union_rc,
                elapsed: 0.0,
                duration: morph_duration(prev_form, form),
                glow_pad,
                from_pixels: from.pixels,
                from_size: from.size,
                prev_dirty: None,
            })
        } else {
            None
        };
        s.force_redraw = true;
        s.idle_settled = false;
        sync_mir_state(s);
        s.save();
    });
}

pub fn reset_island_position() {
    with_state(|s| {
        s.settings.island_pos = None;
        s.save();
    });
}

pub fn set_dock_to_player(enabled: bool) {
    with_state(|s| {
        s.settings.dock_to_player = enabled;
        s.save();
    });
}

pub fn set_living_lyrics(enabled: bool) {
    with_state(|s| {
        s.settings.living_lyrics = enabled;
        sync_mir_state(s);
        s.save();
    });
}

pub fn set_atmosphere_fx(enabled: bool) {
    with_state(|s| {
        s.settings.atmosphere_fx = enabled;
        s.save();
    });
}

pub fn set_adaptive_mood(enabled: bool) {
    with_state(|s| {
        s.settings.adaptive_mood = enabled;
        s.auto_timer_sec = 0.0;
        if !enabled {
            s.adaptive_mode_override = None;
        }
        s.save();
    });
}

pub fn auto_status_label() -> String {
    with_state(|s| {
        if !s.settings.adaptive_mood {
            "Выключен — выбранный режим не меняется".to_string()
        } else {
            let eff = s.adaptive_mode_override.unwrap_or(s.settings.mode);
            format!("Каждые 15 с по порядку · сейчас: {}", eff.label())
        }
    })
    .unwrap_or_else(|| "Выключен — выбранный режим не меняется".to_string())
}

pub fn set_palette(palette: PaletteKind) {
    with_state(|s| {
        s.settings.palette = palette;
        s.save();
    });
}

pub fn set_opacity_pct(pct: u8, persist: bool) {
    with_state(|s| {
        s.settings.opacity_pct = pct.clamp(35, 100);
        s.force_redraw = true;
        s.idle_settled = false;
        if persist {
            s.save();
        }
    });
}

pub fn set_show_media(show: bool) {
    with_state(|s| {
        s.settings.show_media = show;
        s.save();
    });
}

pub fn set_show_lyrics(show: bool) {
    with_state(|s| {
        s.settings.show_lyrics = show;
        if !show {
            s.lyric_window = LyricsWindow::default();
            s.lyric_out_prev.clear();
            s.lyric_out_cur.clear();
            s.lyric_trans = 1.0;
        }
        s.save();
    });
}

unsafe extern "system" fn enum_monitors_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam as *mut Vec<(RECT, RECT)>);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        list.push((mi.rcWork, mi.rcMonitor));
    }
    1
}

fn enumerate_monitors() -> Vec<(RECT, RECT)> {
    let mut list: Vec<(RECT, RECT)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(enum_monitors_cb),
            (&mut list as *mut Vec<(RECT, RECT)>) as LPARAM,
        );
    }
    list.sort_by_key(|(_, mon)| (mon.left, mon.top));
    list
}


pub fn active_media_app_name() -> String {
    with_state(|s| s.media_info.app_name.clone()).unwrap_or_default()
}

pub fn toggle_main_visibility() {
    let hwnd = main_hwnd();
    if !hwnd.is_null() {
        toggle_visibility(hwnd);
    }
}

pub fn current_audio_bars_mini() -> [f32; 8] {
    with_state(|s| {
        if !s.active_audio && !s.media_info.is_playing {
            return [0.0; 8];
        }
        let bands = &s.analyzer.bands;
        let step = (bands.len() / 8).max(1);
        let mut out = [0.0f32; 8];
        for (i, slot) in out.iter_mut().enumerate() {
            let start = (i * step).min(bands.len());
            let end = ((i + 1) * step).min(bands.len());
            if start < end {
                let mut sum = 0.0f32;
                for &v in &bands[start..end] {
                    sum += v;
                }
                *slot = (sum / (end - start) as f32).clamp(0.0, 1.0);
            }
        }
        out
    })
    .unwrap_or([0.0; 8])
}

pub fn current_lyrics_status() -> crate::lyrics::LyricsSourceStatus {
    with_state(|s| s.lyrics.status()).unwrap_or(crate::lyrics::LyricsSourceStatus::Idle)
}

pub fn current_lyric_preview_lines() -> Option<(String, String, String)> {
    with_state(|s| {
        if !s.settings.show_lyrics || s.lyric_window.current.trim().is_empty() {
            return None;
        }
        Some((
            s.lyric_window.prev.trim().to_string(),
            s.lyric_window.current.trim().to_string(),
            s.lyric_window.next.trim().to_string(),
        ))
    })
    .flatten()
}

pub fn clear_lyrics_cache() -> usize {
    with_state(|s| s.lyrics.clear_disk_cache()).unwrap_or(0)
}

pub fn current_lyrics_offsets_list() -> Vec<(String, i32)> {
    with_state(|s| {
        s.settings
            .lyrics_offsets_by_app
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect()
    })
    .unwrap_or_default()
}

pub fn remove_lyrics_offset_for_app(app_key: &str) {
    with_state(|s| {
        s.settings.reset_lyrics_offset_for_app(app_key);
        s.save();
    });
}

pub fn open_data_folder() {
    let dir = AppSettings::default_path()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
}

pub fn hero_thumbnail_20(id: &str) -> Option<Vec<(u8, u8, u8, u8)>> {
    let lib_dir = dancer::dancer_library_dir();
    dancer::hero_thumbnail_20(id, &lib_dir)
}

pub fn bridge_status_label() -> String {
    with_state(|s| {
        let (cnt, site, playing) = s.bridge.status_summary();
        format_bridge_status(cnt, site.as_deref(), playing)
    })
    .unwrap_or_else(|| format_bridge_status(0, None, false))
}

pub fn edge_monitor_label() -> String {
    let idx = with_state(|s| s.settings.edge_monitor_index).unwrap_or(None);
    let mons = enumerate_monitors();
    match idx {
        None => format!("Монитор: Авто ({} шт.)", mons.len().max(1)),
        Some(i) => {
            if let Some((_, m)) = mons.get(i) {
                format!("Монитор {}: {}×{}", i + 1, m.right - m.left, m.bottom - m.top)
            } else {
                format!("Монитор: Авто ({} шт.)", mons.len().max(1))
            }
        }
    }
}

pub fn cycle_edge_monitor(delta: isize) {
    let count = enumerate_monitors().len();
    if count == 0 {
        return;
    }
    // Slots: 0 = None (Auto), 1..=count = Some(0..count)
    let slots = (count + 1) as isize;
    with_state(|s| {
        let cur = match s.settings.edge_monitor_index {
            None => 0isize,
            Some(i) if i < count => (i + 1) as isize,
            Some(_) => 0isize,
        };
        let next = (cur + delta).rem_euclid(slots);
        s.settings.edge_monitor_index = if next == 0 {
            None
        } else {
            Some((next - 1) as usize)
        };
        s.cached_edge_monitor = None;
        cancel_form_morph(s);
        s.force_redraw = true;
        s.idle_settled = false;
        s.save();
    });
}

pub fn export_settings_to_path(path: &std::path::Path) -> Result<(), String> {
    let json = with_state(|s| s.settings.to_export_json())
        .ok_or_else(|| "приложение не готово".to_string())?
        .map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

pub fn import_settings_from_path(path: &std::path::Path) -> Result<(), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let hwnd = main_hwnd();
    let eff_topmost = with_state(|s| {
        let next = s.settings.import_from_json(&raw)?;
        s.settings = next;
        crate::bridge::set_enabled(s.settings.bridge_enabled);
        crate::bridge::set_token(&s.settings.bridge_token);
        crate::player_volume::set_minimize_temp_restore(s.settings.minimize_temp_restore);
        s.cached_edge_monitor = None;
        cancel_form_morph(s);
        let suspend = (!s.settings.show_in_fullscreen() && s.fs_active)
            || settings_ui::is_capturing_hotkey();
        s.hotkey_mgr.sync(hwnd, &s.settings.hotkeys, suspend);
        sync_mir_state(s);
        s.force_redraw = true;
        s.idle_settled = false;
        s.save();
        Ok::<bool, String>(effective_topmost(
            s.settings.topmost,
            s.settings.show_in_fullscreen(),
            s.fs_active,
        ))
    })
    .ok_or_else(|| "приложение не готово".to_string())??;
    apply_topmost(hwnd, eff_topmost);
    Ok(())
}

pub fn adjust_lyrics_offset(delta_ms: i32) {
    with_state(|s| {
        let app = s.media_info.app_name.clone();
        if app.trim().is_empty() {
            s.settings.lyrics_offset_ms = (s.settings.lyrics_offset_ms + delta_ms).clamp(-3000, 3000);
        } else {
            let cur = s.settings.effective_lyrics_offset_ms(&app);
            s.settings.set_lyrics_offset_for_app(&app, cur + delta_ms);
        }
        s.save();
    });
}

pub fn reset_lyrics_offset() {
    with_state(|s| {
        let app = s.media_info.app_name.clone();
        if app.trim().is_empty() {
            s.settings.lyrics_offset_ms = 0;
        } else {
            s.settings.reset_lyrics_offset_for_app(&app);
        }
        s.save();
    });
}

fn sync_mir_state(s: &mut AppState) {
    let vis_active = s.visible && !s.fs_hidden;
    let is_coll_island =
        s.settings.window_form == WindowForm::DynamicIsland && s.island_expand < 0.35;
    let mir_on = vis_active && !is_coll_island;
    if mir_on != s.last_mir_enabled {
        s.last_mir_enabled = mir_on;
        s.audio.set_mir_enabled(mir_on);
    }
    s.media_monitor.set_active(vis_active);
}

pub fn set_preferred_source(source: String) {
    with_state(|s| {
        s.settings.preferred_source = source;
        s.save();
    });
}

pub fn set_source_filter(filter: SourceFilter) {
    with_state(|s| {
        s.settings.source_filter = filter;
        s.save();
    });
}

pub fn set_edge_layout(layout: EdgeLayoutPreset) {
    with_state(|s| {
        s.settings.edge_layout = layout;
        s.save();
    });
}

pub fn set_edge_intensity_pct(pct: u8, persist: bool) {
    with_state(|s| {
        s.settings.edge_intensity_pct = pct.clamp(20, 160);
        s.force_redraw = true;
        s.idle_settled = false;
        if persist {
            s.save();
        }
    });
}

pub fn set_edge_height_px(px: u8, persist: bool) {
    with_state(|s| {
        s.settings.edge_height_px = px.clamp(12, 56);
        s.force_redraw = true;
        s.idle_settled = false;
        if persist {
            s.save();
        }
    });
}

pub fn set_edge_show_subtitles(enabled: bool) {
    with_state(|s| {
        s.settings.edge_show_subtitles = enabled;
        if !enabled && s.settings.window_form == WindowForm::EdgeAura {
            s.lyric_window = LyricsWindow::default();
            s.lyric_out_prev.clear();
            s.lyric_out_cur.clear();
            s.lyric_trans = 1.0;
            s.instrumental_fade = 0.0;
        }
        sync_mir_state(s);
        s.save();
    });
}

pub fn set_hotkeys_config(cfg: HotkeysConfig) {
    let hwnd = main_hwnd();
    with_state(|s| {
        s.settings.hotkeys = cfg;
        let suspend = (!s.settings.show_in_fullscreen() && s.fs_active)
            || settings_ui::is_capturing_hotkey();
        s.hotkey_mgr.sync(hwnd, &s.settings.hotkeys, suspend);
        s.save();
    });
}

pub fn reset_hotkeys_default() {
    set_hotkeys_config(HotkeysConfig::default());
}

pub fn hotkey_status(action: HotkeyAction) -> RegStatus {
    with_state(|s| s.hotkey_mgr.status(action)).unwrap_or(RegStatus::Unbound)
}

pub fn set_topmost(topmost: bool) {
    let eff = with_state(|s| {
        s.settings.topmost = topmost;
        s.save();
        effective_topmost(topmost, s.settings.show_in_fullscreen(), s.fs_active)
    })
    .unwrap_or(topmost);
    apply_topmost(main_hwnd(), eff);
}

pub fn set_mini_mode(enabled: bool) {
    let dpi = DPI_CELL.with(Cell::get);
    with_state(|s| {
        if s.settings.window_form == WindowForm::Card && enabled && !s.settings.mini_mode {
            s.normal_size = (s.win_w, s.win_h);
        }
        s.settings.mini_mode = enabled;
        s.save();
        if s.settings.window_form == WindowForm::Card {
            let (nw, nh) = if enabled {
                (scale(MINI_WIDTH, dpi), scale(MINI_HEIGHT, dpi))
            } else {
                s.normal_size
            };
            s.win_w = nw;
            s.win_h = nh;
        }
    });
}

pub fn set_joker_mode(enabled: bool) {
    with_state(|s| {
        s.settings.joker_mode = enabled;
        sync_mir_state(s);
        s.save();
    });
}

pub fn set_dancer_mode(enabled: bool) {
    with_state(|s| {
        s.settings.dancer_mode = enabled;
        sync_mir_state(s);
        s.save();
    });
}

fn default_dancer_spawn_x(idx: usize, side: DancerSide) -> f32 {
    let base = match idx {
        0 => 1.0,
        1 => 0.0,
        2 => 0.74,
        3 => 0.26,
        4 => 0.50,
        _ => 0.12 + (((idx * 37) % 76) as f32) / 100.0,
    };
    match side {
        DancerSide::Right => base,
        DancerSide::Left => 1.0 - base,
    }
}

fn default_edge_spawn(idx: usize) -> (f32, f32) {
    let x = match idx {
        0 => 0.16,
        1 => 0.84,
        2 => 0.28,
        3 => 0.72,
        4 => 0.08,
        5 => 0.92,
        _ => 0.10 + (((idx * 29) % 80) as f32) / 100.0,
    };
    let dir = if idx.is_multiple_of(2) { 1.0 } else { -1.0 };
    (x, dir)
}

fn rebuild_dancers_vec(
    settings: &mut AppSettings,
    library: &DancerLibrary,
    dancers: &mut Vec<DancerState>,
) {
    let lib_dir = dancer::dancer_library_dir();
    let mut ids = settings
        .active_dancers
        .clone()
        .unwrap_or_else(|| vec![settings.dancer_kind.hero_id().to_string()]);
    // Keep only valid built-in IDs and existing custom library entries (deduplicated).
    let mut valid_ids = Vec::with_capacity(ids.len());
    for id in ids.drain(..) {
        let ok = crate::theme::DancerKind::from_hero_id(&id).is_some()
            || library.find(&id).is_some();
        if ok && !valid_ids.iter().any(|x| x == &id) {
            valid_ids.push(id);
        }
    }
    settings.active_dancers = Some(valid_ids.clone());

    let mut old = std::mem::take(dancers);
    let mut next = Vec::with_capacity(valid_ids.len());
    for (idx, id) in valid_ids.into_iter().enumerate() {
        if let Some(pos) = old.iter().position(|d| d.id == id) {
            next.push(old.swap_remove(pos));
            continue;
        }
        let mut d = DancerState::new();
        d.set_id(id.clone());
        let ok = if let Some(kind) = crate::theme::DancerKind::from_hero_id(&id) {
            d.set_kind(kind);
            let _ = d.load_active_hero(None, &lib_dir);
            true
        } else if let Some(entry) = library.find(&id) {
            d.load_active_hero(Some(entry), &lib_dir) > 0
        } else {
            false
        };
        if !ok {
            continue;
        }
        let anchor_x = settings
            .dancer_positions
            .get(&id)
            .copied()
            .unwrap_or_else(|| default_dancer_spawn_x(idx, settings.dancer_side));
        d.set_anchor_t(anchor_x);
        let (ex, edir) = default_edge_spawn(idx);
        d.set_edge_spawn(ex, edir);
        next.push(d);
    }
    *dancers = next;
}

pub fn active_dancer_ids() -> Vec<String> {
    with_state(|s| s.settings.active_dancers.clone().unwrap_or_default()).unwrap_or_default()
}

pub fn toggle_dancer_id(id: &str) -> bool {
    with_state(|s| {
        let mut ids = s.settings.active_dancers.clone().unwrap_or_default();
        let now_on = if let Some(pos) = ids.iter().position(|x| x == id) {
            ids.remove(pos);
            false
        } else {
            ids.push(id.to_string());
            true
        };
        s.settings.active_dancers = Some(ids);
        rebuild_dancers_vec(&mut s.settings, &s.dancer_library, &mut s.dancers);
        sync_mir_state(s);
        s.save();
        now_on
    })
    .unwrap_or(false)
}

pub fn dancer_library_entries() -> Vec<CustomHeroEntry> {
    with_state(|s| s.dancer_library.entries.clone()).unwrap_or_default()
}

pub fn add_custom_gif(path: &std::path::Path) -> Result<String, String> {
    with_state(|s| {
        let lib_dir = dancer::dancer_library_dir();
        let entry = dancer::add_gif_hero_to(&lib_dir, &mut s.dancer_library, path)?;
        let mut ids = s.settings.active_dancers.clone().unwrap_or_default();
        if !ids.iter().any(|x| x == &entry.id) {
            ids.push(entry.id.clone());
        }
        s.settings.active_dancers = Some(ids);
        rebuild_dancers_vec(&mut s.settings, &s.dancer_library, &mut s.dancers);
        sync_mir_state(s);
        s.save();
        Ok(format!("Добавлено и включено: {}", entry.name))
    })
    .unwrap_or_else(|| Err("Нет состояния приложения".to_string()))
}

pub fn delete_custom_hero(id: &str) -> Result<String, String> {
    with_state(|s| {
        let lib_dir = dancer::dancer_library_dir();
        let msg = dancer::delete_hero_from(&lib_dir, &mut s.dancer_library, id)?;
        if let Some(ref mut ids) = s.settings.active_dancers {
            ids.retain(|x| x != id);
        }
        s.settings.dancer_positions.remove(id);
        rebuild_dancers_vec(&mut s.settings, &s.dancer_library, &mut s.dancers);
        sync_mir_state(s);
        s.save();
        Ok(msg)
    })
    .unwrap_or_else(|| Err("Нет состояния приложения".to_string()))
}

pub fn open_dancer_library_folder() {
    let dir = dancer::dancer_library_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
}

pub fn toggle_dancer_side() {
    with_state(|s| {
        s.settings.dancer_side = s.settings.dancer_side.toggle();
        s.settings.dancer_pos_x = match s.settings.dancer_side {
            DancerSide::Right => 1.0,
            DancerSide::Left => 0.0,
        };
        s.settings.dancer_positions.clear();
        for (idx, d) in s.dancers.iter_mut().enumerate() {
            d.set_anchor_t(default_dancer_spawn_x(idx, s.settings.dancer_side));
        }
        s.save();
    });
}

pub fn set_show_media_controls(enabled: bool) {
    with_state(|s| {
        s.settings.show_media_controls = enabled;
        s.save();
    });
}

pub fn set_show_in_fullscreen(enabled: bool) {
    let hwnd = main_hwnd();
    let (should_show, should_hide, eff_top, pop_top) = with_state(|s| {
        s.settings.show_in_fullscreen = Some(enabled);
        s.settings.fullscreen_autohide = !enabled;
        s.settings.hotkeys.pause_in_fullscreen = !enabled;
        let mut show = false;
        let mut hide = false;
        if enabled && s.fs_hidden && s.visible {
            s.fs_hidden = false;
            s.force_redraw = true;
            s.idle_settled = false;
            show = true;
        } else if !enabled && s.fs_active && s.visible && !s.fs_hidden {
            s.fs_hidden = true;
            cancel_form_morph(s);
            unsafe { sync_raw_wheel(hwnd, false, &mut s.raw_wheel_registered) };
            hide = true;
        }
        let suspend = (!enabled && s.fs_active) || settings_ui::is_capturing_hotkey();
        s.hotkey_mgr.sync(hwnd, &s.settings.hotkeys, suspend);
        sync_mir_state(s);
        s.save();
        let eff = effective_topmost(s.settings.topmost, enabled, s.fs_active);
        (show, hide, eff, s.vol_popup_visible && enabled && s.fs_active)
    })
    .unwrap_or((false, false, true, false));
    if !hwnd.is_null() {
        unsafe {
            if should_show {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            } else if should_hide {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
        if !should_hide {
            apply_topmost(hwnd, eff_top);
        }
        if pop_top {
            apply_topmost(VOL_POPUP_HWND.with(Cell::get), true);
        }
    }
}

pub fn set_fs_fps_cap(cap: FpsCap) {
    with_state(|s| {
        s.settings.fs_fps_cap = cap;
        s.save();
    });
}

pub fn set_desktop_fps_cap(cap: FpsCap) {
    with_state(|s| {
        s.settings.desktop_fps_cap = cap;
        s.save();
    });
}

pub fn current_cover_colors() -> CustomColors {
    with_state(|s| s.cover_colors_smooth()).unwrap_or_default()
}

pub fn current_media_summary() -> (String, String, bool) {
    with_state(|s| {
        let m = &s.media_info;
        let title = if !m.artist.is_empty() && !m.title.is_empty() {
            format!("{} — {}", m.artist, m.title)
        } else if !m.title.is_empty() {
            m.title.clone()
        } else {
            "Ожидание трека".to_string()
        };
        let app = if !m.app_name.is_empty() {
            m.app_name.clone()
        } else {
            "Нет активного источника".to_string()
        };
        (title, app, m.is_playing)
    })
    .unwrap_or_else(|| ("Ожидание трека".to_string(), "Нет активного источника".to_string(), false))
}

pub fn main_widget_rect() -> Option<(i32, i32, i32, i32, WindowForm)> {
    with_state(|s| {
        if !s.visible || s.fs_hidden {
            None
        } else {
            Some((
                s.win_x,
                s.win_y,
                s.win_x + s.win_w,
                s.win_y + s.win_h,
                s.settings.window_form,
            ))
        }
    })
    .flatten()
}

pub fn open_joker_pack_folder() {
    if let Ok(dir) = crate::joker::ensure_pack_dir_with_readme() {
        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    }
}

pub fn reload_joker_pack() -> usize {
    with_state(|s| {
        let count = s.joker.reload_custom_pack();
        s.joker_pack_count = count;
        count
    })
    .unwrap_or(0)
}

pub fn joker_pack_count() -> usize {
    with_state(|s| s.joker_pack_count).unwrap_or(0)
}

pub fn request_exit() {
    let hwnd = main_hwnd();
    if !hwnd.is_null() {
        unsafe {
            DestroyWindow(hwnd);
        }
    } else {
        unsafe {
            PostQuitMessage(0);
        }
    }
}

fn create_font(px_height: i32, weight: i32, dpi: i32, quality: u32) -> HFONT {
    create_font_face("Segoe UI Variable Text", px_height, weight, dpi, quality)
}

fn create_font_face(face_name: &str, px_height: i32, weight: i32, dpi: i32, quality: u32) -> HFONT {
    let is_mono = face_name.eq_ignore_ascii_case("Cascadia Mono")
        || face_name.eq_ignore_ascii_case("Consolas");
    let pitch_family = if is_mono {
        (FIXED_PITCH | FF_MODERN) as u32
    } else {
        (DEFAULT_PITCH | FF_DONTCARE) as u32
    };
    let face = to_wide(face_name);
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
            quality,
            pitch_family,
            face.as_ptr(),
        )
    }
}


unsafe fn is_hwnd_above_fg(hwnd: HWND, fg: HWND) -> bool {
    if hwnd.is_null() || fg.is_null() || hwnd == fg {
        return true;
    }
    if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_TOPMOST as isize)) == 0 {
        return false;
    }
    let mut cur = GetWindow(hwnd, GW_HWNDPREV);
    let mut steps = 0usize;
    while !cur.is_null() && steps < 64 {
        if cur == fg {
            return false;
        }
        cur = GetWindow(cur, GW_HWNDPREV);
        steps += 1;
    }
    steps < 64
}

fn apply_topmost(hwnd: HWND, topmost: bool) {
    if hwnd.is_null() {
        return;
    }
    let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        SetWindowPos(hwnd, insert_after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn toggle_visibility(hwnd: HWND) {
    let now_visible = with_state(|s| {
        s.visible = !s.visible;
        if s.visible {
            s.force_redraw = true;
            s.idle_settled = false;
        }
        sync_mir_state(s);
        s.visible
    })
    .unwrap_or(true);
    unsafe {
        ShowWindow(hwnd, if now_visible { SW_SHOW } else { SW_HIDE });
    }
}

fn show_widget(hwnd: HWND) {
    with_state(|s| {
        s.visible = true;
        s.force_redraw = true;
        s.idle_settled = false;
        sync_mir_state(s);
    });
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn hit_test_resize_edge(cx: i32, cy: i32, w: i32, h: i32, dpi: i32, mini: bool) -> ResizeEdge {
    if mini {
        return ResizeEdge::None;
    }
    let edge = scale(8, dpi);
    let corner = scale(14, dpi);

    let left_c = cx < corner;
    let right_c = cx >= w - corner;
    let top_c = cy < corner;
    let bot_c = cy >= h - corner;

    if left_c && top_c {
        return ResizeEdge::TopLeft;
    }
    if right_c && top_c {
        return ResizeEdge::TopRight;
    }
    if left_c && bot_c {
        return ResizeEdge::BottomLeft;
    }
    if right_c && bot_c {
        return ResizeEdge::BottomRight;
    }
    if cx < edge {
        return ResizeEdge::Left;
    }
    if cx >= w - edge {
        return ResizeEdge::Right;
    }
    if cy < edge {
        return ResizeEdge::Top;
    }
    if cy >= h - edge {
        return ResizeEdge::Bottom;
    }
    ResizeEdge::None
}


fn sync_fullscreen_and_zorder(hwnd: HWND, schedule_followup: bool) {
    let (want_fs, show_in_fs, desktop_topmost, visible) = with_state(|s| {
        let now = Instant::now();
        let want = s.visible || s.settings.hotkeys.global_enabled;
        if want {
            s.last_fs_check = if schedule_followup {
                // Schedule one quick follow-up check (~120 ms later) to beat games that re-assert TOPMOST after focus.
                now.checked_sub(Duration::from_millis(330)).unwrap_or(now)
            } else {
                now
            };
        }
        (
            want,
            s.settings.show_in_fullscreen(),
            s.settings.topmost,
            s.visible,
        )
    })
    .unwrap_or((false, false, true, false));
    if !want_fs || hwnd.is_null() {
        return;
    }

    let pop_hwnd = VOL_POPUP_HWND.with(Cell::get);
    let fs_opt = unsafe {
        is_other_app_fullscreen_on_same_monitor(hwnd, settings_ui::settings_hwnd(), pop_hwnd)
    };
    if let Some(is_fs) = fs_opt {
        let fg = unsafe { GetForegroundWindow() };
        let (vis_action, z_action, pop_top) = with_state(|s| {
            let fs_changed = s.fs_active != is_fs;
            if fs_changed {
                s.fs_active = is_fs;
                s.cached_monitor = None;
                s.force_redraw = true;
                s.idle_settled = false;
                if !is_fs {
                    unsafe { sync_raw_wheel(hwnd, false, &mut s.raw_wheel_registered) };
                }
            }
            let vis_act = if !visible {
                None
            } else if !show_in_fs && is_fs && !s.fs_hidden {
                s.fs_hidden = true;
                cancel_form_morph(s);
                unsafe { sync_raw_wheel(hwnd, false, &mut s.raw_wheel_registered) };
                sync_mir_state(s);
                Some(false)
            } else if (!is_fs || show_in_fs) && s.fs_hidden {
                s.fs_hidden = false;
                s.force_redraw = true;
                s.idle_settled = false;
                sync_mir_state(s);
                Some(true)
            } else {
                None
            };
            let eff_top = effective_topmost(desktop_topmost, show_in_fs, is_fs);
            let need_z = if !visible || s.fs_hidden {
                None
            } else if is_fs && show_in_fs {
                // Re-assert HWND_TOPMOST above newly focused borderless/FSO games even if desktop topmost is off.
                if fs_changed || unsafe { !is_hwnd_above_fg(hwnd, fg) } {
                    Some(true)
                } else {
                    None
                }
            } else if fs_changed {
                Some(eff_top)
            } else {
                None
            };
            let pop_z = s.vol_popup_visible
                && is_fs
                && show_in_fs
                && unsafe { !is_hwnd_above_fg(pop_hwnd, fg) };
            (vis_act, need_z, pop_z)
        })
        .unwrap_or((None, None, false));
        if let Some(show) = vis_action {
            unsafe {
                ShowWindow(hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
        if let Some(top) = z_action {
            apply_topmost(hwnd, top);
        }
        if pop_top {
            apply_topmost(pop_hwnd, true);
        }
    }
}

unsafe fn is_other_app_fullscreen_on_same_monitor(
    my_hwnd: HWND,
    settings_hwnd: HWND,
    popup_hwnd: HWND,
) -> Option<bool> {
    let fg = GetForegroundWindow();
    // Preserve previous fullscreen state while interacting with PulseScope's own windows
    if fg.is_null() || fg == my_hwnd || fg == settings_hwnd || fg == popup_hwnd {
        return None;
    }
    if fg == GetDesktopWindow()
        || fg == GetShellWindow()
        || IsIconic(fg) != 0
        || IsWindowVisible(fg) == 0
    {
        return Some(false);
    }

    let mut cls_buf = [0u16; 64];
    let len = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
    if len > 0 {
        let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return Some(false);
        }
    }

    let my_mon = MonitorFromWindow(my_hwnd, MONITOR_DEFAULTTONEAREST);
    let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    if my_mon.is_null() || fg_mon.is_null() || my_mon != fg_mon {
        return Some(false);
    }

    let mut wrc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(fg, &mut wrc) == 0 {
        return Some(false);
    }
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(my_mon, &mut mi) == 0 {
        return Some(false);
    }
    let mr = mi.rcMonitor;
    Some(rect_covers_monitor(
        (wrc.left, wrc.top, wrc.right, wrc.bottom),
        (mr.left, mr.top, mr.right, mr.bottom),
    ))
}

fn rect_hit(rc: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= rc.0 && x <= rc.2 && y >= rc.1 && y <= rc.3
}

fn compute_vol_popup_pos_and_bridge(
    work: RECT,
    flags: (bool, bool, bool, bool),
    edge_layout: EdgeLayoutPreset,
    win_pos: (i32, i32, i32, i32),
    hover_anim: f32,
    dpi: i32,
) -> (BtnRect, BtnRect) {
    let (is_edge, show_mc, show_repeat, is_island) = flags;
    let (wx, wy, ww, wh) = win_pos;
    let (btn, gap) = if is_edge {
        (
            edge_aura_capsule_rect(ww, wh, dpi, show_mc, show_repeat, edge_layout),
            scale(6, dpi),
        )
    } else {
        let dx = if is_island { island_controls_shift_x(dpi) } else { 0 };
        (
            shift_btn_rect_x(media_volume_rect(ww, dpi, hover_anim.clamp(0.0, 1.0)), dx),
            scale(4, dpi),
        )
    };
    let anchor_btn = if is_edge {
        let vb = edge_aura_volume_rect(ww, wh, dpi, show_mc, show_repeat, edge_layout);
        (vb.0, btn.1, vb.2, btn.3)
    } else {
        btn
    };
    let bs = (wx + anchor_btn.0, wy + anchor_btn.1, wx + anchor_btn.2, wy + anchor_btn.3);
    let (pw, ph) = vol_popup_size(dpi);
    let px = ((bs.0 + bs.2 - pw) / 2)
        .clamp(work.left + 4, (work.right - pw - 4).max(work.left + 4));
    let py_above = bs.1 - gap - ph;
    let py = if py_above >= work.top + 4 {
        py_above
    } else {
        (bs.3 + gap).clamp(work.top + 4, (work.bottom - ph - 4).max(work.top + 4))
    };
    let bridge = if py < bs.1 {
        (px, py + ph - 2, px + pw, bs.1 + 2)
    } else {
        (px, bs.3 - 2, px + pw, py + 2)
    };
    ((px, py, pw, ph), bridge)
}

unsafe fn present_vol_popup(popup_hwnd: HWND) {
    if popup_hwnd.is_null() {
        return;
    }
    let screen_dc = GetDC(ptr::null_mut());
    if screen_dc.is_null() {
        return;
    }
    let dpi = DPI_CELL.with(Cell::get);
    with_state(|state| {
        let (px, py, pw, ph) = state.vol_popup_pos;
        if pw <= 0 || ph <= 0 || state.vol_popup_anim <= 0.02 {
            return;
        }
        let needs_surf = state
            .vol_popup_surface
            .as_ref()
            .map(|s| s.w != pw || s.h != ph)
            .unwrap_or(true);
        if needs_surf {
            if let Some(old) = state.vol_popup_surface.take() {
                old.destroy();
            }
            state.vol_popup_surface = DibSurface::new(screen_dc, pw, ph);
        }
        let sh = scale(26, dpi).max(18);
        let needs_scr = state
            .vol_popup_scratch
            .as_ref()
            .map(|s| s.w != pw || s.h != sh)
            .unwrap_or(true);
        if needs_scr {
            if let Some(old) = state.vol_popup_scratch.take() {
                old.destroy();
            }
            state.vol_popup_scratch = DibSurface::new(screen_dc, pw, sh);
        }
        let (Some(surf), Some(scratch)) = (state.vol_popup_surface.as_ref(), state.vol_popup_scratch.as_ref()) else {
            return;
        };
        let eff_custom = if state.settings.palette == PaletteKind::Cover {
            state.cover_colors_smooth()
        } else {
            CustomColors::default()
        };
        let pal = state.settings.palette.colors_with_custom(eff_custom);
        let pixels = std::slice::from_raw_parts_mut(surf.bits, (pw as usize) * (ph as usize));
        let a = state.vol_popup_anim.clamp(0.0, 1.0);
        let (top_cy, bot_cy) = draw_vertical_volume_popup(
            pixels,
            (pw as usize, ph as usize),
            VolumePopupSpec {
                dpi,
                level: state.volume_level,
                muted: state.volume_muted,
                dragging: state.drag == DragAction::VolumePopup,
                anim: a,
                pal,
            },
        );

        let pct = (state.volume_level.clamp(0.0, 1.0) * 100.0).round() as i32;
        let top_txt = if state.volume_muted {
            "MUTE".to_string()
        } else {
            format!("{pct}%")
        };
        let top_col = if state.volume_muted {
            (245, 140, 140)
        } else {
            (246, 246, 250)
        };
        for (txt, cy, col, alpha_mul) in [
            (top_txt.as_str(), top_cy, top_col, 0.96f32),
            ("0", bot_cy, (150, 154, 166), 0.78f32),
        ] {
            let dst_y0 = cy - scratch.h / 2;
            draw_cached_text_alpha(
                pixels,
                (pw as usize, ph as usize),
                scratch,
                TextAlphaDraw {
                    font: state.font_mono,
                    text: txt,
                    pad_x: 0,
                    max_w: pw,
                    align_flag: DT_CENTER,
                    dst_y0,
                    color: col,
                    alpha: a * alpha_mul,
                    shadow: false,
                },
            );
        }
        let pt_dst = POINT { x: px, y: py };
        let size = SIZE { cx: pw, cy: ph };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            popup_hwnd,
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

unsafe extern "system" fn vol_popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND));
            1
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            ScreenToClient(hwnd, &mut pt);
            let dpi = DPI_CELL.with(Cell::get);
            let (_, ph) = vol_popup_size(dpi);
            let (top, bot) = vol_popup_track_y(ph, dpi);
            let frac = vol_frac_from_y(pt.y, top, bot);
            with_state(|s| {
                s.set_volume_level(frac);
                s.vol_popup_grace = 0.25;
                s.drag = DragAction::VolumePopup;
            });
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let dragging = with_state(|s| s.drag == DragAction::VolumePopup).unwrap_or(false);
            if dragging {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let dpi = DPI_CELL.with(Cell::get);
                let (_, ph) = vol_popup_size(dpi);
                let (top, bot) = vol_popup_track_y(ph, dpi);
                let frac = vol_frac_from_y(pt.y, top, bot);
                with_state(|s| {
                    s.set_volume_level(frac);
                    s.vol_popup_grace = 0.25;
                });
            }
            0
        }
        WM_LBUTTONUP => {
            let was = with_state(|s| {
                if s.drag == DragAction::VolumePopup {
                    s.drag = DragAction::None;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if was {
                ReleaseCapture();
            }
            0
        }
        WM_CAPTURECHANGED => {
            with_state(|s| {
                if s.drag == DragAction::VolumePopup {
                    s.drag = DragAction::None;
                }
            });
            0
        }
        WM_MOUSEWHEEL => {
            let z_delta = ((wparam >> 16) as u16) as i16;
            let delta = (z_delta as f32 / WHEEL_DELTA as f32) * 0.04;
            if delta.abs() > 1e-4 {
                with_state(|s| {
                    if !s.raw_wheel_registered {
                        s.adjust_volume(delta);
                    }
                    s.vol_popup_grace = 0.25;
                });
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct VolumeHudDraw<'a> {
    font_mono: HFONT,
    center: (f32, f32),
    level: f32,
    muted: bool,
    source_label: Option<&'a str>,
    alpha: f32,
    pal: Palette,
    scale_f: f32,
    is_premul: bool,
}

unsafe fn draw_volume_hud_overlay(
    pixels: &mut [u32],
    dims: (usize, usize),
    scratch: &DibSurface,
    spec: VolumeHudDraw<'_>,
) {
    let VolumeHudDraw {
        font_mono,
        center,
        level,
        muted,
        source_label,
        alpha,
        pal,
        scale_f,
        is_premul,
    } = spec;
    if alpha <= 0.02 {
        return;
    }
    let (uw, uh) = dims;
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as i32;
    let label = match (source_label.filter(|s| !s.is_empty()), muted) {
        (Some(src), true) => format!("{src} · Без звука"),
        (Some(src), false) => format!("{src} · {pct}%"),
        (None, true) => "Без звука".to_string(),
        (None, false) => format!("{pct}%"),
    };
    let compact = uh < (48.0 * scale_f).round() as usize;
    let chrome_w = ((if compact { 9.0 + 10.0 + 44.0 } else { 11.0 + 12.0 + 58.0 })
        + 14.0 + 7.0 + 8.0) * scale_f;
    let max_text_w = ((uw as f32 - chrome_w - 16.0).round() as i32).max(28);
    let text_col = if muted { (245, 168, 168) } else { (246, 246, 250) };
    let text_a_q8 = (0.96 * alpha.clamp(0.0, 1.0) * 256.0) as u32;
    with_cached_text_mask(
        scratch,
        font_mono,
        &label,
        (8.0 * scale_f).round() as i32,
        max_text_w,
        DT_CENTER,
        |entry| {
            let (text_left_x, pill_cy) = draw_volume_hud_pill(
                pixels,
                (uw, uh),
                VolumeHudPillSpec {
                    center,
                    text_w: entry.text_w as f32,
                    level,
                    muted,
                    alpha,
                    pal,
                    scale_f,
                    is_premul,
                },
            );
            let shift_x = text_left_x - entry.text_left;
            let dst_y0 = pill_cy - scratch.h / 2;
            let (cw, ch) = (entry.crop_w, entry.crop_h);
            for ry in 0..ch {
                let dy = dst_y0 + (entry.y0 + ry) as i32;
                if dy < 0 || dy >= uh as i32 {
                    continue;
                }
                let mrow = ry * cw;
                for rx in 0..cw {
                    let cov = entry.alpha[mrow + rx] as u32;
                    if cov > 2 {
                        let dx = (entry.x0 + rx) as i32 + shift_x;
                        let a_q8 = (cov * text_a_q8) >> 8;
                        if is_premul {
                            blend_premul_px_q8(pixels, uw, uh, dx, dy, text_col, a_q8);
                        } else {
                            blend_px_q8(pixels, uw, uh, dx, dy, text_col, a_q8);
                        }
                    }
                }
            }
        },
    );
}

struct CursorHoverInput {
    hwnd: HWND,
    hover_anim: f32,
    win_w: i32,
    win_h: i32,
    show_media_controls: bool,
    show_repeat: bool,
    edge_cfg: (bool, EdgeLayoutPreset, u8),
    island_cfg: (bool, f32),
}

fn cursor_hover_state(inp: CursorHoverInput) -> (bool, HoverButton) {
    let CursorHoverInput {
        hwnd,
        hover_anim,
        win_w,
        win_h,
        show_media_controls,
        show_repeat,
        edge_cfg,
        island_cfg,
    } = inp;
    let (is_edge, edge_layout, edge_h_px) = edge_cfg;
    let (is_island, island_expand) = island_cfg;
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) == 0 || ScreenToClient(hwnd, &mut pt) == 0 {
            return (false, HoverButton::None);
        }
    }
    let hovered = pt.x >= 0 && pt.x < win_w && pt.y >= 0 && pt.y < win_h;
    if !hovered {
        return (false, HoverButton::None);
    }
    let dpi = DPI_CELL.with(Cell::get);
    let scale_f = dpi.max(72) as f32 / 96.0;
    if is_edge {
        // Keep the transparent upper area (including subtitles) click-through and non-hoverable
        if pt.y < edge_aura_hit_top_y(win_h, hover_anim, edge_h_px, dpi) {
            return (false, HoverButton::None);
        }
        if hover_anim > 0.18 {
            if show_media_controls && win_w >= scale(280, dpi) {
                let m = edge_aura_media_rects(win_w, win_h, dpi, show_repeat, edge_layout);
                if rect_hit(m.volume, pt.x, pt.y) {
                    return (true, HoverButton::VolumeMute);
                }
                if m.repeat.is_some_and(|rr| rect_hit(rr, pt.x, pt.y)) {
                    return (true, HoverButton::MediaRepeat);
                }
                if rect_hit(m.next, pt.x, pt.y) {
                    return (true, HoverButton::MediaNext);
                }
                if rect_hit(m.play, pt.x, pt.y) {
                    return (true, HoverButton::MediaPlay);
                }
                if rect_hit(m.prev, pt.x, pt.y) {
                    return (true, HoverButton::MediaPrev);
                }
            } else if win_w >= scale(260, dpi)
                && rect_hit(
                    edge_aura_volume_rect(
                        win_w,
                        win_h,
                        dpi,
                        show_media_controls,
                        show_repeat,
                        edge_layout,
                    ),
                    pt.x,
                    pt.y,
                )
            {
                return (true, HoverButton::VolumeMute);
            }
            if win_w >= (260.0 * scale_f).round() as i32
                && rect_hit(edge_aura_gear_rect(win_w, win_h, dpi), pt.x, pt.y)
            {
                return (true, HoverButton::EdgeGear);
            }
        }
        return (true, HoverButton::None);
    }
    if is_island && island_expand < 0.35 {
        return (true, HoverButton::None);
    }
    if hover_anim <= 0.18 {
        return (true, HoverButton::None);
    }
    let dx = if is_island { island_controls_shift_x(dpi) } else { 0 };
    if rect_hit(gear_button_rect(win_w, dpi, 1.0), pt.x, pt.y) {
        return (true, HoverButton::Gear);
    }
    if !is_island && rect_hit(mini_button_rect(win_w, dpi, 1.0), pt.x, pt.y) {
        return (true, HoverButton::Mini);
    }
    if win_w >= scale(250, dpi) {
        if rect_hit(shift_btn_rect_x(media_volume_rect(win_w, dpi, 1.0), dx), pt.x, pt.y) {
            return (true, HoverButton::VolumeMute);
        }
        if show_media_controls {
            if show_repeat && rect_hit(shift_btn_rect_x(media_repeat_rect(win_w, dpi, 1.0), dx), pt.x, pt.y) {
                return (true, HoverButton::MediaRepeat);
            }
            if rect_hit(shift_btn_rect_x(media_next_rect(win_w, dpi, 1.0, show_repeat), dx), pt.x, pt.y) {
                return (true, HoverButton::MediaNext);
            }
            if rect_hit(shift_btn_rect_x(media_play_rect(win_w, dpi, 1.0, show_repeat), dx), pt.x, pt.y) {
                return (true, HoverButton::MediaPlay);
            }
            if rect_hit(shift_btn_rect_x(media_prev_rect(win_w, dpi, 1.0, show_repeat), dx), pt.x, pt.y) {
                return (true, HoverButton::MediaPrev);
            }
        }
    }
    (true, HoverButton::None)
}

fn tooltip_label_for_btn(btn: HoverButton, is_playing: bool, mini_mode: bool, repeat: RepeatMode) -> Option<&'static str> {
    match btn {
        HoverButton::Gear | HoverButton::EdgeGear => Some("Настройки"),
        HoverButton::Mini => Some(if mini_mode { "Обычный размер" } else { "Мини-режим" }),
        HoverButton::VolumeMute => Some("Звук (клик — вкл/выкл)"),
        HoverButton::MediaPrev => Some("Предыдущий"),
        HoverButton::MediaPlay => Some(if is_playing { "Пауза" } else { "Играть" }),
        HoverButton::MediaNext => Some("Следующий"),
        HoverButton::MediaRepeat => Some(match repeat {
            RepeatMode::Off => "Повтор: выкл",
            RepeatMode::All => "Повтор: список",
            RepeatMode::One => "Повтор: трек",
        }),
        HoverButton::None => None,
    }
}

struct TooltipDraw<'a> {
    font_mono: HFONT,
    anchor: BtnRect,
    text: &'a str,
    dpi: i32,
    is_premul: bool,
}

unsafe fn draw_button_tooltip(
    pixels: &mut [u32],
    dims: (usize, usize),
    scratch: &DibSurface,
    spec: TooltipDraw<'_>,
) {
    let TooltipDraw { font_mono, anchor, text, dpi, is_premul } = spec;
    let (uw, uh) = dims;
    let scale_f = dpi.max(72) as f32 / 96.0;
    with_cached_text_mask(
        scratch,
        font_mono,
        text,
        scale(8, dpi),
        (uw as i32 - scale(16, dpi)).max(40),
        DT_CENTER,
        |entry| {
            let pill_w = entry.text_w as f32 + scale(14, dpi) as f32;
            let pill_h = scale(20, dpi) as f32;
            let p_hw = pill_w * 0.5;
            let p_hh = pill_h * 0.5;
            let raw_cx = (anchor.0 + anchor.2) as f32 * 0.5;
            let pill_cx = raw_cx.clamp(p_hw + 4.0, (uw as f32 - p_hw - 4.0).max(p_hw + 4.0));
            let below = anchor.3 as f32 + 4.0 * scale_f + p_hh;
            let above = anchor.1 as f32 - 4.0 * scale_f - p_hh;
            let pill_cy = if is_premul && above >= p_hh + 2.0 {
                above
            } else if below + p_hh + 2.0 <= uh as f32 {
                below
            } else {
                above.max(p_hh + 2.0)
            };
            let pill_bw = 0.5 + 0.45 * scale_f.max(1.0);
            for yy in (pill_cy - p_hh - 1.5).floor().max(0.0) as i32
                ..=(pill_cy + p_hh + 1.5).ceil().min(uh as f32 - 1.0) as i32
            {
                for xx in (pill_cx - p_hw - 1.5).floor().max(0.0) as i32
                    ..=(pill_cx + p_hw + 1.5).ceil().min(uw as f32 - 1.0) as i32
                {
                    let d = sd_round_rect(xx as f32 + 0.5, yy as f32 + 0.5, pill_cx, pill_cy, p_hw, p_hh, 6.0 * scale_f);
                    if d < 0.8 {
                        let cov = (0.8 - d).clamp(0.0, 1.0) * 0.92;
                        if is_premul {
                            blend_premul_px(pixels, uw, uh, xx, yy, (14, 14, 18), cov);
                        } else {
                            blend_px(pixels, uw, uh, xx, yy, (14, 14, 18), cov);
                        }
                    }
                    if d.abs() < pill_bw {
                        let cov = (1.0 - d.abs() / pill_bw).clamp(0.0, 1.0) * 0.9;
                        if is_premul {
                            blend_premul_px(pixels, uw, uh, xx, yy, (78, 78, 88), cov);
                        } else {
                            blend_px(pixels, uw, uh, xx, yy, (78, 78, 88), cov);
                        }
                    }
                }
            }
            let shift_x = (pill_cx - (entry.text_left as f32 + entry.text_w as f32 * 0.5)).round() as i32;
            let dst_y0 = (pill_cy - scratch.h as f32 * 0.5).round() as i32;
            let (cw, ch) = (entry.crop_w, entry.crop_h);
            for ry in 0..ch {
                let dy = dst_y0 + (entry.y0 + ry) as i32;
                if dy < 0 || dy >= uh as i32 {
                    continue;
                }
                let mrow = ry * cw;
                for rx in 0..cw {
                    let cov = entry.alpha[mrow + rx] as u32;
                    if cov > 2 {
                        let dx = (entry.x0 + rx) as i32 + shift_x;
                        let aq = (cov * 244) >> 8;
                        if is_premul {
                            blend_premul_px_q8(pixels, uw, uh, dx, dy, (244, 244, 248), aq);
                        } else {
                            blend_px_q8(pixels, uw, uh, dx, dy, (244, 244, 248), aq);
                        }
                    }
                }
            }
        },
    );
}

thread_local! {
    static WORD_SPAN_CACHE: RefCell<(usize, String, Vec<i32>)> = const { RefCell::new((0, String::new(), Vec::new())) };
}

unsafe fn measure_word_x_spans(
    scratch: &DibSurface,
    font: HFONT,
    words: &[(String, f32)],
    rendered_left: f32,
    rendered_w: f32,
) -> Vec<(f32, f32)> {
    let n = words.len();
    if n == 0 {
        return Vec::new();
    }
    let font_key = font as usize;
    let joined: String = words
        .iter()
        .map(|(w, _)| w.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let prefix_px: Vec<i32> = WORD_SPAN_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.0 == font_key && cache.1 == joined && cache.2.len() == n + 1 {
            return cache.2.clone();
        }
        let mut ends = Vec::with_capacity(n + 1);
        ends.push(0);
        let old_f = SelectObject(scratch.dc, font);
        let mut acc = String::with_capacity(joined.len());
        for (i, (wd, _)) in words.iter().enumerate() {
            if i > 0 {
                acc.push(' ');
            }
            acc.push_str(wd);
            let wide = to_wide(&acc);
            let mut r = RECT { left: 0, top: 0, right: 4096, bottom: scratch.h };
            DrawTextW(
                scratch.dc,
                wide.as_ptr(),
                -1,
                &mut r,
                DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
            );
            ends.push((r.right - r.left).max(0));
        }
        SelectObject(scratch.dc, old_f);
        *cache = (font_key, joined, ends.clone());
        ends
    });
    let right_lim = rendered_left + rendered_w;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let x0 = (rendered_left + prefix_px[i] as f32).clamp(rendered_left, right_lim);
        let x1 = (rendered_left + prefix_px[i + 1] as f32).clamp(x0, right_lim);
        out.push((x0, x1));
    }
    out
}

#[derive(Clone)]
struct CachedTextMask {
    font_key: usize,
    scratch_w: i32,
    scratch_h: i32,
    pad_x: i32,
    max_w: i32,
    align_flag: u32,
    text: String,
    text_left: i32,
    text_w: i32,
    x0: usize,
    y0: usize,
    crop_w: usize,
    crop_h: usize,
    alpha: Vec<u8>,
}

thread_local! {
    static TEXT_MASK_CACHE: RefCell<Vec<CachedTextMask>> = const { RefCell::new(Vec::new()) };
    static SCRATCH_DIRTY: Cell<(usize, usize, usize, usize)> = const { Cell::new((0, 0, 0, 0)) };
}

unsafe fn rasterize_aligned_mask(
    scratch: &DibSurface,
    font: HFONT,
    text: &str,
    pad_x: i32,
    max_w: i32,
    align_flag: u32,
) -> (i32, i32) {
    let sw = scratch.w as usize;
    let sh = scratch.h as usize;
    let buf = std::slice::from_raw_parts_mut(scratch.bits, sw * sh);
    let (dx0, dy0, dx1, dy1) = SCRATCH_DIRTY.with(Cell::get);
    if dx1 > dx0 && dy1 > dy0 && dx1 <= sw && dy1 <= sh {
        for y in dy0..dy1 {
            let row = y * sw;
            buf[row + dx0..row + dx1].fill(0);
        }
    } else {
        buf.fill(0);
    }

    let wide = to_wide(text);
    let old_f = SelectObject(scratch.dc, font);
    SetBkMode(scratch.dc, TRANSPARENT as i32);
    SetTextColor(scratch.dc, 0x00FF_FFFF);

    let mut measure = RECT {
        left: 0,
        top: 0,
        right: max_w,
        bottom: scratch.h,
    };
    DrawTextW(
        scratch.dc,
        wide.as_ptr(),
        -1,
        &mut measure,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    let text_w = (measure.right - measure.left).clamp(1, max_w);
    let text_left = if align_flag == DT_LEFT {
        pad_x
    } else if align_flag == DT_RIGHT {
        pad_x + (max_w - text_w)
    } else {
        pad_x + (max_w - text_w) / 2
    };

    let mut draw_rc = RECT {
        left: pad_x,
        top: 0,
        right: pad_x + max_w,
        bottom: scratch.h,
    };
    DrawTextW(
        scratch.dc,
        wide.as_ptr(),
        -1,
        &mut draw_rc,
        align_flag | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(scratch.dc, old_f);
    let nx0 = (text_left - 4).max(0) as usize;
    let nx1 = (text_left + text_w + 4).max(0).min(sw as i32) as usize;
    SCRATCH_DIRTY.with(|c| c.set((nx0, 0, nx1, sh)));
    (text_left, text_w)
}

unsafe fn with_cached_text_mask<R>(
    scratch: &DibSurface,
    font: HFONT,
    text: &str,
    pad_x: i32,
    max_w: i32,
    align_flag: u32,
    f: impl FnOnce(&CachedTextMask) -> R,
) -> R {
    let font_key = font as usize;
    let sw_i = scratch.w;
    let sh_i = scratch.h;
    let cached = TEXT_MASK_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache
            .iter()
            .position(|e| {
                e.font_key == font_key
                    && e.scratch_w == sw_i
                    && e.scratch_h == sh_i
                    && e.pad_x == pad_x
                    && e.max_w == max_w
                    && e.align_flag == align_flag
                    && e.text == text
            })
            .map(|pos| cache.remove(pos))
    });
    if let Some(entry) = cached {
        let res = f(&entry);
        TEXT_MASK_CACHE.with(|cell| cell.borrow_mut().push(entry));
        return res;
    }

    let (text_left, text_w) = rasterize_aligned_mask(scratch, font, text, pad_x, max_w, align_flag);
    let sw = sw_i as usize;
    let sh = sh_i as usize;
    let buf = std::slice::from_raw_parts(scratch.bits, sw * sh);
    let x0 = (text_left - 2).max(0) as usize;
    let x1 = (text_left + text_w + 2).max(0).min(sw_i) as usize;
    let mut min_y = sh;
    let mut max_y = 0usize;
    for y in 0..sh {
        let row = y * sw;
        if buf[row + x0..row + x1].iter().any(|&p| (p & 0xFF) > 2) {
            if y < min_y {
                min_y = y;
            }
            max_y = y + 1;
        }
    }
    let (y0, crop_h) = if max_y > min_y {
        (min_y, max_y - min_y)
    } else {
        (0, 0)
    };
    let crop_w = x1.saturating_sub(x0);
    let mut mask_u8 = Vec::with_capacity(crop_w * crop_h);
    for y in y0..y0 + crop_h {
        let row = y * sw;
        for &p in &buf[row + x0..row + x1] {
            mask_u8.push((p & 0xFF) as u8);
        }
    }
    let entry = CachedTextMask {
        font_key,
        scratch_w: sw_i,
        scratch_h: sh_i,
        pad_x,
        max_w,
        align_flag,
        text: text.to_string(),
        text_left,
        text_w,
        x0,
        y0,
        crop_w,
        crop_h,
        alpha: mask_u8,
    };
    let res = f(&entry);
    TEXT_MASK_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push(entry);
    });
    res
}

struct TextAlphaDraw<'a> {
    font: HFONT,
    text: &'a str,
    pad_x: i32,
    max_w: i32,
    align_flag: u32,
    dst_y0: i32,
    color: (u8, u8, u8),
    alpha: f32,
    shadow: bool,
}

unsafe fn draw_cached_text_alpha(
    pixels: &mut [u32],
    dims: (usize, usize),
    scratch: &DibSurface,
    spec: TextAlphaDraw<'_>,
) -> (i32, i32) {
    let TextAlphaDraw { font, text, pad_x, max_w, align_flag, dst_y0, color, alpha, shadow } = spec;
    let sa_q8 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    with_cached_text_mask(scratch, font, text, pad_x, max_w, align_flag, |entry| {
        blit_cached_alpha(pixels, dims, entry, AlphaBlitSpec { dst_y0, color, sa_q8, shadow });
        (entry.text_left, entry.text_w)
    })
}

struct AlphaBlitSpec {
    dst_y0: i32,
    color: (u8, u8, u8),
    sa_q8: u32,
    shadow: bool,
}

fn blit_cached_alpha(
    pixels: &mut [u32],
    dims: (usize, usize),
    entry: &CachedTextMask,
    spec: AlphaBlitSpec,
) {
    let (w, h) = dims;
    let AlphaBlitSpec { dst_y0, color, sa_q8, shadow } = spec;
    if sa_q8 == 0 || entry.crop_w == 0 || entry.crop_h == 0 {
        return;
    }
    let blend_q8 = |dst: u32, col: (u8, u8, u8), cov_q8: u32| -> u32 {
        let inv = 256 - cov_q8;
        let da = (dst >> 24) & 0xFF;
        let dr = (dst >> 16) & 0xFF;
        let dg = (dst >> 8) & 0xFF;
        let db = dst & 0xFF;
        let oa = (cov_q8 + ((da * inv) >> 8)).min(255);
        let r = ((col.0 as u32 * cov_q8 + dr * inv) >> 8).min(255);
        let g = ((col.1 as u32 * cov_q8 + dg * inv) >> 8).min(255);
        let b = ((col.2 as u32 * cov_q8 + db * inv) >> 8).min(255);
        (oa << 24) | (r << 16) | (g << 8) | b
    };
    let (cw, ch) = (entry.crop_w, entry.crop_h);
    if shadow {
        let sh_q8 = sa_q8 >> 1;
        for ry in 0..ch {
            let dy = dst_y0 + (entry.y0 + ry) as i32 + 1;
            if dy < 0 || dy >= h as i32 {
                continue;
            }
            let drow = dy as usize * w;
            let mrow = ry * cw;
            for rx in 0..cw {
                let cov = entry.alpha[mrow + rx] as u32;
                if cov > 2 {
                    let dx = entry.x0 + rx + 1;
                    if dx < w {
                        pixels[drow + dx] = blend_q8(pixels[drow + dx], (0, 0, 0), (cov * sh_q8) >> 8);
                    }
                }
            }
        }
    }
    for ry in 0..ch {
        let dy = dst_y0 + (entry.y0 + ry) as i32;
        if dy < 0 || dy >= h as i32 {
            continue;
        }
        let drow = dy as usize * w;
        let mrow = ry * cw;
        for rx in 0..cw {
            let cov = entry.alpha[mrow + rx] as u32;
            if cov > 2 {
                let dx = entry.x0 + rx;
                if dx < w {
                    pixels[drow + dx] = blend_q8(pixels[drow + dx], color, (cov * sa_q8) >> 8);
                }
            }
        }
    }
}

unsafe fn present_widget(hwnd: HWND) {
    let screen_dc = GetDC(ptr::null_mut());
    if screen_dc.is_null() {
        return;
    }
    let dpi = DPI_CELL.with(Cell::get);
    let scale_f = dpi.max(72) as f32 / 96.0;

    with_state(|state| {
        if !state.visible {
            return;
        }
        let w = state.win_w;
        let h = state.win_h;
        if w <= 0 || h <= 0 {
            return;
        }

        // Fast morph path: reuse the already-rendered target `state.surface` instead of
        // re-running FFT, lyrics, dancers, and overlay rendering on every transition frame.
        if state.form_morph.is_some()
            && state.morph_canvas_clean
            && state.surface.as_ref().is_some_and(|s| s.w == w && s.h == h)
        {
            let is_edge = state.settings.window_form == WindowForm::EdgeAura;
            let src_crop = if is_edge {
                let uh = h as usize;
                let rib_h = (state.edge_aura_h.round() as usize).clamp(12, uh);
                (uh - rib_h, rib_h)
            } else {
                (0, h as usize)
            };
            let eff_custom = if state.settings.palette == PaletteKind::Cover {
                state.cover_colors_smooth()
            } else {
                CustomColors::default()
            };
            let pal = state.settings.palette.colors_with_custom(eff_custom);
            if present_morph_composite(hwnd, screen_dc, state, src_crop, is_edge, pal) {
                return;
            }
        }

        let needs_new = state
            .surface
            .as_ref()
            .map(|s| s.w != w || s.h != h)
            .unwrap_or(true);
        if needs_new {
            if let Some(old) = state.surface.take() {
                old.destroy();
            }
            state.surface = DibSurface::new(screen_dc, w, h);
            state.edge_surface_clean = false;
            state.prev_edge_dirty_top = 0;
            state.edge_presented_geom = (0, 0, 0, 0);
        }
        let scratch_h = scale(42, dpi).max(24);
        let needs_scratch = state
            .text_scratch
            .as_ref()
            .map(|s| s.w != w || s.h != scratch_h)
            .unwrap_or(true);
        if needs_scratch {
            if let Some(old) = state.text_scratch.take() {
                old.destroy();
            }
            state.text_scratch = DibSurface::new(screen_dc, w, scratch_h);
        }
        let Some((surf_dc, surf_bits)) = state.surface.as_ref().map(|s| (s.dc, s.bits)) else {
            return;
        };

        let eff_mode = if state.settings.adaptive_mood {
            state.adaptive_mode_override.unwrap_or(state.settings.mode)
        } else {
            state.settings.mode
        };
        let eff_custom = if state.settings.palette == PaletteKind::Cover {
            state.cover_colors_smooth()
        } else {
            CustomColors::default()
        };
        let is_edge = state.settings.window_form == WindowForm::EdgeAura;
        let is_collapsed_island =
            state.settings.window_form == WindowForm::DynamicIsland && state.island_expand < 0.35;
        let show_progress_bar =
            !is_edge && !is_collapsed_island && state.media_info.duration_ms > 0 && h >= scale(110, dpi);
        let pixels = std::slice::from_raw_parts_mut(surf_bits, (w as usize) * (h as usize));
        let view = FrameView {
            bands: &state.analyzer.bands,
            peaks: &state.analyzer.peaks,
            stereo: &[],
            bass: state.analyzer.bass,
            mode: eff_mode,
            window_form: state.settings.window_form,
            edge_layout: state.settings.edge_layout,
            edge_intensity_pct: state.settings.edge_intensity_pct,
            palette: state.settings.palette,
            custom_colors: eff_custom,
            phase: state.analyzer.phase(),
            dpi,
            hover_anim: state.hover_anim,
            hover_btn: state.hover_btn,
            show_media_controls: state.settings.show_media_controls,
            is_playing: state.media_info.is_playing,
            show_repeat: state.show_repeat_now(),
            repeat_mode: state.effective_repeat_mode(),
            mini_mode: state.settings.mini_mode,
            volume_level: state.volume_level,
            volume_muted: state.volume_muted,
            vol_popup_open: state.vol_popup_visible,
            atmosphere_fx: state.settings.atmosphere_fx,
            show_progress_bar,
            timeline_hover: state.timeline_hover,
            timeline_hover_x: state.timeline_hover_x,
            reactivity: state.settings.scene_preset.reactivity(),
            island_expand: state.island_expand,
            ai_fx: state.viz_ai_fx,
            fx: &state.fx,
            joker: if state.settings.joker_mode && !is_edge && !is_collapsed_island {
                Some(&state.joker)
            } else {
                None
            },
            dancers: if state.settings.dancer_mode && !is_edge && !is_collapsed_island {
                &state.dancers
            } else {
                &[]
            },
        };
        let edge_memes_on = is_edge && (state.settings.dancer_mode || state.settings.joker_mode);
        let uw = w as usize;
        let uh = h as usize;
        let pal = state.settings.palette.colors_with_custom(eff_custom);
        let mut edge_cur_dirty_top = uh;
        if is_edge {
            let rib_h = (state.edge_aura_h.round() as usize).clamp(12, uh);
            let rib_top = uh - rib_h;
            let clear_from = if state.edge_surface_clean {
                state.prev_edge_dirty_top.min(rib_top)
            } else {
                0
            };
            if clear_from < rib_top {
                pixels[clear_from * uw..rib_top * uw].fill(0);
            }
            render_frame_pixels_with_crossfade(&mut pixels[rib_top * uw..], uw, rib_h, &view, None);
            edge_cur_dirty_top = rib_top;
        } else {
            state.edge_surface_clean = false;
            state.edge_presented_geom = (0, 0, 0, 0);
            let xfade = state
                .adaptive_crossfade
                .map(|(m, a)| (m, a, &mut state.crossfade_buf));
            render_frame_pixels_with_crossfade(pixels, uw, uh, &view, xfade);
        }

        let active_br = state.active_bridge();
        let src_hud_owned = if let Some(ref b) = active_br {
            let label = match b.volume_mode.as_str() {
                "player_api" | "player_ui" => format!("{} · Плеер", b.site),
                "media" => format!("{} · Вкладка", b.site),
                _ => b.site.clone(),
            };
            Some(label)
        } else {
            match state.volume.backend() {
                VolumeBackend::PlayerApi
                | VolumeBackend::PlayerUi
                | VolumeBackend::PlayerPending
                    if !state.media_info.app_name.is_empty() =>
                {
                    Some(format!("{} · Плеер", state.media_info.app_name))
                }
                VolumeBackend::PlayerMinimized if !state.media_info.app_name.is_empty() => {
                    Some(format!("{} · Свёрнут", state.media_info.app_name))
                }
                VolumeBackend::Mixer if !state.media_info.app_name.is_empty() => {
                    Some(format!("{} · Микшер", state.media_info.app_name))
                }
                _ => Some("Система".to_string()),
            }
        };
        let src_hud_opt = src_hud_owned.as_deref();
        let show_rep_now =
            is_music_player(&state.media_info.app_name) || active_br.is_some_and(|b| b.can_repeat);

        if is_edge {
            if edge_memes_on {
                if state.settings.dancer_mode {
                    for d in &state.dancers {
                        if let Some((y0, _)) = d.draw_edge_aura(pixels, uw, uh, scale_f, pal) {
                            edge_cur_dirty_top = edge_cur_dirty_top.min(y0);
                        }
                    }
                }
                if state.settings.joker_mode {
                    if let Some((y0, _)) = state.joker.draw_edge_aura(pixels, uw, uh, scale_f, pal) {
                        edge_cur_dirty_top = edge_cur_dirty_top.min(y0);
                    }
                }
            }
            if state.edge_aura_h >= scale(36, dpi) as f32 && state.hover_anim > 0.18 {
                let rib_band_top = uh.saturating_sub(edge_aura_ribbon_max_h(dpi).max(0) as usize);
                edge_cur_dirty_top = edge_cur_dirty_top.min(rib_band_top);
                let alpha = ((state.hover_anim - 0.18) / 0.82).clamp(0.0, 1.0) * 0.96;
                let (row_t, row_b) = edge_aura_top_row_y(h, dpi);
                let row_cy = (row_t + row_b) / 2;
                let (title_t, title_b) = edge_aura_title_row_y(h, dpi);
                let title_cy = (title_t + title_b) / 2;
                let dur = state.media_info.duration_ms;

                if state.settings.show_media {
                    let media_text = state.media_info.format_header_display();
                    if !media_text.is_empty() {
                        if let Some(scratch) = state.text_scratch.as_ref() {
                            let gr = edge_aura_gear_rect(w, h, dpi);
                            let show_time = dur > 0 && show_edge_aura_time(w, dpi);
                            let pad_x = scale(24, dpi);
                            let cap = edge_aura_capsule_rect(
                                w,
                                h,
                                dpi,
                                state.settings.show_media_controls,
                                show_rep_now,
                                state.settings.edge_layout,
                            );
                            let cap_cx = (cap.0 + cap.2) / 2;
                            let max_cap_title_w = (w - pad_x * 2).min(scale(560, dpi)).max(0);
                            let (title_x, title_max_w, title_align) = match state.settings.edge_layout {
                                EdgeLayoutPreset::Center => {
                                    let half_room = cap_cx.min(w - cap_cx) - pad_x;
                                    let tw = (half_room * 2).min(max_cap_title_w).max(0);
                                    (cap_cx - tw / 2, tw, DT_CENTER)
                                }
                                EdgeLayoutPreset::Left => {
                                    let tr = w - pad_x;
                                    (cap.0, (tr - cap.0).min(scale(560, dpi)).max(0), DT_LEFT)
                                }
                                EdgeLayoutPreset::Right => {
                                    let tl = pad_x;
                                    let tw = (cap.2 - tl).min(scale(560, dpi)).max(0);
                                    (cap.2 - tw, tw, DT_RIGHT)
                                }
                            };
                            if title_max_w >= scale(28, dpi) {
                                draw_cached_text_alpha(
                                    pixels,
                                    (uw, uh),
                                    scratch,
                                    TextAlphaDraw {
                                        font: state.font_title,
                                        text: &media_text,
                                        pad_x: title_x,
                                        max_w: title_max_w,
                                        align_flag: title_align,
                                        dst_y0: title_cy - scratch.h / 2,
                                        color: pal.text,
                                        alpha,
                                        shadow: true,
                                    },
                                );
                            }
                            if show_time {
                                let time_label = format!(
                                    "{} / {}",
                                    format_mm_ss(state.media_info.estimated_position_ms()),
                                    format_mm_ss(dur)
                                );
                                let rx1 = gr.0 - scale(14, dpi);
                                let right_max_w = scale(104, dpi);
                                let rx0 = (rx1 - right_max_w).max(0);
                                if rx1 - rx0 >= scale(40, dpi) {
                                    draw_cached_text_alpha(
                                        pixels,
                                        (uw, uh),
                                        scratch,
                                        TextAlphaDraw {
                                            font: state.font_mono,
                                            text: &time_label,
                                            pad_x: rx0,
                                            max_w: (rx1 - rx0).max(40),
                                            align_flag: DT_RIGHT,
                                            dst_y0: row_cy - scratch.h / 2,
                                            color: pal.muted,
                                            alpha: alpha * 0.94,
                                            shadow: true,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
                draw_edge_aura_controls(pixels, uw, uh, &view);

                // Bottom interactive seek/progress bar + hover timestamp tooltip
                if dur > 0 && state.edge_aura_h >= scale(48, dpi) as f32 {
                    draw_edge_aura_progress_bar(
                        pixels,
                        (uw, uh),
                        ProgressBarSpec {
                            dpi,
                            pos_ms: state.media_info.estimated_position_ms(),
                            dur_ms: dur,
                            pal,
                            anim: alpha,
                            hover_expand: state.timeline_hover,
                            hover_x: state.timeline_hover_x,
                        },
                    );
                    if state.timeline_hover > 0.35 {
                        if let Some(scratch) = state.text_scratch.as_ref() {
                            let (tl_l, tl_t, tl_r, _) = edge_aura_progress_rect(w, h, dpi);
                            if let Some(hx) = state.timeline_hover_x.filter(|&x| x >= tl_l && x <= tl_r) {
                                let tw_f = (tl_r - tl_l).max(1) as f32;
                                let frac = ((hx - tl_l) as f32 / tw_f).clamp(0.0, 1.0);
                                let hover_ms = (frac as f64 * dur as f64).round() as u64;
                                let text = format!("{} / {}", format_mm_ss(hover_ms), format_mm_ss(dur));
                                let text_a_q8 = (0.96 * state.timeline_hover.clamp(0.0, 1.0) * 256.0) as u32;
                                with_cached_text_mask(
                                    scratch,
                                    state.font_mono,
                                    &text,
                                    scale(10, dpi),
                                    (w - scale(20, dpi)).max(40),
                                    DT_CENTER,
                                    |entry| {
                                        let pill_w = entry.text_w as f32 + scale(16, dpi) as f32;
                                        let pill_h = scale(18, dpi) as f32;
                                        let pill_cx = (hx as f32).clamp(
                                            scale(12, dpi) as f32 + pill_w * 0.5,
                                            (w - scale(12, dpi)) as f32 - pill_w * 0.5,
                                        );
                                        let pill_cy = (tl_t as f32 - pill_h * 0.5 - 2.0 * scale_f)
                                            .max(pill_h * 0.5 + 2.0);
                                        let p_hw = pill_w * 0.5;
                                        let p_hh = pill_h * 0.5;
                                        let bg_a = 0.90 * state.timeline_hover.clamp(0.0, 1.0);
                                        for yy in (pill_cy - p_hh - 1.5).floor().max(0.0) as i32
                                            ..=(pill_cy + p_hh + 1.5).ceil().min(h as f32 - 1.0) as i32
                                        {
                                            for xx in (pill_cx - p_hw - 1.5).floor().max(0.0) as i32
                                                ..=(pill_cx + p_hw + 1.5).ceil().min(w as f32 - 1.0) as i32
                                            {
                                                let d = sd_round_rect(xx as f32 + 0.5, yy as f32 + 0.5, pill_cx, pill_cy, p_hw, p_hh, p_hh);
                                                if d < 0.8 {
                                                    blend_premul_px(pixels, uw, uh, xx, yy, (14, 14, 18), (0.8 - d).clamp(0.0, 1.0) * bg_a);
                                                }
                                                if d.abs() < 0.9 {
                                                    blend_premul_px(pixels, uw, uh, xx, yy, (72, 72, 82), (1.0 - d.abs() / 0.9).clamp(0.0, 1.0) * bg_a);
                                                }
                                            }
                                        }
                                        let shift_x = (pill_cx - (entry.text_left as f32 + entry.text_w as f32 * 0.5)).round() as i32;
                                        let dst_y0 = (pill_cy - scratch.h as f32 * 0.5).round() as i32;
                                        let (cw, ch) = (entry.crop_w, entry.crop_h);
                                        for ry in 0..ch {
                                            let dy = dst_y0 + (entry.y0 + ry) as i32;
                                            if dy < 0 || dy >= h {
                                                continue;
                                            }
                                            let mrow = ry * cw;
                                            for rx in 0..cw {
                                                let cov = entry.alpha[mrow + rx] as u32;
                                                if cov > 2 {
                                                    blend_premul_px_q8(
                                                        pixels,
                                                        uw,
                                                        uh,
                                                        (entry.x0 + rx) as i32 + shift_x,
                                                        dy,
                                                        pal.text,
                                                        (cov * text_a_q8) >> 8,
                                                    );
                                                }
                                            }
                                        }
                                    },
                                );
                            }
                        }
                    }
                }
            }
            // EdgeAura synced lyrics + living typography + instrumental bloom
            let edge_subs_enabled =
                state.settings.edge_show_subtitles && state.settings.show_lyrics;
            if edge_subs_enabled && h > edge_aura_ribbon_max_h(dpi) + scale(40, dpi) {
                let h_raw = state.hover_anim.clamp(0.0, 1.0);
                let h_ease = h_raw * h_raw * (3.0 - 2.0 * h_raw);
                let text_scale = 0.72 + 0.28 * h_ease;
                let active_op = 0.72 + 0.28 * h_ease;
                let side_op_mul = 0.72 + 0.28 * h_ease;
                let shadow_col = (6, 8, 12);

                let lw = state.lyric_window.prev.trim();
                let cur = state.lyric_window.current.trim();
                let nxt = state.lyric_window.next.trim();
                let out_prev = state.lyric_out_prev.trim();
                let out_cur = state.lyric_out_cur.trim();
                let raw_t = state.lyric_trans.clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - raw_t).powi(3);
                let transitioning = raw_t < 0.995;

                let has_lyrics_text = state.settings.show_lyrics
                    && (!cur.is_empty()
                        || !nxt.is_empty()
                        || (transitioning && (!out_cur.is_empty() || !out_prev.is_empty())));
                let has_bloom = state.settings.show_lyrics
                    && cur.is_empty()
                    && state.instrumental_fade > 0.05;

                if has_lyrics_text || has_bloom {
                    let collapsed_floor =
                        (state.edge_aura_h * 0.48).clamp(8.0 * scale_f, 28.0 * scale_f);
                    let controls_top = if state.settings.show_media {
                        edge_aura_title_row_y(h, dpi).0 as f32
                    } else {
                        (edge_aura_top_row_y(h, dpi).0 - scale(5, dpi)) as f32
                    };
                    let hovered_floor = (uh as f32 - controls_top + 6.0 * scale_f).max(24.0 * scale_f);
                    let floor_h = collapsed_floor + (hovered_floor - collapsed_floor) * h_ease;
                    let sub_bottom_f = (uh as f32 - floor_h).max(24.0 * scale_f);
                    let lyric_max_w = (w - scale(48, dpi)).min(scale(780, dpi)).max(120);
                    let pad_x = (w - lyric_max_w) / 2;
                    let center_x = w as f32 * 0.5;
                    let lyrics_bottom_f = sub_bottom_f.max(24.0 * scale_f);
                    let stage_h_f = ((54.0 + 28.0 * h_ease) * scale_f)
                        .min(lyrics_bottom_f - 2.0 * scale_f)
                        .max(20.0 * scale_f);
                    let stage_top = (lyrics_bottom_f - stage_h_f).round().max(0.0) as i32;
                    let clip_y1 = lyrics_bottom_f
                        .round()
                        .clamp(stage_top as f32 + 1.0, h as f32) as i32;
                    let center_y = stage_top as f32 + (clip_y1 - stage_top) as f32 * 0.52;
                    let line_gap = ((19.0 + 9.0 * h_ease) * scale_f)
                        .min((clip_y1 - stage_top) as f32 * 0.36);

                    {
                        let max_chars = [
                            cur.chars().count(),
                            nxt.chars().count(),
                            lw.chars().count(),
                        ]
                        .into_iter()
                        .max()
                        .unwrap_or(16);
                        let scrim_w = (max_chars as f32 * 11.5 * scale_f * text_scale)
                            .clamp(180.0 * scale_f, lyric_max_w as f32);
                        let scrim_top = (stage_top - scale(4, dpi)).max(0);
                        let scrim_bot =
                            (uh as f32 - floor_h + 10.0 * scale_f).round().min(h as f32) as i32;
                        draw_edge_subtitle_scrim(
                            pixels,
                            (uw, uh),
                            SubtitleScrimSpec {
                                center_x,
                                span_w: scrim_w,
                                y_bounds: (scrim_top, scrim_bot),
                                pal,
                                alpha: 0.46 + 0.18 * h_ease,
                                scale_f,
                            },
                        );
                        edge_cur_dirty_top = edge_cur_dirty_top.min(scrim_top.max(0) as usize);
                    }

                    if has_bloom {
                        let bloom_pad = (30.0 * scale_f * text_scale).ceil() as i32;
                        edge_cur_dirty_top =
                            edge_cur_dirty_top.min((center_y as i32 - bloom_pad).max(0) as usize);
                        draw_instrumental_bloom_ex(
                            pixels,
                            (uw, uh),
                            BloomSpec {
                                center: (center_x, center_y),
                                scale_f: scale_f * text_scale,
                                phase: state.analyzer.phase(),
                                pal,
                                open_factor: state.instrumental_fade,
                                opacity: active_op,
                                premul: true,
                            },
                        );
                    }

                    if has_lyrics_text {
                        edge_cur_dirty_top = edge_cur_dirty_top.min(stage_top.max(0) as usize);
                        if let Some(scratch) = state.text_scratch.as_ref() {
                            let sh_half = scratch.h as f32 * 0.5;
                            let sc_t = 1.0 - ease;

                            if transitioning {
                                if !out_prev.is_empty() {
                                    let py = center_y - line_gap - ease * line_gap;
                                    let alpha = (0.34 * (1.0 - ease) * side_op_mul).clamp(0.0, 1.0);
                                    with_cached_text_mask(
                                        scratch,
                                        state.font_lyric_side,
                                        out_prev,
                                        pad_x,
                                        lyric_max_w,
                                        DT_CENTER,
                                        |e| {
                                            let src_cx = e.text_left as f32 + e.text_w as f32 * 0.5;
                                            composite_text_mask_premul_scaled_u8(
                                                pixels,
                                                (uw, uh),
                                                ScaledTextMaskSpec {
                                                    mask: &e.alpha,
                                                    crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                    pivot: (src_cx, sh_half),
                                                    dst_center: (center_x, py),
                                                    scale: text_scale,
                                                    clip_y: (stage_top, clip_y1),
                                                    dst_clip_x: (0, w),
                                                    color: pal.text,
                                                    alpha,
                                                    shadow: Some((shadow_col, 0.58)),
                                                },
                                            );
                                        },
                                    );
                                }
                                if !out_cur.is_empty() {
                                    let py = center_y - ease * line_gap;
                                    let target_a = if !lw.is_empty() && lw == out_cur {
                                        0.34 * side_op_mul
                                    } else {
                                        0.0
                                    };
                                    let alpha = (0.86 * active_op * (1.0 - ease) + target_a * ease)
                                        .clamp(0.0, 1.0);
                                    with_cached_text_mask(
                                        scratch,
                                        state.font_lyric_side,
                                        out_cur,
                                        pad_x,
                                        lyric_max_w,
                                        DT_CENTER,
                                        |e| {
                                            let src_cx = e.text_left as f32 + e.text_w as f32 * 0.5;
                                            composite_text_mask_premul_scaled_u8(
                                                pixels,
                                                (uw, uh),
                                                ScaledTextMaskSpec {
                                                    mask: &e.alpha,
                                                    crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                    pivot: (src_cx, sh_half),
                                                    dst_center: (center_x, py),
                                                    scale: text_scale,
                                                    clip_y: (stage_top, clip_y1),
                                                    dst_clip_x: (0, w),
                                                    color: pal.text,
                                                    alpha,
                                                    shadow: Some((shadow_col, 0.58)),
                                                },
                                            );
                                        },
                                    );
                                }
                            } else if !lw.is_empty() {
                                let py = center_y - line_gap;
                                let alpha = (0.34 * side_op_mul).clamp(0.0, 1.0);
                                with_cached_text_mask(
                                    scratch,
                                    state.font_lyric_side,
                                    lw,
                                    pad_x,
                                    lyric_max_w,
                                    DT_CENTER,
                                    |e| {
                                        let src_cx = e.text_left as f32 + e.text_w as f32 * 0.5;
                                        composite_text_mask_premul_scaled_u8(
                                            pixels,
                                            (uw, uh),
                                            ScaledTextMaskSpec {
                                                mask: &e.alpha,
                                                crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                pivot: (src_cx, sh_half),
                                                dst_center: (center_x, py),
                                                scale: text_scale,
                                                clip_y: (stage_top, clip_y1),
                                                dst_clip_x: (0, w),
                                                color: pal.text,
                                                alpha,
                                                shadow: Some((shadow_col, 0.58)),
                                            },
                                        );
                                    },
                                );
                            }

                            let shift = sc_t * line_gap;
                            let enter = ease;

                            if !cur.is_empty() {
                                let pitch_lift = if state.settings.living_lyrics {
                                    (state.viz_ai_fx.melody_pitch - 0.5) * 6.0 * scale_f * text_scale
                                } else {
                                    0.0
                                };
                                let drop_pop = if state.settings.living_lyrics {
                                    (state.lyric_window.word_pulse * 4.5
                                        + state.viz_ai_fx.drop * 2.0
                                        + state.viz_ai_fx.kick_pulse * 2.0)
                                        * scale_f
                                        * text_scale
                                } else {
                                    0.0
                                };
                                let cy = center_y + shift
                                    - 1.5 * scale_f * text_scale * enter
                                    - pitch_lift
                                    - drop_pop * 0.45;
                                let enter_gain = (0.30 + 0.70 * enter).clamp(0.0, 1.0);
                                with_cached_text_mask(
                                    scratch,
                                    state.font_lyric_active,
                                    cur,
                                    pad_x,
                                    lyric_max_w,
                                    DT_CENTER,
                                    |e| {
                                        let src_cx = e.text_left as f32 + e.text_w as f32 * 0.5;
                                        if state.settings.living_lyrics
                                            && !state.lyric_window.words_progress.is_empty()
                                            && state.lyric_window.words_progress.len() <= 14
                                        {
                                            let chord_shift =
                                                state.viz_ai_fx.chord_shift.sin() * 0.5 + 0.5;
                                            let active_tint = lerp_rgb(
                                                pal.accent,
                                                pal.stop_c,
                                                chord_shift * 0.45,
                                            );
                                            let word_cnt = state.lyric_window.words_progress.len();
                                            let scaled_w = e.text_w as f32 * text_scale;
                                            let scaled_left = center_x - scaled_w * 0.5;
                                            let spans = measure_word_x_spans(
                                                scratch,
                                                state.font_lyric_active,
                                                &state.lyric_window.words_progress,
                                                0.0,
                                                e.text_w as f32,
                                            );
                                            for (wi, (_wd, wp)) in
                                                state.lyric_window.words_progress.iter().enumerate()
                                            {
                                                let (sx0, sx1) = spans[wi];
                                                let mut dx0 = (scaled_left + sx0 * text_scale).round() as i32;
                                                let mut dx1 = (scaled_left + sx1 * text_scale).round() as i32;
                                                if wi == 0 {
                                                    dx0 = (dx0 - 4).max(0);
                                                }
                                                if wi + 1 == word_cnt {
                                                    dx1 = (dx1 + 4).min(w);
                                                }
                                                if dx1 <= dx0 {
                                                    continue;
                                                }
                                                let is_active = wi
                                                    == state.lyric_window.active_word_idx
                                                    && *wp > 0.0
                                                    && *wp < 1.0;
                                                let bounce_scale =
                                                    if state.lyric_window.has_word_timing {
                                                        4.8
                                                    } else {
                                                        3.2
                                                    };
                                                let wy_off = if is_active {
                                                    -(state.lyric_window.word_pulse
                                                        * bounce_scale
                                                        * scale_f
                                                        * text_scale)
                                                } else {
                                                    0.0
                                                };
                                                let col = if is_active {
                                                    lerp_rgb(
                                                        active_tint,
                                                        (255, 255, 255),
                                                        0.35 + state.lyric_window.word_pulse * 0.35,
                                                    )
                                                } else if *wp >= 0.99 {
                                                    lerp_rgb(pal.text, (255, 255, 255), 0.22)
                                                } else {
                                                    pal.text
                                                };
                                                let base_a = if is_active {
                                                    1.0
                                                } else if *wp >= 0.99 {
                                                    0.86
                                                } else {
                                                    0.36
                                                };
                                                composite_text_mask_premul_scaled_u8(
                                                    pixels,
                                                    (uw, uh),
                                                    ScaledTextMaskSpec {
                                                        mask: &e.alpha,
                                                        crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                        pivot: (src_cx, sh_half),
                                                        dst_center: (center_x, cy + wy_off),
                                                        scale: text_scale,
                                                        clip_y: (stage_top, clip_y1),
                                                        dst_clip_x: (dx0, dx1),
                                                        color: col,
                                                        alpha: (base_a * enter_gain * active_op)
                                                            .clamp(0.0, 1.0),
                                                        shadow: Some((shadow_col, 0.68)),
                                                    },
                                                );
                                            }
                                        } else {
                                            composite_karaoke_mask_premul_scaled_u8(
                                                pixels,
                                                (uw, uh),
                                                ScaledKaraokeMaskSpec {
                                                    mask: &e.alpha,
                                                    crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                    pivot: (src_cx, sh_half),
                                                    dst_center: (center_x, cy),
                                                    scale: text_scale,
                                                    clip_y: (stage_top, clip_y1),
                                                    text_w: e.text_w as f32,
                                                    progress: state.lyric_window.progress,
                                                    enter: enter_gain,
                                                    opacity: active_op,
                                                    scale_f,
                                                    pal,
                                                },
                                            );
                                        }
                                    },
                                );
                            }

                            if !nxt.is_empty() {
                                let ny = center_y + line_gap + shift;
                                let alpha = (0.34 * enter * side_op_mul).clamp(0.0, 1.0);
                                with_cached_text_mask(
                                    scratch,
                                    state.font_lyric_side,
                                    nxt,
                                    pad_x,
                                    lyric_max_w,
                                    DT_CENTER,
                                    |e| {
                                        let src_cx = e.text_left as f32 + e.text_w as f32 * 0.5;
                                        composite_text_mask_premul_scaled_u8(
                                            pixels,
                                            (uw, uh),
                                            ScaledTextMaskSpec {
                                                mask: &e.alpha,
                                                crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                pivot: (src_cx, sh_half),
                                                dst_center: (center_x, ny),
                                                scale: text_scale,
                                                clip_y: (stage_top, clip_y1),
                                                dst_clip_x: (0, w),
                                                color: pal.text,
                                                alpha,
                                                shadow: Some((shadow_col, 0.58)),
                                            },
                                        );
                                    },
                                );
                            }
                        }
                    }

                }
            }

            if state.volume_hud_timer > 0.02 && state.vol_popup_anim <= 0.15 {
                if let Some(scratch) = state.text_scratch.as_ref() {
                    let hud_a = (state.volume_hud_timer / 0.45).clamp(0.0, 1.0);
                    let (hud_center, hud_src) = if state.edge_aura_h >= scale(36, dpi) as f32
                        && state.hover_anim > 0.18
                        && show_edge_aura_time(w, dpi)
                    {
                        let cap = edge_aura_capsule_rect(
                            w,
                            h,
                            dpi,
                            state.settings.show_media_controls,
                            show_rep_now,
                            state.settings.edge_layout,
                        );
                        let gr = edge_aura_gear_rect(w, h, dpi);
                        let right_x = if state.media_info.duration_ms > 0 {
                            gr.0 - scale(118, dpi)
                        } else {
                            gr.0 - scale(8, dpi)
                        };
                        let (row_t, row_b) = edge_aura_top_row_y(h, dpi);
                        let (cx, avail_w) = match state.settings.edge_layout {
                            EdgeLayoutPreset::Right => (
                                (scale(24, dpi) + cap.0) as f32 * 0.5,
                                cap.0 - scale(24, dpi),
                            ),
                            EdgeLayoutPreset::Center | EdgeLayoutPreset::Left => (
                                (cap.2 + right_x) as f32 * 0.5,
                                right_x - cap.2,
                            ),
                        };
                        let src = if avail_w >= scale(180, dpi) {
                            src_hud_opt
                        } else {
                            None
                        };
                        let center = if avail_w < scale(120, dpi) {
                            (w as f32 * 0.5, (row_t + row_b) as f32 * 0.5)
                        } else {
                            (cx, (row_t + row_b) as f32 * 0.5)
                        };
                        (center, src)
                    } else {
                        let rib_h = (state.edge_aura_h.round() as i32).clamp(12, h);
                        ((w as f32 * 0.5, (h - rib_h / 2) as f32), src_hud_opt)
                    };
                    let hud_top = (hud_center.1 - 20.0 * scale_f).floor().max(0.0) as usize;
                    edge_cur_dirty_top = edge_cur_dirty_top.min(hud_top);
                    draw_volume_hud_overlay(
                        pixels,
                        (uw, uh),
                        scratch,
                        VolumeHudDraw {
                            font_mono: state.font_mono,
                            center: hud_center,
                            level: state.volume_level,
                            muted: state.volume_muted,
                            source_label: hud_src,
                            alpha: hud_a,
                            pal,
                            scale_f,
                            is_premul: true,
                        },
                    );
                }
            }
            if state.tooltip_timer >= 0.35 && state.hover_anim > 0.25 && state.drag == DragAction::None {
                if let Some(tip) = tooltip_label_for_btn(
                    state.tooltip_hover_btn,
                    state.media_info.is_playing,
                    state.settings.mini_mode,
                    state.media_info.repeat_mode,
                ) {
                    if let Some(scratch) = state.text_scratch.as_ref() {
                        let m = edge_aura_media_rects(w, h, dpi, show_rep_now, state.settings.edge_layout);
                        let cap = edge_aura_capsule_rect(
                            w,
                            h,
                            dpi,
                            state.settings.show_media_controls,
                            show_rep_now,
                            state.settings.edge_layout,
                        );
                        let raw_anchor = match state.tooltip_hover_btn {
                            HoverButton::MediaPrev => m.prev,
                            HoverButton::MediaPlay => m.play,
                            HoverButton::MediaNext => m.next,
                            HoverButton::MediaRepeat => m.repeat.unwrap_or(m.play),
                            HoverButton::VolumeMute => edge_aura_volume_rect(
                                w, h, dpi, state.settings.show_media_controls, show_rep_now, state.settings.edge_layout,
                            ),
                            HoverButton::EdgeGear => edge_aura_gear_rect(w, h, dpi),
                            _ => (0, 0, 0, 0),
                        };
                        let lift_top = if state.settings.show_media
                            && state.tooltip_hover_btn != HoverButton::EdgeGear
                        {
                            edge_aura_title_row_y(h, dpi).0
                        } else {
                            cap.1
                        };
                        let anchor = (raw_anchor.0, lift_top, raw_anchor.2, raw_anchor.3);
                        if anchor.2 > anchor.0 {
                            let tip_top = (anchor.1 - scale(28, dpi)).max(0) as usize;
                            edge_cur_dirty_top = edge_cur_dirty_top.min(tip_top);
                            draw_button_tooltip(
                            pixels,
                            (uw, uh),
                            scratch,
                            TooltipDraw { font_mono: state.font_mono, anchor, text: tip, dpi, is_premul: true },
                        );
                        }
                    }
                }
            }
            let cur_geom = (state.win_x, state.win_y, w, h);
            let geom_same = state.edge_surface_clean && state.edge_presented_geom == cur_geom;
            let upload_top = if geom_same {
                state.prev_edge_dirty_top.min(edge_cur_dirty_top)
            } else {
                0
            };
            if state.form_morph.is_some() {
                let rib_h = (state.edge_aura_h.round() as usize).clamp(12, uh);
                let rib_top = uh - rib_h;
                if present_morph_composite(
                    hwnd,
                    screen_dc,
                    state,
                    (rib_top, rib_h),
                    true,
                    pal,
                ) {
                    return;
                }
            }
            state.prev_edge_dirty_top = edge_cur_dirty_top;
            state.edge_surface_clean = true;
            state.edge_presented_geom = cur_geom;

            let pt_dst = POINT { x: state.win_x, y: state.win_y };
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: state.settings.alpha_byte(),
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            if geom_same && upload_top > 0 && upload_top < uh {
                let dirty_rc = RECT {
                    left: 0,
                    top: upload_top as i32,
                    right: w,
                    bottom: h,
                };
                let ulwi = UPDATELAYEREDWINDOWINFO {
                    cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    hdcDst: screen_dc,
                    pptDst: &pt_dst,
                    psize: &size,
                    hdcSrc: surf_dc,
                    pptSrc: &pt_src,
                    crKey: 0,
                    pblend: &blend,
                    dwFlags: ULW_ALPHA,
                    prcDirty: &dirty_rc,
                };
                let _ = UpdateLayeredWindowIndirect(hwnd, &ulwi);
            } else {
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    &pt_dst,
                    &size,
                    surf_dc,
                    &pt_src,
                    0,
                    &blend,
                    ULW_ALPHA,
                );
            }
            return;
        }

        // Liner-style upper dynamic karaoke lyrics (zero-GDI cached glyph masks)
        if state.settings.show_lyrics && !is_collapsed_island && h >= scale(100, dpi) {
            if let Some(scratch) = state.text_scratch.as_ref() {
                let lw = state.lyric_window.prev.trim();
                let cur = state.lyric_window.current.trim();
                let nxt = state.lyric_window.next.trim();
                let out_prev = state.lyric_out_prev.trim();
                let out_cur = state.lyric_out_cur.trim();
                let pad_x = scale(22, dpi);
                let max_w = (w - pad_x * 2).max(20);
                let stage_top = scale(38, dpi);
                let compact = h < scale(165, dpi);
                let stage_h = if compact {
                    scale(34, dpi)
                } else {
                    ((h as f32 * 0.44).round() as i32).clamp(scale(84, dpi), scale(134, dpi))
                };
                let clip_y1 = (stage_top + stage_h).min(h - scale(10, dpi));
                let raw_t = state.lyric_trans.clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - raw_t).powi(3);
                let transitioning = raw_t < 0.995;

                if cur.is_empty() && state.instrumental_fade > 0.05 && !compact {
                    draw_instrumental_bloom(
                        pixels,
                        (uw, uh),
                        (w as f32 * 0.5, stage_top as f32 + stage_h as f32 * 0.48),
                        scale_f,
                        state.analyzer.phase(),
                        pal,
                        state.instrumental_fade,
                    );
                }

                if !cur.is_empty()
                    || !nxt.is_empty()
                    || (transitioning && (!out_cur.is_empty() || !out_prev.is_empty()))
                {
                    if compact {
                        let cy = (stage_top + clip_y1) as f32 * 0.5;
                        if transitioning && !out_cur.is_empty() {
                            let oy = (cy - ease * 11.0 * scale_f).round() as i32 - scratch.h / 2;
                            with_cached_text_mask(
                                scratch,
                                state.font_lyric_side,
                                out_cur,
                                pad_x,
                                max_w,
                                DT_CENTER,
                                |e| {
                                    composite_text_mask_u8(
                                        pixels,
                                        (uw, uh),
                                        TextMaskSpec {
                                            mask: &e.alpha,
                                            crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                            dst_y0: oy,
                                            clip_y: (stage_top, clip_y1),
                                            scan_x: (
                                                (e.text_left - 2).max(0) as usize,
                                                (e.text_left + e.text_w + 2).max(0) as usize,
                                            ),
                                            color: pal.text,
                                            alpha: (1.0 - ease) * 0.85,
                                            shadow_col: Some(pal.bg),
                                        },
                                    );
                                },
                            );
                        }
                        let dst_y0 =
                            (cy + (1.0 - ease) * 11.0 * scale_f).round() as i32 - scratch.h / 2;
                        if !cur.is_empty() {
                            with_cached_text_mask(
                                scratch,
                                state.font_lyric_side,
                                cur,
                                pad_x,
                                max_w,
                                DT_CENTER,
                                |e| {
                                    composite_karaoke_mask_u8(
                                        pixels,
                                        (uw, uh),
                                        KaraokeMaskSpec {
                                            mask: &e.alpha,
                                            crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                            dst_y0,
                                            clip_y: (stage_top, clip_y1),
                                            text_span: (e.text_left as f32, e.text_w as f32),
                                            progress: state.lyric_window.progress,
                                            enter: ease,
                                            scale_f,
                                            pal,
                                        },
                                    );
                                },
                            );
                        } else if !nxt.is_empty() {
                            with_cached_text_mask(
                                scratch,
                                state.font_lyric_side,
                                nxt,
                                pad_x,
                                max_w,
                                DT_CENTER,
                                |e| {
                                    composite_text_mask_u8(
                                        pixels,
                                        (uw, uh),
                                        TextMaskSpec {
                                            mask: &e.alpha,
                                            crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                            dst_y0,
                                            clip_y: (stage_top, clip_y1),
                                            scan_x: (
                                                (e.text_left - 2).max(0) as usize,
                                                (e.text_left + e.text_w + 2).max(0) as usize,
                                            ),
                                            color: pal.text,
                                            alpha: 0.36 * ease,
                                            shadow_col: Some(pal.bg),
                                        },
                                    );
                                },
                            );
                        }
                    } else {
                        let center_y = stage_top as f32 + stage_h as f32 * 0.48;
                        let line_gap = (31.0 * scale_f).min(stage_h as f32 * 0.34);
                        let sc = 1.0 - ease;

                        if transitioning {
                            if !out_prev.is_empty() {
                                let py = (center_y - line_gap - ease * line_gap).round() as i32;
                                with_cached_text_mask(
                                    scratch,
                                    state.font_lyric_side,
                                    out_prev,
                                    pad_x,
                                    max_w,
                                    DT_CENTER,
                                    |e| {
                                        composite_text_mask_u8(
                                            pixels,
                                            (uw, uh),
                                            TextMaskSpec {
                                                mask: &e.alpha,
                                                crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                dst_y0: py - scratch.h / 2,
                                                clip_y: (stage_top, clip_y1),
                                                scan_x: (
                                                    (e.text_left - 2).max(0) as usize,
                                                    (e.text_left + e.text_w + 2).max(0) as usize,
                                                ),
                                                color: pal.text,
                                                alpha: (0.42 * (1.0 - ease)).clamp(0.0, 1.0),
                                                shadow_col: Some(pal.bg),
                                            },
                                        );
                                    },
                                );
                            }
                            if !out_cur.is_empty() {
                                let py = (center_y - ease * line_gap).round() as i32;
                                let target_a = if !lw.is_empty() && lw == out_cur { 0.42 } else { 0.0 };
                                let alpha = (0.86 * (1.0 - ease) + target_a * ease).clamp(0.0, 1.0);
                                with_cached_text_mask(
                                    scratch,
                                    state.font_lyric_side,
                                    out_cur,
                                    pad_x,
                                    max_w,
                                    DT_CENTER,
                                    |e| {
                                        composite_text_mask_u8(
                                            pixels,
                                            (uw, uh),
                                            TextMaskSpec {
                                                mask: &e.alpha,
                                                crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                dst_y0: py - scratch.h / 2,
                                                clip_y: (stage_top, clip_y1),
                                                scan_x: (
                                                    (e.text_left - 2).max(0) as usize,
                                                    (e.text_left + e.text_w + 2).max(0) as usize,
                                                ),
                                                color: pal.text,
                                                alpha,
                                                shadow_col: Some(pal.bg),
                                            },
                                        );
                                    },
                                );
                            }
                        } else if !lw.is_empty() {
                            let py = (center_y - line_gap).round() as i32;
                            with_cached_text_mask(
                                scratch,
                                state.font_lyric_side,
                                lw,
                                pad_x,
                                max_w,
                                DT_CENTER,
                                |e| {
                                    composite_text_mask_u8(
                                        pixels,
                                        (uw, uh),
                                        TextMaskSpec {
                                            mask: &e.alpha,
                                            crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                            dst_y0: py - scratch.h / 2,
                                            clip_y: (stage_top, clip_y1),
                                            scan_x: (
                                                (e.text_left - 2).max(0) as usize,
                                                (e.text_left + e.text_w + 2).max(0) as usize,
                                            ),
                                            color: pal.text,
                                            alpha: 0.42,
                                            shadow_col: Some(pal.bg),
                                        },
                                    );
                                },
                            );
                        }

                        let shift = sc * line_gap;
                        let enter = ease;

                        if !cur.is_empty() {
                            let pitch_lift = if state.settings.living_lyrics {
                                (state.viz_ai_fx.melody_pitch - 0.5) * 6.0 * scale_f
                            } else {
                                0.0
                            };
                            let drop_pop = if state.settings.living_lyrics {
                                (state.lyric_window.word_pulse * 4.5
                                    + state.viz_ai_fx.drop * 2.0
                                    + state.viz_ai_fx.kick_pulse * 2.0)
                                    * scale_f
                            } else {
                                0.0
                            };
                            let lift_budget = (line_gap - 19.0 * scale_f).max(2.0 * scale_f);
                            let total_lift = (pitch_lift + drop_pop * 0.45).min(lift_budget * 0.55);
                            let cy = (center_y + shift - 1.5 * scale_f * enter - total_lift).round() as i32;
                            let enter_gain = (0.30 + 0.70 * enter).clamp(0.0, 1.0);
                            with_cached_text_mask(
                                scratch,
                                state.font_lyric_active,
                                cur,
                                pad_x,
                                max_w,
                                DT_CENTER,
                                |e| {
                                    let tl = e.text_left;
                                    let tw = e.text_w;
                                    if state.settings.living_lyrics
                                        && !state.lyric_window.words_progress.is_empty()
                                        && state.lyric_window.words_progress.len() <= 14
                                    {
                                        let chord_shift = state.viz_ai_fx.chord_shift.sin() * 0.5 + 0.5;
                                        let active_tint = lerp_rgb(pal.accent, pal.stop_c, chord_shift * 0.45);
                                        let spans = measure_word_x_spans(
                                            scratch,
                                            state.font_lyric_active,
                                            &state.lyric_window.words_progress,
                                            tl as f32,
                                            tw as f32,
                                        );
                                        let rem_bounce = (lift_budget - total_lift).max(0.0);
                                        for (wi, (_wd, wp)) in
                                            state.lyric_window.words_progress.iter().enumerate()
                                        {
                                            let (sx0, sx1) = spans[wi];
                                            let x0 = sx0.floor() as i32;
                                            let x1 = sx1.ceil() as i32;
                                            if x1 <= x0 {
                                                continue;
                                            }
                                            let is_active = wi == state.lyric_window.active_word_idx
                                                && *wp > 0.0
                                                && *wp < 1.0;
                                            let bounce_scale = if state.lyric_window.has_word_timing {
                                                4.8
                                            } else {
                                                3.2
                                            };
                                            let wy_off = if is_active {
                                                -(state.lyric_window.word_pulse * bounce_scale * scale_f)
                                                    .min(rem_bounce)
                                                    .round() as i32
                                            } else {
                                                0
                                            };
                                            let col = if is_active {
                                                lerp_rgb(active_tint, (255, 255, 255), 0.35 + state.lyric_window.word_pulse * 0.35)
                                            } else if *wp >= 0.99 {
                                                lerp_rgb(pal.text, (255, 255, 255), 0.22)
                                            } else {
                                                pal.text
                                            };
                                            let base_a = if is_active {
                                                1.0
                                            } else if *wp >= 0.99 {
                                                0.86
                                            } else {
                                                0.34
                                            };
                                            composite_text_mask_u8(
                                                pixels,
                                                (uw, uh),
                                                TextMaskSpec {
                                                    mask: &e.alpha,
                                                    crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                    dst_y0: cy - scratch.h / 2 + wy_off,
                                                    clip_y: (stage_top, clip_y1),
                                                    scan_x: (x0.max(0) as usize, x1.max(0) as usize),
                                                    color: col,
                                                    alpha: (base_a * enter_gain).clamp(0.0, 1.0),
                                                    shadow_col: Some(pal.bg),
                                                },
                                            );
                                        }
                                    } else {
                                        composite_karaoke_mask_u8(
                                            pixels,
                                            (uw, uh),
                                            KaraokeMaskSpec {
                                                mask: &e.alpha,
                                                crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                                dst_y0: cy - scratch.h / 2,
                                                clip_y: (stage_top, clip_y1),
                                                text_span: (tl as f32, tw as f32),
                                                progress: state.lyric_window.progress,
                                                enter: enter_gain,
                                                scale_f,
                                                pal,
                                            },
                                        );
                                    }
                                },
                            );
                        }

                        if !nxt.is_empty() {
                            let ny = (center_y + line_gap + shift).round() as i32;
                            let alpha = (0.44 * enter).clamp(0.0, 1.0);
                            with_cached_text_mask(
                                scratch,
                                state.font_lyric_side,
                                nxt,
                                pad_x,
                                max_w,
                                DT_CENTER,
                                |e| {
                                    composite_text_mask_u8(
                                        pixels,
                                        (uw, uh),
                                        TextMaskSpec {
                                            mask: &e.alpha,
                                            crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                            dst_y0: ny - scratch.h / 2,
                                            clip_y: (stage_top, clip_y1),
                                            scan_x: (
                                                (e.text_left - 2).max(0) as usize,
                                                (e.text_left + e.text_w + 2).max(0) as usize,
                                            ),
                                            color: pal.text,
                                            alpha,
                                            shadow_col: Some(pal.bg),
                                        },
                                    );
                                },
                            );
                        }
                    }
                }
            }
        }

        // Interactive seek bar hover timestamp tooltip (cached glyph mask)
        if show_progress_bar && state.timeline_hover > 0.35 {
            if let Some(scratch) = state.text_scratch.as_ref() {
                let (tl_l, _tl_t, tl_r, _tl_b) = progress_bar_rect(w, h, dpi);
                let tw_f = (tl_r - tl_l).max(1) as f32;
                let dur = state.media_info.duration_ms;
                if let Some(hx) = state.timeline_hover_x.filter(|&x| x >= tl_l && x <= tl_r) {
                    let frac = ((hx - tl_l) as f32 / tw_f).clamp(0.0, 1.0);
                    let hover_ms = (frac as f64 * dur as f64).round() as u64;
                    let text = format!("{} / {}", format_mm_ss(hover_ms), format_mm_ss(dur));
                    let text_a_q8 = (0.95 * state.timeline_hover.clamp(0.0, 1.0) * 256.0) as u32;
                    with_cached_text_mask(
                        scratch,
                        state.font_mono,
                        &text,
                        scale(10, dpi),
                        (w - scale(20, dpi)).max(40),
                        DT_CENTER,
                        |entry| {
                            let pill_pad_x = scale(8, dpi) as f32;
                            let pill_w = entry.text_w as f32 + pill_pad_x * 2.0;
                            let pill_h = scale(20, dpi) as f32;
                            let pill_cx = (hx as f32).clamp(
                                scale(12, dpi) as f32 + pill_w * 0.5,
                                (w - scale(12, dpi)) as f32 - pill_w * 0.5,
                            );
                            let bar_top = h as f32 - 12.0 * scale_f;
                            let pill_cy =
                                (bar_top - pill_h * 0.5 - 6.0 * scale_f).max(scale(48, dpi) as f32);
                            let p_hw = pill_w * 0.5;
                            let p_hh = pill_h * 0.5;
                            let py0 = (pill_cy - p_hh - 1.5).floor().max(0.0) as i32;
                            let py1 = (pill_cy + p_hh + 1.5).ceil().min(h as f32 - 1.0) as i32;
                            let px0 = (pill_cx - p_hw - 1.5).floor().max(0.0) as i32;
                            let px1 = (pill_cx + p_hw + 1.5).ceil().min(w as f32 - 1.0) as i32;
                            let bg_a = 0.88 * state.timeline_hover.clamp(0.0, 1.0);
                            for yy in py0..=py1 {
                                for xx in px0..=px1 {
                                    let d = sd_round_rect(
                                        xx as f32 + 0.5,
                                        yy as f32 + 0.5,
                                        pill_cx,
                                        pill_cy,
                                        p_hw,
                                        p_hh,
                                        p_hh,
                                    );
                                    if d < 0.8 {
                                        blend_px(
                                            pixels,
                                            uw,
                                            uh,
                                            xx,
                                            yy,
                                            (14, 14, 17),
                                            (0.8 - d).clamp(0.0, 1.0) * bg_a,
                                        );
                                    }
                                    if d.abs() < 0.9 {
                                        blend_px(
                                            pixels,
                                            uw,
                                            uh,
                                            xx,
                                            yy,
                                            (59, 59, 66),
                                            (1.0 - d.abs() / 0.9) * bg_a,
                                        );
                                    }
                                }
                            }
                            let mask_cx = entry.text_left as f32 + entry.text_w as f32 * 0.5;
                            let shift_x = (pill_cx - mask_cx).round() as i32;
                            let dst_y0 = (pill_cy - scratch.h as f32 * 0.5).round() as i32;
                            let (cw, ch) = (entry.crop_w, entry.crop_h);
                            for ry in 0..ch {
                                let dy = dst_y0 + (entry.y0 + ry) as i32;
                                if dy < 0 || dy >= h {
                                    continue;
                                }
                                let mrow = ry * cw;
                                for rx in 0..cw {
                                    let cov = entry.alpha[mrow + rx] as u32;
                                    if cov > 2 {
                                        blend_px_q8(
                                            pixels,
                                            uw,
                                            uh,
                                            (entry.x0 + rx) as i32 + shift_x,
                                            dy,
                                            pal.text,
                                            (cov * text_a_q8) >> 8,
                                        );
                                    }
                                }
                            }
                        },
                    );
                }
            }
        }

        // Clean Now Playing track ONLY (fixed title_w avoids TEXT_MASK_CACHE thrash during hover!)
        let media_text = state.media_info.format_header_display();
        let is_island_form = state.settings.window_form == WindowForm::DynamicIsland;
        let island_dx = if is_island_form { island_controls_shift_x(dpi) } else { 0 };
        if is_collapsed_island && (!state.settings.show_media || media_text.is_empty()) {
            let dot_r = (3.4 * scale_f).max(2.4);
            let dot_col = if state.active_audio { pal.accent } else { pal.muted };
            draw_status_dot(pixels, uw, uh, scale(18, dpi) as f32, (h / 2) as f32, dot_r, dot_col);
        }
        if state.settings.show_media && !media_text.is_empty() {
            let settled_left = if is_collapsed_island {
                w - scale(92, dpi)
            } else if state.settings.show_media_controls && w >= scale(250, dpi) {
                shift_btn_rect_x(media_prev_rect(w, dpi, 1.0, show_rep_now), island_dx).0
            } else if w >= scale(250, dpi) {
                shift_btn_rect_x(media_volume_rect(w, dpi, 1.0), island_dx).0
            } else if is_island_form {
                gear_button_rect(w, dpi, 1.0).0
            } else {
                mini_button_rect(w, dpi, 1.0).0
            };
            let rest_right = w - scale(14, dpi);
            let hover_right = (settled_left - scale(8, dpi)).min(rest_right);
            let active_right = if is_collapsed_island {
                hover_right
            } else {
                let t = state.hover_anim.clamp(0.0, 1.0);
                (rest_right as f32 + (hover_right - rest_right) as f32 * t).round() as i32
            };
            let pad_l = scale(28, dpi);
            let title_cy = if is_collapsed_island { h / 2 } else { scale(21, dpi) };

            if active_right >= scale(26, dpi) {
                let dot_r = (3.6 * scale_f).max(2.6);
                let dot_x = scale(18, dpi) as f32;
                let dot_color = if state.media_info.is_playing {
                    pal.accent
                } else {
                    pal.muted
                };
                draw_status_dot(pixels, uw, uh, dot_x, title_cy as f32, dot_r, dot_color);
            }

            if active_right - pad_l >= scale(24, dpi) {
                if let Some(scratch) = state.text_scratch.as_ref() {
                    let fixed_w = if is_collapsed_island {
                        (hover_right - pad_l).max(scale(24, dpi))
                    } else {
                        (rest_right - pad_l).max(scale(24, dpi))
                    };
                    let dst_y0 = title_cy - scratch.h / 2;
                    let (clip_t, clip_b) = if is_collapsed_island {
                        (0, h)
                    } else {
                        (scale(4, dpi), scale(38, dpi))
                    };
                    let clip_r = active_right.max(pad_l) as usize;
                    with_cached_text_mask(
                        scratch,
                        state.font_title,
                        &media_text,
                        pad_l,
                        fixed_w,
                        DT_LEFT,
                        |e| {
                            composite_text_mask_u8(
                                pixels,
                                (uw, uh),
                                TextMaskSpec {
                                    mask: &e.alpha,
                                    crop: (e.x0, e.y0, e.crop_w, e.crop_h),
                                    dst_y0,
                                    clip_y: (clip_t, clip_b),
                                    scan_x: (pad_l.max(0) as usize, clip_r),
                                    color: pal.text,
                                    alpha: 0.98,
                                    shadow_col: Some(pal.bg),
                                },
                            );
                        },
                    );
                }
            }
        }

        // Transient floating Volume HUD pill (works in Card, Mini, collapsed & expanded Island)
        if state.volume_hud_timer > 0.02 && state.vol_popup_anim <= 0.15 {
            if let Some(scratch) = state.text_scratch.as_ref() {
                let hud_a = (state.volume_hud_timer / 0.45).clamp(0.0, 1.0);
                let hud_cy = if is_collapsed_island {
                    h as f32 * 0.5
                } else if h < scale(130, dpi) {
                    (h as f32 - scale(26, dpi) as f32).max(scale(42, dpi) as f32)
                } else {
                    scale(54, dpi) as f32
                };
                draw_volume_hud_overlay(
                    pixels,
                    (uw, uh),
                    scratch,
                    VolumeHudDraw {
                        font_mono: state.font_mono,
                        center: (w as f32 * 0.5, hud_cy),
                        level: state.volume_level,
                        muted: state.volume_muted,
                        source_label: src_hud_opt,
                        alpha: hud_a,
                        pal,
                        scale_f,
                        is_premul: false,
                    },
                );
            }
        }

        // Lightweight software hover tooltip for widget buttons
        if !is_collapsed_island && state.tooltip_timer >= 0.35 && state.hover_anim > 0.25 && state.drag == DragAction::None {
            if let Some(tip) = tooltip_label_for_btn(
                state.tooltip_hover_btn,
                state.media_info.is_playing,
                state.settings.mini_mode,
                state.media_info.repeat_mode,
            ) {
                if let Some(scratch) = state.text_scratch.as_ref() {
                    let anchor = match state.tooltip_hover_btn {
                        HoverButton::Gear => gear_button_rect(w, dpi, 1.0),
                        HoverButton::Mini => mini_button_rect(w, dpi, 1.0),
                        HoverButton::VolumeMute => shift_btn_rect_x(media_volume_rect(w, dpi, 1.0), island_dx),
                        HoverButton::MediaRepeat => shift_btn_rect_x(media_repeat_rect(w, dpi, 1.0), island_dx),
                        HoverButton::MediaNext => shift_btn_rect_x(media_next_rect(w, dpi, 1.0, show_rep_now), island_dx),
                        HoverButton::MediaPlay => shift_btn_rect_x(media_play_rect(w, dpi, 1.0, show_rep_now), island_dx),
                        HoverButton::MediaPrev => shift_btn_rect_x(media_prev_rect(w, dpi, 1.0, show_rep_now), island_dx),
                        _ => (0, 0, 0, 0),
                    };
                    if anchor.2 > anchor.0 {
                        draw_button_tooltip(
                            pixels,
                            (uw, uh),
                            scratch,
                            TooltipDraw { font_mono: state.font_mono, anchor, text: tip, dpi, is_premul: false },
                        );
                    }
                }
            }
        }

        // Smooth sub-pixel premultiplied rounded corners (text_rows = 0 since GDI never touches surf.dc!)
        let radius = if state.settings.window_form == WindowForm::DynamicIsland {
            (h as f32 * 0.48).min(24.0 * scale_f)
        } else {
            (18.0 * scale_f).min((w.min(h) as f32) * 0.45)
        };
        apply_rounded_alpha_premul_with_text_rows(pixels, uw, uh, radius, 0);

        if state.form_morph.is_some()
            && present_morph_composite(
                hwnd,
                screen_dc,
                state,
                (0, uh),
                false,
                pal,
            )
        {
            return;
        }

        let pt_dst = POINT { x: state.win_x, y: state.win_y };
        let size = SIZE { cx: w, cy: h };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: state.settings.alpha_byte(),
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            screen_dc,
            &pt_dst,
            &size,
            surf_dc,
            &pt_src,
            0,
            &blend,
            ULW_ALPHA,
        );
    });

    ReleaseDC(ptr::null_mut(), screen_dc);
}

/// Composites the outgoing snapshot and live `state.surface` target onto the single fixed
/// `morph_canvas` DIB and commits only the dirty union via `UpdateLayeredWindowIndirect`.
unsafe fn present_morph_composite(
    hwnd: HWND,
    screen_dc: HDC,
    state: &mut AppState,
    src_crop: (usize, usize),
    to_is_edge: bool,
    pal: Palette,
) -> bool {
    let Some(morph) = state.form_morph.as_ref() else {
        return false;
    };
    let (ux, uy, uw_i, uh_i) = morph.union_rc;
    if uw_i <= 0 || uh_i <= 0 {
        cancel_form_morph(state);
        return false;
    }
    let need_canvas = state
        .morph_canvas
        .as_ref()
        .map(|c| c.w != uw_i || c.h != uh_i)
        .unwrap_or(true);
    if need_canvas {
        if let Some(old) = state.morph_canvas.take() {
            old.destroy();
        }
        state.morph_canvas = DibSurface::new(screen_dc, uw_i, uh_i);
        state.morph_canvas_clean = false;
    }
    let (Some(canvas), Some(src), Some(morph)) = (
        state.morph_canvas.as_ref(),
        state.surface.as_ref(),
        state.form_morph.as_mut(),
    ) else {
        cancel_form_morph(state);
        return false;
    };
    if canvas.bits.is_null() || src.bits.is_null() || src.w <= 0 || src.h <= 0 {
        cancel_form_morph(state);
        return false;
    }
    let sw = src.w as usize;
    let sh = src.h as usize;
    let (crop_y0, crop_h) = src_crop;
    let crop_h = crop_h.min(sh.saturating_sub(crop_y0));
    if crop_h == 0 {
        cancel_form_morph(state);
        return false;
    }
    let cw = uw_i as usize;
    let ch = uh_i as usize;
    let dst_slice = std::slice::from_raw_parts_mut(canvas.bits, cw * ch);
    let src_full = std::slice::from_raw_parts(src.bits, sw * sh);
    let to_pixels = &src_full[crop_y0 * sw..(crop_y0 + crop_h) * sw];
    let border_rgb = (
        ((pal.border.0 as u16 * 3 + pal.accent.0 as u16) / 4) as u8,
        ((pal.border.1 as u16 * 3 + pal.accent.1 as u16) / 4) as u8,
        ((pal.border.2 as u16 * 3 + pal.accent.2 as u16) / 4) as u8,
    );
    let args = MorphCompositeArgs {
        canvas_origin: (ux, uy),
        canvas_size: (cw, ch),
        from_form: morph.from_form,
        to_form: morph.to_form,
        from_rect: morph.from_rect,
        to_rect: morph.to_rect,
        t: morph.progress(),
        glow_pad: morph.glow_pad,
        from_pixels: &morph.from_pixels,
        from_size: morph.from_size,
        from_is_edge: morph.from_is_edge,
        to_pixels,
        to_size: (sw, crop_h),
        to_is_edge,
        border_rgb,
    };
    let dirty = composite_morph_frame(dst_slice, &mut morph.prev_dirty, &args);
    let pt_dst = POINT { x: ux, y: uy };
    let size = SIZE { cx: uw_i, cy: uh_i };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: state.settings.alpha_byte(),
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    if state.morph_canvas_clean && dirty.2 > dirty.0 && dirty.3 > dirty.1 {
        let dirty_rc = RECT {
            left: dirty.0 as i32,
            top: dirty.1 as i32,
            right: dirty.2 as i32,
            bottom: dirty.3 as i32,
        };
        let ulwi = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: screen_dc,
            pptDst: &pt_dst,
            psize: &size,
            hdcSrc: canvas.dc,
            pptSrc: &pt_src,
            crKey: 0,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &dirty_rc,
        };
        let _ = UpdateLayeredWindowIndirect(hwnd, &ulwi);
    } else {
        let _ = UpdateLayeredWindow(
            hwnd,
            screen_dc,
            &pt_dst,
            &size,
            canvas.dc,
            &pt_src,
            0,
            &blend,
            ULW_ALPHA,
        );
    }
    state.morph_canvas_clean = true;
    true
}

fn tick_frame(hwnd: HWND, frame_due: bool) -> f32 {
    let (prev_anim, win_w, win_h, show_mc, show_rep, is_edge, edge_layout, edge_h_px, is_island, island_expand, need_fs_check) = with_state(|s| {
        let now = Instant::now();
        let want_fs = s.visible || s.settings.hotkeys.global_enabled;
        let due = want_fs && now.duration_since(s.last_fs_check).as_millis() >= 450;
        (
            s.hover_anim,
            s.win_w,
            s.win_h,
            s.settings.show_media_controls,
            s.show_repeat_now(),
            s.settings.window_form == WindowForm::EdgeAura,
            s.settings.edge_layout,
            s.settings.edge_height_px,
            s.settings.window_form == WindowForm::DynamicIsland,
            s.island_expand,
            due,
        )
    })
    .unwrap_or((0.0, BASE_WIDTH, BASE_HEIGHT, true, false, false, EdgeLayoutPreset::Center, 24, false, 1.0, false));

    if need_fs_check {
        sync_fullscreen_and_zorder(hwnd, false);
    }

    let fallback_actions = with_state(|s| {
        let suspend = (!s.settings.show_in_fullscreen() && s.fs_active)
            || settings_ui::is_capturing_hotkey();
        s.hotkey_mgr.sync(hwnd, &s.settings.hotkeys, suspend);
        s.hotkey_mgr
            .poll_fallback(&s.settings.hotkeys, suspend, s.fs_active)
    })
    .unwrap_or_default();
    for action in fallback_actions {
        run_hotkey_action(hwnd, action);
    }

    let (hovered, hover_btn) = cursor_hover_state(CursorHoverInput {
        hwnd,
        hover_anim: prev_anim,
        win_w,
        win_h,
        show_media_controls: show_mc,
        show_repeat: show_rep,
        edge_cfg: (is_edge, edge_layout, edge_h_px),
        island_cfg: (is_island, island_expand),
    });
    let dpi = DPI_CELL.with(Cell::get);
    let scale_f = dpi.max(72) as f32 / 96.0;

    // Skip all DSP / FFT / MIR / render work when woken early by a Win32 message or hotkey poll
    let run_sim = frame_due
        || with_state(|s| {
            s.force_redraw
                || s.form_morph.is_some()
                || s.drag != DragAction::None
                || hovered != s.hovered
                || hover_btn != s.hover_btn
                || (s.idle_settled && s.media_monitor.poll_rev() != s.last_media_rev)
        })
        .unwrap_or(true);
    if !run_sim {
        return 0.0;
    }

    let (dt, should_draw) = with_state(|state| {
        let now = Instant::now();
        let dt = now.duration_since(state.last_tick).as_secs_f32().clamp(0.001, 0.08);
        state.last_tick = now;

        if !state.visible || state.fs_hidden {
            cancel_form_morph(state);
            unsafe { sync_raw_wheel(hwnd, false, &mut state.raw_wheel_registered) };
            return (dt, false);
        }

        if state.morph_canvas_clean {
            if let Some(m) = state.form_morph.as_mut() {
                m.advance(dt);
                if m.is_done() {
                    cancel_form_morph(state);
                }
            }
        }
        let morph_active = state.form_morph.is_some();

        state.hovered = if morph_active { false } else { hovered };
        state.hover_btn = if morph_active { HoverButton::None } else { hover_btn };
        if state.hover_btn != HoverButton::None && state.drag == DragAction::None {
            if state.hover_btn == state.tooltip_hover_btn {
                state.tooltip_timer = (state.tooltip_timer + dt).min(1.0);
            } else {
                state.tooltip_hover_btn = state.hover_btn;
                state.tooltip_timer = 0.0;
            }
        } else {
            state.tooltip_hover_btn = HoverButton::None;
            state.tooltip_timer = 0.0;
        }

        if let Some(b) = state.active_bridge() {
            state.volume_level = b.volume;
            state.volume_muted = b.muted;
        } else {
            let (vl, vm) = state.volume.snapshot();
            state.volume_level = vl;
            state.volume_muted = vm;
        }
        state.volume_hud_timer = (state.volume_hud_timer - dt).max(0.0);

        let is_edge_now = state.settings.window_form == WindowForm::EdgeAura;
        let is_coll_now =
            state.settings.window_form == WindowForm::DynamicIsland && state.island_expand < 0.35;

        // Refresh cached monitor bounds only on change or every 500ms (saves 2 Win32 syscalls/frame)
        if state.cached_monitor.is_none()
            || state.drag != DragAction::None
            || now.duration_since(state.last_mon_check).as_millis() >= 500
        {
            state.last_mon_check = now;
            let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if !mon.is_null() && unsafe { GetMonitorInfoW(mon, &mut mi) != 0 } {
                state.cached_monitor = Some((mi.rcWork, mi.rcMonitor));
            }
            if let Some(fb) = state.cached_monitor {
                if state.settings.edge_monitor_index.is_some() {
                    let mons = enumerate_monitors();
                    state.cached_edge_monitor =
                        Some(resolve_edge_monitor(&mons, state.settings.edge_monitor_index, fb));
                } else {
                    state.cached_edge_monitor = Some(fb);
                }
            }
        }
        let (work_rect, mon_rect_vp) = state.cached_monitor.unwrap_or_else(|| {
            let r = RECT {
                left: 0,
                top: 0,
                right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
                bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
            };
            (r, r)
        });
        let vp_bounds = if state.fs_active { mon_rect_vp } else { work_rect };
        let is_island_now = state.settings.window_form == WindowForm::DynamicIsland;

        let can_vol_popup = (is_edge_now
            && state.win_w >= scale(260, dpi)
            && state.edge_aura_h >= scale(36, dpi) as f32)
            || (!is_edge_now && !is_coll_now && state.win_w >= scale(250, dpi));
        let vol_dragging = state.drag == DragAction::VolumePopup;
        let check_vol_popup = can_vol_popup
            && (state.hover_anim > 0.14
                || state.vol_popup_visible
                || state.vol_popup_anim > 0.01
                || vol_dragging);
        let (on_vol_btn, on_vol_popup) = if check_vol_popup {
            let (popup_rc, bridge_rc) = compute_vol_popup_pos_and_bridge(
                vp_bounds,
                (is_edge_now, state.settings.show_media_controls, show_rep, is_island_now),
                state.settings.edge_layout,
                (state.win_x, state.win_y, state.win_w, state.win_h),
                1.0,
                dpi,
            );
            state.vol_popup_pos = popup_rc;
            let mut spt = POINT { x: 0, y: 0 };
            let has_spt = unsafe { GetCursorPos(&mut spt) != 0 };
            let popup_screen = (
                popup_rc.0,
                popup_rc.1,
                popup_rc.0 + popup_rc.2,
                popup_rc.1 + popup_rc.3,
            );
            let on_btn = state.hover_anim > 0.18 && hover_btn == HoverButton::VolumeMute;
            let on_pop = state.vol_popup_visible
                && has_spt
                && (rect_hit(popup_screen, spt.x, spt.y) || rect_hit(bridge_rc, spt.x, spt.y));
            (on_btn, on_pop)
        } else {
            (false, false)
        };
        if on_vol_btn || on_vol_popup || vol_dragging {
            state.vol_popup_grace = 0.22;
            state.hovered = true;
        } else {
            state.vol_popup_grace = (state.vol_popup_grace - dt).max(0.0);
        }
        let target_vp = if can_vol_popup && state.vol_popup_grace > 0.0 {
            1.0
        } else {
            0.0
        };
        state.vol_popup_anim += (target_vp - state.vol_popup_anim) * (1.0 - (-18.0 * dt).exp());

        let target_anim = if state.hovered { 1.0 } else { 0.0 };
        let k = 1.0 - (-16.0 * dt).exp();
        state.hover_anim += (target_anim - state.hover_anim) * k;

        // Smooth crossfade decay for mode transitions
        if let Some((pm, mut pa)) = state.adaptive_crossfade {
            pa -= dt / 0.72;
            if pa <= 0.01 {
                state.adaptive_crossfade = None;
                if state.crossfade_buf.capacity() > 0 {
                    state.crossfade_buf = Vec::new();
                }
            } else {
                state.adaptive_crossfade = Some((pm, pa));
            }
        }

        // Smooth minimal progress/seek bar hover & cursor tracking (Card, Island, EdgeAura)
        let mut tl_hov_target = 0.0f32;
        let mut tl_hx: Option<i32> = None;
        let mut on_edge_seek = false;
        let mut on_edge_capsule = false;
        if hovered {
            let mut cpt = POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut cpt) != 0 && ScreenToClient(hwnd, &mut cpt) != 0 } {
                if is_edge_now {
                    if state.hover_anim > 0.18 && state.win_w >= scale(260, dpi) {
                        let cap = edge_aura_capsule_rect(
                            state.win_w,
                            state.win_h,
                            dpi,
                            state.settings.show_media_controls,
                            show_rep,
                            state.settings.edge_layout,
                        );
                        on_edge_capsule = rect_hit(cap, cpt.x, cpt.y);
                    }
                    if state.media_info.duration_ms > 0
                        && state.edge_aura_h >= scale(48, dpi) as f32
                        && state.hover_anim > 0.18
                    {
                        let (tl_l, tl_t, tl_r, tl_b) =
                            edge_aura_progress_rect(state.win_w, state.win_h, dpi);
                        if cpt.x >= tl_l - scale(6, dpi)
                            && cpt.x <= tl_r + scale(6, dpi)
                            && cpt.y >= tl_t - scale(4, dpi)
                            && cpt.y <= tl_b + scale(2, dpi)
                        {
                            tl_hov_target = 1.0;
                            tl_hx = Some(cpt.x.clamp(tl_l, tl_r));
                            on_edge_seek = true;
                        }
                    }
                } else if !is_coll_now && state.win_h >= scale(110, dpi) {
                    let (tl_l, tl_t, tl_r, tl_b) = progress_bar_rect(state.win_w, state.win_h, dpi);
                    if cpt.x >= tl_l - scale(8, dpi)
                        && cpt.x <= tl_r + scale(8, dpi)
                        && cpt.y >= tl_t - scale(6, dpi)
                        && cpt.y <= tl_b + scale(4, dpi)
                    {
                        tl_hov_target = 1.0;
                        tl_hx = Some(cpt.x.clamp(tl_l, tl_r));
                    }
                }
            }
        }
        // Per-control click-through on EdgeAura (including fullscreen so clicks pass through empty ribbon areas).
        // During an active form morph the transient canvas covers the union area, so keep it click-through.
        // In fullscreen, passive Raw Input (RIDEV_INPUTSINK) reads wheel ticks ONLY while hovering the ribbon.
        let want_ct = morph_active
            || edge_aura_wants_click_through(
                is_edge_now,
                state.drag != DragAction::None,
                state.hover_btn,
                on_edge_seek || on_edge_capsule,
            );
        apply_ex_style(hwnd, WS_EX_TRANSPARENT, want_ct, &mut state.last_click_through);
        // Never steal focus from fullscreen/borderless games when clicking controls in any form.
        apply_ex_style(
            hwnd,
            WS_EX_NOACTIVATE,
            morph_active || is_edge_now || state.fs_active,
            &mut state.last_no_activate,
        );
        let want_raw_wheel = !morph_active
            && edge_aura_wants_raw_wheel(
                is_edge_now,
                state.fs_active,
                state.hovered,
                state.visible,
                state.fs_hidden,
            );
        unsafe { sync_raw_wheel(hwnd, want_raw_wheel, &mut state.raw_wheel_registered) };

        state.timeline_hover += (tl_hov_target - state.timeline_hover) * (1.0 - (-11.0 * dt).exp());
        if tl_hx.is_some() {
            state.timeline_hover_x = tl_hx;
        } else if state.timeline_hover < 0.03 {
            state.timeline_hover_x = None;
        }

        let (sr, active) = state.audio.snapshot_mono(&mut state.samples);
        state.active_audio = active;

        // Zero-clone media fast path: only lock & clone MediaSnapshot when poll_rev or filter changes!
        let filter_changed = state.last_media_filter.0 != state.settings.preferred_source
            || state.last_media_filter.1 != state.settings.source_filter;
        let pref = if state.settings.preferred_source.is_empty() {
            None
        } else {
            Some(state.settings.preferred_source.as_str())
        };
        if let Some(snap) = state.media_monitor.snapshot_if_changed(
            &mut state.last_media_rev,
            filter_changed,
            pref,
            state.settings.source_filter,
        ) {
            if filter_changed {
                state
                    .last_media_filter
                    .0
                    .clone_from(&state.settings.preferred_source);
                state.last_media_filter.1 = state.settings.source_filter;
            }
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
        }

        // Track active audio source so volume slider controls that app's session (not global Windows)
        if state.media_info.process_id != state.vol_target_pid
            || !state.media_info.app_name.eq_ignore_ascii_case(&state.vol_target_app)
        {
            state.vol_target_pid = state.media_info.process_id;
            state.vol_target_app = state.media_info.app_name.clone();
            state
                .volume
                .set_target(state.vol_target_pid, &state.vol_target_app);
        }

        // Local Repeat-One fallback for music players whose SMTC ignores TryChangeAutoRepeatModeAsync
        state.repeat_seek_cd = (state.repeat_seek_cd - dt).max(0.0);
        if state.media_info.repeat_is_local
            && state.media_info.repeat_mode == RepeatMode::One
            && state.media_info.is_playing
            && state.media_info.duration_ms > 4_000
            && state.repeat_seek_cd <= 0.0
        {
            let pos_ms = state.media_info.estimated_position_ms();
            if pos_ms.saturating_add(1_800) >= state.media_info.duration_ms {
                let target = if state.media_info.app_name.is_empty() {
                    None
                } else {
                    Some(state.media_info.app_name.clone())
                };
                state
                    .media_monitor
                    .send_command(MediaCommand::Seek(0), target);
                state.repeat_seek_cd = 4.0;
            }
        }

        // Smoothly blend album-cover palette colors in floating-point space
        let target_cov = state.media_info.cover_colors.unwrap_or_default();
        let target_arr = [
            [target_cov.stop_a.0 as f32, target_cov.stop_a.1 as f32, target_cov.stop_a.2 as f32],
            [target_cov.stop_b.0 as f32, target_cov.stop_b.1 as f32, target_cov.stop_b.2 as f32],
            [target_cov.stop_c.0 as f32, target_cov.stop_c.1 as f32, target_cov.stop_c.2 as f32],
        ];
        let k_cov = 1.0 - (-3.5 * dt).exp();
        for (dst, src) in state.cover_f32.iter_mut().zip(target_arr.iter()) {
            dst[0] += (src[0] - dst[0]) * k_cov;
            dst[1] += (src[1] - dst[1]) * k_cov;
            dst[2] += (src[2] - dst[2]) * k_cov;
        }

        let mir_needed = !is_coll_now;
        if mir_needed != state.last_mir_enabled {
            state.last_mir_enabled = mir_needed;
            state.audio.set_mir_enabled(mir_needed);
        }
        let edge_subs_ok = !is_edge_now || state.settings.edge_show_subtitles;
        let show_lyrics_now = state.settings.show_lyrics && !is_coll_now && edge_subs_ok;
        let fetch_lyrics =
            mir_needed && (show_lyrics_now || state.settings.music_ai.lrclib_structure);
        state.lyrics.update_track(
            &state.media_info.artist,
            &state.media_info.title,
            state.media_info.duration_ms,
            fetch_lyrics,
        );
        if fetch_lyrics {
            if let Some(new_struct) = state.lyrics.structure_if_changed(&mut state.cached_lyric_rev)
            {
                state.cached_lyric_struct = new_struct;
            }
        }
        let prev_lyric_line = state.lyric_window.line_id;
        if show_lyrics_now {
            let next_win = state.lyrics.current_window(
                state.media_info.estimated_position_ms(),
                state.media_info.duration_ms,
                state
                    .settings
                    .effective_lyrics_offset_ms(&state.media_info.app_name),
            );
            if next_win.line_id != state.lyric_window.line_id {
                state.lyric_out_prev = std::mem::take(&mut state.lyric_window.prev);
                state.lyric_out_cur = std::mem::take(&mut state.lyric_window.current);
                state.lyric_trans = 0.0;
            }
            state.lyric_trans = (state.lyric_trans + dt / 0.42).min(1.0);
            if state.lyric_trans >= 0.995 {
                state.lyric_out_prev.clear();
                state.lyric_out_cur.clear();
            }
            state.lyric_window = next_win;
        } else {
            state.lyric_window = LyricsWindow::default();
            state.lyric_out_prev.clear();
            state.lyric_out_cur.clear();
            state.lyric_trans = 1.0;
        }
        let lyric_changed = state.lyric_window.line_id != prev_lyric_line;

        state.analyzer.update(&state.samples, sr, dt, active);
        let media_paused = !state.media_info.is_playing
            && (!state.media_info.app_name.is_empty() || !state.media_info.title.is_empty());
        let meme_audio = active && !media_paused;
        let inst_target: f32;
        if mir_needed {
            let pos_ms = state.media_info.estimated_position_ms();
            let mut track_changed = false;
            if state.media_info.artist != state.cached_track_artist
                || state.media_info.title != state.cached_track_title
            {
                state.cached_track_artist.clone_from(&state.media_info.artist);
                state.cached_track_title.clone_from(&state.media_info.title);
                state.cached_track_key =
                    normalize_track_key(&state.media_info.artist, &state.media_info.title);
                track_changed = true;
            }
            let track_key = &state.cached_track_key;
            if !track_key.is_empty() && *track_key != state.last_mir_track_key {
                if state.track_memory_dirty {
                    let _ = state.track_memory.save_default();
                    state.track_memory_dirty = false;
                    state.last_mem_save = now;
                }
                state.track_memory.on_track_started(
                    track_key,
                    &state.media_info.artist,
                    &state.media_info.title,
                    state.media_info.duration_ms,
                );
                state.last_mir_track_key.clone_from(track_key);
                state.last_mir_pos_ms = 0;
                state.music_ai.reset_track();
                track_changed = true;
            } else if state.last_mir_pos_ms > 0 && pos_ms.abs_diff(state.last_mir_pos_ms) > 4500 {
                state.music_ai.reset_latches();
            }
            state.last_mir_pos_ms = pos_ms;
            let mir_lightweight = is_edge_now
                && !state.settings.joker_mode
                && !state.settings.dancer_mode
                && !(show_lyrics_now && state.settings.living_lyrics);
            state.music_ai.set_lightweight(mir_lightweight);

            let target_pid = if state.settings.music_ai.process_loopback
                && state.media_info.is_playing
                && !state.fs_active
                && !mir_lightweight
            {
                state.media_info.process_id
            } else {
                None
            };
            state.audio.set_mir_target_pid(target_pid);
            let isolated = if active {
                let (mir_sr, iso, side_ratio) = state.audio.drain_mir_into(&mut state.mir_scratch);
                state.music_ai.set_side_ratio(side_ratio);
                if !state.mir_scratch.is_empty() {
                    state.music_ai.push_samples(&state.mir_scratch, mir_sr);
                }
                iso
            } else {
                false
            };
            if track_changed || now.duration_since(state.last_guidance_at).as_millis() >= 250 {
                state.last_guidance_at = now;
                let lyric_opt = if state.settings.music_ai.lrclib_structure
                    && state.cached_lyric_struct.has_synced
                    && state.cached_lyric_struct.track_key == *track_key
                {
                    Some(&state.cached_lyric_struct)
                } else {
                    None
                };
                state.cached_guidance = state.track_memory.build_guidance(
                    track_key,
                    pos_ms,
                    lyric_opt,
                    &state.settings.music_ai,
                );
            }
            state.music_ai.set_guidance(state.cached_guidance);
            // Treat active music-player sessions as music even when process_loopback is paused in fullscreen
            let music_source_confirmed = isolated
                || (state.media_info.is_playing && is_music_player(&state.media_info.app_name));
            let telemetry = state.music_ai.step_frame(
                dt,
                active,
                state.media_info.is_playing,
                music_source_confirmed,
            );
            if state.media_info.is_playing
                && state.settings.music_ai.track_memory
                && !track_key.is_empty()
                && now.duration_since(state.last_mem_record).as_millis() >= 500
            {
                state.last_mem_record = now;
                let sample = state.music_ai.track_sample(telemetry.is_silent);
                state.track_memory.record_sample(
                    track_key,
                    &state.media_info.artist,
                    &state.media_info.title,
                    state.media_info.duration_ms,
                    sample,
                );
                state.track_memory_dirty = true;
            }
            if state.track_memory_dirty && now.duration_since(state.last_mem_save).as_secs() >= 45 {
                let _ = state.track_memory.save_default();
                state.track_memory_dirty = false;
                state.last_mem_save = now;
            }

            // Live beat, kick, snare, drop, and harmonic reactivity (always active)
            let target_build = if telemetry.mood == MusicMood::Buildup || telemetry.pre_drop_armed {
                telemetry.buildup_charge.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let target_drop = if telemetry.mood == MusicMood::Drop {
                telemetry.drop_intensity.clamp(0.0, 1.0)
            } else {
                0.0
            };
            state.viz_ai_fx.buildup += (target_build - state.viz_ai_fx.buildup) * (1.0 - (-8.0 * dt).exp());
            state.viz_ai_fx.drop += (target_drop - state.viz_ai_fx.drop) * (1.0 - (-10.0 * dt).exp());
            state.viz_ai_fx.kick_pulse *= (-11.0 * dt).exp();
            state.viz_ai_fx.snare_ripple *= (-7.5 * dt).exp();
            state.viz_ai_fx.drop_flash *= (-4.5 * dt).exp();
            if telemetry.kick_hit {
                state.viz_ai_fx.kick_pulse = state
                    .viz_ai_fx
                    .kick_pulse
                    .max(telemetry.kick_strength.clamp(0.3, 1.4));
            }
            if telemetry.snare_hit {
                state.viz_ai_fx.snare_ripple = state
                    .viz_ai_fx
                    .snare_ripple
                    .max(telemetry.snare_strength.clamp(0.25, 1.4));
            }
            if telemetry.drop_erupted {
                state.viz_ai_fx.drop_flash = 1.0;
            }
            if telemetry.chord_change > 0.15 {
                state.viz_ai_fx.chord_shift += telemetry.chord_change * 1.4;
            }
            state.viz_ai_fx.hihat_roll = (telemetry.hihat_roll + telemetry.side_ratio * 0.25).clamp(0.0, 1.0);
            state.viz_ai_fx.melody_pitch = telemetry.melody_pitch;
            state.viz_ai_fx.track_pos_ms = pos_ms;
            state.viz_ai_fx.track_dur_ms = state.media_info.duration_ms;

            // Smooth Instrumental Bloom fade during LRCLIB instrumental gaps (parts early before vocal return)
            let gap_closing = telemetry
                .instrumental_eta_sec
                .is_some_and(|e| e <= 0.8);
            inst_target = if telemetry.in_instrumental
                && show_lyrics_now
                && state.settings.living_lyrics
                && !gap_closing
            {
                1.0
            } else {
                0.0
            };
            state.instrumental_fade += (inst_target - state.instrumental_fade) * (1.0 - (-4.0 * dt).exp());

            // Simple 15-second sequential Auto timer (pauses in silence, no music analysis)
            if state.settings.adaptive_mood && active {
                state.auto_timer_sec += dt;
                if state.auto_timer_sec >= 15.0 {
                    state.auto_timer_sec -= 15.0;
                    let cur_m = state.adaptive_mode_override.unwrap_or(state.settings.mode);
                    let next_m = cur_m.next();
                    state.adaptive_crossfade = Some((cur_m, 1.0));
                    state.adaptive_mode_override = Some(next_m);
                }
            }

            if !is_edge_now {
                state.fx.step_scene_state(dt, state.viz_ai_fx);
            }

            let edge_avoid_norm = if is_edge_now
                && state.hover_anim > 0.14
                && state.settings.show_media_controls
                && state.win_w >= 280
            {
                let m = edge_aura_media_rects(
                    state.win_w,
                    state.win_h,
                    dpi,
                    show_rep,
                    state.settings.edge_layout,
                );
                let wf = state.win_w.max(1) as f32;
                let pad = 52.0 * scale_f;
                let al = ((m.prev.0 as f32 - pad) / wf).clamp(0.06, 0.94);
                let ar = ((m.volume.2 as f32 + pad) / wf).clamp(al, 0.94);
                Some((al, ar))
            } else {
                None
            };

            if state.settings.joker_mode {
                state.joker.update(dt, &telemetry, meme_audio);
                if is_edge_now {
                    state.joker.step_edge_patrol(dt, meme_audio, edge_avoid_norm);
                }
            }
            if state.settings.dancer_mode {
                for d in &mut state.dancers {
                    d.update(dt, &telemetry, meme_audio);
                    if is_edge_now {
                        d.step_edge_patrol(dt, meme_audio, edge_avoid_norm);
                    }
                }
            }
        } else {
            inst_target = 0.0;
            state.instrumental_fade = 0.0;
        }

        let mut target_edge_h = state.edge_aura_h;
        let mut target_island_exp = state.island_expand;
        // Spatial window geometry sync using cached monitor bounds (zero per-frame Win32 monitor queries)
        if state.drag == DragAction::None && !morph_active {
            if let Some((work, mon_rc)) = state.cached_monitor {
                match state.settings.window_form {
                    WindowForm::EdgeAura => {
                        let (ework, emon_rc) = state.cached_edge_monitor.unwrap_or((work, mon_rc));
                        let edge_bounds = if state.fs_active { emon_rc } else { ework };
                        let base_h = state.settings.edge_height_px as i32;
                        let rib_max_h = edge_aura_ribbon_max_h(dpi).max(scale(base_h, dpi));
                        let subs_active =
                            state.settings.edge_show_subtitles && state.settings.show_lyrics;
                        let win_h = edge_aura_total_height(base_h, subs_active, dpi);
                        let target_h = if state.hovered {
                            rib_max_h as f32
                        } else {
                            scale(base_h, dpi) as f32
                        };
                        target_edge_h = target_h;
                        state.edge_aura_h += (target_h - state.edge_aura_h) * (1.0 - (-12.0 * dt).exp());
                        // Keep layered window height constant per setting to avoid GDI/DWM realloc stutter on hover
                        state.win_x = edge_bounds.left;
                        state.win_w = (edge_bounds.right - edge_bounds.left).max(200);
                        state.win_h = win_h;
                        state.win_y = edge_bounds.bottom - win_h;
                    }
                    WindowForm::DynamicIsland => {
                        let bounds = if state.fs_active { mon_rc } else { work };
                        if state.hovered {
                            state.island_hover_delay = (state.island_hover_delay + dt).min(0.2);
                        } else {
                            state.island_hover_delay = 0.0;
                        }
                        let target_exp = if state.hovered
                            && (state.island_hover_delay >= 0.09 || state.island_expand > 0.12)
                        {
                            1.0
                        } else {
                            0.0
                        };
                        target_island_exp = target_exp;
                        state.island_expand += (target_exp - state.island_expand) * (1.0 - (-9.0 * dt).exp());
                        let coll_w = scale(268, dpi) as f32;
                        let coll_h = scale(42, dpi) as f32;
                        let ew = coll_w + (scale(492, dpi) as f32 - coll_w) * state.island_expand;
                        let eh = coll_h + (scale(178, dpi) as f32 - coll_h) * state.island_expand;
                        state.win_w = ew.round() as i32;
                        state.win_h = eh.round() as i32;

                        let default_cx = bounds.left + (bounds.right - bounds.left) / 2;
                        let default_y = bounds.top + scale(10, dpi);
                        let (cx, ay) = state.settings.island_pos.unwrap_or((default_cx, default_y));
                        state.win_x = (cx - state.win_w / 2)
                            .clamp(bounds.left + 8, (bounds.right - state.win_w - 8).max(bounds.left + 8));
                        let work_mid_y = (bounds.top + bounds.bottom) / 2;
                        let coll_hi = coll_h.round() as i32;
                        let raw_y = if ay + coll_hi / 2 > work_mid_y {
                            ay + coll_hi - state.win_h
                        } else {
                            ay
                        };
                        state.win_y = raw_y
                            .clamp(bounds.top + 8, (bounds.bottom - state.win_h - 8).max(bounds.top + 8));
                    }
                    WindowForm::Card => {
                        state.island_expand = 1.0;
                        if state.settings.dock_to_player {
                            state.card_clamped_from = None;
                            if let Some((pl, pt, pr, pb)) = state.media_info.window_rect {
                                let gap = scale(8, dpi);
                                let target_x = ((pl + pr - state.win_w) / 2)
                                    .clamp(work.left + 8, (work.right - state.win_w - 8).max(work.left + 8));
                                let above_y = pt - state.win_h - gap;
                                let below_y = pb + gap;
                                let target_y = if above_y >= work.top + 8 {
                                    above_y
                                } else if below_y + state.win_h <= work.bottom - 8 {
                                    below_y
                                } else {
                                    state.win_y
                                };
                                state.win_x += ((target_x - state.win_x) as f32 * (1.0 - (-8.0 * dt).exp())).round() as i32;
                                state.win_y += ((target_y - state.win_y) as f32 * (1.0 - (-8.0 * dt).exp())).round() as i32;
                            }
                        } else {
                            let bounds = if state.fs_active { mon_rc } else { work };
                            let (base_x, base_y) = state.card_clamped_from.unwrap_or((state.win_x, state.win_y));
                            let (cx, cy) = clamp_card_to_bounds(base_x, base_y, state.win_w, state.win_h, bounds);
                            if (cx, cy) != (base_x, base_y) {
                                state.card_clamped_from = Some((base_x, base_y));
                                state.win_x = cx;
                                state.win_y = cy;
                            } else if state.card_clamped_from.is_some() {
                                state.win_x = base_x;
                                state.win_y = base_y;
                                state.card_clamped_from = None;
                            }
                        }
                    }
                }
            }
        }

        // Elastic bowling collisions between Joker and all active Dancers, and airborne Dancer-Dancer bumps
        state.collision_cd = (state.collision_cd - dt).max(0.0);
        if !is_edge_now && !is_coll_now && state.settings.dancer_mode && state.collision_cd <= 0.0 {
            let uw = state.win_w.max(1) as usize;
            let uh = state.win_h.max(1) as usize;
            if state.settings.joker_mode {
                let (jx, jy, jr) = state.joker.screen_center_radius(uw, uh, scale_f);
                for d in &mut state.dancers {
                    if d.is_grabbed() {
                        continue;
                    }
                    if let Some((dx_c, dy_c, dw, dh, _, _)) = d.screen_bounds(uw, uh, scale_f) {
                        let dr = dw.max(dh) * 0.45;
                        let diff_x = jx - dx_c;
                        let diff_y = jy - dy_c;
                        let dist = (diff_x * diff_x + diff_y * diff_y).sqrt();
                        if dist < (jr + dr) * 0.72 {
                            let (nx, ny) = if dist > 1.0 {
                                (diff_x / dist, diff_y / dist)
                            } else {
                                (1.0, -0.4)
                            };
                            let power = state.joker.impact_power();
                            if !state.joker.is_grabbed() {
                                state.joker.on_character_collision(nx, ny, power);
                            }
                            d.on_character_collision(-nx, power);
                            state.collision_cd = 0.32;
                            break;
                        }
                    }
                }
            }
            if state.collision_cd <= 0.0 && state.dancers.len() >= 2 {
                let n = state.dancers.len();
                'pair_col: for i in 0..n {
                    let (left, right) = state.dancers.split_at_mut(i + 1);
                    let a = &mut left[i];
                    if a.is_grabbed() {
                        continue;
                    }
                    let Some((ax, ay, aw, ah, _, _)) = a.screen_bounds(uw, uh, scale_f) else {
                        continue;
                    };
                    let ar = aw.max(ah) * 0.42;
                    for b in right.iter_mut() {
                        if b.is_grabbed() || (!a.is_airborne_or_moving() && !b.is_airborne_or_moving()) {
                            continue;
                        }
                        let Some((bx, by, bw, bh, _, _)) = b.screen_bounds(uw, uh, scale_f) else {
                            continue;
                        };
                        let br = bw.max(bh) * 0.42;
                        let dx = ax - bx;
                        let dy = ay - by;
                        let dist = (dx * dx + dy * dy).sqrt();
                        if dist < (ar + br) * 0.68 {
                            let nx = if dx.abs() > 1.0 { dx.signum() } else { 1.0 };
                            a.on_character_collision(nx, 0.72);
                            b.on_character_collision(-nx, 0.72);
                            state.collision_cd = 0.32;
                            break 'pair_col;
                        }
                    }
                }
            }
        }

        if !is_edge_now && !is_coll_now {
            state.fx.update_with_ai(dt, state.analyzer.bass, state.analyzer.energy, state.viz_ai_fx);
        }

        // Adaptive frame pacing: exact microsecond deadline pacing (zero DwmFlush 144/240Hz wakeups!)
        let geom_now = (state.win_x, state.win_y, state.win_w, state.win_h);
        let geom_changed = geom_now != state.prev_win_geom;
        let hover_key = (state.hovered, state.hover_btn, state.timeline_hover_x);
        let hover_changed = hover_key != state.prev_hover_key;
        let cov_c = state.cover_colors_smooth();
        let cov_snap = [
            [cov_c.stop_a.0, cov_c.stop_a.1, cov_c.stop_a.2],
            [cov_c.stop_b.0, cov_c.stop_b.1, cov_c.stop_b.2],
            [cov_c.stop_c.0, cov_c.stop_c.1, cov_c.stop_c.2],
        ];
        let cover_changed = cov_snap != state.prev_cover_snap;
        let media_changed = state.prev_media_key.0 != state.media_info.app_name
            || state.prev_media_key.1 != state.media_info.title
            || state.prev_media_key.2 != state.media_info.is_playing
            || state.prev_media_key.3 != state.media_info.duration_ms
            || state.prev_media_key.4 != state.media_info.repeat_mode;
        let pos_sec = state.media_info.estimated_position_ms() / 1000;
        let pos_visible = state.media_info.duration_ms > 0
            && (!is_edge_now || state.hover_anim > 0.18);
        let pos_sec_changed = pos_visible && pos_sec != state.prev_media_pos_sec;
        let vol_key = (state.volume_level.to_bits(), state.volume_muted);
        let vol_changed = vol_key != state.prev_vol_key;
        let edge_memes_vis = is_edge_now && (state.settings.dancer_mode || state.settings.joker_mode);
        let memes_active_vis = !is_coll_now
            && (state.settings.dancer_mode || state.settings.joker_mode)
            && (!is_edge_now || edge_memes_vis)
            && (meme_audio
                || (state.settings.joker_mode && !state.joker.is_settled())
                || (state.settings.dancer_mode && state.dancers.iter().any(|d| !d.is_settled())));
        let audio_moving = active || state.analyzer.energy > 0.004 || state.analyzer.bass > 0.004;
        let animating = morph_active
            || audio_moving
            || (target_anim - state.hover_anim).abs() > 0.005
            || (target_vp - state.vol_popup_anim).abs() > 0.005
            || state.volume_hud_timer > 0.01
            || state.adaptive_crossfade.is_some()
            || (tl_hov_target - state.timeline_hover).abs() > 0.005
            || (state.tooltip_hover_btn != HoverButton::None && state.tooltip_timer < 0.38)
            || (state.settings.window_form == WindowForm::DynamicIsland
                && state.hovered
                && state.island_hover_delay < 0.1)
            || state.lyric_trans < 0.995
            || (show_lyrics_now
                && state.media_info.is_playing
                && !state.lyric_window.current.is_empty())
            || (inst_target - state.instrumental_fade).abs() > 0.005
            || (is_edge_now && (state.edge_aura_h - target_edge_h).abs() > 0.6)
            || (state.settings.window_form == WindowForm::DynamicIsland
                && (state.island_expand - target_island_exp).abs() > 0.005)
            || memes_active_vis;
        let immediate = state.force_redraw
            || geom_changed
            || hover_changed
            || media_changed
            || cover_changed
            || vol_changed
            || pos_sec_changed
            || lyric_changed;
        let draw_now = immediate || (animating && frame_due);
        if draw_now {
            state.last_present = now;
            state.force_redraw = false;
            state.prev_win_geom = geom_now;
            state.prev_hover_key = hover_key;
            state.prev_cover_snap = cov_snap;
            if media_changed {
                state.prev_media_key.0.clone_from(&state.media_info.app_name);
                state.prev_media_key.1.clone_from(&state.media_info.title);
                state.prev_media_key.2 = state.media_info.is_playing;
                state.prev_media_key.3 = state.media_info.duration_ms;
                state.prev_media_key.4 = state.media_info.repeat_mode;
            }
            state.prev_media_pos_sec = pos_sec;
            state.prev_vol_key = vol_key;
        }
        state.idle_settled = !immediate && !animating;
        (dt, draw_now)
    })
    .unwrap_or((0.016, false));

    if should_draw {
        unsafe { present_widget(hwnd) };
    }
    let popup_hwnd = VOL_POPUP_HWND.with(Cell::get);
    if !popup_hwnd.is_null() {
        let sync = with_state(|s| {
            let show = s.visible && !s.fs_hidden && s.form_morph.is_none() && s.vol_popup_anim > 0.02;
            let changed = show != s.vol_popup_visible;
            s.vol_popup_visible = show;
            (show, changed, s.fs_active && s.settings.show_in_fullscreen())
        })
        .unwrap_or((false, false, false));
        unsafe {
            if sync.0 {
                present_vol_popup(popup_hwnd);
                if sync.1 {
                    ShowWindow(popup_hwnd, SW_SHOWNOACTIVATE);
                    if sync.2 {
                        apply_topmost(popup_hwnd, true);
                    }
                }
            } else if sync.1 {
                ShowWindow(popup_hwnd, SW_HIDE);
            }
        }
    }
    dt
}

fn run_hotkey_action(hwnd: HWND, action: HotkeyAction) {
    match action {
        HotkeyAction::PlayPause => {
            with_state(|s| {
                let target = if s.media_info.app_name.is_empty() {
                    None
                } else {
                    Some(s.media_info.app_name.clone())
                };
                s.media_monitor
                    .send_command(MediaCommand::PlayPause, target);
            });
        }
        HotkeyAction::PrevTrack => {
            with_state(|s| {
                s.repeat_seek_cd = 1.5;
                let target = if s.media_info.app_name.is_empty() {
                    None
                } else {
                    Some(s.media_info.app_name.clone())
                };
                s.media_monitor.send_command(MediaCommand::Prev, target);
            });
        }
        HotkeyAction::NextTrack => {
            with_state(|s| {
                s.repeat_seek_cd = 1.5;
                let target = if s.media_info.app_name.is_empty() {
                    None
                } else {
                    Some(s.media_info.app_name.clone())
                };
                s.media_monitor.send_command(MediaCommand::Next, target);
            });
        }
        HotkeyAction::VolumeUp => {
            with_state(|s| {
                s.adjust_volume(0.05);
                s.volume_hud_timer = 1.5;
            });
        }
        HotkeyAction::VolumeDown => {
            with_state(|s| {
                s.adjust_volume(-0.05);
                s.volume_hud_timer = 1.5;
            });
        }
        HotkeyAction::MuteToggle => {
            with_state(|s| {
                s.toggle_volume_mute();
                s.volume_hud_timer = 1.5;
            });
        }
        HotkeyAction::RepeatToggle => {
            with_state(|s| {
                s.send_cycle_repeat();
            });
        }
        HotkeyAction::NextMode => {
            let next = with_state(|s| s.settings.mode.next());
            if let Some(m) = next {
                set_mode(m);
                settings_ui::sync_settings_ui();
            }
        }
        HotkeyAction::ToggleVisible => {
            toggle_visibility(hwnd);
        }
        HotkeyAction::CycleForm => {
            let next = with_state(|s| s.settings.window_form.next()).unwrap_or(WindowForm::Card);
            set_window_form(next);
            settings_ui::sync_settings_ui();
        }
    }
}


/// Registers/unregisters passive Raw Input mouse listening (read-only, no hook) strictly while
/// hovering EdgeAura in fullscreen so wheel volume works over click-through empty ribbon areas
/// with zero background event overhead during gameplay.
unsafe fn sync_raw_wheel(hwnd: HWND, enable: bool, registered: &mut bool) {
    if enable == *registered {
        return;
    }
    const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
    const HID_USAGE_GENERIC_MOUSE: u16 = 0x02;
    let rid = RAWINPUTDEVICE {
        usUsagePage: HID_USAGE_PAGE_GENERIC,
        usUsage: HID_USAGE_GENERIC_MOUSE,
        dwFlags: if enable { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if enable { hwnd } else { ptr::null_mut() },
    };
    let ok = RegisterRawInputDevices(
        &rid,
        1,
        std::mem::size_of::<RAWINPUTDEVICE>() as u32,
    ) != 0;
    *registered = enable && ok;
}

fn apply_ex_style(hwnd: HWND, flag: u32, enable: bool, cache: &mut Option<bool>) {
    if *cache == Some(enable) {
        return;
    }
    *cache = Some(enable);
    unsafe {
        let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let has = (cur & (flag as isize)) != 0;
        if enable != has {
            let next = if enable {
                cur | (flag as isize)
            } else {
                cur & !(flag as isize)
            };
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

fn show_tray_menu(hwnd: HWND) {
    let (visible, mini, form) = with_state(|s| (s.visible, s.settings.mini_mode, s.settings.window_form))
        .unwrap_or((true, false, WindowForm::Card));
    unsafe {
        let menu: HMENU = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let t_toggle = to_wide(if visible { "Скрыть виджет" } else { "Показать виджет" });
        let t_mini = to_wide("Мини-режим");
        let t_form = to_wide(&format!("Форма: {}", form.label()));
        let t_settings = to_wide("Настройки...");
        let t_exit = to_wide("Выход");

        AppendMenuW(menu, MF_STRING, ID_TRAY_TOGGLE, t_toggle.as_ptr());
        AppendMenuW(menu, MF_STRING | if mini { MF_CHECKED } else { MF_UNCHECKED }, ID_TRAY_MINI, t_mini.as_ptr());
        AppendMenuW(menu, MF_STRING, ID_TRAY_FORM, t_form.as_ptr());
        AppendMenuW(menu, MF_STRING, ID_TRAY_SETTINGS, t_settings.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT, t_exit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, ptr::null());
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
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => {
            if with_state(|s| {
                s.form_morph.is_some()
                    || s.settings.window_form == WindowForm::EdgeAura
                    || s.fs_active
            })
                .unwrap_or(false)
            {
                MA_NOACTIVATE as isize
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_SETTINGCHANGE => {
            settings_ui::invalidate_reduced_motion();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DISPLAYCHANGE => {
            with_state(|s| {
                s.cached_monitor = None;
                s.cached_edge_monitor = None;
                cancel_form_morph(s);
                s.force_redraw = true;
                s.idle_settled = false;
            });
            sync_fullscreen_and_zorder(hwnd, true);
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as i32).clamp(72, 384);
            let old_dpi = DPI_CELL.with(|c| {
                let prev = c.get();
                c.set(new_dpi);
                prev
            });
            let suggested = if lparam != 0 {
                Some(*(lparam as *const RECT))
            } else {
                None
            };
            let new_fonts = (
                create_font(13, FW_SEMIBOLD as i32, new_dpi, ANTIALIASED_QUALITY as u32),
                create_font(22, FW_BOLD as i32, new_dpi, ANTIALIASED_QUALITY as u32),
                create_font(15, FW_SEMIBOLD as i32, new_dpi, ANTIALIASED_QUALITY as u32),
                create_font_face("Cascadia Mono", 11, FW_SEMIBOLD as i32, new_dpi, ANTIALIASED_QUALITY as u32),
            );
            with_state(|s| {
                let old_fonts = [
                    s.font_title,
                    s.font_lyric_active,
                    s.font_lyric_side,
                    s.font_mono,
                ];
                for f in old_fonts {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
                }
                s.font_title = new_fonts.0;
                s.font_lyric_active = new_fonts.1;
                s.font_lyric_side = new_fonts.2;
                s.font_mono = new_fonts.3;
                if let Some(surf) = s.surface.take() {
                    surf.destroy();
                }
                if let Some(sc) = s.text_scratch.take() {
                    sc.destroy();
                }
                if let Some(surf) = s.vol_popup_surface.take() {
                    surf.destroy();
                }
                if let Some(sc) = s.vol_popup_scratch.take() {
                    sc.destroy();
                }
                cancel_form_morph(s);
                s.normal_size = (
                    rescale_dpi_size(s.normal_size.0, old_dpi, new_dpi, scale(MIN_WIDTH, new_dpi)),
                    rescale_dpi_size(s.normal_size.1, old_dpi, new_dpi, scale(MIN_HEIGHT, new_dpi)),
                );
                if s.settings.window_form == WindowForm::Card {
                    if s.settings.mini_mode {
                        s.win_w = scale(MINI_WIDTH, new_dpi);
                        s.win_h = scale(MINI_HEIGHT, new_dpi);
                        if let Some(rc) = suggested {
                            s.win_x = rc.left;
                            s.win_y = rc.top;
                        }
                    } else if let Some(rc) = suggested {
                        s.win_x = rc.left;
                        s.win_y = rc.top;
                        s.win_w = (rc.right - rc.left).max(scale(MIN_WIDTH, new_dpi));
                        s.win_h = (rc.bottom - rc.top).max(scale(MIN_HEIGHT, new_dpi));
                    } else {
                        s.win_w = rescale_dpi_size(s.win_w, old_dpi, new_dpi, scale(MIN_WIDTH, new_dpi));
                        s.win_h = rescale_dpi_size(s.win_h, old_dpi, new_dpi, scale(MIN_HEIGHT, new_dpi));
                    }
                }
                s.cached_monitor = None;
                s.cached_edge_monitor = None;
                s.force_redraw = true;
                s.idle_settled = false;
            });
            0
        }
        WM_FS_RECHECK => {
            sync_fullscreen_and_zorder(hwnd, true);
            0
        }
        WM_SETCURSOR => {
            if with_state(|s| s.form_morph.is_some()).unwrap_or(false) {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_ARROW));
                return 1;
            }
            let (mini, anim, w, h, show_mc, show_rep, j_on, d_on, form, edge_layout, has_dur, edge_aura_h, island_exp) = with_state(|s| {
                (
                    s.settings.mini_mode,
                    s.hover_anim,
                    s.win_w,
                    s.win_h,
                    s.settings.show_media_controls,
                    s.show_repeat_now(),
                    s.settings.joker_mode,
                    s.settings.dancer_mode,
                    s.settings.window_form,
                    s.settings.edge_layout,
                    s.media_info.duration_ms > 0,
                    s.edge_aura_h,
                    s.island_expand,
                )
            })
            .unwrap_or((false, 0.0, BASE_WIDTH, BASE_HEIGHT, true, false, false, false, WindowForm::Card, EdgeLayoutPreset::Center, false, 18.0, 1.0));
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut pt) != 0 && ScreenToClient(hwnd, &mut pt) != 0 {
                let dpi = DPI_CELL.with(Cell::get);
                let scale_f = dpi.max(72) as f32 / 96.0;
                let is_island = form == WindowForm::DynamicIsland;
                let dx = if is_island { island_controls_shift_x(dpi) } else { 0 };
                let on_edge_btn = form == WindowForm::EdgeAura
                    && anim > 0.18
                    && ((show_mc && w >= scale(280, dpi) && {
                        let m = edge_aura_media_rects(w, h, dpi, show_rep, edge_layout);
                        rect_hit(m.prev, pt.x, pt.y)
                            || rect_hit(m.play, pt.x, pt.y)
                            || rect_hit(m.next, pt.x, pt.y)
                            || m.repeat.is_some_and(|rr| rect_hit(rr, pt.x, pt.y))
                            || rect_hit(m.volume, pt.x, pt.y)
                    }) || (!show_mc && w >= scale(260, dpi) && {
                        rect_hit(edge_aura_volume_rect(w, h, dpi, false, false, edge_layout), pt.x, pt.y)
                    }) || (w >= (260.0 * scale_f).round() as i32
                        && rect_hit(edge_aura_gear_rect(w, h, dpi), pt.x, pt.y)));
                let has_mc = show_mc && w >= scale(250, dpi);
                let island_ready = !is_island || island_exp >= 0.35;
                let on_btn = on_edge_btn
                    || (form != WindowForm::EdgeAura
                        && island_ready
                        && anim > 0.18
                        && (rect_hit(gear_button_rect(w, dpi, 1.0), pt.x, pt.y)
                            || (!is_island && rect_hit(mini_button_rect(w, dpi, 1.0), pt.x, pt.y))
                            || (w >= scale(250, dpi)
                                && rect_hit(shift_btn_rect_x(media_volume_rect(w, dpi, 1.0), dx), pt.x, pt.y))
                            || (has_mc
                                && ((show_rep && rect_hit(shift_btn_rect_x(media_repeat_rect(w, dpi, 1.0), dx), pt.x, pt.y))
                                    || rect_hit(shift_btn_rect_x(media_next_rect(w, dpi, 1.0, show_rep), dx), pt.x, pt.y)
                                    || rect_hit(shift_btn_rect_x(media_play_rect(w, dpi, 1.0, show_rep), dx), pt.x, pt.y)
                                    || rect_hit(shift_btn_rect_x(media_prev_rect(w, dpi, 1.0, show_rep), dx), pt.x, pt.y)))));
                let on_timeline = has_dur
                    && ((form == WindowForm::EdgeAura
                        && anim > 0.18
                        && edge_aura_h >= scale(48, dpi) as f32
                        && {
                            let (tl_l, tl_t, tl_r, tl_b) = edge_aura_progress_rect(w, h, dpi);
                            pt.x >= tl_l - scale(6, dpi)
                                && pt.x <= tl_r + scale(6, dpi)
                                && pt.y >= tl_t - scale(4, dpi)
                                && pt.y <= tl_b + scale(2, dpi)
                        })
                        || (form != WindowForm::EdgeAura
                            && island_ready
                            && h >= scale(110, dpi)
                            && {
                                let (tl_l, tl_t, tl_r, tl_b) = progress_bar_rect(w, h, dpi);
                                pt.x >= tl_l - scale(8, dpi)
                                    && pt.x <= tl_r + scale(8, dpi)
                                    && pt.y >= tl_t - scale(6, dpi)
                                    && pt.y <= tl_b + scale(4, dpi)
                            }));
                let edge = if form == WindowForm::Card {
                    hit_test_resize_edge(pt.x, pt.y, w, h, dpi, mini)
                } else {
                    ResizeEdge::None
                };
                let on_char = edge == ResizeEdge::None
                    && (j_on || d_on)
                    && with_state(|s| {
                        let uw = w.max(1) as usize;
                        let uh = h.max(1) as usize;
                        (d_on
                            && s.dancers
                                .iter()
                                .any(|d| d.hit_test(pt.x as f32, pt.y as f32, uw, uh, scale_f)))
                            || (j_on && s.joker.hit_test(pt.x as f32, pt.y as f32, uw, uh, scale_f))
                    })
                    .unwrap_or(false);
                let cur_id = if on_btn || on_char || (on_timeline && edge == ResizeEdge::None) {
                    IDC_HAND
                } else {
                    match edge {
                        ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
                        ResizeEdge::TopRight | ResizeEdge::BottomLeft => IDC_SIZENESW,
                        ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
                        ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
                        ResizeEdge::None => IDC_ARROW,
                    }
                };
                SetCursor(LoadCursorW(ptr::null_mut(), cur_id));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            if with_state(|s| s.form_morph.is_some()).unwrap_or(false) {
                return 0;
            }
            let (mini, anim, w, h, wx, wy, show_mc, show_rep, is_edge, edge_layout) = with_state(|s| {
                (
                    s.settings.mini_mode,
                    s.hover_anim,
                    s.win_w,
                    s.win_h,
                    s.win_x,
                    s.win_y,
                    s.settings.show_media_controls,
                    s.show_repeat_now(),
                    s.settings.window_form == WindowForm::EdgeAura,
                    s.settings.edge_layout,
                )
            })
            .unwrap_or((false, 0.0, BASE_WIDTH, BASE_HEIGHT, 0, 0, true, false, false, EdgeLayoutPreset::Center));
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mut cpt = pt;
            ScreenToClient(hwnd, &mut cpt);
            let dpi = DPI_CELL.with(Cell::get);
            let scale_f = dpi.max(72) as f32 / 96.0;

            if is_edge && anim > 0.18 {
                if show_mc && w >= scale(280, dpi) {
                    let m = edge_aura_media_rects(w, h, dpi, show_rep, edge_layout);
                    let cmd = if rect_hit(m.prev, cpt.x, cpt.y) {
                        Some(MediaCommand::Prev)
                    } else if rect_hit(m.play, cpt.x, cpt.y) {
                        Some(MediaCommand::PlayPause)
                    } else if rect_hit(m.next, cpt.x, cpt.y) {
                        Some(MediaCommand::Next)
                    } else if m.repeat.is_some_and(|rr| rect_hit(rr, cpt.x, cpt.y)) {
                        Some(MediaCommand::CycleRepeat)
                    } else {
                        None
                    };
                    if let Some(c) = cmd {
                        with_state(|s| {
                            if c == MediaCommand::CycleRepeat {
                                s.send_cycle_repeat();
                                return;
                            }
                            if matches!(c, MediaCommand::Prev | MediaCommand::Next) {
                                s.repeat_seek_cd = 1.5;
                            }
                            let target = if s.media_info.app_name.is_empty() {
                                None
                            } else {
                                Some(s.media_info.app_name.clone())
                            };
                            s.media_monitor.send_command(c, target);
                        });
                        return 0;
                    }
                    if rect_hit(m.volume, cpt.x, cpt.y) {
                        with_state(|s| {
                            s.toggle_volume_mute();
                            s.vol_popup_grace = 0.25;
                        });
                        return 0;
                    }
                } else if w >= scale(260, dpi)
                    && rect_hit(
                        edge_aura_volume_rect(w, h, dpi, show_mc, show_rep, edge_layout),
                        cpt.x,
                        cpt.y,
                    )
                {
                    with_state(|s| {
                        s.toggle_volume_mute();
                        s.vol_popup_grace = 0.25;
                    });
                    return 0;
                }
                if w >= scale(260, dpi) && rect_hit(edge_aura_gear_rect(w, h, dpi), cpt.x, cpt.y) {
                    settings_ui::open_settings(hwnd);
                    return 0;
                }
                let edge_seek = with_state(|s| {
                    if s.media_info.duration_ms == 0 || s.edge_aura_h < scale(48, dpi) as f32 {
                        return None;
                    }
                    let (tl_l, tl_t, tl_r, tl_b) = edge_aura_progress_rect(w, h, dpi);
                    if cpt.x >= tl_l - scale(6, dpi)
                        && cpt.x <= tl_r + scale(6, dpi)
                        && cpt.y >= tl_t - scale(4, dpi)
                        && cpt.y <= tl_b + scale(2, dpi)
                    {
                        let cx = cpt.x.clamp(tl_l, tl_r);
                        let ms = edge_aura_seek_ms(cx, (tl_t + tl_b) / 2, w, h, dpi, s.media_info.duration_ms)?;
                        let app = if s.media_info.app_name.is_empty() {
                            None
                        } else {
                            Some(s.media_info.app_name.clone())
                        };
                        Some((ms, app, cx))
                    } else {
                        None
                    }
                })
                .flatten();
                if let Some((ms, app, cx)) = edge_seek {
                    with_state(|s| {
                        s.media_monitor.send_command(MediaCommand::Seek(ms), app);
                        s.timeline_hover_x = Some(cx);
                        s.drag = DragAction::Seek { is_edge: true };
                        s.last_seek_send = Instant::now();
                    });
                    SetCapture(hwnd);
                    return 0;
                }
            }
            if is_edge {
                return 0;
            }

            let (form_now, island_exp) = with_state(|s| (s.settings.window_form, s.island_expand))
                .unwrap_or((WindowForm::Card, 1.0));
            let is_island = form_now == WindowForm::DynamicIsland;
            let dx = if is_island { island_controls_shift_x(dpi) } else { 0 };
            let island_ready = !is_island || island_exp >= 0.35;

            if anim > 0.18 && island_ready && !is_edge {
                if rect_hit(gear_button_rect(w, dpi, 1.0), cpt.x, cpt.y) {
                    settings_ui::open_settings(hwnd);
                    return 0;
                }
                if !is_island && rect_hit(mini_button_rect(w, dpi, 1.0), cpt.x, cpt.y) {
                    set_mini_mode(!mini);
                    settings_ui::sync_settings_ui();
                    return 0;
                }
                let has_mc = show_mc && w >= scale(250, dpi);
                if has_mc {
                    let cmd = if rect_hit(shift_btn_rect_x(media_prev_rect(w, dpi, 1.0, show_rep), dx), cpt.x, cpt.y) {
                        Some(MediaCommand::Prev)
                    } else if rect_hit(shift_btn_rect_x(media_play_rect(w, dpi, 1.0, show_rep), dx), cpt.x, cpt.y) {
                        Some(MediaCommand::PlayPause)
                    } else if rect_hit(shift_btn_rect_x(media_next_rect(w, dpi, 1.0, show_rep), dx), cpt.x, cpt.y) {
                        Some(MediaCommand::Next)
                    } else if show_rep && rect_hit(shift_btn_rect_x(media_repeat_rect(w, dpi, 1.0), dx), cpt.x, cpt.y) {
                        Some(MediaCommand::CycleRepeat)
                    } else {
                        None
                    };
                    if let Some(c) = cmd {
                        with_state(|s| {
                            if c == MediaCommand::CycleRepeat {
                                s.send_cycle_repeat();
                                return;
                            }
                            if matches!(c, MediaCommand::Prev | MediaCommand::Next) {
                                s.repeat_seek_cd = 1.5;
                            }
                            let target = if s.media_info.app_name.is_empty() {
                                None
                            } else {
                                Some(s.media_info.app_name.clone())
                            };
                            s.media_monitor.send_command(c, target);
                        });
                        return 0;
                    }
                }
                if w >= scale(250, dpi) && rect_hit(shift_btn_rect_x(media_volume_rect(w, dpi, 1.0), dx), cpt.x, cpt.y) {
                    with_state(|s| {
                        s.toggle_volume_mute();
                        s.vol_popup_grace = 0.25;
                    });
                    return 0;
                }
            }

            // Resize border takes priority over seek bar in the bottom 8px of Card mode.
            let edge = if form_now == WindowForm::Card {
                hit_test_resize_edge(cpt.x, cpt.y, w, h, dpi, mini)
            } else {
                ResizeEdge::None
            };
            if edge == ResizeEdge::None {
                let seek_target = with_state(|s| {
                    if s.media_info.duration_ms == 0
                        || h < scale(110, dpi)
                        || s.settings.window_form == WindowForm::EdgeAura
                        || (s.settings.window_form == WindowForm::DynamicIsland
                            && s.island_expand < 0.35)
                    {
                        return None;
                    }
                    let (tl_l, tl_t, tl_r, tl_b) = progress_bar_rect(w, h, dpi);
                    if cpt.x >= tl_l - scale(8, dpi)
                        && cpt.x <= tl_r + scale(8, dpi)
                        && cpt.y >= tl_t - scale(6, dpi)
                        && cpt.y <= tl_b + scale(4, dpi)
                    {
                        let cx = cpt.x.clamp(tl_l, tl_r);
                        let ms = timeline_seek_ms(cx, (tl_t + tl_b) / 2, w, h, dpi, s.media_info.duration_ms)?;
                        let app = if s.media_info.app_name.is_empty() {
                            None
                        } else {
                            Some(s.media_info.app_name.clone())
                        };
                        Some((ms, app, cx))
                    } else {
                        None
                    }
                })
                .flatten();
                if let Some((ms, app, cx)) = seek_target {
                    with_state(|s| {
                        s.media_monitor.send_command(MediaCommand::Seek(ms), app);
                        s.timeline_hover_x = Some(cx);
                        s.drag = DragAction::Seek { is_edge: false };
                        s.last_seek_send = Instant::now();
                    });
                    SetCapture(hwnd);
                    return 0;
                }
            }
            let action = if edge != ResizeEdge::None {
                DragAction::Resize {
                    edge,
                    grab_x: pt.x,
                    grab_y: pt.y,
                    start_x: wx,
                    start_y: wy,
                    start_w: w,
                    start_h: h,
                }
            } else {
                let char_hit = with_state(|s| {
                    let uw = w.max(1) as usize;
                    let uh = h.max(1) as usize;
                    let fx = cpt.x as f32;
                    let fy = cpt.y as f32;
                    let grabbed_dancer = if s.settings.dancer_mode {
                        s.dancers
                            .iter()
                            .enumerate()
                            .rev()
                            .find(|(_, d)| d.hit_test(fx, fy, uw, uh, scale_f))
                            .map(|(idx, _)| idx)
                    } else {
                        None
                    };
                    if let Some(d_idx) = grabbed_dancer {
                        s.dancers[d_idx].begin_grab(fx, fy);
                        s.last_drag_tick = Instant::now();
                        Some(DragAction::GrabDancer(d_idx))
                    } else if s.settings.joker_mode && s.joker.hit_test(fx, fy, uw, uh, scale_f) {
                        s.joker.begin_grab(fx, fy, uw, uh, scale_f);
                        s.last_drag_tick = Instant::now();
                        Some(DragAction::GrabJoker)
                    } else {
                        None
                    }
                })
                .flatten();
                char_hit.unwrap_or(DragAction::Move {
                    grab_x: pt.x,
                    grab_y: pt.y,
                    start_x: wx,
                    start_y: wy,
                })
            };
            with_state(|s| {
                s.drag = action;
                if matches!(action, DragAction::Move { .. } | DragAction::Resize { .. }) {
                    s.card_clamped_from = None;
                }
            });
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let drag = with_state(|s| s.drag).unwrap_or(DragAction::None);
            if drag == DragAction::None {
                return 0;
            }
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let dpi = DPI_CELL.with(Cell::get);
            let scale_f = dpi.max(72) as f32 / 96.0;
            let min_w = scale(MIN_WIDTH, dpi);
            let min_h = scale(MIN_HEIGHT, dpi);

            match drag {
                DragAction::GrabDancer(d_idx) => {
                    let mut cpt = pt;
                    ScreenToClient(hwnd, &mut cpt);
                    with_state(|s| {
                        let now = Instant::now();
                        let dt = now.duration_since(s.last_drag_tick).as_secs_f32().clamp(0.004, 0.08);
                        s.last_drag_tick = now;
                        let uw = s.win_w.max(1) as usize;
                        let uh = s.win_h.max(1) as usize;
                        if let Some(d) = s.dancers.get_mut(d_idx) {
                            d.drag_to(cpt.x as f32, cpt.y as f32, dt, uw, uh, scale_f);
                        }
                    });
                }
                DragAction::GrabJoker => {
                    let mut cpt = pt;
                    ScreenToClient(hwnd, &mut cpt);
                    with_state(|s| {
                        let now = Instant::now();
                        let dt = now.duration_since(s.last_drag_tick).as_secs_f32().clamp(0.004, 0.08);
                        s.last_drag_tick = now;
                        let uw = s.win_w.max(1) as usize;
                        let uh = s.win_h.max(1) as usize;
                        s.joker.drag_to(cpt.x as f32, cpt.y as f32, dt, uw, uh, scale_f);
                    });
                }
                DragAction::VolumePopup => {}
                DragAction::Seek { is_edge } => {
                    let mut cpt = pt;
                    ScreenToClient(hwnd, &mut cpt);
                    with_state(|s| {
                        if s.media_info.duration_ms == 0 {
                            return;
                        }
                        let (tl_l, tl_t, tl_r, tl_b) = if is_edge {
                            edge_aura_progress_rect(s.win_w, s.win_h, dpi)
                        } else {
                            progress_bar_rect(s.win_w, s.win_h, dpi)
                        };
                        let cx = cpt.x.clamp(tl_l, tl_r);
                        s.timeline_hover_x = Some(cx);
                        let now = Instant::now();
                        if now.duration_since(s.last_seek_send).as_millis() >= 60 {
                            s.last_seek_send = now;
                            let ms = if is_edge {
                                edge_aura_seek_ms(cx, (tl_t + tl_b) / 2, s.win_w, s.win_h, dpi, s.media_info.duration_ms)
                            } else {
                                timeline_seek_ms(cx, (tl_t + tl_b) / 2, s.win_w, s.win_h, dpi, s.media_info.duration_ms)
                            };
                            if let Some(target_ms) = ms {
                                let app = if s.media_info.app_name.is_empty() {
                                    None
                                } else {
                                    Some(s.media_info.app_name.clone())
                                };
                                s.media_monitor.send_command(MediaCommand::Seek(target_ms), app);
                            }
                        }
                    });
                }
                DragAction::Move { grab_x, grab_y, start_x, start_y } => {
                    with_state(|s| {
                        let mut nx = start_x + (pt.x - grab_x);
                        let mut ny = start_y + (pt.y - grab_y);
                        if s.settings.window_form == WindowForm::DynamicIsland {
                            if let Some((work, _)) = s.cached_monitor {
                                let snap = scale(18, dpi);
                                let mid_x = work.left + (work.right - work.left) / 2;
                                if ((nx + s.win_w / 2) - mid_x).abs() <= snap {
                                    nx = mid_x - s.win_w / 2;
                                }
                                let top_y = work.top + scale(10, dpi);
                                let bot_y = work.bottom - scale(10, dpi) - s.win_h;
                                if (ny - top_y).abs() <= snap {
                                    ny = top_y;
                                } else if (ny - bot_y).abs() <= snap {
                                    ny = bot_y;
                                }
                                nx = nx.clamp(work.left + 8, (work.right - s.win_w - 8).max(work.left + 8));
                                ny = ny.clamp(work.top + 8, (work.bottom - s.win_h - 8).max(work.top + 8));
                            }
                        }
                        s.win_x = nx;
                        s.win_y = ny;
                    });
                }
                DragAction::Resize { edge, grab_x, grab_y, start_x, start_y, start_w, start_h } => {
                    with_state(|s| {
                        let dx = pt.x - grab_x;
                        let dy = pt.y - grab_y;
                        let (mut nx, mut ny, mut nw, mut nh) = (start_x, start_y, start_w, start_h);
                        if matches!(edge, ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft) {
                            nw = (start_w - dx).max(min_w);
                            nx = start_x + (start_w - nw);
                        }
                        if matches!(edge, ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight) {
                            nw = (start_w + dx).max(min_w);
                        }
                        if matches!(edge, ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight) {
                            nh = (start_h - dy).max(min_h);
                            ny = start_y + (start_h - nh);
                        }
                        if matches!(edge, ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight) {
                            nh = (start_h + dy).max(min_h);
                        }
                        s.win_x = nx;
                        s.win_y = ny;
                        s.win_w = nw;
                        s.win_h = nh;
                        s.normal_size = (nw, nh);
                    });
                }
                DragAction::None => {}
            }
            0
        }
        WM_LBUTTONUP => {
            let dpi = DPI_CELL.with(Cell::get);
            let scale_f = dpi.max(72) as f32 / 96.0;
            let (was_dragging, sync_settings) = with_state(|s| {
                let prev = s.drag;
                s.drag = DragAction::None;
                let uw = s.win_w.max(1) as usize;
                let uh = s.win_h.max(1) as usize;
                let mut need_sync = false;
                match prev {
                    DragAction::Seek { is_edge } => {
                        let mut cpt = POINT { x: 0, y: 0 };
                        unsafe {
                            if GetCursorPos(&mut cpt) != 0 && ScreenToClient(hwnd, &mut cpt) != 0 && s.media_info.duration_ms > 0 {
                                let (tl_l, tl_t, tl_r, tl_b) = if is_edge {
                                    edge_aura_progress_rect(s.win_w, s.win_h, dpi)
                                } else {
                                    progress_bar_rect(s.win_w, s.win_h, dpi)
                                };
                                let cx = cpt.x.clamp(tl_l, tl_r);
                                let ms = if is_edge {
                                    edge_aura_seek_ms(cx, (tl_t + tl_b) / 2, s.win_w, s.win_h, dpi, s.media_info.duration_ms)
                                } else {
                                    timeline_seek_ms(cx, (tl_t + tl_b) / 2, s.win_w, s.win_h, dpi, s.media_info.duration_ms)
                                };
                                if let Some(target_ms) = ms {
                                    let app = if s.media_info.app_name.is_empty() {
                                        None
                                    } else {
                                        Some(s.media_info.app_name.clone())
                                    };
                                    s.media_monitor.send_command(MediaCommand::Seek(target_ms), app);
                                }
                            }
                        }
                    }
                    DragAction::GrabJoker => {
                        s.joker.end_grab(uw, uh, scale_f);
                    }
                    DragAction::GrabDancer(d_idx) => {
                        if let Some(d) = s.dancers.get_mut(d_idx) {
                            let pos = d.end_grab(uw, uh, scale_f);
                            let id = d.id.clone();
                            s.settings.dancer_positions.insert(id, pos);
                            s.save();
                            need_sync = true;
                        }
                    }
                    DragAction::Move { .. } | DragAction::Resize { .. }
                        if s.settings.window_form == WindowForm::Card =>
                    {
                        let (_, mon_w) = monitor_work_and_width(hwnd);
                        if !is_stretched_card_size(s.win_w, s.win_h, mon_w, dpi) {
                            s.settings.card_geom = Some((s.win_x, s.win_y, s.win_w, s.win_h));
                            s.save();
                        }
                    }
                    DragAction::Move { .. } if s.settings.window_form == WindowForm::DynamicIsland => {
                        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
                        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                        let mut cx = s.win_x + s.win_w / 2;
                        let mut ay = s.win_y;
                        if !mon.is_null() && unsafe { GetMonitorInfoW(mon, &mut mi) != 0 } {
                            let work = mi.rcWork;
                            let snap = scale(18, dpi);
                            let coll_h = scale(42, dpi);
                            let mid_x = work.left + (work.right - work.left) / 2;
                            let work_mid_y = (work.top + work.bottom) / 2;
                            if (cx - mid_x).abs() <= snap {
                                cx = mid_x;
                            }
                            if (s.win_y - (work.top + scale(10, dpi))).abs() <= snap {
                                ay = work.top + scale(10, dpi);
                            } else if ((s.win_y + s.win_h) - (work.bottom - scale(10, dpi))).abs() <= snap {
                                ay = work.bottom - scale(10, dpi) - coll_h;
                            } else if s.win_y + s.win_h / 2 > work_mid_y {
                                ay = s.win_y + s.win_h - coll_h;
                            }
                        }
                        s.settings.island_pos = Some((cx, ay));
                        s.save();
                    }
                    _ => {}
                }
                (prev != DragAction::None, need_sync)
            })
            .unwrap_or((false, false));
            if was_dragging {
                ReleaseCapture();
            }
            if sync_settings {
                settings_ui::sync_settings_ui();
            }
            0
        }
        WM_CAPTURECHANGED => {
            let dpi = DPI_CELL.with(Cell::get);
            let scale_f = dpi.max(72) as f32 / 96.0;
            let need_sync = with_state(|s| {
                let prev = s.drag;
                s.drag = DragAction::None;
                let uw = s.win_w.max(1) as usize;
                let uh = s.win_h.max(1) as usize;
                match prev {
                    DragAction::Seek { .. } => false,
                    DragAction::GrabJoker => {
                        s.joker.end_grab(uw, uh, scale_f);
                        false
                    }
                    DragAction::GrabDancer(d_idx) => {
                        if let Some(d) = s.dancers.get_mut(d_idx) {
                            let pos = d.end_grab(uw, uh, scale_f);
                            let id = d.id.clone();
                            s.settings.dancer_positions.insert(id, pos);
                            s.save();
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            })
            .unwrap_or(false);
            if need_sync {
                settings_ui::sync_settings_ui();
            }
            0
        }
        WM_INPUT => {
            let mut raw: RAWINPUT = std::mem::zeroed();
            let mut size = std::mem::size_of::<RAWINPUT>() as u32;
            let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
            let got = GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                (&mut raw as *mut RAWINPUT).cast::<c_void>(),
                &mut size,
                header_size,
            );
            if got != u32::MAX && got >= header_size && raw.header.dwType == RIM_TYPEMOUSE {
                let mouse = raw.data.mouse;
                let flags = mouse.Anonymous.Anonymous.usButtonFlags;
                if (flags & RI_MOUSE_WHEEL as u16) != 0 {
                    let wheel_delta = mouse.Anonymous.Anonymous.usButtonData as i16;
                    let delta = (wheel_delta as f32 / WHEEL_DELTA as f32) * 0.04;
                    if delta.abs() > 1e-4 {
                        let mut pt = POINT { x: 0, y: 0 };
                        if GetCursorPos(&mut pt) != 0 {
                            let dpi = DPI_CELL.with(Cell::get);
                            with_state(|s| {
                                if !edge_aura_wants_raw_wheel(
                                    s.settings.window_form == WindowForm::EdgeAura,
                                    s.fs_active,
                                    s.hovered,
                                    s.visible,
                                    s.fs_hidden,
                                ) {
                                    return;
                                }
                                let hit_top = edge_aura_hit_top_y(
                                    s.win_h,
                                    s.hover_anim,
                                    s.settings.edge_height_px,
                                    dpi,
                                );
                                let in_ribbon_box = pt.x >= s.win_x
                                    && pt.x < s.win_x + s.win_w
                                    && pt.y >= s.win_y + hit_top
                                    && pt.y < s.win_y + s.win_h;
                                let (px, py, pw, ph) = s.vol_popup_pos;
                                let in_popup = s.vol_popup_visible
                                    && rect_hit((px, py, px + pw, py + ph), pt.x, pt.y);
                                if in_ribbon_box || in_popup {
                                    s.adjust_volume(delta);
                                    s.volume_hud_timer = 1.5;
                                    if in_popup {
                                        s.vol_popup_grace = 0.25;
                                    }
                                }
                            });
                        }
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let allow_wheel = with_state(|s| {
                if s.form_morph.is_some() {
                    return false;
                }
                if s.settings.window_form == WindowForm::EdgeAura {
                    if s.fs_active {
                        !s.raw_wheel_registered
                    } else {
                        s.hovered
                    }
                } else {
                    true
                }
            })
            .unwrap_or(true);
            if !allow_wheel {
                return 0;
            }
            let z_delta = ((wparam >> 16) as u16) as i16;
            let delta = (z_delta as f32 / WHEEL_DELTA as f32) * 0.04;
            if delta.abs() > 1e-4 {
                with_state(|s| {
                    s.adjust_volume(delta);
                    s.volume_hud_timer = 1.5;
                });
            }
            0
        }
        WM_HOTKEY => {
            if let Some(action) = HotkeyAction::from_id(wparam as i32) {
                with_state(|s| s.hotkey_mgr.mark_fired(action));
                run_hotkey_action(hwnd, action);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let block = with_state(|s| {
                if s.form_morph.is_some() {
                    return true;
                }
                let mut cpt = POINT { x: 0, y: 0 };
                let has_pt = GetCursorPos(&mut cpt) != 0 && ScreenToClient(hwnd, &mut cpt) != 0;
                let dpi = DPI_CELL.with(Cell::get);
                let on_bar = has_pt && s.media_info.duration_ms > 0 && {
                    if s.settings.window_form == WindowForm::EdgeAura {
                        let (l, t, r, b) = edge_aura_progress_rect(s.win_w, s.win_h, dpi);
                        cpt.x >= l - scale(6, dpi) && cpt.x <= r + scale(6, dpi) && cpt.y >= t - scale(4, dpi) && cpt.y <= b + scale(2, dpi)
                    } else if s.win_h >= scale(110, dpi) {
                        let (l, t, r, b) = progress_bar_rect(s.win_w, s.win_h, dpi);
                        cpt.x >= l - scale(8, dpi) && cpt.x <= r + scale(8, dpi) && cpt.y >= t - scale(6, dpi) && cpt.y <= b + scale(4, dpi)
                    } else {
                        false
                    }
                };
                s.hover_btn != HoverButton::None || on_bar || s.settings.window_form == WindowForm::EdgeAura
            })
            .unwrap_or(true);
            if !block {
                let next = with_state(|s| s.settings.mode.next());
                if let Some(m) = next {
                    set_mode(m);
                    settings_ui::sync_settings_ui();
                }
            }
            0
        }
        WM_RBUTTONUP => {
            settings_ui::open_settings(hwnd);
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
                ID_TRAY_MINI => {
                    let next = with_state(|s| !s.settings.mini_mode).unwrap_or(false);
                    set_mini_mode(next);
                    settings_ui::sync_settings_ui();
                }
                ID_TRAY_FORM => {
                    let next = with_state(|s| s.settings.window_form.next()).unwrap_or(WindowForm::Card);
                    set_window_form(next);
                    settings_ui::sync_settings_ui();
                }
                ID_TRAY_SETTINGS => settings_ui::open_settings(hwnd),
                ID_TRAY_EXIT => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let fg_h = FG_EVENT_HOOK.with(|c| {
                let h = c.get();
                c.set(ptr::null_mut());
                h
            });
            if !fg_h.is_null() {
                UnhookWinEvent(fg_h);
            }
            let min_h = MIN_EVENT_HOOK.with(|c| {
                let h = c.get();
                c.set(ptr::null_mut());
                h
            });
            if !min_h.is_null() {
                UnhookWinEvent(min_h);
            }
            with_state(|s| {
                unsafe { sync_raw_wheel(hwnd, false, &mut s.raw_wheel_registered) };
                s.hotkey_mgr.unregister_all(hwnd);
            });
            settings_ui::destroy_settings();
            let pop = VOL_POPUP_HWND.with(|c| {
                let h = c.get();
                c.set(ptr::null_mut());
                h
            });
            if !pop.is_null() {
                DestroyWindow(pop);
            }
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..std::mem::zeroed()
            };
            Shell_NotifyIconW(NIM_DELETE, &nid);

            let res = with_state(|s| {
                if s.track_memory_dirty {
                    let _ = s.track_memory.save_default();
                    s.track_memory_dirty = false;
                }
                if let Some(surf) = s.surface.take() {
                    surf.destroy();
                }
                if let Some(scratch) = s.text_scratch.take() {
                    scratch.destroy();
                }
                if let Some(surf) = s.vol_popup_surface.take() {
                    surf.destroy();
                }
                if let Some(scratch) = s.vol_popup_scratch.take() {
                    scratch.destroy();
                }
                cancel_form_morph(s);
                let icon = s.tray_icon;
                let fonts = [
                    s.font_title,
                    s.font_lyric_active,
                    s.font_lyric_side,
                    s.font_mono,
                ];
                s.tray_icon = ptr::null_mut();
                s.font_title = ptr::null_mut();
                s.font_lyric_active = ptr::null_mut();
                s.font_lyric_side = ptr::null_mut();
                s.font_mono = ptr::null_mut();
                (icon, fonts)
            });
            if let Some((icon, fonts)) = res {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                for f in fonts {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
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
    let initial_topmost = initial.settings.topmost;
    let initial_mini = initial.settings.mini_mode;

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(initial);
    });

    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(ptr::null());
        let cursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
        let class_name = to_wide(WINDOW_CLASS_NAME);

        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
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
            return;
        }
        MAIN_HWND.with(|c| c.set(hwnd));

        let fg_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            ptr::null_mut(),
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        FG_EVENT_HOOK.with(|c| c.set(fg_hook));
        let min_hook = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZEEND,
            EVENT_SYSTEM_MINIMIZEEND,
            ptr::null_mut(),
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        MIN_EVENT_HOOK.with(|c| c.set(min_hook));

        let pop_class = to_wide(VOL_POPUP_CLASS);
        let pwc = WNDCLASSW {
            lpfnWndProc: Some(vol_popup_wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            hbrBackground: ptr::null_mut(),
            lpszClassName: pop_class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&pwc);
        let pop_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            pop_class.as_ptr(),
            ptr::null(),
            WS_POPUP,
            0,
            0,
            44,
            140,
            hwnd,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if !pop_hwnd.is_null() {
            VOL_POPUP_HWND.with(|c| c.set(pop_hwnd));
        }

        let dpi = {
            let d = GetDpiForWindow(hwnd) as i32;
            if d > 0 { d } else { 96 }
        };
        DPI_CELL.with(|c| c.set(dpi));

        let normal_w = scale(BASE_WIDTH, dpi);
        let normal_h = scale(BASE_HEIGHT, dpi);
        let (work, mon_w) = monitor_work_and_width(hwnd);
        let initial_form = with_state(|s| s.settings.window_form).unwrap_or(WindowForm::Card);
        let saved_card = with_state(|s| s.settings.card_geom).flatten();
        let (x, y, w, h) = if initial_form == WindowForm::Card {
            if initial_mini {
                let (mw, mh) = (scale(MINI_WIDTH, dpi), scale(MINI_HEIGHT, dpi));
                let (cx, cy, _, _) =
                    sanitize_card_geom(saved_card, work, mon_w, dpi, (mw, mh));
                (cx, cy, mw, mh)
            } else {
                sanitize_card_geom(saved_card, work, mon_w, dpi, (normal_w, normal_h))
            }
        } else {
            (
                ((screen_w - normal_w) / 2).max(20),
                (screen_h - normal_h - scale(72, dpi)).max(20),
                normal_w,
                normal_h,
            )
        };

        SetWindowPos(hwnd, ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let font_title = create_font(13, FW_SEMIBOLD as i32, dpi, ANTIALIASED_QUALITY as u32);
        let font_lyric_active = create_font(22, FW_BOLD as i32, dpi, ANTIALIASED_QUALITY as u32);
        let font_lyric_side = create_font(15, FW_SEMIBOLD as i32, dpi, ANTIALIASED_QUALITY as u32);
        let font_mono = create_font_face("Cascadia Mono", 11, FW_SEMIBOLD as i32, dpi, ANTIALIASED_QUALITY as u32);
        let tray_icon = create_tray_icon();

        with_state(|s| {
            s.normal_size = (normal_w, normal_h);
            s.win_x = x;
            s.win_y = y;
            s.win_w = w;
            s.win_h = h;
            s.tray_icon = tray_icon;
            s.font_title = font_title;
            s.font_lyric_active = font_lyric_active;
            s.font_lyric_side = font_lyric_side;
            s.font_mono = font_mono;
        });

        apply_topmost(hwnd, initial_topmost);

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

        present_widget(hwnd);

        const TIMER_HIGH_RES: u32 = 0x0000_0002;
        const TIMER_ACCESS: u32 = 0x001F_0003;
        const WAIT_INFINITE: u32 = 0xFFFF_FFFF;
        const QS_ALL_INPUT_MASK: u32 = 0x04FF;

        let mut wait_timer =
            CreateWaitableTimerExW(ptr::null(), ptr::null(), TIMER_HIGH_RES, TIMER_ACCESS);
        if wait_timer.is_null() {
            wait_timer = CreateWaitableTimerExW(ptr::null(), ptr::null(), 0, TIMER_ACCESS);
        }
        let sleep_until_msg = |dur: Duration| {
            if !wait_timer.is_null() {
                let due_100ns = -((dur.as_nanos() / 100).max(1) as i64);
                SetWaitableTimer(wait_timer, &due_100ns, 0, None, ptr::null(), 0);
                let handles = [wait_timer];
                MsgWaitForMultipleObjects(1, handles.as_ptr(), 0, WAIT_INFINITE, QS_ALL_INPUT_MASK);
            } else if dur >= Duration::from_millis(1) {
                std::thread::sleep(dur);
            }
        };

        let mut next_frame_at = Instant::now();
        let mut msg: MSG = std::mem::zeroed();
        'main: loop {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break 'main;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let now_loop = Instant::now();
            let frame_due = now_loop >= next_frame_at;
            let _ = tick_frame(hwnd, frame_due);
            settings_ui::tick_and_draw();
            let settings_open = settings_ui::is_active_visible();

            let (is_vis, is_fs_hidden, is_idle, active_cap_us, poll_hk_fast) = with_state(|s| {
                let show_fs = s.settings.show_in_fullscreen();
                let suspend = (!show_fs && s.fs_active)
                    || settings_ui::is_capturing_hotkey();
                let needs_poll =
                    s.hotkey_mgr
                        .needs_polling(&s.settings.hotkeys, suspend, s.fs_active);
                let fs_fast = s.fs_hidden
                    && s.settings.hotkeys.global_enabled
                    && show_fs;
                let morphing = s.form_morph.is_some();
                let interacting = s.hovered || s.volume_hud_timer > 0.01 || s.vol_popup_anim > 0.01 || morphing;
                let cap = if s.fs_active && !interacting {
                    s.settings.fs_fps_cap
                } else {
                    s.settings.desktop_fps_cap
                };
                let cap_us = if morphing {
                    cap.frame_duration_us().map(|u| u.min(11_111))
                } else {
                    cap.frame_duration_us()
                };
                (
                    s.visible,
                    s.fs_hidden,
                    s.idle_settled,
                    cap_us,
                    needs_poll || fs_fast,
                )
            })
            .unwrap_or((false, false, true, Some(33_333), false));

            if !is_vis && !poll_hk_fast && !settings_open {
                WaitMessage();
                next_frame_at = Instant::now();
            } else if settings_open && (!is_vis || is_fs_hidden || is_idle) {
                // Keep Settings animations, hover, and live audio meter responsive at ~60 Hz even when the visualizer is hidden or idle.
                sleep_until_msg(Duration::from_millis(16));
                next_frame_at = Instant::now();
            } else if poll_hk_fast && (is_fs_hidden || !is_vis) {
                sleep_until_msg(Duration::from_millis(35));
                next_frame_at = Instant::now();
            } else if is_vis && is_fs_hidden {
                sleep_until_msg(Duration::from_millis(250));
                next_frame_at = Instant::now();
            } else if is_idle {
                let wait_ms = if poll_hk_fast { 35 } else { 100 };
                sleep_until_msg(Duration::from_millis(wait_ms));
                next_frame_at = Instant::now();
            } else if let Some(cap_us) = active_cap_us {
                let now_after = Instant::now();
                let step = Duration::from_micros(cap_us);
                if frame_due {
                    next_frame_at = if now_after.saturating_duration_since(next_frame_at) > step * 2
                    {
                        now_after + step
                    } else {
                        next_frame_at + step
                    };
                } else if next_frame_at > now_after + step {
                    next_frame_at = now_after + step;
                }
                let mut rem = next_frame_at.saturating_duration_since(now_after);
                if poll_hk_fast || settings_open {
                    rem = rem.min(Duration::from_millis(if settings_open { 16 } else { 20 }));
                }
                if rem >= Duration::from_micros(300) {
                    sleep_until_msg(rem);
                }
            } else {
                let _ = DwmFlush();
                next_frame_at = Instant::now();
            }
        }
        if !wait_timer.is_null() {
            CloseHandle(wait_timer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_rect_coverage_check() {
        assert!(rect_covers_monitor((0, 0, 1920, 1080), (0, 0, 1920, 1080)));
        assert!(rect_covers_monitor((-1, -1, 1921, 1081), (0, 0, 1920, 1080)));
        assert!(rect_covers_monitor((3, 2, 1917, 1078), (0, 0, 1920, 1080)));
        assert!(!rect_covers_monitor((100, 100, 1500, 900), (0, 0, 1920, 1080)));
        assert!(!rect_covers_monitor((0, 0, 1920, 1040), (0, 0, 1920, 1080)));
    }

    #[test]
    fn clamp_card_to_bounds_handles_resolution_shrink() {
        let mon_small = RECT { left: 0, top: 0, right: 1280, bottom: 1024 };
        assert_eq!(clamp_card_to_bounds(993, 248, 512, 311, mon_small), (768, 248));
        assert_eq!(clamp_card_to_bounds(-20, 900, 512, 311, mon_small), (0, 713));
        let mon_full = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(clamp_card_to_bounds(993, 248, 512, 311, mon_full), (993, 248));
    }

    #[test]
    fn effective_topmost_truth_table() {
        // Desktop follows `topmost` strictly.
        assert!(effective_topmost(true, false, false));
        assert!(effective_topmost(true, true, false));
        assert!(!effective_topmost(false, false, false));
        assert!(!effective_topmost(false, true, false));
        // Fullscreen follows `show_in_fullscreen` strictly, even when desktop `topmost` is false.
        assert!(effective_topmost(false, true, true));
        assert!(effective_topmost(true, true, true));
        assert!(!effective_topmost(true, false, true));
        assert!(!effective_topmost(false, false, true));
    }

    #[test]
    fn sanitize_card_geom_rejects_stretched_edge_aura() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let stretched = sanitize_card_geom(Some((0, 964, 1920, 68)), work, 1920, 96, (660, 250));
        assert_eq!(stretched.2, 660);
        assert_eq!(stretched.3, 250);
        let stretched_subs = sanitize_card_geom(Some((0, 836, 1920, 196)), work, 1920, 96, (660, 250));
        assert_eq!(stretched_subs.2, 660);
        assert_eq!(stretched_subs.3, 250);
        let valid = sanitize_card_geom(Some((120, 240, 540, 220)), work, 1920, 96, (660, 250));
        assert_eq!(valid, (120, 240, 540, 220));
        let offscreen = sanitize_card_geom(Some((2500, 1500, 500, 200)), work, 1920, 96, (660, 250));
        assert!(offscreen.0 + offscreen.2 <= work.right);
        assert!(offscreen.1 + offscreen.3 <= work.bottom);
    }

    #[test]
    fn edge_aura_subtitle_stage_never_captures_hover_or_wheel() {
        for dpi in [96, 120, 144] {
            let h_no_sub = edge_aura_total_height(30, false, dpi);
            let h_sub = edge_aura_total_height(30, true, dpi);
            assert!(h_sub > h_no_sub + scale(80, dpi));

            let hit_unhovered = edge_aura_hit_top_y(h_sub, 0.0, 30, dpi);
            let hit_hovered = edge_aura_hit_top_y(h_sub, 1.0, 30, dpi);
            // Subtitle area (upper half of window) is strictly above hit_top in both states
            assert!(hit_unhovered > h_sub - scale(40, dpi));
            assert!(hit_hovered > h_sub - (edge_aura_ribbon_max_h(dpi) + scale(12, dpi)));
            assert!(hit_hovered < hit_unhovered);
            assert!(scale(40, dpi) < hit_hovered);
        }
    }

    #[test]
    fn edge_aura_click_through_stays_enabled_over_empty_ribbon() {
        assert!(edge_aura_wants_click_through(true, false, HoverButton::None, false));
        assert!(!edge_aura_wants_click_through(true, false, HoverButton::MediaPlay, false));
        assert!(!edge_aura_wants_click_through(true, false, HoverButton::VolumeMute, false));
        assert!(!edge_aura_wants_click_through(true, false, HoverButton::EdgeGear, false));
        assert!(!edge_aura_wants_click_through(true, false, HoverButton::None, true));
        assert!(!edge_aura_wants_click_through(true, true, HoverButton::None, false));
        assert!(!edge_aura_wants_click_through(false, false, HoverButton::None, false));

        assert!(edge_aura_wants_raw_wheel(true, true, true, true, false));
        assert!(!edge_aura_wants_raw_wheel(true, false, true, true, false));
        assert!(!edge_aura_wants_raw_wheel(true, true, false, true, false));
        assert!(!edge_aura_wants_raw_wheel(true, true, true, false, false));
        assert!(!edge_aura_wants_raw_wheel(true, true, true, true, true));
        assert!(!edge_aura_wants_raw_wheel(false, true, true, true, false));
    }

    #[test]
    fn monitor_selection_dpi_rescale_and_bridge_status() {
        let m0 = (
            RECT { left: 0, top: 0, right: 1920, bottom: 1032 },
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
        );
        let m1 = (
            RECT { left: 1920, top: 0, right: 4480, bottom: 1392 },
            RECT { left: 1920, top: 0, right: 4480, bottom: 1440 },
        );
        let mons = [m0, m1];
        assert_eq!(resolve_edge_monitor(&mons, None, m0).1.right, 1920);
        assert_eq!(resolve_edge_monitor(&mons, Some(1), m0).1.right, 4480);
        assert_eq!(resolve_edge_monitor(&mons, Some(9), m0).1.right, 1920);

        assert_eq!(rescale_dpi_size(660, 96, 144, 280), 990);
        assert_eq!(rescale_dpi_size(990, 144, 96, 280), 660);
        assert_eq!(rescale_dpi_size(100, 96, 96, 280), 280);

        assert_eq!(
            format_bridge_status(0, None, false),
            "Мост браузера: ожидание (порт 47321)"
        );
        assert_eq!(
            format_bridge_status(2, Some("Twitch"), true),
            "Мост браузера: Twitch (играет, 2 вкл.)"
        );
        assert_eq!(
            format_bridge_status(1, Some("YouTube"), false),
            "Мост браузера: YouTube (1 вкл.)"
        );
    }
}
