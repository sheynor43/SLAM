//! osu!lazer skin layout parsing: the HUD (`MainHUDComponents.json`) and the results screen
//! (`Results.json`, ADR-0301).
//!
//! After the layout reading of lazer's `Skin` (`parseLayoutInfo`): the file is a JSON array
//! of drawable objects (version 0) or an object with a `Version` and a `DrawableInfo` map from
//! ruleset short name (and `global`) to such an array (version 1). Of the HUD only the
//! `global` and `osu` sections are kept (osu!standard only): the sections of other rulesets
//! are dropped. The results screen asks for its components without a ruleset, so only its
//! `global` section is read ([`LazerTarget`]).
//!
//! Type names are normalised the way lazer does before instantiating anything: the assembly
//! part is cut off and a few classes that moved between namespaces are renamed, so a skin
//! written for one lazer release decodes to the types of another. Anything that is not a
//! drawable object is skipped with a [`LazerHudWarning`]; a malformed file is only an error
//! when the JSON itself does not parse or the top level is neither shape.
//!
//! ```
//! use slam_formats::lazer_hud;
//!
//! let text = r#"{"Version": 1, "DrawableInfo": {"osu": [
//!     {"Type": "osu.Game.Skinning.LegacyScoreCounter, osu.Game"}
//! ]}}"#;
//! let layout = lazer_hud::parse(text)?;
//! assert_eq!(layout.version, 1);
//! assert_eq!(layout.drawables[0].short_name(), "LegacyScoreCounter");
//! # Ok::<_, lazer_hud::LazerHudError>(())
//! ```

use std::fmt;

use serde_json::{Map, Value};

/// Name of the HUD layout file inside a skin.
pub const FILE_NAME: &str = "MainHUDComponents.json";
/// Name of the results screen layout file inside a skin (ADR-0301).
pub const RESULTS_FILE_NAME: &str = "Results.json";
/// Layout version this parser reads; newer files are read as this version.
pub const LATEST_VERSION: u32 = 1;

/// Type renames applied to the text before parsing, in order.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Skin.cs (parseLayoutInfo)
const TYPE_RENAMES: &[(&str, &str)] = &[
    (
        "osu.Game.Screens.Play.SongProgress",
        "osu.Game.Screens.Play.HUD.DefaultSongProgress",
    ),
    (
        "osu.Game.Screens.Play.HUD.LegacyComboCounter",
        "osu.Game.Skinning.LegacyComboCounter",
    ),
    (
        "osu.Game.Skinning.LegacyComboCounter",
        "osu.Game.Skinning.LegacyDefaultComboCounter",
    ),
    (
        "osu.Game.Screens.Play.HUD.PerformancePointsCounter",
        "osu.Game.Skinning.Triangles.TrianglesPerformancePointsCounter",
    ),
    (
        "osu.Game.Screens.Play.HUD.UnstableRateCounter",
        "osu.Game.Skinning.Triangles.TrianglesUnstableRateCounter",
    ),
];

/// The nine anchor points of osu-framework's `Anchor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LazerAnchor {
    /// Top-left corner.
    TopLeft,
    /// Top edge, centre.
    TopCentre,
    /// Top-right corner.
    TopRight,
    /// Left edge, middle.
    CentreLeft,
    /// Centre of the drawable.
    Centre,
    /// Right edge, middle.
    CentreRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom edge, centre.
    BottomCentre,
    /// Bottom-right corner.
    BottomRight,
}

impl LazerAnchor {
    /// From osu-framework's flag value; None for anything else (Custom, combinations).
    pub fn from_flags(value: u64) -> Option<Self> {
        Some(match value {
            9 => Self::TopLeft,
            17 => Self::TopCentre,
            33 => Self::TopRight,
            10 => Self::CentreLeft,
            18 => Self::Centre,
            34 => Self::CentreRight,
            12 => Self::BottomLeft,
            20 => Self::BottomCentre,
            36 => Self::BottomRight,
            _ => return None,
        })
    }

    /// osu-framework's flag value.
    pub fn flags(self) -> u64 {
        match self {
            Self::TopLeft => 9,
            Self::TopCentre => 17,
            Self::TopRight => 33,
            Self::CentreLeft => 10,
            Self::Centre => 18,
            Self::CentreRight => 34,
            Self::BottomLeft => 12,
            Self::BottomCentre => 20,
            Self::BottomRight => 36,
        }
    }

    /// From the C# enum name.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "TopLeft" => Self::TopLeft,
            "TopCentre" => Self::TopCentre,
            "TopRight" => Self::TopRight,
            "CentreLeft" => Self::CentreLeft,
            "Centre" => Self::Centre,
            "CentreRight" => Self::CentreRight,
            "BottomLeft" => Self::BottomLeft,
            "BottomCentre" => Self::BottomCentre,
            "BottomRight" => Self::BottomRight,
            _ => return None,
        })
    }
}

/// The sections of a layout file that are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LazerSection {
    /// Every ruleset's.
    Global,
    /// osu!standard's.
    Osu,
}

impl LazerSection {
    /// The key in the file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Osu => "osu",
        }
    }
}

/// Which of lazer's skinnable screens a layout file is for (`GlobalSkinnableContainers`).
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Skinning/GlobalSkinnableContainers.cs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LazerTarget {
    /// The HUD during play (`MainHUDComponents`): the `global` and `osu` sections.
    #[default]
    MainHud,
    /// The results screen (`Results`): only the `global` section, as
    /// `SoloResultsScreenV2` looks its components up without a ruleset.
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Screens/RankingV2/SoloResultsScreenV2.cs (SkinnableResultsContainer)
    Results,
}

impl LazerTarget {
    /// The name of its file in a skin.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::MainHud => FILE_NAME,
            Self::Results => RESULTS_FILE_NAME,
        }
    }

    /// The sections of its file that are read and written, in drawing order.
    pub fn sections(self) -> &'static [LazerSection] {
        match self {
            Self::MainHud => &[LazerSection::Global, LazerSection::Osu],
            Self::Results => &[LazerSection::Global],
        }
    }

    /// Whether lazer moves the combo counters of a version 0 file out of `global` (only the
    /// HUD's migration does).
    // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Skinning/Skin.cs (applyMigration)
    fn moves_combos(self) -> bool {
        self == Self::MainHud
    }
}

/// One entry of a layout section: a positioned component.
#[derive(Debug, Clone, PartialEq)]
pub struct LazerDrawable {
    /// The section it is in.
    pub section: LazerSection,
    /// Its index in the section's array, to find its entry again when writing.
    pub index: Option<usize>,
    /// Full .NET type name without the assembly part (text before the first ','), trimmed,
    /// after the renames of [`TYPE_RENAMES`].
    pub type_name: String,
    /// Position in skin coordinates; `[0, 0]` if missing.
    pub position: [f32; 2],
    /// Rotation in degrees; 0 if missing.
    pub rotation: f32,
    /// Scale on each axis; `[1, 1]` if missing.
    pub scale: [f32; 2],
    /// Requested width in skin coordinates; `None` for `null` or a missing key (automatic).
    pub width: Option<f32>,
    /// Requested height in skin coordinates; `None` for `null` or a missing key (automatic).
    pub height: Option<f32>,
    /// Anchor the position is measured from; [`LazerAnchor::TopLeft`] if missing or invalid.
    pub anchor: LazerAnchor,
    /// Point of the drawable placed at the anchor; [`LazerAnchor::TopLeft`] if missing or
    /// invalid.
    pub origin: LazerAnchor,
    /// Whether the anchor was set by hand in lazer's editor rather than picked by proximity.
    pub uses_fixed_anchor: bool,
    /// Free-form per-component settings; empty if missing or not an object.
    pub settings: Map<String, Value>,
}

impl LazerDrawable {
    /// The class name without the namespace: text after the last '.' of `type_name`.
    pub fn short_name(&self) -> &str {
        match self.type_name.rfind('.') {
            Some(dot) => &self.type_name[dot + 1..],
            None => &self.type_name,
        }
    }
}

/// Something odd in the file that does not stop parsing.
#[derive(Debug, Clone, PartialEq)]
pub enum LazerHudWarning {
    /// The file's version is newer than [`LATEST_VERSION`]; read as the latest.
    NewerVersion(u32),
    /// An element of a section that is not a usable drawable (not an object, or no string
    /// `Type`): skipped. `section` is "global"/"osu", `index` the array index.
    BadElement {
        /// The section name.
        section: String,
        /// The index in the section's array.
        index: usize,
    },
    /// Anchor or origin value not one of the nine points; [`LazerAnchor::TopLeft`] used.
    InvalidAnchor {
        /// The drawable's type name.
        type_name: String,
        /// The value as written in the file.
        value: String,
    },
    /// A drawable with nested `Children`: the children are skipped.
    SkippedChildren {
        /// The drawable's type name.
        type_name: String,
        /// How many children were skipped.
        count: usize,
    },
}

impl fmt::Display for LazerHudWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewerVersion(version) => write!(
                f,
                "layout version {version} is newer than {LATEST_VERSION}, read as the latest"
            ),
            Self::BadElement { section, index } => write!(
                f,
                "skipped element {index} of section \"{section}\": not a drawable object"
            ),
            Self::InvalidAnchor { type_name, value } => write!(
                f,
                "\"{type_name}\": unknown anchor or origin \"{value}\", using TopLeft"
            ),
            Self::SkippedChildren { type_name, count } => {
                write!(f, "\"{type_name}\": {count} nested children skipped")
            }
        }
    }
}

/// A parsed layout file (`MainHUDComponents.json` or `Results.json`).
#[derive(Debug, Clone, PartialEq)]
pub struct LazerHudLayout {
    /// The version the file was written with (0 for the bare array or a missing `Version`).
    pub version: u32,
    /// The drawables of the `global` section followed by the `osu` section (osu!standard), in
    /// file order. Other rulesets' sections are ignored. Unlike lazer's migration of version 0,
    /// combo counters stay where the file puts them: only the order of drawing differs.
    pub drawables: Vec<LazerDrawable>,
    /// Whether the file sets the `global` section. Lazer fills a section the file leaves out
    /// with the skin's defaults; an empty one stays empty.
    pub has_global: bool,
    /// Whether the file sets the `osu` section. True for a version 0 file with a `global`
    /// one: lazer's migration makes the rulesets' sections from it.
    pub has_osu: bool,
    /// Everything that was skipped or repaired, in file order.
    pub warnings: Vec<LazerHudWarning>,
}

/// Why a `MainHUDComponents.json` could not be read.
#[derive(Debug, thiserror::Error)]
pub enum LazerHudError {
    /// The text is not valid JSON.
    #[error("invalid lazer HUD JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Neither an array nor an object with a `DrawableInfo` object.
    #[error("not a lazer HUD layout")]
    NotALayout,
}

/// Parses the text of a `MainHUDComponents.json`.
pub fn parse(text: &str) -> Result<LazerHudLayout, LazerHudError> {
    parse_target(text, LazerTarget::MainHud)
}

/// Parses the text of a layout file for `target`: for [`LazerTarget::Results`] only the
/// `global` section, and `has_osu` stays false.
pub fn parse_target(text: &str, target: LazerTarget) -> Result<LazerHudLayout, LazerHudError> {
    // A BOM may precede the JSON, as written by some editors.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let renamed;
    let text = if text.contains("osu.Game") {
        // Cold path: a copy of the whole text is cheaper than a second parser.
        renamed = apply_type_renames(text);
        renamed.as_str()
    } else {
        text
    };

    let root: Value = serde_json::from_str(text)?;
    let (version, root) = split_root(&root)?;
    let mut layout = LazerHudLayout {
        version,
        drawables: Vec::new(),
        has_global: false,
        has_osu: false,
        warnings: Vec::new(),
    };
    if version > LATEST_VERSION {
        layout.warnings.push(LazerHudWarning::NewerVersion(version));
    }

    for &kind in target.sections() {
        let section = kind.key();
        let elements: &[Value] = match root {
            // A version 0 array is the global section; there is no other.
            Root::Bare(elements) => {
                if section == "global" {
                    elements
                } else {
                    continue;
                }
            }
            Root::Sections(info) => match info.get(section) {
                Some(Value::Array(elements)) => elements,
                _ => continue,
            },
        };
        if section == "global" {
            layout.has_global = true;
            layout.has_osu = version == 0 && target.moves_combos();
        } else {
            layout.has_osu = true;
        }
        for (index, element) in elements.iter().enumerate() {
            match parse_drawable(element, &mut layout.warnings) {
                Some(drawable) => layout.drawables.push(LazerDrawable {
                    section: kind,
                    index: Some(index),
                    ..drawable
                }),
                None => layout.warnings.push(LazerHudWarning::BadElement {
                    section: section.to_owned(),
                    index,
                }),
            }
        }
    }
    Ok(layout)
}

/// The two shapes of the top level.
enum Root<'a> {
    /// Version 0: a bare array of drawables, all of them global.
    Bare(&'a [Value]),
    /// Version 1: a `DrawableInfo` object of sections.
    Sections(&'a Map<String, Value>),
}

/// Splits the top level into the file version and the sections.
fn split_root(root: &Value) -> Result<(u32, Root<'_>), LazerHudError> {
    match root {
        Value::Array(elements) => Ok((0, Root::Bare(elements))),
        Value::Object(object) => {
            let Some(info) = object.get("DrawableInfo").and_then(Value::as_object) else {
                return Err(LazerHudError::NotALayout);
            };
            // A missing `Version` means version 0.
            let version = object
                .get("Version")
                .and_then(Value::as_u64)
                .map_or(0, |version| u32::try_from(version).unwrap_or(u32::MAX));
            Ok((version, Root::Sections(info)))
        }
        _ => Err(LazerHudError::NotALayout),
    }
}

/// The text of a layout file with `drawables` in its `global` and `osu` sections, in the
/// order given. With the `original` text, what is not a drawable's own stays as it was: the
/// other rulesets' sections, unknown fields, and for a drawable of the same class with an
/// `index` its nested children and the way its type is written.
///
/// # Errors
/// When `original` is not a layout file.
// The shape is osu!lazer's 2026.1005.0-lazer: osu.Game/Skinning/{SkinLayoutInfo,SerialisedDrawableInfo}.cs
pub fn write(original: Option<&str>, drawables: &[LazerDrawable]) -> Result<String, LazerHudError> {
    write_target(original, drawables, LazerTarget::MainHud)
}

/// [`write`] for the file of `target`: of a results layout only the `global` section is
/// written, and nothing is moved between sections.
pub fn write_target(
    original: Option<&str>,
    drawables: &[LazerDrawable],
    target: LazerTarget,
) -> Result<String, LazerHudError> {
    let root: Value = match original {
        Some(text) => serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))?,
        None => Value::Object(Map::new()),
    };
    let mut old_version = LATEST_VERSION;
    let old_sections = match (original, &root) {
        (None, _) => Map::new(),
        (Some(_), root) => match split_root(root).map(|(version, root)| {
            old_version = version;
            root
        })? {
            Root::Bare(elements) => {
                Map::from_iter([("global".to_owned(), Value::Array(elements.to_vec()))])
            }
            Root::Sections(info) => info.clone(),
        },
    };
    let mut sections = old_sections.clone();
    // Lazer moves the combo counters out of the `global` section as it reads version 0, and
    // not again once the file says 1.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Skin.cs (applyMigration)
    let moved = target.moves_combos() && old_version == 0 && old_sections.contains_key("global");
    let moves = |d: &LazerDrawable| moved && is_combo(d.short_name());
    if moved {
        let combos: Vec<Value> = old_sections
            .get("global")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|entry| {
                entry
                    .get("Type")
                    .and_then(Value::as_str)
                    .is_some_and(|name| {
                        let name = apply_type_renames(name.split(',').next().unwrap_or(name));
                        is_combo(name.trim().rsplit('.').next().unwrap_or_default())
                    })
            })
            .cloned()
            .collect();
        for ruleset in ["taiko", "fruits", "mania"] {
            let own = sections
                .entry(ruleset)
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(own) = own {
                own.extend(combos.iter().cloned());
            }
        }
    }
    for &kind in target.sections() {
        let entries = drawables
            .iter()
            .filter(|d| match moves(d) {
                true => kind == LazerSection::Osu,
                false => d.section == kind,
            })
            .map(|d| {
                let old = old_sections.get(d.section.key()).and_then(Value::as_array);
                let same = d
                    .index
                    .and_then(|index| old?.get(index))
                    .filter(|entry| is_of_class(entry, &d.type_name));
                write_drawable(d, same)
            })
            .collect();
        sections.insert(kind.key().to_owned(), Value::Array(entries));
    }
    let mut root = match root {
        Value::Object(object) => object,
        _ => Map::new(),
    };
    // A newer lazer's file stays one: it would move its entries again.
    root.insert("Version".to_owned(), old_version.max(LATEST_VERSION).into());
    root.insert("DrawableInfo".to_owned(), Value::Object(sections));
    Ok(serde_json::to_string_pretty(&Value::Object(root))?)
}

/// The section and the index in it that [`write`] gives each of `drawables`.
pub fn written_places(
    original: Option<&str>,
    drawables: &[LazerDrawable],
) -> Result<Vec<(LazerSection, usize)>, LazerHudError> {
    written_places_target(original, drawables, LazerTarget::MainHud)
}

/// [`written_places`] for the file of `target`.
pub fn written_places_target(
    original: Option<&str>,
    drawables: &[LazerDrawable],
    target: LazerTarget,
) -> Result<Vec<(LazerSection, usize)>, LazerHudError> {
    let old = original
        .map(|text| parse_target(text, target))
        .transpose()?;
    let moved = target.moves_combos() && old.is_some_and(|old| old.version == 0 && old.has_global);
    let mut next = [0; 2];
    Ok(drawables
        .iter()
        .map(|d| {
            let section = match moved && is_combo(d.short_name()) {
                true => LazerSection::Osu,
                false => d.section,
            };
            let at = &mut next[usize::from(section == LazerSection::Osu)];
            *at += 1;
            (section, *at - 1)
        })
        .collect())
}

fn is_combo(short_name: &str) -> bool {
    matches!(
        short_name,
        "LegacyDefaultComboCounter" | "DefaultComboCounter" | "ArgonComboCounter"
    )
}

/// Whether the entry of a file is a drawable of the class `type_name`, its old name counting.
fn is_of_class(entry: &Value, type_name: &str) -> bool {
    entry
        .get("Type")
        .and_then(Value::as_str)
        .is_some_and(|name| {
            let name = name.split(',').next().unwrap_or(name).trim();
            apply_type_renames(name) == type_name
        })
}

fn write_drawable(d: &LazerDrawable, old: Option<&Value>) -> Value {
    let mut entry = old.and_then(Value::as_object).cloned().unwrap_or_default();
    let number = |v: f32| {
        // An f32 as lazer prints it: the shortest digits that read back the same.
        v.to_string()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::from(0.0), Value::Number)
    };
    let pair = |[x, y]: [f32; 2]| {
        Value::Object(Map::from_iter([
            ("x".to_owned(), number(x)),
            ("y".to_owned(), number(y)),
        ]))
    };
    if old.is_none() {
        let assembly = if d.type_name.starts_with("osu.Game.Rulesets.Osu.") {
            "osu.Game.Rulesets.Osu"
        } else {
            "osu.Game"
        };
        entry.insert(
            "Type".to_owned(),
            format!("{}, {assembly}", d.type_name).into(),
        );
        entry.insert("Children".to_owned(), Value::Array(Vec::new()));
    }
    let size = |side: Option<f32>| side.map_or(Value::Null, number);
    for (key, value) in [
        ("Position", pair(d.position)),
        ("Rotation", number(d.rotation)),
        ("Scale", pair(d.scale)),
        ("Width", size(d.width)),
        ("Height", size(d.height)),
        ("Anchor", d.anchor.flags().into()),
        ("Origin", d.origin.flags().into()),
        ("UsesFixedAnchor", d.uses_fixed_anchor.into()),
        ("Settings", Value::Object(d.settings.clone())),
    ] {
        entry.insert(key.to_owned(), value);
    }
    Value::Object(entry)
}

fn apply_type_renames(text: &str) -> String {
    let mut text = text.to_owned();
    for &(from, to) in TYPE_RENAMES {
        if text.contains(from) {
            text = text.replace(from, to);
        }
    }
    text
}

fn parse_drawable(value: &Value, warnings: &mut Vec<LazerHudWarning>) -> Option<LazerDrawable> {
    let object = value.as_object()?;
    let type_name = object.get("Type")?.as_str()?.trim();
    let type_name = match type_name.split_once(',') {
        Some((before, _)) => before.trim(),
        None => type_name,
    }
    .to_owned();

    let anchor = read_anchor(object, "Anchor", &type_name, warnings);
    let origin = read_anchor(object, "Origin", &type_name, warnings);

    if let Some(children) = object.get("Children").and_then(Value::as_array)
        && !children.is_empty()
    {
        warnings.push(LazerHudWarning::SkippedChildren {
            type_name: type_name.clone(),
            count: children.len(),
        });
    }

    Some(LazerDrawable {
        section: LazerSection::Global,
        index: None,
        position: vec2(object.get("Position"), 0.0),
        rotation: object.get("Rotation").and_then(as_f32).unwrap_or(0.0),
        scale: vec2(object.get("Scale"), 1.0),
        width: object.get("Width").and_then(as_f32),
        height: object.get("Height").and_then(as_f32),
        anchor,
        origin,
        uses_fixed_anchor: object
            .get("UsesFixedAnchor")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        settings: object
            .get("Settings")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        type_name,
    })
}

fn as_f32(value: &Value) -> Option<f32> {
    // JSON has one number type; an integer is a float with a zero fraction.
    match value {
        // Out of f32's range is as good as missing: an infinity would not survive JSON.
        Value::Number(number) => number
            .as_f64()
            .map(|value| value as f32)
            .filter(|value| value.is_finite()),
        _ => None,
    }
}

/// Reads `{"x": .., "y": ..}`; a missing axis takes `default`.
fn vec2(value: Option<&Value>, default: f32) -> [f32; 2] {
    let Some(object) = value.and_then(Value::as_object) else {
        return [default; 2];
    };
    [
        object.get("x").and_then(as_f32).unwrap_or(default),
        object.get("y").and_then(as_f32).unwrap_or(default),
    ]
}

fn read_anchor(
    object: &Map<String, Value>,
    key: &str,
    type_name: &str,
    warnings: &mut Vec<LazerHudWarning>,
) -> LazerAnchor {
    let Some(value) = object.get(key) else {
        return LazerAnchor::TopLeft;
    };
    let parsed = match value {
        // The C# enum name, as a hand-written file may spell it.
        Value::String(name) => LazerAnchor::from_name(name),
        _ => value.as_u64().and_then(LazerAnchor::from_flags),
    };
    parsed.unwrap_or_else(|| {
        warnings.push(LazerHudWarning::InvalidAnchor {
            type_name: type_name.to_owned(),
            value: match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            },
        });
        LazerAnchor::TopLeft
    })
}

#[cfg(test)]
mod results_tests;
#[cfg(test)]
mod tests;
