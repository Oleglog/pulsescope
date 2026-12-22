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
