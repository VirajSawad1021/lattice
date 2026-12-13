//! The tools this app serves: the shared registry (`lattice_mcp::tools`) and
//! the seven that only its windows can perform.
//!
//! The interface tools change the app's own window and the panel tools write
//! a panel into it, so they answer [`Answer::Host`] and the host performs them
//! ([`Native`]); an app without those windows (the classic one) serves the
//! shared 19 alone, and its agents are not told of the rest.

use std::sync::OnceLock;

use serde_json::Value;

pub use lattice_mcp::tools::*;

pub mod interface;
pub mod panel;

/// What an agent is told, after the shared instructions, of the interface
/// tools.
const INTERFACE_PARAGRAPH: &str = "To change Lattice's own window as the user asks (hide a button such as Git or history, remove the workspace switcher, recolor the Project tree), call interface_map for the places and their ids, then interface_change with those ids; the user takes each change back in Settings > Appearance > Interface, and interface_undo does too. Do not edit Lattice's settings files for this.";

/// What an agent is told of the panel tools.
const PANEL_PARAGRAPH: &str = "To add something of the user's own to Lattice, such as a panel on the left or a title bar button, call panel_create; its reply carries a picture and the page's console errors, and panel_update fixes what they show.";

/// The catalog this app serves: 19 shared tools and 7 of its own.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        Catalog::shared()
            .with(interface::TOOLS, INTERFACE_PARAGRAPH)
            .with(panel::TOOLS, PANEL_PARAGRAPH)
    })
}

/// The tool named `name`, when this app serves one.
pub fn tool(name: &str) -> Option<&'static Tool> {
    catalog().tool(name)
}

/// Every tool as `tools/list` answers it.
pub fn listed() -> Vec<Value> {
    catalog().listed()
}

/// Run the tool `name` as `arguments` asks it.
pub fn call(world: &World, name: &str, arguments: &Value) -> Result<Answer, String> {
    catalog().call(world, name, arguments)
}

/// A [`HostCall`] of this app, taken back out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Native {
    Interface(interface::InterfaceCall),
    Panel(panel::PanelCall),
}

impl Native {
    pub fn of(call: &HostCall) -> Option<Self> {
        match call.kind {
            interface::KIND => call.payload().cloned().map(Self::Interface),
            panel::KIND => call.payload().cloned().map(Self::Panel),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tools: Vec<Value>) -> Vec<String> {
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// LATT-288: the native app serves the shared 19 and its 7 window and
    /// panel tools; an app without windows is told of the 19 alone.
    #[test]
    fn the_native_catalog_adds_seven_window_tools_to_the_shared_nineteen() {
        let shared = names(Catalog::shared().listed());
        let native = names(listed());
        assert_eq!((shared.len(), native.len()), (19, 26));
        assert!(shared.iter().all(|name| native.contains(name)));
        let added: Vec<_> = native
            .iter()
            .filter(|name| !shared.contains(name))
            .collect();
        assert_eq!(
            added,
            [
                "interface_map",
                "interface_change",
                "interface_undo",
                "interface_reset",
                "panel_create",
                "panel_update",
                "panel_remove"
            ]
        );
    }

    /// The Mac's `initialize` text is the shared base, then the interface and
    /// panel paragraphs, then the documentation link; the shared catalog
    /// alone says nothing of the window.
    #[test]
    fn the_instructions_are_assembled_for_the_host() {
        let native = catalog().instructions();
        let shared = Catalog::shared().instructions();
        let (interface, panel) = (
            native.find(INTERFACE_PARAGRAPH).unwrap(),
            native.find(PANEL_PARAGRAPH).unwrap(),
        );
        assert!(interface < panel);
        assert!(native.ends_with("/guide/zh-CN/)."));
        assert!(!shared.contains("interface_map") && !shared.contains("panel_create"));
        assert!(shared.ends_with("/guide/zh-CN/)."));
    }
}
