//! The PDF in a window of its own: it shows at the same page and Return to
//! workspace brings it back, and the project remembers the choice.

use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{App, AsyncApp, Entity};
use serde_json::json;

use super::{super::Steps, view_state};
use crate::{pdf::PdfView, scenario::Run};

impl Run {
    pub(super) async fn separate_window(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let windows = cx.update(|cx| cx.windows().len());
        let root = cx
            .update(|cx| self.shell.read(cx).root(cx))
            .context("no project is open")?;
        let remembered_open = || crate::pdf::preferences::get().window(&root).open;
        let in_window = |open: bool| {
            move |shell: &Entity<crate::shell::Shell>, cx: &mut App| {
                let count = if open { windows + 1 } else { windows };
                shell.read(cx).pdf().read(cx).in_window() == open && cx.windows().len() == count
            }
        };
        // From page 7 in the middle of the PDF, so neither viewer can land on
        // it by clamping to the end of the column.
        self.with_view(cx, |view, _, cx| view.go_to_page(6, cx))?;
        self.pause(cx, Duration::from_millis(400)).await;
        let at_page_seven = |view: &PdfView, _: &App| {
            view.page_count() == 12 && view.current_page() == 6 && view.visible_pages().start == 6
        };
        // The place each viewer was given, and where each one is.
        let place = |cx: &mut AsyncApp| {
            cx.update(|cx| format!("{:?}", self.live_view_of(cx).read(cx).view_place()))
        };
        let state = |cx: &mut AsyncApp| cx.update(|cx| view_state(self.live_view_of(cx).read(cx)));
        let carried_out = place(cx);
        self.detach_pdf(cx)?;
        let opened = self
            .wait_for(cx, Duration::from_secs(10), in_window(true))
            .await;
        let shown = self.wait_view(cx, 15, at_page_seven).await;
        let window_view = state(cx);
        let carried_back = place(cx);
        let remembered = remembered_open();
        self.dock_pdf(cx)?;
        let docked = self
            .wait_for(cx, Duration::from_secs(10), in_window(false))
            .await;
        let back = self.wait_view(cx, 15, at_page_seven).await;
        let panel_view = state(cx);
        let forgotten = !remembered_open();
        steps.check(
            "PDF: Open in separate window shows the PDF in a window of its own at the same page, and Return to workspace brings it back",
            opened && shown && docked && back,
            json!({
                "opened": opened,
                "shown": shown,
                "docked": docked,
                "back": back,
                "carried_out": carried_out,
                "window": window_view,
                "carried_back": carried_back,
                "panel": panel_view,
            }),
        );
        steps.check(
            "PDF: the project remembers its PDF in its own window, and Return to workspace clears that",
            remembered && forgotten,
            json!({ "remembered": remembered, "forgotten": forgotten }),
        );
        Ok(())
    }

    /// Open in separate window.
    fn detach_pdf(&self, cx: &mut AsyncApp) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            let pdf = shell.read(cx).pdf().clone();
            pdf.update(cx, |pdf, cx| pdf.detach(window, cx));
        })
    }

    /// Return to workspace, closing the window.
    fn dock_pdf(&self, cx: &mut AsyncApp) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            let pdf = shell.read(cx).pdf().clone();
            pdf.update(cx, |pdf, cx| pdf.dock(true, window, cx));
        })
    }
}
