//! Python code help in a `.py` or `.pyi` file's editor: the project's `ty`
//! server's completions, hover, signatures, errors and go to definition
//! (`lattice_editor::lsp`), switched by Settings › Editor.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, Focusable as _, Subscription, Window,
};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use lattice_editor::lsp::document::LspDocument;
use lattice_i18n::t;

use super::{BuildPanel, EditorPanel, Project};
use crate::python_help::{docs, is_python_path};

impl EditorPanel {
    pub fn project(&self) -> &Entity<Project> {
        &self.project
    }

    /// A file outside the project, to read only: `origin` says where it is
    /// from, and is in its tab's name.
    pub fn open_external(
        path: PathBuf,
        origin: String,
        project: Entity<Project>,
        build: Entity<BuildPanel>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("could not read {}", path.display()))?;
        // The path as the server knows it: joined to the root, an absolute
        // path stays itself.
        let relative = path.to_string_lossy().replace('\\', "/");
        Ok(cx.new(|cx| {
            let mut this = Self::new(path, relative, text, None, project, build, window, cx);
            this.origin = Some(origin);
            this.editor
                .update(cx, |editor, _| editor.set_read_only(true));
            this
        }))
    }

    /// Where the file is from, when it is outside the project. Read only by
    /// the Python help e2e module, which runs on macOS.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    pub fn python_menu_open(&self) -> Option<&Entity<PopupMenu>> {
        self.python_menu.open.as_ref().map(|(menu, _)| menu)
    }

    /// Open the environment list over the status item, or close it when it
    /// is open. A press outside a menu dismisses it before the click that
    /// follows, so a click on the item that just dismissed it is not a new
    /// open.
    pub(crate) fn toggle_python_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let just_closed = self
            .python_menu
            .closed_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(300));
        if self.python_menu.open.take().is_some() || just_closed {
            cx.notify();
            return;
        }
        let python = self.project.read(cx).python().clone();
        let menu = PopupMenu::build(window, cx, |menu, _, cx| {
            environment_menu(menu, &python, cx)
        });
        window.focus(&menu.focus_handle(cx), cx);
        let dismissed = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.python_menu.open = None;
            this.python_menu.closed_at = Some(Instant::now());
            cx.notify();
        });
        self.python_menu.open = Some((menu, dismissed));
        cx.notify();
    }

    /// Give a Python file the servers' features, when they are on.
    pub(super) fn attach_python(&mut self, cx: &mut Context<Self>) {
        let appearance = crate::settings::get(cx).appearance.clone();
        let on = appearance.python_code_help;
        let ruff_on = on && appearance.ruff_hints;
        let python = self.project.read(cx).python().clone();
        python.update(cx, |python, cx| {
            python.set_enabled(on, cx);
            python.set_ruff_enabled(ruff_on, cx);
        });
        if !on || !is_python_path(&self.relative) {
            return;
        }
        if self.python.is_none() {
            python.update(cx, |python, cx| python.begin(cx));
            let host = python.read(cx).host().clone();
            self.python = Some(LspDocument::attach(
                &self.lattice,
                host,
                self.relative.clone(),
                docs(),
                cx,
            ));
        }
        if ruff_on
            && self.ruff.is_none()
            && let Some(primary) = self.python.clone()
        {
            let host = python.read(cx).ruff().clone();
            self.ruff = LspDocument::attach_linter(&primary, host, self.relative.clone(), cx);
        }
    }

    /// The setting changed: the help starts or stops with it.
    pub(super) fn refresh_python(&mut self, cx: &mut Context<Self>) {
        let appearance = &crate::settings::get(cx).appearance;
        let (on, ruff_on) = (
            appearance.python_code_help,
            appearance.python_code_help && appearance.ruff_hints,
        );
        if !ruff_on {
            self.ruff = None;
        }
        if !on {
            self.python = None;
            self.lattice.update(cx, |lattice, cx| {
                lattice.set_marks(lattice_editor::lsp::document::LAYER, Vec::new(), cx)
            });
        }
        self.attach_python(cx);
    }

    /// The file moved: the servers' copies follow it, or the help starts or
    /// stops once its name says Python or not.
    pub(super) fn python_moved(&mut self, cx: &mut Context<Self>) {
        let relative = self.relative.clone();
        match (&self.python, is_python_path(&relative)) {
            (Some(document), true) => {
                document.update(cx, |document, cx| document.set_path(relative.clone(), cx));
                if let Some(ruff) = &self.ruff {
                    ruff.update(cx, |document, cx| document.set_path(relative, cx));
                }
            }
            (Some(_), false) => {
                self.ruff = None;
                self.python = None;
            }
            (None, true) => self.attach_python(cx),
            (None, false) => {}
        }
    }

    /// The ty server's copy of the file, when Python code help is on for it.
    /// Read only by the Python help e2e module, which runs on macOS.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn python_document(&self) -> Option<&Entity<LspDocument>> {
        self.python.as_ref()
    }

    /// The Ruff server's copy of the file, when it is on for it.
    pub(super) fn ruff_document(&self) -> Option<&Entity<LspDocument>> {
        self.ruff.as_ref()
    }

    /// The server's go to definition for `offset`, opened when it answers:
    /// a place in the project opens at its line, one outside (the standard
    /// library, a package) in a read-only tab named for where it is from.
    pub(super) fn python_definition(&mut self, offset: usize, cx: &mut Context<Self>) -> bool {
        let Some(document) = self.python.clone() else {
            return false;
        };
        let task = document.read(cx).definition(offset, cx);
        cx.spawn(async move |this, cx| {
            let targets = task.await;
            let Some(target) = targets.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                let line = target.range.start.line + 1;
                let Ok(file) = target.uri.to_file_path() else {
                    return;
                };
                let root = this.project.read(cx).root().to_path_buf();
                // A file in the project is named from its folder; any other
                // (the standard library, a package) by its own path, which
                // the shell opens to read (`Shell::editor_for`).
                let path = match file.strip_prefix(&root) {
                    Ok(inside) => inside.to_string_lossy().replace('\\', "/"),
                    Err(_) => file.to_string_lossy().into_owned(),
                };
                cx.emit(super::EditorPanelEvent::OpenLocation { path, line });
            })
            .ok();
        })
        .detach();
        true
    }
}

/// The environment menu's state: the open list, held with its dismissal's
/// subscription, and when it last closed.
#[derive(Default)]
pub(super) struct PythonMenu {
    open: Option<(Entity<PopupMenu>, Subscription)>,
    closed_at: Option<Instant>,
}

/// The environments found, the one in use checked, then looking again.
fn environment_menu(
    menu: PopupMenu,
    python: &Entity<crate::python_help::PythonProject>,
    cx: &App,
) -> PopupMenu {
    let project = python.read(cx);
    let current = project.current().map(|env| env.python.clone());
    let mut menu = menu
        .min_w(gpui::px(280.))
        .max_w(gpui::px(460.))
        .max_h(gpui::px(320.))
        .scrollable(true);
    if project.environments().is_empty() {
        menu = menu.item(PopupMenuItem::label(t!("No Python environment found")));
    }
    for env in project.environments() {
        let (python, path) = (python.clone(), env.python.clone());
        menu = menu.item(
            PopupMenuItem::new(format!("{}  {}", env.label(), env.python.display()))
                .checked(current.as_ref() == Some(&env.python))
                .on_click(move |_, _, cx| {
                    python.update(cx, |python, cx| python.choose(path.clone(), cx));
                }),
        );
    }
    let again = python.clone();
    menu.separator().item(
        PopupMenuItem::new(t!("Look for environments again")).on_click(move |_, _, cx| {
            again.update(cx, |python, cx| python.look(cx));
        }),
    )
}
