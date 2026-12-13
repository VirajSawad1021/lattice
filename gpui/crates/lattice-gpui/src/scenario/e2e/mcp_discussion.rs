#![cfg(target_os = "macos")]
//! An outside agent discussing a passage with the writer in the annotations,
//! over the real MCP socket (`mcp/discussion.rs`, `shell/mcp_host/discussion.rs`):
//!
//! - `comment` adds a numbered pin on the passage and a card signed with the
//!   name the client connected under;
//! - the writer's reply on that note comes back once through
//!   `wait_for_activity`, and a wait with nothing new times out empty;
//! - `ask` puts a question on the note, the writer's answer from the panel
//!   goes to the agent and does not start the in-app agent, and the card
//!   keeps the answer as sent until the agent's wait takes it, then says the
//!   agent received it;
//! - `propose` waits for the writer, and accepting it writes the passage,
//!   comes back through `wait_for_activity` and settles a round in History;
//! - what the host must refuse stays refused: a note under `.research`, a
//!   question about an annotation that is not there.
//!
//! The notes and the round are taken out again, and the chapter put back.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AppContext as _, AsyncApp};
use serde_json::{Value, json};

use super::Steps;
use crate::{
    annotations::{AnnotationRequest, store},
    mcp::discussion::agent_id,
    scenario::Run,
    shell::mcp_host,
};

const PASSAGE: &str = "A second line of the introduction.";
const REPLACEMENT: &str = "A second, sharper line of the introduction.";
const AGENT: &str = "e2e-discussant";

impl Run {
    async fn mcp_discussion(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let was_on = cx.update(|cx| crate::settings::get(cx).mcp_host);
        cx.update(|cx| mcp_host::set_enabled(true, cx));
        self.real_time(cx, Duration::from_millis(300), "bridge server starts")
            .await;
        let result = self.mcp_discussion_steps(cx, steps, root).await;
        cx.update(|cx| mcp_host::set_enabled(was_on, cx));
        result
    }

    async fn mcp_discussion_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let chapter = root.join("chapters/intro.tex");
        let original = std::fs::read_to_string(&chapter)?;
        let editor = self.open(cx, &chapter, Some(1))?;
        let rounds = self.with_window(cx, |shell, _, cx| shell.read(cx).annotation_rounds())?;
        let panel = self.with_window(cx, |shell, _, cx| shell.read(cx).annotations_panel())?;
        let loaded = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                store::try_store(cx).is_some_and(|store| store.read(cx).loaded(root))
            })
            .await;
        let agent = self.mcp_connect(cx, AGENT).await?;

        // A comment: a pin and a card signed with the client's name.
        let (refused, made) = self
            .mcp_tool(
                cx,
                &agent,
                "comment",
                json!({ "path": "chapters/intro.tex", "quote": PASSAGE, "note": "Is this line needed?" }),
            )
            .await;
        let id = made["id"].as_str().unwrap_or_default().to_string();
        let pinned = self
            .wait_for(cx, Duration::from_secs(5), {
                let (editor, id) = (editor.clone(), id.clone());
                move |_, cx| {
                    editor
                        .read(cx)
                        .placed_annotations()
                        .iter()
                        .any(|(placed, number, _)| *placed == id && *number == 1)
                }
            })
            .await;
        // The panel lists the note, and hovering the passage opens its card,
        // which carries the author's name.
        self.dispatch_to_shell(cx, &crate::shell::ShowAnnotations)?;
        let listed = self
            .wait_for(cx, Duration::from_secs(5), {
                let (panel, id) = (panel.clone(), id.clone());
                move |_, cx| panel.read(cx).listed(cx).contains(&id)
            })
            .await;
        let card = self.open_note_card(cx, &editor, PASSAGE, &id).await?;
        let carded = listed && card.is_some();
        let signed = cx.update(|cx| {
            store::try_store(cx)
                .and_then(|store| store.read(cx).get(root, &id).cloned())
                .is_some_and(|note| {
                    note.author_name == AGENT
                        && note.author_id == agent_id(AGENT)
                        && note.quote == PASSAGE
                        && note.body == "Is this line needed?"
                })
        });
        self.adapter_shot(cx, "mcp-comment").await;
        steps.check(
            "an outside agent's comment shows a numbered pin on the passage and a card signed with the client's name",
            loaded && !refused && pinned && carded && signed,
            json!({ "loaded": loaded, "refused": refused, "made": made, "pinned": pinned, "carded": carded, "listed": listed, "signed": signed }),
        );

        // The writer's reply comes back once through wait_for_activity.
        let waiting = {
            let agent = agent.clone();
            cx.background_spawn(async move {
                let mut conn = agent.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                conn.tool("wait_for_activity", &json!({ "timeoutSeconds": 20 }))
            })
        };
        self.real_time(
            cx,
            Duration::from_millis(600),
            "wait call reaches the server",
        )
        .await;
        // The writer replies the way the card's Reply… does: its box opens
        // in the panel, and the text typed there is sent.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.on_annotation_request(&AnnotationRequest::Reply(id.clone()), window, cx)
            })
        })?;
        let replied = self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.scripted_reply("Yes, it sets up the next one.", window, cx)
            })
        })?;
        let (wait_refused, heard) = waiting.await.unwrap_or((true, Value::Null));
        let first = &heard["events"][0];
        let mut since = heard["since"].clone();
        let (_, again) = self
            .mcp_tool(
                cx,
                &agent,
                "wait_for_activity",
                json!({ "timeoutSeconds": 1, "since": since }),
            )
            .await;
        steps.check(
            "the writer's reply typed in the agent's note card comes back through wait_for_activity once after the since it returned, and a wait with nothing new times out empty",
            replied
                && !wait_refused
                && first["type"] == "reply"
                && first["annotation"] == id
                && first["body"] == "Yes, it sets up the next one."
                && again["events"].as_array().is_some_and(Vec::is_empty)
                && again["timedOut"] == true,
            json!({ "replied": replied, "heard": heard, "again": again }),
        );

        // A question: the writer answers from the panel; the in-app agent
        // is left out of it.
        let (refused, asked) = self
            .mcp_tool(
                cx,
                &agent,
                "ask",
                json!({ "id": id, "question": "Cut it or keep it?" }),
            )
            .await;
        let state = self.wait_state(cx, root, &id, "asked").await;
        let field = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                panel.read(cx).answer_draft(&id, cx).is_some()
            })
            .await;
        let sent = self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.scripted_answer(&id, "Keep it, but shorter.", window, cx)
            })
        })?;
        self.flushed(cx).await;
        let in_app = cx.update(|cx| rounds.read(cx).is_running(&id));
        // Sent, the field goes and the card shows the answer, not yet
        // received: no wait has taken it.
        let waiting = cx.update(|cx| {
            let panel = panel.read(cx);
            panel.answer_draft(&id, cx).is_none() && panel.answer_sent(&id, cx) == Some(false)
        });
        let (_, answer) = self
            .mcp_tool(
                cx,
                &agent,
                "wait_for_activity",
                json!({ "timeoutSeconds": 10, "since": since }),
            )
            .await;
        since = answer["since"].clone();
        let received = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                panel.read(cx).answer_sent(&id, cx) == Some(true)
            })
            .await;
        let kept = cx.update(|cx| {
            store::try_store(cx)
                .and_then(|store| store.read(cx).get(root, &id).cloned())
                .and_then(|note| note.revision)
                .is_some_and(|revision| {
                    revision.state == "asked" && revision.agent.as_deref() == Some(AGENT)
                })
        });
        steps.check(
            "an outside agent's question waits on the note; the writer's answer reaches the agent through wait_for_activity and does not start the in-app agent, and the card shows it sent, then received",
            !refused && state && field && sent && !in_app && waiting && received && kept
                && answer["events"][0]["type"] == "answer"
                && answer["events"][0]["answer"] == "Keep it, but shorter.",
            json!({ "asked": asked, "state": state, "field": field, "sent": sent, "in_app": in_app, "waiting": waiting, "received": received, "kept": kept, "answer": answer }),
        );

        // Try again on an outside proposal turns it down to the agent, with
        // the guidance as the writer's reply, and leaves the in-app agent out.
        let (refused, _) = self
            .mcp_tool(cx, &agent, "propose", json!({ "id": id, "text": "Cut." }))
            .await;
        let waiting = self.wait_state(cx, root, &id, "proposed").await;
        self.with_window(cx, |_, _, cx| {
            rounds.update(cx, |rounds, cx| {
                rounds.retry(&id, "Keep the original wording.", cx)
            })
        })?;
        let turned_down = self.wait_state(cx, root, &id, "rejected").await;
        let in_app = cx.update(|cx| rounds.read(cx).is_running(&id));
        let (_, told) = self
            .mcp_tool(
                cx,
                &agent,
                "wait_for_activity",
                json!({ "timeoutSeconds": 10, "since": since }),
            )
            .await;
        since = told["since"].clone();
        let types: Vec<&str> = told["events"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .filter_map(|event| event["type"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        steps.check(
            "Try again on an outside agent's proposal turns it down to that agent with the guidance as a reply, and the in-app agent is not started",
            !refused && waiting && turned_down && !in_app
                && types.contains(&"rejected")
                && told["events"].as_array().is_some_and(|events| {
                    events.iter().any(|event| {
                        event["type"] == "reply" && event["body"] == "Keep the original wording."
                    })
                }),
            json!({ "waiting": waiting, "turned_down": turned_down, "in_app": in_app, "told": told }),
        );

        // A proposal: nothing is written until the writer accepts.
        let (refused, proposed) = self
            .mcp_tool(
                cx,
                &agent,
                "propose",
                json!({ "id": id, "text": REPLACEMENT, "reason": "Sharper." }),
            )
            .await;
        let waiting = self.wait_state(cx, root, &id, "proposed").await;
        let untouched = self.editor_text(cx, &editor) == original;
        self.with_window(cx, |_, _, cx| {
            rounds.update(cx, |rounds, cx| rounds.open_review(&id, cx))
        })?;
        let shown = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                editor.read(cx).reviewing_annotation() == Some(id.as_str())
            })
            .await;
        self.adapter_shot(cx, "mcp-proposal").await;
        let accepted = {
            let _front = self.focused(cx, "review card").await?;
            self.press(cx, '\n', true).await?;
            self.wait_for(cx, Duration::from_secs(3), |_, cx| {
                editor.read(cx).text(cx).contains(REPLACEMENT)
            })
            .await
        };
        // The History snapshot is written on a background thread, so how long
        // it takes follows the machine's load; the wait ends as soon as it is
        // recorded.
        let settled = self
            .wait_for(cx, Duration::from_secs(30), |_, cx| {
                store::try_store(cx)
                    .and_then(|store| store.read(cx).notes(root).cloned())
                    .is_some_and(|notes| {
                        notes
                            .rounds
                            .iter()
                            .any(|round| round.settled_at.is_some() && round.history_id.is_some())
                    })
            })
            .await;
        let (_, told) = self
            .mcp_tool(
                cx,
                &agent,
                "wait_for_activity",
                json!({ "timeoutSeconds": 10, "since": since }),
            )
            .await;
        since = told["since"].clone();
        steps.check(
            "an outside agent's proposal waits for the writer; accepting it writes the passage, adds a round to History and comes back through wait_for_activity",
            !refused && waiting && untouched && shown && accepted && settled
                && told["events"][0]["type"] == "accepted",
            json!({ "proposed": proposed, "waiting": waiting, "untouched": untouched, "shown": shown, "accepted": accepted, "settled": settled, "told": told }),
        );

        // A second connection under the same name has its own `since`: it
        // is told everything, though the first has taken it.
        let second = self.mcp_connect(cx, AGENT).await?;
        let (_, all) = self
            .mcp_tool(
                cx,
                &second,
                "wait_for_activity",
                json!({ "timeoutSeconds": 2 }),
            )
            .await;
        let (_, none) = self
            .mcp_tool(
                cx,
                &agent,
                "wait_for_activity",
                json!({ "timeoutSeconds": 1, "since": since }),
            )
            .await;
        steps.check(
            "two connections under one name each keep their own since: the second is told the whole thread, the first nothing new",
            all["events"].as_array().is_some_and(|events| events.len() >= 3)
                && none["events"].as_array().is_some_and(Vec::is_empty),
            json!({ "second": all, "first": none }),
        );

        // What stays refused.
        let (research, research_reason) = self
            .mcp_tool(
                cx,
                &agent,
                "comment",
                json!({ "path": ".research/annotations.json", "line": 1, "note": "x" }),
            )
            .await;
        let (missing, missing_reason) = self
            .mcp_tool(
                cx,
                &agent,
                "ask",
                json!({ "id": "not-an-annotation", "question": "?" }),
            )
            .await;
        steps.check(
            "a note under .research and a question about an annotation that is not there are refused",
            research && missing,
            json!({ "research": research_reason, "missing": missing_reason }),
        );

        // Put the project back as it was, on disk too: the accepted proposal
        // reaches the file by autosave, and the next module (`track_changes`)
        // takes the chapter on disk as the text it puts back, so a buffer
        // restored alone left the proposal's words in the project for every
        // module after it (the outside-edit merge found nothing to change).
        let saved = self.with_window(cx, |_, window, cx| {
            rounds.update(cx, |rounds, cx| rounds.close_review(cx));
            store::store(cx).update(cx, |store, cx| {
                store.commit(
                    root,
                    |notes| {
                        notes.annotations.retain(|note| note.id != id);
                        notes.rounds.clear();
                        true
                    },
                    cx,
                );
            });
            editor.update(cx, |editor, cx| {
                let length = editor.text(cx).len();
                editor.replace_range(0, length, &original, 0, window, cx);
                editor.save(cx)
            })
        })?;
        saved.await?;
        let restored = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                !editor.read(cx).is_dirty(cx)
                    && editor.read(cx).text(cx) == original
                    && std::fs::read_to_string(&chapter).ok().as_deref() == Some(original.as_str())
            })
            .await;
        anyhow::ensure!(
            restored,
            "chapters/intro.tex was not put back as this module found it"
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `mcp_discussion`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 44,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/mcp/discussion.rs",
        "gpui/crates/lattice-gpui/src/shell/mcp_host/discussion.rs",
        "gpui/crates/lattice-gpui/src/annotations/rounds/agent_tools.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.mcp_discussion(cx, steps, &fixture.root)),
};
