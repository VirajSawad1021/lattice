//! Windows' minimize, maximize and close buttons (`titlebar::window_buttons`,
//! lattice#1489), drawn as Windows draws its own: each a 46px cell as tall
//! as the title bar, from its top, the close button at the window's right
//! edge, and each glyph about 10px across, centred in its cell. They used to
//! be a strip as tall as their glyph at the bar's top, the glyphs a little
//! over half that size.
//!
//! Judged from the parity probes and from the screen's copy of the window
//! (`native::capture_client`); with `LATTICE_E2E_SHOTS` it keeps the look,
//! and the close button under the pointer.

#![cfg(target_os = "windows")]

use std::{collections::HashMap, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Bounds, Pixels, point, px};
use image::RgbaImage;
use lattice_ui::dock::STRIP_HEIGHT;
use serde_json::{Value, json};

use super::Steps;
use crate::{native, scenario::Run};

const BAR: &str = "titlebar";
const BUTTONS: [&str; 3] = [
    "titlebar/window-minimize",
    "titlebar/window-maximize",
    "titlebar/window-close",
];
/// A caption button's width and its glyph's, as Windows draws them at 100%.
const CELL_WIDTH: f32 = 46.;
const GLYPH: f32 = 10.;

pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Build,
    rank: 5,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/titlebar.rs",
        "gpui/crates/lattice-gpui/src/native_windows.rs",
    ],
    run: |run, cx, steps, _| Box::pin(run.window_buttons(cx, steps)),
};

/// What is drawn within `reach` of `cell`'s centre that is not the cell's
/// own ground, in logical pixels: the screen's copy is in device pixels at
/// `scale`. Only that square is read, because the copy leaves the window's
/// top four rows black, inside the cells. The ground is the colour most of
/// the square has; a glyph is a few strokes over it.
fn glyph_extent(
    image: &RgbaImage,
    cell: Bounds<Pixels>,
    reach: Pixels,
    scale: f32,
) -> Option<Bounds<Pixels>> {
    let device = |value: Pixels| (f32::from(value) * scale).round().max(0.) as u32;
    let centre = cell.center();
    let left = device((centre.x - reach).max(cell.left()));
    let top = device((centre.y - reach).max(cell.top()));
    let right = device((centre.x + reach).min(cell.right())).min(image.width());
    let bottom = device((centre.y + reach).min(cell.bottom())).min(image.height());
    if left >= right || top >= bottom {
        return None;
    }
    let colour = |x: u32, y: u32| {
        let [r, g, b, _] = image.get_pixel(x, y).0;
        [r, g, b]
    };
    let mut counts: HashMap<[u8; 3], u32> = HashMap::new();
    for y in top..bottom {
        for x in left..right {
            *counts.entry(colour(x, y)).or_default() += 1;
        }
    }
    let ground = counts.into_iter().max_by_key(|(_, count)| *count)?.0;
    let ink = |pixel: [u8; 3]| {
        (0..3)
            .map(|channel| pixel[channel].abs_diff(ground[channel]))
            .max()
            .unwrap_or(0)
            > 48
    };
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for y in top..bottom {
        for x in left..right {
            if ink(colour(x, y)) {
                found = Some(match found {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
    }
    let logical = |value: u32| px(value as f32 / scale);
    found.map(|(x0, y0, x1, y1)| {
        Bounds::from_corners(
            point(logical(x0), logical(y0)),
            point(logical(x1 + 1), logical(y1 + 1)),
        )
    })
}

impl Run {
    pub(super) async fn window_buttons(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        lattice_ui::parity::enable();
        // The probes record on the next frame the window draws.
        self.with_window(cx, |_, window, _| window.refresh())?;
        let recorded = |_: &mut gpui::App| {
            let regions = lattice_ui::parity::regions();
            BUTTONS.iter().chain([&BAR]).all(|name| {
                regions
                    .get(*name)
                    .is_some_and(|region| region.bounds.is_some())
            })
        };
        self.wait_for(cx, Duration::from_secs(3), move |_, cx| recorded(cx))
            .await;
        self.flushed(cx).await;
        let regions = lattice_ui::parity::regions();
        let bounds = |name: &str| regions.get(name).and_then(|region| region.bounds);
        let bar = bounds(BAR);
        let cells: Vec<Option<Bounds<Pixels>>> = BUTTONS.iter().map(|name| bounds(name)).collect();
        let (width, scale) = self.with_window(cx, |_, window, _| {
            (window.viewport_size().width, window.scale_factor())
        })?;
        let image = native::capture_client(self.native(cx)?)?;
        self.snapshot(cx, "window-buttons").await;

        // The interface size scales the bar and the buttons alike.
        let zoom = bar.map_or(1., |bar| {
            f32::from(bar.size.height) / f32::from(STRIP_HEIGHT)
        });
        let near =
            |a: Pixels, b: Pixels, within: f32| (f32::from(a) - f32::from(b)).abs() <= within;
        let mut placed = bar.is_some();
        let mut glyphs_fit = bar.is_some();
        let mut seen: Vec<Value> = Vec::new();
        for (name, cell) in BUTTONS.iter().zip(&cells) {
            let Some(cell) = *cell else {
                placed = false;
                glyphs_fit = false;
                seen.push(json!({ "button": name, "bounds": null }));
                continue;
            };
            // Twice the glyph's size across, so one drawn too large still shows.
            let glyph = glyph_extent(&image, cell, px(GLYPH * zoom), scale);
            if let Some(bar) = bar {
                placed &= near(cell.top(), bar.top(), 0.5)
                    && near(cell.size.height, bar.size.height, 0.5)
                    && near(cell.size.width, px(CELL_WIDTH * zoom), 0.5);
            }
            // The minimize glyph is a line: 10px long, a pixel or so thick.
            let tall = *name != "titlebar/window-minimize";
            let fits = glyph.is_some_and(|glyph| {
                let across = |size: Pixels| {
                    f32::from(size) >= (GLYPH - 2.) * zoom && f32::from(size) <= (GLYPH + 3.) * zoom
                };
                across(glyph.size.width)
                    && (!tall || across(glyph.size.height))
                    && near(glyph.center().x, cell.center().x, 2. * zoom)
                    && near(glyph.center().y, cell.center().y, 2. * zoom)
            });
            glyphs_fit &= fits;
            seen.push(json!({
                "button": name,
                "bounds": format!("{cell:?}"),
                "glyph": format!("{glyph:?}"),
                "glyph_fits": fits,
            }));
        }
        let close_at_edge = cells[2].is_some_and(|close| near(close.right(), width, 0.5));
        let detail = json!({
            "bar": format!("{bar:?}"),
            "viewport_width": f32::from(width),
            "scale": scale,
            "zoom": zoom,
            "buttons": seen,
            "close_at_edge": close_at_edge,
        });
        steps.check(
            "on Windows the minimize, maximize and close buttons are 46px cells as tall as the title bar, the close button at the window's edge",
            placed && close_at_edge,
            detail.clone(),
        );
        steps.check(
            "on Windows each caption button's glyph is drawn about 10px across, centred in its cell",
            glyphs_fit,
            detail,
        );

        // The close button's wash fills its cell under the pointer.
        if let Some(close) = cells[2] {
            let native = self.native(cx)?;
            native::send_mouse(native, native::Mouse::Moved, close.center())?;
            self.flushed(cx).await;
            self.snapshot(cx, "window-buttons-close-hover").await;
            if let Some(bar) = bar {
                let away = point(bar.left() + px(4.), bar.bottom() + px(120.));
                native::send_mouse(native, native::Mouse::Moved, away)?;
            }
            self.flushed(cx).await;
        }
        Ok(())
    }
}
