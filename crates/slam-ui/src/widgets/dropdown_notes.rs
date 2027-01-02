//! The open list and the box of a dropdown whose options explain themselves (ADR-0321): each
//! option has its name, a dim note under it and, at the right, a dim number. The texts may
//! wrap, so every option has its own height; [`super::DropdownLayout`] places them.

use std::fmt::Write;
use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::{Look, draw, push_left, push_right};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};

/// The most options a dropdown with notes has.
pub const MAX_NOTED: usize = 8;

/// The most numbers that follow something outside the list ([`NoteValue::Live`]).
pub const LIVE_VALUES: usize = MAX_NOTED;

/// Per option: the lines of its name and of its note, packed as `name << 4 | note`; 0 past
/// the last option. All zero: a plain list.
pub type NoteLines = [u8; MAX_NOTED];

/// Heights and gaps, in reference units.
const NAME_LINE: f32 = 19.0;
const NOTE_LINE: f32 = 16.0;
const PAD_Y: f32 = 8.0;
const PAD_X: f32 = 12.0;
pub(crate) const LIST_PAD: f32 = 5.0;
pub(crate) const LIST_GAP: f32 = 6.0;
/// The most lines a name and a note wrap to.
const WRAP_LINES: u32 = 3;
/// The widest number: the room every option and the box keep at the right.
const WIDEST_NUMBER: &str = "8000";
/// The glyphs a number can have, asked for up front.
const DIGITS: &str = "0123456789";

/// What stands at the right of an option.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NoteValue {
    #[default]
    None,
    Text(String),
    /// The number of this index among those given by [`super::DropdownView::set_live`],
    /// with the unit.
    Live(u8),
}

/// One option's texts besides its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionNote {
    pub note: String,
    pub value: NoteValue,
    /// What the closed box calls the option; empty for its name.
    pub closed: String,
}

/// The texts of a dropdown with notes; no items for a plain one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionNotes {
    pub items: Vec<OptionNote>,
    /// The unit after a live number, with its leading space.
    pub unit: String,
}

impl OptionNotes {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// The height of an option of `packed` lines at `scale`.
pub(crate) fn item_height(packed: u8, scale: f32) -> f32 {
    let (name, note) = (f32::from(packed >> 4), f32::from(packed & 0xf));
    (2.0 * PAD_Y + name * NAME_LINE + note * NOTE_LINE) * scale
}

/// The room the widest number takes.
fn number_room(setter: &mut Typesetter, theme: &Theme, unit: &str, scale: f32) -> f32 {
    let mut line = Line::new(&format!("{WIDEST_NUMBER}{unit}"));
    setter.lay_out_face(&mut line, theme.value_face(scale));
    line.layout.width()
}

/// The room of an option's texts in an option `width` wide.
fn text_room(width: f32, number: f32, scale: f32) -> f32 {
    (width - (3.0 * PAD_X) * scale - number).max(0.0)
}

/// The room of the box's name in a box `width` wide, with the chevron at its right.
fn box_room(theme: &Theme, width: f32, number: f32, scale: f32) -> f32 {
    let chevron = theme.caption_size * scale * 1.3;
    (width - 2.0 * theme.widget_pad * scale - chevron - number - PAD_X * scale).max(0.0)
}

/// For a dropdown `width` wide at `scale` with options `names`: the lines of each option in
/// the open list, and the lines of each option's name in the closed box. Allocates.
pub(crate) fn measure(
    registry: Arc<FontRegistry>,
    theme: &Theme,
    names: &[String],
    notes: &OptionNotes,
    width: f32,
    scale: f32,
) -> (NoteLines, [u8; MAX_NOTED]) {
    let mut setter = Typesetter::new(registry, theme.font_weight);
    let number = number_room(&mut setter, theme, &notes.unit, scale);
    let item = (width - 2.0 * LIST_PAD * scale).max(0.0);
    let room = text_room(item, number, scale);
    let mut lines = NoteLines::default();
    let mut boxed = [1; MAX_NOTED];
    let mut count = |text: &str, face, room: f32| {
        let mut line = Line::new(text);
        setter.lay_out_ellipsis(&mut line, face, room, WRAP_LINES);
        line.layout.lines().len().max(1) as u8
    };
    let bold = theme.semibold_face(theme.caption_size * scale);
    for (i, (name, note)) in names.iter().zip(&notes.items).take(MAX_NOTED).enumerate() {
        // The wider of the two weights, so that choosing an option moves nothing.
        let name_lines = count(name, bold, room);
        let note_lines = count(&note.note, theme.note_face(scale), room);
        lines[i] = name_lines << 4 | note_lines;
        let closed = if note.closed.is_empty() {
            name
        } else {
            &note.closed
        };
        let face = theme.caption_face(scale);
        boxed[i] = count(closed, face, box_room(theme, width, number, scale));
    }
    (lines, boxed)
}

struct Item {
    name: Line,
    chosen: Line,
    note: Line,
    closed: Line,
    number: Line,
    value: NoteValue,
}

/// The draw side of a dropdown with notes. Texts are laid out when the scale, the width or a
/// live number changes.
pub(crate) struct Noted {
    setter: Typesetter,
    items: Vec<Item>,
    unit: String,
    live: [u32; LIVE_VALUES],
    digits: Line,
    laid: Option<(f32, f32)>,
    number_room: f32,
}

/// Writes `value` with `unit` into the reserved `line`.
fn format_number(line: &mut Line, value: &NoteValue, live: &[u32; LIVE_VALUES], unit: &str) {
    line.text.clear();
    match value {
        NoteValue::None => {}
        NoteValue::Text(text) => line.text.push_str(text),
        NoteValue::Live(at) => {
            if let Some(number) = live.get(usize::from(*at)).filter(|n| **n > 0) {
                // Writing to a String cannot fail.
                let _ = write!(line.text, "{number}{unit}");
            }
        }
    }
}

impl Noted {
    pub(crate) fn new(
        registry: Arc<FontRegistry>,
        theme: &Theme,
        names: &[&str],
        notes: &OptionNotes,
    ) -> Noted {
        let items = names
            .iter()
            .zip(&notes.items)
            .map(|(name, note)| {
                let mut number = Line::new("");
                number.text.reserve(32);
                format_number(&mut number, &note.value, &[0; LIVE_VALUES], &notes.unit);
                Item {
                    name: Line::new(name),
                    chosen: Line::new(name),
                    note: Line::new(&note.note),
                    closed: Line::new(if note.closed.is_empty() {
                        name
                    } else {
                        &note.closed
                    }),
                    number,
                    value: note.value.clone(),
                }
            })
            .collect();
        Noted {
            setter: Typesetter::new(registry, theme.font_weight),
            items,
            unit: notes.unit.clone(),
            live: [0; LIVE_VALUES],
            digits: Line::new(DIGITS),
            laid: None,
            number_room: 0.0,
        }
    }

    /// Shows `live` from now on; only the numbers that changed are laid out again.
    pub(crate) fn set_live(&mut self, theme: &Theme, live: [u32; LIVE_VALUES]) {
        if live == self.live {
            return;
        }
        let old = std::mem::replace(&mut self.live, live);
        let scale = self.laid.map_or(1.0, |(scale, _)| scale);
        for item in &mut self.items {
            let NoteValue::Live(at) = item.value else {
                continue;
            };
            let at = usize::from(at);
            if old.get(at) == live.get(at) {
                continue;
            }
            format_number(&mut item.number, &item.value, &live, &self.unit);
            self.setter
                .lay_out_face(&mut item.number, theme.value_face(scale));
        }
    }

    /// Lays the texts out for a box `width` wide at `scale`, unless they are.
    pub(crate) fn lay_out(&mut self, theme: &Theme, width: f32, scale: f32) {
        if self.laid == Some((scale, width)) {
            return;
        }
        self.laid = Some((scale, width));
        self.number_room = number_room(&mut self.setter, theme, &self.unit, scale);
        self.setter
            .lay_out_face(&mut self.digits, theme.value_face(scale));
        let item_width = (width - 2.0 * LIST_PAD * scale).max(0.0);
        let room = text_room(item_width, self.number_room, scale);
        let closed_room = box_room(theme, width, self.number_room, scale);
        let caption = theme.caption_face(scale);
        let bold = theme.semibold_face(theme.caption_size * scale);
        let note = theme.note_face(scale);
        for item in &mut self.items {
            self.setter
                .lay_out_ellipsis(&mut item.name, caption, room, WRAP_LINES);
            self.setter
                .lay_out_ellipsis(&mut item.chosen, bold, room, WRAP_LINES);
            self.setter
                .lay_out_ellipsis(&mut item.note, note, room, WRAP_LINES);
            self.setter
                .lay_out_ellipsis(&mut item.closed, caption, closed_room, WRAP_LINES);
            self.setter
                .lay_out_face(&mut item.number, theme.value_face(scale));
        }
    }

    pub(crate) fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.items
            .iter()
            .flat_map(|i| [&i.name, &i.chosen, &i.note, &i.closed, &i.number])
            .chain(std::iter::once(&self.digits))
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// The number of option `index` as it reads now.
    #[cfg(test)]
    pub(crate) fn number(&self, index: usize) -> &str {
        self.items.get(index).map_or("", |i| i.number.text.as_str())
    }

    /// The closed box's texts for option `index`: the name at the left, the number
    /// before the chevron, which starts `chevron` from the box's left edge.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_box(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        theme: &Theme,
        index: usize,
        rect: &Rect,
        chevron: f32,
        scale: f32,
        opacity: f32,
    ) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        push_left(
            text,
            &item.closed,
            rect,
            theme.widget_pad * scale,
            faded(theme.text, opacity),
            glyphs,
            theme,
        );
        let before = Rect {
            width: (chevron - rect.x).max(0.0),
            ..*rect
        };
        push_right(
            text,
            &item.number,
            &before,
            PAD_X * scale / 2.0,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
    }

    /// Option `index` in the open list.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_item(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        theme: &Theme,
        index: usize,
        rect: &Rect,
        highlighted: bool,
        selected: bool,
        scale: f32,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        let fill = if selected {
            Some(faded(theme.control_accent, 0.2 * opacity))
        } else if highlighted {
            Some(faded(theme.button_hover_fill, opacity))
        } else {
            None
        };
        if let Some(fill) = fill {
            draw(shapes, white, rect, fill, Look::Round, theme, scale);
        }
        // The highlight stays seen on the option that is chosen.
        if selected && highlighted {
            let over = faded(theme.button_hover_fill, 0.5 * opacity);
            draw(shapes, white, rect, over, Look::Round, theme, scale);
        }
        let name = if selected { &item.chosen } else { &item.name };
        let (name_height, note_height) = (name.layout.height(), item.note.layout.height());
        let top = rect.y + (rect.height - name_height - note_height) / 2.0;
        let pad = PAD_X * scale;
        let line = |y: f32, height: f32| Rect { y, height, ..*rect };
        push_left(
            text,
            name,
            &line(top, name_height),
            pad,
            faded(theme.text, opacity),
            glyphs,
            theme,
        );
        push_left(
            text,
            &item.note,
            &line(top + name_height, note_height),
            pad,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
        push_right(
            text,
            &item.number,
            rect,
            pad,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
    }
}

#[cfg(test)]
mod tests;
