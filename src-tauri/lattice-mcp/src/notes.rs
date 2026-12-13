//! What the annotation list's rules need and no window does: an annotation's
//! status, the intents a note may carry, and finding its passage again.
//!
//! The native app's `annotations::model` draws these with localized words, so
//! the words stay there; the judgments live here so the MCP host (`list_annotations`,
//! the discussion tools) and both apps read them the same way.

use lattice_core::project::{AnnotationRevision, EditorComment};

/// How many characters of context a note keeps on either side of its quote.
pub const CONTEXT: usize = 32;

/// The words an annotation's intent is stored as, which a note asks of the
/// agent (`ANNOTATION_INTENTS`).
pub const INTENTS: [&str; 5] = ["rewrite", "shorten", "clarify", "cite", "fix"];

/// Whether `key` is one of the stored intents.
pub fn is_intent(key: &str) -> bool {
    INTENTS.contains(&key)
}

/// Where an annotation stands, as its card and pin show it
/// (`annotationStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    Proposed,
    Asked,
    /// The writer answered the agent's question, which now waits on the
    /// agent: an outside agent's until it asks or proposes again, the in-app
    /// one's until the revision that reads the answer lands.
    Answered,
    Accepted,
    Rejected,
    Failed,
    Resolved,
}

impl Status {
    pub fn of(comment: &EditorComment) -> Self {
        let revision = comment.revision.as_ref();
        let state = revision.map(|revision| revision.state.as_str());
        if state == Some("accepted") {
            return Status::Accepted;
        }
        if comment.resolved {
            return Status::Resolved;
        }
        match state {
            Some("proposed") => Status::Proposed,
            Some("asked") if revision.is_some_and(answered) => Status::Answered,
            Some("asked") => Status::Asked,
            Some("rejected") => Status::Rejected,
            Some("failed") => Status::Failed,
            _ => Status::Open,
        }
    }

    /// The word the MCP tools and the annotations file's readers use.
    pub fn key(self) -> &'static str {
        match self {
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
}

/// Whether `revision` is the agent's question with the writer's answer to it.
pub fn answered(revision: &AnnotationRevision) -> bool {
    revision.state == "asked"
        && revision.answer.as_deref().is_some_and(|answer| !answer.trim().is_empty())
}

/// A local annotation, as opposed to an Overleaf thread or a citation reason:
/// it takes a pin.
pub fn is_note(comment: &EditorComment) -> bool {
    comment.citation.is_none()
}

/// What a card says of a note: its words, else the intent it asks for
/// (`annotationNote`), worded by `intent_label`, which each app localizes.
pub fn note_text(comment: &EditorComment, intent_label: impl Fn(&str) -> Option<String>) -> String {
    if !comment.body.is_empty() {
        return comment.body.clone();
    }
    comment
        .intent
        .as_deref()
        .filter(|key| is_intent(key))
        .and_then(intent_label)
        .unwrap_or_default()
}

/// A text's UTF-16 and byte offsets, converted both ways.
pub struct Utf16<'a> {
    text: &'a str,
}

impl<'a> Utf16<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text }
    }

    /// The byte offset of UTF-16 offset `units`, or `None` past the end or
    /// inside a surrogate pair.
    pub fn to_byte(&self, units: usize) -> Option<usize> {
        let mut counted = 0;
        for (byte, ch) in self.text.char_indices() {
            if counted == units {
                return Some(byte);
            }
            counted += ch.len_utf16();
            if counted > units {
                return None;
            }
        }
        (counted == units).then_some(self.text.len())
    }

    /// The UTF-16 offset of byte `byte` (clamped to a character boundary
    /// before it).
    pub fn to_units(&self, byte: usize) -> usize {
        let mut byte = byte.min(self.text.len());
        while !self.text.is_char_boundary(byte) {
            byte -= 1;
        }
        self.text[..byte].encode_utf16().count()
    }
}

/// The span of `text` a note quotes, as byte offsets, found again
/// (`resolveCommentAnchor`): at its stored offsets when the quote is still
/// there; else by its quote with the context around it, when that occurs
/// once; else by its quote alone, when that occurs once. A quote that
/// repeats without its context cannot be placed safely, so it is not.
pub fn resolve_anchor(
    text: &str, from: u32, to: u32, quote: &str, prefix: &str, suffix: &str,
) -> Option<std::ops::Range<usize>> {
    let units = Utf16::new(text);
    if to > from
        && let (Some(start), Some(end)) = (units.to_byte(from as usize), units.to_byte(to as usize))
        && text.get(start..end) == Some(quote)
    {
        return Some(start..end);
    }
    if quote.is_empty() {
        return None;
    }
    if !prefix.is_empty() || !suffix.is_empty() {
        let needle = format!("{prefix}{quote}{suffix}");
        if let Some(at) = text.find(&needle) {
            if occurs_after(text, &needle, at) {
                return None;
            }
            let start = at + prefix.len();
            return Some(start..start + quote.len());
        }
    }
    let at = text.find(quote)?;
    // Without its context, a repeated quote could land on unrelated text.
    if occurs_after(text, quote, at) {
        return None;
    }
    Some(at..at + quote.len())
}

/// Whether `needle` occurs again in `text` after its occurrence at byte `at`
/// (`indexOf(needle, at + 1)`).
fn occurs_after(text: &str, needle: &str, at: usize) -> bool {
    let step = text[at..].chars().next().map_or(1, char::len_utf8);
    text[at + step..].contains(needle)
}

/// A comment's span in `text`, found again.
pub fn anchor_of(text: &str, comment: &EditorComment) -> Option<std::ops::Range<usize>> {
    // A citation reason is placed nowhere by its quote: the panel lists only
    // those whose cite is gone, and its stale context could name some other
    // cite (`annotationAnchor`).
    if comment.citation.is_some() {
        return None;
    }
    resolve_anchor(text, comment.from, comment.to, &comment.quote, &comment.prefix, &comment.suffix)
}

/// The `CONTEXT` characters before byte `start` and after byte `end`.
pub fn context(text: &str, start: usize, end: usize) -> (String, String) {
    let prefix: String = {
        let before: Vec<char> = text[..start].chars().rev().take(CONTEXT).collect();
        before.into_iter().rev().collect()
    };
    let suffix: String = text[end..].chars().take(CONTEXT).collect();
    (prefix, suffix)
}
