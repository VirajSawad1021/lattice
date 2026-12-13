//! The local socket the app listens on while the MCP host is enabled: the one
//! place a coding agent's bridge (`src/bin/lattice-mcp-bridge.rs`) reaches
//! Lattice, and the only door into the tool registry from outside the app.
//!
//! The door is small on purpose, and two transports guard it the same way.
//! On macOS and Linux it is a Unix socket in the app's own support folder, in
//! a directory only its owner may read (0700) and at 0600 ([`unix`]). On
//! Windows it is a named pipe whose security descriptor allows the current
//! account alone, which refuses remote clients and which no other process can
//! have created first ([`windows`]). Either name carries a per-session token
//! the app prints in Settings › Agent › MCP, and a client must present that
//! token in a first line before a single MCP message is read.
//!
//! Several clients may be connected at once (a terminal's `claude` and an
//! agent in another window), each under a [`ClientId`] the handler is told
//! with every message, so the app can name them and cut one off
//! ([`Stopper::disconnect`]); a stray connection that never presents the
//! token is dropped after [`HANDSHAKE_TIMEOUT`], and [`MAX_CLIENTS`] bounds
//! the rest.
//!
//! Nothing here knows what a tool is: [`SocketServer::serve`] takes a handler
//! that answers one message with one message (or none, for a notification),
//! so the handshake, the token and the client rules are tested without a
//! window.

use std::{path::Path, path::PathBuf, sync::Arc, time::Duration};

use serde_json::{Value, json};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{SocketServer, Stopper};
#[cfg(windows)]
pub use windows::{SocketServer, Stopper};

#[cfg(test)]
mod tests;

/// How long an accepted connection has to present the token. A client that
/// connects and then says nothing (a `claude` suspended mid-line, a stray
/// `nc`) would otherwise hold a slot until the app is restarted. A live
/// session may sit idle between prompts for hours, so the message loop after
/// the handshake has no timeout of its own.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// How many clients may be connected at once. Every one is a thread (or a
/// task) and an entry in the title bar, so a runaway program cannot be left
/// to open them without end.
pub const MAX_CLIENTS: usize = 16;

/// One connection of this session, named by the order it arrived in.
pub type ClientId = u64;

/// Answers one message from a client; `None` when it takes no answer.
pub type Handler = Arc<dyn Fn(ClientId, &Value) -> Option<Value> + Send + Sync>;

/// What happened to a connection, for the app's list of clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// The client presented the token and is being served.
    Joined(ClientId),
    /// The client's connection ended, by its own hand, a disconnect or a
    /// stop.
    Left(ClientId),
}

/// Told of every [`Presence`] change, on the connection's own thread.
pub type Observer = Arc<dyn Fn(Presence) + Send + Sync>;

/// The folder a session's socket lives in, inside the app's support folder.
pub fn session_dir(data: &Path) -> PathBuf {
    data.join("mcp")
}

/// A fresh per-session token: 64 random bits, hex, as a socket's name. Short
/// enough that the app's own support folder, which can be long, still holds
/// the socket.
pub fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_string()
}

/// The token a first line presents, from `{"lattice":"hello","token":"…"}`.
fn token_of(line: &str) -> Option<String> {
    let hello: Value = serde_json::from_str(line).ok()?;
    if hello.get("lattice")?.as_str()? != "hello" {
        return None;
    }
    Some(hello.get("token")?.as_str()?.to_string())
}

/// What the handshake decides about a first line.
#[derive(Debug, PartialEq, Eq)]
enum Hello {
    Welcome,
    /// The line to answer with, before the connection ends.
    Refuse(&'static str),
}

fn judge_hello(line: &str, token: &str) -> Hello {
    match token_of(line) {
        Some(presented) if presented == token => Hello::Welcome,
        Some(_) => Hello::Refuse("Lattice's MCP host refused that token."),
        None => Hello::Refuse("Lattice's MCP host needs the session token first."),
    }
}

const TOO_MANY: &str = "Lattice's MCP host has too many clients.";

fn refusal(reason: &str) -> Value {
    json!({ "lattice": "error", "message": reason })
}

fn ready() -> Value {
    json!({ "lattice": "ready" })
}

fn parse_error() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": Value::Null,
        "error": { "code": -32700, "message": "Lattice could not parse that message." },
    })
}

/// One line of JSON, newline-terminated, as every message travels.
fn line_of(value: &Value) -> String {
    let mut line = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    line.push('\n');
    line
}
