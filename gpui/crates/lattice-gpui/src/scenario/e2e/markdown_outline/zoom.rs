//! Zooming into a Markdown list item in the visual editor (`list-zoom.ts`,
//! kept beside the folds by `editor_panel/list_folds.rs`), on a second
//! scratch file opened after another so there is a place to go back to:
//!
//! - hovering an item shows the focus icon 3 px before the fold ring of its
//!   bullet (no drag grip: the bullet drags the item), and pressing it zooms into the item: its text becomes the
//!   title under breadcrumbs, the rest of the file is not drawn, the file's
//!   bytes stay as they were and the zoom is kept for the file;
//! - the zoomed item's children draw their bullets as far in from its title
//!   as a top-level list draws them from the text column;
//! - ⌘[ while zoomed zooms out and is the page's, ⌘[ with no zoom goes back
//!   to the file shown before, and ⌘] with the caret in an item zooms into it;
//! - the tab closed and the file opened again is zoomed into the same item.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::json;

use super::super::{Steps, page_pointer::dispatch_hover};
use super::to_window;
use crate::{
    editor_panel::{EditorPanel, list_folds},
    native,
    scenario::Run,
};

const ZOOM_FILE: &str = "e2e-zoom.md";

const ZOOM_OUTLINE: &str = "- Alpha
  - Alpha one
    - Deep
  - Alpha two
- Beta
  - Beta one
";

impl Run {
    /// Zooming into a list item with the focus icon and ⌘] / ⌘[ (see the module's notes).
    pub(super) async fn markdown_outline_zoom(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let _front = self.foreground(cx, "markdown outline zoom").await?;
        // A file shown first, so that ⌘[ with nothing zoomed has somewhere to go back to.
        let earlier = root.join("e2e-outline-renamed.md");
        let path = root.join(ZOOM_FILE);
        std::fs::write(&path, ZOOM_OUTLINE)?;
        let first = if earlier.is_file() {
            Some(self.open(cx, &earlier, None)?)
        } else {
            None
        };
        self.pause(cx, Duration::from_millis(500)).await;
        let panel = self.open(cx, &path, None)?;
        let Some(island) = self.zoom_island(cx, &panel).await else {
            steps.check(
                "hovering a Markdown list item shows a focus icon that zooms into it",
                false,
                json!({ "drawn": false }),
            );
            return Ok(());
        };
        let native = self.native(cx)?;
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));
        self.zoom_shot(cx, "zoom-before").await?;

        // How far in from the text column a top-level list draws its first bullet: the zoomed item's own list is checked against it below.
        let top_bullet = self
            .evaluate(
                cx,
                &island,
                "(() => { const list = document.querySelector('.lx-md-surface > ul'); const item = list?.querySelector(':scope > li'); if (!item) return null; \
                 const dot = getComputedStyle(item, '::after'); \
                 return item.getBoundingClientRect().left + parseFloat(dot.left) + parseFloat(dot.width) / 2 - list.getBoundingClientRect().left; })()",
            )
            .await;

        // Hover the first item's text: the focus icon appears 3 px before its bullet's fold ring.
        // The ring is not drawn on a hovered text, so its left edge is read from the dot: 3 px clear and a 1 px line (lattice-visual-editor.css).
        // The native move never reaches WebKit (`page_pointer.rs`), so the page is given the move itself.
        let facts = self.item_state(cx, &island, 0).await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &facts["text"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
        }
        if let (Some(x), Some(y)) = (facts["text"][0].as_f64(), facts["text"][1].as_f64()) {
            self.evaluate(cx, &island, &dispatch_hover(x, y)).await;
        }
        self.pause(cx, Duration::from_millis(400)).await;
        let icon = self
            .evaluate(
                cx,
                &island,
                "(() => { const icon = document.querySelector('.lx-md-zoom-focus'); if (!icon) return null; \
                 const item = document.querySelectorAll('.lx-md-surface > ul > li')[0]; const dot = getComputedStyle(item, '::after'); \
                 const i = icon.querySelector('svg').getBoundingClientRect(); const r = item.getBoundingClientRect(); \
                 const grip = document.querySelector('.lx-md-block-control.is-grip')?.querySelector('svg')?.getBoundingClientRect(); \
                 const ringLeft = r.left + parseFloat(dot.left) - 3 - 1; \
                 return JSON.stringify({ width: i.width, gap: ringLeft - i.right, clear: grip ? i.left - grip.right : null, \
                   title: icon.title, at: [i.left + i.width / 2, i.top + i.height / 2] }); })()",
            )
            .await;
        steps.check(
            "hovering a Markdown list item shows a 14 px focus icon 3 px before its bullet's fold ring, with the list's own grip to its left and not overlapping it, titled with its key",
            icon["width"].as_f64().is_some_and(|width| (width - 14.).abs() < 0.6)
                && icon["gap"].as_f64().is_some_and(|gap| (gap - 3.).abs() < 1.5)
                && icon["clear"].as_f64().is_some_and(|clear| (2.0..10.0).contains(&clear))
                && icon["title"].as_str().is_some_and(|title| title.contains('⌘')),
            json!({ "icon": icon }),
        );

        // Pressing the icon zooms into the item.
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &icon["at"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            list_folds::page_zoom(root, ZOOM_FILE).is_object()
        })
        .await;
        let zoomed = self
            .evaluate(
                cx,
                &island,
                "(() => { const root = document.querySelector('.lx-zoom-root'); \
                 const title = root?.querySelector(':scope > p'); \
                 const crumbs = Array.from(document.querySelectorAll('.lx-md-zoom-crumbs .lx-md-zoom-crumb')).map((c) => c.textContent); \
                 const hidden = Array.from(document.querySelectorAll('.lx-md-surface > ul > li')).filter((li) => li.getBoundingClientRect().height === 0 && li.classList.contains('lx-zoom-hidden')).length; \
                 return JSON.stringify({ title: title?.textContent ?? null, titleSize: title ? parseFloat(getComputedStyle(title).fontSize) : null, \
                   body: parseFloat(getComputedStyle(document.querySelector('.lx-md-surface')).fontSize), crumbs, hidden, \
                   rail: !!document.querySelector('.visual-heading-rail') && getComputedStyle(document.querySelector('.visual-heading-rail')).display !== 'none' }); })()",
            )
            .await;
        let saved = list_folds::page_zoom(root, ZOOM_FILE);
        let unchanged = std::fs::read_to_string(&path).is_ok_and(|text| text == ZOOM_OUTLINE);
        steps.check(
            "pressing the focus icon zooms into the item: its text is the title under breadcrumbs, the rest of the file is not drawn, the zoom is kept for the file and the file's bytes stay as they were",
            zoomed["title"] == "Alpha"
                && zoomed["titleSize"].as_f64().zip(zoomed["body"].as_f64()).is_some_and(|(title, body)| title > body * 1.3)
                && zoomed["crumbs"].as_array().is_some_and(|crumbs| crumbs.len() == 2 && crumbs[1] == "Alpha")
                && zoomed["hidden"] == 1
                && saved["text"] == "Alpha"
                && unchanged,
            json!({ "zoomed": zoomed, "saved": saved, "unchanged": unchanged }),
        );

        // The zoomed item's children are its page's list: their bullets sit as far in from the title as a top-level list's from the text column,
        // not a nested list's further step (trial feedback: the bullet under a zoomed title sat too far right).
        let child_bullet = self
            .evaluate(
                cx,
                &island,
                "(() => { const title = document.querySelector('.lx-zoom-root > p'); const child = document.querySelector('.lx-zoom-root > ul > li'); \
                 if (!title || !child) return null; const dot = getComputedStyle(child, '::after'); \
                 return child.getBoundingClientRect().left + parseFloat(dot.left) + parseFloat(dot.width) / 2 - title.getBoundingClientRect().left; })()",
            )
            .await;
        steps.check(
            "a zoomed Markdown list item's children draw their bullets as far in from its title as a top-level list draws them from the text column",
            child_bullet
                .as_f64()
                .zip(top_bullet.as_f64())
                .is_some_and(|(child, top)| (child - top).abs() < 0.6),
            json!({ "child bullet from title": child_bullet, "top-level bullet from text column": top_bullet }),
        );

        self.zoom_shot(cx, "zoom-after").await?;

        // A press on the empty page below the zoomed item's last child starts a new empty child there.
        let before = self
            .evaluate(
                cx,
                &island,
                "document.querySelectorAll('.lx-zoom-root > ul > li').length",
            )
            .await;
        let blank = self
            .evaluate(
                cx,
                &island,
                "(() => { const r = document.querySelector('.lx-md-surface').getBoundingClientRect(); \
                 const last = document.querySelector('.lx-zoom-root').getBoundingClientRect(); \
                 return JSON.stringify({ at: [r.left + r.width / 2, Math.min(r.bottom - 10, last.bottom + 120)] }); })()",
            )
            .await;
        if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &blank["at"])) {
            native::send_mouse(native, native::Mouse::Moved, point)?;
            native::send_mouse(native, native::Mouse::Down, point)?;
            native::send_mouse(native, native::Mouse::Up, point)?;
        }
        self.pause(cx, Duration::from_millis(400)).await;
        let after = self
            .evaluate(
                cx,
                &island,
                "(() => { const items = document.querySelectorAll('.lx-zoom-root > ul > li'); const caret = getSelection().anchorNode; \
                 const row = caret && (caret.nodeType === 1 ? caret : caret.parentElement)?.closest('li'); \
                 return JSON.stringify({ items: items.length, last: items[items.length - 1]?.textContent ?? null, caretInLast: !!row && row === items[items.length - 1] }); })()",
            )
            .await;
        steps.check(
            "pressing the empty page below a zoomed item's last child starts a new empty child with the caret in it",
            before.as_u64().is_some_and(|before| after["items"] == before + 1)
                && after["last"] == ""
                && after["caretInLast"] == true,
            json!({ "before": before, "after": after, "at": blank["at"] }),
        );

        // The tab closed and the file opened again: zoomed into the same item.
        self.close_tab(cx, panel)?;
        self.pause(cx, Duration::from_millis(300)).await;
        let panel = self.open(cx, &path, None)?;
        let reopened = match self.zoom_island(cx, &panel).await {
            Some(island) => Some(
                self.evaluate(
                    cx,
                    &island,
                    "document.querySelector('.lx-zoom-root > p')?.textContent ?? null",
                )
                .await,
            ),
            None => None,
        };
        steps.check(
            "a Markdown file closed and opened again is zoomed into the same list item",
            reopened.as_ref().is_some_and(|title| *title == "Alpha"),
            json!({ "reopened": reopened, "saved": list_folds::page_zoom(root, ZOOM_FILE) }),
        );

        // ⌘[ while zoomed zooms out, and stays in the file. ⌘[ is the page's
        // only while the page has the keyboard, which a file opened again
        // does not until it is pressed (with GPUI's view the first responder
        // ⌘[ is the app's Back), so the caret goes into the title first.
        if let Some(island) = self.zoom_island(cx, &panel).await {
            let reopened_focus = self.evaluate(cx, &island, "document.hasFocus()").await;
            let title = self
                .evaluate(
                    cx,
                    &island,
                    "(() => { const t = document.querySelector('.lx-zoom-root > p')?.getBoundingClientRect(); \
                     return t ? JSON.stringify({ at: [t.left + 12, t.top + t.height / 2] }) : null; })()",
                )
                .await;
            let bounds = cx.update(|cx| island.read(cx).bounds(cx));
            if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &title["at"])) {
                native::send_mouse(native, native::Mouse::Down, point)?;
                native::send_mouse(native, native::Mouse::Up, point)?;
            }
            self.pause(cx, Duration::from_millis(200)).await;
            native::send_chord(native, '[', true, false, false)?;
            self.pause(cx, Duration::from_millis(500)).await;
            let out = self.evaluate(cx, &island, "document.querySelector('.lx-zoom-root') === null && document.querySelectorAll('.lx-md-surface > ul > li').length").await;
            let front = cx.update(|cx| self.shell.read(cx).active_editor_path(cx));
            steps.check(
                "⌘[ while zoomed zooms out one level and the file stays the front one",
                out == 2 && front.as_deref().is_some_and(|name| name.ends_with(ZOOM_FILE)) && list_folds::page_zoom(root, ZOOM_FILE).is_null(),
                json!({ "visible items": out, "front": front, "saved": list_folds::page_zoom(root, ZOOM_FILE), "reopened page focused": reopened_focus, "title": title }),
            );
            // ⌘[ with nothing zoomed is the app's Back: to the file shown before.
            if first.is_some() {
                native::send_chord(native, '[', true, false, false)?;
                self.pause(cx, Duration::from_millis(800)).await;
                let back = cx.update(|cx| self.shell.read(cx).active_editor_path(cx));
                steps.check(
                    "⌘[ with no zoom is still the app's Back",
                    back.as_deref()
                        .is_some_and(|name| name.ends_with("e2e-outline-renamed.md")),
                    json!({ "front": back }),
                );
            }
        }
        // ⌘] with the caret in an item zooms into it.
        let panel = self.open(cx, &path, None)?;
        if let Some(island) = self.zoom_island(cx, &panel).await {
            let beta = self.item_state(cx, &island, 1).await;
            let bounds = cx.update(|cx| island.read(cx).bounds(cx));
            if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &beta["text"])) {
                native::send_mouse(native, native::Mouse::Down, point)?;
                native::send_mouse(native, native::Mouse::Up, point)?;
            }
            self.pause(cx, Duration::from_millis(200)).await;
            native::send_chord(native, ']', true, false, false)?;
            self.pause(cx, Duration::from_millis(500)).await;
            let title = self
                .evaluate(
                    cx,
                    &island,
                    "document.querySelector('.lx-zoom-root > p')?.textContent ?? null",
                )
                .await;
            steps.check(
                "⌘] with the caret in a Markdown list item zooms into it",
                title == "Beta" && list_folds::page_zoom(root, ZOOM_FILE)["text"] == "Beta",
                json!({ "title": title, "saved": list_folds::page_zoom(root, ZOOM_FILE) }),
            );
            native::send_chord(native, '[', true, false, false)?;
            self.pause(cx, Duration::from_millis(300)).await;
        }
        self.close_tab(cx, panel)?;
        Ok(())
    }

    /// The window as composited, into `LATTICE_E2E_SHOTS` when it names a folder (the change's Before and After pictures).
    async fn zoom_shot(&self, cx: &mut AsyncApp, name: &str) -> Result<()> {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return Ok(());
        };
        let number = native::window_number(self.native(cx)?);
        native::order_front(self.native(cx)?);
        self.pause(cx, Duration::from_millis(600)).await;
        let _ = std::process::Command::new("screencapture")
            .args(["-x", "-o", &format!("-l{number}")])
            .arg(Path::new(&dir).join(format!("{name}.png")))
            .status();
        Ok(())
    }

    /// The zoom file's visual editor once drawn with its two top-level items.
    async fn zoom_island(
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
            // A zoomed page keeps its top-level items in the document, so the count is the file's.
            if count == 2 {
                return Some(island);
            }
            self.pause(cx, Duration::from_millis(150)).await;
        }
        None
    }
}
