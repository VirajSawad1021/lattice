//! The writer's decisions on a round: turning a proposal down for another
//! try, answering the agent's question, accepting a proposal as the editor
//! applied it, and keeping the passage. An outside agent's question or
//! proposal is that agent's to read, so the in-app agent is not started on it.

use gpui::Context;
use lattice_core::project::AnnotationRevision;

use super::{
    Accepted, AnnotationRounds, Extra, model,
    queries::{requested_of, sendable},
    store,
};

impl AnnotationRounds {
    /// Turn down `id`'s proposal and ask again, with what the writer wants
    /// instead.
    pub fn retry(&mut self, id: &str, guidance: &str, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let Some(comment) = Self::find(&root, id, cx).filter(|comment| !comment.resolved) else {
            return;
        };
        let outside = comment
            .revision
            .as_ref()
            .is_some_and(|revision| revision.agent.is_some());
        let rejected = comment
            .revision
            .filter(|revision| revision.state == "proposed")
            .and_then(|revision| revision.text);
        let guidance = Some(guidance.trim().to_string()).filter(|guidance| !guidance.is_empty());
        // An outside agent's proposal is turned down to that agent, not to
        // the in-app one: the guidance goes on the note as the writer's
        // reply, which the agent's wait_for_activity returns.
        if outside {
            if let Some(guidance) = guidance {
                let author = store::author(&root, cx);
                store::store(cx).update(cx, |store, cx| {
                    store.reply(&root, id, &guidance, &author, cx);
                });
            }
            self.rejected(id, cx);
            return;
        }
        self.start(
            vec![id.to_string()],
            move |_| Extra {
                guidance: guidance.clone(),
                rejected: rejected.clone(),
            },
            cx,
        );
    }

    /// The writer's answer to the agent's question, then a revision that
    /// reads it; an outside agent's answer is kept for that agent's
    /// `wait_for_activity` instead, not yet received.
    pub fn answer(&mut self, id: &str, text: &str, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let Some(revision) = Self::find(&root, id, cx)
            .and_then(|comment| comment.revision)
            .filter(|revision| revision.state == "asked")
        else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let outside = revision.agent.is_some();
        let answered = AnnotationRevision {
            answer: Some(text.trim().to_string()),
            received: None,
            ..revision
        };
        self.record(&root, id, answered, |_| {}, cx);
        // An outside agent asked: it reads the answer itself.
        if outside {
            return;
        }
        self.start(vec![id.to_string()], |_| Extra::default(), cx);
    }

    /// Hand `id`'s note to the program connected as `program`, instead of the
    /// in-app agent: the note keeps its place, marked as addressed to it,
    /// and the program finds it with `wait_for_activity`. It joins no round,
    /// as nothing is revised here.
    pub fn send_to_program(&mut self, id: &str, program: &str, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let running = |id: &str| self.is_running(id);
        let Some(comment) = Self::find(&root, id, cx)
            .filter(model::is_note)
            .filter(|comment| sendable(comment, &running))
        else {
            return;
        };
        let revision = AnnotationRevision {
            round: 0,
            state: "requested".into(),
            original: None,
            text: None,
            reason: None,
            question: None,
            answer: None,
            error: None,
            agent: Some(program.to_string()),
            at: None,
            received: None,
        };
        self.record(&root, &comment.id, revision, |_| {}, cx);
        // A program that subscribed is woken, so it need not be inside
        // `wait_for_activity` to hear of the note.
        crate::shell::mcp_host::notify_requested(program, &root, cx);
        cx.notify();
    }

    /// Take `id`'s request back from the program; with `revise`, ask the
    /// in-app agent about the note instead.
    pub fn take_back(&mut self, id: &str, revise: bool, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        if Self::find(&root, id, cx)
            .and_then(|comment| requested_of(&comment).map(str::to_string))
            .is_none()
        {
            return;
        }
        let note = id.to_string();
        store::store(cx).update(cx, |store, cx| {
            store.commit(
                &root,
                move |notes| {
                    let Some(comment) = notes.annotations.iter_mut().find(|item| item.id == note)
                    else {
                        return false;
                    };
                    comment.revision = None;
                    comment.updated_at = model::now();
                    true
                },
                cx,
            );
        });
        if revise {
            self.revise(Some(vec![id.to_string()]), cx);
        }
        cx.notify();
    }

    /// Accept `id`'s proposal as the editor applied it, then review the next
    /// one waiting.
    pub fn accepted(&mut self, id: &str, applied: Accepted, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let Some(revision) = Self::find(&root, id, cx)
            .and_then(|comment| comment.revision)
            .filter(|revision| revision.state == "proposed")
        else {
            return;
        };
        let next = self.neighbour(Some(id), 1, cx);
        self.record(
            &root,
            id,
            AnnotationRevision {
                state: "accepted".into(),
                ..revision
            },
            move |comment| {
                comment.from = applied.from;
                comment.to = applied.to;
                comment.quote = applied.quote;
                comment.prefix = applied.prefix;
                comment.suffix = applied.suffix;
                comment.resolved = true;
            },
            cx,
        );
        self.decided(next, cx);
    }

    /// Keep `id`'s passage, then review the next proposal waiting.
    pub fn rejected(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else {
            return;
        };
        let Some(revision) = Self::find(&root, id, cx)
            .and_then(|comment| comment.revision)
            .filter(|revision| revision.state == "proposed")
        else {
            return;
        };
        let next = self.neighbour(Some(id), 1, cx);
        self.record(
            &root,
            id,
            AnnotationRevision {
                state: "rejected".into(),
                ..revision
            },
            |_| {},
            cx,
        );
        self.decided(next, cx);
    }

    fn decided(&mut self, next: Option<String>, cx: &mut Context<Self>) {
        match next {
            Some(next) => self.open_review(&next, cx),
            None => self.close_review(cx),
        }
        self.settle(cx);
    }
}
