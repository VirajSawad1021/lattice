//! A tooltip never covers the control it names. GPUI places a tooltip next
//! to the pointer, and the pointer rests on its control, so the Visual
//! button in a `.tex` editor's strip (26px tall) had its lower half hidden
//! by its own tooltip (the user guide's `en-visual` picture shows it).
//!
//! The pointer rests on each half of the Source / Visual switch in turn; the
//! tooltip's card must lie wholly above or below the switch. With
//! `LATTICE_E2E_SHOTS=DIR` (macOS) the window is saved with each tooltip up.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Bounds, Pixels, point};
use serde_json::json;

use super::Steps;
use crate::scenario::Run;

impl Run {
    async fn tooltip_clear(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        lattice_ui::parity::enable();
        let before = self.with_window(cx, |_, window, _| window.viewport_size())?;
        self.open(cx, &root.join("main.tex"), Some(1))?;
        // Wide enough that the strip keeps its tools beside three tabs.
        self.resize_to(cx, 1800., f32::from(before.height)).await?;
        lattice_ui::parity::forget("editor/view-switch");
        self.with_window(cx, |shell, _, cx| shell.update(cx, |_, cx| cx.notify()))?;
        self.frame_after_input(cx).await?;
        self.pause(cx, Duration::from_millis(600)).await;
        let switch = self
            .region(cx, "editor/view-switch")
            .context("the Source / Visual switch is drawn")?;
        for (name, x) in [("source", 0.25_f32), ("visual", 0.75)] {
            lattice_ui::parity::forget("tooltip");
            let at = point(
                switch.left() + switch.size.width * x,
                switch.top() + switch.size.height * 0.3,
            );
            self.hover_at(cx, at).await?;
            self.pause(cx, Duration::from_millis(1200)).await;
            self.frame_after_input(cx).await?;
            let tooltip = lattice_ui::parity::regions()
                .get("tooltip")
                .and_then(|region| region.bounds);
            let clear = tooltip
                .is_some_and(|card| card.bottom() <= switch.top() || card.top() >= switch.bottom());
            steps.check(
                &format!(
                    "the pointer on the switch's {name} half brings up a tooltip that lies wholly above or below the switch"
                ),
                clear,
                json!({ "switch": format!("{switch:?}"), "tooltip": format!("{tooltip:?}") }),
            );
            if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
                let path = Path::new(&dir).join(format!("tooltip-clear-{name}.png"));
                if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
                    log::warn!("could not save {}: {error:#}", path.display());
                }
            }
        }
        // Rest the pointer elsewhere, so the tooltip is gone for the next module.
        self.hover_at(cx, point(switch.left(), switch.bottom() + gpui::px(300.)))
            .await?;
        self.pause(cx, Duration::from_millis(300)).await;
        self.resize_to(cx, f32::from(before.width), f32::from(before.height))
            .await?;
        Ok(())
    }

    fn region(&self, _cx: &mut AsyncApp, name: &str) -> Option<Bounds<Pixels>> {
        lattice_ui::parity::regions()
            .get(name)
            .and_then(|region| region.bounds)
    }
}

/// This file's registration as the e2e module `tooltip_clear` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 36,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-ui/src/components/overlays.rs",
        "gpui/crates/lattice-ui/src/components/view_switch.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/source_chrome.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.tooltip_clear(cx, steps, &fixture.root)),
};
