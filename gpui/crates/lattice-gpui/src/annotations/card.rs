//! The pieces every annotation surface shares: the numbered pin
//! (`annotation-pin.tsx`), the quoted passage as the PDF reads it
//! (`annotation-quote.tsx`), and the comment card the source editor shows
//! over a passage (`comment-card.tsx`, `comment-card.css`): the pin, the
//! author and the time with Resolve as a check at the line's end, the note,
//! the replies, and Reply.

use std::{cell::RefCell, rc::Rc, sync::LazyLock};

use gpui::{
    AnyElement, App, Bounds, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, canvas,
    div, prelude::FluentBuilder as _, px,
};
use gpui_kit::base::{SelectableText, TextSelection};
use lattice_core::project::EditorComment;
use lattice_i18n::{t, tc};
use lattice_ui::{
    ActiveLattice as _, Elevation, Icon, TextRole, TextRoleStyle as _,
    components::IconButton,
    palette::Palette,
    tokens::{RADIUS_SURFACE, SPACING_2, SPACING_3, SPACING_4, SPACING_5, SPACING_6},
    typography::tabular_nums,
};
use regex::Regex;

use super::{
    colors,
    model::{self, Status},
};

/// The pin's height and least width in a card or the panel (`.annotation-pin`).
pub const PIN: f32 = 18.;
/// The gutter's pin (`.cm-annotation-pin`).
pub const GUTTER_PIN: f32 = 14.;

/// An annotation's number in its status colour.
pub fn pin(number: u32, status: Status, size: f32, cx: &App) -> AnyElement {
    let palette = cx.palette();
    pin_with(
        number,
        colors::ink(status, palette),
        colors::pin_text(palette),
        size,
        cx,
    )
}

/// The same pin in an ink the caller picks: a dark page's annotation inks
/// are its own, whatever the chrome's theme is.
pub fn pin_with(number: u32, ink: Hsla, figure: Hsla, size: f32, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(size))
        .h(px(size))
        .px(px(if size >= PIN { 4. } else { 2. }))
        .rounded_full()
        .bg(ink)
        .text_color(figure)
        .text_role(TextRole::Micro, cx)
        .font_features(tabular_nums())
        .child(number.to_string())
        .into_any_element()
}

/// The passage a note quotes, as the PDF reads it rather than as LaTeX
/// source: accents composed, groups and markup commands dropped, a
/// reference as its key in brackets, and inline math as text with roots and
/// fractions written out (`AnnotationQuote`; its sub- and superscripts stay
/// as `_` and `^` here, with no smaller face to set them in).
pub fn quote_text(text: &str) -> String {
    static INLINE_MATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\$([^$]+)\$|\\\(([\s\S]+?)\\\)").unwrap());
    static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\(?:cite[pt]?|ref|eqref|autoref|cref|Cref)\*?(?:\[[^\]]*\])*\{([^}]*)\}")
            .unwrap()
    });
    static SQRT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\sqrt\s*\{([^{}]*)\}").unwrap());
    static FRAC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\frac\s*\{([^{}]*)\}\s*\{([^{}]*)\}").unwrap());
    static SIMPLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w(?:_\{?\w+\}?)?$").unwrap());
    let plain = |part: &str| -> String {
        let set = lattice_core::bib_document::bib_text_to_plain(part);
        if set.is_empty() {
            return if part.chars().any(char::is_whitespace) {
                " ".into()
            } else {
                String::new()
            };
        }
        let lead = if part.starts_with(char::is_whitespace) {
            " "
        } else {
            ""
        };
        let trail = if part.ends_with(char::is_whitespace) {
            " "
        } else {
            ""
        };
        format!("{lead}{set}{trail}")
    };
    let mut out = String::new();
    let mut at = 0;
    for found in INLINE_MATH.captures_iter(text) {
        let whole = found.get(0).unwrap();
        out.push_str(&plain(
            &REFERENCE.replace_all(&text[at..whole.start()], "[$1]"),
        ));
        let mut body = found
            .get(1)
            .or_else(|| found.get(2))
            .map_or(String::new(), |body| body.as_str().to_string());
        loop {
            let before = body.clone();
            body = SQRT
                .replace_all(&body, |inner: &regex::Captures| {
                    let inner = &inner[1];
                    if SIMPLE.is_match(inner) {
                        format!("√{inner}")
                    } else {
                        format!("√({inner})")
                    }
                })
                .into_owned();
            body = FRAC.replace_all(&body, "$1/$2").into_owned();
            if body == before {
                break;
            }
        }
        out.push_str(&plain(&body));
        at = whole.end();
    }
    out.push_str(&plain(&REFERENCE.replace_all(&text[at..], "[$1]")));
    out
}

/// What a card does when the writer acts on it.
pub type CardAction = std::rc::Rc<dyn Fn(CardEvent, &mut gpui::Window, &mut App)>;

#[derive(Clone, Debug)]
pub enum CardEvent {
    Resolve(String),
    /// Reply to the note: its reply box in the Annotations panel.
    Reply(String),
    /// Post the note as an Overleaf comment on its passage.
    Share(String),
    /// Hand the note to the connected program of that name.
    SendToProgram(String, String),
    /// Take the note back from the program and ask the in-app agent.
    TakeBack(String),
}

/// What a card offers beyond Resolve and Reply, and where it drew the parts
/// scripted checks press.
#[derive(Clone, Default)]
pub struct CardParts {
    /// Offer Share to Overleaf on each note (a project linked to Overleaf).
    pub share: bool,
    /// Each note's id, its text and its Share to Overleaf, as last drawn.
    pub painted: Rc<RefCell<Vec<PaintedNote>>>,
}

#[derive(Clone, Debug)]
pub struct PaintedNote {
    pub id: String,
    pub text: Bounds<Pixels>,
    pub share: Option<Bounds<Pixels>>,
}

impl CardParts {
    /// Record where note `id`'s text (`share` false) or its Share to
    /// Overleaf was drawn.
    fn recorder(&self, id: &str, share: bool) -> impl IntoElement {
        let (painted, id) = (self.painted.clone(), id.to_string());
        canvas(
            move |bounds, _, _| {
                let mut painted = painted.borrow_mut();
                let index = match painted.iter().position(|note| note.id == id) {
                    Some(index) => index,
                    None => {
                        painted.push(PaintedNote {
                            id: id.clone(),
                            text: bounds,
                            share: None,
                        });
                        painted.len() - 1
                    }
                };
                if share {
                    painted[index].share = Some(bounds);
                } else {
                    painted[index].text = bounds;
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// Who wrote it and when, with the pin in place of a colour dot.
fn meta(
    comment: &EditorComment,
    resolve: Option<AnyElement>,
    palette: &Palette,
    cx: &App,
) -> AnyElement {
    let name = model::author_display(&comment.author_name);
    let when = if comment.updated_at.is_empty() {
        &comment.created_at
    } else {
        &comment.updated_at
    };
    div()
        .flex()
        .items_center()
        .gap(SPACING_3)
        .min_h(px(20.))
        .min_w_0()
        .text_role(TextRole::Caption, cx)
        .child(pin(comment.number, Status::of(comment), PIN, cx))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if model::is_agent_author(&comment.author_id) {
                    reply_color(&comment.author_id, &comment.author_name)
                } else {
                    palette.text
                })
                .child(name),
        )
        .child(
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_color(palette.text_secondary)
                .child(model::relative_time(when, true)),
        )
        .children(resolve)
        .into_any_element()
}

/// The comment card over a passage: one thread per note on it.
pub fn comment_card(
    comments: &[EditorComment],
    on: CardAction,
    max_width: gpui::Pixels,
    parts: &CardParts,
    cx: &App,
) -> AnyElement {
    comment_card_sized(comments, on, CardWidth::Within(max_width), parts, cx)
}

/// How wide a card stands: a popup's own width within a bound, or the
/// width it is given (a slot of the PDF's comment column).
#[derive(Clone, Copy, Debug)]
pub enum CardWidth {
    Within(gpui::Pixels),
    Filling,
}

/// The comment card, at `width`.
pub fn comment_card_sized(
    comments: &[EditorComment],
    on: CardAction,
    width: CardWidth,
    parts: &CardParts,
    cx: &App,
) -> AnyElement {
    let palette = cx.palette().clone();
    // This frame's parts only: the canvases below record them again.
    parts
        .painted
        .borrow_mut()
        .retain(|note| comments.iter().all(|comment| comment.id != note.id));
    let indent = px(PIN + 6.);
    let card = div().id("annotation-card").flex().flex_col().gap(SPACING_5);
    let mut card = match width {
        CardWidth::Within(max_width) => card
            .min_w(px(240.).min(max_width))
            .max_w(px(320.).min(max_width)),
        CardWidth::Filling => card.w_full().min_w_0(),
    }
    .pt(SPACING_5)
    .pb(SPACING_5)
    .pr(SPACING_5)
    .pl(SPACING_6)
    .rounded(RADIUS_SURFACE)
    .bg(palette.raised)
    .shadow(Elevation::Popover.shadows(&palette))
    .text_color(palette.text)
    .text_role(TextRole::Body, cx)
    // A press goes no further, except on a note's words, where it starts
    // a selection to copy with ⌘C (the window's text selection layer).
    .on_mouse_down(gpui::MouseButton::Left, |event, window, cx| {
        if !TextSelection::is_selectable_at(event.position, window, cx) {
            cx.stop_propagation();
        }
    });
    for (index, comment) in comments.iter().enumerate() {
        let id = comment.id.clone();
        let on_resolve = on.clone();
        let resolve = IconButton::new(("annotation-card-resolve", index), Icon::CHECK)
            .tooltip(if comment.resolved {
                t!("Reopen")
            } else {
                tc!("comment thread", "Resolve")
            })
            .on_click(move |_, window, cx| on_resolve(CardEvent::Resolve(id.clone()), window, cx))
            .into_any_element();
        // An outside agent's note stays on this computer: the writer's Overleaf
        // account does not speak for it.
        let share = (parts.share && !model::is_agent_author(&comment.author_id)).then(|| {
            let (id, on_share) = (comment.id.clone(), on.clone());
            div()
                .relative()
                .child(
                    IconButton::new(("annotation-card-share", index), Icon::LEAF)
                        .tooltip(t!("Share to Overleaf"))
                        .on_click(move |_, window, cx| {
                            on_share(CardEvent::Share(id.clone()), window, cx)
                        }),
                )
                .child(parts.recorder(&comment.id, true))
        });
        let body = if comment.body.is_empty() {
            model::note_text(comment)
        } else {
            comment.body.clone()
        };
        let body = if body.is_empty() {
            t!("(no comment text)").to_string()
        } else {
            body
        };
        let replies = comment.replies.iter().map(|reply| {
            div()
                .flex()
                .flex_col()
                .gap(SPACING_2)
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(SPACING_3)
                        .min_h(px(20.))
                        .text_role(TextRole::Caption, cx)
                        .child(
                            div().w(px(PIN)).flex().justify_center().child(
                                div()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(reply_color(&reply.author_id, &reply.author_name)),
                            ),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(model::is_agent_author(&reply.author_id), |name| {
                                    name.text_color(reply_color(
                                        &reply.author_id,
                                        &reply.author_name,
                                    ))
                                })
                                .child(model::author_display(&reply.author_name)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(palette.text_secondary)
                                .child(model::relative_time(&reply.created_at, true)),
                        ),
                )
                .child(div().ml(indent).min_w_0().child(SelectableText::new(
                    SharedString::from(format!("annotation-reply-text-{}", reply.id)),
                    reply.body.clone(),
                )))
        });
        let reply_id = comment.id.clone();
        let on_reply = on.clone();
        let reply_field = div()
            .id(("annotation-card-reply", index))
            .ml(indent)
            .mt(SPACING_3)
            .h(px(28.))
            .flex()
            .items_center()
            .px(SPACING_4)
            .rounded(px(6.))
            .border_1()
            .border_color(palette.field_border)
            .bg(palette.input)
            .text_color(palette.text_secondary)
            .cursor_text()
            .hover(|this| this.border_color(palette.field_border_hover))
            .child(t!("Reply…"))
            .on_click(move |_, window, cx| {
                on_reply(CardEvent::Reply(reply_id.clone()), window, cx)
            });
        let thread = div()
            .flex()
            .flex_col()
            .gap(SPACING_2)
            .min_w_0()
            .when(index > 0, |this| {
                this.pt(SPACING_5).border_t_1().border_color(palette.line)
            })
            .child(meta(
                comment,
                Some(
                    div()
                        .ml_auto()
                        .flex()
                        .items_center()
                        .children(share)
                        .child(resolve)
                        .into_any_element(),
                ),
                &palette,
                cx,
            ))
            .child(
                div()
                    .relative()
                    .ml(indent)
                    .min_w_0()
                    .whitespace_normal()
                    .child(SelectableText::new(
                        SharedString::from(format!("annotation-card-text-{}", comment.id)),
                        body,
                    ))
                    .child(parts.recorder(&comment.id, false)),
            )
            .when(!comment.replies.is_empty(), |this| {
                this.child(
                    div()
                        .mt(SPACING_3)
                        .flex()
                        .flex_col()
                        .gap(SPACING_4)
                        .children(replies),
                )
            })
            .child(reply_field);
        let program = {
            let (on_send, send_id) = (on.clone(), comment.id.clone());
            let (on_back, back_id) = (on.clone(), comment.id.clone());
            super::program_request::program_request(
                comment,
                index,
                false,
                Rc::new(move |program, window, cx| {
                    on_send(
                        CardEvent::SendToProgram(send_id.clone(), program),
                        window,
                        cx,
                    )
                }),
                Rc::new(move |window, cx| {
                    on_back(CardEvent::TakeBack(back_id.clone()), window, cx)
                }),
                cx,
            )
        };
        card = card.child(thread.children(program.map(|program| div().ml(indent).child(program))));
    }
    card.into_any_element()
}

/// The replies a preview shows under its comment (`PREVIEW_REPLIES`).
const PREVIEW_REPLIES: usize = 2;

/// A comment's preview (`CommentPreview`): who wrote it and when, its body
/// in three lines at most, and its first two replies in two lines each,
/// with how many more there are; nothing to act on.
pub fn comment_preview(comments: &[EditorComment], width: CardWidth, cx: &App) -> AnyElement {
    let palette = cx.palette().clone();
    let indent = px(PIN + 6.);
    let card = div()
        .flex()
        .flex_col()
        .gap(SPACING_4)
        .py(SPACING_4)
        .px(SPACING_5)
        .rounded(RADIUS_SURFACE)
        .bg(palette.raised)
        .text_color(palette.text)
        .text_role(TextRole::Body, cx)
        .overflow_hidden();
    let mut card = match width {
        CardWidth::Within(max_width) => card.max_w(px(300.).min(max_width)),
        CardWidth::Filling => card.w_full().min_w_0(),
    };
    for comment in comments {
        let body = if comment.body.is_empty() {
            model::note_text(comment)
        } else {
            comment.body.clone()
        };
        let replies = comment.replies.iter().take(PREVIEW_REPLIES).map(|reply| {
            div()
                .flex()
                .flex_col()
                .gap(SPACING_2)
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(SPACING_3)
                        .min_h(px(20.))
                        .text_role(TextRole::Caption, cx)
                        .child(
                            div().w(px(PIN)).flex().justify_center().child(
                                div()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(reply_color(&reply.author_id, &reply.author_name)),
                            ),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(model::is_agent_author(&reply.author_id), |name| {
                                    name.text_color(reply_color(
                                        &reply.author_id,
                                        &reply.author_name,
                                    ))
                                })
                                .child(model::author_display(&reply.author_name)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(palette.text_secondary)
                                .child(model::relative_time(&reply.created_at, true)),
                        ),
                )
                .child(
                    div()
                        .ml(indent)
                        .min_w_0()
                        .line_clamp(2)
                        .child(reply.body.clone()),
                )
        });
        let more = comment.replies.len().saturating_sub(PREVIEW_REPLIES);
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(SPACING_2)
                .min_w_0()
                .child(meta(comment, None, &palette, cx))
                .when(!body.is_empty(), |this| {
                    this.child(
                        div()
                            .ml(indent)
                            .min_w_0()
                            .line_clamp(3)
                            .child(SharedString::from(body)),
                    )
                })
                .children(replies)
                .when(more > 0, |this| {
                    this.child(
                        div()
                            .ml(indent)
                            .text_role(TextRole::Caption, cx)
                            .text_color(palette.text_secondary)
                            .child(if more == 1 {
                                t!("1 more reply").to_string()
                            } else {
                                t!("{more} more replies", more = more).to_string()
                            }),
                    )
                }),
        );
    }
    card.into_any_element()
}

/// A reply's colour dot, from its author (`peerColorForKey`).
fn reply_color(id: &str, name: &str) -> Hsla {
    let key = if id.is_empty() { name } else { id };
    let mut hash: u32 = 0;
    for unit in key.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(unit));
    }
    lattice_editor::remote_cursors::hue_color((hash % 360) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_reads_as_the_pdf_sets_it() {
        assert_eq!(
            quote_text(r"as shown in \cite{knuth}"),
            "as shown in [knuth]"
        );
        assert_eq!(quote_text(r"the \emph{key} step"), "the key step");
        assert_eq!(quote_text(r"where $\frac{a}{b}$ holds"), "where a/b holds");
        assert_eq!(quote_text(r"take $\sqrt{x}$ now"), "take √x now");
    }
}
