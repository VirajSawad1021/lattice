//! The PDF viewer's details: a middle press on the pages
//! scrolls them towards the pointer until a press stops it
//! (`use-pdf-autoscroll.ts`).

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::super::Steps;
use crate::scenario::Run;

impl Run {
    pub(super) async fn pdf_viewer_polish(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        self.middle_autoscroll(cx, steps).await
    }

    /// Zoomed in so the page scrolls, a middle press starts autoscroll, the
    /// pointer below the press scrolls the pages down, and a left press
    /// stops it without selecting or following anything.
    async fn middle_autoscroll(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        use gpui::{
            Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
            point, px,
        };
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        let fit = cx.update(|cx| view.read(cx).fit());
        for _ in 0..6 {
            self.with_window(cx, {
                let view = view.clone();
                move |_, _, cx| view.update(cx, |view, cx| view.step_zoom(1., cx))
            })?;
        }
        self.flushed(cx).await;
        let center = cx.update(|cx| view.read(cx).pages_center());
        let send = |cx: &mut AsyncApp, input: PlatformInput| {
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_event(input, cx);
            })
        };
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Middle,
                position: center,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
        )?;
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Middle,
                position: center,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
        )?;
        let started = cx.update(|cx| view.read(cx).autoscrolling());
        let before = cx.update(|cx| view.read(cx).scroll_top());
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(center.x, center.y + px(120.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
        )?;
        self.real_time(cx, Duration::from_millis(500), "autoscroll runs over time")
            .await;
        let moved = cx.update(|cx| view.read(cx).scroll_top());
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: center,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
        )?;
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: center,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
        )?;
        let stopped = cx.update(|cx| !view.read(cx).autoscrolling());
        let at_stop = cx.update(|cx| view.read(cx).scroll_top());
        self.real_time(
            cx,
            Duration::from_millis(300),
            "stopped autoscroll stays still",
        )
        .await;
        let after = cx.update(|cx| view.read(cx).scroll_top());
        steps.check(
            "PDF: a middle press scrolls the pages towards the pointer, and a press stops it",
            started && moved > before + 20. && stopped && (after - at_stop).abs() < 0.5,
            json!({ "started": started, "before": before, "moved": moved, "stopped": stopped, "at_stop": at_stop, "after": after }),
        );
        // The document's listeners: Escape with the focus off the PDF, and a
        // press off the pages, each stop it too.
        let start = |cx: &mut AsyncApp| -> Result<bool> {
            for input in [
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Middle,
                    position: center,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Middle,
                    position: center,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
            ] {
                send(cx, input)?;
            }
            Ok(cx.update(|cx| view.read(cx).autoscrolling()))
        };
        let escape_started = start(cx)?;
        self.real_time(cx, Duration::from_millis(100), "autoscroll runs briefly")
            .await;
        self.with_window(cx, |_, window, cx| {
            window.blur(cx);
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("a key"), cx);
        })?;
        let escape_stopped = cx.update(|cx| !view.read(cx).autoscrolling());
        let press_started = start(cx)?;
        self.real_time(cx, Duration::from_millis(100), "autoscroll runs briefly")
            .await;
        // Left of the PDF panel, over the editor.
        let pages = cx.update(|cx| view.read(cx).pages_bounds());
        let off_pages =
            (pages.left() > px(240.)).then(|| point(pages.left() - px(200.), pages.center().y));
        if let Some(position) = off_pages {
            send(
                cx,
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
            )?;
            send(
                cx,
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
            )?;
        }
        let press_stopped = cx.update(|cx| !view.read(cx).autoscrolling());
        steps.check(
            "PDF: Escape stops autoscroll without the PDF's focus, and a press off the pages stops it",
            escape_started && escape_stopped && press_started && off_pages.is_some() && press_stopped,
            json!({ "escape_started": escape_started, "escape_stopped": escape_stopped, "press_started": press_started, "off_pages": off_pages.map(|at| format!("{at:?}")), "press_stopped": press_stopped }),
        );
        // The fit it had, for the modules after this one.
        if let Some(mode) = fit {
            self.with_window(cx, move |_, _, cx| {
                view.update(cx, |view, cx| view.apply_fit(mode, cx))
            })?;
            self.flushed(cx).await;
        }
        Ok(())
    }
}
