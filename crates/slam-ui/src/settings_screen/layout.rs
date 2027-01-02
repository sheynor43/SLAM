//! Where everything of the panel is, in window pixels.

use super::*;
use crate::theme::stable_cells;

/// Space between the subtitle and search, and between search and the list.
pub(super) const SEARCH_GAP_CELLS: f32 = 1.5;

/// The width of lazer's settings panel, in its units: one unit is the panel's width over it.
pub(super) const LAZER_PANEL_UNITS: f32 = 460.0;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Settings/SettingsDropdown.cs
/// The most an open dropdown list is high, in lazer units (`DropdownControl`'s `MaxHeight`).
pub(super) const DROPDOWN_MAX_UNITS: f32 = 200.0;

/// The conflict dialog's padding on all four sides and the gap between its parts.
pub(crate) const DIALOG_PAD: f32 = 17.0;

pub(crate) const DIALOG_GAP: f32 = 8.0;

/// The room over and under the text of a binding card, and between its two lines.
pub(crate) const DIALOG_CARD_PAD: f32 = 8.0;

pub(crate) const DIALOG_CARD_GAP: f32 = 4.0;

/// A text line's height over its size.
pub(super) const DIALOG_LINE: f32 = 1.27;

/// Where the screen's parts are: a pure function of the window size and theme, shared by
/// hit testing (update) and drawing.
///
/// The list is on a grid of cells ([`SECTION_HEAD_CELLS`] and the like): an item's `slot` is
/// the cell it starts at, and the scroll is in cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsLayout {
    pub title: Rect,
    /// The line under the title.
    pub subtitle: Rect,
    /// The search box under them; the three stay where they are as the list scrolls.
    pub search_box: Rect,
    /// The strip of section icons, the full height at the left edge.
    pub strip: Rect,
    pub tabs: [Rect; MAX_SECTIONS],
    pub(super) content: Rect,
    /// The width laid out for: the window's, or the panel's.
    pub(super) width: f32,
    /// The window's height, which an open dropdown list stays within.
    pub(super) window_height: f32,
    /// One cell, pixels (a row's height for a layout of a single row).
    pub(super) cell: f32,
    /// A single row laid out label-left, widget-right (the toolbar's popup).
    pub(super) single: bool,
    /// A single row with its name and value on one line and the slider under them (the
    /// screen before play's quick settings, ADR-0246).
    pub(super) stacked: bool,
    pub(super) pin_row: bool,
    pub(super) row_height: f32,
    pub(super) label_width: f32,
    pub(super) theme: Theme,
    /// Pixels per reference unit.
    pub scale: f32,
    /// Cells scrolled off the top of the content area.
    pub(super) scroll: f32,
    /// Laid out as stable's panel ([`Theme::ui_stable`], ADR-0320): the list on stable's
    /// grid ([`crate::theme::stable_cells`]) after `lead` empty cells, under a heading that
    /// scrolls with it.
    pub(super) stable: bool,
    pub(super) lead: u16,
}

/// The share of a stacked row its name's line takes (ADR-0246); the track and the value's
/// chip share the rest.
pub(crate) const STACKED_LINE: f32 = 0.4;

/// Where the control of a stacked row starts, as a share of the row: it reaches up under
/// the name's line, so that a track is nearer its own name than the next row's.
pub(super) const STACKED_CONTROL_TOP: f32 = 0.307;

/// A layout for inputs that do not look at it.
pub(super) fn layout_none() -> SliderLayout {
    SliderLayout::new(Rect::default(), &Theme::default(), 1.0)
}

impl SettingsLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> SettingsLayout {
        if theme.ui_stable {
            return Self::stable(width, height, theme);
        }
        let scale = theme.scale(height);
        let margin = theme.settings_margin * scale;
        let top = margin * 0.75;
        let cell = theme.settings_cell * scale;
        let strip_width = theme.settings_strip_width * scale;
        let side = theme.settings_side * scale;
        // The column (search, cards, headings) stands a little in from the panel's edges, so
        // that the reset pill has its room in the right gutter.
        let side = side + 0.75 * cell;
        let left = strip_width + side;
        let inner = (width - left - side).max(0.0);
        let title = Rect {
            x: left,
            y: top,
            width: inner,
            height: theme.settings_title_size * scale,
        };
        let subtitle = Rect {
            y: title.y + title.height,
            height: theme.settings_subtitle_size * scale * 1.6,
            ..title
        };
        let search_box = Rect {
            y: subtitle.y + subtitle.height + SEARCH_GAP_CELLS * cell,
            height: theme.widget_height * scale,
            ..title
        };
        let tab_size = theme.settings_tab_size * scale;
        let tab_pitch = tab_size + theme.settings_tab_gap * scale;
        let mut tabs = [Rect::default(); MAX_SECTIONS];
        for (i, tab) in tabs.iter_mut().enumerate() {
            *tab = Rect {
                x: (strip_width - tab_size) / 2.0,
                y: search_box.y + i as f32 * tab_pitch,
                width: tab_size,
                height: tab_size,
            };
        }
        let content_top = search_box.y + search_box.height + SEARCH_GAP_CELLS * cell;
        let content = Rect {
            x: left,
            y: content_top,
            width: inner,
            height: (height - content_top - side).max(0.0),
        };
        SettingsLayout {
            title,
            subtitle,
            search_box,
            strip: Rect {
                x: 0.0,
                y: 0.0,
                width: strip_width,
                height,
            },
            tabs,
            content,
            width,
            window_height: height,
            cell,
            single: false,
            stacked: false,
            pin_row: false,
            row_height: FIELD_CELLS as f32 * cell,
            label_width: content.width * theme.settings_label_ratio,
            theme: *theme,
            scale,
            scroll: 0.0,
            stable: false,
            lead: 0,
        }
    }

    /// The panel of stable's interface (ADR-0320), as measured on stable
    /// ([`crate::theme::StableSettings`]): the strip of icons at the left, the heading and
    /// the search centred over the panel, the list's rows on a grid of sixths of a row
    /// ([`stable_cells`]). The list takes the panel's whole height: the heading stands in
    /// the empty cells over its first section ([`Self::lead`]) and scrolls away with it,
    /// the search stays at the top ([`Self::search`]).
    fn stable(width: f32, height: f32, theme: &Theme) -> SettingsLayout {
        let m = theme.settings_stable;
        let k = super::panel::stable_unit(height, theme);
        let cell = m.row_pitch / f32::from(stable_cells::ROW) * k;
        let strip_width = (m.strip * k).min(width);
        // A line of the heading: across the panel beside the strip, as high as its text,
        // about the measured middle.
        let band = |middle: f32, size: f32| Rect {
            x: strip_width,
            y: (middle - size / 2.0) * k,
            width: (width - strip_width).max(0.0),
            height: size * k,
        };
        let mut tabs = [Rect::default(); MAX_SECTIONS];
        for (i, tab) in tabs.iter_mut().enumerate() {
            let middle = (m.first_icon + i as f32 * m.icon_pitch) * k;
            *tab = Rect {
                x: 0.0,
                y: middle - m.icon_pitch * k / 2.0,
                width: strip_width,
                height: m.icon_pitch * k,
            };
        }
        // The first section's title stands where stable's does with the list unscrolled:
        // whole cells over it, and the list itself a part of a cell down.
        let over = if cell > 0.0 {
            (m.first_section * k / cell - f32::from(stable_cells::SECTION_HEAD) / 2.0).max(0.0)
        } else {
            0.0
        };
        let lead = over.floor();
        let top = (over - lead) * cell;
        let left = (m.column * k).min(width);
        let content = Rect {
            x: left,
            y: top,
            width: ((m.right * k).min(width) - left).max(0.0),
            height: (height - top).max(0.0),
        };
        SettingsLayout {
            title: band(m.title_middle, m.title_size),
            subtitle: band(m.subtitle_middle, m.subtitle_size),
            search_box: band(m.search_middle, m.search_glass),
            strip: Rect {
                x: 0.0,
                y: 0.0,
                width: strip_width,
                height,
            },
            tabs,
            content,
            width,
            window_height: height,
            cell,
            single: false,
            stacked: false,
            pin_row: false,
            row_height: f32::from(stable_cells::ROW) * cell,
            label_width: content.width * theme.settings_label_ratio,
            theme: *theme,
            scale: theme.scale(height),
            scroll: 0.0,
            stable: true,
            lead: lead as u16,
        }
    }

    /// Whether this is stable's panel ([`Theme::ui_stable`]).
    pub fn is_stable(&self) -> bool {
        self.stable
    }

    /// The empty cells over the list's first section in stable's panel; none in SLAM's.
    pub fn lead(&self) -> u16 {
        self.lead
    }

    /// How far down the list a section picked in stable's strip lands its title's middle,
    /// in cells; 0 in SLAM's panel.
    pub fn landing_cells(&self) -> f32 {
        if !self.stable || self.cell <= 0.0 {
            return 0.0;
        }
        let k = self.stable_unit();
        (self.theme.settings_stable.section_landing * k - self.content.y) / self.cell
    }

    /// Stable's pixels at 1080 lines in this window, with the interface scale.
    pub fn stable_unit(&self) -> f32 {
        super::panel::stable_unit(self.window_height, &self.theme)
    }

    /// How far stable's heading has scrolled up with the list, pixels.
    pub fn head_scroll(&self) -> f32 {
        (self.scroll * self.cell).max(0.0)
    }

    /// The middle of the line of the item of `cells` cells at `slot`.
    pub fn line_middle(&self, slot: usize, cells: u16) -> f32 {
        self.top(slot) + f32::from(cells) * self.cell / 2.0
    }

    /// Stable's pixels `x` from the panel's left edge, as the panel stands now.
    fn stable_x(&self, x: f32) -> f32 {
        self.strip.x + x * self.stable_unit()
    }

    /// The back button of stable's panel at its bottom left; none in SLAM's.
    pub fn stable_back(&self) -> Rect {
        if !self.stable {
            return Rect::default();
        }
        let m = self.theme.settings_stable;
        let k = self.stable_unit();
        Rect {
            x: self.strip.x,
            y: m.back_top * k,
            width: m.back_width * k,
            height: m.back_height * k,
        }
    }

    /// The title of the section whose header is at `slot` in stable's panel: the header's
    /// cells, from the column's inside to the title's right edge.
    pub fn stable_section(&self, slot: usize) -> Rect {
        let header = self.section_header(slot);
        let left = self.stable_x(self.theme.settings_stable.text_x);
        Rect {
            x: left,
            width: (self.stable_x(self.theme.settings_stable.section_right) - left).max(0.0),
            ..header
        }
    }

    /// The line down the left of a group in stable's panel: from the header whose first row
    /// is at `first` (`head` cells over it) to the bottom of its last row, at `last`.
    pub fn stable_group_line(&self, first: usize, head: u16, last: usize, last_cells: u16) -> Rect {
        let m = self.theme.settings_stable;
        let k = self.stable_unit();
        let header = first.saturating_sub(usize::from(head));
        let top = self.line_middle(header, head) - m.group_line_over * k;
        let bottom = self.top(last) + f32::from(last_cells) * self.cell;
        Rect {
            x: self.stable_x(m.column),
            y: top,
            width: m.group_line * k,
            height: (bottom - top).max(0.0),
        }
    }

    /// The bar left of a changed row of `cells` cells at `slot` in stable's panel: a row's
    /// pitch high about its line, from the column's edge.
    pub fn stable_changed(&self, slot: usize, cells: u16) -> Rect {
        let m = self.theme.settings_stable;
        let k = self.stable_unit();
        let height = (m.row_pitch - 2.0) * k;
        Rect {
            x: self.stable_x(m.column),
            y: self.line_middle(slot, cells) - height / 2.0,
            width: m.changed_width * k,
            height,
        }
    }

    /// The ring of a checkbox at `slot` in stable's panel: its middle and size.
    pub fn stable_ring(&self, slot: usize) -> ([f32; 2], f32) {
        let m = self.theme.settings_stable;
        let middle = self.line_middle(slot, stable_cells::ROW);
        (
            [self.stable_x(m.dot_x), middle],
            m.ring * self.stable_unit(),
        )
    }

    /// Where a stable row's control starts: past its name (`name` cells, [`Grow::inline`],
    /// which counts a part cell whole: half a cell less, as near as the grid knows; a share
    /// of the line when it was not measured) and `gap` stable pixels.
    fn stable_after_name(&self, line: Rect, name: u8, gap: f32) -> f32 {
        let name = if name > 0 {
            (f32::from(name) - 0.5) * self.cell
        } else {
            line.width * self.theme.settings_label_ratio
        };
        line.x + name + gap * self.stable_unit()
    }

    /// The darker strip of a dropdown at `slot` in stable's panel, its name and value on
    /// it: the box that opens the list.
    fn stable_strip(&self, slot: usize) -> Rect {
        let m = self.theme.settings_stable;
        let k = self.stable_unit();
        let left = self.stable_x(m.strip_left);
        Rect {
            x: left,
            y: self.line_middle(slot, stable_cells::ROW) - m.strip_height * k / 2.0,
            width: (self.stable_x(m.strip_right) - left).max(0.0),
            height: m.strip_height * k,
        }
    }

    /// The slider of the row at `slot` in stable's panel: a line from after its name to the
    /// measured end, the ring travelling it; the whole row's height takes a press.
    fn stable_slider(&self, slot: usize, grow: Grow) -> SliderLayout {
        let m = self.theme.settings_stable;
        let k = self.stable_unit();
        let line = self.inner(slot, stable_cells::ROW);
        let start = self.stable_after_name(line, grow.inline, m.slider_gap);
        let end = self.stable_x(m.slider_end).max(start);
        let knob = m.knob * k;
        let middle = self.line_middle(slot, stable_cells::ROW);
        let thickness = m.slider_line * k;
        SliderLayout {
            bounds: Rect {
                x: start,
                width: end - start,
                ..line
            },
            track: Rect {
                x: start + knob / 2.0,
                y: middle - thickness / 2.0,
                width: (end - start - knob).max(0.0),
                height: thickness,
            },
            hit: Rect {
                x: start,
                width: end - start,
                ..line
            },
            value: Rect::default(),
            value_pad: 0.0,
            scale: self.scale,
        }
    }

    /// The width laid out for.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// The width of the rows: the content area's.
    pub fn content_width(&self) -> f32 {
        self.content.width
    }

    /// One cell of the grid, pixels.
    pub fn cell(&self) -> f32 {
        self.cell
    }

    /// The content area, where the list is.
    pub fn content(&self) -> Rect {
        self.content
    }

    /// A layout of one row, `row` big and at its place, for a widget outside the screen
    /// (the toolbar's popup, ADR-0168): slot 0 is `row`, at no scroll, its name left and its
    /// widget right. `window_height` keeps an open dropdown list within the window.
    pub fn single(row: Rect, window_height: f32, theme: &Theme) -> SettingsLayout {
        let scale = theme.scale(window_height);
        SettingsLayout {
            title: Rect::default(),
            subtitle: Rect::default(),
            search_box: Rect::default(),
            strip: Rect::default(),
            tabs: [Rect::default(); MAX_SECTIONS],
            content: row,
            width: row.x + row.width,
            window_height,
            cell: row.height,
            single: true,
            stacked: false,
            pin_row: false,
            row_height: row.height,
            label_width: row.width * theme.settings_label_ratio,
            theme: *theme,
            scale,
            scroll: 0.0,
            stable: false,
            lead: 0,
        }
    }

    /// [`SettingsLayout::single`] for a slider whose name is on the top line, the track
    /// under it and the value's chip at the track's right, as in the settings list
    /// (ADR-0246). Other widgets lay out as in
    /// a single row.
    /// The row draws no name: its owner writes it on the top line (the line's width is
    /// 0 in [`SettingsLayout::label`]).
    pub fn stacked(row: Rect, window_height: f32, theme: &Theme) -> SettingsLayout {
        SettingsLayout {
            stacked: true,
            label_width: 0.0,
            ..Self::single(row, window_height, theme)
        }
    }

    /// The top line of a stacked row: its name.
    fn stacked_line(&self, slot: usize) -> Rect {
        let row = self.row(slot);
        Rect {
            height: row.height * STACKED_LINE,
            ..row
        }
    }

    /// One pinned control or one row of the pins drawer.
    pub(crate) fn pin_row(row: Rect, window_height: f32, theme: &Theme, label: bool) -> Self {
        Self {
            label_width: if label {
                row.width * theme.settings_label_ratio
            } else {
                0.0
            },
            pin_row: true,
            ..Self::single(row, window_height, theme)
        }
    }

    /// The layout with its list scrolled by `cells` (the snapshot's
    /// [`SettingsSnapshot::scroll`]).
    pub fn scrolled(&self, cells: f32) -> SettingsLayout {
        SettingsLayout {
            scroll: cells,
            ..*self
        }
    }

    /// Where the search box is: under the title and subtitle.
    pub fn search(&self) -> Rect {
        if self.stable {
            // Stable's search scrolls up with the list till the top, and stays there.
            let m = self.theme.settings_stable;
            let pinned = (m.search_pinned - m.search_glass / 2.0) * self.stable_unit();
            let y = (self.search_box.y - self.head_scroll()).max(pinned.min(self.search_box.y));
            return Rect {
                y,
                ..self.search_box
            };
        }
        self.search_box
    }

    /// Where the search text shows: after the magnifier, before the results counter and the
    /// clear button, which are always given room. Text longer than this is cut and scrolls.
    pub fn search_text(&self) -> Rect {
        let search = self.search();
        if self.stable {
            // After the magnifier, where stable's centred placeholder starts; the clear
            // button keeps its room at the right end.
            let m = self.theme.settings_stable;
            let left = self.stable_x(m.search_x + m.search_glass + m.search_gap);
            return Rect {
                x: left,
                width: (search.x + search.width - search.height - left).max(0.0),
                ..search
            };
        }
        let pad = self.theme.widget_pad * self.scale;
        let em = search.height * view::SEARCH_ICON;
        let left = search.x + pad + em * view::SEARCH_ICON_INK + view::SEARCH_GAP * self.scale;
        let right =
            search.x + search.width - search.height - view::SEARCH_COUNTER_ROOM * self.scale;
        Rect {
            x: left,
            width: (right - left).max(0.0),
            ..search
        }
    }

    /// The clear button at the right end of the search box (a square the box's height).
    pub fn search_clear(&self) -> Rect {
        let search = self.search();
        let side = search.height;
        Rect {
            x: search.x + search.width - side,
            y: search.y,
            width: side,
            height: side,
        }
    }

    /// The row of key hints under the search box.
    pub fn search_hints(&self) -> Rect {
        let top = self.search_box.y + self.search_box.height;
        // About ten reference pixels clear of the box, as in the mockups.
        Rect {
            y: top + 0.1 * self.cell,
            height: 1.8 * self.cell,
            ..self.search_box
        }
    }

    /// The button of the row at `slot`: the theme's button height, centred in its cells and
    /// as wide as the card's inside.
    pub fn button(&self, slot: usize) -> Rect {
        self.button_g(slot, Grow::default())
    }

    pub fn button_g(&self, slot: usize, grow: Grow) -> Rect {
        if self.stable {
            // Across the column, half a cell low in its row: nearer the row after it, as
            // stable's stand.
            let m = self.theme.settings_stable;
            let k = self.stable_unit();
            let row = self.row_cells(slot, stable_cells::BUTTON);
            let left = self.stable_x(m.text_x);
            let height = m.button_height * k;
            return Rect {
                x: left,
                y: row.y + (row.height + self.cell - height) / 2.0,
                width: (self.stable_x(m.button_right) - left).max(0.0),
                height,
            };
        }
        let extra = u16::from(grow.value);
        let inner = self.inner(slot, BUTTON_CELLS + extra);
        let height = (self.theme.settings_button_height * self.scale
            + f32::from(extra) * self.cell)
            .min(inner.height);
        Rect {
            y: inner.y + (inner.height - height) / 2.0,
            height,
            ..inner
        }
    }

    /// The three buttons of the skin action row at `slot`, across the card's inside.
    pub fn skin_buttons(&self, slot: usize) -> [Rect; 3] {
        self.skin_buttons_g(slot, Grow::default())
    }

    pub fn skin_buttons_g(&self, slot: usize, grow: Grow) -> [Rect; 3] {
        let inner = self.inner(slot, BUTTON_CELLS + u16::from(grow.value));
        let height = (self.theme.settings_button_height * self.scale
            + f32::from(grow.value) * self.cell)
            .min(inner.height);
        let gap = self.card_pad() / 2.0;
        // The Russian rename label is the longest, with delete slightly wider than export.
        const SHARES: [f32; 3] = [1.52, 1.08, 1.05];
        let unit = ((inner.width - 2.0 * gap) / SHARES.iter().sum::<f32>()).max(0.0);
        let mut x = inner.x;
        std::array::from_fn(|i| {
            let width = unit * SHARES[i];
            let rect = Rect {
                x,
                y: inner.y + (inner.height - height) / 2.0,
                width,
                height,
            };
            x += width + gap;
            rect
        })
    }

    /// The line of key hints and the line of error under a dropdown box that is a rename
    /// field, for the row at `slot` grown by `grow`.
    pub fn rename_lines(&self, slot: usize, grow: Grow) -> [Rect; 2] {
        let field = self.widget_g(slot, grow);
        let unit = self.cell;
        std::array::from_fn(|i| Rect {
            y: field.y + field.height + unit * (1.5 + 2.5 * i as f32),
            height: unit * 2.5,
            ..field
        })
    }

    /// The back button of the key bindings page, at the left of its title: a square the
    /// title's height.
    pub fn back_button(&self) -> Rect {
        Rect {
            width: self.title.height,
            ..self.title
        }
    }

    /// The binding plate of the key bindings page's row at `slot`: `column` 1 is the one at
    /// the right end (the alternative's, or the only one), 2 the primary's beside it.
    pub fn plate(&self, slot: usize, column: u8) -> Rect {
        let inner = self.inner(slot, TOGGLE_CELLS);
        let width = PLATE_CELLS as f32 * self.cell;
        let gap = self.theme.widget_pad * self.scale;
        let height = (4.5 * self.cell).min(inner.height);
        let right = inner.x + inner.width - width;
        let x = if column == 2 {
            right - gap - width
        } else {
            right
        };
        Rect {
            x,
            y: inner.y + (inner.height.min(TOGGLE_CELLS as f32 * self.cell) - height) / 2.0,
            width,
            height,
        }
    }

    /// The line under the page's row at `slot` that listens or conflicts.
    pub fn key_hint_line(&self, slot: usize) -> Rect {
        let inner = self.inner(slot, TOGGLE_HINT_CELLS);
        Rect {
            y: inner.y + TOGGLE_CELLS as f32 * self.cell,
            height: 3.0 * self.cell,
            ..inner
        }
    }

    /// The "Unbind there" button at the right end of [`Self::key_hint_line`].
    pub fn unbind_button(&self, slot: usize) -> Rect {
        let line = self.key_hint_line(slot);
        let width = UNBIND_CELLS as f32 * self.cell;
        Rect {
            x: line.x + line.width - width,
            width,
            ..line
        }
    }

    /// The compact link tile of the row at `slot`.
    pub fn tile(&self, slot: usize) -> Rect {
        if self.stable {
            return self.button(slot);
        }
        let inner = self.inner(slot, TILE_CELLS);
        Rect {
            height: (self.theme.link_tile_height * self.scale).min(inner.height),
            ..inner
        }
    }

    /// How many cells fit the content area (fractional).
    pub fn visible_rows(&self) -> f32 {
        if self.cell <= 0.0 {
            return 0.0;
        }
        self.content.height.max(0.0) / self.cell
    }

    /// Whether the row of a standard height at `slot` lies wholly in the content area: a
    /// row partly scrolled out is neither drawn nor pointed at.
    pub fn shows(&self, slot: usize) -> bool {
        self.shows_cells(slot, FIELD_CELLS)
    }

    /// [`SettingsLayout::shows`] for an item of `cells` cells.
    pub fn shows_cells(&self, slot: usize, cells: u16) -> bool {
        let row = self.row_cells(slot, cells);
        row.y >= self.content.y - 0.5
            && row.y + row.height <= self.content.y + self.content.height + 0.5
    }

    /// Whether the item of `cells` cells at `slot` touches the content area at the scroll
    /// laid out: the only ones to lay out and draw (ADR-0133).
    pub fn touches(&self, slot: usize, cells: u16) -> bool {
        let top = slot as f32;
        top + f32::from(cells) > self.scroll && top < self.scroll + self.visible_rows()
    }

    /// The part (0 to 1) of the item of `cells` cells at `slot` inside the content area: an
    /// item partly scrolled out is drawn faded by it, as there is no clipping.
    pub fn fraction(&self, slot: usize, cells: u16) -> f32 {
        let row = self.row_cells(slot, cells);
        let top = row.y.max(self.content.y);
        let bottom = (row.y + row.height).min(self.content.y + self.content.height);
        if row.height <= 0.0 {
            return 0.0;
        }
        ((bottom - top) / row.height).clamp(0.0, 1.0)
    }

    /// Whether the point is in the content area, where the lines are.
    pub fn in_content(&self, x: f32, y: f32) -> bool {
        self.content.contains(x, y)
    }

    /// The layout moved `dx` to the right.
    pub fn shifted(&self, dx: f32) -> SettingsLayout {
        let mut layout = *self;
        layout.title.x += dx;
        layout.subtitle.x += dx;
        layout.search_box.x += dx;
        layout.strip.x += dx;
        layout.content.x += dx;
        for tab in &mut layout.tabs {
            tab.x += dx;
        }
        layout
    }

    /// The strip at the list's left edge, in the gap to the tab strip, where the scrollbar
    /// answers (ADR-0173, ADR-0179).
    pub fn scrollbar_track(&self) -> Rect {
        if self.stable {
            // Stable's panel has no scrollbar: the wheel scrolls it.
            return Rect::default();
        }
        let width =
            (self.theme.scrollbar_active_width + 2.0 * self.theme.scrollbar_margin) * self.scale;
        Rect {
            x: self.content.x - width,
            y: self.content.y,
            width,
            height: self.content.height,
        }
    }

    /// The layout with everything in the list `dy` pixels lower (a group rising into place as
    /// the panel opens): the scroll is the same, the rows are drawn offset.
    pub fn lifted(&self, dy: f32) -> SettingsLayout {
        if self.cell <= 0.0 {
            return *self;
        }
        SettingsLayout {
            scroll: self.scroll - dy / self.cell,
            ..*self
        }
    }

    /// The layout of the settings under an open sound: clear of the accent line at their left
    /// and of the plate's end at their right.
    pub(crate) fn nested(&self) -> SettingsLayout {
        let (left, right) = (self.card_pad(), self.card_pad() / 2.0);
        SettingsLayout {
            content: Rect {
                x: self.content.x + left,
                width: (self.content.width - left - right).max(0.0),
                ..self.content
            },
            ..*self
        }
    }

    /// The top of the item at `slot`, pixels.
    pub(super) fn top(&self, slot: usize) -> f32 {
        self.content.y + (slot as f32 - self.scroll) * self.cell
    }

    /// The whole row of a standard height at position `slot` of the list, as wide as the
    /// content (the card).
    pub fn row(&self, slot: usize) -> Rect {
        Rect {
            x: self.content.x,
            y: self.top(slot),
            width: self.content.width,
            height: self.row_height,
        }
    }

    /// The whole row of `cells` cells at `slot`.
    pub fn row_cells(&self, slot: usize, cells: u16) -> Rect {
        if self.single {
            return self.row(slot);
        }
        Rect {
            height: f32::from(cells) * self.cell,
            ..self.row(slot)
        }
    }

    /// The card's inner padding, pixels.
    pub fn card_pad(&self) -> f32 {
        if self.stable {
            // From the column's edge to where its texts start, on both sides.
            let m = self.theme.settings_stable;
            return (m.text_x - m.column) * self.stable_unit();
        }
        self.theme.settings_card_pad * self.scale
    }

    /// The row of `cells` cells at `slot` without the card's padding at its sides.
    pub fn inner(&self, slot: usize, cells: u16) -> Rect {
        let row = self.row_cells(slot, cells);
        if self.single {
            return row;
        }
        let pad = self.card_pad();
        Rect {
            x: row.x + pad,
            width: (row.width - 2.0 * pad).max(0.0),
            ..row
        }
    }

    /// Where the card of the group whose first row is at `first` and last row (`last_cells`
    /// cells high) at `last` is.
    pub fn card(&self, first: usize, last: usize, last_cells: u16) -> Rect {
        self.card_with(first, GROUP_HEAD_CELLS, last, last_cells)
    }

    /// [`Self::card`] for a group whose title takes `head` cells above its first row.
    pub fn card_with(&self, first: usize, head: u16, last: usize, last_cells: u16) -> Rect {
        let top = self.top(first.saturating_sub(usize::from(head)));
        let bottom =
            self.top(last) + (f32::from(last_cells) + f32::from(CARD_TAIL_CELLS)) * self.cell;
        Rect {
            x: self.content.x,
            y: top,
            width: self.content.width,
            height: (bottom - top).max(0.0),
        }
    }

    /// The title line of the group whose first row is at `first`.
    pub fn group_title(&self, first: usize) -> Rect {
        if self.stable {
            // The header's line, over the group's first row.
            let head = stable_cells::GROUP_HEAD;
            return self.inner(first.saturating_sub(usize::from(head)), head);
        }
        let pad = self.card_pad();
        Rect {
            x: self.content.x + pad,
            // The room over the title is about that between it and the first row's text.
            y: self.top(first.saturating_sub(usize::from(GROUP_HEAD_CELLS))) + 1.5 * self.cell,
            width: (self.content.width - 2.0 * pad).max(0.0),
            height: 2.0 * self.cell,
        }
    }

    /// The header of the section whose header is at `slot`: the whole line.
    pub fn section_header(&self, slot: usize) -> Rect {
        let cells = if self.stable {
            stable_cells::SECTION_HEAD
        } else {
            SECTION_HEAD_CELLS
        };
        Rect {
            height: f32::from(cells) * self.cell,
            ..self.row(slot)
        }
    }

    /// Where the name of the row at `slot` is: above its control in a list, left of it in a
    /// single row.
    pub fn label(&self, slot: usize) -> Rect {
        self.label_g(slot, Grow::default())
    }

    /// [`SettingsLayout::label`] of a row that grew by `grow`.
    pub fn label_g(&self, slot: usize, grow: Grow) -> Rect {
        if self.stacked {
            return Rect {
                width: 0.0,
                ..self.stacked_line(slot)
            };
        }
        if self.single {
            return Rect {
                width: self.label_width,
                ..self.row(slot)
            };
        }
        if self.stable {
            // The name on its row's line; a checkbox's after its ring (the view's choice).
            return self.inner(slot, stable_cells::ROW);
        }
        let inner = self.inner(slot, FIELD_CELLS);
        if grow.tight {
            return Rect {
                // The name is nearer its own track (3.25 cells) than the track above it.
                y: inner.y + 0.75 * self.cell,
                height: (2.5 + f32::from(grow.label)) * self.cell,
                ..inner
            };
        }
        // What is seen of the row, the name's capitals to the widget's bottom, has the same
        // room above and below.
        Rect {
            y: inner.y + 0.75 * self.cell,
            height: (3.0 + f32::from(grow.label)) * self.cell,
            ..inner
        }
    }

    /// The room the reset button takes off the width of the name of a row, counted from the
    /// row's left edge to the right of where the name may reach: the button, and a gap
    /// before it (`toggle`: the row has a toggle, which the name's room already leaves).
    pub fn reset_reserve(&self, _toggle: bool) -> f32 {
        // The reset pill stands outside the card: the name keeps the whole line.
        0.0
    }

    /// The reset pill of the row at `slot` of `cells` cells: as high as the row's band, flush
    /// against the card's right edge, in the panel's gutter at its right (the width the
    /// gutter has, at most 20 reference pixels).
    pub fn reset_pill(&self, slot: usize, cells: u16) -> Rect {
        let row = self.row_cells(slot, cells);
        Rect {
            x: row.x + row.width,
            width: self.reset_pill_width(),
            ..row
        }
    }

    /// The width of the reset pill: the panel's right gutter.
    pub fn reset_pill_width(&self) -> f32 {
        if self.stable {
            // Stable has no reset button: a changed row shows its bar alone.
            return 0.0;
        }
        (self.width - (self.content.x + self.content.width)).clamp(0.0, 2.5 * self.cell)
    }

    /// Where the widget of the row at `slot` is: below its name in a list (the whole width
    /// of the card's inside), right of it in a single row.
    pub fn widget(&self, slot: usize) -> Rect {
        self.widget_g(slot, Grow::default())
    }

    /// [`SettingsLayout::widget`] of a row that grew by `grow`: below its taller name, and
    /// taller itself when its value wraps.
    pub fn widget_g(&self, slot: usize, grow: Grow) -> Rect {
        if self.stacked {
            let row = self.row(slot);
            let line = self.stacked_line(slot);
            return Rect {
                y: row.y + row.height * STACKED_CONTROL_TOP,
                height: (row.height - line.height).max(0.0),
                ..row
            };
        }
        if self.single {
            let row = self.row(slot);
            let gap = if self.label_width > 0.0 {
                self.theme.widget_pad * self.scale
            } else {
                0.0
            };
            return Rect {
                x: row.x + self.label_width + gap,
                width: (row.width - self.label_width - gap).max(0.0),
                ..row
            };
        }
        if self.stable {
            // After the name, as high as a dropdown's strip, about the line's middle.
            let m = self.theme.settings_stable;
            let k = self.stable_unit();
            let line = self.inner(slot, stable_cells::ROW);
            let left = self.stable_after_name(line, grow.inline, m.value_gap);
            let right = self.stable_x(m.strip_right);
            let height = m.strip_height * k;
            return Rect {
                x: left.min(right),
                y: self.line_middle(slot, stable_cells::ROW) - height / 2.0,
                width: (right - left).max(0.0),
                height,
            };
        }
        let inner = self.inner(slot, FIELD_CELLS);
        if grow.tight {
            // A slider: the track's box is as high as the value's chip needs, close under
            // the name.
            return Rect {
                y: inner.y + (3.25 + f32::from(grow.label)) * self.cell,
                height: 4.0 * self.cell,
                ..inner
            };
        }
        let height = (self.theme.widget_height * self.scale).min(5.0 * self.cell)
            + f32::from(grow.value) * self.cell;
        Rect {
            y: inner.y + (4.5 + f32::from(grow.label)) * self.cell,
            height,
            ..inner
        }
    }

    /// The tab among the first `count` that contains the point.
    pub fn tab_at(&self, count: usize, x: f32, y: f32) -> Option<usize> {
        self.tabs
            .iter()
            .take(count)
            .position(|tab| tab.contains(x, y))
    }

    /// The confirmation fits inside the panel even in a small window. Its reference
    /// height includes the two binding labels and the two full-width actions.
    pub fn dialog_scale(&self) -> f32 {
        self.scale
            .min(self.window_height / 400.0)
            .min(self.width / 360.0)
    }

    /// The confirmation is centred over the settings panel, with its own inset.
    pub fn dialog(&self) -> Rect {
        let scale = self.dialog_scale();
        let width = (400.0 * scale).min((self.width - 24.0 * scale).max(0.0));
        let rows: f32 = self.dialog_heights().iter().sum();
        let height = (rows + 5.0 * DIALOG_GAP + 2.0 * DIALOG_PAD) * scale;
        Rect {
            x: (self.width - width) / 2.0,
            y: (self.window_height - height) / 2.0,
            width,
            height,
        }
    }

    /// The heights of the dialog's parts, in its reference units. The two binding cards
    /// are as high as a caption line and a name line with their padding; a name that
    /// wraps grows the dialog upwards (the view's doing), so the buttons stay put.
    fn dialog_heights(&self) -> [f32; 6] {
        let lines = (self.theme.note_size + self.theme.caption_size) * DIALOG_LINE;
        let card = 2.0 * DIALOG_CARD_PAD + lines + DIALOG_CARD_GAP;
        [36.0, 40.0, card, card, 38.0, 38.0]
    }

    /// Title, key, current binding, new binding, keep and apply, top to bottom.
    pub fn dialog_row(&self, i: usize) -> Rect {
        let scale = self.dialog_scale();
        let frame = self.dialog();
        let heights = self.dialog_heights();
        let i = i.min(heights.len() - 1);
        let y = heights[..i].iter().sum::<f32>() + i as f32 * DIALOG_GAP;
        Rect {
            x: frame.x + DIALOG_PAD * scale,
            y: frame.y + (DIALOG_PAD + y) * scale,
            width: (frame.width - 2.0 * DIALOG_PAD * scale).max(0.0),
            height: heights[i] * scale,
        }
    }

    /// The two answers occupy separate full-width rows.
    pub fn conflict_buttons(&self) -> [Rect; 2] {
        [self.dialog_row(4), self.dialog_row(5)]
    }

    pub(super) fn toggle(&self, slot: usize) -> ToggleLayout {
        // The whole row switches, not only the track.
        ToggleLayout::new(self.inner(slot, TOGGLE_CELLS), &self.theme, self.scale)
    }

    #[cfg(test)]
    pub(super) fn slider_for_test(&self, slot: usize, grow: Grow) -> SliderLayout {
        self.slider(slot, grow)
    }

    /// Slider geometry shared by drawing, hit-testing and pointer-to-value mapping.
    pub fn slider(&self, slot: usize, grow: Grow) -> SliderLayout {
        if self.stable {
            return self.stable_slider(slot, grow);
        }
        if self.stacked {
            // As in the settings list: the track under the name, the value's chip to its
            // right.
            let value_width = self.theme.widget_value_width * self.scale;
            return SliderLayout::with_value_width(
                self.widget_g(slot, grow),
                &self.theme,
                self.scale,
                value_width,
            );
        }
        let value_width =
            self.theme.widget_value_width * self.scale + f32::from(grow.value_width) * self.cell;
        SliderLayout::with_value_width(
            self.widget_g(slot, grow),
            &self.theme,
            self.scale,
            value_width,
        )
    }

    /// In the panel the list always opens below the box, whatever room there is: the panel
    /// scrolls to show it (see [`SettingsScreen`]).
    pub(super) fn dropdown(&self, slot: usize, count: usize, grow: Grow) -> DropdownLayout {
        if self.stable {
            // The whole strip opens the list, which drops under it.
            return DropdownLayout::new(self.stable_strip(slot), count, self.scale)
                .below(self.window_height)
                .capped(self.dropdown_max_height());
        }
        let list = DropdownLayout::new(self.widget_g(slot, grow), count, self.scale);
        // A pinned list and a single row show the names alone.
        if grow.notes[0] != 0 && !self.pin_row && !self.single {
            list.below(self.window_height).noted(grow.notes)
        } else if self.pin_row {
            list.within(self.window_height)
                .compact_list(self.row(slot).width)
        } else if self.single {
            list.within(self.window_height)
        } else {
            list.below(self.window_height)
                .capped(self.dropdown_max_height())
        }
    }

    /// How many pixels a lazer unit is in the panel: the panel is as wide as lazer's, 460.
    pub fn lazer_unit(&self) -> f32 {
        self.theme.settings_panel_width * self.scale / LAZER_PANEL_UNITS
    }

    /// The most a dropdown's open list takes in the panel: lazer's `MaxHeight` of 200 units
    /// (`SettingsDropdown.cs`), at the panel's scale. The searchable popup's field and key
    /// hints come on top of it.
    pub fn dropdown_max_height(&self) -> f32 {
        DROPDOWN_MAX_UNITS * self.lazer_unit()
    }

    /// The height of the searchable popup's field and the base of its rows: a single line's
    /// box, as the settings search box, whatever the height of a box that wraps its value.
    pub fn picker_unit(&self) -> f32 {
        self.widget_g(0, Grow::default()).height
    }

    /// How many options the searchable popup shows at once under a box `box_height` high:
    /// its rows are [`picker_item_height`] high, and fit [`SettingsLayout::dropdown_max_height`].
    pub fn picker_rows(&self) -> usize {
        let item = crate::widgets::picker_item_height(self.picker_unit());
        if item <= 0.0 {
            return 1;
        }
        ((self.dropdown_max_height() / item).floor() as usize).clamp(1, PICKER_ROWS)
    }

    pub(super) fn segmented(&self, slot: usize, count: usize, grow: Grow) -> SegmentedLayout {
        SegmentedLayout::new(self.widget_g(slot, grow), count, &self.theme, self.scale)
    }

    /// [`Self::segmented_at_g`] of a control without a name above it: at the row's top.
    pub fn segmented_bare(&self, slot: usize, count: usize) -> SegmentedLayout {
        let inner = self.inner(slot, SEGMENT_BARE_CELLS);
        let height = (self.theme.widget_height * self.scale).min(5.0 * self.cell);
        let bounds = Rect {
            y: inner.y + 0.5 * self.cell,
            height,
            ..inner
        };
        SegmentedLayout::new(bounds, count, &self.theme, self.scale)
    }

    /// Where the dropdown of the row at `slot` and its open list are.
    pub fn dropdown_at(&self, slot: usize, count: usize) -> DropdownLayout {
        self.dropdown(slot, count, Grow::default())
    }

    /// [`SettingsLayout::dropdown_at`] of a row that grew by `grow`.
    pub fn dropdown_at_g(&self, slot: usize, count: usize, grow: Grow) -> DropdownLayout {
        self.dropdown(slot, count, grow)
    }

    /// Where the segmented control of the row at `slot` with `count` options is.
    pub fn segmented_at(&self, slot: usize, count: usize) -> SegmentedLayout {
        self.segmented(slot, count, Grow::default())
    }

    /// [`SettingsLayout::segmented_at`] of a row that grew by `grow`.
    pub fn segmented_at_g(&self, slot: usize, count: usize, grow: Grow) -> SegmentedLayout {
        self.segmented(slot, count, grow)
    }

    /// Whether the open list of the dropdown at `open` with `count` options covers the row
    /// of `cells` cells at `slot`. The list opens below its row.
    pub fn covered_by_list(&self, open: usize, count: usize, slot: usize, cells: u16) -> bool {
        let list = self.dropdown(open, count, Grow::default()).list();
        let row = self.row_cells(slot, cells);
        slot != open && row.y < list.y + list.height && list.y < row.y + row.height
    }
}
