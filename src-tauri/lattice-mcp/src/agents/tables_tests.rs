//! The per-system agent lists: which agents each system has and where each
//! one's file is, read from a scratch account on whatever system runs this.

use super::*;

fn env(root: &Path) -> Env {
    Env {
        home: root.join("home"),
        config_dir: root.join("config"),
        packages_dir: root.join("packages"),
        path: vec![root.join("bin")],
        path_ext: places::path_ext(None),
        app_dirs: vec![root.join("apps")],
        claude_dir: None,
        codex_home: None,
        bridge: root.join("bridge"),
    }
}

fn file_path(agent: &Agent, env: &Env) -> PathBuf {
    match agent.setup {
        Setup::File { path, .. } => path(env),
        Setup::Command { state: State::Json(path, _) | State::Toml(path, _), .. } => path(env),
        Setup::Command { .. } => panic!("{} has no file", agent.id),
    }
}

fn agent<'a>(table: &'a [Agent], id: &str) -> Option<&'a Agent> {
    table.iter().find(|agent| agent.id == id)
}

// An agent a system has no build of is not listed there.
#[test]
fn claude_desktop_is_listed_on_macos_and_windows_only() {
    assert!(agent(MACOS, "claude-desktop").is_some());
    assert!(agent(WINDOWS, "claude-desktop").is_some());
    assert!(agent(LINUX, "claude-desktop").is_none());
    for table in [MACOS, WINDOWS, LINUX] {
        let mut ids: Vec<_> = table.iter().map(|agent| agent.id).collect();
        let listed = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), listed, "an agent is listed twice");
    }
}

// Windows config paths: `Root::Config` is `%APPDATA%`, and Cursor's is under
// the profile folder.
#[test]
fn windows_paths_are_the_documented_ones() {
    let root = tempfile::tempdir().unwrap();
    let env = env(root.path());
    let appdata = &env.config_dir;
    let check = |id: &str, expected: PathBuf| {
        assert_eq!(file_path(agent(WINDOWS, id).unwrap(), &env), expected, "{id}");
    };
    check("claude-desktop", appdata.join("Claude").join("claude_desktop_config.json"));
    check("cursor", env.home.join(".cursor").join("mcp.json"));
    check(
        "cline",
        appdata
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("saoudrizwan.claude-dev")
            .join("settings")
            .join("cline_mcp_settings.json"),
    );
    check("zed", appdata.join("Zed").join("settings.json"));
    check("goose", appdata.join("Block").join("goose").join("config").join("config.yaml"));
}

#[test]
fn linux_follows_the_xdg_config_folder_and_macos_the_dot_config_one() {
    let root = tempfile::tempdir().unwrap();
    let env = env(root.path());
    for id in ["zed", "amp", "opencode", "goose"] {
        let mac = file_path(agent(MACOS, id).unwrap(), &env);
        let linux = file_path(agent(LINUX, id).unwrap(), &env);
        assert!(mac.starts_with(env.home.join(".config")), "{id}: {mac:?}");
        assert!(linux.starts_with(&env.config_dir), "{id}: {linux:?}");
    }
}

// A Windows machine finds a command by the extensions it may have.
#[test]
fn a_cmd_shim_is_an_agent_on_windows_paths() {
    let root = tempfile::tempdir().unwrap();
    let env = env(root.path());
    fs::create_dir_all(&env.path[0]).unwrap();
    assert!(!agent(WINDOWS, "claude").unwrap().found(&env));
    fs::write(env.path[0].join("claude.cmd"), "").unwrap();
    assert!(agent(WINDOWS, "claude").unwrap().found(&env));
    assert_eq!(env.which("claude"), Some(env.path[0].join("claude.cmd")));
}

#[test]
fn a_program_is_found_by_its_installer_folder_or_its_config_folder() {
    let root = tempfile::tempdir().unwrap();
    let env = env(root.path());
    let cursor = agent(WINDOWS, "cursor").unwrap();
    assert!(!cursor.found(&env));
    fs::create_dir_all(env.app_dirs[0].join("cursor")).unwrap();
    fs::write(env.app_dirs[0].join("cursor").join("Cursor.exe"), "").unwrap();
    assert!(cursor.found(&env));
    let cline = agent(LINUX, "cline").unwrap();
    assert!(!cline.found(&env));
    fs::create_dir_all(env.config_dir.join(table::CLINE_FOLDER)).unwrap();
    assert!(cline.found(&env));
}

// Windows will not overwrite a running program but lets it be renamed, so the
// copied bridge moves the old file aside first, and the next start deletes it.
#[test]
fn a_copied_bridge_replaces_a_running_one_by_moving_it_aside() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let (v1, v2) = (root.path().join("v1"), root.path().join("v2"));
    fs::write(&v1, "first build").unwrap();
    fs::write(&v2, "second build").unwrap();
    let link = bin_dir(&data).join(BRIDGE);
    let folder = link.parent().unwrap();
    let retired = |folder: &Path| {
        fs::read_dir(folder)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(RETIRED))
            .count()
    };
    copy_to(&data, &v1, true).unwrap();
    assert_eq!(fs::read_to_string(&link).unwrap(), "first build");
    // Copying the same bytes again must not move the file aside: a recopy
    // would leave the moved file behind.
    copy_to(&data, &v1, true).unwrap();
    assert_eq!(retired(folder), 0, "the same bytes were copied again");

    copy_to(&data, &v2, true).unwrap();
    assert_eq!(fs::read_to_string(&link).unwrap(), "second build");
    assert_eq!(retired(folder), 1);
    copy_to(&data, &v2, true).unwrap();
    assert_eq!(retired(folder), 0, "the next start left the moved-aside file");
    assert_eq!(fs::read_to_string(&link).unwrap(), "second build");
}

#[test]
fn a_copied_bridge_replaces_in_one_step_where_files_in_use_can_be_replaced() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let (v1, v2) = (root.path().join("v1"), root.path().join("v2"));
    fs::write(&v1, "first build").unwrap();
    fs::write(&v2, "second build").unwrap();
    copy_to(&data, &v1, false).unwrap();
    copy_to(&data, &v2, false).unwrap();
    let folder = bin_dir(&data);
    assert_eq!(fs::read_to_string(folder.join(BRIDGE)).unwrap(), "second build");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "something was left beside the bridge");
}

// An MSIX install's package folder holds the file Claude Desktop reads;
// without one, `%APPDATA%` does.
#[test]
fn claude_desktop_on_windows_uses_the_msix_package_folder_when_there_is_one() {
    let root = tempfile::tempdir().unwrap();
    let env = env(root.path());
    let desktop = agent(WINDOWS, "claude-desktop").unwrap();
    assert!(!desktop.found(&env));
    assert_eq!(
        file_path(desktop, &env),
        env.config_dir.join("Claude").join("claude_desktop_config.json")
    );
    let package = env.packages_dir.join("Claude_pzs8sxrjxfjjc");
    fs::create_dir_all(&package).unwrap();
    assert!(desktop.found(&env), "a package with no folder under APPDATA is still installed");
    let expected = package
        .join("LocalCache")
        .join("Roaming")
        .join("Claude")
        .join("claude_desktop_config.json");
    assert_eq!(file_path(desktop, &env), expected);
    desktop.connect(&env).unwrap();
    assert!(fs::read_to_string(&expected).unwrap().contains("\"lattice\""));
    assert!(!env.config_dir.join("Claude").exists());
    assert_eq!(desktop.status(&env), Status::Connected);
}
