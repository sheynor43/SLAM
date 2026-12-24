//! The Windows side of the associations (ADR-0204): values under
//! `HKEY_CURRENT_USER\Software\Classes`, which need no administrator rights.

use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW,
    RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

use super::{ExtState, KINDS, RegEntry, RemoveStep, removal_plan, windows_entries};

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

/// Names of the values (`values`) or subkeys of `key`; empty if the key is not there, `None`
/// if it could not be read whole.
fn names(key: &str, values: bool) -> Option<Vec<String>> {
    let key = classes(key);
    let mut handle: HKEY = null_mut();
    let mut found = Vec::new();
    // SAFETY: `key` is nul-terminated; `handle` is closed after the loop; each call writes at
    // most `buffer.len()` UTF-16 units into `buffer` and reports the length it wrote.
    unsafe {
        match RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_READ, &mut handle) {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Some(found),
            _ => return None,
        }
        // A value name is up to 16383 units, a key name up to 255.
        let mut buffer = vec![0u16; 16_384];
        let mut complete = false;
        for index in 0.. {
            let mut len = buffer.len() as u32;
            let code = if values {
                RegEnumValueW(
                    handle,
                    index,
                    buffer.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            } else {
                RegEnumKeyExW(
                    handle,
                    index,
                    buffer.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if code == ERROR_NO_MORE_ITEMS {
                complete = true;
                break;
            }
            if code != ERROR_SUCCESS {
                break;
            }
            found.push(String::from_utf16_lossy(&buffer[..len as usize]));
        }
        RegCloseKey(handle);
        complete.then_some(found)
    }
}

fn ext_state(dotted: &str) -> ExtState {
    let progids_key = format!("{dotted}\\OpenWithProgids");
    let values = names(dotted, true);
    let subkeys = names(dotted, false);
    let progids = names(&progids_key, true);
    let progid_subkeys = names(&progids_key, false);
    let readable =
        values.is_some() && subkeys.is_some() && progids.is_some() && progid_subkeys.is_some();
    ExtState {
        default: get(dotted, None),
        values: values.unwrap_or_default(),
        subkeys: subkeys.unwrap_or_default(),
        progids: progids.unwrap_or_default(),
        progid_subkeys: progid_subkeys.unwrap_or_default(),
        readable,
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
        for ext in kind.extensions {
            let dotted = format!(".{ext}");
            let plan = removal_plan(&prog, ext, kind.own_extension(), &ext_state(&dotted));
            for step in plan {
                let removed = match step {
                    RemoveStep::Value { key, name } => {
                        let key = classes(&key);
                        let name = name.as_deref().map(wide);
                        // SAFETY: every string is nul-terminated and outlives the call.
                        check_gone(unsafe {
                            RegDeleteKeyValueW(
                                HKEY_CURRENT_USER,
                                key.as_ptr(),
                                name.as_ref().map_or(null(), |n| n.as_ptr()),
                            )
                        })
                    }
                    RemoveStep::Tree { key } => {
                        let key = classes(&key);
                        // SAFETY: `key` is nul-terminated and outlives the call.
                        check_gone(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) })
                    }
                };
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
