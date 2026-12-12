//! The MCP host on the window's side (lattice#1454): the window's part, and
//! the small API Settings and the e2e use.
//!
//! The registry (`crate::mcp::tools`) decides what a call means; the Unix
//! half (`runtime.rs`) gathers every window's view of its projects
//! (`survey.rs`, read as a `crate::mcp::world::World`) and runs the action a
//! call asks for, over a socket only the writer's account can reach. Several
//! clients may be connected at once.
//! Windows has no Unix socket, so it compiles this part and nothing behind
//! it, and Settings says the host is not there.

use std::any::Any;

use gpui::{Context, Window};

use crate::shell::{
    Shell,
    parts::{self, Part},
};

#[cfg(unix)]
mod discussion;
#[cfg(unix)]
mod documents;
#[cfg(unix)]
mod runtime;
#[cfg(unix)]
mod survey;
#[cfg(unix)]
pub use runtime::{
    clients, disconnect, last_window, session, set_enabled, sync, used as window_used,
};

/// Where an agent's panel is shown: nothing on a system with no host.
#[cfg(not(unix))]
pub fn last_window(_: &gpui::App) -> Option<(gpui::Entity<Shell>, gpui::AnyWindowHandle)> {
    None
}

/// Whether a program connected under `name` (the name its annotations are
/// signed with) is connected now: an answer waiting for it is taken only
/// when it calls again. Never on a system with no host.
pub fn connected(name: &str, cx: &gpui::App) -> bool {
    #[cfg(unix)]
    return clients(cx).iter().any(|client| client.label() == name);
    #[cfg(not(unix))]
    {
        let _ = (name, cx);
        false
    }
}

// Nothing behind the part on Windows: Settings draws the note about Unix
// sockets and its switch is disabled, so no setting reaches a listener.

pub(super) const PART: Part = Part {
    install,
    views: &[],
    actions: |element, _| element,
    commands: parts::no_commands,
};

/// A window that may answer a call, remembered for the app's host.
fn install(window: &mut Window, cx: &mut Context<Shell>) -> Box<dyn Any> {
    #[cfg(unix)]
    return Box::new(runtime::register(window, cx));
    #[cfg(not(unix))]
    {
        let _ = (window, cx);
        Box::new(())
    }
}
