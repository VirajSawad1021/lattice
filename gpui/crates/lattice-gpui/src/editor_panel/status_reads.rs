//! What the status bar reads from an editor panel: caret, counts, width and
//! save state.

use std::path::PathBuf;

use gpui::{App, Entity};
use language::Buffer;

use super::{EditorPanel, SaveStatus};

impl EditorPanel {
    pub(crate) fn cursor(&self) -> (u32, u32) {
        self.cursor
    }

    /// The language buffer, for the status bar's counts.
    pub(crate) fn language_buffer(&self) -> &Entity<Buffer> {
        &self.buffer
    }

    pub(crate) fn words(&self) -> Option<usize> {
        self.words
    }

    pub(crate) fn status_width(&self) -> &std::rc::Rc<std::cell::Cell<Option<gpui::Pixels>>> {
        &self.status_width
    }

    pub(crate) fn buffer_todos(&self) -> Option<usize> {
        self.buffer_todos
    }

    /// The folder of the project the file belongs to.
    pub(crate) fn project_root(&self, cx: &App) -> PathBuf {
        self.project.read(cx).root().to_path_buf()
    }

    pub(crate) fn save_status(&self) -> &SaveStatus {
        &self.status
    }
}
