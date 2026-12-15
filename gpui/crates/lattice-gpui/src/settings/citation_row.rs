//! Settings › Editor & builds › Citation command
//! (`citation-command-settings.tsx`): the citation ⌘⇧K's picker starts on
//! and Papers' Cite writes, and the writer's own template under it while
//! Custom is chosen. A template that cannot say where the key goes is
//! flagged under its field, and Insert citation writes `\cite` until it can.

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, ParentElement as _, Styled as _,
    Window, div, px,
};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_i18n::t;
use lattice_settings::{CITATION_KEY, Choice as _, CitationCommand, citation_label};
use lattice_ui::components::Field;

use super::{
    controls::{self, Level, PageWidth, Row},
    dialog::SettingsDialog,
    editor_pane::row,
};

pub(super) fn rows(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> Vec<AnyElement> {
    let settings = super::get(cx);
    let chosen = settings.citation_command;
    let usable = lattice_settings::usable_citation_template(&settings.citation_template);
    let options = CitationCommand::ALL
        .iter()
        .map(|command| {
            let label = match command.template() {
                Some(template) => citation_label(template),
                None => t!("Custom…").to_string(),
            };
            (*command, label.into())
        })
        .collect();
    let select = controls::select("citation-command", options, chosen, |command, _, cx| {
        super::update(cx, |settings| settings.choose_citation_command(command))
    });
    let mut rows = vec![row(
        dialog,
        Row::new("citation-command", t!("Citation command"))
            .description(
                t!("What Insert citation writes. Press Tab in its picker to switch for one citation."),
                cx,
            )
            .control(select),
        width,
        cx,
    )];
    if chosen == CitationCommand::Custom {
        let field = dialog
            .pages
            .citation_template
            .get_or_insert_with(|| template_field(window, cx))
            .clone();
        let template = Row::new("citation-template", t!("Citation template"))
            .control(div().w(controls::CONTROL_WIDTH).child(Field::new(&field)));
        let template = if usable {
            template.description(
                t!(
                    "Write {placeholder} where the citation key goes.",
                    placeholder = CITATION_KEY
                ),
                cx,
            )
        } else {
            template.description_element(div().mt(px(2.)).child(controls::inline_message(
                Level::Warning,
                t!(
                    "Write {placeholder} on one line where the citation key goes. Until then, Insert citation writes {fallback}.",
                    placeholder = CITATION_KEY,
                    fallback = "\\cite{…}"
                ),
                cx,
            )))
        };
        rows.push(row(dialog, template, width, cx));
    }
    rows
}

/// The template field, made the first time Custom shows it: what is typed is
/// saved as it is typed, and a template changed elsewhere (the settings
/// file, another window, Custom chosen again) shows while the field is not
/// being typed in.
fn template_field(window: &mut Window, cx: &mut Context<SettingsDialog>) -> Entity<InputState> {
    let template = super::get(cx).citation_template.clone();
    let field = cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder("\\autocite{key}");
        state.set_value(template, window, cx);
        state
    });
    cx.subscribe(&field, |_, field, event: &InputEvent, cx| {
        if let InputEvent::Change = event {
            let template = field.read(cx).value().to_string();
            super::update(cx, |settings| settings.citation_template = template);
        }
    })
    .detach();
    let weak = field.downgrade();
    cx.observe_global_in::<super::AppSettings>(window, move |_, window, cx| {
        let Some(field) = weak.upgrade() else {
            return;
        };
        let template = super::get(cx).citation_template.clone();
        if field.read(cx).value().to_string() != template
            && !field.read(cx).focus_handle(cx).is_focused(window)
        {
            field.update(cx, |input, cx| input.set_value(template, window, cx));
        }
    })
    .detach();
    field
}
