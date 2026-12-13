//! The agents Lattice can connect itself to, and how: one list the app's
//! Settings panel and `lattice-mcp-bridge setup | remove | status` share (the
//! bridge includes this file by path, so it uses only std, `serde_json` and
//! `dirs`).
//!
//! Each entry in [`AGENTS`] says how to find the agent on this computer (a
//! command on the login shell's `PATH`, an app bundle, a config folder), how
//! to register and remove Lattice at user scope (the agent's own `mcp add`
//! where it has one; else an edit of its config file, made on the text by
//! [`edit`] so nothing else in the file moves), and how to read whether it is
//! registered. The list is data: a path or a command that changes is one
//! line here. Only Claude Code, Codex and Antigravity were run on a
//! machine that has them; the other entries follow the agents' documentation.
//!
//! Every registration runs the bridge by one fixed path, [`link_path`] in the
//! app's data folder, which Lattice points at the bridge inside its own bundle
//! at every launch. Registering the bundle's path would break when the app is
//! moved, updated in place, or run from a disk image or a translocated copy.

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

use command::{COMMAND_TIMEOUT, login_env, run_command};

/// Set by the Agent panel on the agents it starts, so the bridge they start
/// offers no tools (the panel has Lattice's own).
pub const PANEL_ENV: &str = "LATTICE_AGENT_PANEL";

/// The name every agent registers Lattice under.
pub const NAME: &str = "lattice";

/// The bridge's file name, in the app's `bin` folder and in its bundle.
pub const BRIDGE: &str = "lattice-mcp-bridge";

/// What the agents' paths and commands are read against: the account's home,
/// where commands are looked for, and the bridge path every registration
/// names. Tests and the e2e give it a scratch home.
#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    /// Where a command is looked for, in order.
    pub path: Vec<PathBuf>,
    /// Folders app bundles live in.
    pub app_dirs: Vec<PathBuf>,
    /// `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, which move those agents' files.
    pub claude_dir: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    /// The stable path every registration names.
    pub bridge: PathBuf,
}

impl Env {
    /// This account and process, with commands looked for on the login
    /// shell's `PATH` (a Finder-launched app's own is nearly empty).
    pub fn current(bridge: PathBuf) -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let login = login_env();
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
        for extra in [
            home.join(".local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
            home.join(".bun/bin"),
            home.join(".npm-global/bin"),
        ] {
            if !path.contains(&extra) {
                path.push(extra);
            }
        }
        Self {
            app_dirs: vec![PathBuf::from("/Applications"), home.join("Applications")],
            claude_dir: var("CLAUDE_CONFIG_DIR"),
            codex_home: var("CODEX_HOME"),
            home,
            path,
            bridge,
        }
    }

    fn which(&self, command: &str) -> Option<PathBuf> {
        self.path.iter().map(|dir| dir.join(command)).find(|candidate| candidate.is_file())
    }

    fn joined_path(&self) -> std::ffi::OsString {
        let mut all = self.path.clone();
        all.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        std::env::join_paths(all).unwrap_or_default()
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

/// One agent.
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    /// The command that starts it, which is also how its commands are run.
    pub command: Option<&'static str>,
    /// App bundles that mean it is installed.
    pub apps: &'static [&'static str],
    /// Folders under the home that mean it is installed.
    pub folders: &'static [&'static str],
    pub setup: Setup,
    /// Whether an agent that is already open reads its servers only at its
    /// next start (an app, not a command).
    pub restart: bool,
}

fn claude_json(env: &Env) -> PathBuf {
    match &env.claude_dir {
        Some(dir) => dir.join(".claude.json"),
        None => env.home.join(".claude.json"),
    }
}

fn codex_config(env: &Env) -> PathBuf {
    env.codex_home.clone().unwrap_or_else(|| env.home.join(".codex")).join("config.toml")
}

macro_rules! home_file {
    ($name:ident, $($part:expr),+) => {
        fn $name(env: &Env) -> PathBuf {
            let mut path = env.home.clone();
            $(path.push($part);)+
            path
        }
    };
}

home_file!(gemini_settings, ".gemini", "settings.json");
home_file!(qwen_settings, ".qwen", "settings.json");
home_file!(copilot_config, ".copilot", "mcp-config.json");
home_file!(droid_config, ".factory", "mcp.json");
home_file!(amp_settings, ".config", "amp", "settings.json");
home_file!(cursor_config, ".cursor", "mcp.json");
home_file!(zed_settings, ".config", "zed", "settings.json");
home_file!(goose_config, ".config", "goose", "config.yaml");
home_file!(kiro_config, ".kiro", "settings", "mcp.json");
home_file!(opencode_config, ".config", "opencode", "opencode.json");
home_file!(
    claude_desktop_config,
    "Library",
    "Application Support",
    "Claude",
    "claude_desktop_config.json"
);
home_file!(
    cline_config,
    "Library",
    "Application Support",
    "Code",
    "User",
    "globalStorage",
    "saoudrizwan.claude-dev",
    "settings",
    "cline_mcp_settings.json"
);

const STDIO: &str = r#"{ "command": "{bridge}", "args": [] }"#;

/// Every agent Lattice knows, in the order the panel lists them.
pub const AGENTS: &[Agent] = &[
    Agent {
        id: "claude",
        name: "Claude Code",
        command: Some("claude"),
        apps: &[],
        folders: &[],
        // `~/.claude.json` is rewritten by a running Claude Code, so only its
        // own command writes it.
        setup: Setup::Command {
            add: &["mcp", "add", "--scope", "user", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "--scope", "user", "lattice"],
            state: State::Json(claude_json, "mcpServers"),
        },
        restart: false,
    },
    Agent {
        id: "codex",
        name: "Codex",
        command: Some("codex"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "lattice"],
            state: State::Toml(codex_config, "mcp_servers.lattice"),
        },
        restart: false,
    },
    Agent {
        id: "gemini",
        name: "Gemini CLI",
        command: Some("gemini"),
        apps: &[],
        folders: &[],
        // Its default scope is the project; `-s user` is every folder.
        setup: Setup::Command {
            add: &["mcp", "add", "-s", "user", "lattice", "{bridge}"],
            remove: &["mcp", "remove", "-s", "user", "lattice"],
            state: State::Json(gemini_settings, "mcpServers"),
        },
        restart: false,
    },
    Agent {
        id: "agy",
        name: "Antigravity",
        command: Some("agy"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "lattice", "{bridge}"],
            remove: &["mcp", "remove", "lattice"],
            state: State::List(&["mcp", "list"]),
        },
        restart: false,
    },
    Agent {
        id: "copilot",
        name: "GitHub Copilot CLI",
        command: Some("copilot"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "lattice"],
            state: State::Json(copilot_config, "mcpServers"),
        },
        restart: false,
    },
    Agent {
        id: "droid",
        name: "Factory Droid",
        command: Some("droid"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "lattice", "{bridge}"],
            remove: &["mcp", "remove", "lattice"],
            state: State::Json(droid_config, "mcpServers"),
        },
        restart: false,
    },
    Agent {
        id: "amp",
        name: "Amp",
        command: Some("amp"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "lattice"],
            state: State::Json(amp_settings, "amp.mcpServers"),
        },
        restart: false,
    },
    Agent {
        id: "qwen",
        name: "Qwen Code",
        command: Some("qwen"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "-s", "user", "lattice", "{bridge}"],
            remove: &["mcp", "remove", "-s", "user", "lattice"],
            state: State::Json(qwen_settings, "mcpServers"),
        },
        restart: false,
    },
    Agent {
        id: "devin",
        name: "Devin",
        command: Some("devin"),
        apps: &["Devin.app", "Windsurf.app"],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "-s", "user", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "-s", "user", "lattice"],
            state: State::List(&["mcp", "list"]),
        },
        restart: true,
    },
    Agent {
        id: "opencode",
        name: "opencode",
        command: Some("opencode"),
        apps: &[],
        folders: &[],
        // Its `mcp add` asks questions, so the file is edited instead.
        setup: Setup::File {
            path: opencode_config,
            format: Format::Json,
            servers: "mcp",
            entry: r#"{ "type": "local", "command": ["{bridge}"], "enabled": true }"#,
        },
        restart: false,
    },
    Agent {
        id: "claude-desktop",
        name: "Claude Desktop",
        command: None,
        apps: &["Claude.app"],
        folders: &[],
        setup: Setup::File {
            path: claude_desktop_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: STDIO,
        },
        restart: true,
    },
    Agent {
        id: "cursor",
        name: "Cursor",
        command: Some("cursor"),
        apps: &["Cursor.app"],
        folders: &[".cursor"],
        setup: Setup::File {
            path: cursor_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: STDIO,
        },
        restart: true,
    },
    Agent {
        id: "zed",
        name: "Zed",
        command: Some("zed"),
        apps: &["Zed.app", "Zed Preview.app"],
        folders: &[".config/zed"],
        setup: Setup::File {
            path: zed_settings,
            format: Format::Json,
            servers: "context_servers",
            entry: STDIO,
        },
        restart: false,
    },
    Agent {
        id: "goose",
        name: "Goose",
        command: Some("goose"),
        apps: &["Goose.app"],
        folders: &[".config/goose"],
        setup: Setup::File {
            path: goose_config,
            format: Format::Yaml,
            servers: "extensions",
            entry: "",
        },
        restart: false,
    },
    Agent {
        id: "cline",
        name: "Cline",
        command: None,
        apps: &[],
        folders: &["Library/Application Support/Code/User/globalStorage/saoudrizwan.claude-dev"],
        setup: Setup::File {
            path: cline_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: r#"{ "command": "{bridge}", "args": [], "disabled": false }"#,
        },
        restart: true,
    },
    Agent {
        id: "kiro",
        name: "Kiro",
        command: Some("kiro"),
        apps: &["Kiro.app"],
        folders: &[".kiro"],
        setup: Setup::File {
            path: kiro_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: STDIO,
        },
        restart: true,
    },
];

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
            || self.folders.iter().any(|folder| env.home.join(folder).exists())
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
        Some(fs::canonicalize(path.parent()?).ok()?.join(name))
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

/// The path every registration names, in the app's data folder.
pub fn link_path(data: &Path) -> PathBuf {
    data.join("bin").join(BRIDGE)
}

/// Point the link at `bridge`, the program inside the running app. Does
/// nothing when it already does; otherwise swaps it in one step, so an agent
/// starting at that moment finds a bridge either way.
#[cfg(unix)]
pub fn repoint(data: &Path, bridge: &Path) -> std::io::Result<()> {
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

/// `path` with the folder of the link in front, as a string for a child's
/// environment; `None` when that string is not valid text.
pub fn with_bin_on_path(data: &Path, path: Option<std::ffi::OsString>) -> Option<String> {
    let mut all = vec![data.join("bin")];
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
    let bridge = fs::canonicalize(bridge).unwrap_or_else(|_| bridge.to_path_buf());
    let mut found: Vec<(std::time::SystemTime, PathBuf, bool)> = super::session::FLAVOR_FOLDERS
        .iter()
        .filter_map(|folder| {
            let data = support.join(folder);
            let link = link_path(&data);
            let modified = fs::symlink_metadata(&link).ok()?.modified().ok()?;
            let leads_here = fs::canonicalize(&link).is_ok_and(|target| target == bridge);
            Some((modified, data, leads_here))
        })
        .collect();
    found.sort_by_key(|(modified, _, leads_here)| (*leads_here, *modified));
    found.pop().map(|(_, data, _)| data)
}

#[cfg(all(test, unix))]
#[path = "agents/tests.rs"]
mod tests;
