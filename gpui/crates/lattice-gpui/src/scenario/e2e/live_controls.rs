//! Settings' live controls, end to end: the interface size (⌘= / ⌘−
//! / ⌘0 with native keys, the window's layout and scale, the size pill and
//! Settings' own change) and interface sounds (a build the writer asked for
//! is heard).

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::{super::Run, Steps};
use crate::{settings, sounds};

impl Run {
    pub(super) async fn live_controls(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let before = cx.update(|cx| settings::get(cx).clone());
        self.interface_size(cx, steps).await?;
        self.interface_sounds(cx, steps).await?;
        cx.update(|cx| settings::update(cx, |settings| *settings = before));
        Ok(())
    }

    /// The window's zoom, viewport width and scale factor now.
    fn zoom_state(&self, cx: &mut AsyncApp) -> Result<(f32, f32, f32)> {
        self.with_window(cx, |_, window, _| {
            (
                window.interface_zoom(),
                f32::from(window.viewport_size().width),
                window.scale_factor(),
            )
        })
    }

    pub(super) async fn wait_for_zoom(&self, cx: &mut AsyncApp, zoom: f32) -> bool {
        for _ in 0..60 {
            if self
                .zoom_state(cx)
                .is_ok_and(|(now, _, _)| (now - zoom).abs() < 1e-3)
            {
                return true;
            }
            self.real_time(cx, Duration::from_millis(50), "zoom poll tick")
                .await;
        }
        false
    }

    async fn interface_size(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        cx.update(|cx| settings::update_appearance(cx, |a| a.interface_scale = 1.));
        self.wait_for_zoom(cx, 1.).await;
        let (_, width, scale) = self.zoom_state(cx)?;

        // ⌘= steps up: the window lays out in 1/1.1 of its width, drawn at
        // 1.1 times the scale, and the size pill comes up.
        self.press(cx, '=', true).await?;
        let zoomed = self.wait_for_zoom(cx, 1.1).await;
        let (zoom, zoomed_width, zoomed_scale) = self.zoom_state(cx)?;
        let pill = cx.update(|cx| self.shell.read(cx).zoom_hud().read(cx).is_shown());
        let stored = cx.update(|cx| settings::get(cx).appearance.interface_scale);
        steps.check(
            "⌘= makes the interface larger: the window reflows at 110% and the size pill shows",
            zoomed
                && (stored - 1.1).abs() < 1e-3
                && (zoomed_width * 1.1 - width).abs() < 1.
                && (zoomed_scale - scale * 1.1).abs() < 1e-3
                && pill,
            json!({
                "zoom": zoom, "stored": stored, "width": [width, zoomed_width],
                "scale": [scale, zoomed_scale], "pill": pill,
            }),
        );

        // ⌘− past the smallest size holds at 90%.
        for _ in 0..3 {
            self.press(cx, '-', true).await?;
        }
        let smallest = self.wait_for_zoom(cx, 0.9).await;
        // The pill goes 1.6 s after the last change.
        self.real_time(cx, Duration::from_millis(2200), "zoom pill timeout")
            .await;
        let pill_gone = cx.update(|cx| !self.shell.read(cx).zoom_hud().read(cx).is_shown());
        steps.check(
            "⌘− steps down and holds at 90%, and the size pill goes after a moment",
            smallest && pill_gone,
            json!({ "smallest": smallest, "pill_gone": pill_gone }),
        );

        // Settings changes the size without the pill; ⌘0 resets it.
        cx.update(|cx| settings::update_appearance(cx, |a| a.interface_scale = 1.35));
        let from_settings = self.wait_for_zoom(cx, 1.35).await;
        let quiet = cx.update(|cx| !self.shell.read(cx).zoom_hud().read(cx).is_shown());
        self.press(cx, '0', true).await?;
        let reset = self.wait_for_zoom(cx, 1.).await;
        let (_, reset_width, _) = self.zoom_state(cx)?;
        steps.check(
            "Settings sets the size without the pill, and ⌘0 brings the interface back to 100%",
            from_settings && quiet && reset && (reset_width - width).abs() < 0.5,
            json!({
                "from_settings": from_settings, "quiet": quiet, "reset": reset,
                "width": reset_width,
            }),
        );
        Ok(())
    }

    fn played(&self, cx: &mut AsyncApp) -> Vec<(sounds::Cue, f32)> {
        cx.update(|cx| {
            cx.try_global::<sounds::Played>()
                .map(|played| played.0.clone())
                .unwrap_or_default()
        })
    }

    async fn interface_sounds(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        cx.update(|cx| {
            cx.set_global(sounds::Played::default());
            settings::update_appearance(cx, |a| a.interface_sounds = true)
        });
        let (succeeded, _) = self.build(cx).await?;
        // The cue comes as the build's last pass ends.
        self.real_time(cx, Duration::from_millis(200), "build cue sound delay")
            .await;
        let heard = self.played(cx);
        let expected = if succeeded {
            sounds::Cue::Success
        } else {
            sounds::Cue::Error
        };
        steps.check(
            "a build the writer asked for ends in its interface sound",
            heard.len() == 1 && heard[0].0 == expected && heard[0].1 > 0.05,
            json!({ "succeeded": succeeded, "heard": format!("{heard:?}") }),
        );

        Ok(())
    }
}

/// This file's registration as the e2e module `live_controls` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 70,
    needs: &[],
    setup: true,
    covers: &[],
    run: |run, cx, steps, _| Box::pin(run.live_controls(cx, steps)),
};
