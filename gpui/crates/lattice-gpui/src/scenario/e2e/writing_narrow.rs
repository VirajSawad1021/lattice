//! The writing surfaces in the window's least width (the 0.30 polish walk),
//! with a failed build's card up beside the PDF:
//!
//! - the PDF's toolbar keeps its find field a whole control, moving SyncTeX
//!   and the fit into ⋯ rather than drawing them over one another;
//! - the build card keeps a readable title, its buttons wrapping below
//!   rather than squeezing it to nothing;
//! - after a switch of the interface language the card's explanations read
//!   the new language, not the one the build ran in.
//!
//! With `LATTICE_E2E_SHOTS=DIR` (macOS) the window is saved at that width.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::InterfaceLanguage;
use serde_json::json;

use super::Steps;
use crate::{scenario::Run, settings};

const BROKEN: &str = "\\documentclass{article}\n\\begin{document}\nAn \\thiscommanddoesnotexist here.\n\\end{document}\n";

impl Run {
    async fn writing_narrow(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        lattice_ui::parity::enable();
        let before = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let path = root.join("writing-narrow.tex");
        std::fs::write(&path, BROKEN)?;
        let editor = self.open(cx, &path, Some(1))?;
        self.build(cx).await?;
        self.resize_to(cx, 720., f32::from(before.height)).await?;
        for name in ["pdf/toolbar", "pdf/find", "compile-diagnostics/title"] {
            lattice_ui::parity::forget(name);
        }
        self.with_window(cx, |_, window, _| window.refresh())?;
        self.pause(cx, Duration::from_millis(1500)).await;
        let region = |name: &str| {
            lattice_ui::parity::regions()
                .get(name)
                .and_then(|region| region.bounds)
        };

        let (toolbar, find) = (region("pdf/toolbar"), region("pdf/find"));
        steps.check(
            "in a 720px window the PDF toolbar's find field keeps at least its own 28px, so no control is drawn over another",
            toolbar.zip(find).is_some_and(|(toolbar, find)| {
                find.size.width >= gpui::px(28.) && find.right() <= toolbar.right()
            }),
            json!({ "toolbar": format!("{toolbar:?}"), "find": format!("{find:?}") }),
        );
        let title = region("compile-diagnostics/title");
        steps.check(
            "in a 720px window the failed build's card keeps at least 60px of its title",
            title.is_some_and(|title| title.size.width >= gpui::px(60.)),
            json!({ "title": format!("{title:?}") }),
        );
        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            let shot = Path::new(&dir).join("writing-narrow.png");
            if let Err(error) = self.capture(cx, &shot.to_string_lossy()).await {
                log::warn!("could not save {}: {error:#}", shot.display());
            }
        }

        let headline = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                let build = self.shell.read(cx).build_panel().read(cx);
                build
                    .last()
                    .and_then(|last| last.explained.iter().flatten().next())
                    .map(|explained| explained.headline.to_string())
            })
        };
        self.resize_to(cx, f32::from(before.width), f32::from(before.height))
            .await?;
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::ZhCn)
        });
        self.frame_after_input(cx).await?;
        let chinese = headline(cx);
        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            self.pause(cx, Duration::from_millis(500)).await;
            let shot = Path::new(&dir).join("writing-language.png");
            if let Err(error) = self.capture(cx, &shot.to_string_lossy()).await {
                log::warn!("could not save {}: {error:#}", shot.display());
            }
        }
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::En)
        });
        self.frame_after_input(cx).await?;
        steps.check(
            "a switch to Chinese rewrites the explanation of a build that ran in English",
            chinese
                .as_deref()
                .is_some_and(|text| text.starts_with("未知命令")),
            json!({ "chinese": chinese, "back": headline(cx) }),
        );

        self.close_tab(cx, editor)?;
        std::fs::remove_file(&path).ok();
        Ok(())
    }
}

/// This file's registration as the e2e module `writing_narrow` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 36,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/pdf/overflow.rs",
        "gpui/crates/lattice-gpui/src/build/card.rs",
        "gpui/crates/lattice-gpui/src/build_panel.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.writing_narrow(cx, steps, &fixture.root)),
};
