//! Settings › Editor › Citation command: the citation ⌘⇧K's picker starts
//! on, and the one Papers' Cite writes (`gpui/docs/settings.md`). The picker
//! can switch the command for one citation; only Settings changes the one it
//! starts on. The classic app keeps the same choice in
//! `src/editor/latex/citation-command.ts`.

use serde::Serialize;

use super::{Choice, Settings};

/// What a citation template writes the key in place of, braces and all.
pub const CITATION_KEY: &str = "{key}";

choice!(
    /// A citation command, or the writer's own template.
    CitationCommand {
        Cite = "cite",
        Parencite = "parencite",
        Textcite = "textcite",
        Citep = "citep",
        Citet = "citet",
        TieCite = "~cite",
        Custom = "custom",
    } default Cite
);

impl CitationCommand {
    /// The citation as a template, [`CITATION_KEY`] where the key goes; `None`
    /// for Custom, whose template the writer keeps in Settings.
    pub fn template(self) -> Option<&'static str> {
        Some(match self {
            Self::Cite => "\\cite{key}",
            Self::Parencite => "\\parencite{key}",
            Self::Textcite => "\\textcite{key}",
            Self::Citep => "\\citep{key}",
            Self::Citet => "\\citet{key}",
            Self::TieCite => "~\\cite{key}",
            Self::Custom => return None,
        })
    }
}

/// Whether `template` can write a citation: one line that says where the key
/// goes.
pub fn usable_citation_template(template: &str) -> bool {
    template.contains(CITATION_KEY) && !template.contains(['\n', '\r'])
}

/// The citation `template` writes for `key`: the key in braces wherever the
/// template says `{key}`.
pub fn cite_with(template: &str, key: &str) -> String {
    template.replace(CITATION_KEY, &format!("{{{key}}}"))
}

/// `template` as a placeholder or a menu shows it, `{…}` where the key goes.
pub fn citation_label(template: &str) -> String {
    template.replace(CITATION_KEY, "{…}")
}

impl Settings {
    /// The template ⌘⇧K's picker starts on: the chosen command's, or the
    /// writer's own while it is usable, else `\cite`'s, so a half-written
    /// template never writes a broken citation.
    pub fn default_citation(&self) -> &str {
        match self.citation_command.template() {
            Some(template) => template,
            None if usable_citation_template(&self.citation_template) => {
                self.citation_template.as_str()
            }
            None => "\\cite{key}",
        }
    }

    /// Every citation the picker offers, in order, and the one it starts on:
    /// the built-in commands, then the writer's own template while it is
    /// usable, even when another command is the default.
    pub fn citation_choices(&self) -> (Vec<(CitationCommand, String)>, usize) {
        let mut choices: Vec<(CitationCommand, String)> = CitationCommand::ALL
            .iter()
            .filter_map(|command| Some((*command, command.template()?.to_owned())))
            .collect();
        if usable_citation_template(&self.citation_template) {
            choices.push((CitationCommand::Custom, self.citation_template.clone()));
        }
        let start = choices
            .iter()
            .position(|(command, _)| *command == self.citation_command)
            .unwrap_or(0);
        (choices, start)
    }

    /// Make `command` the default. Choosing Custom before the writer has a
    /// template of their own starts it from the citation in use, so the field
    /// opens on one that works.
    pub fn choose_citation_command(&mut self, command: CitationCommand) {
        if command == CitationCommand::Custom && self.citation_template.trim().is_empty() {
            self.citation_template = self.default_citation().to_owned();
        }
        self.citation_command = command;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Issue #1842: ⌘⇧K inserts `\cite{key}` until the writer picks another
    // command, so a store that never chose keeps writing what it always did.
    #[test]
    fn a_store_that_never_chose_cites_with_cite() {
        let settings = Settings::from_value(&json!({}));
        assert_eq!(settings.citation_command, CitationCommand::Cite);
        assert_eq!(
            cite_with(settings.default_citation(), "knuth1984"),
            "\\cite{knuth1984}"
        );
        let (choices, start) = settings.citation_choices();
        assert_eq!(choices[start].1, "\\cite{key}");
    }

    // Issue #1842 names the commands Settings offers.
    #[test]
    fn each_command_writes_its_own_citation() {
        let written: Vec<String> = CitationCommand::ALL
            .iter()
            .filter_map(|command| command.template())
            .map(|template| cite_with(template, "knuth1984"))
            .collect();
        assert_eq!(
            written,
            [
                "\\cite{knuth1984}",
                "\\parencite{knuth1984}",
                "\\textcite{knuth1984}",
                "\\citep{knuth1984}",
                "\\citet{knuth1984}",
                "~\\cite{knuth1984}",
            ]
        );
    }

    // Issue #1842: a custom template, `{key}` where the key goes.
    #[test]
    fn a_custom_template_writes_the_key_where_it_says_key() {
        let mut settings = Settings::from_value(&json!({
            "citationCommand": "custom",
            "citationTemplate": "\\autocite[p.~5]{key}",
        }));
        assert_eq!(
            cite_with(settings.default_citation(), "knuth1984"),
            "\\autocite[p.~5]{knuth1984}"
        );
        assert_eq!(
            citation_label(settings.default_citation()),
            "\\autocite[p.~5]{…}"
        );
        let (choices, start) = settings.citation_choices();
        assert_eq!(choices.len(), 7);
        assert_eq!(choices[start].0, CitationCommand::Custom);
        // A template that cannot say where the key goes writes `\cite`.
        for broken in ["\\autocite{}", "\\autocite{key}\n", ""] {
            settings.citation_template = broken.into();
            assert_eq!(settings.default_citation(), "\\cite{key}");
            let (choices, start) = settings.citation_choices();
            assert_eq!((choices.len(), start), (6, 0));
        }
    }

    #[test]
    fn choosing_custom_starts_from_the_citation_in_use_and_keeps_a_template() {
        let mut settings = Settings::default();
        settings.choose_citation_command(CitationCommand::Parencite);
        settings.choose_citation_command(CitationCommand::Custom);
        assert_eq!(settings.citation_template, "\\parencite{key}");
        settings.citation_template = "\\footcite{key}".into();
        settings.choose_citation_command(CitationCommand::Cite);
        settings.choose_citation_command(CitationCommand::Custom);
        assert_eq!(settings.citation_template, "\\footcite{key}");
    }

    /// Every template of up to three pieces from `PIECES`.
    fn templates() -> Vec<String> {
        static PIECES: [&str; 8] = ["{key}", "\\cite", "~", "{", "}", "[p.~5]", "\n", "$&"];
        let mut all = vec![String::new()];
        let mut last = vec![String::new()];
        for _ in 0..3 {
            last = last
                .iter()
                .flat_map(|stem| PIECES.iter().map(move |piece| format!("{stem}{piece}")))
                .collect();
            all.extend(last.iter().cloned());
        }
        all
    }

    // The task's rule: a writer's choice in Settings persists across
    // reopen, restart and update. Bounded check: every command with every
    // template of up to three pieces, through the settings file itself.
    #[test]
    fn every_saved_citation_choice_reads_back_as_itself() {
        let dir =
            std::env::temp_dir().join(format!("lattice-settings-citation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = crate::file_in(&dir);
        let templates = templates();
        assert_eq!(templates.len(), 1 + 8 + 64 + 512);
        for command in CitationCommand::ALL {
            for template in &templates {
                let saved = Settings {
                    citation_command: *command,
                    citation_template: template.clone(),
                    ..Settings::default()
                };
                crate::write(&path, &saved).unwrap();
                let read = crate::read(&path).unwrap();
                assert_eq!(read.citation_command, *command, "{template:?}");
                assert_eq!(read.citation_template, *template);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
