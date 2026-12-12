//! The e2e checks of the PDF viewer, on a second root document the scenario
//! writes into the project: twelve pages with a section link, a web link,
//! links to a file and to an app's own scheme, and a word to find on four of
//! them.
//!
//! Building it makes it the live PDF and gives main.tex a tab of its own
//! with its last PDF; then the outline (its heading lines past a comment
//! block of wide characters), the viewer's page navigation, zoom and fit,
//! find, a link followed with a native click and undone with Back (and the
//! file and app-scheme links left unfollowed), a selection
//! dragged with the native mouse and copied with ⌘C / Ctrl+C, dark pages, a
//! rebuild that changes one page and redraws only that one, the page window
//! letting go of pages far from the screen, the separate window (opened
//! again when its project is shown again, and leaving a right dock it shares
//! with Project as it was), and main.tex's tab asking for a build that Stop
//! then drops. Building main.tex again trades the two tabs back, and Build
//! current document builds the supplement once with main.tex set as the
//! main document (`build_current`).
//!
//! It also holds what were the modules `pdf_sync_polish`, `pdf_viewer_polish`,
//! `pdf_places` and `pdf_two_columns`, which run before these checks.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{App, AsyncApp, Entity, Focusable as _};
use serde_json::{Value, json};
use trellis::model::panel_of_view;

use super::Steps;
use crate::{
    native,
    pdf::{FindOptions, LinkTarget, PdfView},
    scenario::{Foreground, Run},
};

mod build_current;
mod colours;
mod navigation;
mod next_frame;
mod outline;
mod page_draft;
mod page_swap;
mod pdf_places;
mod pdf_sync_polish;
mod pdf_two_columns;
mod pdf_viewer_polish;
mod selection;
mod separate_window;
mod spread;
mod stopped_tab;
mod supplement;

use supplement::SUPPLEMENT;

impl Run {
    fn live_view(&self, cx: &mut AsyncApp) -> Entity<PdfView> {
        cx.update(|cx| self.live_view_of(cx))
    }

    fn live_view_of(&self, cx: &App) -> Entity<PdfView> {
        self.shell.read(cx).pdf().read(cx).live_view().clone()
    }

    fn with_view<R>(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut PdfView, &mut gpui::Window, &mut gpui::Context<PdfView>) -> R,
    ) -> Result<R> {
        let view = self.live_view(cx);
        self.with_window(cx, move |_, window, cx| {
            view.update(cx, |view, cx| f(view, window, cx))
        })
    }

    async fn wait_view(
        &self,
        cx: &mut AsyncApp,
        seconds: u64,
        mut done: impl FnMut(&PdfView, &App) -> bool,
    ) -> bool {
        self.wait_for(cx, Duration::from_secs(seconds), |shell, cx| {
            let view = shell.read(cx).pdf().read(cx).live_view().clone();
            done(view.read(cx), cx)
        })
        .await
    }

    /// Have the main window active (`Run::focused`), as a reader working in
    /// it has it, and wait for it to draw: macOS stops a covered window's
    /// frames, and making it key starts them.
    async fn front(&self, cx: &mut AsyncApp, what: &'static str) -> Result<Option<Foreground>> {
        let front = self.focused(cx, what).await?;
        self.next_frame(cx).await;
        Ok(front)
    }

    /// Whether the main window is active, whether the platform reports it
    /// visible (macOS stops the frames of a covered window), and whether it
    /// drew a frame within a second; the first time it did not, the screen
    /// is captured to show what was in front.
    async fn frames(&self, cx: &mut AsyncApp) -> Value {
        let (active, visibility) = self
            .with_window(cx, |_, window, _| {
                (
                    window.is_window_active(),
                    format!("{:?}", window.visibility()),
                )
            })
            .unwrap_or_default();
        let drew = self.next_frame(cx).await;
        if !drew {
            capture_screen_once();
        }
        json!({ "active": active, "visibility": visibility, "drew": drew })
    }

    /// What a check that waits for the live PDF to draw saw, for its
    /// failure: the window's frames, and the PDF's panel (its tabs, the one
    /// in front among them).
    async fn drawing(&self, cx: &mut AsyncApp) -> Value {
        let pdf_panel = self
            .with_window(cx, |shell, _, cx| {
                let doc = shell.read(cx).document(cx);
                serde_json::to_value(panel_of_view(&doc, "pdf")).unwrap_or_default()
            })
            .unwrap_or_default();
        let mut detail = self.frames(cx).await;
        detail["pdf_panel"] = pdf_panel;
        detail
    }

    /// ⌘W on another document's tab rearranges the window without it, and
    /// main.tex's root tab, which the arrangement has no view for, stays
    /// docked and in the shell's root tabs. (A deleted file's editor closing
    /// late, after the first build, once let the root tab go.)
    async fn closing_a_tab_keeps_root_tabs(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let main_tab = |shell: &crate::shell::Shell| {
            shell.root_pdf_tabs().iter().any(|(document, panel)| {
                document == "main.tex" && shell.view_of_panel(panel.entity_id()).is_some()
            })
        };
        let before = cx.update(|cx| main_tab(self.shell.read(cx)));
        let scratch = root.join("tab-close-check.tex");
        std::fs::write(&scratch, "A tab to close.\n")?;
        let editor = self.open(cx, &scratch, None)?;
        self.with_window(cx, |_, window, cx| {
            window.focus(&editor.read(cx).editor().focus_handle(cx), cx);
        })?;
        self.frame_after_input(cx).await?;
        self.with_window(cx, |_, window, cx| {
            window.dispatch_action(Box::new(crate::shell::commands::CloseTab), cx)
        })?;
        self.frame_after_input(cx).await?;
        let (closed, after) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            (
                shell.view_of_panel(editor.entity_id()).is_none(),
                main_tab(shell),
            )
        });
        std::fs::remove_file(&scratch).ok();
        steps.check(
            "closing another document's tab keeps main.tex's root PDF tab docked",
            before && closed && after,
            json!({ "before": before, "closed": closed, "after": after }),
        );
        Ok(())
    }

    /// Each check from `from` on records the window's frames after it, so a
    /// run shows where they stop.
    async fn note_frames(&self, cx: &mut AsyncApp, steps: &mut Steps, from: usize) {
        let frames = self.frames(cx).await;
        for step in &mut steps.0[from..] {
            step["detail"]["frames"] = frames.clone();
        }
    }

    pub(super) async fn pdf_viewer(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // Most steps below wait for the live PDF to draw rather than for a
        // native event to be handled, so each starts with the window in
        // front and drawing.
        let front = self.front(cx, "a second root document").await?;
        let supplement = root.join("supplement.tex");
        std::fs::write(&supplement, SUPPLEMENT)?;
        self.open(cx, &supplement, Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let (built, _) = self.build(cx).await?;
        let shown = self
            .wait_view(cx, 30, |view, _| view.page_count() == 12)
            .await;
        let tabs = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                shell
                    .read(cx)
                    .root_pdf_tabs()
                    .iter()
                    .any(|(document, panel)| {
                        document == "main.tex"
                            && panel.read(cx).live_view().read(cx).page_count() > 0
                    })
            })
            .await;
        let live = cx.update(|cx| self.shell.read(cx).live_document().map(str::to_string));
        steps.check(
            "a second root document's build shows its PDF, and main.tex keeps its last PDF in a tab of its own",
            built && shown && tabs && live.as_deref() == Some("supplement.tex"),
            json!({ "built": built, "pages": shown, "main_tab": tabs, "live": live }),
        );
        let last = steps.0.len() - 1;
        self.note_frames(cx, steps, last).await;
        drop(front);
        self.closing_a_tab_keeps_root_tabs(cx, steps, root).await?;

        macro_rules! pdf_step {
            ($step:expr) => {{
                let _front = self.front(cx, stringify!($step)).await?;
                let from = steps.0.len();
                $step.await?;
                self.note_frames(cx, steps, from).await;
            }};
        }
        pdf_step!(self.outline(cx, steps));
        pdf_step!(self.navigation_and_zoom(cx, steps));
        pdf_step!(self.page_at_the_displays_resolution(cx, steps));
        pdf_step!(self.two_page_spread(cx, steps));
        pdf_step!(self.find_in_pdf(cx, steps));
        pdf_step!(self.page_draft(cx, steps));
        pdf_step!(self.links_and_back(cx, steps));
        pdf_step!(self.select_and_copy(cx, steps));
        pdf_step!(self.colours(cx, steps));
        pdf_step!(self.page_swap(cx, steps, &supplement));
        pdf_step!(self.page_window(cx, steps));
        pdf_step!(self.separate_window(cx, steps));
        pdf_step!(self.stopped_tab_build(cx, steps, &supplement));

        // main.tex built again: the two trade places back.
        self.open(cx, &root.join("main.tex"), Some(1))?;
        self.pause(cx, Duration::from_millis(300)).await;
        let (built, _) = self.build(cx).await?;
        let traded = self
            .wait_for(cx, Duration::from_secs(20), |shell, cx| {
                let shell = shell.read(cx);
                let tabs = shell.root_pdf_tabs();
                shell.live_document() == Some("main.tex")
                    && tabs
                        .iter()
                        .any(|(document, _)| document == "supplement.tex")
                    && !tabs.iter().any(|(document, _)| document == "main.tex")
                    && shell.pdf().read(cx).page_count(cx) == 1
            })
            .await;
        steps.check(
            "building main.tex again makes it the live PDF and gives the supplement its own tab",
            built && traded,
            json!({ "built": built }),
        );
        let _front = self.front(cx, "build current document").await?;
        self.build_current_document(cx, steps, root, &supplement)
            .await
    }

    /// Find in PDF with the keys: ⌘F / Ctrl+F on the pages focuses the
    /// field, the query is typed, Enter steps to the next match, Escape
    /// clears it and a second Escape goes back to the pages.
    async fn find_in_pdf(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        self.with_view(cx, |view, window, cx| {
            view.go_to_page(0, cx);
            window.focus(&view.focus_handle(cx), cx);
        })?;
        self.pause(cx, Duration::from_millis(200)).await;
        self.press(cx, 'f', true).await?;
        self.pause(cx, Duration::from_millis(300)).await;
        self.type_text(cx, "zebracorn").await?;
        let found = self
            .wait_view(cx, 20, |view, _| {
                let (total, _, pending) = view.find_matches();
                !pending && total == 4 && view.find_query() == "zebracorn"
            })
            .await;
        let landed = self
            .wait_view(cx, 5, |view, _| view.current_page() == 1)
            .await;
        self.press(cx, '\n', false).await?;
        let next = self
            .wait_view(cx, 5, |view, _| {
                view.find_matches().1 == Some(1) && view.current_page() == 3
            })
            .await;
        self.with_view(cx, |view, _, cx| {
            view.set_find_options(
                FindOptions {
                    match_case: false,
                    whole_word: true,
                },
                cx,
            )
        })?;
        let words = self
            .wait_view(cx, 20, |view, _| {
                let (total, _, pending) = view.find_matches();
                !pending && total == 3
            })
            .await;
        let counter = cx.update(|cx| self.live_view_of(cx).read(cx).find_matches());
        self.press(cx, '\u{1b}', false).await?;
        let cleared = self
            .wait_view(cx, 5, |view, _| {
                view.find_query().is_empty() && view.find_matches().0 == 0
            })
            .await;
        steps.check(
            "PDF: ⌘F / Ctrl+F and typing find the matches, Enter moves to the next, Whole word drops \"zebracorns\", Escape clears",
            found && landed && next && words && cleared,
            json!({ "found": found, "landed": landed, "next": next, "words": words, "cleared": cleared, "matches": counter.0, "current": counter.1 }),
        );
        self.with_view(cx, |view, window, cx| {
            view.set_find_options(FindOptions::default(), cx);
            view.clear_find(window, cx);
        })?;
        Ok(())
    }

    async fn links_and_back(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        self.with_view(cx, |view, _, cx| view.go_to_page(0, cx))?;
        let read = self
            .wait_view(cx, 10, |view, _| {
                view.links(0).is_some_and(|links| links.len() >= 2)
            })
            .await;
        let links = cx.update(|cx| self.live_view_of(cx).read(cx).links(0).unwrap_or_default());
        let internal = links
            .iter()
            .find(|link| matches!(link.target, LinkTarget::Page { page: 8, .. }))
            .cloned();
        let web = links
            .iter()
            .any(|link| matches!(&link.target, LinkTarget::Uri(uri) if uri.starts_with("https://example.org")));
        let mut followed = false;
        let mut back = false;
        if let Some(link) = &internal {
            let center = cx
                .update(|cx| {
                    self.live_view_of(cx).read(cx).window_point(
                        0,
                        (link.x0 + link.x1) / 2.,
                        (link.y0 + link.y1) / 2.,
                    )
                })
                .context("the link is not on screen")?;
            let native = self.native(cx)?;
            native::send_mouse(native, native::Mouse::Down, center)?;
            super::super::sleep(cx, Duration::from_millis(40)).await;
            native::send_mouse(native, native::Mouse::Up, center)?;
            followed = self
                .wait_view(cx, 5, |view, _| {
                    view.current_page() == 8 && view.can_go_back()
                })
                .await;
            self.with_view(cx, |view, _, cx| view.navigate(false, cx))?;
            back = self
                .wait_view(cx, 5, |view, _| {
                    view.current_page() == 0 && view.can_go_forward()
                })
                .await;
        }
        let mut detail =
            json!({ "links": links.len(), "followed": followed, "back": back, "web": web });
        if !(read && followed && back && web) {
            detail["drawing"] = self.drawing(cx).await;
        }
        steps.check(
            "PDF: a click on a section link jumps to it, Back returns, and the web link is read",
            read && followed && back && web,
            detail,
        );

        // The file link and the app-scheme link are on the page, but no
        // link the viewer would follow covers their words. The jump let go
        // of page 1's text, so it is read again after Back.
        self.wait_view(cx, 10, |view, _| view.page_text(0).is_some())
            .await;
        let (text, page) = cx.update(|cx| {
            let view = self.live_view_of(cx).read(cx);
            (view.page_text(0), view.current_page())
        });
        let (file, scheme, launchers) = match &text {
            Some(text) => {
                let chars: String = text.chars.iter().map(|ch| ch.ch).collect();
                let covered =
                    |anchor: &str| {
                        let index = chars.find(anchor)?;
                        let first = text.chars[chars[..index].chars().count()];
                        let (x, y) = ((first.x0 + first.x1) / 2., (first.y0 + first.y1) / 2.);
                        Some(text.links.iter().any(|link| {
                            link.x0 <= x && x <= link.x1 && link.y0 <= y && y <= link.y1
                        }))
                    };
                let launchers: Vec<String> = text
                    .links
                    .iter()
                    .filter_map(|link| match &link.target {
                        LinkTarget::Uri(uri) if !uri.starts_with("https://") => Some(uri.clone()),
                        _ => None,
                    })
                    .collect();
                (covered("Fileanchor"), covered("Schemeanchor"), launchers)
            }
            None => (None, None, Vec::new()),
        };
        steps.check(
            "PDF: a link to a file or to an app's own scheme is not followed",
            file == Some(false) && scheme == Some(false) && launchers.is_empty(),
            json!({
                "text_read": text.is_some(),
                "page": page,
                "file_covered": file,
                "scheme_covered": scheme,
                "other_uris": launchers,
            }),
        );
        Ok(())
    }

    /// The live PDF's page image is at the display's own resolution: the
    /// image's pixel width is the page's logical width times the window's
    /// scale factor, so the GPU shows it pixel for pixel and text is sharp.
    ///
    /// The crew's Macs are all 1x, where that holds for any image the pane
    /// asks for at the page's logical width, so the check makes the window
    /// 2x itself: `Window::set_interface_zoom(2)` draws every logical pixel
    /// at two device pixels exactly as a Retina display does, and the image
    /// must double with it — and fall back when the zoom goes away, which a
    /// cache keyed without the factor would not. Because that factor is
    /// relative to the display's own, the check runs at 50%, where the page
    /// stays under `MAX_PAGE_PIXELS` at four device pixels per point too (a
    /// 2x Mac doubles the factor again, and a capped page is meant to be
    /// softer than its device pixels). A zoom rather than a fit keeps the
    /// page's logical width the same through the factor change, which a
    /// fitted page follows the window's width out of.
    async fn page_at_the_displays_resolution(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        const ZOOM: f32 = 0.5;
        let view = self.live_view(cx);
        // Where the steps before left it, to go back to: the drags that
        // follow drag across the whole page, which a zoomed page is too wide
        // for in the dock.
        let (was_scale, was_fit) = self.with_view(cx, |view, _, _| (view.scale(), view.fit()))?;
        self.with_view(cx, |view, _, cx| view.zoom_to(ZOOM, None, None, cx))?;
        let one = self.page_raster_at_rest(cx, &view).await;
        let (one_factor, one_width, one_density) = (one.factor, one.width, one.density);
        let before = one.settled();
        self.with_window(cx, |_, window, cx| {
            window.set_interface_zoom(2., cx);
            window.refresh();
        })?;
        let two = self.page_raster_at_rest(cx, &view).await;
        let doubled = two.settled()
            && (two.factor - 2. * one_factor).abs() < 0.01
            && two.width.abs_diff(2 * one_width) <= 1;
        self.with_window(cx, |_, window, cx| {
            crate::interface_zoom::apply(window, cx);
            window.refresh();
        })?;
        let back = self.page_raster_at_rest(cx, &view).await;
        let restored = back.settled()
            && (back.factor - one_factor).abs() < 0.01
            && back.width.abs_diff(one_width) <= 1;
        let scale = self.with_view(cx, |view, _, _| view.scale())?;
        self.with_view(cx, |view, _, cx| view.zoom_to(was_scale, None, was_fit, cx))?;
        self.pause(cx, Duration::from_millis(600)).await;
        steps.check(
            "PDF: the page image is at the display's own resolution, and follows a 2x one",
            before && doubled && restored,
            json!({
                "scale": scale,
                "one_device_pixel": { "factor": one_factor, "image_width": one_width, "density": one_density },
                "two_device_pixels": { "factor": two.factor, "image_width": two.width, "density": two.density },
                "restored": { "factor": back.factor, "image_width": back.width, "density": back.density },
            }),
        );
        Ok(())
    }

    /// What the live PDF's page in view is drawn from now: the window's device
    /// pixels per logical pixel, the image's own width, and the image pixels
    /// per logical pixel those give.
    fn page_raster_now(&self, cx: &mut AsyncApp, view: &Entity<PdfView>) -> PageRasterReading {
        self.with_window(cx, |_, window, cx| {
            let view = view.read(cx);
            let page = view.visible_pages().start;
            PageRasterReading {
                factor: window.scale_factor(),
                width: view
                    .page_image(page)
                    .map(|(image, _)| image.size(0).width.0 as u32)
                    .unwrap_or(0),
                density: view.image_density(page).unwrap_or(0.),
            }
        })
        .unwrap_or(PageRasterReading {
            factor: 0.,
            width: 0,
            density: 0.,
        })
    }

    /// The same, once a page image at the window's own resolution has
    /// arrived: a zoom or a factor change draws the previous image until the
    /// new one lands, a frame or two later.
    async fn page_raster_at_rest(
        &self,
        cx: &mut AsyncApp,
        view: &Entity<PdfView>,
    ) -> PageRasterReading {
        let started = std::time::Instant::now();
        loop {
            let reading = self.page_raster_now(cx, view);
            if reading.settled() || started.elapsed() > Duration::from_secs(10) {
                return reading;
            }
            self.pause(cx, Duration::from_millis(80)).await;
        }
    }

    async fn page_window(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        // Through every page, one at a time, then the last.
        for page in 0..12 {
            self.with_view(cx, |view, _, cx| view.go_to_page(page, cx))?;
            self.pause(cx, Duration::from_millis(80)).await;
        }
        // Each jump lets go of the far pages and asks for the ones it
        // reached, frame or not; a frame is asked for too, so the step
        // records whether the window draws.
        self.with_window(cx, |_, window, _| window.refresh()).ok();
        let drew = self.next_frame(cx).await;
        self.pause(cx, Duration::from_millis(400)).await;
        let (held, visible) = cx.update(|cx| {
            let view = self.live_view_of(cx);
            let view = view.read(cx);
            (view.held_pages(), view.visible_pages())
        });
        let window = visible.start.saturating_sub(2)..visible.end + 2;
        let passed = !held.is_empty() && held.iter().all(|page| window.contains(page));
        let mut detail =
            json!({ "held": held, "visible": [visible.start, visible.end], "drew": drew });
        if !passed {
            detail["drawing"] = self.drawing(cx).await;
        }
        steps.check(
            "PDF: pages more than two away from the screen let go of their images",
            passed,
            detail,
        );
        Ok(())
    }
}

impl Run {
    /// A second main window on the same project shows its PDF too. Each
    /// window's viewer goes through the process's one PDFium worker
    /// (`PdfEngine::global`); pdfium-render binds the library once per
    /// process, so a viewer that bound its own failed in every window after
    /// the first. Its first page's image is also checked to hold the
    /// window's scale factor in device pixels per point shown, so the pages
    /// are drawn sharp on a Retina screen.
    pub(super) async fn second_window_pdf(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let opened = cx.update(|cx| crate::shell::Shell::open_window(Some(root.to_path_buf()), cx));
        let (window, shell) = opened?;
        let second = self.for_window(shell, window);
        second.root(cx).await?;
        let drawn = |shell: &Entity<crate::shell::Shell>, cx: &mut App| {
            let view = shell.read(cx).pdf().read(cx).live_view().read(cx);
            view.page_count() > 0 && !view.held_pages().is_empty()
        };
        let shown = second.wait_for(cx, Duration::from_secs(30), drawn).await;
        // Let the image drawn at the zoom the viewer settled on arrive.
        second.pause(cx, Duration::from_millis(600)).await;
        let state = second.with_window(cx, |shell, window, cx| {
            let view = shell.read(cx).pdf().read(cx).live_view().read(cx);
            (
                view.page_count(),
                view.held_pages(),
                view.image_density(0),
                window.scale_factor(),
            )
        });
        window
            .update(cx, |_, window, _| window.remove_window())
            .ok();
        let (pages, held, density, scale_factor) = state?;
        let first = cx.update(|cx| self.shell.read(cx).pdf().read(cx).page_count(cx));
        let sharp = density.is_some_and(|density| (density - scale_factor).abs() < 0.02);
        steps.check(
            "a second window's PDF loads and draws beside the first window's, at the window's scale factor",
            shown && pages > 0 && first > 0 && sharp,
            json!({
                "pages": pages,
                "held": held,
                "first_window_pages": first,
                "density": density,
                "scale_factor": scale_factor,
            }),
        );
        Ok(())
    }
}

/// Where a viewer is and what it was laid out for.
fn view_state(view: &PdfView) -> Value {
    let visible = view.visible_pages();
    let viewport = view.viewport_bounds().size;
    json!({
        "page": view.current_page(),
        "visible": [visible.start, visible.end],
        "viewport": [f32::from(viewport.width), f32::from(viewport.height)],
        "scale": view.scale(),
        "fit": format!("{:?}", view.fit()),
        "pending_scroll": view.has_pending_scroll(),
    })
}

/// The screen, the first time the main window draws no frame, into the file
/// `LATTICE_E2E_FRAMELESS_SHOT` names (the macOS workflow sets it and
/// uploads the file with the result).
fn capture_screen_once() {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static TAKEN: AtomicBool = AtomicBool::new(false);
        let Some(path) = std::env::var_os("LATTICE_E2E_FRAMELESS_SHOT") else {
            return;
        };
        if TAKEN.swap(true, Ordering::Relaxed) {
            return;
        }
        match std::process::Command::new("screencapture")
            .arg("-x")
            .arg(&path)
            .status()
        {
            Ok(status) if status.success() => {}
            Ok(status) => log::warn!("screencapture exited with {status}"),
            Err(error) => log::warn!("screencapture: {error}"),
        }
    }
}

/// A page's image as drawn: the window's device pixels per logical pixel,
/// the image's own width in pixels, and the image pixels per logical pixel.
struct PageRasterReading {
    factor: f32,
    width: u32,
    density: f32,
}

impl PageRasterReading {
    /// The image is the page's logical width at the window's own resolution:
    /// one image pixel per device pixel, so nothing is resampled.
    fn settled(&self) -> bool {
        self.width > 0 && self.factor > 0. && (self.density - self.factor).abs() < 0.02
    }
}

/// This file's registration as the e2e module `pdf` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 120,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/pdf",
        "gpui/crates/lattice-gpui/src/shell/pdfs.rs",
        "gpui/crates/lattice-gpui/src/shell/synctex.rs",
        "gpui/crates/lattice-gpui/src/shell/pdf_sync.rs",
        "gpui/crates/lattice-gpui/src/shell/pdf_figure.rs",
        "gpui/crates/lattice-gpui/src/pdf/clicked_word.rs",
        "gpui/crates/lattice-editor/src/latex/synctex_word.rs",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move {
            run.pdf_sync_polish(cx, steps, &fixture.root).await?;
            run.pdf_viewer_polish(cx, steps).await?;
            run.pdf_places(cx, steps, &fixture.root).await?;
            run.pdf_two_columns(cx, steps, &fixture.root).await?;
            run.pdf_viewer(cx, steps, &fixture.root).await
        })
    },
};
