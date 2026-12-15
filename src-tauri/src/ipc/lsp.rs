//! The language servers behind the editor's code help: the web view runs the
//! LSP client and these commands only start the server process, pass its
//! messages through and stop it (`lsp_host.rs`).

use super::{current_root, pinned_root, run_blocking};
use crate::app_state::AppState;
use crate::commands::{python_server_launch, ruff_server_launch, ServerLaunch};
use crate::python_env::{
    discover, login_shell_python_environment, pick, EnvKind, PythonEnv, Search,
};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{Emitter, State, Window};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonEnvironment {
    /// The interpreter the writer's choice is kept by.
    python: String,
    /// What `ty` is given to read packages from.
    ty: String,
    /// `Python 3.12 · .venv`.
    label: String,
    name: String,
    kind: &'static str,
    version: Option<String>,
}

impl From<&PythonEnv> for PythonEnvironment {
    fn from(env: &PythonEnv) -> Self {
        Self {
            python: env.python.to_string_lossy().into_owned(),
            ty: env.ty.to_string_lossy().into_owned(),
            label: env.label(),
            name: env.name.clone(),
            kind: match env.kind {
                EnvKind::Uv => "uv",
                EnvKind::Venv => "venv",
                EnvKind::Conda => "conda",
                EnvKind::Pyenv => "pyenv",
                EnvKind::UvManaged => "uv-managed",
                EnvKind::System => "system",
            },
            version: env.version.clone(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonEnvironments {
    envs: Vec<PythonEnvironment>,
    /// The one the Run button's order picks, or the writer's `chosen` one
    /// while it is still there.
    current: Option<PythonEnvironment>,
}

/// Every Python environment the project can use and which one is in effect.
#[tauri::command]
pub async fn python_environments(
    state: State<'_, AppState>, window: Window, project_root: String, chosen: Option<String>,
) -> Result<PythonEnvironments, String> {
    let root = pinned_root(&state, &window, &project_root, "the Python environments were read")?;
    run_blocking("Python environments", move || {
        let login = login_shell_python_environment();
        let found = discover(&Search {
            root,
            login_path: login.get("PATH").cloned(),
            home: std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from),
            conda_prefix: login.get("CONDA_PREFIX").map(PathBuf::from),
        });
        let current = pick(&found, chosen.as_deref().map(std::path::Path::new)).map(Into::into);
        Ok(PythonEnvironments { envs: found.iter().map(Into::into).collect(), current })
    })
    .await
}

/// Start the `ty` or `ruff` server of this window's project as `session_id`,
/// which the web view chose so it can listen before the first message.
/// Messages arrive as `lsp-message` events; the end of the output as `lsp-exit`.
#[tauri::command]
pub async fn lsp_start(
    state: State<'_, AppState>, window: Window, project_root: String, session_id: String,
    server: String,
) -> Result<(), String> {
    let root = pinned_root(&state, &window, &project_root, "the language server started")?;
    let sessions = std::sync::Arc::clone(&state.project(&root).lsp);
    run_blocking("Language server start", move || {
        let login = login_shell_python_environment();
        let launch: ServerLaunch = match server.as_str() {
            "ty" => python_server_launch(&login)?,
            "ruff" => ruff_server_launch(&login)?,
            other => return Err(format!("Unknown language server: {other}")),
        };
        let heard = window.clone();
        let heard_id = session_id.clone();
        let left = window;
        let left_id = session_id.clone();
        let mut sessions =
            sessions.lock().map_err(|_| "The language servers are unavailable.".to_string())?;
        sessions.start(
            &session_id,
            &launch,
            &root,
            move |message| {
                let _ = heard.emit(
                    "lsp-message",
                    serde_json::json!({ "sessionId": heard_id, "message": message }),
                );
            },
            move |reason| {
                let _ = left.emit(
                    "lsp-exit",
                    serde_json::json!({ "sessionId": left_id, "reason": reason }),
                );
            },
        )
    })
    .await
}

/// Send one JSON message to a running server.
#[tauri::command]
pub async fn lsp_send(
    state: State<'_, AppState>, window: Window, session_id: String, message: String,
) -> Result<(), String> {
    let root = current_root(&state, &window)?;
    let writer = state
        .project(&root)
        .lsp
        .lock()
        .map_err(|_| "The language servers are unavailable.".to_string())?
        .writer(&session_id)
        .ok_or_else(|| "The language server is not running.".to_string())?;
    // A server that stopped reading blocks the write, so it waits off the reactor.
    tauri::async_runtime::spawn_blocking(move || writer.send(&message))
        .await
        .map_err(|error| format!("The language server task stopped unexpectedly: {error}"))?
}

/// Stop a server, and what it started.
#[tauri::command]
pub async fn lsp_stop(
    state: State<'_, AppState>, window: Window, session_id: String,
) -> Result<(), String> {
    let root = current_root(&state, &window)?;
    let sessions = std::sync::Arc::clone(&state.project(&root).lsp);
    tauri::async_runtime::spawn_blocking(move || {
        if let Ok(mut sessions) = sessions.lock() {
            sessions.stop(&session_id);
        }
    })
    .await
    .map_err(|error| format!("The language server task stopped unexpectedly: {error}"))
}
