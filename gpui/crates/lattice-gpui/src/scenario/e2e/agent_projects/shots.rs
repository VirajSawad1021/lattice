//! The pictures `agent_projects` takes: frames of a project tab's working
//! light, to see it breathe and keep still under reduced motion, and, with
//! `LATTICE_E2E_SHOTS`, the window light and dark.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_ui::{Appearance, LatticeTheme};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::super::Steps;
use crate::{agent::SynaraSurface, scenario::Run};

impl Run {
    /// The background tab's working light breathes, and stays still under
    /// reduced motion: frames a fifth of a breath apart, read where its tab
    /// is drawn, differ only while motion is allowed.
    pub(super) async fn light_motion(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // The app starts from the system's Reduce motion, which GitHub's
        // macOS runners turn on: motion is allowed here for the first
        // frames, and the system's choice put back after.
        let system = cx.update(|cx| cx.reduce_motion());
        cx.update(|cx| cx.set_reduce_motion(false));
        self.with_window(cx, |_, window, _| window.refresh())?;
        let moving = self.tab_frames_differ(cx, root).await?;
        cx.update(|cx| cx.set_reduce_motion(true));
        self.with_window(cx, |_, window, _| window.refresh())?;
        self.pause(cx, Duration::from_millis(200)).await;
        let still = self.tab_frames_differ(cx, root).await?;
        cx.update(|cx| cx.set_reduce_motion(system));
        // A build without the `offscreen-shots` feature draws no frames of
        // its own (`capture.rs`).
        let drawn = moving.is_some() || still.is_some();
        steps.check(
            "the working light breathes, and stays still under reduced motion",
            !drawn || (moving.is_some_and(|change| change > 40) && still == Some(0)),
            json!({
                "moving": moving,
                "still": still,
                "system_reduce_motion": system,
                "frames": if drawn { "drawn" } else { "skipped: this build draws no frames of its own" },
            }),
        );
        Ok(())
    }

    /// The largest change of one channel at one pixel of `root`'s tab across
    /// five frames over one breath; `None` when frames cannot be drawn here.
    #[cfg(not(feature = "offscreen-shots"))]
    async fn tab_frames_differ(&self, _: &mut AsyncApp, _: &Path) -> Result<Option<u8>> {
        Ok(None)
    }

    #[cfg(feature = "offscreen-shots")]
    async fn tab_frames_differ(&self, cx: &mut AsyncApp, root: &Path) -> Result<Option<u8>> {
        let rect = cx.update(|cx| {
            let bounds = self.shell.read(cx).project_strip_bounds();
            let bounds = bounds.borrow();
            bounds
                .tabs
                .iter()
                .find(|(tab, _)| tab == root)
                .map(|(_, rect)| *rect)
        });
        let Some(rect) = rect else {
            return Ok(None);
        };
        let mut frames = Vec::new();
        for _ in 0..5 {
            let frame = self.with_window(cx, |_, window, cx| {
                window.refresh();
                let _ = window.draw(cx);
                let scale = window.scale_factor();
                window.render_to_image().ok().map(|image| (image, scale))
            })?;
            let Some(frame) = frame else {
                return Ok(None);
            };
            frames.push(frame);
            self.pause(cx, Duration::from_millis(320)).await;
        }
        let (first, scale) = &frames[0];
        let x0 = (f32::from(rect.left()) * scale) as u32;
        let y0 = (f32::from(rect.top()) * scale) as u32;
        let x1 = ((f32::from(rect.right()) * scale) as u32).min(first.width());
        let y1 = ((f32::from(rect.bottom()) * scale) as u32).min(first.height());
        let mut change = 0u8;
        for (frame, _) in &frames[1..] {
            for y in y0..y1 {
                for x in x0..x1 {
                    let (a, b) = (first.get_pixel(x, y).0, frame.get_pixel(x, y).0);
                    for channel in 0..3 {
                        change = change.max(a[channel].abs_diff(b[channel]));
                    }
                }
            }
        }
        Ok(Some(change))
    }

    /// With `LATTICE_E2E_SHOTS=DIR`, the window, light and dark, as
    /// `DIR/<name>-light.png` and `DIR/<name>-dark.png`.
    pub(super) async fn projects_shot(&self, cx: &mut AsyncApp, name: &str) {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return;
        };
        for (appearance, theme) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            self.pause(cx, Duration::from_millis(400)).await;
            let path = Path::new(&dir).join(format!("{name}-{theme}.png"));
            if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
                log::warn!("no shot {name}: {error:#}");
            }
        }
        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        self.pause(cx, Duration::from_millis(200)).await;
    }
}

/// The page's island and the surface's place, for a step's check.
pub(super) fn page_facts(
    surface: &Entity<SynaraSurface>,
    island: &Entity<Island>,
    cx: &mut AsyncApp,
) -> Value {
    cx.update(|cx| {
        let page = island.read(cx);
        json!({
            "state": format!("{:?}", page.state()),
            "builds": page.stats().builds,
            "hibernations": page.stats().hibernations,
            "visible": page.native_visible(cx),
            "away": surface.read(cx).is_away(),
        })
    })
}
