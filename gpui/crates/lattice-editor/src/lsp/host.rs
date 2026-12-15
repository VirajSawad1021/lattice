//! A language server per project window, on Zed's `lsp` crate.
//!
//! Zed's own `Project` and `LspStore` start servers for buffers that have a
//! worktree file; Lattice's buffers are `Buffer::local`, and saving, merging
//! outside edits and Overleaf sync are Lattice's. So the host speaks the
//! protocol itself over `lsp::LanguageServer` (async JSON-RPC, framing and
//! handlers) and owns what Zed's store would: one process started when the
//! first file opens and stopped with the project, the documents it has open
//! and their versions, restarts after a crash, and the negotiated position
//! encoding.
//!
//! A server that exits is noticed by the next thing sent to it: a request
//! that answers "connection reset" or "server shut down", or a notification
//! that cannot be sent. Whoever sees it raises a flag that a once-a-second
//! watch reads (a quiet server costs nothing to watch, and a handle that
//! cannot update the host can still raise it); the host then starts it again
//! after a delay that grows with each failure, and gives up after
//! [`MAX_FAILURES`] in a row.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use gpui::{
    AppContext as _, AsyncApp, BackgroundExecutor, Context, Entity, EventEmitter, Task, WeakEntity,
};
use language::{Buffer, BufferEvent, BufferSnapshot};
use lattice_core::commands::ServerLaunch;
use lsp::{
    LanguageServer, LanguageServerBinary, LanguageServerId, LanguageServerName, Uri, notification,
    request,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use util::ConnectionResult;

mod watching;

use super::{
    position::{Encoding, to_lsp},
    sync::{Replacement, changes},
};

/// How long a request may take before it is given up on: longer than any
/// answer is worth waiting for while typing.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// How long `initialize` may take (a first run downloads the server).
pub const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(120);
/// How long after the last edit the server is asked for diagnostics.
pub const PULL_DELAY: Duration = Duration::from_millis(250);
/// Failures in a row after which the host stops restarting the server.
pub const MAX_FAILURES: u32 = 5;
/// A server that ran this long was not failing at start: its next crash
/// counts from the beginning.
const STABLE_FOR: Duration = Duration::from_secs(60);

/// How long to wait before the restart after `failures` failures in a row,
/// or `None` to stop trying.
pub fn backoff(failures: u32) -> Option<Duration> {
    if failures == 0 || failures > MAX_FAILURES {
        return None;
    }
    Some(Duration::from_secs(1 << (failures - 1).min(4)).min(Duration::from_secs(16)))
}

/// Why a server could not be launched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchError {
    /// The tool that runs it is not installed (the managed uv): the status
    /// bar offers the install instead of retrying.
    Missing(String),
    Failed(String),
}

/// What the host runs.
pub trait Server: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    fn language_id(&self) -> &'static str;
    /// The process to start. Reads the login shell, so it runs off the main
    /// thread.
    fn launch(&self) -> Result<ServerLaunch, LaunchError>;
    /// The server's own settings, sent as `initializationOptions` and as the
    /// answer to `workspace/configuration`.
    fn options(&self, settings: &Settings) -> Value;
}

/// What the writer chose for the project, which the server needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The interpreter (or environment folder) whose packages are importable.
    pub python: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not started: no file open, or the writer turned the help off.
    Idle,
    Starting,
    Ready,
    /// Crashed; the restart is the `attempt`th, after its delay.
    Restarting {
        attempt: u32,
    },
    /// The tool that runs the server is not installed.
    Missing(String),
    /// Gave up, or could not launch.
    Failed(String),
}

pub enum LspEvent {
    /// `path`'s diagnostics, as the server sent them for the document at
    /// `version` (`None`: the server did not say).
    Diagnostics {
        path: String,
        version: Option<i32>,
        diagnostics: Vec<lsp::Diagnostic>,
    },
    StatusChanged,
}

struct Doc {
    buffer: WeakEntity<Buffer>,
    uri: Uri,
    /// What the server was last told.
    synced: BufferSnapshot,
    version: i32,
    opened: bool,
    _edits: gpui::Subscription,
    pull: Option<Task<()>>,
}

struct Running {
    id: LanguageServerId,
    server: Arc<LanguageServer>,
    /// Raised by whoever finds the process gone.
    dead: Arc<AtomicBool>,
    _watch: Option<Task<()>>,
    encoding: Encoding,
    pull_diagnostics: bool,
    _handlers: Vec<lsp::Subscription>,
}

enum State {
    Idle,
    // The tasks are held to stay alive, never read.
    Starting(#[allow(dead_code)] Task<()>),
    Running(Running, Instant),
    Waiting(#[allow(dead_code)] Task<()>),
    Stopped(Status),
}

/// The running server, to ask without the host.
#[derive(Clone)]
pub struct Client {
    server: Arc<LanguageServer>,
    dead: Arc<AtomicBool>,
    pub encoding: Encoding,
}

/// Whether an answer's error says the process is gone.
fn is_gone(error: &anyhow::Error) -> bool {
    format!("{error:#}").contains("server shut down")
}

/// A notification that could not be sent means the process is gone.
fn sent(dead: &AtomicBool, result: Result<()>) {
    if result.is_err() {
        dead.store(true, Ordering::Relaxed);
    }
}

impl Client {
    pub async fn ask<R>(&self, params: R::Params) -> Option<R::Result>
    where
        R: request::Request,
        R::Params: Send + 'static,
        R::Result: Send + 'static,
    {
        match self.server.request::<R>(params, REQUEST_TIMEOUT).await {
            ConnectionResult::Result(Ok(result)) => Some(result),
            ConnectionResult::ConnectionReset => {
                self.dead.store(true, Ordering::Relaxed);
                None
            }
            ConnectionResult::Result(Err(error)) => {
                if is_gone(&error) {
                    self.dead.store(true, Ordering::Relaxed);
                }
                None
            }
            ConnectionResult::Timeout => None,
        }
    }
}

pub struct LspHost {
    root: PathBuf,
    server: Arc<dyn Server>,
    settings: Settings,
    enabled: bool,
    state: State,
    failures: u32,
    docs: HashMap<String, Doc>,
    executor: BackgroundExecutor,
    next_id: usize,
    /// What the running server asked to hear about, by registration id.
    registrations: HashMap<String, Vec<lsp::FileSystemWatcher>>,
    watching: Option<watching::Watching>,
}

impl EventEmitter<LspEvent> for LspHost {}

impl LspHost {
    pub fn new(root: PathBuf, server: Arc<dyn Server>, cx: &mut Context<Self>) -> Self {
        Self {
            root,
            server,
            settings: Settings::default(),
            enabled: true,
            state: State::Idle,
            failures: 0,
            docs: HashMap::new(),
            executor: cx.background_executor().clone(),
            next_id: 1,
            registrations: HashMap::new(),
            watching: None,
        }
    }

    pub fn status(&self) -> Status {
        match &self.state {
            State::Idle => Status::Idle,
            State::Starting(_) => Status::Starting,
            State::Running(..) => Status::Ready,
            State::Waiting(_) => Status::Restarting {
                attempt: self.failures,
            },
            State::Stopped(status) => status.clone(),
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Running(..))
    }

    pub fn encoding(&self) -> Encoding {
        match &self.state {
            State::Running(running, _) => running.encoding,
            _ => Encoding::Utf16,
        }
    }

    pub fn server_name(&self) -> &'static str {
        self.server.name()
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The characters that open completion or signature help, as the server
    /// declared them, for the editor to ask on.
    pub fn completion_triggers(&self) -> Vec<String> {
        self.capabilities()
            .and_then(|caps| caps.completion_provider)
            .and_then(|provider| provider.trigger_characters)
            .unwrap_or_default()
    }

    pub fn signature_triggers(&self) -> Vec<String> {
        self.capabilities()
            .and_then(|caps| caps.signature_help_provider)
            .and_then(|provider| provider.trigger_characters)
            .unwrap_or_default()
    }

    pub fn capabilities(&self) -> Option<lsp::ServerCapabilities> {
        match &self.state {
            State::Running(running, _) => Some(running.server.capabilities()),
            _ => None,
        }
    }

    /// Turn the help on or off: off stops the server; on starts it again
    /// when a file is open.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if enabled {
            self.failures = 0;
            self.start_if_wanted(cx);
        } else {
            self.stop(Status::Idle, cx);
        }
    }

    /// The writer chose another environment: the server reads it at start,
    /// so it starts again.
    pub fn set_python(&mut self, python: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.settings.python == python {
            return;
        }
        self.settings.python = python;
        if matches!(self.state, State::Running(..) | State::Starting(_)) {
            self.stop(Status::Idle, cx);
            self.failures = 0;
            self.start_if_wanted(cx);
        } else {
            // A host that gave up or found the tool missing tries again with
            // the interpreter the writer just chose.
            self.retry(cx);
        }
    }

    /// Start again after the host gave up or the tool was installed.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, State::Stopped(_) | State::Idle) {
            self.failures = 0;
            self.state = State::Idle;
            self.start_if_wanted(cx);
        }
    }

    // ---- documents --------------------------------------------------------

    /// Keep the server's copy of `buffer` as `path` (project-relative).
    pub fn open(&mut self, path: String, buffer: &Entity<Buffer>, cx: &mut Context<Self>) {
        if self.docs.contains_key(&path) {
            return;
        }
        let Ok(uri) = Uri::from_file_path(self.root.join(&path)) else {
            return;
        };
        let edits = cx.subscribe(buffer, {
            let path = path.clone();
            move |this, _, event: &BufferEvent, cx| {
                if matches!(event, BufferEvent::Edited { .. }) {
                    this.edited(&path, cx);
                }
            }
        });
        self.docs.insert(
            path.clone(),
            Doc {
                buffer: buffer.downgrade(),
                uri,
                synced: buffer.read(cx).snapshot(),
                version: 0,
                opened: false,
                _edits: edits,
                pull: None,
            },
        );
        if self.is_ready() {
            self.did_open(&path, cx);
        } else {
            self.start_if_wanted(cx);
        }
    }

    pub fn close(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.remove(path) else {
            return;
        };
        if let (State::Running(running, _), true) = (&self.state, doc.opened) {
            sent(
                &running.dead,
                running.server.notify::<notification::DidCloseTextDocument>(
                    lsp::DidCloseTextDocumentParams {
                        text_document: lsp::TextDocumentIdentifier { uri: doc.uri },
                    },
                ),
            );
        }
        // Whatever was drawn for the file goes with it.
        cx.emit(LspEvent::Diagnostics {
            path: path.to_string(),
            version: None,
            diagnostics: Vec::new(),
        });
    }

    /// The file moved: the server knows it under the new path.
    pub fn rename(&mut self, from: &str, to: String, cx: &mut Context<Self>) {
        let Some(buffer) = self.docs.get(from).and_then(|doc| doc.buffer.upgrade()) else {
            return;
        };
        self.close(from, cx);
        self.open(to, &buffer, cx);
    }

    pub fn path_of(&self, uri: &Uri) -> Option<String> {
        self.docs
            .iter()
            .find(|(_, doc)| doc.uri == *uri)
            .map(|(path, _)| path.clone())
    }

    pub fn uri_of(&self, path: &str) -> Option<Uri> {
        self.docs.get(path).map(|doc| doc.uri.clone())
    }

    /// The text the server holds for `path`, which positions it sends are
    /// read in.
    pub fn synced(&self, path: &str) -> Option<BufferSnapshot> {
        self.docs.get(path).map(|doc| doc.synced.clone())
    }

    /// The buffer kept as `path`.
    pub fn buffer(&self, path: &str) -> Option<WeakEntity<Buffer>> {
        self.docs.get(path).map(|doc| doc.buffer.clone())
    }

    pub fn version(&self, path: &str) -> Option<i32> {
        self.docs.get(path).map(|doc| doc.version)
    }

    fn did_open(&mut self, path: &str, cx: &mut Context<Self>) {
        let State::Running(running, _) = &self.state else {
            return;
        };
        let language_id = self.server.language_id();
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        let Some(buffer) = doc.buffer.upgrade() else {
            return;
        };
        let snapshot = buffer.read(cx).snapshot();
        doc.version += 1;
        doc.synced = snapshot.clone();
        doc.opened = true;
        sent(
            &running.dead,
            running.server.notify::<notification::DidOpenTextDocument>(
                lsp::DidOpenTextDocumentParams {
                    text_document: lsp::TextDocumentItem {
                        uri: doc.uri.clone(),
                        language_id: language_id.into(),
                        version: doc.version,
                        text: snapshot.text(),
                    },
                },
            ),
        );
        self.schedule_pull(path, cx);
    }

    fn edited(&mut self, path: &str, cx: &mut Context<Self>) {
        let State::Running(running, _) = &self.state else {
            return;
        };
        let encoding = running.encoding;
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        let Some(buffer) = doc.buffer.upgrade() else {
            return;
        };
        if !doc.opened {
            return;
        }
        let after = buffer.read(cx).snapshot();
        let edits: Vec<Replacement> = after
            .edits_since::<usize>(doc.synced.version())
            .map(|edit| Replacement {
                old: edit.old,
                new: edit.new,
            })
            .collect();
        if edits.is_empty() {
            return;
        }
        let content_changes = changes(&doc.synced, &after, &edits, encoding);
        doc.version += 1;
        doc.synced = after;
        sent(
            &running.dead,
            running
                .server
                .notify::<notification::DidChangeTextDocument>(lsp::DidChangeTextDocumentParams {
                    text_document: lsp::VersionedTextDocumentIdentifier {
                        uri: doc.uri.clone(),
                        version: doc.version,
                    },
                    content_changes,
                }),
        );
        self.schedule_pull(path, cx);
    }

    /// Ask for the file's diagnostics once typing pauses, for a server that
    /// answers `textDocument/diagnostic`; one that publishes them needs no ask.
    fn schedule_pull(&mut self, path: &str, cx: &mut Context<Self>) {
        let State::Running(running, _) = &self.state else {
            return;
        };
        if !running.pull_diagnostics {
            return;
        }
        let server = running.server.clone();
        let id = running.id;
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        let (uri, version, path) = (doc.uri.clone(), doc.version, path.to_string());
        doc.pull = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PULL_DELAY).await;
            let answer = server
                .request::<request::DocumentDiagnosticRequest>(
                    lsp::DocumentDiagnosticParams {
                        text_document: lsp::TextDocumentIdentifier { uri },
                        identifier: None,
                        previous_result_id: None,
                        work_done_progress_params: Default::default(),
                        partial_result_params: Default::default(),
                    },
                    REQUEST_TIMEOUT,
                )
                .await;
            this.update(cx, |this, cx| match answer {
                ConnectionResult::Result(Ok(lsp::DocumentDiagnosticReportResult::Report(
                    lsp::DocumentDiagnosticReport::Full(report),
                ))) => {
                    // An edit since the ask makes this answer about text that
                    // is gone; the edit's own ask follows.
                    if this.version(&path) == Some(version) {
                        cx.emit(LspEvent::Diagnostics {
                            path,
                            version: Some(version),
                            diagnostics: report.full_document_diagnostic_report.items,
                        });
                    }
                }
                ConnectionResult::ConnectionReset => this.crashed(id, cx),
                ConnectionResult::Result(Err(error)) if is_gone(&error) => this.crashed(id, cx),
                _ => {}
            })
            .ok();
        }));
    }

    // ---- requests ---------------------------------------------------------

    /// Ask the server for `R`; `None` when it is not running, answers with
    /// an error or takes too long. A reset connection means it died.
    pub fn request<R>(
        &mut self,
        params: R::Params,
        cx: &mut Context<Self>,
    ) -> Task<Option<R::Result>>
    where
        R: request::Request,
        R::Params: Send + 'static,
        R::Result: Send + 'static,
    {
        let State::Running(running, _) = &self.state else {
            return Task::ready(None);
        };
        let server = running.server.clone();
        let id = running.id;
        cx.spawn(
            async move |this, cx| match server.request::<R>(params, REQUEST_TIMEOUT).await {
                ConnectionResult::Result(Ok(result)) => Some(result),
                ConnectionResult::Result(Err(error)) if is_gone(&error) => {
                    this.update(cx, |this, cx| this.crashed(id, cx)).ok();
                    None
                }
                ConnectionResult::ConnectionReset => {
                    this.update(cx, |this, cx| this.crashed(id, cx)).ok();
                    None
                }
                ConnectionResult::Result(Err(error)) => {
                    log::debug!("{}: {} failed: {error:#}", this_name(&this, cx), R::METHOD);
                    None
                }
                ConnectionResult::Timeout => None,
            },
        )
    }

    /// A handle for asking the server from a context that cannot update the
    /// host (a hover or completion source only holds `&App`). It does not
    /// notice a crash itself: it raises the flag the host's watch reads.
    pub fn client(&self) -> Option<Client> {
        let State::Running(running, _) = &self.state else {
            return None;
        };
        Some(Client {
            server: running.server.clone(),
            dead: running.dead.clone(),
            encoding: running.encoding,
        })
    }

    pub fn position(&self, path: &str, offset: usize) -> Option<lsp::TextDocumentPositionParams> {
        let doc = self.docs.get(path)?;
        Some(lsp::TextDocumentPositionParams {
            text_document: lsp::TextDocumentIdentifier {
                uri: doc.uri.clone(),
            },
            position: to_lsp(&doc.synced, offset, self.encoding()),
        })
    }

    // ---- lifecycle --------------------------------------------------------

    fn start_if_wanted(&mut self, cx: &mut Context<Self>) {
        if !self.enabled || self.docs.is_empty() || !matches!(self.state, State::Idle) {
            return;
        }
        self.start(cx);
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let root = self.root.clone();
        let settings = self.settings.clone();
        let id = LanguageServerId(self.next_id);
        self.next_id += 1;
        self.state = State::Starting(cx.spawn(async move |this, cx| {
            let launched = cx.background_spawn({
                let server = server.clone();
                async move { server.launch() }
            });
            let result = match launched.await {
                Ok(launch) => {
                    start_server(&server, launch, &root, &settings, id, this.clone(), cx).await
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| this.started(result, cx)).ok();
        }));
        cx.emit(LspEvent::StatusChanged);
    }

    fn started(&mut self, result: Result<Running, LaunchError>, cx: &mut Context<Self>) {
        match result {
            Ok(mut running) => {
                let dead = running.dead.clone();
                let id = running.id;
                running._watch = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if dead.load(Ordering::Relaxed) {
                            this.update(cx, |this, cx| this.crashed(id, cx)).ok();
                            break;
                        }
                    }
                }));
                self.state = State::Running(running, Instant::now());
                let paths: Vec<String> = self.docs.keys().cloned().collect();
                for path in paths {
                    self.did_open(&path, cx);
                }
            }
            Err(LaunchError::Missing(message)) => {
                self.state = State::Stopped(Status::Missing(message));
            }
            Err(LaunchError::Failed(message)) => {
                log::warn!("{} did not start: {message}", self.server.name());
                self.failed(message, cx);
                return;
            }
        }
        cx.emit(LspEvent::StatusChanged);
    }

    /// The server exited or stopped answering. `id` names the server that
    /// died; a stale answer from one already replaced must not restart the
    /// new, healthy one.
    fn crashed(&mut self, id: LanguageServerId, cx: &mut Context<Self>) {
        let State::Running(running, since) = &self.state else {
            return;
        };
        if running.id != id {
            return;
        }
        if since.elapsed() > STABLE_FOR {
            self.failures = 0;
        }
        log::warn!("{} exited", self.server.name());
        self.forget_watches();
        for doc in self.docs.values_mut() {
            doc.opened = false;
            doc.pull = None;
        }
        self.failed("the language server exited".into(), cx);
    }

    fn failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.failures += 1;
        match backoff(self.failures) {
            Some(delay) => {
                self.state = State::Waiting(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    this.update(cx, |this, cx| {
                        this.state = State::Idle;
                        this.start_if_wanted(cx);
                    })
                    .ok();
                }));
            }
            None => self.state = State::Stopped(Status::Failed(message)),
        }
        cx.emit(LspEvent::StatusChanged);
    }

    fn stop(&mut self, status: Status, cx: &mut Context<Self>) {
        self.shutdown_server();
        self.forget_watches();
        for doc in self.docs.values_mut() {
            doc.opened = false;
            doc.pull = None;
        }
        self.state = match status {
            Status::Idle => State::Idle,
            other => State::Stopped(other),
        };
        let paths: Vec<String> = self.docs.keys().cloned().collect();
        for path in paths {
            cx.emit(LspEvent::Diagnostics {
                path,
                version: None,
                diagnostics: Vec::new(),
            });
        }
        cx.emit(LspEvent::StatusChanged);
    }

    fn shutdown_server(&mut self) {
        if let State::Running(running, _) = std::mem::replace(&mut self.state, State::Idle)
            && let Some(shutdown) = running.server.shutdown()
        {
            self.executor.spawn(shutdown).detach();
        }
    }
}

impl Drop for LspHost {
    fn drop(&mut self) {
        self.shutdown_server();
    }
}

fn this_name(this: &WeakEntity<LspHost>, cx: &mut AsyncApp) -> &'static str {
    this.read_with(cx, |this, _| this.server.name())
        .unwrap_or("language server")
}

/// Spawn the process, register what the server may ask of the client, and
/// run `initialize`.
async fn start_server(
    server: &Arc<dyn Server>,
    launch: ServerLaunch,
    root: &Path,
    settings: &Settings,
    id: LanguageServerId,
    host: WeakEntity<LspHost>,
    cx: &mut AsyncApp,
) -> Result<Running, LaunchError> {
    let name = server.name();
    let binary = LanguageServerBinary {
        path: launch.program,
        arguments: launch.args,
        env: Some(launch.env.into_iter().collect()),
    };
    let stderr = Arc::new(Mutex::new(None));
    let language_server = LanguageServer::new(
        stderr,
        id,
        LanguageServerName::new_static(name),
        binary,
        root,
        None,
        None,
        cx,
    )
    .map_err(|error| LaunchError::Failed(format!("{error:#}")))?;

    let options = server.options(settings);
    let mut handlers = Vec::new();
    handlers.push(language_server.on_io(move |kind, line| {
        if matches!(kind, lsp::IoKind::StdErr) {
            log::info!(target: "language-server", "{name}: {}", line.trim_end());
        }
    }));
    handlers.push({
        let host = host.clone();
        language_server.on_notification::<notification::PublishDiagnostics, _>(move |params, cx| {
            host.update(cx, |host, cx| {
                if let Some(path) = host.path_of(&params.uri) {
                    cx.emit(LspEvent::Diagnostics {
                        path,
                        version: params.version,
                        diagnostics: params.diagnostics,
                    });
                }
            })
            .ok();
        })
    });
    handlers.push(
        language_server.on_notification::<notification::LogMessage, _>(move |params, _| {
            log::info!(target: "language-server", "{name}: {}", params.message);
        }),
    );
    handlers.push(
        language_server.on_notification::<notification::ShowMessage, _>(move |params, _| {
            log::warn!(target: "language-server", "{name}: {}", params.message);
        }),
    );
    handlers.push(language_server.on_notification::<notification::Progress, _>(|_, _| {}));
    // Requests a server may make of its client: answered so none is left
    // waiting, with the settings it asked for.
    handlers.push({
        let options = options.clone();
        language_server.on_request::<request::WorkspaceConfiguration, _, _>(move |params, _| {
            let answer: Vec<Value> = params.items.iter().map(|_| options.clone()).collect();
            async move { Ok(answer) }
        })
    });
    handlers.push(
        language_server
            .on_request::<request::WorkDoneProgressCreate, _, _>(|_, _| async { Ok(()) }),
    );
    handlers.push({
        let host = host.clone();
        language_server.on_request::<request::RegisterCapability, _, _>(move |params, cx| {
            let host = host.clone();
            let mut cx = cx.clone();
            async move {
                host.update(&mut cx, |host, cx| host.register(params.registrations, cx))
                    .ok();
                Ok(())
            }
        })
    });
    handlers.push({
        let host = host.clone();
        language_server.on_request::<request::UnregisterCapability, _, _>(move |params, cx| {
            let host = host.clone();
            let mut cx = cx.clone();
            async move {
                host.update(&mut cx, |host, cx| {
                    host.unregister(params.unregisterations, cx)
                })
                .ok();
                Ok(())
            }
        })
    });
    handlers.push(
        language_server.on_request::<request::WorkspaceDiagnosticRefresh, _, _>({
            let host = host.clone();
            move |_, cx| {
                let host = host.clone();
                let mut cx = cx.clone();
                async move {
                    host.update(&mut cx, |host, cx| {
                        let paths: Vec<String> = host.docs.keys().cloned().collect();
                        for path in paths {
                            host.schedule_pull(&path, cx);
                        }
                    })
                    .ok();
                    Ok(())
                }
            }
        }),
    );

    let mut params = cx.update(|cx| language_server.default_initialize_params(true, false, cx));
    params.capabilities.general = Some(lsp::GeneralClientCapabilities {
        position_encodings: Some(Encoding::offered()),
        ..Default::default()
    });
    // Nothing of the workspace features Lattice has no UI for.
    params.capabilities.workspace = Some(lsp::WorkspaceClientCapabilities {
        configuration: Some(true),
        did_change_watched_files: Some(lsp::DidChangeWatchedFilesClientCapabilities {
            dynamic_registration: Some(true),
            relative_pattern_support: Some(true),
        }),
        diagnostics: Some(lsp::DiagnosticWorkspaceClientCapabilities {
            refresh_support: Some(true),
        }),
        ..Default::default()
    });
    params.capabilities.experimental = None;
    params.initialization_options = Some(options);
    let initialized = cx
        .update(|cx| {
            language_server.initialize(
                params,
                Arc::new(lsp::DidChangeConfigurationParams {
                    settings: json!(null),
                }),
                INITIALIZE_TIMEOUT,
                cx,
            )
        })
        .await
        .map_err(|error| LaunchError::Failed(format!("{error:#}")))?;
    let capabilities = initialized.capabilities();
    Ok(Running {
        id,
        encoding: Encoding::negotiated(capabilities.position_encoding.as_ref()),
        pull_diagnostics: capabilities.diagnostic_provider.is_some(),
        server: initialized,
        dead: Arc::new(AtomicBool::new(false)),
        _watch: None,
        _handlers: handlers,
    })
}

#[cfg(test)]
mod tests;
