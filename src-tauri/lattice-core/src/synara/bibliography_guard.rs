//! The bibliography write guard the agent sidecar runs inside.
//!
//! The prompt tells providers to use Lattice's bibliography tools, but prompt
//! text is not an authorization boundary. The complete sidecar runs inside one
//! guard, so in-process agents, provider CLIs, scripts, and delayed
//! descendants all inherit the same .bib write denial; the trusted parent app
//! brokers the three allowed bibliography mutations. On macOS the guard is a
//! Seatbelt profile. On Linux it is bubblewrap with a FUSE file system that
//! refuses bibliography changes by name (`linux`, `layout`, `name_filter`), where the
//! system has both. Anywhere else (Windows, a Linux system without what the
//! sandbox needs, a project in a folder the sandbox leaves open) the agent
//! runs without a sandbox, and each turn's bibliographies are kept by review
//! instead (`crate::bib_turn_guard`): [`Guard::Review`] carries why.

#[cfg(target_os = "linux")]
mod layout;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "linux")]
mod name_filter;

use std::path::Path;
use std::process::Command;

/// How the `.bib` files are kept from the agent's direct writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Guard {
    /// The sidecar runs in a sandbox that refuses them.
    Sandbox,
    /// It does not, for the reason given: changes it makes to them are put
    /// back at the end of each turn and left to the writer.
    Review(&'static str),
}

impl Guard {
    pub(super) fn name(self) -> &'static str {
        match self {
            Guard::Sandbox => "sandbox",
            Guard::Review(_) => "review",
        }
    }

    pub(super) fn reason(self) -> Option<&'static str> {
        match self {
            Guard::Sandbox => None,
            Guard::Review(reason) => Some(reason),
        }
    }
}

/// The guard for a sidecar started now. A system the sandbox cannot start on
/// is the only reason for the sidecar itself to run without it.
pub(super) fn guard(home_dir: &Path) -> Guard {
    missing(home_dir).map_or(Guard::Sandbox, Guard::Review)
}

#[cfg(target_os = "macos")]
pub(crate) const BIBLIOGRAPHY_SANDBOX_PROFILE: &str = concat!(
    "(version 1)\n",
    "(allow default)\n",
    "(deny file-write* (regex #\".*[.][bB][iI][bB]$\"))",
);
/// Why there is no sandbox on a platform that has none: English for logs;
/// the agent surfaces show their own localized notice.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) const MISSING: &str = "This platform has no sandbox for the built-in agent. Lattice \
     puts back any change it makes to a bibliography (.bib) file at the end of each turn, and \
     asks you before keeping one.";

/// The `unsupported` state's message where there is neither a sandbox nor a
/// bundled service to run without one: English for logs and copied reports.
pub(super) const NOT_BUNDLED: &str =
    "This build of Lattice does not include the built-in agent's service.";

/// Why this system cannot keep the sidecar from writing `.bib` files itself,
/// if it cannot. Without the sandbox the agent could write unverified
/// references straight into a bibliography, so it runs under review. `home_dir` is
/// the sidecar's own, which the writer's opt-ins are kept beside
/// (`guard_options`).
pub(super) fn missing(home_dir: &Path) -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    return linux::missing(super::guard_options::GuardOptions::load(home_dir));
    #[cfg(not(target_os = "linux"))]
    let _ = home_dir;
    #[cfg(target_os = "macos")]
    return None;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    return Some(MISSING);
}

/// Whether this system cannot keep the sandbox from the host's abstract
/// sockets, so the agent runs only with reduced isolation. Only the Linux
/// guard has the question.
pub(super) fn lacks_socket_scope() -> bool {
    #[cfg(target_os = "linux")]
    return linux::lacks_socket_scope();
    #[cfg(not(target_os = "linux"))]
    return false;
}

/// Why the sandbox does not cover the project at `workspace`, if it does not:
/// its bibliographies are kept by review instead. `home_dir` is the sidecar's own.
pub(super) fn unguarded(workspace: &Path, home_dir: &Path) -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    return linux::unguarded(workspace, home_dir);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (workspace, home_dir);
        None
    }
}

/// Whether the sidecar sees Lattice's process, to stop when it is gone. The
/// Linux sandbox has its own process table, and ends with the guard instead.
pub(super) fn sees_lattice(guard: Guard) -> bool {
    !cfg!(target_os = "linux") || guard != Guard::Sandbox
}

/// The process ID the sidecar reports as its own, for the child Lattice
/// started. In the Linux sandbox's process table bubblewrap is 1 and the
/// service it starts is always 2.
pub(super) fn sidecar_pid(child: &std::process::Child, guard: Guard) -> u32 {
    if cfg!(target_os = "linux") && guard == Guard::Sandbox {
        2
    } else {
        child.id()
    }
}

/// The sidecar's launch: `node` alone under review, else inside the sandbox.
pub(super) fn command(
    guard: Guard, node: &Path, home_dir: &Path, executable: &Path,
) -> Result<Command, String> {
    match guard {
        Guard::Review(_) => Ok(Command::new(node)),
        Guard::Sandbox => sandboxed_command(node, home_dir, executable),
    }
}

/// `node` inside the sandbox, with Lattice's own `ps`
/// replacement (`process_inspector`), which works only inside it.
#[cfg(target_os = "macos")]
fn sandboxed_command(node: &Path, home_dir: &Path, executable: &Path) -> Result<Command, String> {
    let inspector = crate::process_inspector::install_launcher(home_dir, executable)?;
    crate::process_inspector::verify_launcher(&inspector)?;
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command
        .arg("-p")
        .arg(BIBLIOGRAPHY_SANDBOX_PROFILE)
        .arg(node)
        // Children inherit this profile. A second sandbox-exec can fail
        // sandbox_apply on older macOS before Codex even starts.
        .env("LATTICE_BIBLIOGRAPHY_SANDBOX", "1")
        .env("SYNARA_PROCESS_PS_PATH", inspector);
    Ok(command)
}

/// The sidecar's launch: `node` inside bubblewrap and the name filter.
#[cfg(target_os = "linux")]
use linux::command as sandboxed_command;

/// No sandbox exists here, so the guard is always [`Guard::Review`].
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn sandboxed_command(
    _node: &Path, _home_dir: &Path, _executable: &Path,
) -> Result<Command, String> {
    Err(MISSING.to_string())
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    /// Intent: LATT-282 agent-fallback. Under review the sidecar is plain
    /// `node`: no sandbox program, and no claim to the provider CLIs that a
    /// sandbox already protects `.bib` files.
    #[test]
    fn under_review_the_sidecar_is_started_without_a_sandbox() {
        let node = Path::new("/opt/lattice/node");
        let command =
            command(Guard::Review("why"), node, Path::new("/home"), Path::new("/exe")).unwrap();
        assert_eq!(command.get_program(), node.as_os_str());
        assert_eq!(command.get_args().count(), 0);
        assert!(command.get_envs().all(|(name, _)| name != "LATTICE_BIBLIOGRAPHY_SANDBOX"));
        assert!(sees_lattice(Guard::Review("why")));
    }

    /// Intent: LATT-282 agent-fallback; macOS keeps its Seatbelt launch.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_macos_the_sandbox_launch_is_seatbelt() {
        use std::os::unix::fs::PermissionsExt;
        let home = crate::test_support::TempDir::new("guard-launch");
        // The launch first checks the app's own process inspector, which a
        // test binary is not: this stands in with the line it prints.
        let app = home.join("app");
        std::fs::write(&app, "#!/bin/sh\necho \"$3 lattice-process:\"\n").unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let node = Path::new("/opt/lattice/node");
        let command = command(Guard::Sandbox, node, &home, &app).unwrap();
        assert_eq!(command.get_program(), "/usr/bin/sandbox-exec");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["-p", BIBLIOGRAPHY_SANDBOX_PROFILE, "/opt/lattice/node"]);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;
    use std::path::PathBuf;
    use std::thread;
    use std::time::Duration;

    fn run_bibliography_sandbox(script: &str, args: &[&PathBuf]) -> bool {
        Command::new("/usr/bin/sandbox-exec")
            .args(["-p", BIBLIOGRAPHY_SANDBOX_PROFILE, "/bin/sh", "-c", script, "sandbox-test"])
            .args(args)
            .status()
            .expect("run sandboxed command")
            .success()
    }

    #[test]
    fn bibliography_sandbox_blocks_direct_and_indirect_bib_writes() {
        let root = TempDir::new("bib-sandbox");
        let path = |name: &str| root.join(name);
        let (bibliography, uppercase, ordinary) = (
            root.write("references.bib", "original"),
            root.write("OTHER.BIB", "uppercase"),
            root.write("ordinary.txt", "ordinary"),
        );
        let (replacement, renamed, alias) =
            (path("replacement.tmp"), path("renamed.tmp"), path("alias.txt"));
        let (bib_alias, hardlink_alias) = (path("alias.bib"), path("hardlink.txt"));
        crate::test_support::symlink(&bibliography, &alias).expect("symlink to bibliography");

        let attempts: [(&str, &[&PathBuf]); 9] = [
            ("printf changed >> \"$1\"", &[&bibliography]),
            ("printf changed > \"$1\"", &[&bibliography]),
            ("rm \"$1\"", &[&bibliography]),
            ("printf replacement > \"$1\" && mv -f \"$1\" \"$2\"", &[&replacement, &bibliography]),
            (
                "mv \"$1\" \"$2\" && printf changed > \"$2\" && mv \"$2\" \"$1\"",
                &[&bibliography, &renamed],
            ),
            ("printf changed > \"$1\"", &[&uppercase]),
            ("ln \"$1\" \"$2\" && printf changed > \"$2\"", &[&bibliography, &hardlink_alias]),
            ("printf changed > \"$1\"", &[&alias]),
            ("ln -s \"$1\" \"$2\" && printf changed > \"$2\"", &[&ordinary, &bib_alias]),
        ];
        for (script, args) in attempts {
            assert!(!run_bibliography_sandbox(script, args), "sandbox allowed: {script}");
        }

        assert_eq!(fs::read_to_string(&bibliography).unwrap(), "original");
        assert_eq!(fs::read_to_string(&uppercase).unwrap(), "uppercase");
        assert!(run_bibliography_sandbox("printf changed > \"$1\"", &[&ordinary]));
        assert_eq!(fs::read_to_string(&ordinary).unwrap(), "changed");

        // Background descendants that outlive the sandboxed shell inherit it.
        assert!(run_bibliography_sandbox(
            "(sleep 0.05; printf changed > \"$1\") >/dev/null 2>&1 &",
            &[&bibliography],
        ));
        thread::sleep(Duration::from_millis(150));
        assert_eq!(fs::read_to_string(&bibliography).unwrap(), "original");
    }

    /// The broker writes a bibliography through a temporary beside it and
    /// renames that over the `.bib`. Seatbelt decides on the path when a file
    /// is opened, so a sandboxed process that opened the temporary while it
    /// had an ordinary name would keep writing through that descriptor into
    /// the real bibliography after the rename. The temporary must already be
    /// a name the guard refuses.
    #[test]
    fn bibliography_sandbox_cannot_write_through_the_brokers_temporary() {
        let root = TempDir::new("bib-sandbox-temporary");
        root.write("references.bib", "original");
        let ready = root.join("ready.txt");
        // Polls for the temporary, opens it for writing, waits for the rename
        // to take it away, then writes through the descriptor it still holds.
        let script = r#"
            : > "$2"
            while :; do
              for f in "$1"/.lattice-*; do
                [ -e "$f" ] || continue
                if (
                  exec 3<>"$f" || exit 1
                  while [ -e "$f" ]; do :; done
                  printf INJECTED >&3
                ) 2>/dev/null; then exit 0; fi
              done
            done
        "#;
        let mut agent = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", BIBLIOGRAPHY_SANDBOX_PROFILE, "/bin/sh", "-c", script, "sandbox-test"])
            .arg(&*root)
            .arg(&ready)
            .spawn()
            .expect("run sandboxed command");
        while !ready.exists() {
            thread::sleep(Duration::from_millis(5));
        }
        // Large enough that the temporary exists for a while on every write.
        let mut payload = b"@misc{broker,}\n".to_vec();
        payload.resize(16 << 20, b'%');
        let project = crate::project_fs::ProjectDir::open(&root).unwrap();
        let mut injected = false;
        for _ in 0..8 {
            project.atomic_write("references.bib", &payload).unwrap();
            thread::sleep(Duration::from_millis(50));
            if let Some(status) = agent.try_wait().unwrap() {
                injected = status.success();
                break;
            }
        }
        let _ = agent.kill();
        let _ = agent.wait();

        let written = fs::read(root.join("references.bib")).unwrap();
        assert!(written == payload, "the bibliography changed behind the guard");
        assert!(!injected, "the sandboxed process wrote through the broker's temporary");
    }
}
