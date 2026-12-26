//! Lazer's `OsuHitObjectGenerationUtils`: moving objects about the playfield for Random and
//! Target Practice. Every step keeps lazer's `float` arithmetic and its .NET semantics
//! ([`crate::dotnet`]), and the transcendental functions go through
//! [`crate::math`] (ADR-0031).

use crate::control_points::ControlPoints;
use crate::dotnet::{clamp_f32 as clamp, max_f32 as max, min_f32 as min};
use crate::math;
use crate::net_random::NetRandom;
use crate::objects::{OsuHitObject, OsuHitObjectKind, PLAYFIELD_SIZE, Slider};
use slam_formats::osu::Vec2;

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Utils/OsuHitObjectGenerationUtils.cs
/// How close to the playfield's edge, relative to its size, objects start to turn back
/// towards the middle (`playfield_edge_ratio`).
const EDGE_RATIO: f32 = 0.375;
const BORDER_X: f32 = PLAYFIELD_SIZE.x * EDGE_RATIO;
const BORDER_Y: f32 = PLAYFIELD_SIZE.y * EDGE_RATIO;
const MIDDLE: Vec2 = Vec2::new(PLAYFIELD_SIZE.x / 2.0, PLAYFIELD_SIZE.y / 2.0);
/// `MathF.PI`.
const PI: f32 = std::f32::consts::PI;

// Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Utils/OsuHitObjectGenerationUtils.Reposition.cs
/// How many circles before an object moved back into the playfield move with it
/// (`preceding_hitobjects_to_shift`).
const PRECEDING_TO_SHIFT: usize = 10;

/// osu-framework's `Precision.AlmostEquals(float, float)` with its default `FLOAT_EPSILON`.
fn almost_equals(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-3
}

// Ported from osuTK 1.0.211: osuTK/Math/MathHelper.cs (InverseSqrtFast)
/// osuTK's `Vector2.LengthFast`: one over a fast inverse square root.
pub(crate) fn length_fast(v: Vec2) -> f32 {
    let x = v.x * v.x + v.y * v.y;
    let half = 0.5 * x;
    let guess = f32::from_bits(0x5f37_5a86_u32.wrapping_sub(x.to_bits() >> 1));
    let inverse = guess * (1.5 - half * guess * guess);
    1.0 / inverse
}

fn atan2(v: Vec2) -> f32 {
    math::atan2f(v.y, v.x)
}

/// Rotates a hit object away from the playfield's edge, keeping its distance from the
/// previous object: the closer the previous object is to the edge, the more
/// (`RotateAwayFromEdge`).
pub(crate) fn rotate_away_from_edge(previous: Vec2, relative: Vec2, ratio: f32) -> Vec2 {
    let mut distance = 0.0f32;
    if previous.x < MIDDLE.x {
        distance = max((BORDER_X - previous.x) / BORDER_X, distance);
    } else {
        distance = max(
            (previous.x - (PLAYFIELD_SIZE.x - BORDER_X)) / BORDER_X,
            distance,
        );
    }
    if previous.y < MIDDLE.y {
        distance = max((BORDER_Y - previous.y) / BORDER_Y, distance);
    } else {
        distance = max(
            (previous.y - (PLAYFIELD_SIZE.y - BORDER_Y)) / BORDER_Y,
            distance,
        );
    }
    rotate_towards(relative, MIDDLE - previous, min(1.0, distance * ratio))
}

/// Rotates `initial` towards `destination` by `ratio` of the angle between them
/// (`RotateVectorTowardsVector`).
pub(crate) fn rotate_towards(initial: Vec2, destination: Vec2, ratio: f32) -> Vec2 {
    let initial_angle = atan2(initial);
    let destination_angle = atan2(destination);
    let mut diff = destination_angle - initial_angle;
    while diff < -PI {
        diff += 2.0 * PI;
    }
    while diff > PI {
        diff -= 2.0 * PI;
    }
    let angle = initial_angle + ratio * diff;
    let length = initial.length();
    Vec2::new(length * math::cosf(angle), length * math::sinf(angle))
}

/// Rotates a vector by `rotation` radians (`rotateVector`).
fn rotate_vector(vector: Vec2, rotation: f32) -> Vec2 {
    let angle = atan2(vector) + rotation;
    let length = vector.length();
    Vec2::new(length * math::cosf(angle), length * math::sinf(angle))
}

/// Mirrors a slider's path about its start, left to right (`FlipSliderInPlaceHorizontally`).
pub(crate) fn flip_slider_horizontally(object: &mut OsuHitObject) {
    let position = object.position;
    if let OsuHitObjectKind::Slider(slider) = &mut object.kind {
        slider.modify_path(|p| Vec2::new(-p.x, p.y));
        slider.update_nested_positions(position);
    }
}

/// Rotates a slider's path about its start by `rotation` radians (`RotateSlider`).
pub(crate) fn rotate_slider(object: &mut OsuHitObject, rotation: f32) {
    let position = object.position;
    if let OsuHitObjectKind::Slider(slider) = &mut object.kind {
        slider.modify_path(|p| rotate_vector(p, rotation));
        slider.update_nested_positions(position);
    }
}

/// Moves an object, and a slider's nested objects with it (lazer's `Position` setter).
pub(crate) fn set_position(object: &mut OsuHitObject, position: Vec2) {
    object.position = position;
    if let OsuHitObjectKind::Slider(slider) = &mut object.kind {
        slider.update_nested_positions(position);
    }
}

/// Whether an object starts within a millisecond of a beat, or of a downbeat
/// (`IsHitObjectOnBeat`).
pub(crate) fn is_on_beat(
    control_points: &ControlPoints,
    object: &OsuHitObject,
    downbeats_only: bool,
) -> bool {
    let point = control_points.timing_point_at(object.start_time);
    let since = object.start_time - point.time;
    let mut beat_length = point.beat_length;
    if downbeats_only {
        beat_length *= f64::from(point.time_signature);
    }
    (since + 1.0).abs() % beat_length < 2.0
}

/// A number from a normal distribution, by the Box-Muller transform (`RandomGaussian`).
pub(crate) fn random_gaussian(random: &mut NetRandom, mean: f32, std_dev: f32) -> f32 {
    let x1 = 1.0 - random.next_double();
    let x2 = 1.0 - random.next_double();
    let normal = (-2.0 * math::ln(x1)).sqrt() * math::sin(2.0 * std::f64::consts::PI * x2);
    mean + std_dev * normal as f32
}

/// Where an object lies relative to the one before it (`ObjectPositionInfo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PositionInfo {
    /// The angle from the previous object's flow to this object, in radians.
    pub relative_angle: f32,
    /// The distance from the previous object's end.
    pub distance_from_previous: f32,
    /// A slider's rotation relative to the direction it was reached from.
    pub rotation: f32,
}

/// The rotation of a slider's path: the direction from its start to the path's end
/// (`getSliderRotation`).
fn slider_rotation(slider: &Slider) -> f32 {
    atan2(slider.path.position_at(1.0))
}

fn slider_of(object: &OsuHitObject) -> Option<&Slider> {
    match &object.kind {
        OsuHitObjectKind::Slider(slider) => Some(slider),
        _ => None,
    }
}

/// The position of each object relative to the previous one (`GeneratePositionInfos`).
pub(crate) fn position_infos(objects: &[OsuHitObject]) -> Vec<PositionInfo> {
    let mut infos = Vec::with_capacity(objects.len());
    let mut previous_position = MIDDLE;
    let mut previous_angle = 0.0f32;
    for object in objects {
        let relative = object.position - previous_position;
        let mut absolute_angle = atan2(relative);
        let mut info = PositionInfo {
            relative_angle: absolute_angle - previous_angle,
            distance_from_previous: relative.length(),
            rotation: 0.0,
        };
        if let Some(slider) = slider_of(object) {
            let rotation = slider_rotation(slider);
            info.rotation = rotation - absolute_angle;
            absolute_angle = rotation;
        }
        infos.push(info);
        previous_position = object.end_position();
        previous_angle = absolute_angle;
    }
    infos
}

/// An object being moved (`WorkingObject`).
#[derive(Debug, Clone, Copy)]
struct Working {
    rotation_original: f32,
    position: Vec2,
    end_position: Vec2,
}

/// Moves the objects to the positions `infos` describe, keeping them inside the playfield
/// (`RepositionHitObjects`).
pub(crate) fn reposition(objects: &mut [OsuHitObject], infos: &[PositionInfo]) {
    let mut working: Vec<Working> = objects
        .iter()
        .map(|o| Working {
            rotation_original: slider_of(o).map_or(0.0, slider_rotation),
            position: o.position,
            end_position: o.end_position(),
        })
        .collect();
    let mut previous: Option<usize> = None;
    for i in 0..objects.len() {
        if objects[i].is_spinner() {
            previous = Some(i);
            continue;
        }
        let before_previous = (i > 1).then(|| i - 2);
        modified_position(objects, &mut working, infos, i, previous, before_previous);
        let shift = match objects[i].kind {
            OsuHitObjectKind::Circle => clamp_circle(&mut objects[i], &mut working[i]),
            OsuHitObjectKind::Slider(_) => clamp_slider(&mut objects[i], &mut working[i]),
            OsuHitObjectKind::Spinner(_) => Vec2::ZERO,
        };
        if shift != Vec2::ZERO {
            let mut count = 0;
            for j in (i.saturating_sub(PRECEDING_TO_SHIFT)..i).rev() {
                if !matches!(objects[j].kind, OsuHitObjectKind::Circle) {
                    break;
                }
                count += 1;
            }
            if count > 0 {
                decreasing_shift(&mut objects[i - count..i], shift);
            }
        }
        previous = Some(i);
    }
}

/// `computeModifiedPosition`.
fn modified_position(
    objects: &mut [OsuHitObject],
    working: &mut [Working],
    infos: &[PositionInfo],
    i: usize,
    previous: Option<usize>,
    before_previous: Option<usize>,
) {
    let mut previous_angle = 0.0f32;
    if let Some(p) = previous {
        if let Some(slider) = slider_of(&objects[p]) {
            previous_angle = slider_rotation(slider);
        } else {
            let earliest = before_previous.map_or(MIDDLE, |b| objects[b].end_position());
            previous_angle = atan2(objects[p].position - earliest);
        }
    }
    let info = infos[i];
    let mut absolute_angle = previous_angle + info.relative_angle;
    let mut relative = Vec2::new(
        info.distance_from_previous * math::cosf(absolute_angle),
        info.distance_from_previous * math::sinf(absolute_angle),
    );
    let last_end = previous.map_or(MIDDLE, |p| working[p].end_position);
    relative = rotate_away_from_edge(last_end, relative, 0.5);
    working[i].position = last_end + relative;
    let Some(slider) = slider_of(&objects[i]) else {
        return;
    };
    absolute_angle = atan2(relative);
    let original = centre_of_mass(slider);
    let mut modified = rotate_vector(
        original,
        info.rotation + absolute_angle - slider_rotation(slider),
    );
    modified = rotate_away_from_edge(working[i].position, modified, 0.5);
    let relative_rotation = atan2(modified) - atan2(original);
    if !almost_equals(relative_rotation, 0.0) {
        rotate_slider(&mut objects[i], relative_rotation);
    }
}

/// `clampToPlayfieldWithPadding`.
fn clamp_with_padding(position: Vec2, padding: f32) -> Vec2 {
    Vec2::new(
        clamp(position.x, padding, PLAYFIELD_SIZE.x - padding),
        clamp(position.y, padding, PLAYFIELD_SIZE.y - padding),
    )
}

/// `clampHitCircleToPlayfield`: the shift that moved the circle back in.
fn clamp_circle(object: &mut OsuHitObject, working: &mut Working) -> Vec2 {
    let previous = working.position;
    working.position = clamp_with_padding(working.position, object.defaults.radius() as f32);
    working.end_position = working.position;
    object.position = working.position;
    working.position - previous
}

/// Lazer's `RectangleF` of the room a slider has to move (`CalculatePossibleMovementBounds`):
/// left, top, width and height, with `Right` and `Bottom` as `RectangleF` computes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Bounds {
    pub(crate) fn right(&self) -> f32 {
        self.left + self.width
    }

    pub(crate) fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// How far a slider can move each way and stay inside the playfield.
pub(crate) fn movement_bounds(object: &OsuHitObject) -> Bounds {
    let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
    if let Some(slider) = slider_of(object) {
        for p in slider.path.calculated_path() {
            min_x = min(min_x, p.x);
            max_x = max(max_x, p.x);
            min_y = min(min_y, p.y);
            max_y = max(max_y, p.y);
        }
    }
    let radius = object.defaults.radius() as f32;
    min_x -= radius;
    min_y -= radius;
    max_x += radius;
    max_y += radius;
    let left = -min_x;
    let right = PLAYFIELD_SIZE.x - max_x;
    let top = -min_y;
    let bottom = PLAYFIELD_SIZE.y - max_y;
    Bounds {
        left,
        top,
        width: right - left,
        height: bottom - top,
    }
}

/// The smaller angle between two angles (`getAngleDifference`).
fn angle_difference(a: f32, b: f32) -> f32 {
    let diff = (a - b).abs() % (PI * 2.0);
    min(diff, PI * 2.0 - diff)
}

/// `clampSliderToPlayfield`: the shift that moved the slider back in.
fn clamp_slider(object: &mut OsuHitObject, working: &mut Working) -> Vec2 {
    let mut bounds = movement_bounds(object);
    // A rotation can make a slider too long for the playfield: it goes back to its
    // original direction or the opposite one, whichever is nearer.
    if bounds.width < 0.0 || bounds.height < 0.0 {
        let current = slider_of(object).map_or(0.0, slider_rotation);
        let diff1 = angle_difference(working.rotation_original, current);
        let diff2 = angle_difference(working.rotation_original + PI, current);
        let target = if diff1 < diff2 {
            working.rotation_original
        } else {
            working.rotation_original + PI
        };
        let rotation = target - slider_of(object).map_or(0.0, slider_rotation);
        rotate_slider(object, rotation);
        bounds = movement_bounds(object);
    }
    let previous = working.position;
    let x = if bounds.width < 0.0 {
        clamp(bounds.left, 0.0, PLAYFIELD_SIZE.x)
    } else {
        clamp(previous.x, bounds.left, bounds.right())
    };
    let y = if bounds.height < 0.0 {
        clamp(bounds.top, 0.0, PLAYFIELD_SIZE.y)
    } else {
        clamp(previous.y, bounds.top, bounds.bottom())
    };
    working.position = Vec2::new(x, y);
    set_position(object, working.position);
    working.end_position = object.end_position();
    working.position - previous
}

/// `applyDecreasingShift`: `objects` are the circles before the moved object, the nearest
/// first in lazer's list, here in play order (the nearest last).
fn decreasing_shift(objects: &mut [OsuHitObject], shift: Vec2) {
    let count = objects.len();
    for (i, object) in objects.iter_mut().rev().enumerate() {
        let factor = (count - i) as f32 / (count + 1) as f32;
        let position = object.position + shift * factor;
        object.position = clamp_with_padding(position, object.defaults.radius() as f32);
    }
}

/// A slider's centre of mass relative to its start, sampled every 50 osu!pixels along the
/// path (`calculateCentreOfMass`).
fn centre_of_mass(slider: &Slider) -> Vec2 {
    const SAMPLE_STEP: f64 = 50.0;
    let distance = slider.path.distance();
    if distance <= SAMPLE_STEP {
        let end = slider.path.position_at(1.0);
        return Vec2::new(end.x / 2.0, end.y / 2.0);
    }
    let mut count = 0i32;
    let mut sum = Vec2::ZERO;
    let mut i = 0.0;
    while i < distance {
        sum = sum + slider.path.position_at(i / distance);
        count += 1;
        i += SAMPLE_STEP;
    }
    Vec2::new(sum.x / count as f32, sum.y / count as f32)
}

#[cfg(test)]
mod tests;
