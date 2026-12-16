//! The bridge's `setup`, `remove` and `status`: register it with the agents
//! on this computer, or show which are, with the same code as Settings ›
//! Agent › MCP (`agents.rs`), and turn Lattice's MCP host on. The bridge
//! includes this file by path (`bin/lattice-mcp-bridge.rs`).

use std::path::Path;

use serde_json::Value;

use crate::{agents, hostfile, session};

/// `setup`, `remove` and `status`: the same code as Settings › Agent › MCP.
pub fn run(verb: &str, names: &[String]) -> Result<u8, String> {
    use crate::agents::{Env, Status};

    let support = dirs::data_dir().ok_or("This account has no support folder.")?;
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let data = std::env::var_os("LATTICE_MCP_DATA")
        .map(std::path::PathBuf::from)
        .or_else(|| agents::data_folder_for(&exe, &support))
        .ok_or("Open Lattice once first: it puts the bridge where every agent can find it.")?;
    // With the data folder named by hand there may be no app that has
    // put the bridge at its stable path yet (a scripted setup), so this
    // program does.
    if std::env::var_os("LATTICE_MCP_DATA").is_some() && !agents::link_path(&data).exists() {
        agents::repoint(&data, &exe).map_err(|error| error.to_string())?;
    }
    let env = Env::current(agents::link_path(&data));
    let chosen: Vec<&agents::Agent> = if names.is_empty() {
        agents::AGENTS.iter().filter(|agent| agent.found(&env)).collect()
    } else {
        names
            .iter()
            .map(|name| {
                agents::find(name).ok_or_else(|| {
                    format!(
                        "No agent called {name}. Try: {}.",
                        agents::AGENTS.iter().map(|agent| agent.id).collect::<Vec<_>>().join(", ")
                    )
                })
            })
            .collect::<Result<_, _>>()?
    };
    if verb == "status" {
        for agent in agents::AGENTS {
            let found = agent.found(&env);
            if !found
                && !names
                    .iter()
                    .any(|name| agents::find(name).is_some_and(|wanted| wanted.id == agent.id))
            {
                continue;
            }
            let state = if !found {
                "not installed".to_string()
            } else {
                match agent.status(&env) {
                    Status::Elsewhere(path) => format!("points elsewhere ({path})"),
                    other => other.word().to_string(),
                }
            };
            println!("{:<20} {state}", agent.name);
        }
        let host = match settings_host(&data) {
            Some(true) => "on",
            Some(false) => "off",
            None => "unknown",
        };
        let running = if session::find().is_ok() { "running" } else { "not running" };
        println!("\nLattice: {running}; MCP host setting: {host}");
        return Ok(0);
    }
    if chosen.is_empty() {
        println!("No agent from the list was found on this computer.");
        println!(
            "Any other agent takes this as its MCP server command, with no arguments:\n  {}",
            env.bridge.display()
        );
        if let Some(wsl) = agents::places::wsl_path(&env.bridge) {
            println!("An agent running inside WSL takes this one:\n  {wsl}");
        }
        return Ok(0);
    }
    let mut failed = false;
    let mut restart = Vec::new();
    for agent in chosen {
        let outcome = if verb == "setup" { agent.connect(&env) } else { agent.remove(&env) };
        match outcome {
            Ok(()) => {
                println!(
                    "✓ {}: {}",
                    agent.name,
                    if verb == "setup" { "connected" } else { "removed" }
                );
                if agent.restart {
                    restart.push(agent.name);
                }
            }
            Err(error) => {
                failed = true;
                println!("✗ {error}");
            }
        }
    }
    if !restart.is_empty() {
        println!("Restart {} for the change to take effect.", restart.join(", "));
    }
    if verb == "setup" {
        match turn_host_on(&data) {
            Ok(true) if session::find().is_err() => {
                println!("The MCP host is on from the next time Lattice opens: open Lattice.")
            }
            Ok(_) => println!("Lattice's MCP host is on."),
            Err(error) => println!("Turn on Settings › Agent › MCP in Lattice: {error}"),
        }
    }
    Ok(u8::from(failed))
}

/// Lattice's settings file.
fn settings_file(data: &Path) -> std::path::PathBuf {
    std::env::var_os("LATTICE_GPUI_STATE_DIR")
        .map_or_else(|| data.to_path_buf(), std::path::PathBuf::from)
        .join("settings.json")
}

/// Whether `data` is the classic app's folder, whose switch is
/// `mcp/host.json` rather than a setting.
fn is_classic(data: &Path) -> bool {
    data.file_name().is_some_and(|name| name == session::CLASSIC_FOLDER)
}

fn settings_host(data: &Path) -> Option<bool> {
    if is_classic(data) {
        return Some(hostfile::read(data) == Some(true));
    }
    let text = std::fs::read_to_string(settings_file(data)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    Some(value.get("mcpHost") == Some(&Value::Bool(true)))
}

/// Set `mcpHost` in Lattice's settings file, which a running Lattice
/// watches and acts on. `Ok(true)` when this turned it on.
fn turn_host_on(data: &Path) -> Result<bool, String> {
    if is_classic(data) {
        // A running classic Lattice watches the file and opens the host
        // within a second; one that is not running reads it at launch.
        if hostfile::read(data) == Some(true) {
            return Ok(false);
        }
        hostfile::write(data, true)?;
        return Ok(true);
    }
    let path = settings_file(data);
    let text = std::fs::read_to_string(&path)
        .map_err(|_| "Lattice has not saved its settings yet; open it once.".to_string())?;
    let mut value: Value = serde_json::from_str(&text)
        .map_err(|_| "Lattice's settings file is not readable.".to_string())?;
    let object = value.as_object_mut().ok_or("Lattice's settings file is not readable.")?;
    if object.get("mcpHost") == Some(&Value::Bool(true)) {
        return Ok(false);
    }
    object.insert("mcpHost".into(), Value::Bool(true));
    let staged = path.with_extension("json.partial");
    let mut body = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    body.push('\n');
    std::fs::write(&staged, body).map_err(|error| error.to_string())?;
    std::fs::rename(&staged, &path).map_err(|error| error.to_string())?;
    Ok(true)
}
