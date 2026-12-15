//! Cold-start file arguments, single-instance handoff, and loose-folder
//! confirmation state for desktop windows.

use crate::app_state::{AppState, MAIN_WINDOW_LABEL};
use crate::browser_host;
use crate::ipc;
use crate::mcp_host;
use crate::project::{self, SharedFolderKind};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

const CONFIRM_OPEN_EVENT: &str = "open-target-confirm";

/// A resolved file/folder target whose project root is a shared or system
/// folder (Home, Desktop, Downloads, Documents, drive root, or Temp) waiting
/// for the user's explicit confirmation before `.research/` is created.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingOpenConfirmation {
    pub project_root: String,
    pub file: Option<String>,
    pub kind: SharedFolderKind,
}

#[derive(Default)]
pub(crate) struct OpenRequests {
    /// Relative file path to bring in front once a window finishes `initial_project`.
    initial_files: Mutex<HashMap<String, String>>,
    /// Loose/shared folder confirmation waiting for a freshly booted window.
    pending_confirmations: Mutex<HashMap<String, PendingOpenConfirmation>>,
    /// Serializes raise-or-open window lookups and bindings so concurrent
    /// launches (for example, Explorer opening two selected `.tex` files at
    /// once) cannot open two windows on the same project or race on a label.
    pub(crate) window_open_lock: tokio::sync::Mutex<()>,
}

impl OpenRequests {
    pub(crate) fn set_initial_file(&self, window: &str, file: String) {
        self.initial_files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(window.to_string(), file);
    }

    pub(crate) fn take_initial_file(&self, window: &str) -> Option<String> {
        self.initial_files.lock().unwrap_or_else(PoisonError::into_inner).remove(window)
    }

    pub(crate) fn set_pending_confirmation(&self, window: &str, pending: PendingOpenConfirmation) {
        self.pending_confirmations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(window.to_string(), pending);
    }

    pub(crate) fn take_pending_confirmation(
        &self, window: &str,
    ) -> Option<PendingOpenConfirmation> {
        self.pending_confirmations.lock().unwrap_or_else(PoisonError::into_inner).remove(window)
    }

    pub(crate) fn forget_window(&self, window: &str) {
        self.initial_files.lock().unwrap_or_else(PoisonError::into_inner).remove(window);
        self.pending_confirmations.lock().unwrap_or_else(PoisonError::into_inner).remove(window);
    }
}

/// Read and consume any loose/shared-folder open confirmation queued for this
/// window at cold start.
#[tauri::command]
pub(crate) fn take_pending_open_confirmation(
    window: tauri::Window, open_requests: tauri::State<'_, OpenRequests>,
) -> Option<PendingOpenConfirmation> {
    open_requests.take_pending_confirmation(window.label())
}

/// Bring a desktop window to the foreground, working around Windows'
/// foreground-lock restriction (where `SetForegroundWindow` alone can leave the
/// window flashing in the taskbar when handed off from a second instance).
pub(crate) fn bring_to_front(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    #[cfg(windows)]
    {
        // Briefly promoting to HWND_TOPMOST then clearing it puts the window at
        // the top of the normal Z-order even when Windows' foreground lock
        // blocks a plain SetForegroundWindow call.
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.set_always_on_top(false);
    }
    #[cfg(not(windows))]
    {
        let _ = window.set_focus();
    }
}

/// Ask an already-open window's page to open and reveal `file` in the editor
/// without moving the cursor if the file is already open.
pub(crate) fn reveal_in_window(app: &AppHandle, label: &str, root: &Path, file: String) {
    let app = app.clone();
    let label = label.to_string();
    let root_str = root.to_string_lossy().to_string();
    tauri::async_runtime::spawn(async move {
        let host = app.state::<mcp_host::McpHost>();
        let payload = json!({ "root": root_str, "path": file });
        if let Err(error) =
            host.pages.ask(&app, &label, "reveal", payload, Duration::from_secs(10)).await
        {
            log::warn!(target: "lattice::app", "Could not reveal file in {label}: {error}");
        }
    });
}

/// Check CLI arguments on cold start (when `LATTICE_PROJECT` is unset and not
/// running as `--browser-host`). Returns `true` when a CLI open target was
/// consumed (meaning saved tab groups should NOT be restored on this launch).
pub(crate) fn apply_startup_open_arg(state: &AppState, open_requests: &OpenRequests) -> bool {
    let cwd = std::env::current_dir().ok();
    let Some(path) = project::cli_open_path(std::env::args_os().skip(1), cwd.as_deref()) else {
        return false;
    };
    let resolved = match project::resolve_open_target(&path) {
        Ok(resolved) => resolved,
        Err(error) => {
            log::warn!(target: "lattice::app", "Ignoring launch path {}: {error}", path.display());
            return false;
        }
    };
    if let Some(kind) = resolved.confirmation {
        open_requests.set_pending_confirmation(
            MAIN_WINDOW_LABEL,
            PendingOpenConfirmation {
                project_root: resolved.project_root.to_string_lossy().to_string(),
                file: resolved.file,
                kind,
            },
        );
        return true;
    }
    if let Err(error) = state.bind_window(MAIN_WINDOW_LABEL, resolved.project_root) {
        log::warn!(target: "lattice::app", "Could not bind launch project: {error}");
        return false;
    }
    if let Some(file) = resolved.file {
        open_requests.set_initial_file(MAIN_WINDOW_LABEL, file);
    }
    true
}

fn pick_foreground_workspace_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        return Some(window);
    }
    app.webview_windows()
        .into_iter()
        .find(|(label, _)| crate::is_workspace_window(label))
        .map(|(_, window)| window)
}

/// Handle arguments forwarded from a second Lattice instance (for example,
/// double-clicking a `.tex` file while Lattice is already running).
///
/// Offloaded onto the async runtime so filesystem scanning and
/// `WebviewWindowBuilder::build` never run synchronously inside Windows'
/// `WM_COPYDATA` window procedure (which Tauri documents can deadlock).
pub(crate) fn handle_single_instance(app: &AppHandle, argv: Vec<String>, cwd: String) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        handle_single_instance_async(&app, argv, cwd).await;
    });
}

async fn handle_single_instance_async(app: &AppHandle, argv: Vec<String>, cwd: String) {
    let cwd_path = (!cwd.is_empty()).then(|| Path::new(&cwd));
    let Some(path) = project::cli_open_path(argv.iter().skip(1), cwd_path) else {
        if let Some(window) = pick_foreground_workspace_window(app) {
            bring_to_front(&window);
        }
        return;
    };

    let resolved = match tauri::async_runtime::spawn_blocking(move || {
        let result = project::resolve_open_target(&path);
        (path, result)
    })
    .await
    {
        Ok((_, Ok(resolved))) => resolved,
        Ok((path, Err(error))) => {
            log::warn!(
                target: "lattice::app",
                "Ignoring single-instance path {}: {error}",
                path.display()
            );
            if let Some(window) = pick_foreground_workspace_window(app) {
                bring_to_front(&window);
            }
            return;
        }
        Err(error) => {
            log::warn!(target: "lattice::app", "Single-instance resolve task failed: {error}");
            return;
        }
    };

    let state = app.state::<AppState>();
    let open_requests = app.state::<OpenRequests>();

    if let Some(kind) = resolved.confirmation {
        let pending = PendingOpenConfirmation {
            project_root: resolved.project_root.to_string_lossy().to_string(),
            file: resolved.file,
            kind,
        };
        if let Some(window) = pick_foreground_workspace_window(app) {
            bring_to_front(&window);
            let _ = app.emit_to(window.label(), CONFIRM_OPEN_EVENT, pending);
        } else {
            open_requests.set_pending_confirmation(MAIN_WINDOW_LABEL, pending);
            let _ = crate::show_desktop_window(app);
        }
        return;
    }

    let browser = app.state::<browser_host::BrowserHost>();
    if let Err(error) = ipc::windows::raise_or_open_project_window(
        app,
        &state,
        &open_requests,
        &browser,
        resolved.project_root,
        resolved.file,
        false,
    )
    .await
    {
        log::error!(target: "lattice::app", "Could not open window for file handoff: {error}");
    }
}
