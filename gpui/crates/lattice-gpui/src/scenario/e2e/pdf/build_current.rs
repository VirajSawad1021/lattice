//! Build current document (lattice#1425), on the viewer's two root documents
//! once main.tex is live again: main.tex set as the main document, as a
//! paper is; the supplement in front with an unsaved edit, built once as its
//! own root, its PDF on screen while main.tex stays the main document; then
//! Build from the same file compiles main.tex again. A chapter, with no
//! \documentclass of its own, offers no Build current document: not in the
//! palette, and greyed out in its ⋯ menu, whose tooltip says why (with
//! `LATTICE_E2E_SHOTS`, the shot `build-current-disabled`).

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, point, px};
use lattice_i18n::t;
use lattice_ui::components::{menu_snapshot, record_menus};
use serde_json::json;

use super::super::Steps;
use crate::{
    native,
    scenario::Run,
    shell::{BuildCurrentDocument, Shell},
};

const EDIT: &str = "% Built on its own.\n";
const SETTLE: Duration = Duration::from_millis(250);

impl Run {
    /// The ⋯ menu of the editor in front, named `name`: whether its Build
    /// current document row lights under the pointer (a disabled row does
    /// not), `None` when the menu or the row could not be found. The pointer
    /// rests on that row for the shot `shot`: a disabled row's tooltip says
    /// why.
    async fn menu_offers_build_current(
        &self,
        cx: &mut AsyncApp,
        name: &str,
        shot: &str,
    ) -> Result<Option<bool>> {
        lattice_ui::parity::enable();
        cx.update(record_menus);
        self.pause(cx, SETTLE).await;
        let Some(strip) = lattice_ui::parity::regions()
            .get(format!("strip/{name}").as_str())
            .and_then(|region| region.bounds)
        else {
            return Ok(None);
        };
        let native = self.native(cx)?;
        // The ⋯ ends the strip: 24px wide, 6px in from its right edge.
        let dots = point(strip.right() - px(18.), strip.center().y);
        native::send_mouse(native, native::Mouse::Moved, dots)?;
        native::send_click(native, dots)?;
        self.pause(cx, SETTLE).await;
        let (current, clean) = (
            t!("Build current document").to_string(),
            t!("Clean rebuild").to_string(),
        );
        let rows = cx
            .update(|cx| menu_snapshot(&clean, cx))
            .map(|menu| menu.rows)
            .unwrap_or_default();
        let row = rows
            .iter()
            .find(|(_, row, _)| row.as_ref() == current)
            .map(|(ix, _, bounds)| (*ix, bounds.center()));
        let mut lit = None;
        if let Some((ix, center)) = row {
            native::send_mouse(native, native::Mouse::Moved, center)?;
            self.pause(cx, Duration::from_millis(1200)).await;
            lit = cx
                .update(|cx| menu_snapshot(&clean, cx))
                .map(|menu| menu.lit == Some(ix));
            self.snapshot(cx, shot).await;
        }
        native::send_key(native, '\u{1b}', false)?;
        self.pause(cx, SETTLE).await;
        Ok(lit)
    }

    pub(super) async fn build_current_document(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        supplement: &Path,
    ) -> Result<()> {
        let manifest_file = root.join(".research/project.json");
        let manifest_before = std::fs::read(&manifest_file)?;
        let project = cx
            .update(|cx| self.shell.read(cx).project().cloned())
            .ok_or_else(|| anyhow::anyhow!("no project is open"))?;
        let chosen = project.update(cx, |project, cx| {
            project.choose_main_document("main.tex".into(), cx)
        });
        chosen.await;
        let main_chosen = || {
            lattice_core::project::main_document_chosen(root)
                && lattice_core::project::read_manifest(root).is_ok_and(|manifest| {
                    manifest
                        .root_documents
                        .iter()
                        .any(|document| document.is_default && document.path == "main.tex")
                })
        };
        let chosen = main_chosen();

        // A chapter has no root of its own to build.
        self.open(cx, &root.join("chapters/intro.tex"), Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let chapter_offered =
            cx.update(|cx| self.shell.read(cx).command_context(cx).current_document);
        let chapter_menu = self
            .menu_offers_build_current(cx, "intro.tex", "build-current-disabled")
            .await?;

        let editor = self.open(cx, supplement, Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        self.wait_for(cx, Duration::from_secs(60), |shell, cx| {
            !shell.read(cx).building()
        })
        .await;
        let offered = cx.update(|cx| self.shell.read(cx).command_context(cx).current_document);
        let menu = self
            .menu_offers_build_current(cx, "supplement.tex", "build-current-menu")
            .await?;
        let pdf = supplement.with_extension("pdf");
        let modified = || {
            std::fs::metadata(&pdf)
                .and_then(|meta| meta.modified())
                .ok()
        };
        let pdf_before = modified();
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor
                    .editor()
                    .update(cx, |editor, cx| editor.insert(EDIT, window, cx))
            })
        })?;
        let dirty = cx.update(|cx| editor.read(cx).is_dirty(cx));
        // The manifest's bytes with main.tex chosen: a one-off writes none.
        let manifest_chosen = std::fs::read(&manifest_file).ok();
        let before = self.builds(cx);
        self.dispatch_to_shell(cx, &BuildCurrentDocument)?;
        let built = self.built_after(cx, before).await;
        // The edit above is saved by the build, and a save asks for an
        // automatic build of the main document: whether it lands before the
        // one-off or behind it is timing, and behind it the Tauri app's tab
        // model gives the supplement a root tab of its own with that build's
        // live PDF in the panel (lattice#1295). The promise is the same either
        // way: the supplement's PDF is the one in front, with all 12 pages,
        // and main.tex is somewhere the writer can still reach it.
        let showing = |shell: &Shell, cx: &gpui::App| {
            let live = shell.live_document() == Some("supplement.tex");
            let front = shell.pdf_in_front("supplement.tex", cx);
            let pages = if live {
                shell.pdf().read(cx).page_count(cx)
            } else {
                shell
                    .root_pdf_tabs()
                    .into_iter()
                    .find(|(document, _)| document == "supplement.tex")
                    .map(|(_, panel)| panel.read(cx).page_count(cx))
                    .unwrap_or(0)
            };
            (front, pages)
        };
        let main_tab = |shell: &Shell| {
            shell.live_document() == Some("main.tex")
                || shell
                    .root_pdf_tabs()
                    .iter()
                    .any(|(document, _)| document == "main.tex")
        };
        let shown = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                let shell = shell.read(cx);
                let (front, pages) = showing(shell, cx);
                front && pages == 12 && main_tab(shell)
            })
            .await;
        // Which clause held when the wait ended: a night where the build
        // succeeded but the PDF never came forward says which one.
        let (live, front, pages, main_tab) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let (front, pages) = showing(shell, cx);
            (
                shell.live_document().map(str::to_string),
                front,
                pages,
                main_tab(shell),
            )
        });
        let succeeded =
            cx.update(|cx| self.shell.read(cx).build_panel().read(cx).succeeded() == Some(true));
        let saved = std::fs::read_to_string(supplement)
            .unwrap_or_default()
            .starts_with(EDIT);
        let rebuilt =
            modified().is_some_and(|after| pdf_before.is_none_or(|before| after > before));
        let main_kept = main_chosen();
        let manifest_kept =
            manifest_chosen.is_some() && std::fs::read(&manifest_file).ok() == manifest_chosen;
        let main_document = cx.update(|cx| project.read(cx).main_document().map(str::to_string));
        self.snapshot(cx, "build-current-document").await;
        steps.check(
            "Build current document saves the supplement, builds supplement.pdf once and shows it, and main.tex stays the main document",
            chosen
                && !chapter_offered
                && chapter_menu == Some(false)
                && offered
                && menu == Some(true)
                && dirty
                && built
                && succeeded
                && shown
                && saved
                && rebuilt
                && main_kept
                && manifest_kept
                && main_document.as_deref() == Some("main.tex"),
            json!({
                "chosen": chosen,
                "chapter_offered": chapter_offered,
                "chapter_menu": chapter_menu,
                "offered": offered,
                "menu": menu,
                "dirty": dirty,
                "built": built,
                "succeeded": succeeded,
                "shown": shown,
                "live": live,
                "front": front,
                "pages": pages,
                "main_tab": main_tab,
                "saved": saved,
                "rebuilt": rebuilt,
                "main_kept": main_kept,
                "manifest_kept": manifest_kept,
                "main_document": main_document,
            }),
        );

        // Build with the supplement still in front: the main document.
        let (built, _) = self.build(cx).await?;
        let back = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                let shell = shell.read(cx);
                shell.live_document() == Some("main.tex")
                    && shell
                        .root_pdf_tabs()
                        .iter()
                        .any(|(document, _)| document == "supplement.tex")
            })
            .await;
        steps.check(
            "after Build current document, Build from the supplement compiles main.tex, the main document, again",
            built && back && main_chosen(),
            json!({ "built": built, "back": back }),
        );

        // The modules after this one find the project as it was: the
        // supplement's edit undone outside Lattice while main.tex is still
        // the main document, so the build its reload starts compiles
        // main.tex, then the manifest as it was.
        let text = std::fs::read_to_string(supplement)?;
        let restored = text.strip_prefix(EDIT).unwrap_or(&text).to_string();
        std::fs::write(supplement, &restored)?;
        self.wait_for(cx, Duration::from_secs(30), |_, cx| {
            editor.read(cx).editor().read(cx).text(cx) == restored
        })
        .await;
        self.wait_for(cx, Duration::from_secs(120), |shell, cx| {
            !shell.read(cx).building()
        })
        .await;
        std::fs::write(&manifest_file, manifest_before)?;
        project.update(cx, |project, cx| project.reload_manifest(cx));
        Ok(())
    }
}
