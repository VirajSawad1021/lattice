//! Lattice's LaTeX writing flow on GPUI, in Lattice's look: a project folder
//! in a file tree, Zed's editor with LaTeX highlighting and search, a PDFium
//! preview, latexmk builds with diagnostics, all in GPUI Kit's dockable
//! panels drawn as the Tauri app draws its own.
//!
//! Usage: `lattice-gpui [PROJECT_DIR | FILE]` (a file opens in the project it
//! belongs to, as double-clicking a `.tex` file in Finder does); scripted runs (`e2e` on macOS,
//! Windows and Linux, the measurements on macOS):
//! `lattice-gpui PROJECT_DIR --scenario e2e|perf|ime --out RESULT.json`.

mod agent;
mod agent_panels;
mod annotations;
mod app;
mod app_log;
mod asset_preview;
mod assets;
mod browser_panel;
mod build;
mod build_panel;
mod card_previews;
mod confirm;
mod crash;
mod editor_panel;
mod editor_status;
mod empty_slot;
mod file_tree;
mod first_pages;
mod flavor;
mod floats;
mod gallery;
mod get_started;
mod help;
mod history;
mod host_errors;
mod html_preview;
mod insert;
mod interface;
mod interface_zoom;
mod live_preview;
/// Lattice's workspace tools: the registry the Agent's panel calls for its
/// interface and panel tools, and the local socket (a named pipe on Windows)
/// native CLIs reach all of them through (`mcp.rs`).
mod mcp;
mod moved_paths;
#[cfg(target_os = "macos")]
mod native;
#[cfg(target_os = "windows")]
#[path = "native_windows.rs"]
mod native;
#[cfg(target_os = "linux")]
#[path = "native_linux.rs"]
mod native;
mod notices;
mod open_request;
mod opener;
mod outline;
mod overleaf;
mod paint_probe;
mod panels;
mod papers;
mod pdf;
mod plugin_panel;
mod plugins;
mod project;
mod python_help;
mod recents;
mod research_art;
mod run_file;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
// Many e2e modules run on macOS only (`#![cfg(target_os = "macos")]`, see
// `scenario/e2e/registry.rs`), so elsewhere the scenario hooks, mocks and
// re-exports only they call are unused here.
#[cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]
mod scenario;
mod screen_color;
mod search;
mod settings;
mod shell;
mod sounds;
mod status_counters;
mod structured;
mod submission;
mod terminal;
mod titlebar;
mod typst;
mod updater;
mod welcome;
mod window_material;
mod window_place;

use futures::StreamExt as _;

fn main() {
    // The Agent's sidecar runs this binary as its helpers, as it runs the
    // Tauri app's (`src-tauri/src/lib.rs`): Lattice's own `ps` inside the
    // bibliography sandbox (only macOS has one, so only there), and the
    // literature, research-environment and model-endpoint commands. Each
    // serves its request and exits before anything starts GPUI or AppKit.
    #[cfg(target_os = "macos")]
    lattice_core::process_inspector::run_if_requested();
    if lattice_core::agent_literature::run_cli()
        || lattice_core::research_env::run_cli()
        || lattice_core::model_endpoint::run_cli()
    {
        return;
    }
    // The e2e's stand-in for bibcite (`scenario/stand_in_bibcite.rs`), which
    // a scenario run starts as a child of itself.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if scenario::stand_in_bibcite::serve_if_requested() {
        return;
    }
    init_logging();
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    let (root, scenario) = scenario::parse_args();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let root = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    let scripted = scenario.is_some();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let scripted = false;
    lattice_webview::ime_trace::set_enabled(flavor::traces_input_method(
        flavor::current(),
        scripted,
    ));
    // From here a panic is logged and the open edits are written before
    // the app ends (`crash.rs`).
    crash::install(shell::workspaces::state_dir(scripted));

    // The secrets the app itself saves in a scenario run (`keyring` entries)
    // go to an in-memory store (`lattice-core`'s `stand_in_keychain`): they
    // work with no Security call, and stay off the login keychain when the run
    // uses the account's own HOME. The Agent runtime starts this binary in
    // helper modes, which return above before `--scenario` is read, and runs
    // its own `security` probes; both use the keychain the run's HOME names.
    // A run reaches them only when a runtime is staged (`structured/resources.rs`
    // `agent_bundle`). Before the first keychain entry is made.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if scenario.is_some() {
        lattice_core::stand_in_keychain::install();
    }

    // A scenario run copies and pastes on a pasteboard of its own, so runs
    // side by side (`scenario/input_lock.rs`) cannot read each other's copies.
    // Before GPUI starts: it keeps the pasteboard it finds then. Its window in
    // front stands in as the key window where macOS will not activate the app
    // (`native/key_window.rs`).
    #[cfg(target_os = "macos")]
    if scenario.is_some() {
        native::use_private_pasteboard();
        native::use_stand_in_key_window();
    }

    // The parity harness's named regions are recorded from the first frame.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if scenario
        .as_ref()
        .is_some_and(|scenario| scenario.name == "parity")
    {
        lattice_ui::parity::enable();
    }

    let application = gpui_kit::application().with_assets(assets::Assets);
    // Finder's double-click and Open With on a document arrive as an
    // open-URLs event, on a cold start with the launch itself. The callback
    // has no app context, so the event waits in a channel the app drains
    // (`open_request.rs`).
    let (opened, mut inbox) = open_request::channel();
    application.on_open_urls(move |urls| {
        opened.unbounded_send(urls).ok();
    });
    // The Dock icon clicked with no window open opens one again.
    if app::outlives_windows(scripted) {
        application.on_reopen(|cx| {
            if cx.windows().is_empty() {
                shell::windows::reopen(cx);
            }
        });
    }
    application.run(move |cx| {
        app::init(scripted, cx);
        // `--gallery`: the component sheet instead of a project window.
        if std::env::args().any(|arg| arg == "--gallery") {
            if let Err(error) = gallery::open(cx) {
                log::error!("could not open the gallery: {error:#}");
                cx.quit();
            }
            cx.activate(true);
            return;
        }
        // A scripted measurement leaves the user's frontmost app alone.
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        let activate = scenario.is_none();
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let activate = true;
        // What the system handed over before this point is the launch's own
        // request: a cold start from Finder must not reopen the last project
        // as well.
        let mut queued = Vec::new();
        while let Ok(urls) = inbox.try_recv() {
            queued.extend(open_request::paths_from_urls(&urls));
        }
        let start = open_request::plan_start(root, queued, activate);
        let launch = start.reopen;
        cx.spawn(async move |cx| {
            while let Some(urls) = inbox.next().await {
                let paths = open_request::paths_from_urls(&urls);
                cx.update(|cx| {
                    for path in paths {
                        open_request::open(path, cx);
                    }
                });
            }
        })
        .detach();
        match shell::Shell::open_window(start.root, cx) {
            Ok((_window, _shell)) => {
                // Without a project named, reopen the one used last.
                if launch {
                    _window
                        .update(cx, |_, window, cx| {
                            _shell.update(cx, |shell, cx| shell.launch(window, cx))
                        })
                        .ok();
                }
                for path in start.requests {
                    open_request::open(path, cx);
                }
                // The launch after a crash says so, once a window shows.
                crash::announce_previous_crash(cx);
                #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
                if let Some(scenario) = scenario {
                    scenario::start(_shell, _window, scenario, cx);
                }
            }
            Err(error) => {
                log::error!("could not open the window: {error:#}");
                cx.quit();
            }
        }
        if activate {
            cx.activate(true);
        }
    });
}

/// Warnings and errors to stderr, and to the app's log
/// (`app_log::capture`); `LATTICE_GPUI_LOG=info` for more on stderr.
fn init_logging() {
    struct StderrLogger(log::LevelFilter);

    impl log::Log for StderrLogger {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= self.0
        }

        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                eprintln!("[{} {}] {}", record.level(), record.target(), record.args());
            }
            // Errors, and Lattice's own warnings, reach the app's log too.
            app_log::capture::capture(record);
        }

        fn flush(&self) {}
    }

    let level = match std::env::var("LATTICE_GPUI_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("info") => log::LevelFilter::Info,
        _ => log::LevelFilter::Warn,
    };
    let logger = Box::leak(Box::new(StderrLogger(level)));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}
