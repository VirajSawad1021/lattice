//! Settings › Appearance's Visual Markdown editor type on an open visual
//! editor, on a scratch `e2e-type.md`: a font size, line height and line
//! width chosen there redraw the page as they change (`doc:editor-type`,
//! `islands/shared/editor-type.ts`), and the group's Restore defaults puts
//! back the editor's own metrics and nothing else.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{EditorTypeGroup, ProseLineWidth};
use serde_json::{Value, json};

use super::super::{Run, Steps};
use crate::{editor_panel::DocumentView, native, settings};

const NOTES: &str = "# Type\n\nA paragraph long enough to fill the visual editor's text column from one side to the other, so its box is the column's width whatever the measure is, and then some more words to be sure it wraps.\n";

/// The first paragraph's computed size and line height, and its box's width;
/// the page's width, and the lanes beside the text that no line width takes.
const READ: &str = "(() => { const p = document.querySelector('.lx-md-surface p'); if (!p) return JSON.stringify(null); \
    const style = getComputedStyle(p); \
    const probe = (width) => { const probe = document.createElement('span'); probe.style.cssText = 'position:absolute;visibility:hidden;width:' + width; p.appendChild(probe); const w = probe.getBoundingClientRect().width; probe.remove(); return w; }; \
    return JSON.stringify({ panel: document.querySelector('.lx-md-surface').clientWidth, size: parseFloat(style.fontSize), line: parseFloat(style.lineHeight), width: p.getBoundingClientRect().width, \
      ch: probe('60ch'), lanes: probe('calc(var(--lx-md-rail-lane) + 2 * var(--lx-md-gutter))') }); })()";

fn metric(page: &Value, key: &str) -> f64 {
    page[key].as_f64().unwrap_or(f64::NAN)
}

/// The page's whole text width: the panel inside its lanes.
fn text_box(page: &Value) -> f64 {
    metric(page, "panel") - metric(page, "lanes")
}

impl Run {
    /// The window as the screen composes it, the visual editor's webview
    /// with it (the offscreen read-back has GPUI's frame alone), into
    /// `LATTICE_E2E_SHOTS`; none on a locked screen.
    pub(in crate::scenario) async fn composited_shot(
        &self,
        cx: &mut AsyncApp,
        name: &str,
    ) -> Result<()> {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return Ok(());
        };
        let native = self.native(cx)?;
        native::order_front(native);
        self.flushed(cx).await;
        let out = Path::new(&dir).join(format!("{name}.png"));
        let saved = std::process::Command::new("screencapture")
            .args(["-x", "-o", &format!("-l{}", native::window_number(native))])
            .arg(&out)
            .status()
            .is_ok_and(|status| status.success());
        if !saved {
            log::warn!("e2e shot {name}: no composited capture (a locked screen?)");
        }
        Ok(())
    }

    pub(in crate::scenario) async fn markdown_type_settings(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let name = "the visual editor's font size, line height and line width from Settings redraw the open page as they change, and its Restore defaults puts back the editor's own metrics, the source editor's choice kept";
        let path = root.join("e2e-type.md");
        std::fs::write(&path, NOTES)?;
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
            steps.check(name, false, json!({ "drawn": drawn }));
            return Ok(());
        };
        // A wide window, so the default 760px column has room on either
        // side, and Preview: the visual editor alone, as wide as the panel.
        let window_was = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let wide = self
            .resize_to(
                cx,
                f32::from(window_was.width) + 800.,
                f32::from(window_was.height),
            )
            .await?;
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.set_document_view(DocumentView::Preview, window, cx)
                });
            }
        })?;
        self.flushed(cx).await;
        let was = cx.update(|cx| settings::get(cx).appearance.clone());
        // The baseline is the 760px column, which is no longer the default.
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.prose_line_width = ProseLineWidth::Default)
        });
        self.real_time(cx, Duration::from_millis(400), "page applies the new width")
            .await;
        let before = self.evaluate(cx, &island, READ).await;
        let shots = std::env::var_os("LATTICE_E2E_SHOTS").is_some();
        if shots {
            self.composited_shot(cx, "markdown-type-default").await?;
        }

        // Wait for the page to show `size`, as each change lands.
        let settle = async |cx: &mut AsyncApp, size: f64| {
            let started = std::time::Instant::now();
            let mut page = Value::Null;
            while started.elapsed() < Duration::from_secs(5) {
                self.real_time(cx, Duration::from_millis(150), "poll the page size again")
                    .await;
                page = self.evaluate(cx, &island, READ).await;
                if metric(&page, "size") == size {
                    break;
                }
            }
            page
        };
        cx.update(|cx| {
            settings::update_appearance(cx, |a| {
                a.editor_font_size = 17.;
                a.prose_font_size = 16.;
                a.prose_line_height = 2.;
                a.prose_line_width = ProseLineWidth::Ch60;
            })
        });
        let narrow = settle(cx, 16.).await;
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.prose_line_width = ProseLineWidth::Full)
        });
        self.real_time(cx, Duration::from_millis(400), "page applies the new width")
            .await;
        let full = self.evaluate(cx, &island, READ).await;
        if shots {
            self.composited_shot(cx, "markdown-type-full-width").await?;
        }
        // Not the default, so the restore below is what puts the width back.
        cx.update(|cx| {
            settings::update_appearance(cx, |a| a.prose_line_width = ProseLineWidth::Ch80)
        });
        cx.update(|cx| settings::restore_editor_type(EditorTypeGroup::Prose, cx));
        let restored = settle(cx, metric(&before, "size")).await;
        let after = cx.update(|cx| settings::get(cx).appearance.clone());
        cx.update(|cx| settings::update_appearance(cx, |a| *a = was.clone()));
        self.resize_to(
            cx,
            f32::from(window_was.width),
            f32::from(window_was.height),
        )
        .await
        .ok();

        let close = |a: f64, b: f64| (a - b).abs() < 1.;
        steps.check(
            name,
            metric(&before, "size") == 14.
                && close(metric(&before, "line"), 14. * 1.7)
                && metric(&narrow, "size") == 16.
                && close(metric(&narrow, "line"), 32.)
                // Sixty characters of the chosen size: narrower than the
                // default 760px column.
                && close(metric(&narrow, "width"), metric(&narrow, "ch"))
                && metric(&narrow, "width") < metric(&before, "width")
                // The default is the 760px column, or the page's whole text
                // width where the panel leaves less (a small screen, the PDF
                // beside it); Full is that whole width.
                && close(metric(&before, "width"), text_box(&before).min(760.))
                && close(metric(&full, "width"), text_box(&full))
                && metric(&restored, "size") == metric(&before, "size")
                && close(metric(&restored, "line"), metric(&before, "line"))
                && close(metric(&restored, "width"), metric(&full, "width"))
                && after.prose_line_width == ProseLineWidth::Full
                && after.editor_font_size == 17.,
            json!({
                "before": before,
                "narrow": narrow,
                "full": full,
                "restored": restored,
                "sourceKept": after.editor_font_size,
                "window": wide,
            }),
        );
        Ok(())
    }
}
