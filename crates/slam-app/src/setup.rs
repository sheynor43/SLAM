//! Installing the game (ADR-0284). The installer is the game's own file under another name:
//! [`wanted`] says which of the two a start is. This module knows where copies are and keeps
//! their lists; [`files`] puts files in place and takes them away, [`links`] makes the
//! shortcuts, [`data`] deletes the player's data when asked to.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::atomic_file;

pub mod data;
pub mod files;
pub mod links;
pub mod steps;
mod tour;
pub mod window;
pub mod work;

/// The game's folder within the data folder, where Linux installs it by default.
pub const APP_FOLDER: &str = "app";
/// Beside the settings file: the folders the game is installed in.
pub const INSTALLS: &str = "installs.json";
/// In the game's folder: what the installer put there.
pub const RECORD: &str = "slam-install.json";
/// The installed game's file. It never has the version in it: shortcuts name it.
pub const EXE: &str = if cfg!(windows) {
    "slam.exe"
} else {
    "SLAM.AppImage"
};

/// The start of the installer's file name, whatever a browser adds after it.
const SETUP_NAME: &str = "slam-setup";

/// Whether this start is the installer: asked for, or by the name of the file started.
pub fn wanted(args: &[String], exe: Option<&Path>) -> bool {
    if args.iter().any(|arg| arg == "--setup") {
        return true;
    }
    // With a file to open or an option it is the game, whatever its name.
    args.is_empty()
        && exe
            .and_then(Path::file_name)
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.to_lowercase().starts_with(SETUP_NAME))
}

/// Which shortcuts there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Links {
    /// In the application menu or the Start menu.
    pub menu: bool,
    pub desktop: bool,
    /// `slam` in a terminal; Linux only.
    pub command: bool,
    /// The game asks for the faster of two graphics cards; Linux only.
    pub discrete_gpu: bool,
}

/// What the installer put in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    /// The names of its files, all right in the folder.
    pub files: Vec<String>,
    #[serde(default)]
    pub links: Links,
}

/// Whether `name` is a file right in a folder: nothing read from a record may lead out of it.
fn is_plain(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(part)), None) if part == OsStr::new(name)
    )
}

impl Record {
    /// The record of `folder`; `None` when the installer did not put a game there.
    pub fn read(folder: &Path) -> Option<Record> {
        let record: Record = serde_json::from_slice(&fs::read(folder.join(RECORD)).ok()?).ok()?;
        record
            .files
            .iter()
            .all(|name| is_plain(name))
            .then_some(record)
    }

    pub fn write(&self, folder: &Path) -> io::Result<()> {
        atomic_file::write(&folder.join(RECORD), &serde_json::to_vec_pretty(self)?)
    }

    pub fn has(&self, name: &str) -> bool {
        self.files.iter().any(|file| file == name)
    }
}

/// An installed copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub folder: PathBuf,
    pub record: Record,
}

impl Installed {
    pub fn exe(&self) -> PathBuf {
        self.folder.join(EXE)
    }
}

fn folders(config: &Path) -> Vec<PathBuf> {
    fs::read(config.join(INSTALLS))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The copies the list beside the settings knows and that are still there, the last installed
/// first.
pub fn installed(config: &Path) -> Vec<Installed> {
    folders(config)
        .into_iter()
        .filter(|folder| folder.join(EXE).is_file())
        .filter_map(|folder| {
            let record = Record::read(&folder)?;
            Some(Installed { folder, record })
        })
        .collect()
}

/// Notes that the game is in `folder` now and no longer in `gone`. A folder that is not there
/// at the moment stays in the list: its disk may come back.
pub fn note(config: &Path, folder: Option<&Path>, gone: Option<&Path>) -> io::Result<()> {
    let mut all = folders(config);
    all.retain(|known| Some(known.as_path()) != folder && Some(known.as_path()) != gone);
    if let Some(folder) = folder {
        all.insert(0, folder.to_path_buf());
    }
    if all.is_empty() {
        return match fs::remove_file(config.join(INSTALLS)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(config)?;
    atomic_file::write(&config.join(INSTALLS), &serde_json::to_vec_pretty(&all)?)
}

/// Writes the running version in the record beside `exe`: an update from the game replaces
/// the file and not the record. Nothing happens for a copy the installer did not make.
pub fn refresh_version(exe: &Path) {
    let Some(folder) = exe.parent() else { return };
    let Some(mut record) = Record::read(folder) else {
        return;
    };
    let version = env!("CARGO_PKG_VERSION");
    let ours = exe
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| record.has(name));
    if ours && record.version != version {
        record.version = version.to_owned();
        if let Err(e) = record.write(folder) {
            tracing::warn!("install: cannot note the version: {e}");
        }
    }
    // And in Installed apps, which an update from the game does not touch either.
    #[cfg(windows)]
    if ours
        && let Some(places) = links::windows::Places::detect()
        && let Err(e) = links::windows::refresh_entry(&places, folder, version)
    {
        tracing::warn!("install: cannot note the version in Installed apps: {e}");
    }
}

/// Whether the installer at `exe` is the game of one of the `installed` folders: Windows
/// neither deletes nor replaces a running file, so it must work from a copy.
pub fn runs_from(exe: &Path, installed: &[Installed]) -> bool {
    let Some(folder) = exe.parent() else {
        return false;
    };
    installed.iter().any(|game| {
        game.folder
            .as_os_str()
            .eq_ignore_ascii_case(folder.as_os_str())
            && exe
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(EXE))
    })
}

/// The installer's own temporary folder, `slam-setup-<process>` in the system's: the copy of
/// itself it works from when started from the installed game, and the licences it writes
/// out. Taken away when the installer ends ([`leave_temp`]) or by a later run.
#[cfg(windows)]
pub fn temp_folder(process: u32) -> PathBuf {
    std::env::temp_dir().join(format!("{TEMP_PREFIX}{process}"))
}

/// The start of the names of the installer's temporary folders.
#[cfg(windows)]
const TEMP_PREFIX: &str = "slam-setup-";

/// Whether `name` is the name of an installer's temporary folder: the prefix and a number.
#[cfg(any(windows, test))]
fn is_temp_name(name: &str) -> bool {
    name.strip_prefix("slam-setup-")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Takes away the temporary folders earlier runs left, all but the one `exe` runs from.
#[cfg(windows)]
fn clean_temp(exe: &Path) {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = entry.file_name().to_str().is_some_and(is_temp_name);
        // One still in use (a copy running from it) stays: a later run takes it.
        if ours && !exe.starts_with(&path) && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Started from an installed game (its Uninstall button in Installed apps), the installer
/// starts again from a copy in its temporary folder, its symbols beside it, and leaves:
/// `true` when it did. Folders earlier runs left are taken away first.
#[cfg(windows)]
pub fn leave_installed_folder(exe: &Path, args: &[String]) -> bool {
    clean_temp(exe);
    let Some(config) = crate::settings::Dirs::installed().map(|dirs| dirs.config) else {
        return false;
    };
    if !runs_from(exe, &installed(&config)) {
        return false;
    }
    let folder = temp_folder(std::process::id());
    let copy = folder.join("SLAM-Setup.exe");
    let copied = fs::create_dir_all(&folder).and_then(|()| fs::copy(exe, &copy));
    if let Err(e) = copied {
        tracing::warn!("install: cannot copy the installer out of the game: {e}");
        return false;
    }
    let symbols = exe.with_file_name("slam.pdb");
    if symbols.is_file() {
        let _ = fs::copy(&symbols, folder.join("slam.pdb"));
    }
    let mut args = args.to_vec();
    if !args.iter().any(|arg| arg == "--setup") {
        args.push("--setup".to_owned());
    }
    // Not in the game's folder: Windows does not delete a folder a process works in.
    match std::process::Command::new(&copy)
        .args(&args)
        .current_dir(std::env::temp_dir())
        .spawn()
    {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!("install: cannot start the copy: {e}");
            false
        }
    }
}

/// When the installer ends: its temporary folders go a moment after it has, as a running
/// file cannot go while it runs. The one it ran from too, if it is a copy.
#[cfg(windows)]
pub fn leave_temp(exe: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut folders = vec![temp_folder(std::process::id())];
    if let Some(from) = exe.parent().filter(|from| {
        from.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_temp_name)
    }) {
        folders.push(from.to_path_buf());
    }
    let mut script = String::from("ping -n 3 127.0.0.1 >nul");
    for folder in folders.iter().filter(|folder| folder.is_dir()) {
        script.push_str(&format!(" & rmdir /s /q \"{}\"", folder.display()));
    }
    if script.contains("rmdir") {
        // As written: cmd does not read the quotes Rust's own escaping would make.
        let _ = std::process::Command::new("cmd")
            .args(["/d", "/c"])
            .raw_arg(&script)
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}
/// Where the game goes unless the player says otherwise.
pub fn default_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
        Some(PathBuf::from(base).join("Programs").join("SLAM"))
    }
    #[cfg(not(windows))]
    {
        // The usual data folder, not the one the data was moved to.
        let usual = crate::settings::Dirs::installed()?;
        Some(usual.data.join(APP_FOLDER))
    }
}

#[cfg(test)]
mod tests;
