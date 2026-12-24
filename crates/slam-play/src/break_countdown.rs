//! The time left in a break as SLAM shows it (ADR-0278): a line that grows out of the
//! middle of the screen and shortens back into it, the seconds in small figures over it, the
//! attempt so far under it.

use std::sync::Arc;

use slam_osu::breaks::{BREAK_FADE_DURATION, Period};
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::{
    FamilyId, FontRegistry, GlyphCache, GlyphKey, Layout, LayoutContext, TextStats, TextStyle,
    UI_FAMILY,
};
use slam_ui::anim::{ease_in_out_cubic, ease_out_cubic};
use slam_ui::hud_layout::unit_scale;
use slam_ui::text::push_text;
use slam_ui::theme::{ColourScheme, Theme};

use crate::hit_error::LAZER_PIXELS_PER_UNIT;
use crate::hud::format_accuracy;
use crate::service::{BreakDisplay, ServiceState};

/// The figures are lighter than any other text: the line is what shows the time.
const WEIGHT: u16 = slam_ui::theme::typography::LIGHT;

// The mockup's sizes, in pixels of a 1080 high window (`break/horizon-variants.png`, 4b).
const HEIGHT: f32 = 1080.0;
/// The line's half at the break's start and what is left of it at the end, and its stroke.
const LINE: f32 = 760.0;
const LINE_LEAST: f32 = 40.0;
const STROKE: f32 = 4.0;
/// The side of the mark in the middle, turned on its corner.
const MARK: f32 = 15.0;
const SECONDS_SIZE: f32 = 46.0;
const STATS_SIZE: f32 = 24.0;
/// From the line to the middle of the seconds and of the stats.
const SECONDS_OVER: f32 = 50.0;
const STATS_UNDER: f32 = 48.0;
/// Between two of the stats, and the dot there.
const STATS_GAP: f32 = 44.0;
const DOT: f32 = 5.0;
/// How far from its place, towards the line, a text comes.
const TEXT_RISE: f32 = 14.0;

/// The line grows for this long, ms.
const GROW_MS: f64 = 620.0;
/// When the seconds come, how long after them the stats do, and how long one takes, ms.
const TEXTS_AFTER_MS: f64 = 220.0;
const TEXTS_STAGGER_MS: f64 = 120.0;
const TEXT_MS: f64 = 340.0;
/// How long the overlay goes at the break's end, ms.
const GONE_MS: f64 = 320.0;
/// A second's beat takes this long to settle, ms.
const BEAT_MS: f64 = 420.0;
/// The last seconds beat stronger, in the accent.
const LAST_SECONDS: u32 = 3;

/// The most shapes [`BreakCountdownView::push_shapes`] writes: the ground, the line's halves,
/// the mark with its light, and the dots.
pub const MAX_BREAK_SHAPES: usize = 10;
/// The most glyphs [`BreakCountdownView::push_text`] writes, their shadows included.
pub const MAX_BREAK_GLYPHS: usize = 96;

/// Every character shown, laid out once so that the glyphs are ready before the first break.
const WARM: &str = "0123456789.%x×";

/// The attempt so far, as the row under the line shows it.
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
    /// How far the line has grown.
    pub grown: f32,
    /// The size of everything, of its full one.
    pub scale: f32,
    /// How far the seconds and the stats have come.
    pub texts: [f32; 2],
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
        let speed = (period.duration() / (2.0 * GROW_MS)).min(1.0);
        let opened = ease_out_cubic(part(period.start, BREAK_FADE_DURATION * speed));
        let gone_ms = GONE_MS * speed;
        let gone = ease_in_out_cubic(part(end - gone_ms, gone_ms));
        let left = end - time;
        Some(BreakPose {
            alpha: opened * (1.0 - gone),
            left: ((period.end - time) / period.duration()).clamp(0.0, 1.0) as f32,
            grown: ease_out_cubic(part(period.start, GROW_MS * speed)),
            // It draws together as it goes.
            scale: 1.0 - 0.3 * gone,
            texts: std::array::from_fn(|i| {
                let from = TEXTS_AFTER_MS + TEXTS_STAGGER_MS * i as f64;
                ease_out_cubic(part(period.start + from * speed, TEXT_MS * speed))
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
            grown: 1.0,
            scale: 1.0,
            texts: [1.0; 2],
            since_second: f64::INFINITY,
            ..self
        }
    }

    /// How strong the second's beat still is, 1 right after the number changed.
    fn beat(&self) -> f32 {
        1.0 - ease_out_cubic((self.since_second / BEAT_MS).min(1.0) as f32)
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
    /// pixels, with `stats` under the line. Call once a frame before pushing.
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

    /// The stats shown: the misses only when there are any.
    fn stats_shown(&self) -> usize {
        let misses = self.shown.is_some_and(|s| s.stats.misses > 0);
        if misses { 3 } else { 2 }
    }

    /// The left edges of the stats, in a row about the window's middle.
    fn stats_at(&self) -> [f32; 3] {
        let gap = STATS_GAP * self.unit;
        let shown = &self.stats[..self.stats_shown()];
        let whole = shown.iter().map(Layout::width).sum::<f32>() + gap * (shown.len() - 1) as f32;
        let mut x = (self.width - whole) / 2.0;
        std::array::from_fn(|i| {
            let at = x;
            x += self.stats[i].width() + gap;
            at
        })
    }

    /// Writes the line, its mark and the dots between the stats for `state` at game time
    /// `time`; without full animations (`moves`) they only fade and the line shortens.
    /// Allocation-free once `batch` has room for [`MAX_BREAK_SHAPES`].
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
        let u = self.unit;
        let [cx, cy] = [self.width / 2.0, self.height / 2.0];
        let faded = |colour: Color, alpha: f32| Color {
            a: colour.a * alpha * pose.alpha,
            ..colour
        };
        let plate = |x: f32, y: f32, w: f32, h: f32, colour: Color| {
            Shape::new(white.texture, white.uv, [x, y], [w, h], colour)
        };
        let first = batch.len();
        // A soft dark ground: the texts read over any background. A shadow is outside its
        // shape, so the shape hides under the mark.
        let seed = 0.5 * MARK * u;
        batch.push_shape(&Shape {
            radius: seed / 2.0,
            glow: 170.0 * u,
            shadow: true,
            ..plate(
                cx - seed / 2.0,
                cy - seed / 2.0,
                seed,
                seed,
                faded(Color::BLACK, 0.6),
            )
        });
        let last = pose.seconds <= LAST_SECONDS;
        let beat = pose.beat();
        let strength = if last { beat } else { 0.35 * beat };
        let ink = Color::mix(theme.primary_light, Color::WHITE, 0.55 * strength);
        // Within the window where it is narrower than the mockup's 16:9.
        let longest = (LINE * u).min(cx);
        let least = LINE_LEAST * u;
        let half = (least + (longest - least) * pose.left) * pose.grown;
        let stroke = STROKE * u * (1.0 + 0.5 * strength);
        let (y, clear) = (cy - stroke / 2.0, faded(ink, 0.0));
        for (x, from, to) in [
            (cx - half, clear, faded(ink, 1.0)),
            (cx, faded(ink, 1.0), clear),
        ] {
            let side = Shape {
                gradient: Some(Gradient::Horizontal(to)),
                ..plate(x, y, half, stroke, from)
            };
            batch.push_shape(&side);
        }
        // The mark's light, stronger on the beat.
        let side = MARK * u * (1.0 + 0.45 * strength);
        let mark = plate(cx - side / 2.0, cy - side / 2.0, side, side, Color::WHITE);
        let turned = batch.len();
        batch.push_shape(&Shape {
            glow: (14.0 + 16.0 * strength) * u,
            colour: faded(theme.accent, 0.45 + 0.55 * strength),
            ..mark
        });
        batch.push_shape(&Shape {
            radius: 1.5 * u,
            colour: faded(Color::WHITE, 1.0),
            ..mark
        });
        let quarter = Affine::about([cx, cy], 1.0, std::f32::consts::FRAC_PI_4, [0.0; 2]);
        batch.transform_from(turned, &quarter, [1.0; 4]);
        if self.shown.is_some() {
            let at = self.stats_at();
            let came = pose.texts[1];
            let y = cy + (STATS_UNDER - TEXT_RISE * (1.0 - came)) * u;
            let dot = DOT * u;
            for x in &at[1..self.stats_shown()] {
                let x = x - STATS_GAP * u / 2.0;
                let colour = faded(theme.text, 0.45 * came);
                batch.push_shape(&Shape {
                    radius: dot / 2.0,
                    ..plate(x - dot / 2.0, y - dot / 2.0, dot, dot, colour)
                });
            }
        }
        self.scale(pose.scale, |map| batch.transform_from(first, map, [1.0; 4]));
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
        let [cx, cy] = [self.width / 2.0, self.height / 2.0];
        let last = pose.seconds <= LAST_SECONDS;
        let [seconds, row] = pose.texts;
        // Each comes out of the line, the seconds up and the stats down.
        let y = cy - (SECONDS_OVER - TEXT_RISE * (1.0 - seconds)) * self.unit;
        push(
            batch,
            &self.seconds,
            [
                cx - self.seconds.width() / 2.0,
                y - self.seconds.height() / 2.0,
            ],
            if last {
                Color::mix(theme.text, theme.primary_light, 0.8 * pose.beat())
            } else {
                theme.text
            },
            seconds,
        );
        let y = cy + (STATS_UNDER - TEXT_RISE * (1.0 - row)) * self.unit;
        let colours = [theme.text, theme.text, theme.error];
        let shown = self.stats[..self.stats_shown()].iter();
        for ((layout, x), colour) in shown.zip(self.stats_at()).zip(colours) {
            push(
                batch,
                layout,
                [x, y - layout.height() / 2.0],
                colour,
                0.85 * row,
            );
        }
        self.scale(pose.scale, |map| batch.transform_from(first, map, [1.0; 4]));
        stats
    }
}

#[cfg(test)]
mod tests;
