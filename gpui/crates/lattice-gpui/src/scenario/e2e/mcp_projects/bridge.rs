//! An agent with a shell and no MCP client, through the `lattice-mcp-bridge`
//! binary beside the app: its `tools` and `call` commands, and a bridge
//! registered once that finds the app again after the host restarts.

use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::Result;
use gpui::{AppContext as _, AsyncApp};
use serde_json::json;

use super::{super::Steps, clients::Bridge};
use crate::{mcp::session, scenario::Run, shell::mcp_host};

impl Run {
    /// `second_root` is an open project whose `main.tex` the MCP checks
    /// before this one wrote "Written over MCP." into.
    pub(super) async fn mcp_bridge(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        second_root: &Path,
    ) -> Result<()> {
        let data = crate::structured::resources::app_dirs().data;
        // An agent with a shell and no MCP: the bridge's `tools` and `call`.
        let bridge = std::env::current_exe()?.with_file_name("lattice-mcp-bridge");
        let shell_out = |cx: &mut AsyncApp, arguments: Vec<String>| {
            let bridge = bridge.clone();
            cx.background_spawn(async move { Command::new(bridge).args(arguments).output() })
        };
        let tools = shell_out(cx, vec!["tools".into()]).await?;
        let read = shell_out(
            cx,
            vec![
                "call".into(),
                "read_file".into(),
                json!({ "project": second_root.to_string_lossy(), "path": "main.tex" }).to_string(),
            ],
        )
        .await?;
        let refused = shell_out(
            cx,
            vec![
                "call".into(),
                "read_file".into(),
                r#"{"path":"../outside.txt"}"#.into(),
            ],
        )
        .await?;
        let tools_text = String::from_utf8_lossy(&tools.stdout).into_owned();
        steps.check(
            "the bridge's tools lists every tool, call runs one and prints its answer, and a refused call exits 1 with the reason",
            tools.status.success()
                && tools_text.contains("list_open")
                && tools_text.contains("reveal")
                && tools_text.contains("project (string)")
                && read.status.success()
                && String::from_utf8_lossy(&read.stdout).contains("Written over MCP.")
                && refused.status.code() == Some(1)
                && !refused.stderr.is_empty(),
            json!({
                "tools": tools_text.lines().take(6).collect::<Vec<_>>(),
                "read": String::from_utf8_lossy(&read.stdout),
                "refused": String::from_utf8_lossy(&refused.stderr),
                "status": refused.status.code(),
            }),
        );

        // A bridge registered once finds the app again after a restart.
        let bridge = Arc::new(Mutex::new(Bridge::start(&bridge)?));
        let ask = |cx: &mut AsyncApp, id: u64, bridge: Arc<Mutex<Bridge>>| {
            cx.background_spawn(async move {
                let mut bridge = bridge.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                bridge.ask(
                    id,
                    "tools/call",
                    json!({ "name": "list_open", "arguments": {} }),
                )
            })
        };
        let init = {
            let bridge = bridge.clone();
            cx.background_spawn(async move {
                let mut bridge = bridge.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                bridge.ask(
                    1,
                    "initialize",
                    json!({
                        "protocolVersion": "2024-11-05", "capabilities": {},
                        "clientInfo": { "name": "e2e-bridge", "version": "1" },
                    }),
                )
            })
            .await
        };
        let before = ask(cx, 2, bridge.clone()).await;
        let old = session::read(&session::path_in(&data)).map_err(anyhow::Error::msg)?;
        cx.update(|cx| mcp_host::set_enabled(false, cx));
        self.wait_for(cx, Duration::from_secs(5), |_, _| {
            !session::path_in(&data).exists()
        })
        .await;
        let gone = !session::path_in(&data).exists();
        cx.update(|cx| mcp_host::set_enabled(true, cx));
        self.wait_for(cx, Duration::from_secs(10), |_, _| {
            session::path_in(&data).exists()
        })
        .await;
        let new = session::read(&session::path_in(&data)).map_err(anyhow::Error::msg)?;
        let again = ask(cx, 3, bridge.clone()).await;
        let listed_again = again
            .as_ref()
            .map(|reply| reply["result"]["isError"].as_bool() == Some(false))
            .unwrap_or(false);
        steps.check(
            "a bridge started with no argument serves the app, takes the session file away when the host stops, and carries on in the new session after a restart",
            init.is_ok()
                && before.is_ok()
                && gone
                && new.token != old.token
                && listed_again,
            json!({ "init": format!("{init:?}"), "before": format!("{before:?}"), "again": format!("{again:?}"), "gone": gone }),
        );
        Ok(())
    }
}
