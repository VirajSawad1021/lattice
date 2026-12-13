//! Settings' own controls under the pointer, end to end: the Open tabs
//! select opens its list where it is drawn, takes the pointer's choice and
//! leaves Settings open, and the MCP host switch, which MCP's page draws in
//! Synara's island under the connections, flips where it is drawn, asks
//! first, shows the socket and the bridge path, and takes the host down
//! again with its socket. The switch's steps read the island's page, which
//! only the macOS scenario does.
//!
//! The presses are native ones, through the window (`native::send_click`), so
//! the route AppKit and the window's overlay view take is the one tested:
//! neither control had a pointer check of its own before this one, which is
//! how a report that a press on them closed the sheet went unanswered.

#![cfg(unix)]

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels, Point, point, px};
use lattice_settings::SettingsTab;
use lattice_ui::components::{MENU_INSET, MENU_OFFSET};
use serde_json::json;

use super::super::Steps;
use crate::scenario::Run;
use crate::settings;

impl Run {
    /// What the parity probes recorded under `name`, once it has drawn.
    async fn settings_region(
        &self,
        cx: &mut AsyncApp,
        name: &'static str,
    ) -> Option<Bounds<Pixels>> {
        let recorded = |_cx: &mut gpui::App| {
            lattice_ui::parity::regions()
                .get(name)
                .and_then(|region| region.bounds)
        };
        if cx.update(recorded).is_some() {
            return cx.update(recorded);
        }
        self.wait_for(cx, Duration::from_secs(5), move |_, cx| {
            recorded(cx).is_some()
        })
        .await;
        cx.update(recorded)
    }

    /// Settings is open, on any page.
    fn settings_shown(shell: &gpui::Entity<crate::shell::Shell>, cx: &gpui::App) -> bool {
        shell.read(cx).settings.is_some()
    }

    /// Whether Settings' Synara page is on screen, while Settings is open.
    #[cfg(target_os = "macos")]
    fn synara_shown(shell: &gpui::Entity<crate::shell::Shell>, cx: &mut AsyncApp) -> Option<bool> {
        cx.update(|cx| {
            let dialog = shell.read(cx).settings.clone()?;
            Some(dialog.read(cx).synara_shown(cx))
        })
    }

    /// The sheet's controls, whatever the steps found: the cap and the MCP
    /// host are put back as they were, the host's socket closed and Settings
    /// shut, so the modules and the quit after this one start from where the
    /// run was.
    pub(super) async fn settings_controls(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let cap_before = cx.update(|cx| settings::get(cx).appearance.max_open_tabs);
        let mcp_before = cx.update(|cx| settings::get(cx).mcp_host);
        let result = self.settings_controls_steps(cx, steps, cap_before).await;
        cx.update(|cx| {
            settings::update_appearance(cx, |appearance| appearance.max_open_tabs = cap_before);
            if settings::get(cx).mcp_host != mcp_before {
                crate::shell::mcp_host::set_enabled(mcp_before, cx);
            }
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.flushed(cx).await;
        if let Err(error) = result {
            steps.check(
                "Settings' own controls take the pointer",
                false,
                json!({ "error": format!("{error:#}") }),
            );
        }
        Ok(())
    }

    async fn settings_controls_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        cap_before: u16,
    ) -> Result<()> {
        lattice_ui::parity::enable();
        lattice_ui::parity::forget("settings/");
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        self.flushed(cx).await;

        // Native presses need the window in front (`input_lock.rs`).
        let _front = self.foreground(cx, "Settings' controls").await?;

        // The Open tabs select: a press on it opens the list where the row
        // draws it, and Settings stays as it was.
        let select = self.settings_region(cx, "settings/select/open-tabs").await;
        let mut opened = None;
        let mut chosen = None;
        if let Some(select) = select {
            self.native_click(cx, select.center()).await?;
            self.flushed(cx).await;
            opened = Some(cx.update(|cx| Self::settings_shown(&self.shell, cx)));
            // The list's second entry ("5 tabs") stands under the trigger: its
            // 4px offset, the surface's own 4px inset, then a 32px row.
            let option = point(
                select.center().x,
                select.bottom() + MENU_OFFSET + MENU_INSET + px(32. + 16.),
            );
            self.native_click(cx, option).await?;
            self.flushed(cx).await;
            chosen = Some(cx.update(|cx| settings::get(cx).appearance.max_open_tabs));
        }
        steps.check(
            "a press on Settings' Open tabs select leaves the sheet open, and its list takes the choice",
            select.is_some() && opened == Some(true) && chosen == Some(5),
            json!({
                "select": format!("{select:?}"),
                "settings_open": opened,
                "max_open_tabs": chosen,
                "cap_before": cap_before,
            }),
        );
        cx.update(|cx| {
            settings::update_appearance(cx, |appearance| appearance.max_open_tabs = cap_before)
        });

        #[cfg(target_os = "macos")]
        self.mcp_host_switch(cx, steps).await?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    async fn mcp_host_switch(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        // Settings › Agent › MCP, the MCP host's section under Synara's
        // connections, drawn in Synara's page: the switch flips where it is
        // drawn, after the app's question, and the session's socket follows
        // it. The switch's step needs a host that is off to turn on, whatever
        // ran before this module.
        cx.update(|cx| {
            if settings::get(cx).mcp_host {
                crate::shell::mcp_host::set_enabled(false, cx);
            }
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Mcp), window, cx)
            })
        })?;
        self.flushed(cx).await;
        lattice_ui::parity::forget("confirm/");
        let switch = self.mcp_section_point(cx, MCP_SWITCH, Some(false)).await;
        let mut asked = None;
        let mut answered = false;
        let mut on: Option<bool> = None;
        let mut socket: Option<std::path::PathBuf> = None;
        let mut covered = None;
        let mut uncovered = None;
        if let Some(switch) = switch {
            self.native_click(cx, switch).await?;
            self.flushed(cx).await;
            // The press asks first: the host is still off, and its question is
            // drawn.
            asked = Some(cx.update(|cx| {
                (
                    Self::settings_shown(&self.shell, cx),
                    settings::get(cx).mcp_host,
                )
            }));
            // Synara's page stands above everything Settings draws, so it
            // steps aside while the question is up, or the card opens under
            // it, and comes back once the question is answered.
            covered = Some(Self::synara_shown(&self.shell, cx));
            if let Some(answer) = self.settings_region(cx, "confirm/answer").await {
                answered = true;
                self.native_click(cx, answer.center()).await?;
            }
            self.wait_for(cx, Duration::from_secs(3), |_, cx| {
                settings::get(cx).mcp_host
            })
            .await;
            self.flushed(cx).await;
            let state = cx.update(|cx| {
                let socket = crate::shell::mcp_host::session(cx).map(|session| session.socket);
                (settings::get(cx).mcp_host, socket)
            });
            on = Some(state.0);
            socket = state.1;
            uncovered = Some(Self::synara_shown(&self.shell, cx));
        }
        let asked_first = asked == Some((true, false));
        let listening = socket.as_ref().is_some_and(|path| path.exists());
        steps.check(
            "MCP's connections page steps aside while the MCP host's question is up, and returns after",
            covered == Some(Some(false)) && uncovered == Some(Some(true)),
            json!({ "shown_while_asking": covered, "shown_after": uncovered }),
        );
        steps.check(
            "a press on Settings' MCP host switch asks first and turns the host on, Settings staying open",
            switch.is_some()
                && asked_first
                && answered
                && on == Some(true)
                && listening,
            json!({
                "settings_open_and_off": asked,
                "asked": answered,
                "mcp_host": on,
                "socket": socket.as_ref().map(|socket| socket.display().to_string()),
                "socket_exists": listening,
            }),
        );

        // The page hears the host is on: the switch reads on, and the
        // socket's row and the bridge path an unlisted agent takes are drawn under it.
        let island = cx.update(|cx| {
            let dialog = self.shell.read(cx).settings.clone()?;
            dialog.read(cx).synara_island(cx)
        });
        let mut shown = serde_json::Value::Null;
        if let Some(island) = &island {
            for _ in 0..20 {
                shown = self.evaluate(cx, island, MCP_ROWS).await;
                if shown["on"] == true {
                    break;
                }
                self.real_time(cx, Duration::from_millis(150), "poll for island rows")
                    .await;
            }
        }
        // A writer pastes the path as shown, so it has to lead to the bridge
        // beside the app: the link is only repointed at launch, and Connect
        // refuses when it is missing or points nowhere.
        let shown_path = shown["bridge"].as_str().map(str::to_owned);
        let named = shown_path
            .as_deref()
            .is_some_and(|text| text.ends_with("/bin/lattice-mcp-bridge"));
        let resolved = shown_path
            .as_deref()
            .and_then(|text| std::fs::canonicalize(text).ok());
        let beside_app = std::env::current_exe()?.with_file_name("lattice-mcp-bridge");
        let leads_there = resolved.is_some() && resolved == std::fs::canonicalize(&beside_app).ok();
        steps.check(
            "once the MCP host is on, its section shows the switch on, the socket and a bridge path that leads to the bridge beside the app",
            shown["on"] == true && shown["socket"] == true && named && leads_there,
            json!({
                "section": shown,
                "socket": socket.map(|socket| socket.display().to_string()),
                "resolved": resolved.map(|path| path.display().to_string()),
                "beside_app": beside_app.display().to_string(),
                "leads_there": leads_there,
            }),
        );

        // Off again, from the switch, and the socket goes with it.
        let switch = self.mcp_section_point(cx, MCP_SWITCH, Some(true)).await;
        if let Some(switch) = switch {
            self.native_click(cx, switch).await?;
        }
        let off = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                !settings::get(cx).mcp_host
            })
            .await;
        self.flushed(cx).await;
        let after = cx.update(|cx| {
            json!({
                "enabled": settings::get(cx).mcp_host,
                "socket": crate::shell::mcp_host::session(cx).is_some(),
                "settings_open": Self::settings_shown(&self.shell, cx),
            })
        });
        steps.check(
            "a press on the switch again turns the MCP host off and closes its socket",
            // The host was on before this press, so the switch is what turned
            // it off rather than a host that never came up.
            on == Some(true)
                && switch.is_some()
                && off
                && after["enabled"] == false
                && after["socket"] == false
                && after["settings_open"] == true,
            json!({ "was_on": on, "after": after }),
        );
        Ok(())
    }

    /// The centre of what `selector` finds in MCP's host section, in the
    /// window, once the page has scrolled it to its middle as a writer
    /// scrolls to it. With `checked`, only once a switch reads that way: the
    /// page hears the host's state a moment after it changes. The section
    /// draws once the page above it has, so this waits for it.
    ///
    /// It also waits for the agents the app looks for when the page first
    /// draws: their rows stand above the switch, so on a Mac with agents
    /// installed a point read while the list is still looking ends up on an
    /// agent's Connect once they arrive, and a Connect turns the host on
    /// without the question. The point is only given while it hits the
    /// element itself, for any other row that moves it.
    #[cfg(target_os = "macos")]
    async fn mcp_section_point(
        &self,
        cx: &mut AsyncApp,
        selector: &str,
        checked: Option<bool>,
    ) -> Option<Point<Pixels>> {
        let checked = match checked {
            Some(checked) => format!("'{checked}'"),
            None => "null".into(),
        };
        let script = format!(
            "(() => {{ if (document.querySelector('[data-setting=\"mcp-agents\"][aria-busy=\"true\"]')) \
               return JSON.stringify(null); \
             const element = document.querySelector({selector:?}); \
             if (!element || ({checked} !== null && element.getAttribute('aria-checked') !== {checked})) \
               return JSON.stringify(null); \
             element.scrollIntoView({{ block: 'center', behavior: 'instant' }}); \
             const box = element.getBoundingClientRect(); \
             const x = box.x + box.width / 2; \
             const y = box.y + box.height / 2; \
             const hit = document.elementFromPoint(x, y); \
             if (!hit || !element.contains(hit)) return JSON.stringify(null); \
             return JSON.stringify({{ x, y }}); }})()"
        );
        for _ in 0..120 {
            let island = cx.update(|cx| {
                let dialog = self.shell.read(cx).settings.clone()?;
                dialog.read(cx).synara_island(cx)
            });
            if let Some(island) = island
                && !self.evaluate(cx, &island, &script).await.is_null()
            {
                // Read again once the scroll has drawn.
                self.flushed(cx).await;
                let at = self.evaluate(cx, &island, &script).await;
                if let (Some(x), Some(y)) = (at["x"].as_f64(), at["y"].as_f64()) {
                    let (origin, zoom) = cx.update(|cx| {
                        let island = island.read(cx);
                        (
                            island.bounds(cx).map(|bounds| bounds.origin),
                            island.page_zoom(),
                        )
                    });
                    let origin = origin?;
                    return Some(point(
                        origin.x + px((x * zoom) as f32),
                        origin.y + px((y * zoom) as f32),
                    ));
                }
            }
            self.real_time(cx, Duration::from_millis(250), "retry finding island point")
                .await;
        }
        None
    }
}

/// The MCP host's switch in its section of Synara's page.
#[cfg(target_os = "macos")]
const MCP_SWITCH: &str = "[data-setting=\"mcp-host\"] [role=\"switch\"]";

/// What MCP's host section shows of the host.
#[cfg(target_os = "macos")]
const MCP_ROWS: &str = "(() => { \
     const switchElement = document.querySelector('[data-setting=\"mcp-host\"] [role=\"switch\"]'); \
     const bridge = document.querySelector('[data-setting=\"mcp-other-agent\"] .mcp-host-command'); \
     return JSON.stringify({ \
       on: switchElement ? switchElement.getAttribute('aria-checked') === 'true' : null, \
       socket: !!document.querySelector('[data-setting=\"mcp-socket\"]'), \
       bridge: bridge ? bridge.textContent : null }); })()";
