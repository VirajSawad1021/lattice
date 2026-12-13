//! Settings › Agent › MCP, its "Use your agents with Lattice" section
//! (lattice#1454; a page of its own until LATA-186): the agents found on this
//! computer with a Connect and a Remove each, Connect all, and the host
//! switch and the socket under them. It sits under Synara's connections,
//! beside the servers the Agent reaches, as the other direction of the same
//! protocol.
//!
//! The connections are Synara's page, which scrolls inside its island, so
//! the section is drawn in that page under them (`mcp-host-section.tsx`)
//! and the two scroll as one; drawn natively beside the island, it could only
//! stand pinned under it. The app keeps what the section shows and does:
//! [`state`] is what the page is told, [`act`] answers its presses.
//!
//! Which agents there are, and how each is connected, is `mcp/agents.rs`,
//! the code `lattice-mcp-bridge setup` runs too. A Connect press is the
//! writer's consent to the host: it turns the host on without asking again
//! (the panel says what a connected agent can do). The host stays off until
//! then, and the switch under the list still asks before it turns it on.

use std::collections::HashMap;

use gpui::Global;
use gpui::{App, ClipboardItem, Context};
use serde_json::{Value, json};

use super::dialog::SettingsDialog;
use crate::agent::McpHostAction;
use crate::mcp::agents::{self, Env, Row, Status};

/// What the panel knows of the agents: the last scan, what is being
/// connected now, what failed, and what was connected since Lattice started
/// (the ones an open app has to be restarted for).
#[derive(Default)]
struct Agents {
    rows: Option<Vec<Row>>,
    scanning: bool,
    busy: Vec<String>,
    errors: HashMap<String, String>,
    fresh: Vec<String>,
}

impl Global for Agents {}

/// The path every agent is registered with: the stable bridge path
/// `agents::link_path` gives, which Lattice refreshes at each launch (a link
/// into the app on macOS, a copy of it on Windows and Linux).
pub(crate) fn bridge() -> std::path::PathBuf {
    agents::link_path(&crate::structured::resources::app_dirs().data)
}

/// A Connect press is the writer's consent to the host (the terminal's hint
/// too): it turns the host on, which a connected agent needs.
pub(crate) fn host_on_for_connect(cx: &mut App) {
    if !super::get(cx).mcp_host {
        crate::shell::mcp_host::set_enabled(true, cx);
    }
}

/// The host as the section shows it (`McpHostState`): whether the host is
/// on, this session's socket while it listens, and the agents found. Every
/// build can host now, so `supported` is always true; the page still reads it.
pub fn state(cx: &App) -> Value {
    let socket = current_socket(cx);
    let on = super::get(cx).mcp_host;
    json!({
        "supported": true,
        "on": on,
        "socket": socket.map(|socket| socket.display().to_string()),
        "bridge": bridge_text(),
        // Inside WSL the same Windows program runs by its /mnt/<drive> path.
        "wslBridge": agents::places::wsl_path(&bridge()),
        "agents": agent_rows(cx),
    })
}

fn bridge_text() -> Option<String> {
    Some(bridge().display().to_string())
}

fn agent_rows(cx: &App) -> Option<Vec<Value>> {
    let panel = cx.try_global::<Agents>();
    let rows = panel.and_then(|panel| panel.rows.as_ref())?;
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
                    "restart": row.restart && panel.is_some_and(|panel| panel.fresh.iter().any(|id| id == row.id)),
                    "busy": panel.is_some_and(|panel| panel.busy.iter().any(|id| id == row.id)),
                    "error": panel.and_then(|panel| panel.errors.get(row.id)),
                })
            })
            .collect(),
    )
}

/// Look for agents the first time the page is drawn, and again after Rescan.

pub fn ensure_scanned(cx: &mut Context<SettingsDialog>) {
    let panel = cx.default_global::<Agents>();
    if panel.rows.is_none() && !panel.scanning {
        scan(cx);
    }
}

fn scan(cx: &mut Context<SettingsDialog>) {
    cx.default_global::<Agents>().scanning = true;
    cx.spawn(async move |this, cx| {
        let rows = cx
            .background_executor()
            .spawn(async { agents::rows(&Env::current(bridge())) })
            .await;
        // The result goes to the global, not through the dialog: Settings
        // closing meanwhile drops the dialog, and the scan must still end.
        cx.update(|cx| {
            let panel = cx.default_global::<Agents>();
            panel.rows = Some(rows);
            panel.scanning = false;
        });
        this.update(cx, |_, cx| cx.notify()).ok();
    })
    .detach();
}

/// Connect or remove these agents, off the main thread (an agent's own
/// command can take seconds), then look again and report what failed.
fn change(ids: Vec<&'static str>, connect: bool, cx: &mut Context<SettingsDialog>) {
    {
        let panel = cx.default_global::<Agents>();
        for id in &ids {
            panel.busy.push((*id).to_string());
            panel.errors.remove(*id);
        }
    }
    cx.notify();
    cx.spawn(async move |this, cx| {
        let outcome = cx
            .background_executor()
            .spawn(async move {
                let env = Env::current(bridge());
                let mut errors = Vec::new();
                for id in &ids {
                    let Some(agent) = agents::find(id) else { continue };
                    let result = if connect && !env.bridge.exists() {
                        Err("Lattice's bridge program isn't in place yet. Restart Lattice and try again.".to_string())
                    } else if connect {
                        agent.connect(&env)
                    } else {
                        agent.remove(&env)
                    };
                    if let Err(error) = result {
                        errors.push(((*id).to_string(), error));
                    }
                }
                (ids, errors, agents::rows(&env))
            })
            .await;
        // Through the app, not the dialog, as in `scan`: an agent that was
        // registered after Settings closed still turns the host on.
        cx.update(|cx| {
            let (ids, errors, rows) = outcome;
            if connect && ids.len() > errors.len() {
                host_on_for_connect(cx);
            }
            let panel = cx.default_global::<Agents>();
            panel.busy.retain(|id| !ids.contains(&id.as_str()));
            for id in &ids {
                panel.fresh.retain(|fresh| fresh.as_str() != *id);
                if connect && !errors.iter().any(|(failed, _)| failed == *id) {
                    panel.fresh.push((*id).to_string());
                }
            }
            panel.errors.extend(errors);
            panel.rows = Some(rows);
        });
        this.update(cx, |_, cx| cx.notify()).ok();
    })
    .detach();
}

/// A press in the section.
pub fn act(dialog: &SettingsDialog, action: McpHostAction, cx: &mut Context<SettingsDialog>) {
    match action.clone() {
        McpHostAction::Switch(on) => switch(dialog, on, cx),
        McpHostAction::CopySocket => {
            if let Some(socket) = current_socket(cx) {
                copy(socket.display().to_string(), cx);
            }
        }
        McpHostAction::Connect(id) | McpHostAction::Remove(id) => {
            change_one(&id, matches!(action, McpHostAction::Connect(_)), cx)
        }
        McpHostAction::ConnectAll => connect_all(cx),
        McpHostAction::CopyBridge => copy_bridge(cx),
        McpHostAction::CopyEntry => copy_entry(cx),
        McpHostAction::Rescan => rescan(cx),
        McpHostAction::OpenLog => {
            if let Some(folder) = crate::app_log::global(cx).read(cx).log_folder() {
                cx.reveal_path(&folder);
            }
        }
    }
}

fn change_one(id: &str, connect: bool, cx: &mut Context<SettingsDialog>) {
    if let Some(agent) = agents::find(id) {
        change(vec![agent.id], connect, cx);
    }
}

fn connect_all(cx: &mut Context<SettingsDialog>) {
    let ids: Vec<&'static str> = cx
        .default_global::<Agents>()
        .rows
        .iter()
        .flatten()
        .filter(|row| row.found && row.status != Status::Connected)
        .map(|row| row.id)
        .collect();
    if !ids.is_empty() {
        change(ids, true, cx);
    }
}

fn copy_bridge(cx: &mut App) {
    copy(bridge().display().to_string(), cx);
}

fn copy_entry(cx: &mut App) {
    copy(agents::generic_entry(&bridge()), cx);
}

fn rescan(cx: &mut Context<SettingsDialog>) {
    cx.default_global::<Agents>().rows = None;
    ensure_scanned(cx);
}

fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

/// The switch was pressed towards `on`: off at once, on only once the
/// writer agrees.
fn switch(dialog: &SettingsDialog, on: bool, cx: &mut Context<SettingsDialog>) {
    use lattice_i18n::t;

    // A press the page made from a state it had not yet heard changed.
    if on == super::get(cx).mcp_host {
        return;
    }
    if !on {
        crate::shell::mcp_host::set_enabled(false, cx);
        return;
    }
    // Synara's page stands above everything Settings draws, so it would hide
    // the question.
    dialog.cover_synara(true, cx);
    let weak = cx.entity().downgrade();
    let uncover = weak.clone();
    crate::confirm::ask(
        crate::confirm::Confirm::new(t!("Turn on the Lattice MCP host?"))
            .body(t!("A program you run on this computer can then read the projects open in Lattice — their files, annotations and open documents, and for the project on screen what you select, the build’s diagnostics and the compiled PDF’s page — write text files in them, add notes, replies, questions and proposals to their annotations under its own name, open a file at a line and change the bibliography through Lattice’s citation tools. It cannot reach a project that is not open, or Overleaf. Several programs can be connected at once, each listed in the title bar, and every call is logged."))
            .confirm_label(t!("Turn it on"))
            .on_confirm(move |_, cx| {
                crate::shell::mcp_host::set_enabled(true, cx);
                // Settings may have closed meanwhile; a closed dialog must
                // not show the page again.
                weak.update(cx, |dialog, cx| {
                    dialog.cover_synara(false, cx);
                    cx.notify();
                })
                .ok();
            })
            .on_cancel(move |cx| {
                uncover
                    .update(cx, |dialog, cx| dialog.cover_synara(false, cx))
                    .ok();
            }),
        cx,
    );
}

/// This session's socket (a named pipe's name on Windows), while the host listens.
fn current_socket(cx: &App) -> Option<std::path::PathBuf> {
    crate::shell::mcp_host::session(cx).map(|session| session.socket)
}
