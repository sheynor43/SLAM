//! The player's playlists (ADR-0232): `<data>/playlists.json`, a list of named lists of
//! beatmaps. A map is found by its MD5, else by its `<set folder>/<file>` path; maps that
//! are not found stay in the file and are skipped when played.
//!
//! This is the data and its file format. Reading happens at start-up; writing is done by
//! the loader thread ([`Playlists::take_save`] gives it the bytes), never by the update
//! thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::shell::queue::{key_index, key_of_text};
use crate::songs::SongFiles;

/// The file format's version.
pub const VERSION: u32 = 1;
/// The file's name in the data folder.
pub const FILE_NAME: &str = "playlists.json";

/// One map of a playlist.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapRef {
    /// Lowercase hex MD5 of the `.osu` file, when it is known (a map added on the update
    /// thread is not hashed: reading the file there would be I/O).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<String>,
    /// `<set folder>/<file .osu>`, with `/` on every system.
    #[serde(default)]
    pub path: String,
}

impl MapRef {
    /// The reference to the beatmap file `path` (its set folder and name) with `md5`.
    pub fn new(path: &Path, md5: Option<String>) -> MapRef {
        let name = path.file_name().map(|n| n.to_string_lossy());
        let folder = path
            .parent()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy());
        let path = match (folder, name) {
            (Some(folder), Some(name)) => format!("{folder}/{name}"),
            (None, Some(name)) => name.into_owned(),
            _ => String::new(),
        };
        MapRef { md5, path }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    #[serde(default)]
    pub maps: Vec<MapRef>,
}

#[derive(Serialize, Deserialize)]
struct FileFormat {
    version: u32,
    #[serde(default)]
    playlists: Vec<Playlist>,
}

/// Why a file was not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    Unreadable(String),
    UnknownVersion(u32),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Unreadable(e) => write!(f, "unreadable: {e}"),
            LoadError::UnknownVersion(v) => write!(f, "unknown version {v}"),
        }
    }
}

/// Parses the text of a playlists file.
pub fn parse(text: &str) -> Result<Vec<Playlist>, LoadError> {
    // The version first, so that a newer file is told apart from a broken one.
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    let Version { version } =
        serde_json::from_str(text).map_err(|e| LoadError::Unreadable(e.to_string()))?;
    if version != VERSION {
        return Err(LoadError::UnknownVersion(version));
    }
    let file: FileFormat =
        serde_json::from_str(text).map_err(|e| LoadError::Unreadable(e.to_string()))?;
    Ok(file.playlists)
}

/// The playlists and where they are kept.
#[derive(Debug, Default)]
pub struct Playlists {
    list: Vec<Playlist>,
    path: Option<PathBuf>,
    /// Changed since the last [`Playlists::take_save`].
    dirty: bool,
}

impl Playlists {
    /// Playlists that are not kept anywhere (tests, no data folder).
    pub fn in_memory(list: Vec<Playlist>) -> Playlists {
        Playlists {
            list,
            path: None,
            dirty: false,
        }
    }

    /// Reads `path`. A missing file is no playlists; a file that does not read or has an
    /// unknown version is no playlists either, warned about and copied to `<file>.bak`, and
    /// is left alone until the player changes something.
    pub fn load(path: PathBuf) -> Playlists {
        let list = match std::fs::read_to_string(&path) {
            Ok(text) => parse(&text).unwrap_or_else(|e| {
                tracing::warn!("{}: {e}; starting with no playlists", path.display());
                let mut backup = path.clone().into_os_string();
                backup.push(".bak");
                if let Err(e) = std::fs::copy(&path, &backup) {
                    tracing::warn!("{}: no backup: {e}", path.display());
                }
                Vec::new()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                tracing::warn!("{}: {e}; starting with no playlists", path.display());
                Vec::new()
            }
        };
        Playlists {
            list,
            path: Some(path),
            dirty: false,
        }
    }

    pub fn list(&self) -> &[Playlist] {
        &self.list
    }

    pub fn get(&self, index: usize) -> Option<&Playlist> {
        self.list.get(index)
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.list.iter().position(|p| p.name == name)
    }

    /// `name` trimmed, with " (2)", " (3)" and so on appended while another playlist (not
    /// `except`) has it; `None` for an empty name.
    pub fn unique_name(&self, name: &str, except: Option<usize>) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let taken = |candidate: &str| {
            self.list
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != except && p.name == candidate)
        };
        if !taken(name) {
            return Some(name.to_owned());
        }
        (2..)
            .map(|n| format!("{name} ({n})"))
            .find(|candidate| !taken(candidate))
    }

    /// Adds a playlist; its index, `None` for an empty name.
    pub fn create(&mut self, name: &str, maps: Vec<MapRef>) -> Option<usize> {
        let name = self.unique_name(name, None)?;
        self.list.push(Playlist { name, maps });
        self.dirty = true;
        Some(self.list.len() - 1)
    }

    /// Renames; `false` for a missing playlist or an empty name. A taken name gets a
    /// number.
    pub fn rename(&mut self, index: usize, name: &str) -> bool {
        if index >= self.list.len() {
            return false;
        }
        let Some(name) = self.unique_name(name, Some(index)) else {
            return false;
        };
        if self.list[index].name != name {
            self.list[index].name = name;
            self.dirty = true;
        }
        true
    }

    pub fn delete(&mut self, index: usize) -> bool {
        if index >= self.list.len() {
            return false;
        }
        self.list.remove(index);
        self.dirty = true;
        true
    }

    /// Adds `map` at the end unless the playlist has it already; whether it was added.
    pub fn add_map(&mut self, index: usize, map: MapRef) -> bool {
        let Some(playlist) = self.list.get_mut(index) else {
            return false;
        };
        if playlist.maps.iter().any(|m| same_map(m, &map)) {
            return false;
        }
        playlist.maps.push(map);
        self.dirty = true;
        true
    }

    pub fn remove_map(&mut self, index: usize, map: usize) -> bool {
        let Some(playlist) = self.list.get_mut(index) else {
            return false;
        };
        if map >= playlist.maps.len() {
            return false;
        }
        playlist.maps.remove(map);
        self.dirty = true;
        true
    }

    /// Moves the map at `from` so that it ends up at `to`; the ones between shift. `false`
    /// for a missing playlist or a place outside it.
    pub fn move_map(&mut self, index: usize, from: usize, to: usize) -> bool {
        let Some(playlist) = self.list.get_mut(index) else {
            return false;
        };
        if from >= playlist.maps.len() || to >= playlist.maps.len() {
            return false;
        }
        if from != to {
            let map = playlist.maps.remove(from);
            playlist.maps.insert(to, map);
            self.dirty = true;
        }
        true
    }

    /// The file's bytes and place if the playlists changed since the last call (and are
    /// kept anywhere). For the loader thread to write with [`crate::atomic_file::write`].
    pub fn take_save(&mut self) -> Option<(PathBuf, Vec<u8>)> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let path = self.path.clone()?;
        let file = FileFormat {
            version: VERSION,
            playlists: self.list.clone(),
        };
        match serde_json::to_vec_pretty(&file) {
            Ok(bytes) => Some((path, bytes)),
            Err(e) => {
                tracing::warn!("playlists not saved: {e}");
                None
            }
        }
    }

    /// A save that could not be handed over is asked for again.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Whether a change waits to be saved.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
}

fn same_map(a: &MapRef, b: &MapRef) -> bool {
    let hashed = |m: &MapRef| m.md5.clone().filter(|h| !h.is_empty());
    (hashed(a).is_some() && hashed(a) == hashed(b)) || (!a.path.is_empty() && a.path == b.path)
}

/// The library's maps by MD5, for [`resolve`]: only the loader thread can hash the files
/// without stalling the update thread, so the shell passes `None` until it has one.
pub type Md5Index = HashMap<String, (usize, usize)>;

/// Finds `maps` in the library: by MD5 in `md5` when given, else by path. Maps not found
/// are skipped (they stay in the playlist).
pub fn resolve(maps: &[MapRef], files: &SongFiles, md5: Option<&Md5Index>) -> Vec<(usize, usize)> {
    let by_path = key_index(files);
    maps.iter()
        .filter_map(|map| {
            let by_hash = md5
                .zip(map.md5.as_deref().filter(|h| !h.is_empty()))
                .and_then(|(index, hash)| index.get(hash));
            by_hash
                .or_else(|| by_path.get(&key_of_text(&map.path)))
                .copied()
        })
        .collect()
}

#[cfg(test)]
mod tests;
