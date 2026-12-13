//! Folding a Markdown list in the visual editor (`list-folds.ts` in the
//! engine, `editor_panel/list_folds.rs` keeping the folds), driven with
//! native events on the visual editor of a scratch file:
//!
//! - a press on an item's bullet folds it, hiding its nested list, the file's
//!   bytes as they were, and the fold is kept for the file;
//! - a press on a leaf item's bullet changes nothing;
//! - ⌘. folds the item holding the caret (its parent, from a leaf) and
//!   ⌘⇧. unfolds every item;
//! - with the caret in a folded item's text, ArrowDown steps over its hidden
//!   children onto the next visible item;
//! - the tab closed and the file opened again draws the item folded;
//! - the open file renamed in the file tree keeps its folds under the new
//!   name, and the item stays drawn folded.
//!
//! Zooming into an item, kept in the same store, is in `zoom.rs`.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity, Pixels, Point};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::{
    editor_panel::{EditorPanel, list_folds},
    native,
};

mod zoom;

const FILE: &str = "e2e-outline.md";

const OUTLINE: &str = "# Outline

- Parent
  - Child one
  - Child two
- Leaf
- Second
  - Nested
";

/// The page's view of the top-level item at `index`: its fold state, the
/// height of its nested list (0 when hidden), the point on its bullet and
/// one inside its text (both brought into view first).
fn item_facts(index: usize) -> String {
    format!(
        "(() => {{ const item = document.querySelectorAll('.lx-md-surface > ul > li')[{index}]; if (!item) return null; \
         item.scrollIntoView({{ block: 'center' }}); const r = item.getBoundingClientRect(); \
         const style = getComputedStyle(item); const size = parseFloat(style.fontSize); \
         const line = parseFloat(style.lineHeight) || size * 1.6; const dot = getComputedStyle(item, '::after'); \
         const text = item.querySelector(':scope > p, :scope > div > p') ?? item; const t = text.getBoundingClientRect(); \
         const nested = item.querySelector(':scope > ul, :scope > div > ul'); \
         return JSON.stringify({{ state: item.getAttribute('data-lx-fold'), expanded: item.getAttribute('aria-expanded'), \
           nested: nested ? nested.getBoundingClientRect().height : null, \
           bullet: [r.left + parseFloat(dot.left) + parseFloat(dot.width) / 2, r.top + line / 2], text: [t.left + 12, t.top + line / 2] }}); }})()"
    )
}

fn to_window(bounds: gpui::Bounds<Pixels>, xy: &Value) -> Option<Point<Pixels>> {
    let x = xy.get(0)?.as_f64()?;
    let y = xy.get(1)?.as_f64()?;
    Some(bounds.origin + gpui::point(gpui::px(x as f32), gpui::px(y as f32)))
}

impl Run {
    pub(super) async fn markdown_outline(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let _front = self.foreground(cx, "markdown outline folds").await?;
        let path = root.join(FILE);
        std::fs::write(&path, OUTLINE)?;
        let panel = self.open(cx, &path, None)?;
        let Some(island) = self.outline_island(cx, &panel).await else {
            steps.check(
                "a Markdown list item's bullet pressed folds the item",
                false,
                json!({ "drawn": false }),
            );
            return Ok(());
        };
        let native = self.native(cx)?;
        // A press on the bullet of "Parent".
        let parent = self.item_state(cx, &island, 0).await;
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &parent["bullet"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
            self.flushed(cx).await;
            native::send_mouse(native, native::Mouse::Down, point)?;
            // The fold happens on release: a bullet also drags its item.
            self.flushed(cx).await;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            list_folds::page_folds(root, FILE)
                .as_array()
                .is_some_and(|folds| !folds.is_empty())
        })
        .await;
        let folded = self.item_state(cx, &island, 0).await;
        let saved = list_folds::page_folds(root, FILE);
        let unchanged = std::fs::read_to_string(&path).is_ok_and(|text| text == OUTLINE);
        steps.check(
            "a Markdown list item's bullet pressed folds the item, hiding its nested list; the fold is kept for the file and the file's bytes stay as they were",
            parent["state"] == "open"
                && folded["state"] == "folded"
                && folded["expanded"] == "false"
                && folded["nested"].as_f64().is_none_or(|height| height < 1.)
                && saved.as_array().is_some_and(|folds| folds.len() == 1 && folds[0]["text"] == "Parent")
                && unchanged,
            json!({ "before": parent, "after": folded, "saved": saved, "unchanged": unchanged }),
        );

        // A press on a leaf's bullet.
        let leaf = self.item_state(cx, &island, 1).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &leaf["bullet"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.real_time(
            cx,
            Duration::from_millis(300),
            "nothing folds on leaf press",
        )
        .await;
        let leaf_after = self.item_state(cx, &island, 1).await;
        let saved = list_folds::page_folds(root, FILE);
        steps.check(
            "a Markdown list item without children has nothing to fold: its bullet pressed changes no fold",
            leaf["state"].is_null()
                && leaf_after["state"].is_null()
                && saved.as_array().is_some_and(|folds| folds.len() == 1),
            json!({ "before": leaf, "after": leaf_after, "saved": saved }),
        );

        // ⌘. at the caret in "Second", then ⌘⇧. unfolding all.
        let second = self.item_state(cx, &island, 2).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &second["text"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.flushed(cx).await;
        // Queued as the keyboard's: in the key window AppKit sends ⌘. as Cancel, and the page gets the press only
        // when it is the application's current event (lattice-webview's `command_period.rs`).
        native::queue_chord(native, '.', true, false, false)?;
        self.flushed(cx).await;
        let second_folded = self.item_state(cx, &island, 2).await;
        steps.check(
            "⌘. folds the Markdown list item holding the caret",
            second["state"] == "open" && second_folded["state"] == "folded",
            json!({ "before": second, "after": second_folded }),
        );
        // ⌘⇧. as a US keyboard types it, `>`.
        native::queue_chord(native, '>', true, false, true)?;
        self.flushed(cx).await;
        let (first_open, second_open) = (
            self.item_state(cx, &island, 0).await,
            self.item_state(cx, &island, 2).await,
        );
        steps.check(
            "⌘⇧. unfolds every folded item when all of them with children are folded",
            first_open["state"] == "open" && second_open["state"] == "open",
            json!({ "first": first_open, "second": second_open }),
        );

        // Fold again and reopen the file: the fold is drawn again.
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &first_open["bullet"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            list_folds::page_folds(root, FILE)
                .as_array()
                .is_some_and(|folds| folds.len() == 1 && folds[0]["text"] == "Parent")
        })
        .await;

        // The caret in the folded item's text, then ArrowDown: it steps over the hidden children onto the next
        // visible item. (Sent to the page as a key event, which its handler reads as the window's would be.)
        let folded_parent = self.item_state(cx, &island, 0).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &folded_parent["text"])) {
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.flushed(cx).await;
        let stepped = self
            .evaluate(
                cx,
                &island,
                "(() => { const surface = document.querySelector('.lx-md-surface'); \
                 surface.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true })); \
                 const at = getSelection()?.anchorNode; \
                 return (at?.nodeType === 1 ? at : at?.parentElement)?.closest('li')?.textContent?.trim().slice(0, 4) ?? null; })()",
            )
            .await;
        steps.check(
            "ArrowDown from a folded Markdown list item steps over its hidden children onto the next visible item",
            stepped == "Leaf",
            json!({ "caret in": stepped }),
        );

        // Closing the tab and opening the file again reads the folds back from the store the app writes to disk;
        // a relaunch is out of reach of this scenario, and reads the same file.
        self.close_tab(cx, panel)?;
        self.flushed(cx).await;
        let panel = self.open(cx, &path, None)?;
        let reopened = match self.outline_island(cx, &panel).await {
            Some(island) => Some(self.item_state(cx, &island, 0).await),
            None => None,
        };
        steps.check(
            "a Markdown file closed and opened again draws the folded list item folded",
            reopened
                .as_ref()
                .is_some_and(|facts| facts["state"] == "folded"),
            json!({ "reopened": reopened, "saved": list_folds::page_folds(root, FILE) }),
        );
        // The open file renamed in the file tree: its folds follow it to the new path, and the item stays folded.
        const RENAMED: &str = "e2e-outline-renamed.md";
        if let Some(project) = cx.update(|cx| self.shell.read(cx).project().cloned()) {
            cx.update(|cx| project.update(cx, |project, cx| project.rescan(cx)));
        }
        self.real_time(cx, Duration::from_millis(500), "rescan lands in the tree")
            .await;
        let tree = cx.update(|cx| self.shell.read(cx).file_tree().clone());
        self.with_window(cx, |_, window, cx| {
            tree.update(cx, |tree, cx| tree.begin_rename(FILE.into(), window, cx))
        })?;
        self.flushed(cx).await;
        self.with_window(cx, |_, window, cx| {
            tree.update(cx, |tree, cx| tree.confirm_name(RENAMED, window, cx))
        })?;
        let renamed = root.join(RENAMED);
        self.wait_for(cx, Duration::from_secs(8), |_, _| {
            renamed.is_file() && !path.exists()
        })
        .await;
        self.real_time(
            cx,
            Duration::from_millis(500),
            "fold store follows the rename",
        )
        .await;
        let (old, new) = (
            list_folds::page_folds(root, FILE),
            list_folds::page_folds(root, RENAMED),
        );
        let drawn = match self.outline_island(cx, &panel).await {
            Some(island) => Some(self.item_state(cx, &island, 0).await),
            None => None,
        };
        steps.check(
            "a renamed Markdown file's folds follow it to its new path and the item stays folded",
            old.as_array().is_some_and(Vec::is_empty)
                && new
                    .as_array()
                    .is_some_and(|folds| folds.len() == 1 && folds[0]["text"] == "Parent")
                && drawn
                    .as_ref()
                    .is_some_and(|facts| facts["state"] == "folded"),
            json!({ "old": old, "new": new, "drawn": drawn }),
        );
        self.close_tab(cx, panel)?;
        Ok(())
    }

    /// The top-level item `index`'s facts once two reads a quarter second
    /// apart agree (an animation or a pane still resizing moves its bullet).
    async fn item_state(&self, cx: &mut AsyncApp, island: &Entity<Island>, index: usize) -> Value {
        let script = item_facts(index);
        let mut last = self.evaluate(cx, island, &script).await;
        for _ in 0..10 {
            self.real_time(cx, Duration::from_millis(250), "animation moves the bullet")
                .await;
            let next = self.evaluate(cx, island, &script).await;
            if next == last {
                break;
            }
            last = next;
        }
        last
    }

    /// The file's visual editor once drawn, with its lists.
    async fn outline_island(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
    ) -> Option<Entity<Island>> {
        let drawn = self
            .wait_for(cx, Duration::from_secs(40), |_, cx| {
                panel
                    .read(cx)
                    .markdown_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
        let island = cx.update(|cx| {
            panel
                .read(cx)
                .markdown_document()
                .and_then(|document| document.read(cx).island().cloned())
        })?;
        if !drawn {
            return None;
        }
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            let count = self
                .evaluate(
                    cx,
                    &island,
                    "document.querySelectorAll('.lx-md-surface > ul > li').length",
                )
                .await;
            if count == 3 {
                return Some(island);
            }
            self.real_time(cx, Duration::from_millis(150), "poll the list items again")
                .await;
        }
        None
    }
}

/// This file's registration as the e2e module `markdown_outline` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 83,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_panel/list_folds.rs",
        "src/editor/markdown/engine/list-folds.ts",
        "src/editor/markdown/engine/list-zoom.ts",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move {
            run.markdown_outline(cx, steps, &fixture.root).await?;
            run.markdown_outline_zoom(cx, steps, &fixture.root).await
        })
    },
};
