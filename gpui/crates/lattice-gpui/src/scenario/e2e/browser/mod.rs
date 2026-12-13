//! The Browser panel (`gpui/docs/browser.md`), end to end, on a test site
//! this module serves on `127.0.0.1` and stops when it is done, with a
//! stand-in in the system's place for what the panel hands on
//! (`opener::stand_in`):
//!
//! - Settings › Editor & builds offers Open links in, with the default
//!   browser chosen, and the panel's website data, and a search's reveal
//!   lands on the row;
//! - with the Browser panel chosen there, an Agent link opens in a Browser
//!   panel docked right of the editor and left of the PDF, kept in the
//!   layout the window saves, and a second link (the host's `openUrl`)
//!   loads in the same panel;
//! - a link the writer's Open link in menu sends to the default browser
//!   goes there, and one it sends to the panel loads there whatever the
//!   setting, and the test site sees the sign-in cookie it set;
//! - the page gets nothing of Lattice; the bar's Back, Forward and Reload
//!   move it;
//! - a `mailto:` link the page follows reaches the stand-in only once the
//!   writer answers Open on the notice that asks, a download is saved in
//!   `HOME`'s Downloads with the page's sign-in, and a popup loads in the
//!   panel, no window opened;
//! - the command palette opened over the page is above it and takes the
//!   pointer there (AppKit's own hit test, `native::hits_web_page`), its
//!   Show or hide the Browser hides the panel, the toggle brings it back
//!   on its page, and the bar's Close hides it again;
//! - a link Papers opens, as the window's other links (a PDF's, a
//!   preview's, the terminal's) do through `browser_flow::open_link`,
//!   follows the same setting: the panel brought back with the page, or
//!   the default browser.
//!
//! `script/e2e` then launches the app again on the same `HOME`
//! ([`Run::browser_relaunch`]): the page is still signed in, Clear Website
//! Data in Settings signs it out, and the run's store is deleted.
//!
//! The Agent's page posts `agent:open-link` as its bridge's `openLink` does
//! for Synara's `synara:open-external`: a scratch run has no Synara
//! runtime, so no chat draws a link to click.

#![cfg(target_os = "macos")]

mod relaunch;
mod site;

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Entity, Pixels};
use lattice_settings::{Choice as _, LinkDestination, SettingsTab};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::Steps;
use crate::{
    browser_panel::{BrowserPanel, BrowserPanelEvent, ToggleBrowserPanel},
    native,
    scenario::Run,
    settings,
    shell::{browser_flow::VIEW, trellis_layout},
};
use site::Site;

/// The page's title, its `#state` line and its address.
const PAGE: &str = "JSON.stringify({ title: document.title, \
     state: (document.getElementById('state') || {}).textContent || null, \
     address: location.href })";

/// What of Lattice a page could reach: the islands' bridge and the message
/// handler it posts through, and the Tauri app's IPC.
const BRIDGE: &str = "JSON.stringify({ host: typeof window.latticeHost, \
     island: typeof window.__latticeIsland, tauri: typeof window.__TAURI_INTERNALS__, \
     handler: !!(window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ipc) })";

/// The palette's row for the panel (`shell/browser_flow.rs`), in the
/// scenario's English.
const TOGGLE_ROW: &str = "Show or hide the Browser";

impl Run {
    async fn browser_module(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let chosen = cx.update(|cx| settings::get(cx).link_destination);
        let site = Site::start()?;
        let handed: Rc<RefCell<Vec<String>>> = Rc::default();
        let into = handed.clone();
        cx.update(|cx| {
            crate::opener::stand_in(
                move |url| {
                    into.borrow_mut().push(url.to_string());
                    Ok(())
                },
                cx,
            )
        });
        let result = self.browser_checks(cx, steps, &site, &handed).await;
        cx.update(crate::opener::give_back);
        cx.update(|cx| settings::update(cx, |s| s.link_destination = chosen));
        result
    }

    async fn browser_checks(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        site: &Site,
        handed: &Rc<RefCell<Vec<String>>>,
    ) -> Result<()> {
        self.browser_setting(cx, steps).await?;
        // The writer chooses the Browser panel, as the row's menu does.
        cx.update(|cx| settings::update(cx, |s| s.link_destination = LinkDestination::Panel));

        // From the default layout, the editor and the PDF where a writer's
        // first window has them.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.reset_layout(window, cx))
        })?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", false, window, cx))
        })?;
        self.settle_workspace(cx).await?;
        let surface = cx.update(|cx| self.shell.read(cx).agent.panel.read(cx).surface().clone());
        let drawn = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                surface.read(cx).is_drawn()
            })
            .await;
        let Some(agent) = cx.update(|cx| surface.read(cx).island().cloned()) else {
            steps.check(
                "the Agent panel hosts the Agent island, which sends the Browser panel its links",
                false,
                json!({ "drawn": drawn }),
            );
            return Ok(());
        };
        let panel = cx.update(|cx| self.shell.read(cx).browser_panel());

        // An Agent link, sent nowhere by its menu: the setting's panel.
        let sign_in = site.url("/sign-in");
        self.browser_agent_link(cx, &agent, &sign_in, None).await;
        let page = self.browser_page(cx, &panel, "Signed in").await;
        self.settle_workspace(cx).await?;
        let placed = self.browser_placement(cx);
        self.browser_shot(cx, "browser-docked").await?;
        steps.check(
            "with the Browser panel chosen, an Agent link opens in a Browser panel docked right of the editor and left of the PDF, kept in the layout the window saves",
            page["title"] == "Signed in"
                && placed["between"] == true
                && placed["saved"] == true
                && handed.borrow().is_empty(),
            json!({ "page": page, "placement": placed, "handed": handed.borrow().clone() }),
        );

        // A second link, through the host's own `openUrl`: the same panel.
        let before = self.browser_panel_place(cx);
        let second = site.url("/second");
        self.evaluate(
            cx,
            &agent,
            &format!(
                "(() => {{ window.__TAURI_INTERNALS__.invoke('plugin:opener|open_url', {{ url: {} }}).catch(() => {{}}); return true; }})()",
                json!(second)
            ),
        )
        .await;
        let page = self.browser_page(cx, &panel, "Second page").await;
        let after = self.browser_panel_place(cx);
        steps.check(
            "a second link, the host's own openUrl, loads in the same Browser panel",
            page["title"] == "Second page" && before.0.is_some() && before == after,
            json!({ "page": page, "before": before, "after": after }),
        );

        // The link's own menu sends one link to the default browser.
        let elsewhere = site.url("/elsewhere");
        self.browser_agent_link(cx, &agent, &elsewhere, Some("external"))
            .await;
        let reached = self
            .wait_for(cx, Duration::from_secs(3), |_, _| {
                handed.borrow().contains(&elsewhere)
            })
            .await;
        let page = self.browser_page(cx, &panel, "Second page").await;
        steps.check(
            "a link the writer's Open link in menu sends to the default browser goes there, and the panel keeps its page",
            reached && page["title"] == "Second page" && site.count("/elsewhere") == 0,
            json!({ "handed": handed.borrow().clone(), "page": page }),
        );

        let island = cx.update(|cx| panel.read(cx).island().clone());
        let bridge = self.evaluate(cx, &island, BRIDGE).await;
        steps.check(
            "the Browser panel's page gets nothing of Lattice: no bridge, message handler or IPC",
            bridge["host"] == "undefined"
                && bridge["island"] == "undefined"
                && bridge["tauri"] == "undefined"
                && bridge["handler"] == false,
            bridge.clone(),
        );

        self.browser_history(cx, steps, site, &panel).await;
        self.browser_hand_offs(cx, steps, site, &panel, handed)
            .await?;

        // The menu sends a link to the panel over the default-browser setting.
        cx.update(|cx| settings::update(cx, |s| s.link_destination = LinkDestination::External));
        let account = site.url("/account");
        self.browser_agent_link(cx, &agent, &account, Some("panel"))
            .await;
        let page = self.browser_page(cx, &panel, "Account").await;
        steps.check(
            "a link the writer's Open link in menu sends to the Browser panel loads there whatever the setting, and the test site sees the sign-in cookie it set",
            page["state"] == "signed in"
                && site.signed_in("/account") == Some(true)
                && !handed.borrow().contains(&account),
            json!({ "page": page, "cookie_sent": site.signed_in("/account") }),
        );

        self.browser_over_and_toggle(cx, steps, &panel, &island, &account)
            .await?;
        self.browser_window_link(cx, steps, site, &panel, handed)
            .await;
        Ok(())
    }

    /// A web link the window follows outside the Agent, through Papers'
    /// `open_link` as a row's or the reader's link calls it: with the panel
    /// chosen it loads there and brings the closed panel back; with the
    /// default browser chosen it goes there and the panel keeps its page.
    async fn browser_window_link(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        site: &Site,
        panel: &Entity<BrowserPanel>,
        handed: &Rc<RefCell<Vec<String>>>,
    ) {
        let paper = site.url("/paper");
        cx.update(|cx| settings::update(cx, |s| s.link_destination = LinkDestination::Panel));
        cx.update(|cx| crate::papers::model::open_link(&paper, cx));
        let shown = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).view_on_screen(VIEW, cx)
            })
            .await;
        let page = self.browser_page(cx, panel, "Paper").await;
        steps.check(
            "with the Browser panel chosen, a link Papers opens loads in the Browser panel and brings the closed panel back, as a PDF's, a preview's and the terminal's links do",
            shown && page["title"] == "Paper" && !handed.borrow().contains(&paper),
            json!({ "shown": shown, "page": page, "handed": handed.borrow().clone() }),
        );

        cx.update(|cx| settings::update(cx, |s| s.link_destination = LinkDestination::External));
        let asked = site.count("/paper");
        cx.update(|cx| crate::papers::model::open_link(&paper, cx));
        let reached = self
            .wait_for(cx, Duration::from_secs(3), |_, _| {
                handed.borrow().contains(&paper)
            })
            .await;
        let page = self.browser_page(cx, panel, "Paper").await;
        steps.check(
            "with the default browser chosen, a link Papers opens goes to the default browser, and the panel keeps its page",
            reached && page["title"] == "Paper" && site.count("/paper") == asked,
            json!({ "handed": handed.borrow().clone(), "page": page, "asked": asked, "now": site.count("/paper") }),
        );
    }

    /// Settings › Editor & builds: the Links group's rows, the default
    /// browser chosen, and a search for the choice revealing its row.
    async fn browser_setting(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Editor), window, cx)
            })
        })?;
        let opened = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).settings.is_some()
            })
            .await;
        let mut seen = json!({ "opened": opened });
        let mut offered = false;
        if let Some(dialog) = cx.update(|cx| self.shell.read(cx).settings.clone()) {
            let entry = cx.update(|cx| {
                let entries = settings::search::entries(dialog.read(cx).has_project(), None);
                settings::search::search(&entries, "open links")
                    .into_iter()
                    .next()
            });
            if let Some(entry) = entry {
                cx.update(|cx| dialog.update(cx, |dialog, cx| dialog.open_entry(entry, cx)));
            }
            self.wait_for(cx, Duration::from_secs(3), |_, cx| {
                let dialog = dialog.read(cx);
                dialog.revealed_row() == Some("link-destination")
                    && dialog.drawn_rows().contains(&"browser-clear-data")
            })
            .await;
            let (tab, rows, revealed, chosen) = cx.update(|cx| {
                let dialog = dialog.read(cx);
                (
                    dialog.tab(),
                    dialog.drawn_rows(),
                    dialog.revealed_row(),
                    settings::get(cx).link_destination,
                )
            });
            offered = tab == SettingsTab::Editor
                && rows.contains(&"link-destination")
                && rows.contains(&"browser-clear-data")
                && revealed == Some("link-destination")
                && chosen == LinkDestination::External;
            seen = json!({
                "tab": tab.tag(), "rows": rows, "revealed": revealed, "chosen": chosen.tag(),
            });
            self.browser_shot(cx, "browser-setting").await?;
        }
        steps.check(
            "Settings › Editor & builds offers Open links in, the default browser chosen, and the Browser panel's website data, and a search for the choice reveals its row",
            offered,
            seen,
        );
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.close_settings(cx))
        })?;
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            shell.read(cx).settings.is_none()
        })
        .await;
        Ok(())
    }

    /// The bar's Back, Forward and Reload, as its buttons call them.
    async fn browser_history(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        site: &Site,
        panel: &Entity<BrowserPanel>,
    ) {
        let could_go_back = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                panel.read(cx).state(cx).can_go_back
            })
            .await;
        cx.update(|cx| panel.update(cx, |panel, cx| panel.step_history(false, cx)));
        let back = self.browser_page(cx, panel, "Signed in").await;
        let could_go_forward = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                panel.read(cx).state(cx).can_go_forward
            })
            .await;
        cx.update(|cx| panel.update(cx, |panel, cx| panel.step_history(true, cx)));
        let forward = self.browser_page(cx, panel, "Second page").await;
        let asked = site.count("/second");
        cx.update(|cx| panel.update(cx, |panel, cx| panel.reload(cx)));
        let reloaded = self
            .wait_for(cx, Duration::from_secs(5), |_, _| {
                site.count("/second") > asked
            })
            .await;
        steps.check(
            "the Browser panel's Back, Forward and Reload move its page through its history and load it again",
            could_go_back
                && back["title"] == "Signed in"
                && could_go_forward
                && forward["title"] == "Second page"
                && reloaded,
            json!({ "back": back, "forward": forward, "reloaded": reloaded }),
        );
    }

    /// What the page hands the system once the writer agrees, the download
    /// it saves, and a popup kept in the panel.
    async fn browser_hand_offs(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        site: &Site,
        panel: &Entity<BrowserPanel>,
        handed: &Rc<RefCell<Vec<String>>>,
    ) -> Result<()> {
        let island = cx.update(|cx| panel.read(cx).island().clone());
        let navigate = |to: &str| {
            format!(
                "(() => {{ location.href = {}; return true; }})()",
                json!(to)
            )
        };
        let stack = cx.update(crate::notices::install);
        let showing = |cx: &mut gpui::App, title: &str| {
            stack
                .read(cx)
                .titles()
                .iter()
                .any(|shown| &**shown == title)
        };
        // The page hands on or saves at most one address a second
        // (lattice-webview's `HAND_OFF_GAP`).
        let gap = Duration::from_millis(1300);
        let mail = "mailto:editor@example.org";
        let ask = "Open this link in another app?";
        self.real_time(cx, gap, "page hand-off rate limit gap")
            .await;
        self.evaluate(cx, &island, &navigate(mail)).await;
        let asked = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| showing(cx, ask))
            .await;
        let early = handed.borrow().iter().any(|url| url == mail);
        let answered = self.with_window(cx, |_, window, cx| {
            stack.update(cx, |stack, cx| stack.answer(ask, "Open", window, cx))
        })?;
        let mailed = self
            .wait_for(cx, Duration::from_secs(3), |_, _| {
                handed.borrow().iter().any(|url| url == mail)
            })
            .await;
        steps.check(
            "a mailto: link the Browser panel's page follows asks the writer first, and goes to the system's handler once they answer Open",
            asked && !early && answered && mailed,
            json!({ "asked": asked, "handed_before_the_answer": early, "answered": answered, "handed": handed.borrow().clone() }),
        );

        // WebKit saves in `HOME`'s Downloads (Wry's `dirs::download_dir`),
        // which a scratch `HOME` may not have yet.
        let downloads = std::env::var_os("HOME")
            .map(|home| Path::new(&home).join("Downloads"))
            .ok_or_else(|| anyhow::anyhow!("no HOME"))?;
        std::fs::create_dir_all(&downloads)?;
        // A file an earlier module saved says Saved to as well.
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));
        self.real_time(cx, gap, "page hand-off rate limit gap")
            .await;
        let download = site.url("/download");
        self.evaluate(cx, &island, &navigate("/download")).await;
        let prefix = "Saved to ";
        let saved = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                stack
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|title| title.starts_with(prefix))
            })
            .await;
        let path = cx.update(|cx| {
            stack
                .read(cx)
                .titles()
                .iter()
                .find_map(|title| title.strip_prefix(prefix).map(PathBuf::from))
        });
        let body = path.as_ref().and_then(|path| std::fs::read(path).ok());
        if let Some(path) = &path {
            std::fs::remove_file(path).ok();
        }
        let kept = self.browser_page(cx, panel, "Second page").await;
        steps.check(
            "a download from the Browser panel's page is saved in the Downloads folder with the page's sign-in, a notice says where, and the page stays",
            saved
                && path.as_ref().is_some_and(|path| path.starts_with(&downloads))
                && body.as_deref() == Some(b"lattice e2e download".as_slice())
                && site.signed_in("/download") == Some(true)
                && !handed.borrow().contains(&download)
                && kept["title"] == "Second page",
            json!({ "path": path, "saved": body.is_some(), "cookie_sent": site.signed_in("/download"), "handed": handed.borrow().clone(), "page": kept }),
        );

        let windows = cx.update(|cx| cx.windows().len());
        self.evaluate(
            cx,
            &island,
            "(() => { window.open('/popped', '_blank'); return true; })()",
        )
        .await;
        let popped = self.browser_page(cx, panel, "Popped").await;
        let after = cx.update(|cx| cx.windows().len());
        steps.check(
            "a popup the Browser panel's page opens loads in the same panel, and no window opens",
            popped["title"] == "Popped" && after == windows,
            json!({ "page": popped, "windows": [windows, after] }),
        );
        Ok(())
    }

    /// The palette over the page, and the panel's toggles.
    async fn browser_over_and_toggle(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<BrowserPanel>,
        island: &Entity<Island>,
        account: &str,
    ) -> Result<()> {
        let native = self.native(cx)?;
        let visible = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                island.read(cx).native_visible(cx)
            })
            .await;
        let middle = cx
            .update(|cx| island.read(cx).bounds(cx))
            .map(|page| page.center());
        let page_under = middle.is_some_and(|at| native::hits_web_page(native, at));
        self.open_palette_now(cx)?;
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            shell.read(cx).palette_view().is_some()
        })
        .await;
        self.palette_type(cx, "browser")?;
        let listed = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).palette_view().is_some_and(|palette| {
                    palette
                        .read(cx)
                        .rows()
                        .iter()
                        .any(|(_, label, _)| label == TOGGLE_ROW)
                })
            })
            .await;
        let covered = self
            .wait_for(cx, Duration::from_secs(3), |_, _| {
                middle.is_some_and(|at| !native::hits_web_page(native, at))
            })
            .await;
        self.browser_shot(cx, "browser-palette-over").await?;
        steps.check(
            "the command palette opened over the Browser panel's page is above it and takes the pointer there, and lists Show or hide the Browser",
            visible && page_under && covered && listed,
            json!({ "visible": visible, "middle": format!("{middle:?}"), "page_before": page_under, "palette_takes_the_pointer": covered, "listed": listed }),
        );

        let ran = self.palette_run(cx, TOGGLE_ROW)?;
        let hidden = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                !shell.read(cx).view_on_screen(VIEW, cx)
            })
            .await;
        self.with_window(cx, |_, window, cx| {
            window.dispatch_action(Box::new(ToggleBrowserPanel), cx)
        })?;
        let shown = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).view_on_screen(VIEW, cx)
            })
            .await;
        let page = self.browser_page(cx, panel, "Account").await;
        let address = cx.update(|cx| panel.read(cx).state(cx).address);
        cx.update(|cx| panel.update(cx, |_, cx| cx.emit(BrowserPanelEvent::Close)));
        let closed = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                !shell.read(cx).view_on_screen(VIEW, cx)
            })
            .await;
        let place = self.browser_panel_place(cx);
        steps.check(
            "the palette's Show or hide the Browser hides the panel, the toggle brings it back on its page, and the bar's Close hides it again in its place",
            ran && hidden
                && shown
                && page["title"] == "Account"
                && address.as_deref() == Some(account)
                && closed
                && place.0.is_some(),
            json!({ "ran": ran, "hidden": hidden, "shown": shown, "page": page, "address": address, "closed": closed, "place": place }),
        );
        Ok(())
    }

    /// The Agent's page asks for `url` as its bridge's `openLink` does,
    /// with the destination its menu chose, if any.
    async fn browser_agent_link(
        &self,
        cx: &mut AsyncApp,
        agent: &Entity<Island>,
        url: &str,
        destination: Option<&str>,
    ) {
        let script = format!(
            "(() => {{ window.latticeHost.post('agent:open-link', {{ url: {}, destination: {} }}); return true; }})()",
            json!(url),
            json!(destination)
        );
        self.evaluate(cx, agent, &script).await;
    }

    /// The Browser panel's page ([`PAGE`]) once its title is `title`, or as
    /// it is after 15 s.
    async fn browser_page(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<BrowserPanel>,
        title: &str,
    ) -> Value {
        let island = cx.update(|cx| panel.read(cx).island().clone());
        let mut page = Value::Null;
        for _ in 0..60 {
            page = self.evaluate(cx, &island, PAGE).await;
            if page["title"] == title {
                break;
            }
            self.real_time(cx, Duration::from_millis(250), "poll page title again")
                .await;
        }
        page
    }

    /// The layout panel holding the Browser, and how many panels the
    /// layout has.
    fn browser_panel_place(&self, cx: &mut AsyncApp) -> (Option<String>, usize) {
        cx.update(|cx| {
            let doc = self.shell.read(cx).document(cx);
            (
                trellis::model::panel_of_view(&doc, VIEW).map(|panel| panel.id.clone()),
                trellis_layout::panels_of(&doc, true).len(),
            )
        })
    }

    /// Whether the Browser's panel stands right of the active document's
    /// and left of the PDF's, and whether the layout the window saves
    /// (`trellis_layout::tidy`) keeps it.
    fn browser_placement(&self, cx: &mut AsyncApp) -> Value {
        cx.update(|cx| {
            let shell = self.shell.read(cx);
            let doc = shell.document(cx);
            let workspace = shell.workspace().read(cx);
            let at = |view: &str| -> Option<(String, Bounds<Pixels>)> {
                let panel = trellis::model::panel_of_view(&doc, view)?;
                Some((panel.id.clone(), workspace.panel_bounds(&panel.id)?))
            };
            let editor = shell
                .active_document(cx)
                .and_then(|key| shell.view_of_document(&key, cx))
                .and_then(|view| at(&view));
            let (browser, pdf) = (at(VIEW), at("pdf"));
            let middle = |(_, bounds): &(String, Bounds<Pixels>)| f32::from(bounds.center().x);
            let between = match (&editor, &browser, &pdf) {
                (Some(editor), Some(browser), Some(pdf)) => {
                    editor.0 != browser.0
                        && browser.0 != pdf.0
                        && middle(editor) < middle(browser)
                        && middle(browser) < middle(pdf)
                }
                _ => false,
            };
            let saved = trellis::model::panel_of_view(&trellis_layout::tidy(&doc), VIEW).is_some();
            let describe = |place: &Option<(String, Bounds<Pixels>)>| {
                place.as_ref().map(
                    |(panel, bounds)| json!({ "panel": panel, "bounds": format!("{bounds:?}") }),
                )
            };
            json!({
                "between": between,
                "saved": saved,
                "editor": describe(&editor),
                "browser": describe(&browser),
                "pdf": describe(&pdf),
            })
        })
    }

    /// Save the window as the window server shows it, its pages included,
    /// as `name`.png into `LATTICE_E2E_SHOTS`, when set: the offscreen
    /// capture draws GPUI's scene alone, never a page (`capture.rs`).
    async fn browser_shot(&self, cx: &mut AsyncApp, name: &str) -> Result<()> {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return Ok(());
        };
        std::fs::create_dir_all(&dir)?;
        let native = self.native(cx)?;
        native::order_front(native);
        self.flushed(cx).await;
        let out = Path::new(&dir).join(format!("{name}.png"));
        let status = std::process::Command::new("screencapture")
            .args(["-x", "-o", &format!("-l{}", native::window_number(native))])
            .arg(&out)
            .status();
        if !status.is_ok_and(|status| status.success()) {
            log::warn!("e2e shot {name}: screencapture failed");
        }
        Ok(())
    }
}

/// This folder's registration as the e2e module `browser` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 112,
    needs: &[],
    setup: true,
    covers: &[
        "gpui/crates/lattice-gpui/src/browser_panel.rs",
        "gpui/crates/lattice-gpui/src/browser_panel/",
        "gpui/crates/lattice-gpui/src/shell/browser_flow.rs",
        "gpui/crates/lattice-gpui/src/settings/editor_pane.rs",
        "gpui/crates/lattice-gpui/src/papers/model/reading.rs",
        "gpui/crates/lattice-gpui/src/agent/surface/",
        "gpui/crates/lattice-webview/src/island/web.rs",
        "gpui/crates/lattice-webview/src/island/web/",
        "gpui/islands/agent/main.tsx",
        "src/app/use-synara-host.ts",
    ],
    run: |run, cx, steps, _| Box::pin(run.browser_module(cx, steps)),
};
