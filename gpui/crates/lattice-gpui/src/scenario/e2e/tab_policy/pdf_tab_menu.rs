//! A tab's menu, driven by the platform's own pointer events, for the PDF's
//! tab and a document's:
//!
//! - the PDF's tab offers Show in Finder, Copy path and Copy relative path
//!   for the PDF the build left, then the workspace's own rows (Maximize,
//!   Float, Hide, Close …) — every one of them in the interface's language;
//! - Show in Finder names that exact file, the built PDF and not its folder;
//! - a document's tab still offers only the copies the Tauri app's has;
//! - in Simplified Chinese none of the rows is left in English.
//!
//! With `LATTICE_E2E_SHOTS` it saves the PDF's menu in English, light and
//! dark, and in Simplified Chinese, light (`pdf-tab-menu-<look>`).

use std::{cell::RefCell, path::Path, rc::Rc};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Bounds, Pixels};
use serde_json::json;

use super::Steps;
use crate::{file_tree::menu::REVEAL_LABEL, native, scenario::Run};
use lattice_i18n::{t, tr};
use lattice_ui::components::{menu_snapshot, record_menus};

impl Run {
    pub(super) async fn pdf_tab_menu(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let result = self.pdf_tab_menu_steps(cx, steps, root).await;
        // The looks this module sets are its own: the steps after it run in
        // light English.
        cx.update(|cx| {
            lattice_ui::LatticeTheme::set_appearance(lattice_ui::Appearance::Light, cx);
            crate::settings::update_appearance(cx, |a| {
                a.interface_language = lattice_settings::InterfaceLanguage::En
            });
        });
        self.flushed(cx).await;
        result
    }

    async fn pdf_tab_menu_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // The PDF's panel, drawn: the smoke flow's build showed it.
        cx.update(record_menus);
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("pdf", false, window, cx))
        })?;
        self.flushed(cx).await;
        let pdf = self.pdf_tab(cx).context("the PDF's tab is drawn")?;
        let native = self.native(cx)?;
        native::send_mouse(native, native::Mouse::Moved, pdf.center())?;
        native::send_right_click(native, pdf.center())?;
        self.flushed(cx).await;

        let rows = |cx: &mut AsyncApp| {
            cx.update(|cx| menu_snapshot(tr(REVEAL_LABEL), cx))
                .map(|menu| {
                    menu.rows
                        .into_iter()
                        .map(|(_, label, bounds)| (label.to_string(), bounds))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        let shown = rows(cx);
        let labels: Vec<&str> = shown.iter().map(|(label, _)| label.as_str()).collect();
        let at = |row: &str| labels.iter().position(|label| *label == row);
        // The PDF's own rows, then its file rows, then the workspace's.
        let file_rows = [tr(REVEAL_LABEL), t!("Copy path"), t!("Copy relative path")].map(at);
        let files = matches!(file_rows, [Some(first), Some(second), Some(third)]
            if second == first + 1 && third == second + 1);
        let maximized = at(t!("Maximize")).or_else(|| at(t!("Restore size")));
        let workspace_rows =
            at(t!("Float")).or_else(|| at(t!("Dock"))).is_some() && at(t!("Hide")).is_some();
        steps.check(
            "a PDF's tab menu offers Show in Finder, Copy path and Copy relative path before the workspace's rows",
            files
                && workspace_rows
                && file_rows[0].is_some_and(|row| row > 0)
                && maximized.is_some_and(|maximize| maximize > file_rows[2].unwrap_or_default()),
            json!({ "rows": labels }),
        );

        // Show in Finder hands the system the built PDF itself, kept by a
        // stand-in in the file manager's place. The menu spells it as Copy
        // path does, with no Windows verbatim prefix (`tab_files::rows`),
        // which this step's canonical root carries (`\\?\D:\…`).
        let pdf_path = dunce::simplified(&root.join("main.pdf")).to_path_buf();
        let handed: Rc<RefCell<Vec<std::path::PathBuf>>> = Rc::default();
        let into = handed.clone();
        cx.update(|cx| {
            crate::opener::stand_in_reveal(
                move |path| into.borrow_mut().push(path.to_path_buf()),
                cx,
            )
        });
        let reveal_row = shown
            .iter()
            .find(|(label, _)| label == tr(REVEAL_LABEL))
            .map(|(_, bounds)| bounds.center());
        if let Some(reveal_row) = reveal_row {
            native::send_click(native, reveal_row)?;
            self.flushed(cx).await;
        }
        cx.update(crate::opener::give_back_reveal);
        steps.check(
            "Show in Finder in a PDF's tab menu reveals the built PDF, selected in its own folder",
            *handed.borrow() == [pdf_path.clone()] && pdf_path.is_file(),
            json!({ "handed": handed.borrow().iter().map(|path| path.display().to_string()).collect::<Vec<_>>(), "pdf": pdf_path.display().to_string() }),
        );

        // A document's tab keeps the copies and no Show in Finder, as the
        // Tauri app's tab menu has it. Its menu is found by its own rows: a
        // dismissed menu keeps its last frame, and the PDF's held one has
        // Show in Finder in it.
        self.open(cx, &root.join("chapters/intro.tex"), None)?;
        self.flushed(cx).await;
        let editor = self
            .document_tab(cx, "chapters/intro.tex")
            .context("the document's tab is drawn")?;
        native::send_mouse(native, native::Mouse::Moved, editor.center())?;
        native::send_right_click(native, editor.center())?;
        self.flushed(cx).await;
        let document_labels: Vec<String> = cx
            .update(|cx| {
                menu_snapshot(t!("Pin tab"), cx).or_else(|| menu_snapshot(t!("Unpin tab"), cx))
            })
            .map(|menu| {
                menu.rows
                    .into_iter()
                    .map(|(_, label, _)| label.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let document_labels: Vec<&str> = document_labels.iter().map(String::as_str).collect();
        steps.check(
            "a document's tab menu offers the copies and no Show in Finder, as the Tauri app's does",
            [t!("Copy path"), t!("Copy relative path")]
                .iter()
                .all(|row| document_labels.contains(row))
                && !document_labels.contains(&tr(REVEAL_LABEL)),
            json!({ "rows": document_labels }),
        );
        native::send_key(native, '\u{1b}', false)?;
        self.flushed(cx).await;

        // The looks, with the PDF's menu open: in Simplified Chinese every
        // row is Chinese, the PDF's file rows and the workspace's alike.
        use lattice_settings::InterfaceLanguage;
        use lattice_ui::Appearance;
        let looks = [
            (Appearance::Light, InterfaceLanguage::En, "en-light"),
            (Appearance::Dark, InterfaceLanguage::En, "en-dark"),
            (Appearance::Light, InterfaceLanguage::ZhCn, "zh-light"),
        ];
        // Without the shots asked for, one Chinese look is enough to say the
        // rows are translated; the whole round would only disturb the steps
        // after this one.
        let shooting = std::env::var_os("LATTICE_E2E_SHOTS").is_some();
        for (appearance, language, look) in looks {
            if !shooting && language != InterfaceLanguage::ZhCn {
                continue;
            }
            cx.update(|cx| {
                lattice_ui::LatticeTheme::set_appearance(appearance, cx);
                crate::settings::update_appearance(cx, |a| a.interface_language = language);
            });
            self.flushed(cx).await;
            let pdf = self.pdf_tab(cx).context("the PDF's tab is drawn")?;
            native::send_mouse(native, native::Mouse::Moved, pdf.center())?;
            native::send_right_click(native, pdf.center())?;
            self.flushed(cx).await;
            if language == InterfaceLanguage::ZhCn {
                let chinese: Vec<String> = rows(cx).into_iter().map(|(label, _)| label).collect();
                let wanted = [
                    tr(REVEAL_LABEL),
                    t!("Copy path"),
                    t!("Copy relative path"),
                    t!("Maximize"),
                    t!("Float"),
                    t!("Hide"),
                ];
                let present = wanted
                    .iter()
                    .all(|row| chinese.iter().any(|label| label == row));
                // Trellis's own English must be gone, not just beside its
                // Chinese: each row it draws is the translated one.
                let english = [
                    "Show in Finder",
                    "Copy path",
                    "Copy relative path",
                    "Maximize",
                    "Restore size",
                    "Float",
                    "Dock",
                    "Hide",
                    "Close other tabs",
                ];
                let left_english = chinese.iter().any(|row| english.contains(&row.as_str()));
                steps.check(
                    &format!("a PDF's tab menu is in Simplified Chinese ({look})"),
                    present && !left_english,
                    json!({ "rows": chinese }),
                );
            }
            self.pdf_menu_shot(cx, &format!("pdf-tab-menu-{look}"))
                .await;
            native::send_key(native, '\u{1b}', false)?;
            self.flushed(cx).await;
        }
        Ok(())
    }

    /// The PDF's tab in its strip, as last laid out.
    fn pdf_tab(&self, cx: &mut AsyncApp) -> Option<Bounds<Pixels>> {
        cx.update(|cx| {
            let shell = self.shell.read(cx);
            let doc = shell.document(cx);
            let panel = trellis::model::panel_of_view(&doc, "pdf")?;
            shell
                .workspace()
                .read(cx)
                .tab_bounds(&panel.id)
                .into_iter()
                .find(|(view, _)| view == "pdf")
                .map(|(_, bounds)| bounds)
        })
    }

    /// The tab of the document `key` in its strip, as last laid out.
    fn document_tab(&self, cx: &mut AsyncApp, key: &str) -> Option<Bounds<Pixels>> {
        cx.update(|cx| {
            let shell = self.shell.read(cx);
            let view = shell.view_of_document(key, cx)?;
            let doc = shell.document(cx);
            let panel = trellis::model::panel_of_view(&doc, &view)?;
            shell
                .workspace()
                .read(cx)
                .tab_bounds(&panel.id)
                .into_iter()
                .find(|(id, _)| *id == view)
                .map(|(_, bounds)| bounds)
        })
    }

    /// Save the window as `name` under `LATTICE_E2E_SHOTS`.
    async fn pdf_menu_shot(&self, cx: &mut AsyncApp, name: &str) {
        if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
            let path = Path::new(&dir).join(format!("{name}.png"));
            if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
                log::warn!("could not save {}: {error:#}", path.display());
            }
        }
    }
}
