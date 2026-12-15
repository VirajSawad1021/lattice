//! Platform-specific filesystem helpers for project folders: hiding newly
//! created `.research` directories on Windows and formatting OS-appropriate
//! permission-denied recovery hints.

use crate::wide_event::Failure;
use std::path::Path;

/// What a project that would not open means for whoever reads the log.
pub fn classify_open_error(error: &str) -> Failure {
    let lower = error.to_ascii_lowercase();
    if lower.contains("no such file") || lower.contains("not a folder") {
        Failure {
            kind: "not_found",
            fix: "The folder moved or was deleted; open it from its new place.",
        }
    } else if lower.contains("permission denied")
        || lower.contains("operation not permitted")
        || lower.contains("access is denied")
    {
        Failure { kind: "permission_denied", fix: permission_denied_fix() }
    } else if lower.contains("already open in another") {
        Failure { kind: "already_open", fix: "Switch to the window that has it open." }
    } else if lower.contains(" at line ") {
        // serde_json's position suffix: the manifest is not valid JSON.
        Failure {
            kind: "manifest_unreadable",
            fix: "Fix or remove .research/project.json; Lattice recreates it.",
        }
    } else {
        Failure { kind: "open_error", fix: "Try again; if it repeats, report it with the log." }
    }
}

/// Mark a newly created `.research` folder hidden on Windows so Explorer
/// matches macOS and Linux (where leading-dot folders are hidden by default).
pub(super) fn hide_research_dir(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, INVALID_FILE_ATTRIBUTES,
        };
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        unsafe {
            let attrs = GetFileAttributesW(wide.as_ptr());
            if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_HIDDEN) == 0 {
                let _ = SetFileAttributesW(wide.as_ptr(), attrs | FILE_ATTRIBUTE_HIDDEN);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

pub(super) const fn permission_denied_fix() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Give Lattice access to the folder (System Settings → Privacy & Security → Files and Folders)."
    }
    #[cfg(windows)]
    {
        "Check that your account has permission to read and write this folder, or allow Lattice in Windows Security Controlled folder access."
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        "Check that your account has permission to read and write this folder."
    }
}
