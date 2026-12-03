//! A lazer skin's HUD layout (`MainHUDComponents.json`) as a user layout (ADR-0198).
//!
//! `slam_formats::lazer_hud` reads the file; this module maps lazer's components to the
//! layout's kinds and its 1024x768 pixels to screen units, and saves the result as a new
//! user layout. Cold-path file work on the layouts thread.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use slam_formats::lazer_hud::{self, LazerAnchor, LazerDrawable, LazerHudLayout};
use slam_ui::hud_layout::{
    self, Anchor, Builtin, ComponentKind, HudLayout, LAYOUT_VERSION, LayoutElement,
};

use super::package::PackageError;
use super::{LAYOUT_FILE, LayoutId, LayoutStore, SPRITES_DIR, unique_copy_name};

/// Screen units per lazer HUD pixel: 640x480 units in lazer's 1024x768.
const UNITS_PER_PIXEL: f32 = 0.625;
/// The largest layout file read from a skin.
const MAX_FILE_BYTES: u64 = 4 << 20;
/// The hit error meter's style property.
const STYLE: &str = slam_play::hud::METER_STYLE_PROPERTY;
/// The properties keeping lazer's `Width` and `Height` as written.
pub const LAZER_WIDTH: &str = "lazer_width";
pub const LAZER_HEIGHT: &str = "lazer_height";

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

/// The kind a lazer class maps to, the hit error meter style it sets, and the scale lazer
/// gives it by default (SLAM's scale 1 is the skin element's own size).
// Default scales from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyScoreCounter.cs,
// LegacyAccuracyCounter.cs, LegacyDefaultComboCounter.cs (constructors).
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
        "LegacySongProgress" | "DefaultSongProgress" | "ArgonSongProgress" => {
            (K::SongProgress, None, 1.0)
        }
        "LegacyBarHitErrorMeter" => (K::HitErrorMeter, Some("legacy"), 1.0),
        "BarHitErrorMeter" => (K::HitErrorMeter, Some("bar"), 1.0),
        "ColourHitErrorMeter" => (K::HitErrorMeter, Some("colour"), 1.0),
        "UnstableRateCounter" | "TrianglesUnstableRateCounter" | "ArgonUnstableRateCounter" => {
            (K::UnstableRate, None, 1.0)
        }
        "LegacyKeyCounterDisplay" | "DefaultKeyCounterDisplay" | "ArgonKeyCounterDisplay" => {
            (K::KeyCounter, None, 1.0)
        }
        "TrianglesPerformancePointsCounter"
        | "ArgonPerformancePointsCounter"
        | "LegacyPerformancePointsCounter" => (K::PpCounter, None, 1.0),
        "SkinnableModDisplay" => (K::ModDisplay, None, 1.0),
        _ => return None,
    })
}

fn element(d: &LazerDrawable) -> LayoutElement {
    let (kind, style, base) = component(d.short_name()).unwrap_or_else(|| {
        tracing::warn!(
            r#type = %d.type_name,
            "lazer HUD import: unknown component kept as is"
        );
        (ComponentKind::Unknown(d.type_name.clone()), None, 1.0)
    });
    let mut e = LayoutElement::new(
        kind,
        anchor(d.anchor),
        d.position.map(|p| p * UNITS_PER_PIXEL),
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

/// The layout named `name` that places the elements of `lazer`.
pub fn convert(lazer: &LazerHudLayout, name: &str) -> HudLayout {
    let mut gameplay: Vec<LayoutElement> = lazer.drawables.iter().map(element).collect();
    // The skip button is not part of lazer's layout (ADR-0198).
    if !gameplay
        .iter()
        .any(|e| e.component == ComponentKind::SkipButton)
        && let Some(skip) = Builtin::Lazer
            .layout()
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

/// Reads the layout file at `path`, at most [`MAX_FILE_BYTES`].
fn read(path: &Path) -> Result<LazerHudLayout, PackageError> {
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
    let text = String::from_utf8_lossy(&bytes);
    let layout = lazer_hud::parse(&text).map_err(|e| PackageError::Lazer(e.to_string()))?;
    for warning in &layout.warnings {
        tracing::warn!(path = %path.display(), "lazer HUD import: {warning}");
    }
    Ok(layout)
}

impl LayoutStore {
    /// Imports the lazer layout of the skin in `skin_dir` as a new user layout named after
    /// `skin_name` (`<name> (2)` when taken).
    pub fn import_lazer(&self, skin_dir: &Path, skin_name: &str) -> Result<LayoutId, PackageError> {
        let path = find_file(skin_dir).ok_or_else(|| {
            PackageError::Lazer(format!("no {} in the skin", lazer_hud::FILE_NAME))
        })?;
        let lazer = read(&path)?;
        let base = if skin_name.trim().is_empty() {
            "Layout".to_owned()
        } else {
            skin_name.to_owned()
        };
        let name = unique_copy_name(
            |n| match n {
                None => base.clone(),
                Some(n) => format!("{base} ({n})"),
            },
            |name| self.name_taken(name, None),
        );
        let layout = convert(&lazer, &name);
        fs::create_dir_all(&self.root).map_err(|source| PackageError::Io {
            path: self.root.clone(),
            source,
        })?;
        let temp = self.claim_temp()?;
        let result = (|| {
            let sprites = temp.join(SPRITES_DIR);
            fs::create_dir(&sprites).map_err(|source| PackageError::Io {
                path: sprites.clone(),
                source,
            })?;
            let file = temp.join(LAYOUT_FILE);
            fs::write(&file, hud_layout::to_json(&layout))
                .map_err(|source| PackageError::Io { path: file, source })?;
            self.settle(&temp, &super::slug(&name))
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests;
