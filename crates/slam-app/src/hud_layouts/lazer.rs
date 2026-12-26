//! A lazer skin's HUD layout (`MainHUDComponents.json`) as a layout (ADR-0198, ADR-0252).
//!
//! `slam_formats::lazer_hud` reads the file; this module maps lazer's components to the
//! layout's kinds and its 1024x768 pixels to screen units. Cold-path file work on the
//! loader's or the layouts thread.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use slam_formats::lazer_hud::{self, LazerAnchor, LazerDrawable, LazerHudLayout, LazerSection};
use slam_ui::hud_layout::{
    self, Anchor, Builtin, ComponentKind, HudLayout, LAYOUT_VERSION, LayoutElement, argon_defaults,
};

use slam_ui::hud_editor::document::FIXED_ANCHOR;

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
    find_named(skin_dir, lazer_hud::FILE_NAME)
}

/// The file `name` of the skin in `skin_dir`, matched without regard to case.
fn find_named(skin_dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = skin_dir.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    fs::read_dir(skin_dir)
        .ok()?
        .flatten()
        .find(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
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
        "DefaultScoreCounter" => (K::Score, Some("triangles"), 1.0),
        "ArgonScoreCounter" => (K::Score, Some("argon"), 1.0),
        "LegacyAccuracyCounter" => (K::Accuracy, None, 0.6 * 0.96),
        "DefaultAccuracyCounter" => (K::Accuracy, Some("triangles"), 1.0),
        "ArgonAccuracyCounter" => (K::Accuracy, Some("argon"), 1.0),
        "LegacyDefaultComboCounter" => (K::Combo, None, 1.28),
        "DefaultComboCounter" => (K::Combo, Some("triangles"), 1.0),
        "ArgonComboCounter" => (K::Combo, Some("argon"), 1.0),
        "LegacyHealthDisplay" => (K::Health, None, 1.0),
        "DefaultHealthDisplay" => (K::Health, Some("triangles"), 1.0),
        "ArgonHealthDisplay" => (K::Health, Some("argon"), 1.0),
        "LegacySongProgress" => (K::SongProgress, None, 1.0),
        // Both are bars along the screen.
        "DefaultSongProgress" => (K::SongProgress, Some("triangles"), 1.0),
        "ArgonSongProgress" => (K::SongProgress, Some("argon"), 1.0),
        "LegacyBarHitErrorMeter" => (K::HitErrorMeter, Some("legacy"), 1.0),
        "BarHitErrorMeter" => (K::HitErrorMeter, Some("bar"), 1.0),
        "ColourHitErrorMeter" => (K::HitErrorMeter, Some("colour"), 1.0),
        "UnstableRateCounter" | "TrianglesUnstableRateCounter" => (K::UnstableRate, None, 1.0),
        "ArgonUnstableRateCounter" => (K::UnstableRate, Some("argon"), 1.0),
        "LegacyKeyCounterDisplay" => (K::KeyCounter, None, 1.0),
        "DefaultKeyCounterDisplay" => (K::KeyCounter, Some("triangles"), 1.0),
        "ArgonKeyCounterDisplay" => (K::KeyCounter, Some("argon"), 1.0),
        "TrianglesPerformancePointsCounter" => (K::PpCounter, Some("text"), 1.0),
        "ArgonPerformancePointsCounter" => (K::PpCounter, Some("argon"), 1.0),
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

/// The lazer class that draws `e`'s kind and style, for an element that did not come from a
/// lazer file, and the section it goes in.
// The sections are those of osu!lazer's 2026.1005.0-lazer osu.Game/Skinning/LegacySkin.cs
// (GetDrawableComponent) and osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs.
fn class_of(e: &LayoutElement) -> Option<(&str, LazerSection)> {
    use ComponentKind as K;
    use LazerSection::{Global, Osu};
    let style = e.properties.get(STYLE).and_then(Value::as_str);
    Some(match (&e.component, style) {
        (K::Score, Some("argon")) => ("osu.Game.Screens.Play.HUD.ArgonScoreCounter", Global),
        (K::Score, Some("triangles")) => ("osu.Game.Screens.Play.HUD.DefaultScoreCounter", Global),
        (K::Accuracy, Some("argon")) => ("osu.Game.Screens.Play.HUD.ArgonAccuracyCounter", Global),
        (K::Accuracy, Some("triangles")) => {
            ("osu.Game.Screens.Play.HUD.DefaultAccuracyCounter", Global)
        }
        (K::Combo, Some("argon")) => ("osu.Game.Screens.Play.HUD.ArgonComboCounter", Osu),
        (K::Combo, Some("triangles")) => ("osu.Game.Screens.Play.HUD.DefaultComboCounter", Global),
        (K::Health, Some("argon")) => ("osu.Game.Screens.Play.HUD.ArgonHealthDisplay", Global),
        (K::Health, Some("triangles")) => {
            ("osu.Game.Screens.Play.HUD.DefaultHealthDisplay", Global)
        }
        (K::SongProgress, Some("triangles")) => {
            ("osu.Game.Screens.Play.HUD.DefaultSongProgress", Global)
        }
        (K::KeyCounter, Some("argon")) => ("osu.Game.Screens.Play.ArgonKeyCounterDisplay", Global),
        (K::KeyCounter, Some("triangles")) => {
            ("osu.Game.Screens.Play.HUD.DefaultKeyCounterDisplay", Global)
        }
        (K::PpCounter, Some("argon")) => (
            "osu.Game.Screens.Play.HUD.ArgonPerformancePointsCounter",
            Global,
        ),
        (K::UnstableRate, Some("argon")) => {
            ("osu.Game.Screens.Play.HUD.ArgonUnstableRateCounter", Osu)
        }
        (K::Score, _) => ("osu.Game.Skinning.LegacyScoreCounter", Global),
        (K::Accuracy, _) => ("osu.Game.Skinning.LegacyAccuracyCounter", Global),
        (K::Combo, _) => ("osu.Game.Skinning.LegacyDefaultComboCounter", Osu),
        (K::Health, _) => ("osu.Game.Skinning.LegacyHealthDisplay", Global),
        (K::SongProgress, Some("argon")) => ("osu.Game.Screens.Play.HUD.ArgonSongProgress", Global),
        (K::SongProgress, _) => ("osu.Game.Skinning.LegacySongProgress", Global),
        (K::HitErrorMeter, Some("bar")) => (
            "osu.Game.Screens.Play.HUD.HitErrorMeters.BarHitErrorMeter",
            Osu,
        ),
        (K::HitErrorMeter, Some("colour")) => (
            "osu.Game.Screens.Play.HUD.HitErrorMeters.ColourHitErrorMeter",
            Osu,
        ),
        (K::HitErrorMeter, _) => (
            "osu.Game.Screens.Play.HUD.HitErrorMeters.LegacyBarHitErrorMeter",
            Osu,
        ),
        (K::UnstableRate, _) => (
            "osu.Game.Skinning.Triangles.TrianglesUnstableRateCounter",
            Osu,
        ),
        (K::KeyCounter, _) => ("osu.Game.Skinning.LegacyKeyCounterDisplay", Osu),
        (K::PpCounter, Some("text")) => (
            "osu.Game.Skinning.Triangles.TrianglesPerformancePointsCounter",
            Global,
        ),
        (K::PpCounter, _) => ("osu.Game.Skinning.LegacyPerformancePointsCounter", Global),
        (K::ModDisplay, _) => ("osu.Game.Screens.Play.HUD.SkinnableModDisplay", Global),
        (K::Unknown(name), _) if name.starts_with("osu.Game.Rulesets.") => (name, Osu),
        (K::Unknown(name), _) if name.starts_with("osu.Game") => (name, Global),
        _ => return None,
    })
}

/// The field of an element that says where in a lazer file it came from; written to layouts
/// too, so a copy can go back.
const SOURCE: &str = "lazer";

/// The class, section and index `e` came from, while its kind and style are still that
/// class's.
fn source_of(e: &LayoutElement) -> Option<(&str, LazerSection, Option<usize>)> {
    let source = e.extra.get(SOURCE)?;
    let class = source.get("type")?.as_str()?;
    let section = match source.get("section")?.as_str()? {
        "osu" => LazerSection::Osu,
        _ => LazerSection::Global,
    };
    let index = source.get("index").and_then(Value::as_u64);
    let short = class.rsplit('.').next().unwrap_or(class);
    let still = match component(short) {
        Some((kind, style, _)) => {
            kind == e.component && style == e.properties.get(STYLE).and_then(Value::as_str)
        }
        None => e.component == ComponentKind::Unknown(class.to_owned()),
    };
    still.then_some((class, section, index.map(|i| i as usize)))
}

fn lazer_anchor(a: Anchor) -> LazerAnchor {
    match a {
        Anchor::TopLeft => LazerAnchor::TopLeft,
        Anchor::TopCentre => LazerAnchor::TopCentre,
        Anchor::TopRight => LazerAnchor::TopRight,
        Anchor::CentreLeft => LazerAnchor::CentreLeft,
        Anchor::Centre => LazerAnchor::Centre,
        Anchor::CentreRight => LazerAnchor::CentreRight,
        Anchor::BottomLeft => LazerAnchor::BottomLeft,
        Anchor::BottomCentre => LazerAnchor::BottomCentre,
        Anchor::BottomRight => LazerAnchor::BottomRight,
    }
}

/// `e` as lazer keeps it, the inverse of [`element`]; `None` for what lazer has no class
/// for, and for a hidden one: lazer has no such thing. An attachment is not written: give
/// elements placed on their own.
fn drawable(e: &LayoutElement) -> Option<LazerDrawable> {
    if !e.visible {
        return None;
    }
    let (type_name, section, index) = match source_of(e) {
        Some(source) => source,
        None => class_of(e).map(|(class, section)| (class, section, None))?,
    };
    let base = component(type_name.rsplit('.').next()?).map_or(1.0, |(.., base)| base);
    let side = |key: &str| Some(e.properties.get(key)?.as_f64()? as f32);
    // What only this layout's format has.
    let mut settings = e.properties.clone();
    for ours in [
        STYLE,
        LAZER_WIDTH,
        LAZER_HEIGHT,
        FIXED_ANCHOR,
        slam_play::hud_info::FONT_PROPERTY,
        slam_play::hud_info::TINT_PROPERTY,
        slam_play::hud_info::UNIT_TINT_PROPERTY,
        slam_play::hud_info::OUTLINE_PROPERTY,
        slam_play::hud_info::OUTLINE_WIDTH_PROPERTY,
        slam_play::hud::DIGITS_PROPERTY,
        slam_play::hud_info::FIRST_PROPERTY,
        slam_play::hud_info::OWN_PROPERTY,
        slam_play::hud_info::OTHERS_PROPERTY,
        slam_play::hud_info::PLATE_PROPERTY,
    ] {
        settings.remove(ours);
    }
    if opacity_is_alpha(type_name.rsplit('.').next().unwrap_or(type_name))
        // An f32 as lazer prints it: the shortest digits that read back the same.
        && let Some(n) = e
            .alpha
            .clamp(0.0, 1.0)
            .to_string()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
    {
        settings.insert(OPACITY.to_owned(), Value::Number(n));
    }
    let mut d = LazerDrawable {
        section,
        index,
        type_name: type_name.to_owned(),
        position: [0.0; 2],
        rotation: e.rotation,
        scale: e.scale.map(|s| s * base),
        width: side(LAZER_WIDTH),
        height: side(LAZER_HEIGHT),
        anchor: lazer_anchor(e.anchor),
        origin: lazer_anchor(e.origin),
        uses_fixed_anchor: e
            .properties
            .get(FIXED_ANCHOR)
            .and_then(Value::as_bool)
            .unwrap_or(true),
        settings,
    };
    let offset = margin_offset(&d);
    d.position = [0, 1].map(|axis| e.position[axis] / UNITS_PER_PIXEL - offset[axis]);
    Some(d)
}

/// Writes `elements` as the lazer layout of the skin in `skin_dir`. With `backup` the file
/// there is kept beside it under a free name ending in `.bak`; what of it is not the
/// elements' stays. Gives the elements with their places in the file now.
pub fn save(
    skin_dir: &Path,
    elements: &[LayoutElement],
    backup: bool,
) -> Result<Vec<LayoutElement>, PackageError> {
    save_target(skin_dir, elements, backup, lazer_hud::LazerTarget::MainHud)
}

/// [`save`] into the file of `target`: the results screen's `Results.json` too (ADR-0301).
pub fn save_target(
    skin_dir: &Path,
    elements: &[LayoutElement],
    backup: bool,
    target: lazer_hud::LazerTarget,
) -> Result<Vec<LayoutElement>, PackageError> {
    let name = target.file_name();
    let path = find_named(skin_dir, name).unwrap_or_else(|| skin_dir.join(name));
    let original = match path.is_file() {
        true => Some(read_text(&path)?),
        false => None,
    };
    let made: Vec<Option<LazerDrawable>> = elements.iter().map(drawable).collect();
    let drawables: Vec<LazerDrawable> = made.iter().flatten().cloned().collect();
    let lazer = |e: lazer_hud::LazerHudError| PackageError::Lazer(e.to_string());
    let text = lazer_hud::write_target(original.as_deref(), &drawables, target).map_err(lazer)?;
    let places =
        lazer_hud::written_places_target(original.as_deref(), &drawables, target).map_err(lazer)?;
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| PackageError::Io { path, source }
    };
    if original.is_some() && backup {
        let backup = (1u32..)
            .map(|n| {
                let end = if n == 1 {
                    ".bak".to_owned()
                } else {
                    format!(".bak{n}")
                };
                let mut name = path.clone().into_os_string();
                name.push(end);
                PathBuf::from(name)
            })
            .find(|p| !p.exists())
            .expect("an unbounded range always has a free name");
        fs::copy(&path, &backup).map_err(io(&backup))?;
    }
    crate::atomic_file::write(&path, text.as_bytes()).map_err(io(&path))?;
    let mut written = elements.to_vec();
    // One left out has no entry any more: the number would name another's.
    for (element, _) in written.iter_mut().zip(&made).filter(|(_, d)| d.is_none()) {
        forget_place(element);
    }
    let saved = written.iter_mut().zip(&made).filter(|(_, d)| d.is_some());
    for (((element, _), d), (section, index)) in saved.zip(&drawables).zip(places) {
        note_source(element, &d.type_name, section, Some(index));
    }
    Ok(written)
}

/// Forgets the place in a lazer file `e` came from, for another file: its class stays.
pub fn forget_place(e: &mut LayoutElement) {
    if let Some(Value::Object(source)) = e.extra.get_mut(SOURCE) {
        source.remove("index");
    }
}

/// Notes on `e` where in a lazer file it is.
fn note_source(e: &mut LayoutElement, class: &str, section: LazerSection, index: Option<usize>) {
    let mut source = serde_json::Map::new();
    source.insert("type".to_owned(), class.into());
    source.insert("section".to_owned(), section.key().into());
    if let Some(index) = index {
        source.insert("index".to_owned(), index.into());
    }
    e.extra.insert(SOURCE.to_owned(), Value::Object(source));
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

/// lazer's `Opacity` setting that fades the whole drawable (ADR-0301), kept by SLAM as the
/// element's `alpha`: an image and a box. `BigBlackBox`'s fades only its box and stays a
/// setting.
// Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Skinning/SkinnableSprite.cs, osu.Game/Skinning/Components/BoxElement.cs
const OPACITY: &str = "opacity";

/// Whether lazer's `class` (its short name) keeps the element's alpha as [`OPACITY`].
fn opacity_is_alpha(class: &str) -> bool {
    matches!(class, "SkinnableSprite" | "BoxElement")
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
    if opacity_is_alpha(d.short_name())
        && let Some(opacity) = e.properties.remove(OPACITY)
    {
        e.alpha = opacity.as_f64().map_or(1.0, |a| (a as f32).clamp(0.0, 1.0));
    }
    hud_layout::rename_old_settings(&mut e);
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
    if !d.uses_fixed_anchor {
        e.properties.insert(FIXED_ANCHOR.to_owned(), false.into());
    }
    note_source(&mut e, &d.type_name, d.section, d.index);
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

    /// The default elements of the `global` and the `osu` section.
    // From osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/{LegacySkin,ArgonSkin,TrianglesSkin}.cs
    // (GetDrawableComponent), osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs.
    fn defaults(self) -> (Vec<LayoutElement>, Vec<LayoutElement>) {
        use ComponentKind as K;
        let file = match self {
            SkinBase::Legacy => {
                return Builtin::Stable
                    .layout()
                    .gameplay
                    .into_iter()
                    .filter(|e| e.component != K::SkipButton)
                    .partition(|e| {
                        matches!(
                            e.component,
                            K::Score | K::Accuracy | K::SongProgress | K::Health
                        )
                    });
            }
            SkinBase::Argon => include_str!("argon.json"),
            SkinBase::Triangles => include_str!("triangles.json"),
        };
        let layout = lazer_hud::parse(file).expect("an embedded layout reads");
        let (global, osu): (Vec<_>, Vec<_>) = layout
            .drawables
            .iter()
            .partition(|d| d.section == LazerSection::Global);
        let elements = |drawables: Vec<&LazerDrawable>| {
            let mut elements: Vec<LayoutElement> = drawables.into_iter().map(element).collect();
            // They are of no file of the skin.
            elements.iter_mut().for_each(forget_place);
            elements
        };
        (elements(global), elements(osu))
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

/// The results screen of the skin in `skin_dir` (ADR-0301): the `global` section of its
/// `Results.json`, read as the HUD's file is. `None` when it has none, it does not read
/// (logged) or it leaves the section out.
pub fn results_of_skin(skin_dir: &Path) -> Option<Vec<LayoutElement>> {
    let path = find_named(skin_dir, lazer_hud::RESULTS_FILE_NAME)?;
    let lazer = read_text(&path)
        .and_then(|text| {
            lazer_hud::parse_target(&text, lazer_hud::LazerTarget::Results)
                .map_err(|e| PackageError::Lazer(e.to_string()))
        })
        .inspect_err(|e| tracing::warn!(path = %path.display(), "the skin's results layout: {e}"))
        .ok()?;
    for warning in &lazer.warnings {
        tracing::warn!(path = %path.display(), "lazer results layout: {warning}");
    }
    lazer
        .has_global
        .then(|| lazer.drawables.iter().map(element).collect())
}

/// The results screen of the skin in `skin_dir` without a `Results.json`: what its base
/// places (ADR-0301). A Legacy skin gets stable's components (ADR-0303); lazer's own
/// skins get SLAM's parts until their Argon panels are drawn.
pub fn results_defaults(skin_dir: Option<&Path>) -> Vec<LayoutElement> {
    match skin_dir.map_or(SkinBase::Legacy, SkinBase::of) {
        SkinBase::Legacy => slam_ui::results::legacy::builtin_stable_section(false),
        SkinBase::Argon | SkinBase::Triangles => slam_ui::results::parts::builtin_section(
            1920.0,
            1080.0,
            &slam_ui::theme::Theme::default(),
        ),
    }
}

#[cfg(test)]
mod tests;
