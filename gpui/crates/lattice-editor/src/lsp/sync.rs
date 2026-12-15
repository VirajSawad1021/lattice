//! What a buffer edit tells the server: `textDocument/didChange`'s
//! incremental changes.
//!
//! The editor reports edits as ranges of the old text replaced by ranges of
//! the new. The protocol applies a notification's changes one after another,
//! each against the text the previous left, so edits sorted by position are
//! sent last first: an edit's range, read in the old text, is still right
//! when the edits after it in the file have gone in.

use std::ops::Range;

use lsp::TextDocumentContentChangeEvent;

use super::position::{Encoding, Lines, range_to_lsp};

/// One edit: `old` in the text before, `new` in the text after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The changes that bring the server's copy of `before` to `after`.
/// `edits` are ordered by position and do not overlap, as the buffer's
/// `edits_since` gives them.
pub fn changes(
    before: &(impl Lines + ?Sized),
    after: &(impl Lines + ?Sized),
    edits: &[Replacement],
    encoding: Encoding,
) -> Vec<TextDocumentContentChangeEvent> {
    edits
        .iter()
        .rev()
        .map(|edit| TextDocumentContentChangeEvent {
            range: Some(range_to_lsp(before, edit.old.clone(), encoding)),
            range_length: None,
            text: after.slice(edit.new.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server's copy, to apply `changes` to as the protocol says.
    fn apply(text: &str, changes: &[TextDocumentContentChangeEvent], encoding: Encoding) -> String {
        let mut text = text.to_string();
        for change in changes {
            let range = super::super::position::range_from_lsp(
                text.as_str(),
                change.range.unwrap(),
                encoding,
            );
            text.replace_range(range, &change.text);
        }
        text
    }

    #[test]
    fn two_edits_at_once_apply_in_the_order_that_keeps_their_ranges_true() {
        let before = "import os\nx = 1\ny = 2\n";
        // Multi-cursor: both numbers become two digits, one a different length.
        let after = "import os\nx = 10\ny = 200\n";
        let edits = [
            Replacement {
                old: 15..15,
                new: 15..16,
            },
            Replacement {
                old: 21..21,
                new: 22..24,
            },
        ];
        let sent = changes(before, after, &edits, Encoding::Utf16);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].text, "00");
        assert_eq!(apply(before, &sent, Encoding::Utf16), after);
    }

    #[test]
    fn an_edit_after_a_wide_character_is_sent_in_the_servers_unit() {
        let before = "s = \"😀\"\n";
        let after = "s = \"😀!\"\n";
        let at = "s = \"😀".len();
        let edits = [Replacement {
            old: at..at,
            new: at..at + 1,
        }];
        let utf16 = changes(before, after, &edits, Encoding::Utf16);
        assert_eq!(utf16[0].range.unwrap().start.character, 7);
        let utf8 = changes(before, after, &edits, Encoding::Utf8);
        assert_eq!(utf8[0].range.unwrap().start.character, 9);
        assert_eq!(apply(before, &utf8, Encoding::Utf8), after);
    }

    #[test]
    fn an_inserted_block_over_several_lines_is_sent_whole() {
        let before = "a = 1\n";
        let after = "a = 1\nif a:\n    b = 2\n";
        let edits = [Replacement {
            old: 6..6,
            new: 6..after.len(),
        }];
        let sent = changes(before, after, &edits, Encoding::Utf16);
        assert_eq!(sent[0].text, "if a:\n    b = 2\n");
        assert_eq!(apply(before, &sent, Encoding::Utf16), after);
    }

    #[test]
    fn a_deletion_sends_an_empty_text_over_its_range() {
        let before = "abc\ndef\n";
        let after = "adef\n";
        let edits = [Replacement {
            old: 1..4,
            new: 1..1,
        }];
        let sent = changes(before, after, &edits, Encoding::Utf16);
        assert_eq!(sent[0].text, "");
        assert_eq!(apply(before, &sent, Encoding::Utf16), after);
    }
}
