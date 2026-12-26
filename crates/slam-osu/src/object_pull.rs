//! Mods that pull the drawables of circles and sliders about by the cursor (ADR-0300):
//! Magnetised draws them in, Repel pushes them away. A drawable carries the area that takes
//! presses and the slider's follow area with it, so the rules move them every update and the
//! drawing takes the positions from the rules.

use slam_formats::osu::Vec2;

use crate::generation::Bounds;
use crate::math;
use crate::mods::{Mod, ModSet};
use crate::objects::PLAYFIELD_SIZE;

/// How a mod pulls drawables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjectPull {
    /// Magnetised, with its `AttractionStrength`.
    Magnetised {
        /// How strong the pull is.
        strength: f32,
    },
    /// Repel, with its `RepulsionStrength`.
    Repel {
        /// How strong the push is.
        strength: f32,
    },
}

impl ObjectPull {
    /// The pull of `mods`, if they have a mod that pulls objects. Magnetised and Repel
    /// exclude each other.
    pub fn for_mods(mods: &ModSet) -> Option<ObjectPull> {
        mods.mods().iter().find_map(|m| match m {
            Mod::Magnetised {
                attraction_strength,
            } => Some(ObjectPull::Magnetised {
                strength: *attraction_strength,
            }),
            Mod::Repel { repulsion_strength } => Some(ObjectPull::Repel {
                strength: *repulsion_strength,
            }),
            _ => None,
        })
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModMagnetised.cs (Update, easeTo)
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModRepel.cs (Update, easeTo)
    /// Where a drawable at `position` moves in an update `elapsed` ms long with the cursor at
    /// `cursor`. `ball` is the ball's position in a slider whose head is judged: the slider
    /// moves so that its ball heads for the destination. `bounds` are where Repel may move a
    /// slider and keep it in the playfield.
    pub(crate) fn step(
        &self,
        position: Vec2,
        cursor: Vec2,
        ball: Option<Vec2>,
        bounds: Option<&Bounds>,
        elapsed: f64,
    ) -> Vec2 {
        let less_ball = |destination: Vec2| match ball {
            Some(ball) => destination - ball,
            None => destination,
        };
        match *self {
            ObjectPull::Magnetised { strength } => {
                let damp_length = lerp(3000.0, 40.0, f64::from(strength));
                ease_to(position, less_ball(cursor), damp_length, elapsed)
            }
            ObjectPull::Repel { strength } => {
                let away = position * 2.0 - cursor;
                let mut destination = clamp(away, Vec2::ZERO, PLAYFIELD_SIZE);
                if let Some(b) = bounds {
                    let low = Vec2::new(b.left, b.top);
                    let high = Vec2::new(b.right(), b.bottom());
                    destination = clamp(destination, low, high);
                }
                let damp_length =
                    f64::from(distance(position, cursor)) / (0.04 * f64::from(strength) + 0.04);
                ease_to(position, less_ball(destination), damp_length, elapsed)
            }
        }
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (Lerp)
fn lerp(start: f64, end: f64, amount: f64) -> f64 {
    start + (end - start) * amount
}

// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (DampContinuously, Damp)
/// `current` towards `target`, half the way every `half_time` ms, over `elapsed` ms.
pub(crate) fn damp_continuously(current: f64, target: f64, half_time: f64, elapsed: f64) -> f64 {
    let exponent = elapsed / half_time;
    lerp(current, target, 1.0 - math::pow(0.5, exponent))
}

fn ease_to(position: Vec2, destination: Vec2, damp_length: f64, elapsed: f64) -> Vec2 {
    let damp = |from: f32, to: f32| {
        damp_continuously(f64::from(from), f64::from(to), damp_length, elapsed) as f32
    };
    Vec2::new(
        damp(position.x, destination.x),
        damp(position.y, destination.y),
    )
}

// Ported from osuTK 1.0.211: osuTK/Math/Vector2.cs (Clamp)
fn clamp(v: Vec2, low: Vec2, high: Vec2) -> Vec2 {
    let one = |v: f32, low: f32, high: f32| {
        if v < low {
            low
        } else if v > high {
            high
        } else {
            v
        }
    };
    Vec2::new(one(v.x, low.x, high.x), one(v.y, low.y, high.y))
}

// Ported from osuTK 1.0.211: osuTK/Math/Vector2.cs (Distance)
fn distance(a: Vec2, b: Vec2) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    f64::from(dx * dx + dy * dy).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnetised_halves_the_way_every_damp_length() {
        let mg = ObjectPull::Magnetised { strength: 0.5 };
        // Lerp(3000, 40, 0.5) = 1520 ms to halve the way.
        let at = mg.step(
            Vec2::new(100.0, 100.0),
            Vec2::new(300.0, 100.0),
            None,
            None,
            1520.0,
        );
        assert!((at.x - 200.0).abs() < 1e-3 && at.y == 100.0);
        // A slider whose head is judged brings its ball to the cursor.
        let ball = Vec2::new(50.0, 0.0);
        let at = mg.step(
            Vec2::new(100.0, 100.0),
            Vec2::new(300.0, 100.0),
            Some(ball),
            None,
            1520.0,
        );
        assert!((at.x - 175.0).abs() < 1e-3);
    }

    #[test]
    fn repel_runs_to_the_mirror_of_the_cursor_inside_the_playfield() {
        let rp = ObjectPull::Repel { strength: 0.5 };
        // 100 osu!pixels from the cursor: halfway in 100 / 0.06 ms, towards (200, 100).
        let at = rp.step(
            Vec2::new(100.0, 100.0),
            Vec2::new(0.0, 100.0),
            None,
            None,
            100.0 / 0.06,
        );
        assert!(
            (at.x - 150.0).abs() < 1e-3 && (at.y - 100.0).abs() < 1e-3,
            "{at:?}"
        );
        // The mirror is clamped to the playfield.
        let at = rp.step(
            Vec2::new(500.0, 100.0),
            Vec2::new(400.0, 100.0),
            None,
            None,
            1e9,
        );
        assert!((at.x - 512.0).abs() < 1e-3);
    }
}
