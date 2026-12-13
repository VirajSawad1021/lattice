//! The panel tools: `panel_create`, `panel_update` and `panel_remove`. An
//! agent writes a panel (a web page) and Lattice installs it as a folder
//! plugin under `<app data>/plugins/dev/<id>/`, turns it on as the writer's
//! consent setting says, docks it and answers with a picture and the page's
//! console, so the agent can fix what it sees.
//!
//! Like the interface tools they are the app's, not a project's, and answer
//! [`Answer::Host`] (kind `panel`), which the app performs (`crate::agent_panels`). What a
//! call may name is checked here, before anything is written: a refused field
//! refuses the whole call, so a panel is never left half-made.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use lattice_mcp::tools::{Answer, HostCall, Tool};

use crate::mcp::world::World;

/// The most an agent may write in one panel: the page, and the files beside it.
pub const MAX_PAGE_BYTES: usize = 512 * 1024;
pub const MAX_FILE_BYTES: usize = 256 * 1024;
pub const MAX_FILES: usize = 20;
pub const MAX_TOTAL_BYTES: usize = 1024 * 1024;

/// Where the panel's page is, relative to its folder; the manifest's entry.
pub const ENTRY: &str = "panel/index.html";

pub const PLACES: [&str; 3] = ["left", "right", "bottom"];
pub const APP_READS: [&str; 2] = ["build-status", "agent-usage"];
pub const PROJECT_READS: [&str; 2] = ["context", "bibliography"];

/// What a panel may ask Lattice for, as the manifest's `[permissions]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub app_read: Vec<String>,
    pub project_read: Vec<String>,
    pub network: Vec<String>,
    pub secrets: Vec<String>,
}

/// A panel as `panel_create` writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPanel {
    pub id: String,
    pub title: String,
    pub place: String,
    pub icon: Option<String>,
    pub html: String,
    pub files: BTreeMap<String, String>,
    pub access: Access,
    /// Also a button at the title bar's right end that shows and hides it.
    pub button: bool,
}

/// What `panel_update` changes; a field left out stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelPatch {
    pub id: String,
    pub title: Option<String>,
    pub place: Option<String>,
    pub icon: Option<String>,
    pub html: Option<String>,
    /// `None` removes the file.
    pub files: BTreeMap<String, Option<String>>,
    pub app_read: Option<Vec<String>>,
    pub project_read: Option<Vec<String>>,
    pub network: Option<Vec<String>>,
    pub secrets: Option<Vec<String>>,
    pub button: Option<bool>,
}

/// A validated call on the panels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelCall {
    Create(NewPanel),
    Update(PanelPatch),
    Remove { id: String },
}

impl PanelCall {
    pub fn id(&self) -> &str {
        match self {
            Self::Create(panel) => &panel.id,
            Self::Update(patch) => &patch.id,
            Self::Remove { id } => id,
        }
    }
}

/// The kind a [`HostCall`] of this module's tools carries.
pub const KIND: &str = "panel";

fn host(call: PanelCall) -> Answer {
    Answer::Host(HostCall::new(KIND, call))
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "panel_create",
        description: "Add a panel to Lattice's window for the writer: you write a \
            web page (plain HTML, CSS and JavaScript in one file) and Lattice \
            shows it in a docked panel. It can read Lattice's data only through \
            `lattice.read(topic)` and `lattice.subscribe(topic, callback)`, and \
            only the `app_read`, `project_read`, `network` and `secrets` you list \
            here (read the customize-lattice skill for the topics). Answers the \
            panel's state, the page's console messages and errors, and a picture \
            of the window with the panel in it: look at it, and fix what is \
            wrong with panel_update. A panel that needs the network, the \
            bibliography or saved secrets waits for the writer's yes first, and \
            the answer says so.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Short name of lowercase letters, digits and dashes, such as agent-usage." },
                    "title": { "type": "string", "description": "The panel's tab title." },
                    "place": { "type": "string", "enum": PLACES, "description": "Where it docks first: left, right or bottom. Default right." },
                    "icon": { "type": "string", "description": "A Lucide icon name for the tab and the button, such as gauge." },
                    "html": { "type": "string", "description": "The page, as one HTML file. Style it with the CSS variables --text, --muted, --panel, --success, --danger so it follows the theme." },
                    "files": {
                        "type": "object",
                        "description": "Other text files the page loads, by path inside the panel's folder, such as {\"app.js\": \"...\"}.",
                        "additionalProperties": { "type": "string" }
                    },
                    "app_read": { "type": "array", "items": { "type": "string", "enum": APP_READS }, "description": "App data the page reads: build-status, agent-usage." },
                    "project_read": { "type": "array", "items": { "type": "string", "enum": PROJECT_READS }, "description": "Project data the page reads: context, bibliography." },
                    "network": { "type": "array", "items": { "type": "string" }, "description": "Origins the page may fetch from, such as https://api.example.org." },
                    "secrets": { "type": "array", "items": { "type": "string" }, "description": "Names of saved secrets the panel needs." },
                    "button": { "type": "boolean", "description": "Also add a title bar button that shows and hides the panel." }
                },
                "required": ["id", "title", "html"]
            })
        },
        handler: create,
    },
    Tool {
        name: "panel_update",
        description: "Change a panel you made with panel_create: send only what \
            changes (`html`, `files`, `title`, `place`, `icon`, the access lists, \
            `button`). The panel reloads. Send only the `id` to reload it and \
            look again. Answers like panel_create.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "place": { "type": "string", "enum": PLACES },
                    "icon": { "type": "string" },
                    "html": { "type": "string" },
                    "files": {
                        "type": "object",
                        "description": "Files to write by path; null removes one.",
                        "additionalProperties": { "type": ["string", "null"] }
                    },
                    "app_read": { "type": "array", "items": { "type": "string", "enum": APP_READS } },
                    "project_read": { "type": "array", "items": { "type": "string", "enum": PROJECT_READS } },
                    "network": { "type": "array", "items": { "type": "string" } },
                    "secrets": { "type": "array", "items": { "type": "string" } },
                    "button": { "type": "boolean" }
                },
                "required": ["id"]
            })
        },
        handler: update,
    },
    Tool {
        name: "panel_remove",
        description: "Remove a panel you made with panel_create: its panel and \
            button leave the window and its folder is deleted.",
        schema: || {
            json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            })
        },
        handler: remove,
    },
];

fn slug(name: &str, text: &str, max: usize) -> Result<String, String> {
    let text = text.trim();
    let ok = !text.is_empty()
        && text.len() <= max
        && !text.starts_with('-')
        && !text.ends_with('-')
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if ok {
        Ok(text.to_string())
    } else {
        Err(format!(
            "`{name}` is 1 to {max} lowercase letters, digits and dashes, not starting or ending with a dash."
        ))
    }
}

fn id_of(arguments: &Value) -> Result<String, String> {
    let id = arguments
        .get("id")
        .and_then(Value::as_str)
        .ok_or("Name the panel's `id`.")?;
    slug("id", id, 40)
}

fn text_of(arguments: &Value, key: &str, max: usize) -> Result<Option<String>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() || text.chars().count() > max || text.chars().any(char::is_control) {
                Err(format!("`{key}` is 1 to {max} characters of text."))
            } else {
                Ok(Some(text.to_string()))
            }
        }
        Some(_) => Err(format!("`{key}` is text.")),
    }
}

fn place_of(arguments: &Value) -> Result<Option<String>, String> {
    let place = text_of(arguments, "place", 10)?;
    match place {
        Some(place) if !PLACES.contains(&place.as_str()) => Err(format!(
            "`place` is one of {}; not {place:?}.",
            PLACES.join(", ")
        )),
        place => Ok(place),
    }
}

fn icon_of(arguments: &Value) -> Result<Option<String>, String> {
    text_of(arguments, "icon", 40)?
        .map(|icon| slug("icon", &icon, 40))
        .transpose()
}

fn page_of(arguments: &Value) -> Result<Option<String>, String> {
    match arguments.get("html") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(html)) if html.trim().is_empty() => Err("`html` is empty.".into()),
        Some(Value::String(html)) if html.len() > MAX_PAGE_BYTES => Err(format!(
            "`html` is {} KiB; a page is at most {} KiB.",
            html.len() / 1024,
            MAX_PAGE_BYTES / 1024
        )),
        Some(Value::String(html)) => Ok(Some(html.clone())),
        Some(_) => Err("`html` is the page's text.".into()),
    }
}

/// A path inside the panel's folder an agent may write: relative, plain
/// characters, never the manifest or the page itself (`html` is the page).
fn file_path(path: &str) -> Result<String, String> {
    let ok = !path.is_empty()
        && path.len() <= 120
        && !path.starts_with('/')
        && !path.ends_with('/')
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'));
    if !ok {
        return Err(format!(
            "{path:?} is not a path inside the panel's folder; use letters, digits, . _ - and /, with no leading dot."
        ));
    }
    if path == "lattice-plugin.toml" || path == ENTRY {
        return Err(format!(
            "{path} is Lattice's own: the page is `html`, and the manifest is made from the other fields."
        ));
    }
    Ok(path.to_string())
}

fn files_of(arguments: &Value) -> Result<BTreeMap<String, Option<String>>, String> {
    let Some(value) = arguments.get("files").filter(|value| !value.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let object = value
        .as_object()
        .ok_or("`files` maps a path to the file's text.")?;
    if object.len() > MAX_FILES {
        return Err(format!("A panel has at most {MAX_FILES} extra files."));
    }
    let mut files = BTreeMap::new();
    for (path, content) in object {
        let path = file_path(path)?;
        match content {
            Value::Null => files.insert(path, None),
            Value::String(text) if text.len() > MAX_FILE_BYTES => {
                return Err(format!(
                    "{path} is {} KiB; a file is at most {} KiB.",
                    text.len() / 1024,
                    MAX_FILE_BYTES / 1024
                ));
            }
            Value::String(text) => files.insert(path, Some(text.clone())),
            _ => {
                return Err(format!(
                    "{path}: give the file's text, or null to remove it."
                ));
            }
        };
    }
    Ok(files)
}

fn list_of(
    arguments: &Value,
    key: &str,
    allowed: Option<&[&str]>,
) -> Result<Option<Vec<String>>, String> {
    let Some(value) = arguments.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("`{key}` is a list of text."))?;
    let mut out: Vec<String> = Vec::new();
    for item in list {
        let item = item
            .as_str()
            .ok_or_else(|| format!("`{key}` holds only text."))?
            .trim()
            .to_string();
        if let Some(allowed) = allowed
            && !allowed.contains(&item.as_str())
        {
            return Err(format!(
                "`{key}` takes {}; not {item:?}.",
                allowed.join(" or ")
            ));
        }
        if !out.contains(&item) {
            out.push(item);
        }
    }
    Ok(Some(out))
}

fn button_of(arguments: &Value) -> Result<Option<bool>, String> {
    match arguments.get("button") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(button)) => Ok(Some(*button)),
        Some(_) => Err("`button` is true or false.".into()),
    }
}

fn create(_: &World, arguments: &Value) -> Result<Answer, String> {
    let id = id_of(arguments)?;
    let title = text_of(arguments, "title", 80)?.ok_or("Give the panel a `title`.")?;
    let html = page_of(arguments)?.ok_or("Give the page as `html`.")?;
    let mut files = BTreeMap::new();
    for (path, content) in files_of(arguments)? {
        if let Some(content) = content {
            files.insert(path, content);
        }
    }
    let total = html.len() + files.values().map(String::len).sum::<usize>();
    if total > MAX_TOTAL_BYTES {
        return Err(format!(
            "The panel is {} KiB in all; at most {} KiB.",
            total / 1024,
            MAX_TOTAL_BYTES / 1024
        ));
    }
    Ok(host(PanelCall::Create(NewPanel {
        id,
        title,
        place: place_of(arguments)?.unwrap_or_else(|| "right".to_string()),
        icon: icon_of(arguments)?,
        html,
        files,
        access: Access {
            app_read: list_of(arguments, "app_read", Some(&APP_READS))?.unwrap_or_default(),
            project_read: list_of(arguments, "project_read", Some(&PROJECT_READS))?
                .unwrap_or_default(),
            network: list_of(arguments, "network", None)?.unwrap_or_default(),
            secrets: list_of(arguments, "secrets", None)?.unwrap_or_default(),
        },
        button: button_of(arguments)?.unwrap_or(false),
    })))
}

fn update(_: &World, arguments: &Value) -> Result<Answer, String> {
    Ok(host(PanelCall::Update(PanelPatch {
        id: id_of(arguments)?,
        title: text_of(arguments, "title", 80)?,
        place: place_of(arguments)?,
        icon: icon_of(arguments)?,
        html: page_of(arguments)?,
        files: files_of(arguments)?,
        app_read: list_of(arguments, "app_read", Some(&APP_READS))?,
        project_read: list_of(arguments, "project_read", Some(&PROJECT_READS))?,
        network: list_of(arguments, "network", None)?,
        secrets: list_of(arguments, "secrets", None)?,
        button: button_of(arguments)?,
    })))
}

fn remove(_: &World, arguments: &Value) -> Result<Answer, String> {
    Ok(host(PanelCall::Remove {
        id: id_of(arguments)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(
        tool: fn(&World, &Value) -> Result<Answer, String>,
        args: Value,
    ) -> Result<PanelCall, String> {
        match tool(&World::default(), &args)? {
            Answer::Host(call) => Ok(call.payload::<PanelCall>().unwrap().clone()),
            other => panic!("expected a panel call, got {other:?}"),
        }
    }

    /// LATT-138's agent-builds-panels: the writer asks for an agent usage
    /// panel on the left; one call names its page, place and the one app
    /// data it reads, and nothing else.
    #[test]
    fn an_agent_usage_panel_on_the_left_is_one_validated_call() {
        let call = call(
            create,
            json!({
                "id": "agent-usage", "title": "Agent usage", "place": "left",
                "html": "<p>usage</p>", "app_read": ["agent-usage"]
            }),
        )
        .unwrap();
        let PanelCall::Create(panel) = call else {
            panic!()
        };
        assert_eq!(panel.place, "left");
        assert_eq!(panel.access.app_read, ["agent-usage"]);
        assert!(panel.access.network.is_empty() && panel.access.secrets.is_empty());
        assert!(!panel.button);
    }

    /// A refused field refuses the whole call, so no panel is half-written:
    /// a path that climbs out, the manifest, an unknown topic, a bad id.
    #[test]
    fn a_refused_field_refuses_the_whole_call() {
        let base = |extra: Value| {
            let mut args = json!({ "id": "p", "title": "P", "html": "<p>x</p>" });
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            args
        };
        for bad in [
            json!({ "files": { "../outside.js": "x" } }),
            json!({ "files": { "/abs.js": "x" } }),
            json!({ "files": { ".hidden": "x" } }),
            json!({ "files": { "lattice-plugin.toml": "x" } }),
            json!({ "files": { "panel/index.html": "x" } }),
            json!({ "app_read": ["files"] }),
            json!({ "project_read": ["files"] }),
            json!({ "place": "top" }),
            json!({ "icon": "Not A Slug" }),
        ] {
            assert!(call(create, base(bad.clone())).is_err(), "{bad}");
        }
        assert!(call(create, json!({ "id": "Bad Id", "title": "P", "html": "x" })).is_err());
        assert!(call(create, json!({ "id": "-p", "title": "P", "html": "x" })).is_err());
        assert!(call(create, json!({ "id": "p", "title": "P", "html": "  " })).is_err());
        let huge = "x".repeat(MAX_PAGE_BYTES + 1);
        assert!(call(create, json!({ "id": "p", "title": "P", "html": huge })).is_err());
    }

    /// An update names only what changes; with only the id it reloads.
    #[test]
    fn an_update_changes_only_what_it_names() {
        let PanelCall::Update(patch) = call(
            update,
            json!({ "id": "agent-usage", "files": { "app.js": "1", "old.js": null } }),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(patch.html, None);
        assert_eq!(patch.app_read, None);
        assert_eq!(patch.files["app.js"].as_deref(), Some("1"));
        assert_eq!(patch.files["old.js"], None);
        assert_eq!(
            call(update, json!({ "id": "agent-usage" })).unwrap(),
            PanelCall::Update(PanelPatch {
                id: "agent-usage".into(),
                ..PanelPatch::default()
            })
        );
    }

    #[test]
    fn the_three_tools_are_listed_and_take_no_project() {
        let names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
        assert_eq!(names, ["panel_create", "panel_update", "panel_remove"]);
        for tool in TOOLS {
            assert!(
                crate::mcp::tools::catalog().tool(tool.name).is_some(),
                "{}",
                tool.name
            );
            assert!(tool.input_schema()["properties"].get("project").is_none());
        }
    }
}
