//! The Windows transport: a named pipe.
//!
//! A pipe's name is visible to every account, so what keeps others out is not
//! the name. Three things do:
//!
//! - The pipe's security descriptor has one allow entry, for the account that
//!   started Lattice ([`access`]), and the pipe rejects remote clients.
//! - The first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a
//!   process that already holds the name makes this create fail instead of
//!   being served Lattice's clients.
//! - A client presents the session token before any message, and the bridge
//!   checks that the pipe's server is the process the session file names.
//!
//! The pipe is served on overlapped I/O (Tokio's named pipes are), and that is
//! not a detail: a synchronous handle queues a read and a write on the same
//! pipe behind each other, so a read waiting for a client's next line could be
//! interrupted by neither the handshake timeout, nor a disconnect from the
//! title bar, nor the host stopping. Here every wait is raced against those.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    runtime::{Builder, Runtime},
    sync::watch,
    time::{sleep, timeout},
};

use super::{
    ClientId, HANDSHAKE_TIMEOUT, Handler, Hello, MAX_CLIENTS, Observer, Presence, TOO_MANY,
    judge_hello, line_of, parse_error, ready, refusal,
};

pub(crate) mod access;

/// The pipe's name, which carries the session's token as the socket's does.
pub fn pipe_name(token: &str) -> String {
    format!(r"\\.\pipe\lattice-mcp-{token}")
}

/// How many instances of the pipe may exist: the connected clients, one being
/// refused for being past the limit, and the one waiting for the next client.
/// A client past [`MAX_CLIENTS`] still connects and is told so, as on a Unix
/// socket, instead of finding the pipe busy.
const PIPE_INSTANCES: usize = MAX_CLIENTS + 2;

/// How long the accept loop waits, after a stop, for connections to end and
/// say so.
const STOP_GRACE: Duration = Duration::from_secs(1);

/// What a [`Stopper`] reaches: the stop flag and a way to cut each client.
struct Control {
    stop: watch::Sender<bool>,
    clients: Mutex<HashMap<ClientId, watch::Sender<bool>>>,
}

/// A named pipe, served for this session.
pub struct SocketServer {
    runtime: Runtime,
    listener: NamedPipeServer,
    descriptor: Arc<access::Descriptor>,
    name: String,
    path: PathBuf,
    token: String,
    control: Arc<Control>,
}

impl SocketServer {
    /// Create the session's pipe. `data` is unused: unlike a socket's file,
    /// the pipe's name does not depend on a folder.
    pub fn bind(_data: &Path, token: &str) -> Result<Self, String> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|error| format!("The MCP host's runtime: {error}"))?;
        let descriptor =
            Arc::new(access::Descriptor::current_account_only().map_err(|error| {
                format!("The MCP host's pipe could not be made private: {error}")
            })?);
        let name = pipe_name(token);
        // Tokio registers a pipe with its reactor when it is created, so this
        // runs inside the runtime that will serve it.
        let listener = {
            let _entered = runtime.enter();
            create_instance(&name, &descriptor, true).map_err(|error| format!("{name}: {error}"))?
        };
        let (stop, _) = watch::channel(false);
        Ok(Self {
            runtime,
            listener,
            descriptor,
            path: PathBuf::from(&name),
            name,
            token: token.to_string(),
            control: Arc::new(Control { stop, clients: Mutex::default() }),
        })
    }

    /// The pipe's name, which the session file's `socket` field holds.
    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// A handle that ends the server from another thread, and the pipe with
    /// it.
    pub fn stopper(&self) -> Stopper {
        Stopper { control: self.control.clone() }
    }

    /// The first instance's handle, for a test to read its security
    /// descriptor back.
    #[cfg(test)]
    pub(crate) fn listener_handle(&self) -> std::os::windows::io::RawHandle {
        use std::os::windows::io::AsRawHandle;
        self.listener.as_raw_handle()
    }

    /// Serve connections until the [`Stopper`] asks otherwise. Each
    /// connection is a task of its own, so a client that keeps its connection
    /// open does not hold up the next one.
    pub fn serve(self, handler: Handler, observer: Observer) {
        let Self { runtime, listener, descriptor, name, token, control, .. } = self;
        runtime
            .block_on(accept_loop(listener, descriptor, name, token, control, handler, observer));
        // A handler still running on the blocking pool must not hold the app's
        // quit.
        runtime.shutdown_timeout(STOP_GRACE);
    }
}

/// Ends a [`SocketServer`] from another thread, or one of its clients.
pub struct Stopper {
    control: Arc<Control>,
}

impl Stopper {
    /// Stop accepting, and cut every client off.
    pub fn stop(&self) {
        self.control.stop.send_replace(true);
        if let Ok(clients) = self.control.clients.lock() {
            for cut in clients.values() {
                cut.send_replace(true);
            }
        }
    }

    /// Send a client a line of the host's own. The pipe has no such path: the
    /// only host that sends notes is the native app, which runs on macOS, so
    /// nothing is written and `false` says so.
    pub fn push(&self, _id: ClientId, _message: &Value) -> bool {
        false
    }

    /// Cut one client off. It reads the end of its pipe and its connection
    /// ends; it may connect again, which is the writer's to allow or not.
    pub fn disconnect(&self, id: ClientId) {
        if let Ok(clients) = self.control.clients.lock()
            && let Some(cut) = clients.get(&id)
        {
            cut.send_replace(true);
        }
    }
}

fn create_instance(
    name: &str, descriptor: &access::Descriptor, first: bool,
) -> io::Result<NamedPipeServer> {
    let mut attributes = descriptor.attributes();
    let mut options = ServerOptions::new();
    options.first_pipe_instance(first).reject_remote_clients(true).max_instances(PIPE_INSTANCES);
    // SAFETY: `attributes` points at a security descriptor that `descriptor`
    // keeps alive, and the call copies what it needs before it returns.
    unsafe {
        options
            .create_with_security_attributes_raw(name, std::ptr::from_mut(&mut attributes).cast())
    }
}

async fn accept_loop(
    mut listener: NamedPipeServer, descriptor: Arc<access::Descriptor>, name: String,
    token: String, control: Arc<Control>, handler: Handler, observer: Observer,
) {
    let next_id = AtomicU64::new(1);
    let mut stop = control.stop.subscribe();
    // `subscribe` counts a stop sent before `serve` began as already seen, so
    // `changed` below would never report it.
    if *stop.borrow() {
        return;
    }
    loop {
        let connected = tokio::select! {
            _ = stop.changed() => break,
            connected = listener.connect() => connected,
        };
        if connected.is_err() {
            // This instance is no good; the host keeps serving on a new one,
            // as the Unix listener does after a failed accept.
            let Some(fresh) = next_instance(&name, &descriptor, &mut stop).await else {
                break;
            };
            listener = fresh;
            continue;
        }
        // The next instance exists before this client is served, so a second
        // client never finds the pipe without one to connect to.
        let Some(next) = next_instance(&name, &descriptor, &mut stop).await else {
            break;
        };
        let pipe = std::mem::replace(&mut listener, next);
        let id = next_id.fetch_add(1, Ordering::SeqCst);
        let (cut, cut_signal) = watch::channel(false);
        {
            let Ok(mut clients) = control.clients.lock() else {
                break;
            };
            if clients.len() >= MAX_CLIENTS {
                drop(clients);
                tokio::spawn(refuse(pipe));
                continue;
            }
            clients.insert(id, cut);
        }
        let (handler, observer, token, control) =
            (handler.clone(), observer.clone(), token.clone(), control.clone());
        tokio::spawn(async move {
            if connection(pipe, &token, id, &handler, &observer, cut_signal).await {
                observer(Presence::Left(id));
            }
            if let Ok(mut clients) = control.clients.lock() {
                clients.remove(&id);
            }
        });
    }
    // A stop cuts every client; give their tasks the moment they need to say
    // so, so that the app's list of clients empties. A client registered after
    // the stopper walked the list is cut here.
    if let Ok(clients) = control.clients.lock() {
        for cut in clients.values() {
            cut.send_replace(true);
        }
    }
    drop(listener);
    for _ in 0..(STOP_GRACE.as_millis() / 25) {
        if control.clients.lock().is_ok_and(|clients| clients.is_empty()) {
            break;
        }
        sleep(Duration::from_millis(25)).await;
    }
}

/// A new instance of the pipe, retried while the old ones are being closed;
/// `None` once the host is stopped. The host does not give up on a pipe that
/// is full: clients are leaving, and an instance frees up as they do.
async fn next_instance(
    name: &str, descriptor: &access::Descriptor, stop: &mut watch::Receiver<bool>,
) -> Option<NamedPipeServer> {
    loop {
        if *stop.borrow() {
            return None;
        }
        if let Ok(instance) = create_instance(name, descriptor, false) {
            return Some(instance);
        }
        tokio::select! {
            _ = stop.changed() => return None,
            _ = sleep(Duration::from_millis(25)) => {}
        }
    }
}

async fn refuse(pipe: NamedPipeServer) {
    let mut pipe = pipe;
    let _ = send(&mut pipe, &refusal(TOO_MANY)).await;
}

async fn send<W: AsyncWriteExt + Unpin>(out: &mut W, value: &Value) -> io::Result<()> {
    out.write_all(line_of(value).as_bytes()).await?;
    out.flush().await
}

/// One client: the token line, then one message per line in and out. True
/// when the client joined, so that its leaving is announced.
///
/// A connection the server ends (a cut, or a handshake that timed out) is
/// disconnected, so the client's end breaks at once and its instance is
/// released instead of waiting for the client to close its handle. One the
/// client ended, or that was answered with a refusal, is only dropped:
/// disconnecting would discard a refusal the client has yet to read.
async fn connection(
    pipe: NamedPipeServer, token: &str, id: ClientId, handler: &Handler, observer: &Observer,
    cut: watch::Receiver<bool>,
) -> bool {
    let (read, mut out): (_, WriteHalf<NamedPipeServer>) = tokio::io::split(pipe);
    let mut reader = BufReader::new(read);
    let (joined, ended_by_server) =
        talk(&mut reader, &mut out, token, id, handler, observer, cut).await;
    if ended_by_server {
        let _ = reader.into_inner().unsplit(out).disconnect();
    }
    joined
}

/// The conversation itself: whether the client joined, and whether the
/// server ended it.
async fn talk(
    reader: &mut BufReader<ReadHalf<NamedPipeServer>>, out: &mut WriteHalf<NamedPipeServer>,
    token: &str, id: ClientId, handler: &Handler, observer: &Observer,
    mut cut: watch::Receiver<bool>,
) -> (bool, bool) {
    let mut line = String::new();
    // Each wait below is raced against the cut, so a disconnect or a stop
    // ends it at once rather than when the client next speaks.
    let spoke = tokio::select! {
        read = timeout(HANDSHAKE_TIMEOUT, reader.read_line(&mut line)) => match read {
            Ok(Ok(count)) => (count > 0, false),
            Ok(Err(_)) => (false, false),
            Err(_) => (false, true),
        },
        _ = cut.changed() => (false, true),
    };
    if !spoke.0 {
        return (false, spoke.1);
    }
    if let Hello::Refuse(reason) = judge_hello(line.trim_end(), token) {
        let _ = send(out, &refusal(reason)).await;
        return (false, false);
    }
    if send(out, &ready()).await.is_err() {
        return (false, false);
    }
    observer(Presence::Joined(id));
    let mut buffer = String::new();
    loop {
        buffer.clear();
        let read = tokio::select! {
            _ = cut.changed() => return (true, true),
            read = reader.read_line(&mut buffer) => read,
        };
        if !matches!(read, Ok(count) if count > 0) {
            return (true, false);
        }
        let Ok(message) = serde_json::from_str::<Value>(buffer.trim_end_matches(['\r', '\n']))
        else {
            if send(out, &parse_error()).await.is_err() {
                return (true, false);
            }
            continue;
        };
        // The handler may wait on the app for minutes; it runs off the
        // reactor, and a cut abandons the wait.
        let call = {
            let handler = handler.clone();
            tokio::task::spawn_blocking(move || handler(id, &message))
        };
        let answer = tokio::select! {
            _ = cut.changed() => return (true, true),
            joined = call => match joined {
                Ok(answer) => answer,
                Err(_) => return (true, false),
            },
        };
        let Some(answer) = answer else {
            continue;
        };
        if send(out, &answer).await.is_err() {
            return (true, false);
        }
    }
}
