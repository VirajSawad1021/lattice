//! The Unix socket transport (macOS and Linux).

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use super::{
    ClientId, HANDSHAKE_TIMEOUT, Handler, Hello, MAX_CLIENTS, Observer, Presence, TOO_MANY,
    judge_hello, line_of, parse_error, ready, refusal, session_dir,
};

/// How often the accept loop looks for the stop flag.
const ACCEPT_POLL: Duration = Duration::from_millis(25);

/// The longest socket path a Unix socket can have (macOS's `sun_path` is 104
/// bytes including its terminating NUL, and Linux's is 108): a longer path is
/// bound in a shorter folder instead, which Settings shows.
pub(super) const MAX_SOCKET_PATH: usize = 100;

/// The streams of the connected clients, which a disconnect shuts.
type Streams = Arc<Mutex<HashMap<ClientId, UnixStream>>>;

/// Where each served client's lines are written. A connection's answers and a
/// line the host sends on its own ([`Stopper::push`]) share one lock, so two
/// lines are never written into each other.
type Writers = Arc<Mutex<HashMap<ClientId, Arc<Mutex<UnixStream>>>>>;

/// How long a write to a client may take. A program that stopped reading its
/// stdin must not hold up the app thread that pushes to it.
const WRITE_PATIENCE: Duration = Duration::from_secs(5);

/// Where a socket goes when the support folder's path is too long for one.
///
/// Linux gives each account `$XDG_RUNTIME_DIR` at 0700, which keeps other
/// accounts out by the folder; a bare `/tmp` is shared, so it is the last
/// resort there. macOS gives each account its own temporary folder at 0700.
/// In either, the socket's own 0600 is what keeps others out for certain.
pub(super) fn short_dir(
    runtime: Option<std::ffi::OsString>, temporary: PathBuf, name: &str,
) -> PathBuf {
    if cfg!(target_os = "linux")
        && let Some(runtime) = runtime
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute() && dir.join(name).as_os_str().len() <= MAX_SOCKET_PATH)
    {
        return runtime;
    }
    temporary
}

/// A listener bound to this session's socket.
pub struct SocketServer {
    listener: UnixListener,
    path: PathBuf,
    token: String,
    stop: Arc<AtomicBool>,
    streams: Streams,
    writers: Writers,
}

impl SocketServer {
    /// Bind the session's socket, creating its folder.
    pub fn bind(data: &Path, token: &str) -> Result<Self, String> {
        let (dir, name) = match session_dir(data).join(format!("{token}.sock")) {
            candidate if candidate.as_os_str().len() <= MAX_SOCKET_PATH => {
                (session_dir(data), format!("{token}.sock"))
            }
            // A support folder deep enough to overflow a socket's path (a
            // household with long names, or a state folder set elsewhere)
            // keeps the socket in a shorter folder of the account's own.
            _ => (
                short_dir(
                    std::env::var_os("XDG_RUNTIME_DIR"),
                    std::env::temp_dir(),
                    &format!("{token}.sock"),
                ),
                format!("{token}.sock"),
            ),
        };
        if dir == session_dir(data) {
            fs::create_dir_all(&dir).map_err(|error| format!("{dir:?}: {error}"))?;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("{dir:?}: {error}"))?;
        }
        let path = dir.join(name);
        // A socket left by a run that died holds no state, and binding over
        // it would fail: the name is this session's alone.
        let _ = fs::remove_file(&path);
        let listener = UnixListener::bind(&path).map_err(|error| format!("{path:?}: {error}"))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("{path:?}: {error}"))?;
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        Ok(Self {
            listener,
            path,
            token: token.to_string(),
            stop: Arc::new(AtomicBool::new(false)),
            streams: Streams::default(),
            writers: Writers::default(),
        })
    }

    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// A handle that ends the server from another thread, and the socket with
    /// it.
    pub fn stopper(&self) -> Stopper {
        Stopper {
            stop: self.stop.clone(),
            streams: self.streams.clone(),
            writers: self.writers.clone(),
        }
    }

    /// Serve connections until the [`Stopper`] asks otherwise. Each
    /// connection is handled on its own thread, so a client that keeps its
    /// connection open does not hold up the next one.
    pub fn serve(self, handler: Handler, observer: Observer) {
        let next = AtomicU64::new(1);
        while !self.stop.load(Ordering::SeqCst) {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // macOS hands an accepted socket the listener's own
                    // O_NONBLOCK, so a read that waits would fail instead of
                    // waiting: this connection reads normally.
                    let _ = stream.set_nonblocking(false);
                    let id = next.fetch_add(1, Ordering::SeqCst);
                    // Registered before the thread starts, so the count the
                    // limit reads includes every connection accepted so far.
                    {
                        let Ok(mut streams) = self.streams.lock() else {
                            break;
                        };
                        if streams.len() >= MAX_CLIENTS {
                            drop(streams);
                            refuse(stream, TOO_MANY);
                            continue;
                        }
                        match stream.try_clone() {
                            Ok(kept) => streams.insert(id, kept),
                            Err(_) => continue,
                        };
                        // A stop sets its flag before it cuts the registered
                        // streams, so one accepted while it ran is either cut
                        // there or sees the flag here; it must not be left to
                        // the handshake's timeout.
                        if self.stop.load(Ordering::SeqCst) {
                            let _ = stream.shutdown(std::net::Shutdown::Both);
                            break;
                        }
                    }
                    let (handler, observer, token, streams, writers) = (
                        handler.clone(),
                        observer.clone(),
                        self.token.clone(),
                        self.streams.clone(),
                        self.writers.clone(),
                    );
                    thread::spawn(move || {
                        if connection(stream, &token, id, &handler, &observer, &writers) {
                            observer(Presence::Left(id));
                        }
                        if let Ok(mut writers) = writers.lock() {
                            writers.remove(&id);
                        }
                        if let Ok(mut streams) = streams.lock() {
                            streams.remove(&id);
                        }
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(ACCEPT_POLL);
                }
                // The socket was removed under us (the app is quitting): out.
                Err(_) => break,
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Ends a [`SocketServer`] from another thread, or one of its clients; the
/// socket goes with the server.
pub struct Stopper {
    stop: Arc<AtomicBool>,
    streams: Streams,
    writers: Writers,
}

impl Stopper {
    /// Stop accepting, and cut every client off: the socket's file goes, but
    /// a connection already made would otherwise stay served.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(streams) = self.streams.lock() {
            for stream in streams.values() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// Send `message` to client `id` as a line of its own, between its
    /// answers, without a request asking for it. Whether it was written: a
    /// client that is not served, or that stopped reading, is cut off.
    pub fn push(&self, id: ClientId, message: &serde_json::Value) -> bool {
        let out = self.writers.lock().ok().and_then(|writers| writers.get(&id).cloned());
        let Some(out) = out else {
            return false;
        };
        if send(&out, message).is_ok() {
            return true;
        }
        // A line half written would run into the next one.
        if let Ok(out) = out.lock() {
            let _ = out.shutdown(std::net::Shutdown::Both);
        }
        false
    }

    /// Cut one client off. It reads the end of its stream and its connection
    /// ends; it may connect again, which is the writer's to allow or not.
    pub fn disconnect(&self, id: ClientId) {
        if let Ok(streams) = self.streams.lock()
            && let Some(stream) = streams.get(&id)
        {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// One client: the token line, then one message per line in and out. True
/// when the client joined, so that its leaving is announced.
fn connection(
    stream: UnixStream, token: &str, id: ClientId, handler: &Handler, observer: &Observer,
    writers: &Writers,
) -> bool {
    let Ok(read) = stream.try_clone() else {
        return false;
    };
    if stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).is_err() {
        return false;
    }
    let mut reader = BufReader::new(read);
    let mut out = stream;
    let mut line = String::new();
    // A read that times out comes back as an error, which counts as nothing
    // read: the connection ends here and the slot goes back to the accept
    // loop.
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return false;
    }
    // The token line is all the connection has read so far; the messages
    // after it may take as long as the writer's prompts do.
    let _ = reader.get_ref().set_read_timeout(None);
    if let Hello::Refuse(reason) = judge_hello(line.trim_end(), token) {
        refuse_line(&mut out, reason);
        return false;
    }
    if write_line(&mut out, &ready()).is_err() {
        return false;
    }
    let _ = out.set_write_timeout(Some(WRITE_PATIENCE));
    let out = Arc::new(Mutex::new(out));
    if let Ok(mut writers) = writers.lock() {
        writers.insert(id, out.clone());
    }
    observer(Presence::Joined(id));
    for line in reader.lines() {
        let Ok(line) = line else { return true };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
            if send(&out, &parse_error()).is_err() {
                return true;
            }
            continue;
        };
        let Some(answer) = handler(id, &message) else {
            continue;
        };
        if send(&out, &answer).is_err() {
            return true;
        }
    }
    true
}

fn send(out: &Mutex<UnixStream>, value: &serde_json::Value) -> std::io::Result<()> {
    let mut out = out.lock().map_err(|_| std::io::Error::other("the writer is poisoned"))?;
    write_line(&mut out, value)
}

fn refuse(stream: UnixStream, reason: &str) {
    let mut stream = stream;
    refuse_line(&mut stream, reason);
}

fn refuse_line(out: &mut UnixStream, reason: &str) {
    let _ = write_line(out, &refusal(reason));
}

fn write_line(out: &mut UnixStream, value: &serde_json::Value) -> std::io::Result<()> {
    out.write_all(line_of(value).as_bytes())?;
    out.flush()
}
