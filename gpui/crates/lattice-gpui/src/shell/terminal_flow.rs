//! The Terminal panel in the window (`terminal-window.ts`,
//! `close-focused-terminal.ts`): ⌃` and the Panels menu show or hide it, New
//! terminal opens another, closing the panel ends its shells (asking first
//! while a command runs), and the last shell exiting by itself closes it.
//! Hiding the panel, a layout reset or a workspace without it keeps the
//! shells for its return.

use std::path::PathBuf;

use gpui::{AppContext as _, Context, Entity, SharedString, Window};
use lattice_i18n::{join_list, t};

use super::Shell;
use crate::{
    confirm::Confirm,
    terminal::{TerminalPanel, TerminalPanelEvent},
};

/// How a project leaves the front of its window, which decides what the
/// question before it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leaving {
    /// Another project comes to the front: the shells and the build end,
    /// while the Agent's turn runs on behind the project's tab
    /// (`agent_flow/projects.rs`).
    Switch,
    /// The project's tab closes: its Agent page goes too.
    Close,
    /// The project moves to another window: the shells and the build end,
    /// as a switch's do, while its Agent page goes along with its turn
    /// running (`agent_flow/projects.rs`).
    Move,
}

/// The question before a project leaves, naming what still runs there.
pub(crate) fn leave_question(leaving: Leaving, name: &str, running: &[String]) -> Confirm {
    let list = join_list(running);
    let (title, body, confirm): (SharedString, SharedString, SharedString) = match leaving {
        Leaving::Switch => (
            t!("Switch away from “{name}”?", name = name).into(),
            t!(
                "Switching interrupts what is still running there: {list}.",
                list = list
            )
            .into(),
            t!("Switch project").into(),
        ),
        Leaving::Close => (
            t!("Close “{name}”?", name = name).into(),
            t!(
                "Closing interrupts what is still running there: {list}.",
                list = list
            )
            .into(),
            t!("Close project").into(),
        ),
        Leaving::Move => (
            t!("Move “{name}” to another window?", name = name).into(),
            t!(
                "Moving interrupts what is still running there: {list}.",
                list = list
            )
            .into(),
            t!("Move project").into(),
        ),
    };
    Confirm::new(title)
        .body(body)
        .confirm_label(confirm)
        .destructive()
}

impl Shell {
    /// The window's Terminal panel, heard from as its shells end.
    pub(super) fn new_terminal_panel(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalPanel> {
        let terminal = cx.new(TerminalPanel::new);
        cx.subscribe_in(&terminal, window, |this, _, event, window, cx| {
            this.on_terminal_event(event, window, cx)
        })
        .detach();
        terminal
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn terminal(&self) -> &Entity<TerminalPanel> {
        &self.terminal
    }

    /// Another project ends every shell of the last one. True when the
    /// project changed.
    pub(super) fn terminal_follows(&mut self, root: PathBuf, cx: &mut Context<Self>) -> bool {
        self.terminal
            .update(cx, |terminal, cx| terminal.set_project(Some(root), cx))
    }

    /// The project's layout restored: a Terminal it keeps on screen opens a
    /// terminal in the project, as one it brought on screen already did.
    pub(super) fn terminal_follows_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.open_if_empty(window, cx));
    }

    /// The keyboard is in `view`; the Terminal's own keyboard places (its
    /// tabs, find field and rename field) beside its screen count too, and
    /// so does a document's page beside its source (Split).
    pub(super) fn keyboard_in_view(&self, view: &str, window: &Window, cx: &gpui::App) -> bool {
        self.panel_of_view(view).is_some_and(|panel| {
            if panel.view().entity_id() == self.terminal.entity_id() {
                self.terminal.read(cx).holds_focus(window, cx)
            } else if let Ok(editor) = panel.view().downcast::<crate::editor_panel::EditorPanel>() {
                editor.read(cx).holds_focus(window, cx)
            } else {
                panel.focus_handle(cx).contains_focused(window, cx)
            }
        })
    }

    pub(super) fn on_terminal_event(
        &mut self,
        event: &TerminalPanelEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TerminalPanelEvent::RunsChanged(files) => {
                let files = files.clone();
                self.build_panel
                    .update(cx, |build, cx| build.set_running_files(files, cx));
            }
            // Nothing is left to ask about.
            TerminalPanelEvent::LastExited | TerminalPanelEvent::ClosePanel => {
                if self.document(cx).views.contains_key("terminal") {
                    self.workspace.update(cx, |workspace, cx| {
                        workspace.close(&["terminal".into()], cx)
                    });
                }
            }
        }
    }

    /// The panel's tab ×, its ⋯ menu's Close or a key asked to close `views`,
    /// the Terminal among them: its shells end with it, once the writer
    /// agrees to stop what still runs there (`closeAllTerminals`).
    pub(crate) fn close_with_terminal(&mut self, views: Vec<String>, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let closing = views.clone();
        let now = crate::terminal::TerminalPanel::confirm_stopping(
            &self.terminal,
            None,
            cx,
            move |_, cx| {
                let views = closing.clone();
                shell
                    .update(cx, |shell, cx| shell.end_terminals_and_close(&views, cx))
                    .ok();
            },
        );
        if now {
            self.end_terminals_and_close(&views, cx);
        }
    }

    fn end_terminals_and_close(&mut self, views: &[String], cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.end_all(cx));
        let views = views.to_vec();
        self.workspace
            .update(cx, |workspace, cx| workspace.close(&views, cx));
    }

    /// A switch to another project in this window ends the terminals'
    /// shells, so while a command runs in one it asks first, naming it and
    /// the build when one is under way (`confirmLeavingProject`); agreed, it
    /// goes on to `root`. True when it asked. Closing the project shown
    /// (`closing`) asks about its Agent's turn too.
    pub(super) fn ask_before_leaving(
        &mut self,
        root: PathBuf,
        closing: Option<PathBuf>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shell = cx.entity().downgrade();
        let leaving = if closing.is_some() && closing == self.root(cx) {
            Leaving::Close
        } else {
            Leaving::Switch
        };
        self.confirm_leaving(
            leaving,
            move |window, cx| {
                let (root, closing) = (root.clone(), closing.clone());
                shell
                    .update(cx, |shell, cx| shell.leave_now(root, closing, window, cx))
                    .ok();
            },
            |_| {},
            window,
            cx,
        )
    }

    /// While a build or a terminal command runs here, or, when the project
    /// closes, its Agent works or waits, ask before the shown project goes
    /// (`confirmLeavingProject`): `then` runs once agreed, in
    /// `window` whichever window the answer came from, `cancelled` when not.
    /// False, and nothing asked, when nothing runs: the caller goes on
    /// itself.
    pub(crate) fn confirm_leaving(
        &mut self,
        leaving: Leaving,
        then: impl Fn(&mut Window, &mut gpui::App) + 'static,
        cancelled: impl FnOnce(&mut gpui::App) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut running = self.running_in_front(cx);
        if leaving == Leaving::Close && self.agent_surface(cx).read(cx).light().busy() {
            running.push(t!("the agent’s turn").to_string());
        }
        if running.is_empty() {
            return false;
        }
        let name = self.project_name(cx);
        crate::confirm::ask(
            leave_question(leaving, &name, &running)
                .on_confirm(in_window(window, then))
                .on_cancel(cancelled),
            cx,
        );
        true
    }

    /// What runs for the shown project and ends once it leaves the window's
    /// front: the build, and each command running in a terminal.
    pub(crate) fn running_in_front(&self, cx: &gpui::App) -> Vec<String> {
        let commands = self.terminal.read(cx).running(None, cx);
        let mut running: Vec<String> = Vec::new();
        if self.build_task.is_some() {
            running.push(t!("the build").to_string());
        }
        for command in commands {
            let item = if command.is_empty() {
                t!("a command in the terminal").to_string()
            } else {
                t!("“{command}” in the terminal", command = command)
            };
            if !running.contains(&item) {
                running.push(item);
            }
        }
        running
    }

    /// ⌃`, the Panels menu and View ▸ Terminal.
    pub(super) fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        let shown = self.view_on_screen("terminal", cx);
        self.toggle_view("terminal", window, cx);
        if !shown {
            self.focus_terminal(window, cx);
        }
    }

    /// Another terminal, in the panel brought on screen.
    pub(super) fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        if !self.view_on_screen("terminal", cx) {
            self.show_view("terminal", true, window, cx);
        }
        // Opened first, the terminal is there when the panel, brought on
        // screen, looks for one to open.
        self.terminal
            .update(cx, |terminal, cx| terminal.open_terminal(window, cx));
        self.focus_terminal(window, cx);
    }

    /// The keyboard in the terminal in front once the panel is laid out.
    pub(super) fn focus_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let terminal = self.terminal.clone();
        window.defer(cx, move |window, cx| {
            let handle = gpui::Focusable::focus_handle(terminal.read(cx), cx);
            handle.focus(window, cx);
        });
    }
}

/// `then`, run in `window` whichever window the answer came from.
pub(crate) fn in_window(
    window: &Window,
    then: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
    let asking = window.window_handle();
    move |window: &mut Window, cx: &mut gpui::App| {
        if window.window_handle().window_id() == asking.window_id() {
            then(window, cx);
        } else {
            asking.update(cx, |_, window, cx| then(window, cx)).ok();
        }
    }
}
