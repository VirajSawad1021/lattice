//! The command a code file runs with when the writer chose one: project
//! folder, then path in it, then the command as typed (`{file}` stands for
//! the quoted path). Kept in the app's own settings file, never read from the
//! project folder, so opening a project can never choose what Run types into
//! a shell.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::Settings;

pub type RunCommands = BTreeMap<String, BTreeMap<String, String>>;

impl Settings {
    /// The command the writer chose for `relative` in the project at `root`.
    pub fn run_command(&self, root: &str, relative: &str) -> Option<&str> {
        self.run_commands
            .get(root)?
            .get(relative)
            .map(String::as_str)
    }

    /// Choose `command` for `relative` in `root`, or with `None` go back to
    /// the default; a project with no choice left keeps no entry.
    pub fn set_run_command(&mut self, root: &str, relative: &str, command: Option<String>) {
        match command {
            Some(command) => {
                self.run_commands
                    .entry(root.to_owned())
                    .or_default()
                    .insert(relative.to_owned(), command);
            }
            None => {
                if let Some(files) = self.run_commands.get_mut(root) {
                    files.remove(relative);
                    if files.is_empty() {
                        self.run_commands.remove(root);
                    }
                }
            }
        }
    }
}

impl Settings {
    /// The interpreter chosen for the project at `root`.
    pub fn python_environment(&self, root: &str) -> Option<&str> {
        self.python_environments.get(root).map(String::as_str)
    }

    /// Choose `python` for `root`, or with `None` go back to the default.
    pub fn set_python_environment(&mut self, root: &str, python: Option<String>) {
        match python {
            Some(python) => {
                self.python_environments.insert(root.to_owned(), python);
            }
            None => {
                self.python_environments.remove(root);
            }
        }
    }
}

/// The stored run commands: strings only, and only non-empty ones.
pub(crate) fn read(value: Option<&Value>) -> RunCommands {
    let mut commands = BTreeMap::new();
    for (root, files) in value.and_then(Value::as_object).into_iter().flatten() {
        let files: BTreeMap<String, String> = files
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(path, command)| {
                let command = command.as_str()?.trim();
                (!command.is_empty()).then(|| (path.clone(), command.to_owned()))
            })
            .collect();
        if !files.is_empty() {
            commands.insert(root.clone(), files);
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_projects_chosen_interpreter_is_read_by_its_folder_and_an_empty_one_is_dropped() {
        let stored = json!({ "pythonEnvironments": { "/p/a": " /p/a/.venv/bin/python ", "/p/b": "", "/p/c": 3 } });
        let mut settings = Settings::from_value(&stored);
        assert_eq!(
            settings.python_environment("/p/a"),
            Some("/p/a/.venv/bin/python")
        );
        assert_eq!(settings.python_environment("/p/b"), None);
        assert_eq!(settings.python_environment("/p/c"), None);
        settings.set_python_environment("/p/a", None);
        assert_eq!(settings.python_environment("/p/a"), None);
    }

    #[test]
    fn run_commands_are_kept_by_project_and_path_and_an_empty_one_is_dropped() {
        let stored = json!({
            "runCommands": {
                "/p/paper": { "a.py": " uv run {file} ", "b.py": "", "c.py": 3 },
                "/p/empty": { "x.py": "  " }
            }
        });
        let settings = Settings::from_value(&stored);
        assert_eq!(
            settings.run_command("/p/paper", "a.py"),
            Some("uv run {file}")
        );
        assert_eq!(settings.run_command("/p/paper", "b.py"), None);
        assert_eq!(settings.run_command("/p/paper", "c.py"), None);
        assert!(!settings.run_commands.contains_key("/p/empty"));
        let mut settings = settings;
        settings.set_run_command("/p/paper", "d.py", Some("python3 -u {file}".into()));
        assert_eq!(Settings::from_value(&settings.to_value()), settings);
        settings.set_run_command("/p/paper", "a.py", None);
        settings.set_run_command("/p/paper", "d.py", None);
        assert!(settings.run_commands.is_empty());
    }
}
