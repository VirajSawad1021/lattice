//! Add papers taking a PDF from this Mac, offline: its first page names a
//! GitHub repository, whose README (served by a local stand-in for GitHub's
//! hosts) gives the citation. The card says where the citation came from,
//! nothing is written before Add, and adding writes the repository's entry
//! and keeps the file as `original.pdf`, with no local path in the `.bib`.
//! The bibcite that checks the entry on its way in is a stand-in too
//! (`scenario/stand_in_bibcite.rs`).

use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use serde_json::json;

use super::super::Steps;
use crate::{
    papers::{PapersPanel, add_sheet::RowState, batch::ItemState},
    scenario::Run,
};

const TITLE: &str = "Offline Vector Report";

/// A one-page PDF: its title in large type and the repository below it.
fn pdf() -> Vec<u8> {
    let stream = format!(
        "BT /F1 22 Tf 50 750 Td ({TITLE}) Tj /F1 12 Tf 0 -18 Td (Code: https://github.com/e2e-lab/offline-vector) Tj 0 -18 Td (We describe a small vector report used to exercise the offline lookup of a paper from its first page.) Tj 0 -18 Td (The paragraph exists so the text layer is long enough to count as text and not as a scan.) Tj ET"
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
    ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ));
    pdf.into_bytes()
}

/// A stand-in for GitHub's hosts, answering the repository and README lookups.
fn github() -> Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    let readme = format!(
        "# Offline Vector\n\n```bibtex\n@misc{{OfflineVector,\n  title = {{{TITLE}}},\n  author = {{Hart, Nell and Okoye, Ada}},\n  year = {{2026}}\n}}\n```\n"
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buffer = [0u8; 4096];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let path = request.split_whitespace().nth(1).unwrap_or("");
            let (status, body) = match path.split('?').next().unwrap_or("") {
                "/repos/e2e-lab/offline-vector" => {
                    ("200 OK", r#"{"default_branch":"main"}"#.to_string())
                }
                "/repos/e2e-lab/offline-vector/readme" => ("200 OK", readme.clone()),
                _ => ("404 Not Found", String::new()),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Ok(base)
}

impl Run {
    pub(super) async fn papers_local_pdf(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        papers: &Entity<PapersPanel>,
    ) -> Result<()> {
        let root = cx
            .update(|cx| self.shell.read(cx).root(cx))
            .ok_or_else(|| anyhow::anyhow!("the Papers e2e needs a project"))?;
        let manifest =
            lattice_core::project::read_manifest(&root).map_err(|error| anyhow::anyhow!(error))?;
        let bibliography = root.join(manifest.primary_bibliography);
        let original = std::fs::read_to_string(&bibliography)?;
        let file = root.join("offline-vector-report.pdf");
        std::fs::write(&file, pdf())?;
        let before = std::fs::read_dir(root.join(".research/papers"))
            .map(|dir| dir.count())
            .unwrap_or(0);
        // SAFETY: the scenario's own process, set before the lookup reads it.
        unsafe { std::env::set_var("LATTICE_GITHUB_TEST_BASE", github()?) };

        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.close_document_overlays(window, cx));
            window.dispatch_action(Box::new(crate::shell::research_flow::AddPapers), cx)
        })?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).add_papers().is_some()
        })
        .await;
        let sheet = cx
            .update(|cx| self.shell.read(cx).add_papers().cloned())
            .ok_or_else(|| anyhow::anyhow!("Add papers did not open"))?;
        // As a writer pastes it: the plain path a file manager copies, never
        // the `\\?\` form the canonical project root carries on Windows.
        let line = dunce::simplified(&file).display().to_string();
        let pasted = sheet.clone();
        self.with_window(cx, move |_, window, cx| {
            pasted.update(cx, |sheet, cx| sheet.paste(&line, window, cx))
        })?;
        let found = self
            .wait_for(cx, Duration::from_secs(15), |_, cx| {
                sheet
                    .read(cx)
                    .row_states(cx)
                    .first()
                    .is_some_and(|(title, state)| title == TITLE && matches!(state, RowState::New))
            })
            .await;
        let unwritten = std::fs::read_to_string(&bibliography)? == original
            && std::fs::read_dir(root.join(".research/papers"))
                .map(|dir| dir.count())
                .unwrap_or(0)
                == before;
        steps.check(
            "a pasted PDF path becomes a card titled by the repository's citation, and nothing is written before Add",
            found && unwritten,
            json!({
                "found": found,
                "nothing_written": unwritten,
                "cards": cx.update(|cx| sheet.read(cx).row_states(cx))
                    .iter()
                    .map(|(title, state)| format!("{title}: {state:?}"))
                    .collect::<Vec<_>>(),
                "direct": format!(
                    "{:?}",
                    lattice_core::papers::inspect_local_pdf(
                        &root,
                        &file,
                        &std::sync::atomic::AtomicBool::new(false)
                    )
                    .map(|probe| (probe.title, probe.found, probe.lookup_error, probe.scanned))
                ),
            }),
        );

        let bibcite = crate::scenario::stand_in_bibcite::serve()?;
        let adder = sheet.clone();
        cx.update(|cx| adder.update(cx, |sheet, cx| sheet.add(cx)));
        let landed = self
            .wait_for(cx, Duration::from_secs(30), |_, cx| {
                let batch = &papers.read(cx).batch;
                !batch.running
                    && batch
                        .items
                        .iter()
                        .any(|item| item.state == ItemState::Added)
            })
            .await;
        let written = std::fs::read_to_string(&bibliography).unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        // The plain root is inside the `\\?\` form too, so this catches either.
        let clean = !written.contains(&dunce::simplified(&root).display().to_string())
            && !written.contains("file:")
            && (home.is_empty() || !written.contains(&home));
        let kept = std::fs::read_dir(root.join(".research/papers"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|dir| {
                std::fs::read(dir.path().join("original.pdf"))
                    .ok()
                    .as_deref()
                    == Some(&pdf()[..])
            });
        steps.check(
            "adding a PDF names the repository's entry in the bibliography, keeps the file as original.pdf, and writes no local path",
            landed && written.contains(TITLE) && kept && clean,
            json!({
                "landed": landed,
                "entry_written": written.contains(TITLE),
                "pdf_kept": kept,
                "no_local_path": clean,
                "batch": cx.update(|cx| papers.read(cx).batch.items.iter()
                    .map(|item| format!("{}: {:?} {}", item.label, item.state, item.note.as_deref().unwrap_or("")))
                    .collect::<Vec<_>>()),
            }),
        );

        drop(bibcite);

        // The steps after this find the project as it was.
        // SAFETY: as above.
        unsafe { std::env::remove_var("LATTICE_GITHUB_TEST_BASE") };
        std::fs::write(&bibliography, original)?;
        let _ = std::fs::remove_file(&file);
        if let Ok(dirs) = std::fs::read_dir(root.join(".research/papers")) {
            for dir in dirs.flatten() {
                let kept = dir.path().join("original.pdf");
                if std::fs::read(&kept).ok().as_deref() == Some(&pdf()[..]) {
                    let _ = std::fs::remove_dir_all(dir.path());
                }
            }
        }
        cx.update(|cx| papers.update(cx, |panel, cx| panel.reload(cx)));
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.close_document_overlays(window, cx))
        })?;
        self.pause(cx, Duration::from_millis(500)).await;
        Ok(())
    }
}
