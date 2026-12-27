//! Shows a file in the system's file manager (ADR-0154): selected in its folder where the
//! system can, else the folder opened. Runs on its own thread: the caller never waits.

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
            if let Err(e) = open_folder_now(&path) {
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
            if let Err(e) = run_first_success(folder_commands(&path)) {
                tracing::warn!("cannot open {}: {e}", path.display());
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("open file: cannot start the thread: {e}");
    }
}

fn reveal_now(path: &Path) -> std::io::Result<()> {
    run_first_success(commands(path))
}

/// Opens the folder `dir`. On Windows through the shell itself, with `explorer` as the
/// fallback: given a path it cannot read (a `\\?\` one, or one with `/`), `explorer` opens
/// the Documents folder instead and says nothing.
fn open_folder_now(dir: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let shown = shell_path(dir);
        match shell_open(&shown) {
            Ok(()) => return Ok(()),
            Err(e) => tracing::debug!(
                "open folder: the shell cannot open {}: {e}",
                shown.display()
            ),
        }
    }
    run_first_success(folder_commands(dir))
}

/// Asks the Windows shell to open `path` as a double click would.
#[cfg(windows)]
fn shell_open(path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |text: &std::ffi::OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("open".as_ref()), wide(path.as_os_str()));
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
        Err(std::io::Error::other(format!(
            "ShellExecuteW: {}",
            result as isize
        )))
    }
}

/// `path` as the Windows shell and `explorer` read it: without the `\\?\` prefix a
/// canonical path has (`\\?\UNC\` back to `\\`), with `\` for every `/`, and without a
/// trailing `\` but a drive's own (`C:\`). Other paths are given back as they are.
fn shell_path(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text.to_owned()
    };
    let mut text = text.replace('/', "\\");
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    PathBuf::from(text)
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
fn commands(path: &Path) -> Vec<Command> {
    let folder = path.parent().unwrap_or(path);
    if cfg!(windows) {
        // `explorer` exits with 1 even when it shows the file: its status is not checked
        // past the first command.
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", shell_path(path).display()));
        vec![c]
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        vec![c]
    } else {
        // The freedesktop file manager interface selects the file; `xdg-open` on the folder
        // is the fallback.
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
        open.arg(folder);
        vec![show, open]
    }
}

/// The commands that open the folder `dir`, in the order they are tried.
fn folder_commands(dir: &Path) -> Vec<Command> {
    // `explorer` exits with 1 even when it opens the folder: it is the only command there.
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut c = Command::new(program);
    if cfg!(windows) {
        c.arg(shell_path(dir));
    } else {
        c.arg(dir);
    }
    vec![c]
}

/// `path` as a `file://` URI, the bytes outside the unreserved set and `/` escaped.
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

    #[test]
    fn windows_paths_lose_the_long_prefix_forward_slashes_and_the_trailing_separator() {
        let shown = |text: &str| shell_path(Path::new(text)).to_str().unwrap().to_owned();
        assert_eq!(
            shown(r"\\?\C:\Users\Матвей\AppData\Roaming\SLAM"),
            r"C:\Users\Матвей\AppData\Roaming\SLAM"
        );
        assert_eq!(shown(r"\\?\UNC\server\share\SLAM"), r"\\server\share\SLAM");
        assert_eq!(shown("D:/Games/SLAM/"), r"D:\Games\SLAM");
        assert_eq!(shown(r"C:\"), r"C:\");
        assert_eq!(shown(r"C:\Games\SLAM"), r"C:\Games\SLAM");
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
