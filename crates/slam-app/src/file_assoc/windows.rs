//! The Windows side of the associations (ADR-0204): values under
//! `HKEY_CURRENT_USER\Software\Classes`, which need no administrator rights.

use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

use super::{KINDS, RegEntry, windows_entries};

/// A nul-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn classes(key: &str) -> Vec<u16> {
    wide(&format!("Software\\Classes\\{key}"))
}

fn check(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// Like [`check`], but a value or key that is not there is fine.
fn check_gone(code: u32) -> io::Result<()> {
    if code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND {
        Ok(())
    } else {
        check(code)
    }
}

fn set(entry: &RegEntry) -> io::Result<()> {
    let key = classes(&entry.key);
    let name = entry.name.as_deref().map(wide);
    let data = wide(&entry.data);
    let mut handle: HKEY = null_mut();
    // SAFETY: `key` and `data` are nul-terminated and outlive the calls; `handle` is closed
    // after its one use.
    unsafe {
        check(RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut handle,
            null_mut(),
        ))?;
        let code = RegSetValueExW(
            handle,
            name.as_ref().map_or(null(), |n| n.as_ptr()),
            0,
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        );
        RegCloseKey(handle);
        check(code)
    }
}

/// The string at `key`'s value `name` (`None`: the default value).
fn get(key: &str, name: Option<&str>) -> Option<String> {
    let key = classes(key);
    let name = name.map(wide);
    let name = name.as_ref().map_or(null(), |n| n.as_ptr());
    let mut bytes = 0u32;
    // SAFETY: the first call only asks for the size; the second reads at most `bytes` bytes
    // into a buffer of that size.
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut bytes,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
        let mut capacity = (buffer.len() * 2) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name,
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut capacity,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let len = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

fn notify() {
    // SAFETY: with `SHCNF_IDLIST` and no items the call only tells the shell to reread its
    // associations.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
}

/// Writes the entries for `exe`.
pub fn register(exe: &Path) -> io::Result<()> {
    let result = windows_entries(exe).iter().try_for_each(set);
    notify();
    result
}

/// Takes off what [`register`] wrote: our ProgIDs and `OpenWithProgids` values, and each
/// extension's default value only where it is ours.
pub fn unregister() -> io::Result<()> {
    let mut result = Ok(());
    for kind in KINDS {
        let prog = kind.prog_id();
        let tree = classes(&prog);
        let value = wide(&prog);
        for ext in kind.extensions {
            let dotted = format!(".{ext}");
            let with_progids = classes(&format!("{dotted}\\OpenWithProgids"));
            let owned = get(&dotted, None).as_deref() == Some(prog.as_str());
            let subkey = classes(&dotted);
            // SAFETY: every string is nul-terminated and outlives the call.
            unsafe {
                let removed = check_gone(RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    with_progids.as_ptr(),
                    value.as_ptr(),
                ))
                .and_then(|()| {
                    if owned {
                        check_gone(RegDeleteKeyValueW(
                            HKEY_CURRENT_USER,
                            subkey.as_ptr(),
                            null(),
                        ))
                    } else {
                        Ok(())
                    }
                });
                result = result.and(removed);
            }
        }
        // SAFETY: `tree` is nul-terminated and outlives the call.
        let removed = check_gone(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, tree.as_ptr()) });
        result = result.and(removed);
    }
    notify();
    result
}

/// Whether every entry [`register`] writes for `exe` is in the registry as it would be.
pub fn is_current(exe: &Path) -> bool {
    windows_entries(exe)
        .iter()
        .all(|e| get(&e.key, e.name.as_deref()).as_deref() == Some(e.data.as_str()))
}
