use super::*;
use serde_json::json;

#[test]
fn an_empty_store_is_the_tauri_apps_defaults() {
    let appearance = Appearance::from_value(&Value::Null, false);
    assert_eq!(appearance, Appearance::default());
    assert_eq!(appearance.toast_position, ToastPosition::BottomRight);
    assert_eq!(appearance.translucency, Translucency::Subtle);
    assert_eq!(appearance.tab_style, TabStyle::Filled);
    assert!(appearance.editor_spellcheck);
    let off = Appearance::from_value(&serde_json::json!({ "editorSpellcheck": false }), false);
    assert!(!off.editor_spellcheck);
    assert!(appearance.python_code_help);
    let no_python = Appearance::from_value(&serde_json::json!({ "pythonCodeHelp": false }), false);
    assert!(!no_python.python_code_help);
    assert!(appearance.ruff_hints);
    let no_ruff = Appearance::from_value(&serde_json::json!({ "ruffHints": false }), false);
    assert!(!no_ruff.ruff_hints);
    // A stored choice to keep Ruff on survives as it is.
    let kept = Appearance::from_value(&serde_json::json!({ "ruffHints": true }), false);
    assert!(kept.ruff_hints);
    assert!(!appearance.smart_typography);
    let smart = Appearance::from_value(&serde_json::json!({ "smartTypography": true }), false);
    assert!(smart.smart_typography);
    assert!(!appearance.typewriter_mode);
    let typewriter = Appearance::from_value(&serde_json::json!({ "typewriterMode": true }), false);
    assert!(typewriter.typewriter_mode);
}

#[test]
fn each_field_is_read_on_its_own() {
    let appearance = Appearance::from_value(
        &json!({
            "interfaceLanguage": "zh-CN",
            "interfaceScale": 5,
            "editorFontSize": "16",
            "sourceFont": "  \"Fira Code\";  ",
            "sourceLineHeight": 1.63,
            "proseFontSize": 0,
            "proseLineHeight": -1,
            "editorKeymap": "vim",
            "interfaceSounds": "no",
            "toastPosition": "top-left",
            "hiddenTitlebarTools": ["git", "nope", "comments"],
            "tabStyle": "outlined",
            "tint": "sage",
            "accent": "#3D7AF2",
            "translucency": "strong",
            "codeTheme": "tokyo-night",
            "codeThemeVariant": "dark"
        }),
        false,
    );
    assert_eq!(appearance.interface_language, InterfaceLanguage::ZhCn);
    assert_eq!(appearance.interface_scale, 1.35);
    assert_eq!(appearance.editor_font_size, 16.);
    assert_eq!(appearance.source_font, "Fira Code");
    assert_eq!(appearance.source_line_height, 1.65);
    assert_eq!(appearance.prose_font_size, PROSE_FONT_SIZE);
    assert_eq!(appearance.prose_line_height, PROSE_LINE_HEIGHT);
    assert_eq!(appearance.editor_keymap, EditorKeymap::Vim);
    // Only an explicit false turns a switch off.
    assert!(appearance.interface_sounds);
    assert_eq!(appearance.toast_position, ToastPosition::BottomRight);
    assert_eq!(
        appearance.hidden_titlebar_tools,
        vec![TitlebarTool::Comments, TitlebarTool::Git]
    );
    assert_eq!(appearance.tab_style, TabStyle::Outlined);
    assert_eq!(appearance.tint, Tint::Sage);
    assert_eq!(appearance.accent, Accent::Custom("#3d7af2".into()));
    assert_eq!(appearance.accent.custom_rgb(), Some([0x3d, 0x7a, 0xf2]));
    assert_eq!(appearance.code_theme, CodeTheme::TokyoNight);
    assert_eq!(appearance.code_theme_variant, CodeThemeVariant::Dark);
}

#[test]
fn the_agent_font_size_is_read_apart_from_the_editors() {
    let read = |stored| Appearance::from_value(&stored, false).agent_font_size;
    assert_eq!(read(json!({})), AGENT_FONT_SIZE);
    assert_eq!(
        read(json!({ "agentFontSize": 16, "editorFontSize": 20 })),
        16.
    );
    assert_eq!(read(json!({ "agentFontSize": "15" })), 15.);
    assert_eq!(read(json!({ "agentFontSize": 15.4 })), 15.);
    assert_eq!(read(json!({ "agentFontSize": 4 })), AGENT_FONT_SIZE_RANGE.0);
    assert_eq!(
        read(json!({ "agentFontSize": 99 })),
        AGENT_FONT_SIZE_RANGE.1
    );
    assert_eq!(read(json!({ "agentFontSize": "big" })), AGENT_FONT_SIZE);
    let stored = serde_json::to_value(Appearance {
        agent_font_size: 18.,
        ..Appearance::default()
    })
    .unwrap();
    assert_eq!(stored["agentFontSize"], json!(18.));
    assert_eq!(read(stored), 18.);
}

#[test]
fn the_line_width_is_read_as_a_choice() {
    let read = |stored| Appearance::from_value(&stored, false).prose_line_width;
    assert_eq!(read(json!({})), ProseLineWidth::Full);
    assert_eq!(
        read(json!({ "proseLineWidth": "default" })),
        ProseLineWidth::Default
    );
    assert_eq!(
        read(json!({ "proseLineWidth": "120ch" })),
        ProseLineWidth::Ch120
    );
    assert_eq!(
        read(json!({ "proseLineWidth": "full" })),
        ProseLineWidth::Full
    );
    assert_eq!(
        read(json!({ "proseLineWidth": "90ch" })),
        ProseLineWidth::Full
    );
    assert_eq!(read(json!({ "proseLineWidth": 120 })), ProseLineWidth::Full);
    let stored = serde_json::to_value(Appearance {
        prose_line_width: ProseLineWidth::Ch80,
        ..Appearance::default()
    })
    .unwrap();
    assert_eq!(stored["proseLineWidth"], json!("80ch"));
    assert_eq!(read(stored), ProseLineWidth::Ch80);
}

#[test]
fn the_agent_zoom_is_its_size_over_synaras_own() {
    assert_eq!(agent_font_zoom(AGENT_FONT_SIZE), 1.);
    assert!((agent_font_zoom(19.5) - 1.5).abs() < 1e-6);
    assert_eq!(
        agent_font_zoom(40.),
        AGENT_FONT_SIZE_RANGE.1 / AGENT_FONT_SIZE
    );
}

#[test]
fn a_legacy_store_reads_its_implicit_110_percent_as_100() {
    let stored = json!({ "interfaceScale": 1.1 });
    assert_eq!(Appearance::from_value(&stored, true).interface_scale, 1.);
    assert_eq!(Appearance::from_value(&stored, false).interface_scale, 1.1);
}

#[test]
fn interface_size_steps_and_zoom() {
    assert_eq!(nearest_interface_step(1.04), 1.);
    assert_eq!(nearest_interface_step(1.3), 1.35);
    assert_eq!(zoomed_interface_scale(1., 1), 1.1);
    assert_eq!(zoomed_interface_scale(1.35, 1), 1.35);
    assert_eq!(zoomed_interface_scale(0.9, -1), 0.9);
    assert_eq!(zoomed_interface_scale(1.2, 0), 1.);
}

#[test]
fn the_settings_file_round_trips() {
    let mut settings = Settings {
        theme_preference: ThemePreference::Dark,
        latex_view: LatexView::Visual,
        markdown_view: MarkdownView::Preview,
        bib_view: BibView::Split,
        ..Default::default()
    };
    settings.appearance.accent = Accent::Preset(AccentPreset::Teal);
    settings.appearance.hidden_titlebar_tools = vec![TitlebarTool::Browser];
    settings.auto_build_mode = AutoBuildMode::Manual;
    settings.hidden_build_files = true;
    settings.author_name = "Ada".into();
    settings.settings_tab = SettingsTab::Editor;
    settings.live_preview.insert("/papers/thesis".into(), false);
    settings.live_preview_removed = true;
    settings.history_diff_wrap = true;
    let value = settings.to_value();
    assert_eq!(value["livePreview"]["/papers/thesis"], json!(false));
    assert_eq!(value["historyDiffWrap"], json!(true));
    assert_eq!(value["version"], json!(1));
    assert_eq!(value["appearance"]["accent"], json!("teal"));
    assert_eq!(value["hiddenBuildFiles"], json!(true));
    assert_eq!(value["appearance"]["interfaceLanguage"], json!("system"));
    assert_eq!(Settings::from_value(&value), settings);
}

#[test]
fn live_preview_is_on_unless_turned_off_or_removed() {
    let mut settings = Settings::default();
    assert!(settings.live_preview_enabled("/a"));
    settings.live_preview.insert("/a".into(), false);
    assert!(!settings.live_preview_enabled("/a"));
    settings.live_preview_removed = true;
    assert!(!settings.live_preview_enabled("/b"));
    settings.live_preview.insert("/b".into(), true);
    assert!(settings.live_preview_enabled("/b"));
}

/// Settings › Editor & builds › Open links in (`gpui/docs/browser.md`): the
/// default browser, as before, until the writer chooses the Browser panel,
/// and the choice is kept in the settings file.
#[test]
fn links_open_in_the_default_browser_until_the_panel_is_chosen() {
    assert_eq!(
        Settings::from_value(&Value::Null).link_destination,
        LinkDestination::External
    );
    let panel = Settings::from_value(&json!({ "linkDestination": "panel" }));
    assert_eq!(panel.link_destination, LinkDestination::Panel);
    assert_eq!(panel.to_value()["linkDestination"], json!("panel"));
    let unknown = Settings::from_value(&json!({ "linkDestination": "new-tab" }));
    assert_eq!(unknown.link_destination, LinkDestination::External);
}

// The captain's words: "我们打开的标签页应该默认最多 10 个吧，并且行宽默认全宽",
// and, for writers whose file stores the old defaults, a one-time change.
#[test]
fn a_file_from_before_the_new_defaults_takes_them_once_and_then_keeps_every_choice() {
    let old = json!({ "version": 1, "appearance": {
        "maxOpenTabs": 0, "proseLineWidth": "default" } });
    let read = Settings::from_value(&old);
    assert_eq!(read.appearance.max_open_tabs, 10);
    assert_eq!(read.appearance.prose_line_width, ProseLineWidth::Full);

    let kept = json!({ "version": 1, "appearance": {
        "maxOpenTabs": 15, "proseLineWidth": "80ch" } });
    let read = Settings::from_value(&kept);
    assert_eq!(read.appearance.max_open_tabs, 15);
    assert_eq!(read.appearance.prose_line_width, ProseLineWidth::Ch80);

    // Written once, the file carries the mark, so a stored 0 is now "no
    // limit" chosen and "default" is the 760px column chosen.
    let mut chosen = read.clone();
    chosen.appearance.max_open_tabs = 0;
    chosen.appearance.prose_line_width = ProseLineWidth::Default;
    let written = chosen.to_value();
    assert_eq!(written["defaults"], json!(DEFAULTS_GENERATION));
    let again = Settings::from_value(&written);
    assert_eq!(again.appearance.max_open_tabs, 0);
    assert_eq!(again.appearance.prose_line_width, ProseLineWidth::Default);
}
