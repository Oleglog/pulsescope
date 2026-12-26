use crate::hotkeys::HotkeysConfig;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VizMode {
    #[default]
    Bars,
    Mirror,
    Radial,
    Particles,
    Ferrofluid,
}

impl<'de> Deserialize<'de> for VizMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer).unwrap_or_default();
        Ok(match raw.trim().to_ascii_lowercase().as_str() {
            "mirror" => Self::Mirror,
            "radial" => Self::Radial,
            "particles" => Self::Particles,
            "ferrofluid" => Self::Ferrofluid,
            // Removed modes ("horizon", "chladni") and unknown values fall back to Bars
            _ => Self::Bars,
        })
    }
}

impl VizMode {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Radial,
            Self::Radial => Self::Particles,
            Self::Particles => Self::Ferrofluid,
            Self::Ferrofluid => Self::Bars,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "Спектр",
            Self::Mirror => "Волна",
            Self::Radial => "Пульс",
            Self::Particles => "Искры",
            Self::Ferrofluid => "Ферро",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Self::Bars => "Классические полосы спектра с пиками и отражением",
            Self::Mirror => "Симметричная двойная лента с плавным эхо",
            Self::Radial => "Круговой спектр с ударными волнами от басов",
            Self::Particles => "Поле неоновых частиц и мягкая волна снизу",
            Self::Ferrofluid => "Жидкий металл с бликами на саб, кик и снейр",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowForm {
    #[default]
    Card,
    EdgeAura,
    DynamicIsland,
}

impl<'de> Deserialize<'de> for WindowForm {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer).unwrap_or_default();
        Ok(match raw.trim().to_ascii_lowercase().as_str() {
            "edgeaura" => Self::EdgeAura,
            "dynamicisland" => Self::DynamicIsland,
            // Legacy "ghost" and unknown values safely fall back to Card
            _ => Self::Card,
        })
    }
}

impl WindowForm {
    pub fn next(self) -> Self {
        match self {
            Self::Card => Self::DynamicIsland,
            Self::DynamicIsland => Self::EdgeAura,
            Self::EdgeAura => Self::Card,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Card => "Карточка",
            Self::EdgeAura => "Кромка",
            Self::DynamicIsland => "Остров",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Self::Card => "Обычное окно с ресайзом и магнитом к плееру",
            Self::DynamicIsland => "Компактный виджет — можно свободно перетаскивать",
            Self::EdgeAura => "Амбилайт-полоса над панелью задач с треком при наведении",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PaletteKind {
    #[default]
    Mono,
    Titanium,
    Aurora,
    Solar,
    Ocean,
    Cover,
}

impl<'de> Deserialize<'de> for PaletteKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer).unwrap_or_default();
        Ok(match raw.trim().to_ascii_lowercase().as_str() {
            "titanium" => Self::Titanium,
            "aurora" => Self::Aurora,
            "solar" => Self::Solar,
            "ocean" => Self::Ocean,
            "cover" => Self::Cover,
            // Removed palettes ("cyberpunk", "prism", "custom") and unknown values fall back to Mono
            _ => Self::Mono,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomColors {
    pub stop_a: (u8, u8, u8),
    pub stop_b: (u8, u8, u8),
    pub stop_c: (u8, u8, u8),
}

impl Default for CustomColors {
    fn default() -> Self {
        Self {
            stop_a: (124, 58, 237),
            stop_b: (56, 189, 248),
            stop_c: (52, 211, 153),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SttProvider {
    #[default]
    Groq,
    Gemini,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DancerKind {
    #[default]
    Combo,
    Toothless,
    Breakdance,
}

impl DancerKind {
    pub fn hero_id(self) -> &'static str {
        match self {
            Self::Combo => "builtin:combo",
            Self::Toothless => "builtin:toothless",
            Self::Breakdance => "builtin:breakdance",
        }
    }

    pub fn from_hero_id(id: &str) -> Option<Self> {
        match id {
            "builtin:combo" => Some(Self::Combo),
            "builtin:toothless" => Some(Self::Toothless),
            "builtin:breakdance" => Some(Self::Breakdance),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DancerSide {
    #[default]
    Right,
    Left,
}

impl DancerSide {
    pub fn toggle(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicAiConfig {
    pub latency_comp_ms: f32,
    pub music_speech_gate: f32,
    pub drop_enter_threshold: f32,
    pub drop_exit_threshold: f32,
    pub buildup_enter_threshold: f32,
    pub buildup_exit_threshold: f32,
    pub groove_enter_threshold: f32,
    pub groove_exit_threshold: f32,
    pub weight_sub: f32,
    pub weight_kick: f32,
    pub weight_mid: f32,
    pub weight_high: f32,
    pub process_loopback: bool,
    pub silero_vad: bool,
    pub track_memory: bool,
    pub lrclib_structure: bool,
}

impl Default for MusicAiConfig {
    fn default() -> Self {
        Self {
            latency_comp_ms: 35.0,
            music_speech_gate: 0.36,
            drop_enter_threshold: 0.52,
            drop_exit_threshold: 0.38,
            buildup_enter_threshold: 0.42,
            buildup_exit_threshold: 0.25,
            groove_enter_threshold: 0.36,
            groove_exit_threshold: 0.24,
            weight_sub: 1.35,
            weight_kick: 1.25,
            weight_mid: 1.00,
            weight_high: 0.85,
            process_loopback: true,
            silero_vad: true,
            track_memory: true,
            lrclib_structure: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JokerSwitchConfig {
    pub idle_enter_sec: f32,
    pub idle_exit_confidence: f32,
    pub switch_cooldown_sec: f32,
    pub min_hold_sec: f32,
    pub buildup_hold_enter_sec: f32,
    pub drop_energy_threshold: f32,
    pub drop_release_threshold: f32,
    pub crossfade_sec: f32,
    pub bar_cycle_bars: u32,
    pub cam_zoom_enabled: bool,
    pub cam_zoom_strength: f32,
    pub pause_desaturate: bool,
}

impl Default for JokerSwitchConfig {
    fn default() -> Self {
        Self {
            idle_enter_sec: 1.2,
            idle_exit_confidence: 0.48,
            switch_cooldown_sec: 1.6,
            min_hold_sec: 2.0,
            buildup_hold_enter_sec: 0.35,
            drop_energy_threshold: 0.54,
            drop_release_threshold: 0.36,
            crossfade_sec: 0.16,
            bar_cycle_bars: 8,
            cam_zoom_enabled: true,
            cam_zoom_strength: 1.0,
            pause_desaturate: true,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceFilter {
    #[default]
    Auto,
    MusicOnly,
    VideoOnly,
}

impl SourceFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Авто",
            Self::MusicOnly => "Музыка",
            Self::VideoOnly => "Видео / Веб",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeLayoutPreset {
    #[default]
    Center,
    Left,
    Right,
}

impl EdgeLayoutPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Center => "Центр",
            Self::Left => "Слева",
            Self::Right => "Справа",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FpsCap {
    Fps15,
    #[default]
    Fps30,
    Fps60,
    Unlimited,
}

impl FpsCap {
    pub const ALL: [FpsCap; 4] = [Self::Fps15, Self::Fps30, Self::Fps60, Self::Unlimited];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fps15 => "15",
            Self::Fps30 => "30",
            Self::Fps60 => "60",
            Self::Unlimited => "Макс",
        }
    }

    pub fn frame_duration_us(self) -> Option<u64> {
        match self {
            Self::Fps15 => Some(66_667),
            Self::Fps30 => Some(33_333),
            Self::Fps60 => Some(16_667),
            Self::Unlimited => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub mode: VizMode,
    #[serde(default)]
    pub window_form: WindowForm,
    #[serde(default)]
    pub edge_layout: EdgeLayoutPreset,
    #[serde(default = "default_edge_intensity")]
    pub edge_intensity_pct: u8,
    #[serde(default = "default_edge_height")]
    pub edge_height_px: u8,
    #[serde(default = "default_true")]
    pub edge_show_subtitles: bool,
    #[serde(default)]
    pub edge_monitor_index: Option<usize>,
    #[serde(default)]
    pub dock_to_player: bool,
    #[serde(default = "default_true")]
    pub living_lyrics: bool,
    #[serde(default = "default_true")]
    pub atmosphere_fx: bool,
    #[serde(default)]
    pub adaptive_mood: bool,
    #[serde(default)]
    pub island_pos: Option<(i32, i32)>,
    #[serde(default)]
    pub card_geom: Option<(i32, i32, i32, i32)>,
    #[serde(default = "default_fs_fps_cap")]
    pub fs_fps_cap: FpsCap,
    #[serde(default = "default_desktop_fps_cap")]
    pub desktop_fps_cap: FpsCap,
    #[serde(default)]
    pub palette: PaletteKind,
    #[serde(default = "default_opacity_pct")]
    pub opacity_pct: u8,
    #[serde(default = "default_true")]
    pub show_media: bool,
    #[serde(default = "default_true")]
    pub show_media_controls: bool,
    #[serde(default = "default_true")]
    pub fullscreen_autohide: bool,
    #[serde(default)]
    pub show_in_fullscreen: Option<bool>,
    #[serde(default = "default_true")]
    pub show_lyrics: bool,
    #[serde(default)]
    pub show_stt: bool,
    #[serde(default)]
    pub stt_provider: SttProvider,
    #[serde(default)]
    pub gemini_api_key: String,
    #[serde(default)]
    pub groq_api_key: String,
    #[serde(default)]
    pub preferred_source: String,
    #[serde(default)]
    pub source_filter: SourceFilter,
    #[serde(default)]
    pub hotkeys: HotkeysConfig,
    #[serde(default = "default_true")]
    pub topmost: bool,
    #[serde(default)]
    pub mini_mode: bool,
    #[serde(default)]
    pub joker_mode: bool,
    #[serde(default)]
    pub dancer_mode: bool,
    #[serde(default)]
    pub dancer_kind: DancerKind,
    #[serde(default)]
    pub dancer_side: DancerSide,
    #[serde(default)]
    pub active_custom_hero_id: Option<String>,
    #[serde(default)]
    pub active_dancers: Option<Vec<String>>,
    #[serde(default)]
    pub dancer_positions: std::collections::BTreeMap<String, f32>,
    #[serde(default = "default_one")]
    pub dancer_pos_x: f32,
    #[serde(default)]
    pub lyrics_offset_ms: i32,
    #[serde(default)]
    pub lyrics_offsets_by_app: std::collections::BTreeMap<String, i32>,
    #[serde(default)]
    pub music_ai: MusicAiConfig,
    #[serde(default)]
    pub joker_switch: JokerSwitchConfig,
}

fn default_opacity_pct() -> u8 {
    94
}

fn default_edge_intensity() -> u8 {
    100
}

fn default_edge_height() -> u8 {
    24
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

fn default_fs_fps_cap() -> FpsCap {
    FpsCap::Fps30
}

fn default_desktop_fps_cap() -> FpsCap {
    FpsCap::Fps60
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mode: VizMode::Bars,
            window_form: WindowForm::Card,
            edge_layout: EdgeLayoutPreset::Center,
            edge_intensity_pct: default_edge_intensity(),
            edge_height_px: default_edge_height(),
            edge_show_subtitles: true,
            edge_monitor_index: None,
            dock_to_player: false,
            living_lyrics: true,
            atmosphere_fx: true,
            adaptive_mood: false,
            island_pos: None,
            card_geom: None,
            fs_fps_cap: default_fs_fps_cap(),
            desktop_fps_cap: default_desktop_fps_cap(),
            palette: PaletteKind::Mono,
            opacity_pct: default_opacity_pct(),
            show_media: true,
            show_media_controls: true,
            fullscreen_autohide: true,
            show_in_fullscreen: Some(false),
            show_lyrics: true,
            show_stt: false,
            stt_provider: SttProvider::Groq,
            gemini_api_key: String::new(),
            groq_api_key: String::new(),
            preferred_source: String::new(),
            source_filter: SourceFilter::Auto,
            hotkeys: HotkeysConfig::default(),
            topmost: true,
            mini_mode: false,
            joker_mode: false,
            dancer_mode: false,
            dancer_kind: DancerKind::Combo,
            dancer_side: DancerSide::Right,
            active_custom_hero_id: None,
            active_dancers: Some(vec![DancerKind::Combo.hero_id().to_string()]),
            dancer_positions: std::collections::BTreeMap::new(),
            dancer_pos_x: 1.0,
            lyrics_offset_ms: 0,
            lyrics_offsets_by_app: std::collections::BTreeMap::new(),
            music_ai: MusicAiConfig::default(),
            joker_switch: JokerSwitchConfig::default(),
        }
    }
}

impl AppSettings {
    pub fn show_in_fullscreen(&self) -> bool {
        self.show_in_fullscreen.unwrap_or(!self.fullscreen_autohide)
    }

    pub fn default_path() -> PathBuf {
        if let Some(appdata) = env::var_os("APPDATA") {
            PathBuf::from(appdata).join("pulsescope").join("settings.json")
        } else {
            PathBuf::from("pulsescope_settings.json")
        }
    }

    pub fn effective_lyrics_offset_ms(&self, app_name: &str) -> i32 {
        let key = app_name.trim().to_lowercase();
        if !key.is_empty() {
            if let Some(&v) = self.lyrics_offsets_by_app.get(&key) {
                return v.clamp(-3000, 3000);
            }
        }
        self.lyrics_offset_ms.clamp(-3000, 3000)
    }

    pub fn set_lyrics_offset_for_app(&mut self, app_name: &str, ms: i32) {
        let clamped = ms.clamp(-3000, 3000);
        let key = app_name.trim().to_lowercase();
        if key.is_empty() {
            self.lyrics_offset_ms = clamped;
        } else {
            self.lyrics_offsets_by_app.insert(key, clamped);
        }
    }

    pub fn reset_lyrics_offset_for_app(&mut self, app_name: &str) {
        let key = app_name.trim().to_lowercase();
        if key.is_empty() {
            self.lyrics_offset_ms = 0;
        } else {
            self.lyrics_offsets_by_app.remove(&key);
        }
    }

    pub fn sanitize(&mut self) {
        self.opacity_pct = self.opacity_pct.clamp(35, 100);
        self.edge_intensity_pct = self.edge_intensity_pct.clamp(20, 160);
        self.edge_height_px = self.edge_height_px.clamp(12, 56);
        if self.active_dancers.is_none() {
            let initial = if let Some(cid) = self.active_custom_hero_id.clone() {
                cid
            } else {
                self.dancer_kind.hero_id().to_string()
            };
            self.active_dancers = Some(vec![initial]);
        }
        if self.show_in_fullscreen.is_none() {
            // Migrate legacy fullscreen_autohide (inverted semantics) + respect old hotkey opt-in.
            self.show_in_fullscreen = Some(!self.fullscreen_autohide);
        }
        self.fullscreen_autohide = !self.show_in_fullscreen();
        self.dancer_pos_x = self.dancer_pos_x.clamp(0.0, 1.0);
        self.lyrics_offset_ms = self.lyrics_offset_ms.clamp(-3000, 3000);
        let mut norm_offsets = std::collections::BTreeMap::new();
        for (k, v) in std::mem::take(&mut self.lyrics_offsets_by_app) {
            let nk = k.trim().to_lowercase();
            if !nk.is_empty() {
                norm_offsets.insert(nk, v.clamp(-3000, 3000));
            }
        }
        self.lyrics_offsets_by_app = norm_offsets;
        self.music_ai.latency_comp_ms = self.music_ai.latency_comp_ms.clamp(0.0, 120.0);
        self.music_ai.music_speech_gate = self.music_ai.music_speech_gate.clamp(0.05, 0.90);
        self.joker_switch.crossfade_sec = self.joker_switch.crossfade_sec.clamp(0.03, 1.0);
        self.joker_switch.idle_enter_sec = self.joker_switch.idle_enter_sec.clamp(0.2, 10.0);
        self.joker_switch.switch_cooldown_sec = self.joker_switch.switch_cooldown_sec.clamp(0.2, 15.0);
        self.joker_switch.min_hold_sec = self.joker_switch.min_hold_sec.clamp(0.2, 15.0);
        self.joker_switch.cam_zoom_strength = self.joker_switch.cam_zoom_strength.clamp(0.0, 1.5);
    }

    /// Exports settings JSON with API keys stripped so files can be shared safely.
    pub fn to_export_json(&self) -> io::Result<String> {
        let mut safe = self.clone();
        safe.gemini_api_key.clear();
        safe.groq_api_key.clear();
        serde_json::to_string_pretty(&safe)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    /// Imports settings JSON, clamping values and keeping existing local API keys when omitted.
    pub fn import_from_json(&self, raw: &str) -> Result<Self, String> {
        let mut imported: Self =
            serde_json::from_str(raw).map_err(|e| format!("неверный JSON: {e}"))?;
        if imported.gemini_api_key.trim().is_empty() {
            imported.gemini_api_key.clone_from(&self.gemini_api_key);
        }
        if imported.groq_api_key.trim().is_empty() {
            imported.groq_api_key.clone_from(&self.groq_api_key);
        }
        imported.sanitize();
        Ok(imported)
    }

    pub fn load_from_path(path: &Path) -> Self {
        let data = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => return Self::default(),
        };
        let mut s: Self = serde_json::from_str(&data).unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp_name = format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("settings.json")
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, json)?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp_path, path)
    }

    pub fn alpha_byte(&self) -> u8 {
        ((self.opacity_pct.clamp(35, 100) as f32 / 100.0) * 255.0).round() as u8
    }
}

impl PaletteKind {
    pub fn colors_with_custom(self, custom: CustomColors) -> Palette {
        match self {
            Self::Mono => Palette {
                bg: (9, 9, 11),
                border: (39, 39, 43),
                text: (244, 244, 245),
                muted: (142, 142, 150),
                glow: (220, 220, 226),
                accent: (244, 244, 245),
                stop_a: (110, 110, 118),
                stop_b: (220, 220, 226),
                stop_c: (250, 250, 252),
            },
            Self::Titanium => Palette {
                bg: (9, 10, 12),
                border: (42, 46, 54),
                text: (244, 247, 252),
                muted: (146, 154, 168),
                glow: (190, 200, 214),
                accent: (228, 234, 244),
                stop_a: (96, 106, 120),
                stop_b: (190, 200, 214),
                stop_c: (244, 247, 252),
            },
            Self::Aurora => Palette {
                bg: (11, 14, 22),
                border: (54, 70, 98),
                text: (238, 244, 255),
                muted: (136, 152, 180),
                glow: (46, 168, 224),
                accent: (96, 205, 255),
                stop_a: (124, 58, 237),
                stop_b: (56, 189, 248),
                stop_c: (52, 211, 153),
            },
            Self::Solar => Palette {
                bg: (20, 13, 12),
                border: (92, 54, 44),
                text: (255, 244, 234),
                muted: (178, 140, 126),
                glow: (249, 115, 22),
                accent: (251, 146, 60),
                stop_a: (239, 68, 68),
                stop_b: (249, 115, 22),
                stop_c: (253, 224, 71),
            },
            Self::Ocean => Palette {
                bg: (10, 16, 26),
                border: (44, 72, 106),
                text: (234, 246, 255),
                muted: (122, 154, 186),
                glow: (14, 165, 233),
                accent: (56, 189, 248),
                stop_a: (37, 99, 235),
                stop_b: (14, 165, 233),
                stop_c: (94, 234, 212),
            },
            Self::Cover => Palette {
                bg: lerp_rgb((12, 13, 19), custom.stop_a, 0.08),
                border: lerp_rgb((58, 62, 78), custom.stop_b, 0.36),
                text: (244, 246, 252),
                muted: (152, 158, 178),
                glow: custom.stop_b,
                accent: custom.stop_b,
                stop_a: custom.stop_a,
                stop_b: custom.stop_b,
                stop_c: custom.stop_c,
            },
        }
    }

    #[inline]
    pub fn sample_base_color(self, custom: CustomColors, t: f32, _phase: f32) -> (u8, u8, u8) {
        let pal = self.colors_with_custom(custom);
        let k = t.clamp(0.0, 1.0);
        if k < 0.5 {
            lerp_rgb(pal.stop_a, pal.stop_b, k * 2.0)
        } else {
            lerp_rgb(pal.stop_b, pal.stop_c, (k - 0.5) * 2.0)
        }
    }

    pub fn sample_color_with_custom(
        self,
        custom: CustomColors,
        t: f32,
        v: f32,
        phase: f32,
    ) -> (u8, u8, u8) {
        shade_color(self.sample_base_color(custom, t, phase), v)
    }
}

#[inline]
pub fn shade_color(base: (u8, u8, u8), v: f32) -> (u8, u8, u8) {
    let vk = v.clamp(0.0, 1.0);
    let dark_base = lerp_rgb((18, 18, 21), base, 0.62 + vk * 0.38);
    if vk > 0.65 {
        lerp_rgb(dark_base, (255, 255, 255), (vk - 0.65) * 0.55)
    } else {
        dark_base
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub glow: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub stop_a: (u8, u8, u8),
    pub stop_b: (u8, u8, u8),
    pub stop_c: (u8, u8, u8),
}

pub const fn rgb(c: (u8, u8, u8)) -> u32 {
    (c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16)
}

#[inline]
pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let k = (t.clamp(0.0, 1.0) * 256.0 + 0.5) as i32;
    let mix = |x: u8, y: u8| -> u8 {
        let xi = x as i32;
        let yi = y as i32;
        (xi + (((yi - xi) * k + 128) >> 8)).clamp(0, 255) as u8
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
    )
}

pub fn rgb_to_hsv(c: (u8, u8, u8)) -> (f32, f32, f32) {
    let r = c.0 as f32 / 255.0;
    let g = c.1 as f32 / 255.0;
    let b = c.2 as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta < 1e-5 {
        0.0
    } else if (max - r).abs() < 1e-5 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() < 1e-5 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max < 1e-5 { 0.0 } else { delta / max };
    (h, s, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_palettes_cycle() {
        assert_eq!(VizMode::Bars.next(), VizMode::Mirror);
        assert_eq!(VizMode::Mirror.next(), VizMode::Radial);
        assert_eq!(VizMode::Radial.next(), VizMode::Particles);
        assert_eq!(VizMode::Particles.next(), VizMode::Ferrofluid);
        assert_eq!(VizMode::Ferrofluid.next(), VizMode::Bars);

        for removed_mode in ["\"horizon\"", "\"chladni\"", "\"unknown\""] {
            let m: VizMode = serde_json::from_str(removed_mode).unwrap();
            assert_eq!(m, VizMode::Bars);
        }

        assert_eq!(WindowForm::Card.next(), WindowForm::DynamicIsland);
        assert_eq!(WindowForm::DynamicIsland.next(), WindowForm::EdgeAura);
        assert_eq!(WindowForm::EdgeAura.next(), WindowForm::Card);

        let legacy: WindowForm = serde_json::from_str("\"ghost\"").unwrap();
        assert_eq!(legacy, WindowForm::Card);

        for removed in ["\"cyberpunk\"", "\"prism\"", "\"custom\"", "\"unknown\""] {
            let pal: PaletteKind = serde_json::from_str(removed).unwrap();
            assert_eq!(pal, PaletteKind::Mono);
        }

        assert_eq!(DancerSide::Right.toggle(), DancerSide::Left);
        assert_eq!(DancerSide::Left.toggle(), DancerSide::Right);
    }

    #[test]
    fn settings_roundtrip_and_legacy_fallback() {
        let path = env::temp_dir().join(format!("pulsescope_settings_{}.json", std::process::id()));
        let s = AppSettings {
            mode: VizMode::Particles,
            window_form: WindowForm::DynamicIsland,
            edge_layout: EdgeLayoutPreset::Left,
            edge_intensity_pct: 120,
            edge_height_px: 30,
            edge_show_subtitles: false,
            edge_monitor_index: Some(1),
            dock_to_player: true,
            living_lyrics: true,
            atmosphere_fx: false,
            adaptive_mood: true,
            island_pos: Some((640, 24)),
            card_geom: Some((200, 180, 660, 250)),
            fs_fps_cap: FpsCap::Fps15,
            desktop_fps_cap: FpsCap::Unlimited,
            palette: PaletteKind::Ocean,
            opacity_pct: 77,
            show_media: false,
            show_media_controls: false,
            fullscreen_autohide: false,
            show_in_fullscreen: Some(true),
            show_lyrics: true,
            show_stt: true,
            stt_provider: SttProvider::Groq,
            gemini_api_key: "test-key".to_string(),
            groq_api_key: "test-groq-key".to_string(),
            preferred_source: "Spotify".to_string(),
            source_filter: SourceFilter::MusicOnly,
            hotkeys: HotkeysConfig::default(),
            topmost: false,
            mini_mode: true,
            joker_mode: true,
            dancer_mode: true,
            dancer_kind: DancerKind::Breakdance,
            dancer_side: DancerSide::Left,
            active_custom_hero_id: Some("hero_1_cat".to_string()),
            active_dancers: Some(vec![
                DancerKind::Toothless.hero_id().to_string(),
                "hero_1_cat".to_string(),
            ]),
            dancer_positions: {
                let mut m = std::collections::BTreeMap::new();
                m.insert("hero_1_cat".to_string(), 0.35);
                m
            },
            dancer_pos_x: 0.25,
            lyrics_offset_ms: -200,
            lyrics_offsets_by_app: {
                let mut m = std::collections::BTreeMap::new();
                m.insert("liner".to_string(), 300);
                m
            },
            music_ai: MusicAiConfig::default(),
            joker_switch: JokerSwitchConfig::default(),
        };
        s.save_to_path(&path).unwrap();
        let loaded = AppSettings::load_from_path(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(loaded, s);

        let legacy_json = r#"{"mode":"horizon","click_through":true,"skin":"retrocrt","adaptive_pool":"modern","palette":"cyberpunk","speech_capsule":true,"anticipation_timeline":true,"custom_colors":{"stop_a":[1,2,3],"stop_b":[4,5,6],"stop_c":[7,8,9]}}"#;
        let legacy: AppSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.mode, VizMode::Bars);
        assert_eq!(legacy.palette, PaletteKind::Mono);
        assert_eq!(legacy.window_form, WindowForm::Card);
        assert_eq!(legacy.active_custom_hero_id, None);
        assert_eq!(legacy.active_dancers, None);
        assert!(legacy.edge_show_subtitles);
        assert!(!legacy.show_in_fullscreen());

        let legacy_fs_on: AppSettings =
            serde_json::from_str(r#"{"fullscreen_autohide":false}"#).unwrap();
        assert!(legacy_fs_on.show_in_fullscreen());
    }

    #[test]
    fn rgb_pack_and_hsv_roundtrip() {
        assert_eq!(rgb((0x11, 0x22, 0x33)), 0x0033_2211);
        let orig = (72, 196, 244);
        let (h, s, v) = rgb_to_hsv(orig);
        let back = hsv_to_rgb(h, s, v);
        assert!((orig.0 as i32 - back.0 as i32).abs() <= 2);
        assert!((orig.1 as i32 - back.1 as i32).abs() <= 2);
        assert!((orig.2 as i32 - back.2 as i32).abs() <= 2);
    }

    #[test]
    fn per_app_lyrics_offsets_fallback_and_clamp() {
        let mut s = AppSettings {
            lyrics_offset_ms: -200,
            ..Default::default()
        };
        assert_eq!(s.effective_lyrics_offset_ms("Spotify"), -200);
        s.set_lyrics_offset_for_app("Liner", 450);
        assert_eq!(s.effective_lyrics_offset_ms("liner"), 450);
        assert_eq!(s.effective_lyrics_offset_ms("  LINER "), 450);
        assert_eq!(s.effective_lyrics_offset_ms("Spotify"), -200);
        s.set_lyrics_offset_for_app("Yandex", 9999);
        assert_eq!(s.effective_lyrics_offset_ms("yandex"), 3000);
        s.reset_lyrics_offset_for_app("Liner");
        assert_eq!(s.effective_lyrics_offset_ms("Liner"), -200);
    }

    #[test]
    fn export_strips_api_keys_and_import_preserves_local_keys_and_sanitizes() {
        let local = AppSettings {
            gemini_api_key: "AIza-local".to_string(),
            groq_api_key: "gsk_local".to_string(),
            palette: PaletteKind::Ocean,
            opacity_pct: 82,
            ..Default::default()
        };
        let exported = local.to_export_json().unwrap();
        assert!(!exported.contains("AIza-local"));
        assert!(!exported.contains("gsk_local"));

        let imported = local.import_from_json(&exported).unwrap();
        assert_eq!(imported.gemini_api_key, "AIza-local");
        assert_eq!(imported.groq_api_key, "gsk_local");
        assert_eq!(imported.palette, PaletteKind::Ocean);
        assert_eq!(imported.opacity_pct, 82);

        let bad_vals = r#"{"opacity_pct":5,"edge_height_px":200,"lyrics_offsets_by_app":{" Liner ":9000,"":100}}"#;
        let clamped = local.import_from_json(bad_vals).unwrap();
        assert_eq!(clamped.opacity_pct, 35);
        assert_eq!(clamped.edge_height_px, 56);
        assert_eq!(clamped.effective_lyrics_offset_ms("liner"), 3000);
        assert!(!clamped.lyrics_offsets_by_app.contains_key(""));
        assert!(local.import_from_json("{broken").is_err());
    }
}
