//! Windows, the browser handoff, and app-level chores (logs, restart).

use super::run_blocking;
use crate::app_state::AppState;
use crate::browser_host;
use crate::{fs_watch, project, title_bar, window_chrome};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State, WebviewWindow, Window};
use tauri_plugin_opener::OpenerExt;

/// What `open_project_window` did, so the caller can tell "opened" from
/// "the project was already open over there".
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenedProjectWindow {
    label: String,
    /// True when an existing window was raised instead of a new one created.
    focused_existing: bool,
    /// The asking window opens the project itself, as "Open in this window"
    /// does: a headless host's tab (`open_in_this_tab`); absent everywhere else.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    open_here: bool,
}

const SHOWN_IN_ANOTHER_TAB: &str =
    "This project is open in another browser tab. Close that tab, then open the project here.";

/// A headless host keeps one workspace, in the tab its writer has, so a
/// project that tab asks for opens in it rather than in a new workspace and
/// tab. One another workspace shows stays there: taking it would drop that
/// tab's unsaved edits, and only the window giving a project up can move it
/// (`project_tabs`). A headless host opens no second workspace of its own,
/// so that is a guard rather than a path a writer takes.
fn open_in_this_tab(
    state: &AppState, label: &str, root: &Path,
) -> Result<OpenedProjectWindow, String> {
    let showing = state.window_showing(root);
    if showing.as_deref().is_some_and(|showing| showing != label) {
        return Err(SHOWN_IN_ANOTHER_TAB.to_string());
    }
    // Already this tab's project, or one it opens now.
    let focused_existing = showing.is_some();
    let label = label.to_string();
    Ok(OpenedProjectWindow { label, focused_existing, open_here: !focused_existing })
}

/// Pick a free `project-N` label.
///
/// Reusing the lowest free index rather than a running counter keeps the label
/// stable across close-and-reopen, which is what lets the window-state plugin
/// restore the size and position the writer last gave that slot.
fn next_project_window_label(is_taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|index| format!("project-{index}"))
        .find(|label| !is_taken(label))
        .expect("an unused window label always exists")
}

pub(super) fn free_project_window_label(app: &AppHandle, state: &AppState) -> String {
    // A tab transfer claims its new label before creating the native window.
    next_project_window_label(|label| {
        app.get_webview_window(label).is_some() || state.root_for(label).ok().flatten().is_some()
    })
}

/// Show `root` in a new desktop window. The window is bound before it is
/// built: it asks for its project during startup, which must already resolve.
/// When `initial_file` is given, the page opens that file in front on startup.
pub(crate) fn open_desktop_window(
    app: &AppHandle, state: &AppState, root: PathBuf, initial_file: Option<String>,
) -> Result<(String, WebviewWindow), String> {
    let label = free_project_window_label(app, state);
    state.bind_window(&label, root)?;
    let open_requests = app.try_state::<crate::open_request::OpenRequests>();
    if let (Some(requests), Some(file)) = (open_requests.as_deref(), initial_file) {
        requests.set_initial_file(&label, file);
    }
    match crate::workspace_window(app, &label, false) {
        Ok(window) => Ok((label, window)),
        Err(error) => {
            if let Some(requests) = open_requests {
                requests.forget_window(&label);
            }
            state.abandon_window(&label);
            Err(format!("Could not open a new Lattice window: {error}"))
        }
    }
}

/// Raise the window already showing `root` (and reveal `initial_file` if
/// given), or open a new window for `root`. Serialized through
/// `open_requests.window_open_lock` so concurrent launches cannot pass
/// `window_showing` together and open two windows on the same project or race
/// for the same `project-N` label.
pub(crate) async fn raise_or_open_project_window(
    app: &AppHandle, state: &AppState, open_requests: &crate::open_request::OpenRequests,
    browser: &browser_host::BrowserHost, root: PathBuf, initial_file: Option<String>,
    from_browser: bool,
) -> Result<OpenedProjectWindow, String> {
    let _guard = open_requests.window_open_lock.lock().await;

    if let Some(label) = state.window_showing(&root) {
        // That window has shown the project all along, so it is told to
        // rescan: opening a project shows the folder as it is now, even when
        // its watcher missed a change.
        let raised = if label.starts_with("browser-") {
            browser.reopen_window(app, &label)?
        } else if let Some(existing) = app.get_webview_window(&label) {
            crate::open_request::bring_to_front(&existing);
            true
        } else {
            false
        };
        if raised {
            fs_watch::announce_reopened(&super::WindowEvents(app.clone()), &root);
            if let Some(file) = initial_file {
                crate::open_request::reveal_in_window(app, &label, &root, file);
            }
            return Ok(OpenedProjectWindow { label, focused_existing: true, open_here: false });
        }
        // The binding outlived its window. Drop it and open a fresh one.
        state.release_window(&label);
    }

    let label = if from_browser {
        // A browser tab opens the project in a new tab.
        browser.open_project(app, state, root)?
    } else {
        let (label, created) = open_desktop_window(app, state, root, initial_file)
            .map_err(|error| format!("Could not open a new window: {error}"))?;
        crate::open_request::bring_to_front(&created);
        label
    };
    Ok(OpenedProjectWindow { label, focused_existing: false, open_here: false })
}

/// Open a project in a window of its own.
///
/// A project may only be open in one window at a time. Two windows on one
/// project would run separate builds into the same output directory, hold two
/// LaTeX language servers over the same files, and each believe its own view of
/// the file tree was current — so a request for a project that is already open
/// raises that window instead of duplicating it.
#[tauri::command]
pub async fn open_project_window(
    app: AppHandle, window: Window, state: State<'_, AppState>,
    open_requests: State<'_, crate::open_request::OpenRequests>,
    browser: State<'_, browser_host::BrowserHost>, path: String, initial_file: Option<String>,
) -> Result<OpenedProjectWindow, String> {
    // Opened here, before any window exists, so a project that cannot be read
    // reports the failure into the window the writer is looking at rather than
    // flashing up a broken new one.
    let snapshot = run_blocking("Project opening", move || project::open(Path::new(&path))).await?;
    let root = PathBuf::from(&snapshot.root);
    if browser_host::launched_headless() && window.label().starts_with("browser-") {
        return open_in_this_tab(&state, window.label(), &root);
    }
    raise_or_open_project_window(
        &app,
        &state,
        &open_requests,
        &browser,
        root,
        initial_file,
        window.label().starts_with("browser-"),
    )
    .await
}

/// Hand this workspace to the default browser at the local address. The
/// frontend saves first; a native WebKit window closes itself afterwards.
#[tauri::command]
pub fn open_in_browser(
    app: AppHandle, browser: State<'_, browser_host::BrowserHost>, state: State<'_, AppState>,
    window: Window,
) -> Result<(), String> {
    browser.open_in_browser(&app, &state, window.label())
}

/// Give a browser tab's workspace back to a Lattice window on this Mac.
#[tauri::command]
pub fn return_to_desktop(
    app: AppHandle, browser: State<'_, browser_host::BrowserHost>, state: State<'_, AppState>,
    window: Window,
) -> Result<(), String> {
    if !window.label().starts_with("browser-") {
        return Err("This workspace is already open in the Lattice app.".to_string());
    }
    browser.return_to_desktop(&app, &state, window.label())
}

pub(crate) fn app_log_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_log_dir()
        .map_err(|error| format!("Could not resolve the log folder: {error}"))?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("Could not create the log folder: {error}"))?;
    Ok(dir)
}

/// Folder containing the rotating `lattice.log` files written by tauri-plugin-log.
/// Created on demand so "Open log folder" works even before the first write.
#[tauri::command]
pub fn get_app_log_dir(app: AppHandle) -> Result<String, String> {
    Ok(app_log_dir(&app)?.to_string_lossy().to_string())
}

/// Open only Lattice's log directory from the privileged side. Granting the
/// WebView opener:allow-open-path would let compromised frontend code launch
/// any local path through its registered application.
#[tauri::command]
pub fn open_app_log_dir(app: AppHandle) -> Result<(), String> {
    browser_host::require_desktop()?;
    app.opener()
        .open_path(app_log_dir(&app)?.to_string_lossy(), None::<&str>)
        .map_err(|error| format!("Could not open the log folder: {error}"))
}

/// Keep the native window's appearance and backing in step with the web
/// app's theme; answers what the window's backing became.
#[tauri::command]
pub fn set_window_material(
    window: WebviewWindow, material: window_chrome::WindowMaterial,
) -> window_chrome::WindowBacking {
    window_chrome::apply_window_material(&window, &material)
}

/// A double-click on the web title bar: the system's title-bar action.
#[tauri::command]
pub fn title_bar_double_click(window: WebviewWindow) {
    title_bar::perform_double_click(&window);
}

#[tauri::command]
pub async fn sample_screen_color(app: AppHandle) -> Result<Option<String>, String> {
    window_chrome::sample_screen_color(&app).await
}

#[cfg(test)]
mod tests {
    use super::{next_project_window_label, open_in_this_tab, SHOWN_IN_ANOTHER_TAB};
    use crate::app_state::AppState;
    use crate::test_support::TempDir;

    #[test]
    fn window_labels_reuse_the_lowest_free_slot() {
        let taken = ["project-1", "project-3"];
        let is_taken = |label: &str| taken.contains(&label);

        // Stable labels are what let the window-state plugin restore the size
        // and position the writer gave that slot.
        assert_eq!(next_project_window_label(is_taken), "project-2");
        assert_eq!(next_project_window_label(|_| false), "project-1");
    }

    #[test]
    fn a_headless_tab_opens_a_project_in_itself_unless_another_tab_has_it() {
        let (a, b) = (TempDir::new("headless-tab-a"), TempDir::new("headless-tab-b"));
        let state = AppState::from_environment();
        state.bind_window("browser-1", a.to_path_buf()).unwrap();
        let reply = |root: &TempDir| {
            open_in_this_tab(&state, "browser-1", root)
                .map(|opened| serde_json::to_value(opened).unwrap())
        };
        // No new workspace: the tab is told to take the project itself.
        let here =
            serde_json::json!({ "label": "browser-1", "focusedExisting": false, "openHere": true });
        assert_eq!(reply(&b), Ok(here));
        // Its own project is already where it asked for it.
        assert_eq!(
            reply(&a),
            Ok(serde_json::json!({ "label": "browser-1", "focusedExisting": true }))
        );
        state.bind_window("browser-2", b.to_path_buf()).unwrap();
        assert_eq!(reply(&b), Err(SHOWN_IN_ANOTHER_TAB.to_string()));
    }

    #[test]
    fn every_other_reply_is_what_it_was() {
        let opened = super::OpenedProjectWindow {
            label: "project-2".into(),
            focused_existing: false,
            open_here: false,
        };
        assert_eq!(
            serde_json::to_value(opened).unwrap(),
            serde_json::json!({ "label": "project-2", "focusedExisting": false })
        );
    }
}
