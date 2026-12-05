//! Stable's score (ScoreV1), accuracy and rank, for the stable profile (ADR-0150).
//!
//! A circle, slider or spinner result adds its hit value (300, 100 or 50) and a combo bonus
//! scaled by the beatmap's difficulty multiplier and the mods' multiplier. A slider's parts
//! add flat points when hit (head, repeats and end 30, ticks 10), a spinner's spins 100 each
//! and its bonus spins 1100. Accuracy weighs 300s, 100s and 50s as 1, 1/3 and 1/6.

use crate::beatmap::{Beatmap, Difficulty};
use crate::judgement::{HitResult, Judgement, Statistics};
use crate::mods::{GameplayMod, ModSet};
use crate::objects::{NestedKind, OsuHitObjectKind};
use crate::scoring::ScoreRank;

/// The stable score of a play, built judgement by judgement.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreV1 {
    /// The beatmap's difficulty multiplier (`difficultyMultiplier`, 0..=7 or so).
    difficulty_multiplier: i32,
    /// The mods' multiplier.
    mod_multiplier: f64,
    /// Where each object's slider parts start in `part_points`.
    part_start: Vec<u32>,
    /// The points of each slider part when hit, in the order of `Slider::nested`.
    part_points: Vec<u8>,
    score: i64,
    statistics: Statistics,
}

impl ScoreV1 {
    /// The score of a play of `beatmap` with `mods`, before the first judgement.
    pub fn new(beatmap: &Beatmap, mods: &ModSet) -> ScoreV1 {
        let mut part_start = Vec::with_capacity(beatmap.hit_objects.len());
        let mut part_points = Vec::new();
        for object in &beatmap.hit_objects {
            // Part counts fit in a u32: they come from i32 spans and ticks.
            part_start.push(part_points.len() as u32);
            if let OsuHitObjectKind::Slider(slider) = &object.kind {
                part_points.extend(slider.nested.iter().map(|n| part_points_of(&n.kind)));
            }
        }
        ScoreV1 {
            difficulty_multiplier: difficulty_multiplier(beatmap),
            mod_multiplier: mod_multiplier(mods),
            part_start,
            part_points,
            score: 0,
            statistics: Statistics::default(),
        }
    }

    /// The beatmap's difficulty multiplier.
    pub fn difficulty_multiplier(&self) -> i32 {
        self.difficulty_multiplier
    }

    /// The mods' multiplier.
    pub fn mod_multiplier(&self) -> f64 {
        self.mod_multiplier
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuScore.cpp (addHitResult, addPoints)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (simulateHit)
    /// Applies a judgement of the stable profile's rules.
    pub fn apply(&mut self, judgement: &Judgement) {
        match judgement.object.nested {
            None => {
                let hit_value: i64 = match judgement.result {
                    HitResult::Great => 300,
                    HitResult::Ok => 100,
                    HitResult::Meh => 50,
                    _ => 0,
                };
                if hit_value > 0 {
                    // The combo before this result: for a slider, after its end. The bonus is
                    // `hitValue * comboMultiplier * difficultyMultiplier * modMultiplier / 25`
                    // in `double`, truncated: the stable corpus matches it exactly, while
                    // McOsu's truncation of the product before the division loses points.
                    let combo_multiplier = f64::from(self.statistics.combo.saturating_sub(1));
                    let bonus = hit_value as f64
                        * combo_multiplier
                        * f64::from(self.difficulty_multiplier)
                        * self.mod_multiplier
                        / 25.0;
                    self.score += hit_value + bonus as i64;
                }
            }
            Some(k) if judgement.result.is_hit() => {
                self.score += match judgement.result {
                    HitResult::SmallBonus => 100,
                    HitResult::LargeBonus => 1100,
                    _ => {
                        let start = self.part_start[judgement.object.index as usize] as usize;
                        self.part_points
                            .get(start + k as usize)
                            .map_or(0, |&p| i64::from(p))
                    }
                };
            }
            Some(_) => {}
        }
        self.statistics.apply_judgement(judgement);
    }

    /// The score so far.
    pub fn total_score(&self) -> i64 {
        self.score
    }

    /// The counts and combo so far.
    pub fn statistics(&self) -> &Statistics {
        &self.statistics
    }

    /// 300s, 100s, 50s and misses of the objects judged so far.
    fn counts(&self) -> [u32; 4] {
        [
            self.statistics.count(HitResult::Great),
            self.statistics.count(HitResult::Ok),
            self.statistics.count(HitResult::Meh),
            self.statistics.count(HitResult::Miss),
        ]
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuScore.cpp (calculateAccuracy)
    /// The accuracy so far, 0..=1; 1 before the first object is judged, as McOsu's live
    /// accuracy (its `calculateAccuracy` gives 0).
    pub fn accuracy(&self) -> f32 {
        let [n300, n100, n50, misses] = self.counts().map(|n| n as f32);
        let total_hit_points = n50 * (1.0 / 6.0) + n100 * (2.0 / 6.0) + n300;
        let total_num_hits = misses + n50 + n100 + n300;
        if total_num_hits > 0.0 {
            total_hit_points / total_num_hits
        } else {
            1.0
        }
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuScore.cpp (calculateGrade)
    /// The rank so far: by the share of 300s and 50s and the misses; Hidden or Flashlight
    /// make S and SS silver.
    pub fn rank(&self, mods: &ModSet) -> ScoreRank {
        let [n300, n100, n50, misses] = self.counts();
        let total_num_hits = (misses + n50 + n100 + n300) as f32;
        let (percent_300s, percent_50s) = if total_num_hits > 0.0 {
            (n300 as f32 / total_num_hits, n50 as f32 / total_num_hits)
        } else {
            (0.0, 0.0)
        };
        let silver = mods
            .mods()
            .iter()
            .any(|m| matches!(m.acronym(), "HD" | "FL"));
        let mut rank = ScoreRank::D;
        if percent_300s > 0.6 {
            rank = ScoreRank::C;
        }
        if (percent_300s > 0.7 && misses == 0) || percent_300s > 0.8 {
            rank = ScoreRank::B;
        }
        if (percent_300s > 0.8 && misses == 0) || percent_300s > 0.9 {
            rank = ScoreRank::A;
        }
        if percent_300s > 0.9 && percent_50s <= 0.01 && misses == 0 {
            rank = if silver { ScoreRank::SH } else { ScoreRank::S };
        }
        if misses == 0 && n50 == 0 && n100 == 0 {
            rank = if silver { ScoreRank::XH } else { ScoreRank::X };
        }
        rank
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (simulateHit)
/// The points of a slider part when hit.
fn part_points_of(kind: &NestedKind) -> u8 {
    match kind {
        NestedKind::Tick { .. } => 10,
        NestedKind::Head | NestedKind::Repeat { .. } | NestedKind::Tail { .. } => 30,
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (Simulate)
/// The beatmap's difficulty multiplier, from its difficulty without mods, its object count and
/// its drain length: whole seconds from the first object's start to the last one's, without
/// breaks.
pub fn difficulty_multiplier(beatmap: &Beatmap) -> i32 {
    let objects = &beatmap.hit_objects;
    let drain_length = match (objects.first(), objects.last()) {
        (Some(first), Some(last)) => {
            // `(int)Math.Round`: to even, saturating.
            let round = |t: f64| t.round_ties_even() as i64;
            let break_length: i64 = beatmap
                .breaks
                .iter()
                .map(|b| round(b.end) - round(b.start))
                .sum();
            // Integer division truncates toward zero, as C#'s.
            (round(last.start_time) - round(first.start_time) - break_length) / 1000
        }
        _ => 0,
    };
    // Object counts fit in an i64.
    peppy_stars(
        &beatmap.difficulty_without_mods,
        objects.len() as i64,
        drain_length,
    )
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/Legacy/LegacyRulesetExtensions.cs (CalculateDifficultyPeppyStars)
/// Lazer's `CalculateDifficultyPeppyStars`, which emulates stable's x87 arithmetic with
/// `decimal`: each setting goes `float` → `double` → `decimal` (15 significant digits), and
/// the sum is rounded to even. Here the sum is an exact fraction, which differs from
/// `decimal`'s 28 digits only on a tie.
fn peppy_stars(difficulty: &Difficulty, object_count: i64, drain_length: i64) -> i32 {
    // The settings as numerators over `SCALE`; the ratio over `drain_length` (or 1).
    let settings: i128 = [
        difficulty.drain_rate,
        difficulty.overall_difficulty,
        difficulty.circle_size,
    ]
    .map(|setting| scaled_decimal_of_f32(setting.clamp(-MAX_SETTING, MAX_SETTING)))
    .iter()
    .sum();
    // Counts beyond 32 bits cannot come from a beatmap.
    let drain_length = drain_length.clamp(-i64::from(i32::MAX), i64::from(i32::MAX));
    let object_count = object_count.clamp(0, i64::from(i32::MAX));
    let (ratio, ratio_denominator) = if drain_length != 0 {
        clamp_fraction(
            i128::from(object_count) * 8,
            i128::from(drain_length),
            0,
            16,
        )
    } else {
        (16, 1)
    };
    let numerator = settings * ratio_denominator + ratio * SCALE;
    let denominator = SCALE * ratio_denominator;
    // `sum / 38 * 5`.
    round_ties_even(numerator * 5, denominator * 38) as i32
}

/// The denominator of the settings: finer than their 15 significant digits for any setting
/// from 10^-6 on.
const SCALE: i128 = 10i128.pow(20);

/// The largest setting the arithmetic takes: lazer clamps settings to 0..=10, and a larger one
/// set in code is clamped to this so that the fractions cannot overflow.
const MAX_SETTING: f32 = 1.0e6;

/// `(decimal)(double)value`: the value with 15 significant digits, times [`SCALE`].
fn scaled_decimal_of_f32(value: f32) -> i128 {
    let value = f64::from(value);
    if value == 0.0 || !value.is_finite() {
        return 0;
    }
    // Scientific notation with 15 significant digits, correctly rounded.
    let text = format!("{value:.14e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: i128 = mantissa
        .chars()
        .filter(char::is_ascii_digit)
        .fold(0, |n, c| n * 10 + i128::from(c as u8 - b'0'));
    let digits = if mantissa.starts_with('-') {
        -digits
    } else {
        digits
    };
    // The mantissa has 14 digits after the point; the scale adds 20.
    let shift = exponent.parse::<i32>().unwrap_or(0) - 14 + 20;
    match shift {
        s if s >= 0 => digits * 10i128.pow(s as u32),
        // Below the scale (settings under 10^-6): truncated.
        s if s > -38 => digits / 10i128.pow((-s) as u32),
        _ => 0,
    }
}

/// A fraction clamped to `min..=max`.
fn clamp_fraction(n: i128, d: i128, min: i128, max: i128) -> (i128, i128) {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    if n < min * d {
        (min, 1)
    } else if n > max * d {
        (max, 1)
    } else {
        (n, d)
    }
}

/// `numerator / denominator` (denominator positive) rounded to the nearest whole number,
/// ties to even.
fn round_ties_even(numerator: i128, denominator: i128) -> i128 {
    let quotient = numerator.div_euclid(denominator);
    let twice_remainder = 2 * numerator.rem_euclid(denominator);
    if twice_remainder > denominator || (twice_remainder == denominator && quotient % 2 != 0) {
        quotient + 1
    } else {
        quotient
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (GetLegacyScoreMultiplier)
/// Stable's score multiplier of `mods`.
/// Applied in this order whatever the order of the mods, so that the product does not
/// depend on it.
pub fn mod_multiplier(mods: &ModSet) -> f64 {
    const MULTIPLIERS: [(&str, f64); 10] = [
        ("NF", 0.5),
        ("EZ", 0.5),
        ("HT", 0.3),
        ("DC", 0.3),
        ("HD", 1.06),
        ("HR", 1.06),
        ("DT", 1.12),
        ("NC", 1.12),
        ("FL", 1.12),
        ("SO", 0.9),
    ];
    let has = |acronym: &str| mods.mods().iter().any(|m| m.acronym() == acronym);
    if has("RX") || has("AP") {
        return 0.0;
    }
    MULTIPLIERS
        .iter()
        .filter(|(acronym, _)| has(acronym))
        .fold(1.0, |multiplier, (_, m)| multiplier * m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_has_15_significant_digits() {
        // 4.2f is 4.19999980926513671875.
        assert_eq!(scaled_decimal_of_f32(4.2), 419999980926514 * 10i128.pow(6));
        assert_eq!(scaled_decimal_of_f32(5.0), 5 * SCALE);
        assert_eq!(scaled_decimal_of_f32(0.0), 0);
    }

    #[test]
    fn rounding_is_to_even() {
        assert_eq!(round_ties_even(5, 2), 2);
        assert_eq!(round_ties_even(7, 2), 4);
        assert_eq!(round_ties_even(11, 4), 3);
        assert_eq!(round_ties_even(9, 4), 2);
    }

    #[test]
    fn peppy_stars_of_typical_settings() {
        let difficulty = |hp: f32, od: f32, cs: f32| Difficulty {
            drain_rate: hp,
            overall_difficulty: od,
            circle_size: cs,
            approach_rate: 5.0,
            slider_multiplier: 1.0,
            slider_tick_rate: 1.0,
        };
        // (5 + 5 + 4 + 16) / 38 * 5 = 3.95.
        assert_eq!(peppy_stars(&difficulty(5.0, 5.0, 4.0), 1000, 100), 4);
        // No drain length: the ratio is 16. (6 + 9 + 4 + 16) / 38 * 5 = 4.6.
        assert_eq!(peppy_stars(&difficulty(6.0, 9.0, 4.0), 10, 0), 5);
        // (2 + 2 + 2 + 1.6) / 38 * 5 = 1.0.
        assert_eq!(peppy_stars(&difficulty(2.0, 2.0, 2.0), 20, 100), 1);
    }

    fn judgement(
        index: u32,
        nested: Option<u32>,
        result: HitResult,
        keeps_combo: bool,
    ) -> Judgement {
        Judgement {
            object: crate::judgement::ObjectRef { index, nested },
            time: 0.0,
            result,
            max_result: result,
            keeps_combo,
        }
    }

    #[test]
    fn hits_score_their_value_and_a_combo_bonus() {
        // Three circles over 2 s at HP 5, OD 5, CS 4: (5 + 5 + 4 + 3 / 2 * 8) / 38 * 5 = 3.42.
        let text = "osu file format v14\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\n\
                    OverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1\n\n[TimingPoints]\n\
                    0,1000,4,2,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n200,100,2000,1,0\n\
                    100,100,3000,2,0,L|300:100,1,200\n";
        let map = Beatmap::from_file(slam_formats::osu::decode_str(text).unwrap().beatmap).unwrap();
        let mut v1 = ScoreV1::new(&map, &ModSet::default());
        assert_eq!(v1.difficulty_multiplier(), 3);
        v1.apply(&judgement(0, None, HitResult::Great, false));
        v1.apply(&judgement(1, None, HitResult::Great, false));
        assert_eq!(v1.total_score(), 600);
        // The slider: head (30), a tick (10), the end (30), each a combo; then its result,
        // with the combo of 5 before it: 300 + 300 * 4 * 3 / 25.
        v1.apply(&judgement(2, Some(0), HitResult::LargeTickHit, false));
        v1.apply(&judgement(2, Some(1), HitResult::LargeTickHit, false));
        v1.apply(&judgement(2, Some(2), HitResult::SliderTailHit, false));
        assert_eq!(v1.total_score(), 600 + 30 + 10 + 30);
        v1.apply(&judgement(2, None, HitResult::Great, true));
        assert_eq!(v1.total_score(), 670 + 300 + 144);
        assert_eq!(v1.statistics().combo, 5);
        assert_eq!(v1.accuracy(), 1.0);
        assert_eq!(v1.rank(&ModSet::default()), ScoreRank::X);

        // Spinner ticks: 100 a spin, 1100 a bonus spin, nothing missed; no combo.
        v1.apply(&judgement(2, Some(9), HitResult::SmallBonus, false));
        v1.apply(&judgement(2, Some(10), HitResult::LargeBonus, false));
        v1.apply(&judgement(2, Some(11), HitResult::IgnoreMiss, false));
        assert_eq!(v1.total_score(), 670 + 300 + 144 + 1200);
        assert_eq!(v1.statistics().combo, 5);
    }

    #[test]
    fn the_object_ratio_is_clamped_to_16() {
        let difficulty = Difficulty {
            drain_rate: 0.0,
            overall_difficulty: 0.0,
            circle_size: 0.0,
            approach_rate: 5.0,
            slider_multiplier: 1.0,
            slider_tick_rate: 1.0,
        };
        // 16 / 38 * 5 = 2.1; a negative drain length clamps the ratio to 0.
        assert_eq!(peppy_stars(&difficulty, 1000, 1), 2);
        assert_eq!(peppy_stars(&difficulty, 1000, -5), 0);
        // Settings set in code beyond the clamp do not overflow.
        let huge = Difficulty {
            drain_rate: 1.0e30,
            ..difficulty
        };
        assert!(peppy_stars(&huge, 1000, 100) > 0);
    }

    #[test]
    fn accuracy_and_rank_are_stables() {
        let text = "osu file format v14\n\n[HitObjects]\n100,100,1000,1,0\n";
        let map = Beatmap::from_file(slam_formats::osu::decode_str(text).unwrap().beatmap).unwrap();
        let mut v1 = ScoreV1::new(&map, &ModSet::default());
        for _ in 0..9 {
            v1.apply(&judgement(0, None, HitResult::Great, false));
        }
        v1.apply(&judgement(0, None, HitResult::Ok, false));
        // 90% 300s is not above 0.9: A.
        assert_eq!(v1.rank(&ModSet::default()), ScoreRank::A);
        assert!((v1.accuracy() - (9.0 + 1.0 / 3.0) / 10.0).abs() < 1e-6);
        v1.apply(&judgement(0, None, HitResult::Miss, false));
        assert_eq!(v1.statistics().combo, 0);
    }

    #[test]
    fn mod_multipliers_are_stables() {
        let set = |acronyms: &[&str]| {
            ModSet::new(
                acronyms
                    .iter()
                    .map(|a| crate::Mod::from_acronym(a))
                    .collect(),
            )
            .unwrap()
        };
        assert_eq!(mod_multiplier(&set(&[])), 1.0);
        assert_eq!(mod_multiplier(&set(&["HD", "HR"])), 1.06 * 1.06);
        assert_eq!(mod_multiplier(&set(&["DT"])), 1.12);
        assert_eq!(mod_multiplier(&set(&["NF"])), 0.5);
        assert_eq!(mod_multiplier(&set(&["RX"])), 0.0);
        // The order of the mods does not change the product.
        assert_eq!(
            mod_multiplier(&set(&["DT", "HD", "HR"])),
            mod_multiplier(&set(&["HR", "DT", "HD"]))
        );
    }
}
