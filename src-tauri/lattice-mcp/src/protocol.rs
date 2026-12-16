//! MCP over the socket: one JSON-RPC 2.0 message per line, as the Model
//! Context Protocol's stdio transport sends them.
//!
//! The server answers what a writing tool needs and nothing else:
//! `initialize`, `tools/list`, `tools/call`, `ping`, the one resource a
//! program subscribes to (`resources/list`, `read`, `subscribe`,
//! `unsubscribe`; see [`resource_wire`]), and the notifications a client
//! sends that take no answer. Every other method is a JSON-RPC error,
//! and a method this server does not implement with a registered tool is
//! never guessed at.
//!
//! A call that changes something does not run here: [`handle`] answers with
//! the [`Action`] the app performs, and the app's answer arrives later on the
//! same connection ([`Step::Effect`]). The protocol version Lattice speaks is
//! the one it was tested against, by an older MCP client whose transport is
//! the same.

use serde_json::{Value, json};

use super::{
    resource_wire,
    resources::ResourceCall,
    tools::{Answer, Catalog, Effect, HostCall, World},
};

/// The protocol version this server speaks.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// What one inbound message asks of the app.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// A message that takes no answer: a notification.
    Nothing,
    /// The answer to send now.
    Reply(Value),
    /// The app performs `action`, then sends [`tool_result`] (or
    /// [`tool_error`]) under `id`.
    Effect {
        id: Value,
        tool: String,
        /// The path or document the call named, for the log.
        touched: Option<String>,
        effect: Effect,
    },
    /// The host performs a call on something its windows own (the native
    /// app's interface config and the panels an agent writes) and answers
    /// under `id`.
    Host { id: Value, tool: String, call: HostCall },
    /// A call on the requests resource that depends on which client asks: the
    /// host answers with [`super::resources::answer`].
    Resource { id: Value, call: ResourceCall },
}

/// Answer one inbound message.
pub fn handle(catalog: &Catalog, world: &World, message: &Value) -> Step {
    let Some(object) = message.as_object() else {
        return Step::Reply(error(Value::Null, -32600, "Not a JSON-RPC message."));
    };
    let id = object.get("id").cloned();
    let method = object.get("method").and_then(Value::as_str);
    let Some(method) = method else {
        // A response from the client, or a message with no method at all:
        // nothing here asks Lattice anything.
        return match id {
            Some(id) => Step::Reply(error(id, -32600, "Not a JSON-RPC request.")),
            None => Step::Nothing,
        };
    };
    let Some(id) = id else {
        // Notifications (`notifications/initialized`, `notifications/cancelled`)
        // take no answer.
        return Step::Nothing;
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => Step::Reply(response(id, initialize(catalog))),
        "ping" => Step::Reply(response(id, json!({}))),
        "tools/list" => Step::Reply(response(id, json!({ "tools": catalog.listed() }))),
        "tools/call" => call(catalog, world, id, &params),
        "resources/list" => Step::Reply(response(id, resource_wire::list())),
        "resources/templates/list" => Step::Reply(response(id, resource_wire::templates())),
        "resources/read" | "resources/subscribe" | "resources/unsubscribe" => {
            if !resource_wire::names_requests(&params) {
                return Step::Reply(error(id, -32002, "Lattice has no such resource."));
            }
            let call = match method {
                "resources/read" => ResourceCall::Read,
                "resources/subscribe" => ResourceCall::Subscribe,
                _ => ResourceCall::Unsubscribe,
            };
            Step::Resource { id, call }
        }
        other => {
            Step::Reply(error(id, -32601, &format!("Lattice's MCP server has no method {other}.")))
        }
    }
}

/// The name a client gives itself in `initialize` (`clientInfo.name`), which
/// the title bar and the log call it by.
pub fn client_name(message: &Value) -> Option<String> {
    if message.get("method")?.as_str()? != "initialize" {
        return None;
    }
    let name = message.get("params")?.get("clientInfo")?.get("name")?.as_str()?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The `initialize` result of a host serving `catalog`.
pub fn initialize(catalog: &Catalog) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "instructions": catalog.instructions(),
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": resource_wire::capability(),
        },
        "serverInfo": {
            "name": super::SERVER_NAME,
            "version": lattice_core::VERSION,
        },
    })
}

fn call(catalog: &Catalog, world: &World, id: Value, params: &Value) -> Step {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Step::Reply(error(id, -32602, "tools/call names no tool."));
    };
    let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
    match catalog.call(world, name, &arguments) {
        Ok(Answer::Value(value)) => Step::Reply(response(id, tool_result(&value))),
        Ok(Answer::Effect(effect)) => Step::Effect {
            id,
            tool: name.to_string(),
            touched: effect.action.touched().map(str::to_string),
            effect,
        },
        Ok(Answer::Host(call)) => Step::Host { id, tool: name.to_string(), call },
        Err(reason) => Step::Reply(response(id, tool_error(&reason))),
    }
}

/// A tool's answer as MCP carries it: JSON text for a value, the text itself
/// for a file or a document, which is what a model reads best.
pub fn tool_result(value: &Value) -> Value {
    let text = match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    };
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false,
    })
}

/// A tool's answer with a picture beside it: `png` is base64.
pub fn tool_result_with_image(value: &Value, png: &str) -> Value {
    let mut result = tool_result(value);
    if let Some(content) = result["content"].as_array_mut() {
        content.push(json!({ "type": "image", "data": png, "mimeType": "image/png" }));
    }
    result
}

/// A refused call. MCP keeps execution errors in the result, so the model
/// reads why it failed and can try another way.
pub fn tool_error(reason: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": reason }],
        "isError": true,
    })
}

pub fn response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The answer to a request that ran past the wait: an error under the
/// request's own id, so a CLI waiting on a line hears back instead of hanging
/// on one that never comes. A notification, which nobody waits on, gets none.
pub fn timeout(message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    Some(error(id, -32603, "Lattice did not answer this request in time."))
}

pub fn error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        tools::{Action, Survey},
        world::{ProjectView, WindowView},
    };

    fn request(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })
    }

    #[test]
    fn the_handshake_advertises_tools_and_the_protocol_version() {
        let Step::Reply(reply) = handle(
            &Catalog::shared(),
            &World::default(),
            &request("initialize", json!({ "protocolVersion": PROTOCOL_VERSION })),
        ) else {
            panic!("initialize is answered at once");
        };
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(reply["result"]["serverInfo"]["name"], "lattice");
        // LATT-143: outside agents only make Open Slide decks when told how.
        let hint = reply["result"]["instructions"].as_str().unwrap();
        assert_eq!(hint, Catalog::shared().instructions());
        assert!(hint.contains("slides/<deck-id>/index.tsx") && hint.contains("assets/"));
        assert!(hint.contains("DesignSystem") && hint.contains("katex.renderToString"));
        assert_eq!(reply["result"]["capabilities"]["tools"]["listChanged"], false);
    }

    #[test]
    fn listing_names_every_tool_with_a_schema() {
        let Step::Reply(reply) =
            handle(&Catalog::shared(), &World::default(), &request("tools/list", json!({})))
        else {
            panic!("tools/list is answered at once");
        };
        let listed = reply["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = listed.iter().filter_map(|tool| tool["name"].as_str()).collect();
        for expected in [
            "list_open",
            "read_file",
            "read_document",
            "read_selection",
            "list_annotations",
            "compile_status",
            "pdf_position",
            "search_literature",
            "cite",
            "upgrade_bibliography",
            "write_file",
            "create_document",
            "edit_document",
            "reveal",
        ] {
            assert!(names.contains(&expected), "{expected} is not listed");
        }
        for tool in listed {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        }
    }

    #[test]
    fn a_call_that_reads_is_answered_and_one_that_writes_is_left_to_the_app() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.tex"), "hi").unwrap();
        let survey = World {
            windows: vec![WindowView {
                id: 3,
                projects: vec![ProjectView {
                    name: "p".into(),
                    root: dir.path().to_path_buf(),
                    live: Some(Survey::default()),
                }],
                shown: Some(0),
            }],
        };
        let Step::Reply(read) = handle(
            &Catalog::shared(),
            &survey,
            &request(
                "tools/call",
                json!({ "name": "read_file", "arguments": { "path": "main.tex" } }),
            ),
        ) else {
            panic!("a read is answered at once");
        };
        assert_eq!(read["result"]["content"][0]["text"], "hi");
        assert_eq!(read["result"]["isError"], false);

        let Step::Effect { id, tool, touched, effect } = handle(
            &Catalog::shared(),
            &survey,
            &request(
                "tools/call",
                json!({
                    "name": "write_file",
                    "arguments": { "path": "chapters/a.tex", "content": "a" }
                }),
            ),
        ) else {
            panic!("a write is the app's");
        };
        assert_eq!(id, 7);
        assert_eq!(tool, "write_file");
        assert_eq!(touched.as_deref(), Some("chapters/a.tex"));
        assert_eq!(effect.site.window, 3);
        assert!(matches!(effect.action, Action::WriteFile { .. }));
    }

    #[test]
    fn a_refused_call_is_an_error_result_the_model_can_read() {
        let Step::Reply(reply) = handle(
            &Catalog::shared(),
            &World::default(),
            &request(
                "tools/call",
                json!({ "name": "read_file", "arguments": { "path": "../x.tex" } }),
            ),
        ) else {
            panic!("a refusal is answered at once");
        };
        assert_eq!(reply["result"]["isError"], true);
        assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("No project"));
        let Step::Reply(unknown) =
            handle(&Catalog::shared(), &World::default(), &request("prompts/list", json!({})))
        else {
            panic!("an unknown method is answered");
        };
        assert_eq!(unknown["error"]["code"], -32601);
    }

    // LATT-663: a program is woken by a subscription to one resource; the
    // tools and the negotiated version stay as they were.
    #[test]
    fn the_requests_resource_is_declared_listed_and_asked_for_by_client() {
        let catalog = Catalog::shared();
        let world = World::default();
        let Step::Reply(init) = handle(&catalog, &world, &request("initialize", json!({}))) else {
            panic!("initialize is answered");
        };
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(init["result"]["capabilities"]["resources"]["subscribe"], true);
        assert_eq!(init["result"]["capabilities"]["tools"]["listChanged"], false);

        let Step::Reply(list) = handle(&catalog, &world, &request("resources/list", json!({})))
        else {
            panic!("the list is answered");
        };
        assert_eq!(list["result"]["resources"][0]["uri"], "lattice://requests");

        for (method, call) in [
            ("resources/read", ResourceCall::Read),
            ("resources/subscribe", ResourceCall::Subscribe),
            ("resources/unsubscribe", ResourceCall::Unsubscribe),
        ] {
            let step =
                handle(&catalog, &world, &request(method, json!({ "uri": "lattice://requests" })));
            assert_eq!(step, Step::Resource { id: json!(7), call });
            let Step::Reply(refused) =
                handle(&catalog, &world, &request(method, json!({ "uri": "lattice://other" })))
            else {
                panic!("another resource is refused at once");
            };
            assert_eq!(refused["error"]["code"], -32002);
        }
    }

    #[test]
    fn a_client_is_named_by_what_it_says_in_initialize() {
        let init = |info: Value| request("initialize", json!({ "clientInfo": info }));
        assert_eq!(
            client_name(&init(json!({ "name": "claude-code", "version": "2.1" }))),
            Some("claude-code".into())
        );
        // A name is one line the title bar can show.
        assert_eq!(
            client_name(&init(json!({ "name": "  evil\nname\u{7} " }))),
            Some("evilname".into())
        );
        assert_eq!(client_name(&init(json!({ "name": "x".repeat(200) }))).unwrap().len(), 48);
        assert_eq!(client_name(&init(json!({}))), None);
        assert_eq!(client_name(&request("tools/list", json!({}))), None);
    }

    #[test]
    fn notifications_take_no_answer() {
        let ping = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(handle(&Catalog::shared(), &World::default(), &ping), Step::Nothing);
        assert_eq!(
            handle(&Catalog::shared(), &World::default(), &json!(["not an object"])),
            Step::Reply(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32600, "message": "Not a JSON-RPC message." },
            }))
        );
    }
}
