//! The images the visual editor loads and saves for a Markdown file:
//! `md:load-asset` and `md:import-asset`. An image saved from a Markdown file
//! is recorded so the app can move it out once nothing mentions it, and a
//! held one comes back when the page asks for it (`shell/editor_images.rs`).

use gpui::{AppContext as _, Context};
use serde_json::Value;

use super::{FIGURES, StructuredDocument, image_file_name, is_pdf, text};

impl StructuredDocument {
    pub(super) fn load_asset(&mut self, id: u64, payload: &Value, cx: &mut Context<Self>) {
        let path = text(payload, "path").unwrap_or_default();
        if is_pdf(&path) {
            self.load_pdf_figure(id, &path, cx);
        } else if !self.root.join(&path).is_file() {
            // The record's lock can be held by a pass reading the project, so
            // the page waits for a held image's return off the UI thread.
            let root = self.root.clone();
            cx.spawn(async move |this, cx| {
                let held = path.clone();
                cx.background_spawn(async move {
                    lattice_core::project::restore_held_image(&root, &held)
                })
                .await;
                this.update(cx, |this, cx| {
                    let url = this.asset_url(&path, cx);
                    this.respond(id, Ok(url.map_or(Value::Null, Value::String)), cx);
                })
                .ok();
            })
            .detach();
        } else {
            let url = self.asset_url(&path, cx);
            self.respond(id, Ok(url.map_or(Value::Null, Value::String)), cx);
        }
    }

    pub(super) fn import_asset(&mut self, id: u64, payload: &Value, cx: &mut Context<Self>) {
        let base64 = text(payload, "base64").unwrap_or_default();
        let name = image_file_name(
            &text(payload, "type").unwrap_or_default(),
            chrono::Utc::now(),
        );
        let root = self.root.clone();
        // Only a Markdown file's images are recorded: a `.tex` file's Visual
        // page saves into the same folder, and its images stay.
        let document = self
            .relative
            .to_ascii_lowercase()
            .ends_with(".md")
            .then(|| self.relative.clone());
        self.answer_off_thread(id, cx, move || {
            let path = lattice_core::project::import_image_bytes(&root, FIGURES, &name, &base64)?;
            if let Some(document) = document
                && let Err(error) =
                    lattice_core::project::record_editor_image(&root, &path, Some(&document))
            {
                log::warn!("could not record the pasted image {path}: {error}");
            }
            Ok(Value::String(path))
        });
    }
}
