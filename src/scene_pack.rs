use crate::music_ai::MusicMood;
use crate::theme::{AdaptivePool, VizMode};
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

pub fn mode_in_pool(mode: VizMode, pool: AdaptivePool) -> bool {
    match pool {
        AdaptivePool::All => true,
        AdaptivePool::Classic => matches!(
            mode,
            VizMode::Bars | VizMode::Mirror | VizMode::Radial | VizMode::Particles
        ),
        AdaptivePool::Modern => {
            matches!(mode, VizMode::Ferrofluid | VizMode::Horizon | VizMode::Chladni)
        }
    }
}

fn pick_rotating(choices: &[VizMode], current: VizMode, variation: u8) -> VizMode {
    let idx = (variation as usize) % choices.len();
    let pick = choices[idx];
    if pick == current && choices.len() > 1 {
        choices[(idx + 1) % choices.len()]
    } else {
        pick
    }
}

/// Chooses a balanced visualizer mode for Adaptive Mood Director respecting the user's mode pool
/// and avoiding repeating `current` whenever the pool offers more than one option.
pub fn select_adaptive_mode(
    energy_class: u8,
    mood: MusicMood,
    current: VizMode,
    energy: f32,
    pool: AdaptivePool,
    variation: u8,
) -> VizMode {
    let choices: &[VizMode] = match pool {
        AdaptivePool::Classic => match mood {
            MusicMood::Calm => &[VizMode::Particles, VizMode::Mirror],
            MusicMood::Groove => &[VizMode::Mirror, VizMode::Bars, VizMode::Particles],
            MusicMood::Buildup => &[VizMode::Radial, VizMode::Mirror],
            MusicMood::Drop => &[VizMode::Bars, VizMode::Radial],
        },
        AdaptivePool::Modern => match mood {
            MusicMood::Calm => &[VizMode::Horizon, VizMode::Chladni],
            MusicMood::Groove => &[VizMode::Chladni, VizMode::Horizon],
            MusicMood::Buildup => &[VizMode::Chladni, VizMode::Ferrofluid],
            MusicMood::Drop => &[VizMode::Ferrofluid, VizMode::Horizon],
        },
        AdaptivePool::All => match mood {
            MusicMood::Calm => {
                if energy < 0.28 {
                    &[VizMode::Horizon, VizMode::Particles, VizMode::Mirror]
                } else {
                    &[VizMode::Mirror, VizMode::Horizon, VizMode::Particles]
                }
            }
            MusicMood::Groove => match energy_class {
                0 => &[VizMode::Mirror, VizMode::Particles],
                2 => &[VizMode::Bars, VizMode::Chladni, VizMode::Ferrofluid],
                _ => &[VizMode::Mirror, VizMode::Bars, VizMode::Particles],
            },
            MusicMood::Buildup => {
                if energy_class == 2 {
                    &[VizMode::Chladni, VizMode::Radial, VizMode::Ferrofluid]
                } else {
                    &[VizMode::Radial, VizMode::Chladni]
                }
            }
            MusicMood::Drop => &[VizMode::Ferrofluid, VizMode::Bars, VizMode::Radial],
        },
    };
    pick_rotating(choices, current, variation)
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
    fn mode_pool_membership_matches_groups() {
        for m in [
            VizMode::Bars,
            VizMode::Mirror,
            VizMode::Radial,
            VizMode::Particles,
        ] {
            assert!(mode_in_pool(m, AdaptivePool::Classic));
            assert!(!mode_in_pool(m, AdaptivePool::Modern));
            assert!(mode_in_pool(m, AdaptivePool::All));
        }
        for m in [VizMode::Ferrofluid, VizMode::Horizon, VizMode::Chladni] {
            assert!(mode_in_pool(m, AdaptivePool::Modern));
            assert!(!mode_in_pool(m, AdaptivePool::Classic));
            assert!(mode_in_pool(m, AdaptivePool::All));
        }
    }

    #[test]
    fn adaptive_mode_rotates_away_from_current_and_respects_pool() {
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
            select_adaptive_mode(2, MusicMood::Drop, VizMode::Bars, 0.90, AdaptivePool::Classic, 0),
            VizMode::Radial
        );
        assert_eq!(
            select_adaptive_mode(2, MusicMood::Buildup, VizMode::Bars, 0.65, AdaptivePool::Modern, 0),
            VizMode::Chladni
        );
        let next = select_adaptive_mode(1, MusicMood::Groove, VizMode::Mirror, 0.50, AdaptivePool::Classic, 0);
        assert_ne!(next, VizMode::Mirror);
        assert!(mode_in_pool(next, AdaptivePool::Classic));

        let modern_drop = select_adaptive_mode(2, MusicMood::Drop, VizMode::Ferrofluid, 0.90, AdaptivePool::Modern, 0);
        assert_ne!(modern_drop, VizMode::Ferrofluid);
        assert!(mode_in_pool(modern_drop, AdaptivePool::Modern));
    }
}
