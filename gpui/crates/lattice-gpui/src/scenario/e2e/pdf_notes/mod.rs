//! The project's annotations on the compiled PDF (`pdf-annotations.tsx`): a
//! note made in chapters/intro.tex is drawn over the words it quotes where
//! SyncTeX puts its line, with its pin; a click on its highlight opens its
//! comment card, and Escape closes it. Under the pointer the mark keeps its
//! tint and deepens it, readable in the frame's own pixels.
//!
//! This module also holds what were the modules `pdf_annotate`, `pdf_citations`,
//! `pdf_column`, `pdf_compounds` and `pdf_review`, run after its own steps.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{
    AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput,
    Point, point, px,
};
use serde_json::json;

use super::Steps;
use crate::{
    annotations::{model, store},
    scenario::Run,
};
use lattice_ui::{Appearance, LatticeTheme};

mod pdf_annotate;
mod pdf_citations;
mod pdf_column;
mod pdf_compounds;
mod pdf_review;

impl Run {
    async fn pdf_notes(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let path = "chapters/intro.tex";
        let text = std::fs::read_to_string(root.join(path))?;
        // Words earlier steps leave as they are.
        let quote = "paragraph introduces the document";
        let Some(start) = text.find(quote) else {
            steps.check(
                "PDF: a note made in the source is drawn on the PDF",
                false,
                json!({ "quote": false }),
            );
            return Ok(());
        };
        let store = cx.update(store::store);
        let shell_root = cx.update(|cx| self.shell.read(cx).root(cx));
        let Some(project) = shell_root else {
            steps.check(
                "PDF: a note made in the source is drawn on the PDF",
                false,
                json!({ "project": false }),
            );
            return Ok(());
        };
        cx.update(|cx| store.update(cx, |store, cx| store.ensure(&project, cx)));
        self.wait_for(cx, Duration::from_secs(10), |_, cx| {
            store.read(cx).loaded(&project)
        })
        .await;
        let id = cx.update(|cx| {
            let author = store::author(&project, cx);
            let note = model::new_note(
                path,
                &text,
                start,
                start + quote.len(),
                "Tighten this.",
                None,
                &author,
            )?;
            store.update(cx, |store, cx| store.add(&project, note, cx))
        });
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        let id = id.unwrap_or_default();
        let placed = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                view.read(cx)
                    .note_places()
                    .iter()
                    .any(|(placed, _)| *placed == id)
            })
            .await;
        let place = cx.update(|cx| {
            view.read(cx)
                .note_places()
                .into_iter()
                .find(|(placed, _)| *placed == id)
                .map(|(_, place)| place)
        });
        self.snapshot(cx, "pdf-note-mark").await;
        self.pdf_note_wash(cx, steps, &view, &id).await;
        let mut opened = false;
        let mut closed = false;
        if let Some(at) = cx.update(|cx| view.read(cx).note_center(&id)) {
            let send = |cx: &mut AsyncApp, input: PlatformInput| {
                self.with_window(cx, move |_, window, cx| {
                    window.dispatch_event(input, cx);
                })
            };
            send(
                cx,
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
            )?;
            send(
                cx,
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
            )?;
            self.pause(cx, Duration::from_millis(400)).await;
            opened = cx.update(|cx| view.read(cx).note_card() == Some(id.as_str()));
            self.snapshot(cx, "pdf-note-card").await;
            self.press(cx, '\u{1b}', false).await.ok();
            self.pause(cx, Duration::from_millis(300)).await;
            closed = cx.update(|cx| view.read(cx).note_card().is_none());
        }
        steps.check(
            "PDF: a note made in the source is drawn over its words on the PDF, its card opens on a click and Escape closes it",
            // One line, over its own words: narrower than the line.
            placed
                && place.as_ref().is_some_and(|place| place.bands.len() == 1 && place.bands[0].width < 0.5)
                && opened
                && closed,
            json!({ "id": id, "placed": placed, "place": format!("{place:?}"), "opened": opened, "closed": closed }),
        );
        self.pdf_notes_stacked(cx, steps, &project, &store, &view, &text, start, &id)
            .await;
        cx.update(|cx| store.update(cx, |store, cx| store.delete(&project, &id, cx)));
        Ok(())
    }

    /// Hover the note's pin and read the wash its band draws over the page's
    /// words: lit, the marker keeps its tint and deepens it away from the
    /// paper. A wash that thinned into the page on hover left the words
    /// showing through the mark, which is the bug this guards.
    async fn pdf_note_wash(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        view: &gpui::Entity<crate::pdf::PdfView>,
        id: &str,
    ) {
        // The light theme's paper, where the band's own background is the
        // light end of its pixels; the system's appearance decides the window's.
        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        self.pause(cx, Duration::from_millis(200)).await;
        let at = cx.update(|cx| view.read(cx).note_pin_center(id));
        let band = cx.update(|cx| band_on_screen(view.read(cx), id));
        let scale = self
            .with_window(cx, |_, window, _| window.scale_factor())
            .unwrap_or(1.);
        let (mut rest, mut hovered, mut lifted) = (None, None, false);
        let (mut drawn, mut image_size) = (None, None);
        if let (Some(at), Some(_)) = (at, band) {
            // The band is read where the view puts it after the frames the
            // capture draws, the frame the image holds: a place read before
            // can be a layout those frames replace.
            let image = self.window_pixels(cx).await.ok();
            image_size = image.as_ref().map(|image| [image.width(), image.height()]);
            drawn = cx.update(|cx| band_on_screen(view.read(cx), id));
            rest = image
                .zip(drawn)
                .and_then(|(image, band)| wash_of(&image, scale, band));
            self.hover_at(cx, at).await.ok();
            self.pause(cx, Duration::from_millis(250)).await;
            lifted = cx.update(|cx| view.read(cx).note_hovered() == Some(id));
            let image = self.window_pixels(cx).await.ok();
            let lit_band = cx.update(|cx| band_on_screen(view.read(cx), id));
            hovered = image
                .zip(lit_band)
                .and_then(|(image, band)| wash_of(&image, scale, band));
            self.snapshot(cx, "pdf-note-hover-wash").await;
            self.park_pointer(cx).ok();
            self.pause(cx, Duration::from_millis(200)).await;
        }
        // Both readings a tint of the note's own ink (amber, red over blue),
        // the lit one a wash clearly deeper and stronger than the resting one.
        // The faded mark this guards read 237 against 230 at rest.
        let tinted = |wash: &Wash| wash.warmth >= 8.;
        let pass = rest.zip(hovered).is_some_and(|(rest, hover)| {
            tinted(&rest)
                && tinted(&hover)
                && hover.level <= rest.level - 10.
                && hover.warmth >= rest.warmth + 8.
        }) && lifted;
        steps.check(
            "PDF: a note under the pointer keeps its tint, darker, and never thins into the page",
            pass,
            json!({
                "hovered": lifted,
                "rest": rest.map(|wash| wash.detail()),
                "lit": hovered.map(|wash| wash.detail()),
                "band": band.map(corners),
                "drawn": drawn.map(corners),
                "image": image_size,
                "viewport": cx.update(|cx| corners(view.read(cx).viewport_bounds())),
            }),
        );
    }

    /// The window as it draws now, decoded from the frame the platform's own
    /// capture gives (`scenario/capture.rs`), for a check that reads pixels.
    async fn window_pixels(&self, cx: &mut AsyncApp) -> Result<image::RgbaImage> {
        let path =
            std::env::temp_dir().join(format!("lattice-e2e-frame-{}.png", std::process::id()));
        self.capture(cx, &path.to_string_lossy()).await?;
        let image = image::open(&path)?.to_rgba8();
        std::fs::remove_file(&path).ok();
        Ok(image)
    }

    /// A second note starting on the same line: its pin stands beside the
    /// first one, outward from the column, and each pin opens its own card;
    /// a click off the pages closes the card, and the pointer leaving the
    /// pages unlights the note it lit.
    #[allow(clippy::too_many_arguments)]
    async fn pdf_notes_stacked(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        project: &Path,
        store: &gpui::Entity<store::AnnotationStore>,
        view: &gpui::Entity<crate::pdf::PdfView>,
        text: &str,
        start: usize,
        first: &str,
    ) {
        let send = |cx: &mut AsyncApp, input: PlatformInput| {
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_event(input, cx);
            })
        };
        let click = |cx: &mut AsyncApp, at: Point<Pixels>| {
            send(
                cx,
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
            )
            .ok();
            send(
                cx,
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
            )
            .ok();
        };
        // "introduces", inside the first note's quote: the same line.
        let inner = "introduces";
        let from = start + text[start..].find(inner).unwrap_or(0);
        let second = cx
            .update(|cx| {
                let author = store::author(project, cx);
                let note = model::new_note(
                    "chapters/intro.tex",
                    text,
                    from,
                    from + inner.len(),
                    "Second.",
                    None,
                    &author,
                )?;
                store.update(cx, |store, cx| store.add(project, note, cx))
            })
            .unwrap_or_default();
        let placed = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                view.read(cx)
                    .note_places()
                    .iter()
                    .any(|(placed, _)| *placed == second)
            })
            .await;
        let pins = cx.update(|cx| {
            let view = view.read(cx);
            (view.note_pin_center(first), view.note_pin_center(&second))
        });
        let (mut beside, mut opens_second, mut opens_first) = (false, false, false);
        let (mut off_closes, mut lit, mut unlit) = (false, false, false);
        if let (Some(a), Some(b)) = pins {
            // Side by side on one row, apart by at least a pin (18px), the
            // later one farther from the text (left of the first, on this
            // single-column page).
            beside = (f32::from(a.y) - f32::from(b.y)).abs() < 1.
                && f32::from(a.x) - f32::from(b.x) >= 18.;
            click(cx, b);
            self.pause(cx, Duration::from_millis(300)).await;
            opens_second = cx.update(|cx| view.read(cx).note_card() == Some(second.as_str()));
            self.snapshot(cx, "pdf-note-stacked-pins").await;
            click(cx, a);
            self.pause(cx, Duration::from_millis(300)).await;
            opens_first = cx.update(|cx| view.read(cx).note_card() == Some(first));
            // Off the pages: left of the PDF's viewport, in the editor.
            let viewport = cx.update(|cx| view.read(cx).viewport_bounds());
            let off = point(viewport.origin.x - px(250.), viewport.center().y);
            click(cx, off);
            self.pause(cx, Duration::from_millis(300)).await;
            off_closes = cx.update(|cx| view.read(cx).note_card().is_none());
            self.hover_at(cx, a).await.ok();
            self.pause(cx, Duration::from_millis(200)).await;
            lit = cx.update(|cx| view.read(cx).note_hovered() == Some(first));
            self.snapshot(cx, "pdf-note-hover-lit").await;
            self.hover_at(cx, off).await.ok();
            self.pause(cx, Duration::from_millis(200)).await;
            unlit = cx.update(|cx| view.read(cx).note_hovered().is_none());
            self.snapshot(cx, "pdf-note-hover-left").await;
        }
        steps.check(
            "PDF: two notes on one line stand their pins side by side, each pin opens its own card, a click off the pages closes it, and leaving the pages unlights the note",
            placed && beside && opens_second && opens_first && off_closes && lit && unlit,
            json!({
                "placed": placed, "pins": format!("{pins:?}"), "beside": beside,
                "opens_second": opens_second, "opens_first": opens_first,
                "off_closes": off_closes, "lit": lit, "unlit": unlit,
            }),
        );
        cx.update(|cx| store.update(cx, |store, cx| store.delete(project, &second, cx)));
    }
}

/// What a note's band draws behind its words, as a frame reads it: the level
/// its own background (the pixels between the words) sits at, 0 black to 255
/// paper, and that colour's warmth, red over blue, which is the note's tint.
#[derive(Clone, Copy, Debug)]
struct Wash {
    level: f32,
    warmth: f32,
}

impl Wash {
    fn detail(self) -> serde_json::Value {
        json!({ "level": self.level, "warmth": self.warmth })
    }
}

/// `id`'s first band, clipped to the pages on screen: a band scrolled out of
/// them would be measured over whatever stands there instead.
fn band_on_screen(view: &crate::pdf::PdfView, id: &str) -> Option<Bounds<Pixels>> {
    let band = view.note_passage_on_window(id)?;
    let shown = band.intersect(&view.viewport_bounds());
    let half = |whole: f32, part: f32| part >= whole * 0.5;
    (half(f32::from(band.size.width), f32::from(shown.size.width))
        && half(f32::from(band.size.height), f32::from(shown.size.height)))
    .then_some(shown)
}

/// Window bounds as `[left, top, right, bottom]`, for a step's detail.
fn corners(bounds: Bounds<Pixels>) -> [f32; 4] {
    [
        f32::from(bounds.left()),
        f32::from(bounds.top()),
        f32::from(bounds.right()),
        f32::from(bounds.bottom()),
    ]
}

/// `band`'s wash in `image` (device pixels at `scale`): the light quarter of
/// its pixels, the band's own paper between the words it covers. `None` when
/// the band is off screen or too small to read.
fn wash_of(image: &image::RgbaImage, scale: f32, band: Bounds<Pixels>) -> Option<Wash> {
    let device = |value: Pixels| (f32::from(value) * scale).round().max(0.) as u32;
    let (left, top) = (device(band.left()) + 1, device(band.top()) + 1);
    let right = device(band.right()).min(image.width());
    let bottom = device(band.bottom()).min(image.height());
    let mut pixels: Vec<(u8, i16)> = (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter_map(|(x, y)| {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            (a > 0).then(|| {
                (
                    ((u16::from(r) + u16::from(g) + u16::from(b)) / 3) as u8,
                    i16::from(r) - i16::from(b),
                )
            })
        })
        .collect();
    if pixels.len() < 16 {
        return None;
    }
    pixels.sort_unstable();
    let light = &pixels[pixels.len() * 3 / 4..];
    let mean = |of: fn(&(u8, i16)) -> f32| light.iter().map(of).sum::<f32>() / light.len() as f32;
    Some(Wash {
        level: mean(|(level, _)| f32::from(*level)),
        warmth: mean(|(_, warmth)| f32::from(*warmth)),
    })
}

/// This file's registration as the e2e module `pdf_notes`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 50,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/pdf/annotation_place.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/notes.rs",
        "gpui/crates/lattice-gpui/src/shell/pdf_notes.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/annotate.rs",
        "gpui/crates/lattice-gpui/src/pdf/source_anchor.rs",
        "gpui/crates/lattice-gpui/src/annotations/form.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/citation.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/window_wide.rs",
        "gpui/crates/lattice-gpui/src/pdf/named_links.rs",
        "gpui/crates/lattice-gpui/src/shell/pdf_citations.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/column.rs",
        "gpui/crates/lattice-gpui/src/pdf/comment_margin.rs",
        "gpui/crates/lattice-gpui/src/annotations/card.rs",
        "gpui/crates/lattice-gpui/src/shell/pdf_sync.rs",
        "gpui/crates/lattice-editor/src/latex/compounds.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/compound.rs",
        "gpui/crates/lattice-gpui/src/pdf/review_place.rs",
        "gpui/crates/lattice-gpui/src/pdf/review_sheet.rs",
        "gpui/crates/lattice-gpui/src/pdf/view/review.rs",
        "gpui/crates/lattice-gpui/src/shell/review_pdf_flow.rs",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move {
            run.pdf_notes(cx, steps, &fixture.root).await?;
            run.pdf_annotate(cx, steps).await?;
            run.pdf_citations(cx, steps, &fixture.root).await?;
            run.pdf_column(cx, steps, &fixture.root).await?;
            run.pdf_compounds(cx, steps, &fixture.root).await?;
            run.pdf_review(cx, steps, &fixture.root).await?;
            Ok(())
        })
    },
};
