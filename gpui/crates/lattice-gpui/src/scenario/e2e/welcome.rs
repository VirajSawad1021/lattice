//! The home page's welcome writing (`welcome/plan.rs`, `welcome/lettering.rs`,
//! `welcome.rs`):
//!
//! - which launch owes it, over a state folder kept on disk as the app keeps
//!   it: a first launch (new-user page), an update from 0.20.14 (updated
//!   page), the relaunch after it was seen (none), 0.30.0 to 0.30.1 (none:
//!   the notice only), the classic app replaced (updated page) and a scripted
//!   run (none, nothing written);
//! - this run's own launch owing nothing, as a scripted run's does;
//! - the page writing and holding its buttons back, a click skipping it, and
//!   the page seen only once it has written through and the writer leaves.
//!
//! With `LATTICE_E2E_SHOTS=DIR` (and the `offscreen-shots` feature) it saves
//! the window mid-writing and finished.

use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::{
    scenario::Run,
    welcome::plan::{self, Launch, Owing, Variant},
};

const FLAGGED: &[&str] = &["0.30.0"];

fn launch<'a>(running: &'a str, classic: bool, scripted: bool) -> Launch<'a> {
    Launch {
        running,
        replaced_classic: classic,
        flagged: FLAGGED,
        scripted,
    }
}

impl Run {
    async fn welcome(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let root = cx
            .update(|cx| self.shell.read(cx).root(cx))
            .context("a project is open")?;
        let state =
            std::env::temp_dir().join(format!("lattice-e2e-welcome-{}", std::process::id()));
        std::fs::remove_dir_all(&state).ok();
        // The update notice moves `last-run-version` after each decision.
        let record = |version: &str| std::fs::write(state.join("last-run-version"), version);
        let kind = |owed: Option<plan::Pending>| owed.map(|pending| pending.variant);

        let first = kind(plan::decide_in(&state, &launch("0.30.0", false, false)));
        steps.check(
            "a first launch on a new install owes the new-user page",
            first == Some(Variant::NewUser),
            json!({ "owed": format!("{first:?}") }),
        );
        record("0.30.0")?;
        let again = kind(plan::decide_in(&state, &launch("0.30.0", false, false)));
        steps.check(
            "a relaunch before the page was seen owes it again",
            again == Some(Variant::NewUser),
            json!({ "owed": format!("{again:?}") }),
        );
        plan::mark_seen(&state, "0.30.0");
        record("0.30.0")?;
        let relaunch = kind(plan::decide_in(&state, &launch("0.30.0", false, false)));
        steps.check(
            "a relaunch after it was seen owes nothing",
            relaunch.is_none(),
            json!({ "owed": format!("{relaunch:?}") }),
        );

        std::fs::remove_dir_all(&state).ok();
        std::fs::create_dir_all(&state)?;
        record("0.20.14")?;
        let update = kind(plan::decide_in(&state, &launch("0.30.0", false, false)));
        steps.check(
            "an update from 0.20.14 to 0.30.0 owes the updated page",
            update == Some(Variant::Updated),
            json!({ "owed": format!("{update:?}") }),
        );
        plan::mark_seen(&state, "0.30.0");
        record("0.30.0")?;
        let patch = kind(plan::decide_in(&state, &launch("0.30.1", false, false)));
        steps.check(
            "0.30.0 to 0.30.1 owes nothing, the update notice only",
            patch.is_none(),
            json!({ "owed": format!("{patch:?}") }),
        );

        std::fs::remove_dir_all(&state).ok();
        let classic = kind(plan::decide_in(&state, &launch("0.30.0", true, false)));
        steps.check(
            "the first launch in place of the classic app owes the updated page",
            classic == Some(Variant::Updated),
            json!({ "owed": format!("{classic:?}") }),
        );

        std::fs::remove_dir_all(&state).ok();
        let scripted = kind(plan::decide_in(&state, &launch("0.30.0", false, true)));
        steps.check(
            "a scripted run owes nothing and writes nothing",
            scripted.is_none() && !state.exists(),
            json!({ "owed": format!("{scripted:?}"), "wrote": state.exists() }),
        );
        let this_run_owes = cx.update(|cx| plan::is_owed(cx));
        steps.check(
            "this scripted run's own launch owes no welcome",
            !this_run_owes,
            json!({ "owed": this_run_owes }),
        );

        // The page itself, in this window.
        std::fs::remove_dir_all(&state).ok();
        std::fs::create_dir_all(&state)?;
        let owing = Owing {
            variant: Variant::Updated,
            version: "0.30.0".into(),
            state_dir: Some(state.clone()),
        };
        std::fs::write(state.join("welcome-pending"), "updated 0.30.0")?;
        // Under Reduce motion the page is written at once (`Welcome::write`),
        // and GitHub's macOS runners turn it on: the pen is given motion for
        // these steps, and the run's own choice put back after them.
        let reduced = cx.update(|cx| cx.reduce_motion());
        cx.update(|cx| cx.set_reduce_motion(false));
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_welcome(None, window, cx));
            if let Some(welcome) = shell.read(cx).welcome().cloned() {
                welcome.update(cx, |welcome, cx| {
                    welcome.owe(owing, cx);
                    welcome.write(cx);
                });
            }
        })?;
        self.real_time(cx, Duration::from_millis(600), "pen writing time running")
            .await;
        // Read before the shot, whose saving takes time of its own: the
        // check is of the pen 0.6 s in.
        let writing = cx.update(|cx| {
            self.shell
                .read(cx)
                .welcome()
                .is_some_and(|welcome| welcome.read(cx).is_writing())
        });
        self.welcome_shot(cx, "welcome-writing").await;
        steps.check(
            "the pen is still writing 0.6 s in",
            writing,
            json!({ "writing": writing }),
        );
        self.real_time(cx, Duration::from_millis(3000), "pen writing time running")
            .await;
        let (written, variant) = cx.update(|cx| {
            let welcome = self.shell.read(cx).welcome().map(|w| w.read(cx));
            (
                welcome.is_some_and(|welcome| !welcome.is_writing()),
                welcome.and_then(|welcome| welcome.variant()),
            )
        });
        cx.update(|cx| cx.set_reduce_motion(reduced));
        steps.check(
            "the page has written through after about three seconds, as the updated page",
            written && variant == Some(Variant::Updated),
            json!({ "written": written, "variant": format!("{variant:?}") }),
        );
        self.welcome_shot(cx, "welcome-written").await;
        let before_leaving = state.join("welcome-pending").exists();
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.open_project(root.clone(), window, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(5), |_, _| {
            state.join("welcome-seen-version").exists()
        })
        .await;
        let seen = std::fs::read_to_string(state.join("welcome-seen-version")).ok();
        steps.check(
            "leaving the page after it wrote through records it seen",
            before_leaving
                && !state.join("welcome-pending").exists()
                && seen.as_deref() == Some("0.30.0"),
            json!({ "before": before_leaving, "seen": seen }),
        );
        std::fs::remove_dir_all(&state).ok();
        Ok(())
    }

    async fn welcome_shot(&self, cx: &mut AsyncApp, name: &str) {
        if std::env::var_os("LATTICE_E2E_SHOTS").is_none() {
            return;
        }
        self.snapshot(cx, name).await;
    }
}

/// This file's registration as the e2e module `welcome`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 102,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/welcome.rs",
        "gpui/crates/lattice-gpui/src/welcome/",
        "gpui/crates/lattice-gpui/src/shell/welcome_flow.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.welcome(cx, steps)),
};
