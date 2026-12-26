//! HUD layouts: the data model, the built-in presets and the JSON format.
//!
//! A layout says where the elements of three screens go: the in-game HUD (`gameplay`), the
//! pause menu and fail window (`pause`) and the results screen (`results`). Each section is a
//! list of [`LayoutElement`]s. Positions are offsets in 640x480 screen units from an anchor
//! point of the screen to an origin point of the element (as in stable and the lazer HUD
//! JSON); rotation is in degrees. See ADR-0061 and ADR-0109.
//!
//! Unknown component kinds, element fields, properties and top-level fields are kept as they
//! are, so a layout written by a newer SLAM survives an edit in an older one.
//!
//! The built-in presets place the elements as the clients do:
//! - `stable` after McOsu `db2add2`: `src/App/Osu/OsuHUD.cpp` (`drawScore`, `drawAccuracy`,
//!   `drawCombo`, `drawScorebarBg`, `drawSkip`), offsets taken as screen units; the hit error
//!   meter as lazer's `LegacySkin` places it (bottom centre). As there, the accuracy hangs
//!   below the score and the song progress left of the accuracy (`attach`, ADR-0112), at
//!   the gaps lazer's `LegacySkin` leaves; the combo keeps `LegacyDefaultComboCounter`'s
//!   margin. Lazer scales a margin with its drawable: the accuracy's 17 and 9 at 0.576, the
//!   score's 10 at 0.96, the combo's 10 at 1.28 (lazer pixels × 0.625 to units).
//! - `lazer` after osu!lazer 2026.1005.0-lazer: `osu.Game/Skinning/ArgonSkin.cs` (the default
//!   skin's `MainHUDComponents`) and `osu.Game/Screens/Play/SkipOverlay.cs`, its 1024x768
//!   pixels converted to screen units (x 0.625).
//! - `slam` is `stable` for now, because the extra components of ADR-0109 (unstable rate,
//!   key counter, pp counter) are not drawn yet.
//!
//! A hit error meter element takes its style from the `style` property: `legacy` (the
//! default) or `bar` (ADR-0050).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

mod place;

pub use place::{SCREEN_UNITS, SlotPlacement, unit_scale};

/// The layout format version this build reads and writes.
pub const LAYOUT_VERSION: u32 = 1;

/// One of nine anchor points of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    TopLeft,
    TopCentre,
    TopRight,
    CentreLeft,
    Centre,
    CentreRight,
    BottomLeft,
    BottomCentre,
    BottomRight,
}

/// The kind of an element; unknown kinds are kept verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentKind {
    Score,
    Accuracy,
    Combo,
    Health,
    HitErrorMeter,
    SkipButton,
    SongProgress,
    UnstableRate,
    KeyCounter,
    PpCounter,
    ModDisplay,
    /// The pause and fail menus' dim and stable's background image (ADR-0199).
    PauseBackground,
    /// The menu's title.
    PauseTitle,
    /// The menu's column of buttons.
    PauseButtons,
    /// The retries, progress and accuracy lines.
    PauseInfo,
    /// The fail menu's button that saves the replay.
    PauseSaveReplay,
    /// The results screen's background (ADR-0199).
    ResultsBackground,
    /// The beatmap's title.
    ResultsTitle,
    /// The rank letter.
    ResultsRank,
    /// The left column: score, accuracy, combo, mods, hit error, unstable rate.
    ResultsInfo,
    /// The right column of judgement counts.
    ResultsStats,
    /// The health graph.
    ResultsGraph,
    /// The retry and back buttons.
    ResultsButtons,
    /// The key hint above the buttons.
    ResultsHint,
    /// A part of SLAM's results screen (ADR-0301): a plain card other parts stand on.
    ResultsCard,
    /// The beatmap: title, artist, stars, difficulty, mods, mapper.
    ResultsBeatmap,
    /// The accuracy ring with the rank, the score, who played and the personal best.
    ResultsAccuracy,
    /// The accuracy, combo and pp tiles.
    ResultsTiles,
    /// The pp breakdown.
    ResultsPp,
    /// The details of the play.
    ResultsDetails,
    /// The judgements' ring and the max combo.
    ResultsJudgements,
    /// The timing distribution.
    ResultsTiming,
    /// The hit error over time.
    ResultsHitError,
    /// The health graph.
    ResultsHealth,
    /// The first misses and the button to all of them.
    ResultsMisses,
    /// The local scores of the beatmap.
    ResultsLocal,
    /// The bar of buttons along the bottom.
    ResultsFooter,
    /// A kind this build does not know.
    Unknown(String),
}

impl ComponentKind {
    /// The name in the JSON file.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Score => "score",
            Self::Accuracy => "accuracy",
            Self::Combo => "combo",
            Self::Health => "health",
            Self::HitErrorMeter => "hit_error_meter",
            Self::SkipButton => "skip_button",
            Self::SongProgress => "song_progress",
            Self::UnstableRate => "unstable_rate",
            Self::KeyCounter => "key_counter",
            Self::PpCounter => "pp_counter",
            Self::ModDisplay => "mod_display",
            Self::PauseBackground => "pause_background",
            Self::PauseTitle => "pause_title",
            Self::PauseButtons => "pause_buttons",
            Self::PauseInfo => "pause_info",
            Self::PauseSaveReplay => "pause_save_replay",
            Self::ResultsBackground => "results_background",
            Self::ResultsTitle => "results_title",
            Self::ResultsRank => "results_rank",
            Self::ResultsInfo => "results_info",
            Self::ResultsStats => "results_stats",
            Self::ResultsGraph => "results_graph",
            Self::ResultsButtons => "results_buttons",
            Self::ResultsHint => "results_hint",
            Self::ResultsCard => "results_card",
            Self::ResultsBeatmap => "results_beatmap",
            Self::ResultsAccuracy => "results_accuracy",
            Self::ResultsTiles => "results_tiles",
            Self::ResultsPp => "results_pp",
            Self::ResultsDetails => "results_details",
            Self::ResultsJudgements => "results_judgements",
            Self::ResultsTiming => "results_timing",
            Self::ResultsHitError => "results_hit_error",
            Self::ResultsHealth => "results_health",
            Self::ResultsMisses => "results_misses",
            Self::ResultsLocal => "results_local",
            Self::ResultsFooter => "results_footer",
            Self::Unknown(s) => s,
        }
    }

    /// The kind called `name` in the JSON file.
    pub fn named(name: &str) -> Self {
        Self::from_name(name)
    }

    fn from_name(name: &str) -> Self {
        match name {
            "score" => Self::Score,
            "accuracy" => Self::Accuracy,
            "combo" => Self::Combo,
            "health" => Self::Health,
            "hit_error_meter" => Self::HitErrorMeter,
            "skip_button" => Self::SkipButton,
            "song_progress" => Self::SongProgress,
            "unstable_rate" => Self::UnstableRate,
            "key_counter" => Self::KeyCounter,
            "pp_counter" => Self::PpCounter,
            "mod_display" => Self::ModDisplay,
            "pause_background" => Self::PauseBackground,
            "pause_title" => Self::PauseTitle,
            "pause_buttons" => Self::PauseButtons,
            "pause_info" => Self::PauseInfo,
            "pause_save_replay" => Self::PauseSaveReplay,
            "results_background" => Self::ResultsBackground,
            "results_title" => Self::ResultsTitle,
            "results_rank" => Self::ResultsRank,
            "results_info" => Self::ResultsInfo,
            "results_stats" => Self::ResultsStats,
            "results_graph" => Self::ResultsGraph,
            "results_buttons" => Self::ResultsButtons,
            "results_hint" => Self::ResultsHint,
            "results_card" => Self::ResultsCard,
            "results_beatmap" => Self::ResultsBeatmap,
            "results_accuracy" => Self::ResultsAccuracy,
            "results_tiles" => Self::ResultsTiles,
            "results_pp" => Self::ResultsPp,
            "results_details" => Self::ResultsDetails,
            "results_judgements" => Self::ResultsJudgements,
            "results_timing" => Self::ResultsTiming,
            "results_hit_error" => Self::ResultsHitError,
            "results_health" => Self::ResultsHealth,
            "results_misses" => Self::ResultsMisses,
            "results_local" => Self::ResultsLocal,
            "results_footer" => Self::ResultsFooter,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

impl Serialize for ComponentKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ComponentKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Ok(Self::from_name(&name))
    }
}

fn one_pair() -> [f32; 2] {
    [1.0, 1.0]
}
fn zero_pair() -> [f32; 2] {
    [0.0, 0.0]
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}
fn is_empty_map(m: &Map<String, Value>) -> bool {
    m.is_empty()
}

/// One placed component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutElement {
    pub component: ComponentKind,
    /// The point of the screen the offset is measured from.
    pub anchor: Anchor,
    /// The point of the element that sits at the anchor plus the offset.
    pub origin: Anchor,
    /// Offset in 640x480 screen units.
    pub position: [f32; 2],
    #[serde(default = "one_pair")]
    pub scale: [f32; 2],
    /// Degrees.
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "one")]
    pub alpha: f32,
    #[serde(default = "yes")]
    pub visible: bool,
    /// Perspective tilt; stored only, applied in M5.
    #[serde(default = "zero_pair")]
    pub perspective: [f32; 2],
    /// The name of this element's own sprite folder inside the layout's `sprites/` folder,
    /// looked up before the skin (ADR-0196).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<String>,
    /// Placed from a point of an earlier element instead of the screen's `anchor`
    /// (ADR-0112).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach: Option<Attach>,
    /// Component-specific settings.
    #[serde(default, skip_serializing_if = "is_empty_map")]
    pub properties: Map<String, Value>,
    /// Fields from a newer format that this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LayoutElement {
    /// An element with the anchor equal to the origin and every other field at its default.
    pub fn new(component: ComponentKind, anchor: Anchor, position: [f32; 2]) -> Self {
        Self {
            component,
            anchor,
            origin: anchor,
            position,
            scale: one_pair(),
            rotation: 0.0,
            alpha: 1.0,
            visible: true,
            perspective: zero_pair(),
            sprite: None,
            attach: None,
            properties: Map::new(),
            extra: Map::new(),
        }
    }
}

/// Where an element is placed from instead of the screen (ADR-0112): a point of the box of
/// the first element of kind `to` before it in the same section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attach {
    pub to: ComponentKind,
    pub point: Anchor,
}

/// A whole layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudLayout {
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub gameplay: Vec<LayoutElement>,
    #[serde(default)]
    pub pause: Vec<LayoutElement>,
    #[serde(default)]
    pub results: Vec<LayoutElement>,
    /// Top-level fields from a newer format that this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Why a layout could not be read.
#[derive(Debug)]
pub enum LayoutError {
    Json(serde_json::Error),
    /// No integer `version` field.
    MissingVersion,
    /// The file is newer than [`LAYOUT_VERSION`].
    UnsupportedVersion(u32),
    /// A sprite name that is not a plain file name.
    InvalidSprite(String),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "invalid layout JSON: {e}"),
            Self::MissingVersion => write!(f, "layout has no version"),
            Self::UnsupportedVersion(v) => {
                write!(
                    f,
                    "layout version {v} is newer than supported {LAYOUT_VERSION}"
                )
            }
            Self::InvalidSprite(s) => write!(f, "invalid sprite name `{s}`"),
        }
    }
}

impl std::error::Error for LayoutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for LayoutError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// Whether `name` is a plain file name that cannot leave the sprites folder.
fn is_plain_file_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    !name.is_empty()
        && name != "."
        && !name.contains("..")
        && !name.contains(['/', '\\', '\0'])
        && !drive
}

/// Brings a layout of an older `version` up to [`LAYOUT_VERSION`].
fn migrate(value: Value, version: u32) -> Value {
    // Future migrations go here, one step per version:
    //   if version < 2 { value = v1_to_v2(value); }
    // Version 1 is current, so there is nothing to do yet.
    let _ = version;
    value
}

/// The settings of lazer components renamed since a layout could have been written, brought
/// to their current names: `BigBlackBox`'s `box_alpha` is `opacity` since osu!lazer
/// 2026.1215.0 (ADR-0301). A setting already under its new name wins.
pub fn rename_old_settings(element: &mut LayoutElement) {
    let ComponentKind::Unknown(name) = &element.component else {
        return;
    };
    if name.rsplit('.').next() == Some("BigBlackBox")
        && let Some(alpha) = element.properties.remove("box_alpha")
    {
        element
            .properties
            .entry("opacity".to_owned())
            .or_insert(alpha);
    }
}

/// Parses and validates a layout.
pub fn from_json(text: &str) -> Result<HudLayout, LayoutError> {
    let value: Value = serde_json::from_str(text)?;
    let version = value
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(LayoutError::MissingVersion)?;
    let version = u32::try_from(version).unwrap_or(u32::MAX);
    if version > LAYOUT_VERSION {
        return Err(LayoutError::UnsupportedVersion(version));
    }
    let value = migrate(value, version);
    let mut layout: HudLayout = serde_json::from_value(value)?;
    for element in layout
        .gameplay
        .iter_mut()
        .chain(&mut layout.pause)
        .chain(&mut layout.results)
    {
        rename_old_settings(element);
    }
    let sections = [&layout.gameplay, &layout.pause, &layout.results];
    for element in sections.into_iter().flatten() {
        if let Some(sprite) = &element.sprite
            && !is_plain_file_name(sprite)
        {
            return Err(LayoutError::InvalidSprite(sprite.clone()));
        }
    }
    Ok(layout)
}

/// Pretty JSON with a trailing newline.
pub fn to_json(layout: &HudLayout) -> String {
    let mut text = serde_json::to_string_pretty(layout).expect("a layout always serialises");
    text.push('\n');
    text
}

/// A preset that ships inside the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Stable,
    /// The lazer layout saved in the chosen skin (ADR-0252). The app reads it;
    /// [`Builtin::layout`] is what a skin without one shows.
    Skin,
}

impl Builtin {
    pub const ALL: [Builtin; 2] = [Builtin::Stable, Builtin::Skin];

    /// The layout id, such as `builtin:stable`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Stable => "builtin:stable",
            Self::Skin => "builtin:skin",
        }
    }

    pub fn from_id(id: &str) -> Option<Builtin> {
        Self::ALL.into_iter().find(|b| b.id() == id)
    }

    /// The preset layout.
    pub fn layout(self) -> HudLayout {
        let mut layout = embedded(include_str!("../../assets/hud-layouts/stable.json"));
        if self == Self::Skin {
            layout.name = "skin".to_owned();
        }
        layout
    }
}

/// Where lazer's Argon skin puts its elements: the defaults a skin built on it leaves out of
/// its own layout file (ADR-0252). Not offered to the player.
pub fn argon_defaults() -> HudLayout {
    embedded(include_str!("../../assets/hud-layouts/lazer.json"))
}

fn embedded(text: &str) -> HudLayout {
    from_json(text).unwrap_or_else(|e| panic!("an embedded layout is broken: {e}"))
}

#[cfg(test)]
mod tests;
