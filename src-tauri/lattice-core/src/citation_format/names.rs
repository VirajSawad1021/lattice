//! A person's name in a BibTeX `author` or `editor` list, split by BibTeX's
//! own rules (First von Last, von Last, First, and the Jr form) so a writer's
//! chosen order can be applied to every entry the same way.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NameOrder {
    /// `Raffel, Colin`
    #[default]
    LastFirst,
    /// `Colin Raffel`
    FirstLast,
    /// Whatever the source wrote.
    AsWritten,
}

/// `names` (the inside of an `author` field) with every name in `order`.
/// A name that is one braced group, or `others`, is an institution or the
/// list's tail and is never split.
pub fn reorder(names: &str, order: NameOrder) -> String {
    if order == NameOrder::AsWritten {
        return names.to_string();
    }
    split_top_level(names, |rest| word_at(rest, "and"))
        .into_iter()
        .map(|name| reorder_one(name.trim(), order))
        .collect::<Vec<_>>()
        .join(" and ")
}

fn reorder_one(name: &str, order: NameOrder) -> String {
    if name.is_empty() || name == "others" || (name.starts_with('{') && closes_at_end(name)) {
        return name.to_string();
    }
    let parts: Vec<&str> = split_top_level(name, |rest| rest.starts_with(',').then_some(1));
    let (first, von_last, jr) = match parts.as_slice() {
        [von_last, first] => (words(first), words(von_last), Vec::new()),
        [von_last, jr, first] => (words(first), words(von_last), words(jr)),
        [_] => {
            let tokens = words(name);
            let (first, von, last) = split_first_von_last(&tokens);
            (first, [von, last].concat(), Vec::new())
        }
        _ => return name.to_string(),
    };
    let (first, von_last, jr) = (first.join(" "), von_last.join(" "), jr.join(" "));
    match order {
        NameOrder::FirstLast => [first, von_last, jr]
            .iter()
            .filter(|part| !part.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
        _ if first.is_empty() => von_last,
        _ if jr.is_empty() => format!("{von_last}, {first}"),
        _ => format!("{von_last}, {jr}, {first}"),
    }
}

/// BibTeX's split of a name without commas: the first lowercase word starts
/// the von part, the last lowercase word before the final word ends it.
fn split_first_von_last<'a>(tokens: &[&'a str]) -> (Vec<&'a str>, Vec<&'a str>, Vec<&'a str>) {
    let Some((last, before)) = tokens.split_last() else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let mut lower = before.iter().enumerate().filter(|(_, token)| is_lowercase(token));
    match (lower.clone().next(), lower.next_back()) {
        (Some((start, _)), Some((end, _))) => (
            before[..start].to_vec(),
            before[start..=end].to_vec(),
            [&before[end + 1..], &[*last]].concat(),
        ),
        _ => (before.to_vec(), Vec::new(), vec![*last]),
    }
}

/// A word is lowercase when its first letter outside braces is.
fn is_lowercase(token: &str) -> bool {
    let mut depth = 0i32;
    for character in token.chars() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 && character.is_alphabetic() => return character.is_lowercase(),
            _ => {}
        }
    }
    false
}

fn words(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut depth, mut start) = (0i32, None);
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        match (character.is_whitespace() && depth == 0, start) {
            (true, Some(from)) => {
                found.push(&text[from..index]);
                start = None;
            }
            (false, None) => start = Some(index),
            _ => {}
        }
    }
    if let Some(from) = start {
        found.push(&text[from..]);
    }
    found
}

fn closes_at_end(text: &str) -> bool {
    let mut depth = 0i32;
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return index + 1 == text.len();
                }
            }
            _ => {}
        }
    }
    false
}

/// The length of the separator at the start of `rest` when it is one.
fn word_at(rest: &str, word: &str) -> Option<usize> {
    let lead = rest.chars().next().filter(|c| c.is_whitespace())?.len_utf8();
    let after = rest[lead..].strip_prefix(word)?;
    let next = after.chars().next().filter(|c| c.is_whitespace())?;
    Some(lead + word.len() + next.len_utf8())
}

/// `text` cut where `separator` matches at brace depth zero.
fn split_top_level(text: &str, separator: impl Fn(&str) -> Option<usize>) -> Vec<&str> {
    let (mut parts, mut depth, mut from, mut index) = (Vec::new(), 0i32, 0, 0);
    while index < text.len() {
        let character = text[index..].chars().next().unwrap();
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        match depth == 0 && separator(&text[index..]).is_some() {
            true => {
                parts.push(&text[from..index]);
                index += separator(&text[index..]).unwrap();
                from = index;
            }
            false => index += character.len_utf8(),
        }
    }
    parts.push(&text[from..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_writers_order_applies_to_every_name_in_the_list() {
        // LATT-610: Raffel's entry had "Colin Raffel" from one source and
        // "Raffel, Colin" from another.
        let mixed = "Colin Raffel and Shazeer, Noam and Peter J. Liu";
        assert_eq!(
            reorder(mixed, NameOrder::LastFirst),
            "Raffel, Colin and Shazeer, Noam and Liu, Peter J."
        );
        assert_eq!(
            reorder(mixed, NameOrder::FirstLast),
            "Colin Raffel and Noam Shazeer and Peter J. Liu"
        );
        assert_eq!(reorder(mixed, NameOrder::AsWritten), mixed);
    }

    #[test]
    fn von_parts_jr_institutions_and_others_follow_bibtex() {
        assert_eq!(reorder("Ludwig van Beethoven", NameOrder::LastFirst), "van Beethoven, Ludwig");
        assert_eq!(reorder("de la Cruz, Maria", NameOrder::FirstLast), "Maria de la Cruz");
        assert_eq!(
            reorder("King, Jr., Martin Luther", NameOrder::FirstLast),
            "Martin Luther King Jr."
        );
        assert_eq!(
            reorder("{OpenAI} and Adam Roberts and others", NameOrder::LastFirst),
            "{OpenAI} and Roberts, Adam and others"
        );
        assert_eq!(reorder("Maria {de la Cruz}", NameOrder::LastFirst), "{de la Cruz}, Maria");
    }
}
