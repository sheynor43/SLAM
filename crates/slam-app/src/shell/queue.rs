//! The player's queue (ADR-0232): the tracks "Up next", which the menu music takes before
//! its source. It lives until the game quits. An entry names a difficulty by its place in the
//! library and by a stable key of its file, so a republished library (a rescan can reorder
//! it) is followed: the places are looked up again and what is gone is dropped.
//!
//! The queue is preallocated: only the player's actions (adding, moving) touch it besides
//! [`Queue::take_next`], which does not allocate.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use crate::songs::SongFiles;

/// The most tracks the queue holds.
pub const CAPACITY: usize = 512;

/// One queued difficulty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Set and difficulty in the library as it was last published.
    pub at: (usize, usize),
    /// [`track_key`] of its `.osu` file.
    pub key: u64,
}

/// The stable identity of a beatmap file: FNV-1a of `<set folder>/<file name>`, the same
/// text a playlist stores as the map's path (ADR-0232). Does not allocate.
pub fn track_key(path: &Path) -> u64 {
    let parent = path
        .parent()
        .and_then(Path::file_name)
        .map_or(&[][..], |name| name.as_encoded_bytes());
    let name = path
        .file_name()
        .map_or(&[][..], |name| name.as_encoded_bytes());
    let mut hash = FNV_OFFSET;
    for byte in parent.iter().chain(b"/").chain(name) {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    hash
}

/// [`track_key`] of a stored `<set folder>/<file>` path.
pub fn key_of_text(text: &str) -> u64 {
    let mut hash = FNV_OFFSET;
    for byte in text.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
    }
    hash
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// One step of the shell's xorshift64 generator; never 0 once seeded non-zero.
pub fn xorshift(rng: &mut u64) -> u64 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    *rng
}

/// The entry for the difficulty at `(set, difficulty)`.
pub fn entry_at(files: &SongFiles, set: usize, difficulty: usize) -> Option<Entry> {
    let file = files.get(set)?.get(difficulty)?;
    Some(Entry {
        at: (set, difficulty),
        key: track_key(&file.path),
    })
}

/// The tracks "Up next", first to play first.
#[derive(Debug)]
pub struct Queue {
    items: VecDeque<Entry>,
}

impl Default for Queue {
    fn default() -> Self {
        Queue {
            items: VecDeque::with_capacity(CAPACITY),
        }
    }
}

impl Queue {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.items.iter()
    }

    pub fn get(&self, index: usize) -> Option<&Entry> {
        self.items.get(index)
    }

    /// Adds to the end; `false` when the queue is full.
    pub fn push_back(&mut self, entry: Entry) -> bool {
        if self.items.len() >= CAPACITY {
            return false;
        }
        self.items.push_back(entry);
        true
    }

    /// Adds to the front, as the track to play next; `false` when full.
    pub fn play_next(&mut self, entry: Entry) -> bool {
        if self.items.len() >= CAPACITY {
            return false;
        }
        self.items.push_front(entry);
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        self.items.remove(index).is_some()
    }

    /// Moves the entry at `from` so that it ends up at `to`; the ones between shift.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() || to >= self.items.len() {
            return false;
        }
        if let Some(entry) = self.items.remove(from) {
            self.items.insert(to, entry);
        }
        true
    }

    /// Puts the entries in random order (Fisher-Yates over `rng`).
    pub fn shuffle(&mut self, rng: &mut u64) {
        for i in (1..self.items.len()).rev() {
            let j = (xorshift(rng) % (i as u64 + 1)) as usize;
            self.items.swap(i, j);
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Takes the entry to play next. Does not allocate.
    pub fn take_next(&mut self) -> Option<Entry> {
        self.items.pop_front()
    }

    /// Follows a republished library: each entry's place is looked up again, by its key when
    /// it moved; entries whose file is gone are dropped. Allocates only if a place changed.
    pub fn republish(&mut self, files: &SongFiles) {
        let mut moved: Option<HashMap<u64, (usize, usize)>> = None;
        self.items.retain_mut(|entry| {
            let (set, difficulty) = entry.at;
            if let Some(file) = files.get(set).and_then(|s| s.get(difficulty))
                && track_key(&file.path) == entry.key
            {
                return true;
            }
            let index = moved.get_or_insert_with(|| key_index(files));
            match index.get(&entry.key) {
                Some(at) => {
                    entry.at = *at;
                    true
                }
                None => false,
            }
        });
    }
}

/// Every file of the library by [`track_key`] (the first, should two share one).
pub fn key_index(files: &SongFiles) -> HashMap<u64, (usize, usize)> {
    let mut index = HashMap::new();
    for (set, difficulties) in files.iter().enumerate() {
        for (difficulty, file) in difficulties.iter().enumerate() {
            index
                .entry(track_key(&file.path))
                .or_insert((set, difficulty));
        }
    }
    index
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod tests_support {
    use std::path::PathBuf;

    use crate::songs::SongFile;

    /// A library of sets, each a list of `.osu` names; the audio is `<set>/a.mp3`.
    pub(crate) fn library(sets: &[(&str, &[&str])]) -> Vec<Box<[SongFile]>> {
        sets.iter()
            .map(|(folder, maps)| {
                maps.iter()
                    .map(|map| SongFile {
                        path: PathBuf::from(format!("/songs/{folder}/{map}")),
                        approach_rate: 5.0,
                        circle_size: 4.0,
                        drain_rate: 5.0,
                        overall_difficulty: 5.0,
                        background: None,
                        audio: Some(PathBuf::from(format!("/songs/{folder}/a.mp3"))),
                        preview_ms: 0,
                    })
                    .collect()
            })
            .collect()
    }
}
