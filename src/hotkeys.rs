use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_INSERT, VK_LEFT, VK_NEXT,
    VK_PRIOR, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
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
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self {
            active_ids: Vec::new(),
            statuses: HashMap::new(),
            last_cfg: None,
            last_suspended: false,
        }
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
            if cfg.require_safe_mods && !bind.has_safe_modifier() {
                self.statuses.insert(action.id(), RegStatus::UnsafeBlocked);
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
}
