//! The bibtex-tidy that ships with Lattice's JavaScript runtime, run on the
//! text of the entries Lattice is about to write.

use crate::commands::{bibcite_output_cancellable, with_child_path};
use std::fs;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Replaces the bundled launcher; tests and a developer's checkout point it
/// at their own copy.
pub const OVERRIDE_ENV: &str = "LATTICE_BIBTEX_TIDY_BIN";

/// Why the result must not be used: the runtime is not there, or tidy failed.
/// Callers write the entry as it is, which is what Lattice wrote before.
#[derive(Debug, PartialEq)]
pub struct TidyUnavailable(pub String);

/// `text` through `bibtex-tidy` with the fixed flags and the `omit` fields
/// removed. The flags: braces round every value, a comma after the last
/// field, no empty fields, no braces round a whole `{Title}`, and the tool's
/// default field order. Never `--generate-keys`: Lattice owns the key.
pub fn tidy(text: &str, omit: &[String]) -> Result<String, TidyUnavailable> {
    let unavailable = |reason: String| TidyUnavailable(reason);
    let scratch = std::env::temp_dir().join(format!("lattice-tidy-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&scratch).map_err(|error| unavailable(error.to_string()))?;
    let input = scratch.join("entries.bib");
    let result = (|| {
        fs::write(&input, text).map_err(|error| unavailable(error.to_string()))?;
        let program = std::env::var_os(OVERRIDE_ENV)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "bibtex-tidy".into());
        let mut command = with_child_path(Command::new(program));
        let output_path = scratch.join("tidied.bib");
        command.arg(&input).arg("--output").arg(&output_path).args([
            "--curly",
            "--trailing-commas",
            "--remove-empty-fields",
            "--strip-enclosing-braces",
            "--sort-fields",
            "--no-backup",
            "--quiet",
        ]);
        if !omit.is_empty() {
            command.arg(format!("--omit={}", omit.join(",")));
        }
        let output = bibcite_output_cancellable(
            &mut command,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        )
        .map_err(unavailable)?;
        if !output.status.success() {
            return Err(unavailable(String::from_utf8_lossy(&output.stderr).trim().to_string()));
        }
        let tidied =
            fs::read_to_string(&output_path).map_err(|error| unavailable(error.to_string()))?;
        if tidied.trim().is_empty() {
            return Err(unavailable("bibtex-tidy returned nothing".into()));
        }
        Ok(tidied)
    })();
    let _ = fs::remove_dir_all(&scratch);
    result
}
