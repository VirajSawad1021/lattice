//! Language server processes for the classic app's code help.
//!
//! The web view runs the LSP client (CodeMirror's `@codemirror/lsp-client`),
//! so this side is only a pipe: it starts the server, wraps each message the
//! client sends in the `Content-Length` frame stdio servers read, and unwraps
//! each frame the server writes into one JSON message for the client. It
//! never reads a message's contents.

use crate::commands::{
    in_new_process_group, signal_process_group, track_process_group, ProcessGroup, ServerLaunch,
};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

/// The largest message either side may send. A server answers a request with
/// at most a few megabytes (a whole file's semantic tokens); a bigger claim in
/// a header is a broken stream, not a message to allocate for.
const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

/// `message` wrapped in the frame a stdio language server reads.
pub fn frame(message: &str) -> Vec<u8> {
    let mut framed = format!("Content-Length: {}\r\n\r\n", message.len()).into_bytes();
    framed.extend_from_slice(message.as_bytes());
    framed
}

/// The next message on `reader`, or `None` at the end of the stream.
pub fn read_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<String>> {
    let mut length: Option<usize> = None;
    let mut in_header = false;
    let mut header = String::new();
    loop {
        header.clear();
        if reader.read_line(&mut header)? == 0 {
            return Ok(None);
        }
        let line = header.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            // Blank lines before a header (a server's stray newline) are not
            // the end of one.
            if in_header {
                break;
            }
            continue;
        }
        in_header = true;
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse().map_err(invalid)?);
            }
        }
    }
    let length = length.ok_or_else(|| invalid("a frame without Content-Length"))?;
    if length > MAX_MESSAGE_BYTES {
        return Err(invalid("a frame larger than the limit"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    String::from_utf8(body).map(Some).map_err(invalid)
}

fn invalid(reason: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, reason)
}

struct Session {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    /// Keeps the Windows job that owns `uvx`'s child (the server itself).
    _group: ProcessGroup,
}

/// The servers one project has running, by the id the web view gave each.
#[derive(Default)]
pub struct LspSessions {
    live: HashMap<String, Session>,
}

impl LspSessions {
    /// Start `launch` in `cwd` as session `id`. `on_message` hears each message
    /// the server writes; `on_exit` hears why its output ended.
    pub fn start(
        &mut self, id: &str, launch: &ServerLaunch, cwd: &Path,
        on_message: impl Fn(String) + Send + 'static,
        on_exit: impl FnOnce(Option<String>) + Send + 'static,
    ) -> Result<(), String> {
        self.stop(id);
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .envs(launch.env.iter().map(|(name, value)| (name, value)))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        in_new_process_group(&mut command);
        let mut child = command
            .spawn()
            .map_err(|error| format!("Could not start the language server: {error}"))?;
        let group = track_process_group(&mut child)
            .map_err(|error| format!("Could not start the language server: {error}"))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Could not start the language server: no pipes.".to_string());
        };
        // The server's log goes unread otherwise, and a full pipe stops it.
        let id_for_log = id.to_string();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                log::debug!("language server {id_for_log}: {line}");
            }
        });
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let reason = loop {
                match read_message(&mut reader) {
                    Ok(Some(message)) => on_message(message),
                    Ok(None) => break None,
                    Err(error) => break Some(error.to_string()),
                }
            };
            on_exit(reason);
        });
        self.live.insert(
            id.to_string(),
            Session { child, stdin: Arc::new(Mutex::new(stdin)), _group: group },
        );
        Ok(())
    }

    /// The writer for `id`, to send on after the sessions' lock is released:
    /// a server that has stopped reading would otherwise hold every other
    /// session behind one write.
    pub fn writer(&self, id: &str) -> Option<SessionWriter> {
        self.live.get(id).map(|session| SessionWriter(Arc::clone(&session.stdin)))
    }

    /// Stop `id` and everything it started.
    pub fn stop(&mut self, id: &str) {
        if let Some(mut session) = self.live.remove(id) {
            signal_process_group(session.child.id(), crate::commands::KILL_SIGNAL);
            let _ = session.child.kill();
            let _ = session.child.wait();
        }
    }

    /// Stop every server: the project closed, or the window moved to another.
    pub fn reset(&mut self) {
        let ids: Vec<String> = self.live.keys().cloned().collect();
        for id in ids {
            self.stop(&id);
        }
    }
}

impl Drop for LspSessions {
    fn drop(&mut self) {
        self.reset();
    }
}

/// Sends messages to one server.
pub struct SessionWriter(Arc<Mutex<ChildStdin>>);

impl SessionWriter {
    pub fn send(&self, message: &str) -> Result<(), String> {
        let mut stdin =
            self.0.lock().map_err(|_| "The language server is unavailable.".to_string())?;
        stdin
            .write_all(&frame(message))
            .and_then(|()| stdin.flush())
            .map_err(|error| format!("The language server stopped: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_message_is_framed_by_its_byte_length_not_its_character_count() {
        // The message is 30 characters but 31 bytes, "é" being two: a server
        // reading by characters would stop one byte short.
        let message = r#"{"jsonrpc":"2.0","method":"é"}"#;
        let framed = String::from_utf8(frame(message)).unwrap();
        assert_eq!(framed, format!("Content-Length: 31\r\n\r\n{message}"));
    }

    #[test]
    fn frames_read_back_one_message_at_a_time_across_header_spellings() {
        let first = r#"{"id":1}"#;
        let second = r#"{"id":2,"result":"é"}"#;
        let stream = format!(
            "Content-Length: {}\r\n\r\n{first}content-type: application/vscode-jsonrpc; charset=utf-8\r\nCONTENT-LENGTH: {}\r\n\r\n{second}",
            first.len(),
            second.len()
        );
        let mut reader = Cursor::new(stream.into_bytes());
        assert_eq!(read_message(&mut reader).unwrap().as_deref(), Some(first));
        assert_eq!(read_message(&mut reader).unwrap().as_deref(), Some(second));
        assert_eq!(read_message(&mut reader).unwrap(), None);
    }

    #[test]
    fn a_frame_without_a_length_or_past_the_limit_is_an_error_not_an_allocation() {
        let mut no_length = Cursor::new(b"Content-Type: x\r\n\r\n{}".to_vec());
        assert!(read_message(&mut no_length).is_err());
        let mut huge =
            Cursor::new(format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE_BYTES + 1).into_bytes());
        assert!(read_message(&mut huge).is_err());
    }

    #[test]
    fn a_frame_cut_short_is_an_error() {
        let mut cut = Cursor::new(b"Content-Length: 10\r\n\r\n{}".to_vec());
        assert!(read_message(&mut cut).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_started_server_echoes_a_message_back_through_both_frames() {
        use std::sync::mpsc;
        use std::time::Duration;
        // `cat` writes its input back unchanged, frame included.
        let launch = ServerLaunch { program: "cat".into(), args: vec![], env: vec![] };
        let (heard, hearing) = mpsc::channel();
        let (left, leaving) = mpsc::channel();
        let mut sessions = LspSessions::default();
        sessions
            .start(
                "echo",
                &launch,
                &std::env::temp_dir(),
                move |message| {
                    let _ = heard.send(message);
                },
                move |reason| {
                    let _ = left.send(reason);
                },
            )
            .unwrap();
        sessions.writer("echo").unwrap().send(r#"{"id":7}"#).unwrap();
        assert_eq!(hearing.recv_timeout(Duration::from_secs(5)).unwrap(), r#"{"id":7}"#);
        sessions.stop("echo");
        assert_eq!(leaving.recv_timeout(Duration::from_secs(5)).unwrap(), None);
        assert!(sessions.writer("echo").is_none());
    }
}
