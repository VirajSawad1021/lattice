//! What Settings › Agent › MCP shows and does, and the title bar's list of
//! connected programs: the Tauri commands behind the page's `McpHostSection`.
//! Which agents there are and how each is connected is
//! `lattice_mcp::agents`, the code `lattice-mcp-bridge setup` runs too.

use std::collections::HashMap;

use lattice_mcp::agents::{self, Env, Row, Status};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State, Window};

use super::{changed, clients, data_folder, disconnect, set_enabled, socket, McpHost};

/// What the page knows of the agents: the last scan, what is being connected
/// now, what failed, and what was connected since Lattice started (the ones
/// an open agent has to be restarted for).
#[derive(Default)]
pub(super) struct Panel {
    rows: Option<Vec<Row>>,
    scanning: bool,
    busy: Vec<String>,
    errors: HashMap<String, String>,
    fresh: Vec<String>,
    /// The agents already offered a connection since Lattice started.
    offered: Vec<&'static str>,
}

fn bridge(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(agents::link_path(&data_folder(app)?))
}

fn rows_json(panel: &Panel) -> Option<Vec<Value>> {
    let rows = panel.rows.as_ref()?;
    Some(
        rows.iter()
            .filter(|row| row.found)
            .map(|row| {
                json!({
                    "id": row.id,
                    "name": row.name,
                    "status": match &row.status {
                        Status::Connected => "connected",
                        Status::NotConnected => "not-connected",
                        Status::Elsewhere(_) => "elsewhere",
                    },
                    "restart": row.restart && panel.fresh.iter().any(|id| id == row.id),
                    "busy": panel.busy.iter().any(|id| id == row.id),
                    "error": panel.errors.get(row.id),
                })
            })
            .collect(),
    )
}

fn scan(app: &AppHandle) {
    let host = app.state::<McpHost>();
    {
        let mut inner = host.inner();
        if inner.panel.rows.is_some() || inner.panel.scanning {
            return;
        }
        inner.panel.scanning = true;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let rows =
            bridge(&app).map(|bridge| agents::rows(&Env::current(bridge))).unwrap_or_default();
        {
            let host = app.state::<McpHost>();
            let mut inner = host.inner();
            inner.panel.rows = Some(rows);
            inner.panel.scanning = false;
        }
        changed(&app);
    });
}

/// The host as the section shows it (`McpHostState`).
#[tauri::command]
pub fn mcp_host_state(app: AppHandle) -> Result<Value, String> {
    scan(&app);
    let data = data_folder(&app)?;
    let bridge = bridge(&app)?;
    let host = app.state::<McpHost>();
    let agents = rows_json(&host.inner().panel);
    Ok(json!({
        "supported": !cfg!(target_os = "macos"),
        "on": hostfile_on(&data),
        "socket": socket(&app).map(|socket| socket.display().to_string()),
        "bridge": bridge.display().to_string(),
        // Inside WSL the same Windows program runs by its /mnt/<drive> path.
        "wslBridge": agents::places::wsl_path(&bridge),
        "agents": agents,
    }))
}

fn hostfile_on(data: &std::path::Path) -> bool {
    lattice_mcp::hostfile::read(data) == Some(true)
}

/// Connect or remove these agents, off the main thread (an agent's own
/// command can take seconds), then look again and report what failed.
fn change(app: &AppHandle, ids: Vec<&'static str>, connect: bool) {
    {
        let host = app.state::<McpHost>();
        let mut inner = host.inner();
        for id in &ids {
            inner.panel.busy.push((*id).to_owned());
            inner.panel.errors.remove(*id);
        }
    }
    changed(app);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(bridge) = bridge(&app) else { return };
        let env = Env::current(bridge);
        let mut errors = Vec::new();
        for id in &ids {
            let Some(agent) = agents::find(id) else { continue };
            let result = if connect && !env.bridge.exists() {
                Err("Lattice's bridge program isn't in place yet. Restart Lattice and try again."
                    .to_owned())
            } else if connect {
                agent.connect(&env)
            } else {
                agent.remove(&env)
            };
            if let Err(error) = result {
                errors.push(((*id).to_owned(), error));
            }
        }
        // A Connect press is the writer's consent to the host: a connected
        // agent needs it on.
        if connect && ids.len() > errors.len() {
            let _ = set_enabled(&app, true);
        }
        let rows = agents::rows(&env);
        {
            let host = app.state::<McpHost>();
            let mut inner = host.inner();
            let panel = &mut inner.panel;
            panel.busy.retain(|id| !ids.contains(&id.as_str()));
            for id in &ids {
                panel.fresh.retain(|fresh| fresh.as_str() != *id);
                if connect && !errors.iter().any(|(failed, _)| failed == *id) {
                    panel.fresh.push((*id).to_owned());
                }
            }
            panel.errors.extend(errors);
            panel.rows = Some(rows);
        }
        changed(&app);
    });
}

/// A press in the section. Answers the text a Copy press puts on the
/// clipboard.
#[tauri::command]
pub fn mcp_host_act(app: AppHandle, action: Value) -> Result<Option<String>, String> {
    let text = |key: &str| action.get(key).and_then(Value::as_str).map(str::to_owned);
    match action.get("kind").and_then(Value::as_str).unwrap_or_default() {
        "switch" => {
            set_enabled(&app, action.get("on").and_then(Value::as_bool).unwrap_or(false))?;
            Ok(None)
        }
        "copy" => Ok(match text("what").as_deref() {
            Some("socket") => socket(&app).map(|socket| socket.display().to_string()),
            Some("bridge") => Some(bridge(&app)?.display().to_string()),
            Some("entry") => Some(agents::generic_entry(&bridge(&app)?)),
            _ => None,
        }),
        kind @ ("connect" | "remove") => {
            if let Some(agent) = text("agent").as_deref().and_then(agents::find) {
                change(&app, vec![agent.id], kind == "connect");
            }
            Ok(None)
        }
        "connect-all" => {
            let ids: Vec<&'static str> = app
                .state::<McpHost>()
                .inner()
                .panel
                .rows
                .iter()
                .flatten()
                .filter(|row| row.found && row.status != Status::Connected)
                .map(|row| row.id)
                .collect();
            if !ids.is_empty() {
                change(&app, ids, true);
            }
            Ok(None)
        }
        "rescan" => {
            app.state::<McpHost>().inner().panel.rows = None;
            scan(&app);
            Ok(None)
        }
        other => Err(format!("Unknown MCP host action: {other}")),
    }
}

/// The programs connected now, for the title bar.
#[tauri::command]
pub fn mcp_host_clients(app: AppHandle) -> Vec<Value> {
    clients(&app)
}

#[tauri::command]
pub fn mcp_host_disconnect(app: AppHandle, id: u64) {
    disconnect(&app, id);
}

/// A page's answer to a request of the host (`pages::Pages::ask`).
#[tauri::command]
pub fn mcp_host_reply(
    window: Window, host: State<'_, McpHost>, id: String, result: Value, error: Option<String>,
) -> bool {
    host.pages.answer(window.label(), &id, error.map_or(Ok(result), Err))
}

/// An agent that has just started in a terminal and is not connected to
/// Lattice, so the terminal can offer to connect it. Once per agent for as
/// long as Lattice runs; `command` is the terminal's foreground process name.
#[tauri::command]
pub async fn mcp_host_agent_offer(
    app: AppHandle, command: String,
) -> Result<Option<Value>, String> {
    let Some(agent) = agents::for_terminal_command(&command) else { return Ok(None) };
    {
        let host = app.state::<McpHost>();
        if host.inner().panel.offered.contains(&agent.id) {
            return Ok(None);
        }
    }
    let bridge = bridge(&app)?;
    // Looking at an agent's own configuration can run its command.
    let status = tauri::async_runtime::spawn_blocking(move || agent.status(&Env::current(bridge)))
        .await
        .map_err(|error| error.to_string())?;
    let host = app.state::<McpHost>();
    host.inner().panel.offered.push(agent.id);
    Ok((status != Status::Connected).then(|| json!({ "id": agent.id, "name": agent.name })))
}
