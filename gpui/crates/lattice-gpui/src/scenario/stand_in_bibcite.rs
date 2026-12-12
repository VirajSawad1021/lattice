//! This binary answering as bibcite, for the e2e steps that add a paper
//! whose BibTeX is supplied (a repository's citation of a PDF).
//!
//! Lattice validates a supplied entry with bibcite before merging it
//! (`merge_supplied_bibtex` in lattice-core), and runs bibcite through the
//! app-managed uvx, which a scripted run's scratch HOME does not have (and
//! which would fetch bibcite from PyPI mid-step if it did). Lattice runs
//! whatever `LATTICE_BIBCITE_BIN` names instead, so `serve` points that at this
//! binary, and `serve_if_requested` (from `main`, before anything starts GPUI)
//! answers as bibcite. A supplied entry makes two calls: the add that
//! validates it, answered as bibcite does (the entry appended to the
//! bibliography it names and a JSON report on stdout), and then the citation
//! check's lookup of its title (`get`), refused, which leaves that check
//! incomplete and the entry written as the repository gives it.
//! A script cannot stand in on Windows: std refuses to pass the entry's
//! newlines to a `.cmd` file, while an `.exe` takes them.

use std::{ffi::OsString, fs::OpenOptions, io::Write as _, path::Path};

/// Set while the e2e wants this binary to answer as bibcite. The arguments
/// alone are not enough: a project folder named `add` opens like any other.
const ENV: &str = "LATTICE_E2E_BIBCITE_STAND_IN";
const BIN: &str = "LATTICE_BIBCITE_BIN";

/// While held, Lattice's bibcite calls reach this binary; dropping it puts
/// back what the run started with, so a step that stops early cannot leave
/// the stand-in answering the steps after it.
pub(in crate::scenario) struct Serving {
    previous: Option<OsString>,
}

pub(in crate::scenario) fn serve() -> std::io::Result<Serving> {
    let exe = std::env::current_exe()?;
    let previous = std::env::var_os(BIN);
    // SAFETY: the scenario's own process; bibcite is started from these
    // variables only when a paper is added, after they are set.
    unsafe {
        std::env::set_var(BIN, exe);
        std::env::set_var(ENV, "1");
    }
    Ok(Serving { previous })
}

impl Drop for Serving {
    fn drop(&mut self) {
        // SAFETY: as in `serve`.
        unsafe {
            std::env::remove_var(ENV);
            match self.previous.take() {
                Some(previous) => std::env::set_var(BIN, previous),
                None => std::env::remove_var(BIN),
            }
        }
    }
}

/// Answer as bibcite when started as the e2e's stand-in; true when this
/// process did, and has nothing more to do.
///
/// Every call is answered here, refused or not. A call that went on to start
/// the app would open a second Lattice window and hold its caller until
/// bibcite's 60-second timeout, past the step's wait for the paper to land.
pub fn serve_if_requested() -> bool {
    if std::env::var_os(ENV).is_none() {
        return false;
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let text = |index: usize| args.get(index).and_then(|arg| arg.to_str());
    // The only call it answers. Any other (the check's `get`, a resolver's
    // `add --no-tidy PATH QUERY`) needs the real tool and its providers, so
    // it fails.
    let answered = match (text(0), text(1), args.get(2), text(3), text(4), args.len()) {
        (Some("add"), Some("--no-tidy"), Some(path), Some("--bibtex"), Some(raw), 5) => {
            add(Path::new(path), raw)
        }
        _ => Err(
            "the e2e's bibcite stand-in answers only `add --no-tidy PATH --bibtex ENTRY`".into(),
        ),
    };
    match answered {
        Ok(report) => println!("{report}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
    true
}

fn add(path: &Path, raw: &str) -> Result<String, String> {
    let key = raw
        .split_once(['{', '('])
        .and_then(|(_, rest)| rest.split_once(','))
        .map(|(key, _)| key.trim())
        .filter(|key| !key.is_empty())
        .ok_or_else(|| format!("not a BibTeX entry: {raw}"))?;
    let mut bibliography = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    writeln!(bibliography, "{}", raw.trim()).map_err(|error| error.to_string())?;
    Ok(serde_json::json!({ "action": "added", "key": key }).to_string())
}
