//! Resolves an opened file or folder path (double-click, CLI argument, or
//! single-instance handoff) to the Lattice project folder and relative file.
//!
//! Shared between the classic Tauri shell (Windows/Linux) and the native GPUI
//! app (macOS).

use super::manifest::{
    declares_document_class, normalize_relative, parse_tex_magic_comments, MANIFEST_PATH,
};
use crate::util::err;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Maximum ancestor levels to climb when searching for an existing
/// `.research/project.json` (Rule 1).
const MAX_MANIFEST_ASCENT: usize = 3;
/// Maximum ancestor levels to climb when looking for a `.tex` file that
/// `\input`/`\include`s a chapter without `\documentclass` (Rule 3).
const MAX_INCLUDE_ASCENT: usize = 2;
/// Cap on how many bytes we read from a `.tex` file when inspecting headers or
/// `\input`/`\include` directives.
const MAX_INSPECT_BYTES: usize = 512 * 1024;
/// Cap on `.tex` files scanned per ancestor directory in Rule 3.
const MAX_ANCESTOR_TEX_FILES: usize = 100;

/// Why a resolved project root requires user confirmation before Lattice writes
/// `.research/` and `.gitignore` into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SharedFolderKind {
    Home,
    AboveHome,
    Desktop,
    Downloads,
    Documents,
    DriveRoot,
    Temp,
}

/// The project folder and optional relative file resolved from an opened path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedOpenTarget {
    pub project_root: PathBuf,
    /// Forward-slashed path relative to `project_root` when a file was opened.
    pub file: Option<String>,
    /// Set when `project_root` is a shared or system folder that must not be
    /// adopted without the user's explicit choice.
    pub confirmation: Option<SharedFolderKind>,
}

/// System and user folders that bound ancestor searches and require
/// confirmation before being adopted as a project.
#[derive(Debug, Clone, Default)]
pub struct KnownFolders {
    pub home: Option<PathBuf>,
    pub desktop: Vec<PathBuf>,
    pub downloads: Vec<PathBuf>,
    pub documents: Vec<PathBuf>,
    pub temp: Vec<PathBuf>,
}

impl KnownFolders {
    pub fn detect() -> Self {
        let home = crate::host_paths::home_dir().map(canonical_or_raw);
        let mut desktop = Vec::new();
        let mut downloads = Vec::new();
        let mut documents = Vec::new();

        if let Some(ref home_dir) = home {
            push_unique(&mut desktop, home_dir.join("Desktop"));
            push_unique(&mut downloads, home_dir.join("Downloads"));
            push_unique(&mut documents, home_dir.join("Documents"));
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::{
                FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads,
            };
            if let Some(path) = windows_known_folder(&FOLDERID_Desktop) {
                push_unique(&mut desktop, path);
            }
            if let Some(path) = windows_known_folder(&FOLDERID_Downloads) {
                push_unique(&mut downloads, path);
            }
            if let Some(path) = windows_known_folder(&FOLDERID_Documents) {
                push_unique(&mut documents, path);
            }
        }

        #[cfg(target_os = "linux")]
        {
            if let Some(ref home_dir) = home {
                for (key, value) in parse_xdg_user_dirs(home_dir) {
                    match key.as_str() {
                        "XDG_DESKTOP_DIR" => push_unique(&mut desktop, value),
                        "XDG_DOWNLOAD_DIR" => push_unique(&mut downloads, value),
                        "XDG_DOCUMENTS_DIR" => push_unique(&mut documents, value),
                        _ => {}
                    }
                }
            }
        }

        let mut temp = Vec::new();
        push_unique(&mut temp, std::env::temp_dir());

        Self { home, desktop, downloads, documents, temp }
    }
}

#[cfg(windows)]
fn windows_known_folder(folder_id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let mut raw: *mut u16 = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(folder_id, 0, std::ptr::null_mut(), &mut raw) };
    if hr != 0 || raw.is_null() {
        return None;
    }
    let len = unsafe {
        let mut n = 0usize;
        while *raw.add(n) != 0 {
            n += 1;
        }
        n
    };
    let slice = unsafe { std::slice::from_raw_parts(raw, len) };
    let path = PathBuf::from(OsString::from_wide(slice));
    unsafe { CoTaskMemFree(raw as *const _) };
    Some(path)
}

#[cfg(target_os = "linux")]
fn parse_xdg_user_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let Ok(content) = fs::read_to_string(config_home.join("user-dirs.dirs")) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            continue;
        };
        let value = raw_value.trim().trim_matches('"');
        let path = if let Some(rest) = value.strip_prefix("$HOME/") {
            home.join(rest)
        } else if value == "$HOME" {
            home.to_path_buf()
        } else if value.starts_with('/') {
            PathBuf::from(value)
        } else {
            continue;
        };
        entries.push((key.trim().to_string(), path));
    }
    entries
}

fn canonical_or_raw(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    let resolved = canonical_or_raw(path);
    if !list.iter().any(|existing| same_path(existing, &resolved)) {
        list.push(resolved);
    }
}

/// Resolve an opened file or folder path using the host's detected folders.
pub fn resolve_open_target(path: &Path) -> Result<ResolvedOpenTarget, String> {
    resolve_open_target_with(path, &KnownFolders::detect())
}

/// Resolve an opened file or folder path against explicit `known` folders.
pub fn resolve_open_target_with(
    path: &Path, known: &KnownFolders,
) -> Result<ResolvedOpenTarget, String> {
    let canonical = path.canonicalize().map_err(err)?;
    if canonical.is_dir() {
        let confirmation = confirmation_for_root(&canonical, known);
        return Ok(ResolvedOpenTarget { project_root: canonical, file: None, confirmation });
    }
    if !canonical.is_file() {
        return Err("The selected path is neither a file nor a folder.".to_string());
    }

    let file_dir = canonical
        .parent()
        .ok_or_else(|| "The selected file has no parent folder.".to_string())?
        .to_path_buf();

    let project_root = resolve_file_project_root(&canonical, &file_dir, known);
    let relative = relative_forward_path(&canonical, &project_root).ok_or_else(|| {
        "Could not compute the file's path inside its project folder.".to_string()
    })?;
    let confirmation = confirmation_for_root(&project_root, known);

    Ok(ResolvedOpenTarget { project_root, file: Some(relative), confirmation })
}

fn confirmation_for_root(root: &Path, known: &KnownFolders) -> Option<SharedFolderKind> {
    let kind = classify_shared_folder(root, known)?;
    // A user folder the person already adopted as a Lattice project is no
    // longer a loose file, so avoid re-asking on every double-click. Temp
    // folders, drive roots, and folders above home still always confirm.
    if matches!(
        kind,
        SharedFolderKind::Home
            | SharedFolderKind::Desktop
            | SharedFolderKind::Downloads
            | SharedFolderKind::Documents
    ) && root.join(MANIFEST_PATH).is_file()
    {
        return None;
    }
    Some(kind)
}

fn resolve_file_project_root(file_canon: &Path, file_dir: &Path, known: &KnownFolders) -> PathBuf {
    // Rule 1: nearest existing Lattice project (.research/project.json) up to
    // 3 levels up, never crossing home, Desktop, Downloads, Documents, or a
    // drive/temp root.
    if let Some(root) = find_existing_project_root(file_dir, known) {
        if starts_with_path(file_canon, &root) {
            return root;
        }
    }

    let is_tex = is_tex_path(file_canon);
    let content = if is_tex { read_capped(file_canon) } else { None };

    // Rule 2: `% !TEX root` or `subfiles` main document -> main document's folder.
    if let Some(ref text) = content {
        if let Some(root) = find_magic_or_subfiles_root(file_canon, file_dir, text) {
            return root;
        }
    }

    // Rule 3: a `.tex` file with no `\documentclass` referenced by a `.tex`
    // file 1 or 2 levels up via `\input`, `\include`, or `\subfile`.
    if let Some(ref text) = content {
        if !declares_document_class(text) {
            if let Some(root) = find_including_tex_root(file_canon, file_dir, known) {
                return root;
            }
        }
    }

    // Rule 4: the file's own folder.
    file_dir.to_path_buf()
}

fn find_existing_project_root(file_dir: &Path, known: &KnownFolders) -> Option<PathBuf> {
    let mut current = Some(file_dir);
    for _ in 0..=MAX_MANIFEST_ASCENT {
        let dir = current?;
        if is_search_boundary(dir, known) {
            break;
        }
        if dir.join(MANIFEST_PATH).is_file() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

fn find_magic_or_subfiles_root(
    file_canon: &Path, file_dir: &Path, content: &str,
) -> Option<PathBuf> {
    let target_rel =
        parse_tex_magic_comments(content).root.or_else(|| parse_subfiles_main(content))?;
    let target_canon = resolve_relative_tex(file_dir, &target_rel)?;
    let candidate_dir = target_canon.parent()?.to_path_buf();
    // Containment invariant: a root document outside an ancestor of the opened
    // file (e.g. a sibling directory) cannot become the project root.
    if !starts_with_path(file_canon, &candidate_dir) {
        return None;
    }
    Some(candidate_dir)
}

/// Extract the main document path from `\documentclass[<main>]{subfiles}`.
fn parse_subfiles_main(content: &str) -> Option<String> {
    let code = strip_tex_comments(content);
    let at = code.find("\\documentclass")?;
    let rest = code[at + "\\documentclass".len()..].trim_start();
    let options = rest.strip_prefix('[')?;
    let end_bracket = options.find(']')?;
    let raw_opt = options[..end_bracket].trim();
    let after_opt = options[end_bracket + 1..].trim_start();
    let (class_name, _) = after_opt.strip_prefix('{')?.split_once('}')?;
    if class_name.trim() != "subfiles" {
        return None;
    }
    let cleaned = raw_opt.trim_matches('"').trim_matches('\'').trim();
    if cleaned.is_empty() {
        return None;
    }
    Some(cleaned.replace('\\', "/"))
}

fn resolve_relative_tex(base_dir: &Path, rel: &str) -> Option<PathBuf> {
    let candidate = base_dir.join(rel);
    if let Ok(canon) = candidate.canonicalize() {
        if canon.is_file() {
            return Some(canon);
        }
    }
    if Path::new(rel).extension().is_none() {
        let with_ext = base_dir.join(format!("{rel}.tex"));
        if let Ok(canon) = with_ext.canonicalize() {
            if canon.is_file() {
                return Some(canon);
            }
        }
    }
    None
}

fn find_including_tex_root(
    file_canon: &Path, file_dir: &Path, known: &KnownFolders,
) -> Option<PathBuf> {
    let mut current = file_dir.parent();
    for _ in 0..MAX_INCLUDE_ASCENT {
        let ancestor = current?;
        if is_search_boundary(ancestor, known) {
            break;
        }
        if let Some(rel) = relative_forward_path(file_canon, ancestor) {
            if directory_has_tex_including(ancestor, &rel) && starts_with_path(file_canon, ancestor)
            {
                return Some(ancestor.to_path_buf());
            }
        }
        current = ancestor.parent();
    }
    None
}

fn directory_has_tex_including(ancestor: &Path, target_rel: &str) -> bool {
    let Ok(entries) = fs::read_dir(ancestor) else {
        return false;
    };
    let mut tex_files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && is_tex_path(path)
                && !path.file_name().and_then(OsStr::to_str).is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    // Deterministic order, checking conventional root names first.
    tex_files.sort_by(|a, b| {
        let rank = |path: &Path| -> u8 {
            match path.file_name().and_then(OsStr::to_str).map(str::to_ascii_lowercase).as_deref() {
                Some("main.tex") => 0,
                Some("paper.tex" | "manuscript.tex" | "root.tex" | "thesis.tex") => 1,
                _ => 2,
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.file_name().cmp(&b.file_name()))
    });
    tex_files.truncate(MAX_ANCESTOR_TEX_FILES);

    for tex_file in tex_files {
        let Some(text) = read_capped(&tex_file) else {
            continue;
        };
        if tex_references_target(&text, target_rel) {
            return true;
        }
    }
    false
}

fn tex_references_target(content: &str, target_rel: &str) -> bool {
    let target_norm = normalize_relative(target_rel).unwrap_or_else(|| target_rel.to_string());
    let target_stem = strip_tex_extension(&target_norm);
    let code = strip_tex_comments(content);

    for macro_name in ["\\input", "\\include", "\\subfile"] {
        let mut search = code.as_str();
        while let Some(pos) = search.find(macro_name) {
            let after = &search[pos + macro_name.len()..];
            // Ensure we did not match a longer command name like `\includegraphics`.
            if after.chars().next().is_some_and(|ch| ch.is_ascii_alphabetic()) {
                search = after;
                continue;
            }
            let trimmed = after.trim_start();
            if let Some(braced) = trimmed.strip_prefix('{') {
                if let Some((arg, rest)) = braced.split_once('}') {
                    let arg = arg.trim().replace('\\', "/");
                    if let Some(norm) = normalize_relative(&arg) {
                        if paths_equal_str(&norm, &target_norm)
                            || paths_equal_str(strip_tex_extension(&norm), target_stem)
                        {
                            return true;
                        }
                    }
                    search = rest;
                    continue;
                }
            }
            search = after;
        }
    }
    false
}

fn strip_tex_comments(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for line in content.lines() {
        let bytes = line.as_bytes();
        let mut i = 0;
        let mut cut = bytes.len();
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'%' {
                cut = i;
                break;
            }
            i += 1;
        }
        out.push_str(&line[..cut]);
        out.push('\n');
    }
    out
}

fn strip_tex_extension(path: &str) -> &str {
    if path.len() >= 4 && path[path.len() - 4..].eq_ignore_ascii_case(".tex") {
        &path[..path.len() - 4]
    } else {
        path
    }
}

fn paths_equal_str(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn is_tex_path(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("tex"))
}

fn read_capped(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_INSPECT_BYTES as u64).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Classify whether `dir` is a shared/system folder that needs explicit user
/// confirmation before Lattice writes `.research/` and `.gitignore` into it.
pub fn classify_shared_folder(dir: &Path, known: &KnownFolders) -> Option<SharedFolderKind> {
    if dir.parent().is_none() {
        return Some(SharedFolderKind::DriveRoot);
    }
    if let Some(ref home) = known.home {
        if same_path(dir, home) {
            return Some(SharedFolderKind::Home);
        }
        if starts_with_path(home, dir) {
            return Some(SharedFolderKind::AboveHome);
        }
    }
    if known.desktop.iter().any(|d| same_path(dir, d)) {
        return Some(SharedFolderKind::Desktop);
    }
    if known.downloads.iter().any(|d| same_path(dir, d)) {
        return Some(SharedFolderKind::Downloads);
    }
    if known.documents.iter().any(|d| same_path(dir, d)) {
        return Some(SharedFolderKind::Documents);
    }
    if known.temp.iter().any(|t| same_path(dir, t) || starts_with_path(dir, t)) {
        return Some(SharedFolderKind::Temp);
    }
    None
}

/// Ancestor search stops before entering any of these folders.
fn is_search_boundary(dir: &Path, known: &KnownFolders) -> bool {
    if dir.parent().is_none() {
        return true;
    }
    if let Some(ref home) = known.home {
        if same_path(dir, home) || starts_with_path(home, dir) {
            return true;
        }
    }
    known.desktop.iter().any(|d| same_path(dir, d))
        || known.downloads.iter().any(|d| same_path(dir, d))
        || known.documents.iter().any(|d| same_path(dir, d))
        || known.temp.iter().any(|t| same_path(dir, t))
}

fn relative_forward_path(file: &Path, root: &Path) -> Option<String> {
    let rel = strip_prefix_path(file, root)?;
    let parts: Vec<String> = rel
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        normalize_cmp_path(a) == normalize_cmp_path(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn starts_with_path(path: &Path, prefix: &Path) -> bool {
    #[cfg(windows)]
    {
        strip_prefix_path(path, prefix).is_some()
    }
    #[cfg(not(windows))]
    {
        path.starts_with(prefix)
    }
}

fn strip_prefix_path(path: &Path, prefix: &Path) -> Option<PathBuf> {
    if let Ok(rel) = path.strip_prefix(prefix) {
        return Some(rel.to_path_buf());
    }
    #[cfg(windows)]
    {
        let mut p_iter = path.components();
        for pre in prefix.components() {
            let cur = p_iter.next()?;
            if !component_eq_ci(cur, pre) {
                return None;
            }
        }
        Some(p_iter.as_path().to_path_buf())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn normalize_cmp_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    trimmed.to_ascii_lowercase()
}

#[cfg(windows)]
fn component_eq_ci(a: Component<'_>, b: Component<'_>) -> bool {
    a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
}

/// Extract the first non-flag path argument from CLI arguments *after* the
/// executable name (`args_os().skip(1)` or `argv[1..]`).
///
/// Decodes `file://` URLs (which some Linux desktop launchers pass even with
/// `%F`) and resolves relative paths against `cwd` when given.
pub fn cli_open_path<I, S>(args_after_exe: I, cwd: Option<&Path>) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut iter = args_after_exe.into_iter();
    let mut after_double_dash = false;
    while let Some(raw) = iter.next() {
        let arg = raw.as_ref();
        if arg.is_empty() {
            continue;
        }
        if !after_double_dash {
            if arg == "--" {
                after_double_dash = true;
                continue;
            }
            if arg == "--browser-public-origin" {
                let _ = iter.next();
                continue;
            }
            if let Some(s) = arg.to_str() {
                if s.starts_with('-') {
                    continue;
                }
            }
        }
        let path = if let Some(s) = arg.to_str() {
            if s.starts_with("file://") {
                url::Url::parse(s).ok().and_then(|url| url.to_file_path().ok())?
            } else {
                PathBuf::from(s)
            }
        } else {
            PathBuf::from(arg)
        };
        if path.is_relative() {
            if let Some(base) = cwd {
                return Some(base.join(path));
            }
        }
        return Some(path);
    }
    None
}

#[cfg(test)]
mod tests;
