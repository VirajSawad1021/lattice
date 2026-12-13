//! A two-column paper's right column: with the Agent panel open beside the
//! PDF, a native drag over the first words at the top of the right column,
//! level with the left column's first line, selects them and ⌘C copies them.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::AsyncApp;
use serde_json::json;

use super::super::Steps;
use crate::{native, scenario::Run};

const DOCUMENT: &str = "columns.tex";
/// The first words of the right column, which the drag selects.
const WORDS: &str = "Rightmost words open";

/// The left column's text from the top, then the right column's from its
/// top: `\newpage` ends a column in a two-column document.
fn source() -> String {
    let left = "Leftward sentences fill the first column with plain words. ".repeat(6);
    let right = "the second column with more plain words. ".repeat(6);
    format!(
        "\\documentclass[twocolumn]{{article}}\n\\begin{{document}}\n{left}\n\\newpage\n{WORDS} {right}\n\\end{{document}}\n"
    )
}

impl Run {
    pub(super) async fn pdf_two_columns(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        const CHECK: &str = "PDF: a drag over the top of a two-column page's right column selects its words, with the Agent panel open";
        let document = root.join(DOCUMENT);
        std::fs::write(&document, source())?;
        self.open(cx, &document, Some(4))?;
        self.flushed(cx).await;
        let (built, _) = self.build(cx).await?;
        let shown = self
            .wait_for(cx, Duration::from_secs(60), |shell, cx| {
                let shell = shell.read(cx);
                shell.live_document() == Some(DOCUMENT) && shell.pdf().read(cx).page_count(cx) > 0
            })
            .await;

        // Project and the Agent in a narrow panel on the left, the PDF alone
        // and wide on the right.
        let before = cx.update(|cx| self.shell.read(cx).document(cx));
        let mut layout = serde_json::to_value(&before)?;
        layout["root"] = json!({
            "kind": "split", "id": "split-columns", "axis": "x", "weights": [0.182, 0.818],
            "children": [
                { "kind": "panel", "id": "panel-columns-side", "views": ["project", "agent"], "selected": "agent" },
                { "kind": "panel", "id": "panel-columns-pdf", "views": ["pdf"], "selected": "pdf" }
            ]
        });
        layout["floating"] = json!([]);
        layout["hidden"] = json!([]);
        for view in ["project", "agent", "pdf"] {
            if layout["views"].get(view).is_none() {
                layout["views"][view] = json!({ "type": view });
            }
        }
        let layout: trellis::model::LayoutDocument = serde_json::from_value(layout)?;
        self.with_window(cx, move |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.engine_do(cx, |engine| engine.set_document(layout, false));
                shell.show_view("agent", true, window, cx);
            })
        })?;
        let surface = cx.update(|cx| self.shell.read(cx).agent.panel.read(cx).surface().clone());
        let agent = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                surface.read(cx).is_drawn()
            })
            .await;
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        self.wait_for(cx, Duration::from_secs(10), |_, cx| {
            view.read(cx).page_text(0).is_some()
        })
        .await;

        let text = cx
            .update(|cx| view.read(cx).page_text(0))
            .context("page 1's text was not read")?;
        let chars: String = text.chars.iter().map(|ch| ch.ch).collect();
        let start = chars
            .find(WORDS)
            .map(|byte| chars[..byte].chars().count())
            .context("the right column's first words are not on page 1")?;
        let end = start + WORDS.chars().count() - 1;
        let (first, last) = (text.chars[start], text.chars[end]);
        let (from_y, to_y) = ((first.y0 + first.y1) / 2., (last.y0 + last.y1) / 2.);
        // Level with the left column's first line, as the top of the right
        // column is.
        let beside = text
            .chars
            .iter()
            .any(|ch| ch.x1 < first.x0 && ch.y0 <= from_y && ch.y1 >= from_y);
        // The PDF takes its wide panel only in the frames after the layout
        // changes, and the wait for the Agent ends at once when an earlier
        // module drew its page (`islands`): read where the words are drawn
        // once two frames agree, or the press lands in the old, narrow
        // layout and every move after it in the wide one, past the words.
        let points = self
            .settled(cx, |cx| {
                let view = view.read(cx);
                (
                    view.window_point(0, first.x0 + 0.5, from_y),
                    view.window_point(0, last.x1 - 0.5, to_y),
                )
            })
            .await;
        let (Some(from), Some(to)) = points else {
            steps.check(CHECK, false, json!({ "on_screen": false }));
            return Ok(());
        };
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Down, from)?;
        self.real_time(cx, Duration::from_millis(40), "mouse press held")
            .await;
        for step in 1..=8 {
            let t = step as f32 / 8.;
            let point = gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            native::send_mouse(native, native::Mouse::Dragged, point)?;
            self.real_time(cx, Duration::from_millis(20), "drag step spacing")
                .await;
        }
        native::send_mouse(native, native::Mouse::Up, to)?;
        self.flushed(cx).await;
        self.snapshot(cx, "pdf-two-columns").await;
        let selected = cx.update(|cx| view.read(cx).has_selection());
        self.press(cx, 'c', true).await?;
        let copied = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .is_some_and(|text| text == WORDS)
            })
            .await;
        let clipboard = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
        steps.check(
            CHECK,
            built && shown && agent && beside && selected && copied,
            json!({
                "built": built,
                "shown": shown,
                "agent_drawn": agent,
                "beside_left_column": beside,
                "selected": selected,
                "clipboard": clipboard,
            }),
        );

        // The layout as it was, and main.tex's PDF live again with no root
        // tab left for this document, for the modules after this one.
        self.with_window(cx, move |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.engine_do(cx, |engine| engine.set_document(before, false))
            })
        })?;
        self.open(cx, &root.join("main.tex"), Some(1))?;
        self.flushed(cx).await;
        self.build(cx).await?;
        self.wait_for(cx, Duration::from_secs(20), |shell, cx| {
            shell.read(cx).live_document() == Some("main.tex")
        })
        .await;
        cx.update(|cx| {
            let workspace = self.shell.read(cx).workspace().clone();
            workspace.update(cx, |workspace, cx| {
                workspace.close(&[crate::shell::views::root_pdf_id(DOCUMENT)], cx)
            });
        });
        self.flushed(cx).await;
        Ok(())
    }
}
