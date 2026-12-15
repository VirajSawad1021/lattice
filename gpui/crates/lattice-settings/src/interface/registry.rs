//! The interface map's ids: every named place in the window that the
//! interface config can hide, and the regions it can recolor. The names
//! people read are the app's (`lattice-gpui`'s `interface::names`, in each
//! interface language); an id never changes once released, because the
//! config file and its history refer to it.

use crate::TitlebarTool;

/// Where in the window an anchor is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An item of the title bar.
    Titlebar,
    /// An item of the editor's status bar.
    StatusBar,
    /// A button or menu in a panel's header.
    PanelButton,
    /// A region of the window, recolored but never hidden (a panel is put
    /// away from the Panels menu).
    Region,
    /// A way back to the default interface: always shown.
    WayBack,
}

/// One named place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub id: &'static str,
    pub kind: Kind,
    /// Whether the config can hide it. Ways back and regions cannot.
    pub may_hide: bool,
    /// The Title bar tools switch (`hidden_titlebar_tools` in
    /// `settings.json`) that already hid it before this map existed; that
    /// setting stays where a writer's earlier choice is kept.
    pub legacy: Option<TitlebarTool>,
    /// Hidden until the writer shows it (recorded in the config's `shown`),
    /// so a config that only records hiding still leaves it hidden for
    /// everyone who never touched it.
    pub default_hidden: bool,
}

const fn hideable(id: &'static str, kind: Kind) -> Anchor {
    Anchor {
        id,
        kind,
        may_hide: true,
        legacy: None,
        default_hidden: false,
    }
}

const fn default_hidden(id: &'static str, kind: Kind) -> Anchor {
    Anchor {
        default_hidden: true,
        ..hideable(id, kind)
    }
}

const fn legacy(id: &'static str, tool: TitlebarTool) -> Anchor {
    Anchor {
        id,
        kind: Kind::Titlebar,
        may_hide: true,
        legacy: Some(tool),
        default_hidden: false,
    }
}

const fn fixed(id: &'static str, kind: Kind) -> Anchor {
    Anchor {
        id,
        kind,
        may_hide: false,
        legacy: None,
        default_hidden: false,
    }
}

/// Every anchor, in the order Settings lists them.
pub const ANCHORS: &[Anchor] = &[
    hideable("titlebar.project", Kind::Titlebar),
    hideable("titlebar.panels", Kind::Titlebar),
    default_hidden("titlebar.workspaces", Kind::Titlebar),
    hideable("titlebar.search", Kind::Titlebar),
    hideable("titlebar.hidden_chips", Kind::Titlebar),
    default_hidden("titlebar.review", Kind::Titlebar),
    legacy("titlebar.annotations", TitlebarTool::Comments),
    legacy("titlebar.overleaf", TitlebarTool::Overleaf),
    legacy("titlebar.git", TitlebarTool::Git),
    legacy("titlebar.history", TitlebarTool::History),
    hideable("titlebar.mcp_clients", Kind::Titlebar),
    hideable("status.position", Kind::StatusBar),
    hideable("status.save", Kind::StatusBar),
    hideable("status.annotations", Kind::StatusBar),
    hideable("status.todos", Kind::StatusBar),
    hideable("status.words", Kind::StatusBar),
    hideable("status.python", Kind::StatusBar),
    hideable("panel.tools", Kind::PanelButton),
    hideable("panel.menu", Kind::PanelButton),
    fixed("region.titlebar", Kind::Region),
    fixed("region.project_tree", Kind::Region),
    fixed("region.papers", Kind::Region),
    fixed("region.agent", Kind::Region),
    fixed("region.editor", Kind::Region),
    fixed("region.pdf_ground", Kind::Region),
    fixed("way.settings", Kind::WayBack),
    fixed("way.palette", Kind::WayBack),
    fixed("way.reset_interface", Kind::WayBack),
];

/// The ids the config names a region's colors by: an anchor's id without
/// its `region.` prefix.
pub const REGIONS: &[&str] = &[
    "titlebar",
    "project_tree",
    "papers",
    "agent",
    "editor",
    "pdf_ground",
];

pub fn anchor(id: &str) -> Option<&'static Anchor> {
    ANCHORS.iter().find(|anchor| anchor.id == id)
}

/// What the id of a plugin's title bar button starts with
/// (`titlebar.plugin:<plugin>:<button>`): the plugin's own buttons are named
/// places too, though the map cannot list them ahead of time.
pub const PLUGIN_BUTTON_PREFIX: &str = "titlebar.plugin:";

/// The id of `button` of plugin `plugin`.
pub fn plugin_button_id(plugin: &str, button: &str) -> String {
    format!("{PLUGIN_BUTTON_PREFIX}{plugin}:{button}")
}

/// The plugin and button an anchor id names, if it is a plugin's button.
pub fn plugin_button_of(id: &str) -> Option<(&str, &str)> {
    let (plugin, button) = id.strip_prefix(PLUGIN_BUTTON_PREFIX)?.split_once(':')?;
    (!plugin.is_empty() && !button.is_empty() && !button.contains(':')).then_some((plugin, button))
}

/// Whether `id` may be hidden. An id the map does not know may not: a
/// config from a newer version names places this one cannot hide. A plugin's
/// button may: it is drawn only while its plugin is on, and a hidden one
/// comes back with the change's undo.
pub fn may_hide(id: &str) -> bool {
    plugin_button_of(id).is_some() || anchor(id).is_some_and(|anchor| anchor.may_hide)
}

pub fn is_region(name: &str) -> bool {
    REGIONS.contains(&name)
}

/// The anchor a Title bar tools switch is.
pub fn anchor_of_tool(tool: TitlebarTool) -> Option<&'static Anchor> {
    ANCHORS.iter().find(|anchor| anchor.legacy == Some(tool))
}
