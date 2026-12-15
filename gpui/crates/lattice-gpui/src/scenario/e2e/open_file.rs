#![cfg(target_os = "macos")]
//! The e2e checks of a file handed to Lattice from outside (`crate::open_request`),
//! as Finder's double-click or `open -a Lattice file.tex` hands it over: the
//! system's open-URLs event, here its decoded `file://` URL delivered to the
//! callback's own channel. The scratch project sits in the system's temporary
//! folder, so the request is asked about first, as a loose file there is: the
//! question names the folder; answering it opens the file in the window that
//! already shows the project, without a second window. The launch leg
//! (LaunchServices starting the packaged app with the file) is the release
//! checklist's `open -a` step, which no in-process scenario can run.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::{open_request, scenario::Run};

impl Run {
    pub(super) async fn open_file(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        self.open(cx, &root.join("main.tex"), None)?;
        let windows = cx.update(|cx| cx.windows().len());
        let url = format!("file://{}", root.join("chapters/intro.tex").display());
        cx.update(|cx| {
            for path in open_request::paths_from_urls(&[url]) {
                open_request::open(path, cx);
            }
        });
        let asked = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                crate::confirm::is_pending(cx)
            })
            .await;
        let question = cx.update(|cx| {
            crate::confirm::install(cx)
                .read(cx)
                .question()
                .map(|question| question.to_string())
        });
        steps.check(
            "a .tex file handed over from Finder, inside the temporary folder, asks before the folder is adopted",
            asked && question.as_deref().is_some_and(|q| q.contains("temporary folder") || q.contains("as a Lattice project")),
            json!({ "question": question }),
        );
        self.with_window(cx, |_, window, cx| {
            crate::confirm::install(cx).update(cx, |host, cx| host.accept(window, cx))
        })?;
        let opened = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                shell.read(cx).active_editor_path(cx).as_deref() == Some("chapters/intro.tex")
            })
            .await;
        let after = cx.update(|cx| cx.windows().len());
        steps.check(
            "answering opens the file in the window that shows its project, with no new window",
            opened && after == windows,
            json!({ "windows": [windows, after] }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `open_file` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 1000,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/open_request.rs",
        "gpui/crates/lattice-gpui/src/shell/open_target.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.open_file(cx, steps, &fixture.root)),
};
