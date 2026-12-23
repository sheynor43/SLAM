//! Draw side of the tablet page's rows (ADR-0213), see [`super::tablet`]. Texts are laid
//! out when the window size or a runtime text changes; drawing does not allocate once the
//! buffers are warm.

#![allow(clippy::needless_range_loop)]

use std::fmt::Write as _;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::{Affine, SpriteBatch};
use slam_text::GlyphCache;

use super::area_edit::{self, Handle};
use super::icons;
use super::tablet::{AreaEditor, CHIP_CELLS, FilterHead, NumberGrid, SlotKind, SlotRow, Tone};
use super::{RowWidget, SettingsLayout, view::RowLabels};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{
    SETTINGS_CARD_RADIUS, SETTINGS_ICON_RADIUS, SETTINGS_TILE_RADIUS, Theme, faded,
};
use crate::widgets::edit_line::{EditLineView, follow};
use crate::widgets::{
    ButtonIcon, Look, ToggleLayout, ToggleView, draw, push_changed_dot, push_left,
};

pub use slam_text::Icon;

/// Bytes reserved for each runtime text; longer ones are cut by the caller.
pub const TEXT_CAPACITY: usize = 96;

/// Which row of the tablet page a view draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabletKind {
    Device,
    Unsaved,
    Mini,
    Area,
    Numbers,
    Filter,
    Chip,
    ChipAdd,
    Hero,
    Steps,
}

/// The lines and icons of one row of the tablet page. Lines by kind: device: name, status;
/// unsaved: text, then the buttons'; mini: the buttons'; area: caption, surface size,
/// aspect; numbers: the labels, the values, the unit; filter: name, summary, counter; chip
/// and add chip: the text; hero: heading, paragraph.
pub(super) struct TabletView {
    pub kind: TabletKind,
    pub cells: u16,
    /// Buttons or fields.
    pub count: u8,
    pub lines: Vec<Line>,
    icon: Option<Icon>,
    icons: [Option<Icon>; 2],
    scratch: String,
    /// The number being typed, and how far it is scrolled in its field.
    edit_line: EditLineView,
    edit_scroll: f32,
    /// How open a filter header is, 0 to 1.
    pub expand: Towards,
    toggle: Option<ToggleView>,
    /// A sound's header: with a play button.
    pub play: bool,
    /// How much of a sound header's "changed" dot shows.
    pub dot: f32,
    /// How lit each button or chip is by the pointer.
    hover: [Towards; 3],
    /// Steps box: per segment, its text line's index and whether it is bold.
    steps: Vec<(u8, bool)>,
}

fn msdf(icon: Option<ButtonIcon>) -> Option<Icon> {
    match icon {
        Some(ButtonIcon::Msdf(i)) => Some(i),
        _ => None,
    }
}

fn line(text: &str) -> Line {
    let mut line = Line::new(text);
    line.text.reserve(TEXT_CAPACITY);
    line
}

impl TabletView {
    pub fn new(
        kind: TabletKind,
        cells: u16,
        count: u8,
        theme: Theme,
        row: &RowLabels,
    ) -> TabletView {
        let opt = |i: usize| row.options.get(i).map_or("", String::as_str);
        let mut lines = vec![];
        let mut steps = vec![];
        match kind {
            TabletKind::Device | TabletKind::Filter => {
                lines.push(line(&row.label));
                lines.push(line(""));
                lines.push(line(""));
            }
            TabletKind::Unsaved => {
                lines.push(line(&row.label));
                lines.extend((0..2).map(|i| line(opt(i))));
            }
            TabletKind::Mini => lines.extend((0..usize::from(count)).map(|i| line(opt(i)))),
            TabletKind::Area => {
                lines.push(line(&row.label));
                lines.push(line(""));
                lines.push(line(""));
            }
            TabletKind::Numbers => {
                lines.extend((0..usize::from(count)).map(|i| line(opt(i))));
                lines.extend((0..usize::from(count)).map(|_| line("")));
                lines.push(line(&row.unit));
            }
            TabletKind::Chip | TabletKind::ChipAdd => lines.push(line(&row.label)),
            TabletKind::Hero => {
                lines.push(line(&row.label));
                lines.push(line(&row.subtitle));
            }
            TabletKind::Steps => {
                for (n, text) in row.label.split('\n').take(4).enumerate() {
                    for (k, seg) in text.split("__").enumerate() {
                        lines.push(line(seg));
                        steps.push((n as u8, k % 2 == 1));
                    }
                }
            }
        }
        let icons_of = |i: usize| msdf(row.icons.get(i).copied().flatten());
        let slot_icons = match kind {
            TabletKind::Device => [Some(Icon::Swap), Some(Icon::Reset)],
            TabletKind::Unsaved => [None, Some(Icon::Save)],
            _ => [icons_of(0), icons_of(1)],
        };
        TabletView {
            kind,
            cells,
            count,
            lines,
            icon: msdf(row.icon),
            icons: slot_icons,
            scratch: String::with_capacity(TEXT_CAPACITY),
            edit_line: EditLineView::new(),
            edit_scroll: 0.0,
            expand: Towards::default(),
            toggle: (kind == TabletKind::Filter).then(|| ToggleView::new(theme)),
            play: false,
            dot: 0.0,
            hover: [Towards::default(); 3],
            steps,
        }
    }

    /// Takes a runtime text: its lines, split at line breaks, go to the row's runtime lines.
    /// `overridden` is false for the row's static fallback.
    pub fn set_dynamic(&mut self, whole: &str, overridden: bool) {
        let first = match self.kind {
            TabletKind::Device | TabletKind::Filter | TabletKind::Chip | TabletKind::ChipAdd => 0,
            TabletKind::Area if overridden => 1,
            TabletKind::Area => {
                self.lines[1].text.clear();
                return;
            }
            _ => return,
        };
        let count = match self.kind {
            TabletKind::Device | TabletKind::Filter => 3,
            _ => 1,
        };
        let mut parts = whole.split('\n');
        for line in self.lines.iter_mut().skip(first).take(count) {
            let part = parts.next().unwrap_or("");
            line.text.clear();
            // Cut at a character boundary to the reserved capacity.
            let mut end = part.len().min(TEXT_CAPACITY);
            while !part.is_char_boundary(end) {
                end -= 1;
            }
            line.text.push_str(&part[..end]);
        }
    }

    /// Lays every line out at `layout`'s size.
    pub fn lay_out(&mut self, ts: &mut Typesetter, theme: &Theme, layout: &SettingsLayout) {
        let scale = layout.scale;
        let cell = layout.cell();
        let text = theme.widget_text_size * scale;
        let (caption, note) = (theme.caption_face(scale), theme.note_face(scale));
        let inner = layout.inner(0, self.cells);
        let pad = theme.widget_pad * scale;
        let count = usize::from(self.count);
        match self.kind {
            TabletKind::Device => {
                let room = inner.width
                    - 6.0 * cell
                    - pad
                    - layout.slot_reserve(&SlotRow::new(SlotKind::Device, self.count, 0));
                ts.lay_out_ellipsis(&mut self.lines[0], theme.heading_face(text), room, 1);
                ts.lay_out_ellipsis(&mut self.lines[1], note, room - 2.0 * cell, 2);
            }
            TabletKind::Unsaved => {
                let buttons = layout.slot_buttons(0, &SlotRow::new(SlotKind::Unsaved, 2, 0));
                let room = (buttons[0].x - inner.x - 2.0 * pad).max(0.0);
                ts.lay_out_ellipsis(
                    &mut self.lines[0],
                    theme.semibold_face(caption.size),
                    room,
                    2,
                );
                for line in &mut self.lines[1..] {
                    ts.lay_out_face(line, theme.semibold_face(caption.size));
                }
            }
            TabletKind::Mini => {
                for line in &mut self.lines {
                    ts.lay_out_face(line, caption);
                }
            }
            TabletKind::Area => {
                let plate = layout.area_plate(0);
                ts.lay_out_ellipsis(&mut self.lines[0], note, plate.width * 0.66, 1);
                ts.lay_out_ellipsis(&mut self.lines[1], note, plate.width * 0.28 - 2.0 * pad, 1);
                ts.lay_out_face(&mut self.lines[2], note);
            }
            TabletKind::Numbers => {
                let field = layout.number_field(0, self.count, 0);
                let small = note;
                // The captions wrap, then are cut, at the field's width.
                for line in &mut self.lines[..count] {
                    ts.lay_out_ellipsis(line, small, field.width, 1);
                }
                let value = theme.value_face(scale);
                for line in &mut self.lines[count..2 * count] {
                    ts.lay_out_face(line, value);
                }
                ts.lay_out_face(&mut self.lines[2 * count], small);
            }
            TabletKind::Filter => {
                let mut room = inner.width - layout.filter_toggle(0).width - 4.0 * cell - 2.0 * pad;
                let mut name_room = room;
                if self.play {
                    room -= layout.filter_play(0).width + pad;
                    name_room = room - theme.changed_dot_size * scale - pad / 2.0;
                }
                ts.lay_out_ellipsis(
                    &mut self.lines[0],
                    theme.semibold_face(caption.size),
                    name_room,
                    1,
                );
                ts.lay_out_ellipsis(&mut self.lines[1], note, room, 1);
                ts.lay_out_ellipsis(&mut self.lines[2], note, inner.width / 2.0, 1);
            }
            TabletKind::Chip | TabletKind::ChipAdd => {
                let room = layout.inner(0, CHIP_CELLS).width - 3.0 * cell;
                let face = theme.value_face(scale);
                ts.lay_out_ellipsis(&mut self.lines[0], face, room, 1);
            }
            TabletKind::Steps => {
                for (line, (_, bold)) in self.lines.iter_mut().zip(&self.steps) {
                    let face = if *bold {
                        theme.semibold_face(caption.size)
                    } else {
                        caption
                    };
                    ts.lay_out_face(line, face);
                }
            }
            TabletKind::Hero => {
                let room = inner.width - 2.0 * pad;
                ts.lay_out_centred(
                    &mut self.lines[0],
                    theme.heading_face(theme.section_text_size * scale),
                    room,
                    2,
                );
                ts.lay_out_centred(&mut self.lines[1], caption, room, 4);
            }
        }
    }
}

/// What a draw call paints with.
pub(super) struct Paint<'a> {
    pub shapes: &'a mut ShapeBatch,
    pub text: &'a mut SpriteBatch,
    pub glyphs: &'a mut GlyphCache,
    pub white: AtlasRegion,
    pub theme: &'a Theme,
    pub scale: f32,
    pub opacity: f32,
    pub pointer: [f32; 2],
    pub now_ns: u64,
    pub focused: bool,
}

impl Paint<'_> {
    fn fill(&mut self, rect: &Rect, colour: Color, radius: f32) {
        draw(
            self.shapes,
            self.white,
            rect,
            faded(colour, self.opacity),
            Look::Radius(radius),
            self.theme,
            self.scale,
        );
    }

    fn ring(&mut self, rect: &Rect, colour: Color, radius: f32, width: f32) {
        self.shapes.push_shape(&Shape {
            radius: (radius * self.scale).min(rect.width.min(rect.height) / 2.0),
            outline: width.max(1.0),
            ..Shape::new(
                self.white.texture,
                self.white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                faded(colour, self.opacity),
            )
        });
    }

    fn focus_ring(&mut self, rect: &Rect, radius: f32) {
        let width = self.theme.focus_ring_width * self.scale;
        let colour = self.theme.accent;
        self.ring(rect, colour, radius, width);
    }

    fn hovered(&self, rect: &Rect) -> bool {
        rect.contains(self.pointer[0], self.pointer[1])
    }

    fn line(&mut self, line: &Line, rect: &Rect, dx: f32, colour: Color) {
        push_left(
            self.text,
            line,
            rect,
            dx,
            faded(colour, self.opacity),
            self.glyphs,
            self.theme,
        );
    }

    /// [`Self::line`] with the middle of the capitals, not of the line's box, on the middle of
    /// `rect`.
    fn line_optical(&mut self, line: &Line, rect: &Rect, dx: f32, colour: Color) {
        let position = [
            rect.x + dx,
            crate::widgets::optical_top(&line.layout, rect.y + rect.height / 2.0),
        ];
        crate::text::push_text(
            self.text,
            &line.layout,
            position,
            faded(colour, self.opacity),
            self.glyphs,
            self.theme,
        );
    }

    fn icon(&mut self, icon: Icon, rect: &Rect, share: f32, colour: Color) {
        icons::push_icon(
            self.text,
            self.glyphs,
            rect,
            share,
            faded(colour, self.opacity),
            icon,
            self.theme,
        );
    }

    fn dot(&mut self, centre: [f32; 2], size: f32, colour: Color) {
        self.fill(
            &Rect {
                x: centre[0] - size / 2.0,
                y: centre[1] - size / 2.0,
                width: size,
                height: size,
            },
            colour,
            size,
        );
    }

    /// A button: the fill by `look`, an icon and a text centred together.
    fn button(
        &mut self,
        rect: &Rect,
        look: Look2,
        line: Option<&Line>,
        icon: Option<Icon>,
        focus: bool,
        state: ButtonState,
    ) {
        let theme = self.theme;
        let t = state.hover;
        let was = self.opacity;
        if state.off {
            self.opacity *= 0.4;
        }
        let (fill, ink) = match look {
            Look2::Normal => (
                mix(theme.button_fill, theme.button_hover_fill, t),
                theme.text,
            ),
            Look2::Primary => (
                mix(theme.primary, theme.primary_light, t),
                Color::rgb(1.0, 1.0, 1.0),
            ),
            Look2::Danger => (faded(theme.error, 0.14 + 0.10 * t), theme.error),
        };
        self.fill(rect, fill, SETTINGS_TILE_RADIUS);
        if state.hold > 0.0 {
            let bar = Rect {
                width: rect.width * state.hold.min(1.0),
                ..*rect
            };
            self.fill(&bar, faded(theme.error, 0.35), SETTINGS_TILE_RADIUS);
        }
        let side = rect.height * 0.42;
        let gap = rect.height * 0.2;
        let text_w = line.map_or(0.0, |l| l.layout.width());
        // The icon's ink, not its box (the drawing has margins), is what is centred.
        let (icon_w, inset) = match icon {
            Some(i) => {
                let [left, width] = crate::widgets::icon_ink(i);
                (width / 24.0 * side, left / 24.0 * side)
            }
            None => (0.0, 0.0),
        };
        let total = text_w
            + icon_w
            + if icon.is_some() && line.is_some() {
                gap
            } else {
                0.0
            };
        let mut x = rect.x + (rect.width - total) / 2.0;
        if let Some(icon) = icon {
            let boxed = Rect {
                x: x - inset,
                y: rect.y + (rect.height - side) / 2.0,
                width: side,
                height: side,
            };
            self.icon(icon, &boxed, 1.0, ink);
            x += icon_w + gap;
        }
        if let Some(line) = line {
            let boxed = Rect { x, ..*rect };
            self.line_optical(line, &boxed, 0.0, ink);
        }
        if focus {
            self.focus_ring(rect, SETTINGS_TILE_RADIUS * self.scale);
        }
        self.opacity = was;
    }
}

/// How a button is lit and held.
#[derive(Clone, Copy, Default)]
struct ButtonState {
    hover: f32,
    off: bool,
    hold: f32,
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Color {
        r: l(a.r, b.r),
        g: l(a.g, b.g),
        b: l(a.b, b.b),
        a: l(a.a, b.a),
    }
}

#[derive(Clone, Copy)]
enum Look2 {
    Normal,
    Primary,
    Danger,
}

impl TabletView {
    /// How lit item `i` of the row is: the pointer's hover eased over the row-fade time.
    fn lit(&mut self, p: &Paint<'_>, i: usize, rect: &Rect) -> f32 {
        self.light(p, i, p.hovered(rect))
    }

    /// [`Self::lit`] with the pointer's being on the item given.
    fn light(&mut self, p: &Paint<'_>, i: usize, on: bool) -> f32 {
        let ns = Theme::ns(p.theme.row_fade_ms);
        let on = f32::from(u8::from(on));
        self.hover[i].aim(on, p.now_ns, ns, ease_out_cubic);
        self.hover[i].at(p.now_ns, ns, ease_out_cubic)
    }

    fn state(&mut self, p: &Paint<'_>, s: &SlotRow, i: usize, rect: &Rect) -> ButtonState {
        let off = s.off >> i & 1 != 0;
        let hover = if off { 0.0 } else { self.lit(p, i, rect) };
        let hold = if s.danger >> i & 1 != 0 {
            s.hold
                .as_ref()
                .and_then(|b| b.hold())
                .map_or(0.0, |h| h.progress(p.now_ns))
        } else {
            0.0
        };
        ButtonState { hover, off, hold }
    }

    /// Draws the row at `slot`. `sub` is the snapshot's [`super::SettingsSnapshot::subs`]
    /// entry.
    pub fn push(
        &mut self,
        p: &mut Paint<'_>,
        ts: &mut Typesetter,
        layout: &SettingsLayout,
        slot: usize,
        widget: &RowWidget,
        chip: [f32; 2],
    ) {
        match (self.kind, widget) {
            (TabletKind::Device, RowWidget::Slots(s)) => self.push_device(p, layout, slot, s),
            (TabletKind::Unsaved, RowWidget::Slots(s)) => self.push_unsaved(p, layout, slot, s),
            (TabletKind::Mini, RowWidget::Slots(s)) => {
                let rects = layout.slot_buttons(slot, s);
                for i in 0..usize::from(s.count) {
                    let look = if s.danger >> i & 1 != 0 {
                        Look2::Danger
                    } else {
                        Look2::Normal
                    };
                    let focus = p.focused && usize::from(s.focus) == i;
                    let state = self.state(p, s, i, &rects[i]);
                    p.button(
                        &rects[i],
                        look,
                        self.lines.get(i),
                        self.icons[i],
                        focus,
                        state,
                    );
                }
            }
            (TabletKind::Area, RowWidget::Area(e)) => self.push_area(p, ts, layout, slot, e),
            (TabletKind::Numbers, RowWidget::Numbers(n)) => {
                self.push_numbers(p, ts, layout, slot, n)
            }
            (TabletKind::Filter, RowWidget::Filter(f)) => self.push_filter(p, layout, slot, f),
            (TabletKind::Chip, RowWidget::Chip(on)) => {
                let rect = layout.chip(slot, chip[0], chip[1]);
                self.push_chip(p, &rect, *on, false);
            }
            (TabletKind::ChipAdd, RowWidget::ChipAdd) => {
                let rect = layout.chip(slot, chip[0], chip[1]);
                self.push_chip(p, &rect, false, true);
            }
            (TabletKind::Hero, RowWidget::Hero) => self.push_hero(p, layout, slot),
            (TabletKind::Steps, RowWidget::Steps) => self.push_steps(p, layout, slot),
            _ => {}
        }
    }

    fn push_device(
        &mut self,
        p: &mut Paint<'_>,
        layout: &SettingsLayout,
        slot: usize,
        s: &SlotRow,
    ) {
        let theme = *p.theme;
        let cell = layout.cell();
        let inner = layout.inner(slot, self.cells);
        let tile = Rect {
            x: inner.x,
            y: inner.y + (inner.height - 6.0 * cell) / 2.0,
            width: 6.0 * cell,
            height: 6.0 * cell,
        };
        p.fill(&tile, faded(theme.accent, 0.18), SETTINGS_CARD_RADIUS);
        p.icon(Icon::Pen, &tile, 0.5, theme.primary_light);
        let x = tile.x + tile.width + theme.widget_pad * p.scale;
        let (title, status) = (&self.lines[0], &self.lines[1]);
        let block = title.layout.height() + status.layout.height() + 0.25 * cell;
        let top = inner.y + (inner.height - block) / 2.0;
        let title_rect = Rect {
            x,
            y: top,
            width: inner.width,
            height: title.layout.height(),
        };
        p.line(title, &title_rect, 0.0, theme.text);
        let status_rect = Rect {
            y: top + title.layout.height() + 0.25 * cell,
            height: status.layout.height(),
            ..title_rect
        };
        let tone = match s.tone {
            Tone::Ok => theme.success,
            Tone::Warn => theme.warning,
            Tone::Error => theme.error,
        };
        let dot = cell;
        // Keep the indicator beside the first line when the connection status wraps.
        let lines = status.layout.lines().len().max(1) as f32;
        let centre = [
            x + dot / 2.0,
            status_rect.y + status_rect.height / (2.0 * lines),
        ];
        p.dot(centre, dot * 2.0, faded(tone, 0.25));
        p.dot(centre, dot, tone);
        p.line(status, &status_rect, 2.0 * cell, theme.disabled_text);
        let rects = layout.slot_buttons(slot, s);
        for i in 0..usize::from(s.count) {
            let focus = p.focused && usize::from(s.focus) == i;
            let state = self.state(p, s, i, &rects[i]);
            p.button(&rects[i], Look2::Normal, None, self.icons[i], focus, state);
        }
    }

    fn push_unsaved(
        &mut self,
        p: &mut Paint<'_>,
        layout: &SettingsLayout,
        slot: usize,
        s: &SlotRow,
    ) {
        let theme = *p.theme;
        let bar = layout.row_cells(slot, self.cells);
        let bar = Rect {
            x: bar.x,
            width: bar.width,
            y: bar.y + 0.5 * layout.cell(),
            height: bar.height - 1.0 * layout.cell(),
        };
        p.fill(&bar, faded(theme.warning, 0.10), SETTINGS_CARD_RADIUS);
        p.ring(
            &bar,
            faded(theme.warning, 0.35),
            SETTINGS_CARD_RADIUS,
            p.scale.max(1.0),
        );
        let inner = layout.inner(slot, self.cells);
        p.line(&self.lines[0], &inner, 0.0, theme.warning);
        let rects = layout.slot_buttons(slot, s);
        for i in 0..2 {
            let look = if i == 1 {
                Look2::Primary
            } else {
                Look2::Normal
            };
            let focus = p.focused && usize::from(s.focus) == i;
            let state = self.state(p, s, i, &rects[i]);
            p.button(
                &rects[i],
                look,
                self.lines.get(1 + i),
                self.icons[i],
                focus,
                state,
            );
        }
    }

    fn push_chip(&mut self, p: &mut Paint<'_>, rect: &Rect, on: bool, add: bool) {
        let theme = *p.theme;
        let hover = self.lit(p, 0, rect);
        let r = SETTINGS_TILE_RADIUS;
        if add {
            // A border at the line colour, with the chip's own corners.
            let colour = faded(theme.disabled_text, 0.4 + 0.3 * hover);
            p.ring(rect, colour, r, 1.5 * p.scale);
        } else if on {
            p.fill(rect, faded(theme.accent, 0.22), r);
            let width = 2.0 * p.scale;
            p.ring(rect, theme.accent, r, width);
        } else {
            p.fill(
                rect,
                mix(theme.button_fill, theme.button_hover_fill, hover),
                r,
            );
        }
        let ink = if on || add {
            theme.text
        } else {
            theme.disabled_text
        };
        let line = &self.lines[0];
        let cell = rect.height / 4.5;
        let side = 1.75 * cell;
        let gap = 0.75 * cell;
        let total = line.layout.width() + if add { side + gap } else { 0.0 };
        let mut x = rect.x + (rect.width - total).max(0.0) / 2.0;
        if add {
            let boxed = Rect {
                x,
                y: rect.y + (rect.height - side) / 2.0,
                width: side,
                height: side,
            };
            p.icon(Icon::Plus, &boxed, 1.0, ink);
            x += side + gap;
        }
        let boxed = Rect { x, ..*rect };
        p.line_optical(line, &boxed, 0.0, ink);
        if p.focused {
            p.focus_ring(rect, r * p.scale);
        }
    }

    fn push_filter(
        &mut self,
        p: &mut Paint<'_>,
        layout: &SettingsLayout,
        slot: usize,
        f: &FilterHead,
    ) {
        let theme = *p.theme;
        let cell = layout.cell();
        let inner = layout.inner(slot, self.cells);
        // As any row: a white strip over the card's width under the pointer, the accent
        // strip and bar for the keys' focus.
        let band = layout.row_cells(slot, self.cells);
        let play = self.play.then(|| layout.filter_play(slot));
        let on_play = play.is_some_and(|r| p.hovered(&r));
        if p.focused {
            super::view::push_row_state(
                p.shapes, p.white, &theme, &band, 1.0, 1.0, cell, p.opacity, p.scale,
            );
        } else {
            // Under the play button only the button is lit.
            let lit = self.light(p, 0, !on_play && p.hovered(&band));
            if lit > 0.0 {
                super::view::push_row_state(
                    p.shapes, p.white, &theme, &band, 0.0, lit, cell, p.opacity, p.scale,
                );
            }
        }
        let toggle = layout.filter_toggle(slot);
        if let Some(view) = &self.toggle {
            let tl = ToggleLayout::new(toggle, &theme, p.scale);
            view.push_at(p.shapes, &f.toggle, &tl, p.opacity, p.white, p.now_ns);
        }
        let x = toggle.width + theme.widget_pad * p.scale;
        let (name, summary) = (&self.lines[0], &self.lines[1]);
        let block = name.layout.height() + summary.layout.height();
        let top = inner.y + (inner.height - block) / 2.0;
        let name_rect = Rect {
            y: top,
            height: name.layout.height(),
            ..inner
        };
        p.line(name, &name_rect, x, theme.text);
        let sum_rect = Rect {
            y: top + name.layout.height(),
            height: summary.layout.height(),
            ..inner
        };
        p.line(summary, &sum_rect, x, theme.disabled_text);
        if self.dot > 0.0 {
            let size = theme.changed_dot_size * p.scale;
            let after = x + name.layout.width() + theme.widget_pad * p.scale / 2.0;
            push_changed_dot(
                p.shapes,
                p.white,
                [
                    name_rect.x + after + size / 2.0,
                    name_rect.y + name_rect.height / 2.0,
                ],
                &theme,
                p.scale,
                p.opacity * self.dot,
            );
        }
        if let Some(rect) = play {
            let lit = self.light(p, 1, on_play);
            let fill = mix(theme.button_fill, theme.button_hover_fill, lit);
            p.fill(&rect, fill, theme.button_radius);
            p.icon(Icon::Play, &rect, 0.45, theme.text);
        }
        let chev = Rect {
            x: inner.x + inner.width - 3.0 * cell,
            y: inner.y + (inner.height - 2.5 * cell) / 2.0,
            width: 2.5 * cell,
            height: 2.5 * cell,
        };
        let icon = if f.expanded {
            Icon::ChevronUp
        } else {
            Icon::Chevron
        };
        p.icon(icon, &chev, 1.0, theme.disabled_text);
    }

    fn push_numbers(
        &mut self,
        p: &mut Paint<'_>,
        ts: &mut Typesetter,
        layout: &SettingsLayout,
        slot: usize,
        n: &NumberGrid,
    ) {
        let theme = *p.theme;
        let cell = layout.cell();
        let count = usize::from(n.count);
        let face = theme.value_face(p.scale);
        for i in 0..count {
            let rect = layout.number_field(slot, n.count, i);
            // The value as shown; the one being typed is drawn below with its caret.
            let editing = n.editing().filter(|(f, _)| *f == i);
            self.scratch.clear();
            let _ = write!(self.scratch, "{:.*}", usize::from(n.decimals), n.values[i]);
            let value = &mut self.lines[count + i];
            if value.text != self.scratch {
                value.text.clear();
                value.text.push_str(&self.scratch);
                ts.lay_out_face(value, face);
            }
            let hover = p.hovered(&rect);
            let fill = if hover {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            p.fill(&rect, fill, SETTINGS_ICON_RADIUS);
            let ring = p.focused && usize::from(n.focus) == i || editing.is_some();
            if ring {
                let width = 2.0 * p.scale;
                p.ring(&rect, theme.accent, SETTINGS_ICON_RADIUS, width);
            }
            let caption = layout.number_caption(slot, n.count, i);
            p.line(&self.lines[i], &caption, 0.5 * cell, theme.disabled_text);
            let unit = &self.lines[2 * count];
            let at = rect.width - unit.layout.width() - 1.25 * cell;
            if let (Some(edit), Some(_)) = (n.edit(), editing) {
                // The typed text in a window that stops before the unit.
                self.edit_line.sync(ts, face, edit.as_str());
                let window = Rect {
                    x: rect.x + 1.25 * cell,
                    width: (at - 1.25 * cell - 0.5 * cell).max(0.0),
                    ..rect
                };
                let stops = self.edit_line.stops();
                self.edit_scroll = follow(
                    self.edit_scroll,
                    stops.x(edit.selection().head()),
                    stops.width(),
                    window.width,
                    2.0 * p.scale,
                );
                let y = rect.y + (rect.height - self.edit_line.line.layout.height()) / 2.0;
                self.edit_line.push(
                    p.shapes,
                    p.text,
                    p.glyphs,
                    p.white,
                    &theme,
                    &window,
                    y,
                    self.edit_scroll,
                    edit.selection(),
                    faded(theme.text, p.opacity),
                    Some(1.0),
                    p.opacity,
                    p.scale,
                );
            } else {
                let value = &self.lines[count + i];
                p.line(value, &rect, 1.25 * cell, theme.text);
            }
            p.line(unit, &rect, at, theme.disabled_text);
        }
    }

    fn push_steps(&mut self, p: &mut Paint<'_>, layout: &SettingsLayout, slot: usize) {
        let theme = *p.theme;
        let cell = layout.cell();
        let inner = layout.inner(slot, self.cells);
        let boxed = Rect {
            y: inner.y + cell,
            height: inner.height - 2.0 * cell,
            ..inner
        };
        p.fill(&boxed, theme.bg[0], SETTINGS_CARD_RADIUS);
        let mut y = boxed.y + 1.5 * cell;
        let mut x = boxed.x + 2.0 * cell;
        let mut current = 0;
        let mut height = 0.0_f32;
        for (line, (n, bold)) in self.lines.iter().zip(&self.steps) {
            if *n != current {
                current = *n;
                y += height.max(2.0 * cell) + 0.5 * cell;
                x = boxed.x + 2.0 * cell;
                height = 0.0;
            }
            height = height.max(line.layout.height());
            let rect = Rect {
                x,
                y,
                width: line.layout.width(),
                height: line.layout.height(),
            };
            let ink = if *bold {
                theme.text
            } else {
                theme.disabled_text
            };
            p.line(line, &rect, 0.0, ink);
            x += line.layout.width();
            // The layout drops a trailing space: put its width back.
            if line.text.ends_with(' ') {
                x += 0.6 * cell;
            }
        }
    }

    fn push_hero(&mut self, p: &mut Paint<'_>, layout: &SettingsLayout, slot: usize) {
        let theme = *p.theme;
        let cell = layout.cell();
        let inner = layout.hero(slot);
        let side = 7.5 * cell;
        let tile = Rect {
            x: inner.x + (inner.width - side) / 2.0,
            y: inner.y + cell,
            width: side,
            height: side,
        };
        p.fill(&tile, faded(theme.warning, 0.12), SETTINGS_CARD_RADIUS);
        p.icon(
            self.icon.unwrap_or(Icon::Warning),
            &tile,
            0.5,
            theme.warning,
        );
        let mut y = tile.y + side + 1.5 * cell;
        for (i, colour) in [(0, theme.text), (1, theme.disabled_text)] {
            let line = &self.lines[i];
            // Laid out centred in the room: drawn from its left edge.
            let rect = Rect {
                x: inner.x + theme.widget_pad * p.scale,
                y,
                width: inner.width - 2.0 * theme.widget_pad * p.scale,
                height: line.layout.height(),
            };
            p.line(line, &rect, 0.0, colour);
            y += rect.height + 0.75 * cell;
        }
    }

    fn push_area(
        &mut self,
        p: &mut Paint<'_>,
        ts: &mut Typesetter,
        layout: &SettingsLayout,
        slot: usize,
        e: &AreaEditor,
    ) {
        let theme = *p.theme;
        let cell = layout.cell();
        let plate = layout.area_plate(slot);
        p.fill(&plate, theme.button_fill, SETTINGS_CARD_RADIUS);
        let (caption, size_text) = (&self.lines[0], &self.lines[1]);
        // The caption and the size sit in a band of their own, ten pixels from the top.
        let band = Rect {
            y: plate.y + 1.25 * cell,
            height: 2.5 * cell,
            ..plate
        };
        p.line(caption, &band, 1.5 * cell, theme.disabled_text);
        let at = plate.width - size_text.layout.width() - 1.5 * cell;
        p.line(size_text, &band, at, theme.disabled_text);
        let Some(map) = e.map(&layout.area_field(slot), layout.area_pad()) else {
            return;
        };
        let [sw, sh] = e.area.surface;
        let origin = map.origin;
        let size = [sw * map.fit, sh * map.fit];
        let surface = Rect {
            x: origin[0],
            y: origin[1],
            width: size[0],
            height: size[1],
        };
        p.fill(&surface, faded(theme.bg[0], 0.35), SETTINGS_TILE_RADIUS);
        // The grid: a line every ten units while the lines are not crowded.
        let pitch = 10.0 * map.fit;
        if pitch >= 6.0 * p.scale {
            let thin = p.scale.max(1.0);
            let grid = faded(theme.text, 0.04);
            let mut x = pitch;
            while x < size[0] - 1.0 {
                p.fill(
                    &Rect {
                        x: origin[0] + x,
                        y: origin[1] + 2.0,
                        width: thin,
                        height: size[1] - 4.0,
                    },
                    grid,
                    0.0,
                );
                x += pitch;
            }
            let mut y = pitch;
            while y < size[1] - 1.0 {
                p.fill(
                    &Rect {
                        x: origin[0] + 2.0,
                        y: origin[1] + y,
                        width: size[0] - 4.0,
                        height: thin,
                    },
                    grid,
                    0.0,
                );
                y += pitch;
            }
        }
        p.ring(
            &surface,
            theme.row_hover_fill,
            SETTINGS_TILE_RADIUS,
            (2.0 * p.scale).max(1.0),
        );
        // The area, turned about its centre.
        let a = &e.area;
        let area = [a.size[0] * map.fit, a.size[1] * map.fit];
        let centre = map.to_pixels(a.centre);
        let corner = [centre[0] - area[0] / 2.0, centre[1] - area[1] / 2.0];
        let first = p.shapes.len();
        let plain = |p: &mut Paint<'_>, colour: Color, outline: f32| {
            p.shapes.push_shape(&Shape {
                radius: 3.0 * p.scale,
                outline,
                ..Shape::new(
                    p.white.texture,
                    p.white.uv,
                    corner,
                    area,
                    faded(colour, p.opacity),
                )
            });
        };
        plain(p, faded(theme.widget_accent_fill, 0.35), 0.0);
        plain(p, theme.accent, (2.0 * p.scale).max(1.0));
        let turn = Affine::about(centre, 1.0, a.rotation_deg.to_radians(), [0.0; 2]);
        p.shapes.transform_from(first, &turn, [1.0; 4]);
        // The aspect label inside the area at its bottom-right corner, clear of the handles;
        // left out when the area is too small to hold it.
        self.scratch.clear();
        area_edit::write_aspect(a.size, &mut self.scratch);
        if !self.scratch.is_empty() {
            let label = &mut self.lines[2];
            if label.text != self.scratch {
                label.text.clone_from(&self.scratch);
                ts.lay_out_face(label, theme.note_face(p.scale));
            }
            let (lw, lh) = (label.layout.width(), label.layout.height());
            if area[0] >= lw + 5.0 * cell && area[1] >= lh + 4.0 * cell {
                let at = map.to_pixels(area_edit::corner_at(a, 3));
                let inward = area_edit::rotate(
                    [-(lw / 2.0 + 1.8 * cell), -(lh / 2.0 + 1.4 * cell)],
                    a.rotation_deg,
                );
                let centre = [at[0] + inward[0], at[1] + inward[1]];
                let rect = Rect {
                    x: centre[0] - lw / 2.0,
                    y: centre[1] - lh / 2.0,
                    width: lw,
                    height: lh,
                };
                p.line(label, &rect, 0.0, theme.primary_light);
            }
        }
        // The handles.
        let hover = e.handle_at(&map, p.pointer, layout.area_grab());
        let active = e.dragged().or(hover);
        let side = layout.area_handle() * 2.0;
        for c in 0..4_u8 {
            let at = map.to_pixels(area_edit::corner_at(a, c));
            let lit = active == Some(Handle::Corner(c));
            let s = if lit { side * 1.3 } else { side };
            let rect = Rect {
                x: at[0] - s / 2.0,
                y: at[1] - s / 2.0,
                width: s,
                height: s,
            };
            // A soft shadow under the handle (the mockup's 0 1px 4px at half black).
            p.shapes.push_shape(&Shape {
                position: [rect.x, rect.y + 1.0 * p.scale],
                glow: 4.0 * p.scale,
                shadow: true,
                phase: 1.0 * p.scale,
                radius: 3.0 * p.scale,
                colour: faded(Color::rgb(0.0, 0.0, 0.0), 0.5 * p.opacity),
                ..Shape::new(
                    p.white.texture,
                    p.white.uv,
                    [rect.x, rect.y + 1.0 * p.scale],
                    [rect.width, rect.height],
                    faded(Color::rgb(0.0, 0.0, 0.0), 0.5 * p.opacity),
                )
            });
            p.fill(
                &rect,
                if lit {
                    theme.primary_light
                } else {
                    Color::rgb(1.0, 1.0, 1.0)
                },
                3.0,
            );
        }
        if let Some(pen) = e.pen {
            let at = map.to_pixels(pen);
            // The pen is the controls' pink with a glow, as the mockup's accent 2.
            p.dot(at, 3.0 * cell, faded(theme.control_accent, 0.18));
            p.dot(at, 2.0 * cell, faded(theme.control_accent, 0.3));
            p.dot(at, 1.25 * cell, theme.control_accent);
        }
        if p.focused {
            p.focus_ring(&plate, SETTINGS_CARD_RADIUS * p.scale);
        }
    }
}

impl TabletView {
    /// Whether the glyphs of this row's lines are all in the cache; the count of the
    /// pending ones.
    pub fn pending(&self, glyphs: &mut GlyphCache) -> usize {
        use slam_text::{Glyph, GlyphKey};
        self.lines
            .iter()
            .flat_map(|l| l.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_screen::{panel::panel_layout, tablet::DEVICE_CELLS};
    use std::sync::Arc;

    #[test]
    fn device_card_shows_the_full_connection_status_beside_both_buttons() {
        let theme = Theme::default();
        let layout = panel_layout(1920.0, 1080.0, &theme);
        let theme = theme.settings();
        let mut ts = Typesetter::new(
            Arc::new(slam_text::FontRegistry::with_builtin()),
            theme.font_weight,
        );
        let mut view = TabletView::new(
            TabletKind::Device,
            DEVICE_CELLS,
            2,
            theme,
            &RowLabels::default(),
        );
        for status in [
            "OpenTabletDriver 0.6.8.1 · connected",
            "OpenTabletDriver 0.6.8.1 · подключён",
        ] {
            view.set_dynamic(&format!("Wacom CTH-680\n{status}"), true);
            view.lay_out(&mut ts, &theme, &layout);
            let name = &view.lines[0].layout;
            let info = &view.lines[1].layout;
            assert_eq!(info.lines().last().unwrap().text.end, status.len());
            assert!(
                name.height() + info.height() + 0.25 * layout.cell()
                    <= layout.inner(0, DEVICE_CELLS).height
            );
        }
    }
}
