//! Platform-specific filesystem helpers for project folders: naming a folder
//! that is not there in words of Lattice's own, hiding newly created
//! `.research` directories on Windows and formatting OS-appropriate
//! permission-denied recovery hints.

use crate::wide_event::Failure;
use std::io;
use std::path::Path;

/// What opening a project folder that is not there says. The system's own
/// text for it differs by platform and, on Windows, by display language
/// ("The system cannot find the path specified."), so the Welcome page, the
/// native app and [`classify_open_error`] recognize this sentence instead.
pub const FOLDER_NOT_FOUND: &str =
    "The project folder was not found. It may have been moved or renamed, or its drive is not connected.";

/// A project folder's failed lookup as the text the interface shows.
/// `NotFound` covers a missing folder, a missing parent (Windows' os error 3),
/// a drive letter that is gone and an unreachable network share.
pub(super) fn folder_lookup_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        FOLDER_NOT_FOUND.to_string()
    } else {
        error.to_string()
    }
}

/// What a project that would not open means for whoever reads the log.
pub fn classify_open_error(error: &str) -> Failure {
    let lower = error.to_ascii_lowercase();
    if error.contains(FOLDER_NOT_FOUND) || lower.contains("not a folder") {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{open, test_support::Fixture};
    use std::fs;

    /// A recent project whose folder was moved away, or whose parent folder
    /// was (Windows' os error 3), reopens as a missing folder in the log and
    /// on the Welcome page. Matching the system's English "No such file"
    /// missed Windows, whose text is worded differently and is in the
    /// system's language.
    #[test]
    fn a_moved_project_folder_reopens_as_not_found() {
        let fixture = Fixture::folder("moved-project", "paper");
        open(&fixture.root).unwrap();
        fs::rename(&fixture.root, fixture.parent.join("paper (old)")).unwrap();

        for gone in [fixture.root.clone(), fixture.parent.join("drafts").join("paper")] {
            let error = open(&gone).unwrap_err();
            assert_eq!(error, FOLDER_NOT_FOUND, "{}", gone.display());
            assert_eq!(classify_open_error(&error).kind, "not_found", "{}", gone.display());
        }
    }
}
