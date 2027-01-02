//! The song select screen: its update-side state and layout, input-agnostic (the
//! application maps its events to [`SongSelectInput`]). The draw side is
//! [`view::SongSelectView`].
//!
//! The list is a flat column of rows: every set is a row, and the selected set is expanded,
//! showing its difficulties as indented rows right beneath it. Typing filters the list
//! ([`SearchQuery`], [`SongFilter`]): the sets and difficulties that do not match the query
//! are left out. Everything public speaks in indices into the [`SongList`]; the state
//! behind it keeps positions among the visible sets and difficulties.

use std::ops::Range;
use std::sync::Arc;

use crate::menu::Rect;
use crate::scrollbar::{Scrollbar, ScrollbarDrag};
use crate::theme::Theme;
use crate::widgets::dropdown::DropdownInput;
use crate::widgets::{EditKey, Selection};
use drag::{ListDrag, Release};
pub use geometry::{RowGeometry, RowPitches};

pub mod beat;
mod card;
pub mod drag;
pub mod filter;
pub mod filter_bar;
mod filter_view;
pub mod footer;
pub mod footer_anim;
pub mod geometry;
pub mod info_panel;
mod mod_anim;
pub mod mod_select;
mod mod_tip;
mod mod_view;
mod mods_plate;
pub mod query;
mod score_card;
mod search_edit;
pub mod view;

pub use filter::{
    Field, QUERY_CAPACITY, SearchFields, SearchQuery, SearchSource, SongFilter, search_text,
};
pub use filter_bar::{
    BarPointer, CollectionSet, FilterBar, FilterChoice, FilterLayout, FilterRules, FilterSnapshot,
    GroupMode, Handle, Menu, Part, STAR_MAX, STAR_STEP, SortMode,
};
pub use footer::{FooterButton, FooterButtons, FooterLayout};
pub use footer_anim::FooterAnim;

/// The part of the window's width the left column keeps at least.
const LIST_LEFT_LIMIT: f32 = 0.38;
/// The furthest the list reaches from the right edge, in heights of the window: a larger scale
/// makes its texts and cards larger, not the list wider than this.
const LIST_MOST_REACH: f32 = 0.66;

/// The corner logo's size in reference pixels: lazer's song select shows its logo at 0.4
/// (ADR-0186).
pub use filter_bar::FilterWidths;
pub use filter_view::{COUNT_MARK, FilterLabels, measure_filter_boxes};
pub use info_panel::measure_chip_rows;
pub use mod_select::{
    CustomisationLayout, CustomisationSnapshot, CustomisationState, Flow, MAX_PRESET_NAME,
    MAX_PRESETS, MAX_SETTING_ROWS, MenuItem, ModColumns, ModEffect, ModHover, ModSelect,
    ModSelectAction, ModSelectLayout, ModSelectSnapshot, ModTexts, MultiplierTone, PresetEntry,
    PresetMenu, SaveForm, SaveFormParts, SaveSkin, SettingRow, SettingRowKind, SettingValue,
    TileBlockers, TileDetail, TileDetails, TileFlags, TileMeasure, TileMultipliers, column_counts,
    push_multiplier,
};
pub use mod_view::{ModPanelLabels, measure_mod_select};
pub use score_card::{ScoreItem, ScoreMenu};
pub use search_edit::SearchMeasure;
pub use view::{DetailLabels, SongSelectLabels, SongSelectView};

/// A loaded thumbnail of a set row, as the draw side resolved it (ADR-0127).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowThumb {
    /// Tells thumbnails apart for the fade-in.
    pub handle: slam_render::upload::TextureHandle,
    pub region: slam_render::atlas::AtlasRegion,
}

/// The thumbnails of the rows in view, for [`SongSelectView::push`].
#[derive(Clone, Copy, Debug)]
pub struct Thumbs<'a> {
    /// Whether the rows reserve room for thumbnails: when not, the old layout.
    pub enabled: bool,
    /// The thumbnails cover the whole set plate instead of sitting left of the text
    /// (ADR-0174).
    pub full: bool,
    /// By snapshot row (`SongSelectSnapshot::rows`); `None` where not loaded (yet).
    pub rows: &'a [Option<RowThumb>],
    /// The frame's time, for the fade-in.
    pub now_ns: u64,
    /// The logo's images, for the corner logo (ADR-0186).
    pub logo: Option<&'a crate::menu::LogoArt>,
}

impl Thumbs<'_> {
    /// No thumbnails: rows as they were before ADR-0127.
    pub const OFF: Thumbs<'static> = Thumbs {
        enabled: false,
        full: false,
        rows: &[],
        now_ns: 0,
        logo: None,
    };
}

/// The sets to show, built by the application from the library. Immutable once built;
/// shared as `Arc<SongList>` and replaced wholesale when the library changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongList {
    pub sets: Vec<SetRow>,
}

/// A set as the list shows it: its artist, title and creator are the first difficulty's.
#[derive(Clone, Debug, PartialEq)]
pub struct SetRow {
    /// Opaque identity chosen by the application; the selection follows it across
    /// [`SongSelect::set_list`].
    pub key: u64,
    /// The artist and title as shown: in the beatmap's own script when the player prefers
    /// it and the beatmap has it, else romanised (ADR-0315).
    pub artist: String,
    pub title: String,
    pub creator: String,
    /// The romanised artist and title where `artist` and `title` show the beatmap's own
    /// script, else empty: the list is sorted and grouped by the romanised ones, like
    /// lazer's, whichever is shown ([`SetRow::sort_artist`]).
    pub artist_romanised: String,
    pub title_romanised: String,
    /// The best local rank over the set's difficulties, as [`ScoreRow::rank`] names it
    /// (`S`, `SH`, `A`...), padded with zeros; all zero when the set was not played.
    pub best_rank: [u8; 2],
    pub difficulties: Vec<DifficultyRow>,
}

impl SetRow {
    /// The artist the list is sorted and grouped by: the romanised one.
    pub fn sort_artist(&self) -> &str {
        if self.artist_romanised.is_empty() {
            &self.artist
        } else {
            &self.artist_romanised
        }
    }

    /// The title the list is sorted by: the romanised one.
    pub fn sort_title(&self) -> &str {
        if self.title_romanised.is_empty() {
            &self.title
        } else {
            &self.title_romanised
        }
    }
}

/// A difficulty: its name and what the search checks it against (ADR-0099).
#[derive(Clone, Debug, PartialEq)]
pub struct DifficultyRow {
    pub version: String,
    /// The beatmap's `Source`, as written (the screen before play shows it, ADR-0190).
    pub source: String,
    /// The difficulty's own text fields, lowercased.
    pub search: SearchFields,
    pub approach_rate: f32,
    pub circle_size: f32,
    pub overall_difficulty: f32,
    pub drain_rate: f32,
    /// `BeatmapID`, -1 for none.
    pub beatmap_id: i32,
    /// `BeatmapSetID`, -1 for none.
    pub beatmap_set_id: i32,
    /// Opaque identity chosen by the application; the selected difficulty follows it
    /// across [`SongSelect::set_list`] when the order within a set changes (0: none).
    pub key: u64,
    /// The star rating shown: with the selected mods once calculated, else without mods;
    /// `None` until calculated (ADR-0134, ADR-0151).
    pub stars: Option<f32>,
    /// The pp of an SS, from the same calculation as [`DifficultyRow::stars`] (ADR-0151).
    pub pp: Option<f32>,
    /// The star rating without mods, for the mod panel's before and after (ADR-0242);
    /// `None` until calculated.
    pub nomod_stars: Option<f32>,
}

impl DifficultyRow {
    /// A difficulty named `source.difficulty` with the fields of `source`, the default
    /// difficulty settings (5) and no online IDs. Allocates.
    pub fn new(source: SearchSource<'_>) -> DifficultyRow {
        DifficultyRow {
            version: source.difficulty.to_owned(),
            source: source.source.to_owned(),
            search: SearchFields::new(source),
            approach_rate: 5.0,
            circle_size: 5.0,
            overall_difficulty: 5.0,
            drain_rate: 5.0,
            beatmap_id: -1,
            beatmap_set_id: -1,
            key: 0,
            stars: None,
            pp: None,
            nomod_stars: None,
        }
    }
}

/// What the screen shows besides the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SongSelectStatus {
    /// No songs folder was given.
    #[default]
    NoFolder,
    /// The folder is being scanned; `sets` found so far.
    Scanning {
        sets: usize,
    },
    Ready,
    Failed,
    /// A difficulty is being loaded to play: only Back is accepted.
    Loading,
}

/// What the screen understands; the application turns keys and mouse events into these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SongSelectInput {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Activate,
    /// Escape: clears the query, or, with none, leaves the screen.
    Back,
    /// F1: opens the mod select panel (and closes it).
    ToggleMods,
    /// F2: selects a random set.
    Random,
    /// F3: the footer's options.
    Options,
    /// Backspace: erases the last character of the query, or, with none, deselects every
    /// mod.
    DeselectMods,
    /// A mod hotkey: the tile `index` of `column` of the mod select panel. The application
    /// maps its key rows to the columns that have hotkeys.
    ModHotkey {
        column: usize,
        index: usize,
    },
    /// Tab: opens or closes the settings of a mod while the mod select is open (ADR-0242).
    ToggleCustomisation,
    /// Ctrl+F: puts the mod search in focus while the mod select is open (ADR-0242).
    Find,
    /// Delete: resets the selected row of the expanded settings panel to its default.
    ResetSetting,
    /// Space: like Activate in the expanded settings panel, nothing elsewhere. Typed text
    /// arrives as [`SongSelectInput::Type`] instead.
    Space,
    /// A typed character: appended to the search query. Control characters are ignored,
    /// and so is a space on an empty query. Nothing happens while the mod panel is open
    /// (letters are mod hotkeys then) or a difficulty is loading.
    Type(char),
    /// A key repeat of Backspace: erases the last character of the query, nothing else.
    Erase,
    /// Ctrl+Backspace (and its key repeat): erases the last word of the query.
    EraseWord,
    /// An editing key of the search (Ctrl+A, Home and End with Shift, Delete, Ctrl with the
    /// arrows), as the settings' text boxes have them.
    Edit(EditKey),
    /// Ctrl+C and Ctrl+X in the search.
    Copy,
    Cut,
    /// Wheel: positive `lines` scroll towards the end of the list. Selection stays.
    Scroll {
        lines: f32,
    },
    PointerMove {
        x: f32,
        y: f32,
    },
    /// The menu key or Shift+F10: the menu of the score the pointer rests on.
    ScoreMenu,
    /// The primary button went down: starts a click or a drag of the list.
    PointerPress {
        x: f32,
        y: f32,
    },
    /// The primary button was released: clicks what was pressed unless the press dragged
    /// the list, and ends a slider drag in the settings panel.
    PointerRelease,
    /// The secondary button went down: opens the settings of a mod tile or the menu of a
    /// score; over the list it scrolls to where it is pressed (ADR-0325), until
    /// [`SongSelect::release_secondary`].
    SecondaryPress {
        x: f32,
        y: f32,
    },
}

/// What the screen asks the application to do; indices are into the current list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SongSelectAction {
    Play {
        set: usize,
        difficulty: usize,
    },
    Back,
    /// The footer's options (F3): the application opens its settings for the screen.
    Options,
    /// The mod select panel toggled a tile; the application resolves the new selection and
    /// writes the flags back through [`SongSelect::mods_mut`].
    ToggleMod {
        column: usize,
        index: usize,
    },
    /// Deselect every mod.
    DeselectMods,
    /// The settings panel changed row `row` (an index into the rows the application gave
    /// [`ModSelect::set_setting_rows`]).
    SetModSetting {
        row: usize,
        value: SettingValue,
    },
    /// The settings panel resets row `row` to its default.
    ResetModSetting {
        row: usize,
    },
    /// The preset at this position was clicked: select its mods.
    ApplyPreset(usize),
    /// The preset at this position is to go (its menu's Delete was held).
    RemovePreset(usize),
    /// The save form's Save: keep the selected mods as a preset, or change the preset the
    /// form edits ([`ModSelect::save_form`]).
    PinPreset,
    /// The preset's menu: drop its skin (ADR-0242).
    RemovePresetSkin(usize),
    /// The preset's menu: give it the selected mods.
    UpdatePreset(usize),
    /// The settings of a mod tile were asked for (its gear, a right click, Tab): select the
    /// mod if it is not, give its rows and open them under the tile (ADR-0242).
    ModSettings {
        column: usize,
        index: usize,
    },
    /// The mod select's "random mods" (ADR-0242): select a random set among the tiles the
    /// search shows.
    RandomMods,
    /// The "choose folder" button was used: the application shows its folder picker.
    ChooseFolder,
    /// A listed local score was clicked: the application shows its results.
    OpenScore {
        row: ScoreRow,
    },
    /// A score's menu: select its mods, at the speed it was played where the record says.
    UseScoreMods {
        mods: ScoreMods,
        rate: Option<f32>,
    },
    /// A score's menu: show its replay's file.
    ShowScoreReplay {
        row: ScoreRow,
    },
    /// The filter row's sort, group, collection or star range changed: the application saves
    /// [`SongSelect::filter_choice`].
    FiltersChanged,
}

/// One row of the flat column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Set(usize),
    Difficulty { set: usize, difficulty: usize },
}

/// What a press went down on; the release clicks it if the pointer is still over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    Row(Row),
    ChooseFolder,
    /// A listed local score, by position.
    Score(usize),
}

/// [`Pressed`] by keys instead of indices, which a replaced list shuffles.
#[derive(Clone, Copy)]
enum PressedKeys {
    Set(u64),
    Difficulty(u64, u64),
    ChooseFolder,
    Score,
}

/// Where the list, status line and hint are (a panel on the right of the window) and the
/// beatmap's info panel (on the left). A pure function of the window size and theme,
/// shared by hit testing (update) and drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongSelectLayout {
    /// Status line at the top of the list panel: the search line's place (ADR-0177).
    pub header: Rect,
    /// The content of the info panel on the left: the selected difficulty's statistics
    /// and local scores (ADR-0067, ADR-0125). Ends above the hint row, whose left end shows
    /// the selected mods.
    pub info: Rect,
    /// The search line between the status line and the list.
    pub search: Rect,
    /// The window the search text shows in: right of the magnifier, left of the count.
    pub search_text: Rect,
    /// The sort, group, collection and star range boxes under the search line (#456).
    pub filters: FilterLayout,
    /// The rows' area; row 0 is at its top when not scrolled.
    pub list: Rect,
    /// Where the refused play's message shows, above the footer; the key hints gave way
    /// to the footer (ADR-0175).
    pub hint: Rect,
    /// The footer bar (ADR-0175); the content stands above it.
    pub footer: FooterLayout,
    /// The beating logo in the bottom right corner (ADR-0186): its centre and size.
    pub logo_centre: [f32; 2],
    pub logo_size: f32,
    /// The "choose folder" button: the list's second row, below the empty-list text.
    pub choose_folder: Rect,
    /// The mod select panel.
    pub mods: ModSelectLayout,
    /// How many rows the beatmap card's chips take (1 or 2) and where the cards' parts are
    /// for it; the scores card follows the beatmap card's height.
    pub chip_rows: usize,
    /// Where the info panel's parts are, before leaning; hit testing of the local scores.
    pub info_parts: info_panel::InfoLayout,
    /// How far the info panel's wedges reach past their content, in pixels.
    pub info_inset: f32,
    /// Pitch of a set row in theme reference pixels: plate and gap (ADR-0149).
    pub set_pitch: f32,
    /// Pitch of a difficulty row in theme reference pixels.
    pub difficulty_pitch: f32,
    /// Gap between rows in theme reference pixels.
    pub gap: f32,
    /// Extra left offset of difficulty rows.
    pub indent: f32,
    /// Pixels per reference unit.
    pub scale: f32,
    /// Strength of the rows' arc (ADR-0172): 1 is lazer's, 0 a straight column.
    pub curve: f32,
    /// The window's right edge: the rows' plates run past it, as lazer's.
    pub window_right: f32,
    /// The strip at the window's right edge where the list's scrollbar answers
    /// (ADR-0174).
    pub scrollbar: Rect,
    /// The shortest the scrollbar's thumb gets, pixels.
    pub scrollbar_min_thumb: f32,
    /// Row pitches (ADR-0237).
    pub pitches: RowPitches,
    /// The arc's curvature per reference unit, its centre's y and the cards' skew (radians).
    pub arc_coefficient: f32,
    pub arc_centre: f32,
    pub skew: f32,
    /// How far the open set and a difficulty lie left of the arc, and a card's width, pixels.
    pub open_lift: f32,
    pub difficulty_lift: f32,
    pub card_width: f32,
    /// The list's fade at its top and bottom: y where it is transparent and where opaque.
    pub fade_top: [f32; 2],
    pub fade_bottom: [f32; 2],
    /// How far a card's glow and shadow reach past it, pixels.
    pub glow_reach: f32,
    /// The band the list is cut to: under the filter row's shadow, above the footer.
    pub clip: [f32; 2],
}

/// How much of the mockup's left margin the left column keeps: the cards stand closer to the
/// window's edge (kept here, the theme token is the mockup's own).
const INFO_LEFT_PART: f32 = 0.5;

/// How much wider than the mockup's the left column is, where the list leaves room: the
/// mockup's 560 px looks narrow next to the list at our scale.
const INFO_WIDTH_FACTOR: f32 = 1.2;

/// How far the filter row's boxes may give way, as a part of the mockup's widths.
const FILTER_LEAST_PART: f32 = 1.15;

impl SongSelectLayout {
    /// The layout with the mod select panel showing only the columns of `columns` that have
    /// mods (ADR-0152).
    /// The layout with the beatmap card's chips in `rows` rows (measured with
    /// [`measure_chip_rows`]), the scores card where that puts it.
    pub fn with_chip_rows(mut self, rows: usize, theme: &Theme) -> SongSelectLayout {
        self.chip_rows = rows.clamp(1, 2);
        self.info_parts = info_panel::InfoLayout::new(
            &self.info,
            &theme.song_select(),
            self.scale,
            self.chip_rows,
        );
        self
    }

    pub fn with_mod_columns(mut self, columns: &ModColumns) -> SongSelectLayout {
        self.mods.place(mod_select::column_counts(columns));
        self
    }

    pub fn new(width: f32, height: f32, theme: &Theme) -> SongSelectLayout {
        // The screen's own scale (ADR-0237), whichever theme the caller has.
        let theme = &theme.song_select();
        let scale = theme.scale(height);
        let m = &theme.song_mock;
        let margin = theme.song_margin * scale;
        // The mockup's y values include its 44 px toolbar, which the layout keeps clear of
        // (the toolbar's own height only matters when it is taller than the mockup's).
        let top_of = |mock_y: f32| mock_y.max(theme.toolbar_extent() + m.toolbar_gap) * scale;
        let footer = FooterLayout::new(width, height, theme);
        // On a narrow or enlarged window the list keeps to the right of this much of the left
        // (the mockup's own 1920 px leave it 41 %).
        let least_x = width * LIST_LEFT_LIMIT;
        let over = (m.arc_reach * scale - height * LIST_MOST_REACH).max(0.0);
        let list_x = (width - m.arc_reach * scale + over).max(least_x + m.open_lift * scale);
        // The leftmost the cards reach (the open set), where the panel on the left ends.
        let list_left = list_x - m.open_lift * scale;
        let search_x = (width - m.search_reach * scale + over).max(least_x);
        let panel = width - m.search_right * scale - search_x;
        let hint_height = theme.song_detail_size * scale * 1.5;
        let header = Rect {
            x: search_x,
            y: top_of(m.content_top),
            width: panel,
            height: m.search_height * scale,
        };
        // The content ends a half margin above the footer, which takes the bottom margin's
        // place.
        let content_bottom = footer.bar.y - margin / 2.0;
        let hint = Rect {
            x: search_x,
            y: content_bottom - hint_height,
            width: panel,
            height: hint_height,
        };
        let gap = m.set_gap;
        // The user's heights scale the mockup's plates, not the gaps.
        let (set_factor, difficulty_factor) =
            (theme.song_set_factor(), theme.song_difficulty_factor());
        let pitches = RowPitches {
            set: m.set_height * set_factor + m.set_gap,
            open: m.open_height * set_factor + m.open_gap,
            difficulty: m.difficulty_height * difficulty_factor + m.difficulty_gap,
            set_gap: m.set_gap,
            open_gap: m.open_gap,
            difficulty_gap: m.difficulty_gap,
            tail: m.tail,
        };
        // The user's heights (`song_select.set_height`, 72 by default) scale the plates.
        let set_pitch = pitches.set;
        // The left column: the mockup's width, held off the cards (ADR-0168: the user's
        // multiplier comes on top).
        let info_x = m.info_left * INFO_LEFT_PART * scale;
        let info_y = top_of(m.content_top);
        let wanted = m.info_width * scale;
        let info = Rect {
            x: info_x,
            y: info_y,
            width: (wanted * theme.song_info_width_mult * INFO_WIDTH_FACTOR)
                .min(list_left.min(search_x) - info_x - m.search_pad * scale * 1.5)
                .max(0.0),
            height: (content_bottom - info_y).max(0.0),
        };
        let search = Rect {
            x: search_x,
            y: header.y,
            width: panel,
            height: header.height,
        };
        let search_text =
            search_edit::text_window(&search, theme, scale, m.search_count_room * scale);
        let row = Rect {
            x: search_x,
            y: search.y + search.height + m.filter_margin * scale,
            width: panel,
            height: m.filter_height * scale,
        };
        // The boxes may shrink to this part of the mockup's widths; when they and the star
        // range's least width do not fit the row, the range wraps to a second line (the
        // row's height and gap come under it).
        let least = m.filter_widths.map(|w| w * FILTER_LEAST_PART * scale);
        let wrapped = least.iter().sum::<f32>() + 3.0 * m.filter_gap * scale + m.range_min * scale
            > row.width;
        let filters = FilterLayout::new(
            row,
            m.filter_gap * scale,
            m.filter_widths.map(|w| w * scale),
            m.range_min * scale,
            m.range_handle * scale / 2.0,
            m.range_label * scale,
            scale,
            height,
        )
        .with_wrap(wrapped, least, m.filter_widths.map(|w| w * scale))
        // The star range's plate runs on past the window's edge as the search line's does.
        .with_bleed(
            width - (row.x + row.width) + 2.0 * m.search_radius * scale,
            m.filter_widths.map(|w| w * scale),
        );
        // A taller toolbar pushes the search and filter rows down (and a wrapped row has a
        // second line): the list, its fades and its scrollbar go down with them, so the
        // cards never overlap the rows.
        let push = (filters.bottom() + m.filter_margin * scale - top_of(m.list_top)).max(0.0);
        let below = |mock_y: f32| top_of(mock_y) + push;
        let top = below(m.list_top);
        let list = Rect {
            x: list_x,
            y: top,
            width: width - list_x,
            height: (footer.bar.y - top).max(0.0),
        };
        let choose_folder = Rect {
            x: list_x,
            y: list.y + set_pitch * scale,
            width: list.width,
            height: m.set_height * set_factor * scale,
        };
        let logo_size = m.logo_size * scale;
        let off = m.logo_off * scale;
        let logo_centre = [
            width + off - logo_size / 2.0,
            height + off - logo_size / 2.0,
        ];
        SongSelectLayout {
            header,
            info,
            search,
            search_text,
            filters,
            list,
            hint,
            footer,
            logo_centre,
            logo_size,
            choose_folder,
            mods: ModSelectLayout::new(width, height, theme),
            info_parts: info_panel::InfoLayout::new(&info, theme, scale, 1),
            chip_rows: 1,
            info_inset: margin / 2.0,
            set_pitch,
            difficulty_pitch: pitches.difficulty,
            pitches,
            gap,
            indent: 0.0,
            scale,
            curve: theme.song_curve,
            arc_coefficient: m.arc_curvature / crate::theme::typography::units(1.0),
            arc_centre: top_of(m.arc_centre),
            skew: m.skew_degrees.to_radians(),
            open_lift: m.open_lift * scale,
            difficulty_lift: m.difficulty_lift * scale,
            card_width: m.card_width * scale,
            fade_top: [below(m.fade_top[0]), below(m.fade_top[1])],
            fade_bottom: [
                footer.bar.y - (m.fade_bottom[1] - m.fade_bottom[0]) * scale,
                footer.bar.y,
            ],
            glow_reach: m.glow_reach * scale,
            clip: [below(m.fade_top[0]), footer.bar.y],
            window_right: width,
            scrollbar: Rect {
                x: width - (m.bar_right + m.bar_width) * scale,
                y: below(m.list_top + m.scrollbar_inset),
                width: m.bar_width * scale,
                height: (footer.bar.y - below(m.list_top + m.scrollbar_inset) - 20.0 * scale)
                    .max(0.0),
            },
            scrollbar_min_thumb: theme.scrollbar_min_thumb * scale,
        }
    }

    /// How far right a row centred at height `y` sits on the arc lazer's carousel follows
    /// (ADR-0172): none at the middle of the list, about a sixth of its half height at its
    /// ends, times the curve's strength.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Carousel/Carousel.cs (offsetX)
    pub fn arc_x(&self, y: f32) -> f32 {
        if self.curve <= 0.0 || self.scale <= 0.0 {
            return 0.0;
        }
        let d = (y - self.arc_centre) / self.scale;
        self.arc_coefficient * d * d * self.scale * self.curve
    }

    /// The left of a card's centre line: where the card centred at `y` stands on the arc,
    /// its lift off it for the open set (`open`) or a difficulty (ADR-0237).
    pub fn card_left(&self, y: f32, row: Row) -> f32 {
        let lift = match row {
            Row::Set(_) => 0.0,
            Row::Difficulty { .. } => self.difficulty_lift,
        };
        self.list.x + self.arc_x(y) - lift
    }

    /// How opaque a card at `top`, `height` tall, is on the list's mask (ADR-0237): the
    /// mockup's mask is clear above its top band and opaque below it, so a card is as opaque
    /// as its lower edge is far into that band; at the footer the cards fade out by their
    /// middle. (The list is also cut to [`SongSelectLayout::clip`], which is what keeps it
    /// off the search and filter rows.)
    pub fn edge_alpha(&self, top: f32, height: f32) -> f32 {
        let ramp =
            |v: f32, from: f32, to: f32| ((v - from) / (to - from).max(1e-3)).clamp(0.0, 1.0);
        let up = ramp(top + height, self.fade_top[0], self.fade_top[1]);
        let down = 1.0
            - ramp(
                top + height / 2.0,
                self.fade_bottom[0],
                self.fade_bottom[1] + self.glow_reach,
            );
        up * down
    }

    /// How far left a card's edge at `y` lies from its centre line, for the card centred at
    /// `centre_y`: the card leans to the right at the top.
    pub fn skew_shift(&self, y: f32, centre_y: f32) -> f32 {
        (centre_y - y) * self.skew.tan()
    }

    /// Whether the "choose folder" button contains the point.
    pub fn over_choose_folder(&self, x: f32, y: f32) -> bool {
        self.choose_folder.contains(x, y)
    }

    /// The list area's height in theme reference pixels, the unit of the scroll.
    pub fn viewport(&self) -> f32 {
        self.list.height / self.scale
    }

    /// The rows of `filter` with the visible set at position `selected_set` expanded.
    pub fn geometry(&self, filter: &SongFilter, selected_set: usize) -> RowGeometry {
        RowGeometry::new(self.pitches, filter, selected_set)
    }

    /// The most rows the list area can show at once: as many as the shorter pitch fits.
    pub fn viewport_rows(&self) -> f32 {
        self.viewport() / self.set_pitch.min(self.difficulty_pitch).max(1.0)
    }

    /// Top of row `index` in physical pixels when the list is scrolled by `scroll`
    /// reference pixels.
    pub fn row_y(&self, geometry: &RowGeometry, index: usize, scroll: f32) -> f32 {
        self.list.y + (geometry.top(index) - scroll) * self.scale
    }

    /// Height of row `index`'s plate in physical pixels.
    pub fn plate_height(&self, geometry: &RowGeometry, index: usize) -> f32 {
        geometry.plate(index) * self.scale
    }

    /// Flat indices of the rows that touch the list area.
    pub fn visible_rows(&self, geometry: &RowGeometry, scroll: f32) -> Range<usize> {
        geometry.visible(scroll, self.viewport())
    }

    /// The row under the point, with the list scrolled by `scroll` reference pixels and the
    /// visible set at position `selected_set` expanded. The whole width of the list counts,
    /// whatever the row's shift (ADR-0149).
    pub fn row_at(
        &self,
        x: f32,
        y: f32,
        scroll: f32,
        filter: &SongFilter,
        selected_set: usize,
    ) -> Option<Row> {
        if !self.list.contains(self.list.x, y) {
            return None;
        }
        let geometry = self.geometry(filter, selected_set);
        let index = geometry.index_at((y - self.list.y) / self.scale + scroll)?;
        let row = filter.row(selected_set, index)?;
        // The card is skewed and lies on the arc (ADR-0237): its edge at this height is
        // where the lean and the arc put it, the open set left of the others.
        let top = self.list.y + (geometry.top(index) - scroll) * self.scale;
        let plate = geometry.plate(index) * self.scale;
        let centre = top + plate / 2.0;
        let at = y.clamp(top, top + plate);
        let lift = match row {
            Row::Set(set) if filter.set_position(set) == Some(selected_set) => self.open_lift,
            _ => 0.0,
        };
        let left = self.card_left(centre, row) - lift + self.skew_shift(at, centre);
        if !(left..=self.window_right).contains(&x) {
            return None;
        }
        Some(row)
    }
}

// Ported from osu!lazer 2026.1223.1: osu.Game/Graphics/Containers/OsuScrollContainer.cs
// (DistanceDecayOnAbsoluteScroll)
/// How quickly the list goes where the secondary button sent it, per millisecond.
const RACE_DECAY: f32 = 0.02;

/// The scroll `elapsed` nanoseconds on from `shown` towards `target` at [`RACE_DECAY`].
fn race(shown: f32, target: f32, elapsed: u64) -> f32 {
    let left = target - shown;
    if left.abs() <= SCROLL_LAND {
        return target;
    }
    shown + left * (1.0 - (-RACE_DECAY * elapsed as f32 / 1.0e6).exp())
}

/// The scrollbar of a list laid out as `geometry` in `layout`: the content is the rows'
/// height up to the furthest scroll, the view the list's height (reference pixels).
pub fn scrollbar_of(geometry: &RowGeometry, layout: &SongSelectLayout) -> Scrollbar {
    let view = layout.viewport();
    Scrollbar::new(
        layout.scrollbar,
        geometry.max_scroll(view) + view,
        view,
        layout.scrollbar_min_thumb,
    )
}

/// Time constant of the list's scroll easing (ADR-0121): about 95 % of the way in three.
pub const SCROLL_EASE_NS: f64 = 70_000_000.0;

/// The shown scroll `elapsed_ns` after `shown`, easing exponentially towards `target`;
/// within a thousandth of a row it lands.
pub fn ease_scroll(shown: f32, target: f32, elapsed_ns: u64) -> f32 {
    ease_scroll_within(shown, target, elapsed_ns, 1e-3)
}

/// [`ease_scroll`] that lands within `land` of `target`: the song list scrolls in reference
/// pixels (ADR-0149) and lands within a twentieth of one.
pub fn ease_scroll_within(shown: f32, target: f32, elapsed_ns: u64, land: f32) -> f32 {
    let keep = (-(elapsed_ns as f64) / SCROLL_EASE_NS).exp() as f32;
    let next = target + (shown - target) * keep;
    if (next - target).abs() < land {
        target
    } else {
        next
    }
}

/// How many rows the snapshot carries: more than the list area shows at any window size
/// (its height in reference pixels is the same at every size: about 13 difficulty rows
/// with the default theme, 19 at the shortest difficulty height the settings allow) plus
/// the rows cut at both ends. A theme with a taller area is cut to this many rows.
pub const MAX_VISIBLE_ROWS: usize = 24;

/// How far the list lands from its target, in reference pixels.
const SCROLL_LAND: f32 = 0.05;

/// Rows the snapshot also carries above and below those: the ones a set opening or closing
/// slides into view (ADR-0136).
pub const ROW_PAD: usize = 16;

/// All the rows the snapshot carries.
const WINDOW_ROWS: usize = MAX_VISIBLE_ROWS + 2 * ROW_PAD;

/// What the draw side needs; cloning copies an `Arc` and some fixed-size data, no
/// allocation.
#[derive(Clone, Debug)]
pub struct SongSelectSnapshot {
    pub list: Arc<SongList>,
    /// The selected `(set, difficulty)` as indices into the list, as
    /// [`SongSelect::selected`].
    pub selected: Option<(usize, usize)>,
    /// What the player typed, with the caret and selection in it and how far it is scrolled.
    pub query: SearchQuery,
    pub search_sel: Selection,
    pub search_scroll: f32,
    /// Rows of the flat column, filter applied.
    pub row_count: usize,
    /// Flat index of the first of `rows`.
    pub first_row: usize,
    /// Flat index of the first of `window`: up to [`ROW_PAD`] before `first_row`.
    window_start: usize,
    /// The rows from `window_start`: `rows` and up to [`ROW_PAD`] on either side.
    window: [Row; WINDOW_ROWS],
    /// Reference pixels scrolled off the top: where the list goes (ADR-0149).
    pub scroll: f32,
    /// Reference pixels scrolled off the top as shown, easing towards `scroll` (ADR-0121).
    pub shown_scroll: f32,
    /// Where the rows are.
    pub geometry: RowGeometry,
    pub hovered: Option<Row>,
    /// The pointer is over the "choose folder" button, which is shown.
    pub folder_hovered: bool,
    /// The pointer is over this listed local score.
    pub score_hovered: Option<usize>,
    /// The open menu of a listed score.
    pub score_menu: Option<ScoreMenu>,
    pub status: SongSelectStatus,
    /// The localised "scanning" message, made by the application; the view re-lays it
    /// out when the `Arc` changes (by identity).
    pub scanning_text: Arc<str>,
    /// Changes whenever the list is replaced; the view's row texts are valid for one
    /// generation.
    pub generation: u64,
    pub mods: ModSelectSnapshot,
    /// The selected difficulty's details, as [`SongSelect::set_details`] gave them.
    pub details: Option<BeatmapDetails>,
    /// How much the selection's glow flares with the music's beat, 0 to 1 (ADR-0167);
    /// `None` without a beat to follow, when it pulses with the clock.
    pub beat: Option<f32>,
    /// The corner logo (ADR-0186).
    pub logo: crate::menu::LogoSnapshot,
    /// The "no audio output" message takes the hints' place, as
    /// [`SongSelect::set_no_audio`] set it.
    pub no_audio: bool,
    /// The pointer, target pixels.
    pub pointer: [f32; 2],
    /// The scrollbar's thumb is held (ADR-0174).
    pub scrollbar_held: bool,
    /// The mod presets, as [`SongSelect::set_mod_presets`] gave them. The view lays them
    /// out again when the `Arc` changes (by identity).
    pub presets: Arc<[PresetEntry]>,
    /// The skin in use, as [`SongSelect::set_skin_in_use`] gave it: the save form shows it.
    pub skin_in_use: Option<Arc<str>>,
    /// The footer button under the pointer, and the one held down.
    pub footer_hover: Option<FooterButton>,
    pub footer_pressed: Option<FooterButton>,
    /// The preset the selected mods are, as [`SongSelect::set_current_preset`] gave it.
    pub current_preset: Option<usize>,
    /// The filter row: sort, group, collection, star range.
    pub filters: FilterSnapshot,
}

/// What a difficulty row shows beside its name (ADR-0151).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DifficultyInfo {
    /// The star rating, as before.
    #[default]
    Stars,
    /// The pp of an SS.
    Pp,
    /// Both.
    StarsAndPp,
}

impl DifficultyInfo {
    pub const ALL: [DifficultyInfo; 3] = [
        DifficultyInfo::Stars,
        DifficultyInfo::Pp,
        DifficultyInfo::StarsAndPp,
    ];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            DifficultyInfo::Stars => "stars",
            DifficultyInfo::Pp => "pp",
            DifficultyInfo::StarsAndPp => "stars_and_pp",
        }
    }

    pub fn from_name(name: &str) -> Option<DifficultyInfo> {
        DifficultyInfo::ALL.into_iter().find(|i| i.name() == name)
    }

    pub fn stars(self) -> bool {
        self != DifficultyInfo::Pp
    }

    pub fn pp(self) -> bool {
        self != DifficultyInfo::Stars
    }
}

/// Appends a star rating: "5.43" (ADR-0134); the pill draws the star before it as a shape,
/// as the interface fonts have no "★" (ADR-0136). Does not allocate once `text` has the room.
pub(crate) fn push_stars(text: &mut String, stars: f32) {
    use std::fmt::Write as _;
    // Writing to a `String` cannot fail.
    let _ = write!(text, "{stars:.2}");
}

/// Appends an SS performance, whole: "412pp", the suffix localised (ADR-0151). Does not
/// allocate once `text` has the room.
pub(crate) fn push_pp(text: &mut String, pp: f32, suffix: &str) {
    use std::fmt::Write as _;
    // Writing to a `String` cannot fail.
    let _ = write!(text, "{:.0}{suffix}", pp.max(0.0));
}

impl SongSelectSnapshot {
    /// The free part of the footer in a `width` × `height` window: from its last button to
    /// the corner logo. The key hints go there.
    pub fn footer_room(&self, width: f32, height: f32, theme: &Theme) -> Rect {
        let theme = theme.song_select();
        let layout = SongSelectLayout::new(width, height, &theme);
        let b = layout.footer.buttons();
        let end = [b.back, b.mods, b.random, b.options]
            .into_iter()
            .map(|r| r.x + r.width)
            .fold(0.0, f32::max);
        let gap = b.back.height / 2.0;
        let logo = layout.logo_centre[0] - layout.logo_size / 2.0;
        Rect {
            x: end + gap,
            y: b.back.y,
            width: (logo - end - 2.0 * gap).max(0.0),
            height: b.back.height,
        }
    }

    /// The star rating of the selected difficulty, if calculated (ADR-0134).
    pub fn selected_stars(&self) -> Option<f32> {
        let (set, difficulty) = self.selected?;
        self.list.sets.get(set)?.difficulties.get(difficulty)?.stars
    }
}

/// What the song select shows of the selected difficulty (ADR-0067), computed by the
/// application with the selected mods.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatmapDetails {
    pub circle_size: f32,
    pub approach_rate: f32,
    pub overall_difficulty: f32,
    pub drain_rate: f32,
    /// `None` until the file is read.
    pub stats: Option<DetailStats>,
    /// The beatmap's best local scores; `None` until read, or when there is no data folder
    /// (ADR-0125).
    pub scores: Option<LocalScores>,
}

/// How many local scores the song select lists.
pub const MAX_LOCAL_SCORES: usize = 10;

/// How many mod acronyms a listed score shows.
pub const MAX_SCORE_MODS: usize = 8;

/// A listed score's mods: acronyms of up to three ASCII letters, in the order saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScoreMods {
    acronyms: [[u8; 3]; MAX_SCORE_MODS],
    /// Each mod's own speed in hundredths, 0 where it has none of its own.
    rates: [u16; MAX_SCORE_MODS],
    len: u8,
}

impl ScoreMods {
    /// Keeps the first [`MAX_SCORE_MODS`] acronyms; letters past the third of one and
    /// non-ASCII characters are dropped.
    pub fn from_acronyms<'a>(acronyms: impl IntoIterator<Item = &'a str>) -> ScoreMods {
        let mut mods = ScoreMods::default();
        for acronym in acronyms.into_iter().take(MAX_SCORE_MODS) {
            let mut bytes = [0; 3];
            for (slot, b) in bytes.iter_mut().zip(acronym.bytes().filter(u8::is_ascii)) {
                *slot = b;
            }
            mods.acronyms[usize::from(mods.len)] = bytes;
            mods.len += 1;
        }
        mods
    }

    /// [`ScoreMods::from_acronyms`] with each mod's own speed, where it has one.
    pub fn from_rated<'a>(mods: impl IntoIterator<Item = (&'a str, Option<f64>)>) -> ScoreMods {
        let mut rates = [0; MAX_SCORE_MODS];
        let mut count = 0;
        let mut out = ScoreMods::from_acronyms(mods.into_iter().take(MAX_SCORE_MODS).map(
            |(acronym, rate)| {
                rates[count] = rate.map_or(0, |r| (r * 100.0).round().clamp(1.0, 9999.0) as u16);
                count += 1;
                acronym
            },
        ));
        out.rates = rates;
        out
    }

    /// Each mod's own speed, in the acronyms' order; `None` where it has none.
    pub fn rates(&self) -> impl Iterator<Item = Option<f64>> + '_ {
        self.rates[..usize::from(self.len)]
            .iter()
            .map(|&r| (r > 0).then(|| f64::from(r) / 100.0))
    }

    /// The acronyms.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.acronyms[..usize::from(self.len)].iter().map(|a| {
            let len = a.iter().position(|&b| b == 0).unwrap_or(3);
            std::str::from_utf8(&a[..len]).unwrap_or("")
        })
    }
}

/// The longest player name a listed score keeps, in bytes.
pub const MAX_PLAYER_BYTES: usize = 32;

/// A listed score's player name: UTF-8 of up to [`MAX_PLAYER_BYTES`] bytes, cut at a
/// character boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScorePlayer {
    guest: bool,
    bytes: [u8; MAX_PLAYER_BYTES],
    len: u8,
}

impl Default for ScorePlayer {
    fn default() -> Self {
        ScorePlayer::new("")
    }
}

impl ScorePlayer {
    pub fn new(name: &str) -> ScorePlayer {
        let mut end = name.len().min(MAX_PLAYER_BYTES);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        let mut bytes = [0; MAX_PLAYER_BYTES];
        bytes[..end].copy_from_slice(&name.as_bytes()[..end]);
        ScorePlayer {
            guest: false,
            bytes,
            len: end as u8,
        }
    }

    /// Only the local score reader knows which names are offline placeholders.
    pub fn local_guest(name: &str) -> ScorePlayer {
        ScorePlayer {
            guest: true,
            ..Self::new(name)
        }
    }

    pub fn display<'a>(&'a self, guest: &'a str) -> &'a str {
        if self.guest { guest } else { self.as_str() }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }
}

/// One listed local score, as the library thread reads it (ADR-0125). It carries what the
/// results of the score show, so that opening it needs no file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScoreRow {
    pub total_score: u64,
    /// 0..=1.
    pub accuracy: f64,
    pub max_combo: u32,
    /// The rank's letters as lazer names them (`XH`, `X`, `SH`, `S`, `A`...), padded with
    /// zeros.
    pub rank: [u8; 2],
    pub mods: ScoreMods,
    /// The score multiplier of the mods; 1 for none (shown after them when it is not).
    pub multiplier: f64,
    /// Unix milliseconds.
    pub date_ms: i64,
    /// Hits by kind, in [`crate::results::StatKind::ALL`] order.
    pub hits: [u32; crate::results::StatKind::COUNT],
    /// The hits of a perfect play by kind, in the same order; all zero when not known.
    pub maximums: [u32; crate::results::StatKind::COUNT],
    /// The highest possible combo; zero when not known.
    pub maximum_combo: u32,
    pub player: ScorePlayer,
}

/// What a listed score's card shows beyond the score itself; a value the record does not
/// have is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScoreExtra {
    /// The local calendar day (days from 1970-01-01) and minute of the day of the play.
    pub local: Option<(i64, u16)>,
    pub pp: Option<f32>,
    pub unstable_rate: Option<f32>,
    /// The speed the play ran at, 1 for normal.
    pub rate: Option<f32>,
    /// The record names a replay file.
    pub replay: bool,
}

/// The best local scores of a beatmap, best first; `None` rows come last.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LocalScores {
    pub rows: [Option<ScoreRow>; MAX_LOCAL_SCORES],
    /// What the cards show of each row, by the same position.
    pub extra: [ScoreExtra; MAX_LOCAL_SCORES],
}

/// The read part of [`BeatmapDetails`], at the mods' rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetailStats {
    /// Whole milliseconds.
    pub length_ms: u64,
    pub bpm_minimum: i32,
    pub bpm_maximum: i32,
    pub bpm_most_common: i32,
    pub circles: u32,
    pub sliders: u32,
    pub spinners: u32,
}

impl SongSelectSnapshot {
    /// The rows that are in or near the list area, from flat index `first_row`.
    pub fn rows(&self) -> &[Row] {
        let len = self.row_count.saturating_sub(self.first_row);
        let start = self.first_row - self.window_start;
        &self.window[start..start + len.min(MAX_VISIBLE_ROWS)]
    }

    /// The row at flat index `index`, if the snapshot carries it: [`rows`](Self::rows)
    /// and up to [`ROW_PAD`] rows on either side.
    pub fn row_at(&self, index: usize) -> Option<Row> {
        if index >= self.row_count {
            return None;
        }
        self.window
            .get(index.checked_sub(self.window_start)?)
            .copied()
    }
}

/// The screen's state on the update thread.
#[derive(Clone, Debug)]
pub struct SongSelect {
    list: Arc<SongList>,
    filter: SongFilter,
    query: SearchQuery,
    /// The caret, selection, measure, scroll and pointer of the search, whether it has the
    /// keys (the arrows, Home and End), what a copy left for the clipboard and whether
    /// Shift is held.
    search_field: search_edit::FieldState,
    search_focus: bool,
    clip_out: Option<SearchQuery>,
    shift_held: bool,
    /// Positions among the visible sets, and among the visible difficulties of that set.
    set: usize,
    difficulty: usize,
    /// Reference pixels scrolled off the top (ADR-0149).
    scroll: f32,
    /// The scroll shown: eases towards `scroll` (ADR-0121), and the rows under the pointer
    /// are those shown.
    shown: f32,
    /// When `shown` was last eased.
    shown_ns: u64,
    pointer: Option<(f32, f32)>,
    hovered: Option<Row>,
    /// The list was replaced under the pointer: find the row under it on the next tick.
    rehover: bool,
    folder_hovered: bool,
    /// The listed local score under the pointer.
    score_hovered: Option<usize>,
    /// The open menu of a listed score.
    score_menu: Option<ScoreMenu>,
    /// The keys of the last selection there was, to go back to after an empty list.
    kept_selection: Option<(u64, u64)>,
    /// The list dragged with the primary button and flung (ADR-0093).
    drag: ListDrag,
    /// What the held press went down on: the row, or the "choose folder" button.
    pressed: Option<Pressed>,
    status: SongSelectStatus,
    scanning_text: Arc<str>,
    generation: u64,
    mods: ModSelect,
    /// The list area's height in reference pixels at the last input or tick; centres the
    /// selection.
    viewport: f32,
    /// Set and difficulty pitches and the gap at the last input or tick, in reference
    /// pixels.
    pitches: RowPitches,
    details: Option<BeatmapDetails>,
    beat: Option<f32>,
    /// The corner logo and the time of its last tick (ADR-0186).
    logo: crate::menu::LogoMotion,
    logo_now_ns: u64,
    /// A play was refused for want of an audio output (#317).
    no_audio: bool,
    /// The secondary button holds the list to the pointer's height (ADR-0325), and the list
    /// has not arrived where that sent it yet.
    follows: bool,
    races: bool,
    /// The list's scrollbar being dragged (ADR-0174).
    bar: ScrollbarDrag,
    /// The mod presets the presets column shows (ADR-0242).
    presets: Arc<[PresetEntry]>,
    skin_in_use: Option<Arc<str>>,
    /// The selected mods are this preset already.
    current_preset: Option<usize>,
    footer_hover: Option<FooterButton>,
    footer_pressed: Option<FooterButton>,
    /// The state of the random choice of a set.
    random: u64,
    /// The filter row under the search line (#456).
    filters: FilterBar,
    /// A star handle was moved and the application not told yet: it is on release.
    filters_dirty: bool,
}

impl Default for SongSelect {
    fn default() -> SongSelect {
        SongSelect::new()
    }
}

/// Whether there is nothing to play and the folder can be chosen: an empty list that is
/// neither being scanned nor loading.
pub(crate) fn can_choose_folder(list: &SongList, status: SongSelectStatus) -> bool {
    list.sets.is_empty()
        && matches!(
            status,
            SongSelectStatus::NoFolder | SongSelectStatus::Failed | SongSelectStatus::Ready
        )
}

impl SongSelect {
    pub fn new() -> SongSelect {
        SongSelect {
            list: Arc::default(),
            filter: SongFilter::default(),
            query: SearchQuery::default(),
            search_field: search_edit::FieldState::default(),
            search_focus: false,
            clip_out: None,
            shift_held: false,
            set: 0,
            difficulty: 0,
            scroll: 0.0,
            shown: 0.0,
            shown_ns: 0,
            pointer: None,
            hovered: None,
            rehover: false,
            folder_hovered: false,
            score_hovered: None,
            score_menu: None,
            kept_selection: None,
            drag: ListDrag::default(),
            pressed: None,
            status: SongSelectStatus::default(),
            scanning_text: Arc::from(""),
            generation: 0,
            mods: ModSelect::default(),
            viewport: 600.0,
            pitches: RowPitches::uniform(75.0, 48.0, 3.0),
            details: None,
            beat: None,
            logo: crate::menu::LogoMotion::new(),
            logo_now_ns: 0,
            no_audio: false,
            bar: ScrollbarDrag::new(),
            presets: Arc::from([]),
            skin_in_use: None,
            current_preset: None,
            follows: false,
            races: false,
            footer_hover: None,
            footer_pressed: None,
            random: 0x9E37_79B9_7F4A_7C15,
            filters: FilterBar::default(),
            filters_dirty: false,
        }
    }

    /// Gives the presets column its presets (the first [`MAX_PRESETS`] show). Replace the
    /// `Arc` only when they change: the view lays the rows out again then.
    pub fn set_mod_presets(&mut self, presets: Arc<[PresetEntry]>) {
        let skins = presets
            .iter()
            .take(mod_select::MAX_PRESETS)
            .enumerate()
            .filter(|(_, p)| p.skin.is_some())
            .fold(0u16, |bits, (i, _)| bits | 1 << i);
        self.mods
            .set_presets(presets.len(), skins, self.current_preset);
        self.presets = presets;
    }

    /// Gives the save form the skin in use (`None`: the default skin, which a preset does
    /// not keep).
    pub fn set_skin_in_use(&mut self, skin: Option<Arc<str>>) {
        self.mods.set_skin_in_use(skin.is_some());
        self.skin_in_use = skin;
    }

    /// Tells the presets column which preset the selected mods are, if any.
    pub fn set_current_preset(&mut self, preset: Option<usize>) {
        self.current_preset = preset;
        let flow = *self.mods.flow();
        self.mods
            .set_presets(flow.presets, flow.preset_skins, preset);
    }

    /// The footer's buttons as the screen is laid out now.
    pub fn footer_buttons(&self, layout: &SongSelectLayout) -> FooterButtons {
        layout.footer.buttons()
    }

    /// The footer's part of the input (ADR-0175): returns whether it took the event, with
    /// what it asks for. Back works always; the rest not while a difficulty loads.
    fn footer_input(
        &mut self,
        input: SongSelectInput,
        layout: &SongSelectLayout,
    ) -> Option<Option<SongSelectAction>> {
        use SongSelectInput as I;
        let buttons = self.footer_buttons(layout);
        let loading = self.status == SongSelectStatus::Loading;
        let usable =
            |button: Option<FooterButton>| button.filter(|b| !loading || *b == FooterButton::Back);
        match input {
            I::PointerMove { x, y } => {
                self.footer_hover = usable(buttons.at(x, y));
                None
            }
            I::PointerPress { x, y } if buttons.on_bar(x, y) => {
                self.pointer = Some((x, y));
                self.footer_hover = usable(buttons.at(x, y));
                self.footer_pressed = self.footer_hover;
                self.drag.cancel();
                self.pressed = None;
                Some(None)
            }
            I::PointerRelease => {
                let pressed = self.footer_pressed.take()?;
                let [x, y] = self.pointer.map_or([f32::MIN; 2], |(x, y)| [x, y]);
                if buttons.at(x, y) != Some(pressed) {
                    return Some(None);
                }
                Some(match pressed {
                    FooterButton::Back if self.mods.is_open() => {
                        self.mods.close();
                        None
                    }
                    FooterButton::Back => Some(SongSelectAction::Back),
                    FooterButton::Mods => {
                        if self.mods.is_open() {
                            self.mods.close();
                        } else {
                            self.mods.open();
                        }
                        None
                    }
                    FooterButton::Random => {
                        self.measure(layout);
                        self.random_set();
                        self.drag.stop();
                        self.centre_selection();
                        self.clamp_scroll();
                        self.update_hover(layout);
                        None
                    }
                    FooterButton::Options => Some(SongSelectAction::Options),
                })
            }
            I::SecondaryPress { x, y } if buttons.on_bar(x, y) => Some(None),
            _ => None,
        }
    }

    /// Takes the animation lengths of `theme` for the corner logo (ADR-0210).
    pub fn set_logo_motion(&mut self, theme: &crate::theme::Theme) {
        self.logo.set_motion(theme);
    }

    /// Advances the corner logo to `now_ns` on the preview's `audio` (ADR-0186).
    pub fn tick_logo(&mut self, now_ns: u64, audio: &crate::menu::LogoAudio<'_>, effects: bool) {
        self.logo_now_ns = now_ns;
        self.logo.tick(now_ns, audio, effects);
    }

    /// Whether the corner logo is under `x`, `y`.
    fn over_logo(layout: &SongSelectLayout, x: f32, y: f32) -> bool {
        let (dx, dy) = (x - layout.logo_centre[0], y - layout.logo_centre[1]);
        dx * dx + dy * dy <= layout.logo_size * layout.logo_size / 4.0
    }

    /// Sets the beat the selection's glow follows for the next snapshots (ADR-0167).
    pub fn set_beat(&mut self, beat: Option<f32>) {
        self.beat = beat;
    }

    /// Sets the selected difficulty's details for the next snapshots.
    pub fn set_details(&mut self, details: Option<BeatmapDetails>) {
        self.details = details;
        self.check_score_menu();
    }

    /// The selected difficulty's statistics, if known.
    pub fn detail_stats(&self) -> Option<DetailStats> {
        self.details.as_ref().and_then(|d| d.stats)
    }

    /// Whether the screen says that nothing plays without an audio output: set when a play
    /// is refused for that, cleared when an output opens.
    pub fn set_no_audio(&mut self, no_audio: bool) {
        self.no_audio = no_audio;
    }

    pub fn status(&self) -> SongSelectStatus {
        self.status
    }

    pub fn set_status(&mut self, status: SongSelectStatus) {
        self.status = status;
    }

    /// Sets the "scanning" message shown while the status is `Scanning`. The application
    /// formats it off the update thread and keeps its own clone alive.
    pub fn set_scanning_text(&mut self, text: Arc<str>) {
        self.scanning_text = text;
    }

    /// The list shown.
    pub fn list(&self) -> &SongList {
        &self.list
    }

    /// What the player typed.
    pub fn query(&self) -> &SearchQuery {
        &self.query
    }

    /// The sets and difficulties that pass the query.
    pub fn filter(&self) -> &SongFilter {
        &self.filter
    }

    /// The flat index of the first row of the snapshot: the first one the shown scroll
    /// touches.
    pub fn first_row(&self) -> usize {
        let geometry = self.geometry();
        geometry
            .index_at(self.shown.max(0.0))
            .unwrap_or(0)
            .min(geometry.total)
    }

    /// Where the rows are, with the pitches of the last input or tick.
    pub fn geometry(&self) -> RowGeometry {
        RowGeometry::new(self.pitches, &self.filter, self.set)
    }

    /// Takes the list area's size and the row pitches from `layout`.
    fn measure(&mut self, layout: &SongSelectLayout) {
        self.viewport = layout.viewport();
        self.pitches = layout.pitches;
    }

    /// The row at flat index `index` of the filtered column (ADR-0127: the rows around the view).
    pub fn row_at_index(&self, index: usize) -> Option<Row> {
        self.filter.row(self.set, index)
    }

    /// The selected `(set, difficulty)` as indices into the list, if a set is visible.
    pub fn selected(&self) -> Option<(usize, usize)> {
        let set = self.filter.set_index(self.set)?;
        Some((set, self.filter.difficulty_index(self.set, self.difficulty)))
    }

    /// Selects the difficulty at these positions in the list, shown at once, unless the
    /// filters hide it. Whether it is selected. Does not allocate.
    pub fn select(&mut self, (set, difficulty): (usize, usize)) -> bool {
        let Some(at) = self.filter.set_position(set) else {
            return false;
        };
        let Some(difficulty) = self.filter.difficulty_position(at, difficulty) else {
            return false;
        };
        if (self.set, self.difficulty) != (at, difficulty) {
            self.set = at;
            self.difficulty = difficulty;
            self.centre_selection();
            self.shown = self.scroll;
        }
        true
    }

    /// The selected set's key and difficulty's key, which stay with them when a published
    /// list reorders them (ADR-0135); a difficulty without a key counts by position. Does
    /// not allocate.
    pub fn selected_keys(&self) -> Option<(u64, u64)> {
        let (set, difficulty) = self.selected()?;
        let set = self.list.sets.get(set)?;
        let key = set.difficulties.get(difficulty)?.key;
        Some((
            set.key,
            if key == 0 {
                (1 << 63) | difficulty as u64
            } else {
                key
            },
        ))
    }

    /// The [`DifficultyRow::key`] of the selected difficulty.
    fn selected_difficulty_key(&self) -> Option<u64> {
        let (set, difficulty) = self.selected()?;
        Some(self.list.sets.get(set)?.difficulties.get(difficulty)?.key)
    }

    /// Where the player is looking: the key of the first set in view and how many rows
    /// the view holds, an upper bound of the sets in it. The star thread calculates these
    /// sets first (ADR-0134). `None` without sets. Does not allocate.
    pub fn view_focus(&self) -> Option<(u64, usize)> {
        let row = self.filter.row(self.set, self.first_row())?;
        let (Row::Set(set) | Row::Difficulty { set, .. }) = row;
        let key = self.list.sets.get(set)?.key;
        let rows = self.viewport / self.pitches.set.min(self.pitches.difficulty).max(1.0);
        Some((key, rows.ceil() as usize + 1))
    }

    /// Replaces the list, keeping the selected set by its key when it is still visible
    /// (the difficulty position is clamped), else the selection stays at the same position.
    /// The query stays: `filter` is the buffers for the new list ([`SongFilter::for_list`]),
    /// made off the update thread. Returns the filter it replaces, for the caller to free
    /// off the update thread too.
    pub fn set_list(&mut self, list: Arc<SongList>, filter: SongFilter) -> SongFilter {
        self.replace_list(list, filter, false)
    }

    /// Like [`SongSelect::set_list`] for the same library republished with new details
    /// (star ratings reorder the difficulties, ADR-0135): the view stays where it is, with
    /// no scroll to the selection, and the row under the pointer is found again on the next
    /// tick instead of being forgotten.
    pub fn refresh_list(&mut self, list: Arc<SongList>, filter: SongFilter) -> SongFilter {
        self.replace_list(list, filter, true)
    }

    fn replace_list(
        &mut self,
        list: Arc<SongList>,
        filter: SongFilter,
        keep_view: bool,
    ) -> SongFilter {
        let key = self
            .selected()
            .and_then(|(set, _)| self.list.sets.get(set))
            .map(|s| s.key);
        let difficulty_key = self.selected_difficulty_key();
        let pressed_keys = self.pressed_keys();
        let old = std::mem::replace(&mut self.filter, filter);
        self.list = list;
        self.filter
            .apply_with(&self.list, &self.query, &self.filters.rules());
        let found = key
            .and_then(|key| self.list.sets.iter().position(|s| s.key == key))
            .and_then(|index| self.filter.set_position(index));
        self.set = found.unwrap_or(self.set);
        self.generation += 1;
        self.set = self.set.min(self.filter.set_count().saturating_sub(1));
        self.difficulty = self
            .difficulty
            .min(self.filter.difficulty_count(self.set).saturating_sub(1));
        // The same set with its difficulties in another order (ADR-0134): the selection
        // stays on its difficulty, not on its position.
        if found.is_some()
            && let Some(wanted) = difficulty_key.filter(|key| *key != 0)
            && let Some(set) = self
                .filter
                .set_index(self.set)
                .and_then(|s| self.list.sets.get(s))
            && let Some(position) = set
                .difficulties
                .iter()
                .position(|d| d.key == wanted)
                .and_then(|index| self.filter.difficulty_position(self.set, index))
        {
            self.difficulty = position;
        }
        self.pressed = self.remap_pressed(pressed_keys);
        if keep_view {
            self.rehover = true;
            self.clamp_scroll();
        } else {
            self.hovered = None;
            self.clamp_scroll();
            self.centre_selection();
        }
        old
    }

    /// The keys of the row being pressed, to find it again in a replaced list.
    fn pressed_keys(&self) -> Option<PressedKeys> {
        match self.pressed? {
            Pressed::ChooseFolder => Some(PressedKeys::ChooseFolder),
            Pressed::Score(_) => Some(PressedKeys::Score),
            Pressed::Row(Row::Set(set)) => Some(PressedKeys::Set(self.list.sets.get(set)?.key)),
            Pressed::Row(Row::Difficulty { set, difficulty }) => {
                let set = self.list.sets.get(set)?;
                Some(PressedKeys::Difficulty(
                    set.key,
                    set.difficulties.get(difficulty)?.key,
                ))
            }
        }
    }

    /// The pressed row in the (already replaced) list by its keys; `None` when it is gone
    /// or has no key to find it by, so the release clicks nothing.
    fn remap_pressed(&self, keys: Option<PressedKeys>) -> Option<Pressed> {
        match keys? {
            PressedKeys::ChooseFolder | PressedKeys::Score => self.pressed,
            PressedKeys::Set(key) => {
                let set = self.list.sets.iter().position(|s| s.key == key)?;
                Some(Pressed::Row(Row::Set(set)))
            }
            PressedKeys::Difficulty(set_key, key) => {
                if key == 0 {
                    return None;
                }
                let set = self.list.sets.iter().position(|s| s.key == set_key)?;
                let difficulty = self.list.sets[set]
                    .difficulties
                    .iter()
                    .position(|d| d.key == key)?;
                Some(Pressed::Row(Row::Difficulty { set, difficulty }))
            }
        }
    }

    /// Filters the list again after the query changed. The selection stays on its
    /// difficulty if that is still visible, else moves to the first visible difficulty of
    /// its set, else to the first visible set.
    fn refilter(&mut self) {
        // The last real selection outlives a query that lists nothing.
        if let Some(keys) = self.selected_keys() {
            self.kept_selection = Some(keys);
        }
        let before = self
            .selected()
            .or_else(|| self.kept_selection.and_then(|keys| self.locate(keys)));
        self.filter
            .apply_with(&self.list, &self.query, &self.filters.rules());
        let (set, difficulty) = before
            .and_then(|(set, difficulty)| {
                let set = self.filter.set_position(set)?;
                let difficulty = self.filter.difficulty_position(set, difficulty);
                Some((set, difficulty.unwrap_or(0)))
            })
            .unwrap_or((0, 0));
        self.set = set;
        self.difficulty = difficulty;
        self.hovered = None;
        self.clamp_scroll();
        self.centre_selection();
    }

    /// Where the set and difficulty of [`SongSelect::selected_keys`] are in the list.
    fn locate(&self, (set_key, difficulty_key): (u64, u64)) -> Option<(usize, usize)> {
        let set = self.list.sets.iter().position(|s| s.key == set_key)?;
        let difficulties = &self.list.sets.get(set)?.difficulties;
        let difficulty = if difficulty_key >> 63 == 1 {
            (difficulty_key & !(1 << 63)) as usize
        } else {
            difficulties
                .iter()
                .position(|d| d.key == difficulty_key)
                .unwrap_or(0)
        };
        Some((set, difficulty))
    }

    /// Appends a typed character to the query.
    fn type_char(&mut self, c: char) {
        if self.push_typed(c) {
            self.refilter();
        }
    }

    /// Types a character in place of the selection of the query without filtering again;
    /// returns whether it changed.
    fn push_typed(&mut self, c: char) -> bool {
        if c.is_control() {
            return false;
        }
        let c = if c.is_whitespace() { ' ' } else { c };
        if c == ' ' && self.query.is_empty() {
            return false;
        }
        self.search_focus = true;
        self.search_field.sel.clamp(self.query.as_str());
        let mut utf8 = [0u8; 4];
        self.search_field
            .sel
            .insert(&mut self.query, c.encode_utf8(&mut utf8))
    }

    /// Types `text` as [`SongSelectInput::Type`] does each of its characters, filtering the
    /// list once at the end (a long IME commit is one pass over the library, not one per
    /// character). Does not allocate.
    pub fn type_text(&mut self, text: &str, layout: &SongSelectLayout) {
        if self.mods.is_open() {
            for c in text.chars() {
                self.mods.input(SongSelectInput::Type(c), &layout.mods);
            }
            return;
        }
        if self.status == SongSelectStatus::Loading {
            return;
        }
        if self.filters.is_editing() {
            self.filters.edit_text(text);
            return;
        }
        let mut typed = false;
        for c in text.chars() {
            typed |= self.push_typed(c);
        }
        if typed {
            self.refilter();
            self.hovered = self
                .pointer
                .and_then(|(x, y)| layout.row_at(x, y, self.shown, &self.filter, self.set));
        }
    }

    /// Erases the last character of the query; returns whether there was one.
    fn erase(&mut self) -> bool {
        self.search_field.sel.clamp(self.query.as_str());
        let erased = self.search_field.sel.erase(&mut self.query, true, false);
        if erased {
            self.refilter();
        }
        erased
    }

    /// Erases the last word of the query; returns whether there was one.
    fn erase_word(&mut self) -> bool {
        self.search_field.sel.clamp(self.query.as_str());
        let erased = self.search_field.sel.erase(&mut self.query, true, true);
        if erased {
            self.refilter();
        }
        erased
    }

    /// Whether the "choose folder" button is shown.
    pub fn shows_choose_folder(&self) -> bool {
        can_choose_folder(&self.list, self.status)
    }

    /// The corner logo's beat alone, for the logo the application holds over the screen
    /// before play (ADR-0246).
    pub fn logo_snapshot(&self) -> crate::menu::LogoSnapshot {
        self.logo.snapshot(self.logo_now_ns)
    }

    pub fn snapshot(&self) -> SongSelectSnapshot {
        let row_count = self.filter.row_count(self.set);
        let first_row = self.first_row();
        // Every slot `rows` returns is filled, however many rows the view shows.
        let window_start = first_row.saturating_sub(ROW_PAD);
        let mut window = [Row::Set(0); WINDOW_ROWS];
        for (slot, index) in window.iter_mut().zip(window_start..row_count) {
            if let Some(row) = self.filter.row(self.set, index) {
                *slot = row;
            }
        }
        SongSelectSnapshot {
            list: Arc::clone(&self.list),
            selected: self.selected(),
            query: self.query,
            search_sel: self.search_field.sel,
            search_scroll: self.search_field.scroll,
            row_count,
            first_row,
            window_start,
            window,
            scroll: self.scroll,
            shown_scroll: self.shown,
            geometry: self.geometry(),
            hovered: self.hovered,
            folder_hovered: self.folder_hovered,
            score_hovered: self.score_menu.map(|m| m.row).or(self.score_hovered),
            score_menu: self.score_menu,
            status: self.status,
            scanning_text: Arc::clone(&self.scanning_text),
            generation: self.generation,
            mods: self.mods.snapshot(),
            details: self.details,
            beat: self.beat,
            logo: self.logo.snapshot(self.logo_now_ns),
            no_audio: self.no_audio,
            pointer: self.pointer.map_or([0.0; 2], |(x, y)| [x, y]),
            scrollbar_held: self.bar.is_dragging(),
            presets: Arc::clone(&self.presets),
            skin_in_use: self.skin_in_use.clone(),
            footer_hover: self.footer_hover,
            footer_pressed: self.footer_pressed,
            current_preset: self.current_preset,
            filters: FilterSnapshot {
                count: self.filter.set_count(),
                ..self.filters.snapshot()
            },
        }
    }

    /// The filter row's state as the draw side gets it.
    pub fn filter_state(&self) -> FilterSnapshot {
        FilterSnapshot {
            count: self.filter.set_count(),
            ..self.filters.snapshot()
        }
    }

    /// The mod select panel.
    pub fn mods(&self) -> &ModSelect {
        &self.mods
    }

    /// Advances the time-driven parts of the screen (the settings panel's collapse delay, the
    /// fling of the list) to
    /// `now_ns`, a monotonic clock in nanoseconds. Does not allocate.
    pub fn tick(&mut self, now_ns: u64, layout: &SongSelectLayout) {
        self.measure(layout);
        let elapsed = now_ns.saturating_sub(self.shown_ns);
        self.shown_ns = now_ns;
        if std::mem::take(&mut self.rehover) {
            self.update_hover(layout);
        }
        if let Some(scroll) = self.drag.tick(now_ns, self.scroll, self.max_scroll()) {
            // Dragged and flung, the list follows the hand as it is.
            self.scroll = scroll;
            self.clamp_scroll();
            self.shown = self.scroll;
            self.update_hover(layout);
        } else if self.shown != self.scroll {
            self.shown = if self.races {
                race(self.shown, self.scroll, elapsed)
            } else {
                ease_scroll_within(self.shown, self.scroll, elapsed, SCROLL_LAND)
            };
            self.update_hover(layout);
        } else {
            self.races = false;
        }
    }

    /// The panel, for the application to write the active flags and to set its columns.
    pub fn mods_mut(&mut self) -> &mut ModSelect {
        &mut self.mods
    }

    fn selected_row(&self) -> usize {
        self.set + 1 + self.difficulty
    }

    fn max_scroll(&self) -> f32 {
        self.geometry().max_scroll(self.viewport)
    }

    fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// Scrolls so that the selected row is in the middle of the list, as lazer's
    /// `ScrollToSelection` (ADR-0149); the shown scroll eases there. A set without
    /// difficulties centres its own row.
    fn centre_selection(&mut self) {
        if self.filter.set_count() == 0 {
            return;
        }
        let row = if self.filter.difficulty_count(self.set) == 0 {
            self.set
        } else {
            self.selected_row()
        };
        self.scroll = self.geometry().centred(row, self.viewport);
        self.clamp_scroll();
    }

    /// Selects another set at random, its first difficulty (ADR-0210). The choice follows a
    /// fixed sequence from the start of the screen: it is no game state.
    fn random_set(&mut self) {
        let count = self.filter.set_count();
        if count == 0 {
            return;
        }
        // xorshift64.
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.random = x;
        let mut set = (x % count as u64) as usize;
        if count > 1 && set == self.set {
            set = (set + 1) % count;
        }
        self.select_set(set);
    }

    fn select_set(&mut self, set: usize) {
        self.set = set.min(self.filter.set_count().saturating_sub(1));
        self.difficulty = 0;
    }

    fn next(&mut self) {
        if self.difficulty + 1 < self.filter.difficulty_count(self.set) {
            self.difficulty += 1;
        } else if self.set + 1 < self.filter.set_count() {
            self.select_set(self.set + 1);
        }
    }

    fn previous(&mut self) {
        if self.difficulty > 0 {
            self.difficulty -= 1;
        } else if self.set > 0 {
            self.set -= 1;
            self.difficulty = self.filter.difficulty_count(self.set).saturating_sub(1);
        }
    }

    fn play(&self) -> Option<SongSelectAction> {
        let (set, difficulty) = self.selected()?;
        (self.difficulty < self.filter.difficulty_count(self.set))
            .then_some(SongSelectAction::Play { set, difficulty })
    }

    /// Applies `input`; `layout` places the rows for the pointer and sizes the viewport.
    /// Does not allocate.
    pub fn input(
        &mut self,
        input: SongSelectInput,
        layout: &SongSelectLayout,
    ) -> Option<SongSelectAction> {
        use SongSelectInput as I;
        // The corner logo plays the selection, as lazer's (ADR-0186).
        if !self.mods.is_open() {
            match input {
                I::PointerMove { x, y } => {
                    let over = Self::over_logo(layout, x, y);
                    self.logo.set_hovered(over, self.logo_now_ns);
                }
                I::PointerPress { x, y } if Self::over_logo(layout, x, y) => {
                    self.logo.click(self.logo_now_ns);
                    return self.play();
                }
                _ => {}
            }
        }
        // The open panel takes every input, the footer's place too (its own bottom row
        // stands there, ADR-0242); Back closes it instead of leaving.
        if !self.mods.is_open()
            && let Some(done) = self.footer_input(input, layout)
        {
            return done;
        }
        if self.mods.is_open() {
            if let I::PointerMove { x, y } | I::PointerPress { x, y } = input {
                self.pointer = Some((x, y));
            }
            let action = self.mods.input(input, &layout.mods);
            // The form on a preset opens here, with the name the preset has.
            if let Some(ModSelectAction::EditPreset(row)) = action {
                let name = self.presets.get(row).map_or("", |p| p.name.as_str());
                if row < self.presets.len() {
                    self.mods.edit_preset(row, name);
                }
                return None;
            }
            return action.and_then(|action| {
                Some(match action {
                    ModSelectAction::Toggle { column, index } => {
                        SongSelectAction::ToggleMod { column, index }
                    }
                    ModSelectAction::Settings { column, index } => {
                        SongSelectAction::ModSettings { column, index }
                    }
                    ModSelectAction::DeselectAll => SongSelectAction::DeselectMods,
                    ModSelectAction::SetSetting { row, value } => {
                        SongSelectAction::SetModSetting { row, value }
                    }
                    ModSelectAction::ResetSetting { row } => {
                        SongSelectAction::ResetModSetting { row }
                    }
                    ModSelectAction::ApplyPreset(row) => SongSelectAction::ApplyPreset(row),
                    ModSelectAction::RemovePreset(row) => SongSelectAction::RemovePreset(row),
                    ModSelectAction::SavePreset => SongSelectAction::PinPreset,
                    ModSelectAction::RandomMods => SongSelectAction::RandomMods,
                    ModSelectAction::RemovePresetSkin(row) => {
                        SongSelectAction::RemovePresetSkin(row)
                    }
                    ModSelectAction::UpdatePreset(row) => SongSelectAction::UpdatePreset(row),
                    // Handled above.
                    ModSelectAction::EditPreset(_) => return None,
                })
            });
        }
        let loading = self.status == SongSelectStatus::Loading;
        if !loading && let Some(done) = self.score_menu_input(input, layout, &Theme::default()) {
            self.update_hover(layout);
            return done;
        }
        if input == I::Back {
            if self.filters.back() {
                return None;
            }
            if !loading && !self.query.is_empty() {
                self.query.clear();
                self.search_field.sel = Selection::default();
                self.refilter();
                return None;
            }
            return Some(SongSelectAction::Back);
        }
        if loading {
            return None;
        }
        self.measure(layout);
        if let Some(done) = self.search_input(input, layout) {
            self.update_hover(layout);
            self.sync_search(layout);
            return done;
        }
        if let Some(done) = self.filter_input(input, layout) {
            self.update_hover(layout);
            return done;
        }
        if self.scrollbar_input(input, layout) {
            self.update_hover(layout);
            return None;
        }
        let page = ((self.viewport / self.pitches.set.max(1.0)) as usize).max(1);
        let last = self.filter.set_count().saturating_sub(1);
        let mut action = None;
        let mut moved = true;
        match input {
            I::Up => self.previous(),
            I::Down => self.next(),
            I::Left => self.select_set(self.set.saturating_sub(1)),
            I::Right => self.select_set(self.set + 1),
            I::Random => self.random_set(),
            I::Options => {
                action = Some(SongSelectAction::Options);
                moved = false;
            }
            I::PageUp => self.select_set(self.set.saturating_sub(page)),
            I::PageDown => self.select_set(self.set.saturating_add(page)),
            I::Home => self.select_set(0),
            I::End => self.select_set(last),
            I::Activate => {
                action = if self.shows_choose_folder() {
                    Some(SongSelectAction::ChooseFolder)
                } else {
                    self.play()
                }
            }
            I::Back
            | I::ModHotkey { .. }
            | I::ToggleCustomisation
            | I::Find
            | I::ResetSetting
            | I::Space
            | I::Edit(_)
            | I::Copy
            | I::Cut
            | I::ScoreMenu => moved = false,
            I::SecondaryPress { x, y } => {
                self.pointer = Some((x, y));
                moved = false;
                let over = x >= layout.list.x - layout.open_lift
                    && y >= layout.scrollbar.y
                    && y < layout.footer.bar.y
                    && !self.filters.covers(&layout.filters, x, y);
                if over && self.scrollbar(layout).is_scrollable() {
                    self.drag.cancel();
                    self.pressed = None;
                    self.follows = true;
                    self.scroll_to_pointer(y, layout);
                }
            }
            I::Type(c) => {
                self.type_char(c);
                moved = false;
            }
            I::Erase => {
                self.erase();
                moved = false;
            }
            I::EraseWord => {
                self.erase_word();
                moved = false;
            }
            I::ToggleMods => {
                self.drag.cancel();
                self.pressed = None;
                self.mods.open();
                moved = false;
            }
            I::DeselectMods => {
                // Only an empty query leaves Backspace to the mods.
                if !self.erase() && self.query.is_empty() {
                    action = Some(SongSelectAction::DeselectMods);
                }
                moved = false;
            }
            I::Scroll { lines } => {
                self.drag.stop();
                self.races = false;
                // A notch scrolls by a set row.
                self.scroll += lines * self.pitches.set;
                self.clamp_scroll();
                moved = false;
            }
            I::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                moved = false;
                if self.follows {
                    self.scroll_to_pointer(y, layout);
                }
                let offset = self.drag.moved(x, y, layout.scale);
                if offset != 0.0 {
                    self.scroll += offset;
                    self.clamp_scroll();
                    // Dragged, the list follows the hand as it is (ADR-0121).
                    self.shown = self.scroll;
                }
            }
            I::PointerPress { x, y } => {
                self.pointer = Some((x, y));
                moved = false;
                self.drag.press(x, y);
                self.pressed = self.pressed_at(x, y, layout);
            }
            I::PointerRelease => {
                moved = false;
                let pressed = self.pressed.take();
                if let Some(Release::Click { .. }) = self.drag.release()
                    && let Some((x, y)) = self.pointer
                    && pressed.is_some()
                    && self.pressed_at(x, y, layout) == pressed
                {
                    action = self.click(pressed, layout);
                }
            }
        }
        if moved {
            self.drag.stop();
            self.races = false;
            self.centre_selection();
        }
        self.clamp_scroll();
        self.update_hover(layout);
        action
    }

    /// The filter row's part of the input: its dropdowns, the star range and, while a list is
    /// open, the keys and the wheel. `Some(action)` when the row took the input.
    fn filter_input(
        &mut self,
        input: SongSelectInput,
        layout: &SongSelectLayout,
    ) -> Option<Option<SongSelectAction>> {
        use SongSelectInput as I;
        let fl = &layout.filters;
        let was_dragging = self.filters.is_dragging();
        let (changed, drags) = match input {
            I::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                let changed = self.filters.pointer(BarPointer::Move { x, y }, fl);
                (changed?, was_dragging)
            }
            I::PointerPress { x, y } => {
                self.pointer = Some((x, y));
                self.drag.stop();
                let changed = self.filters.pointer(BarPointer::Press { x, y }, fl)?;
                (changed, self.filters.is_dragging())
            }
            I::PointerRelease => {
                let changed = self.filters.pointer(BarPointer::Release, fl)?;
                (changed, true)
            }
            I::Scroll { lines } => (
                self.filters.pointer(BarPointer::Scroll { lines }, fl)?,
                false,
            ),
            // Typing a number into a star label takes the text keys and Enter.
            I::Type(c) if self.filters.is_editing() => {
                let mut buf = [0; 4];
                self.filters.edit_text(c.encode_utf8(&mut buf));
                (false, false)
            }
            I::Erase | I::DeselectMods if self.filters.is_editing() => {
                self.filters.edit_erase(false);
                (false, false)
            }
            I::EraseWord if self.filters.is_editing() => {
                self.filters.edit_erase(true);
                (false, false)
            }
            I::Activate if self.filters.is_editing() => (self.filters.commit_edit(), false),
            I::Up => (self.filters.key(DropdownInput::Up, fl)?, false),
            I::Down => (self.filters.key(DropdownInput::Down, fl)?, false),
            I::Activate => (self.filters.key(DropdownInput::Activate, fl)?, false),
            _ => return None,
        };
        if changed {
            self.refilter();
        }
        let action = if drags {
            self.filters_dirty |= changed;
            (input == I::PointerRelease && std::mem::take(&mut self.filters_dirty))
                .then_some(SongSelectAction::FiltersChanged)
        } else {
            changed.then_some(SongSelectAction::FiltersChanged)
        };
        Some(action)
    }

    /// The sort, group, collection and star range as the settings keep them.
    pub fn filter_choice(&self) -> FilterChoice {
        self.filters.choice()
    }

    /// Takes the choices the settings hold and filters the list by them.
    pub fn set_filter_choice(&mut self, choice: &FilterChoice) {
        self.filters.choose(choice);
        self.refilter();
    }

    /// Gives the filter row the library's collections; the chosen one is found again by name
    /// and the list filtered again when that changes what shows.
    pub fn set_collections(&mut self, collections: Arc<[CollectionSet]>) {
        if self.filters.collections() == &collections {
            return;
        }
        self.filters.set_collections(collections);
        self.refilter();
    }

    /// The filter row's state.
    /// The row of the list under the pointer.
    pub fn hovered(&self) -> Option<Row> {
        self.hovered
    }

    /// Changes with every random pick ([`FooterButton::Random`]).
    pub fn random_state(&self) -> u64 {
        self.random
    }

    pub fn filter_bar(&self) -> &FilterBar {
        &self.filters
    }

    /// The list's scrollbar at its right edge, as the screen is laid out now (ADR-0174):
    /// a track the length of the list in view, a thumb the share of it in view. Hidden
    /// (not scrollable) for a list that fits.
    pub fn scrollbar(&self, layout: &SongSelectLayout) -> Scrollbar {
        scrollbar_of(&self.geometry(), layout)
    }

    /// Scrolls to the place in the list that `y` is in its height, as a press on the
    /// scrollbar's track there would; the list races to it.
    fn scroll_to_pointer(&mut self, y: f32, layout: &SongSelectLayout) {
        self.scroll = self.scrollbar(layout).offset_for_click(y);
        self.races = true;
    }

    /// The secondary button went up, over whatever it did: the list stops following the
    /// pointer, and goes on to where it was sent.
    pub fn release_secondary(&mut self) {
        self.follows = false;
    }

    /// The scrollbar's part of the pointer input (ADR-0174): a press on its track takes
    /// hold of the thumb (jumping first outside it), moves drag it, the release lets go.
    /// The list follows at once, without easing. Returns whether the bar took the input.
    fn scrollbar_input(&mut self, input: SongSelectInput, layout: &SongSelectLayout) -> bool {
        let bar = self.scrollbar(layout);
        let offset = match input {
            SongSelectInput::PointerPress { x, y } => {
                let taken = self.bar.press(&bar, self.shown, x, y);
                if taken.is_some() {
                    self.pointer = Some((x, y));
                    self.drag.cancel();
                    self.pressed = None;
                }
                taken
            }
            SongSelectInput::PointerMove { x, y } if self.bar.is_dragging() => {
                self.pointer = Some((x, y));
                self.bar.drag(&bar, y)
            }
            SongSelectInput::PointerRelease if self.bar.is_dragging() => {
                self.bar.release();
                return true;
            }
            _ => None,
        };
        let Some(offset) = offset else {
            return false;
        };
        self.scroll = offset.clamp(0.0, self.max_scroll());
        self.shown = self.scroll;
        true
    }

    fn update_hover(&mut self, layout: &SongSelectLayout) {
        let covered = self
            .pointer
            .is_some_and(|(x, y)| self.filters.covers(&layout.filters, x, y));
        self.hovered = self
            .pointer
            .filter(|_| !covered)
            .and_then(|(x, y)| layout.row_at(x, y, self.shown, &self.filter, self.set));
        self.folder_hovered = self.shows_choose_folder()
            && self
                .pointer
                .is_some_and(|(x, y)| layout.over_choose_folder(x, y));
        self.score_hovered = self.pointer.and_then(|(x, y)| self.score_at(x, y, layout));
    }

    /// The listed local score under `(x, y)`.
    fn score_at(&self, x: f32, y: f32, layout: &SongSelectLayout) -> Option<usize> {
        let scores = self.details.as_ref()?.scores.as_ref()?;
        info_panel::score_row_at(layout, scores, x, y)
    }

    /// What is under `(x, y)` to click.
    fn pressed_at(&self, x: f32, y: f32, layout: &SongSelectLayout) -> Option<Pressed> {
        if self.shows_choose_folder() && layout.over_choose_folder(x, y) {
            return Some(Pressed::ChooseFolder);
        }
        if let Some(index) = self.score_at(x, y, layout) {
            return Some(Pressed::Score(index));
        }
        layout
            .row_at(x, y, self.shown, &self.filter, self.set)
            .map(Pressed::Row)
    }

    /// Clicks `pressed`: selects a row, and plays the selected difficulty clicked again.
    fn click(
        &mut self,
        pressed: Option<Pressed>,
        layout: &SongSelectLayout,
    ) -> Option<SongSelectAction> {
        self.measure(layout);
        match pressed? {
            Pressed::ChooseFolder => Some(SongSelectAction::ChooseFolder),
            Pressed::Score(index) => {
                let row = (*self.details.as_ref()?.scores.as_ref()?.rows.get(index)?)?;
                Some(SongSelectAction::OpenScore { row })
            }
            Pressed::Row(Row::Set(set)) => {
                if let Some(position) = self.filter.set_position(set)
                    && position != self.set
                {
                    self.select_set(position);
                }
                // A click centres what it selected (ADR-0149).
                self.centre_selection();
                None
            }
            Pressed::Row(Row::Difficulty { difficulty, .. }) => {
                let position = self.filter.difficulty_position(self.set, difficulty)?;
                let action = if position == self.difficulty {
                    self.play()
                } else {
                    None
                };
                self.difficulty = position;
                self.centre_selection();
                action
            }
        }
    }
}

#[cfg(test)]
mod filter_bar_tests;
#[cfg(test)]
mod footer_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod matching_tests;
#[cfg(test)]
mod query_tests;
#[cfg(test)]
mod scrollbar_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod card_tests;

#[cfg(test)]
mod followup_tests;

#[cfg(test)]
mod search_edit_tests;
