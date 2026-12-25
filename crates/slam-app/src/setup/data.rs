//! Deleting the player's data with the game (ADR-0284): only when asked to, and only what the
//! game makes. A folder of maps or anything else kept beside it stays.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::settings::Dirs;
use crate::settings::dirs::MARKERS;

/// What the game makes in its data folder.
const DATA: [&str; 15] = [
    "cache",
    "exports",
    "hud-layouts",
    "logs",
    crate::notifications::FILE_NAME,
    "otd-presets.json",
    crate::playlists::FILE_NAME,
    "replays",
    "scores",
    "screenshots",
    "skin-profiles",
    "skins",
    "sounds",
    "trash",
    "update",
];

/// What there is to delete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub files: u64,
    pub bytes: u64,
}

fn ours(dirs: &Dirs, usual: &Dirs) -> Vec<PathBuf> {
    // Not the list of installed copies: others may be on it.
    let config = [crate::settings::FILE_NAME]
        .into_iter()
        .chain(MARKERS)
        .map(|name| usual.config.join(name));
    DATA.iter()
        .map(|name| dirs.data.join(name))
        .chain(config)
        .filter(|path| fs::symlink_metadata(path).is_ok())
        .collect()
}

fn measure(path: &Path, size: &mut Size) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            measure(&entry.path(), size);
        }
    } else {
        size.files += 1;
        size.bytes += meta.len();
    }
}

/// How much [`delete`] would delete.
pub fn size(dirs: &Dirs, usual: &Dirs) -> Size {
    let mut size = Size::default();
    for path in ours(dirs, usual) {
        measure(&path, &mut size);
    }
    size
}

/// Deletes the data of `dirs` and the settings of `usual`, and the folders if nothing else is
/// in them. A link goes, what it points at stays. Goes on after a failure and tells the first.
pub fn delete(dirs: &Dirs, usual: &Dirs) -> io::Result<()> {
    let mut first = Ok(());
    for path in ours(dirs, usual) {
        let result = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::warn!("install: {} stays: {e}", path.display());
            if first.is_ok() {
                first = Err(e);
            }
        }
    }
    let _ = fs::remove_dir(&dirs.data);
    let _ = fs::remove_dir(&usual.config);
    first
}
