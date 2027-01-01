//! The shell's library thread: scans the songs folder ([`slam_library::scan`]) and
//! publishes sorted lists for the song select over an SPSC ring. It owns the folder: on a
//! command of the update thread it shows the OS folder picker, saves the choice and lists
//! the new folder (ADR-0064), with the skins next to it: their names for the update thread
//! and their dropdown for the draw thread. The update thread only pops, swaps and clones
//! `Arc`s; every list is built and freed here, off the hot paths.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use slam_input::{FolderCallback, FolderPick};

mod collections;

use crate::backgrounds::BackgroundLoader;
use crate::details::DetailsReader;
use crate::dropdown_views::DropdownViews;
use crate::stars::{StarFocus, StarSet, StarsLink};
use slam_library::scan::{
    BeatmapSetEntry, DifficultyEntry, ScanEvent, Scanner, sort_difficulties, sort_sets,
};
use slam_osu::stars::{Rating, RatingMods};
use slam_ui::song_select::{
    CollectionSet, DifficultyRow, SearchFields, SearchSource, SetRow, SongFilter, SongList,
    SongSelectStatus,
};
use slam_ui::widgets::DropdownView;

/// Lists waiting for the update thread; a newer list supersedes older ones, so a few do.
const RING: usize = 4;
/// How often a scan in progress publishes what it has found.
const PUBLISH_EVERY: Duration = Duration::from_millis(100);
/// How often new star ratings republish the list while they keep arriving: every
/// publication rebuilds the whole list, so the ratings come in bunches.
const STARS_PUBLISH_EVERY: Duration = Duration::from_secs(1);
/// How often ratings with the selected mods republish it: they answer the player's own
/// change of mods, in view first, so they show at once rather than in a bunch a second
/// later (ADR-0167).
const MOD_STARS_PUBLISH_EVERY: Duration = Duration::from_millis(50);
/// How long the library thread sleeps between polls.
const POLL: Duration = Duration::from_millis(10);
/// After this, a folder picker that has not answered no longer blocks a new one: its
/// backend may never answer (a desktop portal that restarted).
const PICK_STALE: Duration = Duration::from_secs(300);

/// A difficulty of a published list, beyond what its row shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SongFile {
    /// The `.osu` file.
    pub path: PathBuf,
    /// The approach rate of the file, without mods.
    pub approach_rate: f32,
    /// The circle size of the file, without mods.
    pub circle_size: f32,
    /// The HP drain rate of the file, without mods.
    pub drain_rate: f32,
    /// The overall difficulty of the file, without mods.
    pub overall_difficulty: f32,
    /// The background image as the file names it, relative to the set folder (ADR-0066).
    pub background: Option<String>,
    /// The audio file; `None` when the file names none (ADR-0090).
    pub audio: Option<PathBuf>,
    /// `PreviewTime` in milliseconds, -1 for none.
    pub preview_ms: i32,
}

/// The difficulties of a published list, by set and difficulty, in the list's order.
pub type SongFiles = [Box<[SongFile]>];

/// One state of the library as the update thread sees it.
pub struct Published {
    pub list: Arc<SongList>,
    /// The search buffers for `list`: the update thread passes them to the song select
    /// and hands the ones it gets back to the library thread ([`SongsLink::retire_filter`]).
    pub filter: SongFilter,
    pub files: Arc<SongFiles>,
    pub status: SongSelectStatus,
    /// The status line while scanning, formatted here: Fluent takes a lock.
    pub scanning_text: Arc<str>,
    /// The songs folder being listed, as the settings screen shows it; empty without one.
    pub folder: Arc<str>,
    /// The player chose another folder: the update thread swaps its values in and hands
    /// the box back with the old ones ([`SongsLink::retire`]).
    pub change: Option<Box<FolderChange>>,
    /// The same library published again with new details (star ratings, ADR-0135), not a
    /// new scan: the view stays where it is.
    pub refresh: bool,
    /// The collections of osu!stable's `collection.db` that match the listed difficulties
    /// (ADR-0210). The same `Arc` until the library is listed again.
    pub collections: Arc<[CollectionSet]>,
}

/// A new songs folder for the update thread's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderChange {
    pub songs: Option<PathBuf>,
    /// The folder names in its `Skins`, in the settings screen's order.
    pub skins: Vec<String>,
    /// The texts of the skin row's searchable list over them, made by the library thread;
    /// the update thread swaps them in, the old ones coming back. `None` without a
    /// localizer (tests).
    pub texts: Option<slam_ui::widgets::PickerTexts>,
}

/// The skins next to a songs folder.
pub struct SkinList {
    pub names: Vec<String>,
    /// The settings screen's skin dropdown over them, for the draw thread; `None` in tests.
    pub view: Option<DropdownView>,
    /// The texts the view and the settings screen's list share.
    pub texts: Option<slam_ui::widgets::PickerTexts>,
}

/// Formats the status line of a scan from the sets found so far.
pub type ScanningText = Box<dyn Fn(usize) -> String + Send>;

/// Commands waiting for the library thread.
const COMMANDS: usize = 4;

/// Search buffers waiting to be freed by the library thread: room for several lists between
/// two polls of the library thread.
const OLD_FILTERS: usize = 16;

/// Skin dropdowns waiting for the draw thread, and old ones waiting to be freed: room for
/// several folder changes between two polls of the library thread.
const SKIN_VIEWS: usize = 4;

/// How the star ratings are calculated (ADR-0134).
pub struct StarsConfig {
    /// The cache file; `None`: nothing is cached.
    pub cache: Option<PathBuf>,
    pub calculator: crate::stars::Calculator,
    /// The calculator's version, for the cache.
    pub version: &'static str,
}

/// What the update thread asks of the library thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Show the OS folder picker; a chosen folder is saved and listed (ADR-0064).
    PickFolder,
    /// List the songs folder again, keeping the list shown until the new one is complete,
    /// and list the skins again too (ADR-0169).
    Rescan,
    /// List only the `Skins` folder again: a skin folder came or went (ADR-0200).
    RefreshSkins,
    /// Free the old values of a change, off the update thread.
    Retire(Box<FolderChange>),
    /// Show the artists and titles in the beatmaps' own script or romanised (ADR-0315):
    /// the list is published again.
    OriginalMetadata(bool),
}

/// Shows the OS folder picker starting at a folder; the callback gets the answer.
pub type OpenFolderPicker = Box<dyn Fn(Option<&Path>, FolderCallback) + Send>;

/// How the library thread changes its folder (ADR-0064).
pub struct Folders {
    pub open: OpenFolderPicker,
    /// The songs folder of a chosen folder: a stable install's own, else the folder.
    pub resolve: fn(&Path) -> PathBuf,
    /// Saves a chosen songs folder for the next start.
    pub save: Box<dyn Fn(&Path) + Send>,
    /// Lists the skins next to a songs folder.
    pub skins: Box<dyn Fn(&Path) -> SkinList + Send>,
    /// Lays the skin dropdown out again in a new interface language.
    pub relabel: SkinRelabel,
}

/// Lays out the skin dropdown over the given skins.
pub type MakeSkinView = Box<dyn Fn(&[String]) -> Option<DropdownView> + Send>;

/// The skin dropdown in another interface language (ADR-0091): when `language` changes, the
/// skins listed last are laid out again, without listing the folder anew.
pub struct SkinRelabel {
    /// The skins the settings screen lists at start; replaced by each chosen folder's.
    pub names: Vec<String>,
    /// The interface language's generation ([`slam_ui::i18n::Localizer::generation`]).
    pub language: Box<dyn Fn() -> u64 + Send>,
    /// The dropdown over `names`; `None` in tests, without fonts.
    pub view: MakeSkinView,
}

impl SkinRelabel {
    /// Never lays out again: the language never changes.
    pub fn none() -> SkinRelabel {
        SkinRelabel {
            names: Vec::new(),
            language: Box::new(|| 0),
            view: Box::new(|_| None),
        }
    }
}

/// The update thread's end: receives published lists and sends commands.
pub struct SongsLink {
    updates: rtrb::Consumer<Published>,
    commands: rtrb::Producer<Command>,
    old_filters: rtrb::Producer<SongFilter>,
    focus: Arc<StarFocus>,
}

impl SongsLink {
    /// Tells the star thread which set is first in view and how many sets the view holds
    /// (ADR-0134). Does not allocate.
    pub fn set_focus(&self, set_key: u64, span: usize) {
        self.focus.set(set_key, span);
    }

    /// Tells the star thread and the library thread the selected mods, for the ratings
    /// shown (ADR-0151). Does not allocate.
    pub fn set_rating_mods(&self, mods: &RatingMods) {
        self.focus.set_mods(mods);
    }

    /// Tells the star thread and the library thread whether a play is on: the ratings wait
    /// for it to end (ADR-0135). Does not allocate.
    pub fn set_playing(&self, playing: bool) {
        self.focus.set_paused(playing);
    }

    /// The newest published state, if any arrived since the last call, with the newest
    /// folder change among them. Does not allocate: older states are dropped here, but the
    /// library thread still holds their lists, and older changes go back to it.
    pub fn latest(&mut self) -> Option<Published> {
        let mut latest: Option<Published> = None;
        while let Ok(mut published) = self.updates.pop() {
            if let Some(older) = latest.take() {
                self.retire_filter(older.filter);
                if let Some(older) = older.change {
                    match published.change {
                        Some(_) => self.retire(older),
                        None => published.change = Some(older),
                    }
                }
            }
            latest = Some(published);
        }
        latest
    }

    /// Asks the library thread to show the folder picker. Returns whether the command was
    /// queued. Neither blocks nor allocates.
    pub fn pick_folder(&mut self) -> bool {
        self.commands.push(Command::PickFolder).is_ok()
    }

    /// Asks the library thread to list the songs and skins folders again (ADR-0169). Returns
    /// whether the command was queued. Neither blocks nor allocates.
    pub fn rescan(&mut self) -> bool {
        self.commands.push(Command::Rescan).is_ok()
    }

    /// Asks the library thread to show the artists and titles in the beatmaps' own script,
    /// or romanised (ADR-0315). Returns whether the command was queued. Neither blocks nor
    /// allocates.
    pub fn set_original_metadata(&mut self, on: bool) -> bool {
        self.commands.push(Command::OriginalMetadata(on)).is_ok()
    }

    /// Asks the library thread to list the `Skins` folder again (ADR-0200), not the songs.
    /// Returns whether the command was queued. Neither blocks nor allocates.
    pub fn refresh_skins(&mut self) -> bool {
        self.commands.push(Command::RefreshSkins).is_ok()
    }

    /// Hands search buffers back to the library thread to free. With the command ring full
    /// they are freed here: more than sixteen lists between two polls of the library thread
    /// (10 ms) do not happen.
    pub fn retire_filter(&mut self, filter: SongFilter) {
        let _ = self.old_filters.push(filter);
    }

    /// Hands a change back with the old values swapped in, for the library thread to free.
    /// With the command ring full the change is freed here; four commands within a tick do
    /// not happen.
    pub fn retire(&mut self, change: Box<FolderChange>) {
        let _ = self.commands.push(Command::Retire(change));
    }
}

/// The library thread; stops and joins on drop.
pub struct LibraryThread {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for LibraryThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A link and the end that feeds it: the library thread's, or a test's.
pub fn link() -> (rtrb::Producer<Published>, SongsLink) {
    let (producer, link, _) = link_with_commands();
    (producer, link)
}

/// A link, the end that feeds it and the end that reads its commands.
pub fn link_with_commands() -> (
    rtrb::Producer<Published>,
    SongsLink,
    rtrb::Consumer<Command>,
) {
    let (producer, link, commands, _) = link_with_ends(Arc::default());
    (producer, link, commands)
}

/// A link, the end that feeds it, the end that reads its commands and the end that receives
/// the search buffers it hands back.
fn link_with_ends(
    focus: Arc<StarFocus>,
) -> (
    rtrb::Producer<Published>,
    SongsLink,
    rtrb::Consumer<Command>,
    rtrb::Consumer<SongFilter>,
) {
    let (producer, updates) = rtrb::RingBuffer::new(RING);
    let (commands, consumer) = rtrb::RingBuffer::new(COMMANDS);
    let (old_filters, old_filters_rx) = rtrb::RingBuffer::new(OLD_FILTERS);
    (
        producer,
        SongsLink {
            updates,
            commands,
            old_filters,
            focus,
        },
        consumer,
        old_filters_rx,
    )
}

/// Starts the library thread, named `slam-library`, listing `root` if given; `folders`
/// changes the folder on request, `scanning_text` formats the status line as sets are
/// found, `backgrounds` loads the song select's backgrounds (ADR-0066) and `details` reads
/// the selected difficulty's statistics (ADR-0067). With `stars` the star ratings are
/// calculated after each scan (ADR-0134).
pub fn spawn(
    root: Option<PathBuf>,
    folders: Folders,
    scanning_text: ScanningText,
    backgrounds: Option<BackgroundLoader>,
    details: Option<DetailsReader>,
    stars: Option<StarsConfig>,
) -> std::io::Result<(SongsLink, DropdownViews, LibraryThread)> {
    spawn_with(
        root,
        folders,
        scanning_text,
        backgrounds,
        details,
        stars,
        false,
    )
}

/// [`spawn`] with the play flag already set when `playing`: no rating is calculated
/// before the first [`SongsLink::set_playing`].
fn spawn_with(
    root: Option<PathBuf>,
    folders: Folders,
    scanning_text: ScanningText,
    backgrounds: Option<BackgroundLoader>,
    details: Option<DetailsReader>,
    stars: Option<StarsConfig>,
    playing: bool,
) -> std::io::Result<(SongsLink, DropdownViews, LibraryThread)> {
    let focus = Arc::<StarFocus>::default();
    focus.set_paused(playing);
    let (producer, link, commands, old_filters) = link_with_ends(Arc::clone(&focus));
    let paused = Arc::clone(&focus);
    let stars = match stars {
        Some(config) => {
            match StarsLink::spawn(config.cache, config.calculator, config.version, focus) {
                Ok(link) => Some(link),
                Err(e) => {
                    tracing::warn!("stars: cannot start the thread: {e}");
                    None
                }
            }
        }
        None => None,
    };
    let (views_tx, views) = rtrb::RingBuffer::new(SKIN_VIEWS);
    let (old, old_rx) = rtrb::RingBuffer::new(SKIN_VIEWS);
    let ends = Ends {
        published: producer,
        commands,
        views: views_tx,
        old_views: old_rx,
        old_filters,
        backgrounds,
        details,
        stars,
        playing: paused,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("slam-library".to_owned())
        .spawn(move || run(root, folders, ends, &flag, &scanning_text))?;
    Ok((
        link,
        DropdownViews { views, old },
        LibraryThread {
            stop,
            thread: Some(thread),
        },
    ))
}

/// The song select's identity of a set: stable while the folder stays where it is. Lives
/// only in this process: `DefaultHasher` may change between Rust versions, so it is never
/// stored.
pub(crate) fn set_key(dir: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    dir.hash(&mut hasher);
    hasher.finish()
}

/// The published form of a scanned difficulty: its search fields lowercased (ADR-0099).
fn difficulty_row(
    d: &DifficultyEntry,
    rating: Option<Rating>,
    nomod: Option<Rating>,
) -> DifficultyRow {
    let m = &d.metadata;
    DifficultyRow {
        version: d.version.clone(),
        source: m.source.clone(),
        search: SearchFields::new(SearchSource {
            difficulty: &d.version,
            creator: &m.creator,
            artist: &m.artist,
            artist_unicode: &m.artist_unicode,
            title: &m.title,
            title_unicode: &m.title_unicode,
            source: &m.source,
            tags: &m.tags,
        }),
        approach_rate: d.approach_rate,
        circle_size: d.circle_size,
        overall_difficulty: d.overall_difficulty,
        drain_rate: d.hp,
        beatmap_id: m.beatmap_id,
        beatmap_set_id: m.beatmap_set_id,
        key: difficulty_key(&d.path),
        stars: rating.map(|r| r.stars),
        pp: rating.map(|r| r.pp),
        nomod_stars: nomod.map(|r| r.stars),
    }
}

/// The identity of a difficulty in the published list: never 0, which means none. Lives
/// only in this process, like [`set_key`].
fn difficulty_key(path: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish() | 1
}

/// The ratings known so far, by difficulty file.
pub type StarMap = HashMap<PathBuf, Rating>;

/// Builds the published form of sorted `sets`, without star ratings.
pub fn publish(
    sets: &[BeatmapSetEntry],
    status: SongSelectStatus,
    scanning_text: Arc<str>,
) -> Published {
    publish_with_stars(sets, &StarMap::new(), None, false, status, scanning_text)
}

/// The shown and the romanised text of a romanised `text` with its original `unicode`:
/// the original where `original` asks for it and the beatmap has it (ADR-0315).
fn shown_text(text: &str, unicode: &str, original: bool) -> (String, String) {
    if original && !unicode.trim().is_empty() && unicode != text {
        (unicode.to_owned(), text.to_owned())
    } else {
        (text.to_owned(), String::new())
    }
}

/// Builds the published form of sorted `sets` with the nomod ratings in `stars`, or those
/// in `modded` (the selected mods' ratings) where it has them (ADR-0151). With `original`,
/// the sets show their artist and title in the beatmap's own script (ADR-0315).
pub fn publish_with_stars(
    sets: &[BeatmapSetEntry],
    stars: &StarMap,
    modded: Option<&StarMap>,
    original: bool,
    status: SongSelectStatus,
    scanning_text: Arc<str>,
) -> Published {
    let list = SongList {
        sets: sets
            .iter()
            .map(|set| {
                let (artist, artist_romanised) =
                    shown_text(&set.artist, &set.artist_unicode, original);
                let (title, title_romanised) = shown_text(&set.title, &set.title_unicode, original);
                SetRow {
                    key: set_key(&set.dir),
                    artist,
                    title,
                    creator: set.creator.clone(),
                    artist_romanised,
                    title_romanised,
                    // The best local rank of the set: the scores are read per difficulty on the
                    // library thread, so the set's best is not known here yet (ADR-0210).
                    best_rank: [0; 2],
                    difficulties: set
                        .difficulties
                        .iter()
                        .map(|d| {
                            let rating = match modded {
                                Some(modded) => modded.get(&d.path).or_else(|| stars.get(&d.path)),
                                None => stars.get(&d.path),
                            };
                            difficulty_row(d, rating.copied(), stars.get(&d.path).copied())
                        })
                        .collect(),
                }
            })
            .collect(),
    };
    let files = sets
        .iter()
        .map(|set| {
            set.difficulties
                .iter()
                .map(|d| SongFile {
                    path: d.path.clone(),
                    approach_rate: d.approach_rate,
                    circle_size: d.circle_size,
                    drain_rate: d.hp,
                    overall_difficulty: d.overall_difficulty,
                    background: d.background.clone(),
                    audio: (!d.audio.is_empty())
                        .then(|| d.path.parent().map(|dir| dir.join(&d.audio)))
                        .flatten(),
                    preview_ms: d.preview_time,
                })
                .collect()
        })
        .collect();
    Published {
        filter: SongFilter::for_list(&list),
        list: Arc::new(list),
        files,
        status,
        scanning_text,
        folder: Arc::from(""),
        change: None,
        refresh: false,
        collections: Arc::default(),
    }
}

/// The library thread's state between polls.
struct Library {
    folders: Folders,
    /// The songs folder being listed, `None` until one is given or chosen.
    root: Option<PathBuf>,
    scanner: Option<Scanner>,
    sets: Vec<BeatmapSetEntry>,
    status: SongSelectStatus,
    /// The folder as the settings screen shows it; empty without one.
    folder_text: Arc<str>,
    /// Folder texts replaced while the update thread may still hold them.
    retired_folders: Vec<Arc<str>>,
    /// A chosen folder not published yet.
    change: Option<Box<FolderChange>>,
    /// Its skin dropdown, not sent to the draw thread yet.
    skin_view: Option<DropdownView>,
    /// The interface language the skin dropdown was last laid out in.
    language_seen: u64,
    /// Answers of the folder picker, from whichever thread the OS answers on.
    picks: (Sender<FolderPick>, Receiver<FolderPick>),
    /// When the open folder picker was asked for: further requests are ignored until it
    /// answers, or until [`PICK_STALE`] passes in case it never does.
    picking: Option<Instant>,
    dirty: bool,
    /// The sets show their artist and title in the beatmaps' own script (ADR-0315).
    original_metadata: bool,
    /// The star ratings that arrived, by file; the sets are sorted by them when published.
    star_map: StarMap,
    /// The ratings with the selected mods that arrived, by file (ADR-0151).
    mod_map: StarMap,
    /// [`RatingMods::key`] of the mods `mod_map` is for.
    mods_key: [u64; 4],
    /// Ratings arrived that the published list does not show yet.
    stars_pending: bool,
    /// Ratings with the selected mods came since the last publication.
    mod_stars_pending: bool,
    /// The folder changed: the star run for the old one is to be dropped.
    cancel_stars: bool,
    /// The sets of a rescan so far: the list in `sets` stays shown until the scan is done,
    /// so the selection survives (ADR-0169).
    rescan: Option<Vec<BeatmapSetEntry>>,
    /// The collections matched to `sets` when the last scan finished.
    collections: Arc<[CollectionSet]>,
}

impl Library {
    fn new(root: Option<PathBuf>, folders: Folders) -> Library {
        let language_seen = (folders.relabel.language)();
        let mut library = Library {
            folders,
            root: None,
            scanner: None,
            sets: Vec::new(),
            status: SongSelectStatus::NoFolder,
            folder_text: Arc::from(""),
            retired_folders: Vec::new(),
            change: None,
            skin_view: None,
            language_seen,
            picks: channel(),
            picking: None,
            dirty: true,
            original_metadata: false,
            star_map: StarMap::new(),
            mod_map: StarMap::new(),
            mods_key: RatingMods::NONE.key(),
            stars_pending: false,
            mod_stars_pending: false,
            cancel_stars: false,
            rescan: None,
            collections: Arc::default(),
        };
        if let Some(root) = root {
            library.scan(root);
        }
        library
    }

    /// Starts listing `root` from scratch; a scan of the previous folder is cancelled.
    fn scan(&mut self, root: PathBuf) {
        self.rescan = None;
        self.scanner = match Scanner::spawn(root.clone()) {
            Ok(scanner) => Some(scanner),
            Err(e) => {
                tracing::warn!("songs scan: {e}");
                None
            }
        };
        self.status = match self.scanner {
            Some(_) => SongSelectStatus::Scanning { sets: 0 },
            None => SongSelectStatus::Failed,
        };
        self.sets.clear();
        self.collections = Arc::default();
        self.star_map.clear();
        self.mod_map.clear();
        self.stars_pending = false;
        self.cancel_stars = true;
        let old = std::mem::replace(&mut self.folder_text, Arc::from(root.display().to_string()));
        self.retired_folders.push(old);
        self.root = Some(root);
        self.dirty = true;
    }

    /// Lists the folder again without clearing the shown list: the new sets collect on the
    /// side and replace it when the scan is done, and the skins are listed again with them.
    /// While the first scan is still running it simply starts over.
    fn rescan(&mut self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if matches!(self.status, SongSelectStatus::Scanning { .. }) || self.sets.is_empty() {
            self.scan(root);
            return;
        }
        match Scanner::spawn(root) {
            Ok(scanner) => {
                self.scanner = Some(scanner);
                self.rescan = Some(Vec::new());
            }
            Err(e) => tracing::warn!("songs rescan: {e}"),
        }
    }

    /// Reads the folder's `collection.db` and matches it to the sets: once per finished scan,
    /// on this thread.
    fn load_collections(&mut self) {
        let found = self
            .root
            .as_deref()
            .and_then(collections::read)
            .map(|db| collections::match_sets(&db, &self.sets))
            .unwrap_or_default();
        self.collections = found.into();
    }

    /// Lists the skins next to the folder again, for the update thread's settings and the
    /// draw thread's dropdown.
    fn refresh_skins(&mut self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let skins = (self.folders.skins)(&root);
        self.folders.relabel.names.clone_from(&skins.names);
        self.change = Some(Box::new(FolderChange {
            songs: Some(root),
            skins: skins.names,
            texts: skins.texts,
        }));
        self.skin_view = skins.view;
    }

    /// Opens the folder picker, unless one is open.
    fn pick_folder(&mut self) {
        if self.picking.is_some_and(|at| at.elapsed() < PICK_STALE) {
            tracing::info!("songs: a folder picker is already open");
            return;
        }
        self.picking = Some(Instant::now());
        let answers = self.picks.0.clone();
        (self.folders.open)(
            self.root.as_deref(),
            Box::new(move |pick| {
                // The library thread is gone when the window closes: nobody to tell.
                let _ = answers.send(pick);
            }),
        );
    }

    /// Takes the picker's answer, if it came: a chosen folder is saved and listed.
    fn receive_pick(&mut self) {
        let Ok(pick) = self.picks.1.try_recv() else {
            return;
        };
        self.picking = None;
        match pick {
            // Every backend answers with an absolute path; anything else is not saved.
            FolderPick::Chosen(folder) if !folder.is_absolute() => {
                tracing::warn!("songs: ignoring the picked folder {}", folder.display());
            }
            FolderPick::Chosen(folder) => {
                let songs = (self.folders.resolve)(&folder);
                tracing::info!("songs: folder {}", songs.display());
                (self.folders.save)(&songs);
                let skins = (self.folders.skins)(&songs);
                self.folders.relabel.names.clone_from(&skins.names);
                self.change = Some(Box::new(FolderChange {
                    songs: Some(songs.clone()),
                    skins: skins.names,
                    texts: skins.texts,
                }));
                self.skin_view = skins.view;
                self.scan(songs);
            }
            FolderPick::Cancelled => {}
            FolderPick::Failed(e) => tracing::warn!("songs: no folder picker: {e}"),
        }
    }

    /// Lays the skin dropdown out again if the interface language changed; it replaces one
    /// not sent yet, which has the same skins.
    fn relabel_skins(&mut self) {
        let language = (self.folders.relabel.language)();
        if language == self.language_seen {
            return;
        }
        self.language_seen = language;
        if let Some(view) = (self.folders.relabel.view)(&self.folders.relabel.names) {
            self.skin_view = Some(view);
        }
    }

    /// Hands the sets to the star thread, the sets in the order the list shows them.
    fn start_stars(&self, stars: &mut StarsLink) {
        let sets = self
            .sets
            .iter()
            .map(|set| StarSet {
                key: set_key(&set.dir),
                files: set.difficulties.iter().map(|d| d.path.clone()).collect(),
            })
            .collect();
        stars.start(sets);
    }

    /// Follows the selected mods (ADR-0151). From one set of mods to another the ratings
    /// with the old ones stay until the new ones replace them, so stepping the speed does
    /// not flash the nomod ratings (ADR-0167); picking mods first or dropping them all
    /// starts from the nomod ones.
    fn follow_mods(&mut self, mods: &RatingMods) {
        let key = mods.key();
        if key != self.mods_key {
            let none = RatingMods::NONE.key();
            if self.mods_key == none || key == none {
                self.mod_map.clear();
            }
            self.mods_key = key;
            self.stars_pending = true;
            // The player changed the mods: what the list shows changes now.
            self.mod_stars_pending = true;
        }
    }

    /// Takes the ratings the star thread finished; they show with the next publication.
    /// Ratings with mods other than the selected ones are dropped.
    /// `focus` gives the selected mods: the worker may have seen newer ones than
    /// [`Library::follow_mods`] did, so a batch for other mods looks again before it is
    /// dropped (the worker read them before the push, which the pop synchronises with).
    fn receive_stars(&mut self, stars: &mut StarsLink, focus: &StarFocus) {
        let mut any = false;
        let mut newer: Option<RatingMods> = None;
        let library = self;
        stars.poll(|path, value, mods| {
            any = true;
            match mods {
                None => {
                    library.star_map.insert(path, value);
                }
                Some(key) => {
                    if key != library.mods_key {
                        let now = *newer.get_or_insert_with(|| focus.mods());
                        library.follow_mods(&now);
                    }
                    if key == library.mods_key {
                        library.mod_map.insert(path, value);
                        library.mod_stars_pending = true;
                    }
                }
            }
        });
        if any {
            library.stars_pending = true;
        }
    }

    /// The ratings with the selected mods, when mods are selected.
    fn shown_mods(&self) -> Option<&StarMap> {
        (self.mods_key != RatingMods::NONE.key()).then_some(&self.mod_map)
    }

    /// Sorts every set's difficulties by the ratings known (ADR-0134).
    fn sort_by_stars(&mut self) {
        let map = &self.star_map;
        for set in &mut self.sets {
            sort_difficulties(&mut set.difficulties, |d| map.get(&d.path).map(|r| r.stars));
        }
    }

    /// Takes what the scanner found since the last poll.
    fn receive_scan(&mut self) -> bool {
        let mut finished = false;
        let mut skins_due = false;
        let mut collections_due = false;
        let Some(scanner) = &self.scanner else {
            return false;
        };
        while (self.rescan.is_some() || matches!(self.status, SongSelectStatus::Scanning { .. }))
            && let Some(event) = scanner.try_recv()
        {
            match event {
                ScanEvent::Batch(batch) => {
                    if let Some(found) = &mut self.rescan {
                        found.extend(batch);
                    } else {
                        self.sets.extend(batch);
                        self.status = SongSelectStatus::Scanning {
                            sets: self.sets.len(),
                        };
                    }
                }
                ScanEvent::Done(summary) => {
                    tracing::info!(
                        "songs: {} sets, {} difficulties, {} skipped in {:?}",
                        summary.sets,
                        summary.difficulties,
                        summary.skipped_files,
                        summary.elapsed
                    );
                    if let Some(found) = self.rescan.take() {
                        self.sets = found;
                        skins_due = true;
                    }
                    self.status = SongSelectStatus::Ready;
                    collections_due = true;
                    finished = true;
                }
                ScanEvent::Failed(e) => {
                    tracing::warn!("songs scan: {e}");
                    // A failed rescan keeps the list that was shown.
                    if self.rescan.take().is_none() {
                        self.status = SongSelectStatus::Failed;
                    }
                }
            }
            self.dirty = true;
        }
        if collections_due {
            self.load_collections();
        }
        if skins_due {
            self.refresh_skins();
        }
        finished
    }
}

/// The library thread's ends of its rings.
struct Ends {
    published: rtrb::Producer<Published>,
    commands: rtrb::Consumer<Command>,
    views: rtrb::Producer<DropdownView>,
    old_views: rtrb::Consumer<DropdownView>,
    old_filters: rtrb::Consumer<SongFilter>,
    backgrounds: Option<BackgroundLoader>,
    details: Option<DetailsReader>,
    stars: Option<StarsLink>,
    /// Set while a play is on: no list is published for ratings then (ADR-0135).
    playing: Arc<StarFocus>,
}

fn run(
    root: Option<PathBuf>,
    folders: Folders,
    mut ends: Ends,
    stop: &AtomicBool,
    scanning_text: &ScanningText,
) {
    let mut library = Library::new(root, folders);
    let mut last_publish: Option<Instant> = None;
    // Everything published, until only this thread holds it.
    // Each kept on its own: an `Arc` shared between publications (the empty text) must not
    // keep the others.
    let mut retired_lists: Vec<Arc<SongList>> = Vec::new();
    let mut retired_files: Vec<Arc<SongFiles>> = Vec::new();
    let mut retired_texts: Vec<Arc<str>> = Vec::new();
    // Held for the thread's life: never freed elsewhere.
    let no_text: Arc<str> = Arc::from("");
    while !stop.load(Ordering::Relaxed) {
        while let Ok(command) = ends.commands.pop() {
            match command {
                Command::PickFolder => library.pick_folder(),
                Command::Rescan => library.rescan(),
                Command::RefreshSkins => library.refresh_skins(),
                Command::Retire(old) => drop(old),
                Command::OriginalMetadata(on) => {
                    if library.original_metadata != on {
                        library.original_metadata = on;
                        library.dirty = true;
                    }
                }
            }
        }
        while let Ok(old) = ends.old_views.pop() {
            drop(old);
        }
        while let Ok(old) = ends.old_filters.pop() {
            drop(old);
        }
        library.receive_pick();
        library.relabel_skins();
        if let Some(backgrounds) = &mut ends.backgrounds {
            backgrounds.poll();
        }
        if let Some(details) = &mut ends.details {
            details.poll();
        }
        // The dropdown follows the change it belongs to, so the draw thread does not show
        // the new skins with the old choice.
        if library.change.is_none()
            && let Some(view) = library.skin_view.take()
            && let Err(rtrb::PushError::Full(view)) = ends.views.push(view)
        {
            library.skin_view = Some(view);
        }
        if std::mem::take(&mut library.cancel_stars)
            && let Some(stars) = &mut ends.stars
        {
            stars.cancel();
        }
        if library.receive_scan()
            && let Some(stars) = &mut ends.stars
        {
            library.start_stars(stars);
        }
        if let Some(stars) = &mut ends.stars {
            library.follow_mods(&ends.playing.mods());
            library.receive_stars(stars, &ends.playing);
        }
        // Ratings republish the list, but not every time a few arrive, and not in a play.
        let every = if library.mod_stars_pending {
            MOD_STARS_PUBLISH_EVERY
        } else {
            STARS_PUBLISH_EVERY
        };
        let stars_due = library.stars_pending
            && !ends.playing.paused()
            && last_publish.is_none_or(|at| at.elapsed() >= every);
        let scanning = matches!(library.status, SongSelectStatus::Scanning { .. });
        let due = !scanning || last_publish.is_none_or(|at| at.elapsed() >= PUBLISH_EVERY);
        // Skins listed again on their own (ADR-0200) go out with the same library, not in a
        // play: the update thread filters the whole list again.
        let skins_due = library.change.is_some() && !ends.playing.paused();
        if (library.dirty || stars_due || skins_due) && due && ends.published.slots() > 0 {
            sort_sets(&mut library.sets);
            library.sort_by_stars();
            let text = match library.status {
                SongSelectStatus::Scanning { sets } => Arc::from(scanning_text(sets)),
                _ => Arc::clone(&no_text),
            };
            let mut published = publish_with_stars(
                &library.sets,
                &library.star_map,
                library.shown_mods(),
                library.original_metadata,
                library.status,
                text,
            );
            published.folder = Arc::clone(&library.folder_text);
            published.change = library.change.take();
            published.collections = Arc::clone(&library.collections);
            // Only ratings are new: the view of the list stays (ADR-0135).
            published.refresh = !library.dirty;
            library.stars_pending = false;
            library.mod_stars_pending = false;
            retired_lists.push(Arc::clone(&published.list));
            retired_files.push(Arc::clone(&published.files));
            if !Arc::ptr_eq(&published.scanning_text, &no_text) {
                retired_texts.push(Arc::clone(&published.scanning_text));
            }
            // A slot is free and this thread is the only producer.
            let _ = ends.published.push(published);
            library.dirty = false;
            last_publish = Some(Instant::now());
        }
        retired_lists.retain(|list| Arc::strong_count(list) > 1);
        retired_files.retain(|files| Arc::strong_count(files) > 1);
        retired_texts.retain(|text| Arc::strong_count(text) > 1);
        library
            .retired_folders
            .retain(|text| Arc::strong_count(text) > 1);
        std::thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_library::scan::DifficultyMetadata;
    use slam_ui::song_select::Field;
    use std::sync::atomic::AtomicUsize;

    fn set(dir: &str, versions: &[&str]) -> BeatmapSetEntry {
        BeatmapSetEntry {
            dir: PathBuf::from(dir),
            artist: format!("{dir} artist"),
            title: format!("{dir} title"),
            creator: "mapper".to_owned(),
            artist_unicode: String::new(),
            title_unicode: String::new(),
            source: String::new(),
            tags: String::new(),
            difficulties: versions
                .iter()
                .map(|v| DifficultyEntry {
                    path: PathBuf::from(dir).join(format!("{v}.osu")),
                    version: (*v).to_owned(),
                    overall_difficulty: 5.0,
                    approach_rate: 5.0,
                    circle_size: 4.0,
                    hp: 5.0,
                    background: None,
                    audio: String::new(),
                    preview_time: -1,
                    md5: [0; 16],
                    metadata: DifficultyMetadata {
                        artist: format!("{dir} artist"),
                        title: format!("{dir} title"),
                        creator: "mapper".to_owned(),
                        beatmap_id: -1,
                        beatmap_set_id: -1,
                        ..DifficultyMetadata::default()
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn published_rows_and_files_line_up() {
        let sets = [set("a", &["Easy", "Hard"]), set("b", &["Insane"])];
        let published = publish(&sets, SongSelectStatus::Ready, Arc::from(""));
        let list = &published.list;
        assert_eq!(list.sets.len(), 2);
        assert_eq!(list.sets[0].title, "a title");
        assert_eq!(list.sets[0].difficulties[1].version, "Hard");
        assert_eq!(
            published.files[0][1].path,
            PathBuf::from("a").join("Hard.osu")
        );
        assert_eq!(
            published.files[1][0].path,
            PathBuf::from("b").join("Insane.osu")
        );
        assert_eq!(published.files[1][0].approach_rate, 5.0);
        assert_eq!(published.status, SongSelectStatus::Ready);
    }

    #[test]
    fn original_metadata_shows_the_beatmaps_own_script_and_keeps_the_romanised_for_sorting() {
        let mut entry = set("a", &["Hard"]);
        entry.title = "Senbonzakura".to_owned();
        entry.title_unicode = "\u{5343}\u{672c}\u{685c}".to_owned();
        entry.artist = "Kurousa-P".to_owned();
        // No original artist: the romanised one is shown either way.
        entry.artist_unicode = String::new();
        let sets = [entry];
        let romanised = publish_with_stars(
            &sets,
            &StarMap::new(),
            None,
            false,
            SongSelectStatus::Ready,
            Arc::from(""),
        );
        let row = &romanised.list.sets[0];
        assert_eq!(
            (row.title.as_str(), row.artist.as_str()),
            ("Senbonzakura", "Kurousa-P")
        );
        assert_eq!(
            (row.sort_title(), row.sort_artist()),
            ("Senbonzakura", "Kurousa-P")
        );
        let original = publish_with_stars(
            &sets,
            &StarMap::new(),
            None,
            true,
            SongSelectStatus::Ready,
            Arc::from(""),
        );
        let row = &original.list.sets[0];
        assert_eq!(row.title, "\u{5343}\u{672c}\u{685c}");
        assert_eq!(row.artist, "Kurousa-P");
        // Sorted and grouped by the romanised title, like lazer.
        assert_eq!(
            (row.sort_title(), row.sort_artist()),
            ("Senbonzakura", "Kurousa-P")
        );
    }

    #[test]
    fn published_rows_carry_lowercased_search_text() {
        let mut entry = set("a", &["Hard Mode", "Guest"]);
        let guest = &mut entry.difficulties[1];
        guest.metadata.creator = "Guest Mapper".to_owned();
        guest.metadata.artist_unicode = "\u{418}\u{43c}\u{44f}".to_owned();
        guest.metadata.source = "Some Game".to_owned();
        guest.metadata.tags = "Tag One".to_owned();
        guest.metadata.beatmap_id = 7;
        guest.metadata.beatmap_set_id = 3;
        guest.approach_rate = 9.5;
        let published = publish(&[entry], SongSelectStatus::Ready, Arc::from(""));
        let [hard, guest] = &published.list.sets[0].difficulties[..] else {
            panic!("two difficulties");
        };
        // Each difficulty has its own fields (ADR-0099).
        assert_eq!(hard.search.get(Field::Difficulty), "hard mode");
        assert_eq!(hard.search.get(Field::Creator), "mapper");
        assert_eq!(hard.search.get(Field::Source), "");
        assert_eq!(guest.search.get(Field::Creator), "guest mapper");
        assert_eq!(guest.search.get(Field::Artist), "a artist");
        assert_eq!(
            guest.search.get(Field::ArtistUnicode),
            "\u{438}\u{43c}\u{44f}"
        );
        assert_eq!(guest.search.get(Field::Title), "a title");
        assert_eq!(guest.search.get(Field::Source), "some game");
        assert_eq!(guest.search.get(Field::Tags), "tag one");
        assert_eq!((guest.beatmap_id, guest.beatmap_set_id), (7, 3));
        assert_eq!(guest.approach_rate, 9.5);
        // The buffers are made for the list, off the update thread.
        assert_eq!(published.filter.set_count(), 1);
        assert_eq!(published.filter.set_index(0), Some(0));
    }

    #[test]
    fn retired_search_buffers_reach_the_library_thread() {
        let (mut producer, mut link, _, mut old_filters) = link_with_ends(Arc::default());
        let first = publish(&[set("a", &["x"])], SongSelectStatus::Ready, Arc::from(""));
        let second = publish(&[set("b", &["y"])], SongSelectStatus::Ready, Arc::from(""));
        producer.push(first).ok().unwrap();
        producer.push(second).ok().unwrap();
        // The older publication is dropped by `latest`: its buffers go back.
        let latest = link.latest().unwrap();
        assert_eq!(old_filters.pop().unwrap().set_count(), 1);
        assert!(old_filters.pop().is_err());
        link.retire_filter(latest.filter);
        assert!(old_filters.pop().is_ok());
    }

    #[test]
    fn keys_follow_the_folder_not_the_position() {
        let a = publish(
            &[set("a", &["x"]), set("b", &["y"])],
            SongSelectStatus::Ready,
            Arc::from(""),
        );
        let b = publish(
            &[set("b", &["y"]), set("a", &["x"])],
            SongSelectStatus::Ready,
            Arc::from(""),
        );
        assert_eq!(a.list.sets[0].key, b.list.sets[1].key);
        assert_ne!(a.list.sets[0].key, a.list.sets[1].key);
    }

    fn no_skins() -> Box<dyn Fn(&Path) -> SkinList + Send> {
        Box::new(|_| SkinList {
            names: Vec::new(),
            view: None,
            texts: None,
        })
    }

    /// Folders whose picker always fails and whose saves go nowhere.
    fn no_folders() -> Folders {
        Folders {
            open: Box::new(|_, done| done(FolderPick::Failed("no picker".to_owned()))),
            resolve: Path::to_path_buf,
            save: Box::new(|_| {}),
            skins: no_skins(),
            relabel: SkinRelabel::none(),
        }
    }

    /// Writes a set folder `dir` under `root` with one difficulty by `artist`.
    fn write_set(root: &Path, dir: &str, artist: &str) {
        let path = root.join(dir);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("map.osu"),
            format!(
                "osu file format v14\n\n[General]\nMode: 0\n\n[Metadata]\nTitle:T\n\
                 Artist:{artist}\nCreator:C\nVersion:Normal\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn without_a_folder_a_picked_one_is_resolved_saved_and_listed() {
        let root = TempDir(
            std::env::temp_dir().join(format!("slam-app-songs-pick-{}", std::process::id())),
        );
        let songs = root.0.join("Songs");
        write_set(&songs, "1 set", "Picked");
        let (saved_tx, saved_rx) = std::sync::mpsc::channel();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let chosen = root.0.clone();
        let folders = Folders {
            open: Box::new(move |start, done| {
                started_tx.send(start.map(Path::to_path_buf)).unwrap();
                done(FolderPick::Chosen(chosen.clone()));
            }),
            // Stands in for the stable install lookup.
            resolve: |folder| folder.join("Songs"),
            save: Box::new(move |path| saved_tx.send(path.to_path_buf()).unwrap()),
            skins: Box::new(|songs| SkinList {
                names: vec![format!("skin of {}", songs.display())],
                view: None,
                texts: None,
            }),
            relabel: SkinRelabel::none(),
        };
        let (mut link, _views, _thread) = spawn(
            None,
            folders,
            Box::new(|n| format!("{n} sets")),
            None,
            None,
            None,
        )
        .unwrap();
        let first = wait_for(&mut link, |_| true);
        assert_eq!(first.status, SongSelectStatus::NoFolder);
        assert_eq!(&*first.folder, "");
        assert!(first.change.is_none());

        assert!(link.pick_folder());
        // The change comes once, with the first publication of the new folder.
        let mut published = wait_for(&mut link, |p| p.change.is_some());
        let change = published.change.take().unwrap();
        assert_eq!(change.songs.as_deref(), Some(songs.as_path()));
        assert_eq!(change.skins, [format!("skin of {}", songs.display())]);
        link.retire(change);
        if published.status != SongSelectStatus::Ready {
            published = wait_for(&mut link, |p| p.status == SongSelectStatus::Ready);
            assert!(published.change.is_none());
        }
        assert_eq!(published.list.sets[0].artist, "Picked");
        assert_eq!(&*published.folder, songs.display().to_string());
        assert_eq!(started_rx.try_recv().unwrap(), None);
        assert_eq!(saved_rx.try_recv().unwrap(), songs);

        // The next picker starts at the folder being listed.
        assert!(link.pick_folder());
        let deadline = Instant::now() + Duration::from_secs(10);
        let start = loop {
            if let Ok(start) = started_rx.try_recv() {
                break start;
            }
            assert!(Instant::now() < deadline, "the picker was not opened again");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(start, Some(songs));
    }

    /// Folders whose picker answers `pick` at once and whose saves are counted.
    fn answering(pick: FolderPick, saves: Arc<std::sync::atomic::AtomicUsize>) -> Folders {
        Folders {
            open: Box::new(move |_, done| done(pick.clone())),
            resolve: Path::to_path_buf,
            save: Box::new(move |_| {
                saves.fetch_add(1, Ordering::Relaxed);
            }),
            skins: no_skins(),
            relabel: SkinRelabel::none(),
        }
    }

    fn dropdown(options: usize) -> DropdownView {
        let names: Vec<String> = (0..options).map(|i| i.to_string()).collect();
        DropdownView::new(
            Arc::new(slam_text::FontRegistry::with_builtin()),
            slam_ui::theme::Theme::default(),
            &names,
        )
    }

    fn skin_views() -> (
        rtrb::Producer<DropdownView>,
        DropdownViews,
        rtrb::Consumer<DropdownView>,
    ) {
        let (producer, views) = rtrb::RingBuffer::new(SKIN_VIEWS);
        let (old, returned) = rtrb::RingBuffer::new(SKIN_VIEWS);
        (producer, DropdownViews { views, old }, returned)
    }

    #[test]
    fn skin_views_take_the_newest_and_give_back_the_older() {
        let (mut producer, mut views, mut returned) = skin_views();
        assert!(views.take().is_none());
        for options in [1, 2, 3] {
            producer.push(dropdown(options)).ok().unwrap();
        }
        let newest = views.take().unwrap();
        assert!(format!("{newest:?}").contains("options: 3"));
        for options in ["options: 1", "options: 2"] {
            let old = returned.pop().unwrap();
            assert!(format!("{old:?}").contains(options));
        }
        assert!(returned.pop().is_err());
        assert!(views.take().is_none());
        views.give_back(newest);
        assert!(returned.pop().is_ok());
    }

    #[test]
    fn latest_keeps_a_change_of_an_older_publication() {
        let (mut producer, mut link, mut commands) = link_with_commands();
        let change = |songs: &str| {
            Some(Box::new(FolderChange {
                songs: Some(PathBuf::from(songs)),
                skins: Vec::new(),
                texts: None,
            }))
        };
        let mut first = publish(&[], SongSelectStatus::Scanning { sets: 0 }, Arc::from(""));
        first.change = change("/a");
        producer.push(first).ok().unwrap();
        producer
            .push(publish(&[], SongSelectStatus::Ready, Arc::from("")))
            .ok()
            .unwrap();
        let latest = link.latest().unwrap();
        assert_eq!(latest.status, SongSelectStatus::Ready);
        assert_eq!(latest.change, change("/a"));

        // Of two changes the newer wins; the older goes back to be freed.
        let mut first = publish(&[], SongSelectStatus::Ready, Arc::from(""));
        first.change = change("/a");
        let mut second = publish(&[], SongSelectStatus::Ready, Arc::from(""));
        second.change = change("/b");
        producer.push(first).ok().unwrap();
        producer.push(second).ok().unwrap();
        assert_eq!(link.latest().unwrap().change, change("/b"));
        assert_eq!(
            commands.pop().ok(),
            Some(Command::Retire(change("/a").unwrap()))
        );
    }

    #[test]
    fn a_cancelled_failed_or_relative_pick_keeps_the_folder() {
        for pick in [
            FolderPick::Cancelled,
            FolderPick::Failed("no picker".to_owned()),
            FolderPick::Chosen(PathBuf::new()),
            FolderPick::Chosen(PathBuf::from("relative")),
        ] {
            let saves = Arc::default();
            let mut library = Library::new(None, answering(pick.clone(), Arc::clone(&saves)));
            library.pick_folder();
            library.receive_pick();
            assert!(library.picking.is_none(), "{pick:?}");
            assert_eq!(library.status, SongSelectStatus::NoFolder, "{pick:?}");
            assert!(library.root.is_none(), "{pick:?}");
            assert_eq!(saves.load(Ordering::Relaxed), 0, "{pick:?}");
        }
    }

    #[test]
    fn a_new_folder_retires_the_old_folder_text() {
        let saves = Arc::default();
        let picked = std::env::temp_dir().join("slam-app-songs-retire-missing");
        let mut library = Library::new(
            Some(PathBuf::from("/old")),
            answering(FolderPick::Chosen(picked.clone()), saves),
        );
        let old = Arc::downgrade(&library.folder_text);
        library.pick_folder();
        library.receive_pick();
        assert_eq!(&*library.folder_text, picked.display().to_string());
        assert!(
            old.upgrade().is_some(),
            "kept while the update thread may hold it"
        );
        library.retired_folders.retain(|t| Arc::strong_count(t) > 1);
        assert!(old.upgrade().is_none());
    }

    #[test]
    fn a_language_switch_lays_the_skins_listed_last_out_again() {
        use std::sync::atomic::AtomicU64;
        let language = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&language);
        let mut folders = answering(
            FolderPick::Chosen(std::env::temp_dir()),
            Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        );
        folders.skins = Box::new(|_| SkinList {
            names: vec!["Alpha".to_owned(), "beta".to_owned()],
            view: None,
            texts: None,
        });
        folders.relabel = SkinRelabel {
            names: vec!["at start".to_owned()],
            language: Box::new(move || seen.load(Ordering::Relaxed)),
            view: Box::new(|names| Some(dropdown(names.len() + 1))),
        };
        let mut library = Library::new(None, folders);
        library.relabel_skins();
        assert!(library.skin_view.is_none(), "the language did not change");
        language.store(1, Ordering::Relaxed);
        library.relabel_skins();
        assert_eq!(library.skin_view.take().map(|v| v.options()), Some(2));
        library.pick_folder();
        library.receive_pick();
        language.store(2, Ordering::Relaxed);
        library.relabel_skins();
        assert_eq!(library.skin_view.take().map(|v| v.options()), Some(3));
        library.relabel_skins();
        assert!(library.skin_view.is_none());
    }

    #[test]
    fn a_second_request_while_the_picker_is_open_is_ignored() {
        let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&opened);
        let folders = Folders {
            // Never answers, like a dialog still open.
            open: Box::new(move |_, done| {
                count.fetch_add(1, Ordering::Relaxed);
                std::mem::forget(done);
            }),
            resolve: Path::to_path_buf,
            save: Box::new(|_| {}),
            skins: no_skins(),
            relabel: SkinRelabel::none(),
        };
        let mut library = Library::new(None, folders);
        library.pick_folder();
        library.pick_folder();
        assert_eq!(opened.load(Ordering::Relaxed), 1);
    }

    /// A unique empty directory under the system temp directory, removed on drop.
    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wait_for(link: &mut SongsLink, done: impl Fn(&Published) -> bool) -> Published {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(published) = link.latest()
                && done(&published)
            {
                return published;
            }
            assert!(Instant::now() < deadline, "library thread did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_rescan_lists_new_sets_and_skins_without_an_empty_list_between() {
        let root = TempDir(
            std::env::temp_dir().join(format!("slam-app-songs-rescan-{}", std::process::id())),
        );
        write_set(&root.0, "1 first", "First");
        let mut folders = no_folders();
        folders.skins = Box::new(|_| SkinList {
            names: vec!["rescanned".to_owned()],
            view: None,
            texts: None,
        });
        let (mut link, _views, _thread) = spawn(
            Some(root.0.clone()),
            folders,
            Box::new(|n| format!("{n} sets")),
            None,
            None,
            None,
        )
        .unwrap();
        let first = wait_for(&mut link, |p| p.status == SongSelectStatus::Ready);
        assert_eq!(first.list.sets.len(), 1);

        write_set(&root.0, "2 second", "Second");
        assert!(link.rescan());
        // Nothing published in between shows a scan in progress or fewer sets.
        let mut done = wait_for(&mut link, |p| {
            assert_ne!(p.status, SongSelectStatus::Scanning { sets: 0 });
            p.list.sets.len() == 2
        });
        assert_eq!(done.status, SongSelectStatus::Ready);
        let change = done.change.take().expect("the skins are listed again");
        assert_eq!(change.skins, ["rescanned"]);
        assert_eq!(change.songs.as_deref(), Some(root.0.as_path()));
        link.retire(change);
    }

    #[test]
    fn skins_listed_again_go_out_with_the_same_library() {
        let root = TempDir(
            std::env::temp_dir().join(format!("slam-app-songs-skins-{}", std::process::id())),
        );
        write_set(&root.0, "1 first", "First");
        let listed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&listed);
        let mut folders = no_folders();
        folders.skins = Box::new(move |_| SkinList {
            names: vec![format!("skin {}", count.fetch_add(1, Ordering::Relaxed))],
            view: None,
            texts: None,
        });
        let (mut link, _views, _thread) = spawn(
            Some(root.0.clone()),
            folders,
            Box::new(|n| format!("{n} sets")),
            None,
            None,
            None,
        )
        .unwrap();
        let mut first = wait_for(&mut link, |p| p.status == SongSelectStatus::Ready);
        if let Some(change) = first.change.take() {
            link.retire(change);
        }
        let before = listed.load(Ordering::Relaxed);

        assert!(link.refresh_skins());
        let mut again = wait_for(&mut link, |p| p.change.is_some());
        let change = again.change.take().unwrap();
        assert_eq!(change.skins, [format!("skin {before}")]);
        assert_eq!(change.songs.as_deref(), Some(root.0.as_path()));
        // Not a new scan: the song select keeps its place.
        assert!(again.refresh);
        assert_eq!(again.list.sets.len(), 1);
        link.retire(change);
    }

    #[test]
    fn a_folder_is_scanned_sorted_and_published() {
        let root =
            TempDir(std::env::temp_dir().join(format!("slam-app-songs-{}", std::process::id())));
        for (dir, artist) in [("1 zed", "Zed"), ("2 alpha", "alpha")] {
            write_set(&root.0, dir, artist);
        }
        let (mut link, _views, thread) = spawn(
            Some(root.0.clone()),
            no_folders(),
            Box::new(|n| format!("{n} sets")),
            None,
            None,
            None,
        )
        .unwrap();
        let published = wait_for(&mut link, |p| p.status == SongSelectStatus::Ready);
        let artists: Vec<_> = published.list.sets.iter().map(|s| &s.artist).collect();
        assert_eq!(artists, ["alpha", "Zed"]);
        assert_eq!(
            published.files[0][0].path,
            root.0.join("2 alpha").join("map.osu")
        );
        // Once nobody else holds the final list, the library thread frees it.
        let (list, files) = (
            Arc::downgrade(&published.list),
            Arc::downgrade(&published.files),
        );
        drop(published);
        let deadline = Instant::now() + Duration::from_secs(5);
        while list.upgrade().is_some() || files.upgrade().is_some() {
            assert!(Instant::now() < deadline, "the final list was not freed");
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(thread);
    }

    #[test]
    fn a_missing_folder_fails() {
        let missing = std::env::temp_dir().join("slam-app-songs-missing-folder");
        let (mut link, _views, _thread) = spawn(
            Some(missing),
            no_folders(),
            Box::new(|n| format!("{n} sets")),
            None,
            None,
            None,
        )
        .unwrap();
        let published = wait_for(&mut link, |p| {
            p.status != SongSelectStatus::Scanning { sets: 0 }
        });
        assert_eq!(published.status, SongSelectStatus::Failed);
        assert!(published.list.sets.is_empty());
    }

    /// Writes a set folder with one difficulty per `(name, od)`.
    fn write_set_ods(root: &Path, dir: &str, ods: &[(&str, &str)]) {
        let path = root.join(dir);
        std::fs::create_dir_all(&path).unwrap();
        for (name, od) in ods {
            std::fs::write(
                path.join(format!("{name}.osu")),
                format!(
                    "osu file format v14\n\n[General]\nMode: 0\n\n[Metadata]\nTitle:T\n\
                     Artist:A\nCreator:C\nVersion:{name}\n\n[Difficulty]\n\
                     OverallDifficulty:{od}\n"
                ),
            )
            .unwrap();
        }
    }

    fn versions(published: &Published) -> Vec<(&str, Option<f32>)> {
        published.list.sets[0]
            .difficulties
            .iter()
            .map(|d| (d.version.as_str(), d.stars))
            .collect()
    }

    #[test]
    fn publishing_sorts_by_od_and_then_stars_once_known() {
        let mut sets = [set("s", &["a", "b", "c"])];
        sets[0].difficulties[0].overall_difficulty = 9.0;
        sets[0].difficulties[1].overall_difficulty = 3.0;
        sets[0].difficulties[2].overall_difficulty = 6.0;
        let mut library = Library::new(None, no_folders());
        library.sets = sets.to_vec();
        library.sort_by_stars();
        let names = |l: &Library| -> Vec<String> {
            l.sets[0]
                .difficulties
                .iter()
                .map(|d| d.version.clone())
                .collect()
        };
        assert_eq!(names(&library), ["b", "c", "a"]);
        // The ratings disagree with the OD.
        for (name, stars) in [("a", 1.0), ("b", 3.0), ("c", 2.0)] {
            library.star_map.insert(
                PathBuf::from("s").join(format!("{name}.osu")),
                Rating {
                    stars,
                    pp: stars * 10.0,
                },
            );
        }
        library.sort_by_stars();
        assert_eq!(names(&library), ["a", "c", "b"]);
        let published = publish_with_stars(
            &library.sets,
            &library.star_map,
            None,
            false,
            SongSelectStatus::Ready,
            Arc::from(""),
        );
        let rows = &published.list.sets[0].difficulties;
        assert_eq!(rows[0].stars, Some(1.0));
        assert_eq!(rows[0].pp, Some(10.0));
        // With mods: their ratings where known, the nomod ones elsewhere; the order stays.
        let dt = RatingMods {
            legacy: 64,
            rate: 1.5,
            ..RatingMods::NONE
        };
        library.follow_mods(&dt);
        // A change of mods publishes at the quick pace (ADR-0167).
        assert!(library.mod_stars_pending);
        library.mod_map.insert(
            PathBuf::from("s").join("b.osu"),
            Rating {
                stars: 9.0,
                pp: 900.0,
            },
        );
        let published = publish_with_stars(
            &library.sets,
            &library.star_map,
            library.shown_mods(),
            false,
            SongSelectStatus::Ready,
            Arc::from(""),
        );
        let rows = &published.list.sets[0].difficulties;
        assert_eq!(rows[0].stars, Some(1.0));
        assert_eq!((rows[2].stars, rows[2].pp), (Some(9.0), Some(900.0)));
        // Another speed: the old ratings stay until the new ones come.
        let faster = RatingMods { rate: 1.6, ..dt };
        library.follow_mods(&faster);
        assert_eq!(
            library
                .shown_mods()
                .and_then(|m| m.get(&PathBuf::from("s").join("b.osu"))),
            Some(&Rating {
                stars: 9.0,
                pp: 900.0
            })
        );
        // Back to no mods: the modded ratings are gone.
        library.follow_mods(&RatingMods::NONE);
        assert!(library.mod_map.is_empty() && library.shown_mods().is_none());
        assert_eq!(published.files[0][0].path, PathBuf::from("s").join("a.osu"));
        assert!(rows.iter().all(|r| r.key != 0));
    }

    #[test]
    fn ratings_reorder_the_published_set() {
        let root = TempDir(
            std::env::temp_dir().join(format!("slam-app-songs-stars-{}", std::process::id())),
        );
        write_set_ods(
            &root.0,
            "set",
            &[("Easy", "2"), ("Hard", "8"), ("Mid", "5")],
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let calculator: crate::stars::Calculator = Box::new(move |path, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            // Backwards: the lower the OD, the higher the rating.
            let stars = match path.file_stem().and_then(|s| s.to_str()) {
                Some("Easy") => 3.0,
                Some("Mid") => 2.0,
                _ => 1.0,
            };
            Ok(Rating {
                stars,
                pp: stars * 10.0,
            })
        });
        let (mut link, _views, _thread) = spawn_with(
            Some(root.0.clone()),
            no_folders(),
            Box::new(|n| format!("{n} sets")),
            None,
            None,
            Some(StarsConfig {
                cache: None,
                calculator,
                version: "test",
            }),
            // A play is on before the library loads: no ratings, no republication.
            true,
        )
        .unwrap();
        let first = wait_for(&mut link, |p| p.status == SongSelectStatus::Ready);
        assert!(!first.refresh);
        // Anything the worker would do during a play starts within milliseconds of the
        // library being ready; look for a while after that.
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500) {
            if let Some(p) = link.latest() {
                assert!(
                    p.list.sets[0]
                        .difficulties
                        .iter()
                        .all(|d| d.stars.is_none()),
                    "ratings during a play"
                );
            }
            assert_eq!(calls.load(Ordering::Relaxed), 0, "rated during a play");
            std::thread::sleep(Duration::from_millis(10));
        }
        link.set_playing(false);
        // Before the ratings: OD order.
        let names: Vec<_> = versions(&first).iter().map(|v| v.0).collect();
        assert!(names == ["Easy", "Mid", "Hard"] || names == ["Hard", "Mid", "Easy"]);
        let rated = wait_for(&mut link, |p| {
            p.list.sets.first().is_some_and(|s| {
                s.difficulties.len() == 3 && s.difficulties.iter().all(|d| d.stars.is_some())
            })
        });
        assert_eq!(
            versions(&rated),
            [("Hard", Some(1.0)), ("Mid", Some(2.0)), ("Easy", Some(3.0))]
        );
        assert!(rated.files[0][0].path.ends_with("Hard.osu"));
        // Only ratings are new: the song select keeps its view.
        assert!(rated.refresh);
    }

    #[test]
    fn a_new_folder_cancels_the_star_run() {
        let mut library = Library::new(None, no_folders());
        assert!(!library.cancel_stars);
        library.scan(PathBuf::from("/nonexistent-slam-songs"));
        assert!(library.cancel_stars);
    }
}
