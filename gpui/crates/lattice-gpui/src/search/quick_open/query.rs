//! Quick open's query grammar: `:42` for a line of the file on screen,
//! `name:42` for a file at a line, and `@` for sections and labels.

/// `:42`, a line of the file on screen.
pub(super) fn line_only(query: &str) -> Option<u32> {
    let digits = query.strip_prefix(':')?;
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// `name:42`, a path query that opens at a line: the path part and the
/// line.
pub(super) fn path_with_line(query: &str) -> (&str, Option<u32>) {
    if let Some((path, line)) = query.rsplit_once(':')
        && !path.is_empty()
        && !line.is_empty()
        && line.chars().all(|c| c.is_ascii_digit())
        && let Ok(line) = line.parse()
    {
        return (path.trim(), Some(line));
    }
    (query, None)
}

/// The part of the query a row's text was matched against, without its
/// prefix or line.
pub(super) fn matched_query(query: &str) -> &str {
    match query.strip_prefix('@') {
        Some(rest) => rest.trim(),
        None => path_with_line(query).0.trim(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_query_is_digits_after_a_colon() {
        assert_eq!(line_only(":42"), Some(42));
        assert_eq!(line_only(":"), None);
        assert_eq!(line_only(":4x"), None);
        assert_eq!(line_only("main:4"), None);
    }

    #[test]
    fn a_path_query_may_end_at_a_line() {
        assert_eq!(path_with_line("main.tex:12"), ("main.tex", Some(12)));
        assert_eq!(path_with_line("main.tex"), ("main.tex", None));
        assert_eq!(path_with_line("main.tex:"), ("main.tex:", None));
        assert_eq!(matched_query("@ intro"), "intro");
        assert_eq!(matched_query("intro:3"), "intro");
    }
}
