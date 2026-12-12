//! The Agent in the window (`crate::agent`): which project its surfaces
//! show, what it is told of the writer's workspace, the Git workspace's
//! view, and what it asks of the window, as the Tauri app's App wires
//! `useSynaraHost` (`src/app/use-agent-context.ts`, `use-tool-drawers.ts`).
//! Each project in the window keeps its own Agent page (`projects.rs`).

use std::collections::HashMap;

use gpui::{App, AppContext as _, Context, Entity, EntityId, Subscription, Window};
use serde_json::Value;

use super::Shell;
use crate::agent::{AgentPanel, GitPanel, SurfaceEvent, SynaraSurface, TurnReview};

mod projects;

pub(crate) use projects::ask_before_quitting;

/// The Agent in one window: its panel, the Git workspace's, Settings ›
/// Providers' page, and their state.
pub(crate) struct AgentWindow {
    pub panel: Entity<AgentPanel>,
    pub git: Entity<GitPanel>,
    pub settings: Entity<SynaraSurface>,
    /// The Agent pages of the window's projects, the panel's included
    /// (`projects.rs`).
    pub(super) projects: Vec<Entity<SynaraSurface>>,
    /// What each of those pages asks of the window, heard until the page
    /// leaves it: a page that moved to another window and came back would
    /// otherwise be heard twice here.
    pub(super) heard: HashMap<EntityId, Subscription>,
    /// The project a notice is bringing forward, whose Agent shows once it
    /// is in front; the next switch asked for drops it (`projects.rs`).
    forward: Option<std::path::PathBuf>,
    pub(super) state: AgentState,
}

impl AgentWindow {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let panel = crate::agent::agent_panel(window, cx);
        let first = panel.read(cx).surface().clone();
        Self {
            panel,
            git: crate::agent::git_panel(window, cx),
            settings: crate::agent::settings_surface(window, cx),
            projects: vec![first],
            heard: HashMap::new(),
            forward: None,
            state: AgentState::default(),
        }
    }

    /// The shell hears what both surfaces ask of the window.
    pub fn watch(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        let git = self.git.read(cx).surface().clone();
        hear(&git, window, cx).detach();
        let first = self.panel.read(cx).surface().clone();
        self.heard
            .insert(first.entity_id(), hear(&first, window, cx));
    }
}

/// The shell hearing what `surface` asks of the window.
pub(super) fn hear(
    surface: &Entity<SynaraSurface>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Subscription {
    cx.subscribe_in(surface, window, |this, surface, event, window, cx| {
        this.on_agent_event(surface, event, window, cx)
    })
}

/// The Agent's state in one window.
pub(super) struct AgentState {
    /// The Git workspace's view: `changes` or `pull-requests`.
    git_view: String,
    /// The turn the Git workspace is pinned to, while it is.
    turn_review: Option<TurnReview>,
    /// The project's remote, for the Git workspace's GitHub button.
    remote_url: Option<String>,
    /// What the Agent is told of the window (`agent_context.rs`).
    pub(super) context: super::agent_context::ContextState,
    /// The Agent panel's turn while one runs or waits (`agent_turn.rs`).
    pub(super) turn: super::agent_turn::TurnState,
    /// The Agent's checkpoints (`agent_checkpoints.rs`).
    pub(super) checkpoints: super::agent_checkpoints::CheckpointState,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            git_view: "changes".into(),
            turn_review: None,
            remote_url: None,
            context: Default::default(),
            turn: Default::default(),
            checkpoints: Default::default(),
        }
    }
}

impl Shell {
    pub(crate) fn agent_surface(&self, cx: &gpui::App) -> Entity<SynaraSurface> {
        self.agent.panel.read(cx).surface().clone()
    }

    fn git_surface(&self, cx: &gpui::App) -> Entity<SynaraSurface> {
        self.agent.git.read(cx).surface().clone()
    }

    /// The window shows the project at `root` now: the Agent panel shows
    /// that project's own page, kept from when it was last in front or new,
    /// and the Git workspace's and Settings' frames are that project's.
    pub(crate) fn agent_project(
        &mut self,
        root: Option<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agent.state = AgentState::default();
        let panel = self.agent.panel.clone();
        let switched = self.agent_surface(cx).read(cx).root() != root.as_deref();
        if switched {
            panel.update(cx, |panel, cx| panel.leave_project(cx));
            self.show_project_agent(root.as_deref(), window, cx);
        }
        let settings = self.agent.settings.clone();
        let agent_root = self.agent_folder(cx);
        for surface in [self.agent_surface(cx), self.git_surface(cx), settings] {
            let (root, agent_root) = (root.clone(), agent_root.clone());
            surface.update(cx, |surface, cx| surface.set_project(root, agent_root, cx));
        }
        if switched {
            panel.update(cx, |panel, cx| panel.restore_window(cx));
        }
        self.push_git_state(cx);
        self.push_agent_workspace(cx);
        self.push_agent_read_folders(cx);
        self.push_agent_checkpoints(cx);
        if switched {
            self.agent_came_back(window, cx);
        }
        if let Some(root) = root {
            let looked_up = root.clone();
            let remote = cx.background_spawn(async move {
                lattice_core::git::status(&looked_up)
                    .ok()
                    .and_then(|status| status.remote_url)
            });
            cx.spawn(async move |this, cx| {
                let remote_url = remote.await;
                this.update(cx, |this, cx| {
                    // Another project opened while this one's status ran.
                    if this.root(cx).as_deref() != Some(root.as_path()) {
                        return;
                    }
                    this.agent.state.remote_url = remote_url;
                    this.push_git_state(cx);
                })
                .ok();
            })
            .detach();
        }
    }

    /// The folder the Agent works in for the project shown
    /// (`lattice_core::project::agent_folder`).
    pub(crate) fn agent_folder(&self, cx: &gpui::App) -> Option<std::path::PathBuf> {
        self.project
            .as_ref()
            .map(|project| project.read(cx).agent_root())
    }

    /// The project's manifest changed: a new folder for the Agent (Settings ›
    /// Agent, or the parent folder's question) moves its page there.
    pub(crate) fn agent_folder_changed(&mut self, cx: &mut Context<Self>) {
        let surface = self.agent_surface(cx);
        let (root, agent_root) = (self.root(cx), self.agent_folder(cx));
        if surface.read(cx).agent_root() == agent_root.as_deref() {
            return;
        }
        surface.update(cx, |surface, cx| surface.set_project(root, agent_root, cx));
        self.push_agent_workspace(cx);
        self.push_agent_checkpoints(cx);
    }

    /// Tell the Agent's page which folders outside the project it may read.
    pub(crate) fn push_agent_read_folders(&mut self, cx: &mut Context<Self>) {
        let folders = self
            .project
            .as_ref()
            .map(|project| project.read(cx).read_folders().to_vec())
            .unwrap_or_default();
        self.agent_surface(cx)
            .update(cx, |surface, cx| surface.set_read_folders(&folders, cx));
    }

    /// The project's files changed on disk: the Agent's paper library reads
    /// the papers again when theirs did.
    pub(crate) fn agent_files_changed(&mut self, paths: Option<&[String]>, cx: &mut Context<Self>) {
        self.agent_surface(cx)
            .update(cx, |surface, cx| surface.files_changed(paths, cx));
    }

    /// Tell the Agent of the project's Overleaf link and its documents, for
    /// its view of the project's comments (`useEditorComments`'s
    /// `agentOptionsRef`: the threads are read through the link when asked).
    pub(crate) fn push_agent_overleaf(&mut self, cx: &mut Context<Self>) {
        let overleaf = {
            let bridge = self.overleaf.read(cx);
            let doc_paths: serde_json::Map<String, Value> = bridge
                .doc_paths()
                .map(|(id, path)| (id.to_string(), Value::String(path.to_string())))
                .collect();
            // Overleaf's comments ride the channel, which a project syncing
            // through git does not open.
            serde_json::json!({ "linked": bridge.collaborates(), "docPaths": doc_paths })
        };
        self.agent_surface(cx)
            .update(cx, |surface, cx| surface.set_overleaf(overleaf, cx));
    }

    fn push_git_state(&mut self, cx: &mut Context<Self>) {
        let view = self.agent.state.git_view.clone();
        let turn = self.agent.state.turn_review.clone();
        let remote = self.agent.state.remote_url.clone();
        self.git_surface(cx).update(cx, |surface, cx| {
            surface.set_git(&view, turn.as_ref(), remote, cx)
        });
    }

    /// The titlebar's Git button.
    pub(crate) fn git_button(&self, cx: &mut Context<Self>) -> lattice_ui::components::IconButton {
        use lattice_ui::{
            Icon,
            components::{IconButton, Surface},
        };
        IconButton::new("git", Icon::GIT)
            .animated(lattice_ui::animated_icon::ProductIcon::GitBranch)
            .surface(Surface::Titlebar)
            .tooltip(lattice_i18n::t!("Git status and commit"))
            .disabled(self.project.is_none())
            .on_click(cx.listener(|shell, _, window, cx| shell.open_git(None, window, cx)))
    }

    /// The Git workspace (the titlebar's Git button): its Changes view, or a
    /// turn's checkpoint diff, as a tool panel among the documents.
    pub(crate) fn open_git(
        &mut self,
        turn: Option<TurnReview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            return;
        }
        self.agent.state.turn_review = turn;
        self.push_git_state(cx);
        self.reveal_tool("git", window, cx);
    }

    pub(crate) fn on_agent_event(
        &mut self,
        surface: &Entity<SynaraSurface>,
        event: &SurfaceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *surface != self.agent_surface(cx) && *surface != self.git_surface(cx) {
            self.background_agent_event(surface, event, window, cx);
            return;
        }
        match event {
            SurfaceEvent::OpenPath(path) => {
                let Some(root) = self.root(cx) else { return };
                let target = root.join(path);
                // A folder has no editor: Synara posts it as it posts a file,
                // so the tree shows and selects it instead of the editor
                // refusing it as a binary file.
                if target.is_dir() {
                    self.show_view("project", false, window, cx);
                    let revealed = vec![path.trim_end_matches('/').to_string()];
                    self.file_tree
                        .update(cx, |tree, cx| tree.reveal_paths(revealed, cx));
                    return;
                }
                self.open_path(target, None, window, cx);
            }
            SurfaceEvent::OpenReview(turn) => self.open_git(turn.clone(), window, cx),
            SurfaceEvent::OpenProviderSettings(target) => {
                self.open_settings(Some(lattice_settings::SettingsTab::Agent), window, cx);
                if let Some(target) = target {
                    self.agent
                        .settings
                        .update(cx, |surface, cx| surface.reveal_setting(target, cx));
                }
            }
            SurfaceEvent::ClearSelection => self.agent_selection_taken(cx),
            SurfaceEvent::MinimumWidth(width) => {
                let size = super::views::agent_min_size(*width);
                self.engine_do(cx, |engine| engine.set_min_size("agent", size));
            }
            SurfaceEvent::GitView(view) => {
                self.agent.state.git_view = view.clone();
                self.agent.state.turn_review = None;
                self.push_git_state(cx);
            }
            SurfaceEvent::CloseGit => {
                self.engine_do(cx, |engine| engine.close("git"));
                self.focus_front(window, cx);
            }
            SurfaceEvent::DocumentTool {
                id,
                family,
                request,
            } => match super::agent_documents::ToolFamily::parse(family) {
                Some(family) => self.agent_document_tool(surface, *id, family, request, cx),
                None => surface.update(cx, |surface, cx| {
                    surface.answer(*id, Err(format!("unknown tool family {family}")), cx)
                }),
            },
            SurfaceEvent::AnnotationTool {
                id,
                annotation,
                answer,
            } => {
                self.sync_rounds(cx);
                let recorded = self.annotation_rounds().update(cx, |rounds, cx| {
                    rounds.record_tool(annotation, answer.clone(), None, cx)
                });
                surface.update(cx, |surface, cx| {
                    surface.answer(*id, recorded.map(|()| serde_json::Value::Null), cx)
                });
            }
            SurfaceEvent::CreateDocument {
                id,
                path,
                expires_at,
            } => self.agent_create_document(surface, *id, path.clone(), *expires_at, window, cx),
            SurfaceEvent::History(snapshot) => self.agent_history(snapshot.clone(), window, cx),
            SurfaceEvent::ThreadTitles(titles) => self.agent_thread_titles(titles, cx),
            SurfaceEvent::Turn(presence) => self.agent_turn(presence.clone(), cx),
            SurfaceEvent::TurnStarted => self.agent_turn_started(cx),
            SurfaceEvent::ReadFoldersChanged => {
                if let Some(project) = self.project.clone() {
                    project.update(cx, |project, cx| project.reload_read_folders(cx));
                }
            }
            SurfaceEvent::Light => cx.notify(),
            SurfaceEvent::BringForward => self.bring_agent_forward(surface, window, cx),
            SurfaceEvent::OpenLink { url, destination } => {
                self.open_agent_link(url, *destination, window, cx)
            }
        }
    }
}
