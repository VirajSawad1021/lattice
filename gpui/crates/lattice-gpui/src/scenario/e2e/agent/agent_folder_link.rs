//! A folder link clicked in the Agent panel. Synara's embedded chat posts
//! `synara:open-file { filePath: "chapters" }` for a `chapters/` link, and the
//! island's bridge (`useSynaraHost` → `openProjectPath`) posts
//! `agent:open-path { path: "chapters" }` to the host, which is what this
//! module sends from the page. The folder is selected in the file tree; the
//! source editor does not refuse it as a binary file.

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::super::{Fixture, Steps};
use crate::{notices, scenario::Run};

impl Run {
    pub(super) async fn agent_folder_link(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        fixture: &Fixture,
    ) -> Result<()> {
        let root = fixture.root.clone();
        let stack = cx.update(notices::install);
        cx.update(|cx| stack.update(cx, |stack, cx| stack.clear(cx)));
        self.open(cx, &root.join("main.tex"), Some(1))?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.show_view("agent", true, window, cx))
        })?;
        let surface = cx.update(|cx| self.shell.read(cx).agent.panel.read(cx).surface().clone());
        let island = cx.update(|cx| surface.read(cx).island().cloned());
        let Some(island) = island else {
            steps.check(
                "the Agent panel hosts the Agent island",
                false,
                json!({ "reason": "no island" }),
            );
            return Ok(());
        };
        let drawn = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                surface.read(cx).is_drawn()
            })
            .await;
        let before = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let tree = shell.file_tree().read(cx);
            (tree.selected_paths(cx), tree.row_paths(cx))
        });
        let folder_is_dir = root.join("chapters").is_dir();
        let posted = self
            .evaluate(
                cx,
                &island,
                "(() => { window.latticeHost.post('agent:open-path', { path: 'chapters' }); return 'true'; })()",
            )
            .await;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).file_tree().read(cx).selected_paths(cx) == ["chapters"]
        })
        .await;
        let titles = cx.update(|cx| stack.read(cx).titles());
        let details = cx.update(|cx| stack.read(cx).details());
        let (selected, rows, active) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let tree = shell.file_tree().read(cx);
            (
                tree.selected_paths(cx),
                tree.row_paths(cx),
                shell
                    .active_editor()
                    .map(|editor| editor.read(cx).path().display().to_string()),
            )
        });
        let refused = titles
            .iter()
            .any(|title| title.contains("binary or unsupported file"));
        let facts = json!({
            "drawn": drawn,
            "chapters_is_a_folder": folder_is_dir,
            "posted": posted,
            "before": { "selected": before.0, "rows": before.1 },
            "notice_titles": titles,
            "notice_details": details,
            "tree_selected": selected,
            "tree_rows": rows,
            "active_editor": active,
        });
        println!("SCRATCH-FACTS {facts}");
        steps.check(
            "a folder link from the Agent selects that folder in the file tree, with no error notice",
            !refused && selected == ["chapters"] && active.as_deref().is_some_and(|path| path.ends_with("main.tex")),
            facts,
        );
        Ok(())
    }
}
