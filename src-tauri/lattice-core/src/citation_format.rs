//! How Lattice writes a citation: one name order, one key rule and one set of
//! fields for every entry it adds or changes, however the entry arrived (an
//! arXiv id, a title, a DOI, an accepted fix, the agent). The entry's names
//! and key are fixed first, then the bibtex-tidy that ships with Lattice lays
//! the entry out and drops the fields the writer left out of their setting.
//! Only the entry being written is touched; the rest of the file is the
//! writer's, until they ask for "Format .bib", which previews first.

mod names;
mod tidy;

pub use names::{reorder as reorder_names, NameOrder};
pub use tidy::TidyUnavailable;

use crate::project;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What a writer can keep on an entry, besides the fields it cannot be cited
/// without. `arxiv` stands for `eprint`, `archiveprefix` and `primaryclass`.
pub const KEEPABLE_FIELDS: [&str; 12] = [
    "volume",
    "number",
    "pages",
    "doi",
    "url",
    "arxiv",
    "publisher",
    "editor",
    "series",
    "address",
    "month",
    "note",
];
const ARXIV_FIELDS: [&str; 3] = ["eprint", "archiveprefix", "primaryclass"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldPreset {
    /// Every field the source gave.
    Full,
    /// Volume, number, pages and DOI; no URL and no arXiv fields.
    #[default]
    Common,
    /// Only what a citation needs: authors, title, year and venue.
    Minimal,
    /// The fields in `custom_fields`.
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CitationFormat {
    pub preset: FieldPreset,
    /// With `Custom`: the optional fields to keep, from [`KEEPABLE_FIELDS`].
    pub custom_fields: Vec<String>,
    pub name_order: NameOrder,
}

impl Default for CitationFormat {
    fn default() -> Self {
        Self {
            preset: FieldPreset::Common,
            custom_fields: ["volume", "number", "pages", "doi", "url", "arxiv"]
                .map(String::from)
                .to_vec(),
            name_order: NameOrder::LastFirst,
        }
    }
}

impl CitationFormat {
    /// The fields bibtex-tidy removes from an entry that is not a preprint.
    pub fn omitted_fields(&self) -> Vec<String> {
        let kept: &[String] = &self.custom_fields;
        let dropped = |field: &str| match self.preset {
            FieldPreset::Full => false,
            FieldPreset::Minimal => true,
            FieldPreset::Common => matches!(field, "url" | "arxiv"),
            FieldPreset::Custom => !kept.iter().any(|keep| keep == field),
        };
        KEEPABLE_FIELDS
            .iter()
            .filter(|field| dropped(field))
            .flat_map(|field| match *field {
                "arxiv" => ARXIV_FIELDS.map(String::from).to_vec(),
                other => vec![other.to_string()],
            })
            .collect()
    }

    /// A preprint's entry always keeps its arXiv id: it is the only thing that
    /// says which paper it is until it has a DOI.
    fn omitted_for(&self, preprint: bool) -> Vec<String> {
        let mut omitted = self.omitted_fields();
        if preprint {
            omitted.retain(|field| !ARXIV_FIELDS.contains(&field.as_str()));
        }
        omitted
    }
}

fn settings_path() -> Option<PathBuf> {
    crate::commands::app_support_dir().map(|dir| dir.join("citation-format.json"))
}

/// The writer's setting, or the default when none was saved or it cannot be
/// read: a damaged file must never stop a paper being added.
pub fn load() -> CitationFormat {
    settings_path().and_then(|path| load_from(&path)).unwrap_or_default()
}

fn load_from(path: &Path) -> Option<CitationFormat> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn save(format: &CitationFormat) -> Result<(), String> {
    let path = settings_path().ok_or("There is no folder to keep the setting in.")?;
    save_to(&path, format)
}

fn save_to(path: &Path, format: &CitationFormat) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().ok_or("Invalid settings path.")?)
        .map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec_pretty(format).map_err(|error| error.to_string())?;
    // Written whole beside the target, so a crash never leaves half a file.
    let scratch = path.with_extension("json.tmp");
    std::fs::write(&scratch, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&scratch, path).map_err(|error| error.to_string())
}

/// `entry` (one complete entry) as the writer's setting lays it out. `fresh`
/// is an entry that is new to the file: only then is its key made to say the
/// year it carries, since a key an existing manuscript cites never changes.
/// When bibtex-tidy is missing or fails, the entry keeps its names fixed and
/// is otherwise as it was: what Lattice wrote before it shipped the tool.
pub fn format_entry(entry: &str, format: &CitationFormat, fresh: bool) -> String {
    let named = apply_names(entry, format.name_order);
    let named = if fresh { with_year_in_key(&named) } else { named };
    match tidy_entries(std::slice::from_ref(&named), format).map(|mut done| done.remove(0)) {
        Some(tidied) if same_key(&named, &tidied) => tidied,
        _ => named,
    }
}

fn same_key(a: &str, b: &str) -> bool {
    let key = |text: &str| project::bibliography_entry_spans(text).into_iter().next().map(|e| e.0);
    key(a).is_some() && key(a) == key(b)
}

/// Run every entry through bibtex-tidy together, preprints apart from the rest
/// since they keep their arXiv fields. `None` when the tool is unavailable or
/// does not return the entries it was given.
fn tidy_entries(entries: &[String], format: &CitationFormat) -> Option<Vec<String>> {
    let mut out = vec![String::new(); entries.len()];
    for preprint in [false, true] {
        let members: Vec<usize> =
            (0..entries.len()).filter(|at| is_preprint_entry(&entries[*at]) == preprint).collect();
        if members.is_empty() {
            continue;
        }
        let text = members.iter().map(|at| entries[*at].trim()).collect::<Vec<_>>().join("\n\n");
        let tidied = match tidy::tidy(&text, &format.omitted_for(preprint)) {
            Ok(tidied) => tidied,
            Err(TidyUnavailable(reason)) => {
                log::warn!(target: "lattice::citations", "bibtex-tidy unavailable: {reason}");
                return None;
            }
        };
        let spans = project::bibliography_entry_spans(&tidied);
        if spans.len() != members.len() {
            return None;
        }
        for (at, (_, start, end)) in members.into_iter().zip(spans) {
            out[at] = tidied[start..end].to_string();
        }
    }
    Some(out)
}

fn is_preprint_entry(entry: &str) -> bool {
    crate::papers::is_preprint(&crate::citation_audit::entry_fields(entry))
}

/// `author` and `editor` in the writer's name order; nothing else changes.
fn apply_names(entry: &str, order: NameOrder) -> String {
    if order == NameOrder::AsWritten {
        return entry.to_string();
    }
    let Some(comma) = entry.find(',') else {
        return entry.to_string();
    };
    let (head, body) = entry.split_at(comma + 1);
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for field in project::bibliography_field_spans(body) {
        let name = body[field.name.clone()].to_ascii_lowercase();
        let value = &body[field.value.clone()];
        let delimited = value.starts_with('{') || value.starts_with('"');
        if !matches!(name.as_str(), "author" | "editor") || !delimited {
            continue;
        }
        let inner = field.value.start + 1..field.value.end - 1;
        edits.push((inner.clone(), reorder_names(&body[inner], order)));
    }
    let mut body = body.to_string();
    for (range, text) in edits.into_iter().rev() {
        body.replace_range(range, &text);
    }
    format!("{head}{body}")
}

/// A new entry's key says the year the entry carries (`raffel2020exploring`
/// for a 2020 article that arrived as a 2019 preprint). A key with no
/// four-digit year in it, or with the right one, is left as it is.
fn with_year_in_key(entry: &str) -> String {
    let Some((key, start, end)) = project::bibliography_entry_spans(entry).into_iter().next()
    else {
        return entry.to_string();
    };
    let year = crate::citation_audit::entry_fields(&entry[start..end])
        .get("year")
        .map(|year| year.trim_matches(|c: char| !c.is_ascii_digit()).to_string())
        .filter(|year| year.len() == 4);
    let digits = key.as_bytes().windows(4).position(|w| w.iter().all(u8::is_ascii_digit));
    match (year, digits) {
        (Some(year), Some(at)) if key[at..at + 4] != year => {
            let renamed = format!("{}{}{}", &key[..at], year, &key[at + 4..]);
            entry.replacen(&format!("{{{key},"), &format!("{{{renamed},"), 1)
        }
        _ => entry.to_string(),
    }
}

/// The writer's setting as it is now. None in unit tests that set no setting:
/// they assert the entries other code writes as they were before it existed.
fn current() -> Option<CitationFormat> {
    #[cfg(test)]
    return tests::TEST_FORMAT.with(|format| format.borrow().clone());
    #[cfg(not(test))]
    Some(load())
}

/// `text` with the entries named by `keys` (the last of each key, the one a
/// write just made) laid out as the writer's setting says.
pub(crate) fn format_written(text: &str, keys: &[&str]) -> String {
    let Some(format) = current() else {
        return text.to_string();
    };
    let mut next = text.to_string();
    for key in keys {
        let spans = project::bibliography_entry_spans(&next);
        if let Some((_, start, end)) = spans.into_iter().rev().find(|(found, _, _)| found == key) {
            let entry = format_entry(&next[start..end], &format, false);
            next.replace_range(start..end, &entry);
        }
    }
    next
}

/// `text` whose entry `key` was just added: laid out as above and keyed by the
/// year it carries. Returns the text and the key it ended with.
pub(crate) fn format_added(text: &str, key: &str) -> (String, String) {
    let Some(format) = current() else {
        return (text.to_string(), key.to_string());
    };
    let spans = project::bibliography_entry_spans(text);
    let Some((_, start, end)) = spans.into_iter().rev().find(|(found, _, _)| found == key) else {
        return (text.to_string(), key.to_string());
    };
    let entry = format_entry(&text[start..end], &format, true);
    let renamed = project::bibliography_entry_spans(&entry)
        .into_iter()
        .next()
        .map_or_else(|| key.to_string(), |(found, _, _)| found);
    let mut next = text.to_string();
    next.replace_range(start..end, &entry);
    (next, renamed)
}

/// An entry the whole-file command would change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatChange {
    pub key: String,
    pub before: String,
    pub after: String,
}

/// What "Format .bib" would write, for the writer to read first.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatPreview {
    pub path: String,
    pub changes: Vec<FormatChange>,
    pub unchanged: usize,
    /// Why nothing can be written, such as the missing bibtex-tidy.
    pub unavailable: Option<String>,
}

fn formatted_file(source: &str, format: &CitationFormat) -> Result<String, String> {
    let spans = project::bibliography_entry_spans(source);
    let entries: Vec<String> = spans
        .iter()
        .map(|(_, start, end)| apply_names(&source[*start..*end], format.name_order))
        .collect();
    let tidied = tidy_entries(&entries, format)
        .ok_or("Lattice's bundled bibtex-tidy is not available, so the file was left as it is.")?;
    let mut next = source.to_string();
    for ((key, start, end), entry) in spans.iter().zip(tidied).rev() {
        if !same_key(&next[*start..*end], &entry) {
            return Err(format!(
                "Formatting would have changed the key of {key}; nothing was written."
            ));
        }
        next.replace_range(*start..*end, &entry);
    }
    Ok(next)
}

fn registered_text(root: &Path, path: &str) -> Result<String, String> {
    project::iter_bibliography_sources(root)?
        .into_iter()
        .find(|(registered, _)| registered == path)
        .map(|(_, text)| text)
        .ok_or_else(|| "That bibliography is not registered in this project.".to_string())
}

/// The entries `format` would change in `path`, written nowhere.
pub fn preview_file(
    root: &Path, path: &str, format: &CitationFormat,
) -> Result<FormatPreview, String> {
    let source = registered_text(root, path)?;
    let mut preview =
        FormatPreview { path: path.into(), changes: Vec::new(), unchanged: 0, unavailable: None };
    let next = match formatted_file(&source, format) {
        Ok(next) => next,
        Err(reason) => {
            preview.unavailable = Some(reason);
            return Ok(preview);
        }
    };
    let old = project::bibliography_entry_spans(&source);
    let new = project::bibliography_entry_spans(&next);
    for ((key, a, b), (_, c, d)) in old.iter().zip(&new) {
        if source[*a..*b] == next[*c..*d] {
            preview.unchanged += 1;
        } else {
            preview.changes.push(FormatChange {
                key: key.clone(),
                before: source[*a..*b].into(),
                after: next[*c..*d].into(),
            });
        }
    }
    Ok(preview)
}

/// Write what [`preview_file`] showed, as one step History can undo; refused
/// when the file is no longer what the writer previewed.
pub fn apply_file(
    root: &Path, path: &str, format: &CitationFormat, previewed: &[FormatChange],
) -> Result<usize, String> {
    crate::bib_turn_guard::settle(root, Some(path))?;
    let source = registered_text(root, path)?;
    let current = preview_file(root, path, format)?;
    if let Some(reason) = current.unavailable {
        return Err(reason);
    }
    if current.changes != previewed {
        return Err("The bibliography changed after the preview. Preview it again.".into());
    }
    if current.changes.is_empty() {
        return Ok(0);
    }
    let next = formatted_file(&source, format)?;
    project::apply_citation_transaction_checked(
        root,
        "Format bibliography",
        vec![(path.to_string(), source, next)],
    )?;
    Ok(current.changes.len())
}

#[cfg(test)]
pub(crate) mod tests;
