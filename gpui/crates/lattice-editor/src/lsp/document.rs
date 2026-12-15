//! One open file's language-server features in an editor: its diagnostics
//! (a squiggle mark and a lint card, as TexLab's are), completion, and go to
//! definition. Hover and signature help are in [`super::hover`] and
//! [`super::signature`]; this entity registers them all with the editor.
//!
//! The server sees the buffer as the host last synced it (`LspHost::synced`),
//! which is the text of the version a diagnostic or an answer names. Anything
//! that comes back is placed through that snapshot and then held by anchors,
//! so an edit made while the answer was on its way moves it with the text.

use std::{
    cell::RefCell,
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, Subscription, Task,
    WeakEntity, Window,
};
use language::{Anchor, Buffer, BufferSnapshot, ToOffset as _};
use lsp::{Uri, request};

use super::{
    completion::{insertion, match_rank, word_before},
    diagnostics::{Placed, place},
    host::{Client, LspEvent, LspHost},
    position::to_lsp,
};
use crate::{
    LatticeEditor,
    completion::{CompletionItem, CompletionList, CompletionQuery, CompletionSource, PickHook},
    decorations::{Mark, MarkStyle},
    hover::{HoverProvider, HoverTarget},
    latex::diagnostics::DiagnosticCard,
};

/// The adapter layer a server's diagnostic marks are in.
pub const LAYER: &str = "lsp";

/// The most options a menu is given: a server may answer with every name it
/// knows, and the menu filters by the letters typed so far.
const MAX_ITEMS: usize = 200;

/// Draws Markdown (a hover's signature and docstring) in the app's own style.
pub type Docs = Rc<dyn Fn(&str, &mut App) -> AnyElement>;

#[derive(Clone)]
struct Anchored {
    range: Range<Anchor>,
    placed: Placed,
    /// Which attached server said it: [`PRIMARY`] or [`LINTER`].
    source: u8,
}

/// The server that gives the editor its completion, hover and signatures.
const PRIMARY: u8 = 0;
/// A second server attached for its diagnostics and formatting alone.
const LINTER: u8 = 1;

/// A place the server says a name is defined.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub uri: Uri,
    pub range: lsp::Range,
}

pub struct LspDocument {
    editor: WeakEntity<LatticeEditor>,
    host: Entity<LspHost>,
    path: Rc<RefCell<String>>,
    shown: Rc<RefCell<Vec<Anchored>>>,
    source: u8,
    _subscriptions: Vec<Subscription>,
}

impl LspDocument {
    /// Keep `editor`'s buffer open on the server as `path` (project-relative)
    /// and give the editor the server's features.
    pub fn attach(
        editor: &Entity<LatticeEditor>,
        host: Entity<LspHost>,
        path: String,
        docs: Docs,
        cx: &mut App,
    ) -> Entity<Self> {
        let buffer = editor.read(cx).buffer().clone();
        host.update(cx, |host, cx| host.open(path.clone(), &buffer, cx));
        let path = Rc::new(RefCell::new(path));
        let shown: Rc<RefCell<Vec<Anchored>>> = Rc::default();
        let editor_weak = editor.downgrade();
        editor.update(cx, |editor, _| {
            editor.add_completion_source(Rc::new(LspCompletions {
                host: host.downgrade(),
                path: path.clone(),
                latest: Arc::default(),
            }));
            editor.add_hover_provider(Rc::new(DiagnosticCards {
                shown: shown.clone(),
            }));
            editor.add_hover_provider(Rc::new(super::hover::LspHover::new(
                editor_weak,
                host.downgrade(),
                path.clone(),
                docs.clone(),
            )));
        });
        let editor_weak2 = editor.downgrade();
        editor.update(cx, |editor, cx| {
            editor.set_caret_card(
                Rc::new(super::signature::SignatureHelp::new(
                    editor_weak2,
                    host.downgrade(),
                    path.clone(),
                    docs,
                )),
                cx,
            );
        });
        cx.new(|cx: &mut Context<Self>| {
            let mut subscriptions = vec![cx.subscribe(&host, |this, _, event: &LspEvent, cx| {
                if let LspEvent::Diagnostics {
                    path,
                    version,
                    diagnostics,
                } = event
                    && *path == *this.path.borrow()
                {
                    this.show(*version, diagnostics, cx);
                }
            })];
            let weak_host = host.downgrade();
            let closing = path.clone();
            let (released, released_shown) = (editor.downgrade(), shown.clone());
            subscriptions.push(cx.on_release(move |_, cx| {
                if let Some(host) = weak_host.upgrade() {
                    host.update(cx, |host, cx| host.close(&closing.borrow(), cx));
                }
                // The editor keeps the providers (it cannot remove one), so
                // they are left naming no file, which they answer nothing for.
                closing.borrow_mut().clear();
                released_shown.borrow_mut().clear();
                released
                    .update(cx, |editor, cx| editor.set_marks(LAYER, Vec::new(), cx))
                    .ok();
            }));
            Self {
                editor: editor.downgrade(),
                host,
                path,
                shown,
                source: PRIMARY,
                _subscriptions: subscriptions,
            }
        })
    }

    /// Keep `primary`'s buffer open on a second server too, as `path`, for
    /// the diagnostics it finds and the formatting it does: its marks are
    /// drawn in the same layer as `primary`'s and its cards on the same
    /// hover, and nothing else of the editor changes.
    pub fn attach_linter(
        primary: &Entity<Self>,
        host: Entity<LspHost>,
        path: String,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let (editor, shown) = {
            let primary = primary.read(cx);
            (primary.editor.upgrade()?, primary.shown.clone())
        };
        let buffer = editor.read(cx).buffer().clone();
        host.update(cx, |host, cx| host.open(path.clone(), &buffer, cx));
        let path = Rc::new(RefCell::new(path));
        Some(cx.new(|cx: &mut Context<Self>| {
            let mut subscriptions = vec![cx.subscribe(&host, |this, _, event: &LspEvent, cx| {
                if let LspEvent::Diagnostics {
                    path,
                    version,
                    diagnostics,
                } = event
                    && *path == *this.path.borrow()
                {
                    this.show(*version, diagnostics, cx);
                }
            })];
            let weak_host = host.downgrade();
            let closing = path.clone();
            let (released, released_shown) = (editor.downgrade(), shown.clone());
            subscriptions.push(cx.on_release(move |_, cx| {
                if let Some(host) = weak_host.upgrade() {
                    host.update(cx, |host, cx| host.close(&closing.borrow(), cx));
                }
                closing.borrow_mut().clear();
                released_shown
                    .borrow_mut()
                    .retain(|anchored| anchored.source != LINTER);
                released
                    .update(cx, |editor, cx| {
                        let marks = marks_of(&released_shown.borrow(), editor, cx);
                        editor.set_marks(LAYER, marks, cx)
                    })
                    .ok();
            }));
            Self {
                editor: editor.downgrade(),
                host,
                path,
                shown,
                source: LINTER,
                _subscriptions: subscriptions,
            }
        }))
    }

    /// The server's formatting of the whole file, as replacements of the
    /// text it holds now (`format::replacements`); `None` when it is not
    /// running or does not answer.
    pub fn format(&self, cx: &App) -> Task<Option<Vec<(Range<usize>, String)>>> {
        let host = self.host.read(cx);
        let path = self.path.borrow().clone();
        let (Some(client), Some(uri), Some(synced)) =
            (host.client(), host.uri_of(&path), host.synced(&path))
        else {
            return Task::ready(None);
        };
        cx.background_executor().spawn(async move {
            let edits = client
                .ask::<request::Formatting>(lsp::DocumentFormattingParams {
                    text_document: lsp::TextDocumentIdentifier { uri },
                    options: lsp::FormattingOptions {
                        tab_size: 4,
                        insert_spaces: true,
                        ..Default::default()
                    },
                    work_done_progress_params: Default::default(),
                })
                .await?
                .unwrap_or_default();
            Some(super::format::replacements(
                &synced,
                &edits,
                client.encoding,
            ))
        })
    }

    /// The file was renamed or moved.
    pub fn set_path(&mut self, path: String, cx: &mut Context<Self>) {
        let from = self.path.replace(path.clone());
        self.host
            .update(cx, |host, cx| host.rename(&from, path, cx));
    }

    /// What is shown now, placed in the buffer as it is.
    pub fn placed(&self, cx: &App) -> Vec<Placed> {
        let Some(editor) = self.editor.upgrade() else {
            return Vec::new();
        };
        let text = editor.read(cx).buffer().read(cx).snapshot();
        self.shown
            .borrow()
            .iter()
            .map(|anchored| Placed {
                range: anchored.range.start.to_offset(&text)..anchored.range.end.to_offset(&text),
                ..anchored.placed.clone()
            })
            .collect()
    }

    fn show(
        &mut self,
        version: Option<i32>,
        diagnostics: &[lsp::Diagnostic],
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let path = self.path.borrow().clone();
        let host = self.host.read(cx);
        // A diagnostic names the text it was found in: placing it in any
        // other text puts it on the wrong characters.
        if version.is_some_and(|version| host.version(&path) != Some(version)) {
            return;
        }
        let Some(synced) = host.synced(&path) else {
            return;
        };
        let placed = place(diagnostics, &synced, host.encoding());
        let source = self.source;
        {
            let mut shown = self.shown.borrow_mut();
            shown.retain(|anchored| anchored.source != source);
            shown.extend(placed.into_iter().map(|placed| Anchored {
                range: synced.anchor_before(placed.range.start)
                    ..synced.anchor_after(placed.range.end),
                placed,
                source,
            }));
        }
        let shown = self.shown.clone();
        editor.update(cx, |editor, cx| {
            let marks = marks_of(&shown.borrow(), editor, cx);
            editor.set_marks(LAYER, marks, cx)
        });
    }

    /// Where the name at `offset` is defined. Empty when the server is not
    /// ready, does not know the name or takes too long.
    pub fn definition(&self, offset: usize, cx: &App) -> Task<Vec<Target>> {
        let host = self.host.read(cx);
        let path = self.path.borrow().clone();
        let (Some(client), Some(at)) = (host.client(), host.position(&path, offset)) else {
            return Task::ready(Vec::new());
        };
        cx.background_executor().spawn(async move {
            let params = lsp::GotoDefinitionParams {
                text_document_position_params: at,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            };
            let answer = client
                .ask::<request::GotoDefinition>(params)
                .await
                .flatten();
            match answer {
                Some(lsp::GotoDefinitionResponse::Scalar(location)) => vec![Target {
                    uri: location.uri,
                    range: location.range,
                }],
                Some(lsp::GotoDefinitionResponse::Array(locations)) => locations
                    .into_iter()
                    .map(|location| Target {
                        uri: location.uri,
                        range: location.range,
                    })
                    .collect(),
                Some(lsp::GotoDefinitionResponse::Link(links)) => links
                    .into_iter()
                    .map(|link| Target {
                        uri: link.target_uri,
                        range: link.target_selection_range,
                    })
                    .collect(),
                None => Vec::new(),
            }
        })
    }
}

/// The squiggles for everything shown, placed in the editor's text as it is.
fn marks_of(shown: &[Anchored], editor: &LatticeEditor, cx: &App) -> Vec<Mark> {
    let current = editor.buffer().read(cx).snapshot();
    shown
        .iter()
        .map(|anchored| Mark {
            range: anchored.range.start.to_offset(&current)..anchored.range.end.to_offset(&current),
            style: MarkStyle::squiggle(anchored.placed.severity.underline()),
        })
        .collect()
}

/// The card over a diagnostic's underline: what the server found there and
/// which tool and rule said so.
struct DiagnosticCards {
    shown: Rc<RefCell<Vec<Anchored>>>,
}

impl HoverProvider for DiagnosticCards {
    fn target(&self, text: &BufferSnapshot, offset: usize, _: &App) -> Option<HoverTarget> {
        let hits: Vec<_> = self
            .shown
            .borrow()
            .iter()
            .filter_map(|anchored| {
                let range =
                    anchored.range.start.to_offset(text)..anchored.range.end.to_offset(text);
                (offset >= range.start && offset < range.end)
                    .then(|| (range, anchored.placed.clone()))
            })
            .collect();
        let start = hits.iter().map(|(range, _)| range.start).min()?;
        let end = hits.iter().map(|(range, _)| range.end).max()?;
        let links: Vec<_> = hits.iter().map(|(_, placed)| placed.href.clone()).collect();
        let items: Vec<_> = hits
            .into_iter()
            .map(|(_, placed)| (placed.severity, placed.message, placed.origin.into()))
            .collect();
        Some(HoverTarget {
            range: start..end,
            id: "lsp-diagnostic",
            card: Rc::new(move |context, _, _| {
                DiagnosticCard {
                    items: items.clone(),
                    links: links.clone(),
                    max_width: context.max_width,
                }
                .into_any_element()
            }),
        })
    }
}

/// A server's completions for one editor.
struct LspCompletions {
    host: WeakEntity<LspHost>,
    path: Rc<RefCell<String>>,
    /// The last ask made; an earlier one still on its way is dropped.
    latest: Arc<AtomicU64>,
}

/// Whether the text before the caret is a name being typed, or ends in a
/// character the server completes after (`.`).
fn worth_asking(before: &str, triggers: &[String]) -> bool {
    before
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
        || triggers
            .iter()
            .any(|trigger| before.ends_with(trigger.as_str()))
}

impl CompletionSource for LspCompletions {
    fn complete(&self, _: &CompletionQuery, _: &App) -> Option<CompletionList> {
        None
    }

    fn asks_later(&self, query: &CompletionQuery, cx: &App) -> bool {
        let Some(host) = self.host.upgrade() else {
            return false;
        };
        let host = host.read(cx);
        !self.path.borrow().is_empty()
            && host.is_ready()
            && worth_asking(query.before, &host.completion_triggers())
    }

    fn complete_later(
        &self,
        query: &CompletionQuery,
        cx: &App,
    ) -> Option<Task<Option<CompletionList>>> {
        if !self.asks_later(query, cx) {
            return None;
        }
        let host = self.host.upgrade()?;
        let host = host.read(cx);
        let path = self.path.borrow().clone();
        let client = host.client()?;
        let uri = host.uri_of(&path)?;
        let buffer = host.buffer(&path)?;
        let resolves = host
            .capabilities()
            .and_then(|capabilities| capabilities.completion_provider)
            .and_then(|provider| provider.resolve_provider)
            .unwrap_or(false);
        let snapshot = query.text.clone();
        let offset = query.offset;
        let trigger = host
            .completion_triggers()
            .into_iter()
            .find(|trigger| query.before.ends_with(trigger.as_str()));
        let params = lsp::CompletionParams {
            text_document_position: lsp::TextDocumentPositionParams {
                text_document: lsp::TextDocumentIdentifier { uri },
                position: to_lsp(query.text, offset, client.encoding),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: Some(lsp::CompletionContext {
                trigger_kind: if trigger.is_some() {
                    lsp::CompletionTriggerKind::TRIGGER_CHARACTER
                } else {
                    lsp::CompletionTriggerKind::INVOKED
                },
                trigger_character: trigger,
            }),
        };
        let latest = self.latest.clone();
        let ask = latest.fetch_add(1, Ordering::SeqCst) + 1;
        // Started from the foreground, after the effects of the keystroke
        // that asked have run: the host sends the edit to the server in
        // one of them, and the server must hear it before the question or it
        // answers for the text without the typed character.
        Some(cx.spawn(async move |cx| {
            let (response, client) = cx
                .background_executor()
                .spawn(async move {
                    let response = client.ask::<request::Completion>(params).await;
                    (response, client)
                })
                .await;
            let response = response??;
            if latest.load(Ordering::SeqCst) != ask {
                return None;
            }
            Some(list_of(
                response, &snapshot, offset, &client, buffer, resolves,
            ))
        }))
    }
}

/// The menu's list for a server's answer: each item as the edit it makes,
/// filtered by the word typed so far and ordered as the server asked.
fn list_of(
    response: lsp::CompletionResponse,
    snapshot: &BufferSnapshot,
    offset: usize,
    client: &Client,
    buffer: WeakEntity<Buffer>,
    resolves: bool,
) -> CompletionList {
    let (items, default_range) = match response {
        lsp::CompletionResponse::Array(items) => (items, None),
        lsp::CompletionResponse::List(list) => {
            let range = list
                .item_defaults
                .and_then(|defaults| defaults.edit_range)
                .map(|range| match range {
                    lsp::CompletionListItemDefaultsEditRange::Range(range) => range,
                    lsp::CompletionListItemDefaultsEditRange::InsertAndReplace {
                        insert, ..
                    } => insert,
                });
            (list.items, range)
        }
    };
    let encoding = client.encoding;
    let word_start = word_before(snapshot, offset).start;
    let mut ranked: Vec<_> = items
        .into_iter()
        .filter_map(|item| {
            let typed: String = snapshot.text_for_range(word_start..offset).collect();
            let rank = match_rank(&item, &typed)?;
            Some((rank, item))
        })
        .collect();
    ranked.sort_by(|(a_rank, a), (b_rank, b)| {
        let key = |item: &lsp::CompletionItem| {
            item.sort_text.clone().unwrap_or_else(|| item.label.clone())
        };
        (a_rank, key(a)).cmp(&(b_rank, key(b)))
    });
    let mut range: Option<Range<usize>> = None;
    let items = ranked
        .into_iter()
        .filter_map(|(_, item)| {
            let edit = insertion(&item, default_range, snapshot, offset, encoding);
            // The menu replaces one range for the whole list.
            if *range.get_or_insert(edit.range.clone()) != edit.range {
                return None;
            }
            let detail = item
                .label_details
                .as_ref()
                .and_then(|details| details.description.clone())
                .or_else(|| item.detail.clone())
                .map(Into::into);
            let additional: Vec<_> = edit
                .additional
                .iter()
                .map(|edit| {
                    (
                        snapshot.anchor_before(edit.range.start)
                            ..snapshot.anchor_after(edit.range.end),
                        edit.text.clone(),
                    )
                })
                .collect();
            let pick = (!additional.is_empty() || (resolves && item.data.is_some())).then(|| {
                pick_hook(
                    item.clone(),
                    additional,
                    snapshot.clone(),
                    offset,
                    client.clone(),
                    buffer.clone(),
                    resolves,
                )
            });
            Some(CompletionItem {
                label: item.label.clone().into(),
                insert: edit.text,
                caret: edit.caret,
                detail,
                kind: Default::default(),
                reopen: false,
                pick,
            })
        })
        .take(MAX_ITEMS)
        .collect();
    CompletionList {
        range: range.unwrap_or(word_start..offset),
        items,
    }
}

/// After a pick: add the `import` the server wants (sent with the item, or
/// asked for now with `completionItem/resolve`).
fn pick_hook(
    item: lsp::CompletionItem,
    additional: Vec<(Range<Anchor>, String)>,
    snapshot: BufferSnapshot,
    offset: usize,
    client: Client,
    buffer: WeakEntity<Buffer>,
    resolves: bool,
) -> PickHook {
    PickHook(Arc::new(move |_: &mut Window, cx: &mut App| {
        if !additional.is_empty() {
            apply(&buffer, additional.clone(), cx);
            return;
        }
        if !resolves {
            return;
        }
        let (item, snapshot, client, buffer) = (
            item.clone(),
            snapshot.clone(),
            client.clone(),
            buffer.clone(),
        );
        cx.spawn(async move |cx| {
            let encoding = client.encoding;
            let resolved = cx
                .background_executor()
                .spawn(async move { client.ask::<request::ResolveCompletionItem>(item).await })
                .await?;
            let edits: Vec<_> = insertion(&resolved, None, &snapshot, offset, encoding)
                .additional
                .into_iter()
                .map(|edit| {
                    (
                        snapshot.anchor_before(edit.range.start)
                            ..snapshot.anchor_after(edit.range.end),
                        edit.text,
                    )
                })
                .collect();
            cx.update(|cx| apply(&buffer, edits, cx));
            Some(())
        })
        .detach();
    }))
}

fn apply(buffer: &WeakEntity<Buffer>, edits: Vec<(Range<Anchor>, String)>, cx: &mut App) {
    if edits.is_empty() {
        return;
    }
    if let Some(buffer) = buffer.upgrade() {
        buffer.update(cx, |buffer, cx| buffer.edit(edits, None, cx));
    }
}
