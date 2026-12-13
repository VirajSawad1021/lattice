//! The agents Lattice can connect itself to, and how: one list the app's
//! Settings panel and `lattice-mcp-bridge setup | remove | status` share (the
//! bridge includes this file by path, so it uses only std, `serde_json`,
//! `dirs` and, on Windows, `windows-sys`).
//!
//! The list is written once per system ([`MACOS`], [`WINDOWS`], [`LINUX`]):
//! an agent's config path, the command that starts it and what shows it is
//! installed differ between systems, and an agent a system has no build of
//! (Claude Desktop on Linux) is not in that system's list. [`AGENTS`] is the
//! list of the system this was compiled for. Each entry says how to find the
//! agent (a command on `PATH`, an app, a config folder), how to register and
//! remove Lattice at user scope (the agent's own `mcp add` where it has one;
//! else an edit of its config file, made on the text by [`edit`] so nothing
//! else in the file moves), and how to read whether it is registered. Each
//! path names the documentation it follows. Only Claude Code, Codex and
//! Antigravity were run on a machine that has them, on macOS; the Windows and
//! Linux entries follow the documentation and are checked by
//! `scripts/agent-cli-e2e` against the two agents that install from npm.
//!
//! Every registration runs the bridge by one fixed path, [`link_path`] in
//! the app's data folder, which Lattice points at the bridge inside its own
//! bundle at every launch ([`repoint`]). Registering the bundle's path would
//! break when the app is moved, updated in place, run from a disk image or a
//! translocated copy, or (an AppImage) mounted somewhere new on every start.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

#[path = "agents/command.rs"]
mod command;
#[path = "agents/edit.rs"]
pub mod edit;
#[path = "agents/places.rs"]
pub mod places;
#[cfg(windows)]
#[path = "agents/registry.rs"]
mod registry;

use command::{COMMAND_TIMEOUT, run_command};

/// Set by the Agent panel on the agents it starts, so the bridge they start
/// offers no tools (the panel has Lattice's own).
pub const PANEL_ENV: &str = "LATTICE_AGENT_PANEL";

/// The name every agent registers Lattice under.
pub const NAME: &str = "lattice";

/// The bridge's file name, in the app's `bin` folder and in its bundle.
#[cfg(windows)]
pub const BRIDGE: &str = "lattice-mcp-bridge.exe";
#[cfg(not(windows))]
pub const BRIDGE: &str = "lattice-mcp-bridge";

/// Where a folder of an agent is, as a root and a path under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// The account's home folder.
    Home,
    /// What editors keep their user data in: `~/Library/Application Support`
    /// on macOS, `%APPDATA%` on Windows, `$XDG_CONFIG_HOME` on Linux.
    Config,
    /// Under `%LOCALAPPDATA%\Packages` (Windows); see [`Env::packages_dir`].
    Packages,
}

/// What the agents' paths and commands are read against: the account's home,
/// where commands are looked for, and the bridge path every registration
/// names. Tests and the e2e give it a scratch home.
#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    /// See [`Root::Config`].
    pub config_dir: PathBuf,
    /// `%LOCALAPPDATA%\Packages` on Windows, where an app installed as an MSIX
    /// package keeps its files; empty elsewhere.
    pub packages_dir: PathBuf,
    /// Where a command is looked for, in order.
    pub path: Vec<PathBuf>,
    /// The extensions a command may have, in order, with their dot; empty
    /// where a command's file has no extension (macOS, Linux).
    pub path_ext: Vec<String>,
    /// Folders app bundles, installers' programs or desktop entries live in.
    pub app_dirs: Vec<PathBuf>,
    /// `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, which move those agents' files.
    pub claude_dir: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    /// The stable path every registration names.
    pub bridge: PathBuf,
}

impl Env {
    /// This account and process. Commands are looked for on the login shell's
    /// `PATH` (a Finder-launched app's own is nearly empty); Windows has no
    /// login shell, so there it is the user's and the system's `PATH` as the
    /// registry holds them.
    pub fn current(bridge: PathBuf) -> Self {
        let home = places::plain_path(&dirs::home_dir().unwrap_or_default());
        let bridge = places::plain_path(&bridge);
        let config_dir = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
        #[cfg(windows)]
        {
            let get = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
            let var_dir = |name: &str| get(name).map(PathBuf::from);
            let mut path = registry::path_dirs();
            path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
            let scoop = var_dir("SCOOP").unwrap_or_else(|| home.join("scoop"));
            let mut extras = vec![
                config_dir.join("npm"),
                home.join(".local").join("bin"),
                scoop.join("shims"),
                home.join(".bun").join("bin"),
            ];
            extras.extend(var_dir("SCOOP_GLOBAL").map(|dir| dir.join("shims")));
            places::push_new(&mut path, extras);
            path.retain(|dir| !dir.as_os_str().is_empty());
            let packages_dir =
                dirs::data_local_dir().map(|local| local.join("Packages")).unwrap_or_default();
            let app_dirs = [
                dirs::data_local_dir().map(|local| local.join("Programs")),
                var_dir("ProgramFiles"),
                var_dir("ProgramFiles(x86)"),
            ];
            Self {
                path_ext: places::path_ext(get("PATHEXT").as_deref()),
                app_dirs: app_dirs.into_iter().flatten().collect(),
                claude_dir: var_dir("CLAUDE_CONFIG_DIR"),
                codex_home: var_dir("CODEX_HOME"),
                home,
                config_dir,
                packages_dir,
                path,
                bridge,
            }
        }
        #[cfg(not(windows))]
        {
            let packages_dir = PathBuf::new();
            let login = command::login_env();
            // The login shell's value first: a Finder-launched app lacks what
            // someone sets in their shell's startup files, and their agents,
            // started from that shell, read it.
            let var = |name: &str| {
                login
                    .iter()
                    .find_map(|(key, value)| (key == name).then(|| PathBuf::from(value)))
                    .or_else(|| std::env::var_os(name).map(PathBuf::from))
                    .filter(|p| !p.as_os_str().is_empty())
            };
            let mut path = login
                .iter()
                .find_map(|(key, value)| {
                    (key == "PATH").then(|| std::env::split_paths(value).collect())
                })
                .unwrap_or_else(|| {
                    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                        .collect::<Vec<_>>()
                });
            places::push_new(
                &mut path,
                [
                    home.join(".local/bin"),
                    PathBuf::from("/opt/homebrew/bin"),
                    PathBuf::from("/usr/local/bin"),
                    home.join(".bun/bin"),
                    home.join(".npm-global/bin"),
                ],
            );
            let app_dirs = if cfg!(target_os = "macos") {
                vec![PathBuf::from("/Applications"), home.join("Applications")]
            } else {
                vec![
                    PathBuf::from("/usr/share/applications"),
                    home.join(".local/share/applications"),
                ]
            };
            Self {
                app_dirs,
                path_ext: Vec::new(),
                claude_dir: var("CLAUDE_CONFIG_DIR"),
                codex_home: var("CODEX_HOME"),
                home,
                config_dir,
                packages_dir,
                path,
                bridge,
            }
        }
    }

    /// The program a command name stands for, trying each [`Env::path_ext`]
    /// extension in each folder in turn.
    fn which(&self, command: &str) -> Option<PathBuf> {
        places::find_program(&self.path, &self.path_ext, command)
    }

    /// The `PATH` an agent's command runs with: [`Env::path`], then this
    /// process's own, as [`places::path_folders`] keeps them. On Windows
    /// [`Env::path`] already holds this process's `PATH`, so without that a
    /// long one comes twice and can pass what cmd.exe reads.
    fn joined_path(&self) -> std::ffi::OsString {
        let mut all = self.path.clone();
        all.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        std::env::join_paths(places::path_folders(all, cfg!(windows))).unwrap_or_default()
    }

    fn root(&self, root: Root) -> &Path {
        match root {
            Root::Home => &self.home,
            Root::Config => &self.config_dir,
            Root::Packages => &self.packages_dir,
        }
    }
}

/// How an agent's config file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// JSON, comments and trailing commas allowed (Zed's settings).
    Json,
    /// Goose's YAML.
    Yaml,
}

/// How an agent says whether Lattice is registered.
#[derive(Clone, Copy)]
pub enum State {
    /// A JSON file's servers object.
    Json(fn(&Env) -> PathBuf, &'static str),
    /// `[<table>]` in a TOML file.
    Toml(fn(&Env) -> PathBuf, &'static str),
    /// A line of this command's output that names `lattice`.
    List(&'static [&'static str]),
}

/// How Lattice is registered with an agent.
#[derive(Clone, Copy)]
pub enum Setup {
    /// The agent's own commands; `{bridge}` is the bridge's path.
    Command { add: &'static [&'static str], remove: &'static [&'static str], state: State },
    /// An edit of the agent's config file.
    File {
        path: fn(&Env) -> PathBuf,
        format: Format,
        /// The object (or YAML mapping) the servers are in.
        servers: &'static str,
        /// The entry's JSON as this agent reads it; `{bridge}` is the path.
        entry: &'static str,
    },
}

/// One agent on one system.
#[derive(Clone, Copy)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    /// The command that starts it, which is also how its commands are run.
    /// On Windows its extensions are tried (`claude` is `claude.cmd` or
    /// `claude.exe`).
    pub command: Option<&'static str>,
    /// Programs that mean it is installed, under one of [`Env::app_dirs`]: an
    /// app bundle on macOS, an installer's folder and program on Windows, a
    /// desktop entry on Linux.
    pub apps: &'static [&'static str],
    /// Folders that mean it is installed.
    pub folders: &'static [(Root, &'static str)],
    pub setup: Setup,
    /// Whether an agent that is already open reads its servers only at its
    /// next start (an app, not a command).
    pub restart: bool,
}

#[path = "agents/table.rs"]
mod table;
#[cfg(all(test, unix))]
use table::STDIO;
#[allow(unused_imports)] // the bridge uses only the system's own list
pub use table::{AGENTS, LINUX, MACOS, WINDOWS};

/// The agent with this id, or one whose name matches it ignoring case.
pub fn find(name: &str) -> Option<&'static Agent> {
    let name = name.to_lowercase();
    AGENTS.iter().find(|agent| agent.id == name || agent.name.to_lowercase() == name)
}

/// The agent a terminal's foreground command starts, for the one-line offer
/// Lattice's terminal makes: a command-line agent only. An app's command
/// (`cursor`, `kiro`, `zed`) returns at once and is not a session to offer
/// tools to.
pub fn for_terminal_command(command: &str) -> Option<&'static Agent> {
    AGENTS
        .iter()
        .find(|agent| agent.command == Some(command) && !agent.restart && agent.id != "zed")
}

/// Whether Lattice is registered with an agent, and where it points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotConnected,
    Connected,
    /// Registered, but running something else: an older registration that
    /// named a path inside an app bundle.
    Elsewhere(String),
}

impl Status {
    pub fn word(&self) -> &'static str {
        match self {
            Self::NotConnected => "not connected",
            Self::Connected => "connected",
            Self::Elsewhere(_) => "points elsewhere",
        }
    }
}

impl Agent {
    /// Whether this agent is on this computer.
    pub fn found(&self, env: &Env) -> bool {
        self.command.is_some_and(|command| env.which(command).is_some())
            || self.apps.iter().any(|app| env.app_dirs.iter().any(|dir| dir.join(app).exists()))
            || self.folders.iter().any(|(root, folder)| places::exists(env.root(*root), folder))
    }

    fn state_command(&self, env: &Env) -> Option<String> {
        match self.setup {
            Setup::Command { state, .. } => match state {
                State::Json(path, servers) => {
                    let text = fs::read_to_string(path(env)).ok()?;
                    edit::json_command(&text, servers, NAME)
                }
                State::Toml(path, table) => {
                    let text = fs::read_to_string(path(env)).ok()?;
                    edit::toml_command(&text, table)
                }
                State::List(args) => {
                    let program = env.which(self.command?)?;
                    let output = self.run(&program, args, env).ok()?;
                    output
                        .lines()
                        .find(|line| {
                            line.split_whitespace().any(|word| word.trim_end_matches(':') == NAME)
                        })
                        .map(|line| {
                            if line.contains(&*env.bridge.to_string_lossy()) {
                                env.bridge.display().to_string()
                            } else {
                                line.trim().to_string()
                            }
                        })
                }
            },
            Setup::File { path, format, servers, .. } => {
                let text = fs::read_to_string(path(env)).ok()?;
                match format {
                    Format::Json => edit::json_command(&text, servers, NAME),
                    Format::Yaml => edit::yaml_command(&text, servers, NAME),
                }
            }
        }
    }

    pub fn status(&self, env: &Env) -> Status {
        match self.state_command(env) {
            None => Status::NotConnected,
            Some(command) if same_program(&command, &env.bridge) => Status::Connected,
            Some(command) => Status::Elsewhere(command),
        }
    }

    fn run(&self, program: &Path, args: &[&str], env: &Env) -> Result<String, String> {
        let mut command = Command::new(program);
        command
            .args(args.iter().map(|arg| arg.replace("{bridge}", &env.bridge.to_string_lossy())))
            .env("PATH", env.joined_path())
            .env("HOME", &env.home)
            .current_dir(&env.home);
        if let Some(dir) = &env.claude_dir {
            command.env("CLAUDE_CONFIG_DIR", dir);
        }
        if let Some(dir) = &env.codex_home {
            command.env("CODEX_HOME", dir);
        }
        run_command(command, COMMAND_TIMEOUT)
    }

    /// Register Lattice. An agent that already has it keeps its registration;
    /// one that has an older registration gets it replaced. Either way a Codex
    /// registration still gets the panel variable it must hand on (the one
    /// edit a connected agent can receive).
    pub fn connect(&self, env: &Env) -> Result<(), String> {
        let status = self.status(env);
        if status == Status::Connected {
            // A registration made before the variable was added gets it too.
            return self.pass_panel_env(env);
        }
        match self.setup {
            Setup::Command { add, remove, .. } => {
                let program = self
                    .command
                    .and_then(|command| env.which(command))
                    .ok_or_else(|| format!("{} is not on this computer's PATH.", self.name))?;
                if status != Status::NotConnected {
                    let _ = self.run(&program, remove, env);
                }
                self.run(&program, add, env).map_err(|error| format!("{}: {error}", self.name))?;
                self.pass_panel_env(env)?;
            }
            Setup::File { path, format, servers, entry } => {
                let path = path(env);
                let text = match fs::read_to_string(&path) {
                    Ok(text) => text,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(error) => {
                        return Err(format!(
                            "{}: can't read {} ({error}).",
                            self.name,
                            path.display()
                        ));
                    }
                };
                let bridge = env.bridge.to_string_lossy();
                let edited = match format {
                    Format::Json => {
                        let entry: Value =
                            serde_json::from_str(&entry.replace("{bridge}", &json_escape(&bridge)))
                                .map_err(|error| error.to_string())?;
                        edit::json_set(&text, servers, NAME, &entry)
                    }
                    Format::Yaml => edit::yaml_set(&text, servers, NAME, &bridge),
                }
                .map_err(|error| {
                    let paste = paste_in(format, servers, entry, &bridge);
                    format!(
                        "{}: {} can't be edited safely ({error}). Add this {paste}",
                        self.name,
                        path.display(),
                    )
                })?;
                write_config(&path, &text, &edited)?;
            }
        }
        match self.status(env) {
            Status::Connected => Ok(()),
            other => Err(format!("{} did not register Lattice ({}).", self.name, other.word())),
        }
    }

    /// Codex starts a server with only a short list of variables; this one
    /// has to be named for the bridge to learn it was started inside
    /// Lattice's own Agent panel. Nothing happens when it already is, or for
    /// an agent that is not Codex.
    fn pass_panel_env(&self, env: &Env) -> Result<(), String> {
        if let Setup::Command { state: State::Toml(path, table), .. } = self.setup {
            let path = path(env);
            if let Ok(text) = fs::read_to_string(&path) {
                write_config(&path, &text, &edit::toml_pass_env(&text, table, PANEL_ENV))?;
            }
        }
        Ok(())
    }

    /// Take Lattice out. An agent without it is left alone.
    pub fn remove(&self, env: &Env) -> Result<(), String> {
        if self.status(env) == Status::NotConnected {
            return Ok(());
        }
        match self.setup {
            Setup::Command { remove, .. } => {
                let program = self
                    .command
                    .and_then(|command| env.which(command))
                    .ok_or_else(|| format!("{} is not on this computer's PATH.", self.name))?;
                self.run(&program, remove, env)
                    .map_err(|error| format!("{}: {error}", self.name))?;
            }
            Setup::File { path, format, servers, .. } => {
                let path = path(env);
                let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
                let edited = match format {
                    Format::Json => edit::json_remove(&text, servers, NAME),
                    Format::Yaml => edit::yaml_remove(&text, servers, NAME),
                }
                .map_err(|error| {
                    format!("{}: {} can't be edited safely ({error}).", self.name, path.display())
                })?;
                write_config(&path, &text, &edited)?;
            }
        }
        Ok(())
    }
}

/// What to add by hand to a config Lattice will not edit: the entry in that
/// file's own language.
fn paste_in(format: Format, servers: &str, entry: &str, bridge: &str) -> String {
    match format {
        Format::Json => format!(
            "under \"{servers}\": \"{NAME}\": {}",
            entry.replace("{bridge}", &json_escape(bridge))
        ),
        Format::Yaml => format!("under {servers}:\n{}", edit::yaml_entry("  ", NAME, bridge)),
    }
}

fn json_escape(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap_or_default();
    quoted[1..quoted.len() - 1].to_string()
}

/// Whether `registered` names `bridge`: the same path, though its folders may
/// be spelled through links. The last part is not resolved: the bridge is a
/// link into the app, and a registration naming the app's own copy is not it.
fn same_program(registered: &str, bridge: &Path) -> bool {
    let place = |path: &Path| {
        let name = path.file_name()?;
        // `canonicalize` spells a Windows path `\\?\C:\…`, which would
        // never equal the plain spelling an agent's config holds.
        Some(places::plain_path(&fs::canonicalize(path.parent()?).ok()?).join(name))
    };
    let registered = Path::new(registered);
    registered == bridge
        || matches!((place(registered), place(bridge)), (Some(a), Some(b)) if a == b)
}

/// The JSON an agent that is not in the list takes under its servers object:
/// the bridge, no arguments, as a named entry ready to paste.
pub fn generic_entry(bridge: &Path) -> String {
    format!(
        r#""{NAME}": {{ "command": "{}", "args": [] }}"#,
        json_escape(&bridge.to_string_lossy())
    )
}

/// Write `after` over the file whose text is `before`, leaving a copy of
/// `before` beside it first. The file is replaced in one step, through a
/// symlink when it is one (a dotfile manager's), keeping its permissions.
fn write_config(path: &Path, before: &str, after: &str) -> Result<(), String> {
    if before == after {
        return Ok(());
    }
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = target.parent().ok_or("The config file has no folder.")?;
    fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    if target.exists() {
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let backup = folder.join(format!("{name}.lattice-backup"));
        fs::write(&backup, before).map_err(|error| format!("{}: {error}", backup.display()))?;
    }
    let staged = folder.join(format!(
        ".{}.lattice-{}",
        target.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    fs::write(&staged, after).map_err(|error| format!("{}: {error}", staged.display()))?;
    if let Ok(metadata) = fs::metadata(&target) {
        let _ = fs::set_permissions(&staged, metadata.permissions());
    }
    fs::rename(&staged, &target).map_err(|error| {
        let _ = fs::remove_file(&staged);
        format!("{}: {error}", target.display())
    })
}

/// One agent in the panel and in `status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: &'static str,
    pub name: &'static str,
    pub found: bool,
    pub status: Status,
    pub restart: bool,
}

/// Every agent, with whether it is here and what it says about Lattice.
/// An agent that is not here is not asked.
pub fn rows(env: &Env) -> Vec<Row> {
    AGENTS
        .iter()
        .map(|agent| {
            let found = agent.found(env);
            Row {
                id: agent.id,
                name: agent.name,
                found,
                status: if found { agent.status(env) } else { Status::NotConnected },
                restart: agent.restart,
            }
        })
        .collect()
}

// --- The stable link ---------------------------------------------------

/// The folder the stable link lives in. On Windows it is under
/// `%LOCALAPPDATA%` rather than the roaming `%APPDATA%` that holds the app's
/// settings: a program must not follow the account to another computer. The
/// folder keeps the app's data folder's name.
fn bin_dir(data: &Path) -> PathBuf {
    // Only the app's own data folder, directly under the roaming one, moves;
    // any other folder (a scripted setup's scratch one) keeps its bridge
    // inside itself.
    #[cfg(windows)]
    if let (Some(roaming), Some(local), Some(name)) =
        (dirs::data_dir(), dirs::data_local_dir(), data.file_name())
        && data.parent() == Some(roaming.as_path())
    {
        return local.join(name).join("bin");
    }
    data.join("bin")
}

/// The path every registration names: macOS, in the app's data folder;
/// Windows, `%LOCALAPPDATA%\<app folder>\bin\lattice-mcp-bridge.exe`; Linux,
/// `~/.local/share/<app folder>/bin/lattice-mcp-bridge`.
pub fn link_path(data: &Path) -> PathBuf {
    bin_dir(data).join(BRIDGE)
}

/// Make the stable path lead to `bridge`, the program inside the running app.
/// Does nothing when it already does. On macOS and Linux the swap is one
/// rename, so an agent starting at that moment finds a bridge either way; on
/// Windows there is an instant between the two renames in which none is
/// there, and an agent starting then fails to start the bridge once.
///
/// macOS points a symbolic link at the bundle. Windows and Linux copy the
/// program instead: a symbolic link on Windows needs developer mode, and an
/// AppImage is mounted under a new `/tmp/.mount_*` on every start and gone
/// when it quits, so a link into it would dangle.
pub fn repoint(data: &Path, bridge: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    return link_to(data, bridge);
    #[cfg(not(target_os = "macos"))]
    return copy_to(data, bridge, cfg!(windows));
}

#[cfg(target_os = "macos")]
fn link_to(data: &Path, bridge: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::symlink;

    let link = link_path(data);
    if fs::read_link(&link).is_ok_and(|current| current == bridge) {
        return Ok(());
    }
    let folder = link.parent().unwrap_or(data);
    fs::create_dir_all(folder)?;
    let staged = folder.join(format!(".{BRIDGE}.{}", std::process::id()));
    let _ = fs::remove_file(&staged);
    symlink(bridge, &staged)?;
    fs::rename(&staged, &link).inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

/// The prefix of a file the previous copy was moved to; see [`copy_to`].
#[cfg_attr(target_os = "macos", allow(dead_code))] // macOS links instead
const RETIRED: &str = ".retired-";

/// Copy `bridge` to the stable path unless that already holds the same bytes.
///
/// An agent keeps the bridge running for as long as it is open, and Windows
/// refuses to overwrite or delete a running program, though it does let one
/// be renamed. So with `move_aside` the old file is renamed out of the way
/// and the new one put in its place; the renamed file is deleted by a later
/// call (Lattice's next start), when its agent has closed. Elsewhere the new
/// file replaces the old in one rename.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn copy_to(data: &Path, bridge: &Path, move_aside: bool) -> std::io::Result<()> {
    let link = link_path(data);
    let folder = link.parent().unwrap_or(data);
    fs::create_dir_all(folder)?;
    // A file that is still running stays; Windows says so by refusing.
    for entry in fs::read_dir(folder)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(RETIRED) {
            let _ = fs::remove_file(entry.path());
        }
    }
    if same_bytes(&link, bridge) {
        return Ok(());
    }
    let staged = folder.join(format!(".{BRIDGE}.{}", std::process::id()));
    let _ = fs::remove_file(&staged);
    fs::copy(bridge, &staged)?;
    let placed = if move_aside && link.exists() {
        // Not the process id alone: Windows reuses ids, and a retired file
        // still running under this name could not be replaced.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let retired = folder.join(format!("{RETIRED}{}-{nanos}-{BRIDGE}", std::process::id()));
        let _ = fs::remove_file(&retired);
        fs::rename(&link, &retired).and_then(|()| {
            fs::rename(&staged, &link).inspect_err(|_| {
                let _ = fs::rename(&retired, &link);
            })
        })
    } else {
        fs::rename(&staged, &link)
    };
    placed.inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

/// Whether the two files hold the same bytes.
fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read as _;

    let (Ok(mut a), Ok(mut b)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    if a.metadata().map(|m| m.len()).ok() != b.metadata().map(|m| m.len()).ok() {
        return false;
    }
    let (mut left, mut right) = ([0u8; 64 * 1024], [0u8; 64 * 1024]);
    loop {
        let Ok(read) = a.read(&mut left) else { return false };
        if read == 0 {
            return true;
        }
        if b.read_exact(&mut right[..read]).is_err() || left[..read] != right[..read] {
            return false;
        }
    }
}

/// `path` with the folder of the link in front, as a string for a child's
/// environment; `None` when that string is not valid text.
pub fn with_bin_on_path(data: &Path, path: Option<std::ffi::OsString>) -> Option<String> {
    let mut all = vec![bin_dir(data)];
    all.extend(std::env::split_paths(&path.unwrap_or_default()));
    all.retain(|dir| !dir.as_os_str().is_empty());
    all.dedup();
    std::env::join_paths(all).ok()?.into_string().ok()
}

/// The data folder whose link a program run as `bridge` should register: the
/// one whose link already leads to it, else the most recently pointed one.
/// `None` when no app has run here yet. Only the bridge binary calls it; the
/// app already knows its own data folder.
#[allow(dead_code)]
pub fn data_folder_for(bridge: &Path, support: &Path) -> Option<PathBuf> {
    let bridge =
        places::plain_path(&fs::canonicalize(bridge).unwrap_or_else(|_| bridge.to_path_buf()));
    let mut found: Vec<(std::time::SystemTime, PathBuf, bool)> = super::session::FLAVOR_FOLDERS
        .iter()
        .filter_map(|folder| {
            let data = support.join(folder);
            let link = link_path(&data);
            let modified = fs::symlink_metadata(&link).ok()?.modified().ok()?;
            // The link is a symbolic link on macOS and a copy elsewhere, so a
            // copy leads here when it is the same file as `bridge`.
            let leads_here = fs::canonicalize(&link)
                .is_ok_and(|target| places::plain_path(&target) == bridge)
                || (!cfg!(target_os = "macos") && same_bytes(&link, &bridge));
            Some((modified, data, leads_here))
        })
        .collect();
    found.sort_by_key(|(modified, _, leads_here)| (*leads_here, *modified));
    found.pop().map(|(_, data, _)| data)
}

#[cfg(all(test, unix))]
#[path = "agents/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "agents/tables_tests.rs"]
mod tables_tests;
