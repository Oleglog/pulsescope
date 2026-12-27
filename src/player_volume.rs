use crate::bridge::is_browser_app;
use crate::media::{is_music_player, process_friendly_app};
use crate::volume::clamp_volume;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::VARIANT;
use windows::Win32::Foundation::HWND as WinHWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationInvokePattern, IUIAutomationRangeValuePattern, IUIAutomationTogglePattern,
    ToggleState_On, TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId,
    UIA_InvokePatternId, UIA_RangeValuePatternId, UIA_SliderControlTypeId, UIA_TogglePatternId,
};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow,
    GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    PostMessageW, SendMessageTimeoutW, SetForegroundWindow, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_BOTTOM, LWA_ALPHA,
    SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWMINNOACTIVE,
    SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WM_GETOBJECT, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_USER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};

static MINIMIZE_TEMP_RESTORE: AtomicBool = AtomicBool::new(true);

pub fn set_minimize_temp_restore(enabled: bool) {
    MINIMIZE_TEMP_RESTORE.store(enabled, Ordering::Release);
}

const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;

const OBJID_CLIENT: isize = -4;
const MK_LBUTTON: usize = 0x0001;

// Verified AIMP Remote Access API constants (apiRemote.h, AIMP 2/3/4/5+)
const AIMP_REMOTE_CLASS: &str = "AIMP2_RemoteInfo";
const WM_AIMP_PROPERTY: u32 = WM_USER + 0x77;
const AIMP_RA_PROPVALUE_GET: usize = 0;
const AIMP_RA_PROPVALUE_SET: usize = 1;
const AIMP_RA_PROPERTY_VOLUME: usize = 0x50;
const AIMP_RA_PROPERTY_MUTE: usize = 0x60;

// Verified Daum PotPlayer Remote Control API constants (WM_USER)
const POTPLAYER_CLASSES: [&str; 2] = ["PotPlayer64", "PotPlayer"];
const POT_GET_VOLUME: usize = 0x5000;
const POT_SET_VOLUME: usize = 0x5001;

// Verified Winamp IPC constants (wa_ipc.h; also supported by players exposing Winamp v1.x)
const WINAMP_CLASS: &str = "Winamp v1.x";
const WINAMP_IPC_SETVOLUME: isize = 122;
const WINAMP_GET_VOLUME_QUERY: usize = (-666isize) as usize;

const UIA_CACHE_TTL: Duration = Duration::from_secs(120);
const UIA_MISS_COOLDOWN: Duration = Duration::from_millis(2_000);
const UIA_STALE_COOLDOWN: Duration = Duration::from_millis(400);
const RANGE_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
const RESTORE_CLICK_COOLDOWN: Duration = Duration::from_secs(5);
const WAKE_COOLDOWN: Duration = Duration::from_secs(30);
const ZERO_DEBOUNCE_NEEDED: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectSource {
    Api,
    Ui,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirectState {
    pub level: f32,
    pub muted: bool,
    pub source: DirectSource,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DirectOutcome {
    Value(DirectState),
    /// Direct-only player temporarily transitioning (e.g. fullscreen lyrics toggle 'F').
    /// Never fall back to Windows Mixer or Master; preserve last known player state.
    Pending { last: Option<DirectState> },
    /// Minimized player dropped background click input (custom React/Radix slider).
    /// Never fall back to Windows Mixer or Master; inform the user honestly.
    MinimizedBlocked { last: Option<DirectState> },
    /// Not a direct-only player (browser handled by bridge or generic app/game).
    Unsupported,
}

struct CachedUiaTarget {
    hwnd: HWND,
    pid: u32,
    app_name: String,
    slider: IUIAutomationElement,
    range: IUIAutomationRangeValuePattern,
    mute_btn: Option<IUIAutomationElement>,
    min: f64,
    max: f64,
    cached_at: Instant,
}

pub struct DirectVolumeDriver {
    uia: Option<IUIAutomation>,
    slider_cond: Option<IUIAutomationCondition>,
    button_cond: Option<IUIAutomationCondition>,
    cached: Option<CachedUiaTarget>,
    range_works_ok: HashMap<String, bool>,
    range_fail_until: HashMap<String, Instant>,
    click_confirmed: HashMap<String, bool>,
    minimized_click_blocked: HashMap<String, bool>,
    restore_click_fail_until: HashMap<String, Instant>,
    last_known: HashMap<String, DirectState>,
    pending_zero_streak: HashMap<String, u8>,
    last_wake: HashMap<isize, Instant>,
    last_miss: Option<(String, Instant)>,
    last_nonzero: HashMap<isize, f32>,
}

impl DirectVolumeDriver {
    pub fn new() -> Self {
        Self {
            uia: None,
            slider_cond: None,
            button_cond: None,
            cached: None,
            range_works_ok: HashMap::new(),
            range_fail_until: HashMap::new(),
            click_confirmed: HashMap::new(),
            minimized_click_blocked: HashMap::new(),
            restore_click_fail_until: HashMap::new(),
            last_known: HashMap::new(),
            pending_zero_streak: HashMap::new(),
            last_wake: HashMap::new(),
            last_miss: None,
            last_nonzero: HashMap::new(),
        }
    }

    pub fn on_target_changed(&mut self, app_name: &str) {
        if let Some(ref c) = self.cached {
            if !c.app_name.eq_ignore_ascii_case(app_name) {
                self.cached = None;
            }
        }
        if let Some((ref missed_app, _)) = self.last_miss {
            if !missed_app.eq_ignore_ascii_case(app_name) {
                self.last_miss = None;
            }
        }
        let app_key = app_name.trim().to_ascii_lowercase();
        self.pending_zero_streak.remove(&app_key);
    }

    pub fn wants_fast_recheck(&self, app_name: &str) -> bool {
        let app_key = app_name.trim().to_ascii_lowercase();
        self.pending_zero_streak
            .get(&app_key)
            .is_some_and(|&s| s > 0)
    }

    pub fn needs_minimized_restore_click(&self, app_name: &str) -> bool {
        let app_key = app_name.trim().to_ascii_lowercase();
        if self.range_works_ok.get(&app_key).copied().unwrap_or(false) {
            return false;
        }
        if !self
            .minimized_click_blocked
            .get(&app_key)
            .copied()
            .unwrap_or(false)
        {
            return false;
        }
        self.cached.as_ref().is_some_and(|c| {
            c.app_name.eq_ignore_ascii_case(app_name)
                && unsafe { IsWindow(c.hwnd) != 0 && IsIconic(c.hwnd) != 0 && IsWindowVisible(c.hwnd) != 0 }
        })
    }

    pub fn read(&mut self, target_pid: Option<u32>, app_name: &str) -> DirectOutcome {
        if app_name.is_empty() || is_browser_app(app_name) {
            return DirectOutcome::Unsupported;
        }
        if let Some(st) = self.read_native_api(app_name) {
            let app_key = app_name.trim().to_ascii_lowercase();
            self.last_known.insert(app_key.clone(), st);
            self.pending_zero_streak.remove(&app_key);
            return DirectOutcome::Value(st);
        }
        if !is_uia_eligible_app(app_name) {
            if is_direct_only_player(app_name) {
                let app_key = app_name.trim().to_ascii_lowercase();
                return DirectOutcome::Pending {
                    last: self.last_known.get(&app_key).copied(),
                };
            }
            return DirectOutcome::Unsupported;
        }
        self.read_uia(target_pid, app_name)
    }

    pub fn set_level(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
        level: f32,
    ) -> DirectOutcome {
        if app_name.is_empty() || is_browser_app(app_name) {
            return DirectOutcome::Unsupported;
        }
        let c = clamp_volume(level);
        if let Some(st) = self.set_native_api(app_name, c) {
            let app_key = app_name.trim().to_ascii_lowercase();
            self.last_known.insert(app_key.clone(), st);
            self.pending_zero_streak.remove(&app_key);
            return DirectOutcome::Value(st);
        }
        if !is_uia_eligible_app(app_name) {
            if is_direct_only_player(app_name) {
                let app_key = app_name.trim().to_ascii_lowercase();
                return DirectOutcome::Pending {
                    last: self.last_known.get(&app_key).copied(),
                };
            }
            return DirectOutcome::Unsupported;
        }
        self.set_uia_level(target_pid, app_name, c)
    }

    pub fn toggle_mute(&mut self, target_pid: Option<u32>, app_name: &str) -> DirectOutcome {
        if app_name.is_empty() || is_browser_app(app_name) {
            return DirectOutcome::Unsupported;
        }
        if let Some(st) = self.toggle_mute_native_api(app_name) {
            let app_key = app_name.trim().to_ascii_lowercase();
            self.last_known.insert(app_key.clone(), st);
            self.pending_zero_streak.remove(&app_key);
            return DirectOutcome::Value(st);
        }
        if !is_uia_eligible_app(app_name) {
            if is_direct_only_player(app_name) {
                let app_key = app_name.trim().to_ascii_lowercase();
                return DirectOutcome::Pending {
                    last: self.last_known.get(&app_key).copied(),
                };
            }
            return DirectOutcome::Unsupported;
        }
        self.toggle_mute_uia(target_pid, app_name)
    }

    fn read_native_api(&mut self, app_name: &str) -> Option<DirectState> {
        if app_name.eq_ignore_ascii_case("aimp") {
            let hwnd = find_window_class(AIMP_REMOTE_CLASS)?;
            let vol = send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_VOLUME | AIMP_RA_PROPVALUE_GET,
                0,
            )?;
            let mute = send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_MUTE | AIMP_RA_PROPVALUE_GET,
                0,
            )?;
            let level = clamp_volume((vol.clamp(0, 100) as f32) / 100.0);
            if level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, level);
            }
            return Some(DirectState {
                level,
                muted: mute != 0 || level <= 0.001,
                source: DirectSource::Api,
            });
        }
        if app_name.to_ascii_lowercase().contains("potplayer") {
            let hwnd = find_potplayer_window()?;
            let vol = send_msg_timeout(hwnd, WM_USER, POT_GET_VOLUME, 0)?;
            let level = clamp_volume((vol.clamp(0, 100) as f32) / 100.0);
            if level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, level);
            }
            return Some(DirectState {
                level,
                muted: level <= 0.001,
                source: DirectSource::Api,
            });
        }
        if is_winamp_ipc_candidate(app_name) {
            let hwnd = find_window_class(WINAMP_CLASS)?;
            let raw = send_msg_timeout(hwnd, WM_USER, WINAMP_GET_VOLUME_QUERY, WINAMP_IPC_SETVOLUME)?;
            if !(0..=255).contains(&raw) {
                return None;
            }
            let level = winamp_byte_to_norm(raw);
            if level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, level);
            }
            return Some(DirectState {
                level,
                muted: level <= 0.001,
                source: DirectSource::Api,
            });
        }
        None
    }

    fn set_native_api(&mut self, app_name: &str, level: f32) -> Option<DirectState> {
        let pct = (clamp_volume(level) * 100.0).round() as isize;
        if app_name.eq_ignore_ascii_case("aimp") {
            let hwnd = find_window_class(AIMP_REMOTE_CLASS)?;
            send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_VOLUME | AIMP_RA_PROPVALUE_SET,
                pct,
            )?;
            let should_mute = level <= 0.001;
            send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_MUTE | AIMP_RA_PROPVALUE_SET,
                if should_mute { 1 } else { 0 },
            )?;
            if level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, level);
            }
            return Some(DirectState {
                level,
                muted: should_mute,
                source: DirectSource::Api,
            });
        }
        if app_name.to_ascii_lowercase().contains("potplayer") {
            let hwnd = find_potplayer_window()?;
            send_msg_timeout(hwnd, WM_USER, POT_SET_VOLUME, pct)?;
            if level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, level);
            }
            return Some(DirectState {
                level,
                muted: level <= 0.001,
                source: DirectSource::Api,
            });
        }
        if is_winamp_ipc_candidate(app_name) {
            let hwnd = find_window_class(WINAMP_CLASS)?;
            let wb = norm_to_winamp_byte(level);
            send_msg_timeout(hwnd, WM_USER, wb, WINAMP_IPC_SETVOLUME)?;
            if level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, level);
            }
            return Some(DirectState {
                level,
                muted: level <= 0.001,
                source: DirectSource::Api,
            });
        }
        None
    }

    fn toggle_mute_native_api(&mut self, app_name: &str) -> Option<DirectState> {
        if app_name.eq_ignore_ascii_case("aimp") {
            let hwnd = find_window_class(AIMP_REMOTE_CLASS)?;
            let cur_mute = send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_MUTE | AIMP_RA_PROPVALUE_GET,
                0,
            )?;
            let next_mute = cur_mute == 0;
            send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_MUTE | AIMP_RA_PROPVALUE_SET,
                if next_mute { 1 } else { 0 },
            )?;
            let vol = send_msg_timeout(
                hwnd,
                WM_AIMP_PROPERTY,
                AIMP_RA_PROPERTY_VOLUME | AIMP_RA_PROPVALUE_GET,
                0,
            )
            .unwrap_or(50);
            return Some(DirectState {
                level: clamp_volume((vol.clamp(0, 100) as f32) / 100.0),
                muted: next_mute,
                source: DirectSource::Api,
            });
        }
        if app_name.to_ascii_lowercase().contains("potplayer") {
            let hwnd = find_potplayer_window()?;
            let cur = send_msg_timeout(hwnd, WM_USER, POT_GET_VOLUME, 0)?;
            if cur > 0 {
                self.last_nonzero
                    .insert(hwnd as isize, (cur.clamp(0, 100) as f32) / 100.0);
                send_msg_timeout(hwnd, WM_USER, POT_SET_VOLUME, 0)?;
                return Some(DirectState {
                    level: 0.0,
                    muted: true,
                    source: DirectSource::Api,
                });
            }
            let restore = self
                .last_nonzero
                .get(&(hwnd as isize))
                .copied()
                .unwrap_or(0.5);
            let pct = (clamp_volume(restore) * 100.0).round() as isize;
            send_msg_timeout(hwnd, WM_USER, POT_SET_VOLUME, pct)?;
            return Some(DirectState {
                level: clamp_volume(restore),
                muted: false,
                source: DirectSource::Api,
            });
        }
        if is_winamp_ipc_candidate(app_name) {
            let hwnd = find_window_class(WINAMP_CLASS)?;
            let raw = send_msg_timeout(hwnd, WM_USER, WINAMP_GET_VOLUME_QUERY, WINAMP_IPC_SETVOLUME)?;
            if !(0..=255).contains(&raw) {
                return None;
            }
            if raw > 0 {
                self.last_nonzero
                    .insert(hwnd as isize, winamp_byte_to_norm(raw));
                send_msg_timeout(hwnd, WM_USER, 0, WINAMP_IPC_SETVOLUME)?;
                return Some(DirectState {
                    level: 0.0,
                    muted: true,
                    source: DirectSource::Api,
                });
            }
            let restore = self
                .last_nonzero
                .get(&(hwnd as isize))
                .copied()
                .unwrap_or(0.5);
            send_msg_timeout(
                hwnd,
                WM_USER,
                norm_to_winamp_byte(restore),
                WINAMP_IPC_SETVOLUME,
            )?;
            return Some(DirectState {
                level: clamp_volume(restore),
                muted: false,
                source: DirectSource::Api,
            });
        }
        None
    }

    fn ensure_uia(&mut self) -> Option<(IUIAutomation, IUIAutomationCondition, IUIAutomationCondition)> {
        if let (Some(ref uia), Some(ref sc), Some(ref bc)) =
            (&self.uia, &self.slider_cond, &self.button_cond)
        {
            return Some((uia.clone(), sc.clone(), bc.clone()));
        }
        let created: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()? };
        let slider_var = VARIANT::from(UIA_SliderControlTypeId.0);
        let button_var = VARIANT::from(UIA_ButtonControlTypeId.0);
        let sc = unsafe {
            created
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &slider_var)
                .ok()?
        };
        let bc = unsafe {
            created
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &button_var)
                .ok()?
        };
        self.uia = Some(created.clone());
        self.slider_cond = Some(sc.clone());
        self.button_cond = Some(bc.clone());
        Some((created, sc, bc))
    }

    fn ensure_target(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
        force_now: bool,
    ) -> Option<&mut CachedUiaTarget> {
        let cache_valid = self.cached.as_ref().is_some_and(|c| {
            c.app_name.eq_ignore_ascii_case(app_name)
                && c.cached_at.elapsed() < UIA_CACHE_TTL
                && target_pid.is_none_or(|p| p == 0 || p == c.pid)
                && unsafe { IsWindow(c.hwnd) != 0 }
        });
        if cache_valid {
            return self.cached.as_mut();
        }
        self.cached = None;

        if !force_now {
            if let Some((ref missed_app, at)) = self.last_miss {
                if missed_app.eq_ignore_ascii_case(app_name) && at.elapsed() < UIA_MISS_COOLDOWN {
                    return None;
                }
            }
        }

        let (hwnd, pid) = find_player_window(target_pid, app_name)?;
        let (uia, slider_cond, button_cond) = self.ensure_uia()?;
        let discovered = discover_uia_controls(
            &uia,
            &slider_cond,
            &button_cond,
            hwnd,
            pid,
            app_name,
            &mut self.last_wake,
        );
        match discovered {
            Some(target) => {
                self.last_miss = None;
                self.cached = Some(target);
                self.cached.as_mut()
            }
            None => {
                self.last_miss = Some((app_name.to_string(), Instant::now()));
                None
            }
        }
    }

    fn read_uia(&mut self, target_pid: Option<u32>, app_name: &str) -> DirectOutcome {
        let app_key = app_name.trim().to_ascii_lowercase();
        let last = self.last_known.get(&app_key).copied();
        let Some((hwnd, iconic_or_hidden, read_res)) = self
            .ensure_target(target_pid, app_name, false)
            .map(|target| {
                let ih = is_hwnd_iconic_or_hidden(target.hwnd);
                (target.hwnd, ih, read_cached_state(target, ih))
            })
        else {
            return DirectOutcome::Pending { last };
        };
        if !iconic_or_hidden {
            self.minimized_click_blocked.remove(&app_key);
        }
        let Some((lvl, muted)) = read_res else {
            // Delay re-scan slightly so fullscreen/page transitions (e.g. Liner 'F') never stutter
            self.cached = None;
            self.last_miss = Some((
                app_name.to_string(),
                Instant::now()
                    .checked_sub(UIA_MISS_COOLDOWN.saturating_sub(UIA_STALE_COOLDOWN))
                    .unwrap_or_else(Instant::now),
            ));
            return DirectOutcome::Pending { last };
        };
        let next = DirectState {
            level: lvl,
            muted,
            source: DirectSource::Ui,
        };
        let prev_streak = self.pending_zero_streak.get(&app_key).copied().unwrap_or(0);
        let (hold, next_streak) = should_debounce_zero_drop(last, next, prev_streak);
        if next_streak > 0 {
            self.pending_zero_streak.insert(app_key.clone(), next_streak);
        } else {
            self.pending_zero_streak.remove(&app_key);
        }
        if hold {
            return DirectOutcome::Pending { last };
        }
        if lvl > 0.01 {
            self.last_nonzero.insert(hwnd as isize, lvl);
        }
        self.last_known.insert(app_key, next);
        DirectOutcome::Value(next)
    }

    fn set_uia_level(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
        level: f32,
    ) -> DirectOutcome {
        let frac = clamp_volume(level);
        let app_key = app_name.trim().to_ascii_lowercase();
        let last = self.last_known.get(&app_key).copied();
        let mut saw_minimized_block = false;
        for attempt in 0..2 {
            let force_now = attempt == 0;
            let Some((hwnd, min_v, max_v, range, slider)) = self
                .ensure_target(target_pid, app_name, force_now)
                .map(|target| {
                    (
                        target.hwnd,
                        target.min,
                        target.max,
                        target.range.clone(),
                        target.slider.clone(),
                    )
                })
            else {
                break;
            };
            let iconic_or_hidden = is_hwnd_iconic_or_hidden(hwnd);
            if !iconic_or_hidden {
                self.minimized_click_blocked.remove(&app_key);
            }
            let range_ok = self.range_works_ok.get(&app_key).copied().unwrap_or(false);
            let click_confirmed_app = self
                .click_confirmed
                .get(&app_key)
                .copied()
                .unwrap_or(false);
            let skip_range = !range_ok
                && (click_confirmed_app
                    || self
                        .range_fail_until
                        .get(&app_key)
                        .is_some_and(|t| t.elapsed() < RANGE_RETRY_COOLDOWN));
            let before = if skip_range {
                None
            } else {
                read_range_norm(&range, min_v, max_v)
            };

            let target_val = min_v + (max_v - min_v) * (frac as f64);
            let mut applied_via_range = false;
            if !skip_range {
                let ok = unsafe { range.SetValue(target_val).is_ok() };
                if ok {
                    if range_ok {
                        applied_via_range = true;
                    } else {
                        // Poll up to 180 ms so throttled unfocused/minimized Chromium can process SetValue
                        for _ in 0..6 {
                            thread::sleep(Duration::from_millis(30));
                            if let Some(after) = read_range_norm(&range, min_v, max_v) {
                                let moved = before.is_some_and(|b| (after - b).abs() >= 0.005);
                                let close = (after - frac).abs() <= 0.04;
                                if (moved && close) || (before.is_none() && close) {
                                    applied_via_range = true;
                                    self.range_works_ok.insert(app_key.clone(), true);
                                    self.range_fail_until.remove(&app_key);
                                    break;
                                }
                                if before.is_some_and(|b| (frac - b).abs() < 0.015) && close {
                                    applied_via_range = true;
                                    break;
                                }
                            }
                        }
                        if !applied_via_range
                            && before.is_some_and(|b| (frac - b).abs() >= 0.02)
                        {
                            // Temporarily skip SetValue for custom React/Radix sliders; retry later
                            self.range_fail_until.insert(app_key.clone(), Instant::now());
                        }
                    }
                } else {
                    self.cached = None;
                    if attempt == 0 {
                        continue;
                    }
                    self.range_fail_until.insert(app_key.clone(), Instant::now());
                }
            }

            let mut final_level = frac;
            if !applied_via_range {
                let taskbar_minimized =
                    unsafe { IsIconic(hwnd) != 0 && IsWindowVisible(hwnd) != 0 };
                let known_blocked = self
                    .minimized_click_blocked
                    .get(&app_key)
                    .copied()
                    .unwrap_or(false);
                if iconic_or_hidden && known_blocked {
                    if taskbar_minimized && MINIMIZE_TEMP_RESTORE.load(Ordering::Acquire) {
                        let cooling = self
                            .restore_click_fail_until
                            .get(&app_key)
                            .is_some_and(|t| t.elapsed() < RESTORE_CLICK_COOLDOWN);
                        if !cooling {
                            if let Some(after) = set_minimized_direct_click(
                                hwnd, &slider, &range, min_v, max_v, frac,
                            ) {
                                final_level = after;
                                self.restore_click_fail_until.remove(&app_key);
                            } else {
                                self.restore_click_fail_until
                                    .insert(app_key.clone(), Instant::now());
                                return DirectOutcome::MinimizedBlocked { last };
                            }
                        } else {
                            return DirectOutcome::MinimizedBlocked { last };
                        }
                    } else {
                        return DirectOutcome::MinimizedBlocked { last };
                    }
                } else {
                    let click_before = read_range_norm(&range, min_v, max_v);
                    if !click_slider_background(hwnd, &slider, frac) {
                        self.cached = None;
                        if iconic_or_hidden {
                            saw_minimized_block = true;
                        }
                        if attempt == 0 {
                            continue;
                        }
                        break;
                    }
                    let click_ok = !iconic_or_hidden
                        && self.click_confirmed.get(&app_key).copied().unwrap_or(false);
                    if !click_ok {
                        // Verify that background PostMessage actually moved the slider (minimized Chromium drops clicks)
                        let mut verified = false;
                        let already_close =
                            click_before.is_some_and(|b| (frac - b).abs() < 0.015);
                        if already_close {
                            verified = true;
                        } else {
                            for _ in 0..5 {
                                thread::sleep(Duration::from_millis(30));
                                if let Some(after) = read_range_norm(&range, min_v, max_v) {
                                    let moved =
                                        click_before.is_none_or(|b| (after - b).abs() >= 0.005);
                                    if moved {
                                        final_level = after;
                                        verified = true;
                                        break;
                                    }
                                }
                            }
                        }
                        if !verified {
                            if iconic_or_hidden {
                                self.minimized_click_blocked.insert(app_key.clone(), true);
                                if taskbar_minimized
                                    && MINIMIZE_TEMP_RESTORE.load(Ordering::Acquire)
                                {
                                    if let Some(after) = set_minimized_direct_click(
                                        hwnd, &slider, &range, min_v, max_v, frac,
                                    ) {
                                        final_level = after;
                                        self.restore_click_fail_until.remove(&app_key);
                                    } else {
                                        self.restore_click_fail_until
                                            .insert(app_key.clone(), Instant::now());
                                        return DirectOutcome::MinimizedBlocked { last };
                                    }
                                } else {
                                    return DirectOutcome::MinimizedBlocked { last };
                                }
                            } else {
                                self.cached = None;
                                if attempt == 0 {
                                    continue;
                                }
                                break;
                            }
                        } else if !iconic_or_hidden && !already_close {
                            self.click_confirmed.insert(app_key.clone(), true);
                        }
                    }
                }
            }

            if final_level > 0.01 {
                self.last_nonzero.insert(hwnd as isize, final_level);
            }
            let st = DirectState {
                level: final_level,
                muted: final_level <= 0.001,
                source: DirectSource::Ui,
            };
            self.last_known.insert(app_key.clone(), st);
            self.pending_zero_streak.remove(&app_key);
            return DirectOutcome::Value(st);
        }
        if saw_minimized_block {
            DirectOutcome::MinimizedBlocked { last }
        } else {
            DirectOutcome::Pending { last }
        }
    }

    fn toggle_mute_uia(&mut self, target_pid: Option<u32>, app_name: &str) -> DirectOutcome {
        let app_key = app_name.trim().to_ascii_lowercase();
        let last = self.last_known.get(&app_key).copied();
        let Some((hwnd, cur_lvl, cur_muted, mute_btn_opt, iconic_or_hidden)) = self
            .ensure_target(target_pid, app_name, true)
            .and_then(|target| {
                let ih = is_hwnd_iconic_or_hidden(target.hwnd);
                let (lvl, muted) = read_cached_state(target, ih)?;
                Some((target.hwnd, lvl, muted, target.mute_btn.clone(), ih))
            })
        else {
            return DirectOutcome::Pending { last };
        };

        if let Some(btn) = mute_btn_opt {
            if let Ok(inv) =
                unsafe { btn.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
            {
                if unsafe { inv.Invoke().is_ok() } {
                    thread::sleep(Duration::from_millis(60));
                    let next = self
                        .cached
                        .as_ref()
                        .and_then(|t| read_cached_state(t, iconic_or_hidden))
                        .unwrap_or((cur_lvl, !cur_muted));
                    let st = DirectState {
                        level: next.0,
                        muted: next.1,
                        source: DirectSource::Ui,
                    };
                    self.last_known.insert(app_key.clone(), st);
                    self.pending_zero_streak.remove(&app_key);
                    return DirectOutcome::Value(st);
                }
            }
        }

        // Fallback when player exposes a Volume slider without an invokable Mute button
        if cur_lvl > 0.01 && !cur_muted {
            self.last_nonzero.insert(hwnd as isize, cur_lvl);
            self.set_uia_level(target_pid, app_name, 0.0)
        } else {
            let restore = self
                .last_nonzero
                .get(&(hwnd as isize))
                .copied()
                .unwrap_or(0.5);
            self.set_uia_level(target_pid, app_name, restore)
        }
    }
}

pub fn is_winamp_ipc_candidate(app_name: &str) -> bool {
    matches!(
        app_name.trim().to_ascii_lowercase().as_str(),
        "winamp" | "musicbee" | "foobar2000"
    )
}

pub fn winamp_byte_to_norm(raw: isize) -> f32 {
    clamp_volume((raw.clamp(0, 255) as f32) / 255.0)
}

pub fn norm_to_winamp_byte(level: f32) -> usize {
    (clamp_volume(level) * 255.0).round().clamp(0.0, 255.0) as usize
}

pub fn is_uia_eligible_app(app_name: &str) -> bool {
    let low = app_name.trim().to_ascii_lowercase();
    if low.is_empty() || is_browser_app(&low) {
        return false;
    }
    is_music_player(app_name)
        || matches!(low.as_str(), "youtube music" | "pear desktop" | "vlc")
}

pub fn is_volume_slider_label(name: &str, automation_id: &str) -> bool {
    let combined = format!("{} {}", name.to_lowercase(), automation_id.to_lowercase());
    let has_vol_token = automation_id
        .split(|c: char| !c.is_alphanumeric())
        .chain(name.split(|c: char| !c.is_alphanumeric()))
        .any(|tok| {
            let low = tok.to_ascii_lowercase();
            low == "vol" || (low.starts_with("vol") && tok.chars().nth(3).is_some_and(|c| c.is_uppercase() || c.is_ascii_digit()))
        });
    let has_vol = combined.contains("volume")
        || combined.contains("громк")
        || combined.contains("звук")
        || has_vol_token;
    let excluded = combined.contains("seek")
        || combined.contains("progress")
        || combined.contains("перемот")
        || combined.contains("позиц")
        || combined.contains("timeline")
        || combined.contains("mic")
        || combined.contains("микроф");
    has_vol && !excluded
}

pub fn is_mute_button_label(name: &str, automation_id: &str) -> bool {
    let combined = format!("{} {}", name.to_lowercase(), automation_id.to_lowercase());
    let has_mute = combined.contains("mute")
        || combined.contains("unmute")
        || combined.contains("выключить звук")
        || combined.contains("включить звук")
        || combined.contains("вернуть звук")
        || combined.contains("без звука")
        || combined.contains("отключить звук")
        || combined.contains("звук выключ");
    let excluded = combined.contains("mic")
        || combined.contains("микроф")
        || combined.contains("настрой")
        || combined.contains("setting")
        || combined.contains("эквал")
        || combined.contains("equalizer")
        || combined.contains("device")
        || combined.contains("устройств");
    has_mute && !excluded
}

pub fn is_unmute_label(name: &str) -> bool {
    let low = name.to_lowercase();
    if low.contains("unmuted") {
        return false;
    }
    low.contains("unmute")
        || low.contains("включить звук")
        || low.contains("вернуть звук")
        || low.contains("звук выключ")
        || low.contains("muted")
}

pub fn is_direct_only_player(app_name: &str) -> bool {
    let low = app_name.trim().to_ascii_lowercase();
    if low.is_empty() || is_browser_app(&low) {
        return false;
    }
    is_uia_eligible_app(app_name)
        || low == "aimp"
        || low.contains("potplayer")
        || is_winamp_ipc_candidate(app_name)
}

pub fn minimized_click_target_frac(frac: f32) -> f32 {
    let f = clamp_volume(frac);
    if f <= 0.001 {
        0.005
    } else if f >= 0.999 {
        0.99
    } else {
        f
    }
}

pub fn click_matches_target(want: f32, after: f32) -> bool {
    let w = clamp_volume(want);
    let a = clamp_volume(after);
    if w <= 0.001 {
        a <= 0.03
    } else if w >= 0.999 {
        a >= 0.90
    } else {
        (a - w).abs() <= 0.06
    }
}

/// RAII guard that unconditionally re-minimizes a temporarily un-minimized window
/// and restores its original extended style, layered alpha, and DWM transition setting.
struct TempHiddenRestore {
    hwnd: HWND,
    orig_fg: HWND,
    orig_wp: WINDOWPLACEMENT,
    orig_ex: isize,
    had_layered: bool,
    orig_lwa: Option<(u32, u8, u32)>,
    ex_modified: bool,
    dwm_disabled: bool,
    did_restore: bool,
}

impl Drop for TempHiddenRestore {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.hwnd) == 0 {
                return;
            }
            if self.did_restore && IsIconic(self.hwnd) == 0 {
                let mut restore_wp = self.orig_wp;
                restore_wp.showCmd = SW_SHOWMINNOACTIVE as u32;
                let _ = SetWindowPlacement(self.hwnd, &restore_wp);
                if !self.orig_fg.is_null()
                    && self.orig_fg != self.hwnd
                    && IsWindow(self.orig_fg) != 0
                    && GetForegroundWindow() == self.hwnd
                {
                    let _ = SetForegroundWindow(self.orig_fg);
                }
                thread::sleep(Duration::from_millis(16));
            }
            if self.ex_modified {
                if let Some((key, alpha, flags)) = self.orig_lwa {
                    let _ = SetLayeredWindowAttributes(self.hwnd, key, alpha, flags);
                } else if !self.had_layered {
                    let _ = SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
                }
                let _ = SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, self.orig_ex);
            }
            if self.dwm_disabled {
                let zero: i32 = 0;
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_TRANSITIONS_FORCEDISABLED,
                    (&zero as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }
    }
}

/// Briefly un-minimizes a taskbar-minimized player **completely invisibly** (0% alpha,
/// click-through, no DWM zoom animation, `HWND_BOTTOM`, no focus steal), clicks its OWN
/// internal volume slider at `frac`, verifies the move, and immediately re-minimizes
/// preserving `WINDOWPLACEMENT` (including `WPF_RESTORETOMAXIMIZED`).
/// Never touches Windows Volume Mixer (`ISimpleAudioVolume`).
fn set_minimized_direct_click(
    hwnd: HWND,
    slider: &IUIAutomationElement,
    range: &IUIAutomationRangeValuePattern,
    min_v: f64,
    max_v: f64,
    frac: f32,
) -> Option<f32> {
    unsafe {
        if IsWindow(hwnd) == 0 || IsIconic(hwnd) == 0 || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let mut orig_wp: WINDOWPLACEMENT = std::mem::zeroed();
        orig_wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd, &mut orig_wp) == 0 {
            return None;
        }
        let orig_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let had_layered = (orig_ex & (WS_EX_LAYERED as isize)) != 0;
        let orig_lwa = if had_layered {
            let mut key: u32 = 0;
            let mut alpha: u8 = 255;
            let mut flags: u32 = 0;
            if GetLayeredWindowAttributes(hwnd, &mut key, &mut alpha, &mut flags) != 0 {
                Some((key, alpha, flags))
            } else {
                None
            }
        } else {
            None
        };

        let one: i32 = 1;
        let dwm_disabled = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&one as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        ) == 0;

        let orig_fg = GetForegroundWindow();
        let mut guard = TempHiddenRestore {
            hwnd,
            orig_fg,
            orig_wp,
            orig_ex,
            had_layered,
            orig_lwa,
            ex_modified: false,
            dwm_disabled,
            did_restore: false,
        };

        let hidden_ex = orig_ex
            | (WS_EX_LAYERED as isize)
            | (WS_EX_TRANSPARENT as isize)
            | (WS_EX_NOACTIVATE as isize);
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, hidden_ex);
        guard.ex_modified = true;
        // Abort cleanly instead of ever showing the window if alpha=0 could not be applied
        if SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA) == 0 {
            return None;
        }
        // Let DWM latch alpha=0 before un-minimizing so zero frames ever flash
        thread::sleep(Duration::from_millis(16));

        let target_frac = minimized_click_target_frac(frac);
        guard.did_restore = true;
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(
            hwnd,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        thread::sleep(Duration::from_millis(60));
        let mut landed: Option<f32> = None;
        for attempt in 0..2 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(30));
            }
            if click_slider_background(hwnd, slider, target_frac) {
                for _ in 0..8 {
                    thread::sleep(Duration::from_millis(25));
                    if let Some(after) = read_range_norm(range, min_v, max_v) {
                        if click_matches_target(frac, after) {
                            landed = Some(after);
                            break;
                        }
                    }
                }
            }
            if landed.is_some() {
                break;
            }
        }
        landed
    }
}

pub fn should_debounce_zero_drop(
    prev: Option<DirectState>,
    next: DirectState,
    streak: u8,
) -> (bool, u8) {
    if let Some(p) = prev {
        if p.level > 0.02 && !p.muted && (next.level <= 0.001 || next.muted) {
            let s = streak.saturating_add(1);
            return (s < ZERO_DEBOUNCE_NEEDED, s);
        }
    }
    (false, 0)
}

pub fn resolve_iconic_client_point(
    sx: i32,
    sy: i32,
    child_wh: (i32, i32),
    child_origin: (i32, i32),
    normal_origin: (i32, i32),
) -> Option<(i32, i32)> {
    let (cw, ch) = child_wh;
    if cw <= 0 || ch <= 0 {
        return None;
    }
    // Chromium reports layout-relative (0,0) coordinates while minimized
    if sx >= 0 && sx < cw && sy >= 0 && sy < ch {
        return Some((sx, sy));
    }
    let nx = sx - normal_origin.0;
    let ny = sy - normal_origin.1;
    if nx >= 0 && nx < cw && ny >= 0 && ny < ch {
        return Some((nx, ny));
    }
    let ox = sx - child_origin.0;
    let oy = sy - child_origin.1;
    if ox >= 0 && ox < cw && oy >= 0 && oy < ch {
        return Some((ox, oy));
    }
    None
}

fn is_hwnd_iconic_or_hidden(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 }
}

pub fn slider_click_point(rect: (i32, i32, i32, i32), frac: f32) -> Option<(i32, i32)> {
    let (l, t, r, b) = rect;
    let w = r - l;
    let h = b - t;
    let f = clamp_volume(frac);
    if w <= 0 || h <= 0 {
        return None;
    }
    if h > w * 2 {
        if h < 24 || w < 6 {
            return None;
        }
        let usable = (h - 2).max(1) as f32;
        let x = l + w / 2;
        let y = (b as f32 - 1.0 - usable * f).round() as i32;
        Some((x, y.clamp(t + 1, b - 1)))
    } else {
        if w < 24 || h < 6 {
            return None;
        }
        let usable = (w - 2).max(1) as f32;
        let x = (l as f32 + 1.0 + usable * f).round() as i32;
        let y = t + h / 2;
        Some((x.clamp(l + 1, r - 1), y))
    }
}

fn read_range_norm(range: &IUIAutomationRangeValuePattern, min_v: f64, max_v: f64) -> Option<f32> {
    if max_v <= min_v {
        return None;
    }
    let val = unsafe { range.CurrentValue().ok()? };
    Some(clamp_volume(((val - min_v) / (max_v - min_v)) as f32))
}

fn read_cached_state(target: &CachedUiaTarget, iconic_or_hidden: bool) -> Option<(f32, bool)> {
    unsafe {
        if target
            .slider
            .CurrentIsEnabled()
            .is_ok_and(|b| !b.as_bool())
        {
            return None;
        }
        if !iconic_or_hidden {
            if target
                .slider
                .CurrentIsOffscreen()
                .is_ok_and(|b| b.as_bool())
            {
                return None;
            }
            if let Ok(rc) = target.slider.CurrentBoundingRectangle() {
                if (rc.right - rc.left) < 4 && (rc.bottom - rc.top) < 4 {
                    return None;
                }
            }
        }
        if target
            .range
            .CurrentIsReadOnly()
            .is_ok_and(|b| b.as_bool())
        {
            return None;
        }
    }
    let lvl = read_range_norm(&target.range, target.min, target.max)?;
    let mut muted = lvl <= 0.001;
    if let Some(ref btn) = target.mute_btn {
        let btn_usable = unsafe {
            btn.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(true)
                && (iconic_or_hidden
                    || !btn.CurrentIsOffscreen().is_ok_and(|b| b.as_bool()))
        };
        if btn_usable {
            if let Ok(tog) =
                unsafe { btn.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) }
            {
                if let Ok(st) = unsafe { tog.CurrentToggleState() } {
                    muted = muted || st == ToggleState_On;
                }
            } else if let Ok(nm) = unsafe { btn.CurrentName() } {
                if is_unmute_label(&nm.to_string()) {
                    muted = true;
                }
            }
        }
    }
    Some((lvl, muted))
}

fn click_slider_background(hwnd: HWND, slider: &IUIAutomationElement, frac: f32) -> bool {
    unsafe {
        if IsWindow(hwnd) == 0 {
            return false;
        }
        let Ok(rc) = slider.CurrentBoundingRectangle() else {
            return false;
        };
        let Some((sx, sy)) = slider_click_point((rc.left, rc.top, rc.right, rc.bottom), frac)
        else {
            return false;
        };
        let render_cls = to_wide("Chrome_RenderWidgetHostHWND");
        let child = FindWindowExW(hwnd, ptr::null_mut(), render_cls.as_ptr(), ptr::null());
        let msg_hwnd = if child.is_null() { hwnd } else { child };
        let iconic_or_hidden = is_hwnd_iconic_or_hidden(hwnd);
        let (cx, cy) = if iconic_or_hidden {
            let mut ch_rc: RECT = std::mem::zeroed();
            if GetWindowRect(msg_hwnd, &mut ch_rc) == 0 {
                return false;
            }
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let norm_origin = if GetWindowPlacement(hwnd, &mut wp) != 0 {
                (wp.rcNormalPosition.left, wp.rcNormalPosition.top)
            } else {
                (0, 0)
            };
            let Some(pt) = resolve_iconic_client_point(
                sx,
                sy,
                (ch_rc.right - ch_rc.left, ch_rc.bottom - ch_rc.top),
                (ch_rc.left, ch_rc.top),
                norm_origin,
            ) else {
                return false;
            };
            pt
        } else {
            let mut pt = POINT { x: sx, y: sy };
            if ScreenToClient(msg_hwnd, &mut pt) == 0 {
                return false;
            }
            (pt.x, pt.y)
        };
        let lparam = ((cy as u16 as isize) << 16) | (cx as u16 as isize);
        let _ = PostMessageW(msg_hwnd, WM_MOUSEMOVE, 0, lparam);
        let ok1 = PostMessageW(msg_hwnd, WM_LBUTTONDOWN, MK_LBUTTON, lparam) != 0;
        thread::sleep(Duration::from_millis(15));
        let ok2 = PostMessageW(msg_hwnd, WM_LBUTTONUP, 0, lparam) != 0;
        ok1 && ok2
    }
}

fn discover_uia_controls(
    uia: &IUIAutomation,
    slider_cond: &IUIAutomationCondition,
    button_cond: &IUIAutomationCondition,
    hwnd: HWND,
    pid: u32,
    app_name: &str,
    last_wake: &mut HashMap<isize, Instant>,
) -> Option<CachedUiaTarget> {
    unsafe {
        let mut root = uia.ElementFromHandle(WinHWND(hwnd as isize)).ok()?;
        let mut sliders = root.FindAll(TreeScope_Descendants, slider_cond).ok()?;
        let mut sl_count = sliders.Length().unwrap_or(0);

        // Electron/Chromium keeps its web accessibility tree dormant until a client sends WM_GETOBJECT
        if sl_count == 0 {
            let key = hwnd as isize;
            let should_wake = last_wake
                .get(&key)
                .map(|t| t.elapsed() >= WAKE_COOLDOWN)
                .unwrap_or(true);
            if should_wake {
                last_wake.insert(key, Instant::now());
                let mut res = 0usize;
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_GETOBJECT,
                    0,
                    OBJID_CLIENT,
                    SMTO_ABORTIFHUNG,
                    300,
                    &mut res,
                );
                thread::sleep(Duration::from_millis(220));
                root = uia.ElementFromHandle(WinHWND(hwnd as isize)).ok()?;
                sliders = root.FindAll(TreeScope_Descendants, slider_cond).ok()?;
                sl_count = sliders.Length().unwrap_or(0);
            }
        }

        struct SliderCandidate {
            score: u8,
            el: IUIAutomationElement,
            range: IUIAutomationRangeValuePattern,
            min_v: f64,
            max_v: f64,
            center: (i32, i32),
        }

        // Filtered Slider query returns only player sliders even on 2000+ node browse/playlist pages
        let iconic_or_hidden = is_hwnd_iconic_or_hidden(hwnd);
        let mut best_slider: Option<SliderCandidate> = None;
        for i in 0..sl_count {
            let Ok(el) = sliders.GetElement(i) else {
                continue;
            };
            let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
            let aid = el
                .CurrentAutomationId()
                .map(|b| b.to_string())
                .unwrap_or_default();
            if !is_volume_slider_label(&name, &aid) {
                continue;
            }
            if el.CurrentIsEnabled().is_ok_and(|b| !b.as_bool()) {
                continue;
            }
            let Ok(range) =
                el.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
            else {
                continue;
            };
            let min_v = range.CurrentMinimum().unwrap_or(0.0);
            let max_v = range.CurrentMaximum().unwrap_or(100.0);
            let ro = range
                .CurrentIsReadOnly()
                .map(|b| b.as_bool())
                .unwrap_or(false);
            if ro || max_v <= min_v {
                continue;
            }
            let rect_opt = el.CurrentBoundingRectangle().ok();
            let has_rect = rect_opt
                .is_some_and(|rc| (rc.right - rc.left) >= 16 || (rc.bottom - rc.top) >= 16);
            let is_offscreen = el.CurrentIsOffscreen().is_ok_and(|b| b.as_bool());
            // When visible, skip hidden/offscreen/collapsed sliders so view transitions never cache a stale 0% node
            if !iconic_or_hidden && (!has_rect || is_offscreen) {
                continue;
            }
            let cur_val = range.CurrentValue().unwrap_or(min_v);
            let score = (if has_rect { 4 } else { 0 })
                + (if !is_offscreen { 2 } else { 0 })
                + (if cur_val > min_v + 0.001 { 1 } else { 0 });
            let center = rect_opt
                .map(|rc| ((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2))
                .unwrap_or((0, 0));
            if best_slider.as_ref().is_none_or(|b| score > b.score) {
                best_slider = Some(SliderCandidate {
                    score,
                    el,
                    range,
                    min_v,
                    max_v,
                    center,
                });
            }
        }

        let SliderCandidate {
            el: slider,
            range,
            min_v: min,
            max_v: max,
            center: slider_center,
            ..
        } = best_slider?;

        // Filtered Button query finds the enabled mute button closest to the chosen slider
        let mut best_mute: Option<(u8, i64, IUIAutomationElement)> = None;
        if let Ok(buttons) = root.FindAll(TreeScope_Descendants, button_cond) {
            let btn_count = buttons.Length().unwrap_or(0);
            for i in 0..btn_count {
                let Ok(el) = buttons.GetElement(i) else {
                    continue;
                };
                let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                let aid = el
                    .CurrentAutomationId()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                if !is_mute_button_label(&name, &aid) {
                    continue;
                }
                if el.CurrentIsEnabled().is_ok_and(|b| !b.as_bool()) {
                    continue;
                }
                let rect_opt = el.CurrentBoundingRectangle().ok();
                let has_rect = rect_opt
                    .is_some_and(|rc| (rc.right - rc.left) >= 8 && (rc.bottom - rc.top) >= 8);
                let is_offscreen = el.CurrentIsOffscreen().is_ok_and(|b| b.as_bool());
                if !iconic_or_hidden && (!has_rect || is_offscreen) {
                    continue;
                }
                let score = (if has_rect { 2 } else { 0 }) + (if !is_offscreen { 1 } else { 0 });
                let dist = rect_opt
                    .map(|rc| {
                        let cx = (rc.left + rc.right) / 2;
                        let cy = (rc.top + rc.bottom) / 2;
                        ((cx - slider_center.0).abs() + (cy - slider_center.1).abs()) as i64
                    })
                    .unwrap_or(i64::MAX / 2);
                if best_mute
                    .as_ref()
                    .is_none_or(|(bs, bd, _)| (score > *bs) || (score == *bs && dist < *bd))
                {
                    best_mute = Some((score, dist, el));
                }
            }
        }
        let found_mute = best_mute.map(|(_, _, el)| el);

        Some(CachedUiaTarget {
            hwnd,
            pid,
            app_name: app_name.to_string(),
            slider,
            range,
            mute_btn: found_mute,
            min,
            max,
            cached_at: Instant::now(),
        })
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn find_window_class(class_name: &str) -> Option<HWND> {
    let w = to_wide(class_name);
    let h = unsafe { FindWindowW(w.as_ptr(), ptr::null()) };
    if h.is_null() {
        None
    } else {
        Some(h)
    }
}

fn find_potplayer_window() -> Option<HWND> {
    for cls in POTPLAYER_CLASSES {
        if let Some(h) = find_window_class(cls) {
            return Some(h);
        }
    }
    None
}

fn send_msg_timeout(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
    let mut res = 0usize;
    let ok = unsafe {
        SendMessageTimeoutW(hwnd, msg, wparam, lparam, SMTO_ABORTIFHUNG, 150, &mut res)
    };
    if ok != 0 {
        Some(res as isize)
    } else {
        None
    }
}

struct WinSearch<'a> {
    target_pid: Option<u32>,
    app_name: &'a str,
    best_hwnd: HWND,
    best_pid: u32,
    best_tier: u8,
    best_area: i64,
}

unsafe fn window_class_is_chrome_main(hwnd: HWND) -> bool {
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
    if len <= 0 {
        return false;
    }
    String::from_utf16_lossy(&cls[..len as usize]) == "Chrome_WidgetWin_1"
}

unsafe extern "system" fn enum_player_win_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return 1;
    }
    let ctx = &mut *(lparam as *mut WinSearch<'_>);
    let pid_ok = ctx.target_pid.is_some_and(|tp| tp != 0 && tp == pid);
    let name_ok = if pid_ok {
        true
    } else {
        process_friendly_app(pid)
            .is_some_and(|n| n.eq_ignore_ascii_case(ctx.app_name))
    };
    if !name_ok {
        return 1;
    }
    let visible = IsWindowVisible(hwnd) != 0;
    let iconic = IsIconic(hwnd) != 0;
    let (tier, area) = if visible && !iconic {
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return 1;
        }
        let w = (rc.right - rc.left) as i64;
        let h = (rc.bottom - rc.top) as i64;
        if w < 180 || h < 80 {
            return 1;
        }
        (3u8, w * h)
    } else {
        if !visible && !window_class_is_chrome_main(hwnd) && GetWindowTextLengthW(hwnd) <= 0 {
            return 1;
        }
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd, &mut wp) == 0 {
            return 1;
        }
        let rc = wp.rcNormalPosition;
        let w = (rc.right - rc.left) as i64;
        let h = (rc.bottom - rc.top) as i64;
        if w < 180 || h < 80 {
            return 1;
        }
        (if visible { 2u8 } else { 1u8 }, w * h)
    };
    if (tier, area) > (ctx.best_tier, ctx.best_area) {
        ctx.best_tier = tier;
        ctx.best_area = area;
        ctx.best_hwnd = hwnd;
        ctx.best_pid = pid;
    }
    1
}

fn find_player_window(target_pid: Option<u32>, app_name: &str) -> Option<(HWND, u32)> {
    let mut search = WinSearch {
        target_pid,
        app_name,
        best_hwnd: ptr::null_mut(),
        best_pid: 0,
        best_tier: 0,
        best_area: 0,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_player_win_cb),
            (&mut search as *mut WinSearch<'_> as *mut c_void) as LPARAM,
        );
    }
    if search.best_hwnd.is_null() {
        None
    } else {
        Some((search.best_hwnd, search.best_pid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_matchers_filter_volume_and_mute_accurately() {
        assert!(is_volume_slider_label("Volume", ""));
        assert!(is_volume_slider_label("Громкость", ""));
        assert!(is_volume_slider_label("Уровень звука", ""));
        assert!(is_volume_slider_label("", "volSlider"));
        assert!(is_volume_slider_label("", "player_vol_bar"));
        assert!(!is_volume_slider_label("Revolve", "involved"));
        assert!(!is_volume_slider_label("Seek", ""));
        assert!(!is_volume_slider_label("Volume mic", ""));
        assert!(!is_volume_slider_label("Прогресс", "seek_volume_bar"));

        assert!(is_mute_button_label("Mute", ""));
        assert!(is_mute_button_label("Unmute", ""));
        assert!(is_mute_button_label("Выключить звук", ""));
        assert!(is_mute_button_label("Включить звук", ""));
        assert!(!is_mute_button_label("Mute microphone", ""));
        assert!(!is_mute_button_label("Настройки звука", ""));

        assert!(is_unmute_label("Unmute"));
        assert!(is_unmute_label("Включить звук"));
        assert!(!is_unmute_label("Unmuted"));
        assert!(!is_unmute_label("Audio unmuted"));
        assert!(!is_unmute_label("Mute"));
        assert!(!is_unmute_label("Выключить звук"));
    }

    #[test]
    fn direct_only_debounce_and_iconic_client_coords() {
        assert!(is_direct_only_player("Liner"));
        assert!(is_direct_only_player("Яндекс Музыка"));
        assert!(is_direct_only_player("Spotify"));
        assert!(is_direct_only_player("AIMP"));
        assert!(is_direct_only_player("PotPlayer"));
        assert!(is_direct_only_player("foobar2000"));
        assert!(!is_direct_only_player("Chrome"));
        assert!(!is_direct_only_player("cs2"));

        let prev = Some(DirectState {
            level: 0.45,
            muted: false,
            source: DirectSource::Ui,
        });
        let zero = DirectState {
            level: 0.0,
            muted: true,
            source: DirectSource::Ui,
        };
        let half = DirectState {
            level: 0.5,
            muted: false,
            source: DirectSource::Ui,
        };
        assert_eq!(should_debounce_zero_drop(prev, zero, 0), (true, 1));
        assert_eq!(should_debounce_zero_drop(prev, zero, 1), (false, 2));
        assert_eq!(should_debounce_zero_drop(prev, half, 1), (false, 0));
        assert_eq!(should_debounce_zero_drop(None, zero, 0), (false, 0));

        // Liner minimized layout-relative coords (inside 1100x705 child area)
        assert_eq!(
            resolve_iconic_client_point(968, 656, (1100, 705), (-32000, -32000), (451, 91)),
            Some((968, 656))
        );
        // Screen coords mapped via rcNormalPosition
        assert_eq!(
            resolve_iconic_client_point(1419, 747, (1100, 705), (-32000, -32000), (451, 91)),
            Some((968, 656))
        );
        // Shifted child origin coords
        assert_eq!(
            resolve_iconic_client_point(-31032, -31344, (1100, 705), (-32000, -32000), (451, 91)),
            Some((968, 656))
        );
        assert_eq!(
            resolve_iconic_client_point(5000, 5000, (1100, 705), (-32000, -32000), (451, 91)),
            None
        );

        assert!((minimized_click_target_frac(0.0) - 0.005).abs() < 1e-6);
        assert!((minimized_click_target_frac(1.0) - 0.99).abs() < 1e-6);
        assert!((minimized_click_target_frac(0.45) - 0.45).abs() < 1e-6);
        assert!(click_matches_target(0.0, 0.01));
        assert!(!click_matches_target(0.0, 0.10));
        assert!(click_matches_target(1.0, 0.96));
        assert!(!click_matches_target(1.0, 0.80));
        assert!(click_matches_target(0.50, 0.53));
        assert!(!click_matches_target(0.50, 0.70));
    }

    #[test]
    fn slider_click_point_handles_horizontal_and_vertical_rects() {
        assert_eq!(slider_click_point((100, 200, 200, 220), 0.0), Some((101, 210)));
        assert_eq!(slider_click_point((100, 200, 200, 220), 1.0), Some((199, 210)));
        let mid = slider_click_point((100, 200, 200, 220), 0.5).unwrap();
        assert!((mid.0 - 150).abs() <= 1 && mid.1 == 210);

        // Vertical slider: 100% near top, 0% near bottom
        assert_eq!(slider_click_point((50, 100, 70, 200), 1.0), Some((60, 101)));
        assert_eq!(slider_click_point((50, 100, 70, 200), 0.0), Some((60, 199)));
        assert_eq!(slider_click_point((0, 0, 10, 4), 0.5), None);
    }

    #[test]
    fn eligibility_skips_browsers_and_unknown_apps() {
        assert!(is_uia_eligible_app("Liner"));
        assert!(is_uia_eligible_app("Яндекс Музыка"));
        assert!(is_uia_eligible_app("Spotify"));
        assert!(is_uia_eligible_app("YouTube Music"));
        assert!(is_uia_eligible_app("VLC"));
        assert!(!is_uia_eligible_app("Chrome"));
        assert!(!is_uia_eligible_app("Thorium"));
        assert!(!is_uia_eligible_app("cs2"));
        assert!(!is_uia_eligible_app(""));
    }

    #[test]
    fn winamp_ipc_volume_scale_and_candidates() {
        assert!(is_winamp_ipc_candidate("Winamp"));
        assert!(is_winamp_ipc_candidate("MusicBee"));
        assert!(is_winamp_ipc_candidate("foobar2000"));
        assert!(!is_winamp_ipc_candidate("Spotify"));
        assert_eq!(norm_to_winamp_byte(0.0), 0);
        assert_eq!(norm_to_winamp_byte(1.0), 255);
        assert_eq!(norm_to_winamp_byte(0.5), 128);
        assert!((winamp_byte_to_norm(0) - 0.0).abs() < 1e-6);
        assert!((winamp_byte_to_norm(255) - 1.0).abs() < 1e-6);
        assert!((winamp_byte_to_norm(128) - (128.0 / 255.0)).abs() < 1e-4);
        assert!((winamp_byte_to_norm(999) - 1.0).abs() < 1e-6);
    }
}
