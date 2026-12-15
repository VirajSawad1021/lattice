//! A language server's diagnostics as marks in the buffer.
//!
//! A server publishes them with `textDocument/publishDiagnostics`, and one
//! that offers it answers `textDocument/diagnostic` too; either gives the
//! same list for a file and the last one received replaces what was shown.
//! A diagnostic is a squiggle over its range with a card naming its source
//! and rule (`ty · invalid-assignment`), as TexLab's marks are
//! (`latex::diagnostics`).

use std::ops::Range;

use lsp::{Diagnostic, DiagnosticSeverity, NumberOrString};

use super::position::{Encoding, Lines, range_from_lsp};
use crate::latex::diagnostics::Severity;

/// A diagnostic placed in the buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub range: Range<usize>,
    pub severity: Severity,
    pub message: String,
    /// `ty · invalid-assignment`: who said it and which rule.
    pub origin: String,
    /// The rule's documentation page, when the server names one.
    pub href: Option<String>,
}

pub fn severity(diagnostic: &Diagnostic) -> Severity {
    match diagnostic.severity {
        Some(DiagnosticSeverity::ERROR) => Severity::Error,
        Some(DiagnosticSeverity::WARNING) => Severity::Warning,
        // Information, hint, and a server that says nothing.
        _ => Severity::Info,
    }
}

fn origin(diagnostic: &Diagnostic) -> String {
    let code = diagnostic.code.as_ref().map(|code| match code {
        NumberOrString::Number(number) => number.to_string(),
        NumberOrString::String(code) => code.clone(),
    });
    match (diagnostic.source.as_deref(), code) {
        (Some(source), Some(code)) => format!("{source} · {code}"),
        (Some(source), None) => source.to_string(),
        (None, Some(code)) => code,
        (None, None) => "language server".into(),
    }
}

/// `diagnostics` placed in `text`: each range clamped into the buffer; an
/// empty one underlines the character it sits before, or the one before it
/// at the end of a line, so it is drawn at all.
pub fn place(
    diagnostics: &[Diagnostic],
    text: &(impl Lines + ?Sized),
    encoding: Encoding,
) -> Vec<Placed> {
    diagnostics
        .iter()
        .filter_map(|diagnostic| {
            let mut range = range_from_lsp(text, diagnostic.range, encoding);
            if range.is_empty() {
                range = widen(text, range.start)?;
            }
            Some(Placed {
                range,
                severity: severity(diagnostic),
                message: diagnostic.message.as_str().trim_end().to_string(),
                origin: origin(diagnostic),
                href: diagnostic
                    .code_description
                    .as_ref()
                    .and_then(|description| description.href.as_ref())
                    .map(ToString::to_string),
            })
        })
        .collect()
}

fn widen(text: &(impl Lines + ?Sized), at: usize) -> Option<Range<usize>> {
    let (row, column) = text.row_column(at);
    let start = text.row_start(row);
    let line = text.slice(start..text.row_start(row + 1).min(text.len()));
    let line = line.trim_end_matches(['\n', '\r']);
    let rest = &line[column as usize..];
    if let Some(ch) = rest.chars().next() {
        return Some(at..at + ch.len_utf8());
    }
    let ch = line[..column as usize].chars().next_back()?;
    Some(at - ch.len_utf8()..at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp::{Position, Range as LspRange};

    fn diagnostic(range: LspRange, severity: DiagnosticSeverity, message: &str) -> Diagnostic {
        Diagnostic {
            range,
            severity: Some(severity),
            code: Some(NumberOrString::String("invalid-assignment".into())),
            source: Some("ty".into()),
            message: message.into(),
            ..Diagnostic::default()
        }
    }

    const TEXT: &str = "x: int = 1\ny: int = 2.5\nprint(\"é\", z)\n";

    fn range(from: (u32, u32), to: (u32, u32)) -> LspRange {
        LspRange::new(Position::new(from.0, from.1), Position::new(to.0, to.1))
    }

    #[test]
    fn a_rules_documentation_page_is_kept_for_the_card_to_open() {
        let mut with_page = diagnostic(range((1, 9), (1, 12)), DiagnosticSeverity::ERROR, "bad");
        with_page.code_description = Some(lsp::CodeDescription {
            href: Some(
                "https://docs.astral.sh/ty/rules#invalid-assignment"
                    .parse()
                    .unwrap(),
            ),
        });
        let plain = diagnostic(range((0, 0), (0, 1)), DiagnosticSeverity::ERROR, "bad");
        let placed = place(&[with_page, plain], TEXT, Encoding::Utf8);
        assert_eq!(
            placed[0].href.as_deref(),
            Some("https://docs.astral.sh/ty/rules#invalid-assignment")
        );
        assert_eq!(placed[1].href, None);
    }

    #[test]
    fn a_diagnostic_underlines_its_range_and_names_its_source_and_rule() {
        let placed = place(
            &[diagnostic(
                range((1, 9), (1, 12)),
                DiagnosticSeverity::ERROR,
                "not assignable\n\n",
            )],
            TEXT,
            Encoding::Utf16,
        );
        assert_eq!(&TEXT[placed[0].range.clone()], "2.5");
        assert_eq!(placed[0].severity, Severity::Error);
        assert_eq!(placed[0].message, "not assignable");
        assert_eq!(placed[0].origin, "ty · invalid-assignment");
    }

    #[test]
    fn columns_after_a_wide_character_are_read_in_the_negotiated_unit() {
        // "é" is two bytes and one UTF-16 unit: `z` is unit 11 or byte 12 of line 2.
        let wanted = |encoding, column| {
            place(
                &[diagnostic(
                    range((2, column), (2, column + 1)),
                    DiagnosticSeverity::WARNING,
                    "unbound",
                )],
                TEXT,
                encoding,
            )
        };
        assert_eq!(&TEXT[wanted(Encoding::Utf16, 11)[0].range.clone()], "z");
        assert_eq!(&TEXT[wanted(Encoding::Utf8, 12)[0].range.clone()], "z");
    }

    #[test]
    fn a_range_past_the_text_is_clamped_instead_of_panicking() {
        let placed = place(
            &[diagnostic(
                range((1, 9), (40, 4)),
                DiagnosticSeverity::HINT,
                "late",
            )],
            TEXT,
            Encoding::Utf16,
        );
        assert_eq!(placed[0].range.end, TEXT.len());
        // Wholly past the end there is no character left to underline.
        assert!(
            place(
                &[diagnostic(
                    range((9, 0), (40, 4)),
                    DiagnosticSeverity::HINT,
                    "late"
                )],
                TEXT,
                Encoding::Utf16
            )
            .is_empty()
        );
        assert_eq!(placed[0].severity, Severity::Info);
    }

    #[test]
    fn an_empty_range_underlines_a_character_so_it_shows() {
        let before = place(
            &[diagnostic(
                range((0, 3), (0, 3)),
                DiagnosticSeverity::ERROR,
                "e",
            )],
            TEXT,
            Encoding::Utf16,
        );
        assert_eq!(&TEXT[before[0].range.clone()], "i");
        // At the end of a line it takes the character before it.
        let at_end = place(
            &[diagnostic(
                range((0, 10), (0, 10)),
                DiagnosticSeverity::ERROR,
                "e",
            )],
            TEXT,
            Encoding::Utf16,
        );
        assert_eq!(&TEXT[at_end[0].range.clone()], "1");
        // Nothing to underline in an empty file.
        assert!(
            place(
                &[diagnostic(
                    range((0, 0), (0, 0)),
                    DiagnosticSeverity::ERROR,
                    "e"
                )],
                "",
                Encoding::Utf16
            )
            .is_empty()
        );
    }

    #[test]
    fn a_missing_source_or_code_is_left_out_of_the_origin() {
        let mut bare = diagnostic(range((0, 0), (0, 1)), DiagnosticSeverity::ERROR, "m");
        bare.source = None;
        assert_eq!(origin(&bare), "invalid-assignment");
        bare.code = Some(NumberOrString::Number(7));
        bare.source = Some("ty".into());
        assert_eq!(origin(&bare), "ty · 7");
        bare.code = None;
        assert_eq!(origin(&bare), "ty");
    }
}
