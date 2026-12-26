//! Wind Up, Wind Down and Adaptive Speed: mods whose speed changes during the play
//! (ADR-0301). The settings live here; the speed over the play is [`TimeRamp`] for Wind Up
//! and Wind Down and [`crate::adaptive_speed`] for Adaptive Speed.

use slam_formats::osr::SettingValue;

use super::RateChange;
use super::setting::{set_bindable_double, to_bool, to_f64};
use crate::beatmap::Beatmap;

/// Rates are kept to two decimals (`Precision = 0.01`).
const RATE_DECIMALS: u32 = 2;
/// One step of a rate setting.
const RATE_STEP: f64 = 0.01;

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModWindUp.cs (InitialRate, FinalRate)
/// Wind Up's `InitialRate`: default, minimum, maximum.
pub(crate) const WIND_UP_INITIAL: (f64, f64, f64) = (1.0, 0.5, 1.99);
/// Wind Up's `FinalRate`: default, minimum, maximum.
pub(crate) const WIND_UP_FINAL: (f64, f64, f64) = (1.5, 0.51, 2.0);
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModWindDown.cs (InitialRate, FinalRate)
/// Wind Down's `InitialRate`: default, minimum, maximum.
pub(crate) const WIND_DOWN_INITIAL: (f64, f64, f64) = (1.0, 0.51, 2.0);
/// Wind Down's `FinalRate`: default, minimum, maximum.
pub(crate) const WIND_DOWN_FINAL: (f64, f64, f64) = (0.75, 0.5, 1.99);
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (InitialRate)
/// Adaptive Speed's `InitialRate`: default, minimum, maximum.
pub(crate) const ADAPTIVE_INITIAL: (f64, f64, f64) = (1.0, 0.5, 2.0);

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs (FINAL_RATE_PROGRESS)
/// How far between the first object's start and the last object's end the final rate is
/// reached.
pub const FINAL_RATE_PROGRESS: f64 = 0.75;

/// Which way a time ramp goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RampKind {
    /// Wind Up: the final rate is above the initial one.
    Up,
    /// Wind Down: the final rate is below the initial one.
    Down,
}

/// The settings of Wind Up or Wind Down (lazer's `ModTimeRamp`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeRampSettings {
    /// Which mod it is: the bounds and the defaults differ.
    pub kind: RampKind,
    /// `initial_rate`: the speed at the start.
    pub initial_rate: f64,
    /// `final_rate`: the speed reached at three quarters of the play.
    pub final_rate: f64,
    /// `adjust_pitch`: the pitch moves with the speed (on by default).
    pub adjust_pitch: bool,
}

impl TimeRampSettings {
    /// The mod's defaults.
    pub fn new(kind: RampKind) -> TimeRampSettings {
        let (initial, last) = Self::bounds(kind);
        TimeRampSettings {
            kind,
            initial_rate: initial.0,
            final_rate: last.0,
            adjust_pitch: true,
        }
    }

    /// The `(default, minimum, maximum)` of the initial and the final rate.
    pub(crate) fn bounds(kind: RampKind) -> ((f64, f64, f64), (f64, f64, f64)) {
        match kind {
            RampKind::Up => (WIND_UP_INITIAL, WIND_UP_FINAL),
            RampKind::Down => (WIND_DOWN_INITIAL, WIND_DOWN_FINAL),
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModWindUp.cs (ModWindUp), ModWindDown.cs (ModWindDown)
    /// Sets `key` from `value` as lazer's bindables would; whether it was accepted. A rate
    /// that passes the other one moves it a step beyond, within its own bounds.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        let (initial, last) = Self::bounds(self.kind);
        let rate = |range: (f64, f64, f64)| {
            to_f64(value).and_then(|v| set_bindable_double(v, range.1, range.2, RATE_DECIMALS))
        };
        let clamp = |v: f64, range: (f64, f64, f64)| {
            set_bindable_double(v, range.1, range.2, RATE_DECIMALS).unwrap_or(range.0)
        };
        match key {
            "initial_rate" => rate(initial)
                .map(|v| {
                    self.initial_rate = v;
                    let passed = match self.kind {
                        RampKind::Up => v >= self.final_rate,
                        RampKind::Down => v <= self.final_rate,
                    };
                    if passed {
                        let step = match self.kind {
                            RampKind::Up => RATE_STEP,
                            RampKind::Down => -RATE_STEP,
                        };
                        self.final_rate = clamp(v + step, last);
                    }
                })
                .is_some(),
            "final_rate" => rate(last)
                .map(|v| {
                    self.final_rate = v;
                    let passed = match self.kind {
                        RampKind::Up => v <= self.initial_rate,
                        RampKind::Down => v >= self.initial_rate,
                    };
                    if passed {
                        let step = match self.kind {
                            RampKind::Up => -RATE_STEP,
                            RampKind::Down => RATE_STEP,
                        };
                        self.initial_rate = clamp(v + step, initial);
                    }
                })
                .is_some(),
            "adjust_pitch" => to_bool(value, true)
                .map(|v| self.adjust_pitch = v)
                .is_some(),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's declaration order.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        let (initial, last) = Self::bounds(self.kind);
        if !same_rate(self.initial_rate, initial.0) {
            push("initial_rate", SettingValue::Float(self.initial_rate));
        }
        if !same_rate(self.final_rate, last.0) {
            push("final_rate", SettingValue::Float(self.final_rate));
        }
        if !self.adjust_pitch {
            push("adjust_pitch", SettingValue::Bool(false));
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/RateAdjustModHelper.cs (ApplyToTrack)
    /// The track at `rate`: a frequency change with the pitch, a tempo change without.
    pub(crate) fn change_at(&self, rate: f64) -> RateChange {
        change_at(rate, self.adjust_pitch)
    }
}

/// The settings of Adaptive Speed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptiveSpeedSettings {
    /// `initial_rate`: the speed at the start.
    pub initial_rate: f64,
    /// `adjust_pitch`: the pitch moves with the speed (on by default).
    pub adjust_pitch: bool,
}

impl Default for AdaptiveSpeedSettings {
    fn default() -> AdaptiveSpeedSettings {
        AdaptiveSpeedSettings {
            initial_rate: ADAPTIVE_INITIAL.0,
            adjust_pitch: true,
        }
    }
}

impl AdaptiveSpeedSettings {
    /// Sets `key` from `value` as lazer's bindables would; whether it was accepted.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            "initial_rate" => to_f64(value)
                .and_then(|v| {
                    set_bindable_double(v, ADAPTIVE_INITIAL.1, ADAPTIVE_INITIAL.2, RATE_DECIMALS)
                })
                .map(|v| self.initial_rate = v)
                .is_some(),
            "adjust_pitch" => to_bool(value, true)
                .map(|v| self.adjust_pitch = v)
                .is_some(),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's declaration order.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        if !same_rate(self.initial_rate, ADAPTIVE_INITIAL.0) {
            push("initial_rate", SettingValue::Float(self.initial_rate));
        }
        if !self.adjust_pitch {
            push("adjust_pitch", SettingValue::Bool(false));
        }
    }

    /// The track at `rate`: a frequency change with the pitch, a tempo change without.
    pub(crate) fn change_at(&self, rate: f64) -> RateChange {
        change_at(rate, self.adjust_pitch)
    }
}

fn change_at(rate: f64, adjust_pitch: bool) -> RateChange {
    RateChange {
        rate,
        frequency: if adjust_pitch { rate } else { 1.0 },
    }
}

/// Whether two rates of two decimals are the same.
fn same_rate(a: f64, b: f64) -> bool {
    (a - b).abs() < RATE_STEP / 2.0
}

/// The speed of Wind Up or Wind Down over a beatmap (lazer's `ModTimeRamp` after
/// `ApplyToBeatmap`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeRamp {
    /// The speed at the start.
    pub initial_rate: f64,
    /// The speed from [`final_rate_time`](Self::final_rate_time) on.
    pub final_rate: f64,
    /// Where the speed starts to change: the first object's start time, ms.
    pub begin_ramp_time: f64,
    /// Where the final speed is reached, ms.
    pub final_rate_time: f64,
}

impl TimeRamp {
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs (ApplyToBeatmap)
    /// The ramp of `settings` over `beatmap`'s objects.
    pub fn new(settings: &TimeRampSettings, beatmap: &Beatmap) -> TimeRamp {
        let objects = &beatmap.hit_objects;
        let first_object_start = objects.first().map_or(0.0, |o| o.start_time);
        let last_object_end = objects
            .iter()
            .map(|o| o.end_time())
            .fold(f64::NEG_INFINITY, crate::dotnet::max);
        let last_object_end = if objects.is_empty() {
            0.0
        } else {
            last_object_end
        };
        TimeRamp {
            initial_rate: settings.initial_rate,
            final_rate: settings.final_rate,
            begin_ramp_time: first_object_start,
            final_rate_time: first_object_start
                + FINAL_RATE_PROGRESS * (last_object_end - first_object_start),
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs (ApplyToRate)
    /// The speed at gameplay `time`, rounded to two decimals as lazer's `SpeedChange` keeps it.
    pub fn rate_at(&self, time: f64) -> f64 {
        let amount = (time - self.begin_ramp_time)
            / crate::dotnet::max(1.0, self.final_rate_time - self.begin_ramp_time);
        let ramp = self.initial_rate
            + (self.final_rate - self.initial_rate) * crate::dotnet::clamp(amount, 0.0, 1.0);
        crate::dotnet::round_digits(ramp, RATE_DECIMALS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(v: f64) -> SettingValue {
        SettingValue::Float(v)
    }

    #[test]
    fn a_rate_that_passes_the_other_pushes_it_a_step_beyond() {
        let mut up = TimeRampSettings::new(RampKind::Up);
        assert!(up.set("initial_rate", &number(1.7)));
        assert_eq!((up.initial_rate, up.final_rate), (1.7, 1.71));
        assert!(up.set("final_rate", &number(1.5)));
        assert_eq!((up.initial_rate, up.final_rate), (1.49, 1.5));
        assert!(up.set("final_rate", &number(0.51)));
        assert_eq!((up.initial_rate, up.final_rate), (0.5, 0.51));
        // The maximum of the initial rate keeps it under the final one.
        assert!(up.set("initial_rate", &number(5.0)));
        assert_eq!((up.initial_rate, up.final_rate), (1.99, 2.0));

        let mut down = TimeRampSettings::new(RampKind::Down);
        assert!(down.set("final_rate", &number(1.2)));
        assert_eq!((down.initial_rate, down.final_rate), (1.21, 1.2));
        assert!(down.set("initial_rate", &number(0.6)));
        assert_eq!((down.initial_rate, down.final_rate), (0.6, 0.59));
    }

    #[test]
    fn only_settings_off_their_defaults_are_written() {
        fn written(
            push_settings: impl Fn(&mut dyn FnMut(&str, SettingValue)),
        ) -> Vec<(String, SettingValue)> {
            let mut written = Vec::new();
            push_settings(&mut |k: &str, v: SettingValue| written.push((k.to_owned(), v)));
            written
        }
        assert!(written(|p| TimeRampSettings::new(RampKind::Down).push_settings(p)).is_empty());
        assert!(written(|p| AdaptiveSpeedSettings::default().push_settings(p)).is_empty());
        let mut up = TimeRampSettings::new(RampKind::Up);
        up.set("final_rate", &number(1.75));
        up.set("adjust_pitch", &SettingValue::Bool(false));
        let written = written(|p| up.push_settings(p));
        assert_eq!(
            written,
            [
                ("final_rate".to_owned(), number(1.75)),
                ("adjust_pitch".to_owned(), SettingValue::Bool(false))
            ]
        );
    }

    #[test]
    fn the_ramp_runs_from_the_first_object_to_three_quarters_and_rounds() {
        let ramp = TimeRamp {
            initial_rate: 1.0,
            final_rate: 1.5,
            begin_ramp_time: 1000.0,
            final_rate_time: 1000.0 + 0.75 * 4000.0,
        };
        assert_eq!(ramp.rate_at(0.0), 1.0);
        assert_eq!(ramp.rate_at(1000.0), 1.0);
        assert_eq!(ramp.rate_at(2500.0), 1.25);
        assert_eq!(ramp.rate_at(2512.0), 1.25);
        assert_eq!(ramp.rate_at(2540.0), 1.26);
        assert_eq!(ramp.rate_at(4000.0), 1.5);
        assert_eq!(ramp.rate_at(1e9), 1.5);
    }
}
