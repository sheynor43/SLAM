//! Reading and writing `slam.toml`.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::model::MIN_UPDATE_HZ;
use serde::de::DeserializeOwned;
use slam_engine::MAX_UPDATE_HZ;
use slam_input::VideoDriver;
use slam_play::input::{Bindings, MAX_BINDINGS};
use slam_ui::cursor::CursorStyle;
use slam_ui::i18n::BUILTIN_LANGUAGES;
use slam_ui::song_select::{DifficultyInfo, GroupMode, SortMode};
use slam_ui::theme::{Animations, ColourScheme, UI_SCALE_RANGE};
use slam_ui::volume::OverlayStyle;
use toml::{Table, Value};

use super::keys;
use super::model::{
    Audio, BindingEntry, BreakDisplay, Combo, DrawRate, FpsScreens, General, HitsoundDelay,
    InputSettings, KeyOverlayAnimation, KeySlot, MenuBackground, MenuSounds, PauseMenuStyle,
    PlayfieldBorder, RendererChoice, ScalingMode, Settings, SoundSettings, SoundSource,
    ThumbnailStyle, Thumbnails, Timing, ToolbarSlot, Window, corner_from_name, parse_size,
    pinned_style_from_name, toolbar_style_from_name, window_mode_from_name,
};

/// The share of the room the pill stood at when it was in the middle (before ADR-0235), and
/// the span of design units a whole share maps to in the layout the old positions become.
const LEGACY_PILL_POSITION: f64 = 0.5;
const LEGACY_PILL_SPAN: f64 = 640.0;
/// The ids of presets no longer offered and what plays instead (ADR-0252).
const RETIRED_LAYOUTS: [(&str, slam_ui::hud_layout::Builtin); 2] = [
    ("builtin:lazer", slam_ui::hud_layout::Builtin::Skin),
    ("builtin:slam", slam_ui::hud_layout::Builtin::Stable),
];

/// The schema version this build writes.
pub const CURRENT_VERSION: i64 = 3;

/// How loading went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadStatus {
    /// No file; defaults.
    Missing,
    /// Parsed without a complaint.
    Ok,
    /// Parsed, but some fields were invalid or unknown and fell back to defaults.
    Recovered,
    /// Not TOML at all; defaults. The file must not be overwritten.
    Broken,
}

/// The result of [`load`].
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub settings: Settings,
    /// One line per problem, naming the field.
    pub warnings: Vec<String>,
    pub status: LoadStatus,
    /// The retired `[gameplay] hit_error_scale`, for the one-time migration into a HUD
    /// layout. Never part of [`Settings`] and never written back.
    pub legacy_hit_error_scale: Option<f64>,
}

/// Upgrades a table from schema version `from_version` to [`CURRENT_VERSION`].
///
/// Version 2: the song select's star range runs to 10 instead of 7, so a saved upper end of 7
/// (the old "no limit") becomes 10 (the new one).
///
/// Version 3: on Windows the renderer is Direct3D 11 unless the player says otherwise
/// (ADR-0294). Until then every saved file had OpenGL, chosen or not, so it goes once.
pub fn migrate(table: &mut Table, from_version: i64) {
    if from_version < 3 && cfg!(windows) {
        forget_opengl(table);
    }
    if from_version < 2
        && let Some(Value::Table(song_select)) = table.get_mut("song_select")
        && let Some(max) = song_select.get_mut("star_max")
    {
        let old = match max {
            Value::Float(v) => Some(*v),
            Value::Integer(v) => Some(*v as f64),
            _ => None,
        };
        if old.is_some_and(|v| (v - OLD_STAR_MAX).abs() < 1e-6) {
            *max = Value::Float(f64::from(slam_ui::song_select::STAR_MAX));
        }
    }
}

/// Takes a saved `renderer = "opengl"` out of `table`: the default takes its place.
pub(super) fn forget_opengl(table: &mut Table) {
    if let Some(Value::Table(window)) = table.get_mut("window")
        && window.get("renderer").and_then(Value::as_str) == Some("opengl")
    {
        window.remove("renderer");
    }
}

/// The top of the star range before schema version 2.
const OLD_STAR_MAX: f64 = 7.0;

/// Reads settings from `path`; never fails.
pub fn load(path: &Path) -> Loaded {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Loaded {
                settings: Settings::default(),
                warnings: Vec::new(),
                status: LoadStatus::Missing,
                legacy_hit_error_scale: None,
            };
        }
        Err(e) => return broken(format!("cannot read {}: {e}", path.display())),
    };
    match text.parse::<Table>() {
        Ok(table) => from_table(table),
        Err(e) => broken(format!("{} is not valid TOML: {e}", path.display())),
    }
}

fn broken(warning: String) -> Loaded {
    tracing::warn!("{warning}");
    Loaded {
        settings: Settings::default(),
        warnings: vec![warning],
        status: LoadStatus::Broken,
        legacy_hit_error_scale: None,
    }
}

/// Parses settings from TOML text; see [`load`] for the rules.
pub fn from_toml_str(text: &str) -> Loaded {
    match text.parse::<Table>() {
        Ok(table) => from_table(table),
        Err(e) => broken(format!("not valid TOML: {e}")),
    }
}

struct Ctx {
    warnings: Vec<String>,
}

impl Ctx {
    fn warn(&mut self, message: String) {
        tracing::warn!("settings: {message}");
        self.warnings.push(message);
    }

    /// Takes a sub-table; reports unknown keys left in it.
    fn section(&mut self, table: &mut Table, name: &str) -> Table {
        match table.remove(name) {
            None => Table::new(),
            Some(Value::Table(t)) => t,
            Some(other) => {
                self.warn(format!(
                    "{name}: expected a table, got {}",
                    other.type_str()
                ));
                Table::new()
            }
        }
    }

    fn unknown(&mut self, table: &Table, section: &str) {
        for key in table.keys() {
            let name = if section.is_empty() {
                key.clone()
            } else {
                format!("{section}.{key}")
            };
            self.warn(format!("{name}: unknown key, ignored"));
        }
    }

    /// Reads field `key` into `slot`; keeps `slot` and warns when invalid.
    fn field<T: DeserializeOwned>(
        &mut self,
        table: &mut Table,
        section: &str,
        key: &str,
        slot: &mut T,
        check: impl Fn(&T) -> Result<(), String>,
    ) {
        let Some(value) = table.remove(key) else {
            return;
        };
        let name = format!("{section}.{key}");
        match value.try_into::<T>() {
            Ok(v) => match check(&v) {
                Ok(()) => *slot = v,
                Err(reason) => self.warn(format!("{name}: {reason}, using the default")),
            },
            Err(e) => self.warn(format!("{name}: {}, using the default", e.message())),
        }
    }

    /// Like [`Ctx::field`] for an optional string or path.
    fn opt<T: DeserializeOwned>(
        &mut self,
        table: &mut Table,
        section: &str,
        key: &str,
        slot: &mut Option<T>,
    ) {
        let Some(value) = table.remove(key) else {
            return;
        };
        match value.try_into::<T>() {
            Ok(v) => *slot = Some(v),
            Err(e) => self.warn(format!(
                "{section}.{key}: {}, using the default",
                e.message()
            )),
        }
    }

    /// Reads a float field that may be written as an integer.
    fn float(
        &mut self,
        table: &mut Table,
        section: &str,
        key: &str,
        slot: &mut f64,
        range: std::ops::RangeInclusive<f64>,
    ) {
        if let Some(Value::Integer(i)) = table.get(key) {
            let f = Value::Float(*i as f64);
            table.insert(key.to_string(), f);
        }
        self.field(table, section, key, slot, |v: &f64| {
            if range.contains(v) {
                Ok(())
            } else {
                Err(format!(
                    "{v} is outside [{}, {}]",
                    range.start(),
                    range.end()
                ))
            }
        });
    }
}

fn from_table(mut table: Table) -> Loaded {
    let mut cx = Ctx {
        warnings: Vec::new(),
    };
    let mut settings = Settings::default();

    let mut version = 1;
    if let Some(value) = table.remove("version") {
        match value {
            Value::Integer(v) if v >= 1 => version = v,
            other => cx.warn(format!(
                "version: expected a positive integer, got {other}, assuming 1"
            )),
        }
    }
    if version > CURRENT_VERSION {
        cx.warn(format!(
            "version: {version} is newer than {CURRENT_VERSION}; reading what is understood"
        ));
    } else {
        migrate(&mut table, version);
    }

    let mut general = cx.section(&mut table, "general");
    // Retired keys (ADR-0210): the skew and the transition length are dropped silently, the
    // transition style survives only as one migration, "none" to animations off.
    general.remove("skew");
    general.remove("transition_length");
    let legacy_transitions_off = matches!(
        general.remove("transitions"),
        Some(Value::String(name)) if name == "none"
    );
    // Retired (ADR-0301): read once into `results.layout` below.
    let mut results_style: Option<String> = None;
    cx.opt(&mut general, "general", "results_style", &mut results_style);
    let mut results_toolbar: Option<String> = None;
    cx.opt(
        &mut general,
        "general",
        "results_toolbar",
        &mut results_toolbar,
    );
    if let Some(name) = results_toolbar {
        match crate::settings::ResultsToolbar::from_name(&name) {
            Some(mode) => settings.general.results_toolbar = mode,
            None => cx.warn(format!(
                "general.results_toolbar: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut format: Option<String> = None;
    cx.opt(&mut general, "general", "screenshot_format", &mut format);
    if let Some(name) = format {
        match crate::settings::ScreenshotFormat::from_name(&name) {
            Some(format) => settings.general.screenshot_format = format,
            None => cx.warn(format!(
                "general.screenshot_format: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut quality: Option<i64> = None;
    cx.opt(&mut general, "general", "screenshot_quality", &mut quality);
    if let Some(quality) = quality {
        let clamped = quality.clamp(1, 100);
        if clamped != quality {
            cx.warn(format!(
                "general.screenshot_quality: {quality} is outside [1, 100], clamped"
            ));
        }
        settings.general.screenshot_quality = clamped as u8;
    }
    let mut menu_style: Option<String> = None;
    cx.opt(&mut general, "general", "menu_style", &mut menu_style);
    if let Some(name) = menu_style {
        match crate::settings::MenuStyle::from_name(&name) {
            Some(style) => settings.general.menu_style = style,
            None => cx.warn(format!(
                "general.menu_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut language: Option<String> = None;
    cx.opt(&mut general, "general", "language", &mut language);
    if let Some(tag) = language {
        if BUILTIN_LANGUAGES.iter().any(|l| l.langid == tag) {
            settings.general.language = Some(tag);
        } else {
            cx.warn(format!(
                "general.language: unknown language \"{tag}\", using English"
            ));
        }
    }
    cx.field(
        &mut general,
        "general",
        "intro",
        &mut settings.general.intro,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "intro_voice",
        &mut settings.general.intro_voice,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "effects",
        &mut settings.general.effects,
        |_| Ok(()),
    );
    cx.float(
        &mut general,
        "general",
        "parallax",
        &mut settings.general.parallax,
        0.0..=2.0,
    );
    cx.float(
        &mut general,
        "general",
        "animation_speed",
        &mut settings.general.animation_speed,
        0.5..=2.0,
    );
    cx.field(
        &mut general,
        "general",
        "original_metadata",
        &mut settings.general.original_metadata,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "show_hotkey_hints",
        &mut settings.general.show_hotkey_hints,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "menu_links",
        &mut settings.general.menu_links,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "welcome_seen",
        &mut settings.general.welcome_seen,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "legal_accepted",
        &mut settings.general.legal_accepted,
        |_| Ok(()),
    );
    let mut ui_style: Option<String> = None;
    cx.opt(&mut general, "general", "ui_style", &mut ui_style);
    if let Some(name) = ui_style {
        match crate::settings::UiStyle::from_name(&name) {
            Some(style) => settings.general.ui_style = style,
            None => cx.warn(format!(
                "general.ui_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut animations: Option<String> = None;
    cx.opt(&mut general, "general", "animations", &mut animations);
    if let Some(name) = animations {
        match Animations::from_name(&name) {
            Some(mode) => settings.general.animations = mode,
            None => cx.warn(format!(
                "general.animations: unknown value \"{name}\", using the default"
            )),
        }
    } else if legacy_transitions_off {
        settings.general.animations = Animations::Off;
    }
    cx.float(
        &mut general,
        "general",
        "blur_strength",
        &mut settings.general.blur_strength,
        0.0..=2.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_transparency",
        &mut settings.general.toolbar_transparency,
        0.0..=1.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_blur",
        &mut settings.general.toolbar_blur,
        0.0..=1.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_height",
        &mut settings.general.toolbar_height,
        28.0..=80.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_icon_size",
        &mut settings.general.toolbar_icon_size,
        0.25..=0.85,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_chip_width",
        &mut settings.general.toolbar_chip_width,
        0.60..=2.00,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_popup_width",
        &mut settings.general.toolbar_popup_width,
        0.70..=1.60,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_popup_height",
        &mut settings.general.toolbar_popup_height,
        0.75..=1.50,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_margin_top",
        &mut settings.general.toolbar_margin_top,
        0.0..=96.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_margin_right",
        &mut settings.general.toolbar_margin_right,
        0.0..=96.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_margin_bottom",
        &mut settings.general.toolbar_margin_bottom,
        0.0..=96.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_margin_left",
        &mut settings.general.toolbar_margin_left,
        0.0..=96.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_shadow_strength",
        &mut settings.general.toolbar_shadow_strength,
        0.0..=2.0,
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_fade_length",
        &mut settings.general.toolbar_fade_length,
        0.0..=4.0,
    );
    cx.float(
        &mut general,
        "general",
        "shadow_strength",
        &mut settings.general.shadow_strength,
        0.0..=2.0,
    );
    cx.field(
        &mut general,
        "general",
        "parallax_enabled",
        &mut settings.general.parallax_enabled,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "blur",
        &mut settings.general.blur,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "shadows",
        &mut settings.general.shadows,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "cursor_rotate",
        &mut settings.general.cursor_rotate,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "cursor_spin",
        &mut settings.general.cursor_spin,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "cursor_trail",
        &mut settings.general.cursor_trail,
        |_| Ok(()),
    );
    cx.float(
        &mut general,
        "general",
        "menu_cursor_size",
        &mut settings.general.menu_cursor_size,
        0.5..=2.0,
    );
    settings.general.menu_cursor_size = (settings.general.menu_cursor_size * 20.0).round() / 20.0;
    cx.field(
        &mut general,
        "general",
        "cursor_ripple",
        &mut settings.general.cursor_ripple,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "discord_presence",
        &mut settings.general.discord_presence,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "file_associations",
        &mut settings.general.file_associations,
        |_| Ok(()),
    );
    cx.field(
        &mut general,
        "general",
        "file_associations_offered",
        &mut settings.general.file_associations_offered,
        |_| Ok(()),
    );
    let mut pinned: Option<Vec<String>> = None;
    cx.opt(&mut general, "general", "pinned_settings", &mut pinned);
    for name in pinned.into_iter().flatten() {
        if settings.general.pinned_settings.len() >= General::MAX_PINNED {
            cx.warn(format!(
                "general.pinned_settings: more than {} pins, dropping \"{name}\"",
                General::MAX_PINNED
            ));
        } else if !crate::shell::is_setting_name(&name) {
            cx.warn(format!(
                "general.pinned_settings: unknown setting \"{name}\", dropping it"
            ));
        } else if settings.general.pinned_settings.contains(&name) {
            cx.warn(format!(
                "general.pinned_settings: \"{name}\" twice, dropping the second"
            ));
        } else {
            settings.general.pinned_settings.push(name);
        }
    }
    let mut pinned_icons: Option<BTreeMap<String, u8>> = None;
    cx.opt(&mut general, "general", "pinned_icons", &mut pinned_icons);
    for (name, variant) in pinned_icons.into_iter().flatten() {
        if variant > 0 && variant < 4 && crate::shell::is_setting_name(&name) {
            settings.general.pinned_icons.insert(name, variant);
        } else {
            cx.warn(format!("general.pinned_icons: invalid icon for \"{name}\""));
        }
    }
    let mut order: Option<Vec<String>> = None;
    cx.opt(&mut general, "general", "toolbar_order", &mut order);
    for name in order.into_iter().flatten() {
        let known = matches!(
            name.as_str(),
            "settings" | "home" | "player" | "clock" | "notifications" | "pins" | "split"
        ) || name.strip_prefix("pin:").is_some_and(|pin| {
            settings
                .general
                .pinned_settings
                .iter()
                .any(|name| name == pin)
        });
        if known && !settings.general.toolbar_order.contains(&name) {
            settings.general.toolbar_order.push(name);
        } else {
            cx.warn(format!(
                "general.toolbar_order: invalid or duplicate item \"{name}\""
            ));
        }
    }
    // Before ADR-0235 the pill's place was a share of the room between the groups; it
    // becomes the pill's entry in the layout below.
    let mut legacy_position = LEGACY_PILL_POSITION;
    cx.float(
        &mut general,
        "general",
        "toolbar_player_position",
        &mut legacy_position,
        0.0..=1.0,
    );
    let mut layout: Option<toml::Table> = None;
    cx.opt(&mut general, "general", "toolbar_layout", &mut layout);
    for (name, value) in layout.into_iter().flatten() {
        let known = matches!(
            name.as_str(),
            "settings" | "home" | "player" | "clock" | "notifications" | "pins"
        ) || name.strip_prefix("pin:").is_some_and(|pin| {
            settings
                .general
                .pinned_settings
                .iter()
                .any(|name| name == pin)
        });
        match value.try_into::<ToolbarSlot>() {
            Ok(slot)
                if known
                    && slam_ui::toolbar::Anchor::from_name(&slot.anchor).is_some()
                    && slot.offset.is_finite()
                    && slot.offset.abs() <= General::MAX_OFFSET =>
            {
                settings.general.toolbar_layout.insert(name, slot);
            }
            _ => cx.warn(format!(
                "general.toolbar_layout: invalid or unknown item \"{name}\", ignoring it"
            )),
        }
    }
    if legacy_position != LEGACY_PILL_POSITION
        && !settings.general.toolbar_layout.contains_key("player")
    {
        settings.general.toolbar_layout.insert(
            "player".into(),
            ToolbarSlot {
                anchor: "centre".into(),
                offset: ((legacy_position - LEGACY_PILL_POSITION) * LEGACY_PILL_SPAN * 100.0)
                    .round()
                    / 100.0,
            },
        );
    }
    cx.field(
        &mut general,
        "general",
        "toolbar_grid_snap",
        &mut settings.general.toolbar_grid_snap,
        |_| Ok(()),
    );
    cx.float(
        &mut general,
        "general",
        "toolbar_grid_size",
        &mut settings.general.toolbar_grid_size,
        General::GRID_SIZE,
    );
    let mut toolbar_style: Option<String> = None;
    cx.opt(&mut general, "general", "toolbar_style", &mut toolbar_style);
    if let Some(name) = toolbar_style {
        match toolbar_style_from_name(&name) {
            Some(style) => settings.general.toolbar_style = style,
            None => cx.warn(format!(
                "general.toolbar_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut toolbar_visibility: Option<String> = None;
    cx.opt(
        &mut general,
        "general",
        "toolbar_visibility",
        &mut toolbar_visibility,
    );
    if let Some(name) = toolbar_visibility {
        match slam_ui::toolbar::ToolbarVisibility::ALL
            .into_iter()
            .find(|mode| mode.name() == name)
        {
            Some(mode) => settings.general.toolbar_visibility = mode,
            None => cx.warn(format!(
                "general.toolbar_visibility: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut toolbar_player: Option<String> = None;
    cx.opt(
        &mut general,
        "general",
        "toolbar_player",
        &mut toolbar_player,
    );
    if let Some(name) = toolbar_player {
        match slam_ui::toolbar::ToolbarPlayer::ALL
            .into_iter()
            .find(|mode| mode.name() == name)
        {
            Some(mode) => settings.general.toolbar_player = mode,
            None => cx.warn(format!(
                "general.toolbar_player: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.float(
        &mut general,
        "general",
        "toolbar_player_scale",
        &mut settings.general.toolbar_player_scale,
        0.75..=1.5,
    );
    let mut menu_music_source: Option<String> = None;
    cx.opt(
        &mut general,
        "general",
        "menu_music_source",
        &mut menu_music_source,
    );
    // An empty name is the library.
    settings.general.menu_music_source = menu_music_source.filter(|name| !name.is_empty());
    cx.field(
        &mut general,
        "general",
        "player_shuffle",
        &mut settings.general.player_shuffle,
        |_| Ok(()),
    );
    let mut player_repeat: Option<String> = None;
    cx.opt(&mut general, "general", "player_repeat", &mut player_repeat);
    if let Some(name) = player_repeat {
        match slam_ui::toolbar::Repeat::ALL
            .into_iter()
            .find(|mode| mode.name() == name)
        {
            Some(mode) => settings.general.player_repeat = mode,
            None => cx.warn(format!(
                "general.player_repeat: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut pinned_style: Option<String> = None;
    cx.opt(&mut general, "general", "pinned_style", &mut pinned_style);
    if let Some(name) = pinned_style {
        match pinned_style_from_name(&name) {
            Some(style) => settings.general.pinned_style = style,
            None => cx.warn(format!(
                "general.pinned_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut scheme: Option<String> = None;
    cx.opt(&mut general, "general", "colour_scheme", &mut scheme);
    if let Some(name) = scheme {
        match ColourScheme::from_name(&name) {
            Some(scheme) => settings.general.colour_scheme = scheme,
            None => cx.warn(format!(
                "general.colour_scheme: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut volume_overlay: Option<String> = None;
    cx.opt(
        &mut general,
        "general",
        "volume_overlay",
        &mut volume_overlay,
    );
    if let Some(name) = volume_overlay {
        match OverlayStyle::from_name(&name) {
            Some(style) => settings.general.volume_overlay = style,
            // The four edge names were the old position setting. They migrate to the
            // default rings presentation.
            None if matches!(name.as_str(), "left" | "right" | "top" | "bottom") => {
                settings.general.volume_overlay = OverlayStyle::Rings;
            }
            None => cx.warn(format!(
                "general.volume_overlay: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut volume_meter: Option<String> = None;
    cx.opt(&mut general, "general", "volume_meter", &mut volume_meter);
    let mut menu_cursor: Option<String> = None;
    cx.opt(&mut general, "general", "menu_cursor", &mut menu_cursor);
    if let Some(name) = menu_cursor {
        match CursorStyle::from_name(&name) {
            Some(style) => settings.general.menu_cursor = style,
            None => cx.warn(format!(
                "general.menu_cursor: unknown value \"{name}\", using the default"
            )),
        }
    }
    for (key, slot) in [
        ("menu_scale", &mut settings.general.menu_scale),
        ("game_scale", &mut settings.general.game_scale),
    ] {
        let mut scale = f64::from(*slot);
        cx.float(
            &mut general,
            "general",
            key,
            &mut scale,
            f64::from(UI_SCALE_RANGE.0)..=f64::from(UI_SCALE_RANGE.1),
        );
        *slot = ((scale * 20.0).round() / 20.0) as f32;
    }
    let mut background: Option<String> = None;
    cx.opt(&mut general, "general", "menu_background", &mut background);
    if let Some(name) = background {
        match MenuBackground::from_name(&name) {
            Some(background) => settings.general.menu_background = background,
            None => cx.warn(format!(
                "general.menu_background: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.unknown(&general, "general");

    let mut paths = cx.section(&mut table, "paths");
    cx.opt(&mut paths, "paths", "songs", &mut settings.paths.songs);
    cx.unknown(&paths, "paths");

    let mut skin = cx.section(&mut table, "skin");
    cx.opt(&mut skin, "skin", "name", &mut settings.skin.name);
    cx.opt(&mut skin, "skin", "profile", &mut settings.skin.profile);
    // An empty name is the default skin, an empty profile none.
    if settings.skin.name.as_deref() == Some("") {
        settings.skin.name = None;
    }
    if settings.skin.profile.as_deref() == Some("") {
        settings.skin.profile = None;
    }
    let mut scope: Option<String> = None;
    cx.opt(&mut skin, "skin", "hotkeys_scope", &mut scope);
    if let Some(name) = scope {
        match crate::settings::model::SkinHotkeyScope::from_name(&name) {
            Some(scope) => settings.skin.hotkeys_scope = scope,
            None => cx.warn(format!(
                "skin.hotkeys_scope: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.field(
        &mut skin,
        "skin",
        "hotkey_toast",
        &mut settings.skin.hotkey_toast,
        |_| Ok(()),
    );
    let mut timing: Option<String> = None;
    cx.opt(&mut skin, "skin", "apply_in_play", &mut timing);
    if let Some(name) = timing {
        match crate::settings::model::ReskinTiming::from_name(&name) {
            Some(timing) => settings.skin.apply_in_play = timing,
            None => cx.warn(format!(
                "skin.apply_in_play: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.unknown(&skin, "skin");

    let mut audio = cx.section(&mut table, "audio");
    cx.opt(&mut audio, "audio", "backend", &mut settings.audio.backend);
    cx.opt(&mut audio, "audio", "device", &mut settings.audio.device);
    cx.field(
        &mut audio,
        "audio",
        "buffer_frames",
        &mut settings.audio.buffer_frames,
        |v: &u32| {
            if *v >= 1 {
                Ok(())
            } else {
                Err("must be at least 1".to_string())
            }
        },
    );
    cx.float(
        &mut audio,
        "audio",
        "master_volume",
        &mut settings.audio.master_volume,
        0.0..=1.0,
    );
    cx.float(
        &mut audio,
        "audio",
        "music_volume",
        &mut settings.audio.music_volume,
        0.0..=1.0,
    );
    cx.float(
        &mut audio,
        "audio",
        "hitsound_volume",
        &mut settings.audio.hitsound_volume,
        0.0..=1.0,
    );
    cx.float(
        &mut audio,
        "audio",
        "effects_volume",
        &mut settings.audio.effects_volume,
        0.0..=1.0,
    );
    cx.field(
        &mut audio,
        "audio",
        "menu_music",
        &mut settings.audio.menu_music,
        |_| Ok(()),
    );
    cx.float(
        &mut audio,
        "audio",
        "menu_music_volume",
        &mut settings.audio.menu_music_volume,
        0.0..=1.0,
    );
    cx.field(
        &mut audio,
        "audio",
        "quieter_unfocused",
        &mut settings.audio.quieter_unfocused,
        |_| Ok(()),
    );
    cx.float(
        &mut audio,
        "audio",
        "unfocused_volume",
        &mut settings.audio.unfocused_volume,
        0.0..=1.0,
    );
    let mut delay: Option<String> = None;
    cx.opt(&mut audio, "audio", "hitsound_delay", &mut delay);
    if let Some(name) = delay {
        match HitsoundDelay::from_name(&name) {
            Some(delay) => settings.audio.hitsound_delay = delay,
            None => cx.warn(format!(
                "audio.hitsound_delay: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut level = f64::from(settings.audio.positional_hitsounds_level);
    cx.float(
        &mut audio,
        "audio",
        "positional_hitsounds_level",
        &mut level,
        0.0..=1.0,
    );
    settings.audio.positional_hitsounds_level = ((level * 100.0).round() / 100.0) as f32;
    let mut sounds: Option<String> = None;
    cx.opt(&mut audio, "audio", "menu_sounds", &mut sounds);
    if let Some(name) = sounds {
        match MenuSounds::from_name(&name) {
            Some(sounds) => settings.audio.menu_sounds = sounds,
            None => cx.warn(format!(
                "audio.menu_sounds: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.float(
        &mut audio,
        "audio",
        "menu_sounds_volume",
        &mut settings.audio.menu_sounds_volume,
        0.0..=1.0,
    );
    if let Some(sounds) = audio.remove("sounds") {
        read_sounds(&mut cx, sounds, &mut settings.audio);
    }
    cx.unknown(&audio, "audio");

    let mut timing = cx.section(&mut table, "timing");
    cx.float(
        &mut timing,
        "timing",
        "global_offset_ms",
        &mut settings.timing.global_offset_ms,
        Timing::OFFSET_RANGE,
    );
    cx.field(
        &mut timing,
        "timing",
        "offset_per_device",
        &mut settings.timing.offset_per_device,
        |_| Ok(()),
    );
    if let Some(offsets) = timing.remove("device_offsets") {
        read_device_offsets(&mut cx, offsets, &mut settings.timing.device_offsets);
    }
    cx.unknown(&timing, "timing");

    let mut frame = cx.section(&mut table, "frame");
    // An update rate below the minimum is read as the minimum.
    if let Some(low) = frame.get("update_hz").and_then(|v| match v {
        Value::Float(f) => Some(*f),
        Value::Integer(i) => Some(*i as f64),
        _ => None,
    }) && low > 0.0
        && low < MIN_UPDATE_HZ
    {
        frame.insert("update_hz".to_string(), Value::Float(MIN_UPDATE_HZ));
    }
    cx.float(
        &mut frame,
        "frame",
        "update_hz",
        &mut settings.frame.update_hz,
        MIN_UPDATE_HZ..=MAX_UPDATE_HZ,
    );
    if let Some(value) = frame.remove("draw") {
        match DrawRate::from_value(&value) {
            Ok(rate) => settings.frame.draw = rate,
            Err(e) => cx.warn(format!("frame.draw: {e}, using the default")),
        }
    }
    if let Some(value) = frame.remove("menu_draw") {
        match DrawRate::from_value(&value) {
            Ok(rate) => settings.frame.menu_draw = rate,
            Err(e) => cx.warn(format!("frame.menu_draw: {e}, using the default")),
        }
    }
    cx.field(
        &mut frame,
        "frame",
        "show_fps",
        &mut settings.frame.show_fps,
        |_| Ok(()),
    );
    let mut corner: Option<String> = None;
    cx.opt(&mut frame, "frame", "fps_corner", &mut corner);
    if let Some(name) = corner {
        match corner_from_name(&name) {
            Some(corner) => settings.frame.fps_corner = corner,
            None => cx.warn(format!(
                "frame.fps_corner: unknown corner \"{name}\", using the default"
            )),
        }
    }
    let mut screens: Option<String> = None;
    cx.opt(&mut frame, "frame", "fps_screens", &mut screens);
    if let Some(name) = screens {
        match FpsScreens::from_name(&name) {
            Some(screens) => settings.frame.fps_screens = screens,
            None => cx.warn(format!(
                "frame.fps_screens: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut mode: Option<String> = None;
    cx.opt(&mut frame, "frame", "fps_mode", &mut mode);
    if let Some(name) = mode {
        match slam_play::FpsMode::from_name(&name) {
            Some(mode) => settings.frame.fps_mode = mode,
            None => cx.warn(format!(
                "frame.fps_mode: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.unknown(&frame, "frame");

    let mut gameplay = cx.section(&mut table, "gameplay");
    cx.float(
        &mut gameplay,
        "gameplay",
        "dim",
        &mut settings.gameplay.dim,
        0.0..=1.0,
    );
    cx.float(
        &mut gameplay,
        "gameplay",
        "gamma",
        &mut settings.gameplay.gamma,
        crate::settings::model::Gameplay::GAMMA_EXTENDED_RANGE,
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "extended_gamma",
        &mut settings.gameplay.extended_gamma,
        |_| Ok(()),
    );
    // A gamma past the usual range counts only with the extended gamma on (ADR-0249).
    let extended = settings.gameplay.extended_gamma;
    settings.gameplay.set_extended_gamma(extended);
    cx.field(
        &mut gameplay,
        "gameplay",
        "beatmap_skins",
        &mut settings.gameplay.beatmap_skins,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "beatmap_skin_over_profile",
        &mut settings.gameplay.beatmap_skin_over_profile,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "player_loader",
        &mut settings.gameplay.player_loader,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "beatmap_colours",
        &mut settings.gameplay.beatmap_colours,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "beatmap_hitsounds",
        &mut settings.gameplay.beatmap_hitsounds,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "always_play_first_combo_break",
        &mut settings.gameplay.always_play_first_combo_break,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "warning_arrows",
        &mut settings.gameplay.warning_arrows,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "skip_breaks",
        &mut settings.gameplay.skip_breaks,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "practice",
        &mut settings.gameplay.practice,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "countdown",
        &mut settings.gameplay.countdown,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "service_sounds",
        &mut settings.gameplay.service_sounds,
        |_| Ok(()),
    );
    let mut border: Option<String> = None;
    cx.opt(&mut gameplay, "gameplay", "playfield_border", &mut border);
    if let Some(name) = border {
        match PlayfieldBorder::from_name(&name) {
            Some(border) => settings.gameplay.playfield_border = border,
            None => cx.warn(format!(
                "gameplay.playfield_border: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut break_display: Option<String> = None;
    cx.opt(
        &mut gameplay,
        "gameplay",
        "break_display",
        &mut break_display,
    );
    if let Some(name) = break_display {
        match BreakDisplay::from_name(&name) {
            Some(display) => settings.gameplay.break_display = display,
            None => cx.warn(format!(
                "gameplay.break_display: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.field(
        &mut gameplay,
        "gameplay",
        "disable_win_key",
        &mut settings.gameplay.disable_win_key,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "mouse_buttons",
        &mut settings.gameplay.mouse_buttons,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "snaking_in",
        &mut settings.gameplay.snaking_in,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "snaking_out",
        &mut settings.gameplay.snaking_out,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "hit_lighting",
        &mut settings.gameplay.hit_lighting,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "hit_animations",
        &mut settings.gameplay.hit_animations,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "combo_bursts",
        &mut settings.gameplay.combo_bursts,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "key_overlay",
        &mut settings.gameplay.key_overlay,
        |_| Ok(()),
    );
    let mut animation: Option<String> = None;
    cx.opt(
        &mut gameplay,
        "gameplay",
        "key_overlay_animation",
        &mut animation,
    );
    if let Some(name) = animation {
        match KeyOverlayAnimation::from_name(&name) {
            Some(animation) => settings.gameplay.key_overlay_animation = animation,
            None => cx.warn(format!(
                "gameplay.key_overlay_animation: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.field(
        &mut gameplay,
        "gameplay",
        "hud_animations",
        &mut settings.gameplay.hud_animations,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "cursor_trail",
        &mut settings.gameplay.cursor_trail,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "cursor_ripple",
        &mut settings.gameplay.cursor_ripple,
        |_| Ok(()),
    );
    cx.field(
        &mut gameplay,
        "gameplay",
        "restart_animation",
        &mut settings.gameplay.restart_animation,
        |_| Ok(()),
    );
    cx.float(
        &mut gameplay,
        "gameplay",
        "cursor_size",
        &mut settings.gameplay.cursor_size,
        0.1..=2.0,
    );
    settings.gameplay.cursor_size = (settings.gameplay.cursor_size * 100.0).round() / 100.0;
    cx.field(
        &mut gameplay,
        "gameplay",
        "auto_cursor_size",
        &mut settings.gameplay.auto_cursor_size,
        |_| Ok(()),
    );
    let mut cursor_style: Option<String> = None;
    cx.opt(&mut gameplay, "gameplay", "cursor_style", &mut cursor_style);
    if let Some(name) = cursor_style {
        match CursorStyle::from_name(&name) {
            Some(style) => settings.gameplay.cursor_style = style,
            None => cx.warn(format!(
                "gameplay.cursor_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut rules: Option<String> = None;
    cx.opt(&mut gameplay, "gameplay", "rules", &mut rules);
    if let Some(name) = rules {
        match slam_osu::RulesProfile::from_name(&name) {
            Some(profile) => settings.gameplay.rules = profile,
            None => cx.warn(format!(
                "gameplay.rules: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut style: Option<String> = None;
    cx.opt(&mut gameplay, "gameplay", "pause_menu_style", &mut style);
    if let Some(name) = style {
        match PauseMenuStyle::from_name(&name) {
            Some(style) => settings.gameplay.pause_menu_style = style,
            None => cx.warn(format!(
                "gameplay.pause_menu_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut style: Option<String> = None;
    cx.opt(&mut gameplay, "gameplay", "skip_button", &mut style);
    if let Some(name) = style {
        match crate::settings::SkipButtonStyle::from_name(&name) {
            Some(style) => settings.gameplay.skip_button = style,
            None => cx.warn(format!(
                "gameplay.skip_button: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut scale = f64::from(settings.gameplay.pause_menu_scale);
    cx.float(
        &mut gameplay,
        "gameplay",
        "pause_menu_scale",
        &mut scale,
        f64::from(UI_SCALE_RANGE.0)..=f64::from(UI_SCALE_RANGE.1),
    );
    settings.gameplay.pause_menu_scale = ((scale * 20.0).round() / 20.0) as f32;
    cx.float(
        &mut gameplay,
        "gameplay",
        "hold_to_confirm_ms",
        &mut settings.gameplay.hold_to_confirm_ms,
        crate::settings::model::Gameplay::HOLD_TO_CONFIRM_RANGE,
    );
    settings.gameplay.hold_to_confirm_ms = settings.gameplay.hold_to_confirm_ms.round();
    // Retired in favour of the HUD layout (ADR-0109); read only to migrate it.
    let mut legacy_scale = f64::NAN;
    cx.float(
        &mut gameplay,
        "gameplay",
        "hit_error_scale",
        &mut legacy_scale,
        0.5..=2.0,
    );
    let legacy_hit_error_scale =
        (!legacy_scale.is_nan()).then(|| (legacy_scale * 100.0).round() / 100.0);
    cx.unknown(&gameplay, "gameplay");

    let mut hud = cx.section(&mut table, "hud");
    cx.field(
        &mut hud,
        "hud",
        "layout",
        &mut settings.hud.layout,
        |id: &String| match crate::hud_layouts::LayoutId::parse(id) {
            Some(_) => Ok(()),
            None if RETIRED_LAYOUTS.iter().any(|(old, _)| old == id) => Ok(()),
            None => Err(format!("`{id}` is not a layout id")),
        },
    );
    if let Some((_, now)) = RETIRED_LAYOUTS
        .iter()
        .find(|(old, _)| *old == settings.hud.layout)
    {
        settings.hud.layout = now.id().to_owned();
    }
    let mut meter = f64::from(settings.hud.stable_meter_scale);
    cx.float(&mut hud, "hud", "stable_meter_scale", &mut meter, 0.5..=2.0);
    settings.hud.stable_meter_scale = ((meter * 100.0).round() / 100.0) as f32;
    cx.field(
        &mut hud,
        "hud",
        "leaderboard",
        &mut settings.hud.leaderboard,
        |_| Ok(()),
    );
    cx.unknown(&hud, "hud");

    // The results layout (ADR-0301). Without one, the retired `general.results_style`
    // says what the screen showed: `slam` is SLAM's, `skin` the skin's look, which the
    // first skin that is loaded settles.
    let mut results = cx.section(&mut table, "results");
    let mut layout: Option<String> = None;
    cx.opt(&mut results, "results", "layout", &mut layout);
    use slam_ui::results::choice::ResultsChoice;
    match (layout, results_style.as_deref()) {
        (Some(id), _)
            if ResultsChoice::from_id(&id).is_some()
                || crate::hud_layouts::LayoutId::parse(&id).is_some_and(|l| !l.is_builtin()) =>
        {
            settings.results.layout = id
        }
        (Some(id), _) => cx.warn(format!(
            "results.layout: unknown layout \"{id}\", using the default"
        )),
        (None, Some("skin")) => {
            settings.results.layout = ResultsChoice::FromStyle.id().to_owned();
        }
        (None, Some("slam") | None) => {}
        (None, Some(name)) => cx.warn(format!(
            "general.results_style: unknown value \"{name}\", using the default"
        )),
    }
    cx.unknown(&results, "results");

    let mut song_select = cx.section(&mut table, "song_select");
    cx.float(
        &mut song_select,
        "song_select",
        "background_dim",
        &mut settings.song_select.background_dim,
        0.0..=1.0,
    );
    for (key, slot, range) in [
        (
            "set_height",
            &mut settings.song_select.set_height,
            48.0_f64..=120.0,
        ),
        (
            "difficulty_height",
            &mut settings.song_select.difficulty_height,
            30.0_f64..=90.0,
        ),
    ] {
        let mut height = f64::from(*slot);
        cx.float(&mut song_select, "song_select", key, &mut height, range);
        *slot = height.round() as f32;
    }
    for (key, slot) in [
        ("info_width", &mut settings.song_select.info_width),
        ("info_height", &mut settings.song_select.info_height),
    ] {
        let mut multiplier = f64::from(*slot);
        cx.float(
            &mut song_select,
            "song_select",
            key,
            &mut multiplier,
            0.5..=1.5,
        );
        *slot = ((multiplier * 20.0).round() / 20.0) as f32;
    }
    let mut curve = f64::from(settings.song_select.curve);
    cx.float(
        &mut song_select,
        "song_select",
        "curve",
        &mut curve,
        0.0..=2.0,
    );
    settings.song_select.curve = ((curve * 10.0).round() / 10.0) as f32;
    cx.field(
        &mut song_select,
        "song_select",
        "info_auto_width",
        &mut settings.song_select.info_auto_width,
        |_| Ok(()),
    );
    let mut difficulty_info: Option<String> = None;
    cx.opt(
        &mut song_select,
        "song_select",
        "difficulty_info",
        &mut difficulty_info,
    );
    if let Some(name) = difficulty_info {
        match DifficultyInfo::from_name(&name) {
            Some(info) => settings.song_select.difficulty_info = info,
            None => cx.warn(format!(
                "song_select.difficulty_info: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut mod_hotkeys: Option<String> = None;
    cx.opt(
        &mut song_select,
        "song_select",
        "mod_hotkeys",
        &mut mod_hotkeys,
    );
    if let Some(name) = mod_hotkeys {
        match crate::settings::model::ModHotkeyStyle::from_name(&name) {
            Some(style) => settings.song_select.mod_hotkeys = style,
            None => cx.warn(format!(
                "song_select.mod_hotkeys: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut thumbnails: Option<String> = None;
    cx.opt(
        &mut song_select,
        "song_select",
        "thumbnails",
        &mut thumbnails,
    );
    if let Some(name) = thumbnails {
        match Thumbnails::from_name(&name) {
            Some(thumbnails) => settings.song_select.thumbnails = thumbnails,
            None => cx.warn(format!(
                "song_select.thumbnails: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut thumbnail_style: Option<String> = None;
    cx.opt(
        &mut song_select,
        "song_select",
        "thumbnail_style",
        &mut thumbnail_style,
    );
    if let Some(name) = thumbnail_style {
        match ThumbnailStyle::from_name(&name) {
            Some(style) => settings.song_select.thumbnail_style = style,
            None => cx.warn(format!(
                "song_select.thumbnail_style: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.field(
        &mut song_select,
        "song_select",
        "selected_pattern",
        &mut settings.song_select.selected_pattern,
        |_| Ok(()),
    );
    let mut presets: Option<Vec<String>> = None;
    cx.opt(&mut song_select, "song_select", "mod_presets", &mut presets);
    if let Some(presets) = presets {
        let count = presets.len();
        settings.song_select.mod_presets = crate::mod_presets::sanitise(presets);
        if settings.song_select.mod_presets.len() != count {
            cx.warn(
                "song_select.mod_presets: dropped unknown, repeated or surplus presets".to_owned(),
            );
        }
    }
    let mut sort: Option<String> = None;
    cx.opt(&mut song_select, "song_select", "sort", &mut sort);
    if let Some(name) = sort {
        match SortMode::from_name(&name) {
            Some(mode) => settings.song_select.sort = mode,
            None => cx.warn(format!(
                "song_select.sort: unknown value \"{name}\", using the default"
            )),
        }
    }
    let mut group: Option<String> = None;
    cx.opt(&mut song_select, "song_select", "group", &mut group);
    if let Some(name) = group {
        match GroupMode::from_name(&name) {
            Some(mode) => settings.song_select.group = mode,
            None => cx.warn(format!(
                "song_select.group: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.field(
        &mut song_select,
        "song_select",
        "collection",
        &mut settings.song_select.collection,
        |_| Ok(()),
    );
    for (key, slot) in [
        ("star_min", &mut settings.song_select.star_min),
        ("star_max", &mut settings.song_select.star_max),
    ] {
        let mut stars = f64::from(*slot);
        cx.float(
            &mut song_select,
            "song_select",
            key,
            &mut stars,
            0.0..=f64::from(slam_ui::song_select::STAR_MAX),
        );
        *slot = stars as f32;
    }
    // Half stars, the low handle never above the high one.
    let choice = settings.song_select.filter_choice().clamped();
    settings.song_select.star_min = choice.star_min;
    settings.song_select.star_max = choice.star_max;
    // Removed main-menu Continue card (ADR-0244).
    song_select.remove("last_played");
    cx.unknown(&song_select, "song_select");

    read_window(&mut cx, &mut table, &mut settings.window);

    let mut input = cx.section(&mut table, "input");
    cx.field(
        &mut input,
        "input",
        "high_precision_mouse",
        &mut settings.input.high_precision_mouse,
        |_| Ok(()),
    );
    cx.field(
        &mut input,
        "input",
        "mouse_side_buttons",
        &mut settings.input.mouse_side_buttons,
        |_| Ok(()),
    );
    cx.float(
        &mut input,
        "input",
        "sensitivity",
        &mut settings.input.sensitivity,
        f64::NEG_INFINITY..=f64::INFINITY,
    );
    let sensitivity = settings.input.sensitivity;
    if !InputSettings::SENSITIVITY_RANGE.contains(&sensitivity) {
        cx.warn(format!(
            "input.sensitivity: {sensitivity} is outside [{}, {}], clamped",
            InputSettings::SENSITIVITY_RANGE.start(),
            InputSettings::SENSITIVITY_RANGE.end()
        ));
    }
    settings.input.sensitivity = InputSettings::clean_sensitivity(sensitivity);
    if let Some(value) = input.remove("bindings") {
        match value {
            Value::Array(items) => {
                let mut entries = Vec::new();
                let mut skipped = 0;
                for (i, item) in items.into_iter().enumerate() {
                    let name = format!("input.bindings[{i}]");
                    match item.try_into::<RawBinding>() {
                        Ok(raw) => {
                            let entry = BindingEntry {
                                input: raw.input,
                                action: raw.action,
                            };
                            if let Some(binding) = entry.to_binding() {
                                if Settings::key_allowed(
                                    KeySlot::Play(binding.action, 0),
                                    Combo::plain(binding.input),
                                ) {
                                    entries.push(binding);
                                } else {
                                    skipped += 1;
                                    cx.warn(format!(
                                        "{name}: {} is reserved for the window, entry skipped",
                                        entry.input
                                    ));
                                }
                            } else {
                                skipped += 1;
                                cx.warn(format!(
                                    "{name}: unknown input \"{}\" or action \"{}\", entry skipped",
                                    entry.input, entry.action
                                ));
                            }
                        }
                        Err(e) => {
                            skipped += 1;
                            cx.warn(format!("{name}: {}, entry skipped", e.message()));
                        }
                    }
                }
                if entries.is_empty() && skipped > 0 {
                    cx.warn("input.bindings: no valid entry, using the defaults".to_string());
                } else {
                    if entries.len() > MAX_BINDINGS {
                        cx.warn(format!(
                            "input.bindings: {} entries, only the first {MAX_BINDINGS} are used",
                            entries.len()
                        ));
                    }
                    settings.input.bindings = Bindings::new(&entries);
                }
            }
            other => cx.warn(format!(
                "input.bindings: expected an array, got {}, using the default",
                other.type_str()
            )),
        }
    }
    cx.unknown(&input, "input");

    let mut hotkeys = cx.section(&mut table, "hotkeys");
    let mut set = [false; KeySlot::HOTKEYS.len()];
    for (i, (name, slot)) in KeySlot::HOTKEY_NAMES.into_iter().enumerate() {
        let mut value: Option<String> = None;
        cx.opt(&mut hotkeys, "hotkeys", name, &mut value);
        let Some(value) = value else { continue };
        set[i] = true;
        let combo = if value.trim().is_empty() {
            None
        } else {
            match keys::combo_from_name(&value) {
                Some(combo) => Some(combo),
                None => {
                    cx.warn(format!(
                        "hotkeys.{name}: unknown input \"{value}\", left unbound"
                    ));
                    None
                }
            }
        };
        settings.set_hotkey(slot, combo);
    }
    cx.unknown(&hotkeys, "hotkeys");
    // A file from before one of these keys leaves it on its default: what the player already
    // put there wins, and the new one stays unbound, silently.
    for (i, slot) in KeySlot::HOTKEYS.into_iter().enumerate() {
        if !set[i]
            && matches!(
                slot,
                KeySlot::Screenshot
                    | KeySlot::ToggleLeaderboard
                    | KeySlot::Practice
                    | KeySlot::ToggleHud
                    | KeySlot::ToggleMods
                    | KeySlot::RandomBeatmap
                    | KeySlot::BeatmapOptions
            )
            && let Some(combo) = settings.key(slot)
            && settings.key_conflict(slot, combo).is_some()
        {
            settings.clear_key(slot);
        }
    }
    // A hotkey on a gameplay or menu key, or on another hotkey's, would do both: the other
    // wins, as the settings screen cannot write it so.
    for (name, slot) in KeySlot::HOTKEY_NAMES {
        let Some(combo) = settings.key(slot) else {
            continue;
        };
        if settings.key_conflict(slot, combo).is_some() || !Settings::key_allowed(slot, combo) {
            cx.warn(format!(
                "hotkeys.{name}: {} is a gameplay, menu or other hotkey's key, left unbound",
                keys::combo_name(combo)
            ));
            settings.clear_key(slot);
        }
    }

    let mut updates = cx.section(&mut table, "updates");
    cx.field(
        &mut updates,
        "updates",
        "check",
        &mut settings.updates.check,
        |_| Ok(()),
    );
    let mut channel: Option<String> = None;
    cx.opt(&mut updates, "updates", "channel", &mut channel);
    if let Some(name) = channel {
        match crate::update::Channel::from_name(&name) {
            Some(channel) => settings.updates.channel = channel,
            None => cx.warn(format!(
                "updates.channel: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.unknown(&updates, "updates");

    let mut scaling = cx.section(&mut table, "scaling");
    let mut mode: Option<String> = None;
    cx.opt(&mut scaling, "scaling", "mode", &mut mode);
    if let Some(name) = mode {
        match ScalingMode::from_name(&name) {
            Some(mode) => settings.scaling.mode = mode,
            None => cx.warn(format!(
                "scaling.mode: unknown value \"{name}\", using the default"
            )),
        }
    }
    for (key, slot, least) in [
        ("width", &mut settings.scaling.width, 0.2),
        ("height", &mut settings.scaling.height, 0.2),
        ("x", &mut settings.scaling.x, 0.0),
        ("y", &mut settings.scaling.y, 0.0),
        ("dim", &mut settings.scaling.dim, 0.0),
    ] {
        let mut value = f64::from(*slot);
        cx.float(&mut scaling, "scaling", key, &mut value, least..=1.0);
        *slot = ((value * 100.0).round() / 100.0) as f32;
    }
    cx.field(
        &mut scaling,
        "scaling",
        "background",
        &mut settings.scaling.background,
        |_| Ok(()),
    );
    cx.unknown(&scaling, "scaling");

    let mut metronome = cx.section(&mut table, "metronome");
    let slot = &mut settings.metronome;
    for (key, on) in [("on", &mut slot.on), ("accent", &mut slot.accent)] {
        cx.field(&mut metronome, "metronome", key, on, |_| Ok(()));
    }
    let mut volume = f64::from(slot.volume);
    cx.float(
        &mut metronome,
        "metronome",
        "volume",
        &mut volume,
        0.0..=1.0,
    );
    slot.volume = ((volume * 100.0).round() / 100.0) as f32;
    cx.field(
        &mut metronome,
        "metronome",
        "division",
        &mut slot.division,
        |division| {
            slam_play::metronome::DIVISIONS
                .contains(division)
                .then_some(())
                .ok_or_else(|| "expected 1, 2, 3, 4 or 6".to_owned())
        },
    );
    let mut sound: Option<String> = None;
    cx.opt(&mut metronome, "metronome", "sound", &mut sound);
    if let Some(name) = sound {
        match slam_play::metronome::MetronomeSound::from_name(&name) {
            Some(sound) => slot.sound = sound,
            None => cx.warn(format!(
                "metronome.sound: unknown value \"{name}\", using the default"
            )),
        }
    }
    cx.unknown(&metronome, "metronome");

    cx.unknown(&table, "");

    let status = if cx.warnings.is_empty() {
        LoadStatus::Ok
    } else {
        LoadStatus::Recovered
    };
    Loaded {
        settings,
        warnings: cx.warnings,
        status,
        legacy_hit_error_scale,
    }
}

/// The `[window]` section (ADR-0070): each invalid value falls back to its default.
fn read_window(cx: &mut Ctx, table: &mut Table, window: &mut Window) {
    let mut section = cx.section(table, "window");
    let mut mode: Option<String> = None;
    cx.opt(&mut section, "window", "mode", &mut mode);
    if let Some(name) = mode {
        match window_mode_from_name(&name) {
            Some(mode) => window.mode = mode,
            None => cx.warn(format!(
                "window.mode: unknown mode \"{name}\", using the default"
            )),
        }
    }
    let mut size: Option<String> = None;
    cx.opt(&mut section, "window", "fullscreen_size", &mut size);
    if let Some(text) = size {
        match parse_size(&text) {
            _ if text == "native" => window.fullscreen_size = None,
            Some(size) if Window::size_fits(size, Window::MIN_FULLSCREEN_SIZE) => {
                window.fullscreen_size = Some(size);
            }
            _ => cx.warn(format!(
                "window.fullscreen_size: \"{text}\" is not \"native\" or a size from {} to {}, using the default",
                size_text(Window::MIN_FULLSCREEN_SIZE),
                size_text([Window::MAX_SIDE; 2])
            )),
        }
    }
    let mut size: Option<String> = None;
    cx.opt(&mut section, "window", "windowed_size", &mut size);
    if let Some(text) = size {
        match parse_size(&text) {
            Some(size) if Window::size_fits(size, Window::MIN_WINDOWED_SIZE) => {
                window.windowed_size = size;
            }
            _ => cx.warn(format!(
                "window.windowed_size: \"{text}\" is not a size from {} to {}, using the default",
                size_text(Window::MIN_WINDOWED_SIZE),
                size_text([Window::MAX_SIDE; 2])
            )),
        }
    }
    cx.field(
        &mut section,
        "window",
        "display",
        &mut window.display,
        |&d| {
            if d <= Window::MAX_DISPLAY {
                Ok(())
            } else {
                Err(format!("{d} is above {}", Window::MAX_DISPLAY))
            }
        },
    );
    read_position(cx, &mut section, &mut window.windowed_position);
    cx.field(
        &mut section,
        "window",
        "minimise_on_focus_loss",
        &mut window.minimise_on_focus_loss,
        |_| Ok(()),
    );
    let mut driver: Option<String> = None;
    cx.opt(&mut section, "window", "video_driver", &mut driver);
    if let Some(name) = driver {
        match VideoDriver::parse(&name) {
            Some(driver) => window.video_driver = driver,
            None => cx.warn(format!(
                "window.video_driver: unknown driver \"{name}\", using the default"
            )),
        }
    }
    let mut renderer: Option<String> = None;
    cx.opt(&mut section, "window", "renderer", &mut renderer);
    if let Some(name) = renderer {
        match RendererChoice::from_name(&name) {
            Some(renderer) => window.renderer = renderer,
            None => cx.warn(format!(
                "window.renderer: unknown renderer \"{name}\", using the default"
            )),
        }
    }
    cx.unknown(&section, "window");
}

/// `windowed_position = [x, y]`, numbers in [`Window::POSITION_RANGE`] (ADR-0073).
fn read_position(cx: &mut Ctx, section: &mut Table, slot: &mut [f32; 2]) {
    let Some(value) = section.remove("windowed_position") else {
        return;
    };
    let number = |v: &Value| match v {
        Value::Float(f) => Some(*f as f32),
        Value::Integer(i) => Some(*i as f32),
        _ => None,
    };
    let position = match &value {
        Value::Array(items) if items.len() == 2 => number(&items[0]).zip(number(&items[1])),
        _ => None,
    };
    match position {
        Some((x, y))
            if Window::POSITION_RANGE.contains(&x) && Window::POSITION_RANGE.contains(&y) =>
        {
            *slot = [x, y];
        }
        _ => cx.warn(format!(
            "window.windowed_position: {value} is not two numbers from {} to {}, using the default",
            Window::POSITION_RANGE.start(),
            Window::POSITION_RANGE.end()
        )),
    }
}

fn size_text([w, h]: [u16; 2]) -> String {
    format!("{w}x{h}")
}

#[derive(serde::Deserialize)]
struct RawBinding {
    input: String,
    action: String,
}

/// Serializes settings with the `version` key first.
pub fn to_toml_string(settings: &Settings) -> Result<String, toml::ser::Error> {
    #[derive(serde::Serialize)]
    struct File<'a> {
        version: i64,
        #[serde(flatten)]
        settings: &'a Settings,
    }
    toml::to_string(&File {
        version: CURRENT_VERSION,
        settings,
    })
}

/// Writes settings atomically: a temporary file in the same directory, flushed to disk,
/// then renamed over `path`.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let text = to_toml_string(settings).map_err(io::Error::other)?;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp: PathBuf = path.to_path_buf();
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    tmp.set_file_name(name);
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Loads settings; when the file is missing, writes the defaults. A broken or recovered
/// file is never overwritten.
pub fn load_or_create(path: &Path) -> Loaded {
    let mut loaded = load(path);
    if loaded.status == LoadStatus::Missing {
        // Set the language once so restarting partway through the welcome keeps it.
        loaded.settings.general.language = Some(crate::i18n::system_language().to_owned());
        if let Err(e) = save(path, &loaded.settings) {
            tracing::warn!("settings: cannot write {}: {e}", path.display());
        }
    }
    loaded
}

/// Reads `audio.sounds`: a sound's name to how it plays (ADR-0255). Unknown sounds are
/// skipped with a warning, bad values take the default.
fn read_sounds(cx: &mut Ctx, value: Value, out: &mut Audio) {
    let Value::Table(sounds) = value else {
        cx.warn(format!(
            "audio.sounds: expected a table, got {}",
            value.type_str()
        ));
        return;
    };
    for (name, value) in sounds {
        let section = format!("audio.sounds.{name}");
        if crate::menu_sounds::MenuSound::from_name(&name).is_none() {
            cx.warn(format!("{section}: unknown sound, skipped"));
            continue;
        }
        let Value::Table(mut table) = value else {
            cx.warn(format!(
                "{section}: expected a table, got {}, skipped",
                value.type_str()
            ));
            continue;
        };
        let mut sound = SoundSettings::default();
        cx.field(&mut table, &section, "on", &mut sound.on, |_| Ok(()));
        let mut source: Option<String> = None;
        cx.opt(&mut table, &section, "source", &mut source);
        if let Some(source) = source {
            sound.source = SoundSource::from_name(&source);
            if sound.source.is_none() {
                cx.warn(format!(
                    "{section}.source: unknown value \"{source}\", using the default"
                ));
            }
        }
        cx.opt(&mut table, &section, "file", &mut sound.file);
        // A name in the sounds folder, never a path out of it (nor `C:name` on Windows).
        if sound
            .file
            .as_ref()
            .is_some_and(|f| f.is_empty() || f.contains(['/', '\\', ':']) || f == "..")
        {
            cx.warn(format!("{section}.file: not a file name, ignoring it"));
            sound.file = None;
        }
        for (key, value, range) in [
            ("volume", &mut sound.volume, SoundSettings::VOLUME_RANGE),
            ("pitch", &mut sound.pitch, SoundSettings::PITCH_RANGE),
            ("length", &mut sound.length, SoundSettings::LENGTH_RANGE),
        ] {
            cx.float(&mut table, &section, key, value, range);
        }
        cx.unknown(&table, &section);
        if sound != SoundSettings::default() {
            out.sounds.insert(name, sound);
        }
    }
}

/// Reads `timing.device_offsets`: device key to milliseconds. An entry that is not a number
/// or lies outside [`Timing::OFFSET_RANGE`] is skipped with a warning.
fn read_device_offsets(cx: &mut Ctx, value: Value, out: &mut BTreeMap<String, f64>) {
    let Value::Table(table) = value else {
        cx.warn(format!(
            "timing.device_offsets: expected a table, got {}",
            value.type_str()
        ));
        return;
    };
    for (key, value) in table {
        let ms = match value {
            Value::Float(f) => f,
            Value::Integer(i) => i as f64,
            other => {
                cx.warn(format!(
                    "timing.device_offsets.\"{key}\": expected a number, got {}, skipped",
                    other.type_str()
                ));
                continue;
            }
        };
        if !Timing::OFFSET_RANGE.contains(&ms) {
            cx.warn(format!(
                "timing.device_offsets.\"{key}\": {ms} is outside [{}, {}], skipped",
                Timing::OFFSET_RANGE.start(),
                Timing::OFFSET_RANGE.end()
            ));
            continue;
        }
        out.insert(key, ms);
    }
}
