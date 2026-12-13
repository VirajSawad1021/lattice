//! Overlay exits closed by the overlay's owner (`ModalLayer::closing`,
//! `gpui-base-popover-exit.diff`): a question put up during the import
//! conflict dialog's exit stays up, unanswered. Under Reduce Motion, Enter
//! answers the dialog at once, after its key handler has returned
//! (`ModalLayer::leave` defers it).

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::Result;
use gpui::{AsyncApp, Keystroke};
use lattice_core::project::NameConflict;
use serde_json::json;

use super::super::{Fixture, Steps};
use crate::{scenario::Run, shell::import_conflict};

/// The dialog's answer, and when it arrived.
type Answered = Rc<RefCell<Option<(Option<NameConflict>, Instant)>>>;

impl Run {
    async fn dispatch_key(&self, cx: &mut AsyncApp, keys: &'static str) -> Result<()> {
        let keystroke = Keystroke::parse(keys).map_err(|error| anyhow::anyhow!("{error}"))?;
        self.with_window(cx, move |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })
    }

    pub(super) async fn overlay_exits(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        _: &Fixture,
    ) -> Result<()> {
        // The dialog: Enter answers Keep both once the exit has run.
        let answered: Answered = Rc::default();
        let record = answered.clone();
        cx.update(|cx| {
            import_conflict::ask(
                vec!["main.tex".into()],
                String::new(),
                move |choice, _, _| *record.borrow_mut() = Some((choice, Instant::now())),
                cx,
            )
        });
        self.flushed(cx).await;
        self.dispatch_key(cx, "enter").await?;
        // The first question has to be gone before the next goes up.
        let settled = answered.clone();
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| {
            settled.borrow().is_some() && import_conflict::install(cx).read(cx).asking().is_none()
        })
        .await;

        // A second question put up during the first's exit takes the
        // dialog's place: the first's answer reaches neither, and the
        // second stays up, unanswered.
        let first: Answered = Rc::default();
        let second: Answered = Rc::default();
        let record = first.clone();
        cx.update(|cx| {
            import_conflict::ask(
                vec!["main.tex".into()],
                String::new(),
                move |choice, _, _| *record.borrow_mut() = Some((choice, Instant::now())),
                cx,
            )
        });
        self.flushed(cx).await;
        self.dispatch_key(cx, "enter").await?;
        // Asked straight after the Enter, so it lands inside the exit
        // however slowly the window draws.
        let record = second.clone();
        cx.update(|cx| {
            import_conflict::ask(
                vec!["refs.bib".into()],
                String::new(),
                move |choice, _, _| *record.borrow_mut() = Some((choice, Instant::now())),
                cx,
            )
        });
        self.real_time(
            cx,
            Duration::from_millis(400),
            "dialog exit window negative check",
        )
        .await;
        let first_answered = first.borrow().is_some();
        let second_answered = second.borrow().is_some();
        let still_asking = cx.update(|cx| import_conflict::install(cx).read(cx).asking().is_some());
        steps.check(
            "a question put up during the import conflict dialog's exit stays up, unanswered",
            !first_answered && !second_answered && still_asking,
            json!({
                "first_answered": first_answered,
                "second_answered": second_answered,
                "second_up": still_asking,
            }),
        );
        self.dispatch_key(cx, "escape").await?;
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            import_conflict::install(cx).read(cx).asking().is_none()
        })
        .await;

        // Under Reduce Motion there is no exit to play, so the answer comes
        // at once, but not from inside the dialog's own key handler: that
        // handler is an update of the dialog, and the answer updates it
        // again (it aborted the app with "already being updated").
        let reduced: Answered = Rc::default();
        let record = reduced.clone();
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            import_conflict::ask(
                vec!["main.tex".into()],
                String::new(),
                move |choice, _, _| *record.borrow_mut() = Some((choice, Instant::now())),
                cx,
            )
        });
        self.flushed(cx).await;
        let pressed = Instant::now();
        let dispatched = self.dispatch_key(cx, "enter").await;
        self.flushed(cx).await;
        cx.update(|cx| cx.set_reduce_motion(false));
        dispatched?;
        let answer = *reduced.borrow();
        let asking = cx.update(|cx| import_conflict::install(cx).read(cx).asking().is_some());
        steps.check(
            "under Reduce Motion, Enter on the import conflict dialog answers Keep both at once and closes it",
            answer.map(|(choice, _)| choice) == Some(Some(NameConflict::KeepBoth)) && !asking,
            json!({
                "answer": answer.map(|(choice, _)| format!("{choice:?}")),
                "answer_after_ms": answer.map(|(_, at)| at.duration_since(pressed).as_millis()),
                "still_asking": asking,
            }),
        );

        Ok(())
    }
}
