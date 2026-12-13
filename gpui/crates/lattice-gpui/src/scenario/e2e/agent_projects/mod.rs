//! Each project's Agent in one window (`shell/agent_flow/projects.rs`,
//! `agent/surface/away.rs`, `titlebar/agent_light.rs`), the native app's
//! answer to lattice#1090, driven through the Agent pages as Synara's frame
//! would drive them (`agent:turn`, `agent:project-activity`, `agent:notify`,
//! `island:confirm`), so no Synara runtime is needed:
//!
//! - switching projects mid-turn asks nothing; each project has its own
//!   Agent page, and the one left keeps running past the hibernation delay;
//! - the background project's tab shows the working light, which breathes,
//!   and stays still under reduced motion; then the waiting light;
//! - its checkpoints stay out of the front project's History, and its
//!   canvas and create-document calls are refused, naming it;
//! - closing its tab, closing the window and quitting each ask first while
//!   it works (moving it to another window takes its page along, as the
//!   `project_tab_drag` e2e checks);
//! - its approval notice names it; its confirmations and its question about
//!   a folder outside the project wait, each announced, and answering the
//!   notice brings it forward with the Agent and the same page, where they
//!   are asked one at a time (`questions.rs`);
//! - a turn finishing behind another tab leaves the unread dot, which stays
//!   once its idle page is put away;
//! - a notice shown in front brings its project forward when answered from
//!   behind another tab, a bring-forward the writer cancelled is dropped,
//!   and closing a tab takes its Agent's notices down (`forward.rs`).
//!
//! With `LATTICE_E2E_SHOTS` set it saves the window, light and dark, with
//! each light up (`agent-projects-working`, `-waiting`, `-unread`) and with
//! the background project's approval notice (`agent-projects-notice`).

#![cfg(target_os = "macos")]

mod forward;
mod questions;
mod shots;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};
use gpui::AsyncApp;
use lattice_webview::IslandState;
use serde_json::{Value, json};

use super::Steps;
use crate::{agent::AgentLight, scenario::Run};
use shots::page_facts;

/// A checkpoint of the background project's thread, as Synara reports it.
fn checkpoint(thread: &str) -> Value {
    json!({
        "type": "lattice:project-history",
        "activeThreadId": thread,
        "entries": [{
            "id": "e2e-background-checkpoint",
            "label": "Revise main.tex",
            "timestamp": "2026-12-10T10:00:00.000Z",
            "threadId": thread,
            "threadTitle": "Tighten the related work",
            "turnId": "turn-e2e-background",
            "turnCount": 1,
            "checkpointRef": "refs/lattice/checkpoints/e2e-background-checkpoint",
            "files": [{ "path": "main.tex", "kind": "modified", "additions": 3, "deletions": 1 }],
        }],
    })
}

/// `kind` with `payload`, posted by the page as its frame's report.
fn post(kind: &str, payload: &Value) -> String {
    format!("(() => {{ window.latticeHost.post('{kind}', {payload}); return 'true'; }})()")
}

/// Synara's report of the project's conversations.
fn activity(running: bool, waiting: bool, unread: bool) -> String {
    post(
        "agent:project-activity",
        &json!({ "running": running, "waiting": waiting, "completedUnread": unread }),
    )
}

/// The panel's turn: `running`, `waiting`, or none.
fn turn(state: Option<&str>) -> String {
    let presence = state.map_or(
        Value::Null,
        |state| json!({ "state": state, "threadId": "e2e-background", "decks": [] }),
    );
    post("agent:turn", &json!({ "presence": presence }))
}

impl Run {
    async fn agent_projects(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let first = cx
            .update(|cx| self.shell.read(cx).root(cx))
            .context("the run's project is open")?;
        let other = std::env::temp_dir().join(format!(
            "lattice-gpui-agent-projects-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&other)?;
        std::fs::write(
            other.join("main.tex"),
            "\\documentclass{article}\n\\begin{document}\nGrant.\n\\end{document}\n",
        )?;
        let other = other.canonicalize()?;
        cx.update(|cx| lattice_webview::set_hibernate_after(Some(Duration::from_millis(1500)), cx));
        let result = self.agent_projects_steps(cx, steps, &first, &other).await;

        cx.update(|cx| {
            cx.set_reduce_motion(false);
            lattice_webview::set_hibernate_after(None, cx);
            crate::confirm::install(cx).update(cx, |host, cx| host.dismiss(cx));
            crate::notices::install(cx).update(cx, |stack, cx| stack.clear(cx));
        });
        // The steps after these find the project alone in its window, its
        // Agent idle.
        if let Some(surface) = cx.update(|cx| self.shell.read(cx).project_agent(&first, cx))
            && let Some(island) = cx.update(|cx| surface.read(cx).island().cloned())
        {
            self.evaluate(cx, &island, &turn(None)).await;
            self.evaluate(cx, &island, &activity(false, false, false))
                .await;
        }
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.switch_project(first.clone(), window, cx);
            })
        })?;
        self.wait_for(cx, Duration::from_secs(8), |shell, cx| {
            shell.read(cx).root(cx).as_ref() == Some(&first)
        })
        .await;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.close_project(&other, window, cx))
        })?;
        self.flushed(cx).await;
        std::fs::remove_dir_all(&other).ok();
        result
    }

    async fn agent_projects_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        first: &PathBuf,
        other: &PathBuf,
    ) -> Result<()> {
        // The run's project, its Agent shown and its turn running.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        let first_agent = cx.update(|cx| self.shell.read(cx).agent_surface(cx));
        let Some(first_page) = cx.update(|cx| first_agent.read(cx).island().cloned()) else {
            steps.check(
                "the Agent panel hosts the Agent island",
                false,
                json!({ "reason": "no island: the island pages are not built" }),
            );
            return Ok(());
        };
        self.wait_for(cx, Duration::from_secs(20), |_, cx| {
            first_agent.read(cx).is_drawn()
        })
        .await;
        let name = cx.update(|cx| {
            self.shell
                .read(cx)
                .projects
                .iter()
                .find(|open| open.root == *first)
                .map(|open| open.name.to_string())
                .unwrap_or_default()
        });
        self.evaluate(cx, &first_page, &turn(Some("running"))).await;
        self.evaluate(cx, &first_page, &activity(true, false, false))
            .await;
        let working = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).agent_light(first, cx) == AgentLight::Working
            })
            .await;
        // Counts kept since the page first loaded: earlier modules may have
        // hibernated and rebuilt it, so the steps compare against these.
        let (builds, hibernations) = cx.update(|cx| {
            let stats = first_page.read(cx).stats();
            (stats.builds, stats.hibernations)
        });

        // Another project, while the turn runs.
        let build_done = self.build_done(cx).await;
        // The question shown, if any: one already up before the switch is
        // another step's, left open.
        let question = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                crate::confirm::is_pending(cx)
                    .then(|| crate::confirm::install(cx).read(cx).question())
                    .flatten()
                    .map(|title| title.to_string())
            })
        };
        let before = question(cx);
        self.with_window(cx, {
            let other = other.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.open_project(other, window, cx))
            }
        })?;
        let asked = cx.update(|cx| crate::confirm::is_pending(cx));
        let question = question(cx);
        let switched = self
            .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                shell.read(cx).root(cx).as_ref() == Some(other)
            })
            .await;
        let (front, second_agent) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            (shell.agent_surface(cx), shell.project_agent(other, cx))
        });
        let roots = cx.update(|cx| {
            (
                first_agent.read(cx).root().map(Path::to_path_buf),
                second_agent
                    .as_ref()
                    .and_then(|surface| surface.read(cx).root().map(Path::to_path_buf)),
            )
        });
        steps.check(
            "switching projects while the Agent's turn runs asks nothing, and the project in front shows its own Agent page",
            working
                && !asked
                && switched
                && second_agent.as_ref() == Some(&front)
                && front != first_agent
                && roots == (Some(first.clone()), Some(other.clone())),
            json!({ "working": working, "asked": asked, "question": question, "before": before,
                "switched": switched, "roots": format!("{roots:?}"), "build_done": build_done }),
        );
        let Some(second_agent) = second_agent else {
            return Ok(());
        };

        // Past the hibernation delay, behind the other tab.
        self.real_time(
            cx,
            Duration::from_millis(2500),
            "hibernation delay must not fire",
        )
        .await;
        let page = |cx: &mut AsyncApp| page_facts(&first_agent, &first_page, cx);
        let kept = page(cx);
        steps.check(
            "the project left keeps its Agent page past the hibernation delay while its turn runs, hidden and never rebuilt",
            kept["state"] == "Ready"
                && kept["hibernations"] == hibernations
                && kept["builds"] == builds
                && kept["visible"] == false
                && kept["away"] == true,
            kept,
        );

        let lights = |run: &Run, cx: &mut AsyncApp| {
            cx.update(|cx| {
                let shell = run.shell.read(cx);
                (shell.agent_light(first, cx), shell.agent_light(other, cx))
            })
        };
        let lit = lights(self, cx);
        steps.check(
            "the background project's tab shows its Agent working, and the front project's tab, whose Agent is idle, shows nothing",
            lit == (AgentLight::Working, AgentLight::Idle),
            json!({ "lights": format!("{lit:?}") }),
        );
        self.projects_shot(cx, "agent-projects-working").await;
        self.light_motion(cx, steps, first).await?;

        // What the background Agent asks of the window.
        self.evaluate(
            cx,
            &first_page,
            &post("agent:history", &checkpoint("e2e-background")),
        )
        .await;
        self.real_time(
            cx,
            Duration::from_millis(300),
            "background checkpoints must not appear",
        )
        .await;
        let history = cx.update(|cx| self.shell.read(cx).history.clone());
        let rows = cx.update(|cx| history.read(cx).agent_checkpoint_rows());
        steps.check(
            "the background Agent's checkpoints stay out of the front project's History",
            !rows.iter().any(|(id, _)| id == "e2e-background-checkpoint"),
            json!({ "rows": format!("{rows:?}") }),
        );
        let refused = |answer: &Value| {
            answer["error"]
                .as_str()
                .is_some_and(|message| message.contains(&format!("“{name}”")))
        };
        let canvas = self
            .agent_call(
                cx,
                &first_page,
                "window.latticeHost.request('agent:document-tool', { family: 'canvas', \
                 request: { type: 'synara:canvas-tool-request', version: 1, id: 'e2e-background', \
                 action: 'list', args: { limit: 20 }, expiresAt: Date.now() + 20000 } })",
                Duration::from_secs(5),
            )
            .await;
        let created = self
            .agent_call(
                cx,
                &first_page,
                "window.latticeHost.request('agent:create-document', { path: 'e2e-background.excalidraw', \
                 documentType: 'board', expiresAt: Date.now() + 30000 })",
                Duration::from_secs(5),
            )
            .await;
        let sheet = self
            .agent_call(
                cx,
                &first_page,
                "window.latticeHost.request('agent:document-tool', { family: 'spreadsheet', \
                 request: { type: 'synara:spreadsheet-tool-request', version: 1, id: 'e2e-background-sheet', \
                 action: 'read', args: { path: 'data.csv' }, expiresAt: Date.now() + 20000 } })",
                Duration::from_secs(5),
            )
            .await;
        steps.check(
            "the background Agent's canvas and create-document calls are refused, naming its project, and a sheet call runs in its own page on its own project",
            refused(&canvas)
                && refused(&created)
                && !first.join("e2e-background.excalidraw").exists()
                && !other.join("e2e-background.excalidraw").exists()
                && sheet["ok"]["local"] == true,
            json!({ "canvas": canvas, "created": created, "sheet": sheet }),
        );

        // Ending its page asks first while it works. An idle Agent would let
        // each go ahead and take the run's window with it.
        if !lights(self, cx).0.busy() {
            steps.check(
                "closing the background project's tab, closing the window and quitting each ask first while its Agent works, and cancelling keeps it",
                false,
                json!({ "reason": "the background Agent is not working" }),
            );
            return Ok(());
        }
        let close_tab = self.answered_question(cx, |shell, window, cx| {
            shell.close_project(first, window, cx)
        })?;
        let close_window =
            self.answered_question(cx, |shell, window, cx| shell.close_window(window, cx))?;
        let quit = cx.update(|cx| {
            let asked = crate::shell::menus::ask_before_quitting(cx);
            let question = crate::confirm::install(cx)
                .read(cx)
                .question()
                .map(|title| title.to_string());
            crate::confirm::install(cx).update(cx, |host, cx| host.dismiss(cx));
            asked.then_some(question).flatten()
        });
        let stayed = cx.update(|cx| {
            let shell = self.shell.read(cx);
            shell.projects.len() == 2 && shell.project_agent(first, cx).is_some()
        });
        steps.check(
            "closing the background project's tab, closing the window and quitting each ask first while its Agent works, and cancelling keeps it",
            close_tab.as_deref() == Some(format!("Close “{name}”?").as_str())
                && close_window.as_deref() == Some("Close this window?")
                && quit.as_deref().is_some_and(|title| title.starts_with("Quit "))
                && stayed,
            json!({ "close_tab": close_tab, "close_window": close_window, "quit": quit, "stayed": stayed }),
        );

        // Waiting on the writer, behind the other tab.
        self.evaluate(cx, &first_page, &turn(Some("waiting"))).await;
        self.evaluate(cx, &first_page, &activity(true, true, false))
            .await;
        let waiting = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).agent_light(first, cx) == AgentLight::Waiting
            })
            .await;
        steps.check(
            "a background Agent waiting on the writer's approval shows the waiting light on its tab",
            waiting && lights(self, cx).1 == AgentLight::Idle,
            json!({ "lights": format!("{:?}", lights(self, cx)) }),
        );
        self.projects_shot(cx, "agent-projects-waiting").await;

        // What it asks the writer meanwhile, and answering its notice.
        let back = questions::Background {
            root: first,
            agent: &first_agent,
            page: &first_page,
            name: &name,
            builds,
            hibernations,
        };
        self.background_questions(cx, steps, &back).await?;
        let rows = cx.update(|cx| history.read(cx).agent_checkpoint_rows());
        steps.check(
            "back in front, the project's own checkpoints reach History",
            rows.iter().any(|(id, _)| id == "e2e-background-checkpoint"),
            json!({ "rows": format!("{rows:?}") }),
        );

        // A turn finishing behind the other tab.
        self.evaluate(cx, &first_page, &turn(Some("running"))).await;
        self.evaluate(cx, &first_page, &activity(true, false, false))
            .await;
        self.with_window(cx, {
            let other = other.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.switch_project(other, window, cx))
            }
        })?;
        self.wait_for(cx, Duration::from_secs(8), |shell, cx| {
            shell.read(cx).root(cx).as_ref() == Some(other)
        })
        .await;
        self.evaluate(cx, &first_page, &turn(None)).await;
        self.evaluate(cx, &first_page, &activity(false, false, true))
            .await;
        let unread = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).agent_light(first, cx) == AgentLight::Unread
            })
            .await;
        self.projects_shot(cx, "agent-projects-unread").await;
        let put_away = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                *first_page.read(cx).state() == IslandState::Hibernated
            })
            .await;
        let after = page(cx);
        let lit = lights(self, cx);
        steps.check(
            "a turn finishing behind another tab leaves the unread dot on its project's tab, which stays once the idle page is put away",
            unread && put_away && lit == (AgentLight::Unread, AgentLight::Idle),
            json!({ "lights": format!("{lit:?}"), "page": after }),
        );

        // Seen again: the page is built afresh, and Synara reports the
        // conversation read.
        self.with_window(cx, {
            let first = first.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.switch_project(first, window, cx))
            }
        })?;
        let rebuilt = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                shell.read(cx).root(cx).as_ref() == Some(first) && first_page.read(cx).is_ready()
            })
            .await;
        let still = lights(self, cx).0;
        self.evaluate(cx, &first_page, &activity(false, false, false))
            .await;
        let cleared = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).agent_light(first, cx) == AgentLight::Idle
            })
            .await;
        steps.check(
            "back in front, the Agent's page is built again with the dot still up, and the dot goes once Synara reports the conversation seen",
            rebuilt && still == AgentLight::Unread && cleared && second_agent != first_agent,
            json!({ "rebuilt": rebuilt, "still": format!("{still:?}"), "cleared": cleared, "page": page(cx) }),
        );

        // Its notices around the tabs, and closing the other project's tab.
        let tabs = forward::Tabs {
            first,
            other,
            first_agent: &first_agent,
            other_agent: &second_agent,
        };
        self.agent_notice_steps(cx, steps, &tabs).await
    }

    /// Waits for a build in the project in front to end: leaving a project
    /// while it builds asks first (`Shell::confirm_leaving`) whatever its
    /// Agent does, so a build an earlier step started would be the question
    /// a step about the Agent reads.
    pub(super) async fn build_done(&self, cx: &mut AsyncApp) -> bool {
        self.wait_for(cx, Duration::from_secs(90), |shell, cx| {
            !shell.read(cx).building()
        })
        .await
    }

    /// Run `ask` on the shell and hand back the question it put up, answered
    /// No.
    fn answered_question(
        &self,
        cx: &mut AsyncApp,
        ask: impl FnOnce(
            &mut crate::shell::Shell,
            &mut gpui::Window,
            &mut gpui::Context<crate::shell::Shell>,
        ),
    ) -> Result<Option<String>> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| ask(shell, window, cx));
            let host = crate::confirm::install(cx);
            let question = host.read(cx).question().map(|title| title.to_string());
            host.update(cx, |host, cx| host.dismiss(cx));
            question
        })
    }
}

/// This file's registration as the e2e module `agent_projects`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 104,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/shell/agent_flow/projects.rs",
        "gpui/crates/lattice-gpui/src/agent/surface/activity.rs",
        "gpui/crates/lattice-gpui/src/agent/surface/away.rs",
        "gpui/crates/lattice-gpui/src/agent/surface/notices.rs",
        "gpui/crates/lattice-gpui/src/agent/surface/read_folders.rs",
        "gpui/crates/lattice-gpui/src/titlebar/agent_light.rs",
        "gpui/crates/lattice-gpui/src/shell/terminal_flow.rs",
        "gpui/crates/lattice-gpui/src/shell/windows.rs",
        "gpui/islands/agent/project-activity.ts",
    ],
    run: |run, cx, steps, _| Box::pin(run.agent_projects(cx, steps)),
};
