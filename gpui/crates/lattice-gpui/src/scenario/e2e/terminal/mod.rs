//! The Terminal panel, end to end (`src/terminal/`): ⌃` opens it across the
//! foot of the workspace with the writer's login shell in the project
//! folder, focused; native keys type into the shell and Tab reaches it; a
//! second terminal brings the tab strip, a tab renames in place and ← →
//! move along the tabs; a shell that fails says how it ended; where the
//! keyboard goes as the panel hides, starts or exits (`terminal_focus.rs`);
//! Settings › Terminal redraws the open terminal and picks the shell
//! (`settings.rs`).
//!
//! What a rule alone settles is a unit test instead: the variables the shell
//! starts with (`lattice-core`'s `terminal::launch`), the design system's
//! colours for a program's (`lattice-ui`'s `editor_theme::terminal`), a
//! caret that never blinks unfocused (`terminal/screen.rs`), and what the
//! settings write and read back (`lattice-settings`).

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Focusable as _};
use serde_json::{Value, json};

mod settings;
mod shots;
mod tab_keys;

use super::{super::Run, Fixture, Steps};
use crate::terminal::{NewTerminal, SessionState, ToggleTerminalPanel};

/// Before the modules that follow the tab drag (`get_started` runs last),
/// as the smoke flow ran its Terminal steps there.
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 0,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/terminal/",
        "gpui/crates/lattice-gpui/src/scenario/e2e/terminal_focus.rs",
        "gpui/crates/lattice-ui/src/editor_theme/terminal.rs",
        "gpui/crates/lattice-settings/src/model/terminal.rs",
        "src-tauri/lattice-core/src/terminal/",
    ],
    run: |run, cx, steps, fixture: &Fixture| {
        Box::pin(run.terminal_module(cx, steps, &fixture.root))
    },
};

impl Run {
    /// The Terminal panel's checks alone, for work on the terminal: the
    /// e2e scenario runs them too.
    pub(in crate::scenario) async fn terminal(&self, cx: &mut AsyncApp) -> Result<Value> {
        let mut steps = Steps::new(self);
        let root = self.root(cx).await?;
        self.flushed(cx).await;
        self.terminal_panel(cx, &mut steps, &root).await?;
        self.terminal_settings(cx, &mut steps).await?;
        self.closed_terminal_stays_closed(cx, &mut steps, &root)
            .await?;
        steps.check_foreground(self);
        let passed = steps.0.iter().all(|step| step["passed"] == true);
        Ok(json!({ "scenario": "terminal", "passed": passed, "steps": steps.0 }))
    }

    async fn terminal_module(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        self.terminal_panel(cx, steps, root).await?;
        self.terminal_settings(cx, steps).await
    }

    pub(super) async fn terminal_panel(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let bound = self.with_window(cx, |_, window, cx| {
            let os = cx.platform_info().os;
            window
                .bindings_for_action(&ToggleTerminalPanel)
                .iter()
                .any(|binding| {
                    binding
                        .keystrokes()
                        .iter()
                        .map(|keystroke| keystroke.unparse(os))
                        .collect::<Vec<_>>()
                        == ["ctrl-`"]
                })
        })?;
        // Where the keyboard was, which the window's own dispatch of ⌃`
        // would have followed.
        let keyboard = self.with_window(cx, |shell, window, cx| {
            crate::scenario::shell_steps::keyboard_holder(shell, window, cx)
        })?;
        self.dispatch(cx, ToggleTerminalPanel)?;
        let running = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                let panel = shell.read(cx).terminal().read(cx);
                panel.sessions().len() == 1
                    && panel.sessions()[0].state == SessionState::Running
                    && panel.sessions()[0].screen.is_some()
            })
            .await;
        // The panel's layout, and every other panel's, lands a frame or
        // two after its session runs.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut placement = self.terminal_placement(cx)?;
        while !placement.0 && std::time::Instant::now() < deadline {
            self.flushed(cx).await;
            placement = self.terminal_placement(cx)?;
        }
        let (placed, bounds) = placement;
        let focused = self.with_window(cx, |shell, window, cx| {
            shell
                .read(cx)
                .terminal()
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        })?;
        let shell_name = cx.update(|cx| {
            self.shell
                .read(cx)
                .terminal()
                .read(cx)
                .sessions()
                .first()
                .map(|session| session.shell.clone())
        });
        let login = lattice_core::terminal::shell_launch().name();
        steps.check(
            "⌃` opens the Terminal across the foot of the workspace, running the login shell, focused",
            bound && running && placed && focused && shell_name.as_deref() == Some(login.as_str()),
            json!({ "bound": bound, "keyboard": keyboard, "running": running, "placed": placed, "bounds": bounds, "focused": focused, "shell": shell_name }),
        );

        // A HOME with no zsh startup files (a scratch HOME, a fresh runner)
        // starts zsh's new-user menu; its "0" writes a one-line .zshrc, as a
        // writer would answer it.
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            !terminal_text(shell, cx).trim().is_empty()
        })
        .await;
        if self.terminal_content(cx).contains("zsh-newuser-install") {
            self.type_text(cx, "0").await?;
            self.settled(cx, |cx| terminal_text(&self.shell, cx)).await;
        }

        self.neutral_prompt_for_shots(cx).await;

        // Native keys reach the shell, which runs in the project folder.
        self.type_text(cx, "pwd\n").await?;
        let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let in_root = self
            .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                let text = terminal_text(shell, cx);
                text.contains(&*root.to_string_lossy())
                    || text.contains(&*canonical.to_string_lossy())
            })
            .await;
        steps.check(
            "typing runs a command in the shell, in the project folder",
            in_root,
            json!({ "root": root, "tail": tail(&self.terminal_content(cx)) }),
        );

        self.terminal_tab_keys(cx, steps).await?;

        // The look review's shot of a program's colours; the colours' own
        // rule (ANSI red is the danger colour) is a unit test in
        // lattice-ui's editor_theme::terminal.
        if std::env::var_os("LATTICE_TERMINAL_SHOTS").is_some() {
            self.clear_terminal(cx);
            cx.update(|cx| {
                if let Some(terminal) = self.active_terminal(cx) {
                    terminal.update(cx, |terminal, _| terminal.input(ansi_sample().into_bytes()));
                }
            });
            self.settled(cx, |cx| terminal_text(&self.shell, cx)).await;
            self.terminal_shot(cx, "output").await?;
        }

        // A second terminal brings the tab strip; a tab renames in place.
        self.dispatch(cx, NewTerminal)?;
        let two = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                let panel = shell.read(cx).terminal().read(cx);
                panel.sessions().len() == 2
                    && panel.sessions()[1].state == SessionState::Running
                    && panel.active_key() == Some(panel.sessions()[1].key)
            })
            .await;
        let labels = self.terminal_labels(cx);
        // The rest of the panel's steps work on both tabs: without a second
        // one, say what the panel holds instead of indexing past it.
        let Some(second) = cx.update(|cx| {
            let panel = self.shell.read(cx).terminal().read(cx);
            panel.sessions().get(1).map(|session| session.key)
        }) else {
            let states = cx.update(|cx| {
                let panel = self.shell.read(cx).terminal().read(cx);
                panel
                    .sessions()
                    .iter()
                    .map(|session| format!("{:?}", session.state))
                    .collect::<Vec<_>>()
            });
            steps.check(
                "New terminal opens a second tab in front; a tab renames in place, and ← → move along the tabs",
                false,
                json!({ "labels": labels, "sessions": states }),
            );
            return Ok(());
        };
        // In a focused section (`input_lock.rs`): the rename field keeps the
        // name it holds when it loses focus, and a window resigning key takes
        // focus from it. Outside a section, where windows are not assumed key
        // (GitHub's runner), the input lock puts an app that became active
        // back in the background (`InputLock::observe`), which can close the
        // field on its old name before the new one is typed.
        let front = self.focused(cx, "terminal_tab_rename").await?;
        self.with_window(cx, |shell, window, cx| {
            shell
                .read(cx)
                .terminal()
                .clone()
                .update(cx, |panel, cx| panel.start_rename(second, window, cx))
        })?;
        self.flushed(cx).await;
        let field_open = cx.update(|cx| {
            self.shell
                .read(cx)
                .terminal()
                .read(cx)
                .rename_input()
                .is_some()
        });
        self.type_text(cx, "latex build\n").await?;
        self.flushed(cx).await;
        let renamed = self.terminal_labels(cx);
        drop(front);
        // The tab in front takes the keyboard; ← and → move along the strip.
        let keys = self.with_window(cx, |shell, window, cx| {
            let panel = shell.read(cx).terminal().clone();
            let Some(focus) = panel.read(cx).active_tab_focus() else {
                return (None, None);
            };
            focus.focus(window, cx);
            let key = |name: &'static str| gpui::Keystroke::parse(name).expect("a key");
            window.dispatch_keystroke(key("left"), cx);
            let left = panel.read(cx).active_key();
            window.dispatch_keystroke(key("right"), cx);
            (left, panel.read(cx).active_key())
        })?;
        let keyboard = keys
            == (cx.update(|cx| {
                let panel = self.shell.read(cx).terminal().read(cx);
                (Some(panel.sessions()[0].key), Some(panel.sessions()[1].key))
            }));
        if std::env::var_os("LATTICE_TERMINAL_SHOTS").is_some() {
            self.neutral_prompt_for_shots(cx).await;
            self.focus_active_terminal(cx)?;
            self.type_text(cx, "ls\n").await?;
            self.press(cx, 'f', true).await?;
            self.type_text(cx, "tex").await?;
            self.flushed(cx).await;
            self.terminal_shot(cx, "tabs-find").await?;
            self.press(cx, '\u{1b}', false).await?;
            self.narrow_chinese_shot(cx).await?;
        }
        steps.check(
            "New terminal opens a second tab in front; a tab renames in place, and ← → move along the tabs",
            two && labels == ["Terminal 1", "Terminal 2"]
                && renamed == ["Terminal 1", "latex build"]
                && keyboard,
            json!({ "labels": labels, "field_open": field_open, "renamed": renamed, "arrows": keys }),
        );

        // The steps below work on the first tab alone.
        self.with_window(cx, |shell, window, cx| {
            shell
                .read(cx)
                .terminal()
                .clone()
                .update(cx, |panel, cx| panel.close(second, window, cx))
        })?;
        self.flushed(cx).await;

        // A shell that fails keeps its tab and says how it ended; closed by
        // hand, the panel waits with New terminal.
        self.focus_active_terminal(cx)?;
        self.type_text(cx, "exit 3\n").await?;
        let ended = self
            .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                shell
                    .read(cx)
                    .terminal()
                    .read(cx)
                    .sessions()
                    .first()
                    .is_some_and(|session| session.state == SessionState::Exited(Some(3)))
            })
            .await;
        self.terminal_shot(cx, "exited").await?;
        self.with_window(cx, |shell, window, cx| {
            shell.read(cx).terminal().clone().update(cx, |panel, cx| {
                if let Some(key) = panel.active_key() {
                    panel.close(key, window, cx);
                }
            })
        })?;
        self.flushed(cx).await;
        self.terminal_shot(cx, "empty").await?;
        let waiting = self.view_shown(cx, "terminal")
            && cx.update(|cx| {
                self.shell
                    .read(cx)
                    .terminal()
                    .read(cx)
                    .sessions()
                    .is_empty()
            });
        steps.check(
            "a shell exiting with an error keeps its tab, saying so; its last tab closed, the panel waits",
            ended && waiting,
            json!({ "ended": ended, "waiting": waiting }),
        );

        // A terminal for the keyboard steps: the panel waits with none.
        self.dispatch(cx, NewTerminal)?;
        self.wait_for(cx, Duration::from_secs(15), |shell, cx| {
            shell
                .read(cx)
                .terminal()
                .read(cx)
                .sessions()
                .first()
                .is_some_and(|session| session.state == SessionState::Running)
        })
        .await;

        self.terminal_keyboard(cx, steps, root).await?;

        // The panel closed, so Settings' steps start their own terminal.
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.close_with_terminal(vec!["terminal".into()], cx)
            })
        })?;
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            !shell.read(cx).view_on_screen("terminal", cx)
        })
        .await;
        // `view_on_screen` flips as soon as the close is recorded, but the
        // layout engine's own placement bookkeeping (what `show_view` and
        // `toggle_view` read to decide how to bring a panel back) settles a
        // moment later: Settings' steps re-opening the panel right after
        // this, before that lands, found it in neither place.
        self.real_time(
            cx,
            Duration::from_millis(200),
            "the layout engine finishes recording the panel as closed",
        )
        .await;
        Ok(())
    }

    /// After the panel has closed, switching the window to another project
    /// and back starts no shell: a closed Terminal is not in the layout, so
    /// nothing may run behind it. Only the standalone scenario runs this,
    /// since the e2e scenario's later steps need the window on its project.
    async fn closed_terminal_stays_closed(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &std::path::Path,
    ) -> Result<()> {
        let elsewhere = root.with_file_name("closed-terminal-elsewhere");
        std::fs::create_dir_all(&elsewhere)?;
        std::fs::write(elsewhere.join("main.tex"), "\\documentclass{article}\n")?;
        let mut sessions = Vec::new();
        for target in [elsewhere.clone(), root.to_path_buf()] {
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.open_project(target.clone(), window, cx)
                })
            })?;
            self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell.read(cx).root(cx).as_deref() == Some(&*target)
            })
            .await;
            self.real_time(cx, Duration::from_millis(1500), "terminal must stay closed")
                .await;
            sessions.push(cx.update(|cx| {
                let shell = self.shell.read(cx);
                (
                    shell.root(cx).as_deref() == Some(&*target),
                    shell.terminal().read(cx).sessions().len(),
                    shell.view_on_screen("terminal", cx),
                )
            }));
        }
        let passed = sessions
            .iter()
            .all(|(arrived, count, shown)| *arrived && *count == 0 && !shown);
        steps.check(
            "a closed Terminal starts no shell when the window switches project and back",
            passed,
            json!({ "after_each_switch": sessions }),
        );
        Ok(())
    }

    fn clear_terminal(&self, cx: &mut AsyncApp) {
        cx.update(|cx| {
            if let Some(terminal) = self.active_terminal(cx) {
                terminal.update(cx, |terminal, _| terminal.clear());
            }
        });
    }

    /// The Terminal's actions are the shell's (`shell/actions.rs`), so they
    /// go to the shell's node (`dispatch_to_shell`). This module is the first
    /// of its stage, right after the stage's start is restored
    /// (`reset.rs`), where the keyboard can be in a view the window has not
    /// drawn yet; the window's own dispatch then reaches only its root, and
    /// on GitHub's macOS runner ⌃` opened nothing. Where the keyboard's path
    /// takes ⌃` is `terminal_focus.rs`'s to check.
    fn dispatch(&self, cx: &mut AsyncApp, action: impl gpui::Action) -> Result<()> {
        self.dispatch_to_shell(cx, &action)
    }

    fn view_shown(&self, cx: &mut AsyncApp, view: &str) -> bool {
        cx.update(|cx| self.shell.read(cx).view_on_screen(view, cx))
    }

    pub(super) fn active_terminal(
        &self,
        cx: &gpui::App,
    ) -> Option<gpui::Entity<terminal::Terminal>> {
        let panel = self.shell.read(cx).terminal().read(cx);
        let key = panel.active_key()?;
        let session = panel.sessions().iter().find(|session| session.key == key)?;
        Some(session.screen.as_ref()?.read(cx).terminal().clone())
    }

    fn terminal_content(&self, cx: &mut AsyncApp) -> String {
        cx.update(|cx| terminal_text(&self.shell, cx))
    }

    fn terminal_labels(&self, cx: &mut AsyncApp) -> Vec<String> {
        cx.update(|cx| {
            self.shell
                .read(cx)
                .terminal()
                .read(cx)
                .sessions()
                .iter()
                .map(|session| session.label())
                .collect()
        })
    }

    fn focus_active_terminal(&self, cx: &mut AsyncApp) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            if let Some(focus) = shell.read(cx).terminal().read(cx).active_screen_focus(cx) {
                focus.focus(window, cx);
            }
        })
    }

    /// The panel spans the whole workspace's width, under every other panel.
    fn terminal_placement(&self, cx: &mut AsyncApp) -> Result<(bool, serde_json::Value)> {
        Ok(cx.update(|cx| {
            let shell = self.shell.read(cx);
            let workspace = shell.workspace().read(cx);
            let doc = shell.document(cx);
            let Some(own) = shell.panel_holding("terminal", cx) else {
                return (false, json!(null));
            };
            let Some(bounds) = workspace.panel_bounds(&own) else {
                return (false, json!(null));
            };
            let others: Vec<_> = crate::shell::trellis_layout::panels_of(&doc, false)
                .into_iter()
                .filter(|panel| panel.id != own)
                .filter_map(|panel| workspace.panel_bounds(&panel.id))
                .collect();
            let left = others
                .iter()
                .map(|b| f32::from(b.left()))
                .fold(f32::MAX, f32::min);
            let right = others
                .iter()
                .map(|b| f32::from(b.right()))
                .fold(f32::MIN, f32::max);
            let above = others
                .iter()
                .all(|b| f32::from(b.bottom()) <= f32::from(bounds.top()) + 1.);
            let placed = !others.is_empty()
                && above
                && f32::from(bounds.left()) <= left + 1.
                && f32::from(bounds.right()) >= right - 1.;
            (
                placed,
                json!({
                    "x": f32::from(bounds.left()), "y": f32::from(bounds.top()),
                    "w": f32::from(bounds.size.width), "h": f32::from(bounds.size.height),
                }),
            )
        }))
    }
}

fn terminal_text(shell: &gpui::Entity<crate::shell::Shell>, cx: &gpui::App) -> String {
    let panel = shell.read(cx).terminal().read(cx);
    panel
        .sessions()
        .iter()
        .filter(|session| Some(session.key) == panel.active_key())
        .filter_map(|session| session.screen.as_ref())
        .map(|screen| screen.read(cx).terminal().read(cx).get_content())
        .collect()
}

/// A command that prints a line in ANSI red (the check's) and the sixteen
/// colours, normal then bright, each on its own and as a background.
fn ansi_sample() -> String {
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let mut line = String::from("printf '\\033[31mlatticered\\033[0m\\n");
    for (bright, base) in [(false, 30), (true, 90)] {
        for (index, name) in names.iter().enumerate() {
            let name = if bright {
                format!("b{name}")
            } else {
                name.to_string()
            };
            line.push_str(&format!("\\033[{}m{name}\\033[0m ", base + index));
        }
        line.push_str("\\n");
    }
    line.push_str("\\033[1mbold\\033[0m \\033[2mfaint\\033[0m \\033[3mitalic\\033[0m \\033[4munderline\\033[0m \\033[7minverse\\033[0m\\n'\n");
    line
}

/// The last lines of `text`, for a failed step's detail.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(6)..].join("\n")
}
