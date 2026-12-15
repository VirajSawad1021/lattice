//! Looking after the images the editors save into the project
//! (lattice-core's `project/editor_images.rs`; `docs/markdown.md`).
//!
//! An image pasted or dropped into a Markdown file is recorded when it is
//! saved. Half a second after a buffer changes, a recorded image no text
//! file and no open buffer mentions moves out of the project tree into
//! `.research/held-images/`, and comes back the moment a buffer mentions it
//! again (⌘Z) or the visual editor asks for it (`md:load-asset`). When a
//! document closes, only its own images are settled; when the project closes
//! or the app quits, all of them; and a project's opening settles what a
//! crash left. What is still unmentioned goes to the system Trash. A project
//! linked to Overleaf holds nothing and is swept only at a close, once its
//! sync is idle.

use std::{path::Path, time::Duration};

use gpui::{App, AppContext as _, Context, Entity};
use lattice_core::project::{
    self as core_project, EditorImageDestination, EditorImageOptions, EditorImagePass,
    EditorImageReport,
};

use super::Shell;
use crate::{editor_panel::EditorPanel, project::Project};

const HOLD_DELAY: Duration = Duration::from_millis(500);
/// An image saved this recently is left for its editor to insert.
const HOLD_GRACE_SECONDS: u64 = 1;
const SYNC_POLL: Duration = Duration::from_millis(250);
const SYNC_WAIT: Duration = Duration::from_secs(30);

/// The Markdown file an editor's saved images are recorded against. Other
/// files (a LaTeX source, the tree's own imports) record none, so their
/// images are never moved.
pub(super) fn recorded_document(editor: &EditorPanel) -> Option<String> {
    editor
        .relative()
        .to_ascii_lowercase()
        .ends_with(".md")
        .then(|| editor.relative().to_string())
}

/// What a pass looks at; see lattice-core's `EditorImageOptions`.
#[derive(Default, Clone)]
struct Scope {
    under: Option<String>,
    open: Option<Vec<String>>,
    after_close: bool,
}

fn tidy(
    root: &Path,
    pass: EditorImagePass,
    buffers: &[String],
    scope: &Scope,
) -> Option<EditorImageReport> {
    let options = EditorImageOptions {
        buffers,
        destination: EditorImageDestination::Trash,
        grace_seconds: if pass == EditorImagePass::Hold {
            HOLD_GRACE_SECONDS
        } else {
            0
        },
        only_documents_under: scope.under.as_deref(),
        open_documents: scope.open.as_deref(),
        after_close: scope.after_close,
    };
    core_project::tidy(root, pass, &options)
        .inspect_err(|error| log::warn!("editor images: {error}"))
        .ok()
}

impl Shell {
    /// The text of every open buffer, saved or not: a mention in any of them
    /// keeps its image.
    pub(super) fn image_buffers(&mut self, cx: &App) -> Vec<String> {
        self.open_editors()
            .iter()
            .map(|editor| editor.read(cx).text_and_caret(cx).0)
            .collect()
    }

    /// A buffer changed or was saved: hold and put back images once it has
    /// rested for a moment. Only images of the open documents are looked at.
    pub(super) fn schedule_image_hold(&mut self, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        self._image_hold = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_DELAY).await;
            this.update(cx, |this, cx| {
                let Some(project) = this.project.clone() else {
                    return;
                };
                let buffers = this.image_buffers(cx);
                let open = this
                    .open_editors()
                    .iter()
                    .map(|editor| editor.read(cx).relative().to_string())
                    .collect();
                let scope = Scope {
                    open: Some(open),
                    ..Scope::default()
                };
                Self::run_image_pass(project, EditorImagePass::Hold, buffers, scope, cx);
            })
            .ok();
        }));
    }

    /// A project opened: settle what an earlier run left behind (a crash, an
    /// image saved but never inserted). A project linked to Overleaf is left
    /// for the sweep at close.
    pub(super) fn settle_images(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let buffers = self.image_buffers(cx);
        Self::run_image_pass(
            project,
            EditorImagePass::Settle,
            buffers,
            Scope::default(),
            cx,
        );
    }

    /// The document at `document` closed in `project`: its images go to the
    /// Trash unless something still mentions them, once an Overleaf sync is
    /// idle. Another document's images stay held, so ⌘Z there still works.
    pub(super) fn settle_document_images(
        &mut self,
        project: Entity<Project>,
        document: String,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut waited = Duration::ZERO;
            while this
                .read_with(cx, |this, cx| this.image_sync_running(cx))
                .unwrap_or(false)
            {
                if waited >= SYNC_WAIT {
                    // The next close sweeps it.
                    return;
                }
                cx.background_executor().timer(SYNC_POLL).await;
                waited += SYNC_POLL;
            }
            this.update(cx, |this, cx| {
                // A project left meanwhile was settled whole when it was left.
                if this.project.as_ref() != Some(&project) {
                    return;
                }
                let buffers = this.image_buffers(cx);
                let scope = Scope {
                    under: Some(document),
                    after_close: true,
                    ..Scope::default()
                };
                Self::run_image_pass(project, EditorImagePass::Settle, buffers, scope, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Whether a linked project's Overleaf sync is running, which holds back
    /// the sweeps at close.
    fn image_sync_running(&self, cx: &App) -> bool {
        let bridge = self.overleaf.read(cx);
        bridge.linked() && bridge.syncing()
    }

    /// Documents or folders were deleted from the tree: the images their
    /// Markdown saved go to the Trash unless something else mentions them. A
    /// project linked to Overleaf is left for the sweep at close.
    pub(super) fn settle_images_of(&mut self, deleted: &[String], cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let root = project.read(cx).root().to_path_buf();
        let buffers = self.image_buffers(cx);
        let deleted = deleted.to_vec();
        cx.spawn(async move |this, cx| {
            let changed = cx
                .background_spawn(async move {
                    deleted.iter().fold(false, |changed, path| {
                        let scope = Scope {
                            under: Some(path.clone()),
                            ..Scope::default()
                        };
                        let report = tidy(&root, EditorImagePass::Settle, &buffers, &scope);
                        changed || report.is_some_and(|report| report.changed_the_tree())
                    })
                })
                .await;
            if changed {
                this.update(cx, |_, cx| {
                    project.update(cx, |project, cx| project.entries_changed(cx))
                })
                .ok();
            }
        })
        .detach();
    }

    /// The window is leaving `project` for another: settle it as it stands,
    /// unless an Overleaf sync is still running there.
    pub(super) fn settle_images_leaving(
        &mut self,
        project: Entity<Project>,
        cx: &mut Context<Self>,
    ) {
        let buffers = self.image_buffers(cx);
        let scope = Scope {
            after_close: !self.image_sync_running(cx),
            ..Scope::default()
        };
        Self::run_image_pass(project, EditorImagePass::Settle, buffers, scope, cx);
    }

    /// The app is quitting: no time to wait for a task, and the editors have
    /// just written what they hold. A sync still running leaves it for the
    /// next close.
    pub(super) fn settle_images_at_quit(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.image_sync_running(cx) {
            return;
        }
        let root = project.read(cx).root().to_path_buf();
        let buffers = self.image_buffers(cx);
        let scope = Scope {
            after_close: true,
            ..Scope::default()
        };
        tidy(&root, EditorImagePass::Settle, &buffers, &scope);
    }

    fn run_image_pass(
        project: Entity<Project>,
        pass: EditorImagePass,
        buffers: Vec<String>,
        scope: Scope,
        cx: &mut Context<Self>,
    ) {
        let root = project.read(cx).root().to_path_buf();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_spawn(async move { tidy(&root, pass, &buffers, &scope) })
                .await;
            if report.is_some_and(|report| report.changed_the_tree()) {
                this.update(cx, |_, cx| {
                    project.update(cx, |project, cx| project.entries_changed(cx))
                })
                .ok();
            }
        })
        .detach();
    }
}
