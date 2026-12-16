//! The agent lists, one per system, and where each agent keeps its files.
//! Each entry names the documentation its paths follow.

use std::path::PathBuf;

use super::{Agent, Env, Format, Root, Setup, State, places};

fn claude_json(env: &Env) -> PathBuf {
    match &env.claude_dir {
        Some(dir) => dir.join(".claude.json"),
        None => env.home.join(".claude.json"),
    }
}

fn codex_config(env: &Env) -> PathBuf {
    env.codex_home.clone().unwrap_or_else(|| env.home.join(".codex")).join("config.toml")
}

/// A file under the home folder.
macro_rules! home_file {
    ($name:ident, $($part:expr),+) => {
        fn $name(env: &Env) -> PathBuf {
            let mut path = env.home.clone();
            $(path.push($part);)+
            path
        }
    };
}

/// A file under [`Root::Config`].
macro_rules! config_file {
    ($name:ident, $($part:expr),+) => {
        fn $name(env: &Env) -> PathBuf {
            let mut path = env.config_dir.clone();
            $(path.push($part);)+
            path
        }
    };
}

home_file!(gemini_settings, ".gemini", "settings.json");
home_file!(qwen_settings, ".qwen", "settings.json");
home_file!(copilot_config, ".copilot", "mcp-config.json");
home_file!(droid_config, ".factory", "mcp.json");
home_file!(cursor_config, ".cursor", "mcp.json");
home_file!(kiro_config, ".kiro", "settings", "mcp.json");
home_file!(researchx_config, ".pi", "agent", "mcp.json");
// Amp, opencode, Zed and Goose keep `~/.config/<name>` on macOS and, as Node
// and Rust XDG libraries do, under the home folder on Windows; on Linux they
// follow `$XDG_CONFIG_HOME`, which `Root::Config` is there.
home_file!(amp_home, ".config", "amp", "settings.json");
config_file!(amp_xdg, "amp", "settings.json");
home_file!(opencode_home, ".config", "opencode", "opencode.json");
config_file!(opencode_xdg, "opencode", "opencode.json");
home_file!(zed_home, ".config", "zed", "settings.json");
config_file!(zed_xdg, "zed", "settings.json");
home_file!(goose_home, ".config", "goose", "config.yaml");
config_file!(goose_xdg, "goose", "config.yaml");
// Zed on Windows: %APPDATA%\Zed\settings.json.
config_file!(zed_appdata, "Zed", "settings.json");
// Goose on Windows: %APPDATA%\Block\goose\config\config.yaml.
config_file!(goose_appdata, "Block", "goose", "config", "config.yaml");
/// Claude Desktop's config. The installer on claude.ai/download installs an
/// MSIX package on Windows, which reads (through MSIX's file redirection)
/// `%LOCALAPPDATA%\Packages\Claude_<hash>\LocalCache\Roaming\Claude`
/// instead of `%APPDATA%\Claude` (anthropics/claude-code#26073). The package
/// folder is used when there is one, else the documented path.
fn claude_desktop_config(env: &Env) -> PathBuf {
    let folder = match places::starting_with(&env.packages_dir, "Claude_") {
        Some(package) => package.join("LocalCache").join("Roaming").join("Claude"),
        None => env.config_dir.join("Claude"),
    };
    folder.join("claude_desktop_config.json")
}
// Cline keeps its MCP settings in VS Code's global storage, under VS Code's
// user data folder: `Code/User` in `Root::Config` on all three systems.
config_file!(
    cline_config,
    "Code",
    "User",
    "globalStorage",
    "saoudrizwan.claude-dev",
    "settings",
    "cline_mcp_settings.json"
);

pub(super) const STDIO: &str = r#"{ "command": "{bridge}", "args": [] }"#;
const CLINE_ENTRY: &str = r#"{ "command": "{bridge}", "args": [], "disabled": false }"#;
pub(super) const CLINE_FOLDER: &str = "Code/User/globalStorage/saoudrizwan.claude-dev";

// --- Entries that are the same on every system ---------------------------
//
// Command-line agents that keep their files under the home folder on all
// three systems, so one entry serves each table.
// Sources: Claude Code https://code.claude.com/docs/en/settings
// (`~/.claude.json`, `CLAUDE_CONFIG_DIR`); Codex
// https://developers.openai.com/codex/config-basic (`~/.codex/config.toml`,
// `CODEX_HOME`); Gemini CLI https://geminicli.com/docs/cli/configuration/
// (`~/.gemini/settings.json`); GitHub Copilot CLI
// https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers
// (`~/.copilot/mcp-config.json`); Factory Droid
// https://docs.factory.ai/cli/configuration/mcp (`~/.factory/mcp.json`);
// Qwen Code https://qwenlm.github.io/qwen-code-docs/ (`~/.qwen/settings.json`).
// On Windows `~` is `%USERPROFILE%`.

const CLAUDE: Agent = Agent {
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
};
const CODEX: Agent = Agent {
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
};
const GEMINI: Agent = Agent {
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
};
/// Antigravity's CLI (https://antigravity.google/docs, MCP setup): its own
/// `mcp add`, and `mcp list` for whether Lattice is registered.
const AGY: Agent = Agent {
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
};
const COPILOT: Agent = Agent {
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
};
const DROID: Agent = Agent {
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
};
const QWEN: Agent = Agent {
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
};

// --- Entries that differ by system ---------------------------------------

/// Amp (https://ampcode.com/docs/cli/settings): `~/.config/amp/settings.json`,
/// `%USERPROFILE%\.config\amp\settings.json` on Windows.
const fn amp(path: fn(&Env) -> PathBuf) -> Agent {
    Agent {
        id: "amp",
        name: "Amp",
        command: Some("amp"),
        apps: &[],
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "lattice"],
            state: State::Json(path, "amp.mcpServers"),
        },
        restart: false,
    }
}

/// Devin CLI and the Windsurf app it ships with. Its `mcp` commands are the
/// ones https://cli.devin.ai/docs (MCP Configuration) describes; it has no
/// config file Lattice reads, so its own `mcp list` says whether Lattice is
/// registered.
const fn devin(apps: &'static [&'static str]) -> Agent {
    Agent {
        id: "devin",
        name: "Devin",
        command: Some("devin"),
        apps,
        folders: &[],
        setup: Setup::Command {
            add: &["mcp", "add", "-s", "user", "lattice", "--", "{bridge}"],
            remove: &["mcp", "remove", "-s", "user", "lattice"],
            state: State::List(&["mcp", "list"]),
        },
        restart: true,
    }
}

/// opencode (https://opencode.ai/docs/config/): `~/.config/opencode/
/// opencode.json`, `$XDG_CONFIG_HOME` honoured. Its `mcp add` asks
/// questions, so the file is edited instead.
const fn opencode(path: fn(&Env) -> PathBuf) -> Agent {
    Agent {
        id: "opencode",
        name: "opencode",
        command: Some("opencode"),
        apps: &[],
        folders: &[],
        setup: Setup::File {
            path,
            format: Format::Json,
            servers: "mcp",
            entry: r#"{ "type": "local", "command": ["{bridge}"], "enabled": true }"#,
        },
        restart: false,
    }
}

/// Claude Desktop, which has no Linux build. macOS:
/// `~/Library/Application Support/Claude/claude_desktop_config.json`;
/// Windows: `%APPDATA%\Claude\claude_desktop_config.json`, or the MSIX
/// package's file when there is one (see [`claude_desktop_config`]). Source for
/// the first two: the Model Context Protocol's "connect to local servers"
/// guide, https://modelcontextprotocol.io/docs/develop/connect-local-servers.
const fn claude_desktop(
    apps: &'static [&'static str], folders: &'static [(Root, &'static str)],
) -> Agent {
    Agent {
        id: "claude-desktop",
        name: "Claude Desktop",
        command: None,
        apps,
        folders,
        setup: Setup::File {
            path: claude_desktop_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: STDIO,
        },
        restart: true,
    }
}

/// Cursor (https://docs.cursor.com/context/model-context-protocol):
/// `~/.cursor/mcp.json`, `%USERPROFILE%\.cursor\mcp.json` on Windows.
const fn cursor(apps: &'static [&'static str]) -> Agent {
    Agent {
        id: "cursor",
        name: "Cursor",
        command: Some("cursor"),
        apps,
        folders: &[(Root::Home, ".cursor")],
        setup: Setup::File {
            path: cursor_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: STDIO,
        },
        restart: true,
    }
}

/// Zed (https://zed.dev/docs/configuring-zed): `~/.config/zed/settings.json`
/// on macOS and Linux (`$XDG_CONFIG_HOME` there), `%APPDATA%\Zed\settings.json`
/// on Windows. Its `zed` command returns at once, so it is not offered a
/// session.
const fn zed(
    command: Option<&'static str>, apps: &'static [&'static str],
    folders: &'static [(Root, &'static str)], path: fn(&Env) -> PathBuf,
) -> Agent {
    Agent {
        id: "zed",
        name: "Zed",
        command,
        apps,
        folders,
        setup: Setup::File { path, format: Format::Json, servers: "context_servers", entry: STDIO },
        restart: false,
    }
}

/// Goose (https://block.github.io/goose/docs/guides/config-files):
/// `~/.config/goose/config.yaml` on macOS and Linux (`$XDG_CONFIG_HOME`
/// there), `%APPDATA%\Block\goose\config\config.yaml` on Windows.
const fn goose(
    apps: &'static [&'static str], folders: &'static [(Root, &'static str)],
    path: fn(&Env) -> PathBuf,
) -> Agent {
    Agent {
        id: "goose",
        name: "Goose",
        command: Some("goose"),
        apps,
        folders,
        setup: Setup::File { path, format: Format::Yaml, servers: "extensions", entry: "" },
        restart: false,
    }
}

/// Cline, a VS Code extension, so it is found by its storage folder rather
/// than a program (https://docs.cline.bot/mcp/configuring-mcp-servers): macOS
/// `~/Library/Application Support/Code/User/globalStorage/
/// saoudrizwan.claude-dev/settings/cline_mcp_settings.json`, Windows
/// `%APPDATA%\Code\User\globalStorage\saoudrizwan.claude-dev\settings\
/// cline_mcp_settings.json`, Linux `~/.config/Code/User/…`.
const CLINE: Agent = Agent {
    id: "cline",
    name: "Cline",
    command: None,
    apps: &[],
    folders: &[(Root::Config, CLINE_FOLDER)],
    setup: Setup::File {
        path: cline_config,
        format: Format::Json,
        servers: "mcpServers",
        entry: CLINE_ENTRY,
    },
    restart: true,
};

/// Kiro (https://kiro.dev/docs/mcp/configuration/): user level
/// `~/.kiro/settings/mcp.json`, `%USERPROFILE%\.kiro\settings\mcp.json` on
/// Windows.
const fn kiro(apps: &'static [&'static str]) -> Agent {
    Agent {
        id: "kiro",
        name: "Kiro",
        command: Some("kiro"),
        apps,
        folders: &[(Root::Home, ".kiro")],
        setup: Setup::File {
            path: kiro_config,
            format: Format::Json,
            servers: "mcpServers",
            entry: STDIO,
        },
        restart: true,
    }
}

/// ResearchX (Pi CLI harness, optional BYO-agent): only detected when
/// `researchx` is on `PATH` or `~/.pi` exists; never bundled or required.
const RESEARCHX: Agent = Agent {
    id: "researchx",
    name: "ResearchX (Pi)",
    command: Some("researchx"),
    apps: &[],
    folders: &[(Root::Home, ".pi")],
    setup: Setup::File {
        path: researchx_config,
        format: Format::Json,
        servers: "mcpServers",
        entry: STDIO,
    },
    restart: false,
};

/// The agents on macOS, in the order the panel lists them.
pub const MACOS: &[Agent] = &[
    CLAUDE,
    CODEX,
    GEMINI,
    AGY,
    COPILOT,
    DROID,
    amp(amp_home),
    QWEN,
    devin(&["Devin.app", "Windsurf.app"]),
    opencode(opencode_home),
    claude_desktop(&["Claude.app"], &[]),
    cursor(&["Cursor.app"]),
    zed(Some("zed"), &["Zed.app", "Zed Preview.app"], &[(Root::Home, ".config/zed")], zed_home),
    goose(&["Goose.app"], &[(Root::Home, ".config/goose")], goose_home),
    CLINE,
    kiro(&["Kiro.app"]),
    RESEARCHX,
];

/// The agents on Windows. Programs are looked for where each installs for the
/// current user (`%LOCALAPPDATA%\Programs`, which `Env` lists first) or for
/// the machine (`%ProgramFiles%`).
pub const WINDOWS: &[Agent] = &[
    CLAUDE,
    CODEX,
    GEMINI,
    AGY,
    COPILOT,
    DROID,
    amp(amp_home),
    QWEN,
    devin(&["Windsurf/Windsurf.exe"]),
    opencode(opencode_home),
    claude_desktop(&[], &[(Root::Config, "Claude"), (Root::Packages, "Claude_*")]),
    cursor(&["cursor/Cursor.exe"]),
    zed(None, &["Zed/Zed.exe"], &[(Root::Config, "Zed")], zed_appdata),
    goose(&[], &[(Root::Config, "Block/goose")], goose_appdata),
    CLINE,
    kiro(&["Kiro/Kiro.exe"]),
    RESEARCHX,
];

/// The agents on Linux: no Claude Desktop (Anthropic ships none). Desktop
/// entries are looked for in `/usr/share/applications` and the account's own.
pub const LINUX: &[Agent] = &[
    CLAUDE,
    CODEX,
    GEMINI,
    AGY,
    COPILOT,
    DROID,
    amp(amp_xdg),
    QWEN,
    devin(&["windsurf.desktop"]),
    opencode(opencode_xdg),
    cursor(&["cursor.desktop"]),
    zed(Some("zed"), &["dev.zed.Zed.desktop", "zed.desktop"], &[(Root::Config, "zed")], zed_xdg),
    goose(&["goose.desktop"], &[(Root::Config, "goose")], goose_xdg),
    CLINE,
    kiro(&["kiro.desktop"]),
    RESEARCHX,
];

/// Every agent Lattice knows on the system this was built for.
#[cfg(target_os = "macos")]
pub const AGENTS: &[Agent] = MACOS;
#[cfg(windows)]
pub const AGENTS: &[Agent] = WINDOWS;
#[cfg(not(any(target_os = "macos", windows)))]
pub const AGENTS: &[Agent] = LINUX;
