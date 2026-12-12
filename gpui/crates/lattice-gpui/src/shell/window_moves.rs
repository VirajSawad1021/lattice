//! Moving projects between windows, either way and at any time: a project
//! to a window of its own or into another window, and every other window's
//! projects into this one (Merge All Windows). A project already open in
//! another window, opened again from the recent projects, comes forward
//! there, or moves here when asked for in this window, so no project is
//! open in two windows.
//!
//! A project moves with what it was doing: its Agent page goes along as it
//! is, a turn running on and its questions still waiting
//! (`agent_flow/projects.rs`). The shells and a build end, as a switch ends
//! them, so moving the project in front asks first while one runs, and so
//! does a merge while one runs in a window it closes. A window saves its
//! edits before it lets a project go; a save that fails keeps the project
//! where it was, with the save's notice. A project moved into a window
//! comes in front there (`project_tab_drag.rs`); a merge's projects come in
//! behind the one in front, in their windows' order.

use std::path::{Path, PathBuf};

use gpui::{AnyWindowHandle, App, Context, Entity, SharedString, WeakEntity, Window, WindowId};
use lattice_i18n::{join_list, t};

use super::{
    OpenProject, Shell,
    terminal_flow::{Leaving, in_window},
    windows::{self, Place, place_of},
};
use crate::agent::SynaraSurface;

/// Another window showing a project, named by the project in its front.
#[derive(Clone)]
pub(crate) struct ProjectWindow {
    pub handle: AnyWindowHandle,
    pub shell: WeakEntity<Shell>,
    pub name: SharedString,
    /// The project in its front, which the palette's command names it by.
    pub front: PathBuf,
}

/// What a window hands over with a project it lets go: the project, and its
/// Agent page when it has one.
type Handed = (OpenProject, Option<Entity<SynaraSurface>>);

/// The windows other than `own` that show a project, front to back.
pub(crate) fn other_project_windows(own: WindowId, cx: &App) -> Vec<ProjectWindow> {
    // The platform's order, then any window it leaves out (AppKit's
    // `orderedWindows` may omit a minimized one), so none is missed.
    let mut stack = cx.window_stack().unwrap_or_default();
    for handle in cx.windows() {
        if !stack
            .iter()
            .any(|kept| kept.window_id() == handle.window_id())
        {
            stack.push(handle);
        }
    }
    stack
        .into_iter()
        .filter(|handle| handle.window_id() != own)
        .filter_map(|handle| {
            let shell = windows::shell_of(handle, cx)?;
            let read = shell.read(cx);
            let front = read.root(cx)?;
            Some(ProjectWindow {
                handle,
                name: read.project_name(cx),
                shell: shell.downgrade(),
                front,
            })
        })
        .collect()
}

/// The window other than `except` that holds `root` among its tabs, in
/// front or behind: its handle, its shell and the tab's folder as it holds
/// it.
pub(crate) fn window_holding(
    root: &Path,
    except: WindowId,
    cx: &App,
) -> Option<(AnyWindowHandle, Entity<Shell>, PathBuf)> {
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    cx.windows()
        .into_iter()
        .filter(|handle| handle.window_id() != except)
        .find_map(|handle| {
            let shell = windows::shell_of(handle, cx)?;
            let held = shell
                .read(cx)
                .projects
                .iter()
                .find(|open| open.root == root || open.root == canonical)
                .map(|open| open.root.clone())?;
            Some((handle, shell, held))
        })
}

/// A new window for `root`, a step down from `from`, taking the project's
/// Agent page when it brought one. The page is taken once the update this
/// runs in is over: moving it releases its place in the window it leaves,
/// which may be the one being updated. That is still before the new window
/// shows the project, which waits for lattice-core to open it.
fn new_window_with(
    root: PathBuf,
    from: Option<Place>,
    agent: Option<Entity<SynaraSurface>>,
    cx: &mut App,
) {
    let Some((handle, shell)) = windows::open_new_window(Some(root), from, cx) else {
        return;
    };
    let Some(agent) = agent else {
        return;
    };
    cx.defer(move |cx| {
        handle
            .update(cx, |_, window, cx| {
                shell.update(cx, |shell, cx| shell.adopt_project_agent(agent, window, cx))
            })
            .ok();
    });
}

impl Shell {
    /// This window's id, which tells its shell apart from the others'.
    pub(crate) fn own_window(&self, cx: &App) -> WindowId {
        self.agent.panel.read(cx).home().window_id()
    }

    /// The other windows showing a project, front to back.
    pub(crate) fn other_windows(&self, cx: &App) -> Vec<ProjectWindow> {
        other_project_windows(self.own_window(cx), cx)
    }

    /// The project in front to a window of its own (Window › Move Project
    /// to New Window, and the palette's).
    pub(crate) fn open_in_new_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(root) = self.root(cx) {
            self.move_project_to_window(root, window, cx);
        }
    }

    /// `root` given a window of its own, out of this one, once its edits
    /// are saved when it is in front. Moving the project in front asks
    /// first while a build or a terminal command runs in it and the window
    /// holds another project; alone in the window, the window closes as the
    /// new one opens.
    pub(crate) fn move_project_to_window(
        &mut self,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay_writing(cx) || !self.projects.iter().any(|open| open.root == root) {
            return;
        }
        let front = self.root(cx).as_ref() == Some(&root);
        let shell = cx.entity().downgrade();
        let moving = root.clone();
        let go = move |window: &mut Window, cx: &mut App| {
            shell
                .update(cx, |shell, cx| {
                    shell.move_to_new_window_now(moving.clone(), window, cx)
                })
                .ok();
        };
        if front
            && self.projects.len() > 1
            && self.confirm_leaving(Leaving::Move, go, |_| {}, window, cx)
        {
            return;
        }
        self.move_to_new_window_now(root, window, cx);
    }

    fn move_to_new_window_now(
        &mut self,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay_writing(cx) {
            return;
        }
        let saved = if self.root(cx).as_ref() == Some(&root) {
            self.save_layout(cx);
            self.save_before_leaving(cx)
        } else {
            None
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Some(saved) = saved
                && !saved.await
            {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                if this.overlay_writing(cx) || !this.projects.iter().any(|open| open.root == root) {
                    return;
                }
                let from = place_of(window, cx);
                let agent = this.release_project_agent(&root, window, cx);
                if this.root(cx).as_ref() == Some(&root) {
                    match this.neighbour_of(&root) {
                        // Already saved: `leave_now` finds nothing to save.
                        Some(next) => this.leave_now(next, Some(root.clone()), window, cx),
                        None => window.remove_window(),
                    }
                } else {
                    this.drop_project_tab(&root, cx);
                }
                new_window_with(root, Some(from), agent, cx);
            })
            .ok();
        })
        .detach();
    }

    /// `root` into the window of `to`, in front at the end of its tabs, as
    /// a tab dragged there goes (`project_tab_drag.rs`).
    pub(crate) fn move_project_into(
        &mut self,
        root: PathBuf,
        to: &ProjectWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(peer) = to.shell.upgrade() else {
            return;
        };
        if self.overlay_writing(cx) || !self.projects.iter().any(|open| open.root == root) {
            return;
        }
        self.send_project_tab(root, to.handle, peer, None, window, cx);
    }

    /// The project in front into the window whose front shows `beside`
    /// (the project menu's and the palette's Move to Window).
    pub(crate) fn move_front_beside(
        &mut self,
        beside: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root(cx) else {
            return;
        };
        if let Some(to) = self
            .other_windows(cx)
            .into_iter()
            .find(|other| other.front == beside)
        {
            self.move_project_into(root, &to, window, cx);
        }
    }

    /// A recent project opened again while another window holds it: asked
    /// for here (this window showing a project), it moves here, in front;
    /// else it comes forward in its window. False when no other window
    /// holds it.
    pub(crate) fn reveal_open_elsewhere(
        &mut self,
        root: &Path,
        here: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((handle, shell, held)) = window_holding(root, self.own_window(cx), cx) else {
            return false;
        };
        if here && self.project.is_some() {
            let (to, peer) = (window.window_handle(), cx.entity());
            handle
                .update(cx, |_, window, cx| {
                    shell.update(cx, |shell, cx| {
                        shell.send_project_tab(held, to, peer, None, window, cx)
                    })
                })
                .ok();
        } else {
            handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    shell.update(cx, |shell, cx| shell.switch_project(held, window, cx))
                })
                .ok();
        }
        true
    }

    /// Merge All Windows: every other window's projects come here, behind
    /// the one in front, each with its Agent page, and those windows close.
    /// Asked first while a build or a terminal command runs in one of them.
    pub(crate) fn merge_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay_writing(cx) || self.project.is_none() {
            return;
        }
        let others = self.other_windows(cx);
        if others.is_empty() {
            return;
        }
        let running: Vec<String> = others
            .iter()
            .filter(|other| {
                other
                    .shell
                    .upgrade()
                    .is_some_and(|shell| !shell.read(cx).running_in_front(cx).is_empty())
            })
            .map(|other| format!("“{}”", other.name))
            .collect();
        if running.is_empty() {
            self.merge_windows_now(window, cx);
            return;
        }
        let shell = cx.entity().downgrade();
        let merge = move |window: &mut Window, cx: &mut App| {
            shell
                .update(cx, |shell, cx| shell.merge_windows_now(window, cx))
                .ok();
        };
        crate::confirm::ask(
            crate::confirm::Confirm::new(t!("Merge all windows into this one?"))
                .body(t!(
                    "Merging closes the other windows, which interrupts what is still running in {list}.",
                    list = join_list(&running)
                ))
                .confirm_label(t!("Merge windows"))
                .destructive()
                .on_confirm(in_window(window, merge)),
            cx,
        );
    }

    /// Each other window saves its edits, then hands its projects over and
    /// closes; one whose save fails stays, with the save's notice.
    fn merge_windows_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay_writing(cx) || !self.takes_project_drops(cx) {
            return;
        }
        let leaving: Vec<_> = self
            .other_windows(cx)
            .into_iter()
            .filter_map(|other| {
                let shell = other.shell.upgrade()?;
                let saved = shell.update(cx, |shell, cx| {
                    shell.save_layout(cx);
                    shell.save_before_leaving(cx)
                });
                Some((other, saved))
            })
            .collect();
        self.project_move_started(cx);
        cx.spawn_in(window, async move |this, cx| {
            for (other, saved) in leaving {
                if let Some(saved) = saved
                    && !saved.await
                {
                    continue;
                }
                let handed = other
                    .handle
                    .update(cx, |_, window, cx| {
                        other
                            .shell
                            .update(cx, |shell, cx| shell.hand_over_projects(window, cx))
                            .ok()
                            .flatten()
                    })
                    .ok()
                    .flatten();
                if let Some(handed) = handed {
                    this.update_in(cx, |this, window, cx| {
                        this.take_projects(handed, window, cx)
                    })
                    .ok();
                }
            }
            this.update(cx, |this, cx| this.project_move_ended(cx)).ok();
            cx.update(|_, cx| super::menus::refresh(cx)).ok();
        })
        .detach();
    }

    /// This window's projects leave for another, each with its Agent page,
    /// and the window closes. None, and nothing handed, while a sheet still
    /// writes to its project or a tab is moving.
    fn hand_over_projects(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Handed>> {
        if self.overlay_writing(cx) || !self.takes_project_drops(cx) {
            return None;
        }
        let projects = std::mem::take(&mut self.projects);
        let handed = projects
            .into_iter()
            .map(|open| {
                let agent = self.release_project_agent(&open.root, window, cx);
                (open, agent)
            })
            .collect();
        window.remove_window();
        Some(handed)
    }

    /// Projects handed over by a window that closes: each joins this
    /// window's tabs, behind the one in front, its Agent page with it,
    /// in the background as a tab left behind is.
    fn take_projects(&mut self, handed: Vec<Handed>, window: &mut Window, cx: &mut Context<Self>) {
        for (open, agent) in handed {
            if self.projects.iter().any(|kept| kept.root == open.root) {
                continue;
            }
            if let Some(agent) = agent {
                self.adopt_project_agent(agent.clone(), window, cx);
                let name = open.name.clone();
                agent.update(cx, |agent, cx| agent.go_away(name, cx));
            }
            self.projects.push(open);
        }
        super::menus::follow_front(cx);
        cx.notify();
    }
}
