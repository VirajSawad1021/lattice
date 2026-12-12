//! Choosing a reading-aid face for the source sets the editor in it
//! (`shell/open_failure.rs`'s size-limit message and `lattice-ui/src/fonts.rs`'s
//! bundle resolution are pure logic, covered by their own unit tests).

use std::time::Duration;

use ::settings::Settings as _;
use anyhow::Result;
use gpui::AsyncApp;
use lattice_ui::fonts::READING_AIDS;
use serde_json::json;

use super::{Fixture, Steps};
use crate::{scenario::Run, settings};

impl Run {
    async fn open_failure(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        fixture: &Fixture,
    ) -> Result<()> {
        let editor = self.open(cx, &fixture.root.join("main.tex"), Some(1))?;
        let was = cx.update(|cx| settings::get(cx).appearance.source_font.clone());
        // One reading aid proves the wiring from settings to the buffer font;
        // which faces resolve from the bundle is `lattice-ui/src/fonts.rs`'s.
        let family = READING_AIDS[0];
        cx.update(|cx| settings::update_appearance(cx, |a| a.source_font = family.to_string()));
        self.pause(cx, Duration::from_millis(300)).await;
        let applied = cx.update(|cx| {
            let _ = &editor;
            theme_settings::ThemeSettings::get_global(cx)
                .buffer_font
                .family
                .to_string()
        });
        steps.check(
            &format!("choosing {family} for the source sets the editor in it"),
            applied == family,
            json!({ "buffer_font": applied }),
        );
        self.snapshot(cx, &format!("reading-aid-{}", family.replace(' ', "-")))
            .await;
        cx.update(|cx| settings::update_appearance(cx, |a| a.source_font = was));
        Ok(())
    }
}

/// This file's registration as the e2e module `open_failure` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 93,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/shell/open_failure.rs",
        "gpui/crates/lattice-ui/src/fonts.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.open_failure(cx, steps, fixture)),
};
