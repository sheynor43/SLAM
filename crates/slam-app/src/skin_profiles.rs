//! The skin profile chosen in the settings (ADR-0192): a base skin and per-element sources,
//! read from `<data>/skin-profiles/<name>.json`.

use std::path::{Path, PathBuf};

use slam_skin::profile::SkinProfile;
use slam_skin::{Skin, SkinChain};

/// Which profile a play uses and where its skins are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileChoice {
    /// The profile file.
    pub file: PathBuf,
    /// The `Skins` folder the profile's skin names are looked up in.
    pub skins_root: PathBuf,
    /// The beatmap's skin before the profile (`gameplay.beatmap_skin_over_profile`).
    pub beatmap_first: bool,
}

/// The file of profile `name` in `profiles_dir`.
pub fn profile_file(profiles_dir: &Path, name: &str) -> PathBuf {
    profiles_dir.join(format!("{name}.json"))
}

/// The folder of the profile's own files: the file's path without `.json`.
pub fn files_dir(file: &Path) -> PathBuf {
    file.with_extension("")
}

/// The chain of `choice` over `default`; `None` (with a log line) when the profile cannot be
/// read, so that the caller plays on the plain skin instead.
pub fn chain(choice: &ProfileChoice, default: Skin) -> Option<SkinChain> {
    let (profile, warnings) = SkinProfile::load(&choice.file)
        .inspect_err(|e| {
            tracing::warn!(
                "skin profile {}: {e}, using the skin",
                choice.file.display()
            );
        })
        .ok()?;
    for warning in warnings {
        tracing::warn!("skin profile {}: {warning}", choice.file.display());
    }
    let skins = profile.load_skins(&choice.skins_root, &files_dir(&choice.file));
    Some(
        skins
            .into_chain(default)
            .with_beatmap_first(choice.beatmap_first),
    )
}

/// The chain of a play or a menu: the profile when one is chosen and readable, otherwise the
/// skin folder `user` (if it loads) over `default`.
pub fn user_chain(
    profile: Option<&ProfileChoice>,
    user: Option<&Path>,
    default: Skin,
) -> SkinChain {
    if let Some(chain) = profile.and_then(|choice| chain(choice, default.clone())) {
        return chain;
    }
    let user = user.and_then(|dir| {
        Skin::load(dir)
            .inspect_err(|e| {
                tracing::warn!("skin {}: {e}, using the default skin", dir.display());
            })
            .ok()
    });
    SkinChain::new(user, default)
}

/// The profiles in `profiles_dir`: the names of its `.json` files, sorted without regard to
/// case. A missing folder has none; names that are not UTF-8 are skipped.
pub fn list(profiles_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(profiles_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".json")?;
            is_profile_name(stem).then(|| stem.to_owned())
        })
        .collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names
}

/// The presets of skin `base` (`None`: the bundled default skin) in `profiles_dir`
/// (ADR-0194), sorted as [`list`] sorts them. A file that cannot be read is left out.
pub fn list_for(profiles_dir: &Path, base: Option<&str>) -> Vec<String> {
    list(profiles_dir)
        .into_iter()
        .filter(|name| {
            SkinProfile::load(&profile_file(profiles_dir, name))
                .is_ok_and(|(profile, _)| profile.base.as_deref() == base)
        })
        .collect()
}

/// Whether `name` can name a profile: a plain file name, not empty, without path separators
/// or characters Windows refuses in file names.
pub fn is_profile_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && name != "."
        && name != ".."
        && !name.ends_with('.')
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

/// Creates an empty profile over `base` (ADR-0193) under the first free name `"{stem} N"`
/// (N from 1) and returns that name.
pub fn create(profiles_dir: &Path, stem: &str, base: Option<&str>) -> std::io::Result<String> {
    let existing = list(profiles_dir);
    let taken = |name: &str| {
        existing.iter().any(|e| e.eq_ignore_ascii_case(name))
            || profile_file(profiles_dir, name).exists()
            || files_dir(&profile_file(profiles_dir, name)).exists()
    };
    let name = (1u32..)
        .map(|n| format!("{stem} {n}"))
        .find(|name| !taken(name))
        .expect("an unbounded range always has a free name");
    let profile = SkinProfile {
        base: base.map(str::to_owned),
        ..SkinProfile::default()
    };
    profile
        .save(&profile_file(profiles_dir, &name))
        .map_err(std::io::Error::other)?;
    Ok(name)
}

/// Renames profile `from` to `to`, together with its files folder. Fails when `to` is not a
/// valid name or is taken (case is ignored, as on Windows).
pub fn rename(profiles_dir: &Path, from: &str, to: &str) -> std::io::Result<()> {
    if !is_profile_name(to) {
        return Err(std::io::Error::other(format!(
            "not a valid profile name: {to:?}"
        )));
    }
    if from == to {
        return Ok(());
    }
    let old = profile_file(profiles_dir, from);
    let new = profile_file(profiles_dir, to);
    let case_only = from.eq_ignore_ascii_case(to);
    if !case_only && (new.exists() || files_dir(&new).exists()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("a skin profile named {to:?} already exists"),
        ));
    }
    std::fs::rename(&old, &new)?;
    let (old_files, new_files) = (files_dir(&old), files_dir(&new));
    if old_files.is_dir()
        && let Err(e) = std::fs::rename(&old_files, &new_files)
    {
        // Put the profile back so that its files are not orphaned.
        let _ = std::fs::rename(&new, &old);
        return Err(e);
    }
    Ok(())
}

/// Deletes profile `name` and its files folder.
pub fn delete(profiles_dir: &Path, name: &str) -> std::io::Result<()> {
    let file = profile_file(profiles_dir, name);
    let files = files_dir(&file);
    if files.is_dir() {
        std::fs::remove_dir_all(&files)?;
    }
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Copies the dropped file `source` into the files folder of profile `name` as a file of
/// `element` (ADR-0193) and makes the profile take `element` from its own files. Returns the
/// name the copy got; `None` when the file is neither an image nor a sample of the element.
pub fn add_own_file(
    profiles_dir: &Path,
    name: &str,
    element: &slam_skin::registry::ElementDef,
    source: &Path,
) -> std::io::Result<Option<String>> {
    let Some(dropped) = source.file_name().and_then(|n| n.to_str()) else {
        return Ok(None);
    };
    let Some(copy) = slam_skin::registry::own_file_name(element, dropped) else {
        return Ok(None);
    };
    let file = profile_file(profiles_dir, name);
    let (mut profile, _) = SkinProfile::load(&file).map_err(std::io::Error::other)?;
    let files = files_dir(&file);
    let target = files.join(&copy);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(source, &target)?;
    profile.set_source(element.id, Some(slam_skin::profile::ElementSource::Files));
    profile.save(&file).map_err(std::io::Error::other)?;
    Ok(Some(copy))
}

/// Whether the files folder of profile `name` holds a file of `element`.
pub fn has_own_files(
    profiles_dir: &Path,
    name: &str,
    element: &slam_skin::registry::ElementDef,
) -> bool {
    let files = files_dir(&profile_file(profiles_dir, name));
    let Ok(entries) = std::fs::read_dir(files) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        entry.file_name().to_str().is_some_and(|n| {
            slam_skin::registry::texture_element(n)
                .or_else(|| slam_skin::registry::sample_element(n))
                .is_some_and(|e| e.id == element.id)
        })
    })
}

#[cfg(test)]
mod tests;
