//! Which track the menu music plays next (ADR-0232): what the queue holds first, else the
//! music source (a playlist, in order or shuffled in rounds, or the library at random),
//! with the player's repeat mode. Deterministic given the generator. The picking does not
//! allocate except when a shuffled round starts again (it shuffles in place) or the library
//! is published anew.

use std::collections::HashMap;

use slam_ui::toolbar::Repeat;

use super::menu_music::Picked;
use super::queue::{Queue, entry_at, xorshift};
use crate::playlists::{MapRef, Md5Index, Playlists, resolve};
use crate::songs::SongFiles;

/// What the player asks of the queue and the playlists, beyond what [`PlayerAction`]
/// (which is `Copy`) can carry. The shell takes them once per tick. Shuffle, repeat and the
/// source live in the settings and are changed there.
///
/// [`PlayerAction`]: slam_ui::toolbar::PlayerAction
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerCommand {
    QueueAdd {
        set: usize,
        difficulty: usize,
    },
    /// Adds to the front of "Up next".
    QueuePlayNext {
        set: usize,
        difficulty: usize,
    },
    QueueRemove(usize),
    QueueMove {
        from: usize,
        to: usize,
    },
    QueueShuffle,
    QueueClear,
    /// Plays the playlist now: the queue is replaced by it. `ShellState` has made it the
    /// source.
    PlayPlaylist,
    /// An empty playlist.
    PlaylistCreate {
        name: String,
    },
    /// A playlist of what the queue holds.
    PlaylistFromQueue {
        name: String,
    },
    PlaylistRename {
        index: usize,
        name: String,
    },
    PlaylistDelete(usize),
    PlaylistAddMap {
        index: usize,
        set: usize,
        difficulty: usize,
    },
    PlaylistRemoveMap {
        index: usize,
        map: usize,
    },
    /// Moves a map of a playlist so that it ends up at `to` (ADR-0234).
    PlaylistMove {
        index: usize,
        from: usize,
        to: usize,
    },
    /// A playlist that has this map to begin with ("New playlist" of the add menu).
    PlaylistCreateWith {
        name: String,
        set: usize,
        difficulty: usize,
    },
}

/// What the last pick would use up once the music starts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pending {
    #[default]
    Nothing,
    Queue,
    Playlist,
}

/// The picker's state.
#[derive(Debug, Default)]
pub struct NextTrack {
    pub queue: Queue,
    pub playlists: Playlists,
    shuffle: bool,
    repeat: Repeat,
    /// The playlist the music plays from, by name; `None` is the library.
    source: Option<String>,
    /// The source's maps in the library, in the playlist's order.
    resolved: Vec<(usize, usize)>,
    /// The order the round plays `resolved` in.
    order: Vec<usize>,
    cursor: usize,
    /// The source ran out with repeat off: the library plays from now on.
    exhausted: bool,
    /// The library last looked at: address and length of its list.
    library: (usize, usize),
    md5: Option<Md5Index>,
    /// The source was renamed: the settings have to follow.
    renamed_source: Option<Option<String>>,
    /// Grows with every change the player's popup shows (queue, playlists, shuffle, repeat,
    /// source), so that the shell rebuilds its snapshot only then.
    revision: u64,
    pending: Pending,
    /// The library by file key, for the playlists' collages: made when the library is
    /// published anew (and there are playlists), not at every change of the model.
    key_index: Option<HashMap<u64, (usize, usize)>>,
}

/// The beatmap at `at` as a menu track; `None` without an audio file.
pub fn picked_at(files: &SongFiles, at: (usize, usize)) -> Option<Picked> {
    let file = files.get(at.0)?.get(at.1)?;
    Some(Picked {
        path: file.audio.clone()?,
        preview_ms: file.preview_ms,
        at,
    })
}

impl NextTrack {
    pub fn new(playlists: Playlists) -> NextTrack {
        NextTrack {
            playlists,
            ..NextTrack::default()
        }
    }

    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    /// Grows when anything the player's popup shows changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// For each playlist the sets of its first maps the library knows (up to the collage's
    /// four, each set once) and how many there are. Allocates: for the player's model.
    pub fn collages(&self, files: &SongFiles) -> Vec<([u32; slam_ui::toolbar::COLLAGE], u8)> {
        Self::collages_of(&self.track_lists(files))
    }

    /// [`NextTrack::collages`] of lists [`NextTrack::track_lists`] made.
    pub fn collages_of(
        lists: &[Vec<Option<(usize, usize)>>],
    ) -> Vec<([u32; slam_ui::toolbar::COLLAGE], u8)> {
        lists
            .iter()
            .map(|tracks| {
                let mut sets = [0u32; slam_ui::toolbar::COLLAGE];
                let mut known = 0;
                for (set, _) in tracks.iter().flatten() {
                    if !sets[..known].contains(&(*set as u32)) {
                        sets[known] = *set as u32;
                        known += 1;
                        if known == sets.len() {
                            break;
                        }
                    }
                }
                (sets, known as u8)
            })
            .collect()
    }

    /// For each playlist its maps in order, each as the library's `(set, difficulty)` or
    /// `None` when the library does not have it. Allocates: for the player's model.
    pub fn track_lists(&self, files: &SongFiles) -> Vec<Vec<Option<(usize, usize)>>> {
        use super::queue::{key_index, key_of_text};
        if self.playlists.list().is_empty() {
            return Vec::new();
        }
        let built;
        let by_path = match &self.key_index {
            Some(index) => index,
            None => {
                built = key_index(files);
                &built
            }
        };
        self.playlists
            .list()
            .iter()
            .map(|playlist| {
                playlist
                    .maps
                    .iter()
                    .map(|map| {
                        let by_hash = self
                            .md5
                            .as_ref()
                            .zip(map.md5.as_deref().filter(|h| !h.is_empty()))
                            .and_then(|(index, hash)| index.get(hash));
                        by_hash
                            .or_else(|| by_path.get(&key_of_text(&map.path)))
                            .copied()
                    })
                    .collect()
            })
            .collect()
    }

    pub fn resolved_len(&self) -> usize {
        self.resolved.len()
    }

    /// Gives the library the player's MD5 index of it (made by the loader thread), so
    /// playlists find moved maps by hash.
    pub fn set_md5_index(&mut self, index: Option<Md5Index>) {
        self.md5 = index;
        self.library = (0, 0);
        self.key_index = None;
    }

    /// Follows the settings and the library: the player's shuffle, repeat and source, and
    /// a library published anew (queue and playlist are looked up again).
    pub fn sync(
        &mut self,
        files: &SongFiles,
        shuffle: bool,
        repeat: Repeat,
        source: Option<&str>,
        rng: &mut u64,
    ) {
        let library = (files.as_ptr() as usize, files.len());
        let source_changed = self.source.as_deref() != source;
        if self.repeat != repeat
            || self.shuffle != shuffle
            || source_changed
            || library != self.library
        {
            self.revision += 1;
        }
        if repeat == Repeat::All && self.repeat != Repeat::All {
            // The playlist ran out with repeat off: "all" loops it from the start again.
            self.exhausted = false;
        }
        self.repeat = repeat;
        if source_changed {
            self.source = source.map(str::to_owned);
        }
        let shuffle_changed = self.shuffle != shuffle;
        self.shuffle = shuffle;
        if library != self.library {
            self.library = library;
            self.key_index = None;
            self.queue.republish(files);
            self.rebuild(files, rng, source_changed);
        } else if source_changed {
            self.rebuild(files, rng, true);
        } else if shuffle_changed {
            self.restart_round(rng);
        }
        if self.key_index.is_none() && !self.playlists.list().is_empty() {
            self.key_index = Some(super::queue::key_index(files));
        }
    }

    /// Looks the source up in the library; the round starts again if its maps changed.
    fn rebuild(&mut self, files: &SongFiles, rng: &mut u64, force: bool) {
        let resolved = match self
            .source
            .as_deref()
            .and_then(|name| self.playlists.index_of(name))
            .and_then(|i| self.playlists.get(i))
        {
            Some(playlist) => resolve(&playlist.maps, files, self.md5.as_ref()),
            None => Vec::new(),
        };
        if force || resolved != self.resolved {
            self.resolved = resolved;
            self.restart_round(rng);
        }
    }

    /// The playlist plays from its first (or a new random) track.
    pub fn restart_round(&mut self, rng: &mut u64) {
        self.cursor = 0;
        self.exhausted = false;
        self.order.clear();
        self.order.extend(0..self.resolved.len());
        if self.shuffle {
            shuffle_in_place(&mut self.order, rng);
        }
    }

    /// The track the menu plays next, looked at but not yet taken: the queue's first entry
    /// and the playlist's cursor stay where they are until [`commit_pick`](Self::commit_pick)
    /// (the music accepted the track) and are left alone by
    /// [`abort_pick`](Self::abort_pick) (it refused: a full ring), so a refused track is
    /// not lost. `repeat_of` is the track that just played to its end (none when the player
    /// skips); it plays again under repeat-one. `library` picks a random track of the
    /// library.
    pub fn pick(
        &mut self,
        files: &SongFiles,
        rng: &mut u64,
        repeat_of: Option<&Picked>,
        library: impl FnOnce(&mut u64) -> Option<Picked>,
    ) -> Option<Picked> {
        self.pending = Pending::Nothing;
        if self.repeat == Repeat::One
            && let Some(picked) = repeat_of
        {
            return Some(picked.clone());
        }
        while let Some(entry) = self.queue.get(0) {
            if let Some(picked) = picked_at(files, entry.at) {
                self.pending = Pending::Queue;
                return Some(picked);
            }
            // Without an audio file it never plays: dropped.
            self.queue.take_next();
            self.revision += 1;
        }
        self.peek_in_playlist(files, rng).or_else(|| library(rng))
    }

    /// The last [`pick`](Self::pick) started: its queue entry or playlist place is used up.
    pub fn commit_pick(&mut self) {
        match std::mem::replace(&mut self.pending, Pending::Nothing) {
            Pending::Nothing => {}
            Pending::Queue => {
                self.queue.take_next();
                self.revision += 1;
            }
            Pending::Playlist => self.cursor += 1,
        }
    }

    /// The last [`pick`](Self::pick) did not start: it comes up again.
    pub fn abort_pick(&mut self) {
        self.pending = Pending::Nothing;
    }

    /// The next playable map of the source playlist, not yet taken; `None` for the library,
    /// or once the playlist ran out with repeat not on "all".
    fn peek_in_playlist(&mut self, files: &SongFiles, rng: &mut u64) -> Option<Picked> {
        if self.source.is_none() || self.exhausted {
            return None;
        }
        for _ in 0..=self.resolved.len() {
            if self.cursor >= self.resolved.len() {
                if self.resolved.is_empty() || self.repeat != Repeat::All {
                    self.exhausted = true;
                    return None;
                }
                self.cursor = 0;
                if self.shuffle {
                    shuffle_in_place(&mut self.order, rng);
                }
            }
            let at = self.resolved[self.order[self.cursor]];
            if let Some(picked) = picked_at(files, at) {
                self.pending = Pending::Playlist;
                return Some(picked);
            }
            // Without an audio file it never plays: skipped.
            self.cursor += 1;
        }
        None
    }

    /// Carries out a command of the player; whether the music should move to the next track
    /// now (a playlist was played). Does no file I/O: a map added to a playlist is stored by
    /// its path, with no MD5.
    pub fn apply(
        &mut self,
        command: PlayerCommand,
        files: &SongFiles,
        rng: &mut u64,
        selected_source: Option<&str>,
    ) -> bool {
        self.revision += 1;
        self.pending = Pending::Nothing;
        match command {
            PlayerCommand::QueueAdd { set, difficulty } => {
                if let Some(entry) = entry_at(files, set, difficulty) {
                    self.queue.push_back(entry);
                }
            }
            PlayerCommand::QueuePlayNext { set, difficulty } => {
                if let Some(entry) = entry_at(files, set, difficulty) {
                    self.queue.play_next(entry);
                }
            }
            PlayerCommand::QueueRemove(i) => {
                self.queue.remove(i);
            }
            PlayerCommand::QueueMove { from, to } => {
                self.queue.move_item(from, to);
            }
            PlayerCommand::QueueShuffle => self.queue.shuffle(rng),
            PlayerCommand::QueueClear => self.queue.clear(),
            PlayerCommand::PlayPlaylist => {
                self.queue.clear();
                self.source = selected_source.map(str::to_owned);
                self.rebuild(files, rng, true);
                return self.source.is_some();
            }
            PlayerCommand::PlaylistCreate { name } => {
                self.playlists.create(&name, Vec::new());
            }
            PlayerCommand::PlaylistFromQueue { name } => {
                let maps = self
                    .queue
                    .iter()
                    .filter_map(|e| map_ref_at(files, e.at))
                    .collect();
                self.playlists.create(&name, maps);
            }
            PlayerCommand::PlaylistRename { index, name } => {
                let old = self.playlists.get(index).map(|p| p.name.clone());
                if self.playlists.rename(index, &name)
                    && old.is_some()
                    && old.as_deref() == self.source.as_deref()
                {
                    let new = self.playlists.get(index).map(|p| p.name.clone());
                    self.source = new.clone();
                    self.renamed_source = Some(new);
                }
            }
            PlayerCommand::PlaylistDelete(index) => {
                let name = self.playlists.get(index).map(|p| p.name.clone());
                if self.playlists.delete(index)
                    && name.is_some()
                    && name.as_deref() == self.source.as_deref()
                {
                    // The library plays on; the settings forget the playlist.
                    self.source = None;
                    self.renamed_source = Some(None);
                    self.rebuild(files, rng, true);
                }
            }
            PlayerCommand::PlaylistAddMap {
                index,
                set,
                difficulty,
            } => {
                if let Some(map) = map_ref_at(files, (set, difficulty)) {
                    self.playlists.add_map(index, map);
                    self.refresh_source(files, rng, index);
                }
            }
            PlayerCommand::PlaylistRemoveMap { index, map } => {
                self.playlists.remove_map(index, map);
                self.refresh_source(files, rng, index);
            }
            PlayerCommand::PlaylistMove { index, from, to } => {
                self.playlists.move_map(index, from, to);
                self.refresh_source(files, rng, index);
            }
            PlayerCommand::PlaylistCreateWith {
                name,
                set,
                difficulty,
            } => {
                let maps = map_ref_at(files, (set, difficulty)).into_iter().collect();
                self.playlists.create(&name, maps);
            }
        }
        false
    }

    /// A playlist changed: if it is the source, its maps are looked up again.
    fn refresh_source(&mut self, files: &SongFiles, rng: &mut u64, index: usize) {
        let is_source =
            self.playlists.get(index).map(|p| p.name.as_str()) == self.source.as_deref();
        if is_source {
            self.rebuild(files, rng, false);
        }
    }

    /// The new source name when a rename or a delete changed it behind the settings' back;
    /// the shell writes it to `general.menu_music_source`.
    pub fn take_source_change(&mut self) -> Option<Option<String>> {
        self.renamed_source.take()
    }
}

/// The playlist reference to the map at `at`: its path only, as hashing the file would be
/// I/O on the update thread; the MD5 is filled in when the loader knows it.
fn map_ref_at(files: &SongFiles, at: (usize, usize)) -> Option<MapRef> {
    let file = files.get(at.0)?.get(at.1)?;
    Some(MapRef::new(&file.path, None))
}

fn shuffle_in_place(order: &mut [usize], rng: &mut u64) {
    for i in (1..order.len()).rev() {
        let j = (xorshift(rng) % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
}

#[cfg(test)]
mod tests;
