//! What Lattice showed when a call arrived: every window, the projects in
//! each, and — for the project on screen in a window — its document, caret,
//! selection, build and PDF.
//!
//! Nothing here touches a window; the app gathers a [`World`] on the main
//! thread and a call is answered from it, so the routing rules are testable
//! without one:
//!
//! - a call that names a project reads and changes that project's window and
//!   files and no other ([`World::resolve`]);
//! - a call that names none goes to the window used last and the project in
//!   front there;
//! - a project in a background tab is only its name and folder: the window
//!   keeps one live project, so its document, caret, selection and build do
//!   not exist ([`World::live`]).

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Every window of the app, the one used last at the end.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub windows: Vec<WindowView>,
}

/// One window: its project tabs, and which one is on screen.
#[derive(Clone, Debug, Default)]
pub struct WindowView {
    /// The window's own id, which an effect is sent back to.
    pub id: u64,
    pub projects: Vec<ProjectView>,
    /// The tab on screen, an index into `projects`.
    pub shown: Option<usize>,
}

/// A project open in a window.
#[derive(Clone, Debug)]
pub struct ProjectView {
    /// The name its tab shows.
    pub name: String,
    pub root: PathBuf,
    /// What the window shows of it; only the project on screen has any.
    pub live: Option<Survey>,
}

/// What the window showed of its project on screen.
#[derive(Clone, Debug, Default)]
pub struct Survey {
    /// The source editor in front, with its buffer and caret.
    pub document: Option<Document>,
    /// The selection the Agent's panel would see (`agent::workspace`).
    pub selection: Option<Selection>,
    /// The last build, or the one running.
    pub build: Option<Build>,
    /// The compiled PDF's page, when a build has one.
    pub pdf: Option<Pdf>,
    /// The Agent's host context: the surface in front, the file, the shared
    /// selection and its source, the deck's slide, the PDF's page
    /// (`agent::host_context::workspace`). `Null` before the window has
    /// reported one.
    pub context: Value,
    /// The selected cells of a sheet in front, with their values.
    pub sheet: Option<Value>,
    /// The key of the entry selected in the `.bib` form in front.
    pub bib_entry: Option<String>,
    /// Every document open in the window.
    pub documents: Vec<OpenDocument>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    /// Project-relative, forward slashes.
    pub path: String,
    pub text: String,
    /// 1-based line, 0-based column from the line's start.
    pub caret: (u32, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub text: String,
    /// The whole selection's length in characters, when `text` was cut.
    pub length: usize,
    /// 1-based, inclusive.
    pub lines: (u32, u32),
}

/// A document open in a window, whatever its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDocument {
    /// Project-relative, or a paper's reading file.
    pub path: String,
    pub kind: &'static str,
    /// In front in its panel.
    pub front: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildState {
    /// No build since the project opened.
    Idle,
    Running,
    Succeeded,
    Failed,
}

impl BuildState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    pub state: BuildState,
    /// The root document the build compiled, project-relative.
    pub root_document: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub file: Option<String>,
    pub line: Option<u32>,
    /// `error`, `warning` or `info`.
    pub severity: &'static str,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pdf {
    /// 1-based.
    pub page: usize,
    pub page_count: usize,
}

/// The project a call is for, and the window it is open in.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    pub window: &'a WindowView,
    pub project: &'a ProjectView,
}

impl Target<'_> {
    /// Who the call is for, as an effect carries it.
    pub fn site(&self) -> Site {
        Site { window: self.window.id, root: self.project.root.clone() }
    }
}

/// Where an effect runs: the project's folder and the window holding it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub window: u64,
    pub root: PathBuf,
}

impl World {
    /// The project a call is for. `asked` is the call's `project` argument: a
    /// project's folder, or its name when that is unambiguous. Without one,
    /// the project in front in the window used last.
    pub fn resolve(&self, asked: Option<&str>) -> Result<Target<'_>, String> {
        let asked = asked.map(str::trim).filter(|asked| !asked.is_empty());
        let Some(asked) = asked else {
            return self.in_front();
        };
        let projects = || {
            self.windows.iter().rev().flat_map(|window| {
                window.projects.iter().map(move |project| Target { window, project })
            })
        };
        if let Some(target) = projects().find(|target| same_folder(&target.project.root, asked)) {
            return Ok(target);
        }
        let named: Vec<Target<'_>> =
            projects().filter(|target| target.project.name == asked).collect();
        match named.as_slice() {
            [only] => Ok(*only),
            [] => Err(format!("Lattice has no open project {asked}. {}", self.open_projects())),
            _ => Err(format!(
                "More than one open project is named {asked}; name its folder instead. {}",
                self.open_projects()
            )),
        }
    }

    /// The project on screen in the window used last that has one.
    fn in_front(&self) -> Result<Target<'_>, String> {
        self.windows
            .iter()
            .rev()
            .find_map(|window| {
                let project = window.projects.get(window.shown?)?;
                Some(Target { window, project })
            })
            .ok_or_else(|| "No project is open in Lattice.".to_string())
    }

    /// What the project in `target` shows of itself: its window's survey,
    /// which only the project on screen has.
    pub fn live<'a>(&self, target: Target<'a>) -> Result<&'a Survey, String> {
        target.project.live.as_ref().ok_or_else(|| {
            format!(
                "{} is open in a background tab, so Lattice shows nothing of its document, \
                 caret, selection or build. Its files, annotations and citations are \
                 available; switch to it in Lattice for the rest.",
                target.project.name
            )
        })
    }

    /// A sentence naming the open projects, for a refusal.
    fn open_projects(&self) -> String {
        let all: Vec<String> = self
            .windows
            .iter()
            .flat_map(|window| &window.projects)
            .map(|project| format!("{} ({})", project.name, project.root.display()))
            .collect();
        if all.is_empty() {
            "No project is open.".to_string()
        } else {
            format!("Open projects: {}.", all.join(", "))
        }
    }
}

/// Whether `asked` names the folder `root`, as written or once resolved: a
/// symbolic link or a trailing slash is still the same project.
fn same_folder(root: &Path, asked: &str) -> bool {
    let asked = Path::new(asked);
    if !asked.is_absolute() {
        return false;
    }
    if root == asked {
        return true;
    }
    match (root.canonicalize(), asked.canonicalize()) {
        (Ok(root), Ok(asked)) => root == asked,
        _ => false,
    }
}

// Unix-only like the registry's tests (`tools.rs`): the windows here hold
// Unix paths, and only the Unix host builds a world with windows.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    pub(crate) fn project(name: &str, root: &str, live: bool) -> ProjectView {
        ProjectView {
            name: name.into(),
            root: PathBuf::from(root),
            live: live.then(Survey::default),
        }
    }

    /// Two windows: the older one holds two project tabs (the second is the
    /// one on screen), the newer one holds one.
    pub(crate) fn world() -> World {
        World {
            windows: vec![
                WindowView {
                    id: 10,
                    projects: vec![
                        project("thesis", "/work/thesis", false),
                        project("paper", "/work/paper", true),
                    ],
                    shown: Some(1),
                },
                WindowView {
                    id: 20,
                    projects: vec![project("notes", "/work/notes", true)],
                    shown: Some(0),
                },
            ],
        }
    }

    #[test]
    fn a_call_without_a_project_goes_to_the_window_used_last() {
        let world = world();
        let target = world.resolve(None).unwrap();
        assert_eq!((target.window.id, target.project.name.as_str()), (20, "notes"));
        // The window used last has no project: the next one's front tab.
        let mut empty = world.clone();
        empty.windows[1].projects.clear();
        empty.windows[1].shown = None;
        let target = empty.resolve(Some("  ")).unwrap();
        assert_eq!((target.window.id, target.project.name.as_str()), (10, "paper"));
        assert!(World::default().resolve(None).is_err());
    }

    #[test]
    fn a_named_project_is_found_by_folder_or_by_name_in_its_own_window() {
        let world = world();
        for asked in ["/work/thesis", "thesis"] {
            let target = world.resolve(Some(asked)).unwrap();
            assert_eq!((target.window.id, target.project.name.as_str()), (10, "thesis"));
            assert!(target.project.live.is_none(), "{asked} is a background tab");
        }
        let target = world.resolve(Some("/work/paper")).unwrap();
        assert!(target.project.live.is_some());
        assert_eq!(target.site(), Site { window: 10, root: "/work/paper".into() });
    }

    #[test]
    fn a_project_that_is_not_open_is_refused_and_the_open_ones_are_named() {
        let error = world().resolve(Some("/work/other")).unwrap_err();
        assert!(error.contains("no open project /work/other"), "{error}");
        assert!(error.contains("thesis (/work/thesis)"), "{error}");
        // A relative path is no project's folder.
        assert!(world().resolve(Some("work/thesis")).is_err());
    }

    #[test]
    fn two_projects_with_one_name_are_asked_for_by_folder() {
        let mut world = world();
        world.windows[1].projects[0].name = "thesis".into();
        let error = world.resolve(Some("thesis")).unwrap_err();
        assert!(error.contains("More than one"), "{error}");
        assert_eq!(world.resolve(Some("/work/notes")).unwrap().window.id, 20);
    }

    #[test]
    fn a_background_tab_has_no_live_view() {
        let world = world();
        let background = world.resolve(Some("thesis")).unwrap();
        let error = world.live(background).unwrap_err();
        assert!(error.contains("background tab"), "{error}");
        assert!(world.live(world.resolve(Some("paper")).unwrap()).is_ok());
    }

    #[test]
    fn a_folder_is_the_same_through_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let world = World {
            windows: vec![WindowView {
                id: 1,
                projects: vec![project("p", real.to_str().unwrap(), true)],
                shown: Some(0),
            }],
        };
        assert!(world.resolve(Some(link.to_str().unwrap())).is_ok());
    }
}
