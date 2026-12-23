//! The settings screen's rows: what each edits in [`Settings`], and their texts. The
//! screen itself (`slam-ui`) knows only indices and values.

use slam_audio::{Backend, DeviceInfo};
use slam_input::{Displays, VideoDriver, WindowMode};
use slam_osu::replay::Actions;
use slam_play::FpsCorner;
use slam_text::FontRegistry;
use slam_ui::i18n::{BUILTIN_LANGUAGES, FALLBACK_LANGUAGE, FluentArgs, Localizer};
use slam_ui::settings_screen::{
    Grow, RowKind, RowLabels, RowSpec, RowValue, RowWidget, SettingsLabels, SettingsScreen,
};
use slam_ui::theme::Theme;
use slam_ui::widgets::{DropdownView, RateScale};
use std::borrow::Cow;
use std::sync::Arc;

use super::keybinds;
use crate::displays::{DisplayLists, DisplayViews};
use crate::settings::model::{ModHotkeyStyle, ReskinTiming, SkinHotkeyScope};
use crate::settings::{
    BreakDisplay, DrawRate, FpsScreens, HitsoundDelay, InputSettings, KeyOverlayAnimation, KeySlot,
    MenuBackground, MenuSounds, MenuStyle, PauseMenuStyle, PlayfieldBorder, RendererChoice,
    ResultsStyle, ResultsToolbar, ScalingMode, ScreenshotFormat, Settings, SkipButtonStyle,
    ThumbnailStyle, Thumbnails, Timing, skins,
};
use crate::update::Channel;
use slam_osu::RulesProfile;
use slam_ui::cursor::CursorStyle;
use slam_ui::hud_layout::Builtin;
use slam_ui::settings_screen::icons::Icon;
use slam_ui::song_select::DifficultyInfo;
use slam_ui::theme::{Animations, ColourScheme, UI_SCALE_RANGE};
use slam_ui::toolbar::{PinnedStyle, ToolbarPlayer, ToolbarStyle, ToolbarVisibility};
use slam_ui::volume::OverlayStyle;
use slam_ui::widgets::{ButtonIcon, MAX_SEGMENTS};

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
    let rows = rows
        .chain(super::otd::OtdRow::ALL.iter().map(|row| row.group()))
        .chain(super::sounds_page::SoundRow::all().map(|row| row.group()));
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

/// The settings screen's device dropdown over `devices`, `saved` being the chosen one
/// (ADR-0089). Lays its texts out: call it off the hot paths.
pub fn device_view(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    localizer: &Localizer,
    devices: Vec<DeviceInfo>,
    saved: Option<&str>,
) -> DropdownView {
    let options = device_labels(localizer, &device_options(devices, saved));
    DropdownView::new(Arc::clone(registry), theme, &options)
}

/// The indices of the display, fullscreen size and windowed size rows (ADR-0072).
pub fn display_rows() -> [usize; 4] {
    let [display, fullscreen, windowed] = [Row::Display, Row::FullscreenSize, Row::WindowedSize]
        .map(|row| {
            Row::ALL
                .iter()
                .position(|r| *r == row)
                .expect("Row::ALL lists every row")
        });
    [
        display,
        fullscreen,
        windowed,
        super::otd::OtdRow::Display.index(),
    ]
}

/// The option texts of the displays: model and size, the connector for equal ones (ADR-0072).
pub fn display_texts(localizer: &Localizer, entries: Vec<(String, [i32; 4])>) -> Vec<String> {
    super::super::displays::display_labels(&entries, |model, width, height, connector| {
        let mut args = FluentArgs::new();
        args.set("name", model.to_owned());
        args.set("width", width.to_string());
        args.set("height", height.to_string());
        match connector {
            Some(c) => {
                args.set("connector", c.to_owned());
                localizer.format("settings-option-display-connector", Some(&args))
            }
            None => localizer.format("settings-option-display", Some(&args)),
        }
        .into_owned()
    })
}

/// The draw thread's dropdowns of the display and resolution rows for `lists` (ADR-0072).
/// Allocates: the `slam-displays` thread.
pub fn display_views(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    localizer: &Localizer,
    displays: &Displays,
    lists: &DisplayLists,
) -> DisplayViews {
    let size = |[w, h]: [u16; 2]| {
        let mut args = FluentArgs::new();
        args.set("width", w.to_string());
        args.set("height", h.to_string());
        localizer
            .format("settings-option-size", Some(&args))
            .into_owned()
    };
    let view = |options: &[String]| DropdownView::new(Arc::clone(registry), theme, options);
    let names = display_texts(
        localizer,
        displays
            .list
            .iter()
            .map(|d| (d.name.clone(), d.bounds))
            .collect(),
    );
    let default = localizer
        .format("settings-option-default", None)
        .into_owned();
    let mut tablet = names.clone();
    tablet.push(
        localizer
            .format("settings-tablet-all-displays", None)
            .into_owned(),
    );
    DisplayViews {
        generation: lists.generation,
        display: view(&names),
        tablet: view(&tablet),
        fullscreen: lists
            .displays
            .iter()
            .map(|sizes| {
                let options: Vec<String> = sizes
                    .fullscreen
                    .iter()
                    .map(|s| s.map_or_else(|| default.clone(), size))
                    .collect();
                view(&options)
            })
            .collect(),
        windowed: lists
            .displays
            .iter()
            .map(|sizes| {
                let options: Vec<String> = sizes.windowed.iter().map(|s| size(*s)).collect();
                view(&options)
            })
            .collect(),
    }
}

/// The texts of the skin row's searchable list besides the options (ADR-0210).
pub fn skin_picker_labels(localizer: &Localizer) -> slam_ui::widgets::PickerLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    slam_ui::widgets::PickerLabels {
        placeholder: text("settings-skin-search-placeholder"),
        counter: text("settings-skin-search-counter"),
        hints: [
            "settings-search-key-move",
            "settings-search-move",
            "settings-skin-search-key-select",
            "settings-skin-search-select",
            "settings-search-key-clear",
            "settings-skin-search-close",
        ]
        .iter()
        .map(|key| text(key))
        .collect(),
    }
}

/// The skin row's option labels for `skins`: the default skin, then the folders.
pub fn skin_options(localizer: &Localizer, skins: &[String]) -> Vec<String> {
    std::iter::once(
        localizer
            .format("settings-option-default-skin", None)
            .into_owned(),
    )
    .chain(skins.iter().cloned())
    .collect()
}

/// The profile row's option labels for `profiles`: none, then the profiles (ADR-0193).
pub fn profile_options(localizer: &Localizer, profiles: &[String]) -> Vec<String> {
    std::iter::once(
        localizer
            .format("settings-option-no-profile", None)
            .into_owned(),
    )
    .chain(profiles.iter().cloned())
    .collect()
}

/// The key of a built-in layout's name.
pub fn builtin_layout_key(builtin: Builtin) -> &'static str {
    match builtin {
        Builtin::Stable => "hud-layout-builtin-stable",
        Builtin::Skin => "hud-layout-builtin-skin",
    }
}

/// The layout row's option labels for the player's own layouts `own` (`(id, name)`): the
/// built-ins by their localised names, then `own` as given (ADR-0195).
pub fn layout_options(localizer: &Localizer, own: &[(String, String)]) -> Vec<String> {
    Builtin::ALL
        .iter()
        .map(|b| localizer.format(builtin_layout_key(*b), None).into_owned())
        .chain(own.iter().map(|(_, name)| name.clone()))
        .collect()
}

/// The index of the HUD layout row.
pub fn layout_row() -> usize {
    Row::ALL
        .iter()
        .position(|row| *row == Row::HudLayout)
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

/// The range of the cursor size slider (lazer's `GameplayCursorSize`, ADR-0086).
const CURSOR_SIZE_RANGE: (f64, f64) = (0.1, 2.0);

/// The range of the menu cursor size slider (ADR-0184).
const MENU_CURSOR_SIZE_RANGE: (f64, f64) = (0.5, 2.0);

/// The range of the stable layout's meter size slider, in percents.
const METER_SCALE_PERCENT: (f64, f64) = (50.0, 200.0);

/// The interface scale sliders show percents: this is their step (ADR-0118).
const UI_SCALE_STEP_PERCENT: f64 = 5.0;

const BUFFER_PRESETS: [u32; 6] = [64, 128, 256, 512, 1024, 2048];
/// The rate sliders' notches and labels: every 1000 Hz (ADR-0210); the low rates are typed
/// or reached with Shift.
const RATE_NOTCHES: [f64; 8] = [
    1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0,
];

/// The gameplay and menu frame rate sliders' scale: 1 to 8000 Hz linear, then unlimited (value 0).
pub(crate) const DRAW_SCALE: RateScale = RateScale {
    min: crate::settings::MIN_FRAME_HZ,
    max: slam_engine::limiter::MAX_HZ,
    floor: 60.0,
    notches: &RATE_NOTCHES,
    labels: &[
        1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 0.0,
    ],
    unlimited: true,
};

/// The update rate slider's scale: the same range, no unlimited end.
pub(crate) const UPDATE_SCALE: RateScale = RateScale {
    min: crate::settings::MIN_UPDATE_HZ,
    max: slam_engine::limiter::MAX_HZ,
    floor: 1000.0,
    notches: &RATE_NOTCHES,
    labels: &RATE_NOTCHES,
    unlimited: false,
};

/// A frame rate as the rate slider holds it: hertz, 0 for unlimited.
fn rate_value(rate: DrawRate) -> f64 {
    match rate {
        DrawRate::Unlimited => 0.0,
        DrawRate::Hz(hz) => hz,
    }
}

/// The frame rate a slider's `value` is: 0 is unlimited, a rate out of the limiter's range is
/// refused.
fn draw_rate_of(value: f64) -> Option<DrawRate> {
    if value == 0.0 {
        return Some(DrawRate::Unlimited);
    }
    DrawRate::Hz(value.round()).validate().ok()
}

/// The Windows key row shows on Windows, as lazer's, and on Linux, where it blocks the
/// desktop's shortcuts (ADR-0094).
const WIN_KEY_ROW: bool = cfg!(any(windows, target_os = "linux"));
/// What the Windows key row says: Linux blocks every desktop shortcut, not one key.
const WIN_KEY_LABEL: &str = if cfg!(windows) {
    "settings-gameplay-disable-win-key"
} else {
    "settings-gameplay-disable-shortcuts"
};
/// The video driver row shows on Linux only: other platforms have one driver (ADR-0097).
const VIDEO_DRIVER_ROW: bool = cfg!(target_os = "linux");
/// The renderer row shows on Windows only: elsewhere OpenGL is the only renderer (ADR-0104).
const RENDERER_ROW: bool = cfg!(windows);
/// Whether the platform has known issues with the high precision mouse (ADR-0069): lazer
/// switches it off by default and warns on Linux and macOS.
const PLATFORM_WARNING: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// A row of the screen; the screen's row index is the position in [`Row::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Opens the game's data folder in the file manager.
    OpenDataFolder,
    /// Opens the log of this run, `logs/slam.log`, with the system's opener.
    OpenLogFile,
    MasterVolume,
    MusicVolume,
    EffectsVolume,
    HitsoundVolume,
    MenuMusic,
    MenuMusicVolume,
    /// Opens the page of the interface sounds (ADR-0255).
    Sounds,
    HitsoundDelay,
    PositionalHitsoundsLevel,
    Backend,
    /// The output device, applied at the next start (#286).
    Device,
    BufferFrames,
    /// The output latency the buffer size gives, a line under its control: its name is
    /// the computed text (see [`latency_text`]).
    BufferLatency,
    GlobalOffset,
    /// The line under the offset: the output device whose offset the slider edits
    /// (ADR-0231); its name is the computed text.
    OffsetDevice,
    /// Each output device has its own offset (ADR-0231).
    OffsetPerDevice,
    /// The button that opens the key bindings page (ADR-0210); its summary counts the
    /// actions and the conflicts.
    KeyBindings,
    /// The button that opens the tablet page (ADR-0213); its summary is the tablet's name.
    ConfigureTablet,
    MouseButtons,
    HighPrecisionMouse,
    MouseSideButtons,
    Sensitivity,
    /// The file format of screenshots (ADR-0206).
    ScreenshotFormat,
    /// The JPEG quality of screenshots; hidden for PNG (ADR-0206).
    ScreenshotQuality,
    // The rows of the key bindings page, in its groups: gameplay (two plates each),
    // interface, volume, skins, and the danger zone.
    LeftKey1,
    LeftKey2,
    RightKey1,
    RightKey2,
    SmokeKey1,
    SmokeKey2,
    ToggleFpsKey,
    ToggleSettingsKey,
    ScreenshotKey,
    ToggleLeaderboardKey,
    PracticeKey,
    VolumeUpKey,
    VolumeDownKey,
    VolumePreviousKey,
    VolumeNextKey,
    ToggleMuteKey,
    PreviousSkinKey,
    NextSkinKey,
    RandomSkinKey,
    ResetKeys,
    /// The interface language, applied as it is picked (ADR-0088, ADR-0091).
    Language,
    ScreenMode,
    /// lazer's warning that windowed modes add latency (ADR-0072).
    NotFullscreenNote,
    Display,
    FullscreenSize,
    WindowedSize,
    /// Shown in fullscreen only, as lazer (ADR-0073).
    MinimiseOnFocusLoss,
    /// Screen scaling: what is scaled, the area and what is around it (ADR-0261).
    ScalingMode,
    ScalingWidth,
    ScalingHeight,
    ScalingX,
    ScalingY,
    ScalingBackground,
    ScalingDim,
    /// The video driver SDL starts with on Linux, applied after a restart (ADR-0097).
    VideoDriver,
    /// The renderer on Windows, applied after a restart (ADR-0104).
    Renderer,
    /// Whether the startup intro plays; read at start (ADR-0114).
    Intro,
    /// Whether the startup intro speaks its words; read at start (ADR-0256).
    IntroVoice,
    /// Opens the interface's design settings page (ADR-0219).
    Design,
    /// How the main menu's buttons come out (ADR-0186).
    MenuStyle,
    MenuLinks,
    /// The interface colour scheme (ADR-0117).
    ColourScheme,
    /// The volume overlay layout (ADR-0210).
    VolumeOverlay,
    ToolbarEditorHelp,
    ToolbarEditor,
    /// Items dropped on the toolbar snap to a grid (ADR-0235).
    ToolbarGridSnap,
    /// The grid's step (ADR-0235).
    ToolbarGridSize,
    /// Puts the toolbar's items back to the default arrangement (ADR-0235).
    ToolbarResetLayout,
    /// The menus' top toolbar appearance (ADR-0218).
    ToolbarStyle,
    ToolbarVisibility,
    /// How settings pinned to the toolbar are shown (ADR-0218).
    PinnedStyle,
    /// How the toolbar's music player shows itself: a button or a pill (ADR-0232).
    ToolbarPlayer,
    /// How big the player is in the bar (ADR-0233).
    ToolbarPlayerScale,
    /// Toolbar transparency in Glass mode (ADR-0218).
    ToolbarTransparency,
    /// Toolbar background blur in Glass mode (ADR-0218).
    ToolbarBlur,
    /// Height of the top toolbar (ADR-0220).
    ToolbarHeight,
    /// Size of icons on the top toolbar (ADR-0220).
    ToolbarIconSize,
    ToolbarChipWidth,
    ToolbarPopupWidth,
    ToolbarPopupHeight,
    /// Space above the top toolbar (ADR-0220).
    ToolbarMarginTop,
    /// Space to the right of the top toolbar (ADR-0220).
    ToolbarMarginRight,
    /// Space below the top toolbar (ADR-0220).
    ToolbarMarginBottom,
    /// Space to the left of the top toolbar (ADR-0220).
    ToolbarMarginLeft,
    /// Strength of the top toolbar's shadow, independent of global shadows (ADR-0221).
    ToolbarShadowStrength,
    ToolbarFadeLength,
    /// Whether the interface effects are on; applies live (ADR-0123).
    Effects,
    /// Whether the menus' parallax is on; applies live (ADR-0136).
    ParallaxEnabled,
    /// The strength of the menus' parallax; applies live (ADR-0132).
    Parallax,
    /// Whether the menu backgrounds are blurred; applies live (ADR-0136).
    Blur,
    /// The depth of the background blur; applies live (ADR-0136).
    BlurStrength,
    /// Whether buttons, rows and panels cast shadows; applies live (ADR-0136).
    Shadows,
    /// The strength of the shadows; applies live (ADR-0136).
    ShadowStrength,
    /// How much the interface moves (ADR-0210); applies live.
    Animations,
    /// How fast the interface's animations run (ADR-0210); applies live.
    AnimationSpeed,
    /// Whether the keys' hints show next to the controls (ADR-0210); applies live.
    ShowHotkeyHints,
    /// The scale of the menus (ADR-0118).
    MenuScale,
    /// The scale of the HUD and the pause and fail menus (ADR-0118).
    GameScale,
    /// The strip that shows the selected skin's sprites above the skin row (ADR-0210); the
    /// shell draws them over the space the screen reserves.
    SkinPreview,
    Skin,
    /// Rename, export and delete the selected skin, side by side under its row (ADR-0210).
    SkinActions,
    /// The skin profile (ADR-0192, ADR-0193): none, then the profiles in `skin-profiles`.
    SkinProfile,
    /// Where the skin keys act (ADR-0201).
    SkinHotkeysScope,
    /// Whether a switch by the skin keys shows a toast (ADR-0201).
    SkinHotkeyToast,
    /// When a running play takes its new look (ADR-0202).
    SkinApplyInPlay,
    /// Opens the skin builder (ADR-0193); not in a play.
    SkinBuilder,
    /// The active HUD layout (ADR-0195): the built-ins, then the player's own.
    HudLayout,
    HudMeterScale,
    /// Opens the HUD layouts screen (ADR-0195); not in a play.
    HudLayouts,
    BeatmapSkins,
    /// With a skin profile, the beatmap's skin before it (ADR-0192).
    BeatmapSkinOverProfile,
    BeatmapColours,
    BeatmapHitsounds,
    /// The cursor of the menus; applies live (ADR-0124).
    MenuCursor,
    /// The menu cursor turns towards a drag; applies live (ADR-0136).
    MenuCursorRotate,
    /// The menu cursor spins while the pointer rests; applies live (ADR-0136).
    MenuCursorSpin,
    /// The menu cursor leaves a trail; applies live (ADR-0136).
    MenuCursorTrail,
    MenuCursorSize,
    /// The menu cursor sends a ring out at each press; applies live (ADR-0136).
    MenuCursorRipple,
    /// The gameplay cursor (ADR-0124).
    CursorStyle,
    CursorSize,
    AutoCursorSize,
    CursorTrail,
    /// The gameplay cursor sends a ring out at each press (ADR-0159).
    CursorRipple,
    HitLighting,
    ComboBursts,
    /// Where the menu sounds come from (ADR-0120).
    MenuSounds,
    /// The volume of the interface sounds (ADR-0255).
    MenuSoundsVolume,
    /// Puts every interface sound back.
    MenuSoundsReset,
    /// What the main menu shows behind its content (ADR-0119).
    MenuBackground,
    PauseMenuStyle,
    /// How the skip button looks (ADR-0160).
    SkipButton,
    /// Which look the results screen takes (ADR-0163).
    ResultsStyle,
    /// Whether the top bar stays over the results screen (ADR-0249).
    ResultsToolbar,
    UpdateHz,
    DrawHz,
    MenuDrawHz,
    ShowFps,
    FpsCorner,
    FpsScreens,
    /// What the FPS counter shows (ADR-0138).
    FpsMode,
    /// Whether the screen before play shows (ADR-0190).
    PlayerLoader,
    /// Which rules profile plays follow (ADR-0150).
    Rules,
    /// Gamma of the play's picture (ADR-0246).
    Gamma,
    /// Whether the gamma slider reaches [`Gameplay::GAMMA_EXTENDED_RANGE`] (ADR-0249).
    ///
    /// [`Gameplay::GAMMA_EXTENDED_RANGE`]: crate::settings::model::Gameplay::GAMMA_EXTENDED_RANGE
    ExtendedGamma,
    Dim,
    SongSelectDim,
    /// Height of a set row in the song list (ADR-0149).
    SongSelectSetHeight,
    /// Height of a difficulty row in the song list (ADR-0149).
    SongSelectDifficultyHeight,
    /// Multipliers of the info panel's width and height, and whether its width follows
    /// its texts (ADR-0168).
    SongSelectCurve,
    SongSelectInfoWidth,
    SongSelectInfoHeight,
    SongSelectInfoAutoWidth,
    /// What a difficulty row shows beside its name (ADR-0151).
    SongSelectDifficultyInfo,
    /// How letter keys toggle mods (ADR-0155).
    SongSelectModHotkeys,
    /// Height of the song list's thumbnails (ADR-0127).
    SongSelectThumbnails,
    /// Where a set's thumbnail goes (ADR-0174).
    SongSelectThumbnailStyle,
    SongSelectSelectedPattern,
    AlwaysPlayFirstComboBreak,
    /// Shows the skin's warning arrows before a break ends (ADR-0142).
    WarningArrows,
    /// Breaks can be skipped as the intro can.
    SkipBreaks,
    /// Practice mode may start (ADR-0262).
    Practice,
    /// The line round the playfield (ADR-0261).
    PlayfieldBorder,
    /// Shows the skin's countdown before the first object (ADR-0142).
    Countdown,
    /// Plays the countdown's and the sections' sounds (ADR-0142).
    ServiceSounds,
    /// What a break shows besides the warning arrows (ADR-0142).
    BreakDisplay,
    DisableWinKey,
    SnakingIn,
    SnakingOut,
    KeyOverlay,
    KeyOverlayAnimation,
    HudAnimations,
    PauseMenuScale,
    /// How long quick retry and quick exit are held (lazer's `UIHoldActivationDelay`).
    HoldToConfirm,
    /// The restart's black cover and sound (ADR-0164).
    RestartAnimation,
    SongsFolder,
    /// Opens the bug report form, filled in.
    FeedbackBug,
    /// Opens the feature request form.
    FeedbackFeature,
    /// Opens the project page.
    FeedbackHome,
    /// Whether the Discord status shows what the player does; applies live (ADR-0170).
    DiscordPresence,
    /// Whether SLAM opens osu! files by double click; registers or removes the OS
    /// associations when the panel closes (ADR-0204).
    FileAssociations,
    /// Whether SLAM looks for a newer version at start (ADR-0185).
    UpdatesCheck,
    /// Which releases are offered (ADR-0185).
    UpdatesChannel,
    /// The version running and a badge with where the update stands (ADR-0210).
    UpdatesVersion,
    /// Shows where the update stands; pressed, asks GitHub again (ADR-0185).
    UpdatesStatus,
    /// Downloads the version found; shown while one is available (ADR-0185).
    UpdatesInstall,
    /// Restarts into the downloaded version; shown once it is ready (ADR-0185).
    UpdatesRestart,
    /// Opens the release page where the update cannot be installed here (ADR-0185).
    UpdatesPage,
    /// Puts every setting back to its default but the folders, the keys included; asks
    /// for a hold. Last, so that it ends the General section.
    ResetAll,
}

// The screen ignores rows past its capacity.
const _: () = assert!(
    super::sounds_page::FIRST + super::sounds_page::COUNT <= slam_ui::settings_screen::MAX_ROWS
);

impl Row {
    pub const ALL: [Row; 195] = [
        Row::OpenDataFolder,
        Row::OpenLogFile,
        Row::MasterVolume,
        Row::MusicVolume,
        Row::EffectsVolume,
        Row::HitsoundVolume,
        Row::MenuMusic,
        Row::MenuMusicVolume,
        Row::Sounds,
        Row::HitsoundDelay,
        Row::PositionalHitsoundsLevel,
        Row::Backend,
        Row::Device,
        Row::BufferFrames,
        Row::BufferLatency,
        Row::GlobalOffset,
        Row::OffsetDevice,
        Row::OffsetPerDevice,
        Row::KeyBindings,
        Row::ConfigureTablet,
        Row::MouseButtons,
        Row::HighPrecisionMouse,
        Row::MouseSideButtons,
        Row::Sensitivity,
        Row::ScreenshotFormat,
        Row::ScreenshotQuality,
        Row::LeftKey1,
        Row::LeftKey2,
        Row::RightKey1,
        Row::RightKey2,
        Row::SmokeKey1,
        Row::SmokeKey2,
        Row::ToggleFpsKey,
        Row::ToggleSettingsKey,
        Row::ScreenshotKey,
        Row::ToggleLeaderboardKey,
        Row::PracticeKey,
        Row::VolumeUpKey,
        Row::VolumeDownKey,
        Row::VolumePreviousKey,
        Row::VolumeNextKey,
        Row::ToggleMuteKey,
        Row::PreviousSkinKey,
        Row::NextSkinKey,
        Row::RandomSkinKey,
        Row::ResetKeys,
        Row::Language,
        Row::ScreenMode,
        Row::NotFullscreenNote,
        Row::Display,
        Row::FullscreenSize,
        Row::WindowedSize,
        Row::MinimiseOnFocusLoss,
        Row::ScalingMode,
        Row::ScalingWidth,
        Row::ScalingHeight,
        Row::ScalingX,
        Row::ScalingY,
        Row::ScalingBackground,
        Row::ScalingDim,
        Row::VideoDriver,
        Row::Renderer,
        Row::Intro,
        Row::IntroVoice,
        Row::Design,
        Row::MenuStyle,
        Row::MenuLinks,
        Row::ColourScheme,
        Row::VolumeOverlay,
        Row::ToolbarEditorHelp,
        Row::ToolbarEditor,
        Row::ToolbarGridSnap,
        Row::ToolbarGridSize,
        Row::ToolbarResetLayout,
        Row::ToolbarStyle,
        Row::ToolbarVisibility,
        Row::PinnedStyle,
        Row::ToolbarPlayer,
        Row::ToolbarPlayerScale,
        Row::ToolbarTransparency,
        Row::ToolbarBlur,
        Row::ToolbarHeight,
        Row::ToolbarIconSize,
        Row::ToolbarChipWidth,
        Row::ToolbarPopupWidth,
        Row::ToolbarPopupHeight,
        Row::ToolbarMarginTop,
        Row::ToolbarMarginRight,
        Row::ToolbarMarginBottom,
        Row::ToolbarMarginLeft,
        Row::ToolbarShadowStrength,
        Row::ToolbarFadeLength,
        Row::Effects,
        Row::ParallaxEnabled,
        Row::Parallax,
        Row::Blur,
        Row::BlurStrength,
        Row::Shadows,
        Row::ShadowStrength,
        Row::Animations,
        Row::AnimationSpeed,
        Row::ShowHotkeyHints,
        Row::MenuScale,
        Row::GameScale,
        Row::SkinPreview,
        Row::Skin,
        Row::SkinActions,
        Row::SkinProfile,
        Row::SkinHotkeysScope,
        Row::SkinHotkeyToast,
        Row::SkinApplyInPlay,
        Row::SkinBuilder,
        Row::HudLayout,
        Row::HudMeterScale,
        Row::HudLayouts,
        Row::BeatmapSkins,
        Row::BeatmapSkinOverProfile,
        Row::BeatmapColours,
        Row::BeatmapHitsounds,
        Row::MenuCursor,
        Row::MenuCursorRotate,
        Row::MenuCursorSpin,
        Row::MenuCursorTrail,
        Row::MenuCursorSize,
        Row::MenuCursorRipple,
        Row::CursorStyle,
        Row::CursorSize,
        Row::AutoCursorSize,
        Row::CursorTrail,
        Row::CursorRipple,
        Row::HitLighting,
        Row::ComboBursts,
        Row::MenuSounds,
        Row::MenuSoundsVolume,
        Row::MenuSoundsReset,
        Row::MenuBackground,
        Row::PauseMenuStyle,
        Row::SkipButton,
        Row::ResultsStyle,
        Row::ResultsToolbar,
        Row::UpdateHz,
        Row::DrawHz,
        Row::MenuDrawHz,
        Row::ShowFps,
        Row::FpsCorner,
        Row::FpsScreens,
        Row::FpsMode,
        Row::PlayerLoader,
        Row::Rules,
        Row::Gamma,
        Row::ExtendedGamma,
        Row::Dim,
        Row::SongSelectDim,
        Row::SongSelectSetHeight,
        Row::SongSelectDifficultyHeight,
        Row::SongSelectCurve,
        Row::SongSelectInfoWidth,
        Row::SongSelectInfoHeight,
        Row::SongSelectInfoAutoWidth,
        Row::SongSelectDifficultyInfo,
        Row::SongSelectModHotkeys,
        Row::SongSelectThumbnails,
        Row::SongSelectThumbnailStyle,
        Row::SongSelectSelectedPattern,
        Row::AlwaysPlayFirstComboBreak,
        Row::WarningArrows,
        Row::SkipBreaks,
        Row::Practice,
        Row::PlayfieldBorder,
        Row::Countdown,
        Row::ServiceSounds,
        Row::BreakDisplay,
        Row::DisableWinKey,
        Row::SnakingIn,
        Row::SnakingOut,
        Row::KeyOverlay,
        Row::KeyOverlayAnimation,
        Row::HudAnimations,
        Row::PauseMenuScale,
        Row::HoldToConfirm,
        Row::RestartAnimation,
        Row::SongsFolder,
        Row::FeedbackBug,
        Row::FeedbackFeature,
        Row::FeedbackHome,
        Row::DiscordPresence,
        Row::FileAssociations,
        Row::UpdatesCheck,
        Row::UpdatesChannel,
        Row::UpdatesVersion,
        Row::UpdatesStatus,
        Row::UpdatesInstall,
        Row::UpdatesRestart,
        Row::UpdatesPage,
        Row::ResetAll,
    ];

    /// The page a Feedback row opens.
    pub fn feedback(self) -> Option<crate::feedback::Kind> {
        use crate::feedback::Kind;
        match self {
            Row::FeedbackHome => Some(Kind::Github),
            Row::FeedbackBug => Some(Kind::Bug),
            Row::FeedbackFeature => Some(Kind::Feature),
            Row::UpdatesPage => Some(Kind::Releases),
            _ => None,
        }
    }

    /// Whether the row is a button of the self-updater that talks to its thread
    /// (ADR-0185); the page row opens a link like the feedback rows.
    pub fn is_updater_button(self) -> bool {
        matches!(
            self,
            Row::UpdatesStatus | Row::UpdatesInstall | Row::UpdatesRestart
        )
    }

    /// The key a key row edits.
    pub fn key_slot(self) -> Option<KeySlot> {
        Some(match self {
            Row::LeftKey1 => KeySlot::Play(Actions::LEFT, 0),
            Row::LeftKey2 => KeySlot::Play(Actions::LEFT, 1),
            Row::RightKey1 => KeySlot::Play(Actions::RIGHT, 0),
            Row::RightKey2 => KeySlot::Play(Actions::RIGHT, 1),
            Row::SmokeKey1 => KeySlot::Play(Actions::SMOKE, 0),
            Row::SmokeKey2 => KeySlot::Play(Actions::SMOKE, 1),
            Row::ToggleFpsKey => KeySlot::ToggleFps,
            Row::ToggleSettingsKey => KeySlot::ToggleSettings,
            Row::VolumeUpKey => KeySlot::VolumeUp,
            Row::VolumeDownKey => KeySlot::VolumeDown,
            Row::VolumePreviousKey => KeySlot::VolumePrevious,
            Row::VolumeNextKey => KeySlot::VolumeNext,
            Row::ToggleMuteKey => KeySlot::ToggleMute,
            Row::PreviousSkinKey => KeySlot::PreviousSkin,
            Row::NextSkinKey => KeySlot::NextSkin,
            Row::RandomSkinKey => KeySlot::RandomSkin,
            Row::ScreenshotKey => KeySlot::Screenshot,
            Row::ToggleLeaderboardKey => KeySlot::ToggleLeaderboard,
            Row::PracticeKey => KeySlot::Practice,
            _ => return None,
        })
    }

    /// The screen's row index of the key row for `slot`.
    pub fn key_row(slot: KeySlot) -> Option<usize> {
        Row::ALL.iter().position(|row| row.key_slot() == Some(slot))
    }

    /// The row's name in the settings file (ADR-0168): its label key without the `settings-`
    /// prefix, unique among the rows and stable: a renamed key keeps the old name here.
    pub fn name(self) -> &'static str {
        match self {
            // The two share a label.
            Row::FullscreenSize => return "layout-resolution-fullscreen",
            Row::WindowedSize => return "layout-resolution-windowed",
            _ => {}
        }
        let key = self.label_key();
        key.strip_prefix("settings-").unwrap_or(key)
    }

    /// The row called `name` in the settings file.
    pub fn from_name(name: &str) -> Option<Row> {
        Row::ALL.into_iter().find(|row| row.name() == name)
    }

    /// Settings values and destinations can be pinned. Status, irreversible actions and
    /// controls missing on this platform stay in the settings panel.
    pub fn pinnable(self) -> bool {
        match self {
            Row::VideoDriver => VIDEO_DRIVER_ROW,
            Row::Renderer => RENDERER_ROW,
            Row::DisableWinKey => WIN_KEY_ROW,
            Row::MenuCursorSpin
            | Row::BufferLatency
            | Row::OffsetDevice
            | Row::SkinPreview
            | Row::SkinActions
            | Row::NotFullscreenNote
            | Row::ToolbarEditor
            | Row::ToolbarEditorHelp
            | Row::ToolbarResetLayout
            | Row::MenuSoundsReset
            | Row::ResetAll
            | Row::ResetKeys
            | Row::OpenDataFolder
            | Row::OpenLogFile
            | Row::UpdatesVersion
            | Row::UpdatesStatus
            | Row::UpdatesInstall
            | Row::UpdatesRestart
            | Row::UpdatesPage
            | Row::FeedbackHome
            | Row::FeedbackBug
            | Row::FeedbackFeature => false,
            _ => true,
        }
    }

    pub fn pin_icons(self) -> [Icon; 4] {
        use Icon::*;
        match self {
            Row::Dim | Row::SongSelectDim => [Sun, Moon, Contrast, Monitor],
            Row::GlobalOffset => [Offset, Wave, Sliders, Centre],
            Row::MasterVolume
            | Row::MusicVolume
            | Row::MenuMusicVolume
            | Row::EffectsVolume
            | Row::HitsoundVolume => [Audio, Wave, Headphones, Note],
            Row::MenuMusic => [Note, Audio, Headphones, Wave],
            Row::Skin | Row::SkinProfile | Row::SkinBuilder => [Skin, Layers, Library, Pin],
            Row::Display | Row::WindowedSize | Row::FullscreenSize | Row::ScreenMode => {
                [Monitor, Layers, Centre, Gear]
            }
            Row::Sensitivity => [Cursor, Centre, Frame, Sliders],
            Row::ConfigureTablet => [Tablet, Centre, Sliders, Link],
            Row::KeyBindings => [Keys, Gear, Link, Pin],
            _ if self.key_slot().is_some() => [Keys, Gear, Link, Pin],
            _ => {
                let first = slam_ui::settings_screen::icons::icon(self.section());
                [first, Sliders, Pin, Link]
            }
        }
    }

    /// The key of the row's hint text, if it has one.
    pub fn hint_key(self) -> Option<&'static str> {
        match self {
            Row::HitsoundDelay => Some("settings-audio-hitsound-delay-hint"),
            Row::PositionalHitsoundsLevel => Some("settings-audio-positional-hitsounds-level-hint"),
            Row::Backend => Some("settings-audio-backend-hint"),
            Row::GlobalOffset => Some("settings-offset-global-hint"),
            Row::OffsetPerDevice => Some("settings-offset-per-device-hint"),
            Row::MouseButtons => Some("settings-keys-mouse-buttons-hint"),
            Row::HighPrecisionMouse => Some("settings-input-high-precision-hint"),
            Row::MouseSideButtons => Some("settings-input-mouse-side-buttons-hint"),
            Row::VolumeOverlay => Some("settings-general-volume-overlay-hint"),
            Row::Design => Some("settings-general-design-hint"),
            Row::ToolbarGridSnap => Some("settings-toolbar-grid-snap-hint"),
            Row::ToolbarStyle => Some("settings-general-toolbar-style-hint"),
            Row::ToolbarVisibility => Some("settings-general-toolbar-visibility-hint"),
            Row::PinnedStyle => Some("settings-general-pinned-style-hint"),
            Row::ToolbarPlayer => Some("settings-general-toolbar-player-hint"),
            Row::ToolbarTransparency => Some("settings-general-toolbar-transparency-hint"),
            Row::ToolbarBlur => Some("settings-general-toolbar-blur-hint"),
            Row::ToolbarShadowStrength => Some("settings-general-toolbar-shadow-strength-hint"),
            Row::ToolbarFadeLength => Some("settings-general-toolbar-fade-length-hint"),
            Row::Effects => Some("settings-general-effects-hint"),
            Row::Animations => Some("settings-general-animations-hint"),
            Row::ShowHotkeyHints => Some("settings-general-show-hotkey-hints-hint"),
            Row::MenuScale => Some("settings-general-menu-scale-hint"),
            Row::GameScale => Some("settings-general-game-scale-hint"),
            Row::MenuBackground => Some("settings-general-menu-background-hint"),
            Row::MenuStyle => Some("settings-general-menu-style-hint"),
            Row::MenuLinks => Some("settings-general-menu-links-hint"),
            Row::ScreenMode => Some("settings-layout-screen-mode-hint"),
            Row::VideoDriver => Some("settings-layout-video-driver-hint"),
            Row::Renderer => Some("settings-layout-renderer-hint"),
            Row::UpdateHz => Some("settings-frame-update-rate-hint"),
            Row::DrawHz => Some("settings-frame-draw-rate-hint"),
            Row::MenuDrawHz => Some("settings-frame-menu-draw-rate-hint"),
            Row::FpsMode => Some("settings-frame-fps-mode-hint"),
            Row::PlayerLoader => Some("settings-gameplay-player-loader-hint"),
            Row::ExtendedGamma => Some("settings-gameplay-extended-gamma-hint"),
            Row::SongSelectInfoAutoWidth => Some("settings-song-select-info-auto-width-hint"),
            Row::SongSelectModHotkeys => Some("settings-song-select-mod-hotkeys-hint"),
            Row::BreakDisplay => Some("settings-gameplay-break-display-hint"),
            Row::SkipBreaks => Some("settings-gameplay-skip-breaks-hint"),
            Row::Practice => Some("settings-gameplay-practice-hint"),
            Row::ScalingMode => Some("settings-scaling-mode-hint"),
            Row::AlwaysPlayFirstComboBreak => {
                Some("settings-gameplay-always-play-first-combo-break-hint")
            }
            Row::ServiceSounds => Some("settings-gameplay-service-sounds-hint"),
            Row::SnakingIn => Some("settings-gameplay-snaking-in-hint"),
            Row::SnakingOut => Some("settings-gameplay-snaking-out-hint"),
            Row::HitLighting => Some("settings-gameplay-hit-lighting-hint"),
            Row::ComboBursts => Some("settings-gameplay-combo-bursts-hint"),
            Row::HudAnimations => Some("settings-gameplay-hud-animations-hint"),
            Row::HoldToConfirm => Some("settings-gameplay-hold-to-confirm-hint"),
            Row::Gamma => Some("settings-gameplay-gamma-hint"),
            Row::RestartAnimation => Some("settings-gameplay-restart-animation-hint"),
            Row::BeatmapSkins => Some("settings-gameplay-beatmap-skins-hint"),
            Row::BeatmapColours => Some("settings-gameplay-beatmap-colours-hint"),
            Row::BeatmapHitsounds => Some("settings-gameplay-beatmap-hitsounds-hint"),
            Row::BeatmapSkinOverProfile => Some("settings-gameplay-beatmap-skin-over-profile-hint"),
            Row::AutoCursorSize => Some("settings-gameplay-auto-cursor-size-hint"),
            Row::SkipButton => Some("settings-gameplay-skip-button-hint"),
            Row::PauseMenuStyle => Some("settings-gameplay-pause-menu-style-hint"),
            Row::ResultsStyle => Some("settings-general-results-style-hint"),
            Row::ResultsToolbar => Some("settings-general-results-toolbar-hint"),
            Row::SkinProfile => Some("settings-skin-profile-hint"),
            Row::SkinHotkeysScope => Some("settings-skin-hotkeys-scope-hint"),
            Row::SkinApplyInPlay => Some("settings-skin-apply-in-play-hint"),
            Row::HudLayout => Some("settings-skin-hud-layout-hint"),
            Row::HudMeterScale => Some("settings-skin-hud-meter-scale-hint"),
            Row::DiscordPresence => Some("settings-feedback-discord-hint"),
            Row::UpdatesChannel => Some("settings-updates-channel-hint"),
            Row::Sensitivity => Some("settings-input-sensitivity-hint"),
            Row::Rules => Some("settings-gameplay-rules-hint"),
            Row::FileAssociations => Some("settings-feedback-file-associations-hint"),
            _ => None,
        }
    }

    /// The icon of a button or tile row. The set has no file, bug or arrow icons: the
    /// nearest are used.
    pub fn icon(self) -> Option<ButtonIcon> {
        let icon = match self {
            Row::OpenDataFolder | Row::SongsFolder => Icon::Library,
            Row::OpenLogFile => Icon::File,
            Row::ConfigureTablet => Icon::Tablet,
            Row::Design => Icon::Layout,
            Row::UpdatesStatus => Icon::Reset,
            Row::UpdatesInstall => Icon::Plus,
            Row::UpdatesRestart => Icon::Power,
            Row::UpdatesPage => Icon::External,
            Row::ResetKeys | Row::ResetAll | Row::ToolbarResetLayout | Row::MenuSoundsReset => {
                Icon::Reset
            }
            Row::Sounds => Icon::Audio,
            Row::SkinBuilder => Icon::Skin,
            Row::HudLayouts => Icon::Layout,
            Row::FeedbackBug => Icon::Bug,
            Row::FeedbackFeature => Icon::Mods,
            Row::FeedbackHome => Icon::Branch,
            _ => return None,
        };
        Some(ButtonIcon::Msdf(icon))
    }

    /// Whether the row's button opens something outside the game: it ends in an arrow.
    pub fn external(self) -> bool {
        matches!(
            self,
            Row::OpenDataFolder | Row::OpenLogFile | Row::UpdatesPage
        )
    }

    /// Whether the row's choice may be a segmented control when it has two to four options:
    /// not for those whose options are the machine's or the player's own, or long names.
    pub fn segmented(self) -> bool {
        !matches!(
            self,
            Row::Display
                | Row::Backend
                | Row::FullscreenSize
                | Row::WindowedSize
                | Row::Skin
                | Row::SkinActions
                | Row::SkinProfile
                | Row::ToolbarStyle
                | Row::HudLayout
                | Row::Device
                | Row::Language
                // Names too long for a segment of the panel, in at least one language.
                | Row::MenuBackground
                | Row::PauseMenuStyle
                | Row::FpsMode
                | Row::KeyOverlayAnimation
                | Row::UpdatesChannel
                | Row::SongSelectDifficultyInfo
                | Row::SkinHotkeysScope
                | Row::FpsCorner
                | Row::FpsScreens
        )
    }

    /// The key of the name of the group (card) the row is in. The rows of a group follow one
    /// another within their section in [`Row::ALL`].
    pub fn group(self) -> &'static str {
        match self {
            Row::OpenDataFolder | Row::OpenLogFile => "settings-group-game",
            Row::ResetAll => "settings-group-danger-zone",
            Row::MasterVolume | Row::MusicVolume | Row::EffectsVolume | Row::HitsoundVolume => {
                "settings-group-volume"
            }
            Row::MenuMusic | Row::MenuMusicVolume => "settings-group-main-menu",
            Row::Sounds => "settings-group-sounds",
            Row::MenuSounds | Row::MenuSoundsVolume | Row::MenuSoundsReset => {
                "settings-group-sounds-all"
            }
            Row::HitsoundDelay | Row::PositionalHitsoundsLevel => "settings-group-hitsounds",
            Row::Backend | Row::Device | Row::BufferFrames | Row::BufferLatency => {
                "settings-group-device"
            }
            Row::GlobalOffset | Row::OffsetDevice | Row::OffsetPerDevice => "settings-group-offset",
            Row::KeyBindings => "settings-group-bindings",
            Row::ConfigureTablet => "settings-group-tablet-configure",
            Row::Design => "settings-group-design",
            Row::MouseButtons
            | Row::HighPrecisionMouse
            | Row::MouseSideButtons
            | Row::Sensitivity => "settings-group-mouse",
            Row::ScreenshotFormat | Row::ScreenshotQuality => "settings-group-screenshots",
            Row::LeftKey1
            | Row::LeftKey2
            | Row::RightKey1
            | Row::RightKey2
            | Row::SmokeKey1
            | Row::SmokeKey2 => "settings-group-bind-gameplay",
            Row::ToggleFpsKey
            | Row::ToggleSettingsKey
            | Row::ScreenshotKey
            | Row::ToggleLeaderboardKey
            | Row::PracticeKey => "settings-group-bind-interface",
            Row::VolumeUpKey
            | Row::VolumeDownKey
            | Row::VolumePreviousKey
            | Row::VolumeNextKey
            | Row::ToggleMuteKey => "settings-group-bind-volume",
            Row::PreviousSkinKey | Row::NextSkinKey | Row::RandomSkinKey => {
                "settings-group-bind-skins"
            }
            Row::ResetKeys => "settings-group-danger-zone",
            Row::Language => "settings-group-language",
            Row::ScreenMode
            | Row::NotFullscreenNote
            | Row::Display
            | Row::FullscreenSize
            | Row::WindowedSize
            | Row::MinimiseOnFocusLoss => "settings-group-window",
            Row::ScalingMode
            | Row::ScalingWidth
            | Row::ScalingHeight
            | Row::ScalingX
            | Row::ScalingY
            | Row::ScalingBackground
            | Row::ScalingDim => "settings-group-scaling",
            Row::VideoDriver | Row::Renderer => "settings-group-renderer",
            Row::Intro
            | Row::IntroVoice
            | Row::MenuStyle
            | Row::MenuLinks
            | Row::ColourScheme
            | Row::VolumeOverlay => "settings-group-menu",
            Row::ToolbarEditorHelp
            | Row::ToolbarEditor
            | Row::ToolbarGridSnap
            | Row::ToolbarGridSize
            | Row::ToolbarResetLayout => "settings-group-toolbar-layout",
            Row::ToolbarStyle
            | Row::ToolbarVisibility
            | Row::PinnedStyle
            | Row::ToolbarPlayer
            | Row::ToolbarPlayerScale
            | Row::ToolbarTransparency
            | Row::ToolbarBlur
            | Row::ToolbarHeight
            | Row::ToolbarIconSize
            | Row::ToolbarChipWidth
            | Row::ToolbarPopupWidth
            | Row::ToolbarPopupHeight
            | Row::ToolbarMarginTop
            | Row::ToolbarMarginRight
            | Row::ToolbarMarginBottom
            | Row::ToolbarMarginLeft
            | Row::ToolbarShadowStrength
            | Row::ToolbarFadeLength => "settings-group-toolbar",
            Row::Effects
            | Row::ParallaxEnabled
            | Row::Parallax
            | Row::Blur
            | Row::BlurStrength
            | Row::Shadows
            | Row::ShadowStrength => "settings-group-effects",
            Row::Animations | Row::AnimationSpeed | Row::ShowHotkeyHints => {
                "settings-group-animation"
            }
            Row::MenuScale | Row::GameScale => "settings-group-scale",
            Row::SkinPreview
            | Row::Skin
            | Row::SkinActions
            | Row::SkinProfile
            | Row::SkinHotkeysScope
            | Row::SkinHotkeyToast
            | Row::SkinApplyInPlay
            | Row::SkinBuilder => "settings-group-skin",
            Row::HudLayout | Row::HudMeterScale | Row::HudLayouts => "settings-group-hud",
            Row::BeatmapSkins
            | Row::BeatmapSkinOverProfile
            | Row::BeatmapColours
            | Row::BeatmapHitsounds => "settings-group-beatmap-skins",
            Row::MenuCursor
            | Row::MenuCursorRotate
            | Row::MenuCursorSpin
            | Row::MenuCursorTrail
            | Row::MenuCursorSize
            | Row::MenuCursorRipple => "settings-group-menu-cursor",
            Row::CursorStyle
            | Row::CursorSize
            | Row::AutoCursorSize
            | Row::CursorTrail
            | Row::CursorRipple => "settings-group-cursor",
            Row::HitLighting
            | Row::ComboBursts
            | Row::MenuBackground
            | Row::PauseMenuStyle
            | Row::SkipButton
            | Row::ResultsStyle
            | Row::ResultsToolbar => "settings-group-elements",
            Row::UpdateHz | Row::DrawHz | Row::MenuDrawHz => "settings-group-rates",
            Row::ShowFps | Row::FpsCorner | Row::FpsScreens | Row::FpsMode => {
                "settings-group-fps-counter"
            }
            Row::PlayerLoader | Row::Rules | Row::Gamma | Row::ExtendedGamma | Row::Dim => {
                "settings-group-general"
            }
            Row::SongSelectDim
            | Row::SongSelectSetHeight
            | Row::SongSelectDifficultyHeight
            | Row::SongSelectCurve
            | Row::SongSelectInfoWidth
            | Row::SongSelectInfoHeight
            | Row::SongSelectInfoAutoWidth
            | Row::SongSelectDifficultyInfo
            | Row::SongSelectModHotkeys
            | Row::SongSelectThumbnails
            | Row::SongSelectThumbnailStyle
            | Row::SongSelectSelectedPattern => "settings-group-song-select",
            Row::AlwaysPlayFirstComboBreak
            | Row::WarningArrows
            | Row::SkipBreaks
            | Row::Practice
            | Row::PlayfieldBorder
            | Row::Countdown
            | Row::ServiceSounds
            | Row::BreakDisplay
            | Row::DisableWinKey => "settings-group-play",
            Row::SnakingIn | Row::SnakingOut => "settings-group-objects",
            Row::KeyOverlay | Row::KeyOverlayAnimation | Row::HudAnimations => {
                "settings-group-hud-overlay"
            }
            Row::PauseMenuScale | Row::HoldToConfirm | Row::RestartAnimation => {
                "settings-group-pause"
            }
            Row::SongsFolder => "settings-group-folders",
            Row::FeedbackHome | Row::FeedbackBug | Row::FeedbackFeature => "settings-group-links",
            Row::DiscordPresence | Row::FileAssociations => "settings-group-integration",
            Row::UpdatesCheck
            | Row::UpdatesChannel
            | Row::UpdatesVersion
            | Row::UpdatesStatus
            | Row::UpdatesInstall
            | Row::UpdatesRestart
            | Row::UpdatesPage => "settings-group-updates",
        }
    }

    /// The section of the screen the row is in: one of the `section::*` indices.
    pub fn section(self) -> usize {
        match self {
            Row::MasterVolume
            | Row::MusicVolume
            | Row::MenuMusic
            | Row::MenuMusicVolume
            | Row::Sounds
            | Row::HitsoundVolume
            | Row::EffectsVolume
            | Row::HitsoundDelay
            | Row::PositionalHitsoundsLevel
            | Row::Backend
            | Row::Device
            | Row::BufferFrames
            | Row::BufferLatency => section::AUDIO,
            Row::GlobalOffset | Row::OffsetDevice | Row::OffsetPerDevice => section::OFFSET,
            Row::KeyBindings
            | Row::ConfigureTablet
            | Row::MouseButtons
            | Row::HighPrecisionMouse
            | Row::MouseSideButtons
            | Row::Sensitivity
            | Row::ScreenshotFormat
            | Row::ScreenshotQuality => section::KEYS,
            // The key bindings page's rows are in no section of the list.
            Row::LeftKey1
            | Row::LeftKey2
            | Row::RightKey1
            | Row::RightKey2
            | Row::SmokeKey1
            | Row::SmokeKey2
            | Row::ToggleFpsKey
            | Row::ToggleSettingsKey
            | Row::ScreenshotKey
            | Row::ToggleLeaderboardKey
            | Row::PracticeKey
            | Row::VolumeUpKey
            | Row::VolumeDownKey
            | Row::VolumePreviousKey
            | Row::VolumeNextKey
            | Row::ToggleMuteKey
            | Row::PreviousSkinKey
            | Row::NextSkinKey
            | Row::RandomSkinKey
            | Row::ResetKeys => section::PAGE,
            Row::Language
            | Row::ScreenMode
            | Row::NotFullscreenNote
            | Row::Display
            | Row::FullscreenSize
            | Row::WindowedSize
            | Row::MinimiseOnFocusLoss
            | Row::ScalingMode
            | Row::ScalingWidth
            | Row::ScalingHeight
            | Row::ScalingX
            | Row::ScalingY
            | Row::ScalingBackground
            | Row::ScalingDim
            | Row::VideoDriver
            | Row::Renderer
            | Row::Intro
            | Row::IntroVoice
            | Row::Design
            | Row::GameScale => section::LAYOUT,
            Row::MenuStyle
            | Row::MenuLinks
            | Row::ToolbarStyle
            | Row::ToolbarVisibility
            | Row::PinnedStyle
            | Row::ToolbarPlayer
            | Row::ToolbarPlayerScale
            | Row::ToolbarTransparency
            | Row::ToolbarBlur
            | Row::ToolbarHeight
            | Row::ToolbarIconSize
            | Row::ToolbarChipWidth
            | Row::ToolbarPopupWidth
            | Row::ToolbarPopupHeight
            | Row::ToolbarMarginTop
            | Row::ToolbarMarginRight
            | Row::ToolbarMarginBottom
            | Row::ToolbarMarginLeft
            | Row::ToolbarShadowStrength
            | Row::ToolbarFadeLength
            | Row::ToolbarEditorHelp
            | Row::ToolbarEditor
            | Row::ToolbarGridSnap
            | Row::ToolbarGridSize
            | Row::ToolbarResetLayout
            | Row::ColourScheme
            | Row::VolumeOverlay
            | Row::Effects
            | Row::ParallaxEnabled
            | Row::Parallax
            | Row::Blur
            | Row::BlurStrength
            | Row::Shadows
            | Row::ShadowStrength
            | Row::Animations
            | Row::AnimationSpeed
            | Row::ShowHotkeyHints
            | Row::MenuScale
            | Row::MenuBackground
            | Row::MenuCursor
            | Row::MenuCursorRotate
            | Row::MenuCursorSpin
            | Row::MenuCursorTrail
            | Row::MenuCursorSize
            | Row::MenuCursorRipple
            | Row::PauseMenuStyle
            | Row::ResultsStyle
            | Row::ResultsToolbar
            | Row::PauseMenuScale
            | Row::SongSelectDim
            | Row::SongSelectSetHeight
            | Row::SongSelectDifficultyHeight
            | Row::SongSelectCurve
            | Row::SongSelectInfoWidth
            | Row::SongSelectInfoHeight
            | Row::SongSelectInfoAutoWidth
            | Row::SongSelectDifficultyInfo
            | Row::SongSelectThumbnails
            | Row::SongSelectThumbnailStyle
            | Row::SongSelectSelectedPattern => section::DESIGN,
            // Everything that takes its look or sound from the skin, or is about the
            // cursor (ADR-0133). The rows show in the order of `Row::ALL`.
            Row::SkinPreview
            | Row::Skin
            | Row::SkinActions
            | Row::SkinProfile
            | Row::SkinHotkeysScope
            | Row::SkinHotkeyToast
            | Row::SkinApplyInPlay
            | Row::SkinBuilder
            | Row::HudLayout
            | Row::HudMeterScale
            | Row::HudLayouts
            | Row::BeatmapSkins
            | Row::BeatmapSkinOverProfile
            | Row::BeatmapColours
            | Row::BeatmapHitsounds
            | Row::CursorStyle
            | Row::CursorSize
            | Row::AutoCursorSize
            | Row::CursorTrail
            | Row::CursorRipple
            | Row::HitLighting
            | Row::ComboBursts
            | Row::SkipButton => section::SKIN,
            Row::MenuSounds | Row::MenuSoundsVolume | Row::MenuSoundsReset => section::SOUNDS,
            Row::UpdateHz
            | Row::DrawHz
            | Row::MenuDrawHz
            | Row::ShowFps
            | Row::FpsCorner
            | Row::FpsScreens
            | Row::FpsMode => section::FRAME,
            Row::SongSelectModHotkeys
            | Row::Rules
            | Row::Gamma
            | Row::ExtendedGamma
            | Row::Dim
            | Row::PlayerLoader
            | Row::AlwaysPlayFirstComboBreak
            | Row::WarningArrows
            | Row::SkipBreaks
            | Row::Practice
            | Row::PlayfieldBorder
            | Row::Countdown
            | Row::ServiceSounds
            | Row::BreakDisplay
            | Row::DisableWinKey
            | Row::SnakingIn
            | Row::SnakingOut
            | Row::KeyOverlay
            | Row::KeyOverlayAnimation
            | Row::HudAnimations
            | Row::HoldToConfirm
            | Row::RestartAnimation => section::GAMEPLAY,
            Row::OpenDataFolder
            | Row::OpenLogFile
            | Row::ResetAll
            | Row::UpdatesCheck
            | Row::UpdatesChannel
            | Row::UpdatesVersion
            | Row::UpdatesStatus
            | Row::UpdatesInstall
            | Row::UpdatesRestart
            | Row::UpdatesPage => section::GENERAL,
            Row::SongsFolder => section::LIBRARY,
            Row::FeedbackHome
            | Row::FeedbackBug
            | Row::FeedbackFeature
            | Row::DiscordPresence
            | Row::FileAssociations => section::FEEDBACK,
        }
    }

    pub(super) fn label_key(self) -> &'static str {
        match self {
            Row::MasterVolume => "settings-audio-master-volume",
            Row::MusicVolume => "settings-audio-music-volume",
            Row::MenuMusic => "settings-audio-menu-music",
            Row::MenuMusicVolume => "settings-audio-menu-music-volume",
            Row::HitsoundVolume => "settings-audio-hitsound-volume",
            Row::EffectsVolume => "settings-audio-effects-volume",
            Row::HitsoundDelay => "settings-audio-hitsound-delay",
            Row::PositionalHitsoundsLevel => "settings-audio-positional-hitsounds-level",
            Row::Backend => "settings-audio-backend",
            Row::Device => "settings-audio-device",
            Row::BufferFrames => "settings-audio-buffer",
            Row::BufferLatency => "settings-audio-latency-note",
            Row::GlobalOffset => "settings-offset-global",
            Row::OffsetDevice => "settings-offset-device-note",
            Row::OffsetPerDevice => "settings-offset-per-device",
            Row::KeyBindings => "settings-keys-edit-bindings",
            Row::ConfigureTablet => "settings-tablet-configure",
            Row::Design => "settings-general-design",
            Row::MouseButtons => "settings-keys-mouse-buttons",
            Row::HighPrecisionMouse => "settings-input-high-precision",
            Row::MouseSideButtons => "settings-input-mouse-side-buttons",
            Row::Sensitivity => "settings-input-sensitivity",
            Row::LeftKey1 => "settings-keys-left-1",
            Row::LeftKey2 => "settings-keys-left-2",
            Row::RightKey1 => "settings-keys-right-1",
            Row::RightKey2 => "settings-keys-right-2",
            Row::SmokeKey1 => "settings-keys-smoke-1",
            Row::SmokeKey2 => "settings-keys-smoke-2",
            Row::ToggleFpsKey => "settings-keys-toggle-fps",
            Row::ToggleSettingsKey => "settings-keys-toggle-settings",
            Row::VolumeUpKey => "settings-keys-volume-up",
            Row::VolumeDownKey => "settings-keys-volume-down",
            Row::VolumePreviousKey => "settings-keys-volume-previous",
            Row::VolumeNextKey => "settings-keys-volume-next",
            Row::ToggleMuteKey => "settings-keys-toggle-mute",
            Row::PreviousSkinKey => "settings-keys-previous-skin",
            Row::NextSkinKey => "settings-keys-next-skin",
            Row::RandomSkinKey => "settings-keys-random-skin",
            Row::ScreenshotKey => "settings-keys-screenshot",
            Row::ToggleLeaderboardKey => "settings-keys-toggle-leaderboard",
            Row::PracticeKey => "settings-keys-practice",
            Row::ScreenshotFormat => "settings-general-screenshot-format",
            Row::ScreenshotQuality => "settings-general-screenshot-quality",
            Row::ResetKeys => "settings-keys-reset",
            Row::Language => "settings-layout-language",
            Row::Intro => "settings-general-intro",
            Row::IntroVoice => "settings-general-intro-voice",
            Row::ColourScheme => "settings-general-colour-scheme",
            Row::VolumeOverlay => "settings-general-volume-overlay",
            Row::ToolbarStyle => "settings-general-toolbar-style",
            Row::ToolbarVisibility => "settings-general-toolbar-visibility",
            Row::PinnedStyle => "settings-general-pinned-style",
            Row::ToolbarPlayer => "settings-general-toolbar-player",
            Row::ToolbarPlayerScale => "settings-general-toolbar-player-scale",
            Row::ToolbarTransparency => "settings-general-toolbar-transparency",
            Row::ToolbarBlur => "settings-general-toolbar-blur",
            Row::ToolbarHeight => "settings-general-toolbar-height",
            Row::ToolbarIconSize => "settings-general-toolbar-icon-size",
            Row::ToolbarChipWidth => "settings-general-toolbar-chip-width",
            Row::ToolbarPopupWidth => "settings-general-toolbar-popup-width",
            Row::ToolbarPopupHeight => "settings-general-toolbar-popup-height",
            Row::ToolbarMarginTop => "settings-general-toolbar-margin-top",
            Row::ToolbarMarginRight => "settings-general-toolbar-margin-right",
            Row::ToolbarMarginBottom => "settings-general-toolbar-margin-bottom",
            Row::ToolbarMarginLeft => "settings-general-toolbar-margin-left",
            Row::ToolbarShadowStrength => "settings-general-toolbar-shadow-strength",
            Row::ToolbarFadeLength => "settings-general-toolbar-fade-length",
            Row::ToolbarEditorHelp => "settings-toolbar-editor-help",
            Row::ToolbarEditor => "settings-toolbar-editor",
            Row::ToolbarGridSnap => "settings-toolbar-grid-snap",
            Row::ToolbarGridSize => "settings-toolbar-grid-size",
            Row::ToolbarResetLayout => "settings-toolbar-reset-layout",
            Row::Effects => "settings-general-effects",
            Row::Parallax => "settings-general-parallax",
            Row::ParallaxEnabled => "settings-general-parallax-enabled",
            Row::Blur => "settings-general-blur",
            Row::BlurStrength => "settings-general-blur-strength",
            Row::Shadows => "settings-general-shadows",
            Row::ShadowStrength => "settings-general-shadow-strength",
            Row::MenuCursorRotate => "settings-general-cursor-rotate",
            Row::MenuCursorSpin => "settings-general-cursor-spin",
            Row::MenuCursorTrail => "settings-general-cursor-trail",
            Row::MenuCursorSize => "settings-menu-cursor-size",
            Row::MenuCursorRipple => "settings-general-cursor-ripple",
            Row::Animations => "settings-general-animations",
            Row::AnimationSpeed => "settings-general-animation-speed",
            Row::ShowHotkeyHints => "settings-general-show-hotkey-hints",
            Row::MenuScale => "settings-general-menu-scale",
            Row::GameScale => "settings-general-game-scale",
            Row::MenuBackground => "settings-general-menu-background",
            Row::MenuCursor => "settings-general-menu-cursor",
            Row::CursorStyle => "settings-gameplay-cursor-style",
            Row::MenuSounds => "settings-audio-menu-sounds",
            Row::MenuSoundsVolume => "settings-audio-menu-sounds-volume",
            Row::MenuSoundsReset => "settings-audio-menu-sounds-reset",
            Row::Sounds => "settings-audio-sounds",
            Row::ScreenMode => "settings-layout-screen-mode",
            Row::NotFullscreenNote => "settings-layout-not-fullscreen-note",
            Row::Display => "settings-layout-display",
            Row::FullscreenSize | Row::WindowedSize => "settings-layout-resolution",
            Row::MinimiseOnFocusLoss => "settings-layout-minimise-on-focus-loss",
            Row::ScalingMode => "settings-scaling-mode",
            Row::ScalingWidth => "settings-scaling-width",
            Row::ScalingHeight => "settings-scaling-height",
            Row::ScalingX => "settings-scaling-x",
            Row::ScalingY => "settings-scaling-y",
            Row::ScalingBackground => "settings-scaling-background",
            Row::ScalingDim => "settings-scaling-dim",
            Row::VideoDriver => "settings-layout-video-driver",
            Row::Renderer => "settings-layout-renderer",
            Row::UpdateHz => "settings-frame-update-rate",
            Row::DrawHz => "settings-frame-draw-rate",
            Row::MenuDrawHz => "settings-frame-menu-draw-rate",
            Row::ShowFps => "settings-frame-show-fps",
            Row::FpsCorner => "settings-frame-fps-corner",
            Row::FpsScreens => "settings-frame-fps-screens",
            Row::FpsMode => "settings-frame-fps-mode",
            Row::Dim => "settings-gameplay-dim",
            Row::Gamma => "settings-gameplay-gamma",
            Row::ExtendedGamma => "settings-gameplay-extended-gamma",
            Row::PlayerLoader => "settings-gameplay-player-loader",
            Row::SongSelectDim => "settings-song-select-dim",
            Row::SongSelectSetHeight => "settings-song-select-set-height",
            Row::SongSelectDifficultyHeight => "settings-song-select-difficulty-height",
            Row::SongSelectCurve => "settings-song-select-curve",
            Row::SongSelectInfoWidth => "settings-song-select-info-width",
            Row::SongSelectInfoHeight => "settings-song-select-info-height",
            Row::SongSelectInfoAutoWidth => "settings-song-select-info-auto-width",
            Row::SongSelectDifficultyInfo => "settings-song-select-difficulty-info",
            Row::SongSelectModHotkeys => "settings-song-select-mod-hotkeys",
            Row::SongSelectThumbnails => "settings-song-select-thumbnails",
            Row::SongSelectThumbnailStyle => "settings-song-select-thumbnail-style",
            Row::SongSelectSelectedPattern => "settings-song-select-selected-pattern",
            Row::BeatmapSkins => "settings-gameplay-beatmap-skins",
            Row::BeatmapSkinOverProfile => "settings-gameplay-beatmap-skin-over-profile",
            Row::BeatmapColours => "settings-gameplay-beatmap-colours",
            Row::BeatmapHitsounds => "settings-gameplay-beatmap-hitsounds",
            Row::AlwaysPlayFirstComboBreak => "settings-gameplay-always-play-first-combo-break",
            Row::WarningArrows => "settings-gameplay-warning-arrows",
            Row::SkipBreaks => "settings-gameplay-skip-breaks",
            Row::Practice => "settings-gameplay-practice",
            Row::PlayfieldBorder => "settings-gameplay-playfield-border",
            Row::Countdown => "settings-gameplay-countdown",
            Row::ServiceSounds => "settings-gameplay-service-sounds",
            Row::BreakDisplay => "settings-gameplay-break-display",
            Row::DisableWinKey => WIN_KEY_LABEL,
            Row::SnakingIn => "settings-gameplay-snaking-in",
            Row::SnakingOut => "settings-gameplay-snaking-out",
            Row::HitLighting => "settings-gameplay-hit-lighting",
            Row::ComboBursts => "settings-gameplay-combo-bursts",
            Row::KeyOverlay => "settings-gameplay-key-overlay",
            Row::KeyOverlayAnimation => "settings-gameplay-key-overlay-animation",
            Row::HudAnimations => "settings-gameplay-hud-animations",
            Row::CursorTrail => "settings-gameplay-cursor-trail",
            Row::CursorRipple => "settings-gameplay-cursor-ripple",
            Row::CursorSize => "settings-gameplay-cursor-size",
            Row::AutoCursorSize => "settings-gameplay-auto-cursor-size",
            Row::Rules => "settings-gameplay-rules",
            Row::PauseMenuStyle => "settings-gameplay-pause-menu-style",
            Row::SkipButton => "settings-gameplay-skip-button",
            Row::ResultsStyle => "settings-general-results-style",
            Row::ResultsToolbar => "settings-general-results-toolbar",
            Row::MenuStyle => "settings-general-menu-style",
            Row::MenuLinks => "settings-general-menu-links",
            Row::PauseMenuScale => "settings-gameplay-pause-menu-scale",
            Row::HoldToConfirm => "settings-gameplay-hold-to-confirm",
            Row::RestartAnimation => "settings-gameplay-restart-animation",
            Row::SkinPreview => "settings-skin-preview",
            Row::Skin => "settings-gameplay-skin",
            Row::SkinActions => "settings-skin-actions",
            Row::SkinProfile => "settings-skin-profile",
            Row::SkinHotkeysScope => "settings-skin-hotkeys-scope",
            Row::SkinHotkeyToast => "settings-skin-hotkey-toast",
            Row::SkinApplyInPlay => "settings-skin-apply-in-play",
            Row::SkinBuilder => "settings-skin-builder",
            Row::HudLayout => "settings-skin-hud-layout",
            Row::HudMeterScale => "settings-skin-hud-meter-scale",
            Row::HudLayouts => "settings-skin-hud-layouts",
            Row::OpenDataFolder => "settings-general-data-folder",
            Row::SongsFolder => "settings-library-songs-folder",
            Row::FeedbackHome => "settings-feedback-home",
            Row::FeedbackBug => "settings-feedback-bug",
            Row::FeedbackFeature => "settings-feedback-feature",
            Row::DiscordPresence => "settings-feedback-discord",
            Row::FileAssociations => "settings-feedback-file-associations",
            Row::UpdatesCheck => "settings-updates-check",
            Row::UpdatesChannel => "settings-updates-channel",
            Row::UpdatesVersion => "settings-updates-version",
            Row::UpdatesStatus => "settings-updates-status-button",
            Row::OpenLogFile => "settings-general-log-file",
            Row::ResetAll => "settings-general-reset-all",
            Row::UpdatesInstall => "settings-updates-install",
            Row::UpdatesRestart => "settings-updates-restart",
            Row::UpdatesPage => "settings-updates-page",
        }
    }

    /// Whether a change only takes effect after a restart: the video driver does, SDL
    /// reads it once at startup (ADR-0097), and so does the renderer, chosen when the
    /// window is made (ADR-0104), and the startup intro, which only plays then (ADR-0114).
    /// Other rows apply when the screen closes, the
    /// output reopened (ADR-0089), the language as it is picked (ADR-0091); the offset,
    /// mouse buttons and background from the next play (ADR-0048).
    pub fn restart_required(self) -> bool {
        matches!(
            self,
            Row::VideoDriver | Row::Renderer | Row::Intro | Row::IntroVoice
        )
    }
}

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
}

/// The output that is open: the key its offset is saved under and the name to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputDevice {
    /// `<backend>:<id>`; empty before the first output opened.
    pub key: Arc<str>,
    /// The backend's name for the device, if it listed it.
    pub name: Option<Arc<str>>,
}

/// An option of the output device row (#286).
#[derive(Clone, Debug, PartialEq, Eq)]
struct DeviceOption {
    /// The id the stream opens; `None` follows the system default.
    id: Option<String>,
    /// The backend's name for the device; empty for the default.
    name: String,
    /// Whether the backend listed it: a saved device that is not connected stays offered,
    /// so that the file keeps it until the player picks another.
    listed: bool,
}

/// The device row's options: the system default, the `listed` devices, and `saved` if the
/// backend did not list it.
fn device_options(listed: Vec<DeviceInfo>, saved: Option<&str>) -> Vec<DeviceOption> {
    let mut options: Vec<DeviceOption> = std::iter::once(DeviceOption {
        id: None,
        name: String::new(),
        listed: true,
    })
    .chain(listed.into_iter().map(|device| DeviceOption {
        id: Some(device.id),
        name: device.name,
        listed: true,
    }))
    .collect();
    if let Some(saved) = saved
        && !options.iter().any(|o| o.id.as_deref() == Some(saved))
    {
        options.push(DeviceOption {
            id: Some(saved.to_owned()),
            name: saved.to_owned(),
            listed: false,
        });
    }
    options
}

/// The device row's option texts.
fn device_labels(localizer: &Localizer, devices: &[DeviceOption]) -> Vec<String> {
    devices
        .iter()
        .map(|d| match &d.id {
            None => localizer
                .format("settings-option-default", None)
                .into_owned(),
            Some(_) if d.listed => d.name.clone(),
            Some(id) => {
                let mut args = FluentArgs::new();
                args.set("name", id.clone());
                localizer
                    .format("settings-option-unavailable-device", Some(&args))
                    .into_owned()
            }
        })
        .collect()
}

/// The Fluent key of a corner option.
fn corner_key(corner: FpsCorner) -> &'static str {
    match corner {
        FpsCorner::TopLeft => "settings-option-top-left",
        FpsCorner::TopRight => "settings-option-top-right",
        FpsCorner::BottomLeft => "settings-option-bottom-left",
        FpsCorner::BottomRight => "settings-option-bottom-right",
    }
}

/// The Fluent key of a key overlay animation option.
fn skip_button_key(style: SkipButtonStyle) -> &'static str {
    match style {
        SkipButtonStyle::Skin => "settings-option-skip-button-skin",
        SkipButtonStyle::Lazer => "settings-option-skip-button-lazer",
        SkipButtonStyle::Slam => "settings-option-skip-button-slam",
    }
}

fn channel_key(channel: Channel) -> &'static str {
    match channel {
        Channel::Prerelease => "settings-option-channel-prerelease",
        Channel::Stable => "settings-option-channel-stable",
    }
}

fn menu_style_key(style: MenuStyle) -> &'static str {
    match style {
        MenuStyle::Slam => "settings-option-menu-style-slam",
        MenuStyle::Stable => "settings-option-menu-style-stable",
    }
}

fn toolbar_style_key(style: ToolbarStyle) -> &'static str {
    match style {
        ToolbarStyle::Solid => "settings-option-toolbar-style-solid",
        ToolbarStyle::Glass => "settings-option-toolbar-style-glass",
        ToolbarStyle::Floating => "settings-option-toolbar-style-floating",
        ToolbarStyle::Fade => "settings-option-toolbar-style-fade",
    }
}

fn pinned_style_key(style: PinnedStyle) -> &'static str {
    match style {
        PinnedStyle::Icons => "settings-option-pinned-style-icons",
        PinnedStyle::Chips => "settings-option-pinned-style-chips",
        PinnedStyle::Menu => "settings-option-pinned-style-menu",
        PinnedStyle::Slider => "settings-option-pinned-style-slider",
    }
}

fn toolbar_player_key(player: ToolbarPlayer) -> &'static str {
    match player {
        ToolbarPlayer::Button => "settings-option-toolbar-player-button",
        ToolbarPlayer::Pill => "settings-option-toolbar-player-pill",
        ToolbarPlayer::Off => "settings-option-toolbar-player-off",
    }
}

fn screenshot_format_key(format: ScreenshotFormat) -> &'static str {
    match format {
        ScreenshotFormat::Jpeg => "settings-option-screenshot-format-jpeg",
        ScreenshotFormat::Png => "settings-option-screenshot-format-png",
    }
}

fn results_toolbar_key(mode: ResultsToolbar) -> &'static str {
    match mode {
        ResultsToolbar::Auto => "settings-option-results-toolbar-auto",
        ResultsToolbar::Shown => "settings-option-results-toolbar-shown",
        ResultsToolbar::Hidden => "settings-option-results-toolbar-hidden",
    }
}

fn results_style_key(style: ResultsStyle) -> &'static str {
    match style {
        ResultsStyle::Skin => "settings-option-results-style-skin",
        ResultsStyle::Slam => "settings-option-results-style-slam",
    }
}

fn rules_profile_key(profile: RulesProfile) -> &'static str {
    match profile {
        RulesProfile::Lazer => "settings-option-rules-lazer",
        RulesProfile::Stable => "settings-option-rules-stable",
    }
}

fn pause_menu_style_key(style: PauseMenuStyle) -> &'static str {
    match style {
        PauseMenuStyle::Slam => "settings-option-pause-menu-style-slam",
        PauseMenuStyle::Lazer => "settings-option-pause-menu-style-lazer",
        PauseMenuStyle::Stable => "settings-option-pause-menu-style-stable",
    }
}

/// The Fluent key of a break display option.
fn scaling_mode_key(mode: ScalingMode) -> &'static str {
    match mode {
        ScalingMode::Off => "settings-option-scaling-off",
        ScalingMode::Gameplay => "settings-option-scaling-gameplay",
        ScalingMode::Everything => "settings-option-scaling-everything",
    }
}

fn playfield_border_key(border: PlayfieldBorder) -> &'static str {
    match border {
        PlayfieldBorder::None => "settings-option-playfield-border-none",
        PlayfieldBorder::Corners => "settings-option-playfield-border-corners",
        PlayfieldBorder::Full => "settings-option-playfield-border-full",
    }
}

fn break_display_key(display: BreakDisplay) -> &'static str {
    match display {
        BreakDisplay::Section => "settings-option-break-display-section",
        BreakDisplay::Slam => "settings-option-break-display-slam",
    }
}

fn key_animation_key(animation: KeyOverlayAnimation) -> &'static str {
    match animation {
        KeyOverlayAnimation::Stable => "settings-option-key-overlay-animation-stable",
        KeyOverlayAnimation::StableThree => "settings-option-key-overlay-animation-stable-three",
        KeyOverlayAnimation::LazerThree => "settings-option-key-overlay-animation-lazer-three",
        KeyOverlayAnimation::Lazer => "settings-option-key-overlay-animation-lazer",
    }
}

/// The Fluent key of a difficulty info option (ADR-0151).
fn difficulty_info_key(info: DifficultyInfo) -> &'static str {
    match info {
        DifficultyInfo::Stars => "settings-song-select-difficulty-info-stars",
        DifficultyInfo::Pp => "settings-song-select-difficulty-info-pp",
        DifficultyInfo::StarsAndPp => "settings-song-select-difficulty-info-stars-and-pp",
    }
}

/// The Fluent key of a skin keys' scope option (ADR-0201).
fn skin_scope_key(scope: SkinHotkeyScope) -> &'static str {
    match scope {
        SkinHotkeyScope::Everywhere => "settings-option-skin-keys-everywhere",
        SkinHotkeyScope::OutsidePlay => "settings-option-skin-keys-outside-play",
        SkinHotkeyScope::Menus => "settings-option-skin-keys-menus",
    }
}

/// The Fluent key of a new look's timing option (ADR-0202).
fn reskin_timing_key(timing: ReskinTiming) -> &'static str {
    match timing {
        ReskinTiming::Now => "settings-option-reskin-now",
        ReskinTiming::Pause => "settings-option-reskin-pause",
    }
}

/// The Fluent key of a thumbnails option.
fn thumbnails_key(thumbnails: Thumbnails) -> &'static str {
    match thumbnails {
        Thumbnails::Off => "settings-option-thumbnails-off",
        Thumbnails::H64 => "settings-option-thumbnails-64",
        Thumbnails::H128 => "settings-option-thumbnails-128",
        Thumbnails::H256 => "settings-option-thumbnails-256",
    }
}

/// The Fluent key of a thumbnail style option (ADR-0174).
fn thumbnail_style_key(style: ThumbnailStyle) -> &'static str {
    match style {
        ThumbnailStyle::Left => "settings-option-thumbnail-style-left",
        ThumbnailStyle::Full => "settings-option-thumbnail-style-full",
    }
}

/// The Fluent key of a cursor style option (ADR-0124).
fn cursor_style_key(style: CursorStyle) -> &'static str {
    match style {
        CursorStyle::Slam => "settings-option-cursor-slam",
        CursorStyle::Skin => "settings-option-cursor-skin",
        CursorStyle::System => "settings-option-cursor-system",
    }
}

/// The Fluent key of a main menu background option.
fn menu_background_key(background: MenuBackground) -> &'static str {
    match background {
        MenuBackground::Beatmap => "settings-option-menu-background-beatmap",
        MenuBackground::Skin => "settings-option-menu-background-skin",
        MenuBackground::None => "settings-option-menu-background-none",
    }
}

/// The Fluent key of a menu sounds option.
fn menu_sounds_key(sounds: MenuSounds) -> &'static str {
    match sounds {
        MenuSounds::Slam => "settings-option-menu-sounds-slam",
        MenuSounds::Skin => "settings-option-menu-sounds-skin",
        MenuSounds::Off => "settings-option-menu-sounds-off",
    }
}

/// The Fluent key of a hitsound delay option.
fn delay_key(delay: HitsoundDelay) -> &'static str {
    match delay {
        HitsoundDelay::None => "settings-option-hitsound-delay-none",
        HitsoundDelay::Stable => "settings-option-hitsound-delay-stable",
    }
}

/// The Fluent key of an option of what the FPS counter shows (ADR-0138).
fn fps_mode_key(mode: slam_play::FpsMode) -> &'static str {
    match mode {
        slam_play::FpsMode::Fps => "settings-option-fps-mode-fps",
        slam_play::FpsMode::Draw => "settings-option-fps-mode-draw",
        slam_play::FpsMode::Update => "settings-option-fps-mode-update",
        slam_play::FpsMode::Full => "settings-option-fps-mode-full",
    }
}

/// The Fluent key of an option of where the FPS counter shows.
fn screens_key(screens: FpsScreens) -> &'static str {
    match screens {
        FpsScreens::Everywhere => "settings-option-fps-everywhere",
        FpsScreens::Gameplay => "settings-option-fps-gameplay",
        FpsScreens::Menus => "settings-option-fps-menus",
    }
}

/// The Fluent key of a window mode option.
fn mode_key(mode: WindowMode) -> &'static str {
    match mode {
        WindowMode::Windowed => "settings-option-windowed",
        WindowMode::Borderless => "settings-option-borderless",
        WindowMode::Fullscreen => "settings-option-fullscreen",
    }
}

/// The Fluent key of a video driver option.
fn video_driver_key(driver: VideoDriver) -> &'static str {
    match driver {
        VideoDriver::Auto => "settings-option-auto",
        VideoDriver::Wayland => "settings-option-wayland",
        VideoDriver::X11 => "settings-option-x11",
    }
}

/// The Fluent key of a renderer option.
fn renderer_key(renderer: RendererChoice) -> &'static str {
    match renderer {
        RendererChoice::OpenGl => "settings-option-opengl",
        RendererChoice::D3d11 => "settings-option-direct3d11",
    }
}

/// `presets` with `current` in its place if it is not one of them.
fn with_current<T: PartialOrd + Copy>(presets: &[T], current: T) -> Vec<T> {
    let mut list = presets.to_vec();
    if !list.contains(&current) {
        let at = list.iter().position(|p| *p > current).unwrap_or(list.len());
        list.insert(at, current);
    }
    list
}

/// `value` with at most one decimal and the language's separator.
fn one_decimal(localizer: &Localizer, value: f64) -> String {
    let text = format!("{value:.1}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let separator = localizer.format("number-decimal-separator", None);
    text.replace('.', &separator)
}

/// The latency line under the buffer size (ADR-0210): the time `frames` frames take at
/// `rate` hertz, "≈1.3 ms of output latency at 48 kHz". A rate of 0 (the output is not
/// open yet) is assumed to be 48 kHz, and not named.
pub fn latency_text(localizer: &Localizer, frames: u32, rate: u32) -> String {
    let known = rate > 0;
    let hertz = if known { rate } else { 48_000 };
    let ms = f64::from(frames) * 1000.0 / f64::from(hertz);
    let mut args = FluentArgs::new();
    args.set("ms", one_decimal(localizer, ms));
    if !known {
        return localizer
            .format("settings-audio-latency-unknown", Some(&args))
            .into_owned();
    }
    args.set("rate", one_decimal(localizer, f64::from(hertz) / 1000.0));
    localizer
        .format("settings-audio-latency", Some(&args))
        .into_owned()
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
            displays: Box::default(),
            title_bar: 0,
            defaults: Box::default(),
            short_hints: Vec::new(),
            grows: Vec::new(),
            option_grows: Vec::new(),
            output_device: OutputDevice::default(),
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
        match self.kind(row, &self.defaults) {
            RowKind::Toggle { value } => Some(RowValue::Toggle(value)),
            RowKind::Slider { value, .. } | RowKind::Rate { value, .. } => {
                Some(RowValue::Slider(value))
            }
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

    /// The rows with the output devices the backend lists, `saved` being the chosen one
    /// (#286, ADR-0089): the same options as the dropdown made for the list.
    pub fn set_devices(&mut self, devices: Vec<DeviceInfo>, saved: Option<&str>) {
        self.devices = device_options(devices, saved);
    }

    /// The device row's option count and the option `settings` choose.
    pub fn device_choice(&self, settings: &Settings) -> (usize, usize) {
        let selected = self
            .devices
            .iter()
            .position(|d| d.id == settings.audio.device)
            .unwrap_or(0);
        (self.devices.len(), selected)
    }

    /// The number of the display lists shown (ADR-0072).
    pub fn display_generation(&self) -> u64 {
        self.displays.generation
    }

    /// Exchanges the display lists with `displays`, for a new display list (ADR-0072).
    pub fn swap_displays(&mut self, displays: &mut Box<DisplayLists>) {
        std::mem::swap(&mut self.displays, displays);
    }

    /// The display shown for `settings` and its resolutions; `None` before the first list.
    /// Keeps the window's title bar height for fitting windowed sizes (ADR-0073).
    pub fn set_title_bar(&mut self, top: i32) {
        self.title_bar = top;
    }

    fn shown_display(&self, settings: &Settings) -> Option<(usize, &crate::displays::SizeLists)> {
        let shown = self.displays.shown(settings.window.display)?;
        Some((shown, &self.displays.displays[shown]))
    }

    /// The option count and choice of the display and resolution rows for `settings`.
    pub(super) fn display_choice(&self, row: Row, settings: &Settings) -> (usize, usize) {
        let window = &settings.window;
        let Some((shown, sizes)) = self.shown_display(settings) else {
            return (0, 0);
        };
        match row {
            Row::Display => (self.displays.displays.len(), shown),
            // A size no mode has shows as the default one, and stays saved until the player
            // picks another.
            Row::FullscreenSize => (
                sizes.fullscreen.len(),
                sizes
                    .fullscreen
                    .iter()
                    .position(|s| *s == window.fullscreen_size)
                    .unwrap_or(0),
            ),
            Row::WindowedSize => (
                sizes.windowed.len(),
                sizes
                    .windowed
                    .iter()
                    .position(|s| *s == window.windowed_size)
                    .unwrap_or(0),
            ),
            _ => (0, 0),
        }
    }

    /// The skin row's option count and the option `settings` choose. A saved skin that is
    /// no longer there shows as the default one, and stays saved until the player picks
    /// another.
    pub fn skin_choice(&self, settings: &Settings) -> (usize, usize) {
        let selected = settings
            .skin
            .name
            .as_ref()
            .and_then(|name| self.skins.iter().position(|n| n == name))
            .map_or(0, |i| i + 1);
        (self.skins.len() + 1, selected)
    }

    /// The profile row's option count and the option `settings` choose. A saved profile
    /// that is no longer there shows as none, and stays saved until the player picks
    /// another.
    pub fn profile_choice(&self, settings: &Settings) -> (usize, usize) {
        let selected = settings
            .skin
            .profile
            .as_ref()
            .and_then(|name| self.profiles.iter().position(|n| n == name))
            .map_or(0, |i| i + 1);
        (self.profiles.len() + 1, selected)
    }

    /// The layout row's option count and the option `settings` choose. An id that is not
    /// listed plays as the stable layout, so that is what shows.
    pub fn layout_choice(&self, settings: &Settings) -> (usize, usize) {
        let id = settings.hud.layout.as_str();
        let selected = Builtin::ALL
            .iter()
            .position(|b| b.id() == id)
            .or_else(|| {
                self.layouts
                    .iter()
                    .position(|(own, _)| own == id)
                    .map(|i| i + Builtin::ALL.len())
            })
            .unwrap_or(0);
        (Builtin::ALL.len() + self.layouts.len(), selected)
    }

    /// The id of option `i` of the layout row.
    fn layout_id(&self, i: usize) -> Option<String> {
        match Builtin::ALL.get(i) {
            Some(b) => Some(b.id().to_owned()),
            None => self
                .layouts
                .get(i - Builtin::ALL.len())
                .map(|(id, _)| id.clone()),
        }
    }

    /// The player's own layouts the layout row lists after the built-ins.
    pub fn layouts(&self) -> &[(String, String)] {
        &self.layouts
    }

    /// Takes a new list of the player's own layouts (ADR-0195).
    pub fn set_layouts(&mut self, layouts: Vec<(String, String)>) {
        self.layouts = layouts;
    }

    /// The profile names the profile row lists after "none".
    pub fn profiles(&self) -> &[String] {
        &self.profiles
    }

    /// Takes a new list of profile names (ADR-0193).
    pub fn set_profiles(&mut self, profiles: Vec<String>) {
        self.profiles = profiles;
    }

    /// The skin folder names the skin row lists after the default skin.
    pub fn skins(&self) -> &[String] {
        &self.skins
    }

    /// Exchanges the skin folder names with `skins`, for a new songs folder (ADR-0064).
    pub fn swap_skins(&mut self, skins: &mut Vec<String>) {
        std::mem::swap(&mut self.skins, skins);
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
            | RowKind::Rate { .. }
            | RowKind::Dropdown { options: 1.., .. }
            | RowKind::Segmented { .. }
            | RowKind::SegmentedBare { .. } => slam_ui::settings_screen::widget_of(kind),
            _ => RowWidget::Nav,
        };
        Some(widget)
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

    /// The kind of `row`: a choice of two to four options whose lists never change is shown
    /// as a segmented control (ADR-0210), any other as a dropdown.
    fn kind(&self, row: Row, s: &Settings) -> RowKind {
        match self.base_kind(row, s) {
            RowKind::Dropdown { options, selected }
                if row.segmented() && (2..=MAX_SEGMENTS).contains(&options) =>
            {
                RowKind::Segmented { options, selected }
            }
            kind => kind,
        }
    }

    fn base_kind(&self, row: Row, s: &Settings) -> RowKind {
        let percent = |value: f64| RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: (value * 100.0).round(),
        };
        let choice = |len: usize, at: Option<usize>| RowKind::Dropdown {
            options: len,
            selected: at.unwrap_or(0),
        };
        if let Some(slot) = row.key_slot() {
            return RowKind::Bind {
                value: keybinds::key_value(s.key(slot)),
                // The second plate of an action's line.
                alt: matches!(row, Row::LeftKey2 | Row::RightKey2 | Row::SmokeKey2),
            };
        }
        match row {
            // Dangerous: a hold confirms them (ADR-0210).
            Row::ResetKeys | Row::ResetAll | Row::ToolbarResetLayout | Row::MenuSoundsReset => {
                RowKind::Hold
            }
            Row::KeyBindings => RowKind::Nav,
            Row::ConfigureTablet => RowKind::NavTo {
                page: slam_ui::settings_screen::TABLET_SECTION,
            },
            Row::Design => RowKind::NavTo {
                page: slam_ui::settings_screen::DESIGN_SECTION,
            },
            Row::Sounds => RowKind::NavTo {
                page: slam_ui::settings_screen::SOUNDS_SECTION,
            },
            Row::FeedbackHome | Row::FeedbackBug | Row::FeedbackFeature => RowKind::Tile,
            // The main action of the updates group.
            Row::UpdatesStatus | Row::UpdatesInstall | Row::UpdatesRestart => RowKind::Primary,
            Row::OpenDataFolder
            | Row::OpenLogFile
            | Row::SongsFolder
            | Row::UpdatesPage
            | Row::SkinBuilder
            | Row::HudLayouts => RowKind::Button,
            Row::UpdatesCheck => RowKind::Toggle {
                value: s.updates.check,
            },
            Row::UpdatesChannel => choice(
                Channel::ALL.len(),
                Channel::ALL.iter().position(|c| *c == s.updates.channel),
            ),
            Row::NotFullscreenNote
            | Row::BufferLatency
            | Row::OffsetDevice
            | Row::ToolbarEditorHelp => RowKind::Note,
            Row::SkinPreview | Row::ToolbarEditor => RowKind::Strip,
            Row::SkinActions => RowKind::SkinActions,
            Row::UpdatesVersion => RowKind::Status {
                tones: &super::updates::BADGE_TONES,
                selected: 0,
            },
            Row::DiscordPresence => RowKind::Toggle {
                value: s.general.discord_presence,
            },
            Row::FileAssociations => RowKind::Toggle {
                value: s.general.file_associations,
            },
            Row::MasterVolume => percent(s.audio.master_volume),
            Row::MusicVolume => percent(s.audio.music_volume),
            Row::MenuMusic => RowKind::Toggle {
                value: s.audio.menu_music,
            },
            Row::MenuMusicVolume => percent(s.audio.menu_music_volume),
            Row::HitsoundVolume => percent(s.audio.hitsound_volume),
            Row::EffectsVolume => percent(s.audio.effects_volume),
            Row::Dim => percent(s.gameplay.dim),
            Row::Gamma => RowKind::Slider {
                min: *s.gameplay.gamma_range().start(),
                max: *s.gameplay.gamma_range().end(),
                step: 0.05,
                value: round_to(s.gameplay.gamma, 2),
            },
            Row::SongSelectDim => percent(s.song_select.background_dim),
            Row::SongSelectSetHeight => RowKind::Slider {
                min: 48.0,
                max: 120.0,
                step: 1.0,
                value: f64::from(s.song_select.set_height).round(),
            },
            Row::SongSelectDifficultyHeight => RowKind::Slider {
                min: 30.0,
                max: 90.0,
                step: 1.0,
                value: f64::from(s.song_select.difficulty_height).round(),
            },
            Row::SongSelectCurve => RowKind::Slider {
                min: 0.0,
                max: 2.0,
                step: 0.1,
                value: round_to(f64::from(s.song_select.curve), 1),
            },
            Row::SongSelectInfoWidth => RowKind::Slider {
                min: 0.5,
                max: 1.5,
                step: 0.05,
                value: round_to(f64::from(s.song_select.info_width), 2),
            },
            Row::SongSelectInfoHeight => RowKind::Slider {
                min: 0.5,
                max: 1.5,
                step: 0.05,
                value: round_to(f64::from(s.song_select.info_height), 2),
            },
            Row::SongSelectInfoAutoWidth => RowKind::Toggle {
                value: s.song_select.info_auto_width,
            },
            Row::SongSelectSelectedPattern => RowKind::Toggle {
                value: s.song_select.selected_pattern,
            },
            Row::PositionalHitsoundsLevel => percent(f64::from(s.audio.positional_hitsounds_level)),
            Row::MenuCursorSize => RowKind::Slider {
                min: MENU_CURSOR_SIZE_RANGE.0,
                max: MENU_CURSOR_SIZE_RANGE.1,
                step: 0.05,
                value: round_to(s.general.menu_cursor_size, 2),
            },
            Row::CursorSize => RowKind::Slider {
                min: CURSOR_SIZE_RANGE.0,
                max: CURSOR_SIZE_RANGE.1,
                step: 0.01,
                value: round_to(s.gameplay.cursor_size, 2),
            },
            Row::HudMeterScale => RowKind::Slider {
                min: METER_SCALE_PERCENT.0,
                max: METER_SCALE_PERCENT.1,
                step: UI_SCALE_STEP_PERCENT,
                value: (f64::from(s.hud.stable_meter_scale) * 100.0).round(),
            },
            Row::MenuScale | Row::GameScale | Row::PauseMenuScale => {
                let scale = match row {
                    Row::MenuScale => s.general.menu_scale,
                    Row::GameScale => s.general.game_scale,
                    _ => s.gameplay.pause_menu_scale,
                };
                RowKind::Slider {
                    min: f64::from(UI_SCALE_RANGE.0) * 100.0,
                    max: f64::from(UI_SCALE_RANGE.1) * 100.0,
                    step: UI_SCALE_STEP_PERCENT,
                    value: (f64::from(scale) * 100.0).round(),
                }
            }
            Row::ScreenshotFormat => choice(
                ScreenshotFormat::ALL.len(),
                ScreenshotFormat::ALL
                    .iter()
                    .position(|f| *f == s.general.screenshot_format),
            ),
            Row::ScreenshotQuality => RowKind::Slider {
                min: 1.0,
                max: 100.0,
                step: 1.0,
                value: f64::from(s.general.screenshot_quality),
            },
            Row::ColourScheme => choice(
                ColourScheme::ALL.len(),
                ColourScheme::ALL
                    .iter()
                    .position(|c| *c == s.general.colour_scheme),
            ),
            Row::VolumeOverlay => choice(
                OverlayStyle::ALL.len(),
                OverlayStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.volume_overlay),
            ),
            Row::Animations => choice(
                Animations::ALL.len(),
                Animations::ALL
                    .iter()
                    .position(|a| *a == s.general.animations),
            ),
            Row::AnimationSpeed => percent_slider_between(s.general.animation_speed, 50.0),
            Row::ShowHotkeyHints => RowKind::Toggle {
                value: s.general.show_hotkey_hints,
            },
            Row::SongSelectDifficultyInfo => choice(
                DifficultyInfo::ALL.len(),
                DifficultyInfo::ALL
                    .iter()
                    .position(|i| *i == s.song_select.difficulty_info),
            ),
            Row::SongSelectModHotkeys => choice(
                ModHotkeyStyle::ALL.len(),
                ModHotkeyStyle::ALL
                    .iter()
                    .position(|h| *h == s.song_select.mod_hotkeys),
            ),
            Row::SongSelectThumbnails => choice(
                Thumbnails::ALL.len(),
                Thumbnails::ALL
                    .iter()
                    .position(|t| *t == s.song_select.thumbnails),
            ),
            Row::SongSelectThumbnailStyle => choice(
                ThumbnailStyle::ALL.len(),
                ThumbnailStyle::ALL
                    .iter()
                    .position(|t| *t == s.song_select.thumbnail_style),
            ),
            Row::MenuBackground => choice(
                MenuBackground::ALL.len(),
                MenuBackground::ALL
                    .iter()
                    .position(|b| *b == s.general.menu_background),
            ),
            Row::MenuCursor => choice(
                CursorStyle::ALL.len(),
                CursorStyle::ALL
                    .iter()
                    .position(|c| *c == s.general.menu_cursor),
            ),
            Row::CursorStyle => choice(
                CursorStyle::ALL.len(),
                CursorStyle::ALL
                    .iter()
                    .position(|c| *c == s.gameplay.cursor_style),
            ),
            Row::MenuSounds => RowKind::Segmented {
                options: MenuSounds::ALL.len(),
                selected: MenuSounds::ALL
                    .iter()
                    .position(|m| *m == s.audio.menu_sounds)
                    .unwrap_or(0),
            },
            Row::MenuSoundsVolume => percent(s.audio.menu_sounds_volume),
            Row::Language => choice(
                BUILTIN_LANGUAGES.len(),
                BUILTIN_LANGUAGES.iter().position(|l| {
                    l.langid == s.general.language.as_deref().unwrap_or(FALLBACK_LANGUAGE)
                }),
            ),
            Row::Intro => RowKind::Toggle {
                value: s.general.intro,
            },
            Row::IntroVoice => RowKind::Toggle {
                value: s.general.intro_voice,
            },
            Row::Effects => RowKind::Toggle {
                value: s.general.effects,
            },
            Row::ParallaxEnabled => RowKind::Toggle {
                value: s.general.parallax_enabled,
            },
            Row::Parallax => percent_slider(s.general.parallax),
            Row::Blur => RowKind::Toggle {
                value: s.general.blur,
            },
            Row::BlurStrength => percent_slider(s.general.blur_strength),
            Row::Shadows => RowKind::Toggle {
                value: s.general.shadows,
            },
            Row::ShadowStrength => percent_slider(s.general.shadow_strength),
            Row::MenuCursorRotate => RowKind::Toggle {
                value: s.general.cursor_rotate,
            },
            Row::MenuCursorSpin => RowKind::Toggle {
                value: s.general.cursor_spin,
            },
            Row::MenuCursorTrail => RowKind::Toggle {
                value: s.general.cursor_trail,
            },
            Row::MenuCursorRipple => RowKind::Toggle {
                value: s.general.cursor_ripple,
            },
            Row::HitsoundDelay => choice(
                HitsoundDelay::ALL.len(),
                HitsoundDelay::ALL
                    .iter()
                    .position(|d| *d == s.audio.hitsound_delay),
            ),
            Row::SkipButton => choice(
                SkipButtonStyle::ALL.len(),
                SkipButtonStyle::ALL
                    .iter()
                    .position(|p| *p == s.gameplay.skip_button),
            ),
            Row::MenuLinks => RowKind::Toggle {
                value: s.general.menu_links,
            },
            Row::MenuStyle => choice(
                MenuStyle::ALL.len(),
                MenuStyle::ALL
                    .iter()
                    .position(|p| *p == s.general.menu_style),
            ),
            Row::ToolbarStyle => choice(
                ToolbarStyle::ALL.len(),
                ToolbarStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.toolbar_style),
            ),
            Row::ToolbarVisibility => choice(
                ToolbarVisibility::ALL.len(),
                ToolbarVisibility::ALL
                    .iter()
                    .position(|mode| *mode == s.general.toolbar_visibility),
            ),
            Row::PinnedStyle => choice(
                PinnedStyle::ALL.len(),
                PinnedStyle::ALL
                    .iter()
                    .position(|style| *style == s.general.pinned_style),
            ),
            Row::ToolbarPlayer => choice(
                ToolbarPlayer::ALL.len(),
                ToolbarPlayer::ALL
                    .iter()
                    .position(|player| *player == s.general.toolbar_player),
            ),
            Row::ToolbarTransparency => normalized_percent_slider(s.general.toolbar_transparency),
            Row::ToolbarBlur => normalized_percent_slider(s.general.toolbar_blur),
            Row::ToolbarHeight => pixel_slider(28.0, 80.0, s.general.toolbar_height),
            Row::ToolbarIconSize => RowKind::Slider {
                min: 25.0,
                max: 85.0,
                step: 1.0,
                value: (s.general.toolbar_icon_size * 100.0).round(),
            },
            Row::ToolbarGridSnap => RowKind::Toggle {
                value: s.general.toolbar_grid_snap,
            },
            Row::ToolbarGridSize => pixel_slider(4.0, 64.0, s.general.toolbar_grid_size),
            Row::ToolbarPlayerScale => {
                toolbar_size_slider(s.general.toolbar_player_scale, 75.0, 150.0)
            }
            Row::ToolbarChipWidth => toolbar_size_slider(s.general.toolbar_chip_width, 60.0, 200.0),
            Row::ToolbarPopupWidth => {
                toolbar_size_slider(s.general.toolbar_popup_width, 70.0, 160.0)
            }
            Row::ToolbarPopupHeight => {
                toolbar_size_slider(s.general.toolbar_popup_height, 75.0, 150.0)
            }
            Row::ToolbarMarginTop => pixel_slider(0.0, 96.0, s.general.toolbar_margin_top),
            Row::ToolbarMarginRight => pixel_slider(0.0, 96.0, s.general.toolbar_margin_right),
            Row::ToolbarMarginBottom => pixel_slider(0.0, 96.0, s.general.toolbar_margin_bottom),
            Row::ToolbarMarginLeft => pixel_slider(0.0, 96.0, s.general.toolbar_margin_left),
            Row::ToolbarShadowStrength => percent_slider(s.general.toolbar_shadow_strength),
            Row::ToolbarFadeLength => RowKind::Slider {
                min: 0.0,
                max: 400.0,
                step: 5.0,
                value: (s.general.toolbar_fade_length * 100.0).round(),
            },
            Row::ResultsStyle => choice(
                ResultsStyle::ALL.len(),
                ResultsStyle::ALL
                    .iter()
                    .position(|p| *p == s.general.results_style),
            ),
            Row::ResultsToolbar => choice(
                ResultsToolbar::ALL.len(),
                ResultsToolbar::ALL
                    .iter()
                    .position(|p| *p == s.general.results_toolbar),
            ),
            Row::Rules => choice(
                RulesProfile::ALL.len(),
                RulesProfile::ALL
                    .iter()
                    .position(|p| *p == s.gameplay.rules),
            ),
            Row::PauseMenuStyle => choice(
                PauseMenuStyle::ALL.len(),
                PauseMenuStyle::ALL
                    .iter()
                    .position(|p| *p == s.gameplay.pause_menu_style),
            ),
            Row::KeyOverlayAnimation => choice(
                KeyOverlayAnimation::ALL.len(),
                KeyOverlayAnimation::ALL
                    .iter()
                    .position(|a| *a == s.gameplay.key_overlay_animation),
            ),
            Row::Backend => choice(
                self.backends.len(),
                self.backends.iter().position(|b| *b == s.audio.backend),
            ),
            Row::Device => choice(
                self.devices.len(),
                self.devices.iter().position(|d| d.id == s.audio.device),
            ),
            Row::BufferFrames => choice(
                self.buffers.len(),
                self.buffers
                    .iter()
                    .position(|b| *b == s.audio.buffer_frames),
            ),
            Row::HoldToConfirm => RowKind::Slider {
                min: *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.start(),
                max: *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.end(),
                step: crate::settings::model::Gameplay::HOLD_TO_CONFIRM_STEP,
                value: s.gameplay.hold_to_confirm_ms,
            },
            Row::GlobalOffset => RowKind::Slider {
                min: *Timing::OFFSET_RANGE.start(),
                max: *Timing::OFFSET_RANGE.end(),
                step: 1.0,
                value: self.shown_offset(s),
            },
            Row::OffsetPerDevice => RowKind::Toggle {
                value: s.timing.offset_per_device,
            },
            Row::MouseButtons => RowKind::Toggle {
                value: s.gameplay.mouse_buttons,
            },
            Row::HighPrecisionMouse => RowKind::Toggle {
                value: s.input.high_precision_mouse,
            },
            Row::MouseSideButtons => RowKind::Toggle {
                value: s.input.mouse_side_buttons,
            },
            Row::ScalingMode => choice(
                ScalingMode::ALL.len(),
                ScalingMode::ALL.iter().position(|m| *m == s.scaling.mode),
            ),
            Row::ScalingWidth => share_slider(s.scaling.width, 20.0),
            Row::ScalingHeight => share_slider(s.scaling.height, 20.0),
            Row::ScalingX => share_slider(s.scaling.x, 0.0),
            Row::ScalingY => share_slider(s.scaling.y, 0.0),
            Row::ScalingDim => share_slider(s.scaling.dim, 0.0),
            Row::ScalingBackground => RowKind::Toggle {
                value: s.scaling.background,
            },
            Row::MinimiseOnFocusLoss => RowKind::Toggle {
                value: s.window.minimise_on_focus_loss,
            },
            Row::Sensitivity => RowKind::Slider {
                min: *InputSettings::SENSITIVITY_RANGE.start(),
                max: *InputSettings::SENSITIVITY_RANGE.end(),
                step: InputSettings::SENSITIVITY_STEP,
                value: InputSettings::clean_sensitivity(s.input.sensitivity),
            },
            Row::UpdateHz => RowKind::Rate {
                scale: UPDATE_SCALE,
                value: s.frame.update_hz,
            },
            Row::DrawHz => RowKind::Rate {
                scale: DRAW_SCALE,
                value: rate_value(s.frame.draw),
            },
            Row::MenuDrawHz => RowKind::Rate {
                scale: DRAW_SCALE,
                value: rate_value(s.frame.menu_draw),
            },
            Row::ShowFps => RowKind::Toggle {
                value: s.frame.show_fps,
            },
            Row::FpsCorner => choice(
                FpsCorner::ALL.len(),
                FpsCorner::ALL.iter().position(|c| *c == s.frame.fps_corner),
            ),
            Row::FpsScreens => choice(
                FpsScreens::ALL.len(),
                FpsScreens::ALL
                    .iter()
                    .position(|w| *w == s.frame.fps_screens),
            ),
            Row::FpsMode => choice(
                slam_play::FpsMode::ALL.len(),
                slam_play::FpsMode::ALL
                    .iter()
                    .position(|m| *m == s.frame.fps_mode),
            ),
            Row::BeatmapSkins => RowKind::Toggle {
                value: s.gameplay.beatmap_skins,
            },
            Row::BeatmapSkinOverProfile => RowKind::Toggle {
                value: s.gameplay.beatmap_skin_over_profile,
            },
            Row::PlayerLoader => RowKind::Toggle {
                value: s.gameplay.player_loader,
            },
            Row::ExtendedGamma => RowKind::Toggle {
                value: s.gameplay.extended_gamma,
            },
            Row::BeatmapColours => RowKind::Toggle {
                value: s.gameplay.beatmap_colours,
            },
            Row::BeatmapHitsounds => RowKind::Toggle {
                value: s.gameplay.beatmap_hitsounds,
            },
            Row::AlwaysPlayFirstComboBreak => RowKind::Toggle {
                value: s.gameplay.always_play_first_combo_break,
            },
            Row::WarningArrows => RowKind::Toggle {
                value: s.gameplay.warning_arrows,
            },
            Row::PlayfieldBorder => choice(
                PlayfieldBorder::ALL.len(),
                PlayfieldBorder::ALL
                    .iter()
                    .position(|b| *b == s.gameplay.playfield_border),
            ),
            Row::SkipBreaks => RowKind::Toggle {
                value: s.gameplay.skip_breaks,
            },
            Row::Practice => RowKind::Toggle {
                value: s.gameplay.practice,
            },
            Row::Countdown => RowKind::Toggle {
                value: s.gameplay.countdown,
            },
            Row::ServiceSounds => RowKind::Toggle {
                value: s.gameplay.service_sounds,
            },
            Row::BreakDisplay => choice(
                BreakDisplay::ALL.len(),
                BreakDisplay::ALL
                    .iter()
                    .position(|d| *d == s.gameplay.break_display),
            ),
            Row::DisableWinKey => RowKind::Toggle {
                value: s.gameplay.disable_win_key,
            },
            Row::SnakingIn => RowKind::Toggle {
                value: s.gameplay.snaking_in,
            },
            Row::SnakingOut => RowKind::Toggle {
                value: s.gameplay.snaking_out,
            },
            Row::HitLighting => RowKind::Toggle {
                value: s.gameplay.hit_lighting,
            },
            Row::ComboBursts => RowKind::Toggle {
                value: s.gameplay.combo_bursts,
            },
            Row::KeyOverlay => RowKind::Toggle {
                value: s.gameplay.key_overlay,
            },
            Row::HudAnimations => RowKind::Toggle {
                value: s.gameplay.hud_animations,
            },
            Row::RestartAnimation => RowKind::Toggle {
                value: s.gameplay.restart_animation,
            },
            Row::CursorTrail => RowKind::Toggle {
                value: s.gameplay.cursor_trail,
            },
            Row::CursorRipple => RowKind::Toggle {
                value: s.gameplay.cursor_ripple,
            },
            Row::AutoCursorSize => RowKind::Toggle {
                value: s.gameplay.auto_cursor_size,
            },
            Row::Skin => {
                let (options, selected) = self.skin_choice(s);
                choice(options, Some(selected))
            }
            Row::SkinProfile => {
                let (options, selected) = self.profile_choice(s);
                choice(options, Some(selected))
            }
            Row::SkinHotkeysScope => choice(
                SkinHotkeyScope::ALL.len(),
                SkinHotkeyScope::ALL
                    .iter()
                    .position(|scope| *scope == s.skin.hotkeys_scope),
            ),
            Row::SkinHotkeyToast => RowKind::Toggle {
                value: s.skin.hotkey_toast,
            },
            Row::SkinApplyInPlay => choice(
                ReskinTiming::ALL.len(),
                ReskinTiming::ALL
                    .iter()
                    .position(|timing| *timing == s.skin.apply_in_play),
            ),
            Row::HudLayout => {
                let (options, selected) = self.layout_choice(s);
                choice(options, Some(selected))
            }
            Row::ScreenMode => choice(
                WindowMode::ALL.len(),
                WindowMode::ALL.iter().position(|m| *m == s.window.mode),
            ),
            Row::VideoDriver => choice(
                VideoDriver::ALL.len(),
                VideoDriver::ALL
                    .iter()
                    .position(|d| *d == s.window.video_driver),
            ),
            Row::Renderer => choice(
                RendererChoice::ALL.len(),
                RendererChoice::ALL
                    .iter()
                    .position(|r| *r == s.window.renderer),
            ),
            Row::Display | Row::FullscreenSize | Row::WindowedSize => {
                let (options, selected) = self.display_choice(row, s);
                choice(options, Some(selected))
            }
            // Handled above.
            Row::LeftKey1
            | Row::LeftKey2
            | Row::RightKey1
            | Row::RightKey2
            | Row::SmokeKey1
            | Row::SmokeKey2
            | Row::ToggleFpsKey
            | Row::ToggleSettingsKey
            | Row::VolumeUpKey
            | Row::VolumeDownKey
            | Row::VolumePreviousKey
            | Row::VolumeNextKey
            | Row::ToggleMuteKey
            | Row::PreviousSkinKey
            | Row::NextSkinKey
            | Row::RandomSkinKey
            | Row::ScreenshotKey
            | Row::ToggleLeaderboardKey
            | Row::PracticeKey => RowKind::Button,
        }
    }

    /// Writes the new `value` of screen row `row` into `settings`. A row or value of the
    /// wrong kind changes nothing.
    pub fn apply(&self, settings: &mut Settings, row: usize, value: RowValue) {
        let Some(row) = Row::ALL.get(row) else {
            return;
        };
        let percent = |v: f64| round_to(v / 100.0, 2);
        match (row, value) {
            (Row::MasterVolume, RowValue::Slider(v)) => settings.audio.master_volume = percent(v),
            (Row::MusicVolume, RowValue::Slider(v)) => settings.audio.music_volume = percent(v),
            (Row::MenuMusic, RowValue::Toggle(v)) => settings.audio.menu_music = v,
            (Row::MenuMusicVolume, RowValue::Slider(v)) => {
                settings.audio.menu_music_volume = percent(v);
            }
            (Row::HitsoundVolume, RowValue::Slider(v)) => {
                settings.audio.hitsound_volume = percent(v);
            }
            (Row::EffectsVolume, RowValue::Slider(v)) => {
                settings.audio.effects_volume = percent(v);
            }
            (Row::Dim, RowValue::Slider(v)) => settings.gameplay.dim = percent(v),
            (Row::Gamma, RowValue::Slider(v)) => {
                let range = settings.gameplay.gamma_range();
                settings.gameplay.gamma = round_to(v, 2).clamp(*range.start(), *range.end());
            }
            (Row::ExtendedGamma, RowValue::Toggle(v)) => settings.gameplay.set_extended_gamma(v),
            (Row::SongSelectDim, RowValue::Slider(v)) => {
                settings.song_select.background_dim = percent(v);
            }
            (Row::SongSelectSetHeight, RowValue::Slider(v)) => {
                settings.song_select.set_height = v.round().clamp(48.0, 120.0) as f32;
            }
            (Row::SongSelectDifficultyHeight, RowValue::Slider(v)) => {
                settings.song_select.difficulty_height = v.round().clamp(30.0, 90.0) as f32;
            }
            (Row::SongSelectCurve, RowValue::Slider(v)) => {
                settings.song_select.curve = (v.clamp(0.0, 2.0) * 10.0).round() as f32 / 10.0;
            }
            (Row::SongSelectInfoWidth, RowValue::Slider(v)) => {
                settings.song_select.info_width = (v.clamp(0.5, 1.5) * 20.0).round() as f32 / 20.0;
            }
            (Row::SongSelectInfoHeight, RowValue::Slider(v)) => {
                settings.song_select.info_height = (v.clamp(0.5, 1.5) * 20.0).round() as f32 / 20.0;
            }
            (Row::SongSelectInfoAutoWidth, RowValue::Toggle(v)) => {
                settings.song_select.info_auto_width = v;
            }
            (Row::SongSelectSelectedPattern, RowValue::Toggle(v)) => {
                settings.song_select.selected_pattern = v;
            }
            (Row::PositionalHitsoundsLevel, RowValue::Slider(v)) => {
                settings.audio.positional_hitsounds_level = percent(v).clamp(0.0, 1.0) as f32;
            }
            (Row::MenuCursorSize, RowValue::Slider(v)) => {
                settings.general.menu_cursor_size =
                    round_to(v, 2).clamp(MENU_CURSOR_SIZE_RANGE.0, MENU_CURSOR_SIZE_RANGE.1);
            }
            (Row::CursorSize, RowValue::Slider(v)) => {
                settings.gameplay.cursor_size =
                    round_to(v, 2).clamp(CURSOR_SIZE_RANGE.0, CURSOR_SIZE_RANGE.1);
            }
            (Row::HoldToConfirm, RowValue::Slider(v)) => {
                settings.gameplay.hold_to_confirm_ms = v.round().clamp(
                    *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.start(),
                    *crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE.end(),
                );
            }
            (Row::GlobalOffset, RowValue::Slider(v)) => {
                let ms = v.round();
                match self.own_offset_key(settings) {
                    // The first edit makes the device's entry (ADR-0231).
                    Some(key) => {
                        settings.timing.device_offsets.insert(key.to_owned(), ms);
                    }
                    None => settings.timing.global_offset_ms = ms,
                }
            }
            (Row::OffsetPerDevice, RowValue::Toggle(v)) => settings.timing.offset_per_device = v,
            (Row::MouseButtons, RowValue::Toggle(v)) => settings.gameplay.mouse_buttons = v,
            (Row::HighPrecisionMouse, RowValue::Toggle(v)) => {
                settings.input.high_precision_mouse = v;
            }
            (Row::MouseSideButtons, RowValue::Toggle(v)) => {
                settings.input.mouse_side_buttons = v;
            }
            (Row::Sensitivity, RowValue::Slider(v)) => {
                settings.input.sensitivity = InputSettings::clean_sensitivity(v);
            }
            (Row::ScalingMode, RowValue::Choice(i)) => {
                if let Some(mode) = ScalingMode::ALL.get(i) {
                    settings.scaling.mode = *mode;
                }
            }
            (Row::ScalingWidth, RowValue::Slider(v)) => settings.scaling.width = share(v, 0.2),
            (Row::ScalingHeight, RowValue::Slider(v)) => settings.scaling.height = share(v, 0.2),
            (Row::ScalingX, RowValue::Slider(v)) => settings.scaling.x = share(v, 0.0),
            (Row::ScalingY, RowValue::Slider(v)) => settings.scaling.y = share(v, 0.0),
            (Row::ScalingDim, RowValue::Slider(v)) => settings.scaling.dim = share(v, 0.0),
            (Row::ScalingBackground, RowValue::Toggle(v)) => settings.scaling.background = v,
            (Row::MinimiseOnFocusLoss, RowValue::Toggle(v)) => {
                settings.window.minimise_on_focus_loss = v;
            }
            (Row::ShowFps, RowValue::Toggle(v)) => settings.frame.show_fps = v,
            (Row::BeatmapSkins, RowValue::Toggle(v)) => settings.gameplay.beatmap_skins = v,
            (Row::BeatmapSkinOverProfile, RowValue::Toggle(v)) => {
                settings.gameplay.beatmap_skin_over_profile = v;
            }
            (Row::PlayerLoader, RowValue::Toggle(v)) => settings.gameplay.player_loader = v,
            (Row::BeatmapColours, RowValue::Toggle(v)) => settings.gameplay.beatmap_colours = v,
            (Row::BeatmapHitsounds, RowValue::Toggle(v)) => settings.gameplay.beatmap_hitsounds = v,
            (Row::AlwaysPlayFirstComboBreak, RowValue::Toggle(v)) => {
                settings.gameplay.always_play_first_combo_break = v
            }
            (Row::WarningArrows, RowValue::Toggle(v)) => settings.gameplay.warning_arrows = v,
            (Row::PlayfieldBorder, RowValue::Choice(i)) => {
                if let Some(border) = PlayfieldBorder::ALL.get(i) {
                    settings.gameplay.playfield_border = *border;
                }
            }
            (Row::SkipBreaks, RowValue::Toggle(v)) => settings.gameplay.skip_breaks = v,
            (Row::Practice, RowValue::Toggle(v)) => settings.gameplay.practice = v,
            (Row::Countdown, RowValue::Toggle(v)) => settings.gameplay.countdown = v,
            (Row::ServiceSounds, RowValue::Toggle(v)) => settings.gameplay.service_sounds = v,
            (Row::BreakDisplay, RowValue::Choice(i)) => {
                if let Some(display) = BreakDisplay::ALL.get(i) {
                    settings.gameplay.break_display = *display;
                }
            }
            (Row::DisableWinKey, RowValue::Toggle(v)) => settings.gameplay.disable_win_key = v,
            (Row::SnakingIn, RowValue::Toggle(v)) => settings.gameplay.snaking_in = v,
            (Row::SnakingOut, RowValue::Toggle(v)) => settings.gameplay.snaking_out = v,
            (Row::HitLighting, RowValue::Toggle(v)) => settings.gameplay.hit_lighting = v,
            (Row::ComboBursts, RowValue::Toggle(v)) => settings.gameplay.combo_bursts = v,
            (Row::KeyOverlay, RowValue::Toggle(v)) => settings.gameplay.key_overlay = v,
            (Row::HudAnimations, RowValue::Toggle(v)) => settings.gameplay.hud_animations = v,
            (Row::RestartAnimation, RowValue::Toggle(v)) => settings.gameplay.restart_animation = v,
            (Row::KeyOverlayAnimation, RowValue::Choice(i)) => {
                if let Some(animation) = KeyOverlayAnimation::ALL.get(i) {
                    settings.gameplay.key_overlay_animation = *animation;
                }
            }
            (Row::SkipButton, RowValue::Choice(i)) => {
                if let Some(style) = SkipButtonStyle::ALL.get(i) {
                    settings.gameplay.skip_button = *style;
                }
            }
            (Row::MenuLinks, RowValue::Toggle(v)) => settings.general.menu_links = v,
            (Row::MenuStyle, RowValue::Choice(i)) => {
                if let Some(style) = MenuStyle::ALL.get(i) {
                    settings.general.menu_style = *style;
                }
            }
            (Row::ToolbarStyle, RowValue::Choice(i)) => {
                if let Some(style) = ToolbarStyle::ALL.get(i) {
                    settings.general.toolbar_style = *style;
                }
            }
            (Row::ToolbarVisibility, RowValue::Choice(i)) => {
                if let Some(mode) = ToolbarVisibility::ALL.get(i) {
                    settings.general.toolbar_visibility = *mode;
                }
            }
            (Row::PinnedStyle, RowValue::Choice(i)) => {
                if let Some(style) = PinnedStyle::ALL.get(i) {
                    settings.general.pinned_style = *style;
                }
            }
            (Row::ToolbarPlayer, RowValue::Choice(i)) => {
                if let Some(player) = ToolbarPlayer::ALL.get(i) {
                    settings.general.toolbar_player = *player;
                }
            }
            (Row::ToolbarTransparency, RowValue::Slider(v)) => {
                settings.general.toolbar_transparency = normalized_percent_from_slider(v);
            }
            (Row::ToolbarBlur, RowValue::Slider(v)) => {
                settings.general.toolbar_blur = normalized_percent_from_slider(v);
            }
            (Row::ToolbarHeight, RowValue::Slider(v)) => {
                settings.general.toolbar_height = v.round().clamp(28.0, 80.0);
            }
            (Row::ToolbarIconSize, RowValue::Slider(v)) => {
                settings.general.toolbar_icon_size = (v.round() / 100.0).clamp(0.25, 0.85);
            }
            (Row::ToolbarGridSnap, RowValue::Toggle(v)) => settings.general.toolbar_grid_snap = v,
            (Row::ToolbarGridSize, RowValue::Slider(v)) => {
                settings.general.toolbar_grid_size = v.round().clamp(4.0, 64.0);
            }
            (Row::ToolbarPlayerScale, RowValue::Slider(v)) => {
                settings.general.toolbar_player_scale = (v.round() / 100.0).clamp(0.75, 1.5);
            }
            (Row::ToolbarChipWidth, RowValue::Slider(v)) => {
                settings.general.toolbar_chip_width = (v.round() / 100.0).clamp(0.60, 2.00);
            }
            (Row::ToolbarPopupWidth, RowValue::Slider(v)) => {
                settings.general.toolbar_popup_width = (v.round() / 100.0).clamp(0.70, 1.60);
            }
            (Row::ToolbarPopupHeight, RowValue::Slider(v)) => {
                settings.general.toolbar_popup_height = (v.round() / 100.0).clamp(0.75, 1.50);
            }
            (Row::ToolbarMarginTop, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_top = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarMarginRight, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_right = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarMarginBottom, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_bottom = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarMarginLeft, RowValue::Slider(v)) => {
                settings.general.toolbar_margin_left = v.round().clamp(0.0, 96.0);
            }
            (Row::ToolbarShadowStrength, RowValue::Slider(v)) => {
                settings.general.toolbar_shadow_strength = percent_from_slider(v);
            }
            (Row::ToolbarFadeLength, RowValue::Slider(v)) => {
                settings.general.toolbar_fade_length =
                    round_to((v / 5.0).round() * 5.0 / 100.0, 2).clamp(0.0, 4.0);
            }
            (Row::ResultsStyle, RowValue::Choice(i)) => {
                if let Some(style) = ResultsStyle::ALL.get(i) {
                    settings.general.results_style = *style;
                }
            }
            (Row::ResultsToolbar, RowValue::Choice(i)) => {
                if let Some(mode) = ResultsToolbar::ALL.get(i) {
                    settings.general.results_toolbar = *mode;
                }
            }
            (Row::Rules, RowValue::Choice(i)) => {
                if let Some(profile) = RulesProfile::ALL.get(i) {
                    settings.gameplay.rules = *profile;
                }
            }
            (Row::PauseMenuStyle, RowValue::Choice(i)) => {
                if let Some(style) = PauseMenuStyle::ALL.get(i) {
                    settings.gameplay.pause_menu_style = *style;
                }
            }
            (Row::PauseMenuScale, RowValue::Slider(v)) => {
                settings.gameplay.pause_menu_scale = scale_from_percent(v);
            }
            (Row::CursorTrail, RowValue::Toggle(v)) => settings.gameplay.cursor_trail = v,
            (Row::CursorRipple, RowValue::Toggle(v)) => settings.gameplay.cursor_ripple = v,
            (Row::AutoCursorSize, RowValue::Toggle(v)) => {
                settings.gameplay.auto_cursor_size = v;
            }
            (Row::Skin, RowValue::Choice(i)) => {
                let before = settings.skin.name.clone();
                match i {
                    0 => settings.skin.name = None,
                    _ => {
                        if let Some(name) = self.skins.get(i - 1) {
                            settings.skin.name = Some(name.clone());
                        }
                    }
                }
                // A preset belongs to its skin (ADR-0194).
                if settings.skin.name != before {
                    settings.skin.profile = None;
                }
            }
            (Row::SkinHotkeysScope, RowValue::Choice(i)) => {
                if let Some(scope) = SkinHotkeyScope::ALL.get(i) {
                    settings.skin.hotkeys_scope = *scope;
                }
            }
            (Row::SkinHotkeyToast, RowValue::Toggle(v)) => settings.skin.hotkey_toast = v,
            (Row::SkinApplyInPlay, RowValue::Choice(i)) => {
                if let Some(timing) = ReskinTiming::ALL.get(i) {
                    settings.skin.apply_in_play = *timing;
                }
            }
            (Row::SkinProfile, RowValue::Choice(i)) => match i {
                0 => settings.skin.profile = None,
                _ => {
                    if let Some(name) = self.profiles.get(i - 1) {
                        settings.skin.profile = Some(name.clone());
                    }
                }
            },
            (Row::HudLayout, RowValue::Choice(i)) => {
                if let Some(id) = self.layout_id(i) {
                    settings.hud.layout = id;
                }
            }
            (Row::HudMeterScale, RowValue::Slider(v)) => {
                let percent = v
                    .round()
                    .clamp(METER_SCALE_PERCENT.0, METER_SCALE_PERCENT.1);
                settings.hud.stable_meter_scale = (percent / 100.0) as f32;
            }
            (Row::Intro, RowValue::Toggle(v)) => settings.general.intro = v,
            (Row::IntroVoice, RowValue::Toggle(v)) => settings.general.intro_voice = v,
            (Row::DiscordPresence, RowValue::Toggle(v)) => settings.general.discord_presence = v,
            (Row::FileAssociations, RowValue::Toggle(v)) => settings.general.file_associations = v,
            (Row::UpdatesCheck, RowValue::Toggle(v)) => settings.updates.check = v,
            (Row::UpdatesChannel, RowValue::Choice(i)) => {
                if let Some(channel) = Channel::ALL.get(i) {
                    settings.updates.channel = *channel;
                }
            }
            (Row::Effects, RowValue::Toggle(v)) => settings.general.effects = v,
            (Row::ParallaxEnabled, RowValue::Toggle(v)) => settings.general.parallax_enabled = v,
            (Row::Parallax, RowValue::Slider(v)) => {
                settings.general.parallax = percent_from_slider(v);
            }
            (Row::Blur, RowValue::Toggle(v)) => settings.general.blur = v,
            (Row::BlurStrength, RowValue::Slider(v)) => {
                settings.general.blur_strength = percent_from_slider(v);
            }
            (Row::Shadows, RowValue::Toggle(v)) => settings.general.shadows = v,
            (Row::ShadowStrength, RowValue::Slider(v)) => {
                settings.general.shadow_strength = percent_from_slider(v);
            }
            (Row::MenuCursorRotate, RowValue::Toggle(v)) => settings.general.cursor_rotate = v,
            (Row::MenuCursorSpin, RowValue::Toggle(v)) => settings.general.cursor_spin = v,
            (Row::MenuCursorTrail, RowValue::Toggle(v)) => settings.general.cursor_trail = v,
            (Row::MenuCursorRipple, RowValue::Toggle(v)) => settings.general.cursor_ripple = v,
            (Row::MenuScale, RowValue::Slider(v)) => {
                settings.general.menu_scale = scale_from_percent(v);
            }
            (Row::GameScale, RowValue::Slider(v)) => {
                settings.general.game_scale = scale_from_percent(v);
            }
            (Row::ScreenshotFormat, RowValue::Choice(i)) => {
                if let Some(format) = ScreenshotFormat::ALL.get(i) {
                    settings.general.screenshot_format = *format;
                }
            }
            (Row::ScreenshotQuality, RowValue::Slider(v)) => {
                settings.general.screenshot_quality = v.round().clamp(1.0, 100.0) as u8;
            }
            (Row::ColourScheme, RowValue::Choice(i)) => {
                if let Some(scheme) = ColourScheme::ALL.get(i) {
                    settings.general.colour_scheme = *scheme;
                }
            }
            (Row::VolumeOverlay, RowValue::Choice(i)) => {
                if let Some(style) = OverlayStyle::ALL.get(i) {
                    settings.general.volume_overlay = *style;
                }
            }
            (Row::Animations, RowValue::Choice(i)) => {
                if let Some(mode) = Animations::ALL.get(i) {
                    settings.general.animations = *mode;
                }
            }
            (Row::AnimationSpeed, RowValue::Slider(v)) => {
                settings.general.animation_speed = percent_from_slider(v).clamp(0.5, 2.0);
            }
            (Row::ShowHotkeyHints, RowValue::Toggle(v)) => settings.general.show_hotkey_hints = v,
            (Row::SongSelectDifficultyInfo, RowValue::Choice(i)) => {
                if let Some(info) = DifficultyInfo::ALL.get(i) {
                    settings.song_select.difficulty_info = *info;
                }
            }
            (Row::SongSelectModHotkeys, RowValue::Choice(i)) => {
                if let Some(style) = ModHotkeyStyle::ALL.get(i) {
                    settings.song_select.mod_hotkeys = *style;
                }
            }
            (Row::SongSelectThumbnails, RowValue::Choice(i)) => {
                if let Some(thumbnails) = Thumbnails::ALL.get(i) {
                    settings.song_select.thumbnails = *thumbnails;
                }
            }
            (Row::SongSelectThumbnailStyle, RowValue::Choice(i)) => {
                if let Some(style) = ThumbnailStyle::ALL.get(i) {
                    settings.song_select.thumbnail_style = *style;
                }
            }
            (Row::MenuCursor, RowValue::Choice(i)) => {
                if let Some(style) = CursorStyle::ALL.get(i) {
                    settings.general.menu_cursor = *style;
                }
            }
            (Row::CursorStyle, RowValue::Choice(i)) => {
                if let Some(style) = CursorStyle::ALL.get(i) {
                    settings.gameplay.cursor_style = *style;
                }
            }
            (Row::MenuBackground, RowValue::Choice(i)) => {
                if let Some(background) = MenuBackground::ALL.get(i) {
                    settings.general.menu_background = *background;
                }
            }
            (Row::MenuSoundsVolume, RowValue::Slider(v)) => {
                settings.audio.menu_sounds_volume = (v / 100.0).clamp(0.0, 1.0);
            }
            (Row::MenuSounds, RowValue::Choice(i)) => {
                if let Some(sounds) = MenuSounds::ALL.get(i) {
                    settings.audio.menu_sounds = *sounds;
                }
            }
            (Row::Language, RowValue::Choice(i)) => {
                if let Some(language) = BUILTIN_LANGUAGES.get(i) {
                    settings.general.language = Some(language.langid.to_owned());
                }
            }
            (Row::HitsoundDelay, RowValue::Choice(i)) => {
                if let Some(delay) = HitsoundDelay::ALL.get(i) {
                    settings.audio.hitsound_delay = *delay;
                }
            }
            (Row::Backend, RowValue::Choice(i)) => {
                if let Some(backend) = self.backends.get(i) {
                    settings.audio.backend = backend.clone();
                }
            }
            (Row::Device, RowValue::Choice(i)) => {
                if let Some(device) = self.devices.get(i) {
                    settings.audio.device = device.id.clone();
                }
            }
            (Row::BufferFrames, RowValue::Choice(i)) => {
                if let Some(frames) = self.buffers.get(i) {
                    settings.audio.buffer_frames = *frames;
                }
            }
            (Row::UpdateHz, RowValue::Slider(hz)) => {
                if UPDATE_SCALE.accepts(hz.round()) {
                    settings.frame.update_hz = hz.round();
                }
            }
            (Row::DrawHz, RowValue::Slider(hz)) => {
                if let Some(rate) = draw_rate_of(hz) {
                    settings.frame.draw = rate;
                }
            }
            (Row::MenuDrawHz, RowValue::Slider(hz)) => {
                if let Some(rate) = draw_rate_of(hz) {
                    settings.frame.menu_draw = rate;
                }
            }
            (Row::FpsCorner, RowValue::Choice(i)) => {
                if let Some(corner) = FpsCorner::ALL.get(i) {
                    settings.frame.fps_corner = *corner;
                }
            }
            (Row::ScreenMode, RowValue::Choice(i)) => {
                if let Some(mode) = WindowMode::ALL.get(i) {
                    settings.window.mode = *mode;
                }
            }
            (Row::VideoDriver, RowValue::Choice(i)) => {
                if let Some(driver) = VideoDriver::ALL.get(i) {
                    settings.window.video_driver = *driver;
                }
            }
            (Row::Renderer, RowValue::Choice(i)) => {
                if let Some(renderer) = RendererChoice::ALL.get(i) {
                    settings.window.renderer = *renderer;
                }
            }
            (Row::Display, RowValue::Choice(i)) => {
                if i < self.displays.displays.len() {
                    settings.window.display = u8::try_from(i).unwrap_or(u8::MAX);
                }
            }
            (Row::FullscreenSize, RowValue::Choice(i)) => {
                if let Some(size) = self
                    .shown_display(settings)
                    .and_then(|(_, sizes)| sizes.fullscreen.get(i))
                {
                    settings.window.fullscreen_size = *size;
                }
            }
            (Row::WindowedSize, RowValue::Choice(i)) => {
                if let Some((_, sizes)) = self.shown_display(settings)
                    && let Some(&size) = sizes.windowed.get(i)
                    && size != settings.window.windowed_size
                {
                    let (size, position) = crate::displays::fit_windowed(
                        size,
                        sizes.bounds,
                        sizes.usable,
                        self.title_bar as f32,
                    );
                    settings.window.windowed_size = size;
                    settings.window.windowed_position = position;
                }
            }
            (Row::FpsMode, RowValue::Choice(i)) => {
                if let Some(mode) = slam_play::FpsMode::ALL.get(i) {
                    settings.frame.fps_mode = *mode;
                }
            }
            (Row::FpsScreens, RowValue::Choice(i)) => {
                if let Some(screens) = FpsScreens::ALL.get(i) {
                    settings.frame.fps_screens = *screens;
                }
            }
            _ => {}
        }
    }

    /// Shows the rows' disabled, hint and hidden states for `settings` on `screen`: the
    /// sensitivity slider is unchangeable without high precision and says why, the high
    /// precision toggle warns where the platform has issues with it, and the display and
    /// resolution rows show as in lazer (ADR-0072), with the options of the display shown.
    /// Does not allocate.
    pub fn refresh(&self, screen: &mut SettingsScreen, settings: &Settings) {
        screen.set_hotkey_hints(settings.general.show_hotkey_hints);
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
                Row::SkinActions => {
                    let (_, selected) = self.skin_choice(settings);
                    screen.set_skin_actions(i, skin_actions_enabled(selected));
                }
                Row::FileAssociations => screen.set_hint(i, true),
                Row::Sensitivity => {
                    screen.set_disabled(i, !high_precision);
                    screen.set_hint(i, !high_precision);
                }
                _ => {}
            }
        }
    }

    /// What the search of the settings panel looks in, per row (ADR-0095, ADR-0167): the
    /// row's name and its section's, in every built-in language (so a Russian word finds a
    /// row under an English interface and the other way round) and in the language shown,
    /// lowercased. Allocates: the panel asks for it as it opens.
    pub fn search_texts(localizer: &Localizer) -> Arc<[Box<str>]> {
        // Only the names and the hints are looked in (ADR-0210), in every built-in
        // language and the one shown; not the sections', groups' or values' names.
        let text = |keys: &[&str]| {
            let mut fields = Vec::new();
            for key in keys {
                fields.push(localizer.format(key, None));
                fields.extend(localizer.format_every_language(key));
            }
            let fields: Vec<&str> = fields.iter().map(|f| f.as_ref()).collect();
            slam_ui::song_select::search_text(&fields).into_boxed_str()
        };
        Row::ALL
            .iter()
            .map(|row| match row.hint_key() {
                // A strip and a status line are not found: they name nothing to change.
                _ if matches!(row, Row::SkinPreview | Row::UpdatesVersion) => Box::from(""),
                Some(hint) => text(&[row.label_key(), hint]),
                None => text(&[row.label_key()]),
            })
            .chain(super::otd::search_keys().map(|key| text(&[key])))
            .chain(super::sounds_page::search_keys().map(|key| text(&[key])))
            .collect()
    }

    /// The screen's texts in the language of `localizer`.
    pub fn labels(&self, localizer: &Localizer) -> SettingsLabels {
        let text = |key: &str| localizer.format(key, None).into_owned();
        let number = |key: &str, value: String| {
            let mut args = FluentArgs::new();
            args.set("value", value);
            localizer.format(key, Some(&args)).into_owned()
        };
        let rows = Row::ALL
            .iter()
            .map(|row| {
                let options = match row {
                    Row::Backend => self
                        .backends
                        .iter()
                        .map(|b| match b {
                            Some(name) => name.clone(),
                            None => text("settings-option-default"),
                        })
                        .collect(),
                    Row::Device => device_labels(localizer, &self.devices),
                    Row::BufferFrames => self
                        .buffers
                        .iter()
                        .map(|n| number("settings-option-frames", n.to_string()))
                        .collect(),
                    Row::FpsCorner => FpsCorner::ALL
                        .iter()
                        .map(|corner| text(corner_key(*corner)))
                        .collect(),
                    Row::HitsoundDelay => HitsoundDelay::ALL
                        .iter()
                        .map(|delay| text(delay_key(*delay)))
                        .collect(),
                    Row::SkipButton => SkipButtonStyle::ALL
                        .iter()
                        .map(|style| text(skip_button_key(*style)))
                        .collect(),
                    Row::ScreenshotFormat => ScreenshotFormat::ALL
                        .iter()
                        .map(|format| text(screenshot_format_key(*format)))
                        .collect(),
                    Row::ResultsStyle => ResultsStyle::ALL
                        .iter()
                        .map(|style| text(results_style_key(*style)))
                        .collect(),
                    Row::ResultsToolbar => ResultsToolbar::ALL
                        .iter()
                        .map(|mode| text(results_toolbar_key(*mode)))
                        .collect(),
                    Row::MenuStyle => MenuStyle::ALL
                        .iter()
                        .map(|style| text(menu_style_key(*style)))
                        .collect(),
                    Row::ToolbarStyle => ToolbarStyle::ALL
                        .iter()
                        .map(|style| text(toolbar_style_key(*style)))
                        .collect(),
                    Row::ToolbarVisibility => ToolbarVisibility::ALL
                        .iter()
                        .map(|mode| text(mode.label_key()))
                        .collect(),
                    Row::PinnedStyle => PinnedStyle::ALL
                        .iter()
                        .map(|style| text(pinned_style_key(*style)))
                        .collect(),
                    Row::ToolbarPlayer => ToolbarPlayer::ALL
                        .iter()
                        .map(|player| text(toolbar_player_key(*player)))
                        .collect(),
                    Row::UpdatesChannel => Channel::ALL
                        .iter()
                        .map(|channel| text(channel_key(*channel)))
                        .collect(),
                    Row::Rules => RulesProfile::ALL
                        .iter()
                        .map(|profile| text(rules_profile_key(*profile)))
                        .collect(),
                    Row::PauseMenuStyle => PauseMenuStyle::ALL
                        .iter()
                        .map(|style| text(pause_menu_style_key(*style)))
                        .collect(),
                    Row::ScalingMode => ScalingMode::ALL
                        .iter()
                        .map(|mode| text(scaling_mode_key(*mode)))
                        .collect(),
                    Row::PlayfieldBorder => PlayfieldBorder::ALL
                        .iter()
                        .map(|border| text(playfield_border_key(*border)))
                        .collect(),
                    Row::BreakDisplay => BreakDisplay::ALL
                        .iter()
                        .map(|display| text(break_display_key(*display)))
                        .collect(),
                    Row::KeyOverlayAnimation => KeyOverlayAnimation::ALL
                        .iter()
                        .map(|animation| text(key_animation_key(*animation)))
                        .collect(),
                    Row::ColourScheme => ColourScheme::ALL
                        .iter()
                        .map(|scheme| text(scheme.label_key()))
                        .collect(),
                    Row::VolumeOverlay => OverlayStyle::ALL
                        .iter()
                        .map(|style| text(style.label_key()))
                        .collect(),
                    Row::Animations => Animations::ALL
                        .iter()
                        .map(|mode| text(mode.label_key()))
                        .collect(),
                    Row::SongSelectDifficultyInfo => DifficultyInfo::ALL
                        .iter()
                        .map(|i| text(difficulty_info_key(*i)))
                        .collect(),
                    Row::SongSelectModHotkeys => ModHotkeyStyle::ALL
                        .iter()
                        .map(|h| {
                            text(match h {
                                ModHotkeyStyle::Sequential => {
                                    "settings-song-select-mod-hotkeys-sequential"
                                }
                                ModHotkeyStyle::Classic => {
                                    "settings-song-select-mod-hotkeys-classic"
                                }
                            })
                        })
                        .collect(),
                    Row::SongSelectThumbnails => Thumbnails::ALL
                        .iter()
                        .map(|t| text(thumbnails_key(*t)))
                        .collect(),
                    Row::SongSelectThumbnailStyle => ThumbnailStyle::ALL
                        .iter()
                        .map(|t| text(thumbnail_style_key(*t)))
                        .collect(),
                    Row::MenuCursor | Row::CursorStyle => CursorStyle::ALL
                        .iter()
                        .map(|style| text(cursor_style_key(*style)))
                        .collect(),
                    Row::MenuBackground => MenuBackground::ALL
                        .iter()
                        .map(|background| text(menu_background_key(*background)))
                        .collect(),
                    Row::MenuSounds => MenuSounds::ALL
                        .iter()
                        .map(|sounds| text(menu_sounds_key(*sounds)))
                        .collect(),
                    Row::FpsMode => slam_play::FpsMode::ALL
                        .iter()
                        .map(|mode| text(fps_mode_key(*mode)))
                        .collect(),
                    Row::FpsScreens => FpsScreens::ALL
                        .iter()
                        .map(|screens| text(screens_key(*screens)))
                        .collect(),
                    Row::Skin => skin_options(localizer, &self.skins),
                    Row::SkinActions => vec![
                        text("settings-skin-action-rename"),
                        text("settings-skin-action-export"),
                        text("settings-skin-action-delete"),
                    ],
                    Row::SkinProfile => profile_options(localizer, &self.profiles),
                    Row::SkinHotkeysScope => SkinHotkeyScope::ALL
                        .iter()
                        .map(|scope| text(skin_scope_key(*scope)))
                        .collect(),
                    Row::SkinApplyInPlay => ReskinTiming::ALL
                        .iter()
                        .map(|timing| text(reskin_timing_key(*timing)))
                        .collect(),
                    Row::HudLayout => layout_options(localizer, &self.layouts),
                    // Each language by its own name, as lazer.
                    Row::Language => BUILTIN_LANGUAGES
                        .iter()
                        .map(|l| {
                            localizer
                                .language_name(l.langid)
                                .map_or_else(|| l.langid.to_owned(), Cow::into_owned)
                        })
                        .collect(),
                    Row::ScreenMode => WindowMode::ALL
                        .iter()
                        .map(|mode| text(mode_key(*mode)))
                        .collect(),
                    Row::VideoDriver => VideoDriver::ALL
                        .iter()
                        .map(|driver| text(video_driver_key(*driver)))
                        .collect(),
                    Row::Renderer => RendererChoice::ALL
                        .iter()
                        .map(|renderer| text(renderer_key(*renderer)))
                        .collect(),
                    Row::UpdatesVersion => super::updates::BADGE_KEYS
                        .iter()
                        .map(|key| text(key))
                        .collect(),
                    _ => Vec::new(),
                };
                let unit = match row {
                    Row::GlobalOffset | Row::HoldToConfirm => text("settings-unit-ms"),
                    Row::MasterVolume
                    | Row::MusicVolume
                    | Row::MenuMusicVolume
                    | Row::MenuSoundsVolume
                    | Row::HitsoundVolume
                    | Row::EffectsVolume
                    | Row::Parallax
                    | Row::AnimationSpeed
                    | Row::ToolbarTransparency
                    | Row::ToolbarBlur
                    | Row::ToolbarShadowStrength
                    | Row::ToolbarFadeLength
                    | Row::ToolbarIconSize
                    | Row::ToolbarPlayerScale
                    | Row::ToolbarChipWidth
                    | Row::ToolbarPopupWidth
                    | Row::ToolbarPopupHeight
                    | Row::BlurStrength
                    | Row::ShadowStrength
                    | Row::Dim
                    | Row::SongSelectDim
                    | Row::MenuScale
                    | Row::GameScale
                    | Row::HudMeterScale
                    | Row::PauseMenuScale
                    | Row::ScalingWidth
                    | Row::ScalingHeight
                    | Row::ScalingX
                    | Row::ScalingY
                    | Row::ScalingDim
                    | Row::PositionalHitsoundsLevel => text("settings-unit-percent"),
                    Row::ToolbarHeight
                    | Row::ToolbarMarginTop
                    | Row::ToolbarMarginRight
                    | Row::ToolbarMarginBottom
                    | Row::ToolbarMarginLeft
                    | Row::ToolbarGridSize => text("settings-unit-px"),
                    Row::Sensitivity | Row::CursorSize | Row::MenuCursorSize => {
                        text("settings-unit-times")
                    }
                    Row::UpdateHz | Row::DrawHz | Row::MenuDrawHz => text("settings-unit-hz"),
                    _ => String::new(),
                };
                let button = match row {
                    Row::ResetKeys => text("settings-keys-reset-button"),
                    Row::ResetAll => text("settings-general-reset-all-button"),
                    Row::ToolbarResetLayout => text("settings-toolbar-reset-layout-button"),
                    Row::MenuSoundsReset => text("settings-audio-menu-sounds-reset-button"),
                    Row::OpenDataFolder => text("settings-general-data-folder-button"),
                    Row::OpenLogFile => text("settings-general-log-file-button"),
                    // The placeholder of an empty folder.
                    Row::SongsFolder => text("settings-library-songs-folder-none"),
                    Row::FeedbackHome => text("settings-feedback-home-button"),
                    Row::FeedbackBug => text("settings-feedback-bug-button"),
                    Row::FeedbackFeature => text("settings-feedback-feature-button"),
                    // Its text is the updater's status, which the screen is given.
                    Row::UpdatesStatus => String::new(),
                    Row::UpdatesInstall => text("settings-updates-install-button"),
                    Row::UpdatesRestart => text("settings-updates-restart-button"),
                    Row::UpdatesPage => text("settings-updates-page-button"),
                    Row::SkinBuilder => text("settings-skin-builder-button"),
                    Row::HudLayouts => text("settings-skin-hud-layouts-button"),
                    _ => String::new(),
                };
                // Lazer shows the stereo separation at zero as "Disabled".
                let zero_text = match row {
                    Row::PositionalHitsoundsLevel => text("settings-option-disabled"),
                    Row::DrawHz | Row::MenuDrawHz => text("settings-option-unlimited"),
                    _ => String::new(),
                };
                let rate = match row {
                    Row::UpdateHz | Row::DrawHz | Row::MenuDrawHz => {
                        let mut range = FluentArgs::new();
                        range.set(
                            "min",
                            if *row == Row::UpdateHz {
                                crate::settings::MIN_UPDATE_HZ
                            } else {
                                crate::settings::MIN_FRAME_HZ
                            } as i64,
                        );
                        range.set("max", slam_engine::limiter::MAX_HZ as i64);
                        slam_ui::widgets::RateTexts {
                            infinity: text("settings-rate-infinity"),
                            hints: {
                                let mut keys = vec![
                                    "settings-skin-rename-key-save",
                                    "settings-rate-apply",
                                    "settings-search-key-clear",
                                    "settings-skin-rename-cancel",
                                ];
                                if *row != Row::UpdateHz {
                                    keys.extend(["settings-rate-key-zero", "settings-rate-zero"]);
                                }
                                keys.into_iter().map(text).collect()
                            },
                            error: localizer
                                .format("settings-rate-error", Some(&range))
                                .into_owned(),
                            note: text("settings-rate-unlimited-note"),
                        }
                    }
                    _ => Default::default(),
                };
                let mut hint = row.hint_key().map(text).unwrap_or_default();
                if *row == Row::HighPrecisionMouse && PLATFORM_WARNING {
                    // The platform's warning follows the plain description.
                    hint.push('\n');
                    hint.push_str(&text("settings-input-high-precision-warning"));
                }
                // A tile's title is what its button said.
                let label = if matches!(
                    row,
                    Row::FeedbackHome | Row::FeedbackBug | Row::FeedbackFeature
                ) {
                    button.clone()
                } else if *row == Row::UpdatesVersion {
                    let mut args = FluentArgs::new();
                    args.set("version", env!("CARGO_PKG_VERSION"));
                    localizer.format(row.label_key(), Some(&args)).into_owned()
                } else {
                    text(row.label_key())
                };
                let subtitle = match row {
                    Row::FeedbackHome => text("settings-feedback-home-subtitle"),
                    Row::FeedbackBug => text("settings-feedback-bug-subtitle"),
                    Row::FeedbackFeature => text("settings-feedback-feature-subtitle"),
                    Row::SkinActions => text("settings-skin-delete-caption"),
                    Row::Design => text("settings-general-design-description"),
                    Row::Sounds => text("settings-audio-sounds-description"),
                    _ => String::new(),
                };
                RowLabels {
                    label,
                    icon: row.icon(),
                    icons: Vec::new(),
                    centred: false,
                    external: row.external(),
                    subtitle,
                    unit,
                    options,
                    button,
                    shows_value: *row == Row::SongsFolder,
                    // Lazer shows the cursor size as `{v:0.##}x`.
                    trim_zeros: matches!(
                        row,
                        Row::Sensitivity | Row::CursorSize | Row::MenuCursorSize | Row::Gamma
                    ),
                    zero_text,
                    rate,
                    hint,
                    // The status line takes the state's text (ADR-0185).
                    dynamic_label: matches!(
                        row,
                        Row::UpdatesStatus | Row::BufferLatency | Row::OffsetDevice
                    ),
                    picker: (*row == Row::Skin).then(|| skin_picker_labels(localizer)),
                }
            })
            .chain(super::otd::labels(localizer))
            .chain(super::sounds_page::labels(localizer))
            .collect();
        let count = |n: usize| {
            let mut args = FluentArgs::new();
            args.set("count", n as i64);
            localizer
                .format("settings-search-results", Some(&args))
                .into_owned()
        };
        SettingsLabels {
            toolbar_pin_names: [
                (Row::Dim, "toolbar-pin-background"),
                (Row::SongSelectDim, "toolbar-pin-background"),
                (Row::GlobalOffset, "toolbar-pin-offset"),
                (Row::MusicVolume, "toolbar-pin-music"),
                (Row::MenuMusicVolume, "toolbar-pin-music"),
            ]
            .into_iter()
            .filter_map(|(row, key)| {
                let index = Row::ALL.iter().position(|candidate| *candidate == row)?;
                Some((index, text(key)))
            })
            .collect(),
            toolbar_icon_hint: text("settings-toolbar-icon-hint"),
            results: (0..=slam_ui::settings_screen::MAX_ROWS)
                .map(count)
                .collect(),
            search_hints: [
                "settings-search-key-move",
                "settings-search-move",
                "settings-search-key-edit",
                "settings-search-edit",
                "settings-search-key-clear",
                "settings-search-clear",
            ]
            .iter()
            .map(|key| text(key))
            .collect(),
            rename_hints: [
                "settings-skin-rename-key-save",
                "settings-skin-rename-save",
                "settings-search-key-clear",
                "settings-skin-rename-cancel",
            ]
            .iter()
            .map(|key| text(key))
            .collect(),
            title: text("settings-title"),
            subtitle: text("settings-subtitle"),
            groups: group_keys()
                .iter()
                .map(|key| {
                    if super::otd::UNTITLED_GROUPS.contains(key) {
                        String::new()
                    } else {
                        text(key)
                    }
                })
                .collect(),
            help_mark: text("settings-help-mark"),
            search_placeholder: text("settings-search-placeholder"),
            no_results: text("settings-search-no-results"),
            sections: SECTION_KEYS.iter().map(|key| text(key)).collect(),
            rows,
            restart: text("settings-restart-marker"),
            keys: keybinds::key_labels(localizer),
        }
    }
}

/// The interface scale a percent slider value stands for, in the allowed range and a
/// multiple of the step.
fn scale_from_percent(percent: f64) -> f32 {
    let stepped = (percent / UI_SCALE_STEP_PERCENT).round() * UI_SCALE_STEP_PERCENT / 100.0;
    (stepped as f32).clamp(UI_SCALE_RANGE.0, UI_SCALE_RANGE.1)
}

/// A 0 to 200 % slider in steps of 5 % for a strength of 0.0 to 2.0 (ADR-0136).
fn percent_slider(strength: f64) -> RowKind {
    percent_slider_between(strength, 0.0)
}

/// A normalized 0.0..=1.0 value as a 0..=100 % slider in steps of 5 %.
fn toolbar_size_slider(value: f64, min: f64, max: f64) -> RowKind {
    RowKind::Slider {
        min,
        max,
        step: 5.0,
        value: (value * 100.0).round(),
    }
}

fn normalized_percent_slider(value: f64) -> RowKind {
    RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 5.0,
        value: (value * 100.0).round(),
    }
}

fn pixel_slider(min: f64, max: f64, value: f64) -> RowKind {
    RowKind::Slider {
        min,
        max,
        step: 1.0,
        value: value.round(),
    }
}

fn normalized_percent_from_slider(value: f64) -> f64 {
    round_to((value / 5.0).round() * 5.0 / 100.0, 2).clamp(0.0, 1.0)
}

/// A percent slider from `min` percent to 200, in steps of 5 %.
/// A percent slider of a share from `least` % to all of it.
fn share_slider(share: f32, least: f64) -> RowKind {
    RowKind::Slider {
        min: least,
        max: 100.0,
        step: 1.0,
        value: (f64::from(share) * 100.0).round(),
    }
}

/// The share a percent slider's value stands for.
fn share(value: f64, least: f64) -> f32 {
    round_to(value.round() / 100.0, 2).clamp(least, 1.0) as f32
}

fn percent_slider_between(strength: f64, min: f64) -> RowKind {
    RowKind::Slider {
        min,
        max: 200.0,
        step: 5.0,
        value: (strength * 100.0).round(),
    }
}

/// The strength, 0.0 to 2.0, of a percent slider's value, in steps of 5 %.
fn percent_from_slider(value: f64) -> f64 {
    round_to((value / 5.0).round() * 5.0 / 100.0, 2).clamp(0.0, 2.0)
}

fn round_to(value: f64, decimals: i32) -> f64 {
    let factor = 10_f64.powi(decimals);
    (value * factor).round() / factor
}

/// Rounds the values the sliders edit to their steps, so that the file holds `0.3` and not
/// `0.30000000000000004`: volumes and the dim to two decimals, the offset to whole
/// milliseconds.
pub fn round_for_save(settings: &mut Settings) {
    let audio = &mut settings.audio;
    for volume in [
        &mut audio.master_volume,
        &mut audio.music_volume,
        &mut audio.hitsound_volume,
        &mut audio.effects_volume,
        &mut settings.gameplay.dim,
        &mut settings.song_select.background_dim,
        &mut settings.general.parallax,
        &mut settings.general.blur_strength,
        &mut settings.general.shadow_strength,
        &mut settings.general.toolbar_transparency,
        &mut settings.general.toolbar_blur,
        &mut settings.general.toolbar_shadow_strength,
        &mut settings.general.toolbar_fade_length,
        &mut settings.general.toolbar_icon_size,
        &mut settings.general.toolbar_chip_width,
        &mut settings.general.toolbar_popup_width,
        &mut settings.general.toolbar_popup_height,
        &mut settings.general.toolbar_player_scale,
        &mut settings.general.animation_speed,
    ] {
        *volume = round_to(*volume, 2);
    }
    settings.general.toolbar_grid_size = settings.general.toolbar_grid_size.round();
    settings.general.toolbar_height = settings.general.toolbar_height.round();
    settings.general.toolbar_margin_top = settings.general.toolbar_margin_top.round();
    settings.general.toolbar_margin_right = settings.general.toolbar_margin_right.round();
    settings.general.toolbar_margin_bottom = settings.general.toolbar_margin_bottom.round();
    settings.general.toolbar_margin_left = settings.general.toolbar_margin_left.round();
    settings.audio.positional_hitsounds_level =
        round_to(f64::from(settings.audio.positional_hitsounds_level), 2) as f32;
    settings.input.sensitivity = InputSettings::clean_sensitivity(settings.input.sensitivity);
    settings.timing.global_offset_ms = settings.timing.global_offset_ms.round();
    for ms in settings.timing.device_offsets.values_mut() {
        *ms = ms.round();
    }
    settings.song_select.set_height = settings.song_select.set_height.round();
    settings.song_select.difficulty_height = settings.song_select.difficulty_height.round();
}

#[cfg(test)]
mod tests {
    use super::skin_actions_enabled;

    #[test]
    fn the_built_in_skin_can_only_be_exported() {
        assert_eq!(skin_actions_enabled(0), [false, true, false]);
        assert_eq!(skin_actions_enabled(3), [true, true, true]);
    }

    #[test]
    fn the_skin_actions_row_follows_the_skin_row_and_refresh_enables_it() {
        let at = |row: Row| Row::ALL.iter().position(|r| *r == row).unwrap();
        assert_eq!(at(Row::SkinActions), at(Row::Skin) + 1);
        let (mut rows, mut s) = with_skins(&["Alpha", "beta"], None);
        let specs = rows.specs(&s);
        let mut screen = SettingsScreen::new(&specs, SECTIONS);
        rows.refresh(&mut screen, &s);
        let enabled = |screen: &SettingsScreen| match screen.widget(at(Row::SkinActions)) {
            Some(RowWidget::SkinActions(a)) => a.buttons.map(|b| b.is_enabled()),
            _ => panic!("no skin actions"),
        };
        assert_eq!(enabled(&screen), [false, true, false]);
        s.skin.name = Some("Alpha".to_owned());
        rows.refresh(&mut screen, &s);
        assert_eq!(enabled(&screen), [true, true, true]);
        let _ = &mut rows;
    }
    use super::*;

    /// A segmented choice as the dropdown it is in all but looks, to compare kinds.
    fn choice_kind(kind: RowKind) -> RowKind {
        match kind {
            RowKind::Segmented { options, selected } => RowKind::Dropdown { options, selected },
            kind => kind,
        }
    }

    fn rows() -> (Rows, Settings) {
        let settings = Settings::default();
        (Rows::new(&settings), settings)
    }

    fn index(row: Row) -> usize {
        Row::ALL.iter().position(|r| *r == row).unwrap()
    }

    #[test]
    fn row_names_are_unique_and_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for row in Row::ALL {
            let name = row.name();
            assert!(!name.is_empty() && !name.starts_with("settings-"), "{name}");
            assert!(seen.insert(name), "{name} names two rows");
            assert_eq!(Row::from_name(name), Some(row));
        }
        assert_eq!(Row::from_name("no-such-row"), None);
        assert_eq!(Row::from_name(""), None);
    }

    #[test]
    fn pinnable_rows_have_a_popup_widget_and_the_others_do_not() {
        let (rows, settings) = rows();
        assert!(Row::MenuCursor.pinnable());
        assert!(Row::MasterVolume.pinnable());
        for row in [
            Row::ResetKeys,
            Row::NotFullscreenNote,
            Row::BufferLatency,
            Row::SkinActions,
        ] {
            assert!(!row.pinnable(), "{row:?}");
            assert!(rows.pin_widget(row, &settings).is_none());
        }
        for row in [
            Row::Skin,
            Row::Device,
            Row::Display,
            Row::Sensitivity,
            Row::DrawHz,
            Row::ConfigureTablet,
            Row::LeftKey1,
            Row::Language,
        ] {
            assert!(row.pinnable(), "{row:?}");
            assert!(rows.pin_widget(row, &settings).is_some());
        }
        assert_eq!(
            rows.pin_widget(Row::Language, &settings),
            Some(RowWidget::Nav)
        );
        assert_eq!(
            rows.pin_widget(Row::KeyBindings, &settings),
            Some(RowWidget::Nav)
        );
        assert!(matches!(
            rows.pin_widget(Row::MenuCursor, &settings),
            Some(RowWidget::Dropdown(_) | RowWidget::Segmented(_))
        ));
        assert!(matches!(
            rows.pin_widget(Row::MasterVolume, &settings),
            Some(RowWidget::Slider(_))
        ));
        assert!(matches!(
            rows.pin_widget(Row::MenuMusic, &settings),
            Some(RowWidget::Toggle(_))
        ));
    }

    #[test]
    fn a_popup_value_applies_like_the_panels() {
        let (rows, mut settings) = rows();
        let row = index(Row::MenuMusic);
        rows.apply(&mut settings, row, RowValue::Toggle(false));
        assert!(!settings.audio.menu_music);
        let row = index(Row::MenuCursor);
        rows.apply(&mut settings, row, RowValue::Choice(0));
        assert_eq!(settings.general.menu_cursor, CursorStyle::ALL[0]);
    }

    fn sizes(fullscreen: &[[u16; 2]], windowed: &[[u16; 2]]) -> crate::displays::SizeLists {
        crate::displays::SizeLists {
            fullscreen: std::iter::once(None)
                .chain(fullscreen.iter().copied().map(Some))
                .collect(),
            windowed: windowed.to_vec(),
            custom_windowed: false,
            bounds: [0, 0, 1920, 1080],
            usable: [0, 0, 1920, 1080],
        }
    }

    /// Rows over two displays, the second the primary one.
    fn with_displays() -> (Rows, Settings) {
        let (mut rows, settings) = rows();
        let mut lists = Box::new(DisplayLists {
            displays: vec![
                sizes(&[[1920, 1080], [1280, 720]], &[[1920, 1080], [1366, 768]]),
                sizes(&[[2560, 1440]], &[[1366, 768]]),
            ],
            primary: 1,
            generation: 1,
            ..DisplayLists::default()
        });
        rows.swap_displays(&mut lists);
        assert!(lists.displays.is_empty(), "the old, empty lists come back");
        (rows, settings)
    }

    fn opened(rows: &Rows, settings: &Settings) -> SettingsScreen {
        let mut screen = SettingsScreen::new(&rows.specs(settings), SECTIONS);
        rows.refresh(&mut screen, settings);
        screen
    }

    fn dropdown(screen: &SettingsScreen, row: Row) -> (usize, usize) {
        match screen.widget(index(row)) {
            Some(RowWidget::Dropdown(d)) => (d.count(), d.selected()),
            Some(RowWidget::Segmented(d)) => (d.count(), d.selected()),
            other => panic!("{row:?} is {other:?}"),
        }
    }

    #[test]
    fn the_screen_mode_row_sets_the_mode_and_warns_outside_fullscreen() {
        let (rows, mut s) = rows();
        assert_eq!(Row::ScreenMode.section(), section::LAYOUT);
        for (i, mode) in WindowMode::ALL.iter().enumerate() {
            rows.apply(&mut s, index(Row::ScreenMode), RowValue::Choice(i));
            assert_eq!(s.window.mode, *mode);
            let screen = opened(&rows, &s);
            assert_eq!(dropdown(&screen, Row::ScreenMode), (3, i));
            assert_eq!(
                screen.is_hidden(index(Row::NotFullscreenNote)),
                *mode == WindowMode::Fullscreen
            );
            assert!(!screen.is_hidden(index(Row::ScreenMode)));
        }
        rows.apply(&mut s, index(Row::ScreenMode), RowValue::Choice(3));
        assert_eq!(s.window.mode, WindowMode::Fullscreen);
    }

    #[test]
    fn the_windows_key_row_shows_on_windows_and_linux() {
        let (rows, s) = rows();
        let screen = opened(&rows, &s);
        assert_eq!(
            screen.is_hidden(index(Row::DisableWinKey)),
            !cfg!(any(windows, target_os = "linux"))
        );
        // Linux says what it blocks: every shortcut of the desktop.
        let label = Row::DisableWinKey.label_key();
        assert_eq!(
            label == "settings-gameplay-disable-shortcuts",
            !cfg!(windows),
            "{label}"
        );
    }

    #[test]
    fn the_minimise_row_shows_in_fullscreen_only_and_sets_the_setting() {
        let (rows, mut s) = rows();
        for mode in WindowMode::ALL {
            s.window.mode = mode;
            let screen = opened(&rows, &s);
            assert_eq!(
                screen.is_hidden(index(Row::MinimiseOnFocusLoss)),
                mode != WindowMode::Fullscreen,
                "{mode:?}"
            );
        }
        assert!(s.window.minimise_on_focus_loss);
        rows.apply(
            &mut s,
            index(Row::MinimiseOnFocusLoss),
            RowValue::Toggle(false),
        );
        assert!(!s.window.minimise_on_focus_loss);
    }

    #[test]
    fn a_picked_windowed_size_is_fitted_and_centred() {
        let (mut rows, mut s) = with_displays();
        rows.set_title_bar(30);
        s.window.display = 0;
        s.window.mode = WindowMode::Windowed;
        // 1920×1080 on a 1920×1080 display: cut below the title bar, at its bottom.
        rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(0));
        assert_eq!(s.window.windowed_size, [1920, 1050]);
        assert_eq!(s.window.windowed_position, [0.0, 1.0]);
        // 1366×768 fits: centred.
        rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(1));
        assert_eq!(s.window.windowed_size, [1366, 768]);
        assert_eq!(s.window.windowed_position, [0.5, 0.5]);
        // The size in force picked again keeps a place the player gave the window, as
        // lazer's handler only runs on a new size.
        s.window.windowed_position = [0.1, 0.2];
        rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(1));
        assert_eq!(s.window.windowed_position, [0.1, 0.2]);
    }

    #[test]
    fn the_grid_rows_follow_the_snap_and_the_reset_is_a_hold() {
        let (rows, mut s) = rows();
        assert!(s.general.toolbar_grid_snap);
        assert!(!opened(&rows, &s).is_hidden(index(Row::ToolbarGridSize)));
        rows.apply(&mut s, index(Row::ToolbarGridSnap), RowValue::Toggle(false));
        assert!(!s.general.toolbar_grid_snap);
        assert!(opened(&rows, &s).is_hidden(index(Row::ToolbarGridSize)));
        // The step is whole units within 4 to 64.
        for (value, want) in [(24.4, 24.0), (1.0, 4.0), (500.0, 64.0)] {
            rows.apply(&mut s, index(Row::ToolbarGridSize), RowValue::Slider(value));
            assert_eq!(s.general.toolbar_grid_size, want);
        }
        let specs = rows.specs(&s);
        assert_eq!(specs[index(Row::ToolbarResetLayout)].kind, RowKind::Hold);
        assert!(!Row::ToolbarResetLayout.pinnable());
        assert_eq!(
            Row::ToolbarGridSnap.group(),
            "settings-group-toolbar-layout"
        );
    }

    #[test]
    fn display_and_resolution_rows_hide_until_the_first_list() {
        let (rows, s) = rows();
        let screen = opened(&rows, &s);
        for row in [Row::Display, Row::FullscreenSize, Row::WindowedSize] {
            assert!(screen.is_hidden(index(row)), "{row:?}");
        }
    }

    #[test]
    fn resolution_rows_show_in_their_mode_as_in_lazer() {
        let (rows, mut s) = with_displays();
        s.window.display = 0;
        s.window.mode = WindowMode::Fullscreen;
        let shown = |s: &Settings| {
            let screen = opened(&rows, s);
            [Row::Display, Row::FullscreenSize, Row::WindowedSize]
                .map(|row| !screen.is_hidden(index(row)))
        };
        assert_eq!(shown(&s), [true, true, false]);
        s.window.mode = WindowMode::Windowed;
        assert_eq!(shown(&s), [true, false, true]);
        s.window.mode = WindowMode::Borderless;
        assert_eq!(shown(&s), [true, false, false]);
        // The second display lists one windowed size: nothing to choose.
        s.window.display = 1;
        s.window.mode = WindowMode::Windowed;
        assert_eq!(shown(&s), [true, false, false]);
        s.window.mode = WindowMode::Fullscreen;
        assert_eq!(shown(&s), [true, true, false]);
    }

    #[test]
    fn the_player_size_row_follows_the_player_and_hides_when_it_is_off() {
        let (rows, mut s) = rows();
        // The size slider sits right after the player's view row, in steps of 5 %.
        assert_eq!(
            index(Row::ToolbarPlayerScale),
            index(Row::ToolbarPlayer) + 1
        );
        assert_eq!(
            rows.specs(&s)[index(Row::ToolbarPlayerScale)].kind,
            RowKind::Slider {
                min: 75.0,
                max: 150.0,
                step: 5.0,
                value: 100.0
            }
        );
        for player in [
            ToolbarPlayer::Pill,
            ToolbarPlayer::Button,
            ToolbarPlayer::Off,
        ] {
            s.general.toolbar_player = player;
            let screen = opened(&rows, &s);
            assert_eq!(
                screen.is_hidden(index(Row::ToolbarPlayerScale)),
                player == ToolbarPlayer::Off,
                "{player:?}"
            );
        }
        // The slider writes the multiplier, within its range.
        for (value, want) in [(120.0, 1.2), (60.0, 0.75), (500.0, 1.5)] {
            rows.apply(
                &mut s,
                index(Row::ToolbarPlayerScale),
                RowValue::Slider(value),
            );
            assert!(
                (s.general.toolbar_player_scale - want).abs() < 1e-9,
                "{value}"
            );
        }
        // The choice row lists the pill first and "off" last.
        rows.apply(&mut s, index(Row::ToolbarPlayer), RowValue::Choice(2));
        assert_eq!(s.general.toolbar_player, ToolbarPlayer::Off);
        rows.apply(&mut s, index(Row::ToolbarPlayer), RowValue::Choice(0));
        assert_eq!(s.general.toolbar_player, ToolbarPlayer::Pill);
    }

    #[test]
    fn one_display_hides_the_display_row() {
        let (mut rows, s) = rows();
        let mut lists = Box::new(DisplayLists {
            displays: vec![sizes(&[[1920, 1080]], &[[1366, 768]])],
            primary: 0,
            generation: 1,
            ..DisplayLists::default()
        });
        rows.swap_displays(&mut lists);
        let screen = opened(&rows, &s);
        assert!(screen.is_hidden(index(Row::Display)));
        assert!(!screen.is_hidden(index(Row::FullscreenSize)));
    }

    #[test]
    fn the_windows_own_size_does_not_count_to_show_the_windowed_row() {
        let (mut rows, mut s) = rows();
        let mut custom = sizes(&[[1920, 1080]], &[[1920, 1080], [1366, 768]]);
        custom.custom_windowed = true;
        let mut lists = Box::new(DisplayLists {
            displays: vec![custom],
            primary: 0,
            generation: 1,
            ..DisplayLists::default()
        });
        rows.swap_displays(&mut lists);
        s.window.mode = WindowMode::Windowed;
        let screen = opened(&rows, &s);
        assert!(screen.is_hidden(index(Row::WindowedSize)));
        assert_eq!(rows.display_generation(), 1);
    }

    #[test]
    fn display_and_size_choices_follow_the_display_shown() {
        let (rows, mut s) = with_displays();
        // A display that is gone shows as the primary one and stays saved.
        s.window.display = 7;
        let screen = opened(&rows, &s);
        assert_eq!(dropdown(&screen, Row::Display), (2, 1));
        assert_eq!(dropdown(&screen, Row::FullscreenSize), (2, 0));
        rows.apply(&mut s, index(Row::FullscreenSize), RowValue::Choice(1));
        assert_eq!(s.window.fullscreen_size, Some([2560, 1440]));
        assert_eq!(s.window.display, 7);

        rows.apply(&mut s, index(Row::Display), RowValue::Choice(0));
        assert_eq!(s.window.display, 0);
        // 2560x1440 is not a mode of display 0: shown as the default, kept.
        assert_eq!(dropdown(&opened(&rows, &s), Row::FullscreenSize), (3, 0));
        assert_eq!(s.window.fullscreen_size, Some([2560, 1440]));
        rows.apply(&mut s, index(Row::FullscreenSize), RowValue::Choice(2));
        assert_eq!(s.window.fullscreen_size, Some([1280, 720]));
        rows.apply(&mut s, index(Row::FullscreenSize), RowValue::Choice(0));
        assert_eq!(s.window.fullscreen_size, None);
        rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(1));
        assert_eq!(s.window.windowed_size, [1366, 768]);
        assert_eq!(dropdown(&opened(&rows, &s), Row::WindowedSize), (2, 1));
        // Out of range: nothing changes.
        rows.apply(&mut s, index(Row::Display), RowValue::Choice(2));
        rows.apply(&mut s, index(Row::WindowedSize), RowValue::Choice(9));
        assert_eq!((s.window.display, s.window.windowed_size), (0, [1366, 768]));
    }

    #[test]
    fn the_screenshot_format_and_quality_rows_edit_the_settings() {
        let (rows, mut s) = rows();
        assert_eq!(Row::ScreenshotFormat.section(), section::KEYS);
        assert_eq!(Row::ScreenshotQuality.section(), section::KEYS);
        assert_eq!(s.general.screenshot_format, ScreenshotFormat::Jpeg);
        rows.apply(&mut s, index(Row::ScreenshotFormat), RowValue::Choice(1));
        assert_eq!(s.general.screenshot_format, ScreenshotFormat::Png);
        rows.apply(&mut s, index(Row::ScreenshotFormat), RowValue::Choice(9));
        assert_eq!(s.general.screenshot_format, ScreenshotFormat::Png);
        assert_eq!(s.general.screenshot_quality, 90);
        rows.apply(
            &mut s,
            index(Row::ScreenshotQuality),
            RowValue::Slider(55.4),
        );
        assert_eq!(s.general.screenshot_quality, 55);
        rows.apply(
            &mut s,
            index(Row::ScreenshotQuality),
            RowValue::Slider(500.0),
        );
        assert_eq!(s.general.screenshot_quality, 100);
        rows.apply(
            &mut s,
            index(Row::ScreenshotQuality),
            RowValue::Slider(-4.0),
        );
        assert_eq!(s.general.screenshot_quality, 1);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::ScreenshotQuality)].kind),
            RowKind::Slider {
                min: 1.0,
                max: 100.0,
                step: 1.0,
                value: 1.0
            }
        );
    }

    #[test]
    fn refresh_updates_the_resolution_options_for_another_display() {
        let (rows, mut s) = with_displays();
        s.window.display = 0;
        let mut screen = opened(&rows, &s);
        assert_eq!(dropdown(&screen, Row::FullscreenSize), (3, 0));
        s.window.display = 1;
        rows.refresh(&mut screen, &s);
        assert_eq!(dropdown(&screen, Row::FullscreenSize), (2, 0));
    }

    #[test]
    fn the_search_finds_rows_by_their_names_in_both_languages() {
        let localizer = Localizer::builtin().unwrap();
        let row = index(Row::Skin);
        let english_ui = Rows::search_texts(&localizer);
        assert!(english_ui[row].contains("skin"));
        assert!(english_ui[row].contains("\u{441}\u{43a}\u{438}\u{43d}"));
        localizer.set_language("ru").unwrap();
        let russian_ui = Rows::search_texts(&localizer);
        assert!(russian_ui[row].contains("skin"));
        assert!(russian_ui[row].contains("\u{441}\u{43a}\u{438}\u{43d}"));
    }

    #[test]
    fn screen_mode_options_are_labelled() {
        let (rows, _) = rows();
        let localizer = Localizer::builtin().unwrap();
        let labels = rows.labels(&localizer);
        let mode = &labels.rows[index(Row::ScreenMode)];
        assert_eq!(mode.options, ["Windowed", "Borderless", "Fullscreen"]);
        assert!(
            labels.rows[index(Row::NotFullscreenNote)]
                .label
                .contains("latency")
        );
        assert_eq!(labels.rows[index(Row::FullscreenSize)].label, "Resolution");
        assert_eq!(labels.sections[section::LAYOUT], "Layout");
    }

    #[test]
    fn specs_show_the_settings() {
        let mut settings = Settings::default();
        settings.audio.music_volume = 0.35;
        settings.timing.global_offset_ms = -12.0;
        settings.gameplay.mouse_buttons = false;
        let rows = Rows::new(&settings);
        let specs = rows.specs(&settings);
        assert_eq!(
            specs.len(),
            super::super::sounds_page::FIRST + super::super::sounds_page::COUNT
        );
        assert!(matches!(
            choice_kind(specs[index(Row::MusicVolume)].kind),
            RowKind::Slider { value, max, .. } if value == 35.0 && max == 100.0
        ));
        assert!(matches!(
            choice_kind(specs[index(Row::GlobalOffset)].kind),
            RowKind::Slider { value, min, max, .. } if value == -12.0 && min == -500.0 && max == 500.0
        ));
        assert_eq!(
            choice_kind(specs[index(Row::MouseButtons)].kind),
            RowKind::Toggle { value: false }
        );
        for (row, value) in [
            (Row::SnakingIn, false),
            (Row::SnakingOut, false),
            (Row::HitLighting, true),
            (Row::ComboBursts, true),
            (Row::KeyOverlay, false),
            (Row::HudAnimations, true),
            (Row::RestartAnimation, true),
            (Row::Intro, true),
            (Row::IntroVoice, true),
            (Row::DiscordPresence, true),
            (Row::FileAssociations, false),
            (Row::Effects, true),
            (Row::AlwaysPlayFirstComboBreak, true),
            (Row::WarningArrows, true),
            (Row::SkipBreaks, false),
            (Row::Practice, true),
            (Row::Countdown, true),
            (Row::ServiceSounds, true),
            (Row::DisableWinKey, true),
            (Row::CursorTrail, true),
            (Row::CursorRipple, false),
            (Row::AutoCursorSize, false),
        ] {
            assert_eq!(
                choice_kind(specs[index(row)].kind),
                RowKind::Toggle { value },
                "{row:?}"
            );
        }
        assert_eq!(
            choice_kind(specs[index(Row::PositionalHitsoundsLevel)].kind),
            RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 20.0
            }
        );
        assert_eq!(
            Row::ALL[index(Row::HitsoundDelay) + 1],
            Row::PositionalHitsoundsLevel
        );
        assert_eq!(Row::PositionalHitsoundsLevel.section(), section::AUDIO);
        assert_eq!(
            choice_kind(specs[index(Row::CursorSize)].kind),
            RowKind::Slider {
                min: 0.1,
                max: 2.0,
                step: 0.01,
                value: 1.0
            }
        );
        assert!(
            specs
                .iter()
                .all(|s| s.section < SECTIONS
                    || slam_ui::settings_screen::is_page_section(s.section))
        );
    }

    #[test]
    fn only_the_video_driver_renderer_and_intro_rows_wait_for_a_restart() {
        for row in Row::ALL {
            let waits = matches!(
                row,
                Row::VideoDriver | Row::Renderer | Row::Intro | Row::IntroVoice
            );
            assert_eq!(row.restart_required(), waits, "{row:?}");
        }
        let (rows, s) = rows();
        assert!(rows.specs(&s)[index(Row::VideoDriver)].restart_required);
        assert!(rows.specs(&s)[index(Row::Renderer)].restart_required);
    }

    #[test]
    fn the_video_driver_row_shows_on_linux_only() {
        let (rows, s) = rows();
        let screen = opened(&rows, &s);
        assert_eq!(
            screen.is_hidden(index(Row::VideoDriver)),
            !cfg!(target_os = "linux")
        );
        assert_eq!(Row::VideoDriver.section(), Row::ScreenMode.section());
    }

    #[test]
    fn picking_a_video_driver_updates_the_settings_and_labels_the_options() {
        let (rows, mut s) = rows();
        assert_eq!(dropdown(&opened(&rows, &s), Row::VideoDriver), (3, 0));
        for (i, driver) in VideoDriver::ALL.iter().enumerate() {
            rows.apply(&mut s, index(Row::VideoDriver), RowValue::Choice(i));
            assert_eq!(s.window.video_driver, *driver);
            assert_eq!(dropdown(&opened(&rows, &s), Row::VideoDriver), (3, i));
        }
        let localizer = Localizer::builtin().unwrap();
        let labels = rows.labels(&localizer);
        let row = &labels.rows[index(Row::VideoDriver)];
        assert_eq!(row.label, "Video driver (Linux)");
        assert_eq!(row.options, ["Auto", "Wayland", "X11"]);
    }

    #[test]
    fn the_renderer_row_shows_on_windows_only() {
        let (rows, s) = rows();
        let screen = opened(&rows, &s);
        assert_eq!(screen.is_hidden(index(Row::Renderer)), !cfg!(windows));
        assert_eq!(Row::Renderer.section(), Row::ScreenMode.section());
    }

    #[test]
    fn picking_a_renderer_updates_the_settings_and_labels_the_options() {
        let (rows, mut s) = rows();
        assert_eq!(dropdown(&opened(&rows, &s), Row::Renderer), (2, 0));
        for (i, renderer) in RendererChoice::ALL.iter().enumerate() {
            rows.apply(&mut s, index(Row::Renderer), RowValue::Choice(i));
            assert_eq!(s.window.renderer, *renderer);
            assert_eq!(dropdown(&opened(&rows, &s), Row::Renderer), (2, i));
        }
        let localizer = Localizer::builtin().unwrap();
        let labels = rows.labels(&localizer);
        let row = &labels.rows[index(Row::Renderer)];
        assert_eq!(row.label, "Renderer (Windows)");
        assert_eq!(row.options, ["OpenGL", "Direct3D 11"]);
    }

    #[test]
    fn the_device_choice_follows_a_new_list() {
        let mut s = Settings::default();
        s.audio.device = Some("hdmi".into());
        let mut rows = Rows::new(&s);
        assert_eq!(rows.device_choice(&s), (2, 1), "saved, not listed yet");
        rows.set_devices(
            vec![device("usb", "USB"), device("hdmi", "HDMI")],
            s.audio.device.as_deref(),
        );
        assert_eq!(rows.device_choice(&s), (3, 2));
        assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 2));
        s.audio.device = None;
        assert_eq!(rows.device_choice(&s), (3, 0));
    }

    fn device(id: &str, name: &str) -> DeviceInfo {
        DeviceInfo {
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn the_device_row_offers_the_default_then_the_listed_devices_and_sets_the_id() {
        let mut s = Settings::default();
        assert_eq!(Row::Device.section(), section::AUDIO);
        assert_eq!(Row::ALL[index(Row::Backend) + 1], Row::Device);
        let mut rows = Rows::new(&s);
        rows.set_devices(
            vec![device("alsa_output.usb", "USB DAC"), device("hdmi", "HDMI")],
            s.audio.device.as_deref(),
        );
        // No device in the file follows the system default.
        assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 0));
        let labels = rows.labels(&Localizer::builtin().unwrap());
        assert_eq!(
            labels.rows[index(Row::Device)].options,
            ["Default", "USB DAC", "HDMI"]
        );
        rows.apply(&mut s, index(Row::Device), RowValue::Choice(2));
        assert_eq!(s.audio.device.as_deref(), Some("hdmi"));
        assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 2));
        rows.apply(&mut s, index(Row::Device), RowValue::Choice(0));
        assert_eq!(s.audio.device, None);
    }

    #[test]
    fn a_saved_device_the_backend_does_not_list_stays_offered_as_unavailable() {
        let mut s = Settings::default();
        s.audio.device = Some("unplugged".into());
        let mut rows = Rows::new(&s);
        rows.set_devices(vec![device("hdmi", "HDMI")], s.audio.device.as_deref());
        assert_eq!(dropdown(&opened(&rows, &s), Row::Device), (3, 2));
        let labels = rows.labels(&Localizer::builtin().unwrap());
        let options = &labels.rows[index(Row::Device)].options;
        assert_eq!(options[1], "HDMI");
        assert!(options[2].contains("unplugged"), "{options:?}");
        assert_ne!(options[2], "unplugged", "marked as unavailable");
        // Picking it again keeps it saved.
        let mut applied = s.clone();
        applied.audio.device = None;
        rows.apply(&mut applied, index(Row::Device), RowValue::Choice(2));
        assert_eq!(applied.audio.device.as_deref(), Some("unplugged"));
        // Listed under its id, it is not offered twice.
        let mut listed = Rows::new(&s);
        listed.set_devices(vec![device("unplugged", "Back")], s.audio.device.as_deref());
        assert_eq!(dropdown(&opened(&listed, &s), Row::Device), (2, 1));
    }

    #[test]
    fn the_language_row_lists_languages_by_their_own_names_and_sets_the_tag() {
        let (rows, mut s) = rows();
        assert_eq!(Row::Language.section(), section::LAYOUT);
        assert_eq!(Row::ALL[index(Row::Language) + 1], Row::ScreenMode);
        // No language in the file is English.
        assert_eq!(dropdown(&opened(&rows, &s), Row::Language), (2, 0));
        rows.apply(&mut s, index(Row::Language), RowValue::Choice(1));
        assert_eq!(s.general.language.as_deref(), Some("ru"));
        assert_eq!(dropdown(&opened(&rows, &s), Row::Language), (2, 1));
        rows.apply(&mut s, index(Row::Language), RowValue::Choice(2));
        assert_eq!(s.general.language.as_deref(), Some("ru"));
        rows.apply(&mut s, index(Row::Language), RowValue::Choice(0));
        assert_eq!(s.general.language.as_deref(), Some("en"));

        let localizer = Localizer::builtin().unwrap();
        for _ in 0..2 {
            let labels = rows.labels(&localizer);
            assert_eq!(
                labels.rows[index(Row::Language)].options,
                ["English", "Русский"]
            );
            localizer.set_language("ru").unwrap();
        }
    }

    #[test]
    fn the_interface_rows_edit_their_settings() {
        let (rows, mut s) = rows();
        let specs = rows.specs(&s);
        assert_eq!(Row::ColourScheme.section(), section::DESIGN);
        assert_eq!(Row::Design.section(), section::LAYOUT);
        assert!(Row::Design.pinnable());
        assert_eq!(
            choice_kind(specs[index(Row::Design)].kind),
            RowKind::NavTo {
                page: slam_ui::settings_screen::DESIGN_SECTION,
            }
        );
        assert_eq!(Row::MenuSounds.section(), section::SOUNDS);
        assert!(Row::Sounds.pinnable());
        assert!(!Row::MenuSoundsReset.pinnable());
        assert_eq!(
            choice_kind(specs[index(Row::MenuScale)].kind),
            RowKind::Slider {
                min: 75.0,
                max: 150.0,
                step: 5.0,
                value: 100.0
            }
        );
        assert_eq!(
            choice_kind(specs[index(Row::ColourScheme)].kind),
            RowKind::Dropdown {
                options: ColourScheme::ALL.len(),
                selected: 0
            }
        );
        rows.apply(&mut s, index(Row::ColourScheme), RowValue::Choice(5));
        assert_eq!(s.general.colour_scheme, ColourScheme::Mono);
        rows.apply(&mut s, index(Row::ColourScheme), RowValue::Choice(99));
        assert_eq!(s.general.colour_scheme, ColourScheme::Mono);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::VolumeOverlay)].kind),
            RowKind::Dropdown {
                options: 2,
                selected: 0
            }
        );
        rows.apply(&mut s, index(Row::VolumeOverlay), RowValue::Choice(1));
        assert_eq!(s.general.volume_overlay, OverlayStyle::Pill);
        rows.apply(&mut s, index(Row::VolumeOverlay), RowValue::Choice(9));
        assert_eq!(s.general.volume_overlay, OverlayStyle::Pill);
        rows.apply(&mut s, index(Row::MenuScale), RowValue::Slider(125.0));
        rows.apply(&mut s, index(Row::GameScale), RowValue::Slider(10.0));
        assert_eq!(s.general.menu_scale, 1.25);
        assert_eq!(s.general.game_scale, 0.75);
        rows.apply(&mut s, index(Row::BreakDisplay), RowValue::Choice(1));
        assert_eq!(s.gameplay.break_display, BreakDisplay::Slam);
        rows.apply(&mut s, index(Row::Rules), RowValue::Choice(1));
        assert_eq!(s.gameplay.rules, RulesProfile::Stable);
        assert_eq!(Row::Rules.section(), Row::Dim.section());
        rows.apply(&mut s, index(Row::PauseMenuStyle), RowValue::Choice(2));
        assert_eq!(s.gameplay.pause_menu_style, PauseMenuStyle::Stable);
        rows.apply(&mut s, index(Row::SkipButton), RowValue::Choice(1));
        assert_eq!(s.gameplay.skip_button, SkipButtonStyle::Lazer);
        assert_eq!(s.general.results_style, ResultsStyle::Skin);
        rows.apply(&mut s, index(Row::ResultsStyle), RowValue::Choice(1));
        assert_eq!(s.general.results_style, ResultsStyle::Slam);
        assert_eq!(s.general.results_toolbar, ResultsToolbar::Auto);
        rows.apply(&mut s, index(Row::ResultsToolbar), RowValue::Choice(2));
        assert_eq!(s.general.results_toolbar, ResultsToolbar::Hidden);
        assert_eq!(s.general.menu_style, MenuStyle::Slam);
        rows.apply(&mut s, index(Row::MenuStyle), RowValue::Choice(1));
        assert_eq!(s.general.menu_style, MenuStyle::Stable);
        rows.apply(&mut s, index(Row::PauseMenuScale), RowValue::Slider(150.0));
        assert_eq!(s.gameplay.pause_menu_scale, 1.5);
        assert_eq!(s.general.animations, Animations::Full);
        rows.apply(&mut s, index(Row::Animations), RowValue::Choice(2));
        assert_eq!(s.general.animations, Animations::Off);
        rows.apply(&mut s, index(Row::Animations), RowValue::Choice(9));
        assert_eq!(s.general.animations, Animations::Off);
        rows.apply(&mut s, index(Row::Animations), RowValue::Choice(1));
        assert_eq!(s.general.animations, Animations::Reduced);
        assert!(matches!(
            choice_kind(rows.specs(&s)[index(Row::AnimationSpeed)].kind),
            RowKind::Slider { value, min, max, step } if value == 100.0 && min == 50.0 && max == 200.0 && step == 5.0
        ));
        rows.apply(&mut s, index(Row::AnimationSpeed), RowValue::Slider(150.0));
        assert_eq!(s.general.animation_speed, 1.5);
        rows.apply(&mut s, index(Row::AnimationSpeed), RowValue::Slider(10.0));
        assert_eq!(s.general.animation_speed, 0.5);
        rows.apply(&mut s, index(Row::AnimationSpeed), RowValue::Slider(999.0));
        assert_eq!(s.general.animation_speed, 2.0);
        assert_eq!(Row::AnimationSpeed.section(), Row::Animations.section());
        assert_eq!(Row::ShowHotkeyHints.section(), Row::Animations.section());
        assert!(s.general.show_hotkey_hints);
        rows.apply(&mut s, index(Row::ShowHotkeyHints), RowValue::Toggle(false));
        assert!(!s.general.show_hotkey_hints);
        assert!(s.gameplay.player_loader);
        rows.apply(&mut s, index(Row::PlayerLoader), RowValue::Toggle(false));
        assert!(!s.gameplay.player_loader);
        assert_eq!(Row::PlayerLoader.section(), Row::Dim.section());
        assert_eq!(Row::Animations.section(), section::DESIGN);
        assert!(matches!(
            choice_kind(rows.specs(&s)[index(Row::Animations)].kind),
            RowKind::Dropdown { selected: 1, .. }
        ));
        rows.apply(&mut s, index(Row::MenuCursor), RowValue::Choice(2));
        assert_eq!(s.general.menu_cursor, CursorStyle::System);
        rows.apply(&mut s, index(Row::CursorStyle), RowValue::Choice(0));
        assert_eq!(s.gameplay.cursor_style, CursorStyle::Slam);
        rows.apply(&mut s, index(Row::CursorStyle), RowValue::Choice(7));
        assert_eq!(s.gameplay.cursor_style, CursorStyle::Slam);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::MenuCursor)].kind),
            RowKind::Dropdown {
                options: 3,
                selected: 2
            }
        );
        rows.apply(&mut s, index(Row::MenuBackground), RowValue::Choice(2));
        assert_eq!(s.general.menu_background, MenuBackground::None);
        rows.apply(&mut s, index(Row::MenuSounds), RowValue::Choice(1));
        assert_eq!(s.audio.menu_sounds, MenuSounds::Skin);
        let specs = rows.specs(&s);
        assert!(!specs[index(Row::MenuScale)].restart_required);
        assert!(matches!(
            choice_kind(specs[index(Row::MenuScale)].kind),
            RowKind::Slider { value, .. } if value == 125.0
        ));
    }

    #[test]
    fn apply_maps_values_back_to_the_settings() {
        let (rows, mut s) = rows();
        rows.apply(&mut s, index(Row::MasterVolume), RowValue::Slider(30.0));
        rows.apply(&mut s, index(Row::Dim), RowValue::Slider(7.0));
        rows.apply(&mut s, index(Row::GlobalOffset), RowValue::Slider(-3.0));
        rows.apply(&mut s, index(Row::BeatmapSkins), RowValue::Toggle(false));
        rows.apply(
            &mut s,
            index(Row::BeatmapSkinOverProfile),
            RowValue::Toggle(true),
        );
        rows.apply(&mut s, index(Row::BeatmapColours), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::SnakingIn), RowValue::Toggle(true));
        rows.apply(&mut s, index(Row::SnakingOut), RowValue::Toggle(true));
        rows.apply(&mut s, index(Row::HitLighting), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::ComboBursts), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::KeyOverlay), RowValue::Toggle(true));
        rows.apply(&mut s, index(Row::KeyOverlayAnimation), RowValue::Choice(3));
        rows.apply(&mut s, index(Row::HudAnimations), RowValue::Toggle(false));
        rows.apply(
            &mut s,
            index(Row::RestartAnimation),
            RowValue::Toggle(false),
        );
        rows.apply(&mut s, index(Row::Intro), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::IntroVoice), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::CursorTrail), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::CursorRipple), RowValue::Toggle(true));
        rows.apply(
            &mut s,
            index(Row::BeatmapHitsounds),
            RowValue::Toggle(false),
        );
        rows.apply(
            &mut s,
            index(Row::AlwaysPlayFirstComboBreak),
            RowValue::Toggle(false),
        );
        rows.apply(&mut s, index(Row::DisableWinKey), RowValue::Toggle(false));
        rows.apply(
            &mut s,
            index(Row::CursorSize),
            RowValue::Slider(0.7000000000000001),
        );
        assert_eq!(s.gameplay.cursor_size, 0.7);
        rows.apply(&mut s, index(Row::CursorSize), RowValue::Slider(0.0));
        assert_eq!(s.gameplay.cursor_size, 0.1);
        rows.apply(
            &mut s,
            index(Row::PositionalHitsoundsLevel),
            RowValue::Slider(35.0),
        );
        assert_eq!(s.audio.positional_hitsounds_level, 0.35);
        rows.apply(
            &mut s,
            index(Row::PositionalHitsoundsLevel),
            RowValue::Slider(400.0),
        );
        assert_eq!(s.audio.positional_hitsounds_level, 1.0);
        rows.apply(&mut s, index(Row::AutoCursorSize), RowValue::Toggle(true));
        assert!(s.gameplay.auto_cursor_size);
        // Gamma (ADR-0246): to two decimals, within its range.
        rows.apply(
            &mut s,
            index(Row::Gamma),
            RowValue::Slider(1.2500000000000002),
        );
        assert_eq!(s.gameplay.gamma, 1.25);
        rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(9.0));
        assert_eq!(s.gameplay.gamma, 2.0);
        rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(0.1));
        assert_eq!(s.gameplay.gamma, 0.5);
        // The extended gamma lets it up to 10; switched off, it comes back to 2 (ADR-0249).
        assert!(!s.gameplay.extended_gamma, "off by default");
        rows.apply(&mut s, index(Row::ExtendedGamma), RowValue::Toggle(true));
        rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(7.5));
        assert_eq!(s.gameplay.gamma, 7.5);
        rows.apply(&mut s, index(Row::Gamma), RowValue::Slider(40.0));
        assert_eq!(s.gameplay.gamma, 10.0);
        rows.apply(&mut s, index(Row::ExtendedGamma), RowValue::Toggle(false));
        assert_eq!(s.gameplay.gamma, 2.0);
        // 0.3 and 0.07 exactly as typed, not 0.30000000000000004.
        assert_eq!(s.audio.master_volume, 0.3);
        assert_eq!(s.gameplay.dim, 0.07);
        assert_eq!(s.timing.global_offset_ms, -3.0);
        assert!(!s.gameplay.beatmap_skins);
        assert!(s.gameplay.beatmap_skin_over_profile);
        assert!(!s.gameplay.beatmap_colours);
        assert!(s.gameplay.snaking_in);
        assert!(s.gameplay.snaking_out);
        assert!(!s.gameplay.hit_lighting);
        assert!(s.gameplay.key_overlay);
        assert_eq!(s.gameplay.key_overlay_animation, KeyOverlayAnimation::Lazer);
        assert!(!s.gameplay.hud_animations);
        assert!(!s.gameplay.restart_animation);
        assert!(!s.general.intro && !s.general.intro_voice);
        assert!(!s.gameplay.cursor_trail);
        assert!(s.gameplay.cursor_ripple);
        assert!(!s.gameplay.beatmap_hitsounds);
        assert!(!s.gameplay.always_play_first_combo_break);
        assert!(!s.gameplay.disable_win_key);
        rows.apply(&mut s, index(Row::ShowFps), RowValue::Toggle(true));
        assert!(s.frame.show_fps);
        // The rate sliders give hertz; 0 is unlimited.
        rows.apply(&mut s, index(Row::MenuDrawHz), RowValue::Slider(0.0));
        rows.apply(&mut s, index(Row::DrawHz), RowValue::Slider(60.0));
        assert_eq!(s.frame.menu_draw, DrawRate::Unlimited);
        assert_eq!(s.frame.draw, DrawRate::Hz(60.0));
        rows.apply(&mut s, index(Row::BufferFrames), RowValue::Choice(0));
        assert_eq!(s.audio.buffer_frames, 64);
        rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(2000.0));
        assert_eq!(s.frame.update_hz, 2000.0);
        rows.apply(&mut s, index(Row::Backend), RowValue::Choice(0));
        assert_eq!(s.audio.backend, None);
    }

    #[test]
    fn apply_ignores_wrong_kinds_and_out_of_range_indices() {
        let (rows, mut s) = rows();
        let before = s.clone();
        rows.apply(&mut s, index(Row::MasterVolume), RowValue::Toggle(true));
        rows.apply(&mut s, index(Row::DrawHz), RowValue::Choice(999));
        rows.apply(&mut s, index(Row::UpdateHz), RowValue::Choice(1));
        rows.apply(&mut s, 999, RowValue::Slider(1.0));
        assert_eq!(s, before);
    }

    #[test]
    fn a_selection_round_trips_through_the_options() {
        let (rows, s) = rows();
        for row in [Row::Backend, Row::Device, Row::BufferFrames] {
            let RowKind::Dropdown { options, selected } =
                choice_kind(rows.specs(&s)[index(row)].kind)
            else {
                panic!("{row:?} is a dropdown");
            };
            let mut applied = Settings::default();
            // Another value first, so that applying the selected one is a change back.
            applied.audio.buffer_frames = 1;
            applied.audio.backend = Some("other".into());
            applied.audio.device = Some("other".into());
            rows.apply(&mut applied, index(row), RowValue::Choice(selected));
            assert!(selected < options);
            let again = choice_kind(rows.specs(&applied)[index(row)].kind);
            assert_eq!(again, RowKind::Dropdown { options, selected }, "{row:?}");
        }
    }

    #[test]
    fn the_rate_rows_are_sliders_and_take_custom_values_validated() {
        let (rows, mut s) = rows();
        let kind = |rows: &Rows, s: &Settings, row| rows.specs(s)[index(row)].kind;
        let RowKind::Rate { scale, value } = kind(&rows, &s, Row::DrawHz) else {
            panic!("the draw rate is a rate slider");
        };
        assert!(scale.unlimited);
        assert_eq!(value, rate_value(s.frame.draw));
        let RowKind::Rate { scale, .. } = kind(&rows, &s, Row::UpdateHz) else {
            panic!("the update rate is a rate slider");
        };
        assert!(!scale.unlimited, "the update rate has no unlimited end");
        // A custom value is taken as it is and shown again.
        rows.apply(&mut s, index(Row::DrawHz), RowValue::Slider(750.0));
        rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(1500.0));
        assert_eq!(s.frame.draw, DrawRate::Hz(750.0));
        assert_eq!(s.frame.update_hz, 1500.0);
        assert_eq!(
            kind(&rows, &s, Row::DrawHz),
            RowKind::Rate {
                scale: DRAW_SCALE,
                value: 750.0
            }
        );
        // Out of the limiter's range is refused; 0 is unlimited for a frame rate only.
        rows.apply(&mut s, index(Row::DrawHz), RowValue::Slider(9000.0));
        rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(0.0));
        rows.apply(&mut s, index(Row::UpdateHz), RowValue::Slider(9000.0));
        assert_eq!(s.frame.draw, DrawRate::Hz(750.0));
        assert_eq!(s.frame.update_hz, 1500.0);
        rows.apply(&mut s, index(Row::MenuDrawHz), RowValue::Slider(0.0));
        assert_eq!(s.frame.menu_draw, DrawRate::Unlimited);
        assert_eq!(
            rows.default_value(index(Row::DrawHz)),
            Some(RowValue::Slider(rate_value(Settings::default().frame.draw)))
        );
    }

    #[test]
    fn a_value_that_is_not_a_preset_is_offered_in_order() {
        let mut s = Settings::default();
        s.audio.buffer_frames = 300;
        s.frame.update_hz = 1500.0;
        s.frame.draw = DrawRate::Hz(100.0);
        s.audio.backend = Some("jack".into());
        let rows = Rows::new(&s);
        assert_eq!(rows.buffers, [64, 128, 256, 300, 512, 1024, 2048]);
        assert_eq!(rows.backends.last(), Some(&Some("jack".to_owned())));
        let specs = rows.specs(&s);
        assert!(matches!(
            choice_kind(specs[index(Row::BufferFrames)].kind),
            RowKind::Dropdown { selected: 3, .. }
        ));
    }

    fn with_skins(names: &[&str], saved: Option<&str>) -> (Rows, Settings) {
        let mut s = Settings::default();
        s.skin.name = saved.map(str::to_owned);
        let mut rows = Rows::new(&s);
        rows.skins = names.iter().map(|n| (*n).to_owned()).collect();
        (rows, s)
    }

    fn skin_selected(rows: &Rows, s: &Settings) -> (usize, usize) {
        match rows.specs(s)[index(Row::Skin)].kind {
            RowKind::Dropdown { options, selected } => (options, selected),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_layout_row_offers_the_builtins_then_own_layouts() {
        let (mut rows, mut s) = with_skins(&[], None);
        rows.set_layouts(vec![
            ("mine".into(), "Mine".into()),
            ("other".into(), "Other".into()),
        ]);
        assert_eq!(Row::HudLayout.section(), section::SKIN);
        assert_eq!(Row::HudLayouts.section(), section::SKIN);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::HudLayouts)].kind),
            RowKind::Button
        );
        // The default is the first built-in.
        assert_eq!(rows.layout_choice(&s), (4, 0));
        rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(1));
        assert_eq!(s.hud.layout, "builtin:skin");
        assert_eq!(rows.layout_choice(&s), (4, 1));
        rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(3));
        assert_eq!(s.hud.layout, "other");
        assert_eq!(rows.layout_choice(&s), (4, 3));
        // Out of range changes nothing.
        rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(9));
        assert_eq!(s.hud.layout, "other");
        // An id that is not listed shows as the stable layout and stays saved.
        s.hud.layout = "gone".into();
        assert_eq!(rows.layout_choice(&s), (4, 0));
        rows.apply(&mut s, index(Row::HudLayout), RowValue::Choice(1));
        assert_eq!(s.hud.layout, "builtin:skin");
    }

    #[test]
    fn the_meter_size_belongs_to_the_stable_layout() {
        let (rows, mut s) = with_skins(&[], None);
        let row = index(Row::HudMeterScale);
        rows.apply(&mut s, row, RowValue::Slider(130.0));
        assert_eq!(s.hud.stable_meter_scale, 1.3);
        assert_eq!(s.hud.meter_scale(), 1.3);
        rows.apply(&mut s, row, RowValue::Slider(900.0));
        assert_eq!(s.hud.stable_meter_scale, 2.0);
        // Another layout places its meters itself, and the size waits for the stable one.
        s.hud.layout = "builtin:skin".into();
        assert_eq!(s.hud.meter_scale(), 1.0);
        s.hud.layout = "builtin:stable".into();
        assert_eq!(s.hud.meter_scale(), 2.0);
    }

    #[test]
    fn the_profile_row_offers_none_and_the_profiles() {
        let (mut rows, mut s) = with_skins(&[], None);
        rows.set_profiles(vec!["Mine".into(), "Other".into()]);
        assert_eq!(Row::SkinProfile.section(), section::SKIN);
        assert_eq!(Row::SkinBuilder.section(), section::SKIN);
        assert_eq!(rows.profile_choice(&s), (3, 0));
        rows.apply(&mut s, index(Row::SkinProfile), RowValue::Choice(2));
        assert_eq!(s.skin.profile.as_deref(), Some("Other"));
        assert_eq!(rows.profile_choice(&s), (3, 2));
        rows.apply(&mut s, index(Row::SkinProfile), RowValue::Choice(9));
        assert_eq!(s.skin.profile.as_deref(), Some("Other"));
        rows.apply(&mut s, index(Row::SkinProfile), RowValue::Choice(0));
        assert_eq!(s.skin.profile, None);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::SkinBuilder)].kind),
            RowKind::Button
        );
        // A preset belongs to its skin: another skin drops it, the same one keeps it.
        let (rows, mut s) = with_skins(&["Alpha", "beta"], None);
        s.skin.profile = Some("Mine".into());
        rows.apply(&mut s, index(Row::Skin), RowValue::Choice(0));
        assert_eq!(s.skin.profile.as_deref(), Some("Mine"));
        rows.apply(&mut s, index(Row::Skin), RowValue::Choice(1));
        assert_eq!(s.skin.profile, None);
    }

    #[test]
    fn the_skin_row_offers_the_default_and_the_folders() {
        let (rows, mut s) = with_skins(&["Alpha", "beta"], None);
        assert_eq!(skin_selected(&rows, &s), (3, 0));
        assert_eq!(Row::Skin.section(), section::SKIN);
        assert!(!Row::Skin.restart_required());
        rows.apply(&mut s, index(Row::Skin), RowValue::Choice(2));
        assert_eq!(s.skin.name.as_deref(), Some("beta"));
        assert_eq!(skin_selected(&rows, &s), (3, 2));
        rows.apply(&mut s, index(Row::Skin), RowValue::Choice(99));
        assert_eq!(s.skin.name.as_deref(), Some("beta"));
        rows.apply(&mut s, index(Row::Skin), RowValue::Choice(0));
        assert_eq!(s.skin.name, None);
        // Case matters: the folder name is matched as saved.
        s.skin.name = Some("ALPHA".into());
        assert_eq!(skin_selected(&rows, &s), (3, 0));
    }

    #[test]
    fn a_missing_skin_shows_as_default_and_stays_saved() {
        let (rows, s) = with_skins(&["Alpha"], Some("Gone"));
        assert_eq!(skin_selected(&rows, &s), (2, 0));
        assert_eq!(s.skin.name.as_deref(), Some("Gone"));
        // No songs folder: only the default skin.
        let (rows, s) = with_skins(&[], Some("Gone"));
        assert_eq!(skin_selected(&rows, &s), (1, 0));
    }

    #[test]
    fn the_skin_options_are_labelled() {
        let (rows, _) = with_skins(&["Alpha"], None);
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.rows[index(Row::Skin)].label, "Skin");
        assert_eq!(labels.rows[index(Row::Skin)].options, ["Default", "Alpha"]);
        localizer.set_language("ru").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.rows[index(Row::Skin)].label, "Скин");
        assert_eq!(labels.rows[index(Row::Skin)].options[0], "Стандартный");
    }

    #[test]
    fn the_thumbnails_row_chooses_the_height_and_is_labelled_in_both_languages() {
        let (rows, mut s) = rows();
        let at = index(Row::SongSelectThumbnails);
        assert_eq!(at, index(Row::SongSelectDim) + 9);
        assert_eq!(s.song_select.thumbnails, Thumbnails::H128);
        assert_eq!(
            choice_kind(rows.specs(&s)[at].kind),
            RowKind::Dropdown {
                options: 4,
                selected: 2
            }
        );
        rows.apply(&mut s, at, RowValue::Choice(3));
        assert_eq!(s.song_select.thumbnails, Thumbnails::H256);
        rows.apply(&mut s, at, RowValue::Choice(0));
        assert_eq!(s.song_select.thumbnails, Thumbnails::Off);
        // Out of range changes nothing.
        rows.apply(&mut s, at, RowValue::Choice(9));
        assert_eq!(s.song_select.thumbnails, Thumbnails::Off);
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(
            labels.rows[at].options,
            ["Off", "64 px", "128 px", "256 px"]
        );
        localizer.set_language("ru").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.rows[at].options[0], "Выкл.");
        assert!(!labels.rows[at].label.is_empty());
    }

    #[test]
    fn the_thumbnail_style_row_follows_the_thumbnails_row_in_both_languages() {
        let (rows, mut s) = rows();
        let at = index(Row::SongSelectThumbnailStyle);
        assert_eq!(at, index(Row::SongSelectThumbnails) + 1);
        // The whole card's art is the default (ADR-0210); the cover on the left is the option.
        assert_eq!(s.song_select.thumbnail_style, ThumbnailStyle::Full);
        assert_eq!(
            choice_kind(rows.specs(&s)[at].kind),
            RowKind::Dropdown {
                options: 2,
                selected: 1
            }
        );
        rows.apply(&mut s, at, RowValue::Choice(0));
        assert_eq!(s.song_select.thumbnail_style, ThumbnailStyle::Left);
        rows.apply(&mut s, at, RowValue::Choice(7));
        assert_eq!(s.song_select.thumbnail_style, ThumbnailStyle::Left);
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        assert_eq!(
            rows.labels(&localizer).rows[at].options,
            ["Small, left", "Full plate"]
        );
        localizer.set_language("ru").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.rows[at].options[1], "На всю плашку");
        assert!(!labels.rows[at].label.is_empty());
    }

    #[test]
    fn the_mod_hotkeys_row_chooses_the_style_in_both_languages() {
        let (rows, mut s) = rows();
        let at = index(Row::SongSelectModHotkeys);
        assert_eq!(at, index(Row::SongSelectDifficultyInfo) + 1);
        assert_eq!(
            choice_kind(rows.specs(&s)[at].kind),
            RowKind::Dropdown {
                options: 2,
                selected: 0
            }
        );
        rows.apply(&mut s, at, RowValue::Choice(1));
        assert_eq!(s.song_select.mod_hotkeys, ModHotkeyStyle::Classic);
        rows.apply(&mut s, at, RowValue::Choice(5));
        assert_eq!(s.song_select.mod_hotkeys, ModHotkeyStyle::Classic);
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        assert_eq!(
            rows.labels(&localizer).rows[at].options,
            ["Sequential (lazer)", "Classic (stable)"]
        );
        localizer.set_language("ru").unwrap();
        assert_eq!(
            rows.labels(&localizer).rows[at].options[1],
            "Классические (stable)"
        );
    }

    #[test]
    fn the_selected_pattern_row_toggles_the_cards_pattern() {
        let (rows, mut s) = rows();
        let pattern = index(Row::SongSelectSelectedPattern);
        assert!(s.song_select.selected_pattern);
        rows.apply(&mut s, pattern, RowValue::Toggle(false));
        assert!(!s.song_select.selected_pattern);
        assert_eq!(
            choice_kind(rows.specs(&s)[pattern].kind),
            RowKind::Toggle { value: false }
        );
    }

    #[test]
    fn the_info_panel_rows_adjust_its_size_and_width_mode() {
        let (rows, mut s) = rows();
        let (w, h, a) = (
            index(Row::SongSelectInfoWidth),
            index(Row::SongSelectInfoHeight),
            index(Row::SongSelectInfoAutoWidth),
        );
        assert_eq!(s.song_select.info_width, 1.0);
        assert!(!s.song_select.info_auto_width);
        rows.apply(&mut s, w, RowValue::Slider(0.77));
        rows.apply(&mut s, h, RowValue::Slider(9.0));
        rows.apply(&mut s, a, RowValue::Toggle(true));
        assert_eq!(s.song_select.info_width, 0.75);
        assert_eq!(s.song_select.info_height, 1.5);
        assert!(s.song_select.info_auto_width);
        assert_eq!(
            choice_kind(rows.specs(&s)[w].kind),
            RowKind::Slider {
                min: 0.5,
                max: 1.5,
                step: 0.05,
                value: 0.75
            }
        );
    }

    #[test]
    fn the_difficulty_info_row_chooses_the_info_and_is_labelled_in_both_languages() {
        let (rows, mut s) = rows();
        let at = index(Row::SongSelectDifficultyInfo);
        assert_eq!(at, index(Row::SongSelectDifficultyHeight) + 5);
        assert_eq!(s.song_select.difficulty_info, DifficultyInfo::Stars);
        assert_eq!(
            choice_kind(rows.specs(&s)[at].kind),
            RowKind::Dropdown {
                options: 3,
                selected: 0
            }
        );
        rows.apply(&mut s, at, RowValue::Choice(1));
        assert_eq!(s.song_select.difficulty_info, DifficultyInfo::Pp);
        rows.apply(&mut s, at, RowValue::Choice(2));
        assert_eq!(s.song_select.difficulty_info, DifficultyInfo::StarsAndPp);
        // Out of range changes nothing.
        rows.apply(&mut s, at, RowValue::Choice(9));
        assert_eq!(s.song_select.difficulty_info, DifficultyInfo::StarsAndPp);
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(
            labels.rows[at].options,
            ["Stars", "Max pp", "Stars and max pp"]
        );
        localizer.set_language("ru").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.rows[at].options[0], "Звёзды");
        assert!(!labels.rows[at].label.is_empty());
    }

    #[test]
    fn the_skin_section_follows_the_layout_section_and_holds_what_the_skin_gives() {
        assert_eq!(section::SKIN, section::LAYOUT + 1);
        assert_eq!(SECTION_KEYS[section::SKIN], "settings-section-skin");
        for row in [
            Row::Skin,
            Row::BeatmapSkins,
            Row::BeatmapSkinOverProfile,
            Row::BeatmapColours,
            Row::BeatmapHitsounds,
            Row::CursorStyle,
            Row::CursorSize,
            Row::AutoCursorSize,
            Row::CursorTrail,
            Row::CursorRipple,
            Row::HitLighting,
            Row::SkipButton,
        ] {
            assert_eq!(row.section(), section::SKIN, "{row:?}");
        }
        // The preview strip leads the section, over the skin choice, in the same group.
        let first = Row::ALL
            .iter()
            .find(|row| row.section() == section::SKIN)
            .expect("the section has rows");
        assert_eq!(*first, Row::SkinPreview);
        assert_eq!(Row::SkinPreview.group(), Row::Skin.group());
        assert_eq!(skin_row(), index_of(Row::SkinPreview) + 1);
        let (rows, s) = rows();
        let specs = rows.specs(&s);
        assert_eq!(specs[index_of(Row::SkinPreview)].kind, RowKind::Strip);
        assert_eq!(
            specs[index_of(Row::SkinPreview)].group,
            specs[skin_row()].group
        );
        // Every section has rows, and a row's index is its place in `Row::ALL`.
        for s in 0..SECTIONS {
            assert!(Row::ALL.iter().any(|row| row.section() == s), "{s}");
        }
        for (i, row) in Row::ALL.iter().enumerate() {
            assert_eq!(*row as usize, i);
        }
    }

    #[test]
    fn design_page_holds_menu_and_song_select_appearance_settings() {
        for row in [
            Row::ColourScheme,
            Row::VolumeOverlay,
            Row::MenuStyle,
            Row::MenuBackground,
            Row::MenuScale,
            Row::MenuCursor,
            Row::MenuCursorSize,
            Row::Effects,
            Row::Animations,
            Row::ToolbarStyle,
            Row::PinnedStyle,
            Row::ToolbarPlayer,
            Row::ToolbarPlayerScale,
            Row::ToolbarTransparency,
            Row::ToolbarBlur,
            Row::ToolbarHeight,
            Row::ToolbarIconSize,
            Row::ToolbarMarginTop,
            Row::ToolbarMarginRight,
            Row::ToolbarMarginBottom,
            Row::ToolbarMarginLeft,
            Row::ToolbarShadowStrength,
            Row::ToolbarFadeLength,
            Row::SongSelectDim,
            Row::SongSelectSetHeight,
            Row::SongSelectInfoWidth,
            Row::PauseMenuStyle,
            Row::PauseMenuScale,
            Row::ResultsStyle,
            Row::ResultsToolbar,
        ] {
            assert_eq!(row.section(), section::DESIGN, "{row:?}");
        }
        for row in [
            Row::GameScale,
            Row::CursorStyle,
            Row::CursorSize,
            Row::HudLayout,
            Row::Renderer,
            Row::ScreenMode,
            Row::SongSelectModHotkeys,
        ] {
            assert_ne!(row.section(), section::DESIGN, "{row:?}");
        }
        assert_eq!(Row::Design.name(), "general-design");
    }

    fn index_of(row: Row) -> usize {
        Row::ALL.iter().position(|r| *r == row).unwrap()
    }

    #[test]
    fn the_version_line_is_a_status_row_above_the_updater_button() {
        let (rows, s) = rows();
        let specs = rows.specs(&s);
        let version = index_of(Row::UpdatesVersion);
        assert_eq!(version + 1, index_of(Row::UpdatesStatus));
        assert_eq!(
            specs[version].group,
            specs[index_of(Row::UpdatesStatus)].group
        );
        assert!(matches!(
            specs[version].kind,
            RowKind::Status { selected: 0, tones } if tones.len() == super::super::updates::BADGE_KEYS.len()
        ));
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        let row = &labels.rows[version];
        assert!(
            row.label
                .contains(&format!("Version {}", env!("CARGO_PKG_VERSION"))),
            "{}",
            row.label
        );
        assert_eq!(row.options.len(), super::super::updates::BADGE_KEYS.len());
        assert_eq!(row.options[0], "Up to date");
        // Neither the version line nor the strip is a search result.
        let texts = Rows::search_texts(&localizer);
        assert!(texts[version].is_empty());
        assert!(texts[index_of(Row::SkinPreview)].is_empty());
    }

    #[test]
    fn the_feedback_rows_are_buttons_in_the_last_section() {
        let (rows, s) = rows();
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.sections[SECTIONS - 1], "Feedback");
        for (row, button, kind) in [
            (
                Row::FeedbackHome,
                "Open GitHub",
                crate::feedback::Kind::Github,
            ),
            (Row::FeedbackBug, "Report a bug", crate::feedback::Kind::Bug),
            (
                Row::FeedbackFeature,
                "Suggest a feature",
                crate::feedback::Kind::Feature,
            ),
        ] {
            assert_eq!(row.section(), SECTIONS - 1);
            assert_eq!(choice_kind(rows.specs(&s)[index(row)].kind), RowKind::Tile);
            // A tile's title is the button's text, and it has a line under it.
            assert_eq!(labels.rows[index(row)].button, button);
            assert_eq!(labels.rows[index(row)].label, button);
            assert!(!labels.rows[index(row)].subtitle.is_empty());
            assert_eq!(row.feedback(), Some(kind));
        }
        assert_eq!(Row::SongsFolder.feedback(), None);
    }

    #[test]
    fn the_data_folder_button_leads_the_first_section() {
        assert_eq!(Row::ALL[0], Row::OpenDataFolder);
        assert_eq!(Row::OpenDataFolder.section(), section::GENERAL);
        assert_eq!(section::GENERAL, 0);
        assert_eq!(SECTION_KEYS[0], "settings-section-general");
        let first = Row::ALL.iter().find(|row| row.section() == 0);
        assert_eq!(first, Some(&Row::OpenDataFolder));
        let s = Settings::default();
        let rows = Rows::new(&s);
        assert_eq!(choice_kind(rows.specs(&s)[0].kind), RowKind::Button);
        let labels = rows.labels(&Localizer::builtin().unwrap());
        assert_eq!(labels.sections[0], "General");
        assert_eq!(labels.rows[0].label, "Game folder");
        assert_eq!(labels.rows[0].button, "Open game folder");
    }

    #[test]
    fn the_songs_folder_row_is_a_button_in_its_own_section() {
        let (rows, s) = rows();
        assert_eq!(Row::SongsFolder.section(), SECTIONS - 2);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::SongsFolder)].kind),
            RowKind::Button
        );
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        let row = &labels.rows[index(Row::SongsFolder)];
        assert_eq!(row.label, "Songs folder");
        assert_eq!(row.button, "Not selected");
        assert!(row.shows_value);
        assert_eq!(labels.sections[SECTIONS - 2], "Library");
        // Only this row shows a value.
        assert_eq!(labels.rows.iter().filter(|r| r.shows_value).count(), 1);
    }

    #[test]
    fn the_parallax_row_is_a_stepped_percent_slider_in_the_general_section() {
        assert_eq!(Row::Parallax.section(), Row::Effects.section());
        let rows = Rows::new(&Settings::default());
        let s = Settings::default();
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::Parallax)].kind),
            RowKind::Slider {
                min: 0.0,
                max: 200.0,
                step: 5.0,
                value: 100.0
            }
        );
        let mut s = Settings::default();
        rows.apply(&mut s, index(Row::Parallax), RowValue::Slider(35.0));
        assert_eq!(s.general.parallax, 0.35);
        rows.apply(&mut s, index(Row::Parallax), RowValue::Slider(0.0));
        assert_eq!(s.general.parallax, 0.0);
        s.general.parallax = 0.30000000000000004;
        round_for_save(&mut s);
        assert_eq!(s.general.parallax, 0.3);
    }

    #[test]
    fn toolbar_rows_expose_live_styles_and_glass_percent_sliders() {
        let rows = Rows::new(&Settings::default());
        let mut settings = Settings::default();
        assert_eq!(Row::ToolbarStyle.section(), Row::MenuStyle.section());
        assert_eq!(Row::PinnedStyle.section(), Row::MenuStyle.section());
        assert_eq!(Row::ToolbarHeight.group(), "settings-group-toolbar");
        assert_eq!(Row::ToolbarIconSize.group(), Row::ToolbarHeight.group());
        assert_eq!(Row::ToolbarMarginTop.group(), Row::ToolbarHeight.group());
        assert_eq!(Row::ToolbarMarginRight.group(), Row::ToolbarHeight.group());
        assert_eq!(Row::ToolbarMarginBottom.group(), Row::ToolbarHeight.group());
        assert_eq!(Row::ToolbarMarginLeft.group(), Row::ToolbarHeight.group());
        assert_eq!(
            Row::ToolbarShadowStrength.group(),
            Row::ToolbarHeight.group()
        );
        assert_eq!(
            choice_kind(rows.specs(&settings)[index(Row::ToolbarStyle)].kind),
            RowKind::Dropdown {
                options: ToolbarStyle::ALL.len(),
                selected: 0,
            }
        );
        assert_eq!(
            choice_kind(rows.specs(&settings)[index(Row::PinnedStyle)].kind),
            RowKind::Dropdown {
                options: PinnedStyle::ALL.len(),
                selected: 0,
            }
        );
        for (row, value) in [(Row::ToolbarTransparency, 35.0), (Row::ToolbarBlur, 50.0)] {
            assert_eq!(
                choice_kind(rows.specs(&settings)[index(row)].kind),
                RowKind::Slider {
                    min: 0.0,
                    max: 100.0,
                    step: 5.0,
                    value,
                }
            );
        }
        for (row, min, max, step, value) in [
            (Row::ToolbarHeight, 28.0, 80.0, 1.0, 40.0),
            (Row::ToolbarIconSize, 25.0, 85.0, 1.0, 50.0),
            (Row::ToolbarMarginTop, 0.0, 96.0, 1.0, 12.0),
            (Row::ToolbarMarginRight, 0.0, 96.0, 1.0, 12.0),
            (Row::ToolbarMarginBottom, 0.0, 96.0, 1.0, 0.0),
            (Row::ToolbarMarginLeft, 0.0, 96.0, 1.0, 12.0),
            (Row::ToolbarShadowStrength, 0.0, 200.0, 5.0, 100.0),
            (Row::ToolbarFadeLength, 0.0, 400.0, 5.0, 150.0),
        ] {
            assert_eq!(
                choice_kind(rows.specs(&settings)[index(row)].kind),
                RowKind::Slider {
                    min,
                    max,
                    step,
                    value,
                },
                "{row:?}"
            );
        }

        rows.apply(&mut settings, index(Row::ToolbarStyle), RowValue::Choice(2));
        rows.apply(&mut settings, index(Row::PinnedStyle), RowValue::Choice(3));
        rows.apply(
            &mut settings,
            index(Row::ToolbarTransparency),
            RowValue::Slider(65.0),
        );
        rows.apply(
            &mut settings,
            index(Row::ToolbarBlur),
            RowValue::Slider(80.0),
        );
        for (row, value) in [
            (Row::ToolbarHeight, 55.0),
            (Row::ToolbarIconSize, 67.0),
            (Row::ToolbarMarginTop, 20.0),
            (Row::ToolbarMarginRight, 30.0),
            (Row::ToolbarMarginBottom, 10.0),
            (Row::ToolbarMarginLeft, 25.0),
            (Row::ToolbarShadowStrength, 125.0),
        ] {
            rows.apply(&mut settings, index(row), RowValue::Slider(value));
        }
        assert_eq!(settings.general.toolbar_style, ToolbarStyle::Glass);
        assert_eq!(settings.general.pinned_style, PinnedStyle::Slider);
        assert_eq!(settings.general.toolbar_transparency, 0.65);
        assert_eq!(settings.general.toolbar_blur, 0.8);
        assert_eq!(settings.general.toolbar_height, 55.0);
        assert_eq!(settings.general.toolbar_icon_size, 0.67);
        assert_eq!(settings.general.toolbar_margin_top, 20.0);
        assert_eq!(settings.general.toolbar_margin_right, 30.0);
        assert_eq!(settings.general.toolbar_margin_bottom, 10.0);
        assert_eq!(settings.general.toolbar_margin_left, 25.0);
        assert_eq!(settings.general.toolbar_shadow_strength, 1.25);
        assert!(settings.general.shadows, "toolbar shadows are independent");

        rows.apply(
            &mut settings,
            index(Row::ToolbarTransparency),
            RowValue::Slider(200.0),
        );
        rows.apply(
            &mut settings,
            index(Row::ToolbarBlur),
            RowValue::Slider(-1.0),
        );
        assert_eq!(settings.general.toolbar_transparency, 1.0);
        assert_eq!(settings.general.toolbar_blur, 0.0);
        rows.apply(
            &mut settings,
            index(Row::ToolbarHeight),
            RowValue::Slider(100.0),
        );
        rows.apply(
            &mut settings,
            index(Row::ToolbarIconSize),
            RowValue::Slider(100.0),
        );
        rows.apply(
            &mut settings,
            index(Row::ToolbarMarginLeft),
            RowValue::Slider(-1.0),
        );
        assert_eq!(settings.general.toolbar_height, 80.0);
        assert_eq!(settings.general.toolbar_icon_size, 0.85);
        assert_eq!(settings.general.toolbar_margin_left, 0.0);
        rows.apply(
            &mut settings,
            index(Row::ToolbarShadowStrength),
            RowValue::Slider(900.0),
        );
        assert_eq!(settings.general.toolbar_shadow_strength, 2.0);
        rows.apply(
            &mut settings,
            index(Row::ToolbarShadowStrength),
            RowValue::Slider(-5.0),
        );
        assert_eq!(settings.general.toolbar_shadow_strength, 0.0);

        let localizer = Localizer::builtin().unwrap();
        let labels = rows.labels(&localizer);
        assert_eq!(labels.rows[index(Row::ToolbarStyle)].options.len(), 4);
        assert_eq!(labels.rows[index(Row::PinnedStyle)].options.len(), 4);
        assert!(
            labels.rows[index(Row::ToolbarTransparency)]
                .hint
                .contains("Glass")
        );
        assert!(labels.rows[index(Row::ToolbarBlur)].hint.contains("Glass"));
        assert_eq!(labels.rows[index(Row::ToolbarShadowStrength)].unit, "%");
        assert!(
            labels.rows[index(Row::ToolbarShadowStrength)]
                .hint
                .contains("global shadows")
        );
        assert_eq!(
            labels.rows[index(Row::Design)].subtitle,
            localizer.format("settings-general-design-description", None)
        );
    }

    #[test]
    fn the_look_rows_edit_their_settings_and_sit_with_their_neighbours() {
        assert_eq!(Row::ParallaxEnabled.section(), Row::Effects.section());
        assert_eq!(Row::Blur.section(), Row::Effects.section());
        assert_eq!(Row::Shadows.section(), Row::Effects.section());
        assert_eq!(Row::MenuCursorRipple.section(), Row::MenuCursor.section());
        let (rows, mut s) = rows();
        for row in [
            Row::ParallaxEnabled,
            Row::Blur,
            Row::Shadows,
            Row::MenuCursorRotate,
            Row::MenuCursorTrail,
            Row::MenuCursorRipple,
        ] {
            assert_eq!(
                choice_kind(rows.specs(&s)[index(row)].kind),
                RowKind::Toggle { value: true }
            );
            rows.apply(&mut s, index(row), RowValue::Toggle(false));
            assert_eq!(
                choice_kind(rows.specs(&s)[index(row)].kind),
                RowKind::Toggle { value: false }
            );
        }
        let g = &s.general;
        assert!(!g.parallax_enabled && !g.blur && !g.shadows);
        assert!(!g.cursor_rotate && !g.cursor_spin && !g.cursor_trail && !g.cursor_ripple);
        for row in [Row::Parallax, Row::BlurStrength, Row::ShadowStrength] {
            assert_eq!(
                choice_kind(rows.specs(&s)[index(row)].kind),
                RowKind::Slider {
                    min: 0.0,
                    max: 200.0,
                    step: 5.0,
                    value: 100.0
                }
            );
            rows.apply(&mut s, index(row), RowValue::Slider(170.0));
        }
        assert_eq!(s.general.parallax, 1.7);
        assert_eq!(s.general.blur_strength, 1.7);
        assert_eq!(s.general.shadow_strength, 1.7);
        rows.apply(&mut s, index(Row::BlurStrength), RowValue::Slider(900.0));
        assert_eq!(s.general.blur_strength, 2.0);
    }

    #[test]
    fn the_menu_cursor_size_row_sits_in_the_menu_cursor_section_and_edits_its_setting() {
        assert_eq!(Row::MenuCursorSize.section(), Row::MenuCursor.section());
        assert_eq!(index(Row::MenuCursorSize), index(Row::MenuCursorTrail) + 1);
        let (rows, mut s) = rows();
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::MenuCursorSize)].kind),
            RowKind::Slider {
                min: 0.5,
                max: 2.0,
                step: 0.05,
                value: 0.8
            }
        );
        rows.apply(&mut s, index(Row::MenuCursorSize), RowValue::Slider(1.25));
        assert_eq!(s.general.menu_cursor_size, 1.25);
        rows.apply(&mut s, index(Row::MenuCursorSize), RowValue::Slider(9.0));
        assert_eq!(s.general.menu_cursor_size, 2.0);
        rows.apply(&mut s, index(Row::MenuCursorSize), RowValue::Slider(0.0));
        assert_eq!(s.general.menu_cursor_size, 0.5);
        // The gameplay cursor size is untouched.
        assert_eq!(s.gameplay.cursor_size, 1.0);
    }

    #[test]
    fn the_song_select_dim_row_follows_the_dim_row() {
        assert_eq!(index(Row::SongSelectDim), index(Row::Dim) + 1);
        assert_eq!(Row::SongSelectDim.section(), section::DESIGN);
        let rows = Rows::new(&Settings::default());
        let mut s = Settings::default();
        rows.apply(&mut s, index(Row::SongSelectDim), RowValue::Slider(35.0));
        assert_eq!(s.song_select.background_dim, 0.35);
        assert_eq!(s.gameplay.dim, Settings::default().gameplay.dim);
        let mut s = Settings::default();
        s.song_select.background_dim = 0.30000000000000004;
        round_for_save(&mut s);
        assert_eq!(s.song_select.background_dim, 0.3);
    }

    #[test]
    fn the_row_height_sliders_follow_the_song_select_dim() {
        assert_eq!(
            index(Row::SongSelectSetHeight),
            index(Row::SongSelectDim) + 1
        );
        assert_eq!(
            index(Row::SongSelectDifficultyHeight),
            index(Row::SongSelectDim) + 2
        );
        assert_eq!(Row::SongSelectSetHeight.section(), section::DESIGN);
        let rows = Rows::new(&Settings::default());
        let mut s = Settings::default();
        rows.apply(
            &mut s,
            index(Row::SongSelectSetHeight),
            RowValue::Slider(80.4),
        );
        rows.apply(
            &mut s,
            index(Row::SongSelectDifficultyHeight),
            RowValue::Slider(500.0),
        );
        assert_eq!(s.song_select.set_height, 80.0);
        assert_eq!(s.song_select.difficulty_height, 90.0);
        assert_eq!(
            choice_kind(rows.specs(&s)[index(Row::SongSelectSetHeight)].kind),
            RowKind::Slider {
                min: 48.0,
                max: 120.0,
                step: 1.0,
                value: 80.0
            }
        );
    }

    #[test]
    fn saving_rounds_to_the_slider_steps() {
        let mut s = Settings::default();
        s.audio.master_volume = 0.1 + 0.2;
        s.audio.music_volume = 0.555;
        s.gameplay.dim = 0.30000000000000004;
        s.timing.global_offset_ms = 12.4;
        round_for_save(&mut s);
        assert_eq!(s.audio.master_volume, 0.3);
        assert_eq!(s.audio.music_volume, 0.56);
        assert_eq!(s.gameplay.dim, 0.3);
        assert_eq!(s.timing.global_offset_ms, 12.0);
    }

    #[test]
    fn labels_cover_every_row_and_option_in_both_languages() {
        let (rows, s) = rows();
        let specs = rows.specs(&s);
        let localizer = Localizer::builtin().unwrap();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            let labels = rows.labels(&localizer);
            assert_eq!(labels.sections.len(), SECTIONS);
            assert_eq!(labels.rows.len(), specs.len());
            let texts = labels
                .sections
                .iter()
                .chain([
                    &labels.search_placeholder,
                    &labels.no_results,
                    &labels.restart,
                ])
                // The tablet section's preview lines are empty: its own test covers it.
                .chain(
                    labels.rows[..Row::ALL.len()]
                        .iter()
                        .flat_map(|r| [&r.label].into_iter().chain(&r.options)),
                );
            for text in texts {
                // An unknown key formats as itself.
                assert!(!text.starts_with("settings-"), "{language}: {text}");
                assert!(!text.is_empty());
            }
            for row in &labels.rows {
                assert!(
                    !row.hint.starts_with("settings-"),
                    "{language}: {}",
                    row.hint
                );
            }
            for (spec, row) in specs.iter().zip(&labels.rows) {
                if let RowKind::Dropdown { options, .. } = spec.kind {
                    assert_eq!(row.options.len(), options);
                }
            }
        }
        localizer.set_language("en").unwrap();
        let labels = rows.labels(&localizer);
        let draw = &labels.rows[index(Row::DrawHz)];
        assert_eq!(draw.zero_text, "Unlimited");
        assert_eq!(draw.unit, " Hz");
        assert_eq!(draw.rate.error, "From 30 to 8000 Hz");
        assert_eq!(
            labels.rows[index(Row::UpdateHz)].rate.error,
            "From 250 to 8000 Hz"
        );
        assert_eq!(
            draw.rate.hints,
            ["Enter", "apply", "Esc", "cancel", "0", "unlimited"]
        );
        assert_eq!(
            labels.rows[index(Row::UpdateHz)].rate.hints,
            ["Enter", "apply", "Esc", "cancel"]
        );
        assert_eq!(labels.rows[index(Row::GlobalOffset)].unit, " ms");
        assert_eq!(labels.rows[index(Row::CursorSize)].unit, "×");
        assert!(labels.rows[index(Row::CursorSize)].trim_zeros);
        let level = &labels.rows[index(Row::PositionalHitsoundsLevel)];
        assert_eq!(level.label, "Hitsound stereo separation");
        assert_eq!(level.unit, "%");
        assert_eq!(level.zero_text, "Disabled");
        assert!(labels.rows[index(Row::Dim)].zero_text.is_empty());
        localizer.set_language("ru").unwrap();
        let labels = rows.labels(&localizer);
        let draw = &labels.rows[index(Row::DrawHz)];
        assert_eq!(draw.zero_text, "Без ограничения");
        assert_eq!(draw.unit, " Гц");
        assert_eq!(draw.rate.error, "От 30 до 8000 Гц");
    }

    #[test]
    fn the_mouse_rows_show_and_edit_the_input_settings() {
        let (rows, mut settings) = rows();
        settings.input.high_precision_mouse = true;
        settings.input.sensitivity = 2.25;
        let specs = rows.specs(&settings);
        assert_eq!(
            choice_kind(specs[index(Row::HighPrecisionMouse)].kind),
            RowKind::Toggle { value: true }
        );
        assert!(matches!(
            choice_kind(specs[index(Row::Sensitivity)].kind),
            RowKind::Slider { min, max, step, value }
                if min == 0.1 && max == 10.0 && step == 0.01 && value == 2.25
        ));
        assert_eq!(specs[index(Row::Sensitivity)].section, section::KEYS);
        rows.apply(
            &mut settings,
            index(Row::Sensitivity),
            RowValue::Slider(1.2300000000000002),
        );
        assert_eq!(settings.input.sensitivity, 1.23);
        rows.apply(
            &mut settings,
            index(Row::Sensitivity),
            RowValue::Slider(99.0),
        );
        assert_eq!(settings.input.sensitivity, 10.0);
        rows.apply(
            &mut settings,
            index(Row::HighPrecisionMouse),
            RowValue::Toggle(false),
        );
        assert!(!settings.input.high_precision_mouse);
    }

    #[test]
    fn the_sensitivity_hint_and_unit_are_localised() {
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let (rows, _) = rows();
        let labels = rows.labels(&localizer);
        let sensitivity = &labels.rows[index(Row::Sensitivity)];
        assert_eq!(sensitivity.label, "Cursor sensitivity");
        assert!(sensitivity.trim_zeros);
        assert_eq!(sensitivity.unit, "\u{d7}");
        assert_eq!(
            sensitivity.hint,
            "Enable high precision mouse to adjust sensitivity"
        );
        let toggle = &labels.rows[index(Row::HighPrecisionMouse)];
        assert_eq!(toggle.label, "High precision mouse");
        // The plain description always; the platform's warning follows it where it applies.
        assert!(toggle.hint.starts_with("Raw mouse movement"));
        assert_eq!(
            toggle.hint.contains("known issues"),
            cfg!(any(target_os = "linux", target_os = "macos"))
        );
        assert!(toggle.hint.lines().count() <= 2);
    }

    #[test]
    fn the_approved_hints_exist_in_both_languages() {
        let localizer = Localizer::builtin().unwrap();
        let (rows, _) = rows();
        let with_hints = [
            Row::HitsoundDelay,
            Row::PositionalHitsoundsLevel,
            Row::Backend,
            Row::GlobalOffset,
            Row::MouseButtons,
            Row::HighPrecisionMouse,
            Row::MouseSideButtons,
            Row::VolumeOverlay,
            Row::Design,
            Row::ToolbarStyle,
            Row::PinnedStyle,
            Row::ToolbarPlayer,
            Row::ToolbarTransparency,
            Row::ToolbarBlur,
            Row::ToolbarShadowStrength,
            Row::ToolbarFadeLength,
            Row::Effects,
            Row::Animations,
            Row::ShowHotkeyHints,
            Row::MenuScale,
            Row::GameScale,
            Row::MenuBackground,
            Row::MenuStyle,
            Row::ScreenMode,
            Row::VideoDriver,
            Row::Renderer,
            Row::UpdateHz,
            Row::DrawHz,
            Row::MenuDrawHz,
            Row::FpsMode,
            Row::PlayerLoader,
            Row::SongSelectInfoAutoWidth,
            Row::SongSelectModHotkeys,
            Row::BreakDisplay,
            Row::AlwaysPlayFirstComboBreak,
            Row::ServiceSounds,
            Row::SnakingIn,
            Row::SnakingOut,
            Row::HitLighting,
            Row::HudAnimations,
            Row::HoldToConfirm,
            Row::RestartAnimation,
            Row::BeatmapSkins,
            Row::BeatmapColours,
            Row::BeatmapHitsounds,
            Row::BeatmapSkinOverProfile,
            Row::AutoCursorSize,
            Row::SkipButton,
            Row::PauseMenuStyle,
            Row::ResultsStyle,
            Row::ResultsToolbar,
            Row::SkinProfile,
            Row::SkinHotkeysScope,
            Row::SkinApplyInPlay,
            Row::HudLayout,
            Row::HudMeterScale,
            Row::DiscordPresence,
            Row::UpdatesChannel,
        ];
        let mut texts = std::collections::HashMap::new();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            let labels = rows.labels(&localizer);
            for row in with_hints {
                let key = row
                    .hint_key()
                    .unwrap_or_else(|| panic!("{row:?} has no hint"));
                let hint = &labels.rows[index(row)].hint;
                assert!(
                    !hint.is_empty() && !hint.contains("settings-"),
                    "{language} {key}"
                );
                texts.insert((language, key), hint.clone());
            }
        }
        // The approved English texts, word for word.
        assert_eq!(
            texts[&("en", Row::HitsoundDelay.hint_key().unwrap())],
            "When hit sounds play after a hit. Like stable: 20 ms later, as osu!stable is believed to."
        );
        assert_eq!(
            texts[&("en", Row::UpdatesChannel.hint_key().unwrap())],
            "Pre-releases come earlier and may be less stable."
        );
        assert_eq!(
            texts[&("en", Row::HoldToConfirm.hint_key().unwrap())],
            "How long to hold quick retry and exit; 0: on press."
        );
        // Russian is not the English text.
        for row in with_hints {
            let key = row.hint_key().unwrap();
            assert_ne!(texts[&("en", key)], texts[&("ru", key)], "{row:?}");
        }
    }

    #[test]
    fn a_toggle_shows_its_hint_in_place_and_other_rows_keep_it_for_the_popup() {
        let (rows, settings) = rows();
        let screen = opened(&rows, &settings);
        assert!(!screen.is_hinted(index(Row::MenuStyle)));
        // Toggles with a hint show it under their name.
        assert!(screen.is_hinted(index(Row::ShowHotkeyHints)));
        assert!(screen.is_hinted(index(Row::HitLighting)));
        // The segmented and slider rows do not (their hint is the "?" popup's).
        assert!(!screen.is_hinted(index(Row::HitsoundDelay)));
        assert!(!screen.is_hinted(index(Row::GlobalOffset)));
    }

    #[test]
    fn the_measured_wraps_reach_the_screen() {
        let (mut rows, settings) = rows();
        let mut grows = vec![Grow::default(); Row::ALL.len()];
        grows[index(Row::GlobalOffset)] = Grow {
            label: 2,
            value: 0,
            hint: 0,
            ..Grow::default()
        };
        rows.set_grows(grows);
        let screen = opened(&rows, &settings);
        assert_eq!(screen.grow(index(Row::GlobalOffset)).label, 2);
        assert_eq!(screen.grow(index(Row::HitsoundDelay)), Grow::default());
    }

    #[test]
    fn the_update_rows_edit_the_settings_and_sit_in_the_general_section() {
        let (rows, mut s) = rows();
        for row in [
            Row::UpdatesCheck,
            Row::UpdatesChannel,
            Row::UpdatesStatus,
            Row::UpdatesInstall,
            Row::UpdatesRestart,
            Row::UpdatesPage,
        ] {
            assert_eq!(row.section(), section::GENERAL, "{row:?}");
            assert_eq!(
                row.pinnable(),
                matches!(row, Row::UpdatesCheck | Row::UpdatesChannel)
            );
        }
        let specs = rows.specs(&s);
        assert!(matches!(
            choice_kind(specs[index(Row::UpdatesCheck)].kind),
            RowKind::Toggle { value: true }
        ));
        assert!(matches!(
            choice_kind(specs[index(Row::UpdatesChannel)].kind),
            RowKind::Dropdown {
                options: 2,
                selected: 0
            }
        ));
        rows.apply(&mut s, index(Row::UpdatesCheck), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::UpdatesChannel), RowValue::Choice(1));
        assert!(!s.updates.check);
        assert_eq!(s.updates.channel, Channel::Stable);
        assert!(matches!(
            choice_kind(rows.specs(&s)[index(Row::UpdatesChannel)].kind),
            RowKind::Dropdown { selected: 1, .. }
        ));
    }

    #[test]
    fn the_update_buttons_are_told_apart() {
        assert!(Row::UpdatesStatus.is_updater_button());
        assert!(Row::UpdatesInstall.is_updater_button());
        assert!(Row::UpdatesRestart.is_updater_button());
        // The page row opens a link like a feedback row.
        assert!(!Row::UpdatesPage.is_updater_button());
        assert_eq!(
            Row::UpdatesPage.feedback(),
            Some(crate::feedback::Kind::Releases)
        );
    }

    #[test]
    fn every_section_has_its_own_tab_and_icon_within_the_screens_capacity() {
        use slam_ui::settings_screen::{MAX_SECTIONS, SettingsLayout, icons};
        use slam_ui::theme::Theme;
        const { assert!(SECTIONS <= MAX_SECTIONS) };
        const { assert!(SECTIONS <= icons::ICONS) };
        let layout = SettingsLayout::new(1920.0, 1080.0, &Theme::default());
        let (rows, s) = rows();
        let mut used = [false; SECTIONS];
        for spec in rows.specs(&s) {
            // The key bindings page's rows are in no section of the list.
            if !slam_ui::settings_screen::is_page_section(spec.section) {
                used[spec.section] = true;
            }
        }
        for (i, used) in used.iter().enumerate() {
            assert!(used, "section {i} has no row");
            let tab = layout.tabs[i];
            assert!(
                tab.width > 0.0 && tab.height > 0.0,
                "section {i} has no tab"
            );
            assert_eq!(layout.tab_at(SECTIONS, tab.x + 1.0, tab.y + 1.0), Some(i));
            for j in 0..i {
                assert_ne!(
                    icons::icon(i),
                    icons::icon(j),
                    "sections {i} and {j} share an icon"
                );
            }
        }
        // The icons follow the sections' order, General first.
        assert_eq!(icons::icon(section::GENERAL), icons::Icon::Gear);
        assert_eq!(icons::icon(section::AUDIO), icons::Icon::Audio);
        assert_eq!(icons::icon(section::FEEDBACK), icons::Icon::Feedback);
        assert_eq!(section::FEEDBACK, SECTIONS - 1);
    }

    #[test]
    fn groups_are_contiguous_in_their_section_and_named_in_both_languages() {
        let (rows, s) = rows();
        let specs = rows.specs(&s);
        let keys = group_keys();
        // A group's rows follow one another within a section: once left, never met again.
        for section in 0..=slam_ui::settings_screen::PAGE_SECTION {
            let mut left = Vec::new();
            let mut current = None;
            for (i, spec) in specs
                .iter()
                .enumerate()
                .filter(|(_, s)| s.section == section)
            {
                if current != Some(spec.group) {
                    assert!(
                        !left.contains(&spec.group),
                        "row {i}: group {:?} of section {section} is split",
                        keys[usize::from(spec.group)],
                    );
                    left.extend(current);
                    current = Some(spec.group);
                }
            }
        }
        for (i, row) in Row::ALL.iter().enumerate() {
            assert_eq!(keys[usize::from(specs[i].group)], row.group());
        }
        let localizer = Localizer::builtin().unwrap();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            let labels = rows.labels(&localizer);
            assert_eq!(labels.groups.len(), keys.len());
            for (key, name) in keys.iter().zip(&labels.groups) {
                // An unknown key formats as itself.
                assert!(
                    (name.is_empty() == super::super::otd::UNTITLED_GROUPS.contains(key))
                        && !name.starts_with("settings-"),
                    "{language}: {key} has no text"
                );
            }
            for text in [&labels.title, &labels.subtitle, &labels.help_mark] {
                assert!(
                    !text.is_empty() && !text.starts_with("settings-"),
                    "{language}"
                );
            }
        }
        assert!(
            specs
                .iter()
                .all(|spec| usize::from(spec.group) < keys.len())
        );
    }

    #[test]
    fn segmented_rows_have_two_to_four_short_options_in_both_languages() {
        let (rows, s) = rows();
        let specs = rows.specs(&s);
        let localizer = Localizer::builtin().unwrap();
        let mut any = false;
        let mut bad = Vec::new();
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            let labels = rows.labels(&localizer);
            for (i, spec) in specs.iter().enumerate() {
                let RowKind::Segmented { options, .. } = spec.kind else {
                    continue;
                };
                any = true;
                assert!((2..=MAX_SEGMENTS).contains(&options), "{i}");
                let names = &labels.rows[i].options;
                assert_eq!(names.len(), options, "{language}: row {i}");
                // Short enough to fit a segment of the panel's column (about 420 px for the
                // segments, at some 8 px a letter, less the segments' padding).
                let longest = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
                let room = match options {
                    2 => 22,
                    3 => 14,
                    _ => 10,
                };
                if longest > room {
                    bad.push(format!("{language}: {:?} {names:?}", Row::ALL.get(i)));
                }
            }
        }
        assert!(bad.is_empty(), "these will not fit a segment: {bad:#?}");
        assert!(any, "some choices are segmented");
        // The machine's and the player's own lists stay dropdowns.
        for row in [
            Row::Display,
            Row::Backend,
            Row::ToolbarStyle,
            Row::Skin,
            Row::Device,
            Row::Language,
        ] {
            assert!(
                !matches!(specs[index(row)].kind, RowKind::Segmented { .. }),
                "{row:?}"
            );
        }
    }

    #[test]
    fn the_search_looks_in_names_and_hints_of_every_language_but_not_in_sections() {
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let texts = Rows::search_texts(&localizer);
        assert_eq!(
            texts.len(),
            super::super::sounds_page::FIRST + super::super::sounds_page::COUNT
        );
        let at = |row: Row| &*texts[index(row)];
        // The name in English and in Russian, so that either word finds the row.
        assert!(at(Row::MasterVolume).contains("master"));
        assert!(at(Row::MasterVolume).contains("общая") || at(Row::MasterVolume).contains("громк"));
        // The hint is searched too.
        assert!(at(Row::Sensitivity).contains("high precision"));
        // The names of the section and the group are not.
        assert!(!at(Row::MasterVolume).contains("audio"));
        assert!(
            !at(Row::MasterVolume).contains("volume ") || at(Row::MasterVolume).contains("master")
        );
        assert!(!at(Row::Skin).contains("gameplay"));
        for row in [Row::MasterVolume, Row::MouseButtons, Row::Language] {
            let section = localizer
                .format(SECTION_KEYS[row.section()], None)
                .to_lowercase();
            let group = localizer.format(row.group(), None).to_lowercase();
            let own = localizer.format(row.label_key(), None).to_lowercase();
            if !own.contains(&section) {
                assert!(!at(row).contains(&section), "{row:?} matches its section");
            }
            if !own.contains(&group) && !section.contains(&group) {
                assert!(!at(row).contains(&group), "{row:?} matches its group");
            }
        }
    }

    #[test]
    fn the_results_counter_is_worded_in_the_right_plural_in_both_languages() {
        let (rows, _) = rows();
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("en").unwrap();
        let en = rows.labels(&localizer);
        assert_eq!(en.results.len(), slam_ui::settings_screen::MAX_ROWS + 1);
        assert_eq!(
            (en.results[0].as_str(), en.results[1].as_str()),
            ("0 results", "1 result")
        );
        assert_eq!(en.results[6], "6 results");
        localizer.set_language("ru").unwrap();
        let ru = rows.labels(&localizer);
        let words: Vec<&str> = [1, 2, 5, 11, 21, 22]
            .iter()
            .map(|n| ru.results[*n].as_str())
            .collect();
        assert_eq!(
            words,
            [
                "1 результат",
                "2 результата",
                "5 результатов",
                "11 результатов",
                "21 результат",
                "22 результата"
            ]
        );
        for labels in [&en, &ru] {
            assert_eq!(labels.search_hints.len(), 6);
            assert!(
                labels
                    .search_hints
                    .iter()
                    .all(|h| !h.is_empty() && !h.starts_with("settings-"))
            );
        }
    }

    #[test]
    fn button_rows_have_text_and_dangerous_ones_are_holds() {
        let (rows, s) = rows();
        let specs = rows.specs(&s);
        let localizer = Localizer::builtin().unwrap();
        let labels = rows.labels(&localizer);
        for row in [Row::ResetKeys, Row::ResetAll] {
            assert_eq!(specs[index(row)].kind, RowKind::Hold, "{row:?}");
            assert!(!labels.rows[index(row)].button.is_empty());
        }
        assert_eq!(specs[index(Row::UpdatesStatus)].kind, RowKind::Primary);
        assert_eq!(specs[index(Row::UpdatesInstall)].kind, RowKind::Primary);
        // The status button's text is the status: its label.
        assert_eq!(
            labels.rows[index(Row::UpdatesStatus)].label,
            "Check for updates"
        );
        assert!(labels.rows[index(Row::UpdatesStatus)].dynamic_label);
        for row in [Row::OpenDataFolder, Row::OpenLogFile, Row::UpdatesPage] {
            assert!(row.external(), "{row:?}");
            assert!(labels.rows[index(row)].external);
            assert!(row.icon().is_some() || row == Row::UpdatesPage);
        }
        // The folder and the log buttons sit together under the General section's game group.
        assert_eq!(Row::OpenLogFile.section(), section::GENERAL);
        assert_eq!(Row::OpenLogFile.group(), Row::OpenDataFolder.group());
        assert_eq!(Row::ResetAll.group(), "settings-group-danger-zone");
        assert_eq!(*Row::ALL.last().unwrap(), Row::ResetAll);
    }

    #[test]
    fn rows_know_their_defaults_and_can_be_put_back() {
        let (rows, mut s) = rows();
        let master = index(Row::MasterVolume);
        let menu_music = index(Row::MenuMusic);
        let channel = index(Row::UpdatesChannel);
        for row in [master, menu_music, channel] {
            assert!(!rows.is_changed(row, &s));
        }
        s.audio.master_volume = 0.5;
        s.audio.menu_music = !s.audio.menu_music;
        s.updates.channel = Channel::ALL[Channel::ALL.len() - 1];
        let default_channel = Settings::default().updates.channel;
        assert_ne!(s.updates.channel, default_channel);
        for row in [master, menu_music, channel] {
            assert!(rows.is_changed(row, &s), "{row}");
        }
        assert_eq!(
            rows.reset(&mut s, master),
            Some(RowValue::Slider(
                (Settings::default().audio.master_volume * 100.0).round()
            ))
        );
        assert_eq!(
            s.audio.master_volume,
            Settings::default().audio.master_volume
        );
        assert!(rows.reset(&mut s, menu_music).is_some());
        assert!(rows.reset(&mut s, channel).is_some());
        assert_eq!(s.updates.channel, default_channel);
        for row in [master, menu_music, channel] {
            assert!(!rows.is_changed(row, &s));
        }
    }

    #[test]
    fn rows_without_a_value_or_with_the_machines_own_have_no_reset() {
        let (rows, mut s) = rows();
        for row in [
            Row::OpenDataFolder,
            Row::NotFullscreenNote,
            Row::BufferLatency,
            Row::ResetAll,
            Row::LeftKey1,
            Row::Language,
            Row::Device,
            Row::Backend,
            Row::Display,
        ] {
            assert_eq!(rows.default_value(index(row)), None, "{row:?}");
            assert!(!rows.is_changed(index(row), &s));
            assert_eq!(rows.reset(&mut s, index(row)), None);
        }
        assert_eq!(rows.default_value(Row::ALL.len() + 5), None);
    }

    #[test]
    fn refresh_flags_the_changed_rows_on_the_screen() {
        let (mut rows, mut s) = rows();
        s.audio.music_volume = 0.1;
        let mut screen = SettingsScreen::new(&rows.specs(&s), SECTIONS);
        rows.set_short_hints(vec![true; Row::ALL.len()]);
        rows.refresh(&mut screen, &s);
        assert!(screen.is_changed(index(Row::MusicVolume)));
        assert!(!screen.is_changed(index(Row::MasterVolume)));
        assert!(screen.is_short_hint(index(Row::MenuMusic)));
        // The reset button's action puts the default back, and the flag goes.
        rows.reset(&mut s, index(Row::MusicVolume));
        rows.refresh(&mut screen, &s);
        assert!(!screen.is_changed(index(Row::MusicVolume)));
    }

    #[test]
    fn the_latency_line_is_worded_in_both_languages_with_the_rate_or_without() {
        let localizer = Localizer::builtin().unwrap();
        assert_eq!(
            latency_text(&localizer, 64, 48_000),
            "\u{2248}1.3 ms of output latency at 48 kHz"
        );
        assert_eq!(
            latency_text(&localizer, 64, 44_100),
            "\u{2248}1.5 ms of output latency at 44.1 kHz"
        );
        // The rate is not known: it is not named.
        assert_eq!(
            latency_text(&localizer, 480, 0),
            "\u{2248}10 ms of output latency"
        );
        localizer.set_language("ru").unwrap();
        assert_eq!(
            latency_text(&localizer, 64, 44_100),
            "\u{2248}1,5 \u{43c}\u{441} \u{437}\u{430}\u{434}\u{435}\u{440}\u{436}\u{43a}\u{438} \u{432}\u{44b}\u{432}\u{43e}\u{434}\u{430} \u{43f}\u{440}\u{438} 44,1 \u{43a}\u{413}\u{446}"
        );
    }

    #[test]
    fn the_latency_row_is_a_dynamic_note_under_the_buffer_size() {
        let (rows, _) = rows();
        let localizer = Localizer::builtin().unwrap();
        let labels = rows.labels(&localizer);
        let latency = index(Row::BufferLatency);
        assert_eq!(latency, index(Row::BufferFrames) + 1);
        assert!(labels.rows[latency].dynamic_label);
        assert_eq!(Row::BufferLatency.group(), Row::BufferFrames.group());
        assert_eq!(Row::BufferLatency.section(), section::AUDIO);
    }

    #[test]
    fn the_new_icons_mark_the_log_the_bug_and_the_project() {
        let icon = |row: Row| row.icon();
        assert_eq!(icon(Row::OpenLogFile), Some(ButtonIcon::Msdf(Icon::File)));
        assert_eq!(icon(Row::FeedbackBug), Some(ButtonIcon::Msdf(Icon::Bug)));
        assert_eq!(
            icon(Row::FeedbackHome),
            Some(ButtonIcon::Msdf(Icon::Branch))
        );
    }

    fn out_dev(key: &str, name: Option<&str>) -> OutputDevice {
        OutputDevice {
            key: key.into(),
            name: name.map(Into::into),
        }
    }

    fn offset_of(rows: &Rows, s: &Settings) -> f64 {
        match rows.kind(Row::GlobalOffset, s) {
            RowKind::Slider { value, .. } => value,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_offset_row_edits_the_open_devices_entry() {
        let (mut rows, mut s) = rows();
        let (a, b) = (
            out_dev("pipewire:a", Some("Headphones")),
            out_dev("pipewire:b", None),
        );
        let at = index(Row::GlobalOffset);
        rows.set_output_device(a.clone());
        // The first edit creates the entry; the global offset stays.
        rows.apply(&mut s, at, RowValue::Slider(20.0));
        assert_eq!(s.timing.device_offsets.get("pipewire:a"), Some(&20.0));
        assert_eq!(s.timing.global_offset_ms, 0.0);
        assert_eq!(s.timing.effective_offset(&a.key), 20.0);
        assert_eq!(offset_of(&rows, &s), 20.0);
        // The other device has no entry: the global offset.
        rows.set_output_device(b.clone());
        assert_eq!(s.timing.effective_offset(&b.key), 0.0);
        assert_eq!(offset_of(&rows, &s), 0.0);
        assert!(!rows.is_changed(at, &s));
        // Back: the entry again, and it survives a save and a load.
        rows.set_output_device(a.clone());
        assert_eq!(s.timing.effective_offset(&a.key), 20.0);
        assert!(rows.is_changed(at, &s));
        let loaded = crate::settings::file::from_toml_str(
            &crate::settings::file::to_toml_string(&s).unwrap(),
        );
        assert_eq!(loaded.settings.timing.effective_offset(&a.key), 20.0);
        assert_eq!(loaded.settings.timing.effective_offset(&b.key), 0.0);
    }

    #[test]
    fn with_the_flag_off_the_offset_row_edits_the_global_offset() {
        let (mut rows, mut s) = rows();
        rows.set_output_device(out_dev("pipewire:a", None));
        rows.apply(&mut s, index(Row::OffsetPerDevice), RowValue::Toggle(false));
        rows.apply(&mut s, index(Row::GlobalOffset), RowValue::Slider(7.0));
        assert_eq!(s.timing.global_offset_ms, 7.0);
        assert!(s.timing.device_offsets.is_empty());
        assert_eq!(offset_of(&rows, &s), 7.0);
        // Without an open output the global offset is edited too.
        let (rows, mut s) = (Rows::new(&s), Settings::default());
        rows.apply(&mut s, index(Row::GlobalOffset), RowValue::Slider(3.0));
        assert_eq!(s.timing.global_offset_ms, 3.0);
    }

    #[test]
    fn resetting_the_offset_row_removes_the_devices_entry() {
        let (mut rows, mut s) = rows();
        let at = index(Row::GlobalOffset);
        s.timing.global_offset_ms = 4.0;
        rows.set_output_device(out_dev("pipewire:a", None));
        rows.apply(&mut s, at, RowValue::Slider(-9.0));
        assert_eq!(rows.reset(&mut s, at), Some(RowValue::Slider(4.0)));
        assert!(s.timing.device_offsets.is_empty());
        assert_eq!(offset_of(&rows, &s), 4.0);
        assert_eq!(s.timing.global_offset_ms, 4.0);
        assert!(!rows.is_changed(at, &s));
    }

    #[test]
    fn the_device_line_names_the_device_and_shows_only_with_the_flag() {
        let (mut rows, mut s) = rows();
        let localizer = Localizer::builtin().unwrap();
        rows.set_output_device(out_dev("pipewire:a", Some("Headphones")));
        assert!(rows.offset_device_text(&localizer).contains("Headphones"));
        rows.set_output_device(out_dev("pipewire:x.y", None));
        assert!(rows.offset_device_text(&localizer).contains("x.y"));
        rows.set_output_device(out_dev("pipewire:default", None));
        assert!(
            rows.offset_device_text(&localizer)
                .contains("System default")
        );
        let mut screen = SettingsScreen::new(&rows.specs(&s), SECTIONS);
        let at = index(Row::OffsetDevice);
        rows.refresh(&mut screen, &s);
        assert!(!screen.is_hidden(at));
        s.timing.offset_per_device = false;
        rows.refresh(&mut screen, &s);
        assert!(screen.is_hidden(at));
    }

    #[test]
    fn device_offsets_are_rounded_on_save() {
        let mut s = Settings::default();
        s.timing.device_offsets.insert("pipewire:a".into(), 12.4);
        round_for_save(&mut s);
        assert_eq!(s.timing.device_offsets["pipewire:a"], 12.0);
    }
}

#[cfg(test)]
mod fit_tests {
    use std::sync::Arc;

    use slam_text::FontRegistry;
    use slam_ui::settings_screen::RowKind;
    use slam_ui::theme::Theme;
    use slam_ui::widgets::{ButtonLayout, ButtonView, SegmentedView};

    use super::*;

    #[test]
    fn russian_window_mode_and_slider_labels_fit_without_shrinking() {
        use slam_text::{LayoutContext, TextStyle, UI_FAMILY};
        use slam_ui::settings_screen::{LINE_CELLS, measure_rows, panel::panel_layout};

        let localizer = Localizer::builtin().unwrap();
        localizer.set_language("ru").unwrap();
        let settings = Settings::default();
        let rows = Rows::new(&settings);
        let labels = rows.labels(&localizer);
        let specs = rows.specs(&settings);
        let fonts = Arc::new(FontRegistry::with_builtin());
        let family = fonts.family(UI_FAMILY).unwrap();
        let menu = Theme::default();
        let theme = menu.settings();
        let mut ctx = LayoutContext::new();

        for (window_width, window_height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
            let layout = panel_layout(window_width, window_height, &menu);
            let scale = layout.scale;
            let grow = measure_rows(Arc::clone(&fonts), &layout, &specs, &labels);
            let face = TextStyle::new(family, theme.font_weight, theme.value_text_size * scale);

            let mode = Row::ScreenMode as usize;
            let fullscreen = &labels.rows[mode].options[2];
            let segment = layout.segmented_at(0, 3).segment(2);
            let width = ctx.layout(&fonts, fullscreen, &face).width();
            assert!(
                width + theme.widget_pad * scale <= segment.width,
                "{fullscreen}"
            );

            let row = Row::PositionalHitsoundsLevel as usize;
            let off = &labels.rows[row].zero_text;
            let width = ctx.layout(&fonts, off, &face).width();
            let slider = layout.slider(0, grow[row]);
            assert!(
                width + 2.0 * slider.value_pad <= slider.value.width,
                "{off}"
            );
            assert!(slider.track.width > 0.0);

            let sensitivity = Row::Sensitivity as usize;
            assert_eq!(grow[sensitivity].hint, LINE_CELLS);
            let mut note = TextStyle::new(family, theme.font_weight, theme.note_size * scale);
            let room = layout.inner(0, slam_ui::settings_screen::FIELD_CELLS).width;
            note.max_width = Some(room - (theme.widget_toggle_width + theme.widget_pad) * scale);
            let mouse = &labels.rows[Row::HighPrecisionMouse as usize].hint;
            for paragraph in mouse.lines() {
                let wrapped = ctx.layout(&fonts, paragraph, &note);
                assert!(wrapped.lines().len() <= 2, "{paragraph}");
            }
        }
    }

    /// Every button, segmented control and skin action of the settings panel shows its whole
    /// text, in every language and at several window sizes: a label may shrink to fit but
    /// is never cut by an ellipsis.
    #[test]
    fn button_and_segment_labels_fit_in_both_languages() {
        let settings = Settings::default();
        let rows = Rows::new(&settings);
        let specs = rows.specs(&settings);
        let localizer = Localizer::builtin().unwrap();
        let registry = Arc::new(FontRegistry::with_builtin());
        let theme = Theme::default();
        let mut failures = Vec::new();
        let mut checked = 0;
        for language in ["en", "ru"] {
            localizer.set_language(language).unwrap();
            let labels = rows.labels(&localizer);
            for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
                let layout = slam_ui::settings_screen::panel::panel_layout(w, h, &theme);
                let grows = slam_ui::settings_screen::measure_rows(
                    Arc::clone(&registry),
                    &layout,
                    &specs,
                    &labels,
                );
                for (i, spec) in specs.iter().enumerate() {
                    let row = &labels.rows[i];
                    let slot = 0;
                    checked += usize::from(matches!(
                        spec.kind,
                        RowKind::Button
                            | RowKind::Primary
                            | RowKind::Hold
                            | RowKind::SkinActions
                            | RowKind::Segmented { .. }
                            | RowKind::SegmentedBare { .. }
                    ));
                    match spec.kind {
                        RowKind::Button | RowKind::Primary | RowKind::Hold if !row.shows_value => {
                            let text = if row.button.is_empty() {
                                &row.label
                            } else {
                                &row.button
                            };
                            let view = ButtonView::new(
                                Arc::clone(&registry),
                                theme.settings(),
                                text,
                                row.icon,
                            );
                            let mut view = if row.centred {
                                view.centred(row.external)
                            } else {
                                view.left_aligned(row.external)
                            };
                            let at = ButtonLayout::new(layout.button(slot), layout.scale);
                            if !view.fit(&at) {
                                failures.push(format!("{language} {w}: button {text:?}"));
                            }
                        }
                        RowKind::SkinActions => {
                            let rects = layout.skin_buttons_g(slot, grows[i]);
                            for (k, text) in row.options.iter().enumerate() {
                                let mut view = ButtonView::new(
                                    Arc::clone(&registry),
                                    theme.settings(),
                                    text,
                                    Some(slam_ui::widgets::ButtonIcon::Msdf(
                                        slam_ui::settings_screen::icons::Icon::Pen,
                                    )),
                                )
                                .with_wrap();
                                view.fit(&ButtonLayout::new(rects[k], layout.scale));
                                if view.label_height() > rects[k].height {
                                    failures.push(format!(
                                        "{language} {w}: skin action {text:?} needs more height"
                                    ));
                                }
                            }
                        }
                        RowKind::Segmented { .. } | RowKind::SegmentedBare { .. } => {
                            let mut view = SegmentedView::new(
                                Arc::clone(&registry),
                                theme.settings(),
                                &row.options,
                            );
                            let at = if matches!(spec.kind, RowKind::SegmentedBare { .. }) {
                                layout.segmented_bare(slot, row.options.len())
                            } else {
                                layout.segmented_at(slot, row.options.len())
                            };
                            if !view.fit(&at) {
                                failures
                                    .push(format!("{language} {w}: segments {:?}", row.options));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(checked > 50, "the test looked at {checked} rows");
        assert!(failures.is_empty(), "cut labels: {failures:#?}");
    }
}
