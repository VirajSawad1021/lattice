//! Python code help in the project window: the `ty` language server, which
//! interpreter it reads packages from, and what the status bar says of both.
//!
//! One server runs per project window. It starts when the first `.py` file
//! opens and stops with the project (`LspHost`). Which interpreter it reads
//! follows the Run button (`lattice_core::python_env`): the writer's own
//! choice, kept in the app's settings by project folder, else a uv project's
//! environment, `.venv`, `venv`, or the login shell's `python3`.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Task};
use lattice_core::{
    commands::{PAPER_TOOLS_MISSING, python_server_launch, ruff_server_launch},
    python_env::login_shell_python_environment,
    python_env::{PythonEnv, Search, discover, pick},
};
use lattice_editor::lsp::{
    document::Docs,
    host::{LaunchError, LspHost, Server, Settings, Status},
};
use serde_json::{Value, json};

/// The file types the server reads.
pub fn is_python_path(path: &str) -> bool {
    path.ends_with(".py") || path.ends_with(".pyi")
}

struct PythonServer;

impl Server for PythonServer {
    fn name(&self) -> &'static str {
        "ty"
    }

    fn language_id(&self) -> &'static str {
        "python"
    }

    fn launch(&self) -> Result<lattice_core::commands::ServerLaunch, LaunchError> {
        python_server_launch(&login_shell_python_environment()).map_err(|error| {
            if error == PAPER_TOOLS_MISSING {
                LaunchError::Missing(error)
            } else {
                LaunchError::Failed(error)
            }
        })
    }

    fn options(&self, settings: &Settings) -> Value {
        match &settings.python {
            Some(python) => json!({
                "configuration": { "environment": { "python": python } }
            }),
            None => json!({}),
        }
    }
}

/// `ruff server`: the linter's findings as diagnostics and the formatter's
/// edits for Format document. It reads the project's own `ruff.toml` or
/// `[tool.ruff]` itself (the default rule set when there is none), and never
/// runs code, so it needs no interpreter.
struct RuffServer;

impl Server for RuffServer {
    fn name(&self) -> &'static str {
        "ruff"
    }

    fn language_id(&self) -> &'static str {
        "python"
    }

    fn launch(&self) -> Result<lattice_core::commands::ServerLaunch, LaunchError> {
        ruff_server_launch(&login_shell_python_environment()).map_err(|error| {
            if error == PAPER_TOOLS_MISSING {
                LaunchError::Missing(error)
            } else {
                LaunchError::Failed(error)
            }
        })
    }

    fn options(&self, _: &Settings) -> Value {
        json!({})
    }
}

pub struct PythonChanged;

pub struct PythonProject {
    root: PathBuf,
    host: Entity<LspHost>,
    ruff: Entity<LspHost>,
    envs: Vec<PythonEnv>,
    current: Option<PythonEnv>,
    looked: bool,
    _setup: Option<gpui::Subscription>,
    _looking: Option<Task<()>>,
}

impl EventEmitter<PythonChanged> for PythonProject {}

impl PythonProject {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let host = cx.new(|cx| LspHost::new(root.clone(), Arc::new(PythonServer), cx));
        let ruff = cx.new(|cx| LspHost::new(root.clone(), Arc::new(RuffServer), cx));
        Self {
            root,
            host,
            ruff,
            envs: Vec::new(),
            current: None,
            looked: false,
            _setup: None,
            _looking: None,
        }
    }

    /// Look for environments, once, when the first Python file opens: a
    /// project with none never reads a login shell or runs an interpreter.
    pub fn begin(&mut self, cx: &mut Context<Self>) {
        if self.looked {
            return;
        }
        self.looked = true;
        // Setup installing the tool the server runs through ends the missing
        // state: the host starts again once the launch no longer fails for it.
        if let Some(center) = crate::build::tex_setup::center::center(cx) {
            self._setup = Some(cx.observe(&center, |this, _, cx| {
                let missing = matches!(this.host.read(cx).status(), Status::Missing(_));
                if missing && python_server_launch(&Default::default()).is_ok() {
                    this.host.update(cx, |host, cx| host.retry(cx));
                }
                let ruff_missing = matches!(this.ruff.read(cx).status(), Status::Missing(_));
                if ruff_missing && ruff_server_launch(&Default::default()).is_ok() {
                    this.ruff.update(cx, |host, cx| host.retry(cx));
                }
            }));
        }
        // What the project folder alone shows costs a few file reads, so the
        // server never starts with no interpreter when the project has one.
        self.settle(
            discover(&Search {
                root: self.root.clone(),
                ..Search::default()
            }),
            cx,
        );
        self.look(cx);
    }

    pub fn host(&self) -> &Entity<LspHost> {
        &self.host
    }

    /// The Ruff server's host, for the diagnostics and formatting of a file.
    pub fn ruff(&self) -> &Entity<LspHost> {
        &self.ruff
    }

    pub fn environments(&self) -> &[PythonEnv] {
        &self.envs
    }

    pub fn current(&self) -> Option<&PythonEnv> {
        self.current.as_ref()
    }

    /// Start the server again after it gave up.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.host.update(cx, |host, cx| host.retry(cx));
    }

    /// Look for every environment again, including the ones outside the
    /// project that only the login shell's variables point to.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let looking = cx.background_spawn(async move {
            let login = login_shell_python_environment();
            discover(&Search {
                root,
                login_path: login.get("PATH").cloned(),
                home: std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from),
                conda_prefix: login.get("CONDA_PREFIX").map(PathBuf::from),
            })
        });
        self._looking = Some(cx.spawn(async move |this, cx| {
            let found = looking.await;
            this.update(cx, |this, cx| this.settle(found, cx)).ok();
        }));
    }

    fn settle(&mut self, found: Vec<PythonEnv>, cx: &mut Context<Self>) {
        let chosen = crate::settings::get(cx)
            .python_environment(&self.root.to_string_lossy())
            .map(PathBuf::from);
        let current = pick(&found, chosen.as_deref()).cloned();
        let changed = current != self.current || found != self.envs;
        self.envs = found;
        self.current = current;
        let python = self.current.as_ref().map(|env| env.ty.clone());
        self.host.update(cx, |host, cx| host.set_python(python, cx));
        if changed {
            cx.emit(PythonChanged);
            cx.notify();
        }
    }

    /// The writer chose `python` for this project.
    pub fn choose(&mut self, python: PathBuf, cx: &mut Context<Self>) {
        let root = self.root.to_string_lossy().into_owned();
        crate::settings::update(cx, |settings| {
            settings.set_python_environment(&root, Some(python.to_string_lossy().into_owned()))
        });
        let found = self.envs.clone();
        self.settle(found, cx);
    }

    /// Turn the help on or off with the setting.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.host
            .update(cx, |host, cx| host.set_enabled(enabled, cx));
    }
}

impl PythonProject {
    /// Turn Ruff's diagnostics and formatting on or off with its setting.
    pub fn set_ruff_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.ruff
            .update(cx, |host, cx| host.set_enabled(enabled, cx));
    }
}

/// Markdown in the app's own look, for the hover and signature cards.
pub fn docs() -> Docs {
    Rc::new(|markdown: &str, cx: &mut App| {
        let blocks = crate::plugins::markdown::parse(markdown);
        crate::plugins::markdown::render("python-help-docs", &blocks, cx)
    })
}

/// Whether `path` is somewhere the project does not own: outside its folder,
/// or inside a Python environment's (`.venv`, `venv`, `site-packages`). A
/// definition there opens to read, never to edit.
pub fn outside_project(root: &std::path::Path, path: &std::path::Path) -> bool {
    let Ok(inside) = path.strip_prefix(root) else {
        return true;
    };
    inside.components().any(|part| {
        matches!(
            part.as_os_str().to_str(),
            Some(".venv" | "venv" | "site-packages" | "__pypackages__")
        )
    })
}

/// Where a file outside the project is from, for its tab: a package's name,
/// the standard library, or the folder it is in.
pub fn origin_of(path: &std::path::Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    if let Some(at) = parts.iter().position(|part| part == "site-packages")
        && let Some(package) = parts.get(at + 1)
    {
        return package.trim_end_matches(".py").to_string();
    }
    if parts
        .iter()
        .any(|part| part == "typeshed" || part == "stdlib")
    {
        return lattice_i18n::t!("Python standard library").to_string();
    }
    path.parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_definition_in_an_environment_or_outside_the_folder_opens_to_read() {
        let root = Path::new("/work/paper");
        assert!(!outside_project(root, Path::new("/work/paper/src/util.py")));
        assert!(outside_project(
            root,
            Path::new("/work/paper/.venv/lib/python3.12/site-packages/numpy/core.py")
        ));
        assert!(outside_project(root, Path::new("/usr/lib/python3/os.py")));
        assert!(!outside_project(
            root,
            Path::new("/work/paper/venv_notes/a.py")
        ));
    }

    #[test]
    fn a_tab_names_the_package_or_the_standard_library_a_file_is_from() {
        assert_eq!(
            origin_of(Path::new(
                "/p/.venv/lib/python3.12/site-packages/numpy/core.py"
            )),
            "numpy"
        );
        assert_eq!(
            origin_of(Path::new("/p/.venv/lib/python3.12/site-packages/six.py")),
            "six"
        );
        assert_eq!(
            origin_of(Path::new("/opt/other/helpers/tool.py")),
            "helpers"
        );
    }
}
