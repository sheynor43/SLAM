//! Lazer's `AimErrorMeter`: where on the circles the hits landed, as crosses on a disc.
//!
//! Built as the timing meters are ([`crate::hit_error`]): [`AimErrorTargets`] picks the
//! judgements and their places on the update side, [`AimErrorRing`] carries them in the
//! snapshot and [`AimErrorView`] draws them at the frame's game time.

use slam_osu::judgement::Judgement;
use slam_osu::objects::ObjectDefaults;
use slam_osu::{Beatmap, Vec2};
use slam_render::Color;
use slam_render::image::Image;
use slam_render::sprite::{Affine, Sprite, SpriteBatch};
use slam_ui::hud_layout::LayoutElement;

use crate::circles::{Easing, value_at};
use crate::hit_error::{HitErrorTargets, MeterTextures, hex};
use crate::ring::EventRing;

/// A judged circle and where it was pressed. The places are in circle radii from its centre.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AimError {
    /// Gameplay time of the judgement.
    pub time: f64,
    /// As seen on the screen.
    pub absolute: [f32; 2],
    /// Turned so that the way from the circle before runs up to the right.
    pub normalised: [f32; 2],
}

/// How many a snapshot keeps between two frames: it is copied every tick.
const AIM_RING_CAPACITY: usize = 32;

/// The hits the meter shows, newest last.
pub type AimErrorRing = EventRing<AimError, AIM_RING_CAPACITY>;

/// Which judgements of a play the meter shows. Built at load.
#[derive(Debug, Clone)]
pub struct AimErrorTargets {
    /// Where the objects are drawn.
    positions: Vec<Vec2>,
    radius: f32,
    /// The last circle that had a place.
    last: Option<Vec2>,
}

impl AimErrorTargets {
    pub fn new(beatmap: &Beatmap) -> Self {
        AimErrorTargets {
            positions: beatmap
                .hit_objects
                .iter()
                .map(|o| o.stacked_position())
                .collect(),
            radius: ObjectDefaults::new(&beatmap.difficulty).radius() as f32,
            last: None,
        }
    }

    /// What the meter shows of `judgement`, if it is a circle's or slider head's (a miss
    /// too) that was pressed for: `press` is the press nearest to its centre.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/HUD/AimErrorMeter.cs (OnNewJudgement)
    pub fn error(
        &mut self,
        judgement: &Judgement,
        targets: &HitErrorTargets,
        press: Option<Vec2>,
    ) -> Option<AimError> {
        if !targets.has_windows(judgement) {
            return None;
        }
        let press = press?;
        let at = *self.positions.get(judgement.object.index as usize)?;
        let absolute = [
            (press.x - at.x) / self.radius,
            (press.y - at.y) / self.radius,
        ];
        let normalised = self.last.map_or(absolute, |last| {
            relative_hit_position(last, at, press, self.radius, 45.0)
        });
        self.last = Some(at);
        Some(AimError {
            time: judgement.time,
            absolute,
            normalised,
        })
    }

    /// A new attempt.
    pub fn restart(&mut self) {
        self.last = None;
    }
}

/// `hit` around `next` in radii, turned so that the way from `previous` to `next` points
/// `rotation` degrees up from the right.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Statistics/AccuracyHeatmap.cs (FindRelativeHitPosition)
fn relative_hit_position(
    previous: Vec2,
    next: Vec2,
    hit: Vec2,
    radius: f32,
    rotation: f32,
) -> [f32; 2] {
    let angle = |dy: f32, dx: f32| f64::from(dy).atan2(f64::from(dx));
    let to_hit = angle(next.y - hit.y, hit.x - next.x);
    let to_previous = angle(next.y - previous.y, previous.x - next.x);
    let (dx, dy) = (hit.x - next.x, hit.y - next.y);
    let distance = (dx * dx + dy * dy).sqrt() / radius;
    let turned = (to_previous - to_hit) - f64::from(rotation.to_radians());
    [
        -distance * turned.cos() as f32,
        -distance * turned.sin() as f32,
    ]
}

// ---- Draw side ----

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/HUD/AimErrorMeter.cs
/// The side of the meter's box, in lazer's HUD pixels.
const SIDE: f32 = 100.0;
const LINE_THICKNESS: f32 = 2.0;
const INNER_PORTION: f32 = 0.85;
const BORDER: f32 = 2.0;
const MAX_CONCURRENT_JUDGEMENTS: usize = 30;
const QUICK_FADE_TIME: f64 = 300.0;
const FADE_IN_DURATION: f64 = 100.0;
const FADE_OUT_DURATION: f64 = 5000.0;
const AVERAGE_MOVE_DURATION: f64 = 800.0;
/// A cross's stroke, of its length.
const STROKE: f32 = 0.25;

/// The most crosses alive at once; beyond it the oldest goes.
const MAX_MARKERS: usize = 64;
const CAPSULE_SPRITES: usize = 3;
/// The most sprites [`AimErrorView::push`] writes: the disc and its border, the arrow, the
/// lines behind, the crosses and the average.
pub const MAX_AIM_METER_SPRITES: usize = 2 + CAPSULE_SPRITES * (3 + 4 + 2 * (MAX_MARKERS + 1));

/// The meter's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AimLook {
    pub hit_size: f32,
    /// Whether the hits are upright crosses, not turned ones.
    pub hit_plus: bool,
    pub average_size: f32,
    pub average_plus: bool,
    /// Whether the places are relative to the way from the circle before.
    pub normalised: bool,
}

impl Default for AimLook {
    fn default() -> Self {
        AimLook {
            hit_size: 7.0,
            hit_plus: false,
            average_size: 12.0,
            average_plus: true,
            normalised: false,
        }
    }
}

impl AimLook {
    /// The settings of `element`, named as lazer writes them.
    pub fn of(element: &LayoutElement) -> AimLook {
        let default = AimLook::default();
        let get = |key: &str| element.properties.get(key);
        let size = |key, default, [min, max]: [f32; 2]| {
            get(key)
                .and_then(|v| v.as_f64())
                .map_or(default, |v| (v as f32).clamp(min, max))
        };
        let second = |key, default| {
            get(key)
                .and_then(|v| v.as_u64())
                .map_or(default, |v| v == 1)
        };
        AimLook {
            hit_size: size("hit_marker_size", default.hit_size, [0.0, 12.0]),
            hit_plus: second("hit_marker_style", default.hit_plus),
            average_size: size("average_marker_size", default.average_size, [7.0, 25.0]),
            average_plus: second("average_marker_style", default.average_plus),
            normalised: second("position_display_style", default.normalised),
        }
    }
}

/// A hit on the meter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Marker {
    time: f64,
    /// Of the box's side from its middle.
    at: [f32; 2],
    /// When it was told to fade out quickly (too many alive), if it was.
    cut: Option<f64>,
}

impl Marker {
    const EMPTY: Marker = Marker {
        time: 0.0,
        at: [0.0; 2],
        cut: None,
    };

    fn end(&self) -> f64 {
        match self.cut {
            Some(cut) => cut + QUICK_FADE_TIME,
            None => self.time + FADE_IN_DURATION + FADE_OUT_DURATION,
        }
    }

    /// Its size beside the whole one and its alpha at `time`, without a cut.
    fn natural(&self, time: f64) -> (f32, f32) {
        let elapsed = (time - self.time).max(0.0);
        if elapsed < FADE_IN_DURATION {
            let v = value_at(elapsed, 0.0, 1.0, 0.0, FADE_IN_DURATION, Easing::OutQuint);
            return (v, v);
        }
        let end = FADE_IN_DURATION + FADE_OUT_DURATION;
        let fade = value_at(
            elapsed.min(end),
            1.0,
            0.0,
            FADE_IN_DURATION,
            end,
            Easing::None,
        );
        (1.0, fade)
    }

    fn pose(&self, time: f64) -> (f32, f32) {
        let Some(cut) = self.cut.filter(|&cut| time > cut) else {
            return self.natural(time);
        };
        let (size, alpha) = self.natural(cut);
        let left = 1.0 - ((time - cut) / QUICK_FADE_TIME).clamp(0.0, 1.0) as f32;
        (size, alpha * left)
    }
}

/// The meter of a play on the draw side.
#[derive(Debug, Clone)]
pub struct AimErrorView {
    look: AimLook,
    /// Alive hits, oldest first.
    markers: [Marker; MAX_MARKERS],
    len: usize,
    /// Hits of the ring taken.
    seen: u64,
    restarts: u32,
    average: Option<[f32; 2]>,
    /// The average's move: from, to and when it started.
    moves: ([f32; 2], [f32; 2], f64),
}

const STILL: ([f32; 2], [f32; 2], f64) = ([0.0; 2], [0.0; 2], f64::NEG_INFINITY);

impl AimErrorView {
    pub fn new(look: AimLook) -> Self {
        AimErrorView {
            look,
            markers: [Marker::EMPTY; MAX_MARKERS],
            len: 0,
            seen: 0,
            restarts: 0,
            average: None,
            moves: STILL,
        }
    }

    /// The meter's box in window pixels at `scale` window pixels per lazer HUD pixel.
    pub fn size(scale: f32) -> [f32; 2] {
        [SIDE * scale; 2]
    }

    /// Lazer's `Clear` on a seek.
    pub fn clear(&mut self) {
        self.len = 0;
        self.average = None;
        self.moves = STILL;
    }

    /// Takes the new hits of `ring` and drops those expired by game `time`. A restart clears
    /// the meter.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/HUD/AimErrorMeter.cs (OnNewJudgement)
    pub fn update(&mut self, ring: &AimErrorRing, restarts: u32, time: f64) {
        if restarts != self.restarts {
            self.restarts = restarts;
            self.clear();
        }
        for error in ring.since(self.seen) {
            // By the judgement's time, not the frame's (ADR-0043).
            let now = error.time;
            self.expire(now);
            if self.len > MAX_CONCURRENT_JUDGEMENTS {
                let lenient = now + QUICK_FADE_TIME * 1.1;
                if let Some(old) = self.markers[..self.len]
                    .iter_mut()
                    .find(|m| m.end() > lenient)
                {
                    old.cut = Some(now);
                }
            }
            if self.len == MAX_MARKERS {
                self.markers.copy_within(1.., 0);
                self.len -= 1;
            }
            let place = match self.look.normalised {
                true => error.normalised,
                false => error.absolute,
            };
            let at = place.map(|v| (v * (INNER_PORTION / 2.0)).clamp(-0.5, 0.5));
            self.markers[self.len] = Marker {
                time: now,
                at,
                cut: None,
            };
            self.len += 1;
            let old = self.average.unwrap_or(at);
            let average = [0, 1].map(|i| 0.1 * at[i] + 0.9 * old[i]);
            self.moves = (self.average_at(now), average, now);
            self.average = Some(average);
        }
        self.seen = ring.written();
        self.expire(time);
    }

    fn expire(&mut self, time: f64) {
        let mut kept = 0;
        for i in 0..self.len {
            if time < self.markers[i].end() {
                self.markers[kept] = self.markers[i];
                kept += 1;
            }
        }
        self.len = kept;
    }

    /// Where the average's cross is at game `time`, of the box's side from its middle.
    fn average_at(&self, time: f64) -> [f32; 2] {
        let (from, to, start) = self.moves;
        let end = start + AVERAGE_MOVE_DURATION;
        if time >= end {
            return to;
        }
        if time <= start {
            return from;
        }
        [0, 1].map(|i| value_at(time, from[i], to[i], start, end, Easing::OutQuint))
    }

    /// Writes the meter at game `time` in its box ([`AimErrorView::size`]) with the top-left
    /// corner at (0, 0), at `scale` window pixels per lazer HUD pixel. `map` is where the box
    /// goes after: the crosses, and all of the absolute meter, stay upright under it.
    /// Allocation-free once `batch` has room for [`MAX_AIM_METER_SPRITES`].
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/HUD/AimErrorMeter.cs (load)
    pub fn push(
        &self,
        batch: &mut SpriteBatch,
        scale: f32,
        map: &Affine,
        time: f64,
        textures: &MeterTextures,
    ) {
        let first = batch.len();
        let middle = [SIDE / 2.0; 2];
        let upright = upright(map);
        let inner = SIDE * INNER_PORTION;
        for (region, alpha, colour) in [
            // osuTK's `Color4.Gray`.
            (textures.disc, 0.3, hex(0x808080)),
            (textures.outline, 1.0, Color::WHITE),
        ] {
            let corner = middle.map(|m| m - inner / 2.0);
            let mut sprite = Sprite::new(region.texture, region.uv, corner, [inner; 2]);
            sprite.colour = Color { a: alpha, ..colour };
            batch.push(&sprite);
        }
        let line = |batch: &mut SpriteBatch, top: f32, size: [f32; 2], turn: Affine, alpha| {
            let colour = Color {
                a: alpha,
                ..Color::WHITE
            };
            capsule(batch, textures, top, size, &turn, colour);
        };
        let turned = |degrees: f32| Affine::about([0.0; 2], 1.0, degrees.to_radians(), middle);
        if self.look.normalised {
            let long = SIDE * (INNER_PORTION + 0.2);
            let thin = LINE_THICKNESS / 2.0;
            line(batch, -long / 2.0, [thin, long], turned(45.0), 1.0);
            for side in [-45.0f32, 45.0] {
                let head = Affine::about([0.0; 2], 1.0, side.to_radians(), [0.0, -long / 2.0]);
                let head = turned(45.0).then_after(&head);
                line(batch, -LINE_THICKNESS / 4.0, [thin, 5.0], head, 1.0);
            }
        }
        let long = inner * 0.9;
        for (degrees, width, alpha) in [
            (0.0, LINE_THICKNESS, 0.5),
            (90.0, LINE_THICKNESS, 0.5),
            (45.0, LINE_THICKNESS / 2.0, 0.2),
            (135.0, LINE_THICKNESS / 2.0, 0.2),
        ] {
            line(batch, -long / 2.0, [width, long], turned(degrees), alpha);
        }
        let mut cross = |at: [f32; 2], size: f32, plus: bool, colour: Color| {
            if size <= 0.0 || colour.a <= 0.0 {
                return;
            }
            let at = [0, 1].map(|i| middle[i] + at[i] * SIDE);
            let turn = if plus { 0.0f32 } else { 45.0 };
            for degrees in [turn, turn + 90.0] {
                let own = Affine::about([0.0; 2], 1.0, degrees.to_radians(), [0.0; 2]);
                let own = match self.look.normalised {
                    true => upright.then_after(&own),
                    // The whole meter is turned back below.
                    false => own,
                };
                let own = Affine {
                    tx: at[0],
                    ty: at[1],
                    ..own
                };
                capsule(
                    batch,
                    textures,
                    -size / 2.0,
                    [size * STROKE, size],
                    &own,
                    colour,
                );
            }
        };
        for marker in &self.markers[..self.len] {
            if time < marker.time {
                continue;
            }
            let (size, alpha) = marker.pose(time);
            let colour = Color {
                a: alpha,
                ..colour_at(marker.at)
            };
            cross(
                marker.at,
                self.look.hit_size * size,
                self.look.hit_plus,
                colour,
            );
        }
        cross(
            self.average_at(time),
            self.look.average_size,
            self.look.average_plus,
            Color::WHITE,
        );
        let whole = Affine {
            a: scale,
            d: scale,
            ..Affine::IDENTITY
        };
        let whole = match self.look.normalised {
            true => whole,
            false => {
                let centre = middle.map(|m| m * scale);
                let [x, y] = upright.apply(centre);
                Affine {
                    tx: centre[0] - x,
                    ty: centre[1] - y,
                    ..upright
                }
                .then_after(&whole)
            }
        };
        batch.transform_from(first, &whole, [1.0; 4]);
    }
}

/// The colour of a hit by how far from the middle it is.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/HUD/AimErrorMeter.cs (getColourForPosition)
fn colour_at([x, y]: [f32; 2]) -> Color {
    let distance = (x * x + y * y).sqrt();
    if distance >= 0.5 * INNER_PORTION {
        hex(0xed1121)
    } else if distance >= 0.35 * INNER_PORTION {
        hex(0xffcc22)
    } else if distance >= 0.2 * INNER_PORTION {
        hex(0x88b300)
    } else {
        hex(0x66ccff)
    }
}

/// What undoes `map`'s turn, flips and stretch about (0, 0), leaving its vertical scale.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Containers/UprightAspectMaintainingContainer.cs (keepUprightAndUnstretched)
fn upright(map: &Affine) -> Affine {
    let det = map.a * map.d - map.b * map.c;
    if det.abs() < 1e-9 {
        return Affine::IDENTITY;
    }
    let k = map.c.hypot(map.d) / det;
    Affine {
        a: map.d * k,
        b: -map.b * k,
        c: -map.c * k,
        d: map.a * k,
        tx: 0.0,
        ty: 0.0,
    }
}

/// An upright line with round ends (osu-framework's `Circle`) of `size` centred across x = 0
/// and running down from `top`, then moved by `map`.
fn capsule(
    batch: &mut SpriteBatch,
    textures: &MeterTextures,
    top: f32,
    [width, height]: [f32; 2],
    map: &Affine,
    colour: Color,
) {
    let first = batch.len();
    let (disc, white) = (textures.disc, textures.white);
    let cap = (width / 2.0).min(height / 2.0);
    let middle = (disc.uv.v0 + disc.uv.v1) / 2.0;
    let (mut upper, mut lower) = (disc.uv, disc.uv);
    upper.v1 = middle;
    lower.v0 = middle;
    for (region, uv, y, h) in [
        (disc, upper, top, cap),
        (white, white.uv, top + cap, height - 2.0 * cap),
        (disc, lower, top + height - cap, cap),
    ] {
        if h > 0.0 {
            let mut sprite = Sprite::new(region.texture, uv, [-width / 2.0, y], [width, h]);
            sprite.colour = colour;
            batch.push(&sprite);
        }
    }
    batch.transform_from(first, map, [1.0; 4]);
}

/// The disc's border, white on transparent, for [`MeterTextures::outline`].
pub fn outline_image() -> Image {
    crate::song_progress::ring_of(256, BORDER / (SIDE * INNER_PORTION))
}

#[cfg(test)]
mod tests;
