//! Saves a skin preset as a plain skin folder in `Skins` (ADR-0194): a copy of the base
//! skin with each replaced element's files and `skin.ini` keys taken from its source.

use std::io;
use std::path::{Path, PathBuf};

use slam_skin::Skin;
use slam_skin::profile::{ElementSource, SkinProfile};
use slam_skin::registry::{self, ElementDef, FontPrefixes};

/// Where a preset's sources are.
pub struct ExportDirs<'a> {
    /// The `Skins` folder: base and source skins are read from it, the new skin goes in it.
    pub skins_root: &'a Path,
    /// The preset's own files.
    pub files_dir: &'a Path,
    /// The bundled default skin.
    pub default_dir: &'a Path,
}

/// Saves `profile` as a new folder in `dirs.skins_root` named `name`, or `name (2)`,
/// `name (3)`… when taken; returns the folder's name.
pub fn export(profile: &SkinProfile, name: &str, dirs: &ExportDirs<'_>) -> io::Result<String> {
    let folder = free_name(dirs.skins_root, name);
    let target = dirs.skins_root.join(&folder);
    let base_dir = match &profile.base {
        Some(base) => dirs.skins_root.join(base),
        None => dirs.default_dir.to_path_buf(),
    };
    let result = export_into(profile, &base_dir, &target, &folder, dirs);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&target);
    }
    result.map(|()| folder)
}

/// A copy of the skin folder `from` in `root`, named `name`; the folder. Fails with
/// [`io::ErrorKind::AlreadyExists`] when there is one of that name.
pub fn copy_skin(from: &Path, root: &Path, name: &str) -> io::Result<PathBuf> {
    let target = root.join(name);
    std::fs::create_dir_all(root)?;
    // Claimed without a race, and never over another skin.
    std::fs::create_dir(&target)?;
    let copied =
        crate::skin_manage::copy_dir(from, &target).and_then(|()| rename_in_ini(&target, name));
    if let Err(e) = copied {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    Ok(target)
}

/// Sets `Name` in the `skin.ini` of the skin in `dir`, whatever the file's case and encoding;
/// a skin without the file gets one that changes nothing else.
fn rename_in_ini(dir: &Path, name: &str) -> io::Result<()> {
    let path = std::fs::read_dir(dir)?
        .flatten()
        .find(|e| e.file_name().eq_ignore_ascii_case("skin.ini"))
        .map(|e| e.path());
    let Some(path) = path else {
        // Without the file a skin is of the latest version, with one that has none of 1.0.
        let text = format!("[General]\nName: {name}\nVersion: latest\n");
        return std::fs::write(dir.join("skin.ini"), text);
    };
    // Each byte as a character: what is not UTF-8 comes out as it went in.
    let wide = |bytes: &[u8]| -> String { bytes.iter().map(|&b| char::from(b)).collect() };
    let text = wide(&std::fs::read(&path)?);
    let text = set_ini(&text, "General", "Name", Some(&wide(name.as_bytes())));
    let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
    std::fs::write(path, bytes)
}

fn export_into(
    profile: &SkinProfile,
    base_dir: &Path,
    target: &Path,
    folder: &str,
    dirs: &ExportDirs<'_>,
) -> io::Result<()> {
    std::fs::create_dir_all(target)?;
    copy_dir(base_dir, target)?;
    let base_prefixes = prefixes_of(base_dir);
    let ini_path = target.join("skin.ini");
    let mut ini = std::fs::read_to_string(&ini_path).unwrap_or_default();
    let default_files = files_of(dirs.default_dir);
    for (id, source) in &profile.overrides {
        let Some(element) = registry::element(id) else {
            continue;
        };
        let source_dir = match source {
            ElementSource::Skin(name) => dirs.skins_root.join(name),
            ElementSource::Files => dirs.files_dir.to_path_buf(),
            ElementSource::Default => dirs.default_dir.to_path_buf(),
        };
        // A source that is gone leaves the element as in the base, as a play does.
        if !source_dir.is_dir() {
            continue;
        }
        for rel in files_of(target) {
            if belongs(element, &rel, &base_prefixes) {
                std::fs::remove_file(target.join(&rel))?;
            }
        }
        let source_skin = load(&source_dir);
        let source_prefixes = source_skin
            .as_ref()
            .map_or_else(FontPrefixes::default, Skin::font_prefixes);
        let mut copied = Vec::new();
        for rel in files_of(&source_dir) {
            if belongs(element, &rel, &source_prefixes) {
                copy_file(&source_dir.join(&rel), &target.join(&rel))?;
                copied.push(stem(&rel));
            }
        }
        // A name the source lacks comes from the default skin in a play (ADR-0192).
        let defaults = FontPrefixes::default();
        for rel in &default_files {
            if belongs(element, rel, &defaults) && !copied.contains(&stem(rel)) {
                copy_file(&dirs.default_dir.join(rel), &target.join(rel))?;
            }
        }
        for key in element.ini_keys {
            let value = source_skin.as_ref().and_then(|skin| skin.setting(key));
            ini = set_ini(&ini, ini_section(key), key, value);
        }
    }
    ini = set_ini(&ini, "General", "Name", Some(folder));
    std::fs::write(ini_path, ini)
}

fn load(dir: &Path) -> Option<Skin> {
    Skin::load(dir).ok()
}

fn prefixes_of(dir: &Path) -> FontPrefixes {
    load(dir).map_or_else(FontPrefixes::default, |skin| skin.font_prefixes())
}

/// The first of `name`, `name (2)`, `name (3)`… with no folder in `root`.
fn free_name(root: &Path, name: &str) -> String {
    let taken = |n: &str| root.join(n).exists();
    if !taken(name) {
        return name.to_owned();
    }
    (2u32..)
        .map(|i| format!("{name} ({i})"))
        .find(|n| !taken(n))
        .expect("an unbounded range always has a free name")
}

/// The files under `dir`, as paths relative to it with `/` between folders.
pub(crate) fn files_of(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir.join(&rel)) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = rel.join(&name);
            if entry.path().is_dir() {
                stack.push(path);
            } else if let Some(text) = path.to_str() {
                out.push(text.replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// `rel` lower-cased without its extension and `@2x`.
fn stem(rel: &str) -> String {
    let lower = rel.to_ascii_lowercase();
    let no_ext = match lower.rfind('.') {
        Some(dot) if !lower[dot..].contains('/') => &lower[..dot],
        _ => &lower[..],
    };
    no_ext.strip_suffix("@2x").unwrap_or(no_ext).to_owned()
}

/// Whether the file `rel` of a skin with `prefixes` is one of `element`'s.
fn belongs(element: &ElementDef, rel: &str, prefixes: &FontPrefixes) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let ours = |e: Option<&ElementDef>| e.is_some_and(|e| e.id == element.id);
    if ours(registry::texture_element(name)) || ours(registry::sample_element(name)) {
        // Only at the skin's top level, where lookups find them.
        return !rel.contains('/');
    }
    let stem = stem(rel);
    element
        .textures
        .iter()
        .filter(|t| t.glyphs.is_some())
        .flat_map(|t| t.expand(prefixes))
        .any(|glyph| glyph.eq_ignore_ascii_case(&stem))
}

/// The `skin.ini` section a key the registry lists lives in.
fn ini_section(key: &str) -> &'static str {
    match key {
        "SliderBorder" | "SliderTrackOverride" | "SpinnerBackground" | "InputOverlayText" => {
            "Colours"
        }
        "HitCirclePrefix" | "HitCircleOverlap" | "ScorePrefix" | "ScoreOverlap" | "ComboPrefix"
        | "ComboOverlap" => "Fonts",
        _ => "General",
    }
}

/// `text` with `key` of `[section]` set to `value`, or removed when `None`. A missing
/// section is added at the end; a missing key at the end of its section.
fn set_ini(text: &str, section: &str, key: &str, value: Option<&str>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let is_header = |l: &str| {
        let t = l.trim();
        t.starts_with('[') && t.ends_with(']')
    };
    let header = lines
        .iter()
        .position(|l| l.trim().eq_ignore_ascii_case(&format!("[{section}]")));
    let key_of = |l: &str| l.split_once(':').map(|(k, _)| k.trim().to_owned());
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 2);
    match header {
        Some(h) => {
            let end = lines[h + 1..]
                .iter()
                .position(|l| is_header(l))
                .map_or(lines.len(), |i| h + 1 + i);
            let mut done = false;
            for (i, line) in lines.iter().enumerate() {
                let in_section = i > h && i < end;
                if in_section && key_of(line).is_some_and(|k| k.eq_ignore_ascii_case(key)) {
                    if let (Some(v), false) = (value, done) {
                        out.push(format!("{key}: {v}"));
                    }
                    done = true;
                    continue;
                }
                if i == end && !done {
                    if let Some(v) = value {
                        insert_before_blank(&mut out, format!("{key}: {v}"));
                    }
                    done = true;
                }
                out.push((*line).to_owned());
            }
            if !done && let Some(v) = value {
                insert_before_blank(&mut out, format!("{key}: {v}"));
            }
        }
        None => {
            out.extend(lines.iter().map(|l| (*l).to_owned()));
            if let Some(v) = value {
                if out.last().is_some_and(|l| !l.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push(format!("[{section}]"));
                out.push(format!("{key}: {v}"));
            }
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// Puts `line` after the last non-blank line of `out`.
fn insert_before_blank(out: &mut Vec<String>, line: String) {
    let at = out
        .iter()
        .rposition(|l| !l.trim().is_empty())
        .map_or(0, |i| i + 1);
    out.insert(at, line);
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    for rel in files_of(from) {
        copy_file(&from.join(&rel), &to.join(&rel))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
