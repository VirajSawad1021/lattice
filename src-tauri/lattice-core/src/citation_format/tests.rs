use super::*;
use std::cell::RefCell;
#[cfg(unix)]
use std::sync::{Mutex, MutexGuard, PoisonError};

thread_local! {
    /// A test's own setting for the code that reads the writer's.
    pub(super) static TEST_FORMAT: RefCell<Option<CitationFormat>> = const { RefCell::new(None) };
}

/// Runs `body` as if the writer had chosen `format`.
pub(crate) fn with_format<T>(format: CitationFormat, body: impl FnOnce() -> T) -> T {
    TEST_FORMAT.with(|slot| *slot.borrow_mut() = Some(format));
    let result = body();
    TEST_FORMAT.with(|slot| *slot.borrow_mut() = None);
    result
}

/// The tool override is a process-wide variable.
#[cfg(unix)]
static TOOL: Mutex<()> = Mutex::new(());

const T5: &str = "@article{raffel2019exploring,\n  archiveprefix = {arXiv},\n  author = {Colin Raffel and Noam Shazeer and Peter J. Liu},\n  eprint = {1910.10683},\n  journal = {Journal of Machine Learning Research (JMLR)},\n  pages = {140:1--140:67},\n  title = {Exploring the Limits of Transfer Learning},\n  url = {https://arxiv.org/abs/1910.10683},\n  volume = {21},\n  year = {2020},\n}";

#[cfg(unix)]
fn lock() -> MutexGuard<'static, ()> {
    TOOL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A stand-in for bibtex-tidy that honours `--output` and `--omit` the way
/// the real one does, so the flags Lattice passes are what is under test.
#[cfg(unix)]
struct FakeTidy {
    dir: std::path::PathBuf,
    _guard: MutexGuard<'static, ()>,
}

#[cfg(unix)]
impl FakeTidy {
    fn new(script_body: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let guard = lock();
        let dir = std::env::temp_dir().join(format!("fake-tidy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("bibtex-tidy");
        std::fs::write(&tool, format!("#!/bin/sh\n{script_body}\n")).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var(tidy::OVERRIDE_ENV, &tool);
        Self { dir, _guard: guard }
    }
}

#[cfg(unix)]
impl Drop for FakeTidy {
    fn drop(&mut self) {
        std::env::remove_var(tidy::OVERRIDE_ENV);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Copies the input to `--output`, dropping every field `--omit` names, and
/// records its arguments beside the output.
#[cfg(unix)]
const OMIT_SCRIPT: &str = r#"in="$1"; out=""; omit=""
for a in "$@"; do
  case "$prev" in --output) out="$a";; esac
  case "$a" in --omit=*) omit="${a#--omit=}";; esac
  prev="$a"
done
echo "$@" > "$(dirname "$out")/args"
cp "$in" "$out"
for f in $(echo "$omit" | tr ',' ' '); do sed -i.bak "/^ *$f *=/d" "$out"; done
"#;

#[test]
fn presets_say_which_fields_go() {
    let omitted = |preset, custom: &[&str]| {
        CitationFormat {
            preset,
            custom_fields: custom.iter().map(|f| f.to_string()).collect(),
            name_order: NameOrder::LastFirst,
        }
        .omitted_fields()
    };
    assert!(omitted(FieldPreset::Full, &[]).is_empty());
    assert_eq!(
        omitted(FieldPreset::Common, &[]),
        ["url", "eprint", "archiveprefix", "primaryclass"]
    );
    assert!(omitted(FieldPreset::Minimal, &[]).contains(&"doi".to_string()));
    // The captain's default custom list keeps url and the arXiv fields.
    assert_eq!(
        omitted(FieldPreset::Custom, &["volume", "number", "pages", "doi", "url", "arxiv"]),
        ["publisher", "editor", "series", "address", "month", "note"]
    );
}

#[test]
fn names_follow_the_order_and_nothing_else_changes() {
    let entry = apply_names(T5, NameOrder::LastFirst);
    assert!(entry.contains("author = {Raffel, Colin and Shazeer, Noam and Liu, Peter J.}"));
    assert_eq!(
        entry.replace(
            "Raffel, Colin and Shazeer, Noam and Liu, Peter J.",
            "Colin Raffel and Noam Shazeer and Peter J. Liu"
        ),
        T5
    );
    assert_eq!(apply_names(T5, NameOrder::AsWritten), T5);
}

#[test]
fn a_new_key_says_the_year_written_and_an_existing_one_never_moves() {
    // LATT-610: the entry arrived as a 2019 preprint and was published in 2020.
    assert!(with_year_in_key(T5).starts_with("@article{raffel2020exploring,"));
    let current = T5.replace("year = {2020}", "year = {2019}");
    assert_eq!(with_year_in_key(&current), current);
    assert_eq!(with_year_in_key("@misc{website, year = {2020}}"), "@misc{website, year = {2020}}");
}

#[cfg(unix)]
#[test]
fn an_entry_is_laid_out_by_the_tool_with_the_setting_and_its_arxiv_id_kept() {
    let tool = FakeTidy::new(OMIT_SCRIPT);
    let format = CitationFormat::default();
    // A published entry loses url and the arXiv fields under the Common preset.
    let published = T5.replace("journal =", "doi = {10.5555/x},\n  journal =");
    let written = format_entry(&published, &format_with(FieldPreset::Common), true);
    assert!(written.starts_with("@article{raffel2020exploring,"), "{written}");
    assert!(written.contains("Raffel, Colin"));
    assert!(written.contains("volume") && written.contains("pages") && written.contains("doi"));
    assert!(!written.contains("url") && !written.contains("eprint"), "{written}");
    // The same fields on a preprint keep the arXiv id: it has no venue.
    let preprint = "@article{a2020b,\n  author = {Ann Able},\n  title = {T},\n  year = {2020},\n  eprint = {1910.10683},\n  archiveprefix = {arXiv},\n  url = {https://arxiv.org/abs/1910.10683},\n}";
    let kept = format_entry(preprint, &format, true);
    assert!(kept.contains("eprint") && kept.contains("archiveprefix"), "{kept}");
    assert!(
        !kept.contains("url"),
        "Common drops url even from a preprint: the eprint says where it is"
    );
    drop(tool);
}

#[cfg(unix)]
fn format_with(preset: FieldPreset) -> CitationFormat {
    CitationFormat { preset, ..CitationFormat::default() }
}

#[cfg(unix)]
#[test]
fn a_missing_or_failing_tool_leaves_the_entry_named_but_otherwise_as_it_was() {
    let _tool = FakeTidy::new("echo broken >&2; exit 3");
    let written = format_entry(T5, &CitationFormat::default(), false);
    assert_eq!(written, apply_names(T5, NameOrder::LastFirst));
}

#[cfg(unix)]
#[test]
fn a_tool_that_changes_the_key_is_not_used() {
    let _tool = FakeTidy::new(
        r#"for a in "$@"; do case "$prev" in --output) out="$a";; esac; prev="$a"; done
sed 's/raffel2020exploring/other/' "$1" > "$out""#,
    );
    let entry = T5.replace("raffel2019exploring", "raffel2020exploring");
    assert_eq!(
        format_entry(&entry, &CitationFormat::default(), false),
        apply_names(&entry, NameOrder::LastFirst)
    );
}

#[test]
fn settings_survive_a_round_trip_and_a_damaged_file_gives_the_default() {
    let dir = std::env::temp_dir().join(format!("citation-format-{}", uuid::Uuid::new_v4()));
    let path = dir.join("citation-format.json");
    let chosen = CitationFormat {
        preset: FieldPreset::Custom,
        custom_fields: vec!["pages".into()],
        name_order: NameOrder::FirstLast,
    };
    save_to(&path, &chosen).unwrap();
    assert_eq!(load_from(&path), Some(chosen));
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(load_from(&path), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn only_the_entry_just_written_is_laid_out_and_the_rest_of_the_file_is_untouched() {
    // LATT-610: whole-file tidying (#708) stripped co-authors' volume and pages.
    let _tool = FakeTidy::new(OMIT_SCRIPT);
    let others = "@book{mine,\n  title = {Mine},\n  author = {Ann Able},\n  url = {https://example.org},\n  year = {1999},\n}";
    let file =
        format!("{others}\n\n{}\n", T5.replace("journal =", "doi = {10.5555/x},\n  journal ="));
    let (written, key) = with_format(format_with(FieldPreset::Common), || {
        format_added(&file, "raffel2019exploring")
    });
    assert_eq!(key, "raffel2020exploring");
    assert!(written.starts_with(others), "an existing entry must stay byte for byte");
    assert!(
        written.contains("@article{raffel2020exploring,")
            && !written[others.len()..].contains("url")
    );
    // Replaying the same text on an entry that was already there changes nothing but layout.
    let fixed = with_format(format_with(FieldPreset::Common), || {
        format_written(&written, &["raffel2020exploring"])
    });
    assert!(fixed.starts_with(others));
}

/// Run with `LATTICE_BIBTEX_TIDY_BIN` pointing at a real bibtex-tidy 1.16.1:
/// the stand-in scripts above prove the plumbing, this proves the tool's own
/// layout and that it leaves a `@string` reference alone under `--curly`.
#[cfg(unix)]
#[test]
#[ignore = "needs a real bibtex-tidy; set LATTICE_BIBTEX_TIDY_BIN"]
fn the_real_bibtex_tidy_lays_out_an_entry_and_keeps_string_references() {
    let published = T5.replace("journal =", "doi = {10.5555/x},\n  journal =");
    let written = with_format(format_with(FieldPreset::Common), || {
        format_entry(&published, &format_with(FieldPreset::Common), true)
    });
    println!("{written}");
    assert!(written.starts_with("@article{raffel2020exploring,"));
    assert!(written.contains("{Raffel, Colin and Shazeer, Noam"), "{written}");
    assert!(!written.contains("url") && !written.contains("eprint"), "{written}");
    let referenced = "@article{k2020x,\n  author = {Ann Able},\n  title = {T},\n  journal = jmlr,\n  year = 2020,\n  eprint = {1910.10683},\n  archiveprefix = {arXiv},\n}";
    let kept = format_entry(referenced, &CitationFormat::default(), false);
    println!("{kept}");
    assert!(kept.contains("= jmlr,"), "{kept}");
    let preprint = "@misc{k2019y,\n  author = {Ann Able},\n  title = {T},\n  year = {2019},\n  journal = {arXiv preprint arXiv:1910.10683},\n  eprint = {1910.10683},\n  archiveprefix = {arXiv},\n}";
    let kept = format_entry(preprint, &CitationFormat::default(), false);
    println!("{kept}");
    assert!(
        kept.contains("eprint") && kept.contains("archiveprefix"),
        "a preprint keeps its arXiv id: {kept}"
    );
}
