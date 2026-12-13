use super::*;
use crate::world::{Diagnostic, Document, OpenDocument, Pdf, ProjectView, Selection, WindowView};

pub(crate) fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
    std::fs::create_dir_all(dir.path().join(".research")).unwrap();
    std::fs::write(dir.path().join("main.tex"), "\\documentclass{article}\n").unwrap();
    std::fs::write(dir.path().join("chapters/intro.tex"), "Hello\n").unwrap();
    std::fs::write(dir.path().join("references.bib"), "@article{a}\n").unwrap();
    dir
}

/// The context the Agent's host builds for an editor in front
/// (`host_context::workspace`).
fn editor_context() -> Value {
    json!({
        "activeFile": "chapters/intro.tex",
        "editorPosition": { "line": 1, "column": 2 },
        "activeSurface": "editor",
        "canvasMode": "split",
        "pdfPage": 2,
        "pdfPageCount": 7,
        "presentation": null,
        "activePaper": null,
        "paperView": "blog",
        "selection": "Hell",
        "selectionLength": 4,
        "selectionSource": "editor",
        "selectionLines": { "start": 1, "end": 1 },
        "selectionPdfDocument": null,
    })
}

fn survey() -> Survey {
    Survey {
        document: Some(Document {
            path: "chapters/intro.tex".into(),
            text: "Hello\n".into(),
            caret: (1, 2),
        }),
        selection: Some(Selection { text: "Hell".into(), length: 4, lines: (1, 1) }),
        build: Some(Build {
            state: BuildState::Failed,
            root_document: Some("main.tex".into()),
            diagnostics: vec![Diagnostic {
                file: Some("main.tex".into()),
                line: Some(3),
                severity: "error",
                message: "Undefined control sequence.".into(),
            }],
        }),
        pdf: Some(Pdf { page: 2, page_count: 7 }),
        context: editor_context(),
        documents: vec![
            OpenDocument { path: "chapters/intro.tex".into(), kind: "latex", front: true },
            OpenDocument { path: "budget.lattice-sheet".into(), kind: "sheet", front: false },
        ],
        ..Survey::default()
    }
}

fn view(name: &str, root: &Path, live: Option<Survey>) -> ProjectView {
    ProjectView { name: name.into(), root: root.to_path_buf(), live }
}

/// One window on `dir`'s project, on screen.
pub(crate) fn world(dir: &tempfile::TempDir) -> World {
    World {
        windows: vec![WindowView {
            id: 1,
            projects: vec![view("thesis", dir.path(), Some(survey()))],
            shown: Some(0),
        }],
    }
}

/// Two windows: the first holds `a` on screen and `b` in a background tab,
/// the second, used last, holds `c`.
fn two_windows(a: &tempfile::TempDir, b: &tempfile::TempDir, c: &tempfile::TempDir) -> World {
    World {
        windows: vec![
            WindowView {
                id: 1,
                projects: vec![view("a", a.path(), Some(survey())), view("b", b.path(), None)],
                shown: Some(0),
            },
            WindowView {
                id: 2,
                projects: vec![view("c", c.path(), Some(survey()))],
                shown: Some(0),
            },
        ],
    }
}

fn value(answer: Answer) -> Value {
    match answer {
        Answer::Value(value) => value,
        other => panic!("expected a value, got {other:?}"),
    }
}

fn effect(answer: Answer) -> Effect {
    match answer {
        Answer::Effect(effect) => effect,
        other => panic!("expected an effect, got {other:?}"),
    }
}

fn text(answer: Answer) -> String {
    match answer {
        Answer::Value(Value::String(text)) => text,
        other => panic!("expected a text answer, got {other:?}"),
    }
}

#[test]
fn every_tool_is_described_with_a_valid_schema() {
    let mut names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count, "two tools share a name");
    for tool in TOOLS {
        let schema = tool.input_schema();
        assert_eq!(schema["type"], "object", "{}", tool.name);
        assert!(schema["properties"].is_object(), "{}", tool.name);
        assert!(!tool.description.trim().is_empty(), "{}", tool.name);
        // Every tool but the listing says which project it is for.
        assert_eq!(
            schema["properties"].get("project").is_some(),
            tool.name != "list_open",
            "{}",
            tool.name
        );
        // A schema that requires nothing must accept `{}`; a tool that
        // needs an argument names it, and the handler refuses without it.
        let required: Vec<&str> = schema["required"]
            .as_array()
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let handler = tool.call(&World::default(), &json!({}));
        match required.first() {
            Some(first) => {
                let error = handler.expect_err(tool.name);
                assert!(
                    error.contains(first),
                    "{} names `{first}` in its schema but its handler says {error}",
                    tool.name
                );
            }
            None => {
                if let Err(error) = &handler {
                    assert!(
                        !error.contains("needs a"),
                        "{} needs an argument its schema does not require: {error}",
                        tool.name
                    );
                }
            }
        }
    }
    let listed = Catalog::shared().listed();
    assert_eq!(listed.len(), TOOLS.len());
    assert_eq!(listed[0]["inputSchema"]["type"], "object");
}

#[test]
fn a_file_reads_and_a_path_outside_the_project_does_not() {
    let dir = project();
    let world = world(&dir);
    let read = |path: &str| call(&world, "read_file", &json!({ "path": path }));
    assert_eq!(text(read("chapters/intro.tex").unwrap()), "Hello\n");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.tex"), "no").unwrap();
    for refused in [
        "../secret.tex",
        "chapters/../../secret.tex",
        outside.path().to_str().unwrap(),
        "/etc/hosts",
        "",
    ] {
        assert!(read(refused).is_err(), "{refused} was read from outside the project");
    }
    // A file that is not there says so rather than pretending.
    assert!(read("chapters/missing.tex").is_err());
    // No project open, nothing to read from.
    assert!(call(&World::default(), "read_file", &json!({ "path": "main.tex" })).is_err());
}

#[test]
fn a_read_refuses_a_traversal_the_platform_would_resolve() {
    let dir = project();
    let world = world(&dir);
    let error = call(&world, "read_file", &json!({ "path": "chapters/../main.tex" }))
        .expect_err("a path with `..` is refused");
    assert!(error.contains("outside the project") || error.contains("no longer exists"), "{error}");
}

#[test]
fn the_window_is_reported_as_the_writer_sees_it() {
    let dir = project();
    let world = world(&dir);
    let document = value(call(&world, "read_document", &json!({})).unwrap());
    assert_eq!(document["path"], "chapters/intro.tex");
    assert_eq!(document["kind"], "latex");
    assert_eq!(document["surface"], "editor");
    assert_eq!(document["text"], "Hello\n");
    assert_eq!(document["caret"]["line"], 1);
    assert_eq!(document["caret"]["column"], 2);
    assert_eq!(document["pdf"]["page"], 2);
    assert_eq!(document["pdf"]["pageCount"], 7);
    let selection = value(call(&world, "read_selection", &json!({})).unwrap());
    assert_eq!(selection["text"], "Hell");
    assert_eq!(selection["source"], "editor");
    assert_eq!(selection["length"], 4);
    assert_eq!(selection["lines"]["end"], 1);
    let build = value(call(&world, "compile_status", &json!({})).unwrap());
    assert_eq!(build["state"], "failed");
    assert_eq!(build["rootDocument"], "main.tex");
    assert_eq!(build["diagnostics"][0]["file"], "main.tex");
    assert_eq!(build["diagnostics"][0]["line"], 3);
    assert_eq!(build["diagnostics"][0]["severity"], "error");
    let pdf = value(call(&world, "pdf_position", &json!({})).unwrap());
    assert_eq!(pdf["page"], 2);
    assert_eq!(pdf["pageCount"], 7);
    // A window with nothing open says so instead of inventing a state.
    let empty = World {
        windows: vec![WindowView {
            id: 1,
            projects: vec![view("thesis", dir.path(), Some(Survey::default()))],
            shown: Some(0),
        }],
    };
    assert!(call(&empty, "read_document", &json!({})).is_err());
    assert!(call(&empty, "read_selection", &json!({})).is_err());
    let idle = value(call(&empty, "compile_status", &json!({})).unwrap());
    assert_eq!(idle["state"], "idle");
    assert_eq!(idle["diagnostics"].as_array().unwrap().len(), 0);
    assert_eq!(value(call(&empty, "pdf_position", &json!({})).unwrap()), json!({ "open": false }));
}

// What the Agent is told of the window, the PDF's selection with its page
// included, is what an outside agent is told.
#[test]
fn a_selection_made_in_a_pdf_names_its_surface_and_page() {
    let dir = project();
    let mut survey = survey();
    survey.context = json!({
        "activeFile": "main.tex",
        "activeSurface": "pdf",
        "pdfPage": 3,
        "pdfPageCount": 7,
        "selection": "Attention is all you need",
        "selectionSource": "pdf",
        "selectionLines": null,
        "selectionPdfDocument": null,
    });
    survey.document = Some(Document { path: "main.tex".into(), text: "x".into(), caret: (1, 0) });
    survey.selection = None;
    let world = World {
        windows: vec![WindowView {
            id: 1,
            projects: vec![view("thesis", dir.path(), Some(survey))],
            shown: Some(0),
        }],
    };
    let selection = value(call(&world, "read_selection", &json!({})).unwrap());
    assert_eq!(selection["source"], "pdf");
    assert_eq!(selection["surface"], "pdf");
    assert_eq!(selection["text"], "Attention is all you need");
    assert_eq!(selection["lines"], Value::Null);
    let document = value(call(&world, "read_document", &json!({})).unwrap());
    assert_eq!(document["surface"], "pdf");
    assert_eq!(document["pdf"]["page"], 3);
}

#[test]
fn a_sheet_a_bibliography_and_an_html_file_report_what_only_they_have() {
    let dir = project();
    let sheet_cells = json!({ "sheet": "Budget", "range": "A2:B2", "values": [["Paper", 12]] });
    let with = |front: &str, sheet: Option<Value>, bib: Option<&str>, selection: Option<&str>| {
        let mut survey = survey();
        survey.context = json!({
            "activeFile": front,
            "activeSurface": "editor",
            "pdfPage": 1,
            "pdfPageCount": null,
            "selection": selection.unwrap_or(""),
            "selectionSource": selection.map(|_| "editor"),
            "selectionLines": selection.map(|_| json!({ "start": 4, "end": 4 })),
        });
        if selection.is_none() {
            survey.context["selectionSource"] = Value::Null;
        }
        // The base survey's editor selection belongs to the LaTeX file, not
        // to the document these cases put in front.
        survey.selection = None;
        survey.sheet = sheet;
        survey.bib_entry = bib.map(str::to_string);
        survey.document = Some(Document {
            path: front.into(),
            text: "{ \"format\": \"lattice-spreadsheet\" }".into(),
            caret: (1, 0),
        });
        World {
            windows: vec![WindowView {
                id: 1,
                projects: vec![view("thesis", dir.path(), Some(survey))],
                shown: Some(0),
            }],
        }
    };
    let sheet = with("budget.lattice-sheet", Some(sheet_cells.clone()), None, None);
    let document = value(call(&sheet, "read_document", &json!({})).unwrap());
    assert_eq!(document["kind"], "sheet");
    assert_eq!(document["sheet"], sheet_cells);
    // A sheet's file is a snapshot of cells; its text and caret mean nothing.
    assert!(document.get("text").is_none() && document.get("caret").is_none());
    let selected = value(call(&sheet, "read_selection", &json!({})).unwrap());
    assert_eq!(selected["sheet"], sheet_cells);

    let bib = with("references.bib", None, Some("vaswani2017"), None);
    let selected = value(call(&bib, "read_selection", &json!({})).unwrap());
    assert_eq!(selected["kind"], "bib");
    assert_eq!(selected["bibEntry"], "vaswani2017");
    assert_eq!(selected["source"], Value::Null);

    let html = with("site/index.html", None, None, Some("<h1>Title</h1>"));
    let selected = value(call(&html, "read_selection", &json!({})).unwrap());
    assert_eq!(selected["kind"], "html");
    assert_eq!(selected["text"], "<h1>Title</h1>");
    assert_eq!(selected["lines"]["start"], 4);
    // The sheet's cells belong to a sheet in front, not to any document.
    assert!(selected.get("sheet").is_none());
}

#[test]
fn the_kind_of_every_document_is_named() {
    for (path, paper, kind) in [
        ("main.tex", false, "latex"),
        ("notes.md", false, "markdown"),
        ("site/index.HTML", false, "html"),
        ("references.bib", false, "bib"),
        ("budget.lattice-sheet", false, "sheet"),
        ("board.excalidraw", false, "board"),
        ("slides/intro/index.tsx", false, "deck"),
        ("paper.pdf", false, "pdf"),
        ("figures/a.PNG", false, "image"),
        ("notes.txt", false, "text"),
        ("papers/attention.md", true, "paper"),
    ] {
        assert_eq!(kind_of(path, paper), kind, "{path}");
    }
}

#[test]
fn list_open_names_every_window_project_and_document() {
    let (a, b, c) = (project(), project(), project());
    let world = two_windows(&a, &b, &c);
    let open = value(call(&world, "list_open", &json!({})).unwrap());
    let windows = open["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 2);
    // The window used last comes first.
    assert_eq!(
        (windows[0]["window"].as_u64(), windows[0]["lastUsed"].as_bool()),
        (Some(2), Some(true))
    );
    assert_eq!(windows[1]["lastUsed"], false);
    let tabs = windows[1]["projects"].as_array().unwrap();
    assert_eq!(tabs.len(), 2, "a window holding two project tabs lists both");
    assert_eq!(tabs[0]["name"], "a");
    assert_eq!(tabs[0]["onScreen"], true);
    assert_eq!(tabs[0]["root"], a.path().display().to_string());
    assert_eq!(tabs[0]["documents"][0]["path"], "chapters/intro.tex");
    assert_eq!(tabs[0]["documents"][1]["kind"], "sheet");
    // A background tab is a name and a folder, nothing loaded.
    assert_eq!(tabs[1]["name"], "b");
    assert_eq!(tabs[1]["onScreen"], false);
    assert!(tabs[1].get("documents").is_none());
}

#[test]
fn a_call_goes_to_the_project_it_names_and_to_none_other() {
    let (a, b, c) = (project(), project(), project());
    std::fs::write(a.path().join("only-a.tex"), "from a").unwrap();
    std::fs::write(b.path().join("only-b.tex"), "from b").unwrap();
    let world = two_windows(&a, &b, &c);
    let read = |project: Option<&str>, path: &str| {
        let mut arguments = json!({ "path": path });
        if let Some(project) = project {
            arguments["project"] = json!(project);
        }
        call(&world, "read_file", &arguments)
    };
    // The background tab's files are reachable; the window's front project's
    // are not mixed into them.
    assert_eq!(text(read(Some("b"), "only-b.tex").unwrap()), "from b");
    assert!(read(Some("b"), "only-a.tex").is_err());
    assert_eq!(text(read(Some(a.path().to_str().unwrap()), "only-a.tex").unwrap()), "from a");
    // Without a project: the window used last, project c.
    assert!(read(None, "only-a.tex").is_err());
    assert_eq!(text(read(None, "chapters/intro.tex").unwrap()), "Hello\n");
    // A project that is not open is refused.
    assert!(read(Some("/tmp/not-open"), "main.tex").is_err());
    // A write names the window and folder of the project it is for.
    let write = effect(
        call(&world, "write_file", &json!({ "project": "b", "path": "n.tex", "content": "x" }))
            .unwrap(),
    );
    assert_eq!(write.site, Site { window: 1, root: b.path().to_path_buf() });
    let default =
        effect(call(&world, "write_file", &json!({ "path": "n.tex", "content": "x" })).unwrap());
    assert_eq!(default.site, Site { window: 2, root: c.path().to_path_buf() });
}

#[test]
fn a_background_tab_has_files_annotations_and_citations_but_no_caret() {
    let (a, b, c) = (project(), project(), project());
    let world = two_windows(&a, &b, &c);
    let named = |name: &str| json!({ "project": name });
    for tool in ["read_document", "read_selection", "compile_status", "pdf_position"] {
        let error = call(&world, tool, &named("b")).unwrap_err();
        assert!(error.contains("background tab"), "{tool}: {error}");
    }
    let reveal = call(&world, "reveal", &json!({ "project": "b", "path": "main.tex", "line": 1 }))
        .unwrap_err();
    assert!(reveal.contains("background tab"), "{reveal}");
    let annotations = effect(call(&world, "list_annotations", &named("b")).unwrap());
    assert_eq!(annotations.site.root, b.path());
    let cite =
        effect(call(&world, "cite", &json!({ "project": "b", "query": "1706.03762" })).unwrap());
    assert_eq!(cite.site.root, b.path());
}

#[test]
fn a_write_is_scoped_and_never_reaches_a_bibliography_or_the_research_folder() {
    let dir = project();
    let world = world(&dir);
    let write = |path: &str, content: &str| {
        call(&world, "write_file", &json!({ "path": path, "content": content }))
    };
    assert_eq!(
        effect(write("chapters/new.tex", "x").unwrap()).action,
        Action::WriteFile { relative: "chapters/new.tex".into(), content: "x".into() }
    );
    for refused in [
        "../escape.tex",
        "/tmp/escape.tex",
        "references.bib",
        "notes/refs.BIB",
        ".research/annotations.json",
        ".research/x.tex",
    ] {
        let error = write(refused, "x").expect_err(refused);
        assert!(!error.is_empty());
    }
    assert!(!dir.path().parent().unwrap().join("escape.tex").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("references.bib")).unwrap(),
        "@article{a}\n"
    );
    // A tool that needs its arguments refuses an incomplete call.
    assert!(call(&world, "write_file", &json!({ "path": "a.tex" })).is_err());
}

#[test]
fn the_bibliography_tools_ask_lattice_to_run_them() {
    let dir = project();
    let world = world(&dir);
    let search = effect(
        call(
            &world,
            "search_literature",
            &json!({ "query": "attention", "precise": true, "page": 2 }),
        )
        .unwrap(),
    );
    assert_eq!(
        search.action,
        Action::Literature(LiteratureRequest::SearchLiterature {
            query: "attention".into(),
            precise: true,
            page: 2,
        })
    );
    assert_eq!(
        effect(call(&world, "cite", &json!({ "query": "1706.03762" })).unwrap()).action,
        Action::Literature(LiteratureRequest::Cite { query: "1706.03762".into() })
    );
    assert_eq!(
        effect(call(&world, "upgrade_bibliography", &json!({ "dryRun": true })).unwrap()).action,
        Action::Literature(LiteratureRequest::UpgradeBibliography { dry_run: true })
    );
    assert!(call(&world, "search_literature", &json!({})).is_err());
    assert!(call(&world, "search_literature", &json!({ "query": "x", "page": "two" })).is_err());
    assert!(call(&world, "no_such_tool", &json!({})).is_err());
}

#[test]
fn annotations_are_listed_for_a_status_and_a_file_inside_the_project() {
    let dir = project();
    let world = world(&dir);
    let listed = |arguments: Value| call(&world, "list_annotations", &arguments);
    assert_eq!(
        effect(listed(json!({})).unwrap()).action,
        Action::ListAnnotations { status: AnnotationFilter::Open, path: None }
    );
    assert_eq!(
        effect(listed(json!({ "status": "all", "path": "chapters\\intro.tex" })).unwrap()).action,
        Action::ListAnnotations {
            status: AnnotationFilter::All,
            path: Some("chapters/intro.tex".into()),
        }
    );
    assert!(listed(json!({ "status": "everything" })).is_err());
    assert!(listed(json!({ "path": "../x.tex" })).is_err());
}

#[test]
fn a_reveal_names_a_real_file_and_a_line() {
    let dir = project();
    let world = world(&dir);
    assert_eq!(
        effect(
            call(&world, "reveal", &json!({ "path": "chapters/intro.tex", "line": 12 })).unwrap()
        )
        .action,
        Action::Reveal { path: "chapters/intro.tex".into(), line: 12 }
    );
    // A file not open in the window is still revealed: the window opens it.
    assert!(call(&world, "reveal", &json!({ "path": "main.tex", "line": 1 })).is_ok());
    assert!(call(&world, "reveal", &json!({ "path": "missing.tex", "line": 1 })).is_err());
    assert!(call(&world, "reveal", &json!({ "path": "../main.tex", "line": 1 })).is_err());
    assert!(call(&world, "reveal", &json!({ "path": "main.tex", "line": 0 })).is_ok());
    assert!(call(&world, "reveal", &json!({ "path": "main.tex", "line": -3 })).is_err());
    assert!(call(&world, "reveal", &json!({ "line": 3 })).is_err());
}

// The captain's ask (LATT-173): an outside agent makes native tables and
// boards as the Agent panel does. The call is only checked here; the window
// runs it through the panel's own code.
#[test]
fn a_board_or_table_is_made_and_changed_only_inside_the_project_on_screen() {
    let dir = project();
    std::fs::write(dir.path().join("results.lattice-sheet"), "{}").unwrap();
    std::fs::write(dir.path().join("idea.excalidraw"), "{}").unwrap();
    let world = world(&dir);
    assert_eq!(
        effect(call(&world, "create_document", &json!({ "path": "figs/new.excalidraw" })).unwrap())
            .action,
        Action::CreateDocument { path: "figs/new.excalidraw".into() }
    );
    for refused in [
        json!({ "path": "main.tex" }),
        json!({ "path": "results.csv" }),
        json!({ "path": "results.lattice-sheet" }),
        json!({ "path": "../out.lattice-sheet" }),
        json!({ "path": ".research/x.lattice-sheet" }),
    ] {
        assert!(call(&world, "create_document", &refused).is_err(), "{refused}");
    }
    let edit = |path: &str, action: &str| {
        call(
            &world,
            "edit_document",
            &json!({ "path": path, "action": action, "args": { "range": "A1" } }),
        )
    };
    assert_eq!(
        effect(edit("results.lattice-sheet", "read").unwrap()).action,
        Action::DocumentTool {
            path: "results.lattice-sheet".into(),
            action: "read".into(),
            args: json!({ "range": "A1" })
        }
    );
    assert!(edit("idea.excalidraw", "list").is_ok());
    // A board takes the canvas actions and a table the range actions.
    assert!(edit("idea.excalidraw", "read").is_err());
    assert!(edit("results.lattice-sheet", "create").is_err());
    // A file that is not there is made with create_document first.
    assert!(edit("gone.lattice-sheet", "read").unwrap_err().contains("create_document"));
    assert!(edit("main.tex", "read").is_err());
}
