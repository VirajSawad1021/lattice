//! Plugin panels and title bar buttons (docs/plugins.md, "Panels"), end to
//! end: a folder plugin's panel opens from its title bar button into a webview
//! island served from its own folder, reads app data through the broker only
//! when its manifest declares it and the writer granted it, cannot reach an
//! origin it was not granted, shows a placeholder (never touching the window)
//! when its page throws or is missing, and its button hides and comes back
//! through the interface config. A project that carries its own manifest adds
//! nothing.
//!
//! It also holds what was the module `agent_panels` (the Agent's panels are
//! plugin panels), run after the plugin steps.

#![cfg(target_os = "macos")]

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::interface::{Actor, Setting, hide_target, plugin_button_id};
use serde_json::{Value, json};

use super::{Fixture, Steps};
use crate::{plugin_panel::PluginPanel, scenario::Run};

mod agent_panels;

const OK_ID: &str = "dev.lattice.e2e-panel-ok";
const BAD_ID: &str = "dev.lattice.e2e-panel-bad";
const DEAD_ID: &str = "dev.lattice.e2e-panel-dead";
const NET_ID: &str = "dev.lattice.e2e-panel-net";

/// The window's width for these steps, in logical pixels: twice the
/// runners' 1024, where each of the seven columns has room for its page.
const PANELS_WINDOW_WIDTH: f32 = 2048.;

/// A panel that asks for the build state it declared, for the project it did
/// not declare, and for an origin it was not granted.
const OK_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>ok</title>
<body style="background:var(--panel)"><div id="s">waiting</div>
<script>
window.__r = { build: null, context: null, fetch: null, own: null, escapes: [] };
lattice.subscribe("app.build-status", (v, e) => { window.__r.build = e ? { error: e.code } : v; });
lattice.read("project.context").then(v => { window.__r.context = { ok: true }; })
  .catch(e => { window.__r.context = { error: e.code }; });
fetch("http://127.0.0.1:__PORT__/").then(() => { window.__r.fetch = "reached"; })
  .catch(() => { window.__r.fetch = "blocked"; });
// The folder's own page is served (a positive control); a way out of the
// folder is not, however the path is spelled. The folder is served under a
// path of its own (this page is its panel/index.html), and a URL's dot
// segments, plain or as %2e, are resolved before the request leaves, so
// only an encoded slash carries a ".." to the server.
fetch("index.html").then(r => { window.__r.own = r.ok; }).catch(() => { window.__r.own = false; });
const folder = new URL("..", location.href).pathname;
window.__r.escapes = [];
for (const path of [folder + "..%2foutside.txt", folder + "panel/..%2f..%2foutside.txt", folder + "%2e%2e%2foutside.txt"]) {
  fetch(path).then(r => window.__r.escapes.push(r.ok ? "reached" : "refused"))
    .catch(() => window.__r.escapes.push("refused"));
}
</script>"#;

const BAD_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><body>
<script>throw new Error("this page is broken");</script>"#;

/// A loopback server that answers every request `200` with the header that
/// lets a page read it, and counts the requests: a page that reads it was
/// allowed to connect, and one that was not leaves the count at zero.
fn loopback() -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            );
        }
    });
    (port, hits)
}

impl Run {
    fn panel_plugin(&self, folder: &str, manifest: &str, page: &str) -> Result<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let dir = home.join("bench-plugins").join(folder);
        std::fs::create_dir_all(dir.join("panel"))?;
        std::fs::write(dir.join("lattice-plugin.toml"), manifest)?;
        std::fs::write(home.join("bench-plugins").join("outside.txt"), "outside")?;
        std::fs::write(dir.join("panel/index.html"), page)?;
        Ok(dir)
    }

    fn manifest(id: &str, permissions: &str) -> String {
        format!(
            r#"schema = 1
id = "{id}"
name = "E2E panel"
version = "0.1.0"
api = 2
license = "MIT"
description = "A panel the scenario installs."
runtime = "none"

[permissions]
{permissions}

[[panels]]
id = "main"
title = "E2E panel"
icon = "gauge"
entry = "panel/index.html"
place = "right"

[[titlebar]]
id = "open"
icon = "gauge"
tooltip = "E2E panel"
opens = "main"
"#
        )
    }

    /// The plugin panel's view in the layout, as the shell holds it.
    fn plugin_panel_entity(
        &self,
        cx: &mut AsyncApp,
        plugin: &str,
    ) -> Option<gpui::Entity<PluginPanel>> {
        let id = crate::plugin_panel::view_id(plugin, "main");
        cx.update(|cx| {
            self.shell
                .read(cx)
                .panel_of_view(&id)
                .and_then(|panel| panel.view().downcast::<PluginPanel>().ok())
        })
    }

    async fn open_panel(&self, cx: &mut AsyncApp, plugin: &str) -> Result<()> {
        let view_id = crate::plugin_panel::view_id(plugin, "main");
        let plugin = plugin.to_string();
        self.with_window(cx, move |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.show_plugin_panel(&plugin, "main", window, cx)
            })
        })?;
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell
                .read(cx)
                .panel_of_view(&view_id)
                .and_then(|panel| panel.view().downcast::<PluginPanel>().ok())
                .is_some_and(|panel| {
                    let panel = panel.read(cx);
                    panel.island().is_some() || panel.is_failed()
                })
        })
        .await;
        Ok(())
    }

    async fn panel_result(&self, cx: &mut AsyncApp, plugin: &str) -> Value {
        for _ in 0..40 {
            if let Some(panel) = self.plugin_panel_entity(cx, plugin) {
                if let Some(island) = cx.update(|cx| panel.read(cx).island().cloned()) {
                    let value = self
                        .evaluate(cx, &island, "JSON.stringify(window.__r || null)")
                        .await;
                    let settled = value.get("build").is_some_and(|b| !b.is_null())
                        && value.get("context").is_some_and(|b| !b.is_null())
                        && value.get("fetch").is_some_and(|b| !b.is_null())
                        && value.get("own").is_some_and(|b| !b.is_null())
                        && value["escapes"].as_array().is_some_and(|a| a.len() == 3);
                    if settled {
                        return value;
                    }
                }
            }
            self.real_time(cx, Duration::from_millis(250), "poll for panel result")
                .await;
        }
        Value::Null
    }

    async fn plugin_panels(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        fixture: &Fixture,
    ) -> Result<()> {
        // Each panel opened here takes a column of its own beside the files,
        // the documents and the PDF. A column under 160 px shows only its
        // icon and runs no page (trellis's `FRAME_ONLY`), which the four
        // plugin columns are in a 1024 px window (GitHub's macOS runners), so
        // the steps run in a window wide enough for all of them.
        let window_was = self.with_window(cx, |_, window, _| window.viewport_size())?;
        self.resize_to(
            cx,
            f32::from(window_was.width).max(PANELS_WINDOW_WIDTH),
            f32::from(window_was.height),
        )
        .await?;
        let result = self.plugin_panel_steps(cx, steps, fixture).await;
        self.resize_to(
            cx,
            f32::from(window_was.width),
            f32::from(window_was.height),
        )
        .await
        .ok();
        result
    }

    async fn plugin_panel_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        fixture: &Fixture,
    ) -> Result<()> {
        let host = cx.update(crate::plugins::host);
        for id in [OK_ID, BAD_ID, DEAD_ID, NET_ID] {
            let _ = host.remove(id);
        }
        let (port, hits) = loopback();
        let page = OK_PAGE.replace("__PORT__", &port.to_string());
        let ok = self.panel_plugin(
            "e2e-panel-ok",
            &Self::manifest(OK_ID, "app-read = [\"build-status\"]"),
            &page,
        )?;
        let net_permissions =
            format!("app-read = [\"build-status\"]\nnetwork = [\"http://127.0.0.1:{port}\"]");
        let net = self.panel_plugin(
            "e2e-panel-net",
            &Self::manifest(NET_ID, &net_permissions),
            &page,
        )?;
        let bad = self.panel_plugin("e2e-panel-bad", &Self::manifest(BAD_ID, ""), BAD_PAGE)?;
        let dead = self.panel_plugin(
            "e2e-panel-dead",
            &Self::manifest(DEAD_ID, ""),
            "<!doctype html>",
        )?;
        for (dir, id) in [
            (&ok, OK_ID),
            (&bad, BAD_ID),
            (&dead, DEAD_ID),
            (&net, NET_ID),
        ] {
            host.install_folder(dir).map_err(anyhow::Error::msg)?;
            host.set_enabled(id, true).map_err(anyhow::Error::msg)?;
        }
        // Installing and enabling refuse a manifest whose page is not there
        // (manifest::read), so the missing page is one deleted afterwards: the
        // panel stays listed from the stored manifest and its page fails to load.
        std::fs::remove_file(dead.join("panel/index.html"))?;
        cx.update(crate::plugins::refresh).await;
        self.flushed(cx).await;

        // A project folder's own manifest adds no panel: only installed plugins do.
        let project_plugin = fixture.root.join("lattice-plugin.toml");
        std::fs::write(
            &project_plugin,
            Self::manifest("dev.lattice.e2e-from-project", ""),
        )?;
        cx.update(crate::plugins::refresh).await;
        let from_project = cx.update(|cx| {
            crate::plugins::panels(cx)
                .iter()
                .any(|entry| entry.plugin_id == "dev.lattice.e2e-from-project")
        });
        let _ = std::fs::remove_file(&project_plugin);
        steps.check(
            "a project folder with its own plugin manifest adds no panel",
            !from_project,
            json!({ "listed": from_project }),
        );

        // The title bar button opens the panel, which reads its data.
        let button = cx.update(|cx| {
            crate::plugins::buttons(cx)
                .iter()
                .find(|entry| entry.plugin_id == OK_ID)
                .map(|entry| entry.button.clone())
        });
        steps.check(
            "an enabled plugin's title bar button is listed",
            button.is_some(),
            json!({ "button": button.as_ref().map(|b| b.id.clone()) }),
        );
        if let Some(button) = button {
            self.with_window(cx, move |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.press_plugin_button(OK_ID, &button, window, cx)
                })
            })?;
        }
        self.flushed(cx).await;
        let result = self.panel_result(cx, OK_ID).await;
        let build_state = result["build"]["state"].as_str().unwrap_or("").to_string();
        let denied_hits = hits.load(std::sync::atomic::Ordering::SeqCst);
        steps.check(
            "the panel opens from the title bar button and reads the build state it declared; the project it did not declare is refused; an origin it was not granted is never contacted",
            ["idle", "running", "succeeded", "failed"].contains(&build_state.as_str())
                && result["context"]["error"] == "notDeclared"
                && result["fetch"] == "blocked"
                && denied_hits == 0,
            json!({ "result": result, "server_hits": denied_hits }),
        );
        steps.check(
            "the panel is served its own folder and nothing outside it, however the path is spelled",
            result["own"] == true && result["escapes"].as_array().is_some_and(|a| a.iter().all(|e| e == "refused")),
            result.clone(),
        );
        self.snapshot(cx, "plugin-panel-open").await;

        // The same page in a plugin granted that loopback origin reaches it.
        self.open_panel(cx, NET_ID).await?;
        let granted = self.panel_result(cx, NET_ID).await;
        steps.check(
            "a plugin granted a loopback origin reaches it from its panel, where the one without the grant did not",
            granted["fetch"] == "reached" && hits.load(std::sync::atomic::Ordering::SeqCst) >= 1,
            json!({ "result": granted, "server_hits": hits.load(std::sync::atomic::Ordering::SeqCst) }),
        );

        // Hide and restore through the same toggle the title bar uses.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.toggle_plugin_panel(OK_ID, "main", window, cx)
            })
        })?;
        self.flushed(cx).await;
        let hidden = cx.update(|cx| {
            !self
                .shell
                .read(cx)
                .view_on_screen(&crate::plugin_panel::view_id(OK_ID, "main"), cx)
        });
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.toggle_plugin_panel(OK_ID, "main", window, cx)
            })
        })?;
        self.flushed(cx).await;
        let shown = cx.update(|cx| {
            self.shell
                .read(cx)
                .view_on_screen(&crate::plugin_panel::view_id(OK_ID, "main"), cx)
        });
        steps.check(
            "a panel's button hides it and brings it back",
            hidden && shown,
            json!({ "hidden": hidden, "shown": shown }),
        );

        // Failures stay in the panel.
        self.open_panel(cx, BAD_ID).await?;
        self.open_panel(cx, DEAD_ID).await?;
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            [BAD_ID, DEAD_ID].iter().all(|id| {
                shell
                    .read(cx)
                    .panel_of_view(&crate::plugin_panel::view_id(id, "main"))
                    .and_then(|panel| panel.view().downcast::<PluginPanel>().ok())
                    .is_some_and(|panel| panel.read(cx).is_failed())
            })
        })
        .await;
        let states: Vec<(bool, bool)> = [BAD_ID, DEAD_ID]
            .iter()
            .map(|id| {
                self.plugin_panel_entity(cx, id)
                    .map(|panel| {
                        cx.update(|cx| (panel.read(cx).is_failed(), panel.read(cx).is_running()))
                    })
                    .unwrap_or((false, false))
            })
            .collect();
        self.snapshot(cx, "plugin-panel-failed").await;
        let alive = self
            .with_window(cx, |_, window, _| {
                window.viewport_size().width > gpui::px(0.)
            })
            .unwrap_or(false);
        steps.check(
            "a page that throws and a panel whose page is missing show a placeholder, and the window carries on",
            states[0].0 && states[1].0 && alive,
            json!({ "throws": states[0], "missing": states[1], "window": alive }),
        );

        // Reload builds a repaired page again. The writer presses Reload on
        // the placeholder in front: a panel behind another tab runs no page.
        self.open_panel(cx, BAD_ID).await?;
        std::fs::write(
            bad.join("panel/index.html"),
            r#"<!doctype html><meta charset="utf-8"><body><script>window.__r = { fixed: true };</script>"#,
        )?;
        if let Some(panel) = self.plugin_panel_entity(cx, BAD_ID) {
            self.with_window(cx, move |_, window, cx| {
                panel.update(cx, |panel, cx| panel.reload(window, cx))
            })?;
        }
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell
                .read(cx)
                .panel_of_view(&crate::plugin_panel::view_id(BAD_ID, "main"))
                .and_then(|panel| panel.view().downcast::<PluginPanel>().ok())
                .is_some_and(|panel| {
                    let panel = panel.read(cx);
                    panel.is_running() && panel.island().is_some()
                })
        })
        .await;
        self.flushed(cx).await;
        let repaired = match self.plugin_panel_entity(cx, BAD_ID) {
            Some(panel) => match cx.update(|cx| panel.read(cx).island().cloned()) {
                Some(island) => {
                    self.evaluate(cx, &island, "JSON.stringify(window.__r || null)")
                        .await
                }
                None => Value::Null,
            },
            None => Value::Null,
        };
        let running = self
            .plugin_panel_entity(cx, BAD_ID)
            .is_some_and(|panel| cx.update(|cx| panel.read(cx).is_running()));
        steps.check(
            "after the page is repaired, Reload replaces the placeholder with the page",
            running && repaired["fixed"] == true,
            json!({ "running": running, "page": repaired }),
        );

        // Saving a file of a folder install shows the open panel again.
        self.open_panel(cx, OK_ID).await?;
        std::fs::write(
            ok.join("panel/index.html"),
            format!("{page}<script>window.__marker = \"saved\";</script>"),
        )?;
        let mut marker = Value::Null;
        for _ in 0..30 {
            self.real_time(cx, Duration::from_millis(500), "poll for saved marker")
                .await;
            if let Some(panel) = self.plugin_panel_entity(cx, OK_ID) {
                if let Some(island) = cx.update(|cx| panel.read(cx).island().cloned()) {
                    marker = self
                        .evaluate(cx, &island, "JSON.stringify(window.__marker || null)")
                        .await;
                    if marker == "saved" {
                        break;
                    }
                }
            }
        }
        steps.check(
            "saving a file of a folder-installed plugin reloads its open panel",
            marker == "saved",
            json!({ "marker": marker }),
        );

        // A hidden panel's page is torn down, and built again with its data when shown.
        let id = crate::plugin_panel::view_id(OK_ID, "main");
        let toggle = |run: &Run, cx: &mut AsyncApp| {
            run.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.toggle_plugin_panel(OK_ID, "main", window, cx)
                })
            })
        };
        toggle(self, cx)?;
        self.flushed(cx).await;
        let island = self
            .plugin_panel_entity(cx, OK_ID)
            .and_then(|panel| cx.update(|cx| panel.read(cx).island().cloned()));
        if let Some(island) = &island {
            cx.update(|cx| island.update(cx, |island, cx| island.hibernate(cx)));
        }
        let hibernated = island
            .as_ref()
            .map(|island| cx.update(|cx| island.read(cx).stats().hibernations))
            .unwrap_or(0);
        toggle(self, cx)?;
        let again = self.panel_result(cx, OK_ID).await;
        let back_on_screen = cx.update(|cx| self.shell.read(cx).view_on_screen(&id, cx));
        steps.check(
            "a hidden panel's page is torn down, and when it is shown again it is built and reads its data",
            hibernated >= 1 && back_on_screen && again["build"]["state"].is_string(),
            json!({ "hibernations": hibernated, "result": again }),
        );

        // The button is an anchor the interface config can hide, and Undo returns it.
        let anchor = plugin_button_id(OK_ID, "open");
        let count = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                crate::plugins::buttons(cx)
                    .iter()
                    .filter(|e| {
                        e.plugin_id == OK_ID
                            && !crate::interface::is_hidden(
                                &plugin_button_id(&e.plugin_id, &e.button.id),
                                cx,
                            )
                    })
                    .count()
            })
        };
        let before = count(cx);
        cx.update(|cx| {
            crate::interface::edit(
                Actor::Settings,
                vec![(hide_target(&anchor), Setting::Hidden(true))],
                cx,
            )
        });
        self.settle_titlebar(cx).await?;
        let hidden_count = count(cx);
        cx.update(|cx| crate::interface::undo(cx));
        self.settle_titlebar(cx).await?;
        let back = count(cx);
        steps.check(
            "the plugin's title bar button can be hidden in the interface config and Undo brings it back",
            before == 1 && hidden_count == 0 && back == 1,
            json!({ "before": before, "hidden": hidden_count, "back": back }),
        );

        // A plugin turned off leaves its saved panel as a placeholder, and the view stays.
        host.set_enabled(OK_ID, false).map_err(anyhow::Error::msg)?;
        cx.update(crate::plugins::refresh).await;
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell
                .read(cx)
                .panel_of_view(&crate::plugin_panel::view_id(OK_ID, "main"))
                .and_then(|panel| panel.view().downcast::<PluginPanel>().ok())
                .is_some_and(|panel| panel.read(cx).is_unavailable())
        })
        .await;
        let unavailable = self
            .plugin_panel_entity(cx, OK_ID)
            .is_some_and(|panel| cx.update(|cx| panel.read(cx).is_unavailable()));
        let kept = cx.update(|cx| self.shell.read(cx).panel_of_view(&id).is_some());
        steps.check(
            "turning a plugin off keeps its panel in the layout as a placeholder",
            unavailable && kept,
            json!({ "unavailable": unavailable, "kept": kept }),
        );

        // Out of the layout as well, as the Agent's own panel removal does: a
        // removed plugin's panel otherwise stays as a placeholder column, and
        // four of them leave the later modules' panels under 160 px in a
        // 1024 px window, showing only their icons.
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                for id in [OK_ID, BAD_ID, DEAD_ID, NET_ID] {
                    shell.close_plugin_panel(id, "main", cx);
                }
            })
        })?;
        for id in [OK_ID, BAD_ID, DEAD_ID, NET_ID] {
            let _ = host.remove(id);
        }
        cx.update(crate::plugins::refresh).await;
        Ok(())
    }
}

/// This file's registration as the e2e module `plugin_panels` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 112,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/plugin_panel",
        "gpui/crates/lattice-gpui/src/shell/plugin_panels.rs",
        "gpui/crates/lattice-webview/",
        "src-tauri/lattice-core/src/plugins/",
        "gpui/crates/lattice-gpui/src/agent_panels",
        "gpui/crates/lattice-gpui/src/mcp/tools/panel.rs",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move {
            run.plugin_panels(cx, steps, fixture).await?;
            run.agent_panels(cx, steps, fixture).await
        })
    },
};
