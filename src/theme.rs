use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VizMode {
    #[default]
    Bars,
    Mirror,
    Radial,
    Particles,
    Ferrofluid,
    Horizon,
    Chladni,
}

impl VizMode {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Radial,
            Self::Radial => Self::Particles,
            Self::Particles => Self::Ferrofluid,
            Self::Ferrofluid => Self::Horizon,
            Self::Horizon => Self::Chladni,
            Self::Chladni => Self::Bars,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "Спектр",
            Self::Mirror => "Волна",
            Self::Radial => "Пульс",
            Self::Particles => "Искры",
            Self::Ferrofluid => "Ферро",
            Self::Horizon => "Рельеф",
            Self::Chladni => "Хладни",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Self::Bars => "Классические полосы спектра с пиками и отражением",
            Self::Mirror => "Симметричная двойная лента с плавным эхо",
            Self::Radial => "Круговой спектр с ударными волнами от басов",
            Self::Particles => "Поле неоновых частиц и мягкая волна снизу",
            Self::Ferrofluid => "Жидкий металл с бликами на саб, кик и снейр",
            Self::Horizon => "Объёмные 3D-волны спектра с сеткой и светом",
            Self::Chladni => "Стерео гониометр XY поверх фигур резонанса",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdaptivePool {
    #[default]
    All,
    Classic,
    Modern,
}

impl AdaptivePool {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Все",
            Self::Classic => "Классика",
            Self::Modern => "Новые",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DesignSkin {
    #[default]
    Default,
    RetroCrt,
}

impl<'de> Deserialize<'de> for DesignSkin {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer).unwrap_or_default();
        Ok(match raw.trim().to_ascii_lowercase().as_str() {
            "retrocrt" => Self::RetroCrt,
            // Legacy "fieldinstrument", "editorialglass", and unknown values fall back to Default
            _ => Self::Default,
        })
    }
}

impl DesignSkin {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::RetroCrt,
            Self::RetroCrt => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Чистый",
            Self::RetroCrt => "CRT",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Self::Default => "Чистый тёмный экран без лишних эффектов",
            Self::RetroCrt => "ЭЛТ-развёртка, фосфор, сетка и виньетка",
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaletteKind {
    #[default]
    Mono,
    Titanium,
    Aurora,
    Cyberpunk,
    Solar,
    Ocean,
    Prism,
    Cover,
    Custom,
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

impl CustomColors {
    /// Generates a harmonious 3-stop neon palette from a seed.
    pub fn random_pleasant(seed: u64) -> Self {
        let base_hue = ((seed.wrapping_mul(6364136223846793005).wrapping_add(1)) >> 33) as f32
            / (u32::MAX as f32)
            * 360.0;
        let stop_a = hsv_to_rgb(base_hue, 0.82, 0.96);
        let stop_b = hsv_to_rgb(base_hue + 48.0, 0.78, 0.98);
        let stop_c = hsv_to_rgb(base_hue + 108.0, 0.74, 0.98);
        Self {
            stop_a,
            stop_b,
            stop_c,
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
    pub fn next(self) -> Self {
        match self {
            Self::Combo => Self::Toothless,
            Self::Toothless => Self::Breakdance,
            Self::Breakdance => Self::Combo,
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
    pub ai_track_profile: bool,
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
            ai_track_profile: false,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub mode: VizMode,
    #[serde(default)]
    pub skin: DesignSkin,
    #[serde(default)]
    pub window_form: WindowForm,
    #[serde(default)]
    pub dock_to_player: bool,
    #[serde(default)]
    pub anticipation_timeline: bool,
    #[serde(default = "default_true")]
    pub living_lyrics: bool,
    #[serde(default = "default_true")]
    pub atmosphere_fx: bool,
    #[serde(default = "default_true")]
    pub speech_capsule: bool,
    #[serde(default)]
    pub adaptive_mood: bool,
    #[serde(default)]
    pub adaptive_pool: AdaptivePool,
    #[serde(default)]
    pub island_pos: Option<(i32, i32)>,
    #[serde(default)]
    pub active_theme_pack: String,
    #[serde(default)]
    pub palette: PaletteKind,
    #[serde(default)]
    pub custom_colors: CustomColors,
    #[serde(default = "default_opacity_pct")]
    pub opacity_pct: u8,
    #[serde(default = "default_true")]
    pub show_media: bool,
    #[serde(default = "default_true")]
    pub show_media_controls: bool,
    #[serde(default = "default_true")]
    pub fullscreen_autohide: bool,
    #[serde(default = "default_true")]
    pub viz_music_ai: bool,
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
    #[serde(default = "default_true")]
    pub topmost: bool,
    #[serde(default)]
    pub click_through: bool,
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
    #[serde(default = "default_one")]
    pub dancer_pos_x: f32,
    #[serde(default)]
    pub lyrics_offset_ms: i32,
    #[serde(default)]
    pub music_ai: MusicAiConfig,
    #[serde(default)]
    pub joker_switch: JokerSwitchConfig,
}

fn default_opacity_pct() -> u8 {
    94
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mode: VizMode::Bars,
            skin: DesignSkin::Default,
            window_form: WindowForm::Card,
            dock_to_player: false,
            anticipation_timeline: false,
            living_lyrics: true,
            atmosphere_fx: true,
            speech_capsule: true,
            adaptive_mood: false,
            adaptive_pool: AdaptivePool::All,
            island_pos: None,
            active_theme_pack: String::new(),
            palette: PaletteKind::Mono,
            custom_colors: CustomColors::default(),
            opacity_pct: default_opacity_pct(),
            show_media: true,
            show_media_controls: true,
            fullscreen_autohide: true,
            viz_music_ai: true,
            show_lyrics: true,
            show_stt: false,
            stt_provider: SttProvider::Groq,
            gemini_api_key: String::new(),
            groq_api_key: String::new(),
            preferred_source: String::new(),
            topmost: true,
            click_through: false,
            mini_mode: false,
            joker_mode: false,
            dancer_mode: false,
            dancer_kind: DancerKind::Combo,
            dancer_side: DancerSide::Right,
            dancer_pos_x: 1.0,
            lyrics_offset_ms: 0,
            music_ai: MusicAiConfig::default(),
            joker_switch: JokerSwitchConfig::default(),
        }
    }
}

impl AppSettings {
    pub fn default_path() -> PathBuf {
        if let Some(appdata) = env::var_os("APPDATA") {
            PathBuf::from(appdata).join("pulsescope").join("settings.json")
        } else {
            PathBuf::from("pulsescope_settings.json")
        }
    }

    pub fn load_from_path(path: &Path) -> Self {
        let data = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => return Self::default(),
        };
        let mut s: Self = serde_json::from_str(&data).unwrap_or_default();
        s.opacity_pct = s.opacity_pct.clamp(35, 100);
        s.dancer_pos_x = s.dancer_pos_x.clamp(0.0, 1.0);
        s.lyrics_offset_ms = s.lyrics_offset_ms.clamp(-3000, 3000);
        s.music_ai.latency_comp_ms = s.music_ai.latency_comp_ms.clamp(0.0, 120.0);
        s.music_ai.music_speech_gate = s.music_ai.music_speech_gate.clamp(0.05, 0.90);
        s.joker_switch.crossfade_sec = s.joker_switch.crossfade_sec.clamp(0.03, 1.0);
        s.joker_switch.idle_enter_sec = s.joker_switch.idle_enter_sec.clamp(0.2, 10.0);
        s.joker_switch.switch_cooldown_sec = s.joker_switch.switch_cooldown_sec.clamp(0.2, 15.0);
        s.joker_switch.min_hold_sec = s.joker_switch.min_hold_sec.clamp(0.2, 15.0);
        s.joker_switch.cam_zoom_strength = s.joker_switch.cam_zoom_strength.clamp(0.0, 1.5);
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
    pub fn next(self) -> Self {
        match self {
            Self::Mono => Self::Titanium,
            Self::Titanium => Self::Aurora,
            Self::Aurora => Self::Cyberpunk,
            Self::Cyberpunk => Self::Solar,
            Self::Solar => Self::Ocean,
            Self::Ocean => Self::Prism,
            Self::Prism => Self::Cover,
            Self::Cover => Self::Custom,
            Self::Custom => Self::Mono,
        }
    }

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
            Self::Cyberpunk => Palette {
                bg: (16, 11, 22),
                border: (86, 52, 104),
                text: (252, 238, 255),
                muted: (172, 138, 184),
                glow: (236, 72, 153),
                accent: (244, 114, 182),
                stop_a: (244, 63, 144),
                stop_b: (168, 85, 247),
                stop_c: (56, 189, 248),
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
            Self::Prism => Palette {
                bg: (13, 13, 19),
                border: (72, 72, 96),
                text: (244, 244, 250),
                muted: (152, 152, 174),
                glow: (148, 120, 255),
                accent: (167, 139, 250),
                stop_a: (255, 90, 140),
                stop_b: (90, 210, 255),
                stop_c: (120, 255, 170),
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
            Self::Custom => Palette {
                bg: (14, 15, 21),
                border: lerp_rgb((58, 62, 78), custom.stop_b, 0.34),
                text: (244, 246, 252),
                muted: (148, 154, 172),
                glow: custom.stop_b,
                accent: custom.stop_b,
                stop_a: custom.stop_a,
                stop_b: custom.stop_b,
                stop_c: custom.stop_c,
            },
        }
    }

    #[inline]
    pub fn sample_base_color(self, custom: CustomColors, t: f32, phase: f32) -> (u8, u8, u8) {
        if self == Self::Prism {
            let hue = (t * 0.85 + phase * 0.08).rem_euclid(1.0) * 360.0;
            hsv_to_rgb(hue, 0.78, 0.98)
        } else {
            let pal = self.colors_with_custom(custom);
            let k = t.clamp(0.0, 1.0);
            if k < 0.5 {
                lerp_rgb(pal.stop_a, pal.stop_b, k * 2.0)
            } else {
                lerp_rgb(pal.stop_b, pal.stop_c, (k - 0.5) * 2.0)
            }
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
        assert_eq!(VizMode::Ferrofluid.next(), VizMode::Horizon);
        assert_eq!(VizMode::Horizon.next(), VizMode::Chladni);
        assert_eq!(VizMode::Chladni.next(), VizMode::Bars);

        assert_eq!(DesignSkin::Default.next(), DesignSkin::RetroCrt);
        assert_eq!(DesignSkin::RetroCrt.next(), DesignSkin::Default);

        let legacy_fi: DesignSkin = serde_json::from_str("\"fieldinstrument\"").unwrap();
        assert_eq!(legacy_fi, DesignSkin::Default);
        let legacy_eg: DesignSkin = serde_json::from_str("\"editorialglass\"").unwrap();
        assert_eq!(legacy_eg, DesignSkin::Default);
        let crt: DesignSkin = serde_json::from_str("\"retrocrt\"").unwrap();
        assert_eq!(crt, DesignSkin::RetroCrt);

        assert_eq!(WindowForm::Card.next(), WindowForm::DynamicIsland);
        assert_eq!(WindowForm::DynamicIsland.next(), WindowForm::EdgeAura);
        assert_eq!(WindowForm::EdgeAura.next(), WindowForm::Card);

        let legacy: WindowForm = serde_json::from_str("\"ghost\"").unwrap();
        assert_eq!(legacy, WindowForm::Card);

        assert_eq!(PaletteKind::Mono.next(), PaletteKind::Titanium);
        assert_eq!(PaletteKind::Titanium.next(), PaletteKind::Aurora);
        assert_eq!(PaletteKind::Aurora.next(), PaletteKind::Cyberpunk);
        assert_eq!(PaletteKind::Prism.next(), PaletteKind::Cover);
        assert_eq!(PaletteKind::Cover.next(), PaletteKind::Custom);
        assert_eq!(PaletteKind::Custom.next(), PaletteKind::Mono);

        assert_eq!(DancerKind::Combo.next(), DancerKind::Toothless);
        assert_eq!(DancerKind::Toothless.next(), DancerKind::Breakdance);
        assert_eq!(DancerKind::Breakdance.next(), DancerKind::Combo);
        assert_eq!(DancerSide::Right.toggle(), DancerSide::Left);
        assert_eq!(DancerSide::Left.toggle(), DancerSide::Right);
    }

    #[test]
    fn custom_palette_and_random_work() {
        let r1 = CustomColors::random_pleasant(42);
        let r2 = CustomColors::random_pleasant(999);
        assert_ne!(r1, r2);

        let left = PaletteKind::Custom.sample_color_with_custom(r1, 0.0, 0.5, 0.0);
        let right = PaletteKind::Custom.sample_color_with_custom(r1, 1.0, 0.5, 0.0);
        assert_ne!(left, right);
    }

    #[test]
    fn settings_roundtrip_and_opacity_clamp() {
        let path = env::temp_dir().join(format!("pulsescope_settings_{}.json", std::process::id()));
        let s = AppSettings {
            mode: VizMode::Particles,
            skin: DesignSkin::RetroCrt,
            window_form: WindowForm::DynamicIsland,
            dock_to_player: true,
            anticipation_timeline: false,
            living_lyrics: true,
            atmosphere_fx: false,
            speech_capsule: true,
            adaptive_mood: true,
            adaptive_pool: AdaptivePool::Modern,
            island_pos: Some((640, 24)),
            active_theme_pack: "midnight_ferro".to_string(),
            palette: PaletteKind::Custom,
            custom_colors: CustomColors {
                stop_a: (10, 20, 30),
                stop_b: (40, 50, 60),
                stop_c: (70, 80, 90),
            },
            opacity_pct: 77,
            show_media: false,
            show_media_controls: false,
            fullscreen_autohide: false,
            viz_music_ai: false,
            show_lyrics: true,
            show_stt: true,
            stt_provider: SttProvider::Groq,
            gemini_api_key: "test-key".to_string(),
            groq_api_key: "test-groq-key".to_string(),
            preferred_source: "Spotify".to_string(),
            topmost: false,
            click_through: false,
            mini_mode: true,
            joker_mode: true,
            dancer_mode: true,
            dancer_kind: DancerKind::Breakdance,
            dancer_side: DancerSide::Left,
            dancer_pos_x: 0.25,
            lyrics_offset_ms: -200,
            music_ai: MusicAiConfig::default(),
            joker_switch: JokerSwitchConfig::default(),
        };
        s.save_to_path(&path).unwrap();
        let loaded = AppSettings::load_from_path(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(loaded, s);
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
}
