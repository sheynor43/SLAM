//! Depth (ADR-0300): circles and sliders come at the player from far away. The drawable's
//! position and scale follow its depth before a camera above the playfield's centre, and the
//! area that takes presses and follows sliders moves and scales with it.

use slam_formats::osu::Vec2;

use crate::mods::{Mod, ModSet};

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (camera_position)
/// The camera: over the playfield's centre, 200 units before it.
const CAMERA: (f32, f32, f32) = (512.0 * 0.5, 384.0 * 0.5, -200.0);

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (scaleForDepth, depthForScale)
fn scale_for_depth(depth: f32) -> f32 {
    -CAMERA.2 / (depth - CAMERA.2).max(1.0)
}

fn depth_for_scale(scale: f32) -> f32 {
    -CAMERA.2 / scale + CAMERA.2
}

/// Depth's settings for the drawables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectDepth {
    /// `max_depth`: how far away objects appear.
    pub max_depth: f32,
}

/// Where a drawable stands under Depth and how large it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthPose {
    /// The drawable's position, osu!pixels.
    pub position: Vec2,
    /// Its scale.
    pub scale: f32,
}

impl ObjectDepth {
    /// Depth of `mods`, if they have it.
    pub fn for_mods(mods: &ModSet) -> Option<ObjectDepth> {
        mods.mods().iter().find_map(|m| match m {
            Mod::Depth { max_depth, .. } => Some(ObjectDepth {
                max_depth: *max_depth,
            }),
            _ => None,
        })
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (processHitObject, processSlider)
    /// The pose at `time` of a circle (`duration` `None`) or a slider lasting `duration`,
    /// that starts at `start_time` after `preempt` and stands at `stacked` at no depth.
    pub fn pose(
        &self,
        stacked: Vec2,
        start_time: f64,
        preempt: f64,
        duration: Option<f64>,
        time: f64,
    ) -> DepthPose {
        let max = self.max_depth;
        let speed = f64::from(max) / preempt;
        let appear = start_time - preempt;
        let constant = |time: f64| max - ((time.max(appear) - appear) * speed) as f32;
        let z = match duration {
            None => constant(time),
            Some(duration) => {
                // A slider moves at the circles' speed while it would end no larger than 1.5,
                // else it slows down before its start to reach that size after its end.
                let slider_min_depth = depth_for_scale(1.5);
                let z_end = max - (((start_time + duration).max(appear) - appear) * speed) as f32;
                if z_end > slider_min_depth {
                    constant(time)
                } else {
                    let after_start = duration + 500.0;
                    let slow = (-f64::from(slider_min_depth) / after_start).min(speed);
                    let deceleration_time = preempt * 0.2;
                    let deceleration_distance = (deceleration_time * (speed + slow) * 0.5) as f32;
                    if time < start_time - deceleration_time {
                        let full =
                            deceleration_distance + (speed * (preempt - deceleration_time)) as f32;
                        full - ((time.max(appear) - appear) * speed) as f32
                    } else if time < start_time {
                        let offset = time - (start_time - deceleration_time);
                        let deceleration = (slow - speed) / deceleration_time;
                        deceleration_distance
                            - (speed * offset + deceleration * offset * offset * 0.5) as f32
                    } else {
                        let end = start_time + after_start;
                        -((time.min(end) - start_time) * slow) as f32
                    }
                }
            }
        };
        let scale = scale_for_depth(z);
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (toPlayfieldPosition)
        let position = Vec2::new(
            (stacked.x - CAMERA.0) * scale + CAMERA.0,
            (stacked.y - CAMERA.1) * scale + CAMERA.1,
        );
        DepthPose { position, scale }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEPTH: ObjectDepth = ObjectDepth { max_depth: 100.0 };

    #[test]
    fn a_circle_comes_from_far_to_its_place_at_its_start() {
        let at = Vec2::new(356.0, 192.0);
        // Far away on appearing: 200 / 300 of its size, a third nearer the centre.
        let far = DEPTH.pose(at, 1000.0, 600.0, None, 400.0);
        assert!((far.scale - 2.0 / 3.0).abs() < 1e-6);
        assert!((far.position.x - (256.0 + 100.0 * 2.0 / 3.0)).abs() < 1e-3);
        // Before it appears it waits there.
        assert_eq!(DEPTH.pose(at, 1000.0, 600.0, None, 0.0), far);
        // At its start time it is at no depth, where it stands.
        let hit = DEPTH.pose(at, 1000.0, 600.0, None, 1000.0);
        assert_eq!((hit.scale, hit.position), (1.0, at));
        // Then it comes on past the camera's plane, larger.
        assert!(DEPTH.pose(at, 1000.0, 600.0, None, 1300.0).scale > 1.0);
    }

    #[test]
    fn a_long_slider_slows_down_to_end_at_one_and_a_half_times_its_size() {
        let at = Vec2::new(256.0, 192.0);
        // 2000 ms long: at the circles' speed it would end far too close.
        let pose = |time| DEPTH.pose(at, 1000.0, 600.0, Some(2000.0), time).scale;
        // At no depth at its start, as a circle, then at most 1.5.
        assert!((pose(1000.0) - 1.0).abs() < 1e-4, "{}", pose(1000.0));
        // It came slower than a circle at the end of its approach.
        let circle = DEPTH.pose(at, 1000.0, 600.0, None, 950.0).scale;
        assert!(pose(950.0) > circle, "{} {circle}", pose(950.0));
        let end = pose(3500.0);
        assert!((end - 1.5).abs() < 1e-3, "{end}");
        assert_eq!(pose(9000.0), end);
        // A short one keeps the circles' speed.
        let short = DEPTH.pose(at, 1000.0, 600.0, Some(100.0), 1000.0);
        assert_eq!(short.scale, 1.0);
    }
}
