//! Annotating a PDF selection (`pdf-annotations.tsx`'s Annotate offer and
//! `pdf-annotation-composer.tsx`): a drag over words of chapters/intro.tex
//! on the live PDF offers Annotate under the selection's end; choosing it
//! opens the note, which SyncTeX places in chapters/intro.tex; ⌘↵ saves it
//! as an annotation on those words, kept where on the page it was made and
//! drawn there. A second note with words in it, closed with Escape, leaves.

use std::time::Duration;

use anyhow::Result;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point,
};
use serde_json::json;

use super::Steps;
use crate::{annotations::store, scenario::Run};

/// Words of the fixture's introduction that earlier modules leave as they are.
const WORDS: &str = "paragraph introduces";

/// The note saves on the shortcut modifier with Return (`secondary` in
/// `annotate.rs`): `cmd-` parses as the Super / Windows key off macOS.
#[cfg(target_os = "macos")]
const SAVE: &str = "cmd-enter";
#[cfg(not(target_os = "macos"))]
const SAVE: &str = "ctrl-enter";

impl Run {
    pub(super) async fn pdf_annotate(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        const STEP: &str = "PDF: a selection offers Annotate, its note is placed in the source by SyncTeX, and ⌘↵ saves it on those words, drawn where it was made";
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        let Some(project) = cx.update(|cx| self.shell.read(cx).root(cx)) else {
            steps.check(STEP, false, json!({ "project": false }));
            return Ok(());
        };
        let store = cx.update(store::store);
        cx.update(|cx| store.update(cx, |store, cx| store.ensure(&project, cx)));
        let found = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                view.read(cx).text_span_points(0, WORDS).is_some()
            })
            .await;
        let Some((from, to)) = cx.update(|cx| view.read(cx).text_span_points(0, WORDS)) else {
            steps.check(STEP, false, json!({ "words": found }));
            return Ok(());
        };
        let before: Vec<String> = cx.update(|cx| {
            store
                .read(cx)
                .annotations(&project)
                .iter()
                .map(|note| note.id.clone())
                .collect()
        });
        self.select_pdf_words(cx, from, to)?;
        let offered = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                view.read(cx).offer_shown()
            })
            .await;
        // Annotate takes a press only once a frame has drawn it: before that
        // the press lands on the pages under it, which take the offer away.
        let drew = self.next_frame(cx).await;
        self.snapshot(cx, "pdf-annotate-offer").await;
        #[cfg(all(target_os = "macos", feature = "offscreen-shots"))]
        self.pdf_annotate_offer_surface(cx, steps, &view).await?;
        let at = cx.update(|cx| view.read(cx).annotate_offer_center());
        if let Some(at) = at {
            self.click_at(cx, at)?;
        }
        let mapped = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                view.read(cx)
                    .annotate_composer_state()
                    .is_some_and(|(mapped, error)| mapped.is_some() || error.is_some())
            })
            .await;
        let state = cx.update(|cx| view.read(cx).annotate_composer_state());
        self.with_window(cx, {
            let view = view.clone();
            move |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.annotate_composer_write("Say what it introduces.", window, cx);
                    cx.notify();
                })
            }
        })?;
        self.snapshot(cx, "pdf-annotate-composer").await;
        self.dispatch_keys(cx, SAVE)?;
        let saved = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                store
                    .read(cx)
                    .annotations(&project)
                    .iter()
                    .any(|note| !before.contains(&note.id))
            })
            .await;
        let note = cx.update(|cx| {
            store
                .read(cx)
                .annotations(&project)
                .into_iter()
                .find(|note| !before.contains(&note.id))
                .cloned()
        });
        let id = note
            .as_ref()
            .map(|note| note.id.clone())
            .unwrap_or_default();
        let drawn = self
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                view.read(cx)
                    .note_places()
                    .iter()
                    .any(|(placed, place)| *placed == id && place.page == 0)
            })
            .await;
        self.snapshot(cx, "pdf-annotate-saved").await;
        let closed = cx.update(|cx| view.read(cx).annotate_composer_state().is_none());
        let on_words = note.as_ref().is_some_and(|note| {
            note.path == "chapters/intro.tex"
                && note.quote.contains(WORDS)
                && note.body == "Say what it introduces."
                && note.pdf.as_ref().is_some_and(|pdf| {
                    pdf.page == 1 && !pdf.rects.is_empty() && pdf.text.contains(WORDS)
                })
        });
        steps.check(
            STEP,
            offered && mapped && saved && closed && drawn && on_words
                && state.as_ref().is_some_and(|(mapped, _)| {
                    mapped.as_ref().is_some_and(|(path, _)| path == "chapters/intro.tex")
                }),
            json!({
                "offered": offered, "drew": drew, "mapped": mapped, "state": format!("{state:?}"),
                "saved": saved, "closed": closed, "drawn": drawn,
                "note": note.as_ref().map(|note| json!({
                    "path": note.path, "quote": note.quote, "body": note.body,
                    "pdf": note.pdf.as_ref().map(|pdf| json!({ "page": pdf.page, "rects": pdf.rects.len(), "text": pdf.text })),
                })),
            }),
        );
        if !id.is_empty() {
            cx.update(|cx| store.update(cx, |store, cx| store.delete(&project, &id, cx)));
        }
        self.pdf_annotate_discarded(cx, steps, &view, from, to)
            .await
    }

    /// A note with words in it, closed with Escape, leaves the PDF.
    async fn pdf_annotate_discarded(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        view: &gpui::Entity<crate::pdf::PdfView>,
        from: Point<Pixels>,
        to: Point<Pixels>,
    ) -> Result<()> {
        self.select_pdf_words(cx, from, to)?;
        let offered = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                view.read(cx).offer_shown()
            })
            .await;
        let drew = self.next_frame(cx).await;
        if let Some(at) = cx.update(|cx| view.read(cx).annotate_offer_center()) {
            self.click_at(cx, at)?;
        }
        let opened = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                view.read(cx).annotate_composer_state().is_some()
            })
            .await;
        self.with_window(cx, {
            let view = view.clone();
            move |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.annotate_composer_write("Draft.", window, cx)
                })
            }
        })?;
        self.dispatch_keys(cx, "escape")?;
        self.flushed(cx).await;
        let closed = cx.update(|cx| view.read(cx).annotate_composer_state().is_none());
        // A press on the pages takes a fresh offer away.
        self.select_pdf_words(cx, from, to)?;
        let again = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                view.read(cx).offer_shown()
            })
            .await;
        self.click_at(cx, from)?;
        self.flushed(cx).await;
        let withdrawn = cx.update(|cx| !view.read(cx).offer_shown());
        steps.check(
            "PDF: a note closed with Escape leaves, and a press on the pages takes Annotate away",
            offered && opened && closed && again && withdrawn,
            json!({ "offered": offered, "drew": drew, "opened": opened, "closed": closed, "again": again, "withdrawn": withdrawn }),
        );
        Ok(())
    }

    /// Annotate stays an opaque surface over the page's words, at rest and
    /// under the pointer, light and dark: its right padding, drawn
    /// offscreen, is its own fill throughout. A see-through fill lets the
    /// line beneath show, or tints the paper rather than the surface.
    #[cfg(all(target_os = "macos", feature = "offscreen-shots"))]
    async fn pdf_annotate_offer_surface(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        view: &gpui::Entity<crate::pdf::PdfView>,
    ) -> Result<()> {
        use lattice_ui::{Appearance, LatticeTheme};

        const STEP: &str = "PDF: Annotate is an opaque surface over the page, at rest and under the pointer, light and dark";
        let Some(center) = cx.update(|cx| view.read(cx).annotate_offer_center()) else {
            steps.check(STEP, false, json!({ "offer": false }));
            return Ok(());
        };
        // The right padding, clear of the label and inside the round end:
        // 3 to 6 px in from the offer's right edge, 5 px either side of its
        // middle (`annotate_offer_center` is 12 px in from that edge).
        let right = center.x + gpui::px(12.);
        let away = gpui::point(center.x, center.y + gpui::px(120.));
        let mut looks = Vec::new();
        let mut opaque = true;
        let was = cx.update(|cx| LatticeTheme::appearance(cx));
        for (appearance, look) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            for (hovered, pointer) in [(false, away), (true, center)] {
                self.hover_at(cx, pointer).await?;
                self.flushed(cx).await;
                let (rest, hover) = cx.update(|cx| view.read(cx).annotate_offer_fills(cx));
                let want = gpui::Rgba::from(if hovered { hover } else { rest });
                let want = [want.r, want.g, want.b].map(|c| (c * 255.).round() as i32);
                let drawn = self.with_window(cx, |_, window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    (window.render_to_image(), window.scale_factor())
                });
                let (image, scale) = match drawn {
                    Ok((Ok(image), scale)) => (image, scale),
                    Ok((Err(error), _)) | Err(error) => {
                        opaque = false;
                        looks.push(json!({ "look": look, "hovered": hovered, "error": format!("{error:#}") }));
                        continue;
                    }
                };
                let mut worst = 0;
                let mut seen = Vec::new();
                for dy in -5..=5 {
                    for dx in 3..=6 {
                        let x = ((f32::from(right) - dx as f32) * scale).round() as u32;
                        let y = ((f32::from(center.y) + dy as f32) * scale).round() as u32;
                        let Some(pixel) = image.get_pixel_checked(x, y) else {
                            worst = 255;
                            continue;
                        };
                        let got = [pixel[0], pixel[1], pixel[2]].map(i32::from);
                        let off = (0..3).map(|c| (got[c] - want[c]).abs()).max().unwrap_or(0);
                        if off > worst {
                            worst = off;
                            seen = got.to_vec();
                        }
                    }
                }
                if hovered {
                    self.snapshot(cx, &format!("pdf-annotate-offer-hover-{look}"))
                        .await;
                }
                opaque &= worst <= 4;
                looks.push(json!({
                    "look": look, "hovered": hovered, "fill": want,
                    "fill_alpha": if hovered { hover.a } else { rest.a },
                    "worst": worst, "worst_pixel": seen,
                }));
            }
        }
        cx.update(|cx| LatticeTheme::set_appearance(was, cx));
        // The click that follows lands only on an offer a frame has drawn.
        self.next_frame(cx).await;
        let still = cx.update(|cx| view.read(cx).offer_shown());
        steps.check(
            STEP,
            opaque && still,
            json!({ "looks": looks, "offered": still }),
        );
        Ok(())
    }

    /// A drag on the PDF from `from` to `to`, as the pointer selects text.
    pub(in crate::scenario) fn select_pdf_words(
        &self,
        cx: &mut AsyncApp,
        from: Point<Pixels>,
        to: Point<Pixels>,
    ) -> Result<()> {
        let mut events = vec![PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: from,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        })];
        for step in 1..=8 {
            let t = step as f32 / 8.;
            events.push(PlatformInput::MouseMove(MouseMoveEvent {
                position: gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }));
        }
        events.push(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: to,
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
        for event in events {
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_event(event, cx);
            })?;
        }
        Ok(())
    }
}
