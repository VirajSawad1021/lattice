//! The classic app's host switch: `mcp/host.json` in its data folder.
//!
//! The classic app keeps its settings in the web page's local storage, which
//! `lattice-mcp-bridge setup` cannot reach, so the switch is a file Rust owns.
//! The app opens it at launch and watches it while it runs; the bridge writes
//! `{"enabled": true}` after it connects an agent. A missing or unreadable file
//! is off, which is the default: nothing listens until someone connects an
//! agent or turns the switch on, and what they chose stays through restarts
//! and updates because nothing but those two rewrites it.
//!
//! The bridge binary includes this file by path, so it uses only std and
//! `serde_json`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

/// The file's name, in the `mcp` folder of the app's data folder.
pub const FILE_NAME: &str = "host.json";

pub fn path_in(data: &Path) -> PathBuf {
    data.join("mcp").join(FILE_NAME)
}

/// What the file says: `None` when it is missing or unreadable.
pub fn read(data: &Path) -> Option<bool> {
    let text = fs::read_to_string(path_in(data)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value.get("enabled")?.as_bool()
}

/// Save the choice in one step, so a reader never sees half of it.
pub fn write(data: &Path, enabled: bool) -> Result<(), String> {
    let path = path_in(data);
    let dir = path.parent().ok_or("The host file has no folder.")?;
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let staged = dir.join(format!("{FILE_NAME}.{}", std::process::id()));
    let mut body = serde_json::to_string_pretty(&json!({ "enabled": enabled }))
        .map_err(|error| error.to_string())?;
    body.push('\n');
    fs::write(&staged, body).map_err(|error| format!("{}: {error}", staged.display()))?;
    fs::rename(&staged, &path).map_err(|error| {
        let _ = fs::remove_file(&staged);
        format!("{}: {error}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_off_until_a_choice_is_saved_and_the_choice_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        write(dir.path(), true).unwrap();
        assert_eq!(read(dir.path()), Some(true));
        write(dir.path(), false).unwrap();
        assert_eq!(read(dir.path()), Some(false));
        fs::write(path_in(dir.path()), "{not json").unwrap();
        assert_eq!(read(dir.path()), None);
    }
}
