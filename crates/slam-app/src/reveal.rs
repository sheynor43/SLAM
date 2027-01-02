//! Shows a file in the system's file manager (ADR-0154): selected in its folder where the
//! system can, else the folder opened. A file that is gone by then has its folder opened.
//! Runs on its own thread: the caller never waits.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Shows `path` in the file manager, on a thread named `slam-reveal`.
pub fn reveal(path: PathBuf) {
    // Unit tests click the toast; they must not open the tester's file manager.
    if cfg!(test) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("slam-reveal".to_owned())
        .spawn(move || {
            if let Err(e) = reveal_now(&path) {
                tracing::warn!("cannot show {}: {e}", path.display());
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("reveal: cannot start the thread: {e}");
    }
}

/// Opens the folder `path` in the file manager, creating it first when it is missing, on a
/// thread named `slam-reveal`.
pub fn open_folder(path: PathBuf) {
    if cfg!(test) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("slam-reveal".to_owned())
        .spawn(move || {
            if let Err(e) = std::fs::create_dir_all(&path) {
                tracing::warn!("cannot create {}: {e}", path.display());
                return;
            }
            if let Err(e) = open_now(&path) {
                tracing::warn!("cannot open {}: {e}", path.display());
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("open folder: cannot start the thread: {e}");
    }
}

/// Opens the file `path` with the system's opener, on a thread named `slam-reveal`.
pub fn open_file(path: PathBuf) {
    if cfg!(test) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("slam-reveal".to_owned())
        .spawn(move || {
            if !path.is_file() {
                tracing::warn!("{} does not exist: nothing to open", path.display());
                return;
            }
            if let Err(e) = open_now(&path) {
                tracing::warn!("cannot open {}: {e}", path.display());
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("open file: cannot start the thread: {e}");
    }
}

/// What is left to show of a path.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    /// It is there: selected in its folder.
    Item(PathBuf),
    /// It was moved or deleted: the folder it was in, or the one above it when that went too.
    Folder(PathBuf),
}

fn target(path: &Path) -> Option<Target> {
    if path.symlink_metadata().is_ok() {
        return Some(Target::Item(path.to_path_buf()));
    }
    path.ancestors()
        .skip(1)
        .take(2)
        .find(|folder| folder.is_dir())
        .map(|folder| Target::Folder(folder.to_path_buf()))
}

fn reveal_now(path: &Path) -> std::io::Result<()> {
    // The file manager has a working folder of its own.
    let path = std::path::absolute(path)?;
    match target(&path) {
        Some(Target::Item(item)) => show_item(&item),
        Some(Target::Folder(folder)) => {
            tracing::warn!(
                "{} is gone: opening {} instead",
                path.display(),
                folder.display()
            );
            open_now(&folder)
        }
        None => Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "neither the file nor its folder exists",
        )),
    }
}

/// Shows `item`, which exists, selected in its folder. On Windows through the shell itself,
/// with `explorer` as the fallback.
fn show_item(item: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        match windows_shell::select(item) {
            Ok(()) => return Ok(()),
            Err(e) => tracing::warn!("the shell cannot show {}: {e}", item.display()),
        }
        // `explorer` opens the Documents folder for a path this long and says nothing.
        if windows_shell::units(item).len() >= MAX_PATH {
            return open_now(item.parent().unwrap_or(item));
        }
    }
    run_first_success(commands(item))
}

/// Opens the folder or the file `path`. On Windows through the shell itself, with `explorer`
/// as the fallback: given a path it cannot read (a `\\?\` one, or one with `/`), `explorer`
/// opens the Documents folder instead and says nothing.
fn open_now(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    match windows_shell::open(path) {
        Ok(()) => return Ok(()),
        Err(e) => tracing::warn!("the shell cannot open {}: {e}", path.display()),
    }
    run_first_success(folder_commands(path))
}

/// The longest path, with its closing zero, that `explorer` reads.
#[cfg(windows)]
const MAX_PATH: usize = 260;

/// The Windows shell's own calls.
#[cfg(windows)]
mod windows_shell {
    use std::io::{Error, Result};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName};
    use windows::core::PCWSTR;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    /// `path` as the shell reads it, without a closing zero.
    pub(super) fn units(path: &Path) -> Vec<u16> {
        super::shell_units(path.as_os_str().encode_wide().collect())
    }

    /// Ends the thread's use of COM.
    struct Com;

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: balances the successful `CoInitializeEx` of `select`, on its thread.
            unsafe { CoUninitialize() };
        }
    }

    /// Opens the folder `item` is in and selects it there.
    pub(super) fn select(item: &Path) -> Result<()> {
        let mut name = units(item);
        name.push(0);
        // SAFETY: no reserved pointer; balanced by `Com`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(Error::other)?;
        let _com = Com;
        let mut id: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `name` ends with a zero and outlives the call; `id` is written before it
        // is read, and freed once below.
        unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut id, 0, None) }
            .map_err(Error::other)?;
        // With no children named, the item itself is selected in its parent.
        // SAFETY: `id` is the list the shell gave for the item.
        let shown = unsafe { SHOpenFolderAndSelectItems(id, None, 0) };
        // SAFETY: the list is ours and not used after this.
        unsafe { ILFree(Some(id)) };
        shown.map_err(Error::other)
    }

    /// Opens `path` as a double click would.
    pub(super) fn open(path: &Path) -> Result<()> {
        let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
        let mut file = units(path);
        file.push(0);
        // SAFETY: both strings end with a zero and outlive the call; no window is named.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // Above 32 is success; the rest are error codes.
        if result as isize > 32 {
            Ok(())
        } else {
            Err(Error::other(format!("ShellExecuteW: {}", result as isize)))
        }
    }
}

/// A path as the Windows shell and `explorer` read it, in UTF-16 units so that a name that
/// is not valid Unicode passes unchanged: without the `\\?\` prefix a canonical path has
/// (`\\?\UNC\` back to `\\`; a volume's `\\?\Volume{…}` stays), with `\` for every `/`,
/// and without a trailing `\` but a drive's own (`C:\`).
#[cfg(any(windows, test))]
fn shell_units(path: Vec<u16>) -> Vec<u16> {
    const SEPARATOR: u16 = b'\\' as u16;
    let starts = |prefix: &str| {
        let prefix: Vec<u16> = prefix.encode_utf16().collect();
        path.starts_with(&prefix).then_some(prefix.len())
    };
    let mut units = if let Some(len) = starts(r"\\?\UNC\") {
        [&[SEPARATOR, SEPARATOR], &path[len..]].concat()
    } else if let Some(len) =
        starts(r"\\?\").filter(|&len| path.get(len + 1) == Some(&u16::from(b':')))
    {
        path[len..].to_vec()
    } else {
        path
    };
    for unit in &mut units {
        if *unit == u16::from(b'/') {
            *unit = SEPARATOR;
        }
    }
    while units.len() > 3 && units.last() == Some(&SEPARATOR) {
        units.pop();
    }
    units
}

/// The argument `explorer` takes to open `path`, or to `select` it in its folder. Only the
/// path is in quotes: `explorer` does not read `"/select,C:\a b"`, which quoting the argument
/// as a whole gives, and a comma outside quotes ends the path. Either way it opens the
/// Documents folder. A path on Windows has no quotes of its own.
#[cfg(any(windows, test))]
fn explorer_argument(path: Vec<u16>, select: bool) -> Vec<u16> {
    let start = if select { "/select,\"" } else { "\"" };
    start
        .encode_utf16()
        .chain(shell_units(path))
        .chain([u16::from(b'"')])
        .collect()
}

#[cfg(windows)]
fn explorer(path: &Path, select: bool) -> Command {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    let argument = explorer_argument(path.as_os_str().encode_wide().collect(), select);
    let mut c = Command::new("explorer");
    c.raw_arg(std::ffi::OsString::from_wide(&argument));
    c
}

fn run_first_success(commands: Vec<Command>) -> std::io::Result<()> {
    for mut command in commands {
        let status = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status {
            // `explorer` exits with 1 on success too.
            Ok(status) if status.success() || cfg!(windows) => return Ok(()),
            Ok(status) => tracing::debug!("reveal: {command:?} ended with {status}"),
            Err(e) => tracing::debug!("reveal: {command:?}: {e}"),
        }
    }
    Err(std::io::Error::other("no file manager answered"))
}

/// The commands that show `path`, in the order they are tried.
#[cfg(windows)]
fn commands(path: &Path) -> Vec<Command> {
    vec![explorer(path, true)]
}

/// The commands that show `path`, in the order they are tried.
#[cfg(target_os = "macos")]
fn commands(path: &Path) -> Vec<Command> {
    let mut c = Command::new("open");
    c.arg("-R").arg(path);
    vec![c]
}

/// The commands that show `path`, in the order they are tried.
#[cfg(not(any(windows, target_os = "macos")))]
fn commands(path: &Path) -> Vec<Command> {
    // The freedesktop file manager interface selects the file; `xdg-open` on the folder is
    // the fallback.
    let mut show = Command::new("dbus-send");
    show.args([
        "--session",
        "--print-reply",
        "--dest=org.freedesktop.FileManager1",
        "--type=method_call",
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1.ShowItems",
    ])
    .arg(format!("array:string:{}", file_uri(path)))
    .arg("string:");
    let mut open = Command::new("xdg-open");
    open.arg(path.parent().unwrap_or(path));
    vec![show, open]
}

/// The commands that open the folder or the file `path`, in the order they are tried.
#[cfg(windows)]
fn folder_commands(path: &Path) -> Vec<Command> {
    vec![explorer(path, false)]
}

/// The commands that open the folder or the file `path`, in the order they are tried.
#[cfg(not(windows))]
fn folder_commands(path: &Path) -> Vec<Command> {
    let mut c = Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    c.arg(path);
    vec![c]
}

/// `path` as a `file://` URI, the bytes outside the unreserved set and `/` escaped: a comma
/// too, which `dbus-send` would take for the end of an array's item.
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_escape_spaces_and_non_ascii() {
        assert_eq!(
            file_uri(Path::new("/home/a b/Реплей.osr")),
            "file:///home/a%20b/%D0%A0%D0%B5%D0%BF%D0%BB%D0%B5%D0%B9.osr"
        );
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn a_comma_in_a_file_uri_is_escaped() {
        assert_eq!(
            file_uri(Path::new("/r/a, b [x] #1 100%.osr")),
            "file:///r/a%2C%20b%20%5Bx%5D%20%231%20100%25.osr"
        );
    }

    #[test]
    fn windows_paths_lose_the_long_prefix_forward_slashes_and_the_trailing_separator() {
        let shown = |text: &str| String::from_utf16(&shell_units(units(text))).unwrap();
        assert_eq!(
            shown(r"\\?\C:\Users\Матвей\AppData\Roaming\SLAM"),
            r"C:\Users\Матвей\AppData\Roaming\SLAM"
        );
        assert_eq!(shown(r"\\?\UNC\server\share\SLAM"), r"\\server\share\SLAM");
        assert_eq!(shown(r"\\?\Volume{1-2}\SLAM"), r"\\?\Volume{1-2}\SLAM");
        assert_eq!(shown("D:/Games/SLAM/"), r"D:\Games\SLAM");
        assert_eq!(shown(r"C:\"), r"C:\");
        assert_eq!(shown(r"C:\Games\SLAM"), r"C:\Games\SLAM");
    }

    #[test]
    fn explorer_gets_the_path_alone_in_quotes() {
        let line = |text: &str, select| String::from_utf16(&explorer_argument(units(text), select));
        for (path, wanted) in [
            (r"C:\My games\a b.osr", r#"/select,"C:\My games\a b.osr""#),
            (r"C:\Игры\Реплей.osr", r#"/select,"C:\Игры\Реплей.osr""#),
            (r"C:\r\a, b (x).osr", r#"/select,"C:\r\a, b (x).osr""#),
            (
                r"C:\r\夜に駆ける 🎵 & 100%.osr",
                r#"/select,"C:\r\夜に駆ける 🎵 & 100%.osr""#,
            ),
            (r"\\?\D:\r/x.osr", r#"/select,"D:\r\x.osr""#),
        ] {
            assert_eq!(line(path, true).unwrap(), wanted);
        }
        assert_eq!(line(r"C:\a,b", false).unwrap(), r#""C:\a,b""#);
    }

    #[test]
    fn a_name_that_is_not_unicode_reaches_explorer_unchanged() {
        // A lone surrogate, which Windows allows in a name.
        let mut path = units(r"C:\r\");
        path.push(0xD800);
        assert!(explorer_argument(path, true).contains(&0xD800));
    }

    #[test]
    fn a_missing_file_gives_the_nearest_folder_left() {
        let root = std::env::temp_dir().join(format!("slam-reveal-{}", std::process::id()));
        let folder = root.join("replays, мои");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a b.osr");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(target(&file), Some(Target::Item(file.clone())));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(target(&file), Some(Target::Folder(folder.clone())));
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(target(&file), Some(Target::Folder(root.clone())));
        std::fs::remove_dir(&root).unwrap();
        assert_eq!(target(&file), None);
    }

    #[test]
    fn every_system_has_a_command_opening_the_folder() {
        let commands = folder_commands(Path::new("/data/slam"));
        assert_eq!(commands.len(), 1);
        // `Debug` doubles a backslash; Windows' `explorer` gets backslashes.
        let shown = format!("{:?}", commands[0]).replace(r"\\", r"\");
        let wanted = if cfg!(windows) {
            r"\data\slam"
        } else {
            "/data/slam"
        };
        assert!(shown.contains(wanted), "{shown}");
    }

    #[test]
    fn every_system_has_a_command_naming_the_file_or_its_folder() {
        let path = Path::new("/data/replays/x.osr");
        let commands = commands(path);
        assert!(!commands.is_empty());
        let shown = format!("{:?}", commands[0]);
        assert!(shown.contains("x.osr"), "{shown}");
        if !cfg!(windows) && !cfg!(target_os = "macos") {
            assert!(format!("{:?}", commands[1]).contains("/data/replays"));
        }
    }
}
