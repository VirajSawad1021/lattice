//! The user's and the system's `PATH` as the registry holds them. A program
//! started from Explorer has the environment its session began with, so an
//! agent installed since (npm adds `%APPDATA%\npm` to the user's `PATH`) is
//! missing from `std::env::var("PATH")` until the next sign-in, while a new
//! terminal already sees it.

use std::path::PathBuf;

use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    RegGetValueW,
};

use super::places::split_registry_path;

const SYSTEM: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
const USER: &str = "Environment";

/// The system's folders, then the user's, each `%VAR%` expanded, as a new
/// process would see them.
pub fn path_dirs() -> Vec<PathBuf> {
    let get = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    [(HKEY_LOCAL_MACHINE, SYSTEM), (HKEY_CURRENT_USER, USER)]
        .into_iter()
        .filter_map(|(root, key)| read_path(root, key))
        .flat_map(|value| split_registry_path(&value, get))
        .collect()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The `Path` value under `root\key`, unexpanded, or `None` when it is not
/// there. `RRF_NOEXPAND` keeps `%SystemRoot%` as written so expansion is
/// ours and sees the same variables the rest of the process does.
fn read_path(root: HKEY, key: &str) -> Option<String> {
    let (key, name) = (wide(key), wide("Path"));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut bytes = 0u32;
    // SAFETY: the pointers name live, NUL-terminated buffers; a null data
    // pointer asks only for the size.
    let status = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    if status != 0 || bytes == 0 {
        return None;
    }
    // The value can grow between the two calls; a failure reads as absent.
    let mut buffer = vec![0u16; bytes as usize / 2 + 1];
    let mut capacity = (buffer.len() * 2) as u32;
    // SAFETY: `buffer` holds `capacity` bytes.
    let status = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut capacity,
        )
    };
    if status != 0 {
        return None;
    }
    let units = (capacity as usize / 2).min(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..units]);
    Some(text.trim_end_matches('\0').to_string())
}
