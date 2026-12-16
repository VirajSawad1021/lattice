//! `lattice-mcp-bridge`: the tiny process a coding agent launches to reach
//! Lattice's workspace tools over MCP (lattice#1454). The native and the
//! classic app share it; it depends on std, `serde_json`, `dirs` and the
//! system's own library, and nothing else of Lattice.
//!
//! - `lattice-mcp-bridge` with no argument is the MCP server for a client that
//!   speaks stdio. It finds the running app through the session file the host
//!   writes (`session.rs`), so registering it once (`lattice-mcp-bridge
//!   setup`, or Connect in Settings) outlives restarts of Lattice: when the
//!   app restarts, the bridge connects to the new session and carries on.
//! - While the client is subscribed to a resource, it does not wait for the
//!   client's next call to do so: on Unix it watches for Lattice's new
//!   session (Lattice starting, restarting or updating) and joins it,
//!   introducing the client and subscribing it again, so a note the writer
//!   sends to the program still wakes it.
//! - Lattice not running is not a wait: the bridge answers `initialize` and
//!   `tools/list` at once from the catalog Lattice saved at its last launch
//!   (`session.rs` `catalog_path_in`), answers each call with a plain
//!   "open Lattice" error, and connects the moment a call finds Lattice
//!   running. An agent such as Codex starts every server it has registered at
//!   every start, so waiting there would stall each one.
//! - Started by Lattice's own Agent panel (`LATTICE_AGENT_PANEL` is set in its
//!   environment), it offers no tools: the panel has them already.
//! - `lattice-mcp-bridge setup [agent…]`, `remove [agent…]` and `status`
//!   register this bridge with the agents on this computer, the way
//!   Settings › Agent › MCP does (`agents.rs`, the same code;
//!   `bridge_setup.rs`).
//! - `lattice-mcp-bridge tools` lists the tools and what each takes.
//! - `lattice-mcp-bridge call <tool> [json]` runs one tool with its arguments
//!   as a JSON object, prints its answer, and exits 1 when the call was
//!   refused. These two serve an agent that has a shell and no MCP.
//! - `lattice-mcp-bridge <socket-path> [token]` is the older form, tied to
//!   one session's socket.
//!
//! It carries bytes and nothing else: one JSON-RPC message per line to the
//! app's Unix socket (a named pipe on Windows), and an answer back for every message that has an `id`.
//! A line the host sends on its own (a `method`, no request behind it, such
//! as `notifications/resources/updated`) is relayed to the client the moment
//! it arrives, between answers, and is never taken for an answer.
//! The protocol, the tools and everything a call does live in the app
//! (`src-tauri/lattice-mcp`), so the bridge cannot drift from it. Its first line is
//! Lattice's session handshake, not an MCP message; the app refuses a
//! connection whose token does not match.
//!
//! A program the writer disconnects from the title bar gets its socket closed
//! and the same session still answers on a new one, so the bridge does not
//! reconnect to a session it already held, on a call or by itself: only a
//! new session (a restart) brings it back.

#[allow(dead_code)]
#[path = "../session.rs"]
mod session;

#[allow(dead_code)]
#[path = "../hostfile.rs"]
mod hostfile;

#[allow(dead_code)]
#[path = "../agents.rs"]
mod agents;

// What the bridge answers itself while Lattice is not running.
#[allow(dead_code)]
#[path = "../bridge_offline.rs"]
mod offline;

// The words the app uses for its resource, so the bridge says the same while
// Lattice is not running.
#[allow(dead_code)]
#[path = "../resource_wire.rs"]
mod resource_wire;

#[path = "../bridge_setup.rs"]
mod setup;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        None => cli::stdio(None),
        Some("tools") if args.len() == 1 => cli::tools(),
        Some(verb @ ("setup" | "remove" | "status")) => setup::run(verb, &args[1..]),
        Some("call") if (2..=3).contains(&args.len()) => {
            cli::call(&args[1], args.get(2).map(String::as_str))
        }
        Some("--help" | "-h" | "help") => {
            print!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Some(socket)
            if socket.contains('/') || socket.contains('\\') || socket.ends_with(".sock") =>
        {
            cli::stdio(Some((socket.to_string(), args.get(1).cloned())))
        }
        Some(_) => {
            eprint!("{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("lattice-mcp-bridge: {error}");
            ExitCode::from(1)
        }
    }
}

mod cli {
    use std::{
        io::{BufRead, BufReader, Write},
        path::Path,
        sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    };

    use serde_json::{Value, json};

    use super::{
        offline::{catalog, local_reply},
        session::{self, SessionFile},
    };

    pub const USAGE: &str = "usage:\n  lattice-mcp-bridge                   serve MCP on stdio\n  lattice-mcp-bridge setup [agent…]    connect the agents on this computer to Lattice\n  lattice-mcp-bridge remove [agent…]   disconnect them\n  lattice-mcp-bridge status            show which agents are connected\n  lattice-mcp-bridge tools             list the tools\n  lattice-mcp-bridge call <tool> [json]  run one tool\n";

    /// Set in the environment Lattice starts its Agent panel's agents with.
    const ENV_PANEL: &str = "LATTICE_AGENT_PANEL";

    const NOT_RUNNING: &str = "Lattice isn't running, or its MCP host is off. Open Lattice (Settings › Agent › MCP turns the host on), then call again.";

    const CUT_OFF: &str =
        "Lattice disconnected this program from its title bar. Restart the agent to connect again.";

    /// How often a bridge whose client is subscribed looks for Lattice's new
    /// session while Lattice is away. Lattice offers to send a note only to a
    /// program connected now, so the program must be back in its title bar
    /// by the time the writer has a project open.
    #[cfg(unix)]
    const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(500);

    /// The host's end of the connection: a Unix socket, or on Windows the
    /// named pipe. The pipe is opened as a file, and a synchronous handle is
    /// right for it here: the bridge writes a request, then reads its answer,
    /// and never reads and writes the same pipe at once.
    #[cfg(unix)]
    type Stream = std::os::unix::net::UnixStream;
    #[cfg(windows)]
    type Stream = std::fs::File;

    #[cfg(unix)]
    fn open_stream(socket: &Path, _: u32) -> std::io::Result<Stream> {
        Stream::connect(socket)
    }

    /// Open the pipe. Between one client connecting and the host making the
    /// next instance, every instance is busy; two agents starting together
    /// meet that, so a busy pipe is retried for a moment.
    #[cfg(windows)]
    fn open_pipe(socket: &Path) -> std::io::Result<std::fs::File> {
        use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;

        let mut attempts = 0;
        loop {
            match std::fs::OpenOptions::new().read(true).write(true).open(socket) {
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && attempts < 40 =>
                {
                    attempts += 1;
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                other => return other,
            }
        }
    }

    /// Open the pipe, then ask the system which process serves it: another
    /// program that created a pipe of the same name first is not Lattice, and
    /// must not be sent the session token.
    #[cfg(windows)]
    fn open_stream(socket: &Path, host_pid: u32) -> std::io::Result<Stream> {
        use std::os::windows::io::AsRawHandle as _;

        use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

        let pipe = open_pipe(socket)?;
        let mut server = 0u32;
        // SAFETY: the handle is the open pipe, and `server` is a local.
        let known =
            unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle().cast(), &mut server) } != 0;
        if host_pid != 0 && (!known || server != host_pid) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the pipe is not served by the Lattice process the session file names",
            ));
        }
        Ok(pipe)
    }

    /// Write one line to the client, whole: the answers and the lines the
    /// host sends on its own come from two threads, and their lines must not
    /// run into each other.
    fn emit(line: &str) -> std::io::Result<()> {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{line}")?;
        out.flush()
    }

    /// Whether a line from the host is one it sent without a request: it
    /// names a method, where an answer carries a result or an error.
    fn unsolicited(line: &str) -> bool {
        serde_json::from_str::<Value>(line).is_ok_and(|message| message.get("method").is_some())
    }

    /// Where a link's answers come from. On Unix a thread reads the host's
    /// lines as they arrive, so a notification reaches the client while the
    /// client is idle. A Windows pipe is a synchronous handle, which queues a
    /// write behind a read that waits: there the bridge reads only after it
    /// has written, and relays what queued up while it was idle then.
    #[cfg(unix)]
    type Answers = std::sync::mpsc::Receiver<String>;
    #[cfg(windows)]
    type Answers = (std::io::Lines<BufReader<Stream>>, bool);

    /// One connection to the host, past its handshake.
    struct Link {
        write: Stream,
        answers: Answers,
        token: String,
        /// Set when the host's end closed, which the thread reading it sees
        /// while the client is idle.
        #[cfg(unix)]
        ended: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Link {
        /// `relay`: pass the host's own lines on to stdout, which only the
        /// MCP server does; the command-line forms print their own output.
        /// `lost` is told when the connection ends, on Unix, where a thread
        /// reads it.
        fn open(
            socket: &Path, token: &str, host_pid: u32, relay: bool, lost: Option<mpsc::Sender<()>>,
        ) -> Result<Self, String> {
            let stream = open_stream(socket, host_pid).map_err(|error| {
                format!(
                    "Lattice is not running with the MCP host on ({}): {error}",
                    socket.display()
                )
            })?;
            let answer = stream.try_clone().map_err(|error| error.to_string())?;
            let mut write = stream;
            let mut read = BufReader::new(answer).lines();
            writeln!(write, "{}", json!({ "lattice": "hello", "token": token }))
                .and_then(|()| write.flush())
                .map_err(|_| "Lattice closed the session.".to_string())?;
            let ready =
                read.next().transpose().map_err(|error| error.to_string())?.unwrap_or_default();
            let ready: Option<Value> = serde_json::from_str(&ready).ok();
            if ready.as_ref().and_then(|ready| ready["lattice"].as_str()) != Some("ready") {
                return Err("Lattice refused the session.".to_string());
            }
            #[cfg(unix)]
            let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
            #[cfg(unix)]
            let answers = {
                let (lines, answers) = mpsc::channel();
                let ended = ended.clone();
                std::thread::spawn(move || {
                    for line in read.map_while(Result::ok) {
                        if unsolicited(&line) {
                            if relay {
                                let _ = emit(&line);
                            }
                        } else if lines.send(line).is_err() {
                            break;
                        }
                    }
                    // Marked before `lost` is told, so the watcher it wakes
                    // finds this link ended.
                    ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    if let Some(lost) = lost {
                        let _ = lost.send(());
                    }
                });
                answers
            };
            // A pipe is read only during an exchange, so nothing sees its end
            // while the client is idle.
            #[cfg(windows)]
            let answers = {
                drop(lost);
                (read, relay)
            };
            Ok(Self {
                write,
                answers,
                token: token.to_string(),
                #[cfg(unix)]
                ended,
            })
        }

        /// Whether the host's end has closed.
        #[cfg(unix)]
        fn ended(&self) -> bool {
            self.ended.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn send(&mut self, line: &str) -> Result<(), ()> {
            writeln!(self.write, "{line}").map_err(|_| ())?;
            self.write.flush().map_err(|_| ())
        }

        /// Send a message; when it takes an answer, the line that comes back.
        /// `Err` means the connection is gone.
        fn exchange(&mut self, line: &str, expects_reply: bool) -> Result<Option<String>, ()> {
            self.send(line)?;
            if !expects_reply {
                return Ok(None);
            }
            self.answer().map(Some)
        }

        /// The next answer. A thread's end is the connection's.
        #[cfg(unix)]
        fn answer(&mut self) -> Result<String, ()> {
            self.answers.recv().map_err(|_| ())
        }

        #[cfg(windows)]
        fn answer(&mut self) -> Result<String, ()> {
            let (lines, relay) = &mut self.answers;
            loop {
                match lines.next() {
                    Some(Ok(line)) if unsolicited(&line) => {
                        if *relay {
                            let _ = emit(&line);
                        }
                    }
                    Some(Ok(line)) => return Ok(line),
                    _ => return Err(()),
                }
            }
        }
    }

    /// The running host's session now, if there is one. Never waits.
    fn running() -> Result<SessionFile, String> {
        session::find().map_err(|_| NOT_RUNNING.to_string())
    }

    fn connect(
        session: &SessionFile, relay: bool, lost: Option<mpsc::Sender<()>>,
    ) -> Result<Link, String> {
        Link::open(&session.socket, &session.token, session.pid, relay, lost)
    }

    /// The bridge's side of the MCP session it serves on stdio: its
    /// connection to Lattice, and what a new connection needs to stand in
    /// for the client. The client's messages and, on Unix, the watcher take
    /// turns with it, so the bridge's own requests on a new connection never
    /// fall between a request of the client's and its answer.
    struct Bridge {
        link: Option<Link>,
        /// A socket and token given on the command line, which tie the bridge
        /// to that one session.
        fixed: bool,
        /// The token of a connection that ended (Lattice quit, or cut this
        /// program off with Disconnect in the title bar), which is not undone
        /// behind the writer's back: only a new session, a restart, replaces
        /// it.
        cut_off: Option<String>,
        /// The client's `initialize`, which introduces it on a new connection.
        initialize: Option<String>,
        /// What the client subscribed to, so that a connection made later (a
        /// Lattice that started or restarted) is subscribed the same way.
        subscribed: Vec<String>,
        /// Handed to each link, whose end wakes the watcher; `None` where no
        /// watcher runs.
        lost: Option<mpsc::Sender<()>>,
    }

    impl Bridge {
        /// Connect to `session`. With `introduce`, once the client has
        /// initialized, the host hears its `initialize` and its subscriptions
        /// again on the new connection; their answers are the bridge's own
        /// and go no further.
        fn join(&mut self, session: &SessionFile, introduce: bool) {
            self.link = connect(session, true, self.lost.clone()).ok();
            if !introduce {
                return;
            }
            let (Some(link), Some(initialize)) = (self.link.as_mut(), &self.initialize) else {
                return;
            };
            let _ = link.exchange(initialize, true);
            let _ =
                link.exchange(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, false);
            for uri in &self.subscribed {
                let again = json!({
                    "jsonrpc": "2.0", "id": "lattice-bridge-resubscribe",
                    "method": "resources/subscribe",
                    "params": { "uri": uri },
                });
                let _ = link.exchange(&again.to_string(), true);
            }
        }

        /// The answer to the client's `line` (`None` for a notification):
        /// Lattice's, or the bridge's own while Lattice is away.
        fn answer(&mut self, line: &str, message: &Value) -> Result<Option<String>, String> {
            // A notification (no `id`) takes no answer; waiting for one would
            // read the next answer into the wrong place.
            let expects_reply = message.get("id").is_some();
            let mut why = NOT_RUNNING;
            // Twice: a connection that turns out to be gone is replaced by
            // the new session of a Lattice that restarted.
            for _ in 0..2 {
                if self.link.is_none() && !self.fixed {
                    match running() {
                        Ok(session) if Some(&session.token) == self.cut_off.as_ref() => {
                            why = CUT_OFF;
                            break;
                        }
                        // An `initialize` is the client introducing itself.
                        Ok(session) => self.join(&session, message["method"] != "initialize"),
                        Err(_) => break,
                    }
                }
                let Some(open) = self.link.as_mut() else {
                    break;
                };
                match open.exchange(line, expects_reply) {
                    Ok(reply) => return Ok(reply),
                    Err(()) if self.fixed => return Err("Lattice closed the session.".to_string()),
                    Err(()) => self.cut_off = self.link.take().map(|lost| lost.token),
                }
            }
            Ok(local_reply(message, why, false))
        }

        /// Join Lattice's new session when the client is subscribed and its
        /// connection is gone. Whether a session is still to be looked for.
        #[cfg(unix)]
        fn rejoin(&mut self) -> bool {
            if self.link.as_ref().is_some_and(Link::ended) {
                self.cut_off = self.link.take().map(|lost| lost.token);
            }
            if self.link.is_some() || self.subscribed.is_empty() || self.initialize.is_none() {
                return false;
            }
            if let Ok(session) = running()
                && Some(&session.token) != self.cut_off.as_ref()
            {
                self.join(&session, true);
            }
            self.link.is_none()
        }
    }

    /// The bridge, even after a panic on the other thread that held it: the
    /// client's messages must still be answered.
    fn lock(bridge: &Mutex<Bridge>) -> MutexGuard<'_, Bridge> {
        bridge.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// While the client is subscribed and Lattice is away (it quit, is
    /// restarting or updating, or has not started), look for its new session
    /// and join it as the client, so a note the writer sends wakes the
    /// program with no call of its own first. Woken when a link ends and
    /// after each of the client's messages; looks every [`LOOK_AGAIN`] while
    /// there is a session to find.
    #[cfg(unix)]
    fn watch(bridge: &Mutex<Bridge>, nudged: &mpsc::Receiver<()>) {
        let mut looking = false;
        loop {
            let woken = if looking {
                nudged.recv_timeout(LOOK_AGAIN)
            } else {
                nudged.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken {
                return;
            }
            looking = lock(bridge).rejoin();
        }
    }

    /// The MCP server on stdio. `fixed` is a socket and token given on the
    /// command line, which ties the bridge to that one session.
    pub fn stdio(fixed: Option<(String, Option<String>)>) -> Result<u8, String> {
        let panel = std::env::var_os(ENV_PANEL).is_some();
        // On Unix the watcher joins Lattice's new session while the client is
        // subscribed. A Windows host sends nothing of its own, so there a
        // connection has nothing to wake the client with before it calls.
        #[cfg(unix)]
        let (nudge, nudged) = {
            let (nudge, nudged) = mpsc::channel();
            ((fixed.is_none() && !panel).then_some(nudge), nudged)
        };
        #[cfg(windows)]
        let nudge: Option<mpsc::Sender<()>> = None;
        let link = match &fixed {
            Some((socket, token)) => {
                let token = token.clone().unwrap_or_else(|| token_of(socket));
                // The older form names no process, so there is none to check
                // the pipe against: it is the caller's own, by its token.
                Some(Link::open(Path::new(socket), &token, 0, true, None)?)
            }
            // A host that is not up is not an error: the first call that finds
            // it connects, or the watcher does.
            None if panel => None,
            None => running().ok().and_then(|session| connect(&session, true, nudge.clone()).ok()),
        };
        let bridge = Arc::new(Mutex::new(Bridge {
            link,
            fixed: fixed.is_some(),
            cut_off: None,
            initialize: None,
            subscribed: Vec::new(),
            lost: nudge.clone(),
        }));
        #[cfg(unix)]
        if nudge.is_some() {
            let bridge = bridge.clone();
            std::thread::spawn(move || watch(&bridge, &nudged));
        }
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let line = line.map_err(|error| error.to_string())?;
            if line.trim().is_empty() {
                continue;
            }
            let message: Value = match serde_json::from_str(&line) {
                Ok(message) => message,
                Err(error) => {
                    eprintln!("lattice-mcp-bridge: the client sent invalid JSON: {error}");
                    continue;
                }
            };
            // A batch or a bare value is not a message this server takes. The
            // host answers it with a null id, so the bridge says so itself
            // and sends nothing on: a forwarded line the bridge did not wait
            // on would leave its answer for the next request to read.
            if !message.is_object() {
                let refusal = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32600, "message": "Not a JSON-RPC message." },
                });
                emit(&refusal.to_string()).map_err(|error| error.to_string())?;
                continue;
            }
            let reply = if panel {
                local_reply(&message, NOT_RUNNING, true)
            } else {
                let mut held = lock(&bridge);
                if message["method"] == "initialize" {
                    held.initialize = Some(line.clone());
                }
                let reply = held.answer(&line, &message)?;
                if let Some(reply) = &reply {
                    note_subscription(&message, reply, &mut held.subscribed);
                }
                reply
            };
            // The client may have subscribed, or its connection changed.
            if let Some(nudge) = &nudge {
                let _ = nudge.send(());
            }
            if let Some(reply) = reply {
                emit(&reply).map_err(|error| error.to_string())?;
            }
        }
        Ok(0)
    }

    /// Keep `subscribed` as the client's subscriptions stand, once Lattice
    /// (or the bridge, while it is away) has accepted a change to them.
    fn note_subscription(message: &Value, reply: &str, subscribed: &mut Vec<String>) {
        let method = message["method"].as_str().unwrap_or_default();
        if !matches!(method, "resources/subscribe" | "resources/unsubscribe") {
            return;
        }
        let Some(uri) = message["params"]["uri"].as_str() else {
            return;
        };
        let accepted =
            serde_json::from_str::<Value>(reply).is_ok_and(|reply| reply.get("error").is_none());
        if !accepted {
            return;
        }
        subscribed.retain(|known| known != uri);
        if method == "resources/subscribe" {
            subscribed.push(uri.to_string());
        }
    }

    /// The token a socket's name carries (`<token>.sock`, or a pipe's
    /// `lattice-mcp-<token>`).
    fn token_of(socket: &str) -> String {
        let stem = Path::new(socket)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        stem.strip_prefix("lattice-mcp-").map_or(stem.clone(), str::to_string)
    }

    /// A session of one request: initialize as this program, then ask.
    fn once(method: &str, params: Value) -> Result<Value, String> {
        let mut link = connect(&running()?, false, None)?;
        let lost = |()| "Lattice closed the session.".to_string();
        let hello = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "lattice-mcp-bridge", "version": env!("CARGO_PKG_VERSION") },
            },
        });
        link.exchange(&hello.to_string(), true).map_err(lost)?;
        let request = json!({ "jsonrpc": "2.0", "id": 2, "method": method, "params": params });
        let reply = link.exchange(&request.to_string(), true).map_err(lost)?.unwrap_or_default();
        let reply: Value = serde_json::from_str(&reply).map_err(|error| error.to_string())?;
        if let Some(error) = reply.get("error") {
            return Err(error["message"]
                .as_str()
                .unwrap_or("Lattice refused the call.")
                .to_string());
        }
        Ok(reply["result"].clone())
    }

    /// Every tool, with what it takes, as lines a person or an agent reads.
    pub fn tools() -> Result<u8, String> {
        let result = match once("tools/list", json!({})) {
            Ok(result) => result,
            // The saved catalog answers without Lattice, as it does for an
            // agent.
            Err(error) => match catalog() {
                Some(catalog) => json!({ "tools": catalog["tools"] }),
                None => return Err(error),
            },
        };
        for tool in result["tools"].as_array().into_iter().flatten() {
            println!(
                "{} — {}",
                tool["name"].as_str().unwrap_or_default(),
                tool["description"].as_str().unwrap_or_default()
            );
            let required: Vec<&str> = tool["inputSchema"]["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if let Some(properties) = tool["inputSchema"]["properties"].as_object() {
                for (name, property) in properties {
                    println!(
                        "    {name} ({}{}): {}",
                        property["type"].as_str().unwrap_or("any"),
                        if required.contains(&name.as_str()) { ", required" } else { "" },
                        property["description"].as_str().unwrap_or_default()
                    );
                }
            }
        }
        Ok(0)
    }

    /// Run one tool; exit status 1 when Lattice refused the call.
    pub fn call(tool: &str, arguments: Option<&str>) -> Result<u8, String> {
        let arguments: Value = match arguments {
            Some(text) => serde_json::from_str(text)
                .map_err(|error| format!("The arguments are not JSON: {error}"))?,
            None => json!({}),
        };
        if !arguments.is_object() {
            return Err("The arguments must be a JSON object.".to_string());
        }
        let result = once("tools/call", json!({ "name": tool, "arguments": arguments }))?;
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        let refused = result["isError"].as_bool().unwrap_or(false);
        if refused {
            eprintln!("{text}");
        } else {
            println!("{text}");
        }
        Ok(u8::from(refused))
    }
}
