//! Pausing and resuming sync from the titlebar's Overleaf menu (the split
//! control's chevron, `shell/overleaf_flow/control.rs`), driven by the
//! platform's own pointer events against the stand-in:
//!
//! - a running link's menu offers Pause sync; its click pauses the project,
//!   and every surface then agrees: the status bar's slot says "Saved, sync
//!   paused", the palette offers Resume, and the control keeps its split
//!   button and names the pause;
//! - the paused menu says "Sync paused" and offers Resume sync in Pause
//!   sync's place; its click resumes, and live sync comes back.
//!
//! With `LATTICE_E2E_SHOTS` it saves the menu running and paused, in English
//! and Simplified Chinese, light and dark (`overleaf-menu-<state>-<look>`).

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels};
use lattice_i18n::t;
use lattice_settings::InterfaceLanguage;
use lattice_ui::{
    Appearance,
    components::{menu_snapshot, record_menus},
};
use serde_json::json;

use super::super::Steps;
use crate::{
    editor_status::save_state::SaveSlot,
    native,
    overleaf::{bridge::ChannelStatus, sync},
    scenario::Run,
};

impl Run {
    pub(super) async fn overleaf_menu_pause(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let result = self.overleaf_menu_pause_steps(cx, steps).await;
        // The looks the shots set are this step's own.
        set_look(cx, Appearance::Light, InterfaceLanguage::En);
        self.flushed(cx).await;
        result
    }

    async fn overleaf_menu_pause_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let root = self.root(cx).await?;
        let settled = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                let shell = shell.read(cx);
                let bridge = shell.overleaf.read(cx);
                bridge.link().is_some()
                    && !bridge.syncing()
                    && !bridge.paused()
                    && !bridge.live_sending()
                    && shell.overleaf_review().is_none()
                    && !shell.settings_open()
            })
            .await;
        lattice_ui::parity::enable();
        lattice_ui::parity::forget("overleaf/menu");
        cx.update(record_menus);
        self.flushed(cx).await;
        self.overleaf_menu_shots(cx, "running").await?;

        let pause_row = self.overleaf_menu_row(cx, t!("Pause sync")).await?;
        if let Some(row) = pause_row {
            native::send_click(self.native(cx)?, row.center())?;
        }
        let paused = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                let bridge = shell.read(cx).overleaf.read(cx);
                bridge.paused() && bridge.channel() == ChannelStatus::Off
            })
            .await;
        let slot_paused = self
            .wait_for(cx, Duration::from_secs(5), |shell, cx| {
                shell.read(cx).active_editor().is_some_and(|editor| {
                    &*SaveSlot::read(editor.read(cx)).label().1 == t!("Saved, sync paused")
                })
            })
            .await;
        let (palette_resume, control_label) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            (
                shell.command_context(cx).overleaf_paused,
                shell.overleaf_sync_label(cx),
            )
        });
        let persisted = sync::link(&root)
            .ok()
            .flatten()
            .is_some_and(|link| link.paused);
        steps.check(
            "Pause sync in the Overleaf menu pauses the project, and the status bar, palette and titlebar all say paused",
            settled
                && pause_row.is_some()
                && paused
                && persisted
                && slot_paused
                && palette_resume
                && control_label == t!("Overleaf sync paused"),
            json!({
                "settled": settled, "pause_row": pause_row.is_some(), "paused": paused,
                "persisted": persisted, "slot_paused": slot_paused,
                "palette_resume": palette_resume, "control_label": control_label,
            }),
        );

        self.overleaf_menu_shots(cx, "paused").await?;
        let rows = self.overleaf_menu_rows(cx, t!("Resume sync")).await?;
        let resume_row = rows
            .iter()
            .find(|(label, _)| label.as_str() == t!("Resume sync"))
            .map(|(_, bounds)| *bounds);
        let no_pause_row = !rows
            .iter()
            .any(|(label, _)| label.as_str() == t!("Pause sync"));
        if let Some(row) = resume_row {
            native::send_click(self.native(cx)?, row.center())?;
        }
        let resumed = self
            .wait_for(cx, Duration::from_secs(45), |shell, cx| {
                let bridge = shell.read(cx).overleaf.read(cx);
                !bridge.paused()
                    && bridge.link().is_some()
                    && !bridge.syncing()
                    && bridge.channel() == ChannelStatus::Live
            })
            .await;
        let (slot_label, palette_pause) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let context = shell.command_context(cx);
            (
                shell
                    .active_editor()
                    .map(|editor| SaveSlot::read(editor.read(cx)).label().1.to_string()),
                context.overleaf_linked && !context.overleaf_paused,
            )
        });
        let unpaused = sync::link(&root)
            .ok()
            .flatten()
            .is_some_and(|link| !link.paused);
        steps.check(
            "the paused Overleaf menu offers Resume sync instead of Pause sync, and its click brings live sync back",
            resume_row.is_some()
                && no_pause_row
                && resumed
                && unpaused
                && palette_pause
                && slot_label.as_deref() != Some(t!("Saved, sync paused")),
            json!({
                "rows": rows.iter().map(|(label, _)| label.clone()).collect::<Vec<_>>(),
                "resumed": resumed, "unpaused": unpaused,
                "palette_pause": palette_pause, "slot_label": slot_label,
            }),
        );
        Ok(())
    }

    /// Open the Overleaf menu with a click on its chevron, as the writer
    /// does, and read its rows from the menu that has one labelled `expect`.
    async fn overleaf_menu_rows(
        &self,
        cx: &mut AsyncApp,
        expect: &str,
    ) -> Result<Vec<(String, Bounds<Pixels>)>> {
        let Some(chevron) = lattice_ui::parity::regions()
            .get("overleaf/menu")
            .and_then(|region| region.bounds)
        else {
            return Ok(Vec::new());
        };
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Moved, chevron.center())?;
        // In the title bar's strip, a press sent plainly is AppKit's own.
        native::send_titlebar_click(native, chevron.center())?;
        self.flushed(cx).await;
        let rows: Vec<(String, Bounds<Pixels>)> = cx
            .update(|cx| menu_snapshot(expect, cx))
            .map(|menu| {
                menu.rows
                    .into_iter()
                    .map(|(_, label, bounds)| (label.to_string(), bounds))
                    .collect()
            })
            .unwrap_or_default();
        // Without the row the caller clicks, the menu is closed here, so a
        // failed check leaves no menu open over the steps after it.
        if !rows.iter().any(|(label, _)| label == expect) {
            native::send_key(native, '\u{1b}', false)?;
            self.flushed(cx).await;
        }
        Ok(rows)
    }

    async fn overleaf_menu_row(
        &self,
        cx: &mut AsyncApp,
        label: &str,
    ) -> Result<Option<Bounds<Pixels>>> {
        Ok(self
            .overleaf_menu_rows(cx, label)
            .await?
            .into_iter()
            .find(|(row, _)| row == label)
            .map(|(_, bounds)| bounds))
    }

    /// With `LATTICE_E2E_SHOTS`, the menu open in each look, closed again
    /// with Escape; light English again afterwards.
    async fn overleaf_menu_shots(&self, cx: &mut AsyncApp, state: &str) -> Result<()> {
        if std::env::var_os("LATTICE_E2E_SHOTS").is_none() {
            return Ok(());
        }
        let looks = [
            (Appearance::Light, InterfaceLanguage::En, "en-light"),
            (Appearance::Dark, InterfaceLanguage::En, "en-dark"),
            (Appearance::Light, InterfaceLanguage::ZhCn, "zh-light"),
            (Appearance::Dark, InterfaceLanguage::ZhCn, "zh-dark"),
        ];
        for (appearance, language, look) in looks {
            set_look(cx, appearance, language);
            self.flushed(cx).await;
            let row = if state == "paused" {
                t!("Resume sync")
            } else {
                t!("Pause sync")
            };
            self.overleaf_menu_rows(cx, row).await?;
            self.snapshot(cx, &format!("overleaf-menu-{state}-{look}"))
                .await;
            native::send_key(self.native(cx)?, '\u{1b}', false)?;
            self.flushed(cx).await;
        }
        set_look(cx, Appearance::Light, InterfaceLanguage::En);
        self.flushed(cx).await;
        Ok(())
    }
}

fn set_look(cx: &mut AsyncApp, appearance: Appearance, language: InterfaceLanguage) {
    cx.update(|cx| {
        lattice_ui::LatticeTheme::set_appearance(appearance, cx);
        crate::settings::update_appearance(cx, |a| a.interface_language = language);
    });
}
