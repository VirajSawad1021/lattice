//! Settings › Editor & builds (`EditorSettingsPane` in settings-dialog.tsx)
//! and Settings › TeX doctor (`doctor-settings.tsx`).
//!
//! The editor's keymap, the citation ⌘⇧K writes (`citation_row.rs`), the
//! name that signs comments and spell checking (the system's checker,
//! `editor_panel/spelling.rs`); the automatic build,
//! cleaning the auxiliary files and, with a project open, its engine, shell
//! escape and whether a build stops at the first error (written to the
//! project's manifest, as the Tauri app writes them); on macOS, Links: where
//! the web links a writer follows open, and the Browser panel's website data
//! (`gpui/docs/browser.md`); and the app's version.
//! The Tauri app's Harper rows (other languages' dictionaries, the project
//! dictionary and the grammar choices) are not here.

use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div,
};
use lattice_core::project::{self, ManifestSettings};
use lattice_i18n::t;
#[cfg(target_os = "macos")]
use lattice_settings::LinkDestination;
use lattice_settings::{AutoBuildMode, EditorKeymap};
use lattice_ui::components::{Button, Field};

use super::{
    controls::{self, PageWidth, Row, Wrap},
    dialog::SettingsDialog,
};
use crate::project::Project;

/// Where every release is published.
const LATEST_RELEASE_URL: &str = "https://github.com/lattice-writer/lattice/releases/latest";

/// A row Settings search can reveal: measured as it is drawn, washed when
/// revealed.
pub(super) fn row(dialog: &SettingsDialog, row: Row, width: PageWidth, cx: &App) -> AnyElement {
    let id = row.id;
    div()
        .relative()
        .child(dialog.measure(id))
        .child(row.revealed(dialog.revealed(id)).render(width, cx))
        .into_any_element()
}

/// Change the project's build settings, through lattice-core's manifest.
fn update_manifest(project: &Entity<Project>, settings: ManifestSettings, cx: &mut App) {
    let root = project.read(cx).root().to_path_buf();
    match project::update_manifest_settings(&root, settings) {
        Ok(_) => project.update(cx, |project, cx| project.reload_manifest(cx)),
        Err(error) => crate::notices::error(t!("Could not save the setting"), error, cx),
    }
}

pub fn render(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let mut groups = vec![editor(dialog, width, window, cx), builds(dialog, width, cx)];
    #[cfg(target_os = "macos")]
    groups.push(links(dialog, width, cx));
    groups.push(updates(dialog, width, cx));
    controls::page(t!("Editor & builds"), width, groups, cx)
}

fn editor(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let citation = super::citation_row::rows(dialog, width, window, cx);
    let settings = super::get(cx).clone();
    let keymap = controls::select(
        "editor-keymap",
        vec![
            (EditorKeymap::Default, t!("Default").into()),
            (EditorKeymap::Vim, "Vim".into()),
            (EditorKeymap::Emacs, "Emacs".into()),
        ],
        settings.appearance.editor_keymap,
        |keymap, _, cx| super::update_appearance(cx, |a| a.editor_keymap = keymap),
    );
    let name = div()
        .w(controls::CONTROL_WIDTH)
        .child(Field::new(&dialog.fields.author_name));
    let spellcheck = controls::switch(
        "spellcheck",
        settings.appearance.editor_spellcheck,
        false,
        |on, _, cx| super::update_appearance(cx, |a| a.editor_spellcheck = on),
    );
    let python_help = controls::switch(
        "python-code-help",
        settings.appearance.python_code_help,
        false,
        |on, _, cx| super::update_appearance(cx, |a| a.python_code_help = on),
    );
    let ruff_hints = controls::switch(
        "ruff-hints",
        settings.appearance.ruff_hints,
        !settings.appearance.python_code_help,
        |on, _, cx| super::update_appearance(cx, |a| a.ruff_hints = on),
    );
    let smart = controls::switch(
        "smart-typography",
        settings.appearance.smart_typography,
        false,
        |on, _, cx| super::update_appearance(cx, |a| a.smart_typography = on),
    );
    let typewriter = controls::switch(
        "typewriter-mode",
        settings.appearance.typewriter_mode,
        false,
        |on, _, cx| super::update_appearance(cx, |a| a.typewriter_mode = on),
    );
    let mut rows = vec![row(
        dialog,
        Row::new("editor-keymap", t!("Editor keymap")).control(keymap),
        width,
        cx,
    )];
    rows.extend(citation);
    rows.extend([
        row(
            dialog,
            {
                // A Git or Overleaf name signs comments ahead of this one, so
                // the row says whose it is; without one, the field is the
                // signature.
                let row = Row::new("author-name", t!("Your name")).control(name);
                match dialog.known_author.clone() {
                    Some(known) => row.description(
                        t!("Comments are signed {0}, from Git or Overleaf", known),
                        cx,
                    ),
                    None => row,
                }
            },
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("spellcheck", t!("Check spelling"))
                .control(spellcheck)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("python-code-help", t!("Python code help"))
                .description(
                    t!("Completion, hover, signatures, errors and go to definition in .py files, from the ty language server."),
                    cx,
                )
                .control(python_help)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("ruff-hints", t!("Ruff hints"))
                .description(
                    t!("Ruff's findings, such as unused imports, beside the language server's, and Format document on .py files. Follows the project's ruff.toml or [tool.ruff]. Needs Python code help."),
                    cx,
                )
                .control(ruff_hints)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("smart-typography", t!("Smart punctuation"))
                .description(
                    t!("Typed quotes curl, -- and --- become dashes and ... an ellipsis in the Markdown visual editor. Code and math stay as typed."),
                    cx,
                )
                .control(smart)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("typewriter-mode", t!("Typewriter mode"))
                .description(
                    t!("The Markdown visual editor keeps the line you are writing in the middle of the pane."),
                    cx,
                )
                .control(typewriter)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
    ]);
    controls::first_group(Some(t!("Editor").into()), rows, cx)
}

fn builds(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let settings = super::get(cx).clone();
    let auto = controls::select(
        "auto-build",
        vec![
            (AutoBuildMode::Manual, t!("Manual only").into()),
            (AutoBuildMode::Automatic, t!("Automatic").into()),
        ],
        settings.auto_build_mode,
        |mode, _, cx| super::update(cx, |settings| settings.auto_build_mode = mode),
    );
    let (cleaning, building) = dialog.busy(cx);
    let has_project = dialog.project.is_some();
    let this = cx.entity();
    let clean = Button::new(
        "aux-files-clean",
        if cleaning {
            t!("Cleaning…")
        } else {
            t!("Clean")
        },
    )
    .compact()
    .disabled(!has_project || cleaning || building)
    .on_click(move |_, _, cx| this.update(cx, |dialog, cx| dialog.clean(cx)));
    let mut rows = vec![
        row(
            dialog,
            Row::new("auto-build", t!("Automatic build")).control(auto),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("aux-files", t!("Auxiliary files")).control(
                div()
                    .w(controls::CONTROL_WIDTH)
                    .flex()
                    .justify_end()
                    .child(clean),
            ),
            width,
            cx,
        ),
        // Takes effect at the next build, which moves each document's files
        // (lattice-core's `latex::AuxFiles`).
        row(
            dialog,
            Row::new("hidden-build-files", t!("Hide auxiliary files"))
                .control(controls::switch(
                    "hidden-build-files",
                    settings.hidden_build_files,
                    false,
                    |on, _, cx| super::update(cx, |settings| settings.hidden_build_files = on),
                ))
                .description(t!("Keep .aux, .log, SyncTeX and other build files in the project’s hidden .research/build folder. The PDF stays beside the document. A document that fails there because a package ignores TeX’s output directory, such as minted 2.x, builds beside itself instead."), cx),
            width,
            cx,
        ),
        row(dialog, typst_support(cx), width, cx),
    ];
    if let Some(project) = dialog.project.clone() {
        let manifest = project.read(cx).manifest().clone();
        let engine_project = project.clone();
        let engine = controls::select(
            "compile-engine",
            vec![
                ("pdf", "pdfLaTeX".into()),
                ("xelatex", "XeLaTeX".into()),
                ("lualatex", "LuaLaTeX".into()),
            ],
            match manifest.engine.as_str() {
                "xelatex" => "xelatex",
                "lualatex" => "lualatex",
                _ => "pdf",
            },
            move |engine, _, cx| {
                update_manifest(
                    &engine_project,
                    ManifestSettings {
                        engine: Some(engine.to_owned()),
                        ..ManifestSettings::default()
                    },
                    cx,
                )
            },
        );
        let trusted_project = project.clone();
        let shell_escape =
            controls::switch("shell-escape", manifest.trusted, false, move |on, _, cx| {
                update_manifest(
                    &trusted_project,
                    ManifestSettings {
                        trusted: Some(on),
                        ..ManifestSettings::default()
                    },
                    cx,
                )
            });
        let halt_project = project.clone();
        // Off, TeX carries on past errors as Overleaf does: every error is
        // listed and the pages that typeset reach the PDF.
        let halt = controls::switch(
            "stop-on-first-error",
            manifest.stop_on_first_error,
            false,
            move |on, _, cx| {
                update_manifest(
                    &halt_project,
                    ManifestSettings {
                        stop_on_first_error: Some(on),
                        ..ManifestSettings::default()
                    },
                    cx,
                )
            },
        );
        rows.push(row(
            dialog,
            Row::new("compile-engine", t!("Compile engine"))
                .description(t!("A project latexmkrc overrides this"), cx)
                .control(engine),
            width,
            cx,
        ));
        rows.push(row(
            dialog,
            Row::new("shell-escape", t!("Allow shell escape"))
                .control(shell_escape)
                .wrap(Wrap::Never),
            width,
            cx,
        ));
        rows.push(row(
            dialog,
            Row::new("stop-on-first-error", t!("Stop on first error"))
                .control(halt)
                .wrap(Wrap::Never),
            width,
            cx,
        ));
        if let Some(live) = dialog.live_preview() {
            rows.extend(live_preview_rows(dialog, &live, width, cx));
        }
    }
    controls::group(Some(t!("Builds").into()), rows, cx)
}

/// The LuaLaTeX live preview switch, for a LuaLaTeX project only, and
/// removing the rtex it downloaded (`live-preview-settings.tsx`). It is on
/// by default, so this is also where a Mac that cannot run it, or a download
/// that failed, is explained: the PDF panel shows neither.
fn live_preview_rows(
    dialog: &SettingsDialog,
    live: &Entity<crate::live_preview::LivePreview>,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> Vec<AnyElement> {
    use crate::live_preview::State;
    let preview = live.read(cx);
    let install = preview.install_status();
    let unavailable = match install {
        Some(install) if !install.supported() => Some(t!("Live preview needs a Mac").to_string()),
        Some(install) if !install.lualatex() => Some(
            t!("Live preview needs LuaLaTeX, and Lattice could not run it. Install TeX Live or BasicTeX, then open the project again")
                .to_string(),
        ),
        _ => None,
    };
    let state = preview.state().clone();
    let message = match &state {
        State::Failed(message) | State::DownloadFailed(message) => message.clone(),
        _ => String::new(),
    };
    // Only state: why it cannot run, its download, a failure. The first
    // download's size is told where it starts (the PDF's pill).
    let description = unavailable.clone().or_else(|| match &state {
        State::Downloading(progress) => Some(
            t!(
                "Downloading rtex… {percent}%",
                percent = (progress * 100.).round() as u32
            )
            .to_string(),
        ),
        State::Failed(_) => {
            Some(t!("Could not start: {message}", message = message.clone()).to_string())
        }
        _ => None,
    });
    let mut rows = Vec::new();
    if preview.available() {
        let switch_live = live.clone();
        let mut switch_row = Row::new("live-preview", t!("Live preview"))
            .control(controls::switch(
                "live-preview",
                preview.enabled() && unavailable.is_none(),
                unavailable.is_some(),
                move |on, _, cx| switch_live.update(cx, |live, cx| live.set_enabled(on, cx)),
            ))
            .wrap(Wrap::Never);
        if let Some(description) = description {
            switch_row = switch_row.description(description, cx);
        }
        rows.push(row(dialog, switch_row, width, cx));
        if let State::DownloadFailed(_) = &state {
            let retry_live = live.clone();
            let retry = Button::new("live-preview-retry", t!("Retry"))
                .compact()
                .on_click(move |_, _, cx| retry_live.update(cx, |live, cx| live.retry(cx)));
            rows.push(row(
                dialog,
                Row::new("live-preview-engine", t!("Live preview engine"))
                    .description(message.clone(), cx)
                    .control(retry),
                width,
                cx,
            ));
        }
    }
    if let Some(install) = install.filter(|install| install.installed()) {
        let removing = preview.removing();
        let description = preview.remove_error().map(str::to_string).unwrap_or_else(|| {
            t!(
                "rtex {version} is downloaded. Removing it turns live preview off in every project.",
                version = install.version()
            )
            .to_string()
        });
        let remove_live = live.clone();
        let remove = Button::new(
            "live-preview-remove",
            if removing {
                t!("Removing…")
            } else {
                t!("Remove")
            },
        )
        .compact()
        .disabled(removing)
        .on_click(move |_, _, cx| remove_live.update(cx, |live, cx| live.remove(cx)));
        rows.push(row(
            dialog,
            Row::new("live-preview-engine", t!("Live preview engine"))
                .description(description, cx)
                .control(remove),
            width,
            cx,
        ));
    }
    rows
}

/// Typst support (`crate::typst`), which the first Typst build downloads:
/// its state, and Remove and Download again, or Download before that.
fn typst_support(cx: &App) -> Row {
    let row = Row::new("typst-support", t!("Typst support"));
    if !crate::typst::available(cx) {
        return row.description(t!("Not available on this computer."), cx);
    }
    let buttons = div()
        .w(controls::CONTROL_WIDTH)
        .flex()
        .justify_end()
        .gap_2();
    match (crate::typst::phase(cx), crate::typst::installed_size(cx)) {
        (crate::typst::Phase::Downloading(_) | crate::typst::Phase::Installing, _) => {
            row.description(t!("Downloading…"), cx)
        }
        (_, Some(bytes)) => row
            .description(
                t!(
                    "Installed ({size} MB). Typst documents compile in Lattice.",
                    size = bytes.div_ceil(1_000_000)
                ),
                cx,
            )
            .control(
                buttons
                    .child(
                        Button::new("typst-download-again", t!("Download again"))
                            .compact()
                            .on_click(|_, _, cx| crate::typst::download(cx)),
                    )
                    .child(
                        Button::new("typst-remove", t!("Remove"))
                            .compact()
                            .on_click(|_, _, cx| crate::typst::ask_remove(cx)),
                    ),
            ),
        _ => row
            .description(
                t!("Not installed. The first Typst build asks to download it."),
                cx,
            )
            .control(
                buttons.child(
                    Button::new("typst-download", t!("Download"))
                        .compact()
                        .on_click(|_, _, cx| crate::typst::download(cx)),
                ),
            ),
    }
}

/// Where the web links a writer follows open (the Agent's, a PDF's, a
/// preview's, the terminal's, Papers'), the default browser or the Browser
/// panel docked in the window, and a way to sign the panel out of every
/// site by emptying its website data store.
#[cfg(target_os = "macos")]
fn links(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let destination = controls::select(
        "link-destination",
        vec![
            (LinkDestination::External, t!("Default browser").into()),
            (LinkDestination::Panel, t!("Browser panel").into()),
        ],
        super::get(cx).link_destination,
        |destination, _, cx| super::update(cx, |settings| settings.link_destination = destination),
    );
    let clear = Button::new("browser-clear-data", t!("Clear Website Data"))
        .compact()
        .on_click(|_, _, cx| crate::browser_panel::clear_website_data(cx));
    let rows = vec![
        row(
            dialog,
            Row::new("link-destination", t!("Open links in"))
                .description(
                    t!("Where a web link opens from the Agent’s conversation, a PDF, a Markdown or HTML preview, the terminal or Papers. A link’s own menu in the Agent can send that one link elsewhere."),
                    cx,
                )
                .control(destination),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("browser-clear-data", t!("Website data"))
                .description(
                    t!("The sign-ins, cookies and caches the Browser panel keeps for the sites it shows. Clearing them signs the panel out of every site."),
                    cx,
                )
                .control(clear),
            width,
            cx,
        ),
    ];
    controls::group(Some(t!("Links").into()), rows, cx)
}

fn updates(
    dialog: &SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    // Lattice updates itself always, as the Tauri app does. Lattice Beta
    // updates itself only from its own channel, and only once the writer
    // turns that on (`crate::updater`); until then each release is on
    // GitHub, as the Tauri app says where it cannot update itself.
    let always = crate::flavor::current().native_lattice;
    let on = always || super::get(cx).app_updates;
    let version = if on {
        Button::new("check-for-updates", t!("Check for updates"))
            .compact()
            .on_click(|_, _, cx| {
                if let Some(updater) = crate::updater::global(cx) {
                    updater.update(cx, |updater, cx| updater.check(true, cx));
                }
            })
            .into_any_element()
    } else {
        Button::new("github-releases", t!("GitHub Releases"))
            .ghost()
            .compact()
            .icon(lattice_ui::Icon::ARROW_RIGHT)
            .on_click(|_, _, cx| cx.open_url(LATEST_RELEASE_URL))
            .into_any_element()
    };
    let mut rows = Vec::new();
    if !always {
        rows.push(row(
            dialog,
            Row::new("app-updates", t!("Beta updates"))
                .control(controls::switch("app-updates", on, false, |on, _, cx| {
                    super::update(cx, |settings| settings.app_updates = on)
                }))
                .description(t!("Check Lattice Beta’s own release channel at launch and every hour, and offer each new version. Off until you turn it on."), cx),
            width,
            cx,
        ));
    }
    rows.push(row(
        dialog,
        Row::new("version", t!("Version"))
            .description(t!("Version {version}", version = lattice_core::VERSION), cx)
            .control(version),
        width,
        cx,
    ));
    controls::group(Some(t!("App updates").into()), rows, cx)
}

/// Settings › TeX doctor: the doctor's report, as its sheet shows it.
pub fn doctor(width: PageWidth, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let center = crate::build::tex_setup::center::center(cx);
    let body = center
        .as_ref()
        .map(|center| center.read(cx).doctor_page(center, cx))
        .unwrap_or_else(|| div().into_any_element());
    controls::page(t!("TeX doctor"), width, vec![body], cx)
}
