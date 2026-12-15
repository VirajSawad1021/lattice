#![cfg(target_os = "macos")]
//! The e2e check of Python code help in a scratch `.py` file: the language
//! server (`ty`) answers a completion list, a hover card, a signature card
//! and a diagnostic squiggle, each read from the editor as a writer sees it,
//! in a project with a `.venv`, with go to definition both into the project
//! and out of it (the standard library's own file, read-only) and an
//! environment switch from the status bar, and a module written outside the
//! editor (an agent, `uv add`) keeps the server's answers current. It stands
//! for a writer's report that a Python file showed no function signatures or
//! hints, unlike Zed. Without a launchable server (no managed uv and no
//! `LATTICE_TY_BIN`) it records a skipped check, as the TexLab checks do.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};
use editor::ToPoint as _;
use gpui::AsyncApp;
use lattice_core::python_env::EnvKind;
use serde_json::json;

use super::Steps;
use crate::scenario::Run;

const SOURCE: &str = "from extra import shown\ndef area(radius, scale=1.0):\n    \"\"\"The area of a circle.\"\"\"\n    return radius * radius * scale\n\n\nvalues = [1]\nmissing_name\nvalues.appe";

impl Run {
    pub(super) async fn python_help(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let launchable = lattice_core::commands::python_server_launch(
            &lattice_core::python_env::login_shell_python_environment(),
        )
        .is_ok();
        if !launchable {
            steps.check(
                "Python code help (skipped: the Python language server cannot be launched here)",
                true,
                json!({ "skipped": true }),
            );
            return Ok(());
        }
        // A project with a `.venv`: discovery (`lattice_core::python_env`)
        // picks it over the login shell's `python3` with no user choice, as
        // the Run button's own default does. A real environment, not a
        // stub, so ty can load it: `--without-pip` keeps it quick.
        let venv = root.join(".venv");
        std::process::Command::new("python3")
            .args(["-m", "venv", "--without-pip"])
            .arg(&venv)
            .status()
            .context("python3 -m venv")?;

        let path = root.join("python_help.py");
        std::fs::write(&path, SOURCE)?;
        let panel = self.open(cx, &path, None)?;
        let lattice = cx.update(|cx| panel.read(cx).lattice_editor().clone());
        let python_project = cx.update(|cx| panel.read(cx).project().read(cx).python().clone());
        // An earlier module in this stage may have opened a file in the
        // same fixture project before the `.venv` above existed, so its
        // discovery is stale; look again, as the menu's "Look for
        // environments again" does.
        python_project.update(cx, |python, cx| python.look(cx));

        let wait_python = python_project.clone();
        let venv_current = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                wait_python
                    .read(cx)
                    .current()
                    .is_some_and(|env| env.kind == EnvKind::Venv && env.name == ".venv")
            })
            .await;
        steps.check(
            "a project with a `.venv` picks it as the default environment",
            venv_current,
            json!({}),
        );

        // The first answers include the server's own start, which downloads
        // nothing once the tool is cached but can take a while.
        let wait_lattice = lattice.clone();
        let marked = self
            .wait_for(cx, Duration::from_secs(60), move |_, cx| {
                !wait_lattice
                    .read(cx)
                    .mark_ranges(lattice_editor::lsp::document::LAYER, cx)
                    .is_empty()
            })
            .await;
        let text = self.editor_text(cx, &panel);
        let squiggled: Vec<String> = cx.update(|cx| {
            lattice
                .read(cx)
                .mark_ranges(lattice_editor::lsp::document::LAYER, cx)
                .into_iter()
                .map(|range| text[range].to_string())
                .collect()
        });
        steps.check(
            "an undefined name in a Python file gets a squiggle from the language server",
            marked && squiggled.iter().any(|word| word.contains("missing_name")),
            json!({ "squiggled": squiggled }),
        );
        let module_squiggled = squiggled.iter().any(|word| word.contains("extra"));
        steps.check(
            "importing a module that does not exist yet gets a squiggle too",
            module_squiggled,
            json!({ "squiggled": squiggled }),
        );

        // Watched files (the captain's choice on F12 of the review): a
        // module an agent or `uv add` writes outside the editor is told to
        // the server without reopening the project, clearing the squiggle on
        // the import it answered above.
        std::fs::write(root.join("extra.py"), "shown = 1\n")?;
        let wait_lattice = lattice.clone();
        let still_open = text.clone();
        let cleared = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                !wait_lattice
                    .read(cx)
                    .mark_ranges(lattice_editor::lsp::document::LAYER, cx)
                    .into_iter()
                    .any(|range| still_open[range].contains("extra"))
            })
            .await;
        steps.check(
            "a module written outside the editor clears the import's squiggle",
            module_squiggled && cleared,
            json!({}),
        );

        // The environment switch the status bar's menu offers: once the
        // login shell's own `python3` is found too, choosing it is the same
        // call `PopupMenuItem::on_click` makes.
        let wait_python = python_project.clone();
        self.wait_for(cx, Duration::from_secs(20), move |_, cx| {
            wait_python
                .read(cx)
                .environments()
                .iter()
                .any(|env| env.kind == EnvKind::System)
        })
        .await;
        let system_python: Option<PathBuf> = cx.update(|cx| {
            python_project
                .read(cx)
                .environments()
                .iter()
                .find(|env| env.kind == EnvKind::System)
                .map(|env| env.python.clone())
        });
        if let Some(system_python) = system_python.clone() {
            python_project.update(cx, |python, cx| python.choose(system_python, cx));
        }
        let wait_python = python_project.clone();
        let switched = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                wait_python
                    .read(cx)
                    .current()
                    .is_some_and(|env| Some(&env.python) == system_python.as_ref())
            })
            .await;
        steps.check(
            "choosing another environment, as the status bar's menu does, switches the project to it",
            switched,
            json!({}),
        );
        // The switch restarts the server (`LspHost::set_python`); a request
        // asked before it is ready again gets no answer and nothing asks it
        // a second time, so every check below waits for it first.
        let wait_ready = python_project.clone();
        self.wait_for(cx, Duration::from_secs(20), move |_, cx| {
            wait_ready.read(cx).host().read(cx).is_ready()
        })
        .await;
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| panel.toggle_python_menu(window, cx));
            }
        })?;
        let menu_opened = cx.update(|cx| panel.read(cx).python_menu_open().is_some());
        steps.check(
            "the status bar opens the environment menu as a popup",
            menu_opened,
            json!({}),
        );
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| panel.toggle_python_menu(window, cx));
            }
        })?;

        // Completion: the caret ends the text after `values.appe`.
        let end = text.len();
        self.select(cx, &panel, end, end)?;
        self.flushed(cx).await;
        let wait_lattice = lattice.clone();
        self.type_text(cx, "n").await?;
        let offered = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                wait_lattice
                    .read(cx)
                    .offered_completions()
                    .iter()
                    .any(|label| label.as_ref() == "append")
            })
            .await;
        steps.check(
            "typing after `values.` offers the list's methods from the language server",
            offered,
            json!({ "caret_after": end }),
        );
        // Finish the word so the call opened below is a real one.
        self.type_text(cx, "d").await?;
        self.press(cx, '\u{1b}', false).await?;

        // Hover: over the function's name in its call-free definition line.
        let (_, rect) = self
            .text_point(cx, &panel, &lattice, "area", 1)
            .await
            .context("the function name is on screen")?;
        self.hover_at(cx, rect.center()).await?;
        let hovered = self
            .wait_for(cx, Duration::from_secs(20), {
                let lattice = lattice.clone();
                move |_, cx| {
                    lattice
                        .read(cx)
                        .shown_hover(cx)
                        .iter()
                        .any(|(id, _)| *id == "lsp-hover")
                }
            })
            .await;
        steps.check(
            "hovering a function name shows a card with its signature and docstring",
            hovered,
            json!({}),
        );

        // Signature help: the caret ends `values.append`, and opening its call
        // shows the card for the method's parameters.
        self.type_text(cx, "(").await?;
        let signed = self
            .wait_for(cx, Duration::from_secs(20), {
                let lattice = lattice.clone();
                move |_, cx| lattice.read(cx).shown_caret_card(cx).is_some()
            })
            .await;
        steps.check(
            "opening a call shows a card with the called function's parameters",
            signed,
            json!({}),
        );
        self.press(cx, '\u{1b}', false).await?;

        // Go to definition on a call of the function written above it.
        self.type_text(cx, ")\narea").await?;
        let offset = self.editor_text(cx, &panel).len();
        panel.update(cx, |panel, cx| {
            panel.go_to_definition(offset, cx);
        });
        let went = self
            .wait_for(cx, Duration::from_secs(20), {
                let panel = panel.clone();
                move |_, cx| {
                    let editor = panel.read(cx).editor().read(cx);
                    let snapshot = editor.buffer().read(cx).snapshot(cx);
                    editor
                        .selections
                        .newest_anchor()
                        .head()
                        .to_point(&snapshot)
                        .row
                        == 1
                }
            })
            .await;
        steps.check(
            "go to definition on a call moves the caret to the function's `def` line",
            went,
            json!({}),
        );

        // Go to definition on a name outside the project (the standard
        // library's own stub) opens it read-only, in a tab named for where
        // it is from, rather than letting it be edited.
        let original_relative = cx.update(|cx| panel.read(cx).relative().to_string());
        let whole = self.editor_text(cx, &panel);
        let end = whole.len();
        let line = "\nimport os\n";
        // A plain edit, not native keys: a typed Enter at the end of this bare
        // `area` inserted nothing here (the same Enter at the start of the
        // file did), as when a completion menu for `area` is showing and
        // Enter confirms it over itself. This step is about go to
        // definition, not typing, so it writes the line directly
        // (`editor_panel/insert.rs`).
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.replace_range(end, end, line, end + line.len(), window, cx)
                });
            }
        })?;
        self.flushed(cx).await;
        let text = self.editor_text(cx, &panel);
        let offset = text
            .rfind("import os")
            .context("the import line is in the file")?
            + "import ".len();
        panel.update(cx, |panel, cx| {
            panel.go_to_definition(offset, cx);
        });
        let wait_shell = self.shell.clone();
        let left = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                wait_shell
                    .read(cx)
                    .active_editor_path(cx)
                    .is_some_and(|open| open != original_relative)
            })
            .await;
        let opened_read_only = cx.update(|cx| {
            self.shell
                .read(cx)
                .active_editor()
                .is_some_and(|external| external.read(cx).origin().is_some())
        });
        steps.check(
            "go to definition on a standard-library name opens it in a read-only tab outside the project",
            left && opened_read_only,
            json!({}),
        );
        if let Some(external) = cx.update(|cx| self.shell.read(cx).active_editor())
            && external != panel
        {
            self.close_panel(cx, &external).await?;
        }

        self.close_panel(cx, &panel).await?;
        std::fs::remove_file(&path)?;
        std::fs::remove_file(root.join("extra.py")).ok();
        std::fs::remove_dir_all(&venv).ok();
        self.ruff_help(cx, steps, root).await
    }

    /// Ruff in a file of its own: its findings drawn with ty's, the switch
    /// that turns them off, and Format document on Python.
    async fn ruff_help(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let launchable = lattice_core::commands::ruff_server_launch(
            &lattice_core::python_env::login_shell_python_environment(),
        )
        .is_ok();
        if !launchable {
            steps.check(
                "Ruff hints (skipped: Ruff cannot be launched here)",
                true,
                json!({ "skipped": true }),
            );
            return Ok(());
        }
        let path = root.join("ruff_help.py");
        std::fs::write(&path, RUFF_SOURCE)?;
        let panel = self.open(cx, &path, None)?;
        let document = cx
            .update(|cx| panel.read(cx).python_document().cloned())
            .context("Python code help is attached to the file")?;
        let origins = {
            let document = document.clone();
            move |cx: &gpui::App| -> Vec<String> {
                document
                    .read(cx)
                    .placed(cx)
                    .into_iter()
                    .map(|placed| placed.origin)
                    .collect()
            }
        };

        let waiting = origins.clone();
        let both = self
            .wait_for(cx, Duration::from_secs(60), move |_, cx| {
                let found = waiting(cx);
                found.iter().any(|origin| origin == "Ruff \u{b7} F401")
                    && found.iter().any(|origin| origin.starts_with("ty "))
            })
            .await;
        let found = cx.update(|cx| origins(cx));
        steps.check(
            "an unused import is marked by Ruff with its rule number, in the same layer as ty's marks",
            both,
            json!({ "origins": found }),
        );

        // Ruff's own marks go with its switch, ty's stay.
        cx.update(|cx| crate::settings::update_appearance(cx, |a| a.ruff_hints = false));
        let waiting = origins.clone();
        let off = self
            .wait_for(cx, Duration::from_secs(20), move |_, cx| {
                let found = waiting(cx);
                !found.iter().any(|origin| origin.starts_with("Ruff"))
                    && found.iter().any(|origin| origin.starts_with("ty "))
            })
            .await;
        steps.check(
            "turning Ruff hints off removes Ruff's marks and keeps ty's",
            off,
            json!({}),
        );
        cx.update(|cx| crate::settings::update_appearance(cx, |a| a.ruff_hints = true));
        let waiting = origins.clone();
        let on = self
            .wait_for(cx, Duration::from_secs(60), move |_, cx| {
                waiting(cx)
                    .iter()
                    .any(|origin| origin == "Ruff \u{b7} F401")
            })
            .await;
        steps.check("turning Ruff hints on brings its marks back", on, json!({}));

        // Format document: Ruff's edits, applied as one change.
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, _, cx| panel.update(cx, |panel, cx| panel.format_document(cx))
        })?;
        let wait_panel = panel.clone();
        let formatted = self
            .wait_for(cx, Duration::from_secs(30), move |_, cx| {
                wait_panel.read(cx).editor().read(cx).text(cx) == RUFF_FORMATTED
            })
            .await;
        steps.check(
            "Format document on a Python file applies Ruff's formatting",
            formatted,
            json!({ "text": self.editor_text(cx, &panel) }),
        );

        self.close_panel(cx, &panel).await?;
        std::fs::remove_file(&path)?;
        Ok(())
    }
}

/// What Ruff finds in it: `os` unused, `missing_name` undefined (ty says so
/// too), and the spacing and quotes it formats.
const RUFF_SOURCE: &str = "import os\nx=1\ndef f( a ):\n  return a\n\n\nmissing_name\n";
/// [`RUFF_SOURCE`] as Ruff formats it.
const RUFF_FORMATTED: &str = "import os\n\nx = 1\n\n\ndef f(a):\n    return a\n\n\nmissing_name\n";

/// This file's registration as the e2e module `python_help` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 114,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-editor/src/lsp/",
        "gpui/crates/lattice-gpui/src/python_help.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/python.rs",
        "gpui/crates/lattice-gpui/src/editor_status/python.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/format_document.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.python_help(cx, steps, &fixture.root)),
};
