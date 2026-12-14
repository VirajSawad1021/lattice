//! The build chip as the `run_file` steps read and press it: its label and
//! place come from the parity probe, which holds the last chip drawn.

use std::time::Duration;

use anyhow::Result;
use gpui::{App, AsyncApp, Bounds, Entity, Pixels};
use trellis::model::document::panel_of_view;

use crate::{editor_panel::EditorPanel, scenario::Run, shell::Shell};

/// The chip's label as drawn, from the parity probe of its text.
pub(super) fn chip_label() -> Option<String> {
    let regions = lattice_ui::parity::regions();
    let text = regions.get("build-chip")?.texts.get(&0)?;
    text.content.as_ref().map(|label| label.to_string())
}

/// Whether `label` is one the chip draws for the build, never Run or Stop:
/// Build before a build or while one runs, then the last one's time
/// ("0.3 s") or Failed (`editor_status::chip_face`).
pub(super) fn build_face(label: Option<&str>) -> bool {
    label.is_some_and(|label| {
        label == "Build"
            || label == "Failed"
            || label
                .strip_suffix(" s")
                .is_some_and(|seconds| seconds.parse::<f32>().is_ok())
    })
}

impl Run {
    /// Close the PDF, and every file outside `editor`'s panel, and say
    /// whether the PDF is off screen, so a run that raised it would bring it
    /// back. The stage's modules start from the smoke flow's layout, whose
    /// build put the PDF on screen: without this, "raises no PDF" saw that
    /// PDF and failed whatever the run did. The other files go because the
    /// chip probe holds the last chip drawn: a file opened beside the PDF
    /// comes forward when it closes, and its chip could be the one pressed.
    /// The layout's tween runs out before this returns, as a chip pressed
    /// while it still moved took no click.
    pub(super) async fn alone_with(
        &self,
        cx: &mut AsyncApp,
        editor: &Entity<EditorPanel>,
    ) -> Result<bool> {
        self.with_window(cx, {
            let editor = editor.clone();
            move |shell, _, cx| {
                let document = shell.read(cx).document(cx);
                let own = shell.read(cx).view_of_editor(&editor);
                let kept = own
                    .as_deref()
                    .and_then(|view| panel_of_view(&document, view))
                    .map(|panel| panel.views.clone())
                    .unwrap_or_default();
                let mut closing: Vec<String> = document
                    .views
                    .iter()
                    .filter(|(view, record)| record.kind == "file" && !kept.contains(view))
                    .map(|(view, _)| view.clone())
                    .collect();
                closing.push("pdf".into());
                let workspace = shell.read(cx).workspace().clone();
                workspace.update(cx, |workspace, cx| workspace.close(&closing, cx));
            }
        })?;
        self.settle_workspace(cx).await?;
        Ok(cx.update(|cx| !self.shell.read(cx).view_on_screen("pdf", cx)))
    }

    /// Press the build chip with the pointer, as the writer does, and say
    /// whether it was pressed. The probe holds the last chip drawn, in any
    /// panel, so the press waits for one inside the panel of the file in
    /// front and is not made otherwise: a chip pressed in another panel
    /// brought that panel's file forward instead. The notices go first: they
    /// stand at the window's top right, over the chip of a panel that reaches
    /// that edge, and a press there lands on them.
    pub(super) async fn press_chip(&self, cx: &mut AsyncApp) -> Result<bool> {
        cx.update(|cx| crate::notices::install(cx).update(cx, |stack, cx| stack.clear(cx)));
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            front_chip(shell, cx).is_some()
        })
        .await;
        self.flushed(cx).await;
        let Some(bounds) = cx.update(|cx| front_chip(&self.shell, cx)) else {
            return Ok(false);
        };
        self.click_at(cx, bounds.center())?;
        Ok(true)
    }
}

/// The chip the probe holds, when it lies in the panel of the file in front.
fn front_chip(shell: &Entity<Shell>, cx: &App) -> Option<Bounds<Pixels>> {
    let chip = lattice_ui::parity::regions()
        .get("build-chip")
        .and_then(|region| region.bounds)?;
    let shell = shell.read(cx);
    let (panel, ..) = shell.tab_state(&shell.active_editor_path(cx)?, cx)?;
    let panel = shell.workspace().read(cx).panel_bounds(&panel)?;
    panel.contains(&chip.center()).then_some(chip)
}
