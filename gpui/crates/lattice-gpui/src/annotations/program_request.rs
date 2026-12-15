//! A note handed to a program connected over MCP instead of the in-app agent
//! (`docs/guide/agent-cli.md`): what its card says while the request waits,
//! and the buttons that send a note, shared by the passage's card and the
//! Annotations panel.
//!
//! Lattice cannot call the program: it takes the request when it next calls
//! `wait_for_activity`. So the card says whether the program has it yet, is
//! still to receive it, or is not connected now, and offers to take the note
//! back for the in-app agent.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use lattice_core::project::EditorComment;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::Button,
    tokens::{SPACING_2, SPACING_3},
};

use super::rounds;

/// Send the note to the program of that name.
pub type OnSend = Rc<dyn Fn(String, &mut Window, &mut App)>;
/// Take the note back and ask the in-app agent about it.
pub type OnBack = Rc<dyn Fn(&mut Window, &mut App)>;

/// What `comment`'s card shows of programs: the request's state when it was
/// sent to one, else Send to <program> for each connected program; nothing
/// for a note that cannot be sent now. `key` tells the card's buttons from
/// another's.
pub fn program_request(
    comment: &EditorComment,
    key: usize,
    running: bool,
    send: OnSend,
    back: OnBack,
    cx: &App,
) -> Option<AnyElement> {
    if comment.resolved || running || comment.number == 0 {
        return None;
    }
    let palette = cx.palette().clone();
    if let Some(name) = rounds::requested_of(comment) {
        let received = comment
            .revision
            .as_ref()
            .is_some_and(|revision| revision.received.is_some());
        let (mark, tone, words) = if received {
            (
                Some(
                    Icon::CHECK
                        .element(px(11.), palette.success)
                        .into_any_element(),
                ),
                palette.success,
                t!("{name} received your note.", name = name),
            )
        } else if crate::shell::mcp_host::connected(name, cx) {
            // A still dot: the program may not check for hours.
            (
                Some(
                    div()
                        .flex_none()
                        .size(px(6.))
                        .rounded_full()
                        .bg(palette.text_secondary)
                        .into_any_element(),
                ),
                palette.text_secondary,
                t!("Sent. Waiting for {name} to receive it.", name = name),
            )
        } else {
            (
                None,
                palette.text_secondary,
                t!(
                    "Sent. {name} is not connected now, so it receives your note when it next connects and checks.",
                    name = name
                ),
            )
        };
        return Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(SPACING_3)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_role(TextRole::Caption, cx)
                        .text_color(tone)
                        .children(mark)
                        .child(words),
                )
                .child(
                    Button::new(
                        ("annotation-take-back", key),
                        t!("Send to the Agent instead"),
                    )
                    .compact()
                    .ghost()
                    .on_click(move |_, window, cx| back(window, cx)),
                )
                .into_any_element(),
        );
    }
    if !rounds::sendable(comment, &|_| false) {
        return None;
    }
    let programs = crate::shell::mcp_host::programs(cx);
    if programs.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_wrap()
            .gap(SPACING_2)
            .children(programs.into_iter().enumerate().map(|(index, program)| {
                let (send, name) = (send.clone(), program.clone());
                Button::new(
                    (
                        "annotation-send-program",
                        key.wrapping_mul(16).wrapping_add(index.min(15)),
                    ),
                    t!("Send to {name}", name = program),
                )
                .compact()
                .ghost()
                .on_click(move |_, window, cx| send(name.clone(), window, cx))
            }))
            .into_any_element(),
    )
}
