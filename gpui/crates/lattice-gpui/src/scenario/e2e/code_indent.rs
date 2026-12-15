//! The e2e check of Enter in a code file (`lattice_editor::code_languages`),
//! typed with native keys into a scratch Python file as a writer types a
//! function: Enter after a line ending in a colon indents the new line one
//! level deeper, and Enter on an indented line, a blank one included, keeps
//! its indentation, as Zed's own Python does. It stands for a writer's
//! report that Enter after `def f():` left the caret at column 0, so every
//! block was indented by hand. The scratch file's tab is closed and the
//! file removed after.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::scenario::Run;

impl Run {
    pub(super) async fn code_indent(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let path = root.join("indent.py");
        std::fs::write(&path, "")?;
        let editor = self.open(cx, &path, None)?;
        // The registry builds a code language in the background the first
        // time a file names it, and Enter indents by that language.
        let language = |cx: &mut gpui::App| {
            editor
                .read(cx)
                .language_buffer()
                .read(cx)
                .language()
                .map(|language| language.name().to_string())
        };
        self.wait_for(cx, Duration::from_secs(5), |_, cx| language(cx).is_some())
            .await;
        let language = cx.update(language);
        self.select(cx, &editor, 0, 0)?;
        self.flushed(cx).await;

        // Each line is typed, then Enter pressed; "" presses Enter on the
        // line the last one left, which holds only its indentation.
        let mut after_enter = Vec::new();
        for line in ["def area(r):", "", "if r > 0:", "return r * r"] {
            if !line.is_empty() {
                self.type_text(cx, line).await?;
                // A completion menu the typing opened would take Enter.
                self.press(cx, '\u{1b}', false).await?;
            }
            self.press(cx, '\n', false).await?;
            self.flushed(cx).await;
            after_enter.push(cx.update(|cx| {
                let (text, caret) = editor.read(cx).text_and_caret(cx);
                format!("{}|{}", &text[..caret], &text[caret..])
            }));
        }
        steps.check(
            "in a Python file Enter after a line ending in a colon indents the new line one level (four spaces) deeper, and Enter on an indented line, a blank one included, keeps its indentation",
            language.as_deref() == Some("Python")
                && after_enter
                    == [
                        "def area(r):\n    |",
                        "def area(r):\n\n    |",
                        "def area(r):\n\n    if r > 0:\n        |",
                        "def area(r):\n\n    if r > 0:\n        return r * r\n        |",
                    ],
            json!({ "language": language, "after_enter": after_enter }),
        );
        self.close_panel(cx, &editor).await?;
        std::fs::remove_file(&path)?;
        Ok(())
    }
}

/// This file's registration as the e2e module `code_indent` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 113,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-editor/src/code_languages.rs",
        "gpui/crates/lattice-editor/languages/python/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.code_indent(cx, steps, &fixture.root)),
};
