//! Where Typst support goes in a run that keeps no state (a scripted run
//! without `LATTICE_GPUI_STATE_DIR`, or any run with it set empty): a folder
//! of the run's own, `lattice-scenario-<pid>` in the system's temp folder, so
//! a scenario starts with Typst support not installed whatever earlier runs
//! downloaded.
//!
//! The e2e installs the helper there on every run (about 63 MB), so the
//! folder goes when the app quits. A run that ends without quitting (killed,
//! crashed, or ended by the scenario's 60-second exit) leaves its folder, and
//! the next run that uses one removes every folder in the same temp folder
//! whose process is gone. One whose pid a live process has taken since stays
//! until that process ends: a folder is never removed under a live run.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _};

const PREFIX: &str = "lattice-scenario-";

/// This run's folder, removed when the app quits; the folders of runs that
/// are gone are removed off the UI thread.
pub fn own(cx: &mut App) -> PathBuf {
    let temp = std::env::temp_dir();
    let folder = temp.join(format!("{PREFIX}{}", std::process::id()));
    let quitting = folder.clone();
    cx.on_app_quit(move |_| {
        // The helper runs from this folder: stopped before its file goes, as
        // Settings' Remove does (a running .exe cannot be deleted on Windows).
        super::helper::stop();
        remove(&quitting);
        async {}
    })
    .detach();
    cx.background_spawn(async move {
        sweep(&temp);
    })
    .detach();
    folder
}

/// Remove the run folders in `temp` whose process is gone; the ones removed.
pub(super) fn sweep(temp: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return Vec::new();
    };
    entries
        .flatten()
        // A directory only: `file_type` does not follow a link, so a link
        // named like a run folder is never followed into what it points at.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name();
            let pid = name.to_str()?.strip_prefix(PREFIX)?.parse::<u32>().ok()?;
            (!super::install::alive(pid)).then(|| entry.path())
        })
        .filter(|folder| remove(folder))
        .collect()
}

/// Whether `folder` was removed here (another run's sweep may have taken it
/// first).
fn remove(folder: &Path) -> bool {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            log::warn!("could not remove {}: {error}", folder.display());
            false
        }
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;

    /// A pid no process has: a child that has exited and been reaped.
    fn gone_pid() -> u32 {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    fn run_folder(temp: &Path, pid: u32) -> PathBuf {
        let folder = temp.join(format!("lattice-scenario-{pid}"));
        std::fs::create_dir_all(folder.join("typst")).unwrap();
        std::fs::write(folder.join("typst").join("lattice-typst"), b"helper").unwrap();
        folder
    }

    // The leak this guards: e2e runs left one such folder per run in the temp
    // folder (about 63 MB each), none with a live process.
    #[test]
    fn a_run_removes_the_folders_of_runs_that_are_gone_and_no_live_runs() {
        let temp = tempfile::tempdir().unwrap();
        let mut sleeper = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let gone = run_folder(temp.path(), gone_pid());
        let mine = run_folder(temp.path(), std::process::id());
        let live = run_folder(temp.path(), sleeper.id());
        let unrelated = temp.path().join("lattice-scenario-notes");
        std::fs::create_dir(&unrelated).unwrap();

        let removed = sweep(temp.path());
        sleeper.kill().ok();
        sleeper.wait().ok();

        assert_eq!(removed, vec![gone.clone()]);
        assert!(!gone.exists());
        assert!(mine.join("typst").join("lattice-typst").is_file());
        assert!(live.join("typst").join("lattice-typst").is_file());
        assert!(unrelated.is_dir());
    }
}
