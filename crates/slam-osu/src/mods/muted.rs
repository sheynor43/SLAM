//! Muted: the track and hit sounds fade as the combo builds (or, inverted, come in with it),
//! with a metronome beat in their place.

use slam_formats::osr::SettingValue;

use super::setting::{set_bindable_int, to_bool, to_i32};

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (MuteComboCount)
/// `MuteComboCount`: default and maximum; the minimum is 0, or 1 when muting is inverted.
const MUTE_COMBO_COUNT: (i32, i32) = (100, 500);
/// How long the volumes take to follow the combo, ms (`TransformBindableTo` duration).
pub const MUTED_VOLUME_DURATION: f64 = 500.0;
/// The volume both adjustments start at (`new BindableDouble(0.5)`).
pub const MUTED_START_VOLUME: f64 = 0.5;

/// Muted's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutedSettings {
    /// `inverse_muting`: the play starts muted and the volume rises with the combo.
    pub inverse_muting: bool,
    /// `enable_metronome`: a metronome beat plays, louder as the music fades.
    pub enable_metronome: bool,
    /// `mute_combo_count`: the combo at which the volumes reach their final level; 0 is
    /// always muted.
    pub mute_combo_count: i32,
    /// `affects_hit_sounds`: hit sounds fade with the track.
    pub affects_hit_sounds: bool,
}

impl Default for MutedSettings {
    fn default() -> MutedSettings {
        MutedSettings {
            inverse_muting: false,
            enable_metronome: true,
            mute_combo_count: MUTE_COMBO_COUNT.0,
            affects_hit_sounds: true,
        }
    }
}

impl MutedSettings {
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (ModMuted)
    /// The smallest combo count: inverted muting moves it to 1.
    fn min_combo_count(&self) -> i32 {
        i32::from(self.inverse_muting)
    }

    /// Sets `key` from `value` as lazer's bindables would; whether it was accepted. Turning
    /// inverted muting on raises the minimum combo count, which clamps the count.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            "inverse_muting" => to_bool(value, true)
                .map(|v| {
                    self.inverse_muting = v;
                    self.mute_combo_count = set_bindable_int(
                        self.mute_combo_count,
                        self.min_combo_count(),
                        MUTE_COMBO_COUNT.1,
                    );
                })
                .is_some(),
            "enable_metronome" => to_bool(value, true)
                .map(|v| self.enable_metronome = v)
                .is_some(),
            "mute_combo_count" => to_i32(value)
                .map(|v| {
                    self.mute_combo_count =
                        set_bindable_int(v, self.min_combo_count(), MUTE_COMBO_COUNT.1);
                })
                .is_some(),
            "affects_hit_sounds" => to_bool(value, true)
                .map(|v| self.affects_hit_sounds = v)
                .is_some(),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's declaration order.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        if self.inverse_muting {
            push("inverse_muting", SettingValue::Bool(true));
        }
        if !self.enable_metronome {
            push("enable_metronome", SettingValue::Bool(false));
        }
        if self.mute_combo_count != MUTE_COMBO_COUNT.0 {
            push(
                "mute_combo_count",
                SettingValue::Int(i64::from(self.mute_combo_count)),
            );
        }
        if !self.affects_hit_sounds {
            push("affects_hit_sounds", SettingValue::Bool(false));
        }
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModMuted.cs (ApplyToScoreProcessor)
    /// The volumes the track (and hit sounds) and the metronome go to at `combo`: lazer's
    /// `1 - dimFactor` and `dimFactor`, not clamped (the audio clamps them).
    pub fn volumes(&self, combo: u32) -> (f64, f64) {
        let mut dim = if self.mute_combo_count == 0 {
            1.0
        } else {
            f64::from(combo) / f64::from(self.mute_combo_count)
        };
        if self.inverse_muting {
            dim = 1.0 - dim;
        }
        (1.0 - dim, dim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_follow_lazer_bindables() {
        let mut m = MutedSettings::default();
        assert!(m.set("mute_combo_count", &SettingValue::Int(0)));
        assert_eq!(m.mute_combo_count, 0);
        // Inverted muting raises the minimum to 1, which clamps the count.
        assert!(m.set("inverse_muting", &SettingValue::Bool(true)));
        assert_eq!(m.mute_combo_count, 1);
        assert!(m.set("mute_combo_count", &SettingValue::Int(900)));
        assert_eq!(m.mute_combo_count, 500);
        let mut pushed = Vec::new();
        m.push_settings(&mut |k, v| pushed.push((k.to_owned(), v)));
        assert_eq!(
            pushed,
            [
                ("inverse_muting".to_owned(), SettingValue::Bool(true)),
                ("mute_combo_count".to_owned(), SettingValue::Int(500)),
            ]
        );
    }

    #[test]
    fn volumes_fade_with_the_combo() {
        let m = MutedSettings::default();
        assert_eq!(m.volumes(0), (1.0, 0.0));
        assert_eq!(m.volumes(50), (0.5, 0.5));
        // Past the count the track's volume goes below 0, for the audio to clamp.
        assert_eq!(m.volumes(200), (-1.0, 2.0));
        let inverse = MutedSettings {
            inverse_muting: true,
            ..m
        };
        assert_eq!(inverse.volumes(0), (0.0, 1.0));
        let always = MutedSettings {
            mute_combo_count: 0,
            ..m
        };
        assert_eq!(always.volumes(0), (0.0, 1.0));
    }
}
