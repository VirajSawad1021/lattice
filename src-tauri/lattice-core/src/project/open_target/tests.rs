use super::*;
use crate::test_support::TempDir;

fn synthetic_folders(root: &Path) -> KnownFolders {
    let home = root.join("home");
    let desktop = home.join("Desktop");
    let downloads = home.join("Downloads");
    let documents = home.join("Documents");
    let temp = root.join("sys-temp");
    for dir in [&home, &desktop, &downloads, &documents, &temp] {
        fs::create_dir_all(dir).unwrap();
    }
    KnownFolders {
        home: Some(home.canonicalize().unwrap()),
        desktop: vec![desktop.canonicalize().unwrap()],
        downloads: vec![downloads.canonicalize().unwrap()],
        documents: vec![documents.canonicalize().unwrap()],
        temp: vec![temp.canonicalize().unwrap()],
    }
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn folder_argument_returns_itself_without_file() {
    let tmp = TempDir::new("open-target-dir");
    let known = synthetic_folders(&tmp);
    let project = known.home.as_ref().unwrap().join("papers/my-paper");
    fs::create_dir_all(&project).unwrap();

    let resolved = resolve_open_target_with(&project, &known).unwrap();
    assert_eq!(resolved.project_root, project.canonicalize().unwrap());
    assert_eq!(resolved.file, None);
    assert_eq!(resolved.confirmation, None);
}

#[test]
fn rule_1_finds_existing_manifest_up_to_three_levels_and_stops_at_boundaries() {
    let tmp = TempDir::new("open-target-rule1");
    let known = synthetic_folders(&tmp);
    let home = known.home.as_ref().unwrap();

    // Depth 3: project/a/b/c/ch.tex -> project
    let proj = home.join("papers/thesis");
    write(&proj.join(".research/project.json"), "{}");
    let deep = proj.join("a/b/c/ch.tex");
    write(&deep, "chapter");
    let resolved = resolve_open_target_with(&deep, &known).unwrap();
    assert_eq!(resolved.project_root, proj.canonicalize().unwrap());
    assert_eq!(resolved.file.as_deref(), Some("a/b/c/ch.tex"));
    assert_eq!(resolved.confirmation, None);

    // Depth 4: exceeds MAX_MANIFEST_ASCENT, falls back to file's own folder.
    let too_deep = proj.join("a/b/c/d/ch.tex");
    write(&too_deep, "chapter");
    let resolved = resolve_open_target_with(&too_deep, &known).unwrap();
    assert_eq!(resolved.project_root, too_deep.parent().unwrap().canonicalize().unwrap());
    assert_eq!(resolved.file.as_deref(), Some("ch.tex"));

    // Manifest placed in Desktop must NOT be crossed into.
    let desktop = &known.desktop[0];
    write(&desktop.join(".research/project.json"), "{}");
    let sub_paper = desktop.join("sub/paper.tex");
    write(&sub_paper, "\\documentclass{article}");
    let resolved = resolve_open_target_with(&sub_paper, &known).unwrap();
    assert_eq!(resolved.project_root, desktop.join("sub").canonicalize().unwrap());
    assert_eq!(resolved.confirmation, None);
}

#[test]
fn rule_2_honors_tex_root_and_subfiles_when_contained() {
    let tmp = TempDir::new("open-target-rule2");
    let known = synthetic_folders(&tmp);
    let home = known.home.as_ref().unwrap();

    // % !TEX root = ../main.tex
    let proj = home.join("work/paper-magic");
    write(&proj.join("main.tex"), "\\documentclass{article}\n\\begin{document}\\end{document}");
    let ch = proj.join("sections/intro.tex");
    write(&ch, "% !TEX root = ../main.tex\n\\section{Intro}");
    let resolved = resolve_open_target_with(&ch, &known).unwrap();
    assert_eq!(resolved.project_root, proj.canonicalize().unwrap());
    assert_eq!(resolved.file.as_deref(), Some("sections/intro.tex"));

    // \documentclass[../main]{subfiles} (without .tex extension)
    let sub_proj = home.join("work/paper-subfiles");
    write(&sub_proj.join("main.tex"), "\\documentclass{article}");
    let sub_ch = sub_proj.join("chapters/ch1.tex");
    write(&sub_ch, "\\documentclass[../main]{subfiles}\n\\begin{document}Hi\\end{document}");
    let resolved = resolve_open_target_with(&sub_ch, &known).unwrap();
    assert_eq!(resolved.project_root, sub_proj.canonicalize().unwrap());
    assert_eq!(resolved.file.as_deref(), Some("chapters/ch1.tex"));

    // % !TEX root pointing to a sibling folder does NOT contain the opened
    // file, so it is ignored and falls back to the file's own folder.
    let sibling_root = home.join("work/other");
    write(&sibling_root.join("main.tex"), "\\documentclass{article}");
    let outside = home.join("work/mine/ch.tex");
    write(&outside, "% !TEX root = ../other/main.tex\nhello");
    let resolved = resolve_open_target_with(&outside, &known).unwrap();
    assert_eq!(resolved.project_root, home.join("work/mine").canonicalize().unwrap());
    assert_eq!(resolved.file.as_deref(), Some("ch.tex"));
}

#[test]
fn rule_3_finds_parent_or_grandparent_including_tex_for_chapters() {
    let tmp = TempDir::new("open-target-rule3");
    let known = synthetic_folders(&tmp);
    let home = known.home.as_ref().unwrap();

    let proj = home.join("work/book");
    write(
        &proj.join("main.tex"),
        "\\documentclass{book}\n\\begin{document}\n\\include{chapters/ch1}\n\\input{parts/p1/sec.tex}\n% \\input{chapters/commented}\n\\end{document}\n",
    );
    let ch1 = proj.join("chapters/ch1.tex");
    write(&ch1, "\\chapter{One}");
    let sec = proj.join("parts/p1/sec.tex");
    write(&sec, "\\section{Two}");
    let commented = proj.join("chapters/commented.tex");
    write(&commented, "\\chapter{Commented}");
    let standalone = proj.join("chapters/standalone.tex");
    write(&standalone, "\\documentclass{article}\n\\begin{document}Alone\\end{document}");

    // 1 level up via \include without .tex
    let r1 = resolve_open_target_with(&ch1, &known).unwrap();
    assert_eq!(r1.project_root, proj.canonicalize().unwrap());
    assert_eq!(r1.file.as_deref(), Some("chapters/ch1.tex"));

    // 2 levels up via \input with .tex
    let r2 = resolve_open_target_with(&sec, &known).unwrap();
    assert_eq!(r2.project_root, proj.canonicalize().unwrap());
    assert_eq!(r2.file.as_deref(), Some("parts/p1/sec.tex"));

    // Commented-out \input does not match
    let r3 = resolve_open_target_with(&commented, &known).unwrap();
    assert_eq!(r3.project_root, proj.join("chapters").canonicalize().unwrap());

    // File with \documentclass does not trigger Rule 3
    let r4 = resolve_open_target_with(&standalone, &known).unwrap();
    assert_eq!(r4.project_root, proj.join("chapters").canonicalize().unwrap());
}

#[test]
fn loose_files_in_shared_and_temp_folders_require_confirmation() {
    let tmp = TempDir::new("open-target-shared");
    let known = synthetic_folders(&tmp);
    let home = known.home.as_ref().unwrap();

    let cases = [
        (home.join("loose.tex"), SharedFolderKind::Home),
        (tmp.join("above.tex"), SharedFolderKind::AboveHome),
        (known.desktop[0].join("loose.tex"), SharedFolderKind::Desktop),
        (known.downloads[0].join("loose.tex"), SharedFolderKind::Downloads),
        (known.documents[0].join("loose.tex"), SharedFolderKind::Documents),
        (known.temp[0].join("loose.tex"), SharedFolderKind::Temp),
        (known.temp[0].join("Temp1_archive.zip/paper.tex"), SharedFolderKind::Temp),
    ];
    for (file, expected) in cases {
        write(&file, "\\documentclass{article}");
        let resolved = resolve_open_target_with(&file, &known).unwrap();
        assert_eq!(resolved.confirmation, Some(expected), "file={file:?}");
    }

    // A project folder *inside* Documents does not require confirmation.
    let nested = known.documents[0].join("my-paper/main.tex");
    write(&nested, "\\documentclass{article}");
    let resolved = resolve_open_target_with(&nested, &known).unwrap();
    assert_eq!(resolved.confirmation, None);

    // A user folder already adopted as a Lattice project does not re-ask,
    // whereas a temp folder always asks even if it contains a manifest.
    write(&known.desktop[0].join(".research/project.json"), "{}");
    let adopted = resolve_open_target_with(&known.desktop[0].join("loose.tex"), &known).unwrap();
    assert_eq!(adopted.confirmation, None);

    let temp_proj = known.temp[0].join("Temp1_archive.zip");
    write(&temp_proj.join(".research/project.json"), "{}");
    let still_temp = resolve_open_target_with(&temp_proj.join("paper.tex"), &known).unwrap();
    assert_eq!(still_temp.confirmation, Some(SharedFolderKind::Temp));
}

#[test]
fn cli_open_path_skips_flags_decodes_file_urls_and_resolves_relative() {
    let cwd = Path::new("/work/dir");
    assert_eq!(
        cli_open_path(["--browser-public-origin", "https://example.com", "paper.tex"], Some(cwd)),
        Some(PathBuf::from("/work/dir/paper.tex"))
    );
    assert_eq!(
        cli_open_path(["--unknown-flag", "--", "-weird.tex"], Some(cwd)),
        Some(PathBuf::from("/work/dir/-weird.tex"))
    );
    assert_eq!(cli_open_path(["--browser-host"], Some(cwd)), None);
    #[cfg(unix)]
    assert_eq!(
        cli_open_path(["file:///tmp/my%20paper.tex"], None),
        Some(PathBuf::from("/tmp/my paper.tex"))
    );
}

/// Fixed-seed xorshift64* generator for deterministic property testing.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn range(&mut self, upper: usize) -> usize {
        (self.next() as usize) % upper
    }
    fn coin(&mut self) -> bool {
        (self.next() & 1) == 1
    }
}

/// Formal verification property test:
/// For every generated directory layout and opened file:
/// 1. The resolved project root always contains the opened file.
/// 2. Whenever the resolved project root is home, above home, a drive root,
///    Desktop, Downloads, Documents, or inside Temp, `confirmation` is `Some`.
#[test]
fn resolve_open_target_invariants_hold_across_generated_layouts() {
    const SEED: u64 = 0x5EED_CAFE_2026_1214;
    const CASES: usize = 200;
    let mut rng = Rng(SEED);

    for case in 0..CASES {
        let tmp = TempDir::new(&format!("open-target-prop-{case}"));
        let known = synthetic_folders(&tmp);
        let home = known.home.as_ref().unwrap().clone();

        // Pick a base anchor: normal subfolder of home, Desktop, Downloads,
        // Documents, Home itself, AboveHome, or Temp.
        let base = match rng.range(7) {
            0 => home.join("projects/p0"),
            1 => known.desktop[0].clone(),
            2 => known.downloads[0].clone(),
            3 => known.documents[0].clone(),
            4 => home.clone(),
            5 => tmp.to_path_buf(),
            _ => known.temp[0].clone(),
        };
        fs::create_dir_all(&base).unwrap();

        // Build a random chain of 0..=4 nested directories under `base`.
        let depth = rng.range(5);
        let mut chain = vec![base.clone()];
        for level in 0..depth {
            let next = chain.last().unwrap().join(format!("d{level}"));
            fs::create_dir_all(&next).unwrap();
            chain.push(next);
        }

        // Optionally place `.research/project.json` at random levels (even
        // inside Home/Desktop to test that boundaries are never crossed).
        for dir in &chain {
            if rng.range(4) == 0 {
                write(&dir.join(".research/project.json"), "{}");
            }
        }

        // Optionally create a sibling directory with a main.tex to test
        // non-containing `% !TEX root` / `subfiles` references.
        let sibling = home.join("sibling-other");
        write(&sibling.join("main.tex"), "\\documentclass{article}");

        let leaf_dir = chain.last().unwrap().clone();
        let file_path = leaf_dir.join(if rng.range(5) == 0 { "notes.md" } else { "target.tex" });

        // Generate file contents exercising every rule and edge case.
        let content = match rng.range(6) {
            0 => "\\documentclass{article}\n\\begin{document}Hi\\end{document}\n".to_string(),
            1 => {
                // Valid ancestor `% !TEX root`
                let up = rng.range(chain.len());
                let target_anc = &chain[chain.len() - 1 - up];
                write(&target_anc.join("root.tex"), "\\documentclass{article}");
                let prefix = "../".repeat(up);
                format!("% !TEX root = {prefix}root.tex\n\\section{{A}}\n")
            }
            2 => {
                // Sibling `% !TEX root` (must NOT violate containment)
                let up = chain.len() + 1;
                let prefix = "../".repeat(up);
                format!("% !TEX root = {prefix}home/sibling-other/main.tex\n\\section{{B}}\n")
            }
            3 => {
                // `subfiles` pointing to an ancestor
                let up = rng.range(chain.len());
                let target_anc = &chain[chain.len() - 1 - up];
                write(&target_anc.join("master.tex"), "\\documentclass{book}");
                let prefix = "../".repeat(up);
                format!("\\documentclass[{prefix}master]{{subfiles}}\n\\begin{{document}}\\end{{document}}\n")
            }
            4 => "\\section{Chapter without documentclass}\n".to_string(),
            _ => "% !TEX root = nonexistent.tex\nplain text\n".to_string(),
        };
        write(&file_path, &content);

        // Optionally place an including `.tex` at 1 or 2 levels up.
        if chain.len() >= 2 && rng.coin() {
            let levels_up = if chain.len() >= 3 && rng.coin() { 2 } else { 1 };
            let anc = &chain[chain.len() - 1 - levels_up];
            if let Some(rel) = relative_forward_path(
                &file_path.canonicalize().unwrap(),
                &anc.canonicalize().unwrap(),
            ) {
                let directive = if rng.coin() {
                    format!("\\input{{{rel}}}")
                } else {
                    format!("\\include{{{}}}", strip_tex_extension(&rel))
                };
                write(&anc.join("main.tex"), &format!("\\documentclass{{article}}\n{directive}\n"));
            }
        }

        let resolved = resolve_open_target_with(&file_path, &known)
            .unwrap_or_else(|e| panic!("case {case} failed: {e}"));
        let file_canon = file_path.canonicalize().unwrap();

        // Invariant 1: chosen project root ALWAYS contains the opened file.
        assert!(
            starts_with_path(&file_canon, &resolved.project_root),
            "case {case}: root {:?} does not contain file {:?}",
            resolved.project_root,
            file_canon
        );
        let rel = resolved.file.as_deref().expect("file input must produce relative file");
        assert_eq!(
            resolved.project_root.join(rel).canonicalize().unwrap(),
            file_canon,
            "case {case}: root + rel must resolve to the opened file"
        );

        // Invariant 2: above-home, drive root, and Temp always require
        // confirmation; home, Desktop, Downloads, and Documents require
        // confirmation unless already adopted as a Lattice project.
        let root = &resolved.project_root;
        let always_confirm = root.parent().is_none()
            || (starts_with_path(&home, root) && !same_path(root, &home))
            || known.temp.iter().any(|t| same_path(root, t) || starts_with_path(root, t));
        let user_shared = same_path(root, &home)
            || known.desktop.iter().any(|d| same_path(root, d))
            || known.downloads.iter().any(|d| same_path(root, d))
            || known.documents.iter().any(|d| same_path(root, d));
        let must_confirm = always_confirm || (user_shared && !root.join(MANIFEST_PATH).is_file());
        if must_confirm {
            assert!(
                resolved.confirmation.is_some(),
                "case {case}: sensitive/shared root {root:?} was returned without confirmation"
            );
        }
    }
}
