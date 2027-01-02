//! The settings screen's rows: what each edits in [`Settings`], and their texts. The
//! screen itself (`slam-ui`) knows only indices and values.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::Arc;

use slam_audio::{Backend, DeviceInfo};
use slam_input::{Displays, VideoDriver, WindowMode};
use slam_osu::RulesProfile;
use slam_osu::replay::Actions;
use slam_play::FpsCorner;
use slam_text::FontRegistry;
use slam_ui::cursor::CursorStyle;
use slam_ui::hud_layout::Builtin;
use slam_ui::i18n::{BUILTIN_LANGUAGES, FALLBACK_LANGUAGE, FluentArgs, Localizer};
use slam_ui::settings_screen::icons::Icon;
use slam_ui::settings_screen::{
    Grow, RowKind, RowLabels, RowSpec, RowValue, RowWidget, SettingsLabels, SettingsScreen,
};
use slam_ui::song_select::DifficultyInfo;
use slam_ui::theme::Theme;
use slam_ui::theme::{Animations, ColourScheme, UI_SCALE_RANGE};
use slam_ui::toolbar::{PinnedStyle, ToolbarPlayer, ToolbarStyle, ToolbarVisibility};
use slam_ui::volume::OverlayStyle;
use slam_ui::widgets::DropdownView;
use slam_ui::widgets::{ButtonIcon, MAX_SEGMENTS};

use super::keybinds;
use crate::displays::{DisplayLists, DisplayViews};
use crate::settings::model::{ModHotkeyStyle, ReskinTiming, SkinHotkeyScope};
use crate::settings::{
    BreakDisplay, DrawRate, FpsScreens, HitsoundDelay, InputSettings, KeyOverlayAnimation, KeySlot,
    MenuBackground, MenuSounds, MenuStyle, PauseMenuStyle, PlayfieldBorder, RendererChoice,
    ResultsToolbar, ScalingMode, ScreenshotFormat, Settings, SkipButtonStyle, ThumbnailStyle,
    Thumbnails, Timing, UiStyle, skins,
};
use crate::update::Channel;
use slam_ui::results::choice::ResultsChoice;

mod apply;
mod kinds;
mod labels;
mod option_keys;
mod options;
mod rates;
mod row;
pub mod stable;

pub use apply::round_for_save;
pub use labels::latency_text;
pub use option_keys::results_layout_key;
pub use options::{
    builtin_layout_key, device_view, display_rows, display_texts, display_views, layout_options,
    profile_options, results_layout_options, skin_options, skin_picker_labels,
};
pub use row::Row;

use apply::round_to;
use kinds::{
    BUFFER_PRESETS, CURSOR_SIZE_RANGE, MENU_CURSOR_SIZE_RANGE, METER_SCALE_PERCENT,
    scale_from_percent,
};
use labels::WIN_KEY_LABEL;
use option_keys::{
    break_display_key, channel_key, corner_key, cursor_style_key, delay_key, difficulty_info_key,
    fps_mode_key, key_animation_key, menu_background_key, menu_sounds_key, menu_style_key,
    mode_key, pause_menu_style_key, pinned_style_key, playfield_border_key, renderer_key,
    reskin_timing_key, results_toolbar_key, rules_profile_key, scaling_mode_key, screens_key,
    screenshot_format_key, skin_scope_key, skip_button_key, thumbnail_style_key, thumbnails_key,
    toolbar_player_key, toolbar_style_key, video_driver_key,
};
use options::{DeviceOption, device_labels, device_options, with_current};

/// Sections, in order; the keys of their names are in [`SECTION_KEYS`].
const SECTION_KEYS: [&str; 10] = [
    "settings-section-general",
    "settings-section-audio",
    "settings-section-offset",
    "settings-section-keys",
    "settings-section-layout",
    "settings-section-skin",
    "settings-section-frame",
    "settings-section-gameplay",
    "settings-section-library",
    "settings-section-feedback",
];

/// The indices of the sections, in the order they show; [`SECTION_KEYS`] has their names in
/// the same order. A new row goes to the section of its `Row::section` arm, and shows among
/// its section's rows in the order of `Row::ALL`.
mod section {
    pub const GENERAL: usize = 0;
    pub const AUDIO: usize = 1;
    pub const OFFSET: usize = 2;
    pub const KEYS: usize = 3;
    pub const LAYOUT: usize = 4;
    pub const SKIN: usize = 5;
    pub const FRAME: usize = 6;
    pub const GAMEPLAY: usize = 7;
    pub const LIBRARY: usize = 8;
    pub const FEEDBACK: usize = 9;
    /// The key bindings page's rows (ADR-0210): in no section of the list.
    pub const PAGE: usize = slam_ui::settings_screen::PAGE_SECTION;
    /// The design settings page (ADR-0219).
    pub const DESIGN: usize = slam_ui::settings_screen::DESIGN_SECTION;
    /// The page of the interface sounds (ADR-0255).
    pub const SOUNDS: usize = slam_ui::settings_screen::SOUNDS_SECTION;
}

/// The keys of the group names, as the screen's [`RowSpec::group`] indexes them: the groups of
/// [`Row::ALL`] by first appearance, then the tablet section's.
pub fn group_keys() -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    let rows = Row::ALL.iter().map(|row| row.group());
    // The stable panel's own groups go last, SLAM's keep their numbers (ADR-0320).
    let rows = rows
        .chain(super::otd::OtdRow::ALL.iter().map(|row| row.group()))
        .chain(super::sounds_page::SoundRow::all().map(|row| row.group()))
        .chain(stable::group_keys());
    for key in rows {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The index of the group `key` among `keys` ([`group_keys`]).
pub fn group_index(keys: &[&str], key: &str) -> u16 {
    keys.iter().position(|k| *k == key).map_or(0, |i| i as u16)
}

/// Which of the skin action buttons work (rename, export, delete) with option `selected` of
/// the skin row chosen: the built-in default skin (option 0) has no folder to rename or
/// delete, but can be exported.
pub fn skin_actions_enabled(selected: usize) -> [bool; 3] {
    [selected > 0, true, selected > 0]
}

/// The index of the skin row.
pub fn skin_row() -> usize {
    Row::ALL
        .iter()
        .position(|row| *row == Row::Skin)
        .expect("Row::ALL lists every row")
}

/// The index of the output device row.
pub fn device_row() -> usize {
    Row::ALL
        .iter()
        .position(|row| *row == Row::Device)
        .expect("Row::ALL lists every row")
}

/// The index of the HUD layout row.
pub fn layout_row() -> usize {
    Row::ALL
        .iter()
        .position(|row| *row == Row::HudLayout)
        .expect("Row::ALL lists every row")
}

/// The index of the results layout row (ADR-0301).
pub fn results_layout_row() -> usize {
    Row::ALL
        .iter()
        .position(|row| *row == Row::ResultsLayout)
        .expect("Row::ALL lists every row")
}

/// The index of the skin profile row.
pub fn profile_row() -> usize {
    Row::ALL
        .iter()
        .position(|row| *row == Row::SkinProfile)
        .expect("Row::ALL lists every row")
}

/// The number of sections.
pub const SECTIONS: usize = SECTION_KEYS.len();

/// The Windows key row shows on Windows, as lazer's, and on Linux, where it blocks the
/// desktop's shortcuts (ADR-0094).
const WIN_KEY_ROW: bool = cfg!(any(windows, target_os = "linux"));

/// The video driver row shows on Linux only: other platforms have one driver (ADR-0097).
const VIDEO_DRIVER_ROW: bool = cfg!(target_os = "linux");

/// The renderer row shows on Windows only: elsewhere OpenGL is the only renderer (ADR-0104).
const RENDERER_ROW: bool = cfg!(windows);

/// Whether the platform has known issues with the high precision mouse (ADR-0069): lazer
/// switches it off by default and warns on Linux and macOS.
const PLATFORM_WARNING: bool = cfg!(any(target_os = "linux", target_os = "macos"));

// The screen ignores rows past its capacity.
const _: () = assert!(
    super::sounds_page::FIRST + super::sounds_page::COUNT <= slam_ui::settings_screen::MAX_ROWS
);

/// The options of the dropdown rows. Built from the settings the window starts with; the
/// device, skin and display lists change with the draw side's dropdowns.
#[derive(Clone, Debug)]
pub struct Rows {
    /// `None` follows the first available backend.
    backends: Vec<Option<String>>,
    /// The system default, then the devices the backend listed when the settings screen
    /// last opened (#286, ADR-0089).
    devices: Vec<DeviceOption>,
    buffers: Vec<u32>,
    /// The folder names in `Skins`; option `i + 1` of the skin row is `skins[i]`, option 0
    /// the default skin.
    skins: Vec<String>,
    /// The skin profiles in `skin-profiles`; option `i + 1` of the profile row is
    /// `profiles[i]`, option 0 no profile (ADR-0193).
    profiles: Vec<String>,
    /// The player's own HUD layouts as `(id, name)`; option `i + 3` of the layout row is
    /// `layouts[i]`, the first three the built-ins (ADR-0195).
    layouts: Vec<(String, String)>,
    /// The player's own results layouts as `(id, name)`, after the built-ins (ADR-0301).
    results_layouts: Vec<(String, String)>,
    /// The displays and their resolutions; empty until the first list arrives (ADR-0072).
    displays: Box<DisplayLists>,
    /// Height of the window's title bar in points, as the window last reported it
    /// (ADR-0073).
    title_bar: i32,
    /// The settings every row's default value is read from.
    defaults: Box<Settings>,
    /// Per row: its hint is a single line as the panel lays it out ([`Rows::set_short_hints`]).
    short_hints: Vec<bool>,
    /// Per row: the cells its wrapped texts add ([`Rows::set_grows`]).
    grows: Vec<Grow>,
    /// Per dropdown row: the cells its box grows by for each option shown.
    option_grows: Vec<Arc<[u8]>>,
    /// The output device the offset row edits (ADR-0231); empty key until an output opened.
    output_device: OutputDevice,
    /// The rates whose list the player put on "Custom", a bit each; not saved (ADR-0321).
    custom_rates: Cell<u8>,
    /// The refresh rate of the display the window is on, 0 when not known.
    refresh_hz: f64,
}

/// The output that is open: the key its offset is saved under and the name to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputDevice {
    /// `<backend>:<id>`; empty before the first output opened.
    pub key: Arc<str>,
    /// The backend's name for the device, if it listed it.
    pub name: Option<Arc<str>>,
}

impl Rows {
    pub fn new(settings: &Settings) -> Rows {
        let mut backends: Vec<Option<String>> = std::iter::once(None)
            .chain(
                Backend::available()
                    .iter()
                    .map(|b| Some(b.name().to_owned())),
            )
            .collect();
        if !backends.contains(&settings.audio.backend) {
            backends.push(settings.audio.backend.clone());
        }
        Rows {
            backends,
            devices: device_options(Vec::new(), settings.audio.device.as_deref()),
            buffers: with_current(&BUFFER_PRESETS, settings.audio.buffer_frames),
            skins: settings
                .paths
                .songs
                .as_deref()
                .map(skins::skin_dirs)
                .unwrap_or_default()
                .into_iter()
                .map(|(name, _)| name)
                .collect(),
            profiles: Vec::new(),
            layouts: Vec::new(),
            results_layouts: Vec::new(),
            displays: Box::default(),
            title_bar: 0,
            defaults: Box::default(),
            short_hints: Vec::new(),
            grows: Vec::new(),
            option_grows: Vec::new(),
            output_device: OutputDevice::default(),
            custom_rates: Cell::new(0),
            refresh_hz: 0.0,
        }
    }

    /// The output device the offset row edits.
    pub fn output_device(&self) -> &OutputDevice {
        &self.output_device
    }

    /// Tells which output device is open (ADR-0231): the offset row edits its entry.
    pub fn set_output_device(&mut self, device: OutputDevice) {
        self.output_device = device;
    }

    /// The key the offset row edits an entry of, when each device has its own offset and an
    /// output is open.
    fn own_offset_key(&self, settings: &Settings) -> Option<&str> {
        (settings.timing.offset_per_device && !self.output_device.key.is_empty())
            .then(|| &*self.output_device.key)
    }

    /// The offset the slider shows: the open device's, else the global one.
    fn shown_offset(&self, settings: &Settings) -> f64 {
        match self.own_offset_key(settings) {
            Some(key) => settings.timing.effective_offset(key),
            None => settings.timing.global_offset_ms,
        }
    }

    /// The text under the offset row: the device it edits.
    pub fn offset_device_text(&self, localizer: &Localizer) -> String {
        let device = &self.output_device;
        let name: String = match (&device.name, device.key.split_once(':')) {
            (Some(name), _) => name.to_string(),
            (None, Some((_, "default"))) | (None, None) => localizer
                .format("settings-offset-device-default", None)
                .into_owned(),
            (None, Some((_, id))) => id.to_owned(),
        };
        let mut args = FluentArgs::new();
        args.set("device", name);
        localizer
            .format("settings-offset-device", Some(&args))
            .into_owned()
    }

    /// The value of the row `row` (a screen row index) in the default settings, if it is one
    /// the player can put back with the row's reset button: a toggle, slider or choice whose
    /// options are not the machine's (the backend, device, display and sizes) or the
    /// language's, which lays the whole interface out again.
    pub fn default_value(&self, row: usize) -> Option<RowValue> {
        let row = *Row::ALL.get(row)?;
        if matches!(
            row,
            Row::Backend
                | Row::Device
                | Row::Display
                | Row::FullscreenSize
                | Row::WindowedSize
                | Row::Language
        ) {
            return None;
        }
        // A list's default is the item of the default value, whatever was picked since.
        if let Some(rate) = rates::RateList::of_list(row) {
            return rate.listed(&self.defaults).map(RowValue::Choice);
        }
        match self.kind(row, &self.defaults) {
            RowKind::Toggle { value } => Some(RowValue::Toggle(value)),
            RowKind::Slider { value, .. } => Some(RowValue::Slider(value)),
            RowKind::Dropdown { selected, .. } | RowKind::Segmented { selected, .. } => {
                Some(RowValue::Choice(selected))
            }
            _ => None,
        }
    }

    /// Tells which rows' hints are a single line (measured by [`slam_ui::settings_screen::short_hints`]),
    /// which [`Rows::refresh`] gives the screen.
    pub fn set_short_hints(&mut self, short: Vec<bool>) {
        self.short_hints = short;
    }

    /// Tells how many cells each row's wrapped texts add (measured by
    /// [`slam_ui::settings_screen::measure_rows`]); [`Rows::refresh`] gives them to the screen.
    pub fn set_grows(&mut self, grows: Vec<Grow>) {
        self.grows = grows;
    }

    /// Tells how many cells each option of each dropdown makes its box grow by when shown
    /// ([`slam_ui::settings_screen::measure_options`]).
    pub fn set_option_grows(&mut self, grows: Vec<Arc<[u8]>>) {
        self.option_grows = grows;
    }

    /// The options of the rows whose lists come from outside, as shown: the displays by
    /// their names and the output devices; for measuring how they wrap. Allocates.
    pub fn outside_options(&self, localizer: &Localizer) -> Vec<(usize, Vec<String>)> {
        let at = |row: Row| Row::ALL.iter().position(|r| *r == row);
        let mut out = Vec::new();
        if let Some(row) = at(Row::Display) {
            let names = display_texts(
                localizer,
                self.displays
                    .names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let bounds = self.displays.displays.get(i).map_or([0; 4], |d| d.bounds);
                        (name.clone(), bounds)
                    })
                    .collect(),
            )
            .into_iter();
            out.push((row, names.collect()));
        }
        if let Some(row) = at(Row::Device) {
            out.push((row, device_labels(localizer, &self.devices)));
        }
        out
    }

    /// Whether screen row `row` has a default and `settings` hold another value for it.
    pub fn is_changed(&self, row: usize, settings: &Settings) -> bool {
        if Row::ALL.get(row) == Some(&Row::GlobalOffset)
            && let Some(key) = self.own_offset_key(settings)
        {
            return settings.timing.device_offsets.contains_key(key);
        }
        let Some(default) = self.default_value(row) else {
            return false;
        };
        let now = match self.kind(Row::ALL[row], settings) {
            RowKind::Toggle { value } => RowValue::Toggle(value),
            RowKind::Slider { value, .. } => RowValue::Slider(value),
            RowKind::Dropdown { selected, .. } | RowKind::Segmented { selected, .. } => {
                RowValue::Choice(selected)
            }
            _ => return false,
        };
        now != default
    }

    /// Puts screen row `row` of `settings` back to its default; the value it now has, if the
    /// row has a default.
    pub fn reset(&self, settings: &mut Settings, row: usize) -> Option<RowValue> {
        let value = self.default_value(row)?;
        Some(self.apply_reset(settings, row, value))
    }

    /// Puts the default `value` of screen row `row` in. The offset of a device goes back to
    /// the global one by removing its entry (ADR-0231). The value the row now has.
    pub fn apply_reset(&self, settings: &mut Settings, row: usize, value: RowValue) -> RowValue {
        if Row::ALL.get(row) == Some(&Row::GlobalOffset)
            && let Some(key) = self.own_offset_key(settings).map(str::to_owned)
        {
            settings.timing.device_offsets.remove(&key);
            return RowValue::Slider(settings.timing.global_offset_ms);
        }
        self.apply(settings, row, value);
        value
    }

    /// A screen of the rows showing `settings`, told where they stand in the stable
    /// interface's panel too (ADR-0320). Allocates.
    pub fn screen(&self, settings: &Settings) -> SettingsScreen {
        let mut screen = SettingsScreen::new(&self.specs(settings), SECTIONS);
        stable::place_rows(&mut screen);
        screen
    }

    /// The rows for the screen, showing `settings`.
    pub fn specs(&self, settings: &Settings) -> Vec<RowSpec> {
        let groups = group_keys();
        Row::ALL
            .iter()
            .map(|row| RowSpec {
                section: row.section(),
                kind: self.kind(*row, settings),
                restart_required: row.restart_required(),
                group: group_index(&groups, row.group()),
            })
            .chain(super::otd::specs(&groups))
            .chain(super::sounds_page::specs(&groups))
            .collect()
    }

    /// The widget a pinned `row` shows in the toolbar's popup, in the state `settings` have;
    /// `None` for a row that cannot be pinned (ADR-0168).
    pub fn pin_widget(&self, row: Row, settings: &Settings) -> Option<RowWidget> {
        if !row.pinnable() {
            return None;
        }
        let kind = self.kind(row, settings);
        let widget = match kind {
            _ if matches!(
                row,
                Row::Language | Row::FileAssociations | Row::UpdatesCheck | Row::UpdatesChannel
            ) =>
            {
                RowWidget::Nav
            }
            _ if row == Row::Sensitivity && !settings.input.high_precision_mouse => RowWidget::Nav,
            _ if row == Row::FullscreenSize && settings.window.mode != WindowMode::Fullscreen => {
                RowWidget::Nav
            }
            _ if row == Row::WindowedSize && settings.window.mode != WindowMode::Windowed => {
                RowWidget::Nav
            }
            _ if row == Row::ScreenshotQuality
                && settings.general.screenshot_format != ScreenshotFormat::Jpeg =>
            {
                RowWidget::Nav
            }
            _ if row == Row::MinimiseOnFocusLoss
                && settings.window.mode != WindowMode::Fullscreen =>
            {
                RowWidget::Nav
            }
            RowKind::Slider { .. } if row == Row::Sensitivity => {
                match slam_ui::settings_screen::widget_of(kind) {
                    RowWidget::Slider(slider) => RowWidget::Slider(slider.with_free(true)),
                    widget => widget,
                }
            }
            RowKind::Toggle { .. }
            | RowKind::Slider { .. }
            | RowKind::Dropdown { options: 1.., .. }
            | RowKind::Segmented { .. }
            | RowKind::SegmentedBare { .. } => slam_ui::settings_screen::widget_of(kind),
            _ => RowWidget::Nav,
        };
        Some(widget)
    }

    /// The least, the most, the step and the value of `row`'s slider at `settings`; `None`
    /// for another kind of row.
    pub fn slider_of(&self, row: Row, settings: &Settings) -> Option<(f64, f64, f64, f64)> {
        match self.kind(row, settings) {
            RowKind::Slider {
                min,
                max,
                step,
                value,
            } => Some((min, max, step, value)),
            _ => None,
        }
    }

    /// The option count of the list `row` and the option `settings` choose; `None` for
    /// another kind of row.
    pub fn list_of(&self, row: Row, settings: &Settings) -> Option<(usize, usize)> {
        match self.kind(row, settings) {
            RowKind::Dropdown { options, selected } | RowKind::Segmented { options, selected } => {
                Some((options, selected))
            }
            _ => None,
        }
    }

    /// Whether the toggle `row` is on in `settings`; `None` for another kind of row.
    pub fn toggle_of(&self, row: Row, settings: &Settings) -> Option<bool> {
        match self.kind(row, settings) {
            RowKind::Toggle { value } => Some(value),
            _ => None,
        }
    }

    /// The widget of row `row` with the values of `settings`, for the quick settings of the
    /// screen before play (ADR-0190); `None` for a row without a value to change.
    pub fn quick_widget(&self, row: Row, settings: &Settings) -> Option<RowWidget> {
        let kind = self.kind(row, settings);
        matches!(
            kind,
            RowKind::Toggle { .. }
                | RowKind::Slider { .. }
                | RowKind::Dropdown { .. }
                | RowKind::Segmented { .. }
        )
        .then(|| slam_ui::settings_screen::widget_of(kind))
    }

    /// Shows the rows' disabled, hint and hidden states for `settings` on `screen`: the
    /// sensitivity slider is unchangeable without high precision and says why, the high
    /// precision toggle warns where the platform has issues with it, and the display and
    /// resolution rows show as in lazer (ADR-0072), with the options of the display shown.
    /// Does not allocate.
    pub fn refresh(&self, screen: &mut SettingsScreen, settings: &Settings) {
        screen.set_hotkey_hints(settings.general.show_hotkey_hints);
        screen.set_live_numbers(self.item_numbers());
        let high_precision = settings.input.high_precision_mouse;
        let mode = settings.window.mode;
        for (i, row) in Row::ALL.iter().enumerate() {
            screen.set_changed(i, self.is_changed(i, settings));
            screen.set_short_hint(i, self.short_hints.get(i).copied().unwrap_or(false));
            let mut grow = self.grows.get(i).copied().unwrap_or_default();
            if *row == Row::ToolbarEditor {
                grow.label += slam_ui::toolbar::EDITOR_EXTRA_CELLS;
            }
            screen.set_grow(i, grow);
            if let Some(options) = self.option_grows.get(i) {
                screen.set_option_grows(i, Arc::clone(options));
            }
            // A toggle shows its description under its name; other rows have a "?" popup.
            if row.hint_key().is_some() && matches!(screen.widget(i), Some(RowWidget::Toggle(_))) {
                screen.set_hint(i, true);
            }
            match row {
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Settings/Sections/Graphics/LayoutSettings.cs (updateDisplaySettingsVisibility, updateScreenModeWarning)
                Row::NotFullscreenNote => screen.set_hidden(i, mode == WindowMode::Fullscreen),
                Row::MinimiseOnFocusLoss => screen.set_hidden(i, mode != WindowMode::Fullscreen),
                Row::ScalingWidth
                | Row::ScalingHeight
                | Row::ScalingX
                | Row::ScalingY
                | Row::ScalingBackground => {
                    screen.set_hidden(i, settings.scaling.mode == ScalingMode::Off)
                }
                Row::ScalingDim => screen.set_hidden(
                    i,
                    settings.scaling.mode == ScalingMode::Off || !settings.scaling.background,
                ),
                // The slider follows the device that plays and the flag (ADR-0231); a drag's
                // fractions are the same whole millisecond.
                Row::GlobalOffset => {
                    let shown = self.shown_offset(settings);
                    if let Some(RowWidget::Slider(slider)) = screen.widget(i)
                        && (slider.value() - shown).abs() >= 0.5
                    {
                        screen.set_value(i, RowValue::Slider(shown));
                    }
                }
                Row::OffsetDevice => screen.set_hidden(i, self.own_offset_key(settings).is_none()),
                // The extended gamma widens the slider (ADR-0249).
                Row::Gamma => {
                    let range = settings.gameplay.gamma_range();
                    if let Some(RowWidget::Slider(slider)) = screen.widget(i)
                        && slider.max() != *range.end()
                    {
                        screen.set_slider_range(i, *range.start(), *range.end(), 0.05);
                    }
                }
                // Any other layout has the meter's size of its own (ADR-0252).
                Row::HudMeterScale => {
                    screen.set_hidden(i, settings.hud.layout != Builtin::Stable.id())
                }
                // Without the snap there is no grid to size (ADR-0235).
                Row::ToolbarGridSize => screen.set_hidden(i, !settings.general.toolbar_grid_snap),
                // Nothing to size when the player is off the bar (ADR-0233).
                Row::ToolbarPlayerScale => {
                    screen.set_hidden(i, settings.general.toolbar_player == ToolbarPlayer::Off)
                }
                // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Settings/Sections/Gameplay/InputSettings.cs
                Row::DisableWinKey => screen.set_hidden(i, !WIN_KEY_ROW),
                Row::VideoDriver => screen.set_hidden(i, !VIDEO_DRIVER_ROW),
                Row::Renderer => screen.set_hidden(i, !RENDERER_ROW),
                // The idle spin is gone (ADR-0167); the key stays readable in old files.
                Row::MenuCursorSpin => screen.set_hidden(i, true),
                Row::ScreenshotQuality => {
                    screen.set_hidden(
                        i,
                        settings.general.screenshot_format != ScreenshotFormat::Jpeg,
                    );
                }
                Row::Display | Row::FullscreenSize | Row::WindowedSize => {
                    let (options, selected) = self.display_choice(*row, settings);
                    if let Some(RowWidget::Dropdown(dropdown)) = screen.widget(i)
                        && (dropdown.count() != options || dropdown.selected() != selected)
                    {
                        screen.set_dropdown(i, options, selected);
                    }
                    // The window's own size, listed although no mode has it, does not count,
                    // as lazer does not list it.
                    let options = match (row, self.shown_display(settings)) {
                        (Row::WindowedSize, Some((_, sizes))) => sizes.windowed_modes(),
                        _ => options,
                    };
                    let shown = match row {
                        Row::FullscreenSize => mode == WindowMode::Fullscreen,
                        Row::WindowedSize => mode == WindowMode::Windowed,
                        _ => true,
                    };
                    screen.set_hidden(i, !shown || options <= 1);
                }
                Row::DrawRate | Row::MenuDrawRate | Row::UpdateRate => {
                    if let Some(rate) = rates::RateList::of_list(*row) {
                        let selected = self.selected_rate(rate, settings);
                        if let Some(RowWidget::Dropdown(dropdown)) = screen.widget(i)
                            && dropdown.selected() != selected
                        {
                            screen.set_dropdown(i, rate.custom() + 1, selected);
                        }
                    }
                }
                // The field shows under its list while that is on "Custom".
                Row::DrawHz | Row::MenuDrawHz | Row::UpdateHz => {
                    if let Some(rate) = rates::RateList::of_field(*row) {
                        let custom = self.selected_rate(rate, settings) == rate.custom();
                        let hz = self.rate_hz(rate, settings);
                        if custom
                            && let Some(RowWidget::Numbers(field)) = screen.widget(i)
                            && (f64::from(field.values[0]) - hz).abs() >= 0.5
                        {
                            screen.set_value(i, RowValue::Slider(hz.round()));
                        }
                        screen.set_hidden(i, !custom);
                    }
                }
                Row::SkinActions => {
                    let (_, selected) = self.skin_choice(settings);
                    screen.set_skin_actions(i, skin_actions_enabled(selected));
                }
                Row::FileAssociations => screen.set_hint(i, true),
                Row::UiStyle => screen.set_available(i, UiStyle::ALL.len()),
                Row::DiscordPresence => screen.set_disabled(i, !crate::discord::registered()),
                Row::Sensitivity => {
                    screen.set_disabled(i, !high_precision);
                    screen.set_hint(i, !high_precision);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod fit_tests;
