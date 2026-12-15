//! Images the editors save into a project, and taking them out again once
//! nothing mentions them.
//!
//! An image pasted or dropped into a Markdown file is written to `figures/`
//! at once, so deleting its link (or undoing the paste) leaves the file
//! behind. This module records each image an editor saved in
//! `.research/editor-images.json` and moves it out of the project when no
//! text file and no unsaved buffer mentions it any more:
//!
//! - [`record_editor_image`] is the only way into the record, and only the
//!   editors call it. Files the project tree imports or pastes, Finder
//!   copies, the agent, Overleaf and Git bring are never recorded, so they
//!   are never moved.
//! - [`tidy`] with [`Pass::Hold`] runs soon after a buffer changes: a
//!   recorded image nothing mentions moves to `.research/held-images/`, which
//!   takes it out of the project tree, and a held image something mentions
//!   again (undo, redo, a cut pasted elsewhere, an agent edit undone) goes
//!   back to its place.
//! - [`tidy`] with [`Pass::Settle`] runs when a document or the project
//!   closes, the app quits and a project opens: held images nothing mentions
//!   go to the system Trash (or are deleted), and so do recorded images
//!   saved but never inserted.
//!
//! The rule that matters most: an image that any text file in the project,
//! or any unsaved buffer, mentions by name (with or without its extension) is
//! never moved, and neither is a file that is not in the record, whose
//! contents changed since it was saved, or that is no longer at its path.
//! When the project cannot be read completely, nothing is moved.

mod references;
#[cfg(test)]
mod tests;
mod unused;

use super::paths::{available_path, safe_path, validate_user_entry};
use crate::project_fs::ProjectDir;
use crate::util::err;
use references::mentioned_by;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
pub use unused::{list_unused_images, remove_unused_images, Removal as UnusedRemoval, UnusedImage};

const RECORD_PATH: &str = ".research/editor-images.json";
const HELD_FOLDER: &str = ".research/held-images";

/// One writer at a time: the record is read, changed and written whole, and
/// the editors call from several threads.
static RECORD_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u32,
    images: Vec<Image>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    /// Where the editor saved it, relative to the project.
    path: String,
    /// The document it was saved from, when the editor knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    document: Option<String>,
    sha256: String,
    size: u64,
    /// Seconds since the Unix epoch.
    recorded_at: u64,
    /// Where it waits while held, relative to the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held: Option<String>,
}

/// Where a recorded image goes once nothing mentions it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// The system Trash, where it can be taken back.
    Trash,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// After a buffer changed: hold what nothing mentions, put back what
    /// something mentions.
    Hold,
    /// A document or the project closed, the app is quitting or a project
    /// opened: put back what something mentions, then dispose of the rest.
    Settle,
}

pub struct Options<'a> {
    /// The text of every open buffer, saved or not.
    pub buffers: &'a [String],
    pub destination: Destination,
    /// Images recorded less than this many seconds ago are left alone: the
    /// editor that saved one inserts it moments later.
    pub grace_seconds: u64,
    /// Settle only the images saved from this document, or from a folder.
    pub only_documents_under: Option<&'a str>,
    /// A [`Pass::Hold`] looks at an image no buffer mentions only when the
    /// document it was saved from is in this list (`None`: any document), so
    /// an edit pause does not read the project for images of closed files.
    pub open_documents: Option<&'a [String]>,
    /// A [`Pass::Settle`] in a project linked to Overleaf runs only when this
    /// is set: the caller is closing a document or the project and its sync
    /// is idle. A sweep at any other time could delete a file Overleaf is
    /// about to upload again.
    pub after_close: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub held: Vec<String>,
    pub restored: Vec<String>,
    /// Sent to the Trash or deleted.
    pub removed: Vec<String>,
    /// Left where they were because the Trash could not take them.
    pub kept: Vec<String>,
}

impl Report {
    pub fn changed_the_tree(&self) -> bool {
        !(self.held.is_empty() && self.restored.is_empty() && self.removed.is_empty())
    }
}

/// Remember that an editor saved the image at `path` (relative to the
/// project) from `document`. Calling it again for the same path replaces the
/// earlier entry.
pub fn record_editor_image(root: &Path, path: &str, document: Option<&str>) -> Result<(), String> {
    let _guard = RECORD_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    validate_user_entry(path)?;
    let absolute = safe_path(root, path)?;
    let bytes = fs::read(&absolute).map_err(err)?;
    let mut record = load(root);
    record.images.retain(|image| image.path != path);
    record.images.push(Image {
        path: path.to_string(),
        document: document.map(str::to_string),
        sha256: digest(&bytes),
        size: bytes.len() as u64,
        recorded_at: now(),
        held: None,
    });
    save(root, &record)
}

/// Whether the record holds anything to look after; a pass over a project
/// with no recorded image reads nothing else.
pub fn has_recorded_images(root: &Path) -> bool {
    !load(root).images.is_empty()
}

/// Bring the project's recorded images in line with what mentions them.
pub fn tidy(root: &Path, pass: Pass, options: &Options) -> Result<Report, String> {
    let _guard = RECORD_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut record = load(root);
    if record.images.is_empty() {
        return Ok(Report::default());
    }
    if !may_hold(root) && (pass == Pass::Hold || !options.after_close) {
        return Ok(Report::default());
    }
    let mut report = Report::default();
    let before = record.images.len();
    // A held file whose bytes changed stays on the record so it is put back
    // rather than forgotten in the hold folder.
    record.images.retain(|image| still_ours(root, image) || image.held.is_some());
    let mut changed = record.images.len() != before;

    let hold_pass = pass == Pass::Hold;
    let candidates: Vec<usize> = (0..record.images.len())
        .filter(|&index| {
            let image = &record.images[index];
            in_scope(image, options.only_documents_under)
                && (!hold_pass
                    || image.held.is_some()
                    || options.open_documents.is_none_or(|open| {
                        image.document.as_ref().is_some_and(|document| open.contains(document))
                    }))
        })
        .collect();
    // A held image comes back from a buffer's mention alone in a hold pass;
    // every other answer reads the project's files too.
    let reads_files = |index: &usize| !(hold_pass && record.images[*index].held.is_some());
    let (full, buffered): (Vec<usize>, Vec<usize>) =
        candidates.iter().partition(|i| reads_files(i));
    let full_paths: Vec<&str> = full.iter().map(|&i| record.images[i].path.as_str()).collect();
    let buffered_paths: Vec<&str> =
        buffered.iter().map(|&i| record.images[i].path.as_str()).collect();
    let mut answers = std::collections::BTreeMap::new();
    if !full_paths.is_empty() {
        answers.extend(full.iter().copied().zip(mentioned_by(
            root,
            &full_paths,
            options.buffers,
            None,
        )?));
    }
    answers.extend(
        buffered.iter().copied().zip(references::mentioned_in(&buffered_paths, options.buffers)),
    );
    let mentioned: Vec<bool> = candidates.iter().map(|index| answers[index]).collect();

    let mut finished = BTreeSet::new();
    for (&index, mentioned) in candidates.iter().zip(mentioned) {
        let image = &mut record.images[index];
        let young = now().saturating_sub(image.recorded_at) < options.grace_seconds;
        match (mentioned, image.held.is_some(), pass) {
            (true, true, _) => {
                if put_back(root, image) {
                    report.restored.push(image.path.clone());
                    changed = true;
                }
            }
            (true, false, _) | (false, true, Pass::Hold) => {}
            (false, false, Pass::Hold) if young => {}
            (false, false, Pass::Hold) => {
                if hold(root, image) {
                    report.held.push(image.path.clone());
                    changed = true;
                }
            }
            (false, _, Pass::Settle) if young => {}
            (false, _, Pass::Settle) => {
                changed = true;
                if dispose(root, image, options.destination) {
                    report.removed.push(image.path.clone());
                    finished.insert(index);
                } else {
                    report.kept.push(image.path.clone());
                    // Forgotten only once the file is back at its own path;
                    // one still in the hold folder stays on the record.
                    if image.held.is_none() {
                        finished.insert(index);
                    }
                }
            }
        }
    }
    let mut index = 0;
    record.images.retain(|_| {
        index += 1;
        !finished.contains(&(index - 1))
    });
    if changed {
        save(root, &record)?;
    }
    Ok(report)
}

/// The recorded images that closing in on `deleted` (a document or a folder
/// about to be removed from the project) would leave with nothing mentioning
/// them: what the delete confirmation says goes along with it.
pub fn images_leaving_with(
    root: &Path, deleted: &str, buffers: &[String],
) -> Result<Vec<String>, String> {
    let _guard = RECORD_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let record = load(root);
    let ours: Vec<&Image> = record
        .images
        .iter()
        .filter(|image| in_scope(image, Some(deleted)) && still_ours(root, image))
        .collect();
    let paths: Vec<&str> = ours.iter().map(|image| image.path.as_str()).collect();
    let mentioned = mentioned_by(root, &paths, buffers, Some(deleted))?;
    Ok(ours
        .iter()
        .zip(mentioned)
        .filter(|(_, mentioned)| !mentioned)
        .map(|(image, _)| image.path.clone())
        .collect())
}

/// A held image something asks for by path (the visual editor loading it)
/// goes back to its place at once. True when `path` is back in the project.
pub fn restore_held_image(root: &Path, path: &str) -> bool {
    let _guard = RECORD_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut record = load(root);
    let Some(image) = record.images.iter_mut().find(|image| image.path == path) else {
        return false;
    };
    if image.held.is_none() {
        return false;
    }
    let restored = put_back(root, image);
    if restored && save(root, &record).is_err() {
        log::warn!(target: "lattice::project", "Could not write the editor image record");
    }
    restored
}

/// Images in a project linked to Overleaf are never held: a hold followed by
/// an undo would delete the file there and upload it again. A link that
/// cannot be read counts as one.
fn may_hold(root: &Path) -> bool {
    matches!(crate::overleaf::project_link(root), Ok(None))
}

fn in_scope(image: &Image, only_documents_under: Option<&str>) -> bool {
    let Some(prefix) = only_documents_under else { return true };
    let prefix = prefix.trim_end_matches('/');
    image.document.as_deref().is_some_and(|document| {
        document == prefix
            || document.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/'))
    })
}

/// The record still describes the file: it is where the editor saved it (or
/// waits in the hold) and has the size it had. A renamed, moved, deleted or
/// rewritten file leaves the record.
fn still_ours(root: &Path, image: &Image) -> bool {
    let place = image.held.as_deref().unwrap_or(&image.path);
    safe_path(root, place)
        .ok()
        .and_then(|path| fs::symlink_metadata(path).ok())
        .is_some_and(|metadata| metadata.is_file() && metadata.len() == image.size)
}

/// The bytes are the ones recorded, read right before the file moves.
fn unchanged(root: &Path, image: &Image) -> bool {
    let place = image.held.as_deref().unwrap_or(&image.path);
    safe_path(root, place)
        .ok()
        .and_then(|path| fs::read(path).ok())
        .is_some_and(|bytes| digest(&bytes) == image.sha256)
}

fn hold(root: &Path, image: &mut Image) -> bool {
    if !unchanged(root, image) {
        return false;
    }
    let name = image.path.rsplit('/').next().unwrap_or(&image.path);
    let folder = format!("{HELD_FOLDER}/{}-{}", &image.sha256[..12], image.recorded_at);
    let target = Path::new(root).join(&folder);
    let destination = available_path(&target, name, true, &BTreeSet::new());
    let Some(destination_name) = destination.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let held = format!("{folder}/{destination_name}");
    match ProjectDir::open(root).and_then(|dir| dir.move_file(&image.path, &held)) {
        Ok(()) => {
            image.held = Some(held);
            true
        }
        Err(error) => {
            log::warn!(target: "lattice::project", "Could not hold {}: {error}", image.path);
            false
        }
    }
}

/// Move a held image back to where it was saved. A file that has taken the
/// place since keeps it, and the image stays held.
fn put_back(root: &Path, image: &mut Image) -> bool {
    let Some(held) = image.held.clone() else { return false };
    match ProjectDir::open(root).and_then(|dir| dir.move_file(&held, &image.path)) {
        Ok(()) => {
            image.held = None;
            remove_empty_folder(root, &held);
            true
        }
        Err(error) => {
            log::warn!(target: "lattice::project", "Could not put {} back: {error}", image.path);
            false
        }
    }
}

/// Send the image to `destination`. When that fails the file is kept, back
/// at its own place when it was held (and still held when that fails too).
fn dispose(root: &Path, image: &mut Image, destination: Destination) -> bool {
    if !unchanged(root, image) {
        put_back(root, image);
        return false;
    }
    let place = image.held.clone().unwrap_or_else(|| image.path.clone());
    let Ok(absolute) = safe_path(root, &place) else { return false };
    match send_out(&absolute, destination) {
        Ok(()) => {
            remove_empty_folder(root, &place);
            true
        }
        Err(error) => {
            log::warn!(target: "lattice::project", "Kept {} in the project: {error}", image.path);
            put_back(root, image);
            false
        }
    }
}

/// Move the file at `absolute` to the system Trash, or delete it for good.
/// The one place a file leaves the project, shared with the unused-images
/// review.
fn send_out(absolute: &Path, destination: Destination) -> Result<(), String> {
    match destination {
        Destination::Trash => to_trash(absolute),
        Destination::Delete => fs::remove_file(absolute).map_err(err),
    }
}

/// On macOS the crate's default asks Finder through Apple Events, which a
/// hardened-runtime app cannot do without an entitlement and a permission
/// prompt; the file manager call needs neither and still lands in the Trash.
fn to_trash(path: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(path).map_err(err)
}

fn remove_empty_folder(root: &Path, held: &str) {
    if let Some(folder) = Path::new(held).parent() {
        let _ = fs::remove_dir(root.join(folder));
    }
}

fn load(root: &Path) -> Record {
    let Ok(path) = safe_path(root, RECORD_PATH) else { return Record::default() };
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
            log::warn!(target: "lattice::project", "Ignoring an unreadable editor image record: {error}");
            Record::default()
        }),
        Err(_) => Record::default(),
    }
}

fn save(root: &Path, record: &Record) -> Result<(), String> {
    let record = Record { version: 1, images: record.images.clone() };
    let text = serde_json::to_string_pretty(&record).map_err(err)?;
    ProjectDir::open(root)?.atomic_write(RECORD_PATH, text.as_bytes())
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs())
}
