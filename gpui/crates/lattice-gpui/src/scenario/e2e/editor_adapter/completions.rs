//! Completion checks (a citation key, a command) in the editor adapter.

use super::*;

impl Run {
    pub(super) async fn completions(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
    ) -> Result<()> {
        let editor = cx.update(|cx| panel.read(cx).editor().clone());
        let end = cx
            .update(|cx| {
                let text = editor.read(cx).text(cx);
                text.find("\\ref{sec:method}.")
                    .map(|at| at + "\\ref{sec:method}.".len())
            })
            .context("main.tex has its reference")?;
        // Into a citation's braces (the bracket pairing closes them), then
        // the first letters of the key with native keys.
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                    selections.select_ranges([
                        editor::MultiBufferOffset(end)..editor::MultiBufferOffset(end)
                    ])
                });
                editor.handle_input(" \\cite", window, cx);
                editor.handle_input("{", window, cx);
            })
        })?;
        self.type_text(cx, "kn").await?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        let labels = |cx: &mut AsyncApp| -> Vec<String> {
            cx.update(|cx| {
                if !editor.read(cx).has_visible_completions_menu() {
                    return Vec::new();
                }
                lattice
                    .read(cx)
                    .offered_completions()
                    .into_iter()
                    .map(|label| label.to_string())
                    .collect()
            })
        };
        let wait_editor = editor.clone();
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| {
            wait_editor.read(cx).has_visible_completions_menu()
        })
        .await;
        let citation_menu = labels(cx);
        self.adapter_shot(cx, "citation-completion").await;
        self.press(cx, '\n', false).await?;
        self.pause(cx, Duration::from_millis(200)).await;
        let text = self.editor_text(cx, panel);
        steps.check(
            "typing in a \\cite slot lists the project's entries by title; Enter inserts the key",
            citation_menu.iter().any(|label| label == "The TeXbook")
                && text.contains("\\cite{knuth1984}")
                && !text.contains("\\cite{knuth1984}}"),
            json!({ "menu": citation_menu }),
        );

        // A command: `\textb` lists \textbf first; Enter puts the caret in
        // its braces, where typing goes.
        let end = cx
            .update(|cx| {
                let text = editor.read(cx).text(cx);
                text.find("\\cite{knuth1984}.")
                    .or_else(|| text.rfind("\\cite{knuth1984}"))
                    .map(|at| at + "\\cite{knuth1984}".len())
            })
            .context("the citation went in")?;
        let end = end + usize::from(self.editor_text(cx, panel)[end..].starts_with('}'));
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                    selections.select_ranges([
                        editor::MultiBufferOffset(end)..editor::MultiBufferOffset(end)
                    ])
                });
            })
        })?;
        self.type_text(cx, " \\textb").await?;
        let wait_editor = editor.clone();
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| {
            wait_editor.read(cx).has_visible_completions_menu()
        })
        .await;
        let command_menu = labels(cx);
        self.adapter_shot(cx, "command-completion").await;
        self.press(cx, '\n', false).await?;
        self.pause(cx, Duration::from_millis(200)).await;
        self.type_text(cx, "x").await?;
        let text = self.editor_text(cx, panel);
        steps.check(
            "typing a command lists the vocabulary (\\textbf first for \\textb); Enter puts the caret in its braces",
            command_menu.first().map(String::as_str) == Some("\\textbf") && text.contains("\\textbf{x}"),
            json!({ "menu": command_menu.iter().take(5).collect::<Vec<_>>(), "line": text.lines().nth(7) }),
        );

        // A package in the middle of a list: in `\usepackage{|,amsmath}`,
        // `x` lists the prefix match xcolor before the infix graphicx, and
        // Enter inserts the bare name, leaving the list's comma and brace
        // as they were (the Tauri app's options insert only their label).
        let start = cx
            .update(|cx| {
                let text = editor.read(cx).text(cx);
                text.find("\\usepackage{amsmath}")
                    .map(|at| at + "\\usepackage{".len())
            })
            .context("main.tex loads amsmath")?;
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                    selections.select_ranges([
                        editor::MultiBufferOffset(start)..editor::MultiBufferOffset(start)
                    ])
                });
                editor.handle_input(",", window, cx);
                editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                    selections.select_ranges([
                        editor::MultiBufferOffset(start)..editor::MultiBufferOffset(start)
                    ])
                });
            })
        })?;
        self.type_text(cx, "x").await?;
        let wait_editor = editor.clone();
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| {
            wait_editor.read(cx).has_visible_completions_menu()
        })
        .await;
        let package_menu = labels(cx);
        self.adapter_shot(cx, "package-completion").await;
        self.press(cx, '\n', false).await?;
        self.pause(cx, Duration::from_millis(200)).await;
        let text = self.editor_text(cx, panel);
        steps.check(
            "typing a package mid-list ranks prefix matches first (xcolor before graphicx); Enter inserts the bare name",
            package_menu.first().map(String::as_str) == Some("xcolor")
                && package_menu.iter().any(|label| label == "graphicx")
                && text.contains("\\usepackage{xcolor,amsmath}\n"),
            json!({ "menu": package_menu.iter().take(5).collect::<Vec<_>>(), "line": text.lines().nth(1) }),
        );
        Ok(())
    }
}
