//! Adaptive Speed's speed over a play (ADR-0301): every circle and slider head hit early
//! speeds the track up, every one hit late slows it down, a miss slows it by a fixed step.
//! The speed eases towards the average of the last eight such rates, more so the more
//! consistent they are.
//!
//! Built once per play; [`AdaptiveSpeed::judged`] and [`AdaptiveSpeed::update`] do not
//! allocate.

use crate::beatmap::Beatmap;
use crate::judgement::{Judgement, ObjectRef};
use crate::mods::AdaptiveSpeedSettings;
use crate::objects::{NestedKind, OsuHitObjectKind};

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (constants)
/// The slowest speed it reaches (`min_allowable_rate`).
pub const MIN_ALLOWABLE_RATE: f64 = 0.4;
/// The fastest speed it reaches (`max_allowable_rate`).
pub const MAX_ALLOWABLE_RATE: f64 = 2.5;
/// The most one hit can slow the speed by (`min_allowable_rate_change`).
const MIN_ALLOWABLE_RATE_CHANGE: f64 = 0.9;
/// The most one hit can speed it up by (`max_allowable_rate_change`).
const MAX_ALLOWABLE_RATE_CHANGE: f64 = 1.11;
/// The change a miss brings (`rate_change_on_miss`).
const RATE_CHANGE_ON_MISS: f64 = 0.95;
/// How many recent rates are averaged (`recent_rate_count`).
const RECENT_RATE_COUNT: usize = 8;
/// The speed's half time towards its target, ms of gameplay time (`DampContinuously` in
/// `Update`).
const DAMP_HALF_TIME: f64 = 50.0;

/// Adaptive Speed over one play.
#[derive(Debug, Clone)]
pub struct AdaptiveSpeed {
    initial_rate: f64,
    /// For each object of the beatmap, the end time of the part judged for the speed: a
    /// circle's start, a slider head's; NaN for spinners.
    own_end_times: Vec<f64>,
    /// For each object of the beatmap, the end time of the object hit before it that the
    /// rate of its judgement compares against: the latest end time of a circle or slider
    /// head before its own (or its head's); NaN where there is none or the object takes no
    /// part (spinners).
    preceding_end_times: Vec<f64>,
    /// For each object, the index of its slider head among its nested objects.
    heads: Vec<Option<u32>>,
    /// The most recent rates, oldest first.
    recent_rates: [f64; RECENT_RATE_COUNT],
    /// The rate the speed eases towards.
    target_rate: f64,
    /// The speed now (lazer's `SpeedChange`).
    speed_change: f64,
}

impl AdaptiveSpeed {
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (ApplyToBeatmap, getAllApplicableHitObjects)
    /// Adaptive Speed with `settings` over `beatmap`'s objects. Allocates.
    pub fn new(settings: &AdaptiveSpeedSettings, beatmap: &Beatmap) -> AdaptiveSpeed {
        // The objects with hit windows: circles and slider heads (sliders, their ticks,
        // repeats and tails, spinners and their ticks have none).
        let heads: Vec<Option<u32>> = beatmap
            .hit_objects
            .iter()
            .map(|o| match &o.kind {
                OsuHitObjectKind::Slider(slider) => slider
                    .nested
                    .iter()
                    .position(|n| matches!(n.kind, NestedKind::Head))
                    .map(|i| i as u32),
                _ => None,
            })
            .collect();
        let end_time = |index: usize| -> Option<f64> {
            let object = &beatmap.hit_objects[index];
            match &object.kind {
                OsuHitObjectKind::Circle => Some(object.start_time),
                OsuHitObjectKind::Slider(slider) => {
                    heads[index].map(|h| slider.nested[h as usize].start_time)
                }
                OsuHitObjectKind::Spinner(_) => None,
            }
        };
        let mut end_times: Vec<f64> = (0..beatmap.hit_objects.len())
            .filter_map(end_time)
            .collect();
        end_times.sort_by(|a, b| crate::dotnet::compare_f64(*a, *b));
        end_times.dedup();
        let own_end_times: Vec<f64> = (0..beatmap.hit_objects.len())
            .map(|index| end_time(index).unwrap_or(f64::NAN))
            .collect();
        let preceding_end_times = own_end_times
            .iter()
            .map(|&own| {
                if own.is_nan() {
                    return f64::NAN;
                }
                // The latest end time before the object's own.
                let before = end_times.partition_point(|&t| t < own);
                before.checked_sub(1).map_or(f64::NAN, |i| end_times[i])
            })
            .collect();
        let mut speed = AdaptiveSpeed {
            initial_rate: settings.initial_rate,
            own_end_times,
            preceding_end_times,
            heads,
            recent_rates: [settings.initial_rate; RECENT_RATE_COUNT],
            target_rate: settings.initial_rate,
            speed_change: settings.initial_rate,
        };
        speed.restart();
        speed
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (ApplyToTrack)
    /// Back to the start of a play: the initial rate everywhere.
    pub fn restart(&mut self) {
        let initial = self
            .initial_rate
            .clamp(MIN_ALLOWABLE_RATE, MAX_ALLOWABLE_RATE);
        self.recent_rates = [self.initial_rate; RECENT_RATE_COUNT];
        self.target_rate = self.initial_rate;
        self.speed_change = initial;
    }

    /// The speed now.
    pub fn rate(&self) -> f64 {
        self.speed_change
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (Update)
    /// Eases the speed towards its target over `elapsed` ms of gameplay time; returns it.
    pub fn update(&mut self, elapsed: f64) -> f64 {
        if elapsed > 0.0 {
            let eased = crate::object_pull::damp_continuously(
                self.speed_change,
                self.target_rate,
                DAMP_HALF_TIME,
                elapsed,
            );
            self.speed_change = eased.clamp(MIN_ALLOWABLE_RATE, MAX_ALLOWABLE_RATE);
        }
        self.speed_change
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (ApplyToDrawableHitObject, shouldProcessResult, getRelativeRateChange)
    /// Takes `judgement` into the recent rates if it is a circle's or a slider head's, counts
    /// towards the accuracy and has an object before it. Judgements are not reverted: a
    /// rewind starts the play over ([`restart`](Self::restart)).
    pub fn judged(&mut self, judgement: &Judgement) {
        if !judgement.result.affects_accuracy() {
            return;
        }
        let Some(own_end_time) = self.applicable_end_time(judgement.object) else {
            return;
        };
        let prev_end_time = self.preceding_end_times[judgement.object.index as usize];
        if prev_end_time.is_nan() {
            return;
        }
        let relative = if judgement.result.is_hit() {
            crate::dotnet::clamp(
                (own_end_time - prev_end_time) / (judgement.time - prev_end_time),
                MIN_ALLOWABLE_RATE_CHANGE,
                MAX_ALLOWABLE_RATE_CHANGE,
            )
        } else {
            RATE_CHANGE_ON_MISS
        };
        self.recent_rates.rotate_left(1);
        self.recent_rates[RECENT_RATE_COUNT - 1] = crate::dotnet::clamp(
            relative * self.speed_change,
            MIN_ALLOWABLE_RATE,
            MAX_ALLOWABLE_RATE,
        );
        self.update_target_rate();
    }

    /// The end time of the judged object if it takes part: a circle, or a slider's head.
    fn applicable_end_time(&self, object: ObjectRef) -> Option<f64> {
        let index = object.index as usize;
        let own = *self.own_end_times.get(index)?;
        let applicable = match (object.nested, self.heads[index]) {
            // A circle is judged as itself (a spinner has no end time here); a slider's own
            // judgement and its other parts take no part.
            (None, None) => true,
            (Some(nested), Some(head)) => nested == head,
            _ => false,
        };
        (applicable && !own.is_nan()).then_some(own)
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModAdaptiveSpeed.cs (updateTargetRate)
    fn update_target_rate(&mut self) {
        // How consistently the player hits early or late: 0 when half the recent rates rise
        // and half fall, the count less one when all go the same way.
        let mut consistency = 0i32;
        for i in 1..RECENT_RATE_COUNT {
            consistency += sign(self.recent_rates[i] - self.recent_rates[i - 1]);
        }
        let average = self.recent_rates.iter().sum::<f64>() / RECENT_RATE_COUNT as f64;
        let amount = f64::from(consistency.abs()) / (RECENT_RATE_COUNT as f64 - 1.0);
        self.target_rate = self.target_rate + (average - self.target_rate) * amount;
    }
}

/// .NET's `Math.Sign(double)` for a finite difference.
fn sign(v: f64) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::judgement::HitResult;

    /// Circles every 500 ms from 1000 ms on, then a slider at 5000 ms.
    fn beatmap() -> Beatmap {
        let mut text = String::from(
            "osu file format v14\n\n[Difficulty]\nOverallDifficulty:5\nSliderMultiplier:1.4\n\n\
             [TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n",
        );
        for i in 0..8 {
            text.push_str(&format!("100,100,{},1,0\n", 1000 + 500 * i));
        }
        text.push_str("100,100,5000,2,0,L|300:100,1,140\n");
        Beatmap::decode(text.as_bytes()).unwrap()
    }

    fn hit(index: u32, nested: Option<u32>, time: f64, result: HitResult) -> Judgement {
        Judgement {
            object: ObjectRef { index, nested },
            time,
            result,
            max_result: HitResult::Great,
            keeps_combo: false,
        }
    }

    #[test]
    fn early_hits_speed_it_up_and_misses_slow_it_down() {
        let map = beatmap();
        let mut speed = AdaptiveSpeed::new(&AdaptiveSpeedSettings::default(), &map);
        assert_eq!(speed.rate(), 1.0);
        // The first circle has nothing before it.
        speed.judged(&hit(0, None, 990.0, HitResult::Great));
        assert_eq!(speed.target_rate, 1.0);
        // Hit 50 ms early, 450 ms after the circle before: 500 / 450, held to 1.11.
        for i in 1..8 {
            speed.judged(&hit(
                i,
                None,
                1000.0 + 500.0 * f64::from(i) - 50.0,
                HitResult::Great,
            ));
        }
        assert_eq!(speed.recent_rates[7], 1.11);
        // With no update between the hits the speed stays at 1, so the rates are all 1.11:
        // one rise among them, and the target moves a seventh of the way each time.
        assert!(
            (1.03..1.05).contains(&speed.target_rate),
            "{}",
            speed.target_rate
        );
        // The speed eases towards it, half the way every 50 ms.
        let before = speed.rate();
        speed.update(50.0);
        let halfway = before + (speed.target_rate - before) / 2.0;
        assert!((speed.rate() - halfway).abs() < 1e-9);
        speed.update(10_000.0);
        assert!((speed.rate() - speed.target_rate).abs() < 1e-9);

        // A slider's own judgement and its tail take no part; its head does, missed.
        let target = speed.target_rate;
        speed.judged(&hit(8, None, 5300.0, HitResult::Miss));
        assert_eq!(speed.target_rate, target);
        speed.judged(&hit(8, Some(0), 5100.0, HitResult::Miss));
        assert!((speed.recent_rates[7] - 0.95 * speed.rate()).abs() < 1e-12);
        // One fall among the rates: a seventh of the way to their average, which the early
        // hits still hold above the target.
        let average = speed.recent_rates.iter().sum::<f64>() / 8.0;
        assert!((speed.target_rate - (target + (average - target) / 7.0)).abs() < 1e-12);

        // A new play starts from the initial rate.
        speed.restart();
        assert_eq!((speed.rate(), speed.target_rate), (1.0, 1.0));
        assert_eq!(speed.recent_rates, [1.0; RECENT_RATE_COUNT]);
    }
}
