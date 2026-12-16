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
//!   Settings › Agent › MCP does (`agents.rs`, the same code).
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
//! reconnect to a session it already held: only a new session (a restart)
//! brings it back.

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

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        None => cli::stdio(None),
        Some("tools") if args.len() == 1 => cli::tools(),
        Some(verb @ ("setup" | "remove" | "status")) => cli::agents(verb, &args[1..]),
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
    }

    impl Link {
        /// `relay`: pass the host's own lines on to stdout, which only the
        /// MCP server does; the command-line forms print their own output.
        fn open(socket: &Path, token: &str, host_pid: u32, relay: bool) -> Result<Self, String> {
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
            let answers = {
                let (lines, answers) = std::sync::mpsc::channel();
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
                });
                answers
            };
            #[cfg(windows)]
            let answers = (read, relay);
            Ok(Self { write, answers, token: token.to_string() })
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

    fn connect(session: &SessionFile, relay: bool) -> Result<Link, String> {
        Link::open(&session.socket, &session.token, session.pid, relay)
    }

    /// The MCP server on stdio. `fixed` is a socket and token given on the
    /// command line, which ties the bridge to that one session.
    pub fn stdio(fixed: Option<(String, Option<String>)>) -> Result<u8, String> {
        let panel = std::env::var_os(ENV_PANEL).is_some();
        let mut link = match &fixed {
            Some((socket, token)) => {
                let token = token.clone().unwrap_or_else(|| token_of(socket));
                // The older form names no process, so there is none to check
                // the pipe against: it is the caller's own, by its token.
                Some(Link::open(Path::new(socket), &token, 0, true)?)
            }
            // A host that is not up is not an error: the first call that finds
            // it connects.
            None if panel => None,
            None => running().ok().and_then(|session| connect(&session, true).ok()),
        };
        // The token of a connection Lattice cut off (Disconnect in the title
        // bar), which is not undone behind the writer's back: only a new
        // session, a restart, replaces it.
        let mut cut_off: Option<String> = None;
        let mut initialize: Option<String> = None;
        // What the client subscribed to, so that a connection made later (a
        // Lattice that started or restarted) is subscribed the same way.
        let mut subscribed: Vec<String> = Vec::new();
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
            if message["method"] == "initialize" {
                initialize = Some(line.clone());
            }
            // A notification (no `id`) takes no answer; waiting for one would
            // read the next answer into the wrong place.
            let expects_reply = message.get("id").is_some();
            let reply = if panel {
                local_reply(&message, NOT_RUNNING, true)
            } else {
                let mut why = NOT_RUNNING.to_string();
                let mut answer: Option<Option<String>> = None;
                // Twice: a connection that turns out to be gone is replaced by
                // the new session of a Lattice that restarted.
                for _ in 0..2 {
                    if link.is_none() && fixed.is_none() {
                        match running() {
                            Ok(session) if Some(&session.token) == cut_off.as_ref() => {
                                why = "Lattice disconnected this program from its title bar. Restart the agent to connect again.".to_string();
                                break;
                            }
                            Ok(session) => {
                                link = connect(&session, true).ok();
                                // The host has not heard this client's
                                // `initialize` on a new connection.
                                if let (Some(link), Some(initialize)) = (link.as_mut(), &initialize)
                                    && message["method"] != "initialize"
                                {
                                    let _ = link.exchange(initialize, true);
                                    let _ = link.exchange(
                                        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                                        false,
                                    );
                                    for uri in &subscribed {
                                        let again = json!({
                                            "jsonrpc": "2.0", "id": "lattice-bridge-resubscribe",
                                            "method": "resources/subscribe",
                                            "params": { "uri": uri },
                                        });
                                        let _ = link.exchange(&again.to_string(), true);
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let Some(open) = link.as_mut() else {
                        break;
                    };
                    match open.exchange(&line, expects_reply) {
                        Ok(reply) => {
                            answer = Some(reply);
                            break;
                        }
                        Err(()) => {
                            if fixed.is_some() {
                                return Err("Lattice closed the session.".to_string());
                            }
                            cut_off = link.take().map(|lost| lost.token);
                        }
                    }
                }
                match answer {
                    Some(reply) => reply,
                    None => local_reply(&message, &why, false),
                }
            };
            if let Some(reply) = reply {
                note_subscription(&message, &reply, &mut subscribed);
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
        let mut link = connect(&running()?, false)?;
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

    /// `setup`, `remove` and `status`: the same code as Settings › Agent › MCP.
    pub fn agents(verb: &str, names: &[String]) -> Result<u8, String> {
        use super::agents::{self, Env, Status};

        let support = dirs::data_dir().ok_or("This account has no support folder.")?;
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let data = std::env::var_os("LATTICE_MCP_DATA")
            .map(std::path::PathBuf::from)
            .or_else(|| agents::data_folder_for(&exe, &support))
            .ok_or("Open Lattice once first: it puts the bridge where every agent can find it.")?;
        // With the data folder named by hand there may be no app that has
        // put the bridge at its stable path yet (a scripted setup), so this
        // program does.
        if std::env::var_os("LATTICE_MCP_DATA").is_some() && !agents::link_path(&data).exists() {
            agents::repoint(&data, &exe).map_err(|error| error.to_string())?;
        }
        let env = Env::current(agents::link_path(&data));
        let chosen: Vec<&agents::Agent> = if names.is_empty() {
            agents::AGENTS.iter().filter(|agent| agent.found(&env)).collect()
        } else {
            names
                .iter()
                .map(|name| {
                    agents::find(name).ok_or_else(|| {
                        format!(
                            "No agent called {name}. Try: {}.",
                            agents::AGENTS
                                .iter()
                                .map(|agent| agent.id)
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })
                })
                .collect::<Result<_, _>>()?
        };
        if verb == "status" {
            for agent in agents::AGENTS {
                let found = agent.found(&env);
                if !found
                    && !names
                        .iter()
                        .any(|name| agents::find(name).is_some_and(|wanted| wanted.id == agent.id))
                {
                    continue;
                }
                let state = if !found {
                    "not installed".to_string()
                } else {
                    match agent.status(&env) {
                        Status::Elsewhere(path) => format!("points elsewhere ({path})"),
                        other => other.word().to_string(),
                    }
                };
                println!("{:<20} {state}", agent.name);
            }
            let host = match settings_host(&data) {
                Some(true) => "on",
                Some(false) => "off",
                None => "unknown",
            };
            let running = if running().is_ok() { "running" } else { "not running" };
            println!("\nLattice: {running}; MCP host setting: {host}");
            return Ok(0);
        }
        if chosen.is_empty() {
            println!("No agent from the list was found on this computer.");
            println!(
                "Any other agent takes this as its MCP server command, with no arguments:\n  {}",
                env.bridge.display()
            );
            if let Some(wsl) = agents::places::wsl_path(&env.bridge) {
                println!("An agent running inside WSL takes this one:\n  {wsl}");
            }
            return Ok(0);
        }
        let mut failed = false;
        let mut restart = Vec::new();
        for agent in chosen {
            let outcome = if verb == "setup" { agent.connect(&env) } else { agent.remove(&env) };
            match outcome {
                Ok(()) => {
                    println!(
                        "✓ {}: {}",
                        agent.name,
                        if verb == "setup" { "connected" } else { "removed" }
                    );
                    if agent.restart {
                        restart.push(agent.name);
                    }
                }
                Err(error) => {
                    failed = true;
                    println!("✗ {error}");
                }
            }
        }
        if !restart.is_empty() {
            println!("Restart {} for the change to take effect.", restart.join(", "));
        }
        if verb == "setup" {
            match turn_host_on(&data) {
                Ok(true) if running().is_err() => {
                    println!("The MCP host is on from the next time Lattice opens: open Lattice.")
                }
                Ok(_) => println!("Lattice's MCP host is on."),
                Err(error) => println!("Turn on Settings › Agent › MCP in Lattice: {error}"),
            }
        }
        Ok(u8::from(failed))
    }

    /// Lattice's settings file.
    fn settings_file(data: &Path) -> std::path::PathBuf {
        std::env::var_os("LATTICE_GPUI_STATE_DIR")
            .map_or_else(|| data.to_path_buf(), std::path::PathBuf::from)
            .join("settings.json")
    }

    /// Whether `data` is the classic app's folder, whose switch is
    /// `mcp/host.json` rather than a setting.
    fn is_classic(data: &Path) -> bool {
        data.file_name().is_some_and(|name| name == super::session::CLASSIC_FOLDER)
    }

    fn settings_host(data: &Path) -> Option<bool> {
        if is_classic(data) {
            return Some(super::hostfile::read(data) == Some(true));
        }
        let text = std::fs::read_to_string(settings_file(data)).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        Some(value.get("mcpHost") == Some(&Value::Bool(true)))
    }

    /// Set `mcpHost` in Lattice's settings file, which a running Lattice
    /// watches and acts on. `Ok(true)` when this turned it on.
    fn turn_host_on(data: &Path) -> Result<bool, String> {
        if is_classic(data) {
            // A running classic Lattice watches the file and opens the host
            // within a second; one that is not running reads it at launch.
            if super::hostfile::read(data) == Some(true) {
                return Ok(false);
            }
            super::hostfile::write(data, true)?;
            return Ok(true);
        }
        let path = settings_file(data);
        let text = std::fs::read_to_string(&path)
            .map_err(|_| "Lattice has not saved its settings yet; open it once.".to_string())?;
        let mut value: Value = serde_json::from_str(&text)
            .map_err(|_| "Lattice's settings file is not readable.".to_string())?;
        let object = value.as_object_mut().ok_or("Lattice's settings file is not readable.")?;
        if object.get("mcpHost") == Some(&Value::Bool(true)) {
            return Ok(false);
        }
        object.insert("mcpHost".into(), Value::Bool(true));
        let staged = path.with_extension("json.partial");
        let mut body = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
        body.push('\n');
        std::fs::write(&staged, body).map_err(|error| error.to_string())?;
        std::fs::rename(&staged, &path).map_err(|error| error.to_string())?;
        Ok(true)
    }
}
