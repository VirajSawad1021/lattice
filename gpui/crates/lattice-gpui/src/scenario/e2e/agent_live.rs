//! The Agent panel with a real model (`script/agent-live`): with the
//! interface in Simplified Chinese, the panel is asked in Chinese to hide
//! the title bar's Git and history buttons and the workspace switcher at
//! its top left. The model finds the places with `interface_map` and hides
//! them with `interface_change`, which the runtime relays to the window
//! (`agent/surface/interface.rs`); View › Undo Interface Change then brings
//! back what it hid.
//!
//! No other scenario runs it, and it is not an e2e module: every run is a
//! real turn on the allowance of the provider the account running it is
//! signed in to, and the model's answer can differ from run to run.
//!
//! The prompt reaches the panel's active conversation as Open Slide's
//! requests do (`lattice:composer-prompt`, mode `send`, through the page's
//! `agent:frame-message`), which is the panel pressing Send: the frame is
//! another origin, so its composer cannot be typed into from here.
//!
//! With `LATTICE_E2E_SHOTS=DIR` it saves the window, page included, before
//! the prompt, once the places are hidden and after Undo.

#![cfg(target_os = "macos")]

use std::time::{Duration, Instant};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{InterfaceLanguage, interface::Actor};
use serde_json::{Value, json};

use super::Steps;
use crate::{interface, scenario::Run, settings};

/// What a writer who finds the title bar crowded might say, in their words
/// rather than the map's: no place is named by its id.
const PROMPT: &str = "右上角的 Git 和历史按钮我平时用不上，帮我隐藏掉；左上角工作区的地方也去掉。";

/// The places the prompt names, in the map's ids.
const ASKED: [&str; 3] = ["titlebar.git", "titlebar.history", "titlebar.workspaces"];

/// The name the window gives a change made from the Agent panel.
const PANEL: &str = "Agent";

/// A provider started cold takes 5 to 7 s before the model answers, and the
/// model reads the map before it changes anything.
const TURN_LIMIT: Duration = Duration::from_secs(240);

/// Whether the page shows Synara's frame and the frame said it is ready, or
/// the loading surface's words when it does not.
const FRAME_FACTS: &str = "(() => { const loading = document.querySelector('.synara-loading-surface'); \
     const shell = document.querySelector('.synara-frame-shell'); \
     return JSON.stringify({ frame: !!document.querySelector('iframe.synara-poc-frame'), \
     ready: !!(shell && shell.dataset.ready), \
     loading: loading ? loading.textContent.trim().slice(0, 300) : null }); })()";

/// Keep the frame's answers to the prompt (`synara:composer-prompt-result`),
/// which the host page only turns into a notice when it is refused.
const LISTEN: &str = "(() => { window.__agentLive = window.__agentLive || []; \
     if (!window.__agentLiveListening) { window.__agentLiveListening = true; \
     window.addEventListener('message', (event) => { const data = event.data; \
     if (data && data.type === 'synara:composer-prompt-result') window.__agentLive.push(data); }); } \
     return JSON.stringify({ listening: true }); })()";

const RESULTS: &str = "JSON.stringify(window.__agentLive || [])";

impl Run {
    pub(in crate::scenario) async fn agent_live(&self, cx: &mut AsyncApp) -> Result<Value> {
        let mut steps = Steps::new(self);
        let root = self.root(cx).await?;
        self.flushed(cx).await;
        lattice_ui::parity::enable();
        // The page takes its locale when it is opened, so the language comes
        // first: the map's names and the panel are then in Chinese, as the
        // writer who types this sees them.
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::ZhCn)
        });
        let _main = self.open(cx, &root.join("main.tex"), Some(1))?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        let surface = cx.update(|cx| self.shell.read(cx).agent.panel.read(cx).surface().clone());
        let Some(island) = cx.update(|cx| surface.read(cx).island().cloned()) else {
            steps.check(
                "the Agent panel hosts the Agent island",
                false,
                json!({ "reason": "no island: the island pages are not built" }),
            );
            return Ok(finish(self, steps));
        };

        // The first start of the service also brings in the classic app's
        // threads and checks every provider before the frame is ready.
        let started = Instant::now();
        let mut facts = self.evaluate(cx, &island, FRAME_FACTS).await;
        while facts["ready"] != true && started.elapsed() < Duration::from_secs(120) {
            self.real_time(cx, Duration::from_millis(500), "poll frame readiness again")
                .await;
            facts = self.evaluate(cx, &island, FRAME_FACTS).await;
        }
        // The project's own root: the page moves the message into the Agent's
        // folder view itself when the project gave it one.
        let workspace_root = cx.update(|cx| {
            surface
                .read(cx)
                .root()
                .map(|path| path.to_string_lossy().into_owned())
        });
        if !steps.check(
            "the Agent panel's frame is up and ready: a runtime is staged and the service started",
            facts["ready"] == true && workspace_root.is_some(),
            json!({ "page": facts, "workspace_root": workspace_root, "after_ms": started.elapsed().as_millis() as u64 }),
        ) {
            self.agent_shot(cx, "agent-live-not-ready").await?;
            return Ok(finish(self, steps));
        }

        self.settle_titlebar(cx).await?;
        let setup = cx.update(|cx| {
            // Hidden until shown, so the scenario shows it first and the
            // change under test has a switcher to hide.
            interface::edit(
                Actor::Settings,
                vec![(
                    lattice_settings::interface::hide_target("titlebar.workspaces"),
                    lattice_settings::interface::Setting::Hidden(false),
                )],
                cx,
            )
        });
        self.settle_titlebar(cx).await?;
        let shown = self.titlebar_parts(cx);
        self.agent_shot(cx, "agent-live-before").await?;

        self.evaluate(cx, &island, LISTEN).await;
        let request = format!("agent-live-{}", interface::now());
        let message = json!({
            "type": "lattice:composer-prompt",
            "version": 1,
            "requestId": request,
            "workspaceRoot": workspace_root,
            "text": PROMPT,
            "mode": "send",
        });
        cx.update(|cx| surface.update(cx, |surface, cx| surface.post_frame(message, cx)));

        let sent = Instant::now();
        let hidden = loop {
            let hidden = cx.update(|cx| ASKED.map(|id| interface::is_hidden(id, cx)));
            if hidden.iter().all(|hidden| *hidden) {
                break true;
            }
            let refused = self
                .evaluate(cx, &island, RESULTS)
                .await
                .as_array()
                .is_some_and(|all| all.iter().any(|result| result["ok"] == false));
            if refused || sent.elapsed() > TURN_LIMIT {
                break false;
            }
            self.real_time(cx, Duration::from_millis(500), "poll turn progress again")
                .await;
        };
        let hidden_after_ms = sent.elapsed().as_millis() as u64;
        // The answer the model writes after its tool calls, for the picture.
        let turn_ended = self
            .wait_for(cx, Duration::from_secs(120), |_, cx| {
                !surface.read(cx).light().busy()
            })
            .await;
        let results = self.evaluate(cx, &island, RESULTS).await;
        self.settle_titlebar(cx).await?;
        let after_turn = self.titlebar_parts(cx);
        self.agent_shot(cx, "agent-live-hidden").await?;

        let (changes, hidden_now) = cx.update(|cx| {
            let model = interface::model(cx);
            let changes: Vec<Value> = model
                .history
                .iter()
                .filter(|entry| entry.by == Actor::Agent(PANEL.to_string()))
                .map(|entry| {
                    json!({
                        "change": entry.id,
                        "by": interface::actor_label(&entry.by),
                        "did": entry.deltas.iter().map(interface::describe_delta).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let hidden_now: Vec<&str> = lattice_settings::interface::ANCHORS
                .iter()
                // The places hidden from the start are not what was asked.
                .filter(|anchor| !anchor.default_hidden || ASKED.contains(&anchor.id))
                .filter(|anchor| interface::is_hidden(anchor.id, cx))
                .map(|anchor| anchor.id)
                .collect();
            (changes, hidden_now)
        });
        let others = cx.update(|cx| {
            interface::model(cx)
                .history
                .iter()
                .filter(|entry| {
                    entry.by != Actor::Agent(PANEL.to_string()) && Some(entry.id) != setup
                })
                .count()
        });
        let width = |parts: &[(String, f32, f32)], name: &str| {
            parts
                .iter()
                .find(|(part, _, _)| part == name)
                .map(|(_, left, right)| right - left)
        };
        let mut only_asked = hidden_now.clone();
        only_asked.sort_unstable();
        let mut asked = ASKED.to_vec();
        asked.sort_unstable();
        steps.check(
            "asked in Chinese, the Agent panel's model hides the title bar's Git and history buttons and the workspace switcher, and nothing else, in changes signed by the Agent",
            hidden
                && only_asked == asked
                && !changes.is_empty()
                && others == 0
                && width(&shown, "titlebar/workspace").is_some()
                && width(&after_turn, "titlebar/workspace").is_none()
                && width(&after_turn, "titlebar/tools") < width(&shown, "titlebar/tools"),
            json!({
                "prompt": PROMPT,
                "hidden_after_ms": hidden_after_ms,
                "turn_ended": turn_ended,
                "hidden": hidden_now,
                "changes": changes,
                "prompt_results": results,
                "titlebar_before": shown,
                "titlebar_after": after_turn,
            }),
        );

        // Undo takes back the latest change; a model that hid the places in
        // more than one call made more than one, so the writer presses it
        // once for each.
        let presses = changes.len().max(1);
        for _ in 0..presses {
            self.with_window(cx, |_, window, cx| {
                window.dispatch_action(Box::new(interface::UndoInterfaceChange), cx)
            })?;
        }
        self.settle_titlebar(cx).await?;
        let back = self.titlebar_parts(cx);
        let still_hidden = cx.update(|cx| {
            lattice_settings::interface::ANCHORS
                .iter()
                .filter(|anchor| !anchor.default_hidden)
                .filter(|anchor| interface::is_hidden(anchor.id, cx))
                .map(|anchor| anchor.id)
                .collect::<Vec<_>>()
        });
        self.agent_shot(cx, "agent-live-undone").await?;
        steps.check(
            "View › Undo Interface Change, pressed once for each change the Agent made, brings all three back",
            still_hidden.is_empty()
                && width(&back, "titlebar/workspace").is_some()
                && width(&back, "titlebar/tools") == width(&shown, "titlebar/tools"),
            json!({ "presses": presses, "still_hidden": still_hidden, "titlebar": back }),
        );
        Ok(finish(self, steps))
    }
}

fn finish(run: &Run, mut steps: Steps) -> Value {
    steps.check_foreground(run);
    let passed = steps.0.iter().all(|step| step["passed"] == true);
    json!({ "scenario": "agent-live", "passed": passed, "steps": steps.0 })
}
