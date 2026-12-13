//! A `.tex` file's Visual view draws a PDF figure (`structured/markdown.rs`'s
//! `md:load-asset`, `card_previews.rs`'s `pdf_figure_preview`): the page's
//! `<img>` holds the figure, loaded and of a size, on every platform. WKWebView
//! draws the PDF itself; WebView2 and WebKitGTK draw none, so there the host
//! hands the page the first page as a PNG, as the Tauri app's
//! `referenceAssetPreviewDataUrl` does. Both answers carry the page's width in points, which the
//! page sizes an editable figure's labels against.
//!
//! The chapter and the figure are written into the scratch project for this
//! module and taken out after.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_settings::LatexView;
use serde_json::{Value, json};

use super::Steps;
use crate::{editor_panel::choose_latex_view, scenario::Run};

const CHAPTER: &str = "e2e-visual-figures.tex";
const FIGURE: &str = "figures/e2e-plot.pdf";
const SOURCE: &str = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
A figure drawn from a PDF.

\begin{figure}
  \centering
  \includegraphics[width=0.5\linewidth]{figures/e2e-plot.pdf}
  \caption{A plotted bar.}
\end{figure}

\end{document}
";

/// The page's images, and what its figures that failed say.
const IMAGES: &str = "JSON.stringify({ \
    images: [...document.querySelectorAll('.cm-latex-visual img')].map((image) => ({ \
      alt: image.alt, complete: image.complete, width: image.naturalWidth, height: image.naturalHeight, \
      scheme: image.currentSrc.slice(0, image.currentSrc.indexOf(':')) })), \
    failed: [...document.querySelectorAll('.cm-latex-visual .is-failed')].map((node) => node.textContent) })";

/// A one-page PDF, 200 by 120 points, with a blue bar on it.
fn figure_pdf() -> Vec<u8> {
    let content = "0.2 0.4 0.8 rg 20 20 160 80 re f";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 120] /Contents 4 0 R >>".to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        tail.push_str(&format!("{offset:010} 00000 n \n"));
    }
    tail.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    pdf.extend(tail.as_bytes());
    pdf
}

impl Run {
    async fn latex_visual_figures(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        std::fs::create_dir_all(root.join("figures"))?;
        std::fs::write(root.join(FIGURE), figure_pdf())?;
        std::fs::write(root.join(CHAPTER), SOURCE)?;
        // A save would build the chapter as a root document of its own.
        let builds = cx.update(|cx| crate::settings::get(cx).auto_build_mode);
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.auto_build_mode = lattice_settings::AutoBuildMode::Manual
            })
        });
        let result = self.latex_visual_figures_steps(cx, steps, root).await;
        cx.update(|cx| choose_latex_view(LatexView::Source, cx));
        std::fs::remove_file(root.join(CHAPTER)).ok();
        std::fs::remove_file(root.join(FIGURE)).ok();
        std::fs::remove_dir(root.join("figures")).ok();
        cx.update(|cx| crate::settings::update(cx, |settings| settings.auto_build_mode = builds));
        result
    }

    async fn latex_visual_figures_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        // The project's tree lists the figure before the page asks for it.
        self.real_time(cx, Duration::from_millis(1500), "project tree refresh")
            .await;
        let panel = self.open(cx, &root.join(CHAPTER), None)?;
        cx.update(|cx| choose_latex_view(LatexView::Visual, cx));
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
        let mut page = Value::Null;
        if let Some(island) = island.filter(|_| drawn) {
            let started = std::time::Instant::now();
            while started.elapsed() < Duration::from_secs(15) {
                page = self.page_images(cx, &island).await;
                if shows_figure(&page) {
                    break;
                }
                self.real_time(cx, Duration::from_millis(250), "page images poll tick")
                    .await;
            }
        }
        steps.check(
            "a .tex file's Visual view draws a PDF figure's first page, as the Source view's card previews it",
            drawn && shows_figure(&page),
            json!({ "drawn": drawn, "page": page }),
        );
        self.close_panel(cx, &panel).await?;
        Ok(())
    }

    async fn page_images(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<lattice_webview::Island>,
    ) -> Value {
        let mut receiver = cx.update(|cx| island.read(cx).evaluate(IMAGES, cx));
        let started = std::time::Instant::now();
        loop {
            match receiver.try_recv() {
                Ok(Some(text)) => {
                    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                    return match &value {
                        Value::String(inner) => serde_json::from_str(inner).unwrap_or(value),
                        _ => value,
                    };
                }
                Ok(None) if started.elapsed() < Duration::from_secs(5) => {
                    self.real_time(cx, Duration::from_millis(50), "page value poll tick")
                        .await;
                }
                _ => return Value::Null,
            }
        }
    }
}

/// How the page is handed the figure: the file itself where its `<img>`
/// draws a PDF (WKWebView), its first page as a PNG elsewhere.
const FIGURE_SCHEME: &str = if cfg!(target_os = "macos") {
    "lattice"
} else {
    "data"
};

fn shows_figure(page: &Value) -> bool {
    page["images"].as_array().is_some_and(|images| {
        images.iter().any(|image| {
            image["alt"]
                .as_str()
                .is_some_and(|alt| alt.ends_with("e2e-plot.pdf"))
                && image["complete"] == true
                && image["width"].as_u64().is_some_and(|width| width > 0)
                && image["height"].as_u64().is_some_and(|height| height > 0)
                && image["scheme"] == FIGURE_SCHEME
        })
    })
}

/// This file's registration as the e2e module `latex_visual_figures` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 116,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/structured/markdown.rs",
        "gpui/crates/lattice-gpui/src/structured/latex_visual.rs",
        "gpui/crates/lattice-gpui/src/card_previews.rs",
        "gpui/islands/latex",
        "src/editor/latex/visual/",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.latex_visual_figures(cx, steps, &fixture.root)),
};
