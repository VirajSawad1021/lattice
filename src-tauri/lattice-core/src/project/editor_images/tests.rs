//! Intent: the captain asked that an image pasted into Markdown and then
//! deleted from it not stay in the project folder (LATT-656). The rule that
//! makes that safe: an image any text file or open buffer mentions, or one an
//! editor did not save, is never moved.

use super::*;
use crate::project::test_support::Fixture;

const FIGURE: &str = "figures/clipboard-20251215T095500Z.png";

fn png(tag: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.push(tag);
    bytes
}

fn options(buffers: &[String]) -> Options<'_> {
    Options {
        buffers,
        destination: Destination::Delete,
        grace_seconds: 0,
        only_documents_under: None,
        open_documents: None,
        after_close: false,
    }
}

fn project_with_figure() -> Fixture {
    let fixture = Fixture::empty("editor-images");
    fixture.write(FIGURE, png(1));
    record_editor_image(&fixture.root, FIGURE, Some("notes.md")).unwrap();
    fixture
}

fn held_files(fixture: &Fixture) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(folders) = fs::read_dir(fixture.path(HELD_FOLDER)) else { return names };
    for folder in folders.flatten() {
        for file in fs::read_dir(folder.path()).unwrap().flatten() {
            names.push(file.file_name().to_string_lossy().into_owned());
        }
    }
    names
}

#[test]
fn a_recorded_image_nothing_mentions_is_held_out_of_the_tree() {
    let fixture = project_with_figure();
    fixture.write("notes.md", "No picture left here.\n");

    let report = tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();

    assert_eq!(report.held, vec![FIGURE]);
    assert!(!fixture.path(FIGURE).exists());
    assert_eq!(held_files(&fixture), vec!["clipboard-20251215T095500Z.png"]);
}

#[test]
fn a_held_image_returns_when_a_buffer_mentions_it_again() {
    let fixture = project_with_figure();
    fixture.write("notes.md", "Gone.\n");
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();

    // ⌘Z in the editor: the saved file still lacks the link, the buffer has it.
    let buffer = format!("![]({FIGURE})");
    let report = tidy(&fixture.root, Pass::Hold, &options(&[buffer])).unwrap();

    assert_eq!(report.restored, vec![FIGURE]);
    assert_eq!(fs::read(fixture.path(FIGURE)).unwrap(), png(1));
    assert!(held_files(&fixture).is_empty());
    assert!(!fixture.path(".research/held-images").read_dir().unwrap().any(|_| true));
}

#[test]
fn asking_for_a_held_image_by_path_puts_it_back() {
    let fixture = project_with_figure();
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();
    assert!(!fixture.path(FIGURE).exists());

    assert!(restore_held_image(&fixture.root, FIGURE));

    assert!(fixture.path(FIGURE).is_file());
    assert!(!restore_held_image(&fixture.root, FIGURE), "nothing is held any more");
    assert!(!restore_held_image(&fixture.root, "figures/other.png"));
}

#[test]
fn a_held_image_stays_held_while_its_place_is_taken() {
    let fixture = project_with_figure();
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();
    fixture.write(FIGURE, b"someone else's file");

    let buffer = format!("![]({FIGURE})");
    let report = tidy(&fixture.root, Pass::Hold, &options(&[buffer])).unwrap();

    assert!(report.restored.is_empty());
    assert_eq!(fixture.read(FIGURE), "someone else's file");
    assert_eq!(held_files(&fixture).len(), 1);
}

#[test]
fn settling_removes_held_images_nothing_mentions_and_forgets_them() {
    let fixture = project_with_figure();
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();

    let report = tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();

    assert_eq!(report.removed, vec![FIGURE]);
    assert!(held_files(&fixture).is_empty());
    assert!(!has_recorded_images(&fixture.root));
}

#[test]
fn settling_removes_an_image_that_was_saved_but_never_inserted() {
    let fixture = project_with_figure();

    let report = tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();

    assert_eq!(report.removed, vec![FIGURE]);
    assert!(!fixture.path(FIGURE).exists());
}

#[test]
fn settling_puts_back_a_held_image_that_something_mentions_again() {
    let fixture = project_with_figure();
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();
    // The agent's edit that dropped the link was undone on disk.
    fixture.write("notes.md", format!("![]({FIGURE})"));

    let report = tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();

    assert_eq!(report.restored, vec![FIGURE]);
    assert!(report.removed.is_empty());
    assert!(fixture.path(FIGURE).is_file());
}

#[test]
fn an_image_saved_moments_ago_is_left_for_its_editor_to_insert() {
    let fixture = project_with_figure();
    let mut young = options(&[]);
    young.grace_seconds = 3600;

    assert_eq!(tidy(&fixture.root, Pass::Hold, &young).unwrap(), Report::default());
    assert_eq!(tidy(&fixture.root, Pass::Settle, &young).unwrap(), Report::default());
    assert!(fixture.path(FIGURE).is_file());
}

#[test]
fn every_way_of_naming_an_image_keeps_it() {
    // Typed by hand, never produced by the code under test.
    let spellings = [
        "![](figures/clipboard-20251215T095500Z.png)",
        "![alt](<figures/clipboard-20251215T095500Z.png> \"title\")",
        "<img src=\"../figures/clipboard-20251215T095500Z.png\" width=\"50%\">",
        "![ref][pic]\n\n[pic]: figures/clipboard-20251215T095500Z.png",
        "\\includegraphics[width=\\linewidth]{figures/clipboard-20251215T095500Z}",
        "\\includegraphics{FIGURES/CLIPBOARD-20251215T095500Z.PNG}",
    ];
    for spelling in spellings {
        for place in ["notes.md", "chapters/deep/one.tex", "data.txt"] {
            let fixture = project_with_figure();
            fixture.write(place, format!("text\n{spelling}\ntext"));
            for pass in [Pass::Hold, Pass::Settle] {
                let report = tidy(&fixture.root, pass, &options(&[])).unwrap();
                assert_eq!(report, Report::default(), "{spelling} in {place}");
                assert!(fixture.path(FIGURE).is_file(), "{spelling} in {place}");
            }
        }
    }
}

#[test]
fn a_percent_encoded_or_odd_name_is_found_in_either_form() {
    for (name, text) in [
        ("figures/My Fig.png", "![](figures/My%20Fig.png)"),
        ("figures/My Fig.png", "![](<figures/My Fig.png>)"),
        ("figures/图 1.png", "![](figures/%E5%9B%BE%201.png)"),
        ("figures/图 1.png", "\\includegraphics{figures/图 1}"),
    ] {
        let fixture = Fixture::empty("editor-images-names");
        fixture.write(name, png(2));
        record_editor_image(&fixture.root, name, None).unwrap();
        fixture.write("notes.md", text);
        tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();
        assert!(fixture.path(name).is_file(), "{text}");
    }
}

#[test]
fn an_unsaved_buffer_alone_keeps_the_image() {
    let fixture = project_with_figure();
    fixture.write("notes.md", "Saved text without it.");
    let buffer = "Typed but not saved: ![](figures/clipboard-20251215T095500Z.png)".to_string();

    for pass in [Pass::Hold, Pass::Settle] {
        let report = tidy(&fixture.root, pass, &options(std::slice::from_ref(&buffer))).unwrap();
        assert_eq!(report, Report::default());
    }
    assert!(fixture.path(FIGURE).is_file());
}

#[test]
fn mentions_in_git_and_research_folders_and_in_binary_files_do_not_count() {
    let fixture = project_with_figure();
    fixture.write(".git/COMMIT_EDITMSG", FIGURE);
    fixture.write(".research/notes.md", FIGURE);
    let mut binary = FIGURE.as_bytes().to_vec();
    binary.insert(0, 0);
    fixture.write("figures/other.pdf", binary);

    let report = tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();

    assert_eq!(report.held, vec![FIGURE]);
}

#[test]
fn an_image_no_editor_saved_is_never_moved() {
    let fixture = project_with_figure();
    fixture.write("figures/pasted-in-the-tree.png", png(3));

    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();
    tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();

    assert!(fixture.path("figures/pasted-in-the-tree.png").is_file());
}

#[test]
fn a_renamed_moved_or_rewritten_image_leaves_the_record_untouched() {
    for change in ["rename", "move", "rewrite", "delete"] {
        let fixture = project_with_figure();
        let place = fixture.path(FIGURE);
        let survivor = match change {
            "rename" => fixture.path("figures/renamed.png"),
            "move" => fixture.path("assets/clipboard-20251215T095500Z.png"),
            _ => place.clone(),
        };
        match change {
            "rename" | "move" => {
                fs::create_dir_all(survivor.parent().unwrap()).unwrap();
                fs::rename(&place, &survivor).unwrap();
            }
            "rewrite" => fs::write(&place, png(9)).unwrap(),
            _ => fs::remove_file(&place).unwrap(),
        }

        for pass in [Pass::Hold, Pass::Settle] {
            tidy(&fixture.root, pass, &options(&[])).unwrap();
        }

        assert_eq!(survivor.exists(), change != "delete", "{change}");
        assert!(held_files(&fixture).is_empty(), "{change}");
        assert!(!has_recorded_images(&fixture.root), "{change}: the record forgets it");
    }
}

#[test]
fn a_rewrite_of_the_same_length_is_caught_by_the_content_hash() {
    let fixture = project_with_figure();
    fs::write(fixture.path(FIGURE), png(7)).unwrap();

    let report = tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();

    assert!(report.removed.is_empty());
    assert_eq!(report.kept, vec![FIGURE]);
    assert_eq!(fs::read(fixture.path(FIGURE)).unwrap(), png(7));
    assert!(!has_recorded_images(&fixture.root));
}

#[test]
fn deleting_a_document_counts_the_images_only_it_mentioned() {
    let fixture = Fixture::empty("editor-images-delete");
    for (figure, tag) in
        [("figures/only-here.png", 1), ("figures/shared.png", 2), ("figures/other-doc.png", 3)]
    {
        fixture.write(figure, png(tag));
    }
    record_editor_image(&fixture.root, "figures/only-here.png", Some("a.md")).unwrap();
    record_editor_image(&fixture.root, "figures/shared.png", Some("a.md")).unwrap();
    record_editor_image(&fixture.root, "figures/other-doc.png", Some("b.md")).unwrap();
    fixture.write("a.md", "![](figures/only-here.png) ![](figures/shared.png)");
    fixture.write("b.md", "![](figures/shared.png)");

    assert_eq!(
        images_leaving_with(&fixture.root, "a.md", &[]).unwrap(),
        vec!["figures/only-here.png"]
    );

    fs::remove_file(fixture.path("a.md")).unwrap();
    let mut scoped = options(&[]);
    scoped.only_documents_under = Some("a.md");
    let report = tidy(&fixture.root, Pass::Settle, &scoped).unwrap();

    assert_eq!(report.removed, vec!["figures/only-here.png"]);
    assert!(fixture.path("figures/shared.png").is_file());
    assert!(
        fixture.path("figures/other-doc.png").is_file(),
        "another document's image is not this delete's"
    );
}

#[test]
fn a_folder_delete_covers_the_documents_inside_it() {
    let fixture = Fixture::empty("editor-images-folder");
    fixture.write("figures/deep.png", png(1));
    fixture.write("figures/sibling.png", png(2));
    record_editor_image(&fixture.root, "figures/deep.png", Some("chapters/one/a.md")).unwrap();
    record_editor_image(&fixture.root, "figures/sibling.png", Some("chapters/one-more/a.md"))
        .unwrap();

    assert_eq!(
        images_leaving_with(&fixture.root, "chapters/one", &[]).unwrap(),
        vec!["figures/deep.png"],
        "`chapters/one-more` is not inside `chapters/one`"
    );
}

#[test]
fn a_project_that_cannot_be_read_completely_moves_nothing() {
    let fixture = project_with_figure();
    fixture.write("huge.txt", vec![b'a'; (references::MAX_TEXT_BYTES + 1) as usize]);

    assert!(tidy(&fixture.root, Pass::Settle, &options(&[])).is_err());
    assert!(fixture.path(FIGURE).is_file());
}

#[test]
fn a_hold_pass_looks_only_at_images_of_open_documents() {
    let fixture = project_with_figure();
    let closed: Vec<String> = vec!["other.md".into()];
    let mut options = options(&[]);
    options.open_documents = Some(&closed);

    assert_eq!(tidy(&fixture.root, Pass::Hold, &options).unwrap(), Report::default());
    assert!(fixture.path(FIGURE).is_file(), "notes.md is not open");

    let open: Vec<String> = vec!["notes.md".into()];
    options.open_documents = Some(&open);
    assert_eq!(tidy(&fixture.root, Pass::Hold, &options).unwrap().held, vec![FIGURE]);
}

#[test]
fn settling_one_document_leaves_the_images_of_the_others() {
    let fixture = project_with_figure();
    fixture.write("figures/b.png", png(2));
    record_editor_image(&fixture.root, "figures/b.png", Some("b.md")).unwrap();
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();

    let mut closing = options(&[]);
    closing.only_documents_under = Some("notes.md");
    let report = tidy(&fixture.root, Pass::Settle, &closing).unwrap();

    assert_eq!(report.removed, vec![FIGURE]);
    assert_eq!(held_files(&fixture), vec!["b.png"], "b.md's image stays held until b.md closes");
}

#[test]
fn a_project_linked_to_overleaf_is_swept_only_after_a_close() {
    let fixture = project_with_figure();
    // A link that cannot be read counts as a link.
    fixture.write(".research/overleaf.json", "not json");

    assert_eq!(tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap(), Report::default());
    assert_eq!(tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap(), Report::default());
    assert!(fixture.path(FIGURE).is_file());

    let mut closing = options(&[]);
    closing.after_close = true;
    assert_eq!(tidy(&fixture.root, Pass::Settle, &closing).unwrap().removed, vec![FIGURE]);
}

#[test]
fn a_held_image_that_cannot_go_anywhere_stays_on_the_record() {
    let fixture = project_with_figure();
    tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();
    // Its place is taken and its bytes changed: it can be neither put back
    // nor trashed as the file that was saved.
    fixture.write(FIGURE, b"someone else's file");
    let held = held_files(&fixture);
    let held_path =
        fs::read_dir(fixture.path(HELD_FOLDER)).unwrap().next().unwrap().unwrap().path();
    fs::write(held_path.join(&held[0]), b"changed").unwrap();

    let report = tidy(&fixture.root, Pass::Settle, &options(&[])).unwrap();

    assert_eq!(report.kept, vec![FIGURE]);
    assert!(has_recorded_images(&fixture.root));
    assert_eq!(held_files(&fixture).len(), 1);
}

/// The rule: an image that any text file or buffer mentions, or one no
/// editor saved or that changed since, is never moved; every other recorded
/// image goes. Each case builds a whole project and runs both passes from
/// both starting states, so the check covers 4 names × 6 spellings ×
/// 7 placements × 2 passes × 2 starting states = 672 projects, then the same
/// for 3 ways a recorded image stops being ours × 2 passes.
#[test]
fn an_image_mentioned_anywhere_or_not_recorded_is_never_moved() {
    // (path, name written in text, percent-encoded name, stem)
    let images = [
        (
            "figures/clipboard-20251215T095500Z.png",
            "clipboard-20251215T095500Z.png",
            "clipboard-20251215T095500Z.png",
            "clipboard-20251215T095500Z",
        ),
        ("figures/My Fig.png", "My Fig.png", "My%20Fig.png", "My Fig"),
        ("assets/图 1.webp", "图 1.webp", "%E5%9B%BE%201.webp", "图 1"),
        ("a.png", "a.png", "a.png", "a"),
    ];
    let spellings: [fn(&str, &str, &str) -> String; 6] = [
        |name, _, _| format!("![]({name})"),
        |_, encoded, _| format!("![x]({encoded})"),
        |name, _, _| format!("<img src=\"../{name}\">"),
        |name, _, _| format!("![r][1]\n\n[1]: {name}"),
        |_, _, stem| format!("\\includegraphics{{{stem}}}"),
        |name, _, _| name.to_uppercase(),
    ];
    // Where the mention sits; the last three do not count.
    let placements = ["file", "buffer", "file and buffer", "none", "git", "research", "binary"];

    for (path, name, encoded, stem) in images {
        let written = |style: usize| {
            let at =
                path.rsplit_once('/').map_or(String::new(), |(folder, _)| format!("{folder}/"));
            spellings[style](
                &format!("{at}{name}"),
                &format!("{at}{encoded}").replace(' ', "%20"),
                stem,
            )
        };
        for style in 0..spellings.len() {
            for placement in placements {
                for pass in [Pass::Hold, Pass::Settle] {
                    for start_held in [false, true] {
                        let fixture = Fixture::empty("editor-images-bounded");
                        fixture.write(path, png(5));
                        record_editor_image(&fixture.root, path, Some("n.md")).unwrap();
                        if start_held {
                            tidy(&fixture.root, Pass::Hold, &options(&[])).unwrap();
                        }
                        let mention = written(style);
                        let mut buffers = Vec::new();
                        match placement {
                            "file" | "file and buffer" => fixture.write("n.md", &mention),
                            "git" => fixture.write(".git/info/x", &mention),
                            "research" => fixture.write(".research/x.md", &mention),
                            "binary" => fixture
                                .write("blob.bin", [b"\0".as_slice(), mention.as_bytes()].concat()),
                            _ => {}
                        }
                        if matches!(placement, "buffer" | "file and buffer") {
                            buffers.push(mention.clone());
                        }

                        tidy(&fixture.root, pass, &options(&buffers)).unwrap();

                        let counted = matches!(placement, "file" | "buffer" | "file and buffer");
                        let case =
                            format!("{path} {placement} style {style} {pass:?} held={start_held}");
                        if counted && pass == Pass::Hold && start_held && placement == "file" {
                            // A hold pass puts an image back from a buffer's
                            // mention; a file's waits for the next settle.
                            assert_eq!(held_files(&fixture).len(), 1, "{case}");
                        } else if counted {
                            assert_eq!(fs::read(fixture.path(path)).unwrap(), png(5), "{case}");
                        } else if pass == Pass::Settle {
                            assert!(
                                !fixture.path(path).exists() && held_files(&fixture).is_empty(),
                                "{case}"
                            );
                        } else {
                            assert!(!fixture.path(path).exists(), "{case}");
                            assert_eq!(held_files(&fixture).len(), 1, "{case}");
                        }
                    }
                }
            }
        }
        // Not ours: never recorded, or no longer the file that was saved.
        for way in ["unrecorded", "rewritten", "renamed"] {
            for pass in [Pass::Hold, Pass::Settle] {
                let fixture = Fixture::empty("editor-images-bounded");
                fixture.write("figures/keeper.png", png(8));
                record_editor_image(&fixture.root, "figures/keeper.png", None).unwrap();
                fixture.write(path, png(5));
                if way != "unrecorded" {
                    record_editor_image(&fixture.root, path, None).unwrap();
                }
                match way {
                    "rewritten" => fs::write(fixture.path(path), png(6)).unwrap(),
                    "renamed" => fs::rename(fixture.path(path), fixture.path("moved.png")).unwrap(),
                    _ => {}
                }
                fixture.write("n.md", "![](figures/keeper.png)");

                tidy(&fixture.root, pass, &options(&[])).unwrap();

                let survivor = if way == "renamed" { "moved.png" } else { path };
                assert!(fixture.path(survivor).is_file(), "{path} {way} {pass:?}");
            }
        }
    }
}
