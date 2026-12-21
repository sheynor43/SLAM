//! Data for reviewing a local score, built from the finished attempt on the loader thread.

use serde::{Deserialize, Serialize};
use slam_osu::hit_events::{UnstableRate, average_hit_error, median_hit_error};
use slam_osu::judgement::{HitResult, Judgement};
use slam_osu::objects::{NestedKind, OBJECT_RADIUS, OsuHitObjectKind};
use slam_osu::replay::{Actions, InputFrame, ReplayInput};
use slam_osu::stars::{CALCULATOR_VERSION, PerformanceBreakdown, performance_from_bytes};
use slam_osu::{Beatmap, Vec2};
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::replays::ReplayJob;

/// A score's analysis from ADR-0247. All times are in gameplay milliseconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    pub rate: f64,
    pub playable: [f64; 2],
    /// CS, AR, OD and HP as displayed with mods.
    pub difficulty: [f32; 4],
    /// Great, ok, meh and miss half-windows, in that order.
    pub hit_windows: [f64; 4],
    /// Each pair is judgement time and hit offset (negative means early), in judgement order.
    pub timings: Vec<[f64; 2]>,
    pub average_error: Option<f64>,
    pub median_error: Option<f64>,
    pub unstable_rate: Option<f64>,
    pub health: Vec<f32>,
    /// Percent bins of all counted misses, including those past the detailed list's cap.
    pub miss_progress: Vec<u8>,
    /// Percent bins of missed large slider ticks (combo-bearing slider parts).
    pub slider_break_progress: Vec<u8>,
    pub combo_breaks: u32,
    pub slider_ends_missed: u32,
    /// Stable's K1, K2, M1, M2, then lazer's left, right and smoke action counters.
    pub key_counts: [u32; slam_play::key_overlay::SLOTS],
    pub misses: Vec<Miss>,
    pub pp: Option<Performance>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Performance {
    pub calculator: String,
    pub stars: f64,
    pub total: f64,
    pub aim: f64,
    pub speed: f64,
    pub accuracy: f64,
    pub flashlight: f64,
    pub full_combo: f64,
}

impl From<PerformanceBreakdown> for Performance {
    fn from(pp: PerformanceBreakdown) -> Self {
        Self {
            calculator: CALCULATOR_VERSION.to_owned(),
            stars: pp.stars,
            total: pp.total,
            aim: pp.aim,
            speed: pp.speed,
            accuracy: pp.accuracy,
            flashlight: pp.flashlight,
            full_combo: pp.full_combo,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissKind {
    Circle,
    SliderHead,
    SliderPart,
    Slider,
    Spinner,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Miss {
    pub object: u32,
    pub nested: Option<u32>,
    pub kind: MissKind,
    pub judgement_time: f64,
    pub target_time: f64,
    pub position: [f32; 2],
    pub radius: f32,
    /// Judgement time relative to the target, if it has hit windows.
    pub offset: Option<f64>,
    /// Recorded trajectory and action state around the target. Missing when the replay's
    /// recording overflowed. The first sample provides the starting action state.
    pub trajectory: Option<Vec<CursorSample>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CursorSample {
    pub time: f64,
    pub position: [f32; 2],
    /// Held action bits: 1 = left, 2 = right, 4 = smoke.
    pub actions: u8,
    /// Actions newly pressed at this frame, in the same bit order.
    pub pressed: u8,
}

fn action_bits(actions: Actions) -> u8 {
    u8::from(actions.contains(Actions::LEFT))
        | (u8::from(actions.contains(Actions::RIGHT)) << 1)
        | (u8::from(actions.contains(Actions::SMOKE)) << 2)
}

impl Analysis {
    pub fn of(job: &ReplayJob) -> Self {
        let attempt = &job.attempt;
        let map = &job.beatmap.map;
        let rate = attempt.mods().true_gameplay_rate();
        let timings: Vec<_> = attempt
            .timed_hits()
            .iter()
            .map(|h| [h.time, h.offset])
            .collect();
        let offsets: Vec<_> = timings.iter().map(|t| t[1]).collect();
        let mut ur = UnstableRate::default();
        for &offset in &offsets {
            ur.push(offset, rate);
        }
        let health_graph = attempt.health_graph();
        let windows = attempt.hit_windows();
        let difficulty =
            slam_osu::statistics::adjusted_display_difficulty(map.difficulty, attempt.mods());
        // The replay's important frames can arrive at earlier times than a preceding frame.
        // Sort once with the same stable ordering used by replay playback.
        let frames = (!attempt.misses().is_empty())
            .then(|| {
                attempt
                    .frames()
                    .map(|frames| ReplayInput::new(frames.iter().copied()))
            })
            .flatten();
        // Like the rating worker (ADR-0135), a bad map must not take down the loader.
        let pp = match catch_unwind(AssertUnwindSafe(|| {
            performance_from_bytes(
                &job.beatmap.bytes,
                attempt.mods(),
                attempt.profile(),
                attempt.statistics(),
            )
        })) {
            Ok(Ok(breakdown)) => Some(breakdown.into()),
            Ok(Err(error)) => {
                tracing::warn!("attempt performance unavailable: {error}");
                None
            }
            Err(_) => {
                tracing::warn!("attempt performance calculation panicked");
                None
            }
        };
        Self {
            rate,
            playable: health_graph.bounds(),
            difficulty: [
                difficulty.circle_size,
                difficulty.approach_rate,
                difficulty.overall_difficulty,
                difficulty.drain_rate,
            ],
            hit_windows: [
                HitResult::Great,
                HitResult::Ok,
                HitResult::Meh,
                HitResult::Miss,
            ]
            .map(|r| windows.window_for(r)),
            timings,
            average_error: average_hit_error(&offsets),
            median_error: median_hit_error(&offsets),
            unstable_rate: ur.value(),
            health: health_graph.curve(),
            miss_progress: progress_bins(attempt.miss_progress()),
            slider_break_progress: progress_bins(attempt.slider_break_progress()),
            combo_breaks: attempt.combo_breaks(),
            slider_ends_missed: attempt.slider_ends_missed(),
            key_counts: attempt.key_counts(),
            misses: attempt
                .misses()
                .iter()
                .filter_map(|j| Miss::of(map, j, frames.as_ref().map(ReplayInput::frames), rate))
                .collect(),
            pp,
        }
    }
}

fn progress_bins(bins: [u64; 2]) -> Vec<u8> {
    (0..=100)
        .filter(|&i| bins[i as usize / 64] & (1 << (i % 64)) != 0)
        .collect()
}

impl Miss {
    fn of(
        map: &Beatmap,
        judgement: &Judgement,
        frames: Option<&[InputFrame]>,
        rate: f64,
    ) -> Option<Self> {
        let object = map.hit_objects.get(judgement.object.index as usize)?;
        let (kind, time, position, scale) = match (&object.kind, judgement.object.nested) {
            (OsuHitObjectKind::Circle, None) => (
                MissKind::Circle,
                object.start_time,
                object.stacked_position(),
                object.defaults.scale,
            ),
            (OsuHitObjectKind::Slider(slider), Some(index)) => {
                let part = slider.nested.get(index as usize)?;
                let kind = if part.kind == NestedKind::Head {
                    MissKind::SliderHead
                } else {
                    MissKind::SliderPart
                };
                (
                    kind,
                    part.start_time,
                    part.stacked_position(),
                    part.defaults.scale,
                )
            }
            (OsuHitObjectKind::Slider(_), None) => (
                MissKind::Slider,
                object.end_time(),
                object.stacked_end_position(),
                object.defaults.scale,
            ),
            (OsuHitObjectKind::Spinner(_), None) => (
                MissKind::Spinner,
                object.end_time(),
                object.stacked_position(),
                object.defaults.scale,
            ),
            _ => return None,
        };
        Some(Self {
            object: judgement.object.index,
            nested: judgement.object.nested,
            kind,
            judgement_time: judgement.time,
            target_time: time,
            position: point(position),
            radius: OBJECT_RADIUS * scale,
            offset: matches!(kind, MissKind::Circle | MissKind::SliderHead)
                .then_some(judgement.time - time),
            trajectory: frames.map(|frames| trajectory(frames, time, rate)),
        })
    }
}

fn point(position: Vec2) -> [f32; 2] {
    [position.x, position.y]
}

/// A window of replay frames, with adjacent samples for the held state and interpolation.
/// Downsample movement on the worker, preserving all recorded action transitions.
fn trajectory(frames: &[InputFrame], target: f64, rate: f64) -> Vec<CursorSample> {
    const HALF_WINDOW: f64 = 400.0;
    let interval = 1000.0 / 120.0 * rate;
    let start = frames
        .partition_point(|f| f.time < target - HALF_WINDOW)
        .saturating_sub(1);
    let end = (frames.partition_point(|f| f.time <= target + HALF_WINDOW) + 1).min(frames.len());
    let mut samples = Vec::new();
    let mut previous = start
        .checked_sub(1)
        .map_or(Actions::NONE, |i| frames[i].actions);
    for (i, &frame) in frames[start..end].iter().enumerate() {
        let sample = CursorSample {
            time: frame.time,
            position: point(frame.position),
            actions: action_bits(frame.actions),
            pressed: action_bits(frame.actions.difference(previous)),
        };
        previous = frame.actions;
        if i + start + 1 == end
            || samples.last().is_none_or(|last: &CursorSample| {
                last.actions != sample.actions || sample.time - last.time >= interval
            })
        {
            samples.push(sample);
        }
    }
    samples
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_osu::judgement::ObjectRef;

    #[test]
    fn dense_movement_is_sampled_but_all_action_transitions_are_kept() {
        let frames: Vec<_> = (0..1000)
            .map(|i| InputFrame {
                time: f64::from(i),
                position: Vec2::new(i as f32, 192.0),
                actions: if (500..502).contains(&i) {
                    Actions::LEFT
                } else {
                    Actions::NONE
                },
            })
            .collect();
        let samples = trajectory(&frames, 500.0, 1.0);
        assert_eq!(samples.first().unwrap().time, 99.0);
        assert_eq!(samples.last().unwrap().time, 901.0);
        assert!(samples.len() < 110);
        let press = samples
            .iter()
            .position(|sample| sample.actions == 1)
            .unwrap();
        assert_eq!(samples[press].time, 500.0);
        assert_eq!(samples[press].pressed, 1);
        assert_eq!(samples[press + 1].time, 502.0);
        assert_eq!(samples[press + 1].actions, 0);
        assert_eq!(samples[press + 1].pressed, 0);
        assert!(trajectory(&[], 500.0, 1.0).is_empty());
    }

    #[test]
    fn a_missed_circle_keeps_its_target_even_without_replay_frames() {
        let map = Beatmap::decode(
            b"osu file format v14\n[General]\nMode: 0\n[HitObjects]\n128,192,1000,1,0\n",
        )
        .unwrap();
        let judgement = Judgement {
            object: ObjectRef {
                index: 0,
                nested: None,
            },
            time: 1150.0,
            result: HitResult::Miss,
            max_result: HitResult::Great,
            keeps_combo: false,
        };
        let miss = Miss::of(&map, &judgement, None, 1.0).unwrap();
        assert_eq!(miss.kind, MissKind::Circle);
        assert_eq!(miss.position, [128.0, 192.0]);
        assert_eq!(miss.target_time, 1000.0);
        assert_eq!(miss.offset, Some(150.0));
        assert!(miss.radius > 0.0);
        assert!(miss.trajectory.is_none());
    }
}
