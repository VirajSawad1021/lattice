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

/// The longest `PATH` value, in UTF-16 units, an agent's command is given on
/// Windows. An npm-installed agent is a `.cmd` shim that runs `node` through
/// cmd.exe, and cmd.exe drops an inherited variable longer than 8191
/// characters whole rather than cutting it (KB 830473), so the shim then
/// finds no `node`. The article does not say whether `PATH=` counts, so it is
/// taken off.
pub const CMD_PATH_LIMIT: usize = 8191 - "PATH=".len();

/// The folders of `dirs` an agent's command is given as its `PATH`, in order:
/// each folder once, under its first spelling, and none the system's `PATH`
/// cannot hold (a `"` on Windows, where no file name has one; a `:`
/// elsewhere), so joining them cannot fail. On Windows, where a folder is the
/// same whatever its case, slashes or trailing slash, the list also stops at
/// the last folder that fits in [`CMD_PATH_LIMIT`]: past it cmd.exe would
/// read none of them.
pub fn path_folders(dirs: impl IntoIterator<Item = PathBuf>, windows: bool) -> Vec<PathBuf> {
    path_folders_within(dirs, windows, if windows { CMD_PATH_LIMIT } else { usize::MAX })
}

fn path_folders_within(
    dirs: impl IntoIterator<Item = PathBuf>, windows: bool, limit: usize,
) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut length = 0;
    for dir in dirs {
        let text = dir.to_string_lossy();
        if text.is_empty() || text.contains(if windows { '"' } else { ':' }) {
            continue;
        }
        let key = folder_key(&text, windows);
        if keys.contains(&key) {
            continue;
        }
        // Windows' `join_paths` quotes a folder that holds the separator.
        let quotes = if windows && text.contains(';') { 2 } else { 0 };
        let added = usize::from(!kept.is_empty()) + text.encode_utf16().count() + quotes;
        if length + added > limit {
            break;
        }
        length += added;
        keys.push(key);
        kept.push(dir);
    }
    kept
}

/// What two spellings of one folder have in common. Trailing slashes go,
/// except the one a root needs: `C:\` is the drive's root, but `C:` is the
/// folder that drive is in now.
fn folder_key(text: &str, windows: bool) -> String {
    let (text, separator) = if windows {
        (text.replace('/', "\\").to_lowercase(), '\\')
    } else {
        (text.to_string(), '/')
    };
    let trimmed = text.trim_end_matches(separator);
    if trimmed.len() < text.len() && (trimmed.is_empty() || trimmed.ends_with(':')) {
        format!("{trimmed}{separator}")
    } else {
        trimmed.to_string()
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

    // The bug: on a Windows runner the bridge gave Codex's npm shim the
    // registry's PATH and then the process's own twice, past what cmd.exe
    // reads, so the shim found no `node`. These are a few of that runner's
    // folders, some again in another spelling Windows reads as the same one.
    #[test]
    fn a_path_names_each_folder_once() {
        let dirs = [
            r"C:\Program Files\nodejs\",
            r"C:\npm\prefix",
            r"C:\Windows\system32",
            r"C:\Program Files\nodejs",
            r"c:\windows\System32\",
            "C:/npm/prefix",
            r"C:\Strawberry\c\bin",
        ];
        assert_eq!(
            path_folders(dirs.map(PathBuf::from), true),
            [
                r"C:\Program Files\nodejs\",
                r"C:\npm\prefix",
                r"C:\Windows\system32",
                r"C:\Strawberry\c\bin"
            ]
            .map(PathBuf::from)
        );
        // Elsewhere case tells folders apart, and a `:` cannot be in a PATH.
        assert_eq!(
            path_folders(
                ["/usr/bin", "/usr/bin/", "/Usr/bin", "/opt/a:b", "/"].map(PathBuf::from),
                false
            ),
            ["/usr/bin", "/Usr/bin", "/"].map(PathBuf::from)
        );
    }

    // cmd.exe drops a PATH longer than 8191 characters less `PATH=`: 8186.
    #[test]
    fn a_windows_path_stops_at_what_cmd_reads() {
        let folder = |units: usize| PathBuf::from(format!(r"C:\{}", "a".repeat(units - 3)));
        let node = PathBuf::from(r"C:\Program Files\nodejs");
        // 4092 + `;` + 4093 is 8186 units: both fit, and nothing more does.
        let dirs = [folder(4092), folder(4093), node.clone()];
        assert_eq!(path_folders(dirs.clone(), true), dirs[..2]);
        // 4092 + `;` + 4094 is one past it. The short folder after it is not
        // kept either: a folder is never searched ahead of one before it.
        assert_eq!(path_folders([folder(4092), folder(4094), node], true), [folder(4092)]);
        // Elsewhere nothing reads PATH with a limit.
        let folder = |units: usize| PathBuf::from(format!("/{}", "a".repeat(units - 1)));
        let dirs = [folder(4092), folder(4094), PathBuf::from("/usr/local/bin")];
        assert_eq!(path_folders(dirs.clone(), false), dirs);
    }

    // Formal verification, bounded check: every list of up to four folders
    // drawn from these spellings, at every limit up to 24 units. What each
    // spelling names (`None`: a PATH cannot hold it) and how many units it
    // takes once joined are typed here, not worked out by the code.
    #[test]
    fn every_short_windows_path_keeps_the_first_spelling_of_each_folder_that_fits() {
        const SPELLINGS: [(&str, Option<u8>, usize); 8] = [
            (r"C:\a", Some(0), 4),
            (r"c:\A\", Some(0), 5),
            ("C:/a", Some(0), 4),
            (r"C:\b;c", Some(1), 8), // joined in quotes, as it holds the separator
            (r"C:\", Some(2), 3),
            (r"C:\\", Some(2), 4),
            ("C:", Some(3), 2), // the folder drive C: is in now, not its root
            (r#"C:\x""#, None, 0),
        ];
        let mut cases = 0;
        for size in 0..=4u32 {
            for mut code in 0..SPELLINGS.len().pow(size) {
                let picks: Vec<usize> = (0..size)
                    .map(|_| {
                        let pick = code % SPELLINGS.len();
                        code /= SPELLINGS.len();
                        pick
                    })
                    .collect();
                let mut firsts: Vec<usize> = Vec::new();
                for &pick in &picks {
                    if let Some(folder) = SPELLINGS[pick].1
                        && !firsts.iter().any(|&first| SPELLINGS[first].1 == Some(folder))
                    {
                        firsts.push(pick);
                    }
                }
                for limit in 0..=24 {
                    let kept = path_folders_within(
                        picks.iter().map(|&pick| PathBuf::from(SPELLINGS[pick].0)),
                        true,
                        limit,
                    );
                    // The most leading first spellings whose units and `;`s fit.
                    let fit = (0..=firsts.len())
                        .rev()
                        .find(|&n| {
                            firsts[..n].iter().map(|&first| SPELLINGS[first].2).sum::<usize>()
                                + n.saturating_sub(1)
                                <= limit
                        })
                        .unwrap();
                    let expected: Vec<PathBuf> = firsts[..fit]
                        .iter()
                        .map(|&first| PathBuf::from(SPELLINGS[first].0))
                        .collect();
                    assert_eq!(kept, expected, "{picks:?} within {limit}");
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, (1 + 8 + 64 + 512 + 4096) * 25);
    }
}
