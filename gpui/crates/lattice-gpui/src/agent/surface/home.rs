//! The window the page is in, where what it says is heard: the page moves
//! with its project from one window to another (`shell/agent_flow/projects.rs`)
//! and into the Agent's own window and back.

use gpui::{App, Context, Entity, Subscription};
use lattice_webview::{Island, IslandEvent};

use super::SynaraSurface;

/// Hear what the page says in the window its page is in now. GPUI's
/// `subscribe_in` would run it in the window that last drew the surface: a
/// page that moved with its project to another window, behind a tab there,
/// is drawn by none, and once the window it left closed, what it said would
/// be dropped, its tool calls left unanswered.
pub(super) fn hear_island(
    island: &Entity<Island>,
    cx: &mut Context<SynaraSurface>,
) -> Subscription {
    let this = cx.entity().downgrade();
    App::subscribe(cx, island, move |island, event: &IslandEvent, cx| {
        let home = island.read(cx).window();
        let heard = home.update(cx, |_, window, cx| {
            this.update(cx, |this, cx| this.on_island(&island, event, window, cx))
        });
        // The page's window is closing (the Agent's own window, whose page
        // is drawn again in the workspace next): the window that last drew
        // the surface hears it.
        if heard.is_err() {
            cx.with_window(this.entity_id(), |window, cx| {
                this.update(cx, |this, cx| this.on_island(&island, event, window, cx))
            });
        }
    })
}
