//! The settings of one mod, opened under its tile like an accordion (ADR-0242; the rows and
//! the keys are ADR-0057's). The application gives the rows of that mod and writes back what
//! the player changes, resolving a row index to a setting itself; the panel knows nothing of
//! mods.
//!
//! The gear on the tile, a right click on it and Tab open and close it; so do Esc (closes)
//! and the mod going off (closes). Arrows pick a row and change its value, Delete resets it.

use super::{ModSelectAction, SongSelectInput};
use crate::menu::Rect;
use crate::theme::ModMock;
use crate::widgets::{
    Slider, SliderAction, SliderInput, SliderLayout, Toggle, ToggleAction, ToggleInput,
    ToggleLayout,
};

/// Most rows the settings hold; the rest are dropped.
pub const MAX_SETTING_ROWS: usize = 32;
/// Most named values of a choice row.
pub const MAX_CHOICES: usize = 3;

/// Whether the settings show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CustomisationState {
    #[default]
    Collapsed,
    Expanded,
}

/// What a row holds. Labels are Fluent keys (`SongSelectLabels::setting_texts` has the
/// texts).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SettingRowKind {
    /// A mod's name, above its settings: takes no room under a tile.
    #[default]
    Header,
    Number {
        /// What the slider shows; for an unset value the beatmap's.
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        decimals: u8,
        /// The value is not set (shown dimmed): it follows the beatmap.
        unset: bool,
    },
    Toggle {
        value: bool,
    },
    Choice {
        /// `None`: a value without a name.
        index: Option<usize>,
        count: usize,
        /// Keys of the value names; the first `count` count.
        values: [&'static str; MAX_CHOICES],
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SettingRow {
    /// Fluent key of the label (of the mod's name for a header).
    pub label: &'static str,
    /// Text after a number ("x" for speeds).
    pub suffix: &'static str,
    pub kind: SettingRowKind,
}

impl SettingRow {
    pub const EMPTY: SettingRow = SettingRow {
        label: "",
        suffix: "",
        kind: SettingRowKind::Header,
    };

    pub fn is_header(&self) -> bool {
        matches!(self.kind, SettingRowKind::Header)
    }

    /// The room the row takes under a tile, in [`ModMock`] units.
    fn height(&self, m: &ModMock) -> f32 {
        match self.kind {
            SettingRowKind::Header => 0.0,
            SettingRowKind::Number { .. } => m.setting_number_height,
            SettingRowKind::Toggle { .. } | SettingRowKind::Choice { .. } => m.setting_line_height,
        }
    }
}

/// A value the player gave a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingValue {
    Number(f64),
    Toggle(bool),
    Choice(usize),
}

/// The room the settings `rows` take under a tile, padding included, in [`ModMock`] units;
/// 0 for no settings.
pub fn settings_height(rows: &[SettingRow], m: &ModMock) -> f32 {
    let rows: f32 = rows.iter().map(|r| r.height(m)).sum();
    if rows <= 0.0 {
        return 0.0;
    }
    m.setting_pad_top + rows + m.setting_pad_bottom
}

/// Where the rows are, under the tile (the settings' own area, right under the tile, as
/// wide as it): shared by hit testing and drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomisationLayout {
    pub area: Rect,
    pub scale: f32,
    pad_x: f32,
    pad_top: f32,
    number_height: f32,
    line_height: f32,
    toggle: [f32; 2],
    track_height: f32,
    knob: f32,
}

impl CustomisationLayout {
    /// The settings at `area`, with `scale` pixels per [`ModMock`] unit.
    pub fn new(area: Rect, m: &ModMock, scale: f32) -> CustomisationLayout {
        CustomisationLayout {
            area,
            scale,
            pad_x: m.setting_pad_x * scale,
            pad_top: m.setting_pad_top * scale,
            number_height: m.setting_number_height * scale,
            line_height: m.setting_line_height * scale,
            toggle: m.setting_toggle.map(|v| v * scale),
            track_height: crate::theme::typography::units(4.0) * scale,
            knob: crate::theme::typography::units(14.0) * scale,
        }
    }

    /// The area of row `row` of `rows`; a header has none (zero height).
    pub fn row_rect(&self, rows: &[SettingRow], row: usize) -> Rect {
        let mut y = self.area.y + self.pad_top;
        let x = self.area.x + self.pad_x;
        let width = (self.area.width - 2.0 * self.pad_x).max(0.0);
        for (i, r) in rows.iter().enumerate() {
            let height = match r.kind {
                SettingRowKind::Header => 0.0,
                SettingRowKind::Number { .. } => self.number_height,
                _ => self.line_height,
            };
            if i == row {
                return Rect {
                    x,
                    y,
                    width,
                    height,
                };
            }
            y += height;
        }
        Rect {
            x,
            y,
            width: 0.0,
            height: 0.0,
        }
    }

    /// Where a row's label goes: the top line of a number row, the whole of a one-line row.
    pub fn label_rect(&self, row: &Rect, number: bool) -> Rect {
        Rect {
            height: if number { row.height / 2.0 } else { row.height },
            ..*row
        }
    }

    /// The slider of a number row at `row`: the value on the label's line at the right, the
    /// track on the line below it, as wide as the row.
    pub fn slider(&self, row: &Rect) -> SliderLayout {
        let top = Rect {
            height: row.height / 2.0,
            ..*row
        };
        let below = Rect {
            y: row.y + row.height / 2.0,
            height: row.height / 2.0,
            ..*row
        };
        // The knob's half on either side stays on the row.
        let inset = self.knob / 2.0;
        SliderLayout {
            bounds: *row,
            track: Rect {
                x: below.x + inset,
                y: below.y + (below.height - self.track_height) / 2.0,
                width: (below.width - 2.0 * inset).max(0.0),
                height: self.track_height,
            },
            hit: below,
            value: top,
            value_pad: 0.0,
            scale: self.scale,
        }
    }

    /// The knob's size.
    pub fn knob(&self) -> f32 {
        self.knob
    }

    /// A toggle over the whole row, its switch at the right: a press anywhere on it flips it.
    pub fn toggle(&self, row: &Rect) -> ToggleLayout {
        let [width, height] = self.toggle;
        ToggleLayout {
            bounds: *row,
            track: Rect {
                x: row.x + row.width - width,
                y: row.y + (row.height - height) / 2.0,
                width,
                height,
            },
            scale: self.scale,
        }
    }

    /// The value box of a choice row, at the right.
    pub fn choice(&self, row: &Rect) -> Rect {
        let width = row.width * 0.45;
        Rect {
            x: row.x + row.width - width,
            y: row.y + row.height * 0.15,
            width,
            height: row.height * 0.7,
        }
    }
}

/// What the draw side needs; `Copy`, so a snapshot allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomisationSnapshot {
    pub state: CustomisationState,
    /// The tile the settings hang under: column and index.
    pub tile: (usize, usize),
    pub len: usize,
    pub rows: [SettingRow; MAX_SETTING_ROWS],
    /// The row the keyboard acts on.
    pub selected: usize,
    pub hover: Option<usize>,
}

impl Default for CustomisationSnapshot {
    fn default() -> CustomisationSnapshot {
        CustomisationSnapshot {
            state: CustomisationState::Collapsed,
            tile: (0, 0),
            len: 0,
            rows: [SettingRow::EMPTY; MAX_SETTING_ROWS],
            selected: 0,
            hover: None,
        }
    }
}

impl CustomisationSnapshot {
    /// Whether some row has a setting.
    pub fn is_enabled(&self) -> bool {
        self.rows[..self.len].iter().any(|r| !r.is_header())
    }

    /// The tile the open settings hang under.
    pub fn open_tile(&self) -> Option<(usize, usize)> {
        (self.state == CustomisationState::Expanded).then_some(self.tile)
    }

    pub fn rows(&self) -> &[SettingRow] {
        &self.rows[..self.len]
    }
}

/// The settings' state on the update thread.
#[derive(Clone, Debug)]
pub struct Customisation {
    state: CustomisationState,
    tile: (usize, usize),
    rows: [SettingRow; MAX_SETTING_ROWS],
    len: usize,
    selected: usize,
    hover: Option<usize>,
    /// The slider being dragged, with its row.
    drag: Option<(usize, Slider)>,
}

impl Default for Customisation {
    fn default() -> Customisation {
        Customisation {
            state: CustomisationState::Collapsed,
            tile: (0, 0),
            rows: [SettingRow::EMPTY; MAX_SETTING_ROWS],
            len: 0,
            selected: 0,
            hover: None,
            drag: None,
        }
    }
}

impl Customisation {
    pub fn state(&self) -> CustomisationState {
        self.state
    }

    pub fn is_expanded(&self) -> bool {
        self.state != CustomisationState::Collapsed
    }

    /// The tile the open settings hang under.
    pub fn open_tile(&self) -> Option<(usize, usize)> {
        self.is_expanded().then_some(self.tile)
    }

    /// Whether some row has a setting; the settings cannot open otherwise.
    pub fn is_enabled(&self) -> bool {
        self.rows[..self.len].iter().any(|r| !r.is_header())
    }

    pub fn rows(&self) -> &[SettingRow] {
        &self.rows[..self.len]
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Whether a slider is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn snapshot(&self) -> CustomisationSnapshot {
        CustomisationSnapshot {
            state: self.state,
            tile: self.tile,
            len: self.len,
            rows: self.rows,
            selected: self.selected,
            hover: self.hover,
        }
    }

    /// The room the open settings take under their tile, in [`ModMock`] units; 0 when
    /// collapsed.
    pub fn height(&self, m: &ModMock) -> f32 {
        if self.is_expanded() {
            settings_height(self.rows(), m)
        } else {
            0.0
        }
    }

    /// Replaces the rows (keeping the selection by position and a drag in progress when the
    /// row is still a number). Rows past [`MAX_SETTING_ROWS`] are dropped. Without a
    /// setting the settings close.
    pub fn set_rows(&mut self, rows: &[SettingRow]) {
        self.len = rows.len().min(MAX_SETTING_ROWS);
        self.rows[..self.len].copy_from_slice(&rows[..self.len]);
        self.rows[self.len..].fill(SettingRow::EMPTY);
        if self.selected >= self.len || self.rows[self.selected].is_header() {
            self.selected = self.first_setting().unwrap_or(0);
        }
        if let Some((row, _)) = self.drag
            && !matches!(
                self.rows.get(row).map(|r| r.kind),
                Some(SettingRowKind::Number { .. })
            )
        {
            self.drag = None;
        }
        self.hover = self.hover.filter(|&r| r < self.len);
        if !self.is_enabled() {
            self.collapse();
        }
    }

    fn first_setting(&self) -> Option<usize> {
        self.rows[..self.len].iter().position(|r| !r.is_header())
    }

    pub fn collapse(&mut self) {
        self.state = CustomisationState::Collapsed;
        self.drag = None;
        self.hover = None;
    }

    /// Opens the settings under the tile `index` of `column`, the first setting selected.
    /// Does nothing without settings.
    pub fn open_under(&mut self, column: usize, index: usize) {
        if !self.is_enabled() {
            return;
        }
        self.state = CustomisationState::Expanded;
        self.tile = (column, index);
        self.drag = None;
        self.selected = self.first_setting().unwrap_or(0);
    }

    fn row_at(&self, x: f32, y: f32, layout: &CustomisationLayout) -> Option<usize> {
        if !layout.area.contains(x, y) {
            return None;
        }
        (0..self.len).find(|&row| {
            !self.rows[row].is_header() && layout.row_rect(self.rows(), row).contains(x, y)
        })
    }

    fn changed(&mut self, row: usize, value: SettingValue) -> Option<ModSelectAction> {
        match (&mut self.rows[row].kind, value) {
            (
                SettingRowKind::Number {
                    value: v, unset, ..
                },
                SettingValue::Number(n),
            ) => {
                *v = n;
                *unset = false;
            }
            (SettingRowKind::Toggle { value: v }, SettingValue::Toggle(b)) => *v = b,
            (SettingRowKind::Choice { index, .. }, SettingValue::Choice(i)) => *index = Some(i),
            _ => return None,
        }
        Some(ModSelectAction::SetSetting { row, value })
    }

    /// Steps the number at `row` by a step in `direction`, or flips a toggle, or cycles a
    /// choice.
    fn step(
        &mut self,
        row: usize,
        direction: i32,
        layout: &CustomisationLayout,
    ) -> Option<ModSelectAction> {
        match self.rows[row].kind {
            SettingRowKind::Number {
                value,
                min,
                max,
                step,
                ..
            } => {
                let mut slider = Slider::new(min, max, step, value);
                let input = if direction < 0 {
                    SliderInput::Decrease
                } else {
                    SliderInput::Increase
                };
                let rect = layout.row_rect(self.rows(), row);
                match slider.input(input, &layout.slider(&rect))? {
                    SliderAction::Changed(v) => self.changed(row, SettingValue::Number(v)),
                }
            }
            SettingRowKind::Toggle { value } => self.changed(row, SettingValue::Toggle(!value)),
            SettingRowKind::Choice { index, count, .. } => {
                if count == 0 {
                    return None;
                }
                let next = match index {
                    None => 0,
                    Some(i) if direction < 0 => (i + count - 1) % count,
                    Some(i) => (i + 1) % count,
                };
                self.changed(row, SettingValue::Choice(next))
            }
            SettingRowKind::Header => None,
        }
    }

    /// Enter and Space: flips a toggle, advances a choice.
    fn activate(&mut self, row: usize) -> Option<ModSelectAction> {
        match self.rows[row].kind {
            SettingRowKind::Toggle { value } => self.changed(row, SettingValue::Toggle(!value)),
            SettingRowKind::Choice { index, count, .. } if count > 0 => self.changed(
                row,
                SettingValue::Choice(index.map_or(0, |i| (i + 1) % count)),
            ),
            _ => None,
        }
    }

    fn select(&mut self, forward: bool) {
        let from = self.selected;
        let found = if forward {
            (from + 1..self.len).find(|&r| !self.rows[r].is_header())
        } else {
            (0..from).rev().find(|&r| !self.rows[r].is_header())
        };
        if let Some(row) = found {
            self.selected = row;
        }
    }

    /// Applies a key to the open settings: arrows pick a row and change it, Space flips it,
    /// Delete resets it. `None` for keys the settings do not take (the panel handles them),
    /// `Some(action)` for keys they took.
    pub fn key(
        &mut self,
        input: SongSelectInput,
        layout: &CustomisationLayout,
    ) -> Option<Option<ModSelectAction>> {
        use SongSelectInput as I;
        if !self.is_expanded() {
            return None;
        }
        let selected = (self.selected < self.len && !self.rows[self.selected].is_header())
            .then_some(self.selected);
        Some(match input {
            I::Up => {
                self.select(false);
                None
            }
            I::Down => {
                self.select(true);
                None
            }
            I::Left => selected.and_then(|row| self.step(row, -1, layout)),
            I::Right => selected.and_then(|row| self.step(row, 1, layout)),
            I::Space => selected.and_then(|row| self.activate(row)),
            I::ResetSetting => selected.map(|row| ModSelectAction::ResetSetting { row }),
            _ => return None,
        })
    }

    /// Moves the pointer: drags a slider being dragged, hovers a row. Returns the change of a
    /// drag.
    pub fn pointer_move(
        &mut self,
        x: f32,
        y: f32,
        layout: Option<&CustomisationLayout>,
    ) -> Option<ModSelectAction> {
        let Some(layout) = layout else {
            self.hover = None;
            return None;
        };
        if let Some((row, mut slider)) = self.drag {
            let rect = layout.row_rect(self.rows(), row);
            let action = slider.input(SliderInput::PointerMove { x, y }, &layout.slider(&rect));
            self.drag = Some((row, slider));
            return match action {
                Some(SliderAction::Changed(v)) => self.changed(row, SettingValue::Number(v)),
                None => None,
            };
        }
        self.hover = self.row_at(x, y, layout);
        None
    }

    /// A press in the settings' area: starts a slider drag, flips a toggle, advances a
    /// choice. `None` when the press is not on a row.
    pub fn press(
        &mut self,
        x: f32,
        y: f32,
        layout: &CustomisationLayout,
    ) -> Option<ModSelectAction> {
        let row = self.row_at(x, y, layout)?;
        self.selected = row;
        let rect = layout.row_rect(self.rows(), row);
        match self.rows[row].kind {
            SettingRowKind::Number {
                value,
                min,
                max,
                step,
                ..
            } => {
                let mut slider = Slider::new(min, max, step, value);
                let action =
                    slider.input(SliderInput::PointerPress { x, y }, &layout.slider(&rect));
                if slider.is_dragging() {
                    self.drag = Some((row, slider));
                }
                match action {
                    Some(SliderAction::Changed(v)) => self.changed(row, SettingValue::Number(v)),
                    None => None,
                }
            }
            SettingRowKind::Toggle { value } => {
                let mut toggle = Toggle::new(value);
                match toggle.input(ToggleInput::PointerPress { x, y }, &layout.toggle(&rect)) {
                    Some(ToggleAction::Changed(v)) => self.changed(row, SettingValue::Toggle(v)),
                    None => None,
                }
            }
            SettingRowKind::Choice { .. } => self.activate(row),
            SettingRowKind::Header => None,
        }
    }

    /// The button went up: ends a drag.
    pub fn release(&mut self) {
        self.drag = None;
    }
}

#[cfg(test)]
mod tests;
