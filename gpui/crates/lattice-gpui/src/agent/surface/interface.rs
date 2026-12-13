//! The Agent's page on the interface config: `interface_tool` runs one of
//! the conversation's interface tools (`interface_map`, `interface_change`,
//! `interface_undo`, `interface_reset`, relayed by the runtime and handed
//! here by `agent-interface-tools.ts`) on the window's interface, as the
//! Agent. It is the same call the MCP host performs for an outside agent
//! (`mcp::tools::interface`), so a change reads the same map, is refused by
//! the same rules and lands in the same history, under the name Agent. The
//! panel tools (`panel_create`, `panel_update`, `panel_remove`) come the same
//! way and answer once the panel's page has loaded
//! (`crate::agent_panels::run`).

use gpui::Context;
use serde_json::Value;

use super::SynaraSurface;
use crate::mcp::{
    tools::{self, Answer, Native},
    world::World,
};

/// The name the history shows for a change made from the Agent's panel.
const ACTOR: &str = "Agent";

impl SynaraSurface {
    pub(super) fn interface_tool(&mut self, id: u64, args: &Value, cx: &mut Context<Self>) {
        let tool = args.get("tool").and_then(Value::as_str).unwrap_or_default();
        let arguments = args
            .get("args")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let outcome = match tools::call(&World::default(), tool, &arguments) {
            // A panel is written, installed and loaded before it answers:
            // the page's reply comes later, from a task.
            Ok(Answer::Host(call)) => match Native::of(&call) {
                Some(Native::Panel(call)) => {
                    let window = crate::shell::mcp_host::last_window(cx);
                    cx.spawn(async move |this, cx| {
                        let outcome = crate::agent_panels::run::perform(call, ACTOR, window, cx)
                            .await
                            .map(|reply| reply.into_value());
                        this.update(cx, |this, cx| this.respond(id, outcome, cx))
                            .ok();
                    })
                    .detach();
                    return;
                }
                Some(Native::Interface(call)) => crate::interface::agent::run(call, ACTOR, cx),
                None => Err(format!("{tool} is not an interface tool.")),
            },
            Ok(_) => Err(format!("{tool} is not an interface tool.")),
            Err(reason) => Err(reason),
        };
        self.respond(id, outcome, cx);
    }
}
