//! Where the thumb stands: its place and length along the track for a
//! scroll, the scroll a dragged thumb puts back, and its bounds across the
//! track.

use gpui::{Bounds, Pixels, Point, point, px, size};

use super::{ScrollAxis, THUMB_MARGIN, THUMB_NUDGE, TRACK};

/// Where the thumb stands in a track, along its axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbGeometry {
    /// From the track's start.
    pub start: Pixels,
    pub length: Pixels,
    /// How far the thumb can travel.
    pub travel: Pixels,
}

/// The thumb in a track `track` long, for a viewport `viewport` long over
/// content `content` long, scrolled `scrolled` (a positive distance).
pub fn thumb_geometry(
    min_thumb: Pixels,
    track: Pixels,
    viewport: Pixels,
    content: Pixels,
    scrolled: Pixels,
) -> Option<ThumbGeometry> {
    if content <= viewport + px(1.) || viewport <= px(0.) {
        return None;
    }
    let room = (track - THUMB_MARGIN * 2.).max(px(0.));
    let length = (room * (viewport / content)).max(min_thumb).min(room);
    let travel = (room - length).max(px(0.));
    let max_scroll = content - viewport;
    let progress = (scrolled / max_scroll).clamp(0., 1.);
    Some(ThumbGeometry {
        start: THUMB_MARGIN + travel * progress,
        length,
        travel,
    })
}

/// The scroll distance that puts the thumb's start at `thumb_start` (from
/// the track's start).
pub fn scroll_for_thumb(
    geometry: ThumbGeometry,
    thumb_start: Pixels,
    viewport: Pixels,
    content: Pixels,
) -> Pixels {
    if geometry.travel <= px(0.) {
        return px(0.);
    }
    let progress = ((thumb_start - THUMB_MARGIN) / geometry.travel).clamp(0., 1.);
    (content - viewport) * progress
}

/// The thumb's bounds in `track`, `width` wide across it: centred in the
/// track, then nudged toward the content by [`THUMB_NUDGE`].
pub(super) fn thumb_bounds(
    axis: ScrollAxis,
    track: Bounds<Pixels>,
    geometry: ThumbGeometry,
    width: Pixels,
) -> Bounds<Pixels> {
    let across = (TRACK - width) / 2. - THUMB_NUDGE;
    match axis {
        ScrollAxis::Vertical => Bounds::new(
            point(track.left() + across, track.top() + geometry.start),
            size(width, geometry.length),
        ),
        ScrollAxis::Horizontal => Bounds::new(
            point(track.left() + geometry.start, track.top() + across),
            size(geometry.length, width),
        ),
    }
}

pub(super) fn along(axis: ScrollAxis, position: Point<Pixels>, track: Bounds<Pixels>) -> Pixels {
    match axis {
        ScrollAxis::Vertical => position.y - track.top(),
        ScrollAxis::Horizontal => position.x - track.left(),
    }
}

pub(super) fn with_scroll(
    axis: ScrollAxis,
    offset: Point<Pixels>,
    scrolled: Pixels,
) -> Point<Pixels> {
    match axis {
        ScrollAxis::Vertical => point(offset.x, -scrolled),
        ScrollAxis::Horizontal => point(-scrolled, offset.y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scrollbar::{MIN_THUMB, ScrollbarFeel, THUMB, THUMB_HOVER};

    #[test]
    fn content_that_fits_draws_no_bar() {
        assert_eq!(
            thumb_geometry(MIN_THUMB, px(300.), px(300.), px(300.), px(0.)),
            None
        );
        assert_eq!(
            thumb_geometry(MIN_THUMB, px(300.), px(300.), px(300.5), px(0.)),
            None
        );
    }

    #[test]
    fn the_thumb_is_the_viewports_share_of_the_track_inside_its_margins() {
        // A 308px track: 300px between the 4px margins; a third of the
        // content in view.
        let g = thumb_geometry(MIN_THUMB, px(308.), px(300.), px(900.), px(0.)).unwrap();
        assert_eq!(g.start, THUMB_MARGIN);
        assert_eq!(g.length, px(100.));
        assert_eq!(g.travel, px(200.));
        let end = thumb_geometry(MIN_THUMB, px(308.), px(300.), px(900.), px(600.)).unwrap();
        assert_eq!(end.start, px(204.));
    }

    #[test]
    fn a_long_document_keeps_a_16px_thumb() {
        let g = thumb_geometry(MIN_THUMB, px(308.), px(300.), px(300_000.), px(0.)).unwrap();
        assert_eq!(g.length, MIN_THUMB);
    }

    #[test]
    fn dragging_the_thumb_maps_back_to_the_scroll() {
        let g = thumb_geometry(MIN_THUMB, px(308.), px(300.), px(900.), px(0.)).unwrap();
        assert_eq!(scroll_for_thumb(g, px(104.), px(300.), px(900.)), px(300.));
        assert_eq!(scroll_for_thumb(g, px(-50.), px(300.), px(900.)), px(0.));
        assert_eq!(scroll_for_thumb(g, px(999.), px(300.), px(900.)), px(600.));
    }

    #[test]
    fn the_thumb_stands_two_pixels_off_the_edge_and_widens_inward() {
        let track = Bounds::new(point(px(90.), px(0.)), size(TRACK, px(308.)));
        let g = thumb_geometry(MIN_THUMB, px(308.), px(300.), px(900.), px(0.)).unwrap();
        let rest = thumb_bounds(ScrollAxis::Vertical, track, g, THUMB);
        assert_eq!(rest.left(), px(91.));
        assert_eq!(track.right() - rest.right(), px(5.));
        let wide = thumb_bounds(ScrollAxis::Vertical, track, g, THUMB_HOVER);
        assert_eq!(wide.left(), px(90.));
        assert_eq!(track.right() - wide.right(), px(4.));
    }

    #[test]
    fn the_editors_and_documents_thumb_is_never_under_24px() {
        let g = thumb_geometry(
            ScrollbarFeel::EDITOR.min_thumb,
            px(308.),
            px(300.),
            px(300_000.),
            px(0.),
        )
        .unwrap();
        assert_eq!(g.length, px(24.));
        assert_eq!(ScrollbarFeel::LIST.min_thumb, px(18.));
    }
}
