//! The handshake, the token and the client rules, on whichever transport this
//! system serves: a Unix socket, or a named pipe on Windows.

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::{
    protocol::{self, Step},
    tools::Catalog,
    world::World,
};

fn echo(client: ClientId, message: &Value) -> Option<Value> {
    Some(json!({
        "jsonrpc": "2.0",
        "id": message["id"].clone(),
        "result": { "echo": true, "client": client },
    }))
}

fn quiet() -> Observer {
    Arc::new(|_| {})
}

/// The host's own answer to a message, as the app gives it for a call that
/// needs no window: the protocol over an empty world. `calls` counts how many
/// messages reached it.
fn host_handler(calls: Arc<AtomicUsize>) -> Handler {
    Arc::new(move |_, message| {
        calls.fetch_add(1, Ordering::SeqCst);
        match protocol::handle(&Catalog::shared(), &World::default(), message) {
            Step::Reply(reply) => Some(reply),
            _ => None,
        }
    })
}

/// A client of the server, over the transport this system uses.
struct Client {
    write: Box<dyn Write + Send>,
    read: BufReader<Box<dyn Read + Send>>,
}

#[cfg(unix)]
fn connect(path: &Path) -> Client {
    let stream = std::os::unix::net::UnixStream::connect(path).unwrap();
    Client { read: BufReader::new(Box::new(stream.try_clone().unwrap())), write: Box::new(stream) }
}

/// A pipe has no waiting room: between one client being accepted and the next
/// instance existing, opening it can find it busy, which is the system's way
/// of saying try again.
#[cfg(windows)]
fn connect(path: &Path) -> Client {
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_PIPE_BUSY: i32 = 231;
    for _ in 0..200 {
        match std::fs::OpenOptions::new().read(true).write(true).open(path) {
            Ok(file) => {
                return Client {
                    read: BufReader::new(Box::new(file.try_clone().unwrap())),
                    write: Box::new(file),
                };
            }
            Err(error)
                if matches!(error.raw_os_error(), Some(ERROR_PIPE_BUSY | ERROR_FILE_NOT_FOUND)) =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("{path:?}: {error}"),
        }
    }
    panic!("{path:?} stayed busy");
}

impl Client {
    fn send_line(&mut self, line: &str) {
        // A refused client has been closed on already; writing to it fails.
        let _ = writeln!(self.write, "{line}");
        let _ = self.write.flush();
    }

    fn send(&mut self, value: &Value) {
        self.send_line(&value.to_string());
    }

    /// The next line, or `None` at the end of the stream.
    fn line(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.read.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end().to_string()),
        }
    }

    fn value(&mut self) -> Value {
        serde_json::from_str(&self.line().expect("the host answers")).unwrap()
    }

    fn hello(&mut self, token: &str) -> Value {
        self.send(&json!({ "lattice": "hello", "token": token }));
        self.value()
    }

    fn ping(&mut self, id: u64) -> Value {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }));
        self.value()
    }
}

/// A running server, and what a test needs to reach and end it.
struct Running {
    path: std::path::PathBuf,
    token: String,
    stopper: Stopper,
    served: Option<thread::JoinHandle<()>>,
    _dir: TempDir,
}

impl Running {
    fn start(handler: Handler, observer: Observer) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let server = SocketServer::bind(dir.path(), &token).unwrap();
        let path = server.socket_path().to_path_buf();
        let stopper = server.stopper();
        let served = thread::spawn(move || server.serve(handler, observer));
        Self { path, token, stopper, served: Some(served), _dir: dir }
    }

    fn client(&self) -> Client {
        connect(&self.path)
    }

    /// Stop the server and wait for it to return, which it does even with a
    /// client still connected.
    fn stop(mut self) {
        self.stopper.stop();
        within(Duration::from_secs(10), self.served.take().unwrap());
    }
}

/// Wait for a thread, failing the test rather than hanging it.
fn within(limit: Duration, handle: thread::JoinHandle<()>) {
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(handle.join().is_ok());
    });
    assert_eq!(finished.recv_timeout(limit), Ok(true), "the thread did not finish in {limit:?}");
}

#[test]
fn the_right_token_opens_the_session_and_a_message_is_answered() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut client = host.client();
    assert_eq!(client.hello(&host.token)["lattice"], "ready");
    let answer = client.ping(1);
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["echo"], true);
    host.stop();
}

// LATT-663: the host can send a served client a line of its own, between
// answers, and none to one that is not served (a Windows pipe sends none).
#[cfg(unix)]
#[test]
fn the_host_can_send_a_served_client_a_line_between_its_answers() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut client = host.client();
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/resources/updated" });
    assert!(!host.stopper.push(1, &note), "a client that has not joined is not written to");
    assert_eq!(client.hello(&host.token)["lattice"], "ready");
    assert_eq!(client.ping(1)["id"], 1);
    assert!(host.stopper.push(1, &note));
    assert!(!host.stopper.push(2, &note), "no such client");
    assert_eq!(client.value(), note);
    assert_eq!(client.ping(2)["id"], 2, "the answer after it is the next request's own");
    host.stop();
}

#[test]
fn a_wrong_token_and_no_token_are_both_refused() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut wrong = host.client();
    let answer = wrong.hello("not-the-token");
    assert_eq!(answer["lattice"], "error");
    assert!(answer["message"].as_str().unwrap().contains("token"), "{answer}");

    // A client that starts with an MCP message instead of the token.
    let mut bare = host.client();
    bare.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }));
    let answer = bare.value();
    assert_eq!(answer["lattice"], "error");
    assert!(answer["message"].as_str().unwrap().contains("session token"), "{answer}");
    host.stop();
}

// The writer's terminal and an agent in another window are both served,
// each under an id of its own, and one can be cut off without the other
// noticing.
#[test]
fn several_clients_are_served_and_one_can_be_disconnected() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let host = Running::start(
        Arc::new(echo),
        Arc::new(move |presence| seen.lock().unwrap().push(presence)),
    );
    let mut first = host.client();
    let mut second = host.client();
    for client in [&mut first, &mut second] {
        assert_eq!(client.hello(&host.token)["lattice"], "ready");
    }
    let (a, b) = (first.ping(1), second.ping(1));
    assert_ne!(a["result"]["client"], b["result"]["client"]);
    let first_id = a["result"]["client"].as_u64().unwrap();
    host.stopper.disconnect(first_id);
    // The cut client reads the end of its stream; the other still answers.
    assert_eq!(first.line(), None);
    assert_eq!(second.ping(2)["result"]["echo"], true);
    let left = (0..40).any(|_| {
        thread::sleep(Duration::from_millis(25));
        events.lock().unwrap().contains(&Presence::Left(first_id))
    });
    assert!(left, "the disconnect was not announced: {:?}", events.lock().unwrap());
    assert!(events.lock().unwrap().contains(&Presence::Joined(first_id)));
    host.stop();
}

// A program that opens connections without end is refused past the limit
// rather than given a thread each.
#[test]
fn clients_past_the_limit_are_refused() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut held = Vec::new();
    for _ in 0..MAX_CLIENTS {
        let mut client = host.client();
        assert_eq!(client.hello(&host.token)["lattice"], "ready");
        held.push(client);
    }
    let mut extra = host.client();
    let refused = extra.value();
    assert_eq!(refused["lattice"], "error");
    assert!(refused["message"].as_str().unwrap().contains("too many"), "{refused}");
    host.stop();
}

/// How long a cut may take. The waits it must beat are the handshake's 10 s
/// timeout and the runtime's own shutdown, which also end a read, so a test
/// of the cut asserts it came well before them.
const CUT_WITHIN: Duration = Duration::from_secs(3);

/// An observer that sends each presence event to the returned channel.
fn watched() -> (Observer, mpsc::Receiver<Presence>) {
    let (events, heard) = mpsc::channel();
    let events = Mutex::new(events);
    (
        Arc::new(move |presence| {
            let _ = events.lock().unwrap().send(presence);
        }),
        heard,
    )
}

// A client that connects and says nothing is waiting in the handshake. The
// title bar's Disconnect and the host's stop must end that wait at once; on
// a pipe served with a synchronous handle neither could, because the read
// holds the handle.
#[test]
fn a_client_that_has_said_nothing_is_cut_by_a_disconnect() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut silent = host.client();
    let done = std::sync::atomic::AtomicBool::new(false);
    let started = std::time::Instant::now();
    // The silent client has no presence event, so the disconnect is repeated
    // until the server has registered it. Connections are numbered from 1.
    let line = thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                host.stopper.disconnect(1);
                thread::sleep(Duration::from_millis(20));
            }
        });
        let line = silent.line();
        done.store(true, Ordering::SeqCst);
        line
    });
    assert_eq!(line, None, "a disconnect ends the handshake wait");
    assert!(started.elapsed() < CUT_WITHIN, "it took {:?}", started.elapsed());
    host.stop();
}

#[test]
fn a_client_that_has_said_nothing_is_cut_by_a_stop() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut silent = host.client();
    let started = std::time::Instant::now();
    host.stopper.stop();
    assert_eq!(silent.line(), None, "a stop ends the handshake wait");
    assert!(started.elapsed() < CUT_WITHIN, "it took {:?}", started.elapsed());
    within(Duration::from_secs(10), host.served.unwrap());
}

// The same for a joined client that is waiting for its next message, which
// the app's list must also hear has left.
#[test]
fn a_joined_client_waiting_for_its_next_message_is_cut_by_a_stop() {
    let (observer, events) = watched();
    let host = Running::start(Arc::new(echo), observer);
    let mut client = host.client();
    assert_eq!(client.hello(&host.token)["lattice"], "ready");
    assert_eq!(client.ping(1)["result"]["echo"], true);
    let joined = events.recv_timeout(CUT_WITHIN).unwrap();
    assert!(matches!(joined, Presence::Joined(_)), "{joined:?}");
    let started = std::time::Instant::now();
    host.stopper.stop();
    assert_eq!(client.line(), None);
    assert!(started.elapsed() < CUT_WITHIN, "it took {:?}", started.elapsed());
    assert_eq!(events.recv_timeout(CUT_WITHIN), Ok(Presence::Left(1)));
    within(Duration::from_secs(10), host.served.unwrap());
}

#[test]
fn a_line_that_is_not_json_gets_a_parse_error_and_the_session_goes_on() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut client = host.client();
    assert_eq!(client.hello(&host.token)["lattice"], "ready");
    client.send_line("this is not json");
    let error = client.value();
    assert_eq!(error["id"], Value::Null);
    assert_eq!(error["error"]["code"], -32700);
    assert_eq!(client.ping(3)["id"], 3);
    host.stop();
}

#[cfg(unix)]
mod unix {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    use super::*;
    use crate::server::unix::{MAX_SOCKET_PATH, short_dir};

    #[test]
    fn the_folder_and_its_socket_are_the_owners_alone() {
        let dir = tempfile::tempdir().unwrap();
        let server = SocketServer::bind(dir.path(), &new_token()).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&session_dir(dir.path())), 0o700);
        assert_eq!(mode(server.socket_path()), 0o600);
    }

    // A support folder deep enough that the socket's path would not fit a
    // Unix socket's `sun_path` still serves, from a shorter folder.
    #[test]
    fn a_folder_too_deep_for_a_socket_falls_back_to_a_shorter_one() {
        let deep = std::env::temp_dir().join("x".repeat(60)).join("y".repeat(60));
        let server = SocketServer::bind(&deep, &new_token()).unwrap();
        let expected = short_dir(
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::temp_dir(),
            "0123456789abcdef.sock",
        );
        assert_eq!(server.socket_path().parent(), Some(expected.as_path()));
        assert!(server.socket_path().as_os_str().len() <= MAX_SOCKET_PATH);
        let mode = fs::metadata(server.socket_path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // On Linux the account's own runtime folder comes before the shared
    // temporary one; elsewhere there is no such folder to prefer.
    #[test]
    fn the_runtime_folder_is_preferred_on_linux_only_when_it_is_usable() {
        let temporary = std::path::PathBuf::from("/tmp");
        let runtime = Some(std::ffi::OsString::from("/run/user/1000"));
        let name = "0123456789abcdef.sock";
        let expected =
            if cfg!(target_os = "linux") { Path::new("/run/user/1000") } else { Path::new("/tmp") };
        assert_eq!(short_dir(runtime.clone(), temporary.clone(), name), expected);
        // A relative path is not a folder to trust, and a long one defeats
        // the purpose.
        let relative = Some(std::ffi::OsString::from("run"));
        assert_eq!(short_dir(relative, temporary.clone(), name), Path::new("/tmp"));
        let long = Some(std::ffi::OsString::from(format!("/{}", "r".repeat(120))));
        assert_eq!(short_dir(long, temporary, name), Path::new("/tmp"));
    }

    #[test]
    fn a_socket_left_by_a_dead_run_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let first = SocketServer::bind(dir.path(), &token).unwrap();
        let path = first.socket_path().to_path_buf();
        drop(first);
        assert!(path.exists(), "dropping the listener leaves the file");
        let second = SocketServer::bind(dir.path(), &token).expect("a stale socket is replaced");
        assert_eq!(second.socket_path(), path);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::server::windows::{access, pipe_name};

    #[test]
    fn the_pipe_is_named_for_the_session_token() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let server = SocketServer::bind(dir.path(), &token).unwrap();
        assert_eq!(server.socket_path(), Path::new(&format!(r"\\.\pipe\lattice-mcp-{token}")));
        assert_eq!(pipe_name(&token), server.socket_path().to_str().unwrap());
    }

    // Rule: only the account that started Lattice can open its pipe. The
    // descriptor is read back from the pipe the system holds, not from what
    // the code meant to set.
    #[test]
    fn the_pipe_allows_the_current_account_alone() {
        let dir = tempfile::tempdir().unwrap();
        let server = SocketServer::bind(dir.path(), &new_token()).unwrap();
        let (allowed, others) = access::dacl_of(server.listener_handle()).unwrap();
        assert_eq!(
            allowed,
            [access::current_sid_string().unwrap()],
            "one allow entry, for this account"
        );
        assert_eq!(others, 0, "no other kind of entry");
    }

    // A stop sent before `serve` begins must still end it.
    #[test]
    fn a_stop_before_serve_ends_it() {
        let dir = tempfile::tempdir().unwrap();
        let server = SocketServer::bind(dir.path(), &new_token()).unwrap();
        server.stopper().stop();
        let served = thread::spawn(move || server.serve(Arc::new(echo), quiet()));
        within(Duration::from_secs(10), served);
    }

    // A program that already holds the name must make the host fail to start,
    // not be handed the host's clients.
    #[test]
    fn a_second_pipe_of_the_same_name_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let token = new_token();
        let _first = SocketServer::bind(dir.path(), &token).unwrap();
        assert!(SocketServer::bind(dir.path(), &token).is_err());
    }
}

/// A small deterministic generator, so a failing case can be replayed from
/// its seed.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// A message a client could send: the requests and notifications of MCP, a
/// call of a tool, and what is not a message at all.
fn message(random: &mut Random, id: u64) -> String {
    match random.below(8) {
        0 => json!({ "jsonrpc": "2.0", "id": id, "method": "initialize", "params": {} }),
        1 => json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" }),
        2 => json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": "list_open", "arguments": {} } }),
        3 => json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": "read_file", "arguments": { "path": "main.tex" } } }),
        4 => json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        5 => json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }),
        6 => json!({ "id": id }),
        _ => json!(["not", "a", "message"]),
    }
    .to_string()
}

/// A first line that is not this session's hello. Several of them come near
/// it on purpose: the token a character off, the wrong word, a token that is
/// not text.
fn not_the_hello(random: &mut Random, token: &str, id: u64) -> String {
    let mut flipped = token.to_string();
    flipped.pop();
    flipped.push(if token.ends_with('0') { '1' } else { '0' });
    match random.below(12) {
        0 => json!({ "lattice": "hello", "token": flipped }).to_string(),
        1 => json!({ "lattice": "hello", "token": format!("{token}0") }).to_string(),
        2 => json!({ "lattice": "hello", "token": token.to_uppercase() }).to_string(),
        3 => json!({ "lattice": "hello", "token": &token[1..] }).to_string(),
        4 => json!({ "lattice": "hello" }).to_string(),
        5 => json!({ "lattice": "hello", "token": 7 }).to_string(),
        6 => json!({ "lattice": "hello", "token": null }).to_string(),
        7 => json!({ "lattice": "ready", "token": token }).to_string(),
        8 => json!({ "token": token }).to_string(),
        9 => "{\"lattice\":\"hello\",\"token\":".to_string(),
        10 => String::from_utf8_lossy(&[0xde, 0xad, 0x00, 0x7b, 0xff]).into_owned(),
        _ => message(random, id),
    }
}

// Rule: a connection that has not first sent this session's token gets no
// tool's answer. Run against the real server and the real protocol, over
// connections whose first line and following messages are generated from a
// fixed seed. Every line such a connection reads is the host's refusal, and
// no message reaches the handler.
#[test]
fn a_connection_without_the_session_token_gets_no_answer_from_any_tool() {
    let calls = Arc::new(AtomicUsize::new(0));
    let host = Running::start(host_handler(calls.clone()), quiet());
    let mut random = Random(0x1a77_1ce5_ee0d_5eed);
    let mut refused_lines = 0;
    for case in 0..150u64 {
        let before = calls.load(Ordering::SeqCst);
        let mut client = host.client();
        let first = not_the_hello(&mut random, &host.token, case);
        client.send_line(&first);
        for follow in 0..random.below(5) as u64 {
            let next = message(&mut random, 100 + follow);
            client.send_line(&next);
        }
        while let Some(line) = client.line() {
            let value: Value = serde_json::from_str(&line)
                .unwrap_or_else(|_| panic!("case {case}: {first:?} drew {line:?}"));
            assert_eq!(value["lattice"], "error", "case {case}: first line {first:?} drew {line}");
            assert!(value.get("jsonrpc").is_none(), "case {case}: {line}");
            refused_lines += 1;
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            before,
            "case {case}: {first:?} reached the handler"
        );
    }
    assert!(refused_lines > 100, "{refused_lines} refusals read");

    // The control: the same connections with the token are served, so the
    // check above is not passing for want of anything being answered.
    let mut client = host.client();
    assert_eq!(client.hello(&host.token)["lattice"], "ready");
    client.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
    let listed = client.value();
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 19);
    host.stop();
}
