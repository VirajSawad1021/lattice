use gpui::AnyWindowHandle;

use super::PdfPanel;

impl PdfPanel {
    /// The live PDF's separate window, while it has one.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn window_handle(&self) -> Option<AnyWindowHandle> {
        self.window.as_ref().map(|(handle, _)| *handle)
    }
}
