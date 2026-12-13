//! Settings' pages beyond Appearance and Editor & builds, end to end: every
//! section the Tauri app's Settings lists is in the GPUI app's too, in its
//! order, and each draws its page. Providers, MCP, Skills and Usage & limits
//! share Synara's one settings surface, switched to the section asked for,
//! MCP's with the app's own MCP host section in it;
//! Model endpoint, Environment and Literature services draw their rows, and
//! Settings search finds the pages and reveals their rows. Acknowledgements lists the shipped
//! notices and opens them in a sheet over Settings, which Escape closes
//! before Settings.

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{Choice as _, SettingsTab};
use serde_json::json;

use super::super::Steps;
use crate::scenario::Run;
use crate::settings;

/// Each page, the row it must draw, and for Synara's pages the section.
const PAGES: &[(SettingsTab, Option<&str>, Option<&str>)] = &[
    (SettingsTab::Agent, None, Some("providers")),
    // The MCP host's section is drawn in Synara's page, under the
    // connections (`settings_mcp_section`).
    (SettingsTab::Mcp, None, Some("integrations")),
    (SettingsTab::Api, None, Some("skills")),
    (SettingsTab::Usage, None, Some("usage")),
    (SettingsTab::Archived, None, Some("archived")),
    (
        SettingsTab::ModelEndpoint,
        Some("model-endpoint-address"),
        None,
    ),
    (SettingsTab::Environment, Some("agent-restart"), None),
    (SettingsTab::Literature, Some("literature-email"), None),
    (SettingsTab::Editor, Some("auto-build"), None),
    (SettingsTab::Acknowledgements, None, None),
];

impl Run {
    pub(super) async fn settings_pages(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let before = cx.update(|cx| settings::get(cx).clone());
        #[cfg(target_os = "macos")]
        self.close_over_synara_pages(cx, steps).await?;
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
        if !opened {
            steps.check("Settings opens for its other pages", false, json!({}));
            return Ok(());
        }
        let dialog = cx.update(|cx| self.shell.read(cx).settings.clone());
        let Some(dialog) = dialog else {
            return Ok(());
        };

        let mut drawn = Vec::new();
        let mut all = true;
        for (tab, row, section) in PAGES {
            cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_tab(*tab, cx)));
            self.flushed(cx).await;
            // MCP's page is captured with the host on, which is the state
            // that shows the socket and the command a writer copies under the
            // connections (`LATTICE_E2E_SHOTS=DIR`, the same shots as the
            // Synara pages').
            if *tab == SettingsTab::Mcp
                && let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS")
            {
                #[cfg(unix)]
                cx.update(|cx| crate::shell::mcp_host::set_enabled(true, cx));
                self.flushed(cx).await;
                std::fs::create_dir_all(&dir)?;
                let out = std::path::Path::new(&dir)
                    .join("settings-mcp-host.png")
                    .display()
                    .to_string();
                self.capture(cx, &out).await?;
                #[cfg(unix)]
                cx.update(|cx| crate::shell::mcp_host::set_enabled(false, cx));
                self.flushed(cx).await;
            }
            let (shown, rows, synara) = cx.update(|cx| {
                let dialog = dialog.read(cx);
                (dialog.tab(), dialog.drawn_rows(), dialog.synara_section(cx))
            });
            let ok = shown == *tab
                && row.is_none_or(|row| rows.contains(&row))
                && section.is_none_or(|section| synara == section);
            all &= ok;
            drawn.push(json!({
                "tab": tab.tag(), "shown": shown.tag(), "ok": ok,
                "section": synara, "rows": rows.len(),
            }));
        }
        steps.check(
            "every Settings section the Tauri app lists draws its page, Synara's five on one surface",
            all,
            json!({ "pages": drawn }),
        );

        // A link to the MCP host's old page opens MCP's, with its section.
        cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_tab(SettingsTab::McpHost, cx)));
        self.flushed(cx).await;
        let (shown, synara) = cx.update(|cx| {
            let dialog = dialog.read(cx);
            (dialog.tab(), dialog.synara_section(cx))
        });
        #[cfg(target_os = "macos")]
        let section = self.settings_mcp_section(cx, &dialog).await;
        #[cfg(not(target_os = "macos"))]
        let section = json!({ "drawn": true });
        steps.check(
            "a link to the MCP host's old page opens MCP's, its section under the connections",
            shown == SettingsTab::Mcp && synara == "integrations" && section["drawn"] == true,
            json!({ "shown": shown.tag(), "section": synara, "host_section": section }),
        );

        // Search finds the new pages and reveals their rows.
        let mut found = Vec::new();
        let mut searched = true;
        for (query, tab, row) in [
            ("mcp", SettingsTab::Mcp, None),
            ("https_proxy", SettingsTab::Environment, None),
            (
                "crossref",
                SettingsTab::Literature,
                Some("literature-email"),
            ),
            ("automatic build", SettingsTab::Editor, Some("auto-build")),
        ] {
            let result = cx.update(|cx| {
                let dialog = dialog.read(cx);
                let entries = settings::search::entries(dialog.has_project(), None);
                settings::search::search(&entries, query).into_iter().next()
            });
            let ok = result
                .as_ref()
                .is_some_and(|entry| entry.tab == tab && entry.id == row);
            if let Some(entry) = result.clone() {
                cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_entry(entry, cx)));
                self.flushed(cx).await;
            }
            let revealed = cx.update(|cx| dialog.read(cx).revealed_row());
            let ok = ok && revealed == row;
            searched &= ok;
            found.push(json!({ "query": query, "ok": ok, "revealed": revealed }));
        }
        // The MCP host's switch is Synara's page's to reveal: the page
        // scrolls to it and washes it, as the dialog does its own rows.
        let result = cx.update(|cx| {
            let entries = settings::search::entries(dialog.read(cx).has_project(), None);
            settings::search::search(&entries, "bridge")
                .into_iter()
                .next()
        });
        let ok = result
            .as_ref()
            .is_some_and(|entry| entry.tab == SettingsTab::Mcp && entry.id == Some("mcp-host"));
        if let Some(entry) = result {
            cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_entry(entry, cx)));
        }
        #[cfg(target_os = "macos")]
        let section = self.settings_mcp_section(cx, &dialog).await;
        #[cfg(not(target_os = "macos"))]
        let section = json!({ "revealed": true, "inView": true });
        searched &= ok && section["revealed"] == true && section["inView"] == true;
        found.push(json!({ "query": "bridge", "ok": ok, "section": section }));
        steps.check(
            "Settings search finds the agent, integration and build pages and reveals their rows",
            searched,
            json!({ "found": found }),
        );

        // Acknowledgements opens the notices in a sheet; Escape closes it
        // and leaves Settings open.
        cx.update(|cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.open_tab(SettingsTab::Acknowledgements, cx)
            })
        });
        self.flushed(cx).await;
        self.with_window(cx, |_, window, cx| {
            dialog.update(cx, |dialog, cx| dialog.open_notices(window, cx))
        })?;
        let sheet = self
            .wait_for(cx, Duration::from_secs(2), |_, cx| {
                dialog.read(cx).sheet_open(cx)
            })
            .await;
        // Escape is a native key, which reaches only the key window.
        let front = self.foreground(cx, "settings pages' sheet").await?;
        self.press(cx, '\u{1b}', false).await?;
        drop(front);
        let closed = self
            .wait_for(cx, Duration::from_secs(2), |_, cx| {
                !dialog.read(cx).sheet_open(cx)
            })
            .await;
        let settings_open = cx.update(|cx| self.shell.read(cx).settings.is_some());
        steps.check(
            "Acknowledgements opens the third-party notices over Settings, and Escape closes them first",
            sheet && closed && settings_open,
            json!({ "sheet": sheet, "closed": closed, "settings_open": settings_open }),
        );

        // Put everything back.
        cx.update(|cx| {
            settings::update(cx, |s| {
                s.settings_tab = before.settings_tab;
            })
        });
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.close_settings(cx))
        })?;
        self.flushed(cx).await;
        Ok(())
    }

    /// MCP's host section as Synara's page draws it: drawn, its switch
    /// washed by a search's reveal, and the switch in the page's view.
    /// Waits for the page, which draws the section once the page above it
    /// has.
    #[cfg(target_os = "macos")]
    async fn settings_mcp_section(
        &self,
        cx: &mut AsyncApp,
        dialog: &gpui::Entity<settings::SettingsDialog>,
    ) -> serde_json::Value {
        const SECTION: &str = "(() => { \
             const row = document.querySelector('[data-setting=\"mcp-host\"]'); \
             const viewport = document.querySelector('[data-slot=\"scroll-area-viewport\"]'); \
             if (!row || !viewport) return JSON.stringify({ drawn: false }); \
             const box = row.getBoundingClientRect(); const view = viewport.getBoundingClientRect(); \
             return JSON.stringify({ drawn: true, revealed: row.hasAttribute('data-setting-revealed'), \
               inView: box.top >= view.top - 1 && box.bottom <= view.bottom + 1 }); })()";
        let mut section = json!({ "drawn": false });
        for _ in 0..80 {
            if let Some(island) = cx.update(|cx| dialog.read(cx).synara_island(cx)) {
                section = self.evaluate(cx, &island, SECTION).await;
                // A reveal scrolls smoothly; the row is read once it has
                // arrived and been washed. Without a runtime the section
                // sits under the page's short loading surface, in view
                // before the reveal has run.
                if section["drawn"] == true
                    && section["revealed"] == true
                    && section["inView"] == true
                {
                    break;
                }
            }
            self.real_time(
                cx,
                Duration::from_millis(250),
                "poll the settings page again",
            )
            .await;
        }
        section
    }

    /// Settings' close button over Synara's Models and MCP pages: the page
    /// is a native view above everything the dialog draws, and the button is
    /// drawn on a surface above it (lattice-webview's `OverIsland`). Once the
    /// page is on screen (AppKit finds it in the middle of the page), AppKit's
    /// hit test at the button finds no page, as a press there would, and a
    /// native click on the button closes Settings. With
    /// `LATTICE_E2E_SHOTS=DIR` each page is saved as it was clicked.
    #[cfg(target_os = "macos")]
    async fn close_over_synara_pages(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        use crate::native;
        for (tab, name) in [(SettingsTab::Agent, "Models"), (SettingsTab::Mcp, "MCP")] {
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.open_settings(Some(tab), window, cx))
            })?;
            let native = self.native(cx)?;
            let mut shown = false;
            for _ in 0..80 {
                let page = cx.update(|cx| {
                    let dialog = self.shell.read(cx).settings.clone()?;
                    let island = dialog.read(cx).synara_island(cx)?;
                    island.read(cx).bounds(cx)
                });
                if page.is_some_and(|page| native::hits_web_page(native, page.center())) {
                    shown = true;
                    break;
                }
                self.real_time(
                    cx,
                    Duration::from_millis(250),
                    "poll the settings page again",
                )
                .await;
            }
            // The dialog's rise ends.
            self.settled(cx, |cx| {
                let dialog = self.shell.read(cx).settings.clone()?;
                Some(dialog.read(cx).close_button_bounds())
            })
            .await;
            let close = cx.update(|cx| {
                let dialog = self.shell.read(cx).settings.clone()?;
                Some(dialog.read(cx).close_button_bounds()).filter(|close| !close.is_empty())
            });
            let Some(close) = close else {
                steps.check(
                    &format!("Settings › {name}: the close button is drawn"),
                    false,
                    json!({ "shown": shown }),
                );
                continue;
            };
            let center = close.center();
            // A press on the page would activate the app.
            let front = self
                .foreground(cx, "Settings' close over Synara's page")
                .await?;
            let page_hit = native::hits_web_page(native, center);
            if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
                let number = native::window_number(native);
                native::order_front(native);
                self.flushed(cx).await;
                let out = std::path::Path::new(&dir)
                    .join(format!("settings-close-{}.png", name.to_lowercase()));
                std::process::Command::new("screencapture")
                    .args(["-x", "-o", &format!("-l{number}")])
                    .arg(&out)
                    .status()
                    .ok();
            }
            // The pointer comes to the button first, as a hand brings it.
            native::send_mouse(native, native::Mouse::Moved, center)?;
            self.flushed(cx).await;
            native::send_click(native, center)?;
            let closed = self
                .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                    shell.read(cx).settings.is_none()
                })
                .await;
            drop(front);
            steps.check(
                &format!(
                    "Settings › {name}: the close button stands above Synara's page and closes Settings"
                ),
                shown && !page_hit && closed,
                json!({ "shown": shown, "page_hit": page_hit, "closed": closed }),
            );
            if !closed {
                self.with_window(cx, |shell, _, cx| {
                    shell.update(cx, |shell, cx| shell.close_settings(cx))
                })?;
                self.flushed(cx).await;
            }
        }
        Ok(())
    }
}
