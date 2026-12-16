//! The classic app's MCP host: a Unix socket (Linux) or named pipe (Windows)
//! that programs such as Claude Code and Codex connect to through
//! `lattice-mcp-bridge`, answering with what the windows show and doing what
//! they ask in the open projects.
//!
//! The protocol, the 14 tools the classic app offers (`Catalog::classic`) and
//! the rules each enforces are `lattice-mcp`'s, the code the native app runs.
//! What differs is where the windows live: here they are web pages, so each
//! call asks every page for its state (`pages`, two seconds each) instead of
//! reading it in process. macOS runs the native app, never this one.

mod pages;
// `generate_handler!` names each command by the module that declares it: the
// wrapper macros `#[tauri::command]` adds are not carried by a `pub use`.
pub(crate) mod panel;
mod survey;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use lattice_mcp::{
    hostfile,
    protocol::{self, Step},
    resources::{self, Subscriptions},
    server::{self, ClientId, Handler, Observer, Presence, SocketServer},
    session::{self, SessionFile},
    tools::{Action, Catalog, Effect},
    world::{ProjectView, WindowView, World},
};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::project_tab_groups::{ProjectTabGroups, TabWindow};
pub(crate) use pages::Pages;

/// How long a page has to answer for what it shows. A window that is slower
/// is named by its tabs alone, so one stuck page never holds up a call.
const PAGE_WAIT: Duration = Duration::from_secs(2);
/// A reveal or a board edit waits on the page's own work.
const PAGE_WORK_WAIT: Duration = Duration::from_secs(60);
/// How long a client waits for a call before it is told Lattice did not
/// answer: the bibliography services are the slowest thing here.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);
/// How often the host switch file is read for a change another process made
/// (`lattice-mcp-bridge setup` turns the host on).
const SWITCH_POLL: Duration = Duration::from_secs(1);

const CHANGED_EVENT: &str = "mcp-host-changed";

struct Running {
    socket: PathBuf,
    stopper: Arc<server::Stopper>,
    file: SessionFile,
    data: PathBuf,
}

#[derive(Clone)]
struct Client {
    id: ClientId,
    name: String,
}

#[derive(Default)]
struct Inner {
    running: Option<Running>,
    clients: Vec<Client>,
    panel: panel::Panel,
}

/// The host, held as Tauri state.
#[derive(Default)]
pub(crate) struct McpHost {
    pub pages: Pages,
    inner: Mutex<Inner>,
    /// Held while the listener is brought in line with the switch, so the
    /// watch and a switch press never both bind a socket.
    syncing: Mutex<()>,
    /// Window labels, the one used last at the end.
    used: Mutex<Vec<String>>,
}

impl McpHost {
    /// Not `inner`: on a `State<McpHost>` that name is tauri's `State::inner`,
    /// which answers the host itself. In a function's tail expression, lock
    /// through `app.state::<McpHost>()` rather than a `let host` local: this
    /// crate is on edition 2021, whose tail temporaries outlive the locals.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// This window is the one in use now.
    pub fn used(&self, label: &str) {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        used.retain(|kept| kept != label);
        used.push(label.to_owned());
    }

    /// Close the socket and take the session file away, with the clients.
    pub fn shutdown(&self) {
        let mut inner = self.lock();
        if let Some(running) = inner.running.take() {
            running.stopper.stop();
            session::remove(&running.data, &running.file);
        }
        inner.clients.clear();
    }

    pub fn forget_window(&self, label: &str) {
        self.pages.forget_window(label);
        self.used.lock().unwrap_or_else(PoisonError::into_inner).retain(|kept| kept != label);
    }
}

pub(crate) fn data_folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|error| format!("The data folder is unknown: {error}"))
}

/// The id a window goes by in a [`World`]: stable for its label, so an effect
/// finds the page it was routed to.
fn window_id(label: &str) -> u64 {
    label.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Once per launch, whether the host is on or not: the bridge at its fixed
/// path, the catalog it answers `tools/list` from when Lattice is closed,
/// the terminal's `PATH`, and the watch on the host switch.
pub(crate) fn start_up(app: &AppHandle) {
    // macOS runs the native app, which hosts for itself.
    if cfg!(target_os = "macos") {
        return;
    }
    let Ok(data) = data_folder(app) else { return };
    let bin = lattice_mcp::agents::link_path(&data).parent().map(Path::to_path_buf);
    if let Some(bin) = bin {
        lattice_core::terminal::set_path_prefix(bin);
    }
    // Packaged builds carry the bridge as a resource (scripts/prepare-mcp-bridge.mjs);
    // a development run has it beside the executable when cargo built it.
    let bridge = app
        .path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join("mcp-bridge").join(lattice_mcp::agents::BRIDGE))
        .into_iter()
        .chain(
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join(lattice_mcp::agents::BRIDGE))),
        )
        .find(|bridge| bridge.exists());
    let placing = data.clone();
    std::thread::spawn(move || {
        match bridge {
            Some(bridge) => {
                if let Err(error) = lattice_mcp::agents::repoint(&placing, &bridge) {
                    log::warn!("could not place the MCP bridge from {}: {error}", bridge.display());
                }
            }
            None => log::warn!("the MCP bridge is not in this build, so agents cannot connect"),
        }
        let catalog = Catalog::classic();
        let offline = json!({
            "initialize": protocol::initialize(&catalog),
            "tools": catalog.listed(),
        });
        if let Err(error) = session::write_catalog(&placing, &offline) {
            log::warn!("could not save the MCP tool catalog: {error}");
        }
    });
    let app = app.clone();
    std::thread::spawn(move || loop {
        sync(&app);
        std::thread::sleep(SWITCH_POLL);
    });
}

fn enabled(data: &Path) -> bool {
    hostfile::read(data) == Some(true)
}

/// Make the listener match the host switch file.
fn sync(app: &AppHandle) {
    let Ok(data) = data_folder(app) else { return };
    let host = app.state::<McpHost>();
    let _syncing = host.syncing.lock().unwrap_or_else(PoisonError::into_inner);
    let wanted = enabled(&data);
    let running = host.lock().running.is_some();
    if wanted && !running {
        start(app, &data);
    } else if !wanted && running {
        stop(app);
    }
}

pub(crate) fn set_enabled(app: &AppHandle, on: bool) -> Result<(), String> {
    let data = data_folder(app)?;
    hostfile::write(&data, on)?;
    sync(app);
    Ok(())
}

fn changed(app: &AppHandle) {
    let _ = app.emit(CHANGED_EVENT, ());
}

fn start(app: &AppHandle, data: &Path) {
    let host = app.state::<McpHost>();
    forget_dead_sockets(data);
    let token = server::new_token();
    let socket = match SocketServer::bind(data, &token) {
        Ok(socket) => socket,
        Err(error) => {
            // Left on, the switch would retry every second and log every time.
            let _ = hostfile::write(data, false);
            log::error!("MCP host did not start: the socket could not be bound: {error}");
            changed(app);
            return;
        }
    };
    let file = SessionFile {
        socket: socket.socket_path().to_path_buf(),
        token: token.clone(),
        pid: std::process::id(),
    };
    if let Err(error) = session::write(data, &file) {
        log::warn!("MCP session file not written; a client registered without a socket cannot find this session: {error}");
    }
    let stopper = Arc::new(socket.stopper());
    let handler: Handler = {
        let app = app.clone();
        Arc::new(move |client: ClientId, message: &Value| {
            let app = app.clone();
            let message = message.clone();
            tauri::async_runtime::block_on(async move {
                match tokio::time::timeout(REQUEST_TIMEOUT, answer(&app, client, &message)).await {
                    Ok(reply) => reply,
                    // A call that outran its wait still gets an answer, so the
                    // CLI hears back rather than waiting on a line never sent.
                    Err(_) => protocol::timeout(&message),
                }
            })
        })
    };
    let observer: Observer = {
        let app = app.clone();
        Arc::new(move |change| presence_changed(&app, change))
    };
    let path = file.socket.display().to_string();
    host.lock().running =
        Some(Running { socket: file.socket.clone(), stopper, file, data: data.to_owned() });
    std::thread::spawn(move || socket.serve(handler, observer));
    log::info!(
        "MCP host started: a client connects over {path} and presents this session's token."
    );
    changed(app);
}

/// The sockets a run that died left in the session folder hold no state. A
/// session file naming a process that still runs is another app's, whose
/// socket stays.
fn forget_dead_sockets(data: &Path) {
    if session::read(&session::path_in(data)).is_ok_and(|file| session::alive(file.pid)) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(server::session_dir(data)) else { return };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|extension| extension == "sock") {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn stop(app: &AppHandle) {
    app.state::<McpHost>().shutdown();
    log::info!("MCP host stopped: the socket is gone.");
    changed(app);
}

fn presence_changed(app: &AppHandle, change: Presence) {
    let host = app.state::<McpHost>();
    {
        let mut inner = host.lock();
        match change {
            Presence::Joined(id) => {
                if !inner.clients.iter().any(|client| client.id == id) {
                    inner.clients.push(Client { id, name: String::new() });
                }
            }
            Presence::Left(id) => {
                if let Some(at) = inner.clients.iter().position(|client| client.id == id) {
                    let client = inner.clients.remove(at);
                    log::info!("MCP client disconnected: {}", label(&client));
                }
            }
        }
    }
    changed(app);
}

fn label(client: &Client) -> String {
    if client.name.is_empty() {
        "MCP client".to_owned()
    } else {
        client.name.clone()
    }
}

/// The clients connected now, for the title bar.
pub(crate) fn clients(app: &AppHandle) -> Vec<Value> {
    app.state::<McpHost>()
        .lock()
        .clients
        .iter()
        .map(|client| json!({ "id": client.id, "name": label(client) }))
        .collect()
}

pub(crate) fn disconnect(app: &AppHandle, id: ClientId) {
    if let Some(running) = app.state::<McpHost>().lock().running.as_ref() {
        running.stopper.disconnect(id);
    }
}

/// This session's socket (a named pipe on Windows), while the host listens.
pub(crate) fn socket(app: &AppHandle) -> Option<PathBuf> {
    app.state::<McpHost>().lock().running.as_ref().map(|running| running.socket.clone())
}

fn tool_name(message: &Value) -> String {
    message
        .get("params")
        .and_then(|params| params.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Answer one message from a client.
async fn answer(app: &AppHandle, client: ClientId, message: &Value) -> Option<Value> {
    let host = app.state::<McpHost>();
    if let Some(name) = protocol::client_name(message) {
        let named = {
            let mut inner = host.lock();
            inner
                .clients
                .iter_mut()
                .find(|known| known.id == client)
                .map(|known| known.name = name.clone())
        };
        if named.is_some() {
            log::info!("MCP client connected: {name}");
            changed(app);
        }
    }
    let who = host
        .lock()
        .clients
        .iter()
        .find(|known| known.id == client)
        .map_or_else(|| "MCP client".to_owned(), label);
    // Only a tool call reads what the windows show; asking them on `initialize`,
    // `tools/list` or a ping would hold each up to the page wait per window.
    let calling = message.get("method").and_then(Value::as_str) == Some("tools/call");
    let (world, labels) =
        if calling { gather(app).await } else { (World::default(), HashMap::new()) };
    match protocol::handle(&Catalog::classic(), &world, message) {
        Step::Nothing => None,
        Step::Reply(value) => {
            if calling {
                log_call(&who, &tool_name(message), None, &value);
            }
            Some(value)
        }
        Step::Effect { id, tool, touched, effect: Effect { site, action } } => {
            let outcome = match action {
                Action::Reveal { path, line } => {
                    let asked = json!({ "root": site.root, "path": path, "line": line });
                    page_work(app, &labels, site.window, "reveal", asked)
                        .await
                        .map(|_| json!({ "revealed": path, "line": line }))
                }
                Action::CreateDocument { path } => {
                    let asked = json!({ "root": site.root, "action": "create", "path": path });
                    page_work(app, &labels, site.window, "document", asked).await
                }
                Action::DocumentTool { path, action, args } => {
                    let asked =
                        json!({ "root": site.root, "action": action, "path": path, "args": args });
                    page_work(app, &labels, site.window, "document", asked).await
                }
                action => {
                    let root = site.root;
                    tauri::async_runtime::spawn_blocking(move || perform(&root, action))
                        .await
                        .unwrap_or_else(|error| Err(format!("The call stopped early: {error}")))
                }
            };
            let value = match &outcome {
                Ok(result) => protocol::tool_result(result),
                Err(reason) => protocol::tool_error(reason),
            };
            log_call(&who, &tool, touched.as_deref(), &value);
            Some(protocol::response(id, value))
        }
        // Nothing is waiting for a program here: notes are sent to programs
        // from the native app.
        Step::Resource { id, call } => {
            let program = host
                .lock()
                .clients
                .iter()
                .find(|known| known.id == client)
                .map(|known| known.name.clone())
                .unwrap_or_default();
            // This app never sends a note to a program, so it has no
            // subscriptions to keep: the answer is all a program needs.
            Some(resources::answer(id, call, &world, client, &program, &Subscriptions::new()))
        }
        // The classic catalog adds no tool only a window of the native app
        // can answer.
        Step::Host { id, .. } => {
            Some(protocol::response(id, protocol::tool_error("That tool is not available here.")))
        }
    }
}

async fn page_work(
    app: &AppHandle, labels: &HashMap<u64, String>, window: u64, kind: &str, payload: Value,
) -> Result<Value, String> {
    let label = labels.get(&window).ok_or("That window is gone.")?;
    app.state::<McpHost>().pages.ask(app, label, kind, payload, PAGE_WORK_WAIT).await
}

/// Run an action that needs no window, in the project folder the call named:
/// the code the native app runs.
fn perform(root: &Path, action: Action) -> Result<Value, String> {
    match action {
        Action::WriteFile { relative, content } => {
            lattice_core::project::write_text(root, &relative, &content)?;
            Ok(json!({ "written": relative }))
        }
        Action::Literature(request) => request.run_naming_bibliography(root),
        // A key the app has no label for stands as written.
        Action::ListAnnotations { status, path } => {
            lattice_mcp::annotations::listing(root, status, path.as_deref(), &|_| None)
        }
        _ => Err("That call is not a background action.".to_owned()),
    }
}

fn same_folder(left: &Path, right: &Path) -> bool {
    left == right
        || matches!((left.canonicalize(), right.canonicalize()), (Ok(left), Ok(right)) if left == right)
}

/// Every window's view of its projects, from the one used least to the one
/// used last, and each window's label by its id. A window whose page does not
/// answer within [`PAGE_WAIT`] is named by its tabs alone.
async fn gather(app: &AppHandle) -> (World, HashMap<u64, String>) {
    let host = app.state::<McpHost>();
    let mut tabs = app.state::<ProjectTabGroups>().windows();
    // A browser tab's window is never saved in the tab groups: it is named by
    // the folder its session opened with until its page answers.
    for (label, root) in app.state::<crate::browser_host::BrowserHost>().live_windows() {
        if tabs.iter().all(|window| window.label != label) {
            let name = root
                .as_ref()
                .and_then(|root| root.file_name())
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            tabs.push(TabWindow {
                label,
                tabs: root.iter().map(|root| (name.clone(), root.clone())).collect(),
                active: root,
            });
        }
    }
    let used = host.used.lock().unwrap_or_else(PoisonError::into_inner).clone();
    tabs.sort_by_key(|window| {
        used.iter().position(|label| *label == window.label).map_or(0, |at| at + 1)
    });
    let asks = tabs
        .iter()
        .map(|window| host.pages.ask(app, &window.label, "state", Value::Null, PAGE_WAIT));
    let answers = futures_util::future::join_all(asks).await;
    let mut windows = Vec::new();
    let mut labels = HashMap::new();
    for (window, answer) in tabs.into_iter().zip(answers) {
        let id = window_id(&window.label);
        let live = answer
            .ok()
            .and_then(|answer| Some((survey::root_of(&answer)?, survey::survey(&answer))));
        let mut projects: Vec<ProjectView> = window
            .tabs
            .iter()
            .map(|(name, root)| ProjectView { name: name.clone(), root: root.clone(), live: None })
            .collect();
        let shown_root = live.as_ref().map(|(root, _)| PathBuf::from(root)).or(window.active);
        let mut shown = shown_root
            .as_ref()
            .and_then(|root| projects.iter().position(|view| same_folder(&view.root, root)));
        if let (Some((root, survey)), shown_root) = (live, shown_root) {
            let at = shown.unwrap_or_else(|| {
                let root = shown_root.unwrap_or_else(|| PathBuf::from(&root));
                let name = root.file_name().map_or_else(
                    || root.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                projects.push(ProjectView { name, root, live: None });
                projects.len() - 1
            });
            projects[at].live = Some(survey);
            shown = Some(at);
        }
        labels.insert(id, window.label);
        windows.push(WindowView { id, projects, shown });
    }
    (World { windows }, labels)
}

/// Log a call and how it ended, with the client and the path it touched,
/// never what the call carried. `value` is a tool's result or the whole
/// response that carries one.
fn log_call(who: &str, tool: &str, touched: Option<&str>, value: &Value) {
    if tool.is_empty() {
        return;
    }
    let result = value.get("result").unwrap_or(value);
    let refused = result.get("isError").and_then(Value::as_bool).unwrap_or(false)
        || value.get("error").is_some();
    let outcome = if refused { "refused" } else { "ok" };
    let detail = match touched {
        Some(path) => format!("{who} · {tool} · {path} · {outcome}"),
        None => format!("{who} · {tool} · {outcome}"),
    };
    let reason = result
        .get("content")
        .and_then(|content| content.get(0))
        .and_then(|content| content.get("text"))
        .and_then(Value::as_str)
        .or_else(|| {
            value.get("error").and_then(|error| error.get("message")).and_then(Value::as_str)
        });
    match reason {
        Some(reason) if refused => log::warn!("MCP tool call: {detail}: {reason}"),
        _ => log::info!("MCP tool call: {detail}"),
    }
}
