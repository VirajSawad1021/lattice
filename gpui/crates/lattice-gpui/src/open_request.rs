//! Files and folders handed to Lattice from outside: Finder's double-click or
//! Open With on a `.tex` file (the system's open-URLs event), and the first
//! command-line argument.
//!
//! A path is resolved to its project folder by lattice-core, as the Tauri app
//! resolves the file it is given (`resolve_open_target`), then shown by
//! [`crate::shell::open_target`]: in the window that already shows the
//! project, else in a window with no project, else in a new one.

use std::path::{Path, PathBuf};

use futures::channel::mpsc;
use gpui::App;
use lattice_core::project;
use lattice_i18n::t;

use crate::{host_errors, notices, shell::open_target};

/// What the platform's open-URLs event carries, from its callback (which has
/// no app context) to the app's own thread.
pub(crate) type Inbox = mpsc::UnboundedReceiver<Vec<String>>;

pub(crate) fn channel() -> (mpsc::UnboundedSender<Vec<String>>, Inbox) {
    mpsc::unbounded()
}

/// The paths the URLs name. Only `file://` URLs name one; anything else the
/// system hands over (a custom scheme, say) is not a document.
pub(crate) fn paths_from_urls(urls: &[String]) -> Vec<PathBuf> {
    urls.iter()
        .filter(|url| url.starts_with("file://"))
        .filter_map(|url| project::cli_open_path([url], None))
        .collect()
}

/// How the first window of a launch starts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Start {
    /// A folder named on the command line: the first window opens it.
    pub root: Option<PathBuf>,
    /// Files to open once the first window shows, in the order given: the
    /// command line's, then the system's.
    pub requests: Vec<PathBuf>,
    /// Reopen the project used last.
    pub reopen: bool,
}

/// What a launch opens: `arg`, the command line's first argument (a folder
/// is a project to open, a file one to resolve), and `queued`, the files the
/// system had already handed over. On a cold start from Finder the open-URLs
/// event arrives with the launch, before the first window: a launch that was
/// asked for a file must not also reopen the last project behind it.
/// `activate` is false for a scripted run, which opens nothing of its own.
pub(crate) fn plan_start(arg: Option<PathBuf>, queued: Vec<PathBuf>, activate: bool) -> Start {
    let (root, mut requests) = match arg {
        Some(arg) if arg.is_file() => (None, vec![arg]),
        arg => (arg, Vec::new()),
    };
    requests.extend(queued);
    let reopen = root.is_none() && requests.is_empty() && activate;
    Start {
        root,
        requests,
        reopen,
    }
}

/// Open `path`: the project it belongs to, with the file in the editor when it
/// is a file.
pub(crate) fn open(path: PathBuf, cx: &mut App) {
    let resolving = {
        let path = path.clone();
        cx.background_executor()
            .spawn(async move { project::resolve_open_target(&path) })
    };
    cx.spawn(async move |cx| {
        let resolved = resolving.await;
        cx.update(|cx| match resolved {
            Ok(target) => open_target::show(target, cx),
            Err(error) => {
                log::warn!("could not open {}: {error}", path.display());
                notices::error(t!("Could not open the file"), host_errors::text(&error), cx);
            }
        });
    })
    .detach();
}

/// The name a folder is called in a question.
pub(crate) fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_url(path: &Path) -> String {
        format!("file://{}", path.display().to_string().replace(' ', "%20"))
    }

    #[test]
    fn a_file_url_names_its_path_with_spaces_and_non_ascii_decoded() {
        // A Windows file URL names its drive; one without a drive names no
        // Windows path at all.
        let (url, path) = if cfg!(windows) {
            (
                "file:///C:/Users/me/My%20Papers/%E8%AE%BA%E6%96%87/main.tex",
                r"C:\Users\me\My Papers\论文\main.tex",
            )
        } else {
            (
                "file:///Users/me/My%20Papers/%E8%AE%BA%E6%96%87/main.tex",
                "/Users/me/My Papers/论文/main.tex",
            )
        };
        let urls = vec![
            url.to_string(),
            "lattice://open?x=1".to_string(),
            "https://example.com/a.tex".to_string(),
        ];
        assert_eq!(paths_from_urls(&urls), vec![PathBuf::from(path)]);
    }

    #[test]
    fn a_launch_asked_for_a_file_does_not_reopen_the_last_project() {
        let scratch = tempfile::tempdir().unwrap();
        let tex = scratch.path().join("paper.tex");
        std::fs::write(&tex, "\\documentclass{article}\n").unwrap();

        let from_finder = plan_start(None, paths_from_urls(&[file_url(&tex)]), true);
        assert_eq!(
            from_finder,
            Start {
                root: None,
                requests: vec![tex.clone()],
                reopen: false
            }
        );

        let plain = plan_start(None, Vec::new(), true);
        assert_eq!(
            plain,
            Start {
                root: None,
                requests: Vec::new(),
                reopen: true
            }
        );

        let scripted = plan_start(None, Vec::new(), false);
        assert!(!scripted.reopen);
    }

    #[test]
    fn the_first_argument_may_be_a_file_or_a_folder() {
        let scratch = tempfile::tempdir().unwrap();
        let tex = scratch.path().join("paper.tex");
        std::fs::write(&tex, "\\documentclass{article}\n").unwrap();
        let queued = vec![scratch.path().join("other.tex")];

        let file = plan_start(Some(tex.clone()), queued.clone(), true);
        assert_eq!(file.root, None);
        assert_eq!(file.requests, vec![tex.clone(), queued[0].clone()]);
        assert!(!file.reopen);

        let folder = plan_start(Some(scratch.path().to_path_buf()), Vec::new(), true);
        assert_eq!(folder.root.as_deref(), Some(scratch.path()));
        assert!(folder.requests.is_empty());
        assert!(!folder.reopen);
    }
}
