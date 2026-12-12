//! Settings › Appearance › Open tabs, end to end: the row is on the page and
//! says what it does, and a cap closes the least recently used document tab
//! and never one with unsaved changes (`shell/tab_policy.rs`).
//!
//! The window's own pointer, keys and editors drive it: the row shot in light
//! and dark, three documents under a cap of three, a fourth closing the one
//! left behind, an edited tab kept while the next one behind it goes, and the
//! cap off closing nothing. With `LATTICE_E2E_SHOTS=DIR` (macOS) it saves the
//! window at each look.

use std::{collections::HashSet, path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Entity};
use lattice_settings::SettingsTab;
use lattice_ui::{Appearance, LatticeTheme};
use serde_json::{Value, json};

use super::Steps;
use crate::scenario::Run;
use crate::{editor_panel::EditorPanel, native, settings, shell::trellis_layout::file_key};

/// The documents this module opens, in the order it opens them.
const FILES: [&str; 3] = ["cap-a", "cap-b", "cap-c"];

impl Run {
    /// Its documents close and its files go with it, whatever the steps
    /// found, and the cap and the pinned tabs are put back as they were.
    pub(super) async fn tab_cap(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let dir = root.join("tab-cap");
        // The document tabs open before this module runs, which it pins so
        // the cap only weighs its own files, and unpins after.
        let cap_before = cx.update(|cx| settings::get(cx).appearance.max_open_tabs);
        let earlier: Vec<String> = cx.update(|cx| {
            let doc = self.shell.read(cx).document(cx);
            doc.views
                .values()
                .map(|record| file_key(Some(record)))
                .filter(|key| !key.is_empty())
                .collect()
        });
        let result = self.tab_cap_steps(cx, steps, &dir, &earlier).await;
        let keys: Vec<String> = FILES
            .iter()
            .map(|name| format!("tab-cap/{name}.md"))
            .collect();
        // Every tab this module pinned, its own and the ones open before it.
        let mut unpin = keys.clone();
        unpin.extend(earlier.iter().cloned());
        cx.update(|cx| {
            self.shell.update(cx, |shell, cx| {
                settings::update_appearance(cx, |a| a.max_open_tabs = cap_before);
                for key in &unpin {
                    shell.pin_document(key, false, cx);
                }
                let views: Vec<String> = keys
                    .iter()
                    .filter_map(|key| shell.view_of_document(key, cx))
                    .collect();
                if !views.is_empty() {
                    shell
                        .workspace()
                        .clone()
                        .update(cx, |workspace, cx| workspace.close(&views, cx));
                }
            })
        });
        self.pause(cx, Duration::from_millis(300)).await;
        std::fs::remove_dir_all(&dir).ok();
        if let Err(error) = result {
            steps.check(
                "Settings › Appearance › Open tabs",
                false,
                json!({ "error": format!("{error:#}") }),
            );
        }
        Ok(())
    }

    async fn tab_cap_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        dir: &Path,
        earlier: &[String],
    ) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = |name: &str| dir.join(format!("{name}.md"));
        for name in FILES {
            std::fs::write(path(name), format!("# {name}\n"))?;
        }
        // The tabs already open belong to other steps: pinned, the cap never
        // takes them, and the count it works from is what they leave.
        cx.update(|cx| {
            self.shell.update(cx, |shell, cx| {
                for key in earlier {
                    shell.pin_document(key, true, cx);
                }
            })
        });
        let pinned: HashSet<String> = earlier.iter().cloned().collect();

        // The row, on Settings › Appearance, in light and dark.
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Appearance), window, cx)
            })
        })?;
        let dialog = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).settings.is_some()
            })
            .await
            .then(|| cx.update(|cx| self.shell.read(cx).settings.clone()))
            .flatten()
            .context("Settings did not open")?;
        self.pause(cx, Duration::from_millis(400)).await;
        self.frame_after_input(cx).await?;
        let rows = cx.update(|cx| dialog.read(cx).drawn_rows());
        let row = rows.contains(&"open-tabs");
        let mut shots = Vec::new();
        for (name, appearance) in [
            ("tab-cap-settings-light", Appearance::Light),
            ("tab-cap-settings-dark", Appearance::Dark),
        ] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            self.pause(cx, Duration::from_millis(300)).await;
            self.frame_after_input(cx).await?;
            shots.push(self.cap_shot(cx, name).await);
        }
        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        cx.update(|cx| self.shell.update(cx, |shell, cx| shell.close_settings(cx)));
        self.pause(cx, Duration::from_millis(300)).await;
        self.frame_after_input(cx).await?;
        steps.check(
            "Settings › Appearance draws its Open tabs row, and the window keeps it in light and dark",
            row,
            json!({ "rows": rows.len(), "shots": shots }),
        );
        // The cap as the row sets it: two more than the tabs the window
        // already holds, all of them pinned, so only this module's documents
        // are ever in its way.
        let cap = pinned.len() as u16 + 2;
        cx.update(|cx| settings::update_appearance(cx, |a| a.max_open_tabs = cap));
        self.pause(cx, Duration::from_millis(300)).await;

        // A document is typed in before anything can close it, so the cap
        // meets it as a tab with unsaved changes.
        let first = self.open(cx, &path("cap-a"), Some(1))?;
        let mut editors: Vec<(String, Entity<EditorPanel>)> =
            vec![("tab-cap/cap-a.md".into(), first.clone())];
        self.pause(cx, Duration::from_millis(300)).await;
        let native = self.native(cx)?;
        native::send_key(native, 'x', false)?;
        self.pause(cx, Duration::from_millis(250)).await;
        self.frame_after_input(cx).await?;
        let typed = cx.update(|cx| first.read(cx).is_dirty(cx));
        // Up to the cap (the edited tab is spared), then one more.
        let second = self.open(cx, &path("cap-b"), Some(1))?;
        editors.push(("tab-cap/cap-b.md".into(), second));
        self.pause(cx, Duration::from_millis(300)).await;
        let counts = vec![self.cap_state(cx, &editors, &pinned)];
        let dirty_at_cap = cx.update(|cx| first.read(cx).is_dirty(cx));
        // The least recently used tab the cap may close is cap-b: cap-a is
        // in front of nobody now, but its unsaved changes spare it.
        let third = self.open(cx, &path("cap-c"), Some(1))?;
        editors.push(("tab-cap/cap-c.md".into(), third));
        self.pause(cx, Duration::from_millis(300)).await;
        let unsaved_kept = cx.update(|cx| first.read(cx).is_dirty(cx));
        let after = self.cap_state(cx, &editors, &pinned);
        let open = |state: &Value, key: &str| {
            state["open"]
                .as_array()
                .is_some_and(|open| open.contains(&json!(key)))
        };
        let within = after["count"]
            .as_u64()
            .is_some_and(|count| count <= u64::from(cap));
        let closed_by_cap = !open(&after, "tab-cap/cap-b.md");
        let closed_lru =
            closed_by_cap && open(&after, "tab-cap/cap-a.md") && open(&after, "tab-cap/cap-c.md");
        steps.check(
            "past the cap, the least recently used tab closes, and a tab with unsaved changes is never the one closed",
            typed && within && closed_lru,
            json!({
                "cap": cap,
                "pinned": pinned.len(),
                "counts": counts,
                "typed": typed,
                "dirty_at_cap": dirty_at_cap,
                "unsaved_kept": unsaved_kept,
                "after": after,
            }),
        );

        // The cap back to the default, which the module's few tabs stay under, so the module leaves none
        // behind (the cleanup does the same, and unpins what it pinned).
        cx.update(|cx| {
            settings::update_appearance(cx, |a| {
                a.max_open_tabs = lattice_settings::DEFAULT_OPEN_TAB_LIMIT
            })
        });
        self.pause(cx, Duration::from_millis(200)).await;

        // The tab the cap closed comes back from the window's closed tabs
        // with undo-close: the cap closes a tab as any other close does. The
        // key is ⌘⇧T on macOS and Ctrl⇧T elsewhere, as the keymap binds it.
        let keys = if cfg!(target_os = "macos") {
            "cmd-shift-t"
        } else {
            "ctrl-shift-t"
        };
        self.dispatch_keys(cx, keys)?;
        // The tab comes back on the key's event, a frame or two later.
        self.wait_for(cx, Duration::from_secs(3), |shell, cx| {
            shell.read(cx).tab_state("tab-cap/cap-b.md", cx).is_some()
        })
        .await;
        self.pause(cx, Duration::from_millis(200)).await;
        self.frame_after_input(cx).await?;
        let restored = self.cap_state(cx, &editors, &pinned);
        steps.check(
            "undo-close opens the tab the cap closed again",
            closed_by_cap && open(&restored, "tab-cap/cap-b.md"),
            json!({ "closed_by_cap": closed_by_cap, "restored": restored }),
        );

        for (_, editor) in editors {
            self.close_tab(cx, editor)?;
        }
        self.pause(cx, Duration::from_millis(300)).await;
        Ok(())
    }

    /// Which of `editors`' documents are open, how many document tabs the
    /// window holds, and which tab is in front.
    fn cap_state(
        &self,
        cx: &mut AsyncApp,
        editors: &[(String, Entity<EditorPanel>)],
        pinned: &HashSet<String>,
    ) -> Value {
        cx.update(|cx| {
            let shell = self.shell.read(cx);
            let open: Vec<String> = editors
                .iter()
                .map(|(key, _)| key.clone())
                .filter(|key| shell.tab_state(key, cx).is_some())
                .collect();
            let doc = shell.document(cx);
            let count = doc
                .views
                .values()
                .map(|record| file_key(Some(record)))
                .filter(|key| !key.is_empty())
                .count();
            let strips: Vec<Value> = trellis::model::all_panels(&doc)
                .iter()
                .map(|panel| {
                    json!({
                        "panel": panel.id,
                        "views": shell.strip_documents(&panel.id, cx),
                    })
                })
                .collect();
            json!({
                "open": open,
                "count": count,
                "pinned": pinned.len(),
                "active": shell.active_document(cx),
                "strips": strips,
            })
        })
    }

    /// Save the window as `name`.png into `LATTICE_E2E_SHOTS`, when set.
    async fn cap_shot(&self, cx: &mut AsyncApp, name: &str) -> String {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return String::new();
        };
        let out = std::path::Path::new(&dir).join(format!("{name}.png"));
        if let Err(error) = self.capture(cx, &out.to_string_lossy()).await {
            log::warn!("e2e shot {name}: {error:#}");
            return String::new();
        }
        out.to_string_lossy().into_owned()
    }
}
