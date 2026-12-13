//! The annotation roles of `foundations.css`: amber while a note is open,
//! the blue of `--glyph-tex` while the agent's proposal waits, the violet of
//! `--glyph-style` while its question does, green once accepted, and the
//! secondary text once resolved; every pin's figure in
//! `--annotation-contrast`. The palette carries the amber and its tint; the
//! glyph colours and the contrast are `theme.css`'s, the same in every tint.
//! On a dark page the third set is `theme.css`'s dark-page block
//! (`pdf::dark`'s constants), which outranks the palette: the page is the
//! Tauri app's dark page whatever the chrome's theme is.

use gpui::{Hsla, rgb};
use lattice_ui::{Appearance, palette::Palette};

use super::model::Status;

fn dark(palette: &Palette) -> bool {
    palette.appearance == Appearance::Dark
}

/// `--annotation-proposed-ink` (`--glyph-tex`).
pub fn proposed(palette: &Palette) -> Hsla {
    if dark(palette) {
        rgb(0x8fa5ff)
    } else {
        rgb(0x3b5bd6)
    }
    .into()
}

/// `--annotation-asked-ink` (`--glyph-style`).
pub fn asked(palette: &Palette) -> Hsla {
    if dark(palette) {
        rgb(0xbba3f2)
    } else {
        rgb(0x7a52c4)
    }
    .into()
}

/// `--annotation-pin-text` (`--annotation-contrast`): #FAFAFA in light,
/// never pure white, which still reads at 5.1:1 on the amber.
pub fn pin_text(palette: &Palette) -> Hsla {
    if dark(palette) {
        rgb(0x1a1a1c)
    } else {
        rgb(0xfafafa)
    }
    .into()
}

/// A pin's or chip's ink for `status` (`--annotation-pin-ink`).
pub fn ink(status: Status, palette: &Palette) -> Hsla {
    match status {
        Status::Proposed => proposed(palette),
        Status::Asked => asked(palette),
        Status::Accepted => palette.success,
        Status::Resolved => palette.text_secondary,
        // An answered question waits on the agent, no longer on the writer:
        // the note reads as open again.
        Status::Open | Status::Answered | Status::Rejected | Status::Failed => palette.annotation,
    }
}

/// How much of a lit mark's wash is its rule rather than its tint:
/// `comment-marks.css` mixes the rule into the tint for the passage under the
/// pointer and the open card's. The share is what holds the lit amber at
/// 39.2% while the resting wash rose to 22% — `0.22 + 0.48 × 0.3583` — so the
/// pointer adds to the mark rather than doubling it.
const LIT_RULE_SHARE: f32 = 0.3583;

/// The passage's mark in the source (`comment-marks.css`): its wash and the
/// rule along its bottom, in the note's colour.
#[derive(Clone, Copy)]
pub struct MarkColors {
    pub tint: Hsla,
    pub rule: Hsla,
}

impl MarkColors {
    /// The mark under the pointer, or with its card open: the wash takes the
    /// rule's 35.8% into its tint, as the Tauri app draws it, and the rule goes
    /// to full strength. Every alpha rises — a lit mark that faded would let
    /// the page's words show through it, so the passage and its words read as
    /// one unreadable overlap.
    pub fn lit(&self) -> Self {
        Self {
            tint: Hsla {
                a: self.tint.a * (1. - LIT_RULE_SHARE) + self.rule.a * LIT_RULE_SHARE,
                ..self.tint
            },
            rule: Hsla { a: 1., ..self.rule },
        }
    }
}

/// The mark a dark page takes whatever the chrome's theme is: the inks of
/// `theme.css`'s dark-page block, which the Tauri app draws on a dark page.
pub fn dark_page(status: Status, palette: &Palette) -> MarkColors {
    let ink = dark_page_ink(status);
    let tint = match status {
        Status::Proposed | Status::Asked => ink.opacity(0.10),
        _ => ink.opacity(palette.annotation_highlight.a),
    };
    MarkColors {
        tint,
        rule: ink.opacity(0.70),
    }
}

/// A pin's ink on a dark page (`--dark-page-*`).
pub fn dark_page_ink(status: Status) -> Hsla {
    let ink = match status {
        Status::Proposed => crate::pdf::DARK_PAGE_PROPOSED,
        Status::Asked => crate::pdf::DARK_PAGE_ASKED,
        Status::Accepted => crate::pdf::DARK_PAGE_ACCEPTED,
        _ => crate::pdf::DARK_PAGE_ANNOTATION,
    };
    rgb(ink).into()
}

/// A pin's figure on a dark page (`--dark-page-annotation-contrast`).
pub fn dark_page_pin_text() -> Hsla {
    rgb(crate::pdf::DARK_PAGE_PIN_TEXT).into()
}

pub fn mark(status: Status, palette: &Palette) -> MarkColors {
    let (ink, tint) = match status {
        Status::Proposed => (proposed(palette), proposed(palette).opacity(0.10)),
        Status::Asked => (asked(palette), asked(palette).opacity(0.10)),
        _ => (palette.annotation, palette.annotation_highlight),
    };
    MarkColors {
        tint,
        rule: ink.opacity(0.70),
    }
}

/// `--annotation-highlight-edge`: the amber at 70%.
pub fn highlight_edge(palette: &Palette) -> Hsla {
    palette.annotation.opacity(0.70)
}

#[cfg(test)]
mod tests {
    use lattice_ui::palette::Tint;

    use super::*;

    /// A note at rest draws the highlighter's wash before the pointer
    /// arrives: `--annotation-highlight` at 22%, read over the page's own
    /// paper. The old 14% was too little to pick a passage out at rest on a
    /// 250-white editor, where it sat 13 levels below the paper.
    #[test]
    fn a_note_rests_at_the_highlighters_wash() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let palette = Palette::new(appearance, Tint::Graphite, Default::default());
            for status in [Status::Open, Status::Rejected, Status::Failed] {
                assert!(
                    (mark(status, &palette).tint.a - 0.22).abs() < 1e-3,
                    "{appearance:?} {status:?}: {}",
                    mark(status, &palette).tint.a
                );
            }
            for status in [Status::Proposed, Status::Asked] {
                assert!(
                    (mark(status, &palette).tint.a - 0.10).abs() < 1e-3,
                    "{status:?}"
                );
            }
        }
    }

    /// A dark page draws its own inks, whatever the chrome's theme is: the
    /// light theme's amber sinks into `#242424`.
    #[test]
    fn a_dark_page_draws_its_own_inks() {
        let palette = Palette::new(Appearance::Light, Tint::Graphite, Default::default());
        let wash = palette.annotation_highlight.a;
        let hex = |colour: Hsla| {
            let gpui::Rgba { r, g, b, .. } = gpui::Rgba::from(colour);
            [
                (r * 255.).round() as u8,
                (g * 255.).round() as u8,
                (b * 255.).round() as u8,
            ]
        };
        for (status, ink) in [
            (Status::Open, crate::pdf::DARK_PAGE_ANNOTATION),
            (Status::Proposed, crate::pdf::DARK_PAGE_PROPOSED),
            (Status::Asked, crate::pdf::DARK_PAGE_ASKED),
            (Status::Accepted, crate::pdf::DARK_PAGE_ACCEPTED),
        ] {
            let mark = dark_page(status, &palette);
            let [r, g, b] = hex(dark_page_ink(status));
            assert_eq!(
                ((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)),
                ink,
                "{status:?}"
            );
            let expected = if matches!(status, Status::Proposed | Status::Asked) {
                0.10
            } else {
                wash
            };
            assert!((mark.tint.a - expected).abs() < 1e-3, "{status:?}");
            assert!((mark.rule.a - 0.70).abs() < 1e-3, "{status:?}");
        }
    }

    /// A lit mark deepens its wash, as the Tauri app's `comment-marks.css`
    /// mixes the rule into it, and never fades it: a wash that lightened on
    /// hover left the page's words showing through the mark.
    #[test]
    fn a_lit_mark_deepens_its_wash() {
        let palette = Palette::new(Appearance::Light, Tint::Graphite, Default::default());
        for status in [
            Status::Open,
            Status::Proposed,
            Status::Asked,
            Status::Accepted,
            Status::Rejected,
            Status::Failed,
        ] {
            let rest = mark(status, &palette);
            let lit = rest.lit();
            // The Tauri app's `color-mix(rule 35.8%, tint)`: rule 70% of the
            // ink, the tint 22% amber or 10% blue and violet.
            let css = match status {
                Status::Proposed | Status::Asked => 0.315,
                _ => 0.392,
            };
            assert!(
                (lit.tint.a - css).abs() < 1e-3,
                "{status:?}: {}",
                lit.tint.a
            );
            assert!(lit.tint.a > rest.tint.a, "{status:?}: hover never fades");
            assert_eq!((lit.tint.h, lit.tint.s), (rest.tint.h, rest.tint.s));
            assert_eq!(lit.rule.a, 1., "{status:?}: the rule at full strength");
        }
    }
}
