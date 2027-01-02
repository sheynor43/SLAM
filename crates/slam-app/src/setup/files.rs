//! Putting the game's files in a folder and taking them away (ADR-0284). The new is in place
//! and checked before anything old goes, and nothing goes that the record does not name.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{EXE, Links, RECORD, Record, is_plain};

/// Why a folder cannot take the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a full path.
    Relative,
    /// Something that is not a folder is on the way.
    NotFolder,
    /// The player may not write there.
    ReadOnly,
    /// It has a game the installer did not put there.
    Taken,
    /// Too little room on the disk.
    Full,
    /// The game is there already, or the folder is inside its folder.
    Same,
    /// The game's data is there: moving it would take the game along (ADR-0270).
    Data,
}

impl Refusal {
    pub(super) fn key(self) -> &'static str {
        match self {
            Refusal::Relative => "setup-folder-relative",
            Refusal::NotFolder => "setup-folder-not-folder",
            Refusal::ReadOnly => "setup-folder-read-only",
            Refusal::Taken => "setup-folder-taken",
            Refusal::Full => "setup-folder-full",
            Refusal::Same => "setup-folder-same",
            Refusal::Data => "setup-folder-data",
        }
    }

    pub(super) fn error(self) -> io::Error {
        io::Error::other(crate::failure::Failure::known(
            self.key(),
            format!("the folder will not do: {self:?}"),
        ))
    }
}

/// The files to install, by the name they get.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payload {
    pub version: String,
    pub files: Vec<(String, PathBuf)>,
}

impl Payload {
    /// The game this process is: the installer copies itself. On Windows its licences and
    /// symbols go beside it too (ADR-0284): from beside the installer when it was unpacked
    /// from the zip, the licences from inside it when it came alone.
    pub fn of(exe: PathBuf) -> Payload {
        #[cfg(windows)]
        let extras = windows_extras(&exe);
        #[cfg(not(windows))]
        let extras = Vec::new();
        let files = std::iter::once((EXE.to_owned(), exe))
            .chain(extras)
            .collect();
        Payload {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            files,
        }
    }

    pub fn size(&self) -> io::Result<u64> {
        let mut size = 0;
        for (_, source) in &self.files {
            size += fs::metadata(source)?.len();
        }
        Ok(size)
    }
}

/// The licences of this build, inside the program: a `LICENSE` beside the installer may be
/// anything (a downloads folder).
#[cfg(windows)]
const LICENCES: [(&str, &[u8]); 2] = [
    ("LICENSE", include_bytes!("../../../../LICENSE")),
    (
        "THIRD_PARTY_NOTICES",
        include_bytes!("../../../../THIRD_PARTY_NOTICES"),
    ),
];

/// The symbols for the panic backtraces in the game's log (ADR-0143).
#[cfg(windows)]
const SYMBOLS: &str = "slam.pdb";

/// The files beside the game on Windows: the symbols when they are beside the installer (the
/// zip, or the copy it works from), and the licences written out of it into its temporary
/// folder.
#[cfg(windows)]
fn windows_extras(exe: &Path) -> Vec<(String, PathBuf)> {
    let beside = exe.parent().unwrap_or(Path::new("."));
    let mut extras = Vec::new();
    let symbols = beside.join(SYMBOLS);
    if symbols.is_file() {
        extras.push((SYMBOLS.to_owned(), symbols));
    }
    // A folder of each call's own: a file being copied is never written over.
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let out = crate::setup::temp_folder(std::process::id()).join(call.to_string());
    for (name, text) in LICENCES {
        let written = out.join(name);
        let source = fs::create_dir_all(&out)
            .and_then(|()| fs::write(&written, text))
            .map(|()| written)
            .inspect_err(|e| tracing::warn!("install: cannot write out {name}: {e}"))
            .ok();
        extras.extend(source.map(|source| (name.to_owned(), source)));
    }
    extras
}
/// The nearest folder on the way to `folder` that is there.
fn nearest(folder: &Path) -> Option<&Path> {
    folder
        .ancestors()
        .find(|path| fs::symlink_metadata(path).is_ok())
}

/// Whether a file can be made in `folder`: the only answer that holds for every kind of
/// permission.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".slam-probe-{}", std::process::id()));
    let made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if made {
        let _ = fs::remove_file(&probe);
    }
    made
}

/// Whether `folder` can take `needed` bytes of the game; the bytes free there if it can.
pub fn check(folder: &Path, needed: u64) -> Result<u64, Refusal> {
    if !folder.is_absolute() {
        return Err(Refusal::Relative);
    }
    let near = nearest(folder).ok_or(Refusal::NotFolder)?;
    if !near.is_dir() {
        return Err(Refusal::NotFolder);
    }
    let ours = Record::read(folder).is_some_and(|record| record.has(EXE));
    if !ours && fs::symlink_metadata(folder.join(EXE)).is_ok() {
        return Err(Refusal::Taken);
    }
    if !writable(near) {
        return Err(Refusal::ReadOnly);
    }
    // A disk that does not say how much is free is not refused.
    let free = free_space(near).unwrap_or(u64::MAX);
    if free < needed {
        return Err(Refusal::Full);
    }
    Ok(free)
}

/// `path` without links on the way, as far as it is there; on Windows with its long names
/// (`RUNNER~1` is `runneradmin`).
pub(crate) fn real(path: &Path) -> Option<PathBuf> {
    let near = nearest(path)?;
    let rest = path.strip_prefix(near).ok()?;
    Some(near.canonicalize().ok()?.join(rest))
}

/// Whether `path` is `folder` or inside it, whatever links lead there.
pub fn is_within(path: &Path, folder: &Path) -> bool {
    match (real(path), real(folder)) {
        (Some(path), Some(folder)) => path.starts_with(folder),
        _ => path.starts_with(folder),
    }
}

/// [`check`] for moving the game from `from`.
pub fn check_move(from: &Path, to: &Path, needed: u64) -> Result<u64, Refusal> {
    if is_within(to, from) {
        return Err(Refusal::Same);
    }
    check(to, needed)
}

/// Whether the installer may take its files out of `folder`: they are known, and the player
/// has the right to.
pub fn can_remove(folder: &Path) -> io::Result<()> {
    if Record::read(folder).is_none() {
        return Err(io::Error::other(crate::failure::Failure::known(
            "setup-error-record",
            "the installer's list is not there",
        )));
    }
    if !writable(folder) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

#[cfg(unix)]
fn free_space(folder: &Path) -> io::Result<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes())?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` ends in a zero, and `stat` is written whole when the call returns zero.
    let stat = unsafe {
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        stat.assume_init()
    };
    #[allow(clippy::unnecessary_cast)] // The fields differ in width between systems.
    Ok(stat.f_bavail as u64 * stat.f_frsize as u64)
}

#[cfg(windows)]
fn free_space(folder: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `path` ends in a zero, `free` outlives the call, and the other two may be null.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(free)
}

fn staged(folder: &Path, name: &str) -> PathBuf {
    let mut staged = OsString::from(".");
    staged.push(name);
    staged.push(".new");
    folder.join(staged)
}

const CHUNK: usize = 1 << 20;

/// The player's own cancelling, told apart from anything the system says.
#[derive(Debug)]
struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}

impl std::error::Error for Cancelled {}

pub fn cancelled() -> io::Error {
    io::Error::other(Cancelled)
}

/// Whether an error is the player's own cancelling.
pub fn is_cancel(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<Cancelled>())
}

/// Reads into `chunk`, again if a signal came between.
fn read_some(file: &mut File, chunk: &mut [u8]) -> io::Result<usize> {
    loop {
        match file.read(chunk) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            read => return read,
        }
    }
}

/// Copies `source` to `to`, onto the disk, and reads it back.
fn copy_checked(
    source: &Path,
    to: &Path,
    step: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut input = File::open(source)?;
    // A new file: what an earlier try left goes, and a link is not written through.
    remove_file(to)?;
    let mut output = OpenOptions::new().write(true).create_new(true).open(to)?;
    let (mut chunk, mut back) = (vec![0; CHUNK], vec![0; CHUNK]);
    loop {
        let n = read_some(&mut input, &mut chunk)?;
        if n == 0 {
            break;
        }
        output.write_all(&chunk[..n])?;
        step(n as u64)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        output.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    output.sync_all()?;
    drop(output);
    let (mut a, mut b) = (File::open(source)?, File::open(to)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Err(io::Error::other(crate::failure::Failure::known(
            "setup-error-short",
            "the copy is not whole",
        )));
    }
    loop {
        let n = read_some(&mut a, &mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        b.read_exact(&mut back[..n])?;
        if chunk[..n] != back[..n] {
            return Err(io::Error::other(crate::failure::Failure::known(
                "setup-error-verify",
                "the copy is not the same",
            )));
        }
        step(0)?;
    }
}

/// Makes `folder` and what is missing on the way to it; what was made, the outermost first.
fn make_folder(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut missing: Vec<PathBuf> = folder
        .ancestors()
        .take_while(|path| fs::symlink_metadata(path).is_err())
        .map(Path::to_path_buf)
        .collect();
    missing.reverse();
    fs::create_dir_all(folder)?;
    Ok(missing)
}

/// Puts `payload` in `folder`, over an installed one if it is there. `progress` hears how much
/// is done, 0 to 1. Until every file is copied and checked, nothing in place has changed; a
/// failure or `cancel` leaves the folder as it was.
pub fn install(
    payload: &Payload,
    folder: &Path,
    links: Links,
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> io::Result<Record> {
    let total = payload.size()?.max(1);
    check(folder, 0).map_err(Refusal::error)?;
    if !payload.files.iter().all(|(name, _)| is_plain(name)) {
        return Err(io::Error::other(crate::failure::Failure::known(
            "setup-error-path",
            "a file's name leads elsewhere",
        )));
    }
    let before = Record::read(folder);
    for (name, _) in &payload.files {
        let known = before.as_ref().is_some_and(|record| record.has(name));
        if !known && fs::symlink_metadata(folder.join(name)).is_ok() {
            return Err(io::Error::other(
                crate::failure::Failure::known(
                    "setup-error-conflict",
                    format!("{name} is there and is not ours"),
                )
                .with_argument("name", name),
            ));
        }
    }
    let made = make_folder(folder)?;
    let mut copied = 0;
    let staging = (|| {
        for (name, source) in &payload.files {
            copy_checked(source, &staged(folder, name), &mut |n| {
                copied += n;
                progress(copied as f32 / total as f32);
                if cancel.load(Ordering::Relaxed) {
                    return Err(cancelled());
                }
                Ok(())
            })?;
        }
        Ok(())
    })();
    let undo = |e: io::Error| {
        for (name, _) in &payload.files {
            let _ = fs::remove_file(staged(folder, name));
        }
        for folder in made.iter().rev() {
            let _ = fs::remove_dir(folder);
        }
        e
    };
    staging.map_err(undo)?;
    // The record first, with the old names too: whatever stops the renames, a later run knows
    // every file here that is the installer's.
    let mut record = Record {
        version: payload.version.clone(),
        files: payload.files.iter().map(|(name, _)| name.clone()).collect(),
        links,
    };
    let stale: Vec<String> = before
        .as_ref()
        .map(|before| before.files.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|name| !record.has(name))
        .collect();
    if !stale.is_empty() {
        let mut both = record.clone();
        both.files.extend(stale.iter().cloned());
        both.write(folder).map_err(undo)?;
    } else {
        record.write(folder).map_err(undo)?;
    }
    for (i, (name, _)) in payload.files.iter().enumerate() {
        if let Err(e) = fs::rename(staged(folder, name), folder.join(name)) {
            if i == 0 {
                // Nothing has changed yet: the record goes back too.
                let back = match &before {
                    Some(before) => before.write(folder),
                    None => remove_file(&folder.join(RECORD)),
                };
                if let Err(e) = back {
                    tracing::warn!("install: the list stays as it is: {e}");
                }
            }
            return Err(undo(e));
        }
    }
    for name in &stale {
        if let Err(e) = remove_file(&folder.join(name)) {
            tracing::warn!("install: {name} stays: {e}");
            record.files.push(name.clone());
        }
    }
    // The game is in place: what fails from here on does not undo that.
    if !stale.is_empty()
        && let Err(e) = record.write(folder)
    {
        tracing::warn!("install: the list has old names: {e}");
    }
    #[cfg(unix)]
    if let Err(e) = File::open(folder).and_then(|folder| folder.sync_all()) {
        tracing::warn!("install: {} is not synced: {e}", folder.display());
    }
    Ok(record)
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Takes the installer's files out of `folder`, and the folder if nothing else is in it.
/// Whether the folder is gone.
pub fn remove(folder: &Path) -> io::Result<bool> {
    let record = Record::read(folder).ok_or_else(|| {
        io::Error::other(crate::failure::Failure::known(
            "setup-error-record",
            "the installer's list is not there",
        ))
    })?;
    for name in &record.files {
        remove_file(&folder.join(name))?;
        remove_file(&staged(folder, name))?;
    }
    // Last: an interrupted removal can go on from it.
    remove_file(&folder.join(RECORD))?;
    Ok(fs::remove_dir(folder).is_ok())
}
