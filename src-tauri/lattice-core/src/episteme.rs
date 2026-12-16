//! Managed local Episteme sidecar lifecycle and loopback verification/ingestion client.
//!
//! Spawns `episteme ui --root <workspace> --host 127.0.0.1 --port <ephemeral>` on
//! demand for the open Lattice project, configures `.gitignore` + `.mcp.json`
//! idempotently for BYO-agent workflows (Claude Code, Codex, Cursor, OpenCode,
//! and optional ResearchX/Pi), and proxies loopback HTTP calls (`POST
//! /api/verify/text`, `GET /api/claims/{id}`, `POST /api/ingest/paper`) so the
//! Tauri WebView never fights cross-origin headers.

use crate::commands::in_new_process_group;
use crate::http::loopback;
use crate::sidecar::terminate_process_group;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(12);
const HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(120);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpistemeStatus {
    pub running: bool,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub workspace_root: Option<String>,
    pub project_id: Option<String>,
    pub mcp_configured: bool,
}

#[derive(Debug)]
struct EpistemeProcess {
    root: String,
    port: u16,
    url: String,
    project_id: Option<String>,
    mcp_configured: bool,
    child: Child,
}

/// Supervised local Episteme HTTP server owned by the desktop shell.
#[derive(Clone, Default)]
pub struct EpistemeRuntime {
    inner: Arc<Mutex<Option<EpistemeProcess>>>,
}

#[derive(Deserialize)]
struct ProjectsPayload {
    active_id: Option<String>,
}

/// Ensure `<root>/.episteme/`, `.gitignore` (`.episteme/`), and `.mcp.json` exist cleanly.
pub fn ensure_lattice_workspace(root: &Path) -> Result<bool, String> {
    if !root.is_dir() {
        return Err(format!("Workspace folder does not exist: {}", root.display()));
    }
    let state_dir = root.join(".episteme");
    fs::create_dir_all(&state_dir)
        .map_err(|error| format!("Could not create .episteme directory: {error}"))?;

    let gitignore = root.join(".gitignore");
    let existing = fs::read_to_string(&gitignore).unwrap_or_default();
    let has_entry = existing
        .lines()
        .map(|line| line.trim().trim_end_matches('/'))
        .any(|line| line == ".episteme");
    if !has_entry {
        let mut next = existing;
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
        next.push_str(".episteme/\n");
        fs::write(&gitignore, next)
            .map_err(|error| format!("Could not update .gitignore: {error}"))?;
    }

    let mcp_path = root.join(".mcp.json");
    let mut root_obj = match fs::read_to_string(&mcp_path) {
        Ok(raw) => serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default(),
        Err(_) => serde_json::Map::new(),
    };
    let mut servers = root_obj
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    servers.insert(
        "episteme".to_string(),
        json!({
            "command": "episteme",
            "args": ["mcp", "all", "--profile", "core", "--root", "."]
        }),
    );
    root_obj.insert("mcpServers".to_string(), Value::Object(servers));
    let rendered = serde_json::to_string_pretty(&Value::Object(root_obj))
        .map_err(|error| format!("Could not serialize .mcp.json: {error}"))?;
    fs::write(&mcp_path, format!("{rendered}\n"))
        .map_err(|error| format!("Could not write .mcp.json: {error}"))?;
    Ok(true)
}

fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        vec![".exe".into(), ".cmd".into(), ".bat".into(), String::new()]
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path_var) {
        for ext in &extensions {
            let candidate = dir.join(format!("{binary}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_sibling_episteme(start: &Path, max_levels: usize, venv_rel: &[&str; 3]) -> Option<PathBuf> {
    for ancestor in start.ancestors().take(max_levels) {
        let candidate = venv_rel.iter().fold(ancestor.join("episteme"), |acc, p| acc.join(p));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolve_episteme_binary(workspace_root: &Path) -> PathBuf {
    if let Ok(explicit) = std::env::var("EPISTEME_BIN") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let venv_rel = if cfg!(windows) {
        [".venv", "Scripts", "episteme.exe"]
    } else {
        [".venv", "bin", "episteme"]
    };
    let local_venv = venv_rel.iter().fold(workspace_root.to_path_buf(), |acc, p| acc.join(p));
    if local_venv.is_file() {
        return local_venv;
    }
    if let Some(found) = find_on_path("episteme") {
        return found;
    }
    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        if let Some(found) = find_sibling_episteme(Path::new(manifest_dir), 5, &venv_rel) {
            return found;
        }
    }
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(found) = find_sibling_episteme(&exe_path, 6, &venv_rel) {
            return found;
        }
    }
    PathBuf::from("episteme")
}

fn reserve_ephemeral_port() -> Result<u16, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| format!("Could not bind an ephemeral localhost port: {error}"))?;
    listener
        .local_addr()
        .map(|addr| addr.port())
        .map_err(|error| format!("Could not inspect ephemeral port: {error}"))
}

fn loopback_client() -> Result<Client, String> {
    loopback(REQUEST_TIMEOUT)
        .build()
        .map_err(|error| format!("Could not build loopback HTTP client: {error}"))
}

fn probe_projects(client: &Client, url: &str) -> Result<Option<String>, String> {
    let resp = client
        .get(format!("{url}/api/projects"))
        .send()
        .map_err(|error| format!("Episteme server did not respond: {error}"))?;
    if !resp.status().is_success() {
        return Err(format!("Episteme server returned HTTP {}", resp.status()));
    }
    let payload: ProjectsPayload =
        resp.json().map_err(|error| format!("Invalid /api/projects payload: {error}"))?;
    Ok(payload.active_id)
}

fn canonical_root(root: &Path) -> String {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()).to_string_lossy().into_owned()
}

impl EpistemeRuntime {
    pub fn start(&self, workspace_root: &Path) -> Result<EpistemeStatus, String> {
        let mcp_configured = ensure_lattice_workspace(workspace_root)?;
        let wanted = canonical_root(workspace_root);
        let client = loopback_client()?;

        {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "Episteme runtime lock was poisoned.".to_string())?;
            if let Some(proc) = guard.as_mut() {
                let alive = matches!(proc.child.try_wait(), Ok(None));
                if alive && proc.root == wanted {
                    if let Ok(active_id) = probe_projects(&client, &proc.url) {
                        proc.project_id = active_id.or_else(|| proc.project_id.clone());
                        proc.mcp_configured = mcp_configured;
                        return Ok(EpistemeStatus {
                            running: true,
                            url: Some(proc.url.clone()),
                            port: Some(proc.port),
                            workspace_root: Some(proc.root.clone()),
                            project_id: proc.project_id.clone(),
                            mcp_configured,
                        });
                    }
                }
                if let Some(mut previous) = guard.take() {
                    terminate_process_group(&mut previous.child);
                }
            }
        }

        let port = reserve_ephemeral_port()?;
        let url = format!("http://127.0.0.1:{port}");
        let binary = resolve_episteme_binary(workspace_root);
        let mut command = Command::new(&binary);
        command
            .arg("ui")
            .arg("--root")
            .arg(workspace_root)
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        in_new_process_group(&mut command);

        let mut child = command.spawn().map_err(|error| {
            format!(
                "Could not start Episteme (`{}`): {error}. Install Episteme or set EPISTEME_BIN.",
                binary.display()
            )
        })?;

        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let mut project_id = None;
        let mut ready = false;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("Episteme exited early during startup ({status})."));
            }
            if let Ok(pid) = probe_projects(&client, &url) {
                project_id = pid;
                ready = true;
                break;
            }
            thread::sleep(HEALTH_POLL_INTERVAL);
        }

        if !ready {
            terminate_process_group(&mut child);
            return Err("Timed out waiting for Episteme HTTP server to become ready.".to_string());
        }

        let proc = EpistemeProcess {
            root: wanted.clone(),
            port,
            url: url.clone(),
            project_id: project_id.clone(),
            mcp_configured,
            child,
        };
        let mut guard =
            self.inner.lock().map_err(|_| "Episteme runtime lock was poisoned.".to_string())?;
        *guard = Some(proc);
        Ok(EpistemeStatus {
            running: true,
            url: Some(url),
            port: Some(port),
            workspace_root: Some(wanted),
            project_id,
            mcp_configured,
        })
    }

    pub fn status(&self) -> EpistemeStatus {
        let Ok(mut guard) = self.inner.lock() else {
            return EpistemeStatus::default();
        };
        if let Some(proc) = guard.as_mut() {
            if matches!(proc.child.try_wait(), Ok(None)) {
                return EpistemeStatus {
                    running: true,
                    url: Some(proc.url.clone()),
                    port: Some(proc.port),
                    workspace_root: Some(proc.root.clone()),
                    project_id: proc.project_id.clone(),
                    mcp_configured: proc.mcp_configured,
                };
            }
            *guard = None;
        }
        EpistemeStatus::default()
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(mut proc) = guard.take() {
                terminate_process_group(&mut proc.child);
            }
        }
    }

    pub fn shutdown(&self) {
        self.stop();
    }

    fn base_url_for(&self, workspace_root: Option<&Path>) -> Result<String, String> {
        let current = self.status();
        if current.running {
            if let Some(root) = workspace_root {
                let wanted = canonical_root(root);
                if current.workspace_root.as_deref() == Some(wanted.as_str()) {
                    if let Some(url) = current.url {
                        return Ok(url);
                    }
                }
            } else if let Some(url) = current.url {
                return Ok(url);
            }
        }
        let root = workspace_root
            .ok_or_else(|| "Episteme sidecar is not running and no workspace was given.".to_string())?;
        let started = self.start(root)?;
        started.url.ok_or_else(|| "Episteme sidecar did not report a URL.".to_string())
    }

    pub fn post_json(
        &self, workspace_root: Option<&Path>, path: &str, body: Value,
    ) -> Result<Value, String> {
        let base = self.base_url_for(workspace_root)?;
        let client = loopback_client()?;
        let resp = client
            .post(format!("{base}{path}"))
            .json(&body)
            .send()
            .map_err(|error| format!("Episteme request to {path} failed: {error}"))?;
        let status = resp.status();
        let payload: Value = resp
            .json()
            .map_err(|error| format!("Invalid JSON response from Episteme {path}: {error}"))?;
        if !status.is_success() {
            let detail = payload
                .get("detail")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {status}"));
            return Err(detail);
        }
        Ok(payload)
    }

    pub fn get_json(&self, workspace_root: Option<&Path>, path: &str) -> Result<Value, String> {
        let base = self.base_url_for(workspace_root)?;
        let client = loopback_client()?;
        let resp = client
            .get(format!("{base}{path}"))
            .send()
            .map_err(|error| format!("Episteme request to {path} failed: {error}"))?;
        let status = resp.status();
        let payload: Value = resp
            .json()
            .map_err(|error| format!("Invalid JSON response from Episteme {path}: {error}"))?;
        if !status.is_success() {
            let detail = payload
                .get("detail")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {status}"));
            return Err(detail);
        }
        Ok(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_lattice_workspace_creates_gitignore_and_merges_mcp_json() {
        let root = std::env::temp_dir().join(format!("episteme_ws_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).expect("create tempdir");
        fs::write(root.join(".gitignore"), "target/\n").expect("write gitignore");
        fs::write(
            root.join(".mcp.json"),
            r#"{"mcpServers":{"other":{"command":"other-cli"}}}"#,
        )
        .expect("write mcp");

        assert!(ensure_lattice_workspace(&root).expect("first ensure"));
        assert!(ensure_lattice_workspace(&root).expect("idempotent ensure"));

        assert!(root.join(".episteme").is_dir());
        let gi = fs::read_to_string(root.join(".gitignore")).expect("read gitignore");
        assert_eq!(gi.matches(".episteme/").count(), 1);

        let mcp: Value = serde_json::from_str(
            &fs::read_to_string(root.join(".mcp.json")).expect("read mcp"),
        )
        .expect("parse mcp");
        assert_eq!(mcp["mcpServers"]["other"]["command"], "other-cli");
        assert_eq!(mcp["mcpServers"]["episteme"]["command"], "episteme");
        assert_eq!(
            mcp["mcpServers"]["episteme"]["args"],
            json!(["mcp", "all", "--profile", "core", "--root", "."])
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn runtime_defaults_to_stopped() {
        let rt = EpistemeRuntime::default();
        let st = rt.status();
        assert!(!st.running);
        assert!(st.url.is_none());
    }

    #[test]
    fn find_sibling_episteme_walks_ancestors_to_workspace_parent() {
        let root = std::env::temp_dir().join(format!("episteme_sib_{}", uuid::Uuid::new_v4()));
        let venv_rel = if cfg!(windows) {
            [".venv", "Scripts", "episteme.exe"]
        } else {
            [".venv", "bin", "episteme"]
        };
        let target = venv_rel.iter().fold(root.join("episteme"), |acc, p| acc.join(p));
        fs::create_dir_all(target.parent().expect("parent")).expect("create venv dir");
        fs::write(&target, b"").expect("write dummy binary");

        let nested_crate = root.join("lattice").join("src-tauri").join("lattice-core");
        fs::create_dir_all(&nested_crate).expect("create nested crate dir");

        let found = find_sibling_episteme(&nested_crate, 5, &venv_rel);
        assert_eq!(found.as_deref(), Some(target.as_path()));
        let _ = fs::remove_dir_all(&root);
    }
}
