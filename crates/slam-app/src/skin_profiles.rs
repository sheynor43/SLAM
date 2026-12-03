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

#[cfg(test)]
mod tests;
