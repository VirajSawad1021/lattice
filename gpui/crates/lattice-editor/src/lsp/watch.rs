//! The files a language server asks to hear about.
//!
//! A server such as `ty` registers `workspace/didChangeWatchedFiles` with a
//! `RelativePattern` per folder it cares about (the project root, and an
//! environment's `site-packages`, which may lie outside the project), each
//! paired with `"**"`. The editor tells it only of the buffers it opens, so
//! without this a file changed by an agent or a `uv add` leaves its
//! squiggles and completions stale. This turns the registrations into
//! folders to watch and the events into the notification's changes.

use std::path::{Path, PathBuf};

use globset::{Glob, GlobMatcher};
use lsp::{FileChangeType, FileEvent, FileSystemWatcher, GlobPattern, OneOf, Uri, WatchKind};

/// What was registered: where to look, and which paths count.
#[derive(Default)]
pub struct Plan {
    pub dirs: Vec<PathBuf>,
    matchers: Vec<(GlobMatcher, WatchKind)>,
}

impl Plan {
    /// The plan for `watchers`; a relative glob is read from `root`.
    pub fn new<'a>(watchers: impl IntoIterator<Item = &'a FileSystemWatcher>, root: &Path) -> Self {
        let mut plan = Self::default();
        for watcher in watchers {
            let Some((base, glob)) = parts(&watcher.glob_pattern, root) else {
                continue;
            };
            let Ok(compiled) = Glob::new(&glob) else {
                continue;
            };
            let kind = watcher
                .kind
                .unwrap_or(WatchKind::Create | WatchKind::Change | WatchKind::Delete);
            plan.matchers.push((compiled.compile_matcher(), kind));
            if !plan.dirs.contains(&base) {
                plan.dirs.push(base);
            }
        }
        // A folder inside another watched one is already seen.
        let all = plan.dirs.clone();
        plan.dirs.retain(|dir| {
            !all.iter()
                .any(|other| other != dir && dir.starts_with(other))
        });
        plan
    }

    pub fn is_empty(&self) -> bool {
        self.matchers.is_empty()
    }

    /// The change a server wants to hear for `path` having `change`, if any
    /// registered glob matches it and takes that kind.
    pub fn event(&self, path: &Path, change: FileChangeType) -> Option<FileEvent> {
        let wanted = if change == FileChangeType::CREATED {
            WatchKind::Create
        } else if change == FileChangeType::DELETED {
            WatchKind::Delete
        } else {
            WatchKind::Change
        };
        let wanted_here = self
            .matchers
            .iter()
            .any(|(matcher, kind)| kind.contains(wanted) && matcher.is_match(path));
        if !wanted_here {
            return None;
        }
        Some(FileEvent {
            uri: Uri::from_file_path(path).ok()?,
            typ: change,
        })
    }
}

/// What a file event reports, as the changes a server is told: a rename is
/// the old path deleted and the new one created.
pub fn changes_of(event: &notify::Event) -> Vec<(PathBuf, FileChangeType)> {
    use notify::{
        EventKind,
        event::{ModifyKind, RenameMode},
    };
    let each = |change: FileChangeType| {
        event
            .paths
            .iter()
            .map(|path| (path.clone(), change))
            .collect::<Vec<_>>()
    };
    match event.kind {
        EventKind::Create(_) => each(FileChangeType::CREATED),
        EventKind::Remove(_) => each(FileChangeType::DELETED),
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => each(FileChangeType::DELETED),
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => each(FileChangeType::CREATED),
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            let mut changes = Vec::new();
            if let [from, to] = event.paths.as_slice() {
                changes.push((from.clone(), FileChangeType::DELETED));
                changes.push((to.clone(), FileChangeType::CREATED));
            }
            changes
        }
        // A rename the backend could not say the side of: what is there now.
        EventKind::Modify(ModifyKind::Name(_)) => event
            .paths
            .iter()
            .map(|path| {
                let change = if path.exists() {
                    FileChangeType::CREATED
                } else {
                    FileChangeType::DELETED
                };
                (path.clone(), change)
            })
            .collect(),
        EventKind::Modify(_) => each(FileChangeType::CHANGED),
        _ => Vec::new(),
    }
}

/// The folder to watch for a glob, and the glob as one absolute pattern: the
/// literal folder a server names (the project root, or a relative pattern's
/// base) is escaped before it joins the pattern, so a folder such as
/// `Paper [ICML]` is matched by its own name rather than read as a class.
fn parts(pattern: &GlobPattern, root: &Path) -> Option<(PathBuf, String)> {
    let (base, glob) = match pattern {
        GlobPattern::String(glob) => {
            if Path::new(glob).is_absolute() {
                (literal_prefix(glob), glob.clone())
            } else {
                let full = format!("{}/{glob}", globset::escape(&root.to_string_lossy()));
                (root.to_path_buf(), full)
            }
        }
        GlobPattern::Relative(relative) => {
            let base = match &relative.base_uri {
                OneOf::Left(folder) => folder.uri.to_file_path().ok()?,
                OneOf::Right(uri) => uri.to_file_path().ok()?,
            };
            let full = format!(
                "{}/{}",
                globset::escape(&base.to_string_lossy()),
                relative.pattern
            );
            (base, full)
        }
    };
    // A glob reaching a filesystem root would watch the whole disk. A root is
    // the folder with no parent: `/`, and on Windows a drive (`C:\`, which is
    // two components, a prefix and its root) or a share.
    base.parent().is_some().then_some((base, glob))
}

/// The folders of `glob` before its first wildcard.
fn literal_prefix(glob: &str) -> PathBuf {
    let end = glob.find(['*', '?', '[', '{']).unwrap_or(glob.len());
    let literal = &glob[..end];
    match literal.rfind('/') {
        Some(at) if end < glob.len() => PathBuf::from(&literal[..at.max(1)]),
        _ => PathBuf::from(literal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user's home folder as the platform the tests run on writes an
    /// absolute path. A Windows path needs its drive: without one
    /// `Uri::from_file_path` refuses it and a glob starting there is read as
    /// relative to the project.
    const HOME: &str = if cfg!(windows) {
        r"C:\Users\w"
    } else {
        "/Users/w"
    };

    /// `tail`, written with `/`, under `base`, joined with the platform's
    /// own separator as a file watcher reports a path.
    fn at(base: impl AsRef<Path>, tail: &str) -> PathBuf {
        tail.split('/')
            .fold(base.as_ref().to_path_buf(), |path, part| path.join(part))
    }

    fn project() -> PathBuf {
        at(HOME, "paper")
    }

    /// An environment's packages, outside the project: a Windows venv keeps
    /// them in `Lib\site-packages`.
    fn packages() -> PathBuf {
        at(
            HOME,
            if cfg!(windows) {
                ".venvs/paper/Lib/site-packages"
            } else {
                ".venvs/paper/lib/python3.12/site-packages"
            },
        )
    }

    /// `path` as a glob names it: the protocol separates a glob's segments
    /// with `/` on every platform.
    fn glob_of(path: &Path) -> String {
        let path = path.to_string_lossy();
        if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.into_owned()
        }
    }

    fn string(glob: &str) -> FileSystemWatcher {
        FileSystemWatcher {
            glob_pattern: GlobPattern::String(glob.into()),
            kind: None,
        }
    }

    /// A watcher with a `RelativePattern`, as ty 1.4 actually registers it
    /// once Lattice advertises `relative_pattern_support`: a base folder
    /// plus `pattern`, never the plain `String` globs `string()` builds.
    fn relative(base: &Path, pattern: &str) -> FileSystemWatcher {
        FileSystemWatcher {
            glob_pattern: GlobPattern::Relative(lsp::RelativePattern {
                base_uri: OneOf::Right(Uri::from_file_path(base).unwrap()),
                pattern: pattern.into(),
            }),
            kind: None,
        }
    }

    /// `String` globs of the shape a server could in principle send,
    /// covering the project's sources and settings plus the interpreter's
    /// packages outside it.
    fn registrations() -> Vec<FileSystemWatcher> {
        vec![
            string("**/*.py"),
            string("**/pyproject.toml"),
            string(&format!("{}/**", glob_of(&packages()))),
        ]
    }

    #[test]
    fn a_relative_glob_is_watched_from_the_project_and_an_absolute_one_from_its_folder() {
        let plan = Plan::new(&registrations(), &project());
        assert_eq!(plan.dirs, [project(), packages()]);
    }

    #[test]
    fn a_change_is_told_for_the_paths_the_globs_match_and_no_others() {
        let plan = Plan::new(&registrations(), &project());
        let told = |path: PathBuf, change| plan.event(&path, change).map(|e| e.typ);
        assert_eq!(
            told(at(project(), "src/util.py"), FileChangeType::CHANGED),
            Some(FileChangeType::CHANGED)
        );
        assert_eq!(
            told(at(packages(), "numpy/__init__.py"), FileChangeType::CREATED),
            Some(FileChangeType::CREATED)
        );
        assert_eq!(
            told(at(project(), "main.tex"), FileChangeType::CHANGED),
            None
        );
        assert_eq!(told(at(HOME, "other/a.py"), FileChangeType::CHANGED), None);
    }

    #[test]
    fn a_watcher_hears_only_the_kinds_it_asked_for() {
        let deletes = FileSystemWatcher {
            kind: Some(WatchKind::Delete),
            ..string("**/*.py")
        };
        let plan = Plan::new([&deletes], &project());
        let path = at(project(), "a.py");
        assert!(plan.event(&path, FileChangeType::CHANGED).is_none());
        assert!(plan.event(&path, FileChangeType::DELETED).is_some());
    }

    #[test]
    fn a_rename_is_the_old_path_deleted_and_the_new_one_created() {
        let event = notify::Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Name(
            notify::event::RenameMode::Both,
        )))
        .add_path("/Users/w/paper/old.py".into())
        .add_path("/Users/w/paper/new.py".into());
        assert_eq!(
            changes_of(&event),
            [
                (
                    PathBuf::from("/Users/w/paper/old.py"),
                    FileChangeType::DELETED
                ),
                (
                    PathBuf::from("/Users/w/paper/new.py"),
                    FileChangeType::CREATED
                ),
            ]
        );
    }

    #[test]
    fn a_glob_reaching_the_filesystem_root_watches_nothing() {
        let root = Path::new(if cfg!(windows) { r"C:\" } else { "/" });
        // A glob a server writes from the root, and ty's own form, a pattern
        // based there.
        let from_root = string(&format!("{}**/*.py", glob_of(root)));
        let based_at_root = relative(root, "**");
        for watcher in [&from_root, &based_at_root] {
            assert!(Plan::new([watcher], &project()).is_empty());
        }
    }

    #[test]
    fn a_relative_pattern_as_ty_sends_it_is_watched_from_its_own_base() {
        let watchers = [relative(&project(), "**"), relative(&packages(), "**")];
        let plan = Plan::new(&watchers, &project());
        assert_eq!(plan.dirs, [project(), packages()]);
        assert_eq!(
            plan.event(&at(project(), "src/util.py"), FileChangeType::CHANGED)
                .map(|e| e.typ),
            Some(FileChangeType::CHANGED)
        );
        assert_eq!(
            plan.event(&at(HOME, "other/a.py"), FileChangeType::CHANGED),
            None
        );
    }

    #[test]
    fn a_folder_named_with_glob_characters_is_matched_by_its_own_name() {
        let folder = at(HOME, "Paper [ICML]");
        let watchers = [relative(&folder, "**/*.py")];
        let plan = Plan::new(&watchers, &folder);
        assert_eq!(
            plan.event(&at(&folder, "main.py"), FileChangeType::CHANGED)
                .map(|e| e.typ),
            Some(FileChangeType::CHANGED)
        );
        // A sibling folder whose name happens to satisfy the character class
        // `[ICML]` is not swept in by it.
        assert_eq!(
            plan.event(&at(HOME, "Paper I/main.py"), FileChangeType::CHANGED),
            None
        );

        let project = string("**/*.py");
        let plan = Plan::new([&project], &folder);
        assert_eq!(
            plan.event(&at(&folder, "main.py"), FileChangeType::CHANGED)
                .map(|e| e.typ),
            Some(FileChangeType::CHANGED)
        );
    }
}
