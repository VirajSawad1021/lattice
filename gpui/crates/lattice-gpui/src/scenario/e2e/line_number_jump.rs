//! The e2e check of a click on a line number (lattice#1837): in a .tex file
//! it puts the caret on that line and marks the line in the PDF, as ⌘⇧J does
//! from the caret (`source_pointer.rs` in the editor panel, `gutter_column.rs`
//! in the adapter).

use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Entity};
use serde_json::json;

use super::Steps;
use crate::{editor_panel::EditorPanel, scenario::Run};

impl Run {
    /// With `editor` (the chapter) in front, its caret in the introduction's
    /// paragraph and that paragraph's mark at `intro_top` on page 1: a click
    /// on line 1's number, the section heading, marks the heading, which
    /// stands above the paragraph.
    pub(super) async fn line_number_jump(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        editor: &Entity<EditorPanel>,
        intro_top: Option<f32>,
    ) -> Result<()> {
        // The paragraph's mark gone first, so the mark that follows is the
        // click's.
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell.read(cx).pdf().read(cx).sync_mark(cx).is_none()
        })
        .await;
        let before = self.cursor_row(cx, editor);
        let lattice = cx.update(|cx| editor.read(cx).lattice_editor().clone());
        let drawn = lattice.clone();
        self.wait_for(cx, Duration::from_secs(5), move |_, cx| {
            drawn
                .read(cx)
                .painted_gutter()
                .lines
                .iter()
                .any(|line| line.row == 0)
        })
        .await;
        let number = cx
            .update(|cx| {
                let gutter = lattice.read(cx).painted_gutter();
                gutter
                    .lines
                    .iter()
                    .find(|line| line.row == 0)
                    .map(|line| line.number)
            })
            .context("the gutter drew line 1")?;
        self.native_click(cx, number.center()).await?;
        let marked = self
            .wait_for(cx, Duration::from_secs(60), |shell, cx| {
                shell
                    .read(cx)
                    .pdf()
                    .read(cx)
                    .sync_mark(cx)
                    .is_some_and(|(_, scroll)| !scroll)
            })
            .await;
        let (mark, top) = cx.update(|cx| {
            let pdf = self.shell.read(cx).pdf().read(cx);
            (pdf.sync_mark(cx), pdf.sync_mark_top(cx))
        });
        let row = self.cursor_row(cx, editor);
        let above = intro_top.is_none_or(|intro| top.is_some_and(|top| top < intro));
        steps.check(
            "SyncTeX: a click on a line number puts the caret on that line and marks it in the PDF",
            before != 0 && row == 0 && marked && mark.is_some_and(|(page, _)| page == 0) && above,
            json!({
                "row_before": before + 1,
                "row": row + 1,
                "mark": mark.map(|(page, _)| page + 1),
                "top": top,
                "intro_top": intro_top,
            }),
        );
        Ok(())
    }
}
