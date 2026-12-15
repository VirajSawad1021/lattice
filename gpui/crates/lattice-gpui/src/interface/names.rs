//! What the interface map's places and changes are called, in the interface
//! language: a place by its id, a change by what it set, who made it and
//! how long ago.

use lattice_i18n::t;
use lattice_settings::interface::{Actor, Delta, Setting, hex};

/// The localized name of an anchor (`lattice_settings::interface::ANCHORS`);
/// an id this version does not know reads as itself.
pub fn name_of(id: &str) -> String {
    match id {
        "titlebar.project" => t!("Project title").to_string(),
        "titlebar.panels" => t!("Panels menu").to_string(),
        "titlebar.workspaces" => t!("Workspace switcher").to_string(),
        "titlebar.search" => t!("Search field").to_string(),
        "titlebar.hidden_chips" => t!("Hidden panels’ chips").to_string(),
        "titlebar.review" => t!("Track changes button").to_string(),
        "titlebar.annotations" => t!("Annotations").to_string(),
        "titlebar.overleaf" => t!("Overleaf").to_string(),
        "titlebar.git" => t!("Git status and commit").to_string(),
        "titlebar.history" => t!("Project history").to_string(),
        "titlebar.mcp_clients" => t!("Connected programs").to_string(),
        "status.position" => t!("Caret position").to_string(),
        "status.save" => t!("Save state").to_string(),
        "status.annotations" => t!("Annotations count").to_string(),
        "status.todos" => t!("TODOs count").to_string(),
        "status.words" => t!("Word count").to_string(),
        "status.python" => t!("Python environment").to_string(),
        "panel.tools" => t!("Panel header tools").to_string(),
        "panel.menu" => t!("Panel menu (⋯)").to_string(),
        "region.titlebar" => t!("Title bar").to_string(),
        "region.project_tree" => t!("Project tree").to_string(),
        "region.papers" => t!("Papers").to_string(),
        "region.agent" => t!("Agent").to_string(),
        "region.editor" => t!("Editor (including Visual)").to_string(),
        "region.pdf_ground" => t!("PDF background").to_string(),
        "way.settings" => t!("Settings").to_string(),
        "way.palette" => t!("Command palette").to_string(),
        "way.reset_interface" => t!("Reset interface").to_string(),
        other => match lattice_settings::interface::plugin_button_of(other) {
            Some((plugin, button)) => t!(
                "{plugin}: {button} button",
                plugin = plugin,
                button = button
            )
            .to_string(),
            None => other.to_string(),
        },
    }
}

/// The anchor a history target names.
fn anchor_of_target(target: &str) -> String {
    match target.split_once(':') {
        Some(("color", region)) => format!("region.{region}"),
        Some((_, id)) => id.to_string(),
        None => target.to_string(),
    }
}

fn shown_color(color: Option<u32>) -> String {
    color.map_or_else(|| t!("default").to_string(), hex)
}

/// One thing a change set, in a sentence.
pub fn describe_delta(delta: &Delta) -> String {
    let name = name_of(&anchor_of_target(&delta.target));
    match &delta.after {
        Setting::Hidden(true) => t!("Hid {name}", name = name).to_string(),
        Setting::Hidden(false) => t!("Showed {name}", name = name).to_string(),
        Setting::Color(color) if color.is_empty() => {
            t!("Took the color off {name}", name = name).to_string()
        }
        Setting::Color(color) => t!(
            "Colored {name}: light {light}, dark {dark}",
            name = name,
            light = shown_color(color.light),
            dark = shown_color(color.dark)
        )
        .to_string(),
    }
}

/// Who made a change.
pub fn actor_label(by: &Actor) -> String {
    match by {
        Actor::Settings => t!("You, in Settings").to_string(),
        Actor::Menu => t!("You, from the menu bar").to_string(),
        Actor::File => t!("An edit to a settings file").to_string(),
        // The Agent's panel answers to the name Agent (`agent/surface/interface.rs`);
        // an outside agent is the name its program gave when it connected.
        Actor::Agent(name) if name == "Agent" => t!("The Agent").to_string(),
        Actor::Agent(name) => t!("{name}, an outside agent", name = name).to_string(),
    }
}

/// How long before `now` the change `at` was made.
pub fn ago(at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(at);
    match seconds {
        0..=59 => t!("just now").to_string(),
        60..=3599 => t!("{count} min ago", count = seconds / 60).to_string(),
        3600..=86399 => t!("{count} h ago", count = seconds / 3600).to_string(),
        _ => t!("{count} d ago", count = seconds / 86400).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lattice_settings::interface::ANCHORS;

    /// LATT-151: every place in the interface map has a name of its own, so
    /// no list in Settings or sentence in the history shows a raw id. The
    /// Chinese of each `t!` here is checked by the catalog's coverage test.
    #[test]
    fn every_anchor_has_a_name_that_is_not_its_id() {
        for anchor in ANCHORS {
            let name = name_of(anchor.id);
            assert!(!name.is_empty() && name != anchor.id, "{}", anchor.id);
        }
        for region in lattice_settings::interface::REGIONS {
            let id = format!("region.{region}");
            assert_ne!(name_of(&id), id);
        }
    }
}
