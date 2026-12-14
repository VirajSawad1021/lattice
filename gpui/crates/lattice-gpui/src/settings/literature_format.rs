//! Settings › Integrations › Literature services › BibTeX entries
//! (`citation-format-settings.tsx`): which optional fields a written entry
//! keeps and how author names are ordered. Saved by lattice-core
//! (`citation_format`) beside the app's other settings, so both apps and the
//! agent write entries the same way.

use gpui::{AnyElement, Context, Entity, SharedString};
use lattice_core::citation_format::{CitationFormat, FieldPreset, KEEPABLE_FIELDS, NameOrder};
use lattice_i18n::t;

use super::{
    controls::{self, PageWidth, Row, Wrap},
    literature_pane::LiteraturePane,
};

/// The group's rows. `pane` is told of each change, which it saves.
pub fn group(
    pane: &Entity<LiteraturePane>,
    format: &CitationFormat,
    marks: &controls::Marks,
    width: PageWidth,
    cx: &mut Context<LiteraturePane>,
) -> AnyElement {
    let hint: SharedString = match format.preset {
        FieldPreset::Full => t!("Keeps every field the source gives."),
        FieldPreset::Common => {
            t!("Keeps volume, issue, pages and DOI. Drops the URL and arXiv fields.")
        }
        FieldPreset::Minimal => t!("Keeps authors, title, year and venue only."),
        FieldPreset::Custom => t!("Keeps the fields you tick."),
    }
    .into();
    let description = format!(
        "{hint} {}",
        t!("Applies to an entry when it is written. A preprint always keeps its arXiv id.")
    );
    let preset_row = {
        let pane = pane.clone();
        let current = format.clone();
        Row::new("literature-format-preset", t!("Fields to keep"))
            .description(description, cx)
            .control(controls::select(
                "literature-format-preset",
                vec![
                    (FieldPreset::Full, t!("Everything").into()),
                    (FieldPreset::Common, t!("Common").into()),
                    (FieldPreset::Minimal, t!("Minimal").into()),
                    (FieldPreset::Custom, t!("Custom").into()),
                ],
                format.preset,
                move |preset, _, cx| {
                    let next = CitationFormat {
                        preset,
                        ..current.clone()
                    };
                    pane.update(cx, |pane, cx| pane.set_format(next, cx));
                },
            ))
            .wrap(Wrap::Never)
    };
    let mut rows = vec![marks.row(preset_row, width, cx)];
    if format.preset == FieldPreset::Custom {
        for field in KEEPABLE_FIELDS {
            let pane = pane.clone();
            let current = format.clone();
            rows.push(
                marks.row(
                    Row::new(row_id(field), field_name(field))
                        .control(controls::switch(
                            row_id(field),
                            format.custom_fields.iter().any(|kept| kept == field),
                            false,
                            move |on, _, cx| {
                                let mut next = current.clone();
                                next.custom_fields.retain(|kept| kept != field);
                                if on {
                                    next.custom_fields.push(field.to_string());
                                }
                                pane.update(cx, |pane, cx| pane.set_format(next, cx));
                            },
                        ))
                        .wrap(Wrap::Never),
                    width,
                    cx,
                ),
            );
        }
    }
    let names_row = {
        let pane = pane.clone();
        let current = format.clone();
        Row::new("literature-format-names", t!("Author names"))
            .description(
                t!("Written as “Last, First” or “First Last”. An entry’s key is never changed."),
                cx,
            )
            .control(controls::select(
                "literature-format-names",
                vec![
                    (NameOrder::LastFirst, t!("Last, First").into()),
                    (NameOrder::FirstLast, t!("First Last").into()),
                    (NameOrder::AsWritten, t!("As given").into()),
                ],
                format.name_order,
                move |name_order, _, cx| {
                    let next = CitationFormat {
                        name_order,
                        ..current.clone()
                    };
                    pane.update(cx, |pane, cx| pane.set_format(next, cx));
                },
            ))
            .wrap(Wrap::Never)
    };
    rows.push(marks.row(names_row, width, cx));
    controls::group(Some(t!("BibTeX entries").into()), rows, cx)
}

/// A row id per field; ids are `'static`, so they come from the fixed list.
fn row_id(field: &str) -> &'static str {
    match field {
        "volume" => "literature-format-volume",
        "number" => "literature-format-number",
        "pages" => "literature-format-pages",
        "doi" => "literature-format-doi",
        "url" => "literature-format-url",
        "arxiv" => "literature-format-arxiv",
        "publisher" => "literature-format-publisher",
        "editor" => "literature-format-editor",
        "series" => "literature-format-series",
        "address" => "literature-format-address",
        "month" => "literature-format-month",
        _ => "literature-format-note",
    }
}

fn field_name(field: &str) -> SharedString {
    match field {
        "volume" => t!("Volume"),
        "number" => t!("Issue number"),
        "pages" => t!("Pages"),
        "doi" => t!("DOI"),
        "url" => t!("URL"),
        "arxiv" => t!("arXiv id"),
        "publisher" => t!("Publisher"),
        "editor" => t!("Editor"),
        "series" => t!("Series"),
        "address" => t!("Address"),
        "month" => t!("Month"),
        _ => t!("Note"),
    }
    .into()
}
