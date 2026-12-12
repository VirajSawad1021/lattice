use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub(super) struct LogTail {
    pub(super) path: PathBuf,
    pub(super) offset: u64,
}

/// The last few noteworthy (or, failing that, last few) lines this startup
/// attempt appended to the sidecar logs.
pub(super) fn startup_log_excerpt(logs: &[LogTail]) -> Option<String> {
    let output =
        logs.iter().filter_map(|log| read_log_since(&log.path, log.offset)).collect::<Vec<_>>();
    let output = output.join("\n");
    let lines = output.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>();
    if lines.is_empty() {
        return None;
    }
    let noteworthy = lines
        .iter()
        .copied()
        .filter(|line| {
            let normalized = line.to_ascii_lowercase();
            ["error", "failed", "locked", "missing", "denied", "unrecognized"]
                .iter()
                .any(|marker| normalized.contains(marker))
        })
        .collect::<Vec<_>>();
    let selected = if noteworthy.is_empty() { &lines } else { &noteworthy };
    let excerpt = selected[selected.len().saturating_sub(4)..].join(" | ");
    let char_count = excerpt.chars().count();
    Some(if char_count > 1_200 {
        format!("…{}", excerpt.chars().skip(char_count - 1_200).collect::<String>())
    } else {
        excerpt
    })
}

fn read_log_since(path: &Path, offset: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(offset.min(length))).ok()?;
    let mut output = String::new();
    file.read_to_string(&mut output).ok()?;
    (!output.is_empty()).then_some(output)
}
