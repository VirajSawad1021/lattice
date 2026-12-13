//! Settings › Appearance's line width on a `.tex` file's Visual view
//! (lattice#1489): the page's text column is the measure the setting names,
//! as the visual Markdown editor's is (`--prose-measure`, set by
//! `islands/shared/editor-type.ts` and read by `latex-visual.css`), not a
//! fixed 760px whatever is chosen.

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_settings::ProseLineWidth;
use lattice_webview::Island;
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::settings;

/// The page's column (the scroller's width inside the padding that centres
/// the measure: line numbers and text), and sixty characters of the prose
/// face.
const COLUMN: &str = "(() => { const content = document.querySelector('.cm-latex-visual .cm-content'); \
    if (!content) return JSON.stringify(null); \
    const probe = document.createElement('span'); \
    probe.style.cssText = 'position:absolute;visibility:hidden;font-family:var(--prose-font);font-size:var(--prose-font-size);width:60ch'; \
    document.body.appendChild(probe); const ch = probe.getBoundingClientRect().width; probe.remove(); \
    const scroller = content.closest('.cm-scroller'); const style = getComputedStyle(scroller); \
    return JSON.stringify({ width: scroller.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight), \
      scroller: scroller.clientWidth, ch }); })()";

fn width(page: &Value) -> f64 {
    page["width"].as_f64().unwrap_or(f64::NAN)
}

impl Run {
    pub(super) async fn latex_visual_line_width(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        island: &Entity<Island>,
    ) -> Result<()> {
        // A wide window, so the page has room for more than sixty characters
        // beside the outline rail: at a laptop's width the PDF beside it
        // leaves the page under 60ch, and every setting draws the same column.
        let window_was = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let wide = self
            .resize_to(
                cx,
                f32::from(window_was.width) + 800.,
                f32::from(window_was.height),
            )
            .await?;
        let was = cx.update(|cx| settings::get(cx).appearance.prose_line_width);
        let before = self.evaluate(cx, island, COLUMN).await;
        // Wait for the column to leave `from`'s width, as each change lands.
        let settle = async |cx: &mut AsyncApp, from: f64| {
            let started = std::time::Instant::now();
            let mut page = Value::Null;
            while started.elapsed() < Duration::from_secs(5) {
                self.real_time(cx, Duration::from_millis(150), "page layout poll tick")
                    .await;
                page = self.evaluate(cx, island, COLUMN).await;
                if (width(&page) - from).abs() >= 1. {
                    break;
                }
            }
            page
        };
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.prose_line_width = ProseLineWidth::Ch60)
        });
        let narrow = settle(cx, width(&before)).await;
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.prose_line_width = ProseLineWidth::Full)
        });
        let full = settle(cx, width(&narrow)).await;
        cx.update(|cx| settings::update_appearance(cx, |a| a.prose_line_width = was));
        settle(cx, width(&full)).await;
        self.resize_to(
            cx,
            f32::from(window_was.width),
            f32::from(window_was.height),
        )
        .await
        .ok();
        steps.check(
            "Settings' line width sets the Visual view's column: at most sixty characters of the prose face, then the page's whole width",
            width(&narrow) < width(&before) - 40.
                // The outline rail's clearance can take more than the measure leaves.
                && width(&narrow) <= narrow["ch"].as_f64().unwrap_or(f64::NAN) + 2.
                && width(&full) >= width(&before) - 1.
                && width(&full) > width(&narrow),
            json!({ "before": before, "narrow": narrow, "full": full, "window": wide }),
        );
        Ok(())
    }
}
