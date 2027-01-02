//! Moving the game's data folder to another place (ADR-0270).
//!
//! The settings file stays where the system wants it; beside it [`POINTER`] names the data
//! folder when it is not the usual one. A move copies the data while the game runs, asks for a
//! restart, and the next start copies what changed since, points at the new folder and only
//! then deletes the old files, each checked to be there. Anything that goes wrong before leaves
//! the data where it was.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use crate::atomic_file::write;
use crate::settings::Dirs;
use crate::settings::dirs::{MARKERS, POINTER, read_pointer};

/// A move begun and not finished: the old folder and the new one, a line each.
const PENDING: &str = MARKERS[1];

/// Why a folder cannot take the data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The data is beside the executable, where the `portable` file put it.
    Portable,
    /// It is the data folder, or inside it, or holds it.
    Same,
    /// It has a folder of the game with something in it.
    Taken,
    /// Its path is not text the pointer can hold.
    Name,
}

/// What the running game is told of a move.
#[derive(Debug)]
pub enum Event {
    Started,
    Refused(Refusal),
    Failed(crate::failure::Failure),
    /// Copied: the next start finishes it.
    Ready,
}

/// What a start found or did, for the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    Moved(PathBuf),
    Failed(crate::failure::Failure),
    /// The new folder was not there any more: all stays where it was.
    Gone(PathBuf),
    /// The folder the pointer names is not there: the usual one is used for now.
    Missing(PathBuf),
}

static REPORT: Mutex<Option<Report>> = Mutex::new(None);

fn report(report: Report) {
    if let Ok(mut slot) = REPORT.lock() {
        *slot = Some(report);
    }
}

/// What the start has to say, once.
pub fn take_report() -> Option<Report> {
    REPORT.lock().ok()?.take()
}

/// Something in the data folder, by its path from there.
#[derive(Debug)]
struct Entry {
    path: PathBuf,
    kind: Kind,
}

#[derive(Debug)]
enum Kind {
    Folder,
    File {
        size: u64,
    },
    /// Never followed: what it points at is not the game's.
    Link,
}

/// Whether `name`, right in the data folder, stays: the settings and the move's own files,
/// which on Windows are in the same folder.
fn stays(name: &std::ffi::OsStr) -> bool {
    name == crate::settings::FILE_NAME
        || name == "slam.toml.tmp"
        || name == crate::settings::dirs::PORTABLE_MARKER
        || MARKERS.iter().any(|marker| name == *marker)
        // The installed game and the list of where it is (ADR-0284): shortcuts name them.
        || name == crate::setup::APP_FOLDER
        || name == crate::setup::INSTALLS
}

/// Everything in `root` that moves, a folder before what is in it.
fn list(root: &Path) -> io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            if folder.as_os_str().is_empty() && stays(&entry.file_name()) {
                continue;
            }
            let path = folder.join(entry.file_name());
            // Of the entry itself, not of what a link points at.
            let meta = entry.metadata()?;
            let kind = if meta.file_type().is_symlink() {
                Kind::Link
            } else if meta.is_dir() {
                folders.push(path.clone());
                Kind::Folder
            } else {
                Kind::File { size: meta.len() }
            };
            found.push(Entry { path, kind });
        }
    }
    Ok(found)
}

/// `path` without `.` and `..`, by its words alone.
#[cfg(unix)]
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// Makes the link `path` of `from` in `to`: one to something that moves too points at it in
/// its new place, any other at what it did.
#[cfg(unix)]
fn copy_link(from: &Path, to: &Path, path: &Path) -> io::Result<()> {
    let link = from.join(path);
    let target = fs::read_link(&link)?;
    let joined = link.parent().unwrap_or(from).join(&target);
    // Where it leads, with every link on the way followed; one that leads nowhere by its words.
    let whole = fs::canonicalize(&joined).unwrap_or_else(|_| plain(&joined));
    let root = fs::canonicalize(from)?;
    let target = match whole.strip_prefix(&root) {
        Ok(_) if target.is_relative() => target,
        Ok(inside) => to.join(inside),
        // As the player wrote it, unless it counts from a folder that goes.
        Err(_) if target.is_absolute() => target,
        Err(_) => whole,
    };
    let new = to.join(path);
    match fs::remove_file(&new) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    std::os::unix::fs::symlink(target, new)
}

#[cfg(not(unix))]
fn copy_link(_: &Path, _: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other(crate::failure::Failure::known(
        "data-error-link",
        "cannot move a symbolic link",
    )))
}

/// Whether both files hold the same bytes.
fn same(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (fs::File::open(a)?, fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut left, mut right) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let read = io::Read::read(&mut a, &mut left)?;
        if read == 0 {
            return Ok(true);
        }
        io::Read::read_exact(&mut b, &mut right[..read])?;
        if left[..read] != right[..read] {
            return Ok(false);
        }
    }
}

/// What a move made in the new folder, by the paths from there: only that is ever written
/// over or cleaned up. A set in the order of the paths, a folder before what is in it.
type Made = BTreeSet<PathBuf>;

/// Copies what is in `from` to `to` and notes it in `made`. What is there already is checked
/// byte by byte when the move made it, and stops the move when it did not. `progress` is told
/// the share done, 0 to 1.
fn copy(from: &Path, to: &Path, made: &mut Made, progress: &dyn Fn(f32)) -> io::Result<()> {
    let entries = list(from)?;
    let size = |entry: &Entry| match entry.kind {
        // The small ones count for something too.
        Kind::File { size } => size + 4096,
        _ => 0,
    };
    let total = entries.iter().map(size).sum::<u64>().max(1);
    let mut done = 0;
    for entry in &entries {
        match copy_entry(from, to, entry, made) {
            Ok(()) => {}
            // The game goes on meanwhile and may have deleted it: nothing to move.
            Err(_) if fs::symlink_metadata(from.join(&entry.path)).is_err() => {}
            Err(e) => {
                return Err(io::Error::new(
                    e.kind(),
                    crate::failure::Failure::from(e).at(&from.join(&entry.path)),
                ));
            }
        }
        done += size(entry);
        progress(done as f32 / total as f32);
    }
    Ok(())
}

/// Whether the way to `path` in `root` goes through a link: what is behind it is not the
/// move's.
fn through_link(root: &Path, path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .filter(|part| !part.as_os_str().is_empty())
        .any(|part| {
            fs::symlink_metadata(root.join(part)).is_ok_and(|meta| meta.file_type().is_symlink())
        })
}

fn copy_entry(from: &Path, to: &Path, entry: &Entry, made: &mut Made) -> io::Result<()> {
    let path = &entry.path;
    if through_link(to, path) {
        return Err(io::Error::other(crate::failure::Failure::known(
            "data-error-link-target",
            "a link stands in its way in the new folder",
        )));
    }
    let (source, target) = (from.join(path), to.join(path));
    if path.to_str().is_none_or(|text| text.contains(['\n', '\r'])) {
        return Err(io::Error::other(crate::failure::Failure::known(
            "data-move-name",
            "its name cannot be noted",
        )));
    }
    let there = fs::symlink_metadata(&target).ok();
    let own = made.contains(path);
    if there.is_some() && !own {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    // Before it is made: one that fails half way is cleaned up too.
    made.insert(path.clone());
    // It was something else when it was copied first.
    let kept = there.is_some_and(|there| match entry.kind {
        Kind::Folder => there.is_dir(),
        Kind::File { .. } => there.is_file(),
        Kind::Link => there.file_type().is_symlink(),
    });
    if own && !kept {
        remove(&target)?;
    }
    match entry.kind {
        Kind::Folder if kept => Ok(()),
        Kind::Folder => fs::create_dir(&target),
        Kind::Link => copy_link(from, to, path),
        Kind::File { .. } if kept && same(&source, &target)? => Ok(()),
        Kind::File { .. } => {
            fs::copy(&source, &target)?;
            // On the disk before the original goes. A read-only copy cannot be opened to
            // write.
            if let Ok(file) = fs::File::options().write(true).open(&target) {
                file.sync_all()?;
            }
            Ok(())
        }
    }
}

/// Removes a file, a link or an empty folder; one that is not there is removed.
fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir(path),
        Ok(_) => fs::remove_file(path),
        Err(e) => Err(e),
    };
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Takes back from `to` what the move made there; what others put in stays, with its folder.
fn clean(to: &Path, made: &Made) {
    for path in made.iter().rev().filter(|path| !through_link(to, path)) {
        if let Err(e) = remove(&to.join(path)) {
            tracing::warn!("data folder: {} stays: {e}", to.join(path).display());
        }
    }
}

/// Puts the names in the new folder on the disk, not only the bytes: until then a power cut
/// could lose them.
fn settle(folder: &Path, made: &Made) -> io::Result<()> {
    if cfg!(unix) {
        for path in made.iter().map(|path| folder.join(path)) {
            if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir()) {
                fs::File::open(&path)?.sync_all()?;
            }
        }
        for folder in [Some(folder), folder.parent()].into_iter().flatten() {
            fs::File::open(folder)?.sync_all()?;
        }
    }
    Ok(())
}

/// Deletes from `from` what is the same in `to`, and the folders that are left empty. What is
/// not, or cannot be deleted, stays.
fn delete_moved(from: &Path, to: &Path) -> io::Result<()> {
    let entries = list(from)?;
    // What is inside a folder comes after it in the list.
    for entry in entries.iter().rev() {
        let (source, target) = (from.join(&entry.path), to.join(&entry.path));
        let moved = match entry.kind {
            Kind::Folder => Ok(true),
            Kind::File { .. } => same(&source, &target),
            Kind::Link => Ok(fs::symlink_metadata(&target).is_ok()),
        };
        let result = match moved {
            Ok(true) => remove(&source),
            Ok(false) => Err(io::Error::other("it is not the same in the new folder")),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::warn!("data folder: {} stays: {e}", source.display());
        }
    }
    // Only when nothing is left in it.
    let _ = fs::remove_dir(from);
    Ok(())
}

/// A move begun and not finished, as [`PENDING`] has it: a line for the old folder, one for
/// the new, then one for each thing made there.
struct Pending {
    from: PathBuf,
    to: PathBuf,
    made: Made,
}

impl Pending {
    fn write(&self, file: &Path) -> io::Result<()> {
        let mut text = String::new();
        for path in [&self.from, &self.to].into_iter().chain(&self.made) {
            let path = path
                .to_str()
                .filter(|path| !path.contains(['\n', '\r']))
                .ok_or_else(|| {
                    io::Error::other(crate::failure::Failure::known(
                        "data-move-name",
                        "a folder's name cannot be noted",
                    ))
                })?;
            text.push_str(path);
            text.push('\n');
        }
        write(file, text.as_bytes())
    }

    fn read(file: &Path) -> Option<Pending> {
        let text = fs::read_to_string(file).ok()?;
        let mut lines = text.split_terminator('\n').map(PathBuf::from);
        Some(Pending {
            from: lines.next()?,
            to: lines.next()?,
            made: lines.collect(),
        })
    }
}

/// The game's folder within the folder the player picked: that one itself when it is empty or
/// named as the game, else one of its own in it.
fn place_in(picked: &Path) -> PathBuf {
    let named = picked
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("slam"));
    if named || is_free(picked) {
        picked.to_path_buf()
    } else {
        picked.join(if cfg!(windows) { "SLAM" } else { "slam" })
    }
}

/// Whether nothing but what stays is in `folder`; one that is not there is free too.
fn is_free(folder: &Path) -> bool {
    match fs::read_dir(folder) {
        Ok(entries) => entries.flatten().all(|e| stays(&e.file_name())),
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// Where `dirs`' data would go within `picked`.
fn plan(dirs: &Dirs, picked: &Path) -> Result<PathBuf, Refusal> {
    if dirs.portable {
        return Err(Refusal::Portable);
    }
    let whole = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let (old, picked_whole) = (whole(&dirs.data), whole(picked));
    if picked_whole.starts_with(&old) {
        return Err(Refusal::Same);
    }
    let to = place_in(picked);
    let new = whole(&to);
    if new.starts_with(&old) || old.starts_with(&new) {
        return Err(Refusal::Same);
    }
    if !is_free(&to) {
        return Err(Refusal::Taken);
    }
    match to.to_str() {
        Some(text) if to.is_absolute() && !text.contains(['\n', '\r']) => Ok(to),
        _ => Err(Refusal::Name),
    }
}

/// Copies `dirs`' data to `to` and leaves the rest to the next start.
fn begin(dirs: &Dirs, to: &Path, progress: &dyn Fn(f32)) -> io::Result<()> {
    let existed = to.is_dir();
    fs::create_dir_all(to)?;
    let mut move_ = Pending {
        from: dirs.data.clone(),
        to: to.to_path_buf(),
        made: Made::new(),
    };
    let file = dirs.config.join(PENDING);
    let copied = copy(&dirs.data, to, &mut move_.made, progress).and_then(|()| move_.write(&file));
    if copied.is_err() {
        let _ = fs::remove_file(&file);
        clean(to, &move_.made);
        if !existed {
            let _ = fs::remove_dir(to);
        }
    }
    copied
}

/// Finishes the move `usual` has pending, if any; `usual` are the directories without a
/// pointer. `None`: there is none.
fn finish_in(usual: &Dirs) -> Option<Report> {
    let file = usual.config.join(PENDING);
    let Some(mut pending) = Pending::read(&file) else {
        let _ = fs::remove_file(&file);
        return None;
    };
    // Stopped after the switch, only the old files are left to delete.
    let pointed = read_pointer(usual);
    let switched = if is_usual(usual, &pending.to) {
        // Only a pointer truly gone says so: an unreadable one is not.
        let gone = pointed.is_none()
            && fs::symlink_metadata(usual.config.join(POINTER))
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
        // An earlier version wrote a pointer naming the usual folder itself: also done, and
        // the stale pointer goes.
        let names_it = pointed.as_deref().is_some_and(|p| is_usual(usual, p));
        if names_it {
            let _ = fs::remove_file(usual.config.join(POINTER));
        }
        gone || names_it
    } else {
        pointed.as_deref() == Some(&*pending.to)
    };
    let report = if !switched && !pending.to.is_dir() {
        Report::Gone(pending.to.clone())
    } else if let Err(e) = if switched {
        Ok(())
    } else {
        switch(usual, &mut pending)
    } {
        clean(&pending.to, &pending.made);
        let _ = fs::remove_dir(&pending.to);
        tracing::warn!("data folder: {e}");
        Report::Failed(e.into())
    } else {
        // The songs may have been in it: the settings name their folder whole.
        match follow_songs(usual, &pending)
            .and_then(|()| delete_moved(&pending.from, &pending.to).map_err(|e| e.to_string()))
        {
            Ok(()) => {}
            Err(e) => tracing::warn!("data folder: the old files stay: {e}"),
        }
        Report::Moved(pending.to.clone())
    };
    let _ = fs::remove_file(&file);
    Some(report)
}

/// Whether `folder` is the usual data folder itself.
fn is_usual(usual: &Dirs, folder: &Path) -> bool {
    let whole = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    whole(folder) == whole(&usual.data)
}

/// Copies what changed since the game copied the data, takes out what it deleted since, and
/// points at the new folder.
fn switch(usual: &Dirs, pending: &mut Pending) -> io::Result<()> {
    // What is new is noted before it is made: stopped half way, the next start goes on.
    for entry in list(&pending.from)? {
        if fs::symlink_metadata(pending.to.join(&entry.path)).is_err() {
            pending.made.insert(entry.path);
        }
    }
    pending.write(&usual.config.join(PENDING))?;
    let Pending { from, to, made } = pending;
    copy(from, to, made, &|_| {})?;
    let gone: Vec<PathBuf> = made
        .iter()
        .rev()
        .filter(|path| fs::symlink_metadata(from.join(path)).is_err())
        .cloned()
        .collect();
    for path in gone {
        if !through_link(to, &path) {
            remove(&to.join(&path))?;
        }
        made.remove(&path);
    }
    settle(to, made)?;
    let pointer = usual.config.join(POINTER);
    let before = fs::read(&pointer).ok();
    if is_usual(usual, to) {
        // Back in the usual folder: no pointer is the way to say so.
        match fs::remove_file(&pointer) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    } else {
        write(&pointer, format!("{}\n", to.display()).as_bytes())?;
    }
    if cfg!(unix)
        && let Err(e) = fs::File::open(&usual.config).and_then(|dir| dir.sync_all())
    {
        // Not known to be on the disk: the old files must be the ones in use.
        let _ = match before {
            Some(before) => write(&pointer, &before),
            None => fs::remove_file(&pointer),
        };
        return Err(e);
    }
    Ok(())
}

/// Points the settings at the songs folder's new place, if it was in the data folder.
fn follow_songs(usual: &Dirs, pending: &Pending) -> Result<(), String> {
    let file = usual.settings_file();
    let songs = crate::settings::load(&file).settings.paths.songs;
    let Some(songs) = songs else {
        return Ok(());
    };
    match songs.strip_prefix(&pending.from) {
        Ok(inside) => crate::settings::saver::write_songs(&file, &pending.to.join(inside)),
        Err(_) => Ok(()),
    }
}

/// Waits until no other game runs on `data`; `false` when one still does. The one that asked
/// for the restart may take a moment to close.
fn alone(data: &Path) -> bool {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while crate::instance::is_running(data) {
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

/// Finishes a move the last run began. Call at the start, before anything asks for
/// [`Dirs::detect`] or opens a file of the data folder.
pub fn finish() {
    let Some(usual) = Dirs::usual().filter(|dirs| !dirs.portable) else {
        return;
    };
    let pending = Pending::read(&usual.config.join(PENDING));
    if pending.is_some_and(|pending| !alone(&pending.from)) {
        // It still writes to the old folder, and finishes the move as it restarts.
        tracing::info!("data folder: another game is running, the move waits");
    } else if let Some(done) = finish_in(&usual) {
        report(done);
    } else if let Some(missing) = read_pointer(&usual).filter(|folder| !folder.is_dir()) {
        report(Report::Missing(missing));
    }
}

/// A move under way, on a thread of its own.
pub struct Mover {
    events: Receiver<Event>,
    /// The share copied, in thousandths.
    progress: Arc<AtomicU32>,
}

impl Mover {
    /// Begins moving `dirs`' data to `picked`.
    pub fn start(dirs: Dirs, picked: PathBuf) -> io::Result<Mover> {
        let (tell, events) = channel();
        let progress = Arc::new(AtomicU32::new(0));
        let share = Arc::clone(&progress);
        std::thread::Builder::new()
            .name("slam-data-move".to_owned())
            .spawn(move || run(&dirs, &picked, &share, &tell))?;
        Ok(Mover { events, progress })
    }

    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub fn progress(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.0
    }
}

fn run(dirs: &Dirs, picked: &Path, progress: &AtomicU32, tell: &Sender<Event>) {
    let to = match plan(dirs, picked) {
        Ok(to) => to,
        Err(refusal) => {
            let _ = tell.send(Event::Refused(refusal));
            return;
        }
    };
    let _ = tell.send(Event::Started);
    tracing::info!("data folder: moving to {}", to.display());
    let copied = begin(dirs, &to, &|share| {
        progress.store((share * 1000.0) as u32, Ordering::Relaxed);
    });
    let _ = tell.send(match copied {
        Ok(()) => Event::Ready,
        Err(e) => {
            tracing::warn!("data folder: {e}");
            Event::Failed(e.into())
        }
    });
}

#[cfg(test)]
mod tests;
