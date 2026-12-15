//! What a round asks about, and the order its proposals are walked in.

use super::*;

fn note(id: &str, number: u32, path: &str, from: u32, state: Option<&str>) -> EditorComment {
    let mut comment: EditorComment = serde_json::from_value(serde_json::json!({
        "id": id, "number": number, "path": path, "from": from, "to": from + 4,
        "quote": "text", "body": "note", "authorId": "a", "authorName": "A",
        "createdAt": "1", "updatedAt": "1"
    }))
    .unwrap();
    comment.revision = state.map(|state| AnnotationRevision {
        round: 1,
        state: state.into(),
        original: None,
        text: None,
        reason: None,
        question: None,
        answer: None,
        error: None,
        agent: None,
        at: None,
        received: None,
    });
    comment
}

// annotation-rounds.ts's `revisable`: a numbered, open note with no
// proposal waiting and no unanswered question.
#[test]
fn what_a_round_asks_about() {
    let none = |_: &str| false;
    assert!(revisable(&note("a", 1, "a.tex", 0, None), &none));
    assert!(!revisable(&note("a", 0, "a.tex", 0, None), &none));
    assert!(!revisable(
        &note("a", 1, "a.tex", 0, Some("proposed")),
        &none
    ));
    assert!(!revisable(&note("a", 1, "a.tex", 0, Some("asked")), &none));
    assert!(revisable(
        &note("a", 1, "a.tex", 0, Some("rejected")),
        &none
    ));
    assert!(!revisable(&note("a", 1, "a.tex", 0, None), &|id| id == "a"));
    let mut answered = note("a", 1, "a.tex", 0, Some("asked"));
    answered.revision.as_mut().unwrap().answer = Some("yes".into());
    assert!(revisable(&answered, &none));
}

#[test]
fn proposals_are_walked_by_file_then_place() {
    let notes = [
        note("c", 3, "b.tex", 0, Some("proposed")),
        note("b", 2, "a.tex", 9, Some("proposed")),
        note("a", 1, "a.tex", 2, Some("proposed")),
        note("d", 4, "a.tex", 1, Some("rejected")),
    ];
    let refs: Vec<&EditorComment> = notes.iter().collect();
    let order: Vec<String> = pending_proposals(&refs)
        .into_iter()
        .map(|comment| comment.id)
        .collect();
    assert_eq!(order, ["a", "b", "c"]);
}

// An outside agent's question is answered to that agent; once its proposal is
// decided the note is the in-app Agent's again, as any rejected note is.
#[test]
fn an_outside_agents_note_is_revisable_once_its_proposal_is_decided() {
    let none = |_: &str| false;
    let outside = |state: &str| {
        let mut comment = note("a", 1, "a.tex", 0, Some(state));
        comment.revision.as_mut().unwrap().agent = Some("claude-code".into());
        comment.revision.as_mut().unwrap().answer = Some("Yes.".into());
        comment
    };
    assert!(!revisable(&outside("asked"), &none));
    assert!(!revisable(&outside("proposed"), &none));
    assert!(revisable(&outside("rejected"), &none));
    assert!(revisable(&outside("accepted"), &none));
}

// A proposal made while the open round's version is being saved must start
// the next round: the save marks its round settled when it ends, which would
// leave the proposal in a round that is already recorded.
#[test]
fn nothing_joins_a_round_whose_version_is_being_saved() {
    let round = |number: u32, settled: bool| AnnotationRound {
        number,
        started_at: "1".into(),
        settled_at: settled.then(|| "2".into()),
        outcomes: BTreeMap::new(),
        history_id: None,
    };
    let rounds = [round(1, true), round(2, false)];
    assert_eq!(
        joinable_round(&rounds, None).map(|round| round.number),
        Some(2)
    );
    assert!(joinable_round(&rounds, Some(2)).is_none());
    assert_eq!(
        joinable_round(&rounds, Some(1)).map(|round| round.number),
        Some(2)
    );
}

// LATT-663: a note the writer sent to a program is that program's: the
// in-app agent's round skips it, and it can be sent again or taken back.
#[test]
fn a_note_sent_to_a_program_is_left_out_of_the_in_app_round() {
    let none = |_: &str| false;
    let mut sent = note("a", 1, "a.tex", 0, Some("requested"));
    sent.revision.as_mut().unwrap().agent = Some("claude-code".into());
    assert!(!revisable(&sent, &none));
    assert_eq!(requested_of(&sent), Some("claude-code"));
    assert!(sendable(&sent, &none), "it may be sent to another program");
    assert!(sendable(&note("a", 1, "a.tex", 0, None), &none));
    assert!(!sendable(
        &note("a", 1, "a.tex", 0, Some("proposed")),
        &none
    ));
    assert!(!sendable(&note("a", 1, "a.tex", 0, Some("asked")), &none));
    sent.resolved = true;
    assert_eq!(requested_of(&sent), None);
}
