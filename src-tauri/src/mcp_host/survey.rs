//! A window's answer to the host's `state` request, as a [`Survey`]: what the
//! page shows of the project on screen. The page builds it from the same
//! context it computes for the panel's Agent (`src/app/use-mcp-host-page.ts`),
//! so an outside agent reads what the Agent reads.

use lattice_mcp::{
    tools::kind_of,
    world::{Build, BuildState, Diagnostic, Document, OpenDocument, Pdf, Selection, Survey},
};
use serde_json::Value;

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn number(value: &Value, key: &str) -> Option<u64> {
    value.get(key)?.as_u64()
}

/// The folder of the project the page shows, when it shows one.
pub(super) fn root_of(answer: &Value) -> Option<String> {
    text(answer, "root").filter(|root| !root.is_empty())
}

pub(super) fn survey(answer: &Value) -> Survey {
    let document = answer.get("document").and_then(|document| {
        Some(Document {
            path: text(document, "path")?,
            text: text(document, "text")?,
            caret: (
                number(document, "line").unwrap_or(1).max(1) as u32,
                number(document, "column").unwrap_or(0) as u32,
            ),
        })
    });
    let selection = answer.get("selection").and_then(|selection| {
        let selected = text(selection, "text").filter(|text| !text.is_empty())?;
        let first = number(selection, "startLine").unwrap_or(1).max(1) as u32;
        Some(Selection {
            length: number(selection, "length")
                .map_or_else(|| selected.chars().count(), |length| length as usize),
            text: selected,
            lines: (
                first,
                number(selection, "endLine").unwrap_or(first as u64).max(first as u64) as u32,
            ),
        })
    });
    let build = answer.get("build").map(|build| Build {
        state: match build.get("state").and_then(Value::as_str) {
            Some("running") => BuildState::Running,
            Some("succeeded") => BuildState::Succeeded,
            Some("failed") => BuildState::Failed,
            _ => BuildState::Idle,
        },
        root_document: text(build, "rootDocument"),
        diagnostics: build
            .get("diagnostics")
            .and_then(Value::as_array)
            .map(|all| {
                all.iter()
                    .filter_map(|diagnostic| {
                        Some(Diagnostic {
                            file: text(diagnostic, "file"),
                            line: number(diagnostic, "line").map(|line| line as u32),
                            severity: match diagnostic.get("severity").and_then(Value::as_str) {
                                Some("error") => "error",
                                Some("warning") => "warning",
                                _ => "info",
                            },
                            message: text(diagnostic, "message")?,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    });
    let pdf = answer.get("pdf").and_then(|pdf| {
        let count = number(pdf, "pageCount")? as usize;
        (count > 0).then(|| Pdf {
            page: (number(pdf, "page").unwrap_or(1).max(1) as usize).min(count),
            page_count: count,
        })
    });
    let documents = answer
        .get("documents")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|open| {
                    let path = text(open, "path")?;
                    let paper = open.get("paper").and_then(Value::as_bool).unwrap_or(false);
                    Some(OpenDocument {
                        front: open.get("front").and_then(Value::as_bool).unwrap_or(false),
                        kind: if paper { "paper" } else { kind_of(&path, false) },
                        path,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Survey {
        document,
        selection,
        build,
        pdf,
        context: answer.get("context").cloned().unwrap_or(Value::Null),
        sheet: answer.get("sheet").filter(|sheet| !sheet.is_null()).cloned(),
        bib_entry: text(answer, "bibEntry"),
        documents,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_page_answer_becomes_what_read_document_and_the_rest_read() {
        let answer = json!({
            "root": "/work/paper",
            "document": { "path": "main.tex", "text": "unsaved \\section{A}", "line": 3, "column": 4 },
            "selection": { "text": "A", "length": 1, "startLine": 3, "endLine": 3 },
            "build": {
                "state": "failed",
                "rootDocument": "main.tex",
                "diagnostics": [{ "file": "main.tex", "line": 9, "severity": "error", "message": "Undefined control sequence." }],
            },
            "pdf": { "page": 7, "pageCount": 5 },
            "context": { "activeFile": "main.tex", "activeSurface": "editor" },
            "documents": [
                { "path": "main.tex", "front": true },
                { "path": "figs/board.excalidraw", "front": false },
                { "path": "arxiv/2401.00001", "front": false, "paper": true },
            ],
        });
        assert_eq!(root_of(&answer).as_deref(), Some("/work/paper"));
        let survey = survey(&answer);
        let document = survey.document.unwrap();
        assert_eq!(
            (document.path.as_str(), document.text.as_str()),
            ("main.tex", "unsaved \\section{A}")
        );
        assert_eq!(document.caret, (3, 4));
        assert_eq!(survey.selection.unwrap().lines, (3, 3));
        let build = survey.build.unwrap();
        assert_eq!(build.state, BuildState::Failed);
        assert_eq!(build.diagnostics[0].severity, "error");
        // A page past the last is the last.
        assert_eq!(survey.pdf, Some(Pdf { page: 5, page_count: 5 }));
        let kinds: Vec<&str> = survey.documents.iter().map(|open| open.kind).collect();
        assert_eq!(kinds, ["latex", "board", "paper"]);
        assert!(survey.documents[0].front);
        assert_eq!(survey.context["activeFile"], "main.tex");
    }

    #[test]
    fn an_empty_answer_is_a_project_with_nothing_open() {
        let survey = survey(&json!({ "root": "/work/paper" }));
        assert!(survey.document.is_none() && survey.build.is_none() && survey.pdf.is_none());
        assert!(survey.documents.is_empty() && survey.context.is_null());
        assert_eq!(root_of(&json!({ "root": "" })), None);
    }
}
