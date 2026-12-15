//! The shell's editors: the one open on a path, opening one, the ones still
//! open, and the one the writer was last in.

use std::path::Path;

use gpui::{App, Context, Entity, Focusable as _, WeakEntity, Window};

use super::Shell;
use crate::editor_panel::EditorPanel;

impl Shell {
    /// The editor already open on `path`, if any.
    pub(crate) fn open_editor(&mut self, path: &Path, cx: &App) -> Option<Entity<EditorPanel>> {
        self.open_editors()
            .into_iter()
            .find(|editor| editor.read(cx).path() == path)
    }

    /// The editor on `path`, opened if it is not yet; it is not placed in
    /// the dock.
    pub(crate) fn editor_for(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<EditorPanel>> {
        if let Some(editor) = self.open_editor(path, cx) {
            return Some(editor);
        }
        // A paper's text readied while the pointer rested on its row; what
        // is still pending gives way to this open.
        self.cancel_prewarm();
        if let Some(editor) = self.take_prewarmed(path, cx) {
            editor.update(cx, |editor, cx| editor.check_disk(cx));
            self.take_editor(&editor, window, cx);
            return Some(editor);
        }
        let project = self.project.clone()?;
        // A definition in the standard library or a package opens to read,
        // named for where it is from, however a saved layout names it.
        let external = crate::python_help::is_python_path(&path.to_string_lossy())
            && crate::python_help::outside_project(project.read(cx).root(), path);
        let opened = if external {
            EditorPanel::open_external(
                path.to_path_buf(),
                crate::python_help::origin_of(path),
                project,
                self.build_panel.clone(),
                window,
                cx,
            )
        } else {
            EditorPanel::open(
                path.to_path_buf(),
                project,
                self.build_panel.clone(),
                window,
                cx,
            )
        };
        match opened {
            Ok(editor) => {
                self.take_editor(&editor, window, cx);
                Some(editor)
            }
            Err(error) => {
                let root = self
                    .project
                    .as_ref()
                    .map(|project| project.read(cx).root().to_path_buf());
                super::open_failure::show(&error, root.as_deref(), path, cx);
                None
            }
        }
    }

    /// An editor just opened joins the shell's: the library's papers, the
    /// place the file was left, its events, and the focus it reports.
    fn take_editor(
        &mut self,
        editor: &Entity<EditorPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let papers = self.papers.clone();
        editor.update(cx, |editor, cx| {
            editor.set_papers(papers, cx);
            // Where the file was left, in this run or an earlier one; an
            // open at a line of its own moves on from it.
            editor.restore_place(window, cx);
        });
        self.adopt_editor(editor, window, cx);
        // However its tab went, the document is closed: the images it saved
        // and nothing mentions now go (`editor_images.rs`).
        if let Some(project) = self.project.clone() {
            cx.observe_release(editor, move |this, editor, cx| {
                let document = editor.relative().to_string();
                this.settle_document_images(project.clone(), document, cx)
            })
            .detach();
        }
        let weak = editor.downgrade();
        cx.on_focus_in(&editor.focus_handle(cx), window, move |this, _, cx| {
            this.set_active_editor(Some(weak.clone()), cx);
        })
        .detach();
    }

    pub(crate) fn open_editors(&mut self) -> Vec<Entity<EditorPanel>> {
        self.editors.retain(|editor| editor.upgrade().is_some());
        self.editors
            .iter()
            .filter_map(WeakEntity::upgrade)
            .collect()
    }

    /// Proofread, polish or (with no ask) rewrite the selection of the
    /// editor in front, focused again first.
    pub(crate) fn proofread_in_front(
        &mut self,
        ask: Option<lattice_editor::proofread::Ask>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        let source = editor.read(cx).editor().focus_handle(cx);
        window.focus(&source, cx);
        editor.update(cx, |editor, cx| editor.proofread_action(ask, window, cx));
    }

    /// The editor the writer was last in, if it is still open.
    pub(crate) fn active_editor(&self) -> Option<Entity<EditorPanel>> {
        self.active_editor.as_ref().and_then(WeakEntity::upgrade)
    }

    /// The editor the writer is now in, or none. Reveal cursor in PDF
    /// follows it here, as the Tauri app's follows the active document: the
    /// editor's own focus event comes only once its window is active, so a
    /// file opened into a window in the background (by an outside agent, a
    /// drop from Finder, or with the PDF's own window in front) would leave
    /// the button as the file before it had it.
    pub(super) fn set_active_editor(
        &mut self,
        editor: Option<WeakEntity<EditorPanel>>,
        cx: &mut Context<Self>,
    ) {
        self.active_editor = editor;
        self.refresh_reveal(cx);
    }
}
