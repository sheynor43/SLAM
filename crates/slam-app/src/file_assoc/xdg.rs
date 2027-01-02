//! The Linux side of the associations (ADR-0204): three files under `$XDG_DATA_HOME` and the
//! tools that read them. Only the home folder is touched.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{desktop_entry, desktop_exec_argument, mime_types, mime_xml};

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

/// The menu entry the installer made (ADR-0284). It shares `slam.desktop` with the
/// associations, so that the menu never shows the game twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Menu {
    /// Whether the game asks for the faster of two graphics cards.
    pub discrete_gpu: bool,
    /// Whether the AppImage unpacks itself to start: there is no FUSE to mount it with.
    pub unpack: bool,
}

const MENU_KEY: &str = "X-SLAM-Menu=true";
/// Before the executable in `Exec`, for an AppImage that cannot mount itself.
const UNPACK: &str = "env APPIMAGE_EXTRACT_AND_RUN=1 ";
const GPU_KEY: &str = "PrefersNonDefaultGPU=true";

impl Menu {
    fn of(entry: &str) -> Option<Menu> {
        let has = |key: &str| entry.lines().any(|line| line == key);
        has(MENU_KEY).then(|| Menu {
            discrete_gpu: has(GPU_KEY),
            unpack: entry
                .lines()
                .any(|line| line.starts_with("Exec=") && line[5..].starts_with(UNPACK)),
        })
    }
}

/// The desktop entry of `exe`: with the file types when `opens` them, with the installer's
/// keys when it is in the menu.
fn entry_text(exe: &Path, opens: bool, menu: Option<Menu>) -> String {
    let mut text = desktop_entry(exe);
    if !opens {
        text = text
            .lines()
            .filter(|line| !line.starts_with("MimeType="))
            .flat_map(|line| [line, "\n"])
            .collect();
    }
    if let Some(menu) = menu {
        if menu.unpack {
            text = text.replacen("Exec=", &format!("Exec={UNPACK}"), 1);
        }
        if menu.discrete_gpu {
            text.push_str(GPU_KEY);
            text.push('\n');
        }
        text.push_str(MENU_KEY);
        text.push('\n');
    }
    text
}

/// Whether SLAM wrote `entry`, for whatever executable: one made by hand is the player's.
fn is_ours(entry: &str) -> bool {
    let plain = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| !line.starts_with("Exec=") && !line.starts_with("MimeType="))
            .filter(|line| *line != MENU_KEY && *line != GPU_KEY)
            .map(str::to_owned)
            .collect()
    };
    plain(entry) == plain(&desktop_entry(Path::new("/slam")))
}

/// Whether the desktop opens the files of the game with `exe`.
pub fn opens_in(data: &Path, exe: &Path) -> bool {
    fs::read_to_string(files(data).desktop).is_ok_and(|entry| {
        starts(&entry, exe) && entry.lines().any(|line| line.starts_with("MimeType="))
    })
}

/// Whether `entry` starts `exe`.
fn starts(entry: &str, exe: &Path) -> bool {
    let exec = format!("{} %F", desktop_exec_argument(&exe.to_string_lossy()));
    entry
        .lines()
        .filter_map(|line| line.strip_prefix("Exec="))
        .any(|line| line.strip_prefix(UNPACK).unwrap_or(line) == exec)
}

/// Puts `exe` in the application menu; the file types stay as they were.
pub fn add_menu_in(data: &Path, exe: &Path, menu: Menu, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    let before = fs::read_to_string(&files.desktop).unwrap_or_default();
    if !before.is_empty() && !is_ours(&before) {
        return Err(io::Error::other(crate::failure::Failure::known(
            "file-assoc-error-entry",
            "a menu entry of that name is not ours",
        )));
    }
    let opens = before.lines().any(|line| line.starts_with("MimeType="));
    write(&files.icon, ICON)?;
    write(
        &files.desktop,
        entry_text(exe, opens, Some(menu)).as_bytes(),
    )?;
    refresh(data, runner);
    Ok(())
}

/// Takes `exe` out of the menu; the files it opens stay its own.
pub fn leave_menu_in(data: &Path, exe: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    let entry = fs::read_to_string(&files.desktop).unwrap_or_default();
    if Menu::of(&entry).is_none() || !starts(&entry, exe) {
        return Ok(());
    }
    if entry.lines().any(|line| line.starts_with("MimeType=")) {
        write(&files.desktop, entry_text(exe, true, None).as_bytes())?;
        refresh(data, runner);
        return Ok(());
    }
    forget_in(data, exe, runner)
}

/// Writes a shortcut to `exe` at `path`, on the desktop: executable, or the desktop asks
/// whether to trust it.
pub fn write_shortcut(data: &Path, path: &Path, exe: &Path, menu: Menu) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(entry) = fs::read_to_string(path)
        && (Menu::of(&entry).is_none() || !is_ours(&entry))
    {
        return Err(io::Error::other(crate::failure::Failure::known(
            "file-assoc-error-shortcut",
            "a shortcut of that name is not ours",
        )));
    }
    write(&files(data).icon, ICON)?;
    write(path, entry_text(exe, false, Some(menu)).as_bytes())?;
    touch_icons(data);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// Removes the shortcut at `path` if it is one to `exe`.
pub fn remove_shortcut(path: &Path, exe: &Path) -> io::Result<()> {
    match fs::read_to_string(path) {
        Ok(entry) if Menu::of(&entry).is_some() && starts(&entry, exe) => fs::remove_file(path),
        _ => Ok(()),
    }
}

/// Takes `exe` out of the menu and off the file types. An entry that starts another copy
/// stays.
pub fn forget_in(data: &Path, exe: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    match fs::read_to_string(&files.desktop) {
        Ok(entry) if starts(&entry, exe) => {}
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    fs::remove_file(&files.desktop)?;
    unregister_in(data, runner)
}

fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // By a rename: a link of that name is replaced, and what it points at stays as it is.
    crate::atomic_file::write(path, contents)
}

/// Makes the folder of the icons newer than its `icon-theme.cache`, if it has one: the icons
/// are looked for in the cache alone until the folder is newer, and a change deeper in it
/// does not make it so. `xdg-icon-resource` does the same.
fn touch_icons(data: &Path) {
    let folder = data.join("icons/hicolor");
    let touched = fs::File::open(&folder)
        .and_then(|folder| folder.set_modified(std::time::SystemTime::now()));
    if let Err(e) = touched {
        tracing::debug!("file associations: the icons' folder keeps its time: {e}");
    }
}

fn refresh(data: &Path, runner: &mut dyn Runner) {
    touch_icons(data);
    // Without types of the player's own it has nothing to do, and says so with an error.
    if data.join("mime/packages").is_dir() {
        runner.run(
            "update-mime-database",
            &[&data.join("mime").to_string_lossy()],
        );
    }
    runner.run(
        "update-desktop-database",
        &[&data.join("applications").to_string_lossy()],
    );
}

/// The installer's menu entry under `data`, if there is one.
pub fn menu_in(data: &Path) -> Option<Menu> {
    Menu::of(&fs::read_to_string(files(data).desktop).ok()?)
}

/// Writes the files of `exe` under `data` and refreshes the databases through `runner`.
pub fn register_in(data: &Path, exe: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    write(&files.mime, mime_xml().as_bytes())?;
    let menu = menu_in(data);
    write(&files.desktop, entry_text(exe, true, menu).as_bytes())?;
    write(&files.icon, ICON)?;
    refresh(data, runner);
    let mut args = vec!["default", "slam.desktop"];
    args.extend(mime_types());
    runner.run("xdg-mime", &args);
    Ok(())
}

/// Removes the three files under `data` and refreshes the databases. A game the installer put
/// in the menu stays there and only stops opening the files.
pub fn unregister_in(data: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    let files = files(data);
    let entry = fs::read_to_string(&files.desktop).unwrap_or_default();
    let in_menu = Menu::of(&entry).is_some();
    if in_menu {
        let kept: String = entry
            .lines()
            .filter(|line| !line.starts_with("MimeType="))
            .flat_map(|line| [line, "\n"])
            .collect();
        write(&files.desktop, kept.as_bytes())?;
    }
    let gone: &[&PathBuf] = if in_menu {
        &[&files.mime]
    } else {
        &[&files.mime, &files.desktop, &files.icon]
    };
    for path in gone {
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
        && same(
            &files.desktop,
            entry_text(exe, true, menu_in(data)).as_bytes(),
        )
        && same(&files.icon, ICON)
}

fn no_data_home() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        crate::failure::Failure::known(
            "file-assoc-error-home",
            "neither XDG_DATA_HOME nor HOME is set to an absolute path",
        ),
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
