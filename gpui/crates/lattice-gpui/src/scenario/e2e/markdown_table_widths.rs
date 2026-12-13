//! A Markdown table's column widths (`table-column-widths.ts` in the engine,
//! `editor_panel/table_widths.rs` keeping them), driven with native
//! mouse events on the visual editor of a scratch file with two tables:
//!
//! - a drag of the first table's first border widens that column by the
//!   distance dragged, the file's bytes as they were, and the widths are
//!   kept for that table (saved at index 0), with the window's Markdown
//!   page built ahead dropped and the next one built halfway through the
//!   drag;
//! - the tab closed and the file opened again draws the dragged table at
//!   the widths kept. The second table is never sized here, so nothing is
//!   kept for it and it comes back at its content's widths, as it was.
//!
//! The other column and row behaviours (the resize cursor, a double-click
//! fit, a press after a lost mouse-up, row heights, a column added on disk)
//! are checked by the engine's unit tests in `table-column-widths.test.tsx`.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity, Pixels, Point};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::{
    editor_panel::{EditorPanel, table_widths},
    native,
};

const FILE: &str = "e2e-tables.md";

const TABLES: &str = "# Tables

| Model | Score |
| --- | --- |
| Base | 1 |

Between the tables.

| A fairly long header for fitting | B | C |
| --- | --- | --- |
| x | y | z |
";

/// How far the border is dragged, in the page's pixels.
const DRAG: f64 = 80.;

/// The page's view of a table: its first header cell's right edge (brought
/// into view first), its columns' set widths, and whether a drag or a fit
/// has sized it (`data-sized`).
fn table_facts(index: usize) -> String {
    format!(
        "(() => {{ const table = document.querySelectorAll('.lx-md-surface table')[{index}]; if (!table) return null; \
         const cell = table.querySelector('th'); cell.scrollIntoView({{ block: 'center' }}); const r = cell.getBoundingClientRect(); \
         return JSON.stringify({{ edge: [r.right - 1, r.top + r.height / 2], width: cell.offsetWidth, \
           cols: [...table.querySelectorAll('col')].map((col) => col.style.width), sized: table.hasAttribute('data-sized') }}); }})()"
    )
}

/// Counts what the page hears of a drag (its moves, the last one's x, and its
/// release), read back into the drag step's detail: a drag the page stopped
/// hearing part-way tells itself apart from one the page heard and dropped.
/// The press is kept too (where it landed, and whether the editor took it as
/// a border's, which `preventDefault`s it), with the moves heard before each
/// window blur or hide, either of which ends a drag unkept
/// (`table-column-widths.ts`).
const HEARD: &str = "(() => { const heard = window.__e2eHeard = { moves: 0, last: null, up: false, down: null, taken: null, blurs: [], hidden: [] }; \
     const move = (event) => { heard.moves += 1; heard.last = event.clientX; }; \
     const down = (event) => { heard.down = [event.clientX, event.clientY, event.target?.nodeName ?? null]; }; \
     const taken = (event) => { heard.taken = event.defaultPrevented; }; \
     const blur = () => { heard.blurs.push(heard.moves); }; \
     const hide = () => { if (document.hidden) heard.hidden.push(heard.moves); }; \
     const up = () => { heard.up = true; removeEventListener('mousemove', move, true); removeEventListener('mouseup', up, true); \
       removeEventListener('mousedown', down, true); removeEventListener('mousedown', taken); \
       removeEventListener('blur', blur); document.removeEventListener('visibilitychange', hide); }; \
     addEventListener('mousemove', move, true); addEventListener('mouseup', up, true); \
     addEventListener('mousedown', down, true); addEventListener('mousedown', taken); \
     addEventListener('blur', blur); document.addEventListener('visibilitychange', hide); return true; })()";

/// The widths kept for the table saved at `index` (the file's tables have
/// distinct signatures, so each is saved at its own index).
fn kept_at(saved: &Value, index: u64) -> Vec<f64> {
    saved
        .as_array()
        .and_then(|tables| tables.iter().find(|table| table["index"] == index))
        .and_then(|table| table["widths"].as_array())
        .map(|widths| widths.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// Whether `window` keeps a Markdown page built ahead.
fn markdown_page_ahead(window: &gpui::Window, cx: &gpui::App) -> bool {
    lattice_webview::spares_in(window.window_handle(), cx)
        .iter()
        .any(|entry| entry == "markdown/index.html")
}

fn px_widths(facts: &Value) -> Vec<f64> {
    facts["cols"]
        .as_array()
        .map(|cols| {
            cols.iter()
                .filter_map(|col| col.as_str()?.strip_suffix("px")?.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

impl Run {
    pub(super) async fn markdown_table_widths(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // A native press on the page makes its window key: the module's
        // pointer work runs in one foreground section.
        let _front = self.foreground(cx, "table column widths").await?;
        let path = root.join(FILE);
        std::fs::write(&path, TABLES)?;
        let panel = self.open(cx, &path, None)?;
        let Some(island) = self.table_island(cx, &panel).await else {
            steps.check(
                "a Markdown table's column border dragged resizes the column",
                false,
                json!({ "drawn": false }),
            );
            return Ok(());
        };
        // The window keeps a Markdown page built ahead, as it has a few
        // seconds after any Markdown file opens, so the drag below replaces
        // it whatever the modules before this one opened.
        let ahead = self
            .with_window(cx, |_, window, cx| {
                crate::structured::prewarm_pages(window, cx);
                markdown_page_ahead(window, cx)
            })
            .unwrap_or(false);
        let native = self.native(cx)?;
        let to_window = |bounds: gpui::Bounds<Pixels>, xy: &Value| -> Option<Point<Pixels>> {
            let x = xy.get(0)?.as_f64()?;
            let y = xy.get(1)?.as_f64()?;
            Some(bounds.origin + gpui::point(gpui::px(x as f32), gpui::px(y as f32)))
        };

        // Hover, then drag the first table's first border.
        let before = self.settled_page(cx, &island, &table_facts(0)).await?;
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));
        let edge = bounds.and_then(|bounds| to_window(bounds, &before["edge"]));
        let mut built = false;
        if let Some(edge) = edge {
            native::send_mouse(
                native,
                native::Mouse::Moved,
                edge - gpui::point(gpui::px(20.), gpui::px(0.)),
            )?;
            // WebKit hears a moved mouse through its own tracking areas, an
            // out-of-process path GPUI's frame scheduler does not gate: a
            // flush (which only waits out GPUI's own paint) can land before
            // WebKit has put the border into resize mode for the drag below.
            self.real_time(
                cx,
                Duration::from_millis(80),
                "WebKit's tracking area applies the hover from the first move",
            )
            .await;
            native::send_mouse(native, native::Mouse::Moved, edge)?;
            self.real_time(
                cx,
                Duration::from_millis(150),
                "WebKit's tracking area engages resize mode before the drag",
            )
            .await;
            // A mouse-moved event sent to the window does not reach the
            // page's view (WebKit hears moves through its tracking areas),
            // so the page is also given the move at the same point.
            let [x, y] =
                [&before["edge"][0], &before["edge"][1]].map(|v| v.as_f64().unwrap_or_default());
            self.evaluate(
                cx,
                &island,
                &format!(
                    "(() => {{ const target = document.elementFromPoint({x}, {y}); \
                     target?.dispatchEvent(new MouseEvent('mousemove', {{ bubbles: true, clientX: {x}, clientY: {y} }})); \
                     return true; }})()"
                ),
            )
            .await;
            self.evaluate(cx, &island, HEARD).await;
            native::send_mouse(native, native::Mouse::Down, edge)?;
            for step in 1..=8 {
                if step == 5 {
                    // Halfway, the page built ahead is dropped and the next
                    // one built, as the app builds one a few seconds after a
                    // page opens. The dropped page, never shown, must leave
                    // the keyboard with the page being dragged, which ends
                    // its drag on losing it (gpui-webview-hide-leaves-keyboard.diff),
                    // and the new one's composition surface, mounted
                    // mid-drag, must leave the drag's moves and release
                    // reaching the page (gpui-fast-composition-keeps-drag.diff).
                    built = self
                        .with_window(cx, |_, window, cx| {
                            crate::structured::drop_markdown_pages(cx);
                            crate::structured::prewarm_pages(window, cx);
                            markdown_page_ahead(window, cx)
                        })
                        .unwrap_or(false);
                    self.real_time(cx, Duration::from_millis(100), "poll for the spare page")
                        .await;
                }
                let dx = DRAG as f32 * step as f32 / 8.;
                native::send_mouse(
                    native,
                    native::Mouse::Dragged,
                    edge + gpui::point(gpui::px(dx), gpui::px(0.)),
                )?;
                self.real_time(
                    cx,
                    Duration::from_millis(30),
                    "the page's resize handler processes the drag move",
                )
                .await;
            }
            native::send_mouse(
                native,
                native::Mouse::Up,
                edge + gpui::point(gpui::px(DRAG as f32), gpui::px(0.)),
            )?;
        }
        let kept = |cx: &mut AsyncApp| cx.update(|_| table_widths::page_widths(root, FILE));
        self.wait_for(cx, Duration::from_secs(3), |_, _| {
            !kept_at(&table_widths::page_widths(root, FILE), 0).is_empty()
        })
        .await;
        let after = self.evaluate(cx, &island, &table_facts(0)).await;
        let heard = self
            .evaluate(cx, &island, "JSON.stringify(window.__e2eHeard ?? null)")
            .await;
        let widths = px_widths(&after);
        let expected = before["width"].as_f64().unwrap_or_default() + DRAG;
        let saved = kept(cx);
        let unchanged = std::fs::read_to_string(&path).is_ok_and(|text| text == TABLES);
        steps.check(
            "a Markdown table's column border dragged widens the column by the distance dragged; the widths are kept for that table and the file's bytes stay as they were",
            after["sized"] == true
                && widths.first().is_some_and(|width| (width - expected).abs() <= 2.)
                && kept_at(&saved, 0).len() == 2
                && kept_at(&saved, 0).first().zip(widths.first()).is_some_and(|(kept, shown)| (kept - shown).abs() < 0.5)
                && unchanged
                && ahead
                && built,
            json!({ "before": before, "after": after, "expected": expected, "saved": saved, "unchanged": unchanged, "heard": heard, "ahead": ahead, "built": built }),
        );

        // Closed and opened again: the dragged table comes back at its widths.
        const REOPENED: &str = "a Markdown file closed and opened again draws the dragged table at the column widths kept";
        self.close_tab(cx, panel)?;
        self.flushed(cx).await;
        let panel = self.open(cx, &path, None)?;
        let Some(island) = self.table_island(cx, &panel).await else {
            steps.check(REOPENED, false, json!({ "drawn": false }));
            return Ok(());
        };
        let mut first = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            first = self.evaluate(cx, &island, &table_facts(0)).await;
            if first["sized"] == true {
                break;
            }
            self.real_time(cx, Duration::from_millis(150), "poll the table facts again")
                .await;
        }
        let saved = kept(cx);
        let shown = px_widths(&first);
        let widths = kept_at(&saved, 0);
        steps.check(
            REOPENED,
            !widths.is_empty()
                && shown.len() == widths.len()
                && shown
                    .iter()
                    .zip(&widths)
                    .all(|(shown, kept)| (shown - kept).abs() < 0.5),
            json!({ "first": first, "saved": saved }),
        );
        self.close_tab(cx, panel)?;
        Ok(())
    }

    /// `script`'s value once the page has drawn a frame and two reads a
    /// frame apart agree on where its table is and where the page sits in the
    /// window: a pane still moving between the read and the press moves a
    /// border out from under it. A layout change eases the panes to their
    /// new places over `trellis::runtime::motion::LAYOUT_MS` (460 ms); a
    /// press placed by where the page stood partway through landed 13
    /// points into the next column.
    async fn settled_page(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<Island>,
        script: &str,
    ) -> Result<Value> {
        let geometry = |facts: &Value, cx: &mut AsyncApp| {
            let place = cx.update(|cx| {
                island
                    .read(cx)
                    .bounds(cx)
                    .map(|bounds| format!("{bounds:?}"))
            });
            json!([facts["edge"], facts["width"], place])
        };
        let mut facts = self.evaluate(cx, island, script).await;
        let mut at = geometry(&facts, cx);
        // Bounded by time, not frames: an easing outlasts 20 frames.
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            self.frame_after_input(cx).await?;
            let next = self.evaluate(cx, island, script).await;
            if next.is_null() && facts.is_null() {
                return Ok(next);
            }
            let next_at = geometry(&next, cx);
            if !next.is_null() && next_at == at {
                return Ok(next);
            }
            (facts, at) = (next, next_at);
        }
        Ok(facts)
    }

    /// The file's visual editor once drawn, with its tables.
    async fn table_island(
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
                    "document.querySelectorAll('.lx-md-surface table').length",
                )
                .await;
            if count == 2 {
                return Some(island);
            }
            self.real_time(cx, Duration::from_millis(150), "poll the tables again")
                .await;
        }
        None
    }
}

/// This file's registration as the e2e module `markdown_table_widths` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 81,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_panel/table_widths.rs",
        "src/editor/markdown/engine/table-column-widths.ts",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.markdown_table_widths(cx, steps, &fixture.root)),
};
