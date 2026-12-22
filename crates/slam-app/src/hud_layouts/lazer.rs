//! A lazer skin's HUD layout (`MainHUDComponents.json`) as a layout (ADR-0198, ADR-0252).
//!
//! `slam_formats::lazer_hud` reads the file; this module maps lazer's components to the
//! layout's kinds and its 1024x768 pixels to screen units. Cold-path file work on the
//! loader's or the layouts thread.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use slam_formats::lazer_hud::{self, LazerAnchor, LazerDrawable, LazerHudLayout};
use slam_ui::hud_layout::{
    Anchor, Builtin, ComponentKind, HudLayout, LAYOUT_VERSION, LayoutElement, argon_defaults,
};

use super::package::PackageError;

/// Screen units per lazer HUD pixel: 640x480 units in lazer's 1024x768.
const UNITS_PER_PIXEL: f32 = 0.625;
/// The largest layout file read from a skin.
const MAX_FILE_BYTES: u64 = 4 << 20;
/// The file a skin exported by lazer names its base in.
const SKIN_INFO: &str = "skininfo.json";
/// The style property of a hit error meter and a song progress.
const STYLE: &str = slam_play::hud::METER_STYLE_PROPERTY;
// The properties keeping lazer's `Width` and `Height` as written.
pub use slam_play::hud_info::{LAZER_HEIGHT, LAZER_WIDTH};

/// The layout file of the skin in `skin_dir`, matched without regard to case.
pub fn find_file(skin_dir: &Path) -> Option<PathBuf> {
    let exact = skin_dir.join(lazer_hud::FILE_NAME);
    if exact.is_file() {
        return Some(exact);
    }
    fs::read_dir(skin_dir)
        .ok()?
        .flatten()
        .find(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(lazer_hud::FILE_NAME))
                && e.path().is_file()
        })
        .map(|e| e.path())
}

fn anchor(a: LazerAnchor) -> Anchor {
    match a {
        LazerAnchor::TopLeft => Anchor::TopLeft,
        LazerAnchor::TopCentre => Anchor::TopCentre,
        LazerAnchor::TopRight => Anchor::TopRight,
        LazerAnchor::CentreLeft => Anchor::CentreLeft,
        LazerAnchor::Centre => Anchor::Centre,
        LazerAnchor::CentreRight => Anchor::CentreRight,
        LazerAnchor::BottomLeft => Anchor::BottomLeft,
        LazerAnchor::BottomCentre => Anchor::BottomCentre,
        LazerAnchor::BottomRight => Anchor::BottomRight,
    }
}

/// The kind a lazer class maps to, the meter or progress style it sets, and the scale lazer
/// gives it by default (SLAM's scale 1 is the skin element's own size).
// Default scales from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyScoreCounter.cs,
// LegacyAccuracyCounter.cs, LegacyDefaultComboCounter.cs, LegacyPerformancePointsCounter.cs
// (constructors).
fn component(short_name: &str) -> Option<(ComponentKind, Option<&'static str>, f32)> {
    use ComponentKind as K;
    Some(match short_name {
        "LegacyScoreCounter" => (K::Score, None, 0.96),
        "DefaultScoreCounter" | "ArgonScoreCounter" => (K::Score, None, 1.0),
        "LegacyAccuracyCounter" => (K::Accuracy, None, 0.6 * 0.96),
        "DefaultAccuracyCounter" | "ArgonAccuracyCounter" => (K::Accuracy, None, 1.0),
        "LegacyDefaultComboCounter" => (K::Combo, None, 1.28),
        "DefaultComboCounter" | "ArgonComboCounter" => (K::Combo, None, 1.0),
        "LegacyHealthDisplay" | "DefaultHealthDisplay" | "ArgonHealthDisplay" => {
            (K::Health, None, 1.0)
        }
        "LegacySongProgress" => (K::SongProgress, None, 1.0),
        // Both are bars along the screen.
        "DefaultSongProgress" | "ArgonSongProgress" => (K::SongProgress, Some("argon"), 1.0),
        "LegacyBarHitErrorMeter" => (K::HitErrorMeter, Some("legacy"), 1.0),
        "BarHitErrorMeter" => (K::HitErrorMeter, Some("bar"), 1.0),
        "ColourHitErrorMeter" => (K::HitErrorMeter, Some("colour"), 1.0),
        "UnstableRateCounter" | "TrianglesUnstableRateCounter" | "ArgonUnstableRateCounter" => {
            (K::UnstableRate, None, 1.0)
        }
        "LegacyKeyCounterDisplay" | "DefaultKeyCounterDisplay" | "ArgonKeyCounterDisplay" => {
            (K::KeyCounter, None, 1.0)
        }
        "TrianglesPerformancePointsCounter" | "ArgonPerformancePointsCounter" => {
            (K::PpCounter, Some("text"), 1.0)
        }
        "LegacyPerformancePointsCounter" => (K::PpCounter, None, 0.96),
        "SkinnableModDisplay" => (K::ModDisplay, None, 1.0),
        _ => return None,
    })
}

/// The horizontal and vertical `Margin` of a lazer class, in its own pixels.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyScoreCounter.cs,
// LegacyAccuracyCounter.cs, LegacyDefaultComboCounter.cs (constructors).
fn margin(short_name: &str) -> [f32; 2] {
    match short_name {
        "LegacyScoreCounter" => [10.0, 0.0],
        "LegacyAccuracyCounter" => [17.0, 9.0],
        "LegacyDefaultComboCounter" => [10.0, 10.0],
        _ => [0.0, 0.0],
    }
}

/// How far a drawable's own box lies from where `Position` alone puts it, in lazer pixels:
/// osu-framework takes the origin of the box with its margin around, which scales and turns
/// with the drawable. The box's size does not matter, so the layout's offset can hold it.
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Drawable.cs (OriginPosition)
fn margin_offset(d: &LazerDrawable) -> [f32; 2] {
    let origin = anchor(d.origin).fraction();
    let margin = margin(d.short_name());
    let at = |axis: usize| (1.0 - 2.0 * origin[axis]) * margin[axis] * d.scale[axis];
    let (sin, cos) = d.rotation.to_radians().sin_cos();
    let (x, y) = (at(0), at(1));
    [x * cos - y * sin, x * sin + y * cos]
}

fn element(d: &LazerDrawable) -> LayoutElement {
    let (kind, style, base) = component(d.short_name()).unwrap_or_else(|| {
        // At every preparation of a play: not a warning.
        tracing::debug!(r#type = %d.type_name, "lazer HUD layout: component not drawn yet");
        (ComponentKind::Unknown(d.type_name.clone()), None, 1.0)
    });
    let offset = margin_offset(d);
    let mut e = LayoutElement::new(
        kind,
        anchor(d.anchor),
        [0, 1].map(|axis| (d.position[axis] + offset[axis]) * UNITS_PER_PIXEL),
    );
    e.origin = anchor(d.origin);
    e.scale = d.scale.map(|s| s / base);
    e.rotation = d.rotation;
    e.properties = d.settings.clone();
    // Kept as lazer wrote them: pixels, or a fraction of the parent for a component of
    // relative size (`use_relative_size`), which only the component can tell (ADR-0198).
    for (key, size) in [(LAZER_WIDTH, d.width), (LAZER_HEIGHT, d.height)] {
        if let Some(size) = size
            && let Some(n) = serde_json::Number::from_f64(f64::from(size))
        {
            e.properties.insert(key.to_owned(), Value::Number(n));
        }
    }
    if let Some(style) = style {
        e.properties.insert(STYLE.to_owned(), style.into());
    }
    e
}

/// The lazer skin a skin is built on: whose defaults fill the sections its layout file
/// leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkinBase {
    #[default]
    Legacy,
    Argon,
    Triangles,
}

impl SkinBase {
    /// The base named by `InstantiationInfo` in the text of a `skininfo.json`; legacy for
    /// anything else, as lazer imports a skin without one.
    // From osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/SkinInfo.cs (CreateInstance),
    // SkinImporter.cs.
    fn from_skin_info(text: &str) -> SkinBase {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let info: Option<Value> = serde_json::from_str(text).ok();
        let class = info
            .as_ref()
            .and_then(|v| v.get("InstantiationInfo")?.as_str())
            .and_then(|name| name.split(',').next()?.trim().rsplit('.').next());
        match class {
            Some("ArgonSkin" | "ArgonProSkin") => SkinBase::Argon,
            Some("TrianglesSkin") => SkinBase::Triangles,
            _ => SkinBase::Legacy,
        }
    }

    /// The base of the skin in `skin_dir`.
    fn of(skin_dir: &Path) -> SkinBase {
        read_text(&skin_dir.join(SKIN_INFO))
            .map(|text| SkinBase::from_skin_info(&text))
            .unwrap_or_default()
    }

    /// The default elements of the `global` and the `osu` section. Triangles has no preset
    /// of its own: Argon's stands in, with the combo in the `global` section.
    // From osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/{LegacySkin,ArgonSkin,TrianglesSkin}.cs
    // (GetDrawableComponent), osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs.
    fn defaults(self) -> (Vec<LayoutElement>, Vec<LayoutElement>) {
        use ComponentKind as K;
        let layout = match self {
            SkinBase::Legacy => Builtin::Stable.layout(),
            SkinBase::Argon | SkinBase::Triangles => argon_defaults(),
        };
        layout
            .gameplay
            .into_iter()
            .filter(|e| e.component != K::SkipButton)
            .partition(|e| match e.component {
                K::Score | K::Accuracy | K::SongProgress | K::Health => true,
                K::Combo => self == SkinBase::Triangles,
                _ => false,
            })
    }
}

/// The layout named `name` that places the elements of `lazer`, in lazer's order: the
/// `global` section, then the `osu` one. A section the file leaves out has the defaults of
/// `base`.
pub fn convert(lazer: &LazerHudLayout, base: SkinBase, name: &str) -> HudLayout {
    let (global, osu) = base.defaults();
    let mut gameplay = if lazer.has_global { Vec::new() } else { global };
    gameplay.extend(lazer.drawables.iter().map(element));
    if !lazer.has_osu {
        gameplay.extend(osu);
    }
    // The skip button is not part of lazer's layout (ADR-0198).
    if !gameplay
        .iter()
        .any(|e| e.component == ComponentKind::SkipButton)
        && let Some(skip) = argon_defaults()
            .gameplay
            .into_iter()
            .find(|e| e.component == ComponentKind::SkipButton)
    {
        gameplay.push(skip);
    }
    HudLayout {
        version: LAYOUT_VERSION,
        name: name.to_owned(),
        gameplay,
        pause: Vec::new(),
        results: Vec::new(),
        extra: Default::default(),
    }
}

/// The text of the file at `path`, at most [`MAX_FILE_BYTES`].
fn read_text(path: &Path) -> Result<String, PackageError> {
    let io = |source| PackageError::Io {
        path: path.to_path_buf(),
        source,
    };
    let file = fs::File::open(path).map_err(io)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(PackageError::TooLarge);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads the layout file at `path`.
fn read(path: &Path) -> Result<LazerHudLayout, PackageError> {
    let layout =
        lazer_hud::parse(&read_text(path)?).map_err(|e| PackageError::Lazer(e.to_string()))?;
    for warning in &layout.warnings {
        tracing::warn!(path = %path.display(), "lazer HUD layout: {warning}");
    }
    Ok(layout)
}

/// The lazer layout of the skin in `skin_dir`; `None` when it has none or it does not read
/// (logged).
pub fn of_skin(skin_dir: &Path) -> Option<HudLayout> {
    let path = find_file(skin_dir)?;
    match read(&path) {
        Ok(lazer) => Some(convert(
            &lazer,
            SkinBase::of(skin_dir),
            &Builtin::Skin.layout().name,
        )),
        Err(e) => {
            tracing::warn!(path = %path.display(), "the skin's lazer HUD layout: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests;
