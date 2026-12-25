//! Mods that move the drawable of an object about its position (ADR-0300): Transform brings
//! it in from an offset that turns from one object to the next, Wiggle jumps it about. The
//! drawable carries the circle's hit area, the slider's follow area and the spinner's centre
//! with it, so the rules and the drawing both take the position from here.

use slam_formats::osu::Vec2;

use crate::math;
use crate::mods::{Mod, ModSet};
use crate::net_random::NetRandom;
use crate::object_tween::in_out_sine;
use crate::objects::{OsuHitObject, OsuHitObjectKind};

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModWiggle.cs (wiggle_duration)
/// How long one jump of Wiggle takes, in ms.
const WIGGLE_DURATION: i32 = 100;

/// How a mod moves the drawables of top-level objects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjectMotion {
    /// Transform: objects come in from an offset over their preempt, `InOutSine`.
    Transform,
    /// Wiggle: objects jump to random points near their position, `strength` times 7
    /// osu!pixels away at most.
    Wiggle {
        /// The mod's `Strength`.
        strength: f64,
    },
}

/// The timing of an object whose drawable a motion moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTiming {
    /// The start time, in ms.
    pub start_time: f64,
    /// `TimePreempt`.
    pub time_preempt: f64,
    /// `TimeFadeIn`.
    pub time_fade_in: f64,
    /// The duration of a slider or spinner (`IHasDuration`), which Wiggle keeps jumping
    /// through; `None` for a circle.
    pub duration: Option<f64>,
}

impl MotionTiming {
    /// The timing of top-level `object`: a slider's `Duration` is its end time less its start,
    /// a spinner's is kept as read.
    pub fn of(object: &OsuHitObject) -> MotionTiming {
        MotionTiming {
            start_time: object.start_time,
            time_preempt: object.defaults.time_preempt,
            time_fade_in: object.defaults.time_fade_in,
            duration: match &object.kind {
                OsuHitObjectKind::Circle => None,
                OsuHitObjectKind::Slider(s) => Some(s.duration(object.start_time)),
                OsuHitObjectKind::Spinner(s) => Some(s.duration),
            },
        }
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTransform.cs (applyTransform)
/// How far Transform's angle turns at a state update of an object with `time_fade_in`, in
/// radians. Lazer turns it at every state update of a top-level object's drawable: when it
/// comes alive and when it is judged.
pub fn transform_turn(time_fade_in: f64) -> f32 {
    time_fade_in as f32 / 1000.0
}

impl ObjectMotion {
    /// The motion of `mods`, if they have a mod that moves objects. Transform and Wiggle
    /// exclude each other.
    pub fn for_mods(mods: &ModSet) -> Option<ObjectMotion> {
        mods.mods().iter().find_map(|m| match m {
            Mod::Transform => Some(ObjectMotion::Transform),
            Mod::Wiggle { strength } => Some(ObjectMotion::Wiggle {
                strength: *strength,
            }),
            _ => None,
        })
    }

    /// Where the drawable of a top-level object at `origin` (its stacked position) stands at
    /// `time`. `theta` is Transform's angle at the drawable's last state update.
    pub fn position(&self, timing: &MotionTiming, theta: f32, origin: Vec2, time: f64) -> Vec2 {
        match *self {
            ObjectMotion::Transform => transform_position(timing, theta, origin, time),
            ObjectMotion::Wiggle { strength } => wiggle_position(
                strength,
                timing.start_time,
                timing.time_preempt,
                timing.duration,
                origin,
                time,
            ),
        }
    }

    /// The offset at `time` of a nested drawable that a motion moves inside its slider: a
    /// slider head or tick with `start_time` and `time_preempt`. Wiggle jumps them on their
    /// own, through their preempt only; Transform leaves them.
    pub fn nested_offset(&self, start_time: f64, time_preempt: f64, time: f64) -> Vec2 {
        match *self {
            ObjectMotion::Transform => Vec2::ZERO,
            ObjectMotion::Wiggle { strength } => {
                wiggle_position(strength, start_time, time_preempt, None, Vec2::ZERO, time)
            }
        }
    }

    /// Whether the motion moves nested objects (Wiggle's heads and ticks).
    pub fn moves_nested(&self) -> bool {
        matches!(self, ObjectMotion::Wiggle { .. })
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTransform.cs (applyTransform)
// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt)
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/TransformCustom.cs (valueAt)
/// The drawable moves to the offset at 1 ms before its preempt and back over the preempt and
/// that millisecond, in `float` as the framework interpolates a `Vector2`.
fn transform_position(timing: &MotionTiming, theta: f32, origin: Vec2, time: f64) -> Vec2 {
    let appear_distance = (timing.time_preempt - timing.time_fade_in) as f32 / 2.0;
    let appear_offset = Vec2::new(math::cosf(theta), math::sinf(theta)) * appear_distance;
    let appear_time = timing.start_time - timing.time_preempt - 1.0;
    let move_duration = timing.time_preempt + 1.0;
    if time < appear_time {
        return origin;
    }
    if time >= appear_time + move_duration {
        return origin;
    }
    let from = origin + appear_offset;
    let current = (time - appear_time) as f32;
    let duration = move_duration as f32;
    if duration == 0.0 || current == 0.0 {
        return from;
    }
    let t = in_out_sine(f64::from(current / duration)) as f32;
    from + (origin - from) * t
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModWiggle.cs (drawableOnApplyCustomUpdateState, wiggle)
// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt)
/// A jump every 100 ms from the start of the preempt, as many as fit in the preempt
/// (truncated to whole milliseconds first), then for a slider or spinner as many from the
/// start as fit in its duration. Each `MoveTo` starts from where the last one ended, linear,
/// to a point the object's own `Random`, seeded by the truncated start time, picks around
/// `origin`. The drawable holds the last point between jumps and after them.
fn wiggle_position(
    strength: f64,
    start_time: f64,
    time_preempt: f64,
    duration: Option<f64>,
    origin: Vec2,
    time: f64,
) -> Vec2 {
    let preempt_jumps = time_preempt as i32 / WIGGLE_DURATION;
    let duration_jumps = duration.map_or(0, |d| (d / f64::from(WIGGLE_DURATION)) as i32);
    let mut random = NetRandom::new(start_time as i32);
    let mut from = origin;
    for k in 0..preempt_jumps.saturating_add(duration_jumps) {
        let begin = if k < preempt_jumps {
            start_time - time_preempt + f64::from(k * WIGGLE_DURATION)
        } else {
            start_time + f64::from((k - preempt_jumps) * WIGGLE_DURATION)
        };
        if time < begin {
            break;
        }
        let angle = (random.next_double() * 2.0 * std::f64::consts::PI) as f32;
        let distance = (random.next_double() * strength * 7.0) as f32;
        let to = Vec2::new(
            (f64::from(distance) * math::cos(f64::from(angle)) + f64::from(origin.x)) as f32,
            (f64::from(distance) * math::sin(f64::from(angle)) + f64::from(origin.y)) as f32,
        );
        if time >= begin + f64::from(WIGGLE_DURATION) {
            from = to;
            continue;
        }
        let current = (time - begin) as f32;
        if current == 0.0 {
            return from;
        }
        let t = current / WIGGLE_DURATION as f32;
        return from + (to - from) * t;
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;

    const CIRCLE: MotionTiming = MotionTiming {
        start_time: 1000.0,
        time_preempt: 600.0,
        time_fade_in: 400.0,
        duration: None,
    };

    #[test]
    fn transform_comes_in_from_its_angle() {
        let origin = Vec2::new(100.0, 100.0);
        let tr = ObjectMotion::Transform;
        // (600 - 400) / 2 = 100 osu!pixels away along the angle at the start.
        let at = tr.position(&CIRCLE, 0.0, origin, 399.0);
        assert_eq!(at, Vec2::new(200.0, 100.0));
        let at = tr.position(&CIRCLE, std::f32::consts::FRAC_PI_2, origin, 399.0);
        assert!((at.x - 100.0).abs() < 1e-4 && (at.y - 200.0).abs() < 1e-4);
        // Halfway through `InOutSine`, half the way; back on its position at the start time.
        let half = tr.position(&CIRCLE, 0.0, origin, 399.0 + 300.5);
        assert!((half.x - 150.0).abs() < 1e-3, "{half:?}");
        assert_eq!(tr.position(&CIRCLE, 0.0, origin, 1000.0), origin);
        assert_eq!(tr.position(&CIRCLE, 0.0, origin, 300.0), origin);
        assert_eq!(transform_turn(400.0), 0.4);
    }

    #[test]
    fn wiggle_jumps_from_point_to_point() {
        let origin = Vec2::new(256.0, 192.0);
        let wg = ObjectMotion::Wiggle { strength: 1.0 };
        let at = |time| wg.position(&CIRCLE, 0.0, origin, time);
        // Before the preempt it stands on its position.
        assert_eq!(at(399.0), origin);
        assert_eq!(at(400.0), origin);
        // Each jump ends within 7 osu!pixels, and the next starts from there.
        let first = at(500.0);
        assert!((first - origin).length() <= 7.0 + 1e-4 && first != origin);
        let halfway = at(550.0);
        let second = at(600.0);
        let mid = first + (second - first) * 0.5;
        assert!((halfway - mid).length() < 1e-4);
        // Six jumps fit in the preempt; a circle then holds the last point.
        assert_eq!(at(1000.0), at(5000.0));
        assert_ne!(at(900.0), at(1000.0));
        // The same start time gives the same jumps.
        let nested = wg.nested_offset(1000.0, 600.0, 700.0);
        assert!((nested - (at(700.0) - origin)).length() < 1e-4);
    }

    #[test]
    fn wiggle_keeps_jumping_through_a_duration() {
        let origin = Vec2::new(256.0, 192.0);
        let wg = ObjectMotion::Wiggle { strength: 2.0 };
        let spinner = MotionTiming {
            duration: Some(1000.0),
            ..CIRCLE
        };
        let at = |time| wg.position(&spinner, 0.0, origin, time);
        assert_ne!(at(1500.0), at(1600.0));
        assert!((at(1500.0) - origin).length() <= 14.0 + 1e-4);
        // Ten jumps fit in the duration, the last ending at its end.
        assert_eq!(at(2000.0), at(9000.0));
        // The preempt is truncated before it is divided: 450 ms gives four jumps, the last
        // ending 50 ms before the start.
        let short = MotionTiming {
            time_preempt: 450.0,
            ..CIRCLE
        };
        let at = |time| wg.position(&short, 0.0, origin, time);
        assert_eq!(at(950.0), at(1000.0));
    }
}
