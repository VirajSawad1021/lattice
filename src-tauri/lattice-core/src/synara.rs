//! Supervisor for the bundled Synara agent sidecar.
//!
//! The sidecar is a loopback Node service started on demand by
//! [`SynaraRuntime::ensure_ready`]. It runs inside the bibliography guard
//! (`bibliography_guard`): the macOS sandbox, with Lattice's own `ps`
//! replacement (`process_inspector`), or bubblewrap and a FUSE name filter on
//! Linux, with the writer's two opt-ins for that sandbox (`guard_options`).
//! Where no sandbox can start it runs without one and the project's
//! bibliographies are kept by review instead (`bib_turn_guard`); the
//! provider CLIs it spawns inherit the writer's proxy and provider settings
//! (`environment`, from the login shell and the system proxy), which a
//! restart picks up again (`restart`), and a default-off research-writing
//! skill (`preferences`).

mod bibliography_guard;
mod environment;
mod guard_options;
mod live_turns;
mod preferences;
mod startup_log;
use startup_log::{startup_log_excerpt, LogTail};
#[cfg(target_os = "macos")]
mod proxy;
#[cfg(not(target_os = "macos"))]
#[path = "synara/proxy_stub.rs"]
mod proxy;
mod restart;
pub(crate) mod shell_env;
mod task_relay;

/// The search path `shell` exports as a login shell, read the way the agent's
/// environment is (`shell_env`), so a typed command finds what a terminal
/// tab would. `None` when the shell could not be read in time.
#[cfg(unix)]
pub(crate) fn login_shell_path(shell: &std::path::Path) -> Option<String> {
    fn only_path(name: &str) -> bool {
        name == "PATH"
    }
    shell_env::read(shell, shell_env::SHELL_TIMEOUT, only_path).ok()?.remove("PATH")
}

use crate::host::{EventSink, Resources};
use crate::sidecar::{terminate_process_group, NodeRuntime};
use crate::wide_event::{self, Failure};
#[cfg(target_os = "linux")]
pub use bibliography_guard::linux::run_if_requested as run_guard_if_requested;
use bibliography_guard::Guard;
#[cfg(target_os = "macos")]
pub(crate) use bibliography_guard::BIBLIOGRAPHY_SANDBOX_PROFILE;
pub use environment::EnvironmentReport;
pub use guard_options::{GuardOptions, GuardOptionsReport};
use reqwest::blocking::Client;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
pub use task_relay::{
    task_relay_request, COMPILE_REPAIR_ROUTE, ROUTE_UNAVAILABLE, TASK_UNKNOWN, TEXT_TASK_ROUTE,
};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(20);
const HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(50);
const RUNTIME_STATE_RELATIVE_PATH: &str = "userdata/server-runtime.json";
const UNAVAILABLE: &str = "The built-in agent service is unavailable.";
/// Under the agent home: the sidecar's stdout and stderr, which startup
/// failures quote from and the support bundle collects.
const SIDECAR_LOG_DIR: &str = "lattice-logs";
/// V8 flags for the sidecar, on node's command line rather than in
/// NODE_OPTIONS so the agents and tools it starts (Claude Code, MCP servers)
/// keep their own defaults. Node 24's default young generation is far larger
/// than the service needs: with 8 MB semi-spaces its idle footprint drops
/// from ~325 to ~200 MB (Synara 1.6.2: ~300 to ~185 MB) with the same start
/// time and CPU (LATA-40). Smaller semi-spaces save little more, and
/// --optimize-for-size cost ~70% more CPU to start.
const SIDECAR_V8_FLAGS: [&str; 1] = ["--max-semi-space-size=8"];
/// The fork declares `interface_map` and its siblings only where this is
/// `true` (`latticeInterfaceTools.ts`).
const INTERFACE_TOOLS_OFFERED: &str = "LATTICE_INTERFACE_TOOLS_ENABLED";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SynaraRuntimeInfo {
    state: String,
    origin: Option<String>,
    auth_token: Option<String>,
    message: Option<String>,
    startup_ms: Option<u64>,
    version: Option<String>,
    revision: Option<String>,
    /// How the `.bib` files are kept from the agent: "sandbox" (it cannot
    /// write them) or "review" (it runs without one; Lattice puts its
    /// changes back at the end of each turn, `bib_turn_guard`).
    guard: &'static str,
    /// Why there is no sandbox, when `guard` is "review".
    guard_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundledRuntimeManifest {
    synara_version: Option<String>,
    synara_revision: Option<String>,
}

#[derive(Deserialize)]
struct PersistedServerRuntimeState {
    pid: u32,
    port: u16,
    origin: String,
}

struct RunningSynara {
    child: Child,
    /// What `ensure_ready` reports while the child is alive.
    info: SynaraRuntimeInfo,
    environment: environment::AgentEnvironment,
}

#[derive(Default)]
pub struct SynaraRuntime {
    node: NodeRuntime,
    server_entry: PathBuf,
    bundled_skills_dir: PathBuf,
    home_dir: PathBuf,
    preferred_port: Option<u16>,
    external_origin: Option<String>,
    version: Option<String>,
    revision: Option<String>,
    /// Another Synara home whose threads the service adds to its own at each
    /// start (`with_thread_import`).
    thread_import_from: Option<PathBuf>,
    /// Whether the fork declares its interface tools (`with_interface_tools`).
    interface_tools: bool,
    /// Shared with the system proxy watcher (`restart`).
    running: Arc<Mutex<Option<RunningSynara>>>,
    /// Where restarts and environment changes are announced. None only in tests.
    events: Option<Arc<dyn EventSink>>,
    shell_prefetch: Arc<shell_env::Prefetch>,
    /// The system proxy and exit watchers (`restart`), started once.
    watchers: OnceLock<()>,
}

impl SynaraRuntime {
    pub fn new(resources: &Resources, events: Arc<dyn EventSink>) -> Self {
        let external_origin = std::env::var("VITE_SYNARA_EMBED_URL")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty());
        let bundle_dir = crate::sidecar::node_script_path(&resources.bundle_dir);
        let runtime_root = bundle_dir.join("synara-runtime");
        let manifest: Option<BundledRuntimeManifest> =
            read_json(&runtime_root.join("manifest.json"));
        let home_dir = resources.app_data_dir.join("synara");
        let preferred_port =
            read_json::<PersistedServerRuntimeState>(&home_dir.join(RUNTIME_STATE_RELATIVE_PATH))
                .map(|runtime| runtime.port);
        let (version, revision) = manifest
            .map_or((None, None), |manifest| (manifest.synara_version, manifest.synara_revision));
        let shell_prefetch = Arc::<shell_env::Prefetch>::default();
        if external_origin.is_none() {
            shell_prefetch.start(restart::read_login_shell);
        }
        Self {
            node: NodeRuntime::resolve(&runtime_root.join("bin")),
            server_entry: runtime_root.join("server/dist/index.mjs"),
            bundled_skills_dir: bundle_dir.join("src").join("embedded_skills"),
            home_dir,
            preferred_port,
            external_origin,
            version,
            revision,
            thread_import_from: None,
            interface_tools: false,
            running: Arc::default(),
            events: Some(events),
            shell_prefetch,
            watchers: OnceLock::new(),
        }
    }

    /// Have the service add the threads of the Synara home `home` to its own
    /// at each start: the native app names the classic app's, so a writer who
    /// switched finds every past conversation (the fork's
    /// `SYNARA_IMPORT_THREADS_FROM_HOME`, `threadHomeImport.ts`). The fork
    /// only reads that home, from a copy, adds only threads its own store
    /// never had, through its engine and without starting a provider, and
    /// skips a home unchanged since its last pass.
    pub fn with_thread_import(mut self, home: Option<PathBuf>) -> Self {
        self.thread_import_from = home;
        self
    }

    /// Have the fork declare its interface tools (`interface_map`,
    /// `interface_change`, `interface_undo`, `interface_reset`). Only a host
    /// that keeps an interface config can answer them, which is the native
    /// app alone; the classic app, the Mac build included, answers
    /// `interface_unavailable`, so its model is never shown them.
    pub fn with_interface_tools(mut self) -> Self {
        self.interface_tools = true;
        self
    }

    /// After the shell's variables: only `with_interface_tools` decides, never
    /// a value the login shell or Lattice's own launch exported.
    fn offer_interface_tools(&self, command: &mut std::process::Command) {
        if self.interface_tools {
            command.env(INTERFACE_TOOLS_OFFERED, "true");
        } else {
            command.env_remove(INTERFACE_TOOLS_OFFERED);
        }
    }

    fn ready_info(
        &self, origin: &str, auth_token: Option<&str>, startup_ms: u64, guard: Guard,
    ) -> SynaraRuntimeInfo {
        SynaraRuntimeInfo {
            state: "ready".to_string(),
            origin: Some(origin.to_string()),
            auth_token: auth_token.map(str::to_string),
            message: None,
            startup_ms: Some(startup_ms),
            version: self.version.clone(),
            revision: self.revision.clone(),
            guard: guard.name(),
            guard_reason: guard.reason().map(str::to_string),
        }
    }

    /// The agent where this build cannot run it: off, and why.
    fn unsupported_info(&self, message: &str) -> SynaraRuntimeInfo {
        SynaraRuntimeInfo {
            state: "unsupported".to_string(),
            origin: None,
            auth_token: None,
            message: Some(message.to_string()),
            startup_ms: None,
            version: self.version.clone(),
            revision: self.revision.clone(),
            guard: "review",
            guard_reason: None,
        }
    }

    /// A platform with no sandbox and no bundled service (a build with only
    /// the resource stub) keeps the agent off rather than failing to start.
    fn off_unbundled(&self, platform_has_sandbox: bool) -> Option<SynaraRuntimeInfo> {
        (!platform_has_sandbox && !self.server_entry.is_file())
            .then(|| self.unsupported_info(bibliography_guard::NOT_BUNDLED))
    }

    /// [`Self::ensure_ready`] for work on the project at `workspace`. Where
    /// the sandbox does not cover its folder (`bibliography_guard::unguarded`)
    /// the project's bibliographies are kept by review, though the service
    /// itself runs in the sandbox.
    pub fn ensure_ready_for(&self, workspace: &Path) -> Result<SynaraRuntimeInfo, String> {
        let mut info = self.ensure_ready()?;
        if info.state == "ready" && self.external_origin.is_none() && info.guard == "sandbox" {
            if let Some(reason) = bibliography_guard::unguarded(workspace, &self.home_dir) {
                info.guard = Guard::Review(reason).name();
                info.guard_reason = Some(reason.to_string());
            }
        }
        Ok(info)
    }

    /// Whether the agent can write the bibliographies of the project at
    /// `workspace` directly, so each turn on it is kept by review
    /// (`bib_turn_guard`). A development origin is outside every guard by
    /// design and is not reviewed.
    pub fn reviews_bibliographies(&self, workspace: &Path) -> bool {
        if self.external_origin.is_some() {
            return false;
        }
        // A running service keeps the guard it started with, whatever has
        // been installed or opted into since.
        let started = (self.running.lock().ok())
            .and_then(|running| running.as_ref().map(|running| running.info.guard));
        let sandboxed = started.map_or_else(
            || bibliography_guard::guard(&self.home_dir) == Guard::Sandbox,
            |guard| guard == Guard::Sandbox.name(),
        );
        !sandboxed || bibliography_guard::unguarded(workspace, &self.home_dir).is_some()
    }

    pub fn ensure_ready(&self) -> Result<SynaraRuntimeInfo, String> {
        // A development origin (debug builds only) is a sidecar the developer
        // started themselves, outside the guard on every platform.
        if let Some(origin) = &self.external_origin {
            return Ok(self.ready_info(origin, None, 0, Guard::Sandbox));
        }
        let mut running = self.running.lock().map_err(|_| UNAVAILABLE.to_string())?;
        let mut reason = "start";
        if let Some(current) = running.as_mut() {
            if matches!(current.child.try_wait(), Ok(None)) {
                return Ok(current.info.clone());
            }
            // The managed child exited; start a new one.
            *running = None;
            reason = "restart_after_exit";
        }
        if let Some(off) = self.off_unbundled(cfg!(any(target_os = "macos", target_os = "linux"))) {
            return Ok(off);
        }
        // Asked before each start, not once: on Linux what was missing can
        // have been installed since, or the writer can have opted in to run
        // without it (`guard_options`).
        let guard = bibliography_guard::guard(&self.home_dir);

        let operation = wide_event::Operation::start("synara.start", classify_start_error);
        operation.record("reason", reason);
        if let Some(version) = &self.version {
            operation.record("synara_version", version.as_str());
        }
        let info = operation.run_sync(|| {
            let started = Instant::now();
            let environment = environment::AgentEnvironment::resolve(
                self.shell_prefetch.take_or_read(restart::read_login_shell),
            );
            wide_event::record("inherited_env_vars", environment.len() as u64);
            if let Some(error) = environment.shell_error() {
                wide_event::record("login_shell_env", error.code());
            }
            // Which search path the sidecar's git will resolve a credential
            // helper in: the login shell's, or the launch's after a failed
            // read (#1450).
            wide_event::record(
                "sidecar_path",
                if environment.path_from_login_shell() { "login_shell" } else { "launch" },
            );
            let (mut child, auth_token, startup_logs) = self.spawn(&environment, guard)?;
            let origin =
                wait_until_ready(&mut child, &startup_logs, &self.home_dir, started, guard)
                    .inspect_err(|_| terminate_process_group(&mut child))?;
            let startup_ms = started.elapsed().as_millis() as u64;
            let info = self.ready_info(&origin, Some(&auth_token), startup_ms, guard);
            Ok((child, info, environment))
        });
        let (child, info, environment) = info?;
        *running = Some(RunningSynara { child, info: info.clone(), environment });
        drop(running);
        self.watchers.get_or_init(|| {
            restart::watch_system_proxy(self.events.clone(), Arc::clone(&self.running));
            restart::watch_exit(self.events.clone(), Arc::clone(&self.running));
        });
        // Windows hold the exited sidecar's token, and its tasks are gone:
        // they learn of this restart as of one asked for (`restart`).
        if reason == "restart_after_exit" {
            restart::announce(self.events.as_deref());
        }
        Ok(info)
    }

    /// Start the sidecar; returns its auth token and the stdout and stderr
    /// logs, with their lengths before this attempt started.
    fn spawn(
        &self, environment: &environment::AgentEnvironment, guard: Guard,
    ) -> Result<(Child, String, [LogTail; 2]), String> {
        for (path, what) in
            [(&self.node.executable, "JavaScript runtime"), (&self.server_entry, "Synara service")]
        {
            if !path.is_file() {
                return Err(format!("The bundled {what} is missing at {}.", path.display()));
            }
        }

        fs::create_dir_all(&self.home_dir)
            .map_err(|error| format!("Could not create the agent data directory: {error}"))?;
        preferences::initialize_research_writing_preference(&self.home_dir)?;
        let _ = fs::remove_file(self.home_dir.join(RUNTIME_STATE_RELATIVE_PATH));
        let log_dir = self.home_dir.join(SIDECAR_LOG_DIR);
        fs::create_dir_all(&log_dir)
            .map_err(|error| format!("Could not create the agent log directory: {error}"))?;
        let startup_logs = ["sidecar.log", "sidecar-error.log"].map(|name| {
            let path = log_dir.join(name);
            LogTail { offset: fs::metadata(&path).map_or(0, |metadata| metadata.len()), path }
        });
        let stdout = append_log(&startup_logs[0].path)?;
        let stderr = append_log(&startup_logs[1].path)?;
        let token = || format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        let (auth_token, shutdown_token) = (token(), token());

        let executable = std::env::current_exe()
            .map_err(|error| format!("Could not locate the app executable: {error}"))?;
        let mut command =
            bibliography_guard::command(guard, &self.node.executable, &self.home_dir, &executable)?;
        self.node.configure(&mut command);
        command.args(SIDECAR_V8_FLAGS).arg(&self.server_entry);
        // Web storage is scoped to the iframe origin, port included, so a
        // sidecar restarted within a session reuses its free port to keep the
        // storage its frames wrote. WebKit drops that storage at quit anyway,
        // so the fork keeps panel settings and drafts in its own state
        // directory (docs/synara-fork-ledger.md). Dynamic ports cover conflicts.
        let port = available_preferred_server_port(self.preferred_port);
        wide_event::record("port", if port.is_some() { "preferred" } else { "dynamic" });
        match port {
            Some(port) => command.arg("--port").arg(port.to_string()),
            None => command.arg("--dynamic-port"),
        };
        command
            .current_dir(&self.home_dir)
            .env("NODE_ENV", "production")
            .env("SYNARA_MODE", "desktop")
            .env("SYNARA_HOST", "127.0.0.1")
            .env("SYNARA_HOME", &self.home_dir)
            .env("SYNARA_BUNDLED_SKILLS_DIR", &self.bundled_skills_dir)
            .env("SYNARA_NO_BROWSER", "true")
            // Agents the panel starts inherit this: Lattice's MCP bridge, when
            // one of them has it registered, offers no tools there, since the
            // panel already has Lattice's own.
            .env("LATTICE_AGENT_PANEL", "1")
            // Keep the fork's upstream runtime intact while selecting Lattice's
            // model-facing prompt, MCP catalog, and bibliography boundary.
            .env("AGENT_HOST_PROFILE", "lattice")
            .env("LATTICE_BIN", &executable)
            .env("SYNARA_AUTH_TOKEN", &auth_token)
            .env("SYNARA_DESKTOP_SHUTDOWN_TOKEN", shutdown_token)
            .env("SYNARA_TELEMETRY_ENABLED", "false")
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        if let Some(home) = &self.thread_import_from {
            command.env("SYNARA_IMPORT_THREADS_FROM_HOME", home);
        }
        if bibliography_guard::sees_lattice(guard) {
            command.env("SYNARA_DESKTOP_PARENT_PID", std::process::id().to_string());
        }
        environment.apply(&mut command);
        self.offer_interface_tools(&mut command);
        // After the shell's variables, so Lattice's Pi configuration wins.
        crate::model_endpoint::configure_sidecar(&mut command, &self.home_dir, &executable);
        #[cfg(target_os = "linux")]
        crate::literature_credentials::configure_sidecar(&mut command);
        let child = command
            .spawn()
            .map_err(|error| format!("Could not start the built-in agent service: {error}"))?;

        Ok((child, auth_token, startup_logs))
    }

    /// Under the agent home: the sidecar's logs, which a startup failure
    /// quotes from. A runtime that failed before writing any has none.
    pub fn sidecar_log_dir(&self) -> PathBuf {
        self.home_dir.join(SIDECAR_LOG_DIR)
    }

    pub fn shutdown(&self) {
        // Terminate under the lock, so a concurrent start waits for the old
        // sidecar to release its port.
        if let Ok(mut running) = self.running.lock() {
            if let Some(mut running) = running.take() {
                terminate_process_group(&mut running.child);
            }
        }
    }
}

impl Drop for SynaraRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// What a failed agent start means for whoever reads the log. The startup
/// log excerpt in the cause is cut to its first line by the event; the full
/// text stays in sidecar.log and sidecar-error.log.
fn classify_start_error(error: &str) -> Failure {
    if error.starts_with("The bundled") {
        Failure {
            kind: "runtime_missing",
            fix: "Reinstall Lattice; the bundled agent runtime is incomplete.",
        }
    } else if error.contains("stopped during startup") {
        Failure {
            kind: "exited_during_startup",
            fix: "Click Open logs on the agent panel and read the end of sidecar-error.log.",
        }
    } else if error.contains("did not become ready") {
        Failure {
            kind: "startup_timeout",
            fix: "Quit other heavy apps or retry; the agent took too long to start.",
        }
    } else if error.starts_with("Could not create") || error.starts_with("Could not open") {
        Failure {
            kind: "data_dir_unwritable",
            fix: "Check the disk is not full and Lattice's data folder is writable.",
        }
    } else {
        Failure { kind: "start_error", fix: "Retry; if it keeps failing, report it with the log." }
    }
}

fn append_log(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("Could not open {}: {error}", path.display()))
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn wait_until_ready(
    child: &mut Child, startup_logs: &[LogTail], home_dir: &Path, started: Instant, guard: Guard,
) -> Result<String, String> {
    let runtime_state_path = home_dir.join(RUNTIME_STATE_RELATIVE_PATH);
    // The bundled service only listens on loopback; a proxied health check
    // can make a healthy sidecar look unavailable until startup times out.
    let client = crate::http::loopback(Duration::from_millis(350))
        .build()
        .map_err(|error| format!("Could not initialize the agent health check: {error}"))?;

    while started.elapsed() < STARTUP_TIMEOUT {
        wide_event::add("health_polls", 1);
        if let Some(status) =
            child.try_wait().map_err(|error| format!("Could not inspect agent startup: {error}"))?
        {
            let detail = startup_log_excerpt(startup_logs)
                .map(|excerpt| format!(" Startup log: {excerpt}"))
                .unwrap_or_default();
            return Err(format!(
                "The built-in agent stopped during startup with status {status}.{detail}"
            ));
        }
        if let Some(runtime) = read_json::<PersistedServerRuntimeState>(&runtime_state_path) {
            if runtime.pid == bibliography_guard::sidecar_pid(child, guard)
                && health_is_ready(&client, &runtime.origin)
            {
                return Ok(runtime.origin.trim_end_matches('/').to_string());
            }
        }
        thread::sleep(HEALTH_POLL_INTERVAL);
    }
    Err(format!(
        "The built-in agent did not become ready within {} seconds.",
        STARTUP_TIMEOUT.as_secs()
    ))
}

fn available_preferred_server_port(port: Option<u16>) -> Option<u16> {
    let port = port.filter(|port| *port != 0)?;
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok().map(|_listener| port)
}

fn health_is_ready(client: &Client, origin: &str) -> bool {
    client
        .get(format!("{origin}/health"))
        .send()
        .ok()
        .filter(|response| response.status().is_success())
        .and_then(|response| response.json::<serde_json::Value>().ok())
        .and_then(|value| value.get("startupReady").and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// Intent: LATT-282 agent-fallback. Where there is no sandbox the agent
    /// still starts, with a plain `node`, and the guard it reports is review.
    #[test]
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn runs_without_a_sandbox_where_none_exists() {
        let root = TempDir::new("synara-unsandboxed");
        let mut runtime = SynaraRuntime::default();
        runtime.home_dir = root.join("synara");
        assert_eq!(
            bibliography_guard::guard(&runtime.home_dir),
            Guard::Review(bibliography_guard::MISSING)
        );
        assert!(runtime.reviews_bibliographies(&root));
    }

    /// Intent: LATT-282 agent-fallback; a build without the service stays off.
    #[test]
    fn a_platform_without_sandbox_or_service_stays_off() {
        let root = TempDir::new("synara-unbundled");
        let mut runtime = SynaraRuntime::default();
        runtime.server_entry = root.join("server/dist/index.mjs");
        let off = runtime.off_unbundled(false).unwrap();
        assert_eq!(off.state, "unsupported");
        assert!(off.origin.is_none() && off.auth_token.is_none());
        assert!(runtime.off_unbundled(true).is_none());
        root.write("server.mjs", "");
        runtime.server_entry = root.join("server.mjs");
        assert!(runtime.off_unbundled(false).is_none());
    }

    /// Intent: LATT-282 agent-fallback. A service started without the sandbox
    /// has its turns reviewed even once the system could start one.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_running_service_is_reviewed_by_the_guard_it_started_with() {
        let root = TempDir::new("synara-started-guard");
        let mut runtime = SynaraRuntime::default();
        runtime.home_dir = root.join("synara");
        assert!(!runtime.reviews_bibliographies(&root));
        *runtime.running.lock().unwrap() = Some(RunningSynara {
            child: std::process::Command::new("sleep").arg("30").spawn().unwrap(),
            info: runtime.ready_info("http://127.0.0.1:1", None, 0, Guard::Review("why")),
            environment: environment::AgentEnvironment::default(),
        });
        assert!(runtime.reviews_bibliographies(&root));
        runtime.running.lock().unwrap().as_mut().unwrap().child.kill().unwrap();
    }

    /// Intent: LATT-282 agent-fallback; macOS keeps its Seatbelt sandbox.
    #[test]
    #[cfg(target_os = "macos")]
    fn macos_keeps_its_sandbox() {
        let root = TempDir::new("synara-sandboxed");
        let mut runtime = SynaraRuntime::default();
        runtime.home_dir = root.join("synara");
        assert_eq!(bibliography_guard::guard(&runtime.home_dir), Guard::Sandbox);
        assert!(!runtime.reviews_bibliographies(&root));
        let info = runtime.ready_info("http://127.0.0.1:1", None, 0, Guard::Sandbox);
        let json = serde_json::to_value(info).unwrap();
        assert_eq!(json["guard"], "sandbox");
        assert!(json["guardReason"].is_null());
    }

    #[test]
    fn the_review_guard_is_reported_with_its_reason() {
        let runtime = SynaraRuntime::default();
        let info = runtime.ready_info("http://127.0.0.1:1", None, 0, Guard::Review("no bwrap"));
        let json = serde_json::to_value(info).unwrap();
        assert_eq!(json["guard"], "review");
        assert_eq!(json["guardReason"], "no bwrap");
    }

    // The interface tools are the native app's alone: the classic app keeps no
    // interface config, so its sidecar must never declare them.
    #[test]
    fn only_the_native_app_offers_the_interface_tools() {
        let launch = |runtime: &SynaraRuntime| {
            let mut command = std::process::Command::new("node");
            // As if the login shell or Lattice's own launch exported it.
            command.env("LATTICE_INTERFACE_TOOLS_ENABLED", "true");
            runtime.offer_interface_tools(&mut command);
            command
                .get_envs()
                .find(|(name, _)| *name == "LATTICE_INTERFACE_TOOLS_ENABLED")
                .and_then(|(_, value)| value.map(|value| value.to_owned()))
        };
        assert_eq!(launch(&SynaraRuntime::default()), None);
        assert_eq!(launch(&SynaraRuntime::default().with_interface_tools()), Some("true".into()));
    }

    #[test]
    fn reads_the_bundled_runtime_manifest() {
        let root = TempDir::new("synara");
        let manifest = r#"{"synaraVersion":"0.6.3","synaraRevision":"abc123"}"#;
        let manifest: BundledRuntimeManifest =
            read_json(&root.write("manifest.json", manifest)).expect("read manifest");
        assert_eq!(manifest.synara_version.as_deref(), Some("0.6.3"));
        assert_eq!(manifest.synara_revision.as_deref(), Some("abc123"));
    }

    #[test]
    fn reuses_the_preferred_port_only_while_it_is_free() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("reserve port");
        let port = listener.local_addr().expect("local address").port();
        assert_eq!(available_preferred_server_port(Some(port)), None);
        drop(listener);
        // Free once nothing else holds it, which can be a moment after the
        // drop. macOS has no atomic close-on-exec for a new socket: std sets
        // it a call after `socket()`, and a process another test spawns in
        // between inherits the listener and keeps the port until it exits.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut reused = available_preferred_server_port(Some(port));
        while reused.is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
            reused = available_preferred_server_port(Some(port));
        }
        assert_eq!(reused, Some(port));
    }

    #[test]
    fn startup_log_excerpt_only_reports_the_current_attempt() {
        let root = TempDir::new("synara");
        let previous = "DatabaseLifecycleLockedError: previous attempt\n";
        let logs = [("sidecar.log", previous), ("sidecar-error.log", "")].map(|(name, content)| {
            LogTail { offset: content.len() as u64, path: root.write(name, content) }
        });
        fs::write(
            &logs[0].path,
            format!("{previous}DatabaseLifecycleLockedError: owner pid 42 is live\n"),
        )
        .expect("append current log");

        let excerpt = startup_log_excerpt(&logs).expect("startup excerpt");
        assert_eq!(excerpt, "DatabaseLifecycleLockedError: owner pid 42 is live");
    }
}
