//! A server's signature help: while the caret is inside a call's
//! parentheses, a card by the call shows the function's signature with the
//! parameter being typed in bold and the accent colour.
//!
//! The call is found by reading back from the caret to its unmatched `(`;
//! the server is asked at the caret after each edit and each move inside the
//! call, and answers for the signatures, which one fits and which parameter
//! is current. The card goes when the caret leaves the call, and on Escape
//! (the adapter's). A server with several overloads shows the best fit;
//! Ctrl-Alt-Up and Ctrl-Alt-Down step through the others.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use gpui::{
    AnyElement, App, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, ParentElement as _, Pixels, SharedString, Size, Styled as _, StyledText,
    WeakEntity, Window, div, px, size,
};
use language::{Anchor, BufferSnapshot, ToOffset as _};
use lattice_ui::ActiveLattice as _;
use lsp::request;

use super::{document::Docs, host::LspHost, position::to_lsp};
use crate::{
    LatticeEditor,
    caret_card::{CaretCardContext, CaretCardProvider},
    latex::cards::card_surface,
};

/// How far back from the caret the call's opening parenthesis is looked for.
const LOOKBACK: usize = 4000;
/// The card's widest and its widest line of signature, in editor-type pixels.
const MAX_WIDTH: f32 = 520.;
const CHAR_WIDTH: f32 = 7.9;
const LINE_HEIGHT: f32 = 19.;
const PAD: f32 = 10.;

/// The call the caret is in: where its callee starts and its `(` is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub callee: usize,
    pub open: usize,
}

/// The innermost call whose argument list holds `caret`. Brackets and braces
/// between are skipped as nested; an unmatched `[` or `{` means the caret is
/// in a list or dict, not the arguments. A `(` with no name before it
/// (grouping) is no call.
pub fn call_at(text: &str, caret: usize) -> Option<Call> {
    call_in(&text[..caret], 0)
}

/// [`call_at`] over `head`, the text before the caret, which starts at byte
/// `base` of the buffer: only its last [`LOOKBACK`] bytes are read.
fn call_in(head: &str, base: usize) -> Option<Call> {
    let from = head.len().saturating_sub(LOOKBACK);
    let from = (from..=head.len()).find(|at| head.is_char_boundary(*at))?;
    let mut depth = 0usize;
    for (at, ch) in head[from..].char_indices().rev() {
        match ch {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth > 0 => depth -= 1,
            '(' => {
                let open = from + at;
                let name = head[..open]
                    .trim_end_matches([' ', '\t'])
                    .char_indices()
                    .rev()
                    .take_while(|(_, ch)| ch.is_alphanumeric() || *ch == '_' || *ch == '.')
                    .last()
                    .map(|(at, _)| at)?;
                return Some(Call {
                    callee: base + name,
                    open: base + open,
                });
            }
            '[' | '{' => return None,
            _ => {}
        }
    }
    None
}

/// The call the caret is in, reading only the text just before it.
fn call_before(text: &BufferSnapshot, caret: usize) -> Option<Call> {
    let start = text.clip_offset(caret.saturating_sub(LOOKBACK), language::Bias::Left);
    let head: String = text.text_for_range(start..caret).collect();
    call_in(&head, start)
}

/// The signature's label with the byte range of parameter `index`, when the
/// server said where it is.
pub fn parameter_range(
    signature: &lsp::SignatureInformation,
    index: usize,
) -> Option<Range<usize>> {
    let parameter = signature.parameters.as_ref()?.get(index)?;
    let label = &signature.label;
    match &parameter.label {
        lsp::ParameterLabel::LabelOffsets([start, end]) => {
            // Offsets count UTF-16 units of the label.
            let byte = |units: u32| {
                let mut seen = 0u32;
                for (at, ch) in label.char_indices() {
                    if seen >= units {
                        return at;
                    }
                    seen += ch.len_utf16() as u32;
                }
                label.len()
            };
            Some(byte(*start)..byte(*end))
        }
        lsp::ParameterLabel::Simple(name) => {
            let from = signature
                .parameters
                .as_ref()?
                .iter()
                .take(index)
                .filter_map(|earlier| match &earlier.label {
                    lsp::ParameterLabel::Simple(name) => {
                        label.find(name.as_str()).map(|at| at + name.len())
                    }
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            label[from..]
                .find(name.as_str())
                .map(|at| from + at..from + at + name.len())
        }
    }
}

#[derive(Clone)]
struct Answer {
    call: Call,
    help: lsp::SignatureHelp,
}

pub struct SignatureHelp {
    editor: WeakEntity<LatticeEditor>,
    host: WeakEntity<LspHost>,
    path: Rc<RefCell<String>>,
    docs: Docs,
    /// What the card shows: the last answer for the call the caret is in.
    answer: Rc<RefCell<Option<Answer>>>,
    /// The text and caret last asked at.
    asked: RefCell<Option<(BufferSnapshot, usize)>>,
    /// The overload picked by hand, until a new call starts.
    picked: Cell<Option<usize>>,
    /// The `(` of the call the card was opened for: it stays for that call.
    opened: RefCell<Option<Anchor>>,
    /// The text version `target` last read, to tell a typed character from a
    /// caret that only moved.
    seen: RefCell<Option<clock::Global>>,
}

impl SignatureHelp {
    pub fn new(
        editor: WeakEntity<LatticeEditor>,
        host: WeakEntity<LspHost>,
        path: Rc<RefCell<String>>,
        docs: Docs,
    ) -> Self {
        Self {
            editor,
            host,
            path,
            docs,
            answer: Rc::default(),
            asked: RefCell::default(),
            picked: Cell::new(None),
            opened: RefCell::default(),
            seen: RefCell::default(),
        }
    }

    fn offers(&self, cx: &App) -> bool {
        !self.path.borrow().is_empty()
            && self.host.upgrade().is_some_and(|host| {
                let host = host.read(cx);
                host.is_ready()
                    && host
                        .capabilities()
                        .is_some_and(|capabilities| capabilities.signature_help_provider.is_some())
            })
    }

    /// Ask the server at `caret` unless it was asked for this text there.
    fn ask(&self, text: &BufferSnapshot, caret: usize, call: Call, cx: &mut App) {
        if self
            .asked
            .borrow()
            .as_ref()
            .is_some_and(|(asked, at)| *at == caret && asked.version() == text.version())
        {
            return;
        }
        let Some(host) = self.host.upgrade() else {
            return;
        };
        let host = host.read(cx);
        let (Some(client), Some(uri)) = (host.client(), host.uri_of(&self.path.borrow())) else {
            return;
        };
        *self.asked.borrow_mut() = Some((text.clone(), caret));
        let params = lsp::SignatureHelpParams {
            context: None,
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: lsp::TextDocumentIdentifier { uri },
                position: to_lsp(text, caret, client.encoding),
            },
            work_done_progress_params: Default::default(),
        };
        let (answer, editor) = (self.answer.clone(), self.editor.clone());
        cx.spawn(async move |cx| {
            let help = cx
                .background_executor()
                .spawn(async move {
                    client
                        .ask::<request::SignatureHelpRequest>(params)
                        .await
                        .flatten()
                })
                .await;
            *answer.borrow_mut() = help
                .filter(|help| !help.signatures.is_empty())
                .map(|help| Answer { call, help });
            editor.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// The answer for `target`'s call, with the overload to show.
    fn current(&self, target: &Range<usize>) -> Option<(Answer, usize)> {
        let answer = self.answer.borrow().clone()?;
        if answer.call.callee != target.start {
            return None;
        }
        let count = answer.help.signatures.len();
        let index = self
            .picked
            .get()
            .unwrap_or_else(|| answer.help.active_signature.unwrap_or(0) as usize)
            .min(count - 1);
        Some((answer, index))
    }

    fn lay_out(
        &self,
        signature: &lsp::SignatureInformation,
        count: usize,
        max_width: Pixels,
    ) -> Size<Pixels> {
        let width = (signature.label.chars().count() as f32 * CHAR_WIDTH + PAD * 2.)
            .clamp(160., MAX_WIDTH.min(f32::from(max_width)));
        let rows = (signature.label.chars().count() as f32 * CHAR_WIDTH / (width - PAD * 2.))
            .ceil()
            .max(1.);
        let extra = if count > 1 { 1. } else { 0. };
        size(px(width), px((rows + extra) * LINE_HEIGHT + PAD * 1.6))
    }
}

impl CaretCardProvider for SignatureHelp {
    fn target(&self, text: &BufferSnapshot, caret: usize, cx: &App) -> Option<Range<usize>> {
        if !self.offers(cx) {
            return None;
        }
        let edited = self.seen.borrow().as_ref() != Some(text.version());
        *self.seen.borrow_mut() = Some(text.version().clone());
        let Some(call) = call_before(text, caret) else {
            *self.opened.borrow_mut() = None;
            self.picked.set(None);
            return None;
        };
        let same_call = self
            .opened
            .borrow()
            .as_ref()
            .is_some_and(|open| open.to_offset(text) == call.open);
        if !same_call {
            // Only typing a trigger opens the card: arrowing or clicking
            // through code must not pop one up for each call passed.
            let typed = text
                .reversed_chars_at(caret)
                .next()
                .is_some_and(|ch| matches!(ch, '(' | ','));
            if !(edited && typed) {
                return None;
            }
            *self.opened.borrow_mut() = Some(text.anchor_before(call.open));
            self.picked.set(None);
        }
        Some(call.callee..caret)
    }

    fn prefetch(&self, target: Range<usize>, context: &CaretCardContext, cx: &mut App) {
        if let Some(call) = call_before(&context.text, context.caret)
            && call.callee == target.start
        {
            self.ask(&context.text, context.caret, call, cx);
        }
    }

    fn size(
        &self,
        target: Range<usize>,
        context: &CaretCardContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<Size<Pixels>> {
        self.prefetch(target.clone(), context, cx);
        let (answer, index) = self.current(&target)?;
        Some(self.lay_out(
            &answer.help.signatures[index],
            answer.help.signatures.len(),
            context.max_width,
        ))
    }

    fn card(
        &self,
        target: Range<usize>,
        context: &CaretCardContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let (answer, index) = self.current(&target)?;
        let signature = answer.help.signatures[index].clone();
        let count = answer.help.signatures.len();
        let active = signature
            .active_parameter
            .or(answer.help.active_parameter)
            .unwrap_or(0) as usize;
        let palette = cx.palette().clone();
        let current = parameter_range(&signature, active);
        let highlights = current.into_iter().map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(palette.accent),
                    font_weight: Some(FontWeight::BOLD),
                    ..HighlightStyle::default()
                },
            )
        });
        let documentation = signature
            .parameters
            .as_ref()
            .and_then(|parameters| parameters.get(active))
            .and_then(|parameter| parameter.documentation.clone())
            .or(signature.documentation.clone())
            .map(|documentation| match documentation {
                lsp::Documentation::String(text) => text,
                lsp::Documentation::MarkupContent(markup) => markup.value,
            })
            .filter(|text| !text.trim().is_empty());
        let size = self.lay_out(&signature, count, context.max_width);
        let editor_font = cx.lattice().fonts.editor.clone();
        let mut card = card_surface(cx)
            .id("lsp-signature")
            .w(size.width)
            .max_h(context.max_height.min(px(260.)))
            .overflow_hidden()
            .px(px(PAD))
            .py(px(PAD * 0.8))
            .gap(px(4.))
            .font_family(editor_font)
            .text_size(px(13.))
            .child(
                StyledText::new(SharedString::from(signature.label.clone()))
                    .with_highlights(highlights),
            );
        if let Some(documentation) = documentation {
            card = card.child(
                div()
                    .text_color(palette.text_secondary)
                    .child((self.docs)(&documentation, cx)),
            );
        }
        if count > 1 {
            card = card.child(
                div()
                    .text_color(palette.text_secondary)
                    .text_size(px(11.))
                    .child(SharedString::from(format!("{}/{}  ⌃⌥↑↓", index + 1, count))),
            );
        }
        Some(card.into_any_element())
    }

    fn key(&self, event: &KeyDownEvent, _: &mut App) -> bool {
        let keystroke = &event.keystroke;
        if !(keystroke.modifiers.control && keystroke.modifiers.alt) {
            return false;
        }
        let Some(answer) = self.answer.borrow().clone() else {
            return false;
        };
        let count = answer.help.signatures.len();
        let now = self
            .picked
            .get()
            .unwrap_or_else(|| answer.help.active_signature.unwrap_or(0) as usize);
        let next = match keystroke.key.as_str() {
            "down" => (now + 1) % count,
            "up" => (now + count - 1) % count,
            _ => return false,
        };
        self.picked.set(Some(next));
        true
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_end(source: &str) -> Option<Call> {
        call_at(source, source.len())
    }

    #[test]
    fn the_caret_in_an_argument_list_finds_the_call() {
        let source = "x = load_data(path, mode=";
        let call = at_end(source).unwrap();
        assert_eq!(&source[call.callee..call.open], "load_data");
        assert_eq!(&source[call.open..call.open + 1], "(");
    }

    #[test]
    fn a_nested_call_that_closed_is_skipped() {
        let source = "run(len(items), ";
        let call = at_end(source).unwrap();
        assert_eq!(&source[call.callee..call.open], "run");
    }

    #[test]
    fn a_dotted_callee_keeps_its_object() {
        let source = "np.linalg.norm(";
        let call = at_end(source).unwrap();
        assert_eq!(&source[call.callee..call.open], "np.linalg.norm");
    }

    #[test]
    fn the_arguments_may_span_lines() {
        let source = "fit(\n    data,\n    ";
        assert_eq!(&source[at_end(source).unwrap().callee..][..3], "fit");
    }

    #[test]
    fn a_closed_call_and_a_bare_group_are_not_calls() {
        assert_eq!(at_end("f(x) + "), None);
        assert_eq!(at_end("y = (a + "), None);
    }

    #[test]
    fn a_caret_inside_a_list_in_the_call_is_not_in_its_arguments() {
        assert_eq!(at_end("f([1, 2, "), None);
        assert_eq!(at_end("f({'a': "), None);
    }

    fn signature(label: &str, parameters: Vec<lsp::ParameterLabel>) -> lsp::SignatureInformation {
        lsp::SignatureInformation {
            label: label.into(),
            documentation: None,
            parameters: Some(
                parameters
                    .into_iter()
                    .map(|label| lsp::ParameterInformation {
                        label,
                        documentation: None,
                    })
                    .collect(),
            ),
            active_parameter: None,
        }
    }

    #[test]
    fn a_parameter_given_by_name_is_found_after_the_ones_before_it() {
        let label = "(x: int, y: int, x2: int)";
        let signature = signature(
            label,
            vec![
                lsp::ParameterLabel::Simple("x: int".into()),
                lsp::ParameterLabel::Simple("y: int".into()),
                lsp::ParameterLabel::Simple("x2: int".into()),
            ],
        );
        assert_eq!(&label[parameter_range(&signature, 1).unwrap()], "y: int");
        assert_eq!(&label[parameter_range(&signature, 2).unwrap()], "x2: int");
    }

    #[test]
    fn a_window_of_text_finds_the_call_at_its_place_in_the_buffer() {
        let text = "x = 1\nprint(area(r, ";
        let window = &text[6..];
        assert_eq!(
            call_in(window, 6),
            Some(Call {
                callee: 12,
                open: 16
            })
        );
    }

    #[test]
    fn offsets_count_utf16_units_of_the_label() {
        // "é" is 2 bytes but 1 unit: `b` is units 5..6, bytes 6..7.
        let label = "(é: a, b)";
        let signature = signature(label, vec![lsp::ParameterLabel::LabelOffsets([7, 8])]);
        assert_eq!(&label[parameter_range(&signature, 0).unwrap()], "b");
    }
}
