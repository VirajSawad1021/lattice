//! The pointer over an island's page, shared by the checks that hover its
//! content (`markdown_selection`'s grips, `markdown_outline`'s focus icon).
//!
//! A native mouse-moved event goes to GPUI's view (`native::send_mouse`),
//! not to the page's, which hears moves through WebKit's own tracking areas
//! (`markdown_table_widths.rs` works around the same gap for its resize
//! cursor). A page hears a move only when WebKit sends one of its own, at
//! the last point it was pressed after a scroll, so a check that needs the
//! page to see the pointer where it was moved gives the page the move itself.

#![cfg(target_os = "macos")]

/// A synthetic DOM `mousemove` at `(x, y)` (the page's own coordinates),
/// dispatched on the element there. It only dispatches the move: a page that
/// reveals controls through React state set from its listener (the visual
/// editor's `block-controls.tsx`) renders that update at continuous priority
/// in a later Scheduler task, not before this script returns, so the caller
/// pauses before reading what it shows.
pub(super) fn dispatch_hover(x: f64, y: f64) -> String {
    format!(
        "(() => {{ const target = document.elementFromPoint({x}, {y}); \
         target?.dispatchEvent(new MouseEvent('mousemove', {{ bubbles: true, clientX: {x}, clientY: {y} }})); }})()"
    )
}
