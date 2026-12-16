//! The requests resource in the app: what `resources/read` returns for the
//! calling program, and which connections asked to be told when it changes.
//!
//! A request is a note the writer sent to a program (`revision.state ==
//! "requested"`, `revision.agent` the program's name) that `wait_for_activity`
//! has not handed over yet (`revision.received` is empty). Reading the
//! resource does not mark anything received: only `wait_for_activity` does,
//! so a program that is notified and then calls it still gets the request.

use std::{collections::BTreeSet, path::PathBuf, sync::Mutex};

use lattice_core::project::{EditorComment, read_annotations};
use serde_json::{Value, json};

use super::{
    discussion, notes, protocol, resource_wire,
    server::{ClientId, Stopper},
    world::World,
};

/// What a `resources/read`, `subscribe` or `unsubscribe` asks of the host,
/// which knows who is asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceCall {
    Read,
    Subscribe,
    Unsubscribe,
}

/// The connections that subscribed to the requests resource.
#[derive(Debug, Default)]
pub struct Subscriptions {
    clients: Mutex<BTreeSet<ClientId>>,
}

impl Subscriptions {
    pub const fn new() -> Self {
        Self { clients: Mutex::new(BTreeSet::new()) }
    }

    pub fn subscribe(&self, client: ClientId) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.insert(client);
        }
    }

    pub fn unsubscribe(&self, client: ClientId) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.remove(&client);
        }
    }

    /// Forget every subscription: a new session numbers its connections
    /// from the start again.
    pub fn clear(&self) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.clear();
        }
    }

    pub fn contains(&self, client: ClientId) -> bool {
        self.clients.lock().is_ok_and(|clients| clients.contains(&client))
    }
}

/// The requests waiting for `program` among `comments` of the project named
/// `project` at `root`, oldest note first.
pub fn waiting(
    comments: &[EditorComment], program: &str, project: &str, root: &std::path::Path,
) -> Vec<Value> {
    comments
        .iter()
        .filter(|comment| notes::is_note(comment) && !comment.resolved)
        .filter(|comment| {
            comment.revision.as_ref().is_some_and(|revision| {
                revision.state == "requested"
                    && revision.agent.as_deref() == Some(program)
                    && revision.received.is_none()
            })
        })
        .map(|comment| {
            let mut request = discussion::request_event(comment);
            request["project"] = json!(project);
            request["root"] = json!(root.display().to_string());
            request["sentAt"] =
                json!(comment.revision.as_ref().and_then(|revision| revision.at.clone()));
            request
        })
        .collect()
}

/// Every request waiting for `program` in the projects of every window, read
/// from each project's annotation file (a project open in two windows is read
/// once). A program that has not named itself has none.
pub fn read(world: &World, program: &str) -> Vec<Value> {
    if program.is_empty() {
        return Vec::new();
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for project in world.windows.iter().flat_map(|window| window.projects.iter()) {
        if seen.contains(&project.root) {
            continue;
        }
        seen.push(project.root.clone());
        if let Ok(file) = read_annotations(&project.root) {
            out.extend(waiting(&file.annotations, program, &project.name, &project.root));
        }
    }
    out
}

/// Tell the subscribed connections among `clients` (each with the name it
/// gave in `initialize`) that are called `program` that a note was sent to
/// it. How many were written to.
pub fn notify<'a>(
    subscriptions: &Subscriptions, stopper: &Stopper,
    clients: impl IntoIterator<Item = (ClientId, &'a str)>, program: &str,
) -> usize {
    clients
        .into_iter()
        .filter(|(id, name)| !program.is_empty() && *name == program && subscriptions.contains(*id))
        .filter(|(id, _)| stopper.push(*id, &resource_wire::updated()))
        .count()
}

/// The answer to a resource call from `client`, called `program`.
pub fn answer(
    id: Value, call: ResourceCall, world: &World, client: ClientId, program: &str,
    subscriptions: &Subscriptions,
) -> Value {
    match call {
        ResourceCall::Read => {
            protocol::response(id, resource_wire::contents(&read(world, program)))
        }
        ResourceCall::Subscribe => {
            subscriptions.subscribe(client);
            protocol::response(id, json!({}))
        }
        ResourceCall::Unsubscribe => {
            subscriptions.unsubscribe(client);
            protocol::response(id, json!({}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, agent: Option<&str>, state: &str, received: bool) -> EditorComment {
        let mut note: EditorComment = serde_json::from_value(json!({
            "id": id, "number": 1, "path": "main.tex", "from": 0, "to": 5, "quote": "Hello",
            "body": "Shorten this.", "authorId": "writer", "authorName": "Writer",
            "createdAt": "1", "updatedAt": "1",
        }))
        .unwrap();
        note.revision = Some(
            serde_json::from_value(json!({
                "round": 0, "state": state, "agent": agent,
                "at": "2026-12-15T18:00:00.000Z",
                "received": received.then_some("2026-12-15T18:01:00.000Z"),
            }))
            .unwrap(),
        );
        note
    }

    // LATT-663: the resource holds what `wait_for_activity` has yet to hand
    // the program, and only that program's.
    #[test]
    fn only_requests_to_this_program_that_were_not_received_wait() {
        let mut resolved = note("resolved", Some("p"), "requested", false);
        resolved.resolved = true;
        let notes = vec![
            note("waits", Some("p"), "requested", false),
            note("received", Some("p"), "requested", true),
            note("elsewhere", Some("q"), "requested", false),
            note("proposal", Some("p"), "proposed", false),
            resolved,
        ];
        let waiting = waiting(&notes, "p", "paper", std::path::Path::new("/p"));
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        assert_eq!(waiting[0]["annotation"], "waits");
        assert_eq!(waiting[0]["project"], "paper");
        assert_eq!(waiting[0]["note"], "Shorten this.");
        assert_eq!(waiting[0]["sentAt"], "2026-12-15T18:00:00.000Z");
    }

    #[test]
    fn subscriptions_are_kept_per_connection_until_cleared() {
        let subscriptions = Subscriptions::new();
        subscriptions.subscribe(3);
        assert!(subscriptions.contains(3));
        assert!(!subscriptions.contains(4));
        subscriptions.unsubscribe(3);
        assert!(!subscriptions.contains(3));
        subscriptions.subscribe(4);
        subscriptions.clear();
        assert!(!subscriptions.contains(4));
    }
}
