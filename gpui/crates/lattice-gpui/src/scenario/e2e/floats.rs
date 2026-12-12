//! The Floats panel's e2e checks (`crate::floats`): a chapter given two
//! figures and two tables (an `\input` child of the main document, so the
//! reading order crosses files), the palette's Floats opening the panel in
//! the documents' panel, Figures and Tables listing their own floats in
//! reading order, the filter narrowing both tabs by label and caption, no
//! match saying so, the panel coming back on the tab it was left on, and a
//! row's click putting `\ref{label}` at the source's caret as one undo step.
//!
//! The chapter is put back and the panel closed afterwards. With
//! `LATTICE_E2E_SHOTS=DIR` it saves both tabs in light and dark.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Entity};
use serde_json::json;

use super::Steps;
use crate::{floats::panel::FloatTab, scenario::Run};

/// The floats a chapter is given: two figures, then two tables.
const FLOATS: &str = r"
\begin{figure}
  \centering
  \fbox{alpha}
  \caption{The alpha loss curve.}
  \label{fig:alpha}
\end{figure}
\begin{figure}
  \centering
  \fbox{beta}
  \caption{The beta accuracy curve.}
  \label{fig:beta}
\end{figure}
\begin{table}
  \centering
  \begin{tabular}{cc}
    a & b \\
  \end{tabular}
  \caption{Alpha results.}
  \label{tab:alpha}
\end{table}
\begin{table}
  \centering
  \begin{tabular}{cc}
    c & d \\
  \end{tabular}
  \caption{Beta ablation.}
  \label{tab:beta}
\end{table}
";

impl Run {
    async fn floats(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let chapter = root.join("chapters/intro.tex");
        let original =
            std::fs::read_to_string(&chapter).context("the e2e project needs its chapter")?;
        std::fs::write(&chapter, format!("{original}{FLOATS}"))?;

        let outcome = self.float_steps(cx, steps, &chapter).await;
        std::fs::write(&chapter, &original)?;
        outcome
    }

    async fn float_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        chapter: &Path,
    ) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            window.focus(&shell.read(cx).focus_handle.clone(), cx);
            window.dispatch_action(Box::new(crate::shell::OpenFloats), cx)
        })?;
        let listed = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                let floats = shell.read(cx).floats.read(cx).floats().len();
                floats >= 4 && shell.read(cx).view_on_screen("floats", cx)
            })
            .await;
        let on_screen = cx.update(|cx| self.shell.read(cx).view_on_screen("floats", cx));
        steps.check(
            "the palette's Floats opens the panel with the chapter's floats listed",
            listed && on_screen,
            json!({ "listed": listed, "onScreen": on_screen }),
        );

        let floats = cx.update(|cx| self.shell.read(cx).floats.clone());
        cx.update(|cx| floats.update(cx, |floats, cx| floats.set_tab(FloatTab::Figures, cx)));
        let figures = cx.update(|cx| floats.read(cx).labels(cx));
        cx.update(|cx| floats.update(cx, |floats, cx| floats.set_tab(FloatTab::Tables, cx)));
        let tables = cx.update(|cx| floats.read(cx).labels(cx));
        steps.check(
            "Figures and Tables list their own floats, in the order the document reads them",
            figures == ["fig:alpha", "fig:beta"] && tables == ["tab:alpha", "tab:beta"],
            json!({ "figures": figures, "tables": tables }),
        );
        self.floats_shots(cx, "floats-tables").await;

        cx.update(|cx| floats.update(cx, |floats, cx| floats.set_tab(FloatTab::Figures, cx)));
        self.floats_shots(cx, "floats-figures").await;

        // The pointer resting on a row opens the card the editor shows for
        // a `\ref{}` of that label.
        // Bounds are recorded when the row paints, which follows the tab
        // switch by a frame or more; under load a single read can find none.
        self.wait_for(cx, Duration::from_secs(10), |_, cx| {
            floats.read(cx).row_bounds("fig:alpha").is_some()
        })
        .await;
        let row = cx
            .update(|cx| floats.read(cx).row_bounds("fig:alpha"))
            .context("the float's row is laid out")?
            .center();
        // In from above, so the pointer lands on the row as a move even when
        // the step before it left the pointer already on it.
        self.pointer(
            cx,
            super::drops::PointerStep::Move,
            row - gpui::point(gpui::px(0.), gpui::px(60.)),
        )
        .await?;
        self.pointer(cx, super::drops::PointerStep::Move, row)
            .await?;
        let open = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                floats.read(cx).preview_open()
            })
            .await;
        self.floats_shots(cx, "floats-preview").await;
        steps.check(
            "the pointer resting on a float's row opens its preview card",
            open,
            json!({ "open": open }),
        );

        // The filter matches labels and captions alike, on the tab in front.
        cx.update(|cx| floats.update(cx, |floats, cx| floats.set_tab(FloatTab::Tables, cx)));
        self.with_window(cx, |_, window, cx| {
            floats.update(cx, |floats, cx| floats.set_query("alpha", window, cx))
        })?;
        let by_label = cx.update(|cx| floats.read(cx).labels(cx));
        self.floats_shots(cx, "floats-filtered").await;
        // A caption alone finds the row too: `tab:beta`'s says "Beta ablation".
        self.with_window(cx, |_, window, cx| {
            floats.update(cx, |floats, cx| floats.set_query("ablation", window, cx))
        })?;
        let by_caption = cx.update(|cx| floats.read(cx).labels(cx));
        self.with_window(cx, |_, window, cx| {
            floats.update(cx, |floats, cx| {
                floats.set_query("no such float", window, cx)
            })
        })?;
        let none = cx.update(|cx| floats.read(cx).labels(cx));
        let said = cx.update(|cx| floats.read(cx).empty_text(cx));
        let still_listed = cx.update(|cx| floats.read(cx).floats().len());
        self.floats_shots(cx, "floats-none").await;
        self.with_window(cx, |_, window, cx| {
            floats.update(cx, |floats, cx| floats.set_query("", window, cx))
        })?;
        steps.check(
            "the filter narrows the tab by label and caption, says no float matches, and clears",
            by_label == ["tab:alpha"]
                && by_caption == ["tab:beta"]
                && none.is_empty()
                && said.as_deref() == Some("No floats match this filter")
                && still_listed >= 4,
            json!({ "byLabel": by_label, "byCaption": by_caption, "none": none, "said": said, "stillListed": still_listed }),
        );

        // The tab is the panel's own, so the panel comes back on the tab it was
        // left on rather than on Figures.
        cx.update(|cx| floats.update(cx, |floats, cx| floats.set_tab(FloatTab::Tables, cx)));
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.hide_view("floats", cx))
        })?;
        let gone = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                !shell.read(cx).view_on_screen("floats", cx)
            })
            .await;
        self.with_window(cx, |shell, window, cx| {
            window.focus(&shell.read(cx).focus_handle.clone(), cx);
            window.dispatch_action(Box::new(crate::shell::OpenFloats), cx)
        })?;
        let back = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                shell.read(cx).view_on_screen("floats", cx)
            })
            .await;
        let tab_now = cx.update(|cx| floats.read(cx).tab());
        steps.check(
            "the panel comes back on the tab it was left on",
            gone && back && tab_now == FloatTab::Tables,
            json!({ "gone": gone, "onScreen": back, "tab": format!("{tab_now:?}") }),
        );

        // The panel docked beside the documents, so a row and the source are
        // both on screen: dragging the row into the source writes its
        // \ref{label} where it is dropped.
        let tex = self.open(cx, chapter, Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                let Some(beside) = shell.document_panel_of_layout(cx) else {
                    return;
                };
                shell.engine_do(cx, |engine| {
                    engine.dock(
                        "floats",
                        Some(trellis::model::DockTarget::Beside {
                            beside,
                            edge: trellis::model::Edge::Right,
                            share: Some(0.34),
                        }),
                    )
                });
            })
        })?;
        self.pause(cx, Duration::from_millis(500)).await;
        let dragged = self.floats_drag(cx, &floats, &tex).await?;
        steps.check(
            "a float dragged from its row into the source writes \\ref{label} where it is dropped",
            dragged,
            json!({ "dragged": dragged }),
        );

        // A row's click writes `\\ref{label}` at the source's caret, undone once,
        // The chapter is the buffer's text as it stands, not the disk's: an
        // earlier step may have typed and saved into it.
        self.pause(cx, Duration::from_millis(400)).await;
        self.with_window(cx, |_, window, cx| {
            tex.update(cx, |editor, cx| editor.go_to_line(2, window, cx))
        })?;
        self.pause(cx, Duration::from_millis(200)).await;
        let (before, caret) = cx.update(|cx| tex.read(cx).text_and_caret(cx));
        let row = cx
            .update(|cx| floats.read(cx).row_bounds("fig:alpha"))
            .context("the float's row is laid out")?
            .center();
        self.pointer(
            cx,
            super::drops::PointerStep::Move,
            row - gpui::point(gpui::px(0.), gpui::px(60.)),
        )
        .await?;
        self.pointer(cx, super::drops::PointerStep::Move, row)
            .await?;
        self.pointer(cx, super::drops::PointerStep::Down, row)
            .await?;
        self.pointer(cx, super::drops::PointerStep::Up, row).await?;
        let written = self
            .wait_for(cx, Duration::from_secs(15), |_, cx| {
                tex.read(cx).text(cx).contains("\\ref{fig:alpha}")
            })
            .await;
        let text = cx.update(|cx| tex.read(cx).text(cx));
        let at = text.find("\\ref{fig:alpha}");
        let editor = cx.update(|cx| tex.read(cx).editor().clone());
        let buffer = cx.update(|cx| editor.read(cx).buffer().clone());
        cx.update(|cx| buffer.update(cx, |buffer, cx| buffer.undo(cx)));
        let undone = self
            .wait_for(cx, Duration::from_secs(15), |_, cx| {
                let text = tex.read(cx).text(cx);
                !text.contains("\\ref{fig:alpha}") && text == before
            })
            .await;
        let after = cx.update(|cx| tex.read(cx).text(cx));
        steps.check(
            "a click on a float's row writes \\ref{label} at the source's caret, one undo step",
            written && at == Some(caret) && undone,
            json!({ "at": at, "caret": caret, "undone": undone, "afterUndo": after.chars().take(60).collect::<String>() }),
        );
        // The panel goes away again, so the modules after this one get the
        // window they expect.
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.hide_view("floats", cx))
        })?;
        Ok(())
    }

    /// Drag the Figures tab's first row into the source at line 2.
    async fn floats_drag(
        &self,
        cx: &mut AsyncApp,
        floats: &Entity<crate::floats::FloatsPanel>,
        tex: &Entity<crate::editor_panel::EditorPanel>,
    ) -> Result<bool> {
        cx.update(|cx| floats.update(cx, |floats, cx| floats.set_tab(FloatTab::Figures, cx)));
        self.pause(cx, Duration::from_millis(300)).await;
        let row = cx
            .update(|cx| floats.read(cx).row_bounds("fig:alpha"))
            .context("the float's row is laid out")?
            .center();
        let (before, caret) = cx.update(|cx| tex.read(cx).text_and_caret(cx));
        let at = self
            .with_window(cx, |_, window, cx| {
                tex.update(cx, |editor, cx| editor.point_before(caret, window, cx))
            })?
            .context("the drop point is on screen")?;
        self.pointer(cx, super::drops::PointerStep::Down, row)
            .await?;
        self.pointer(
            cx,
            super::drops::PointerStep::Move,
            row + gpui::point(gpui::px(12.), gpui::px(0.)),
        )
        .await?;
        self.pointer(cx, super::drops::PointerStep::Move, at)
            .await?;
        // The editor marks where the reference would land, as it does for a
        // paper: the ring lit and the drop caret drawn.
        let marked = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                let (lit, caret_shown) = tex.read(cx).drop_lit(cx);
                lit.is_some() && caret_shown
            })
            .await;
        self.pointer(cx, super::drops::PointerStep::Up, at).await?;
        let ok = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                let text = tex.read(cx).text(cx);
                text.find("\\ref{fig:alpha}") == Some(caret)
                    && text.len() == before.len() + "\\ref{fig:alpha}".len()
            })
            .await;
        // Back as it was, for the click's step to read the caret it starts from.
        let editor = cx.update(|cx| tex.read(cx).editor().clone());
        let buffer = cx.update(|cx| editor.read(cx).buffer().clone());
        cx.update(|cx| buffer.update(cx, |buffer, cx| buffer.undo(cx)));
        // The undo lands a moment later, and the next step reads the text it
        // starts from: wait for the buffer to be back as it was.
        let _ = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                tex.read(cx).text(cx) == before
            })
            .await;
        Ok(ok && marked)
    }

    /// Both tabs, in light and dark, with the panel's tab in front in its
    /// panel.
    async fn floats_shots(&self, cx: &mut AsyncApp, name: &str) {
        if std::env::var_os("LATTICE_E2E_SHOTS").is_none() {
            return;
        }
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("floats", true, window, cx))
        })
        .ok();
        self.pause(cx, Duration::from_millis(300)).await;
        use lattice_ui::{Appearance, LatticeTheme};
        for (appearance, suffix) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            self.insert_shot(cx, &format!("{name}-{suffix}")).await;
        }
        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
    }
}

/// This file's registration as the e2e module `floats` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 18,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/floats.rs",
        "gpui/crates/lattice-gpui/src/floats/",
        "gpui/crates/lattice-gpui/src/editor_panel.rs",
        "gpui/crates/lattice-gpui/src/outline.rs",
        "gpui/crates/lattice-editor/src/latex/reference_card.rs",
        "gpui/crates/lattice-editor/src/latex/preview_cards.rs",
        "gpui/crates/lattice-editor/src/latex/previews.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.floats(cx, steps, &fixture.root)),
};
