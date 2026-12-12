use super::*;
use crate::papers::test_support::TestProject;
#[cfg(unix)]
use crate::{
    commands,
    papers::library::list_papers,
    papers::test_support::{fake_raw_bibcite, pdf_lines, serve_routes, tool_lock, ToolOverride},
};

#[cfg(unix)]
fn record(bibtex: &str) -> ResolvedCitation {
    let entry = project::parse_bibliography(bibtex).remove(0);
    ResolvedCitation {
        key: entry.key,
        title: entry.title,
        author: entry.bibtex_authors,
        year: entry.year,
        journal: String::new(),
        booktitle: String::new(),
        publisher: String::new(),
        url: String::new(),
        doi: String::new(),
        entry_type: "misc".into(),
        bibtex: bibtex.into(),
        candidates: Vec::new(),
        evidence: None,
        extra_fields: Default::default(),
    }
}

fn nothing_found(_: &str) -> Result<ResolvedCitation, String> {
    Err("No record matches.".to_string())
}

/// The captain's three ways of naming a PDF: a path, `~/…`, `file://…`, with
/// the escapes a paste leaves; never a link. On Windows the path may also be
/// on a network share or in the `\\?\` form a canonical path takes: read as a
/// title, either left its PDF unaddable.
#[test]
fn a_pasted_line_names_a_local_pdf_only_when_it_is_a_path_to_one() {
    // A file URL names a drive on Windows, and a path from `/` elsewhere.
    #[cfg(windows)]
    let file_url = ("file:///C:/tmp/My%20Paper.pdf", "C:\\tmp\\My Paper.pdf");
    #[cfg(not(windows))]
    let file_url = ("file:///tmp/My%20Paper.pdf", "/tmp/My Paper.pdf");
    for (line, expected) in [
        (
            "/Users/leonardo/Downloads/Qwen-SVG-tech-report.pdf",
            "/Users/leonardo/Downloads/Qwen-SVG-tech-report.pdf",
        ),
        ("  '/tmp/My Paper.PDF' ", "/tmp/My Paper.PDF"),
        ("/tmp/My\\ Paper.pdf", "/tmp/My Paper.pdf"),
        file_url,
        ("C:\\Users\\lee\\My Paper.pdf", "C:\\Users\\lee\\My Paper.pdf"),
        ("\"D:/papers/a.PDF\"", "D:/papers/a.PDF"),
        ("\"\\\\fileserver\\lab\\My Paper.pdf\"", "\\\\fileserver\\lab\\My Paper.pdf"),
        (
            "\\\\?\\D:\\a\\_temp\\e2e-project\\offline-vector-report.pdf",
            "\\\\?\\D:\\a\\_temp\\e2e-project\\offline-vector-report.pdf",
        ),
    ] {
        assert_eq!(local_pdf_path(line), Some(PathBuf::from(expected)), "{line}");
    }
    // `~` is the home folder: `$HOME`, or the user's profile on Windows.
    let home = crate::host_paths::home_dir().unwrap();
    assert_eq!(local_pdf_path("~/Downloads/a.pdf"), Some(home.join("Downloads").join("a.pdf")));
    for line in [
        "https://example.com/a.pdf",
        "/tmp/notes.txt",
        "Downloads/a.pdf",
        "C:\\Users\\lee\\notes.txt",
        "\\\\fileserver\\lab\\notes.txt",
        "Attention is all you need",
        "https://github.com/QwenLM/Qwen-SVG/blob/main/a.pdf",
        "",
    ] {
        assert_eq!(local_pdf_path(line), None, "{line}");
    }
}

#[test]
fn a_pdf_prints_its_arxiv_number_doi_and_repository_on_the_first_page() {
    let page = "Foo\narXiv:2501.01234v2 [cs.CL] 3 Jan 2025\nhttps://doi.org/10.1145/3442188.3445922.\nCode: github.com/QwenLM/Qwen-SVG.";
    assert_eq!(printed_arxiv_id(page).as_deref(), Some("2501.01234v2"));
    assert_eq!(printed_arxiv_id("see arXiv:hep-th/9901001 for"), Some("hep-th/9901001".into()));
    assert_eq!(printed_arxiv_id("Published in 2501.01234 pages"), None);
    assert_eq!(printed_doi(page).as_deref(), Some("10.1145/3442188.3445922"));
    let repositories = printed_repositories(page);
    assert_eq!(repositories.len(), 1);
    assert_eq!(
        (repositories[0].owner.as_str(), repositories[0].name.as_str()),
        ("QwenLM", "Qwen-SVG")
    );
}

/// Formal verification rule: no field of an entry written from a PDF holds a
/// local path, a `file:` link or a home directory, whatever the PDF's own
/// title and author say. The titles and authors are the shapes a PDF's
/// information takes: plain, path-like, file-named, with the very folder
/// the file is in.
#[test]
fn an_entry_written_from_a_pdf_never_holds_a_local_path() {
    let path = Path::new("/Users/leonardo/Downloads/Qwen-SVG-tech-report.pdf");
    let titles = [
        "Qwen-SVG: Unified Generation",
        "/Users/leonardo/Downloads/Qwen-SVG-tech-report.pdf",
        "C:\\Users\\leonardo\\paper.pdf",
        "file:///Users/leonardo/Downloads/a.pdf",
        "~/Downloads/a.pdf",
        "Microsoft Word - draft.docx",
        "report.pdf",
        "Notes in /Users/leonardo/Documents",
        "",
    ];
    let authors =
        ["Ada Zhang; Bo Li", "Zhang, Ada", "/Users/leonardo", "leonardo", "C:\\Users\\leo"];
    let mut cases = 0;
    for title in titles {
        for author in authors {
            let title = clean_info(Some(title.to_string()))
                .unwrap_or_else(|| "Qwen-SVG-tech-report".into());
            let bibtex = own_bibtex(&title, clean_info(Some(author.to_string())).as_deref());
            assert_eq!(local_traces(&bibtex, path), None, "{bibtex}");
            cases += 1;
        }
    }
    assert_eq!(cases, titles.len() * authors.len());
    // The check is not vacuous: each way a path can get in is seen.
    for dirty in [
        "title = {/Users/leonardo/Downloads/a.pdf}",
        "note = {file:///x.pdf}",
        "title = {C:\\Users\\a}",
        "title = {at /Users/leonardo/Downloads/Qwen-SVG-tech-report.pdf}",
        "url = {~/Downloads/a.pdf}",
    ] {
        assert!(local_traces(dirty, path).is_some(), "{dirty}");
    }
    assert_eq!(local_traces("url = {https://github.com/home/x/blob/main/a.pdf}", path), None);
}

#[cfg(unix)]
const QWEN_TITLE: &str =
    "Qwen-SVG: Unified Vision-Language-Audio Generation via Pure Code Representation";

#[cfg(unix)]
fn qwen_pdf() -> Vec<u8> {
    pdf_lines(
        QWEN_TITLE,
        &[
            "Qwen-Image Team",
            "We present a technical report on generating SVG code from images and text.",
            "The homepage link is github.com/QwenLM/Qwen-SVG.",
            "Experiments cover three corpora of vector graphics and their captions.",
            "Results show the model writes valid SVG for most prompts we tried.",
            "This paragraph exists so the text layer is long enough to count.",
        ],
    )
}

#[cfg(unix)]
fn github_endpoints() -> Endpoints {
    let readme = format!(
        "# Qwen-SVG\n\n```bibtex\n@misc{{QwenSVG,\n  title = {{{QWEN_TITLE}}},\n  author = {{Zhang, Ada and Li, Bo}},\n  year = {{2026}},\n  month = dec\n}}\n```\n"
    );
    let base = serve_routes(vec![
        ("/repos/QwenLM/Qwen-SVG".into(), 200, br#"{"default_branch":"main"}"#.to_vec()),
        ("/repos/QwenLM/Qwen-SVG/readme".into(), 200, readme.into_bytes()),
    ]);
    Endpoints { github: base.clone(), api: base.clone(), raw: base.clone(), media: base }
}

/// The captain's example, a file in Downloads: found on its first page's
/// GitHub repository, cited as its README cites it, looked at without
/// writing anything, then added once.
#[cfg(unix)]
#[test]
fn a_pdf_naming_its_repository_is_cited_as_the_readme_cites_it() {
    let _lock = tool_lock();
    let project = TestProject::new("@misc{other, title={Keep me}}\n");
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
    let downloads = project.parent.join("Downloads");
    fs::create_dir_all(&downloads).unwrap();
    let file = downloads.join("Qwen-SVG-tech-report.pdf");
    fs::write(&file, qwen_pdf()).unwrap();
    let cancel = AtomicBool::new(false);

    let probe =
        inspect_with(&project.root, &file, &github_endpoints(), &nothing_found, &cancel).unwrap();
    assert_eq!(
        probe.found,
        LocalPdfFound::Github { repository: "QwenLM/Qwen-SVG".into(), origin: "README" }
    );
    assert_eq!(probe.title, QWEN_TITLE);
    assert_eq!(probe.year, "2026");
    assert_eq!(probe.file_name, "Qwen-SVG-tech-report.pdf");
    assert!(probe.existing_key.is_none() && !probe.local_only());
    // Looking writes nothing.
    assert_eq!(project.bibliography(), "@misc{other, title={Keep me}}\n");
    assert!(fs::read_dir(project.root.join(".research/papers"))
        .is_ok_and(|mut dir| dir.next().is_none()));

    let added =
        add_local_pdf(&project.root, &probe, HistoryMode::Record, &|_| {}, &cancel).unwrap();
    assert!(!added.already_imported);
    let key = added.citation_key.clone().unwrap();
    let bibliography = project.bibliography();
    let entry = project::parse_bibliography(&bibliography)
        .into_iter()
        .find(|entry| entry.key == key)
        .unwrap();
    assert_eq!(entry.title, QWEN_TITLE);
    assert_eq!(entry.url, None);
    assert_eq!(local_traces(&bibliography, &file), None, "{bibliography}");
    let kept = project.root.join(format!(".research/papers/{}/original.pdf", added.arxiv_id));
    assert_eq!(fs::read(kept).unwrap(), qwen_pdf());
    let row = list_papers(&project.root)
        .unwrap()
        .into_iter()
        .find(|paper| paper.citation_key.as_deref() == Some(&key))
        .unwrap();
    assert!(row.has_local_pdf && row.has_full_text && !row.local_only);

    // The same file again is already there; nothing is added.
    let again =
        inspect_with(&project.root, &file, &github_endpoints(), &nothing_found, &cancel).unwrap();
    assert!(again.same_file);
    assert_eq!(again.existing_key.as_deref(), Some(key.as_str()));
    let second =
        add_local_pdf(&project.root, &again, HistoryMode::Record, &|_| {}, &cancel).unwrap();
    assert!(second.already_imported);
    assert_eq!(second.citation_key.as_deref(), Some(key.as_str()));
    assert_eq!(project.bibliography(), bibliography);
}

/// Nothing public: the entry is the PDF's own, marked local only, and its
/// file name (not its folder) is the title when the PDF states none.
#[cfg(unix)]
#[test]
fn a_pdf_found_nowhere_is_written_from_itself_and_marked_local_only() {
    let _lock = tool_lock();
    let project = TestProject::new("");
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
    let folder = project.parent.join("Secret Folder");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("internal-notes.pdf");
    fs::write(
        &file,
        pdf_lines(
            "A Study Nobody Published Online",
            &["Body text of the study that is long enough to count as text. "; 8],
        ),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let unreachable = |_: &str| Err("Could not reach Crossref: timed out".to_string());
    let probe =
        inspect_with(&project.root, &file, &Endpoints::public(), &unreachable, &cancel).unwrap();
    assert!(probe.local_only());
    assert_eq!(probe.title, "A Study Nobody Published Online");
    assert!(probe.lookup_error.as_deref().is_some_and(|error| error.contains("timed out")));
    let added =
        add_local_pdf(&project.root, &probe, HistoryMode::Record, &|_| {}, &cancel).unwrap();
    let bibliography = project.bibliography();
    assert!(bibliography.contains("@misc"), "{bibliography}");
    assert!(bibliography.contains("A Study Nobody Published Online"));
    for local in ["Secret Folder", "internal-notes", "/Users", "file:"] {
        assert!(!bibliography.contains(local), "{bibliography}");
    }
    let row = list_papers(&project.root).unwrap().remove(0);
    assert_eq!(row.citation_key, added.citation_key);
    assert!(row.local_only && row.has_local_pdf && row.has_full_text);
}

/// A scan has no text layer: it is still kept as the paper's PDF, titled by
/// its name, and listed without full text.
#[cfg(unix)]
#[test]
fn a_scanned_pdf_is_kept_without_text_and_titled_by_its_file_name() {
    let _lock = tool_lock();
    let project = TestProject::new("");
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
    let file = project.parent.join("Scanned Report 1987.pdf");
    fs::write(&file, pdf_lines("", &["p. 1"])).unwrap();
    let cancel = AtomicBool::new(false);
    let probe =
        inspect_with(&project.root, &file, &Endpoints::public(), &nothing_found, &cancel).unwrap();
    assert!(probe.scanned && probe.local_only());
    assert_eq!(probe.title, "Scanned Report 1987");
    add_local_pdf(&project.root, &probe, HistoryMode::Record, &|_| {}, &cancel).unwrap();
    let row = list_papers(&project.root).unwrap().remove(0);
    assert_eq!(row.title, "Scanned Report 1987");
    assert!(row.has_local_pdf && !row.has_full_text && row.local_only);
}

/// Step 1: the arXiv number the PDF prints decides, and its official record
/// is cited; the writer's own PDF stays the paper's original.
#[cfg(unix)]
#[test]
fn a_printed_arxiv_number_cites_the_official_record_and_keeps_the_writers_pdf() {
    let _lock = tool_lock();
    let project = TestProject::new("");
    let file = project.parent.join("1706.03762v7.pdf");
    fs::write(&file, pdf_lines("Attention Is All You Need", &["arXiv:1706.03762v7 [cs.CL] 2 Aug 2023", "The dominant sequence transduction models are based on complex recurrent networks.", "They connect the encoder and decoder through an attention mechanism for translation.", "We propose a new simple network architecture based solely on attention.", "Experiments on two translation tasks show these models to be superior in quality."])).unwrap();
    let official = "@article{vaswani2017attention,\n  title = {Attention Is All You Need},\n  author = {Vaswani, Ashish and Shazeer, Noam},\n  year = {2017},\n  eprint = {1706.03762},\n  archivePrefix = {arXiv},\n  url = {https://arxiv.org/abs/1706.03762}\n}\n";
    let asked = std::sync::Mutex::new(Vec::new());
    let resolve = |query: &str| {
        asked.lock().unwrap().push(query.to_string());
        Ok(record(official))
    };
    let cancel = AtomicBool::new(false);
    let probe =
        inspect_with(&project.root, &file, &Endpoints::public(), &resolve, &cancel).unwrap();
    assert_eq!(probe.found, LocalPdfFound::Arxiv("1706.03762v7".into()));
    assert_eq!(asked.lock().unwrap().as_slice(), ["https://arxiv.org/abs/1706.03762"]);
    assert_eq!(probe.year, "2017");
    let added =
        add_local_pdf(&project.root, &probe, HistoryMode::Record, &|_| {}, &cancel).unwrap();
    let row = list_papers(&project.root).unwrap().remove(0);
    assert_eq!(row.citation_key, added.citation_key);
    assert!(row.has_local_pdf && !row.local_only);
    // A second, different file of the same paper joins the entry.
    let other = project.parent.join("copy.pdf");
    let mut bytes = fs::read(&file).unwrap();
    bytes.extend_from_slice(b"\n%padding\n");
    fs::write(&other, bytes).unwrap();
    let again =
        inspect_with(&project.root, &other, &Endpoints::public(), &resolve, &cancel).unwrap();
    assert!(!again.same_file);
    assert_eq!(again.existing_key, added.citation_key);
}

#[cfg(unix)]
#[test]
fn several_title_matches_wait_for_a_choice_and_the_chosen_record_is_cited() {
    let _lock = tool_lock();
    let project = TestProject::new("");
    let file = project.parent.join("x.pdf");
    fs::write(
        &file,
        pdf_lines(
            "Same Title Different Works Entirely",
            &["Body text of the study that is long enough to count as text. "; 8],
        ),
    )
    .unwrap();
    let one = "@article{a2020same,\n  title = {Same Title Different Works Entirely},\n  author = {Alpha, A},\n  year = {2020},\n  doi = {10.1000/one}\n}\n";
    let two = "@article{b2021same,\n  title = {Same Title Different Works Entirely},\n  author = {Beta, B},\n  year = {2021},\n  doi = {10.1000/two}\n}\n";
    let resolve = |_: &str| {
        let mut several = record(one);
        several.candidates = vec![record(one), record(two)];
        Ok(several)
    };
    let cancel = AtomicBool::new(false);
    let probe =
        inspect_with(&project.root, &file, &Endpoints::public(), &resolve, &cancel).unwrap();
    assert_eq!(probe.found, LocalPdfFound::Title);
    assert_eq!(probe.candidates.len(), 2);
    assert!(add_local_pdf(&project.root, &probe, HistoryMode::Record, &|_| {}, &cancel).is_err());
    let chosen = probe.choosing(&probe.candidates[1]);
    let added =
        add_local_pdf(&project.root, &chosen, HistoryMode::Record, &|_| {}, &cancel).unwrap();
    assert!(project.bibliography().contains("Beta"));
    assert!(!project.bibliography().contains("Alpha"));
    assert!(added.citation_key.is_some());
}

#[test]
fn only_a_readable_pdf_within_the_limit_is_looked_at() {
    let project = TestProject::new("");
    let cancel = AtomicBool::new(false);
    let look = |file: &Path| {
        inspect_with(&project.root, file, &Endpoints::public(), &nothing_found, &cancel)
    };
    assert!(look(&project.parent.join("gone.pdf")).unwrap_err().contains("not on this Mac"));
    let notes = project.parent.join("notes.txt");
    fs::write(&notes, "text").unwrap();
    assert!(look(&notes).unwrap_err().starts_with("Not a PDF"));
    let fake = project.parent.join("fake.pdf");
    fs::write(&fake, "<html>").unwrap();
    assert!(look(&fake).unwrap_err().starts_with("Not a PDF"));
}
