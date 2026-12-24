//! The metronome's panel over the practice bar, as it is drawn (ADR-0268). Its geometry is
//! [`PanelLayout`]'s, which also takes the pointer.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{
    FamilyId, FontRegistry, GlyphCache, GlyphKey, Layout, LayoutContext, TextStats, TextStyle,
    UI_FAMILY, push_layout,
};
use slam_ui::anim::{Towards, ease_out_cubic};
use slam_ui::theme::{Theme, typography};

use crate::metronome::{DIVISIONS, MetronomePart, MetronomeSound, MetronomeState, PanelLayout};
use crate::practice_view::{Opening, faded, optical_top};

/// The most shapes and glyphs the panel writes.
pub const MAX_METRONOME_SHAPES: usize = 48;
pub const MAX_METRONOME_GLYPHS: usize = 320;

// The mockup's sizes, in its pixels.
const TITLE: f32 = typography::practice::PANEL_TITLE;
const LABEL: f32 = typography::practice::PANEL_LABEL;
const HINT: f32 = typography::practice::PANEL_HINT;
const CHOICE: f32 = typography::practice::BUTTON;
/// How long a control takes to its new place, ns, and a beat's light to fade.
const CONTROL_NS: u64 = 160_000_000;
const BEAT_NS: f32 = 260_000_000.0;
/// How far the panel rises as it comes.
const RISE: f32 = 14.0;

/// The panel's texts, already localised.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MetronomeLabels {
    pub title: String,
    /// Before the tempo and the bar: "From the map:"; and the tempo's unit.
    pub tempo: String,
    pub bpm: String,
    pub volume: String,
    pub division: String,
    pub sound: String,
    /// By [`MetronomeSound::ALL`].
    pub sounds: [String; 3],
    pub accent: String,
    pub accent_hint: String,
}

/// The draw side.
pub struct MetronomeView {
    registry: Arc<FontRegistry>,
    family: FamilyId,
    context: LayoutContext,
    labels: MetronomeLabels,
    /// Title, volume, division, sound, accent, its hint.
    fixed: [Layout; 6],
    divisions: [Layout; DIVISIONS.len()],
    sounds: [Layout; 3],
    /// The tempo and the volume, and what they were laid out for.
    changing: [Layout; 2],
    shown: Option<(f32, u32, u8, u32)>,
    fixed_unit: f32,
    text: String,
    layout: Option<PanelLayout>,
    opening: Option<Opening>,
    amount: f32,
    now_ns: u64,
    /// The controls on their way: the switch, the accent, the division and the sound.
    controls: [Towards; 4],
    settled: bool,
}

impl MetronomeView {
    /// Allocates.
    pub fn new(registry: Arc<FontRegistry>, labels: &MetronomeLabels) -> MetronomeView {
        let family = registry.family(UI_FAMILY).unwrap_or(FamilyId(u32::MAX));
        let mut view = MetronomeView {
            registry,
            family,
            context: LayoutContext::new(),
            labels: labels.clone(),
            fixed: std::array::from_fn(|_| Layout::new()),
            divisions: std::array::from_fn(|_| Layout::new()),
            sounds: std::array::from_fn(|_| Layout::new()),
            changing: std::array::from_fn(|_| Layout::new()),
            shown: None,
            fixed_unit: 0.0,
            text: String::with_capacity(labels.tempo.len() + labels.bpm.len() + 48),
            layout: None,
            opening: None,
            amount: 0.0,
            now_ns: 0,
            controls: [Towards::default(); 4],
            settled: false,
        };
        // Room for every text, so that a change lays out without allocating.
        view.lay_out_fixed(1.0);
        view.lay_out_changing((1.0, 99_999, 16, 100));
        view.shown = None;
        view.fixed_unit = 0.0;
        view
    }

    fn line(&mut self, which: Which, size: f32, weight: u16) {
        let text: &str = match which {
            Which::Fixed(0) => &self.labels.title,
            Which::Fixed(1) => &self.labels.volume,
            Which::Fixed(2) => &self.labels.division,
            Which::Fixed(3) => &self.labels.sound,
            Which::Fixed(4) => &self.labels.accent,
            Which::Fixed(_) => &self.labels.accent_hint,
            Which::Sound(i) => &self.labels.sounds[i],
            Which::Division(_) | Which::Changing(_) => &self.text,
        };
        let layout = match which {
            Which::Fixed(i) => &mut self.fixed[i],
            Which::Sound(i) => &mut self.sounds[i],
            Which::Division(i) => &mut self.divisions[i],
            Which::Changing(i) => &mut self.changing[i],
        };
        self.context.layout_into(
            &self.registry,
            text,
            &TextStyle::new(self.family, weight, size),
            layout,
        );
    }

    fn lay_out_fixed(&mut self, unit: f32) {
        self.fixed_unit = unit;
        self.line(Which::Fixed(0), TITLE * unit, typography::STRONG);
        for i in 1..5 {
            self.line(Which::Fixed(i), LABEL * unit, typography::BODY);
        }
        self.line(Which::Fixed(5), HINT * unit, typography::BODY);
        for i in 0..self.sounds.len() {
            self.line(Which::Sound(i), CHOICE * unit, typography::BODY);
        }
        for (i, division) in DIVISIONS.into_iter().enumerate() {
            self.text.clear();
            let _ = match division {
                1 => write!(self.text, "1"),
                n => write!(self.text, "1/{n}"),
            };
            self.line(Which::Division(i), CHOICE * unit, typography::BODY);
        }
    }

    /// The tempo and the volume, of `(unit, tempo, beats a bar, percent)`.
    fn lay_out_changing(&mut self, shown: (f32, u32, u8, u32)) {
        self.shown = Some(shown);
        let (unit, bpm, beats, volume) = shown;
        self.text.clear();
        // Within the capacity reserved.
        let _ = write!(
            self.text,
            "{} {bpm} {} · {beats}/4",
            self.labels.tempo, self.labels.bpm
        );
        self.line(Which::Changing(0), HINT * unit, typography::BODY);
        self.text.clear();
        let _ = write!(self.text, "{volume}%");
        self.line(Which::Changing(1), CHOICE * unit, typography::STRONG);
    }

    fn layouts(&self) -> impl Iterator<Item = &Layout> {
        self.fixed
            .iter()
            .chain(&self.divisions)
            .chain(&self.sounds)
            .chain(&self.changing)
    }

    /// As [`crate::practice_view::PracticeView::request_glyphs`].
    pub fn request_glyphs(&mut self, glyphs: &mut GlyphCache, width: f32, height: f32) -> usize {
        let unit = PanelLayout::new(width, height).unit;
        self.lay_out_fixed(unit);
        let mut pending = 0;
        // Every digit at both sizes.
        for shown in [(unit, 1_234_567, 4, 890), (unit, 890, 4, 1_234_567)] {
            self.lay_out_changing(shown);
            pending += self
                .layouts()
                .flat_map(Layout::glyphs)
                .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), slam_text::Glyph::Pending))
                .count();
        }
        self.shown = None;
        pending
    }

    /// Whether any of it shows.
    pub fn shows(&self) -> bool {
        self.amount > 0.0
    }

    /// Follows `state` as [`crate::practice_view::PracticeView::update`] does its own.
    /// Allocation-free once warm.
    pub fn update(
        &mut self,
        width: f32,
        height: f32,
        state: &MetronomeState,
        now_ns: u64,
        motion_ns: u64,
    ) {
        self.now_ns = now_ns;
        let to = if state.open { 1.0 } else { 0.0 };
        let opening = self.opening.get_or_insert(Opening {
            from: to,
            to,
            since_ns: state.open_since_ns,
        });
        if opening.to != to {
            *opening = Opening {
                from: opening.at(state.open_since_ns, motion_ns),
                to,
                since_ns: state.open_since_ns,
            };
        }
        self.amount = opening.at(now_ns, motion_ns);
        if self.amount <= 0.0 {
            self.settled = false;
            return;
        }
        let config = state.config;
        let place = |at: Option<usize>| at.unwrap_or(0) as f32;
        let aims = [
            f32::from(u8::from(config.on)),
            f32::from(u8::from(config.accent)),
            place(DIVISIONS.iter().position(|d| *d == config.division)),
            place(MetronomeSound::ALL.iter().position(|s| *s == config.sound)),
        ];
        // Without motion a control is at its place at once; so is all of it as it opens.
        for (control, aim) in self.controls.iter_mut().zip(aims) {
            if self.settled && motion_ns > 0 {
                control.aim(aim, now_ns, CONTROL_NS, ease_out_cubic);
            } else {
                *control = Towards::rest(aim, now_ns);
            }
        }
        self.settled = true;
        let layout = PanelLayout::new(width, height);
        self.layout = Some(layout);
        if self.fixed_unit != layout.unit {
            self.lay_out_fixed(layout.unit);
        }
        let shown = (
            layout.unit,
            state.bpm.round().clamp(0.0, 99_999.0) as u32,
            state.beats.max(1),
            (config.volume * 100.0).round() as u32,
        );
        if self.shown != Some(shown) {
            self.lay_out_changing(shown);
        }
    }

    fn control(&self, i: usize) -> f32 {
        self.controls[i].at(self.now_ns, CONTROL_NS, ease_out_cubic)
    }

    /// How far the panel is under its place while it comes and goes.
    fn drop(&self, layout: &PanelLayout, moves: bool) -> f32 {
        if moves {
            RISE * layout.unit * (1.0 - self.amount)
        } else {
            0.0
        }
    }

    /// Writes the panel. Allocation-free once `batch` has room for
    /// [`MAX_METRONOME_SHAPES`].
    pub fn push_shapes(
        &self,
        batch: &mut ShapeBatch,
        state: &MetronomeState,
        white: AtlasRegion,
        theme: &Theme,
        moves: bool,
    ) {
        let Some(l) = self.layout.filter(|_| self.shows()) else {
            return;
        };
        let (u, alpha, dy) = (l.unit, self.amount, self.drop(&l, moves));
        let rect = |batch: &mut ShapeBatch, [x, y, w, h]: [f32; 4], radius: f32, colour: Color| {
            batch.push_shape(&Shape {
                radius: radius.min(w / 2.0).min(h / 2.0),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [x, y + dy],
                    [w, h],
                    faded(colour, alpha),
                )
            });
        };
        let [x, y, w, h] = l.plate;
        // The mockup's `0 14px 50px`.
        let fall = 14.0 * u;
        batch.push_shape(&Shape {
            radius: 15.0 * u,
            glow: 50.0 * u,
            shadow: true,
            phase: fall,
            ..Shape::new(
                white.texture,
                white.uv,
                [x, y + dy + fall],
                [w, h],
                Color {
                    a: 0.6 * alpha,
                    ..Color::BLACK
                },
            )
        });
        rect(batch, l.plate, 15.0 * u, theme.bg[1]);
        let hover = |part: MetronomePart| state.hover == Some(part);
        // The rows of the switches light under the pointer, edge to edge.
        for (part, area) in [
            (MetronomePart::Toggle, l.toggle),
            (MetronomePart::Accent, l.accent),
        ] {
            if hover(part) {
                let row = [x, area[1] - 8.0 * u, w, area[3] + 16.0 * u];
                rect(batch, row, 0.0, faded(theme.text, 0.035));
            }
        }
        for (i, area) in [(0, l.toggle), (1, l.accent)] {
            let on = self.control(i);
            rect(batch, area, area[3], theme.bg[3].mix(theme.primary, on));
            let size = 18.0 * u;
            let travel = area[2] - 8.0 * u - size;
            let knob = [
                area[0] + 4.0 * u + travel * on,
                area[1] + (area[3] - size) / 2.0,
                size,
                size,
            ];
            rect(batch, knob, size, theme.notice_detail.mix(theme.text, on));
        }
        // The bar's beats: the one that sounds lights up and dims until the next.
        let beats = usize::from(state.beats.clamp(1, 16));
        let gap = (9.0 * u).min(l.beats[2] / beats as f32 * 0.25);
        let since = self.now_ns.saturating_sub(state.beat_ns) as f32;
        let light = 0.35 + 0.65 * (-since / BEAT_NS).exp();
        for i in 0..beats {
            let [bx, by, bw, bh] = PanelLayout::segment(l.beats, i, beats);
            let area = [bx + gap / 2.0, by, bw - gap, bh];
            let lit = state.config.on && state.beat_ns > 0 && i == usize::from(state.beat);
            let colour = if !lit {
                theme.bg[3]
            } else if i == 0 && state.config.accent {
                theme.bg[3].mix(theme.accent, light)
            } else {
                theme.bg[3].mix(theme.primary, light)
            };
            rect(batch, area, bh, colour);
        }
        // The volume.
        let [tx, ty, tw, th] = l.track;
        let at = tw * state.config.volume;
        rect(batch, l.track, th, theme.bg[3]);
        rect(batch, [tx, ty, at, th], th, theme.primary);
        let knob = if hover(MetronomePart::Volume) {
            21.0
        } else {
            18.0
        } * u;
        rect(
            batch,
            [tx + at - knob / 2.0, ty + (th - knob) / 2.0, knob, knob],
            knob,
            theme.text,
        );
        rect(batch, l.value, 7.0 * u, theme.bg[2]);
        // The two rows of choices: the chosen one's plate slides.
        for (row, count, control) in [
            (l.divisions, DIVISIONS.len(), 2),
            (l.sounds, MetronomeSound::ALL.len(), 3),
        ] {
            rect(batch, row, 9.0 * u, theme.bg[2]);
            let inset = 3.0 * u;
            let [sx, sy, sw, sh] = PanelLayout::segment(row, 0, count);
            let chosen = |i: f32| {
                [
                    sx + sw * i + inset,
                    sy + inset,
                    sw - 2.0 * inset,
                    sh - 2.0 * inset,
                ]
            };
            let hovered = (0..count).find(|&i| match control {
                2 => hover(MetronomePart::Division(DIVISIONS[i])),
                _ => hover(MetronomePart::Sound(MetronomeSound::ALL[i])),
            });
            if let Some(i) = hovered {
                rect(batch, chosen(i as f32), 7.0 * u, faded(theme.text, 0.05));
            }
            rect(batch, chosen(self.control(control)), 7.0 * u, theme.bg[4]);
        }
    }

    /// Writes the panel's texts, as laid out by [`MetronomeView::update`].
    pub fn push_text(
        &self,
        batch: &mut SpriteBatch,
        state: &MetronomeState,
        glyphs: &mut GlyphCache,
        theme: &Theme,
        moves: bool,
    ) -> TextStats {
        let mut stats = TextStats::default();
        let Some(l) = self.layout.filter(|_| self.shows()) else {
            return stats;
        };
        let (u, dy) = (l.unit, self.drop(&l, moves));
        let mut push = |layout: &Layout, x: f32, centre: f32, size: f32, colour: Color| {
            let at = [x, optical_top(layout, size * u, centre + dy)];
            let drawn = push_layout(batch, layout, at, faded(colour, self.amount), glyphs);
            stats.drawn += drawn.drawn;
            stats.pending += drawn.pending;
        };
        let left = l.divisions[0];
        let [title, volume, division, sound, accent, accent_hint] = &self.fixed;
        let [tempo, value] = &self.changing;
        let dim = theme.notice_detail;
        push(title, left, l.plate[1] + 29.0 * u, TITLE, theme.text);
        push(tempo, left, l.plate[1] + 52.0 * u, HINT, dim);
        for (layout, centre) in [volume, division, sound].into_iter().zip(l.captions) {
            push(layout, left, centre, LABEL, theme.text);
        }
        push(accent, left, l.accent[1] + 5.0 * u, LABEL, theme.text);
        push(accent_hint, left, l.accent[1] + 25.0 * u, HINT, dim);
        let [vx, vy, vw, vh] = l.value;
        push(
            value,
            vx + (vw - value.width()) / 2.0,
            vy + vh / 2.0,
            CHOICE,
            theme.text,
        );
        let mut row = |layouts: &[Layout], area: [f32; 4], chosen: Option<usize>| {
            for (i, layout) in layouts.iter().enumerate() {
                let [x, y, w, h] = PanelLayout::segment(area, i, layouts.len());
                let ink = if chosen == Some(i) { theme.text } else { dim };
                push(
                    layout,
                    x + (w - layout.width()) / 2.0,
                    y + h / 2.0,
                    CHOICE,
                    ink,
                );
            }
        };
        let config = state.config;
        row(
            &self.divisions,
            l.divisions,
            DIVISIONS.iter().position(|d| *d == config.division),
        );
        row(
            &self.sounds,
            l.sounds,
            MetronomeSound::ALL.iter().position(|s| *s == config.sound),
        );
        stats
    }
}

/// A text of the panel.
#[derive(Clone, Copy)]
enum Which {
    Fixed(usize),
    Division(usize),
    Sound(usize),
    Changing(usize),
}
