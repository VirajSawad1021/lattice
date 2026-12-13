//! Two pages side by side: the pages paired as an open book's spreads (page 1
//! alone, then 2-3, 4-5, …), one spread at a time and every spread in one
//! continuous column, both pages of a spread drawn at the same scale, the
//! page field and go-to-page landing on the right spread, and single page
//! restoring the column's own layout.

use anyhow::Result;
use gpui::{AsyncApp, Modifiers, PlatformInput, ScrollDelta, ScrollEvent, TouchPhase, point, px};
use serde_json::json;

use crate::{pdf::PageMode, scenario::e2e::Steps};

use super::super::Run;

impl Run {
    pub(super) async fn two_page_spread(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        // A wide panel, as a screen reading a spread has it.
        let width = cx.update(|cx| self.shell.read(cx).view_width("pdf", cx));
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| shell.set_view_width("pdf", 760., cx));
        })?;
        self.flushed(cx).await;
        self.with_view(cx, |view, _, cx| {
            view.set_page_mode(PageMode::SpreadContinuous, cx)
        })?;
        // The pairing: page 1 alone, then pages 2 and 3 together.
        let paired = self
            .wait_view(cx, 20, |view, _| {
                view.page_mode() == PageMode::SpreadContinuous
                    && view.spread_of_page(0) == Some((0, 1))
                    && view.spread_of_page(1) == Some((1, 3))
                    && view.spread_of_page(2) == Some((1, 3))
                    && view.spread_of_page(3) == Some((3, 5))
            })
            .await;
        let spreads = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            json!({
                "1": view.spread_of_page(0),
                "2": view.spread_of_page(1),
                "3": view.spread_of_page(2),
                "4": view.spread_of_page(3),
            })
        });
        steps.check(
            "PDF: two pages puts page 1 alone and pairs pages 2-3 as the first spread",
            paired,
            json!({ "spreads": spreads }),
        );

        // Both pages of the spread are on one row and drawn at one scale.
        self.with_view(cx, |view, _, cx| view.go_to_page(1, cx))?;
        let same_scale = self
            .wait_view(cx, 20, |view, _| {
                let boxes = (view.page_box(1), view.page_box(2));
                let densities = (view.image_density(1), view.image_density(2));
                matches!(boxes, (Some(a), Some(b)) if (a.1 - b.1).abs() < 0.01 && b.0 > a.0)
                    && matches!(densities, (Some(a), Some(b)) if (a - b).abs() < 0.001)
            })
            .await;
        let drawn = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            json!({
                "page_2": view.page_box(1),
                "page_3": view.page_box(2),
                "page_2_density": view.image_density(1),
                "page_3_density": view.image_density(2),
            })
        });
        steps.check(
            "PDF: the two pages of a spread sit on one row and are drawn at the same scale",
            same_scale,
            drawn,
        );

        // Go-to-page 7 lands on its spread — pages 6 and 7, page 1 alone and
        // the pairs after it putting the odd page on the right — with page 7
        // as the page the field reads.
        self.with_view(cx, |view, _, cx| view.go_to_page(6, cx))?;
        let landed = self
            .wait_view(cx, 10, |view, _| {
                let visible = view.visible_pages();
                view.current_page() == 6
                    && visible.start <= 6
                    && visible.end >= 7
                    && view.spread_of_page(6) == Some((5, 7))
            })
            .await;
        let place = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            json!({
                "page": view.current_page(),
                "spread": view.spread_of_page(6),
                "visible": [view.visible_pages().start, view.visible_pages().end],
            })
        });
        steps.check(
            "PDF: go-to-page lands on the spread page 7 is on, and the page field keeps page 7",
            landed,
            place,
        );

        // The book: one spread at a time, centred, and a page turn moves a
        // whole spread; the wheel turns it too.
        self.with_view(cx, |view, _, cx| {
            view.set_page_mode(PageMode::Spread, cx);
            view.go_to_page(1, cx);
        })?;
        let _front = self.front(cx, "the book").await?;
        let book = self
            .wait_view(cx, 20, |view, _| {
                let boxes = (view.page_box(1), view.page_box(2));
                view.page_mode() == PageMode::Spread
                    && view.spread_of_page(1) == Some((1, 3))
                    && matches!(boxes, (Some(a), Some(b)) if (a.1 - b.1).abs() < 0.01 && (a.3 - b.3).abs() < 0.01)
                    && view.visible_pages() == (1..3)
            })
            .await;
        self.with_view(cx, |view, _, cx| view.step_page(1, cx))?;
        let turned = self
            .wait_view(cx, 10, |view, _| {
                view.current_page() == 3 && view.visible_pages() == (3..5)
            })
            .await;
        // A wheel turn over the pages turns the book a spread as well.
        let center = cx.update(|cx| self.live_view_of(cx).read(cx).pages_center());
        self.with_window(cx, move |_, window, cx| {
            window.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position: center,
                    delta: ScrollDelta::Pixels(point(px(0.), px(240.))),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                    source: gpui::ScrollSource::Pointer,
                }),
                cx,
            );
        })?;
        let wheeled = self
            .wait_view(cx, 10, |view, _| {
                view.current_page() == 5 && view.visible_pages() == (5..7)
            })
            .await;
        let book_state = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            json!({
                "page": view.current_page(),
                "spread": view.spread_of_page(view.current_page()),
                "visible": [view.visible_pages().start, view.visible_pages().end],
                "page_2": view.page_box(1),
                "page_3": view.page_box(2),
            })
        });
        steps.check(
            "PDF: the book shows one spread, a page turn moves a whole spread, and the wheel turns it too",
            book && turned && wheeled,
            json!({ "book": book, "turned": turned, "wheeled": wheeled, "state": book_state }),
        );

        // A jump from the source lands on its spread in the book too: the
        // outline's Target heading is on page 9, two spreads on from here.
        let target = cx.update(|cx| {
            self.shell
                .read(cx)
                .outline()
                .iter()
                .find(|heading| heading.title == "Target")
                .cloned()
        });
        let mut jumped = false;
        if let Some(heading) = &target {
            let (path, line) = (heading.path.clone(), heading.line);
            self.with_view(cx, move |_, _, cx| {
                cx.emit(crate::pdf::PdfViewEvent::Outline { path, line })
            })?;
            jumped = self
                .wait_view(cx, 30, |view, _| {
                    view.current_page() == 8 && view.visible_pages() == (7..9)
                })
                .await;
        }
        steps.check(
            "PDF: a jump from the source lands on its spread in the book",
            jumped,
            json!({
                "target": target.as_ref().map(|heading| heading.line),
                "page": cx.update(|cx| self.live_view_of(cx).read(cx).current_page()),
                "visible": cx.update(|cx| {
                    let view = self.live_view_of(cx);
                    let visible = view.read(cx).visible_pages();
                    json!([visible.start, visible.end])
                }),
            }),
        );

        // Single page again: the column's own layout, and the choice kept.
        self.with_view(cx, |view, _, cx| view.set_page_mode(PageMode::Single, cx))?;
        let restored = self
            .wait_view(cx, 20, |view, _| {
                let boxes = (view.page_box(1), view.page_box(2));
                view.page_mode() == PageMode::Single
                    && view.spread_of_page(1) == Some((1, 2))
                    && matches!(boxes, (Some(a), Some(b)) if (a.0 - b.0).abs() < 0.01 && b.1 > a.1 + a.3)
            })
            .await;
        let kept = cx.update(|cx| {
            let view = self.live_view_of(cx);
            json!({
                "mode": format!("{:?}", view.read(cx).page_mode()),
                "remembered": format!("{:?}", crate::pdf::preferences::get().page_mode),
            })
        });
        steps.check(
            "PDF: single page restores the one-column layout, and the choice is remembered",
            restored && kept["remembered"] == "Single",
            json!({ "restored": restored, "kept": kept }),
        );

        if let Some(width) = width {
            self.with_window(cx, |shell, _, cx| {
                shell.update(cx, |shell, cx| {
                    shell.set_view_width("pdf", f32::from(width), cx)
                });
            })?;
        }
        Ok(())
    }
}
