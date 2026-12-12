//! The visual editor's text selection as drawn (`drawn-selection.ts`, LEO-272),
//! on a scratch `e2e-selection.md` with an italic paragraph that wraps, a
//! heading, a list, a quote over a rule, a CJK paragraph, a code block and a
//! table, on a light and a dark page:
//!
//! - a selection on a paragraph's first line, and one from its first line to
//!   the end of its last ("perception?"), draw one band per line, each as
//!   tall as its line (the block's line height, not only its glyphs) and
//!   covering its glyphs: the lines of one block meet with no seam and no
//!   overlap, a lower line's band is as tall as the first's, and none reaches
//!   out of its block into the gap between blocks;
//! - a selection that runs past a line's end into the next block draws
//!   nothing past that line's last glyph (no fill to the column's edge or
//!   across the gap between blocks);
//! - the whole document selected bands every heading, item, quote, CJK and
//!   code line the same way, and paints nothing over a code block's header;
//! - pressing a block's own grip (the real `.lx-md-block-control.is-grip`
//!   button, hovered then clicked with native mouse events, as a person
//!   would) selects the whole block as one box outset 4px past its own
//!   border box, with no text highlight inside it, for a paragraph, a whole
//!   numbered list (hovered left of its items, where the list itself, not
//!   one of them, takes the grip), a quote right above a rule (with nothing
//!   painted down to the rule), a code block and a table (its header
//!   included); the toolbar over it offers only what the whole block can
//!   take;
//! - the table row and column handles' icon sits centred in its button, on
//!   both axes, in both themes.
//!
//! Each band is judged against the selected glyphs measured one character at
//! a time, apart from how the layer groups them, and the box of the block
//! they are in. With `LATTICE_E2E_SHOTS`
//! set it saves the window as the screen shows it for each case.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_ui::{Appearance, LatticeTheme};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::editor_panel::DocumentView;

mod grip;
mod rule_gap;

const FILE: &str = "e2e-selection.md";

const NOTES: &str = "# Selection

*Do vision-language models misread images—and intermediate visual thoughts are often the cure? We ask whether thinking in a visual latent space works better than words alone, and whether it can sharpen perception?*

## A heading long enough to wrap onto a second line in a narrow column of the visual editor

1. A list item long enough to wrap onto a second line in the visual editor's column, with a few more words to be sure.
2. A second item.

> A quote long enough to wrap onto a second line in the visual editor's column, so that its lower line is checked as well.

---

视觉语言模型为什么会误读图像？我们研究在视觉潜空间中思考是否比只用文字更好，以及它能否让感知更加敏锐，这一段足够长，会在编辑器的栏里换到第二行甚至第三行。

```python
def perceive(image):
    return model.read(image)
```

| Surface | Cue |
| --- | --- |
| SVG | Vector |
| Canvas | Raster |
";

/// Select from `start`'s `start_at`th character to `end`'s `end_at`th, each
/// looked up in the surface's text, through the focused editor, and bring
/// the start into view. An empty `end` selects the whole document.
fn select(start: &str, start_at: usize, end: &str, end_at: usize) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); const editor = surface?.editor; if (!editor) return 'no editor'; \
         if ({end:?} === '') {{ editor.chain().focus().selectAll().run(); surface.querySelector('p')?.scrollIntoView({{ block: 'start' }}); return 'all'; }} \
         const find = (needle, at) => {{ const walker = document.createTreeWalker(surface, NodeFilter.SHOW_TEXT); \
           for (let node = walker.nextNode(); node; node = walker.nextNode()) {{ const index = node.nodeValue.indexOf(needle); \
             if (index >= 0) return editor.view.posAtDOM(node, index + at); }} return null; }}; \
         const from = find({start:?}, {start_at}); const to = find({end:?}, {end_at}); if (from == null || to == null) return 'missing'; \
         editor.chain().focus().setTextSelection({{ from, to }}).run(); \
         const at = editor.view.domAtPos(from).node; (at.nodeType === 1 ? at : at.parentElement)?.closest('p, h1, h2, li, blockquote')?.scrollIntoView({{ block: 'center' }}); \
         return 'selected'; }})()"
    )
}

/// The drawn bands, and the selected glyphs measured a character at a time
/// (a code line's indentation is text):
/// per text block and visual line, the leftmost and rightmost glyph edges
/// and the glyphs' height, with the block's font size, line height and the
/// top and bottom of its border box.
const MEASURE: &str = "(() => { const surface = document.querySelector('.lx-md-surface'); const page = getSelection(); \
    if (!surface || !page.rangeCount) return JSON.stringify(null); const range = page.getRangeAt(0); \
    const blocks = 'p, h1, h2, h3, h4, h5, h6, li, td, th, pre'; const all = [...surface.querySelectorAll(blocks)]; \
    const lines = []; const probe = document.createRange(); \
    const walker = document.createTreeWalker(surface, NodeFilter.SHOW_TEXT); \
    for (let node = walker.nextNode(); node; node = walker.nextNode()) { if (!range.intersectsNode(node)) continue; \
      const block = node.parentElement.closest(blocks); if (!block) continue; const style = getComputedStyle(block); const frame = block.getBoundingClientRect(); \
      for (let i = 0; i < node.nodeValue.length; i += 1) { const ch = node.nodeValue[i]; if (ch === '\\n' || (block.tagName !== 'PRE' && /\\s/.test(ch))) continue; \
        probe.setStart(node, i); probe.setEnd(node, i + 1); \
        if (range.compareBoundaryPoints(Range.START_TO_START, probe) > 0 || range.compareBoundaryPoints(Range.END_TO_END, probe) < 0) continue; \
        for (const r of probe.getClientRects()) { if (r.width < 0.5) continue; const mid = (r.top + r.bottom) / 2; \
          let line = lines.find((l) => l.block === block && mid > l.top && mid < l.bottom); \
          if (!line) { line = { block, tag: block.tagName.toLowerCase(), left: r.left, right: r.right, top: r.top, bottom: r.bottom, size: parseFloat(style.fontSize), leading: parseFloat(style.lineHeight), blockTop: frame.top, blockBottom: frame.bottom }; lines.push(line); } \
          else { line.left = Math.min(line.left, r.left); line.right = Math.max(line.right, r.right); line.top = Math.min(line.top, r.top); line.bottom = Math.max(line.bottom, r.bottom); } } } } \
    const bands = [...document.querySelectorAll('.lx-md-selection-band')].map((band) => { const r = band.getBoundingClientRect(); \
      return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, blend: getComputedStyle(band).mixBlendMode }; }); \
    const chrome = [...surface.querySelectorAll('.lx-md-code-header')].map((header) => { const r = header.getBoundingClientRect(); return { left: r.left, right: r.right, top: r.top, bottom: r.bottom }; }); \
    return JSON.stringify({ theme: document.documentElement.dataset.theme, drawn: surface.hasAttribute('data-drawn-selection'), chrome, \
      lines: lines.map(({ block, ...line }) => ({ ...line, index: all.indexOf(block) })), bands }); })()";

fn num(value: &Value, key: &str) -> f64 {
    value[key].as_f64().unwrap_or(f64::NAN)
}

fn overlaps(band: &Value, line: &Value) -> bool {
    num(band, "top").max(num(line, "top")) < num(band, "bottom").min(num(line, "bottom"))
        && num(band, "left") < num(line, "right") + 1.
        && num(band, "right") > num(line, "left") - 1.
}

/// What is wrong with the bands of `page`: none when every selected line has
/// a band as tall as its line that covers its glyphs and ends at its last
/// one, one block's bands are all one height and its stacked lines meet with
/// no seam and no overlap, no band leaves its block for the gap between
/// blocks, and no band paints where no glyph is selected.
fn faults(page: &Value) -> Vec<String> {
    let mut faults = Vec::new();
    if page["drawn"] != true {
        faults.push("the native highlight is not handed to the drawn layer".into());
    }
    let lines = page["lines"].as_array().cloned().unwrap_or_default();
    let bands = page["bands"].as_array().cloned().unwrap_or_default();
    if lines.is_empty() {
        faults.push("no selected glyphs".into());
    }
    for band in &bands {
        if let Some(header) = page["chrome"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|header| {
                num(band, "top").max(num(header, "top"))
                    < num(band, "bottom").min(num(header, "bottom"))
                    && num(band, "left").max(num(header, "left"))
                        < num(band, "right").min(num(header, "right"))
            })
        {
            faults.push(format!(
                "a band over a code block's header: band {band}, header {header}"
            ));
        }
        let height = num(band, "bottom") - num(band, "top");
        let Some(line) = lines.iter().find(|line| overlaps(band, line)) else {
            faults.push(format!("a band over no selected glyph: {band}"));
            continue;
        };
        let size = num(line, "size");
        let leading = num(line, "leading");
        // The layer draws each band its block's line height tall, its edges on
        // whole pixels, and WebKit stacks lines a whole pixel apart (23px for
        // a 23.8px line height): a band is within a pixel of the line height.
        if (height - leading).abs() > 1. {
            faults.push(format!(
                "a band {height:.1}px tall on a {leading:.1}px line of {size:.1}px type"
            ));
        }
        if num(band, "top") > num(line, "top") + 0.5
            || num(band, "bottom") < num(line, "bottom") - 0.5
        {
            faults.push(format!(
                "a band that leaves part of its line's glyphs out: band {band}, glyphs {line}"
            ));
        }
        // A block's first and last bands are centred on their glyphs, so
        // they may cross its edge by their rounding; past that they reach
        // into the gap between blocks.
        if num(band, "top") < num(line, "blockTop") - 1.5
            || num(band, "bottom") > num(line, "blockBottom") + 1.5
        {
            faults.push(format!(
                "a band out of its block, into the gap between blocks: band {band}, glyphs {line}"
            ));
        }
        // A selected space where the line wraps may show: a space's width at most.
        if num(band, "right") > num(line, "right") + 0.4 * size
            || num(band, "left") < num(line, "left") - 1.5
        {
            faults.push(format!(
                "a band past its line's glyphs: band {band}, glyphs {line}"
            ));
        }
    }
    for line in &lines {
        let covered = bands.iter().any(|band| {
            overlaps(band, line)
                && num(band, "left") <= num(line, "left") + 1.5
                && num(band, "right") >= num(line, "right") - 1.5
        });
        if !covered {
            faults.push(format!("a selected line without its band: {line}"));
        }
    }
    let mut indexes: Vec<i64> = lines
        .iter()
        .filter_map(|line| line["index"].as_i64())
        .collect();
    indexes.dedup();
    for index in indexes {
        let mut own: Vec<&Value> = bands
            .iter()
            .filter(|band| {
                lines
                    .iter()
                    .any(|line| line["index"].as_i64() == Some(index) && overlaps(band, line))
            })
            .collect();
        own.sort_by(|a, b| num(a, "top").total_cmp(&num(b, "top")));
        let heights: Vec<f64> = own
            .iter()
            .map(|band| num(band, "bottom") - num(band, "top"))
            .collect();
        let low = heights.iter().copied().fold(f64::MAX, f64::min);
        let high = heights.iter().copied().fold(f64::MIN, f64::max);
        if heights.len() > 1 && high - low > 1.5 {
            faults.push(format!(
                "block {index}'s bands differ in height: {heights:?}"
            ));
        }
        // Lines side by side (a first line's tail over a second line's head)
        // need not meet; one over the other must, with no seam a pixel tall
        // and no overlap that the blend would paint darker.
        for pair in own.windows(2) {
            let (upper, lower) = (pair[0], pair[1]);
            let stacked = num(upper, "left") < num(lower, "right")
                && num(lower, "left") < num(upper, "right");
            if stacked && (num(lower, "top") - num(upper, "bottom")).abs() > 0.5 {
                faults.push(format!(
                    "block {index}'s lines do not meet: band {upper} above band {lower}"
                ));
            }
        }
    }
    faults
}

/// One case: its step, its shots' name, and what it selects (`select`).
struct Case {
    name: &'static str,
    shot: &'static str,
    from: (&'static str, usize),
    to: (&'static str, usize),
}

const CASES: [Case; 4] = [
    Case {
        name: "a selection on a paragraph's first line in the visual editor draws a band as tall as the line, ending at its last selected glyph",
        shot: "first-line",
        from: ("images", 0),
        to: ("intermediate visual", 19),
    },
    // Leo's second screenshot: from line one to "perception?" on the last.
    Case {
        name: "a selection from a paragraph's first line to the end of its last draws each lower line's band as tall as the first's, meeting the band above with no seam, and nothing past a line's last glyph",
        shot: "to-last-line",
        from: ("images", 6),
        to: ("perception?", 11),
    },
    Case {
        name: "a selection run past a paragraph's end into the next block paints nothing past either line's last glyph or across the gap between the blocks",
        shot: "past-line-end",
        from: ("sharpen", 0),
        to: ("A heading", 6),
    },
    Case {
        name: "the whole document selected in the visual editor bands every heading, list item, quote, CJK and code line as tall as its line and no wider, and nothing over the code block's header",
        shot: "all",
        from: ("", 0),
        to: ("", 0),
    },
];

impl Run {
    pub(super) async fn markdown_selection(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // Focusing the page's editor makes its window key: the module runs
        // in one foreground section.
        let _front = self.foreground(cx, "markdown selection").await?;
        let path = root.join(FILE);
        std::fs::write(&path, NOTES)?;
        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        let panel = self.open(cx, &path, None)?;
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
        });
        let Some(island) = island.filter(|_| drawn) else {
            steps.check(CASES[0].name, false, json!({ "drawn": drawn }));
            return Ok(());
        };
        // Preview: the visual editor alone, its column at its full measure.
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.set_document_view(DocumentView::Preview, window, cx)
                });
            }
        })?;
        self.pause(cx, Duration::from_millis(500)).await;

        for case in &CASES {
            let mut detail = serde_json::Map::new();
            let mut passed = true;
            for (appearance, label) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
                cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
                self.pause(cx, Duration::from_millis(300)).await;
                let script = select(case.from.0, case.from.1, case.to.0, case.to.1);
                let selected = self.evaluate(cx, &island, &script).await;
                let page = self.selection_settled(cx, &island, label).await;
                let found = faults(&page);
                passed &= found.is_empty();
                detail.insert(
                    label.into(),
                    json!({ "selected": selected, "faults": found, "page": page }),
                );
                self.composited_shot(cx, &format!("markdown-selection-{}-{label}", case.shot))
                    .await?;
            }
            steps.check(case.name, passed, Value::Object(detail));
        }

        self.markdown_selection_grip(cx, steps, &island).await?;

        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        Ok(())
    }

    /// The page measured once its bands and theme have settled (two reads alike).
    async fn selection_settled(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<Island>,
        theme: &str,
    ) -> Value {
        self.measure_settled(cx, island, MEASURE, Some(theme)).await
    }

    async fn measure_settled(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<Island>,
        script: &str,
        theme: Option<&str>,
    ) -> Value {
        let mut last = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            self.pause(cx, Duration::from_millis(150)).await;
            let page = self.evaluate(cx, island, script).await;
            if page == last && theme.is_none_or(|theme| page["theme"] == theme) {
                return page;
            }
            last = page;
        }
        last
    }
}

/// This file's registration as the e2e module `markdown_selection` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 82,
    needs: &[],
    setup: false,
    covers: &[
        "src/editor/markdown/engine/drawn-selection.ts",
        "src/editor/markdown/engine/lattice-visual-editor.css",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.markdown_selection(cx, steps, &fixture.root)),
};
