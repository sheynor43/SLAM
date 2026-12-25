//! The state of one top-level object, and the area that takes presses for a circle or slider
//! head.

use slam_formats::osu::Vec2;

use crate::judgement::HitResult;
use crate::object_motion::{MotionTiming, ObjectMotion};
use crate::object_tween::TweenTarget;
use crate::objects::OBJECT_RADIUS;

/// Whether a press at `position` lands on a hit circle drawn at `centre` with `scale`.
///
/// Lazer's `HitReceptor` is a 128×128 box with a corner radius of 64 inside the circle's scale
/// container, so the test is a distance check in its unscaled local space. The playfield to
/// screen space round trip is not reproduced (ADR-0028).
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (HitReceptor)
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Containers/CompositeDrawable.cs (Contains, effectiveCornerRadius)
pub(super) fn hit_area_contains(centre: Vec2, scale: f32, position: Vec2) -> bool {
    const CORNER_EXPONENT: f32 = 2.0;
    let corner_radius = OBJECT_RADIUS * 0.8 * CORNER_EXPONENT / 2.0 + 0.2 * OBJECT_RADIUS;

    // The box shrunk by the corner radius is the single point at its centre.
    let local = (position - centre) / scale;
    // `MathF.Pow(d, 2)` is the correctly rounded square, so a product, not the platform's powf.
    let (dx, dy) = (local.x.abs(), local.y.abs());
    let distance = dx * dx + dy * dy;
    f64::from(distance) <= f64::from(corner_radius) * f64::from(corner_radius)
}

/// The type of a top-level object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Circle,
    /// A slider, with its index into `OsuRules::sliders`.
    Slider(usize),
    /// A spinner, with its index into `OsuRules::spinners`.
    Spinner(usize),
}

/// The state of one top-level object.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ObjectState {
    pub(super) start_time: f64,
    pub(super) end_time: f64,
    /// Lifetime start: the start time minus the preempt.
    pub(super) lifetime_start: f64,
    /// The earliest lifetime start of this object and every later one.
    pub(super) gate: f64,
    /// Stacked position: where the object is drawn.
    pub(super) position: Vec2,
    pub(super) scale: f32,
    pub(super) stack_height: i32,
    pub(super) kind: Kind,
    /// Whether the object itself is judged; a slider or spinner is judged after all its nested
    /// objects.
    pub(super) judged: bool,
    /// Lazer's `HitStateUpdateTime` once judged: the judgement time, clamped to the end of the
    /// object's windows.
    pub(super) hit_state_time: f64,
    /// The object's own result once judged.
    pub(super) result: Option<HitResult>,
    /// Lifetime end. Lazer's lifetime entry starts with the end of the miss window, so an
    /// object skipped over never comes alive; once alive and idle, its drawable keeps it alive
    /// indefinitely; a judgement sets the end of the judged transforms.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (OsuHitObjectLifetimeEntry)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (UpdateState)
    pub(super) lifetime_end: f64,
    /// The press nearest to the centre while the circle or slider head could be hit.
    pub(super) closest_press: Option<Vec2>,
    /// The tween of this circle's or slider's drawable, which moves its hit area with it.
    pub(super) tween: Option<crate::object_tween::ObjectTween>,
    /// Depth of this circle's or slider's drawable, which moves and scales its hit area.
    pub(super) depth: Option<crate::object_depth::ObjectDepth>,
    /// The timing a mod's motion of the drawable follows.
    pub(super) timing: MotionTiming,
    /// Whether the drawable has come alive: lazer applies its state then.
    pub(super) applied: bool,
    /// Transform's angle at the drawable's last state update.
    pub(super) motion_theta: f32,
    /// Where Magnetised or Repel has pulled the drawable of a circle or slider; `None`
    /// without them.
    pub(super) pulled: Option<Vec2>,
    /// Where Repel may move a slider and keep it in the playfield.
    pub(super) pull_bounds: Option<crate::generation::Bounds>,
}

impl ObjectState {
    /// Depth's pose of the drawable at `time`; `None` without it.
    pub(super) fn depth_pose(&self, time: f64) -> Option<crate::object_depth::DepthPose> {
        self.depth.map(|d| {
            d.pose(
                self.position,
                self.timing.start_time,
                self.timing.time_preempt,
                self.timing.duration,
                time,
            )
        })
    }

    /// Where the drawable stands at `time`: its stacked position, which `motion` or Depth
    /// moves.
    pub(super) fn drawn_position(&self, motion: Option<ObjectMotion>, time: f64) -> Vec2 {
        if let Some(pulled) = self.pulled {
            return pulled;
        }
        if let Some(pose) = self.depth_pose(time) {
            return pose.position;
        }
        motion.map_or(self.position, |m| {
            m.position(&self.timing, self.motion_theta, self.position, time)
        })
    }

    /// Where Magnetised or Repel has pulled the drawable from its position.
    pub(super) fn pull_offset(&self) -> Vec2 {
        self.pulled.map_or(Vec2::ZERO, |p| p - self.position)
    }

    /// Whether `position` is in the area that takes this circle's or slider head's presses,
    /// as the drawable stood after the update to `time`: lazer tests presses against the hit
    /// receptor's quad from the last frame's transforms. A mod's motion moves the drawable (a
    /// slider's head also inside its slider under Wiggle), a mod's tween scales and turns it
    /// (a slider's about its head, then the head about itself).
    pub(super) fn hit_area_contains(
        &self,
        motion: Option<ObjectMotion>,
        time: f64,
        position: Vec2,
    ) -> bool {
        if self.tween.is_none() && motion.is_none() && self.pulled.is_none() && self.depth.is_none()
        {
            return hit_area_contains(self.position, self.scale, position);
        }
        let appear = self.lifetime_start;
        let preempt = self.start_time - appear;
        let to_local = |target: TweenTarget, local: Vec2| match self.tween {
            None => Some(local),
            Some(tween) => tween
                .transform(target, appear, preempt, time)
                .to_local([local.x, local.y])
                .map(|[x, y]| Vec2::new(x, y)),
        };
        let mut local = position - self.drawn_position(motion, time);
        // Depth scales the whole drawable (a slider's about its head).
        if let Some(pose) = self.depth_pose(time) {
            local = Vec2::new(local.x / pose.scale, local.y / pose.scale);
        }
        if let Kind::Slider(_) = self.kind {
            let Some(in_slider) = to_local(TweenTarget::Slider, local) else {
                return false;
            };
            local = match motion {
                Some(m) if m.moves_nested() => {
                    in_slider - m.nested_offset(self.start_time, self.timing.time_preempt, time)
                }
                _ => in_slider,
            };
            let Some(in_head) = to_local(TweenTarget::SliderHead, local) else {
                return false;
            };
            local = in_head;
        } else {
            let Some(in_circle) = to_local(TweenTarget::Circle, local) else {
                return false;
            };
            local = in_circle;
        }
        hit_area_contains(Vec2::ZERO, self.scale, local)
    }

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (HitReceptor.OnPressed, ClosestPressPosition)
    pub(super) fn take_press(&mut self, press: Vec2) {
        let distance = |p: Vec2| {
            let (dx, dy) = (p.x - self.position.x, p.y - self.position.y);
            dx * dx + dy * dy
        };
        if self
            .closest_press
            .is_none_or(|old| distance(press) < distance(old))
        {
            self.closest_press = Some(press);
        }
    }

    /// Whether the object is alive at `time`, as osu-framework's lifetime manager decides.
    pub(super) fn is_alive(&self, time: f64) -> bool {
        self.lifetime_start <= time && time < self.lifetime_end
    }
}
