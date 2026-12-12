//! The Agent's page while its project is in the background of its window:
//! the turn keeps running there, while what would act on the window waits
//! for the project to come forward (`shell/agent_flow/projects.rs`).
//!
//! - Its notifications name the project, and each brings it forward
//!   (`notices.rs`).
//! - A question it asks the writer - a confirmation, or whether the Agent
//!   may read a folder (`read_folders.rs`) - waits, announced by a
//!   notification naming the project, and is asked once the project is in
//!   front: the window's dialog would otherwise ask about a project the
//!   writer is not looking at.
//! - Its checkpoint history waits too: the History panel shows the front
//!   project's, and takes this one's latest when the project comes back.
//!
//! Every confirmation goes to the dialog through [`held::Held`]: one at a
//! time, in the order asked, once the project is in front and the dialog
//! is free.

mod held;

use std::time::Duration;

use gpui::{Context, SharedString};
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;
use serde_json::Value;

use super::{SurfaceEvent, SynaraSurface};
use crate::{
    agent::checkpoints::Snapshot,
    notices::{self, Notice, NoticeAction},
};

/// How soon to look again when another question has the dialog.
pub(super) const DIALOG_BUSY_RETRY: Duration = Duration::from_millis(500);

/// The project in the background.
pub(super) struct Away {
    /// The project's name, as its tab shows it.
    pub(super) name: SharedString,
}

pub(super) use held::Held;

impl SynaraSurface {
    /// Whether the surface's project is in the background of its window.
    pub fn is_away(&self) -> bool {
        self.away.is_some()
    }

    /// The window shows another project now: this one's page is hidden, and
    /// torn down at once unless its Agent works or waits.
    pub fn go_away(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.away = Some(Away { name });
        self.set_shown(false, cx);
        if !self.light.busy()
            && let Some(island) = &self.island
        {
            island.update(cx, |island, cx| island.hibernate(cx));
        }
    }

    /// The project is in front of the panel: what waited for it is asked
    /// now, and the page's latest checkpoint history is handed back for the
    /// History panel, which showed another project's meanwhile.
    pub fn come_back(&mut self, cx: &mut Context<Self>) -> Option<Snapshot> {
        if self.away.take().is_some() {
            self.ask_held(cx);
            self.ask_next_folder(cx);
            self.relight(cx);
        }
        self.history.clone()
    }

    /// The tab is closing: the notices announcing what waited go with the
    /// page, and so do its own. A tab moving to another window keeps them,
    /// as its page goes along.
    pub fn forget_away(&mut self, cx: &mut Context<Self>) {
        for id in self.held.drain() {
            notices::dismiss(&confirm_key(id, cx), cx);
        }
        self.forget_folder_notices(cx);
        self.forget_notices(cx);
    }

    /// A question the page asked waits on the writer: in the dialog, or for
    /// it.
    pub(super) fn holds_question(&self) -> bool {
        self.held.waits() || self.asks_folder()
    }

    /// The page's confirmation: asked in the window's dialog, once the
    /// project is in front and the confirmations it asked before are
    /// answered; announced meanwhile while the project is in the background.
    pub(super) fn confirm(&mut self, id: u64, payload: &Value, cx: &mut Context<Self>) {
        self.held.hold(id, payload.clone());
        let question = ["title", "message"]
            .iter()
            .find_map(|key| payload.get(*key).and_then(Value::as_str))
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        self.announce_question(confirm_key(id, cx), question, cx);
        self.ask_held(cx);
        self.relight(cx);
    }

    /// While the project is in the background, a notification says its
    /// Agent waits for the writer, under `key`, with the question as its
    /// detail and a button bringing the project forward.
    pub(super) fn announce_question(
        &mut self,
        key: String,
        question: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(away) = &self.away else { return };
        let mut notice = Notice::new(
            ToastLevel::Warning,
            t!(
                "The Agent in “{project}” is waiting for you",
                project = away.name
            ),
        )
        .key(key)
        .persistent()
        .action(bring_forward_action(t!("Show"), cx));
        if let Some(question) = question {
            notice = notice.detail(question);
        }
        notices::show(notice, cx);
    }

    /// Ask the next confirmation, once the project is in front and the
    /// dialog is free; its answer asks the one after.
    fn ask_held(&mut self, cx: &mut Context<Self>) {
        let front = self.away.is_none();
        let free = !crate::confirm::is_pending(cx);
        let Some((id, payload)) = self.held.next(front, free) else {
            // One timer at a time, a new one dropping the last: every
            // confirmation and answer comes here, and each would otherwise
            // keep its own running for as long as the dialog stays busy.
            if front && !free && self.held.waits_for_dialog() {
                self.dialog_retry = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(DIALOG_BUSY_RETRY).await;
                    this.update(cx, |this, cx| this.ask_held(cx)).ok();
                }));
            }
            return;
        };
        notices::dismiss(&confirm_key(id, cx), cx);
        let (answered, replaced) = (cx.entity().downgrade(), cx.entity().downgrade());
        let question = crate::structured::page_confirm(&payload, move |answer, cx| {
            // A click's answer runs inside the dialog's own update
            // (`confirm.rs`), where asking the next question, which reads
            // and replaces the dialog's, would panic: it runs after.
            let answered = answered.clone();
            cx.defer(move |cx| {
                answered
                    .update(cx, |this, cx| {
                        this.held.answered();
                        this.respond(id, Ok(answer), cx);
                        this.ask_held(cx);
                        this.relight(cx);
                    })
                    .ok();
            });
        })
        // Another question took the dialog: this one waits for it again
        // rather than count as cancelled.
        .on_replaced(move |cx| {
            replaced
                .update(cx, |this, cx| {
                    this.held.replaced(id, payload);
                    this.ask_held(cx);
                })
                .ok();
        });
        crate::confirm::ask(question, cx);
    }
}

/// A notice button that brings the surface's project forward, with the
/// Agent shown.
pub(super) fn bring_forward_action(
    label: impl Into<SharedString>,
    cx: &Context<SynaraSurface>,
) -> NoticeAction {
    let this = cx.entity().downgrade();
    NoticeAction::new(label, move |_, cx| {
        this.update(cx, |_, cx| cx.emit(SurfaceEvent::BringForward))
            .ok();
    })
}

/// The notice announcing the page's confirmation `id`: one per surface, as
/// each project's page numbers its own requests.
fn confirm_key(id: u64, cx: &Context<SynaraSurface>) -> String {
    format!("synara-confirm:{}:{id}", cx.entity_id())
}
