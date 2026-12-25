//! Mods that tween the drawable of a circle or slider over its preempt (ADR-0300): Target
//! Practice, Grow and Deflate scale it, Spin In spins and stretches it. The drawable's scale
//! and rotation move the area that takes presses with it, so the rules and the drawing both
//! take them from here.

use crate::math;
use crate::mods::{Mod, ModSet};

/// How a mod tweens the drawables of circles and sliders.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjectTween {
    /// Target Practice: circles grow linearly from half their size.
    TargetPractice,
    /// Grow or Deflate: circles and sliders scale from `start` to their size, `OutSine`.
    ScaleFrom(f32),
    /// Spin In: circles turn a full turn back and widen from a flat line, sliders grow from
    /// nothing, `InOutSine`.
    SpinIn,
}

/// The scale and rotation of a drawable about its origin: a circle's centre, a slider's head.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawableTransform {
    /// The scale along the drawable's own x and y axes.
    pub scale: [f32; 2],
    /// The rotation in degrees, clockwise on the screen.
    pub rotation: f32,
}

impl DrawableTransform {
    /// No scale and no rotation.
    pub const IDENTITY: DrawableTransform = DrawableTransform {
        scale: [1.0, 1.0],
        rotation: 0.0,
    };

    /// `inner` inside `self`: a child drawable with its own transform at the same origin.
    /// Only a uniform `self` composes exactly, which is the only kind the mods nest.
    pub fn around(&self, inner: DrawableTransform) -> DrawableTransform {
        DrawableTransform {
            scale: [
                self.scale[0] * inner.scale[0],
                self.scale[1] * inner.scale[1],
            ],
            rotation: self.rotation + inner.rotation,
        }
    }
}

/// What a tween applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweenTarget {
    /// A hit circle's drawable.
    Circle,
    /// A slider's drawable, which holds the head, the body and the rest.
    Slider,
    /// A slider head's own drawable, inside the slider's.
    SliderHead,
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (ApplyEasing)
fn out_sine(t: f64) -> f64 {
    math::sin(t * std::f64::consts::PI * 0.5)
}

pub(crate) fn in_out_sine(t: f64) -> f64 {
    0.5 - 0.5 * math::cos(std::f64::consts::PI * t)
}

// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt)
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/TransformCustom.cs (valueAt)
/// A component of a `Vector2` (`ScaleTo`) from `from` to `to` over `duration` from `start`,
/// eased: the framework interpolates a `Vector2` in `float`, from `float` times.
fn tween_float(
    time: f64,
    from: f32,
    to: f32,
    start: f64,
    duration: f64,
    easing: fn(f64) -> f64,
) -> f32 {
    if time < start {
        return from;
    }
    if time >= start + duration {
        return to;
    }
    let current = (time - start) as f32;
    let duration = duration as f32;
    if duration == 0.0 || current == 0.0 {
        return from;
    }
    let t = easing(f64::from(current / duration)) as f32;
    from + t * (to - from)
}

// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt)
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/TransformCustom.cs (valueAt)
/// A `float` property (`RotateTo`) from `from` to `to`: the framework interpolates it in
/// `double` and narrows the result.
fn tween_double(
    time: f64,
    from: f32,
    to: f32,
    start: f64,
    duration: f64,
    easing: fn(f64) -> f64,
) -> f32 {
    if time < start {
        return from;
    }
    if time >= start + duration {
        return to;
    }
    if from == to {
        return from;
    }
    let current = time - start;
    if current == 0.0 {
        return from;
    }
    if duration == 0.0 {
        return to;
    }
    let from = f64::from(from);
    (from + easing(current / duration) * (f64::from(to) - from)) as f32
}

impl ObjectTween {
    /// The tween of `mods`, if they have a mod that tweens objects. Target Practice goes with
    /// Grow or Deflate: lazer applies their transforms in the mods' order, and the later
    /// sequence on the scale replaces the earlier from the same start, so the last one counts.
    pub fn for_mods(mods: &ModSet) -> Option<ObjectTween> {
        mods.mods().iter().rev().find_map(|m| match m {
            Mod::TargetPractice(_) => Some(ObjectTween::TargetPractice),
            Mod::Grow { start_scale } | Mod::Deflate { start_scale } => {
                Some(ObjectTween::ScaleFrom(*start_scale))
            }
            Mod::SpinIn => Some(ObjectTween::SpinIn),
            _ => None,
        })
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModTargetPractice.cs (ApplyNormalVisibilityState)
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModObjectScaleTween.cs (applyCustomState)
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModSpinIn.cs (applyZoomState)
    /// The transform of `target`'s drawable at `time`, for an object whose preempt starts at
    /// `appear` and lasts `preempt`. The first object is spared by the caller.
    pub fn transform(
        &self,
        target: TweenTarget,
        appear: f64,
        preempt: f64,
        time: f64,
    ) -> DrawableTransform {
        use TweenTarget::*;
        let uniform = |scale: f32| DrawableTransform {
            scale: [scale, scale],
            rotation: 0.0,
        };
        match (*self, target) {
            (ObjectTween::TargetPractice, Circle) => {
                uniform(tween_float(time, 0.5, 1.0, appear, preempt, |t| t))
            }
            (ObjectTween::ScaleFrom(start), Circle | Slider) => {
                uniform(tween_float(time, start, 1.0, appear, preempt, out_sine))
            }
            (ObjectTween::SpinIn, Circle | SliderHead) => DrawableTransform {
                scale: [
                    tween_float(time, 2.0, 1.0, appear, preempt, in_out_sine),
                    tween_float(time, 0.0, 1.0, appear, preempt, in_out_sine),
                ],
                rotation: tween_double(time, 360.0, 0.0, appear, preempt, in_out_sine),
            },
            (ObjectTween::SpinIn, Slider) => {
                uniform(tween_float(time, 0.0, 1.0, appear, preempt, in_out_sine))
            }
            _ => DrawableTransform::IDENTITY,
        }
    }

    /// The transform of what takes a slider head's presses: the head inside its slider, both
    /// about the head's position.
    pub fn head_transform(&self, appear: f64, preempt: f64, time: f64) -> DrawableTransform {
        self.transform(TweenTarget::Slider, appear, preempt, time)
            .around(self.transform(TweenTarget::SliderHead, appear, preempt, time))
    }
}

impl DrawableTransform {
    /// `offset`, a point relative to the drawable's origin in its parent, in the drawable's
    /// own space: rotated back, then divided by the scale; `None` where the drawable is flat.
    pub fn to_local(&self, offset: [f32; 2]) -> Option<[f32; 2]> {
        let [sx, sy] = self.scale;
        if sx == 0.0 || sy == 0.0 {
            return None;
        }
        let [x, y] = offset;
        let (x, y) = if self.rotation == 0.0 {
            (x, y)
        } else {
            let radians = self.rotation.to_radians();
            let (sin, cos) = (math::sinf(radians), math::cosf(radians));
            (x * cos + y * sin, -x * sin + y * cos)
        };
        Some([x / sx, y / sy])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grow_eases_out_from_its_start() {
        let grow = ObjectTween::ScaleFrom(0.5);
        let at = |t| grow.transform(TweenTarget::Circle, 0.0, 1000.0, t).scale[0];
        assert_eq!(at(0.0), 0.5);
        assert!(at(500.0) > 0.75);
        assert_eq!(at(1000.0), 1.0);
        assert_eq!(at(2000.0), 1.0);
        // The head is only scaled by its slider.
        assert_eq!(
            grow.transform(TweenTarget::SliderHead, 0.0, 1000.0, 0.0),
            DrawableTransform::IDENTITY
        );
        assert_eq!(grow.head_transform(0.0, 1000.0, 0.0).scale, [0.5, 0.5]);
    }

    #[test]
    fn spin_in_starts_flat_and_turned() {
        let t = ObjectTween::SpinIn.transform(TweenTarget::Circle, 0.0, 1000.0, 0.0);
        assert_eq!(t.scale, [2.0, 0.0]);
        assert_eq!(t.rotation, 360.0);
        assert_eq!(t.to_local([1.0, 1.0]), None);
        let half = ObjectTween::SpinIn.transform(TweenTarget::Circle, 0.0, 1000.0, 500.0);
        assert!((half.scale[0] - 1.5).abs() < 1e-6 && (half.rotation - 180.0).abs() < 1e-4);
        // A slider head spins inside its growing slider.
        let head = ObjectTween::SpinIn.head_transform(0.0, 1000.0, 500.0);
        assert!((head.scale[0] - 0.75).abs() < 1e-6 && (head.scale[1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn to_local_undoes_the_rotation_and_the_scale() {
        let t = DrawableTransform {
            scale: [2.0, 1.0],
            rotation: 90.0,
        };
        // A quarter turn clockwise takes the local x axis to the parent's y axis.
        let [x, y] = t.to_local([0.0, 4.0]).unwrap();
        assert!((x - 2.0).abs() < 1e-5 && y.abs() < 1e-5);
    }
}
