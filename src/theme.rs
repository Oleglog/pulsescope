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
}

impl VizMode {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Radial,
            Self::Radial => Self::Bars,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Bars => "Спектр",
            Self::Mirror => "Волна",
            Self::Radial => "Пульс",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaletteKind {
    #[default]
    Aurora,
    Cyberpunk,
    Solar,
    Ocean,
    Prism,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub mode: VizMode,
    #[serde(default)]
    pub palette: PaletteKind,
    #[serde(default)]
    pub custom_colors: CustomColors,
    #[serde(default = "default_opacity_pct")]
    pub opacity_pct: u8,
    #[serde(default = "default_true")]
    pub show_media: bool,
    #[serde(default)]
    pub preferred_source: String,
    #[serde(default = "default_true")]
    pub topmost: bool,
    #[serde(default)]
    pub click_through: bool,
    #[serde(default)]
    pub mini_mode: bool,
}

fn default_opacity_pct() -> u8 {
    92
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mode: VizMode::Bars,
            palette: PaletteKind::Aurora,
            custom_colors: CustomColors::default(),
            opacity_pct: default_opacity_pct(),
            show_media: true,
            preferred_source: String::new(),
            topmost: true,
            click_through: false,
            mini_mode: false,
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
            Self::Aurora => Self::Cyberpunk,
            Self::Cyberpunk => Self::Solar,
            Self::Solar => Self::Ocean,
            Self::Ocean => Self::Prism,
            Self::Prism => Self::Custom,
            Self::Custom => Self::Aurora,
        }
    }

    pub fn colors_with_custom(self, custom: CustomColors) -> Palette {
        match self {
            Self::Aurora => Palette {
                bg: (11, 14, 22),
                border: (44, 58, 82),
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
                border: (76, 44, 92),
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
                border: (82, 48, 40),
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
                border: (36, 62, 92),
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
                border: (62, 62, 84),
                text: (244, 244, 250),
                muted: (152, 152, 174),
                glow: (148, 120, 255),
                accent: (167, 139, 250),
                stop_a: (255, 90, 140),
                stop_b: (90, 210, 255),
                stop_c: (120, 255, 170),
            },
            Self::Custom => Palette {
                bg: (14, 15, 20),
                border: lerp_rgb((52, 54, 68), custom.stop_b, 0.28),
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

    pub fn sample_color_with_custom(
        self,
        custom: CustomColors,
        t: f32,
        v: f32,
        phase: f32,
    ) -> (u8, u8, u8) {
        let base = if self == Self::Prism {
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
        };

        let vk = v.clamp(0.0, 1.0);
        let dark_base = lerp_rgb((18, 22, 32), base, 0.62 + vk * 0.38);
        if vk > 0.65 {
            lerp_rgb(dark_base, (255, 255, 255), (vk - 0.65) * 0.55)
        } else {
            dark_base
        }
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

pub const fn unpack_rgb(colorref: u32) -> (u8, u8, u8) {
    (
        (colorref & 0xFF) as u8,
        ((colorref >> 8) & 0xFF) as u8,
        ((colorref >> 16) & 0xFF) as u8,
    )
}

pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let k = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * k).round() as u8 };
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
        assert_eq!(VizMode::Radial.next(), VizMode::Bars);

        assert_eq!(PaletteKind::Aurora.next(), PaletteKind::Cyberpunk);
        assert_eq!(PaletteKind::Prism.next(), PaletteKind::Custom);
        assert_eq!(PaletteKind::Custom.next(), PaletteKind::Aurora);
    }

    #[test]
    fn custom_palette_uses_user_colors() {
        let custom = CustomColors {
            stop_a: (255, 0, 0),
            stop_b: (0, 255, 0),
            stop_c: (0, 0, 255),
        };
        let left = PaletteKind::Custom.sample_color_with_custom(custom, 0.0, 0.5, 0.0);
        let right = PaletteKind::Custom.sample_color_with_custom(custom, 1.0, 0.5, 0.0);
        assert!(left.0 > left.2);
        assert!(right.2 > right.0);
    }

    #[test]
    fn settings_roundtrip_and_opacity_clamp() {
        let path = env::temp_dir().join(format!("pulsescope_settings_{}.json", std::process::id()));
        let s = AppSettings {
            mode: VizMode::Radial,
            palette: PaletteKind::Custom,
            custom_colors: CustomColors {
                stop_a: (10, 20, 30),
                stop_b: (40, 50, 60),
                stop_c: (70, 80, 90),
            },
            opacity_pct: 77,
            show_media: false,
            preferred_source: "Spotify".to_string(),
            topmost: false,
            click_through: false,
            mini_mode: true,
        };
        s.save_to_path(&path).unwrap();
        let loaded = AppSettings::load_from_path(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(loaded, s);
    }

    #[test]
    fn rgb_pack_unpack_roundtrip() {
        assert_eq!(rgb((0x11, 0x22, 0x33)), 0x0033_2211);
        assert_eq!(unpack_rgb(rgb((0xAA, 0xBB, 0xCC))), (0xAA, 0xBB, 0xCC));
    }

    #[test]
    fn hsv_rgb_roundtrip() {
        let orig = (72, 196, 244);
        let (h, s, v) = rgb_to_hsv(orig);
        let back = hsv_to_rgb(h, s, v);
        assert!((orig.0 as i32 - back.0 as i32).abs() <= 2);
        assert!((orig.1 as i32 - back.1 as i32).abs() <= 2);
        assert!((orig.2 as i32 - back.2 as i32).abs() <= 2);
    }
}
