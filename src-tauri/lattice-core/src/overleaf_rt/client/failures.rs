//! Why each project's newest realtime connect failed, kept until one
//! succeeds, so an upload that needs what the join would have said can name
//! the cause instead of a vague "still preparing", and written to the log,
//! where a bug report otherwise shows only that later sync error.

use super::lock;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn failures() -> &'static Mutex<HashMap<String, String>> {
    static FAILURES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    FAILURES.get_or_init(Default::default)
}

/// The reason the last realtime connect of `project_id` failed, if it did.
pub fn last_connect_failure(project_id: &str) -> Option<String> {
    lock(failures()).get(project_id.trim()).cloned()
}

/// Keep how the newest connect of `project_id` (trimmed) ended: its failure's
/// reason, or nothing once one succeeds. Each new reason is logged, and the
/// first success after a failure.
pub(super) fn record(project_id: String, failure: Option<&String>) {
    let mut failures = lock(failures());
    match failure {
        None => {
            if failures.remove(&project_id).is_some() {
                log::info!(target: "lattice::overleaf", "Overleaf's live connection is up again");
            }
        }
        Some(reason) => {
            // Once per new reason: the channel joins again every half minute
            // while the cause lasts (a certificate the websocket rejects, a
            // proxy), and the same line each time would fill the log.
            if failures.get(&project_id) != Some(reason) {
                log::warn!(target: "lattice::overleaf", "Overleaf's live connection failed: {reason}");
            }
            failures.insert(project_id, reason.clone());
        }
    }
}
