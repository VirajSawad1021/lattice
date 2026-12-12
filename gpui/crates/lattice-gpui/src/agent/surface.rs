//! One Synara surface: the Agent island's page (`gpui/islands/agent`) for
//! one project, as the Agent panel, the Git workspace or Settings ›
//! Providers, and everything its page asks of the app.
//!
//! The page is the Tauri app's Synara host, so what crosses this bridge is
//! what crossed the Tauri app's from that host to the rest of its window:
//!
//! - the page's `invoke`s (`tauri:invoke`), answered by `commands.rs`, and
//!   here those that need a window or the app (the save panel, the browser,
//!   the clipboard);
//! - its confirmations, in the app's confirm dialog, and its toasts and
//!   Synara's notifications, on the app's stack, all drawn above the page;
//! - what the Agent asks of the window (a file opened, a turn's review, the
//!   selection cleared, the narrowest the panel may be), as [`SurfaceEvent`]s
//!   for the panel's owner;
//! - what the window tells the Agent: the panel shown or brought forward,
//!   the writer's workspace (the host context's inputs), the interface
//!   language, and the theme beyond what the bridge's `host:theme` carries
//!   (the accent as chosen, translucency).
//!
//! The page's frame may load only the runtime's own origin, allowed once the
//! runtime says where it is (`synara_ensure_ready`), before the page is
//! answered.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, MouseMoveEvent, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Task, Window, canvas, div, prelude::FluentBuilder as _, px,
};
use lattice_i18n::{Locale, t};
use lattice_ui::{ActiveLattice as _, TextRole, TextRoleStyle as _};
use lattice_webview::{
    Bundle, FileScope, Island, IslandConfig, IslandEvent, IslandState, IslandTheme,
};
use serde_json::{Value, json};

use super::{
    checkpoints::History,
    commands,
    permission_mode::{PermissionMode, set_permission_mode},
    runtime,
};

mod activity;
mod annotations;
mod appearance;
mod away;
mod documents;
mod drops;
mod events;
mod home;
mod interface;
mod invoke;
mod notices;
pub mod permission;
mod read_folders;
mod settings_page;
mod skeleton;

pub use activity::AgentLight;
use appearance::{appearance, font_zoom, ground};
pub use events::{McpHostAction, SurfaceEvent, TurnReview};
use events::{mcp_host_action, surface_event};

/// Which of the page's three surfaces this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    /// The Agent panel (`trellis-agent-surface.tsx`).
    Agent,
    /// The Git workspace docked as a tool panel (`app-history-drawers.tsx`).
    Git,
    /// Settings › Providers, Synara's own settings page
    /// (`synara-settings-pane.tsx`).
    Settings,
}

impl SurfaceKind {
    fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Git => "git",
            Self::Settings => "settings",
        }
    }
}

/// The Synara page, in the islands bundle.
const ENTRY: &str = "agent/index.html";

/// The least time between two pointer reports, as the Tauri host throttles
/// its `lattice:host-pointer` (`use-synara-host.ts`).
const POINTER_THROTTLE: Duration = Duration::from_millis(150);
/// How long a hidden Agent, Git workspace or Settings page keeps its page
/// before it is torn down (its WebContent process alone is ~200 MB): long
/// enough that toggling the panel, or going from Providers to Appearance and
/// back, never reloads it, while a turn running or waiting holds it
/// however long (`hold_hibernation`). Synara's service, its threads and
/// terminals live on in the runtime and the page reattaches when shown.
const AGENT_HIBERNATE_AFTER: Duration = Duration::from_secs(180);
/// How long the writer's workspace must rest before the page hears of it.
const WORKSPACE_SETTLE: Duration = Duration::from_millis(80);

pub struct SynaraSurface {
    kind: SurfaceKind,
    island: Option<Entity<Island>>,
    /// Why there is no island: the pages are not built.
    unavailable: Option<String>,
    root: Option<PathBuf>,
    /// The folder the Agent works in when the project gave it one above
    /// itself (`lattice_core::project::agent_folder`); `None` while it
    /// works in the project's own. Only the Agent's surface takes one: the
    /// Git workspace and Settings' pages stay the project's.
    agent_root: Option<PathBuf>,
    /// The panel's thread as the page last reported it (`agent:history`).
    /// The page keeps it in its own storage, which goes with the page when
    /// it hibernates, so a page built again is told it with its project.
    thread: Option<String>,
    /// The checkpoint history the page last reported, for the History panel
    /// when the project comes back to the front (`away.rs`).
    history: Option<crate::agent::checkpoints::Snapshot>,
    shown: bool,
    /// The page has drawn since it was (re)built.
    drawn: bool,
    /// When the Agent's page was asked to open, for its placeholder's
    /// loading clock (`skeleton.rs`), and the panel's width as last drawn.
    opening: Option<Instant>,
    width: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    locale: Locale,
    /// What the page was last told of the appearance.
    appearance: Value,
    /// What the page was last told of the writer's workspace.
    workspace: Value,
    /// A workspace report waiting out the caret's movement.
    workspace_report: Option<Task<()>>,
    /// The Git workspace's view and pinned turn.
    git: Value,
    /// Settings' compact insets, for Settings' Synara pages.
    settings_compact: bool,
    /// The Synara settings section on screen (`providers`, `integrations`,
    /// `skills`, `usage`) and its Settings tab's label.
    settings_section: (&'static str, String),
    /// What Settings' page was last told of the MCP host, for MCP's section
    /// of it (`settings/mcp_host_pane.rs`).
    mcp_host: Value,
    /// The Agent's own page previews' standing with Open Slide, made on
    /// the first (`documents.rs`).
    deck: Option<crate::structured::DeckSession>,
    /// What the page was last told of the project's Overleaf link.
    overleaf: Value,
    /// The folders outside the project the Agent may read (`read_folders.rs`).
    read_folders: read_folders::ReadFolders,
    /// The last paths reported as Lattice's own writes, for a scenario,
    /// and how many were ever reported.
    host_writes: std::collections::VecDeque<String>,
    host_writes_reported: usize,
    /// The frame's permission mode, once it has said (`permission.rs`).
    permission: Option<permission::AgentPermission>,
    /// A model endpoint is saved, for the picker's note.
    endpoint_saved: bool,
    /// The paths of the Finder drop the page may read (`drops.rs`).
    dropped: Vec<String>,
    drop_read: Option<Result<Vec<(String, String)>, String>>,
    /// The project's annotations as the page last heard (`annotations.rs`).
    annotations: annotations::PageAnnotations,
    /// The Agent's page zoom, from Settings › Agent › Display's font size
    /// (`agent_font_zoom`); the Git workspace and Settings' pages stay at 1.
    font_zoom: f32,
    /// The composer's width as the page last measured it, in its own
    /// (zoomed) pixels, so a new zoom moves the panel's minimum with it.
    minimum_width: Option<f32>,
    /// What the Agent is doing across the project's conversations, the
    /// panel's turn, and the light they make for its tab (`activity.rs`).
    activity: activity::ProjectActivity,
    presence: Option<Value>,
    light: AgentLight,
    /// While the project is in the background of its window (`away.rs`).
    away: Option<away::Away>,
    /// The page's confirmations waiting for the window's dialog (`away.rs`).
    held: away::Held<Value>,
    /// The next look at the dialog while another question holds it.
    dialog_retry: Option<Task<()>>,
    last_pointer: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

/// How many of Lattice's own writes [`SynaraSurface::host_writes`] keeps.
const HOST_WRITES_KEPT: usize = 32;

impl EventEmitter<SurfaceEvent> for SynaraSurface {}
impl EventEmitter<McpHostAction> for SynaraSurface {}

impl SynaraSurface {
    pub fn new(kind: SurfaceKind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let bundle = crate::structured::resources::islands_dir()
            .ok_or_else(|| {
                "The island pages are not built: run gpui/script/build-islands.".to_string()
            })
            .and_then(|dir| FileScope::new(dir).map_err(|error| format!("{error:#}")));
        let mut subscriptions = vec![
            cx.observe_global::<lattice_ui::LatticeTheme>(|this, cx| this.push_appearance(cx)),
        ];
        let font_zoom = font_zoom(kind, cx);
        if kind == SurfaceKind::Agent {
            subscriptions.push(
                cx.observe_global::<crate::settings::AppSettings>(|this, cx| {
                    this.follow_font_size(cx)
                }),
            );
        }
        let (island, unavailable) = match bundle {
            Ok(scope) => {
                let config = IslandConfig {
                    name: kind.name().into(),
                    entry: ENTRY.into(),
                    bundle: Bundle::Directory(scope),
                    files: None,
                    ground: Some(ground(kind)),
                    reveal_on_ready: false,
                    theme: IslandTheme::Document,
                    hibernates: true,
                    // Settings' page is built ahead while Settings is on one
                    // of the app's own pages (`SynaraSurface::build_ahead`),
                    // once: a spare kept after it is taken would hold a
                    // second WebContent process.
                    prewarm: kind == SurfaceKind::Settings,
                    replenish: false,
                    sandbox: None,
                };
                let island = cx.new(|cx| {
                    let mut island = Island::new(config, window, cx);
                    island.set_hibernate_after(AGENT_HIBERNATE_AFTER);
                    if kind == SurfaceKind::Agent {
                        island.accept_file_drops();
                    }
                    island.set_page_zoom(f64::from(font_zoom), cx);
                    island
                });
                subscriptions.push(home::hear_island(&island, cx));
                subscriptions.push(cx.observe(&island, |_, _, cx| cx.notify()));
                subscriptions.push(cx.on_release(|this: &mut Self, _| {
                    if let Some(root) = &this.root {
                        commands::forget_turn(root);
                    }
                }));
                (Some(island), None)
            }
            Err(error) => {
                log::error!("{}: {error}", kind.name());
                (None, Some(error))
            }
        };
        runtime::register(cx.entity().downgrade(), cx);
        let appearance = appearance(cx);
        Self {
            kind,
            island,
            unavailable,
            root: None,
            agent_root: None,
            thread: None,
            history: None,
            shown: false,
            drawn: false,
            opening: None,
            width: Default::default(),
            locale: lattice_i18n::locale(),
            appearance,
            workspace: Value::Null,
            workspace_report: None,
            git: json!({ "view": "changes", "turnReview": null, "remoteUrl": null }),
            settings_compact: false,
            settings_section: ("providers", String::new()),
            mcp_host: Value::Null,
            deck: None,
            overleaf: Value::Null,
            read_folders: Default::default(),
            host_writes: std::collections::VecDeque::new(),
            host_writes_reported: 0,
            permission: None,
            endpoint_saved: false,
            dropped: Vec::new(),
            drop_read: None,
            annotations: Default::default(),
            font_zoom,
            minimum_width: None,
            activity: Default::default(),
            presence: None,
            light: AgentLight::Idle,
            away: None,
            held: Default::default(),
            dialog_retry: None,
            last_pointer: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn island(&self) -> Option<&Entity<Island>> {
        self.island.as_ref()
    }

    pub fn kind(&self) -> SurfaceKind {
        self.kind
    }

    /// What the page was last told of the writer's workspace.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn workspace(&self) -> &Value {
        &self.workspace
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn is_drawn(&self) -> bool {
        self.drawn
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// The folder the Agent works in: the project's, or the one above it the
    /// project gave the Agent.
    pub fn agent_root(&self) -> Option<&Path> {
        self.agent_root.as_deref().or(self.root.as_deref())
    }

    /// The focus the panel hands out: the page's.
    pub fn focus_handle(&self, cx: &App) -> Option<gpui::FocusHandle> {
        self.island
            .as_ref()
            .map(|island| island.read(cx).focus_handle(cx))
    }

    fn post(&self, kind: &str, payload: Value, cx: &mut App) {
        if let Some(island) = &self.island {
            island.update(cx, |island, _| island.post(kind, payload));
        }
    }

    fn respond(&self, id: u64, result: Result<Value, String>, cx: &mut App) {
        if let Some(island) = &self.island {
            island.update(cx, |island, _| island.respond(id, result));
        }
    }

    /// The project the surface shows, and the folder its Agent works in when
    /// that is one above it; none takes the page off screen. Another folder
    /// for the Agent is another Synara project, so it starts afresh as
    /// another project does.
    pub fn set_project(
        &mut self,
        root: Option<PathBuf>,
        agent_root: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let agent_root = agent_root
            .filter(|folder| self.kind == SurfaceKind::Agent && Some(folder) != root.as_ref());
        if self.root == root && self.agent_root == agent_root {
            return;
        }
        if let Some(old) = &self.root {
            commands::forget_turn(old);
        }
        self.root = root;
        self.agent_root = agent_root;
        self.thread = None;
        self.history = None;
        // A frame belongs to one project: another project's starts afresh
        // (the page keys its host by the project).
        self.workspace = Value::Null;
        self.overleaf = Value::Null;
        self.forget_folder_questions(cx);
        self.permission = None;
        self.deck = None;
        self.forget_activity(cx);
        if self.kind == SurfaceKind::Agent {
            self.follow_annotations(cx);
        }
        self.open_page(cx);
        self.sync_active(cx);
        cx.notify();
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// The narrowest the Agent's panel can be with the composer intact, as
    /// the page last measured it at the Agent's font size.
    pub fn minimum_width(&self) -> Option<f32> {
        self.minimum_width.map(|width| width * self.font_zoom)
    }

    /// The panel became, or stopped being, the one displayed.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        // Settings' page starts its loading clock when it is first asked
        // for, not when the built page reports ready: the build and the
        // load before that are most of the wait.
        if shown && self.kind == SurfaceKind::Settings && !self.drawn && self.opening.is_none() {
            self.opening = Some(Instant::now());
        }
        if !shown && !self.drawn {
            self.opening = None;
        }
        self.post("agent:visible", json!({ "visible": shown }), cx);
        self.sync_active(cx);
        cx.notify();
    }

    fn sync_active(&mut self, cx: &mut App) {
        let active = self.shown && (self.root.is_some() || self.opens_without_project());
        if let Some(island) = &self.island {
            island.update(cx, |island, cx| island.set_active(active, cx));
        }
    }

    /// Lattice wrote these project files itself (`host_writes.rs`).
    pub(super) fn host_wrote(&mut self, paths: Vec<String>, cx: &mut App) {
        self.host_writes.extend(paths.iter().cloned());
        self.host_writes_reported += paths.len();
        let over = self.host_writes.len().saturating_sub(HOST_WRITES_KEPT);
        self.host_writes.drain(..over);
        self.post("agent:host-writes", json!({ "paths": paths }), cx);
    }

    /// How many paths were ever reported as Lattice's own writes, for a
    /// scenario to count from.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn host_writes_reported(&self) -> usize {
        self.host_writes_reported
    }

    /// The paths reported as Lattice's own writes since `count` were, as far
    /// as the last kept go, for a scenario.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn host_writes_since(&self, count: usize) -> impl Iterator<Item = &String> {
        let new = self.host_writes_reported.saturating_sub(count);
        let kept = self.host_writes.len();
        self.host_writes.iter().skip(kept.saturating_sub(new))
    }

    /// Hand `message` to the Agent's frame, as the Tauri host's
    /// `postMessage` does (a checkpoint's Undo, a build's result); dropped
    /// while no frame is up, as there.
    pub fn post_frame(&self, message: Value, cx: &mut App) {
        self.post("agent:frame-message", message, cx);
    }

    /// The panel was brought forward (its tab chosen, ⌘⌥3).
    pub fn opened(&self, cx: &mut App) {
        self.post("agent:opened", Value::Null, cx);
    }

    /// The writer's workspace, as the host context is built from it
    /// (`useAgentContext`'s inputs). Unchanged, nothing is sent; a caret on
    /// the move is reported once it rests, as the Tauri host waits a frame.
    pub fn set_workspace(&mut self, workspace: Value, cx: &mut Context<Self>) {
        if workspace == self.workspace {
            self.workspace_report = None;
            return;
        }
        self.workspace_report = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WORKSPACE_SETTLE).await;
            this.update(cx, |this, cx| {
                this.workspace_report = None;
                if workspace != this.workspace {
                    this.workspace = workspace.clone();
                    this.post("agent:workspace", workspace, cx);
                }
            })
            .ok();
        }));
    }

    /// The Git workspace's view, and the turn it is pinned to.
    pub fn set_git(
        &mut self,
        view: &str,
        turn: Option<&TurnReview>,
        remote_url: Option<String>,
        cx: &mut App,
    ) {
        let git = json!({
            "view": view,
            "turnReview": turn.map(|turn| json!({
                "threadId": turn.thread_id,
                "turnId": turn.turn_id,
                "filePath": turn.file_path,
            })),
            "remoteUrl": remote_url,
        });
        if git == self.git {
            return;
        }
        self.git = git.clone();
        self.post("agent:git", git, cx);
    }

    /// One of the runtime's events, for the page's modules (`runtime.rs`).
    pub(super) fn runtime_event(&mut self, event: &str, payload: Value, cx: &mut App) {
        // The island holds it until the page listens; a hidden page hears it.
        self.post(
            "agent:runtime-event",
            json!({ "event": event, "payload": payload }),
            cx,
        );
    }

    /// Send the page everything it needs to show the surface.
    fn open_page(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        if root.is_none() && self.kind != SurfaceKind::Settings {
            return;
        }
        self.locale = lattice_i18n::locale();
        if !self.drawn && self.opening.is_none() {
            self.opening = Some(Instant::now());
        }
        let payload = json!({
            "surface": self.kind.name(),
            "projectRoot": root.as_ref().map(|root| root.to_string_lossy()),
            "agentRoot": self.agent_root.as_ref().map(|folder| folder.to_string_lossy()),
            "locale": self.locale.tag(),
            "visible": self.shown,
            "appearance": self.appearance,
            "git": self.git,
            "thread": self.thread,
            // Synara's Open link in menu, where the Browser panel is offered;
            // Settings' links always go to the default browser (`open_link`).
            "browserPanel": cfg!(target_os = "macos") && self.kind != SurfaceKind::Settings,
        });
        self.post("agent:open", payload, cx);
        if self.kind == SurfaceKind::Settings {
            self.post_settings_layout(cx);
            if !self.mcp_host.is_null() {
                self.post("agent:mcp-host", self.mcp_host.clone(), cx);
            }
        }
        if !self.workspace.is_null() {
            self.post("agent:workspace", self.workspace.clone(), cx);
        }
        if !self.overleaf.is_null() {
            self.post("agent:overleaf", self.overleaf.clone(), cx);
        }
        if !self.read_folders.told.is_null() {
            self.post("agent:read-folders", self.read_folders.told.clone(), cx);
        }
    }

    /// The pointer moved over the app outside the page: Synara's hover
    /// states, which WebKit leaves stuck when the pointer leaves for GPUI,
    /// let go (`lattice:host-pointer`).
    fn pointer_elsewhere(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let now = Instant::now();
        if self
            .last_pointer
            .is_some_and(|last| now.duration_since(last) < POINTER_THROTTLE)
        {
            return;
        }
        self.last_pointer = Some(now);
        self.post("agent:pointer", Value::Null, cx);
    }

    fn on_island(
        &mut self,
        _: &Entity<Island>,
        event: &IslandEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            IslandEvent::Ready => {
                self.drawn = false;
                self.open_page(cx);
                if self.kind == SurfaceKind::Agent {
                    self.retell_annotations(cx);
                }
            }
            IslandEvent::Hibernated => {
                self.drawn = false;
                cx.notify();
            }
            IslandEvent::Message { kind, payload } => self.on_message(kind, payload, cx),
            IslandEvent::Request { id, kind, payload } => {
                self.on_request(*id, kind, payload.clone(), window, cx)
            }
            IslandEvent::FileDrop(payload) => self.file_dragged(payload, cx),
            IslandEvent::Focus(_) | IslandEvent::PointerDown => {}
        }
    }

    fn on_message(&mut self, kind: &str, payload: &Value, cx: &mut Context<Self>) {
        match kind {
            "agent:drawn" => {
                self.drawn = true;
                self.opening = None;
                if let Some(island) = &self.island {
                    island.update(cx, |island, cx| island.reveal(cx));
                }
                cx.notify();
            }
            "island:notify" => crate::structured::show_page_notice(
                payload,
                self.island.as_ref().map(gpui::Entity::downgrade),
                cx,
            ),
            "agent:notify" => self.synara_notice(payload, cx),
            "agent:permission" => self.permission_reported(payload, cx),
            "agent:project-activity" => self.project_activity(payload, cx),
            // The Agent's checkpoints: the History panel's rows, and the
            // builds its turns' edits need (`shell/agent_checkpoints.rs`).
            "agent:history" => match super::checkpoints::parse_history(payload) {
                Some(History::Snapshot(snapshot)) => {
                    self.thread = Some(snapshot.active_thread_id.clone());
                    self.history = Some(snapshot.clone());
                    // The History panel shows the front project's.
                    if !self.is_away() {
                        cx.emit(SurfaceEvent::History(snapshot))
                    }
                }
                Some(History::Titles(titles)) => {
                    if let Some(history) = &mut self.history {
                        history.retitle(&titles);
                    }
                    if !self.is_away() {
                        cx.emit(SurfaceEvent::ThreadTitles(titles))
                    }
                }
                None => log::debug!("{}: malformed agent:history", self.kind.name()),
            },
            "agent:mcp-host-action" => match mcp_host_action(payload) {
                Some(action) => cx.emit(action),
                None => log::debug!("{}: malformed agent:mcp-host-action", self.kind.name()),
            },
            "agent:usage" => super::usage::set(payload, cx),
            "agent:permission-mode" => {
                if let Some(mode) = payload["mode"].as_str().and_then(PermissionMode::parse) {
                    set_permission_mode(mode, cx);
                }
            }
            _ => match surface_event(kind, payload) {
                Some(SurfaceEvent::MinimumWidth(width)) => {
                    // Measured in the page's pixels, which the zoom scales.
                    self.minimum_width = Some(width);
                    cx.emit(SurfaceEvent::MinimumWidth(width * self.font_zoom));
                }
                Some(SurfaceEvent::OpenLink { url, destination }) => {
                    self.open_link(url, destination, cx)
                }
                Some(event) => {
                    if let SurfaceEvent::Turn(presence) = &event {
                        self.turn_reported(presence.clone(), cx);
                    }
                    cx.emit(event)
                }
                None => log::debug!("{}: unhandled {kind}", self.kind.name()),
            },
        }
    }

    /// The Agent working or waiting keeps the page while hidden: its tool
    /// calls for the window and its approvals pass through the page.
    fn hold_page(&self, held: bool, cx: &mut Context<Self>) {
        if let Some(island) = &self.island {
            island.update(cx, |island, cx| island.hold_hibernation(held, cx));
        }
    }

    fn on_request(
        &mut self,
        id: u64,
        kind: &str,
        payload: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            "island:confirm" => self.confirm(id, &payload, cx),
            "tauri:invoke" => self.invoke(id, payload, window, cx),
            _ => match documents::document_request(id, kind, &payload) {
                Some(event) => cx.emit(event),
                None => self.respond(id, Err(format!("unknown request {kind}")), cx),
            },
        }
    }
}

impl Render for SynaraSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The interface language changed (settings redraw every window).
        if lattice_i18n::locale() != self.locale {
            self.locale = lattice_i18n::locale();
            let locale = self.locale.tag();
            self.post("agent:locale", json!({ "locale": locale }), cx);
        }
        let palette = cx.palette().clone();
        let failure: Option<SharedString> = self
            .unavailable
            .clone()
            .or_else(|| {
                self.island
                    .as_ref()
                    .and_then(|island| match island.read(cx).state() {
                        IslandState::Failed(error) => Some(error.clone()),
                        _ => None,
                    })
            })
            .map(Into::into);
        let placeholder = self.awaiting_page().filter(|_| failure.is_none());
        let this = cx.entity().downgrade();
        div()
            .id(("synara-surface", self.kind as usize))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(ground(self.kind)(&palette))
            .children(lattice_ui::parity::probe(match self.kind {
                SurfaceKind::Agent => "agent/surface",
                SurfaceKind::Git => "git/surface",
                SurfaceKind::Settings => "settings/providers",
            }))
            // The pointer over the rest of the window, for Synara's hovers.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let this = this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase.bubble() && !bounds.contains(&event.position) {
                                this.update(cx, |this, cx| this.pointer_elsewhere(cx)).ok();
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .when(
                self.root.is_some() || self.opens_without_project(),
                |this| this.children(self.island.clone()),
            )
            // After the island, whose ground would cover both: the panel the
            // Agent opens on until its page has drawn, and its failure.
            .when_some(placeholder, |this, since| {
                this.child(match self.kind {
                    SurfaceKind::Settings => {
                        skeleton::settings(since, window, self.settings_compact, cx)
                    }
                    _ => skeleton::agent(since, self.width.clone(), window, cx),
                })
            })
            .when_some(failure, |this, failure| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .px(px(24.))
                        .child(
                            div()
                                .text_role(TextRole::Caption, cx)
                                .text_color(palette.text)
                                .child(t!("The Agent couldn’t start")),
                        )
                        .child(
                            div()
                                .text_role(TextRole::Caption, cx)
                                .text_color(palette.text_secondary)
                                .text_center()
                                .child(failure),
                        ),
                )
            })
    }
}
