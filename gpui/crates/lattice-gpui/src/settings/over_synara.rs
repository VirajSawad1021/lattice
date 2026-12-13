//! Settings' card over Synara's pages (Models, MCP, Skills, Usage & limits,
//! Archived threads). gpui-fast stands a page hosted in a dialog above
//! everything else the dialog draws, clipped to a rectangle, and gives it
//! every press in that rectangle, so the card's right corners came out
//! square and its close button was hidden under the page (LATA-118). The
//! page is cut to the card's corners (lattice-webview's `IslandShape`), and
//! the close button stands on a surface over it (`OverIsland`).

#[cfg(target_os = "macos")]
use gpui::Bounds;
use gpui::{
    App, Context, Entity, IntoElement, ParentElement as _, Pixels, Styled as _, canvas, div, px,
};
use lattice_i18n::t;
use lattice_ui::{
    Icon,
    components::{IconButton, ModalLayer},
};

use super::dialog::SettingsDialog;

/// The card's corner radius.
pub(super) const CARD_RADIUS: Pixels = px(14.);

impl SettingsDialog {
    /// The close button's place in the window, as last laid out.
    #[cfg(target_os = "macos")]
    pub fn close_button_bounds(&self) -> Bounds<Pixels> {
        self.close_button.get()
    }

    /// Take Synara's page off screen while a question the page's own
    /// section asked is up (MCP's host switch), and put it back after: the
    /// page stands above everything Settings draws, the confirm's card
    /// included, so the card would open under it.
    pub fn cover_synara(&self, covered: bool, cx: &mut App) {
        let shown = !covered && super::providers_pane::section(self.tab).is_some();
        self.providers()
            .update(cx, |surface, cx| surface.set_shown(shown, cx));
    }

    /// Synara's page is on screen, for a scenario.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn synara_shown(&self, cx: &App) -> bool {
        self.providers().read(cx).is_shown()
    }

    /// The island Synara's pages are drawn in, once it is built.
    pub fn synara_island(&self, cx: &App) -> Option<Entity<lattice_webview::Island>> {
        self.providers().read(cx).island().cloned()
    }

    /// A canvas filling the card, writing the card's shape for Synara's
    /// page as the frame prepaints; the page reads it as it paints, after.
    pub(super) fn card_shape(&self, cx: &App) -> impl IntoElement {
        let shape = self.synara_island(cx).map(|island| island.read(cx).shape());
        canvas(
            move |bounds, _, _| {
                if let Some(shape) = &shape {
                    *shape.borrow_mut() = Some(lattice_webview::IslandShape {
                        clip: bounds,
                        radius: CARD_RADIUS,
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// The close button in the card's top-right corner, drawn over Synara's
    /// page, its bounds recorded for the e2e.
    pub(super) fn close_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let close = IconButton::new("settings-close", Icon::X)
            .tooltip(t!("Close settings"))
            .on_click(ModalLayer::closing("settings-layer", cx, |this, _, cx| {
                this.close(cx)
            }));
        let bounds = self.close_button.clone();
        div()
            .absolute()
            .top(px(10.))
            .right(px(10.))
            .child(lattice_webview::OverIsland::new(
                self.synara_island(cx),
                div().relative().child(close).child(
                    canvas(move |laid_out, _, _| bounds.set(laid_out), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                ),
            ))
    }
}
