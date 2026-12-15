//! Settings search (`src/settings/settings-search-index.ts`): every setting
//! the GPUI app draws, in page order, with the words people search for that
//! its label does not say, ranked as the Tauri app ranks them.

use lattice_i18n::{t, tc};
use lattice_settings::{Choice as _, SettingsTab};

/// One searchable setting. `id` names the row it reveals; a page-level
/// entry has none and only opens its page.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub tab: SettingsTab,
    pub label: String,
    /// Where it lives, shown under the label.
    pub place: String,
    pub id: Option<&'static str>,
    pub terms: String,
    pub description: String,
}

impl Entry {
    fn page(tab: SettingsTab, label: &str, place: &str) -> Entry {
        Entry {
            tab,
            label: label.to_owned(),
            place: place.to_owned(),
            id: None,
            terms: String::new(),
            description: String::new(),
        }
    }

    fn row(tab: SettingsTab, place: &str, id: &'static str, label: &str) -> Entry {
        Entry {
            id: Some(id),
            ..Entry::page(tab, label, place)
        }
    }

    fn terms(mut self, terms: impl Into<String>) -> Entry {
        self.terms = terms.into();
        self
    }

    fn description(mut self, description: impl Into<String>) -> Entry {
        self.description = description.into();
        self
    }

    /// The same entry opened twice is revealed twice; two rows can share a
    /// label, so the key is the page and the row.
    pub fn key(&self) -> String {
        format!("{}:{}", self.tab.tag(), self.id.unwrap_or(""))
    }
}

/// The index in the interface language now.
pub fn entries(has_project: bool, known_author: Option<&str>) -> Vec<Entry> {
    use SettingsTab::{
        Acknowledgements, Agent, AgentDisplay, Api, Appearance, Archived, Doctor, Editor,
        Environment, Literature, Logs, Mcp, ModelEndpoint, Overleaf, Plugins, Terminal, Usage,
    };
    let appearance = t!("Appearance");
    let editor = t!("Editor & builds");
    let builds = t!("Builds");
    let source = t!("Source editor");
    let prose = t!("Visual editor");
    let font_words = t!("font typeface text size spacing readability accessibility dyslexia");
    let source_terms = format!("{source} {font_words}");
    let prose_terms = format!("{prose} Markdown {font_words}");
    let mut out = vec![
        Entry::page(Appearance, appearance, t!("General")),
        Entry::row(
            Appearance,
            appearance,
            "interface-language",
            t!("Interface language"),
        )
        .terms(format!("{} {}", t!("English"), t!("Simplified Chinese"))),
        Entry::row(
            Appearance,
            appearance,
            "interface-size",
            t!("Interface size"),
        )
        .terms(format!("{} ⌘+ ⌘− ⌘0", t!("zoom scale bigger smaller"))),
        Entry::row(
            Appearance,
            appearance,
            "interface-sounds",
            t!("Interface sounds"),
        )
        .terms(t!("sound")),
        Entry::row(
            Appearance,
            appearance,
            "toast-position",
            t!("Notification position"),
        )
        .terms(format!(
            "{} {} {} {} {}",
            t!("Top right"),
            t!("Top center"),
            t!("Bottom right"),
            t!("Bottom center"),
            t!("toast notification")
        )),
        Entry::row(Appearance, appearance, "tab-style", t!("Tab style")).terms(format!(
            "{} {} {}",
            tc!("tab style", "Filled"),
            tc!("tab style", "Outlined"),
            t!("tabs outline chip Linear")
        )),
        Entry::row(Appearance, appearance, "open-tabs", t!("Open tabs")).terms(format!(
            "{} {} {}",
            t!("No limit"),
            t!("Custom…"),
            t!("tabs")
        )),
        Entry::row(Appearance, source, "source-font", t!("Font")).terms(format!(
            "{source_terms} SF Mono Menlo Inter Atkinson Hyperlegible OpenDyslexic"
        )),
        Entry::row(Appearance, source, "editor-font-size", t!("Font size"))
            .terms(format!("{source_terms} {}", t!("Editor font size"))),
        Entry::row(Appearance, source, "source-line-height", t!("Line height"))
            .terms(source_terms.clone()),
        Entry::row(Appearance, prose, "prose-font", t!("Font")).terms(format!(
            "{prose_terms} SF Pro New York Georgia Atkinson Hyperlegible OpenDyslexic"
        )),
        Entry::row(Appearance, prose, "prose-font-size", t!("Font size"))
            .terms(prose_terms.clone()),
        Entry::row(Appearance, prose, "prose-line-height", t!("Line height"))
            .terms(prose_terms.clone()),
        Entry::row(Appearance, prose, "prose-line-width", t!("Line width")).terms(format!(
            "{prose_terms} {} {}",
            t!("Full width"),
            t!("column measure wide narrow")
        )),
        Entry::row(Appearance, appearance, "color-theme", t!("Color theme")).terms(format!(
            "{} {} {}",
            t!("Theme"),
            t!("Light"),
            t!("Dark")
        )),
        Entry::row(Appearance, appearance, "theme-palette", t!("Palette")).terms(format!(
            "{} {} Rosé Pine Nord",
            t!("Theme"),
            t!("Lattice")
        )),
        Entry::row(Appearance, appearance, "theme-files", t!("Theme files")).terms(format!(
            "{} {} {} {}",
            t!("Theme"),
            t!("Install from file…"),
            t!("Show themes folder"),
            t!("Remove theme")
        )),
        Entry::row(Appearance, appearance, "theme-tint", t!("Tint")).terms(format!(
            "{} {} {} {} {} {}",
            t!("Theme"),
            t!("Graphite"),
            tc!("theme tint", "Paper"),
            t!("Sage"),
            t!("Mist"),
            t!("Dusk")
        )),
        Entry::row(Appearance, appearance, "theme-accent", t!("Accent")).terms(format!(
            "{} {} {}",
            t!("Theme"),
            t!("color"),
            t!("Custom")
        )),
        Entry::row(Appearance, appearance, "translucency", t!("Translucency"))
            .terms(t!("frosted glass transparent vibrancy desktop"))
            .description(format!(
                "{} {}",
                t!("Off while Reduce transparency is on in System Settings"),
                t!("Only in the Lattice window on macOS")
            )),
        Entry::row(Appearance, appearance, "code-theme", t!("Code theme")).terms(format!(
            "{} GitHub One Solarized Catppuccin Tokyo Night Dracula Nord Monokai {}",
            t!("Weft & Warp"),
            t!("syntax highlighting color scheme editor")
        )),
        Entry::row(
            Appearance,
            appearance,
            "code-theme-variant",
            t!("Light or dark"),
        )
        .terms(format!("{} {}", t!("Code theme"), t!("Match app"))),
        Entry::row(
            Appearance,
            appearance,
            "titlebar-tools",
            t!("Title bar tools"),
        ),
        Entry::row(Appearance, appearance, "interface-places", t!("Places"))
            .terms(t!("hide show button title bar status bar interface")),
        Entry::row(
            Appearance,
            appearance,
            "interface-colors",
            t!("Region colors"),
        )
        .terms(t!("recolor background project tree papers agent editor")),
        Entry::row(Appearance, appearance, "interface-changes", t!("Changes"))
            .terms(t!("undo reset revert interface")),
        Entry::page(Editor, editor, t!("General")),
        Entry::row(Editor, editor, "editor-keymap", t!("Editor keymap"))
            .terms(format!("Vim Emacs {}", t!("shortcuts"))),
        Entry::row(Editor, editor, "citation-command", t!("Citation command"))
            .terms("cite parencite textcite citep citet natbib biblatex"),
        Entry::row(Editor, editor, "author-name", t!("Your name"))
            .terms(t!("Comments"))
            .description(t!(
                "Comments are signed {0}, from Git or Overleaf",
                known_author.unwrap_or("")
            )),
        Entry::row(Editor, editor, "spellcheck", t!("Check spelling"))
            .terms(t!("Check spelling in prose")),
        Entry::row(Editor, editor, "python-code-help", t!("Python code help"))
            .terms(t!("Completion hover signature errors definition language server ty"))
            .description(t!(
                "Completion, hover, signatures, errors and go to definition in .py files, from the ty language server."
            )),
        Entry::row(Editor, editor, "ruff-hints", t!("Ruff hints"))
            .terms(t!("Ruff lint unused import format Python diagnostics"))
            .description(t!(
                "Ruff's findings, such as unused imports, beside the language server's, and Format document on .py files. Follows the project's ruff.toml or [tool.ruff]. Needs Python code help."
            )),
        Entry::row(Editor, editor, "smart-typography", t!("Smart punctuation"))
            .terms(t!("Curly quotes dashes ellipsis typography")),
        Entry::row(Editor, editor, "typewriter-mode", t!("Typewriter mode"))
            .terms(t!("Centre the caret line while writing")),
        Entry::row(Editor, editor, "auto-build", t!("Automatic build"))
            .terms(format!("{} ⌘S", t!("Manual only"))),
        Entry::row(Editor, editor, "aux-files", t!("Auxiliary files"))
            .terms(format!("{builds} {} .aux .log", t!("Clean"))),
        Entry::row(Editor, editor, "hidden-build-files", t!("Hide auxiliary files"))
            .terms(format!("{builds} .aux .log .synctex .research/build"))
            .description(t!("Keep .aux, .log, SyncTeX and other build files in the project’s hidden .research/build folder. The PDF stays beside the document. A document that fails there because a package ignores TeX’s output directory, such as minted 2.x, builds beside itself instead.")),
        Entry::row(Editor, editor, "typst-support", t!("Typst support"))
            .terms(format!("{builds} typst .typ {} {}", t!("Download"), t!("Remove"))),
    ];
    if has_project {
        out.extend([
            Entry::row(Editor, editor, "compile-engine", t!("Compile engine"))
                .terms(format!("{builds} pdfLaTeX XeLaTeX LuaLaTeX latexmk"))
                .description(t!("A project latexmkrc overrides this")),
            Entry::row(Editor, editor, "shell-escape", t!("Allow shell escape")).terms(format!(
                "{builds} shell-escape {}",
                t!("Allow external commands")
            )),
            Entry::row(
                Editor,
                editor,
                "stop-on-first-error",
                t!("Stop on first error"),
            )
            .terms(format!("{builds} halt-on-error")),
        ]);
    }
    // The Browser panel's rows (`editor_pane.rs`'s `links`): macOS only.
    if cfg!(target_os = "macos") {
        out.push(
            Entry::row(Editor, editor, "link-destination", t!("Open links in"))
                .terms(t!("browser panel web links url default safari chrome open agent pdf preview terminal papers"))
                .description(t!("Where a web link opens from the Agent’s conversation, a PDF, a Markdown or HTML preview, the terminal or Papers. A link’s own menu in the Agent can send that one link elsewhere.")),
        );
        out.push(
            Entry::row(Editor, editor, "browser-clear-data", t!("Website data"))
                .terms(t!("clear cookies sign in sign out browser panel cache")),
        );
    }
    out.push(Entry::row(
        Editor,
        editor,
        "app-updates",
        t!("Beta updates"),
    ));
    out.push(Entry::row(Editor, editor, "version", t!("Version")));
    let terminal = t!("Terminal");
    let terminal_words = t!("terminal console shell command line");
    out.extend([
        Entry::page(Terminal, terminal, t!("General")).terms(terminal_words),
        Entry::row(Terminal, terminal, "terminal-scheme", t!("Color scheme")).terms(format!(
            "{terminal_words} {} VS Code GitHub One Solarized Catppuccin Tokyo Night Dracula Nord Monokai ANSI {}",
            t!("Follow code theme"),
            t!("theme colors colours palette")
        )),
        Entry::row(Terminal, terminal, "terminal-mode", t!("Light or dark")).terms(format!(
            "{terminal_words} {} {}",
            t!("Always dark"),
            t!("Always light")
        )),
        Entry::row(Terminal, terminal, "terminal-contrast", t!("Higher contrast"))
            .terms(format!("{terminal_words} 4.5:1 {}", t!("readable accessibility minimum contrast ratio"))),
        Entry::row(Terminal, terminal, "terminal-font", t!("Font")).terms(format!(
            "{terminal_words} {} {}",
            t!("Follow the editor"),
            t!("font typeface monospace Menlo SF Mono JetBrains Mono Fira Code")
        )),
        Entry::row(Terminal, terminal, "terminal-font-size", t!("Font size"))
            .terms(format!("{terminal_words} {}", t!("text size zoom bigger smaller"))),
        Entry::row(Terminal, terminal, "terminal-line-height", t!("Line height"))
            .terms(format!("{terminal_words} {}", t!("spacing leading"))),
        Entry::row(Terminal, terminal, "terminal-ligatures", t!("Ligatures"))
            .terms(format!("{terminal_words} -> != =>")),
        Entry::row(Terminal, terminal, "terminal-cursor", t!("Cursor shape")).terms(format!(
            "{terminal_words} {} {} {}",
            t!("Bar"),
            t!("Block"),
            t!("Underline")
        )),
        Entry::row(Terminal, terminal, "terminal-cursor-blink", t!("Cursor blink"))
            .terms(format!("{terminal_words} {}", t!("caret flash"))),
        Entry::row(Terminal, terminal, "terminal-shell", t!("Shell")).terms(format!(
            "{terminal_words} zsh bash fish sh PowerShell cmd Git Bash /etc/shells {} {}",
            t!("Login shell"),
            t!("Applies to new terminals")
        )),
        Entry::row(Terminal, terminal, "terminal-login", t!("Start as a login shell"))
            .terms(format!("{terminal_words} -l profile conda pyenv {}", t!("Applies to new terminals"))),
        Entry::row(Terminal, terminal, "terminal-start", t!("Starting folder")).terms(format!(
            "{terminal_words} {} {} cwd {}",
            t!("Project folder"),
            t!("Home folder"),
            t!("Applies to new terminals")
        )),
        Entry::row(Terminal, terminal, "terminal-scrollback", t!("Scrollback"))
            .terms(format!("{terminal_words} {}", t!("history lines buffer Applies to new terminals"))),
        Entry::row(Terminal, terminal, "terminal-copy-on-select", t!("Copy on select"))
            .terms(format!("{terminal_words} {}", t!("clipboard selection"))),
    ]);
    if cfg!(target_os = "macos") {
        out.push(
            Entry::row(
                Terminal,
                terminal,
                "terminal-option-meta",
                t!("Option key as Meta"),
            )
            .terms(format!(
                "{terminal_words} Alt Escape ⌥ {}",
                t!("Emacs readline word")
            )),
        );
    }
    let agent = t!("Agent");
    let endpoint = t!("Model endpoint");
    let environment = t!("Environment");
    let display = t!("Display");
    out.extend([
        Entry::page(Agent, t!("Providers"), agent).terms(t!("Default provider")),
        Entry::page(AgentDisplay, display, agent),
        Entry::row(AgentDisplay, display, "agent-font-size", t!("Agent font size"))
            .terms(t!("text size zoom larger smaller chat"))
            .description(t!("The Agent’s conversation and composer, in the panel and in its own window. The editors keep their own size.")),
    ]);
    if has_project {
        out.push(
            Entry::row(AgentDisplay, display, "agent-folder", t!("Agent’s folder"))
                .terms(t!("working folder parent study analysis scripts access")),
        );
        out.push(
            Entry::row(
                AgentDisplay,
                display,
                "agent-read-folders",
                t!("Folders the Agent can read"),
            )
            .terms(t!(
                "read outside project zotero allow permission access grant"
            )),
        );
    }
    out.extend([
        Entry::page(Mcp, t!("MCP"), agent),
        // MCP's own section, under Synara's connections. Its search words
        // are English in either language, as the model endpoint's are: they
        // name tools, not interface text.
        Entry::row(Mcp, t!("MCP"), "mcp-host", t!("MCP host")).terms(format!(
            "{} claude codex CLI terminal socket bridge local",
            t!("Use your agents with Lattice")
        )),
    ]);
    out.push(
        Entry::row(Mcp, t!("MCP"), "mcp-agents", t!("Agents on this computer")).terms(
            "connect another other agent setup add register claude codex gemini cursor zed goose agy antigravity copilot droid opencode amp qwen devin kiro cline bridge lattice-mcp-bridge",
        ),
    );
    out.extend([
        Entry::page(Api, t!("Skills"), agent),
        Entry::page(Usage, t!("Usage & limits"), agent)
            .terms(t!("quota credits rate limit refresh")),
        Entry::page(Archived, t!("Archived threads"), agent)
            .terms(t!("restore unarchive conversations chats history")),
        Entry::page(ModelEndpoint, endpoint, agent).terms(format!(
            "OpenAI Anthropic Gemini Pi LLM {}",
            t!("own API base URL custom")
        )),
        Entry::row(
            ModelEndpoint,
            endpoint,
            "model-endpoint-address",
            t!("Address"),
        )
        .terms(format!("{} base URL", t!("Protocol"))),
        Entry::row(ModelEndpoint, endpoint, "model-endpoint-key", t!("API key")).description(t!(
            "Kept in the macOS keychain. Leave it empty for a local server that needs none."
        )),
        Entry::row(
            ModelEndpoint,
            endpoint,
            "model-endpoint-models",
            t!("Models"),
        )
        .terms(format!("{} {}", t!("Context window"), t!("Max output"))),
        Entry::row(
            ModelEndpoint,
            endpoint,
            "model-endpoint-runtime",
            t!("Pi runtime"),
        ),
        Entry::page(Environment, environment, agent).terms(format!(
            "HTTPS_PROXY ANTHROPIC_BASE_URL {}",
            t!("proxy key endpoint shell restart")
        )),
        Entry::row(
            Environment,
            environment,
            "agent-restart",
            t!("Restart agent"),
        ),
    ]);
    let overleaf = t!("Overleaf");
    out.extend([
        Entry::page(Overleaf, overleaf, t!("Integrations")),
        Entry::row(Overleaf, overleaf, "overleaf-connection", t!("Connection")),
        Entry::row(Overleaf, overleaf, "overleaf-sync-mode", t!("Sync mode")).terms(format!(
            "{} {}",
            t!("Live sync"),
            t!("Manual")
        )),
        Entry::row(
            Overleaf,
            overleaf,
            "overleaf-remote-delete",
            t!("When you delete a file here"),
        )
        .terms(format!(
            "{} {} {}",
            t!("Ask before deleting"),
            t!("Delete on Overleaf too"),
            t!("Keep it on Overleaf")
        ))
        .description(t!("Overleaf history keeps a copy")),
        Entry::row(Overleaf, overleaf, "overleaf-git-token", t!("Git token"))
            .terms(format!(
                "{} {} olp keychain",
                t!("Git sync"),
                t!("Remove token")
            ))
            .description(t!("Saved in the system keychain")),
    ]);
    // How the open project syncs is drawn only while a linked one is open.
    if has_project {
        out.push(
            Entry::row(
                Overleaf,
                overleaf,
                "overleaf-sync-via",
                t!("Sync files with"),
            )
            .terms(format!(
                "{} {} {} git",
                t!("Git sync"),
                t!("Overleaf sync"),
                t!("Git bridge")
            )),
        );
    }
    let literature = t!("Literature services");
    out.push(Entry::page(Literature, literature, t!("Integrations")));
    out.push(
        Entry::row(
            Literature,
            literature,
            "literature-full-text",
            t!("Also save full text (Markdown)"),
        )
        .terms(format!(
            "{} {} arXiv PDF",
            t!("Adding papers"),
            t!("Citation only")
        )),
    );
    for (id, name) in [
        ("literature-openalex", "OpenAlex"),
        ("literature-semanticscholar", "Semantic Scholar"),
        ("literature-firecrawl", "Firecrawl"),
    ] {
        out.push(Entry::row(Literature, literature, id, name).terms(t!("API key")));
    }
    out.push(
        Entry::row(
            Literature,
            literature,
            "literature-email",
            t!("Contact email"),
        )
        .terms("Crossref")
        .description(t!("Sent to Crossref")),
    );
    let plugins = t!("Plugins");
    out.push(
        Entry::page(Plugins, plugins, t!("Integrations"))
            .terms(t!("plugin extension add-on sandbox permissions")),
    );
    out.push(
        Entry::row(
            Plugins,
            plugins,
            "plugins-install-url",
            t!("Install from URL…"),
        )
        .terms("SHA-256 zip"),
    );
    out.push(
        Entry::row(
            Plugins,
            plugins,
            "plugins-install-folder",
            t!("Install from folder…"),
        )
        .terms(t!("develop")),
    );
    out.push(Entry::page(Doctor, t!("TeX doctor"), t!("Diagnostics")));
    out.push(Entry::page(Logs, t!("Logs"), t!("Diagnostics")));
    let fonts = lattice_ui::fonts::font_license().is_some();
    let mut about =
        Entry::page(Acknowledgements, t!("Acknowledgements"), t!("About")).terms(format!(
            "{}{}",
            if fonts { "Timeless " } else { "" },
            t!("credits licenses fonts open source libraries third-party notices")
        ));
    if fonts {
        about = about.description("Timeless Free Font License");
    }
    out.push(about);
    out
}

/// Settings › Editor & builds › Live preview, offered only to a LuaLaTeX
/// project, which goes before the app's version.
pub fn with_live_preview(mut entries: Vec<Entry>) -> Vec<Entry> {
    let builds = t!("Builds");
    let entry = Entry::row(
        SettingsTab::Editor,
        t!("Editor & builds"),
        "live-preview",
        t!("Live preview"),
    )
    .terms(format!(
        "{builds} LuaLaTeX rtex {}",
        // The catalog's comment: search words for the Live preview setting,
        // space-separated.
        t!("realtime instant")
    ));
    let at = entries
        .iter()
        .position(|entry| entry.id == Some("app-updates"))
        .unwrap_or(entries.len());
    entries.insert(at, entry);
    entries
}

/// The entries matching `query`, best first (`searchSettings`): every word
/// in the label or its terms, the label's own prefix and then the label
/// first; a match only in a description last.
pub fn search(entries: &[Entry], query: &str) -> Vec<Entry> {
    let needle = query.trim().to_lowercase();
    let words: Vec<&str> = needle.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<(u8, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let label = entry.label.to_lowercase();
            let named = format!("{label} {}", entry.terms.to_lowercase());
            if words.iter().all(|word| named.contains(word)) {
                let rank = if label.starts_with(&needle) {
                    0
                } else if label.contains(&needle) {
                    1
                } else {
                    2
                };
                return Some((rank, index, entry));
            }
            let described = format!("{named} {}", entry.description.to_lowercase());
            words
                .iter()
                .all(|word| described.contains(word))
                .then_some((3, index, entry))
        })
        .collect();
    matches.sort_by_key(|(rank, index, _)| (*rank, *index));
    matches
        .into_iter()
        .map(|(_, _, entry)| entry.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_a_label_prefix_first_and_a_description_last() {
        let all = entries(true, None);
        let found = search(&all, "font");
        assert_eq!(found[0].label, "Font");
        assert!(
            found
                .iter()
                .any(|entry| entry.id == Some("editor-font-size"))
        );
        let found = search(&all, "vim");
        assert_eq!(found[0].id, Some("editor-keymap"));
        assert_eq!(search(&all, "spelling")[0].id, Some("spellcheck"));
        // Only two descriptions say "macOS": translucency's and the model
        // endpoint's key, the Tauri index's two.
        let found = search(&all, "macos");
        let ids: Vec<_> = found.iter().map(|entry| entry.id).collect();
        assert_eq!(ids, [Some("translucency"), Some("model-endpoint-key")]);
        assert!(search(&all, "   ").is_empty());
    }

    #[test]
    fn every_settings_page_is_found() {
        let all = entries(true, None);
        for (query, tab) in [
            ("mcp", SettingsTab::Mcp),
            ("bridge", SettingsTab::Mcp),
            ("skills", SettingsTab::Api),
            ("quota", SettingsTab::Usage),
            ("unarchive", SettingsTab::Archived),
            ("anthropic", SettingsTab::ModelEndpoint),
            ("agent font", SettingsTab::AgentDisplay),
            ("https_proxy", SettingsTab::Environment),
            ("crossref", SettingsTab::Literature),
            ("plugin", SettingsTab::Plugins),
            ("third-party", SettingsTab::Acknowledgements),
            ("emacs", SettingsTab::Editor),
            ("scrollback", SettingsTab::Terminal),
            ("copy on select", SettingsTab::Terminal),
        ] {
            assert_eq!(search(&all, query)[0].tab, tab, "{query}");
        }
        // The MCP host is a section of MCP's page, revealed there.
        assert_eq!(search(&all, "bridge")[0].id, Some("mcp-host"));
    }

    /// The Browser panel's rows (`gpui/docs/browser.md`, Platforms): Settings
    /// search finds them where the panel is offered, on macOS, and nowhere
    /// else.
    #[test]
    fn search_finds_the_browser_panels_rows_only_where_the_panel_is_offered() {
        let all = entries(false, None);
        let first = |query: &str| search(&all, query).first().and_then(|entry| entry.id);
        let offered = cfg!(target_os = "macos");
        assert_eq!(first("open links") == Some("link-destination"), offered);
        assert_eq!(first("cookies") == Some("browser-clear-data"), offered);
    }

    #[test]
    fn project_rows_are_found_only_with_a_project() {
        let without = entries(false, None);
        assert!(search(&without, "engine").is_empty());
        let with = entries(true, None);
        assert_eq!(search(&with, "engine")[0].id, Some("compile-engine"));
    }

    #[test]
    fn the_known_author_name_finds_the_your_name_row() {
        let finds_author = |all: &[Entry]| {
            search(all, "ada writer")
                .iter()
                .any(|entry| entry.id == Some("author-name"))
        };
        assert!(finds_author(&entries(true, Some("Ada Writer"))));
        assert!(!finds_author(&entries(true, None)));
    }
}
