//! Windows: shortcuts in the Start menu and on the desktop, and the game's entry in Installed
//! apps (`HKCU\…\Uninstall\SLAM`), all for the current user, without administrator rights.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use ::windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use ::windows::core::{Interface, PCWSTR};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};

use crate::setup::Links;

/// The shortcut's file name, in both places.
const SHORTCUT: &str = "SLAM.lnk";
/// The game's entry under `Uninstall`: a name of its own, so that another program's "SLAM" is
/// never written over or taken away.
pub const ENTRY: &str = "sheynor43.SLAM";
/// Where Installed apps reads the current user's programs.
pub const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

/// The folders and the registry key the shortcuts and the entry go to.
#[derive(Clone, Debug)]
pub struct Places {
    /// The Start menu's programs folder.
    pub start_menu: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
    /// The key under `HKEY_CURRENT_USER` that holds the entry: [`UNINSTALL`], other in tests.
    pub uninstall: String,
}

impl Places {
    pub fn detect() -> Option<Places> {
        use ::windows::Win32::UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Programs, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
        };
        let known = |id| {
            // SAFETY: a known folder id and no token; the returned string is freed by
            // `to_string`'s owner below.
            let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
            // SAFETY: a NUL-terminated string the shell allocated.
            let text = unsafe { path.to_string() }.ok();
            // SAFETY: allocated by the shell with the COM allocator.
            unsafe { ::windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as _)) };
            text.map(PathBuf::from)
        };
        Some(Places {
            start_menu: known(&FOLDERID_Programs),
            desktop: known(&FOLDERID_Desktop),
            uninstall: UNINSTALL.to_owned(),
        })
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

/// COM on this thread for the shortcut calls, undone when dropped.
struct Com;

impl Com {
    fn init() -> io::Result<Com> {
        // SAFETY: no reserved pointer. S_FALSE (already initialised here) is a success and
        // still needs its own `CoUninitialize`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(io::Error::other)?;
        Ok(Com)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: pairs the successful `CoInitializeEx` of `init`.
        unsafe { CoUninitialize() };
    }
}

/// Writes a shortcut at `at` that starts `exe` in its folder, with its icon.
pub fn write_shortcut(at: &Path, exe: &Path) -> io::Result<()> {
    let _com = Com::init()?;
    let folder = exe.parent().unwrap_or(Path::new("."));
    let (exe_w, folder_w, at_w) = (
        wide(exe.as_os_str()),
        wide(folder.as_os_str()),
        wide(at.as_os_str()),
    );
    // SAFETY: COM is initialised on this thread; every string is NUL-terminated and lives
    // until the calls return.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io::Error::other)?;
        link.SetPath(PCWSTR(exe_w.as_ptr()))
            .map_err(io::Error::other)?;
        link.SetWorkingDirectory(PCWSTR(folder_w.as_ptr()))
            .map_err(io::Error::other)?;
        link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0)
            .map_err(io::Error::other)?;
        let file: IPersistFile = link.cast().map_err(io::Error::other)?;
        file.Save(PCWSTR(at_w.as_ptr()), true)
            .map_err(io::Error::other)?;
    }
    Ok(())
}

/// The file a shortcut at `at` starts, if it is one that can be read.
pub fn shortcut_target(at: &Path) -> Option<PathBuf> {
    use ::windows::Win32::System::Com::STGM_READ;
    let _com = Com::init().ok()?;
    let at_w = wide(at.as_os_str());
    let mut path = [0u16; 32768];
    // SAFETY: COM is initialised; the strings and the buffer outlive the calls; no find data
    // is asked for.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(at_w.as_ptr()), STGM_READ).ok()?;
        link.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
    }
    let len = path.iter().position(|&c| c == 0)?;
    Some(PathBuf::from(String::from_utf16_lossy(&path[..len])))
}

/// Takes away the shortcut at `at` if it starts `exe`; one to another program stays.
fn remove_shortcut(at: &Path, exe: &Path) -> io::Result<()> {
    let ours = shortcut_target(at).is_some_and(|target| same_file(&target, exe));
    if ours {
        std::fs::remove_file(at)?;
    }
    Ok(())
}

/// Whether two paths name the same file, whatever their case and with short names or long
/// ones: the shell writes a shortcut's target with the long.
fn same_file(a: &Path, b: &Path) -> bool {
    let same = |a: &Path, b: &Path| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
    same(a, b)
        || match (crate::setup::files::real(a), crate::setup::files::real(b)) {
            (Some(a), Some(b)) => same(&a, &b),
            _ => false,
        }
}

/// Makes the shortcuts to `exe` as `links` says, and takes away the ones it does not want.
pub fn apply(places: &Places, exe: &Path, links: Links) -> io::Result<()> {
    let mut first_error = Ok(());
    let mut each = |folder: &Option<PathBuf>, wanted: bool| {
        let Some(folder) = folder else { return };
        let at = folder.join(SHORTCUT);
        let done = if wanted {
            std::fs::create_dir_all(folder).and_then(|()| write_shortcut(&at, exe))
        } else {
            remove_shortcut(&at, exe)
        };
        if let Err(e) = done {
            tracing::warn!("install: shortcut {}: {e}", at.display());
            if first_error.is_ok() {
                first_error = Err(e);
            }
        }
    };
    each(&places.start_menu, links.menu);
    each(&places.desktop, links.desktop);
    first_error
}

/// What Installed apps shows of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    /// The game's folder.
    pub folder: PathBuf,
    /// Its size on the disk, bytes.
    pub size: u64,
}

/// An open key, closed when dropped.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key this process opened and has not closed.
        unsafe { RegCloseKey(self.0) };
    }
}

fn os_error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

fn create_key(path: &str) -> io::Result<Key> {
    let path = wide(path.as_ref());
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: a NUL-terminated path and a live out-pointer; default security.
    let code = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_READ,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        )
    };
    if code != ERROR_SUCCESS {
        return Err(os_error(code));
    }
    Ok(Key(key))
}

fn set_text(key: &Key, name: &str, value: &OsStr) -> io::Result<()> {
    let (name, value) = (wide(name.as_ref()), wide(value));
    // SAFETY: an open key, NUL-terminated name and data, and the data's size in bytes with
    // its terminator.
    let code = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    };
    if code != ERROR_SUCCESS {
        return Err(os_error(code));
    }
    Ok(())
}

fn set_number(key: &Key, name: &str, value: u32) -> io::Result<()> {
    let name = wide(name.as_ref());
    let bytes = value.to_le_bytes();
    // SAFETY: an open key, a NUL-terminated name and four bytes of data.
    let code = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            REG_DWORD,
            bytes.as_ptr(),
            bytes.len() as u32,
        )
    };
    if code != ERROR_SUCCESS {
        return Err(os_error(code));
    }
    Ok(())
}

/// The quoted path of `exe`, for a command line.
fn quoted(exe: &Path) -> std::ffi::OsString {
    let mut text = std::ffi::OsString::from("\"");
    text.push(exe);
    text.push("\"");
    text
}

/// Writes the game's entry in Installed apps; its Uninstall button opens the installer.
pub fn write_entry(places: &Places, entry: &Entry) -> io::Result<()> {
    let key = create_key(&format!(r"{}\{ENTRY}", places.uninstall))?;
    let exe = entry.folder.join(crate::setup::EXE);
    let mut uninstall = quoted(&exe);
    uninstall.push(" --setup");
    let mut icon = quoted(&exe);
    icon.push(",0");
    set_text(&key, "DisplayName", "SLAM".as_ref())?;
    set_text(&key, "DisplayVersion", entry.version.as_ref())?;
    set_text(&key, "Publisher", "SLAM".as_ref())?;
    set_text(&key, "DisplayIcon", &icon)?;
    set_text(&key, "InstallLocation", entry.folder.as_os_str())?;
    set_text(&key, "UninstallString", &uninstall)?;
    set_text(
        &key,
        "URLInfoAbout",
        "https://github.com/sheynor43/SLAM".as_ref(),
    )?;
    set_number(&key, "NoModify", 1)?;
    set_number(&key, "NoRepair", 1)?;
    // Kilobytes, as Installed apps reads it.
    let kb = u32::try_from(entry.size.div_ceil(1024)).unwrap_or(u32::MAX);
    set_number(&key, "EstimatedSize", kb)
}

/// The text value `name` of the entry, if there is one.
fn entry_text(places: &Places, name: &str) -> Option<String> {
    let path = wide(format!(r"{}\{ENTRY}", places.uninstall).as_ref());
    let name = wide(name.as_ref());
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: NUL-terminated key path and name; the buffer and its size in bytes are live.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if code != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// The entry's folder and version, if it has them.
pub fn read_entry(places: &Places) -> Option<(PathBuf, String)> {
    let folder = entry_text(places, "InstallLocation")?;
    let version = entry_text(places, "DisplayVersion").unwrap_or_default();
    Some((PathBuf::from(folder), version))
}

/// Takes the entry away if it is the one of `folder`: another copy's stays.
pub fn remove_entry(places: &Places, folder: &Path) -> io::Result<()> {
    let ours = read_entry(places).is_some_and(|(known, _)| same_file(&known, folder));
    if !ours {
        return Ok(());
    }
    let path = wide(format!(r"{}\{ENTRY}", places.uninstall).as_ref());
    // SAFETY: a NUL-terminated path of the game's own key.
    let code = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
    if code != ERROR_SUCCESS && code != ERROR_FILE_NOT_FOUND {
        return Err(os_error(code));
    }
    Ok(())
}

/// Writes the running version in the entry of the game in `folder`: an update from the game
/// replaces the file and not the entry. Nothing for another copy's entry.
pub fn refresh_entry(places: &Places, folder: &Path, version: &str) -> io::Result<()> {
    let Some((known, written)) = read_entry(places) else {
        return Ok(());
    };
    if !same_file(&known, folder) || written == version {
        return Ok(());
    }
    let key = create_key(&format!(r"{}\{ENTRY}", places.uninstall))?;
    set_text(&key, "DisplayVersion", version.as_ref())
}

/// Makes the shortcuts and the entry of a game in `folder`.
pub fn install(places: &Places, folder: &Path, links: Links, entry: &Entry) -> io::Result<()> {
    let exe = folder.join(crate::setup::EXE);
    // The entry first: a game Installed apps cannot remove is worse than one without icons.
    write_entry(places, entry)?;
    apply(places, &exe, links)
}

/// Takes away every shortcut to the game in `folder`, and its entry.
pub fn forget(places: &Places, folder: &Path) -> io::Result<()> {
    let exe = folder.join(crate::setup::EXE);
    // Both, whatever becomes of the first.
    let shortcuts = apply(places, &exe, Links::default());
    let entry = remove_entry(places, folder);
    shortcuts.and(entry)
}

/// Turns the shortcuts and the entry of the game in `from` to the one in `to`.
pub fn follow(
    places: &Places,
    from: &Path,
    to: &Path,
    links: Links,
    entry: &Entry,
) -> io::Result<()> {
    let old = apply(places, &from.join(crate::setup::EXE), Links::default());
    let new = install(places, to, links, entry);
    new.and(old)
}

#[cfg(test)]
mod tests;
