use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME,
    VK_INSERT, VK_LBUTTON, VK_LEFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_NEXT, VK_PRIOR, VK_RBUTTON,
    VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, VK_XBUTTON1, VK_XBUTTON2,
};

pub const HOTKEY_ID_BASE: i32 = 9001;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBind {
    #[serde(default)]
    pub mods: u32,
    #[serde(default)]
    pub vk: u32,
}

impl HotkeyBind {
    pub const fn new(mods: u32, vk: u32) -> Self {
        Self { mods, vk }
    }

    pub const fn unbound() -> Self {
        Self { mods: 0, vk: 0 }
    }

    pub fn is_bound(self) -> bool {
        self.vk != 0
    }

    /// True if the combination has a safe non-typing modifier (Ctrl, Alt, or Win).
    pub fn has_safe_modifier(self) -> bool {
        (self.mods & (MOD_CONTROL | MOD_ALT | MOD_WIN)) != 0
    }

    /// True if the binding won't hijack normal text typing (modifier or extra side mouse button).
    pub fn is_safe_for_typing(self) -> bool {
        self.has_safe_modifier() || is_side_mouse_vk(self.vk)
    }

    pub fn format_label(self) -> String {
        if !self.is_bound() {
            return "Выкл".to_string();
        }
        let mut parts: Vec<String> = Vec::with_capacity(4);
        if (self.mods & MOD_CONTROL) != 0 {
            parts.push("Ctrl".to_string());
        }
        if (self.mods & MOD_ALT) != 0 {
            parts.push("Alt".to_string());
        }
        if (self.mods & MOD_SHIFT) != 0 {
            parts.push("Shift".to_string());
        }
        if (self.mods & MOD_WIN) != 0 {
            parts.push("Win".to_string());
        }
        parts.push(vk_label(self.vk));
        parts.join(" + ")
    }
}

pub fn vk_label(vk: u32) -> String {
    match vk {
        x if x == VK_LBUTTON as u32 => "ЛКМ".to_string(),
        x if x == VK_RBUTTON as u32 => "ПКМ".to_string(),
        x if x == VK_MBUTTON as u32 => "СКМ".to_string(),
        x if x == VK_XBUTTON1 as u32 => "Мышь 4".to_string(),
        x if x == VK_XBUTTON2 as u32 => "Мышь 5".to_string(),
        x if x == VK_SPACE as u32 => "Space".to_string(),
        x if x == VK_TAB as u32 => "Tab".to_string(),
        x if x == VK_LEFT as u32 => "Left".to_string(),
        x if x == VK_RIGHT as u32 => "Right".to_string(),
        x if x == VK_UP as u32 => "Up".to_string(),
        x if x == VK_DOWN as u32 => "Down".to_string(),
        x if x == VK_HOME as u32 => "Home".to_string(),
        x if x == VK_END as u32 => "End".to_string(),
        x if x == VK_PRIOR as u32 => "PgUp".to_string(),
        x if x == VK_NEXT as u32 => "PgDn".to_string(),
        x if x == VK_INSERT as u32 => "Ins".to_string(),
        x if x == VK_DELETE as u32 => "Del".to_string(),
        x if x == VK_BACK as u32 => "Back".to_string(),
        x if x == VK_ESCAPE as u32 => "Esc".to_string(),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xBA => ";".to_string(),
        0xBB => "=".to_string(),
        0xBC => ",".to_string(),
        0xBD => "-".to_string(),
        0xBE => ".".to_string(),
        0xBF => "/".to_string(),
        0xC0 => "`".to_string(),
        0xDB => "[".to_string(),
        0xDC => "\\".to_string(),
        0xDD => "]".to_string(),
        0xDE => "'".to_string(),
        _ => format!("0x{vk:02X}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    PlayPause,
    PrevTrack,
    NextTrack,
    VolumeUp,
    VolumeDown,
    MuteToggle,
    RepeatToggle,
    NextMode,
    ToggleVisible,
    CycleForm,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 10] = [
        Self::PlayPause,
        Self::PrevTrack,
        Self::NextTrack,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::MuteToggle,
        Self::RepeatToggle,
        Self::NextMode,
        Self::ToggleVisible,
        Self::CycleForm,
    ];

    pub fn id(self) -> i32 {
        HOTKEY_ID_BASE + (self as i32)
    }

    pub fn from_id(id: i32) -> Option<Self> {
        let idx = id - HOTKEY_ID_BASE;
        if idx >= 0 && (idx as usize) < Self::ALL.len() {
            Some(Self::ALL[idx as usize])
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Пауза / Плей",
            Self::PrevTrack => "Пред. трек",
            Self::NextTrack => "След. трек",
            Self::VolumeUp => "Громкость +",
            Self::VolumeDown => "Громкость −",
            Self::MuteToggle => "Без звука",
            Self::RepeatToggle => "Повтор трека",
            Self::NextMode => "Сменить визуал",
            Self::ToggleVisible => "Показать / скрыть",
            Self::CycleForm => "Форма окна",
        }
    }

    pub fn allow_repeat(self) -> bool {
        matches!(self, Self::VolumeUp | Self::VolumeDown)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    pub global_enabled: bool,
    pub pause_in_fullscreen: bool,
    pub require_safe_mods: bool,
    pub play_pause: HotkeyBind,
    pub prev_track: HotkeyBind,
    pub next_track: HotkeyBind,
    pub volume_up: HotkeyBind,
    pub volume_down: HotkeyBind,
    pub mute_toggle: HotkeyBind,
    pub repeat_toggle: HotkeyBind,
    pub next_mode: HotkeyBind,
    pub toggle_visible: HotkeyBind,
    pub cycle_form: HotkeyBind,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        let ca = MOD_CONTROL | MOD_ALT;
        Self {
            global_enabled: true,
            pause_in_fullscreen: true,
            require_safe_mods: true,
            play_pause: HotkeyBind::new(ca, VK_SPACE as u32),
            prev_track: HotkeyBind::new(ca, VK_LEFT as u32),
            next_track: HotkeyBind::new(ca, VK_RIGHT as u32),
            volume_up: HotkeyBind::new(ca, VK_UP as u32),
            volume_down: HotkeyBind::new(ca, VK_DOWN as u32),
            mute_toggle: HotkeyBind::new(ca, 0x4D),     // M
            repeat_toggle: HotkeyBind::new(ca, 0x52),   // R
            next_mode: HotkeyBind::new(ca, 0x56),       // V
            toggle_visible: HotkeyBind::new(ca, 0x48),  // H
            cycle_form: HotkeyBind::new(ca, 0x57),      // W
        }
    }
}

impl HotkeysConfig {
    pub fn bind(&self, action: HotkeyAction) -> HotkeyBind {
        match action {
            HotkeyAction::PlayPause => self.play_pause,
            HotkeyAction::PrevTrack => self.prev_track,
            HotkeyAction::NextTrack => self.next_track,
            HotkeyAction::VolumeUp => self.volume_up,
            HotkeyAction::VolumeDown => self.volume_down,
            HotkeyAction::MuteToggle => self.mute_toggle,
            HotkeyAction::RepeatToggle => self.repeat_toggle,
            HotkeyAction::NextMode => self.next_mode,
            HotkeyAction::ToggleVisible => self.toggle_visible,
            HotkeyAction::CycleForm => self.cycle_form,
        }
    }

    pub fn set_bind(&mut self, action: HotkeyAction, bind: HotkeyBind) {
        match action {
            HotkeyAction::PlayPause => self.play_pause = bind,
            HotkeyAction::PrevTrack => self.prev_track = bind,
            HotkeyAction::NextTrack => self.next_track = bind,
            HotkeyAction::VolumeUp => self.volume_up = bind,
            HotkeyAction::VolumeDown => self.volume_down = bind,
            HotkeyAction::MuteToggle => self.mute_toggle = bind,
            HotkeyAction::RepeatToggle => self.repeat_toggle = bind,
            HotkeyAction::NextMode => self.next_mode = bind,
            HotkeyAction::ToggleVisible => self.toggle_visible = bind,
            HotkeyAction::CycleForm => self.cycle_form = bind,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegStatus {
    Unbound,
    Disabled,
    UnsafeBlocked,
    Conflict,
    Registered,
}

pub struct HotkeyManager {
    active_ids: Vec<i32>,
    statuses: HashMap<i32, RegStatus>,
    last_cfg: Option<HotkeysConfig>,
    last_suspended: bool,
    prev_down: [bool; 10],
    wait_release: [bool; 10],
    last_fired: [Option<Instant>; 10],
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self {
            active_ids: Vec::new(),
            statuses: HashMap::new(),
            last_cfg: None,
            last_suspended: false,
            prev_down: [false; 10],
            wait_release: [false; 10],
            last_fired: [None; 10],
        }
    }

    pub fn mark_fired(&mut self, action: HotkeyAction) {
        self.last_fired[action as usize] = Some(Instant::now());
    }

    /// True when at least one active binding requires GetAsyncKeyState polling
    /// (mouse buttons, conflicted OS/driver combos, or fullscreen DirectInput fallback).
    pub fn needs_polling(
        &self,
        cfg: &HotkeysConfig,
        suspended: bool,
        fullscreen_active: bool,
    ) -> bool {
        if !cfg.global_enabled || suspended {
            return false;
        }
        HotkeyAction::ALL.into_iter().any(|action| {
            let bind = cfg.bind(action);
            bind.is_bound()
                && (!cfg.require_safe_mods || bind.is_safe_for_typing())
                && (is_mouse_vk(bind.vk)
                    || fullscreen_active
                    || self.status(action) != RegStatus::Registered)
        })
    }

    /// Read-only fallback polling via GetAsyncKeyState for mouse buttons, fullscreen DirectInput
    /// games, or combos that conflicted with OS/driver hotkeys (no WH_KEYBOARD_LL hook).
    pub fn poll_fallback(
        &mut self,
        cfg: &HotkeysConfig,
        suspended: bool,
        fullscreen_active: bool,
    ) -> Vec<HotkeyAction> {
        if !cfg.global_enabled || suspended {
            self.prev_down = [true; 10];
            self.wait_release = [true; 10];
            return Vec::new();
        }
        let mut cur_mods = 0u32;
        unsafe {
            if GetAsyncKeyState(VK_CONTROL as i32) < 0 {
                cur_mods |= MOD_CONTROL;
            }
            if GetAsyncKeyState(VK_MENU as i32) < 0 {
                cur_mods |= MOD_ALT;
            }
            if GetAsyncKeyState(VK_SHIFT as i32) < 0 {
                cur_mods |= MOD_SHIFT;
            }
            if GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0 {
                cur_mods |= MOD_WIN;
            }
        }
        let mut fired = Vec::new();
        let now = Instant::now();
        for (i, action) in HotkeyAction::ALL.into_iter().enumerate() {
            let bind = cfg.bind(action);
            if !bind.is_bound() || (cfg.require_safe_mods && !bind.is_safe_for_typing()) {
                self.prev_down[i] = false;
                self.wait_release[i] = false;
                continue;
            }
            let st = self.status(action);
            if st == RegStatus::Registered && !fullscreen_active && !is_mouse_vk(bind.vk) {
                self.prev_down[i] = false;
                self.wait_release[i] = false;
                continue;
            }
            let is_down = cur_mods == bind.mods && unsafe { GetAsyncKeyState(bind.vk as i32) < 0 };
            if is_down {
                if self.wait_release[i] {
                    self.prev_down[i] = true;
                    continue;
                }
                let min_gap = if action.allow_repeat() {
                    Duration::from_millis(140)
                } else {
                    Duration::from_millis(260)
                };
                let cooled = self.last_fired[i]
                    .map(|t| now.duration_since(t) >= min_gap)
                    .unwrap_or(true);
                let should_fire = if action.allow_repeat() {
                    cooled
                } else {
                    !self.prev_down[i] && cooled
                };
                if should_fire {
                    self.last_fired[i] = Some(now);
                    fired.push(action);
                }
                self.prev_down[i] = true;
            } else {
                self.wait_release[i] = false;
                self.prev_down[i] = false;
            }
        }
        fired
    }

    pub fn status(&self, action: HotkeyAction) -> RegStatus {
        self.statuses
            .get(&action.id())
            .copied()
            .unwrap_or(RegStatus::Unbound)
    }

    pub fn sync(&mut self, hwnd: HWND, cfg: &HotkeysConfig, suspended: bool) {
        if hwnd.is_null() {
            return;
        }
        if self.last_suspended == suspended && self.last_cfg.as_ref() == Some(cfg) {
            return;
        }
        if self.last_cfg.is_some() && self.last_cfg.as_ref() != Some(cfg) {
            self.prev_down = [true; 10];
            self.wait_release = [true; 10];
        }
        self.unregister_all(hwnd);
        self.statuses.clear();
        self.last_cfg = Some(cfg.clone());
        self.last_suspended = suspended;

        for action in HotkeyAction::ALL {
            let bind = cfg.bind(action);
            if !bind.is_bound() {
                self.statuses.insert(action.id(), RegStatus::Unbound);
                continue;
            }
            if !cfg.global_enabled || suspended {
                self.statuses.insert(action.id(), RegStatus::Disabled);
                continue;
            }
            if cfg.require_safe_mods && !bind.is_safe_for_typing() {
                self.statuses.insert(action.id(), RegStatus::UnsafeBlocked);
                continue;
            }
            if is_mouse_vk(bind.vk) {
                self.statuses.insert(action.id(), RegStatus::Registered);
                continue;
            }
            let flags = if action.allow_repeat() {
                bind.mods
            } else {
                bind.mods | MOD_NOREPEAT
            };
            let ok = unsafe { RegisterHotKey(hwnd, action.id(), flags, bind.vk) != 0 };
            if ok {
                self.active_ids.push(action.id());
                self.statuses.insert(action.id(), RegStatus::Registered);
            } else {
                self.statuses.insert(action.id(), RegStatus::Conflict);
            }
        }
    }

    pub fn unregister_all(&mut self, hwnd: HWND) {
        if hwnd.is_null() {
            self.active_ids.clear();
            return;
        }
        for id in self.active_ids.drain(..) {
            unsafe {
                let _ = UnregisterHotKey(hwnd, id);
            }
        }
    }
}

pub fn is_mouse_vk(vk: u32) -> bool {
    vk == VK_LBUTTON as u32
        || vk == VK_RBUTTON as u32
        || vk == VK_MBUTTON as u32
        || vk == VK_XBUTTON1 as u32
        || vk == VK_XBUTTON2 as u32
}

pub fn is_side_mouse_vk(vk: u32) -> bool {
    vk == VK_XBUTTON1 as u32 || vk == VK_XBUTTON2 as u32
}

pub fn is_pure_modifier_vk(vk: u32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkeys_use_safe_modifiers_and_unique_combos() {
        let cfg = HotkeysConfig::default();
        let mut seen = Vec::new();
        for action in HotkeyAction::ALL {
            let b = cfg.bind(action);
            assert!(b.is_bound(), "{action:?} should be bound by default");
            assert!(b.has_safe_modifier(), "{action:?} must use safe modifier");
            assert!(!seen.contains(&b), "duplicate default binding for {action:?}");
            seen.push(b);
            assert_eq!(HotkeyAction::from_id(action.id()), Some(action));
        }
    }

    #[test]
    fn hotkey_label_formatting_and_safety() {
        assert_eq!(HotkeyBind::unbound().format_label(), "Выкл");
        assert_eq!(
            HotkeyBind::new(MOD_CONTROL | MOD_ALT, VK_SPACE as u32).format_label(),
            "Ctrl + Alt + Space"
        );
        assert!(!HotkeyBind::new(0, 0x41).has_safe_modifier());
        assert!(!HotkeyBind::new(MOD_SHIFT, 0x41).has_safe_modifier());
        assert!(HotkeyBind::new(MOD_ALT, 0x41).has_safe_modifier());
        assert!(is_pure_modifier_vk(0x11));
        assert!(!is_pure_modifier_vk(0x4D));
    }

    #[test]
    fn mouse_button_labels_and_typing_safety() {
        assert!(is_mouse_vk(VK_LBUTTON as u32));
        assert!(is_mouse_vk(VK_RBUTTON as u32));
        assert!(is_mouse_vk(VK_MBUTTON as u32));
        assert!(is_mouse_vk(VK_XBUTTON1 as u32));
        assert!(is_mouse_vk(VK_XBUTTON2 as u32));
        assert!(!is_mouse_vk(0x41));
        assert!(is_side_mouse_vk(VK_XBUTTON1 as u32));
        assert!(is_side_mouse_vk(VK_XBUTTON2 as u32));
        assert!(!is_side_mouse_vk(VK_LBUTTON as u32));
        assert_eq!(HotkeyBind::new(0, VK_XBUTTON1 as u32).format_label(), "Мышь 4");
        assert_eq!(HotkeyBind::new(0, VK_XBUTTON2 as u32).format_label(), "Мышь 5");
        assert_eq!(HotkeyBind::new(0, VK_MBUTTON as u32).format_label(), "СКМ");
        assert_eq!(HotkeyBind::new(MOD_ALT, VK_LBUTTON as u32).format_label(), "Alt + ЛКМ");
        assert_eq!(HotkeyBind::new(MOD_CONTROL, VK_RBUTTON as u32).format_label(), "Ctrl + ПКМ");
        assert!(HotkeyBind::new(0, VK_XBUTTON1 as u32).is_safe_for_typing());
        assert!(!HotkeyBind::new(0, VK_LBUTTON as u32).is_safe_for_typing());
        assert!(!HotkeyBind::new(0, VK_RBUTTON as u32).is_safe_for_typing());
        assert!(HotkeyBind::new(MOD_CONTROL, VK_RBUTTON as u32).is_safe_for_typing());
    }

    #[test]
    fn hotkeys_config_set_bind_and_serde_roundtrip() {
        let mut cfg = HotkeysConfig::default();
        let side = HotkeyBind::new(0, VK_XBUTTON1 as u32);
        cfg.set_bind(HotkeyAction::PlayPause, side);
        assert_eq!(cfg.bind(HotkeyAction::PlayPause), side);
        cfg.set_bind(HotkeyAction::MuteToggle, HotkeyBind::unbound());
        assert!(!cfg.bind(HotkeyAction::MuteToggle).is_bound());
        let json = serde_json::to_string(&cfg).unwrap();
        let back: HotkeysConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);
        assert!(HotkeyAction::VolumeUp.allow_repeat());
        assert!(HotkeyAction::VolumeDown.allow_repeat());
        assert!(!HotkeyAction::PlayPause.allow_repeat());
    }
}
