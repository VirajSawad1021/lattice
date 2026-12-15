//! Unused images…: the project tree's ⋯ menu and the palette's Project
//! command (LATT-656). It lists every image (png, jpg, jpeg, webp, gif, svg,
//! pdf; `.git` and `.research` left out) that no text file and no open buffer
//! mentions, with a thumbnail, its path and its size, in `dialog.rs`. Images
//! an editor saved and nobody changed are ticked; images added by hand or
//! pasted before the cleanup existed are not.
//!
//! Confirming reads every reference again, then moves the ticked images that
//! are still unmentioned to the system Trash. Both the reference check and the
//! move are lattice-core's (`project/editor_images`), the automatic
//! cleanup's own. The classic Windows and Linux app has no such review.

mod dialog;

use gpui::{AppContext as _, Context, InteractiveElement as _, Window, actions};
use lattice_core::project::{self as core_project, EditorImageDestination};
use lattice_i18n::t;

use super::{
    Shell,
    commands::{Command, CommandContext, Section},
    parts::Part,
};

pub(super) use dialog::install as install_dialog;

actions!(lattice, [ShowUnusedImages]);

impl Shell {
    pub(crate) fn show_unused_images(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let root = project.read(cx).root().to_path_buf();
        let shell = cx.weak_entity();
        let dialog = dialog::install(cx);
        let serial = dialog.update(cx, |dialog, cx| {
            dialog.begin(
                root.clone(),
                move |paths, _, cx| {
                    shell
                        .update(cx, |shell, cx| shell.remove_unused_images(paths, cx))
                        .ok();
                },
                cx,
            )
        });
        // What the open buffers say counts, saved or not.
        let buffers = self.image_buffers(cx);
        let found =
            cx.background_spawn(async move { core_project::list_unused_images(&root, &buffers) });
        cx.spawn(async move |_, cx| {
            let found = found.await;
            dialog.update(cx, |dialog, cx| dialog.listed(serial, found, cx));
        })
        .detach();
    }

    /// Move `paths` to the Trash, each only if nothing mentions it any more.
    fn remove_unused_images(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let root = project.read(cx).root().to_path_buf();
        let buffers = self.image_buffers(cx);
        let work = cx.background_spawn(async move {
            core_project::remove_unused_images(
                &root,
                &paths,
                &buffers,
                EditorImageDestination::Trash,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |_, cx| {
                project.update(cx, |project, cx| project.entries_changed(cx));
                match result {
                    Err(message) => crate::notices::error(
                        t!("Unused images"),
                        t!("Nothing was moved: {message}", message = message),
                        cx,
                    ),
                    Ok(removal) => report(&removal, cx),
                }
            })
            .ok();
        })
        .detach();
    }
}

fn report(removal: &core_project::UnusedRemoval, cx: &mut gpui::App) {
    if !removal.failed.is_empty() {
        crate::notices::error(
            t!("Unused images"),
            t!(
                "{count} image(s) could not be moved to the Trash and stay in the project.",
                count = removal.failed.len()
            ),
            cx,
        );
    }
    if !removal.kept.is_empty() {
        crate::notices::warning(
            t!(
                "{count} image(s) stayed because a file now mentions them.",
                count = removal.kept.len()
            ),
            cx,
        );
    }
    if !removal.removed.is_empty() {
        crate::notices::info(
            t!("Unused images"),
            t!(
                "{count} image(s) moved to the Trash.",
                count = removal.removed.len()
            ),
            cx,
        );
    }
}

fn commands(context: &CommandContext, out: &mut Vec<Command>) {
    if context.in_project {
        out.push(
            Command::new(
                "unused-images",
                t!("Unused images…"),
                Section::Project,
                ShowUnusedImages,
            )
            .keywords(t!("pictures figures clean up delete trash")),
        );
    }
}

/// The part has no state; the type only keys its slot.
struct Unused;

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(Unused),
    views: &[],
    actions: |element, cx| {
        element.on_action(
            cx.listener(|this: &mut Shell, _: &ShowUnusedImages, window, cx| {
                this.show_unused_images(window, cx)
            }),
        )
    },
    commands,
};
