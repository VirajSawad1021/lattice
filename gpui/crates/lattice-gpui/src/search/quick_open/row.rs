//! Quick open's rows: one file, symbol, line or recent project, drawn with
//! the query's characters marked.

use std::ops::Range;

use lattice_i18n::t;

use gpui::{
    AnyElement, App, Context, HighlightStyle, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, StyledText,
    UnderlineStyle, div, prelude::FluentBuilder as _, px,
};
use lattice_ui::{
    ActiveLattice as _, GlyphKind, Icon, TextRole, TextRoleStyle as _,
    fluid_hover::FluidHover,
    icons::{ICON, file_glyph},
    tokens::FONT_WEIGHT_SEMIBOLD,
};

use super::{QuickOpen, ROW_RADIUS, query::matched_query};
use crate::{
    search::{
        insert_pickers::{MISSING_OPACITY, project_badge},
        ranking::match_ranges,
    },
    welcome::parent_folder_label,
};

/// One row.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    File {
        path: String,
        group: Option<&'static str>,
        line: Option<u32>,
        current: bool,
    },
    Symbol {
        ix: usize,
    },
    Line(u32),
    /// The recent project finder's row: a project, by its place in the list.
    Project {
        ix: usize,
    },
}

impl QuickOpen {
    pub(super) fn render_row(
        &self,
        ix: usize,
        row: &Row,
        hover: &FluidHover,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let active = ix == self.active;
        let ink = if active {
            palette.text
        } else {
            palette.text_secondary
        };
        let query = if self.picker.is_some() {
            self.query.as_str()
        } else {
            matched_query(&self.query)
        };
        let mut muted = false;
        let (icon, name, folder, tag): (
            AnyElement,
            AnyElement,
            Option<String>,
            Option<AnyElement>,
        ) = match row {
            Row::File {
                path,
                line,
                current,
                ..
            } => {
                let (folder, file) = match path.rsplit_once('/') {
                    Some((folder, file)) => (Some(folder.to_string()), file.to_string()),
                    None => (None, path.clone()),
                };
                (
                    file_glyph(GlyphKind::for_name(&file), ICON, &palette),
                    marked(file, query, cx),
                    folder,
                    match line {
                        Some(line) => Some(format!(":{line}")),
                        None => current.then(|| t!("Current").to_string()),
                    }
                    .map(|tag| div().child(tag).into_any_element()),
                )
            }
            Row::Symbol { ix } => {
                let symbol = self
                    .symbols
                    .as_ref()
                    .and_then(|symbols| symbols.get(*ix))
                    .cloned();
                let (label, detail) = symbol
                    .map(|symbol| (symbol.label, symbol.detail))
                    .unwrap_or_default();
                (
                    Icon::HASH.element(ICON, ink).into_any_element(),
                    marked(label, query, cx),
                    Some(detail),
                    None,
                )
            }
            Row::Line(line) => (
                Icon::TEXT_CURSOR_INPUT
                    .element(ICON, ink)
                    .into_any_element(),
                div()
                    .text_color(palette.text)
                    .child(t!("Go to line {0}", line))
                    .into_any_element(),
                self.source.line_target.clone(),
                None,
            ),
            Row::Project { ix } => {
                let project = self.projects.get(*ix).cloned().unwrap_or_default();
                muted = project.missing;
                let icon = if project.overleaf {
                    Icon::CLOUD
                } else {
                    Icon::FOLDER
                };
                (
                    icon.element(ICON, ink).into_any_element(),
                    marked(project.name.clone(), query, cx),
                    Some(parent_folder_label(&project.path)),
                    project_badge(&project).map(|badge| badge.into_any_element()),
                )
            }
        };
        // A missing project's row reads as gone: its glyph, name and
        // folder at 55%, its badge as it is.
        let dim = if muted { MISSING_OPACITY } else { 1. };
        div()
            .id(("quick-open-row", ix))
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(32.))
            .px(px(10.))
            .py(px(6.))
            .min_w_0()
            .overflow_hidden()
            .cursor_pointer()
            .text_role(TextRole::Body, cx)
            // The current row's own wash, shown while the gliding fill is
            // elsewhere or gone, as the palette's.
            .when(active && !hover.is_lit(ix, cx), |row| {
                row.rounded(px(ROW_RADIUS)).bg(palette.accent_soft)
            })
            .on_click(cx.listener(move |this, _, window, cx| this.select(ix, window, cx)))
            .child(div().flex_none().flex().opacity(dim).child(icon))
            .child(
                div()
                    .flex_none()
                    .max_w(gpui::relative(0.7))
                    .min_w_0()
                    .truncate()
                    .opacity(dim)
                    .child(name),
            )
            .children(folder.filter(|folder| !folder.is_empty()).map(|folder| {
                div()
                    .opacity(dim)
                    .min_w_0()
                    .truncate()
                    .text_role(TextRole::Caption, cx)
                    .text_color(palette.text_secondary)
                    .child(folder)
            }))
            .children(tag.map(|tag| {
                div()
                    .ml_auto()
                    .flex_none()
                    .pl(px(8.))
                    .text_role(TextRole::Caption, cx)
                    .text_color(palette.text_secondary)
                    .child(tag)
            }))
            .into_any_element()
    }
}

/// `text` with the query's characters marked: semibold on an accent
/// underline, the rest of the text a step quieter, so the match is what
/// reads.
fn marked(text: String, query: &str, cx: &App) -> AnyElement {
    let palette = cx.palette();
    let ranges: Vec<Range<usize>> = match_ranges(&text, query);
    if ranges.is_empty() {
        return div()
            .text_color(palette.text)
            .child(text)
            .into_any_element();
    }
    let mark = HighlightStyle {
        color: Some(palette.text),
        font_weight: Some(FONT_WEIGHT_SEMIBOLD),
        underline: Some(UnderlineStyle {
            thickness: px(1.5),
            color: Some(palette.accent.opacity(0.55)),
            wavy: false,
        }),
        ..Default::default()
    };
    let highlights = ranges
        .into_iter()
        .map(|range| (range, mark))
        .collect::<Vec<_>>();
    div()
        .text_color(palette.text_secondary)
        .child(StyledText::new(SharedString::from(text)).with_highlights(highlights))
        .into_any_element()
}
