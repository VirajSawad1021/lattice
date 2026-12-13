//! Asking a window's page for what it shows, and handing it the work only a
//! page can do (reveal a file, open a board). The request goes out as an event
//! and the page answers through the `mcp_host_reply` command, as a tab dropped
//! on a window is answered (`ipc/project_tabs.rs`).

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

const REQUEST_EVENT: &str = "mcp-host-request";

#[derive(Default)]
pub(crate) struct Pages {
    pending: Mutex<HashMap<String, Pending>>,
}

struct Pending {
    /// The only window whose answer counts: a page cannot answer for another.
    window: String,
    reply: oneshot::Sender<Result<Value, String>>,
}

impl Pages {
    fn pending(&self) -> MutexGuard<'_, HashMap<String, Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Send `kind` with `payload` to `window`'s page and wait up to `wait` for
    /// its answer.
    pub async fn ask(
        &self, app: &AppHandle, window: &str, kind: &str, payload: Value, wait: Duration,
    ) -> Result<Value, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let (reply, answer) = oneshot::channel();
        self.pending().insert(id.clone(), Pending { window: window.to_owned(), reply });
        let request = json!({ "id": id, "kind": kind, "payload": payload });
        if let Err(error) = app.emit_to(window, REQUEST_EVENT, request) {
            self.pending().remove(&id);
            return Err(error.to_string());
        }
        match tokio::time::timeout(wait, answer).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("That window's page went away before it answered.".to_string()),
            Err(_) => {
                self.pending().remove(&id);
                Err("That window did not answer in time.".to_string())
            }
        }
    }

    /// A page's answer to request `id`. False when no request of that window
    /// waits for it.
    pub fn answer(&self, window: &str, id: &str, result: Result<Value, String>) -> bool {
        let mut pending = self.pending();
        if !pending.get(id).is_some_and(|waiting| waiting.window == window) {
            return false;
        }
        if let Some(waiting) = pending.remove(id) {
            let _ = waiting.reply.send(result);
        }
        true
    }

    /// A page that reloads or closes can no longer answer: its requests end
    /// now instead of at their timeout.
    pub fn forget_window(&self, window: &str) {
        self.pending().retain(|_, waiting| waiting.window != window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(pages: &Pages, id: &str, window: &str) -> oneshot::Receiver<Result<Value, String>> {
        let (reply, answer) = oneshot::channel();
        pages.pending().insert(id.into(), Pending { window: window.into(), reply });
        answer
    }

    #[test]
    fn only_the_window_that_was_asked_can_answer() {
        let pages = Pages::default();
        let mut answer = waiting(&pages, "one", "main");
        assert!(!pages.answer("project-2", "one", Ok(json!(1))), "another window's answer counts");
        assert!(answer.try_recv().is_err());
        assert!(pages.answer("main", "one", Ok(json!({ "root": "/a" }))));
        assert_eq!(answer.try_recv().unwrap(), Ok(json!({ "root": "/a" })));
        assert!(!pages.answer("main", "one", Ok(json!(2))), "an answer is taken once");
    }

    #[test]
    fn a_window_that_reloads_stops_its_requests_waiting() {
        let pages = Pages::default();
        let mut gone = waiting(&pages, "one", "main");
        let mut kept = waiting(&pages, "two", "project-2");
        pages.forget_window("main");
        // Its sender is dropped, so the waiting `ask` ends at once.
        assert!(matches!(gone.try_recv(), Err(oneshot::error::TryRecvError::Closed)));
        assert!(matches!(kept.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
    }
}
