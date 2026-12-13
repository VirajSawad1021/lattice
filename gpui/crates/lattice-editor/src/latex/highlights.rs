//! Highlights in LaTeX source, the Tauri app's `latex-highlights.ts`: the
//! `\latticehl{FFF1A6}{…}` the selection toolbar writes (lattice#1476), the
//! `\colorbox[HTML]{FFF1A6}{…}` it wrote before, a
//! `\colorbox{yellow}{…}` typed by hand, and soul's `\hl{…}` (coloured by
//! `\sethlcolor`, which this does not follow). Pure text, so the toolbar,
//! its Remove, the paint and the Annotations panel read highlights the same
//! way. Offsets are bytes; every pattern is ASCII.

use std::ops::Range;

use crate::text_edit::{Replace, TextEdit, map_pos};

mod breakable;

pub use breakable::{Breakable, breakable_in, breakable_lines, defines_breakable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LatexHighlight {
    /// The command's backslash.
    pub from: usize,
    /// Just past the closing brace.
    pub to: usize,
    /// The highlighted text, inside the last pair of braces.
    pub content_from: usize,
    pub content_to: usize,
    /// `#RRGGBB` for an HTML colour, a colour name as written, or `None` for
    /// `\hl`.
    pub color: Option<String>,
    /// A `\colorbox`: one box TeX never breaks across lines.
    pub boxed: bool,
}

const COLORBOX: &[u8] = b"\\colorbox";
const LATTICEHL: &[u8] = b"\\latticehl";
const HL: &[u8] = b"\\hl";

/// How far from a selection a highlight's ends may lie.
const REACH: usize = 4000;

fn group_end(text: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut index = open;
    while index < text.len() {
        match text[index] {
            b'\\' => index += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn skip_space(text: &[u8], mut index: usize) -> usize {
    while matches!(text.get(index), Some(b' ' | b'\t')) {
        index += 1;
    }
    index
}

/// Whether a highlight command starts at `at` (not `\hline` and its like).
fn command_at(text: &[u8], at: usize) -> Option<usize> {
    let rest = &text[at..];
    let length = [COLORBOX, LATTICEHL, HL]
        .into_iter()
        .find(|command| rest.starts_with(command))?
        .len();
    match rest.get(length) {
        Some(next) if next.is_ascii_alphabetic() || *next == b'@' => None,
        _ => Some(length),
    }
}

/// The highlight whose command starts at `from`.
fn highlight_from(text: &str, from: usize) -> Option<LatexHighlight> {
    let bytes = text.as_bytes();
    // `\\colorbox` is a line break followed by the word.
    let mut slashes = 0;
    while from > slashes && bytes[from - 1 - slashes] == b'\\' {
        slashes += 1;
    }
    if slashes % 2 == 1 {
        return None;
    }
    let length = command_at(bytes, from)?;
    let boxed = length == COLORBOX.len();
    let mut index = skip_space(bytes, from + length);
    let mut color = None;
    if length != HL.len() {
        // `\latticehl`'s colour is always HTML.
        let mut model = if boxed { "" } else { "HTML" };
        if boxed && bytes.get(index) == Some(&b'[') {
            let close = index + bytes[index..].iter().position(|&b| b == b']')?;
            model = text[index + 1..close].trim();
            index = skip_space(bytes, close + 1);
        }
        if bytes.get(index) != Some(&b'{') {
            return None;
        }
        let spec_end = group_end(bytes, index)?;
        let spec = text[index + 1..spec_end - 1].trim();
        let hex = spec.len() == 6 && spec.bytes().all(|b| b.is_ascii_hexdigit());
        color = Some(if model.eq_ignore_ascii_case("html") && hex {
            format!("#{}", spec.to_ascii_uppercase())
        } else {
            spec.to_string()
        });
        index = skip_space(bytes, spec_end);
    }
    if bytes.get(index) != Some(&b'{') {
        return None;
    }
    let to = group_end(bytes, index)?;
    Some(LatexHighlight {
        from,
        to,
        content_from: index + 1,
        content_to: to - 1,
        color,
        boxed,
    })
}

/// Every highlight in `text`, in order; a highlight nested in another
/// follows it.
pub fn latex_highlights(text: &str) -> Vec<LatexHighlight> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = bytes[at..].iter().position(|&b| b == b'\\') {
        let start = at + offset;
        if command_at(bytes, start).is_some()
            && let Some(highlight) = highlight_from(text, start)
        {
            found.push(highlight);
        }
        at = start + 1;
    }
    found
}

/// The innermost highlight around `range`: one whose text holds the
/// selection, or whose command the selection covers exactly. It reads only
/// the text near the selection.
pub fn highlight_around(doc: &str, range: Range<usize>) -> Option<LatexHighlight> {
    let mut offset = range.start.saturating_sub(REACH);
    while !doc.is_char_boundary(offset) {
        offset -= 1;
    }
    let mut end_at = (range.end + REACH).min(doc.len());
    while !doc.is_char_boundary(end_at) {
        end_at += 1;
    }
    let text = &doc[offset..end_at];
    let bytes = text.as_bytes();
    let (start, end) = (range.start - offset, range.end - offset);
    let mut at = start.min(bytes.len().saturating_sub(1));
    loop {
        let candidate = (0..=at.min(bytes.len().saturating_sub(1)))
            .rev()
            .find(|&index| bytes[index] == b'\\' && command_at(bytes, index).is_some())?;
        if let Some(found) = highlight_from(text, candidate)
            && ((found.content_from <= start && end <= found.content_to)
                || (found.from == start && found.to == end))
        {
            return Some(LatexHighlight {
                from: found.from + offset,
                to: found.to + offset,
                content_from: found.content_from + offset,
                content_to: found.content_to + offset,
                color: found.color,
                boxed: found.boxed,
            });
        }
        if candidate == 0 {
            return None;
        }
        at = candidate - 1;
    }
}

/// The command that opens a highlight of `color` (`#RRGGBB`, or a name):
/// `\latticehl` for an HTML colour where `breakable`, else a `\colorbox`.
pub fn highlight_opening(color: &str, breakable: bool) -> String {
    let trimmed = color.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let is_hex = (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    if is_hex && breakable {
        format!("\\latticehl{{{}}}{{", hex[..6].to_ascii_uppercase())
    } else if is_hex {
        format!("\\colorbox[HTML]{{{}}}{{", hex[..6].to_ascii_uppercase())
    } else {
        format!(
            "\\colorbox{{{}}}{{",
            if trimmed.is_empty() {
                "yellow"
            } else {
                trimmed
            }
        )
    }
}

/// Whether a highlight around the selection `range` of `doc` would leave
/// its braces unbalanced: the selection holds a `{` without its `}` or the
/// other way round, as one that starts on an older highlight's `{` and ends
/// inside its text does, or its ends fall where the highlight's own braces
/// would be read as something else: just after a backslash, on the end of a
/// backslash it holds, or inside a comment.
pub fn crosses_braces(doc: &str, range: Range<usize>) -> bool {
    let bytes = doc.as_bytes();
    let mut at = doc[..range.start].rfind('\n').map_or(0, |at| at + 1);
    while at < range.start {
        match bytes[at] {
            b'\\' => at += 1,
            b'%' => return true,
            _ => {}
        }
        at += 1;
    }
    if at > range.start {
        return true;
    }
    let mut depth = 0usize;
    while at < range.end {
        match bytes[at] {
            b'\\' => at += 1,
            b'%' => match bytes[at..range.end].iter().position(|&b| b == b'\n') {
                Some(newline) => at += newline,
                None => return true,
            },
            b'{' => depth += 1,
            b'}' if depth == 0 => return true,
            b'}' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    at > range.end || depth != 0
}

/// The highlight colours a source already uses, most used first.
pub fn document_colors(source: &str) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for highlight in latex_highlights(source) {
        let Some(hex) = highlight.color.map(|color| color.to_ascii_uppercase()) else {
            continue;
        };
        if hex.len() != 7 || !hex.starts_with('#') {
            continue;
        }
        match counts.iter_mut().find(|(color, _)| *color == hex) {
            Some((_, count)) => *count += 1,
            None => counts.push((hex, 1)),
        }
    }
    counts.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    counts.into_iter().map(|(hex, _)| hex).collect()
}

/// The toolbar's Highlight (`color`) or Remove highlight (`None`) on the
/// selection `range` (`applySourceSelectionEdit`): Remove takes off the
/// highlight around the selection; a colour chosen for a whole highlight
/// recolours it rather than nesting another inside; any other selection is
/// wrapped. `None` when there is nothing to do.
///
/// A highlight is a `\latticehl` wherever the document then defines it: it
/// did, or the same edit adds the definition to its preamble. With
/// [`Breakable::Unplaced`] a new highlight is a `\colorbox` and a recoloured
/// one stays one: a highlight that overflows beats a build that fails.
pub fn highlight_edit(
    doc: &str,
    range: Range<usize>,
    color: Option<&str>,
    breakable: &Breakable,
) -> Option<TextEdit> {
    let around = highlight_around(doc, range.clone());
    let whole = around.as_ref().is_some_and(|around| {
        (around.content_from == range.start && around.content_to == range.end)
            || (around.from == range.start && around.to == range.end)
    });
    let target = if color.is_none() || whole {
        around
    } else {
        None
    };
    let Some(color) = color else {
        let target = target?;
        let changes = vec![
            Replace::new(target.from..target.content_from, ""),
            Replace::new(target.content_to..target.to, ""),
        ];
        let anchor = map_pos(&changes, target.content_from, 1);
        let head = map_pos(&changes, target.content_to, -1);
        return Some(TextEdit {
            changes,
            anchor,
            head,
        });
    };
    let from = target.as_ref().map_or(range.start, |target| target.from);
    // The definition goes in the preamble, before what is highlighted.
    let preamble = match breakable {
        Breakable::Missing(lines) | Breakable::Outdated(lines) if lines.range.end <= from => {
            Some(lines.clone())
        }
        _ => None,
    };
    let defined =
        preamble.is_some() || matches!(breakable, Breakable::Defined | Breakable::Outdated(_));
    let Some(target) = target else {
        if crosses_braces(doc, range.clone()) {
            return None;
        }
        let opening = highlight_opening(color, defined);
        let mut edit = super::format_toggle::wrap_range(doc, range, &opening, "}");
        if let Some(lines) = preamble.filter(|_| opening.starts_with("\\latticehl")) {
            edit.anchor = edit.anchor + lines.insert.len() - lines.range.len();
            edit.head = edit.head + lines.insert.len() - lines.range.len();
            edit.changes.insert(0, lines);
        }
        return Some(edit);
    };
    let already = doc.as_bytes()[target.from..].starts_with(LATTICEHL);
    let opening = highlight_opening(color, defined || already);
    let mut changes = vec![Replace::new(
        target.from..target.content_from,
        opening.clone(),
    )];
    if let Some(lines) = preamble.filter(|_| opening.starts_with("\\latticehl")) {
        changes.insert(0, lines);
    }
    let anchor = map_pos(&changes, target.content_from, 1);
    let head = map_pos(&changes, target.content_to, -1);
    Some(TextEdit {
        changes,
        anchor,
        head,
    })
}

/// How a highlight is painted in the source (`latex-highlight-paint.ts`):
/// its text on its paper tint under the paper's black ink in a light
/// editor, as it prints; in a dark one a wash at 18% and a 2px underline at
/// 75% in its colour, since a pastel block would put light ink on a light
/// ground; and the `\colorbox[HTML]{…}{` wrapper and closing brace receding
/// at 45% behind a swatch of its colour. An `[HTML]` colour and xcolor's
/// base names are painted, the light editor's ink turning #FAFAFA on a fill
/// it would not read on (`inline_colors::ink_on`); another colour and soul's
/// `\hl` are the document's to say.
/// `text` is the document from `offset` on, the stretch around what the
/// editor shows.
///
/// A `\latticehl` wraps as prose does, so it is painted on every row.
/// A `\colorbox` is one box TeX never breaks across lines (lattice#1327),
/// so its text is painted only while it stands on one row of the editor:
/// `breaks` says whether the bytes from its first character to the start of
/// its last lie on different rows (the editor soft-wrapped it). A broken box
/// keeps its swatch and receding wrapper but no paint, rather than a
/// highlighter wrapping from row to row as nothing in the PDF does.
pub fn paint(
    text: &str,
    offset: usize,
    dark: bool,
    breaks: impl Fn(Range<usize>) -> bool,
) -> HighlightPaint {
    use crate::decorations::{Highlight, Mark, MarkStyle, Underline};
    let mut washes = Vec::new();
    let mut marks = Vec::new();
    let mut swatches = Vec::new();
    let mut boxes = Vec::new();
    let wrapper = MarkStyle {
        fade: Some(0.55),
        ..MarkStyle::default()
    };
    for mut highlight in latex_highlights(text) {
        highlight.from += offset;
        highlight.content_from += offset;
        highlight.content_to += offset;
        highlight.to += offset;
        // An HTML colour, or one of xcolor's base names (`\colorbox{yellow}`),
        // as the Visual page fills it.
        let Some(value) =
            highlight
                .color
                .as_deref()
                .and_then(|color| match color.strip_prefix('#') {
                    Some(hex) if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        u32::from_str_radix(hex, 16).ok()
                    }
                    Some(_) => None,
                    None => crate::latex::inline_colors::base_color(color),
                })
        else {
            continue;
        };
        let tint: gpui::Hsla = gpui::rgb(value).into();
        swatches.push(crate::inline_texts::InlineText::swatch(
            highlight.from,
            tint,
        ));
        marks.push(Mark {
            range: highlight.from..highlight.content_from,
            style: wrapper,
        });
        marks.push(Mark {
            range: highlight.content_to..highlight.to,
            style: wrapper,
        });
        if highlight.content_to <= highlight.content_from {
            continue;
        }
        let range = highlight.content_from..highlight.content_to;
        if highlight.boxed {
            let last = text[..highlight.content_to - offset]
                .char_indices()
                .next_back()
                .map_or(highlight.content_from, |(at, _)| at + offset);
            let broken = breaks(highlight.content_from..last);
            boxes.push((range.clone(), broken));
            if broken {
                continue;
            }
        }
        if dark {
            washes.push(Highlight {
                range: range.clone(),
                color: tint.opacity(0.18),
            });
            marks.push(Mark {
                range,
                style: MarkStyle {
                    underline: Some(Underline {
                        color: tint.opacity(0.75),
                        wavy: false,
                        thickness: gpui::px(2.),
                    }),
                    ..MarkStyle::default()
                },
            });
        } else {
            washes.push(Highlight {
                range: range.clone(),
                color: tint,
            });
            marks.push(Mark {
                range,
                style: MarkStyle {
                    color: Some(gpui::rgb(crate::latex::inline_colors::ink_on(value)).into()),
                    ..MarkStyle::default()
                },
            });
        }
    }
    HighlightPaint {
        washes,
        marks,
        swatches,
        boxes,
    }
}

/// What [`paint`] lays over the source: the washes under the highlighted
/// words, the marks on them and on the receding wrappers, and the swatch
/// before each wrapper.
#[derive(Debug, Default)]
pub struct HighlightPaint {
    pub washes: Vec<crate::decorations::Highlight>,
    pub marks: Vec<crate::decorations::Mark>,
    pub swatches: Vec<crate::inline_texts::InlineText>,
    /// Each painted box's text and whether it was broken across rows, so a
    /// wrap that changes either is painted again.
    pub boxes: Vec<(Range<usize>, bool)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_are_read_with_their_colours() {
        let text = r"a \colorbox[HTML]{fff1a6}{one} \hl{two} \hline \colorbox{yellow}{three}";
        let found = latex_highlights(text);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].color.as_deref(), Some("#FFF1A6"));
        assert_eq!(&text[found[0].content_from..found[0].content_to], "one");
        assert_eq!(found[1].color, None);
        assert_eq!(found[2].color.as_deref(), Some("yellow"));
        assert_eq!(document_colors(text), vec!["#FFF1A6".to_string()]);
    }

    fn at(text: &str, quote: &str) -> Range<usize> {
        let start = text.find(quote).unwrap();
        start..start + quote.len()
    }

    #[test]
    fn highlight_wraps_recolours_and_comes_off() {
        let doc = "a word";
        let edit = highlight_edit(doc, 2..6, Some("#FFF1A6"), &Breakable::Defined).unwrap();
        let after = edit.apply(doc);
        assert_eq!(after, r"a \latticehl{FFF1A6}{word}");
        assert_eq!(&after[edit.anchor..edit.head], "word");
        let word = at(&after, "word");
        let around = highlight_around(&after, word.clone()).unwrap();
        assert_eq!(around.color.as_deref(), Some("#FFF1A6"));
        assert!(!around.boxed);
        let recolored = highlight_edit(&after, word.clone(), Some("#D3E4FF"), &Breakable::Unplaced)
            .unwrap()
            .apply(&after);
        assert_eq!(recolored, r"a \latticehl{D3E4FF}{word}");
        let removed = highlight_edit(&after, word, None, &Breakable::Unplaced).unwrap();
        assert_eq!(removed.apply(&after), doc);
        assert!(highlight_edit(doc, 2..6, None, &Breakable::Defined).is_none());
    }

    #[test]
    fn a_selection_crossing_a_brace_is_not_wrapped() {
        // LATA-174: from an older highlight's `{` to the middle of its text.
        let doc = r"a \colorbox[HTML]{FFE58F}{this phrase was highlighted} b";
        let start = doc.find("{this").unwrap();
        let sloppy = start..doc.find("lighted").unwrap();
        assert!(crosses_braces(doc, sloppy.clone()));
        assert!(highlight_edit(doc, sloppy, Some("#FFE2C2"), &Breakable::Defined).is_none());
        let inside = at(doc, "phrase was");
        assert!(!crosses_braces(doc, inside.clone()));
        assert!(highlight_edit(doc, inside, Some("#FFE2C2"), &Breakable::Defined).is_some());
        // Its text exactly, or the whole command, is recoloured as before.
        let text = at(doc, "this phrase was highlighted");
        let recolored = highlight_edit(doc, text, Some("#FFE2C2"), &Breakable::Defined).unwrap();
        assert_eq!(
            recolored.apply(doc),
            r"a \latticehl{FFE2C2}{this phrase was highlighted} b"
        );
        let whole = doc.find(r"\colorbox").unwrap()..doc.find(" b").unwrap();
        assert!(highlight_edit(doc, whole, Some("#FFE2C2"), &Breakable::Defined).is_some());
        // A closing brace alone, whole groups, and escaped or commented braces.
        let mixed = "x} y \\textbf{z} \\{ \\} w % {\nv";
        assert!(crosses_braces(mixed, 0..2));
        assert!(!crosses_braces(mixed, 3..mixed.len()));
        // The highlight's own braces must not land after a backslash or in a
        // comment (the reviewer's cases).
        let crossing = |doc: &str, selected: &str| crosses_braces(doc, at(doc, selected));
        assert!(crossing(r"a \{b\} c", r"{b\}"));
        assert!(crossing(r"a b\ c", r"a b\"));
        assert!(crossing("text % note", "text % no"));
        assert!(crossing("x % a {\nb} y", "{\nb}"));
        assert!(!crossing(r"a \{b\} c", r"a \{b\}"));
        assert!(!crossing("text % note\nnext", "text % note\nnext"));
        assert!(!crossing(r"a \\ b", r"a \\"));
    }

    #[test]
    fn a_new_highlight_is_a_colorbox_where_latticehl_cannot_be_defined() {
        // A chapter whose root lacks the definition: a box that overflows
        // beats \latticehl failing the build.
        let doc = "a long word";
        let range = at(doc, "long word");
        let edit =
            highlight_edit(doc, range.clone(), Some("#FFD6E4"), &Breakable::Unplaced).unwrap();
        let after = edit.apply(doc);
        assert_eq!(after, r"a \colorbox[HTML]{FFD6E4}{long word}");
        assert_eq!(&after[edit.anchor..edit.head], "long word");
        // Once its root defines it, the same highlight is a \latticehl.
        let defined = highlight_edit(doc, range, Some("#FFD6E4"), &Breakable::Defined).unwrap();
        assert_eq!(defined.apply(doc), r"a \latticehl{FFD6E4}{long word}");
    }

    #[test]
    fn an_old_colorbox_still_reads_comes_off_and_upgrades_only_where_defined() {
        let doc = r"a \colorbox[HTML]{FFF1A6}{word} b";
        let word = at(doc, "word");
        let found = highlight_around(doc, word.clone()).unwrap();
        assert!(found.boxed);
        assert_eq!(found.color.as_deref(), Some("#FFF1A6"));
        let removed = highlight_edit(doc, word.clone(), None, &Breakable::Unplaced).unwrap();
        assert_eq!(removed.apply(doc), "a word b");
        // Nothing here or in a root defines \latticehl: the recolour keeps
        // the box, which compiles.
        let kept =
            highlight_edit(doc, word.clone(), Some("#D3E4FF"), &Breakable::Unplaced).unwrap();
        assert_eq!(kept.apply(doc), r"a \colorbox[HTML]{D3E4FF}{word} b");
        let upgraded = highlight_edit(doc, word, Some("#D3E4FF"), &Breakable::Defined).unwrap();
        assert_eq!(upgraded.apply(doc), r"a \latticehl{D3E4FF}{word} b");
    }

    #[test]
    fn a_highlight_paints_its_text_and_fades_its_wrapper() {
        let text = r"a \colorbox[HTML]{FFF1A6}{word} \hl{other}";
        let HighlightPaint {
            washes,
            marks,
            swatches,
            ..
        } = paint(text, 0, false, |_| false);
        let word = text.find("word").unwrap();
        assert_eq!(washes.len(), 1);
        assert_eq!(washes[0].range, word..word + 4);
        let shifted = paint(&text[1..], 1, false, |_| false);
        assert_eq!(shifted.washes[0].range, word..word + 4);
        assert_eq!(washes[0].color, gpui::rgb(0xFFF1A6).into());
        assert_eq!(
            marks
                .iter()
                .filter(|mark| mark.style.fade.is_some())
                .count(),
            2
        );
        let dark = paint(text, 0, true, |_| false);
        assert!(dark.washes[0].color.a < 0.2);
        // One swatch, before the `\colorbox` (soul's `\hl` has no colour of
        // its own to show), in the highlight's colour.
        assert_eq!(swatches.len(), 1);
        assert_eq!(swatches[0].offset, text.find(r"\colorbox").unwrap());
        assert_eq!(shifted.swatches[0].offset, swatches[0].offset);
        assert_eq!(
            swatches[0].look,
            crate::inline_texts::InlineLook::Swatch(gpui::rgb(0xFFF1A6).into())
        );
    }

    #[test]
    fn a_latticehl_is_painted_on_every_row_it_wraps_to() {
        let text = r"ab \latticehl{FFD6E4}{one two three}";
        let paint = paint(text, 0, false, |_| true);
        assert_eq!(paint.washes.len(), 1);
        assert_eq!(&text[paint.washes[0].range.clone()], "one two three");
        assert!(paint.boxes.is_empty());
        assert_eq!(paint.swatches.len(), 1);
    }

    #[test]
    fn a_named_colorbox_is_painted_with_ink_that_reads_on_it() {
        let text = r"\colorbox{yellow}{sun} \colorbox{blue}{sea} \colorbox{myaccent}{mine}";
        let paint = paint(text, 0, false, |_| false);
        let painted: Vec<&str> = paint
            .washes
            .iter()
            .map(|wash| &text[wash.range.clone()])
            .collect();
        assert_eq!(painted, vec!["sun", "sea"]);
        assert_eq!(paint.swatches.len(), 2);
        let ink = |word: &str| {
            let at = text.find(word).unwrap();
            paint
                .marks
                .iter()
                .find(|mark| mark.range == (at..at + word.len()))
                .and_then(|mark| mark.style.color)
        };
        assert_eq!(ink("sun"), Some(gpui::rgb(0x242426).into()));
        assert_eq!(ink("sea"), Some(gpui::rgb(0xFAFAFA).into()));
    }

    #[test]
    fn a_colorbox_is_painted_only_while_it_stands_on_one_row() {
        // Rows of 12 bytes: the box's text "one two" (27..34) sits on the
        // third.
        let text = r"ab \colorbox[HTML]{FFF1A6}{one two} \hl{a soul highlight}";
        let rows = |row: usize| move |range: Range<usize>| range.start / row != range.end / row;
        let content = text.find("one").unwrap();
        let whole = paint(text, 0, false, rows(12));
        assert_eq!(content / 12, (content + 6) / 12, "the box fits a row");
        assert_eq!(whole.washes.len(), 1);
        assert_eq!(whole.boxes, vec![(content..content + 7, false)]);
        // Narrower rows split "one two": TeX never breaks a box, so its text
        // is not painted as a highlighter wrapping onto the next row; its
        // swatch and receding wrapper stay.
        let broken = paint(text, 0, false, rows(content + 4));
        assert!(broken.washes.is_empty());
        assert_eq!(broken.boxes, vec![(content..content + 7, true)]);
        assert_eq!(broken.swatches.len(), 1);
        assert_eq!(
            broken
                .marks
                .iter()
                .filter(|mark| mark.style.fade.is_some())
                .count(),
            2
        );
        assert!(broken.marks.iter().all(|mark| mark.style.fade.is_some()));
        // Soul's \hl breaks across lines in TeX too; it stays the document's
        // to colour (\sethlcolor), unpainted wherever it wraps.
        let soul = text.find("a soul").unwrap();
        let all_rows = paint(text, 0, false, |_| true);
        assert!(all_rows.washes.iter().all(|wash| wash.range.start < soul));
        assert!(all_rows.marks.iter().all(|mark| mark.range.end <= soul));
        assert!(all_rows.boxes.iter().all(|(range, _)| range.end <= soul));
    }
}
