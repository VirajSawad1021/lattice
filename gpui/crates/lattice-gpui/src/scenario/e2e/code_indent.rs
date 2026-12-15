//! The e2e check of Enter in a code file (`lattice_editor::code_languages`
//! and the indents queries and patterns under `lattice-editor/languages/`),
//! typed with native keys into scratch files as a writer types. In Python,
//! Enter after a line ending in a colon indents the new line one level
//! deeper, Enter on an indented line, a blank one included, keeps its
//! indentation, `else:` moves back to its `if` once its colon is typed, and
//! Enter inside an open bracket indents one level, as Zed's own Python does.
//! In each other code language Enter after a block opener (`{`, `key:`,
//! `then`, `function`, a Makefile target) indents the next line one level, in
//! that language's width: two spaces in JavaScript, TypeScript, TSX, JSON,
//! YAML and R, a tab in Go and a Makefile, four spaces elsewhere. It stands
//! for a writer's report that Enter after `def f():` left the caret at column
//! 0, so every block was indented by hand. Each scratch file's tab is closed
//! and the file removed after.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::scenario::Run;

/// A scratch file, the language it opens in, the block opener typed into it
/// and the text around the caret (`|`) after Enter. Behind a `{` the closing
/// brace is the one autoclose typed, which Enter puts on a line of its own.
const BLOCK_OPENERS: [(&str, &str, &str, &str); 15] = [
    (
        "indent.js",
        "JavaScript",
        "function f() {",
        "function f() {\n  |\n}",
    ),
    (
        "indent.ts",
        "TypeScript",
        "function f() {",
        "function f() {\n  |\n}",
    ),
    (
        "indent.tsx",
        "TSX",
        "function f() {",
        "function f() {\n  |\n}",
    ),
    ("indent.json", "JSON", "{", "{\n  |\n}"),
    ("indent.yaml", "YAML", "a:", "a:\n  |"),
    (
        "indent.sh",
        "Shell Script",
        "if true; then",
        "if true; then\n    |",
    ),
    ("indent.c", "C", "int main() {", "int main() {\n    |\n}"),
    (
        "indent.cpp",
        "C++",
        "int main() {",
        "int main() {\n    |\n}",
    ),
    ("indent.rs", "Rust", "fn main() {", "fn main() {\n    |\n}"),
    ("indent.go", "Go", "func main() {", "func main() {\n\t|\n}"),
    ("indent.java", "Java", "class A {", "class A {\n    |\n}"),
    (
        "indent.R",
        "R",
        "f <- function(x) {",
        "f <- function(x) {\n  |\n}",
    ),
    ("indent.lua", "Lua", "function f()", "function f()\n    |"),
    ("Makefile", "Makefile", "all: main.o", "all: main.o\n\t|"),
    ("indent.css", "CSS", "a {", "a {\n    |\n}"),
];

impl Run {
    pub(super) async fn code_indent(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // "" presses Enter on the line the last one left, which holds only
        // its indentation.
        let (language, after_enter) = self
            .enter_after_each(
                cx,
                &root.join("indent.py"),
                &[
                    "def area(r):",
                    "",
                    "if r > 0:",
                    "return r * r",
                    "else:",
                    "total = max(",
                ],
            )
            .await?;
        steps.check(
            "in a Python file Enter after a line ending in a colon indents the new line one level (four spaces) deeper, Enter on an indented line, a blank one included, keeps its indentation, `else:` moves back to its `if` as its colon is typed, and Enter inside an open bracket indents one level",
            language.as_deref() == Some("Python")
                && after_enter
                    == [
                        "def area(r):\n    |",
                        "def area(r):\n\n    |",
                        "def area(r):\n\n    if r > 0:\n        |",
                        "def area(r):\n\n    if r > 0:\n        return r * r\n        |",
                        "def area(r):\n\n    if r > 0:\n        return r * r\n    else:\n        |",
                        "def area(r):\n\n    if r > 0:\n        return r * r\n    else:\n        total = max(\n            |\n        )",
                    ],
            json!({ "language": language, "after_enter": after_enter }),
        );

        for (file, name, opener, expected) in BLOCK_OPENERS {
            let (language, after_enter) = self
                .enter_after_each(cx, &root.join(file), &[opener])
                .await?;
            steps.check(
                &format!(
                    "in {file} ({name}) Enter after `{opener}` indents the new line one level, in {name}'s indent width"
                ),
                language.as_deref() == Some(name) && after_enter == [expected],
                json!({ "language": language, "after_enter": after_enter }),
            );
        }
        Ok(())
    }

    /// Open `path` as an empty file and, for each of `lines`, type it and
    /// press Enter. Gives the language the file opened in and the text
    /// around the caret (`|`) after each Enter; closes the tab and removes
    /// the file after.
    async fn enter_after_each(
        &self,
        cx: &mut AsyncApp,
        path: &Path,
        lines: &[&str],
    ) -> Result<(Option<String>, Vec<String>)> {
        std::fs::write(path, "")?;
        let editor = self.open(cx, path, None)?;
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

        let mut after_enter = Vec::new();
        for line in lines {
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
        self.close_panel(cx, &editor).await?;
        std::fs::remove_file(path)?;
        Ok((language, after_enter))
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
        "gpui/crates/lattice-editor/src/languages.rs",
        "gpui/crates/lattice-editor/languages/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.code_indent(cx, steps, &fixture.root)),
};
