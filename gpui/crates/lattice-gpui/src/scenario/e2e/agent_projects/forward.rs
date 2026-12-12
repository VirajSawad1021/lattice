//! An Agent's notices around the window's tabs, for `agent_projects`
//! (`agent/surface/notices.rs`, `shell/agent_flow/projects.rs`):
//!
//! - a notice shown while its project was in front, answered once the
//!   project is behind another tab, brings the project forward;
//! - a notice's bring-forward whose switch the writer cancelled is dropped,
//!   so opening that project later leaves its Agent as its layout has it;
//! - closing a background project's tab takes its Agent's notices down.

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use serde_json::json;

use super::{activity, post, turn};
use crate::{
    agent::{AgentLight, SurfaceEvent, SynaraSurface},
    scenario::Run,
};

/// The window's two projects and their Agent pages, the first in front.
pub(super) struct Tabs<'a> {
    pub(super) first: &'a PathBuf,
    pub(super) other: &'a PathBuf,
    pub(super) first_agent: &'a Entity<SynaraSurface>,
    pub(super) other_agent: &'a Entity<SynaraSurface>,
}

/// One of Synara's notifications with a button, as its frame sends it.
fn notice(id: &str, title: &str) -> String {
    post(
        "agent:notify",
        &json!({ "id": id, "level": "success", "title": title, "primaryActionLabel": "Open" }),
    )
}

impl Run {
    pub(super) async fn agent_notice_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut super::super::Steps,
        tabs: &Tabs<'_>,
    ) -> Result<()> {
        self.notice_shown_in_front(cx, steps, tabs).await?;
        self.forward_cancelled(cx, steps, tabs).await?;
        self.closed_tab_notices(cx, steps, tabs).await?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        Ok(())
    }

    /// Switch the window to `root`; true once it is in front.
    async fn tab_in_front(&self, cx: &mut AsyncApp, root: &PathBuf) -> Result<bool> {
        self.with_window(cx, {
            let root = root.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.switch_project(root, window, cx))
            }
        })?;
        Ok(self
            .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                shell.read(cx).root(cx).as_ref() == Some(root)
            })
            .await)
    }

    fn agent_shown(&self, cx: &mut AsyncApp) -> bool {
        cx.update(|cx| self.shell.read(cx).view_on_screen("agent", cx))
    }

    async fn notice_up(&self, cx: &mut AsyncApp, title: &str) -> bool {
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            let stack = crate::notices::install(cx);
            stack.read(cx).titles().iter().any(|shown| shown == title)
        })
        .await
    }

    async fn notice_shown_in_front(
        &self,
        cx: &mut AsyncApp,
        steps: &mut super::super::Steps,
        tabs: &Tabs<'_>,
    ) -> Result<()> {
        let Some(page) = cx.update(|cx| tabs.first_agent.read(cx).island().cloned()) else {
            return Ok(());
        };
        let title = "Shorten the abstract";
        self.evaluate(cx, &page, &notice("e2e-front-notice", title))
            .await;
        let shown = self.notice_up(cx, title).await;
        let behind = self.tab_in_front(cx, tabs.other).await?;
        let build_done = self.build_done(cx).await;
        let answered = self.with_window(cx, |_, window, cx| {
            crate::notices::install(cx)
                .update(cx, |stack, cx| stack.answer(title, "Open", window, cx))
        })?;
        let forward = self
            .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                let shell = shell.read(cx);
                shell.root(cx).as_ref() == Some(tabs.first)
                    && shell.agent_surface(cx) == *tabs.first_agent
                    && shell.view_on_screen("agent", cx)
            })
            .await;
        steps.check(
            "a notice the Agent showed while its project was in front, answered once the project is behind another tab, brings the project forward with the Agent shown",
            shown && behind && answered && forward,
            json!({ "shown": shown, "behind": behind, "build_done": build_done, "answered": answered, "forward": forward }),
        );
        Ok(())
    }

    async fn forward_cancelled(
        &self,
        cx: &mut AsyncApp,
        steps: &mut super::super::Steps,
        tabs: &Tabs<'_>,
    ) -> Result<()> {
        // The first project's layout keeps its Agent hidden.
        let first = self.tab_in_front(cx, tabs.first).await?;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.hide_view("agent", cx))
        })?;
        let hidden = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                !shell.read(cx).view_on_screen("agent", cx)
            })
            .await;
        let behind = self.tab_in_front(cx, tabs.other).await?;
        // A build runs in front, so the switch the notice asks for asks
        // first (`confirmLeavingProject`); the writer cancels it.
        let (building, settled) = self.with_window(cx, |shell, window, cx| {
            let started = shell.update(cx, |shell, cx| {
                let settled = shell.build_and_settle(window, cx);
                (shell.building(), settled)
            });
            tabs.first_agent
                .update(cx, |_, cx| cx.emit(SurfaceEvent::BringForward));
            started
        })?;
        let question = cx.update(|cx| {
            let host = crate::confirm::install(cx);
            let question = host.read(cx).question().map(|title| title.to_string());
            host.update(cx, |host, cx| host.dismiss(cx));
            question
        });
        settled.await;
        let stayed = cx.update(|cx| self.shell.read(cx).root(cx).as_ref() == Some(tabs.other));
        let opened = self.tab_in_front(cx, tabs.first).await?;
        self.pause(cx, Duration::from_millis(300)).await;
        let agent = self.agent_shown(cx);
        steps.check(
            "a notice's bring-forward whose switch the writer cancelled is dropped: opening that project later from its tab leaves its Agent hidden, as its layout has it",
            first
                && hidden
                && behind
                && building
                && question.as_deref().is_some_and(|title| title.starts_with("Switch away"))
                && stayed
                && opened
                && !agent,
            json!({ "first": first, "hidden": hidden, "behind": behind, "building": building, "question": question, "stayed": stayed, "opened": opened, "agent": agent }),
        );
        Ok(())
    }

    async fn closed_tab_notices(
        &self,
        cx: &mut AsyncApp,
        steps: &mut super::super::Steps,
        tabs: &Tabs<'_>,
    ) -> Result<()> {
        let Some(page) = cx.update(|cx| tabs.other_agent.read(cx).island().cloned()) else {
            return Ok(());
        };
        // The other project's Agent works, so its page stays behind the
        // first project's tab; its Agent is shown, so its page is built.
        let shown = self.tab_in_front(cx, tabs.other).await?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        let ready = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                page.read(cx).is_ready()
            })
            .await;
        self.evaluate(cx, &page, &turn(Some("running"))).await;
        self.evaluate(cx, &page, &activity(true, false, false))
            .await;
        let working = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).agent_light(tabs.other, cx) == AgentLight::Working
            })
            .await;
        let behind = self.tab_in_front(cx, tabs.first).await?;
        let name = cx.update(|cx| {
            self.shell
                .read(cx)
                .projects
                .iter()
                .find(|open| open.root == *tabs.other)
                .map(|open| open.name.to_string())
                .unwrap_or_default()
        });
        let title = format!("{name}: Check the citations");
        self.evaluate(
            cx,
            &page,
            &notice("e2e-closed-tab-notice", "Check the citations"),
        )
        .await;
        let up = self.notice_up(cx, &title).await;
        // Idle again, so closing its tab asks nothing.
        self.evaluate(cx, &page, &turn(None)).await;
        self.evaluate(cx, &page, &activity(false, false, false))
            .await;
        let idle = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).agent_light(tabs.other, cx) == AgentLight::Idle
            })
            .await;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.close_project(tabs.other, window, cx))
        })?;
        let closed = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).projects.len() == 1
            })
            .await;
        let titles: Vec<String> = cx.update(|cx| {
            let stack = crate::notices::install(cx);
            stack
                .read(cx)
                .titles()
                .iter()
                .map(ToString::to_string)
                .collect()
        });
        steps.check(
            "closing a background project's tab takes its Agent's notices down with its page",
            shown
                && ready
                && working
                && behind
                && up
                && idle
                && closed
                && !titles.contains(&title),
            json!({ "shown": shown, "behind": behind, "ready": ready, "working": working, "up": up, "idle": idle, "closed": closed, "titles": titles }),
        );
        Ok(())
    }
}
