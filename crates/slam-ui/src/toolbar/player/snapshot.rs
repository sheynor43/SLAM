//! The player's model as the draw side reads it (ADR-0232): built by the application on
//! the update thread only when the queue, the playlists or the settings it follows change,
//! and shared as an `Arc`, so a frame neither locks nor allocates to show it.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;

use crate::toolbar::Repeat;

/// Thumbnails the player shows at once: slot 0 is the playing track's, the rest belong to
/// the panel's visible rows (see [`queue_slot`] and [`playlist_slot`]).
pub const THUMB_SLOTS: usize = 1 + PLAYLIST_ROW_SLOTS * COLLAGE;
/// The queue rows that have a thumbnail slot, from the first row in view.
pub const QUEUE_ROW_SLOTS: usize = 8;
/// The playlist rows that have slots, from the first row in view.
pub const PLAYLIST_ROW_SLOTS: usize = 5;
/// The maps of a playlist whose thumbnails make its collage.
pub const COLLAGE: usize = 4;

/// The slot of queue row `row` when the panel shows rows from `first`.
pub const fn queue_slot(row: usize, first: usize) -> Option<usize> {
    if row >= first && row - first < QUEUE_ROW_SLOTS {
        Some(1 + row - first)
    } else {
        None
    }
}

/// The slot of the `tile`th thumbnail of playlist row `row` when the panel shows rows from
/// `first`.
pub const fn playlist_slot(row: usize, tile: usize, first: usize) -> Option<usize> {
    if row >= first && row - first < PLAYLIST_ROW_SLOTS && tile < COLLAGE {
        Some(1 + (row - first) * COLLAGE + tile)
    } else {
        None
    }
}

/// A row of the queue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueRow {
    pub title: Arc<str>,
    pub artist: Arc<str>,
    /// The title's and the artist's width in one line at the design size
    /// ([`row_text_widths`](super::row_text_widths)), for how many lines the row's texts
    /// take (ADR-0233); 0 when not measured: one line.
    pub widths: [f32; 2],
    /// Milliseconds; 0 when the library does not know it.
    pub length_ms: u32,
    /// The set in the song list, for its thumbnail.
    pub set: u32,
    /// Which of the first 64 playlists have this track: bit `k` is playlist `k`, for the
    /// check marks of the "add to playlist" menu (ADR-0234).
    pub in_playlists: u64,
}

/// The playlist the panel has open (ADR-0234): its tracks in order. Built by the
/// application when the playlist is opened and whenever the model changes after.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenPlaylist {
    /// The playlist's index in [`PlayerSnapshot::playlists`].
    pub index: u16,
    pub tracks: Vec<QueueRow>,
}

/// A playlist as the list shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaylistRow {
    pub name: Arc<str>,
    /// The name's width in one line at the design size; 0 when not measured.
    pub name_width: f32,
    pub count: u32,
    /// Minutes in all; 0 when the lengths are not known.
    pub minutes: u32,
    /// "12 songs · 24 min", localised by the application.
    pub detail: Arc<str>,
    /// The sets of the first maps the library knows, for the collage.
    pub sets: [u32; COLLAGE],
    /// How many of `sets` are real.
    pub sets_known: u8,
}

/// What the player's popup shows beyond the playing track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerSnapshot {
    /// Grows with every change the application makes to what is below.
    pub generation: u64,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The playlist the music plays from; `None` is the menu music (the library).
    pub source: Option<Arc<str>>,
    /// The tracks "Up next", first to play first.
    pub queue: Vec<QueueRow>,
    pub playlists: Vec<PlaylistRow>,
    /// The tracks of the playlist the panel shows (ADR-0234), when it shows one.
    pub open: Option<OpenPlaylist>,
    /// Which playlists have the track that plays, and the map selected on the song select
    /// (same bits as [`QueueRow::in_playlists`]).
    pub playing_in: u64,
    pub selected_in: u64,
    /// The library knows the track that plays: its row has a "+".
    pub playing: bool,
}

impl PlayerSnapshot {
    /// The tracks of the open playlist `index`, when that is the one this model carries.
    pub fn open_tracks(&self, index: u16) -> &[QueueRow] {
        match &self.open {
            Some(open) if open.index == index => &open.tracks,
            _ => &[],
        }
    }
}

/// The pictures of the player, as the draw side has them uploaded.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerArt {
    /// The playing beatmap's background in view: the cover while a thumbnail is not ready.
    pub background: Option<AtlasRegion>,
    /// Thumbnails by slot ([`THUMB_SLOTS`]).
    pub thumbs: [Option<AtlasRegion>; THUMB_SLOTS],
}

impl PlayerArt {
    /// The cover of what plays: its thumbnail, else the background.
    pub fn playing(&self) -> Option<AtlasRegion> {
        self.thumbs[0].or(self.background)
    }
}
