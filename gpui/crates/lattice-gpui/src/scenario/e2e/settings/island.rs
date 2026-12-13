//! Settings' AI pages, drawn in a Synara island inside the Settings dialog,
//! through a theme switch and a hibernation.
//!
//! The island lays the theme's ground under its page, whatever the theme was
//! when the page was first opened. The island lives as long as Settings, and
//! once kept the colour of the theme it was made in: opened in light,
//! switched to dark, the page area showed a white pane for as long as the
//! page loaded (about 240 ms) and for a frame after it was left. In light,
//! Settings opens on 模型 (the island is made, or was by an earlier module);
//! in dark the island's ground is the dark palette's panel, the colour
//! Settings' page is drawn on, and not the light one.
//!
//! Left for a page of the app's own, the island hibernates under the open
//! dialog, and the window goes on drawing Settings. The GPUI surface the
//! dialog draws over the page (its close button) sits in the page's view,
//! which hibernation frees, so the window keeps that surface's view alive
//! until it removes it. Freed with the page, the view still got a message,
//! which crashed the app only when its memory had been reused: a build
//! without the kept view can pass this step. Hibernation is shortened to
//! half a second here.
//!
//! The theme, the hibernation delay and Settings are put back after.

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::Result;
use gpui::{App, AsyncApp, Entity};
use lattice_settings::SettingsTab;
use lattice_ui::{ActiveLattice as _, Appearance, LatticeTheme};
use lattice_webview::{Island, IslandState};
use serde_json::json;

use super::super::Steps;
use crate::scenario::Run;

const GROUND: &str =
    "Settings' AI pages lay the dark panel under their page after a switch from light";
const AHEAD: &str = "Settings holds the window composing, builds its AI page ahead once it has stayed open, and the first click on Providers takes that page";
const COLD: &str = "A page that must be built draws Settings' skeleton until it has drawn, and Settings keeps the page for 180 s once hidden";
const HIBERNATE: &str = "Settings' AI page, left for another page, hibernates under the open dialog and the window goes on drawing";

/// How long the page stays hidden before it hibernates, in this module.
const HIBERNATE_AFTER: Duration = Duration::from_millis(500);

impl Run {
    pub(super) async fn settings_island(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let appearance = cx.update(|cx| LatticeTheme::appearance(cx));
        if let Err(error) = self.settings_island_ahead(cx, steps).await {
            steps.check(AHEAD, false, json!({ "error": format!("{error:#}") }));
        }
        if let Err(error) = self.settings_island_ground(cx, steps).await {
            steps.check(GROUND, false, json!({ "error": format!("{error:#}") }));
        }
        if let Err(error) = self.settings_island_hibernate(cx, steps).await {
            steps.check(HIBERNATE, false, json!({ "error": format!("{error:#}") }));
        }
        cx.update(|cx| {
            lattice_webview::set_hibernate_after(None, cx);
            LatticeTheme::set_appearance(appearance, cx);
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.flushed(cx).await;
        Ok(())
    }

    /// Settings' Synara island, once it is made.
    fn settings_synara_island(&self, cx: &App) -> Option<Entity<Island>> {
        let dialog = self.shell.read(cx).settings.clone()?;
        dialog.read(cx).synara_island(cx)
    }

    /// Settings' AI surface, as the window holds it.
    fn settings_surface(&self, cx: &App) -> Entity<crate::agent::SynaraSurface> {
        self.shell.read(cx).agent.settings.clone()
    }

    /// Put Settings' page back to nothing built, Settings closed.
    async fn settings_island_cold(&self, cx: &mut AsyncApp) -> Result<()> {
        cx.update(|cx| {
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.flushed(cx).await;
        cx.update(|cx| {
            if let Some(island) = self.settings_surface(cx).read(cx).island().cloned() {
                island.update(cx, |island, cx| island.hibernate(cx));
            }
        });
        self.flushed(cx).await;
        Ok(())
    }

    async fn settings_island_ahead(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        self.settings_island_cold(cx).await?;
        let handle = self.with_window(cx, |_, window, _| window.window_handle())?;
        let (keeps, built) = cx.update(|cx| {
            let island = self.settings_surface(cx).read(cx).island().cloned();
            (
                island
                    .as_ref()
                    .map(|island| island.read(cx).hibernate_after()),
                island.is_some_and(|island| {
                    matches!(
                        island.read(cx).state(),
                        IslandState::Cold | IslandState::Hibernated
                    )
                }),
            )
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        let anchored = cx.update(|cx| self.shell.read(cx).settings_anchor.is_some());
        let spare_before = cx.update(|cx| has_spare(handle, cx));
        let ahead = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| has_spare(handle, cx))
            .await;
        let taken_before = cx.update(|cx| {
            self.settings_synara_island(cx)
                .map(|island| island.read(cx).stats().prewarmed)
        });
        let clicked = std::time::Instant::now();
        cx.update(|cx| {
            if let Some(dialog) = self.shell.read(cx).settings.clone() {
                dialog.update(cx, |dialog, cx| dialog.open_tab(SettingsTab::Agent, cx));
            }
        });
        let drawn = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                self.settings_surface(cx).read(cx).is_drawn()
            })
            .await;
        let first_draw_ms = clicked.elapsed().as_millis();
        let (taken, spare_left) = cx.update(|cx| {
            (
                self.settings_synara_island(cx)
                    .map(|island| island.read(cx).stats().prewarmed),
                has_spare(handle, cx),
            )
        });
        steps.check(
            AHEAD,
            built
                && anchored
                && !spare_before
                && ahead
                && drawn
                && taken
                    .zip(taken_before)
                    .is_some_and(|(after, before)| after == before + 1)
                && !spare_left,
            json!({
                "page_not_built": built,
                "window_held_composing": anchored,
                "spare_before_wait": spare_before,
                "built_ahead": ahead,
                "drawn_after_click": drawn,
                "first_draw_ms_from_click": first_draw_ms,
                "spares_taken": format!("{taken:?}"),
                "spare_left_over": spare_left,
            }),
        );

        // The same click on a page that must be built.
        self.settings_island_cold(cx).await?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        // Before the page is built ahead.
        cx.update(|cx| lattice_webview::drop_spares("agent/index.html", cx));
        let clicked = std::time::Instant::now();
        cx.update(|cx| {
            if let Some(dialog) = self.shell.read(cx).settings.clone() {
                dialog.update(cx, |dialog, cx| dialog.open_tab(SettingsTab::Agent, cx));
            }
        });
        self.real_time(cx, Duration::from_millis(40), "skeleton before page loads")
            .await;
        let skeleton = cx.update(|cx| {
            let surface = self.settings_surface(cx);
            let surface = surface.read(cx);
            (surface.awaiting_page().is_some(), surface.is_drawn())
        });
        let drawn = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                self.settings_surface(cx).read(cx).is_drawn()
            })
            .await;
        let cold_draw_ms = clicked.elapsed().as_millis();
        let after = cx.update(|cx| self.settings_surface(cx).read(cx).awaiting_page().is_some());
        steps.check(
            COLD,
            skeleton == (true, false) && drawn && !after && keeps == Some(Duration::from_secs(180)),
            json!({
                "skeleton_before_draw": format!("{skeleton:?}"),
                "drawn": drawn,
                "skeleton_after_draw": after,
                "cold_draw_ms_from_click": cold_draw_ms,
                "keeps_hidden_page": format!("{keeps:?}"),
            }),
        );
        Ok(())
    }

    async fn settings_island_ground(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let light = cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Light, cx);
            cx.palette().panel
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Agent), window, cx)
            })
        })?;
        let made = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                self.settings_synara_island(cx).is_some()
            })
            .await;
        let ground = |cx: &App| {
            self.settings_synara_island(cx)
                .and_then(|island| island.read(cx).ground(cx))
        };
        let in_light = cx.update(|cx| ground(cx));

        let (dark, in_dark) = cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Dark, cx);
            (cx.palette().panel, ground(cx))
        });
        steps.check(
            GROUND,
            made && light != dark && in_light == Some(light) && in_dark == Some(dark),
            json!({
                "island_made": made,
                "light_panel": format!("{light:?}"),
                "dark_panel": format!("{dark:?}"),
                "ground_in_light": format!("{in_light:?}"),
                "ground_in_dark": format!("{in_dark:?}"),
            }),
        );
        Ok(())
    }

    async fn settings_island_hibernate(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let state = |cx: &App| {
            self.settings_synara_island(cx)
                .map(|island| island.read(cx).state().clone())
        };
        // Drawn and shown, so the dialog's surface over the page is made.
        let shown = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                state(cx) == Some(IslandState::Ready)
                    && self
                        .shell
                        .read(cx)
                        .settings
                        .as_ref()
                        .is_some_and(|dialog| dialog.read(cx).synara_shown(cx))
            })
            .await;
        cx.update(|cx| {
            lattice_webview::set_hibernate_after(Some(HIBERNATE_AFTER), cx);
            if let Some(dialog) = self.shell.read(cx).settings.clone() {
                dialog.update(cx, |dialog, cx| {
                    dialog.open_tab(SettingsTab::Appearance, cx)
                });
            }
        });
        let hibernated = self
            .wait_for(cx, Duration::from_secs(6), |_, cx| {
                state(cx) == Some(IslandState::Hibernated)
            })
            .await;
        // A surface the composition drops stays up to half a second, and
        // frames go on past that.
        self.real_time(cx, Duration::from_millis(1500), "dropped surface stays up")
            .await;
        let (open, tab) = cx.update(|cx| {
            let dialog = self.shell.read(cx).settings.clone();
            (dialog.is_some(), dialog.map(|dialog| dialog.read(cx).tab()))
        });
        steps.check(
            HIBERNATE,
            shown && hibernated && open && tab == Some(SettingsTab::Appearance),
            json!({
                "page_shown": shown,
                "hibernated": hibernated,
                "settings_open": open,
                "tab": format!("{tab:?}"),
                "state": format!("{:?}", cx.update(|cx| state(cx))),
            }),
        );
        Ok(())
    }
}

/// Whether `window` holds the Synara page built ahead.
fn has_spare(window: gpui::AnyWindowHandle, cx: &App) -> bool {
    lattice_webview::spares_in(window, cx)
        .iter()
        .any(|entry| entry == "agent/index.html")
}
