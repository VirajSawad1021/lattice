//! Panels an agent writes (docs/plugins.md, "Panels an agent writes"), end to
//! end: `panel_create` through the same tool registry the MCP host and the
//! Agent panel use writes a folder plugin, turns it on as the writer's
//! consent setting says, docks it on the left, answers with a picture and the
//! page's console, a fixed page replaces a broken one, the panel is still
//! there after the plugin store is read again, and `panel_remove` takes it
//! away. A panel that needs network is not turned on without the writer.

#![cfg(target_os = "macos")]

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::PanelConsent;
use serde_json::{Value, json};

use super::super::{Fixture, Steps};
use crate::{
    agent_panels::{run::perform, spec},
    mcp::{
        tools::{self, Answer, Native},
        world::World,
    },
    scenario::Run,
};

const USAGE: &str = "agent-usage-e2e";
const NET: &str = "net-e2e";

const USAGE_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>usage</title>
<body style="background:var(--panel);color:var(--text)"><h1>Agent usage</h1><div id="u">waiting</div>
<script>
lattice.subscribe("app.agent-usage", (v, e) => {
  document.getElementById("u").textContent = e ? e.code : (v.available ? "reported" : "nothing reported yet");
});
console.error("e2e console line");
</script>"#;

const FIXED_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>usage</title>
<body style="background:var(--panel);color:var(--text)"><h1>Agent usage</h1><div id="u">ok</div>"#;

impl Run {
    /// A panel tool call as the MCP host and the Agent panel make it.
    async fn panel_call(
        &self,
        cx: &mut AsyncApp,
        tool: &str,
        args: Value,
    ) -> Result<Value, String> {
        let call = match tools::call(&World::default(), tool, &args)? {
            Answer::Host(call) => match Native::of(&call) {
                Some(Native::Panel(call)) => call,
                _ => return Err("not a panel call".into()),
            },
            _ => return Err("not a panel call".into()),
        };
        let window = Some((self.shell.clone(), self.window));
        perform(call, "e2e", window, cx).await.map(|reply| {
            let value = reply.into_value();
            if let (Some(dir), Some(png)) = (
                std::env::var_os("LATTICE_E2E_SHOTS"),
                value["picture"]["base64"].as_str(),
            ) {
                use base64::Engine as _;
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(png) {
                    let _ = std::fs::write(
                        std::path::Path::new(&dir).join(format!("{tool}.png")),
                        bytes,
                    );
                }
            }
            value
        })
    }

    pub(super) async fn agent_panels(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        _fixture: &Fixture,
    ) -> Result<()> {
        let host = cx.update(crate::plugins::host);
        let usage_plugin = spec::plugin_id(USAGE);
        let net_plugin = spec::plugin_id(NET);
        for plugin in [&usage_plugin, &net_plugin] {
            let _ = host.remove(plugin);
        }
        cx.update(|cx| {
            crate::settings::update(cx, |s| s.agent_panel_consent = PanelConsent::NewAccess)
        });

        // 1. The ask from the goal: a usage panel on the left. It needs only
        // app data, so it runs without asking, and the reply carries the page's
        // console line and a picture.
        let created = self
            .panel_call(
                cx,
                "panel_create",
                json!({ "id": USAGE, "title": "Agent usage", "place": "left",
                        "html": USAGE_PAGE, "app_read": ["agent-usage"] }),
            )
            .await;
        let created = created.unwrap_or_else(|error| json!({ "error": error }));
        let console = created["console"].to_string();
        steps.check(
            "panel_create installs a left panel that needs only app data, turns it on without asking, answers with a picture, and the page's console error reaches the agent",
            created["status"] == "running"
                && created["picture"]["base64"].as_str().is_some_and(|png| png.len() > 1000)
                && console.contains("e2e console line"),
            json!({ "status": created["status"], "console": created["console"], "error": created["error"] }),
        );
        let on_left = cx.update(|cx| {
            let entry = crate::plugins::panels(cx)
                .iter()
                .find(|entry| entry.plugin_id == usage_plugin)
                .map(|entry| format!("{:?}", entry.place));
            let shown = self
                .shell
                .read(cx)
                .panel_of_view(&crate::plugin_panel::view_id(&usage_plugin, "main"))
                .is_some();
            (entry, shown)
        });
        steps.check(
            "the panel is declared on the left and its view is in the layout",
            on_left.0.as_deref() == Some("Left") && on_left.1,
            json!({ "place": on_left.0, "shown": on_left.1 }),
        );

        // 2. An update with a fixed page: the console is the new page's.
        let fixed = self
            .panel_call(
                cx,
                "panel_update",
                json!({ "id": USAGE, "html": FIXED_PAGE }),
            )
            .await
            .unwrap_or_else(|error| json!({ "error": error }));
        steps.check(
            "panel_update reloads the page and its console is empty once the page is fixed",
            fixed["status"] == "running" && fixed["console"].as_array().is_some_and(Vec::is_empty),
            json!({ "status": fixed["status"], "console": fixed["console"], "error": fixed["error"] }),
        );

        // 3. The plugin store read again (what a restart does) still has it on.
        cx.update(crate::plugins::refresh).await;
        let after = cx.update(|cx| {
            crate::plugins::panels(cx)
                .iter()
                .any(|entry| entry.plugin_id == usage_plugin)
        });
        steps.check(
            "the plugin is installed, on and listed again after the store is re-read",
            after,
            json!({ "listed": after }),
        );

        // 4. A panel that wants a network origin waits for the writer.
        let asked = self
            .panel_call(
                cx,
                "panel_create",
                json!({ "id": NET, "title": "Net", "place": "right", "html": FIXED_PAGE,
                        "network": ["https://api.example.org"] }),
            )
            .await
            .unwrap_or_else(|error| json!({ "error": error }));
        self.flushed(cx).await;
        let enabled = host
            .list()
            .unwrap_or_default()
            .iter()
            .any(|info| info.id == net_plugin && info.enabled);
        steps.check(
            "a panel that needs network is written but not turned on: Lattice asks the writer",
            asked["status"] == "waiting_for_writer" && !enabled,
            json!({ "status": asked["status"], "enabled": enabled }),
        );

        // 5. panel_remove takes both away and refuses what is not an agent's.
        let refused = self
            .panel_call(
                cx,
                "panel_remove",
                json!({ "id": "app.lattice.build-status" }),
            )
            .await;
        let removed = self
            .panel_call(cx, "panel_remove", json!({ "id": USAGE }))
            .await;
        let _ = self
            .panel_call(cx, "panel_remove", json!({ "id": NET }))
            .await;
        cx.update(crate::plugins::refresh).await;
        let gone = cx.update(|cx| {
            !crate::plugins::panels(cx)
                .iter()
                .any(|entry| entry.plugin_id == usage_plugin)
        });
        steps.check(
            "panel_remove takes the panel away, and refuses a plugin an agent did not write",
            removed.is_ok() && gone && refused.is_err(),
            json!({ "removed": removed.is_ok(), "gone": gone, "refused": refused.err() }),
        );
        Ok(())
    }
}
