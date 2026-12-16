//! The MCP host on the window's side (lattice#1454): the window's part, and
//! the small API Settings and the e2e use.
//!
//! The registry (`crate::mcp::tools`) decides what a call means; the runtime
//! (`runtime.rs`) gathers every window's view of its projects (`survey.rs`,
//! read as a `crate::mcp::world::World`) and runs the action a call asks for,
//! over a Unix socket or a Windows named pipe that only the writer's account
//! can reach. Several clients may be connected at once.

use std::any::Any;

use gpui::{Context, Window};

use crate::shell::{
    Shell,
    parts::{self, Part},
};

mod discussion;
mod documents;
mod runtime;
mod survey;
pub use runtime::{clients, disconnect, last_window, notify_requested, session, set_enabled, sync};
// Only the macOS e2e (`scenario/e2e/mcp_projects`) moves the window used
// last by hand, so elsewhere nothing reads this name.
#[cfg_attr(not(target_os = "macos"), allow(unused_imports))]
pub use runtime::used as window_used;

/// Whether a program connected under `name` (the name its annotations are
/// signed with) is connected now: an answer waiting for it is taken only
/// when it calls again.
pub fn connected(name: &str, cx: &gpui::App) -> bool {
    clients(cx).iter().any(|client| client.label() == name)
}

/// The programs connected now that have named themselves, each once, in the
/// order they connected: the names a note can be sent to.
pub fn programs(cx: &gpui::App) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for client in clients(cx) {
        if !client.name.is_empty() && !names.contains(&client.name) {
            names.push(client.name);
        }
    }
    names
}

pub(super) const PART: Part = Part {
    install,
    views: &[],
    actions: |element, _| element,
    commands: parts::no_commands,
};

/// A window that may answer a call, remembered for the app's host.
fn install(window: &mut Window, cx: &mut Context<Shell>) -> Box<dyn Any> {
    Box::new(runtime::register(window, cx))
}
