//! The sheets a bibliography's visual form opens over the window: Add
//! reference and Format .bib.

use gpui::{AppContext as _, Context, Window};

use super::{BibEditor, add, format, model};

impl BibEditor {
    pub(super) fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let sheet = cx.new(|cx| add::AddReference::new(add::AddTarget::Bib(view), window, cx));
        sheet.update(cx, |sheet, cx| sheet.focus_lookup(window, cx));
        self.adding = Some(sheet);
        cx.notify();
    }

    /// Append `entry` (keyed `key`) to the file, and bring it to the front.
    pub(super) fn add_entry(
        &mut self,
        entry: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let base = self.buffer.read(cx).text();
        let change = model::append_entry(&base, entry, key)?;
        self.splice(&change, cx);
        self.show_all(window, cx);
        window.focus(&self.focus, cx);
        let index = self.rows.iter().rev().find(|row| row.entry.key == key);
        self.selected = Some((key.to_string(), index.map_or(usize::MAX, |row| row.index)));
        self.reveal = self.selected.clone();
        self.detail_open = true;
        self.adding = None;
        cx.notify();
        Ok(())
    }

    pub(super) fn close_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn open_format(&mut self, cx: &mut Context<Self>) {
        let (editor, root, path) = (
            cx.entity().downgrade(),
            self.root.clone(),
            self.path.clone(),
        );
        self.formatting = Some(cx.new(|cx| format::FormatSheet::new(editor, root, path, cx)));
        cx.notify();
    }
}
