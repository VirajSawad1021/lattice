//! What Lattice's MCP server says about its one resource, `lattice://requests`:
//! the notes the writer sent to the calling program and it has not yet been
//! handed.
//!
//! Only `serde_json` is used here: the bridge includes this file by path, so
//! that it can list the resource and read it as empty while Lattice is not
//! running, in the words the app uses.

use serde_json::{Value, json};

/// The resource a program subscribes to, to be woken when the writer sends it
/// a note without it being inside `wait_for_activity`.
pub const REQUESTS_URI: &str = "lattice://requests";

/// The `resources` entry of the `initialize` result's capabilities.
pub fn capability() -> Value {
    json!({ "subscribe": true, "listChanged": false })
}

/// The `resources/list` result.
pub fn list() -> Value {
    json!({ "resources": [{
        "uri": REQUESTS_URI,
        "name": "Requests for this program",
        "description": "Notes the writer sent to this program in Lattice that it has not been handed yet. Reading it hands nothing over: when notified that it was updated, call wait_for_activity, which hands over each request to act on (reply or propose on the annotation, or edit the file).",
        "mimeType": "application/json",
    }] })
}

/// The `resources/read` result holding `requests`.
pub fn contents(requests: &[Value]) -> Value {
    let text = serde_json::to_string_pretty(&json!({ "requests": requests }))
        .unwrap_or_else(|_| r#"{"requests":[]}"#.to_string());
    json!({ "contents": [{ "uri": REQUESTS_URI, "mimeType": "application/json", "text": text }] })
}

/// The line the host sends a subscribed connection when a note is sent to its
/// program.
pub fn updated() -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/resources/updated",
        "params": { "uri": REQUESTS_URI },
    })
}

/// The `resources/templates/list` result: Lattice has no templates.
pub fn templates() -> Value {
    json!({ "resourceTemplates": [] })
}

/// Whether `params` of a `resources/read`, `subscribe` or `unsubscribe` name
/// the requests resource.
pub fn names_requests(params: &Value) -> bool {
    params.get("uri").and_then(Value::as_str) == Some(REQUESTS_URI)
}
