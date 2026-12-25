//! The rank's letter falls into the filled ring (ADR-0297, the mockup's variant B): a moment
//! of quiet, the fall, the blow. How hard it lands follows the rank. All of it is worked out
//! from the time, for the draw side; nothing here allocates.

use slam_render::Color;
use slam_render::sprite::Affine;

use super::Rank;
use super::board;
use super::pen::Pen;
use crate::anim::{ease_in_cubic, ease_out_cubic};
use crate::menu::view::Line;
use crate::theme::{Animations, faded};

/// The part of the way from the filled ring to the blow in which nothing moves.
const QUIET: f32 = 1.0 / 3.0;
/// How big the letter is as the fall begins, and how much of it shows.
const FALL_SCALE: f32 = 4.2;
const FALL_ALPHA: f32 = 0.15;
/// The time after the blow that [`RankDrop::after`] counts, in the mockup's ms.
pub const LANDING_MS: f32 = 1220.0;
/// A turn of the rays round the ring.
const SPIN_NS: u64 = 56_000_000_000;

/// Where the letter is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankDrop {
    /// From the filled ring to the blow, 0..=1.
    pub fall: f32,
    /// From the blow to rest, 0..=1.
    pub after: f32,
    /// Where the rays are on their round, in turns.
    pub spin: f32,
}

impl RankDrop {
    /// Settled long ago.
    pub const DONE: RankDrop = RankDrop {
        fall: 1.0,
        after: 1.0,
        spin: 0.0,
    };

    /// The rays' place at `now_ns`: they go on once all else is at rest.
    pub fn spinning(self, now_ns: u64) -> RankDrop {
        RankDrop {
            spin: (now_ns % SPIN_NS) as f32 / SPIN_NS as f32,
            ..self
        }
    }

    pub fn landed(&self) -> bool {
        self.fall >= 1.0
    }

    /// How far a part of the landing is that begins `from` ms after the blow and takes `ms`.
    fn part(&self, from: f32, ms: f32) -> f32 {
        if !self.landed() {
            return 0.0;
        }
        ((self.after * LANDING_MS - from) / ms).clamp(0.0, 1.0)
    }

    /// The letter's scale and opacity.
    fn letter(&self, full: bool) -> (f32, f32) {
        if self.landed() {
            // It gives a little under the blow.
            let dip = (self.part(0.0, 200.0) * std::f32::consts::PI).sin();
            return (if full { 1.0 - 0.1 * dip } else { 1.0 }, 1.0);
        }
        if !full {
            return (1.0, self.fall);
        }
        let t = ((self.fall - QUIET) / (1.0 - QUIET)).clamp(0.0, 1.0);
        if t <= 0.0 {
            return (FALL_SCALE, 0.0);
        }
        let t = ease_in_cubic(t);
        (
            FALL_SCALE + (1.0 - FALL_SCALE) * t,
            FALL_ALPHA + (1.0 - FALL_ALPHA) * t,
        )
    }

    /// How far the ring is knocked, in reference units.
    fn jolt(&self, power: f32) -> [f32; 2] {
        let left = 1.0 - self.part(0.0, 260.0);
        if !self.landed() || left <= 0.0 {
            return [0.0; 2];
        }
        let ms = self.after * LANDING_MS;
        let far = (3.0 + 7.0 * power) * left;
        [(ms * 0.09).cos() * far * 0.6, (ms * 0.13).cos() * far]
    }

    /// How far the screen shakes with the blow, in reference units: a nudge, less than the
    /// ring's own, and gone sooner than one could mind it. Only with the full animations.
    pub fn shake(&self, rank: Rank, animations: Animations) -> [f32; 2] {
        let left = 1.0 - self.part(0.0, 340.0);
        if !self.landed() || left <= 0.0 || animations != Animations::Full {
            return [0.0; 2];
        }
        let ms = self.after * LANDING_MS;
        let far = (1.0 + 4.0 * power(rank)) * left * left;
        [(ms * 0.055).sin() * far * 0.6, (ms * 0.075).cos() * far]
    }
}

/// How hard `rank` lands: hardly at all for the lowest, hardest for a perfect play.
pub fn power(rank: Rank) -> f32 {
    match rank {
        Rank::F | Rank::D => 0.0,
        Rank::C => 0.25,
        Rank::B => 0.45,
        Rank::A => 0.65,
        Rank::S | Rank::SH => 1.0,
        Rank::X | Rank::XH => 1.25,
    }
}

/// A number of 0..1 that `i` always gives.
fn scattered(i: u32) -> f32 {
    let x = (i as f32 * 127.1 + 31.7).sin() * 43_758.547;
    x - x.floor()
}

/// The accuracy ring: its place, how full it is and in which colour.
#[derive(Clone, Copy)]
pub(super) struct Ring {
    pub centre: [f32; 2],
    /// Of the middle of its stroke, and the stroke, in pixels.
    pub radius: f32,
    pub stroke: f32,
    pub accuracy: f32,
    pub fill: f32,
    pub colour: Color,
}

/// Where the ring is and how much bigger, as the blow bends and knocks it.
fn knocked(ring: &Ring, power: f32, drop: &RankDrop, full: bool, s: f32) -> ([f32; 2], f32) {
    if !full {
        return (ring.centre, 1.0);
    }
    let [x, y] = drop.jolt(power);
    let bend = (drop.part(0.0, 320.0) * std::f32::consts::PI).sin();
    (
        [ring.centre[0] + x * s, ring.centre[1] + y * s],
        1.0 + bend * 0.05 * (1.0 + power),
    )
}

/// Draws the rays of the highest ranks, under everything else on the panel.
pub(super) fn push_rays(pen: &mut Pen<'_>, ring: &Ring, rank: Rank, drop: &RankDrop) {
    let theme = *pen.theme;
    let power = power(rank);
    if !theme.effects || !drop.landed() || power < 1.0 {
        return;
    }
    let full = theme.animations == Animations::Full;
    let (centre, _) = knocked(ring, power, drop, full, pen.s);
    let letter = board::rank_colour(rank, &theme);
    rays(pen, centre, ring.radius, rank, drop, full, letter);
}

/// The waves the blow sends out: over the panel's plates and under its texts, so thin and
/// light enough to see both through them.
fn waves(
    pen: &mut Pen<'_>,
    centre: [f32; 2],
    radius: f32,
    power: f32,
    drop: &RankDrop,
    colour: Color,
) {
    let s = pen.s;
    let white = pen.theme.text;
    for (k, reach, width, colour, alpha) in [
        (
            drop.part(0.0, 480.0),
            70.0 + 60.0 * power,
            16.0,
            colour,
            0.6,
        ),
        (drop.part(70.0, 560.0), 40.0 + 50.0 * power, 4.0, white, 0.5),
    ] {
        if k > 0.0 && k < 1.0 {
            let from = radius * 0.7;
            let at = from + (radius + reach * s - from) * ease_out_cubic(k);
            let width = (width * (1.0 - k) + 0.5) * s;
            pen.ring(centre, at, width, faded(colour, alpha * (1.0 - k)));
        }
    }
}

/// Draws the ring with `line`, the rank's letter, as far as `drop` is.
pub(super) fn push(pen: &mut Pen<'_>, ring: &Ring, rank: Rank, line: &Line, drop: &RankDrop) {
    let theme = *pen.theme;
    let s = pen.s;
    let full = theme.animations == Animations::Full;
    let lively = full && theme.effects;
    let power = power(rank);
    let letter = board::rank_colour(rank, &theme);
    let since = |from: f32, ms: f32| drop.part(from, ms);

    let (centre, squash) = knocked(ring, power, drop, full, s);
    let radius = ring.radius * squash;
    let stroke = ring.stroke * squash;
    pen.ring(
        centre,
        radius + stroke / 2.0,
        stroke,
        faded(theme.bg[3], 0.9),
    );
    for tick in board::RANK_TICKS {
        let (sin, cos) = (std::f32::consts::TAU * tick as f32).sin_cos();
        let (inner, outer) = (radius + stroke * 0.7, radius + stroke * 1.15);
        pen.segment(
            [centre[0] + inner * sin, centre[1] - inner * cos],
            [centre[0] + outer * sin, centre[1] - outer * cos],
            2.0 * s,
            faded(theme.text, 0.45),
        );
    }
    if ring.accuracy > 0.0 {
        // Brighter for a moment.
        let lit = if drop.landed() {
            0.4 * (1.0 - since(0.0, 500.0))
        } else {
            0.0
        };
        pen.glow(
            centre,
            radius,
            (14.0 + 26.0 * lit) * s,
            faded(ring.colour, 0.25 * ring.fill + lit),
        );
        pen.arc(
            centre,
            radius,
            stroke,
            0.0,
            ring.accuracy,
            ring.colour,
            true,
        );
    }
    if lively && drop.landed() {
        waves(pen, centre, ring.radius, power, drop, letter);
        sparks(pen, centre, ring.radius, since(0.0, 620.0), power, letter);
    }

    let (scale, alpha) = drop.letter(full);
    if alpha <= 0.0 {
        return;
    }
    let layer = pen.alpha;
    pen.alpha = layer * alpha;
    let first = (pen.shapes.len(), pen.text.len());
    // White-hot for a moment.
    let hot = if full && drop.landed() {
        1.0 - since(0.0, 240.0)
    } else {
        0.0
    };
    pen.centred(line, centre, letter.mix(theme.text, hot));
    if lively && power >= 1.0 {
        shine(pen, line, centre, since(520.0, 700.0), theme.text);
    }
    if scale != 1.0 {
        let map = Affine::about(centre, scale, 0.0, [0.0, 0.0]);
        pen.shapes.transform_from(first.0, &map, [1.0; 4]);
        pen.text.transform_from(first.1, &map, [1.0; 4]);
    }
    pen.alpha = layer;
}

/// Bits that fly off the ring and fall.
fn sparks(pen: &mut Pen<'_>, centre: [f32; 2], radius: f32, k: f32, power: f32, colour: Color) {
    if k <= 0.0 || k >= 1.0 {
        return;
    }
    let s = pen.s;
    let reach = (50.0 + 40.0 * power) * s;
    let white = pen.theme.text;
    for i in 0..(8.0 + 26.0 * power) as u32 {
        let (sin, cos) = (scattered(i) * std::f32::consts::TAU).sin_cos();
        let far = radius * 0.8 + (0.45 + 0.55 * scattered(i + 50)) * reach * ease_out_cubic(k);
        let long = (4.0 + 9.0 * scattered(i + 90)) * (1.0 - k) * s;
        let (x, y) = (
            centre[0] + cos * far,
            centre[1] + sin * far + 26.0 * k * k * s,
        );
        let colour = if i % 3 == 0 { white } else { colour };
        pen.segment(
            [x - cos * long, y - sin * long],
            [x, y],
            2.0 * s,
            faded(colour, (1.0 - k) * 0.95),
        );
    }
}

/// Soft rays behind the ring of the highest ranks, turning slowly.
fn rays(
    pen: &mut Pen<'_>,
    centre: [f32; 2],
    from: f32,
    rank: Rank,
    drop: &RankDrop,
    full: bool,
    colour: Color,
) {
    const RAYS: u32 = 12;
    let strength = if matches!(rank, Rank::X | Rank::XH) {
        0.2
    } else {
        0.13
    };
    let alpha = ease_out_cubic(drop.part(0.0, 500.0)) * strength;
    if alpha <= 0.0 {
        return;
    }
    let s = pen.s;
    let spin = if full { drop.spin } else { 0.0 };
    for ray in 0..RAYS {
        let first = pen.shapes.len();
        let strip = crate::menu::Rect {
            x: centre[0] - 11.0 * s,
            y: centre[1] + from,
            width: 22.0 * s,
            height: 84.0 * s,
        };
        pen.gradient(&strip, faded(colour, alpha), faded(colour, 0.0));
        let turn = spin + ray as f32 / RAYS as f32;
        let map = Affine::about(centre, 1.0, turn * std::f32::consts::TAU, [0.0, 0.0]);
        pen.shapes.transform_from(first, &map, [1.0; 4]);
    }
}

/// A gleam that runs over the letter: narrow slices of it in white, brightest in the middle.
fn shine(pen: &mut Pen<'_>, line: &Line, centre: [f32; 2], k: f32, white: Color) {
    if k <= 0.0 || k >= 1.0 {
        return;
    }
    let s = pen.s;
    let half = line.layout.width() / 2.0;
    let middle = centre[0] + (half + 34.0 * s) * (2.0 * k - 1.0);
    const SLICES: u32 = 13;
    let slice = 4.0 * s;
    for i in 0..SLICES {
        // From one edge of the gleam to the other, -1..=1.
        let at = (i as f32 + 0.5) / SLICES as f32 * 2.0 - 1.0;
        let alpha = 0.95 * (1.0 - at * at).powi(2);
        let left = middle + (i as f32 - SLICES as f32 / 2.0) * slice;
        let first = pen.text.len();
        pen.centred(line, centre, faded(white, alpha));
        pen.text.clip_x_from(first, left, left + slice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(fall: f32, after: f32) -> RankDrop {
        RankDrop {
            fall,
            after,
            spin: 0.0,
        }
    }

    #[test]
    fn it_waits_falls_and_rests() {
        assert_eq!(at(0.2, 0.0).letter(true).1, 0.0, "quiet first");
        let (high, _) = at(0.5, 0.0).letter(true);
        let (low, _) = at(0.95, 0.0).letter(true);
        assert!(high > low && low > 1.0, "{high} {low}");
        assert_eq!(RankDrop::DONE.letter(true), (1.0, 1.0));
        // Without the motion it only fades in, at its size.
        assert_eq!(at(0.5, 0.0).letter(false), (1.0, 0.5));
    }

    #[test]
    fn the_blow_follows_the_rank_and_leaves_the_screen_where_it_was() {
        let ranks = [Rank::D, Rank::C, Rank::B, Rank::A, Rank::S, Rank::X];
        assert!(ranks.windows(2).all(|r| power(r[0]) < power(r[1])));
        let far = |drop: RankDrop, rank| {
            let [x, y] = drop.shake(rank, Animations::Full);
            x.hypot(y)
        };
        assert!(far(at(1.0, 0.0), Rank::X) > far(at(1.0, 0.0), Rank::D));
        for step in 0..=1000 {
            let drop = at(1.0, step as f32 / 1000.0);
            assert!(far(drop, Rank::X) <= 6.1, "a nudge");
        }
        assert_eq!(far(at(0.99, 0.0), Rank::X), 0.0, "not before the blow");
        assert_eq!(far(at(1.0, 0.3), Rank::X), 0.0);
        assert_eq!(far(RankDrop::DONE, Rank::X), 0.0);
        for quiet in [Animations::Reduced, Animations::Off] {
            assert_eq!(at(1.0, 0.0).shake(Rank::X, quiet), [0.0; 2]);
        }
    }
}
