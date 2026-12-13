//! The app's own warnings and errors in its log, as the Tauri app routes its
//! page's uncaught errors and `console.error`/`console.warn` there
//! (`src/telemetry/global-error-capture.ts`): every `log::error!`, and the
//! `log::warn!` of Lattice's own crates, reach Settings › Logs and the log
//! file, not only stderr. A worker thread's panic arrives the same way, from
//! the panic hook (`crate::crash`).
//!
//! A record can be logged on any thread, and the log is the main thread's,
//! so records wait in a channel the main thread drains. A record the
//! drain itself causes (the log logging) is dropped instead of looping, and
//! one logged again updates its entry rather than adding a copy, so a
//! warning in a loop is one entry. A notice's record goes to stderr only
//! ([`stderr_only`]): the notice adds its own entry, under its source.

use std::{
    cell::Cell,
    sync::{LazyLock, Mutex},
};

use futures::{
    StreamExt as _,
    channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
};
use gpui::App;
use lattice_i18n::t;

use super::{Level, NewEntry};

/// One record on its way to the log.
#[derive(Debug, PartialEq)]
pub struct Captured {
    pub level: Level,
    pub target: String,
    pub message: String,
}

type Channel = (
    UnboundedSender<Captured>,
    Mutex<Option<UnboundedReceiver<Captured>>>,
);

static CHANNEL: LazyLock<Channel> = LazyLock::new(|| {
    let (sender, receiver) = unbounded();
    (sender, Mutex::new(Some(receiver)))
});

thread_local! {
    /// Set while records go to stderr only ([`stderr_only`]).
    static STDERR_ONLY: Cell<bool> = const { Cell::new(false) };
}

/// The longest title an entry takes from a record's first line.
const TITLE_CHARS: usize = 120;

/// Where a scripted run's harness (`crate::scenario`) logs from.
const HARNESS: &str = concat!(env!("CARGO_CRATE_NAME"), "::scenario");

/// Whether a record at `level` from `target` goes to the app's log: every
/// error, and the warnings of Lattice's own crates. The editor's and GPUI's
/// warnings are about Zed's own setup (a keymap entry naming an action this
/// app leaves out) and would bury the app's.
///
/// A scripted run's harness reports about the run (a shot not taken, the app
/// activated outside a foreground section) on stderr only. In the app's log
/// such a record, drained after the step's own entry, became the newest
/// entry the step then read: a batch move's check read the input lock's
/// warning instead of the move's notice in hosted macOS runs.
pub fn wanted(level: log::Level, target: &str) -> bool {
    let harness = target
        .strip_prefix(HARNESS)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with("::"));
    if harness {
        return false;
    }
    match level {
        log::Level::Error => true,
        log::Level::Warn => target.starts_with("lattice") || target.starts_with("trellis"),
        _ => false,
    }
}

/// Hand a record to the log, from any thread.
pub fn capture(record: &log::Record) {
    if !wanted(record.level(), record.target()) || STDERR_ONLY.with(Cell::get) {
        return;
    }
    let level = match record.level() {
        log::Level::Error => Level::Error,
        _ => Level::Warning,
    };
    CHANNEL
        .0
        .unbounded_send(Captured {
            level,
            target: record.target().to_string(),
            message: record.args().to_string(),
        })
        .ok();
}

/// Run `f` with the records it logs on this thread going to stderr only,
/// not to the app's log: for a caller that adds its own entry for what it
/// logs (a notice), and for the drain, whose own records would come back to
/// it.
pub fn stderr_only(f: impl FnOnce()) {
    let outer = STDERR_ONLY.with(|flag| flag.replace(true));
    f();
    STDERR_ONLY.with(|flag| flag.set(outer));
}

/// The entry a record makes: its first line as the title (clipped), the
/// whole record and where it came from as the detail.
pub fn entry(captured: &Captured) -> NewEntry {
    let first = captured.message.lines().next().unwrap_or_default().trim();
    let mut title: String = first.chars().take(TITLE_CHARS).collect();
    if first.chars().count() > TITLE_CHARS {
        title.push('…');
    }
    if title.is_empty() {
        title = t!("Unexpected error").to_string();
    }
    NewEntry {
        level: captured.level,
        source: t!("App").to_string(),
        title,
        detail: format!("{}\n{}", captured.message.trim(), captured.target),
        context: None,
    }
}

/// Start draining the records into the app's log; the ones logged before
/// it were kept.
pub fn install(cx: &mut App) {
    let Some(mut receiver) = CHANNEL
        .1
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
    else {
        return;
    };
    cx.spawn(async move |cx| {
        while let Some(captured) = receiver.next().await {
            cx.update(|cx| {
                let key = format!("captured:{}:{}", captured.target, captured.message);
                let log = super::global(cx);
                // A repeat updates its entry, moved to the front, as the
                // Tauri app collapses repeats by source and title.
                stderr_only(|| {
                    log.update(cx, |log, cx| {
                        log.add(entry(&captured), Some(&key), true, cx);
                    });
                });
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_and_lattices_warnings_are_captured() {
        assert!(wanted(log::Level::Error, "editor"));
        assert!(wanted(log::Level::Warn, "lattice_gpui::shell"));
        assert!(wanted(log::Level::Warn, "lattice::panic"));
        assert!(!wanted(log::Level::Warn, "gpui::keymap"));
        assert!(!wanted(log::Level::Info, "lattice_gpui"));
    }

    /// The input lock's warning as a hosted macOS run logged it, which a
    /// batch move's check then read as the move's notice.
    #[test]
    fn the_scenario_harness_stays_out_of_the_log() {
        assert!(!wanted(
            log::Level::Warn,
            "lattice_gpui::scenario::input_lock"
        ));
        assert!(!wanted(log::Level::Error, "lattice_gpui::scenario"));
        assert!(wanted(log::Level::Warn, "lattice_gpui::scenarios"));
    }

    #[test]
    fn an_entry_takes_its_title_from_the_first_line() {
        let captured = Captured {
            level: Level::Error,
            target: "lattice_gpui::shell".into(),
            message: "could not open the window\ncaused by: nope".into(),
        };
        let entry = entry(&captured);
        assert_eq!(entry.title, "could not open the window");
        assert_eq!(entry.source, "App");
        assert!(entry.detail.ends_with("lattice_gpui::shell"));
        let long = Captured {
            message: "x".repeat(200),
            ..captured
        };
        assert_eq!(super::entry(&long).title.chars().count(), TITLE_CHARS + 1);
    }
}
