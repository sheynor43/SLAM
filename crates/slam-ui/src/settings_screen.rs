//! The settings screen: its update-side state and layout, input-agnostic (the application
//! maps its events to [`SettingsInput`]). The draw side is [`view::SettingsView`].
//!
//! The screen knows nothing of the settings themselves: the application describes the rows
//! ([`RowSpec`]) in sections, and gets a [`SettingsAction::Changed`] with the row's index
//! and new value for every change. A strip of section icons is on the left, the title and
//! the search box are pinned on top, and under them one list of cards (a card per group of
//! rows, each section's under its header) scrolls.

use std::sync::Arc;

use crate::menu::Rect;
use crate::scrollbar::{Scrollbar, ScrollbarDrag};
use crate::song_select::filter::with_term_pairs;
use crate::song_select::{SearchQuery, ease_scroll};
use crate::theme::Theme;
use crate::widgets::{
    BadgeKind, Button, ButtonAction, ButtonInput, ButtonKind, ButtonLayout, Dropdown,
    DropdownAction, DropdownInput, DropdownLayout, KeyBind, KeyBindAction, KeyBindInput,
    KeyBindLayout, LIVE_VALUES, Segmented, SegmentedAction, SegmentedInput, SegmentedLayout,
    Slider, SliderAction, SliderInput, SliderLayout, TextField, TextFieldInput, TextFieldLayout,
    Toggle, ToggleAction, ToggleInput, ToggleLayout,
};
use crate::widgets::{EditKey, Selection};
use crate::widgets::{PICKER_ROWS, PickerFrame, PickerLayout, PickerTexts, SearchList};

mod area_edit;
mod edit;
pub mod icons;
mod layout;
mod model;
pub mod panel;
mod routing;
mod search;
mod skin_actions;
pub mod tablet;
mod tablet_view;
mod values;
pub mod view;

pub use area_edit::{AreaEdit, Handle as AreaHandle, aspect as area_aspect};
pub use edit::EditMeasure;
pub use layout::SettingsLayout;
pub(crate) use layout::{DIALOG_CARD_GAP, DIALOG_CARD_PAD, DIALOG_GAP, STACKED_LINE};
pub use model::{
    AreaPreview, BUTTON_CELLS, CARD_TAIL_CELLS, Conflict, DESIGN_SECTION, FIELD_CELLS,
    FIELD_HINT_CELLS, FIELD_LINE_CELLS, FIELD_ROW_CELLS, GROUP_HEAD_CELLS, GROUP_TAIL_CELLS, Grow,
    KeyRow, KeyValue, LINE_CELLS, MAX_BUSY, MAX_ROWS, MAX_SECTIONS, MAX_UNTITLED, MouseKey,
    NAV_CELLS, NOTE_CELLS, PAGE_SECTION, PLATE_CELLS, PREVIEW_LINES, RENAME_CELLS,
    RENAME_ERROR_CELLS, Rename, RowKind, RowSpec, RowValue, RowWidget, SECTION_HEAD_CELLS,
    SEGMENT_BARE_CELLS, SKIN_ACTIONS_CELLS, SLIDER_CELLS, SLIDER_HINT_CELLS, SOUNDS_SECTION,
    STRIP_CELLS, SettingsAction, SettingsInput, SkinAction, SkinButtons, StablePlace,
    TABLET_SECTION, TILE_CELLS, TOGGLE_CELLS, TOGGLE_HINT_CELLS, TOGGLE_SHORT_HINT_CELLS,
    UNBIND_CELLS, WHEEL_CELLS, is_page_section, rename_cells, row_cells, row_cells_short,
    stable_row_cells, widget_of,
};
pub(crate) use routing::route_slider;
pub use routing::{route_value, route_value_at, route_value_grown};
pub use tablet::{AreaEditor, AreaMap, FilterHead, NumberGrid, SlotKind, SlotRow, Tone};
pub use view::{
    FieldTexts, KeyLabels, PanelLayers, RowLabels, SettingsLabels, SettingsView, StableLabels,
    StripPlacement, measure_chip, measure_options, measure_rows, short_hints,
};

use layout::layout_none;
use model::{PAGE_COUNT, is_inert, page_index};

/// How long a button shows it after the answer came: longer than a frame, so that the draw
/// side always sees it start. It ends the turn of its icon by itself.
const BUSY_SHOWN_NS: u64 = 50_000_000;

/// What the draw side needs; cloning copies fixed-size data and an `Arc`, no allocation.
#[derive(Clone, Debug)]
pub struct SettingsSnapshot {
    /// The toolbar editor in the list, with its current choices.
    pub toolbar_editor: Option<(usize, crate::toolbar::EditorFrame)>,
    /// A right-click that pinned or unpinned a settings row.
    pub pin_feedback: Option<(usize, u64)>,
    pub widgets: [RowWidget; MAX_ROWS],
    pub len: usize,
    /// Index of the focused row.
    pub focus: usize,
    /// The section at the top of the list, which the sidebar highlights.
    pub section: usize,
    pub conflict: Option<Conflict>,
    /// The text of the button row that shows a value (see [`RowLabels::shows_value`]).
    pub value_text: Arc<str>,
    /// Per row: it cannot be changed; the draw side dims it.
    pub disabled: [bool; MAX_ROWS],
    /// Per row: its hint text ([`RowLabels::hint`]) is shown.
    pub hinted: [bool; MAX_ROWS],
    /// Per row: its hint is a single line, so a toggle's row is shorter
    /// ([`SettingsScreen::set_short_hint`]).
    pub short_hint: [bool; MAX_ROWS],
    /// Per row: the cells its wrapped texts add ([`SettingsScreen::set_grow`]).
    pub grow: [Grow; MAX_ROWS],
    /// The numbers of the options that follow something outside the screen.
    pub live: [u32; LIVE_VALUES],
    /// Per row: its value differs from the default; the draw side marks it.
    pub changed: [bool; MAX_ROWS],
    /// The row the reset button is shown on (the focused one, if it is changed), and the
    /// button's state.
    pub reset_row: Option<usize>,
    pub reset: Button,
    /// The pill is out (the pointer is on the row or the pill, or the keys have the focus).
    pub reset_open: bool,
    /// Per row: it is not shown and takes no room; the draw side skips it.
    pub hidden: [bool; MAX_ROWS],
    /// Per row: its line in the one continuous list (section headers count as lines), as
    /// the screen lays out and hit-tests it. Meaningless for a hidden row.
    pub slots: [u16; MAX_ROWS],
    /// Per row: its group ([`RowSpec::group`]).
    pub groups: [u16; MAX_ROWS],
    /// Per row: whether it is the first (`EDGE_FIRST`) and/or last (`EDGE_LAST`) of its
    /// group among the rows shown.
    pub edges: [u8; MAX_ROWS],
    /// The focus was last moved with the keys (the draw side rings it) and not the pointer.
    pub keyboard_focus: bool,
    /// Per row: the column of a link tile (0 or 1); 0 for other rows.
    pub columns: [u8; MAX_ROWS],
    /// While a search runs: how many rows match, in all and per section.
    pub results: u16,
    pub section_counts: [u16; MAX_SECTIONS],
    /// The player wants the keys' hints shown (`general.show_hotkey_hints`).
    pub hotkey_hints: bool,
    /// Per section: the line of its header, `None` when the section has no row shown.
    pub headers: [Option<u16>; MAX_SECTIONS],
    /// What the player typed in the search box, its caret and selection, and how far it is
    /// scrolled in the box (pixels).
    pub search: SearchQuery,
    pub search_sel: Selection,
    pub search_scroll: f32,
    /// The list shows the search's results only; a row that does not match is `hidden`.
    /// Not set on the key bindings page, whose search filters its own rows in place.
    pub searching: bool,
    /// The key bindings page is open instead of the list.
    pub page: bool,
    /// The section of the open page's rows ([`PAGE_SECTION`] or [`TABLET_SECTION`]).
    pub page_section: usize,
    /// Per row: 1 a filter header that is open, 2 a setting of an open filter.
    pub subs: [u8; MAX_ROWS],
    /// Per filter header: the cells of its settings, shown or not.
    pub fold: [u16; MAX_ROWS],
    /// The rows in the order they stand in the list (the first `len` entries): as given,
    /// but for the guest rows, which follow the open sound's header.
    pub order: [u16; MAX_ROWS],
    /// The guest rows: the first and how many.
    pub guests: (u16, u16),
    /// Per chip row: where it is in its line and how wide, in cells.
    pub chip_box: [[f32; 2]; MAX_ROWS],
    /// The rows whose button turns its icon: what they started is under way.
    pub busy: [Option<u16>; MAX_BUSY],
    /// Per row that starts a group: the cells above it (its title's room).
    pub heads: [u16; MAX_ROWS],
    /// Per key row of the page: the text of its conflict ("D is also Right hit"), empty
    /// for none ([`SettingsScreen::set_key_conflicts`]).
    pub key_conflicts: Arc<[Box<str>]>,
    /// Lines scrolled off the top as shown, eased ([`SettingsLayout::scrolled`]).
    pub scroll: f32,
    /// The pointer, target pixels.
    pub pointer: [f32; 2],
    /// Per row: the text that replaces the name of a row with
    /// [`RowLabels::dynamic_label`]; empty or missing keeps the static label.
    pub dynamic_labels: Arc<[Box<str>]>,
    /// Bumped by every [`SettingsScreen::set_dynamic_labels`]; the view re-reads the texts
    /// when it changes.
    pub dynamic_generation: u64,
    /// The tablet-area preview's data.
    pub preview: AreaPreview,
    /// The list's length and how much of it is in view, in lines: what the scrollbar draws.
    pub scroll_lines: f32,
    pub scroll_view: f32,
    /// The scrollbar's thumb is held.
    pub scrollbar_held: bool,
    /// The row whose open list is a searchable popup, and what the popup shows.
    pub picker: Option<(usize, PickerFrame)>,
    /// The row with a searchable popup and the texts of its options and their sources, open
    /// or not: the draw side shows them whatever it was built with.
    pub picker_texts: Option<(usize, PickerTexts)>,
    /// The rename field in the place of a dropdown's box, and the text of its error line
    /// (empty for none).
    pub rename: Option<Rename>,
    pub rename_error: Option<Arc<str>>,
}

/// A subpage's location, saved when the settings panel closes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsPagePosition {
    section: usize,
    search: SearchQuery,
    scroll: f32,
    before_search: f32,
    pinned: Option<usize>,
    focus: usize,
}

/// The main list's place and search, kept while a subpage is open.
#[derive(Clone, Debug, PartialEq, Default)]
struct SavedList {
    search: SearchQuery,
    scroll: f32,
    shown: f32,
    before_search: f32,
    pinned: Option<usize>,
    focus: usize,
}

/// [`SettingsSnapshot::edges`]: the first row of its group.
pub const EDGE_FIRST: u8 = 1;

/// [`SettingsSnapshot::edges`]: the last row of its group.
pub const EDGE_LAST: u8 = 2;

/// The screen's state on the update thread.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsScreen {
    widgets: [RowWidget; MAX_ROWS],
    /// Per row: its section.
    section_of: [u8; MAX_ROWS],
    /// Per row: the cell it starts at.
    slots: [u16; MAX_ROWS],
    groups: [u16; MAX_ROWS],
    edges: [u8; MAX_ROWS],
    columns: [u8; MAX_ROWS],
    results: u16,
    section_counts: [u16; MAX_SECTIONS],
    hotkey_hints: bool,
    /// The focus was last moved with the keys.
    keyboard_focus: bool,
    /// The time and the length of the controls' slides, as of the last tick.
    now_ns: u64,
    slide_ns: u64,
    toggle_ns: u64,
    len: usize,
    sections: usize,
    focus: usize,
    conflict: Option<Conflict>,
    value_text: Arc<str>,
    disabled: [bool; MAX_ROWS],
    hinted: [bool; MAX_ROWS],
    short_hint: [bool; MAX_ROWS],
    /// Per row: the cells its wrapped texts add as measured, and as they count now (a
    /// toggle's name only grows its row under a hint).
    grow_set: [Grow; MAX_ROWS],
    grow: [Grow; MAX_ROWS],
    /// Per dropdown row: the cells its box grows by for each option shown
    /// ([`SettingsScreen::set_option_grows`]); empty for none.
    option_grow: Vec<Arc<[u8]>>,
    /// The numbers options with notes show that follow something outside the screen
    /// ([`SettingsScreen::set_live_numbers`]).
    live: [u32; LIVE_VALUES],
    changed: [bool; MAX_ROWS],
    /// The hold button that resets the focused changed row, and the row its hold began on.
    reset: Button,
    reset_row: usize,
    /// The reset pill of the target row is out.
    reset_open: bool,
    hidden: [bool; MAX_ROWS],
    search: SearchQuery,
    /// The caret and selection in the search box, and how far its text is scrolled.
    search_sel: Selection,
    search_scroll: f32,
    /// The search box has the keys: the arrows move its caret instead of walking the rows.
    search_focus: bool,
    /// Where the characters of the search and of the rename field lie.
    search_m: edit::Measured,
    rename_m: edit::Measured,
    /// The text a copy left for the clipboard.
    clip_out: Option<SearchQuery>,
    /// The field a drag selects in, and when and where the last press was.
    edit_drag: Option<edit::EditTarget>,
    last_press: Option<(u64, [f32; 2])>,
    shift_held: bool,
    /// The key bindings page is open: only [`PAGE_SECTION`] rows show, under the page's own
    /// search.
    page: bool,
    /// What the main list was when the page opened, put back when it closes.
    saved: SavedList,
    /// The section and group of the nav row, which the page's rows take in the main search.
    parents: [(u8, u16); PAGE_COUNT],
    /// The page open: the section of its rows (meaningful while `page`).
    page_at: u8,
    /// Per nav row: the section of the page it opens.
    nav_page: [u8; MAX_ROWS],
    /// Per row: the filter header whose settings it is (`u16::MAX` for none).
    parent_filter: [u16; MAX_ROWS],
    /// Per row: 1 a filter header that is open, 2 a setting of an open filter.
    subs: [u8; MAX_ROWS],
    /// Per filter header: the cells of its settings (shown or not).
    fold: [u16; MAX_ROWS],
    /// The guest rows ([`SettingsScreen::set_guests`]): the first and how many.
    guests: (u16, u16),
    /// The rows in visual order.
    order: [u16; MAX_ROWS],
    /// Per chip row: its measured width in cells (0: not measured), and where it was put.
    chip_w: [f32; MAX_ROWS],
    chip_box: [[f32; 2]; MAX_ROWS],
    /// The width of a card's inside in cells, which the chips wrap at.
    chip_room: f32,
    /// Per row that starts a group: the cells above it.
    /// The rows whose work is under way, each until when it shows (`u64::MAX`: until told).
    busy: [(u16, u64); MAX_BUSY],
    untitled: [u16; MAX_UNTITLED],
    heads: [u16; MAX_ROWS],
    /// Per row: the lowercased names of its key, which the page's search looks in as well
    /// ([`SettingsScreen::set_key_texts`]).
    key_texts: Arc<[Box<str>]>,
    /// Per row: the text of its conflict, empty for none.
    key_conflicts: Arc<[Box<str>]>,
    /// Per section: the line of its header, `None` without rows shown.
    headers: [Option<u16>; MAX_SECTIONS],
    /// The number of cells in the list: headers, group titles and rows shown.
    lines: usize,
    /// A section picked in the sidebar, highlighted until the list is scrolled by hand (the
    /// last sections cannot scroll to the top).
    pinned: Option<usize>,
    /// Where the list was before a search began, to which clearing it returns.
    before_search: f32,
    /// How many lines fit the content area, as of the last layout seen.
    visible_lines: f32,
    /// Per row, the lowercased text the search looks in ([`SettingsScreen::set_search_texts`]).
    texts: Arc<[Box<str>]>,
    /// Per row: it matches the search.
    matched: [bool; MAX_ROWS],
    /// The scroll the list eases towards, in lines.
    scroll: f32,
    /// The scroll as shown (ADR-0121's easing).
    shown: f32,
    shown_ns: u64,
    /// Where the pointer last was.
    pointer: [f32; 2],
    dynamic_labels: Arc<[Box<str>]>,
    dynamic_generation: u64,
    preview: AreaPreview,
    /// The scrollbar's drag (ADR-0173).
    bar: ScrollbarDrag,
    /// The slider the player clicked: the wheel and the arrows change it by one unit.
    active: Option<usize>,
    /// The row whose open list the list was last scrolled to show.
    listed: Option<usize>,
    /// Cells the list may scroll past its end while a dropdown's list is open, so that the
    /// whole list shows even from the last rows.
    open_room: f32,
    /// The dropdown row whose list is searchable, and its state ([`SettingsScreen::set_picker`]).
    picker_row: Option<usize>,
    picker: SearchList,
    /// The drag of the open popup's scrollbar.
    picker_bar: ScrollbarDrag,
    /// The rename in progress and the error under its field.
    rename: Option<Rename>,
    rename_error: Option<Arc<str>>,
    /// The list is laid out for the stable interface's panel (ADR-0320): on its grid, the
    /// first section's title under the heading that scrolls away with the list. Follows the
    /// layout the screen is given ([`SettingsLayout::is_stable`]).
    stable: bool,
    /// The empty cells over the first section in that panel, and how far down the list a
    /// section picked in its strip lands its title's middle, in cells.
    lead: u16,
    landing_cells: f32,
    /// The rows' sections, groups and order in SLAM's panel, as given, and in the stable
    /// panel once told ([`SettingsScreen::set_stable_places`]): the ones of the panel shown
    /// are in `section_of`, `groups`, `sections` and `base`.
    main_places: Box<Places>,
    stable_places: Option<Box<Places>>,
    /// The rows in the order they stand in the list, before the guests are put in.
    base: [u16; MAX_ROWS],
}

/// The rows' sections, groups and order in one of the panels.
#[derive(Clone, Debug, PartialEq)]
struct Places {
    section_of: [u8; MAX_ROWS],
    groups: [u16; MAX_ROWS],
    base: [u16; MAX_ROWS],
    sections: usize,
}

impl SettingsScreen {
    /// A screen for `rows` in `sections` sections, on the first row of the list. Call it
    /// off the hot paths.
    pub fn new(rows: &[RowSpec], sections: usize) -> SettingsScreen {
        let sections = sections.clamp(1, MAX_SECTIONS);
        let mut widgets = [RowWidget::Toggle(Toggle::new(false)); MAX_ROWS];
        let mut section_of = [0_u8; MAX_ROWS];
        let mut groups = [0_u16; MAX_ROWS];
        let len = rows.len().min(MAX_ROWS);
        let mut parents = [(0_u8, 0_u16); PAGE_COUNT];
        let mut parents_found = [false; PAGE_COUNT];
        let mut nav_page = [PAGE_SECTION as u8; MAX_ROWS];
        let mut parent_filter = [u16::MAX; MAX_ROWS];
        let mut header: Option<usize> = None;
        for (i, spec) in rows.iter().take(len).enumerate() {
            section_of[i] = if is_page_section(spec.section) {
                spec.section as u8
            } else {
                spec.section.min(sections - 1) as u8
            };
            let nav = match spec.kind {
                RowKind::Nav => Some(PAGE_SECTION),
                RowKind::NavTo { page } if is_page_section(page) => Some(page),
                _ => None,
            };
            if let Some(page) = nav {
                nav_page[i] = page as u8;
                if !parents_found[page_index(page)] {
                    parents_found[page_index(page)] = true;
                    parents[page_index(page)] = (section_of[i], spec.group);
                }
            }
            // A filter's settings are the rows after its header in its group.
            if matches!(spec.kind, RowKind::Filter { .. }) {
                header = Some(i);
            } else if matches!(spec.kind, RowKind::Sound { .. }) {
                header = None;
            } else if let Some(h) = header {
                if groups[h] == spec.group && section_of[h] == section_of[i] {
                    parent_filter[i] = h as u16;
                } else {
                    header = None;
                }
            }
            groups[i] = spec.group;
            widgets[i] = widget_of(spec.kind);
        }
        let mut screen = SettingsScreen {
            widgets,
            section_of,
            slots: [0; MAX_ROWS],
            groups,
            edges: [0; MAX_ROWS],
            columns: [0; MAX_ROWS],
            results: 0,
            section_counts: [0; MAX_SECTIONS],
            hotkey_hints: false,
            keyboard_focus: false,
            now_ns: 0,
            slide_ns: 0,
            toggle_ns: 0,
            len,
            sections,
            focus: 0,
            conflict: None,
            value_text: Arc::from(""),
            disabled: [false; MAX_ROWS],
            hinted: [false; MAX_ROWS],
            short_hint: [false; MAX_ROWS],
            grow_set: [Grow::default(); MAX_ROWS],
            grow: [Grow::default(); MAX_ROWS],
            option_grow: Vec::new(),
            live: [0; LIVE_VALUES],
            listed: None,
            open_room: 0.0,
            changed: [false; MAX_ROWS],
            reset: Button::reset(&Theme::default()),
            reset_row: 0,
            reset_open: false,
            hidden: [false; MAX_ROWS],
            search: SearchQuery::default(),
            search_sel: Selection::default(),
            search_scroll: 0.0,
            search_focus: false,
            search_m: edit::Measured::default(),
            rename_m: edit::Measured::default(),
            clip_out: None,
            edit_drag: None,
            last_press: None,
            shift_held: false,
            page: false,
            saved: SavedList::default(),
            parents,
            page_at: PAGE_SECTION as u8,
            nav_page,
            parent_filter,
            subs: [0; MAX_ROWS],
            fold: [0; MAX_ROWS],
            guests: (0, 0),
            order: [0; MAX_ROWS],
            chip_w: [0.0; MAX_ROWS],
            chip_box: [[0.0; 2]; MAX_ROWS],
            chip_room: tablet::panel_inner_cells(),
            busy: [(0, 0); MAX_BUSY],
            untitled: [u16::MAX; MAX_UNTITLED],
            heads: [GROUP_HEAD_CELLS; MAX_ROWS],
            key_texts: Arc::from([]),
            key_conflicts: Arc::from([]),
            headers: [None; MAX_SECTIONS],
            lines: 0,
            pinned: None,
            before_search: 0.0,
            visible_lines: 0.0,
            texts: Arc::from([]),
            matched: [false; MAX_ROWS],
            scroll: 0.0,
            shown: 0.0,
            shown_ns: 0,
            pointer: [0.0; 2],
            dynamic_labels: Arc::from([]),
            dynamic_generation: 0,
            preview: AreaPreview::default(),
            bar: ScrollbarDrag::new(),
            active: None,
            picker_row: None,
            picker: SearchList::new(),
            picker_bar: ScrollbarDrag::new(),
            rename: None,
            rename_error: None,
            stable: false,
            lead: 0,
            landing_cells: 0.0,
            main_places: Box::new(Places {
                section_of,
                groups,
                base: std::array::from_fn(|row| row as u16),
                sections,
            }),
            stable_places: None,
            base: std::array::from_fn(|row| row as u16),
        };
        screen.recompute_slots();
        screen.focus = screen.first_shown().unwrap_or(0);
        screen
    }

    pub fn sections(&self) -> usize {
        self.sections
    }

    #[cfg(test)]
    fn focus_row_for_test(&mut self, row: usize) {
        self.focus = row;
    }

    /// The section at the top of the list (or the one just picked in the sidebar).
    pub fn section(&self) -> usize {
        self.pinned.unwrap_or_else(|| self.section_at(self.shown))
    }

    /// The section at the top of the list scrolled to `scroll`: the last whose header is
    /// at or above it (give or take half a line), the last section once at the end.
    fn section_at(&self, scroll: f32) -> usize {
        let at_end = scroll > 0.0 && scroll >= self.max_scroll() - 0.01;
        // SLAM's header at the top, give or take half of it; stable's title at the line a
        // section picked in its strip lands on, or above it.
        let half = f32::from(self.section_head()) / 2.0;
        let reach = if self.stable {
            scroll + self.landing_cells - half + 0.5
        } else {
            scroll + half
        };
        let mut top = 0;
        for (section, header) in self.headers[..self.sections].iter().enumerate() {
            if let Some(line) = header
                && (at_end || f32::from(*line) <= reach)
            {
                top = section;
            }
        }
        top
    }

    /// The line of `section`'s header, if the section has rows shown.
    pub fn header(&self, section: usize) -> Option<usize> {
        self.headers
            .get(section)
            .copied()
            .flatten()
            .map(usize::from)
    }

    /// Moves the scroll as shown `now_ns` on towards its target, which is clamped to the
    /// content `layout` has, and runs the holds of the dangerous buttons: the action of one
    /// that was held to the end. Call it every tick the screen shows. Does not allocate.
    pub fn tick(&mut self, now_ns: u64, layout: &SettingsLayout) -> Option<SettingsAction> {
        self.follow_style(layout);
        self.visible_lines = layout.visible_rows();
        self.now_ns = now_ns;
        self.slide_ns = Theme::ns(layout.theme.control_slide_ms);
        self.toggle_ns = Theme::ns(layout.theme.toggle_ms);
        let elapsed = now_ns.saturating_sub(self.shown_ns);
        self.shown_ns = now_ns;
        self.tick_filters(now_ns, layout);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        if self.shown != self.scroll {
            self.shown = ease_scroll(self.shown, self.scroll, elapsed);
        }
        let mut action = None;
        self.reset.retime(&layout.theme);
        // A hold stops when its row is unavailable or has returned to its default.
        if self.reset.hold().is_some_and(|h| h.is_held())
            && self.reset_target() != Some(self.reset_row)
        {
            self.reset.set_enabled(false, now_ns);
            self.reset.set_enabled(true, now_ns);
        }
        if self.reset.update(now_ns) == Some(ButtonAction::Confirmed) {
            action = Some(SettingsAction::Reset {
                row: self.reset_row,
            });
        }
        for row in 0..self.len {
            if let RowWidget::Hold(button) = &mut self.widgets[row] {
                button.retime(&layout.theme);
                if button.update(now_ns) == Some(ButtonAction::Confirmed) {
                    action = action.or(Some(SettingsAction::Pressed { row }));
                }
            }
            if let RowWidget::SkinActions(skin) = &mut self.widgets[row] {
                let delete = &mut skin.buttons[2];
                delete.retime(&layout.theme);
                if delete.update(now_ns) == Some(ButtonAction::Confirmed) {
                    action = action.or(Some(SettingsAction::Skin {
                        row,
                        action: SkinAction::Delete,
                    }));
                }
            }
        }
        action.or_else(|| self.tick_slots(now_ns, layout))
    }

    /// Index of the focused row.
    pub fn focus(&self) -> usize {
        self.focus
    }

    /// Jump to a settings row when another screen opens it.
    pub fn reveal_row(&mut self, row: usize, layout: &SettingsLayout) {
        if row >= self.len {
            return;
        }
        let section = usize::from(self.section_of[row]);
        self.visible_lines = layout.visible_rows();
        if self.page && self.page_section() != Some(section) {
            self.close_page();
        }
        if is_page_section(section) {
            self.open_page_at(section);
        }
        self.set_search(SearchQuery::default());
        self.refilter();
        if self.shown(row) {
            self.focus = row;
            self.keyboard_focus = true;
            self.scroll_to_focus();
            self.shown = self.scroll;
        }
    }

    /// The bounds of a visible strip whose application-owned controls can take input.
    pub fn interactive_strip(&self, layout: &SettingsLayout, row: usize) -> Option<Rect> {
        if self.listed.is_some() || !self.shown(row) || self.widget(row) != Some(&RowWidget::Strip)
        {
            return None;
        }
        let layout = layout.scrolled(self.shown);
        let slot = self.slot(row);
        let cells = self.cells(row);
        layout
            .touches(slot, cells)
            .then(|| layout.inner(slot, cells))
    }

    /// The widget of row `row`.
    pub fn widget(&self, row: usize) -> Option<&RowWidget> {
        self.widgets[..self.len].get(row)
    }

    pub fn snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            toolbar_editor: None,
            pin_feedback: None,
            widgets: self.widgets,
            len: self.len,
            focus: self.focus,
            // The key bindings page belongs to the section of the nav row that opens it.
            section: if self.page {
                usize::from(self.parents[page_index(usize::from(self.page_at))].0)
            } else {
                self.section()
            },
            conflict: self.conflict,
            value_text: Arc::clone(&self.value_text),
            disabled: self.disabled,
            hinted: self.hinted,
            short_hint: self.short_hint,
            grow: self.grow,
            live: self.live,
            changed: self.changed,
            reset_row: self.reset_target(),
            reset_open: self.reset_open,
            reset: self.reset,
            hidden: std::array::from_fn(|row| !self.visible(row)),
            slots: self.slots,
            groups: std::array::from_fn(|row| self.group_of(row)),
            edges: self.edges,
            columns: self.columns,
            results: self.results,
            section_counts: self.section_counts,
            hotkey_hints: self.hotkey_hints,
            keyboard_focus: self.keyboard_focus,
            headers: self.headers,
            search: self.search,
            search_sel: self.search_sel,
            search_scroll: self.search_scroll,
            searching: self.searching() && !self.page,
            page: self.page,
            page_section: usize::from(self.page_at),
            subs: self.subs,
            fold: self.fold,
            order: self.order,
            guests: self.guests,
            chip_box: self.chip_box,
            busy: self
                .busy
                .map(|(row, until)| (until > self.now_ns).then_some(row)),
            heads: self.heads,
            key_conflicts: Arc::clone(&self.key_conflicts),
            scroll: self.shown,
            pointer: self.pointer,
            dynamic_labels: Arc::clone(&self.dynamic_labels),
            dynamic_generation: self.dynamic_generation,
            preview: self.preview,
            scroll_lines: self.lines as f32,
            scroll_view: self.visible_lines,
            scrollbar_held: self.bar.is_dragging(),
            picker: self
                .open_picker()
                .map(|row| (row, self.picker.frame(self.hotkey_hints))),
            picker_texts: self.picker_row.map(|row| (row, self.picker.texts())),
            rename: self.rename,
            rename_error: self.rename_error.clone(),
        }
    }

    /// The scroll the list eases towards, in lines.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// The scroll as shown, in lines.
    pub fn shown_scroll(&self) -> f32 {
        self.shown
    }

    /// The place in the list to come back to: the scroll target (where the list was before
    /// a search, while one runs) and the sidebar's pick.
    pub fn position(&self) -> (f32, Option<usize>) {
        let scroll = if self.searching() {
            self.before_search
        } else {
            self.scroll
        };
        (scroll, self.pinned)
    }

    /// The main list's position, including while a settings subpage is still showing.
    pub fn main_position(&self) -> (f32, Option<usize>) {
        if self.page {
            let scroll = if self.saved.search.is_empty() {
                self.saved.scroll
            } else {
                self.saved.before_search
            };
            (scroll, self.saved.pinned)
        } else {
            self.position()
        }
    }

    /// The current subpage's search, focus and scroll target.
    pub fn page_position(&self) -> Option<SettingsPagePosition> {
        Some(SettingsPagePosition {
            section: self.page_section()?,
            search: self.search,
            scroll: self.scroll,
            before_search: self.before_search,
            pinned: self.pinned,
            focus: self.focus,
        })
    }

    /// Restores a subpage over the current main list.
    pub fn restore_page(&mut self, position: SettingsPagePosition) {
        self.open_page_at(position.section);
        self.set_search(position.search);
        self.refilter();
        self.restore_position(position.scroll, position.pinned);
        self.before_search = position.before_search;
        if self.shown(position.focus) {
            self.focus = position.focus;
        }
        self.sync_key_hints();
    }

    /// The section picked in the sidebar and highlighted until the list is scrolled by hand.
    pub fn pinned_section(&self) -> Option<usize> {
        self.pinned
    }

    /// Puts the list back where it was (ADR-0136): the scroll `scroll`, held to the lines
    /// there are now, shown at once, and the sidebar's pick `pinned` if its section still
    /// has a header. Does not allocate.
    pub fn restore_position(&mut self, scroll: f32, pinned: Option<usize>) {
        let last = self.lines.saturating_sub(1) as f32;
        let scroll = if scroll.is_finite() {
            scroll.clamp(0.0, last)
        } else {
            0.0
        };
        self.scroll = scroll;
        self.shown = scroll;
        self.before_search = scroll;
        self.pinned = pinned.filter(|section| self.header(*section).is_some());
    }

    /// The number of lines in the list: the section headers and the rows shown.
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// The first row at or below line `scroll` that can take the focus.
    fn first_at(&self, scroll: f32) -> Option<usize> {
        self.shown_rows()
            .filter(|row| self.slot(*row) as f32 >= scroll.ceil())
            .min_by_key(|row| self.slot(*row))
            .or_else(|| self.first_shown())
    }

    /// The farthest the list scrolls: the last line at the bottom.
    fn max_scroll(&self) -> f32 {
        (self.lines as f32 + self.open_room - self.visible_lines).max(0.0)
    }

    /// Scrolls the list (animated, the shown scroll follows) to show a dropdown's list that
    /// just opened whole: lists always open downward. The room it needs past the list's end
    /// is kept while it is open.
    fn reveal_open_list(&mut self, layout: &SettingsLayout) {
        match self.open_dropdown() {
            Some(row) if self.listed != Some(row) => {
                self.listed = Some(row);
                let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
                    return;
                };
                let boxed = layout.dropdown_at_g(self.slot(row), dropdown.count(), self.grow[row]);
                let list = if self.picker_row == Some(row) {
                    // The popup at its fullest, so that the list does not jump as it narrows.
                    PickerLayout::with_unit(
                        boxed.bounds,
                        layout.picker_unit(),
                        self.picker.total().min(self.picker.rows()),
                        self.hotkey_hints,
                        layout.scale,
                    )
                    .panel
                } else {
                    boxed.list()
                };
                let content = layout.content();
                let overflow =
                    list.y + list.height + layout.card_pad() - (content.y + content.height);
                if overflow > 0.0 && layout.cell() > 0.0 {
                    let target = self.shown + overflow / layout.cell();
                    self.open_room = (target - self.max_scroll()).max(0.0);
                    self.scroll = target.min(self.max_scroll());
                    self.pinned = None;
                }
            }
            None if self.listed.is_some() => {
                self.listed = None;
                self.open_room = 0.0;
            }
            _ => {}
        }
    }

    /// Scrolls the target the least that shows the focused row whole, and its group's title
    /// (and its section's header) with it when it is the group's first row.
    fn scroll_to_focus(&mut self) {
        if !self.shown(self.focus) {
            return;
        }
        let slot = self.slot(self.focus);
        let mut top = slot;
        if self.edges[self.focus] & EDGE_FIRST != 0 {
            top = slot.saturating_sub(usize::from(self.group_head()));
            if let Some(header) = self.header(self.section_of(self.focus))
                && header + self.head_cells() == top
            {
                top = header;
            }
        }
        let top = top as f32;
        let bottom = (slot + usize::from(self.cells(self.focus))) as f32;
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + self.visible_lines {
            self.scroll = bottom - self.visible_lines;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// The cells row `row` takes under its control while something shows there.
    fn extra_cells(&self, row: usize) -> u16 {
        match &self.widgets[row] {
            RowWidget::Numbers(n) => n.extra_cells(self.hotkey_hints),
            _ => 0,
        }
    }

    /// The cells the fields take under their boxes together, with the lines their errors add:
    /// tells when one changed.
    pub(super) fn extra_total(&self) -> u32 {
        (0..self.len)
            .map(|row| {
                let wrapped = match &self.widgets[row] {
                    RowWidget::Numbers(n) if n.is_invalid() => self.grow_set[row].hint,
                    _ => 0,
                };
                u32::from(self.extra_cells(row)) + u32::from(wrapped)
            })
            .sum()
    }

    /// The cells row `row` takes.
    pub fn cells(&self, row: usize) -> u16 {
        let renaming = self.rename.is_some_and(|r| r.row == row);
        if self.stable
            && let Some(cells) = stable_row_cells(&self.widgets[row], self.grow[row])
        {
            return cells
                + if renaming {
                    rename_cells(self.rename_error.is_some())
                } else {
                    0
                };
        }
        row_cells_short(&self.widgets[row], self.hinted[row], self.short_hint[row])
            + self.grow[row].total()
            + self.extra_cells(row)
            + if renaming {
                rename_cells(self.rename_error.is_some())
            } else {
                0
            }
    }

    /// The cells a section header takes: none in a search's results, which show each group
    /// under its path instead.
    fn head_cells(&self) -> usize {
        if self.searching() || self.page {
            0
        } else {
            usize::from(self.section_head())
        }
    }

    /// The cells of a section's header in the list as laid out: SLAM's or stable's.
    fn section_head(&self) -> u16 {
        if self.stable {
            crate::theme::stable_cells::SECTION_HEAD
        } else {
            SECTION_HEAD_CELLS
        }
    }

    /// The cells over a group's first row for its title.
    fn group_head(&self) -> u16 {
        if self.stable {
            crate::theme::stable_cells::GROUP_HEAD
        } else {
            GROUP_HEAD_CELLS
        }
    }

    /// The cells after a group's last row.
    fn group_tail(&self) -> u16 {
        if self.stable {
            crate::theme::stable_cells::GROUP_TAIL
        } else {
            GROUP_TAIL_CELLS
        }
    }

    /// Takes the style of `layout` (SLAM's or stable's panel, ADR-0320): the list is laid
    /// out again on the other grid when it changes.
    fn follow_style(&mut self, layout: &SettingsLayout) {
        let (stable, lead) = (layout.is_stable(), layout.lead());
        self.landing_cells = layout.landing_cells();
        if (stable, lead) != (self.stable, self.lead) {
            let swap = stable != self.stable;
            self.stable = stable;
            self.lead = lead;
            if swap {
                self.take_places();
            }
            self.recompute_slots();
        }
    }

    /// Gives the rows' places in the stable interface's panel (ADR-0320): `places[i]` is
    /// row `i`'s, a row without one keeps its place; `sections` is the number of the
    /// panel's sections. The list takes them while it is laid out for that panel. Call it
    /// off the hot paths.
    pub fn set_stable_places(&mut self, places: &[StablePlace], sections: usize) {
        let sections = sections.clamp(1, MAX_SECTIONS);
        let main = &self.main_places;
        let mut section_of = main.section_of;
        let mut groups = main.groups;
        let mut ranks = [u16::MAX; MAX_ROWS];
        for (row, place) in places.iter().enumerate().take(self.len) {
            section_of[row] = if is_page_section(place.section) {
                place.section as u8
            } else {
                place.section.min(sections - 1) as u8
            };
            groups[row] = place.group;
            ranks[row] = place.rank;
        }
        let mut base = main.base;
        // A stable sort: rows without a place after the others, in their own order.
        base[..self.len].sort_by_key(|row| ranks[usize::from(*row)]);
        self.stable_places = Some(Box::new(Places {
            section_of,
            groups,
            base,
            sections,
        }));
        if self.stable {
            self.take_places();
            self.recompute_slots();
        }
    }

    /// Takes the places of the panel shown: the stable panel's when it is laid out for it
    /// and was told them, SLAM's otherwise. The section picked in the strip is forgotten:
    /// the other panel numbers its sections in its own way.
    fn take_places(&mut self) {
        let places = match &self.stable_places {
            Some(places) if self.stable => places,
            _ => &self.main_places,
        };
        self.section_of = places.section_of;
        self.groups = places.groups;
        self.base = places.base;
        self.sections = places.sections;
        self.pinned = None;
        // The pages' rows take the section and group of the row that opens their page.
        let mut found = [false; PAGE_COUNT];
        for row in 0..self.len {
            let page = usize::from(self.nav_page[row]);
            if self.widgets[row] == RowWidget::Nav
                && is_page_section(page)
                && !found[page_index(page)]
            {
                found[page_index(page)] = true;
                self.parents[page_index(page)] = (self.section_of[row], self.groups[row]);
            }
        }
    }

    /// The empty cells over the list's first section, a search's results or a page: the
    /// stable panel's heading, which scrolls away with the list.
    fn lead_cells(&self) -> usize {
        if self.stable {
            usize::from(self.lead)
        } else {
            0
        }
    }

    /// Whether the list is laid out for the stable interface's panel.
    pub fn is_stable(&self) -> bool {
        self.stable
    }

    /// Numbers the cells of the list: each section with a visible row has a header, then
    /// its visible rows in the order they were given, a group's rows under its title; a
    /// row's slot is the cell it starts at.
    fn recompute_slots(&mut self) {
        self.place_guests();
        for row in 0..self.len {
            let set = self.grow_set[row];
            // Without a hint under it a toggle has no hint lines to add.
            self.grow[row] = match &self.widgets[row] {
                RowWidget::Toggle(_) if !self.hinted[row] => Grow {
                    hint: 0,
                    value: 0,
                    ..set
                },
                RowWidget::Toggle(_) => set,
                RowWidget::Slider(_) => Grow {
                    hint: if self.hinted[row] { set.hint } else { 0 },
                    tight: true,
                    ..set
                },
                // The error's further lines take room while it shows.
                RowWidget::Numbers(n) if n.is_field() => Grow {
                    hint: if n.is_invalid() { set.hint } else { 0 },
                    ..set
                },
                RowWidget::Key(key) if key.compact => Grow::default(),
                RowWidget::SkinActions(_) => set,
                RowWidget::Dropdown(d) => Grow {
                    hint: 0,
                    // The box is as tall as the option it shows needs.
                    value: self
                        .option_grow
                        .get(row)
                        .and_then(|grows| grows.get(d.selected()))
                        .copied()
                        .unwrap_or(set.value),
                    ..set
                },
                _ => Grow { hint: 0, ..set },
            };
        }
        self.headers = [None; MAX_SECTIONS];
        self.edges = [0; MAX_ROWS];
        self.columns = [0; MAX_ROWS];
        self.section_counts = [0; MAX_SECTIONS];
        self.results = 0;
        let mut next = self.lead_cells();
        let head = self.head_cells();
        let sections = if self.page {
            usize::from(self.page_at)..usize::from(self.page_at) + 1
        } else {
            0..self.sections
        };
        for section in sections {
            let header = next;
            next += head;
            let mut group = None;
            let mut last: Option<usize> = None;
            // The last row was a page row that an alternative binding may stand beside.
            let mut pair_open = false;
            // Preset chips of a group in a run: the right edge of the last and its line.
            let mut chips: Option<(f32, usize)> = None;
            for at in 0..self.len {
                let row = usize::from(self.order[at]);
                if self.section_of(row) != section || !self.visible(row) {
                    continue;
                }
                if self.searching() && !self.page {
                    self.section_counts[section] = self.section_counts[section].saturating_add(1);
                    self.results = self.results.saturating_add(1);
                }
                if group != Some(self.group_of(row)) {
                    if let Some(last) = last {
                        self.edges[last] |= EDGE_LAST;
                        next += usize::from(self.group_tail());
                    }
                    // The cards of the device, the unsaved bar and the empty state have no
                    // title: less room above them.
                    let head = match &self.widgets[row] {
                        RowWidget::Slots(s) if s.kind == SlotKind::Unsaved => 0,
                        RowWidget::Slots(s) if s.kind == SlotKind::Device => 1,
                        RowWidget::Hero => 1,
                        _ if self.untitled.contains(&self.group_of(row)) => 1,
                        _ => self.group_head(),
                    };
                    self.heads[row] = head;
                    next += usize::from(head);
                    self.edges[row] |= EDGE_FIRST;
                    chips = None;
                    group = Some(self.group_of(row));
                    pair_open = false;
                }
                if let RowWidget::Key(key) = &self.widgets[row]
                    && key.compact
                {
                    if key.alt
                        && pair_open
                        && let Some(first) = last
                    {
                        self.slots[row] = self.slots[first];
                        self.columns[row] = 1;
                        self.columns[first] = 2;
                        last = Some(row);
                        pair_open = false;
                        continue;
                    }
                    pair_open = !key.alt;
                } else {
                    pair_open = false;
                }
                if matches!(self.widgets[row], RowWidget::Chip(_) | RowWidget::ChipAdd) {
                    let room = self.chip_room;
                    let width = if self.chip_w[row] > 0.0 {
                        self.chip_w[row].min(room)
                    } else {
                        (room - tablet::CHIP_GAP) / 2.0
                    };
                    match chips {
                        Some((right, line)) if right + tablet::CHIP_GAP + width <= room => {
                            self.slots[row] = self.slots[line];
                            self.chip_box[row] = [right + tablet::CHIP_GAP, width];
                            chips = Some((right + tablet::CHIP_GAP + width, line));
                        }
                        _ => {
                            self.slots[row] = next.min(usize::from(u16::MAX)) as u16;
                            self.chip_box[row] = [0.0, width];
                            chips = Some((width, row));
                            next += usize::from(self.cells(row));
                        }
                    }
                    last = Some(row);
                    continue;
                }
                chips = None;
                self.slots[row] = next.min(usize::from(u16::MAX)) as u16;
                next += usize::from(self.cells(row));
                last = Some(row);
            }
            if let Some(last) = last {
                self.edges[last] |= EDGE_LAST;
                next += usize::from(self.group_tail());
                if !self.page {
                    self.headers[section] = Some(header.min(usize::from(u16::MAX)) as u16);
                }
            } else {
                next = header;
            }
        }
        self.lines = next;
        self.fold = [0; MAX_ROWS];
        let mut guest_cells = 0_u16;
        for row in 0..self.len {
            let parent = self.parent_filter[row];
            if self.is_guest(row) {
                if !self.hidden[row] {
                    guest_cells = guest_cells.saturating_add(self.cells(row));
                }
            } else if parent != u16::MAX && !self.hidden[row] {
                let at = usize::from(parent);
                self.fold[at] = self.fold[at].saturating_add(self.cells(row));
            }
            self.subs[row] = if matches!(self.widgets[row], RowWidget::Filter(f) if f.expanded || f.closing != 0)
            {
                1
            } else if parent != u16::MAX
                && matches!(self.widgets[usize::from(parent)], RowWidget::Filter(f) if f.expanded || f.closing != 0)
            {
                2
            } else {
                0
            };
        }
        // Every sound header keeps the guests' height: one they left slides shut.
        if !self.searching() {
            for row in 0..self.len {
                if matches!(self.widgets[row], RowWidget::Filter(f) if f.play) {
                    self.fold[row] = guest_cells;
                }
            }
        }
    }

    /// The cell `row` starts at in the list.
    pub fn slot(&self, row: usize) -> usize {
        usize::from(self.slots[row])
    }

    fn section_of(&self, row: usize) -> usize {
        if self.is_page_row(row) && !self.page {
            usize::from(self.parents[page_index(usize::from(self.section_of[row]))].0)
        } else {
            usize::from(self.section_of[row])
        }
    }

    /// The rows of `section` that can take the focus: shown and not notes.
    fn rows_of(&self, section: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.len).filter(move |row| {
            self.section_of(*row) == section && self.shown(*row) && !is_inert(&self.widgets[*row])
        })
    }

    fn first_row(&self, section: usize) -> Option<usize> {
        self.rows_of(section).min_by_key(|row| self.slot(*row))
    }

    /// Whether a dropdown's list is open.
    pub fn list_open(&self) -> bool {
        self.open_dropdown().is_some()
    }

    /// Where the slider of `row` stands, 0 to 1; `None` for another kind of row.
    pub fn slider_fraction(&self, row: usize) -> Option<f32> {
        match self.widgets[..self.len].get(row)? {
            RowWidget::Slider(slider) => Some(slider.fraction()),
            _ => None,
        }
    }

    /// How far a held button is at `now_ns`, 0 to 1; 0 without one.
    pub fn hold_progress(&self, now_ns: u64) -> f32 {
        let of = |button: &Button| {
            button
                .hold()
                .filter(|hold| hold.is_held())
                .map_or(0.0, |hold| hold.progress(now_ns))
        };
        self.widgets[..self.len]
            .iter()
            .map(|widget| match widget {
                RowWidget::Hold(button) => of(button),
                RowWidget::SkinActions(row) => row.buttons.iter().map(of).fold(0.0, f32::max),
                RowWidget::Slots(row) => row.hold.as_ref().map_or(0.0, of),
                _ => 0.0,
            })
            .fold(0.0, f32::max)
    }

    /// The scrollbar over the list's left edge, as the screen is laid out now.
    pub fn scrollbar(&self, layout: &SettingsLayout) -> Scrollbar {
        Scrollbar::new(
            layout.scrollbar_track(),
            self.lines as f32,
            self.visible_lines,
            layout.theme.scrollbar_min_thumb * layout.scale,
        )
    }

    /// Chooses `option` in the dropdown of `row` and closes its popup.
    fn pick(&mut self, row: usize, option: usize) -> Option<SettingsAction> {
        self.picker.close();
        let RowWidget::Dropdown(d) = &mut self.widgets[row] else {
            return None;
        };
        let (previous, focused) = (d.selected(), d.is_focused());
        *d = Dropdown::new(d.count(), option);
        d.set_focused(focused);
        (option != previous).then_some(SettingsAction::Changed {
            row,
            value: RowValue::Choice(option),
        })
    }

    /// Moves the focus to the next chip of the line the focused chip is in.
    fn step_chip(&mut self, right: bool) {
        let slot = self.slots[self.focus];
        let at = self.chip_box[self.focus][0];
        let near = (0..self.len)
            .filter(|row| {
                self.visible(*row)
                    && matches!(self.widgets[*row], RowWidget::Chip(_) | RowWidget::ChipAdd)
                    && self.slots[*row] == slot
                    && if right {
                        self.chip_box[*row][0] > at
                    } else {
                        self.chip_box[*row][0] < at
                    }
            })
            .min_by(|a, b| {
                let (x, y) = (self.chip_box[*a][0], self.chip_box[*b][0]);
                if right {
                    x.total_cmp(&y)
                } else {
                    y.total_cmp(&x)
                }
            });
        if let Some(row) = near {
            self.focus = row;
            self.keyboard_focus = true;
        }
    }

    /// Moves the focus to the other plate of the line the focused page row is in.
    fn step_plate(&mut self, right: bool) {
        let (slot, column) = (self.slots[self.focus], self.columns[self.focus]);
        let want = if right { 1 } else { 2 };
        if column == 0 || column == want {
            return;
        }
        if let Some(sibling) = (0..self.len).find(|row| {
            self.visible(*row)
                && self.slots[*row] == slot
                && self.columns[*row] == want
                && matches!(&self.widgets[*row], RowWidget::Key(k) if k.compact)
        }) {
            self.focus = sibling;
            self.keyboard_focus = true;
        }
    }

    /// The answer of the page's "Unbind there": the key of row `row` stays, the other
    /// binding of it is emptied (the application's [`SettingsAction::ConflictResolved`]
    /// with `apply`). Nothing for a row without a conflict.
    fn page_unbind(&mut self, row: usize) -> Option<SettingsAction> {
        if !self.page || row >= self.len || self.key_conflict(row).is_empty() {
            return None;
        }
        let RowWidget::Key(key) = &self.widgets[row] else {
            return None;
        };
        Some(SettingsAction::ConflictResolved {
            row,
            key: key.value,
            apply: true,
        })
    }

    /// While a search runs: scrolls to the results of `section` (its header, which takes no
    /// room then) and focuses the first of them, leaving the search as it is.
    fn jump_in_results(&mut self, section: usize) {
        self.close_dropdowns();
        if let Some(header) = self.header(section) {
            self.scroll = (header as f32).clamp(0.0, self.max_scroll());
            self.pinned = Some(section);
        }
        if let Some(row) = self.first_row(section) {
            self.focus = row;
        }
    }

    /// Whether a slider of the list is dragged.
    pub fn is_dragging(&self) -> bool {
        self.widgets[..self.len]
            .iter()
            .any(|w| matches!(w, RowWidget::Slider(s) if s.is_dragging()))
    }

    /// Puts the caret into the number field of row `row` with its number selected, focuses
    /// the row and scrolls to show it. Other rows and hidden ones are left alone. Does not
    /// allocate.
    pub fn begin_field(&mut self, row: usize) {
        if row >= self.len || !self.shown(row) || self.editing_row().is_some() {
            return;
        }
        let RowWidget::Numbers(n) = &mut self.widgets[row] else {
            return;
        };
        if !n.is_field() {
            return;
        }
        n.begin(0);
        self.focus = row;
        self.pinned = None;
        self.recompute_slots();
        self.scroll_to_focus();
    }

    /// The slider row whose value is being typed (ADR-0173).
    pub fn editing_row(&self) -> Option<usize> {
        (0..self.len).find(|row| {
            matches!(&self.widgets[*row], RowWidget::Slider(s) if s.is_editing())
                || self.number_editing(*row)
        })
    }

    /// Input while the value of slider row `row` is typed: keys type, Enter commits, Escape
    /// drops the text (it does not close the screen), a press outside the value commits (a
    /// commit that changed the value takes the press; otherwise the press goes on). Up, Down
    /// and the wheel over a slider's row step its value; elsewhere the wheel scrolls. The
    /// rest waits.
    fn edit_value(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        match input {
            SettingsInput::Type(_)
            | SettingsInput::Erase
            | SettingsInput::EraseWord
            | SettingsInput::Activate
            | SettingsInput::Back => self.route_widget(row, input, layout),
            SettingsInput::PointerPress { x, y } => {
                let numbers = self.number_editing(row);
                let on_value = self.row_at(layout, x, y) == Some(row)
                    && if numbers {
                        self.on_edited_number(row, layout, [x, y])
                    } else {
                        layout
                            .slider(self.slot(row), self.grow[row])
                            .value
                            .contains(x, y)
                    };
                if on_value {
                    return None;
                }
                let committed = if numbers {
                    // A text that is no number is dropped.
                    let committed = self.commit_number(row);
                    if committed.is_none() {
                        self.route_widget(row, SettingsInput::Back, layout);
                    }
                    committed
                } else {
                    self.route_widget(row, SettingsInput::Activate, layout)
                };
                if committed.is_some() {
                    return committed;
                }
                self.input_scrolled(input, layout)
            }
            // Leaving a field applies its number; one that is no number of its range goes.
            SettingsInput::Up
            | SettingsInput::Down
            | SettingsInput::NextSection
            | SettingsInput::PrevSection
                if self.field_editing(row) =>
            {
                let committed = self.commit_number(row);
                self.route_widget(row, SettingsInput::Back, layout);
                self.recompute_slots();
                let moved = self.input_scrolled(input, layout);
                self.scroll_to_focus();
                committed.or(moved)
            }
            // The arrows and the wheel over the row step a slider's value being typed.
            SettingsInput::Up | SettingsInput::Down
                if matches!(self.widgets[row], RowWidget::Slider(_)) =>
            {
                self.route_widget(row, input, layout)
            }
            SettingsInput::Scroll { .. } | SettingsInput::FineScroll { .. }
                if matches!(self.widgets[row], RowWidget::Slider(_))
                    && self.row_at(layout, self.pointer[0], self.pointer[1]) == Some(row) =>
            {
                self.route_widget(row, input, layout)
            }
            SettingsInput::Scroll { lines } => {
                self.scroll += lines * WHEEL_CELLS;
                self.pinned = None;
                None
            }
            _ => None,
        }
    }

    /// Input while key row `row` listens: it ends with a key, Escape or Delete.
    fn listen(&mut self, row: usize, input: SettingsInput) -> Option<SettingsAction> {
        let RowWidget::Key(key) = &mut self.widgets[row] else {
            return None;
        };
        let none = KeyBindLayout::new(Rect::default(), 1.0);
        match input {
            SettingsInput::Captured(value) if value != KeyValue::Empty => {
                let KeyBindAction::Bound(key) =
                    key.bind.input(KeyBindInput::Captured(value), &none)?
                else {
                    return None;
                };
                Some(SettingsAction::KeyCaptured { row, key })
            }
            SettingsInput::Back => {
                key.bind.input::<KeyValue>(KeyBindInput::Back, &none);
                None
            }
            SettingsInput::Clear => {
                key.bind.input::<KeyValue>(KeyBindInput::Back, &none);
                Some(SettingsAction::KeyCleared { row })
            }
            _ => None,
        }
    }

    /// Input while the conflict question is open: the arrows or the pointer choose,
    /// Activate or a press answers, Back keeps the old binding.
    fn answer(
        &mut self,
        conflict: Conflict,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let [keep, apply] = layout.conflict_buttons();
        let resolve = |screen: &mut SettingsScreen, apply: bool| {
            screen.conflict = None;
            Some(SettingsAction::ConflictResolved {
                row: conflict.row,
                key: conflict.key,
                apply,
            })
        };
        let choose = |screen: &mut SettingsScreen, apply: bool| {
            if let Some(c) = &mut screen.conflict {
                c.apply = apply;
            }
            None
        };
        match input {
            SettingsInput::Left | SettingsInput::Up => choose(self, false),
            SettingsInput::Right | SettingsInput::Down => choose(self, true),
            SettingsInput::Activate => resolve(self, conflict.apply),
            SettingsInput::Back => resolve(self, false),
            SettingsInput::PointerMove { x, y } if keep.contains(x, y) => choose(self, false),
            SettingsInput::PointerMove { x, y } if apply.contains(x, y) => choose(self, true),
            SettingsInput::PointerPress { x, y } if keep.contains(x, y) => resolve(self, false),
            SettingsInput::PointerPress { x, y } if apply.contains(x, y) => resolve(self, true),
            _ => None,
        }
    }

    /// The row under the point of `layout`, as the screen is scrolled now (unscrolled
    /// `layout`, as [`SettingsScreen::input`] takes it).
    pub fn row_under(&self, layout: &SettingsLayout, x: f32, y: f32) -> Option<usize> {
        self.row_at(&layout.scrolled(self.shown), x, y)
            .filter(|row| !self.hidden[*row])
    }

    fn row_at(&self, layout: &SettingsLayout, x: f32, y: f32) -> Option<usize> {
        if !layout.in_content(x, y) {
            return None;
        }
        self.shown_rows()
            .find(|row| {
                let slot = self.slot(*row);
                if matches!(self.widgets[*row], RowWidget::Tile) {
                    return layout.tile(slot).contains(x, y);
                }
                if matches!(self.widgets[*row], RowWidget::Chip(_) | RowWidget::ChipAdd) {
                    let [at, width] = self.chip_box[*row];
                    return layout.chip(slot, at, width).contains(x, y);
                }
                if self.columns[*row] == 1 && self.page {
                    // The alternative's plate is found with its line's primary.
                    return false;
                }
                layout.row_cells(slot, self.cells(*row)).contains(x, y)
            })
            .map(|row| {
                // A line of two plates: the press goes to the one it is on.
                if self.page && self.columns[row] == 2 {
                    let alt = layout.plate(self.slot(row), 1);
                    if x >= alt.x - layout.card_pad() / 2.0 {
                        return (0..self.len)
                            .find(|r| {
                                self.visible(*r)
                                    && self.slots[*r] == self.slots[row]
                                    && self.columns[*r] == 1
                            })
                            .unwrap_or(row);
                    }
                }
                row
            })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_dropdown;

#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_field;

#[cfg(test)]
mod tests_layout;

#[cfg(test)]
mod tests_marks;

#[cfg(test)]
mod tests_motion;

#[cfg(test)]
mod tests_page;

#[cfg(test)]
mod tests_reset;

#[cfg(test)]
mod tests_skin;

#[cfg(test)]
mod tests_sounds;

#[cfg(test)]
mod tests_stable;

#[cfg(test)]
mod tests_tablet;
