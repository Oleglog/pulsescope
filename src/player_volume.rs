use crate::bridge::is_browser_app;
use crate::media::{is_music_player, process_friendly_app};
use crate::volume::clamp_volume;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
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
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, PostMessageW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_GETOBJECT,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_USER,
};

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
const UIA_MISS_COOLDOWN: Duration = Duration::from_secs(8);
const UIA_STALE_COOLDOWN: Duration = Duration::from_millis(500);
const WAKE_COOLDOWN: Duration = Duration::from_secs(30);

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
    range_works_by_app: HashMap<String, bool>,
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
            range_works_by_app: HashMap::new(),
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
    }

    pub fn read(&mut self, target_pid: Option<u32>, app_name: &str) -> Option<DirectState> {
        if app_name.is_empty() || is_browser_app(app_name) {
            return None;
        }
        if let Some(st) = self.read_native_api(app_name) {
            return Some(st);
        }
        if !is_uia_eligible_app(app_name) {
            return None;
        }
        self.read_uia(target_pid, app_name)
    }

    pub fn set_level(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
        level: f32,
    ) -> Option<DirectState> {
        if app_name.is_empty() || is_browser_app(app_name) {
            return None;
        }
        let c = clamp_volume(level);
        if let Some(st) = self.set_native_api(app_name, c) {
            return Some(st);
        }
        if !is_uia_eligible_app(app_name) {
            return None;
        }
        self.set_uia_level(target_pid, app_name, c)
    }

    pub fn toggle_mute(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
    ) -> Option<DirectState> {
        if app_name.is_empty() || is_browser_app(app_name) {
            return None;
        }
        if let Some(st) = self.toggle_mute_native_api(app_name) {
            return Some(st);
        }
        if !is_uia_eligible_app(app_name) {
            return None;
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
                && unsafe { IsWindow(c.hwnd) != 0 && IsWindowVisible(c.hwnd) != 0 && IsIconic(c.hwnd) == 0 }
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

    fn read_uia(&mut self, target_pid: Option<u32>, app_name: &str) -> Option<DirectState> {
        let (hwnd, read_res) = {
            let target = self.ensure_target(target_pid, app_name, false)?;
            (target.hwnd, read_cached_state(target))
        };
        if read_res.is_none() {
            // Delay re-scan slightly so fullscreen/page transitions (e.g. Liner 'F') never stutter
            self.cached = None;
            self.last_miss = Some((
                app_name.to_string(),
                Instant::now()
                    .checked_sub(UIA_MISS_COOLDOWN.saturating_sub(UIA_STALE_COOLDOWN))
                    .unwrap_or_else(Instant::now),
            ));
            return None;
        }
        let (lvl, muted) = read_res?;
        if lvl > 0.01 {
            self.last_nonzero.insert(hwnd as isize, lvl);
        }
        Some(DirectState {
            level: lvl,
            muted,
            source: DirectSource::Ui,
        })
    }

    fn set_uia_level(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
        level: f32,
    ) -> Option<DirectState> {
        let frac = clamp_volume(level);
        let app_key = app_name.trim().to_ascii_lowercase();
        for attempt in 0..2 {
            let force_now = attempt == 0;
            let (hwnd, min_v, max_v, range, slider) = {
                let target = self.ensure_target(target_pid, app_name, force_now)?;
                (
                    target.hwnd,
                    target.min,
                    target.max,
                    target.range.clone(),
                    target.slider.clone(),
                )
            };
            let range_works = self.range_works_by_app.get(&app_key).copied();
            let before = if range_works == Some(false) {
                None
            } else {
                read_range_norm(&range, min_v, max_v)
            };

            let target_val = min_v + (max_v - min_v) * (frac as f64);
            let mut applied_via_range = false;
            if range_works != Some(false) {
                let ok = unsafe { range.SetValue(target_val).is_ok() };
                if ok {
                    if range_works == Some(true) {
                        applied_via_range = true;
                    } else {
                        thread::sleep(Duration::from_millis(45));
                        if let Some(after) = read_range_norm(&range, min_v, max_v) {
                            let moved = before.is_some_and(|b| (after - b).abs() >= 0.005);
                            if moved && (after - frac).abs() <= 0.035 {
                                applied_via_range = true;
                                self.range_works_by_app.insert(app_key.clone(), true);
                            } else if before.is_some_and(|b| (frac - b).abs() >= 0.02) {
                                // Custom React/Radix slider ignores UIA SetValue; remember per app
                                self.range_works_by_app.insert(app_key.clone(), false);
                            }
                        }
                    }
                } else {
                    // Element may have been unmounted during view transition (e.g. Liner 'F'); retry discovery once
                    self.cached = None;
                    if attempt == 0 {
                        continue;
                    }
                    self.range_works_by_app.insert(app_key.clone(), false);
                }
            }

            if !applied_via_range && !click_slider_background(hwnd, &slider, frac) {
                self.cached = None;
                if attempt == 0 {
                    // Element likely unmounted during view switch (e.g. Liner 'F'); re-acquire once
                    continue;
                }
                return None;
            }

            if frac > 0.01 {
                self.last_nonzero.insert(hwnd as isize, frac);
            }
            return Some(DirectState {
                level: frac,
                muted: frac <= 0.001,
                source: DirectSource::Ui,
            });
        }
        None
    }

    fn toggle_mute_uia(
        &mut self,
        target_pid: Option<u32>,
        app_name: &str,
    ) -> Option<DirectState> {
        let (hwnd, cur_lvl, cur_muted, mute_btn_opt) = {
            let target = self.ensure_target(target_pid, app_name, true)?;
            let (lvl, muted) = read_cached_state(target)?;
            (target.hwnd, lvl, muted, target.mute_btn.clone())
        };

        if let Some(btn) = mute_btn_opt {
            if let Ok(inv) =
                unsafe { btn.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
            {
                if unsafe { inv.Invoke().is_ok() } {
                    thread::sleep(Duration::from_millis(45));
                    let next = self
                        .cached
                        .as_ref()
                        .and_then(read_cached_state)
                        .unwrap_or((cur_lvl, !cur_muted));
                    return Some(DirectState {
                        level: next.0,
                        muted: next.1,
                        source: DirectSource::Ui,
                    });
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
    low.contains("unmute")
        || low.contains("включить звук")
        || low.contains("вернуть звук")
        || low.contains("звук выключ")
        || low.contains("muted")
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

fn read_cached_state(target: &CachedUiaTarget) -> Option<(f32, bool)> {
    let lvl = read_range_norm(&target.range, target.min, target.max)?;
    let mut muted = lvl <= 0.001;
    if let Some(ref btn) = target.mute_btn {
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
    Some((lvl, muted))
}

fn click_slider_background(hwnd: HWND, slider: &IUIAutomationElement, frac: f32) -> bool {
    unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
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
        let mut pt = POINT { x: sx, y: sy };
        if ScreenToClient(msg_hwnd, &mut pt) == 0 {
            return false;
        }
        let lparam = ((pt.y as u16 as isize) << 16) | (pt.x as u16 as isize);
        let _ = PostMessageW(msg_hwnd, WM_MOUSEMOVE, 0, lparam);
        let ok1 = PostMessageW(msg_hwnd, WM_LBUTTONDOWN, MK_LBUTTON, lparam) != 0;
        thread::sleep(Duration::from_millis(8));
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

        // Filtered Slider query returns only player sliders even on 2000+ node browse/playlist pages
        let mut found_slider: Option<(IUIAutomationElement, IUIAutomationRangeValuePattern, f64, f64)> =
            None;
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
            let has_rect = el
                .CurrentBoundingRectangle()
                .is_ok_and(|rc| (rc.right - rc.left) >= 20 || (rc.bottom - rc.top) >= 20);
            if has_rect {
                found_slider = Some((el, range, min_v, max_v));
                break;
            }
            if found_slider.is_none() {
                found_slider = Some((el, range, min_v, max_v));
            }
        }

        let (slider, range, min, max) = found_slider?;

        // Filtered Button query finds the mute button without ever pulling Text/Group/Image nodes
        let mut found_mute: Option<IUIAutomationElement> = None;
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
                if is_mute_button_label(&name, &aid) {
                    found_mute = Some(el);
                    break;
                }
            }
        }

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
    best_area: i64,
}

unsafe extern "system" fn enum_player_win_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return 1;
    }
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
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if GetWindowRect(hwnd, &mut rc) == 0 {
        return 1;
    }
    let w = (rc.right - rc.left) as i64;
    let h = (rc.bottom - rc.top) as i64;
    if w < 180 || h < 80 {
        return 1;
    }
    let area = w * h;
    if area > ctx.best_area {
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
        assert!(!is_unmute_label("Mute"));
        assert!(!is_unmute_label("Выключить звук"));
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
