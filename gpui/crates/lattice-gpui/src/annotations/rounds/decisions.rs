//! The writer's decisions on a round: turning a proposal down for another
//! try, answering the agent's question, accepting a proposal as the editor
//! applied it, and keeping the passage. An outside agent's question or
//! proposal is that agent's to read, so the in-app agent is not started on it.

use gpui::Context;
use lattice_core::project::AnnotationRevision;

use super::{Accepted, AnnotationRounds, Extra, store};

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
