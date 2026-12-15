//! What the host does with a server's dynamic registrations: watch the
//! folders `workspace/didChangeWatchedFiles` names and tell the server of
//! changes, and turn on pull diagnostics once `textDocument/diagnostic`
//! registers.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use futures::StreamExt as _;
use gpui::{AppContext as _, Context, Task};
use lsp::notification;

use super::{LspHost, State, sent};
use crate::lsp::watch::{Plan, changes_of};

/// Files settle for this long before the server is told, so a build or an
/// environment sync reads as one change.
const WATCH_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// The folders watched for the server's registrations, and the task that
/// tells it what changed there.
pub(super) struct Watching {
    pub(super) _watcher: notify::RecommendedWatcher,
    pub(super) _task: Task<()>,
}

impl LspHost {
    pub(super) fn register(
        &mut self,
        registrations: Vec<lsp::Registration>,
        cx: &mut Context<Self>,
    ) {
        for registration in registrations {
            match registration.method.as_str() {
                "workspace/didChangeWatchedFiles" => {
                    let options = registration
                        .register_options
                        .and_then(|options| {
                            serde_json::from_value::<lsp::DidChangeWatchedFilesRegistrationOptions>(
                                options,
                            )
                            .ok()
                        })
                        .map(|options| options.watchers);
                    if let Some(watchers) = options {
                        self.registrations.insert(registration.id, watchers);
                    }
                }
                "textDocument/diagnostic" => self.enable_pull_diagnostics(cx),
                _ => {}
            }
        }
        self.rewatch(cx);
    }

    /// `ty` 1.4 never sets `diagnosticProvider` in its `initialize` response;
    /// it registers `textDocument/diagnostic` dynamically instead, right
    /// after `initialized` (`client/registerCapability`). Start pulling for
    /// every open document once that registration arrives.
    fn enable_pull_diagnostics(&mut self, cx: &mut Context<Self>) {
        let State::Running(running, _) = &mut self.state else {
            return;
        };
        if running.pull_diagnostics {
            return;
        }
        running.pull_diagnostics = true;
        let paths: Vec<String> = self.docs.keys().cloned().collect();
        for path in paths {
            self.schedule_pull(&path, cx);
        }
    }

    pub(super) fn unregister(
        &mut self,
        unregistrations: Vec<lsp::Unregistration>,
        cx: &mut Context<Self>,
    ) {
        for unregistration in unregistrations {
            self.registrations.remove(&unregistration.id);
        }
        self.rewatch(cx);
    }

    /// Watch what the server's registrations name, and tell it of changes
    /// once a burst of them settles.
    pub(super) fn rewatch(&mut self, cx: &mut Context<Self>) {
        self.watching = None;
        let plan = Arc::new(Plan::new(self.registrations.values().flatten(), &self.root));
        if plan.is_empty() {
            return;
        }
        let (events, mut incoming) = futures::channel::mpsc::unbounded();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                events.unbounded_send(event).ok();
            }
        });
        let Ok(mut watcher) = watcher else {
            return;
        };
        for dir in &plan.dirs {
            // A folder that is not there yet (an environment not created) is
            // simply not watched; the server registers again when it is.
            if let Err(error) =
                notify::Watcher::watch(&mut watcher, dir, notify::RecursiveMode::Recursive)
            {
                log::debug!("not watching {}: {error}", dir.display());
            }
        }
        let task = cx.spawn(async move |this, cx| {
            while let Some(first) = incoming.next().await {
                let mut batch = vec![first];
                cx.background_executor().timer(WATCH_SETTLE).await;
                while let Ok(event) = incoming.try_recv() {
                    batch.push(event);
                }
                // Matching and deduping a big batch (a `uv sync` or a
                // recreated `.venv` can raise tens of thousands of events)
                // runs off the main thread; only the resulting list crosses
                // back to it.
                let plan = plan.clone();
                let told = cx
                    .background_spawn(async move { matched(&batch, &plan) })
                    .await;
                if told.is_empty() {
                    continue;
                }
                this.update(cx, |this, _| this.tell_changed(told)).ok();
            }
        });
        self.watching = Some(Watching {
            _watcher: watcher,
            _task: task,
        });
    }

    pub(super) fn tell_changed(&mut self, changes: Vec<lsp::FileEvent>) {
        if let State::Running(running, _) = &self.state {
            sent(
                &running.dead,
                running
                    .server
                    .notify::<notification::DidChangeWatchedFiles>(
                        lsp::DidChangeWatchedFilesParams { changes },
                    ),
            );
        }
    }

    /// What a server registered goes with it: a new one registers again.
    pub(super) fn forget_watches(&mut self) {
        self.registrations.clear();
        self.watching = None;
    }
}

/// What `plan` wants told about a settled batch, once per path last changed:
/// a map keyed by path, not `Vec::retain` over the growing list, so a burst
/// of tens of thousands of events (an install into a watched environment)
/// costs one pass rather than one scan per event.
fn matched(batch: &[notify::Event], plan: &Plan) -> Vec<lsp::FileEvent> {
    let mut last: HashMap<PathBuf, lsp::FileChangeType> = HashMap::new();
    for (path, change) in batch.iter().flat_map(changes_of) {
        last.insert(path, change);
    }
    last.into_iter()
        .filter_map(|(path, change)| plan.event(&path, change))
        .collect()
}
