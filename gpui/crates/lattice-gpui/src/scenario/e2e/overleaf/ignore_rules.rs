//! The e2e check of `.overleafignore` (LATA-171; `file_tree/overleaf_rows.rs`,
//! `overleaf/bridge/ignore.rs`, lattice-core's `overleafignore.rs`), in live
//! mode against the stand-in:
//!
//! - the tree's Don't sync to Overleaf on two files a co-author added writes
//!   one pattern each to `.overleafignore`, marks both rows, and the sync it
//!   starts deletes neither, on either side, and names them as still on
//!   Overleaf;
//! - a co-author's edit to one of them no longer comes down;
//! - Remove from Overleaf removes the one nobody changed there and refuses
//!   the one the co-author edited, both copies here untouched;
//! - Sync to Overleaf again takes the pattern back out, and the co-author's
//!   edit comes down;
//! - leaving out an arXiv upload copy of the paper is not warned about, and
//!   leaving out the main document is.
//!
//! With `LATTICE_E2E_SHOTS` it saves the marked rows and the row menu on
//! one, in English and Chinese, light and dark
//! (`overleafignore-{tree,menu}-{en,zh}-{light,dark}`).

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::InterfaceLanguage;
use lattice_ui::Appearance;
use serde_json::json;

use super::super::Steps;
use crate::{
    native,
    scenario::{Run, overleaf_mock::MockOverleaf},
};

const UNCHANGED: &str = "drafts/old-intro.tex";
const EDITED: &str = "drafts/notes.tex";
const THEIRS: &str = "Their notes, edited on Overleaf.\n";

impl Run {
    pub(super) async fn overleaf_ignore(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        mock: &MockOverleaf,
    ) -> Result<()> {
        let root = self.root(cx).await?;
        let rules = root.join(lattice_core::overleaf::IGNORE_FILE);
        let settled = |shell: &gpui::Entity<crate::shell::Shell>, cx: &mut gpui::App| {
            let bridge = shell.read(cx).overleaf.read(cx);
            !bridge.syncing() && !bridge.sync_owed()
        };

        // A co-author adds two files; live mode brings them down.
        mock.edit(UNCHANGED, "An old introduction.\n");
        mock.edit(EDITED, "Notes.\n");
        let pulled = self
            .wait_for(cx, Duration::from_secs(60), |shell, cx| {
                root.join(UNCHANGED).exists() && root.join(EDITED).exists() && settled(shell, cx)
            })
            .await;

        // The tree's row menu, on each.
        let menu = |path: &'static str, cx: &mut AsyncApp| {
            self.with_window(cx, |shell, _, cx| {
                let tree = shell.read(cx).file_tree().clone();
                tree.update(cx, |tree, cx| tree.overleaf_from_menu(path, false, cx))
            })
        };
        let labels = [menu(UNCHANGED, cx)?, menu(EDITED, cx)?];
        let written = std::fs::read_to_string(&rules).unwrap_or_default();
        let marked = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                let tree = shell.read(cx).file_tree().read(cx);
                tree.marked_not_synced(UNCHANGED) && tree.marked_not_synced(EDITED)
            })
            .await;
        let named = self
            .wait_for(cx, Duration::from_secs(60), |_, cx| {
                crate::notices::install(cx)
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|title| title.contains("Overleaf still has a copy"))
            })
            .await;
        let kept_both = root.join(UNCHANGED).exists()
            && root.join(EDITED).exists()
            && mock.file(UNCHANGED).is_some()
            && mock.file(EDITED).is_some();
        steps.check(
            "Don't sync to Overleaf writes the file's pattern to .overleafignore and marks its row; the sync after it deletes nothing on either side and says Overleaf still has a copy",
            pulled
                && labels.iter().all(|label| label.as_deref() == Some("Don't sync to Overleaf"))
                && written == format!("/{UNCHANGED}\n/{EDITED}\n")
                && marked
                && named
                && kept_both,
            json!({ "pulled": pulled, "labels": labels, "written": written, "marked": marked, "named": named, "kept_both": kept_both }),
        );

        if std::env::var_os("LATTICE_E2E_SHOTS").is_some() {
            self.ignore_shots(cx).await?;
        }

        // A co-author's edit to a file left out stays on Overleaf.
        mock.edit(EDITED, THEIRS);
        self.wait_for(cx, Duration::from_secs(30), |shell, cx| settled(shell, cx))
            .await;
        self.real_time(cx, Duration::from_secs(5), "ignored file stays unpulled")
            .await;
        let held = std::fs::read_to_string(root.join(EDITED)).unwrap_or_default();

        // Remove from Overleaf, as the notice's action runs it.
        self.with_window(cx, |shell, _, cx| {
            let bridge = shell.read(cx).overleaf.clone();
            let paths = [UNCHANGED.to_string(), EDITED.to_string()];
            bridge.update(cx, |bridge, cx| {
                bridge.remove_left(root.clone(), &paths, cx)
            });
        })?;
        let removed = self
            .wait_for(cx, Duration::from_secs(30), |_, _| {
                mock.file(UNCHANGED).is_none()
            })
            .await;
        let refused = self
            .wait_for(cx, Duration::from_secs(30), |_, cx| {
                crate::notices::install(cx)
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|title| {
                        title.contains("changed on Overleaf since it was last synced here")
                    })
            })
            .await;
        let still_there = mock.file(EDITED);
        let here = root.join(UNCHANGED).exists() && root.join(EDITED).exists();
        steps.check(
            "Remove from Overleaf removes the file nobody changed there and refuses the one a co-author edited since, leaving both copies here; the co-author's edit never came down",
            held == "Notes.\n"
                && removed
                && refused
                && still_there.as_deref() == Some(THEIRS)
                && here,
            json!({
                "held": held, "removed": removed, "refused": refused,
                "still_there": still_there, "here": here,
            }),
        );

        // Sync to Overleaf again: the pattern goes, the edit comes down.
        let label = menu(EDITED, cx)?;
        let rules_after = std::fs::read_to_string(&rules).unwrap_or_default();
        let came_down = self
            .wait_for(cx, Duration::from_secs(60), |_, _| {
                std::fs::read_to_string(root.join(EDITED)).is_ok_and(|text| text == THEIRS)
            })
            .await;
        let unmarked = cx.update(|cx| {
            !self
                .shell
                .read(cx)
                .file_tree()
                .read(cx)
                .marked_not_synced(EDITED)
        });
        steps.check(
            "Sync to Overleaf again takes the pattern back out of .overleafignore, and the co-author's edit comes down",
            label.as_deref() == Some("Sync to Overleaf again")
                && rules_after == format!("/{UNCHANGED}\n")
                && came_down
                && unmarked
                && mock.file(UNCHANGED).is_none(),
            json!({ "label": label, "rules": rules_after, "came_down": came_down, "unmarked": unmarked }),
        );

        // An arXiv upload copy of the paper starts a document of its own, but
        // Overleaf compiles the main document: leaving the copy out is no
        // warning (LATA-187).
        std::fs::write(&rules, format!("/{UNCHANGED}\nbuild/\n"))?;
        let copy = root.join("arxiv/build/upload/main.tex");
        std::fs::create_dir_all(copy.parent().expect("a folder"))?;
        std::fs::write(&copy, std::fs::read(root.join("main.tex"))?)?;
        self.with_window(cx, |shell, _, cx| {
            let bridge = shell.read(cx).overleaf.clone();
            bridge.update(cx, |bridge, cx| bridge.files_changed(None, cx))
        })?;
        let copy_warned = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                crate::notices::install(cx)
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|title| title.contains("is used to build the paper"))
            })
            .await;
        std::fs::remove_dir_all(root.join("arxiv"))?;
        steps.check(
            "leaving out an arXiv upload copy of the paper is not warned about",
            !copy_warned,
            json!({ "warned": copy_warned }),
        );
        if std::env::var_os("LATTICE_E2E_SHOTS").is_some() {
            self.long_warning_shots(cx).await;
        }

        // A rule written by hand that leaves out the document the build
        // reads is warned about; taking it back out lets it sync again.
        std::fs::write(&rules, format!("/{UNCHANGED}\n/main.tex\n"))?;
        self.with_window(cx, |shell, _, cx| {
            let bridge = shell.read(cx).overleaf.clone();
            bridge.update(cx, |bridge, cx| bridge.files_changed(None, cx))
        })?;
        let warned = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                crate::notices::install(cx)
                    .read(cx)
                    .titles()
                    .iter()
                    .any(|title| title.contains("main.tex is used to build the paper"))
            })
            .await;
        std::fs::write(&rules, format!("/{UNCHANGED}\n"))?;
        self.with_window(cx, |shell, _, cx| {
            let bridge = shell.read(cx).overleaf.clone();
            bridge.update(cx, |bridge, cx| bridge.files_changed(None, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(60), |shell, cx| settled(shell, cx))
            .await;
        steps.check(
            "a rule that leaves out the document the build reads is warned about",
            warned,
            json!({ "warned": warned }),
        );
        Ok(())
    }

    async fn ignore_shots(&self, cx: &mut AsyncApp) -> Result<()> {
        let tree = cx.update(|cx| self.shell.read(cx).file_tree().clone());
        cx.update(|cx| {
            tree.update(cx, |tree, cx| {
                tree.reveal_paths(vec![EDITED.to_string()], cx)
            })
        });
        self.flushed(cx).await;
        let looks = [
            (Appearance::Light, InterfaceLanguage::En, "en-light"),
            (Appearance::Dark, InterfaceLanguage::En, "en-dark"),
            (Appearance::Light, InterfaceLanguage::ZhCn, "zh-light"),
            (Appearance::Dark, InterfaceLanguage::ZhCn, "zh-dark"),
        ];
        for (appearance, language, look) in looks {
            set_look(cx, appearance, language);
            self.flushed(cx).await;
            self.ignore_shot(cx, &format!("overleafignore-tree-{look}"))
                .await;
            let row = cx.update(|cx| {
                let tree = tree.read(cx);
                let ix = tree.row_paths(cx).iter().position(|path| path == EDITED)?;
                let rows = tree.hover_snapshot(cx)?.rows;
                rows.iter()
                    .find(|(at, _, _)| *at == ix)
                    .map(|(_, bounds, _)| *bounds)
            });
            let Some(row) = row else {
                log::warn!("no row for {EDITED} to open its menu on");
                continue;
            };
            let native = self.native(cx)?;
            native::send_mouse(native, native::Mouse::Moved, row.center())?;
            native::send_right_click(native, row.center())?;
            self.flushed(cx).await;
            self.ignore_shot(cx, &format!("overleafignore-menu-{look}"))
                .await;
            native::send_key(native, '\u{1b}', false)?;
            self.flushed(cx).await;
        }
        set_look(cx, Appearance::Light, InterfaceLanguage::En);
        self.flushed(cx).await;
        Ok(())
    }

    /// The build-files warning naming a long path, as Leo's project said it
    /// (LATA-187): the toast's title wraps to its end instead of clamping
    /// at three lines (`toast-long-path-{en,zh}-{light,dark}`).
    async fn long_warning_shots(&self, cx: &mut AsyncApp) {
        let looks = [
            (Appearance::Light, InterfaceLanguage::ZhCn, "zh-light"),
            (Appearance::Dark, InterfaceLanguage::En, "en-dark"),
        ];
        for (appearance, language, look) in looks {
            set_look(cx, appearance, language);
            cx.update(|cx| {
                crate::notices::install(cx).update(cx, |stack, cx| stack.clear(cx));
                let message = lattice_i18n::t!(
                    "{files} is used to build the paper, but .overleafignore keeps it off Overleaf, so Overleaf's compile won't find it.",
                    files = "cvpr/arxiv/build/upload/main.tex"
                );
                crate::notices::show(
                    crate::notices::Notice::new(lattice_ui::components::ToastLevel::Warning, message)
                        .key("lata-187-shot"),
                    cx,
                );
            });
            self.flushed(cx).await;
            self.ignore_shot(cx, &format!("toast-long-path-{look}"))
                .await;
            cx.update(|cx| crate::notices::dismiss("lata-187-shot", cx));
        }
        set_look(cx, Appearance::Light, InterfaceLanguage::En);
        self.flushed(cx).await;
    }

    async fn ignore_shot(&self, cx: &mut AsyncApp, name: &str) {
        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
                log::warn!("could not save {}: {error:#}", path.display());
            }
        }
    }
}

fn set_look(cx: &mut AsyncApp, appearance: Appearance, language: InterfaceLanguage) {
    cx.update(|cx| {
        lattice_ui::LatticeTheme::set_appearance(appearance, cx);
        crate::settings::update_appearance(cx, |a| a.interface_language = language);
    });
}
