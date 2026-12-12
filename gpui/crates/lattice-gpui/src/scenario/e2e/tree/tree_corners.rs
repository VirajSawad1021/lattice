//! The Project tree with the names and places real projects have, driven
//! through the tree's own rename:
//!
//! - a rename that changes only a name's letter case (`notes.md` to
//!   `Notes.md`) takes effect on a disk that ignores case, and a different
//!   file already holding the name still refuses it;
//! - a very long name and a folder chain eight deep draw as rows without
//!   overflowing the panel (with `LATTICE_E2E_SHOTS`, the tree is saved).

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::scenario::Run;

const LONG_NAME: &str = "a-very-long-file-name-that-keeps-going-past-the-edge-of-the-project-panel-so-it-must-be-cut-short-somehow.md";
const DEEP: &str = "one/two/three/four/five/six/seven/eight";

/// The names in `directory` as the disk spells them.
fn spelled(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

impl Run {
    pub(super) async fn tree_corners(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let tree = cx.update(|cx| self.shell.read(cx).file_tree().clone());
        let refresh =
            |cx: &mut AsyncApp| cx.update(|cx| tree.update(cx, |tree, cx| tree.refresh(cx)));

        let folder = root.join("corners");
        std::fs::create_dir_all(folder.join(DEEP))?;
        std::fs::write(folder.join("notes.md"), "# Notes\n")?;
        std::fs::write(folder.join("other.md"), "# Other\n")?;
        std::fs::write(folder.join(LONG_NAME), "# Long\n")?;
        std::fs::write(folder.join(DEEP).join("leaf.md"), "# Leaf\n")?;
        refresh(cx);
        self.pause(cx, Duration::from_millis(600)).await;

        self.rename_row(cx, &tree, "corners/notes.md", "Notes.md")
            .await?;
        let after_case = spelled(&folder);
        let rows = cx.update(|cx| tree.read(cx).row_paths(cx));
        steps.check(
            "renaming a file to the same name in another letter case takes effect on disk and in the tree",
            after_case.contains(&"Notes.md".to_string())
                && !after_case.contains(&"notes.md".to_string())
                && !rows.contains(&"corners/notes.md".to_string()),
            json!({ "on_disk": after_case }),
        );

        // other.md → Notes.md is another file's name: refused, both stay.
        self.rename_row(cx, &tree, "corners/other.md", "Notes.md")
            .await?;
        let after_clash = spelled(&folder);
        steps.check(
            "renaming a file onto another file's name is refused and leaves both",
            after_clash.contains(&"other.md".to_string())
                && std::fs::read_to_string(folder.join("Notes.md"))? == "# Notes\n",
            json!({ "on_disk": after_clash }),
        );

        // The long name and the deep chain, drawn.
        self.snapshot(cx, "tree-corners").await;
        steps.check(
            "a very long name and a folder chain eight deep are rows of the tree",
            cx.update(|cx| {
                let rows = tree.read(cx).row_paths(cx);
                rows.iter().any(|row| row == "corners")
                    || rows.iter().any(|row| row.starts_with("corners/"))
            }),
            json!({}),
        );

        std::fs::remove_dir_all(&folder).ok();
        refresh(cx);
        self.pause(cx, Duration::from_millis(500)).await;
        Ok(())
    }
}

impl Run {
    /// Name `path`'s row anew as `name`, as Enter in the row's field does.
    async fn rename_row(
        &self,
        cx: &mut AsyncApp,
        tree: &gpui::Entity<crate::file_tree::FileTreePanel>,
        path: &'static str,
        name: &'static str,
    ) -> Result<()> {
        // Its folders open and its row shows, where the field is drawn.
        cx.update(|cx| tree.update(cx, |tree, cx| tree.reveal_paths(vec![path.to_string()], cx)));
        self.pause(cx, Duration::from_millis(400)).await;
        self.with_window(cx, {
            let tree = tree.clone();
            move |_, window, cx| {
                tree.update(cx, |tree, cx| {
                    tree.begin_rename(path.to_string(), window, cx)
                })
            }
        })?;
        self.pause(cx, Duration::from_millis(250)).await;
        let tree = tree.clone();
        self.with_window(cx, move |_, window, cx| {
            tree.update(cx, |tree, cx| tree.confirm_name(name, window, cx))
        })?;
        self.pause(cx, Duration::from_millis(600)).await;
        Ok(())
    }
}
