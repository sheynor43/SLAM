//! Target Practice: the beatmap becomes circles on its beats, placed at random, with Sudden
//! Death's fail and a lower approach rate.

use slam_formats::osr::SettingValue;

use super::setting::{to_bool, to_i32};
use crate::Beatmap;
use crate::control_points::TimingPoint;
use crate::generation;
use crate::math;
use crate::net_random::NetRandom;
use crate::objects::{ComboInfo, ObjectDefaults, OsuHitObject, OsuHitObjectKind, PLAYFIELD_SIZE};
use crate::samples::{HitSample, SampleName};

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs
/// The jump distance of the circles of the last combo (`max_base_distance`).
const MAX_BASE_DISTANCE: f32 = 333.0;
/// The longest jump after the multipliers (`distance_cap`).
const DISTANCE_CAP: f32 = 380.0;
/// How far a circle near the edge turns towards the middle (`edge_rotation_multiplier`).
const EDGE_ROTATION: f32 = 0.75;
/// How many circles before one it must not overlap (`overlap_check_count`).
const OVERLAP_CHECK_COUNT: usize = 5;
/// The leniency of the timing comparisons, in ms (`timing_precision`).
const TIMING_PRECISION: f64 = 1.0;
/// How long a circle takes to lose its grey before its beat (`undim_duration`).
pub const UNDIM_DURATION: f64 = 96.0;
/// `HitObject.control_point_leniency`.
const CONTROL_POINT_LENIENCY: f64 = 1.0;

/// Target Practice's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetPracticeSettings {
    /// `seed`: the seed of the positions; a play without one picks one and keeps it.
    pub seed: Option<i32>,
    /// `metronome`: a metronome beat plays under the play.
    pub metronome: bool,
}

impl Default for TargetPracticeSettings {
    fn default() -> TargetPracticeSettings {
        TargetPracticeSettings {
            seed: None,
            metronome: true,
        }
    }
}

impl TargetPracticeSettings {
    /// Sets `key` from `value` as lazer's bindables would; whether it was accepted.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            "seed" => match value {
                SettingValue::Null => {
                    self.seed = None;
                    true
                }
                _ => to_i32(value).map(|v| self.seed = Some(v)).is_some(),
            },
            "metronome" => to_bool(value, true).map(|v| self.metronome = v).is_some(),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's declaration order.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        if let Some(seed) = self.seed {
            push("seed", SettingValue::Int(i64::from(seed)));
        }
        if !self.metronome {
            push("metronome", SettingValue::Bool(false));
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs (ApplyToBeatmap)
    /// Replaces the objects of `beatmap` with circles on its beats, picking a seed first if
    /// there is none.
    pub(super) fn apply(&mut self, beatmap: &mut Beatmap) {
        let seed = *self.seed.get_or_insert_with(super::random::fresh_seed);
        let mut random = NetRandom::new(seed);
        if beatmap.hit_objects.is_empty() {
            return;
        }
        let mut original = beatmap.hit_objects.clone();
        // `OrderBy` is stable; the objects are in start order already.
        original.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
        // Lazer applies the defaults to a new circle before setting its start time, so it
        // takes its kiai from the start of the beatmap.
        let defaults = ObjectDefaults::new(&beatmap.difficulty);
        let kiai = beatmap
            .control_points
            .effect_point_at(CONTROL_POINT_LENIENCY)
            .kiai;
        let mut circles: Vec<OsuHitObject> = beats(beatmap, &original)
            .into_iter()
            .map(|beat| OsuHitObject {
                start_time: beat,
                position: Default::default(),
                new_combo: false,
                combo_offset: 0,
                combo: ComboInfo::default(),
                stack_height: 0,
                defaults,
                samples: Vec::new(),
                kind: OsuHitObjectKind::Circle,
            })
            .collect();
        add_samples(&mut circles, &original);
        fix_combo_info(&mut circles, &original);
        place_circles(&mut circles, &mut random, kiai);
        beatmap.hit_objects = circles;
    }
}

/// `Precision.AlmostBigger` with the timing precision.
fn almost_bigger(a: f64, b: f64) -> bool {
    a > b - TIMING_PRECISION
}

/// `Precision.DefinitelyBigger` with the timing precision.
fn definitely_bigger(a: f64, b: f64) -> bool {
    a - TIMING_PRECISION > b
}

/// `Precision.AlmostEquals` with the timing precision.
fn almost_equals(a: f64, b: f64) -> bool {
    (a - b).abs() <= TIMING_PRECISION
}

/// The times of the beats to put circles on (`generateBeats`).
fn beats(beatmap: &Beatmap, original: &[OsuHitObject]) -> Vec<f64> {
    let start = beatmap.hit_objects[0].start_time;
    // `GetLastObjectTime`.
    let end = beatmap
        .hit_objects
        .iter()
        .map(OsuHitObject::end_time)
        .fold(f64::NEG_INFINITY, f64::max);
    let points = &beatmap.control_points;
    let mut beats: Vec<f64> = points
        .timing_points()
        .iter()
        .filter(|tp| !definitely_bigger(tp.time, end))
        .flat_map(|tp| beats_of(beatmap, tp, end))
        .filter(|&beat| almost_bigger(beat, start))
        .filter(|&beat| !inside_break(beatmap, original, beat))
        .collect();
    // Beats too close to the next one go (from timing point changes).
    for i in (0..beats.len().saturating_sub(1)).rev() {
        let beat = beats[i];
        let half = points.timing_point_at(beat).beat_length / 2.0;
        if !definitely_bigger(beats[i + 1] - beat, half) {
            beats.remove(i);
        }
    }
    beats
}

/// The beats of one timing point while it is the active one (`getBeatsForTimingPoint`).
fn beats_of(beatmap: &Beatmap, point: &TimingPoint, end: f64) -> Vec<f64> {
    let mut beats = Vec::new();
    let mut i = 0u32;
    let mut time = point.time;
    while !definitely_bigger(time, end) && beatmap.control_points.timing_point_at(time) == *point {
        beats.push(time.floor());
        i += 1;
        time = point.time + f64::from(i) * point.beat_length;
    }
    beats
}

/// Whether `time` is in a break, or after one but before the first object after it
/// (`isInsideBreakPeriod`).
fn inside_break(beatmap: &Beatmap, original: &[OsuHitObject], time: f64) -> bool {
    beatmap.breaks.iter().any(|b| {
        let first_after = original.iter().find(|o| almost_bigger(o.start_time, b.end));
        almost_bigger(time, b.start)
            // A break with no object after it does not end.
            && first_after.is_none_or(|o| definitely_bigger(o.start_time, time))
    })
}

/// The node of a slider at `since` ms after its start, if one is there (`nodeIndexFromTime`).
fn node_index(object: &OsuHitObject, since: f64) -> Option<usize> {
    let OsuHitObjectKind::Slider(slider) = &object.kind else {
        return None;
    };
    let duration = object.end_time() - object.start_time;
    let span = duration / f64::from(slider.span_count());
    let index = since / span;
    let rounded = index.round_ties_even();
    almost_equals(index, rounded).then_some(rounded as usize)
}

/// The samples of a circle or a slider node at `time` (`getSamplesAtTime`).
fn samples_at(original: &[OsuHitObject], time: f64) -> Option<Vec<HitSample>> {
    let object = original.iter().find(|o| {
        if almost_equals(time, o.start_time) {
            return true;
        }
        if !matches!(o.kind, OsuHitObjectKind::Slider(_)) {
            return false;
        }
        if !almost_bigger(time, o.start_time) || !almost_bigger(o.end_time(), time) {
            return false;
        }
        node_index(o, time - o.start_time).is_some()
    })?;
    Some(match &object.kind {
        // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs (getSamplesAtTime)
        // The node is held to the last one: a node at the very end can count one too many.
        OsuHitObjectKind::Slider(slider) => node_index(object, time - object.start_time)
            .and_then(|i| {
                slider
                    .node_samples
                    .get(i.min(slider.node_samples.len().saturating_sub(1)))
            })
            .cloned()
            .unwrap_or_else(|| object.samples.clone()),
        _ => object.samples.clone(),
    })
}

/// The object nearest in time to `time`, the earlier one on a tie (`getClosestHitObject`).
fn closest(original: &[OsuHitObject], time: f64) -> &OsuHitObject {
    let Some(preceding) = original.iter().rposition(|o| o.start_time < time) else {
        // Lazer reads out of range here; the beats never come before the first object.
        return &original[0];
    };
    if preceding == original.len() - 1 {
        return &original[preceding];
    }
    let next = &original[preceding + 1];
    if next.start_time - time < time - original[preceding].start_time {
        next
    } else {
        &original[preceding]
    }
}

/// Gives each circle the samples of a circle or node at its time, or else the nearest
/// object's samples without additions (`addHitSamples`).
fn add_samples(circles: &mut [OsuHitObject], original: &[OsuHitObject]) {
    for circle in circles {
        circle.samples = samples_at(original, circle.start_time).unwrap_or_else(|| {
            closest(original, circle.start_time)
                .samples
                .iter()
                .filter(|s| {
                    !matches!(
                        s.name,
                        SampleName::Whistle | SampleName::Finish | SampleName::Clap
                    )
                })
                .cloned()
                .collect()
        });
    }
}

/// Takes the combos from the original objects, then numbers them again (`fixComboInfo`).
fn fix_combo_info(circles: &mut [OsuHitObject], original: &[OsuHitObject]) {
    for circle in circles.iter_mut() {
        circle.combo.combo_index = original
            .iter()
            .rfind(|o| almost_bigger(circle.start_time, o.start_time))
            .map_or(0, |o| o.combo.combo_index);
    }
    // `GroupBy` in first appearance: the indices only rise, so the groups are runs.
    let mut group = -1;
    let mut last_key = None;
    let mut index_in_combo = 0;
    for i in 0..circles.len() {
        let key = circles[i].combo.combo_index;
        if last_key != Some(key) {
            group += 1;
            index_in_combo = 0;
            circles[i].new_combo = true;
            if i > 0 {
                circles[i - 1].combo.last_in_combo = true;
            }
            last_key = Some(key);
        }
        circles[i].combo.combo_index = group;
        circles[i].combo.index_in_current_combo = index_in_combo;
        index_in_combo += 1;
    }
    if let Some(last) = circles.last_mut() {
        last.combo.last_in_combo = true;
    }
}

/// `clampToPlayfield`.
fn clamp_to_playfield(circle: &mut OsuHitObject) {
    let radius = circle.defaults.radius() as f32;
    let mut p = circle.position;
    if p.y < radius {
        p.y = radius;
    } else if p.y > PLAYFIELD_SIZE.y - radius {
        p.y = PLAYFIELD_SIZE.y - radius;
    }
    if p.x < radius {
        p.x = radius;
    } else if p.x > PLAYFIELD_SIZE.x - radius {
        p.x = PLAYFIELD_SIZE.x - radius;
    }
    circle.position = p;
}

/// `mapRange`.
fn map_range(value: f32, from_low: f32, from_high: f32, to_low: f32, to_high: f32) -> f32 {
    (value - from_low) * (to_high - to_low) / (from_high - from_low) + to_low
}

/// Places the circles: each a jump from the last, longer in later combos, turning from the
/// edge and kept off the circles just before (`randomizeCirclePos`).
fn place_circles(circles: &mut [OsuHitObject], random: &mut NetRandom, kiai: bool) {
    if circles.is_empty() {
        return;
    }
    let mut next_single = |max: f32| (random.next_double() * f64::from(max)) as f32;
    let two_pi = std::f32::consts::PI * 2.0;
    let mut direction = two_pi * next_single(1.0);
    let max_combo_index = circles[circles.len() - 1].combo.combo_index;
    for i in 0..circles.len() {
        let last = if i == 0 {
            crate::Vec2::new(PLAYFIELD_SIZE.x / 2.0, PLAYFIELD_SIZE.y / 2.0)
        } else {
            circles[i - 1].position
        };
        let radius = circles[i].defaults.radius();
        let mut distance = if max_combo_index == 0 {
            radius as f32
        } else {
            map_range(
                circles[i].combo.combo_index as f32,
                0.0,
                max_combo_index as f32,
                radius as f32,
                MAX_BASE_DISTANCE,
            )
        };
        if circles[i].new_combo {
            distance *= 1.5;
        }
        if kiai {
            distance *= 1.2;
        }
        distance = crate::dotnet::min_f32(DISTANCE_CAP, distance);
        let preceding = i.saturating_sub(OVERLAP_CHECK_COUNT)..i;
        let mut tries = 0;
        loop {
            if tries > 0 {
                direction = two_pi * next_single(1.0);
            }
            let mut relative = crate::Vec2::new(
                distance * math::cosf(direction),
                distance * math::sinf(direction),
            );
            relative = generation::rotate_away_from_edge(last, relative, EDGE_ROTATION);
            direction = math::atan2f(relative.y, relative.x);
            circles[i].position = last + relative;
            clamp_to_playfield(&mut circles[i]);
            tries += 1;
            if tries % 10 == 0 {
                distance *= 0.9;
            }
            let target = circles[i].position;
            let overlaps = circles[preceding.clone()]
                .iter()
                .any(|h| f64::from(h.position.distance(target)) < radius * 2.0);
            if !(f64::from(distance) >= radius * 2.0 && overlaps) {
                break;
            }
        }
        if circles[i].combo.last_in_combo {
            direction = two_pi * next_single(1.0);
        } else {
            direction +=
                distance / DISTANCE_CAP * (next_single(1.0) * two_pi - std::f32::consts::PI);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_past_the_last_takes_the_last_nodes_samples() {
        let text = "osu file format v14\n\n[Difficulty]\nCircleSize:4\nApproachRate:9\n\
                    SliderMultiplier:1\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n\
                    [HitObjects]\n100,100,1000,6,0,L|300:100,2,200,2|8|4\n";
        let file = slam_formats::osu::decode_str(text).unwrap().beatmap;
        let map = Beatmap::from_file_with_mods::<super::super::Mod>(file, &mut []).unwrap();
        let mut objects = map.hit_objects.clone();
        let OsuHitObjectKind::Slider(slider) = &mut objects[0].kind else {
            unreachable!()
        };
        // Three nodes, but samples for two of them.
        let last = slider.node_samples[1].clone();
        slider.node_samples.truncate(2);
        let end = objects[0].end_time();
        assert_eq!(samples_at(&objects, end), Some(last));
    }
}
