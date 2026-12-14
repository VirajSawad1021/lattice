//! A check's finding as lattice-core's `AuditResult` serializes it and the
//! saved report keeps it (`AuditResult` in `bibliography-audit.tsx`), and
//! how a group's Semantic Scholar batch fills it in.

use lattice_core::{citation_audit, citation_health::CitationHealth};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Source {
    pub source: String,
    pub outcome: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub bibtex: String,
    #[serde(default)]
    pub changes: Vec<Change>,
    #[serde(default)]
    pub reasons: Vec<String>,
}

/// A check's finding, as lattice-core's `AuditResult` serializes it (and the
/// saved report keeps it).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub status: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    pub before: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default)]
    pub changes: Vec<Change>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<Candidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<CitationHealth>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disagreements: Vec<String>,
}

impl Finding {
    pub(crate) fn from_core(result: &impl Serialize) -> Option<Self> {
        let mut finding: Finding =
            serde_json::from_value(serde_json::to_value(result).ok()?).ok()?;
        finding.checked_at = Some(chrono_now());
        Some(finding)
    }

    pub(super) fn failed(message: String, before: &str) -> Self {
        Finding {
            status: "unavailable".into(),
            message,
            checked_at: Some(chrono_now()),
            before: before.to_string(),
            ..Default::default()
        }
    }

    /// A publisher's notice (a retraction, an expression of concern) on the
    /// work itself.
    pub fn has_notice(&self) -> bool {
        self.health
            .as_ref()
            .is_some_and(|health| !matches!(health.kind.as_str(), "unknown" | "unavailable"))
    }
}

impl Finding {
    /// Whether `self` puts the same question to the writer as `earlier` did:
    /// the same unverified candidate, or the same publisher's notice. Only
    /// then does a re-check leave Keep mine standing.
    pub fn asks_what_was_kept(&self, earlier: &Finding) -> bool {
        match (&self.candidate, &earlier.candidate) {
            (Some(now), Some(then)) => now.bibtex == then.bibtex,
            (None, None) => {
                self.has_notice()
                    && earlier.has_notice()
                    && self.health.as_ref().map(|h| &h.kind)
                        == earlier.health.as_ref().map(|h| &h.kind)
            }
            _ => false,
        }
    }
}

/// A Semantic Scholar batch's answers, over the group's own checks, and
/// whether it failed, which the group's later checks and the rest of the
/// run are told.
pub(super) fn take_batch(
    batch: Result<citation_audit::BatchAudit, String>,
    answered: &mut [Option<Finding>],
    recorded: &mut [bool],
    s2_failure: &mut Option<String>,
    s2_status: &mut Option<String>,
) {
    match batch {
        Ok(batch) if batch.results.len() == answered.len() => {
            for ((slot, seen), result) in answered.iter_mut().zip(recorded).zip(&batch.results) {
                // A reference already answered by its own check keeps that
                // answer: a batch that arrives late is not newer than it.
                // Only a check that could not answer at all gives way.
                if slot.as_ref().is_none_or(|own| own.status == "unavailable")
                    && let Some(finding) = result.as_ref().and_then(Finding::from_core)
                {
                    *slot = Some(finding);
                    *seen = false;
                }
            }
            *s2_failure = batch.s2_failure;
            *s2_status = Some(s2_failure.clone().unwrap_or_else(|| "checked".into()));
        }
        _ => {
            *s2_failure = Some("unavailable".into());
            *s2_status = s2_failure.clone();
        }
    }
}

fn chrono_now() -> String {
    // Seconds since the epoch, as the report only orders and shows dates.
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!("{seconds}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_candidate(bibtex: &str) -> Finding {
        Finding {
            status: "checked".into(),
            candidate: Some(Candidate {
                bibtex: bibtex.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_recheck_keeps_mine_only_over_the_same_candidate() {
        // LATT-610: every re-check used to clear Keep mine.
        let then = with_candidate("@article{a, title={One}}");
        assert!(with_candidate("@article{a, title={One}}").asks_what_was_kept(&then));
        assert!(!with_candidate("@article{a, title={Two}}").asks_what_was_kept(&then));
        assert!(!Finding::default().asks_what_was_kept(&then));
    }
}
