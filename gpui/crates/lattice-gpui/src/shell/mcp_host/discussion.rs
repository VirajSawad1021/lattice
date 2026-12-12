//! What the discussion tools do in the app (`crate::mcp::discussion` decides
//! what a call means): a note, reply, question or proposal from an outside
//! agent goes into the annotation store as the agent's, under the name it
//! connected with, and `wait_for_activity` reads the same store for what the
//! writer did about them.
//!
//! The store is the annotation file's one writer in the app, so nothing here
//! saves the file itself. A question or proposal goes through the revision
//! rounds of the window that shows the project, which is also what puts an
//! accepted proposal into History.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Context, Entity};
use serde_json::{Value, json};

use crate::{
    annotations::{
        model::{self, Author, Intent},
        rounds::ToolAnswer,
        store,
    },
    mcp::{
        discussion::{self, Place},
        tools::Action,
        world::Site,
    },
    shell::Shell,
};

/// How long a note's first read of its project's annotations may take.
const READ_PATIENCE: Duration = Duration::from_secs(5);
/// How often a waiting call looks again.
const POLL: Duration = Duration::from_millis(500);

/// The window a call was sent to, when it is still there.
pub(super) type Window = Option<(Entity<Shell>, AnyWindowHandle)>;

/// The outside agent as the annotations sign it.
fn author_of(agent: &str) -> Author {
    Author {
        id: discussion::agent_id(agent),
        name: agent.to_string(),
    }
}

/// Run a discussion action as the agent called `agent`.
pub(super) async fn run(
    cx: &mut AsyncApp,
    window: Window,
    site: Site,
    agent: String,
    action: Action,
) -> Result<Value, String> {
    let root = site.root;
    match action {
        Action::Comment {
            path,
            place,
            note,
            intent,
        } => comment(cx, &root, &agent, path, place, note, intent).await,
        Action::Reply { id, body } => reply(cx, &root, &agent, &id, &body).await,
        Action::Ask { id, question } => {
            record(
                cx,
                window,
                &root,
                &agent,
                id,
                ToolAnswer::Question(question),
                "asked",
            )
            .await
        }
        Action::Propose { id, text, reason } => {
            record(
                cx,
                window,
                &root,
                &agent,
                id,
                ToolAnswer::Proposal { text, reason },
                "proposed",
            )
            .await
        }
        Action::WaitForActivity { seconds, since } => {
            wait(cx, &root, &agent, seconds, since.as_deref()).await
        }
        _ => Err("That is not a discussion tool.".to_string()),
    }
}

/// Have the store read `root`'s annotations, and wait until it has: a note is
/// refused, saying why, while they have not been read.
async fn loaded(cx: &mut AsyncApp, root: &Path) -> Result<Entity<store::AnnotationStore>, String> {
    let handle = cx.update(|cx| {
        let handle = store::store(cx);
        handle.update(cx, |store, cx| store.ensure(root, cx));
        handle
    });
    let started = Instant::now();
    loop {
        let state = cx.update(|cx| {
            let store = handle.read(cx);
            (
                store.loaded(root),
                store.read_failure(root).map(str::to_string),
            )
        });
        match state {
            (true, _) => return Ok(handle),
            (_, Some(error)) => {
                return Err(format!(
                    "This project's annotations could not be read, so none is added: {error}"
                ));
            }
            _ if started.elapsed() > READ_PATIENCE => {
                return Err(
                    "This project's annotations are still being read. Try again in a moment."
                        .into(),
                );
            }
            _ => {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await
            }
        }
    }
}

fn found(
    handle: &Entity<store::AnnotationStore>,
    root: &Path,
    id: &str,
    cx: &App,
) -> Option<lattice_core::project::EditorComment> {
    handle.read(cx).get(root, id).cloned()
}

async fn comment(
    cx: &mut AsyncApp,
    root: &Path,
    agent: &str,
    path: String,
    place: Place,
    note: String,
    intent: Option<String>,
) -> Result<Value, String> {
    let handle = loaded(cx, root).await?;
    let file = root.join(&path);
    let text = cx
        .background_spawn(async move {
            std::fs::read_to_string(&file).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("{path} could not be read as text: {error}"))?;
    let range = discussion::locate(&text, &place)?;
    let line = text[..range.start]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
        + 1;
    let intent = intent.as_deref().and_then(Intent::parse);
    let note = model::new_note(
        &path,
        &text,
        range.start,
        range.end,
        &note,
        intent,
        &author_of(agent),
    )
    .ok_or("The passage is blank, so there is nothing to attach a note to.")?;
    let added = cx.update(|cx| {
        handle.update(cx, |store, cx| {
            let id = store.add(root, note, cx)?;
            let number = store.get(root, &id).map_or(0, |added| added.number);
            Some((id, number))
        })
    });
    let (id, number) = added.ok_or("The note could not be saved.")?;
    Ok(json!({ "id": id, "number": number, "path": path, "line": line }))
}

async fn reply(
    cx: &mut AsyncApp,
    root: &Path,
    agent: &str,
    id: &str,
    body: &str,
) -> Result<Value, String> {
    let handle = loaded(cx, root).await?;
    let author = author_of(agent);
    cx.update(|cx| {
        let comment = found(&handle, root, id, cx)
            .filter(model::is_note)
            .ok_or_else(|| format!("This project has no annotation {id}."))?;
        let replied = handle.update(cx, |store, cx| store.reply(root, id, body, &author, cx));
        if replied {
            Ok(json!({ "id": id, "number": comment.number }))
        } else {
            Err("The reply could not be saved.".to_string())
        }
    })
}

/// A question or a proposal, recorded in the revision round of the window
/// that shows the project.
async fn record(
    cx: &mut AsyncApp,
    window: Window,
    root: &Path,
    agent: &str,
    id: String,
    answer: ToolAnswer,
    state: &str,
) -> Result<Value, String> {
    loaded(cx, root).await?;
    let (shell, handle) = window.ok_or("That window is gone.")?;
    let (root, agent) = (root.to_path_buf(), agent.to_string());
    let recorded = cx.update(|cx| {
        cx.update_window(handle, |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.mcp_record_tool(&root, &id, answer, &agent, cx)
            })
        })
        .unwrap_or_else(|_| Err("That window is gone.".to_string()))
    })?;
    Ok(json!({ "id": recorded.0, "number": recorded.1, "state": state }))
}

async fn wait(
    cx: &mut AsyncApp,
    root: &Path,
    agent: &str,
    seconds: u64,
    since: Option<&str>,
) -> Result<Value, String> {
    let handle = loaded(cx, root).await?;
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        let (events, latest) = cx.update(|cx| {
            let all = handle
                .read(cx)
                .notes(root)
                .map(|notes| discussion::activity(&notes.annotations, agent))
                .unwrap_or_default();
            discussion::after(all, since)
        });
        // `since` is what the agent passes back: the latest event it has,
        // or the one it came with when nothing is new.
        let since = latest.or_else(|| since.map(str::to_string));
        if !events.is_empty() {
            // The writer's card says once the agent has the answer, which is
            // the only sign Lattice gets that it reached the agent.
            let at = model::now();
            cx.update(|cx| {
                handle.update(cx, |store, cx| {
                    store.commit(
                        root,
                        |notes| {
                            discussion::mark_received(&mut notes.annotations, agent, &events, &at)
                        },
                        cx,
                    )
                })
            });
            return Ok(json!({ "events": events, "since": since, "timedOut": false }));
        }
        if Instant::now() >= until {
            return Ok(json!({ "events": [], "since": since, "timedOut": true }));
        }
        cx.background_executor().timer(POLL).await;
    }
}

impl Shell {
    /// Record an outside agent's question or proposal about annotation `id`
    /// of the project at `root`, which this window must show: the rounds are
    /// the window's. The annotation's id and number, or why not.
    pub(crate) fn mcp_record_tool(
        &mut self,
        root: &Path,
        id: &str,
        answer: ToolAnswer,
        agent: &str,
        cx: &mut Context<Self>,
    ) -> Result<(String, u32), String> {
        let shown = self.root(cx).ok_or("That window shows no project.")?;
        let same = shown == root
            || matches!((shown.canonicalize(), root.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if !same {
            return Err(format!(
                "{} is not the project on screen in its window, so a question or proposal on it waits until it is.",
                root.display()
            ));
        }
        self.sync_rounds(cx);
        let rounds = self.annotation_rounds();
        let id = id.to_string();
        let agent = agent.to_string();
        rounds.update(cx, |rounds, cx| {
            let comment = store::try_store(cx)
                .and_then(|store| store.read(cx).get(&shown, &id).cloned())
                .filter(model::is_note)
                .ok_or_else(|| format!("This project has no annotation {id}."))?;
            if rounds.is_running(&id) {
                return Err("The in-app Agent is revising this annotation now, so it is left to finish first.".to_string());
            }
            discussion::check_free(&comment, &agent)?;
            if matches!(answer, ToolAnswer::Proposal { .. }) {
                discussion::check_proposal(&comment)?;
                // The proposal replaces the quoted passage, so the passage
                // must still be where the note says.
                let text = rounds
                    .read_source(&shown, &comment.path, cx)
                    .ok_or_else(|| format!("{} could not be read.", comment.path))?;
                if model::anchor_of(&text, &comment).is_none() {
                    return Err("The annotation's passage is no longer in its file, so a replacement for it cannot be proposed.".to_string());
                }
            }
            rounds.record_tool(&id, answer, Some(&agent), cx)?;
            Ok((id, comment.number))
        })
    }
}
