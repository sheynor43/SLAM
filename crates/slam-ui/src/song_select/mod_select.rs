//! The mod select panel of the song select in the slam style (ADR-0242, ADR-0210): a title
//! row with the mod search and what the mods do to the beatmap, a column of presets, columns
//! of mod tiles by type (ADR-0152) and a bottom row with "deselect all" and "random mods".
//!
//! The panel knows acronyms, flags and what the application tells it of each tile; the
//! application owns the mod set, decides what a toggle does (incompatible mods drop out) and
//! writes the result back with [`ModSelect::set_active`], as lazer's overlay does with an
//! external selection.

use std::sync::Arc;

use super::search_edit::{FieldState, Measured, clip_of};
use super::{SearchQuery, SongSelectInput};
use crate::menu::Rect;
use crate::theme::{ModMock, Theme};
use crate::widgets::{EditKey, Move, Selection};

mod settings;

pub use settings::{
    Customisation, CustomisationLayout, CustomisationSnapshot, CustomisationState, MAX_CHOICES,
    MAX_SETTING_ROWS, SettingRow, SettingRowKind, SettingValue, settings_height,
};

/// Columns of mods, lazer's: difficulty reduction, difficulty increase, automation,
/// conversion, fun (ADR-0152). A column without mods is not shown.
pub const MAX_COLUMNS: usize = 5;
/// Most tiles of a column; the flags of a column are a `u16`.
pub const MAX_COLUMN_MODS: usize = 16;
/// The first columns have keyboard hotkeys, as in lazer; conversion and fun do not.
pub const HOTKEY_COLUMNS: usize = 3;
/// Most presets the presets column holds (ADR-0242).
pub const MAX_PRESETS: usize = 12;
/// The index of the presets column among the scrolled columns (after the mod columns).
pub const PRESETS_COLUMN: usize = MAX_COLUMNS;

/// The acronyms of each column, in display order.
pub type ModColumns = [&'static [&'static str]; MAX_COLUMNS];

/// A flag per tile: bit `i` of column `c` for the tile `i` of that column.
pub type TileFlags = [u16; MAX_COLUMNS];

/// What the panel asks the application to do; the application then reports the new state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModSelectAction {
    /// The tile `index` of `column` was toggled.
    Toggle {
        column: usize,
        index: usize,
    },
    DeselectAll,
    /// The settings of the tile `index` of `column` are asked for (its gear, a right click,
    /// Tab): the application selects the mod if it is not, gives its rows
    /// ([`ModSelect::set_setting_rows`]) and opens them ([`ModSelect::open_settings`]).
    Settings {
        column: usize,
        index: usize,
    },
    /// The open settings changed the row `row` they were given.
    SetSetting {
        row: usize,
        value: SettingValue,
    },
    /// The open settings reset the row `row` to its default.
    ResetSetting {
        row: usize,
    },
    /// The preset at this position was clicked: select its mods.
    ApplyPreset(usize),
    /// The preset at this position is to go: its menu's Delete was held.
    RemovePreset(usize),
    /// The save form's Save or Enter: keep the selection as a preset, or change the preset
    /// the form edits ([`SaveForm::editing`]).
    SavePreset,
    /// The preset's menu: open the form on it (the song select fills its name in).
    EditPreset(usize),
    /// The preset's menu: drop its skin.
    RemovePresetSkin(usize),
    /// The preset's menu: give it the selected mods.
    UpdatePreset(usize),
    /// "Random mods" was clicked (ADR-0242): the application picks a set among the tiles
    /// [`ModSelect::visible`] shows.
    RandomMods,
}

/// What the panel measures of its texts, which only the side with fonts can: both the
/// application and the view measure them alike ([`measure`](super::measure_mod_select)), so
/// that hit testing and drawing agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileMeasure {
    /// Width of the title, which the search box follows.
    pub title: f32,
    /// Widths of the bottom row's buttons: "deselect all" (with its key) and "random mods".
    pub buttons: [f32; 2],
}

impl Default for TileMeasure {
    fn default() -> TileMeasure {
        TileMeasure {
            title: 0.0,
            buttons: [0.0; 2],
        }
    }
}

/// What a mod's tile says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModTexts {
    pub name: String,
    /// The tooltip's: what the mod does.
    pub description: String,
    /// The same in a few words, under the name.
    pub short: String,
}

/// What changes where the tiles stand: which show (the search), which carry the
/// incompatibility line, the open settings, the columns' scroll and the presets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flow {
    pub visible: TileFlags,
    pub blocked: TileFlags,
    /// The tile the settings hang under, and their height in [`ModMock`] units.
    pub settings: Option<(usize, usize, f32)>,
    /// The settings still closing under another tile, and their height; only the drawn
    /// flow has them.
    pub closing: Option<(usize, usize, f32)>,
    /// Pixels each column is scrolled by: the mod columns, then the presets
    /// ([`PRESETS_COLUMN`]).
    pub scroll: [f32; MAX_COLUMNS + 1],
    pub presets: usize,
    /// The presets that keep a skin: they have a second line (ADR-0242).
    pub preset_skins: u16,
    /// The form that keeps the current mods as a preset is open in place of the "save"
    /// row.
    pub save_form: bool,
}

impl Default for Flow {
    fn default() -> Flow {
        Flow {
            visible: [u16::MAX; MAX_COLUMNS],
            blocked: [0; MAX_COLUMNS],
            settings: None,
            closing: None,
            scroll: [0.0; MAX_COLUMNS + 1],
            presets: 0,
            preset_skins: 0,
            save_form: false,
        }
    }
}

impl Flow {
    /// The height, in [`ModMock`] units, of the settings open or closing under a tile.
    fn under(&self, column: usize, index: usize) -> f32 {
        [self.settings, self.closing]
            .into_iter()
            .flatten()
            .filter(|&(c, i, _)| (c, i) == (column, index))
            .map(|(_, _, height)| height)
            .sum()
    }
}

/// The narrowest a column of two tiles is drawn, as a part of its widest.
const WIDE_LEAST: f32 = 0.85;

/// Where the panel's parts are: a function of the window size, the theme, which columns have
/// mods ([`ModSelectLayout::place`]) and the texts' measures ([`ModSelectLayout::fit`]),
/// shared by hit testing (update) and drawing. Tiles depend on the [`Flow`] too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModSelectLayout {
    pub scale: f32,
    /// The panel's area: from its top to the window's bottom.
    pub panel: Rect,
    /// The title, the search box and the room right of them for the effect chips.
    pub title: Rect,
    pub search: Rect,
    pub effect: Rect,
    /// The bottom row's buttons and the key hints at its right.
    pub deselect: Rect,
    pub random: Rect,
    pub hint: Rect,
    /// The presets column's plate, header to the bottom of the room the columns have.
    pub presets: Rect,
    /// The mod columns' left edges, widths and tiles side by side, which show; and the
    /// width of a column of one tile.
    column_x: [f32; MAX_COLUMNS],
    widths: [f32; MAX_COLUMNS],
    cells: [usize; MAX_COLUMNS],
    pub column_width: f32,
    shown: [bool; MAX_COLUMNS],
    counts: [usize; MAX_COLUMNS],
    /// Top of the columns and the lowest their plates reach.
    columns_top: f32,
    columns_bottom: f32,
    width: f32,
    margin: f32,
    pub measure: TileMeasure,
    pub mock: ModMock,
}

impl ModSelectLayout {
    /// The layout with every column shown; [`ModSelectLayout::place`] hides the empty ones.
    pub fn new(width: f32, height: f32, theme: &Theme) -> ModSelectLayout {
        let m = theme.mod_mock;
        // As large as the window is wide enough for: the columns stand side by side.
        let full = theme.scale(height);
        let fit = (width / (ModMock::FULL_WIDTH * full)).clamp(ModMock::LEAST_FIT, 1.0);
        // The names keep whole at a large menu scale (ADR-0275).
        let usual = height / theme.reference_height;
        let most = (width / ModMock::FULL_WIDTH).max(usual * ModMock::LEAST_FIT);
        let scale = (full * fit).min(most);
        let margin = m.margin * scale;
        // Under the toolbar (ADR-0168), with the song's header seen above.
        let top = (m.top * scale).max((theme.toolbar_extent() + m.title_top) * full);
        let panel = Rect {
            x: 0.0,
            y: top,
            width,
            height: (height - top).max(0.0),
        };
        let bar_height = m.bar_height * scale;
        let bar_y = height - m.bottom * scale - bar_height;
        let columns_top = top + m.columns_top * scale;
        let mut layout = ModSelectLayout {
            scale,
            panel,
            title: Rect {
                x: margin,
                y: top + m.title_top * scale,
                width: 0.0,
                height: m.title_height * scale,
            },
            search: Rect::default(),
            effect: Rect::default(),
            deselect: Rect {
                x: margin,
                y: bar_y,
                width: 0.0,
                height: bar_height,
            },
            random: Rect {
                y: bar_y,
                height: bar_height,
                ..Rect::default()
            },
            hint: Rect {
                x: margin,
                y: bar_y,
                width: width - 2.0 * margin,
                height: bar_height,
            },
            presets: Rect::default(),
            column_x: [0.0; MAX_COLUMNS],
            widths: [0.0; MAX_COLUMNS],
            cells: [1; MAX_COLUMNS],
            column_width: 0.0,
            shown: [true; MAX_COLUMNS],
            counts: [1; MAX_COLUMNS],
            columns_top,
            // The columns stop above the bottom row, as far from it as the row from the
            // window's edge.
            columns_bottom: (bar_y - m.bottom * scale).max(columns_top),
            width,
            margin,
            measure: TileMeasure::default(),
            mock: m,
        };
        layout.fit(&TileMeasure::default());
        layout.place([1; MAX_COLUMNS]);
        layout
    }

    /// Takes the measures of the texts: the search box follows the title, the buttons are as
    /// wide as their texts.
    pub fn fit(&mut self, measure: &TileMeasure) {
        let s = self.scale;
        let m = self.mock;
        self.measure = *measure;
        self.title.width = measure.title;
        let search_height = m.search_height * s;
        self.search = Rect {
            x: 0.0,
            y: self.title.y + (self.title.height - search_height) / 2.0,
            width: m.search_width * s,
            height: search_height,
        };
        let button = |text: f32| text + 2.0 * m.bar_pad * s;
        self.deselect.width = button(measure.buttons[0]);
        self.random = Rect {
            width: button(measure.buttons[1]),
            ..self.deselect
        };
        self.align();
    }

    /// Shows the columns with tiles (`counts` per column) right of the presets, the group
    /// centred. A column of many mods is two tiles wide while the window has the room for
    /// it (a little narrower than at its widest at least); else every column is one tile
    /// wide and as wide as the window lets it. Does not allocate.
    pub fn place(&mut self, counts: [usize; MAX_COLUMNS]) {
        let s = self.scale;
        let m = self.mock;
        self.counts = counts.map(|c| c.min(MAX_COLUMN_MODS));
        let shown = counts.iter().filter(|&&n| n > 0).count();
        let gap = m.column_gap * s;
        let preset_width = m.preset_width * s;
        let room = (self.width - 2.0 * self.margin - preset_width - gap * shown as f32).max(0.0);
        let wide = |count: usize| count > ModMock::WIDE_ABOVE;
        let wanted: f32 = counts
            .iter()
            .filter(|&&n| n > 0)
            .map(|&n| if wide(n) { m.column_wide } else { m.column_max } * s)
            .sum();
        let squeeze = if wanted > 0.0 { room / wanted } else { 1.0 };
        let two = squeeze >= WIDE_LEAST;
        self.column_width = if two {
            m.column_max * s * squeeze.min(1.0)
        } else if shown == 0 {
            m.column_max * s
        } else {
            (room / shown as f32).min(m.column_max * s)
        };
        for (column, &count) in counts.iter().enumerate() {
            self.shown[column] = count > 0;
            self.cells[column] = if two && wide(count) { 2 } else { 1 };
            self.widths[column] = if self.cells[column] == 2 {
                m.column_wide * s * squeeze.min(1.0)
            } else {
                self.column_width
            };
        }
        let total = preset_width
            + (0..MAX_COLUMNS)
                .filter(|&c| self.shown[c])
                .map(|c| self.widths[c] + gap)
                .sum::<f32>();
        let left = ((self.width - total) / 2.0).max(self.margin.min(self.width - total));
        self.presets = Rect {
            x: left,
            y: self.columns_top,
            width: preset_width,
            height: self.columns_bottom - self.columns_top,
        };
        let mut x = left + preset_width + gap;
        for column in 0..MAX_COLUMNS {
            if !self.shown[column] {
                self.column_x[column] = 0.0;
                continue;
            }
            self.column_x[column] = x;
            x += self.widths[column] + gap;
        }
        self.align();
    }

    /// Puts the title row and the bottom row over and under the columns' edges.
    fn align(&mut self) {
        let s = self.scale;
        let m = self.mock;
        let left = self.presets.x.max(self.margin.min(self.presets.x));
        let right = (0..MAX_COLUMNS)
            .filter(|&c| self.shown[c])
            .map(|c| self.column_x[c] + self.widths[c])
            .fold(0.0_f32, f32::max)
            .max(self.width - left);
        let left = if self.presets.width > 0.0 {
            left
        } else {
            self.margin
        };
        self.title.x = left;
        self.search.x = left + self.title.width + m.title_gap * s;
        let effect_x = self.search.x + self.search.width + m.title_gap * s;
        self.effect = Rect {
            x: effect_x,
            y: self.title.y,
            width: (right - effect_x).max(0.0),
            height: self.title.height,
        };
        self.deselect.x = left;
        self.random.x = left + self.deselect.width + m.bar_gap * s;
        self.hint.x = left;
        self.hint.width = (right - left).max(0.0);
    }

    /// How far below its highest place the panel's top stands: it is as high as its
    /// content, all the mods (searched or not), the open settings and the presets.
    pub fn lift(&self, flow: &Flow) -> f32 {
        let all = Flow {
            visible: [u16::MAX; MAX_COLUMNS],
            ..*flow
        };
        let content = (0..MAX_COLUMNS)
            .filter(|&c| self.is_shown(c))
            .chain([PRESETS_COLUMN])
            .map(|c| self.content_height(c, &all))
            .fold(0.0_f32, f32::max);
        let needed = self.px(self.mock.column_header) + content;
        (self.columns_bottom - self.columns_top - needed).max(0.0)
    }

    /// The layout with the panel's top `dy` lower: the title row and the columns move, the
    /// bottom row stays.
    pub fn lifted(&self, dy: f32) -> ModSelectLayout {
        let down = |r: Rect| Rect { y: r.y + dy, ..r };
        ModSelectLayout {
            panel: Rect {
                y: self.panel.y + dy,
                height: (self.panel.height - dy).max(0.0),
                ..self.panel
            },
            title: down(self.title),
            search: down(self.search),
            effect: down(self.effect),
            presets: Rect {
                y: self.presets.y + dy,
                height: (self.presets.height - dy).max(0.0),
                ..self.presets
            },
            columns_top: self.columns_top + dy,
            ..*self
        }
    }

    /// The layout as `flow` has it: what hit testing and drawing place things by.
    pub fn arranged(&self, flow: &Flow) -> ModSelectLayout {
        self.lifted(self.lift(flow))
    }

    /// How many tiles stand side by side in `column`.
    pub fn cells(&self, column: usize) -> usize {
        self.cells.get(column).copied().unwrap_or(1)
    }

    /// Whether `column` is shown.
    pub fn is_shown(&self, column: usize) -> bool {
        self.shown.get(column).copied().unwrap_or(false)
    }

    /// The tiles of `column` the layout was placed for.
    pub fn count(&self, column: usize) -> usize {
        self.counts.get(column).copied().unwrap_or(0)
    }

    fn px(&self, units: f32) -> f32 {
        units * self.scale
    }

    /// The most room a column's plate takes: from the columns' top to their bottom.
    pub fn column_room(&self, column: usize) -> Rect {
        if column == PRESETS_COLUMN {
            return self.presets;
        }
        Rect {
            x: self.column_x[column.min(MAX_COLUMNS - 1)],
            y: self.columns_top,
            width: self.widths[column.min(MAX_COLUMNS - 1)],
            height: self.columns_bottom - self.columns_top,
        }
    }

    /// The column's header: the colour bar and the title.
    pub fn column_header(&self, column: usize) -> Rect {
        Rect {
            height: self.px(self.mock.column_header),
            ..self.column_room(column)
        }
    }

    /// Where the column's tiles scroll: under its header, above its bottom padding.
    /// The window the search text shows in, inside the search box.
    pub fn search_text(&self) -> Rect {
        let area = self.search;
        let pad = self.mock.bar_pad * self.scale * 0.9;
        let lead = pad + area.height * SEARCH_ICON + pad * 0.7;
        Rect {
            x: area.x + lead,
            y: area.y,
            width: (area.width - lead - pad).max(0.0),
            height: area.height,
        }
    }

    pub fn column_clip(&self, column: usize) -> Rect {
        let room = self.column_room(column);
        let top = self.px(self.mock.column_header);
        Rect {
            y: room.y + top,
            height: (room.height - top).max(0.0),
            ..room
        }
    }

    /// A tile's height: one line.
    pub fn tile_height(&self) -> f32 {
        self.px(self.mock.tile_height)
    }

    /// The tiles the flow shows in `column`, in order.
    fn visible_tiles<'a>(&'a self, column: usize, flow: &'a Flow) -> impl Iterator<Item = usize> {
        (0..self.count(column)).filter(move |&i| flow.visible[column] >> i & 1 != 0)
    }

    /// Where each row of the column's tiles starts below the first and how tall it is with
    /// the settings under one of its tiles: `(row, top, height)` in order.
    fn rows_of<'a>(
        &'a self,
        column: usize,
        flow: &'a Flow,
    ) -> impl Iterator<Item = (usize, f32, f32)> {
        let cells = self.cells(column);
        let mut tiles = self.visible_tiles(column, flow).peekable();
        let mut top = 0.0;
        let mut row = 0;
        std::iter::from_fn(move || {
            tiles.peek()?;
            let under = tiles
                .by_ref()
                .take(cells)
                .map(|i| flow.under(column, i))
                .fold(0.0_f32, f32::max);
            let height = self.tile_height() + self.px(under);
            let found = (row, top, height);
            top += height + self.px(self.mock.tile_gap);
            row += 1;
            Some(found)
        })
    }

    /// The height of the column's content as the flow stands: its tiles, their gaps, the
    /// open settings and the padding.
    pub fn content_height(&self, column: usize, flow: &Flow) -> f32 {
        let m = &self.mock;
        if column == PRESETS_COLUMN {
            let rows = flow.presets.min(MAX_PRESETS);
            return self.preset_top(rows, flow)
                + self.save_row_height(flow)
                + self.px(m.column_pad_bottom);
        }
        let rows = self
            .rows_of(column, flow)
            .last()
            .map_or(0.0, |(_, top, height)| top + height);
        self.px(m.column_pad_top + m.column_pad_bottom) + rows
    }

    /// The farthest the column scrolls: its content past its room.
    pub fn max_scroll(&self, column: usize, flow: &Flow) -> f32 {
        (self.content_height(column, flow) - self.column_clip(column).height).max(0.0)
    }

    /// The column's plate: its header and as much of its content as fits.
    pub fn column_rect(&self, column: usize, flow: &Flow) -> Rect {
        let room = self.column_room(column);
        let header = self.px(self.mock.column_header);
        Rect {
            height: (header + self.content_height(column, flow)).min(room.height),
            ..room
        }
    }

    /// Whether some tile of the column shows.
    pub fn has_visible(&self, column: usize, flow: &Flow) -> bool {
        column < MAX_COLUMNS
            && self.is_shown(column)
            && (0..self.count(column)).any(|i| flow.visible[column] >> i & 1 != 0)
    }

    /// The tile `index` of `column` as the flow places it (scrolled; draw it clipped to
    /// [`ModSelectLayout::column_clip`]); `None` when it does not show.
    pub fn tile_rect(&self, column: usize, index: usize, flow: &Flow) -> Option<Rect> {
        if column >= MAX_COLUMNS
            || !self.is_shown(column)
            || index >= self.count(column)
            || flow.visible[column] >> index & 1 == 0
        {
            return None;
        }
        let m = &self.mock;
        let clip = self.column_clip(column);
        let pad = self.px(m.column_pad);
        let cells = self.cells(column);
        let at = self
            .visible_tiles(column, flow)
            .take_while(|&i| i < index)
            .count();
        let (_, top, _) = self.rows_of(column, flow).nth(at / cells)?;
        let gap = self.px(m.cell_gap);
        let width = ((clip.width - 2.0 * pad - (cells - 1) as f32 * gap) / cells as f32).max(0.0);
        Some(Rect {
            x: clip.x + pad + (at % cells) as f32 * (width + gap),
            y: clip.y + self.px(m.column_pad_top) - flow.scroll[column] + top,
            width,
            height: self.tile_height(),
        })
    }

    /// The open settings' area, right under their tile.
    pub fn settings_rect(&self, flow: &Flow) -> Option<Rect> {
        let (column, index, height) = flow.settings?;
        let tile = self.tile_rect(column, index, flow)?;
        Some(Rect {
            y: tile.y + tile.height,
            height: self.px(height),
            ..tile
        })
    }

    /// The area under tile `index` of `column` that open or closing settings take.
    pub fn under_rect(&self, column: usize, index: usize, flow: &Flow) -> Option<Rect> {
        let height = flow.under(column, index);
        if height <= 0.0 {
            return None;
        }
        let tile = self.tile_rect(column, index, flow)?;
        Some(Rect {
            y: tile.y + tile.height,
            height: self.px(height),
            ..tile
        })
    }

    /// The open settings' layout.
    pub fn settings_layout(&self, flow: &Flow) -> Option<CustomisationLayout> {
        self.settings_rect(flow)
            .map(|area| CustomisationLayout::new(area, &self.mock, self.scale))
    }

    /// The gear of a tile with settings, at its right end.
    pub fn gear_rect(&self, tile: &Rect) -> Rect {
        let size = self.px(self.mock.gear_size);
        Rect {
            x: tile.x + tile.width - self.px(self.mock.tile_pad_x) * 0.5 - size,
            y: tile.y + (tile.height - size) / 2.0,
            width: size,
            height: size,
        }
    }

    /// The acronym square of a tile.
    pub fn square_rect(&self, tile: &Rect) -> Rect {
        let m = &self.mock;
        let height = self.px(m.tile_square_height);
        Rect {
            x: tile.x + self.px(m.tile_pad_x),
            y: tile.y + (tile.height - height) / 2.0,
            width: self.px(m.tile_square),
            height,
        }
    }

    /// The width a tile's name has, between the square and the multiplier (with the hotkey's
    /// badge where `hotkey`).
    pub fn name_width(&self, column: usize, hotkey: bool) -> f32 {
        let m = &self.mock;
        let cells = self.cells(column);
        let cell = (self.column_room(column).width - (cells - 1) as f32 * self.px(m.cell_gap))
            / cells as f32;
        let key = if hotkey {
            m.tile_key_width + m.tile_pad_x
        } else {
            0.0
        };
        (cell
            - self.px(2.0 * m.tile_pad_x
                + m.tile_square
                + m.tile_text_gap
                + m.tile_multiplier_width
                + m.gear_size
                + key))
        .max(0.0)
    }

    /// The height of preset row `index`: two lines when it keeps a skin.
    pub fn preset_height(&self, index: usize, flow: &Flow) -> f32 {
        let m = &self.mock;
        let skin = index < 16 && flow.preset_skins >> index & 1 != 0;
        self.px(m.preset_height + if skin { m.preset_skin_line } else { 0.0 })
    }

    /// The offset of preset row `index` from the top of the column's content (padding
    /// included), unscrolled.
    fn preset_top(&self, index: usize, flow: &Flow) -> f32 {
        let gap = self.px(self.mock.preset_gap);
        self.px(self.mock.column_pad_top)
            + (0..index)
                .map(|i| self.preset_height(i, flow) + gap)
                .sum::<f32>()
    }

    /// The preset row `index` (scrolled; clipped like the tiles), or "save current" for
    /// `index == flow.presets`.
    pub fn preset_rect(&self, index: usize, flow: &Flow) -> Option<Rect> {
        let rows = flow.presets.min(MAX_PRESETS);
        if index > rows {
            return None;
        }
        let m = &self.mock;
        let clip = self.column_clip(PRESETS_COLUMN);
        let pad = self.px(m.column_pad);
        Some(Rect {
            x: clip.x + pad,
            y: clip.y + self.preset_top(index, flow) - flow.scroll[PRESETS_COLUMN],
            width: (clip.width - 2.0 * pad).max(0.0),
            height: if index == rows {
                self.save_row_height(flow)
            } else {
                self.preset_height(index, flow)
            },
        })
    }

    /// The height of the "save" row, or of the form in its place.
    fn save_row_height(&self, flow: &Flow) -> f32 {
        let m = &self.mock;
        if flow.save_form {
            self.px(2.0 * m.form_pad
                + 4.0 * m.form_row
                + m.form_field
                + m.form_segment
                + m.form_button
                + 6.0 * m.form_gap)
        } else {
            self.px(m.preset_save_height)
        }
    }

    /// The parts of the open form that keeps the current mods as a preset; `None` when it
    /// is closed.
    pub fn save_form(&self, flow: &Flow) -> Option<SaveFormParts> {
        if !flow.save_form {
            return None;
        }
        let form = self.preset_rect(flow.presets.min(MAX_PRESETS), flow)?;
        let m = &self.mock;
        let pad = self.px(m.form_pad);
        let gap = self.px(m.form_gap);
        let x = form.x + pad;
        let width = (form.width - 2.0 * pad).max(0.0);
        let mut y = form.y + pad;
        let mut next = |height: f32| {
            let rect = Rect {
                x,
                y,
                width,
                height,
            };
            y += height + gap;
            rect
        };
        let caption = next(self.px(m.form_row));
        let name = next(self.px(m.form_field));
        let mods = next(self.px(m.form_row));
        let skin_caption = next(self.px(m.form_row));
        let segment = next(self.px(m.form_segment));
        let skin = next(self.px(m.form_row));
        let buttons = next(self.px(m.form_button));
        let half = |r: Rect, right: bool| {
            let w = (r.width - gap) / 2.0;
            Rect {
                x: if right { r.x + w + gap } else { r.x },
                width: w,
                ..r
            }
        };
        Some(SaveFormParts {
            form,
            caption,
            name,
            mods,
            skin_caption,
            keep: half(segment, false),
            current: half(segment, true),
            skin,
            cancel: half(buttons, false),
            save: half(buttons, true),
        })
    }

    /// The plate of a preset menu opened at `at`, kept inside the panel.
    pub fn menu_rect(&self, at: (f32, f32)) -> Rect {
        let m = &self.mock;
        let width = self.px(m.menu_width);
        let height = self.px(2.0 * m.menu_pad + MenuItem::ALL.len() as f32 * m.menu_row);
        let panel = self.panel;
        Rect {
            x: at.0.min(panel.x + panel.width - width).max(panel.x),
            y: at.1.min(panel.y + panel.height - height).max(panel.y),
            width,
            height,
        }
    }

    /// The row of `item` in a preset menu opened at `at`.
    pub fn menu_row(&self, at: (f32, f32), item: MenuItem) -> Rect {
        let m = &self.mock;
        let plate = self.menu_rect(at);
        let index = MenuItem::ALL.iter().position(|&i| i == item).unwrap_or(0);
        let pad = self.px(m.menu_pad);
        Rect {
            x: plate.x + pad,
            y: plate.y + pad + index as f32 * self.px(m.menu_row),
            width: plate.width - 2.0 * pad,
            height: self.px(m.menu_row),
        }
    }

    /// The column under the point (the presets as [`PRESETS_COLUMN`]).
    pub fn column_at(&self, x: f32, y: f32, flow: &Flow) -> Option<usize> {
        if self.column_rect(PRESETS_COLUMN, flow).contains(x, y) {
            return Some(PRESETS_COLUMN);
        }
        (0..MAX_COLUMNS)
            .find(|&c| self.has_visible(c, flow) && self.column_rect(c, flow).contains(x, y))
    }

    /// The tile under the point.
    pub fn tile_at(&self, x: f32, y: f32, flow: &Flow) -> Option<(usize, usize)> {
        let column = self.column_at(x, y, flow).filter(|&c| c < MAX_COLUMNS)?;
        if !self.column_clip(column).contains(x, y) {
            return None;
        }
        (0..self.count(column)).find_map(|index| {
            self.tile_rect(column, index, flow)
                .filter(|r| r.contains(x, y))
                .map(|_| (column, index))
        })
    }

    /// The preset row under the point; `Some(flow.presets)` for "save current".
    pub fn preset_at(&self, x: f32, y: f32, flow: &Flow) -> Option<usize> {
        if !self.column_clip(PRESETS_COLUMN).contains(x, y) {
            return None;
        }
        (0..=flow.presets.min(MAX_PRESETS))
            .find(|&i| self.preset_rect(i, flow).is_some_and(|r| r.contains(x, y)))
    }
}

/// Where the parts of the form that keeps the current mods as a preset are (ADR-0242).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SaveFormParts {
    pub form: Rect,
    /// "New preset".
    pub caption: Rect,
    pub name: Rect,
    /// The mods it keeps.
    pub mods: Rect,
    /// "Skin", its two choices and the skin it would keep.
    pub skin_caption: Rect,
    pub keep: Rect,
    pub current: Rect,
    pub skin: Rect,
    pub cancel: Rect,
    pub save: Rect,
}

/// The longest name a preset takes, in characters.
pub const MAX_PRESET_NAME: usize = 32;

/// The search box's magnifier, as a part of the box's height.
pub(super) const SEARCH_ICON: f32 = 0.42;

/// What a new preset does with the skin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SaveSkin {
    /// Keeps no skin: applying it leaves the skin as it is.
    #[default]
    Keep,
    /// Keeps the skin in use now.
    Current,
}

/// The open form that keeps the current mods as a preset, or edits a preset: the name typed
/// so far and the skin choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveForm {
    pub name: SearchQuery,
    pub skin: SaveSkin,
    /// The preset it edits; `None`: it keeps a new one. Editing, [`SaveSkin::Keep`] leaves
    /// the preset's skin as it is.
    pub editing: Option<usize>,
}

/// A row of a preset's right-click menu (ADR-0242).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    /// Opens the form on the preset: its name and skin.
    Edit,
    RemoveSkin,
    /// Gives it the selected mods.
    Update,
    /// Removes it, held for the hold-to-confirm time.
    Delete,
}

impl MenuItem {
    pub const ALL: [MenuItem; 4] = [
        MenuItem::Edit,
        MenuItem::RemoveSkin,
        MenuItem::Update,
        MenuItem::Delete,
    ];
}

/// An open preset menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetMenu {
    pub preset: usize,
    /// Where it was opened (its top left, before it is kept inside the panel).
    pub at: (f32, f32),
    pub hover: Option<MenuItem>,
    /// How far Delete has been held, 0 to 1.
    pub hold: f32,
}

/// The tiles of each column.
pub fn column_counts(columns: &ModColumns) -> [usize; MAX_COLUMNS] {
    columns.map(|c| c.len().min(MAX_COLUMN_MODS))
}

/// A setting of an active mod the selected mods line shows after its acronym, as lazer's
/// `ExtendedIconInformation`. Fixed point, so that the snapshot stays `Eq`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileDetail {
    #[default]
    None,
    /// A speed change in hundredths: "1.05x".
    Speed(u16),
    /// An approach rate in tenths: "AR9.4".
    ApproachRate(i16),
}

/// The details of every tile, by column.
pub type TileDetails = [[TileDetail; MAX_COLUMN_MODS]; MAX_COLUMNS];

/// The score multiplier of every tile, by column.
pub type TileMultipliers = [[f64; MAX_COLUMN_MODS]; MAX_COLUMNS];

/// The active tiles each tile cannot go with, by column and tile.
pub type TileBlockers = [[TileFlags; MAX_COLUMN_MODS]; MAX_COLUMNS];

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Utils/ModUtils.cs (FormatScoreMultiplier)
/// Writes a score multiplier as lazer shows it: rounded to hundredths away from 1 (up above
/// 1, down below), then "1.12x". Appends to `text`; does not allocate beyond it.
pub fn push_multiplier(text: &mut String, multiplier: f64) {
    use std::fmt::Write;
    let hundredths = (multiplier * 100.0 * 1.0e4).round_ties_even() / 1.0e4;
    let hundredths = if multiplier > 1.0 {
        hundredths.ceil()
    } else {
        hundredths.floor()
    };
    let _ = write!(text, "{:.2}x", hundredths / 100.0);
}

/// Which colour a multiplier is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiplierTone {
    /// Above 1: harder, scores more.
    Up,
    Down,
    Neutral,
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Mods/ModSelectOverlay.cs (updateMultiplier), osu.Game/Overlays/Mods/ModsEffectDisplay.cs
impl MultiplierTone {
    pub fn of(multiplier: f64) -> MultiplierTone {
        if multiplier > 1.0 {
            MultiplierTone::Up
        } else if multiplier < 1.0 {
            MultiplierTone::Down
        } else {
            MultiplierTone::Neutral
        }
    }
}

/// What the selected mods do to the selected beatmap, for the effect chips (ADR-0242):
/// each value before and after the mods. A `NaN` after-value is not known yet (the star
/// rating with mods is computed in the background, ADR-0151).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModEffect {
    /// A beatmap is selected; without one only the score multiplier shows.
    pub shown: bool,
    pub stars: [f64; 2],
    pub approach_rate: [f64; 2],
    pub overall_difficulty: [f64; 2],
    pub circle_size: [f64; 2],
    pub drain_rate: [f64; 2],
    pub bpm: [f64; 2],
    pub length_ms: [f64; 2],
}

impl Default for ModEffect {
    fn default() -> ModEffect {
        ModEffect {
            shown: false,
            stars: [0.0; 2],
            approach_rate: [0.0; 2],
            overall_difficulty: [0.0; 2],
            circle_size: [0.0; 2],
            drain_rate: [0.0; 2],
            bpm: [0.0; 2],
            length_ms: [0.0; 2],
        }
    }
}

/// A preset as the presets column shows it (ADR-0242).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetEntry {
    /// The name the player gave; a preset saved before names shows its mods instead.
    pub name: String,
    /// Its mods' acronyms, separated by spaces: the chips of the row.
    pub mods: String,
    /// The skin it switches to, if it keeps one.
    pub skin: Option<String>,
    /// That skin is not in the skins folder.
    pub skin_missing: bool,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModHover {
    #[default]
    None,
    Tile(usize, usize),
    /// The gear of a tile.
    Gear(usize, usize),
    Preset(usize),
    SavePreset,
    Search,
    Deselect,
    Random,
    /// The parts of the open save form.
    SaveName,
    SaveKeep,
    SaveCurrent,
    SaveCancel,
    SaveConfirm,
}

/// What the draw side needs; `Copy`, so a snapshot allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModSelectSnapshot {
    pub open: bool,
    /// Bit `i` of column `c`: the tile `i` of that column is active.
    pub active: TileFlags,
    pub details: TileDetails,
    /// The score multiplier of each tile's mod, and of the whole selection.
    pub multipliers: TileMultipliers,
    pub total_multiplier: f64,
    /// The active tiles each tile is incompatible with.
    pub blockers: TileBlockers,
    /// The tiles that have settings (a gear).
    pub configurable: TileFlags,
    /// Each tile's hotkey (an ASCII letter), 0 for none.
    pub hotkeys: [[u8; MAX_COLUMN_MODS]; MAX_COLUMNS],
    pub hover: ModHover,
    pub search: SearchQuery,
    pub search_focus: bool,
    /// The caret and selection of the search, and how far its text is scrolled, pixels.
    pub search_sel: Selection,
    pub search_scroll: f32,
    pub flow: Flow,
    pub current_preset: Option<usize>,
    pub effect: ModEffect,
    pub customise: CustomisationSnapshot,
    /// The open save form, if any.
    pub save: Option<SaveForm>,
    /// The open preset menu, if any.
    pub menu: Option<PresetMenu>,
    /// What the left button went down on and is still held on, for the press feedback.
    pub pressed: ModHover,
    /// A skin is in use that a preset can keep (not the default skin).
    pub skin_in_use: bool,
}

impl Default for ModSelectSnapshot {
    fn default() -> ModSelectSnapshot {
        ModSelect::default().snapshot()
    }
}

/// The panel's state on the update thread.
#[derive(Clone, Debug)]
pub struct ModSelect {
    columns: ModColumns,
    open: bool,
    active: TileFlags,
    details: TileDetails,
    multipliers: TileMultipliers,
    total_multiplier: f64,
    blockers: TileBlockers,
    configurable: TileFlags,
    hotkeys: [[u8; MAX_COLUMN_MODS]; MAX_COLUMNS],
    hover: ModHover,
    pointer: Option<(f32, f32)>,
    /// Where the open settings were asked for, and whether with the right button. The panel
    /// grows and takes the tile from under the pointer: the same press again closes them.
    asked_at: Option<(f32, f32, bool)>,
    search: SearchQuery,
    search_focus: bool,
    /// The search box as an edited field, what a copy left for the clipboard, and whether
    /// Shift is held.
    field: FieldState,
    clip_out: Option<SearchQuery>,
    shift_held: bool,
    /// The names the search matches, by column and tile ([`ModSelect::set_names`]).
    names: Arc<[Vec<String>]>,
    flow: Flow,
    current_preset: Option<usize>,
    effect: ModEffect,
    customise: Customisation,
    save: Option<SaveForm>,
    skin_in_use: bool,
    menu: Option<PresetMenu>,
    pressed: ModHover,
    /// When Delete was pressed in the menu; the clock the panel was last ticked at; how
    /// long Delete is held.
    hold_since: Option<u64>,
    now_ns: u64,
    hold_ns: u64,
    mock: ModMock,
}

impl Default for ModSelect {
    fn default() -> ModSelect {
        ModSelect::new([&[]; MAX_COLUMNS])
    }
}

impl ModSelect {
    /// A closed panel with nothing active. Columns longer than [`MAX_COLUMN_MODS`] are cut.
    pub fn new(columns: ModColumns) -> ModSelect {
        ModSelect {
            columns: columns.map(|c| &c[..c.len().min(MAX_COLUMN_MODS)]),
            open: false,
            active: [0; MAX_COLUMNS],
            details: TileDetails::default(),
            multipliers: [[1.0; MAX_COLUMN_MODS]; MAX_COLUMNS],
            total_multiplier: 1.0,
            blockers: [[[0; MAX_COLUMNS]; MAX_COLUMN_MODS]; MAX_COLUMNS],
            configurable: [0; MAX_COLUMNS],
            hotkeys: [[0; MAX_COLUMN_MODS]; MAX_COLUMNS],
            hover: ModHover::None,
            pointer: None,
            asked_at: None,
            search: SearchQuery::default(),
            search_focus: false,
            field: FieldState::default(),
            clip_out: None,
            shift_held: false,
            names: Arc::from([]),
            flow: Flow::default(),
            current_preset: None,
            effect: ModEffect::default(),
            customise: Customisation::default(),
            save: None,
            skin_in_use: false,
            menu: None,
            pressed: ModHover::None,
            hold_since: None,
            now_ns: 0,
            hold_ns: 200_000_000,
            mock: ModMock::DEFAULT,
        }
    }

    /// Takes the sizes of `theme` the open settings' height is counted in.
    pub fn set_theme(&mut self, theme: &Theme) {
        self.mock = theme.mod_mock;
        self.refresh_settings_height();
    }

    pub fn columns(&self) -> &ModColumns {
        &self.columns
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    /// Closes the panel: the settings close, the search clears.
    pub fn close(&mut self) {
        self.open = false;
        self.hover = ModHover::None;
        self.pressed = ModHover::None;
        self.customise.collapse();
        self.search_focus = false;
        self.search.clear();
        self.field = FieldState::default();
        self.refilter();
        self.refresh_settings_height();
        self.close_save_form();
        self.close_menu();
    }

    /// Whether a text box of the panel takes the typed keys: the search or the save form's
    /// name.
    pub fn is_typing(&self) -> bool {
        self.open && (self.search_focus || self.save.is_some())
    }

    /// Whether the search box takes the typed keys (the application sends letters as
    /// [`SongSelectInput::Type`] then, not as mod hotkeys).
    pub fn is_searching(&self) -> bool {
        self.open && self.search_focus
    }

    pub fn search(&self) -> &SearchQuery {
        &self.search
    }

    /// Whether a caret is edited in the search, so that Home, End, Delete and the arrows
    /// move it.
    pub fn has_caret(&self) -> bool {
        self.open && self.search_focus && !self.search.is_empty()
    }

    /// The caret and selection of the search.
    pub fn search_selection(&self) -> &Selection {
        &self.field.sel
    }

    /// Takes the text a copy or cut left for the clipboard.
    pub(super) fn take_clip(&mut self) -> Option<SearchQuery> {
        self.clip_out.take()
    }

    /// Whether the player holds Shift: a press then extends the selection, and the arrows
    /// select.
    pub(super) fn set_shift(&mut self, held: bool) {
        self.shift_held = held;
    }

    /// The measure of the search text, for the update thread to fill.
    pub(super) fn search_measured(&mut self) -> &mut Measured {
        &mut self.field.m
    }

    /// Keeps the measure and the scroll of the search current.
    pub(super) fn sync_search(&mut self, layout: &ModSelectLayout) {
        self.field
            .sync(&self.search, layout.search_text().width, layout.scale);
    }

    /// Gives the names the search matches, by column and tile (the localized names; the
    /// acronyms match too). Allocates: call it when the language changes.
    pub fn set_names(&mut self, names: Arc<[Vec<String>]>) {
        self.names = names;
        self.refilter();
    }

    /// Replaces the rows of the settings; see [`Customisation::set_rows`].
    pub fn set_setting_rows(&mut self, rows: &[SettingRow]) {
        self.customise.set_rows(rows);
        self.refresh_settings_height();
    }

    /// Closes the settings.
    pub fn collapse_customisation(&mut self) {
        self.customise.collapse();
        self.refresh_settings_height();
    }

    /// Opens the settings (the rows given last) under the tile `index` of `column`. Does
    /// nothing without a setting, or while the panel is closed.
    pub fn open_settings(&mut self, column: usize, index: usize) {
        if self.open && column < MAX_COLUMNS && index < self.columns[column].len() {
            self.customise.open_under(column, index);
            self.refresh_settings_height();
        }
    }

    /// What of the panel is under the pointer.
    pub fn hover(&self) -> ModHover {
        self.hover
    }

    /// The menu of a preset, while it is open.
    pub fn preset_menu(&self) -> Option<&PresetMenu> {
        self.menu.as_ref()
    }

    pub fn customisation(&self) -> &Customisation {
        &self.customise
    }

    fn refresh_settings_height(&mut self) {
        self.flow.settings = self
            .customise
            .open_tile()
            .map(|(c, i)| (c, i, self.customise.height(&self.mock)));
    }

    /// Whether the tile `index` of `column` is active.
    pub fn is_active(&self, column: usize, index: usize) -> bool {
        index < MAX_COLUMN_MODS && self.active.get(column).is_some_and(|a| a >> index & 1 != 0)
    }

    /// The active flags, bit `i` of column `c` for the tile `i` of that column.
    pub fn active_flags(&self) -> TileFlags {
        self.active
    }

    fn holds(&self, column: usize, index: usize) -> bool {
        index < self.columns.get(column).map_or(0, |c| c.len())
    }

    /// Sets the flag of a tile; out-of-range tiles are ignored. The settings under a tile
    /// that goes off close.
    pub fn set_active(&mut self, column: usize, index: usize, on: bool) {
        if !self.holds(column, index) {
            return;
        }
        let bit = 1u16 << index;
        if on {
            self.active[column] |= bit;
        } else {
            self.active[column] &= !bit;
            if self.customise.open_tile() == Some((column, index)) {
                self.collapse_customisation();
            }
        }
    }

    /// Sets the detail of a tile; out-of-range tiles are ignored.
    pub fn set_detail(&mut self, column: usize, index: usize, detail: TileDetail) {
        if self.holds(column, index) {
            self.details[column][index] = detail;
        }
    }

    /// Sets the score multiplier of a tile's mod; out-of-range tiles are ignored.
    pub fn set_multiplier(&mut self, column: usize, index: usize, multiplier: f64) {
        if self.holds(column, index) {
            self.multipliers[column][index] = multiplier;
        }
    }

    /// Sets the score multiplier of the whole selection.
    pub fn set_total_multiplier(&mut self, multiplier: f64) {
        self.total_multiplier = multiplier;
    }

    /// Sets which active tiles the tile cannot go with; a tile with any shows why, dimmed.
    pub fn set_blockers(&mut self, column: usize, index: usize, blockers: TileFlags) {
        if !self.holds(column, index) {
            return;
        }
        self.blockers[column][index] = blockers;
        let bit = 1u16 << index;
        if blockers.iter().any(|&b| b != 0) {
            self.flow.blocked[column] |= bit;
        } else {
            self.flow.blocked[column] &= !bit;
        }
    }

    /// Sets whether the tile's mod has settings (a gear).
    pub fn set_configurable(&mut self, column: usize, index: usize, on: bool) {
        if self.holds(column, index) {
            let bit = 1u16 << index;
            if on {
                self.configurable[column] |= bit;
            } else {
                self.configurable[column] &= !bit;
            }
        }
    }

    fn is_configurable(&self, column: usize, index: usize) -> bool {
        self.configurable
            .get(column)
            .is_some_and(|c| c >> index & 1 != 0)
    }

    /// Sets the tile's hotkey, shown in its corner (ASCII letters only).
    pub fn set_hotkey(&mut self, column: usize, index: usize, key: Option<char>) {
        if self.holds(column, index) {
            self.hotkeys[column][index] = key
                .filter(char::is_ascii_alphanumeric)
                .map_or(0, |c| c.to_ascii_uppercase() as u8);
        }
    }

    /// Sets how many presets there are, which keep a skin (bit per preset) and which the
    /// selection is.
    pub fn set_presets(&mut self, count: usize, skins: u16, current: Option<usize>) {
        self.flow.presets = count.min(MAX_PRESETS);
        self.flow.preset_skins = skins & ((1u32 << self.flow.presets) - 1) as u16;
        self.current_preset = current.filter(|&c| c < self.flow.presets);
    }

    /// Sets what the selection does to the selected beatmap.
    pub fn set_effect(&mut self, effect: ModEffect) {
        self.effect = effect;
    }

    /// The tiles the search shows.
    pub fn visible(&self) -> TileFlags {
        self.flow.visible
    }

    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    /// Every acronym of the panel, column by column, with its flag.
    pub fn iter(&self) -> impl Iterator<Item = (usize, usize, &'static str, bool)> + '_ {
        self.columns.iter().enumerate().flat_map(move |(c, mods)| {
            mods.iter()
                .enumerate()
                .map(move |(i, &acronym)| (c, i, acronym, self.is_active(c, i)))
        })
    }

    pub fn snapshot(&self) -> ModSelectSnapshot {
        ModSelectSnapshot {
            open: self.open,
            active: self.active,
            details: self.details,
            multipliers: self.multipliers,
            total_multiplier: self.total_multiplier,
            blockers: self.blockers,
            configurable: self.configurable,
            hotkeys: self.hotkeys,
            hover: self.hover,
            search: self.search,
            search_focus: self.search_focus,
            search_sel: self.field.sel,
            search_scroll: self.field.scroll,
            flow: self.flow,
            current_preset: self.current_preset,
            effect: self.effect,
            customise: self.customise.snapshot(),
            save: self.save,
            menu: self.menu,
            pressed: self.pressed,
            skin_in_use: self.skin_in_use,
        }
    }

    /// Sets how long Delete in a preset's menu is held (the hold-to-confirm setting).
    pub fn set_hold_ms(&mut self, ms: f64) {
        self.hold_ns = (ms.max(0.0) * 1e6) as u64;
    }

    /// Advances the hold on Delete to `now_ns`: a full hold removes the preset. Does not
    /// allocate.
    pub fn tick(&mut self, now_ns: u64) -> Option<ModSelectAction> {
        self.now_ns = now_ns;
        let (Some(since), Some(menu)) = (self.hold_since, &mut self.menu) else {
            return None;
        };
        let held = now_ns.saturating_sub(since);
        menu.hold = if self.hold_ns == 0 {
            1.0
        } else {
            (held as f64 / self.hold_ns as f64).min(1.0) as f32
        };
        if held < self.hold_ns {
            return None;
        }
        let preset = menu.preset;
        self.close_menu();
        Some(ModSelectAction::RemovePreset(preset))
    }

    /// The preset `index` went: the form editing it closes, one editing a later preset
    /// follows it to its new place.
    pub fn preset_removed(&mut self, index: usize) {
        if let Some(form) = &mut self.save
            && let Some(editing) = form.editing
        {
            if editing == index {
                self.close_save_form();
            } else if editing > index {
                form.editing = Some(editing - 1);
            }
        }
        if self.menu.is_some_and(|m| m.preset >= index) {
            self.close_menu();
        }
    }

    /// Closes the preset menu.
    pub fn close_menu(&mut self) {
        self.menu = None;
        self.hold_since = None;
    }

    /// Opens the form on the preset `index`, its name `name` filled in.
    pub fn edit_preset(&mut self, index: usize, name: &str) {
        let mut form = SaveForm {
            editing: Some(index),
            ..SaveForm::default()
        };
        for c in name.chars().take(MAX_PRESET_NAME) {
            form.name.push(c);
        }
        self.save = Some(form);
        self.flow.save_form = true;
        self.close_menu();
    }

    /// The keys of the open preset menu: Esc closes it, every other key does nothing
    /// while it is open. `None`: not the menu's.
    fn menu_key(&mut self, input: SongSelectInput) -> Option<Option<ModSelectAction>> {
        use SongSelectInput as I;
        self.menu?;
        match input {
            I::Back => self.close_menu(),
            I::PointerMove { .. }
            | I::PointerPress { .. }
            | I::SecondaryPress { .. }
            | I::PointerRelease
            | I::Scroll { .. } => return None,
            _ => {}
        }
        Some(None)
    }

    /// A pointer event while the menu is open: hovers and picks its rows; a press outside
    /// closes it.
    fn menu_pointer(
        &mut self,
        input: SongSelectInput,
        layout: &ModSelectLayout,
    ) -> Option<Option<ModSelectAction>> {
        use SongSelectInput as I;
        let menu = self.menu?;
        let item_at = |x: f32, y: f32| {
            MenuItem::ALL
                .into_iter()
                .find(|&item| layout.menu_row(menu.at, item).contains(x, y))
        };
        match input {
            I::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                let hover = item_at(x, y);
                if hover != Some(MenuItem::Delete) {
                    self.hold_since = None;
                }
                if let Some(menu) = &mut self.menu {
                    menu.hover = hover;
                    if self.hold_since.is_none() {
                        menu.hold = 0.0;
                    }
                }
                Some(None)
            }
            I::PointerPress { x, y } | I::SecondaryPress { x, y } => {
                self.pointer = Some((x, y));
                if !layout.menu_rect(menu.at).contains(x, y) {
                    self.close_menu();
                    // The press goes on to what is under it, as it would without the menu,
                    // except a right click, which only closes.
                    return matches!(input, I::SecondaryPress { .. }).then_some(None);
                }
                if matches!(input, I::SecondaryPress { .. }) {
                    return Some(None);
                }
                let preset = menu.preset;
                let action = match item_at(x, y) {
                    Some(MenuItem::Edit) => Some(ModSelectAction::EditPreset(preset)),
                    Some(MenuItem::RemoveSkin) => {
                        let has_skin = preset < 16 && self.flow.preset_skins >> preset & 1 != 0;
                        has_skin.then_some(ModSelectAction::RemovePresetSkin(preset))
                    }
                    Some(MenuItem::Update) => (self.active.iter().any(|&a| a != 0))
                        .then_some(ModSelectAction::UpdatePreset(preset)),
                    Some(MenuItem::Delete) => {
                        self.hold_since = Some(self.now_ns);
                        return Some(None);
                    }
                    None => return Some(None),
                };
                if action.is_some() {
                    self.close_menu();
                }
                Some(action)
            }
            I::PointerRelease => {
                // Let go before the hold filled: nothing goes.
                self.hold_since = None;
                self.pressed = ModHover::None;
                self.customise.release();
                if let Some(menu) = &mut self.menu {
                    menu.hold = 0.0;
                }
                Some(None)
            }
            I::Scroll { .. } => Some(None),
            _ => None,
        }
    }

    /// The open save form, if any: what [`ModSelectAction::SavePreset`] keeps.
    pub fn save_form(&self) -> Option<&SaveForm> {
        self.save.as_ref()
    }

    /// Closes the save form (after the preset was kept, or to drop it).
    pub fn close_save_form(&mut self) {
        self.save = None;
        self.flow.save_form = false;
        if matches!(
            self.hover,
            ModHover::SaveName
                | ModHover::SaveKeep
                | ModHover::SaveCurrent
                | ModHover::SaveCancel
                | ModHover::SaveConfirm
        ) {
            self.hover = ModHover::None;
        }
    }

    /// Tells the save form whether a skin is in use that a preset can keep; without one
    /// the form keeps none.
    pub fn set_skin_in_use(&mut self, on: bool) {
        self.skin_in_use = on;
        if !on && let Some(form) = &mut self.save {
            form.skin = SaveSkin::Keep;
        }
    }

    /// The keys of the open save form: the name takes the typing, Left and Right pick the
    /// skin choice, Enter keeps the preset, Esc drops the form. `None`: not the form's.
    fn save_key(&mut self, input: SongSelectInput) -> Option<Option<ModSelectAction>> {
        use SongSelectInput as I;
        let form = self.save.as_mut()?;
        match input {
            I::Type(c) => {
                if !c.is_control()
                    && !(c == ' ' && form.name.is_empty())
                    && form.name.as_str().chars().count() < MAX_PRESET_NAME
                {
                    form.name.push(c);
                }
            }
            I::Erase | I::DeselectMods => {
                form.name.pop();
            }
            I::EraseWord => {
                while form.name.as_str().ends_with(' ') && form.name.pop() {}
                while !form.name.as_str().is_empty() && !form.name.as_str().ends_with(' ') {
                    form.name.pop();
                }
            }
            I::Left => form.skin = SaveSkin::Keep,
            I::Right if self.skin_in_use => form.skin = SaveSkin::Current,
            // A preset needs the name the player gives it.
            I::Activate => {
                return Some(
                    (!form.name.as_str().trim().is_empty()).then_some(ModSelectAction::SavePreset),
                );
            }
            I::Back => self.close_save_form(),
            // The letters and the space type (as text) while the form is open.
            I::ModHotkey { .. } | I::Space | I::Right | I::Up | I::Down => {}
            _ => return None,
        }
        Some(None)
    }

    /// Shows the tiles whose acronym or name holds the query, ignoring case. Does not
    /// allocate.
    fn refilter(&mut self) {
        let query = self.search.as_str().trim();
        for (column, acronyms) in self.columns.iter().enumerate() {
            let mut visible = 0u16;
            for (index, acronym) in acronyms.iter().enumerate() {
                let name = self
                    .names
                    .get(column)
                    .and_then(|n| n.get(index))
                    .map_or("", String::as_str);
                if query.is_empty()
                    || contains_ignore_case(acronym, query)
                    || contains_ignore_case(name, query)
                {
                    visible |= 1 << index;
                }
            }
            self.flow.visible[column] = visible;
        }
        self.flow.scroll = [0.0; MAX_COLUMNS + 1];
        // Settings under a tile the search hides close.
        if let Some((c, i)) = self.customise.open_tile()
            && self.flow.visible[c] >> i & 1 == 0
        {
            self.collapse_customisation();
        }
    }

    /// Keeps every column's scroll within its content.
    fn clamp_scroll(&mut self, layout: &ModSelectLayout) {
        for column in 0..=MAX_COLUMNS {
            let max = layout.max_scroll(column, &self.flow);
            self.flow.scroll[column] = self.flow.scroll[column].clamp(0.0, max);
        }
    }

    fn hover_at(&self, x: f32, y: f32, layout: &ModSelectLayout) -> ModHover {
        if layout.search.contains(x, y) {
            return ModHover::Search;
        }
        if layout.deselect.contains(x, y) {
            return ModHover::Deselect;
        }
        if layout.random.contains(x, y) {
            return ModHover::Random;
        }
        if let Some(form) = layout.save_form(&self.flow)
            && form.form.contains(x, y)
            && layout.column_clip(PRESETS_COLUMN).contains(x, y)
        {
            let parts = [
                (form.name, ModHover::SaveName),
                (form.keep, ModHover::SaveKeep),
                (form.current, ModHover::SaveCurrent),
                (form.cancel, ModHover::SaveCancel),
                (form.save, ModHover::SaveConfirm),
            ];
            return parts
                .iter()
                .find(|(r, _)| r.contains(x, y))
                .map_or(ModHover::None, |(_, hover)| *hover);
        }
        if let Some(row) = layout.preset_at(x, y, &self.flow) {
            return if row == self.flow.presets {
                ModHover::SavePreset
            } else {
                ModHover::Preset(row)
            };
        }
        if let Some((column, index)) = layout.tile_at(x, y, &self.flow) {
            let gear = self.is_configurable(column, index)
                && layout
                    .tile_rect(column, index, &self.flow)
                    .is_some_and(|tile| layout.gear_rect(&tile).contains(x, y));
            return if gear {
                ModHover::Gear(column, index)
            } else {
                ModHover::Tile(column, index)
            };
        }
        ModHover::None
    }

    /// A press at `x`, `y` where one with the same button opened the settings: they close,
    /// whatever is there now. Whether they did.
    fn closes_settings(&mut self, x: f32, y: f32, right: bool) -> bool {
        if self.asked_at.take() != Some((x, y, right)) || self.customise.open_tile().is_none() {
            return false;
        }
        self.collapse_customisation();
        true
    }

    /// Opens or closes the settings of a tile: closes them if they hang under it, asks for
    /// them otherwise.
    fn settings_of(&mut self, column: usize, index: usize) -> Option<ModSelectAction> {
        if self.customise.open_tile() == Some((column, index)) {
            self.collapse_customisation();
            return None;
        }
        self.is_configurable(column, index)
            .then_some(ModSelectAction::Settings { column, index })
    }

    /// The tile Tab opens the settings of: the hovered one, or the first active one with
    /// settings.
    fn tab_target(&self) -> Option<(usize, usize)> {
        if let ModHover::Tile(c, i) | ModHover::Gear(c, i) = self.hover
            && self.is_configurable(c, i)
        {
            return Some((c, i));
        }
        self.iter()
            .find(|&(c, i, _, on)| {
                on && self.is_configurable(c, i) && self.flow.visible[c] >> i & 1 != 0
            })
            .map(|(c, i, _, _)| (c, i))
    }

    /// Applies an editing key to the search and filters by the new text.
    fn edit(&mut self, key: EditKey) {
        if key.apply(&mut self.field.sel, &mut self.search) {
            self.refilter();
        }
    }

    fn erase(&mut self, word: bool) {
        if self.field.sel.erase(&mut self.search, true, word) {
            self.refilter();
        }
    }

    fn clear_search(&mut self) {
        self.search.clear();
        self.field.sel = Selection::default();
        self.refilter();
    }

    /// The pointer in the search box: it takes the keys, places the caret, selects by
    /// dragging and by a double click.
    fn search_pointer(
        &mut self,
        input: SongSelectInput,
        layout: &ModSelectLayout,
    ) -> Option<Option<ModSelectAction>> {
        use SongSelectInput as I;
        let left = layout.search_text().x;
        match input {
            I::PointerPress { x, y } if layout.search.contains(x, y) => {
                self.pointer = Some((x, y));
                self.hover = ModHover::Search;
                self.pressed = ModHover::Search;
                self.search_focus = true;
                let key = self.field.press(
                    &self.search,
                    x,
                    y,
                    left,
                    layout.scale,
                    self.shift_held,
                    self.now_ns,
                );
                self.edit(key);
            }
            I::PointerMove { x, y } if self.field.drag => {
                self.pointer = Some((x, y));
                let at = self.field.offset_at(&self.search, left, x);
                self.edit(EditKey::Place { at, extend: true });
            }
            I::PointerRelease if self.field.drag => {
                self.field.drag = false;
                self.pressed = ModHover::None;
            }
            _ => return None,
        }
        Some(None)
    }

    /// Types into the search box and edits it while it has the focus. Returns whether the
    /// key was taken.
    fn search_key(&mut self, input: SongSelectInput) -> Option<Option<ModSelectAction>> {
        use SongSelectInput as I;
        if !self.search_focus {
            return None;
        }
        let extend = self.shift_held;
        match input {
            I::Type(c) => {
                if !c.is_control() && !(c == ' ' && self.search.is_empty()) {
                    let mut utf8 = [0u8; 4];
                    self.field.sel.clamp(self.search.as_str());
                    if self
                        .field
                        .sel
                        .insert(&mut self.search, c.encode_utf8(&mut utf8))
                    {
                        self.refilter();
                    }
                }
            }
            I::Erase | I::DeselectMods => self.erase(false),
            I::EraseWord => self.erase(true),
            I::Copy | I::Cut => {
                let text = self.field.sel.selected(self.search.as_str());
                if let Some(clip) = clip_of(text) {
                    self.clip_out = Some(clip);
                    if input == I::Cut {
                        self.edit(EditKey::Delete { word: false });
                    }
                }
            }
            // Selecting and moving act on text; an empty search has none.
            I::Edit(key) => {
                if !self.search.is_empty() {
                    self.edit(key);
                }
            }
            I::Left | I::Right | I::Home | I::End if !self.search.is_empty() => {
                let by = match input {
                    I::Left => Move::Left,
                    I::Right => Move::Right,
                    I::Home => Move::Home,
                    _ => Move::End,
                };
                self.edit(EditKey::Move { by, extend });
            }
            // Esc clears the query, then leaves the box; Enter leaves it with the query.
            I::Back => {
                if self.search.is_empty() {
                    self.search_focus = false;
                } else {
                    self.clear_search();
                }
            }
            I::Activate => self.search_focus = false,
            // The letters and the space type (as text) while the box has the keys.
            I::ModHotkey { .. } | I::Space => {}
            _ => return None,
        }
        Some(None)
    }

    /// Applies `input` while the panel is open: it takes every key. Closing, hovering, the
    /// search, scrolling and the settings are handled here; a toggle is for the application
    /// to resolve. Does not allocate.
    pub fn input(
        &mut self,
        input: SongSelectInput,
        layout: &ModSelectLayout,
    ) -> Option<ModSelectAction> {
        let action = self.take_input(input, layout);
        self.sync_search(layout);
        action
    }

    fn take_input(
        &mut self,
        input: SongSelectInput,
        layout: &ModSelectLayout,
    ) -> Option<ModSelectAction> {
        use SongSelectInput as I;
        // The panel is as high as its content.
        let layout = &layout.arranged(&self.flow);
        // An open preset menu takes the keys first: only Esc acts while it is open.
        if let Some(taken) = self.menu_key(input) {
            return taken;
        }
        if let Some(taken) = self.menu_pointer(input, layout) {
            return taken;
        }
        if let Some(taken) = self.search_pointer(input, layout) {
            return taken;
        }
        if let Some(taken) = self.search_key(input) {
            return taken;
        }
        if let Some(taken) = self.save_key(input) {
            return taken;
        }
        if let Some(settings) = layout.settings_layout(&self.flow)
            && let Some(taken) = self.customise.key(input, &settings)
        {
            return taken;
        }
        let action = match input {
            I::Find => {
                self.search_focus = true;
                self.field.sel.to_end(self.search.as_str());
                None
            }
            // The open settings close first, then the panel (ADR-0242).
            I::Back if self.customise.is_expanded() => {
                self.collapse_customisation();
                None
            }
            I::Back if !self.search.is_empty() => {
                self.clear_search();
                None
            }
            I::Back | I::Activate | I::ToggleMods => {
                self.close();
                None
            }
            I::DeselectMods => Some(ModSelectAction::DeselectAll),
            I::ModHotkey { column, index } => (column < HOTKEY_COLUMNS
                && index < self.columns[column].len()
                && self.flow.visible[column] >> index & 1 != 0)
                .then_some(ModSelectAction::Toggle { column, index }),
            I::ToggleCustomisation => {
                if self.customise.is_expanded() {
                    self.collapse_customisation();
                    None
                } else {
                    self.tab_target()
                        .map(|(column, index)| ModSelectAction::Settings { column, index })
                }
            }
            I::Scroll { lines } => {
                if let Some((x, y)) = self.pointer
                    && let Some(column) = layout.column_at(x, y, &self.flow)
                {
                    let step = layout.px(self.mock.tile_height + self.mock.tile_gap);
                    self.flow.scroll[column] += lines * step;
                }
                None
            }
            I::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                let settings = layout.settings_layout(&self.flow);
                let dragged = self.customise.pointer_move(x, y, settings.as_ref());
                if dragged.is_some() || self.customise.is_dragging() {
                    return dragged;
                }
                self.hover = self.hover_at(x, y, layout);
                None
            }
            // Beside the panel: it closes, as the notification centre does.
            I::PointerPress { x, y } if !layout.panel.contains(x, y) => {
                self.pointer = Some((x, y));
                self.close();
                None
            }
            I::PointerPress { x, y } => {
                self.pointer = Some((x, y));
                if self.closes_settings(x, y, false) {
                    return None;
                }
                self.hover = self.hover_at(x, y, layout);
                self.pressed = self.hover;
                self.search_focus = self.hover == ModHover::Search;
                if let Some(settings) = layout.settings_layout(&self.flow)
                    && settings.area.contains(x, y)
                    && layout
                        .column_clip(self.customise.open_tile().map_or(0, |t| t.0))
                        .contains(x, y)
                {
                    return self.customise.press(x, y, &settings);
                }
                match self.hover {
                    ModHover::Tile(column, index) => {
                        Some(ModSelectAction::Toggle { column, index })
                    }
                    ModHover::Gear(column, index) => {
                        let action = self.settings_of(column, index);
                        self.asked_at = action.map(|_| (x, y, false));
                        action
                    }
                    ModHover::Preset(row) => Some(ModSelectAction::ApplyPreset(row)),
                    // The "save" row opens the form; the form's button keeps the preset.
                    ModHover::SavePreset => {
                        if self.active.iter().any(|&a| a != 0)
                            && self.save.is_none()
                            && self.flow.presets < MAX_PRESETS
                        {
                            self.save = Some(SaveForm::default());
                            self.flow.save_form = true;
                        }
                        None
                    }
                    ModHover::SaveKeep => {
                        if let Some(form) = &mut self.save {
                            form.skin = SaveSkin::Keep;
                        }
                        None
                    }
                    ModHover::SaveCurrent => {
                        if let Some(form) = &mut self.save
                            && self.skin_in_use
                        {
                            form.skin = SaveSkin::Current;
                        }
                        None
                    }
                    ModHover::SaveCancel => {
                        self.close_save_form();
                        None
                    }
                    ModHover::SaveConfirm => self
                        .save
                        .filter(|form| !form.name.as_str().trim().is_empty())
                        .map(|_| ModSelectAction::SavePreset),
                    ModHover::SaveName => None,
                    ModHover::Deselect => Some(ModSelectAction::DeselectAll),
                    ModHover::Random => Some(ModSelectAction::RandomMods),
                    ModHover::Search | ModHover::None => None,
                }
            }
            I::SecondaryPress { x, y } => {
                self.pointer = Some((x, y));
                if self.closes_settings(x, y, true) {
                    return None;
                }
                match self.hover_at(x, y, layout) {
                    ModHover::Tile(column, index) | ModHover::Gear(column, index) => {
                        let action = self.settings_of(column, index);
                        self.asked_at = action.map(|_| (x, y, true));
                        action
                    }
                    // Not while the form is open: it may be editing a preset.
                    ModHover::Preset(row) if self.save.is_none() => {
                        self.menu = Some(PresetMenu {
                            preset: row,
                            at: (x, y),
                            hover: None,
                            hold: 0.0,
                        });
                        self.hold_since = None;
                        None
                    }
                    _ => None,
                }
            }
            I::PointerRelease => {
                self.customise.release();
                self.pressed = ModHover::None;
                None
            }
            _ => None,
        };
        self.clamp_scroll(layout);
        action
    }
}

/// Whether `text` holds `needle`, ignoring case, without allocating.
fn contains_ignore_case(text: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let lower = |c: char| c.to_lowercase();
    text.char_indices().any(|(start, _)| {
        let mut rest = text[start..].chars().flat_map(lower);
        needle
            .chars()
            .flat_map(lower)
            .all(|n| rest.next() == Some(n))
    })
}

#[cfg(test)]
mod tests;
