//! Showing a project the system asked Lattice to open, with the file it was
//! asked for in the editor (`open_request.rs` resolves the path).
//!
//! The window that shows the project, or holds it among its tabs, comes
//! forward; else a window with no project takes it; else a new window opens.
//! A folder Lattice should not adopt unasked (the home folder, Desktop,
//! Downloads, Documents, a drive root, the temporary folder) is asked about
//! first, because opening it writes `.research` and `.gitignore` there.

use std::path::{Path, PathBuf};

use gpui::{App, Context, Window};
use lattice_core::project::{ResolvedOpenTarget, SharedFolderKind};
use lattice_i18n::t;

use super::{Shell, windows};
use crate::{
    confirm::{self, Confirm},
    open_request::folder_name,
};

/// A project being opened for a request, and the files to put in front once it
/// shows. Held until the project's own opening ends (`set_project`): opening is
/// asynchronous, and a request for another project in the meantime must not
/// take the files.
pub(super) struct Requested {
    root: PathBuf,
    files: Vec<PathBuf>,
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || a.canonicalize()
            .ok()
            .is_some_and(|a| Some(a) == b.canonicalize().ok())
}

/// Show `target`, asking first when its folder is a shared one.
pub(crate) fn show(target: ResolvedOpenTarget, cx: &mut App) {
    let ResolvedOpenTarget {
        project_root,
        file,
        confirmation,
    } = target;
    let file = file.map(|file| project_root.join(file));
    match confirmation {
        None => deliver(project_root, file, cx),
        Some(kind) => ask(kind, project_root, file, cx),
    }
}

fn ask(kind: SharedFolderKind, root: PathBuf, file: Option<PathBuf>, cx: &mut App) {
    // The question is drawn by a window; Lattice with none open (the Dock
    // icon still up) opens an empty one to ask in.
    if cx.windows().is_empty() {
        if let Err(error) = Shell::open_window(None, cx) {
            log::error!("could not open a window to ask in: {error:#}");
            return;
        }
    }
    cx.activate(true);
    let name = folder_name(&root);
    let path = root.display().to_string();
    let (title, body) = if kind == SharedFolderKind::Temp {
        (
            t!("Open this file from a temporary folder?").to_string(),
            t!(
                "This file is inside a temporary folder ({folder}). Changes saved here may be cleared by the system, and opening it will create a hidden .research folder and .gitignore entries there.",
                folder = path
            )
            .to_string(),
        )
    } else {
        (
            t!(
                "Open “{folder}” as a Lattice project?",
                folder = name.clone()
            ),
            t!(
                "Opening “{folder}” ({path}) as a project will create a hidden .research folder and .gitignore entries in this shared folder.",
                folder = name,
                path = path
            ),
        )
    };
    let question = Confirm::new(title)
        .body(body)
        .confirm_label(t!("Open this folder"))
        .alternative(t!("Choose another folder"), |window, cx| {
            let Some(shell) = windows::shell_of(window.window_handle(), cx) else {
                return;
            };
            // The answer runs inside the window's update, which the shell's
            // own update would nest in.
            let window = window.window_handle();
            cx.defer(move |cx| {
                window
                    .update(cx, |_, window, cx| {
                        shell.update(cx, |shell, cx| shell.open_folder(false, window, cx))
                    })
                    .ok();
            });
        })
        .on_confirm(move |_, cx| {
            let (root, file) = (root.clone(), file.clone());
            cx.defer(move |cx| deliver(root, file, cx));
        });
    confirm::ask(question, cx);
}

/// Show the project at `root`, with `file` open when given.
fn deliver(root: PathBuf, file: Option<PathBuf>, cx: &mut App) {
    let handles = cx.windows();
    let shells: Vec<_> = handles
        .iter()
        .filter_map(|handle| Some((*handle, windows::shell_of(*handle, cx)?)))
        .collect();
    // In a window's tabs, or being opened in one, wins over any other.
    let holder = shells.iter().find(|(_, shell)| {
        let shell = shell.read(cx);
        shell
            .projects
            .iter()
            .any(|open| same_folder(&open.root, &root))
            || shell
                .requested
                .as_ref()
                .is_some_and(|requested| same_folder(&requested.root, &root))
    });
    let bare = || {
        shells
            .iter()
            .find(|(_, shell)| shell.read(cx).project.is_none())
    };
    if let Some((handle, shell)) = holder.or_else(bare) {
        let (handle, shell) = (*handle, shell.clone());
        handle
            .update(cx, |_, window, cx| {
                shell.update(cx, |shell, cx| shell.show_requested(root, file, window, cx))
            })
            .ok();
        return;
    }
    if let Some((_, shell)) = windows::open_new_window(Some(root.clone()), None, cx) {
        shell.update(cx, |shell, _| shell.request(root, file));
    }
}

impl Shell {
    /// Show `root` in this window and bring the window forward, with `file`
    /// open in front of the project's own layout.
    pub(crate) fn show_requested(
        &mut self,
        root: PathBuf,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.abandon_launch_reopen();
        window.activate_window();
        cx.activate(true);
        if self
            .root(cx)
            .is_some_and(|shown| same_folder(&shown, &root))
        {
            if let Some(file) = file {
                self.open_path(file, None, window, cx);
            }
            return;
        }
        if self
            .requested
            .as_ref()
            .is_some_and(|requested| same_folder(&requested.root, &root))
        {
            // Already opening: its files join the ones waiting.
            self.request(root, file);
            return;
        }
        self.request(root.clone(), file);
        self.open_project(root, window, cx);
    }

    /// `file` is to open once `root` shows.
    pub(super) fn request(&mut self, root: PathBuf, file: Option<PathBuf>) {
        let files = file.into_iter().collect::<Vec<_>>();
        match self.requested.as_mut() {
            Some(requested) if same_folder(&requested.root, &root) => requested.files.extend(files),
            _ => self.requested = Some(Requested { root, files }),
        }
    }

    /// The project at `root` just opened: the files asked for come up, the
    /// last in front.
    pub(super) fn open_requested_files(
        &mut self,
        root: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .requested
            .as_ref()
            .is_some_and(|requested| same_folder(&requested.root, root))
        {
            return;
        }
        let Some(requested) = self.requested.take() else {
            return;
        };
        for file in requested.files {
            self.open_path(file, None, window, cx);
        }
    }
}
