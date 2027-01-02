//! Importing files dropped on the window (ADR-0169): `.osz` and `.olz` beatmap sets are
//! extracted into `Songs`, `.osk` skins into `Skins` next to it, `.osr` replays are copied
//! into SLAM's replay folder. The work runs on its own thread; the update thread only hands
//! it paths and polls for the outcome. A file is deleted once its import succeeded.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use slam_formats::archive::{ArchiveError, ArchiveReader};

use crate::settings::skins::skins_root;

/// What a dropped file is, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `.osz` (stable) or `.olz` (lazer): a beatmap set.
    Beatmap,
    /// `.osk`: a skin.
    Skin,
    /// `.osr`: a replay.
    Replay,
    /// `.slamhud`: a HUD layout (ADR-0197).
    HudLayout,
    /// `.slamresults`: a results layout (ADR-0305).
    ResultsLayout,
}

/// The kind of file `path` is, `None` for an extension that is not imported.
pub fn classify(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "osz" | "olz" => Some(Kind::Beatmap),
        "osk" => Some(Kind::Skin),
        "osr" => Some(Kind::Replay),
        crate::hud_layouts::package::EXTENSION => Some(Kind::HudLayout),
        crate::hud_layouts::package::RESULTS_EXTENSION => Some(Kind::ResultsLayout),
        _ => None,
    }
}

/// Why an import failed.
#[derive(Debug)]
pub enum ImportError {
    Unsupported,
    NoFolder,
    /// The archive has no files.
    Empty,
    /// An entry name that would leave the target folder.
    UnsafeName(String),
    Archive(ArchiveError),
    Io(io::Error),
    /// A `.slamhud` that is not imported (ADR-0197).
    HudLayout(crate::hud_layouts::package::PackageError),
    /// A skin archive with more files than [`SKIN_MAX_FILES`] (ADR-0203).
    TooManyFiles(usize),
    /// A skin archive that declares more than [`SKIN_MAX_BYTES`] unpacked (ADR-0203).
    TooLarge(u64),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::Unsupported => write!(f, "unsupported file type"),
            ImportError::NoFolder => write!(f, "no folder to import into"),
            ImportError::Empty => write!(f, "the archive has no files"),
            ImportError::UnsafeName(name) => write!(f, "unsafe name in the archive: {name}"),
            ImportError::Archive(e) => write!(f, "archive: {e}"),
            ImportError::Io(e) => write!(f, "{e}"),
            ImportError::HudLayout(e) => write!(f, "HUD layout: {e}"),
            ImportError::TooManyFiles(n) => write!(f, "too many files in the archive: {n}"),
            ImportError::TooLarge(n) => write!(f, "the archive unpacks to {n} bytes, too large"),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<ArchiveError> for ImportError {
    fn from(e: ArchiveError) -> Self {
        ImportError::Archive(e)
    }
}

impl From<io::Error> for ImportError {
    fn from(e: io::Error) -> Self {
        ImportError::Io(e)
    }
}

/// Where imports go. `None` where the folder is not known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Targets {
    /// The songs folder; the skins go to the `Skins` folder next to it.
    pub songs: Option<PathBuf>,
    pub replays: Option<PathBuf>,
    /// The HUD layouts folder.
    pub hud_layouts: Option<PathBuf>,
    /// The results layouts folder (ADR-0305).
    pub results_layouts: Option<PathBuf>,
    /// Default name for unnamed layouts in the language active at drop time.
    pub unnamed_layout: Option<String>,
}

/// The outcome of one dropped file.
#[derive(Debug)]
pub struct Report {
    pub path: PathBuf,
    pub result: Result<Kind, ImportError>,
    /// The folder a skin (ADR-0203) or a beatmap was extracted into, by its name; `None`
    /// for the other kinds.
    pub folder: Option<String>,
}

/// A file to import, with where it goes.
#[derive(Debug)]
pub struct Job {
    pub path: PathBuf,
    pub targets: Targets,
}

/// Imports the file at `path`; on success the file is deleted (a `.slamhud` is kept), on
/// failure it stays.
pub fn import(path: &Path, targets: &Targets) -> Result<Kind, ImportError> {
    import_named(path, targets).map(|(kind, _)| kind)
}

/// Like [`import`], and tells the name of the folder a skin or a beatmap went into.
pub fn import_named(path: &Path, targets: &Targets) -> Result<(Kind, Option<String>), ImportError> {
    let kind = classify(path).ok_or(ImportError::Unsupported)?;
    let mut folder = None;
    let unnamed_layout = targets.unnamed_layout.as_deref().unwrap_or("Layout");
    match kind {
        Kind::Beatmap => {
            let songs = targets.songs.as_deref().ok_or(ImportError::NoFolder)?;
            let dir = extract(path, songs, false)?;
            folder = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        }
        Kind::Skin => {
            let skins = targets
                .songs
                .as_deref()
                .and_then(skins_root)
                .ok_or(ImportError::NoFolder)?;
            let dir = extract(path, &skins, true)?;
            folder = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        }
        Kind::Replay => {
            let replays = targets.replays.as_deref().ok_or(ImportError::NoFolder)?;
            copy_unique(path, replays)?;
        }
        Kind::HudLayout => {
            let root = targets
                .hud_layouts
                .as_deref()
                .ok_or(ImportError::NoFolder)?;
            let store = crate::hud_layouts::LayoutStore::new(root.to_path_buf());
            // The texture loader's own limits are not known here; the play checks again
            // with them (ADR-0110).
            let limits = slam_render::image::ImageLimits::default();
            let image_ok = |bytes: &[u8]| slam_render::image::decode_image(bytes, limits).is_ok();
            store
                .import(path, &image_ok, unnamed_layout)
                .map_err(ImportError::HudLayout)?;
            // A layout file is kept: it is made to be shared, not a download.
            return Ok((kind, None));
        }
        Kind::ResultsLayout => {
            let root = targets
                .results_layouts
                .as_deref()
                .ok_or(ImportError::NoFolder)?;
            let store = crate::hud_layouts::LayoutStore::results(root.to_path_buf());
            // Its images may move (ADR-0302).
            let image_ok = |bytes: &[u8]| {
                slam_render::animation::decode_animation(bytes, Default::default()).is_ok()
            };
            store
                .import(path, &image_ok, unnamed_layout)
                .map_err(ImportError::HudLayout)?;
            return Ok((kind, None));
        }
    }
    if let Err(e) = fs::remove_file(path) {
        tracing::warn!("import: cannot delete {}: {e}", path.display());
    }
    Ok((kind, folder))
}

/// The most files a skin archive may hold (ADR-0203).
pub const SKIN_MAX_FILES: usize = 10_000;
/// The most unpacked bytes a skin archive may declare (ADR-0203).
pub const SKIN_MAX_BYTES: u64 = 1 << 30;
/// The longest skin folder name, in characters.
const SKIN_NAME_MAX_CHARS: usize = 100;

/// The folder name a skin gets from `name`, made safe on Windows and Unix (ADR-0203):
/// reserved characters become `_`, spaces and dots at both ends go, a device name gets a
/// `_`, at most [`SKIN_NAME_MAX_CHARS`] characters. `None` when nothing is left.
pub fn skin_folder_name(name: &str) -> Option<String> {
    let mapped: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let edge = |c: char| c == ' ' || c == '.';
    let trimmed = mapped.trim_matches(edge);
    let cut: String = trimmed.chars().take(SKIN_NAME_MAX_CHARS).collect();
    let mut out = cut.trim_end_matches(edge).to_owned();
    if out.is_empty() {
        return None;
    }
    let device = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((device.starts_with("COM") || device.starts_with("LPT"))
            && device.len() == 4
            && device.as_bytes()[3].is_ascii_digit());
    if reserved {
        if out.chars().count() >= SKIN_NAME_MAX_CHARS {
            out = out.chars().take(SKIN_NAME_MAX_CHARS - 1).collect();
        }
        out.push('_');
    }
    Some(out)
}

/// The folder every entry lies in, when there is one: all names start with the same
/// top-level folder and none is at the root (ADR-0203).
fn common_root(names: &[&str]) -> Option<String> {
    let mut root: Option<&str> = None;
    for name in names {
        let (top, _) = name.split_once('/')?;
        match root {
            None => root = Some(top),
            Some(r) if r == top => {}
            Some(_) => return None,
        }
    }
    root.map(str::to_owned)
}

/// The name of the folder an archive extracts into: its file name without the extension.
fn stem_of(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("import")
        .to_owned()
}

/// Creates `parent/<stem>`, or `parent/<stem> (2)`, `(3)`, ... when that exists. The
/// creation itself decides, so a concurrent import cannot take the same folder.
fn create_unique_dir(parent: &Path, stem: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(parent)?;
    for n in 1..=10_000u32 {
        let name = if n == 1 {
            stem.to_owned()
        } else {
            format!("{stem} ({n})")
        };
        let dir = parent.join(name);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free folder name",
    ))
}

/// Whether an archive entry is macOS Finder metadata: anything under a top-level
/// `__MACOSX/` folder.
fn is_macos_metadata(name: &str) -> bool {
    name.split('/')
        .next()
        .is_some_and(|top| top.eq_ignore_ascii_case("__MACOSX"))
}

/// Extracts the zip `archive` into a new folder in `parent`; returns the folder. The names
/// come from [`ArchiveReader`] (ADR-0030), which drops unsafe ones; each is checked again
/// before it is joined onto the folder. A failed extraction removes the folder. With `skin`
/// the archive is a skin (ADR-0203): its limits are checked first, a single common top
/// folder is stripped and the folder is named by the `skin.ini`'s `Name`.
fn extract(archive: &Path, parent: &Path, skin: bool) -> Result<PathBuf, ImportError> {
    let mut reader = ArchiveReader::new(BufReader::new(File::open(archive)?))?;
    let mut entries = reader.entries().to_vec();
    if skin {
        // macOS Finder adds resource forks under `__MACOSX/`; they are not part of the
        // skin and would keep its wrapping folder from being stripped (ADR-0203).
        entries.retain(|e| !is_macos_metadata(&e.name));
    }
    if entries.is_empty() {
        return Err(ImportError::Empty);
    }
    for entry in &entries {
        let safe = Path::new(&entry.name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
        if !safe {
            return Err(ImportError::UnsafeName(entry.name.clone()));
        }
    }
    let mut strip = 0;
    let mut stem = stem_of(archive);
    if skin {
        if entries.len() > SKIN_MAX_FILES {
            return Err(ImportError::TooManyFiles(entries.len()));
        }
        let total = entries
            .iter()
            .fold(0u64, |sum, e| sum.saturating_add(e.size));
        if total > SKIN_MAX_BYTES {
            return Err(ImportError::TooLarge(total));
        }
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        if let Some(root) = common_root(&names) {
            strip = root.len() + 1;
        }
        let ini = entries
            .iter()
            .find(|e| e.name[strip..].eq_ignore_ascii_case("skin.ini"));
        let named = ini
            .and_then(|e| reader.read_entry(e).ok())
            .map(|bytes| slam_formats::skin_ini::decode(&bytes).skin.name)
            .and_then(|name| skin_folder_name(&name));
        if let Some(name) = named {
            stem = name;
        } else if let Some(name) = skin_folder_name(&stem) {
            stem = name;
        } else {
            stem = "skin".to_owned();
        }
    }
    let dir = create_unique_dir(parent, &stem)?;
    let result = (|| -> Result<(), ImportError> {
        for entry in &entries {
            let dest = dir.join(&entry.name[strip..]);
            if let Some(folder) = dest.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(&dest, reader.read_entry(entry)?)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(dir),
        Err(e) => {
            let _ = fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// Copies `file` into `dir`, under its own name or `<stem> (2).<ext>` when that exists.
fn copy_unique(file: &Path, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stem = stem_of(file);
    let extension = file.extension().and_then(|e| e.to_str()).unwrap_or("osr");
    for n in 1..=10_000u32 {
        let name = if n == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({n}).{extension}")
        };
        let dest = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(mut out) => {
                let copied = File::open(file).and_then(|mut src| io::copy(&mut src, &mut out));
                if let Err(e) = copied {
                    drop(out);
                    let _ = fs::remove_file(&dest);
                    return Err(e);
                }
                return Ok(dest);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free file name",
    ))
}

/// The toast entries, by [`slam_ui::toast::ToastFrame::variant`]: Fluent keys of the title
/// and of the hint line.
pub fn toast_keys() -> &'static [(&'static str, Option<&'static str>)] {
    &[
        ("toast-replay-saved", Some("toast-replay-saved-hint")),
        ("import-beatmap-imported", None),
        ("import-skin-imported", None),
        ("import-replay-imported", None),
        ("import-failed", None),
        ("import-unsupported", None),
        ("settings-row-pin", Some("settings-row-pin-hint")),
        ("settings-row-unpin", None),
        ("settings-row-pin-full", None),
        // The self-updater's (ADR-0185), `shell::updates::TOAST_*`.
        (
            "update-toast-available",
            Some("update-toast-available-hint"),
        ),
        ("update-toast-ready", Some("update-toast-ready-hint")),
        // `TOAST_LAYOUT_EXPORTED`, `TOAST_LAYOUT_IMPORTED` (ADR-0197).
        ("hud-layouts-exported", Some("hud-layouts-exported-hint")),
        ("import-hud-layout-imported", None),
        // `TOAST_LAYOUT_OFFER` (ADR-0198).
        (
            "hud-layouts-lazer-offer",
            Some("hud-layouts-lazer-offer-hint"),
        ),
        // `TOAST_SKIN`: the hint line is the skin's name, given when shown (ADR-0201).
        ("toast-skin-switched", None),
        // The file associations' (ADR-0204), `TOAST_ASSOC_*`; the failure's hint line is the
        // reason, given when shown.
        ("file-assoc-offer", Some("file-assoc-offer-hint")),
        ("file-assoc-on", None),
        ("file-assoc-off", None),
        ("file-assoc-failed", None),
        // The screenshots', `TOAST_SCREENSHOT_*` (ADR-0206); the saved one's hint line is the
        // file's name, given when shown.
        ("toast-screenshot-saved", None),
        ("toast-screenshot-failed", None),
        ("toast-screenshot-unsupported", None),
        // The skin actions' (ADR-0210), `TOAST_SKIN_*`; the hint line is given when shown: the
        // file and where it is, the skin's name, the reason.
        ("skin-exported", None),
        ("skin-trashed", None),
        ("skin-action-failed", None),
        // `TOAST_PRESET_SKIN` (ADR-0242): the hint line is the missing skin's name.
        ("toast-preset-skin-missing", None),
        // `TOAST_PRESET_EXISTS` (ADR-0242): the hint line is that preset's name.
        ("toast-preset-exists", None),
        // `TOAST_SOUND_REFUSED` (ADR-0255).
        ("toast-sound-refused", Some("toast-sound-refused-hint")),
        // The data folder's (ADR-0270), `TOAST_DATA_*`; all but the first have the folder or
        // the reason in the hint line, given when shown.
        ("data-move-started", Some("data-move-started-hint")),
        ("data-move-done", None),
        ("data-move-failed", None),
        ("data-move-missing", None),
        // `TOAST_RESULTS_LAYOUT_IMPORTED` (ADR-0305).
        ("import-results-layout-imported", None),
        // The audio output's (ADR-0318), `TOAST_AUDIO_*`; the hint line is the reason.
        ("audio-trouble-failed", None),
        ("audio-trouble-lost", None),
        ("audio-trouble-previous", None),
        ("audio-trouble-substitute", None),
    ]
}

/// The toast variants of the toolbar's pins (ADR-0168), after the import ones.
pub const TOAST_PINNED: u8 = 6;
pub const TOAST_UNPINNED: u8 = 7;
pub const TOAST_PIN_FULL: u8 = 8;
/// The toast of an exported HUD layout: a press shows the file (ADR-0197).
pub const TOAST_LAYOUT_EXPORTED: u8 = 11;
pub const TOAST_LAYOUT_IMPORTED: u8 = 12;
/// The toast offering a chosen skin's lazer HUD layout: a press turns on the
/// layout that follows the skin's (ADR-0252).
pub const TOAST_LAYOUT_OFFER: u8 = 13;
/// The toast of a skin switched by a key; its hint line is the skin's name (ADR-0201).
pub const TOAST_SKIN: u8 = 14;
/// The toast offering to open osu! files with SLAM: a press turns it on (ADR-0204).
pub const TOAST_ASSOC_OFFER: u8 = 15;
/// The toast of finished registration and removal of the associations.
pub const TOAST_ASSOC_ON: u8 = 16;
pub const TOAST_ASSOC_OFF: u8 = 17;
/// The toast of a failed one; its hint line is the reason.
pub const TOAST_ASSOC_FAILED: u8 = 18;
/// The toast of a saved screenshot; its hint line is the file's name (ADR-0206).
pub const TOAST_SCREENSHOT_SAVED: u8 = 19;
pub const TOAST_SCREENSHOT_FAILED: u8 = 20;
pub const TOAST_SCREENSHOT_UNSUPPORTED: u8 = 21;
/// The toast of an exported skin: a press shows the file (ADR-0210).
pub const TOAST_SKIN_EXPORTED: u8 = 22;
/// The toast of a skin moved to the trash, and of a skin action that failed.
pub const TOAST_SKIN_TRASHED: u8 = 23;
pub const TOAST_SKIN_FAILED: u8 = 24;
/// The toast of a mod preset whose skin is not there: its mods went on (ADR-0242); the
/// hint line is the skin's name.
pub const TOAST_PRESET_SKIN: u8 = 25;
/// The toast of a preset not kept: the same mods and skin are a preset already, named in
/// its hint line (ADR-0242).
pub const TOAST_PRESET_EXISTS: u8 = 26;
/// The file chosen for an interface sound cannot be taken (ADR-0255).
pub const TOAST_SOUND_REFUSED: u8 = 27;
/// The data folder is being copied, was moved, was not, or is not there (ADR-0270).
pub const TOAST_DATA_MOVING: u8 = 28;
pub const TOAST_DATA_MOVED: u8 = 29;
pub const TOAST_DATA_FAILED: u8 = 30;
pub const TOAST_DATA_MISSING: u8 = 31;
/// The toast of an imported results layout (ADR-0305).
pub const TOAST_RESULTS_LAYOUT_IMPORTED: u8 = 32;
/// The toasts of the audio output (ADR-0318): none opened, the open one failed, the one
/// before the chosen one plays, the system's default plays. A press opens its settings.
pub const TOAST_AUDIO_FAILED: u8 = 33;
pub const TOAST_AUDIO_LOST: u8 = 34;
pub const TOAST_AUDIO_PREVIOUS: u8 = 35;
pub const TOAST_AUDIO_SUBSTITUTE: u8 = 36;
/// The toast of a failed import.
pub const TOAST_IMPORT_FAILED: u8 = 4;

/// The toast variant telling the outcome of an import.
pub fn variant(result: &Result<Kind, ImportError>) -> u8 {
    match result {
        Ok(Kind::Beatmap) => 1,
        Ok(Kind::Skin) => 2,
        Ok(Kind::Replay) => 3,
        Ok(Kind::HudLayout) => TOAST_LAYOUT_IMPORTED,
        Ok(Kind::ResultsLayout) => TOAST_RESULTS_LAYOUT_IMPORTED,
        Err(ImportError::Unsupported) => 5,
        Err(_) => TOAST_IMPORT_FAILED,
    }
}

/// The import thread's handle: jobs in, reports out. The thread ends when this is dropped.
pub struct Importer {
    jobs: Sender<Job>,
    reports: Receiver<Report>,
}

impl Importer {
    /// Starts the thread, named `slam-import`.
    pub fn spawn() -> io::Result<Importer> {
        let (jobs, job_rx) = channel::<Job>();
        let (report_tx, reports) = channel();
        std::thread::Builder::new()
            .name("slam-import".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let (result, folder) = match import_named(&job.path, &job.targets) {
                        Ok((kind, folder)) => (Ok(kind), folder),
                        Err(e) => (Err(e), None),
                    };
                    match &result {
                        Ok(kind) => tracing::info!("import: {kind:?} {}", job.path.display()),
                        Err(e) => tracing::warn!("import: {}: {e}", job.path.display()),
                    }
                    let report = Report {
                        path: job.path,
                        result,
                        folder,
                    };
                    if report_tx.send(report).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Importer { jobs, reports })
    }

    /// Queues a file; false when the thread is gone.
    pub fn submit(&self, job: Job) -> bool {
        self.jobs.send(job).is_ok()
    }

    /// The next finished import, if any. Does not allocate when there is none.
    pub fn poll(&self) -> Option<Report> {
        self.reports.try_recv().ok()
    }
}

/// The paths of files dropped on the window: the window thread's callback sends, the update
/// thread polls.
pub struct Drops(Receiver<PathBuf>);

/// The window thread's callback that fills the drop queue.
pub type DropCallback = Box<dyn FnMut(PathBuf)>;

/// A drop queue and the callback that fills it, for
/// [`slam_input::InputWindow::set_drop_callback`].
pub fn drop_queue() -> (Drops, Box<dyn FnMut(PathBuf)>) {
    let (drops, callback, _) = drop_queue_with_sender();
    (drops, callback)
}

/// [`drop_queue`] plus a sender into the same queue, for the thread that receives files from
/// a second instance (ADR-0204).
pub fn drop_queue_with_sender() -> (Drops, DropCallback, Sender<PathBuf>) {
    let (tx, rx) = channel();
    let sender = tx.clone();
    (
        Drops(rx),
        Box::new(move |path| {
            // The receiver is gone only when the shell is.
            let _ = tx.send(path);
        }),
        sender,
    )
}

impl Drops {
    /// The next dropped path, if any. Does not allocate when there is none.
    pub fn poll(&self) -> Option<PathBuf> {
        self.0.try_recv().ok()
    }
}

/// The importer with the drop queue: what the shell holds.
pub struct Imports {
    pub drops: Drops,
    pub importer: Importer,
    /// Where dropped replays go, found once at start: the update tick touches no files.
    pub replays: Option<PathBuf>,
    /// The HUD layouts folder, found once at start.
    pub hud_layouts: Option<PathBuf>,
    /// The results layouts folder, found once at start (ADR-0305).
    pub results_layouts: Option<PathBuf>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir =
                std::env::temp_dir().join(format!("slam-import-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in data {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        !crc
    }

    /// A zip of stored entries with the names as given, without any name checks.
    pub(crate) fn raw_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let mut common = Vec::new();
            common.extend(20u16.to_le_bytes()); // version needed
            common.extend(0u16.to_le_bytes()); // flags
            common.extend(0u16.to_le_bytes()); // stored
            common.extend(0u16.to_le_bytes()); // time
            common.extend(0x21u16.to_le_bytes()); // date
            common.extend(crc32(data).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend(0u16.to_le_bytes()); // extra
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(*data);
            central.extend(b"PK\x01\x02");
            central.extend(20u16.to_le_bytes()); // made by
            central.extend(&common);
            central.extend(0u16.to_le_bytes()); // comment
            central.extend(0u16.to_le_bytes()); // disk
            central.extend(0u16.to_le_bytes()); // internal attrs
            central.extend(0u32.to_le_bytes()); // external attrs
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&central);
        out.extend(b"PK\x05\x06");
        out.extend([0u8; 4]);
        out.extend((entries.len() as u16).to_le_bytes());
        out.extend((entries.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    fn targets(root: &Path) -> Targets {
        Targets {
            songs: Some(root.join("osu").join("Songs")),
            replays: Some(root.join("replays")),
            hud_layouts: Some(root.join("hud-layouts")),
            results_layouts: Some(root.join("results-layouts")),
            unnamed_layout: None,
        }
    }

    #[test]
    fn extensions_pick_the_kind() {
        assert_eq!(classify(Path::new("a.osz")), Some(Kind::Beatmap));
        assert_eq!(classify(Path::new("a.OLZ")), Some(Kind::Beatmap));
        assert_eq!(classify(Path::new("/x/a b.osk")), Some(Kind::Skin));
        assert_eq!(classify(Path::new("a.Osr")), Some(Kind::Replay));
        assert_eq!(classify(Path::new("a.zip")), None);
        assert_eq!(classify(Path::new("osz")), None);
    }

    #[test]
    fn a_beatmap_is_extracted_and_its_archive_deleted() {
        let temp = Temp::new("osz");
        let archive = temp.0.join("123 Artist - Title.osz");
        fs::write(&archive, raw_zip(&[("a.osu", b"x"), ("sub/b.wav", b"yy")])).unwrap();
        let t = targets(&temp.0);
        assert!(matches!(import(&archive, &t), Ok(Kind::Beatmap)));
        let dir = t.songs.unwrap().join("123 Artist - Title");
        assert_eq!(fs::read(dir.join("a.osu")).unwrap(), b"x");
        assert_eq!(fs::read(dir.join("sub/b.wav")).unwrap(), b"yy");
        assert!(!archive.exists());
    }

    #[test]
    fn a_taken_folder_name_gets_a_suffix() {
        let temp = Temp::new("collide");
        let t = targets(&temp.0);
        let songs = t.songs.clone().unwrap();
        for _ in 0..3 {
            let archive = temp.0.join("set.olz");
            fs::write(&archive, raw_zip(&[("a.osu", b"x")])).unwrap();
            import(&archive, &t).unwrap();
        }
        assert!(songs.join("set/a.osu").exists());
        assert!(songs.join("set (2)/a.osu").exists());
        assert!(songs.join("set (3)/a.osu").exists());
    }

    #[test]
    fn a_skin_goes_to_skins_next_to_songs() {
        let temp = Temp::new("osk");
        let archive = temp.0.join("Cool.osk");
        fs::write(&archive, raw_zip(&[("skin.ini", b"[General]")])).unwrap();
        let t = targets(&temp.0);
        assert!(matches!(import(&archive, &t), Ok(Kind::Skin)));
        assert!(temp.0.join("osu/Skins/Cool/skin.ini").exists());
    }

    fn skin_import(temp: &Temp, archive: &str, entries: &[(&str, &[u8])]) -> (Targets, PathBuf) {
        let file = temp.0.join(archive);
        fs::write(&file, raw_zip(entries)).unwrap();
        let t = targets(&temp.0);
        let skins = temp.0.join("osu/Skins");
        let (kind, name) = import_named(&file, &t).unwrap();
        assert_eq!(kind, Kind::Skin);
        let dir = skins.join(name.unwrap());
        (t, dir)
    }

    #[test]
    fn one_top_folder_of_a_skin_is_stripped() {
        let temp = Temp::new("osk-strip");
        let (_, dir) = skin_import(
            &temp,
            "x.osk",
            &[
                ("MySkin/skin.ini", b"[General]"),
                ("MySkin/sub/a.png", b"p"),
            ],
        );
        assert!(dir.join("skin.ini").exists());
        assert!(dir.join("sub/a.png").exists());
        assert!(!dir.join("MySkin").exists());
    }

    #[test]
    fn a_root_file_cancels_the_strip() {
        let temp = Temp::new("osk-nostrip");
        let (_, dir) = skin_import(
            &temp,
            "x.osk",
            &[("skin.ini", b"[General]"), ("MySkin/a.png", b"p")],
        );
        assert!(dir.join("MySkin/a.png").exists());
        let (_, dir) = skin_import(&temp, "y.osk", &[("A/a.png", b"p"), ("B/b.png", b"p")]);
        assert!(dir.join("A/a.png").exists());
    }

    #[test]
    fn the_folder_is_named_by_the_skin_ini() {
        let temp = Temp::new("osk-name");
        let (_, dir) = skin_import(
            &temp,
            "final.osk",
            &[("Folder/Skin.INI", b"[General]\nName: Fancy Skin\n")],
        );
        assert_eq!(dir.file_name().unwrap(), "Fancy Skin");
        assert!(dir.join("Skin.INI").exists());
    }

    #[test]
    fn a_skin_name_is_made_safe() {
        let temp = Temp::new("osk-safe");
        let (_, dir) = skin_import(
            &temp,
            "a.osk",
            &[("skin.ini", b"[General]\nName: ..a<b>:c/d?  \n")],
        );
        assert_eq!(dir.file_name().unwrap(), "a_b__c_d_");
        let (_, dir) = skin_import(&temp, "b.osk", &[("skin.ini", b"[General]\nName: nul\n")]);
        assert_eq!(dir.file_name().unwrap(), "nul_");
        assert_eq!(skin_folder_name("COM1.x").as_deref(), Some("COM1.x_"));
        assert_eq!(skin_folder_name(" . "), None);
        let long = "é".repeat(150);
        assert_eq!(skin_folder_name(&long).unwrap().chars().count(), 100);
    }

    #[test]
    fn without_a_name_the_archive_stem_is_used() {
        let temp = Temp::new("osk-stem");
        let (_, dir) = skin_import(&temp, "Cool.osk", &[("a.png", b"p")]);
        assert_eq!(dir.file_name().unwrap(), "Cool");
        let (_, dir) = skin_import(&temp, "Warm.osk", &[("skin.ini", b"[General]\nName:\n")]);
        assert_eq!(dir.file_name().unwrap(), "Warm");
    }

    #[test]
    fn a_taken_skin_name_gets_a_suffix() {
        let temp = Temp::new("osk-taken");
        let ini: &[u8] = b"[General]\nName: Same\n";
        let (_, first) = skin_import(&temp, "a.osk", &[("skin.ini", ini)]);
        let (_, second) = skin_import(&temp, "b.osk", &[("skin.ini", ini)]);
        assert_eq!(first.file_name().unwrap(), "Same");
        assert_eq!(second.file_name().unwrap(), "Same (2)");
    }

    #[test]
    fn a_huge_skin_is_rejected_whole() {
        let temp = Temp::new("osk-limits");
        let t = targets(&temp.0);
        let skins = temp.0.join("osu/Skins");
        let many: Vec<String> = (0..=SKIN_MAX_FILES).map(|i| format!("f{i}.png")).collect();
        let entries: Vec<(&str, &[u8])> = many.iter().map(|n| (n.as_str(), &b""[..])).collect();
        let archive = temp.0.join("many.osk");
        fs::write(&archive, raw_zip(&entries)).unwrap();
        let result = import(&archive, &t);
        assert!(
            matches!(result, Err(ImportError::TooManyFiles(_))),
            "{result:?}"
        );
        assert!(archive.exists());
        assert!(!skins.join("many").exists());
        // A declared size over the limit: patch the central directory's sizes.
        let mut bytes = raw_zip(&[("a.png", b"xx")]);
        let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        // Uncompressed size sits at offset 24 of the central header.
        bytes[central + 24..central + 28].copy_from_slice(&u32::MAX.to_le_bytes());
        let big = temp.0.join("big.osk");
        fs::write(&big, &bytes).unwrap();
        let result = import(&big, &t);
        assert!(
            matches!(result, Err(ImportError::TooLarge(_))),
            "{result:?}"
        );
        assert!(big.exists());
        assert!(!skins.join("big").exists());
        assert!(
            skins.read_dir().map_or(true, |mut d| d.next().is_none()),
            "no folder is left"
        );
    }

    #[test]
    fn macos_metadata_is_left_out_of_a_skin() {
        let temp = Temp::new("osk-macosx");
        let (_, dir) = skin_import(
            &temp,
            "x.osk",
            &[
                ("MySkin/skin.ini", b"[General]\nName: Mac\n"),
                ("MySkin/a.png", b"p"),
                ("__MACOSX/MySkin/._a.png", b"r"),
            ],
        );
        assert_eq!(dir.file_name().unwrap(), "Mac");
        assert!(dir.join("a.png").exists());
        assert!(!dir.join("__MACOSX").exists());
        assert!(!dir.join("MySkin").exists());
    }

    #[test]
    fn a_beatmap_with_one_top_folder_is_not_stripped() {
        let temp = Temp::new("osz-nostrip");
        let archive = temp.0.join("set.osz");
        fs::write(&archive, raw_zip(&[("Folder/a.osu", b"x")])).unwrap();
        let t = targets(&temp.0);
        assert!(matches!(import(&archive, &t), Ok(Kind::Beatmap)));
        assert!(t.songs.unwrap().join("set/Folder/a.osu").exists());
    }

    #[test]
    fn a_replay_is_copied_without_overwriting() {
        let temp = Temp::new("osr");
        let t = targets(&temp.0);
        let replays = t.replays.clone().unwrap();
        for _ in 0..2 {
            let file = temp.0.join("r.osr");
            fs::write(&file, b"replay").unwrap();
            assert!(matches!(import(&file, &t), Ok(Kind::Replay)));
            assert!(!file.exists());
        }
        assert_eq!(fs::read(replays.join("r.osr")).unwrap(), b"replay");
        assert_eq!(fs::read(replays.join("r (2).osr")).unwrap(), b"replay");
    }

    #[test]
    fn traversing_names_never_leave_the_folder() {
        let temp = Temp::new("slip");
        let archive = temp.0.join("evil.osz");
        let entries: [(&str, &[u8]); 3] = [
            ("../evil.txt", b"no"),
            ("..\\evil2.txt", b"no"),
            ("ok.osu", b"y"),
        ];
        fs::write(&archive, raw_zip(&entries)).unwrap();
        let t = targets(&temp.0);
        let _ = import(&archive, &t);
        let songs = t.songs.unwrap();
        assert!(!songs.join("evil.txt").exists());
        assert!(!songs.parent().unwrap().join("evil.txt").exists());
        assert!(!songs.parent().unwrap().join("evil2.txt").exists());
        assert!(!temp.0.join("evil.txt").exists());
        // Whatever the reader dropped, only the safe file may be written.
        if let Ok(data) = fs::read(songs.join("evil/ok.osu")) {
            assert_eq!(data, b"y");
        }
    }

    #[test]
    fn a_failed_import_keeps_the_source() {
        let temp = Temp::new("fail");
        let t = targets(&temp.0);
        let bad = temp.0.join("bad.osz");
        fs::write(&bad, b"not a zip").unwrap();
        assert!(import(&bad, &t).is_err());
        assert!(bad.exists());
        // Nothing is left half extracted.
        assert!(!t.songs.clone().unwrap().join("bad").exists());
        let empty = temp.0.join("empty.osz");
        fs::write(&empty, raw_zip(&[])).unwrap();
        assert!(matches!(import(&empty, &t), Err(ImportError::Empty)));
        assert!(empty.exists());
        let other = temp.0.join("notes.txt");
        fs::write(&other, b"x").unwrap();
        assert!(matches!(import(&other, &t), Err(ImportError::Unsupported)));
        assert!(other.exists());
        let map = temp.0.join("m.osz");
        fs::write(&map, raw_zip(&[("a.osu", b"x")])).unwrap();
        assert!(matches!(
            import(&map, &Targets::default()),
            Err(ImportError::NoFolder)
        ));
        assert!(map.exists());
    }

    #[test]
    fn the_thread_reports_each_file() {
        let temp = Temp::new("thread");
        let importer = Importer::spawn().unwrap();
        let archive = temp.0.join("t.osz");
        fs::write(&archive, raw_zip(&[("a.osu", b"x")])).unwrap();
        assert!(importer.submit(Job {
            path: archive,
            targets: targets(&temp.0),
        }));
        let report = loop {
            if let Some(report) = importer.poll() {
                break report;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(matches!(report.result, Ok(Kind::Beatmap)));
        assert_eq!(variant(&report.result), 1);
        // The folder it went into: a press on the toast leads to the set.
        assert_eq!(report.folder.as_deref(), Some("t"));
    }

    #[test]
    fn every_variant_has_toast_keys() {
        assert_eq!(toast_keys().len(), 37);
        assert_eq!(usize::from(TOAST_SKIN), 14);
        assert_eq!(usize::from(TOAST_ASSOC_FAILED), 18);
        assert_eq!(usize::from(TOAST_SKIN_FAILED), 24);
        assert_eq!(usize::from(TOAST_PRESET_SKIN), 25);
        assert_eq!(usize::from(TOAST_AUDIO_SUBSTITUTE), toast_keys().len() - 1);
        assert_eq!(
            toast_keys()[usize::from(TOAST_RESULTS_LAYOUT_IMPORTED)].0,
            "import-results-layout-imported"
        );
        assert_eq!(
            toast_keys()[usize::from(TOAST_AUDIO_FAILED)].0,
            "audio-trouble-failed"
        );
        assert_eq!(usize::from(TOAST_SCREENSHOT_UNSUPPORTED), 21);
        assert_eq!(
            toast_keys()[usize::from(TOAST_SKIN_EXPORTED)].0,
            "skin-exported"
        );
        assert_eq!(
            toast_keys()[usize::from(TOAST_SCREENSHOT_SAVED)].0,
            "toast-screenshot-saved"
        );
        assert_eq!(
            toast_keys()[usize::from(TOAST_ASSOC_OFFER)].0,
            "file-assoc-offer"
        );
        assert_eq!(toast_keys()[usize::from(TOAST_ASSOC_ON)].0, "file-assoc-on");
        assert_eq!(
            toast_keys()[usize::from(TOAST_ASSOC_OFF)].0,
            "file-assoc-off"
        );
        assert_eq!(usize::from(TOAST_PIN_FULL), 8);
        assert_eq!(usize::from(crate::shell::TOAST_UPDATE_READY), 10);
        assert_eq!(usize::from(TOAST_LAYOUT_OFFER), 13);
        assert_eq!(
            toast_keys()[usize::from(TOAST_IMPORT_FAILED)].0,
            "import-failed"
        );
        assert_eq!(variant(&Ok(Kind::HudLayout)), TOAST_LAYOUT_IMPORTED);
        assert_eq!(
            toast_keys()[usize::from(TOAST_LAYOUT_EXPORTED)].0,
            "hud-layouts-exported"
        );
        assert_eq!(variant(&Err(ImportError::Unsupported)), 5);
        assert_eq!(variant(&Err(ImportError::Empty)), 4);
    }
}
