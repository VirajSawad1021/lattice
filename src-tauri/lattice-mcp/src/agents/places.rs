//! Where agents' programs and files are: the parts of the agent list that are
//! plain path and text handling, so every system's rules can be read and run
//! on any system.

use std::path::{Path, PathBuf};

/// `path` without Windows' extended-length prefix: `\\?\C:\…` becomes `C:\…`
/// and `\\?\UNC\server\share` becomes `\\server\share`. `fs::canonicalize`
/// returns that spelling on Windows, and a path written into another
/// program's config must be the one a person (and a program that does not
/// know the prefix) reads. A `\\?\` path that names no drive, such as
/// `\\?\Volume{…}\`, keeps its prefix: without it the path would mean
/// something else. Same rule as lattice-core's `host_paths`, which the bridge
/// cannot link. Any other path is returned as it is.
pub fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// The path a program inside WSL uses for a Windows path: `C:\Users\me\x`
/// is `/mnt/c/Users/me/x`. `None` for a path with no drive letter.
pub fn wsl_path(path: &Path) -> Option<String> {
    let text = plain_path(path).to_string_lossy().into_owned();
    let bytes = text.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    Some(format!("/mnt/{drive}/{}", text[3..].replace('\\', "/")))
}

/// Whether `folder` exists under `root`. A trailing `*` stands for the rest of
/// a name: `Claude_*` is any folder there that starts with `Claude_`, as an
/// MSIX package's folder carries a publisher hash after the app's name.
pub fn exists(root: &Path, folder: &str) -> bool {
    match folder.strip_suffix('*') {
        Some(prefix) => starting_with(root, prefix).is_some(),
        None => root.join(folder).exists(),
    }
}

/// The first folder in `root` (by name) whose name starts with `prefix`.
pub fn starting_with(root: &Path, prefix: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Add each of `extra` that `path` does not hold yet, in order.
pub fn push_new(path: &mut Vec<PathBuf>, extra: impl IntoIterator<Item = PathBuf>) {
    for dir in extra {
        if !path.contains(&dir) {
            path.push(dir);
        }
    }
}

/// The extensions to try after a command's name on Windows, from `PATHEXT`
/// (`.COM;.EXE;.BAT;.CMD` by default), in its order. An agent installed with
/// npm is a `.cmd` shim and one installed by its own installer an `.exe`, so
/// only those two are tried; `.cmd` runs through Rust's own cmd.exe quoting.
pub fn path_ext(value: Option<&str>) -> Vec<String> {
    let listed: Vec<String> = value
        .unwrap_or(".COM;.EXE;.BAT;.CMD")
        .split(';')
        .map(str::to_ascii_lowercase)
        .filter(|ext| matches!(ext.as_str(), ".exe" | ".cmd"))
        .collect();
    if listed.is_empty() { vec![".exe".to_string(), ".cmd".to_string()] } else { listed }
}

/// The first file in `path` that is `command` with one of `exts` after it, or
/// `command` itself when `exts` is empty.
pub fn find_program(path: &[PathBuf], exts: &[String], command: &str) -> Option<PathBuf> {
    path.iter().find_map(|dir| {
        if exts.is_empty() {
            let candidate = dir.join(command);
            return candidate.is_file().then_some(candidate);
        }
        exts.iter().find_map(|ext| {
            let candidate = dir.join(format!("{command}{ext}"));
            candidate.is_file().then_some(candidate)
        })
    })
}

/// `text` with each `%NAME%` replaced by what `get` says it is. One `get`
/// cannot answer stays as written, as the registry's own expansion leaves it.
pub fn expand_vars(text: &str, get: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match get(&after[..end]) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The folders of a `PATH` value out of the registry: split at `;`, each
/// `%VAR%` expanded, empty parts and quotes dropped.
pub fn split_registry_path(
    value: &str, get: impl Fn(&str) -> Option<String> + Copy,
) -> Vec<PathBuf> {
    value
        .split(';')
        .map(|part| expand_vars(part.trim().trim_matches('"'), get))
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The task's brief: the `\\?\` prefix `canonicalize` returns is dropped
    // before a path goes into another program's config.
    #[test]
    fn extended_length_prefix_is_dropped_only_where_it_means_nothing() {
        let plain = |text: &str| plain_path(Path::new(text)).to_string_lossy().into_owned();
        assert_eq!(plain(r"\\?\C:\Users\me\bin"), r"C:\Users\me\bin");
        assert_eq!(plain(r"\\?\UNC\server\share\bin"), r"\\server\share\bin");
        assert_eq!(plain(r"\\?\Volume{1234}\bin"), r"\\?\Volume{1234}\bin");
        assert_eq!(plain(r"C:\Users\me"), r"C:\Users\me");
        assert_eq!(plain("/Users/me"), "/Users/me");
    }

    #[test]
    fn a_windows_path_has_a_wsl_spelling() {
        let wsl = |text: &str| wsl_path(Path::new(text));
        assert_eq!(
            wsl(r"C:\Users\me\AppData\Local\app.leo1oel.researchwriter\bin\lattice-mcp-bridge.exe")
                .as_deref(),
            Some(
                "/mnt/c/Users/me/AppData/Local/app.leo1oel.researchwriter/bin/lattice-mcp-bridge.exe"
            )
        );
        assert_eq!(wsl(r"\\?\D:\x").as_deref(), Some("/mnt/d/x"));
        assert_eq!(wsl(r"\\server\share\x"), None);
        assert_eq!(wsl("/usr/bin/x"), None);
    }

    #[test]
    fn registry_path_is_expanded_and_cleaned() {
        let get = |name: &str| match name {
            "SystemRoot" => Some(r"C:\Windows".to_string()),
            "USERPROFILE" => Some(r"C:\Users\me".to_string()),
            _ => None,
        };
        assert_eq!(
            split_registry_path(
                r"%SystemRoot%\system32;;%USERPROFILE%\AppData\Local\Microsoft\WindowsApps; %UNSET%\x;50%;",
                get
            ),
            [
                PathBuf::from(r"C:\Windows\system32"),
                PathBuf::from(r"C:\Users\me\AppData\Local\Microsoft\WindowsApps"),
                PathBuf::from(r"%UNSET%\x"),
                PathBuf::from("50%"),
            ]
        );
    }

    #[test]
    fn pathext_keeps_exe_and_cmd_in_its_own_order() {
        assert_eq!(path_ext(Some(".COM;.CMD;.EXE;.VBS")), [".cmd", ".exe"]);
        assert_eq!(path_ext(None), [".exe", ".cmd"]);
        assert_eq!(path_ext(Some(".VBS")), [".exe", ".cmd"]);
    }

    #[test]
    fn a_command_is_found_by_extension_in_path_order() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("claude.cmd"), "").unwrap();
        std::fs::write(second.join("claude.exe"), "").unwrap();
        std::fs::write(second.join("codex"), "").unwrap();
        let path = [first.clone(), second.clone()];
        let exts = path_ext(None);
        // A folder earlier on PATH wins over a better extension later.
        assert_eq!(find_program(&path, &exts, "claude"), Some(first.join("claude.cmd")));
        assert_eq!(find_program(&path, &exts, "codex"), None);
        assert_eq!(find_program(&path, &[], "codex"), Some(second.join("codex")));
    }
}
