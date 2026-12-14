//! What inserting figures writes (`figure-insertion.ts`): a LaTeX `figure`
//! block per image, or a Markdown image (or link) per file, each set off
//! from the text around it by a blank line, and where the caret lands after.

/// The figure block's options (`FigureInsertOptions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FigureOptions {
    pub width: String,
    pub placement: String,
    pub caption: String,
    /// The first figure's label; the default derives one from the file.
    pub label: Option<String>,
}

/// The caption a figure gets until the writer gives one.
pub const DEFAULT_CAPTION: &str = "Describe the figure.";

impl Default for FigureOptions {
    fn default() -> Self {
        Self {
            width: "\\linewidth".into(),
            placement: "t".into(),
            caption: DEFAULT_CAPTION.into(),
            label: None,
        }
    }
}

/// Text to insert at a position, and where the caret goes in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insertion {
    pub text: String,
    pub cursor: usize,
}

/// `blocks` with the blank lines that set them off from `source` at
/// `position` (`blockInsertionText`).
fn block_insertion(source: &str, position: usize, blocks: &str) -> String {
    let (before, after) = source.split_at(position.min(source.len()));
    let prefix = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let suffix = if after.is_empty() {
        "\n"
    } else if after.starts_with("\n\n") {
        ""
    } else if after.starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{prefix}{blocks}{suffix}")
}

/// A label from the file's name: lowercase, runs of anything else dashed,
/// a converted copy's suffix dropped (`figureLabelFromPath`).
fn label_from_path(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or("figure");
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    let stem = stem.strip_suffix("-converted").unwrap_or(stem);
    let mut label = String::new();
    for c in stem.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            label.push(c);
        } else if !label.ends_with('-') {
            label.push('-');
        }
    }
    let label = label.trim_matches('-');
    if label.is_empty() {
        "figure".into()
    } else {
        label.into()
    }
}

/// A `figure` block for each of `paths` at `position`
/// (`latexFigureInsertion`): the caret lands after the caption.
pub fn latex_figures(
    source: &str,
    position: usize,
    paths: &[String],
    options: &FigureOptions,
) -> Insertion {
    let pick = |value: &str, fallback: &str| {
        let value = value.trim();
        if value.is_empty() {
            fallback.to_string()
        } else {
            value.to_string()
        }
    };
    let width = pick(&options.width, "\\linewidth");
    let placement = pick(&options.placement, "t");
    let caption = pick(&options.caption, DEFAULT_CAPTION);
    let blocks = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let path = path.replace('\\', "/");
            let base = options
                .label
                .as_deref()
                .map(str::trim)
                .filter(|label| !label.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("fig:{}", label_from_path(&path)));
            let label = if index > 0 {
                format!("{base}-{}", index + 1)
            } else {
                base
            };
            [
                format!("\\begin{{figure}}[{placement}]"),
                "  \\centering".into(),
                format!("  \\includegraphics[width={width}]{{\\detokenize{{{path}}}}}"),
                format!("  \\caption{{{caption}}}"),
                format!("  \\label{{{label}}}"),
                "\\end{figure}".into(),
            ]
            .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = block_insertion(source, position, &blocks);
    let cursor = text
        .find(&caption)
        .map_or(text.len(), |at| at + caption.len());
    Insertion { text, cursor }
}

/// `target` (project-relative) as a path from `from`'s folder
/// (`projectRelativePath`).
pub fn relative_to(from: &str, target: &str) -> String {
    let from = from.replace('\\', "/");
    let target = target.replace('\\', "/");
    let mut from: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let mut target: Vec<&str> = target.split('/').filter(|part| !part.is_empty()).collect();
    from.pop();
    while !from.is_empty() && !target.is_empty() && from[0] == target[0] {
        from.remove(0);
        target.remove(0);
    }
    let parts: Vec<&str> = from.iter().map(|_| "..").chain(target).collect();
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

const MARKDOWN_IMAGES: [&str; 5] = ["png", "jpg", "jpeg", "svg", "webp"];

/// Markdown assets' text and the offset it goes in at, which a list item can
/// move off the caret's line start (`MarkdownAssetEdit`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownInsertion {
    pub at: usize,
    pub text: String,
    /// Where the caret lands, from `at`: after the last asset.
    pub cursor: usize,
}

/// An image (or, for another file, a link) for each of `paths` in the
/// Markdown file `markdown`, for a caret on the line that starts at
/// `position` (`markdownAssetInsertion`): set off by blank lines before that
/// line, or, where the line is in a list item, kept in the item
/// (`list_item_insertion`).
pub fn markdown_assets(
    source: &str,
    position: usize,
    paths: &[String],
    markdown: &str,
) -> MarkdownInsertion {
    let assets = paths
        .iter()
        .map(|path| {
            let path = path.replace('\\', "/");
            let name = path.rsplit('/').next().unwrap_or("asset").to_string();
            let destination = relative_to(markdown, &path);
            let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase());
            if !extension.is_some_and(|ext| MARKDOWN_IMAGES.contains(&ext.as_str())) {
                return format!("[{name}](<{destination}>)");
            }
            let stem = match name.rfind('.') {
                Some(dot) if dot > 0 => &name[..dot],
                _ => name.as_str(),
            };
            // `replace(/[-_]+/g, " ")`: each run of dashes and underscores
            // becomes one space.
            let mut label = String::new();
            let mut in_run = false;
            for c in stem.chars() {
                if c == '-' || c == '_' {
                    if !in_run {
                        label.push(' ');
                    }
                    in_run = true;
                } else {
                    label.push(c);
                    in_run = false;
                }
            }
            let label = label.trim();
            let label = if label.is_empty() { "asset" } else { label };
            format!("![{label}](<{destination}>)")
        })
        .collect::<Vec<_>>();
    if let Some(edit) = list_item_insertion(source, position, &assets) {
        return edit;
    }
    let text = block_insertion(source, position, &assets.join("\n\n"));
    let cursor = text.len();
    MarkdownInsertion {
        at: position,
        text,
        cursor,
    }
}

/// A list item's first line (`listItemLine`): the indentation of the blocks
/// nested in the item (the column its text starts at, as CommonMark counts
/// it: one to four spaces after the marker, else one), and whether the item
/// has no text yet. A task item's box is part of its text.
struct ItemLine {
    indent: String,
    empty: bool,
}

fn leading_space(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn columns(space: &str) -> usize {
    space.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn thematic_break(line: &str) -> bool {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return false;
    }
    let Some(mark) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    rest.chars().all(|c| c == mark || c == ' ' || c == '\t')
        && rest.chars().filter(|c| *c == mark).count() >= 3
}

fn list_item_line(line: &str) -> Option<ItemLine> {
    if thematic_break(line) {
        return None;
    }
    let indent = leading_space(line);
    let rest = &line[indent.len()..];
    let marker = if rest.starts_with(['-', '+', '*']) {
        1
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !rest[digits..].starts_with(['.', ')']) {
            return None;
        }
        digits + 1
    };
    let after = &rest[marker..];
    let gap = leading_space(after).len();
    let text = &after[gap..];
    // `-x` and `1.5` start no item: the marker needs a space or the line's end after it.
    if !text.is_empty() && gap == 0 {
        return None;
    }
    let width = if !text.is_empty() && gap <= 4 { gap } else { 1 };
    let boxed = text.len() >= 3
        && text.starts_with('[')
        && matches!(text.as_bytes()[1], b' ' | b'x' | b'X')
        && text.as_bytes()[2] == b']'
        && matches!(text.as_bytes().get(3), None | Some(b' ' | b'\t'));
    let words = if boxed { &text[3..] } else { text };
    Some(ItemLine {
        indent: format!("{indent}{}", " ".repeat(marker + width)),
        empty: words.trim().is_empty(),
    })
}

/// A blank line, a heading, a quote, a fence, a separator or a list item:
/// each ends a paragraph above it.
fn ends_paragraph(line: &str) -> bool {
    let rest = line.trim_start_matches([' ', '\t']);
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    let heading = (1..=6).contains(&hashes)
        && matches!(rest[hashes..].chars().next(), None | Some(' ' | '\t'));
    line.trim().is_empty()
        || heading
        || rest.starts_with('>')
        || rest.starts_with("```")
        || rest.starts_with("~~~")
        || thematic_break(line)
        || list_item_line(line).is_some()
}

/// Where `assets` go for a caret on a list item's line
/// (`listItemInsertion`), so they stay in the item, as the visual editor
/// puts an image pasted there: on the line of an item with no text yet;
/// under the item's text (its first line and the lines its paragraph runs
/// on), at the column of that text, with a blank line between; and on the
/// line of a block nested in an item (its next paragraph, an image under its
/// text), before that line at its indentation. The plain rule, at the line's
/// start, would stand them at the left margin, where they end the list and
/// split it in two. `None` outside a list item.
fn list_item_insertion(
    source: &str,
    position: usize,
    assets: &[String],
) -> Option<MarkdownInsertion> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut from = 0;
    for line in source.split('\n') {
        lines.push((from, line));
        from += line.len() + 1;
    }
    let mut index = lines.len() - 1;
    while index > 0 && lines[index].0 > position {
        index -= 1;
    }
    for at in (0..=index).rev() {
        let (from, line) = lines[at];
        if let Some(item) = list_item_line(line) {
            if item.empty && at == index {
                let gap = if line.ends_with([' ', '\t']) { "" } else { " " };
                let text = format!("{gap}{}", assets.join(&format!("\n\n{}", item.indent)));
                let cursor = text.len();
                return Some(MarkdownInsertion {
                    at: from + line.len(),
                    text,
                    cursor,
                });
            }
            let mut last = at;
            while last + 1 < lines.len() && !ends_paragraph(lines[last + 1].1) {
                last += 1;
            }
            let text: String = assets
                .iter()
                .map(|asset| format!("\n\n{}{asset}", item.indent))
                .collect();
            let cursor = text.len();
            return Some(MarkdownInsertion {
                at: lines[last].0 + lines[last].1.len(),
                text,
                cursor,
            });
        }
        if ends_paragraph(line) {
            break;
        }
    }
    let own = lines[index].1;
    let indent = leading_space(own);
    if own.trim().is_empty() || indent.is_empty() {
        return None;
    }
    for &(_, line) in lines[..index].iter().rev() {
        if line.trim().is_empty() {
            continue;
        }
        if list_item_line(line).is_some_and(|item| columns(&item.indent) <= columns(indent)) {
            let blocks = assets
                .iter()
                .map(|asset| format!("{indent}{asset}"))
                .collect::<Vec<_>>()
                .join("\n\n");
            let text = block_insertion(source, position, &blocks);
            let cursor = text.len();
            return Some(MarkdownInsertion {
                at: position,
                text,
                cursor,
            });
        }
        if columns(leading_space(line)) < columns(indent) {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|path| path.to_string()).collect()
    }

    #[test]
    fn a_figure_block_is_set_off_by_blank_lines_and_the_caret_lands_after_its_caption() {
        let source = "Intro.\nMore.";
        let edit = latex_figures(
            source,
            7,
            &paths(&["figures/My Plot-converted.pdf"]),
            &FigureOptions::default(),
        );
        assert_eq!(
            edit.text,
            "\n\\begin{figure}[t]\n  \\centering\n  \\includegraphics[width=\\linewidth]{\\detokenize{figures/My Plot-converted.pdf}}\n  \\caption{Describe the figure.}\n  \\label{fig:my-plot}\n\\end{figure}\n\n"
        );
        // The Tauri app's latexFigureInsertion gives the same text, its
        // cursorOffset 144: just after the caption.
        assert_eq!(edit.cursor, 144);
    }

    #[test]
    fn several_figures_number_their_labels_after_the_first() {
        let options = FigureOptions {
            width: " 0.5\\linewidth ".into(),
            placement: "".into(),
            caption: "Results".into(),
            label: Some("fig:results".into()),
        };
        let edit = latex_figures("", 0, &paths(&["a.png", "b.png"]), &options);
        assert!(edit.text.starts_with("\\begin{figure}[t]"));
        assert!(edit.text.contains("[width=0.5\\linewidth]"));
        assert!(edit.text.contains("\\label{fig:results}\n"));
        assert!(edit.text.contains("\\label{fig:results-2}\n"));
        assert!(edit.text.ends_with("\\end{figure}\n"));
        assert_eq!(edit.cursor, 109);
    }

    #[test]
    fn a_markdown_file_links_its_assets_relative_to_itself() {
        let edit = markdown_assets(
            "# Notes\n",
            8,
            &paths(&["figures/loss_curve-v2.png", "data/table.csv"]),
            "notes/week1.md",
        );
        assert_eq!(
            edit.text,
            "\n![loss curve v2](<../figures/loss_curve-v2.png>)\n\n[table.csv](<../data/table.csv>)\n"
        );
        assert_eq!(relative_to("README.md", "figures/a.png"), "figures/a.png");
        assert_eq!(relative_to("notes/a.md", "notes/b.png"), "b.png");
    }

    // An image pasted on a list item's line stood at the left margin above
    // the item, which ended the list and split it in two; it stays in the
    // item, where the visual editor puts it.
    #[test]
    fn an_image_pasted_on_a_list_items_line_stays_in_the_item() {
        let image = "![screenshot](<figures/screenshot.png>)";
        let pasted = |source: &str, line: usize| {
            let position: usize = source
                .split('\n')
                .take(line)
                .map(|text| text.len() + 1)
                .sum();
            let edit = markdown_assets(
                source,
                position,
                &paths(&["figures/screenshot.png"]),
                "notes.md",
            );
            assert!(edit.text[..edit.cursor].trim_end().ends_with(image));
            format!("{}{}{}", &source[..edit.at], edit.text, &source[edit.at..])
        };
        assert_eq!(
            pasted("- 第一项\n- 第二项\n\n段落。\n", 0),
            format!("- 第一项\n\n  {image}\n- 第二项\n\n段落。\n")
        );
        assert_eq!(
            pasted("1. Setup\n   - [ ] Install\n2. Run\n", 1),
            format!("1. Setup\n   - [ ] Install\n\n     {image}\n2. Run\n")
        );
        assert_eq!(
            pasted("- A long item\n  that wraps\n- Next\n", 1),
            format!("- A long item\n  that wraps\n\n  {image}\n- Next\n")
        );
        assert_eq!(
            pasted("- 第一项\n- \n", 1),
            format!("- 第一项\n- {image}\n")
        );
        assert_eq!(
            pasted("- 第一项\n\n  ![first](<figures/first.png>)\n", 2),
            format!("- 第一项\n\n  {image}\n\n  ![first](<figures/first.png>)\n")
        );
        assert_eq!(
            pasted("- 第一项\n\n段落。\n", 2),
            format!("- 第一项\n\n{image}\n\n段落。\n")
        );
    }
}
