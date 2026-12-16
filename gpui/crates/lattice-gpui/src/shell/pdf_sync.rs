//! What the window keeps of SyncTeX between a jump's ask and its answer, as
//! the Tauri app's `use-synctex-navigation.ts` keeps it: which double-click
//! in the PDF is the newest (only its answer lands), and whether a jump to
//! the PDF is being located (the toolbar's locate button spins and waits),
//! and from where.

use gpui::Context;

use super::{Shell, parts::Part};

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(PdfSync::default()),
    views: &[],
    actions: |element, _| element,
    commands: super::parts::no_commands,
};

/// Where a jump to the PDF is made from: the project-relative file, and the
/// caret's 1-based line and its column.
pub(super) type JumpPlace = (String, (u32, u32));

#[derive(Default)]
pub(crate) struct PdfSync {
    /// The newest reverse jump's number.
    pub(super) inverse: u64,
    /// The newest forward jump's number, and whether it is under way.
    pub(super) forward: u64,
    pub(super) locating: bool,
    /// Where the newest forward jump was asked from.
    pub(super) from: Option<JumpPlace>,
}

impl PdfSync {
    /// Whether a jump to the PDF from `place` would only repeat the one
    /// under way. A jump from anywhere else goes ahead: the one under way
    /// drops itself once it finds the caret gone, so the newest place lands
    /// (a second line number pressed while the first waits for its build).
    pub(super) fn repeats(&self, place: &JumpPlace) -> bool {
        self.locating && self.from.as_ref() == Some(place)
    }
}

/// What [`Shell::set_locating`] is told.
pub(super) enum Locating {
    /// A jump to the PDF starts from this place.
    Started(JumpPlace),
    /// The jump with this number ends.
    Ended(u64),
}

impl Shell {
    /// Tell every compiled PDF whether Reveal cursor in PDF can jump now
    /// (the caret is in a .tex or .typ file), and the live one whether a jump is
    /// being located: a root document's tab never spins, for its own jump
    /// or the live PDF's (`use-document-surfaces.tsx` gives document tabs
    /// `canForwardSync` and no `locatingPdf`).
    pub(super) fn refresh_reveal(&mut self, cx: &mut Context<Self>) {
        let enabled = self.active_editor().is_some_and(|editor| {
            let relative = editor.read(cx).relative();
            relative.to_ascii_lowercase().ends_with(".tex")
                || lattice_core::project::is_typst_path(relative)
        });
        let locating = self.parts.get::<PdfSync>().locating;
        let panels = std::iter::once((self.pdf.clone(), locating)).chain(
            self.root_pdfs
                .iter()
                .map(|(_, panel)| (panel.clone(), false)),
        );
        for (panel, locating) in panels.collect::<Vec<_>>() {
            panel.update(cx, |panel, cx| panel.set_reveal(enabled, locating, cx));
        }
    }

    /// A jump to the PDF starts or ends (`change`); either way, the newest
    /// jump's number.
    pub(super) fn set_locating(&mut self, change: Locating, cx: &mut Context<Self>) -> u64 {
        let sync = self.parts.get_mut::<PdfSync>();
        match change {
            Locating::Started(place) => {
                sync.forward += 1;
                sync.locating = true;
                sync.from = Some(place);
            }
            Locating::Ended(generation) if generation == sync.forward => sync.locating = false,
            Locating::Ended(_) => {}
        }
        let generation = sync.forward;
        self.refresh_reveal(cx);
        generation
    }
}

impl Shell {
    /// A double-click in the live PDF at (`x`, `y`) on `page`, with `word`
    /// under it, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub(crate) fn double_click_pdf(
        &mut self,
        page: u32,
        (x, y): (f64, f64),
        word: Option<lattice_editor::latex::synctex_word::SyncTexWord>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.inverse_sync(None, page, x, y, word, window, cx);
    }

    /// The project's PDFs open in tabs of their own, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub(crate) fn file_pdf_tabs(&self) -> Vec<gpui::Entity<crate::pdf::PdfPanel>> {
        self.file_pdfs.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{JumpPlace, PdfSync};

    /// A second line number pressed while the first one's jump waits for
    /// its build (lattice#1837): the jump from the new line goes ahead, and
    /// only a jump from the same place is held back as a repeat.
    #[test]
    fn a_jump_from_another_place_goes_ahead_of_the_one_under_way() {
        let first: JumpPlace = ("chapters/intro.tex".into(), (2, 1));
        let mut sync = PdfSync {
            forward: 1,
            locating: true,
            from: Some(first.clone()),
            ..PdfSync::default()
        };
        assert!(sync.repeats(&first));
        assert!(!sync.repeats(&("chapters/intro.tex".into(), (1, 1))));
        assert!(!sync.repeats(&("main.tex".into(), (2, 1))));
        sync.locating = false;
        assert!(!sync.repeats(&first));
    }
}
