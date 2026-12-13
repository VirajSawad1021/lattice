//! Settings › MCP scrolls as one page: Synara's connections and the app's
//! own "Use your agents with Lattice" section under them share the Settings
//! page's one scroll area, so the section moves with the connections rather
//! than standing pinned under them and covering them. Drawn natively beside
//! the page, the section once sat fixed in its lower half, and the
//! connections scrolled away behind it.
//!
//! In a window short enough that the page scrolls, with the MCP host on (its
//! section at its tallest): the section is in the island page's scroll area,
//! starts under what is drawn above it, and moves up by exactly as much as
//! the page scrolls. It needs no staged Synara runtime: without one the
//! section sits under the page's loading surface instead of the
//! connections, in the same scroll. With `LATTICE_E2E_SHOTS=DIR` the window
//! is saved at the page's top and bottom, in Chinese, as
//! `settings-mcp-scroll-top.png` and `settings-mcp-scroll-bottom.png`.

#![cfg(target_os = "macos")]

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, px};
use lattice_settings::{InterfaceLanguage, SettingsTab};
use serde_json::{Value, json};

use super::super::Steps;
use crate::scenario::Run;
use crate::settings;

/// A height short enough that MCP's page scrolls with its section under it.
const SHORT_HEIGHT: f32 = 600.;
/// Rounding between WebKit's layout and the page's rects, in CSS px.
const SLACK: f64 = 1.5;

/// Where MCP's page draws its section, in the island page's CSS px.
const LAYOUT: &str = "(() => { \
     const viewport = document.querySelector('[data-slot=\"scroll-area-viewport\"]'); \
     const section = document.querySelector('.mcp-host-section'); \
     const above = section && section.previousElementSibling; \
     const frame = viewport && viewport.querySelector('iframe'); \
     const box = (element) => { if (!element) return null; const rect = element.getBoundingClientRect(); \
       return { top: rect.top, bottom: rect.bottom }; }; \
     return JSON.stringify({ \
       viewport: box(viewport), section: box(section), above: box(above), \
       aboveClass: above ? String(above.className) : null, \
       inScroll: !!(viewport && section && viewport.contains(section)), \
       frameShown: !!frame && getComputedStyle(frame).visibility !== 'hidden', \
       loading: !!document.querySelector('.synara-loading-surface'), \
       scrollTop: viewport ? viewport.scrollTop : 0, \
       maxScroll: viewport ? viewport.scrollHeight - viewport.clientHeight : 0 }); })()";

impl Run {
    /// The whole step, with the window's size, the language, the MCP host
    /// and Settings put back after.
    pub(super) async fn settings_mcp_scroll(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let size = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let (language, host) = cx.update(|cx| {
            let settings = settings::get(cx);
            (settings.appearance.interface_language, settings.mcp_host)
        });
        let result = self.settings_mcp_scroll_steps(cx, steps).await;
        if let Err(error) = &result {
            steps.check(
                "Settings › MCP's terminal tools section scrolls with the connections",
                false,
                json!({ "error": format!("{error:#}") }),
            );
        }
        cx.update(|cx| {
            settings::update(cx, |s| s.appearance.interface_language = language);
            if settings::get(cx).mcp_host != host {
                crate::shell::mcp_host::set_enabled(host, cx);
            }
            self.shell.update(cx, |shell, cx| shell.close_settings(cx));
        });
        self.flushed(cx).await;
        self.resize_to(cx, f32::from(size.width), f32::from(size.height))
            .await?;
        // `resize_to` waits for the width alone, and only the height moved.
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            self.window
                .update(cx, |_, window, _| {
                    (window.viewport_size().height - size.height).abs() < px(1.)
                })
                .unwrap_or(false)
        })
        .await;
        Ok(())
    }

    async fn settings_mcp_scroll_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        let shots = std::env::var_os("LATTICE_E2E_SHOTS");
        // Switching the language reinstalls the menus, which activates the
        // app; the shots need the window in front too.
        let _front = self.foreground(cx, "Settings › MCP's scroll").await?;
        cx.update(|cx| {
            if shots.is_some() {
                settings::update(cx, |s| {
                    s.appearance.interface_language = InterfaceLanguage::ZhCn
                });
            }
            if !settings::get(cx).mcp_host {
                crate::shell::mcp_host::set_enabled(true, cx);
            }
        });
        let width = self.with_window(cx, |_, window, _| f32::from(window.viewport_size().width))?;
        self.resize_to(cx, width, SHORT_HEIGHT).await?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::Mcp), window, cx)
            })
        })?;

        // The service starts (or says it cannot) and the page draws; the
        // section comes once what stands above it has.
        let mut island = None;
        let mut layout = Value::Null;
        for _ in 0..240 {
            island = cx.update(|cx| {
                let dialog = self.shell.read(cx).settings.clone()?;
                dialog.read(cx).synara_island(cx)
            });
            if let Some(island) = &island {
                layout = self.evaluate(cx, island, LAYOUT).await;
                if !layout["section"].is_null() || layout["frameShown"] == true {
                    // The frame takes its page's height a moment after it draws.
                    self.real_time(cx, Duration::from_millis(1500), "frame takes page height")
                        .await;
                    layout = self.evaluate(cx, island, LAYOUT).await;
                    break;
                }
            }
            self.real_time(cx, Duration::from_millis(250), "poll for island layout")
                .await;
        }
        let Some(island) = island else {
            steps.check(
                "Settings › MCP draws its page in Synara's island",
                false,
                json!({}),
            );
            return Ok(());
        };
        // The page keeps its scroll while Settings is open, and an earlier
        // module may have left it scrolled (a search's reveal).
        let layout = self.scroll_mcp_page(cx, &island, 0.).await;
        if shots.is_some() {
            self.composited_shot(cx, "settings-mcp-scroll-top").await?;
        }

        let max_scroll = layout["maxScroll"].as_f64().unwrap_or(0.);
        let scrolled = self.scroll_mcp_page(cx, &island, max_scroll).await;
        if shots.is_some() {
            self.composited_shot(cx, "settings-mcp-scroll-bottom")
                .await?;
        }

        let top = |layout: &Value, part: &str| layout[part]["top"].as_f64();
        let scroll_top = |layout: &Value| layout["scrollTop"].as_f64().unwrap_or(0.);
        let moved = scroll_top(&scrolled) - scroll_top(&layout);
        let below_above = top(&layout, "section")
            .zip(layout["above"]["bottom"].as_f64())
            .is_some_and(|(section, above)| section >= above - SLACK);
        let follows = top(&layout, "section")
            .zip(top(&scrolled, "section"))
            .is_some_and(|(before, after)| (before - after - moved).abs() <= SLACK);
        steps.check(
            "Settings › MCP's terminal tools section is in the page's one scroll, under the connections, and moves as far as the page scrolls",
            layout["inScroll"] == true && below_above && max_scroll > 0. && moved > 0. && follows,
            json!({
                "at_top": layout,
                "at_bottom": scrolled,
                "below_what_is_above": below_above,
                "moved_with_scroll": follows,
            }),
        );
        Ok(())
    }

    /// Scroll MCP's page to `top` and read its layout there.
    async fn scroll_mcp_page(
        &self,
        cx: &mut AsyncApp,
        island: &gpui::Entity<lattice_webview::Island>,
        top: f64,
    ) -> Value {
        self.evaluate(
            cx,
            island,
            &format!(
                "(() => {{ document.querySelector('[data-slot=\"scroll-area-viewport\"]').scrollTop = {top}; \
                 return JSON.stringify(true); }})()"
            ),
        )
        .await;
        self.flushed(cx).await;
        self.evaluate(cx, island, LAYOUT).await
    }
}
