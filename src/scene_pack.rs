use serde::{Deserialize, Serialize};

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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScenePreset {
    Calm,
    #[default]
    Balanced,
    Drive,
}

impl ScenePreset {
    pub const ALL: [ScenePreset; 3] = [Self::Calm, Self::Balanced, Self::Drive];

    pub fn label(self) -> &'static str {
        match self {
            Self::Calm => "Спокойно",
            Self::Balanced => "Баланс",
            Self::Drive => "Драйв",
        }
    }

    pub fn reactivity(self) -> SceneReactivity {
        match self {
            Self::Calm => SceneReactivity {
                kick_scale: 0.65,
                snare_ripple: 0.65,
                hihat_spark: 0.55,
                chord_hue_shift: 0.70,
                drop_flash: 0.45,
                atmosphere_intensity: 0.70,
            },
            Self::Balanced => SceneReactivity::default(),
            Self::Drive => SceneReactivity {
                kick_scale: 1.40,
                snare_ripple: 1.35,
                hihat_spark: 1.35,
                chord_hue_shift: 1.25,
                drop_flash: 1.45,
                atmosphere_intensity: 1.30,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_preset_scales_reactivity_monotonically() {
        let calm = ScenePreset::Calm.reactivity();
        let bal = ScenePreset::Balanced.reactivity();
        let drv = ScenePreset::Drive.reactivity();
        assert!(calm.kick_scale < bal.kick_scale && bal.kick_scale < drv.kick_scale);
        assert!(calm.drop_flash < bal.drop_flash && bal.drop_flash < drv.drop_flash);
        assert_eq!(bal, SceneReactivity::default());
    }
}
