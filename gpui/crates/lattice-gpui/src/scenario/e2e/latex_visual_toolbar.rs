//! Visual mode's selection toolbar, shot beside the source editor's: the same
//! word selected in the source and then in the drawn page, at one window size,
//! in the light and the dark appearance, for the look review
//! (LATTICE_E2E_SHOTS). Each shot is also cropped to its own toolbar's rect,
//! which the step's detail records with the button pitch and corner radius.
//!
//! The source toolbar's behaviour is checked in `selection_toolbar.rs`; this
//! module adds the drawn page's own, whose selection is made with the double
//! click a writer makes, and the pair of shots.

// The page is drawn by WKWebView here, and only macOS composites it into a
// window shot (`window_shots`), as the other Visual modules do.
#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Entity, Pixels, Point, point, px};
use serde_json::{Value, json};

use super::Steps;
use crate::{
    editor_panel::{EditorPanel, choose_latex_view},
    native,
    scenario::Run,
};
use lattice_settings::LatexView;

const CHAPTER: &str = "chapters/intro.tex";
const WORD: &str = "introduces";

/// The word's page position, where the double click lands.
const SELECT: &str = "JSON.stringify((() => { \
    const root = document.querySelector('.cm-latex-visual') || document.querySelector('.cm-content'); \
    if (!root) return { found: false }; \
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT); \
    let node; \
    while ((node = walker.nextNode())) { \
      const index = node.textContent.indexOf('introduces'); \
      if (index < 0) continue; \
      const range = document.createRange(); \
      range.setStart(node, index); \
      range.setEnd(node, index + 'introduces'.length); \
      const rect = range.getBoundingClientRect(); \
      return { found: true, at: [rect.left + 2, rect.top + rect.height / 2] }; \
    } \
    return { found: false }; \
  })())";

/// What the page's toolbar shows now: its buttons, whether it is up, and
/// its geometry (page CSS pixels) for the comparison with the source bar.
const TOOLBAR: &str = "JSON.stringify((() => { \
    const bar = document.querySelector('.lx-tex-selection-toolbar'); \
    if (!bar) return { shown: false, buttons: [] }; \
    const buttons = [...bar.querySelectorAll('[data-action]')]; \
    const rect = bar.getBoundingClientRect(); \
    const cells = buttons.map((button) => button.getBoundingClientRect()); \
    const style = getComputedStyle(bar); \
    const icon = buttons[0] && buttons[0].querySelector('svg'); \
    return { shown: bar.classList.contains('is-shown'), \
      buttons: buttons.map((button) => button.dataset.action), \
      rect: [rect.left, rect.top, rect.width, rect.height], \
      pitch: cells.length > 1 ? cells[1].left - cells[0].left : null, \
      cell: cells[0] ? [cells[0].width, cells[0].height] : null, \
      icon: icon ? [icon.getBoundingClientRect().width, icon.getBoundingClientRect().height] : null, \
      radius: style.borderTopLeftRadius, padding: style.paddingTop, \
      face: style.backgroundColor, \
      page: getComputedStyle(document.querySelector('.cm-editor') || document.body).backgroundColor }; \
  })())";

impl Run {
    pub(super) async fn latex_visual_toolbar(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        self.real_time(cx, Duration::from_millis(1500), "project tree refresh")
            .await;
        let panel = self.open(cx, &root.join(CHAPTER), Some(1))?;

        // The source editor's toolbar, for the pair of shots.
        self.select_text(cx, &panel, WORD)?;
        let source_shown = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                let panel = panel.read(cx);
                panel.selection_toolbar_shown() && !panel.selection_toolbar_areas().is_empty()
            })
            .await;
        let source_rect = cx.update(|cx| panel.read(cx).selection_toolbar_areas().first().copied());
        self.toolbar_shots(cx, "latex-source-toolbar", source_rect)
            .await;
        steps.check(
            "the same word in the source shows the source editor's selection toolbar",
            source_shown,
            json!({ "shown": source_shown, "rect": source_rect.map(rect_json) }),
        );

        // The drawn page's toolbar, over the same word.
        cx.update(|cx| choose_latex_view(LatexView::Visual, cx));
        let drawn = self
            .wait_for(cx, Duration::from_secs(40), |_, cx| {
                panel
                    .read(cx)
                    .latex_visual_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
        let native = self.native(cx)?;
        let mut toolbar = Value::Null;
        let mut island_bounds = None;
        let mut caret_in_page = false;
        let mut keyboard_after = false;
        // A click into the page activates the app, and the page's toolbar
        // shows only while the page holds focus: the selection, the wait and
        // the shots run in the foreground.
        let front = self.foreground(cx, "latex visual toolbar").await?;
        if let Some(island) = self.island(cx, &panel).filter(|_| drawn) {
            let bounds = cx.update(|cx| island.read(cx).bounds(cx));
            island_bounds = bounds;
            let found = self.page(&island, cx, SELECT).await;
            if let Some(at) = bounds.and_then(|bounds| word_point(bounds, &found["at"])) {
                // The caret is in the page before the double click, as after
                // typing there, so the press gives WebKit no focus change to
                // take the keyboard back with. Another page in the window
                // (the right pane's) took it from this one on the second
                // press, which AppKit does not give back, and the toolbar
                // never showed (`gpui/patches/gpui-webview-press-outside.diff`).
                native::send_click(native, at)?;
                caret_in_page = self
                    .wait_for(cx, Duration::from_secs(3), |_, cx| {
                        island.read(cx).page_focused()
                    })
                    .await;
                // The page hears the click after AppKit has delivered it: its
                // caret is placed before the double click comes, as a
                // writer's comes well after the click that put it there.
                self.real_time(cx, Duration::from_millis(600), "page hears click first")
                    .await;
                native::send_mouse(native, native::Mouse::Moved, at)?;
                self.flushed(cx).await;
                native::send_double_click(native, at)?;
            }
            let started = std::time::Instant::now();
            while started.elapsed() < Duration::from_secs(10) {
                toolbar = self.page(&island, cx, TOOLBAR).await;
                if toolbar["shown"] == true {
                    break;
                }
                self.real_time(cx, Duration::from_millis(250), "toolbar poll tick")
                    .await;
            }
            keyboard_after = cx.update(|cx| island.read(cx).page_focused());
        }
        let visual_rect = island_bounds
            .zip(page_rect(&toolbar["rect"]))
            .map(|(island, rect)| Bounds::new(island.origin + rect.origin, rect.size));
        self.toolbar_shots(cx, "latex-visual-toolbar", visual_rect)
            .await;
        drop(front);
        steps.check(
            "a word selected in the drawn page shows the selection toolbar, with the formats it can take",
            drawn
                && caret_in_page
                && toolbar["shown"] == true
                && toolbar["buttons"]
                    .as_array()
                    .is_some_and(|buttons| buttons.len() == 5),
            json!({
                "drawn": drawn,
                "caret_in_page": caret_in_page,
                "keyboard_after": keyboard_after,
                "toolbar": toolbar,
                "island": island_bounds.map(rect_json),
                "window_rect": visual_rect.map(rect_json),
                "source_rect": source_rect.map(rect_json),
            }),
        );
        self.close_panel(cx, &panel).await?;
        Ok(())
    }

    /// Save the window, page included, as `<name>-light.png` and
    /// `<name>-dark.png` into `LATTICE_E2E_SHOTS`, when set, each with a
    /// `-crop` copy cut to `rect` (window points) and 12pt around it, so the
    /// ring and shadow show.
    async fn toolbar_shots(&self, cx: &mut AsyncApp, name: &str, rect: Option<Bounds<Pixels>>) {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return;
        };
        // Ordering the window front for `screencapture` activates the app.
        let _front = match self.foreground(cx, "latex visual toolbar shots").await {
            Ok(front) => front,
            Err(error) => {
                log::warn!("e2e shots {name}: {error:#}");
                return;
            }
        };
        if let Err(error) = self.window_shots(cx, name).await {
            log::warn!("e2e shots {name}: {error:#}");
            return;
        }
        let viewport = self
            .with_window(cx, |_, window, _| window.viewport_size())
            .ok();
        let (Some(rect), Some(viewport)) = (rect, viewport) else {
            return;
        };
        for suffix in ["light", "dark"] {
            let shot = Path::new(&dir).join(format!("{name}-{suffix}.png"));
            let crop = Path::new(&dir).join(format!("{name}-{suffix}-crop.png"));
            if let Err(error) = crop_shot(&shot, &crop, rect, viewport) {
                log::warn!("e2e crop {name}-{suffix}: {error:#}");
            }
        }
    }

    fn island(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
    ) -> Option<Entity<lattice_webview::Island>> {
        cx.update(|cx| {
            panel
                .read(cx)
                .latex_visual_document()
                .and_then(|document| document.read(cx).island().cloned())
        })
    }

    async fn page(
        &self,
        island: &Entity<lattice_webview::Island>,
        cx: &mut AsyncApp,
        script: &str,
    ) -> Value {
        let mut receiver = cx.update(|cx| island.read(cx).evaluate(script, cx));
        let started = std::time::Instant::now();
        loop {
            match receiver.try_recv() {
                Ok(Some(text)) => {
                    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                    return match &value {
                        Value::String(inner) => serde_json::from_str(inner).unwrap_or(value),
                        _ => value,
                    };
                }
                Ok(None) if started.elapsed() < Duration::from_secs(5) => {
                    self.real_time(cx, Duration::from_millis(50), "page value poll tick")
                        .await;
                }
                _ => return Value::Null,
            }
        }
    }
}

/// Cut `rect` (window points), with a 12pt margin, out of the shot at `from`,
/// scaled by the shot's pixels per window point.
fn crop_shot(
    from: &Path,
    to: &Path,
    rect: Bounds<Pixels>,
    viewport: gpui::Size<Pixels>,
) -> Result<()> {
    let shot = image::open(from)?;
    let scale = shot.width() as f32 / f32::from(viewport.width);
    let scale_y = shot.height() as f32 / f32::from(viewport.height);
    anyhow::ensure!(
        (scale - scale_y).abs() < 0.05,
        "the shot ({}x{}) is not the window's content ({viewport:?})",
        shot.width(),
        shot.height()
    );
    let margin = 12.;
    let x = ((f32::from(rect.origin.x) - margin) * scale).max(0.) as u32;
    let y = ((f32::from(rect.origin.y) - margin) * scale).max(0.) as u32;
    let width = ((f32::from(rect.size.width) + margin * 2.) * scale) as u32;
    let height = ((f32::from(rect.size.height) + margin * 2.) * scale) as u32;
    let width = width.min(shot.width().saturating_sub(x));
    let height = height.min(shot.height().saturating_sub(y));
    shot.crop_imm(x, y, width, height).save(to)?;
    Ok(())
}

fn rect_json(rect: Bounds<Pixels>) -> Value {
    json!([
        f32::from(rect.origin.x),
        f32::from(rect.origin.y),
        f32::from(rect.size.width),
        f32::from(rect.size.height),
    ])
}

/// The page's `[left, top, width, height]` as bounds relative to the island.
fn page_rect(rect: &Value) -> Option<Bounds<Pixels>> {
    let at = |index: usize| {
        rect.get(index)
            .and_then(Value::as_f64)
            .map(|value| px(value as f32))
    };
    Some(Bounds::new(
        point(at(0)?, at(1)?),
        gpui::size(at(2)?, at(3)?),
    ))
}

/// The word's page position as a point in the window.
fn word_point(bounds: Bounds<Pixels>, at: &Value) -> Option<Point<Pixels>> {
    let x = at.get(0)?.as_f64()?;
    let y = at.get(1)?.as_f64()?;
    Some(bounds.origin + point(px(x as f32), px(y as f32)))
}

/// This file's registration as the e2e module `latex_visual_toolbar` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 117,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/structured/latex_visual.rs",
        "gpui/islands/latex",
        "gpui/patches/gpui-webview",
        "src/editor/latex/visual/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.latex_visual_toolbar(cx, steps, &fixture.root)),
};
