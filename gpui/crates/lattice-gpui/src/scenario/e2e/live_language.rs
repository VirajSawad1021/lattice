#![cfg(target_os = "macos")]
//! A live switch of the interface language (LATA-159), end to end: what was
//! drawn in one language reads the other on its next draw, with no restart,
//! in both directions: Settings' search box, open while the switch is made
//! there.
//!
//! With `LATTICE_E2E_SHOTS` it saves the window after each switch
//! (`live-language-settings-<language>`).

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_i18n::t;
use lattice_settings::{InterfaceLanguage, SettingsTab};
use serde_json::json;

use super::Steps;
use crate::{scenario::Run, settings};

impl Run {
    async fn live_language(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let result = self.live_language_steps(cx, steps).await;
        cx.update(|cx| {
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::En);
        });
        self.frame_after_input(cx).await?;
        result
    }

    async fn live_language_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        for (language, look) in [
            (InterfaceLanguage::ZhCn, "zh"),
            (InterfaceLanguage::En, "en"),
        ] {
            // Settings open, and the switch made on its Appearance page.
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.open_settings(Some(SettingsTab::Appearance), window, cx)
                })
            })?;
            let opened = self
                .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                    shell.read(cx).settings.is_some()
                })
                .await;
            let dialog = cx.update(|cx| self.shell.read(cx).settings.clone());
            self.frame_after_input(cx).await?;
            cx.update(|cx| settings::update_appearance(cx, |a| a.interface_language = language));
            self.frame_after_input(cx).await?;
            self.pause(cx, Duration::from_millis(300)).await;

            let search = cx.update(|cx| {
                dialog
                    .as_ref()
                    .map(|dialog| dialog.read(cx).search_placeholder(cx))
            });
            let wanted = t!("Search");
            steps.check(
                &format!("Settings' search box reads {look} on the draw after the switch"),
                opened && search.as_deref() == Some(wanted),
                json!({ "placeholder": search, "wanted": wanted }),
            );
            self.live_language_shot(cx, &format!("settings-{look}"))
                .await;
            cx.update(|cx| self.shell.update(cx, |shell, cx| shell.close_settings(cx)));
            self.frame_after_input(cx).await?;
        }
        Ok(())
    }

    /// Save the window as `live-language-<name>` under `LATTICE_E2E_SHOTS`.
    async fn live_language_shot(&self, cx: &mut AsyncApp, name: &str) {
        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            let path = Path::new(&dir).join(format!("live-language-{name}.png"));
            if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
                log::warn!("could not save {}: {error:#}", path.display());
            }
        }
    }
}

/// This file's registration as the e2e module `live_language` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 95,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/settings/localized.rs",
        "gpui/crates/lattice-gpui/src/settings/dialog.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.live_language(cx, steps)),
};
