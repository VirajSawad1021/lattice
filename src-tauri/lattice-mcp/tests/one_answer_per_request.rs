//! Between the real bridge and the real host: a request with an id gets
//! exactly one answer, under that id, and a notification gets none.
//!
//! Rule (the first line of the bridge's doc says it carries bytes and nothing
//! else): a bridge that answered a notification would put an answer in the
//! place of the next request's, and one that dropped an answer would leave its
//! agent waiting on a line that never comes. The same holds when the host
//! sends lines of its own between the answers (a subscribed program's
//! `notifications/resources/updated`): they reach the client as they are, and
//! never stand in for an answer. The check is bounded and
//! exhaustive: every sequence of up to [`DEPTH`] messages over the kinds
//! below is fed to one bridge process through its stdin, each message under an
//! id of its own, and the lines it prints are compared with the ids that
//! asked for one, in order.
//!
//! It holds across a restart of Lattice too, where the bridge sends the new
//! host requests of its own (the client's `initialize` again, and its
//! subscription): their answers reach no one, whichever of the client's
//! messages comes first after the restart, and whether it comes before the
//! bridge has joined the new session by itself or after.

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use lattice_mcp::{
    protocol::{self, Step},
    resource_wire,
    resources::{self, ResourceCall, Subscriptions},
    server::{self, ClientId, SocketServer, Stopper},
    session::{self, SessionFile},
    tools::Catalog,
    world::World,
};
use serde_json::{Value, json};

/// The longest sequence tried.
const DEPTH: usize = 3;

/// What a client may send. `expects` is whether MCP gives it an answer: it
/// has an `id`.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Initialize,
    ToolsList,
    ToolCall,
    ToolCallRefused,
    Ping,
    UnknownMethod,
    ResourcesList,
    ResourceRead,
    ResourceSubscribe,
    ResourceUnknown,
    StringId,
    NotificationInitialized,
    NotificationCancelled,
    NotificationUnknown,
    IdWithoutMethod,
    NeitherIdNorMethod,
    Batch,
}

const KINDS: [Kind; 17] = [
    Kind::Initialize,
    Kind::ToolsList,
    Kind::ToolCall,
    Kind::ToolCallRefused,
    Kind::Ping,
    Kind::UnknownMethod,
    Kind::ResourcesList,
    Kind::ResourceRead,
    Kind::ResourceSubscribe,
    Kind::ResourceUnknown,
    Kind::StringId,
    Kind::NotificationInitialized,
    Kind::NotificationCancelled,
    Kind::NotificationUnknown,
    Kind::IdWithoutMethod,
    Kind::NeitherIdNorMethod,
    Kind::Batch,
];

impl Kind {
    /// The message under `id`, and the id it expects an answer under.
    fn message(self, n: u64) -> (Value, Option<Value>) {
        let request = |id: Value, method: &str, params: Value| {
            let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
            (message, Some(id))
        };
        let notification =
            |method: &str| (json!({ "jsonrpc": "2.0", "method": method, "params": {} }), None);
        match self {
            Kind::Initialize => {
                request(json!(n), "initialize", json!({ "clientInfo": { "name": "t" } }))
            }
            Kind::ToolsList => request(json!(n), "tools/list", json!({})),
            Kind::ToolCall => {
                request(json!(n), "tools/call", json!({ "name": "list_open", "arguments": {} }))
            }
            Kind::ToolCallRefused => request(
                json!(n),
                "tools/call",
                json!({ "name": "read_file", "arguments": { "path": "../x" } }),
            ),
            Kind::Ping => request(json!(n), "ping", json!({})),
            Kind::UnknownMethod => request(json!(n), "prompts/list", json!({})),
            Kind::ResourcesList => request(json!(n), "resources/list", json!({})),
            Kind::ResourceRead => {
                request(json!(n), "resources/read", json!({ "uri": resource_wire::REQUESTS_URI }))
            }
            Kind::ResourceSubscribe => request(
                json!(n),
                "resources/subscribe",
                json!({ "uri": resource_wire::REQUESTS_URI }),
            ),
            Kind::ResourceUnknown => {
                request(json!(n), "resources/read", json!({ "uri": "lattice://elsewhere" }))
            }
            Kind::StringId => request(json!(format!("s-{n}")), "ping", json!({})),
            Kind::NotificationInitialized => notification("notifications/initialized"),
            Kind::NotificationCancelled => notification("notifications/cancelled"),
            Kind::NotificationUnknown => notification("notifications/other"),
            Kind::IdWithoutMethod => (json!({ "jsonrpc": "2.0", "id": n }), Some(json!(n))),
            Kind::NeitherIdNorMethod => (json!({ "jsonrpc": "2.0" }), None),
            // Not an object: answered with -32600 under a null id.
            Kind::Batch => {
                (json!([{ "jsonrpc": "2.0", "id": n, "method": "ping" }]), Some(Value::Null))
            }
        }
    }
}

/// Every sequence of one to `DEPTH` kinds.
fn sequences() -> Vec<Vec<Kind>> {
    let mut all = Vec::new();
    let mut level: Vec<Vec<Kind>> = vec![Vec::new()];
    for _ in 0..DEPTH {
        level = level
            .iter()
            .flat_map(|prefix| {
                KINDS.iter().map(move |kind| {
                    let mut next = prefix.clone();
                    next.push(*kind);
                    next
                })
            })
            .collect();
        all.extend(level.iter().cloned());
    }
    all
}

/// A host as the app runs it, which the bridge finds through the session
/// file. It sends its first client (the bridge) a notification every few
/// milliseconds until it stops, so they fall between its answers.
struct Host {
    stopper: Arc<Stopper>,
    serving: thread::JoinHandle<()>,
    pushing: Arc<AtomicBool>,
    pusher: thread::JoinHandle<()>,
    /// Each connection that subscribed. Only the restart check reads it,
    /// which runs where the bridge joins a new session by itself.
    #[cfg_attr(not(unix), allow(dead_code))]
    subscribed: mpsc::Receiver<ClientId>,
}

fn start(dir: &Path, session_file: &Path) -> Host {
    let token = server::new_token();
    let host = SocketServer::bind(dir, &token).unwrap();
    let socket = host.socket_path().to_path_buf();
    let stopper = Arc::new(host.stopper());
    let subscriptions = Arc::new(Subscriptions::new());
    let (subscribing, subscribed) = mpsc::channel();
    let serving = thread::spawn(move || {
        host.serve(
            Arc::new(move |client, message| {
                match protocol::handle(&Catalog::shared(), &World::default(), message) {
                    Step::Reply(reply) => Some(reply),
                    Step::Resource { id, call } => {
                        let answer = resources::answer(
                            id,
                            call,
                            &World::default(),
                            client,
                            "t",
                            &subscriptions,
                        );
                        if call == ResourceCall::Subscribe {
                            let _ = subscribing.send(client);
                        }
                        Some(answer)
                    }
                    _ => None,
                }
            }),
            Arc::new(|_| {}),
        )
    });
    let pushing = Arc::new(AtomicBool::new(true));
    let pusher = {
        let (pushing, stopper) = (pushing.clone(), stopper.clone());
        thread::spawn(move || {
            while pushing.load(Ordering::SeqCst) {
                stopper.push(1, &resource_wire::updated());
                thread::sleep(Duration::from_millis(2));
            }
        })
    };
    // The bridge finds the host through the session file, as an agent's does.
    let session = SessionFile { socket, token, pid: std::process::id() };
    session::write(dir, &session).unwrap();
    std::fs::rename(session::path_in(dir), session_file).unwrap();
    Host { stopper, serving, pushing, pusher, subscribed }
}

impl Host {
    /// Lattice quitting: the socket goes, and every connection with it.
    fn stop(self) {
        self.pushing.store(false, Ordering::SeqCst);
        self.pusher.join().unwrap();
        self.stopper.stop();
        self.serving.join().unwrap();
    }
}

/// The real bridge as an agent starts it, and what it prints: the ids of its
/// answers, and the host's own lines it passed on (a line with a `method`).
struct Bridge {
    process: Child,
    stdin: ChildStdin,
    answers: mpsc::Receiver<Value>,
    notices: mpsc::Receiver<Value>,
}

fn bridge(session_file: &Path) -> Bridge {
    let mut process = Command::new(env!("CARGO_BIN_EXE_lattice-mcp-bridge"))
        .env(session::ENV_SESSION, session_file)
        .env_remove("LATTICE_AGENT_PANEL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = process.stdin.take().unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    // Its output is read on a thread of its own: the bridge answers each line
    // before it reads the next, so a full stdout pipe would stop it taking
    // more, and a bridge that stopped answering must fail the test, not hang
    // it.
    let (answered, answers) = mpsc::channel();
    let (noticed, notices) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        while stdout.read_line(&mut line).unwrap_or(0) > 0 {
            let message: Value = serde_json::from_str(line.trim_end()).unwrap();
            if message.get("method").is_some() {
                let _ = noticed.send(message);
            } else {
                let _ = answered.send(message["id"].clone());
            }
            line.clear();
        }
    });
    Bridge { process, stdin, answers, notices }
}

#[test]
fn a_request_gets_one_answer_under_its_id_and_a_notification_none() {
    let dir = tempfile::tempdir().unwrap();
    let session_file = dir.path().join("session.json");
    let host = start(dir.path(), &session_file);
    let Bridge { process: mut bridge, mut stdin, answers: heard, notices: noticed } =
        bridge(&session_file);
    let mut sent = 0usize;
    let mut expected: Vec<Value> = Vec::new();
    let mut n = 0u64;
    let mut input = String::new();
    for sequence in sequences() {
        for kind in sequence {
            n += 1;
            let (message, id) = kind.message(n);
            input.push_str(&format!("{message}\n"));
            sent += 1;
            expected.extend(id);
        }
    }
    thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let mut answered: Vec<Value> = Vec::new();
    loop {
        match heard.recv_timeout(Duration::from_secs(20)) {
            Ok(id) => answered.push(id),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = bridge.kill();
                panic!(
                    "the bridge stopped answering after {} of {} answers",
                    answered.len(),
                    expected.len()
                );
            }
        }
        if answered.len() == expected.len() {
            // Every answer owed is in: give a stray one the moment it needs,
            // then end the bridge by closing its input (the writer's end
            // closed when its thread ended).
            if let Ok(extra) = heard.recv_timeout(Duration::from_millis(300)) {
                answered.push(extra);
            }
            break;
        }
    }
    // The client heard the host's own lines as they were, whole. A Windows
    // pipe sends none (the native app that sends notes is macOS-only).
    if cfg!(unix) {
        let notice = noticed
            .recv_timeout(Duration::from_secs(5))
            .expect("a notification reached the client");
        assert_eq!(notice, resource_wire::updated());
    }
    let _ = bridge.kill();
    bridge.wait().unwrap();
    host.stop();

    assert!(sent > 1_900, "{sent} messages sent");
    assert_eq!(answered, expected, "the answers are the requests' ids, once each and in order");
}

impl Bridge {
    /// Send `kinds` under ids from `n` on, and wait for every answer they
    /// are owed, adding the ids that asked to `expected` and what came back
    /// to `answered`.
    #[cfg_attr(not(unix), allow(dead_code))]
    fn send(
        &mut self, kinds: &[Kind], n: &mut u64, expected: &mut Vec<Value>,
        answered: &mut Vec<Value>,
    ) {
        let mut input = String::new();
        for kind in kinds {
            *n += 1;
            let (message, id) = kind.message(*n);
            input.push_str(&format!("{message}\n"));
            expected.extend(id);
        }
        self.stdin.write_all(input.as_bytes()).unwrap();
        while answered.len() < expected.len() {
            match self.answers.recv_timeout(Duration::from_secs(20)) {
                Ok(id) => answered.push(id),
                Err(_) => {
                    let _ = self.process.kill();
                    panic!(
                        "the bridge stopped answering after {} of {} answers",
                        answered.len(),
                        expected.len()
                    );
                }
            }
        }
    }
}

// Every kind of message as the first after a restart, in both orders it can
// take with the bridge joining the new session by itself: sent at once, when
// the message finds the new session first (or meets the bridge joining it),
// and sent once the new host holds the bridge's subscription. The bridge
// joins by itself only on Unix, where it can be woken.
#[cfg(unix)]
#[test]
fn a_request_gets_one_answer_under_its_id_across_restarts() {
    let wait = Duration::from_secs(10);
    let dir = tempfile::tempdir().unwrap();
    let session_file = dir.path().join("session.json");
    let mut host = start(dir.path(), &session_file);
    let mut client = bridge(&session_file);
    let (mut n, mut expected, mut answered) = (0u64, Vec::new(), Vec::new());
    client.send(
        &[Kind::Initialize, Kind::NotificationInitialized, Kind::ResourceSubscribe],
        &mut n,
        &mut expected,
        &mut answered,
    );
    assert_eq!(host.subscribed.recv_timeout(wait), Ok(1));
    let mut restarts = 0;
    for kind in KINDS {
        for after_rejoining in [false, true] {
            host.stop();
            host = start(dir.path(), &session_file);
            restarts += 1;
            if after_rejoining {
                assert_eq!(
                    host.subscribed.recv_timeout(wait),
                    Ok(1),
                    "the bridge joined the host of restart {restarts} by itself"
                );
            }
            client.send(&[kind, Kind::Ping], &mut n, &mut expected, &mut answered);
        }
    }
    let stray = client.answers.recv_timeout(Duration::from_millis(300));
    let _ = client.process.kill();
    client.process.wait().unwrap();
    host.stop();

    assert_eq!(answered, expected, "the answers are the requests' ids, once each and in order");
    assert!(stray.is_err(), "an answer no request asked for: {stray:?}");
    let notices: Vec<Value> = client.notices.try_iter().collect();
    assert!(!notices.is_empty(), "the host's own lines reached the client");
    assert!(notices.iter().all(|notice| *notice == resource_wire::updated()), "{notices:?}");
}
