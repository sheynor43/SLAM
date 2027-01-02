//! The settings model and its defaults.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Serialize, Serializer};
use slam_audio::StreamConfig;
use slam_engine::EngineConfig;
use slam_engine::limiter::{InvalidRate, LimiterMode, MAX_HZ, MIN_HZ};
use slam_input::{
    DEFAULT_POSITION, DEFAULT_WINDOWED_SIZE, MAX_DISPLAY, MAX_SIDE, MIN_WINDOWED_SIZE, MouseButton,
    POSITION_RANGE, VideoDriver, WindowMode, WindowState,
};
use slam_osu::replay::Actions;
use slam_play::input::{Binding, Bindings, Input, MAX_BINDINGS};
use slam_play::metronome::MetronomeConfig;
use slam_play::{BackgroundSettings, FpsCorner, FpsMode};
use slam_ui::cursor::CursorStyle;
use slam_ui::song_select::{DifficultyInfo, GroupMode, SortMode};
use slam_ui::theme::{Animations, ColourScheme};
use slam_ui::toolbar::{
    DEFAULT_BLUR, DEFAULT_TRANSPARENCY, PinnedStyle, Repeat, ToolbarPlayer, ToolbarStyle,
    ToolbarVisibility,
};
use slam_ui::volume::OverlayStyle;

use super::keys;
use crate::backend::Renderer;

/// The draw frame rate: unlimited, a fixed rate or a multiple of the display's refresh rate
/// (ADR-0321).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawRate {
    Unlimited,
    Hz(f64),
    /// This many times the refresh rate: one of [`REFRESH_MULTIPLES`].
    Refresh(u8),
    /// A little under the refresh rate, with vertical sync: for a display with a variable
    /// refresh rate (ADR-0322).
    Vrr,
}

/// The multiples of the refresh rate a frame rate can follow, as lazer's `FrameSync`.
pub const REFRESH_MULTIPLES: [u8; 3] = [2, 4, 8];

/// The refresh rate of a display that does not tell its own, hertz.
// Ported from osu-framework 2026.1222.0: osu.Framework/Platform/GameHost.cs
// (`updateFrameSyncMode`: 60 when the window gives none)
pub const UNKNOWN_REFRESH_HZ: f64 = 60.0;

impl DrawRate {
    /// The limiter mode for this rate on a display of `refresh_hz`, 0 when not known.
    pub fn to_limiter(self, refresh_hz: f64) -> LimiterMode {
        let refresh = if refresh_hz > 0.0 {
            refresh_hz
        } else {
            UNKNOWN_REFRESH_HZ
        };
        match self {
            DrawRate::Unlimited => LimiterMode::Unlimited,
            DrawRate::Hz(hz) => LimiterMode::Hz(hz),
            DrawRate::Refresh(times) => {
                LimiterMode::Hz((refresh * f64::from(times)).clamp(MIN_FRAME_HZ, MAX_HZ))
            }
            // Ported from osu-framework 2026.1222.0: osu.Framework/Platform/GameHost.cs
            // (`updateFrameSyncMode`, `FrameSync.VSyncVRR`)
            // Under a slow display too: not raised to [`MIN_FRAME_HZ`].
            DrawRate::Vrr => {
                LimiterMode::Synced((refresh * 0.985).min(refresh - 2.0).clamp(MIN_HZ, MAX_HZ))
            }
        }
    }

    /// The rate in hertz on a display of `refresh_hz`, 0 for unlimited.
    pub fn hz(self, refresh_hz: f64) -> f64 {
        self.to_limiter(refresh_hz).hz().unwrap_or(0.0)
    }

    /// Checks a fixed rate against the limiter's range.
    pub fn validate(self) -> Result<DrawRate, InvalidRate> {
        match self {
            DrawRate::Hz(hz) if !(MIN_FRAME_HZ..=MAX_HZ).contains(&hz) => Err(InvalidRate),
            DrawRate::Refresh(times) if !REFRESH_MULTIPLES.contains(&times) => Err(InvalidRate),
            other => Ok(other),
        }
    }
}

impl From<LimiterMode> for DrawRate {
    fn from(mode: LimiterMode) -> DrawRate {
        match mode {
            LimiterMode::Unlimited => DrawRate::Unlimited,
            LimiterMode::Hz(hz) => DrawRate::Hz(hz),
            LimiterMode::Synced(_) => DrawRate::Vrr,
        }
    }
}

impl Serialize for DrawRate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            DrawRate::Unlimited => serializer.serialize_str("unlimited"),
            DrawRate::Vrr => serializer.serialize_str("vrr"),
            DrawRate::Hz(hz) => serializer.serialize_f64(*hz),
            DrawRate::Refresh(times) => serializer.collect_str(&format_args!("{times}x")),
        }
    }
}

/// The lowest fixed frame rate, hertz: a file with a lower one is read as this (a menu at
/// 1 Hz shows nothing, even the settings that set it).
pub const MIN_FRAME_HZ: f64 = 30.0;
/// The lowest update rate, hertz.
pub const MIN_UPDATE_HZ: f64 = 250.0;

/// A positive rate below [`MIN_FRAME_HZ`] raised to it; anything else as it is.
fn clamp_up(hz: f64) -> f64 {
    if hz > 0.0 && hz < MIN_FRAME_HZ {
        MIN_FRAME_HZ
    } else {
        hz
    }
}

impl DrawRate {
    /// Reads a TOML value: the string `unlimited` or `vrr` (any case), a multiple of the refresh rate
    /// (`2x`, `4x`, `8x`) or a number.
    pub fn from_value(value: &toml::Value) -> Result<DrawRate, String> {
        let rate = match value {
            toml::Value::String(s) if s.eq_ignore_ascii_case("unlimited") => DrawRate::Unlimited,
            toml::Value::String(s) if s.eq_ignore_ascii_case("vrr") => DrawRate::Vrr,
            toml::Value::String(s) => {
                let times = s.strip_suffix(['x', 'X']).and_then(|n| n.parse().ok());
                match times.filter(|times| REFRESH_MULTIPLES.contains(times)) {
                    Some(times) => DrawRate::Refresh(times),
                    None => {
                        return Err(format!(
                            "expected \"unlimited\", \"vrr\", \"2x\", \"4x\", \"8x\" or a number, got \"{s}\""
                        ));
                    }
                }
            }
            toml::Value::Float(f) => DrawRate::Hz(clamp_up(*f)),
            toml::Value::Integer(i) => DrawRate::Hz(clamp_up(*i as f64)),
            other => {
                return Err(format!(
                    "expected \"unlimited\", \"vrr\", \"2x\", \"4x\", \"8x\" or a number, got {}",
                    other.type_str()
                ));
            }
        };
        rate.validate().map_err(|e| format!("{e}"))
    }
}

/// Library locations.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Paths {
    /// The `Songs` directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub songs: Option<PathBuf>,
}

/// Interface settings (ADR-0088).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct General {
    /// Tag of a built-in interface language; `None` is English. Applied at start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Song titles and artists in the beatmap's own script (`TitleUnicode`,
    /// `ArtistUnicode`) instead of the romanised ones, where the beatmap has them; lazer's
    /// "Prefer metadata in original language" (ADR-0315). Applies live.
    pub original_metadata: bool,
    /// Whether the startup intro plays (ADR-0256); off, the menu comes out of black. Read
    /// at start.
    pub intro: bool,
    /// Whether the intro speaks its words (ADR-0256). Read at start.
    pub intro_voice: bool,
    /// Whether the interface effects (glow, motion) are on (ADR-0123). Applies live.
    pub effects: bool,
    /// Whether the menus' parallax is on (ADR-0136). Applies live, whatever `effects` says.
    pub parallax_enabled: bool,
    /// Strength of the menus' parallax, 0.0..=2.0 (ADR-0132, ADR-0136). Applies live.
    pub parallax: f64,
    /// Whether the menu backgrounds are blurred (ADR-0136). Applies live, whatever
    /// `effects` says.
    pub blur: bool,
    /// Depth of the background blur, 0.0..=2.0 times the theme's radius. Applies live.
    pub blur_strength: f64,
    /// Whether buttons, rows and panels cast shadows (ADR-0136). Applies live.
    pub shadows: bool,
    /// Strength of the shadows, 0.0..=2.0. Applies live.
    pub shadow_strength: f64,
    /// The menu cursor turns towards a drag (ADR-0136). Applies live.
    pub cursor_rotate: bool,
    /// The menu cursor spins while the pointer rests (ADR-0136). Applies live.
    pub cursor_spin: bool,
    /// The menu cursor leaves a trail (ADR-0136). Applies live.
    pub cursor_trail: bool,
    /// Size of the menu cursor (SLAM's pointer and the skin's cursor in the menus), a
    /// multiplier, 0.5..=2.0 (ADR-0184). Applies live; gameplay has its own size.
    pub menu_cursor_size: f64,
    /// The menu cursor sends a ring out at each press (ADR-0136). Applies live.
    pub cursor_ripple: bool,
    /// How much the interface moves (ADR-0210). Applies live.
    #[serde(serialize_with = "serialize_animations")]
    pub animations: Animations,
    /// Speed of the interface's animations, 0.5..=2.0 times (ADR-0210). Applies live.
    pub animation_speed: f64,
    /// Whether the keys' hints are shown next to the controls (ADR-0210). Applies live.
    pub show_hotkey_hints: bool,
    /// The main menu's tile of the project's links.
    pub menu_links: bool,
    /// Whether the welcome window was shown and closed (ADR-0269): it opens by itself until
    /// then.
    pub welcome_seen: bool,
    /// The version of the legal documents the player accepted (ADR-0281); 0: none.
    pub legal_accepted: u32,
    /// Which interface it is (ADR-0282).
    pub ui_style: UiStyle,
    /// The interface colour scheme (ADR-0117).
    #[serde(serialize_with = "serialize_colour_scheme")]
    pub colour_scheme: ColourScheme,
    /// The volume overlay's layout (ADR-0210).
    #[serde(serialize_with = "serialize_volume_overlay")]
    pub volume_overlay: OverlayStyle,
    /// Scale of the menus, in `slam_ui::theme::UI_SCALE_RANGE` in steps of 0.05 (ADR-0118).
    #[serde(serialize_with = "serialize_scale")]
    pub menu_scale: f32,
    /// Scale of the HUD, in `slam_ui::theme::UI_SCALE_RANGE` in steps of
    /// 0.05 (ADR-0118).
    #[serde(serialize_with = "serialize_scale")]
    pub game_scale: f32,
    /// What the main menu shows behind its content (ADR-0119).
    pub menu_background: MenuBackground,
    /// The cursor of the menus, the pause menu and the results (ADR-0124). Applies live.
    #[serde(serialize_with = "serialize_cursor_style")]
    pub menu_cursor: CursorStyle,
    /// Whether the top bar stays over the results screen (ADR-0249). Applies live.
    pub results_toolbar: ResultsToolbar,
    /// How the main menu's buttons come out of the logo (ADR-0186). Applies live.
    pub menu_style: MenuStyle,
    /// Whether the Discord status shows what the player does (ADR-0170). Applies live.
    pub discord_presence: bool,
    /// Whether SLAM is registered as the opener of osu! files (ADR-0204). Turning it on or
    /// off registers or removes the associations on a thread of its own.
    pub file_associations: bool,
    /// Whether the start-up offer to register the associations was shown (ADR-0204): it is
    /// shown once.
    pub file_associations_offered: bool,
    /// The file format of screenshots (ADR-0206). Read when a screenshot is taken.
    pub screenshot_format: ScreenshotFormat,
    /// JPEG quality of screenshots, 1..=100 (ADR-0206); not used for PNG.
    pub screenshot_quality: u8,
    /// The names of the settings rows pinned to the menus' toolbar, in the order they show
    /// (ADR-0168), at most [`General::MAX_PINNED`]. Unknown names are dropped on read.
    pub pinned_settings: Vec<String>,
    /// Alternative icons keyed by the setting's stable name (ADR-0222).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pinned_icons: BTreeMap<String, u8>,
    /// Toolbar items and the separator, in the chosen order (ADR-0222).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub toolbar_order: Vec<String>,
    /// The appearance of the menus' top toolbar (ADR-0218). Applies live.
    #[serde(serialize_with = "serialize_toolbar_style")]
    pub toolbar_style: ToolbarStyle,
    #[serde(serialize_with = "serialize_toolbar_visibility")]
    pub toolbar_visibility: ToolbarVisibility,
    /// How the toolbar's music player looks (ADR-0232). Applies live.
    #[serde(serialize_with = "serialize_toolbar_player")]
    pub toolbar_player: ToolbarPlayer,
    /// Where the toolbar's items stand, by item name (ADR-0235): an anchor and an offset in
    /// design units. Items without an entry stand where the default arrangement puts them.
    /// Applies live.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub toolbar_layout: BTreeMap<String, ToolbarSlot>,
    /// Items dropped on the toolbar snap to the grid (ADR-0235). Applies live.
    pub toolbar_grid_snap: bool,
    /// The grid's step in design units, 4..=64 (ADR-0235). Applies live.
    pub toolbar_grid_size: f64,
    /// How big the pill or the button of the player is in the bar, 0.75 to 1.5 (ADR-0233).
    pub toolbar_player_scale: f64,
    /// The playlist the menu music plays from; none for the library (ADR-0232).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_music_source: Option<String>,
    /// The player plays a playlist in random order (ADR-0232).
    pub player_shuffle: bool,
    /// What the player does at the end of a track (ADR-0232).
    #[serde(serialize_with = "serialize_player_repeat")]
    pub player_repeat: Repeat,
    /// How settings pinned to the toolbar are shown (ADR-0218). Applies live.
    #[serde(serialize_with = "serialize_pinned_style")]
    pub pinned_style: PinnedStyle,
    /// Toolbar transparency in Glass mode, 0.0..=1.0 (ADR-0218). Applies live.
    pub toolbar_transparency: f64,
    /// Toolbar background blur in Glass mode, 0.0..=1.0 (ADR-0218). Applies live.
    pub toolbar_blur: f64,
    /// Toolbar height in reference pixels, 28..=80 (ADR-0220). Applies live.
    pub toolbar_height: f64,
    /// Toolbar icon size, 0.25..=0.85 (ADR-0220). Applies live.
    pub toolbar_icon_size: f64,
    /// Size relative to the default.
    pub toolbar_chip_width: f64,
    /// Size relative to the default.
    pub toolbar_popup_width: f64,
    /// Size relative to the default.
    pub toolbar_popup_height: f64,
    /// Space above the toolbar in reference pixels, 0..=96 (ADR-0220). Applies live.
    pub toolbar_margin_top: f64,
    /// Space to the right of the toolbar in reference pixels, 0..=96 (ADR-0220). Applies live.
    pub toolbar_margin_right: f64,
    /// Space below the toolbar in reference pixels, 0..=96 (ADR-0220). Applies live.
    pub toolbar_margin_bottom: f64,
    /// Space to the left of the toolbar in reference pixels, 0..=96 (ADR-0220). Applies live.
    pub toolbar_margin_left: f64,
    /// Toolbar drop shadow strength, 0.0..=2.0 (ADR-0221). Independent of global shadows.
    pub toolbar_shadow_strength: f64,
    /// How far the Fade toolbar's gradient reaches below the bar, in bar heights,
    /// 0.0..=4.0. A visual tail only.
    pub toolbar_fade_length: f64,
}

impl General {
    /// The most settings that can be pinned to the toolbar.
    pub const MAX_PINNED: usize = slam_ui::toolbar::MAX_PINS;
    /// The grid's default step, and its limits (ADR-0235).
    pub const DEFAULT_GRID_SIZE: f64 = 16.0;
    pub const GRID_SIZE: std::ops::RangeInclusive<f64> = 4.0..=64.0;
    /// The offsets the toolbar's layout accepts, in design units.
    pub const MAX_OFFSET: f64 = 4000.0;
}

/// An item's place on the toolbar (ADR-0235): `anchor` is `left`, `centre` or `right`.
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct ToolbarSlot {
    pub anchor: String,
    pub offset: f64,
}

impl Default for General {
    fn default() -> Self {
        General {
            language: None,
            original_metadata: false,
            intro: true,
            intro_voice: true,
            effects: true,
            parallax_enabled: true,
            parallax: 1.0,
            blur: true,
            blur_strength: 1.0,
            shadows: true,
            shadow_strength: 1.0,
            cursor_rotate: true,
            cursor_spin: false,
            cursor_trail: true,
            menu_cursor_size: 0.8,
            cursor_ripple: true,
            animations: Animations::Full,
            animation_speed: 1.0,
            show_hotkey_hints: true,
            menu_links: true,
            welcome_seen: false,
            legal_accepted: 0,
            ui_style: UiStyle::default(),
            colour_scheme: ColourScheme::default(),
            volume_overlay: OverlayStyle::Rings,
            menu_scale: 0.8,
            game_scale: 1.0,
            menu_background: MenuBackground::default(),
            menu_cursor: CursorStyle::Slam,
            results_toolbar: ResultsToolbar::default(),
            menu_style: MenuStyle::default(),
            discord_presence: true,
            file_associations: false,
            file_associations_offered: false,
            screenshot_format: ScreenshotFormat::default(),
            screenshot_quality: DEFAULT_SCREENSHOT_QUALITY,
            pinned_settings: Vec::new(),
            pinned_icons: BTreeMap::new(),
            toolbar_order: Vec::new(),
            toolbar_style: ToolbarStyle::default(),
            toolbar_visibility: ToolbarVisibility::default(),
            toolbar_player: ToolbarPlayer::default(),
            toolbar_layout: BTreeMap::new(),
            toolbar_grid_snap: true,
            toolbar_grid_size: General::DEFAULT_GRID_SIZE,
            toolbar_player_scale: 1.0,
            menu_music_source: None,
            player_shuffle: false,
            player_repeat: Repeat::default(),
            pinned_style: PinnedStyle::default(),
            toolbar_transparency: DEFAULT_TRANSPARENCY,
            toolbar_blur: DEFAULT_BLUR,
            toolbar_height: 40.0,
            toolbar_icon_size: 0.50,
            toolbar_chip_width: 1.0,
            toolbar_popup_width: 1.0,
            toolbar_popup_height: 1.0,
            toolbar_margin_top: 12.0,
            toolbar_margin_right: 12.0,
            toolbar_margin_bottom: 0.0,
            toolbar_margin_left: 12.0,
            toolbar_shadow_strength: 1.0,
            toolbar_fade_length: f64::from(slam_ui::toolbar::DEFAULT_FADE_LENGTH),
        }
    }
}

fn serialize_toolbar_style<S: Serializer>(
    style: &ToolbarStyle,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(toolbar_style_name(*style))
}

pub(super) fn toolbar_style_name(style: ToolbarStyle) -> &'static str {
    match style {
        ToolbarStyle::Solid => "solid",
        ToolbarStyle::Glass => "glass",
        ToolbarStyle::Floating => "floating",
        ToolbarStyle::Fade => "fade",
    }
}

pub(super) fn toolbar_style_from_name(name: &str) -> Option<ToolbarStyle> {
    match name {
        "solid" => Some(ToolbarStyle::Solid),
        "glass" => Some(ToolbarStyle::Glass),
        "floating" => Some(ToolbarStyle::Floating),
        "fade" => Some(ToolbarStyle::Fade),
        _ => None,
    }
}

fn serialize_toolbar_visibility<S: Serializer>(
    visibility: &ToolbarVisibility,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(visibility.name())
}

fn serialize_toolbar_player<S: Serializer>(
    player: &ToolbarPlayer,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(player.name())
}

fn serialize_player_repeat<S: Serializer>(
    repeat: &Repeat,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(repeat.name())
}

fn serialize_pinned_style<S: Serializer>(
    style: &PinnedStyle,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(pinned_style_name(*style))
}

pub(super) fn pinned_style_name(style: PinnedStyle) -> &'static str {
    match style {
        PinnedStyle::Icons => "icons",
        PinnedStyle::Chips => "chips",
        PinnedStyle::Menu => "menu",
        PinnedStyle::Slider => "slider",
    }
}

pub(super) fn pinned_style_from_name(name: &str) -> Option<PinnedStyle> {
    match name {
        "icons" => Some(PinnedStyle::Icons),
        "chips" => Some(PinnedStyle::Chips),
        "menu" => Some(PinnedStyle::Menu),
        "slider" => Some(PinnedStyle::Slider),
        _ => None,
    }
}

/// The default JPEG quality of screenshots.
pub const DEFAULT_SCREENSHOT_QUALITY: u8 = 90;

/// The file format of screenshots (ADR-0206).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotFormat {
    /// Small files, as stable's.
    #[default]
    Jpeg,
    /// Lossless, for an exact comparison of skins and the HUD.
    Png,
}

impl ScreenshotFormat {
    pub const ALL: [ScreenshotFormat; 2] = [ScreenshotFormat::Jpeg, ScreenshotFormat::Png];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            ScreenshotFormat::Jpeg => "jpeg",
            ScreenshotFormat::Png => "png",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<ScreenshotFormat> {
        ScreenshotFormat::ALL.into_iter().find(|f| f.name() == name)
    }

    /// The extension of the files, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            ScreenshotFormat::Jpeg => "jpg",
            ScreenshotFormat::Png => "png",
        }
    }
}

fn serialize_animations<S: Serializer>(
    mode: &Animations,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(mode.name())
}

fn serialize_rules_profile<S: Serializer>(
    profile: &slam_osu::RulesProfile,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(profile.name())
}

fn serialize_cursor_style<S: Serializer>(
    style: &CursorStyle,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(style.name())
}

fn serialize_colour_scheme<S: Serializer>(
    scheme: &ColourScheme,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(scheme.name())
}

fn serialize_volume_overlay<S: Serializer>(
    style: &OverlayStyle,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(style.name())
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Mods/Input/ModSelectHotkeyStyle.cs
/// How letter keys toggle mods on the mod select panel (ADR-0155).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModHotkeyStyle {
    /// Lazer's: each letter row is a column, each letter a mod by its place in it.
    #[default]
    Sequential,
    /// Stable's: each mod has its own letter; a letter shared by two mods (D: DT, NC) goes
    /// from one to the next, Shift backwards.
    Classic,
}

impl ModHotkeyStyle {
    pub const ALL: [ModHotkeyStyle; 2] = [ModHotkeyStyle::Sequential, ModHotkeyStyle::Classic];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            ModHotkeyStyle::Sequential => "sequential",
            ModHotkeyStyle::Classic => "classic",
        }
    }

    pub fn from_name(name: &str) -> Option<ModHotkeyStyle> {
        ModHotkeyStyle::ALL.into_iter().find(|s| s.name() == name)
    }
}

fn serialize_mod_hotkeys<S: Serializer>(
    style: &ModHotkeyStyle,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(style.name())
}

fn serialize_difficulty_info<S: Serializer>(
    info: &DifficultyInfo,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(info.name())
}

fn serialize_sort<S: Serializer>(mode: &SortMode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(mode.name())
}

fn serialize_group<S: Serializer>(mode: &GroupMode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(mode.name())
}

/// Writes a scale as a two-decimal number, so that the file holds `1.05` and not the
/// `f32`'s widened `1.0499999523162842`.
fn serialize_scale<S: Serializer>(scale: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64((f64::from(*scale) * 100.0).round() / 100.0)
}

/// What the main menu shows behind its content (ADR-0119).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuBackground {
    /// The background of the beatmap whose music plays.
    #[default]
    Beatmap,
    /// The skin's menu background.
    Skin,
    /// A plain background.
    None,
}

impl MenuBackground {
    pub const ALL: [MenuBackground; 3] = [
        MenuBackground::Beatmap,
        MenuBackground::Skin,
        MenuBackground::None,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            MenuBackground::Beatmap => "beatmap",
            MenuBackground::Skin => "skin",
            MenuBackground::None => "none",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<MenuBackground> {
        MenuBackground::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// Where the menu sounds come from (ADR-0120).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuSounds {
    /// SLAM's own synthesized sounds.
    #[default]
    Slam,
    /// The skin's sounds.
    Skin,
    /// No menu sounds.
    Off,
}

impl MenuSounds {
    pub const ALL: [MenuSounds; 3] = [MenuSounds::Slam, MenuSounds::Skin, MenuSounds::Off];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            MenuSounds::Slam => "slam",
            MenuSounds::Skin => "skin",
            MenuSounds::Off => "off",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<MenuSounds> {
        MenuSounds::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Where the skin keys act (ADR-0201).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkinHotkeyScope {
    /// Menus, the pause and fail menus and the play itself.
    #[default]
    Everywhere,
    /// Not in the play itself.
    OutsidePlay,
    /// Only while no play is on.
    Menus,
}

impl SkinHotkeyScope {
    pub const ALL: [SkinHotkeyScope; 3] = [
        SkinHotkeyScope::Everywhere,
        SkinHotkeyScope::OutsidePlay,
        SkinHotkeyScope::Menus,
    ];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            SkinHotkeyScope::Everywhere => "everywhere",
            SkinHotkeyScope::OutsidePlay => "outside_play",
            SkinHotkeyScope::Menus => "menus",
        }
    }

    pub fn from_name(name: &str) -> Option<SkinHotkeyScope> {
        SkinHotkeyScope::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// When a play takes a look prepared again while it is on (ADR-0202).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReskinTiming {
    /// As soon as it is prepared, in the middle of the play too, as lazer.
    #[default]
    Now,
    /// In the next pause or fail menu (ADR-0096).
    Pause,
}

impl ReskinTiming {
    pub const ALL: [ReskinTiming; 2] = [ReskinTiming::Now, ReskinTiming::Pause];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            ReskinTiming::Now => "now",
            ReskinTiming::Pause => "pause",
        }
    }

    pub fn from_name(name: &str) -> Option<ReskinTiming> {
        ReskinTiming::ALL.into_iter().find(|t| t.name() == name)
    }
}

fn serialize_reskin_timing<S: Serializer>(
    timing: &ReskinTiming,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(timing.name())
}

fn serialize_skin_scope<S: Serializer>(
    scope: &SkinHotkeyScope,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(scope.name())
}

/// Skin choice (ADR-0051).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkinSettings {
    /// Folder name inside `Skins`, next to the songs folder; `None` plays on the default
    /// skin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Skin profile name, a file in `skin-profiles` of the data folder (ADR-0192); when set and
    /// readable it is played instead of `name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Where the skin keys (previous, next, random) act (ADR-0201).
    #[serde(serialize_with = "serialize_skin_scope")]
    pub hotkeys_scope: SkinHotkeyScope,
    /// Whether a switch by those keys shows a toast with the skin's name (ADR-0201).
    pub hotkey_toast: bool,
    /// When a running play takes its new look (ADR-0202).
    #[serde(serialize_with = "serialize_reskin_timing")]
    pub apply_in_play: ReskinTiming,
}

impl Default for SkinSettings {
    fn default() -> Self {
        SkinSettings {
            name: None,
            profile: None,
            hotkeys_scope: SkinHotkeyScope::default(),
            hotkey_toast: true,
            apply_in_play: ReskinTiming::default(),
        }
    }
}

/// Audio output and volumes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Audio {
    /// Backend name; validated when applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// Output device id; `None` follows the system default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub buffer_frames: u32,
    pub master_volume: f64,
    pub music_volume: f64,
    /// Gameplay hitsound volume, 0.0..=1.0, on top of the master volume.
    pub hitsound_volume: f64,
    /// Volume of the other sound effects, 0.0..=1.0, on top of the master volume.
    pub effects_volume: f64,
    /// Whether music plays on the main menu and the song select (ADR-0090).
    pub menu_music: bool,
    /// Volume of that music, 0.0..=1.0, on top of the master and music volumes.
    pub menu_music_volume: f64,
    /// Whether the music goes quieter while the window is not in focus.
    pub quieter_unfocused: bool,
    /// How loud the music is then, 0.0..=1.0 of its volume (lazer's `VolumeInactive`, 25%).
    pub unfocused_volume: f64,
    /// Start delay of the gameplay hitsounds (ADR-0077).
    pub hitsound_delay: HitsoundDelay,
    /// How far hitsounds pan with the object's horizontal position, 0.0..=1.0 in steps of
    /// 0.01; 0 turns it off (lazer's `OsuSetting.PositionalHitsoundsLevel`, ADR-0087).
    pub positional_hitsounds_level: f32,
    /// Where the menu sounds come from (ADR-0120).
    pub menu_sounds: MenuSounds,
    /// Volume of the interface sounds, 0.0..=1.0, on top of the effects volume (ADR-0255).
    pub menu_sounds_volume: f64,
    /// Single interface sounds set apart from the rest, by the sound's name (ADR-0255).
    /// Those as they come have no entry.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sounds: BTreeMap<String, SoundSettings>,
}

/// Where one interface sound comes from (ADR-0255).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundSource {
    Slam,
    Skin,
    /// The player's file.
    File,
}

impl SoundSource {
    pub const ALL: [SoundSource; 3] = [SoundSource::Slam, SoundSource::Skin, SoundSource::File];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            SoundSource::Slam => "slam",
            SoundSource::Skin => "skin",
            SoundSource::File => "file",
        }
    }

    pub fn from_name(name: &str) -> Option<SoundSource> {
        SoundSource::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// How one interface sound plays (ADR-0255).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SoundSettings {
    pub on: bool,
    /// `None`: as [`Audio::menu_sounds`] says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<SoundSource>,
    /// The file's name in the sounds folder of the data folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub volume: f64,
    /// In semitones.
    pub pitch: f64,
    /// Share of the sound's own length.
    pub length: f64,
}

impl SoundSettings {
    pub const VOLUME_RANGE: std::ops::RangeInclusive<f64> = 0.0..=2.0;
    pub const PITCH_RANGE: std::ops::RangeInclusive<f64> = -12.0..=12.0;
    pub const LENGTH_RANGE: std::ops::RangeInclusive<f64> = 0.25..=1.0;
}

impl SoundSettings {
    /// Whether it plays otherwise than it comes. A file kept for later, while another
    /// source plays, does not count.
    pub fn is_changed(&self) -> bool {
        let file = self
            .file
            .as_ref()
            .filter(|_| self.source == Some(SoundSource::File));
        let heard = SoundSettings {
            file: file.cloned(),
            ..self.clone()
        };
        heard != SoundSettings::default()
    }
}

impl Default for SoundSettings {
    fn default() -> SoundSettings {
        SoundSettings {
            on: true,
            source: None,
            file: None,
            volume: 1.0,
            pitch: 0.0,
            length: 1.0,
        }
    }
}

impl Audio {
    /// How the interface sound called `name` plays.
    pub fn sound(&self, name: &str) -> SoundSettings {
        self.sounds.get(name).cloned().unwrap_or_default()
    }

    /// Changes the interface sound called `name`; one left as it comes loses its entry.
    pub fn edit_sound(&mut self, name: &str, edit: impl FnOnce(&mut SoundSettings)) {
        let mut sound = self.sound(name);
        edit(&mut sound);
        if sound == SoundSettings::default() {
            self.sounds.remove(name);
        } else {
            self.sounds.insert(name.to_owned(), sound);
        }
    }
}

/// Extra delay of a stable hitsound over a SLAM one, click to sound, milliseconds
/// (ADR-0077). Estimated from published measurements, not measured (ADR-0079).
pub const STABLE_HITSOUND_DELAY_MS: f64 = 20.0;

/// When gameplay hitsounds start after the judgement (ADR-0077).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HitsoundDelay {
    /// From the next audio buffer.
    #[default]
    None,
    /// [`STABLE_HITSOUND_DELAY_MS`] later, as stable players are used to.
    Stable,
}

impl HitsoundDelay {
    pub const ALL: [HitsoundDelay; 2] = [HitsoundDelay::None, HitsoundDelay::Stable];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            HitsoundDelay::None => "none",
            HitsoundDelay::Stable => "stable",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<HitsoundDelay> {
        HitsoundDelay::ALL.into_iter().find(|d| d.name() == name)
    }

    /// The delay for the mixer's hitsound group.
    pub fn ms(self) -> f64 {
        match self {
            HitsoundDelay::None => 0.0,
            HitsoundDelay::Stable => STABLE_HITSOUND_DELAY_MS,
        }
    }
}

/// How the key overlay looks (ADR-0113, ADR-0167): stable's four keys or lazer's three, each
/// with stable's or lazer's animation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyOverlayAnimation {
    /// Four keys, animated as in stable.
    #[default]
    Stable,
    /// Lazer's three keys, animated as in stable.
    StableThree,
    /// Lazer's three keys, animated as in lazer.
    LazerThree,
    /// Four keys, animated as in lazer.
    Lazer,
}

impl KeyOverlayAnimation {
    pub const ALL: [KeyOverlayAnimation; 4] = [
        KeyOverlayAnimation::Stable,
        KeyOverlayAnimation::StableThree,
        KeyOverlayAnimation::LazerThree,
        KeyOverlayAnimation::Lazer,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            KeyOverlayAnimation::Stable => "stable",
            KeyOverlayAnimation::StableThree => "stable_three",
            KeyOverlayAnimation::LazerThree => "lazer_three",
            KeyOverlayAnimation::Lazer => "lazer",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<KeyOverlayAnimation> {
        KeyOverlayAnimation::ALL
            .into_iter()
            .find(|a| a.name() == name)
    }
}

impl From<KeyOverlayAnimation> for slam_play::key_overlay::KeyStyle {
    fn from(style: KeyOverlayAnimation) -> Self {
        use slam_play::key_overlay::KeyAnimation;
        let (animation, three_keys) = match style {
            KeyOverlayAnimation::Stable => (KeyAnimation::Stable, false),
            KeyOverlayAnimation::StableThree => (KeyAnimation::Stable, true),
            KeyOverlayAnimation::LazerThree => (KeyAnimation::Lazer, true),
            KeyOverlayAnimation::Lazer => (KeyAnimation::Lazer, false),
        };
        slam_play::key_overlay::KeyStyle {
            animation,
            three_keys,
        }
    }
}

impl Default for Audio {
    fn default() -> Audio {
        Audio {
            backend: None,
            device: None,
            buffer_frames: StreamConfig::default().buffer_frames,
            master_volume: 1.0,
            music_volume: 1.0,
            hitsound_volume: 1.0,
            effects_volume: 1.0,
            menu_music: true,
            menu_music_volume: 1.0,
            quieter_unfocused: true,
            unfocused_volume: 0.25,
            hitsound_delay: HitsoundDelay::default(),
            positional_hitsounds_level: slam_play::gameplay_sounds::DEFAULT_POSITIONAL_LEVEL,
            menu_sounds: MenuSounds::default(),
            menu_sounds_volume: 1.0,
            sounds: BTreeMap::new(),
        }
    }
}

/// Timing offsets.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Timing {
    /// Global audio offset in milliseconds, in [`Timing::OFFSET_RANGE`].
    pub global_offset_ms: f64,
    /// Each output device has its own offset (ADR-0231).
    pub offset_per_device: bool,
    /// Offsets by device key (`<backend>:<id>`), milliseconds in [`Timing::OFFSET_RANGE`].
    pub device_offsets: BTreeMap<String, f64>,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            global_offset_ms: 0.0,
            offset_per_device: true,
            device_offsets: BTreeMap::new(),
        }
    }
}

impl Timing {
    /// Allowed global offset, milliseconds.
    pub const OFFSET_RANGE: std::ops::RangeInclusive<f64> = -500.0..=500.0;

    /// The offset that applies on the output device `key` (ADR-0231): its own entry when
    /// each device has one and this one is set, else the global offset. Does not allocate.
    pub fn effective_offset(&self, key: &str) -> f64 {
        if self.offset_per_device
            && let Some(own) = self.device_offsets.get(key)
        {
            return *own;
        }
        self.global_offset_ms
    }
}

/// The window's mode, display, sizes (ADR-0070), windowed position and focus behaviour
/// (ADR-0073), as [`WindowState`] and the rest of [`slam_input::WindowSettings`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Window {
    #[serde(serialize_with = "serialize_window_mode")]
    pub mode: WindowMode,
    /// Video mode size of the fullscreen mode in pixels; `None` is the display's own
    /// size ("native" in the file, lazer's 9999×9999).
    #[serde(serialize_with = "serialize_fullscreen_size")]
    pub fullscreen_size: Option<[u16; 2]>,
    /// Size of the windowed mode in points.
    #[serde(serialize_with = "serialize_size")]
    pub windowed_size: [u16; 2],
    /// Index in the OS display list; a missing display means the primary one.
    pub display: u8,
    /// Place of the windowed mode: fractions of the display's free space, each in
    /// [`Window::POSITION_RANGE`], as lazer's `WindowedPositionX/Y`.
    #[serde(serialize_with = "serialize_position")]
    pub windowed_position: [f32; 2],
    /// Minimise on focus loss in fullscreen, as lazer's `MinimiseOnFocusLossInFullscreen`.
    pub minimise_on_focus_loss: bool,
    /// The video driver SDL uses on Linux; read once at startup, so a change applies after
    /// a restart (ADR-0097).
    #[serde(serialize_with = "serialize_video_driver")]
    pub video_driver: VideoDriver,
    /// The renderer on Windows; read when the window is made, so a change applies after a
    /// restart. Ignored elsewhere, where OpenGL runs (ADR-0104).
    #[serde(serialize_with = "serialize_renderer")]
    pub renderer: RendererChoice,
}

impl Window {
    /// Smallest fullscreen size, as lazer's `SizeFullscreen` minimum.
    pub const MIN_FULLSCREEN_SIZE: [u16; 2] = [320, 240];
    pub const MIN_WINDOWED_SIZE: [u16; 2] = MIN_WINDOWED_SIZE;
    /// Largest side of either size the window can be asked for.
    pub const MAX_SIDE: u16 = MAX_SIDE;
    pub const MAX_DISPLAY: u8 = MAX_DISPLAY;
    pub const POSITION_RANGE: std::ops::RangeInclusive<f32> = POSITION_RANGE;

    /// What the window applies.
    pub fn state(&self) -> WindowState {
        WindowState {
            mode: self.mode,
            display: self.display,
            fullscreen_size: self.fullscreen_size,
            windowed_size: self.windowed_size,
        }
    }

    /// Whether `size` fits between `min` and [`Window::MAX_SIDE`].
    pub fn size_fits(size: [u16; 2], min: [u16; 2]) -> bool {
        size[0] >= min[0] && size[1] >= min[1] && size.iter().all(|&side| side <= MAX_SIDE)
    }
}

impl Default for Window {
    fn default() -> Window {
        Window {
            mode: WindowMode::DEFAULT,
            fullscreen_size: None,
            windowed_size: DEFAULT_WINDOWED_SIZE,
            display: 0,
            windowed_position: DEFAULT_POSITION,
            minimise_on_focus_loss: true,
            video_driver: VideoDriver::Auto,
            renderer: RendererChoice::default(),
        }
    }
}

/// The name of `mode` in the settings file.
pub fn window_mode_name(mode: WindowMode) -> &'static str {
    match mode {
        WindowMode::Windowed => "windowed",
        WindowMode::Borderless => "borderless",
        WindowMode::Fullscreen => "fullscreen",
    }
}

pub fn window_mode_from_name(name: &str) -> Option<WindowMode> {
    [
        WindowMode::Windowed,
        WindowMode::Borderless,
        WindowMode::Fullscreen,
    ]
    .into_iter()
    .find(|&mode| window_mode_name(mode) == name)
}

/// Reads `"WIDTHxHEIGHT"`, as `"1920x1080"`.
pub fn parse_size(text: &str) -> Option<[u16; 2]> {
    let (w, h) = text.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}

/// The renderer the settings offer (ADR-0104); there is no "auto", it would be one of the
/// two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererChoice {
    OpenGl,
    D3d11,
}

/// Direct3D 11 on Windows (ADR-0294), OpenGL elsewhere.
impl Default for RendererChoice {
    fn default() -> RendererChoice {
        if cfg!(windows) {
            RendererChoice::D3d11
        } else {
            RendererChoice::OpenGl
        }
    }
}

impl RendererChoice {
    pub const ALL: [RendererChoice; 2] = [RendererChoice::OpenGl, RendererChoice::D3d11];

    /// The name in the settings file.
    pub fn as_str(self) -> &'static str {
        match self {
            RendererChoice::OpenGl => "opengl",
            RendererChoice::D3d11 => "d3d11",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<RendererChoice> {
        RendererChoice::ALL.into_iter().find(|r| r.as_str() == name)
    }

    /// The backend to ask for: each falls back to the other when it cannot start
    /// (ADR-0104, ADR-0105).
    pub fn to_backend(self) -> Renderer {
        match self {
            RendererChoice::OpenGl => Renderer::PreferOpenGl,
            RendererChoice::D3d11 => Renderer::Auto,
        }
    }
}

fn serialize_renderer<S: Serializer>(
    renderer: &RendererChoice,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(renderer.as_str())
}

fn serialize_video_driver<S: Serializer>(
    driver: &VideoDriver,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(driver.as_str())
}

fn serialize_window_mode<S: Serializer>(
    mode: &WindowMode,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(window_mode_name(*mode))
}

/// Each fraction as its shortest `f32` text, so the file reads `0.3`, not
/// `0.30000001192092896`.
fn serialize_position<S: Serializer>(
    position: &[f32; 2],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let decimal = |v: f32| v.to_string().parse::<f64>().unwrap_or(f64::from(v));
    position.map(decimal).serialize(serializer)
}

fn serialize_size<S: Serializer>(size: &[u16; 2], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&format_args!("{}x{}", size[0], size[1]))
}

fn serialize_fullscreen_size<S: Serializer>(
    size: &Option<[u16; 2]>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match size {
        Some(size) => serialize_size(size, serializer),
        None => serializer.serialize_str("native"),
    }
}

/// Update and draw rates.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub update_hz: f64,
    /// Draw rate during gameplay.
    pub draw: DrawRate,
    /// Draw rate on every other screen (ADR-0047).
    pub menu_draw: DrawRate,
    /// Show the FPS counter (lazer's `ShowFpsDisplay`; ADR-0053).
    pub show_fps: bool,
    /// The window corner of the FPS counter (ADR-0060).
    #[serde(serialize_with = "serialize_corner")]
    pub fps_corner: FpsCorner,
    /// The screens the FPS counter shows on (ADR-0060).
    pub fps_screens: FpsScreens,
    /// What the FPS counter shows (ADR-0138); lazer's counter by default.
    #[serde(serialize_with = "serialize_fps_mode")]
    pub fps_mode: FpsMode,
}

/// Where the FPS counter shows (ADR-0060); lazer shows it everywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FpsScreens {
    #[default]
    Everywhere,
    Gameplay,
    Menus,
}

impl FpsScreens {
    pub const ALL: [FpsScreens; 3] = [
        FpsScreens::Everywhere,
        FpsScreens::Gameplay,
        FpsScreens::Menus,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            FpsScreens::Everywhere => "everywhere",
            FpsScreens::Gameplay => "gameplay",
            FpsScreens::Menus => "menus",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<FpsScreens> {
        FpsScreens::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Whether the counter shows while the play is (`true`) or is not on top.
    pub fn shows(self, gameplay: bool) -> bool {
        match self {
            FpsScreens::Everywhere => true,
            FpsScreens::Gameplay => gameplay,
            FpsScreens::Menus => !gameplay,
        }
    }
}

/// The name of a corner in the settings file.
pub fn corner_name(corner: FpsCorner) -> &'static str {
    match corner {
        FpsCorner::TopLeft => "top_left",
        FpsCorner::TopRight => "top_right",
        FpsCorner::BottomLeft => "bottom_left",
        FpsCorner::BottomRight => "bottom_right",
    }
}

/// The corner called `name`.
pub fn corner_from_name(name: &str) -> Option<FpsCorner> {
    FpsCorner::ALL.into_iter().find(|c| corner_name(*c) == name)
}

fn serialize_corner<S: Serializer>(corner: &FpsCorner, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(corner_name(*corner))
}

fn serialize_fps_mode<S: Serializer>(mode: &FpsMode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(mode.name())
}

impl Default for Frame {
    fn default() -> Frame {
        let engine = EngineConfig::default();
        Frame {
            update_hz: engine.update_hz,
            draw: engine.draw.into(),
            menu_draw: engine.draw.into(),
            show_fps: false,
            fps_corner: FpsCorner::default(),
            fps_screens: FpsScreens::default(),
            fps_mode: FpsMode::default(),
        }
    }
}

/// HUD options (ADR-0109).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HudSettings {
    /// Id of the active HUD layout: `builtin:*` or a user layout's folder name.
    pub layout: String,
    /// Size of the hit error meter of the "as in stable" layout, 0.5..=2. Any other layout
    /// has the meter's size of its own (ADR-0252).
    pub stable_meter_scale: f32,
    /// Whether plays show the table of scores of a layout that has one (lazer's
    /// `GameplayLeaderboard`).
    pub leaderboard: bool,
}

impl HudSettings {
    /// The factor of the meter's size in the active layout.
    pub fn meter_scale(&self) -> f32 {
        if self.layout == slam_ui::hud_layout::Builtin::Stable.id() {
            self.stable_meter_scale
        } else {
            1.0
        }
    }
}

impl Default for HudSettings {
    fn default() -> HudSettings {
        HudSettings {
            layout: "builtin:stable".to_owned(),
            stable_meter_scale: 1.0,
            leaderboard: true,
        }
    }
}

/// The results screen (ADR-0301).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResultsSettings {
    /// Id of the results layout: one of [`slam_ui::results::choice::ResultsChoice`]'s, or
    /// one of the player's own in `<data>/results-layouts/`. Applies live.
    pub layout: String,
}

impl ResultsSettings {
    /// The layout chosen; an unknown id, and the player's own layouts, which are made of
    /// SLAM's parts, are SLAM's.
    pub fn choice(&self) -> slam_ui::results::choice::ResultsChoice {
        slam_ui::results::choice::ResultsChoice::from_id(&self.layout).unwrap_or_default()
    }

    /// Whether the layout chosen is one of the player's own.
    pub fn is_own(&self) -> bool {
        slam_ui::results::choice::ResultsChoice::from_id(&self.layout).is_none()
    }
}

impl Default for ResultsSettings {
    fn default() -> ResultsSettings {
        ResultsSettings {
            layout: slam_ui::results::choice::ResultsChoice::default()
                .id()
                .to_owned(),
        }
    }
}

/// Song select options.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SongSelect {
    /// Dim of the song select's background, 0 ..= 1 (ADR-0098).
    pub background_dim: f64,
    /// Height of a set row in the song list, in theme reference pixels, 48..=120
    /// (ADR-0149: lazer's 72).
    pub set_height: f32,
    /// Height of a difficulty row, 30..=90 (ADR-0149: lazer's 45).
    pub difficulty_height: f32,
    /// Multipliers of the info panel's width and height, 0.5..=1.5 (ADR-0168).
    pub info_width: f32,
    pub info_height: f32,
    /// Whether the info panel's width follows its texts (ADR-0168).
    pub info_auto_width: bool,
    /// Strength of the song list's arc, 0..=2 (ADR-0172): 1 is lazer's, 0 a straight column.
    pub curve: f32,
    /// What a difficulty row shows beside its name (ADR-0151).
    #[serde(serialize_with = "serialize_difficulty_info")]
    pub difficulty_info: DifficultyInfo,
    /// How letter keys toggle mods on the mod select panel (ADR-0155).
    #[serde(serialize_with = "serialize_mod_hotkeys")]
    pub mod_hotkeys: ModHotkeyStyle,
    /// Height of the beatmap thumbnails in the song list (ADR-0127).
    pub thumbnails: Thumbnails,
    /// Where a set's thumbnail goes: left of the text or over the whole plate (ADR-0174).
    pub thumbnail_style: ThumbnailStyle,
    /// Whether the selected set's card shows the pattern of triangles (ADR-0210).
    pub selected_pattern: bool,
    /// The footer's pinned mod presets (ADR-0175): each a set of mods with their settings
    /// as text (`HD DT(speed_change=1.3)`), at most [`crate::mod_presets::MAX`].
    pub mod_presets: Vec<String>,
    /// The filter row under the search line (ADR-0210): how the sets are ordered and grouped,
    /// the collection by name (empty: all beatmaps), and the star range in half stars
    /// (`star_max` at 10 puts no limit on the stars).
    #[serde(serialize_with = "serialize_sort")]
    pub sort: SortMode,
    #[serde(serialize_with = "serialize_group")]
    pub group: GroupMode,
    pub collection: String,
    #[serde(serialize_with = "serialize_scale")]
    pub star_min: f32,
    #[serde(serialize_with = "serialize_scale")]
    pub star_max: f32,
}

impl SongSelect {
    /// The filter row's choices as the song select takes them.
    pub fn filter_choice(&self) -> slam_ui::song_select::FilterChoice {
        slam_ui::song_select::FilterChoice {
            sort: self.sort,
            group: self.group,
            collection: self.collection.clone(),
            star_min: self.star_min,
            star_max: self.star_max,
        }
    }
}

impl Default for SongSelect {
    fn default() -> SongSelect {
        SongSelect {
            background_dim: 0.58,
            set_height: 72.0,
            difficulty_height: 45.0,
            info_width: 1.0,
            info_height: 1.0,
            info_auto_width: false,
            curve: 1.0,
            difficulty_info: DifficultyInfo::Stars,
            mod_hotkeys: ModHotkeyStyle::Sequential,
            thumbnails: Thumbnails::default(),
            thumbnail_style: ThumbnailStyle::default(),
            selected_pattern: true,
            mod_presets: Vec::new(),
            sort: SortMode::default(),
            group: GroupMode::default(),
            collection: String::new(),
            star_min: 0.0,
            star_max: slam_ui::song_select::STAR_MAX,
        }
    }
}

/// Where a set row's thumbnail goes (ADR-0174).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThumbnailStyle {
    /// A small picture left of the texts (ADR-0127).
    Left,
    /// The set's background over the whole plate, as lazer's (ADR-0210).
    #[default]
    Full,
}

impl Serialize for ThumbnailStyle {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl ThumbnailStyle {
    pub const ALL: [ThumbnailStyle; 2] = [ThumbnailStyle::Left, ThumbnailStyle::Full];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            ThumbnailStyle::Left => "left",
            ThumbnailStyle::Full => "full",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<ThumbnailStyle> {
        ThumbnailStyle::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// The height of the song list's thumbnails in pixels, or none (ADR-0127).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Thumbnails {
    Off,
    H64,
    #[default]
    H128,
    H256,
}

impl Serialize for Thumbnails {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl Thumbnails {
    pub const ALL: [Thumbnails; 4] = [
        Thumbnails::Off,
        Thumbnails::H64,
        Thumbnails::H128,
        Thumbnails::H256,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Thumbnails::Off => "off",
            Thumbnails::H64 => "64",
            Thumbnails::H128 => "128",
            Thumbnails::H256 => "256",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<Thumbnails> {
        Thumbnails::ALL.into_iter().find(|t| t.name() == name)
    }

    /// The thumbnails' height in pixels; `None` when off.
    pub fn height(self) -> Option<u32> {
        match self {
            Thumbnails::Off => None,
            Thumbnails::H64 => Some(64),
            Thumbnails::H128 => Some(128),
            Thumbnails::H256 => Some(256),
        }
    }
}

/// Gameplay options.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Gameplay {
    /// The rules profile plays follow (ADR-0150).
    #[serde(serialize_with = "serialize_rules_profile")]
    pub rules: slam_osu::RulesProfile,
    /// Background dim, 0 ..= 1.
    pub dim: f64,
    /// Gamma of the play's picture (ADR-0246): its colours are raised to 1 / gamma, so
    /// over 1 brightens. [`Gameplay::GAMMA_RANGE`]; 1 draws them as they are.
    pub gamma: f64,
    /// Whether [`Gameplay::gamma`] may go up to [`Gameplay::GAMMA_EXTENDED_RANGE`]
    /// (ADR-0249); off keeps it in [`Gameplay::GAMMA_RANGE`].
    pub extended_gamma: bool,
    /// Beatmap skin textures and configuration (lazer's `BeatmapSkins`): skin elements from the
    /// beatmap's folder. Colours stay under `beatmap_colours`, samples under `beatmap_hitsounds`.
    pub beatmap_skins: bool,
    /// With a skin profile, the beatmap's skin comes before the profile, as without one
    /// (ADR-0192); off: the profile comes first.
    pub beatmap_skin_over_profile: bool,
    /// Whether the screen before play (beatmap info and quick settings, ADR-0190) shows before a
    /// beatmap starts.
    pub player_loader: bool,
    pub beatmap_colours: bool,
    /// Play the beatmap's own hitsound samples (lazer's `BeatmapHitsounds`).
    pub beatmap_hitsounds: bool,
    /// Play the combo break sound on the first break of a play even when the break happens while
    /// the combo is already low (lazer's `OsuSetting.AlwaysPlayFirstComboBreak`, on by default).
    pub always_play_first_combo_break: bool,
    /// Shows the skin's warning arrows before a break ends (ADR-0142).
    pub warning_arrows: bool,
    /// The skip keys and button skip breaks too.
    pub skip_breaks: bool,
    /// Practice mode may start: its key and the fail menu's button (ADR-0262).
    pub practice: bool,
    pub playfield_border: PlayfieldBorder,
    /// Shows the skin's countdown before the first object, with its sounds (ADR-0142).
    pub countdown: bool,
    /// Plays the countdown's and the sections' sounds (ADR-0142).
    pub service_sounds: bool,
    /// What a break shows besides the warning arrows (ADR-0142).
    pub break_display: BreakDisplay,
    /// Block the Windows key while playing (lazer's `OsuSetting.GameplayDisableWinKey`, on by
    /// default; ADR-0094); on Linux, every shortcut of the desktop. Other platforms ignore it.
    pub disable_win_key: bool,
    pub mouse_buttons: bool,
    /// Sliders grow towards their end as they appear (lazer's `OsuRulesetSetting.SnakingInSliders`,
    /// on by default there; off in SLAM, ADR-0085).
    pub snaking_in: bool,
    /// Sliders shrink behind the ball (lazer's `OsuRulesetSetting.SnakingOutSliders`, on by
    /// default there; off in SLAM, ADR-0085).
    pub snaking_out: bool,
    /// Hit lighting on hit circles and slider ends (lazer's `OsuSetting.HitLighting`).
    pub hit_lighting: bool,
    /// Hit circles and slider ends grow and fade when hit (lazer's
    /// `OsuRulesetSetting.HitAnimations`); off: they are gone almost at once.
    pub hit_animations: bool,
    /// Shows combo burst images and plays their sounds at combo milestones.
    pub combo_bursts: bool,
    /// Shows the key overlay during play (lazer's `OsuSetting.KeyOverlay`, ADR-0113).
    pub key_overlay: bool,
    /// How the key overlay's keys light up (ADR-0113).
    pub key_overlay_animation: KeyOverlayAnimation,
    /// Animates the HUD counters and the health bar. When off, the score and accuracy counters
    /// show new values at once instead of rolling, the combo counter shows its value without
    /// pops, and the health bar shows the health at once without easing, bulge and flash. The
    /// key overlay keeps its own animation setting.
    pub hud_animations: bool,
    /// The cursor leaves a trail (lazer's `OsuRulesetSetting.ShowCursorTrail`).
    pub cursor_trail: bool,
    /// Ripples under the cursor on every press (lazer's `ShowCursorRipples`, off by default;
    /// ADR-0159).
    pub cursor_ripple: bool,
    /// A restart darkens the screen and plays its sound (ADR-0164). Applies live.
    pub restart_animation: bool,
    /// Size of the gameplay cursor and its trail, 0.1 ..= 2.0 in steps of 0.01 (lazer's
    /// `OsuSetting.GameplayCursorSize`, ADR-0086).
    pub cursor_size: f64,
    /// Adjusts the cursor's size to the beatmap's circle size (lazer's
    /// `OsuSetting.AutoCursorSize`).
    pub auto_cursor_size: bool,
    /// The gameplay cursor (ADR-0124).
    #[serde(serialize_with = "serialize_cursor_style")]
    pub cursor_style: CursorStyle,
    /// The style of the pause and fail menus (ADR-0122).
    pub pause_menu_style: PauseMenuStyle,
    /// How the skip button looks (ADR-0160).
    pub skip_button: SkipButtonStyle,
    /// Scale of the pause and fail menus, in `slam_ui::theme::UI_SCALE_RANGE` in steps of 0.05
    /// (ADR-0122).
    #[serde(serialize_with = "serialize_scale")]
    pub pause_menu_scale: f32,
    /// How long quick retry and quick exit are held to fire, in milliseconds, in
    /// [`Gameplay::HOLD_TO_CONFIRM_RANGE`]; 0 fires on the press (lazer's
    /// `UIHoldActivationDelay`).
    pub hold_to_confirm_ms: f64,
}

impl Gameplay {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Configuration/OsuConfigManager.cs (UIHoldActivationDelay)
    /// Range of `hold_to_confirm_ms`.
    pub const HOLD_TO_CONFIRM_RANGE: std::ops::RangeInclusive<f64> = 0.0..=500.0;
    /// Where [`Gameplay::gamma`] may be (ADR-0246).
    pub const GAMMA_RANGE: std::ops::RangeInclusive<f64> = 0.5..=2.0;
    /// Where [`Gameplay::gamma`] may be with [`Gameplay::extended_gamma`] on (ADR-0249).
    pub const GAMMA_EXTENDED_RANGE: std::ops::RangeInclusive<f64> = 0.5..=10.0;
    /// Step of `hold_to_confirm_ms` on the settings screen.
    pub const HOLD_TO_CONFIRM_STEP: f64 = 50.0;
}

impl Gameplay {
    /// Where [`Gameplay::gamma`] may be now: wider with [`Gameplay::extended_gamma`] on.
    pub fn gamma_range(&self) -> std::ops::RangeInclusive<f64> {
        if self.extended_gamma {
            Gameplay::GAMMA_EXTENDED_RANGE
        } else {
            Gameplay::GAMMA_RANGE
        }
    }

    /// Switches the extended gamma; switched off, a gamma past the usual range comes back
    /// to its end.
    pub fn set_extended_gamma(&mut self, on: bool) {
        self.extended_gamma = on;
        let range = self.gamma_range();
        self.gamma = self.gamma.clamp(*range.start(), *range.end());
    }
}

impl Default for Gameplay {
    fn default() -> Gameplay {
        Gameplay {
            rules: slam_osu::RulesProfile::default(),
            dim: BackgroundSettings::default().dim_level,
            gamma: 1.0,
            extended_gamma: false,
            beatmap_skins: true,
            beatmap_skin_over_profile: false,
            player_loader: true,
            beatmap_colours: true,
            beatmap_hitsounds: true,
            always_play_first_combo_break: true,
            warning_arrows: true,
            skip_breaks: false,
            practice: true,
            playfield_border: PlayfieldBorder::default(),
            countdown: true,
            service_sounds: true,
            break_display: BreakDisplay::default(),
            disable_win_key: true,
            mouse_buttons: true,
            snaking_in: false,
            snaking_out: false,
            hit_lighting: true,
            hit_animations: true,
            combo_bursts: true,
            key_overlay: false,
            key_overlay_animation: KeyOverlayAnimation::default(),
            hud_animations: true,
            cursor_trail: true,
            cursor_ripple: false,
            restart_animation: true,
            cursor_size: 1.0,
            auto_cursor_size: false,
            cursor_style: CursorStyle::Skin,
            pause_menu_style: PauseMenuStyle::default(),
            skip_button: SkipButtonStyle::default(),
            pause_menu_scale: 1.0,
            hold_to_confirm_ms: 200.0,
        }
    }
}

/// The style of the pause and fail menus (ADR-0122).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseMenuStyle {
    /// SLAM's own look.
    #[default]
    Slam,
    /// The images of the skin, laid out as in stable.
    Stable,
}

impl PauseMenuStyle {
    pub const ALL: [PauseMenuStyle; 2] = [PauseMenuStyle::Slam, PauseMenuStyle::Stable];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            PauseMenuStyle::Slam => "slam",
            PauseMenuStyle::Stable => "stable",
        }
    }

    /// The value called `name`; lazer's menu of old files is SLAM's now (ADR-0283).
    pub fn from_name(name: &str) -> Option<PauseMenuStyle> {
        if name == "lazer" {
            return Some(PauseMenuStyle::Slam);
        }
        PauseMenuStyle::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Which interface the menus have (ADR-0210, ADR-0282, ADR-0320).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UiStyle {
    #[default]
    Slam,
    /// Laid out and behaving as stable's, drawn with SLAM's own look (ADR-0320). Choosing it
    /// also turns the screens that have their own setting to their stable look
    /// ([`UiStyle::apply_to`]); the screen before play follows it directly.
    Stable,
}

impl UiStyle {
    pub const ALL: [UiStyle; 2] = [UiStyle::Slam, UiStyle::Stable];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            UiStyle::Slam => "slam",
            UiStyle::Stable => "stable",
        }
    }

    pub fn from_name(name: &str) -> Option<UiStyle> {
        UiStyle::ALL.into_iter().find(|style| style.name() == name)
    }

    /// Chooses this interface in `settings`, with the looks of the screens that have their
    /// own setting: the main menu, the pause and fail menus, the skip button and the results
    /// (ADR-0320). Each can still be changed on its own afterwards.
    pub fn apply_to(self, settings: &mut Settings) {
        settings.general.ui_style = self;
        let stable = self == UiStyle::Stable;
        settings.general.menu_style = if stable {
            MenuStyle::Stable
        } else {
            MenuStyle::Slam
        };
        settings.gameplay.pause_menu_style = if stable {
            PauseMenuStyle::Stable
        } else {
            PauseMenuStyle::Slam
        };
        settings.gameplay.skip_button = if stable {
            SkipButtonStyle::Skin
        } else {
            SkipButtonStyle::Slam
        };
        let results = if stable {
            slam_ui::results::choice::ResultsChoice::Stable
        } else {
            slam_ui::results::choice::ResultsChoice::Slam
        };
        settings.results.layout = results.id().to_string();
    }
}

/// Whether the top bar stays over the results screen (ADR-0249).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultsToolbar {
    /// By the look: over SLAM's screen it stays, over stable's it hides.
    #[default]
    Auto,
    /// It stays over either look.
    Shown,
    /// It hides over either look.
    Hidden,
}

impl ResultsToolbar {
    pub const ALL: [ResultsToolbar; 3] = [
        ResultsToolbar::Auto,
        ResultsToolbar::Shown,
        ResultsToolbar::Hidden,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            ResultsToolbar::Auto => "auto",
            ResultsToolbar::Shown => "shown",
            ResultsToolbar::Hidden => "hidden",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<ResultsToolbar> {
        ResultsToolbar::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Whether the bar stays over the results in stable's look (`stable`) or SLAM's.
    pub fn shown(self, stable: bool) -> bool {
        match self {
            ResultsToolbar::Auto => !stable,
            ResultsToolbar::Shown => true,
            ResultsToolbar::Hidden => false,
        }
    }
}

/// How the main menu's buttons come out of the logo (ADR-0186).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuStyle {
    /// The SLAM A3 menu.
    #[default]
    Slam,
    /// A column sliding out of the logo, as stable's.
    Stable,
}

impl MenuStyle {
    pub const ALL: [MenuStyle; 2] = [MenuStyle::Slam, MenuStyle::Stable];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            MenuStyle::Slam => "slam",
            MenuStyle::Stable => "stable",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<MenuStyle> {
        if name == "lazer" {
            return Some(MenuStyle::Slam);
        }
        MenuStyle::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The menu's own style.
    pub fn ui(self) -> slam_ui::menu::MenuStyle {
        match self {
            MenuStyle::Slam => slam_ui::menu::MenuStyle::Slam,
            MenuStyle::Stable => slam_ui::menu::MenuStyle::Stable,
        }
    }
}

/// How the skip button looks (ADR-0160).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipButtonStyle {
    /// The skin's `play-skip` where the HUD layout puts it, as in stable; lazer's without
    /// the image.
    Skin,
    /// Lazer's bar across the lower middle of the screen.
    Lazer,
    /// SLAM's centred pill with the remaining skip time at its sides (ADR-0245).
    #[default]
    Slam,
}

impl SkipButtonStyle {
    pub const ALL: [SkipButtonStyle; 3] = [
        SkipButtonStyle::Skin,
        SkipButtonStyle::Lazer,
        SkipButtonStyle::Slam,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            SkipButtonStyle::Skin => "skin",
            SkipButtonStyle::Lazer => "lazer",
            SkipButtonStyle::Slam => "slam",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<SkipButtonStyle> {
        SkipButtonStyle::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The gameplay side's style.
    pub fn play(self) -> slam_play::skip::SkipStyle {
        match self {
            SkipButtonStyle::Skin => slam_play::skip::SkipStyle::Skin,
            SkipButtonStyle::Lazer => slam_play::skip::SkipStyle::Lazer,
            SkipButtonStyle::Slam => slam_play::skip::SkipStyle::Slam,
        }
    }
}

/// What a break shows besides the warning arrows (ADR-0142).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakDisplay {
    /// The skin's section pass or fail (stable), the default.
    #[default]
    Section,
    /// SLAM's line with the time left (ADR-0278).
    Slam,
}

impl BreakDisplay {
    pub const ALL: [BreakDisplay; 2] = [BreakDisplay::Section, BreakDisplay::Slam];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            BreakDisplay::Section => "section",
            BreakDisplay::Slam => "slam",
        }
    }

    /// The value called `name`.
    pub fn from_name(name: &str) -> Option<BreakDisplay> {
        // Files from before 0.2.0: lazer's countdown and nothing are gone.
        if matches!(name, "lazer" | "off") {
            return Some(BreakDisplay::Slam);
        }
        BreakDisplay::ALL.into_iter().find(|d| d.name() == name)
    }
}

/// One key binding as written in the file.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BindingEntry {
    /// A key or mouse button name, see [`keys`].
    pub input: String,
    /// `left`, `right` or `smoke`.
    pub action: String,
}

impl BindingEntry {
    /// The entry for a binding.
    pub fn from_binding(binding: &Binding) -> Option<BindingEntry> {
        Some(BindingEntry {
            input: keys::input_name(binding.input),
            action: keys::action_name(binding.action)?.to_string(),
        })
    }

    /// The binding, `None` if the input or action name is unknown.
    pub fn to_binding(&self) -> Option<Binding> {
        Some(Binding {
            input: keys::input_from_name(&self.input)?,
            action: keys::action_from_name(&self.action)?,
        })
    }
}

/// Bindings each action shows on the settings screen; bindings past them stay but are hidden.
pub const BINDING_SLOTS: usize = 2;

/// Input settings. The bindings have a fixed capacity, so editing them allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputSettings {
    pub bindings: Bindings,
    /// Relative ("high precision") mouse mode (ADR-0069). On by default on Windows only,
    /// as in lazer.
    pub high_precision_mouse: bool,
    /// Whether the mouse side buttons (X1 and X2) act: Back in the menus and bindings in
    /// the play (ADR-0167). On by default, as in lazer.
    pub mouse_side_buttons: bool,
    /// The multiplier of relative mouse motion, [`InputSettings::SENSITIVITY_RANGE`] in
    /// steps of [`InputSettings::SENSITIVITY_STEP`].
    pub sensitivity: f64,
}

impl Default for InputSettings {
    fn default() -> InputSettings {
        InputSettings {
            bindings: Bindings::default(),
            high_precision_mouse: cfg!(target_os = "windows"),
            mouse_side_buttons: true,
            sensitivity: 1.0,
        }
    }
}

impl InputSettings {
    /// The sensitivities lazer's slider offers.
    pub const SENSITIVITY_RANGE: std::ops::RangeInclusive<f64> = 0.1..=10.0;
    /// Its precision (`BindableDouble.Precision`).
    pub const SENSITIVITY_STEP: f64 = 0.01;

    /// `value` clamped to [`InputSettings::SENSITIVITY_RANGE`] and rounded to its step.
    /// NaN gives the default, 1.
    pub fn clean_sensitivity(value: f64) -> f64 {
        if value.is_nan() {
            return 1.0;
        }
        let clamped = value.clamp(
            *Self::SENSITIVITY_RANGE.start(),
            *Self::SENSITIVITY_RANGE.end(),
        );
        ((clamped / Self::SENSITIVITY_STEP).round() * Self::SENSITIVITY_STEP).clamp(
            *Self::SENSITIVITY_RANGE.start(),
            *Self::SENSITIVITY_RANGE.end(),
        )
    }

    /// The index in the list of `action`'s binding number `slot`.
    fn slot_index(&self, action: Actions, slot: usize) -> Option<usize> {
        self.bindings
            .as_slice()
            .iter()
            .enumerate()
            .filter(|(_, b)| b.action == action)
            .nth(slot)
            .map(|(i, _)| i)
    }

    /// The input in `action`'s binding number `slot`, `None` if the slot is empty.
    pub fn slot(&self, action: Actions, slot: usize) -> Option<Input> {
        self.slot_index(action, slot)
            .map(|i| self.bindings.as_slice()[i].input)
    }

    /// Where else `input` is bound when it goes into `action`'s binding number `slot`: the
    /// action and its slot number of the first other binding of the same input.
    pub fn conflict(&self, action: Actions, slot: usize, input: Input) -> Option<(Actions, usize)> {
        let own = self.slot_index(action, slot);
        let list = self.bindings.as_slice();
        let (i, other) = list
            .iter()
            .enumerate()
            .find(|&(i, b)| b.input == input && Some(i) != own)?;
        let other_slot = list[..i]
            .iter()
            .filter(|b| b.action == other.action)
            .count();
        Some((other.action, other_slot))
    }

    /// Puts `input` into `action`'s binding number `slot` and removes every other binding of
    /// the same input. An empty slot takes the next free place of the action. Returns `false`
    /// and changes nothing when the list is full.
    pub fn bind(&mut self, action: Actions, slot: usize, input: Input) -> bool {
        let mut list = [Binding { input, action }; MAX_BINDINGS];
        let current = self.bindings.as_slice();
        list[..current.len()].copy_from_slice(current);
        let mut len = current.len();
        let target = match self.slot_index(action, slot) {
            Some(i) => i,
            None if len < MAX_BINDINGS => {
                len += 1;
                len - 1
            }
            None => return false,
        };
        list[target] = Binding { input, action };
        let mut kept = 0;
        for i in 0..len {
            if i == target || list[i].input != input {
                list[kept] = list[i];
                kept += 1;
            }
        }
        self.bindings = Bindings::new(&list[..kept]);
        true
    }

    /// Empties `action`'s binding number `slot`; later bindings of the action move up.
    pub fn clear(&mut self, action: Actions, slot: usize) {
        let Some(target) = self.slot_index(action, slot) else {
            return;
        };
        let current = self.bindings.as_slice();
        let mut list = [current[0]; MAX_BINDINGS];
        let mut kept = 0;
        for (i, binding) in current.iter().enumerate() {
            if i != target {
                list[kept] = *binding;
                kept += 1;
            }
        }
        self.bindings = Bindings::new(&list[..kept]);
    }

    /// Lazer's default bindings.
    pub fn reset(&mut self) {
        self.bindings = Bindings::default();
    }
}

impl Serialize for InputSettings {
    /// Writes `bindings` as a list of named entries, see [`BindingEntry`].
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        struct Entries<'a>(&'a [Binding]);
        impl Serialize for Entries<'_> {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_seq(self.0.iter().filter_map(BindingEntry::from_binding))
            }
        }

        let mut state = serializer.serialize_struct("InputSettings", 4)?;
        // The array of tables goes last: TOML wants the plain values before it.
        state.serialize_field("high_precision_mouse", &self.high_precision_mouse)?;
        state.serialize_field("mouse_side_buttons", &self.mouse_side_buttons)?;
        state.serialize_field("sensitivity", &self.sensitivity)?;
        state.serialize_field("bindings", &Entries(self.bindings.as_slice()))?;
        state.end()
    }
}

/// Modifier keys held with a hotkey (ADR-0095); left and right are not told apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const CTRL: Mods = Mods(1);
    pub const SHIFT: Mods = Mods(2);
    pub const ALT: Mods = Mods(4);
    /// Every modifier, in the order they are written: Ctrl, Shift, Alt.
    pub const ALL: [Mods; 3] = [Mods::CTRL, Mods::SHIFT, Mods::ALT];

    pub const fn from_bits(bits: u8) -> Mods {
        Mods(bits & 7)
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn with(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }
}

/// A hotkey: an input with the modifiers held for it (ADR-0095).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub mods: Mods,
    pub input: Input,
}

impl Combo {
    /// `input` without modifiers.
    pub const fn plain(input: Input) -> Combo {
        Combo {
            mods: Mods::NONE,
            input,
        }
    }
}

/// O, lazer's key for `ToggleSettings` with Ctrl.
const KEY_O: u16 = 18;
/// The arrows lazer's volume keys take with Alt (SDL scancodes), and M, which mute takes
/// with Ctrl: lazer's Ctrl+F4 raises the approach rate on the song select (ADR-0056,
/// ADR-0145).
const KEY_RIGHT: u16 = 79;
const KEY_LEFT: u16 = 80;
const KEY_DOWN: u16 = 81;
const KEY_UP: u16 = 82;
const KEY_M: u16 = 16;
/// R, the random skin's key with Ctrl+Shift (ADR-0201).
const KEY_R: u16 = 21;

/// Keys of the whole window, outside the gameplay bindings (ADR-0060, ADR-0095).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Hotkeys {
    /// Shows or hides the FPS counter (lazer's `ToggleFPSDisplay`); unbound by default, as
    /// lazer's.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_combo"
    )]
    pub toggle_fps: Option<Combo>,
    /// Opens or closes the settings panel (lazer's `ToggleSettings`, Ctrl+O). Always
    /// written, an empty name when unbound: left out it would come back as Ctrl+O.
    #[serde(serialize_with = "serialize_combo")]
    pub toggle_settings: Option<Combo>,
    /// The volume overlay (ADR-0145), as lazer's `IncreaseVolume` (Alt+Up),
    /// `DecreaseVolume` (Alt+Down), `PreviousVolumeMeter` (Alt+Left), `NextVolumeMeter`
    /// (Alt+Right) and `ToggleMute` (Ctrl+M here: Ctrl+F4 is the song select's, ADR-0056).
    /// Always written, an empty name when unbound: left out it would come back as the
    /// default.
    #[serde(serialize_with = "serialize_combo")]
    pub volume_up: Option<Combo>,
    /// Always written, an empty name when unbound: left out it would come back as the
    /// default.
    #[serde(serialize_with = "serialize_combo")]
    pub volume_down: Option<Combo>,
    /// Always written, an empty name when unbound: left out it would come back as the
    /// default.
    #[serde(serialize_with = "serialize_combo")]
    pub volume_previous: Option<Combo>,
    /// Always written, an empty name when unbound: left out it would come back as the
    /// default.
    #[serde(serialize_with = "serialize_combo")]
    pub volume_next: Option<Combo>,
    /// Always written, an empty name when unbound: left out it would come back as the
    /// default.
    #[serde(serialize_with = "serialize_combo")]
    pub toggle_mute: Option<Combo>,
    /// The previous, next and random skin of the list (ADR-0201). Always written, an empty
    /// name when unbound: left out each would come back as the default.
    #[serde(serialize_with = "serialize_combo")]
    pub previous_skin: Option<Combo>,
    #[serde(serialize_with = "serialize_combo")]
    pub next_skin: Option<Combo>,
    #[serde(serialize_with = "serialize_combo")]
    pub random_skin: Option<Combo>,
    /// Saves a screenshot of the next frame (ADR-0206). Always written, an empty name when
    /// unbound: left out it would come back as F12.
    #[serde(serialize_with = "serialize_combo")]
    pub screenshot: Option<Combo>,
    /// Shows or hides the table of scores in a play (lazer's `ToggleInGameLeaderboard`,
    /// Tab). Always written, an empty name when unbound: left out it would come back as Tab.
    #[serde(serialize_with = "serialize_combo")]
    pub toggle_leaderboard: Option<Combo>,
    /// Brings the practice bar out in a play or puts it away (ADR-0265), Shift: a modifier
    /// alone counts as it goes down with no other held. Always written, an empty name when unbound: left out it
    /// would come back as Shift.
    #[serde(rename = "practice_bar", serialize_with = "serialize_combo")]
    pub practice: Option<Combo>,
    /// Hides the play's interface or brings it back, fading (lazer's
    /// `ToggleInGameInterface`, Shift+Tab). Always written, an empty name when unbound.
    #[serde(serialize_with = "serialize_combo")]
    pub toggle_hud: Option<Combo>,
    /// The song select's keys (lazer's `ToggleModSelection` F1, `SelectNextRandom` F2,
    /// `ToggleBeatmapOptions` F3). Always written, an empty name when unbound.
    #[serde(serialize_with = "serialize_combo")]
    pub toggle_mods: Option<Combo>,
    #[serde(serialize_with = "serialize_combo")]
    pub random_beatmap: Option<Combo>,
    #[serde(serialize_with = "serialize_combo")]
    pub beatmap_options: Option<Combo>,
}

impl Default for Hotkeys {
    fn default() -> Hotkeys {
        Hotkeys {
            toggle_fps: None,
            toggle_settings: Some(Combo {
                mods: Mods::CTRL,
                input: Input::Key(KEY_O),
            }),
            volume_up: Some(Combo {
                mods: Mods::ALT,
                input: Input::Key(KEY_UP),
            }),
            volume_down: Some(Combo {
                mods: Mods::ALT,
                input: Input::Key(KEY_DOWN),
            }),
            volume_previous: Some(Combo {
                mods: Mods::ALT,
                input: Input::Key(KEY_LEFT),
            }),
            volume_next: Some(Combo {
                mods: Mods::ALT,
                input: Input::Key(KEY_RIGHT),
            }),
            toggle_mute: Some(Combo {
                mods: Mods::CTRL,
                input: Input::Key(KEY_M),
            }),
            previous_skin: Some(Combo {
                mods: Mods::CTRL.with(Mods::SHIFT),
                input: Input::Key(KEY_LEFT),
            }),
            next_skin: Some(Combo {
                mods: Mods::CTRL.with(Mods::SHIFT),
                input: Input::Key(KEY_RIGHT),
            }),
            random_skin: Some(Combo {
                mods: Mods::CTRL.with(Mods::SHIFT),
                input: Input::Key(KEY_R),
            }),
            screenshot: Some(Combo::plain(Input::Key(KEY_F12))),
            toggle_leaderboard: Some(Combo::plain(Input::Key(KEY_TAB))),
            practice: Some(Combo::plain(Input::Key(KEY_LEFT_SHIFT))),
            toggle_hud: Some(Combo {
                mods: Mods::SHIFT,
                input: Input::Key(KEY_TAB),
            }),
            toggle_mods: Some(Combo::plain(Input::Key(KEY_F1))),
            random_beatmap: Some(Combo::plain(Input::Key(KEY_F2))),
            beatmap_options: Some(Combo::plain(Input::Key(KEY_F3))),
        }
    }
}

fn serialize_combo<S: Serializer>(combo: &Option<Combo>, serializer: S) -> Result<S::Ok, S::Error> {
    match combo {
        Some(combo) => serializer.serialize_str(&keys::combo_name(*combo)),
        None => serializer.serialize_str(""),
    }
}

/// The arrows, which the menus move with (SDL scancodes, Right to Up).
const MENU_KEYS_FIRST: u16 = 79;
const MENU_KEYS_LAST: u16 = 82;
const KEY_BACKSPACE: u16 = 42;
const KEY_TAB: u16 = 43;
const KEY_DELETE: u16 = 76;
/// Cycles the window mode, alone or with Alt+Enter; the window takes it (ADR-0070).
const KEY_F11: u16 = 68;
/// The default of the screenshot hotkey (ADR-0206).
const KEY_F12: u16 = 69;
/// The default of the practice key.
const KEY_LEFT_SHIFT: u16 = 225;
/// The defaults of the song select's keys.
const KEY_F1: u16 = 58;
const KEY_F2: u16 = 59;
const KEY_F3: u16 = 60;

/// A key the settings screen edits: a gameplay binding slot or a hotkey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySlot {
    /// `action`'s binding number `slot`.
    Play(Actions, usize),
    ToggleFps,
    ToggleSettings,
    VolumeUp,
    VolumeDown,
    VolumePrevious,
    VolumeNext,
    ToggleMute,
    PreviousSkin,
    NextSkin,
    RandomSkin,
    Screenshot,
    ToggleLeaderboard,
    Practice,
    ToggleHud,
    ToggleMods,
    RandomBeatmap,
    BeatmapOptions,
}

impl KeySlot {
    /// The hotkey slots.
    pub const HOTKEYS: [KeySlot; 17] = [
        KeySlot::ToggleFps,
        KeySlot::ToggleSettings,
        KeySlot::VolumeUp,
        KeySlot::VolumeDown,
        KeySlot::VolumePrevious,
        KeySlot::VolumeNext,
        KeySlot::ToggleMute,
        KeySlot::PreviousSkin,
        KeySlot::NextSkin,
        KeySlot::RandomSkin,
        KeySlot::Screenshot,
        KeySlot::ToggleLeaderboard,
        KeySlot::Practice,
        KeySlot::ToggleHud,
        KeySlot::ToggleMods,
        KeySlot::RandomBeatmap,
        KeySlot::BeatmapOptions,
    ];

    /// The hotkeys with their names in settings files, in [`KeySlot::HOTKEYS`] order.
    pub const HOTKEY_NAMES: [(&'static str, KeySlot); 17] = [
        ("toggle_fps", KeySlot::ToggleFps),
        ("toggle_settings", KeySlot::ToggleSettings),
        ("volume_up", KeySlot::VolumeUp),
        ("volume_down", KeySlot::VolumeDown),
        ("volume_previous", KeySlot::VolumePrevious),
        ("volume_next", KeySlot::VolumeNext),
        ("toggle_mute", KeySlot::ToggleMute),
        ("previous_skin", KeySlot::PreviousSkin),
        ("next_skin", KeySlot::NextSkin),
        ("random_skin", KeySlot::RandomSkin),
        ("screenshot", KeySlot::Screenshot),
        ("toggle_leaderboard", KeySlot::ToggleLeaderboard),
        ("practice_bar", KeySlot::Practice),
        ("toggle_hud", KeySlot::ToggleHud),
        ("toggle_mods", KeySlot::ToggleMods),
        ("random_beatmap", KeySlot::RandomBeatmap),
        ("beatmap_options", KeySlot::BeatmapOptions),
    ];

    /// Whether it is a hotkey, which takes modifiers.
    pub fn is_hotkey(self) -> bool {
        !matches!(self, KeySlot::Play(..))
    }

    /// Whether only the song select listens to it: it may take a key that the play has
    /// for itself, as F1.
    pub fn is_song_select_only(self) -> bool {
        matches!(
            self,
            KeySlot::ToggleMods | KeySlot::RandomBeatmap | KeySlot::BeatmapOptions
        )
    }
}

/// All user settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Settings {
    pub general: General,
    pub paths: Paths,
    pub skin: SkinSettings,
    pub audio: Audio,
    pub timing: Timing,
    pub frame: Frame,
    pub window: Window,
    pub gameplay: Gameplay,
    pub hud: HudSettings,
    pub results: ResultsSettings,
    pub song_select: SongSelect,
    pub input: InputSettings,
    pub hotkeys: Hotkeys,
    pub updates: Updates,
    pub scaling: Scaling,
    /// The practice's metronome (ADR-0268), as the player left it on the bar.
    #[serde(serialize_with = "serialize_metronome")]
    pub metronome: MetronomeConfig,
}

/// What is drawn into a part of the window (ADR-0261).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingMode {
    #[default]
    Off,
    /// The play with its menus and HUD.
    Gameplay,
    Everything,
}

impl ScalingMode {
    pub const ALL: [ScalingMode; 3] = [
        ScalingMode::Off,
        ScalingMode::Gameplay,
        ScalingMode::Everything,
    ];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            ScalingMode::Off => "off",
            ScalingMode::Gameplay => "gameplay",
            ScalingMode::Everything => "everything",
        }
    }

    pub fn from_name(name: &str) -> Option<ScalingMode> {
        ScalingMode::ALL.into_iter().find(|m| m.name() == name)
    }
}

fn serialize_metronome<S: Serializer>(
    metronome: &MetronomeConfig,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;
    let mut table = serializer.serialize_struct("Metronome", 5)?;
    table.serialize_field("on", &metronome.on)?;
    table.serialize_field("volume", &metronome.volume)?;
    table.serialize_field("division", &metronome.division)?;
    table.serialize_field("sound", metronome.sound.name())?;
    table.serialize_field("accent", &metronome.accent)?;
    table.end()
}

/// Screen scaling (ADR-0261); the defaults and ranges are lazer's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Scaling {
    pub mode: ScalingMode,
    /// The area's size, 0.2 to 1 of the window's.
    pub width: f32,
    pub height: f32,
    /// Its place, 0 to 1: 0 at the left or top edge, 1 at the right or bottom one.
    pub x: f32,
    pub y: f32,
    /// The beatmap's blurred background around it instead of black, and how dark, 0 to 1.
    pub background: bool,
    pub dim: f32,
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Configuration/OsuConfigManager.cs (InitialiseDefaults)
impl Default for Scaling {
    fn default() -> Self {
        Scaling {
            mode: ScalingMode::Off,
            width: 0.8,
            height: 0.8,
            x: 0.5,
            y: 0.5,
            background: true,
            dim: 0.9,
        }
    }
}

/// The line round the playfield (lazer's `PlayfieldBorderStyle`, ADR-0261).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayfieldBorder {
    #[default]
    None,
    Corners,
    Full,
}

impl PlayfieldBorder {
    pub const ALL: [PlayfieldBorder; 3] = [
        PlayfieldBorder::None,
        PlayfieldBorder::Corners,
        PlayfieldBorder::Full,
    ];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            PlayfieldBorder::None => "none",
            PlayfieldBorder::Corners => "corners",
            PlayfieldBorder::Full => "full",
        }
    }

    pub fn from_name(name: &str) -> Option<PlayfieldBorder> {
        PlayfieldBorder::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// Self-update (ADR-0185).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Updates {
    /// Whether SLAM asks GitHub for a newer version at start.
    pub check: bool,
    /// Which releases are offered.
    pub channel: crate::update::Channel,
}

impl Default for Updates {
    fn default() -> Self {
        Updates {
            check: true,
            channel: crate::update::Channel::default(),
        }
    }
}

impl Settings {
    /// The gameplay key bindings.
    pub fn bindings(&self) -> Bindings {
        self.input.bindings
    }

    /// The input in `slot`, `None` if it is empty. Gameplay slots have no modifiers.
    pub fn key(&self, slot: KeySlot) -> Option<Combo> {
        match slot {
            KeySlot::Play(action, n) => self.input.slot(action, n).map(Combo::plain),
            KeySlot::ToggleFps => self.hotkeys.toggle_fps,
            KeySlot::ToggleSettings => self.hotkeys.toggle_settings,
            KeySlot::VolumeUp => self.hotkeys.volume_up,
            KeySlot::VolumeDown => self.hotkeys.volume_down,
            KeySlot::VolumePrevious => self.hotkeys.volume_previous,
            KeySlot::VolumeNext => self.hotkeys.volume_next,
            KeySlot::ToggleMute => self.hotkeys.toggle_mute,
            KeySlot::PreviousSkin => self.hotkeys.previous_skin,
            KeySlot::NextSkin => self.hotkeys.next_skin,
            KeySlot::RandomSkin => self.hotkeys.random_skin,
            KeySlot::Screenshot => self.hotkeys.screenshot,
            KeySlot::ToggleLeaderboard => self.hotkeys.toggle_leaderboard,
            KeySlot::Practice => self.hotkeys.practice,
            KeySlot::ToggleHud => self.hotkeys.toggle_hud,
            KeySlot::ToggleMods => self.hotkeys.toggle_mods,
            KeySlot::RandomBeatmap => self.hotkeys.random_beatmap,
            KeySlot::BeatmapOptions => self.hotkeys.beatmap_options,
        }
    }

    fn hotkey_mut(&mut self, slot: KeySlot) -> Option<&mut Option<Combo>> {
        match slot {
            KeySlot::Play(..) => None,
            KeySlot::ToggleFps => Some(&mut self.hotkeys.toggle_fps),
            KeySlot::ToggleSettings => Some(&mut self.hotkeys.toggle_settings),
            KeySlot::VolumeUp => Some(&mut self.hotkeys.volume_up),
            KeySlot::VolumeDown => Some(&mut self.hotkeys.volume_down),
            KeySlot::VolumePrevious => Some(&mut self.hotkeys.volume_previous),
            KeySlot::VolumeNext => Some(&mut self.hotkeys.volume_next),
            KeySlot::ToggleMute => Some(&mut self.hotkeys.toggle_mute),
            KeySlot::PreviousSkin => Some(&mut self.hotkeys.previous_skin),
            KeySlot::NextSkin => Some(&mut self.hotkeys.next_skin),
            KeySlot::RandomSkin => Some(&mut self.hotkeys.random_skin),
            KeySlot::Screenshot => Some(&mut self.hotkeys.screenshot),
            KeySlot::ToggleLeaderboard => Some(&mut self.hotkeys.toggle_leaderboard),
            KeySlot::Practice => Some(&mut self.hotkeys.practice),
            KeySlot::ToggleHud => Some(&mut self.hotkeys.toggle_hud),
            KeySlot::ToggleMods => Some(&mut self.hotkeys.toggle_mods),
            KeySlot::RandomBeatmap => Some(&mut self.hotkeys.random_beatmap),
            KeySlot::BeatmapOptions => Some(&mut self.hotkeys.beatmap_options),
        }
    }

    /// The hotkey `combo` triggers, if any.
    pub fn hotkey(&self, combo: Combo) -> Option<KeySlot> {
        KeySlot::HOTKEYS
            .into_iter()
            .find(|slot| self.key(*slot) == Some(combo))
    }

    /// Where else `combo` is bound when it goes into `slot`: one input does one thing,
    /// gameplay or hotkey. A gameplay slot past [`BINDING_SLOTS`] is still a conflict. A
    /// gameplay key only meets a hotkey without modifiers.
    pub fn key_conflict(&self, slot: KeySlot, combo: Combo) -> Option<KeySlot> {
        if let KeySlot::Play(action, n) = slot
            && let Some((other, other_slot)) = self.input.conflict(action, n, combo.input)
        {
            return Some(KeySlot::Play(other, other_slot));
        }
        let hotkey = KeySlot::HOTKEYS
            .into_iter()
            .find(|other| *other != slot && self.key(*other) == Some(combo));
        if hotkey.is_some() || !slot.is_hotkey() || !combo.mods.is_empty() {
            return hotkey;
        }
        let list = self.input.bindings.as_slice();
        let i = list.iter().position(|b| b.input == combo.input)?;
        let action = list[i].action;
        let n = list[..i].iter().filter(|b| b.action == action).count();
        Some(KeySlot::Play(action, n))
    }

    /// Whether `combo` may go into `slot`. Gameplay slots take no modifiers. Not for a
    /// hotkey: the main mouse buttons (lazer's `AllowMainMouseButtons = false` for global
    /// bindings), and, without modifiers, the menus' keys and the gameplay screen's own keys
    /// (ADR-0060, ADR-0095). F11 belongs to the window. The table of scores may take Tab: it
    /// listens only in a play, where Tab does nothing else. The song select's keys may take
    /// the play's own keys (F1): the play does not listen to them.
    pub fn key_allowed(slot: KeySlot, combo: Combo) -> bool {
        let input = combo.input;
        if input == Input::Key(KEY_F11) {
            return false;
        }
        if !slot.is_hotkey() {
            return combo.mods.is_empty();
        }
        if matches!(input, Input::Mouse(MouseButton::Left | MouseButton::Right)) {
            return false;
        }
        !combo.mods.is_empty()
            || slot == KeySlot::ToggleLeaderboard && input == Input::Key(KEY_TAB)
            || !(matches!(
                input,
                Input::Key(MENU_KEYS_FIRST..=MENU_KEYS_LAST)
                    | Input::Key(KEY_TAB | KEY_BACKSPACE | KEY_DELETE)
            ) || slam_play::hotkeys::is_gameplay_hotkey(input) && !slot.is_song_select_only())
    }

    /// Sets hotkey `slot` to `combo` as the file says it, without checks; a gameplay slot
    /// is left alone.
    pub(crate) fn set_hotkey(&mut self, slot: KeySlot, combo: Option<Combo>) {
        if let Some(hotkey) = self.hotkey_mut(slot) {
            *hotkey = combo;
        }
    }

    /// Puts `combo` into `slot` and takes it out of every other slot. Returns `false` and
    /// changes nothing when the gameplay bindings are full.
    pub fn bind_key(&mut self, slot: KeySlot, combo: Combo) -> bool {
        match slot {
            KeySlot::Play(action, n) => {
                if !self.input.bind(action, n, combo.input) {
                    return false;
                }
            }
            _ => {
                while let Some(KeySlot::Play(action, n)) = self.key_conflict(slot, combo) {
                    self.input.clear(action, n);
                }
            }
        }
        for other in KeySlot::HOTKEYS {
            if other != slot
                && self.key(other) == Some(combo)
                && let Some(hotkey) = self.hotkey_mut(other)
            {
                *hotkey = None;
            }
        }
        if let Some(hotkey) = self.hotkey_mut(slot) {
            *hotkey = Some(combo);
        }
        true
    }

    /// Empties `slot`.
    pub fn clear_key(&mut self, slot: KeySlot) {
        match slot {
            KeySlot::Play(action, n) => self.input.clear(action, n),
            _ => {
                if let Some(hotkey) = self.hotkey_mut(slot) {
                    *hotkey = None;
                }
            }
        }
    }

    /// The default gameplay bindings and hotkeys (lazer's).
    pub fn reset_keys(&mut self) {
        self.input.reset();
        self.hotkeys = Hotkeys::default();
    }
}
