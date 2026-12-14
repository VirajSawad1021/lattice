//! A `.tex` file's Visual view (`editor_panel/latex_view.rs`,
//! `structured/latex_visual.rs`, the `latex` island), on a document written
//! into the scratch project with a preamble, a section, bold text, inline
//! and display maths, a list and a citation:
//!
//! - choosing Visual in the strip's switch shows the island in place of the
//!   source, and the page draws the document as the Tauri app's Visual mode
//!   does: the preamble folded, the section as a heading, the bold run, the
//!   maths through KaTeX, the list's bullets and the citation as a chip;
//! - opening it writes nothing: the file on disk is the same bytes, and the
//!   buffer is clean;
//! - a jump to a line lands in the page, its caret there; a word typed
//!   there with native keys lands in the file as exactly that word; ⌘Z
//!   typed there undoes it through the buffer one of the page's own undo
//!   groups at a time, as the Tauri app's editor groups it (the word typed in
//!   one go is one), and the file and the page are back to their first text;
//! - text put into the buffer (as the source, or an outside edit, would)
//!   reaches the page;
//! - the outline rail stands over the page, and a local annotation is
//!   marked and pinned there until it is resolved
//!   (`latex_visual_companions.rs`);
//! - the strip's Find there opens the page's own search panel, its query
//!   focused, and leaves the source's find bar (which Visual does not draw)
//!   closed;
//! - a citation chip's card shows the library's facts, and Why cited and
//!   Open paper work from the page (`latex_visual_citations.rs`);
//! - choosing Source again shows the source editor and hides the page.
//!
//! With `LATTICE_E2E_SHOTS=DIR` it saves the window as the screen composes
//! it, page included, in light and dark (`latex-visual-light.png`,
//! `latex-visual-dark.png`).

#![cfg(target_os = "macos")]

mod line_width;

use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_settings::LatexView;
use lattice_webview::{Island, IslandState};
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::{
    editor_panel::{EditorPanel, choose_latex_view},
    native,
    structured::{MarkdownEvent, StructuredEvent},
};

pub(super) const PAPER: &str = "\\documentclass{article}
\\usepackage{amsmath}
\\begin{document}

\\section{Visual notes}

Some prose with \\textbf{bold words} and $x^2 + y^2$ in it.

\\begin{equation}
  e^{i\\pi} + 1 = 0
\\end{equation}

\\begin{itemize}
  \\item frist point
  \\item second point
\\end{itemize}

\\section{Closing notes}

As argued before~\\cite{e2e-key}.

Visual citations~\\cite{e2evisual2024}, and its fifth page~\\cite[p.~5]{e2evisual2024}.

A box set as TeX sets it, after enough prose to reach the end of a line, \\colorbox[HTML]{FFF1A6}{a highlighted passage kept on one line}, and soul's \\hl{highlighter}. Named boxes \\colorbox{yellow}{in yellow} and \\colorbox{blue}{in blue}.

Revisions in {\\color{blue} blue for the \\emph{editor}} and \\textcolor{red}{red for the reviewer}, unknown \\textcolor{myaccent}{left alone}.

\\end{document}
";

/// What the page draws, as one JSON object.
const DRAWN: &str = "JSON.stringify({ \
    visual: !!document.querySelector('.source-editor .cm-editor.cm-latex-visual'), \
    preamble: !!document.querySelector('.cm-latex-visual .lx-tex-preamble'), \
    heading: [...document.querySelectorAll('.cm-latex-visual [class*=\"lx-tex-heading\"]')].map((node) => node.textContent).join('|'), \
    bold: document.querySelector('.cm-latex-visual .lx-tex-bold')?.textContent ?? null, \
    katex: document.querySelectorAll('.cm-latex-visual .katex').length, \
    markers: document.querySelectorAll('.cm-latex-visual .lx-tex-marker').length, \
    cite: !!document.querySelector('.cm-latex-visual .lx-tex-cite'), \
    text: document.querySelector('.cm-content')?.textContent ?? '', \
    theme: document.documentElement.dataset.theme || null })";

/// Whether the page's document holds the text `latex_visual_follows` put
/// into the buffer, whether that text lies in the range CodeMirror draws, and
/// whether the drawn lines hold it. The page exposes no `EditorView`, so the
/// view is found the way `EditorView.findFromDOM` finds it (`cmTile` now,
/// `cmView` in older releases).
const FOLLOWED: &str = "JSON.stringify((() => { \
    const content = document.querySelector('.cm-latex-visual .cm-content'); \
    const view = (content?.cmTile?.root ?? content?.cmView?.rootView)?.view; \
    const at = view ? view.state.doc.toString().indexOf('Written in the source.') : null; \
    return { \
      doc: at === null ? null : at >= 0, \
      viewport: at === null || at < 0 ? null : at >= view.viewport.from && at <= view.viewport.to, \
      drawn: (content?.textContent ?? '').includes('Written in the source.') }; })())";

/// The page's `\\colorbox`es (lattice#1327): each one element over its whole
/// command, laid out on one line and filled in its colour, and none for
/// soul's `\\hl`.
const BOXES: &str = "JSON.stringify((() => { \
    const boxes = [...document.querySelectorAll('.cm-latex-visual .cm-hl-box')]; \
    const fill = (box) => box.querySelector('.cm-hl-box-fill'); \
    return { \
      boxes: boxes.map((box) => box.textContent), \
      lines: boxes[0] ? boxes[0].getClientRects().length : 0, \
      white_space: boxes[0] ? getComputedStyle(boxes[0]).whiteSpace : null, \
      dark: document.documentElement.dataset.codeThemeKind === 'dark', \
      fills: boxes.map((box) => fill(box) ? getComputedStyle(fill(box)).backgroundColor : null), \
      inks: boxes.map((box) => fill(box) ? getComputedStyle(fill(box)).color : null) }; })())";

/// The page's inline colours (lattice#1328): each `\\color` and
/// `\\textcolor` passage, drawn in the colour the theme's ground takes
/// (`--tc-light` or `--tc-dark`), its inner spans in it too.
const COLORS: &str = "JSON.stringify((() => { \
    const dark = document.documentElement.dataset.codeThemeKind === 'dark'; \
    const rgb = (hex) => `rgb(${parseInt(hex.slice(1, 3), 16)}, ${parseInt(hex.slice(3, 5), 16)}, ${parseInt(hex.slice(5, 7), 16)})`; \
    return [...document.querySelectorAll('.cm-latex-visual .cm-tc')].map((mark) => { \
      const want = rgb(mark.style.getPropertyValue(dark ? '--tc-dark' : '--tc-light').trim()); \
      const drawn = [mark, ...mark.querySelectorAll('*')].map((node) => getComputedStyle(node).color); \
      return { text: mark.textContent, want, drawn: drawn.every((color) => color === want) }; }); })())";

impl Run {
    pub(super) async fn latex_visual(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // A save here would build e2e-visual.tex, a root document of its own,
        // and make it the project's live PDF in every window after, which the
        // smoke flow's later steps read as main.tex's. Builds wait for the
        // Build button while the module edits; the file is saved as ever.
        let builds = cx.update(|cx| crate::settings::get(cx).auto_build_mode);
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.auto_build_mode = lattice_settings::AutoBuildMode::Manual
            })
        });
        let path = root.join("e2e-visual.tex");
        // The library's paper the document cites (`latex_visual_citations.rs`).
        let cited = super::latex_visual_citations::CitedPaper::write(root)?;
        let papers = cx.update(|cx| self.shell.read(cx).papers().clone());
        cx.update(|cx| papers.update(cx, |papers, cx| papers.reload(cx)));
        let result = self.latex_visual_steps(cx, steps, &path).await;
        std::fs::remove_file(&path).ok();
        cited.restore(root);
        cx.update(|cx| papers.update(cx, |papers, cx| papers.reload(cx)));
        cx.update(|cx| crate::settings::update(cx, |settings| settings.auto_build_mode = builds));
        result
    }

    async fn latex_visual_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        path: &Path,
    ) -> Result<()> {
        let path = path.to_path_buf();
        std::fs::write(&path, PAPER)?;
        let panel = self.open(cx, &path, None)?;
        cx.update(|cx| choose_latex_view(LatexView::Visual, cx));
        let island = self.latex_visual_drawn(cx, steps, &panel).await;
        if let Some(island) = island {
            // The rail (`latex_visual_companions.rs`).
            self.latex_visual_companions(cx, steps, &island).await?;
            // A local annotation marked and pinned in the page, then the
            // window with both, when shots are asked for.
            self.latex_visual_annotation(cx, steps, &island, &path, "bold words")
                .await?;
            // Opening writes nothing.
            self.real_time(
                cx,
                Duration::from_millis(1500),
                "opening must write nothing",
            )
            .await;
            let unchanged = std::fs::read_to_string(&path).is_ok_and(|text| text == PAPER);
            let clean = cx.update(|cx| !panel.read(cx).is_dirty(cx));
            steps.check(
                "opening a .tex file in its Visual view leaves the file's bytes and the buffer as they were",
                unchanged && clean,
                json!({ "unchanged": unchanged, "clean": clean }),
            );
            self.latex_visual_edit(cx, steps, &path, &panel, &island)
                .await?;
            self.latex_visual_follows(cx, steps, &panel, &island)
                .await?;
            self.latex_visual_line_width(cx, steps, &island).await?;
            self.latex_visual_find(cx, steps, &panel, &island).await?;
            // ⌘⇧E and ⌘⌥R (`latex_visual_environment.rs`).
            self.latex_visual_environment(cx, steps, &panel, &island)
                .await?;
            // The citation chips' card, Why cited and Open paper, last: the
            // paper opens in front of the page.
            self.latex_visual_citations(cx, steps, &island, &path)
                .await?;
        }
        // The choice is every .tex file's: back to Source for the rest of the run.
        cx.update(|cx| choose_latex_view(LatexView::Source, cx));
        let back = self
            .wait_for(cx, Duration::from_secs(5), |_, cx| {
                let panel = panel.read(cx);
                panel.latex_view(cx) == Some(LatexView::Source)
                    && panel
                        .latex_visual_document()
                        .and_then(|document| document.read(cx).island().cloned())
                        .is_none_or(|island| !island.read(cx).native_visible(cx))
            })
            .await;
        steps.check(
            "choosing Source again shows the source editor and hides the Visual view's page",
            back,
            json!({ "back": back }),
        );
        self.close_panel(cx, &panel).await?;
        Ok(())
    }

    /// Save the window, page included, in light and dark, into
    /// `LATTICE_E2E_SHOTS` when it is set; the theme is put back after.
    pub(super) async fn latex_visual_shots(&self, cx: &mut AsyncApp) -> Result<()> {
        self.window_shots(cx, "latex-visual").await
    }

    /// The window as the screen shows it, island pages and all (an
    /// offscreen capture leaves webviews out), light and dark, as
    /// `<prefix>-light.png` and `<prefix>-dark.png`, when shots are asked for.
    pub(in crate::scenario) async fn window_shots(
        &self,
        cx: &mut AsyncApp,
        prefix: &str,
    ) -> Result<()> {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return Ok(());
        };
        let before = cx.update(|cx| crate::settings::get(cx).theme_preference);
        for (name, theme) in [
            ("light", lattice_settings::ThemePreference::Light),
            ("dark", lattice_settings::ThemePreference::Dark),
        ] {
            cx.update(|cx| {
                crate::settings::update(cx, |settings| settings.theme_preference = theme)
            });
            self.flushed(cx).await;
            let number = native::window_number(self.native(cx)?);
            native::order_front(self.native(cx)?);
            self.flushed(cx).await;
            let out = Path::new(&dir).join(format!("{prefix}-{name}.png"));
            std::process::Command::new("screencapture")
                .args(["-x", "-o", &format!("-l{number}")])
                .arg(&out)
                .status()
                .ok();
        }
        cx.update(|cx| crate::settings::update(cx, |settings| settings.theme_preference = before));
        Ok(())
    }

    /// Wait for the Visual view's page, and check what it draws.
    async fn latex_visual_drawn(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
    ) -> Option<Entity<Island>> {
        let drawn = self
            .wait_for(cx, Duration::from_secs(40), |_, cx| {
                panel
                    .read(cx)
                    .latex_visual_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
        let island = cx.update(|cx| {
            panel
                .read(cx)
                .latex_visual_document()
                .and_then(|document| document.read(cx).island().cloned())
        });
        let Some(island) = island.filter(|_| drawn) else {
            steps.check(
                "choosing Visual for a .tex file shows its Visual view drawn",
                false,
                json!({ "drawn": drawn }),
            );
            return None;
        };
        // KaTeX and the widgets draw once the editor has measured its viewport.
        let mut facts = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            facts = self.evaluate(cx, &island, DRAWN).await;
            if facts["katex"].as_u64().is_some_and(|count| count >= 2) && facts["cite"] == true {
                break;
            }
            self.real_time(cx, Duration::from_millis(200), "page draw poll tick")
                .await;
        }
        let (state, visible) = cx.update(|cx| {
            let island = island.read(cx);
            (island.state().clone(), island.native_visible(cx))
        });
        steps.check(
            "a .tex file's Visual view draws the document as the Tauri app's Visual mode does: the preamble folded, the section as a heading, the bold run, KaTeX's maths, the list's bullets and the citation as a chip",
            state == IslandState::Ready
                && visible
                && facts["visual"] == true
                && facts["preamble"] == true
                && facts["heading"]
                    .as_str()
                    .is_some_and(|heading| heading.contains("Visual notes"))
                && facts["bold"] == "bold words"
                && facts["katex"].as_u64().is_some_and(|count| count >= 2)
                && facts["markers"].as_u64().is_some_and(|count| count >= 2)
                && facts["cite"] == true
                && facts["theme"].is_string(),
            json!({ "state": format!("{state:?}"), "visible": visible, "page": facts }),
        );
        let boxes = self.evaluate(cx, &island, BOXES).await;
        steps.check(
            "a \\colorbox on the page is one box that never breaks across lines, filled in its colour (an HTML one or an xcolor name) with ink that reads on it, as TeX sets it; soul's \\hl is no box",
            boxes["boxes"]
                == json!([
                    r"\colorbox[HTML]{FFF1A6}{a highlighted passage kept on one line}",
                    r"\colorbox{yellow}{in yellow}",
                    r"\colorbox{blue}{in blue}"
                ])
                && boxes["lines"] == 1
                && boxes["white_space"] == "pre"
                && boxes["fills"].as_array().is_some_and(|fills| {
                    fills.len() == 3
                        && fills.iter().all(|fill| {
                            fill.as_str()
                                .is_some_and(|fill| fill != "rgba(0, 0, 0, 0)" && fill != "transparent")
                        })
                })
                // The inks are the paper's black, #242426, and the app's
                // white, #FAFAFA, never pure white (`PAPER_INK` and
                // `LIGHT_INK` in src/editor/latex/latex-inline-colors.ts).
                && (boxes["dark"] == true
                    || (boxes["inks"][1] == "rgb(36, 36, 38)" && boxes["inks"][2] == "rgb(250, 250, 250)")),
            json!({ "boxes": boxes }),
        );
        let colors = self.evaluate(cx, &island, COLORS).await;
        let texts: Vec<&str> = colors
            .as_array()
            .map(|marks| {
                marks
                    .iter()
                    .filter_map(|mark| mark["text"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        steps.check(
            "a \\color declaration to the end of its group and a \\textcolor's text are drawn in their colours, readable on the page's ground; an unknown colour is left alone",
            texts.len() == 2
                && texts[0].contains("blue for the")
                && texts[0].contains("editor")
                && texts[1] == "red for the reviewer"
                && colors
                    .as_array()
                    .is_some_and(|marks| marks.iter().all(|mark| mark["drawn"] == true)),
            json!({ "colors": colors }),
        );
        Some(island)
    }

    /// Jump to the prose's line, type a word there with native keys, then
    /// undo it with ⌘Z there.
    async fn latex_visual_edit(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        path: &Path,
        panel: &Entity<EditorPanel>,
        island: &Entity<Island>,
    ) -> Result<()> {
        let Some(bounds) = cx.update(|cx| island.read(cx).bounds(cx)) else {
            steps.check(
                "a word typed into the Visual view is saved",
                false,
                json!("no bounds"),
            );
            return Ok(());
        };
        let native = self.native(cx)?;
        native::send_click(native, bounds.center())?;
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            island.read(cx).page_focused()
        })
        .await;
        // The prose is line 7: the jump puts the caret at its start.
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| panel.update(cx, |panel, cx| panel.go_to_line(7, window, cx))
        })?;
        let mut placed = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            placed = self
                .evaluate(
                    cx,
                    island,
                    "JSON.stringify(document.querySelector('.cm-activeLine')?.textContent ?? null)",
                )
                .await;
            if placed
                .as_str()
                .is_some_and(|line| line.contains("Some prose"))
            {
                break;
            }
            self.real_time(cx, Duration::from_millis(100), "caret poll tick")
                .await;
        }
        let caret = cx.update(|cx| panel.read(cx).cursor());
        steps.check(
            "a jump to a line lands in the Visual view, its caret on that line and the status bar's",
            placed.as_str().is_some_and(|line| line.contains("Some prose")) && caret.0 == 7,
            json!({ "line": placed, "caret": [caret.0, caret.1] }),
        );
        // A native click at the line's first character gives the page the
        // keyboard with the caret there.
        let rect = self
            .evaluate(
                cx,
                island,
                "JSON.stringify((() => { const r = document.querySelector('.cm-activeLine')?.getBoundingClientRect(); \
                 return r ? { x: r.left + 1, y: r.top + r.height / 2 } : null; })())",
            )
            .await;
        if let (Some(x), Some(y)) = (rect["x"].as_f64(), rect["y"].as_f64()) {
            let at = bounds.origin + gpui::point(gpui::px(x as f32), gpui::px(y as f32));
            native::send_click(native, at)?;
            self.wait_for(cx, Duration::from_secs(3), |_, cx| {
                island.read(cx).page_focused()
            })
            .await;
            self.flushed(cx).await;
        }
        // What the page's own history said of each keystroke's edit, as the
        // buffer hears it: whether it joins the previous edit's undo group
        // (`md:change`'s `join`, `latex_visual_events.rs`).
        let joins: Rc<RefCell<Vec<Option<bool>>>> = Rc::default();
        let _heard = cx.update(|cx| {
            let document = panel.read(cx).latex_visual_document().cloned()?;
            let joins = joins.clone();
            Some(cx.subscribe(&document, move |_, event, _| {
                if let StructuredEvent::Markdown(MarkdownEvent::Edit { join, .. }) = event {
                    joins.borrow_mut().push(*join);
                }
            }))
        });
        // The space comes a beat after the word: past the buffer's own
        // grouping interval (300 ms), inside the page's history's (500 ms),
        // so one ⌘Z undoing both shows the page's grouping is the one kept.
        // The beat is timed from the word's last key with a plain sleep:
        // `pause` draws a frame every 50 ms, and with the page on screen a
        // frame can take longer than that, so its 40 ms and 400 ms overran
        // to more than the page's 500 ms between the two keys.
        for (index, character) in "quokka".chars().enumerate() {
            if index > 0 {
                self.real_time(cx, Duration::from_millis(40), "key typing gap")
                    .await;
            }
            native::send_key(native, character, false)?;
        }
        self.real_time(
            cx,
            Duration::from_millis(400),
            "gap between page undo groups",
        )
        .await;
        native::send_key(native, ' ', false)?;
        let expected = PAPER.replacen("Some prose", "quokka Some prose", 1);
        let saved = self
            .wait_for(cx, Duration::from_secs(10), |_, _| {
                std::fs::read_to_string(path).is_ok_and(|text| text == expected)
            })
            .await;
        let text = std::fs::read_to_string(path).unwrap_or_default();
        steps.check(
            "a word typed into the Visual view with native keys is saved as exactly that word, every other byte of the file as it was",
            saved && text == expected,
            json!({ "placed": placed, "saved": saved, "text": if text == expected { Value::Null } else { json!(text) } }),
        );

        // Each keystroke reaches the buffer as its own md:change, and the
        // buffer groups them as the page's history did, so a ⌘Z takes back
        // one of the page's groups. Typed as above that is one group, the
        // whole word: a keystroke more than the page's 500 ms after the last
        // starts a group of its own, as it does in the Tauri app's editor,
        // so a run whose space arrived that late (a slow frame on a busy
        // machine) needs a press for it too. The check is that the buffer
        // kept the page's groups, however many: one press per group, and
        // the file back as it was only after the last.
        let joins = joins.borrow().clone();
        let groups = joins.iter().filter(|join| **join != Some(true)).count();
        let mut presses = Vec::new();
        for _ in 0..groups.max(1) {
            let before = std::fs::read_to_string(path).unwrap_or_default();
            native::send_key(native, 'z', true)?;
            self.wait_for(cx, Duration::from_secs(10), |_, _| {
                std::fs::read_to_string(path).is_ok_and(|text| text != before)
            })
            .await;
            presses.push(std::fs::read_to_string(path).unwrap_or_default() == PAPER);
        }
        // Back as it was on the last press, and not before.
        let undone =
            presses.last() == Some(&true) && presses.iter().filter(|back| **back).count() == 1;
        // The page takes the buffer's text once the typing pause has passed.
        let mut page = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            page = self.evaluate(cx, island, DRAWN).await;
            if page["text"]
                .as_str()
                .is_some_and(|text| !text.contains("quokka"))
            {
                break;
            }
            self.real_time(cx, Duration::from_millis(150), "page undo poll tick")
                .await;
        }
        steps.check(
            "⌘Z typed in the Visual view undoes the typed word through the buffer one page undo group at a time, as the Tauri app's editor groups it (one ⌘Z for the word typed in one go): the file and the page are back as they were",
            undone && page["text"].as_str().is_some_and(|text| !text.contains("quokka")),
            json!({
                "undone": undone,
                "joins": joins,
                "presses": presses.len(),
                "text": if undone { Value::Null } else { json!(std::fs::read_to_string(path).unwrap_or_default()) },
            }),
        );
        Ok(())
    }

    /// Text put into the buffer reaches the page.
    async fn latex_visual_follows(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
        island: &Entity<Island>,
    ) -> Result<()> {
        self.with_window(cx, {
            let panel = panel.clone();
            move |_, window, cx| {
                // Before `\end{document}`: Visual mode draws nothing after it.
                let editor = panel.read(cx).editor().clone();
                editor.update(cx, |editor, cx| {
                    let text = editor.buffer().read(cx).snapshot(cx).text();
                    let at = text.find("\\end{document}").unwrap_or(text.len());
                    let at = editor::MultiBufferOffset(at);
                    editor.transact(window, cx, |editor, _, cx| {
                        editor.edit([(at..at, "Written in the source.\n\n")], cx)
                    });
                });
            }
        })?;
        // CodeMirror draws only the lines near its viewport, so the drawn
        // lines are asked for the edit only when it lies in that range; past
        // it the page's document has to hold it. On GitHub's macOS runner,
        // whose window is smaller than the Mac mini's, `.cm-content` never
        // held the edit before `\end{document}` (the v0.20.1 tag run, and
        // main at 0fef86e94), likely because it lay past that range;
        // `viewport` and `drawn` record which it was, and `ms` how long.
        let followed = |page: &Value| {
            page["doc"] == true && (page["drawn"] == true || page["viewport"] == false)
        };
        let mut page = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            page = self.evaluate(cx, island, FOLLOWED).await;
            if followed(&page) {
                break;
            }
            self.real_time(cx, Duration::from_millis(150), "page follow poll tick")
                .await;
        }
        steps.check(
            "text put into the buffer reaches the Visual view",
            followed(&page),
            json!({ "page": page, "ms": started.elapsed().as_millis() }),
        );
        Ok(())
    }
}

impl Run {
    /// The strip's Find in the Visual view opens the page's own search
    /// panel, never the source's find bar, which Visual does not draw.
    async fn latex_visual_find(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
        island: &Entity<Island>,
    ) -> Result<()> {
        const SEARCH: &str = "JSON.stringify({ \
            panel: !!document.querySelector('.cm-panel.cm-search'), \
            focused: document.activeElement?.closest?.('.cm-search') != null })";
        let focus = cx.update(|cx| {
            panel
                .read(cx)
                .latex_visual_document()
                .and_then(|document| document.read(cx).focus_handle(cx))
        });
        if let Some(focus) = focus {
            self.with_window(cx, move |_, window, cx| {
                focus.dispatch_action(&zed_actions::buffer_search::Deploy::find(), window, cx)
            })?;
        }
        let mut page = Value::Null;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            page = self.evaluate(cx, island, SEARCH).await;
            if page["panel"] == true && page["focused"] == true {
                break;
            }
            self.real_time(cx, Duration::from_millis(150), "page search poll tick")
                .await;
        }
        let bar_open = cx.update(|cx| panel.read(cx).find_bar().read(cx).is_open());
        steps.check(
            "the strip's Find in the Visual view opens the page's own search panel with its query focused, and leaves the source's find bar closed",
            page["panel"] == true && page["focused"] == true && !bar_open,
            json!({ "page": page, "source_find_bar_open": bar_open }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `latex_visual` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 82,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_panel/latex_view.rs",
        "gpui/crates/lattice-gpui/src/structured/latex_visual.rs",
        "gpui/islands/latex/",
        "gpui/crates/lattice-gpui/src/shell/environment_flow.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/latex_visual_events.rs",
        "gpui/crates/lattice-gpui/src/editor_panel/latex_visual_citations.rs",
        "gpui/crates/lattice-webview/src/island/page_focus.rs",
        "src/editor/latex/visual/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.latex_visual(cx, steps, &fixture.root)),
};
