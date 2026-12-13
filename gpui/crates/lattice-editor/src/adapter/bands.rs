//! Bands under the text ([`Band`]): a tint the type's own height with room
//! above and below it, and a rule under the descenders, as
//! `comment-marks.css` marks an annotation. Zed's background highlight
//! washes the whole line box and its underline runs through the
//! descenders, so the adapter paints bands itself, under the editor and in
//! the frame Zed lays it out, as it paints the current line.

use std::ops::Range;

use editor::display_map::ToDisplayPoint as _;
use gpui::{Bounds, Context, Hsla, Pixels, Window, px};
use language::{ToOffset as _, ToPoint as _};

use super::LatticeEditor;
use crate::{
    decorations::{self, Band},
    geometry::{self, Frame},
};

/// `comment-marks.css`'s corners.
const RADIUS: Pixels = px(1.);

/// A band anchored to its text, so it moves with edits made after it was
/// set.
pub(super) struct AnchoredBand {
    range: Range<language::Anchor>,
    tint: Hsla,
    rule: Hsla,
    thickness: Pixels,
}

impl LatticeEditor {
    /// Replace `layer`'s bands.
    pub fn set_bands(&mut self, layer: &'static str, bands: Vec<Band>, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).snapshot();
        let anchored: Vec<AnchoredBand> = bands
            .into_iter()
            .filter(|band| band.range.start < band.range.end)
            .map(|band| AnchoredBand {
                range: text.anchor_before(band.range.start.min(text.len()))
                    ..text.anchor_after(band.range.end.min(text.len())),
                tint: band.tint,
                rule: band.rule,
                thickness: band.thickness,
            })
            .collect();
        let changed = if anchored.is_empty() {
            self.bands.remove(layer).is_some()
        } else {
            self.bands.insert(layer, anchored);
            true
        };
        if changed {
            cx.notify();
        }
    }

    pub(super) fn paint_bands(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bands.is_empty() {
            return;
        }
        let Some(editor_bounds) = self.editor_bounds(bounds) else {
            return;
        };
        let Some(frame) = Frame::read(&self.editor, editor_bounds, window, cx) else {
            return;
        };
        let text = self.buffer.read(cx).snapshot();
        let details = self
            .editor
            .update(cx, |editor, cx| editor.text_layout_details(window, cx));
        let text_height = super::caret_card::text_height(window, cx);
        let display = &frame.display().display_snapshot;
        let mut quads = Vec::new();
        for band in self.bands.values().flatten() {
            let (start, end) = (
                band.range.start.to_point(&text),
                band.range.end.to_point(&text),
            );
            if end <= start {
                continue;
            }
            // A display point's x is measured from its row's start: the
            // caret before the band's first character places that start on
            // screen.
            let Some(caret) = geometry::caret_rect(
                &self.editor,
                &text,
                band.range.start.to_offset(&text),
                editor_bounds,
                window,
                cx,
            ) else {
                continue;
            };
            let origin = caret.left()
                - display.x_for_display_point(start.to_display_point(display), &details);
            for (from, to) in frame.range_rows(start, end) {
                let top = frame.display_row_top(from.row().0);
                if !frame.shows_row(top) {
                    continue;
                }
                let (ground, rule) = decorations::band_rects(
                    origin + display.x_for_display_point(from, &details),
                    origin + display.x_for_display_point(to, &details),
                    top,
                    frame.line_height,
                    text_height,
                    band.thickness,
                );
                quads.push((ground, band.tint, rule, band.rule));
            }
        }
        window.with_content_mask(
            Some(gpui::ContentMask {
                bounds: editor_bounds,
            }),
            |window| {
                for (ground, tint, rule, ink) in quads {
                    window.paint_quad(gpui::fill(ground, tint).corner_radii(RADIUS));
                    window.paint_quad(gpui::fill(rule, ink));
                }
            },
        );
    }
}
