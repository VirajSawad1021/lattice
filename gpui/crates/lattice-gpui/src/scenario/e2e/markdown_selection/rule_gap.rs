//! What WebKit paints on its own under a block selected right above a rule.
//! The block's NodeSelection leaves the page's range ending just before the
//! rule, and WebKit fills from the block down over the rule in the colour of
//! the surface's own `::selection` (`lattice-visual-editor.css`), a band no
//! DOM measurement sees. So it is read from the window as the screen
//! composes it (`screencapture -l`, as `composited_shot` saves it): three
//! columns across the gap between the selection's box and the rule, each
//! pixel against the page's own colour at the same column just below the
//! rule.

use std::time::Duration;

use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::{Value, json};

use super::num;
use crate::{native, scenario::Run};

/// The drawn selection box's bottom and the first rule at or below it, in
/// the page's coordinates; `null` without a shown box or such a rule.
const MEASURE_RULE: &str = "(() => { const surface = document.querySelector('.lx-md-surface'); const box = document.querySelector('.lx-md-selection-node'); \
    if (!surface || !box || box.hidden) return JSON.stringify(null); const b = box.getBoundingClientRect(); \
    const rule = [...surface.querySelectorAll('hr')].find((hr) => hr.getBoundingClientRect().top >= b.bottom - 1); \
    if (!rule) return JSON.stringify(null); const r = rule.getBoundingClientRect(); \
    return JSON.stringify({ boxBottom: b.bottom, left: r.left, right: r.right, top: r.top, bottom: r.bottom }); })()";

/// How far, in any channel, a gap pixel may be from the page's own colour:
/// two pixels of the bare page in one capture match, and the system's
/// highlight is tens of steps from either theme's page.
const TOLERANCE: u8 = 12;

impl Run {
    /// The window as the screen composes it, the page included; none when
    /// the screen cannot be captured (locked, or no screen-recording
    /// permission).
    async fn composed_window(&self, cx: &mut AsyncApp) -> Option<image::RgbaImage> {
        let native = self.native(cx).ok()?;
        native::order_front(native);
        self.pause(cx, Duration::from_millis(600)).await;
        let out =
            std::env::temp_dir().join(format!("lattice-e2e-rule-gap-{}.png", std::process::id()));
        let captured = std::process::Command::new("screencapture")
            .args(["-x", "-o", &format!("-l{}", native::window_number(native))])
            .arg(&out)
            .status()
            .is_ok_and(|status| status.success());
        let image = captured
            .then(|| image::open(&out).ok())
            .flatten()
            .map(|image| image.to_rgba8());
        std::fs::remove_file(&out).ok();
        image
    }

    /// What is wrong with the gap between the selected block's box and the
    /// rule right below it: any pixel there unlike the page under the rule.
    /// With the detail it read; a screen that cannot be captured judges
    /// nothing and says so.
    pub(super) async fn rule_gap_faults(
        &self,
        cx: &mut AsyncApp,
        island: &Entity<Island>,
    ) -> (Vec<String>, Value) {
        let page = self.evaluate(cx, island, MEASURE_RULE).await;
        if page.is_null() {
            return (
                vec!["no shown selection box with a rule below it".into()],
                page,
            );
        }
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));
        let viewport = self.with_window(cx, |_, window, _| window.viewport_size());
        let (Some(bounds), Ok(viewport)) = (bounds, viewport) else {
            return (vec!["no island or window bounds".into()], page);
        };
        let Some(image) = self.composed_window(cx).await else {
            return (
                Vec::new(),
                json!({ "page": page, "skipped": "the screen could not be captured (locked, or no screen-recording permission)" }),
            );
        };
        let scale = image.width() as f64 / f64::from(f32::from(viewport.width));
        let pixel = |x: f64, y: f64| {
            let x = ((f64::from(f32::from(bounds.origin.x)) + x) * scale) as u32;
            let y = ((f64::from(f32::from(bounds.origin.y)) + y) * scale) as u32;
            (x < image.width() && y < image.height()).then(|| image.get_pixel(x, y).0)
        };
        let (left, right) = (num(&page, "left"), num(&page, "right"));
        let (from, to) = (num(&page, "boxBottom") + 2., num(&page, "top") - 2.);
        let mut faults = Vec::new();
        let mut read = Vec::new();
        for share in [0.25, 0.5, 0.75] {
            let x = left + (right - left) * share;
            let Some(ground) = pixel(x, num(&page, "bottom") + 8.) else {
                faults.push(format!(
                    "the page under the rule at x {x:.0} is outside the capture"
                ));
                continue;
            };
            let mut seen = 0;
            let mut first: Option<(f64, [u8; 4])> = None;
            let mut y = from;
            while y <= to && first.is_none() {
                if let Some(found) = pixel(x, y) {
                    seen += 1;
                    if (0..3).any(|i| found[i].abs_diff(ground[i]) > TOLERANCE) {
                        first = Some((y, found));
                    }
                }
                y += 1. / scale;
            }
            read.push(json!({ "x": x, "ground": ground, "rows": seen, "first_unlike": first.map(|(y, found)| json!({ "y": y, "pixel": found })) }));
            if seen == 0 {
                faults.push(format!(
                    "no row of the gap above the rule at x {x:.0} is in the capture"
                ));
            }
            if let Some((y, found)) = first {
                faults.push(format!(
                    "the gap above the rule is painted at x {x:.0}, y {y:.0}: {found:?}, the page under the rule {ground:?}"
                ));
            }
        }
        (
            faults,
            json!({ "page": page, "gap": [from, to], "scale": scale, "columns": read }),
        )
    }
}
