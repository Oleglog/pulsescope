use crate::music_ai::MusicMood;
use crate::theme::{AdaptivePool, CustomColors, DesignSkin, PaletteKind, VizMode};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneReactivity {
    pub kick_scale: f32,
    pub snare_ripple: f32,
    pub hihat_spark: f32,
    pub chord_hue_shift: f32,
    pub drop_flash: f32,
    pub atmosphere_intensity: f32,
}

impl Default for SceneReactivity {
    fn default() -> Self {
        Self {
            kick_scale: 1.0,
            snare_ripple: 1.0,
            hihat_spark: 1.0,
            chord_hue_shift: 1.0,
            drop_flash: 1.0,
            atmosphere_intensity: 1.0,
        }
    }
}

impl SceneReactivity {
    pub fn clamped(self) -> Self {
        Self {
            kick_scale: self.kick_scale.clamp(0.0, 2.5),
            snare_ripple: self.snare_ripple.clamp(0.0, 2.5),
            hihat_spark: self.hihat_spark.clamp(0.0, 2.5),
            chord_hue_shift: self.chord_hue_shift.clamp(0.0, 2.5),
            drop_flash: self.drop_flash.clamp(0.0, 2.5),
            atmosphere_intensity: self.atmosphere_intensity.clamp(0.0, 2.5),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenePack {
    pub name: String,
    pub skin: Option<DesignSkin>,
    pub mode: Option<VizMode>,
    pub palette: Option<PaletteKind>,
    pub custom_colors: Option<CustomColors>,
    pub atmosphere_fx: Option<bool>,
    pub reactivity: SceneReactivity,
}

pub fn theme_packs_dir() -> PathBuf {
    if let Some(appdata) = env::var_os("APPDATA") {
        PathBuf::from(appdata).join("pulsescope").join("themes")
    } else {
        PathBuf::from("themes")
    }
}

pub fn ensure_themes_dir_with_readme() -> io::Result<PathBuf> {
    let dir = theme_packs_dir();
    fs::create_dir_all(&dir)?;

    let readme = dir.join("README.txt");
    if !readme.exists() {
        let text = concat!(
            "PulseScope — пользовательские пресеты тем и сцен\r\n",
            "================================================\r\n\r\n",
            "Положите сюда файлы *.json и нажмите \"Обновить\" в настройках\r\n",
            "(вкладка \"Эффект\", секция \"Сцены\").\r\n\r\n",
            "Доступные поля JSON:\r\n",
            "  name: строка названия пресета\r\n",
            "  skin: \"default\" | \"fieldinstrument\" | \"retrocrt\" | \"editorialglass\"\r\n",
            "  mode: \"bars\" | \"mirror\" | \"radial\" | \"particles\" | \"ferrofluid\" | \"horizon\" | \"chladni\"\r\n",
            "  palette: \"aurora\" | \"cyberpunk\" | \"solar\" | \"ocean\" | \"prism\" | \"cover\" | \"custom\"\r\n",
            "  custom_colors: { \"stop_a\": [r,g,b], \"stop_b\": [r,g,b], \"stop_c\": [r,g,b] }\r\n",
            "  atmosphere_fx: true | false\r\n",
            "  reactivity: { kick_scale, snare_ripple, hihat_spark, chord_hue_shift, drop_flash, atmosphere_intensity }\r\n"
        );
        fs::write(&readme, text)?;
    }

    let has_json = fs::read_dir(&dir)
        .ok()
        .is_some_and(|rd| {
            rd.flatten().any(|e| {
                e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            })
        });
    if !has_json {
        let starter = ScenePack {
            name: "Midnight Ferro".to_string(),
            skin: Some(DesignSkin::EditorialGlass),
            mode: Some(VizMode::Ferrofluid),
            palette: Some(PaletteKind::Cover),
            custom_colors: Some(CustomColors {
                stop_a: (92, 66, 255),
                stop_b: (42, 198, 255),
                stop_c: (96, 244, 196),
            }),
            atmosphere_fx: Some(true),
            reactivity: SceneReactivity {
                kick_scale: 1.25,
                snare_ripple: 1.2,
                hihat_spark: 1.15,
                chord_hue_shift: 1.3,
                drop_flash: 1.2,
                atmosphere_intensity: 1.1,
            },
        };
        if let Ok(json) = serde_json::to_string_pretty(&starter) {
            let _ = fs::write(dir.join("midnight_ferro.json"), json);
        }
    }

    Ok(dir)
}

pub fn load_theme_packs() -> Vec<ScenePack> {
    load_theme_packs_from(&theme_packs_dir())
}

pub fn load_theme_packs_from(dir: &Path) -> Vec<ScenePack> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    paths.sort();

    let mut packs = Vec::new();
    for path in paths {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut pack) = serde_json::from_str::<ScenePack>(&raw) else {
            continue;
        };
        if pack.name.trim().is_empty() {
            pack.name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Theme")
                .to_string();
        }
        pack.reactivity = pack.reactivity.clamped();
        packs.push(pack);
    }
    packs
}

/// Chooses a balanced visualizer mode for Adaptive Mood Director respecting the user's mode pool.
pub fn select_adaptive_mode(
    energy_class: u8,
    mood: MusicMood,
    _current: VizMode,
    energy: f32,
    pool: AdaptivePool,
    variation: u8,
) -> VizMode {
    match pool {
        AdaptivePool::Classic => match mood {
            MusicMood::Calm => {
                if energy < 0.30 || variation.is_multiple_of(2) {
                    VizMode::Particles
                } else {
                    VizMode::Mirror
                }
            }
            MusicMood::Groove => {
                if energy_class == 0 || variation.is_multiple_of(2) {
                    VizMode::Mirror
                } else {
                    VizMode::Bars
                }
            }
            MusicMood::Buildup => VizMode::Radial,
            MusicMood::Drop => {
                if variation.is_multiple_of(3) {
                    VizMode::Radial
                } else {
                    VizMode::Bars
                }
            }
        },
        AdaptivePool::Modern => match mood {
            MusicMood::Calm => VizMode::Horizon,
            MusicMood::Groove => {
                if variation.is_multiple_of(2) {
                    VizMode::Chladni
                } else {
                    VizMode::Horizon
                }
            }
            MusicMood::Buildup => VizMode::Chladni,
            MusicMood::Drop => VizMode::Ferrofluid,
        },
        AdaptivePool::All => match mood {
            MusicMood::Calm => {
                if energy < 0.28 {
                    if variation.is_multiple_of(2) {
                        VizMode::Horizon
                    } else {
                        VizMode::Particles
                    }
                } else {
                    VizMode::Mirror
                }
            }
            MusicMood::Groove => match (energy_class, variation % 3) {
                (0, _) => VizMode::Mirror,
                (2, 0) => VizMode::Bars,
                (2, 1) => VizMode::Chladni,
                (_, 0) => VizMode::Mirror,
                (_, 1) => VizMode::Bars,
                _ => VizMode::Particles,
            },
            MusicMood::Buildup => {
                if energy_class == 2 && variation.is_multiple_of(2) {
                    VizMode::Chladni
                } else {
                    VizMode::Radial
                }
            }
            MusicMood::Drop => match variation % 3 {
                0 => VizMode::Ferrofluid,
                1 => VizMode::Bars,
                _ => VizMode::Radial,
            },
        },
    }
}

pub fn mood_reason_label(mood: MusicMood) -> &'static str {
    match mood {
        MusicMood::Calm => "спокойно",
        MusicMood::Groove => "грув",
        MusicMood::Buildup => "билдап",
        MusicMood::Drop => "дроп",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_pack_roundtrip_and_reactivity_clamp() {
        let raw = r#"{
            "name": "Acid CRT",
            "skin": "retrocrt",
            "mode": "chladni",
            "palette": "cyberpunk",
            "atmosphere_fx": false,
            "reactivity": { "kick_scale": 9.0, "snare_ripple": -1.0, "hihat_spark": 1.4 }
        }"#;
        let mut pack: ScenePack = serde_json::from_str(raw).unwrap();
        pack.reactivity = pack.reactivity.clamped();
        assert_eq!(pack.name, "Acid CRT");
        assert_eq!(pack.skin, Some(DesignSkin::RetroCrt));
        assert_eq!(pack.mode, Some(VizMode::Chladni));
        assert_eq!(pack.palette, Some(PaletteKind::Cyberpunk));
        assert_eq!(pack.atmosphere_fx, Some(false));
        assert!((pack.reactivity.kick_scale - 2.5).abs() < 1e-4);
        assert!((pack.reactivity.snare_ripple - 0.0).abs() < 1e-4);
        assert!((pack.reactivity.hihat_spark - 1.4).abs() < 1e-4);
        assert!((pack.reactivity.drop_flash - 1.0).abs() < 1e-4);
    }

    #[test]
    fn load_theme_packs_skips_invalid_json() {
        let dir = env::temp_dir().join(format!("pulsescope_themes_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("broken.json"), "{ not json").unwrap();
        fs::write(dir.join("valid.json"), r#"{"mode":"horizon"}"#).unwrap();

        let packs = load_theme_packs_from(&dir);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].name, "valid");
        assert_eq!(packs[0].mode, Some(VizMode::Horizon));
    }

    #[test]
    fn adaptive_mode_maps_energy_classes() {
        assert_eq!(
            select_adaptive_mode(0, MusicMood::Calm, VizMode::Bars, 0.15, AdaptivePool::All, 0),
            VizMode::Horizon
        );
        assert_eq!(
            select_adaptive_mode(0, MusicMood::Calm, VizMode::Bars, 0.15, AdaptivePool::All, 1),
            VizMode::Particles
        );
        assert_eq!(
            select_adaptive_mode(2, MusicMood::Drop, VizMode::Bars, 0.90, AdaptivePool::All, 0),
            VizMode::Ferrofluid
        );
        assert_eq!(
            select_adaptive_mode(2, MusicMood::Drop, VizMode::Bars, 0.90, AdaptivePool::Classic, 1),
            VizMode::Bars
        );
        assert_eq!(
            select_adaptive_mode(2, MusicMood::Buildup, VizMode::Bars, 0.65, AdaptivePool::Modern, 0),
            VizMode::Chladni
        );
        assert_eq!(
            select_adaptive_mode(1, MusicMood::Groove, VizMode::Mirror, 0.50, AdaptivePool::Classic, 0),
            VizMode::Mirror
        );
    }
}
