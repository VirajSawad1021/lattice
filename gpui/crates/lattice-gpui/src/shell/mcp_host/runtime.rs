//! The host's runtime: the listener (a Unix socket or a Windows named pipe),
//! the queue the connection threads hand messages to, the clients connected,
//! and what a call reads and changes in the windows.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Context, Entity, EntityId, Global, Task,
    WeakEntity, Window,
};
use serde_json::{Value, json};

use super::discussion as discussion_tools;
use crate::mcp::{
    server::{self, ClientId, Handler, Observer, Presence, SocketServer},
    session::{self, SessionFile},
};

use crate::{agent_panels, interface, shell::Shell};
use crate::{
    app_log::{self, Level, NewEntry},
    mcp::{
        annotations as annotation_list,
        protocol::{self, Step},
        resources::{self, Subscriptions},
        tools::{Action, Effect, Native, interface::InterfaceCall},
        world::World,
    },
};

/// How long a client waits for a call before it is told Lattice did not
/// answer: the bibliography services are the slowest thing here.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);

/// A session of the host: the socket a client connects to and the token its
/// first line must carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub socket: PathBuf,
    pub token: String,
}

/// The connections that subscribed to the requests resource. Connection ids
/// are numbered per session, so a session starts with none.
static SUBSCRIPTIONS: Subscriptions = Subscriptions::new();

/// How long a note's save may take before the program is told of it anyway.
const SAVE_PATIENCE: Duration = Duration::from_secs(5);

struct Running {
    session: Session,
    stopper: Arc<server::Stopper>,
    /// Where the session file was written, so only this run removes it.
    file: SessionFile,
    data: PathBuf,
}

/// A client connected now, as the title bar lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: ClientId,
    /// What it called itself in `initialize`; empty until it has.
    pub name: String,
}

impl Client {
    /// The name the title bar and the log use.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            "MCP client".to_string()
        } else {
            self.name.clone()
        }
    }
}

/// One thing the socket threads hand the app.
enum Inbound {
    Message {
        client: ClientId,
        message: Value,
        reply: std::sync::mpsc::Sender<Option<Value>>,
    },
    Presence(Presence),
}

/// The app's host, and the windows that may answer a call.
struct Service {
    /// The windows that may answer, the one used last at the end.
    shells: Vec<ShellWindow>,
    /// The listener and the channel it hands messages to.
    running: Option<Running>,
    inbox: Option<mpsc::UnboundedSender<Inbound>>,
    _consumer: Option<Task<()>>,
    clients: Vec<Client>,
}

impl Global for Service {}

/// A window that may answer a call: its shell and the window a reveal needs.
#[derive(Clone)]
struct ShellWindow {
    shell: WeakEntity<Shell>,
    window: AnyWindowHandle,
}

fn service(cx: &App) -> &Service {
    cx.global::<Service>()
}

fn service_mut(cx: &mut App) -> &mut Service {
    cx.global_mut::<Service>()
}

/// Remember that this window may answer calls, and follow when it is used:
/// a call that names no project goes to the window used last.
/// Installation, so on every one.
pub(super) fn register(window: &mut Window, cx: &mut Context<Shell>) -> gpui::Subscription {
    let shell = ShellWindow {
        shell: cx.entity().downgrade(),
        window: window.window_handle(),
    };
    if !cx.has_global::<Service>() {
        cx.set_global(Service {
            shells: Vec::new(),
            running: None,
            inbox: None,
            _consumer: None,
            clients: Vec::new(),
        });
    }
    prepare_for_agents();
    let service = service_mut(cx);
    service.shells.retain(|kept| kept.shell.upgrade().is_some());
    let id = shell.shell.entity_id();
    if !service
        .shells
        .iter()
        .any(|kept| kept.shell.entity_id() == id)
    {
        service.shells.push(shell);
    }
    sync(cx);
    cx.observe_window_activation(window, move |_, window, cx| {
        if window.is_window_active() {
            used(id, cx);
        }
    })
}

/// What an agent needs in place whether or not the host is on, once per
/// launch: the link every registration names, pointed at this app's own
/// bridge, and the catalog the bridge answers `tools/list` from when Lattice
/// is not running. Off the main thread: neither is needed to draw anything.
fn prepare_for_agents() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let data = crate::structured::resources::app_dirs().data;
        // macOS links to the app's bridge; Windows and Linux copy it
        // (`agents::repoint`), as a link needs developer mode on Windows.
        let bridge = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join(crate::mcp::agents::BRIDGE)));
        std::thread::spawn(move || {
            if let Some(bridge) = bridge.filter(|bridge| bridge.exists())
                && let Err(error) = crate::mcp::agents::repoint(&data, &bridge)
            {
                log::warn!(
                    "could not place the MCP bridge from {}: {error}",
                    bridge.display()
                );
            }
            let catalog = json!({
                "initialize": protocol::initialize(crate::mcp::tools::catalog()),
                "tools": crate::mcp::tools::listed(),
            });
            if let Err(error) = session::write_catalog(&data, &catalog) {
                log::warn!("could not save the MCP tool catalog: {error}");
            }
        });
    });
}

/// This window is the one in use now: it goes last. The e2e's windows are
/// all marked active at once (`GPUI_LAB_ASSUME_KEY`), so activation never
/// changes there and the run calls this in its place.
pub fn used(id: EntityId, cx: &mut App) {
    if !cx.has_global::<Service>() {
        return;
    }
    let shells = &mut service_mut(cx).shells;
    if let Some(at) = shells.iter().position(|kept| kept.shell.entity_id() == id) {
        let entry = shells.remove(at);
        shells.push(entry);
    }
}

/// The window used last, with its shell: where an agent's panel is shown
/// when the call names no window of its own.
pub fn last_window(cx: &App) -> Option<(Entity<Shell>, AnyWindowHandle)> {
    if !cx.has_global::<Service>() {
        return None;
    }
    service(cx)
        .shells
        .iter()
        .rev()
        .find_map(|entry| Some((entry.shell.upgrade()?, entry.window)))
}

/// Whether Settings' toggle is on.
pub fn enabled(cx: &App) -> bool {
    crate::settings::get(cx).mcp_host
}

/// The session a client connects to now, when the host is on.
pub fn session(cx: &App) -> Option<Session> {
    service(cx)
        .running
        .as_ref()
        .map(|running| running.session.clone())
}

/// The clients connected now, oldest first.
pub fn clients(cx: &App) -> Vec<Client> {
    cx.try_global::<Service>()
        .map(|service| service.clients.clone())
        .unwrap_or_default()
}

/// Cut a client off. It may connect again; turning the host off is what
/// keeps programs out.
pub fn disconnect(id: ClientId, cx: &App) {
    if let Some(running) = cx
        .try_global::<Service>()
        .and_then(|service| service.running.as_ref())
    {
        running.stopper.disconnect(id);
    }
}

/// Turn the host on or off, now: the socket is bound while it is on.
pub fn set_enabled(on: bool, cx: &mut App) {
    crate::settings::update(cx, |settings| settings.mcp_host = on);
    sync(cx);
}

/// Make the listener match the setting: started when it is first needed,
/// stopped with the app, and never twice.
pub fn sync(cx: &mut App) {
    if !cx.has_global::<Service>() {
        return;
    }
    let wanted = enabled(cx);
    let running = service(cx).running.is_some();
    if wanted && !running {
        start(cx);
    } else if !wanted && running {
        stop(cx);
    }
}

/// Tell the programs called `program` that subscribed that a note was sent
/// to them in the project at `root`. They read the annotation file, which the
/// store writes in the background, so the line goes once it has been.
pub fn notify_requested(program: &str, root: &Path, cx: &mut App) {
    let Some(stopper) = cx
        .try_global::<Service>()
        .and_then(|service| service.running.as_ref())
        .map(|running| running.stopper.clone())
    else {
        return;
    };
    let (program, root) = (program.to_string(), root.to_path_buf());
    cx.spawn(async move |cx| {
        let waited = Instant::now();
        loop {
            let saved = cx.update(|cx| {
                crate::annotations::store::try_store(cx)
                    .is_none_or(|store| store.read(cx).saved(&root))
            });
            if saved || waited.elapsed() >= SAVE_PATIENCE {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        let connected = cx.update(|cx| clients(cx));
        // A write waits on the program's pipe, so it is not the window's.
        cx.background_spawn(async move {
            resources::notify(
                &SUBSCRIPTIONS,
                &stopper,
                connected
                    .iter()
                    .map(|client| (client.id, client.name.as_str())),
                &program,
            );
        })
        .await;
    })
    .detach();
}

fn start(cx: &mut App) {
    SUBSCRIPTIONS.clear();
    let data = crate::structured::resources::app_dirs().data;
    forget_dead_sockets(&data);
    let token = server::new_token();
    let socket = match SocketServer::bind(&data, &token) {
        Ok(socket) => socket,
        Err(error) => {
            crate::settings::update(cx, |settings| settings.mcp_host = false);
            log(
                cx,
                Level::Error,
                "MCP host did not start",
                &format!("The socket could not be bound: {error}"),
            );
            return;
        }
    };
    let session = Session {
        socket: socket.socket_path().to_path_buf(),
        token,
    };
    let file = SessionFile {
        socket: session.socket.clone(),
        token: session.token.clone(),
        pid: std::process::id(),
    };
    // A host whose file cannot be written still serves a client that was
    // given its socket, so this says so and goes on.
    if let Err(error) = session::write(&data, &file) {
        log(
            cx,
            Level::Warning,
            "MCP session file not written",
            &format!("A client registered without a socket cannot find this session: {error}"),
        );
    }
    let stopper = Arc::new(socket.stopper());
    let (inbox, mut inbox_rx) = mpsc::unbounded::<Inbound>();
    let sender = Arc::new(Mutex::new(inbox.clone()));
    let handler: Handler = Arc::new(move |client: ClientId, message: &Value| {
        let (reply, answer) = std::sync::mpsc::channel();
        let Ok(sender) = sender.lock() else {
            return None;
        };
        sender
            .unbounded_send(Inbound::Message {
                client,
                message: message.clone(),
                reply,
            })
            .ok()?;
        drop(sender);
        match answer.recv_timeout(REQUEST_TIMEOUT) {
            Ok(reply) => reply,
            // A request the app did not finish in time still gets an answer,
            // so the CLI hears back rather than waiting on a line the host
            // will never send.
            Err(_) => protocol::timeout(message),
        }
    });
    let presence = inbox.clone();
    let observer: Observer = Arc::new(move |change| {
        let _ = presence.unbounded_send(Inbound::Presence(change));
    });
    std::thread::spawn(move || socket.serve(handler, observer));
    let consumer = cx.spawn(async move |cx| {
        while let Some(job) = inbox_rx.next().await {
            match job {
                Inbound::Message {
                    client,
                    message,
                    reply,
                } => answer(client, message, reply, cx),
                Inbound::Presence(change) => cx.update(|cx| presence_changed(change, cx)),
            }
        }
    });
    let socket_path = session.socket.display().to_string();
    let service = service_mut(cx);
    service.running = Some(Running {
        session,
        stopper,
        file,
        data,
    });
    service.inbox = Some(inbox);
    service._consumer = Some(consumer);
    cx.on_app_quit(|cx| {
        stop_listener(cx);
        async {}
    })
    .detach();
    log(
        cx,
        Level::Info,
        "MCP host started",
        &format!("A client connects over {socket_path} and presents this session's token."),
    );
}

/// The sockets a run that died left in the session folder hold no state. A
/// session file naming a process that still runs is another app's, whose
/// socket stays.
fn forget_dead_sockets(data: &Path) {
    let folder = server::session_dir(data);
    if session::read(&session::path_in(data)).is_ok_and(|file| session::alive(file.pid)) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "sock")
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Close the socket and take the session file away, with the clients.
fn stop_listener(cx: &mut App) {
    let service = service_mut(cx);
    if let Some(running) = service.running.take() {
        running.stopper.stop();
        session::remove(&running.data, &running.file);
    }
    service.clients.clear();
}

fn stop(cx: &mut App) {
    stop_listener(cx);
    {
        let service = service_mut(cx);
        service.inbox = None;
        service._consumer = None;
    }
    notify_shells(cx);
    log(cx, Level::Info, "MCP host stopped", "The socket is gone.");
}

/// A client joined or left.
fn presence_changed(change: Presence, cx: &mut App) {
    if !cx.has_global::<Service>() {
        return;
    }
    match change {
        Presence::Joined(id) => {
            let service = service_mut(cx);
            if !service.clients.iter().any(|client| client.id == id) {
                service.clients.push(Client {
                    id,
                    name: String::new(),
                });
            }
        }
        Presence::Left(id) => {
            SUBSCRIPTIONS.unsubscribe(id);
            let service = service_mut(cx);
            let Some(at) = service.clients.iter().position(|client| client.id == id) else {
                return;
            };
            let client = service.clients.remove(at);
            log(cx, Level::Info, "MCP client disconnected", &client.label());
        }
    }
    notify_shells(cx);
}

/// A client said what it is called.
fn name_client(id: ClientId, name: String, cx: &mut App) {
    let service = service_mut(cx);
    let Some(client) = service.clients.iter_mut().find(|client| client.id == id) else {
        return;
    };
    client.name = name.clone();
    log(cx, Level::Info, "MCP client connected", &name);
    notify_shells(cx);
}

/// Draw every window's title bar again: its clients changed.
fn notify_shells(cx: &mut App) {
    let shells: Vec<ShellWindow> = service(cx).shells.clone();
    for entry in shells {
        if let Some(shell) = entry.shell.upgrade() {
            shell.update(cx, |_, cx| cx.notify());
        }
    }
}

/// The label a client goes by in the log.
fn label_of(client: ClientId, cx: &App) -> String {
    service(cx)
        .clients
        .iter()
        .find(|known| known.id == client)
        .map_or_else(|| "MCP client".to_string(), Client::label)
}

/// Answer one message from a client.
fn answer(
    client: ClientId,
    message: Value,
    reply: std::sync::mpsc::Sender<Option<Value>>,
    cx: &mut AsyncApp,
) {
    if let Some(name) = protocol::client_name(&message) {
        cx.update(|cx| name_client(client, name, cx));
    }
    let (world, windows) = gather(cx);
    let who = cx.update(|cx| label_of(client, cx));
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let name = tool_name(&message);
    match protocol::handle(crate::mcp::tools::catalog(), &world, &message) {
        Step::Nothing => {
            let _ = reply.send(None);
        }
        Step::Reply(value) => {
            if method == "tools/call" {
                log_call(cx, &who, &name, None, &value);
            }
            let _ = reply.send(Some(value));
        }
        Step::Effect {
            id,
            tool,
            touched,
            effect: Effect { site, action },
        } => match action {
            Action::Reveal { path, line } => {
                let outcome = match windows.get(&site.window) {
                    Some((shell, handle)) => cx.update(|cx| {
                        cx.update_window(*handle, |_, window, cx| {
                            shell.update(cx, |shell, cx| {
                                shell.reveal_in_window(&site.root, &path, line, window, cx)
                            })
                        })
                        .unwrap_or_else(|_| Err("That window is gone.".to_string()))
                    }),
                    None => Err("That window is gone.".to_string()),
                };
                let value = match outcome {
                    Ok(()) => protocol::tool_result(&json!({ "revealed": path, "line": line })),
                    Err(reason) => protocol::tool_error(&reason),
                };
                log_call(cx, &who, &tool, touched.as_deref(), &value);
                let _ = reply.send(Some(protocol::response(id, value)));
            }
            action @ (Action::CreateDocument { .. } | Action::DocumentTool { .. }) => {
                let work = match windows.get(&site.window) {
                    Some((shell, handle)) => cx.update(|cx| {
                        cx.update_window(*handle, |_, window, cx| {
                            shell.update(cx, |shell, cx| {
                                shell.mcp_document(&site.root, action, window, cx)
                            })
                        })
                        .unwrap_or_else(|_| Task::ready(Err("That window is gone.".to_string())))
                    }),
                    None => Task::ready(Err("That window is gone.".to_string())),
                };
                cx.spawn(async move |cx| {
                    let outcome = work.await;
                    let value = match &outcome {
                        Ok(result) => protocol::tool_result(result),
                        Err(reason) => protocol::tool_error(reason),
                    };
                    log_call(cx, &who, &tool, touched.as_deref(), &value);
                    let _ = reply.send(Some(protocol::response(id, value)));
                })
                .detach();
            }
            action @ (Action::Comment { .. }
            | Action::Reply { .. }
            | Action::Ask { .. }
            | Action::Propose { .. }
            | Action::WaitForActivity { .. }) => {
                let window = windows.get(&site.window).cloned();
                let agent = who.clone();
                cx.spawn(async move |cx| {
                    let outcome = discussion_tools::run(cx, window, site, agent, action).await;
                    let value = match &outcome {
                        Ok(result) => protocol::tool_result(result),
                        Err(reason) => protocol::tool_error(reason),
                    };
                    log_call(cx, &who, &tool, touched.as_deref(), &value);
                    let _ = reply.send(Some(protocol::response(id, value)));
                })
                .detach();
            }
            action => {
                let root = site.root;
                let work = cx.background_spawn(async move { perform(&root, action) });
                cx.spawn(async move |cx| {
                    let outcome = work.await;
                    let value = match &outcome {
                        Ok(result) => protocol::tool_result(result),
                        Err(reason) => protocol::tool_error(reason),
                    };
                    log_call(cx, &who, &tool, touched.as_deref(), &value);
                    let _ = reply.send(Some(protocol::response(id, value)));
                })
                .detach();
            }
        },
        Step::Resource { id, call } => {
            let program = cx.update(|cx| {
                clients(cx)
                    .into_iter()
                    .find(|known| known.id == client)
                    .map(|known| known.name)
                    .unwrap_or_default()
            });
            // The requests are read from each project's file.
            let work = cx.background_spawn(async move {
                resources::answer(id, call, &world, client, &program, &SUBSCRIPTIONS)
            });
            cx.spawn(async move |_| {
                let _ = reply.send(Some(work.await));
            })
            .detach();
        }
        Step::Host { id, tool, call } => match Native::of(&call) {
            Some(Native::Panel(call)) => {
                let window = windows
                    .values()
                    .last()
                    .map(|(shell, handle)| (shell.clone(), *handle));
                cx.spawn(async move |cx| {
                    let outcome = agent_panels::run::perform(call, &who, window, cx).await;
                    let value = match outcome {
                        Ok(reply) => match &reply.picture {
                            Some(png) => protocol::tool_result_with_image(&reply.value, png),
                            None => protocol::tool_result(&reply.value),
                        },
                        Err(reason) => protocol::tool_error(&reason),
                    };
                    log_call(cx, &who, &tool, None, &value);
                    let _ = reply.send(Some(protocol::response(id, value)));
                })
                .detach();
            }
            Some(Native::Interface(call)) => {
                let mutates = !matches!(call, InterfaceCall::Map);
                let outcome = cx.update(|cx| interface::agent::run(call, &who, cx));
                let handle = windows.values().last().map(|(_, handle)| *handle);
                cx.spawn(async move |cx| {
                    let value = match (&outcome, mutates, handle) {
                        (Ok(result), true, Some(handle)) => {
                            // The picture is a check for the agent; a window that
                            // cannot be captured says so beside the change.
                            let mut result = result.clone();
                            match interface::capture::window_png(handle, cx).await {
                                Ok(png) => protocol::tool_result_with_image(&result, &png),
                                Err(reason) => {
                                    result["picture"] = json!(format!("not captured: {reason}"));
                                    protocol::tool_result(&result)
                                }
                            }
                        }
                        (Ok(result), _, _) => protocol::tool_result(result),
                        (Err(reason), _, _) => protocol::tool_error(reason),
                    };
                    log_call(cx, &who, &tool, None, &value);
                    let _ = reply.send(Some(protocol::response(id, value)));
                })
                .detach();
            }
            None => {
                let value = protocol::tool_error("That tool is not available here.");
                let _ = reply.send(Some(protocol::response(id, value)));
            }
        },
    }
}

/// Run an action that does not need the window, off the main thread, in the
/// project folder the call named.
fn perform(root: &Path, action: Action) -> Result<Value, String> {
    match action {
        Action::WriteFile { relative, content } => {
            lattice_core::project::write_text(root, &relative, &content)?;
            Ok(json!({ "written": relative }))
        }
        Action::Literature(request) => request.run_naming_bibliography(root),
        Action::ListAnnotations { status, path } => {
            annotation_list::listing(root, status, path.as_deref(), &|key| {
                crate::annotations::model::Intent::parse(key)
                    .map(|intent| intent.label().to_string())
            })
        }
        // A reveal is the window's, and the discussion tools are the
        // store's; `answer` runs them, never this.
        Action::Reveal { .. }
        | Action::CreateDocument { .. }
        | Action::DocumentTool { .. }
        | Action::Comment { .. }
        | Action::Reply { .. }
        | Action::Ask { .. }
        | Action::Propose { .. }
        | Action::WaitForActivity { .. } => {
            Err("That call is not a background action.".to_string())
        }
    }
}

/// Every window's view of its projects, and the windows themselves, which a
/// reveal needs, from the one used least to the one used last.
fn gather(cx: &mut AsyncApp) -> (World, HashMap<u64, (Entity<Shell>, AnyWindowHandle)>) {
    let shells: Vec<ShellWindow> = cx.update(|cx| service(cx).shells.clone());
    let mut windows = Vec::new();
    let mut handles = HashMap::new();
    for entry in shells {
        let Some(shell) = entry.shell.upgrade() else {
            continue;
        };
        let id = entry.window.window_id().as_u64();
        let Some(view) = shell.update(cx, |shell, cx| shell.mcp_window(id, cx)) else {
            continue;
        };
        windows.push(view);
        handles.insert(id, (shell, entry.window));
    }
    (World { windows }, handles)
}

fn tool_name(message: &Value) -> String {
    message
        .get("params")
        .and_then(|params| params.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Log a call and how it ended, with the client and the path it touched.
/// `value` is a tool's result or the whole response that carries one.
fn log_call(cx: &mut AsyncApp, who: &str, tool: &str, touched: Option<&str>, value: &Value) {
    if tool.is_empty() {
        return;
    }
    let result = value.get("result").unwrap_or(value);
    let refused = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // A refusal of the whole request (an unknown tool named, a malformed
    // call) is a JSON-RPC error and has no result.
    let refused = refused || value.get("error").is_some();
    let detail = match (touched, refused) {
        (Some(path), false) => format!("{who} · {tool} · {path} · ok"),
        (Some(path), true) => format!("{who} · {tool} · {path} · refused"),
        (None, false) => format!("{who} · {tool} · ok"),
        (None, true) => format!("{who} · {tool} · refused"),
    };
    let reason = result
        .get("content")
        .and_then(|content| content.get(0))
        .and_then(|content| content.get("text"))
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
        });
    let detail = match reason {
        Some(reason) if refused => format!("{detail}: {reason}"),
        _ => detail,
    };
    cx.update(|cx| {
        log(
            cx,
            if refused { Level::Warning } else { Level::Info },
            "MCP tool call",
            &detail,
        )
    });
}

fn log(cx: &mut App, level: Level, title: &str, detail: &str) {
    let log = app_log::global(cx);
    log.update(cx, |log, cx| {
        log.add(
            NewEntry {
                level,
                source: "mcp".to_string(),
                title: title.to_string(),
                detail: detail.to_string(),
                context: None,
            },
            None,
            false,
            cx,
        );
    });
}
