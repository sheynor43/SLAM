//! The tablet page's rows (ADR-0213): OpenTabletDriver's area, output mode and filters,
//! edited through its daemon (ADR-0166). They stand in [`TABLET_SECTION`], a page opened
//! by the "Configure tablet" button of the input section, after [`Row::ALL`] on the screen;
//! their indices start at [`FIRST`].
//!
//! The rows come in cards: the device and the unsaved-changes bar, the output mode, the
//! tablet area (an editor to drag, number fields, rotation), the screen area by display,
//! the behaviour, or for the relative mode its sensitivity, the filters as an accordion and
//! the presets as chips; with no daemon, an empty state with a download button instead.
//!
//! The `slam-otd` worker does all I/O. The update thread sends it commands and takes its
//! events without blocking. Taking a new state and editing the draft allocate (the draft
//! copy, the row names, the JSON tree): that happens only on the player's own actions in
//! the open panel, like a navigation.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use slam_otd::model::{ABSOLUTE_MODE, LINUX_ARTIST_MODE, RELATIVE_MODE};
use slam_otd::{
    AbsoluteFlag, Area, AreaKind, Command, Event, OtdService, ProfileView, RelativeField,
    SettingValue, Settings, Snapshot, short_type_name,
};
use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::settings_screen::icons::Icon;
use slam_ui::settings_screen::{
    AreaPreview, RowKind, RowLabels, RowSpec, RowValue, RowWidget, SettingsScreen, TABLET_SECTION,
    Tone,
};
use slam_ui::widgets::ButtonIcon;

use super::rows::Row;
use presets::Preset;
use screens::DisplayInfo;

pub mod presets;
pub mod screens;

/// The section of the rows: the tablet page's.
pub const SECTION: usize = TABLET_SECTION;
/// The first row's index on the screen.
pub const FIRST: usize = Row::ALL.len();
/// Filters of a profile shown; more are left to OTD's own UX.
pub const MAX_FILTERS: usize = 6;
/// Settings of a filter shown.
pub const MAX_PARAMS: usize = 12;
/// Presets shown as chips; more stay in the file.
pub const MAX_CHIPS: usize = 8;
/// How long a command may take before the worker is given up for hung (a Windows pipe
/// read has no timeout): its thread is left blocked and a new one serves the next ask.
const WORKER_TIMEOUT_NS: u64 = 10_000_000_000;
/// Construction step of the filter setting rows: their shown decimals (zeros trimmed).
const FINE_STEP: f64 = 0.001;
/// The groups whose cards have no title.
pub const UNTITLED_GROUPS: [&str; 3] = [
    "settings-group-tablet-device",
    "settings-group-tablet-unsaved",
    "settings-group-tablet-empty",
];

/// One row of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtdRow {
    /// The tablet's name and the daemon's state, with the next-tablet and refresh buttons.
    Device,
    Failed,
    NoTablet,
    /// The bar that says the draft differs from what the daemon has: revert and save.
    Unsaved,
    HeroNotRunning,
    HeroUnsupported,
    /// Opens OTD's download page; shown while no daemon answers.
    Download,
    /// "Check again" of the empty state, and of a failed read.
    Refresh,
    Steps,
    OutputMode,
    /// Says what Artist mode does; shown in it.
    ArtistNote,
    /// The tablet-area editor.
    Area,
    /// Width, height, centre X and Y of the tablet area, in millimetres.
    TabletSize,
    TabletRotation,
    LockAspect,
    /// Full area and centre.
    TabletMini,
    Display,
    WholeScreen,
    /// Width, height, centre X and Y of the screen area on the display, in pixels.
    DisplaySize,
    /// Centre.
    DisplayMini,
    Clipping,
    AreaLimiting,
    RelativeX,
    RelativeY,
    /// "Same for both axes": only in the interface, never stored.
    SameAxes,
    RelativeRotation,
    NoFilters,
    /// An installed filter: on or off; its name replaces the label.
    Filter(u8),
    /// A number setting `.1` of filter `.0`.
    ParamNumber(u8, u8),
    /// A flag setting `.1` of filter `.0`.
    ParamFlag(u8, u8),
    /// The preset `.0`; its name replaces the label.
    Chip(u8),
    ChipAdd,
    /// Apply the chosen preset, delete it (held).
    PresetMini,
}

/// The rows before the filters.
const HEAD: [OtdRow; 27] = {
    use OtdRow::*;
    [
        Device,
        Failed,
        NoTablet,
        Unsaved,
        HeroNotRunning,
        HeroUnsupported,
        Download,
        Refresh,
        Steps,
        OutputMode,
        ArtistNote,
        Area,
        TabletSize,
        TabletRotation,
        LockAspect,
        TabletMini,
        Display,
        WholeScreen,
        DisplaySize,
        DisplayMini,
        Clipping,
        AreaLimiting,
        RelativeX,
        RelativeY,
        SameAxes,
        RelativeRotation,
        NoFilters,
    ]
};
const HEAD_LEN: usize = HEAD.len();
/// The rows after the filters: the chips, the add chip and the buttons.
const TAIL_LEN: usize = MAX_CHIPS + 2;

/// Rows: the head, per filter its header and a number and a flag row per setting, the tail.
const COUNT: usize = HEAD_LEN + MAX_FILTERS * (1 + 2 * MAX_PARAMS) + TAIL_LEN;

const fn all_rows() -> [OtdRow; COUNT] {
    let mut rows = [OtdRow::Device; COUNT];
    let mut n = 0;
    let mut i = 0;
    while i < HEAD_LEN {
        rows[n] = HEAD[i];
        n += 1;
        i += 1;
    }
    let mut f = 0;
    while f < MAX_FILTERS {
        rows[n] = OtdRow::Filter(f as u8);
        n += 1;
        let mut s = 0;
        while s < MAX_PARAMS {
            rows[n] = OtdRow::ParamNumber(f as u8, s as u8);
            rows[n + 1] = OtdRow::ParamFlag(f as u8, s as u8);
            n += 2;
            s += 1;
        }
        f += 1;
    }
    let mut c = 0;
    while c < MAX_CHIPS {
        rows[n] = OtdRow::Chip(c as u8);
        n += 1;
        c += 1;
    }
    rows[n] = OtdRow::ChipAdd;
    rows[n + 1] = OtdRow::PresetMini;
    n += 2;
    assert!(n == COUNT, "COUNT matches the rows listed");
    rows
}

impl OtdRow {
    /// Every row in screen order.
    pub const ALL: [OtdRow; COUNT] = all_rows();

    /// The row at screen index `index`, if it is one of this section's.
    pub fn at(index: usize) -> Option<OtdRow> {
        index
            .checked_sub(FIRST)
            .and_then(|i| Self::ALL.get(i))
            .copied()
    }

    /// This row's screen index.
    pub fn index(self) -> usize {
        FIRST
            + Self::ALL
                .iter()
                .position(|r| *r == self)
                .expect("OtdRow::ALL lists every row")
    }

    fn is_note(self) -> bool {
        matches!(
            self,
            Self::Failed | Self::NoTablet | Self::ArtistNote | Self::NoFilters
        )
    }

    /// The key of the name of the group (card) the row is in; the rows of a group follow
    /// one another.
    pub fn group(self) -> &'static str {
        use OtdRow::*;
        match self {
            Device | Failed | NoTablet => "settings-group-tablet-device",
            Unsaved => "settings-group-tablet-unsaved",
            HeroNotRunning | HeroUnsupported | Download | Refresh | Steps => {
                "settings-group-tablet-empty"
            }
            OutputMode | ArtistNote => "settings-group-tablet-output-mode",
            Area | TabletSize | TabletRotation | LockAspect | TabletMini => {
                "settings-group-tablet-area"
            }
            Display | WholeScreen | DisplaySize | DisplayMini => {
                "settings-group-tablet-screen-area"
            }
            Clipping | AreaLimiting => "settings-group-tablet-behaviour",
            RelativeX | RelativeY | SameAxes | RelativeRotation => "settings-group-tablet-relative",
            NoFilters | Filter(_) | ParamNumber(..) | ParamFlag(..) => {
                "settings-group-tablet-filters"
            }
            Chip(_) | ChipAdd | PresetMini => "settings-group-tablet-presets",
        }
    }

    fn kind(self) -> RowKind {
        let slider = |min: f64, max: f64, step: f64| RowKind::Slider {
            min,
            max,
            step,
            value: min,
        };
        match self {
            _ if self.is_note() => RowKind::Note,
            Self::Device => RowKind::Device { buttons: 2 },
            Self::Unsaved => RowKind::Unsaved,
            Self::HeroNotRunning | Self::HeroUnsupported => RowKind::Hero,
            Self::Download => RowKind::Primary,
            Self::Refresh => RowKind::Button,
            Self::Steps => RowKind::Steps,
            Self::OutputMode => RowKind::SegmentedBare {
                options: mode_options().len(),
                selected: 0,
            },
            Self::Area => RowKind::Area,
            Self::TabletSize => RowKind::Numbers {
                count: 4,
                decimals: 1,
            },
            Self::DisplaySize => RowKind::Numbers {
                count: 4,
                decimals: 0,
            },
            Self::TabletMini => RowKind::MiniButtons {
                count: 2,
                danger: 0,
            },
            Self::DisplayMini => RowKind::MiniButtons {
                count: 1,
                danger: 0,
            },
            Self::PresetMini => RowKind::MiniButtons {
                count: 2,
                danger: 2,
            },
            Self::Display => RowKind::Dropdown {
                options: 1,
                selected: 0,
            },
            Self::TabletRotation | Self::RelativeRotation => slider(-180.0, 180.0, 1.0),
            Self::RelativeX | Self::RelativeY => slider(0.0, 100.0, 0.1),
            Self::ParamNumber(..) => slider(0.0, 1.0, FINE_STEP),
            Self::Filter(_) => RowKind::Filter { on: false },
            Self::Chip(_) => RowKind::Chip { selected: false },
            Self::ChipAdd => RowKind::ChipAdd,
            _ => RowKind::Toggle { value: false },
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Device => "settings-otd-tablet",
            Self::Failed => "settings-otd-failed",
            Self::NoTablet => "settings-otd-no-tablet",
            Self::Unsaved => "settings-tablet-unsaved",
            Self::HeroNotRunning => "settings-tablet-empty-title",
            Self::HeroUnsupported => "settings-tablet-unsupported-title",
            Self::Download => "settings-tablet-empty-download",
            Self::Refresh => "settings-tablet-empty-check",
            Self::Steps => "settings-tablet-empty-steps",
            Self::OutputMode => "settings-tablet-output-mode",
            Self::ArtistNote => "settings-tablet-artist-note",
            Self::Area => "settings-tablet-area-caption",
            Self::TabletSize => "settings-otd-tablet-area",
            Self::TabletRotation | Self::RelativeRotation => "settings-otd-rotation",
            Self::LockAspect => "settings-tablet-keep-aspect",
            Self::TabletMini => "settings-tablet-full-area",
            Self::Display => "settings-tablet-display",
            Self::WholeScreen => "settings-tablet-whole-screen",
            Self::DisplaySize => "settings-otd-display-area",
            Self::DisplayMini => "settings-tablet-centre",
            Self::Clipping => "settings-otd-clipping",
            Self::AreaLimiting => "settings-otd-area-limiting",
            Self::RelativeX => "settings-tablet-horizontal",
            Self::RelativeY => "settings-tablet-vertical",
            Self::SameAxes => "settings-tablet-same-axes",
            Self::NoFilters => "settings-otd-no-filters",
            Self::Filter(_) => "settings-otd-filter",
            Self::ParamNumber(..) | Self::ParamFlag(..) => "settings-otd-filter-setting",
            Self::Chip(_) => "settings-otd-preset-next",
            Self::ChipAdd => "settings-tablet-preset-add",
            Self::PresetMini => "settings-tablet-preset-apply",
        }
    }

    fn unit_key(self) -> Option<&'static str> {
        Some(match self {
            Self::TabletSize => "settings-tablet-unit-mm",
            Self::DisplaySize => "settings-tablet-unit-px",
            Self::TabletRotation | Self::RelativeRotation => "settings-unit-degrees",
            Self::RelativeX | Self::RelativeY => "settings-tablet-unit-px-mm",
            _ => return None,
        })
    }

    /// The row's name comes from the daemon's data (or is built at runtime).
    fn dynamic(self) -> bool {
        matches!(
            self,
            Self::Device
                | Self::Area
                | Self::Chip(_)
                | Self::Filter(_)
                | Self::ParamNumber(..)
                | Self::ParamFlag(..)
        )
    }

    /// Rows that edit the draft: disabled while a command is in flight.
    fn edits(self) -> bool {
        matches!(
            self,
            Self::OutputMode
                | Self::Area
                | Self::TabletSize
                | Self::TabletRotation
                | Self::LockAspect
                | Self::TabletMini
                | Self::Display
                | Self::WholeScreen
                | Self::DisplaySize
                | Self::DisplayMini
                | Self::Clipping
                | Self::AreaLimiting
                | Self::RelativeX
                | Self::RelativeY
                | Self::SameAxes
                | Self::RelativeRotation
                | Self::Filter(_)
                | Self::ParamNumber(..)
                | Self::ParamFlag(..)
                | Self::PresetMini
        )
    }
}

/// The output modes offered, in option order: the built-in ones of this platform.
fn mode_options() -> &'static [&'static str] {
    slam_otd::builtin_output_modes()
}

fn mode_key(path: &str) -> &'static str {
    match path {
        ABSOLUTE_MODE => "settings-otd-mode-absolute",
        RELATIVE_MODE => "settings-otd-mode-relative",
        LINUX_ARTIST_MODE => "settings-otd-mode-artist",
        _ => "settings-otd-mode-other",
    }
}

fn demo_result(sample: &str) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(sample).expect("the sample is JSON")["result"].clone()
}

/// The section's row specs, in screen order.
pub fn specs<'a>(groups: &'a [&'a str]) -> impl Iterator<Item = RowSpec> + 'a {
    OtdRow::ALL.iter().map(|row| RowSpec {
        section: SECTION,
        kind: row.kind(),
        restart_required: false,
        group: super::rows::group_index(groups, row.group()),
    })
}

/// The section's row texts in the language of `localizer`.
pub fn labels(localizer: &Localizer) -> impl Iterator<Item = RowLabels> + '_ {
    let text = |key: &str| localizer.format(key, None).into_owned();
    OtdRow::ALL.iter().map(move |row| {
        let options = match row {
            OtdRow::OutputMode => mode_options().iter().map(|m| text(mode_key(m))).collect(),
            OtdRow::Unsaved => vec![text("settings-tablet-revert"), text("settings-tablet-save")],
            OtdRow::TabletSize | OtdRow::DisplaySize => vec![
                text("settings-tablet-width"),
                text("settings-tablet-height"),
                text("settings-tablet-x"),
                text("settings-tablet-y"),
            ],
            OtdRow::TabletMini => vec![
                text("settings-tablet-full-area"),
                text("settings-tablet-centre"),
            ],
            OtdRow::DisplayMini => vec![text("settings-tablet-centre")],
            OtdRow::PresetMini => vec![
                text("settings-tablet-preset-apply"),
                text("settings-tablet-preset-delete"),
            ],
            OtdRow::Display => vec![text("settings-tablet-all-displays")],
            _ => Vec::new(),
        };
        let icon = |i: Icon| Some(ButtonIcon::Msdf(i));
        let (icon_main, icons) = match row {
            OtdRow::HeroNotRunning | OtdRow::HeroUnsupported => (icon(Icon::Warning), Vec::new()),
            OtdRow::Download => (icon(Icon::Download), Vec::new()),
            OtdRow::Refresh => (icon(Icon::Reset), Vec::new()),
            OtdRow::TabletMini => (None, vec![icon(Icon::Maximize), icon(Icon::Centre)]),
            OtdRow::DisplayMini => (None, vec![icon(Icon::Centre)]),
            _ => (None, Vec::new()),
        };
        let label = text(row.label_key());
        // The card's title is the mode row's name: nothing above the segments.
        let shown_label = if *row == OtdRow::OutputMode {
            String::new()
        } else {
            label.clone()
        };
        RowLabels {
            button: match row {
                OtdRow::Download | OtdRow::Refresh => label.clone(),
                _ => String::new(),
            },
            subtitle: match row {
                OtdRow::HeroNotRunning => text("settings-tablet-empty-body"),
                OtdRow::HeroUnsupported => text("settings-otd-unsupported"),
                _ => String::new(),
            },
            label: shown_label,
            unit: row.unit_key().map(text).unwrap_or_default(),
            options,
            shows_value: false,
            trim_zeros: matches!(
                row.kind(),
                RowKind::Slider { step, .. } if step < 1.0
            ),
            zero_text: String::new(),
            hint: String::new(),
            dynamic_label: row.dynamic(),
            icon: icon_main,
            icons,
            centred: matches!(row, OtdRow::Download | OtdRow::Refresh),
            external: matches!(row, OtdRow::Download),
            picker: None,
            field: Default::default(),
            notes: Default::default(),
        }
    })
}

/// What the section searches in, per row: like the other rows'.
pub fn search_keys() -> impl Iterator<Item = &'static str> {
    OtdRow::ALL.iter().map(|row| row.label_key())
}

/// Where the daemon stands, as last heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// Nothing heard yet.
    Unknown,
    NotRunning,
    Unsupported,
    /// The last command failed; a draft taken before stays editable.
    Failed,
    Ready,
}

/// What a button press asks of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Nothing,
    /// Open OTD's download page.
    Download,
}

/// A step of the screenshots' fake daemon (`just settings-shots`): states the page is put in
/// without a daemon.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demo {
    /// A tablet with a profile, as OTD 0.6 gives it.
    Connected,
    /// OTD answered with an empty tablet list.
    NoTablet,
    NotRunning,
    Relative,
    Artist,
    /// An edit the daemon does not have yet: the unsaved bar shows.
    Dirty,
    /// Two displays, the screen area by display with its fields shown.
    Displays,
    /// Three saved presets.
    Presets,
}

/// Measures a chip's text: its width in cells ([`slam_ui::settings_screen::measure_chip`]).
pub type ChipMeasure = Box<dyn Fn(&str, bool) -> f32 + Send>;

/// The section's state on the update thread.
pub struct OtdSection {
    /// Whether the section talks to the daemon; off in unit tests, which must not reach a
    /// daemon running on the machine.
    enabled: bool,
    /// The daemon was asked since the panel opened.
    asked: bool,
    /// The [`UNTITLED_GROUPS`] as the screen indexes them.
    untitled: [u16; UNTITLED_GROUPS.len()],
    /// When the update thread first saw the worker busy with the commands in flight.
    busy_since: Option<u64>,
    service: Option<OtdService>,
    status: Status,
    snapshot: Option<Box<Snapshot>>,
    /// The settings being edited; `SetSettings` sends them on Apply.
    draft: Option<Settings>,
    dirty: bool,
    /// The connected tablet edited, an index into the snapshot's tablets.
    tablet: usize,
    /// Number settings' slider ranges per filter, fixed when the state arrives so dragging
    /// does not move them.
    ranges: [[(f64, f64, f64); MAX_PARAMS]; MAX_FILTERS],
    /// Per screen row: the daemon's names (empty: the static label).
    names: Arc<[Box<str>]>,
    /// The names of rows outside this section that share the dynamic labels: the update
    /// status line (ADR-0185) and the key bindings button's summary. Kept across renewals
    /// of the names.
    extra: Vec<(usize, Box<str>)>,
    /// Saved presets and the selected one (ADR-0176).
    presets: Vec<Preset>,
    preset: usize,
    presets_path: Option<PathBuf>,
    /// The presets file is being read on a thread.
    presets_rx: Option<Receiver<Vec<Preset>>>,
    presets_read: bool,
    /// The displays SDL lists, and the choice shown: an index, or the count for all.
    displays: Vec<DisplayInfo>,
    display_choice: usize,
    /// "Whole screen" and "Same for both axes": states of the interface, not the daemon's.
    whole: bool,
    same_axes: bool,
    /// Where the pen is over the tablet's surface, when known.
    pen: Option<[f32; 2]>,
    /// The screen and tablet areas of the profile shown while it maps absolutely: what the
    /// pen's place is worked out from, kept so that polling does not allocate.
    pen_map: Option<(Area, Area)>,
    /// The language of the texts built here, and how a chip's width is measured.
    localizer: Option<Arc<Localizer>>,
    measure: Option<ChipMeasure>,
    /// The chip texts last measured, to measure again only when they change.
    chips_seen: Vec<Box<str>>,
}

impl Default for OtdSection {
    fn default() -> Self {
        Self {
            enabled: !cfg!(test),
            asked: false,
            untitled: UNTITLED_GROUPS
                .map(|key| super::rows::group_index(&super::rows::group_keys(), key)),
            busy_since: None,
            service: None,
            status: Status::Unknown,
            snapshot: None,
            draft: None,
            dirty: false,
            tablet: 0,
            ranges: [[(0.0, 1.0, 0.01); MAX_PARAMS]; MAX_FILTERS],
            names: Arc::from([]),
            extra: Vec::new(),
            presets: Vec::new(),
            preset: 0,
            presets_path: None,
            presets_rx: None,
            presets_read: false,
            displays: Vec::new(),
            display_choice: 0,
            whole: false,
            same_axes: false,
            pen: None,
            pen_map: None,
            localizer: None,
            measure: None,
            chips_seen: Vec::new(),
        }
    }
}

impl OtdSection {
    /// No daemon is asked from now on (the screenshots' fake one stands in).
    #[doc(hidden)]
    pub fn disable_daemon(&mut self) {
        self.enabled = false;
    }

    /// Puts the page in the state of `step` without a daemon. For the screenshots.
    #[doc(hidden)]
    pub fn demo(&mut self, step: Demo) {
        // No daemon is asked: the page shows what the steps put in.
        self.enabled = false;
        match step {
            Demo::Connected | Demo::NoTablet => {
                let snapshot = Box::new(Snapshot {
                    app: slam_otd::AppInfo::from_value(&demo_result(include_str!(
                        "../../../slam-otd/tests/data/get_application_info.json"
                    )))
                    .expect("the sample is valid"),
                    tablets: if step == Demo::Connected {
                        slam_otd::model::parse_tablets(&demo_result(include_str!(
                            "../../../slam-otd/tests/data/get_tablets_ctl470.json"
                        )))
                        .expect("the sample is valid")
                    } else {
                        Vec::new()
                    },
                    settings: {
                        let mut settings = Settings::from_value(demo_result(include_str!(
                            "../../../slam-otd/tests/data/get_settings.json"
                        )))
                        .expect("the sample is valid");
                        // A plausible area: 16:9, unturned, in the middle of the tablet.
                        let _ = settings.set_area(
                            0,
                            AreaKind::Tablet,
                            Area {
                                width: 62.4,
                                height: 35.1,
                                x: 73.6,
                                y: 46.0,
                                rotation: 0.0,
                            },
                        );
                        settings
                    },
                });
                self.pen = (step == Demo::Connected).then_some([78.0, 44.0]);
                self.take(Event::Snapshot(snapshot));
            }
            Demo::NotRunning => self.take(Event::NotRunning),
            Demo::Relative => {
                let at = mode_options().iter().position(|m| *m == RELATIVE_MODE);
                self.apply(OtdRow::OutputMode, RowValue::Choice(at.unwrap_or(1)));
            }
            Demo::Artist => {
                let at = mode_options().iter().position(|m| *m == LINUX_ARTIST_MODE);
                self.apply(OtdRow::OutputMode, RowValue::Choice(at.unwrap_or(0)));
            }
            Demo::Dirty => self.set_tablet_area([70.0, 39.4], [80.0, 50.0]),
            Demo::Displays => {
                self.set_displays(vec![
                    DisplayInfo {
                        name: "Mi Monitor".into(),
                        bounds: [0, 0, 1920, 1080],
                    },
                    DisplayInfo {
                        name: "DELL U2723QE".into(),
                        bounds: [1920, 0, 2560, 1440],
                    },
                ]);
                self.apply(OtdRow::WholeScreen, RowValue::Toggle(false));
            }
            Demo::Presets => {
                if let Some((index, _)) = self.profile()
                    && let Some(profile) = self.draft.as_ref().and_then(|d| d.profile_preset(index))
                {
                    for name in ["Aim \u{b7} small", "Stream \u{b7} large", "Old area"] {
                        self.presets.push(Preset {
                            name: name.into(),
                            profile: profile.clone(),
                        });
                    }
                    self.preset = 0;
                    self.chips_seen.clear();
                    self.renew();
                }
            }
        }
    }

    /// A section keeping its presets in `path` (none: they last only for the session).
    pub fn new(presets_path: Option<PathBuf>) -> Self {
        Self {
            presets_path,
            ..Self::default()
        }
    }

    /// Gives the section the language its texts are built in, and how a preset chip's text
    /// is measured (the panel's fonts and layout). Call it as the panel opens.
    pub fn set_text_sources(&mut self, localizer: Arc<Localizer>, measure: Option<ChipMeasure>) {
        self.localizer = Some(localizer);
        self.measure = measure;
        self.chips_seen.clear();
        self.renew();
    }

    /// The displays SDL lists, in its order (names and bounds on the virtual screen). The
    /// screen area's display follows the area OTD has again.
    pub fn set_displays(&mut self, list: Vec<DisplayInfo>) {
        if self.displays == list {
            return;
        }
        self.displays = list;
        self.display_choice = self.display_choice.min(self.displays.len());
        self.accept_ui_state();
    }

    /// Ask once on opening the panel so the input section can name the tablet.
    /// Only an explicit refresh may replace unapplied edits.
    pub fn panel_opened(&mut self) {
        self.asked = true;
        if !self.dirty {
            self.ask();
        }
    }

    /// Whether an answer of the daemon has been taken (or the worker given up for failed),
    /// and the presets file read.
    pub fn has_answer(&self) -> bool {
        self.status != Status::Unknown && self.presets_rx.is_none()
    }

    /// Whether the section talks to a daemon (not in tests, nor in the screenshots).
    pub fn is_live(&self) -> bool {
        self.enabled
    }

    /// Shows where the pen is: `cursor`, the system cursor on the desktop, mapped back through
    /// the screen area into the tablet area (Absolute and Artist only, while the cursor is
    /// inside the screen area). Sets the area editor's pen dot when it moved by more than
    /// 0.05 mm or appeared or went. Does not allocate.
    pub fn update_pen(&mut self, cursor: Option<[f32; 2]>, screen: &mut SettingsScreen) {
        let pen = match (cursor, &self.pen_map) {
            (Some(c), Some((display, tablet))) => screens::pen_on_surface(c, display, tablet),
            _ => None,
        };
        let moved = match (pen, self.pen) {
            (None, None) => false,
            (Some(a), Some(b)) => (a[0] - b[0]).abs() > 0.05 || (a[1] - b[1]).abs() > 0.05,
            _ => true,
        };
        if moved {
            self.pen = pen;
            screen.set_area_pen(OtdRow::Area.index(), pen);
        }
    }

    /// The tablet's name or connection status on the input section's button.
    pub fn summary(&self) -> String {
        match (
            self.status,
            self.snapshot
                .as_ref()
                .and_then(|s| s.tablets.get(self.tablet)),
        ) {
            (Status::Ready | Status::Failed, Some(t)) => t.name.clone(),
            (Status::Ready, None) => self.fmt("settings-tablet-none-connected", None),
            (Status::NotRunning, _) => {
                format!("\n{}", self.fmt("settings-tablet-not-running", None))
            }
            (Status::Unsupported, _) => self.fmt("settings-otd-unsupported", None),
            (Status::Failed, None) => self.fmt("settings-otd-failed", None),
            (Status::Unknown, _) if self.asked => self.fmt("settings-tablet-checking", None),
            _ => String::new(),
        }
    }

    fn fmt(&self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        match &self.localizer {
            Some(l) => l.format(key, args).into_owned(),
            None => key.to_owned(),
        }
    }

    /// Starts the worker if needed and asks for the daemon's state. Allocates on the first
    /// call (the thread).
    fn ask(&mut self) {
        if !self.enabled {
            return;
        }
        if !self.presets_read
            && let Some(path) = &self.presets_path
        {
            self.presets_read = true;
            self.presets_rx = Some(presets::read_in_background(path.clone()));
        }
        if self.service.is_none() {
            match OtdService::spawn() {
                Ok(service) => self.service = Some(service),
                Err(e) => {
                    tracing::warn!("OpenTabletDriver worker: {e}");
                    self.status = Status::Failed;
                    return;
                }
            }
        }
        if !self.busy() {
            self.send(Command::Refresh);
        }
    }

    /// Sends `command`; a stopped worker is dropped, and the next ask starts another.
    fn send(&mut self, command: Command) {
        if let Some(service) = &mut self.service
            && !service.send(command)
        {
            tracing::warn!("OpenTabletDriver worker stopped");
            self.service = None;
            self.status = Status::Failed;
        }
    }

    fn busy(&self) -> bool {
        self.service.as_ref().is_some_and(OtdService::is_busy)
    }

    /// Takes the worker's events at `now_ns`; gives a worker busy for too long up. Returns
    /// whether the rows need a refresh. Does not allocate without news.
    pub fn poll(&mut self, now_ns: u64) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.presets_rx
            && let Ok(mut read) = rx.try_recv()
        {
            // Presets saved before the file arrived stay, after the ones read.
            read.append(&mut self.presets);
            self.presets = read;
            self.presets_rx = None;
            self.renew();
            changed = true;
        }
        while let Some(event) = self.service.as_mut().and_then(OtdService::try_event) {
            changed = true;
            self.busy_since = None;
            self.take(event);
        }
        if self.busy() {
            let since = *self.busy_since.get_or_insert(now_ns);
            if now_ns.saturating_sub(since) > WORKER_TIMEOUT_NS {
                tracing::warn!("OpenTabletDriver did not answer; giving the worker up");
                // Dropping the handle detaches the blocked thread; it ends with the pipe.
                self.service = None;
                self.busy_since = None;
                self.status = Status::Failed;
                changed = true;
            }
        } else {
            self.busy_since = None;
        }
        changed
    }

    /// Takes one worker event.
    fn take(&mut self, event: Event) {
        match event {
            Event::NotRunning => self.status = Status::NotRunning,
            Event::Unsupported { version } => {
                tracing::info!("OpenTabletDriver {version} is not supported");
                self.status = Status::Unsupported;
            }
            Event::Failed(_) => self.status = Status::Failed,
            Event::Snapshot(snapshot) | Event::Applied(snapshot) => {
                self.status = Status::Ready;
                self.draft = Some(snapshot.settings.clone());
                self.dirty = false;
                self.tablet = self.tablet.min(snapshot.tablets.len().saturating_sub(1));
                self.snapshot = Some(snapshot);
                self.accept_ui_state();
            }
        }
    }

    /// The edited profile's index in the draft and its view.
    fn profile(&self) -> Option<(usize, ProfileView)> {
        let tablet = self.snapshot.as_ref()?.tablets.get(self.tablet)?;
        let draft = self.draft.as_ref()?;
        let index = draft.profile_index(&tablet.name)?;
        Some((index, draft.profile(index)?))
    }

    /// The absolute settings of the edited tablet's profile as the daemon has them (the
    /// accepted snapshot), if it maps absolutely.
    fn applied_absolute(&self) -> Option<slam_otd::AbsoluteView> {
        let snapshot = self.snapshot.as_ref()?;
        let tablet = snapshot.tablets.get(self.tablet)?;
        let index = snapshot.settings.profile_index(&tablet.name)?;
        let view = snapshot.settings.profile(index)?;
        let absolute = view.is_absolute();
        view.absolute.filter(|_| absolute)
    }

    fn surface(&self) -> [f32; 2] {
        self.snapshot
            .as_ref()
            .and_then(|s| s.tablets.get(self.tablet))
            .map_or([0.0, 0.0], |t| [t.width_mm, t.height_mm])
    }

    /// Takes the interface-only state from the profile as the daemon has it: the display the
    /// screen area's centre is on, whether the area covers it, whether both axes agree.
    /// Allocates (the names).
    fn accept_ui_state(&mut self) {
        if let Some((_, p)) = self.profile() {
            if let Some(a) = p.absolute.as_ref().filter(|_| p.is_absolute()) {
                self.display_choice = screens::pick(&self.displays, &a.display);
                self.whole = screens::bounds_of(&self.displays, self.display_choice)
                    .is_some_and(|b| screens::is_whole(&a.display, b));
            }
            if let Some(r) = &p.relative {
                self.same_axes = r.x_sensitivity == r.y_sensitivity;
            }
        }
        self.renew();
    }

    /// The bounds of the display shown, which the screen area's fields are relative to.
    fn bounds(&self) -> [i32; 4] {
        screens::bounds_of(&self.displays, self.display_choice).unwrap_or([0; 4])
    }

    /// Fixes the filter settings' slider ranges and the row names for the profile shown.
    fn renew(&mut self) {
        let profile = self.profile().map(|(_, p)| p);
        if let Some(p) = &profile {
            for (f, filter) in p.filters.iter().take(MAX_FILTERS).enumerate() {
                for (s, setting) in filter.settings.iter().take(MAX_PARAMS).enumerate() {
                    self.ranges[f][s] = param_range(&setting.value);
                }
            }
        }
        self.names = self.row_names(profile.as_ref());
    }

    /// Keep identifiers intact in the draft. Unknown plugins retain their own names.
    fn filter_words(&self, name: &str) -> String {
        let Some(localizer) = &self.localizer else {
            return split_words(name);
        };
        let key = match name {
            "RadialFollowSmoothingScreenSpace" => {
                "settings-otd-radial-follow-smoothing-screen-space"
            }
            "RadialFollowSmoothingTabletSpace" => {
                "settings-otd-radial-follow-smoothing-tablet-space"
            }
            "NoiseReduction" => "settings-otd-noise-reduction",
            "Smoothing" => "settings-otd-smoothing",
            "Antichatter" => "settings-otd-antichatter",
            "OuterRadius" => "settings-otd-outer-radius",
            "InnerRadius" => "settings-otd-inner-radius",
            "SmoothingCoefficient" => "settings-otd-smoothing-coefficient",
            "SoftKneeScale" => "settings-otd-soft-knee-scale",
            "SmoothingLeakCoefficient" => "settings-otd-smoothing-leak-coefficient",
            "Samples" => "settings-otd-samples",
            "DistanceThreshold" => "settings-otd-distance-threshold",
            "Latency" => "settings-otd-latency",
            "Frequency" => "settings-otd-frequency",
            "AntichatterStrength" => "settings-otd-antichatter-strength",
            "AntichatterMultiplier" => "settings-otd-antichatter-multiplier",
            "AntichatterOffsetX" => "settings-otd-antichatter-offset-x",
            "AntichatterOffsetY" => "settings-otd-antichatter-offset-y",
            "PredictionEnabled" => "settings-otd-prediction-enabled",
            "PredictionStrength" => "settings-otd-prediction-strength",
            "PredictionSharpness" => "settings-otd-prediction-sharpness",
            "PredictionOffsetX" => "settings-otd-prediction-offset-x",
            "PredictionOffsetY" => "settings-otd-prediction-offset-y",
            _ => return split_words(name),
        };
        localizer.format(key, None).into_owned()
    }

    /// A filter setting's value as its summary shows it.
    fn value_text(&self, value: &SettingValue) -> String {
        let number = |v: f64| {
            let text = format!("{v:.3}");
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        };
        match value {
            SettingValue::Float(v) => number(*v),
            SettingValue::Int(v) => v.to_string(),
            SettingValue::Bool(true) => String::new(),
            SettingValue::Bool(false) => self.fmt("settings-tablet-filter-off", None),
            _ => String::new(),
        }
    }

    /// The line under a filter's name: its first two settings, how many there are, or "Off".
    fn filter_summary(&self, filter: &slam_otd::FilterView) -> String {
        if !filter.enabled {
            return self.fmt("settings-tablet-filter-off", None);
        }
        match filter.settings.len() {
            0 => String::new(),
            1 | 2 => filter
                .settings
                .iter()
                .map(|s| {
                    let value = self.value_text(&s.value);
                    if value.is_empty() {
                        self.filter_words(&s.property)
                    } else {
                        format!("{} {value}", self.filter_words(&s.property))
                    }
                })
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            n => {
                let mut args = FluentArgs::new();
                args.set("count", n as i64);
                self.fmt("settings-tablet-filter-settings", Some(&args))
            }
        }
    }

    fn row_names(&self, profile: Option<&ProfileView>) -> Arc<[Box<str>]> {
        let mut names = vec![Box::<str>::from(""); FIRST + COUNT + super::sounds_page::COUNT];
        let mut set = |row: OtdRow, text: &str| names[row.index()] = text.into();
        if let Some(t) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.tablets.get(self.tablet))
        {
            let mut args = FluentArgs::new();
            args.set(
                "version",
                self.snapshot
                    .as_ref()
                    .map_or_else(String::new, |s| s.app.version.clone()),
            );
            let status = self.fmt("settings-tablet-device-connected", Some(&args));
            set(OtdRow::Device, &format!("{}\n{status}", t.name));
            let mut args = FluentArgs::new();
            args.set("width", format!("{:.0}", t.width_mm));
            args.set("height", format!("{:.0}", t.height_mm));
            set(
                OtdRow::Area,
                &self.fmt("settings-tablet-area-size", Some(&args)),
            );
        }
        for (i, preset) in self.presets.iter().take(MAX_CHIPS).enumerate() {
            set(OtdRow::Chip(i as u8), &preset.name);
        }
        if let Some(p) = profile {
            let on = p.filters.iter().filter(|f| f.enabled).count();
            for (f, filter) in p.filters.iter().take(MAX_FILTERS).enumerate() {
                let mut text = format!(
                    "{}\n{}",
                    self.filter_words(short_type_name(&filter.path)),
                    self.filter_summary(filter)
                );
                if f == 0 {
                    let mut args = FluentArgs::new();
                    args.set("on", on as i64);
                    args.set("total", p.filters.len() as i64);
                    text.push('\n');
                    text.push_str(&self.fmt("settings-tablet-filters-count", Some(&args)));
                }
                set(OtdRow::Filter(f as u8), &text);
                for (s, setting) in filter.settings.iter().take(MAX_PARAMS).enumerate() {
                    let words = self.filter_words(&setting.property);
                    set(OtdRow::ParamNumber(f as u8, s as u8), &words);
                    set(OtdRow::ParamFlag(f as u8, s as u8), &words);
                }
            }
        }
        for (row, text) in &self.extra {
            if let Some(slot) = names.get_mut(*row) {
                *slot = text.clone();
            }
        }
        names.into()
    }

    /// Gives the screen row `row` outside this section the name `text`; the panel's labels
    /// take it on the next [`Self::refresh`]. Allocates: call on a change only.
    pub fn set_extra_name(&mut self, row: usize, text: &str) {
        match self.extra.iter_mut().find(|(r, _)| *r == row) {
            Some((_, t)) if **t == *text => return,
            Some((_, t)) => *t = text.into(),
            None => self.extra.push((row, text.into())),
        }
        self.renew();
    }

    /// [`Self::set_extra_name`] for several rows at once.
    pub fn set_extra_names(&mut self, names: Vec<(usize, String)>) {
        let mut changed = false;
        for (row, text) in names {
            match self.extra.iter_mut().find(|(r, _)| *r == row) {
                Some((_, t)) if **t == *text => continue,
                Some((_, t)) => *t = text.into(),
                None => self.extra.push((row, text.into())),
            }
            changed = true;
        }
        if changed {
            self.renew();
        }
    }

    /// Shows the state on `screen`'s rows.
    pub fn refresh(&mut self, screen: &mut SettingsScreen) {
        // A new generation makes the draw thread lay the names out again: only for new ones.
        if !Arc::ptr_eq(screen.dynamic_labels(), &self.names) {
            screen.set_dynamic_labels(Arc::clone(&self.names));
        }
        let profile = self.profile();
        // A failed apply keeps the draft on screen, with the error note over it.
        let ready =
            self.snapshot.is_some() && matches!(self.status, Status::Ready | Status::Failed);
        let tablets = self.snapshot.as_ref().map_or(0, |s| s.tablets.len());
        let editing = ready && profile.is_some();
        let no_daemon = matches!(self.status, Status::NotRunning | Status::Unsupported);
        let busy = self.busy();
        screen.set_untitled(self.untitled);
        screen.set_busy(OtdRow::Refresh.index(), busy);
        let absolute = profile
            .as_ref()
            .is_some_and(|(_, p)| p.absolute.is_some() && p.is_absolute());
        // The pen is worked out through what the daemon has applied, not the draft: edits
        // not yet saved do not move the dot.
        self.pen_map = self
            .applied_absolute()
            .filter(|_| editing && absolute)
            .map(|a| (a.display, a.tablet));
        let relative = profile
            .as_ref()
            .is_some_and(|(_, p)| p.relative.is_some() && !p.is_absolute());
        let artist = profile
            .as_ref()
            .is_some_and(|(_, p)| p.output_mode == LINUX_ARTIST_MODE);
        for row in OtdRow::ALL {
            let shown = match row {
                OtdRow::HeroNotRunning => self.status == Status::NotRunning,
                OtdRow::HeroUnsupported => self.status == Status::Unsupported,
                OtdRow::Download => no_daemon,
                OtdRow::Steps => no_daemon,
                OtdRow::Refresh => {
                    no_daemon || (!editing && matches!(self.status, Status::Failed | Status::Ready))
                }
                OtdRow::Failed => self.status == Status::Failed,
                OtdRow::NoTablet => ready && profile.is_none(),
                OtdRow::Unsaved => editing && self.dirty,
                OtdRow::ArtistNote => editing && artist,
                OtdRow::Area
                | OtdRow::TabletSize
                | OtdRow::TabletRotation
                | OtdRow::LockAspect
                | OtdRow::TabletMini
                | OtdRow::Display
                | OtdRow::WholeScreen
                | OtdRow::Clipping
                | OtdRow::AreaLimiting => editing && absolute,
                OtdRow::DisplaySize | OtdRow::DisplayMini => editing && absolute && !self.whole,
                OtdRow::RelativeX
                | OtdRow::RelativeY
                | OtdRow::SameAxes
                | OtdRow::RelativeRotation => editing && relative,
                OtdRow::Chip(i) => editing && usize::from(i) < self.presets.len().min(MAX_CHIPS),
                OtdRow::PresetMini => editing && !self.presets.is_empty(),
                // The filters are set below; the rest need a profile.
                OtdRow::NoFilters
                | OtdRow::Filter(_)
                | OtdRow::ParamNumber(..)
                | OtdRow::ParamFlag(..) => false,
                _ => editing,
            };
            if !matches!(
                row,
                OtdRow::NoFilters
                    | OtdRow::Filter(_)
                    | OtdRow::ParamNumber(..)
                    | OtdRow::ParamFlag(..)
            ) {
                screen.set_hidden(row.index(), !shown);
            }
            if row.edits() {
                // While a command is in flight the draft is not edited: an answer replaces it.
                screen.set_disabled(row.index(), busy);
            }
        }
        screen.set_disabled(OtdRow::Refresh.index(), busy);
        let device = OtdRow::Device.index();
        screen.set_slot_enabled(device, 0, !busy && tablets > 1);
        screen.set_slot_enabled(device, 1, !busy);
        screen.set_device_tone(
            device,
            if self.status == Status::Failed {
                Tone::Warn
            } else {
                Tone::Ok
            },
        );
        let unsaved = OtdRow::Unsaved.index();
        screen.set_slot_enabled(unsaved, 0, !busy && self.dirty);
        screen.set_slot_enabled(unsaved, 1, !busy && self.dirty);
        let Some((_, p)) = profile.filter(|_| editing) else {
            for f in 0..MAX_FILTERS {
                screen.set_hidden(OtdRow::Filter(f as u8).index(), true);
                for s in 0..MAX_PARAMS {
                    screen.set_hidden(OtdRow::ParamNumber(f as u8, s as u8).index(), true);
                    screen.set_hidden(OtdRow::ParamFlag(f as u8, s as u8).index(), true);
                }
            }
            screen.set_hidden(OtdRow::NoFilters.index(), true);
            return;
        };

        // Output mode: the built-in options; a plugin's mode shows the first.
        let modes = mode_options();
        let selected = modes.iter().position(|m| *m == p.output_mode).unwrap_or(0);
        if let Some(RowWidget::Segmented(s)) = screen.widget(OtdRow::OutputMode.index())
            && s.selected() != selected
        {
            screen.set_choice(OtdRow::OutputMode.index(), selected);
        }

        self.refresh_areas(screen, &p);
        self.refresh_filters(screen, &p);
        self.refresh_presets(screen);
    }

    fn refresh_areas(&self, screen: &mut SettingsScreen, p: &ProfileView) {
        let absolute = p.absolute.as_ref().filter(|_| p.is_absolute());
        let relative = p.relative.filter(|_| !p.is_absolute());
        if let Some(a) = absolute {
            let surface = self.surface();
            let t = a.tablet;
            let area = OtdRow::Area.index();
            screen.set_area(
                area,
                AreaPreview {
                    surface,
                    centre: [t.x, t.y],
                    size: [t.width, t.height],
                    rotation_deg: t.rotation,
                },
            );
            let lock = (a.lock_aspect_ratio && a.display.height > 0.0)
                .then(|| a.display.width / a.display.height);
            screen.set_area_lock(area, lock);
            screen.set_area_pen(area, self.pen);
            for (i, value) in [t.width, t.height, t.x, t.y].into_iter().enumerate() {
                screen.set_number(OtdRow::TabletSize.index(), i, f64::from(value));
            }
            fit(
                screen,
                OtdRow::TabletRotation,
                (-180.0, 180.0, 1.0),
                t.rotation,
            );
            let local = screens::to_local(&a.display, self.bounds());
            for (i, value) in local.into_iter().enumerate() {
                screen.set_number(OtdRow::DisplaySize.index(), i, f64::from(value));
            }
            screen.set_toggle(OtdRow::Clipping.index(), a.clipping);
            screen.set_toggle(OtdRow::AreaLimiting.index(), a.area_limiting);
            screen.set_toggle(OtdRow::LockAspect.index(), a.lock_aspect_ratio);
            screen.set_toggle(OtdRow::WholeScreen.index(), self.whole);
            let count = self.displays.len() + 1;
            let row = OtdRow::Display.index();
            if let Some(RowWidget::Dropdown(d)) = screen.widget(row)
                && (d.count() != count || d.selected() != self.display_choice)
            {
                screen.set_dropdown(row, count, self.display_choice);
            }
        }
        if let Some(r) = relative {
            fit(
                screen,
                OtdRow::RelativeX,
                (0.0, 100.0, 0.1),
                r.x_sensitivity,
            );
            fit(
                screen,
                OtdRow::RelativeY,
                (0.0, 100.0, 0.1),
                r.y_sensitivity,
            );
            screen.set_toggle(OtdRow::SameAxes.index(), self.same_axes);
            fit(
                screen,
                OtdRow::RelativeRotation,
                (-180.0, 180.0, 1.0),
                r.rotation,
            );
        }
    }

    /// The installed filters; the settings of each stand under it, shown while it is open.
    fn refresh_filters(&self, screen: &mut SettingsScreen, p: &ProfileView) {
        screen.set_hidden(OtdRow::NoFilters.index(), !p.filters.is_empty());
        for f in 0..MAX_FILTERS {
            let filter = p.filters.get(f);
            let head = OtdRow::Filter(f as u8).index();
            screen.set_hidden(head, filter.is_none());
            if let Some(filter) = filter {
                screen.set_filter_on(head, filter.enabled);
            }
            for s in 0..MAX_PARAMS {
                let number = OtdRow::ParamNumber(f as u8, s as u8).index();
                let flag = OtdRow::ParamFlag(f as u8, s as u8).index();
                let value = filter.and_then(|f| f.settings.get(s)).map(|s| &s.value);
                screen.set_hidden(
                    number,
                    !matches!(value, Some(SettingValue::Float(_) | SettingValue::Int(_))),
                );
                screen.set_hidden(flag, !matches!(value, Some(SettingValue::Bool(_))));
                screen.set_slider_free(number);
                let range = self.ranges[f][s];
                match value {
                    Some(SettingValue::Float(v)) => fit64(screen, number, range, *v),
                    Some(SettingValue::Int(v)) => fit64(screen, number, range, *v as f64),
                    Some(SettingValue::Bool(b)) => screen.set_toggle(flag, *b),
                    _ => {}
                }
            }
        }
    }

    /// The preset chips: which is chosen, and how wide each is.
    fn refresh_presets(&mut self, screen: &mut SettingsScreen) {
        if !self.presets.is_empty() {
            screen.select_chip(OtdRow::Chip(self.preset.min(MAX_CHIPS - 1) as u8).index());
        }
        let Some(measure) = &self.measure else {
            return;
        };
        let mut texts: Vec<Box<str>> = self
            .presets
            .iter()
            .take(MAX_CHIPS)
            .map(|p| Box::from(p.name.as_str()))
            .collect();
        texts.push(self.fmt("settings-tablet-preset-add", None).into());
        if texts == self.chips_seen {
            return;
        }
        for (i, text) in texts.iter().enumerate() {
            let last = i + 1 == texts.len();
            let row = if last {
                OtdRow::ChipAdd
            } else {
                OtdRow::Chip(i as u8)
            };
            screen.set_chip_width(row.index(), measure(text, last));
        }
        // Chips that went are put back to the equal halves.
        for i in texts.len() - 1..MAX_CHIPS {
            screen.set_chip_width(OtdRow::Chip(i as u8).index(), 0.0);
        }
        self.chips_seen = texts;
    }

    /// Runs an edit of the edited profile of the draft; the draft is dirty when it worked.
    fn edit(
        &mut self,
        what: &str,
        f: impl FnOnce(&mut Settings, usize, &ProfileView) -> Result<(), slam_otd::Error>,
    ) {
        let Some((index, p)) = self.profile() else {
            return;
        };
        let Some(draft) = &mut self.draft else {
            return;
        };
        match f(draft, index, &p) {
            Ok(()) => self.dirty = true,
            Err(e) => tracing::warn!("OpenTabletDriver edit {what}: {e}"),
        }
    }

    /// A row of the page changed to `value`: edits the draft.
    pub fn apply(&mut self, row: OtdRow, value: RowValue) {
        let number = match value {
            RowValue::Slider(v) => v as f32,
            _ => 0.0,
        };
        let flag = matches!(value, RowValue::Toggle(true));
        match row {
            OtdRow::OutputMode => {
                if let RowValue::Choice(choice) = value
                    && let Some(mode) = mode_options().get(choice)
                {
                    self.edit("output mode", |d, i, _| d.set_output_mode(i, mode));
                }
            }
            OtdRow::TabletRotation => self.edit("rotation", |d, i, p| {
                let Some(a) = &p.absolute else {
                    return Ok(());
                };
                d.set_area(
                    i,
                    AreaKind::Tablet,
                    Area {
                        rotation: number,
                        ..a.tablet
                    },
                )
            }),
            OtdRow::Clipping => {
                self.edit("clipping", |d, i, _| {
                    d.set_absolute_flag(i, AbsoluteFlag::Clipping, flag)
                });
            }
            OtdRow::AreaLimiting => {
                self.edit("area limiting", |d, i, _| {
                    d.set_absolute_flag(i, AbsoluteFlag::AreaLimiting, flag)
                });
            }
            OtdRow::LockAspect => {
                self.edit("lock aspect", |d, i, _| {
                    d.set_absolute_flag(i, AbsoluteFlag::LockAspectRatio, flag)
                });
            }
            OtdRow::WholeScreen => {
                self.whole = flag;
                if flag {
                    self.cover_display();
                }
                self.renew();
            }
            OtdRow::Display => {
                if let RowValue::Choice(choice) = value {
                    self.display_choice = choice.min(self.displays.len());
                    if self.whole {
                        self.cover_display();
                    }
                    self.renew();
                }
            }
            OtdRow::RelativeX | OtdRow::RelativeY => {
                let (same, x_row) = (self.same_axes, row == OtdRow::RelativeX);
                self.edit("sensitivity", |d, i, p| {
                    let r = p.relative.unwrap_or(slam_otd::RelativeView {
                        x_sensitivity: number,
                        y_sensitivity: number,
                        rotation: 0.0,
                    });
                    let (x, y) = if same {
                        (number, number)
                    } else if x_row {
                        (number, r.y_sensitivity)
                    } else {
                        (r.x_sensitivity, number)
                    };
                    d.set_relative(i, RelativeField::XSensitivity, x)?;
                    d.set_relative(i, RelativeField::YSensitivity, y)
                });
            }
            OtdRow::SameAxes => {
                self.same_axes = flag;
                if flag {
                    self.edit("sensitivity", |d, i, p| {
                        let x = p.relative.map_or(1.0, |r| r.x_sensitivity);
                        d.set_relative(i, RelativeField::YSensitivity, x)
                    });
                }
                self.renew();
            }
            OtdRow::RelativeRotation => {
                self.edit("rotation", |d, i, _| {
                    d.set_relative(i, RelativeField::Rotation, number)
                });
            }
            OtdRow::Filter(f) => {
                self.edit("filter", |d, i, _| {
                    d.set_filter_enabled(i, usize::from(f), flag)
                });
                self.renew();
            }
            OtdRow::ParamNumber(f, s) => {
                let (f, s) = (usize::from(f), usize::from(s));
                let RowValue::Slider(v) = value else {
                    return;
                };
                // A typed value beyond the guessed range stretches it for good.
                let range = &mut self.ranges[f][s];
                range.0 = range.0.min(v);
                range.1 = range.1.max(v);
                self.edit("filter setting", |d, i, p| {
                    let current = p
                        .filters
                        .get(f)
                        .and_then(|filter| filter.settings.get(s))
                        .map(|setting| &setting.value);
                    let new = match current {
                        Some(SettingValue::Int(_)) => SettingValue::Int(v.round() as i64),
                        _ => SettingValue::Float(round_fine(v)),
                    };
                    d.set_filter_value(i, f, s, new)
                });
                self.renew();
            }
            OtdRow::ParamFlag(f, s) => {
                self.edit("filter setting", |d, i, _| {
                    d.set_filter_value(i, usize::from(f), usize::from(s), SettingValue::Bool(flag))
                });
                self.renew();
            }
            _ => {}
        }
    }

    /// Puts the screen area over the display shown (whole screen).
    fn cover_display(&mut self) {
        let bounds = self.bounds();
        self.edit("whole screen", |d, i, p| {
            let rotation = p.absolute.as_ref().map_or(0.0, |a| a.display.rotation);
            d.set_area(i, AreaKind::Display, screens::whole(bounds, rotation))
        });
    }

    /// The area editor dragged the tablet area to `size` and `centre`.
    pub fn set_tablet_area(&mut self, size: [f32; 2], centre: [f32; 2]) {
        self.edit("tablet area", |d, i, p| {
            let Some(a) = &p.absolute else {
                return Ok(());
            };
            d.set_area(
                i,
                AreaKind::Tablet,
                Area {
                    width: size[0],
                    height: size[1],
                    x: centre[0],
                    y: centre[1],
                    rotation: a.tablet.rotation,
                },
            )
        });
    }

    /// Field `field` of the number grid `row` was typed to `value`.
    pub fn set_number(&mut self, row: OtdRow, field: usize, value: f64) {
        let value = value as f32;
        let bounds = self.bounds();
        match row {
            OtdRow::TabletSize => self.edit("tablet area", |d, i, p| {
                let Some(a) = &p.absolute else {
                    return Ok(());
                };
                let area = tablet_edit(a.tablet, a.display, field, value, a.lock_aspect_ratio);
                d.set_area(i, AreaKind::Tablet, area)
            }),
            OtdRow::DisplaySize => self.edit("screen area", |d, i, p| {
                let Some(a) = &p.absolute else {
                    return Ok(());
                };
                let mut local = screens::to_local(&a.display, bounds);
                if let Some(slot) = local.get_mut(field) {
                    *slot = value;
                }
                d.set_area(
                    i,
                    AreaKind::Display,
                    screens::from_local(local, bounds, a.display.rotation),
                )
            }),
            _ => {}
        }
    }

    /// Button `slot` of the row of buttons `row` was pressed.
    pub fn press_slot(&mut self, row: OtdRow, slot: u8) {
        match (row, slot) {
            (OtdRow::Device, 0) => {
                let count = self.snapshot.as_ref().map_or(0, |s| s.tablets.len());
                if count > 0 {
                    self.tablet = (self.tablet + 1) % count;
                }
                self.accept_ui_state();
            }
            (OtdRow::Device, _) => self.ask(),
            (OtdRow::Unsaved, 0) => {
                self.draft = self.snapshot.as_ref().map(|s| s.settings.clone());
                self.dirty = false;
                self.accept_ui_state();
            }
            (OtdRow::Unsaved, _) => {
                if let Some(draft) = self.draft.clone().filter(|_| self.dirty) {
                    self.send(Command::Apply(Box::new(draft)));
                }
            }
            (OtdRow::TabletMini, 0) => {
                let surface = self.surface();
                self.edit("full area", |d, i, p| {
                    let Some(a) = &p.absolute else {
                        return Ok(());
                    };
                    let area =
                        full_area(surface, a.display, a.lock_aspect_ratio, a.tablet.rotation);
                    d.set_area(i, AreaKind::Tablet, area)
                });
            }
            (OtdRow::TabletMini, _) => {
                let surface = self.surface();
                self.edit("centre", |d, i, p| {
                    let Some(a) = &p.absolute else {
                        return Ok(());
                    };
                    d.set_area(
                        i,
                        AreaKind::Tablet,
                        Area {
                            x: surface[0] / 2.0,
                            y: surface[1] / 2.0,
                            ..a.tablet
                        },
                    )
                });
            }
            (OtdRow::DisplayMini, _) => {
                let bounds = self.bounds();
                self.edit("centre", |d, i, p| {
                    let Some(a) = &p.absolute else {
                        return Ok(());
                    };
                    d.set_area(
                        i,
                        AreaKind::Display,
                        Area {
                            x: bounds[0] as f32 + bounds[2] as f32 / 2.0,
                            y: bounds[1] as f32 + bounds[3] as f32 / 2.0,
                            ..a.display
                        },
                    )
                });
            }
            (OtdRow::PresetMini, 0) => self.apply_preset(),
            (OtdRow::PresetMini, _) if self.preset < self.presets.len() => {
                self.presets.remove(self.preset);
                self.preset = self.preset.min(self.presets.len().saturating_sub(1));
                self.write_presets();
                self.chips_seen.clear();
                self.renew();
            }
            _ => {}
        }
        self.renew();
    }

    /// A button or chip row of the page was pressed.
    pub fn press(&mut self, row: OtdRow) -> Pressed {
        match row {
            OtdRow::Download => return Pressed::Download,
            OtdRow::Refresh => self.ask(),
            OtdRow::Chip(i) => {
                if usize::from(i) < self.presets.len() {
                    self.preset = usize::from(i);
                }
                self.renew();
            }
            OtdRow::ChipAdd => self.save_preset(),
            _ => {}
        }
        Pressed::Nothing
    }
}

impl OtdSection {
    /// Saves the draft's profile as a new preset, named "Preset N", and selects it.
    fn save_preset(&mut self) {
        let Some((index, _)) = self.profile() else {
            return;
        };
        let Some(snapshot) = self.draft.as_ref().and_then(|d| d.profile_preset(index)) else {
            return;
        };
        let name = presets::auto_name(&self.presets, self.localizer.as_deref());
        self.presets.push(Preset {
            name,
            profile: snapshot,
        });
        self.preset = self.presets.len() - 1;
        self.write_presets();
        self.chips_seen.clear();
        self.renew();
    }

    /// Loads the selected preset into the draft; "Save" then sends it to the daemon, and
    /// "Revert" takes it back. Filters the profile lacks are skipped.
    fn apply_preset(&mut self) {
        let Some((index, _)) = self.profile() else {
            return;
        };
        let (Some(preset), Some(draft)) = (self.presets.get(self.preset), self.draft.as_mut())
        else {
            return;
        };
        match draft.apply_profile_preset(index, &preset.profile) {
            Ok(skipped) => {
                if skipped > 0 {
                    tracing::info!(
                        "OTD preset {}: {skipped} filters not in the profile",
                        preset.name
                    );
                }
                self.dirty = true;
                self.accept_ui_state();
            }
            Err(e) => tracing::warn!("OTD preset {}: {e}", preset.name),
        }
    }

    fn write_presets(&self) {
        if self.enabled
            && let Some(path) = &self.presets_path
        {
            presets::write_in_background(path.clone(), self.presets.clone());
        }
    }
}

/// The largest area of the display's proportions on the tablet's `surface` when `lock`, else
/// the whole surface; centred.
fn full_area(surface: [f32; 2], display: Area, lock: bool, rotation: f32) -> Area {
    let (mut w, mut h) = (surface[0], surface[1]);
    if lock && display.width > 0.0 && display.height > 0.0 {
        let ratio = display.height / display.width;
        h = w * ratio;
        if h > surface[1] {
            h = surface[1];
            w = h / ratio;
        }
    }
    Area {
        width: w,
        height: h,
        x: surface[0] / 2.0,
        y: surface[1] / 2.0,
        rotation,
    }
}

/// The tablet area with field `field` (width, height, centre X, centre Y) set to `value`.
/// With the aspect ratio locked, a side follows the other by the display's ratio, as OTD's
/// UX does.
fn tablet_edit(tablet: Area, display: Area, field: usize, value: f32, lock: bool) -> Area {
    let ratio = (display.width > 0.0 && display.height > 0.0)
        .then(|| display.height / display.width)
        .filter(|_| lock);
    let mut t = tablet;
    match field {
        0 => {
            t.width = value;
            if let Some(r) = ratio {
                t.height = value * r;
            }
        }
        1 => {
            t.height = value;
            if let Some(r) = ratio {
                t.width = value / r;
            }
        }
        2 => t.x = value,
        _ => t.y = value,
    }
    t
}

/// Shows `value` on slider `row`, its range `(min, max, step)` widened to hold the value.
fn fit(screen: &mut SettingsScreen, row: OtdRow, range: (f64, f64, f64), value: f32) {
    fit64(screen, row.index(), range, f64::from(value));
}

fn fit64(screen: &mut SettingsScreen, row: usize, (min, max, step): (f64, f64, f64), value: f64) {
    screen.set_slider_range(row, min.min(value), max.max(value), step);
    screen.set_slider(row, value);
}

/// A CamelCase name from the daemon in words: a space goes before an uppercase letter that
/// follows a lowercase letter or a digit, and before the last capital of a run of capitals
/// followed by a lowercase letter ("HTTPServer" is "HTTP Server").
pub fn split_words(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let before = chars[i - 1];
            let after = chars.get(i + 1);
            if before.is_lowercase()
                || before.is_ascii_digit()
                || (before.is_uppercase() && after.is_some_and(|n| n.is_lowercase()))
            {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

/// The smallest top of a filter setting's range outside [0; 1]: room for latency-like
/// milliseconds (ADR-0176).
const WIDE_TOP: f64 = 1000.0;

/// A slider range for a filter setting the daemon gives no range for: from its value,
/// the next power of ten above ten times its size, at least [`WIDE_TOP`]. Typed values are
/// exact and may go beyond it (the range follows).
fn param_range(value: &SettingValue) -> (f64, f64, f64) {
    match value {
        SettingValue::Int(v) => {
            let v = *v as f64;
            let top = decade(v.abs() * 10.0).max(WIDE_TOP);
            (if v < 0.0 { -top } else { 0.0 }, top, 1.0)
        }
        SettingValue::Float(v) if (0.0..=1.0).contains(v) => (0.0, 1.0, 0.01),
        SettingValue::Float(v) => {
            let top = decade(v.abs() * 10.0).max(WIDE_TOP);
            (
                if *v < 0.0 { -top } else { 0.0 },
                top,
                (top / 10_000.0).max(FINE_STEP),
            )
        }
        _ => (0.0, 1.0, 0.01),
    }
}

/// The smallest power of ten at or above `x` (1 for `x` ≤ 1).
fn decade(x: f64) -> f64 {
    if x <= 1.0 || !x.is_finite() {
        1.0
    } else {
        10f64.powf(x.log10().ceil())
    }
}

/// A slider's value without float noise: to the construction step.
fn round_fine(v: f64) -> f64 {
    (v / FINE_STEP).round() / (1.0 / FINE_STEP)
}

/// The pointer on the desktop: its place in the game window plus the window's place on the
/// desktop; `None` while either is unknown.
pub fn desktop_cursor(position: Option<[f32; 2]>, origin: Option<[i32; 2]>) -> Option<[f32; 2]> {
    let [x, y] = position?;
    let [ox, oy] = origin?;
    Some([ox as f32 + x, oy as f32 + y])
}

#[cfg(test)]
mod tests;
