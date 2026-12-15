//! Intent: the captain asked for an "Unused images…" review (LATT-656): list
//! the images no text file mentions, tick the ones the editors saved, and
//! move only ticked ones that are still unmentioned when confirmed.

use super::*;
use crate::project::test_support::Fixture;
use crate::project::{record_editor_image, EditorImageDestination};

fn png(tag: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.push(tag);
    bytes
}

fn paths(images: &[UnusedImage]) -> Vec<&str> {
    images.iter().map(|image| image.path.as_str()).collect()
}

#[test]
fn lists_images_nothing_mentions_with_size_and_whether_an_editor_saved_them() {
    let fixture = Fixture::empty("unused-list");
    fixture.write("figures/pasted.png", png(1));
    fixture.write("figures/by-hand.JPG", png(2));
    fixture.write("figures/used.png", png(3));
    fixture.write("scans/old.pdf", b"%PDF-1.4\0binary");
    fixture.write("notes.md", "See ![](figures/used.png).\n");
    record_editor_image(&fixture.root, "figures/pasted.png", Some("notes.md")).unwrap();

    let listed = list_unused_images(&fixture.root, &[]).unwrap();

    assert_eq!(
        listed,
        vec![
            UnusedImage {
                path: "figures/by-hand.JPG".into(),
                size: png(2).len() as u64,
                recorded: false
            },
            UnusedImage {
                path: "figures/pasted.png".into(),
                size: png(1).len() as u64,
                recorded: true
            },
            UnusedImage { path: "scans/old.pdf".into(), size: 15, recorded: false },
        ]
    );
}

#[test]
fn a_recorded_image_rewritten_since_is_not_ticked_by_default() {
    let fixture = Fixture::empty("unused-rewritten");
    fixture.write("figures/a.png", png(1));
    record_editor_image(&fixture.root, "figures/a.png", None).unwrap();
    fixture.write("figures/a.png", png(9));

    let listed = list_unused_images(&fixture.root, &[]).unwrap();

    assert_eq!(paths(&listed), vec!["figures/a.png"]);
    assert!(!listed[0].recorded);
}

#[test]
fn git_and_research_folders_are_not_looked_into() {
    let fixture = Fixture::empty("unused-hidden");
    fixture.write(".git/x.png", png(1));
    fixture.write(".research/y.png", png(2));
    fixture.write("sub/.git/z.png", png(3));

    assert!(list_unused_images(&fixture.root, &[]).unwrap().is_empty());
}

#[test]
fn a_svg_that_embeds_a_png_keeps_it_but_nothing_keeps_an_image_by_its_own_text() {
    let fixture = Fixture::empty("unused-svg");
    fixture.write("a/logo.png", png(1));
    fixture.write("a/diagram.svg", "<svg><image href=\"logo.png\"/></svg>");
    fixture.write("a/lonely.svg", "<svg id=\"lonely\"></svg>");

    let listed = list_unused_images(&fixture.root, &[]).unwrap();

    assert_eq!(paths(&listed), vec!["a/diagram.svg", "a/lonely.svg"]);
}

#[test]
fn removal_checks_references_again_and_leaves_a_newly_mentioned_image() {
    let fixture = Fixture::empty("unused-recheck");
    fixture.write("figures/a.png", png(1));
    fixture.write("figures/b.png", png(2));
    let listed = list_unused_images(&fixture.root, &[]).unwrap();
    assert_eq!(listed.len(), 2);
    // Between the list and the confirmation a file starts using a.png.
    fixture.write("later.tex", "\\includegraphics{figures/a}");
    let ticked: Vec<String> = listed.iter().map(|image| image.path.clone()).collect();

    let removal =
        remove_unused_images(&fixture.root, &ticked, &[], EditorImageDestination::Delete).unwrap();

    assert_eq!(removal.removed, vec!["figures/b.png"]);
    assert_eq!(removal.kept, vec!["figures/a.png"]);
    assert!(fixture.path("figures/a.png").is_file());
    assert!(!fixture.path("figures/b.png").exists());
}

#[test]
fn an_unsaved_buffer_mentioning_the_image_keeps_it() {
    let fixture = Fixture::empty("unused-buffer");
    fixture.write("figures/a.png", png(1));
    let buffers = vec!["![x](Figures/A.PNG)".to_string()];

    assert!(list_unused_images(&fixture.root, &buffers).unwrap().is_empty());
    let removal = remove_unused_images(
        &fixture.root,
        &["figures/a.png".to_string()],
        &buffers,
        EditorImageDestination::Delete,
    )
    .unwrap();
    assert_eq!(removal.kept, vec!["figures/a.png"]);
    assert!(fixture.path("figures/a.png").is_file());
}

#[test]
fn removal_touches_only_plain_images_inside_the_project() {
    let fixture = Fixture::empty("unused-refuse");
    fixture.write("notes.md", "text");
    fixture.write(".git/x.png", png(1));
    fixture.write(".research/held.png", png(2));
    fixture.write("dir.png/inner.txt", "folder named like an image");
    let outside = fixture.outside("secret.png", png(3));
    let asked: Vec<String> =
        ["notes.md", ".git/x.png", ".research/held.png", "dir.png", "../secret.png", "missing.png"]
            .map(String::from)
            .to_vec();

    let removal =
        remove_unused_images(&fixture.root, &asked, &[], EditorImageDestination::Delete).unwrap();

    assert!(removal.removed.is_empty());
    assert_eq!(removal.kept.len(), asked.len());
    assert!(fixture.path("notes.md").is_file());
    assert!(fixture.path(".git/x.png").is_file());
    assert!(fixture.path(".research/held.png").is_file());
    assert!(fixture.path("dir.png").is_dir());
    assert!(outside.is_file());
}

#[test]
fn removing_a_recorded_image_drops_its_record() {
    let fixture = Fixture::empty("unused-record");
    fixture.write("figures/a.png", png(1));
    record_editor_image(&fixture.root, "figures/a.png", Some("n.md")).unwrap();
    assert!(crate::project::has_recorded_images(&fixture.root));

    let removal = remove_unused_images(
        &fixture.root,
        &["figures/a.png".to_string()],
        &[],
        EditorImageDestination::Delete,
    )
    .unwrap();

    assert_eq!(removal.removed, vec!["figures/a.png"]);
    assert!(!crate::project::has_recorded_images(&fixture.root));
}

/// The rule: an image any text file or buffer mentions is never removed,
/// whatever the spelling, the extension or the place that mentions it.
#[test]
fn a_mentioned_image_is_never_removed_in_any_spelling_or_place() {
    let spellings = [
        "![](figures/my fig.png)",
        "![](figures/my%20fig.png)",
        "![](../figures/MY%20FIG.PNG)",
        "\\includegraphics{figures/my fig}",
        "<img src=\"my%20fig\">",
        "[ref]: my fig.png",
    ];
    for spelling in spellings {
        for place in ["markdown", "latex", "buffer"] {
            let fixture = Fixture::empty("unused-bounded");
            fixture.write("figures/my fig.png", png(1));
            let mut buffers = Vec::new();
            match place {
                "markdown" => fixture.write("a/n.md", spelling),
                "latex" => fixture.write("a/b/main.tex", spelling),
                _ => buffers.push(spelling.to_string()),
            }
            let removal = remove_unused_images(
                &fixture.root,
                &["figures/my fig.png".to_string()],
                &buffers,
                EditorImageDestination::Delete,
            )
            .unwrap();
            assert!(removal.removed.is_empty(), "{spelling} {place}");
            assert!(fixture.path("figures/my fig.png").is_file(), "{spelling} {place}");
            assert!(list_unused_images(&fixture.root, &buffers).unwrap().is_empty());
        }
    }
}
