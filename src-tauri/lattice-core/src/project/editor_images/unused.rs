//! The "Unused images…" review: every image in the project that no text file
//! mentions, offered for removal, and the removal the writer confirms.
//!
//! Unlike the automatic cleanup this looks at any image, wherever it came
//! from, so nothing here moves a file on its own: [`list_unused_images`]
//! only reads, and [`remove_unused_images`] checks the references again
//! right before it moves each file the writer ticked. The reference check
//! and the move are the automatic cleanup's own.

use super::references::{mentioned_by, project_walk};
use super::{digest, load, save, send_out, still_ours, Destination, RECORD_LOCK};
use crate::project::paths::safe_path;
use crate::util::err;
use std::fs;
use std::path::Path;

/// The formats the review looks for, lowercase.
const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "svg", "pdf"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedImage {
    /// Relative to the project, with `/` separators.
    pub path: String,
    pub size: u64,
    /// An editor saved this file and it is unchanged since: the review
    /// ticks it by default. Anything else is the writer's to pick.
    pub recorded: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Removal {
    /// Sent to the Trash or deleted.
    pub removed: Vec<String>,
    /// Mentioned by a file or buffer since the list was made, or no longer an
    /// image in the project: left where they are.
    pub kept: Vec<String>,
    /// The Trash or the file system refused: left where they are.
    pub failed: Vec<String>,
}

fn is_image(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| IMAGE_EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

/// The images no text file in the project and none of `buffers` mentions, by
/// path. `.git` and `.research` are not looked into. An error means the
/// references could not all be read, and the answer is not given.
pub fn list_unused_images(root: &Path, buffers: &[String]) -> Result<Vec<UnusedImage>, String> {
    let mut images = Vec::new();
    for entry in project_walk(root) {
        let entry = entry.map_err(err)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative =
            entry.path().strip_prefix(root).map_err(err)?.to_string_lossy().replace('\\', "/");
        if !is_image(&relative) {
            continue;
        }
        let size = entry.metadata().map_err(err)?.len();
        images.push((relative, size));
    }
    images.sort();
    let paths: Vec<&str> = images.iter().map(|(path, _)| path.as_str()).collect();
    let mentioned = mentioned_by(root, &paths, buffers, None)?;
    let record = {
        let _guard = RECORD_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        load(root)
    };
    Ok(images
        .into_iter()
        .zip(mentioned)
        .filter(|(_, mentioned)| !mentioned)
        .map(|((path, size), _)| {
            let recorded = record.images.iter().any(|image| {
                image.path == path
                    && image.held.is_none()
                    && still_ours(root, image)
                    && fs::read(root.join(&path)).is_ok_and(|bytes| digest(&bytes) == image.sha256)
            });
            UnusedImage { path, size, recorded }
        })
        .collect())
}

/// Move the ticked `paths` to `destination`, each only when it is still an
/// image inside the project that no text file and none of `buffers` mentions.
/// An error before anything moved means the references could not be read.
pub fn remove_unused_images(
    root: &Path, paths: &[String], buffers: &[String], destination: Destination,
) -> Result<Removal, String> {
    let mut removal = Removal::default();
    let mut candidates: Vec<&str> = Vec::new();
    for path in paths {
        // A path outside the review's reach (a ticked row turned into a
        // folder, a link, `.git`) is never touched.
        let first = path.split('/').next().unwrap_or_default();
        let plain_file = safe_path(root, path)
            .ok()
            .and_then(|absolute| fs::symlink_metadata(absolute).ok())
            .is_some_and(|metadata| metadata.is_file());
        if is_image(path) && plain_file && first != ".git" && first != ".research" {
            candidates.push(path);
        } else {
            removal.kept.push(path.clone());
        }
    }
    let mentioned = mentioned_by(root, &candidates, buffers, None)?;
    let _guard = RECORD_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut record = load(root);
    for (path, mentioned) in candidates.into_iter().zip(mentioned) {
        if mentioned {
            removal.kept.push(path.to_string());
            continue;
        }
        let Ok(absolute) = safe_path(root, path) else {
            removal.kept.push(path.to_string());
            continue;
        };
        match send_out(&absolute, destination) {
            Ok(()) => {
                record.images.retain(|image| !(image.path == path && image.held.is_none()));
                removal.removed.push(path.to_string());
            }
            Err(error) => {
                log::warn!(target: "lattice::project", "Kept {path} in the project: {error}");
                removal.failed.push(path.to_string());
            }
        }
    }
    if !removal.removed.is_empty() {
        save(root, &record)?;
    }
    Ok(removal)
}

#[cfg(test)]
mod tests;
