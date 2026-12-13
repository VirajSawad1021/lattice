//! A saved paper's reading text as its visual editor is told it
//! (`md:paper`, and `doc:open`'s `paper`).

use serde_json::{Value, json};

use crate::papers::reader::quote_page::QuotePdf;

/// A saved paper's reading text, as the canvas reads one (`activePaper` in
/// `document-canvas.tsx`): the visual editor in its reading form, and over
/// the full text its masthead, the title and the whole author list.
#[derive(Clone, Debug, PartialEq)]
pub struct PaperReading {
    pub title: String,
    pub authors: Option<String>,
    /// The full text (`paper.md`), not the overview: it has the masthead.
    pub full_text: bool,
    /// The paper's identity, when its reader can show its original PDF, so
    /// a source link into that PDF opens it there.
    pub pdf: Option<PaperPdfIdentity>,
    /// What names the paper's note (`paperNotePath`) and links it back to
    /// the paper: Add to note on a passage of the full text writes there.
    pub note: PaperNoteIdentity,
    /// The PDF a passage of the full text is looked up in, for its page
    /// (`locateQuote`): the one the reader shows.
    pub quote_pdf: Option<QuotePdf>,
}

/// What `paperSourceCitation` reads of a paper to know its own PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct PaperPdfIdentity {
    pub arxiv_id: String,
    pub url: Option<String>,
    pub has_local_pdf: bool,
}

/// What `paper-notes.ts` reads of a paper.
#[derive(Clone, Debug, PartialEq)]
pub struct PaperNoteIdentity {
    pub arxiv_id: String,
    pub citation_key: Option<String>,
    pub has_full_text: bool,
}

impl PaperReading {
    pub(super) fn to_json(&self) -> Value {
        let pdf = self.pdf.as_ref().map(|pdf| {
            json!({ "arxivId": pdf.arxiv_id, "url": pdf.url, "hasLocalPdf": pdf.has_local_pdf })
        });
        let note = json!({
            "arxivId": self.note.arxiv_id,
            "citationKey": self.note.citation_key,
            "hasFullText": self.note.has_full_text,
        });
        json!({ "title": self.title, "authors": self.authors, "fullText": self.full_text, "pdf": pdf, "note": note })
    }
}
