//! The notice stack, as the Tauri app's toast stack behaves
//! (`notices.rs`, `notices/stack.rs`): four cards at most, a repeat
//! collapsing into the card that shows it, the clocks holding under the
//! pointer, a swipe off the side, an
//! error's Copy, a running operation's bar, and the TeX package reminder
//! with the update it starts.

use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Bounds, Pixels, point, px};
use lattice_ui::components::{ToastLevel, ToastProgress};
use serde_json::json;

use super::{Fixture, Steps};
use crate::{
    native,
    notices::{self, Notice},
    scenario::Run,
};

impl Run {
    async fn notices(&self, cx: &mut AsyncApp, steps: &mut Steps, fixture: &Fixture) -> Result<()> {
        let stack = cx.update(notices::install);
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));
        let show = |notice: Notice, cx: &mut AsyncApp| cx.update(|cx| notices::show(notice, cx));

        for n in 1..=5 {
            show(
                Notice::new(ToastLevel::Info, format!("Stack check {n}"))
                    .source("E2E")
                    .persistent(),
                cx,
            );
            self.flushed(cx).await;
        }
        self.settled(cx, |cx| stack.read(cx).titles()).await;
        let titles = cx.update(|cx| stack.read(cx).titles());
        steps.check(
            "the stack keeps four notices, the newest in front, and lets the oldest go",
            titles
                == [
                    "Stack check 2",
                    "Stack check 3",
                    "Stack check 4",
                    "Stack check 5",
                ],
            json!({ "titles": titles }),
        );
        show(
            Notice::new(ToastLevel::Info, "Stack check 3")
                .source("E2E")
                .persistent(),
            cx,
        );
        self.flushed(cx).await;
        let titles = cx.update(|cx| stack.read(cx).titles());
        steps.check(
            "a repeat of a notice still showing updates its card instead of stacking a copy",
            titles.len() == 4 && titles.iter().filter(|t| &***t == "Stack check 3").count() == 1,
            json!({ "titles": titles }),
        );

        // Asked for: the card as far from the window's bottom edge as from
        // its right edge, at the default bottom-right place.
        let native = self.native(cx)?;
        let _front = self.focused(cx, "notices").await?;
        let viewport = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let card = self.drawn_front(cx).await?;
        let right = f32::from(viewport.width - card.right());
        let bottom = f32::from(viewport.height - card.bottom());
        steps.check(
            "the front card stands as far from the window's bottom edge as from its right edge",
            (right - bottom).abs() < 0.5,
            json!({ "right": right, "bottom": bottom, "card": format!("{card:?}") }),
        );
        self.snapshot(cx, "notice-stack").await;

        // The pointer on the stack, whose clocks then hold.
        native::send_mouse(native, native::Mouse::Moved, card.center())?;
        self.flushed(cx).await;

        // The clocks hold while the pointer is on the stack.
        show(
            Notice::new(ToastLevel::Success, "Stack check held")
                .source("E2E")
                .timeout(Duration::from_secs(1)),
            cx,
        );
        self.real_time(
            cx,
            Duration::from_millis(1500),
            "notice clock holds while hovered",
        )
        .await;
        let held = cx.update(|cx| {
            stack
                .read(cx)
                .titles()
                .iter()
                .any(|t| &**t == "Stack check held")
        });
        native::send_mouse(native, native::Mouse::Moved, point(px(40.), px(120.)))?;
        let collapsed = self
            .wait_for(cx, Duration::from_secs(1), |_, cx| {
                !stack.read(cx).expanded()
            })
            .await;
        let expired = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                !stack
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|t| &**t == "Stack check held")
            })
            .await;
        steps.check(
            "a notice's clock holds while the stack is hovered and runs out once the pointer leaves",
            held && collapsed && expired,
            json!({ "held": held, "collapsed": collapsed, "expired": expired }),
        );

        // A swipe to the right past 40px takes the front card off that side.
        self.settled(cx, |cx| format!("{:?}", stack.read(cx).cards()))
            .await;
        let cards = cx.update(|cx| stack.read(cx).cards());
        let front_title = cards.first().map(|card| card.title.clone());
        let start = self.drawn_front(cx).await?.center();
        native::send_mouse(native, native::Mouse::Moved, start)?;
        self.flushed(cx).await;
        // The press lands on the cards' hitboxes as last drawn, and the
        // runner's llvmpipe presents at 240–430 ms a frame, so a pause does
        // not mean the fanned-out stack has been drawn: wait for its cards
        // to rest in a drawn frame.
        self.settled(cx, |cx| format!("{:?}", stack.read(cx).cards()))
            .await;
        native::send_mouse(native, native::Mouse::Down, start)?;
        // The drag's own listeners go in with the frame after the press
        // (`NoticeStack::begin_swipe`); at 240–430 ms a frame the moves
        // below would all come before it. Three ticks: the press is read
        // in the first, and a whole frame draws after it.
        self.frame_ticks(cx, 3).await;
        for step in 1..=8 {
            self.flushed(cx).await;
            native::send_mouse(
                native,
                native::Mouse::Dragged,
                point(start.x + px(step as f32 * 10.), start.y),
            )?;
        }
        // The card's exit (160 ms) is watched for as the stack takes the
        // card down, not polled: on Linux CI one frame takes llvmpipe longer
        // than the exit to present (`Run::frame_ticks`), so the exit can
        // start and end between two polls, and the release is read only
        // after the frame being presented.
        let exited = std::rc::Rc::new(std::cell::Cell::new(false));
        let _watch = cx.update(|cx| {
            let exited = exited.clone();
            let front = front_title.clone();
            cx.observe(&stack, move |stack, cx| {
                let stack = stack.read(cx);
                if stack.leaving() > 0
                    && front
                        .as_ref()
                        .is_some_and(|front| !stack.titles().iter().any(|t| t == front))
                {
                    exited.set(true);
                }
            })
        });
        native::send_mouse(native, native::Mouse::Up, point(start.x + px(80.), start.y))?;
        let leaving = self
            .wait_for(cx, Duration::from_secs(1), |_, _| exited.get())
            .await;
        self.settled(cx, |cx| stack.read(cx).titles()).await;
        let titles = cx.update(|cx| stack.read(cx).titles());
        steps.check(
            "swiping a card to the right past 40px dismisses it with its exit",
            leaving
                && front_title
                    .as_ref()
                    .is_some_and(|front| !titles.iter().any(|t| &**t == front)),
            json!({ "front": front_title, "leaving": leaving, "titles": titles }),
        );
        native::send_mouse(native, native::Mouse::Moved, point(px(40.), px(120.)))?;

        // An error offers Copy with its title and detail; a running
        // operation's bar moves until its outcome replaces it.
        show(
            Notice::new(ToastLevel::Error, "Stack check failed").detail("The reason"),
            cx,
        );
        show(
            Notice::new(ToastLevel::Info, "Stack check running")
                .progress(ToastProgress::Fraction(0.1))
                .key("stack-check-run"),
            cx,
        );
        cx.update(|cx| {
            notices::update_progress("stack-check-run", ToastProgress::Fraction(0.6), cx)
        });
        self.settled(cx, |cx| format!("{:?}", stack.read(cx).cards()))
            .await;
        let cards = cx.update(|cx| stack.read(cx).cards());
        let copy = cards
            .iter()
            .find(|card| card.title == "Stack check failed")
            .and_then(|card| card.copy.clone());
        let progress = cards
            .iter()
            .find(|card| card.title == "Stack check running")
            .and_then(|card| card.progress);
        show(
            Notice::new(ToastLevel::Success, "Stack check done").key("stack-check-run"),
            cx,
        );
        self.flushed(cx).await;
        let titles = cx.update(|cx| stack.read(cx).titles());
        steps.check(
            "an error carries Copy with its title and detail, and a running notice's bar moves until its outcome replaces it",
            copy.as_deref() == Some("Stack check failed\nThe reason")
                && progress.is_some_and(|share| (share - 0.6).abs() < 1e-3)
                && titles.iter().any(|t| &**t == "Stack check done")
                && !titles.iter().any(|t| &**t == "Stack check running"),
            json!({ "copy": copy, "progress": progress, "titles": titles }),
        );
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));

        // A copy whose control is gone says so for 1.8 s, one card however
        // often it repeats; a saved file says where and offers Show in Finder.
        cx.update(|cx| notices::copied("Copied", cx));
        cx.update(|cx| notices::copied("Copied", cx));
        self.flushed(cx).await;
        let copied_now = cx.update(|cx| stack.read(cx).titles());
        self.real_time(cx, Duration::from_millis(2300), "copied notice times out")
            .await;
        let copied_later = cx.update(|cx| stack.read(cx).titles());
        cx.update(|cx| notices::saved("/tmp/lattice-e2e-saved.zip", cx));
        self.flushed(cx).await;
        let saved_card = cx
            .update(|cx| stack.read(cx).cards())
            .into_iter()
            .find(|card| card.title.starts_with("Saved to "));
        steps.check(
            "a copy with no control left shows one Copied card that goes after 1.8 s, and a saved file shows Saved to its path with Show in Finder",
            copied_now.iter().filter(|t| &***t == "Copied").count() == 1
                && !copied_later.iter().any(|t| &**t == "Copied")
                && saved_card.as_ref().is_some_and(|card| {
                    card.title == "Saved to /tmp/lattice-e2e-saved.zip"
                        && card.actions == ["Show in Finder".to_string()]
                }),
            json!({ "now": copied_now, "later": copied_later, "saved": saved_card.map(|card| (card.title, card.actions)) }),
        );
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));

        // A copy button that stays shows its check for 1.6 s.
        cx.update(|cx| lattice_ui::copy_flash::mark("e2e-flash", cx));
        let during = cx.update(|cx| lattice_ui::copy_flash::active("e2e-flash", cx));
        self.real_time(cx, Duration::from_millis(1800), "copy flash timer runs out")
            .await;
        let after = cx.update(|cx| lattice_ui::copy_flash::active("e2e-flash", cx));
        steps.check(
            "a copy control that stays on screen shows its check for 1.6 s, then goes back",
            during && !after,
            json!({ "during": during, "after": after }),
        );

        self.tex_reminder(cx, steps, fixture).await
    }

    /// The daily check's reminder, its Update and the notice that follows
    /// the update to its end (on the stand-in installer).
    async fn tex_reminder(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        fixture: &Fixture,
    ) -> Result<()> {
        let stack = cx.update(notices::install);
        fixture.stub.set_packages_outdated();
        let center = cx.update(crate::build::tex_setup::center::install);
        cx.update(|cx| center.update(cx, |center, cx| center.check_package_updates(false, cx)));
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            !center.read(cx).packages().checking
        })
        .await;
        let reminder = cx.update(|cx| crate::build::tex_setup::reminder::reminder(cx));
        if let Some(reminder) = &reminder {
            cx.update(|cx| reminder.update(cx, |reminder, cx| reminder.remind(cx)));
        }
        self.flushed(cx).await;
        let title = "Your TeX packages are out of date";
        let cards = cx.update(|cx| stack.read(cx).cards());
        let shown = cards
            .iter()
            .find(|card| card.title == title)
            .map(|card| card.actions.clone());
        let answered = self.with_window(cx, |_, window, cx| {
            stack.update(cx, |stack, cx| {
                stack.answer(title, "Update TeX packages", window, cx)
            })
        })?;
        let updated = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                stack
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|t| &**t == "TeX packages updated. Build again to use them.")
            })
            .await;
        let titles = cx.update(|cx| stack.read(cx).titles());
        steps.check(
            "the TeX package reminder offers Update and Later, and an update started from it reports its end in a notice (stand-in installer)",
            shown.as_ref().is_some_and(|actions| {
                actions == &["Update TeX packages".to_string(), "Later".to_string()]
            }) && answered
                && updated
                && !titles.iter().any(|t| &**t == title)
                && fixture.stub.calls().iter().any(|call| call == "update_packages"),
            json!({ "actions": shown, "answered": answered, "updated": updated, "titles": titles }),
        );
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));
        Ok(())
    }

    /// The front card's bounds in the window as the next frame draws them,
    /// from the card's parity probe.
    pub(super) async fn drawn_front(&self, cx: &mut AsyncApp) -> Result<Bounds<Pixels>> {
        lattice_ui::parity::enable();
        // A card no longer in front keeps its last bounds until forgotten.
        lattice_ui::parity::forget(FRONT);
        self.with_window(cx, |_, window, _| window.refresh())?;
        let front = |_: &mut gpui::App| {
            lattice_ui::parity::regions()
                .get(FRONT)
                .and_then(|region| region.bounds)
        };
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| front(cx).is_some())
            .await;
        cx.update(front)
            .context("the front notice card was not drawn")
    }
}

/// The front card's parity region (`notices/stack.rs`).
const FRONT: &str = "toast/front";

/// This file's registration as the e2e module `notices` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    // Before build_flow's doctor runs the stand-in's update (`Repair`).
    rank: 90,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/notices.rs",
        "gpui/crates/lattice-gpui/src/notices",
        "gpui/crates/lattice-gpui/src/build/tex_setup/reminder.rs",
        "gpui/crates/lattice-ui/src/components/toast.rs",
        "gpui/crates/lattice-ui/src/motion.rs",
        "gpui/crates/lattice-ui/src/attention.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.notices(cx, steps, fixture)),
};
