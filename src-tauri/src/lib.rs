//! Lattice's Rust host: the Tauri application shell.
//!
//! `run` wires plugins, the window lifecycle and the command table together.
//! Which project each window shows lives in `app_state`; most handlers live in
//! `ipc`, a few self-contained features register their own, and the behaviour
//! behind them lives in the domain modules of `lattice_core`, imported below
//! under their own names.

mod app_log;
mod app_restart;
mod browser_host;
mod desktop_window;
mod ipc;
#[cfg(any(target_os = "linux", test))]
mod linux_release_notice;
mod mcp_host;
mod open_request;
mod open_slide_presenter;
mod pdf_window;
mod project_tab_groups;
mod save_before_close;
mod saved_downloads;
mod title_bar;
mod window_chrome;
mod window_labels;
#[cfg(windows)]
mod window_placement;
#[cfg(target_os = "linux")]
mod xlib_threads;

#[cfg(target_os = "macos")]
use lattice_core::process_inspector;
#[cfg(test)]
use lattice_core::test_support;
use lattice_core::{
    agent_literature, app_identity, app_state, bib_turn_guard, citation_audit, citation_format,
    citation_health, command_diagnostics, commands, diagnostic_logs, doctor, episteme, export,
    flashtex_preview, format_latex, fs_watch, git, harper, http, latex, link_preview, literature,
    literature_credentials, live_preview, model_endpoint, models, overleaf, overleaf_rt,
    paper_pdf_proxy, papers, pdf_pages, presentation, project, python_env, research_env,
    review_pdf, spelling, synara, terminal, tex_setup, texcount, texlab, util, wide_event, zotero,
};

// Also the label Tauri gives the window declared in tauri.conf.json.
use app_state::{AppState, MAIN_WINDOW_LABEL};
pub(crate) use desktop_window::workspace_window;
use tauri::{AppHandle, Manager, Runtime};
pub(crate) use window_labels::is_workspace_window;
use window_labels::window_state_tracks;

pub(crate) fn show_desktop_window(app: &AppHandle) -> Result<(), String> {
    let window = match app.get_webview_window(MAIN_WINDOW_LABEL) {
        Some(window) => {
            window.show().map_err(|error| format!("Could not show the Lattice window: {error}"))?;
            window
        }
        None => workspace_window(app, MAIN_WINDOW_LABEL, true)
            .map_err(|error| format!("Could not create the Lattice window: {error}"))?,
    };
    let _ = window.set_focus();
    Ok(())
}

fn shutdown_child_runtimes<R: Runtime>(app: &AppHandle<R>) {
    app.state::<synara::SynaraRuntime>().shutdown();
    app.state::<presentation::PresentationRuntime>().shutdown();
    app.state::<episteme::EpistemeRuntime>().shutdown();
    app.state::<AppState>().stop_all_live_previews();
    app.state::<AppState>().cancel_all_changes_exports();
    app.state::<AppState>().terminals.close_all_and_wait();
    git::clone::cancel_all();
    app.state::<mcp_host::McpHost>().shutdown();
}

fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    pdf_window::on_window_event(window, event);
    // A call that names no project goes to the window used last.
    if matches!(event, tauri::WindowEvent::Focused(true)) {
        if let Some(host) = window.try_state::<mcp_host::McpHost>() {
            host.used(window.label());
        }
    }
    // The page saves its last edits first; the window closes once it has.
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if save_before_close::on_close_requested(window.app_handle(), window.label()) {
            api.prevent_close();
        }
    }
    // A closed window's project must stop being anyone's project, or its
    // language server and Overleaf socket outlive it for the next window.
    if matches!(event, tauri::WindowEvent::Destroyed) {
        save_before_close::forget(window.app_handle(), window.label());
        window.state::<app_restart::AppRestart>().forget(window.label());
        git::clone::cancel(window.label());
        // Its page never released its deck leases, which block other decks.
        window.state::<presentation::PresentationRuntime>().forget_page(window.label());
        // A tab dropped on this window waits for an answer it can't give now.
        window.state::<ipc::project_tabs::ProjectTabMoves>().reject_destination(window.label());
        window.state::<mcp_host::McpHost>().forget_window(window.label());
        window.state::<open_request::OpenRequests>().forget_window(window.label());
        let state = window.state::<AppState>();
        state.release_window(window.label());
        window.state::<project_tab_groups::ProjectTabGroups>().destroyed(window.label());
        let browser = window.state::<browser_host::BrowserHost>();
        browser.activate_source(window.label(), &state);
        state.retire_unused_projects();
    }
}

/// WebKit reports `Started` when a main-frame navigation commits: the page it
/// replaced never cleaned up, so its leases and live preview are released here.
fn on_page_load<R: Runtime>(
    webview: &tauri::Webview<R>, payload: &tauri::webview::PageLoadPayload<'_>,
) {
    if payload.event() == tauri::webview::PageLoadEvent::Started {
        // A PDF window's page shows its owner's project and owns none of this.
        if pdf_window::is_pdf_window(webview.label()) {
            return;
        }
        // The new page opens its PDF window again if its project keeps one.
        pdf_window::close_owned(webview.app_handle(), webview.label());
        // The new page enables saving before close again once it can.
        save_before_close::forget(webview.app_handle(), webview.label());
        git::clone::cancel(webview.label());
        if let Some(restart) = webview.try_state::<app_restart::AppRestart>() {
            restart.forget(webview.label());
        }
        if let Some(runtime) = webview.try_state::<presentation::PresentationRuntime>() {
            runtime.forget_page(webview.label());
        }
        // The page that would have answered a tab dropped on it is gone.
        if let Some(moves) = webview.try_state::<ipc::project_tabs::ProjectTabMoves>() {
            moves.reject_destination(webview.label());
        }
        // The page that was asked what it shows is gone.
        if let Some(host) = webview.try_state::<mcp_host::McpHost>() {
            host.pages.forget_window(webview.label());
        }
        // Nothing is left to draw a live preview that page had started, or
        // the terminals it had open.
        if let Some(state) = webview.try_state::<AppState>() {
            if let Ok(Some(root)) = state.root_for(webview.label()) {
                state.project(&root).stop_live_preview();
            }
            state.terminals.close_window(webview.label());
        }
    }
}

/// Where the core finds the bundled sidecars and this build's app folders.
fn resources(app: &tauri::App) -> tauri::Result<lattice_core::host::Resources> {
    let resource_dir = app.path().resource_dir()?;
    Ok(lattice_core::host::Resources {
        bundle_dir: lattice_core::host::development_bundle()
            .map_or(resource_dir, std::path::Path::to_path_buf),
        app_data_dir: app.path().app_data_dir()?,
        app_cache_dir: app.path().app_cache_dir()?,
    })
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    log::info!(target: "lattice::app", "Lattice {} starting", app.package_info().version);
    app.manage(AppState::from_environment());
    app.manage(open_request::OpenRequests::default());
    app.manage(browser_host::BrowserHost::default());
    app.manage(save_before_close::SaveBeforeClose::default());
    app.manage(ipc::project_tabs::ProjectTabMoves::default());
    app.manage(mcp_host::McpHost::default());
    app.manage(app_restart::AppRestart::default());
    let resources = resources(app)?;
    let events = std::sync::Arc::new(ipc::WindowEvents(app.handle().clone()));
    app.manage(synara::SynaraRuntime::new(&resources, events));
    app.manage(presentation::PresentationRuntime::new(&resources)?);
    app.manage(episteme::EpistemeRuntime::default());
    app.manage(ipc::plugins::Plugins::new(&resources));
    app.manage(ipc::themes::Themes::new(&resources));
    let background = browser_host::launched_as_host();
    let launched_with_target = !background
        && std::env::var_os("LATTICE_PROJECT").is_none()
        && open_request::apply_startup_open_arg(
            &app.state::<AppState>(),
            &app.state::<open_request::OpenRequests>(),
        );
    // Explicit, file-association, and browser-host launches keep their own
    // workspace and leave the saved tab groups intact for the next plain launch.
    let restore_tabs =
        !background && std::env::var_os("LATTICE_PROJECT").is_none() && !launched_with_target;
    app.manage(if restore_tabs {
        project_tab_groups::ProjectTabGroups::load(&resources.app_data_dir)
    } else {
        project_tab_groups::ProjectTabGroups::default()
    });
    if let Err(reason) = app.state::<browser_host::BrowserHost>().start(app.handle()) {
        if background {
            return Err(std::io::Error::other(reason).into());
        }
        // A desktop launch works without the optional loopback service; only
        // Open in browser needs it, and that reports the failure again.
        log::warn!(target: "lattice::browser", "{reason}");
    }
    if background {
        app.state::<browser_host::BrowserHost>().keep_resident();
    }
    mcp_host::start_up(app.handle());
    // After an update changed a tool pin, this rebuilds the uvx
    // environment now instead of during the user's first import.
    tauri::async_runtime::spawn_blocking(commands::prewarm_literature_tools);
    // The main window is `create: false` in tauri.conf.json, so no window
    // exists yet: a desktop launch builds it through `workspace_window`.
    if !background && !project_tab_groups::restore_windows(app.handle()) {
        show_desktop_window(app.handle()).map_err(std::io::Error::other)?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    xlib_threads::init();
    // `tauri dev` resolves the sidecars and bundled tools from this checkout.
    // `debug_assertions` is also true for `tauri build --debug`, whose app
    // must use its packaged resources rather than the build machine's source
    // tree; Tauri's development marker tells that package from `tauri dev`.
    if tauri::is_dev() {
        lattice_core::host::set_development_bundle(env!("CARGO_MANIFEST_DIR").into());
    }
    let context = tauri::generate_context!();
    // The process inspector is a bare helper with no identity of its own. Only
    // macOS has one: elsewhere the agent sidecar it serves never starts
    // (synara.rs).
    #[cfg(target_os = "macos")]
    process_inspector::run_if_requested();
    // The Linux bibliography guard is the same kind of helper: it runs the
    // agent sidecar inside its sandbox and exits with it.
    #[cfg(target_os = "linux")]
    synara::run_guard_if_requested();
    app_identity::init(&context.config().identifier);
    http::install_tls_provider();
    if agent_literature::run_cli() || research_env::run_cli() || model_endpoint::run_cli() {
        return;
    }
    // Panics after the log plugin installs its logger land in the log file;
    // earlier ones are dropped silently by the `log` crate, which is fine.
    std::panic::set_hook(Box::new(|info| {
        log::error!(target: "lattice::panic", "{info}");
    }));
    // Operation spans become wide events written through the log plugin below.
    wide_event::init();
    // The core's tasks share Tauri's runtime and blocking pool.
    lattice_core::runtime::install(tauri::async_runtime::handle().inner().clone());
    let mut builder = tauri::Builder::default();
    // Register single-instance first so a second desktop launch hands its file
    // argument off and exits before initializing plugins or windows. Skipped
    // for `--browser-host` and `tauri dev` (which shares the app identifier).
    if !browser_host::launched_as_host() && !tauri::is_dev() {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(open_request::handle_single_instance));
    }
    let builder = builder
        // Registered next so init-time logs from the other plugins are captured.
        .plugin(app_log::plugin().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init());
    let app = builder
        .plugin(tauri_plugin_process::init())
        // Remember the window's size + position across launches.
        // The browser bridge is deliberately hidden. The plugin's default
        // restore path shows every newly created dynamic window, even when its
        // builder says `visible(false)`, so bridge windows must stay outside
        // this lifecycle entirely.
        .plugin(
            tauri_plugin_window_state::Builder::default().with_filter(window_state_tracks).build(),
        )
        .on_window_event(on_window_event)
        .on_page_load(on_page_load)
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            #[cfg(target_os = "linux")]
            linux_release_notice::check_linux_release,
            ipc::workspace::create_project,
            ipc::workspace::list_local_templates,
            ipc::workspace::recent_project_states,
            ipc::workspace::inspect_template_source,
            ipc::workspace::save_local_template,
            ipc::workspace::open_tutorial_project,
            ipc::workspace::initial_project,
            open_request::take_pending_open_confirmation,
            project_tab_groups::load_project_tab_group,
            project_tab_groups::save_project_tab_group,
            ipc::workspace::open_project,
            ipc::workspace::project_shown_elsewhere,
            ipc::workspace::import_project_zip,
            ipc::workspace::export_project_zip,
            ipc::workspace::check_arxiv_package,
            ipc::workspace::cancel_arxiv_check,
            ipc::workspace::export_arxiv_package,
            ipc::workspace::export_journal_figures,
            ipc::workspace::refresh_project,
            ipc::workspace::update_project_manifest,
            ipc::workspace::set_root_document,
            ipc::workspace::set_project_deadline,
            ipc::workspace::set_project_spelling_words,
            ipc::workspace::set_project_grammar_ignores,
            ipc::workspace::set_submission_items,
            ipc::workspace::watch_project,
            ipc::windows::open_project_window,
            ipc::project_tab_drag::project_tab_drag_target,
            mcp_host::panel::mcp_host_state,
            mcp_host::panel::mcp_host_act,
            mcp_host::panel::mcp_host_agent_offer,
            mcp_host::panel::mcp_host_clients,
            mcp_host::panel::mcp_host_disconnect,
            mcp_host::panel::mcp_host_reply,
            ipc::project_tabs::move_project_tab,
            ipc::project_tabs::receive_project_tab,
            ipc::windows::open_in_browser,
            ipc::windows::return_to_desktop,
            ipc::windows::get_app_log_dir,
            ipc::windows::open_app_log_dir,
            save_before_close::restart_lattice,
            app_restart::set_agent_turn_running,
            app_restart::restart_impact,
            ipc::windows::set_window_material,
            ipc::windows::title_bar_double_click,
            ipc::windows::sample_screen_color,
            pdf_window::open_pdf_window,
            pdf_window::close_pdf_window,
            ipc::files::list_project_tree_with_hidden,
            ipc::files::stat_project_file,
            ipc::files::find_moved_project_file,
            ipc::files::read_project_file,
            ipc::files::write_project_file,
            ipc::files::create_project_entry,
            ipc::files::convert_tldr_board,
            ipc::files::create_open_slide_deck,
            ipc::files::delete_project_entry,
            ipc::files::rename_project_entry,
            ipc::files::move_project_entry,
            ipc::files::import_project_assets,
            ipc::files::read_agent_composer_files,
            ipc::files::import_project_files,
            ipc::files::choose_import_entries,
            ipc::files::import_project_sources,
            ipc::files::import_clipboard_image,
            ipc::files::tidy_editor_images,
            ipc::files::editor_images_leaving_with,
            ipc::files::import_editable_figure,
            ipc::files::open_figure_source,
            ipc::files::make_editable_figure,
            ipc::files::refresh_figure_source,
            ipc::files::paste_drawing_file,
            ipc::files::drop_drawing_file,
            ipc::files::clipboard_file_path,
            ipc::files::read_project_asset,
            ipc::files::read_project_asset_range,
            ipc::files::save_project_pdf,
            ipc::files::write_project_bytes,
            ipc::files::prepare_latex_figure,
            ipc::files::save_xlsx,
            ipc::files::save_agent_visual,
            ipc::files::save_source_copy,
            ipc::files::list_annotations,
            ipc::files::save_annotations,
            ipc::files::save_annotation_round,
            ipc::files::read_annotation_round,
            ipc::files::discard_annotation_round,
            ipc::files::restore_annotation_round,
            ipc::search::search_project,
            ipc::search::preview_replace_in_project,
            ipc::search::replace_in_project,
            ipc::search::find_symbol_occurrences,
            ipc::search::rename_symbol,
            ipc::search::list_references,
            ipc::search::list_unused_symbols,
            ipc::search::list_citation_usages,
            ipc::search::list_todos,
            ipc::search::count_project_words,
            ipc::bibliography::list_citations,
            ipc::bibliography::read_bib_entry,
            ipc::bibliography::save_bib_entry,
            ipc::bibliography::read_linked_bibliography,
            ipc::bibliography::read_bibliography_source,
            ipc::bibliography::save_linked_bibliography,
            ipc::bibliography::unlink_bibliography,
            ipc::bibliography::resolve_citation_query,
            ipc::bibliography::remove_reference,
            ipc::bibliography::agent_bibliography_mutation,
            ipc::bibliography::bibliography_audit_scan,
            ipc::bibliography::bibliography_audit_report_load,
            ipc::bibliography::bibliography_audit_report_save,
            ipc::bibliography::bibliography_audit_batch,
            ipc::bibliography::bibliography_audit_entry,
            ipc::bibliography::bibliography_audit_apply,
            ipc::papers::search_literature,
            ipc::papers::import_reference,
            ipc::papers::cancel_reference_import,
            ipc::papers::inspect_local_pdf,
            ipc::papers::add_local_pdf,
            ipc::papers::fetch_paper,
            ipc::papers::cancel_paper_fetch,
            ipc::papers::paper_pdf_preview_url,
            ipc::papers::fetch_web_reference,
            ipc::papers::list_papers,
            ipc::papers::list_bibliography_downloads,
            ipc::papers::refresh_citation_health,
            ipc::papers::search_paper_library,
            ipc::papers::read_paper,
            ipc::papers::read_paper_blog_local,
            ipc::papers::zotero_library,
            ipc::papers::zotero_annotations,
            ipc::papers::open_zotero_link,
            ipc::papers::attach_zotero_pdf,
            ipc::build::build_project,
            ipc::build::compile_repair,
            ipc::build::agent_text_task,
            ipc::build::export_changes_pdf,
            ipc::build::cancel_changes_pdf,
            ipc::build::review_changes_pdf,
            ipc::build::preview_latex_figure,
            ipc::build::abort_build,
            ipc::build::clean_project,
            ipc::build::read_compiled_pdf,
            ipc::build::read_kept_pdf,
            ipc::build::save_compiled_pdf,
            ipc::build::pdf_page_signatures,
            ipc::build::save_review_pdf,
            ipc::build::synctex_edit,
            ipc::build::synctex_view,
            ipc::build::synctex_body_pages,
            ipc::build::synctex_heading_pages,
            ipc::build::run_doctor,
            ipc::build::submission_review,
            ipc::build::harper_lint,
            ipc::build::harper_rules,
            ipc::spelling::spelling_document_language,
            ipc::spelling::spelling_install_dictionary,
            ipc::spelling::spelling_lint,
            ipc::spelling::spelling_dictionaries,
            ipc::build::format_latex,
            ipc::build::texlab_diagnostics,
            ipc::build::texlab_completion,
            ipc::build::texlab_hover,
            ipc::build::texlab_definition,
            ipc::lsp::python_environments,
            ipc::lsp::lsp_start,
            ipc::lsp::lsp_send,
            ipc::lsp::lsp_stop,
            ipc::build::start_tex_install,
            ipc::build::cancel_tex_install,
            ipc::build::start_tex_dependency_install,
            ipc::build::check_tex_package_updates,
            ipc::build::start_tex_package_update,
            ipc::live_preview::live_preview_status,
            ipc::live_preview::live_preview_install,
            ipc::live_preview::live_preview_remove,
            ipc::live_preview::live_preview_start,
            ipc::live_preview::live_preview_stop,
            ipc::live_preview::live_preview_send,
            ipc::live_preview::live_preview_read_file,
            ipc::flashtex_preview::flashtex_preview_status,
            ipc::flashtex_preview::flashtex_preview_install,
            ipc::flashtex_preview::flashtex_preview_start,
            ipc::flashtex_preview::flashtex_preview_stop,
            ipc::flashtex_preview::flashtex_preview_compile,
            ipc::flashtex_preview::flashtex_preview_pdf,
            ipc::flashtex_preview::flashtex_preview_sync,
            ipc::git::git_status,
            ipc::git::git_user_name,
            ipc::git::git_init,
            ipc::git::clone_repository,
            ipc::git::cancel_clone,
            ipc::git::git_log,
            ipc::git::git_show_diff,
            ipc::git::git_compare_files,
            ipc::git::git_compare_file,
            ipc::git::git_restore_file,
            ipc::git::git_restore_project,
            ipc::git::git_auto_commit,
            ipc::history::list_history,
            ipc::history::review_mode_load,
            ipc::history::review_mode_start,
            ipc::history::review_mode_files,
            ipc::history::review_mode_save_base,
            ipc::history::review_mode_stop,
            ipc::history::get_history_entry,
            ipc::history::revert_transaction,
            ipc::history::revert_history_file,
            ipc::history::delete_history_entry,
            ipc::overleaf::overleaf_status,
            ipc::overleaf::overleaf_begin_login,
            ipc::overleaf::overleaf_poll_login,
            ipc::overleaf::overleaf_cancel_login,
            ipc::overleaf::overleaf_disconnect,
            ipc::overleaf::overleaf_list_projects,
            ipc::overleaf::overleaf_resolve_link,
            ipc::overleaf::overleaf_clone_target,
            ipc::overleaf_destination::overleaf_download_parent,
            ipc::overleaf_destination::overleaf_check_download_parent,
            ipc::overleaf::overleaf_local_copies,
            ipc::overleaf::overleaf_reopen_local_copy,
            ipc::overleaf::overleaf_clone_project,
            ipc::overleaf::overleaf_publish_project,
            ipc::overleaf::overleaf_link,
            ipc::overleaf::overleaf_chat_messages,
            ipc::overleaf::overleaf_send_chat_message,
            ipc::overleaf::overleaf_set_permission,
            ipc::overleaf::overleaf_history_updates,
            ipc::overleaf::overleaf_history_diff,
            ipc::overleaf::overleaf_history_files,
            ipc::overleaf::overleaf_history_revert,
            ipc::overleaf::overleaf_history_restore_file,
            ipc::overleaf::overleaf_history_add_label,
            ipc::overleaf::overleaf_history_delete_label,
            ipc::overleaf::overleaf_accept_changes,
            ipc::overleaf::overleaf_change_authors,
            ipc::overleaf::overleaf_delete_entity,
            ipc::overleaf_comments::overleaf_threads,
            ipc::overleaf_comments::overleaf_comment_anchors,
            ipc::overleaf_comments::overleaf_edit_message,
            ipc::overleaf_comments::overleaf_delete_message,
            ipc::overleaf_comments::overleaf_reply_to_thread,
            ipc::overleaf_comments::overleaf_comment_in_document,
            ipc::overleaf_comments::overleaf_resolve_thread,
            ipc::overleaf_comments::overleaf_delete_thread,
            ipc::overleaf::overleaf_preview,
            ipc::overleaf::overleaf_set_paused,
            ipc::overleaf::overleaf_probe,
            ipc::overleaf::overleaf_restore_set_aside,
            ipc::overleaf::overleaf_sync,
            ipc::overleaf_realtime::overleaf_rt_connect,
            ipc::overleaf_realtime::overleaf_rt_disconnect,
            ipc::overleaf_realtime::overleaf_rt_join_doc,
            ipc::overleaf_realtime::overleaf_rt_leave_doc,
            ipc::overleaf_realtime::overleaf_rt_connected_users,
            ipc::overleaf_realtime::overleaf_rt_update_position,
            ipc::overleaf_realtime::overleaf_rt_send_ops,
            ipc::overleaf_realtime::overleaf_rt_doc_ranges,
            ipc::overleaf_realtime::overleaf_rt_send_comment,
            ipc::overleaf_realtime::overleaf_reject_changes,
            ipc::link_preview::link_preview,
            ipc::bibliography::get_citation_format,
            ipc::bibliography::set_citation_format,
            ipc::bibliography::preview_bibliography_format,
            ipc::bibliography::apply_bibliography_format,
            ipc::literature_credentials::get_literature_credentials,
            ipc::literature_credentials::set_literature_credential,
            ipc::literature_credentials::set_literature_contact,
            ipc::literature_credentials::test_literature_credential,
            ipc::agent::get_model_endpoint,
            ipc::agent::save_model_endpoint,
            ipc::agent::remove_model_endpoint,
            ipc::agent::test_model_endpoint,
            ipc::diagnostics::collect_diagnostic_logs,
            ipc::diagnostics::save_problem_report,
            browser_host::dialogs::browser_dialog_open,
            browser_host::dialogs::browser_dialog_save,
            window_chrome::set_pdf_copy_text,
            ipc::agent::synara_ensure_ready,
            ipc::agent::agent_bib_guard_begin,
            ipc::agent::agent_bib_guard_end,
            ipc::agent::agent_bib_guard_pending,
            ipc::agent::agent_bib_guard_resolve,
            ipc::agent::synara_open_skills_folder,
            ipc::agent::synara_open_log_folder,
            ipc::agent::synara_agent_environment,
            ipc::agent::synara_guard_options,
            ipc::agent::synara_set_guard_options,
            ipc::agent::synara_restart,
            ipc::presentation::presentation_ensure_ready,
            ipc::presentation::presentation_release,
            ipc::presentation::presentation_refresh_native_workspace,
            ipc::terminal::terminal_open,
            ipc::terminal::terminal_write,
            ipc::terminal::terminal_run_line,
            ipc::terminal::terminal_shell_choices,
            ipc::terminal::run_file_default_command,
            ipc::terminal::terminal_resize,
            ipc::terminal::terminal_ack,
            ipc::terminal::terminal_running_command,
            ipc::terminal::terminal_close,
            ipc::plugins::plugins_list,
            ipc::plugins::plugins_commands,
            ipc::plugins::plugins_install_folder,
            ipc::plugins::plugins_install_url,
            ipc::plugins::plugins_registry,
            ipc::plugins::plugins_install_registry,
            ipc::plugins::plugins_set_enabled,
            ipc::plugins::plugins_remove,
            ipc::plugins::plugins_set_secret,
            ipc::plugins::plugins_run,
            ipc::plugins::plugins_cancel,
            ipc::themes::themes_list,
            ipc::themes::themes_install_file,
            ipc::themes::themes_remove,
            ipc::themes::themes_reveal_folder,
            ipc::themes::themes_resolve,
            ipc::themes::themes_fit_accent,
            ipc::themes::registry_index,
            ipc::themes::registry_install_theme,
            save_before_close::enable_save_before_close,
            save_before_close::disable_save_before_close,
            save_before_close::finish_save_before_close,
            ipc::episteme::episteme_ensure_workspace,
            ipc::episteme::episteme_start,
            ipc::episteme::episteme_status,
            ipc::episteme::episteme_stop,
            ipc::episteme::episteme_verify_text,
            ipc::episteme::episteme_get_claim,
            ipc::episteme::episteme_ingest_paper,
        ])
        .build(context)
        .expect("error while running tauri application");
    app.run(|app_handle, event| match event {
        tauri::RunEvent::Exit => shutdown_child_runtimes(app_handle),
        // `code` is None only when the last window closed; a restart exits
        // with a code. A browser tab that still needs the host keeps it running.
        tauri::RunEvent::ExitRequested { code: None, api, .. }
            if app_handle.state::<browser_host::BrowserHost>().is_resident() =>
        {
            api.prevent_exit()
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests;
