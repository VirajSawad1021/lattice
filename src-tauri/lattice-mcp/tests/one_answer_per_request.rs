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

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use lattice_mcp::{
    protocol::{self, Step},
    resource_wire,
    resources::{self, Subscriptions},
    server::{self, SocketServer},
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

#[test]
fn a_request_gets_one_answer_under_its_id_and_a_notification_none() {
    let dir = tempfile::tempdir().unwrap();
    let token = server::new_token();
    let host = SocketServer::bind(dir.path(), &token).unwrap();
    let socket = host.socket_path().to_path_buf();
    let stopper = host.stopper();
    let stopper_for_pushes = Arc::new(host.stopper());
    let subscriptions = Arc::new(Subscriptions::new());
    let serving = thread::spawn(move || {
        host.serve(
            Arc::new(move |client, message| {
                match protocol::handle(&Catalog::shared(), &World::default(), message) {
                    Step::Reply(reply) => Some(reply),
                    Step::Resource { id, call } => Some(resources::answer(
                        id,
                        call,
                        &World::default(),
                        client,
                        "t",
                        &subscriptions,
                    )),
                    _ => None,
                }
            }),
            Arc::new(|_| {}),
        )
    });
    // The bridge finds the host through the session file, as an agent's does.
    let session_file = dir.path().join("session.json");
    let session = SessionFile { socket, token, pid: std::process::id() };
    session::write(dir.path(), &session).unwrap();
    std::fs::rename(session::path_in(dir.path()), &session_file).unwrap();

    let mut bridge = Command::new(env!("CARGO_BIN_EXE_lattice-mcp-bridge"))
        .env(session::ENV_SESSION, &session_file)
        .env_remove("LATTICE_AGENT_PANEL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let mut stdin = bridge.stdin.take().unwrap();
    let mut stdout = BufReader::new(bridge.stdout.take().unwrap());
    // Both ends run on threads of their own: the bridge answers each line
    // before it reads the next, so a full stdout pipe would stop it taking
    // more, and a bridge that stopped answering must fail the test, not hang
    // it. A line with a `method` is the host's own, not an answer.
    let (lines, heard) = mpsc::channel();
    let (notices, noticed) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        while stdout.read_line(&mut line).unwrap_or(0) > 0 {
            let message: Value = serde_json::from_str(line.trim_end()).unwrap();
            if message.get("method").is_some() {
                let _ = notices.send(message);
            } else {
                let _ = lines.send(message["id"].clone());
            }
            line.clear();
        }
    });
    // The host sends the first client (the bridge) a notification every few
    // milliseconds all through the run, so they fall between its answers.
    let pushing = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let pusher = {
        let (pushing, stopper) = (pushing.clone(), stopper_for_pushes.clone());
        thread::spawn(move || {
            while pushing.load(std::sync::atomic::Ordering::SeqCst) {
                stopper.push(1, &resource_wire::updated());
                thread::sleep(Duration::from_millis(2));
            }
        })
    };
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
    pushing.store(false, std::sync::atomic::Ordering::SeqCst);
    pusher.join().unwrap();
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
    stopper.stop();
    serving.join().unwrap();

    assert!(sent > 1_900, "{sent} messages sent");
    assert_eq!(answered, expected, "the answers are the requests' ids, once each and in order");
}
