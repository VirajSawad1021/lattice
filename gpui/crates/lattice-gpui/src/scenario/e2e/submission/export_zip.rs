//! The e2e checks of Export ZIP, as the classic app had it (`exportProjectZip`):
//! the export saves what an editor holds before it writes the project's
//! sources to the archive, the build's output left out.

use std::{io::Read as _, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::super::Steps;
use crate::scenario::Run;

impl Run {
    pub(super) async fn export_zip_checks(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &std::path::Path,
    ) -> Result<()> {
        // An edit not yet saved goes into the archive.
        let file = root.join("export-zip-check.tex");
        std::fs::write(&file, "draft\n")?;
        let editor = self.open(cx, &file, Some(1))?;
        self.pause(cx, Duration::from_millis(200)).await;
        let typed = "Exported unsaved. ";
        self.with_window(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor
                    .editor()
                    .update(cx, |editor, cx| editor.insert(typed, window, cx))
            })
        })?;
        let scratch = tempfile::tempdir()?;
        let zip = scratch.path().join("project.zip");
        {
            let zip = zip.clone();
            self.with_window(cx, move |shell, _, cx| {
                shell.update(cx, |shell, cx| shell.export_project_zip_to(zip, cx))
            })?;
        }
        let written = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                zip.is_file() && !shell.read(cx).exporting_zip()
            })
            .await;
        let (names, held) = read_archive(&zip);
        steps.check(
            "Export ZIP saves the editor's edits, then writes the project's sources without the build's output",
            written
                && names.iter().any(|name| name == "main.tex")
                && held.contains(typed)
                && !names.iter().any(|name| name.ends_with(".aux") || name.ends_with(".log")),
            json!({ "written": written, "entries": names, "check_file": held }),
        );
        let stack = cx.update(crate::notices::install);
        let saved_card = cx
            .update(|cx| stack.read(cx).cards())
            .into_iter()
            .find(|card| card.title == format!("Saved to {}", zip.display()));
        steps.check(
            "Export ZIP says where it saved the archive and offers Show in Finder",
            saved_card
                .as_ref()
                .is_some_and(|card| card.actions == ["Show in Finder".to_string()]),
            json!({ "card": saved_card.map(|card| (card.title, card.actions)) }),
        );
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));
        self.close_tab(cx, editor)?;
        std::fs::remove_file(&file).ok();
        Ok(())
    }
}

/// The archive's entries, and the text it holds for the check file.
fn read_archive(path: &std::path::Path) -> (Vec<String>, String) {
    let Ok(file) = std::fs::File::open(path) else {
        return (Vec::new(), String::new());
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return (Vec::new(), String::new());
    };
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(|name| name.to_string()))
        .collect();
    let mut held = String::new();
    if let Ok(mut entry) = archive.by_name("export-zip-check.tex") {
        entry.read_to_string(&mut held).ok();
    }
    (names, held)
}
