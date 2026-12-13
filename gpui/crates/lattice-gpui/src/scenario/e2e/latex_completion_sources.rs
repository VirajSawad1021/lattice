#![cfg(target_os = "macos")]
//! The e2e checks of the completion sources that read the project's files
//! (`lattice_editor::latex::project_completions`) and TexLab
//! (`latex::texlab_completions`), typed with native keys: `\input{chap`
//! lists the chapter's `.tex` file and Enter writes it, and, with TexLab
//! installed, TexLab's items join the menu (the `\input`'s folder entry,
//! which Lattice's own sources never list). Which other files, commands and
//! chemnum keys each source lists, and the half-typed-key and `\rcmpd{`
//! rewrite rules, are pure logic in `project_completions.rs`'s and
//! `compound_completion.rs`'s own unit tests.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_editor::TexlabService;
use serde_json::json;

use super::Steps;
use crate::{editor_panel::EditorPanel, scenario::Run};

const SCRATCH: &str = "completion.tex";
const TEXT: &str = "\\newcommand{\\Rset}{\\mathbb{R}}\n\n";

impl Run {
    pub(super) async fn latex_completion_sources(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let scratch = root.join(SCRATCH);
        std::fs::write(&scratch, TEXT)?;
        let panel = self.open(cx, &scratch, Some(3))?;
        self.flushed(cx).await;

        // With TexLab installed, read the menu once TexLab's answer has joined
        // it: the first ask may wait for TexLab to start (1.5 s) behind a
        // diagnostics sync holding its pool (up to 1.2 s), and then for the
        // ask itself (up to 1.2 s), well past the pause `typed_menu` takes.
        let texlab = TexlabService::available().then_some("chapters");
        let input_menu = self
            .typed_menu_until(cx, &panel, "\\input{chap", texlab)
            .await?;
        self.completion_shot(cx, "completion-input").await;
        self.press(cx, '\n', false).await?;
        self.flushed(cx).await;
        let text = self.editor_text(cx, &panel);
        steps.check(
            "typing in an \\input's braces lists the project's .tex files; Enter writes the path",
            input_menu.iter().any(|label| label == "chapters/intro.tex")
                && text.contains("\\input{chapters/intro.tex}"),
            json!({ "menu": input_menu, "text": text }),
        );

        if TexlabService::available() {
            steps.check(
                "with TexLab installed, its completions join the menu: an \\input's lists TexLab's folder entry beside Lattice's files",
                input_menu.iter().any(|label| label == "chapters"),
                json!({ "menu": input_menu }),
            );
        } else {
            steps.check(
                "TexLab's completions join the menu (skipped: texlab is not installed)",
                true,
                json!({ "skipped": true }),
            );
        }

        // Put the buffer back so closing asks nothing, then clear up.
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    let len = panel.text_and_caret(cx).0.len();
                    panel.replace_range(0, len, TEXT, 0, window, cx)
                })
            }
        })?;
        self.close_panel(cx, &panel).await?;
        std::fs::remove_file(&scratch).ok();
        Ok(())
    }

    /// Type `text` with native keys and read the menu that opens, once it
    /// offers `label` (an item a later-answering source adds), or after a
    /// bound if it never does.
    async fn typed_menu_until(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
        text: &str,
        label: Option<&'static str>,
    ) -> Result<Vec<String>> {
        self.type_text(cx, text).await?;
        let editor = cx.update(|cx| panel.read(cx).editor().clone());
        let wait_editor = editor.clone();
        self.wait_for(cx, Duration::from_secs(4), move |_, cx| {
            wait_editor.read(cx).has_visible_completions_menu()
        })
        .await;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        match label {
            Some(label) => {
                // Up to about 4 s by the bounds above, longer on a busy
                // machine (it failed once in four at 5 s); the wait ends as
                // soon as the item is in.
                let wait_lattice = lattice.clone();
                self.wait_for(cx, Duration::from_secs(15), move |_, cx| {
                    wait_lattice
                        .read(cx)
                        .offered_completions()
                        .iter()
                        .any(|offered| offered.as_ref() == label)
                })
                .await;
            }
            // TexLab's answer joins the menu a little after it opens.
            None => {
                self.real_time(cx, Duration::from_millis(400), "TexLab answer joins menu")
                    .await
            }
        }
        Ok(cx.update(|cx| {
            if !editor.read(cx).has_visible_completions_menu() {
                return Vec::new();
            }
            lattice
                .read(cx)
                .offered_completions()
                .into_iter()
                .map(|label| label.to_string())
                .collect()
        }))
    }
}

/// This file's registration as the e2e module `latex_completion_sources`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 117,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-editor/src/latex/project_completions.rs",
        "gpui/crates/lattice-editor/src/latex/texlab_completions.rs",
        "gpui/crates/lattice-editor/src/latex/compound_completion.rs",
        "gpui/crates/lattice-editor/src/latex/compound_places.rs",
        "gpui/crates/lattice-editor/src/completion.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.latex_completion_sources(cx, steps, &fixture.root)),
};
