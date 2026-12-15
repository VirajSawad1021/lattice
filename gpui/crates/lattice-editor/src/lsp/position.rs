//! Positions between a buffer's byte offsets and the language server's
//! `line`/`character`.
//!
//! A server counts `character` in the unit the two sides agreed on at
//! `initialize`: UTF-8 bytes when it offers them, else UTF-16 code units
//! (the protocol's default). A line with a CJK character or an emoji before
//! the caret gives different numbers in the two, so a position sent in the
//! wrong unit lands a few characters off and a hover answers for the wrong
//! name.

use std::ops::Range;

use language::BufferSnapshot;
use lsp::{Position, PositionEncodingKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    #[default]
    Utf16,
}

impl Encoding {
    /// What the server chose in its `initialize` answer; UTF-16 when it said
    /// nothing, as the protocol requires.
    pub fn negotiated(chosen: Option<&PositionEncodingKind>) -> Self {
        match chosen {
            Some(kind) if *kind == PositionEncodingKind::UTF8 => Encoding::Utf8,
            _ => Encoding::Utf16,
        }
    }

    /// The encodings Lattice offers, in its order of preference.
    pub fn offered() -> Vec<PositionEncodingKind> {
        vec![PositionEncodingKind::UTF8, PositionEncodingKind::UTF16]
    }

    fn units(self, text: &str) -> u32 {
        match self {
            Encoding::Utf8 => text.len() as u32,
            Encoding::Utf16 => text.encode_utf16().count() as u32,
        }
    }
}

/// The text a position is read in: lines and byte offsets.
pub trait Lines {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The line `offset` is on and its byte column, clamped into the text.
    fn row_column(&self, offset: usize) -> (u32, u32);
    /// The byte offset a line starts at; the text's end past the last line.
    fn row_start(&self, row: u32) -> usize;
    /// The text of `range`.
    fn slice(&self, range: Range<usize>) -> String;
}

impl Lines for str {
    fn len(&self) -> usize {
        str::len(self)
    }

    fn row_column(&self, offset: usize) -> (u32, u32) {
        let offset = offset.min(self.len());
        let row = self.as_bytes()[..offset]
            .iter()
            .filter(|b| **b == b'\n')
            .count();
        let start = self[..offset].rfind('\n').map_or(0, |i| i + 1);
        (row as u32, (offset - start) as u32)
    }

    fn row_start(&self, row: u32) -> usize {
        if row == 0 {
            return 0;
        }
        self.match_indices('\n')
            .nth(row as usize - 1)
            .map_or(self.len(), |(i, _)| i + 1)
    }

    fn slice(&self, range: Range<usize>) -> String {
        self[range].to_string()
    }
}

impl Lines for BufferSnapshot {
    fn len(&self) -> usize {
        self.point_to_offset(self.max_point())
    }

    fn row_column(&self, offset: usize) -> (u32, u32) {
        let point = self.offset_to_point(offset.min(Lines::len(self)));
        (point.row, point.column)
    }

    fn row_start(&self, row: u32) -> usize {
        if row > self.max_point().row {
            return Lines::len(self);
        }
        self.point_to_offset(language::Point::new(row, 0))
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.text_for_range(range).collect()
    }
}

/// The server's position for the byte `offset`.
pub fn to_lsp(text: &(impl Lines + ?Sized), offset: usize, encoding: Encoding) -> Position {
    let (row, column) = text.row_column(offset);
    let line_start = text.row_start(row);
    let prefix = text.slice(line_start..line_start + column as usize);
    Position::new(row, encoding.units(&prefix))
}

/// The byte offset of the server's `position`, clamped to the line's end
/// and to a character boundary: a server may name the middle of a character
/// (its units differ from ours) or a line past the text.
pub fn from_lsp(text: &(impl Lines + ?Sized), position: Position, encoding: Encoding) -> usize {
    let start = text.row_start(position.line);
    let end = text.row_start(position.line + 1);
    let line = text.slice(start..end);
    let line = line.strip_suffix('\n').unwrap_or(&line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut units = 0u32;
    let mut bytes = 0usize;
    for ch in line.chars() {
        let width = match encoding {
            Encoding::Utf8 => ch.len_utf8() as u32,
            Encoding::Utf16 => ch.len_utf16() as u32,
        };
        if units + width > position.character {
            // Inside this character: the position rounds down to its start.
            break;
        }
        units += width;
        bytes += ch.len_utf8();
    }
    start + bytes
}

/// The byte range of the server's `range`, in order.
pub fn range_from_lsp(
    text: &(impl Lines + ?Sized),
    range: lsp::Range,
    encoding: Encoding,
) -> Range<usize> {
    let start = from_lsp(text, range.start, encoding);
    let end = from_lsp(text, range.end, encoding);
    start.min(end)..start.max(end)
}

pub fn range_to_lsp(
    text: &(impl Lines + ?Sized),
    range: Range<usize>,
    encoding: Encoding,
) -> lsp::Range {
    lsp::Range::new(
        to_lsp(text, range.start, encoding),
        to_lsp(text, range.end, encoding),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // "é" is 2 bytes and 1 UTF-16 unit, "中" 3 and 1, "😀" 4 and 2.
    const TEXT: &str = "x = \"é中😀\"\nprint(x)\n";

    fn at(needle: &str) -> usize {
        TEXT.find(needle).unwrap()
    }

    #[test]
    fn utf16_counts_an_astral_character_as_two_units() {
        let after_emoji = at("😀") + "😀".len();
        assert_eq!(
            to_lsp(TEXT, after_emoji, Encoding::Utf16),
            Position::new(0, 9)
        );
        assert_eq!(
            to_lsp(TEXT, after_emoji, Encoding::Utf8),
            Position::new(0, 14)
        );
    }

    #[test]
    fn a_position_round_trips_in_both_encodings() {
        for encoding in [Encoding::Utf8, Encoding::Utf16] {
            for offset in [
                0,
                at("é"),
                at("中"),
                at("😀"),
                at("\"\n"),
                at("print"),
                at("(x)"),
                TEXT.len(),
            ] {
                let position = to_lsp(TEXT, offset, encoding);
                assert_eq!(
                    from_lsp(TEXT, position, encoding),
                    offset,
                    "{encoding:?} {position:?}"
                );
            }
        }
    }

    #[test]
    fn a_position_inside_a_character_rounds_down_to_its_start() {
        // Unit 8 of line 0 is the middle of the emoji's surrogate pair.
        assert_eq!(
            from_lsp(TEXT, Position::new(0, 8), Encoding::Utf16),
            at("😀")
        );
        // Byte 6 of the line is the second byte of "é".
        assert_eq!(from_lsp(TEXT, Position::new(0, 6), Encoding::Utf8), at("é"));
    }

    #[test]
    fn a_position_past_the_line_or_the_text_clamps() {
        assert_eq!(
            from_lsp(TEXT, Position::new(0, 999), Encoding::Utf16),
            at("\n")
        );
        assert_eq!(
            from_lsp(TEXT, Position::new(1, 999), Encoding::Utf16),
            at("\nprint(x)\n") + 1 + "print(x)".len()
        );
        assert_eq!(
            from_lsp(TEXT, Position::new(40, 0), Encoding::Utf16),
            TEXT.len()
        );
    }

    #[test]
    fn the_server_choosing_utf8_selects_it_and_anything_else_is_utf16() {
        assert_eq!(
            Encoding::negotiated(Some(&PositionEncodingKind::UTF8)),
            Encoding::Utf8
        );
        assert_eq!(
            Encoding::negotiated(Some(&PositionEncodingKind::UTF16)),
            Encoding::Utf16
        );
        assert_eq!(Encoding::negotiated(None), Encoding::Utf16);
    }

    #[test]
    fn a_crlf_line_ends_before_its_carriage_return() {
        let text = "a = 1\r\nb = 2\r\n";
        assert_eq!(from_lsp(text, Position::new(0, 99), Encoding::Utf16), 5);
        assert_eq!(from_lsp(text, Position::new(1, 2), Encoding::Utf16), 9);
    }
}
