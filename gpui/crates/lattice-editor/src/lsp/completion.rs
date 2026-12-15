//! A language server's completion item as a buffer edit.
//!
//! The editor's completion menu applies one replacement and puts the caret
//! after it (`crate::completion`). A server's item may carry more: a
//! snippet whose first tab stop is where the caret belongs, and
//! `additionalTextEdits` that add the `import` above the line. This module
//! turns the item into a main replacement, the caret inside it and the other
//! edits, all in the buffer's byte offsets at the time of the ask.

use std::ops::Range;

use lsp::{CompletionItem, CompletionTextEdit, InsertTextFormat, TextEdit};

use super::position::{Encoding, Lines, range_from_lsp};

/// One replacement in the buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

/// What picking an item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insertion {
    /// The range the menu's own edit replaces.
    pub range: Range<usize>,
    /// What replaces it, snippet syntax already taken out.
    pub text: String,
    /// Where the caret goes in `text`, in bytes: the first tab stop.
    pub caret: Option<usize>,
    /// Edits elsewhere in the buffer (an `import` line). Never overlap `range`.
    pub additional: Vec<Edit>,
}

/// The word before the caret, where an item with no edit of its own goes.
pub fn word_before(text: &(impl Lines + ?Sized), caret: usize) -> Range<usize> {
    let (row, _) = text.row_column(caret);
    let line_start = text.row_start(row);
    let before = text.slice(line_start..caret);
    let word = before
        .chars()
        .rev()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .map(char::len_utf8)
        .sum::<usize>();
    caret - word..caret
}

/// The edit `item` makes at `caret`. `default_range` is the list's
/// `itemDefaults.editRange`, which an item with no `textEdit` takes.
pub fn insertion(
    item: &CompletionItem,
    default_range: Option<lsp::Range>,
    text: &(impl Lines + ?Sized),
    caret: usize,
    encoding: Encoding,
) -> Insertion {
    let (range, new_text) = match &item.text_edit {
        Some(CompletionTextEdit::Edit(edit)) => (
            range_from_lsp(text, edit.range, encoding),
            edit.new_text.clone(),
        ),
        // The insert range is the text before the caret, so typing in the
        // middle of a word does not eat the rest of it.
        Some(CompletionTextEdit::InsertAndReplace(edit)) => (
            range_from_lsp(text, edit.insert, encoding),
            edit.new_text.clone(),
        ),
        None => {
            let range = default_range
                .map(|range| range_from_lsp(text, range, encoding))
                .unwrap_or_else(|| word_before(text, caret));
            let new_text = item
                .insert_text
                .clone()
                .unwrap_or_else(|| item.label.clone());
            (range, new_text)
        }
    };
    let snippet = item.insert_text_format == Some(InsertTextFormat::SNIPPET);
    let (new_text, caret_in) = if snippet {
        expand_snippet(&new_text)
    } else {
        (new_text, None)
    };
    let additional = item
        .additional_text_edits
        .iter()
        .flatten()
        .map(|edit: &TextEdit| Edit {
            range: range_from_lsp(text, edit.range, encoding),
            text: edit.new_text.clone(),
        })
        .filter(|edit| !overlaps(&edit.range, &range))
        .collect();
    Insertion {
        range,
        text: new_text,
        caret: caret_in,
        additional,
    }
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    // An insertion exactly at the other's edge touches it without overlapping.
    if a.is_empty() {
        b.start < a.start && a.start < b.end
    } else {
        a.start < b.end && b.start < a.end
    }
}

/// `snippet` with its tab stops and placeholders written out as plain text,
/// and the byte offset of the first stop (`$1`, else the lowest, else `$0`).
/// Variables (`$TM_FILENAME`) and choices (`${1|a,b|}`, the first choice)
/// are the plain text a menu can offer; Lattice has no snippet session, so
/// a later stop is reached by the writer, not by Tab.
pub fn expand_snippet(snippet: &str) -> (String, Option<usize>) {
    let chars: Vec<char> = snippet.chars().collect();
    let mut out = String::new();
    let mut stops: Vec<(u32, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() && matches!(chars[i + 1], '$' | '}' | '\\') => {
                out.push(chars[i + 1]);
                i += 2;
            }
            '$' if i + 1 < chars.len() => {
                let (consumed, number, text) = placeholder(&chars[i + 1..]);
                if consumed == 0 {
                    out.push('$');
                    i += 1;
                    continue;
                }
                if let Some(number) = number {
                    stops.push((number, out.len()));
                }
                out.push_str(&text);
                i += 1 + consumed;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    // $0 is the final position, only used when nothing numbered is.
    let first = stops
        .iter()
        .filter(|(n, _)| *n > 0)
        .min_by_key(|(n, at)| (*n, *at))
        .or_else(|| stops.iter().find(|(n, _)| *n == 0))
        .map(|(_, at)| *at);
    (out, first)
}

/// What follows a `$`: how many characters it takes, the stop's number when
/// it is one, and the text it writes. Zero characters when it is no
/// placeholder.
fn placeholder(rest: &[char]) -> (usize, Option<u32>, String) {
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let number = rest[..digits].iter().collect::<String>().parse().ok();
        return (digits, number, String::new());
    }
    let name = rest
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
        .count();
    if name > 0 && rest[0].is_ascii_alphabetic() {
        // A variable: nothing Lattice can fill in.
        return (name, None, String::new());
    }
    if rest.first() != Some(&'{') {
        return (0, None, String::new());
    }
    let Some(close) = matching_brace(rest) else {
        return (0, None, String::new());
    };
    let inner: String = rest[1..close].iter().collect();
    let consumed = close + 1;
    let digits = inner.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let number = inner[..digits].parse().ok();
        let tail = &inner[digits..];
        let text = if let Some(default) = tail.strip_prefix(':') {
            expand_snippet(default).0
        } else if let Some(choices) = tail.strip_prefix('|') {
            choices
                .trim_end_matches('|')
                .split(',')
                .next()
                .unwrap_or("")
                .to_string()
        } else {
            String::new()
        };
        return (consumed, number, text);
    }
    // ${VAR:default}: the default stands in.
    let text = inner
        .split_once(':')
        .map(|(_, default)| expand_snippet(default).0)
        .unwrap_or_default();
    (consumed, None, text)
}

/// The index of the `}` closing the `{` at `rest[0]`, skipping nested braces
/// and escapes.
fn matching_brace(rest: &[char]) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// How well `word` matches `item` as typed, lower first: a prefix, then the
/// letters in order. `None` when it does not match at all.
pub fn match_rank(item: &CompletionItem, word: &str) -> Option<u8> {
    let candidate = item
        .filter_text
        .as_deref()
        .unwrap_or(&item.label)
        .to_lowercase();
    let word = word.to_lowercase();
    if word.is_empty() || candidate.starts_with(&word) {
        return Some(0);
    }
    let mut rest = candidate.chars();
    word.chars().all(|ch| rest.any(|c| c == ch)).then_some(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp::{InsertReplaceEdit, Position, Range as LspRange};

    fn item(label: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            ..CompletionItem::default()
        }
    }

    fn range(line: u32, from: u32, to: u32) -> LspRange {
        LspRange::new(Position::new(line, from), Position::new(line, to))
    }

    /// `import os` below a docstring, then `os.pa` typed: ty's `path`.
    const SOURCE: &str = "\"\"\"doc\"\"\"\nx = 1\nos.pa";

    fn caret() -> usize {
        SOURCE.len()
    }

    #[test]
    fn an_item_with_no_edit_replaces_the_word_before_the_caret() {
        let got = insertion(&item("path"), None, SOURCE, caret(), Encoding::Utf16);
        assert_eq!(got.range, caret() - 2..caret());
        assert_eq!(got.text, "path");
        assert_eq!(got.caret, None);
    }

    #[test]
    fn insert_text_beats_the_label_and_a_text_edit_beats_both() {
        let mut plain = item("path");
        plain.insert_text = Some("path_".into());
        assert_eq!(
            insertion(&plain, None, SOURCE, caret(), Encoding::Utf16).text,
            "path_"
        );
        plain.text_edit = Some(CompletionTextEdit::Edit(TextEdit::new(
            range(2, 3, 5),
            "pathlike".into(),
        )));
        let got = insertion(&plain, None, SOURCE, caret(), Encoding::Utf16);
        assert_eq!(
            (got.range, got.text.as_str()),
            (caret() - 2..caret(), "pathlike")
        );
    }

    #[test]
    fn insert_and_replace_edits_use_the_insert_range() {
        let mut both = item("path");
        both.text_edit = Some(CompletionTextEdit::InsertAndReplace(InsertReplaceEdit {
            new_text: "path".into(),
            insert: range(2, 3, 5),
            replace: range(2, 3, 9),
        }));
        assert_eq!(
            insertion(&both, None, SOURCE, caret(), Encoding::Utf16).range,
            caret() - 2..caret()
        );
    }

    #[test]
    fn a_snippet_loses_its_syntax_and_the_caret_goes_to_the_first_stop() {
        let (text, caret) = expand_snippet("print(${1:value}, end=${2|\"\\n\",\" \"|})$0");
        assert_eq!(text, "print(value, end=\"\\n\")");
        assert_eq!(caret, Some("print(".len()));
        let (text, caret) = expand_snippet("def $1($2):\n    $0");
        assert_eq!((text.as_str(), caret), ("def ():\n    ", Some(4)));
        let (text, caret) = expand_snippet("f($0)");
        assert_eq!((text.as_str(), caret), ("f()", Some(2)));
        let (text, caret) = expand_snippet("cost \\$5 ${TM_FILENAME:x}");
        assert_eq!((text.as_str(), caret), ("cost $5 x", None));
    }

    #[test]
    fn an_auto_import_edit_above_is_kept_apart_from_the_main_edit() {
        let mut auto = item("path");
        auto.additional_text_edits =
            Some(vec![TextEdit::new(range(0, 0, 0), "import os\n".into())]);
        let got = insertion(&auto, None, SOURCE, caret(), Encoding::Utf16);
        // The import goes in above the word, which stays where it is typed.
        assert_eq!(got.range, caret() - 2..caret());
        assert_eq!(got.additional.len(), 1);
        assert_eq!(got.additional[0].range, 0..0);
        assert_eq!(got.additional[0].text, "import os\n");
    }

    #[test]
    fn an_additional_edit_inside_the_main_range_is_dropped() {
        let mut clash = item("path");
        clash.additional_text_edits = Some(vec![TextEdit::new(range(2, 3, 4), "x".into())]);
        assert!(
            insertion(&clash, None, SOURCE, caret(), Encoding::Utf16)
                .additional
                .is_empty()
        );
    }

    #[test]
    fn the_word_before_the_caret_is_names_and_digits_only() {
        assert_eq!(word_before("a = foo_1", 9), 4..9);
        assert_eq!(word_before("a.b(", 4), 4..4);
        assert_eq!(word_before("héllo", 6), 0..6);
    }

    #[test]
    fn typed_letters_filter_by_prefix_then_in_order() {
        assert_eq!(match_rank(&item("path"), "pa"), Some(0));
        assert_eq!(match_rank(&item("dumps"), "dps"), Some(1));
        assert_eq!(match_rank(&item("dump"), "x"), None);
        let mut filter = item("path");
        filter.filter_text = Some("zzz".into());
        assert_eq!(match_rank(&filter, "pa"), None);
    }
}
