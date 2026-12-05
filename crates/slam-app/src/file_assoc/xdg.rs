//! The Linux side of the associations (ADR-0204): three files under `$XDG_DATA_HOME` and the
//! tools that read them. Only the home folder is touched.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{desktop_entry, mime_types, mime_xml};

/// The 256 px icon the desktop entry names, from the one the binary is built with.
const ICON: &[u8] = include_bytes!("../../../../assets/icon/slam.png");

/// Runs the tools that refresh the desktop's databases.
pub trait Runner {
    fn run(&mut self, program: &str, args: &[&str]);
}

/// Runs them for real: a missing tool is not an error, a failing one is logged.
pub struct System;

impl Runner for System {
    fn run(&mut self, program: &str, args: &[&str]) {
        let status = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status {
            Ok(status) if status.success() => {
                tracing::debug!(program, "file associations: ran");
            }
            Ok(status) => tracing::warn!(program, %status, "file associations: the tool failed"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                tracing::debug!(program, "file associations: the tool is not installed");
            }
            Err(e) => tracing::warn!(program, "file associations: cannot run the tool: {e}"),
        }
    }
}

/// `$XDG_DATA_HOME`, else `~/.local/share`, with the environment given.
pub fn data_home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
}

/// The player's XDG data folder.
pub fn data_home() -> Option<PathBuf> {
    data_home_from(|name| std::env::var_os(name))
}

struct Files {
    mime: PathBuf,
    desktop: PathBuf,
    icon: PathBuf,
}

fn files(data: &Path) -> Files {
    Files {
        mime: data.join("mime/packages/slam.xml"),
        desktop: data.join("applications/slam.desktop"),
        icon: data.join("icons/hicolor/256x256/apps/slam.png"),
    }
}

fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)
}

fn refresh(data: &Path, runner: &mut dyn Runner) {
    runner.run(
        "update-mime-database",
        &[&data.join("mime").to_string_lossy()],
    );
    runner.run(
        "update-desktop-database",
        &[&data.join("applications").to_string_lossy()],
    );
}

/// Writes the files of `exe` under `data` and refreshes the databases through `runner`.
pub fn register_in(data: &Path, exe: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    write(&files.mime, mime_xml().as_bytes())?;
    write(&files.desktop, desktop_entry(exe).as_bytes())?;
    write(&files.icon, ICON)?;
    refresh(data, runner);
    let mut args = vec!["default", "slam.desktop"];
    args.extend(mime_types());
    runner.run("xdg-mime", &args);
    Ok(())
}

/// Removes the three files under `data` and refreshes the databases.
pub fn unregister_in(data: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    for path in [&files.mime, &files.desktop, &files.icon] {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    refresh(data, runner);
    Ok(())
}

/// Whether the files under `data` are what [`register_in`] writes for `exe`.
pub fn is_current_in(data: &Path, exe: &Path) -> bool {
    let files = files(data);
    let same = |path: &Path, expected: &[u8]| fs::read(path).is_ok_and(|bytes| bytes == expected);
    same(&files.mime, mime_xml().as_bytes())
        && same(&files.desktop, desktop_entry(exe).as_bytes())
        && same(&files.icon, ICON)
}

fn no_data_home() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "neither XDG_DATA_HOME nor HOME is set to an absolute path",
    )
}

/// Registers `exe` as the opener of the kinds, for the player.
pub fn register(exe: &Path) -> io::Result<()> {
    register_in(&data_home().ok_or_else(no_data_home)?, exe, &mut System)
}

/// Takes the registration off.
pub fn unregister() -> io::Result<()> {
    unregister_in(&data_home().ok_or_else(no_data_home)?, &mut System)
}

/// Whether the registration on disk is what [`register`] would write for `exe`.
pub fn is_current(exe: &Path) -> bool {
    data_home().is_some_and(|data| is_current_in(&data, exe))
}
