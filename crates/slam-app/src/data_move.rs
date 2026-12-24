//! Moving the game's data folder to another place (ADR-0270).
//!
//! The settings file stays where the system wants it; beside it [`POINTER`] names the data
//! folder when it is not the usual one. A move copies the data while the game runs, asks for a
//! restart, and the next start copies what changed since, points at the new folder and only
//! then deletes the old files, each checked to be there. Anything that goes wrong before leaves
//! the data where it was.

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
    Failed(String),
    /// Copied: the next start finishes it.
    Ready,
}

/// What a start found or did, for the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    Moved(PathBuf),
    Failed(String),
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

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Ok(());
    }
    let target = fs::read_link(from)?;
    // A relative one counts from where the link is.
    let target = from
        .parent()
        .map_or(target.clone(), |dir| dir.join(&target));
    std::os::unix::fs::symlink(target, to)
}

#[cfg(not(unix))]
fn copy_link(from: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other(format!("{} is a link", from.display())))
}

/// Whether `from` has to be copied over `to`: not there, another size, or written since.
fn differs(from: &Path, to: &Path) -> io::Result<bool> {
    let Ok(there) = fs::symlink_metadata(to) else {
        return Ok(true);
    };
    let here = fs::metadata(from)?;
    let (ours, theirs) = (here.modified()?, there.modified()?);
    // Windows copies the time too; elsewhere a copy is as new as the moment it was made, and
    // one made within the clock's step of a change may be of what was before it.
    let newer = if cfg!(windows) {
        ours > theirs
    } else {
        ours >= theirs
    };
    Ok(here.len() != there.len() || newer)
}

/// Copies what is in `from` and not yet in `to`. `progress` is told the share done, 0 to 1.
fn copy(from: &Path, to: &Path, progress: &dyn Fn(f32)) -> io::Result<()> {
    let entries = list(from)?;
    let size = |entry: &Entry| match entry.kind {
        // The small ones count for something too.
        Kind::File { size } => size + 4096,
        _ => 0,
    };
    let total = entries.iter().map(size).sum::<u64>().max(1);
    let mut done = 0;
    for entry in &entries {
        let (source, target) = (from.join(&entry.path), to.join(&entry.path));
        let result = match entry.kind {
            Kind::Folder => fs::create_dir_all(&target),
            Kind::Link => copy_link(&source, &target),
            Kind::File { .. } => copy_file(&source, &target),
        };
        match result {
            Ok(()) => {}
            // The game goes on meanwhile and may have deleted it: nothing to move.
            Err(_) if fs::symlink_metadata(&source).is_err() => {}
            Err(e) => {
                return Err(io::Error::new(
                    e.kind(),
                    format!("{}: {e}", source.display()),
                ));
            }
        }
        done += size(entry);
        progress(done as f32 / total as f32);
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if !differs(from, to)? {
        return Ok(());
    }
    fs::copy(from, to)?;
    // On the disk before the original goes. A read-only copy cannot be opened to write.
    if let Ok(file) = fs::File::options().write(true).open(to) {
        file.sync_all()?;
    }
    Ok(())
}

/// Deletes from `from` what is in `to`, and the folders that are left empty. What is not
/// there, or cannot be deleted, stays.
fn delete_moved(from: &Path, to: &Path) -> io::Result<()> {
    let entries = list(from)?;
    // What is inside a folder comes after it in the list.
    for entry in entries.iter().rev() {
        let (source, target) = (from.join(&entry.path), to.join(&entry.path));
        let there = fs::symlink_metadata(&target);
        let result = match entry.kind {
            Kind::Folder => fs::remove_dir(&source),
            Kind::File { size } if there.as_ref().is_ok_and(|t| t.len() == size) => {
                fs::remove_file(&source)
            }
            Kind::Link if there.is_ok() => fs::remove_file(&source),
            _ => Err(io::Error::other("it is not in the new folder")),
        };
        if let Err(e) = result {
            tracing::warn!("data folder: {} stays: {e}", source.display());
        }
    }
    // Only when nothing is left in it.
    let _ = fs::remove_dir(from);
    Ok(())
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
    let pending = dirs.config.join(PENDING);
    let from = dirs
        .data
        .to_str()
        .ok_or_else(|| io::Error::other("the folder's name is not text"))?;
    let existed = to.is_dir();
    let copied = fs::create_dir_all(to)
        .and_then(|()| copy(&dirs.data, to, progress))
        .and_then(|()| write(&pending, format!("{from}\n{}\n", to.display()).as_bytes()));
    if copied.is_err() {
        let _ = fs::remove_file(&pending);
        // It was free before: what is in it is this copy.
        for entry in list(to).unwrap_or_default().iter().rev() {
            let path = to.join(&entry.path);
            let _ = match entry.kind {
                Kind::Folder => fs::remove_dir(&path),
                _ => fs::remove_file(&path),
            };
        }
        if !existed {
            let _ = fs::remove_dir(to);
        }
    }
    copied
}

/// Finishes the move `usual` has pending, if any; `usual` are the directories without a
/// pointer. `None`: there is none.
fn finish_in(usual: &Dirs) -> Option<Report> {
    let pending = usual.config.join(PENDING);
    let text = fs::read_to_string(&pending).ok()?;
    let mut lines = text.lines().map(PathBuf::from);
    let (Some(from), Some(to)) = (lines.next(), lines.next()) else {
        let _ = fs::remove_file(&pending);
        return None;
    };
    let pointer = usual.config.join(POINTER);
    let moved = || -> io::Result<()> {
        // Stopped after the switch, only the old files are left to delete.
        if read_pointer(usual).as_deref() != Some(&*to) {
            if !to.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{} is not there", to.display()),
                ));
            }
            copy(&from, &to, &|_| {})?;
            write(&pointer, format!("{}\n", to.display()).as_bytes())?;
        }
        if let Err(e) = delete_moved(&from, &to) {
            tracing::warn!("data folder: the old files stay: {e}");
        }
        Ok(())
    };
    let result = moved();
    let _ = fs::remove_file(&pending);
    Some(match result {
        Ok(()) => Report::Moved(to),
        Err(e) => Report::Failed(e.to_string()),
    })
}

/// Finishes a move the last run began. Call at the start, before anything asks for
/// [`Dirs::detect`] or opens a file of the data folder.
pub fn finish() {
    let Some(usual) = Dirs::usual().filter(|dirs| !dirs.portable) else {
        return;
    };
    if let Some(done) = finish_in(&usual) {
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
            Event::Failed(e.to_string())
        }
    });
}

#[cfg(test)]
mod tests;
