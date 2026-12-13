//! The Browser panel in the window (`crate::browser_panel`,
//! `gpui/docs/browser.md`): where the web links a writer follows open (the
//! Agent's, [`Shell::open_agent_link`], and those of the window's documents,
//! previews, terminal and Papers, [`open_link`]), the panel's view
//! (`browser`, which first docks right of the documents, `home_of`), the
//! Panels menu's and the palette's toggle, and what the panel hands the
//! system or saves. Each window has one panel, shared by its projects.
//!
//! macOS only ([`OFFERED`]): elsewhere no store keeps the panel's sign-ins,
//! so neither the panel nor its setting is offered, and every link goes to
//! the default browser.

use gpui::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, InteractiveElement as _, Window,
};
use gpui_kit::component::dock::panel_handle;
use lattice_i18n::t;
use lattice_settings::LinkDestination;
use lattice_ui::components::ToastLevel;
use lattice_webview::{LinkKind, link_kind};

use super::{
    Shell,
    commands::{Command, Section},
    parts::{Part, View},
    windows,
};
use crate::{
    browser_panel::{BrowserPanel, BrowserPanelEvent, ToggleBrowserPanel},
    notices::{self, Notice, NoticeAction},
};

/// The panel's view kind, and its view's id.
pub(crate) const VIEW: &str = "browser";

/// Whether this platform offers the Browser panel.
pub(crate) const OFFERED: bool = cfg!(target_os = "macos");

pub(crate) struct Browser {
    panel: Entity<BrowserPanel>,
}

impl Shell {
    fn browser_part(window: &mut Window, cx: &mut Context<Self>) -> Browser {
        let panel = cx.new(|cx| BrowserPanel::new(window, cx));
        cx.subscribe_in(
            &panel,
            window,
            |this, _, event: &BrowserPanelEvent, _, cx| this.on_browser_event(event, cx),
        )
        .detach();
        Browser { panel }
    }

    /// The window's Browser panel, for the scripted runs.
    #[cfg(target_os = "macos")]
    pub(crate) fn browser_panel(&self) -> Entity<BrowserPanel> {
        self.parts.get::<Browser>().panel.clone()
    }

    /// Open the Agent's web link `url`: in the Browser panel when the link's
    /// own Open link in menu sent it there (`destination`), or, sent nowhere,
    /// when Settings chose the panel; otherwise, and wherever the panel is
    /// not offered, in the default browser.
    pub(crate) fn open_agent_link(
        &mut self,
        url: &str,
        destination: Option<LinkDestination>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let destination = destination.unwrap_or_else(|| crate::settings::get(cx).link_destination);
        if OFFERED && destination == LinkDestination::Panel && self.show_in_panel(url, window, cx) {
            return;
        }
        if let Err(error) = crate::opener::open_url(url, cx) {
            log::warn!("agent: could not open a link: {error}");
        }
    }

    /// Load `url` in the window's Browser panel and bring the panel forward
    /// without taking the keyboard from where the link was followed; `false`,
    /// with nothing shown, for an address the panel does not take.
    fn show_in_panel(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The page takes the address whether built, let go or not yet
        // built, so the panel comes forward only for one it shows.
        let panel = self.parts.get::<Browser>().panel.clone();
        if !panel.update(cx, |panel, cx| panel.load(url, cx)) {
            return false;
        }
        self.show_view(VIEW, false, window, cx);
        true
    }

    fn on_browser_event(&mut self, event: &BrowserPanelEvent, cx: &mut Context<Self>) {
        match event {
            BrowserPanelEvent::OpenElsewhere(address) => hand_on(address, cx),
            BrowserPanelEvent::HandOff(address) => ask_to_hand_on(address.clone(), cx),
            BrowserPanelEvent::Saved(path) => notices::saved(path.clone(), cx),
            BrowserPanelEvent::NotSaved(path) => notices::show(
                Notice::new(ToastLevel::Warning, t!("Couldn’t save"))
                    .detail(path.display().to_string())
                    .source(t!("Browser")),
                cx,
            ),
            // As the Panels menu's toggle does: the panel keeps its place.
            BrowserPanelEvent::Close => self.hide_view(VIEW, cx),
        }
    }
}

/// Open the web link `url` a writer followed in a window's own pages (a
/// PDF's, a Markdown or HTML preview's, the terminal's, Papers', the
/// submission checklist's): in the Browser panel of the window it was
/// followed in when Settings chose the panel and it is an `http` or
/// `https` address, as the Agent's links open there; otherwise, and
/// wherever the panel is not offered, with the system's handler, as
/// before. `Err` with why when the system did not take it; a link the
/// panel takes is `Ok`.
pub(crate) fn open_link(url: &str, cx: &mut App) -> Result<(), String> {
    if OFFERED
        && crate::settings::get(cx).link_destination == LinkDestination::Panel
        && link_kind(url) == LinkKind::Web
        && let Some((handle, shell)) = followed_in(cx)
    {
        let url = url.to_string();
        // Deferred: a link is followed inside a click's dispatch, where its
        // window cannot be updated again, or inside an update of the shell
        // itself (a citation card's source), which cannot be leased twice.
        cx.defer(move |cx| {
            let shown = handle
                .update(cx, |_, window, cx| {
                    shell.update(cx, |shell, cx| shell.show_in_panel(&url, window, cx))
                })
                .unwrap_or(false);
            if !shown && let Err(error) = crate::opener::open_url(&url, cx) {
                log::warn!("browser: could not open a link: {error}");
            }
        });
        return Ok(());
    }
    crate::opener::open_url(url, cx)
}

/// The workspace window a link was followed in, and its shell: the window
/// in front when it is one, else the frontmost that is, since a PDF or an
/// Agent in a window of its own belongs to a workspace window, and a link
/// can be followed with the app in the background (a citation's source
/// once its download fails, a scripted run). AppKit's order may leave a
/// window out (a minimized one), so every window is tried last.
fn followed_in(cx: &App) -> Option<(AnyWindowHandle, Entity<Shell>)> {
    cx.active_window()
        .into_iter()
        .chain(cx.window_stack().unwrap_or_default())
        .chain(cx.windows())
        .find_map(|handle| Some((handle, windows::shell_of(handle, cx)?)))
}

/// Open `address` with the system's handler, and say so when no app on
/// this computer takes it rather than drop it.
fn hand_on(address: &str, cx: &mut App) {
    if let Err(error) = crate::opener::open_url(address, cx) {
        log::warn!("browser: could not hand on {address}: {error}");
        notices::warning(t!("No app on this Mac opens this link"), cx);
    }
}

/// Ask the writer before a page's link to another app reaches the system,
/// as browsers do: the page may have followed it from a script or a frame,
/// with no click of the writer's. A newer ask replaces one still showing.
fn ask_to_hand_on(address: String, cx: &mut App) {
    notices::show(
        Notice::new(ToastLevel::Info, t!("Open this link in another app?"))
            .detail(address.clone())
            .source(t!("Browser"))
            .key("browser-hand-off")
            .action(NoticeAction::new(t!("Open"), move |_, cx| {
                hand_on(&address, cx)
            })),
        cx,
    );
}

pub(super) const PART: Part = Part {
    install: |window, cx| Box::new(Shell::browser_part(window, cx)),
    views: &[View {
        kind: VIEW,
        min: (240., 160.),
        panel: |shell| panel_handle(shell.parts.get::<Browser>().panel.clone()),
    }],
    actions: |element, cx| {
        element.on_action(cx.listener(|this, _: &ToggleBrowserPanel, window, cx| {
            if OFFERED {
                this.toggle_view(VIEW, window, cx)
            }
        }))
    },
    commands: |context, out| {
        if OFFERED && context.in_project {
            out.push(
                Command::new(
                    "panel-browser",
                    t!("Show or hide the Browser"),
                    Section::Layout,
                    ToggleBrowserPanel,
                )
                .keywords("panel web browser links"),
            );
        }
    },
};
