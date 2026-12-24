//! The practice bar as it is drawn (ADR-0262): where the notes are over the whole beatmap,
//! the marked part, the place of the play and the buttons. Put away it is not there. The geometry is [`BarLayout`]'s, which also takes the pointer.

use std::sync::Arc;

use slam_osu::beatmap::Beatmap;
use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{
    FamilyId, FontRegistry, GlyphCache, GlyphKey, Layout, LayoutContext, TextStats, TextStyle,
    UI_FAMILY, push_layout,
};
use slam_ui::anim::{ease_in_out_cubic, progress};
use slam_ui::theme::{ColourScheme, Theme, typography};

use crate::metronome_view::{MAX_METRONOME_GLYPHS, MAX_METRONOME_SHAPES, MetronomeView};
use crate::practice::{BUTTONS, BarLayout, PracticePart, PracticeState};

/// Bars of the strip.
pub const STRIP_BARS: usize = 150;
/// The most shapes [`PracticeView::push_shapes`] writes: the bars and the rest of the bar.
pub const MAX_PRACTICE_SHAPES: usize = STRIP_BARS + 40 + MAX_METRONOME_SHAPES;
/// The most glyphs [`PracticeView::push_text`] writes.
pub const MAX_PRACTICE_GLYPHS: usize = 180 + MAX_METRONOME_GLYPHS;

/// The lowest bar, of the strip's height: a stretch with few notes is not a break.
const LOWEST: f32 = 0.06;

// The mockup's sizes, in its pixels (`practice-a.png`); [`BarLayout::unit`] scales them.
const RADIUS: f32 = 18.0;
const PAD: f32 = 22.0;
const BUTTON_RADIUS: f32 = 9.0;
const TITLE_SIZE: f32 = typography::practice::TITLE;
const TITLE_TRACKING: f32 = 1.3;
const TITLE_GAP: f32 = 9.0;
const NOTE_SIZE: f32 = typography::practice::NOTE;
const BUTTON_SIZE: f32 = typography::practice::BUTTON;
const TIME_SIZE: f32 = typography::practice::TIME;
/// The back button's triangle and its room before the text.
const ARROW: [f32; 2] = [7.0, 9.0];
const ARROW_GAP: f32 = 5.0;
const PART_REACH: f32 = 6.0;
const PART_RADIUS: f32 = 7.0;
const PLACE_REACH: f32 = 8.0;
const EDGE: f32 = 3.0;
/// Half of the capitals' height in an em.
const CAP_HALF: f32 = 0.35;
/// The characters of the times and the speed.
const WARM: &str = "0123456789.:×";

/// The bar's texts, already localised.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PracticeLabels {
    pub title: String,
    pub note: String,
    /// What the bar is for, until it is used.
    pub hint: String,
    /// Five seconds back, without the arrow.
    pub back: String,
    pub repeat: String,
    /// Before the speed.
    pub speed: String,
    pub reset: String,
    pub end: String,
    /// The metronome's button and panel.
    pub metronome: crate::metronome_view::MetronomeLabels,
}

/// Where the notes are over the beatmap: worked out once when the play is prepared.
#[derive(Debug, Clone, PartialEq)]
pub struct PracticeStrip {
    /// Heights of the bars, of the strip's height; 0 in a break.
    bars: [f32; STRIP_BARS],
}

impl Default for PracticeStrip {
    fn default() -> Self {
        Self {
            bars: [0.0; STRIP_BARS],
        }
    }
}

impl PracticeStrip {
    /// From the objects' start times, over the span the bar shows: the first object's start
    /// to the last one's end.
    pub fn new(beatmap: &Beatmap) -> PracticeStrip {
        let mut strip = PracticeStrip::default();
        let Some(first) = beatmap.hit_objects.first() else {
            return strip;
        };
        let start = first.start_time;
        let end = beatmap
            .hit_objects
            .iter()
            .map(|object| object.end_time())
            .fold(start, f64::max);
        let length = (end - start).max(1.0);
        let step = length / STRIP_BARS as f64;
        let mut counts = [0_u32; STRIP_BARS];
        for object in &beatmap.hit_objects {
            let at = ((object.start_time - start) / step).max(0.0) as usize;
            counts[at.min(STRIP_BARS - 1)] += 1;
        }
        let most = counts.iter().copied().max().unwrap_or(1).max(1);
        for (i, (bar, count)) in strip.bars.iter_mut().zip(counts).enumerate() {
            let middle = start + (i as f64 + 0.5) * step;
            let resting = beatmap
                .breaks
                .iter()
                .any(|b| middle >= b.start && middle < b.end);
            *bar = if count == 0 && resting {
                0.0
            } else {
                (count as f32 / most as f32).max(LOWEST)
            };
        }
        strip
    }

    pub fn bars(&self) -> &[f32] {
        &self.bars
    }
}

/// How far the bar is open, on its way between away (0) and the whole bar (1).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Opening {
    pub(crate) from: f32,
    pub(crate) to: f32,
    pub(crate) since_ns: u64,
}

impl Opening {
    pub(crate) fn at(&self, now_ns: u64, duration_ns: u64) -> f32 {
        let t = ease_in_out_cubic(progress(self.since_ns, now_ns, duration_ns));
        self.from + (self.to - self.from) * t
    }
}

/// The draw side of the practice bar.
pub struct PracticeView {
    registry: Arc<FontRegistry>,
    family: FamilyId,
    context: LayoutContext,
    labels: PracticeLabels,
    strip: PracticeStrip,
    title: Layout,
    /// What the bar is for, and that nothing is saved.
    notes: [Layout; 2],
    /// Those of [`BUTTONS`]; the speed with its value.
    buttons: [Layout; BUTTONS.len()],
    times: [Layout; 2],
    text: String,
    /// What the fixed and the changing texts were laid out for.
    fixed_unit: f32,
    shown: Option<(f32, i64, i64, u32)>,
    bar: Option<BarLayout>,
    height: f32,
    opening: Option<Opening>,
    /// How far open now.
    amount: f32,
    metronome: MetronomeView,
}

pub(crate) fn faded(colour: Color, alpha: f32) -> Color {
    Color {
        a: colour.a * alpha,
        ..colour
    }
}

fn brighter(colour: Color, by: f32) -> Color {
    Color {
        r: (colour.r * by).min(1.0),
        g: (colour.g * by).min(1.0),
        b: (colour.b * by).min(1.0),
        a: colour.a,
    }
}

/// `ms` as minutes and seconds into `text`.
fn clock(text: &mut String, ms: f64) {
    let seconds = (ms.max(0.0) / 1000.0) as u64;
    text.clear();
    // Digits only, within the capacity.
    let _ = std::fmt::Write::write_fmt(text, format_args!("{}:{:02}", seconds / 60, seconds % 60));
}

fn baseline(layout: &Layout) -> f32 {
    layout
        .lines()
        .first()
        .map_or(layout.height() / 2.0, |line| line.baseline)
}

/// The top of a text of `size` whose capitals are centred on `centre`.
pub(crate) fn optical_top(layout: &Layout, size: f32, centre: f32) -> f32 {
    centre - (baseline(layout) - CAP_HALF * size)
}

impl PracticeView {
    /// The view of the bar over `strip`. Allocates.
    pub fn new(
        registry: Arc<FontRegistry>,
        labels: &PracticeLabels,
        strip: PracticeStrip,
    ) -> PracticeView {
        let family = registry.family(UI_FAMILY).unwrap_or(FamilyId(u32::MAX));
        let mut labels = labels.clone();
        labels.title = labels.title.to_uppercase();
        let metronome = MetronomeView::new(Arc::clone(&registry), &labels.metronome);
        let mut view = PracticeView {
            registry,
            family,
            context: LayoutContext::new(),
            labels,
            strip,
            title: Layout::new(),
            notes: std::array::from_fn(|_| Layout::new()),
            buttons: std::array::from_fn(|_| Layout::new()),
            times: std::array::from_fn(|_| Layout::new()),
            text: String::with_capacity(96),
            fixed_unit: 0.0,
            shown: None,
            bar: None,
            height: 0.0,
            opening: None,
            amount: 0.0,
            metronome,
        };
        // Room for every text, so that a change lays out without allocating.
        view.text.push_str(&view.labels.speed);
        view.text.push_str(" 0.00× 000:00");
        view.lay_out_fixed(1.0);
        view.lay_out_changing((1.0, 6_000_000, 6_000_000, 200));
        view.shown = None;
        view.fixed_unit = 0.0;
        view
    }

    fn lay_out(
        context: &mut LayoutContext,
        registry: &FontRegistry,
        family: FamilyId,
        (size, weight): (f32, u16),
        text: &str,
        layout: &mut Layout,
    ) {
        context.layout_into(
            registry,
            text,
            &TextStyle::new(family, weight, size),
            layout,
        );
    }

    fn lay_out_fixed(&mut self, unit: f32) {
        self.fixed_unit = unit;
        let (context, registry, family) = (&mut self.context, &*self.registry, self.family);
        let labels = &self.labels;
        let [hint, note] = &mut self.notes;
        for (text, size, weight, layout) in [
            (&labels.title, TITLE_SIZE, typography::CAPS, &mut self.title),
            (&labels.hint, NOTE_SIZE, typography::BODY, hint),
            (&labels.note, NOTE_SIZE, typography::BODY, note),
        ] {
            Self::lay_out(
                context,
                registry,
                family,
                (size * unit, weight),
                text,
                layout,
            );
        }
        self.title
            .track_heading(&self.labels.title, TITLE_TRACKING * unit);
        let [back, repeat, _, metronome, reset, end] = &mut self.buttons;
        for (text, layout) in [
            (&labels.back, back),
            (&labels.repeat, repeat),
            (&labels.metronome.title, metronome),
            (&labels.reset, reset),
            (&labels.end, end),
        ] {
            let face = (BUTTON_SIZE * unit, typography::STRONG);
            Self::lay_out(context, registry, family, face, text, layout);
        }
    }

    /// The speed and the times, of `(unit, place, length, speed in hundredths)`.
    fn lay_out_changing(&mut self, shown: (f32, i64, i64, u32)) {
        self.shown = Some(shown);
        let (unit, place, length, speed) = shown;
        self.text.clear();
        // Within the capacity reserved.
        let _ = std::fmt::Write::write_fmt(
            &mut self.text,
            format_args!("{} {}.{:02}×", self.labels.speed, speed / 100, speed % 100),
        );
        let face = (BUTTON_SIZE * unit, typography::STRONG);
        Self::lay_out(
            &mut self.context,
            &self.registry,
            self.family,
            face,
            &self.text,
            &mut self.buttons[2],
        );
        for (i, seconds) in [place, length].into_iter().enumerate() {
            clock(&mut self.text, seconds as f64 * 1000.0);
            let face = (TIME_SIZE * unit, typography::BODY);
            Self::lay_out(
                &mut self.context,
                &self.registry,
                self.family,
                face,
                &self.text,
                &mut self.times[i],
            );
        }
    }

    /// Asks `glyphs` for the characters at the sizes of a window of `width` × `height`
    /// pixels. Returns how many are not ready yet.
    pub fn request_glyphs(&mut self, glyphs: &mut GlyphCache, width: f32, height: f32) -> usize {
        let unit = BarLayout::new(width, height).unit;
        self.lay_out_fixed(unit);
        self.lay_out_changing((unit, 0, 0, 100));
        let mut pending = self.metronome.request_glyphs(glyphs, width, height);
        let mut count = |layout: &Layout| {
            pending += layout
                .glyphs()
                .iter()
                .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), slam_text::Glyph::Pending))
                .count();
        };
        for layout in std::iter::once(&self.title)
            .chain(&self.notes)
            .chain(&self.buttons)
        {
            count(layout);
        }
        for size in [BUTTON_SIZE, TIME_SIZE] {
            let weight = if size == BUTTON_SIZE {
                typography::STRONG
            } else {
                typography::BODY
            };
            Self::lay_out(
                &mut self.context,
                &self.registry,
                self.family,
                (size * unit, weight),
                WARM,
                &mut self.times[0],
            );
            count(&self.times[0]);
        }
        self.shown = None;
        pending
    }

    /// Follows `state` on a window of `width` × `height` pixels with the play at game time
    /// `time`, at engine time `now_ns`; the bar moves over `motion_ns`. Call once a frame
    /// before pushing. Allocation-free once warm.
    pub fn update(
        &mut self,
        width: f32,
        height: f32,
        state: &PracticeState,
        time: f64,
        now_ns: u64,
        motion_ns: u64,
    ) {
        self.metronome
            .update(width, height, &state.metronome, now_ns, motion_ns);
        if !state.on {
            self.opening = None;
            self.bar = None;
            return;
        }
        let to = if state.open { 1.0 } else { 0.0 };
        let opening = self.opening.get_or_insert(Opening {
            from: 0.0,
            to,
            since_ns: state.open_since_ns,
        });
        if opening.to != to {
            // Turned round on the way: on from where it is.
            *opening = Opening {
                from: opening.at(state.open_since_ns, motion_ns),
                to,
                since_ns: state.open_since_ns,
            };
        }
        self.amount = opening.at(now_ns, motion_ns);
        let bar = BarLayout::new(width, height);
        self.bar = Some(bar);
        self.height = height;
        if self.fixed_unit != bar.unit {
            self.lay_out_fixed(bar.unit);
        }
        let seconds = |ms: f64| (ms.max(0.0) / 1000.0) as i64;
        let time = state.scrub.unwrap_or(time);
        let (first, last) = state.range;
        let shown = (
            bar.unit,
            seconds(time.min(last) - first),
            seconds(last - first),
            (state.speed * 100.0).round().max(0.0) as u32,
        );
        if self.shown != Some(shown) {
            self.lay_out_changing(shown);
        }
    }

    /// How far down the bar is while it comes or goes; it only fades when it does not
    /// `move`.
    fn drop(&self, bar: &BarLayout, moves: bool) -> f32 {
        if moves {
            (self.height - bar.plate[1]) * (1.0 - self.amount)
        } else {
            0.0
        }
    }

    /// Where `time` is along the strip, 0 to 1.
    fn place(state: &PracticeState, time: f64) -> f32 {
        let (first, last) = state.range;
        ((time - first) / (last - first).max(1.0)).clamp(0.0, 1.0) as f32
    }

    /// Writes the bar for `state` at game time `time`. Allocation-free once
    /// `batch` has room for [`MAX_PRACTICE_SHAPES`].
    pub fn push_shapes(
        &self,
        batch: &mut ShapeBatch,
        state: &PracticeState,
        time: f64,
        white: AtlasRegion,
        scheme: ColourScheme,
        moves: bool,
    ) {
        let Some(bar) = self.bar.filter(|_| state.on) else {
            return;
        };
        let theme = Theme::new(scheme, 1.0);
        let u = bar.unit;
        let rect = |batch: &mut ShapeBatch, [x, y, w, h]: [f32; 4], radius: f32, colour: Color| {
            batch.push_shape(&Shape {
                radius: radius.min(w / 2.0).min(h / 2.0),
                ..Shape::new(white.texture, white.uv, [x, y], [w, h], colour)
            });
        };
        let at = Self::place(state, state.scrub.unwrap_or(time));
        let alpha = self.amount;
        if alpha <= 0.0 {
            return;
        }
        let dy = self.drop(&bar, moves);
        let down = |[x, y, w, h]: [f32; 4]| [x, y + dy, w, h];
        let plate = down(bar.plate);
        // The mockup's `0 18px 44px`.
        let drop = 18.0 * u;
        batch.push_shape(&Shape {
            radius: RADIUS * u,
            glow: 44.0 * u,
            shadow: true,
            phase: drop,
            ..Shape::new(
                white.texture,
                white.uv,
                [plate[0], plate[1] + drop],
                [plate[2], plate[3]],
                Color {
                    a: 0.6 * alpha,
                    ..Color::BLACK
                },
            )
        });
        rect(batch, plate, RADIUS * u, faded(theme.bg[0], 0.9 * alpha));
        for (i, button) in bar.buttons.into_iter().enumerate() {
            let hover = state.hover == Some(BUTTONS[i]);
            let on = match BUTTONS[i] {
                PracticePart::Loop => state.looping,
                PracticePart::Metronome => state.metronome.config.on,
                _ => false,
            };
            let fill = if on {
                Color::mix(theme.primary, theme.text, if hover { 0.15 } else { 0.0 })
            } else if hover {
                theme.bg[4]
            } else {
                theme.bg[3]
            };
            rect(batch, down(button), BUTTON_RADIUS * u, faded(fill, alpha));
        }
        self.push_arrow(batch, &bar, dy, white, faded(theme.text, alpha));
        let [x, y, w, h] = down(bar.strip);
        if let Some((from, to)) = state.part {
            let (from, to) = (Self::place(state, from), Self::place(state, to));
            let region = [
                x + w * from,
                y - PART_REACH * u,
                w * (to - from),
                h + 2.0 * PART_REACH * u,
            ];
            let strength = if state.looping { 1.0 } else { 0.5 };
            rect(
                batch,
                region,
                PART_RADIUS * u,
                faded(theme.primary, 0.18 * strength * alpha),
            );
            for edge in [region[0], region[0] + region[2] - EDGE * u] {
                rect(
                    batch,
                    [edge, region[1], EDGE * u, region[3]],
                    EDGE * u / 2.0,
                    faded(theme.primary, strength * alpha),
                );
            }
        }
        if state.metronome.open || self.metronome.shows() {
            self.metronome
                .push_shapes(batch, &state.metronome, white, &theme, moves);
        }
        let step = w / STRIP_BARS as f32;
        let wide = (step - 2.0 * u).max(1.0);
        let ahead = brighter(theme.bg[4], 1.7);
        for (i, height) in self.strip.bars.iter().enumerate() {
            if *height <= 0.0 {
                continue;
            }
            let tall = (height * h).max(1.0);
            let passed = (i as f32 + 0.5) / (STRIP_BARS as f32) < at;
            let colour = if passed { theme.primary } else { ahead };
            rect(
                batch,
                [x + i as f32 * step + u, y + h - tall, wide, tall],
                2.0 * u,
                faded(colour, alpha),
            );
        }
        rect(
            batch,
            [
                x + w * at - EDGE * u / 2.0,
                y - PLACE_REACH * u,
                EDGE * u,
                h + 2.0 * PLACE_REACH * u,
            ],
            EDGE * u / 2.0,
            faded(theme.text, alpha),
        );
    }

    /// Where the back button's arrow and text begin: the two centred as one.
    fn back_start(&self, bar: &BarLayout) -> f32 {
        let [x, _, w, _] = bar.buttons[0];
        let room = (ARROW[0] + ARROW_GAP) * bar.unit + self.buttons[0].width();
        x + (w - room) / 2.0
    }

    /// The triangle pointing back, of upright slices (the font has no such sign).
    fn push_arrow(
        &self,
        batch: &mut ShapeBatch,
        bar: &BarLayout,
        dy: f32,
        white: AtlasRegion,
        colour: Color,
    ) {
        const SLICES: usize = 7;
        let [_, y, _, h] = bar.buttons[0];
        let (wide, tall) = (ARROW[0] * bar.unit, ARROW[1] * bar.unit);
        let (left, centre) = (self.back_start(bar), y + dy + h / 2.0);
        let slice = wide / SLICES as f32;
        for i in 0..SLICES {
            let reach = tall * (i as f32 + 0.5) / SLICES as f32;
            batch.push_shape(&Shape::new(
                white.texture,
                white.uv,
                [left + i as f32 * slice, centre - reach / 2.0],
                [slice, reach],
                colour,
            ));
        }
    }

    /// Writes the bar's texts, as laid out by [`PracticeView::update`].
    pub fn push_text(
        &self,
        batch: &mut SpriteBatch,
        state: &PracticeState,
        glyphs: &mut GlyphCache,
        scheme: ColourScheme,
        moves: bool,
    ) -> TextStats {
        let mut stats = TextStats::default();
        let Some(bar) = self.bar.filter(|_| state.on && self.amount > 0.0) else {
            return stats;
        };
        let theme = Theme::new(scheme, 1.0);
        let (u, alpha) = (bar.unit, self.amount);
        let dy = self.drop(&bar, moves);
        let mut push = |layout: &Layout, at: [f32; 2], colour: Color| {
            let drawn = push_layout(batch, layout, at, faded(colour, alpha), glyphs);
            stats.drawn += drawn.drawn;
            stats.pending += drawn.pending;
        };
        let [_, row_y, _, row_h] = bar.buttons[0];
        let centre = row_y + dy + row_h / 2.0;
        let left = bar.plate[0] + PAD * u;
        let title_top = optical_top(&self.title, TITLE_SIZE * u, centre);
        push(&self.title, [left, title_top], theme.primary_light);
        // The note on the title's baseline.
        let note = &self.notes[usize::from(state.used)];
        push(
            note,
            [
                left + self.title.width() + TITLE_GAP * u,
                title_top + baseline(&self.title) - baseline(note),
            ],
            theme.notice_detail,
        );
        for (i, (layout, [x, _, w, _])) in self.buttons.iter().zip(bar.buttons).enumerate() {
            let at = if i == 0 {
                self.back_start(&bar) + (ARROW[0] + ARROW_GAP) * u
            } else {
                x + (w - layout.width()) / 2.0
            };
            push(
                layout,
                [at, optical_top(layout, BUTTON_SIZE * u, centre)],
                theme.text,
            );
        }
        let [x, _, w, _] = bar.strip;
        let y = bar.times_y + dy;
        let [now, length] = &self.times;
        push(now, [x, y], theme.notice_detail);
        push(length, [x + w - length.width(), y], theme.notice_detail);
        let panel = self
            .metronome
            .push_text(batch, &state.metronome, glyphs, &theme, moves);
        stats.drawn += panel.drawn;
        stats.pending += panel.pending;
        stats
    }
}

#[cfg(test)]
mod tests;
