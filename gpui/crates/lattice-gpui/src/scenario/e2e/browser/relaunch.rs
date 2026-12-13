//! The Browser panel after a quit (`super`): the `browser-relaunch`
//! scenario, which `script/e2e` runs on the `HOME` of an `e2e` run that
//! checked the panel.

use std::{cell::RefCell, rc::Rc, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{LinkDestination, SettingsTab};
use serde_json::{Value, json};

use super::{super::Steps, site::Site};
use crate::{browser_panel::store, notices, scenario::Run, settings, shell::browser_flow::VIEW};

impl Run {
    /// The `browser-relaunch` scenario, which `script/e2e` runs after an
    /// `e2e` run that checked the Browser panel, on the same `HOME`: the
    /// panel's page is still signed in to the test site after the quit,
    /// Settings' Clear Website Data signs it out, and the run's own store
    /// (`browser_panel/store.rs`, derived from `HOME`) is deleted.
    pub(in crate::scenario) async fn browser_relaunch(&self, cx: &mut AsyncApp) -> Result<Value> {
        let mut steps = Steps::new(self);
        self.root(cx).await?;
        let site = Site::start()?;
        let panel = cx.update(|cx| self.shell.read(cx).browser_panel());
        let account = site.url("/account");
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_agent_link(&account, Some(LinkDestination::Panel), window, cx)
            })
        })?;
        let page = self.browser_page(cx, &panel, "Account").await;
        self.browser_shot(cx, "browser-signed-in").await?;
        steps.check(
            "after a quit and a relaunch on the same HOME, the Browser panel's page is still signed in to the test site",
            page["state"] == "signed in" && site.signed_in("/account") == Some(true),
            json!({ "page": page, "cookie_sent": site.signed_in("/account") }),
        );

        // Settings' Clear Website Data, found as a writer would, then
        // pressed as its button calls it.
        let stack = cx.update(notices::install);
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::AgentDisplay), window, cx)
            })
        })?;
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            shell.read(cx).settings.is_some()
        })
        .await;
        let mut row = false;
        if let Some(dialog) = cx.update(|cx| self.shell.read(cx).settings.clone()) {
            let entry = cx.update(|cx| {
                let entries = settings::search::entries(dialog.read(cx).has_project(), None);
                settings::search::search(&entries, "cookies")
                    .into_iter()
                    .next()
            });
            if let Some(entry) = entry {
                cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_entry(entry, cx)));
            }
            row = self
                .wait_for(cx, Duration::from_secs(3), |_, cx| {
                    dialog.read(cx).revealed_row() == Some("browser-clear-data")
                })
                .await;
        }
        let asked = site.count("/account");
        cx.update(crate::browser_panel::clear_website_data);
        let told = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                stack
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|title| &**title == "Website data cleared")
            })
            .await;
        let reloaded = self
            .wait_for(cx, Duration::from_secs(10), |_, _| {
                site.count("/account") > asked
            })
            .await;
        let page = self.browser_page(cx, &panel, "Account").await;
        steps.check(
            "Settings search finds Clear Website Data, which empties the Browser panel's store, says so, and its page loads again signed out",
            row && told
                && reloaded
                && page["state"] == "signed out"
                && site.signed_in("/account") == Some(false),
            json!({ "row": row, "notice": told, "reloaded": reloaded, "page": page }),
        );
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.close_settings(cx))
        })?;

        // The run's store goes once no page uses it, as WebKit requires; its
        // web content process lets go of the store a moment after the page
        // is let go, so a refusal is asked again, at most five times.
        // `hibernate` does nothing while the island is active, and the dock
        // marks a hidden panel inactive only on a later frame, so the page
        // is let go after that, and again before each ask.
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.hide_view(VIEW, cx))
        })?;
        let island = cx.update(|cx| panel.read(cx).island().clone());
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            !island.read(cx).is_active()
        })
        .await;
        let mut removed = false;
        for attempt in 0..5 {
            if attempt > 0 {
                self.real_time(cx, Duration::from_secs(1), "retry removing web store")
                    .await;
            }
            cx.update(|cx| island.update(cx, |island, cx| island.hibernate(cx)));
            let answer: Rc<RefCell<Option<bool>>> = Rc::default();
            let into = answer.clone();
            cx.update(|cx| {
                lattice_webview::remove_web_store(store::identifier(cx), cx, move |gone, _| {
                    *into.borrow_mut() = Some(gone)
                })
            });
            self.wait_for(cx, Duration::from_secs(5), |_, _| answer.borrow().is_some())
                .await;
            removed = *answer.borrow() == Some(true);
            if removed {
                break;
            }
        }
        steps.check(
            "the run's own website data store is deleted once no page uses it",
            removed,
            json!({ "removed": removed }),
        );
        drop(site);
        steps.check_foreground(self);
        let passed = steps.0.iter().all(|step| step["passed"] == true);
        Ok(json!({ "scenario": "browser-relaunch", "passed": passed, "steps": steps.0 }))
    }
}
