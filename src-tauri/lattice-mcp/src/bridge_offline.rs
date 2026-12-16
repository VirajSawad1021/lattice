//! What the bridge answers itself while Lattice is not running: `initialize`
//! and `tools/list` from the catalog Lattice saved at its last launch, the
//! requests resource listed and read as empty, and every tool call an error
//! that says what to do. The bridge includes this file by path
//! (`bin/lattice-mcp-bridge.rs`).

use serde_json::{Value, json};

use crate::{resource_wire, session};

/// What Lattice saved at its last launch: the `initialize` result and the
/// tool list, from the one declaration the app serves them from.
pub fn catalog() -> Option<Value> {
    let text = session::find_catalog()?;
    serde_json::from_str(&text).ok()
}

pub fn response(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

/// The answer to `message` when Lattice cannot give one: `initialize` and
/// `tools/list` from the saved catalog (empty from the Agent panel),
/// every call an error that says what to do.
pub fn local_reply(message: &Value, why: &str, panel: bool) -> Option<String> {
    let id = message.get("id")?;
    let catalog = catalog();
    let part = |name: &str, fallback: Value| {
        catalog.as_ref().and_then(|catalog| catalog.get(name).cloned()).unwrap_or(fallback)
    };
    Some(match message["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let mut result = part(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "lattice", "version": env!("CARGO_PKG_VERSION") },
                }),
            );
            // Claude Code puts a server's instructions in its prompt, and
            // a server with no tools has nothing to give instructions for.
            if panel && let Some(object) = result.as_object_mut() {
                object.remove("instructions");
            }
            // A catalog saved by an older Lattice declares no resource;
            // the Agent panel is no program to send notes to.
            if let Some(capabilities) =
                result.get_mut("capabilities").and_then(Value::as_object_mut)
            {
                if panel {
                    capabilities.remove("resources");
                } else {
                    capabilities.entry("resources").or_insert_with(resource_wire::capability);
                }
            }
            response(id, result)
        }
        "ping" => response(id, json!({})),
        "tools/list" if panel => response(id, json!({ "tools": [] })),
        "resources/list" if panel => response(id, json!({ "resources": [] })),
        "resources/list" => response(id, resource_wire::list()),
        "resources/templates/list" => response(id, resource_wire::templates()),
        method @ ("resources/read" | "resources/subscribe" | "resources/unsubscribe") => {
            if panel || !resource_wire::names_requests(&message["params"]) {
                json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32002, "message": "Lattice has no such resource." },
                })
                .to_string()
            } else if method == "resources/read" {
                // Nothing was sent to this program while Lattice was away
                // that it could receive.
                response(id, resource_wire::contents(&[]))
            } else {
                response(id, json!({}))
            }
        }
        "tools/list" => response(id, json!({ "tools": part("tools", json!([])) })),
        "tools/call" => response(
            id,
            json!({ "content": [{ "type": "text", "text": why }], "isError": true }),
        ),
        other => json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": -32601, "message": format!("Lattice's MCP server has no method {other}.") },
        })
        .to_string(),
    })
}
