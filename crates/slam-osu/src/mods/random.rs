//! Random: the objects are moved to new random positions, keeping their spacing.

use crate::Beatmap;
use crate::generation;
use crate::math;
use crate::net_random::NetRandom;
use crate::objects::{OsuHitObjectKind, PLAYFIELD_SIZE};

use slam_formats::osr::SettingValue;

use super::setting::{set_bindable_float, to_f64, to_i32};

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModRandom.cs (AngleSharpness)
/// `angle_sharpness`: default, minimum and maximum.
pub(super) const ANGLE_SHARPNESS: (f32, f32, f32) = (7.0, 1.0, 10.0);
/// Its precision, 0.1, in decimal places.
pub(super) const ANGLE_SHARPNESS_DECIMALS: u32 = 1;

/// Random's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RandomSettings {
    /// `seed`: the seed of the positions; a play without one picks one and keeps it, so that
    /// its score and replay have it.
    pub seed: Option<i32>,
    /// `angle_sharpness`: how sharp the angles between objects are.
    pub angle_sharpness: f32,
}

impl Default for RandomSettings {
    fn default() -> RandomSettings {
        RandomSettings {
            seed: None,
            angle_sharpness: ANGLE_SHARPNESS.0,
        }
    }
}

impl RandomSettings {
    /// Sets `key` from `value` as lazer's bindables would; whether it was accepted.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            // `Bindable<int?>`: null unsets it.
            "seed" => match value {
                SettingValue::Null => {
                    self.seed = None;
                    true
                }
                _ => to_i32(value).map(|v| self.seed = Some(v)).is_some(),
            },
            // `Convert.ChangeType` to `float` narrows the double.
            "angle_sharpness" => to_f64(value)
                .and_then(|v| {
                    set_bindable_float(
                        v as f32,
                        ANGLE_SHARPNESS.1,
                        ANGLE_SHARPNESS.2,
                        ANGLE_SHARPNESS_DECIMALS,
                    )
                })
                .map(|v| self.angle_sharpness = v)
                .is_some(),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's reflection order: the osu! class's
    /// `AngleSharpness`, then `ModRandom`'s `Seed`.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        let precision = f64::from(0.1f32);
        if (f64::from(self.angle_sharpness) - f64::from(ANGLE_SHARPNESS.0)).abs() > precision / 2.0
        {
            push(
                "angle_sharpness",
                SettingValue::Float(super::float_setting(self.angle_sharpness)),
            );
        }
        if let Some(seed) = self.seed {
            push("seed", SettingValue::Int(i64::from(seed)));
        }
    }

    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModRandom.cs (ApplyToBeatmap)
    /// Moves the objects of `beatmap`, picking a seed first if there is none.
    pub(super) fn apply(&mut self, beatmap: &mut Beatmap) {
        let seed = *self.seed.get_or_insert_with(fresh_seed);
        let mut generator = Generator {
            random: NetRandom::new(seed),
            angle_sharpness: self.angle_sharpness,
        };
        generator.apply(beatmap);
    }
}

/// osu-framework's `RNG.Next()`: a seed in `[0, int.MaxValue)`, different each play.
pub(super) fn fresh_seed() -> i32 {
    use std::hash::{BuildHasher, Hasher};
    let bits = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    (bits % i32::MAX as u64) as i32
}

/// The playfield's diagonal (`OsuPlayfield.BASE_SIZE.LengthFast`).
fn playfield_diagonal() -> f32 {
    generation::length_fast(PLAYFIELD_SIZE)
}

/// One run of Random over a beatmap.
struct Generator {
    random: NetRandom,
    angle_sharpness: f32,
}

impl Generator {
    fn apply(&mut self, beatmap: &mut Beatmap) {
        let mut infos = generation::position_infos(&beatmap.hit_objects);
        // Offsets the angles of all objects in a section by the same amount.
        let mut section_offset = 0.0f32;
        // Whether the angles turn clockwise or the other way.
        let mut flow_direction = false;
        // The loop reads other objects by index, as lazer's does.
        #[allow(clippy::needless_range_loop)]
        for i in 0..infos.len() {
            if self.starts_section(beatmap, i) {
                section_offset = self.random_offset(0.0008);
                flow_direction = !flow_direction;
            }
            if matches!(beatmap.hit_objects[i].kind, OsuHitObjectKind::Slider(_))
                && self.random.next_double() < 0.5
            {
                generation::flip_slider_horizontally(&mut beatmap.hit_objects[i]);
            }
            if i == 0 {
                infos[i].distance_from_previous =
                    (self.random.next_double() * f64::from(PLAYFIELD_SIZE.y) / 2.0) as f32;
                infos[i].relative_angle = (self.random.next_double() * 2.0 * std::f64::consts::PI
                    - std::f64::consts::PI) as f32;
            } else {
                // Offsets only this object's angle when the flow changes.
                let mut flow_change_offset = 0.0f32;
                // Offsets only this object's angle.
                let one_time_offset = self.random_offset(0.002);
                if self.applies_flow_change(beatmap, i) {
                    flow_change_offset = self.random_offset(0.002);
                    flow_direction = !flow_direction;
                }
                let distance = infos[i].distance_from_previous;
                // The section and one-time offsets mostly turn widely spaced patterns, the
                // flow change mostly streams.
                let total = (section_offset + one_time_offset) * distance
                    + flow_change_offset * (playfield_diagonal() - distance);
                infos[i].relative_angle =
                    self.relative_target_angle(distance, total, flow_direction);
            }
        }
        generation::reposition(&mut beatmap.hit_objects, &infos);
    }

    /// `getRandomOffset`: a normal offset, wider for blunter angles.
    fn random_offset(&mut self, std_dev: f32) -> f32 {
        // From 0.5 to 2: the sharper the angles, the smaller.
        let multiplier = (1.5 * ANGLE_SHARPNESS.2 - self.angle_sharpness)
            / (1.5 * ANGLE_SHARPNESS.2 - ANGLE_SHARPNESS.0);
        generation::random_gaussian(&mut self.random, 0.0, std_dev * multiplier)
    }

    /// `getRelativeTargetAngle`: the angle from the previous object at `distance`, offset by
    /// `offset` radians, turning by `flow_direction`.
    fn relative_target_angle(&self, distance: f32, offset: f32, flow_direction: bool) -> f32 {
        // From 0.1 to 1.
        let sharpness = self.angle_sharpness / ANGLE_SHARPNESS.2;
        // From 0 to 0.9.
        let wideness = 1.0 - sharpness;
        // From -60 to 30.
        let offset_x = sharpness * 100.0 - 70.0;
        // From -0.075 to 0.15.
        let offset_y = wideness * 0.25 - 0.075;
        let distance = distance + offset_x;
        let mut angle = (2.16
            / (1.0 + 200.0 * math::exp(0.036 * f64::from(distance - 310.0 + offset_x)))
            + 0.5) as f32;
        angle += offset + offset_y;
        let relative = std::f64::consts::PI as f32 - angle;
        if flow_direction { -relative } else { relative }
    }

    /// Whether the previous object started a combo, leaving out combos of one or two
    /// objects and new combos on every object.
    fn previous_started_combo(beatmap: &Beatmap, i: usize) -> bool {
        let objects = &beatmap.hit_objects;
        objects[i.saturating_sub(2)].combo.index_in_current_combo > 1 && objects[i - 1].new_combo
    }

    /// `shouldStartNewSection`.
    fn starts_section(&mut self, beatmap: &Beatmap, i: usize) -> bool {
        if i == 0 {
            return true;
        }
        let started_combo = Generator::previous_started_combo(beatmap, i);
        let previous = &beatmap.hit_objects[i - 1];
        let on_downbeat = generation::is_on_beat(&beatmap.control_points, previous, true);
        let on_beat = generation::is_on_beat(&beatmap.control_points, previous, false);
        (started_combo && self.random.next_double() < f64::from(0.6f32))
            || on_downbeat
            || (on_beat && self.random.next_double() < f64::from(0.4f32))
    }

    /// `shouldApplyFlowChange`.
    fn applies_flow_change(&mut self, beatmap: &Beatmap, i: usize) -> bool {
        Generator::previous_started_combo(beatmap, i)
            && self.random.next_double() < f64::from(0.6f32)
    }
}
