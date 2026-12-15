//! The Python environments a project can use, for the language server and the
//! status bar's switcher.
//!
//! The default follows the Run button (`run_file::default_template`): a uv
//! project's own environment, else the project's `.venv` or `venv`, else the
//! `python3` the login shell finds. Conda, pyenv and uv-managed interpreters
//! are listed so a writer can choose them, but never picked for them.
//! A project's own environments are never run: a cloned repository chooses
//! what is in its folders, so their version is read from `pyvenv.cfg` or left
//! unknown. Only interpreters outside the project (the login shell's, conda's,
//! pyenv's, uv's) are asked for theirs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvKind {
    /// The environment of a project that has a `uv.lock`.
    Uv,
    /// A virtualenv folder in the project (`.venv`, `venv`).
    Venv,
    Conda,
    Pyenv,
    /// An interpreter uv installed (`uv python install`).
    UvManaged,
    /// The `python3` on the login shell's search path.
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonEnv {
    pub kind: EnvKind,
    /// What the writer calls it: `.venv`, `venv`, `base`, `3.12.4`, `system`.
    pub name: String,
    pub python: PathBuf,
    /// `3.12.4`, when it could be read.
    pub version: Option<String>,
    /// What `ty` should be given: `python` itself for a project's own
    /// environment, and `ty_interpreter(python)` for one outside it, resolved
    /// here (off the main thread, alongside `run_version`) rather than at
    /// every switch.
    pub ty: PathBuf,
}

impl PythonEnv {
    /// `Python 3.12 · .venv`, the status bar's text.
    pub fn label(&self) -> String {
        let minor: Option<String> =
            self.version.as_deref().map(|v| v.split('.').take(2).collect::<Vec<_>>().join("."));
        match minor {
            Some(version) => format!("Python {version} · {}", self.name),
            None => format!("Python · {}", self.name),
        }
    }
}

/// Where to look: the project, and the places an environment outside it may be.
#[derive(Clone, Debug, Default)]
pub struct Search {
    pub root: PathBuf,
    /// The login shell's search path, for `python3`.
    pub login_path: Option<String>,
    pub home: Option<PathBuf>,
    pub conda_prefix: Option<PathBuf>,
}

fn venv_python(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("Scripts").join("python.exe")
    } else {
        dir.join("bin").join("python")
    }
}

/// `version = 3.12.4` (venv, uv) or `version_info = 3.12.4.final.0` (older
/// virtualenv) in the `pyvenv.cfg` beside an environment's folder.
fn venv_version(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("pyvenv.cfg")).ok()?;
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        matches!(key.trim(), "version" | "version_info")
            .then(|| value.trim().split('.').take(3).collect::<Vec<_>>().join("."))
    })
}

/// What `python --version` prints, for an interpreter whose folder says nothing.
fn run_version(python: &Path) -> Option<String> {
    let output = Command::new(python)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    text.split_whitespace()
        .nth(1)
        .map(str::to_string)
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
}

fn uv_project(root: &Path) -> bool {
    root.join("uv.lock").is_file()
}

/// The path `ty`'s interpreter-to-environment resolution can read: a file
/// that sits in a `bin` folder next to a `lib` folder holding the stdlib
/// (what a venv, and most system installs, already look like). Some system
/// interpreters are relocated stubs that do not: macOS's Command Line Tools
/// ships `/usr/bin/python3` as a thin executable whose real `sys.prefix`
/// (and stdlib) sits elsewhere, under `.../Python3.framework/Versions/3.9`.
/// `ty` cannot follow that indirection, so for an interpreter outside a
/// project whose own path does not already fit the layout, ask it for its
/// real prefix and use the executable there instead, when that one exists.
pub fn ty_interpreter(python: &Path) -> PathBuf {
    let conventional = python
        .parent()
        .and_then(Path::parent)
        .map(|prefix| has_stdlib(&prefix.join("lib")))
        .unwrap_or(false);
    if conventional {
        return python.to_path_buf();
    }
    let Some(name) = python.file_name() else { return python.to_path_buf() };
    let Some(prefix) = run_prefix(python) else { return python.to_path_buf() };
    let candidate = prefix.join("bin").join(name);
    if candidate.is_file() {
        candidate
    } else {
        python.to_path_buf()
    }
}

/// Whether `lib` holds a Python standard library (a `pythonX.Y` folder), not
/// merely some unrelated `lib` directory: macOS keeps a generic `/usr/lib` of
/// system dylibs that exists whether or not `/usr/bin/python3` is a relocated
/// stub, so its bare existence cannot tell the two cases apart.
fn has_stdlib(lib: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(lib) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_str().is_some_and(|name| name.starts_with("python3")))
}

/// macOS's `/usr/bin/python3` is a shim that, without the Command Line Tools,
/// shows the "install developer tools" dialog on every run and cannot run
/// Python. `xcode-select -p` answers without prompting.
fn is_missing_developer_tools_shim(python: &Path) -> bool {
    cfg!(target_os = "macos")
        && python == Path::new("/usr/bin/python3")
        && !Command::new("/usr/bin/xcode-select")
            .arg("-p")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}

/// `sys.prefix`, for an interpreter outside the project (never run to learn
/// a project's own).
fn run_prefix(python: &Path) -> Option<PathBuf> {
    let output = Command::new(python)
        .args(["-c", "import sys; print(sys.prefix)"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// Every environment the project can use, the default first.
pub fn discover(search: &Search) -> Vec<PythonEnv> {
    let mut found: Vec<PythonEnv> = Vec::new();
    let push = |found: &mut Vec<PythonEnv>, env: PythonEnv| {
        if !found.iter().any(|known| known.python == env.python) {
            found.push(env);
        }
    };
    for name in [".venv", "venv"] {
        let dir = search.root.join(name);
        let python = venv_python(&dir);
        if python.is_file() {
            let kind = if name == ".venv" && uv_project(&search.root) {
                EnvKind::Uv
            } else {
                EnvKind::Venv
            };
            push(
                &mut found,
                PythonEnv {
                    kind,
                    name: name.into(),
                    version: venv_version(&dir),
                    ty: python.clone(),
                    python,
                },
            );
        }
    }
    let system = search.login_path.as_deref().and_then(|path| {
        let program = if cfg!(windows) { "python.exe" } else { "python3" };
        std::env::split_paths(path)
            .map(|dir| dir.join(program))
            .find(|python| python.is_file() && !is_missing_developer_tools_shim(python))
    });
    if let Some(python) = system {
        push(
            &mut found,
            PythonEnv {
                kind: EnvKind::System,
                name: "system".into(),
                version: run_version(&python),
                ty: ty_interpreter(&python),
                python,
            },
        );
    }
    let mut conda: Vec<PathBuf> = search.conda_prefix.iter().cloned().collect();
    if let Some(home) = &search.home {
        for base in ["miniconda3", "anaconda3", "miniforge3", "mambaforge"] {
            conda.push(home.join(base));
            conda.extend(subfolders(&home.join(base).join("envs")));
        }
    }
    for dir in conda {
        let python = if cfg!(windows) { dir.join("python.exe") } else { venv_python(&dir) };
        if python.is_file() {
            let name = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into());
            let name = if conda_is_base(&dir) { "base".to_string() } else { name };
            push(
                &mut found,
                PythonEnv {
                    kind: EnvKind::Conda,
                    name: format!("conda {name}"),
                    version: run_version(&python),
                    ty: ty_interpreter(&python),
                    python,
                },
            );
        }
    }
    if let Some(home) = &search.home {
        for dir in subfolders(&home.join(".pyenv").join("versions")) {
            let python = venv_python(&dir);
            if python.is_file() {
                let name = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into());
                push(
                    &mut found,
                    PythonEnv {
                        kind: EnvKind::Pyenv,
                        version: Some(name.clone())
                            .filter(|n| n.starts_with(|c: char| c.is_ascii_digit())),
                        name: format!("pyenv {name}"),
                        ty: ty_interpreter(&python),
                        python,
                    },
                );
            }
        }
        for dir in subfolders(&home.join(".local").join("share").join("uv").join("python")) {
            let python = if cfg!(windows) {
                dir.join("python.exe")
            } else {
                dir.join("bin").join("python3")
            };
            if python.is_file() {
                let name = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into());
                push(
                    &mut found,
                    PythonEnv {
                        kind: EnvKind::UvManaged,
                        version: run_version(&python),
                        name: format!("uv {}", name.split('-').nth(1).unwrap_or(&name)),
                        ty: ty_interpreter(&python),
                        python,
                    },
                );
            }
        }
    }
    // The default is what the Run button uses; the rest keep the order above.
    found.sort_by_key(|env| default_rank(env.kind));
    found
}

fn conda_is_base(dir: &Path) -> bool {
    dir.parent().and_then(|parent| parent.file_name()).is_none_or(|name| name != "envs")
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    folders
}

/// The Run button's order: uv's environment, a virtualenv, the login shell's
/// `python3`; anything else is only ever chosen.
fn default_rank(kind: EnvKind) -> u8 {
    match kind {
        EnvKind::Uv => 0,
        EnvKind::Venv => 1,
        EnvKind::System => 2,
        EnvKind::Conda | EnvKind::Pyenv | EnvKind::UvManaged => 3,
    }
}

/// The environment to use: `chosen` when it is still there, else the first
/// of `found` that the Run button's order accepts.
pub fn pick<'a>(found: &'a [PythonEnv], chosen: Option<&Path>) -> Option<&'a PythonEnv> {
    if let Some(chosen) = chosen {
        if let Some(env) = found.iter().find(|env| env.python == chosen) {
            return Some(env);
        }
    }
    found.iter().find(|env| default_rank(env.kind) < 3)
}

/// What a Python language server needs from the login shell: the search path
/// that finds `uv`, `conda` and `pyenv`'s shims, the package index and proxy
/// settings, and the variables that choose an interpreter or a cache. Empty
/// when the shell could not be read in time, which leaves the process on the
/// launch's own environment.
pub fn login_shell_python_environment() -> std::collections::BTreeMap<String, String> {
    fn wanted(name: &str) -> bool {
        const EXACT: [&str; 8] = [
            "PATH",
            "VIRTUAL_ENV",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "NO_PROXY",
            "http_proxy",
            "https_proxy",
            "no_proxy",
        ];
        const PREFIXES: [&str; 6] = ["UV_", "PIP_", "CONDA", "PYENV", "PYTHON", "SSL_"];
        EXACT.contains(&name) || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
    }
    #[cfg(unix)]
    return crate::synara::shell_env::read(
        &crate::terminal::login_shell(),
        crate::synara::shell_env::SHELL_TIMEOUT,
        wanted,
    )
    .unwrap_or_default();
    #[cfg(not(unix))]
    std::env::vars().filter(|(name, _)| wanted(name)).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn scratch() -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "lattice-python-env-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn venv(root: &Path, name: &str, version: &str) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/python"), "").unwrap();
        std::fs::write(dir.join("pyvenv.cfg"), format!("home = /usr/bin\nversion = {version}\n"))
            .unwrap();
        dir.join("bin/python")
    }

    fn executable(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::write(path, script).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A prefix `ty` can follow (`bin/python3` beside `lib/python3.9`), and
    /// its executable.
    fn real_prefix(root: &Path) -> (PathBuf, PathBuf) {
        let prefix = root.join("framework/Versions/3.9");
        std::fs::create_dir_all(prefix.join("bin")).unwrap();
        std::fs::create_dir_all(prefix.join("lib/python3.9")).unwrap();
        let python = prefix.join("bin/python3");
        executable(&python, "");
        (prefix, python)
    }

    /// An executable standing in for `python3 -c "import sys; print(sys.prefix)"`
    /// that reports `prefix`.
    fn reporting(path: &Path, prefix: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        executable(
            path,
            &format!(
                "#!/bin/sh\nif [ \"$2\" = \"import sys; print(sys.prefix)\" ]; then printf '%s\\n' '{}'; fi\n",
                prefix.display()
            ),
        );
    }

    fn search(root: &Path) -> Search {
        Search { root: root.into(), ..Search::default() }
    }

    #[test]
    fn a_uv_project_environment_comes_before_the_virtualenvs() {
        let root = scratch();
        let uv = venv(&root, ".venv", "3.12.4");
        venv(&root, "venv", "3.11.9");
        std::fs::write(root.join("uv.lock"), "").unwrap();
        let found = discover(&search(&root));
        assert_eq!(found[0].kind, EnvKind::Uv);
        assert_eq!(found[0].python, uv);
        assert_eq!(found[1].name, "venv");
        assert_eq!(found[0].label(), "Python 3.12 · .venv");
    }

    #[test]
    fn dot_venv_comes_before_venv_and_the_login_shells_python3_last() {
        let root = scratch();
        venv(&root, "venv", "3.11.9");
        let dot = venv(&root, ".venv", "3.12.4");
        let bin = scratch();
        std::fs::write(bin.join("python3"), "#!/bin/sh\necho Python 3.9.6\n").unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(bin.join("python3"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let found =
            discover(&Search { login_path: Some(bin.to_string_lossy().into()), ..search(&root) });
        let names: Vec<_> = found.iter().map(|env| env.name.as_str()).collect();
        assert_eq!(names, [".venv", "venv", "system"]);
        assert_eq!(found[0].python, dot);
        assert_eq!(found[2].version.as_deref(), Some("3.9.6"));
    }

    #[test]
    fn discover_resolves_the_system_interpreters_ty_path_up_front() {
        // `settle` (in `lattice-gpui`) must never resolve `ty` itself on the
        // main thread; `discover` does it here, off it, alongside
        // `run_version`, and keeps both on the found `PythonEnv`.
        let root = scratch();
        let (prefix, real_python) = real_prefix(&root);
        let stub = root.join("usr/bin/python3");
        reporting(&stub, &prefix);
        let found = discover(&Search {
            login_path: Some(root.join("usr/bin").to_string_lossy().into()),
            ..search(&root)
        });
        let system = found.iter().find(|env| env.kind == EnvKind::System).unwrap();
        assert_eq!(system.python, stub);
        assert_eq!(system.ty, real_python);
    }

    #[test]
    fn conda_and_pyenv_are_listed_but_not_picked_by_default() {
        let root = scratch();
        let home = scratch();
        let pyenv = venv(&home.join(".pyenv/versions"), "3.10.14", "3.10.14");
        let found = discover(&Search { home: Some(home.clone()), ..search(&root) });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, EnvKind::Pyenv);
        assert_eq!(found[0].python, pyenv);
        assert_eq!(pick(&found, None), None);
        assert_eq!(pick(&found, Some(&pyenv)).map(|env| env.name.as_str()), Some("pyenv 3.10.14"));
    }

    #[test]
    fn a_saved_choice_wins_until_its_interpreter_is_gone() {
        let root = scratch();
        venv(&root, ".venv", "3.12.4");
        let other = venv(&root, "venv", "3.11.9");
        let found = discover(&search(&root));
        assert_eq!(pick(&found, Some(&other)).unwrap().name, "venv");
        std::fs::remove_dir_all(root.join("venv")).unwrap();
        let found = discover(&search(&root));
        assert_eq!(pick(&found, Some(&other)).unwrap().name, ".venv");
    }

    #[test]
    fn a_projects_own_interpreter_is_never_run_to_learn_its_version() {
        let root = scratch();
        let python = venv(&root, ".venv", "3.12.4");
        std::fs::write(root.join(".venv/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
        let marker = root.join("ran");
        std::fs::write(&python, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
        let found = discover(&search(&root));
        assert_eq!(found[0].version, None);
        assert_eq!(found[0].ty, python);
        assert!(!marker.exists());
    }

    #[test]
    fn a_project_with_no_environment_has_none() {
        let root = scratch();
        assert_eq!(pick(&discover(&search(&root)), None), None);
    }

    #[test]
    fn a_conventional_interpreter_is_sent_to_ty_unchanged() {
        // It would report another prefix if asked; a `lib/python3.*` beside
        // it means it is never asked.
        let root = scratch();
        let (other, _) = real_prefix(&root);
        let python = root.join(".venv/bin/python3");
        reporting(&python, &other);
        std::fs::create_dir_all(root.join(".venv/lib/python3.12")).unwrap();
        assert_eq!(ty_interpreter(&python), python);
    }

    #[test]
    fn an_unrelated_lib_folder_beside_the_executable_does_not_count_as_conventional() {
        // macOS keeps a generic `/usr/lib` of system dylibs beside
        // `/usr/bin`, present whether or not `python3` there is a relocated
        // stub; its bare existence must not look like a Python prefix, or
        // the real resolution below is skipped and the stub goes to `ty`
        // unresolved.
        let root = scratch();
        std::fs::create_dir_all(root.join("usr/lib")).unwrap();
        std::fs::write(root.join("usr/lib/libSystem.dylib"), "").unwrap();
        let (prefix, real_python) = real_prefix(&root);
        let stub = root.join("usr/bin/python3");
        reporting(&stub, &prefix);
        assert_eq!(ty_interpreter(&stub), real_python);
    }

    #[test]
    fn a_relocated_stub_is_resolved_to_its_real_prefixs_executable() {
        // A stand-in for macOS's Command Line Tools python3: its own folder
        // has no sibling `lib`, but it reports a prefix that does have the
        // conventional `bin/<name>` ty can follow.
        let root = scratch();
        let (prefix, real_python) = real_prefix(&root);
        let stub = root.join("stub/bin/python3");
        reporting(&stub, &prefix);
        assert_eq!(ty_interpreter(&stub), real_python);
    }

    #[test]
    fn a_stub_with_no_resolvable_prefix_is_sent_as_is() {
        let root = scratch();
        std::fs::create_dir_all(root.join("stub/bin")).unwrap();
        let stub = root.join("stub/bin/python3");
        executable(&stub, "#!/bin/sh\nexit 1\n");
        assert_eq!(ty_interpreter(&stub), stub);
    }
}
