//! The PDF's SyncTeX and file details, as the Tauri app has them: a
//! double-click lands the caret on the clicked word of its paragraph,
//! not at its line's start; and a PDF of the project open in a tab says when it
//! was removed, and takes the file back once it returns.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use gpui::AsyncApp;
use serde_json::json;

use super::super::Steps;

use crate::{
    pdf::{PdfEngine, PdfViewEvent, clicked_word_at},
    scenario::Run,
};

impl Run {
    pub(super) async fn pdf_sync_polish(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // A word on each of the chapter's three source lines, which TeX sets
        // as one PDF line: each found in the PDF's own text as PDFium reads
        // it, with the word a double-click on it reads there. SyncTeX names
        // a line of the paragraph near the point, and the caret lands on the
        // word in whichever of the paragraph's lines holds it, 1-based.
        let chapter = root.join("chapters/intro.tex");
        let mut detail = Vec::new();
        let mut landed = true;
        for wanted in ["introduces", "second", "last"] {
            let editor = self.open(cx, &chapter, Some(1))?;
            let found = self.find_in_pdf_text(cx, root, wanted).await?;
            let Some(found) = found else {
                landed = false;
                detail.push(json!({ "word": wanted, "found": false }));
                continue;
            };
            let expected = Self::landing(&chapter, wanted)?;
            let (page, point, clicked) = found;
            let word = clicked.as_ref().map(|clicked| clicked.word.clone());
            let building = self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.double_click_pdf(page, point, clicked, window, cx);
                    shell.building()
                })
            })?;
            // The lookup runs `synctex` in the background, and after a build
            // the click was made during; a hosted runner takes seconds.
            self.wait_for(cx, Duration::from_secs(30), |_, cx| {
                expected == Some(editor.read(cx).cursor())
            })
            .await;
            let caret = cx.update(|cx| editor.read(cx).cursor());
            landed &= word.as_deref() == Some(wanted) && expected == Some(caret);
            detail.push(json!({
                "expected": expected,
                "word": word,
                "caret": [caret.0, caret.1],
                "building": building,
            }));
        }
        steps.check(
            "SyncTeX: a double-click in the PDF lands the caret on the clicked word of its paragraph",
            landed,
            json!(detail),
        );

        self.sync_after_failed_build(cx, steps, root).await?;
        self.figure_and_newest_jump(cx, steps, root).await?;

        // A PDF of the project in a tab of its own, removed and put back.
        let copy = root.join("figures-copy.pdf");
        std::fs::copy(root.join("main.pdf"), &copy)?;
        self.open(cx, &copy, None).ok();
        let tab = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                !shell.read(cx).file_pdf_tabs().is_empty()
            })
            .await;
        let notice = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                self.shell
                    .read(cx)
                    .file_pdf_tabs()
                    .first()
                    .and_then(|tab| tab.read(cx).notice(cx))
                    .map(|notice| notice.to_string())
            })
        };
        let bytes = std::fs::read(&copy)?;
        std::fs::remove_file(&copy)?;
        let removed = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                shell
                    .read(cx)
                    .file_pdf_tabs()
                    .first()
                    .is_some_and(|tab| tab.read(cx).notice(cx).is_some())
            })
            .await;
        let said = notice(cx);
        std::fs::write(&copy, bytes)?;
        let back = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                shell
                    .read(cx)
                    .file_pdf_tabs()
                    .first()
                    .is_some_and(|tab| tab.read(cx).notice(cx).is_none())
            })
            .await;
        steps.check(
            "a project PDF open in a tab says when it was removed, and takes the file back when it returns",
            tab && removed && back && said.as_deref() == Some("This PDF was removed from the project."),
            json!({ "tab": tab, "removed": removed, "said": said, "back": back }),
        );
        std::fs::remove_file(&copy).ok();
        self.pdf_states(cx, steps, root).await
    }
}

pub(super) type Found = (
    u32,
    (f64, f64),
    Option<lattice_editor::latex::synctex_word::SyncTexWord>,
);

impl Run {
    /// Where `word` is in the PDF's own text as PDFium reads it: its page
    /// (1-based), the point on its second letter, and the word a click
    /// there reads.
    async fn find_in_pdf_text(
        &self,
        cx: &mut AsyncApp,
        root: &Path,
        word: &str,
    ) -> Result<Option<Found>> {
        self.find_word_in(cx, &root.join("main.pdf"), word).await
    }

    /// [`Self::find_in_pdf_text`] in the PDF at `pdf`.
    pub(in crate::scenario) async fn find_word_in(
        &self,
        cx: &mut AsyncApp,
        pdf: &Path,
        word: &str,
    ) -> Result<Option<Found>> {
        let engine = cx
            .update(PdfEngine::global)
            .map_err(|error| anyhow!("{error}"))?;
        let doc = engine.new_document();
        // latexmk writes the PDF in place, so a build that starts as a step
        // reads it (an automatic one after an edit, or one an earlier step
        // set off) leaves it missing or half written, and PDFium refuses it
        // with FormatError: read it again until PDFium opens it, as the
        // build that is writing it finishes.
        let deadline = Instant::now() + Duration::from_secs(30);
        let info = loop {
            let opened = match std::fs::read(pdf) {
                Ok(bytes) => engine.open(doc, bytes).await?,
                Err(error) => Err(anyhow!(error)),
            };
            match opened {
                Ok(info) => break info,
                Err(_) if Instant::now() < deadline => {
                    self.real_time(cx, Duration::from_millis(250), "engine open retry delay")
                        .await
                }
                Err(error) => {
                    engine.close(doc);
                    return Err(error.context(format!("{} did not open", pdf.display())));
                }
            }
        };
        let wanted: Vec<char> = word.chars().collect();
        let mut found = None;
        for page in 0..info.page_sizes.len() {
            let text = engine.text(doc, info.generation, page).await??;
            let at = text
                .chars
                .windows(wanted.len())
                .position(|run| run.iter().map(|ch| ch.ch).eq(wanted.iter().copied()));
            if let Some(at) = at {
                let ch = text.chars[at + 1];
                let (x, y) = ((ch.x0 + ch.x1) / 2., (ch.y0 + ch.y1) / 2.);
                found = Some((
                    page as u32 + 1,
                    (f64::from(x), f64::from(y)),
                    clicked_word_at(&text, x, y),
                ));
                break;
            }
        }
        engine.close(doc);
        Ok(found)
    }

    /// A build that stops on a fatal error before TeX ships out a page leaves
    /// the PDF on screen in place and deletes its SyncTeX map; the map kept
    /// with that PDF comes back (`shown_pdf::settle`), so a double-click on
    /// it still lands while the error is being fixed.
    async fn sync_after_failed_build(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let chapter = root.join("chapters/intro.tex");
        let source = std::fs::read_to_string(&chapter)?;
        // Before each module the harness writes the stage's files back, PDF
        // and map included, but not the record of builds in `.research/`
        // (`reset`), so the PDF on screen is no longer the one this copy last
        // built and `shown_pdf` rightly leaves its map alone. A build first
        // makes it this copy's own, as a writer's is once they have built.
        let (rebuilt, _) = self.build(cx).await?;
        // A missing input in nonstop mode ends the run before its first page.
        std::fs::write(
            &chapter,
            format!("{source}\\input{{lattice-e2e-missing}}\n"),
        )?;
        self.real_time(
            cx,
            Duration::from_millis(500),
            "file watcher reload debounce",
        )
        .await;
        let (built, _) = self.build(cx).await?;
        let mapped = ["main.synctex.gz", ".research/build/main.synctex.gz"]
            .iter()
            .any(|map| root.join(map).is_file());
        let editor = self.open(cx, &chapter, Some(1))?;
        let expected = Self::landing(&chapter, "introduces")?;
        let found = self.find_in_pdf_text(cx, root, "introduces").await?;
        let mut caret = None;
        if let Some((page, point, clicked)) = found {
            self.with_window(cx, |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.double_click_pdf(page, point, clicked, window, cx)
                })
            })?;
            self.wait_for(cx, Duration::from_secs(30), |_, cx| {
                expected == Some(editor.read(cx).cursor())
            })
            .await;
            caret = Some(cx.update(|cx| editor.read(cx).cursor()));
        }
        steps.check(
            "SyncTeX: after a build that stops on an error before its first page, a double-click on the PDF still on screen lands on the clicked word",
            rebuilt && !built && expected.is_some() && caret == expected,
            json!({ "rebuilt": rebuilt, "built": built, "map": mapped, "expected": expected, "caret": caret }),
        );
        std::fs::write(&chapter, source)?;
        self.real_time(
            cx,
            Duration::from_millis(500),
            "file watcher reload debounce",
        )
        .await;
        self.build(cx).await?;
        Ok(())
    }

    /// The caret `word`'s click should land on: the 1-based line of
    /// `chapter` that holds it, and its 1-based column there.
    fn landing(chapter: &Path, word: &str) -> Result<Option<(u32, u32)>> {
        let text = std::fs::read_to_string(chapter)?;
        Ok(text.lines().enumerate().find_map(|(row, source)| {
            source
                .find(word)
                .map(|column| (row as u32 + 1, column as u32 + 1))
        }))
    }

    /// A ⌘-double-click off a figure is the ordinary jump, through the PDF
    /// view's own event; and a plain double-click made while that ⌘ lookup
    /// still runs is the one that lands (`pdf-figure-source-open.tsx`).
    async fn figure_and_newest_jump(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let chapter = root.join("chapters/intro.tex");
        let a = self.find_in_pdf_text(cx, root, "second").await?;
        let b = self.find_in_pdf_text(cx, root, "introduces").await?;
        let (Some(a), Some(b)) = (a, b) else {
            steps.check(
                "PDF: a ⌘-double-click off a figure is the ordinary jump",
                false,
                json!({ "found": false }),
            );
            return Ok(());
        };
        let (Some(at_a), Some(at_b)) = (
            Self::landing(&chapter, "second")?,
            Self::landing(&chapter, "introduces")?,
        ) else {
            steps.check(
                "PDF: a ⌘-double-click off a figure is the ordinary jump",
                false,
                json!({ "landing": false }),
            );
            return Ok(());
        };
        let editor = self.open(cx, &chapter, Some(1))?;
        let emit_as = |found: &Found, figure: bool| {
            let event = PdfViewEvent::SourceAt {
                page: found.0,
                x: found.1.0,
                y: found.1.1,
                word: found.2.clone(),
                figure,
            };
            move |shell: &gpui::Entity<crate::shell::Shell>,
                  _: &mut gpui::Window,
                  cx: &mut gpui::App| {
                let view = shell.read(cx).pdf().read(cx).live_view().clone();
                view.update(cx, |_, cx| cx.emit(event));
            }
        };
        let emit = |found: &Found| emit_as(found, true);
        // The same event without ⌘, through the same path, for comparison.
        self.with_window(cx, emit_as(&a, false))?;
        self.real_time(cx, Duration::from_millis(800), "plain event must not jump")
            .await;
        let plain = cx.update(|cx| editor.read(cx).cursor());
        let editor = self.open(cx, &chapter, Some(1))?;
        self.with_window(cx, emit(&a))?;
        let mut caret = (0, 0);
        for _ in 0..25 {
            self.real_time(cx, Duration::from_millis(200), "caret poll interval")
                .await;
            caret = cx.update(|cx| editor.read(cx).cursor());
            if caret == at_a {
                break;
            }
        }
        steps.check(
            "PDF: a ⌘-double-click off a figure is the ordinary jump, landing on the clicked word",
            caret == at_a,
            json!({ "expected": [at_a.0, at_a.1], "caret": [caret.0, caret.1], "plain_same_path": [plain.0, plain.1] }),
        );

        let editor = self.open(cx, &chapter, Some(1))?;
        self.with_window(cx, emit(&a))?;
        let (page, point, word) = b.clone();
        self.with_window(cx, move |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.double_click_pdf(page, point, word, window, cx)
            })
        })?;
        self.real_time(cx, Duration::from_millis(1200), "older jump must not land")
            .await;
        let caret = cx.update(|cx| editor.read(cx).cursor());
        steps.check(
            "PDF: of a ⌘-double-click and a newer plain double-click, only the newer jump lands",
            caret == at_b && at_a != at_b,
            json!({ "older": [at_a.0, at_a.1], "newer": [at_b.0, at_b.1], "caret": [caret.0, caret.1] }),
        );
        Ok(())
    }
}
