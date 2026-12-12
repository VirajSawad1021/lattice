//! The PDF's outline panel checks.

use super::*;

impl Run {
    /// The live document's outline, and an Outline row that opens its line
    /// and marks its place in the PDF.
    pub(super) async fn outline(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let read = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                let shell = shell.read(cx);
                shell.outline().len() == 12
                    && shell
                        .outline()
                        .iter()
                        .any(|heading| heading.title == "Target")
                    && shell.pdf().read(cx).live_view().read(cx).has_outline()
            })
            .await;
        let target = cx.update(|cx| {
            self.shell
                .read(cx)
                .outline()
                .iter()
                .find(|heading| heading.title == "Target")
                .cloned()
        });
        let mut marked = false;
        if let Some(target) = &target {
            let (path, line) = (target.path.clone(), target.line);
            self.with_view(cx, move |_, _, cx| {
                cx.emit(crate::pdf::PdfViewEvent::Outline { path, line })
            })?;
            marked = self
                .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                    let shell = shell.read(cx);
                    shell.active_editor_path(cx).as_deref() == Some("supplement.tex")
                        && shell
                            .pdf()
                            .read(cx)
                            .sync_mark(cx)
                            .is_some_and(|(page, scroll)| page == 8 && !scroll)
                })
                .await;
        }
        steps.check(
            "PDF: the Outline lists the headings, and a row opens its line and marks it in the PDF",
            read && marked,
            json!({ "target": target.map(|heading| heading.line), "marked": marked }),
        );

        // Each heading's line is the line of its `\section` in the source
        // the scenario wrote; the one inside the comment block is not listed.
        let expected: Vec<(String, u32)> = SUPPLEMENT
            .lines()
            .zip(1..)
            .filter_map(|(text, line)| {
                let title = text.strip_prefix("\\section{")?.split('}').next()?;
                (title != "Hidden").then(|| (title.to_string(), line))
            })
            .collect();
        let listed: Vec<(String, u32)> = cx.update(|cx| {
            self.shell
                .read(cx)
                .outline()
                .iter()
                .filter(|heading| heading.path == "supplement.tex")
                .map(|heading| (heading.title.clone(), heading.line))
                .collect()
        });
        steps.check(
            "PDF: a comment block of wide characters before the headings hides its own heading and keeps every heading's line",
            expected.len() == 12 && listed == expected,
            json!({ "expected": expected, "listed": listed }),
        );
        Ok(())
    }
}
