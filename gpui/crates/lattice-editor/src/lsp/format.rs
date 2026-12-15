//! A server's `textDocument/formatting` answer as edits to the buffer.
//!
//! The answer is a list of text edits, each against the text that was sent
//! (the protocol says they never overlap). The buffer takes them all at once
//! as one change, so they are read in the old text, sorted by position, and
//! applied together; an edit that overlaps one before it is dropped rather
//! than half-applied.

use std::ops::Range;

use super::position::{Encoding, Lines, range_from_lsp};

/// Byte ranges of a text and what replaces each, ordered by position.
pub type Replacements = Vec<(Range<usize>, String)>;

/// The edits of `edits` as byte ranges of `text` and what replaces each,
/// ordered by position.
pub fn replacements(
    text: &(impl Lines + ?Sized),
    edits: &[lsp::TextEdit],
    encoding: Encoding,
) -> Replacements {
    let mut placed: Vec<(Range<usize>, String)> = edits
        .iter()
        .map(|edit| {
            (
                range_from_lsp(text, edit.range, encoding),
                edit.new_text.clone(),
            )
        })
        .collect();
    // A stable sort keeps two insertions at one place in the order sent.
    placed.sort_by_key(|(range, _)| (range.start, range.end));
    let mut kept: Vec<(Range<usize>, String)> = Vec::with_capacity(placed.len());
    for (range, new_text) in placed {
        if kept.last().is_some_and(|(last, _)| range.start < last.end) {
            continue;
        }
        kept.push((range, new_text));
    }
    kept
}

/// `text` with `replacements` (from [`replacements`]) made.
pub fn applied(text: &str, replacements: &[(Range<usize>, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, new_text) in replacements {
        out.push_str(&text[at..range.start]);
        out.push_str(new_text);
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use lsp::{Position, Range as LspRange, TextEdit};

    use super::*;

    fn edit(from: (u32, u32), to: (u32, u32), text: &str) -> TextEdit {
        TextEdit::new(
            LspRange::new(Position::new(from.0, from.1), Position::new(to.0, to.1)),
            text.into(),
        )
    }

    // What `ruff format` answers for this file: the quote style on line 0,
    // the spaces around `=` on line 1 and a blank line added before the
    // `def`, each a separate edit.
    const SOURCE: &str = "name = 'é😀'\nx=1\ndef f():\n    return x\n";
    const FORMATTED: &str = "name = \"é😀\"\nx = 1\n\n\ndef f():\n    return x\n";

    fn ruffs_edits() -> Vec<TextEdit> {
        // Columns are UTF-16 units: the emoji counts 2.
        vec![
            edit((0, 7), (0, 12), "\"é😀\""),
            edit((1, 1), (1, 2), " = "),
            edit((2, 0), (2, 0), "\n\n"),
        ]
    }

    #[test]
    fn a_servers_edits_turn_the_file_into_what_it_formatted() {
        let found = replacements(SOURCE, &ruffs_edits(), Encoding::Utf16);
        assert_eq!(applied(SOURCE, &found), FORMATTED);
    }

    #[test]
    fn edits_sent_in_any_order_land_in_file_order() {
        let mut edits = ruffs_edits();
        edits.reverse();
        let found = replacements(SOURCE, &edits, Encoding::Utf16);
        assert_eq!(applied(SOURCE, &found), FORMATTED);
        assert!(
            found
                .windows(2)
                .all(|pair| pair[0].0.end <= pair[1].0.start)
        );
    }

    #[test]
    fn an_edit_overlapping_an_earlier_one_is_dropped_whole() {
        let edits = vec![edit((1, 0), (1, 3), "x = 1"), edit((1, 1), (1, 2), " = ")];
        let found = replacements(SOURCE, &edits, Encoding::Utf16);
        assert_eq!(found.len(), 1);
        assert_eq!(
            applied(SOURCE, &found),
            "name = 'é😀'\nx = 1\ndef f():\n    return x\n"
        );
    }

    #[test]
    fn no_edits_leave_the_text_alone() {
        assert_eq!(
            applied(SOURCE, &replacements(SOURCE, &[], Encoding::Utf8)),
            SOURCE
        );
    }
}
