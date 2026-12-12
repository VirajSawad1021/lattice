//! The sections the Annotations panel groups a file's notes under
//! (`sectionsOf` in `editor-comments-panel.tsx`): read from the file's own
//! headings, so the groups follow the text as it is now.

use std::sync::LazyLock;

use regex::Regex;

/// The top-level headings of `source`, as the panel groups notes under them
/// (`sectionsOf`): chapters when it has them, else sections, numbered as
/// LaTeX numbers them (a starred one has none); Markdown's top headings for
/// Markdown. Each is its byte offset and its label.
pub fn sections_of(source: &str, path: &str) -> Vec<(usize, String)> {
    static MARKDOWN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^(#{1,2})\s+(.+)$").unwrap());
    static LATEX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(chapter|section)(\*?)\{([^{}]*)\}").unwrap());
    let lower = path.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        let headings: Vec<_> = MARKDOWN.captures_iter(source).collect();
        let Some(top) = headings.iter().map(|found| found[1].len()).min() else {
            return Vec::new();
        };
        return headings
            .iter()
            .filter(|found| found[1].len() == top)
            .map(|found| (found.get(0).unwrap().start(), found[2].trim().to_string()))
            .collect();
    }
    let commands: Vec<_> = LATEX.captures_iter(source).collect();
    let level = if commands.iter().any(|found| &found[1] == "chapter") {
        "chapter"
    } else {
        "section"
    };
    let mut number = 0;
    commands
        .iter()
        .filter(|found| &found[1] == level)
        .map(|found| {
            let title = found[3].split_whitespace().collect::<Vec<_>>().join(" ");
            let offset = found.get(0).unwrap().start();
            if !found[2].is_empty() {
                return (offset, title);
            }
            number += 1;
            (offset, format!("§{number} {title}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_number_as_latex_numbers_them() {
        let source = "\\section{Intro}\ntext\n\\section*{Aside}\n\\section{Method}\n";
        let sections = sections_of(source, "main.tex");
        let labels: Vec<_> = sections.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(labels, ["§1 Intro", "Aside", "§2 Method"]);
        let chapters = sections_of("\\chapter{One}\\section{A}\\chapter{Two}", "book.tex");
        assert_eq!(chapters.len(), 2);
        let markdown = sections_of("# Title\n## Sub\n# Next\n", "notes.md");
        assert_eq!(
            markdown
                .iter()
                .map(|(_, label)| label.as_str())
                .collect::<Vec<_>>(),
            ["Title", "Next"]
        );
    }
}
