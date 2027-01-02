//! The rows of the tablet page (ADR-0213): the device card, the unsaved-changes bar, the
//! interactive area editor, the number grid, small buttons, the filter accordion, preset
//! chips and the empty state. This is the update side: states, geometry and input; the
//! draw side is [`super::tablet_view`].
//!
//! Keys: on a row of buttons Left and Right pick one and Enter presses it; on the area
//! editor Left and Right move the area by [`KEY_STEP`], Shift with them resizes its width
//! (the other axis is the number grid's); on the number grid Left and Right pick a field and
//! Enter types into it; on a filter header Enter opens or closes it and Left and Right turn
//! the filter off and on.

use super::area_edit::{self, AreaEdit, Handle};
use super::{
    AreaPreview, FIELD_LINE_CELLS, FIELD_ROW_CELLS, RowValue, RowWidget, SettingsAction,
    SettingsInput, SettingsLayout, SettingsScreen,
};
use crate::menu::Rect;
use crate::widgets::{
    Button, ButtonAction, ButtonInput, ButtonKind, ButtonLayout, Toggle, ToggleAction, ToggleInput,
    ToggleLayout, ValueEdit,
};

/// Cells of the device card and of the unsaved-changes bar.
pub const DEVICE_CELLS: u16 = 9;
pub const UNSAVED_CELLS: u16 = 8;
/// Cells of the area editor.
pub const AREA_CELLS: u16 = 33;
/// Cells of the band at the top of the area editor that holds its caption and size text.
pub const AREA_BAND_CELLS: f32 = 4.0;
/// Cells of a line of the number grid: the field and the gap under it.
pub const NUMBER_LINE_CELLS: u16 = 9;
/// Fields of the number grid in a line.
pub const NUMBER_COLUMNS: usize = 4;

/// The cells a number grid of `count` fields takes: a caption and a field a line.
pub fn number_cells(count: u8) -> u16 {
    (usize::from(count).div_ceil(NUMBER_COLUMNS) as u16) * NUMBER_LINE_CELLS
}
/// Cells of a line of small buttons.
pub const MINI_CELLS: u16 = 6;
/// Cells of a filter's header.
pub const FILTER_CELLS: u16 = 8;
/// Cells of a line of preset chips.
pub const CHIP_CELLS: u16 = 6;
/// The room at each side of a chip's content, in cells.
pub const CHIP_PAD: f32 = 1.5;
/// The plus of the add chip as it is seen (its picture has edges of its own) and the gap
/// after it, in cells.
pub const CHIP_PLUS: f32 = 1.75 * 14.0 / 24.0;
pub const CHIP_PLUS_GAP: f32 = 0.75;
/// The gap between chips, in cells.
pub const CHIP_GAP: f32 = 1.0;
/// Cells of the empty state's picture, heading and paragraph.
pub const HERO_CELLS: u16 = 30;
/// Cells of the steps box.
pub const STEPS_CELLS: u16 = 13;
/// Most buttons a row of buttons holds.
pub const MAX_SLOTS: usize = 2;
/// Most fields the number grid holds.
pub const MAX_NUMBERS: usize = 6;
/// What an arrow key moves or resizes the area by, in surface units.
pub const KEY_STEP: f32 = 1.0;

/// How a status reads: the colour of its dot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Ok,
    Warn,
    Error,
}

/// What a row of buttons is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    /// The device card: its buttons are square icons at the right end.
    Device,
    /// The unsaved-changes bar: a normal and a primary button at the right end.
    Unsaved,
    /// Small buttons side by side from the left.
    Mini,
}

/// The state of a row of buttons ([`SlotKind`]): which one the keys are on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotRow {
    pub kind: SlotKind,
    pub count: u8,
    pub focus: u8,
    pub tone: Tone,
    /// Bit `i` set: button `i` is dangerous (tinted red).
    pub danger: u8,
    /// Bit `i` set: button `i` is switched off (dimmed, takes no input).
    pub off: u8,
    /// The hold of the dangerous button: it confirms only when held.
    pub hold: Option<Button>,
}

impl SlotRow {
    pub fn new(kind: SlotKind, count: u8, danger: u8) -> SlotRow {
        SlotRow {
            kind,
            count: count.clamp(1, MAX_SLOTS as u8),
            focus: 0,
            tone: Tone::Ok,
            danger,
            off: 0,
            hold: (danger != 0).then(|| {
                Button::new(ButtonKind::Danger).with_hold(&crate::theme::Theme::default())
            }),
        }
    }

    pub fn cells(&self) -> u16 {
        match self.kind {
            SlotKind::Device => DEVICE_CELLS,
            SlotKind::Unsaved => UNSAVED_CELLS,
            SlotKind::Mini => MINI_CELLS,
        }
    }
}

/// The area editor's state: the area (see [`AreaPreview`]), the proportions it may be locked
/// to, the pen and a drag in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaEditor {
    pub area: AreaPreview,
    /// Width over height to keep while a corner is dragged (the screen's proportions).
    pub lock: Option<f32>,
    /// Where the pen is over the surface, if it is near.
    pub pen: Option<[f32; 2]>,
    drag: Option<AreaDrag>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AreaDrag {
    handle: Handle,
    /// The pointer's surface point where the drag began.
    grab: [f32; 2],
    start: AreaPreview,
}

/// Where the surface is in pixels: its top-left and pixels per surface unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaMap {
    pub origin: [f32; 2],
    pub fit: f32,
}

impl AreaMap {
    /// The surface point under pixel `p`.
    pub fn to_surface(&self, p: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - self.origin[0]) / self.fit,
            (p[1] - self.origin[1]) / self.fit,
        ]
    }

    pub fn to_pixels(&self, s: [f32; 2]) -> [f32; 2] {
        [
            self.origin[0] + s[0] * self.fit,
            self.origin[1] + s[1] * self.fit,
        ]
    }
}

impl AreaEditor {
    pub fn new(lock: Option<f32>) -> AreaEditor {
        AreaEditor {
            area: AreaPreview::default(),
            lock,
            pen: None,
            drag: None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The handle being dragged, if any.
    pub fn dragged(&self) -> Option<Handle> {
        self.drag.map(|d| d.handle)
    }

    /// Where the surface is inside `rect`, `pad` pixels from its edges.
    pub fn map(&self, rect: &Rect, pad: f32) -> Option<AreaMap> {
        let [sw, sh] = self.area.surface;
        if !(sw > 0.0 && sh > 0.0) {
            return None;
        }
        let room = [(rect.width - 2.0 * pad), (rect.height - 2.0 * pad)];
        let fit = (room[0] / sw).min(room[1] / sh);
        if !(fit > 0.0 && fit.is_finite()) {
            return None;
        }
        Some(AreaMap {
            origin: [
                rect.x + (rect.width - sw * fit) / 2.0,
                rect.y + (rect.height - sh * fit) / 2.0,
            ],
            fit,
        })
    }

    /// The handle at pixel `p`, with the handles `radius` pixels big.
    pub fn handle_at(&self, map: &AreaMap, p: [f32; 2], radius: f32) -> Option<Handle> {
        area_edit::hit(&self.area, map.to_surface(p), radius / map.fit)
    }

    /// Takes hold of what is at `p`. Returns whether anything was.
    pub fn press(&mut self, map: &AreaMap, p: [f32; 2], radius: f32) -> bool {
        let Some(handle) = self.handle_at(map, p, radius) else {
            return false;
        };
        self.drag = Some(AreaDrag {
            handle,
            grab: map.to_surface(p),
            start: self.area,
        });
        true
    }

    /// Moves the drag to pixel `p`; the new area, if a drag is on.
    pub fn drag_to(&mut self, map: &AreaMap, p: [f32; 2]) -> Option<AreaEdit> {
        let drag = self.drag?;
        let at = map.to_surface(p);
        let edit = match drag.handle {
            Handle::Body => {
                area_edit::drag_body(&drag.start, [at[0] - drag.grab[0], at[1] - drag.grab[1]])
            }
            Handle::Corner(c) => area_edit::drag_corner(&drag.start, c, at, self.lock),
        };
        self.area.size = edit.size;
        self.area.centre = edit.centre;
        Some(edit)
    }

    /// Lets go; the final area, if a drag was on.
    pub fn release(&mut self) -> Option<AreaEdit> {
        self.drag.take().map(|_| AreaEdit::of(&self.area))
    }

    /// Moves the area by `dx` along X, or (`resize`) widens it by that.
    pub fn nudge(&mut self, dx: f32, resize: bool) -> AreaEdit {
        let a = &self.area;
        let edit = if resize {
            let mut size = [(a.size[0] + dx).max(area_edit::MIN_SIDE), a.size[1]];
            if let Some(lock) = self.lock.filter(|l| *l > 0.0) {
                size[1] = size[0] / lock;
            }
            area_edit::fit(size, a.centre, a.rotation_deg, a.surface)
        } else {
            area_edit::fit(
                a.size,
                [a.centre[0] + dx, a.centre[1]],
                a.rotation_deg,
                a.surface,
            )
        };
        self.area.size = edit.size;
        self.area.centre = edit.centre;
        edit
    }
}

/// The number grid: `count` fields in two columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberGrid {
    pub count: u8,
    /// Digits shown after the point.
    pub decimals: u8,
    pub values: [f32; MAX_NUMBERS],
    pub focus: u8,
    edit: Option<(u8, ValueEdit)>,
    /// A field across the card of one whole number in this range ([`NumberGrid::field`]);
    /// `None` for a grid.
    range: Option<(u16, u16)>,
    /// The number typed into the field is out of its range.
    invalid: bool,
}

/// The most digits typed into a field.
const FIELD_DIGITS: usize = 4;

/// Puts `new` in place of `edit` if a field takes its text: digits only, no more than
/// [`FIELD_DIGITS`].
fn keep_digits(edit: &mut ValueEdit, new: ValueEdit) -> bool {
    let text = new.as_str();
    let takes = text.len() <= FIELD_DIGITS && text.bytes().all(|b| b.is_ascii_digit());
    if takes {
        *edit = new;
    }
    takes
}

impl NumberGrid {
    pub fn new(count: u8, decimals: u8) -> NumberGrid {
        NumberGrid {
            count: count.clamp(1, MAX_NUMBERS as u8),
            decimals,
            values: [0.0; MAX_NUMBERS],
            focus: 0,
            edit: None,
            range: None,
            invalid: false,
        }
    }

    /// A field across the card showing `value`, which takes whole numbers from `min` to
    /// `max`.
    pub fn field(min: u16, max: u16, value: u16) -> NumberGrid {
        let mut grid = NumberGrid::new(1, 0);
        grid.range = Some((min, max));
        grid.values[0] = f32::from(value);
        grid
    }

    /// Whether this is a field across the card, not a grid.
    pub fn is_field(&self) -> bool {
        self.range.is_some()
    }

    /// Whether the number typed into the field was refused.
    pub fn is_invalid(&self) -> bool {
        self.invalid
    }

    /// The cells the field takes under its box: for the key hints (`hints` while they show)
    /// or the error while a number is typed.
    pub fn extra_cells(&self, hints: bool) -> u16 {
        let shows = self.range.is_some() && self.edit.is_some() && (hints || self.invalid);
        if shows { FIELD_LINE_CELLS } else { 0 }
    }

    /// Drops the text being typed: the number stands as it was.
    pub(super) fn cancel(&mut self) {
        self.edit = None;
        self.invalid = false;
    }

    /// Applies the number typed, if any: the value to report. A field keeps a text that is
    /// no number of its range and says so; a grid drops one that is no number.
    fn commit(&mut self) -> Option<(u8, f64)> {
        let (field, edit) = self.edit?;
        let value = edit.parse();
        if let Some((min, max)) = self.range {
            let fits = value.filter(|v| (f64::from(min)..=f64::from(max)).contains(v));
            let Some(value) = fits else {
                self.invalid = true;
                return None;
            };
            self.cancel();
            // The same number is no change.
            if value as f32 == self.values[0] {
                return None;
            }
            self.values[0] = value as f32;
            return Some((field, value));
        }
        self.edit = None;
        let value = value?;
        self.values[usize::from(field)] = value as f32;
        Some((field, value))
    }

    /// What the screen tells the application when [`NumberGrid::commit`] gave `value`.
    fn action(&self, row: usize, (field, value): (u8, f64)) -> SettingsAction {
        if self.range.is_some() {
            SettingsAction::Changed {
                row,
                value: RowValue::Slider(value),
            }
        } else {
            SettingsAction::Number { row, field, value }
        }
    }

    pub fn cells(&self) -> u16 {
        if self.range.is_some() {
            FIELD_ROW_CELLS
        } else {
            number_cells(self.count)
        }
    }

    /// The field being typed into and its text.
    pub fn editing(&self) -> Option<(usize, &str)> {
        self.edit
            .as_ref()
            .map(|(i, e)| (usize::from(*i), e.as_str()))
    }

    /// The value being typed, with its caret and selection.
    pub fn edit(&self) -> Option<&ValueEdit> {
        self.edit.as_ref().map(|(_, e)| e)
    }

    /// Pastes `text` into the number being typed. Returns whether it changed.
    pub fn paste(&mut self, text: &str) -> bool {
        let field = self.range.is_some();
        let Some((_, edit)) = self.edit.as_mut() else {
            return false;
        };
        if !field {
            return edit.paste(text);
        }
        let mut new = *edit;
        let pasted = new.paste(text) && keep_digits(edit, new);
        self.invalid &= !pasted;
        pasted
    }

    pub(super) fn begin(&mut self, field: u8) {
        self.invalid = false;
        self.focus = field;
        self.edit = Some((
            field,
            ValueEdit::of_value(
                f64::from(self.values[usize::from(field)]),
                usize::from(self.decimals),
            ),
        ));
    }
}

/// A filter's header: its switch and whether its settings are open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterHead {
    pub toggle: Toggle,
    pub expanded: bool,
    /// When it began to close (its settings fade out first), 0 while it is not closing.
    pub closing: u64,
    /// A sound's header: it has a play button and the guest rows are its settings.
    pub play: bool,
}

impl SettingsLayout {
    /// The box of the number field alone in the row at `slot`: as high as a dropdown's.
    pub fn entry_field(&self, slot: usize) -> Rect {
        let inner = self.inner(slot, FIELD_ROW_CELLS);
        Rect {
            y: inner.y + 0.25 * self.cell,
            height: (self.theme.widget_height * self.scale).min(5.0 * self.cell),
            ..inner
        }
    }

    /// The room under [`SettingsLayout::entry_field`] for its hints or error.
    pub fn entry_line(&self, slot: usize) -> Rect {
        let field = self.entry_field(slot);
        Rect {
            y: field.y + field.height + 0.5 * self.cell,
            height: f32::from(FIELD_LINE_CELLS) * self.cell,
            ..field
        }
    }

    /// The buttons of the row of buttons at `slot`.
    pub fn slot_buttons(&self, slot: usize, row: &SlotRow) -> [Rect; MAX_SLOTS] {
        let inner = self.inner(slot, row.cells());
        let gap = self.card_pad() / 2.0;
        let cell = self.cell;
        let mut out = [Rect::default(); MAX_SLOTS];
        let n = usize::from(row.count);
        match row.kind {
            SlotKind::Device => {
                let side = (5.0 * cell).min(inner.height);
                for (i, r) in out.iter_mut().enumerate().take(n) {
                    *r = Rect {
                        x: inner.x + inner.width - (n - i) as f32 * side - (n - 1 - i) as f32 * gap,
                        y: inner.y + (inner.height - side) / 2.0,
                        width: side,
                        height: side,
                    };
                }
            }
            SlotKind::Unsaved => {
                let height = (5.0 * cell).min(inner.height);
                // The first is the normal button, the last the primary: wider.
                let widths = [12.0 * cell, 15.0 * cell];
                let mut right = inner.x + inner.width;
                for i in (0..n).rev() {
                    let width = widths[usize::from(i + 1 == n)];
                    out[i] = Rect {
                        x: right - width,
                        y: inner.y + (inner.height - height) / 2.0,
                        width,
                        height,
                    };
                    right -= width + gap;
                }
            }
            SlotKind::Mini => {
                let height = (4.25 * cell).min(inner.height);
                let width = 17.0 * cell;
                for (i, r) in out.iter_mut().enumerate().take(n) {
                    *r = Rect {
                        x: inner.x + i as f32 * (width + gap),
                        y: inner.y + (inner.height - height) / 2.0,
                        width,
                        height,
                    };
                }
            }
        }
        out
    }

    /// The space reserved at the right of the device card's text, for its buttons.
    pub fn slot_reserve(&self, row: &SlotRow) -> f32 {
        let gap = self.card_pad() / 2.0;
        match row.kind {
            SlotKind::Device => f32::from(row.count) * (5.0 * self.cell + gap),
            _ => 0.0,
        }
    }

    /// The area editor's box at `slot`.
    pub fn area_plate(&self, slot: usize) -> Rect {
        let inner = self.inner(slot, AREA_CELLS);
        Rect {
            height: (AREA_CELLS as f32 - 1.0) * self.cell,
            ..inner
        }
    }

    /// Where the surface is drawn: the plate under its caption band. The band is clear of
    /// the surface and of the handles (see [`Self::area_pad`]).
    pub fn area_field(&self, slot: usize) -> Rect {
        let plate = self.area_plate(slot);
        Rect {
            y: plate.y + AREA_BAND_CELLS * self.cell,
            height: (plate.height - AREA_BAND_CELLS * self.cell).max(0.0),
            ..plate
        }
    }

    /// The caption's and the size text's band, at the top of the plate.
    pub fn area_band(&self, slot: usize) -> Rect {
        Rect {
            height: AREA_BAND_CELLS * self.cell,
            ..self.area_plate(slot)
        }
    }

    /// The pixels from the field's edge to the surface: room for a handle (half of its side)
    /// and a few pixels more, so no handle reaches into the band.
    pub fn area_pad(&self) -> f32 {
        self.area_handle() * 1.0 + 1.0 * self.cell
    }

    /// How big a corner handle is, and how near to one a press takes it.
    pub fn area_handle(&self) -> f32 {
        0.625 * self.cell
    }

    pub fn area_grab(&self) -> f32 {
        1.25 * self.cell
    }

    /// Field `i` of the number grid at `slot`: four to a line, a caption above each.
    pub fn number_field(&self, slot: usize, count: u8, i: usize) -> Rect {
        let inner = self.inner(slot, number_cells(count));
        let gap = self.card_pad() / 2.0;
        let columns = NUMBER_COLUMNS as f32;
        let width = ((inner.width - gap * (columns - 1.0)) / columns).max(0.0);
        Rect {
            x: inner.x + (i % NUMBER_COLUMNS) as f32 * (width + gap),
            y: inner.y
                + (i / NUMBER_COLUMNS) as f32 * NUMBER_LINE_CELLS as f32 * self.cell
                + 2.5 * self.cell,
            width,
            height: 4.5 * self.cell,
        }
    }

    /// The caption over field `i` of the number grid.
    pub fn number_caption(&self, slot: usize, count: u8, i: usize) -> Rect {
        let field = self.number_field(slot, count, i);
        Rect {
            y: field.y - 2.5 * self.cell,
            height: 2.5 * self.cell,
            ..field
        }
    }

    /// The preset chip of the row at `slot`, `at` cells from the left of the card's inside
    /// and `width` cells wide.
    pub fn chip(&self, slot: usize, at: f32, width: f32) -> Rect {
        let inner = self.inner(slot, CHIP_CELLS);
        Rect {
            x: inner.x + at * self.cell,
            width: (width * self.cell).min(inner.width),
            height: 4.5 * self.cell,
            ..inner
        }
    }

    /// A filter header's switch, and the whole header (a tinted plate wider than the text).
    pub fn filter_toggle(&self, slot: usize) -> Rect {
        let inner = self.inner(slot, FILTER_CELLS);
        let width = self.theme.widget_toggle_width * self.scale;
        Rect { width, ..inner }
    }

    /// The play button of a sound's header at `slot`: a square left of the chevron.
    pub fn filter_play(&self, slot: usize) -> Rect {
        let inner = self.inner(slot, FILTER_CELLS);
        let side = (4.25 * self.cell).min(inner.height);
        Rect {
            x: inner.x + inner.width - 4.0 * self.cell - side,
            y: inner.y + (inner.height - side) / 2.0,
            width: side,
            height: side,
        }
    }

    /// The empty state's content box.
    pub fn hero(&self, slot: usize) -> Rect {
        self.inner(slot, HERO_CELLS)
    }
}

impl SettingsScreen {
    /// Opens or closes the filter header `row`; any other open one of its group closes, and
    /// for a sound's header any other open sound.
    pub fn set_filter_expanded(&mut self, row: usize, open: bool) {
        if row >= self.len {
            return;
        }
        let RowWidget::Filter(head) = &mut self.widgets[row] else {
            return;
        };
        if head.expanded == open {
            return;
        }
        let now = self.now_ns.max(1);
        head.expanded = open;
        head.closing = if open { 0 } else { now };
        let play = head.play;
        if open && play {
            // The guests move to the new header at once: no other one stays closing.
            for other in 0..self.len {
                if other != row
                    && let RowWidget::Filter(f) = &mut self.widgets[other]
                    && f.play
                {
                    f.expanded = false;
                    f.closing = 0;
                }
            }
        } else if open {
            let group = self.groups[row];
            for other in 0..self.len {
                if other != row
                    && self.groups[other] == group
                    && self.section_of[other] == self.section_of[row]
                    && let RowWidget::Filter(f) = &mut self.widgets[other]
                    && !f.play
                {
                    if f.expanded {
                        f.closing = now;
                    }
                    f.expanded = false;
                }
            }
        }
        if play {
            self.let_go_of_guests(now);
        }
        self.after_filter_change(row);
        // The guests that left from above may have taken the header out of view.
        if play && open && self.visible(row) {
            self.scroll = self.scroll.min(self.slot(row) as f32);
        }
    }

    /// Ends what is in progress on the guest rows before they change hands or go.
    fn let_go_of_guests(&mut self, now_ns: u64) {
        self.close_dropdowns();
        if self.active.is_some_and(|row| self.is_guest(row)) {
            self.set_active(None);
        }
        if self.is_guest(self.reset_row) {
            self.reset.set_enabled(false, now_ns);
            self.reset.set_enabled(true, now_ns);
        }
        let (first, count) = self.guests;
        for widget in &mut self.widgets[usize::from(first)..usize::from(first + count)] {
            if let RowWidget::Hold(button) = widget {
                button.set_enabled(false, now_ns);
                button.set_enabled(true, now_ns);
            }
        }
    }

    /// Ends the closings that have run their time: the settings of the closed filters go.
    pub(super) fn tick_filters(&mut self, now_ns: u64, layout: &SettingsLayout) {
        let ns = crate::theme::Theme::ns(layout.theme.row_fade_ms);
        let mut ended = false;
        for row in 0..self.len {
            if let RowWidget::Filter(f) = &mut self.widgets[row]
                && f.closing != 0
                && now_ns.saturating_sub(f.closing) >= ns
            {
                f.closing = 0;
                ended = true;
            }
        }
        if ended {
            let focus = self.focus;
            // Read before the guests lose their header.
            let parent = self.parent_filter.get(focus).copied();
            self.recompute_slots();
            self.scroll = self.scroll.clamp(0.0, self.max_scroll());
            if focus < self.len && !self.visible(focus) {
                self.focus = match parent {
                    Some(parent) if parent != u16::MAX => usize::from(parent),
                    _ => self.first_shown().unwrap_or(0),
                };
            }
        }
    }

    /// The rows under a collapsed header go, and the list lays out again.
    fn after_filter_change(&mut self, row: usize) {
        let focus = self.focus;
        self.recompute_slots();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        // A focus on a row that just went moves to the header.
        if focus < self.len && !self.visible(focus) {
            self.focus = row;
        }
    }

    /// Whether the filter header `row` is open.
    pub fn is_filter_expanded(&self, row: usize) -> bool {
        matches!(self.widgets.get(row), Some(RowWidget::Filter(f)) if f.expanded && row < self.len)
    }

    /// Shows the filter header `row`'s switch.
    pub fn set_filter_on(&mut self, row: usize, on: bool) {
        if let Some(RowWidget::Filter(f)) = self.widgets[..self.len].get_mut(row) {
            f.toggle.set(on);
        }
    }

    /// Selects preset chip `row` and clears the others of its group.
    pub fn select_chip(&mut self, row: usize) {
        if row >= self.len || !matches!(self.widgets[row], RowWidget::Chip(_)) {
            return;
        }
        let group = self.groups[row];
        for other in 0..self.len {
            if self.groups[other] == group
                && self.section_of[other] == self.section_of[row]
                && let RowWidget::Chip(on) = &mut self.widgets[other]
            {
                *on = other == row;
            }
        }
    }

    /// Clears every preset chip of `row`'s group (the draft matches none).
    pub fn clear_chips(&mut self, row: usize) {
        if row >= self.len {
            return;
        }
        let group = self.groups[row];
        for other in 0..self.len {
            if self.groups[other] == group
                && let RowWidget::Chip(on) = &mut self.widgets[other]
            {
                *on = false;
            }
        }
    }

    /// Tells the area editor `row` the area to show; ignored while it is dragged.
    pub fn set_area(&mut self, row: usize, area: AreaPreview) {
        if let Some(RowWidget::Area(e)) = self.widgets[..self.len].get_mut(row)
            && !e.is_dragging()
        {
            e.area = area;
        }
    }

    /// Tells the area editor `row` the proportions to keep while a corner is dragged.
    pub fn set_area_lock(&mut self, row: usize, lock: Option<f32>) {
        if let Some(RowWidget::Area(e)) = self.widgets[..self.len].get_mut(row) {
            e.lock = lock;
        }
    }

    /// Tells the area editor `row` where the pen is over the surface.
    pub fn set_area_pen(&mut self, row: usize, pen: Option<[f32; 2]>) {
        if let Some(RowWidget::Area(e)) = self.widgets[..self.len].get_mut(row) {
            e.pen = pen;
        }
    }

    /// Sets field `field` of the number grid `row`; ignored while that field is typed into.
    pub fn set_number(&mut self, row: usize, field: usize, value: f64) {
        if let Some(RowWidget::Numbers(n)) = self.widgets[..self.len].get_mut(row)
            && field < usize::from(n.count)
            && n.edit.is_none_or(|(i, _)| usize::from(i) != field)
        {
            n.values[field] = value as f32;
        }
    }

    /// Sets the dot colour of the device card `row`.
    pub fn set_device_tone(&mut self, row: usize, tone: Tone) {
        if let Some(RowWidget::Slots(s)) = self.widgets[..self.len].get_mut(row) {
            s.tone = tone;
        }
    }

    /// Switches button `slot` of the row of buttons `row` on or off.
    pub fn set_slot_enabled(&mut self, row: usize, slot: u8, enabled: bool) {
        if let Some(RowWidget::Slots(s)) = self.widgets[..self.len].get_mut(row)
            && slot < 8
        {
            if enabled {
                s.off &= !(1 << slot);
            } else {
                s.off |= 1 << slot;
            }
        }
    }

    /// Advances the holds of the rows of buttons; the press that completed one.
    pub(super) fn tick_slots(
        &mut self,
        now_ns: u64,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let mut action = None;
        for row in 0..self.len {
            if let RowWidget::Slots(s) = &mut self.widgets[row]
                && let Some(hold) = &mut s.hold
            {
                hold.retime(&layout.theme);
                if hold.update(now_ns) == Some(ButtonAction::Confirmed) {
                    let slot = (0..s.count).find(|i| s.danger >> i & 1 != 0).unwrap_or(0);
                    action = action.or(Some(SettingsAction::Slot { row, slot }));
                }
            }
        }
        action
    }

    /// Whether a number is being typed into the grid `row`.
    pub(super) fn number_editing(&self, row: usize) -> bool {
        matches!(&self.widgets[row], RowWidget::Numbers(n) if n.edit.is_some())
    }

    /// Whether a number is being typed into the field of row `row`.
    pub(super) fn field_editing(&self, row: usize) -> bool {
        matches!(&self.widgets[row], RowWidget::Numbers(n) if n.is_field() && n.edit.is_some())
    }

    /// Whether `row` is a row of the tablet page that the pointer drags.
    pub(super) fn area_dragging(&self) -> Option<usize> {
        (0..self.len).find(|r| matches!(&self.widgets[*r], RowWidget::Area(e) if e.is_dragging()))
    }

    /// Input for the tablet page's own widgets; `None` for any other widget (the caller goes
    /// on), `Some(action)` when it was one of them.
    pub(super) fn route_tablet(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<Option<SettingsAction>> {
        let slot = self.slot(row);
        let press = match input {
            SettingsInput::PointerPress { x, y } => Some([x, y]),
            _ => None,
        };
        match &mut self.widgets[row] {
            RowWidget::Slots(s) => {
                let s = *s;
                let (now, scale) = (self.now_ns, layout.scale);
                let rects = layout.slot_buttons(slot, &s);
                let at = self.pointer;
                // The button a press or Enter takes, if it is on.
                let target = match input {
                    SettingsInput::Activate => Some(s.focus),
                    _ => press.and_then(|p| {
                        (0..s.count).find(|i| rects[usize::from(*i)].contains(p[0], p[1]))
                    }),
                }
                .filter(|i| s.off >> i & 1 == 0);
                let RowWidget::Slots(live) = &mut self.widgets[row] else {
                    return None;
                };
                let hold_in = |live: &mut SlotRow, input: ButtonInput| {
                    let i = live
                        .hold
                        .is_some()
                        .then(|| (0..live.count).find(|i| live.danger >> i & 1 != 0))
                        .flatten()?;
                    let bounds = ButtonLayout::new(rects[usize::from(i)], scale);
                    let action = live.hold.as_mut()?.input(input, &bounds, now);
                    (action == Some(ButtonAction::Confirmed)).then_some(i)
                };
                match input {
                    SettingsInput::Left | SettingsInput::Right => {
                        let step = matches!(input, SettingsInput::Right);
                        if step && live.focus + 1 < live.count {
                            live.focus += 1;
                        } else if !step && live.focus > 0 {
                            live.focus -= 1;
                        }
                        return Some(None);
                    }
                    SettingsInput::PointerMove { x, y } => {
                        hold_in(live, ButtonInput::PointerMove { x, y });
                        return Some(None);
                    }
                    SettingsInput::PointerRelease => {
                        let confirmed =
                            hold_in(live, ButtonInput::PointerRelease { x: at[0], y: at[1] });
                        return Some(confirmed.map(|slot| SettingsAction::Slot { row, slot }));
                    }
                    SettingsInput::ActivateRelease => {
                        hold_in(live, ButtonInput::ActivateRelease);
                        return Some(None);
                    }
                    _ => {}
                }
                let Some(i) = target else {
                    return Some(None);
                };
                live.focus = i;
                let danger = live.danger >> i & 1 != 0;
                let confirmed = if danger {
                    let input = match input {
                        SettingsInput::PointerPress { x, y } => ButtonInput::PointerPress { x, y },
                        _ => ButtonInput::Activate,
                    };
                    hold_in(live, input)
                } else {
                    Some(i)
                };
                Some(confirmed.map(|slot| SettingsAction::Slot { row, slot }))
            }
            RowWidget::Chip(_) | RowWidget::ChipAdd => {
                let [at, width] = self.chip_box[row];
                let hit = match press {
                    Some(p) => layout.chip(slot, at, width).contains(p[0], p[1]),
                    None => matches!(input, SettingsInput::Activate),
                };
                if hit && matches!(self.widgets[row], RowWidget::Chip(_)) {
                    self.select_chip(row);
                }
                Some(hit.then_some(SettingsAction::Pressed { row }))
            }
            RowWidget::Hero | RowWidget::Steps => Some(None),
            RowWidget::Filter(head) => {
                let toggle = layout.filter_toggle(slot);
                let tl = ToggleLayout::new(toggle, &layout.theme, layout.scale);
                let (now, slide) = (self.now_ns, self.slide_ns);
                let flip = |head: &mut FilterHead, input: ToggleInput| {
                    head.toggle
                        .input_at(input, &tl, now, slide)
                        .map(|ToggleAction::Changed(v)| SettingsAction::Changed {
                            row,
                            value: RowValue::Toggle(v),
                        })
                };
                match input {
                    SettingsInput::Left | SettingsInput::Right => {
                        let want = matches!(input, SettingsInput::Right);
                        if head.toggle.value() == want {
                            return Some(None);
                        }
                        Some(flip(head, ToggleInput::Activate))
                    }
                    SettingsInput::Activate => {
                        let open = !head.expanded;
                        self.set_filter_expanded(row, open);
                        Some(Some(SettingsAction::Expanded { row, open }))
                    }
                    _ => {
                        let p = press?;
                        if head.play && layout.filter_play(slot).contains(p[0], p[1]) {
                            return Some(Some(SettingsAction::Slot { row, slot: 0 }));
                        }
                        if toggle.contains(p[0], p[1]) {
                            return Some(flip(
                                head,
                                ToggleInput::PointerPress { x: p[0], y: p[1] },
                            ));
                        }
                        let open = !head.expanded;
                        self.set_filter_expanded(row, open);
                        Some(Some(SettingsAction::Expanded { row, open }))
                    }
                }
            }
            RowWidget::Area(_) => Some(self.route_area(row, input, layout)),
            RowWidget::Numbers(_) => Some(self.route_numbers(row, input, layout)),
            _ => None,
        }
    }

    fn route_area(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let plate = layout.area_field(self.slot(row));
        let (pad, grab) = (layout.area_pad(), layout.area_grab());
        let RowWidget::Area(e) = &mut self.widgets[row] else {
            return None;
        };
        let done = |edit: AreaEdit, done: bool| SettingsAction::Area {
            row,
            size: edit.size,
            centre: edit.centre,
            done,
        };
        match input {
            SettingsInput::PointerPress { x, y } => {
                let map = e.map(&plate, pad)?;
                e.press(&map, [x, y], grab);
                None
            }
            SettingsInput::PointerMove { x, y } => {
                let map = e.map(&plate, pad)?;
                e.drag_to(&map, [x, y]).map(|edit| done(edit, false))
            }
            SettingsInput::PointerRelease => e.release().map(|edit| done(edit, true)),
            SettingsInput::Left | SettingsInput::Right => {
                let dx = if matches!(input, SettingsInput::Right) {
                    KEY_STEP
                } else {
                    -KEY_STEP
                };
                Some(done(e.nudge(dx, false), true))
            }
            SettingsInput::FineLeft | SettingsInput::FineRight => {
                let dx = if matches!(input, SettingsInput::FineRight) {
                    KEY_STEP
                } else {
                    -KEY_STEP
                };
                Some(done(e.nudge(dx, true), true))
            }
            _ => None,
        }
    }

    fn route_numbers(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let slot = self.slot(row);
        let RowWidget::Numbers(n) = &mut self.widgets[row] else {
            return None;
        };
        if let Some((_, edit)) = &mut n.edit {
            let mut new = *edit;
            let changed = match input {
                SettingsInput::Type(c) => new.type_char(c),
                SettingsInput::Erase => new.erase(),
                SettingsInput::EraseWord => new.erase_all(),
                SettingsInput::Edit(key) => new.edit(key),
                SettingsInput::Back => {
                    n.cancel();
                    return None;
                }
                SettingsInput::Activate => return n.commit().map(|done| n.action(row, done)),
                _ => return None,
            };
            // A changed text is not yet refused.
            let changed = changed && new.as_str() != edit.as_str();
            if n.range.is_none() {
                *edit = new;
            } else if keep_digits(edit, new) && changed {
                n.invalid = false;
            }
            return None;
        }
        match input {
            SettingsInput::Left => {
                n.focus = n.focus.saturating_sub(1);
                None
            }
            SettingsInput::Right => {
                n.focus = (n.focus + 1).min(n.count - 1);
                None
            }
            SettingsInput::Activate => {
                n.begin(n.focus);
                None
            }
            SettingsInput::PointerPress { x, y } => {
                let field = n.range.is_some();
                let hit = (0..usize::from(n.count)).find(|i| {
                    let rect = if field {
                        layout.entry_field(slot)
                    } else {
                        layout.number_field(slot, n.count, *i)
                    };
                    rect.contains(x, y)
                });
                if let Some(i) = hit {
                    n.begin(i as u8);
                }
                None
            }
            _ => None,
        }
    }

    /// Commits the number being typed into grid `row` (a press elsewhere).
    pub(super) fn commit_number(&mut self, row: usize) -> Option<SettingsAction> {
        let RowWidget::Numbers(n) = &mut self.widgets[row] else {
            return None;
        };
        n.commit().map(|done| n.action(row, done))
    }

    /// Whether the press at `p` is on the number field being typed into on grid `row`.
    pub(super) fn on_edited_number(
        &self,
        row: usize,
        layout: &SettingsLayout,
        p: [f32; 2],
    ) -> bool {
        let RowWidget::Numbers(n) = &self.widgets[row] else {
            return false;
        };
        n.edit.is_some_and(|(i, _)| {
            let slot = self.slot(row);
            let rect = if n.is_field() {
                layout.entry_field(slot)
            } else {
                layout.number_field(slot, n.count, usize::from(i))
            };
            rect.contains(p[0], p[1])
        })
    }
}

/// The width of a card's inside in the settings panel, in cells: what chips wrap at.
pub fn panel_inner_cells() -> f32 {
    let theme = crate::theme::Theme::default().settings();
    let layout = super::panel::panel_layout(1920.0, 1080.0, &theme);
    layout.inner(0, CHIP_CELLS).width / layout.cell()
}

impl SettingsScreen {
    /// Tells the width of chip row `row` in cells ([`super::view::measure_chip`]); 0 goes
    /// back to the equal halves of the line.
    pub fn set_chip_width(&mut self, row: usize, cells: f32) {
        if row < self.len && self.chip_w[row] != cells {
            self.chip_w[row] = cells;
            self.recompute_slots();
        }
    }
}
