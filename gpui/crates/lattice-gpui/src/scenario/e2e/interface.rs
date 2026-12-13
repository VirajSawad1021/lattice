//! The interface configuration (`interface.rs`), end to end, in a narrow
//! window, in English and Simplified Chinese (a dark look moves no part, so only the light one runs): hiding
//! the title bar's search field, project title and workspace switcher takes
//! them out of the title bar with nothing drawn over another or past the
//! window's edge, a recolored Project tree takes its color and Undo and
//! Reset interface put the window back, and with every place hidden Settings,
//! the command palette and Reset interface are still there.
//!
//! The run keeps no state folder, so the config lives in memory here; the
//! file's bytes and the watcher are the unit tests' (`lattice-settings`'s
//! `interface::rules_tests`).
//!
//! With `LATTICE_E2E_SHOTS=DIR` (macOS) it saves the window at each look.

#![cfg(target_os = "macos")]

use anyhow::Result;
use gpui::AsyncApp;
use lattice_settings::{
    InterfaceLanguage,
    interface::{ANCHORS, Actor, RegionColor},
};
use lattice_ui::{ActiveLattice as _, Appearance, LatticeTheme};
use serde_json::json;

use super::{Fixture, Steps};
use crate::{interface, scenario::Run, settings};

const NARROW: f32 = 720.;

impl Run {
    async fn interface_config(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        _fixture: &Fixture,
    ) -> Result<()> {
        lattice_ui::parity::enable();
        let before = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let height = f32::from(before.height);
        let reached = self.resize_to(cx, NARROW, height).await?;
        let looks = [
            (
                "light, English",
                Appearance::Light,
                InterfaceLanguage::En,
                "light",
            ),
            (
                "light, Simplified Chinese",
                Appearance::Light,
                InterfaceLanguage::ZhCn,
                "zh-light",
            ),
        ];
        cx.update(|cx| {
            // Hidden until shown, so the scenario shows it first and the
            // change under test has a switcher to hide.
            interface::edit(
                Actor::Settings,
                vec![(
                    lattice_settings::interface::hide_target("titlebar.workspaces"),
                    lattice_settings::interface::Setting::Hidden(false),
                )],
                cx,
            );
        });
        self.settle_titlebar(cx).await?;
        let hidden_ids = ["titlebar.search", "titlebar.project", "titlebar.workspaces"];
        for (name, appearance, language, shot) in looks {
            cx.update(|cx| {
                LatticeTheme::set_appearance(appearance, cx);
                settings::update_appearance(cx, |a| a.interface_language = language);
            });
            self.settle_titlebar(cx).await?;
            let default_parts = self.titlebar_parts(cx);
            self.narrow_shot(cx, &format!("interface-{shot}-default"))
                .await;

            let default_tree = cx.update(|cx| cx.palette().project_tree());
            cx.update(|cx| {
                interface::edit(
                    Actor::Settings,
                    hidden_ids
                        .iter()
                        .map(|id| {
                            (
                                lattice_settings::interface::hide_target(id),
                                lattice_settings::interface::Setting::Hidden(true),
                            )
                        })
                        .chain([(
                            lattice_settings::interface::color_target("project_tree"),
                            lattice_settings::interface::Setting::Color(RegionColor {
                                light: Some(0xE3EEF9),
                                dark: Some(0x18273A),
                            }),
                        )])
                        .collect(),
                    cx,
                );
            });
            self.settle_titlebar(cx).await?;
            self.narrow_shot(cx, &format!("interface-{shot}-hidden"))
                .await;
            let parts = self.titlebar_parts(cx);
            let tree = cx.update(|cx| cx.palette().project_tree());
            let overlaps = overlapping(&parts);
            let outside: Vec<_> = parts
                .iter()
                .filter(|(_, l, r)| *l < -0.5 || *r > reached + 0.5)
                .map(|(name, _, _)| name.clone())
                .collect();
            let has = |list: &[(String, f32, f32)], part: &str| {
                list.iter().any(|(name, _, _)| name == part)
            };
            steps.check(
                &format!(
                    "a {}px window ({name}): hiding the search field and the project title takes them out of the title bar, nothing is drawn over another or past the edge, and the Project tree takes its color",
                    reached as u32
                ),
                has(&default_parts, "titlebar/search")
                    && has(&default_parts, "titlebar/project")
                    && !has(&parts, "titlebar/search")
                    && !has(&parts, "titlebar/project")
                    && overlaps.is_empty()
                    && outside.is_empty()
                    && tree != default_tree,
                json!({ "default": default_parts, "hidden": parts, "overlaps": overlaps, "outside": outside }),
            );

            // Undo takes back the one change that did all of it.
            cx.update(|cx| interface::undo(cx));
            self.settle_titlebar(cx).await?;
            let restored = self.titlebar_parts(cx);
            let tree_back = cx.update(|cx| cx.palette().project_tree());
            steps.check(
                &format!("({name}) Undo shows the places and takes the Project tree's color off"),
                has(&restored, "titlebar/search")
                    && has(&restored, "titlebar/project")
                    && tree_back == default_tree,
                json!({ "restored": restored }),
            );
        }

        // Everything hidden, then the ways back.
        cx.update(|cx| {
            let all = ANCHORS
                .iter()
                .filter(|anchor| anchor.may_hide)
                .map(|anchor| {
                    (
                        lattice_settings::interface::hide_target(anchor.id),
                        lattice_settings::interface::Setting::Hidden(true),
                    )
                })
                .collect();
            interface::edit(Actor::Settings, all, cx);
        });
        self.settle_titlebar(cx).await?;
        self.narrow_shot(cx, "interface-all-hidden").await;
        let (ways, commands) = cx.update(|cx| {
            let ways: Vec<bool> = ["way.settings", "way.palette", "way.reset_interface"]
                .iter()
                .map(|id| interface::is_hidden(id, cx))
                .collect();
            let shell = self.shell.read(cx);
            let context = shell.command_context(cx);
            let ids: Vec<String> = crate::shell::commands::commands(&context)
                .into_iter()
                .map(|command| command.id.to_string())
                .collect();
            (ways, ids)
        });
        let parts = self.titlebar_parts(cx);
        let wanted = [
            "settings",
            "reset-interface",
            "customize-interface",
            "history",
            "open-git",
            "toggle-track-changes",
        ];
        let missing: Vec<&str> = wanted
            .into_iter()
            .filter(|id| !commands.iter().any(|command| command == id))
            .collect();
        steps.check(
            "with every place hidden: Settings, the command palette and Reset interface are not hidden, and the palette still has Open settings, Reset interface, Git, Track changes and Project history",
            ways == [false, false, false] && missing.is_empty() && overlapping(&parts).is_empty(),
            json!({ "ways_hidden": ways, "missing": missing, "parts": parts }),
        );

        cx.update(|cx| interface::reset_all(Actor::Menu, cx));
        self.settle_titlebar(cx).await?;
        let reset = self.titlebar_parts(cx);
        let none_hidden = cx.update(|cx| {
            ANCHORS
                .iter()
                .all(|anchor| interface::is_hidden(anchor.id, cx) == anchor.default_hidden)
        });
        steps.check(
            "Reset interface shows everything again except the places hidden by default",
            none_hidden && reset.iter().any(|(name, _, _)| name == "titlebar/search"),
            json!({ "parts": reset }),
        );

        // Back to the window the later steps expect.
        self.resize_to(cx, f32::from(before.width), height).await?;
        cx.update(|cx| {
            LatticeTheme::set_appearance(Appearance::Light, cx);
            settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::En);
        });
        self.flushed(cx).await;
        self.interface_by_agent(cx, steps).await
    }

    /// LATT-152: what an agent's tool call does to the window. The call is
    /// the one the MCP host and the Agent's panel both make: asked to hide
    /// the Git and history buttons and remove the workspace switcher, it
    /// does both as one change signed by the agent, refuses a way back, and
    /// `interface_undo` brings both back.
    async fn interface_by_agent(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        use crate::mcp::{
            tools::{self, Answer, Native},
            world::World,
        };
        let run = |tool: &str, args: serde_json::Value, cx: &mut AsyncApp| {
            let answer = tools::call(&World::default(), tool, &args);
            cx.update(|cx| match answer {
                Ok(Answer::Host(call)) => match Native::of(&call) {
                    Some(Native::Interface(call)) => interface::agent::run(call, "claude-code", cx),
                    _ => Err("not an interface call".to_string()),
                },
                Ok(_) => Err("not an interface call".to_string()),
                Err(error) => Err(error),
            })
        };
        let width = |parts: &[(String, f32, f32)], name: &str| {
            parts
                .iter()
                .find(|(part, _, _)| part == name)
                .map(|(_, left, right)| right - left)
        };
        cx.update(|cx| {
            // Hidden until shown, so the scenario shows it first and the
            // change under test has a switcher to hide.
            interface::edit(
                Actor::Settings,
                vec![(
                    lattice_settings::interface::hide_target("titlebar.workspaces"),
                    lattice_settings::interface::Setting::Hidden(false),
                )],
                cx,
            );
        });
        self.settle_titlebar(cx).await?;
        let shown = self.titlebar_parts(cx);
        let map = run("interface_map", json!({}), cx).map_err(anyhow::Error::msg)?;
        let refused = run("interface_change", json!({ "hide": ["way.settings"] }), cx);
        let changed = run(
            "interface_change",
            json!({ "hide": ["titlebar.git", "titlebar.history", "titlebar.workspaces"] }),
            cx,
        )
        .map_err(anyhow::Error::msg)?;
        self.settle_titlebar(cx).await?;
        let hidden = self.titlebar_parts(cx);
        let by = cx.update(|cx| {
            interface::model(cx)
                .history
                .last()
                .map(|entry| interface::actor_label(&entry.by))
        });
        steps.check(
            "an agent's interface_change hides the Git and history buttons and the workspace switcher in one change signed by the agent, and refuses to hide Settings",
            width(&shown, "titlebar/workspace").is_some()
                && width(&hidden, "titlebar/workspace").is_none()
                && width(&hidden, "titlebar/tools") < width(&shown, "titlebar/tools")
                && changed["changed"] == true
                && refused.is_err()
                && map["places"].as_array().is_some_and(|places| places.len() > 10)
                && by.as_deref() == Some("claude-code, an outside agent"),
            json!({ "shown": shown, "hidden": hidden, "by": by, "answer": changed }),
        );
        let undone = run("interface_undo", json!({}), cx).map_err(anyhow::Error::msg)?;
        self.settle_titlebar(cx).await?;
        let back = self.titlebar_parts(cx);
        steps.check(
            "interface_undo brings the buttons and the workspace switcher back",
            undone["changed"] == true
                && width(&back, "titlebar/workspace").is_some()
                && width(&back, "titlebar/tools") == width(&shown, "titlebar/tools"),
            json!({ "back": back, "answer": undone }),
        );
        Ok(())
    }

    /// The title bar's parts as last drawn, left to right.
    pub(super) fn titlebar_parts(&self, _cx: &mut AsyncApp) -> Vec<(String, f32, f32)> {
        let mut parts: Vec<(String, f32, f32)> = lattice_ui::parity::regions()
            .iter()
            .filter(|(name, _)| name.starts_with("titlebar/"))
            .filter_map(|(name, region)| {
                let bounds = region.bounds?;
                Some((
                    name.to_string(),
                    f32::from(bounds.left()),
                    f32::from(bounds.right()),
                ))
            })
            .collect();
        parts.sort_by(|a, b| a.1.total_cmp(&b.1));
        parts
    }
}

fn overlapping(parts: &[(String, f32, f32)]) -> Vec<String> {
    parts
        .windows(2)
        .filter(|pair| pair[0].2 > pair[1].1 + 0.5)
        .map(|pair| format!("{} over {}", pair[0].0, pair[1].0))
        .collect()
}

/// This file's registration as the e2e module `interface` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 111,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/interface",
        "gpui/crates/lattice-settings/src/interface",
        "gpui/crates/lattice-gpui/src/titlebar",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.interface_config(cx, steps, fixture)),
};
