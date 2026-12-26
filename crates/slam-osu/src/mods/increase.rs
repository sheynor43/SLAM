//! Settings and rules of the Difficulty Increase mods that came with the second page of the
//! mod panel (ADR-0300): Flashlight, Blinds, Strict Tracking and Accuracy Challenge.

use slam_formats::osr::SettingValue;

use super::setting::{
    set_bindable_double, set_bindable_float, set_bindable_step, to_bool, to_enum, to_f64,
};
use crate::dotnet;

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs
/// `FollowDelay` of Flashlight in milliseconds: default (and step), minimum, maximum.
pub(super) const FOLLOW_DELAY: (f64, f64, f64) = (120.0, 120.0, 1200.0);
/// `SizeMultiplier` of Flashlight: default, minimum, maximum.
pub(super) const SIZE_MULTIPLIER: (f32, f32, f32) = (1.0, 0.5, 2.0);
/// `Precision = 0.1` of `SizeMultiplier`, as decimal places.
pub(super) const SIZE_DECIMALS: u32 = 1;
/// `DefaultFlashlightSize` of osu!standard, in osu!pixels.
pub const FLASHLIGHT_SIZE: f32 = 125.0;

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAccuracyChallenge.cs
/// `MinimumAccuracy` of Accuracy Challenge: default, minimum, maximum.
pub(super) const MINIMUM_ACCURACY: (f64, f64, f64) = (0.9, 0.6, 0.999);
/// `Precision = 0.001` of `MinimumAccuracy`, as decimal places.
pub(super) const ACCURACY_DECIMALS: u32 = 3;

/// Settings of Flashlight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashlightSettings {
    /// `follow_delay`: milliseconds until the flashlight reaches the cursor.
    pub follow_delay: f64,
    /// `size_multiplier`: applied to the default flashlight size.
    pub size_multiplier: f32,
    /// `combo_based_size`: the flashlight shrinks as the combo grows.
    pub combo_based_size: bool,
}

impl Default for FlashlightSettings {
    fn default() -> FlashlightSettings {
        FlashlightSettings {
            follow_delay: FOLLOW_DELAY.0,
            size_multiplier: SIZE_MULTIPLIER.0,
            combo_based_size: true,
        }
    }
}

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAccuracyChallenge.cs (AccuracyMode)
/// The accuracy Accuracy Challenge watches (lazer's `AccuracyMode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AccuracyMode {
    /// The accuracy if every remaining judgement were perfect.
    #[default]
    MaximumAchievable,
    /// The accuracy of the judgements so far.
    Standard,
    /// A value without a name, which a score block can carry: lazer binds neither accuracy,
    /// so the play never fails on it.
    Undefined(i32),
}

/// The members of `AccuracyMode` as `Enum.Parse` sees them.
pub(super) const ACCURACY_MODE_NAMES: [(&str, i32); 2] =
    [("MaximumAchievable", 0), ("Standard", 1)];

impl AccuracyMode {
    /// The enum of a raw value.
    pub fn from_raw(value: i32) -> AccuracyMode {
        match value {
            0 => AccuracyMode::MaximumAchievable,
            1 => AccuracyMode::Standard,
            v => AccuracyMode::Undefined(v),
        }
    }

    /// The raw value, as lazer writes it into a score block.
    pub fn raw(self) -> i32 {
        match self {
            AccuracyMode::MaximumAchievable => 0,
            AccuracyMode::Standard => 1,
            AccuracyMode::Undefined(v) => v,
        }
    }
}

/// Settings of Accuracy Challenge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccuracyChallengeSettings {
    /// `minimum_accuracy`: the play fails below it.
    pub minimum_accuracy: f64,
    /// `accuracy_judge_mode`: which accuracy is compared.
    pub accuracy_judge_mode: AccuracyMode,
    /// `restart`: restart the beatmap on failing.
    pub restart: bool,
}

impl Default for AccuracyChallengeSettings {
    fn default() -> AccuracyChallengeSettings {
        AccuracyChallengeSettings {
            minimum_accuracy: MINIMUM_ACCURACY.0,
            accuracy_judge_mode: AccuracyMode::default(),
            restart: false,
        }
    }
}

// Ported from osu-framework 2026.1117.0: osu.Framework/Bindables/BindableNumber.cs (IsDefault)
/// `IsDefault` of a number with precision `precision`: within half of it.
fn is_default(value: f64, default: f64, precision: f64) -> bool {
    (value - default).abs() <= precision / 2.0
}

fn store<T>(slot: &mut T, new: Option<T>) -> bool {
    match new {
        Some(v) => {
            *slot = v;
            true
        }
        None => false,
    }
}

impl FlashlightSettings {
    /// [`super::Mod::set_setting`] for Flashlight.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            "follow_delay" => store(
                &mut self.follow_delay,
                to_f64(value).and_then(|v| {
                    set_bindable_step(v, FOLLOW_DELAY.1, FOLLOW_DELAY.2, FOLLOW_DELAY.0 as u64, 0)
                }),
            ),
            // `Convert.ChangeType` to `float` narrows the double.
            "size_multiplier" => store(
                &mut self.size_multiplier,
                to_f64(value).and_then(|v| {
                    set_bindable_float(
                        v as f32,
                        SIZE_MULTIPLIER.1,
                        SIZE_MULTIPLIER.2,
                        SIZE_DECIMALS,
                    )
                }),
            ),
            "combo_based_size" => store(&mut self.combo_based_size, to_bool(value, true)),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's reflection order (the osu! class declares
    /// all three).
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        if !is_default(self.follow_delay, FOLLOW_DELAY.0, FOLLOW_DELAY.0) {
            push("follow_delay", SettingValue::Float(self.follow_delay));
        }
        if !is_default(
            f64::from(self.size_multiplier),
            f64::from(SIZE_MULTIPLIER.0),
            f64::from(0.1f32),
        ) {
            push(
                "size_multiplier",
                SettingValue::Float(super::float_setting(self.size_multiplier)),
            );
        }
        if !self.combo_based_size {
            push("combo_based_size", SettingValue::Bool(false));
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs (flashlightMultiplier)
    pub(super) fn multiplier_v2(&self) -> f64 {
        // Multiplier of 1.2x, reduced by 0.02 per 0.1 increase in flashlight size.
        let mut value = dotnet::max(
            1.02,
            dotnet::min(1.2, 1.2 - 0.2 * f64::from(self.size_multiplier - 1.0)),
        );

        if !self.combo_based_size {
            value = 1.0 + (value - 1.0) / 5.0;
        }

        value
    }
}

impl AccuracyChallengeSettings {
    /// [`super::Mod::set_setting`] for Accuracy Challenge.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            "minimum_accuracy" => store(
                &mut self.minimum_accuracy,
                to_f64(value).and_then(|v| {
                    set_bindable_double(
                        v,
                        MINIMUM_ACCURACY.1,
                        MINIMUM_ACCURACY.2,
                        ACCURACY_DECIMALS,
                    )
                }),
            ),
            "accuracy_judge_mode" => store(
                &mut self.accuracy_judge_mode,
                to_enum(value, &ACCURACY_MODE_NAMES).map(AccuracyMode::from_raw),
            ),
            "restart" => store(&mut self.restart, to_bool(value, true)),
            _ => false,
        }
    }

    /// The settings off their defaults: the class's own, then the base class's.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        if !is_default(self.minimum_accuracy, MINIMUM_ACCURACY.0, 0.001) {
            push(
                "minimum_accuracy",
                SettingValue::Float(self.minimum_accuracy),
            );
        }
        if self.accuracy_judge_mode != AccuracyMode::default() {
            push(
                "accuracy_judge_mode",
                SettingValue::Int(i64::from(self.accuracy_judge_mode.raw())),
            );
        }
        if self.restart {
            push("restart", SettingValue::Bool(true));
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAccuracyChallenge.cs (ApplyToScoreProcessor)
    /// Whether the play fails at these accuracies: the watched one is below the minimum.
    pub fn fails(&self, accuracy: f64, maximum_accuracy: f64) -> bool {
        let current = match self.accuracy_judge_mode {
            AccuracyMode::Standard => accuracy,
            AccuracyMode::MaximumAchievable => maximum_accuracy,
            AccuracyMode::Undefined(_) => return false,
        };
        current < self.minimum_accuracy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_delay_rounds_to_its_step() {
        let mut f = FlashlightSettings::default();
        assert!(f.set("follow_delay", &SettingValue::Float(250.0)));
        assert_eq!(f.follow_delay, 240.0);
        // 180 / 120 = 1.5 rounds half to even.
        assert!(f.set("follow_delay", &SettingValue::Int(180)));
        assert_eq!(f.follow_delay, 240.0);
        assert!(f.set("follow_delay", &SettingValue::Int(300)));
        assert_eq!(f.follow_delay, 240.0);
        assert!(f.set("follow_delay", &SettingValue::Int(5000)));
        assert_eq!(f.follow_delay, 1200.0);
        assert!(f.set("follow_delay", &SettingValue::Int(0)));
        assert_eq!(f.follow_delay, 120.0);
    }

    #[test]
    fn size_multiplier_rounds_as_a_float() {
        let mut f = FlashlightSettings::default();
        assert!(f.set("size_multiplier", &SettingValue::Float(1.34)));
        assert_eq!(f.size_multiplier, 1.3);
        assert!(f.set("size_multiplier", &SettingValue::Float(0.1)));
        assert_eq!(f.size_multiplier, 0.5);
        assert!(!f.set("size_multiplier", &SettingValue::Null));
        assert_eq!(f.size_multiplier, 0.5);
    }

    #[test]
    fn flashlight_writes_only_changed_settings() {
        let mut out = Vec::new();
        let f = FlashlightSettings {
            follow_delay: 240.0,
            size_multiplier: 1.5,
            combo_based_size: false,
        };
        f.push_settings(&mut |k, v| out.push((k.to_owned(), v)));
        assert_eq!(
            out,
            vec![
                ("follow_delay".to_owned(), SettingValue::Float(240.0)),
                ("size_multiplier".to_owned(), SettingValue::Float(1.5)),
                ("combo_based_size".to_owned(), SettingValue::Bool(false)),
            ]
        );
        out.clear();
        FlashlightSettings::default().push_settings(&mut |k, v| out.push((k.to_owned(), v)));
        assert!(out.is_empty());
    }

    #[test]
    fn flashlight_multiplier_matches_lazer() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(FlashlightSettings::default().multiplier_v2(), 1.2));
        let small = FlashlightSettings {
            size_multiplier: 0.5,
            ..Default::default()
        };
        assert!(close(small.multiplier_v2(), 1.2));
        let large = FlashlightSettings {
            size_multiplier: 2.0,
            ..Default::default()
        };
        assert!(close(large.multiplier_v2(), 1.02));
        let fixed = FlashlightSettings {
            combo_based_size: false,
            ..Default::default()
        };
        assert!(close(fixed.multiplier_v2(), 1.04));
    }

    #[test]
    fn accuracy_challenge_settings() {
        let mut a = AccuracyChallengeSettings::default();
        assert!(a.set("minimum_accuracy", &SettingValue::Float(0.9555)));
        assert_eq!(a.minimum_accuracy, 0.956);
        assert!(a.set("minimum_accuracy", &SettingValue::Float(1.0)));
        assert_eq!(a.minimum_accuracy, 0.999);
        assert!(a.set(
            "accuracy_judge_mode",
            &SettingValue::String("Standard".into())
        ));
        assert_eq!(a.accuracy_judge_mode, AccuracyMode::Standard);
        assert!(a.set("accuracy_judge_mode", &SettingValue::Int(7)));
        assert_eq!(a.accuracy_judge_mode, AccuracyMode::Undefined(7));
        assert!(!a.fails(0.0, 0.0));
        assert!(a.set("accuracy_judge_mode", &SettingValue::Int(1)));
        assert!(a.set("restart", &SettingValue::Bool(true)));

        let mut out = Vec::new();
        a.push_settings(&mut |k, v| out.push((k.to_owned(), v)));
        assert_eq!(
            out,
            vec![
                ("minimum_accuracy".to_owned(), SettingValue::Float(0.999)),
                ("accuracy_judge_mode".to_owned(), SettingValue::Int(1)),
                ("restart".to_owned(), SettingValue::Bool(true)),
            ]
        );
    }

    #[test]
    fn accuracy_challenge_watches_the_chosen_accuracy() {
        let max = AccuracyChallengeSettings::default();
        assert!(!max.fails(0.5, 0.95));
        assert!(max.fails(0.99, 0.89));
        let standard = AccuracyChallengeSettings {
            accuracy_judge_mode: AccuracyMode::Standard,
            ..Default::default()
        };
        assert!(standard.fails(0.89, 1.0));
        assert!(!standard.fails(0.9, 0.5));
    }
}
