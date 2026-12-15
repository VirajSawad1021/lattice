//! A server's hover card: the signature and docstring of the name under the
//! pointer.
//!
//! A [`HoverProvider`] answers at once, but a server answers later. So the
//! first look at a word asks the server and shows nothing; when the answer
//! comes the editor looks again where the pointer rests
//! ([`LatticeEditor::retarget_hover`]) and this time the answer is here.
//! One word's answer is kept until the text changes.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, px,
};
use language::BufferSnapshot;
use lsp::request;

use super::{document::Docs, host::LspHost, position::to_lsp};
use crate::{
    LatticeEditor,
    hover::{HoverProvider, HoverTarget},
    latex::cards::card_surface,
};

/// The widest a docstring card grows.
const CARD_WIDTH: f32 = 560.;
/// The tallest, past which it scrolls.
const CARD_HEIGHT: f32 = 320.;

/// What a server's hover says, as Markdown.
pub fn markdown_of(contents: lsp::HoverContents) -> String {
    fn marked(text: lsp::MarkedString) -> String {
        match text {
            lsp::MarkedString::String(text) => text,
            lsp::MarkedString::LanguageString(code) => {
                format!("```{}\n{}\n```", code.language, code.value)
            }
        }
    }
    match contents {
        lsp::HoverContents::Scalar(text) => marked(text),
        lsp::HoverContents::Array(parts) => parts
            .into_iter()
            .map(marked)
            .collect::<Vec<_>>()
            .join("\n\n"),
        lsp::HoverContents::Markup(markup) => markup.value,
    }
}

/// The identifier around `offset`, as a byte range of `text`.
pub fn word_at(text: &BufferSnapshot, offset: usize) -> Option<Range<usize>> {
    let point = text.offset_to_point(offset);
    let line_start = offset - point.column as usize;
    let line: String = text
        .text_for_range(line_start..line_start + text.line_len(point.row) as usize)
        .collect();
    let column = point.column as usize;
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let end = line[column..]
        .char_indices()
        .find(|(_, ch)| !word(*ch))
        .map_or(line.len(), |(at, _)| column + at);
    let start = line[..column]
        .char_indices()
        .rev()
        .take_while(|(_, ch)| word(*ch))
        .last()
        .map_or(column, |(at, _)| at);
    (start < end && (start..end).contains(&column)).then(|| line_start + start..line_start + end)
}

struct Asked {
    /// The text and word it was asked for.
    text: BufferSnapshot,
    word: Range<usize>,
    /// `None` while the server has not answered; `Some(None)` when it had
    /// nothing to say.
    answer: Option<Option<(Range<usize>, String)>>,
}

pub struct LspHover {
    editor: WeakEntity<LatticeEditor>,
    host: WeakEntity<LspHost>,
    path: Rc<RefCell<String>>,
    docs: Docs,
    asked: Rc<RefCell<Option<Asked>>>,
}

impl LspHover {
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
            asked: Rc::default(),
        }
    }

    fn ask(&self, text: &BufferSnapshot, word: Range<usize>, cx: &App) -> Option<()> {
        let host = self.host.upgrade()?;
        let host = host.read(cx);
        let client = host.client()?;
        let uri = host.uri_of(&self.path.borrow())?;
        let params = lsp::HoverParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: lsp::TextDocumentIdentifier { uri },
                position: to_lsp(text, word.start, client.encoding),
            },
            work_done_progress_params: Default::default(),
        };
        *self.asked.borrow_mut() = Some(Asked {
            text: text.clone(),
            word: word.clone(),
            answer: None,
        });
        let asked = self.asked.clone();
        let snapshot = text.clone();
        let encoding = client.encoding;
        let editor = self.editor.clone();
        cx.spawn(async move |cx| {
            let hover = cx
                .background_executor()
                .spawn(async move { client.ask::<request::HoverRequest>(params).await.flatten() })
                .await;
            let answer = hover.map(|hover| {
                let range = hover
                    .range
                    .map(|range| super::position::range_from_lsp(&snapshot, range, encoding))
                    .filter(|range| range.start <= word.start && word.end <= range.end)
                    .unwrap_or_else(|| word.clone());
                (range, markdown_of(hover.contents))
            });
            if let Some(asked) = asked.borrow_mut().as_mut()
                && asked.word == word
            {
                asked.answer = Some(answer.filter(|(_, text)| !text.trim().is_empty()));
            }
            editor
                .update(cx, |editor, cx| editor.retarget_hover(cx))
                .ok();
        })
        .detach();
        Some(())
    }
}

impl HoverProvider for LspHover {
    fn target(&self, text: &BufferSnapshot, offset: usize, cx: &App) -> Option<HoverTarget> {
        let word = word_at(text, offset)?;
        let current = {
            let asked = self.asked.borrow();
            asked
                .as_ref()
                .filter(|asked| asked.word == word && asked.text.version() == text.version())
                .map(|asked| asked.answer.clone())
        };
        let (range, markdown) = match current {
            Some(Some(Some(answer))) => answer,
            Some(_) => return None,
            None => {
                self.ask(text, word, cx);
                return None;
            }
        };
        let docs = self.docs.clone();
        Some(HoverTarget {
            range,
            id: "lsp-hover",
            card: Rc::new(move |context, _, cx| {
                card_surface(cx)
                    .id("lsp-hover-card")
                    .max_w(px(CARD_WIDTH).min(context.max_width))
                    .max_h(px(CARD_HEIGHT))
                    .overflow_y_scroll()
                    .px(px(12.))
                    .py(px(8.))
                    .child(docs(&markdown, cx))
                    .into_any_element()
            }),
        })
    }
}
