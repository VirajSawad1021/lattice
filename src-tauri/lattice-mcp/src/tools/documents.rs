//! What `read_document` and `read_selection` answer: the file in front in the
//! project on screen, its kind and surface, the editor's text and caret, and
//! the selection from whichever surface owns it.

use serde_json::{Map, Value, json};

use super::{Answer, Survey, Target, World, is_text, kind_of, live};

/// The file in front in the project on screen.
pub(super) fn front_file(survey: &Survey) -> Option<String> {
    survey
        .context
        .get("activeFile")
        .and_then(Value::as_str)
        .filter(|file| !file.is_empty())
        .map(str::to_string)
        .or_else(|| survey.document.as_ref().map(|document| document.path.clone()))
}

/// The fields `read_document` and `read_selection` share: the project, the
/// file in front and its kind, the surface, and what only some kinds have.
pub(super) fn front(
    target: Target<'_>, survey: &Survey,
) -> Result<(Map<String, Value>, Option<String>), String> {
    let path =
        front_file(survey).ok_or_else(|| "No document is open in front in Lattice.".to_string())?;
    let paper = survey.context.get("activePaper").is_some_and(|paper| !paper.is_null());
    let kind = kind_of(&path, paper);
    let mut out = Map::new();
    out.insert("project".into(), json!(target.project.name));
    out.insert("path".into(), json!(path));
    out.insert("kind".into(), json!(kind));
    out.insert(
        "surface".into(),
        survey.context.get("activeSurface").cloned().unwrap_or_else(|| json!("editor")),
    );
    if let Some(sheet) = survey.sheet.clone().filter(|_| kind == "sheet") {
        out.insert("sheet".into(), sheet);
    }
    if let Some(entry) = survey.bib_entry.clone().filter(|_| kind == "bib") {
        out.insert("bibEntry".into(), json!(entry));
    }
    Ok((out, Some(path)))
}

pub(super) fn read_document(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (target, survey) = live(world, arguments)?;
    let (mut out, path) = front(target, survey)?;
    let kind = out["kind"].as_str().unwrap_or("text").to_string();
    if let Some(document) = survey
        .document
        .as_ref()
        .filter(|document| Some(&document.path) == path.as_ref() && is_text(&kind))
    {
        out.insert("text".into(), json!(document.text));
        out.insert("caret".into(), json!({ "line": document.caret.0, "column": document.caret.1 }));
    }
    if let Some(pages) = survey.context.get("pdfPageCount").filter(|pages| !pages.is_null()) {
        out.insert("pdf".into(), json!({ "page": survey.context["pdfPage"], "pageCount": pages }));
    }
    for (key, field) in [("presentation", "presentation"), ("paper", "activePaper")] {
        if let Some(value) = survey.context.get(field).filter(|value| !value.is_null()) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(view) = survey.context.get("paperView").filter(|_| out.contains_key("paper")) {
        out.insert("paperView".into(), view.clone());
    }
    Ok(Answer::Value(Value::Object(out)))
}

pub(super) fn read_selection(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (target, survey) = live(world, arguments)?;
    let (mut out, _) = front(target, survey)?;
    let context = &survey.context;
    // The window's shared selection names its owner; before the window has
    // reported one, the editor's own is what there is.
    let from_context = context.get("selectionSource").and_then(Value::as_str).map(|source| {
        (
            source.to_string(),
            context["selection"].as_str().unwrap_or_default().to_string(),
            context["selectionLength"].as_u64().map(|length| length as usize),
            context.get("selectionLines").filter(|lines| !lines.is_null()).cloned(),
        )
    });
    let (source, text, length, lines) = match from_context {
        Some(found) => found,
        None => match &survey.selection {
            Some(selection) => (
                "editor".to_string(),
                selection.text.clone(),
                Some(selection.length),
                Some(json!({ "start": selection.lines.0, "end": selection.lines.1 })),
            ),
            None => (String::new(), String::new(), None, None),
        },
    };
    out.insert("source".into(), if source.is_empty() { Value::Null } else { json!(source) });
    out.insert("length".into(), json!(length.unwrap_or_else(|| text.chars().count())));
    out.insert("text".into(), json!(text));
    out.insert("lines".into(), lines.unwrap_or(Value::Null));
    if let Some(pdf) = context.get("selectionPdfDocument").filter(|pdf| !pdf.is_null()) {
        out.insert("pdfDocument".into(), pdf.clone());
    }
    Ok(Answer::Value(Value::Object(out)))
}
