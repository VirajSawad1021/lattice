//! The Browser panel's test site (`super`), served on `127.0.0.1` from a
//! port of its own for as long as the checks hold it.

use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::Result;

/// The cookie the test site's sign-in sets, for a week, so it outlives a
/// quit: WebKit keeps no session cookie past its process.
const COOKIE: &str = "lattice_e2e_session=signed-in";

/// The test site: a sign-in that sets [`COOKIE`], an account page that says
/// whether the request carried it, plain pages and a download. It keeps
/// each request's path and whether it carried the cookie, and stops when
/// dropped.
pub(super) struct Site {
    port: u16,
    requests: Arc<Mutex<Vec<(String, bool)>>>,
    stop: Arc<AtomicBool>,
    accepting: Option<std::thread::JoinHandle<()>>,
}

impl Site {
    pub(super) fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let requests: Arc<Mutex<Vec<(String, bool)>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let accepting = std::thread::spawn({
            let (requests, stop) = (requests.clone(), stop.clone());
            move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    // A connection of its own each: WebKit opens some ahead
                    // of a request and may send nothing on them.
                    if let Ok(stream) = stream {
                        let requests = requests.clone();
                        std::thread::spawn(move || serve(stream, &requests));
                    }
                }
            }
        });
        Ok(Self {
            port,
            requests,
            stop,
            accepting: Some(accepting),
        })
    }

    pub(super) fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// How many requests asked for `path`.
    pub(super) fn count(&self, path: &str) -> usize {
        self.requests
            .lock()
            .map(|requests| requests.iter().filter(|(asked, _)| asked == path).count())
            .unwrap_or(0)
    }

    /// Whether the last request for `path` carried the sign-in cookie.
    pub(super) fn signed_in(&self, path: &str) -> Option<bool> {
        let requests = self.requests.lock().ok()?;
        requests
            .iter()
            .rev()
            .find(|(asked, _)| asked == path)
            .map(|(_, signed_in)| *signed_in)
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The listener waits in `accept`: a connection wakes it to see the flag.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

fn serve(mut stream: TcpStream, requests: &Mutex<Vec<(String, bool)>>) {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let mut head = Vec::new();
    let mut buffer = [0u8; 4096];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") && head.len() < 65_536 {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => head.extend_from_slice(&buffer[..read]),
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let path = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let signed_in = lines.any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("cookie") && value.contains(COOKIE)
        })
    });
    if let Ok(mut requests) = requests.lock() {
        requests.push((path.clone(), signed_in));
    }
    let (status, headers, body) = answer(&path, signed_in);
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
}

/// The status, headers and body the test site answers `path` with.
fn answer(path: &str, signed_in: bool) -> (&'static str, String, Vec<u8>) {
    // No page is cached, so a reload asks the site again.
    let html = "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\n";
    let page = |title: &str, state: &str| {
        format!(
            "<!doctype html><meta charset=\"utf-8\"><title>{title}</title>\
             <body style=\"font: 15px -apple-system, sans-serif; margin: 32px; color: #222; background: #fafafa\">\
             <p style=\"color: #777\">Lattice e2e test site</p><h1 id=\"state\">{state}</h1>"
        )
        .into_bytes()
    };
    match path {
        "/sign-in" => (
            "200 OK",
            format!("{html}Set-Cookie: {COOKIE}; Path=/; Max-Age=604800; SameSite=Lax\r\n"),
            page("Signed in", "Signed in to the test site"),
        ),
        "/account" => (
            "200 OK",
            html.into(),
            page(
                "Account",
                if signed_in { "signed in" } else { "signed out" },
            ),
        ),
        "/second" => ("200 OK", html.into(), page("Second page", "A second page")),
        "/paper" => ("200 OK", html.into(), page("Paper", "A paper's page")),
        "/popped" => (
            "200 OK",
            html.into(),
            page("Popped", "A popup's page, in the panel"),
        ),
        "/download" => (
            "200 OK",
            "Content-Type: application/octet-stream\r\n\
             Content-Disposition: attachment; filename=\"lattice-e2e.bin\"\r\n"
                .into(),
            b"lattice e2e download".to_vec(),
        ),
        _ => ("404 Not Found", html.into(), page("Not found", "Not found")),
    }
}
