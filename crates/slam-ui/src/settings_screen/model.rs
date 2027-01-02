//! What the screen is made of: the rows, their controls, sections and sizes in cells, and
//! what goes in and comes out of the screen.

use super::*;

/// Most rows; more are ignored.
pub const MAX_ROWS: usize = 441;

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

pub(super) const PAGE_COUNT: usize = 4;

/// Whether `section` is a page's: its rows show on the page only.
pub const fn is_page_section(section: usize) -> bool {
    matches!(
        section,
        PAGE_SECTION | TABLET_SECTION | DESIGN_SECTION | SOUNDS_SECTION
    )
}

/// The index of a page section in [`SettingsScreen`]'s per-page tables.
pub(super) const fn page_index(section: usize) -> usize {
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

/// Cells of a row that is a number field alone, and of the line under it (its key hints or
/// what is wrong with the number).
pub const FIELD_ROW_CELLS: u16 = 6;

pub const FIELD_LINE_CELLS: u16 = 3;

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

/// Rows whose buttons can show at once that their work is under way.
pub const MAX_BUSY: usize = 2;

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

/// The cells a row with `widget` takes in the stable interface's panel (ADR-0320), on its
/// grid of sixths of a row ([`crate::theme::stable_cells`]), with the lines a note's text
/// wraps to (`grow`); `None` for the rows that keep their SLAM height there. Names, values
/// and hints do not wrap or show under the row.
pub fn stable_row_cells(widget: &RowWidget, grow: Grow) -> Option<u16> {
    use crate::theme::stable_cells::{BUTTON, ROW};
    match widget {
        RowWidget::Note => Some(ROW + u16::from(grow.label)),
        RowWidget::Toggle(_)
        | RowWidget::Slider(_)
        | RowWidget::Dropdown(_)
        | RowWidget::Status(_)
        | RowWidget::Segmented(_) => Some(ROW),
        RowWidget::Key(key) if !key.compact => Some(ROW),
        RowWidget::Button
        | RowWidget::Primary
        | RowWidget::Hold(_)
        | RowWidget::Nav
        | RowWidget::Tile => Some(BUTTON),
        _ => None,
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
    /// How many cells the name of a slider, dropdown, segmented or key row takes on its
    /// line in the stable interface's panel (ADR-0320), where the control stands after the
    /// name; 0 in SLAM's, where the name is above the control.
    pub inline: u8,
    /// The lines of a dropdown's options with notes (ADR-0321), all zero for a plain
    /// list: measured with the other texts.
    pub notes: crate::widgets::NoteLines,
}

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
pub(super) fn is_inert(widget: &RowWidget) -> bool {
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
    /// A whole number typed into a field across the card, without a name above it: it
    /// belongs to the row over it (ADR-0321). Gives [`RowValue::Slider`].
    Field {
        min: u16,
        max: u16,
        value: u16,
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

/// Where a row stands in the stable interface's panel (ADR-0320), which has its own
/// sections and groups ([`SettingsScreen::set_stable_places`]): its section, its group (an
/// index into [`SettingsLabels::groups`]) and its rank, the rows of the panel standing in
/// the order of their ranks. A row of a page keeps its page section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StablePlace {
    pub section: usize,
    pub group: u16,
    pub rank: u16,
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
    pub(super) fn new() -> SkinButtons {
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
    pub(super) fn step(&self, from: usize, forward: bool) -> Option<usize> {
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
    pub(super) bind: KeyBind,
    pub(super) value: KeyValue,
    /// A row of the key bindings page ([`RowKind::Bind`]).
    pub(super) compact: bool,
    /// The second plate of its line.
    pub(super) alt: bool,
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
    /// [`SettingsInput::Left`] and `Right` with Shift: a slider steps by its own step;
    /// anything else takes them as the plain arrows.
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
    /// over the active slider they step it (up raises it).
    Scroll {
        lines: f32,
    },
    /// [`SettingsInput::Scroll`] with Shift held: the active slider steps by its own step.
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
        RowKind::Field { min, max, value } => {
            RowWidget::Numbers(NumberGrid::field(min, max, value))
        }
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
