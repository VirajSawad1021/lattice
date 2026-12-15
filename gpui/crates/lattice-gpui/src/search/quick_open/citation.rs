//! Insert citation's command switch (`src/app/citation-picker.tsx`): the
//! picker starts on the citation Settings › Editor & builds chose, and Tab,
//! ⇧Tab or a press on one of the footer's commands switches it for this
//! citation only. The field's placeholder names the citation a pick writes.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, KeyBinding, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use lattice_i18n::t;
use lattice_settings::{CitationCommand, citation_label, cite_with};
use lattice_ui::{
    ActiveLattice as _, TextRole, TextRoleStyle as _, components::Keycap, tokens::RADIUS_PILL,
};

use super::QuickOpen;
use crate::settings::localized::sync_placeholder;

/// The card's key context while it is Insert citation.
pub(super) const KEY_CONTEXT: &str = "CitationPicker";

/// Tab and ⇧Tab unbound while Insert citation is open, so they reach the
/// card's own key handler: a one-line field passes Tab on, and the window's
/// Tab would move the keyboard out of the card.
pub fn key_bindings() -> [KeyBinding; 2] {
    [
        KeyBinding::new("tab", gpui::NoAction, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-tab", gpui::NoAction, Some(KEY_CONTEXT)),
    ]
}

/// The citations the picker offers, and the one a pick writes now.
pub(super) struct Citations {
    choices: Vec<(CitationCommand, String)>,
    at: usize,
}

impl Citations {
    /// Every citation Settings offers, starting on the one it chose.
    pub(super) fn new(cx: &gpui::App) -> Self {
        let (choices, at) = crate::settings::get(cx).citation_choices();
        Self { choices, at }
    }

    fn template(&self) -> &str {
        self.choices
            .get(self.at)
            .map_or("\\cite{key}", |(_, template)| template.as_str())
    }

    /// What the field says before anything is typed.
    pub(super) fn placeholder(&self) -> String {
        t!(
            "Insert {command}",
            command = citation_label(self.template())
        )
    }

    /// What a pick of `key` writes at the caret.
    pub(super) fn cite(&self, key: &str) -> String {
        cite_with(self.template(), key)
    }

    /// The next or the previous citation, round the ends.
    fn step(&mut self, by: isize) {
        let count = self.choices.len() as isize;
        if count > 0 {
            self.at = (self.at as isize + by).rem_euclid(count) as usize;
        }
    }
}

impl QuickOpen {
    /// Tab and ⇧Tab: write the next or the previous citation.
    pub(super) fn step_citation(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(citations) = &mut self.citation {
            citations.step(by);
            cx.notify();
        }
    }

    /// Insert citation's footer: Tab's keycap, then a chip per citation, the
    /// one a pick writes lit; the field's placeholder follows it.
    pub(super) fn citation_footer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let citations = self.citation.as_ref()?;
        sync_placeholder(&self.input, citations.placeholder(), window, cx);
        let palette = cx.palette().clone();
        let editor_font = cx.lattice().fonts.editor.clone();
        let chips = citations
            .choices
            .iter()
            .enumerate()
            .map(|(ix, (command, template))| {
                let current = ix == citations.at;
                let label = match command {
                    CitationCommand::Custom => t!("Custom").to_string(),
                    _ => template.replace(lattice_settings::CITATION_KEY, ""),
                };
                div()
                    .id(("citation-command", ix))
                    .flex_none()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(RADIUS_PILL)
                    .cursor_pointer()
                    .font_family(editor_font.clone())
                    .text_color(if current {
                        palette.text
                    } else {
                        palette.text_secondary
                    })
                    .when(current, |chip| chip.bg(palette.accent_soft))
                    .when(!current, |chip| chip.hover(|chip| chip.bg(palette.hover)))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(citations) = &mut this.citation {
                            citations.at = ix;
                            cx.notify();
                        }
                    }))
                    .child(label)
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(12.))
                .py(px(8.))
                .border_t_1()
                .border_color(palette.line)
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .whitespace_nowrap()
                        .child(Keycap::new("⇥"))
                        .child(t!("Switch command")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .min_w_0()
                        .overflow_hidden()
                        .children(chips),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lattice_settings::Settings;

    // Issue #1842: the picker can switch the command for one citation,
    // and Tab goes round every command Settings offers.
    #[test]
    fn tab_goes_round_every_citation_from_the_one_settings_chose() {
        let mut settings = Settings::default();
        settings.choose_citation_command(CitationCommand::Citep);
        let (choices, at) = settings.citation_choices();
        let mut citations = Citations { choices, at };
        assert_eq!(citations.cite("knuth1984"), "\\citep{knuth1984}");
        citations.step(1);
        assert_eq!(citations.cite("knuth1984"), "\\citet{knuth1984}");
        citations.step(1);
        citations.step(1);
        assert_eq!(citations.cite("knuth1984"), "\\cite{knuth1984}");
        citations.step(-1);
        assert_eq!(citations.cite("knuth1984"), "~\\cite{knuth1984}");
        assert_eq!(citations.placeholder(), "Insert ~\\cite{…}");
    }
}
