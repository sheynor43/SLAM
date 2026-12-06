//! Stable's health (the stable profile, ADR-0150).
//!
//! Health runs from 0 to 200. Each judgement adds or takes health; the last object of a combo
//! adds a bonus by how the combo went (geki, katu or mu). Health drains over the drain periods
//! (from the first object's start to the last object's end, without breaks, and in a pause
//! between objects only shortly before the next one), at a quarter of the rate while a spinner
//! is on and at three quarters under Half Time. The drain rate and the multipliers of the gains
//! are searched once from the beatmap so that a perfect play keeps enough health. A play fails
//! only when a judgement leaves it without health.
//!
//! Stable's own code is not public; this follows danser-go's reconstruction of it.

use crate::beatmap::Beatmap;
use crate::difficulty::DifficultyRange;
use crate::judgement::{HitResult, Judgement, Target};
use crate::objects::{
    NestedKind, OsuHitObjectKind, STABLE_SPINNER_RPS_RANGE, stable_spinner_tick_at,
};

// Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (constants)
/// Full health.
pub(super) const MAX_HP: f64 = 200.0;
const HP_MU: f64 = 6.0;
const HP_KATU: f64 = 10.0;
const HP_GEKI: f64 = 14.0;
const HP_50: f64 = 0.4;
const HP_100: f64 = 2.2;
const HP_300: f64 = 6.0;
const HP_SLIDER_TICK: f64 = 3.0;
const HP_SLIDER_REPEAT: f64 = 4.0;
const HP_SPINNER_SPIN: f64 = 1.7;
const HP_SPINNER_BONUS: f64 = 2.0;

// Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (addResultInternal, CalculateRate)
/// Health lost on a missed slider head, tick, repeat or end.
const SLIDER_MISS: DifficultyRange = DifficultyRange::new(-4.0, -15.0, -28.0);
/// Health lost on a miss.
const MISS: DifficultyRange = DifficultyRange::new(-6.0, -25.0, -40.0);
/// Health a perfect play may never reach.
const LOWEST_HP_EVER: DifficultyRange = DifficultyRange::new(195.0, 160.0, 60.0);
/// Health a perfect play may reach at the end of a combo, at most twice.
const LOWEST_HP_COMBO_END: DifficultyRange = DifficultyRange::new(198.0, 170.0, 80.0);
/// Lowest health of a perfect play at its end.
const LOWEST_HP_END: DifficultyRange = DifficultyRange::new(198.0, 180.0, 80.0);
/// Health a perfect play must recover per object.
const HP_RECOVERY_AVAILABLE: DifficultyRange = DifficultyRange::new(8.0, 4.0, 0.0);

/// The drain rate the search starts from, in health per ms.
const INITIAL_DRAIN: f64 = 0.05;
/// The search gives up after this many rounds, keeping the last drain rate (it shrinks by at
/// least 4 % a round, so it is near 0 long before).
const MAX_SEARCH_ROUNDS: u32 = 10_000;

/// Health given back by Easy's extra lives, which it has two of.
pub(super) const EASY_RECOVERY: f64 = 0.8 * MAX_HP;

/// A top-level object, as stable's health sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StableObject {
    /// The next object starts a new combo, or this is the last object.
    last_in_combo: bool,
    /// Half spins a spinner needs; none for other objects.
    spinner_half_spins: Option<i32>,
}

/// The kinds of health change, as stable names them.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Gain {
    Miss,
    SliderMiss,
    Hit50,
    Hit100,
    Hit300,
    SliderTick,
    SliderRepeat,
    SpinnerSpin,
    SpinnerBonus,
}

/// The bonus at the end of a combo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ComboEnd {
    /// Every object a 300.
    Geki,
    /// No 50 or miss.
    Katu,
    /// Otherwise.
    Mu,
}

/// Stable's health state.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StableHealth {
    /// The HP drain rate setting.
    hp_setting: f64,
    /// Health drained per ms.
    passive_drain: f64,
    hp_multiplier_normal: f64,
    hp_multiplier_combo_end: f64,
    hp: f64,
    hp_uncapped: f64,
    /// When health drains, inclusive at both ends.
    drains: Vec<(f64, f64)>,
    /// When each spinner is on, inclusive, in start time order.
    spinners: Vec<(f64, f64)>,
    /// Half Time drains slower.
    half_time: bool,
    last_time: Option<f64>,
    objects: Vec<StableObject>,
    /// 100s and 50s or misses in the current combo.
    combo_katu: u32,
    combo_bad: u32,
    /// The spinner whose half spins are being counted and its last half spin given health.
    spinner: Option<(u32, i32)>,
}

impl StableHealth {
    /// Stable's health for `beatmap`, with its drain rate searched. `half_time`: Half Time or
    /// Daycore is on.
    pub(super) fn new(beatmap: &Beatmap, half_time: bool) -> StableHealth {
        let objects = &beatmap.hit_objects;
        let infos = objects
            .iter()
            .enumerate()
            .map(|(i, o)| StableObject {
                last_in_combo: objects.get(i + 1).is_none_or(|next| next.new_combo),
                spinner_half_spins: match &o.kind {
                    OsuHitObjectKind::Spinner(s) => Some(s.stable_half_spins_required),
                    _ => None,
                },
            })
            .collect();
        let spinners = objects
            .iter()
            .filter(|o| matches!(o.kind, OsuHitObjectKind::Spinner(_)))
            .map(|o| (o.start_time, o.end_time()))
            .collect();
        let mut health = StableHealth {
            hp_setting: f64::from(beatmap.difficulty.drain_rate),
            passive_drain: INITIAL_DRAIN,
            hp_multiplier_normal: 1.0,
            hp_multiplier_combo_end: 1.0,
            hp: MAX_HP,
            hp_uncapped: MAX_HP,
            drains: drain_periods(beatmap),
            spinners,
            half_time,
            last_time: None,
            objects: infos,
            combo_katu: 0,
            combo_bad: 0,
            spinner: None,
        };
        health.calculate_rate(beatmap);
        health.reset();
        health
    }

    /// The health, 0..=1.
    pub(super) fn health(&self) -> f64 {
        self.hp / MAX_HP
    }

    /// Sets the health, 0..=1 (clamped).
    pub(super) fn set_health(&mut self, health: f64) {
        self.hp = (health * MAX_HP).clamp(0.0, MAX_HP);
    }

    /// The drain rate, in health (0..=1) per ms.
    pub(super) fn drain_rate(&self) -> f64 {
        self.passive_drain / MAX_HP
    }

    /// The multiplier of health gains.
    pub(super) fn hp_multiplier_normal(&self) -> f64 {
        self.hp_multiplier_normal
    }

    fn reset(&mut self) {
        self.hp = MAX_HP;
        self.hp_uncapped = MAX_HP;
    }

    // Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (Increase)
    fn increase(&mut self, amount: f64) {
        self.hp_uncapped = f64::max(0.0, self.hp_uncapped + amount);
        self.hp = (self.hp + amount).clamp(0.0, MAX_HP);
    }

    // Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (addResultInternal)
    fn gain(&self, gain: Gain) -> f64 {
        let hp = self.hp_setting;
        let normal = self.hp_multiplier_normal;
        match gain {
            Gain::SliderMiss => SLIDER_MISS.value(hp),
            Gain::Miss => MISS.value(hp),
            Gain::Hit50 => normal * DifficultyRange::new(8.0 * HP_50, HP_50, HP_50).value(hp),
            Gain::Hit100 => normal * DifficultyRange::new(8.0 * HP_100, HP_100, HP_100).value(hp),
            Gain::Hit300 => normal * HP_300,
            Gain::SliderTick => normal * HP_SLIDER_TICK,
            Gain::SliderRepeat => normal * HP_SLIDER_REPEAT,
            Gain::SpinnerSpin => normal * HP_SPINNER_SPIN,
            Gain::SpinnerBonus => normal * HP_SPINNER_BONUS,
        }
    }

    fn combo_end_gain(&self, end: ComboEnd) -> f64 {
        self.hp_multiplier_combo_end
            * match end {
                ComboEnd::Geki => HP_GEKI,
                ComboEnd::Katu => HP_KATU,
                ComboEnd::Mu => HP_MU,
            }
    }

    // Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (Update, reducePassive)
    /// Drains health up to `time`, within the drain periods.
    pub(super) fn update(&mut self, time: f64) {
        if !time.is_finite() {
            return;
        }
        let last = self.last_time.replace(time).unwrap_or(time);
        // Stable updates every millisecond and drains the millisecond before each update in a
        // period, ends included: between sparser updates, the time within the periods drains.
        // The periods' starts and ends never decrease: only those ending after `last` and
        // starting by `time` count, found without walking them all.
        let first = self.drains.partition_point(|&(_, e)| e <= last);
        let drained: f64 = self.drains[first..]
            .iter()
            .take_while(|&&(s, _)| s - 1.0 < time)
            .map(|&(s, e)| f64::max(0.0, f64::min(time, e) - f64::max(last, s - 1.0)))
            .sum();
        if drained <= 0.0 {
            return;
        }
        // Whether a spinner is on is taken at the update.
        let spinner_active = self
            .spinners
            .iter()
            .take_while(|&&(s, _)| s <= time)
            .any(|&(s, e)| s <= time && time <= e);
        let mut scale = if spinner_active { 0.25 } else { 1.0 };
        if self.half_time {
            scale *= 0.75;
        }
        self.increase(-self.passive_drain * drained * scale);
    }

    // Ported from danser-go 7cd90328: app/rulesets/osu/ruleset.go (processGekiKatu)
    // Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (AddResult)
    /// Applies a judgement of `target`. Returns whether it leaves the play without health.
    pub(super) fn apply(&mut self, judgement: &Judgement, target: Target) -> bool {
        let index = judgement.object.index;
        let Some(&object) = self.objects.get(index as usize) else {
            return false;
        };
        let hit = judgement.result.is_hit();
        let amount = match (judgement.object.nested, target) {
            (Some(_), Target::SpinnerTick | Target::SpinnerBonusTick) => {
                // Missed ticks are the half spins a spinner had no time for: nothing.
                if !hit {
                    return false;
                }
                self.spinner_gain(index, object.spinner_half_spins.unwrap_or(0))
            }
            (Some(_), Target::SliderTick) if hit => self.gain(Gain::SliderTick),
            (Some(_), _) if hit => self.gain(Gain::SliderRepeat),
            (Some(_), _) => self.gain(Gain::SliderMiss),
            (None, _) => {
                match judgement.result {
                    HitResult::Ok => self.combo_katu += 1,
                    HitResult::Meh | HitResult::Miss => self.combo_bad += 1,
                    _ => {}
                }
                let base = match judgement.result {
                    HitResult::Great => self.gain(Gain::Hit300),
                    HitResult::Ok => self.gain(Gain::Hit100),
                    HitResult::Meh => self.gain(Gain::Hit50),
                    _ => self.gain(Gain::Miss),
                };
                let mut amount = base;
                if object.last_in_combo {
                    if hit {
                        let end = if self.combo_katu == 0 && self.combo_bad == 0 {
                            ComboEnd::Geki
                        } else if self.combo_bad == 0 {
                            ComboEnd::Katu
                        } else {
                            ComboEnd::Mu
                        };
                        amount += self.combo_end_gain(end);
                    }
                    self.combo_katu = 0;
                    self.combo_bad = 0;
                }
                amount
            }
        };
        self.increase(amount);
        self.hp <= 0.0
    }

    // Ported from danser-go 7cd90328: app/rulesets/osu/spinner.go (processStable: scoring)
    /// The health of the half spins up to the next scoring one of spinner `index`, which
    /// needs `required` half spins: every half spin from the second gives health, a bonus
    /// spin more. The half spins between ticks come with the next tick here.
    fn spinner_gain(&mut self, index: u32, required: i32) -> f64 {
        let mut half_spin = match self.spinner {
            Some((i, last)) if i == index => last,
            _ => 0,
        };
        let mut amount = 0.0;
        loop {
            half_spin += 1;
            match stable_spinner_tick_at(required, half_spin) {
                Some(true) => {
                    amount += self.gain(Gain::SpinnerBonus);
                    break;
                }
                Some(false) => {
                    amount += self.gain(Gain::SpinnerSpin);
                    break;
                }
                None if half_spin > 1 => amount += self.gain(Gain::SpinnerSpin),
                None => {}
            }
        }
        self.spinner = Some((index, half_spin));
        amount
    }

    // Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (CalculateRate)
    /// Searches the drain rate and the multipliers of the gains: a perfect play must stay
    /// above a lowest health at every object, end few combos low, end above a lowest health
    /// and recover enough health per object.
    fn calculate_rate(&mut self, beatmap: &Beatmap) {
        let objects = &beatmap.hit_objects;
        let Some(first) = objects.first() else {
            return;
        };
        let hp = self.hp_setting;
        let lowest_hp_ever = LOWEST_HP_EVER.value(hp);
        let lowest_hp_combo_end = LOWEST_HP_COMBO_END.value(hp);
        let lowest_hp_end = LOWEST_HP_END.value(hp);
        let hp_recovery_available = HP_RECOVERY_AVAILABLE.value(hp);
        let breaks = &beatmap.breaks;
        let old_breaks = beatmap.format_version < 8;
        // From the first object's appearance, as danser-go; the drain periods start at the
        // first object (see `drain_periods`).
        let first_drain = (first.start_time.trunc() - first.defaults.time_preempt.floor()).trunc();

        for _ in 0..MAX_SEARCH_ROUNDS {
            self.reset();
            // Whole milliseconds, as stable's `int`s.
            let mut last_time = first_drain;
            let mut fail = false;
            let mut break_number = 0;
            let mut combo_too_low = 0;

            for (i, o) in objects.iter().enumerate() {
                let mut break_time = 0.0;
                if let Some(b) = breaks.get(break_number)
                    && b.start >= last_time
                    && b.end <= o.start_time
                {
                    break_time = if old_breaks {
                        (b.end - b.start).trunc()
                    } else {
                        b.end.trunc() - last_time
                    };
                    break_number += 1;
                }
                self.increase(-self.passive_drain * (o.start_time - (last_time + break_time)));
                let end_time = o.end_time();
                last_time = end_time.trunc();

                if self.hp <= lowest_hp_ever {
                    fail = true;
                    self.passive_drain *= 0.96;
                    break;
                }

                let decrease = self.passive_drain * (end_time - o.start_time);
                let hp_under = f64::min(0.0, self.hp - decrease);
                self.increase(-decrease);

                match &o.kind {
                    OsuHitObjectKind::Slider(slider) => {
                        // The head, every repeat and the end.
                        let edges = slider
                            .nested
                            .iter()
                            .filter(|n| !matches!(n.kind, NestedKind::Tick { .. }))
                            .count();
                        let ticks = slider.nested.len() - edges;
                        for _ in 0..edges {
                            self.increase(self.gain(Gain::SliderRepeat));
                        }
                        for _ in 0..ticks {
                            self.increase(self.gain(Gain::SliderTick));
                        }
                    }
                    OsuHitObjectKind::Spinner(spinner) => {
                        let seconds = (spinner.end_time - o.start_time) / 1000.0;
                        let required = (seconds
                            * STABLE_SPINNER_RPS_RANGE
                                .value(f64::from(beatmap.difficulty.overall_difficulty)))
                            as i32;
                        for _ in 0..required.max(0) {
                            self.increase(self.gain(Gain::SpinnerSpin));
                        }
                    }
                    OsuHitObjectKind::Circle => {}
                }

                if hp_under < 0.0 && self.hp + hp_under <= lowest_hp_ever {
                    fail = true;
                    self.passive_drain *= 0.96;
                    break;
                }

                let last_in_combo = objects.get(i + 1).is_none_or(|next| next.new_combo);
                if last_in_combo {
                    self.increase(self.gain(Gain::Hit300) + self.combo_end_gain(ComboEnd::Geki));
                    if self.hp < lowest_hp_combo_end {
                        combo_too_low += 1;
                        if combo_too_low > 2 {
                            self.hp_multiplier_combo_end *= 1.07;
                            self.hp_multiplier_normal *= 1.03;
                            fail = true;
                            break;
                        }
                    }
                } else {
                    self.increase(self.gain(Gain::Hit300));
                }
            }

            if !fail && self.hp < lowest_hp_end {
                fail = true;
                self.passive_drain *= 0.94;
                self.hp_multiplier_combo_end *= 1.01;
                self.hp_multiplier_normal *= 1.01;
            }

            let recovery = (self.hp_uncapped - MAX_HP) / objects.len() as f64;
            if !fail && recovery < hp_recovery_available {
                fail = true;
                self.passive_drain *= 0.96;
                self.hp_multiplier_combo_end *= 1.02;
                self.hp_multiplier_normal *= 1.01;
            }

            if !fail {
                return;
            }
        }
    }
}

/// How long before an object a pause between objects drains, in its preempts: the drain stops
/// in a pause and starts again when the next object is due within this (ADR-0209).
const DRAIN_LEAD_PREEMPTS: f64 = 0.6;

// Ported from danser-go 7cd90328: app/rulesets/osu/healthprocessor.go (calculateDrainPeriods)
/// When health drains, in periods whose starts and ends never decrease: from the first
/// object's start to the last object's end, split at the breaks (for beatmaps before format
/// version 8, a period ends at the break's start) and at the pauses between objects, which
/// drain only from [`DRAIN_LEAD_PREEMPTS`] of the next object's preempt before its start
/// (ADR-0209).
///
/// danser-go starts at the first object's appearance and drains whole pauses; the life bar
/// graphs of the stable corpus are full until the first object (a map whose first object is at
/// 65 ms), as lazer starts draining, and stop draining in pauses (test maps with pauses of
/// 150 to 2500 ms at AR 6, 7 and 9). A break counts after the last object's end, as in
/// danser-go; a period and a pause reach the latest end of the objects so far.
fn drain_periods(beatmap: &Beatmap) -> Vec<(f64, f64)> {
    let objects = &beatmap.hit_objects;
    let Some(first) = objects.first() else {
        return Vec::new();
    };
    let breaks = &beatmap.breaks;
    let mut periods = Vec::with_capacity(breaks.len() + 1);
    let start = first.start_time.trunc();
    let mut drain_start = start;
    // danser-go's `lastDrainEnd`: the last object's end, which breaks are found after.
    let mut last_end = start;
    // The latest end so far, which a period reaches.
    let mut reach = start;
    let mut break_number = 0;
    for o in objects {
        if let Some(b) = breaks.get(break_number)
            && b.start >= last_end
            && b.end <= o.start_time
        {
            break_number += 1;
            let end = if beatmap.format_version < 8 {
                f64::max(b.start.trunc(), drain_start)
            } else {
                reach
            };
            periods.push((drain_start, end));
            drain_start = o.start_time.trunc();
            reach = drain_start;
        } else {
            let lead = (o.start_time - DRAIN_LEAD_PREEMPTS * o.defaults.time_preempt).trunc();
            if lead > reach {
                periods.push((drain_start, reach));
                drain_start = lead;
            }
        }
        last_end = o.end_time().trunc();
        reach = f64::max(reach, last_end);
    }
    periods.push((drain_start, reach));
    periods
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(text: &str) -> Beatmap {
        Beatmap::from_file(slam_formats::osu::decode_str(text).unwrap().beatmap).unwrap()
    }

    /// `update` finds the periods by their ends and stops at their starts: neither may
    /// decrease, whatever the breaks, the format version and overlapping objects.
    #[test]
    fn drain_periods_never_go_back() {
        let objects = "100,100,1000,6,0,L|520:100,1,420\n300,300,1500,1,0\n\
                       300,300,1500,1,0\n256,192,2000,12,0,9000\n100,100,9500,5,0\n\
                       100,100,12000,1,0\n100,100,16000,5,0\n100,100,16100,1,0\n";
        for version in [5, 7, 14] {
            let text = format!(
                "osu file format v{version}\n\n[Difficulty]\nHPDrainRate:5\n\
                 OverallDifficulty:5\nSliderMultiplier:1.4\n\n[Events]\n2,1200,1400\n\
                 2,12500,15500\n\n[TimingPoints]\n0,1000,4,2,0,100,1,0\n\n[HitObjects]\n\
                 {objects}"
            );
            let periods = drain_periods(&map(&text));
            assert!(periods.len() > 2, "v{version}: {periods:?}");
            for w in periods.windows(2) {
                assert!(
                    w[0].0 <= w[1].0 && w[0].1 <= w[1].1,
                    "v{version}: {periods:?}"
                );
            }
            assert!(
                periods.iter().all(|&(s, e)| s <= e),
                "v{version}: {periods:?}"
            );
        }
    }
}
