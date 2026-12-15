//! The ⌘-hold underline in a Typst source: what a ⌘-click under the pointer
//! would open (`lattice_editor::typst::clickable_span_at`), marked while ⌘
//! is held; `source_pointer.rs` hears the pointer and the keys. It goes when
//! ⌘ comes up or the pointer leaves the source, and also when the source
//! loses the keyboard or the window its activation, where ⌘ coming up is
//! never heard, and when the text scrolls under a still pointer.

use std::ops::Range;

use gpui::{Context, Hsla, Modifiers, Pixels, Point, Window};
use lattice_editor::decorations::{Mark, MarkStyle, Underline};
use lattice_ui::ActiveLattice as _;

use super::EditorPanel;

/// The decoration layer the ⌘-hold underline writes.
const LINK_LAYER: &str = "definition-link";

#[derive(Default)]
pub(super) struct DefinitionLink {
    /// Where the pointer last stood over the source.
    pub(super) pointer: Option<Point<Pixels>>,
    /// The bytes the underline marks now, so a move that changes nothing
    /// writes no decoration.
    span: Option<Range<usize>>,
    held: Option<Held>,
}

/// What a ⌘-hold reads, kept while ⌘ stays down so a pointer move copies
/// no text and walks no file tree: the source as of a buffer version (read
/// again only after an edit), the project's files, and the last answer.
struct Held {
    version: clock::Global,
    source: lattice_editor::typst::Source,
    paths: Vec<String>,
    /// The offset last asked about and what it gave; any offset in a span
    /// gives that span again.
    last: Option<(usize, Option<Range<usize>>)>,
}

impl EditorPanel {
    /// Underline the path or name under the pointer while ⌘ is held, so the
    /// ⌘-click's target shows before it is taken.
    pub(super) fn underline_definition(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = match (modifiers.secondary(cx), self.link.pointer) {
            (true, Some(position)) if lattice_core::project::is_typst_path(self.relative()) => self
                .lattice
                .update(cx, |lattice, cx| lattice.character_at(position, window, cx))
                .and_then(|offset| self.clickable_span(offset, cx)),
            (true, Some(position)) if self.python.is_some() => {
                // Zed underlines a name ⌘ would jump from; so does this.
                let word = self
                    .lattice
                    .update(cx, |lattice, cx| lattice.character_at(position, window, cx))
                    .and_then(|offset| {
                        let text = self.buffer.read(cx).snapshot();
                        lattice_editor::lsp::hover::word_at(&text, offset)
                    });
                word.filter(|word| {
                    let text = self.buffer.read(cx).snapshot();
                    let name: String = text.text_for_range(word.clone()).collect();
                    !name.chars().next().is_some_and(|ch| ch.is_ascii_digit())
                })
            }
            _ => {
                self.link.held = None;
                None
            }
        };
        self.mark_link(span, cx);
    }

    /// Take the underline away until the pointer moves with ⌘ held again.
    pub(super) fn clear_definition_link(&mut self, cx: &mut Context<Self>) {
        self.link.held = None;
        self.mark_link(None, cx);
    }

    fn clickable_span(&mut self, offset: usize, cx: &mut Context<Self>) -> Option<Range<usize>> {
        let version = self.buffer.read(cx).version();
        if self
            .link
            .held
            .as_ref()
            .is_none_or(|held| held.version != version)
        {
            let paths = match self.link.held.take() {
                Some(held) => held.paths,
                None => {
                    let mut paths = Vec::new();
                    super::definition::project_paths(self.project.read(cx).files(), &mut paths);
                    paths
                }
            };
            let source = lattice_editor::typst::Source::new(self.buffer.read(cx).text());
            self.link.held = Some(Held {
                version,
                source,
                paths,
                last: None,
            });
        }
        let held = self.link.held.as_mut()?;
        if let Some((at, span)) = &held.last
            && (*at == offset || span.as_ref().is_some_and(|span| span.contains(&offset)))
        {
            return span.clone();
        }
        let span = held
            .source
            .clickable_span_at(offset, &self.relative, &held.paths);
        held.last = Some((offset, span.clone()));
        span
    }

    fn mark_link(&mut self, span: Option<Range<usize>>, cx: &mut Context<Self>) {
        if span == self.link.span {
            return;
        }
        self.link.span = span.clone();
        let color: Hsla = cx.palette().accent;
        let marks = span
            .map(|range| {
                vec![Mark {
                    range,
                    style: MarkStyle {
                        underline: Some(Underline {
                            color,
                            wavy: false,
                            thickness: gpui::px(1.),
                        }),
                        ..MarkStyle::default()
                    },
                }]
            })
            .unwrap_or_default();
        self.lattice
            .update(cx, |lattice, cx| lattice.set_marks(LINK_LAYER, marks, cx));
    }
}
