//! The time left in a break as SLAM shows it: a ring that draws itself round the seconds and
//! runs out, a beat every second, the attempt so far on plates under it. At the break's end
//! it goes where it stands.

use std::sync::Arc;

use slam_osu::breaks::{BREAK_FADE_DURATION, Period};
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{
    FamilyId, FontRegistry, GlyphCache, GlyphKey, Layout, LayoutContext, TextStats, TextStyle,
    UI_FAMILY,
};
use slam_ui::anim::{ease_in_out_cubic, ease_out_back, ease_out_cubic};
use slam_ui::hud_layout::unit_scale;
use slam_ui::text::push_text;
use slam_ui::theme::{ColourScheme, Theme};

use crate::hit_error::LAZER_PIXELS_PER_UNIT;
use crate::hud::format_accuracy;
use crate::service::{BreakDisplay, ServiceState};

/// Emphasis shared with the other overlays.
const WEIGHT: u16 = slam_ui::theme::typography::STRONG;

// The mockup's sizes, in pixels of a 1080 high window (`breaks-hints.png`, A).
const HEIGHT: f32 = 1080.0;
/// The ring's middle line and its stroke.
const RADIUS: f32 = 96.0;
const STROKE: f32 = 7.0;
const SECONDS_SIZE: f32 = 58.0;
const STATS_SIZE: f32 = 21.0;
/// The stats' plates: from the ring's middle line to their top, their height, the room beside
/// a text, between two of them, and their corners.
const PLATE_TOP: f32 = 34.0;
const PLATE_HEIGHT: f32 = 40.0;
const PLATE_PAD: f32 = 16.0;
const PLATE_GAP: f32 = 10.0;
const PLATE_RADIUS: f32 = 10.0;
/// How far below its place a plate comes from.
const PLATE_RISE: f32 = 18.0;

/// The ring draws itself for this long, ms.
const SWEEP_MS: f64 = 620.0;
/// When the first plate comes, how long after it the next does, and how long one takes, ms.
const PLATES_AFTER_MS: f64 = 260.0;
const PLATE_STAGGER_MS: f64 = 90.0;
const PLATE_MS: f64 = 340.0;
/// How long the overlay goes at the break's end, ms.
const GONE_MS: f64 = 320.0;
/// A second's beat: how long the number takes to settle and the ripple to run out, ms.
const POP_MS: f64 = 260.0;
const RIPPLE_MS: f64 = 700.0;
/// How far a ripple runs, of the ring's radius.
const RIPPLE_REACH: f32 = 0.42;
/// The last seconds beat stronger, in the accent.
const LAST_SECONDS: u32 = 3;

/// Dots of the ring's arc at most: close enough to read as one stroke.
const ARC_DOTS: usize = 240;
/// The most shapes [`BreakCountdownView::push_shapes`] writes: the arc, the track with its
/// glow, the ripple, the arc's head and the plates with their shadows.
pub const MAX_BREAK_SHAPES: usize = ARC_DOTS + 12;
/// The most glyphs [`BreakCountdownView::push_text`] writes, their shadows included.
pub const MAX_BREAK_GLYPHS: usize = 96;

/// Every character shown, laid out once so that the glyphs are ready before the first break.
const WARM: &str = "0123456789.%x×";

/// The attempt so far, as the line under the ring shows it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BreakStats {
    /// 0..=1.
    pub accuracy: f64,
    pub combo: u32,
    pub misses: u32,
}

/// How the overlay stands at a moment of a break.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakPose {
    /// Its opacity.
    pub alpha: f32,
    /// The part of the break left, 1 to 0.
    pub left: f32,
    /// How far the ring has drawn itself.
    pub sweep: f32,
    /// The size of everything, of its full one.
    pub scale: f32,
    /// How far each plate has come.
    pub plates: [f32; 3],
    /// The whole seconds left to the break's end, and how long ago they changed, ms.
    pub seconds: u32,
    pub since_second: f64,
}

impl BreakPose {
    /// The overlay of `period` (the break with its end [`BREAK_FADE_DURATION`] early) at
    /// `time`; `None` outside of it.
    pub fn of(period: Period, time: f64) -> Option<BreakPose> {
        let since = time - period.start;
        let end = period.end + BREAK_FADE_DURATION;
        if since < 0.0 || time >= end || period.duration() <= 0.0 {
            return None;
        }
        let part = |from: f64, length: f64| ((time - from) / length).clamp(0.0, 1.0) as f32;
        // A short break has no time for all of it.
        let speed = (period.duration() / (2.0 * SWEEP_MS)).min(1.0);
        let opened = ease_out_cubic(part(period.start, BREAK_FADE_DURATION * speed));
        let gone_ms = GONE_MS * speed;
        let gone = ease_in_out_cubic(part(end - gone_ms, gone_ms));
        let left = end - time;
        Some(BreakPose {
            alpha: opened * (1.0 - gone),
            left: ((period.end - time) / period.duration()).clamp(0.0, 1.0) as f32,
            sweep: ease_in_out_cubic(part(period.start, SWEEP_MS * speed)),
            scale: 0.82 + 0.18 * ease_out_back(part(period.start, SWEEP_MS * speed)) + 0.08 * gone,
            plates: std::array::from_fn(|i| {
                let from = PLATES_AFTER_MS + PLATE_STAGGER_MS * i as f64;
                ease_out_cubic(part(period.start + from * speed, PLATE_MS * speed))
            }),
            seconds: (left / 1000.0).ceil().max(0.0) as u32,
            since_second: (1000.0 - left.rem_euclid(1000.0))
                .rem_euclid(1000.0)
                .min(since),
        })
    }

    /// The pose without motion: it only fades.
    fn still(self) -> BreakPose {
        BreakPose {
            sweep: 1.0,
            scale: 1.0,
            plates: [1.0; 3],
            since_second: f64::INFINITY,
            ..self
        }
    }

    /// How much larger the number is right after it changed, 0 to 1.
    fn pop(&self) -> f32 {
        1.0 - ease_out_cubic((self.since_second / POP_MS).min(1.0) as f32)
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// The draw side of the time left in a break.
pub struct BreakCountdownView {
    registry: Arc<FontRegistry>,
    family: FamilyId,
    context: LayoutContext,
    /// The seconds, and the accuracy, combo and misses, as laid out for [`Self::shown`].
    seconds: Layout,
    stats: [Layout; 3],
    shown: Option<Shown>,
    text: String,
    width: f32,
    height: f32,
    /// Window pixels per pixel of the mockup.
    unit: f32,
}

/// What the texts are laid out for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shown {
    seconds: u32,
    stats: BreakStats,
    unit: f32,
}

impl BreakCountdownView {
    /// The view, its characters laid out. Allocates.
    pub fn new(registry: Arc<FontRegistry>) -> BreakCountdownView {
        let family = registry.family(UI_FAMILY).unwrap_or(FamilyId(u32::MAX));
        let mut view = BreakCountdownView {
            registry,
            family,
            context: LayoutContext::new(),
            seconds: Layout::new(),
            stats: std::array::from_fn(|_| Layout::new()),
            shown: None,
            text: String::with_capacity(32),
            width: 0.0,
            height: 0.0,
            unit: 0.0,
        };
        let style = TextStyle::new(view.family, WEIGHT, SECONDS_SIZE);
        let layouts = std::iter::once(&mut view.seconds).chain(&mut view.stats);
        for layout in layouts {
            view.context
                .layout_into(&view.registry, WARM, &style, layout);
        }
        view
    }

    fn unit_of(width: f32, height: f32) -> f32 {
        unit_scale(width, height) / LAZER_PIXELS_PER_UNIT * slam_ui::theme::REFERENCE_HEIGHT
            / HEIGHT
    }

    /// Asks `glyphs` for the characters at the sizes the view draws them on a window of
    /// `width` × `height` pixels. Returns how many are not ready yet.
    pub fn request_glyphs(&mut self, glyphs: &mut GlyphCache, width: f32, height: f32) -> usize {
        let unit = Self::unit_of(width, height);
        let mut pending = 0;
        for size in [SECONDS_SIZE, STATS_SIZE] {
            let style = TextStyle::new(self.family, WEIGHT, size * unit);
            self.context
                .layout_into(&self.registry, WARM, &style, &mut self.seconds);
            pending += self
                .seconds
                .glyphs()
                .iter()
                .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), slam_text::Glyph::Pending))
                .count();
        }
        self.shown = None;
        pending
    }

    /// The period to show, when this view is the one that shows it.
    fn period(state: &ServiceState) -> Option<Period> {
        state
            .break_period
            .filter(|_| state.break_display == BreakDisplay::Slam)
    }

    /// Lays out what `state` shows at game time `time` on a window of `width` × `height`
    /// pixels, with `stats` under the ring. Call once a frame before pushing.
    /// Allocation-free once warm.
    pub fn update(
        &mut self,
        width: f32,
        height: f32,
        state: &ServiceState,
        time: f64,
        stats: BreakStats,
    ) {
        self.width = width;
        self.height = height;
        self.unit = Self::unit_of(width, height);
        let Some(pose) = Self::period(state).and_then(|p| BreakPose::of(p, time)) else {
            return;
        };
        let shown = Shown {
            seconds: pose.seconds,
            stats,
            unit: self.unit,
        };
        if self.shown == Some(shown) {
            return;
        }
        self.shown = Some(shown);
        let mut lay_out = |layout: &mut Layout, size: f32, args: std::fmt::Arguments<'_>| {
            self.text.clear();
            // Numbers only: no allocation past the capacity.
            let _ = std::fmt::Write::write_fmt(&mut self.text, args);
            let style = TextStyle::new(self.family, WEIGHT, size * shown.unit);
            self.context
                .layout_into(&self.registry, &self.text, &style, layout);
        };
        lay_out(
            &mut self.seconds,
            SECONDS_SIZE,
            format_args!("{}", shown.seconds),
        );
        let [accuracy, combo, misses] = &mut self.stats;
        let percent = format_accuracy(stats.accuracy);
        lay_out(accuracy, STATS_SIZE, format_args!("{}", percent.as_str()));
        lay_out(combo, STATS_SIZE, format_args!("{}x", stats.combo));
        lay_out(misses, STATS_SIZE, format_args!("{}×", stats.misses));
    }

    fn pose(state: &ServiceState, time: f64, moves: bool) -> Option<BreakPose> {
        let pose = Self::period(state).and_then(|p| BreakPose::of(p, time))?;
        let pose = if moves { pose } else { pose.still() };
        (pose.alpha > 0.0).then_some(pose)
    }

    /// The plates of the stats, `[x, y, width, height]`, where they stand; empty before the
    /// texts are laid out.
    fn plates(&self) -> [[f32; 4]; 3] {
        let u = self.unit;
        let wide = |layout: &Layout| layout.width() + 2.0 * PLATE_PAD * u;
        let whole: f32 = self.stats.iter().map(wide).sum::<f32>() + 2.0 * PLATE_GAP * u;
        let y = self.height / 2.0 + (RADIUS + PLATE_TOP) * u;
        let mut x = (self.width - whole) / 2.0;
        std::array::from_fn(|i| {
            let plate = [x, y, wide(&self.stats[i]), PLATE_HEIGHT * u];
            x += plate[2] + PLATE_GAP * u;
            plate
        })
    }

    /// Writes the ring and the plates for `state` at game time `time`; without full
    /// animations (`moves`) they stand and only fade. Allocation-free once `batch` has room
    /// for [`MAX_BREAK_SHAPES`].
    pub fn push_shapes(
        &self,
        batch: &mut ShapeBatch,
        state: &ServiceState,
        time: f64,
        white: AtlasRegion,
        scheme: ColourScheme,
        moves: bool,
    ) {
        let Some(pose) = Self::pose(state, time, moves) else {
            return;
        };
        let theme = Theme::new(scheme, 1.0);
        let first = batch.len();
        let [cx, cy] = [self.width / 2.0, self.height / 2.0];
        let radius = RADIUS * self.unit;
        let stroke = STROKE * self.unit;
        let faded = |colour: Color, alpha: f32| Color {
            a: colour.a * alpha * pose.alpha,
            ..colour
        };
        let disc = |outer: f32| {
            Shape::new(
                white.texture,
                white.uv,
                [cx - outer, cy - outer],
                [2.0 * outer, 2.0 * outer],
                Color::WHITE,
            )
        };
        let outer = radius + stroke / 2.0;
        // A dark ground under the number, soft at its edge: it reads over any background.
        batch.push_shape(&Shape {
            radius: outer,
            glow: 46.0 * self.unit,
            shadow: true,
            colour: faded(Color::BLACK, 0.5),
            ..disc(outer)
        });
        batch.push_shape(&Shape {
            radius: outer,
            colour: faded(Color::BLACK, 0.42),
            ..disc(outer)
        });
        // Every second a ripple runs out from the ring, the last ones in the accent.
        let last = pose.seconds <= LAST_SECONDS;
        let run = (pose.since_second / RIPPLE_MS).min(1.0) as f32;
        if run < 1.0 {
            let wide = outer * (1.0 + RIPPLE_REACH * ease_out_cubic(run));
            let colour = if last {
                theme.accent
            } else {
                theme.primary_light
            };
            let strength = if last { 0.55 } else { 0.22 };
            batch.push_shape(&Shape {
                radius: wide,
                outline: stroke * (1.0 - 0.7 * run),
                colour: faded(colour, strength * (1.0 - run)),
                ..disc(wide)
            });
        }
        batch.push_shape(&Shape {
            radius: outer,
            outline: stroke,
            colour: faded(Color::WHITE, 0.16),
            ..disc(outer)
        });
        let turn = std::f32::consts::TAU * pose.left * pose.sweep;
        if turn > 0.0 {
            let dot = |batch: &mut ShapeBatch, angle: f32, size: f32, glow: f32, colour: Color| {
                batch.push_shape(&Shape {
                    radius: size / 2.0,
                    glow,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        [
                            cx + radius * angle.sin() - size / 2.0,
                            cy - radius * angle.cos() - size / 2.0,
                        ],
                        [size, size],
                        colour,
                    )
                });
            };
            let steps = ((turn * radius / (stroke * 0.4)).ceil() as usize).clamp(1, ARC_DOTS - 1);
            for k in 0..=steps {
                // From the accent to its light end, where the head is.
                let t = k as f32 / steps as f32;
                let colour = faded(mix(theme.accent, theme.primary_light, t), 1.0);
                dot(batch, turn * t, stroke, 0.0, colour);
            }
            // The head shines, more on the beat.
            let shine = 1.0 + 0.5 * pose.pop();
            let head = faded(mix(theme.primary_light, Color::WHITE, 0.5), 1.0);
            let size = stroke * 1.5 * shine;
            dot(
                batch,
                turn,
                size,
                16.0 * self.unit * shine,
                faded(theme.accent, 0.9),
            );
            dot(batch, turn, size, 0.0, head);
        }
        self.scale(pose.scale, |map| batch.transform_from(first, map, [1.0; 4]));
        for (plate, came) in self.plates().into_iter().zip(pose.plates) {
            let [x, y, w, h] = plate;
            let y = y + (1.0 - came) * PLATE_RISE * self.unit;
            let shape = Shape {
                radius: PLATE_RADIUS * self.unit,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [x, y],
                    [w, h],
                    faded(theme.bg[1], 0.86 * came),
                )
            };
            let drop = 6.0 * self.unit;
            batch.push_shape(&Shape {
                glow: 18.0 * self.unit,
                shadow: true,
                phase: drop,
                position: [x, y + drop],
                colour: faded(Color::BLACK, 0.5 * came),
                ..shape
            });
            batch.push_shape(&shape);
        }
    }

    /// The map that makes what is round the window's middle `scale` as large.
    fn scale(&self, scale: f32, apply: impl FnOnce(&Affine)) {
        if (scale - 1.0).abs() > 1.0e-4 {
            let middle = [self.width / 2.0, self.height / 2.0];
            apply(&Affine::about(middle, scale, 0.0, [0.0, 0.0]));
        }
    }

    /// Writes the seconds and the stats for `state` at game time `time`, as laid out by
    /// [`BreakCountdownView::update`], with the interface's shadow under them.
    pub fn push_text(
        &self,
        batch: &mut SpriteBatch,
        state: &ServiceState,
        time: f64,
        glyphs: &mut GlyphCache,
        scheme: ColourScheme,
        moves: bool,
    ) -> TextStats {
        let mut stats = TextStats::default();
        let Some(pose) = Self::pose(state, time, moves).filter(|_| self.shown.is_some()) else {
            return stats;
        };
        let theme = Theme::new(scheme, 1.0);
        let mut push =
            |batch: &mut SpriteBatch, layout: &Layout, at: [f32; 2], colour: Color, alpha: f32| {
                let ink = Color {
                    a: colour.a * pose.alpha * alpha,
                    ..colour
                };
                let drawn = push_text(batch, layout, at, ink, glyphs, &theme);
                stats.drawn += drawn.drawn;
                stats.pending += drawn.pending;
            };
        let first = batch.len();
        let last = pose.seconds <= LAST_SECONDS;
        let pop = pose.pop();
        push(
            batch,
            &self.seconds,
            [
                (self.width - self.seconds.width()) / 2.0,
                (self.height - self.seconds.height()) / 2.0,
            ],
            mix(
                theme.text,
                theme.primary_light,
                if last { 0.35 + 0.65 * pop } else { 0.5 * pop },
            ),
            1.0,
        );
        let beat = if last { 0.26 } else { 0.14 };
        self.scale(pose.scale * (1.0 + beat * pop), |map| {
            batch.transform_from(first, map, [1.0; 4]);
        });
        let misses = self.shown.is_some_and(|s| s.stats.misses > 0);
        let colours = [
            theme.text,
            theme.text,
            if misses {
                theme.error
            } else {
                theme.disabled_text
            },
        ];
        let plates = self.plates();
        for (i, (layout, colour)) in self.stats.iter().zip(colours).enumerate() {
            let ([x, y, w, h], came) = (plates[i], pose.plates[i]);
            let at = [
                x + (w - layout.width()) / 2.0,
                y + (h - layout.height()) / 2.0 + (1.0 - came) * PLATE_RISE * self.unit,
            ];
            push(batch, layout, at, colour, came);
        }
        stats
    }
}

#[cfg(test)]
mod tests;
