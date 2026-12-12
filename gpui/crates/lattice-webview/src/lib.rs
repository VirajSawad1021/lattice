//! Lattice's webview islands: the surfaces that stay web content in the GPUI
//! app (the Agent, boards, sheets, slide decks, the visual Markdown editor,
//! the HTML viewer), each hosted by an [`Island`] in its panel.
//!
//! - [`island`]: the host: lifecycle, lazy load and hibernation, reveal, the
//!   theme, focus and shortcut forwarding, overlays and dock drags, and
//!   islands for outside pages (the Browser panel's).
//! - [`bridge`]: the page's messages to the host and back.
//! - [`protocol`]: the local asset protocol pages are served from.
//! - [`files`]: the file bridge's project scope, read only; the islands'
//!   documents are written by their owners through lattice-core.
//! - [`keys`]: which of the app's shortcuts a page hands back, and how.

mod anchor;
pub mod bridge;
mod command_period;
#[cfg(target_os = "windows")]
pub mod detached;
pub mod files;
mod held;
// Only the macOS page view reports what the input method says (`native.rs`),
// but the app turns the trace on everywhere (`set_enabled`), the page's own
// side (`ime_trace::page`) is logged everywhere, and the tests run everywhere,
// so elsewhere the input method's tracker is unused.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod ime_trace;
pub mod island;
pub mod keys;
mod masked;
mod native;
mod navigation;
mod over;
pub mod protocol;
mod registry;
mod theme;

pub use anchor::CompositionAnchor;
pub use files::FileScope;
#[cfg(target_os = "macos")]
pub use island::remove_web_store;
pub use island::{
    HIBERNATE_AFTER, Island, IslandConfig, IslandEvent, IslandState, IslandStats, LinkKind,
    Sandbox, WebEvent, WebPage, WebState, clear_web_data, drop_spares, link_kind, prewarm,
    spares_in,
};
pub use masked::IslandShape;
pub use native::leave_typed_text_alone;
pub use over::OverIsland;
pub use protocol::{Bundle, BundleFile};
pub use registry::{
    KEEP_HIDDEN, check_drawn_after_frame, focused_island, set_dock_dragging, set_hibernate_after,
};
pub use theme::{IslandTheme, theme_payload};
