//! A Markdown file moved in the tree keeps showing the same figure
//! (`markdown/mod.rs`'s own scratch fixtures), checked on a scratch
//! `e2e-notes.md`.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::super::{Run, Steps};
use anyhow::Result;

impl Run {
    /// The image as the visual editor holds it: the link its document names
    /// (the image node's `src`, read from the editor Tiptap hangs on its
    /// surface), the URL it was resolved to, and its natural width.
    pub(super) async fn markdown_image(&self, cx: &mut AsyncApp, island: &Entity<Island>) -> Value {
        self.evaluate(
            cx,
            island,
            "JSON.stringify((() => { let link = null; \
             document.querySelector('.lx-md-surface')?.editor?.state.doc.descendants((node) => { \
               if (link === null && node.type.name === 'image') link = node.attrs.src ?? null; }); \
             const img = document.querySelector('.lx-md-image img'); \
             return { link, src: img?.getAttribute('src') ?? null, width: img?.naturalWidth ?? -1 }; })())",
        )
        .await
    }

    /// Moved in the tree, the document keeps showing the same figure: the
    /// move rebases its relative image link to point at the same file from
    /// the new folder (the Tauri app's `rewriteMovedDocumentAssetPaths`),
    /// and the visual editor resolves that link from the document's new
    /// folder (a relative link is relative to the document, CommonMark).
    /// `drafts/figures/` holds a figure of the same name, so a page that
    /// took the new path but kept the old link would show that one instead;
    /// a page that kept the old path would find no file for `../figures/…`.
    pub(super) async fn markdown_moved(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
        island: &Entity<Island>,
    ) -> Result<()> {
        std::fs::create_dir_all(root.join("drafts/figures"))?;
        std::fs::write(root.join("drafts/figures/e2e-dot.png"), super::DOT_PNG)?;
        let tree = cx.update(|cx| self.shell.read(cx).file_tree().clone());
        let figure = "lattice://island/asset/figures/e2e-dot.png";
        let mut results = Vec::new();
        for (from, target, moved_to, link) in [
            (
                "e2e-notes.md",
                "drafts",
                "drafts/e2e-notes.md",
                "../figures/e2e-dot.png",
            ),
            (
                "drafts/e2e-notes.md",
                "",
                "e2e-notes.md",
                "figures/e2e-dot.png",
            ),
        ] {
            cx.update(|cx| {
                tree.update(cx, |tree, cx| tree.drop_on(from.into(), target.into(), cx))
            });
            let followed = self
                .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                    root.join(moved_to).is_file()
                        && shell
                            .read(cx)
                            .active_editor_path(cx)
                            .is_some_and(|path| path == moved_to)
                })
                .await;
            let on_disk = std::fs::read_to_string(root.join(moved_to))
                .is_ok_and(|text| text.contains(&format!("![A dot]({link})")));
            let shown = |image: &Value| {
                image["link"] == link
                    && image["src"]
                        .as_str()
                        .is_some_and(|src| src.starts_with(figure))
                    && image["width"] == 4
            };
            let mut image = Value::Null;
            let started = std::time::Instant::now();
            while started.elapsed() < Duration::from_secs(15) {
                image = self.markdown_image(cx, island).await;
                if shown(&image) {
                    break;
                }
                self.real_time(cx, Duration::from_millis(200), "poll the image again")
                    .await;
            }
            let resolved = shown(&image);
            results.push(json!({
                "to": moved_to, "followed": followed, "on_disk": on_disk,
                "resolved": resolved, "image": image,
            }));
        }
        steps.check(
            "a Markdown file moved in the tree and back: its image link is rebased to the same figure, and the visual editor resolves it from the file's new folder",
            results.iter().all(|result| {
                result["followed"] == true && result["on_disk"] == true && result["resolved"] == true
            }),
            json!(results),
        );
        Ok(())
    }
}
