//! The interface tools: `interface_map`, `interface_change`,
//! `interface_undo` and `interface_reset`. They are the app's rather than a
//! project's, so a call names no project and answers with
//! [`Answer::Host`] (kind `interface`), which the app performs on its main thread against
//! the interface config (`crate::interface::agent`).
//!
//! What a change may name is checked here, from the map's ids alone, before
//! anything is applied: a refused id or color refuses the whole call, so an
//! agent never half-applies a change it then has to describe.

use lattice_settings::interface::{self, REGIONS, parse_hex};
use serde_json::{Value, json};

use lattice_mcp::tools::{Answer, HostCall, Tool};

use crate::mcp::world::World;

/// What a change does to one side (light or dark) of a region's color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch {
    /// The side was not named: it stays as it is.
    Keep,
    /// Back to the theme's own.
    Clear,
    Set(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorEdit {
    pub region: String,
    pub light: Patch,
    pub dark: Patch,
}

/// A validated call on the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InterfaceCall {
    Map,
    Change {
        hide: Vec<String>,
        show: Vec<String>,
        colors: Vec<ColorEdit>,
    },
    Undo,
    Reset,
}

/// The kind a [`HostCall`] of this module's tools carries.
pub const KIND: &str = "interface";

fn host(call: InterfaceCall) -> Answer {
    Answer::Host(HostCall::new(KIND, call))
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "interface_map",
        description: "Every place of Lattice's window the writer can have changed, \
            as it is now: each with its id, its name, where it is, whether it is \
            hidden, and whether it is protected (never hidden), the regions with \
            their light and dark colors, and the latest changes with who made \
            them. Read it before interface_change, and use only its ids.",
        schema: || json!({ "type": "object", "properties": {} }),
        handler: map,
    },
    Tool {
        name: "interface_change",
        description: "Change Lattice's interface as the writer asked: hide places, \
            show them again, recolor regions. It applies at once to every window, \
            and the writer can take it back in Settings > Appearance > Interface. \
            Use ids from interface_map. A protected place (Settings, the command \
            palette, Reset interface) is refused, and a refused id refuses the \
            whole call. Answers what changed, and where the window can be \
            captured, a picture of it to check the result against.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "hide": {
                        "type": "array", "items": { "type": "string" },
                        "description": "Ids of places to hide, such as titlebar.git."
                    },
                    "show": {
                        "type": "array", "items": { "type": "string" },
                        "description": "Ids of hidden places to show again."
                    },
                    "colors": {
                        "type": "array",
                        "description": "Region colors. A side left out stays as it is; \
                            \"default\" gives the side back to the theme.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "region": { "type": "string", "description": "A region id from interface_map, such as project_tree." },
                                "light": { "type": "string", "description": "#rrggbb in the light theme, or \"default\"." },
                                "dark": { "type": "string", "description": "#rrggbb in the dark theme, or \"default\"." }
                            },
                            "required": ["region"]
                        }
                    }
                }
            })
        },
        handler: change,
    },
    Tool {
        name: "interface_undo",
        description: "Take back the latest interface change that was not taken back, \
            whoever made it. Answers what it undid.",
        schema: || json!({ "type": "object", "properties": {} }),
        handler: undo,
    },
    Tool {
        name: "interface_reset",
        description: "Put every place back as the app starts (the workspace switcher and the \
            Track changes button hidden) and take every region color off, as \
            one change that interface_undo takes back. Use it only when the writer \
            asks for the default interface.",
        schema: || json!({ "type": "object", "properties": {} }),
        handler: reset,
    },
];

fn map(_: &World, _: &Value) -> Result<Answer, String> {
    Ok(host(InterfaceCall::Map))
}

fn undo(_: &World, _: &Value) -> Result<Answer, String> {
    Ok(host(InterfaceCall::Undo))
}

fn reset(_: &World, _: &Value) -> Result<Answer, String> {
    Ok(host(InterfaceCall::Reset))
}

fn ids(arguments: &Value, key: &str) -> Result<Vec<String>, String> {
    let Some(value) = arguments.get(key).filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("`{key}` is a list of ids from interface_map."))?;
    let mut out: Vec<String> = Vec::new();
    for item in list {
        let id = item
            .as_str()
            .ok_or_else(|| format!("`{key}` holds only ids, as text."))?
            .trim()
            .to_string();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn side(arguments: &Value, key: &str, region: &str) -> Result<Patch, String> {
    match arguments.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::String(text)) if text.trim().eq_ignore_ascii_case("default") => {
            Ok(Patch::Clear)
        }
        Some(Value::String(text)) => parse_hex(text).map(Patch::Set).ok_or_else(|| {
            format!("{region}: `{key}` is {text:?}; give a color as #rrggbb, or \"default\".")
        }),
        Some(_) => Err(format!("{region}: `{key}` is a color as text, #rrggbb.")),
    }
}

/// A region's id as the config names it: `project_tree`, or the map's
/// `region.project_tree`.
fn region_name(id: &str) -> Result<String, String> {
    let name = id.strip_prefix("region.").unwrap_or(id);
    if REGIONS.contains(&name) {
        Ok(name.to_string())
    } else {
        Err(format!(
            "{id:?} is not a region; the regions are {}.",
            REGIONS.join(", ")
        ))
    }
}

fn change(_: &World, arguments: &Value) -> Result<Answer, String> {
    let hide = ids(arguments, "hide")?;
    let show = ids(arguments, "show")?;
    for id in hide.iter().chain(&show) {
        let Some(anchor) = interface::anchor(id) else {
            return Err(format!(
                "{id:?} is not a place in the interface map; read interface_map for the ids."
            ));
        };
        if hide.contains(id) && !anchor.may_hide {
            return Err(match anchor.kind {
                interface::Kind::WayBack => format!(
                    "{id} is protected: Settings, the command palette and Reset interface \
                     are the writer's ways back and are never hidden."
                ),
                _ => format!("{id} is a region: it can be recolored, not hidden."),
            });
        }
    }
    if let Some(id) = hide.iter().find(|id| show.contains(id)) {
        return Err(format!("{id} is in both `hide` and `show`."));
    }
    let mut colors: Vec<ColorEdit> = Vec::new();
    if let Some(value) = arguments.get("colors").filter(|value| !value.is_null()) {
        let list = value
            .as_array()
            .ok_or("`colors` is a list of {region, light, dark}.")?;
        for item in list {
            let id = item
                .get("region")
                .and_then(Value::as_str)
                .ok_or("Every color names its `region`.")?;
            let region = region_name(id)?;
            if colors.iter().any(|edit| edit.region == region) {
                return Err(format!("{region} is colored twice in one call."));
            }
            let (light, dark) = (side(item, "light", &region)?, side(item, "dark", &region)?);
            if light == Patch::Keep && dark == Patch::Keep {
                return Err(format!("{region}: name `light`, `dark` or both."));
            }
            colors.push(ColorEdit {
                region,
                light,
                dark,
            });
        }
    }
    if hide.is_empty() && show.is_empty() && colors.is_empty() {
        return Err("Nothing to change: give `hide`, `show` or `colors`.".to_string());
    }
    Ok(host(InterfaceCall::Change { hide, show, colors }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(args: Value) -> Result<InterfaceCall, String> {
        match change(&World::default(), &args)? {
            Answer::Host(call) => Ok(call.payload::<InterfaceCall>().unwrap().clone()),
            other => panic!("expected an interface call, got {other:?}"),
        }
    }

    /// LATT-152: the writer asked to hide Git and history; one call names
    /// both places and nothing else.
    #[test]
    fn hiding_git_and_history_is_one_validated_call() {
        let call = call(json!({ "hide": ["titlebar.git", "titlebar.history"] })).unwrap();
        assert_eq!(
            call,
            InterfaceCall::Change {
                hide: vec!["titlebar.git".into(), "titlebar.history".into()],
                show: vec![],
                colors: vec![],
            }
        );
    }

    /// LATT-138's rule: Settings, the palette and Reset interface are never
    /// hidden, and an id outside the map refuses the whole call.
    #[test]
    fn a_way_back_or_an_unknown_id_refuses_the_whole_call() {
        for way in ["way.settings", "way.palette", "way.reset_interface"] {
            let error = call(json!({ "hide": ["titlebar.git", way] })).unwrap_err();
            assert!(error.contains("protected"), "{way}: {error}");
        }
        assert!(call(json!({ "hide": ["titlebar.nope"] })).is_err());
        assert!(call(json!({ "hide": ["region.agent"] })).is_err());
        assert!(call(json!({ "hide": ["titlebar.git"], "show": ["titlebar.git"] })).is_err());
        assert!(call(json!({})).is_err());
    }

    /// LATT-152: the four tools are listed to an outside agent with their
    /// own names, which the Agent's panel declares too, and take no project.
    #[test]
    fn the_four_interface_tools_are_listed_and_take_no_project() {
        let names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
        assert_eq!(
            names,
            [
                "interface_map",
                "interface_change",
                "interface_undo",
                "interface_reset"
            ]
        );
        for name in &names {
            assert!(crate::mcp::tools::catalog().tool(name).is_some(), "{name}");
        }
        for tool in TOOLS {
            assert!(tool.input_schema()["properties"].get("project").is_none());
        }
    }

    #[test]
    fn colors_take_hex_and_default_and_leave_a_side_not_named() {
        let call = call(json!({ "colors": [
            { "region": "region.project_tree", "light": "#F5EFE6", "dark": "default" },
            { "region": "agent", "dark": "#123" }
        ]}))
        .unwrap();
        let InterfaceCall::Change { colors, .. } = call else {
            panic!()
        };
        assert_eq!(colors[0].light, Patch::Set(0xF5EFE6));
        assert_eq!(colors[0].dark, Patch::Clear);
        assert_eq!(colors[1].light, Patch::Keep);
        assert_eq!(colors[1].dark, Patch::Set(0x112233));
        assert!(call_bad(
            json!({ "colors": [{ "region": "project_tree", "light": "red" }] })
        ));
        assert!(call_bad(
            json!({ "colors": [{ "region": "sidebar", "light": "#fff" }] })
        ));
        assert!(call_bad(json!({ "colors": [{ "region": "agent" }] })));
    }

    fn call_bad(args: Value) -> bool {
        call(args).is_err()
    }
}
