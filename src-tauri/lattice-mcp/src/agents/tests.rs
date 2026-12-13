use std::{
    os::unix::fs::PermissionsExt as _,
    process::Command,
    time::{Duration, Instant},
};

use super::*;

/// A scratch account: a home, a folder of commands, and the stable link.
struct Scratch {
    dir: tempfile::TempDir,
    env: Env,
}

fn scratch() -> Scratch {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let bin = dir.path().join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let bridge = dir.path().join("data/bin").join(BRIDGE);
    let env = Env {
        home: home.clone(),
        config_dir: dir.path().join("config"),
        packages_dir: PathBuf::new(),
        path: vec![bin],
        path_ext: Vec::new(),
        app_dirs: vec![dir.path().join("Applications")],
        claude_dir: None,
        codex_home: None,
        bridge,
    };
    Scratch { dir, env }
}

fn script(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A `claude` that keeps its servers in `$HOME/.claude.json` the way the
/// real one does for `--scope user`, and logs each call.
fn fake_claude(scratch: &Scratch) {
    script(
        &scratch.env.path[0],
        "claude",
        r#"echo "$@" >> "$HOME/calls"
case "$2" in
add) printf '{"mcpServers":{"lattice":{"type":"stdio","command":"%s","args":[]}}}' "$7" > "$HOME/.claude.json";;
remove) printf '{"mcpServers":{}}' > "$HOME/.claude.json";;
esac"#,
    );
}

fn calls(scratch: &Scratch) -> usize {
    fs::read_to_string(scratch.env.home.join("calls")).map_or(0, |text| text.lines().count())
}

// The plan's done criteria: Connect registers at user scope, a second Connect
// changes nothing and runs nothing, and Remove takes it back out.
#[test]
fn an_agents_own_command_connects_once_and_removes() {
    let scratch = scratch();
    fake_claude(&scratch);
    let claude = find("claude").unwrap();
    assert!(claude.found(&scratch.env));
    assert_eq!(claude.status(&scratch.env), Status::NotConnected);
    claude.connect(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::Connected);
    assert_eq!(calls(&scratch), 1);
    let first = fs::read(scratch.env.home.join(".claude.json")).unwrap();
    claude.connect(&scratch.env).unwrap();
    assert_eq!(calls(&scratch), 1, "connecting twice ran the command again");
    assert_eq!(fs::read(scratch.env.home.join(".claude.json")).unwrap(), first);
    claude.remove(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::NotConnected);
    claude.remove(&scratch.env).unwrap();
    assert_eq!(calls(&scratch), 2, "removing what is not there ran the command");
    let line = fs::read_to_string(scratch.env.home.join("calls")).unwrap();
    assert!(line.starts_with("mcp add --scope user lattice -- "), "{line}");
}

// A registration an older Lattice made, naming a path inside the app, is
// shown as pointing elsewhere and replaced by Connect.
#[test]
fn a_registration_pointing_elsewhere_is_replaced() {
    let scratch = scratch();
    fake_claude(&scratch);
    fs::write(
        scratch.env.home.join(".claude.json"),
        r#"{"mcpServers":{"lattice":{"command":"/Applications/Lattice.app/Contents/MacOS/lattice-mcp-bridge"}}}"#,
    )
    .unwrap();
    let claude = find("claude").unwrap();
    assert!(matches!(claude.status(&scratch.env), Status::Elsewhere(_)));
    claude.connect(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::Connected);
}

// The link resolves to the bundle's bridge, so a registration that names the
// bundle's copy must not read as connected, or it is never moved to the link.
#[test]
fn a_registration_naming_the_apps_own_copy_is_moved_to_the_link() {
    let scratch = scratch();
    fake_claude(&scratch);
    let bundle = scratch.dir.path().join("Lattice.app/Contents/MacOS");
    fs::create_dir_all(&bundle).unwrap();
    let inside = bundle.join(BRIDGE);
    fs::write(&inside, "").unwrap();
    fs::create_dir_all(scratch.env.bridge.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&inside, &scratch.env.bridge).unwrap();
    fs::write(
        scratch.env.home.join(".claude.json"),
        format!(r#"{{"mcpServers":{{"lattice":{{"command":"{}"}}}}}}"#, inside.display()),
    )
    .unwrap();
    let claude = find("claude").unwrap();
    assert!(matches!(claude.status(&scratch.env), Status::Elsewhere(_)));
    claude.connect(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::Connected);
    let text = fs::read_to_string(scratch.env.home.join(".claude.json")).unwrap();
    assert!(text.contains(&*scratch.env.bridge.to_string_lossy()), "{text}");
}

// A config that exists and cannot be read is not an empty one.
#[test]
fn a_config_that_cannot_be_read_as_text_is_not_overwritten() {
    let scratch = scratch();
    let path = scratch.env.home.join(".cursor/mcp.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    let error = find("cursor").unwrap().connect(&scratch.env).unwrap_err();
    assert!(error.contains("can't read"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), [0xff, 0xfe, 0x00]);
}

// A refused edit says what to paste in: the named entry, in the file's own
// language.
#[test]
fn a_refused_edit_gives_the_entry_to_paste() {
    let scratch = scratch();
    let path = scratch.env.home.join(".kiro/settings/mcp.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ \"mcpServers\": [").unwrap();
    let error = find("kiro").unwrap().connect(&scratch.env).unwrap_err();
    assert!(error.contains("\"lattice\": { \"command\": \""), "{error}");
}

// A background process that keeps the output open does not
// hold a command up past its own end.
#[test]
fn a_leftover_process_holding_the_output_does_not_hang_a_command() {
    let mut command = Command::new("sh");
    command.args(["-c", "(sleep 20 &) ; echo done"]);
    let started = Instant::now();
    let output = run_command(command, Duration::from_secs(10)).unwrap();
    assert_eq!(output.trim(), "done");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
}

#[test]
fn a_command_past_its_limit_is_stopped() {
    let mut command = Command::new("sleep");
    command.arg("20");
    let error = run_command(command, Duration::from_millis(300)).unwrap_err();
    assert!(error.contains("did not finish"), "{error}");
}

// Codex starts a server with a short list of variables, so
// the table Lattice adds names the one that marks the Agent panel's own run.
#[test]
fn codex_is_told_to_hand_the_panel_variable_to_the_bridge() {
    let scratch = scratch();
    script(
        &scratch.env.path[0],
        "codex",
        r#"mkdir -p "$HOME/.codex"
case "$2" in
add) printf '[mcp_servers.lattice]\ncommand = "%s"\n' "$5" > "$HOME/.codex/config.toml";;
remove) : > "$HOME/.codex/config.toml";;
esac"#,
    );
    let codex = find("codex").unwrap();
    codex.connect(&scratch.env).unwrap();
    let text = fs::read_to_string(scratch.env.home.join(".codex/config.toml")).unwrap();
    assert!(text.contains("env_vars = [\"LATTICE_AGENT_PANEL\"]"), "{text}");
    assert_eq!(codex.status(&scratch.env), Status::Connected);
}

// A command that fails says why and leaves the agent unconnected.
#[test]
fn a_failing_command_is_reported() {
    let scratch = scratch();
    script(&scratch.env.path[0], "codex", "echo 'no such option' >&2; exit 2");
    let error = find("codex").unwrap().connect(&scratch.env).unwrap_err();
    assert!(error.contains("no such option"), "{error}");
}

#[test]
fn an_agent_that_is_not_installed_is_not_found() {
    let scratch = scratch();
    assert!(!find("claude").unwrap().found(&scratch.env));
    let cursor = find("cursor").unwrap();
    fs::create_dir_all(scratch.env.app_dirs[0].join(cursor.apps[0])).unwrap();
    assert!(cursor.found(&scratch.env));
    assert!(!find("zed").unwrap().found(&scratch.env));
}

// A config-file agent: its other settings, comments included, are untouched,
// a copy of the file is left beside it, and Remove gives the file back.
#[test]
fn a_config_file_agent_is_edited_in_place_and_restored() {
    let scratch = scratch();
    let zed = find("zed").unwrap();
    let Setup::File { path, .. } = zed.setup else { unreachable!("Zed is a config-file agent") };
    let path = path(&scratch.env);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "// Zed settings\n{\n  \"theme\": \"One Dark\", // mine\n  \"context_servers\": {\n    \"other\": { \"command\": \"x\" }\n  }\n}\n";
    fs::write(&path, original).unwrap();
    assert!(zed.found(&scratch.env));
    zed.connect(&scratch.env).unwrap();
    let connected = fs::read_to_string(&path).unwrap();
    assert!(connected.contains("// mine") && connected.contains("// Zed settings"));
    assert!(connected.contains(&*scratch.env.bridge.to_string_lossy()));
    assert_eq!(
        fs::read_to_string(path.with_file_name("settings.json.lattice-backup")).unwrap(),
        original
    );
    zed.connect(&scratch.env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), connected);
    zed.remove(&scratch.env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

// Zed's file with something the editor cannot read is refused, not rewritten.
#[test]
fn a_config_file_that_cannot_be_read_is_left_alone() {
    let scratch = scratch();
    let path = scratch.env.home.join(".kiro/settings/mcp.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ \"mcpServers\": [").unwrap();
    let error = find("kiro").unwrap().connect(&scratch.env).unwrap_err();
    assert!(error.contains("can't be edited safely"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ \"mcpServers\": [");
}

#[test]
fn a_missing_config_file_is_created_with_its_folders() {
    let scratch = scratch();
    fs::create_dir_all(scratch.env.home.join(".cursor")).unwrap();
    let cursor = find("cursor").unwrap();
    cursor.connect(&scratch.env).unwrap();
    assert_eq!(cursor.status(&scratch.env), Status::Connected);
    cursor.remove(&scratch.env).unwrap();
    assert_eq!(cursor.status(&scratch.env), Status::NotConnected);
}

// macOS: the link follows the app, and is left alone when it did not move.
#[cfg(target_os = "macos")]
#[test]
fn the_link_follows_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a/bridge"), dir.path().join("b/bridge"));
    for bridge in [&first, &second] {
        fs::create_dir_all(bridge.parent().unwrap()).unwrap();
        fs::write(bridge, "").unwrap();
    }
    let data = dir.path().join("data");
    repoint(&data, &first).unwrap();
    assert_eq!(fs::read_link(link_path(&data)).unwrap(), first);
    repoint(&data, &second).unwrap();
    assert_eq!(fs::read_link(link_path(&data)).unwrap(), second);
    assert_eq!(
        data_folder_for(&second, dir.path()),
        None,
        "a data folder is found only under a known app folder name"
    );
    let known = dir.path().join(super::super::session::FLAVOR_FOLDERS[0]);
    repoint(&known, &second).unwrap();
    assert_eq!(data_folder_for(&second, dir.path()), Some(known));
}

// Linux: the stable path is a copy of the running app's bridge, replaced when
// the app (an AppImage, mounted anew each start) brings a different one.
#[cfg(not(target_os = "macos"))]
#[test]
fn the_copy_follows_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a/bridge"), dir.path().join("b/bridge"));
    for (bridge, body) in [(&first, "one"), (&second, "two")] {
        fs::create_dir_all(bridge.parent().unwrap()).unwrap();
        fs::write(bridge, body).unwrap();
    }
    let data = dir.path().join("data");
    repoint(&data, &first).unwrap();
    assert_eq!(fs::read_to_string(link_path(&data)).unwrap(), "one");
    assert!(fs::symlink_metadata(link_path(&data)).unwrap().is_file());
    repoint(&data, &second).unwrap();
    assert_eq!(fs::read_to_string(link_path(&data)).unwrap(), "two");
    assert_eq!(
        data_folder_for(&second, dir.path()),
        None,
        "a data folder is found only under a known app folder name"
    );
    let known = dir.path().join(super::super::session::FLAVOR_FOLDERS[0]);
    repoint(&known, &second).unwrap();
    assert_eq!(data_folder_for(&second, dir.path()), Some(known));
}

// A Codex registered before the variable was named still gets it on the next
// Connect, and the file is left alone once it has it.
#[test]
fn a_codex_registered_without_the_panel_variable_gets_it() {
    let scratch = scratch();
    script(&scratch.env.path[0], "codex", "exit 9");
    let path = scratch.env.home.join(".codex/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        format!("[mcp_servers.lattice]\ncommand = \"{}\"\n", scratch.env.bridge.display()),
    )
    .unwrap();
    let codex = find("codex").unwrap();
    assert_eq!(codex.status(&scratch.env), Status::Connected);
    codex.connect(&scratch.env).unwrap();
    let once = fs::read_to_string(&path).unwrap();
    assert!(once.contains("env_vars = [\"LATTICE_AGENT_PANEL\"]"), "{once}");
    codex.connect(&scratch.env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), once);
}

// What is copied for an agent Lattice has no entry for pastes under its
// servers object as it is.
#[test]
fn the_entry_to_copy_is_a_named_member() {
    let entry = generic_entry(Path::new("/a b/lattice-mcp-bridge"));
    let parsed: Value = serde_json::from_str(&format!("{{{entry}}}")).unwrap();
    assert_eq!(parsed["lattice"]["command"], "/a b/lattice-mcp-bridge");
}

#[test]
fn what_to_paste_is_in_the_files_own_language() {
    let json = paste_in(Format::Json, "mcpServers", STDIO, "/a b/bridge");
    assert!(
        json.ends_with(
            r#"under "mcpServers": "lattice": { "command": "/a b/bridge", "args": [] }"#
        ),
        "{json}"
    );
    let yaml = paste_in(Format::Yaml, "extensions", "", "/a b/bridge");
    assert!(yaml.starts_with("under extensions:\n  lattice:\n    enabled: true"), "{yaml}");
    assert!(yaml.contains("cmd: \"/a b/bridge\""), "{yaml}");
}
