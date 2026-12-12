//! What `list_annotations` answers: the project's annotations, read from its
//! `.research/annotations.json`, the file both apps keep, so a project in a
//! background tab is listed as well as the one on screen.

use std::path::{Component, Path};

use lattice_core::project::{EditorComment, read_annotations};
use serde_json::{Value, json};

use super::tools::AnnotationFilter;
use crate::annotations::model::{self, Status};

/// The project's annotations that `status` keeps, in the order the file holds
/// them, limited to `path` when one is named. Citation reasons are not
/// annotations: they take no pin and are not listed.
pub fn listing(root: &Path, status: AnnotationFilter, path: Option<&str>) -> Result<Value, String> {
    let all = read_annotations(root)?;
    let wanted = |comment: &&EditorComment| {
        model::is_note(comment)
            && path.is_none_or(|path| comment.path == path)
            && match status {
                AnnotationFilter::Open => !comment.resolved,
                AnnotationFilter::Resolved => comment.resolved,
                AnnotationFilter::All => true,
            }
    };
    let notes: Vec<Value> = all
        .annotations
        .iter()
        .filter(wanted)
        .map(|comment| entry(root, comment))
        .collect();
    Ok(json!({ "count": notes.len(), "annotations": notes }))
}

pub(crate) fn state(status: Status) -> &'static str {
    match status {
        Status::Open => "open",
        Status::Proposed => "proposed",
        Status::Asked => "asked",
        Status::Answered => "answered",
        Status::Accepted => "accepted",
        Status::Rejected => "rejected",
        Status::Failed => "failed",
        Status::Resolved => "resolved",
    }
}

fn entry(root: &Path, comment: &EditorComment) -> Value {
    let mut value = json!({
        "id": comment.id,
        "number": comment.number,
        "path": comment.path,
        "line": line_of(root, comment),
        "quote": comment.quote,
        "note": model::note_text(comment),
        "intent": comment.intent,
        "status": state(Status::of(comment)),
        "resolved": comment.resolved,
        "author": comment.author_name,
        "createdAt": comment.created_at,
        "replies": comment.replies.iter().map(|reply| json!({
            "author": reply.author_name,
            "body": reply.body,
            "createdAt": reply.created_at,
        })).collect::<Vec<_>>(),
    });
    if let Some(pdf) = &comment.pdf {
        value["pdfPage"] = json!(pdf.page);
    }
    if let Some(revision) = &comment.revision {
        value["proposal"] = json!({
            "round": revision.round,
            "state": revision.state,
            "text": revision.text,
            "reason": revision.reason,
            "question": revision.question,
            "answer": revision.answer,
        });
    }
    value
}

/// The 1-based line the annotation's passage is on now, found again by its
/// quote and context the way the editor places its pin; `None` when the file
/// is gone, the passage is, or the stored path leaves the project.
fn line_of(root: &Path, comment: &EditorComment) -> Option<usize> {
    let relative = Path::new(&comment.path);
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let text = std::fs::read_to_string(root.join(relative)).ok()?;
    let start = model::anchor_of(&text, comment)?.start;
    Some(text[..start].bytes().filter(|byte| *byte == b'\n').count() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str, number: u32, path: &str, quote: &str, from: u32, resolved: bool) -> Value {
        json!({
            "id": id, "number": number, "path": path,
            "from": from, "to": from + quote.len() as u32,
            "quote": quote, "prefix": "", "suffix": "", "body": format!("note {number}"),
            "authorId": "a", "authorName": "Ada", "resolved": resolved,
            "replies": [{ "id": "r", "authorId": "b", "authorName": "Bo", "body": "ok", "createdAt": "t" }],
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
        })
    }

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.tex"), "one\ntwo\nthree words here\n").unwrap();
        std::fs::create_dir_all(dir.path().join(".research")).unwrap();
        let mut reason = comment("c3", 3, "main.tex", "one", 0, false);
        reason["citation"] = json!({ "key": "k", "role": "method" });
        std::fs::write(
            dir.path().join(".research/annotations.json"),
            json!({ "schemaVersion": 2, "annotations": [
                comment("c1", 1, "main.tex", "three words", 8, false),
                comment("c2", 2, "other.tex", "gone", 0, true),
                reason,
            ], "rounds": [] })
            .to_string(),
        )
        .unwrap();
        dir
    }

    #[test]
    fn open_annotations_carry_the_line_their_passage_is_on_and_their_replies() {
        let dir = project();
        let listed = listing(dir.path(), AnnotationFilter::Open, None).unwrap();
        assert_eq!(listed["count"], 1);
        let note = &listed["annotations"][0];
        assert_eq!(
            (note["id"].clone(), note["line"].clone()),
            (json!("c1"), json!(3))
        );
        assert_eq!(note["status"], "open");
        assert_eq!(note["replies"][0]["author"], "Bo");
    }

    #[test]
    fn the_filter_and_path_narrow_the_list_and_citation_reasons_are_never_listed() {
        let dir = project();
        let resolved = listing(dir.path(), AnnotationFilter::Resolved, None).unwrap();
        assert_eq!(resolved["annotations"][0]["id"], "c2");
        assert_eq!(resolved["annotations"][0]["line"], Value::Null);
        assert_eq!(
            listing(dir.path(), AnnotationFilter::All, None).unwrap()["count"],
            2
        );
        assert_eq!(
            listing(dir.path(), AnnotationFilter::All, Some("other.tex")).unwrap()["count"],
            1
        );
    }

    #[test]
    fn a_project_without_annotations_lists_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            listing(dir.path(), AnnotationFilter::All, None).unwrap()["count"],
            0
        );
    }
}
