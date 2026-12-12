#![cfg(target_os = "macos")]
//! The e2e checks of go to definition in a Typst source
//! (`editor_panel/definition.rs`, `lattice-editor/src/typst.rs`): F12 with the
//! caret in the path an `#include` writes opens that file, and a native
//! ⌘-click on the path does too; a ⌘-click on a name in code opens the
//! `#let` that defines it, and on the same word in prose opens nothing.
//! A hex colour literal shows its swatch (`colour_swatches.rs`), also after a
//! rename to another kind of file and back. The journal, its style and the
//! entry it includes are written into the scratch project for this module and
//! taken out after, as `latex_visual_figures` writes its chapter.

use std::{ops::Range, path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{
    AsyncApp, Capslock, Entity, Keystroke, Modifiers, ModifiersChangedEvent, MouseMoveEvent,
    Pixels, PlatformInput, Point, point, px,
};
use lattice_editor::LatticeEditor;
use serde_json::json;

use super::super::Steps;
use crate::{editor_panel::EditorPanel, native, scenario::Run};

const JOURNAL: &str = "e2e-journal.typ";
/// The journal's name while it is renamed to a file that is not Typst.
const JOURNAL_TEXT_FILE: &str = "e2e-journal.txt";
const STYLE: &str = "e2e-style.typ";
const ENTRY: &str = "entries/e2e-one.typ";
const JOURNAL_TEXT: &str = "#import \"e2e-style.typ\": journal-entry\n#show: journal-entry\n#let accent = rgb(\"#d4572a\")\n\nThe accent of every journal-entry page.\n#text(fill: accent)[Entries follow.]\n\n#include \"entries/e2e-one.typ\"\n";
/// Blank lines after the journal's text, enough for it to scroll.
const JOURNAL_TAIL: usize = 80;
const STYLE_TEXT: &str = "// The look every entry shares.\n#let journal-entry(body) = {\n  set text(fill: rgb(\"#2a6fd4\"))\n  body\n}\n";
const ENTRY_TEXT: &str = "= One\n\nThe entry the journal includes.\n";
/// Where `journal-entry`, which the style defines, sits in code and where
/// the same word sits in prose, with the place of a character in the name.
const IMPORTED_IN_CODE: (&str, usize) = ("#show: journal-entry", 9);
const IMPORTED_IN_PROSE: (&str, usize) = ("every journal-entry", 8);
/// The layer `colour_swatches.rs` draws in.
const SWATCH_LAYER: &str = "colour-swatches";

impl Run {
    pub(super) async fn typst_definition(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        std::fs::create_dir_all(root.join("entries"))?;
        let tail = "\n".repeat(JOURNAL_TAIL);
        std::fs::write(root.join(JOURNAL), format!("{JOURNAL_TEXT}{tail}"))?;
        std::fs::write(root.join(STYLE), STYLE_TEXT)?;
        std::fs::write(root.join(ENTRY), ENTRY_TEXT)?;
        // A save would build the journal as a document of its own.
        let builds = cx.update(|cx| crate::settings::get(cx).auto_build_mode);
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.auto_build_mode = lattice_settings::AutoBuildMode::Manual
            })
        });
        let result = self.typst_definition_steps(cx, steps, root).await;
        for file in [JOURNAL, JOURNAL_TEXT_FILE, STYLE, ENTRY] {
            std::fs::remove_file(root.join(file)).ok();
        }
        std::fs::remove_dir(root.join("entries")).ok();
        cx.update(|cx| crate::settings::update(cx, |settings| settings.auto_build_mode = builds));
        result
    }

    async fn typst_definition_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let journal = root.join(JOURNAL);
        let native = self.native(cx)?;
        let active = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                self.shell
                    .read(cx)
                    .active_editor()
                    .map(|editor| editor.read(cx).relative().to_string())
            })
        };
        let path = find(JOURNAL_TEXT, ENTRY)?;
        let swatch = find(JOURNAL_TEXT, "rgb(")?.start;
        // The underline and the swatches wait on hover and on the overlay's
        // painting, which only an active window does.
        let _front = self.focused(cx, "typst_definition").await?;
        // ⌘ underlines only a path the project lists, and the files written
        // above are listed after a scan; the underline is worked out as the
        // pointer moves, so a scan landing after the move would leave none.
        if let Some(project) = cx.update(|cx| self.shell.read(cx).project().cloned()) {
            cx.update(|cx| project.update(cx, |project, cx| project.rescan(cx)));
        }
        let listed = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell.read(cx).project().is_some_and(|project| {
                    let files = project.read(cx).files();
                    lists(files, ENTRY) && lists(files, STYLE)
                })
            })
            .await;
        anyhow::ensure!(listed, "the project does not list the journal's files");

        let panel = self.open(cx, &journal, Some(1))?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        let swatched = self.typst_swatch_drawn(cx, &lattice, swatch, true).await;
        steps.check(
            "a Typst file shows a colour swatch before an rgb(\"#hex\") literal",
            swatched,
            json!({ "inline": inline_layers(cx, &lattice) }),
        );

        // F12 with the caret in the path the #include writes.
        let at = path.start + 2;
        self.select(cx, &panel, at, at)?;
        let f12 = Keystroke::parse("f12").map_err(|error| anyhow::anyhow!("{error}"))?;
        self.with_window(cx, move |_, window, cx| window.dispatch_keystroke(f12, cx))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let opened = self.typst_opens(cx, ENTRY).await;
        steps.check(
            "F12 on the path an #include writes in a Typst file opens that file",
            opened,
            json!({ "opened": active(cx) }),
        );
        self.adapter_shot(cx, "typst-definition-f12").await;

        // A native ⌘-click on the same path, with ⌘ held over it first.
        let panel = self.open(cx, &journal, Some(1))?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        self.pause(cx, Duration::from_millis(300)).await;
        let (_, rect) = self
            .typst_point_at(cx, &panel, &lattice, ENTRY, 2, true)
            .await?;
        native::send_command_click(native, point(rect.left() + px(3.), rect.center().y))?;
        let clicked = self.typst_opens(cx, ENTRY).await;
        steps.check(
            "a ⌘-click on the path an #include writes in a Typst file opens that file",
            clicked,
            json!({ "opened": active(cx) }),
        );
        self.typst_hold_command(cx, false)?;

        // A ⌘-click on a name in code opens the #let that defines it.
        let panel = self.open(cx, &journal, Some(1))?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        self.pause(cx, Duration::from_millis(300)).await;
        let (_, rect) = self
            .text_point(cx, &panel, &lattice, IMPORTED_IN_CODE.0, IMPORTED_IN_CODE.1)
            .await?;
        native::send_command_click(native, point(rect.left() + px(3.), rect.center().y))?;
        let line = STYLE_TEXT[..find(STYLE_TEXT, "#let journal-entry")?.start]
            .matches('\n')
            .count()
            + 1;
        let at_let = self
            .wait_for(cx, Duration::from_secs(5), move |shell, cx| {
                shell.read(cx).active_editor().is_some_and(|editor| {
                    let editor = editor.read(cx);
                    let (text, caret) = editor.text_and_caret(cx);
                    editor.relative() == STYLE
                        && text[..caret.min(text.len())].matches('\n').count() + 1 == line
                })
            })
            .await;
        steps.check(
            "a ⌘-click on a name in a Typst file opens the #let that defines it",
            at_let,
            json!({ "opened": active(cx), "line": line }),
        );
        self.adapter_shot(cx, "typst-definition-let").await;

        // The same word in prose opens nothing: the click adds a cursor, as
        // it does anywhere else.
        let panel = self.open(cx, &journal, Some(1))?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        self.pause(cx, Duration::from_millis(300)).await;
        let (_, rect) = self
            .text_point(
                cx,
                &panel,
                &lattice,
                IMPORTED_IN_PROSE.0,
                IMPORTED_IN_PROSE.1,
            )
            .await?;
        let cursors =
            |cx: &mut AsyncApp| cx.update(|cx| panel.read(cx).editor().read(cx).selections.count());
        let before = cursors(cx);
        native::send_command_click(native, point(rect.left() + px(3.), rect.center().y))?;
        self.pause(cx, Duration::from_millis(800)).await;
        let stayed = active(cx);
        let after = cursors(cx);
        steps.check(
            "a ⌘-click on a word of prose spelled as a name opens nothing and adds a cursor",
            stayed.as_deref() == Some(JOURNAL) && after == before + 1,
            json!({ "active": stayed, "cursors_before": before, "cursors_after": after }),
        );

        // Renamed to a file that is not Typst, the journal loses its
        // swatch; renamed back, it has it again.
        let gone = self
            .typst_rename_journal(cx, JOURNAL, JOURNAL_TEXT_FILE)
            .await?
            && self.typst_swatch_drawn(cx, &lattice, swatch, false).await;
        let back = self
            .typst_rename_journal(cx, JOURNAL_TEXT_FILE, JOURNAL)
            .await?
            && self.typst_swatch_drawn(cx, &lattice, swatch, true).await;
        steps.check(
            "renamed from .typ the file loses its swatch, and renamed back it shows it again",
            gone && back,
            json!({ "gone": gone, "back": back, "inline": inline_layers(cx, &lattice) }),
        );
        Ok(())
    }

    /// Bring the pointer over `needle`'s `nth` character in `panel`, ⌘ held
    /// or not; where that character is on screen.
    async fn typst_point_at(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
        lattice: &Entity<LatticeEditor>,
        needle: &str,
        nth: usize,
        command: bool,
    ) -> Result<(usize, gpui::Bounds<Pixels>)> {
        let (offset, rect) = self.text_point(cx, panel, lattice, needle, nth).await?;
        self.typst_move_pointer(cx, rect.center(), command)?;
        Ok((offset, rect))
    }

    /// The pointer coming to `position`, as GPUI hears a move.
    fn typst_move_pointer(
        &self,
        cx: &mut AsyncApp,
        position: Point<Pixels>,
        command: bool,
    ) -> Result<()> {
        self.with_window(cx, move |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers: command_held(command),
                }),
                cx,
            );
        })
    }

    /// ⌘ going down or up, heard along the focused editor's path.
    fn typst_hold_command(&self, cx: &mut AsyncApp, command: bool) -> Result<()> {
        self.with_window(cx, move |_, window, cx| {
            window.dispatch_event(
                PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                    modifiers: command_held(command),
                    capslock: Capslock::default(),
                }),
                cx,
            );
        })
    }

    /// Whether a swatch comes to be drawn at `offset` (`shown`), or comes to
    /// be drawn nowhere.
    async fn typst_swatch_drawn(
        &self,
        cx: &mut AsyncApp,
        lattice: &Entity<LatticeEditor>,
        offset: usize,
        shown: bool,
    ) -> bool {
        let lattice = lattice.clone();
        self.wait_for(cx, Duration::from_secs(5), move |_, cx| {
            let inline = lattice.read(cx).painted().inline;
            let swatches: Vec<usize> = inline
                .iter()
                .filter(|(layer, ..)| *layer == SWATCH_LAYER)
                .map(|(_, at, _)| *at)
                .collect();
            if shown {
                swatches == [offset]
            } else {
                swatches.is_empty()
            }
        })
        .await
    }

    /// Whether the active editor comes to be `relative`.
    async fn typst_opens(&self, cx: &mut AsyncApp, relative: &'static str) -> bool {
        self.wait_for(cx, Duration::from_secs(5), move |shell, cx| {
            shell
                .read(cx)
                .active_editor()
                .is_some_and(|editor| editor.read(cx).relative() == relative)
        })
        .await
    }

    /// Rename the open journal in the file tree, as its menu does; whether
    /// the file and its tab moved to `to`.
    async fn typst_rename_journal(
        &self,
        cx: &mut AsyncApp,
        from: &str,
        to: &'static str,
    ) -> Result<bool> {
        if let Some(project) = cx.update(|cx| self.shell.read(cx).project().cloned()) {
            cx.update(|cx| project.update(cx, |project, cx| project.rescan(cx)));
        }
        let listed = self
            .wait_for(cx, Duration::from_secs(5), {
                let from = from.to_string();
                move |shell, cx| {
                    shell
                        .read(cx)
                        .file_tree()
                        .read(cx)
                        .row_paths(cx)
                        .contains(&from)
                }
            })
            .await;
        anyhow::ensure!(listed, "{from} is not in the file tree");
        let tree = cx.update(|cx| self.shell.read(cx).file_tree().clone());
        let from = from.to_string();
        self.with_window(cx, |_, window, cx| {
            tree.update(cx, |tree, cx| tree.begin_rename(from, window, cx))
        })?;
        self.pause(cx, Duration::from_millis(200)).await;
        self.with_window(cx, |_, window, cx| {
            tree.update(cx, |tree, cx| tree.confirm_name(to, window, cx))
        })?;
        Ok(self
            .wait_for(cx, Duration::from_secs(8), move |shell, cx| {
                shell
                    .read(cx)
                    .active_editor_path(cx)
                    .is_some_and(|path| path == to)
            })
            .await)
    }
}

fn lists(nodes: &[lattice_core::models::FileNode], path: &str) -> bool {
    nodes
        .iter()
        .any(|node| node.path == path || lists(&node.children, path))
}

fn command_held(command: bool) -> Modifiers {
    Modifiers {
        platform: command,
        ..Modifiers::default()
    }
}

/// Where `needle` first is in `text`.
fn find(text: &str, needle: &str) -> Result<Range<usize>> {
    let start = text
        .find(needle)
        .with_context(|| format!("{needle} is in the fixture"))?;
    Ok(start..start + needle.len())
}

fn inline_layers(cx: &mut AsyncApp, lattice: &Entity<LatticeEditor>) -> Vec<(String, usize)> {
    cx.update(|cx| {
        lattice
            .read(cx)
            .painted()
            .inline
            .iter()
            .map(|(layer, offset, _)| (layer.to_string(), *offset))
            .collect()
    })
}
