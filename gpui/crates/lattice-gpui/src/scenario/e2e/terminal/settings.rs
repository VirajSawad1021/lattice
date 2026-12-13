//! Settings › Terminal, end to end: each choice redraws the open terminal
//! (colours, face, size, line height, ligatures, cursor) and a shell chosen
//! there starts new terminals. With `LATTICE_TERMINAL_SHOTS=DIR` it saves the
//! window under a built-in scheme in each appearance.

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{SettingsTab, TerminalCursor, TerminalMode, TerminalScheme};
use serde_json::json;

use super::{super::super::Run, super::Steps};
use crate::terminal::{NewTerminal, ToggleTerminalPanel};

impl Run {
    /// In one foreground section: the new terminal's focus and Settings
    /// opening both activate the app.
    pub(in crate::scenario::e2e) async fn terminal_settings(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let front = self.foreground(cx, "terminal_settings").await?;
        let result = self.terminal_settings_steps(cx, steps).await;
        drop(front);
        result
    }

    async fn terminal_settings_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        if cx.update(|cx| self.active_terminal(cx)).is_none() {
            // `ToggleTerminalPanel` only docks the panel; a session for it
            // to show starts later, on the next render pass. `NewTerminal`
            // starts one in its own handler, so the wait below finds it.
            self.dispatch(cx, NewTerminal)?;
        }
        // The first terminal's own shell must be `Running`, not just
        // present, before a second `NewTerminal` dispatch below: while it is
        // still `Starting`, that dispatch lands with no session pushed.
        let open = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                let panel = shell.read(cx).terminal().read(cx);
                panel
                    .active_key()
                    .and_then(|key| panel.sessions().iter().find(|s| s.key == key))
                    .is_some_and(|s| s.state == crate::terminal::SessionState::Running)
            })
            .await;
        let style =
            |cx: &mut AsyncApp| cx.update(|cx| crate::terminal::screen::TerminalScreen::style(cx));

        self.neutral_prompt_for_shots(cx).await;
        let before = style(cx);
        cx.update(|cx| {
            crate::settings::update(cx, |s| {
                s.terminal.scheme = TerminalScheme::Dracula;
                s.terminal.mode = TerminalMode::Dark;
                s.terminal.font_size = 18.;
                s.terminal.line_height = 1.5;
                s.terminal.ligatures = true;
                s.terminal.higher_contrast = false;
                s.terminal.cursor = TerminalCursor::Block;
            })
        });
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            crate::terminal::screen::TerminalScreen::style(cx).colors != before.colors
        })
        .await;
        let after = style(cx);
        steps.check(
            "Settings › Terminal redraws the open terminal: scheme, size, line height, ligatures and contrast",
            open && after.colors != before.colors
                && f32::from(after.font_size) == 18.
                && f32::from(after.line_height) == 27.
                && after.minimum_contrast == 1.
                && after.font.features != before.font.features,
            json!({ "open": open, "size": f32::from(after.font_size), "line": f32::from(after.line_height) }),
        );

        self.terminal_shot(cx, "settings-dracula").await?;
        // The look review's shot of the always-light form.
        if std::env::var_os("LATTICE_TERMINAL_SHOTS").is_some() {
            cx.update(|cx| crate::settings::update(cx, |s| s.terminal.mode = TerminalMode::Light));
            self.flushed(cx).await;
            self.terminal_shot(cx, "settings-light").await?;
        }

        // A shell chosen in Settings starts the next terminal only.
        let bash = lattice_core::terminal::shell_choices()
            .into_iter()
            .find(|choice| choice.program.ends_with("/bash"))
            .map(|choice| choice.program);
        if let Some(program) = bash {
            cx.update(|cx| crate::settings::update(cx, |s| s.terminal.shell = program.clone()));
            let sessions_before =
                cx.update(|cx| self.shell.read(cx).terminal().read(cx).sessions().len());
            // A settings change that touches `terminal` refreshes the whole
            // window (`settings::apply`), which can leave the panel's own
            // "on screen" bookkeeping stale for a moment: bring it back on
            // screen before asking it to open another terminal, or the
            // dispatch below lands with nowhere to take effect.
            if !cx.update(|cx| self.shell.read(cx).view_on_screen("terminal", cx)) {
                self.dispatch(cx, ToggleTerminalPanel)?;
                self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
                    shell.read(cx).view_on_screen("terminal", cx)
                })
                .await;
            }
            self.dispatch(cx, NewTerminal)?;
            let session_opened = self
                .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                    shell.read(cx).terminal().read(cx).sessions().len() > sessions_before
                })
                .await;
            // The new session's shell takes a moment to start and become
            // front: nothing here observes that it is ready for keys, so
            // this waits in real time, as the original fixed pause did.
            self.real_time(
                cx,
                Duration::from_millis(1200),
                "the new session's shell starts and comes to the front",
            )
            .await;
            self.focus_active_terminal(cx)?;
            self.type_text(cx, "echo shell-${BASH_VERSION%%.*}-x\n")
                .await?;
            let bash_started = self
                .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                    let text = super::terminal_text(shell, cx);
                    text.lines().any(|line| {
                        line.strip_prefix("shell-")
                            .and_then(|rest| rest.strip_suffix("-x"))
                            .is_some_and(|version| version.parse::<u32>().is_ok())
                    })
                })
                .await;
            steps.check(
                "after choosing bash in Settings › Terminal, a new terminal runs bash",
                session_opened && bash_started,
                json!({ "program": program, "session_opened": session_opened }),
            );
        }

        // The page's own shot for the look review: its rows are the
        // settings page's concern, and what is written reads back as it was
        // in lattice-settings' tests.
        if let Some(dir) = std::env::var_os("LATTICE_TERMINAL_SHOTS") {
            cx.update(|cx| {
                crate::settings::update(cx, |s| {
                    s.terminal.mode = TerminalMode::FollowApp;
                    s.terminal.scheme = TerminalScheme::Nord;
                })
            });
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.open_settings(Some(SettingsTab::Terminal), window, cx)
                })
            })?;
            self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).settings.is_some()
            })
            .await;
            self.flushed(cx).await;
            let out = std::path::Path::new(&dir).join("terminal-settings-page.png");
            self.capture(cx, &out.to_string_lossy()).await?;
            cx.update(|cx| self.shell.update(cx, |shell, cx| shell.close_settings(cx)));
        }

        cx.update(|cx| crate::settings::update(cx, |s| s.terminal = Default::default()));
        self.flushed(cx).await;
        Ok(())
    }
}
