//! A PDF file on this Mac, added to the library.
//!
//! Nothing is written while a PDF is only looked at (`inspect_local_pdf`):
//! the card the writer sees says which record the paper will be cited by.
//! The record is found in four steps, the first that finds one deciding:
//!
//! 1. an arXiv number or DOI printed on the PDF's first page, resolved to its
//!    official record;
//! 2. a GitHub repository named on the first page, whose `CITATION.cff` or
//!    README cites a paper with the PDF's title (the entry goes in as the
//!    authors wrote it, like a PDF linked on GitHub, see `github_pdf`);
//! 3. the PDF's title, searched on alphaXiv, arXiv and Crossref as any typed
//!    title is (several records matching is the writer's to choose from);
//! 4. nothing found: an `@misc` entry written from the PDF itself, which
//!    the library marks "local only". Such a paper may never be cited.
//!
//! The PDF is kept as the paper's `original.pdf` (see `attach`) and its text
//! is converted whatever the full-text switch says, as a PDF link's is. A
//! citation never carries where the file was: no field of what is written
//! holds a local path (`local_traces`).

use super::attach::{attach_pdf_bundle, ORIGINAL_PDF};
use super::bibliography::{commit_merged, HistoryMode};
use super::convert::{pdf_text, MAX_DOWNLOAD_BYTES};
use super::github_citation::{self, Endpoints};
use super::github_pdf::{commit_by_title, pick_titled_citation, same_title};
use super::ids::{explicit_arxiv_id, same_arxiv_work};
use super::import::{cancelled, import_reference, import_report, FullText};
use super::library::list_papers;
use super::markdown::prefixed_line;
use super::reference_search;
use super::web_citation::merge_supplied_bibtex;
use crate::models::ResolvedCitation;
use crate::papers::ImportResult;
use crate::project;
use crate::util::{err, sha256_hex};
use crate::web_metadata::bib_text;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

/// How the paper's record was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalPdfFound {
    /// Step 1: the arXiv number printed on the first page.
    Arxiv(String),
    /// Step 1: the DOI printed on the first page.
    Doi(String),
    /// Step 2: the citation `owner/name` gives for this paper, in `origin`
    /// (`CITATION.cff` or `README`).
    Github { repository: String, origin: &'static str },
    /// Step 3: the PDF's title, searched.
    Title,
    /// Step 4: nothing public was found; the entry is written from the PDF.
    OwnInfo,
}

/// What looking at a PDF found: the card's content, and what adding it
/// needs. Looking writes nothing.
#[derive(Debug, Clone)]
pub struct LocalPdfProbe {
    path: PathBuf,
    pub sha256: String,
    /// The file's name without its folder.
    pub file_name: String,
    /// The paper's title as the record gives it, else as the PDF does.
    pub title: String,
    /// "Zhang, Li" style authors as the record gives them, else the PDF's.
    pub authors: String,
    pub year: String,
    pub found: LocalPdfFound,
    /// The record to write, empty while `candidates` wait for a choice, and
    /// when the same file is in the library already.
    pub bibtex: String,
    /// Several records match the title; the writer chooses one.
    pub candidates: Vec<ResolvedCitation>,
    /// The citation of this paper the library already holds.
    pub existing_key: Option<String>,
    /// The very file is in the library: adding changes nothing.
    pub same_file: bool,
    /// The PDF has no text layer.
    pub scanned: bool,
    /// A lookup that could not be made (no network, a service refusing), so
    /// a paper found nowhere may still have a record.
    pub lookup_error: Option<String>,
}

impl LocalPdfProbe {
    /// No public record was found: the paper is kept for reading.
    pub fn local_only(&self) -> bool {
        self.found == LocalPdfFound::OwnInfo
    }

    /// The same probe once the writer chose one of its `candidates`.
    pub fn choosing(&self, candidate: &ResolvedCitation) -> Self {
        Self {
            title: candidate.title.clone(),
            authors: candidate.author.clone(),
            year: candidate.year.clone(),
            bibtex: candidate.bibtex.clone(),
            candidates: Vec::new(),
            ..self.clone()
        }
    }
}

/// The PDF a pasted line names: `/…/x.pdf`, `~/…/x.pdf`, `file://…/x.pdf`,
/// each with the backslashes a terminal or Finder paste leaves before spaces
/// and its quotes, or a Windows path on a drive (`C:\…`) or a network share
/// (`\\server\share\…`, as File Explorer copies and drops a file there, and the
/// `\\?\C:\…` form). `None` for anything else, a link included.
pub fn local_pdf_path(input: &str) -> Option<PathBuf> {
    let value = input.trim();
    let value = value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .or_else(|| value.strip_prefix('"').and_then(|value| value.strip_suffix('"')))
        .unwrap_or(value);
    let path = if value.starts_with("file://") {
        reqwest::Url::parse(value).ok()?.to_file_path().ok()?
    } else if let Some(rest) = value.strip_prefix("~/") {
        crate::host_paths::home_dir()?.join(unescape(rest))
    } else if value.starts_with('/') {
        PathBuf::from(unescape(value))
    } else if is_windows_drive_path(value) || is_windows_share_path(value) {
        // A backslash in a Windows path separates folders, never escapes.
        PathBuf::from(value)
    } else {
        return None;
    };
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf")).then_some(path)
}

fn is_windows_drive_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

fn is_windows_share_path(value: &str) -> bool {
    value.len() > 2 && value.starts_with(r"\\") && !value[2..].starts_with('\\')
}

fn unescape(path: &str) -> String {
    let mut out = String::new();
    let mut chars = path.chars();
    while let Some(ch) = chars.next() {
        match (ch, chars.clone().next()) {
            ('\\', Some(next)) => {
                out.push(next);
                chars.next();
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Where a local path shows in text meant for a bibliography: the file's own
/// path or its folder, a home directory, a `file:` link, a Windows drive, or
/// an absolute Unix path standing as a value. A URL's path
/// (`github.com/home/x`) is no such thing.
fn local_traces(text: &str, path: &Path) -> Option<String> {
    static TRACE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:^|[\s{"=(,])(?:/Users/|/home/|/Volumes/|/private/|~/)[^\s}]*|file:|\b[a-z]:\\"#)
            .unwrap()
    });
    let mut needles: Vec<String> = vec![path.to_string_lossy().into_owned()];
    if let Some(parent) = path.parent().filter(|parent| parent.components().count() > 2) {
        needles.push(parent.to_string_lossy().into_owned());
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if home.components().count() > 2 {
            needles.push(home.to_string_lossy().into_owned());
        }
    }
    needles
        .into_iter()
        .find(|needle| text.contains(needle.as_str()))
        .or_else(|| TRACE.find(text).map(|found| found.as_str().trim().to_string()))
}

/// A value read from the PDF's own information that may stand in a citation:
/// never a path or a file name.
fn clean_info(value: Option<String>) -> Option<String> {
    let value = value?.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = value.to_lowercase();
    let is_file = [".doc", ".docx", ".tex", ".pdf", ".dvi", ".indd", ".odt", ".pages"]
        .iter()
        .any(|extension| lower.ends_with(extension));
    let generic = lower.starts_with("microsoft word")
        || lower.starts_with("untitled")
        || lower.starts_with("paper title");
    let pathlike = value.contains(['/', '\\']) || lower.contains("file:");
    (value.len() >= 3 && !is_file && !generic && !pathlike).then_some(value)
}

/// The title and author the PDF's information dictionary states.
fn pdf_info(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(document) = lopdf::Document::load_mem(bytes) else {
        return (None, None);
    };
    let info = document
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|info| document.dereference(info).ok())
        .and_then(|(_, info)| info.as_dict().ok());
    let read = |name: &[u8]| {
        let value = info?.get(name).ok()?;
        let value = document.dereference(value).ok()?.1;
        lopdf::decode_text_string(value).ok()
    };
    (clean_info(read(b"Title")), clean_info(read(b"Author")))
}

/// The arXiv number a PDF's first page prints, as its margin stamp
/// (`arXiv:2501.01234v1 [cs.CL] 3 Jan 2025`) or its own line.
fn printed_arxiv_id(first_page: &str) -> Option<String> {
    static STAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)arXiv:\s*(\d{4}\.\d{4,5}(?:v\d+)?|[a-z\-]+(?:\.[A-Z]{2})?/\d{7}(?:v\d+)?)")
            .unwrap()
    });
    let found = STAMP.captures(first_page)?;
    explicit_arxiv_id(&format!("arXiv:{}", &found[1]))
}

/// The DOI a PDF's first page prints.
fn printed_doi(first_page: &str) -> Option<String> {
    static DOI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)\b10\.\d{4,9}/[^\s<>"'\]]+"#).unwrap());
    DOI.find_iter(first_page).find_map(|found| {
        let doi = found.as_str().trim_end_matches(['.', ',', ';', ')', ':']);
        project::normalize_doi(doi)
    })
}

/// The GitHub repositories a PDF's first page names, in order.
fn printed_repositories(first_page: &str) -> Vec<github_citation::Repository> {
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)github\.com/[A-Za-z0-9_.\-]+/[A-Za-z0-9_.\-]+").unwrap());
    let mut found: Vec<github_citation::Repository> = Vec::new();
    for link in LINK.find_iter(first_page).take(6) {
        let link = format!("https://{}", link.as_str().trim_end_matches(['.', '-']));
        if let Some(repository) = github_citation::repository_from_url(&link) {
            if !found.contains(&repository) {
                found.push(repository);
            }
        }
    }
    found
}

fn first_page(body: &str) -> String {
    body.chars().take(8000).collect()
}

/// The `@misc` entry written from what the PDF says of itself: its title
/// (the file's name when it says none) and, when its information states
/// one, its author. Nothing else is guessed.
fn own_bibtex(title: &str, author: Option<&str>) -> String {
    let author = author.map(|author| {
        let people = if author.contains(';') {
            author.split(';').map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>()
        } else {
            vec![author.trim()]
        };
        format!(",\n  author = {{{}}}", bib_text(&people.join(" and ")))
    });
    format!(
        "@misc{{localpdf,\n  title = {{{}}}{}\n}}\n",
        bib_text(title),
        author.unwrap_or_default()
    )
}

type Resolve<'a> = &'a dyn Fn(&str) -> Result<ResolvedCitation, String>;

fn is_unreachable(error: &str) -> bool {
    let lower = error.to_lowercase();
    [
        "could not",
        "timed out",
        "timeout",
        "connect",
        "network",
        "refus",
        "limit",
        "http 5",
        "http 429",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

/// Look at the PDF at `path`: what it is, and the record it will be cited by.
pub fn inspect_local_pdf(
    root: &Path, path: &Path, cancel: &AtomicBool,
) -> Result<LocalPdfProbe, String> {
    inspect_with(root, path, &Endpoints::public(), &project::resolve_citation_query, cancel)
}

fn inspect_with(
    root: &Path, path: &Path, endpoints: &Endpoints, resolve: Resolve, cancel: &AtomicBool,
) -> Result<LocalPdfProbe, String> {
    let file_name = path.file_name().map(|name| name.to_string_lossy().into_owned());
    let file_name = file_name.ok_or_else(|| "Not a PDF.".to_string())?;
    if !path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf")) {
        return Err(format!("Not a PDF: {file_name}"));
    }
    let size =
        fs::metadata(path).map_err(|_| format!("The PDF is not on this Mac: {file_name}"))?.len();
    if size > MAX_DOWNLOAD_BYTES as u64 {
        return Err("The PDF is larger than the 100 MB conversion limit.".to_string());
    }
    let bytes = fs::read(path).map_err(err)?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(format!("Not a PDF: {file_name}"));
    }
    let sha256 = sha256_hex(&bytes);
    let mut probe = LocalPdfProbe {
        path: path.to_path_buf(),
        sha256,
        title: file_name.trim_end_matches(".pdf").trim_end_matches(".PDF").to_string(),
        file_name,
        authors: String::new(),
        year: String::new(),
        found: LocalPdfFound::OwnInfo,
        bibtex: String::new(),
        candidates: Vec::new(),
        existing_key: None,
        same_file: false,
        scanned: false,
        lookup_error: None,
    };
    // The same file again changes nothing, whatever its record would be.
    if let Some((key, title)) = same_pdf_in_library(root, &bytes) {
        probe.title = title;
        probe.existing_key = Some(key);
        probe.same_file = true;
        return Ok(probe);
    }
    let body = match pdf_text(&bytes) {
        Ok(body) => Some(body),
        Err(error) if error.contains("text layer") => {
            probe.scanned = true;
            None
        }
        Err(error) => return Err(error),
    };
    let (info_title, info_author) = pdf_info(&bytes);
    let heading = body.as_deref().and_then(|body| prefixed_line(body, "# "));
    let known_title = heading.or(info_title);
    if let Some(title) = &known_title {
        probe.title = title.clone();
    }
    let page = body.as_deref().map(first_page).unwrap_or_default();
    let stop = || cancel.load(Ordering::Acquire);

    let take = |probe: &mut LocalPdfProbe, found, record: &ResolvedCitation| {
        probe.found = found;
        probe.title = record.title.clone();
        probe.authors = record.author.clone();
        probe.year = record.year.clone();
        probe.bibtex = record.bibtex.clone();
    };
    // 1. An arXiv number or DOI the PDF prints.
    if !stop() {
        if let Some(id) = printed_arxiv_id(&page) {
            match resolve(&format!("https://arxiv.org/abs/{}", super::arxiv_base_id(&id))) {
                Ok(record) if record.candidates.is_empty() => {
                    take(&mut probe, LocalPdfFound::Arxiv(id), &record);
                    return finish(root, probe);
                }
                Ok(_) => {}
                Err(error) => probe.lookup_error = Some(error),
            }
        }
    }
    if !stop() {
        if let Some(doi) = printed_doi(&page) {
            match resolve(&doi) {
                // A DOI printed on a page may be a cited work's: only a record
                // of this PDF's own title counts.
                Ok(record)
                    if record.candidates.is_empty()
                        && known_title
                            .as_deref()
                            .is_none_or(|title| same_title(&record.title, title)) =>
                {
                    take(&mut probe, LocalPdfFound::Doi(doi), &record);
                    return finish(root, probe);
                }
                Ok(_) => {}
                Err(error) => probe.lookup_error = Some(error),
            }
        }
    }
    // 2. A repository the first page names, citing this very paper.
    if !stop() {
        for repository in printed_repositories(&page) {
            let Ok(material) = github_citation::material(&repository, endpoints) else {
                continue;
            };
            let Some((raw, origin)) = pick_titled_citation(
                &probe.title,
                material.cff.as_deref(),
                material.readme.as_deref(),
                &repository,
            ) else {
                continue;
            };
            if let Some(entry) = project::parse_bibliography(&raw).first() {
                probe.title = entry.title.clone();
                probe.authors = entry.bibtex_authors.clone();
                probe.year = entry.year.clone();
            }
            probe.found = LocalPdfFound::Github {
                repository: format!("{}/{}", repository.owner, repository.name),
                origin,
            };
            probe.bibtex = raw;
            return finish(root, probe);
        }
    }
    // 3. The title, searched as a typed one is.
    let searchable =
        known_title.as_deref().filter(|title| reference_search::refuse_single_word(title).is_ok());
    if let Some(title) = searchable.filter(|_| !stop()) {
        match resolve(title) {
            Ok(record) if !record.candidates.is_empty() => {
                probe.found = LocalPdfFound::Title;
                probe.candidates = record.candidates;
                return finish(root, probe);
            }
            Ok(record) if same_title(&record.title, title) => {
                take(&mut probe, LocalPdfFound::Title, &record);
                return finish(root, probe);
            }
            Ok(_) => {}
            Err(error) if is_unreachable(&error) => probe.lookup_error = Some(error),
            Err(_) => {}
        }
    }
    // 4. Only what the PDF says of itself.
    probe.found = LocalPdfFound::OwnInfo;
    probe.authors = info_author.clone().unwrap_or_default();
    probe.bibtex = own_bibtex(&probe.title, info_author.as_deref());
    finish(root, probe)
}

/// Whether the library holds the paper the probe's record is.
fn finish(root: &Path, mut probe: LocalPdfProbe) -> Result<LocalPdfProbe, String> {
    if probe.local_only() {
        return Ok(probe);
    }
    let Some(entry) = project::parse_bibliography(&probe.bibtex).into_iter().next() else {
        return Ok(probe);
    };
    probe.existing_key = library_entries(root).into_iter().find_map(|held| {
        let same_id = held
            .arxiv_id
            .as_deref()
            .zip(entry.arxiv_id.as_deref())
            .is_some_and(|(held, new)| same_arxiv_work(held, new))
            || held.doi.as_ref().zip(entry.doi.as_ref()).is_some_and(|(held, new)| held == new);
        (same_id || (!entry.title.is_empty() && same_title(&held.title, &entry.title)))
            .then_some(held.key)
    });
    Ok(probe)
}

fn library_entries(root: &Path) -> Vec<crate::models::CitationInfo> {
    let read = || {
        let bibliography = project::citation_bibliography(root)?.path;
        let path = project::safe_path(root, &bibliography)?;
        fs::read_to_string(path).map_err(err)
    };
    project::parse_bibliography(&read().unwrap_or_default())
}

/// The paper whose kept PDF is `bytes` exactly: its citation key and title.
fn same_pdf_in_library(root: &Path, bytes: &[u8]) -> Option<(String, String)> {
    list_papers(root).ok()?.into_iter().find_map(|paper| {
        let key = paper.citation_key.clone()?;
        if !paper.has_local_pdf {
            return None;
        }
        let kept = root.join(format!(".research/papers/{}/{ORIGINAL_PDF}", paper.arxiv_id));
        (fs::metadata(&kept).ok()?.len() == bytes.len() as u64 && fs::read(&kept).ok()? == bytes)
            .then_some((key, paper.title))
    })
}

/// Add the PDF the probe looked at: its record into the bibliography, the
/// PDF and its text into the library. `history` is as an import's.
pub fn add_local_pdf(
    root: &Path, probe: &LocalPdfProbe, history: HistoryMode, progress: &dyn Fn(&str),
    cancel: &AtomicBool,
) -> Result<ImportResult, String> {
    if cancel.load(Ordering::Acquire) {
        return Ok(cancelled(&probe.title));
    }
    if probe.same_file {
        return Ok(already_there(root, probe));
    }
    if probe.bibtex.trim().is_empty() {
        return Err("Choose which record this paper is.".to_string());
    }
    let bytes = fs::read(&probe.path)
        .map_err(|_| format!("The PDF is not on this Mac: {}", probe.file_name))?;
    if sha256_hex(&bytes) != probe.sha256 {
        return Err(format!("{} changed after it was checked. Add it again.", probe.file_name));
    }
    // What a bibliography may hold is decided here, not trusted from the
    // sources the record came from.
    if let Some(trace) = local_traces(&probe.bibtex, &probe.path) {
        return Err(format!(
            "The citation would carry a local path ({trace}), so nothing was added."
        ));
    }
    progress("resolving");
    let bibliography = project::citation_bibliography(root)?.path;
    let (key, existed, title) = match &probe.found {
        LocalPdfFound::Arxiv(_) | LocalPdfFound::Doi(_) | LocalPdfFound::Title => {
            let added =
                import_reference(root, &probe.bibtex, history, FullText::Skip, progress, cancel)?;
            let key =
                added.citation_key.clone().ok_or_else(|| "No citation was added.".to_string())?;
            (key, added.already_imported, added.title)
        }
        LocalPdfFound::Github { .. } => {
            let merged = commit_by_title(root, &bibliography, history, &probe.bibtex)?;
            (merged.key, merged.existed, probe.title.clone())
        }
        LocalPdfFound::OwnInfo => {
            // Two files can share a name; only the same file is the same paper.
            let merged = commit_merged(root, &bibliography, history, &|base| {
                merge_supplied_bibtex(base, &probe.bibtex)
            })?;
            (merged.key, merged.existed, probe.title.clone())
        }
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(ImportResult {
            citation_key: Some(key),
            already_imported: existed,
            cancelled: false,
            ..cancelled(&title)
        });
    }
    progress("fulltext");
    let kept = keep_pdf(root, &key, &bytes, probe)?;
    Ok(ImportResult {
        arxiv_id: kept.0,
        paper_path: kept.1,
        citation_output: import_report(
            &key,
            "local-pdf",
            if existed { "already-present" } else { "added" },
        ),
        citation_key: Some(key),
        already_imported: existed,
        cancelled: false,
        note: Some(probe.note()),
        ..cancelled(&title)
    })
}

impl LocalPdfProbe {
    /// How the paper's record was found, in plain English, for the Agent
    /// and the log; the interface says it in its own language.
    pub fn note(&self) -> String {
        match &self.found {
            LocalPdfFound::Arxiv(id) => {
                format!("The citation is arXiv:{id}'s, printed on the PDF.")
            }
            LocalPdfFound::Doi(doi) => {
                format!("The citation is the record of DOI {doi}, printed on the PDF.")
            }
            LocalPdfFound::Github { repository, origin } => {
                format!("The citation is the one {repository} gives in its {origin}.")
            }
            LocalPdfFound::Title => "The citation is the record found by the PDF's title.".into(),
            LocalPdfFound::OwnInfo => {
                "No public record was found, so the entry was written from the PDF itself.".into()
            }
        }
    }
}

fn already_there(root: &Path, probe: &LocalPdfProbe) -> ImportResult {
    let paper = list_papers(root).ok().and_then(|papers| {
        papers.into_iter().find(|paper| paper.citation_key == probe.existing_key)
    });
    ImportResult {
        arxiv_id: paper.as_ref().map(|paper| paper.arxiv_id.clone()).unwrap_or_default(),
        citation_key: probe.existing_key.clone(),
        citation_output: import_report(
            probe.existing_key.as_deref().unwrap_or_default(),
            "local-pdf",
            "already-present",
        ),
        already_imported: true,
        cancelled: false,
        ..cancelled(&probe.title)
    }
}

/// Keep the PDF as the paper's own: a new bundle for the citation, or the
/// PDF alone in the arXiv text bundle the citation already has. A PDF the
/// paper already keeps stays. Returns the bundle's id and its text's path.
fn keep_pdf(
    root: &Path, key: &str, bytes: &[u8], probe: &LocalPdfProbe,
) -> Result<(String, String), String> {
    let row = list_papers(root)?.into_iter().find(|paper| {
        paper.citation_key.as_deref().is_some_and(|own| own.eq_ignore_ascii_case(key))
    });
    let text_path = |id: &str, has_text: bool| {
        if has_text {
            format!(".research/papers/{id}/paper.md")
        } else {
            String::new()
        }
    };
    if let Some(row) = &row {
        if row.has_local_pdf {
            return Ok((row.arxiv_id.clone(), text_path(&row.arxiv_id, row.has_full_text)));
        }
        if !row.arxiv_id.is_empty() {
            let dir = project::safe_path(root, &format!(".research/papers/{}", row.arxiv_id))?;
            if dir.is_dir() {
                fs::write(dir.join(ORIGINAL_PDF), bytes).map_err(err)?;
                return Ok((row.arxiv_id.clone(), text_path(&row.arxiv_id, row.has_full_text)));
            }
        }
    }
    let body = if probe.scanned { String::new() } else { pdf_text(bytes)? };
    let stem = probe.file_name.rsplit_once('.').map(|(stem, _)| stem.to_string());
    let fetched = attach_pdf_bundle(root, key, bytes, &body, stem, probe.local_only())?;
    let has_text = !probe.scanned;
    Ok((fetched.arxiv_id.clone(), text_path(&fetched.arxiv_id, has_text)))
}

#[cfg(test)]
mod tests;
