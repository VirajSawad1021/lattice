#![cfg(target_os = "macos")]
//! The e2e check of the math symbol palette (`editor_panel/symbol_palette.rs`):
//! ⌥⌘M in a LaTeX source (`main.tex`, through native keys) opens it with the
//! keyboard in its search and every maths command listed, KaTeX drawing every
//! cell (how long that takes is in the detail). Its search, insertion and grid
//! rules (finding a symbol by name, meaning or glyph; writing it in or outside
//! maths with the caret placed; a search matching nothing) are pure logic, in
//! `lattice-editor/src/latex/symbol_palette.rs`'s own unit tests.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Entity, Focusable as _, Keystroke};
use serde_json::json;

use super::Steps;
use crate::{editor_panel::EditorPanel, scenario::Run};

/// The longest the grid's KaTeX pictures may take to come in on first open.
const DRAW_WAIT: Duration = Duration::from_secs(20);

impl Run {
    fn palette_state(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
    ) -> Option<(Vec<&'static str>, usize, usize)> {
        cx.update(|cx| panel.read(cx).symbol_palette_shown())
    }

    /// ⌥⌘M with the caret at `at`, through the window's keymap as a key
    /// press goes.
    async fn open_palette(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
        at: usize,
    ) -> Result<()> {
        self.select(cx, panel, at, at)?;
        let keys = Keystroke::parse("cmd-alt-m").map_err(|error| anyhow::anyhow!("{error}"))?;
        self.with_window(cx, move |_, window, cx| window.dispatch_keystroke(keys, cx))?;
        let wait = panel.clone();
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| {
            wait.read(cx).symbol_palette_open()
        })
        .await;
        self.pause(cx, Duration::from_millis(150)).await;
        Ok(())
    }

    pub(super) async fn symbol_palette(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let main = root.join("main.tex");
        let panel = self.open(cx, &main, Some(8))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let original = cx.update(|cx| panel.read(cx).text_and_caret(cx).0);
        let in_math = original.find("+ 1 = 0$").context("main.tex's equation")?;

        // Open: every maths command, drawn by KaTeX.
        let started = Instant::now();
        self.open_palette(cx, &panel, in_math).await?;
        let wait = panel.clone();
        let all_drawn = self
            .wait_for(cx, DRAW_WAIT, move |_, cx| {
                wait.read(cx)
                    .symbol_palette_shown()
                    .is_some_and(|(shown, _, drawn)| !shown.is_empty() && drawn == shown.len())
            })
            .await;
        let took = started.elapsed();
        let state = self.palette_state(cx, &panel);
        self.adapter_shot(cx, "symbol-palette").await;
        let editor_focused = |run: &Self, cx: &mut AsyncApp| -> Result<bool> {
            let panel = panel.clone();
            run.with_window(cx, move |_, window, cx| {
                panel.read(cx).editor().focus_handle(cx).is_focused(window)
            })
        };
        let search_focused = !editor_focused(self, cx)?;
        steps.check(
            "⌥⌘M in a LaTeX source opens the math symbol palette with the keyboard in its search, every maths command listed and drawn by KaTeX",
            all_drawn
                && search_focused
                && state.as_ref().is_some_and(|(shown, _, _)| {
                    shown.len() == lattice_editor::latex::symbol_palette::symbols().len()
                        && shown.contains(&"\\frac")
                }),
            json!({
                "listed": state.as_ref().map(|(shown, _, _)| shown.len()),
                "drawn": state.as_ref().map(|(_, _, drawn)| *drawn),
                "ms_to_draw_all": took.as_millis(),
                "search_focused": search_focused,
            }),
        );

        self.press(cx, '\u{1b}', false).await?;
        self.pause(cx, Duration::from_millis(150)).await;

        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    let len = panel.text_and_caret(cx).0.len();
                    panel.replace_range(0, len, &original, 0, window, cx)
                })
            }
        })?;
        Ok(())
    }
}

/// This file's registration as the e2e module `symbol_palette` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 119,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_panel/symbol_palette.rs",
        "gpui/crates/lattice-editor/src/latex/symbol_palette.rs",
        "gpui/crates/lattice-editor/src/latex/previews.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.symbol_palette(cx, steps, &fixture.root)),
};
