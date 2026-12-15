//! Whether anything in the project still mentions an image.
//!
//! A mention is the image's file name or its name without the extension, in
//! any letter case, or either of those percent-encoded, anywhere in a text
//! file or an open buffer. That covers `![](figures/x.png)`, `<img src>`,
//! reference-style definitions, `../figures/x.png`, URL-encoded paths and
//! LaTeX's `\includegraphics{figures/x}` without an extension. It is
//! deliberately generous: a short name found inside a longer word keeps the
//! image, which only ever leaves a file in place.

use crate::util::err;
use std::collections::BTreeSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use walkdir::WalkDir;

/// A text file this large is not read; the pass gives up instead of
/// guessing, and moves nothing.
pub(super) const MAX_TEXT_BYTES: u64 = 64 * 1024 * 1024;
/// How much of a file decides whether it is text.
const SNIFF_BYTES: usize = 8192;

/// For each of `images` (project-relative paths), whether a text file in the
/// project or one of `buffers` mentions it. Files under `ignored`, when given,
/// count as already gone. An error means the answer is unknown.
pub(super) fn mentioned_by(
    root: &Path, images: &[&str], buffers: &[String], ignored: Option<&str>,
) -> Result<Vec<bool>, String> {
    let needles: Vec<Vec<String>> = images.iter().map(|image| needles(image)).collect();
    let mut found = vec![false; images.len()];
    for buffer in buffers {
        note_mentions(&buffer.to_lowercase(), &needles, &mut found);
    }
    if found.iter().all(|found| *found) {
        return Ok(found);
    }
    for entry in project_walk(root) {
        let entry = entry.map_err(err)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative =
            entry.path().strip_prefix(root).map_err(err)?.to_string_lossy().replace('\\', "/");
        if under(&relative, ignored) {
            continue;
        }
        let Some(text) = read_text(entry.path())? else { continue };
        // An image's own bytes (an SVG's text) never keep it; another
        // image's text, an SVG that embeds a PNG, does.
        let own = images.iter().position(|image| *image == relative);
        let mut seen = vec![false; images.len()];
        note_mentions(&text.to_lowercase(), &needles, &mut seen);
        for (index, seen) in seen.into_iter().enumerate() {
            found[index] |= seen && own != Some(index);
        }
        if found.iter().all(|found| *found) {
            break;
        }
    }
    Ok(found)
}

/// Every entry of the project but `.git` and the top-level `.research`,
/// symbolic links not followed.
pub(super) fn project_walk(
    root: &Path,
) -> impl Iterator<Item = Result<walkdir::DirEntry, walkdir::Error>> {
    WalkDir::new(root).follow_links(false).into_iter().filter_entry(|entry| {
        let name = entry.file_name();
        !(entry.depth() > 0 && entry.file_type().is_dir() && name == ".git")
            && !(entry.depth() == 1 && name == ".research")
    })
}

/// The same answer as [`mentioned_by`] from `buffers` alone.
pub(super) fn mentioned_in(images: &[&str], buffers: &[String]) -> Vec<bool> {
    let needles: Vec<Vec<String>> = images.iter().map(|image| needles(image)).collect();
    let mut found = vec![false; images.len()];
    for buffer in buffers {
        note_mentions(&buffer.to_lowercase(), &needles, &mut found);
    }
    found
}

fn under(relative: &str, ignored: Option<&str>) -> bool {
    ignored.is_some_and(|ignored| {
        let ignored = ignored.trim_end_matches('/');
        relative == ignored
            || relative.strip_prefix(ignored).is_some_and(|rest| rest.starts_with('/'))
    })
}

fn note_mentions(lowered: &str, needles: &[Vec<String>], found: &mut [bool]) {
    for (needles, found) in needles.iter().zip(found.iter_mut()) {
        if !*found && needles.iter().any(|needle| lowered.contains(needle.as_str())) {
            *found = true;
        }
    }
}

/// The file's text, or `None` for a binary file.
fn read_text(path: &Path) -> Result<Option<String>, String> {
    let mut file = fs::File::open(path).map_err(err)?;
    let length = file.metadata().map_err(err)?.len();
    let mut head = vec![0; SNIFF_BYTES.min(length as usize)];
    file.read_exact(&mut head).map_err(err)?;
    if head.contains(&0) {
        return Ok(None);
    }
    if length > MAX_TEXT_BYTES {
        return Err(format!("{} is too large to search for image names.", path.display()));
    }
    let mut bytes = head;
    file.read_to_end(&mut bytes).map_err(err)?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The lowercase spellings that count as naming `image`.
pub(super) fn needles(image: &str) -> Vec<String> {
    let name = image.rsplit('/').next().unwrap_or(image);
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    let mut spellings = BTreeSet::new();
    for text in [name, stem] {
        spellings.insert(text.to_lowercase());
        spellings.insert(percent_encode(text).to_lowercase());
    }
    spellings.remove("");
    spellings.into_iter().collect()
}

fn percent_encode(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}
