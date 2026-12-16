//! How an outside agent talks with the writer in the annotations: `comment`
//! leaves a numbered note on a passage, `reply` answers on a note's thread,
//! `ask` and `propose` put a question or a replacement for the passage on a
//! note for the writer's decision, and `wait_for_activity` hands back what the
//! writer did about them.
//!
//! These tools change only the project's annotation list, which the app's
//! store keeps in `.research/annotations.json`, the one writer of that file;
//! none writes a project file. A proposal is the writer's to accept, and the
//! accepted text lands through the editor as any accepted proposal does, so
//! it is one undo step and one entry in History. An Overleaf-linked project's
//! notes stay on this computer: nothing here posts to Overleaf.
//!
//! What this file holds is what needs no window: the arguments each tool
//! takes, where a note's passage is in its file, whose annotations an agent
//! follows, and what counts as activity on them.

use std::ops::Range;

use lattice_core::project::EditorComment;
use serde_json::{Value, json};

use super::notes;
use super::tools::{Action, Answer, Effect, project_arg, string_arg};
use super::world::World;

/// The longest note, reply, question or reason, in characters.
const MAX_TEXT_CHARS: usize = 20_000;

/// The longest a `wait_for_activity` holds a call: the host answers a request
/// that takes longer than three minutes with a timeout.
pub const MAX_WAIT_SECONDS: u64 = 120;
const DEFAULT_WAIT_SECONDS: u64 = 60;

/// Where a comment's passage is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The `occurrence`th (1-based) appearance of `text` in the file.
    Quote { text: String, occurrence: usize },
    /// The 1-based line, without its leading and trailing blanks.
    Line(u32),
}

/// The id an annotation's author field holds for an outside agent called
/// `name`: it is never the writer's.
pub fn agent_id(name: &str) -> String {
    format!("mcp:{name}")
}

/// The bytes of `text` that `place` names; why not, when it names none.
pub fn locate(text: &str, place: &Place) -> Result<Range<usize>, String> {
    let range = match place {
        Place::Quote { text: quote, occurrence } => {
            let mut from = 0;
            let mut found = None;
            for _ in 0..*occurrence {
                let at = text[from..].find(quote.as_str()).ok_or_else(|| {
                    format!("The text {quote:?} does not occur {occurrence} time(s) in the file.")
                })?;
                found = Some(from + at);
                from += at + quote.len().max(1);
            }
            let start = found.ok_or("The occurrence must be 1 or more.")?;
            start..start + quote.len()
        }
        Place::Line(line) => {
            let mut start = 0;
            for _ in 1..*line {
                start += text[start..]
                    .find('\n')
                    .map(|newline| newline + 1)
                    .ok_or_else(|| format!("The file has no line {line}."))?;
            }
            let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
            let content = &text[start..end];
            let lead = content.len() - content.trim_start().len();
            start + lead..start + lead + content.trim().len()
        }
    };
    if text[range.clone()].trim().is_empty() {
        return Err("The passage is blank, so there is nothing to attach a note to.".into());
    }
    Ok(range)
}

fn text_arg(arguments: &Value, key: &str, tool: &str) -> Result<String, String> {
    let text = string_arg(arguments, key, tool)?.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!("{tool} needs `{key}` of between 1 and {MAX_TEXT_CHARS} characters."));
    }
    Ok(text.to_string())
}

fn id_arg(arguments: &Value, tool: &str) -> Result<String, String> {
    Ok(string_arg(arguments, "id", tool)?.trim().to_string())
}

pub(super) fn comment(world: &World, arguments: &Value) -> Result<Answer, String> {
    let path = string_arg(arguments, "path", "comment")?;
    let note = text_arg(arguments, "note", "comment")?;
    let place = match (arguments.get("quote"), arguments.get("line")) {
        (Some(quote), None) => {
            let quote = quote
                .as_str()
                .filter(|quote| !quote.trim().is_empty())
                .ok_or("comment's `quote` must be the text of the passage.")?;
            let occurrence = match arguments.get("occurrence") {
                None => 1,
                Some(value) => value
                    .as_u64()
                    .filter(|occurrence| *occurrence >= 1)
                    .and_then(|occurrence| usize::try_from(occurrence).ok())
                    .ok_or("comment's `occurrence` must be a positive integer.")?,
            };
            Place::Quote { text: quote.to_string(), occurrence }
        }
        (None, Some(line)) => Place::Line(
            line.as_u64()
                .filter(|line| *line >= 1)
                .and_then(|line| u32::try_from(line).ok())
                .ok_or("comment's `line` must be a positive integer.")?,
        ),
        _ => return Err("comment needs the passage: either `quote` or `line`.".into()),
    };
    let intent = match arguments.get("intent") {
        None | Some(Value::Null) => None,
        Some(Value::String(key)) if notes::is_intent(key) => Some(key.clone()),
        Some(Value::String(key)) => {
            return Err(format!(
                "comment's `intent` is rewrite, shorten, clarify, cite or fix, not {key}."
            ));
        }
        Some(_) => return Err("comment's `intent` must be a string.".into()),
    };
    let target = world.resolve(project_arg(arguments))?;
    // The note lives in the app's own `.research` list, never in the file it
    // is on, so that file is only read: it must be a file of this project
    // that is not under `.research`, whatever the spelling of the folder.
    let relative = path.replace('\\', "/");
    let resolved = lattice_core::project::safe_path(&target.project.root, &relative)?;
    if !resolved.is_file() {
        return Err(format!("{path} is not a file of the project."));
    }
    if names_research(&target.project.root, &relative) {
        return Err("Annotations are not made on files under .research.".into());
    }
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::Comment { path: relative, place, note, intent },
    }))
}

/// Whether `relative` is inside the project's `.research` folder, by what
/// the disk says its first folder is: on a case-insensitive volume
/// `.RESEARCH` is the same folder.
fn names_research(root: &std::path::Path, relative: &str) -> bool {
    let Some(first) = relative.split('/').find(|piece| !piece.is_empty() && *piece != ".") else {
        return false;
    };
    if first.to_lowercase() == ".research" {
        return true;
    }
    same_entry(&root.join(first), &root.join(".research"))
}

#[cfg(unix)]
fn same_entry(a: &std::path::Path, b: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

/// Windows' file ids are not stable in std; the final path of a handle
/// (`canonicalize` reads it) spells each folder as the disk does, a short
/// 8.3 name or a junction included, so two names for one folder meet there.
#[cfg(not(unix))]
fn same_entry(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub(super) fn reply(world: &World, arguments: &Value) -> Result<Answer, String> {
    let id = id_arg(arguments, "reply")?;
    let body = text_arg(arguments, "body", "reply")?;
    let target = world.resolve(project_arg(arguments))?;
    Ok(Answer::Effect(Effect { site: target.site(), action: Action::Reply { id, body } }))
}

/// `ask` and `propose` go through the window's revision rounds, which only
/// the project on screen has, so a background tab is refused.
fn through_rounds(
    world: &World, arguments: &Value, tool: &str,
) -> Result<super::world::Site, String> {
    let target = world.resolve(project_arg(arguments))?;
    if target.project.live.is_none() {
        return Err(format!(
            "{} is open in a background tab, and {tool} goes through the revision round of the \
             project on screen. Comment on it with comment or reply instead, or switch to it in Lattice.",
            target.project.name
        ));
    }
    Ok(target.site())
}

pub(super) fn ask(world: &World, arguments: &Value) -> Result<Answer, String> {
    let id = id_arg(arguments, "ask")?;
    let question = text_arg(arguments, "question", "ask")?;
    Ok(Answer::Effect(Effect {
        site: through_rounds(world, arguments, "ask")?,
        action: Action::Ask { id, question },
    }))
}

pub(super) fn propose(world: &World, arguments: &Value) -> Result<Answer, String> {
    let id = id_arg(arguments, "propose")?;
    let text = string_arg(arguments, "text", "propose")?;
    if text.trim().is_empty() || text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!(
            "propose needs `text`, the passage as it should read, of between 1 and {MAX_TEXT_CHARS} characters."
        ));
    }
    let reason = match arguments.get("reason") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(reason)) if reason.chars().count() <= MAX_TEXT_CHARS => {
            reason.trim().to_string()
        }
        Some(_) => return Err("propose's `reason` must be a short string.".into()),
    };
    Ok(Answer::Effect(Effect {
        site: through_rounds(world, arguments, "propose")?,
        action: Action::Propose { id, text: text.to_string(), reason },
    }))
}

pub(super) fn wait_for_activity(world: &World, arguments: &Value) -> Result<Answer, String> {
    let seconds = match arguments.get("timeoutSeconds") {
        None | Some(Value::Null) => DEFAULT_WAIT_SECONDS,
        Some(value) => value
            .as_u64()
            .ok_or("wait_for_activity's `timeoutSeconds` must be a whole number.")?
            .min(MAX_WAIT_SECONDS),
    };
    let since = match arguments.get("since") {
        None | Some(Value::Null) => None,
        Some(Value::String(since)) if !since.trim().is_empty() => Some(since.trim().to_string()),
        Some(_) => {
            return Err(
                "wait_for_activity's `since` is the value an earlier answer returned.".into()
            );
        }
    };
    let target = world.resolve(project_arg(arguments))?;
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::WaitForActivity { seconds, since },
    }))
}

/// Why an agent may not propose on `comment`: it names a bibliography, which
/// only cite and upgrade_bibliography change.
pub fn check_proposal(comment: &EditorComment) -> Result<(), String> {
    if extension_is_bib(&comment.path) {
        return Err(
            "A bibliography is changed with cite and upgrade_bibliography, so a proposal on one is refused."
                .into(),
        );
    }
    Ok(())
}

/// Why the agent called `name` may not ask or propose on `comment` now: a
/// proposal or question another party made still waits for the writer, and
/// recording over it would lose what the writer has not decided.
pub fn check_free(comment: &EditorComment, name: &str) -> Result<(), String> {
    match comment.revision.as_ref() {
        Some(revision)
            if (revision.state == "proposed"
                || (revision.state == "asked"
                    && revision
                        .answer
                        .as_deref()
                        .is_none_or(|answer| answer.trim().is_empty())))
                && revision.agent.as_deref() != Some(name) =>
        {
            let who = revision.agent.as_deref().unwrap_or("The in-app Agent");
            Err(format!(
                "{who} already has a {} waiting on this annotation, so it is left for the writer to settle first.",
                if revision.state == "proposed" { "proposal" } else { "question" }
            ))
        }
        _ => Ok(()),
    }
}

fn extension_is_bib(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bib"))
}

/// One thing the writer did on an annotation the agent follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    /// When it happened (RFC 3339, UTC, milliseconds, so text order is time
    /// order): what `wait_for_activity` returns later than the agent's `since`.
    pub at: String,
    pub value: Value,
}

/// Whether the agent called `name` follows `comment`: it made the note, asked
/// or proposed on it, has replied on it, or the writer sent it the note
/// (that too names it in `revision.agent`).
fn follows(comment: &EditorComment, name: &str) -> bool {
    let id = agent_id(name);
    comment.author_id == id
        || comment.revision.as_ref().is_some_and(|revision| revision.agent.as_deref() == Some(name))
        || comment.replies.iter().any(|reply| reply.author_id == id)
}

/// A note the writer sent to a program, as `wait_for_activity` and the
/// requests resource both describe it.
pub fn request_event(comment: &EditorComment) -> Value {
    json!({
        "type": "request",
        "annotation": comment.id,
        "number": comment.number,
        "path": comment.path,
        "quote": comment.quote,
        "note": notes::note_text(comment, |_| None),
        "intent": comment.intent,
        "author": comment.author_name,
    })
}

/// What the writer has done on the annotations `name` follows: replies, the
/// answer to its question, and the decision on its proposal, oldest note
/// first, in the order each note's own thread holds them.
pub fn activity(comments: &[EditorComment], name: &str) -> Vec<Activity> {
    let me = agent_id(name);
    let mut out = Vec::new();
    for comment in
        comments.iter().filter(|comment| notes::is_note(comment) && follows(comment, name))
    {
        let about = |kind: &str| {
            json!({
                "type": kind,
                "annotation": comment.id,
                "number": comment.number,
                "path": comment.path,
            })
        };
        for reply in comment.replies.iter().filter(|reply| reply.author_id != me) {
            let mut value = about("reply");
            value["author"] = json!(reply.author_name);
            value["body"] = json!(reply.body);
            value["createdAt"] = json!(reply.created_at);
            out.push(Activity { at: reply.created_at.clone(), value });
        }
        let Some(revision) =
            comment.revision.as_ref().filter(|revision| revision.agent.as_deref() == Some(name))
        else {
            continue;
        };
        let at = revision.at.clone().unwrap_or_else(|| comment.updated_at.clone());
        // The writer sent this note to this agent to act on; it stays news for
        // a call without `since` until the writer takes it back or the agent
        // proposes or asks, which replaces the request.
        if revision.state == "requested" {
            out.push(Activity { at: at.clone(), value: request_event(comment) });
        }
        if revision.state == "asked"
            && let Some(answer) =
                revision.answer.as_deref().filter(|answer| !answer.trim().is_empty())
        {
            let mut value = about("answer");
            value["question"] = json!(revision.question);
            value["answer"] = json!(answer);
            out.push(Activity { at: at.clone(), value });
        }
        if matches!(revision.state.as_str(), "accepted" | "rejected") {
            let mut value = about(&revision.state);
            value["text"] = json!(revision.text);
            out.push(Activity { at: at.clone(), value });
        }
    }
    out
}

/// Record at `at` that the agent called `name` has been handed the writer's
/// answers and requests among `events` (what `after` returned to it), the
/// first time it is: the note's card then says the agent has it. Whether
/// anything changed.
pub fn mark_received(
    comments: &mut [EditorComment], name: &str, events: &[Value], at: &str,
) -> bool {
    let answered: Vec<&str> = events
        .iter()
        .filter(|event| event["type"] == "answer" || event["type"] == "request")
        .filter_map(|event| event["annotation"].as_str())
        .collect();
    let mut changed = false;
    for comment in comments.iter_mut().filter(|comment| answered.contains(&comment.id.as_str())) {
        let Some(revision) = comment.revision.as_mut() else {
            continue;
        };
        if revision.agent.as_deref() == Some(name)
            && (notes::answered(revision) || revision.state == "requested")
            && revision.received.is_none()
        {
            revision.received = Some(at.to_string());
            changed = true;
        }
    }
    changed
}

/// What of `all` happened after `since` (all of it without one), oldest
/// first, and the time of the latest: what the agent passes back as `since`.
pub fn after(mut all: Vec<Activity>, since: Option<&str>) -> (Vec<Value>, Option<String>) {
    all.retain(|item| since.is_none_or(|since| item.at.as_str() > since));
    all.sort_by(|left, right| left.at.cmp(&right.at));
    let latest = all.last().map(|item| item.at.clone());
    (all.into_iter().map(|item| item.value).collect(), latest)
}

// With the registry's own tests (`tools.rs`): Unix-only for the same reason.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::tools::tests::{project, world};

    fn note(id: &str, author: &str, path: &str) -> EditorComment {
        serde_json::from_value(json!({
            "id": id, "number": 1, "path": path, "from": 0, "to": 5, "quote": "Hello",
            "body": "note", "authorId": author, "authorName": "A",
            "createdAt": "1", "updatedAt": "1",
        }))
        .unwrap()
    }

    fn reply_by(comment: &mut EditorComment, id: &str, author: &str) {
        comment.replies.push(
            serde_json::from_value(json!({
                "id": id, "authorId": author, "authorName": author, "body": "text", "createdAt": "2",
            }))
            .unwrap(),
        );
    }

    fn revised(
        comment: &mut EditorComment, state: &str, agent: Option<&str>, answer: Option<&str>,
    ) {
        comment.revision = Some(lattice_core::project::AnnotationRevision {
            round: 3,
            state: state.into(),
            original: None,
            text: Some("Hi".into()),
            reason: None,
            question: Some("Which?".into()),
            answer: answer.map(str::to_string),
            error: None,
            agent: agent.map(str::to_string),
            at: None,
            received: None,
        });
    }

    // LATT-27: a comment names its passage by text or by line.
    #[test]
    fn a_passage_is_found_by_its_text_or_its_line() {
        let text = "one two\n  three two  \n\nlast";
        let quote = |text: &str, occurrence| Place::Quote { text: text.into(), occurrence };
        assert_eq!(&text[locate(text, &quote("two", 1)).unwrap()], "two");
        let second = locate(text, &quote("two", 2)).unwrap();
        assert_eq!(second.start, text.rfind("two").unwrap());
        assert!(locate(text, &quote("two", 3)).is_err());
        assert!(locate(text, &quote("absent", 1)).is_err());
        assert_eq!(&text[locate(text, &Place::Line(2)).unwrap()], "three two");
        assert!(locate(text, &Place::Line(3)).is_err(), "a blank line has no passage");
        assert!(locate(text, &Place::Line(9)).is_err());
        assert_eq!(&text[locate(text, &Place::Line(4)).unwrap()], "last");
    }

    // LATT-27 piece 2: the agent follows its own notes and the ones it
    // replied on or asked about, and is told of the writer's side only.
    #[test]
    fn activity_is_the_writers_side_of_the_notes_the_agent_follows() {
        let me = agent_id("claude-code");
        let mut mine = note("m", &me, "main.tex");
        reply_by(&mut mine, "r1", "writer");
        reply_by(&mut mine, "r2", &me);
        let mut asked = note("q", "writer", "main.tex");
        revised(&mut asked, "asked", Some("claude-code"), Some("The first."));
        let mut proposed = note("p", "writer", "main.tex");
        revised(&mut proposed, "accepted", Some("claude-code"), None);
        let mut theirs = note("t", "writer", "main.tex");
        reply_by(&mut theirs, "r3", "writer");
        let mut other = note("o", &agent_id("codex"), "main.tex");
        reply_by(&mut other, "r4", "writer");
        let all = [mine, asked, proposed, theirs, other];

        let events = activity(&all, "claude-code");
        let kinds: Vec<(&str, &str)> = events
            .iter()
            .map(|event| {
                (event.value["type"].as_str().unwrap(), event.value["annotation"].as_str().unwrap())
            })
            .collect();
        assert_eq!(kinds, [("reply", "m"), ("answer", "q"), ("accepted", "p")]);
        assert_eq!(events[1].value["answer"], "The first.");

        // A proposal still waiting, and a question unanswered, are not activity.
        let mut waiting = note("w", &me, "main.tex");
        revised(&mut waiting, "proposed", Some("claude-code"), None);
        assert!(activity(&[waiting], "claude-code").is_empty());
    }

    // A second question on one note, in the same round, is new activity
    // again: the cursor is a time, not the round the question belongs to.
    #[test]
    fn a_later_event_is_returned_after_the_since_of_an_earlier_one() {
        let mut asked = note("q", "writer", "main.tex");
        revised(&mut asked, "asked", Some("claude-code"), Some("First."));
        asked.revision.as_mut().unwrap().at = Some("2026-12-09T10:00:00.000Z".into());
        let (first, since) = after(activity(&[asked.clone()], "claude-code"), None);
        assert_eq!(first.len(), 1);
        assert_eq!(since.as_deref(), Some("2026-12-09T10:00:00.000Z"));
        // Nothing more after that mark.
        assert!(after(activity(&[asked.clone()], "claude-code"), since.as_deref()).0.is_empty());
        // The agent asks again in the same round, and the writer answers.
        let revision = asked.revision.as_mut().unwrap();
        revision.question = Some("Again?".into());
        revision.answer = Some("Second.".into());
        revision.at = Some("2026-12-09T10:05:00.000Z".into());
        let (second, since) = after(activity(&[asked], "claude-code"), since.as_deref());
        assert_eq!(second.len(), 1);
        assert_eq!(second[0]["answer"], "Second.");
        assert_eq!(since.as_deref(), Some("2026-12-09T10:05:00.000Z"));
    }

    // LATT-485: the writer's card says once the agent that asked has been
    // handed the answer; only that agent's wait marks it, once, and the
    // answer keeps its place in the order of what the agent is told.
    #[test]
    fn a_wait_that_hands_over_an_answer_marks_it_received() {
        let mut asked = note("q", "writer", "main.tex");
        revised(&mut asked, "asked", Some("claude-code"), Some("The first."));
        asked.revision.as_mut().unwrap().at = Some("2026-12-12T18:13:00.000Z".into());
        let mut unanswered = note("u", "writer", "main.tex");
        revised(&mut unanswered, "asked", Some("claude-code"), None);
        let mut notes = vec![asked, unanswered];

        let (events, _) = after(activity(&notes, "claude-code"), None);
        assert!(
            !mark_received(&mut notes, "codex", &events, "2026-12-12T18:20:00.000Z"),
            "another agent's wait hands over nothing of this one's"
        );
        assert!(mark_received(&mut notes, "claude-code", &events, "2026-12-12T18:20:00.000Z"));
        let revision = notes[0].revision.as_ref().unwrap();
        assert_eq!(revision.received.as_deref(), Some("2026-12-12T18:20:00.000Z"));
        assert_eq!(revision.at.as_deref(), Some("2026-12-12T18:13:00.000Z"));
        assert_eq!(notes[1].revision.as_ref().unwrap().received, None);
        assert!(
            !mark_received(&mut notes, "claude-code", &events, "2026-12-12T18:30:00.000Z"),
            "the first hand-over is the one kept"
        );
        assert_eq!(
            after(activity(&notes, "claude-code"), Some("2026-12-12T18:13:00.000Z")).0.len(),
            0,
            "a received answer is not news again"
        );
    }

    // LATT-663: a note the writer sent to a program is news to that program
    // alone, once under its `since`, and its first wait marks it received.
    #[test]
    fn a_note_sent_to_a_program_is_a_request_it_receives_once() {
        let mut sent = note("s", "writer", "main.tex");
        sent.intent = Some("shorten".into());
        revised(&mut sent, "requested", Some("claude-code"), None);
        sent.revision.as_mut().unwrap().at = Some("2026-12-15T18:00:00.000Z".into());
        let mut notes = vec![sent];

        assert!(activity(&notes, "codex").is_empty());
        let (events, since) = after(activity(&notes, "claude-code"), None);
        assert_eq!(events.len(), 1);
        let request = &events[0];
        assert_eq!(request["type"], "request");
        assert_eq!(request["annotation"], "s");
        assert_eq!(request["quote"], "Hello");
        assert_eq!(request["note"], "note");
        assert_eq!(request["intent"], "shorten");
        assert_eq!(request["author"], "A");
        assert_eq!(since.as_deref(), Some("2026-12-15T18:00:00.000Z"));
        assert!(after(activity(&notes, "claude-code"), since.as_deref()).0.is_empty());

        assert!(!mark_received(&mut notes, "codex", &events, "2026-12-15T18:01:00.000Z"));
        assert!(mark_received(&mut notes, "claude-code", &events, "2026-12-15T18:01:00.000Z"));
        let revision = notes[0].revision.as_ref().unwrap();
        assert_eq!(revision.received.as_deref(), Some("2026-12-15T18:01:00.000Z"));
        assert_eq!(revision.at.as_deref(), Some("2026-12-15T18:00:00.000Z"));
        // A request does not stop the program from proposing on the note.
        assert!(check_free(&notes[0], "claude-code").is_ok());
        assert!(check_free(&notes[0], "codex").is_ok());
    }

    // Another party's waiting proposal or question is not recorded over.
    #[test]
    fn a_waiting_proposal_or_question_is_not_replaced_by_another_party() {
        let mut waiting = note("w", "writer", "main.tex");
        assert!(check_free(&waiting, "claude-code").is_ok());
        revised(&mut waiting, "proposed", Some("codex"), None);
        assert!(check_free(&waiting, "claude-code").is_err());
        assert!(check_free(&waiting, "codex").is_ok());
        revised(&mut waiting, "asked", None, None);
        assert!(check_free(&waiting, "claude-code").is_err());
        revised(&mut waiting, "asked", Some("codex"), Some("Keep it."));
        assert!(check_free(&waiting, "claude-code").is_ok(), "an answered question is decided");
        revised(&mut waiting, "rejected", Some("codex"), None);
        assert!(check_free(&waiting, "claude-code").is_ok());
    }

    // The cite-only rule: a proposal is never made on a bibliography.
    #[test]
    fn a_proposal_is_refused_on_a_bibliography() {
        assert!(check_proposal(&note("a", "w", "main.tex")).is_ok());
        assert!(check_proposal(&note("a", "w", "refs/Library.BIB")).is_err());
    }

    #[test]
    fn a_comment_needs_a_file_of_the_project_outside_research() {
        let dir = project();
        let world = world(&dir);
        let comment = |path: &str| {
            crate::tools::call(
                &world,
                "comment",
                &json!({ "path": path, "quote": "Hello", "note": "check" }),
            )
        };
        let Ok(Answer::Effect(effect)) = comment("chapters/intro.tex") else {
            panic!("a comment on a project file is accepted");
        };
        assert_eq!(effect.site.root, dir.path());
        for refused in [
            "../elsewhere.tex",
            "missing.tex",
            ".research/annotations.json",
            ".RESEARCH/annotations.json",
            "./.research/annotations.json",
        ] {
            assert!(comment(refused).is_err(), "{refused}");
        }
        let both = crate::tools::call(
            &world,
            "comment",
            &json!({ "path": "main.tex", "quote": "a", "line": 1, "note": "x" }),
        );
        assert!(both.is_err(), "the passage is named one way");
    }

    #[test]
    fn a_question_or_proposal_needs_the_project_on_screen() {
        use crate::world::{ProjectView, WindowView};
        let dir = project();
        let background = World {
            windows: vec![WindowView {
                id: 1,
                projects: vec![ProjectView {
                    name: "bg".into(),
                    root: dir.path().to_path_buf(),
                    live: None,
                }],
                shown: None,
            }],
        };
        let asked = json!({ "project": "bg", "id": "i", "question": "q", "text": "t" });
        for tool in ["ask", "propose"] {
            assert!(crate::tools::call(&background, tool, &asked).is_err(), "{tool}");
        }
        // A comment or a reply works on it.
        let reply = json!({ "project": "bg", "id": "i", "body": "b" });
        assert!(crate::tools::call(&background, "reply", &reply).is_ok());
    }
}
