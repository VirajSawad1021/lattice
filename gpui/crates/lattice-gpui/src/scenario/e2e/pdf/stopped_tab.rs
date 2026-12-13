//! The PDF check of main.tex's tab asking for a build that Stop then drops.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::super::Steps;
use crate::{pdf::PdfEvent, scenario::Run, shell::StopBuild};

impl Run {
    /// Build this document on main.tex's tab while a build runs, then Stop:
    /// the ask ends with the stopped build, so the next build compiles the
    /// document in front (supplement.tex), not main.tex.
    pub(super) async fn stopped_tab_build(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        supplement: &Path,
    ) -> Result<()> {
        const STEP: &str = "PDF: Build this document on a root tab while a build runs, then Stop: the next build compiles the document in front, not that tab's";
        self.open(cx, supplement, Some(1))?;
        self.flushed(cx).await;
        // Nothing left running from the steps before.
        self.wait_for(cx, Duration::from_secs(60), |shell, cx| {
            !shell.read(cx).building()
        })
        .await;
        let tab = cx.update(|cx| {
            self.shell
                .read(cx)
                .root_pdf_tabs()
                .into_iter()
                .find(|(document, _)| document == "main.tex")
                .map(|(_, panel)| panel)
        });
        let Some(tab) = tab else {
            steps.check(STEP, false, json!({ "main_tab": false }));
            return Ok(());
        };
        let before = self.builds(cx);
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.build(&crate::shell::Build, window, cx)
            })
        })?;
        let running = cx.update(|cx| self.shell.read(cx).building());
        // The tab's menu item, while that build runs: it waits behind it.
        cx.update(|cx| {
            tab.update(cx, |_, cx| {
                cx.emit(PdfEvent::Build {
                    document: Some("main.tex".into()),
                })
            })
        });
        self.dispatch_to_shell(cx, &StopBuild)?;
        let stopped = self.built_after(cx, before).await;
        // An ordinary build next, with supplement.tex in front.
        let (built, _) = self.build(cx).await?;
        let live = cx.update(|cx| self.shell.read(cx).live_document().map(str::to_string));
        let main_tab_kept = cx.update(|cx| {
            self.shell
                .read(cx)
                .root_pdf_tabs()
                .iter()
                .any(|(document, _)| document == "main.tex")
        });
        steps.check(
            STEP,
            running
                && stopped
                && built
                && live.as_deref() == Some("supplement.tex")
                && main_tab_kept,
            json!({
                "running": running,
                "stopped": stopped,
                "built": built,
                "live": live,
                "main_tab": main_tab_kept,
            }),
        );
        Ok(())
    }
}
