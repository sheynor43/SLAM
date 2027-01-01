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

mod layout;
mod settings;

pub use layout::ModSelectLayout;

pub use settings::{
    Customisation, CustomisationLayout, CustomisationSnapshot, CustomisationState,
    MAX_SETTING_ROWS, SettingRow, SettingRowKind, SettingValue, settings_height,
};

/// Columns of mods on a page, lazer's types: difficulty reduction, difficulty increase,
/// automation, conversion, fun (ADR-0152); the second page has system in place of difficulty
/// reduction, after fun (ADR-0300). A column without mods is not shown.
pub const PAGE_COLUMNS: usize = 5;
/// Pages of columns: the mods SLAM had first, and the rest of lazer's below (ADR-0300).
pub const PAGES: usize = 2;
/// Columns of mods of both pages: the first page's, then the second's.
pub const MAX_COLUMNS: usize = PAGE_COLUMNS * PAGES;
/// Kinds of columns, by their title and tint: lazer's six mod types.
pub const COLUMN_KINDS: usize = 6;

/// The page of `column`.
pub const fn page_of(column: usize) -> usize {
    column / PAGE_COLUMNS
}

/// The kind of `column` (ADR-0300), the index of its title and tint: 0 difficulty
/// reduction, 1 difficulty increase, 2 automation, 3 conversion, 4 fun, 5 system.
pub const fn column_kind(column: usize) -> usize {
    const KINDS: [usize; MAX_COLUMNS] = [0, 1, 2, 3, 4, 1, 2, 3, 4, 5];
    if column < MAX_COLUMNS {
        KINDS[column]
    } else {
        0
    }
}
/// Most tiles of a column; the flags of a column are a `u32`. Lazer's fun column has 19.
pub const MAX_COLUMN_MODS: usize = 24;
const _: () = assert!(MAX_COLUMN_MODS <= u32::BITS as usize);
/// The first columns of the first page have keyboard hotkeys, as in lazer; conversion, fun
/// and the second page do not.
pub const HOTKEY_COLUMNS: usize = 3;

/// Whether a tile of `column` may have a hotkey: the first page's first columns, and the
/// second page's difficulty increase and automation, where stable's keys find Flashlight,
/// Blinds and Cinema (ADR-0300).
pub const fn has_hotkey_column(column: usize) -> bool {
    column < HOTKEY_COLUMNS || column == PAGE_COLUMNS || column == PAGE_COLUMNS + 1
}
/// Most presets the presets column holds (ADR-0242).
pub const MAX_PRESETS: usize = 12;
/// The index of the presets column among the scrolled columns (after the mod columns).
pub const PRESETS_COLUMN: usize = MAX_COLUMNS;

/// The acronyms of each column, in display order.
pub type ModColumns = [&'static [&'static str]; MAX_COLUMNS];

/// A flag per tile: bit `i` of column `c` for the tile `i` of that column.
pub type TileFlags = [u32; MAX_COLUMNS];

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
    /// The page the columns show (ADR-0300): 0 or 1, in between while the drawn flow moves.
    pub page: f32,
}

impl Default for Flow {
    fn default() -> Flow {
        Flow {
            visible: [u32::MAX; MAX_COLUMNS],
            blocked: [0; MAX_COLUMNS],
            settings: None,
            closing: None,
            scroll: [0.0; MAX_COLUMNS + 1],
            presets: 0,
            preset_skins: 0,
            save_form: false,
            page: 0.0,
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

/// The active tiles each tile cannot go with, by column and tile: a bit for each tile of
/// the panel, numbered column by column ([`tile_bit`]). The panel has fewer than 64 tiles.
pub type TileBlockers = [[u64; MAX_COLUMN_MODS]; MAX_COLUMNS];

/// The bit of the tile `index` of `column` in a [`TileBlockers`] entry: the tiles of the
/// earlier columns, then `index`; `None` past the 64th tile.
pub fn tile_bit(columns: &ModColumns, column: usize, index: usize) -> Option<u32> {
    let before: usize = columns.iter().take(column).map(|c| c.len()).sum();
    u32::try_from(before + index)
        .ok()
        .filter(|&bit| bit < u64::BITS)
}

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
    /// The arrow to the other page (ADR-0300).
    Page,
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
            columns: {
                let columns = columns.map(|c| &c[..c.len().min(MAX_COLUMN_MODS)]);
                debug_assert!(
                    columns.iter().map(|c| c.len()).sum::<usize>() <= u64::BITS as usize,
                    "a tile's blockers hold 64 tiles"
                );
                columns
            },
            open: false,
            active: [0; MAX_COLUMNS],
            details: TileDetails::default(),
            multipliers: [[1.0; MAX_COLUMN_MODS]; MAX_COLUMNS],
            total_multiplier: 1.0,
            blockers: [[0; MAX_COLUMN_MODS]; MAX_COLUMNS],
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

    /// The page the columns show (ADR-0300).
    pub fn page(&self) -> usize {
        self.flow.page as usize
    }

    /// Whether the second page has mods (its arrow shows).
    pub fn has_second_page(&self) -> bool {
        self.columns[PAGE_COLUMNS..].iter().any(|c| !c.is_empty())
    }

    /// Shows `page` (ADR-0300): settings hanging under a tile of the other page close, and
    /// the pointer's hover over its tiles goes. The second page shows only with mods on it.
    pub fn show_page(&mut self, page: usize) {
        let page = if page > 0 && self.has_second_page() {
            1
        } else {
            0
        };
        if page == self.page() {
            return;
        }
        self.flow.page = page as f32;
        if self
            .customise
            .open_tile()
            .is_some_and(|(c, _)| page_of(c) != page)
        {
            self.collapse_customisation();
        }
        if let ModHover::Tile(c, _) | ModHover::Gear(c, _) = self.hover
            && page_of(c) != page
        {
            self.hover = ModHover::None;
        }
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

    /// The caret of the search while it has the keys, for an input method's composition
    /// (ADR-0315); `None` while the letters are the mods' keys.
    pub fn text_caret(
        &self,
        layout: &ModSelectLayout,
        theme: &crate::theme::Theme,
    ) -> Option<crate::widgets::composition::Caret> {
        if !(self.open && self.search_focus) {
            return None;
        }
        let field = layout.search_text();
        Some(crate::widgets::composition::Caret {
            field,
            x: field.x + self.field.m.stops.x(self.field.sel.head()) - self.field.scroll,
            font_size: theme.song_select().mod_mock.bar_font * layout.scale,
            // The focused search's fill (the hover does not lighten it then).
            surface: slam_render::Color {
                a: 1.0,
                ..theme.bg[3]
            },
        })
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
        let bit = 1u32 << index;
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
        let mut flat = 0u64;
        for (c, &flags) in blockers.iter().enumerate() {
            for i in 0..self.columns[c].len() {
                if flags >> i & 1 != 0
                    && let Some(bit) = tile_bit(&self.columns, c, i)
                {
                    flat |= 1 << bit;
                }
            }
        }
        self.blockers[column][index] = flat;
        let bit = 1u32 << index;
        if flat != 0 {
            self.flow.blocked[column] |= bit;
        } else {
            self.flow.blocked[column] &= !bit;
        }
    }

    /// Sets whether the tile's mod has settings (a gear).
    pub fn set_configurable(&mut self, column: usize, index: usize, on: bool) {
        if self.holds(column, index) {
            let bit = 1u32 << index;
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
            let mut visible = 0u32;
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
        // The search finds mods on both pages: with nothing on the page shown and something
        // on the other, the other shows (ADR-0300).
        if !query.is_empty() {
            let found = |page: usize| {
                self.flow.visible[page * PAGE_COLUMNS..(page + 1) * PAGE_COLUMNS]
                    .iter()
                    .zip(&self.columns[page * PAGE_COLUMNS..])
                    .any(|(&visible, mods)| visible & ((1u64 << mods.len()) - 1) as u32 != 0)
            };
            let here = self.page();
            let other = 1 - here.min(1);
            if !found(here) && found(other) {
                self.show_page(other);
            }
        }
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
        if layout.page_button.width > 0.0 && layout.page_button.contains(x, y) {
            return ModHover::Page;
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
            I::PageDown => {
                self.show_page(1);
                None
            }
            I::PageUp => {
                self.show_page(0);
                None
            }
            I::ModHotkey { column, index } => (has_hotkey_column(column)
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
                let pointer = self.pointer.filter(|&(x, y)| layout.panel.contains(x, y));
                let column = pointer.and_then(|(x, y)| layout.column_at(x, y, &self.flow));
                let step = layout.px(self.mock.tile_height + self.mock.tile_gap);
                // The presets scroll on their own; a mod column until its end.
                let scrolls = column.is_some_and(|column| {
                    let at = self.flow.scroll[column];
                    let max = layout.max_scroll(column, &self.flow);
                    column == PRESETS_COLUMN
                        || if lines > 0.0 {
                            at < max - 0.5
                        } else {
                            at > 0.5
                        }
                });
                if let Some(column) = column.filter(|_| scrolls) {
                    self.flow.scroll[column] += lines * step;
                } else if pointer.is_some() {
                    // Past a column's end, or over no column, the wheel goes on to the other
                    // page, as a list scrolls on down (ADR-0300).
                    if lines > 0.0 && self.page() == 0 {
                        self.show_page(1);
                    } else if lines < 0.0 && self.page() > 0 {
                        self.show_page(0);
                    }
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
                    ModHover::Page => {
                        self.show_page(1 - self.page().min(1));
                        None
                    }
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
mod page_tests;
#[cfg(test)]
mod tests;
