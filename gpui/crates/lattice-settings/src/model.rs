//! The preferences themselves, typed, with the Tauri app's defaults and its
//! reading of a stored value (`src/settings/app-settings.ts`): every field is
//! read on its own, and one that is missing or unusable takes its default
//! while the others keep theirs, so a hand edit or an older store never loses
//! more than the field it broke.

use serde::Serialize;
use serde_json::{Map, Value};

use crate::Accent;

/// The interface size steps of Settings › Appearance (`interface-scale.ts`).
pub const INTERFACE_SCALE_STEPS: [f32; 5] = [0.9, 1.0, 1.1, 1.2, 1.35];
pub const INTERFACE_SCALE_RANGE: (f32, f32) = (0.9, 1.35);
/// Both editors' font sizes and line heights (`editor-fonts.ts`).
pub const FONT_SIZE_RANGE: (f32, f32) = (10., 28.);
pub const LINE_HEIGHT_RANGE: (f32, f32) = (1.2, 2.4);
pub const SOURCE_LINE_HEIGHT: f32 = 1.6;
pub const PROSE_FONT_SIZE: f32 = 14.;
pub const PROSE_LINE_HEIGHT: f32 = 1.7;
pub const EDITOR_FONT_SIZE: f32 = 14.;
/// The Agent's text size (Settings › Agent › Display), in the CSS pixels of
/// Synara's chat text: its default is Synara's own (`DEFAULT_CHAT_FONT_SIZE_PX`),
/// so the Agent draws at its natural size until the writer picks another.
pub const AGENT_FONT_SIZE: f32 = 13.;
pub const AGENT_FONT_SIZE_RANGE: (f32, f32) = (11., 20.);

/// The page zoom that draws the Agent's text at `size`: the whole page
/// scales with it, so its spacing, icons and code blocks keep their
/// proportions to the text.
pub fn agent_font_zoom(size: f32) -> f32 {
    size.clamp(AGENT_FONT_SIZE_RANGE.0, AGENT_FONT_SIZE_RANGE.1) / AGENT_FONT_SIZE
}

/// A choice among named values, stored as the Tauri app stores it.
pub trait Choice: Sized + Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    fn tag(self) -> &'static str;

    fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|choice| choice.tag() == tag)
    }
}

macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $tag:literal),+ $(,)? } default $default:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$vmeta])* $variant),+ }

        impl Default for $name {
            fn default() -> Self { $name::$default }
        }

        impl Choice for $name {
            const ALL: &'static [Self] = &[$($name::$variant),+];
            fn tag(self) -> &'static str {
                match self { $($name::$variant => $tag),+ }
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.tag())
            }
        }
    };
}

mod terminal;
pub use terminal::*;
mod links;
pub use links::LinkDestination;
mod panel_consent;
pub use panel_consent::PanelConsent;
mod citation;
pub use citation::*;

choice!(
    /// Light, dark, or the system's appearance as it changes.
    ThemePreference { System = "system", Light = "light", Dark = "dark" } default System
);
choice!(
    /// Settings › Appearance › Interface language.
    InterfaceLanguage { System = "system", En = "en", ZhCn = "zh-CN" } default System
);
choice!(
    EditorKeymap { Default = "default", Vim = "vim", Emacs = "emacs" } default Default
);
choice!(
    /// Where notifications stack. Top left is missing on purpose: the
    /// traffic lights live there.
    ToastPosition {
        TopRight = "top-right",
        TopCenter = "top-center",
        BottomRight = "bottom-right",
        BottomCenter = "bottom-center",
    } default BottomRight
);
choice!(
    /// The title bar's tool buttons, each of which can be hidden.
    TitlebarTool {
        Comments = "comments",
        Overleaf = "overleaf",
        Git = "git",
        History = "history",
        Browser = "browser",
    } default Comments
);
choice!(
    /// The visual Markdown editor's line width: its text column's measure.
    /// `Default` keeps the editor's own 760px column; the others are a
    /// measure in characters of the reading face (`ch`), so the column
    /// follows the font size, or the panel's whole width (the default of a
    /// new install).
    ProseLineWidth {
        Default = "default",
        Ch60 = "60ch",
        Ch80 = "80ch",
        Ch100 = "100ch",
        Ch120 = "120ch",
        Ch140 = "140ch",
        Full = "full",
    } default Full
);
choice!(
    /// How panel tabs draw: `Filled` marks only the selected tab;
    /// `Outlined` rings every tab so the strip shows how many are open.
    TabStyle { Filled = "filled", Outlined = "outlined" } default Filled
);
choice!(
    Tint { Graphite = "graphite", Paper = "paper", Sage = "sage", Mist = "mist", Dusk = "dusk" } default Graphite
);
choice!(
    AccentPreset {
        Graphite = "graphite",
        Blue = "blue",
        Purple = "purple",
        Pink = "pink",
        Orange = "orange",
        Green = "green",
        Teal = "teal",
    } default Graphite
);
choice!(
    /// How much of the desktop shows through the window chrome (macOS).
    Translucency { Off = "off", Subtle = "subtle", Strong = "strong" } default Subtle
);
choice!(
    CodeTheme {
        Vscode = "vscode",
        Github = "github",
        Lattice = "lattice",
        One = "one",
        Solarized = "solarized",
        Catppuccin = "catppuccin",
        TokyoNight = "tokyo-night",
        Dracula = "dracula",
        Nord = "nord",
        Monokai = "monokai",
    } default Github
);
choice!(
    /// Which variant of a two-variant code theme; `auto` follows the app.
    CodeThemeVariant { Auto = "auto", Light = "light", Dark = "dark" } default Auto
);
choice!(
    AutoBuildMode { Manual = "manual", Automatic = "automatic" } default Automatic
);
choice!(
    /// How a project linked to Overleaf stays in step with it: "live" keeps
    /// both sides close to current on their own; "manual" leaves every
    /// exchange to a press of the sync button, reviewed like a pull.
    OverleafSyncMode { Live = "live", Manual = "manual" } default Live
);
choice!(
    /// What happens to a file on Overleaf when it is deleted here. Deleting
    /// from a shared project is not an edit that can be merged away, so the
    /// default asks.
    OverleafRemoteDelete { Ask = "ask", Always = "always", Never = "never" } default Ask
);
choice!(
    /// The Settings pages; Settings reopens on the one it was left on.
    SettingsTab {
        Appearance = "appearance",
        Editor = "editor",
        /// The GPUI app's own: the terminal's colours, font, shell and behaviour.
        Terminal = "terminal",
        Agent = "agent",
        Mcp = "mcp",
        /// The GPUI app's own: the local MCP host a native CLI reaches. Now
        /// a section of MCP's page, which a remembered or linked one opens.
        McpHost = "mcp-host",
        Usage = "usage",
        Archived = "archived",
        Environment = "environment",
        ModelEndpoint = "model-endpoint",
        /// The GPUI app's own: the Agent's font size.
        AgentDisplay = "agent-display",
        Overleaf = "overleaf",
        Literature = "literature",
        Plugins = "plugins",
        Api = "api",
        Doctor = "doctor",
        Logs = "logs",
        Acknowledgements = "acknowledgements",
    } default Appearance
);

mod document_views;
pub use document_views::{BibView, LatexView, MarkdownView};

/// The Tauri app's `AppearanceSettings`, field for field.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub interface_language: InterfaceLanguage,
    pub interface_scale: f32,
    /// The source editor's size; its face and line height follow.
    pub editor_font_size: f32,
    /// A face for the source editor, or "" for the default.
    pub source_font: String,
    pub source_line_height: f32,
    /// A face for the visual Markdown editor, or "" for the reading face.
    pub prose_font: String,
    pub prose_font_size: f32,
    pub prose_line_height: f32,
    /// The visual Markdown editor's text column (GPUI only: the Tauri app
    /// has no such setting, so its store never holds it).
    pub prose_line_width: ProseLineWidth,
    /// The Agent's text size, apart from the editors' (`agentFontSize`).
    pub agent_font_size: f32,
    pub editor_keymap: EditorKeymap,
    /// Settings › Editor & builds › Check spelling (`editorSpellcheck`).
    pub editor_spellcheck: bool,
    /// Settings › Editor & builds › Python code help (`pythonCodeHelp`, GPUI
    /// only): completion, hover, signatures, errors and go to definition in
    /// `.py` files from a language server. On unless turned off.
    pub python_code_help: bool,
    /// Settings › Editor & builds › Ruff hints (`ruffHints`, GPUI only):
    /// Ruff's findings (unused imports and the like) drawn with Python code
    /// help's, and Format document on `.py` files through Ruff. On unless
    /// turned off; has effect only while Python code help is on.
    pub ruff_hints: bool,
    /// Settings › Editor & builds › Smart punctuation (`smartTypography`,
    /// GPUI only): the visual Markdown editor curls typed quotes and makes
    /// dashes and ellipses. Off unless chosen.
    pub smart_typography: bool,
    /// Settings › Editor & builds › Typewriter mode (`typewriterMode`, GPUI
    /// only): the visual Markdown editor keeps the caret's line in the middle
    /// of its pane. Off unless chosen.
    pub typewriter_mode: bool,
    /// The most document tabs the window keeps open (`maxOpenTabs`), 0 for
    /// no limit. Past it the least recently used tab closes, never a pinned
    /// one or one with unsaved changes (`shell/tab_policy.rs`).
    pub max_open_tabs: u16,
    pub interface_sounds: bool,
    pub toast_position: ToastPosition,
    pub hidden_titlebar_tools: Vec<TitlebarTool>,
    pub tab_style: TabStyle,
    pub tint: Tint,
    pub accent: Accent,
    /// The chosen theme's id (`docs/themes.md`), or "" for none.
    pub theme: String,
    pub translucency: Translucency,
    pub code_theme: CodeTheme,
    pub code_theme_variant: CodeThemeVariant,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            interface_language: InterfaceLanguage::System,
            interface_scale: 1.,
            editor_font_size: EDITOR_FONT_SIZE,
            source_font: String::new(),
            source_line_height: SOURCE_LINE_HEIGHT,
            prose_font: String::new(),
            prose_font_size: PROSE_FONT_SIZE,
            prose_line_height: PROSE_LINE_HEIGHT,
            prose_line_width: ProseLineWidth::Full,
            agent_font_size: AGENT_FONT_SIZE,
            editor_keymap: EditorKeymap::Default,
            editor_spellcheck: true,
            python_code_help: true,
            ruff_hints: true,
            smart_typography: false,
            typewriter_mode: false,
            max_open_tabs: super::tab_limit::DEFAULT_OPEN_TAB_LIMIT,
            interface_sounds: true,
            // Clear of the PDF toolbar and the build's diagnostics card,
            // which share the top right.
            toast_position: ToastPosition::BottomRight,
            hidden_titlebar_tools: Vec::new(),
            tab_style: TabStyle::Filled,
            tint: Tint::Graphite,
            accent: Accent::default(),
            theme: String::new(),
            translucency: Translucency::Subtle,
            // VS Code was the default before GitHub. A stored "vscode" stays:
            // the file is written whole, so a defaulted one cannot be told
            // from one the writer picked.
            code_theme: CodeTheme::Github,
            code_theme_variant: CodeThemeVariant::Auto,
        }
    }
}

/// A theme id as the theme format allows one (reverse-domain, lower case),
/// so a hand-edited store cannot name a path.
fn lattice_theme_id(id: &str) -> bool {
    id.len() <= 128
        && id.split('.').count() >= 2
        && id.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

/// JavaScript's `Number(value)`, for the values a store can hold: a number,
/// a numeric string, a boolean; `None` for what reads as NaN.
pub(crate) fn js_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) if text.trim().is_empty() => Some(0.),
        Value::String(text) => text.trim().parse().ok(),
        Value::Bool(flag) => Some(if *flag { 1. } else { 0. }),
        Value::Null => Some(0.),
        _ => None,
    }
    .filter(|number| number.is_finite())
}

/// `clamp(Number(value) || fallback, min, max)`.
fn number_or(value: Option<&Value>, fallback: f32, (min, max): (f32, f32)) -> f32 {
    let number = js_number(value)
        .filter(|number| *number != 0.)
        .map(|number| number as f32)
        .unwrap_or(fallback);
    number.clamp(min, max)
}

fn choice<T: Choice>(value: Option<&Value>, fallback: T) -> T {
    value
        .and_then(Value::as_str)
        .and_then(T::from_tag)
        .unwrap_or(fallback)
}

/// A stored face name (`normalizeFontName`): quotes, backslashes and
/// characters that could close a declaration dropped, trimmed, 80 at most.
pub fn normalize_font_name(value: Option<&Value>) -> String {
    let Some(Value::String(text)) = value else {
        return String::new();
    };
    let kept: String = text
        .chars()
        .filter(|c| {
            !matches!(c, '"' | '\'' | '\\' | ';' | '{' | '}' | '<' | '>') && !c.is_control()
        })
        .collect();
    kept.trim().chars().take(80).collect()
}

/// Line heights move in steps of 0.05 inside [`LINE_HEIGHT_RANGE`].
pub fn normalize_line_height(value: Option<&Value>, fallback: f32) -> f32 {
    match js_number(value) {
        Some(number) if number > 0. => {
            let (min, max) = LINE_HEIGHT_RANGE;
            ((number as f32).clamp(min, max) * 20.).round() / 20.
        }
        _ => fallback,
    }
}

/// The interface size step closest to `scale`.
pub fn nearest_interface_step(scale: f32) -> f32 {
    INTERFACE_SCALE_STEPS
        .iter()
        .copied()
        .fold(1., |best, step| {
            if (step - scale).abs() < (best - scale).abs() {
                step
            } else {
                best
            }
        })
}

/// ⌘+, ⌘− and ⌘0: the size one step up or down, held at the ends, or 100%.
pub fn zoomed_interface_scale(scale: f32, change: i8) -> f32 {
    if change == 0 {
        return 1.;
    }
    let steps = INTERFACE_SCALE_STEPS;
    let index = steps
        .iter()
        .position(|step| *step == nearest_interface_step(scale))
        .unwrap_or(1) as i32;
    steps[(index + i32::from(change.signum())).clamp(0, steps.len() as i32 - 1) as usize]
}

impl Appearance {
    /// Read a stored appearance (`loadAppearance`). `legacy` says it came
    /// from an older key (v4 or v3), whose 110% was the implicit default
    /// and is read as 100%.
    pub fn from_value(value: &Value, legacy: bool) -> Appearance {
        let defaults = Appearance::default();
        let empty = Map::new();
        let fields = value.as_object().unwrap_or(&empty);
        let field = |name: &str| fields.get(name);
        let interface_scale = number_or(
            field("interfaceScale"),
            defaults.interface_scale,
            INTERFACE_SCALE_RANGE,
        );
        let hidden = field("hiddenTitlebarTools")
            .and_then(Value::as_array)
            .map(|tools| {
                TitlebarTool::ALL
                    .iter()
                    .copied()
                    .filter(|tool| {
                        tools
                            .iter()
                            .any(|stored| stored.as_str() == Some(tool.tag()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Appearance {
            interface_language: choice(field("interfaceLanguage"), defaults.interface_language),
            interface_scale: if legacy && (interface_scale - 1.1).abs() < 1e-6 {
                defaults.interface_scale
            } else {
                interface_scale
            },
            editor_font_size: number_or(
                field("editorFontSize"),
                defaults.editor_font_size,
                FONT_SIZE_RANGE,
            ),
            source_font: normalize_font_name(field("sourceFont")),
            source_line_height: normalize_line_height(
                field("sourceLineHeight"),
                defaults.source_line_height,
            ),
            prose_font: normalize_font_name(field("proseFont")),
            prose_font_size: number_or(
                field("proseFontSize"),
                defaults.prose_font_size,
                FONT_SIZE_RANGE,
            ),
            prose_line_height: normalize_line_height(
                field("proseLineHeight"),
                defaults.prose_line_height,
            ),
            prose_line_width: choice(field("proseLineWidth"), defaults.prose_line_width),
            agent_font_size: number_or(
                field("agentFontSize"),
                defaults.agent_font_size,
                AGENT_FONT_SIZE_RANGE,
            )
            .round(),
            editor_keymap: choice(field("editorKeymap"), defaults.editor_keymap),
            // Absent means "never chose"; only an explicit false turns it off.
            editor_spellcheck: field("editorSpellcheck") != Some(&Value::Bool(false)),
            python_code_help: field("pythonCodeHelp") != Some(&Value::Bool(false)),
            ruff_hints: field("ruffHints") != Some(&Value::Bool(false)),
            smart_typography: field("smartTypography") == Some(&Value::Bool(true)),
            typewriter_mode: field("typewriterMode") == Some(&Value::Bool(true)),
            max_open_tabs: super::tab_limit::read(field("maxOpenTabs")),
            interface_sounds: field("interfaceSounds") != Some(&Value::Bool(false)),
            toast_position: choice(field("toastPosition"), defaults.toast_position),
            hidden_titlebar_tools: hidden,
            tab_style: choice(field("tabStyle"), defaults.tab_style),
            tint: choice(field("tint"), defaults.tint),
            accent: field("accent")
                .and_then(Value::as_str)
                .and_then(Accent::parse)
                .unwrap_or(defaults.accent),
            theme: field("theme")
                .and_then(Value::as_str)
                .filter(|id| lattice_theme_id(id))
                .unwrap_or_default()
                .to_string(),
            translucency: choice(field("translucency"), defaults.translucency),
            code_theme: choice(field("codeTheme"), defaults.code_theme),
            code_theme_variant: choice(field("codeThemeVariant"), defaults.code_theme_variant),
        }
    }
}

/// Everything Settings keeps for the GPUI app.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme_preference: ThemePreference,
    pub appearance: Appearance,
    pub auto_build_mode: AutoBuildMode,
    /// Builds keep their intermediate files (`.aux`, `.log`, SyncTeX map, …)
    /// in the project's hidden `.research/build/` instead of beside each
    /// document: lattice-core's `AuxFiles::Hidden`.
    pub hidden_build_files: bool,
    /// "Your name": what signs comments when no Git or Overleaf name does.
    pub author_name: String,
    /// Settings › Editor › Citation command: what ⌘⇧K's picker starts on.
    pub citation_command: CitationCommand,
    /// The writer's own citation template, kept while another command is
    /// the default; "" until they write one.
    pub citation_template: String,
    pub settings_tab: SettingsTab,
    /// Source or Visual, for every `.tex` file (`lattice.latex-view.v1`).
    pub latex_view: LatexView,
    /// The view Markdown files open in, as last chosen in a file's strip.
    pub markdown_view: MarkdownView,
    /// The view `.bib` files open in, as last chosen in a file's strip.
    pub bib_view: BibView,
    /// Settings › Overleaf › Sync mode, shared by every window.
    pub overleaf_sync_mode: OverleafSyncMode,
    /// Settings › Overleaf › When you delete a file here.
    pub overleaf_remote_delete: OverleafRemoteDelete,
    /// The LuaLaTeX live preview choice by project folder
    /// (`lattice.live-preview.v1`); never trimmed, so one turned off stays off.
    pub live_preview: std::collections::BTreeMap<String, bool>,
    /// rtex was removed: off in every project, and no longer on by default
    /// (`lattice.live-preview-removed.v1`).
    pub live_preview_removed: bool,
    /// The build output docked under the PDF (true) or floating over it
    /// (false), for every project (`lattice.build-output-docked.v1`); `None`
    /// until the writer chooses, when a build that succeeded docks.
    pub build_output_docked: Option<bool>,
    /// Adding a paper also saves its full text (Markdown and overview), not
    /// only its citation (`lattice.papers.save-full-text.v1`); off until turned on.
    pub save_full_text: bool,
    /// Settings › Editor & builds › Beta updates: the app checks its release
    /// channel (`crate::updater`) only while this is on; off until turned on.
    pub app_updates: bool,
    /// Settings › Agent › MCP host: the local socket a CLI reaches Lattice's
    /// tools over (lattice#1454); off until turned on, and open only while the app runs.
    pub mcp_host: bool,
    pub agent_panel_consent: PanelConsent,
    pub link_destination: LinkDestination,
    /// History › Compare versions wraps long source-diff lines instead of
    /// scrolling sideways (`lattice.history.diff-wrap.v1`); off until turned on.
    pub history_diff_wrap: bool,
    /// Settings › Terminal.
    pub terminal: TerminalSettings,
    /// The commands the writer chose for code files (`run_commands.rs`).
    pub run_commands: crate::RunCommands,
    /// The Python interpreter the writer chose for a project, by its folder
    /// (`pythonEnvironments`). Kept here, never in the project folder, so a
    /// project cannot choose which program the language server runs.
    pub python_environments: std::collections::BTreeMap<String, String>,
}

impl Settings {
    /// Whether the rtex live preview runs in the LuaLaTeX project at `root`:
    /// the writer's choice for it, else on, unless they have removed rtex
    /// (`loadLivePreviewEnabled`).
    pub fn live_preview_enabled(&self, root: &str) -> bool {
        self.live_preview
            .get(root)
            .copied()
            .unwrap_or(!self.live_preview_removed)
    }
}

/// The per-project live preview choices of a stored map, booleans only.
pub fn live_preview_choices(value: Option<&Value>) -> std::collections::BTreeMap<String, bool> {
    value
        .and_then(Value::as_object)
        .map(|choices| {
            choices
                .iter()
                .filter_map(|(root, on)| on.as_bool().map(|on| (root.clone(), on)))
                .collect()
        })
        .unwrap_or_default()
}

/// The version of the file's layout; a file from a newer one is set aside.
pub const FILE_VERSION: u64 = 1;

/// The defaults generation a file was written under (`defaults`): 2 is the
/// one where the open tabs limit became 10 and the line width full. A file
/// without it stores "no limit" and "default" only because they were then
/// the defaults, so reading it once takes the new ones; from then on every
/// stored value is the writer's.
pub const DEFAULTS_GENERATION: u64 = 2;

/// The settings file's key listing which settings the writer has changed
/// since the file carried [`DEFAULTS_GENERATION`], as `appearance.<key>` or
/// `<key>`, so a later change of a default can tell a choice from a default.
pub const USER_SET_KEY: &str = "userSet";

impl Settings {
    /// Read the GPUI app's settings file, each field on its own.
    pub fn from_value(value: &Value) -> Settings {
        let defaults = Settings::default();
        let field = |name: &str| value.get(name);
        let old_defaults = value.is_object()
            && field("defaults")
                .and_then(Value::as_u64)
                .is_none_or(|generation| generation < DEFAULTS_GENERATION);
        let mut settings = Settings {
            theme_preference: choice(field("themePreference"), defaults.theme_preference),
            appearance: field("appearance")
                .map(|appearance| Appearance::from_value(appearance, false))
                .unwrap_or_default(),
            auto_build_mode: choice(field("autoBuildMode"), defaults.auto_build_mode),
            hidden_build_files: field("hiddenBuildFiles") == Some(&Value::Bool(true)),
            author_name: field("authorName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            citation_command: choice(field("citationCommand"), defaults.citation_command),
            citation_template: field("citationTemplate")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            settings_tab: choice(field("settingsTab"), defaults.settings_tab),
            latex_view: choice(field("latexView"), defaults.latex_view),
            markdown_view: choice(field("markdownView"), defaults.markdown_view),
            bib_view: choice(field("bibView"), defaults.bib_view),
            overleaf_sync_mode: choice(field("overleafSyncMode"), defaults.overleaf_sync_mode),
            overleaf_remote_delete: choice(
                field("overleafRemoteDelete"),
                defaults.overleaf_remote_delete,
            ),
            live_preview: live_preview_choices(field("livePreview")),
            live_preview_removed: field("livePreviewRemoved") == Some(&Value::Bool(true)),
            build_output_docked: field("buildOutputDocked").and_then(Value::as_bool),
            save_full_text: field("saveFullText") == Some(&Value::Bool(true)),
            app_updates: field("appUpdates") == Some(&Value::Bool(true)),
            mcp_host: field("mcpHost") == Some(&Value::Bool(true)),
            agent_panel_consent: choice(field("agentPanelConsent"), defaults.agent_panel_consent),
            link_destination: choice(field("linkDestination"), defaults.link_destination),
            history_diff_wrap: field("historyDiffWrap") == Some(&Value::Bool(true)),
            terminal: TerminalSettings::from_value(field("terminal")),
            run_commands: crate::run_commands::read(field("runCommands")),
            python_environments: field("pythonEnvironments")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(root, python)| {
                    let python = python.as_str()?.trim();
                    (!python.is_empty()).then(|| (root.clone(), python.to_owned()))
                })
                .collect(),
        };
        if old_defaults {
            let appearance = &mut settings.appearance;
            if appearance.max_open_tabs == 0 {
                appearance.max_open_tabs = super::tab_limit::DEFAULT_OPEN_TAB_LIMIT;
            }
            if appearance.prose_line_width == ProseLineWidth::Default {
                appearance.prose_line_width = ProseLineWidth::Full;
            }
        }
        settings
    }

    pub fn to_value(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Some(object) = value.as_object_mut() {
            object.insert("version".into(), FILE_VERSION.into());
            object.insert("defaults".into(), DEFAULTS_GENERATION.into());
        }
        value
    }
}

#[cfg(test)]
mod tests;
