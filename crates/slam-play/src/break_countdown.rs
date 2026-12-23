//! The time left in a break as SLAM shows it: a ring that runs out round the seconds, the
//! attempt so far under it, and at the break's end the ring closes on the place of the next
//! object, where the eyes have to be.

use std::sync::Arc;

use slam_osu::breaks::{BREAK_FADE_DURATION, Period};
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{
    FamilyId, FontRegistry, GlyphCache, GlyphKey, Layout, LayoutContext, TextStats, TextStyle,
    UI_FAMILY, push_layout,
};
use slam_ui::anim::{ease_in_out_cubic, ease_out_cubic};
use slam_ui::hud_layout::unit_scale;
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
/// The stats' line under the ring, and the room between its parts.
const STATS_GAP: f32 = 30.0;
const STATS_ROOM: f32 = 22.0;

/// How long before the end of the overlay the ring starts closing on the next object, ms.
const CLOSING_MS: f64 = 700.0;
/// What is left of the ring's radius there.
const CLOSED: f32 = 0.3;

/// Dots of the ring's arc at most: close enough to read as one stroke.
const ARC_DOTS: usize = 240;
/// The most shapes [`BreakCountdownView::push_shapes`] writes: the track and the arc.
pub const MAX_BREAK_SHAPES: usize = ARC_DOTS + 4;
/// The most glyphs [`BreakCountdownView::push_text`] writes.
pub const MAX_BREAK_GLYPHS: usize = 48;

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

/// Where the ring is at a moment of a break.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakPose {
    /// The ring's opacity, and that of the texts, which go first.
    pub alpha: f32,
    pub text: f32,
    /// The part of the break left, 1 to 0.
    pub left: f32,
    /// The ring's radius, of its full one.
    pub radius: f32,
    /// How far the ring has gone from the middle to the next object.
    pub closing: f32,
    /// The whole seconds left to the break's end.
    pub seconds: u32,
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
        let opened = ease_out_cubic(part(period.start, BREAK_FADE_DURATION));
        // A short break has no time for the whole way.
        let closing_ms = CLOSING_MS.min(period.duration());
        let closing = ease_in_out_cubic(part(end - closing_ms, closing_ms));
        let gone = part(end - closing_ms * 0.35, closing_ms * 0.35);
        Some(BreakPose {
            alpha: opened * (1.0 - gone),
            text: opened * (1.0 - part(end - closing_ms, closing_ms * 0.4)),
            left: ((period.end - time) / period.duration()).clamp(0.0, 1.0) as f32,
            radius: (1.0 + 0.25 * (1.0 - opened)) * (1.0 - (1.0 - CLOSED) * closing),
            closing,
            seconds: ((end - time) / 1000.0).ceil().max(0.0) as u32,
        })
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

    /// The ring's middle: the window's, on its way to `next`, the next object in window
    /// pixels.
    fn centre(&self, pose: &BreakPose, next: Option<[f32; 2]>) -> [f32; 2] {
        let middle = [self.width / 2.0, self.height / 2.0];
        next.map_or(middle, |next| {
            std::array::from_fn(|i| middle[i] + (next[i] - middle[i]) * pose.closing)
        })
    }

    /// Writes the ring for `state` at game time `time`; it closes on the next object only
    /// when it `moves` (the animations are full). Allocation-free once `batch` has
    /// room for [`MAX_BREAK_SHAPES`].
    #[allow(clippy::too_many_arguments)]
    pub fn push_shapes(
        &self,
        batch: &mut ShapeBatch,
        state: &ServiceState,
        time: f64,
        next: Option<[f32; 2]>,
        white: AtlasRegion,
        scheme: ColourScheme,
        moves: bool,
    ) {
        let Some(mut pose) = Self::period(state).and_then(|p| BreakPose::of(p, time)) else {
            return;
        };
        if !moves {
            // Without full animations the ring stands and only fades.
            pose.radius = 1.0;
            pose.closing = 0.0;
        }
        if pose.alpha <= 0.0 {
            return;
        }
        let theme = Theme::new(scheme, 1.0);
        let [cx, cy] = self.centre(&pose, next);
        let radius = RADIUS * self.unit * pose.radius;
        let stroke = STROKE * self.unit;
        let faded = |colour: Color, alpha: f32| Color {
            a: colour.a * alpha * pose.alpha,
            ..colour
        };
        // The track; closing on the object it takes the accent, as an approach circle does.
        let track = mix(Color::WHITE, theme.accent, pose.closing);
        let outer = radius + stroke / 2.0;
        batch.push_shape(&Shape {
            radius: outer,
            outline: stroke,
            ..Shape::new(
                white.texture,
                white.uv,
                [cx - outer, cy - outer],
                [2.0 * outer, 2.0 * outer],
                faded(track, 0.14 + 0.76 * pose.closing),
            )
        });
        if pose.left <= 0.0 {
            return;
        }
        let length = std::f32::consts::TAU * pose.left * radius;
        let steps = ((length / (stroke * 0.4)).ceil() as usize).clamp(1, ARC_DOTS - 1);
        for k in 0..=steps {
            let angle = std::f32::consts::TAU * pose.left * k as f32 / steps as f32;
            batch.push_shape(&Shape {
                radius: stroke / 2.0,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [
                        cx + radius * angle.sin() - stroke / 2.0,
                        cy - radius * angle.cos() - stroke / 2.0,
                    ],
                    [stroke, stroke],
                    faded(theme.accent, 1.0),
                )
            });
        }
    }

    /// Writes the seconds and the stats for `state` at game time `time`, as laid out by
    /// [`BreakCountdownView::update`].
    pub fn push_text(
        &self,
        batch: &mut SpriteBatch,
        state: &ServiceState,
        time: f64,
        glyphs: &mut GlyphCache,
        scheme: ColourScheme,
    ) -> TextStats {
        let mut stats = TextStats::default();
        let pose = Self::period(state).and_then(|p| BreakPose::of(p, time));
        let Some(pose) = pose.filter(|p| p.text > 0.0 && self.shown.is_some()) else {
            return stats;
        };
        let theme = Theme::new(scheme, 1.0);
        let ink = |colour: Color| Color {
            a: colour.a * pose.text,
            ..colour
        };
        let mut push = |layout: &Layout, at: [f32; 2], colour: Color| {
            let drawn = push_layout(batch, layout, at, ink(colour), glyphs);
            stats.drawn += drawn.drawn;
            stats.pending += drawn.pending;
        };
        let (cx, cy) = (self.width / 2.0, self.height / 2.0);
        push(
            &self.seconds,
            [
                cx - self.seconds.width() / 2.0,
                cy - self.seconds.height() / 2.0,
            ],
            theme.text,
        );
        let room = STATS_ROOM * self.unit;
        let whole: f32 = self.stats.iter().map(Layout::width).sum::<f32>() + 2.0 * room;
        let y = cy + (RADIUS + STATS_GAP) * self.unit;
        let mut x = cx - whole / 2.0;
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
        for (layout, colour) in self.stats.iter().zip(colours) {
            push(layout, [x, y], colour);
            x += layout.width() + room;
        }
        stats
    }
}

#[cfg(test)]
mod tests;
