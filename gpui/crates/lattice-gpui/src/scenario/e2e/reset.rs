//! The state every feature module starts from.
//!
//! A module used to start from whatever the modules before it left: a
//! window narrowed by one, a language set by another, a PDF tab and a
//! scratch `.tex` file a third built. [`Baseline`] is the state the smoke
//! flow is in when a stage's modules begin. The registry compares the app
//! with it before each module, restores what differs and checks again, so a
//! module's result depends less on the modules before it, and a start that
//! cannot be restored is the harness's failure (`harness: ...` step), not the
//! module's.
//!
//! What it compares and restores: the window's size, the settings (the
//! interface language, the theme preference, Vim and the rest), the drawn
//! palette's light or dark, which project the window shows, which views the
//! layout places and, when the stage began with one, which of them holds the
//! keyboard (the engine cannot clear its record, so a stage that began with
//! none compares nothing there), the windows, and the files and folders of
//! the scratch project.
//! What it leaves alone: the project's `.research/` folder (the app's
//! in-memory library does not follow its files, so rewriting them would make
//! the two disagree), the arrangement of the panels beyond which views are
//! placed, anything outside the project (the workspaces file, recent
//! projects, installed plugins), and in-memory state with no setting behind
//! it (a find bar's query, a sheet left open, an Agent page's lifetime). A
//! module that changes one of those still cleans up after itself.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Result;
use gpui::{AsyncApp, WindowId};
use lattice_settings::Settings;
use lattice_ui::{Appearance, LatticeTheme};
use trellis::model::LayoutDocument;

use crate::scenario::Run;

/// The scratch project's files and folders at a moment, relative to its root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Tree {
    files: BTreeMap<PathBuf, Vec<u8>>,
    dirs: BTreeSet<PathBuf>,
}

impl Tree {
    pub(super) fn read(root: &Path) -> Self {
        let mut tree = Self::default();
        tree.walk(root, Path::new(""));
        tree
    }

    fn walk(&mut self, root: &Path, relative: &Path) {
        let Ok(entries) = std::fs::read_dir(root.join(relative)) else {
            return;
        };
        for entry in entries.flatten() {
            let relative = relative.join(entry.file_name());
            if relative == Path::new(".research") {
                continue;
            }
            // A link is the app's or the module's own, never followed.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    self.dirs.insert(relative.clone());
                    self.walk(root, &relative);
                }
                Ok(kind) if kind.is_file() => {
                    if let Ok(bytes) = std::fs::read(entry.path()) {
                        self.files.insert(relative, bytes);
                    }
                }
                _ => {}
            }
        }
    }

    /// What `now` has that this does not, lacks, or holds differently: one
    /// line per path, for a failed step to show.
    pub(super) fn differences(&self, now: &Tree) -> Vec<String> {
        let mut out = Vec::new();
        for (path, bytes) in &now.files {
            match self.files.get(path) {
                None => out.push(format!("extra file {}", slashed(path))),
                Some(was) if was != bytes => {
                    out.push(format!("changed file {}", slashed(path)));
                }
                Some(_) => {}
            }
        }
        for path in self.files.keys() {
            if !now.files.contains_key(path) {
                out.push(format!("missing file {}", slashed(path)));
            }
        }
        for path in now.dirs.difference(&self.dirs) {
            out.push(format!("extra folder {}", slashed(path)));
        }
        for path in self.dirs.difference(&now.dirs) {
            out.push(format!("missing folder {}", slashed(path)));
        }
        out
    }

    /// Put `root` back to this: extra files and folders removed, the others
    /// written again where they differ.
    pub(super) fn restore(&self, root: &Path) {
        let now = Tree::read(root);
        for path in now
            .files
            .keys()
            .filter(|path| !self.files.contains_key(*path))
        {
            std::fs::remove_file(root.join(path)).ok();
        }
        // Deepest first, so a folder goes after what it held.
        let extra: Vec<&PathBuf> = now.dirs.difference(&self.dirs).collect();
        for path in extra.into_iter().rev() {
            std::fs::remove_dir_all(root.join(path)).ok();
        }
        for path in &self.dirs {
            std::fs::create_dir_all(root.join(path)).ok();
        }
        for (path, bytes) in &self.files {
            if now.files.get(path) != Some(bytes) {
                std::fs::write(root.join(path), bytes).ok();
            }
        }
    }
}

/// A stage's starting state: [`Baseline::capture`] when the stage begins,
/// [`Run::restore_baseline`] before each module and after the stage.
pub(in crate::scenario) struct Baseline {
    root: PathBuf,
    size: (f32, f32),
    settings: Settings,
    appearance: Appearance,
    /// The project the window shows.
    shown: Option<PathBuf>,
    document: LayoutDocument,
    /// The view holding the keyboard, which the next module's shortcuts and
    /// typing reach.
    focused: Option<String>,
    windows: BTreeSet<WindowId>,
    tree: Tree,
}

impl Baseline {
    pub(in crate::scenario) async fn capture(
        run: &Run,
        cx: &mut AsyncApp,
        root: &Path,
    ) -> Result<Self> {
        // A tab closes by itself some moments after its file goes (the smoke
        // flow's Vim file), so the start is taken once none is left over.
        for _ in 0..20 {
            let orphaned = cx.update(|cx| {
                let document = run.shell.read(cx).document(cx);
                crate::shell::trellis_layout::tidy(&document)
                    .views
                    .values()
                    .map(|view| crate::shell::trellis_layout::file_key(Some(view)))
                    .any(|key| !key.is_empty() && !root.join(key).exists())
            });
            if !orphaned {
                break;
            }
            run.real_time(cx, Duration::from_millis(250), "retry while orphaned")
                .await;
        }
        let size = run.with_window(cx, |_, window, _| {
            let size = window.viewport_size();
            (f32::from(size.width), f32::from(size.height))
        })?;
        Ok(cx.update(|cx| Self {
            root: root.to_path_buf(),
            size,
            settings: crate::settings::get(cx).clone(),
            appearance: LatticeTheme::appearance(cx),
            shown: run.shell.read(cx).root(cx),
            document: run.shell.read(cx).document(cx),
            focused: run
                .shell
                .read(cx)
                .workspace()
                .read(cx)
                .engine()
                .focused_view()
                .map(str::to_string),
            windows: cx
                .windows()
                .iter()
                .map(|window| window.window_id())
                .collect(),
            tree: Tree::read(root),
        }))
    }

    /// Each placed view as `id kind file`, for a failed step to name.
    fn describe(document: &LayoutDocument) -> Vec<String> {
        let tidy = crate::shell::trellis_layout::tidy(document);
        tidy.views
            .iter()
            .map(|(id, view)| {
                format!(
                    "{id} {} {}",
                    view.kind,
                    crate::shell::trellis_layout::file_key(Some(view))
                )
            })
            .collect()
    }

    /// The views the layout places. A document keeps records of views no
    /// panel holds; installing it (`tidy`) drops them, so they are no part of
    /// the start.
    fn views(document: &LayoutDocument) -> BTreeSet<String> {
        crate::shell::trellis_layout::tidy(document)
            .views
            .into_keys()
            .collect()
    }
}

impl Run {
    /// Say what differs from `baseline`, put that back, and say what still
    /// differs (nothing when the start is the baseline). Nothing is waited
    /// for when nothing differs.
    pub(in crate::scenario) async fn restore_baseline(
        &self,
        cx: &mut AsyncApp,
        baseline: &Baseline,
    ) -> Vec<String> {
        let mut left = self.baseline_differences(cx, baseline);
        if left.is_empty() {
            return left;
        }
        self.apply_baseline(cx, baseline).await;
        // The file watch, a reloading editor and a project opening take a
        // moment.
        for _ in 0..20 {
            left = self.baseline_differences(cx, baseline);
            if left.is_empty() {
                break;
            }
            self.real_time(cx, Duration::from_millis(300), "retry restoring baseline")
                .await;
            baseline.tree.restore(&baseline.root);
        }
        left
    }

    async fn apply_baseline(&self, cx: &mut AsyncApp, baseline: &Baseline) {
        // Windows a module opened go first: their shells write what they hold.
        cx.update(|cx| {
            for handle in cx.windows() {
                if !baseline.windows.contains(&handle.window_id()) {
                    handle
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            }
        });
        // A module that stopped between opening another project and coming
        // back leaves the window on it.
        if let Some(shown) = baseline.shown.clone() {
            let away = cx.update(|cx| !same_project(self.shell.read(cx).root(cx), &shown));
            if away {
                self.with_window(cx, move |shell, window, cx| {
                    shell.update(cx, |shell, cx| shell.open_project(shown, window, cx))
                })
                .ok();
                self.wait_for(cx, Duration::from_secs(30), |shell, cx| {
                    same_project(shell.read(cx).root(cx), &baseline.shown.clone().unwrap())
                        && !shell.read(cx).building()
                })
                .await;
            }
        }
        let (width, height) = baseline.size;
        if let Err(error) = self.resize_to(cx, width, height).await {
            log::warn!("e2e reset: the window would not resize: {error:#}");
        }
        cx.update(|cx| {
            crate::settings::update(cx, |settings| *settings = baseline.settings.clone());
            LatticeTheme::set_appearance(baseline.appearance, cx);
        });
        // The files go back before the layout, so a tab of a file a module
        // deleted finds it; and again after, since closing a tab writes the
        // edits its editor holds.
        baseline.tree.restore(&baseline.root);
        let document = baseline.document.clone();
        self.with_window(cx, move |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.install(document, false, window, cx))
        })
        .ok();
        self.flushed(cx).await;
        baseline.tree.restore(&baseline.root);
        if let Some(view) = baseline.focused.clone() {
            self.with_window(cx, move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.select_view(&view, window, cx))
            })
            .ok();
        }
        self.park_pointer(cx).ok();
    }

    fn baseline_differences(&self, cx: &mut AsyncApp, baseline: &Baseline) -> Vec<String> {
        let mut left = Vec::new();
        let size = self
            .with_window(cx, |_, window, _| {
                let size = window.viewport_size();
                (f32::from(size.width), f32::from(size.height))
            })
            .ok();
        if size.is_none_or(|(w, h)| {
            (w - baseline.size.0).abs() > 1. || (h - baseline.size.1).abs() > 1.
        }) {
            left.push(format!(
                "window size {size:?}, baseline {:?}",
                baseline.size
            ));
        }
        cx.update(|cx| {
            if crate::settings::get(cx) != &baseline.settings {
                left.push("settings differ".into());
            }
            if LatticeTheme::appearance(cx) != baseline.appearance {
                left.push("light/dark differs".into());
            }
            let shell = self.shell.read(cx);
            if let Some(shown) = &baseline.shown
                && !same_project(shell.root(cx), shown)
            {
                left.push(format!(
                    "the window shows {:?}, baseline {shown:?}",
                    shell.root(cx)
                ));
            }
            let now = shell.document(cx);
            if Baseline::views(&now) != Baseline::views(&baseline.document) {
                left.push(format!(
                    "open views {:?}, baseline {:?}",
                    Baseline::describe(&now),
                    Baseline::describe(&baseline.document)
                ));
            }
            let focused = shell.workspace().read(cx).engine().focused_view();
            // A baseline with no focused view has no view to hand the keyboard
            // back to (nothing can clear it), so only a recorded view is compared.
            if baseline.focused.is_some() && focused != baseline.focused.as_deref() {
                left.push(format!(
                    "keyboard in {focused:?}, baseline {:?}",
                    baseline.focused
                ));
            }
            let windows: BTreeSet<WindowId> = cx
                .windows()
                .iter()
                .map(|window| window.window_id())
                .collect();
            if windows != baseline.windows {
                left.push(format!(
                    "{} windows, baseline {}",
                    windows.len(),
                    baseline.windows.len()
                ));
            }
        });
        left.extend(baseline.tree.differences(&Tree::read(&baseline.root)));
        left
    }
}

/// A path relative to the project's root as the project names it, with `/`
/// on every platform (`display` shows `\` on Windows), so a failed step reads
/// the same wherever it ran.
fn slashed(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether the window shows `shown`, by the folder it names.
fn same_project(now: Option<PathBuf>, shown: &Path) -> bool {
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    now.is_some_and(|now| canonical(&now) == canonical(shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
        std::fs::write(dir.path().join("main.tex"), "\\input{chapters/intro}\n").unwrap();
        std::fs::write(dir.path().join("chapters/intro.tex"), "Hello.\n").unwrap();
        dir
    }

    // The reset's intent: a module that edits, adds and deletes files and
    // folders leaves nothing for the next one.
    #[test]
    fn restore_undoes_edits_additions_and_deletions() {
        let dir = project();
        let root = dir.path();
        let base = Tree::read(root);
        std::fs::write(root.join("chapters/intro.tex"), "Autosaved. Hello.\n").unwrap();
        std::fs::remove_file(root.join("main.tex")).unwrap();
        std::fs::create_dir_all(root.join("papers/inner")).unwrap();
        std::fs::write(root.join("papers/inner/a.bib"), "@misc{a}").unwrap();
        std::fs::write(root.join("figure-check.pdf"), b"%PDF").unwrap();
        // The app's library does not follow these files, so the restore
        // leaves them be.
        std::fs::create_dir_all(root.join(".research")).unwrap();
        std::fs::write(root.join(".research/library.json"), "{}").unwrap();

        let dirty = base.differences(&Tree::read(root));
        assert_eq!(
            dirty,
            vec![
                "changed file chapters/intro.tex",
                "extra file figure-check.pdf",
                "extra file papers/inner/a.bib",
                "missing file main.tex",
                "extra folder papers",
                "extra folder papers/inner",
            ]
        );

        base.restore(root);
        assert!(base.differences(&Tree::read(root)).is_empty());
        assert_eq!(
            std::fs::read_to_string(root.join("chapters/intro.tex")).unwrap(),
            "Hello.\n"
        );
        assert!(!root.join("papers").exists());
        assert!(root.join(".research/library.json").exists());
    }
}
