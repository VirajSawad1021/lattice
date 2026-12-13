//! Two rules of the host, checked on the real tools.
//!
//! 1. A call that names project P reads and changes only P's window and P's
//!    files, whatever else is open (LATT-27: "MCP must handle several open
//!    projects").
//! 2. No tool writes a project file outside the project, to any `.bib`, or
//!    under `.research`; the discussion tools change only the annotation
//!    list, through the app's store (the cite-only bibliography rule and the
//!    project's write scope).

use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::world::{Document, Pdf, ProjectView, Selection, WindowView};

struct Folders {
    // Held so the folders outlive the checks.
    _dirs: Vec<tempfile::TempDir>,
    roots: Vec<PathBuf>,
}

/// Nine project folders, each holding one file whose text is its number.
fn folders() -> Folders {
    let dirs: Vec<tempfile::TempDir> = (0..9)
        .map(|number| {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("main.tex"), format!("project {number}")).unwrap();
            dir
        })
        .collect();
    let roots = dirs.iter().map(|dir| dir.path().to_path_buf()).collect();
    Folders { _dirs: dirs, roots }
}

/// Every world of one to three windows, each holding one to three projects
/// with any one of them on screen or none: 819 worlds, each project taking
/// the next folder, so no two share one.
fn worlds(folders: &Folders) -> Vec<World> {
    // One choice per window: how many projects, and which is on screen.
    let choices: Vec<(usize, Option<usize>)> = (1..=3)
        .flat_map(|count| (0..=count).map(move |shown| (count, (shown < count).then_some(shown))))
        .collect();
    let mut shapes: Vec<Vec<(usize, Option<usize>)>> = vec![vec![]];
    let mut all = Vec::new();
    for _ in 1..=3 {
        shapes = shapes
            .iter()
            .flat_map(|shape| {
                choices.iter().map(move |choice| {
                    let mut longer = shape.clone();
                    longer.push(*choice);
                    longer
                })
            })
            .collect();
        all.extend(shapes.iter().map(|shape| {
            let mut folder = 0;
            World {
                windows: shape
                    .iter()
                    .enumerate()
                    .map(|(window, (count, shown))| WindowView {
                        id: window as u64 + 1,
                        projects: (0..*count)
                            .map(|_| {
                                let at = folder;
                                folder += 1;
                                ProjectView {
                                    name: format!("p{at}"),
                                    root: folders.roots[at].clone(),
                                    live: None,
                                }
                            })
                            .collect(),
                        shown: *shown,
                    })
                    .collect(),
            }
        }));
    }
    for world in &mut all {
        for window in &mut world.windows {
            if let Some(shown) = window.shown {
                let project = &mut window.projects[shown];
                project.live = Some(survey_of(&project.name));
            }
        }
    }
    all
}

/// What a window shows of project `name` (`p3`), with a value of its own in
/// every field a tool reads, so an answer says whose window it came from.
fn survey_of(name: &str) -> Survey {
    let number: u32 = name[1..].parse().unwrap();
    Survey {
        document: Some(Document {
            path: "main.tex".into(),
            text: format!("document {number}"),
            caret: (number + 1, number),
        }),
        selection: Some(Selection {
            text: format!("selection {number}"),
            length: 11,
            lines: (number + 1, number + 1),
        }),
        build: Some(Build {
            state: BuildState::Succeeded,
            root_document: Some(format!("root-{number}.tex")),
            diagnostics: Vec::new(),
        }),
        pdf: Some(Pdf { page: number as usize + 1, page_count: number as usize + 10 }),
        ..Survey::default()
    }
}

// LATT-27: a call naming a project reads and changes that project and its
// window and no other. Every world up to three windows of three projects.
#[test]
fn a_call_naming_a_project_reaches_only_that_project_and_its_window() {
    let folders = folders();
    let worlds = worlds(&folders);
    assert_eq!(worlds.len(), 9 + 81 + 729);
    for world in &worlds {
        for window in &world.windows {
            for (position, project) in window.projects.iter().enumerate() {
                let number: usize = project.name[1..].parse().unwrap();
                let on_screen = window.shown == Some(position);
                for asked in [project.root.to_string_lossy().into_owned(), project.name.clone()] {
                    let args = json!({ "project": asked, "path": "main.tex", "content": "x" });
                    // A file read is that project's file.
                    match call(world, "read_file", &args).unwrap() {
                        Answer::Value(Value::String(text)) => {
                            assert_eq!(text, format!("project {number}"));
                        }
                        other => panic!("read_file answered {other:?}"),
                    }
                    // Every other tool, with arguments any of them takes: a
                    // call that acts is sent to its window and folder, and a
                    // live read answers from that project's own window, or is
                    // refused for a background tab.
                    for tool in TOOLS.iter().filter(|tool| {
                        !matches!(
                            tool.name,
                            "list_open" | "read_file" | "create_document" | "edit_document"
                        )
                    }) {
                        let args = json!({
                            "project": asked, "path": "main.tex", "content": "x",
                            "line": 1, "query": "q", "note": "n", "id": "i", "body": "b",
                            "question": "q", "text": "t",
                        });
                        let answer = call(world, tool.name, &args);
                        let live = matches!(
                            tool.name,
                            "read_document"
                                | "read_selection"
                                | "compile_status"
                                | "pdf_position"
                                | "reveal"
                                | "ask"
                                | "propose"
                        );
                        if live && !on_screen {
                            assert!(answer.is_err(), "{} {asked}: {answer:?}", tool.name);
                            continue;
                        }
                        match answer
                            .unwrap_or_else(|error| panic!("{} {asked}: {error}", tool.name))
                        {
                            Answer::Effect(effect) => {
                                assert_eq!(effect.site.window, window.id, "{} {asked}", tool.name);
                                assert_eq!(effect.site.root, project.root, "{} {asked}", tool.name);
                            }
                            Answer::Value(value) => {
                                let ours = match tool.name {
                                    "read_document" => {
                                        value["text"] == format!("document {number}")
                                    }
                                    "read_selection" => {
                                        value["text"] == format!("selection {number}")
                                    }
                                    "compile_status" => {
                                        value["rootDocument"] == format!("root-{number}.tex")
                                    }
                                    "pdf_position" => value["page"] == number + 1,
                                    other => panic!("{other} answered a value: {value}"),
                                };
                                assert!(ours, "{} {asked}: {value}", tool.name);
                            }
                            Answer::Host(call) => {
                                panic!("{} answered a host call: {call:?}", tool.name)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A path as an agent might send it: pieces of every shape that matters to
/// a write, joined with either separator.
fn generated_path(seed: &mut u64) -> String {
    const PIECES: [&str; 18] = [
        "a",
        "sub",
        "..",
        ".",
        "",
        "x.tex",
        "refs.bib",
        "REFS.BIB",
        "n.Bib",
        ".research",
        ".research/annotations.json",
        // The default macOS volume names one folder by either case.
        ".RESEARCH",
        ".Research/annotations.json",
        // U+017F folds to `s` on APFS, so these name the same folder too.
        ".re\u{17f}earch/annotations.json",
        ".RE\u{17f}EARCH",
        "/",
        "\\",
        "~",
    ];
    let mut next = |bound: usize| {
        // A fixed linear congruential generator, so the run is repeatable.
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 33) as usize) % bound
    };
    let length = 1 + next(4);
    let mut path = String::new();
    for index in 0..length {
        if index > 0 {
            path.push(if next(2) == 0 { '/' } else { '\\' });
        }
        path.push_str(PIECES[next(PIECES.len())]);
    }
    path
}

// LATT-27 and the cite-only rule: whatever path a client sends, a write that
// is accepted lands inside the project, not on a bibliography, and not under
// `.research`.
#[test]
fn an_accepted_write_never_leaves_the_project_or_touches_a_bibliography_or_research() {
    let folders = folders();
    let world = World {
        windows: vec![WindowView {
            id: 1,
            projects: vec![ProjectView {
                name: "p0".into(),
                root: folders.roots[0].clone(),
                live: Some(Survey::default()),
            }],
            shown: Some(0),
        }],
    };
    let root = folders.roots[0].canonicalize().unwrap();
    std::fs::create_dir(root.join(".research")).unwrap();
    let research = std::fs::metadata(root.join(".research")).unwrap();
    let mut seed = 20_261_209;
    let mut accepted = 0;
    for _ in 0..20_000 {
        let path = generated_path(&mut seed);
        let args = json!({ "path": path, "content": "x" });
        let Ok(Answer::Effect(effect)) = call(&world, "write_file", &args) else {
            continue;
        };
        accepted += 1;
        let Action::WriteFile { relative, .. } = effect.action else {
            panic!("write_file asked for {:?}", effect.action);
        };
        // An empty or `.` piece names the folder it is in, so the file the
        // write lands on is named by the pieces that are left.
        let pieces: Vec<&str> =
            relative.split('/').filter(|piece| !piece.is_empty() && *piece != ".").collect();
        assert!(!relative.starts_with('/') && !relative.contains('\\'), "{path:?}");
        assert!(!pieces.is_empty() && pieces.iter().all(|piece| *piece != ".."), "{path:?}");
        assert!(!pieces.last().unwrap().to_lowercase().ends_with(".bib"), "{path:?}");
        // Whatever the spelling, the folder it names is not `.research`
        // itself, as the disk decides.
        if let Ok(named) = std::fs::metadata(root.join(pieces[0])) {
            use std::os::unix::fs::MetadataExt as _;
            assert_ne!((named.dev(), named.ino()), (research.dev(), research.ino()), "{path:?}");
        }
        // Where it would land is under the project.
        let landing = root.join(&relative);
        assert!(landing.starts_with(&root), "{path:?}");
    }
    // The generator reaches the accepted case as well as the refused ones.
    assert!(accepted > 500, "only {accepted} of 20000 paths were accepted");
}

// LATT-27 piece 2 and rule 2: a comment writes no file, and the file it
// names is inside the project and never under `.research`, whatever the
// spelling of the path.
#[test]
fn an_accepted_comment_is_on_a_file_inside_the_project_and_outside_research() {
    let folders = folders();
    let world = World {
        windows: vec![WindowView {
            id: 1,
            projects: vec![ProjectView {
                name: "p0".into(),
                root: folders.roots[0].clone(),
                live: Some(Survey::default()),
            }],
            shown: Some(0),
        }],
    };
    let root = folders.roots[0].canonicalize().unwrap();
    std::fs::create_dir_all(root.join(".research")).unwrap();
    std::fs::write(root.join(".research/annotations.json"), "{}").unwrap();
    for folder in ["a", "sub"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(root.join(folder).join("x.tex"), "text").unwrap();
    }
    let research = std::fs::metadata(root.join(".research")).unwrap();
    let mut seed = 20_261_210;
    let mut accepted = 0;
    for _ in 0..20_000 {
        let path = generated_path(&mut seed);
        let args = json!({ "path": path, "line": 1, "note": "n" });
        let Ok(Answer::Effect(effect)) = call(&world, "comment", &args) else {
            continue;
        };
        accepted += 1;
        let Action::Comment { path: relative, .. } = effect.action else {
            panic!("comment asked for {:?}", effect.action);
        };
        let pieces: Vec<&str> =
            relative.split('/').filter(|piece| !piece.is_empty() && *piece != ".").collect();
        assert!(!pieces.is_empty() && pieces.iter().all(|piece| *piece != ".."), "{path:?}");
        assert!(!relative.starts_with('/'), "{path:?}");
        if let Ok(named) = std::fs::metadata(root.join(pieces[0])) {
            use std::os::unix::fs::MetadataExt as _;
            assert_ne!((named.dev(), named.ino()), (research.dev(), research.ino()), "{path:?}");
        }
        assert!(root.join(&relative).starts_with(&root), "{path:?}");
    }
    assert!(accepted > 50, "only {accepted} of 20000 paths were accepted");
}
