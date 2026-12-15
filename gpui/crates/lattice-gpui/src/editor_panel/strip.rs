//! The panel's tab and strip: its name, the dirty mark, the tools the strip
//! carries for the document's kind (`documentTools`: the build chip, an HTML,
//! Markdown or `.bib` file's view switch, nothing for a board, sheet or deck) and its ⋯ menu.

use gpui::{App, Context, Focusable as _, IntoElement, SharedString, Window, prelude::*, px};
use gpui_kit::component::dock::Panel;
use lattice_i18n::{t, tc};
use lattice_ui::components::{Menu, MenuAction};
use zed_actions::buffer_search::Deploy;

use super::{
    DocumentView, EditorPanel, ShowSourceView, ShowVisualView, ViewPreview, ViewSource, ViewSplit,
    file_name,
};
use crate::{
    editor_status,
    shell::{
        Build, BuildCurrentDocument, CleanRebuild, ForwardSync, StopBuild, ToggleVimMode,
        commands::{EditRunCommand, RunCurrentFile},
        current_document_blocker,
    },
};

impl EditorPanel {
    /// The tab's name: the file's, and where it is from when it is outside
    /// the project.
    fn tab_label(&self) -> String {
        match &self.origin {
            Some(origin) => format!("{} · {origin}", file_name(&self.path)),
            None => file_name(&self.path),
        }
    }
}

impl Panel for EditorPanel {
    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(self.tab_label().into())
    }

    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.tab_label();
        if self.is_dirty(cx) {
            format!("{name} •")
        } else {
            name
        }
    }

    /// The build chip, at the strip's trailing end as the app puts it; an
    /// HTML file's view switch in its place (`documentTools`: "views").
    fn title_suffix(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        // A board, sheet or deck carries no tools (`documentTools` is null).
        if self.structured.is_some() {
            return None;
        }
        // Short of room the strip keeps only the chip's mark
        // (`HeaderTools::Icon`; the saving `offer_view_switch` registers).
        let panel = gpui_kit::component::dock::PanelId::from(cx.entity_id());
        let icon_only = lattice_ui::dock::tools_icon_only(panel, cx);
        if let Some(switch) = self.view_switch(window, cx) {
            return Some(switch);
        }
        let run =
            crate::run_file::is_runnable(&self.project_root(cx), &self.relative, cx).then(|| {
                editor_status::RunFace {
                    root: self.project_root(cx),
                    relative: self.relative.clone(),
                }
            });
        self.build_chip.update(cx, |chip, cx| {
            chip.set_icon_only(icon_only, cx);
            chip.set_run(run.clone(), cx);
        });
        let width =
            editor_status::build_chip_width(&self.build, run.as_ref(), icon_only, window, cx);
        Some(
            self.build_chip
                .clone()
                .cached(
                    gpui::StyleRefinement::default()
                        .flex_none()
                        .w(width)
                        .h(px(24.)),
                )
                .into_any_element(),
        )
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl EditorPanel {
    /// The editor's own items at the head of its ⋯ menu; each runs on the
    /// editor, wherever focus was when the menu opened.
    pub(crate) fn panel_menu(&self, menu: Menu, cx: &App) -> Menu {
        // A board, sheet or deck adds nothing to the panel's own items.
        if self.structured.is_some() {
            return menu;
        }
        let building = self.build.read(cx).is_running();
        let focus = self.focus_handle(cx);
        let command = |label: &'static str, action: Box<dyn gpui::Action>| {
            MenuAction::dispatch_on(label, action, focus.clone())
        };
        // An HTML, Markdown or `.bib` file's menu repeats its view switch,
        // and has no build.
        if let Some(current) = self.document_view() {
            return menu
                .item(
                    command(t!("Edit"), Box::new(ViewSource))
                        .checked(current == DocumentView::Source),
                )
                .item(
                    command(t!("Split"), Box::new(ViewSplit))
                        .checked(current == DocumentView::Split),
                )
                .item(
                    command(t!("Preview"), Box::new(ViewPreview))
                        .checked(current == DocumentView::Preview),
                )
                .separator()
                .item(command(t!("Find"), Box::new(Deploy::find())))
                .separator()
                .item(
                    command(t!("Vim mode"), Box::new(ToggleVimMode))
                        .checked(crate::app::vim_mode_enabled(cx)),
                );
        }
        // This file once as its own root, or why it has none.
        let blocked = current_document_blocker(self, cx);
        let mut build_current =
            command(t!("Build current document"), Box::new(BuildCurrentDocument))
                .disabled(blocked.is_some());
        if let Some(reason) = blocked {
            build_current = build_current.tooltip(lattice_i18n::tr(reason));
        }
        let runs = crate::run_file::is_runnable(&self.project_root(cx), &self.relative, cx);
        menu.when(runs, |menu| {
            menu.item(
                command(t!("Run"), Box::new(RunCurrentFile))
                    .shortcut(crate::run_file::SHORTCUT_LABEL),
            )
            .item(command(t!("Edit run command…"), Box::new(EditRunCommand)))
            .separator()
        })
        .item(command(t!("Build"), Box::new(Build)).shortcut(crate::shell::BUILD_SHORTCUT_LABEL))
        .item(build_current)
        .item(command(t!("Clean rebuild"), Box::new(CleanRebuild)))
        .when(building, |menu| {
            menu.item(command(t!("Stop the build"), Box::new(StopBuild)))
        })
        .item(command(t!("Reveal cursor in PDF"), Box::new(ForwardSync)))
        .item(command(t!("Find"), Box::new(Deploy::find())))
        // The strip's Source / Visual switch, which goes first when the
        // strip is short of room.
        .when_some(self.latex_view(cx), |menu, view| {
            let visual = view == lattice_settings::LatexView::Visual;
            menu.separator()
                .item(
                    command(tc!("LaTeX editor view", "Source"), Box::new(ShowSourceView))
                        .checked(!visual),
                )
                .item(
                    command(tc!("LaTeX editor view", "Visual"), Box::new(ShowVisualView))
                        .checked(visual),
                )
        })
        .separator()
        .item(
            command(t!("Vim mode"), Box::new(ToggleVimMode))
                .checked(crate::app::vim_mode_enabled(cx)),
        )
    }
}
