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
    KeyBindLayout, RateScale, Segmented, SegmentedAction, SegmentedInput, SegmentedLayout, Slider,
    SliderAction, SliderInput, SliderLayout, TextField, TextFieldInput, TextFieldLayout, Toggle,
    ToggleAction, ToggleInput, ToggleLayout,
};
use crate::widgets::{EditKey, Selection};
use crate::widgets::{PICKER_ROWS, PickerFrame, PickerLayout, PickerTexts, SearchList};

mod area_edit;
mod edit;
pub mod icons;
pub mod panel;
mod skin_actions;
pub mod tablet;
mod tablet_view;
pub mod view;

pub use area_edit::{AreaEdit, Handle as AreaHandle, aspect as area_aspect};
pub use edit::EditMeasure;
pub use tablet::{AreaEditor, AreaMap, FilterHead, NumberGrid, SlotKind, SlotRow, Tone};

pub use view::{
    KeyLabels, PanelLayers, RowLabels, SettingsLabels, SettingsView, StripPlacement, measure_chip,
    measure_options, measure_rows, short_hints,
};

/// Most rows; more are ignored.
pub const MAX_ROWS: usize = 432;
/// Most sections; rows of later ones go into the last.
pub const MAX_SECTIONS: usize = 14;
/// The section of the rows of the key bindings page (ADR-0210): never in the main list, they
/// show on the page opened by the [`RowKind::Nav`] row, and in the main search's results
/// under the nav row's section and group.
pub const PAGE_SECTION: usize = MAX_SECTIONS - 1;
/// The section of the rows of the tablet page (ADR-0213), opened by a [`RowKind::NavTo`] row
/// with this page; like [`PAGE_SECTION`] it is never in the main list.
pub const TABLET_SECTION: usize = MAX_SECTIONS - 2;
/// Detailed interface appearance, opened by the Design button (ADR-0219).
pub const DESIGN_SECTION: usize = MAX_SECTIONS - 3;
/// The sounds of the interface, one by one, opened by the Sounds button (ADR-0255).
pub const SOUNDS_SECTION: usize = MAX_SECTIONS - 4;
const PAGE_COUNT: usize = 4;

/// Whether `section` is a page's: its rows show on the page only.
pub const fn is_page_section(section: usize) -> bool {
    matches!(
        section,
        PAGE_SECTION | TABLET_SECTION | DESIGN_SECTION | SOUNDS_SECTION
    )
}

/// The index of a page section in [`SettingsScreen`]'s per-page tables.
const fn page_index(section: usize) -> usize {
    PAGE_SECTION - section
}

// The list is laid out on a grid of cells (the theme's `settings_cell` each): every item
// (section header, group title, row) takes a whole number of cells, so that rows of
// different heights scroll and hit-test on one linear scale (ADR-0210).
/// Cells of a section header: the icon square and the name.
pub const SECTION_HEAD_CELLS: u16 = 6;
/// Cells above a group's first row: the card's top padding and the group's title.
pub const GROUP_HEAD_CELLS: u16 = 4;
/// Cells after a group's last row: the card's bottom padding, then the gap to the next.
pub const GROUP_TAIL_CELLS: u16 = 2;
/// The part of [`GROUP_TAIL_CELLS`] the card covers.
pub const CARD_TAIL_CELLS: u16 = 1;
/// Cells of a note line.
pub const NOTE_CELLS: u16 = 4;
/// Cells of the button that opens the key bindings page.
pub const NAV_CELLS: u16 = 10;
/// Cells of a binding plate on the key bindings page, and of the "Unbind there" button.
pub const PLATE_CELLS: u16 = 17;
pub const UNBIND_CELLS: u16 = 13;
/// Cells of a sprite strip (the skin preview): 128 reference pixels at the default cell.
pub const STRIP_CELLS: u16 = 16;
/// Cells of a row with its name above its control (slider, dropdown, key, button).
pub const FIELD_CELLS: u16 = 11;
/// Cells of a row with its name above its control and a hint line under it.
pub const FIELD_HINT_CELLS: u16 = 13;
/// Cells of a toggle row, and of one that also shows a hint.
pub const TOGGLE_CELLS: u16 = 6;
pub const TOGGLE_HINT_CELLS: u16 = 9;
/// Cells of a toggle row whose hint is a single line.
pub const TOGGLE_SHORT_HINT_CELLS: u16 = 7;
/// Cells of a big button (a button row: no name above it, ADR-0210) and of a row of link tiles.
pub const BUTTON_CELLS: u16 = 7;
/// Cells of a slider row: the name, a small gap and the track with its value, the padding of
/// a toggle's row above and below (ADR-0210).
pub const SLIDER_CELLS: u16 = 8;
/// Cells of a slider row with its note under the track.
pub const SLIDER_HINT_CELLS: u16 = 10;
/// Cells of a segmented control with no name above it.
pub const SEGMENT_BARE_CELLS: u16 = 6;
/// Cells a row of the skin's action buttons takes: the buttons and the line under them.
pub const SKIN_ACTIONS_CELLS: u16 = BUTTON_CELLS + 6;
/// Cells a dropdown row grows by while its text is renamed: a gap and the line of key hints
/// under the field.
pub const RENAME_CELLS: u16 = 5;
/// Cells the error line under the rename field adds while there is one.
pub const RENAME_ERROR_CELLS: u16 = 3;

/// The cells a rename adds to its row, with an error line when `error`.
pub const fn rename_cells(error: bool) -> u16 {
    RENAME_CELLS + if error { RENAME_ERROR_CELLS } else { 0 }
}
/// Height of a compact link tile and the gap under it.
pub const TILE_CELLS: u16 = 9;
/// Space between the subtitle and search, and between search and the list.
const SEARCH_GAP_CELLS: f32 = 1.5;
/// Rows whose buttons can show at once that their work is under way.
pub const MAX_BUSY: usize = 2;
/// How long a button shows it after the answer came: longer than a frame, so that the draw
/// side always sees it start. It ends the turn of its icon by itself.
const BUSY_SHOWN_NS: u64 = 50_000_000;
/// Groups without a title at most ([`SettingsScreen::set_untitled`]).
pub const MAX_UNTITLED: usize = 3;
/// Cells one wheel line scrolls the list.
pub const WHEEL_CELLS: f32 = 6.0;

/// The cells a row with `widget` takes, `hinted` when its hint shows.
pub fn row_cells(widget: &RowWidget, hinted: bool) -> u16 {
    row_cells_short(widget, hinted, false)
}

/// [`row_cells`] of a row whose hint is a single line when `short` (the toggles' are taller
/// with a second one).
pub fn row_cells_short(widget: &RowWidget, hinted: bool, short: bool) -> u16 {
    match widget {
        RowWidget::Toggle(_) if hinted && short => TOGGLE_SHORT_HINT_CELLS,
        RowWidget::Note | RowWidget::Preview => NOTE_CELLS,
        RowWidget::Strip => STRIP_CELLS,
        RowWidget::Nav => NAV_CELLS,
        RowWidget::Key(key) if key.compact && hinted => TOGGLE_HINT_CELLS,
        RowWidget::Key(key) if key.compact => TOGGLE_CELLS,
        RowWidget::Status(_) => NOTE_CELLS,
        RowWidget::Segmented(s) if s.is_bare() => SEGMENT_BARE_CELLS,
        RowWidget::Slider(_) if !hinted => SLIDER_CELLS,
        RowWidget::Slider(_) => SLIDER_HINT_CELLS,
        RowWidget::Slots(s) => s.cells(),
        RowWidget::Area(_) => tablet::AREA_CELLS,
        RowWidget::Numbers(n) => n.cells(),
        RowWidget::Filter(_) => tablet::FILTER_CELLS,
        RowWidget::Chip(_) | RowWidget::ChipAdd => tablet::CHIP_CELLS,
        RowWidget::Hero => tablet::HERO_CELLS,
        RowWidget::Steps => tablet::STEPS_CELLS,
        RowWidget::Button | RowWidget::Primary | RowWidget::Hold(_) => BUTTON_CELLS,
        RowWidget::SkinActions(_) => SKIN_ACTIONS_CELLS,
        RowWidget::Tile => TILE_CELLS,
        RowWidget::Toggle(_) if hinted => TOGGLE_HINT_CELLS,
        RowWidget::Toggle(_) => TOGGLE_CELLS,
        _ if hinted => FIELD_HINT_CELLS,
        _ => FIELD_CELLS,
    }
}

/// Cells a row grows by when its texts wrap to a second line, measured by
/// [`view::measure_rows`] with the fonts (the screen has none) and told by the application
/// ([`SettingsScreen::set_grow`]). `label` pushes the widget down, `value` makes the widget
/// taller (a dropdown's value on two lines), `hint` lengthens the hint under a toggle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grow {
    pub label: u8,
    pub value: u8,
    pub hint: u8,
    /// Extra horizontal cells for a slider value plate with a long localized label.
    pub value_width: u8,
    /// The row is a slider's with its tight spacing ([`SLIDER_CELLS`]): set by the screen,
    /// never by the application.
    pub tight: bool,
}

/// The width of lazer's settings panel, in its units: one unit is the panel's width over it.
const LAZER_PANEL_UNITS: f32 = 460.0;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Settings/SettingsDropdown.cs
/// The most an open dropdown list is high, in lazer units (`DropdownControl`'s `MaxHeight`).
const DROPDOWN_MAX_UNITS: f32 = 200.0;

/// The conflict dialog's padding on all four sides and the gap between its parts.
pub(crate) const DIALOG_PAD: f32 = 17.0;
pub(crate) const DIALOG_GAP: f32 = 8.0;
/// The room over and under the text of a binding card, and between its two lines.
pub(crate) const DIALOG_CARD_PAD: f32 = 8.0;
pub(crate) const DIALOG_CARD_GAP: f32 = 4.0;
/// A text line's height over its size.
const DIALOG_LINE: f32 = 1.27;

/// Cells one more line of wrapped text takes.
pub const LINE_CELLS: u8 = 2;

impl Grow {
    /// The cells added to the row's height.
    pub fn total(self) -> u16 {
        u16::from(self.label) + u16::from(self.value) + u16::from(self.hint)
    }
}

/// How many lines the area preview spans: its own row and the `PREVIEW_LINES - 1` rows after
/// it, which the application fills with empty notes.
pub const PREVIEW_LINES: usize = 4;

/// The tablet-area preview's data, in arbitrary units shared by all fields (millimetres of a
/// tablet): `surface` is the whole tablet's width and height with the origin at its top-left,
/// X to the right, Y down; the area is a rectangle of `size` centred at `centre`, turned by
/// `rotation_deg` degrees clockwise on screen about its centre.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct AreaPreview {
    pub surface: [f32; 2],
    pub centre: [f32; 2],
    pub size: [f32; 2],
    pub rotation_deg: f32,
}

/// Rows that take no focus, pointer or action.
fn is_inert(widget: &RowWidget) -> bool {
    matches!(
        widget,
        RowWidget::Note
            | RowWidget::Preview
            | RowWidget::Strip
            | RowWidget::Status(_)
            | RowWidget::Hero
            | RowWidget::Steps
    )
}

/// A mouse button, as the screen names it; the application converts to and from its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKey {
    Left,
    Middle,
    Right,
    X1,
    X2,
}

impl MouseKey {
    /// Every button, in the order of [`MouseKey::index`].
    pub const ALL: [MouseKey; 5] = [
        MouseKey::Left,
        MouseKey::Middle,
        MouseKey::Right,
        MouseKey::X1,
        MouseKey::X2,
    ];

    /// The position in [`MouseKey::ALL`].
    pub fn index(self) -> usize {
        match self {
            MouseKey::Left => 0,
            MouseKey::Middle => 1,
            MouseKey::Right => 2,
            MouseKey::X1 => 3,
            MouseKey::X2 => 4,
        }
    }
}

/// What a key row shows: nothing, a keyboard key by scancode (USB HID usage id), a mouse
/// button, or a keyboard key with modifiers (a hotkey, ADR-0095). The screen never turns it
/// into text; the draw side looks the label up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyValue {
    Empty,
    Key(u16),
    Mouse(MouseKey),
    /// `key` with the modifiers in `mods`: [`KeyValue::CTRL`], [`KeyValue::SHIFT`],
    /// [`KeyValue::ALT`]; never empty.
    Chord {
        mods: u8,
        key: u16,
    },
}

impl KeyValue {
    pub const CTRL: u8 = 1;
    pub const SHIFT: u8 = 2;
    pub const ALT: u8 = 4;
}

/// What a row edits, with its starting value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowKind {
    /// A key binding slot; the application owns the binding, the screen only listens.
    Key {
        value: KeyValue,
    },
    /// A row of the key bindings page: the name at the left, the binding's plate at the
    /// right. `alt`: the second plate of the previous row's line (the primary and the
    /// alternative binding of an action); a row without one shows its plate in the second
    /// column. Put in [`PAGE_SECTION`]. Acts as [`RowKind::Key`].
    Bind {
        value: KeyValue,
        alt: bool,
    },
    /// The button that opens the key bindings page: its title is the row's label, its
    /// summary the dynamic label (the text before a line break in the text colour, the rest
    /// in the danger colour). Takes the section and group of the page's rows in a search.
    Nav,
    /// [`RowKind::Nav`] for the page of section `page` ([`TABLET_SECTION`] or
    /// [`PAGE_SECTION`]): its rows take the nav row's section and group in a search.
    NavTo {
        page: usize,
    },
    /// The device card of the tablet page: icon tile, the name and a status line with a dot
    /// (the dynamic label: name, a line break, the status), and `buttons` (1 or 2) square
    /// icon buttons at the end, which give [`SettingsAction::Slot`].
    Device {
        buttons: u8,
    },
    /// The unsaved-changes bar: its text is the row's label, its two buttons (revert, save)
    /// the row's [`RowLabels::options`]. Give [`SettingsAction::Slot`]; the application shows
    /// the bar with [`SettingsScreen::set_hidden`]. Put it in a group of its own.
    Unsaved,
    /// `count` small buttons side by side (texts in [`RowLabels::options`], icons in
    /// [`RowLabels::icons`]); button `i` is dangerous when bit `i` of `danger` is set.
    MiniButtons {
        count: u8,
        danger: u8,
    },
    /// The interactive tablet-area editor ([`AreaEditor`]); gives [`SettingsAction::Area`].
    /// The row's label is its caption, its dynamic label the surface size's text.
    Area,
    /// `count` numeric fields in two columns, labelled by [`RowLabels::options`] with
    /// [`RowLabels::unit`] after the value; typing gives [`SettingsAction::Number`].
    Numbers {
        count: u8,
        decimals: u8,
    },
    /// A filter's header of the accordion: a switch, the name and a summary (the dynamic
    /// label: name, summary, and on a card's first filter a third line, the counter shown
    /// at the title's right end). The rows that follow it in its group, up to the next
    /// header, are its settings, shown while it is open.
    Filter {
        on: bool,
    },
    /// A sound's header of the sounds page: a [`RowKind::Filter`] with a play button, which
    /// gives [`SettingsAction::Slot`] with slot 0. One is open in the whole page, and the
    /// guest rows ([`SettingsScreen::set_guests`]) are its settings.
    Sound {
        on: bool,
    },
    /// A preset chip, two to a line, one selected per group; gives [`SettingsAction::Pressed`].
    Chip {
        selected: bool,
    },
    /// The dashed chip that saves the current settings as a preset.
    ChipAdd,
    /// The empty state's picture, heading (the row's label) and paragraph (its subtitle);
    /// the icon is [`RowLabels::icon`]. Never focused, never gives an action.
    Hero,
    /// A box of up to three lines under the empty state, the row's label split at line
    /// breaks; text between `__` is bold. Never focused, never gives an action.
    Steps,
    /// A big button that asks the application to do something.
    Button,
    /// A [`RowKind::Button`] in the scheme's solid colour: the group's main action.
    Primary,
    /// A compact link tile with an icon, title and hint.
    Tile,
    /// A dangerous action: a button that confirms only when held ([`Button::with_hold`]).
    Hold,
    /// The skin's action buttons side by side: rename, export, delete (held). The row's
    /// [`RowLabels::options`] are their texts, [`RowLabels::subtitle`] the line under them.
    /// Gives [`SettingsAction::Skin`].
    SkinActions,
    /// A line of text (the row's [`RowLabels::label`]) across the whole row: never focused,
    /// never pointed at, never gives an action.
    Note,
    /// The tablet-area preview (see [`AreaPreview`]), drawn over this row's slot and the
    /// next [`PREVIEW_LINES`]` - 1`: never focused, never pointed at, never gives an action.
    Preview,
    /// A strip the application draws sprites over (the skin preview): the screen reserves
    /// [`STRIP_CELLS`] cells across the card, draws its plate and tells where it is
    /// ([`SettingsView::strip`]). Never focused, never pointed at, never gives an action.
    Strip,
    /// A line of text (the row's [`RowLabels::label`]) with a badge at its right end: the
    /// badge shows `selected` of the row's [`RowLabels::options`], tinted by the same
    /// index of `tones`. Never focused, never pointed at, never gives an action.
    Status {
        tones: &'static [BadgeKind],
        selected: usize,
    },
    Toggle {
        value: bool,
    },
    Slider {
        min: f64,
        max: f64,
        step: f64,
        value: f64,
    },
    /// A frame-rate slider: a log scale with notches, 0 the unlimited end where the scale has
    /// one ([`RateScale`]). Gives [`RowValue::Slider`] in hertz.
    Rate {
        scale: RateScale,
        value: f64,
    },
    Dropdown {
        options: usize,
        selected: usize,
    },
    /// A choice of 2 to [`crate::widgets::MAX_SEGMENTS`] options shown side by side; the
    /// options must be short. Gives [`RowValue::Choice`] like a dropdown.
    Segmented {
        options: usize,
        selected: usize,
    },
    /// A [`RowKind::Segmented`] without a name above it: the card's title says it.
    SegmentedBare {
        options: usize,
        selected: usize,
    },
}

/// One row: where it is and what it edits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowSpec {
    /// Index of the section it is shown in.
    pub section: usize,
    pub kind: RowKind,
    /// A change only takes effect after the application restarts: the row is marked.
    pub restart_required: bool,
    /// The group (card) the row is in: an index into [`SettingsLabels::groups`]. The rows
    /// of a group must follow one another within their section.
    pub group: u16,
}

/// The state of a row's widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowWidget {
    Key(KeyRow),
    Nav,
    Button,
    Primary,
    Tile,
    Slots(SlotRow),
    Area(AreaEditor),
    Numbers(NumberGrid),
    Filter(FilterHead),
    Chip(bool),
    ChipAdd,
    Hero,
    Steps,
    Hold(Button),
    SkinActions(SkinButtons),
    Note,
    Preview,
    Strip,
    /// The badge shown, an index into the row's options.
    Status(usize),
    Toggle(Toggle),
    Slider(Slider),
    Dropdown(Dropdown),
    Segmented(Segmented),
}

/// A button of the skin's action row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinAction {
    Rename,
    Export,
    /// Confirmed by a hold.
    Delete,
}

impl SkinAction {
    pub const ALL: [SkinAction; 3] = [SkinAction::Rename, SkinAction::Export, SkinAction::Delete];
}

/// The state of the skin's action row: its three buttons and the one the keys are on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinButtons {
    pub buttons: [Button; 3],
    pub focus: u8,
}

impl SkinButtons {
    fn new() -> SkinButtons {
        SkinButtons {
            buttons: [
                Button::new(ButtonKind::Normal),
                Button::new(ButtonKind::Normal),
                Button::new(ButtonKind::Danger).with_hold(&Theme::default()),
            ],
            focus: 1,
        }
    }

    /// The nearest enabled button from `from` in the direction, if any.
    fn step(&self, from: usize, forward: bool) -> Option<usize> {
        let mut i = from;
        loop {
            i = if forward { i + 1 } else { i.checked_sub(1)? };
            match self.buttons.get(i) {
                Some(b) if b.is_enabled() => return Some(i),
                Some(_) => {}
                None => return None,
            }
        }
    }
}

/// A rename in progress: the field that took the place of a dropdown's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rename {
    pub row: usize,
    pub field: TextField,
}

/// The state of a key row: the binding shown and whether it waits for a key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyRow {
    bind: KeyBind,
    value: KeyValue,
    /// A row of the key bindings page ([`RowKind::Bind`]).
    compact: bool,
    /// The second plate of its line.
    alt: bool,
}

impl KeyRow {
    pub fn value(&self) -> KeyValue {
        self.value
    }

    pub fn is_listening(&self) -> bool {
        self.bind.is_listening()
    }

    /// Whether this is a row of the key bindings page.
    pub fn is_compact(&self) -> bool {
        self.compact
    }

    /// Whether this is the second plate of its line.
    pub fn is_alt(&self) -> bool {
        self.alt
    }
}

/// A row's new value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowValue {
    Toggle(bool),
    Slider(f64),
    /// The index of the chosen dropdown option.
    Choice(usize),
}

/// What the screen understands; the application turns keys and mouse events into these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsInput {
    /// Focus the row above, or the option above in an open dropdown.
    Up,
    Down,
    /// Decrease a slider, or step a closed dropdown back.
    Left,
    Right,
    /// [`SettingsInput::Left`] and `Right` with Shift: a rate slider steps by one hertz instead
    /// of to the next notch; anything else takes them as the plain arrows.
    FineLeft,
    FineRight,
    /// Flip a toggle, open a dropdown or choose its highlighted option.
    Activate,
    /// Close an open dropdown, else clear the search, else close the screen.
    Back,
    NextSection,
    PrevSection,
    /// Pointer moved to `x`, `y` in layout units.
    PointerMove {
        x: f32,
        y: f32,
    },
    PointerPress {
        x: f32,
        y: f32,
    },
    /// Wheel: positive `lines` scroll an open dropdown list towards its end, else the rows;
    /// over a rate slider they step it (up raises it).
    Scroll {
        lines: f32,
    },
    /// [`SettingsInput::Scroll`] with Shift held: a rate slider steps by one hertz.
    FineScroll {
        lines: f32,
    },
    /// A typed character: appended to the search (ADR-0095). Control characters are
    /// ignored, and so is a space on an empty search.
    Type(char),
    /// Backspace: erases the last character of the search.
    Erase,
    /// Ctrl+Backspace: erases the last word of the search.
    EraseWord,
    PointerRelease,
    /// An editing key of a text field that is not an arrow: Ctrl+arrows, Home, End,
    /// Delete, Ctrl+A. The plain arrows are [`SettingsInput::Left`] and `Right` (with Shift,
    /// the fine ones), which move the caret where text is being edited.
    Edit(EditKey),
    /// Ctrl+C: leaves the selected text for [`SettingsScreen::take_clip`].
    Copy,
    /// Ctrl+X: [`SettingsInput::Copy`], then erases the selection.
    Cut,
    /// An input the application captured while a key row listens. `Empty` is ignored.
    Captured(KeyValue),
    /// Delete while a key row listens: empties the slot.
    Clear,
    /// The key that activates went up (matters to a hold).
    ActivateRelease,
    /// The key that resets the focused row to its default went down: a hold, as the reset
    /// button's (a no-op on a row that is not changed).
    ResetRow,
    /// The key of [`SettingsInput::ResetRow`] went up.
    ResetRowRelease,
}

/// What the screen asks the application to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsAction {
    Changed {
        row: usize,
        value: RowValue,
    },
    /// The listening key row `row` got `key`. The application binds it, or asks
    /// [`SettingsScreen::ask_conflict`] when it is taken, and refreshes the key rows with
    /// [`SettingsScreen::set_key`].
    KeyCaptured {
        row: usize,
        key: KeyValue,
    },
    /// The listening key row `row` is to be emptied.
    KeyCleared {
        row: usize,
    },
    /// The button row `row` was pressed.
    Pressed {
        row: usize,
    },
    /// The player answered the conflict of `key` and key row `row`: `apply` takes the key
    /// over from its other place, else the old binding stays.
    ConflictResolved {
        row: usize,
        key: KeyValue,
        apply: bool,
    },
    /// The reset button of row `row` was held to the end: the application puts the row's
    /// setting back to its default.
    Reset {
        row: usize,
    },
    /// A button of the skin action row `row` was pressed (delete: held to the end).
    Skin {
        row: usize,
        action: SkinAction,
    },
    /// Enter in the rename field of row `row`: the application reads the text
    /// ([`SettingsScreen::rename_text`]) and either ends the rename
    /// ([`SettingsScreen::end_rename`]) or shows what is wrong with it
    /// ([`SettingsScreen::set_rename_error`]).
    RenameSubmit {
        row: usize,
    },
    /// Button `slot` of the row of buttons `row` was pressed.
    Slot {
        row: usize,
        slot: u8,
    },
    /// The area editor `row` shows a new area: dragged (`done` false, every move) or let go
    /// or nudged (`done` true). In surface units.
    Area {
        row: usize,
        size: [f32; 2],
        centre: [f32; 2],
        done: bool,
    },
    /// Field `field` of the number grid `row` was typed.
    Number {
        row: usize,
        field: u8,
        value: f64,
    },
    /// The filter header `row` was opened or closed by the player.
    Expanded {
        row: usize,
        open: bool,
    },
    Close,
}

/// The question shown when a captured key is already bound elsewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conflict {
    /// The key row being bound.
    pub row: usize,
    pub key: KeyValue,
    /// The key row that holds `key` now, if it is on the screen.
    pub other: Option<usize>,
    /// The highlighted answer: apply the new binding (`true`) or keep the old.
    pub apply: bool,
}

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
    content: Rect,
    /// The width laid out for: the window's, or the panel's.
    width: f32,
    /// The window's height, which an open dropdown list stays within.
    window_height: f32,
    /// One cell, pixels (a row's height for a layout of a single row).
    cell: f32,
    /// A single row laid out label-left, widget-right (the toolbar's popup).
    single: bool,
    /// A single row with its name and value on one line and the slider under them (the
    /// screen before play's quick settings, ADR-0246).
    stacked: bool,
    pin_row: bool,
    row_height: f32,
    label_width: f32,
    theme: Theme,
    /// Pixels per reference unit.
    pub scale: f32,
    /// Cells scrolled off the top of the content area.
    scroll: f32,
}

/// The share of a stacked row its name's line takes (ADR-0246); the track and the value's
/// chip share the rest.
pub(crate) const STACKED_LINE: f32 = 0.4;
/// Where the control of a stacked row starts, as a share of the row: it reaches up under
/// the name's line, so that a track is nearer its own name than the next row's.
const STACKED_CONTROL_TOP: f32 = 0.307;

/// A layout for inputs that do not look at it.
fn layout_none() -> SliderLayout {
    SliderLayout::new(Rect::default(), &Theme::default(), 1.0)
}

impl SettingsLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> SettingsLayout {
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
        self.search_box
    }

    /// Where the search text shows: after the magnifier, before the results counter and the
    /// clear button, which are always given room. Text longer than this is cut and scrolls.
    pub fn search_text(&self) -> Rect {
        let search = self.search_box;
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
        let side = self.search_box.height;
        Rect {
            x: self.search_box.x + self.search_box.width - side,
            y: self.search_box.y,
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
    fn top(&self, slot: usize) -> f32 {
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
        Rect {
            height: f32::from(SECTION_HEAD_CELLS) * self.cell,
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

    fn toggle(&self, slot: usize) -> ToggleLayout {
        // The whole row switches, not only the track.
        ToggleLayout::new(self.inner(slot, TOGGLE_CELLS), &self.theme, self.scale)
    }

    #[cfg(test)]
    fn slider_for_test(&self, slot: usize, grow: Grow) -> SliderLayout {
        self.slider(slot, grow)
    }

    /// Slider geometry shared by drawing, hit-testing and pointer-to-value mapping.
    pub fn slider(&self, slot: usize, grow: Grow) -> SliderLayout {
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
    fn dropdown(&self, slot: usize, count: usize, grow: Grow) -> DropdownLayout {
        let list = DropdownLayout::new(self.widget_g(slot, grow), count, self.scale);
        if self.pin_row {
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

    fn segmented(&self, slot: usize, count: usize, grow: Grow) -> SegmentedLayout {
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
}

/// The widget state a row of `kind` starts with.
pub fn widget_of(kind: RowKind) -> RowWidget {
    match kind {
        RowKind::Key { value } => RowWidget::Key(KeyRow {
            bind: KeyBind::new(),
            value,
            compact: false,
            alt: false,
        }),
        RowKind::Bind { value, alt } => RowWidget::Key(KeyRow {
            bind: KeyBind::new(),
            value,
            compact: true,
            alt,
        }),
        RowKind::Nav | RowKind::NavTo { .. } => RowWidget::Nav,
        RowKind::Device { buttons } => RowWidget::Slots(SlotRow::new(SlotKind::Device, buttons, 0)),
        RowKind::Unsaved => RowWidget::Slots(SlotRow::new(SlotKind::Unsaved, 2, 0)),
        RowKind::MiniButtons { count, danger } => {
            RowWidget::Slots(SlotRow::new(SlotKind::Mini, count, danger))
        }
        RowKind::Area => RowWidget::Area(AreaEditor::new(None)),
        RowKind::Numbers { count, decimals } => {
            RowWidget::Numbers(NumberGrid::new(count, decimals))
        }
        RowKind::Filter { on } => RowWidget::Filter(FilterHead {
            toggle: Toggle::new(on),
            expanded: false,
            closing: 0,
            play: false,
        }),
        RowKind::Sound { on } => RowWidget::Filter(FilterHead {
            toggle: Toggle::new(on),
            expanded: false,
            closing: 0,
            play: true,
        }),
        RowKind::Chip { selected } => RowWidget::Chip(selected),
        RowKind::ChipAdd => RowWidget::ChipAdd,
        RowKind::Hero => RowWidget::Hero,
        RowKind::Steps => RowWidget::Steps,
        RowKind::Button => RowWidget::Button,
        RowKind::Primary => RowWidget::Primary,
        RowKind::Tile => RowWidget::Tile,
        RowKind::Hold => {
            RowWidget::Hold(Button::new(ButtonKind::Danger).with_hold(&Theme::default()))
        }
        RowKind::SkinActions => RowWidget::SkinActions(SkinButtons::new()),
        RowKind::Note => RowWidget::Note,
        RowKind::Preview => RowWidget::Preview,
        RowKind::Strip => RowWidget::Strip,
        RowKind::Status { selected, .. } => RowWidget::Status(selected),
        RowKind::Toggle { value } => RowWidget::Toggle(Toggle::new(value)),
        RowKind::Slider {
            min,
            max,
            step,
            value,
        } => RowWidget::Slider(Slider::new(min, max, step, value)),
        RowKind::Rate { scale, value } => RowWidget::Slider(Slider::rate(scale, value)),
        RowKind::Dropdown { options, selected } => {
            RowWidget::Dropdown(Dropdown::new(options, selected))
        }
        RowKind::Segmented { options, selected } => {
            RowWidget::Segmented(Segmented::new(options, selected))
        }
        RowKind::SegmentedBare { options, selected } => {
            RowWidget::Segmented(Segmented::new(options, selected).bare())
        }
    }
}

/// Gives `input` to the toggle, slider or dropdown `widget` of the row at `slot` of
/// `layout`, in the form it understands; the new value, if it changed. Other widgets give
/// nothing. The screen and the toolbar's popup (ADR-0168) share it. Does not allocate.
pub fn route_value(
    widget: &mut RowWidget,
    input: SettingsInput,
    layout: &SettingsLayout,
    slot: usize,
) -> Option<RowValue> {
    route_value_at(widget, input, layout, slot, 0, 0)
}

/// [`route_value`] whose toggle, slider and segmented control slide to the new value over
/// `slide_ns` from `now_ns` (see [`Theme::control_slide_ms`]).
pub fn route_value_at(
    widget: &mut RowWidget,
    input: SettingsInput,
    layout: &SettingsLayout,
    slot: usize,
    now_ns: u64,
    slide_ns: u64,
) -> Option<RowValue> {
    route_value_grown(
        widget,
        input,
        layout,
        slot,
        Grow::default(),
        now_ns,
        slide_ns,
        slide_ns,
    )
}

pub(crate) fn route_slider(
    slider: &mut Slider,
    input: SettingsInput,
    layout: &SliderLayout,
    now_ns: u64,
    slide_ns: u64,
) -> Option<RowValue> {
    let input = match input {
        // Arrows change one unit. With Shift they follow the slider's step or rate notch.
        SettingsInput::Left => SliderInput::DecreaseUnit,
        SettingsInput::Right => SliderInput::IncreaseUnit,
        SettingsInput::FineLeft => SliderInput::Decrease,
        SettingsInput::FineRight => SliderInput::Increase,
        SettingsInput::Activate => SliderInput::Activate,
        SettingsInput::Type(c) => SliderInput::Type(c),
        SettingsInput::Erase => SliderInput::Erase,
        SettingsInput::EraseWord => SliderInput::EraseWord,
        SettingsInput::Back => SliderInput::Back,
        SettingsInput::Edit(key) => SliderInput::Edit(key),
        // Only while a value is typed; the wheel's lines count downwards.
        SettingsInput::Up => SliderInput::EditStep { up: true },
        SettingsInput::Down => SliderInput::EditStep { up: false },
        SettingsInput::Scroll { lines } | SettingsInput::FineScroll { lines } if lines != 0.0 => {
            SliderInput::EditStep { up: lines < 0.0 }
        }
        SettingsInput::PointerPress { x, y } => SliderInput::PointerPress { x, y },
        SettingsInput::PointerMove { x, y } => SliderInput::PointerMove { x, y },
        SettingsInput::PointerRelease => SliderInput::PointerRelease,
        _ => return None,
    };
    let SliderAction::Changed(value) = slider.input_at(input, layout, now_ns, slide_ns)?;
    Some(RowValue::Slider(value))
}

/// [`route_value_at`] for a row that grew by `grow`, its toggle sliding over `toggle_ns`.
#[allow(clippy::too_many_arguments)]
pub fn route_value_grown(
    widget: &mut RowWidget,
    input: SettingsInput,
    layout: &SettingsLayout,
    slot: usize,
    grow: Grow,
    now_ns: u64,
    slide_ns: u64,
    toggle_ns: u64,
) -> Option<RowValue> {
    Some(match widget {
        RowWidget::Toggle(toggle) => {
            let input = match input {
                SettingsInput::Activate => ToggleInput::Activate,
                SettingsInput::PointerPress { x, y } => ToggleInput::PointerPress { x, y },
                _ => return None,
            };
            let ToggleAction::Changed(v) =
                toggle.input_at(input, &layout.toggle(slot), now_ns, toggle_ns)?;
            RowValue::Toggle(v)
        }
        RowWidget::Slider(slider) => {
            return route_slider(slider, input, &layout.slider(slot, grow), now_ns, slide_ns);
        }
        RowWidget::Dropdown(dropdown) => {
            let open = dropdown.is_open();
            let input = match input {
                SettingsInput::Up => DropdownInput::Up,
                SettingsInput::Down => DropdownInput::Down,
                // Closed, the arrows step the selection; open they do nothing.
                SettingsInput::Left if !open => DropdownInput::Up,
                SettingsInput::Right if !open => DropdownInput::Down,
                SettingsInput::Activate => DropdownInput::Activate,
                SettingsInput::Back => DropdownInput::Back,
                SettingsInput::PointerMove { x, y } => DropdownInput::PointerMove { x, y },
                SettingsInput::PointerPress { x, y } => DropdownInput::PointerPress { x, y },
                SettingsInput::Scroll { lines } => DropdownInput::Scroll { lines },
                _ => return None,
            };
            let layout = layout.dropdown(slot, dropdown.count(), grow);
            let DropdownAction::Selected(i) = dropdown.input(input, &layout)?;
            RowValue::Choice(i)
        }
        RowWidget::Segmented(segmented) => {
            let input = match input {
                SettingsInput::Left => SegmentedInput::Left,
                SettingsInput::Right => SegmentedInput::Right,
                SettingsInput::Activate => SegmentedInput::Activate,
                SettingsInput::PointerPress { x, y } => SegmentedInput::PointerPress { x, y },
                _ => return None,
            };
            let layout = if segmented.is_bare() {
                layout.segmented_bare(slot, segmented.count())
            } else {
                layout.segmented(slot, segmented.count(), grow)
            };
            let SegmentedAction::Changed(i) =
                segmented.input_at(input, &layout, now_ns, slide_ns)?;
            RowValue::Choice(i)
        }
        _ => return None,
    })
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
        let mut top = 0;
        for (section, header) in self.headers[..self.sections].iter().enumerate() {
            if let Some(line) = header
                && (at_end || f32::from(*line) <= scroll + f32::from(SECTION_HEAD_CELLS) / 2.0)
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

    /// Gives the search the text it looks in for each row, lowercased (a row without one
    /// never matches). The application makes it off the hot paths, in the language shown.
    pub fn set_search_texts(&mut self, texts: Arc<[Box<str>]>) {
        self.texts = texts;
        self.refilter();
    }

    /// What the player typed.
    pub fn search(&self) -> &SearchQuery {
        &self.search
    }

    /// Whether the rows shown are the search's results.
    pub fn searching(&self) -> bool {
        !self.search.is_empty()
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

    /// Whether row `row` takes room: not hidden, and matching the search if there is one.
    fn visible(&self, row: usize) -> bool {
        if row >= self.len || self.hidden[row] {
            return false;
        }
        // The page shows its own rows; the list shows them only as search results.
        let on_page = self.is_page_row(row);
        let place = if self.page {
            usize::from(self.section_of[row]) == usize::from(self.page_at)
        } else {
            !on_page || self.searching()
        };
        // The settings of a closed filter are not shown (but a search finds them).
        let folded = !self.searching() && self.parent_filter[row] != u16::MAX && {
            !matches!(
                self.widgets[usize::from(self.parent_filter[row])],
                RowWidget::Filter(f) if f.expanded || f.closing != 0
            )
        };
        place && !folded && (!self.searching() || self.matched[row]) && self.guest_shows(row)
    }

    /// Whether row `row` is a guest.
    fn is_guest(&self, row: usize) -> bool {
        let (first, count) = self.guests;
        row >= usize::from(first) && row < usize::from(first) + usize::from(count)
    }

    /// `layout` as row `row` stands in it.
    fn layout_of(&self, row: usize, layout: &SettingsLayout) -> SettingsLayout {
        if self.is_guest(row) {
            layout.nested()
        } else {
            *layout
        }
    }

    /// A guest shows under a header that is shown, never in a search; other rows pass.
    fn guest_shows(&self, row: usize) -> bool {
        if !self.is_guest(row) {
            return true;
        }
        let owner = usize::from(self.parent_filter[row]);
        !self.searching() && owner < self.len && !self.hidden[owner]
    }

    /// The sound header the guests are under: the open one, else the closing one.
    fn guest_owner(&self) -> Option<usize> {
        let head = |open: bool| {
            (0..self.len).find(|row| {
                matches!(self.widgets[*row], RowWidget::Filter(f)
                    if f.play && (f.expanded || (!open && f.closing != 0)))
            })
        };
        head(true).or_else(|| head(false))
    }

    /// Gives the guests their header and puts them after it in the visual order.
    fn place_guests(&mut self) {
        let owner = self.guest_owner();
        let (first, count) = self.guests;
        let guests = usize::from(first)..usize::from(first) + usize::from(count);
        for row in guests.clone() {
            self.parent_filter[row] = owner.map_or(u16::MAX, |o| o as u16);
        }
        let mut n = 0;
        let order = &mut self.order;
        let mut put = |row: usize| {
            order[n] = row as u16;
            n += 1;
        };
        for row in (0..self.len).filter(|row| !guests.contains(row)) {
            put(row);
            if owner == Some(row) {
                guests.clone().for_each(&mut put);
            }
        }
        if owner.is_none() {
            guests.for_each(put);
        }
    }

    /// Makes the rows `first..first + count` guests: the one set of settings that stands
    /// under the open [`RowKind::Sound`] header, inside its card, whatever group that header
    /// is in. They are of the headers' page section, given after all headers, in a group of
    /// their own. With no header open they are hidden. Does not allocate.
    pub fn set_guests(&mut self, first: usize, count: usize) {
        let first = first.min(self.len);
        let count = count.min(self.len - first);
        self.guests = (first as u16, count as u16);
        self.recompute_slots();
        if !self.shown(self.focus) {
            self.focus = self.first_shown().unwrap_or(0);
        }
    }

    /// The header of the open sound.
    pub fn open_sound(&self) -> Option<usize> {
        (0..self.len)
            .find(|row| matches!(self.widgets[*row], RowWidget::Filter(f) if f.play && f.expanded))
    }

    /// Whether row `row` belongs to the key bindings page.
    fn is_page_row(&self, row: usize) -> bool {
        is_page_section(usize::from(self.section_of[row]))
    }

    /// The group row `row` is shown in: a page row takes the nav row's in the list's search.
    fn group_of(&self, row: usize) -> u16 {
        if self.is_page_row(row) && !self.page {
            self.parents[page_index(usize::from(self.section_of[row]))].1
        } else if self.is_guest(row) && usize::from(self.parent_filter[row]) < self.len {
            // A guest is in its header's card.
            self.groups[usize::from(self.parent_filter[row])]
        } else {
            self.groups[row]
        }
    }

    /// Whether row `row` is among the rows shown: all sections are one list.
    fn shown(&self, row: usize) -> bool {
        self.visible(row)
    }

    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Containers/SearchContainer.cs (match)
    /// Matches the rows against the search: every word a substring of the row's text. Notes
    /// never match. Renumbers the rows, and puts the focus on the first result and the
    /// scroll target on it (the search cleared, back where the list was before the search,
    /// with the focus on the first row there). Does not allocate.
    fn refilter(&mut self) {
        self.compute_matches();
        self.close_dropdowns();
        self.recompute_slots();
        self.pinned = None;
        // The results are the whole list: its first line is a header over the first match.
        self.scroll = if self.searching() {
            0.0
        } else {
            self.before_search
        };
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        let first = if self.searching() {
            self.first_shown()
        } else {
            self.first_at(self.scroll)
        };
        if let Some(row) = first {
            self.focus = row;
        }
    }

    /// Which rows match the search. On the key bindings page the names of a row's key count
    /// as well, and the two plates of a line match together.
    fn compute_matches(&mut self) {
        let texts = Arc::clone(&self.texts);
        let keys = Arc::clone(&self.key_texts);
        let page = self.page;
        // Every word, as typed or as read on the other keyboard layout (ADR-0137).
        with_term_pairs(&self.search, |terms| {
            let hit = |text: &str| {
                terms
                    .iter()
                    .all(|&(term, alt)| text.contains(term) || text.contains(alt))
            };
            for row in 0..self.len {
                self.matched[row] = !is_inert(&self.widgets[row])
                    && (texts.get(row).is_some_and(|text| hit(text))
                        || (page && keys.get(row).is_some_and(|text| hit(text))));
            }
        });
        if page {
            for row in 1..self.len {
                if matches!(&self.widgets[row], RowWidget::Key(k) if k.compact && k.alt) {
                    let either = self.matched[row] || self.matched[row - 1];
                    self.matched[row] = either;
                    self.matched[row - 1] = either;
                }
            }
        }
    }

    /// Opens the key bindings page over the list: the page starts at its top with an empty
    /// search, on the focused row when that is one of its rows (a result of the list's
    /// search), else on its first. The list's place, search and focus are kept for
    /// [`Self::close_page`]. Does not allocate.
    pub fn open_page(&mut self) {
        self.open_page_at(PAGE_SECTION);
    }

    /// [`Self::open_page`] for the page of `section` ([`PAGE_SECTION`] or [`TABLET_SECTION`]).
    pub fn open_page_at(&mut self, section: usize) {
        if self.page || !is_page_section(section) {
            return;
        }
        self.page_at = section as u8;
        let focus = self.focus;
        let on_page = self.is_page_row(focus);
        self.saved = SavedList {
            search: self.search,
            scroll: self.scroll,
            shown: self.shown,
            before_search: self.before_search,
            pinned: self.pinned,
            focus,
        };
        self.close_dropdowns();
        self.page = true;
        self.set_search(SearchQuery::default());
        self.before_search = 0.0;
        self.refilter();
        self.scroll = 0.0;
        self.shown = 0.0;
        self.pinned = None;
        if on_page && self.shown(focus) {
            self.focus = focus;
            self.scroll_to_focus();
            self.shown = self.scroll;
        }
        self.keyboard_focus = true;
        self.sync_key_hints();
    }

    /// Closes the key bindings page: the list is as it was, in place and search, with the
    /// focus where it was (on the nav row, or on the result that opened the page). A
    /// listening row stops. Does not allocate.
    pub fn close_page(&mut self) {
        if !self.page {
            return;
        }
        for row in 0..self.len {
            if let RowWidget::Key(k) = &mut self.widgets[row] {
                k.bind.input::<KeyValue>(
                    KeyBindInput::Back,
                    &KeyBindLayout::new(Rect::default(), 1.0),
                );
            }
        }
        self.page = false;
        let saved = std::mem::take(&mut self.saved);
        self.set_search(saved.search);
        self.compute_matches();
        self.recompute_slots();
        self.before_search = saved.before_search;
        self.scroll = saved.scroll.clamp(0.0, self.max_scroll());
        self.shown = saved.shown.clamp(0.0, self.max_scroll());
        self.pinned = saved
            .pinned
            .filter(|section| self.header(*section).is_some());
        self.focus = if self.shown(saved.focus) {
            saved.focus
        } else {
            self.first_at(self.scroll).unwrap_or(0)
        };
        self.keyboard_focus = true;
        self.sync_key_hints();
    }

    /// Whether a page (key bindings or tablet) is open.
    pub fn page_open(&self) -> bool {
        self.page
    }

    /// The section of the open page's rows.
    pub fn page_section(&self) -> Option<usize> {
        self.page.then_some(usize::from(self.page_at))
    }

    /// Gives the key rows the lowercased names of their keys, which the page's search looks
    /// in besides the action's name. The application builds the `Arc` off the update
    /// thread each time a binding changes; a page search in progress is applied again.
    pub fn set_key_texts(&mut self, texts: Arc<[Box<str>]>) {
        self.key_texts = texts;
        if self.page && self.searching() {
            let (scroll, focus) = (self.scroll, self.focus);
            self.compute_matches();
            self.recompute_slots();
            self.scroll = scroll.clamp(0.0, self.max_scroll());
            if !self.shown(focus) {
                self.focus = self.first_shown().unwrap_or(focus);
            }
        }
    }

    /// Gives the key rows their conflicts: the text of row `i`'s ("D is also Right hit"),
    /// empty for none. A conflicting row gets a red outline and a line with a button under
    /// it, which answers with [`SettingsAction::ConflictResolved`] taking the key there
    /// (the other binding is emptied). Does not allocate.
    pub fn set_key_conflicts(&mut self, conflicts: Arc<[Box<str>]>) {
        self.key_conflicts = conflicts;
        self.sync_key_hints();
    }

    /// The conflict text of key row `row`, empty for none.
    pub fn key_conflict(&self, row: usize) -> &str {
        self.key_conflicts.get(row).map_or("", |t| &**t)
    }

    /// Shows a line under the rows of the page that listen (the keys that end it) or
    /// conflict, and takes it away again: makes the line's rows taller. Does not allocate.
    fn sync_key_hints(&mut self) {
        let mut changed = false;
        let wants = |screen: &SettingsScreen, row: usize| match &screen.widgets[row] {
            RowWidget::Key(k) if k.compact => {
                (k.is_listening() && screen.hotkey_hints) || !screen.key_conflict(row).is_empty()
            }
            _ => false,
        };
        for row in 0..self.len {
            let RowWidget::Key(k) = &self.widgets[row] else {
                continue;
            };
            if !k.compact || k.alt {
                continue;
            }
            let pair = matches!(self.widgets.get(row + 1), Some(RowWidget::Key(a)) if row + 1 < self.len && a.compact && a.alt);
            let on = wants(self, row) || (pair && wants(self, row + 1));
            for r in [row, row + usize::from(pair)] {
                if self.hinted[r] != on {
                    self.hinted[r] = on;
                    changed = true;
                }
            }
        }
        // A lone alternative row has no primary to follow.
        for row in 0..self.len {
            if let RowWidget::Key(k) = &self.widgets[row]
                && k.compact
                && k.alt
                && !matches!(self.widgets.get(row.wrapping_sub(1)), Some(RowWidget::Key(p)) if p.compact && !p.alt)
            {
                let on = wants(self, row);
                if self.hinted[row] != on {
                    self.hinted[row] = on;
                    changed = true;
                }
            }
        }
        if changed {
            self.recompute_slots();
        }
    }

    fn type_char(&mut self, c: char) {
        if c.is_control() || (c.is_whitespace() && self.search.is_empty()) {
            return;
        }
        self.search_focus = true;
        let mut utf8 = [0u8; 4];
        self.search_insert(c.encode_utf8(&mut utf8));
    }

    fn erase(&mut self) {
        self.search_focus = true;
        if self.search_sel.erase(&mut self.search, true, false) {
            self.refilter();
        }
    }

    fn erase_word(&mut self) {
        self.search_focus = true;
        if self.search_sel.erase(&mut self.search, true, true) {
            self.refilter();
        }
    }

    /// Clears the search; returns whether there was one.
    fn clear_search(&mut self) -> bool {
        if self.search.is_empty() {
            return false;
        }
        self.search.clear();
        self.search_sel = Selection::default();
        self.search_scroll = 0.0;
        self.refilter();
        true
    }

    /// The rows shown that can take the focus: not notes.
    fn shown_rows(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.len).filter(|row| self.shown(*row) && !is_inert(&self.widgets[*row]))
    }

    /// The first row of the list that can take the focus.
    fn first_shown(&self) -> Option<usize> {
        self.shown_rows().min_by_key(|row| self.slot(*row))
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
            top = slot.saturating_sub(usize::from(GROUP_HEAD_CELLS));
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

    /// The cells all rate sliders take below their tracks together: tells when one changed.
    fn rate_extra_total(&self) -> u32 {
        self.widgets[..self.len]
            .iter()
            .map(|w| match w {
                RowWidget::Slider(s) => u32::from(s.rate_extra_cells()),
                _ => 0,
            })
            .sum()
    }

    /// The cells row `row` takes.
    pub fn cells(&self, row: usize) -> u16 {
        let renaming = self.rename.is_some_and(|r| r.row == row);
        row_cells_short(&self.widgets[row], self.hinted[row], self.short_hint[row])
            + self.grow[row].total()
            + match &self.widgets[row] {
                RowWidget::Slider(slider) => slider.rate_extra_cells(),
                _ => 0,
            }
            + if renaming {
                rename_cells(self.rename_error.is_some())
            } else {
                0
            }
    }

    /// Tells how many cells row `row`'s wrapped texts add ([`view::measure_rows`]).
    pub fn set_grow(&mut self, row: usize, grow: Grow) {
        if row < self.len && self.grow_set[row] != grow {
            self.grow_set[row] = grow;
            self.recompute_slots();
        }
    }

    /// Tells how many cells each option of dropdown row `row` makes its box grow by when it is
    /// the one shown ([`view::measure_options`]): the box is as tall as the option it shows
    /// needs, not the longest one.
    pub fn set_option_grows(&mut self, row: usize, grows: Arc<[u8]>) {
        if row >= self.len {
            return;
        }
        if self.option_grow.len() <= row {
            self.option_grow.resize(row + 1, Arc::from([]));
        }
        if self.option_grow[row] != grows {
            self.option_grow[row] = grows;
            self.recompute_slots();
        }
    }

    /// The cells row `row`'s wrapped texts add.
    pub fn grow(&self, row: usize) -> Grow {
        self.grow.get(row).copied().unwrap_or_default()
    }

    /// Makes toggle or slider row `row` unchangeable (or changeable again): input to it is
    /// ignored and it is drawn dimmed. Rows of other kinds and unknown rows are left alone.
    pub fn set_disabled(&mut self, row: usize, disabled: bool) {
        if row < self.len {
            self.disabled[row] = disabled;
        }
    }

    /// Whether row `row` is unchangeable.
    pub fn is_disabled(&self, row: usize) -> bool {
        self.disabled.get(row).copied().unwrap_or(false) && row < self.len
    }

    /// Shows or hides the hint text of row `row` ([`RowLabels::hint`]).
    pub fn set_hint(&mut self, row: usize, shown: bool) {
        if row < self.len && self.hinted[row] != shown {
            self.hinted[row] = shown;
            // A toggle's row is taller with its hint.
            self.recompute_slots();
        }
    }

    /// Tells that the hint of row `row` is a single line (or two again): a toggle's row is
    /// shorter with one. The application measures it ([`short_hints`]).
    pub fn set_short_hint(&mut self, row: usize, short: bool) {
        if row < self.len && self.short_hint[row] != short {
            self.short_hint[row] = short;
            self.recompute_slots();
        }
    }

    /// Tells which groups have no title: their cards leave no room for one.
    pub fn set_untitled(&mut self, groups: [u16; MAX_UNTITLED]) {
        if self.untitled != groups {
            self.untitled = groups;
            self.recompute_slots();
        }
    }

    /// What the button of row `row` started is under way (or over): its icon turns
    /// meanwhile, for one turn at least, so that a quick answer is seen too. More than
    /// [`MAX_BUSY`] rows at once are not shown.
    pub fn set_busy(&mut self, row: usize, busy: bool) {
        let now = self.now_ns;
        let row = row as u16;
        let place = self
            .busy
            .iter()
            .position(|(r, until)| *r == row && *until > now);
        match (place, busy) {
            (Some(at), true) => self.busy[at].1 = u64::MAX,
            (Some(at), false) if self.busy[at].1 == u64::MAX => {
                self.busy[at].1 = now + BUSY_SHOWN_NS;
            }
            (None, true) => {
                if let Some(free) = self.busy.iter_mut().find(|(_, until)| *until <= now) {
                    *free = (row, u64::MAX);
                }
            }
            _ => {}
        }
    }

    /// Marks row `row` as differing from its default (or not): the draw side shows a dot by
    /// its name, and a reset button while it holds the focus.
    pub fn set_changed(&mut self, row: usize, changed: bool) {
        if row < self.len {
            self.changed[row] = changed;
        }
    }

    /// Whether row `row` is marked as changed.
    pub fn is_changed(&self, row: usize) -> bool {
        row < self.len && self.changed[row]
    }

    /// The row the reset button is on: the focused one if it is shown, changed and takes
    /// input; the row of a hold in progress till it ends.
    pub fn reset_target(&self) -> Option<usize> {
        let row = if self.reset.hold().is_some_and(|h| h.is_held()) {
            self.reset_row
        } else {
            self.focus
        };
        (row < self.len
            && self.changed[row]
            && self.shown(row)
            && !self.disabled[row]
            && !is_inert(&self.widgets[row])
            && !matches!(self.widgets[row], RowWidget::Key(_))
            // A sound is reset by the button among its settings.
            && !matches!(self.widgets[row], RowWidget::Filter(f) if f.play))
        .then_some(row)
    }

    /// Where the reset button of `row` is under `layout` (scrolled).
    fn reset_bounds(&self, row: usize, layout: &SettingsLayout) -> ButtonLayout {
        ButtonLayout::new(
            layout.reset_pill(self.slot(row), self.cells(row)),
            layout.scale,
        )
    }

    /// Gives the reset button `input` (pointer or key); its action when held to the end.
    fn route_reset(
        &mut self,
        input: ButtonInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let row = self.reset_target()?;
        if matches!(
            input,
            ButtonInput::PointerPress { .. } | ButtonInput::Activate
        ) {
            self.reset_row = row;
        }
        let bounds = self.reset_bounds(row, layout);
        (self.reset.input(input, &bounds, self.now_ns) == Some(ButtonAction::Confirmed))
            .then_some(SettingsAction::Reset { row })
    }

    /// Whether the reset button of the focused row is under the point.
    fn on_reset(&self, layout: &SettingsLayout, x: f32, y: f32) -> bool {
        self.reset_open
            && self
                .reset_target()
                .is_some_and(|row| self.reset_bounds(row, layout).bounds.contains(x, y))
    }

    /// Whether the reset pill is out: the focused changed row has the pointer on it or on
    /// the pill, the keys have the focus, or a hold is on.
    fn pill_open(&self, layout: &SettingsLayout) -> bool {
        let Some(row) = self.reset_target() else {
            return false;
        };
        if self.keyboard_focus || self.reset.hold().is_some_and(|h| h.is_held()) {
            return true;
        }
        let [x, y] = self.pointer;
        let band = layout.row_cells(self.slot(row), self.cells(row));
        band.contains(x, y)
            || layout
                .reset_pill(self.slot(row), self.cells(row))
                .contains(x, y)
    }

    /// Whether the hint of row `row` is a single line.
    pub fn is_short_hint(&self, row: usize) -> bool {
        row < self.len && self.short_hint[row]
    }

    /// Whether the hint of row `row` is shown.
    pub fn is_hinted(&self, row: usize) -> bool {
        self.hinted.get(row).copied().unwrap_or(false) && row < self.len
    }

    /// Hides row `row` or shows it again. A hidden row is not drawn, takes no room (the rows
    /// below move up), cannot be pointed at and is skipped by the focus; its value, disabled
    /// and hint state are kept. If it holds the focus, the focus moves to the next visible
    /// row of the list, else the previous; an open dropdown closes and a listening key row
    /// stops, without an action; a slider being dragged is released (as by
    /// [`SettingsInput::PointerRelease`]: dragging ends, no `Changed`). Unknown rows are left
    /// alone. Does not allocate.
    pub fn set_hidden(&mut self, row: usize, hidden: bool) {
        if row >= self.len || self.hidden[row] == hidden {
            return;
        }
        let at = self.slot(row);
        if hidden && self.active == Some(row) {
            self.set_active(None);
        }
        self.hidden[row] = hidden;
        self.recompute_slots();
        if !hidden {
            return;
        }
        match &mut self.widgets[row] {
            RowWidget::Dropdown(d) => {
                // Closing never changes the selection; the layout is not looked at.
                d.input(
                    DropdownInput::Back,
                    &DropdownLayout::new(Rect::default(), 0, 1.0),
                );
            }
            RowWidget::Key(k) => {
                k.bind.input::<KeyValue>(
                    KeyBindInput::Back,
                    &KeyBindLayout::new(Rect::default(), 1.0),
                );
            }
            RowWidget::Slider(s) => {
                // Release emits nothing, so neither does hiding.
                s.input(SliderInput::PointerRelease, &layout_none());
            }
            _ => {}
        }
        if self.focus == row {
            // Notes take no focus either.
            let next = self
                .shown_rows()
                .filter(|r| self.slot(*r) >= at)
                .min_by_key(|r| self.slot(*r))
                .or_else(|| {
                    self.shown_rows()
                        .filter(|r| self.slot(*r) < at)
                        .max_by_key(|r| self.slot(*r))
                });
            if let Some(next) = next {
                self.focus = next;
            }
        }
    }

    /// Whether row `row` is hidden.
    pub fn is_hidden(&self, row: usize) -> bool {
        self.hidden.get(row).copied().unwrap_or(false) && row < self.len
    }

    /// Shows or hides the key hints under the search box while a query is typed.
    pub fn set_hotkey_hints(&mut self, shown: bool) {
        self.hotkey_hints = shown;
        self.sync_key_hints();
    }

    /// The cells a section header takes: none in a search's results, which show each group
    /// under its path instead.
    fn head_cells(&self) -> usize {
        if self.searching() || self.page {
            0
        } else {
            usize::from(SECTION_HEAD_CELLS)
        }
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
        let mut next = 0_usize;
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
                        next += usize::from(GROUP_TAIL_CELLS);
                    }
                    // The cards of the device, the unsaved bar and the empty state have no
                    // title: less room above them.
                    let head = match &self.widgets[row] {
                        RowWidget::Slots(s) if s.kind == SlotKind::Unsaved => 0,
                        RowWidget::Slots(s) if s.kind == SlotKind::Device => 1,
                        RowWidget::Hero => 1,
                        _ if self.untitled.contains(&self.group_of(row)) => 1,
                        _ => GROUP_HEAD_CELLS,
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
                next += usize::from(GROUP_TAIL_CELLS);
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

    /// Sets the text of the button row that shows a value (an empty text shows the row's
    /// own button label as a placeholder). The application builds the `Arc` off the update
    /// thread; this only stores it.
    pub fn set_value_text(&mut self, text: Arc<str>) {
        self.value_text = text;
    }

    /// Updates a dropdown's options and selected value in place.
    pub fn set_dropdown(&mut self, row: usize, options: usize, selected: usize) {
        if let Some(RowWidget::Dropdown(dropdown)) = self.widgets[..self.len].get_mut(row) {
            let before = dropdown.selected();
            dropdown.reconcile(options, selected);
            if self.picker_row == Some(row) {
                self.picker.set_selected(dropdown.selected());
            }
            if before != dropdown.selected() {
                self.sync_option_grow();
            }
        }
    }

    /// Makes the list of dropdown row `row` a searchable popup over the options `labels`
    /// (the texts the search looks in, as many as the dropdown has options): a search field
    /// takes the typing while the list is open. Call it again when the options change. The
    /// application builds the `Arc` off the update thread; the buffers are made here.
    pub fn set_picker(&mut self, row: usize, labels: Arc<[Box<str>]>, sources: Arc<[Box<str>]>) {
        if let Some(RowWidget::Dropdown(dropdown)) = self.widgets[..self.len].get(row) {
            self.picker_row = Some(row);
            self.picker
                .set_options(labels, sources, dropdown.selected());
        }
    }

    /// Takes the prepared texts `texts` for the list of dropdown row `row`, handing the old
    /// ones back in their place (for another thread to free). Does not allocate.
    pub fn swap_picker(&mut self, row: usize, texts: &mut PickerTexts) {
        if self.picker_row == Some(row)
            && let Some(RowWidget::Dropdown(dropdown)) = self.widgets[..self.len].get(row)
        {
            self.picker.swap_options(texts, dropdown.selected());
        }
    }

    /// The row whose searchable popup is open.
    fn open_picker(&self) -> Option<usize> {
        let row = self.picker_row?;
        let open = self.picker.is_open()
            && matches!(&self.widgets[row], RowWidget::Dropdown(d) if d.is_open());
        open.then_some(row)
    }

    /// Turns the dropdown box of row `row` into a text field holding `name`, selected, for
    /// the player to rename in: Enter asks the application ([`SettingsAction::RenameSubmit`]),
    /// Escape ends it. Other rows' rename ends.
    pub fn begin_rename(&mut self, row: usize, name: &str) {
        if row >= self.len || !matches!(self.widgets[row], RowWidget::Dropdown(_)) {
            return;
        }
        self.close_dropdowns();
        let mut field = TextField::new().with_text(name);
        field.set_focused(true);
        field.select_all();
        self.rename = Some(Rename { row, field });
        self.rename_error = None;
        self.focus = row;
        self.keyboard_focus = true;
        self.recompute_slots();
        self.scroll_to_focus();
    }

    /// Ends the rename, keeping nothing.
    pub fn end_rename(&mut self) {
        if self.rename.take().is_some() {
            self.rename_error = None;
            self.recompute_slots();
        }
    }

    /// Whether a rename is in progress.
    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// The text in the rename field.
    pub fn rename_text(&self) -> Option<&str> {
        self.rename.as_ref().map(|r| r.field.text())
    }

    /// Shows `error` under the rename field in red (the field is outlined), or clears it.
    /// The application builds the `Arc` off the update thread.
    pub fn set_rename_error(&mut self, error: Option<Arc<str>>) {
        if let Some(rename) = &mut self.rename {
            rename.field.set_error(error.is_some());
            let changed = error.is_some() != self.rename_error.is_some();
            self.rename_error = error;
            // The row grows by the error's line, and the rows below it move down.
            if changed {
                self.recompute_slots();
            }
        }
    }

    /// Enables or disables the buttons of the skin action row `row` (rename, export,
    /// delete). A disabled one is dimmed and inert.
    pub fn set_skin_actions(&mut self, row: usize, enabled: [bool; 3]) {
        let now = self.now_ns;
        if let Some(RowWidget::SkinActions(skin)) = self.widgets[..self.len].get_mut(row) {
            for (button, on) in skin.buttons.iter_mut().zip(enabled) {
                if button.is_enabled() != on {
                    button.set_enabled(on, now);
                }
            }
            if !skin.buttons[usize::from(skin.focus)].is_enabled() {
                skin.focus = enabled.iter().position(|e| *e).unwrap_or(0) as u8;
            }
        }
    }

    /// Gives the rows with [`RowLabels::dynamic_label`] their names, indexed by row: an
    /// empty or missing entry keeps the static label. The application builds the `Arc` off
    /// the update thread; this stores it and bumps the generation the view watches.
    pub fn set_dynamic_labels(&mut self, labels: Arc<[Box<str>]>) {
        self.dynamic_labels = labels;
        self.dynamic_generation = self.dynamic_generation.wrapping_add(1);
    }

    /// The texts set by [`Self::set_dynamic_labels`].
    pub fn dynamic_labels(&self) -> &Arc<[Box<str>]> {
        &self.dynamic_labels
    }

    /// The number of times the dynamic labels were set.
    pub fn dynamic_generation(&self) -> u64 {
        self.dynamic_generation
    }

    /// Replaces the range of the slider row `row`, keeping its value (clamped and snapped to
    /// the new range). Other rows are left alone. The view's number of decimals stays the one
    /// from the row's construction step, so choose a step no finer than that.
    pub fn set_slider_range(&mut self, row: usize, min: f64, max: f64, step: f64) {
        if let Some(RowWidget::Slider(slider)) = self.widgets[..self.len].get_mut(row) {
            *slider = Slider::new(min, max, step, slider.value()).with_free(slider.is_free());
        }
    }

    /// Makes slider `row` keep typed and set values exact, outside its range too (ADR-0176).
    pub fn set_slider_free(&mut self, row: usize) {
        if let Some(RowWidget::Slider(slider)) = self.widgets[..self.len].get_mut(row)
            && !slider.is_free()
        {
            *slider = slider.with_free(true);
        }
    }

    /// Sets the badge a status row shows (an index into its options; out of range shows
    /// none).
    pub fn set_status(&mut self, row: usize, selected: usize) {
        if let Some(RowWidget::Status(shown)) = self.widgets[..self.len].get_mut(row) {
            *shown = selected;
        }
    }

    /// Sets what the area preview row draws.
    pub fn set_preview(&mut self, preview: AreaPreview) {
        self.preview = preview;
    }

    /// The text set by [`Self::set_value_text`].
    pub fn value_text(&self) -> &str {
        &self.value_text
    }

    /// Whether a key row waits for a key: the application then gives it every key and mouse
    /// button as [`SettingsInput::Captured`].
    pub fn is_listening(&self) -> bool {
        self.listening_row().is_some()
    }

    /// The key row that waits for a key, if any.
    pub fn listening_row(&self) -> Option<usize> {
        self.widgets[..self.len]
            .iter()
            .position(|w| matches!(w, RowWidget::Key(k) if k.is_listening()))
    }

    /// Shows `value` in key row `row`. Anything else is left alone.
    pub fn set_key(&mut self, row: usize, value: KeyValue) {
        if let Some(RowWidget::Key(k)) = self.widgets[..self.len].get_mut(row) {
            k.value = value;
        }
    }

    /// Shows `value` in toggle row `row`, changed from outside the screen (a hotkey).
    /// Anything else is left alone.
    pub fn set_toggle(&mut self, row: usize, value: bool) {
        if let Some(RowWidget::Toggle(t)) = self.widgets[..self.len].get_mut(row) {
            t.set_at(value, self.now_ns, self.toggle_ns);
        }
    }

    /// Shows `value` in slider row `row`, changed from outside the screen (the volume
    /// overlay, ADR-0145), unless the slider is being dragged. Anything else is left alone.
    pub fn set_slider(&mut self, row: usize, value: f64) {
        if let Some(RowWidget::Slider(s)) = self.widgets[..self.len].get_mut(row)
            && !s.is_dragging()
        {
            s.set_at(value, self.now_ns, self.slide_ns);
            self.recompute_slots();
        }
    }

    /// Shows option `selected` in dropdown or segmented row `row`, changed from outside the
    /// screen (a reset to the default). Anything else is left alone.
    pub fn set_choice(&mut self, row: usize, selected: usize) {
        match self.widgets[..self.len].get_mut(row) {
            Some(RowWidget::Dropdown(d)) => *d = Dropdown::new(d.count(), selected),
            Some(RowWidget::Segmented(g)) => {
                let bare = g.is_bare();
                *g = Segmented::new(g.count(), selected);
                if bare {
                    *g = g.bare();
                }
            }
            _ => {}
        }
        self.sync_option_grow();
    }

    /// Shows `value` in row `row` as [`SettingsScreen::set_toggle`], [`SettingsScreen::set_slider`]
    /// and [`SettingsScreen::set_choice`] do.
    pub fn set_value(&mut self, row: usize, value: RowValue) {
        match value {
            RowValue::Toggle(on) => self.set_toggle(row, on),
            RowValue::Slider(v) => self.set_slider(row, v),
            RowValue::Choice(i) => self.set_choice(row, i),
        }
    }

    /// Asks whether to take `key` for key row `row` although the key row `other` (if on the
    /// screen) has it. The screen answers with [`SettingsAction::ConflictResolved`].
    pub fn ask_conflict(&mut self, row: usize, key: KeyValue, other: Option<usize>) {
        self.conflict = Some(Conflict {
            row,
            key,
            other,
            apply: false,
        });
    }

    /// The question being asked.
    pub fn conflict(&self) -> Option<&Conflict> {
        self.conflict.as_ref()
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

    /// The row with an open dropdown.
    fn open_dropdown(&self) -> Option<usize> {
        self.shown_rows()
            .find(|row| matches!(&self.widgets[*row], RowWidget::Dropdown(d) if d.is_open()))
    }

    fn close_dropdowns(&mut self) {
        self.picker.close();
        for widget in &mut self.widgets[..self.len] {
            if let RowWidget::Dropdown(d) = widget {
                // Closing never changes the selection; the layout is not looked at.
                d.input(
                    DropdownInput::Back,
                    &DropdownLayout::new(Rect::default(), 0, 1.0),
                );
            }
        }
    }

    fn move_focus(&mut self, forward: bool) {
        // Down and up follow the list, whatever the order the rows were given in.
        let at = self.slot(self.focus);
        let next = if forward {
            self.shown_rows()
                .filter(|row| self.slot(*row) > at)
                .min_by_key(|row| self.slot(*row))
        } else {
            self.shown_rows()
                .filter(|row| self.slot(*row) < at)
                .max_by_key(|row| self.slot(*row))
        };
        if let Some(row) = next {
            self.focus = row;
            self.pinned = None;
        }
        self.keyboard_focus = true;
    }

    /// Scrolls to `section`'s header, leaving a search; the sidebar then shows it as the
    /// section at the top even where the list cannot scroll far enough.
    fn switch_section(&mut self, section: usize) {
        self.close_dropdowns();
        self.clear_search();
        if let Some(header) = self.header(section) {
            self.scroll = (header as f32).clamp(0.0, self.max_scroll());
            self.pinned = Some(section);
        }
        if let Some(row) = self.first_row(section) {
            self.focus = row;
        }
        self.keyboard_focus = true;
    }

    /// Goes to the next (or previous) section that has rows shown.
    fn step_section(&mut self, forward: bool) {
        let n = self.sections;
        // From where the list is going, so that quick presses go on.
        let mut section = self.pinned.unwrap_or_else(|| self.section_at(self.scroll));
        for _ in 0..n {
            section = if forward {
                (section + 1) % n
            } else {
                (section + n - 1) % n
            };
            if self.header(section).is_some() {
                self.switch_section(section);
                return;
            }
        }
    }

    /// Gives `input` to row `row`'s widget, if the row may take input: visible and not a
    /// note.
    fn route(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        if !self.shown(row) || is_inert(&self.widgets[row]) {
            return None;
        }
        self.route_widget(row, input, layout)
    }

    /// Gives `input` to row `row`'s widget, in the form that widget understands.
    fn route_widget(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let layout = &self.layout_of(row, layout);
        let slot = self.slot(row);
        let disabled = self.disabled[row];
        let value = match &mut self.widgets[row] {
            RowWidget::Toggle(_) | RowWidget::Slider(_) if disabled => return None,
            RowWidget::Nav => {
                if matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                ) {
                    self.open_page_at(usize::from(self.nav_page[row]));
                }
                return None;
            }
            RowWidget::Key(key) if key.compact && !self.page => {
                // A result of the list's search: it opens the page on this row.
                if matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                ) {
                    self.open_page();
                }
                return None;
            }
            RowWidget::Key(key) if key.compact => {
                // The row was chosen by `row_at`: any press on it starts listening.
                if matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                ) {
                    key.bind.input::<KeyValue>(
                        KeyBindInput::Activate,
                        &KeyBindLayout::new(Rect::default(), layout.scale),
                    );
                }
                return None;
            }
            RowWidget::Key(key) => {
                let input = match input {
                    SettingsInput::Activate => KeyBindInput::Activate,
                    SettingsInput::PointerPress { x, y } => KeyBindInput::PointerPress { x, y },
                    _ => return None,
                };
                // Starting to listen is not for the application to know; it asks the screen.
                key.bind.input::<KeyValue>(
                    input,
                    &KeyBindLayout::new(layout.widget_g(slot, self.grow[row]), layout.scale),
                );
                return None;
            }
            RowWidget::Note | RowWidget::Preview | RowWidget::Strip | RowWidget::Status(_) => {
                return None;
            }
            RowWidget::Slots(_)
            | RowWidget::Area(_)
            | RowWidget::Numbers(_)
            | RowWidget::Filter(_)
            | RowWidget::Chip(_)
            | RowWidget::ChipAdd
            | RowWidget::Steps
            | RowWidget::Hero => {
                return self.route_tablet(row, input, layout).flatten();
            }
            RowWidget::Dropdown(_) if self.picker_row == Some(row) => {
                return self.route_picker(row, input, layout);
            }
            RowWidget::SkinActions(skin) => {
                let rects = layout.skin_buttons_g(slot, self.grow[row]);
                let (at, now, scale) = (self.pointer, self.now_ns, layout.scale);
                let place = |i: usize| ButtonLayout::new(rects[i], scale);
                let mut pressed = None;
                let mut give = |skin: &mut SkinButtons, i: usize, input: ButtonInput| {
                    if matches!(
                        skin.buttons[i].input(input, &place(i), now),
                        Some(ButtonAction::Pressed | ButtonAction::Confirmed)
                    ) {
                        pressed = Some(i);
                    }
                };
                match input {
                    SettingsInput::Left | SettingsInput::Right => {
                        let forward = matches!(input, SettingsInput::Right);
                        if let Some(i) = skin.step(usize::from(skin.focus), forward) {
                            skin.focus = i as u8;
                        }
                    }
                    SettingsInput::Activate => {
                        give(skin, usize::from(skin.focus), ButtonInput::Activate);
                    }
                    SettingsInput::ActivateRelease => {
                        give(skin, 2, ButtonInput::ActivateRelease);
                    }
                    SettingsInput::PointerMove { x, y } => {
                        for i in 0..3 {
                            give(skin, i, ButtonInput::PointerMove { x, y });
                        }
                    }
                    SettingsInput::PointerPress { x, y } => {
                        for (i, rect) in rects.iter().enumerate() {
                            if skin.buttons[i].is_enabled() && rect.contains(x, y) {
                                skin.focus = i as u8;
                            }
                            give(skin, i, ButtonInput::PointerPress { x, y });
                        }
                    }
                    SettingsInput::PointerRelease => {
                        for i in 0..3 {
                            give(skin, i, ButtonInput::PointerRelease { x: at[0], y: at[1] });
                        }
                    }
                    _ => {}
                }
                return pressed.map(|i| SettingsAction::Skin {
                    row,
                    action: SkinAction::ALL[i],
                });
            }
            RowWidget::Button | RowWidget::Primary | RowWidget::Tile => {
                return matches!(
                    input,
                    SettingsInput::Activate | SettingsInput::PointerPress { .. }
                )
                .then_some(SettingsAction::Pressed { row });
            }
            RowWidget::Hold(button) => {
                let at = self.pointer;
                let input = match input {
                    SettingsInput::Activate => ButtonInput::Activate,
                    SettingsInput::ActivateRelease => ButtonInput::ActivateRelease,
                    SettingsInput::PointerMove { x, y } => ButtonInput::PointerMove { x, y },
                    SettingsInput::PointerPress { x, y } => ButtonInput::PointerPress { x, y },
                    SettingsInput::PointerRelease => {
                        ButtonInput::PointerRelease { x: at[0], y: at[1] }
                    }
                    _ => return None,
                };
                let bounds = ButtonLayout::new(layout.button_g(slot, self.grow[row]), layout.scale);
                return (button.input(input, &bounds, self.now_ns)
                    == Some(ButtonAction::Confirmed))
                .then_some(SettingsAction::Pressed { row });
            }
            widget @ (RowWidget::Toggle(_)
            | RowWidget::Slider(_)
            | RowWidget::Dropdown(_)
            | RowWidget::Segmented(_)) => route_value_grown(
                widget,
                input,
                layout,
                slot,
                self.grow[row],
                self.now_ns,
                self.slide_ns,
                self.toggle_ns,
            )?,
        };
        Some(SettingsAction::Changed { row, value })
    }

    /// Gives the searchable popup as many rows as its height cap lets show under `layout`.
    fn sync_picker_rows(&mut self, layout: &SettingsLayout) {
        let Some(row) = self.picker_row else {
            return;
        };
        let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
            return;
        };
        let _ = dropdown;
        self.picker.set_rows(layout.picker_rows());
    }

    /// Applies `input`; `layout` places the rows for pointer input, unscrolled (the screen
    /// scrolls it). Does not allocate.
    pub fn input(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        self.visible_lines = layout.visible_rows();
        let layout = layout.scrolled(self.shown);
        self.sync_picker_rows(&layout);
        if self.scrollbar_input(input, &layout) {
            self.scroll = self.scroll.clamp(0.0, self.max_scroll());
            return None;
        }
        self.track_pointer(input);
        let was_editing = self.editing_row().is_some();
        let extra = self.rate_extra_total();
        let action = self.input_scrolled(input, &layout);
        if self.rate_extra_total() != extra {
            // A rate row grew or shrank by its line: the rows below move.
            self.recompute_slots();
        }
        self.reveal_open_list(&layout);
        // The list stays where it is as the panel slides out.
        if !was_editing
            && action != Some(SettingsAction::Close)
            && matches!(
                input,
                SettingsInput::Up
                    | SettingsInput::Down
                    | SettingsInput::Type(_)
                    | SettingsInput::Erase
                    | SettingsInput::EraseWord
                    | SettingsInput::Edit(_)
                    | SettingsInput::Back
                    | SettingsInput::NextSection
                    | SettingsInput::PrevSection
            )
        {
            self.scroll_to_focus();
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        // A row that started or stopped listening shows or hides its line.
        self.sync_key_hints();
        self.reset_open = self.pill_open(&layout);
        self.sync_edit(&layout);
        self.sync_option_grow();
        action
    }

    /// Re-places the rows when a dropdown now shows an option that needs more or fewer lines
    /// than the one before.
    fn sync_option_grow(&mut self) {
        let stale = (0..self.len).any(|row| {
            matches!(&self.widgets[row], RowWidget::Dropdown(d)
                if self.option_grow.get(row).and_then(|g| g.get(d.selected()))
                    .is_some_and(|v| *v != self.grow[row].value))
        });
        if stale {
            self.recompute_slots();
        }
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

    /// The scrollbar's part of the pointer input (ADR-0173): a press on its track takes hold
    /// of the thumb (jumping first outside it), moves drag it, the release lets go. The
    /// list follows at once. Returns whether the bar took the input.
    fn scrollbar_input(&mut self, input: SettingsInput, layout: &SettingsLayout) -> bool {
        let bar = self.scrollbar(layout);
        let offset = match input {
            SettingsInput::PointerPress { x, y } => {
                if self.conflict.is_some()
                    || self.listening_row().is_some()
                    || self.open_dropdown().is_some()
                {
                    return false;
                }
                self.pointer = [x, y];
                self.bar.press(&bar, self.shown, x, y)
            }
            SettingsInput::PointerMove { x, y } if self.bar.is_dragging() => {
                self.pointer = [x, y];
                self.bar.drag(&bar, y)
            }
            SettingsInput::PointerRelease if self.bar.is_dragging() => {
                self.bar.release();
                return true;
            }
            _ => None,
        };
        let Some(offset) = offset else {
            return false;
        };
        let offset = offset.clamp(0.0, self.max_scroll());
        self.scroll = offset;
        self.shown = offset;
        self.pinned = None;
        true
    }

    /// Keeps where the pointer is, for the hover looks.
    fn track_pointer(&mut self, input: SettingsInput) {
        if let SettingsInput::PointerMove { x, y } | SettingsInput::PointerPress { x, y } = input {
            self.pointer = [x, y];
            self.keyboard_focus = false;
        }
    }

    fn input_scrolled(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        if self.len == 0 {
            return matches!(input, SettingsInput::Back).then_some(SettingsAction::Close);
        }
        if let Some(done) = self.edit_input(input, layout) {
            return done;
        }
        // Shift with an arrow means something to a slider only.
        let input = match input {
            SettingsInput::FineLeft
                if !matches!(
                    self.widgets[self.focus],
                    RowWidget::Slider(_) | RowWidget::Area(_)
                ) =>
            {
                SettingsInput::Left
            }
            SettingsInput::FineRight
                if !matches!(
                    self.widgets[self.focus],
                    RowWidget::Slider(_) | RowWidget::Area(_)
                ) =>
            {
                SettingsInput::Right
            }
            other => other,
        };
        if let Some(conflict) = self.conflict {
            return self.answer(conflict, input, layout);
        }
        if let Some(row) = self.listening_row() {
            return self.listen(row, input);
        }
        if let Some(row) = self.editing_row() {
            return self.edit_value(row, input, layout);
        }
        if self.rename.is_some() {
            return self.rename_input(input);
        }
        if let Some(row) = self.open_picker()
            && matches!(
                input,
                SettingsInput::Type(_) | SettingsInput::Erase | SettingsInput::EraseWord
            )
        {
            return self.route(row, input, layout);
        }
        match input {
            SettingsInput::Up | SettingsInput::Down => {
                if self.open_dropdown().is_some() {
                    return self.route(self.focus, input, layout);
                }
                self.search_focus = false;
                self.move_focus(matches!(input, SettingsInput::Down));
                None
            }
            SettingsInput::Left | SettingsInput::Right
                if matches!(
                    self.widgets[self.focus],
                    RowWidget::Chip(_) | RowWidget::ChipAdd
                ) =>
            {
                self.step_chip(matches!(input, SettingsInput::Right));
                None
            }
            SettingsInput::Left | SettingsInput::Right if matches!(&self.widgets[self.focus], RowWidget::Key(k) if k.compact) =>
            {
                self.step_plate(matches!(input, SettingsInput::Right));
                None
            }
            SettingsInput::Left
            | SettingsInput::Right
            | SettingsInput::FineLeft
            | SettingsInput::FineRight
            | SettingsInput::Activate => self.route(self.focus, input, layout),
            SettingsInput::ActivateRelease => self.route_holds(input, layout),
            SettingsInput::ResetRow => self.route_reset(ButtonInput::Activate, layout),
            SettingsInput::ResetRowRelease => {
                self.route_reset(ButtonInput::ActivateRelease, layout)
            }
            SettingsInput::Back => {
                if let Some(row) = self.open_dropdown() {
                    return self.route(row, input, layout);
                }
                // An active slider lets go first.
                if self.active.take().is_some() {
                    self.sync_active(None);
                    return None;
                }
                // As the search on the song select: Escape clears it before it leaves; on the
                // key bindings page it leaves for the list first.
                if self.clear_search() {
                    return None;
                }
                if self.page {
                    self.close_page();
                    return None;
                }
                Some(SettingsAction::Close)
            }
            SettingsInput::Type(c) => {
                self.type_char(c);
                None
            }
            SettingsInput::Erase => {
                self.erase();
                None
            }
            SettingsInput::EraseWord => {
                self.erase_word();
                None
            }
            SettingsInput::NextSection => {
                self.step_section(true);
                None
            }
            SettingsInput::PrevSection => {
                self.step_section(false);
                None
            }
            SettingsInput::PointerMove { x, y } => {
                if let Some(row) = self.open_dropdown() {
                    return self.route(row, input, layout);
                }
                let dragging = self.shown_rows().find(
                    |row| matches!(&self.widgets[*row], RowWidget::Slider(s) if s.is_dragging()),
                );
                if let Some(row) = dragging {
                    return self.route(row, input, layout);
                }
                if let Some(row) = self.area_dragging() {
                    return self.route_widget(row, input, layout);
                }
                if let Some(row) = self.row_at(layout, x, y) {
                    self.focus = row;
                }
                // A hold dropped when the pointer leaves it, a hover when it enters.
                let reset = if self.reset_target().is_some() {
                    self.route_reset(ButtonInput::PointerMove { x, y }, layout)
                } else {
                    // Off every row: the button forgets its hover.
                    self.reset
                        .input(
                            ButtonInput::PointerMove {
                                x: f32::MIN,
                                y: f32::MIN,
                            },
                            &ButtonLayout::new(Rect::default(), layout.scale),
                            self.now_ns,
                        )
                        .map(|_| SettingsAction::Reset {
                            row: self.reset_row,
                        })
                };
                self.route_holds(input, layout).or(reset)
            }
            SettingsInput::PointerPress { x, y } => {
                // An open list takes the press, inside it or not.
                if let Some(row) = self.open_dropdown() {
                    return self.route(row, input, layout);
                }
                // A press anywhere lets an active slider go; one on a slider takes it.
                self.set_active(None);
                if self.searching() && layout.search_clear().contains(x, y) {
                    self.clear_search();
                    return None;
                }
                if self.page {
                    if layout.back_button().contains(x, y) {
                        self.close_page();
                        return None;
                    }
                    let unbind = self.shown_rows().find(|row| {
                        !self.key_conflict(*row).is_empty()
                            && layout.unbind_button(self.slot(*row)).contains(x, y)
                    });
                    if let Some(row) = unbind {
                        self.focus = row;
                        return self.page_unbind(row);
                    }
                }
                if let Some(section) = layout.tab_at(self.sections, x, y) {
                    // A section's icon leaves the page for the list.
                    self.close_page();
                    if !self.searching() {
                        self.switch_section(section);
                    } else if self.section_counts[section] > 0 {
                        self.jump_in_results(section);
                    }
                    // A section without results is dimmed and does nothing.
                    return None;
                }
                // The pill stands outside the rows: a press on it is not on a row.
                if self.on_reset(layout, x, y) {
                    return self.route_reset(ButtonInput::PointerPress { x, y }, layout);
                }
                let row = self.row_at(layout, x, y)?;
                self.focus = row;
                if self.on_reset(layout, x, y) {
                    return self.route_reset(ButtonInput::PointerPress { x, y }, layout);
                }
                if matches!(self.widgets[row], RowWidget::Slider(_))
                    && !self.disabled[row]
                    && self
                        .layout_of(row, layout)
                        .slider(self.slot(row), self.grow[row])
                        .bounds
                        .contains(x, y)
                {
                    self.set_active(Some(row));
                }
                self.route(row, input, layout)
            }
            SettingsInput::Scroll { lines } | SettingsInput::FineScroll { lines } => {
                // Over an open list the wheel scrolls the list; anywhere else, the panel.
                if let Some(row) = self.open_dropdown()
                    && self.pointer_over_list(row, layout)
                {
                    return self.route(row, SettingsInput::Scroll { lines }, layout);
                }
                // The wheel changes a slider only while it is active and the pointer is on it;
                // anywhere else it scrolls the panel (and lets the slider go).
                if let Some(row) = self.active_slider_under_pointer(layout) {
                    return self.step_slider(
                        row,
                        lines,
                        matches!(input, SettingsInput::FineScroll { .. }),
                        layout,
                    );
                }
                self.set_active(None);
                self.scroll += lines * WHEEL_CELLS;
                self.pinned = None;
                None
            }
            // Captured keys only matter while a key row listens; Delete on a conflicting row
            // of the page takes its key there, as its button does.
            SettingsInput::Clear => self.page_unbind(self.focus),
            SettingsInput::Captured(_)
            | SettingsInput::Edit(_)
            | SettingsInput::Copy
            | SettingsInput::Cut => None,
            SettingsInput::PointerRelease => {
                self.picker_bar.release();
                let mut action = None;
                for row in 0..self.len {
                    if matches!(
                        self.widgets[row],
                        RowWidget::Slider(_)
                            | RowWidget::Hold(_)
                            | RowWidget::SkinActions(_)
                            | RowWidget::Slots(_)
                            | RowWidget::Area(_)
                    ) {
                        // Not `route`: a drag must end wherever the slider is.
                        action = self.route_widget(row, input, layout).or(action);
                    }
                }
                let at = self.pointer;
                let reset =
                    self.route_reset(ButtonInput::PointerRelease { x: at[0], y: at[1] }, layout);
                action.or(reset)
            }
        }
    }

    /// Whether the pointer is over the open list of dropdown row `row`.
    fn pointer_over_list(&self, row: usize, layout: &SettingsLayout) -> bool {
        let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
            return false;
        };
        let [x, y] = self.pointer;
        let boxed = layout.dropdown_at_g(self.slot(row), dropdown.count(), self.grow[row]);
        if self.picker_row == Some(row) {
            self.picker_layout(row, layout).panel.contains(x, y)
        } else {
            boxed.list().contains(x, y)
        }
    }

    /// Where the open searchable popup of row `row` is.
    fn picker_layout(&self, row: usize, layout: &SettingsLayout) -> PickerLayout {
        let count = match &self.widgets[row] {
            RowWidget::Dropdown(d) => d.count(),
            _ => 0,
        };
        let bounds = layout
            .dropdown_at_g(self.slot(row), count, self.grow[row])
            .bounds;
        PickerLayout::with_unit(
            bounds,
            layout.picker_unit(),
            self.picker.shown(),
            self.hotkey_hints,
            layout.scale,
        )
    }

    /// The row of the rate slider whose control is under the pointer, if any.
    fn active_slider_under_pointer(&self, layout: &SettingsLayout) -> Option<usize> {
        let row = self.active?;
        let [x, y] = self.pointer;
        if self.row_at(layout, x, y)? != row {
            return None;
        }
        let layout = self.layout_of(row, layout);
        let at = layout.slider(self.slot(row), self.grow[row]);
        (!self.disabled[row] && at.bounds.contains(x, y)).then_some(row)
    }

    /// The slider the player has clicked: the wheel and the arrows change it by one unit.
    pub fn active_slider(&self) -> Option<usize> {
        self.active
    }

    /// Makes slider `row` active (it shows its ring) or, with `None`, lets the active one go.
    pub fn set_active(&mut self, row: Option<usize>) {
        if self.active != row {
            self.active = row;
            self.sync_active(row);
        }
    }

    /// Shows the ring on the slider that is active and on no other.
    fn sync_active(&mut self, active: Option<usize>) {
        for (i, widget) in self.widgets[..self.len].iter_mut().enumerate() {
            if let RowWidget::Slider(s) = widget {
                s.set_focused(active == Some(i));
            }
        }
    }

    /// The wheel over the active slider: a unit per notch of the wheel, up raises, as the
    /// arrows do (with `fine`, as Shift and the arrows: by the slider's step, a rate's notch).
    fn step_slider(
        &mut self,
        row: usize,
        lines: f32,
        fine: bool,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        if lines == 0.0 || lines.is_nan() {
            return None;
        }
        self.focus = row;
        let up = lines < 0.0;
        let step = match (up, fine) {
            (true, false) => SettingsInput::Right,
            (false, false) => SettingsInput::Left,
            (true, true) => SettingsInput::FineRight,
            (false, true) => SettingsInput::FineLeft,
        };
        let steps = (lines.abs().round() as usize).clamp(1, 8);
        let mut action = None;
        for _ in 0..steps {
            action = self.route_widget(row, step, layout).or(action);
        }
        action
    }

    /// Gives `input` to every hold button, shown or not: a release or a move ends a hold
    /// wherever it is.
    fn route_holds(
        &mut self,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let mut action = None;
        for row in 0..self.len {
            if matches!(
                self.widgets[row],
                RowWidget::Hold(_) | RowWidget::SkinActions(_) | RowWidget::Slots(_)
            ) {
                action = self.route_widget(row, input, layout).or(action);
            }
        }
        action
    }

    /// Input while the rename field has the focus: keys type, Enter asks the application,
    /// Escape ends the rename, the wheel scrolls. The rest waits.
    fn rename_input(&mut self, input: SettingsInput) -> Option<SettingsAction> {
        let rename = self.rename.as_mut()?;
        let row = rename.row;
        let key = match input {
            SettingsInput::Type(c) => TextFieldInput::Type(c),
            SettingsInput::Erase => TextFieldInput::Erase,
            SettingsInput::EraseWord => TextFieldInput::EraseWord,
            SettingsInput::Activate => return Some(SettingsAction::RenameSubmit { row }),
            SettingsInput::Back => {
                self.end_rename();
                return None;
            }
            SettingsInput::Scroll { lines } => {
                self.scroll += lines * WHEEL_CELLS;
                self.pinned = None;
                return None;
            }
            _ => return None,
        };
        // Only the text matters to a keyboard input.
        let none = TextFieldLayout::new(Rect::default(), false, &Theme::default(), 1.0);
        if rename.field.input(key, &none).is_some() && self.rename_error.take().is_some() {
            rename.field.set_error(false);
            // The error's line goes, and the rows below move back up.
            self.recompute_slots();
        }
        None
    }

    /// Input to the searchable list of dropdown row `row`: closed, the dropdown's own rules
    /// (and an opening opens the popup); open, the search field has the keys.
    fn route_picker(
        &mut self,
        row: usize,
        input: SettingsInput,
        layout: &SettingsLayout,
    ) -> Option<SettingsAction> {
        let (slot, grow) = (self.slot(row), self.grow[row]);
        let RowWidget::Dropdown(dropdown) = &self.widgets[row] else {
            return None;
        };
        let count = dropdown.count();
        if !dropdown.is_open() {
            let widget = &mut self.widgets[row];
            let value = route_value_grown(
                widget,
                input,
                layout,
                slot,
                grow,
                self.now_ns,
                self.slide_ns,
                self.toggle_ns,
            );
            if let RowWidget::Dropdown(d) = &self.widgets[row]
                && d.is_open()
            {
                self.picker.open(d.selected());
            }
            return value.map(|value| SettingsAction::Changed { row, value });
        }
        let bounds = layout.dropdown_at_g(slot, count, grow).bounds;
        let popup = PickerLayout::with_unit(
            bounds,
            layout.picker_unit(),
            self.picker.shown(),
            self.hotkey_hints,
            layout.scale,
        );
        // The popup's scrollbar: a press takes hold, moves drag the list, the release lets go.
        let bar = popup.scrollbar(self.picker.matched());
        match input {
            SettingsInput::PointerPress { x, y } if bar.is_scrollable() => {
                let offset = self.picker.first() as f32;
                if let Some(first) = self.picker_bar.press(&bar, offset, x, y) {
                    self.picker.set_first(first.round() as usize);
                    return None;
                }
            }
            SettingsInput::PointerMove { y, .. } if self.picker_bar.is_dragging() => {
                if let Some(first) = self.picker_bar.drag(&bar, y) {
                    self.picker.set_first(first.round() as usize);
                }
                return None;
            }
            SettingsInput::PointerRelease if self.picker_bar.is_dragging() => {
                self.picker_bar.release();
                return None;
            }
            _ => {}
        }
        match input {
            SettingsInput::Type(c) => self.picker.type_char(c),
            SettingsInput::Erase => self.picker.erase(),
            SettingsInput::EraseWord => self.picker.erase_word(),
            SettingsInput::Up => self.picker.up(),
            SettingsInput::Down => self.picker.down(),
            SettingsInput::Scroll { lines } => self.picker.scroll_by(lines),
            SettingsInput::Activate => {
                let option = self.picker.highlighted()?;
                return self.pick(row, option);
            }
            SettingsInput::Back => self.close_picker(row),
            SettingsInput::PointerMove { x, y } => {
                if let Some(slot) = popup.item_at(x, y) {
                    self.picker.highlight_slot(slot);
                }
            }
            SettingsInput::PointerPress { x, y } => {
                if let Some(slot) = popup.item_at(x, y) {
                    self.picker.highlight_slot(slot);
                    let option = self.picker.highlighted()?;
                    return self.pick(row, option);
                }
                // A press on the popup's own parts keeps it open; anywhere else closes it.
                if !popup.panel.contains(x, y) {
                    self.close_picker(row);
                }
            }
            _ => {}
        }
        None
    }

    /// Closes the popup of dropdown row `row` without a choice.
    fn close_picker(&mut self, row: usize) {
        self.picker.close();
        if let RowWidget::Dropdown(d) = &mut self.widgets[row] {
            d.input(
                DropdownInput::Back,
                &DropdownLayout::new(Rect::default(), 0, 1.0),
            );
        }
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
mod tests_tablet;
