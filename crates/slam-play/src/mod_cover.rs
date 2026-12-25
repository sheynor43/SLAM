//! What mods draw over the playfield, under the HUD: Flashlight's mask and Blinds' blinds
//! (ADR-0300).

use slam_osu::breaks::{BREAK_FADE_DURATION, MIN_BREAK_DURATION};
use slam_osu::mods::{FLASHLIGHT_SIZE, FlashlightSettings, Mod, ModSet};
use slam_osu::{Beatmap, Vec2};
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::hal::Extent;
use slam_render::image::Image;
use slam_render::sprite::{Sprite, SpriteBatch};

use crate::circles::{Easing, value_at};
use crate::playfield::PlayfieldLayout;

/// The most sprites a [`ModCover`] writes in a frame.
pub const MAX_COVER_SPRITES: usize = 6;

/// Side of the flashlight's mask image.
const MASK_SIDE: u32 = 128;

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs (OsuFlashlight)
/// How far out the flashlight's edge fades, relative to its radius
/// (`FlashlightSmoothness`).
const SMOOTHNESS: f32 = 1.4;
/// How fast the flashlight changes size, in its default size per ms: stable's 0.1 units a
/// frame at 60 fps (`scale_animation_speed`).
const SCALE_SPEED: f64 = 1.875 / 1000.0;
/// The dim over what the flashlight lights while a slider is held.
const SLIDER_DIM: f32 = 0.8;

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (Flashlight)
/// The flashlight's size in a break, relative to its size at no combo (`BreakTimeScale`).
const BREAK_SCALE: f32 = 2.5;

/// The mask of a flashlight [`MASK_SIDE`] across: transparent inside its radius, fading to
/// opaque white at [`SMOOTHNESS`] times the radius, a texel inside the image's edge so that
/// the edge is opaque, as lazer's `CircularFlashlight` shader
/// (`smoothstep(radius, radius * smoothness, distance)`). Tinted black, it covers what the
/// flashlight does not light.
pub fn flashlight_image() -> Image {
    let side = MASK_SIDE as usize;
    let centre = MASK_SIDE as f32 / 2.0;
    let outer = centre - 1.0;
    let inner = outer / SMOOTHNESS;
    let mut pixels = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 + 0.5 - centre, y as f32 + 0.5 - centre);
            let t = (((dx * dx + dy * dy).sqrt() - inner) / (outer - inner)).clamp(0.0, 1.0);
            let alpha = t * t * (3.0 - 2.0 * t);
            pixels.extend_from_slice(&[u8::MAX, u8::MAX, u8::MAX, (alpha * 255.0).round() as u8]);
        }
    }
    Image {
        size: Extent::new(MASK_SIDE, MASK_SIDE),
        pixels,
    }
}

/// What a frame of a play tells the covers.
#[derive(Debug, Clone, Copy)]
pub struct CoverFrame {
    /// Game time, in ms.
    pub time: f64,
    /// The cursor, in osu!pixels.
    pub cursor: Vec2,
    pub combo: u32,
    /// Lazer's `Player.IsBreakTime`: in a break, before the first object or after the last.
    pub is_break_time: bool,
    pub health: f64,
    /// Whether a slider is held past its start.
    pub slider_held: bool,
    /// Counts restarts: a new attempt starts the covers over.
    pub restarts: u32,
    /// The scale the playfield is drawn at: Barrel Roll's, or 1.
    pub playfield_scale: f32,
}

/// The textures the covers draw with.
#[derive(Debug, Clone, Copy)]
pub struct CoverTextures {
    pub white: AtlasRegion,
    /// [`flashlight_image`].
    pub mask: Option<AtlasRegion>,
}

/// The cover of a play's mods: Flashlight's or Blinds' (they are incompatible), or none.
#[derive(Debug, Clone)]
pub enum ModCover {
    None,
    Flashlight(Flashlight),
    Blinds(Blinds),
}

impl ModCover {
    /// The cover `mods` draw over `beatmap`. Allocates for Blinds.
    pub fn new(beatmap: &Beatmap, mods: &ModSet) -> ModCover {
        for m in mods.mods() {
            match m {
                Mod::Flashlight(settings) => {
                    return ModCover::Flashlight(Flashlight::new(*settings));
                }
                Mod::Blinds => return ModCover::Blinds(Blinds::new(beatmap)),
                _ => {}
            }
        }
        ModCover::None
    }

    /// Moves the cover on to `frame`, then writes it on a surface laid out by `layout`.
    /// Allocation-free.
    pub fn push(
        &mut self,
        batch: &mut SpriteBatch,
        layout: &PlayfieldLayout,
        frame: &CoverFrame,
        textures: CoverTextures,
    ) {
        match self {
            ModCover::None => {}
            ModCover::Flashlight(flashlight) => {
                flashlight.update(layout, frame);
                flashlight.push(batch, layout, textures);
            }
            ModCover::Blinds(blinds) => {
                blinds.update(frame);
                blinds.push(batch, layout, textures.white);
            }
        }
    }
}

// ---- Flashlight ----

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (Flashlight)
// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs (OsuFlashlight)
/// Flashlight's light: a circle around the cursor, smaller as the combo grows and larger in
/// breaks, that follows the cursor over the follow delay and dims while a slider is held.
#[derive(Debug, Clone)]
pub struct Flashlight {
    settings: FlashlightSettings,
    /// The light's centre, in window pixels; `None` until the first frame.
    position: Option<[f32; 2]>,
    /// Where the cursor was at the last frame, in window pixels.
    cursor: [f32; 2],
    /// The light's radius, in osu!pixels.
    size: f32,
    /// The scale the playfield is drawn at, which the light's tracker is inside.
    playfield_scale: f32,
    /// The dim over the light.
    dim: f32,
    /// The time of the last frame.
    time: Option<f64>,
    /// When the last break ended (`is_break_time` turned false).
    break_left: Option<f64>,
    was_break: bool,
    /// The combo at the last frame.
    combo: u32,
    restarts: u32,
}

impl Flashlight {
    pub fn new(settings: FlashlightSettings) -> Flashlight {
        Flashlight {
            settings,
            position: None,
            cursor: [0.0; 2],
            size: settings.size_multiplier * FLASHLIGHT_SIZE,
            playfield_scale: 1.0,
            dim: 0.0,
            time: None,
            break_left: None,
            was_break: false,
            combo: 0,
            restarts: 0,
        }
    }

    /// The radius the light grows or shrinks towards, in osu!pixels (`GetSize`). Lazer
    /// changes it [`BREAK_FADE_DURATION`] after a break ends, when the break's fade out is
    /// over.
    pub fn target_size(&self, combo: u32, in_break: bool) -> f32 {
        let size = FLASHLIGHT_SIZE * self.settings.size_multiplier;
        if in_break {
            size * BREAK_SCALE
        } else if self.settings.combo_based_size {
            size * combo_scale(combo)
        } else {
            size
        }
    }

    /// The light's radius now, in osu!pixels.
    pub fn size(&self) -> f32 {
        self.size
    }

    /// The light's centre now, in window pixels.
    pub fn position(&self) -> Option<[f32; 2]> {
        self.position
    }

    /// The dim over the light now.
    pub fn dim(&self) -> f32 {
        self.dim
    }

    /// Moves the light on to `frame`.
    pub fn update(&mut self, layout: &PlayfieldLayout, frame: &CoverFrame) {
        let cursor = layout.to_window(frame.cursor);
        let cursor = [cursor.x, cursor.y];
        let rewound = self.time.is_some_and(|t| frame.time < t) || frame.restarts != self.restarts;
        if rewound {
            *self = Flashlight {
                restarts: frame.restarts,
                ..Flashlight::new(self.settings)
            };
        }
        // Lazer starts the light at the top-left corner until the mouse first moves; here it
        // starts at the cursor.
        let elapsed = self.time.map_or(0.0, |t| (frame.time - t).abs());
        match self.position {
            None => self.position = Some(cursor),
            Some(position) if cursor != self.cursor => {
                // Lazer eases towards the mouse at each move, by the frame's elapsed time
                // over the follow delay (`OnMouseMove`).
                let delay = self.settings.follow_delay;
                let t = elapsed.min(delay);
                self.position = Some(
                    [0, 1].map(|i| value_at(t, position[i], cursor[i], 0.0, delay, Easing::Out)),
                );
            }
            Some(_) => {}
        }
        self.cursor = cursor;
        self.playfield_scale = frame.playfield_scale;
        if self.was_break && !frame.is_break_time {
            self.break_left = Some(frame.time);
        }
        // A change of combo after the break sizes the light at once, by the combo.
        if frame.combo != self.combo {
            self.break_left = None;
        }
        self.combo = frame.combo;
        self.was_break = frame.is_break_time;
        let in_break = frame.is_break_time
            || self
                .break_left
                .is_some_and(|left| frame.time < left + BREAK_FADE_DURATION);
        // The light starts at its size at no combo and, like lazer's, moves to its first
        // size from there: before the first object that is the break's size. Each new size
        // is a linear transform, as long as the size changes by.
        let target = self.target_size(frame.combo, in_break);
        let step = (elapsed * SCALE_SPEED * f64::from(FLASHLIGHT_SIZE)) as f32;
        let delta = target - self.size;
        self.size += delta.clamp(-step, step);
        self.dim = if frame.slider_held { SLIDER_DIM } else { 0.0 };
        self.time = Some(frame.time);
    }

    /// Writes the light: its mask and black boxes around it, and the dim.
    pub fn push(&self, batch: &mut SpriteBatch, layout: &PlayfieldLayout, textures: CoverTextures) {
        let Some(centre) = self.position else { return };
        let [width, height] = layout.window_size();
        let mut black = Boxes {
            batch,
            white: textures.white,
        };
        // The mask's fade ends a texel inside its edge.
        let half = MASK_SIDE as f32 / 2.0;
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (FlashlightDrawNode.ApplyState)
        // The size is in the playfield's space: Barrel Roll's scale shrinks it.
        let size = self.size * layout.scale() * self.playfield_scale;
        let reach = size * SMOOTHNESS * half / (half - 1.0);
        let (left, top) = (centre[0] - reach, centre[1] - reach);
        let (right, bottom) = (centre[0] + reach, centre[1] + reach);
        match textures.mask {
            Some(mask) => {
                let mut light = Sprite::new(mask.texture, mask.uv, [left, top], [2.0 * reach; 2]);
                light.colour = Color::BLACK;
                black.push(light);
            }
            // Without the mask, nothing is lit rather than everything.
            None => black.rect(left, top, right, bottom, 1.0),
        }
        black.rect(0.0, 0.0, width, top, 1.0);
        black.rect(0.0, bottom, width, height, 1.0);
        black.rect(0.0, top.max(0.0), left, bottom.min(height), 1.0);
        black.rect(right, top.max(0.0), width, bottom.min(height), 1.0);
        black.rect(0.0, 0.0, width, height, self.dim);
    }
}

/// Writes black boxes.
struct Boxes<'a> {
    batch: &'a mut SpriteBatch,
    white: AtlasRegion,
}

impl Boxes<'_> {
    fn push(&mut self, sprite: Sprite) {
        self.batch.push(&sprite);
    }

    /// A black box from `(x0, y0)` to `(x1, y1)` at `alpha`, if it covers anything.
    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, alpha: f32) {
        if x1 > x0 && y1 > y0 && alpha > 0.0 {
            let white = self.white;
            let mut sprite = Sprite::new(white.texture, white.uv, [x0, y0], [x1 - x0, y1 - y0]);
            sprite.colour = Color {
                a: alpha,
                ..Color::BLACK
            };
            self.push(sprite);
        }
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (GetComboScaleFor)
/// The flashlight's size at `combo` relative to its size at no combo, as stable's.
fn combo_scale(combo: u32) -> f32 {
    if combo >= 200 {
        0.625
    } else if combo >= 100 {
        0.8125
    } else {
        1.0
    }
}

// ---- Blinds ----

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBlinds.cs (DrawableOsuBlinds)
/// How far past the playfield's sides the blinds start, in its width (`leniency`).
const LENIENCY: f32 = 0.1;
/// How long the blinds follow a change of health, in ms (`AnimateClosedness`).
const CLOSE_DURATION: f64 = 200.0;
/// How early before a break the blinds open (`break_open_early`).
const BREAK_OPEN_EARLY: f64 = 500.0;
/// How late after a break, or after the first object appears, the blinds close
/// (`break_close_late`).
const BREAK_CLOSE_LATE: f64 = 250.0;
/// How long opening for a break takes (`enterBreak`).
const OPEN_DURATION: f64 = 1000.0;
/// How long closing after a break takes (`leaveBreak`).
const SHUT_DURATION: f64 = 2500.0;
/// Width of the strips at the blinds' edges, in osu!pixels. Lazer draws its
/// `blinds-panel` image there, which SLAM does not take (ADR-0300).
const PANEL_WIDTH: f32 = 12.0;
/// The strip at each blind's edge.
const PANEL_COLOUR: Color = Color::rgb(0.3, 0.3, 0.32);
/// The strip that marks where each blind starts.
const PANEL_BACK_COLOUR: Color = Color::rgb(0.15, 0.15, 0.16);

/// One transform of how far the blinds may close for breaks (`targetBreakMultiplier`),
/// starting from the value the transform before it left.
#[derive(Debug, Clone, Copy, PartialEq)]
struct BreakTransform {
    start: f64,
    from: f32,
    to: f32,
    duration: f64,
    easing: Easing,
}

impl BreakTransform {
    fn at(&self, time: f64) -> f32 {
        let time = time.min(self.start + self.duration);
        value_at(
            time,
            self.from,
            self.to,
            self.start,
            self.start + self.duration,
            self.easing,
        )
    }
}

/// Blinds: two black blinds from the sides that close in as the health rises, open in
/// breaks and leave the playfield open before the first object.
#[derive(Debug, Clone)]
pub struct Blinds {
    /// How far the blinds may close for breaks, in start order.
    breaks: Vec<BreakTransform>,
    /// The health the blinds follow and the transform towards it (`easing`).
    closed_from: f32,
    closed_to: f32,
    closed_start: f64,
    /// How far the blinds may close now (`targetBreakMultiplier`).
    break_multiplier: f32,
    /// How closed the blinds are now, before the curve (`easing`).
    closedness: f32,
    time: Option<f64>,
    restarts: u32,
}

impl Blinds {
    /// The blinds of `beatmap`. Allocates.
    pub fn new(beatmap: &Beatmap) -> Blinds {
        let mut starts = Vec::with_capacity(1 + 2 * beatmap.breaks.len());
        if let Some(first) = beatmap.hit_objects.first() {
            starts.push((
                first.start_time - first.defaults.time_preempt + BREAK_CLOSE_LATE,
                1.0,
                SHUT_DURATION,
                Easing::OutBounce,
            ));
        }
        for b in &beatmap.breaks {
            if b.end - b.start >= MIN_BREAK_DURATION {
                starts.push((
                    b.start - BREAK_OPEN_EARLY,
                    0.0,
                    OPEN_DURATION,
                    Easing::OutSine,
                ));
                starts.push((
                    b.end + BREAK_CLOSE_LATE,
                    1.0,
                    SHUT_DURATION,
                    Easing::OutBounce,
                ));
            }
        }
        // Transforms that start together keep their order, the later one wins.
        starts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut breaks: Vec<BreakTransform> = Vec::with_capacity(starts.len());
        for (start, to, duration, easing) in starts {
            let from = breaks.last().map_or(0.0, |t| t.at(start));
            breaks.push(BreakTransform {
                start,
                from,
                to,
                duration,
                easing,
            });
        }
        Blinds {
            breaks,
            closed_from: 1.0,
            closed_to: 1.0,
            closed_start: f64::NEG_INFINITY,
            break_multiplier: 0.0,
            closedness: 1.0,
            time: None,
            restarts: 0,
        }
    }

    /// How far the blinds may close for breaks at game `time`, from 0 (open) to 1.
    pub fn break_multiplier_at(&self, time: f64) -> f32 {
        let next = self.breaks.partition_point(|t| t.start <= time);
        next.checked_sub(1).map_or(0.0, |i| self.breaks[i].at(time))
    }

    /// How closed the blinds are, from 0 (open) to 1 (meeting in the middle), before the
    /// playfield's leniency.
    pub fn gap(&self) -> f32 {
        adjustment_curve(self.closedness.clamp(0.0, 1.0) * self.break_multiplier)
    }

    /// Moves the blinds on to `frame`.
    pub fn update(&mut self, frame: &CoverFrame) {
        let rewound = self.time.is_some_and(|t| frame.time < t) || frame.restarts != self.restarts;
        let health = frame.health as f32;
        if rewound || self.time.is_none() {
            self.closed_from = health;
            self.closed_to = health;
            self.closed_start = f64::NEG_INFINITY;
            self.restarts = frame.restarts;
        } else if health != self.closed_to {
            // Each change of health starts a new transform from where the blinds are.
            self.closed_from = self.closedness;
            self.closed_to = health;
            self.closed_start = frame.time;
        }
        let end = self.closed_start + CLOSE_DURATION;
        self.closedness = if frame.time >= end {
            self.closed_to
        } else {
            value_at(
                frame.time,
                self.closed_from,
                self.closed_to,
                self.closed_start,
                end,
                Easing::OutQuint,
            )
        };
        self.break_multiplier = self.break_multiplier_at(frame.time);
        self.time = Some(frame.time);
    }

    /// Writes the blinds: a black box from each side and the strips at their edges.
    pub fn push(&self, batch: &mut SpriteBatch, layout: &PlayfieldLayout, white: AtlasRegion) {
        let [width, height] = layout.window_size();
        let mut start = layout.to_window(Vec2::new(0.0, 0.0)).x;
        let mut end = layout.to_window(Vec2::new(512.0, 0.0)).x;
        let raw = end - start;
        start -= raw * LENIENCY * 0.5;
        end += raw * LENIENCY * 0.5;
        let closed = (end - start) * 0.5 * self.gap();
        let panel = PANEL_WIDTH * layout.scale();
        let mut rect = |x0: f32, x1: f32, colour: Color| {
            if x1 > x0 {
                let mut sprite = Sprite::new(white.texture, white.uv, [x0, 0.0], [x1 - x0, height]);
                sprite.colour = colour;
                batch.push(&sprite);
            }
        };
        rect(0.0, start + closed, Color::BLACK);
        rect(end - closed, width, Color::BLACK);
        rect(start - panel, start, PANEL_BACK_COLOUR);
        rect(end, end + panel, PANEL_BACK_COLOUR);
        rect(start + closed - panel, start + closed, PANEL_COLOUR);
        rect(end - closed, end - closed + panel, PANEL_COLOUR);
    }
}

/// Lagrange's polynomial through (0, 0), (0.6, 0.4) and (1, 1) (`applyAdjustmentCurve`).
fn adjustment_curve(value: f32) -> f32 {
    0.6 * value * value + 0.4 * value
}

#[cfg(test)]
mod tests;
