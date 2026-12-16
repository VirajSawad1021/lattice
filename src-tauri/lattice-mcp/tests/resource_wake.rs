//! A program that is not inside `wait_for_activity` is woken when the writer
//! sends it a note (LATT-663): it subscribes to `lattice://requests` through
//! the real bridge, the host tells it the resource changed, and reading it
//! returns the request. A stand-in MCP client plays the program, over the
//! bridge's stdin and stdout as a coding agent's client does; the app's side
//! is the real host socket and the same code the app answers with.
//!
//! The stand-in leaves unproven what only the native app does: that sending a
//! note in its window calls `resources::notify`. Unix only: a Windows pipe
//! carries no lines the host sends on its own.
//!
//! A Lattice that starts, restarts or updates while the program waits is a
//! host that stops and a new one, with a session of its own, that the bridge
//! finds through the same session file.

#![cfg(unix)]

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use lattice_mcp::{
    protocol::{self, Step},
    resource_wire,
    resources::{self, ResourceCall, Subscriptions},
    server::{self, ClientId, Presence, SocketServer, Stopper},
    session::{self, SessionFile},
    tools::Catalog,
    world::{ProjectView, WindowView, World},
};
use serde_json::{Value, json};

const PROGRAM: &str = "stand-in";

/// How long a step that happens takes at most.
const WAIT: Duration = Duration::from_secs(10);

/// The host as the native app runs it, over a world of one project.
struct Host {
    stopper: Arc<Stopper>,
    subscriptions: Arc<Subscriptions>,
    names: Arc<Mutex<HashMap<ClientId, String>>>,
    serving: Option<thread::JoinHandle<()>>,
    socket: std::path::PathBuf,
    token: String,
    /// Each connection that subscribed, once its subscription is kept.
    subscribed: mpsc::Receiver<ClientId>,
    /// Each connection that presented the token.
    joined: mpsc::Receiver<ClientId>,
}

fn host(data: &Path, project: &Path) -> Host {
    let token = server::new_token();
    let socket = SocketServer::bind(data, &token).unwrap();
    let path = socket.socket_path().to_path_buf();
    let stopper = Arc::new(socket.stopper());
    let subscriptions = Arc::new(Subscriptions::new());
    let names: Arc<Mutex<HashMap<ClientId, String>>> = Arc::default();
    let world = World {
        windows: vec![WindowView {
            id: 1,
            projects: vec![ProjectView {
                name: "paper".into(),
                root: project.to_path_buf(),
                live: None,
            }],
            shown: Some(0),
        }],
    };
    let (answering, named) = (subscriptions.clone(), names.clone());
    let (subscribing, subscribed) = mpsc::channel();
    let (joining, joined) = mpsc::channel();
    let serving = thread::spawn(move || {
        socket.serve(
            Arc::new(move |client, message| {
                if let Some(name) = protocol::client_name(message) {
                    named.lock().unwrap().insert(client, name);
                }
                match protocol::handle(&Catalog::shared(), &world, message) {
                    Step::Reply(reply) => Some(reply),
                    Step::Resource { id, call } => {
                        let program =
                            named.lock().unwrap().get(&client).cloned().unwrap_or_default();
                        let answer =
                            resources::answer(id, call, &world, client, &program, &answering);
                        if call == ResourceCall::Subscribe {
                            let _ = subscribing.send(client);
                        }
                        Some(answer)
                    }
                    _ => None,
                }
            }),
            Arc::new(move |presence: Presence| {
                if let Presence::Joined(client) = presence {
                    let _ = joining.send(client);
                }
            }),
        )
    });
    Host {
        stopper,
        subscriptions,
        names,
        serving: Some(serving),
        socket: path,
        token,
        subscribed,
        joined,
    }
}

impl Host {
    /// Lattice quitting: the socket goes, and every connection with it.
    fn stop(&mut self) {
        self.stopper.stop();
        self.serving.take().unwrap().join().unwrap();
    }

    /// What the app does when the writer sends a note to `program`.
    fn note_sent_to(&self, program: &str) -> usize {
        let names = self.names.lock().unwrap();
        resources::notify(
            &self.subscriptions,
            &self.stopper,
            names.iter().map(|(id, name)| (*id, name.as_str())),
            program,
        )
    }
}

/// An MCP client over the bridge's stdio.
struct Client {
    bridge: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<Value>,
    next: u64,
}

fn client(session_file: &Path) -> Client {
    let mut bridge = Command::new(env!("CARGO_BIN_EXE_lattice-mcp-bridge"))
        .env(session::ENV_SESSION, session_file)
        .env_remove("LATTICE_AGENT_PANEL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin: ChildStdin = bridge.stdin.take().unwrap();
    let stdout: ChildStdout = bridge.stdout.take().unwrap();
    let (send, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = send.send(serde_json::from_str(&line).unwrap());
        }
    });
    Client { bridge, stdin, lines, next: 0 }
}

impl Client {
    fn notify(&mut self, method: &str) {
        writeln!(self.stdin, "{}", json!({ "jsonrpc": "2.0", "method": method })).unwrap();
    }

    /// Send a request and return its answer, skipping nothing: a line that
    /// is not the answer is a failure here.
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(self.stdin, "{request}").unwrap();
        let answer = self.lines.recv_timeout(Duration::from_secs(10)).expect("an answer");
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }

    fn requests(&mut self) -> Vec<Value> {
        let read = self.ask("resources/read", json!({ "uri": resource_wire::REQUESTS_URI }));
        let text = read["result"]["contents"][0]["text"].as_str().expect("text").to_string();
        serde_json::from_str::<Value>(&text).unwrap()["requests"].as_array().unwrap().clone()
    }
}

/// Make `host` the session a bridge started with `session_file` finds.
fn publish(dir: &Path, host: &Host, session_file: &Path) {
    let session = SessionFile {
        socket: host.socket.clone(),
        token: host.token.clone(),
        pid: std::process::id(),
    };
    session::write(dir, &session).unwrap();
    std::fs::rename(session::path_in(dir), session_file).unwrap();
}

fn send_note(project: &Path, program: &str) {
    let note = json!({
        "id": "n1", "number": 1, "path": "main.tex", "from": 0, "to": 5, "quote": "Hello",
        "body": "Shorten this.", "authorId": "writer", "authorName": "Writer",
        "createdAt": "2026-12-15T18:00:00.000Z", "updatedAt": "2026-12-15T18:00:00.000Z",
        "revision": {
            "round": 0, "state": "requested", "agent": program,
            "at": "2026-12-15T18:00:01.000Z",
        },
    });
    let file = project.join(".research").join("annotations.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, json!({ "annotations": [note], "rounds": [] }).to_string()).unwrap();
}

// A program subscribes through the bridge, the writer sends it a note, and
// it hears of the note without calling anything.
#[test]
fn a_subscribed_program_is_woken_when_a_note_is_sent_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("paper");
    std::fs::create_dir_all(&project).unwrap();
    let mut host = host(dir.path(), &project);
    let session_file = dir.path().join("session.json");
    publish(dir.path(), &host, &session_file);

    let mut program = client(&session_file);
    let init = program.ask(
        "initialize",
        json!({ "protocolVersion": protocol::PROTOCOL_VERSION, "clientInfo": { "name": PROGRAM } }),
    );
    assert_eq!(init["result"]["protocolVersion"], protocol::PROTOCOL_VERSION);
    assert_eq!(init["result"]["capabilities"]["resources"]["subscribe"], true);
    program.notify("notifications/initialized");
    let listed = program.ask("resources/list", json!({}));
    assert_eq!(listed["result"]["resources"][0]["uri"], resource_wire::REQUESTS_URI);
    assert!(program.requests().is_empty());

    // Not subscribed yet: a note sent now wakes no one.
    send_note(&project, PROGRAM);
    assert_eq!(host.note_sent_to(PROGRAM), 0);
    assert!(program.lines.recv_timeout(Duration::from_millis(300)).is_err());

    program.ask("resources/subscribe", json!({ "uri": resource_wire::REQUESTS_URI }));
    // A note sent to another program wakes this one no more.
    assert_eq!(host.note_sent_to("another"), 0);
    assert_eq!(host.note_sent_to(PROGRAM), 1);
    let woken = program.lines.recv_timeout(Duration::from_secs(10)).expect("a notification");
    assert_eq!(woken, resource_wire::updated());
    assert_eq!(woken["method"], "notifications/resources/updated");
    assert!(woken.get("id").is_none());

    // It reads the request, and the next answer is still its own.
    let requests = program.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["annotation"], "n1");
    assert_eq!(requests[0]["quote"], "Hello");
    assert_eq!(requests[0]["note"], "Shorten this.");
    assert_eq!(requests[0]["path"], "main.tex");

    // Unsubscribed, it is not woken again.
    program.ask("resources/unsubscribe", json!({ "uri": resource_wire::REQUESTS_URI }));
    assert_eq!(host.note_sent_to(PROGRAM), 0);

    let _ = program.bridge.kill();
    program.bridge.wait().unwrap();
    host.stop();
}

// Lattice not running: the bridge still lists the resource and reads it as
// empty, and accepts a subscription for when Lattice comes.
#[test]
fn without_lattice_the_bridge_lists_the_resource_and_reads_it_empty() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-session.json");
    let mut program = client(&missing);
    let init = program.ask("initialize", json!({ "clientInfo": { "name": PROGRAM } }));
    assert_eq!(init["result"]["capabilities"]["resources"]["subscribe"], true);
    let listed = program.ask("resources/list", json!({}));
    assert_eq!(listed["result"]["resources"][0]["uri"], resource_wire::REQUESTS_URI);
    assert!(program.requests().is_empty());
    let subscribed =
        program.ask("resources/subscribe", json!({ "uri": resource_wire::REQUESTS_URI }));
    assert_eq!(subscribed["result"], json!({}));
    let other = program.ask("resources/read", json!({ "uri": "lattice://elsewhere" }));
    assert_eq!(other["error"]["code"], -32002);
    let _ = program.bridge.kill();
    program.bridge.wait().unwrap();
}

// Lattice starting after the program subscribed: the bridge finds the new
// session by itself and subscribes the program there, so the program is woken
// with no call in between and without subscribing twice.
#[test]
fn a_subscription_made_before_lattice_started_wakes_the_program_once_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("paper");
    std::fs::create_dir_all(&project).unwrap();
    let session_file = dir.path().join("session.json");
    let mut program = client(&session_file);
    program.ask("initialize", json!({ "clientInfo": { "name": PROGRAM } }));
    program.notify("notifications/initialized");
    let subscribed =
        program.ask("resources/subscribe", json!({ "uri": resource_wire::REQUESTS_URI }));
    assert_eq!(subscribed["result"], json!({}));

    let mut host = host(dir.path(), &project);
    publish(dir.path(), &host, &session_file);
    assert_eq!(
        host.subscribed.recv_timeout(WAIT),
        Ok(1),
        "the bridge subscribed on the new connection with no call from the program"
    );

    send_note(&project, PROGRAM);
    assert_eq!(host.note_sent_to(PROGRAM), 1);
    let woken = program.lines.recv_timeout(WAIT).expect("a notification");
    assert_eq!(woken, resource_wire::updated());
    assert_eq!(program.requests().len(), 1);

    let _ = program.bridge.kill();
    program.bridge.wait().unwrap();
    host.stop();
}

// The stand-in for a Lattice that restarts or updates while the program waits
// for notes: subscribe, restart the host with no call from the program, send
// a note, and the program hears of it. Only the bridge's own requests reach
// the new host in between, and none of their answers reach the program.
#[test]
fn a_subscribed_program_is_woken_after_lattice_restarts_without_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("paper");
    std::fs::create_dir_all(&project).unwrap();
    let session_file = dir.path().join("session.json");
    let mut first = host(dir.path(), &project);
    publish(dir.path(), &first, &session_file);
    let mut program = client(&session_file);
    program.ask("initialize", json!({ "clientInfo": { "name": PROGRAM } }));
    program.notify("notifications/initialized");
    program.ask("resources/subscribe", json!({ "uri": resource_wire::REQUESTS_URI }));
    assert_eq!(first.subscribed.recv_timeout(WAIT), Ok(1));

    first.stop();
    let mut second = host(dir.path(), &project);
    publish(dir.path(), &second, &session_file);
    assert_eq!(
        second.subscribed.recv_timeout(WAIT),
        Ok(1),
        "the bridge subscribed the program on the new session by itself"
    );
    assert_eq!(second.names.lock().unwrap().get(&1).map(String::as_str), Some(PROGRAM));

    send_note(&project, PROGRAM);
    assert_eq!(second.note_sent_to(PROGRAM), 1);
    let woken = program.lines.recv_timeout(WAIT).expect("a notification");
    assert_eq!(woken, resource_wire::updated());
    let requests = program.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["annotation"], "n1");

    let _ = program.bridge.kill();
    program.bridge.wait().unwrap();
    second.stop();
}

// Disconnect in Lattice's title bar is the writer's: the bridge does not come
// back to that session by itself, however long it waits, and joins the next
// one, a restart, as it would after Lattice quit.
#[test]
fn a_program_the_writer_disconnected_stays_out_until_lattice_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("paper");
    std::fs::create_dir_all(&project).unwrap();
    let session_file = dir.path().join("session.json");
    let mut first = host(dir.path(), &project);
    publish(dir.path(), &first, &session_file);
    let mut program = client(&session_file);
    program.ask("initialize", json!({ "clientInfo": { "name": PROGRAM } }));
    program.notify("notifications/initialized");
    program.ask("resources/subscribe", json!({ "uri": resource_wire::REQUESTS_URI }));
    assert_eq!(first.joined.recv_timeout(WAIT), Ok(1));
    assert_eq!(first.subscribed.recv_timeout(WAIT), Ok(1));

    first.stopper.disconnect(1);
    // Four of the bridge's looks for a session, which are 500 ms apart.
    assert_eq!(
        first.joined.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Timeout),
        "the bridge came back to the session that cut it off"
    );

    first.stop();
    let mut second = host(dir.path(), &project);
    publish(dir.path(), &second, &session_file);
    assert_eq!(second.subscribed.recv_timeout(WAIT), Ok(1));
    send_note(&project, PROGRAM);
    assert_eq!(second.note_sent_to(PROGRAM), 1);
    let woken = program.lines.recv_timeout(WAIT).expect("a notification");
    assert_eq!(woken, resource_wire::updated());

    let _ = program.bridge.kill();
    program.bridge.wait().unwrap();
    second.stop();
}
