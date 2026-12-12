//! Folders outside the project the Agent may read (`agent/surface/read_folders.rs`,
//! lattice-core's `agent_read_folders.rs`, Settings › Agent › Display), in a
//! second window on a project of its own:
//!
//! - The Agent's `request_folder_access` for a file outside the project asks
//!   about the folder that holds it, with the Agent's reason, and Always
//!   Allow for This Project grants it: the project's list and the Agent's
//!   page have it, and asking again answers without the dialog.
//! - Allow Once and Don't Allow grant nothing; a refusal is remembered, so
//!   the Agent asking again does not ask the writer again.
//! - Settings › Agent › Display lists the folder, and Remove takes it off.
//!
//! With `LATTICE_E2E_SHOTS=DIR` (and the `offscreen-shots` feature) it saves
//! the question and the Settings list in English and in Simplified Chinese.

use std::time::Duration;

use anyhow::Result;
use gpui::AsyncApp;
use lattice_core::project;
use lattice_settings::{InterfaceLanguage, SettingsTab};
use serde_json::json;

use super::super::Steps;
use crate::{scenario::Run, settings, shell::Shell};

impl Run {
    pub(super) async fn agent_read_folders(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let base = scratch.path().canonicalize()?;
        let paper = base.join("Paper");
        std::fs::create_dir_all(&paper)?;
        std::fs::write(paper.join("main.tex"), "\\documentclass{article}\n")?;
        project::open(&paper).map_err(anyhow::Error::msg)?;
        let zotero = base.join("Zotero/storage/XZNA6DVR");
        std::fs::create_dir_all(&zotero)?;
        std::fs::write(zotero.join("paper.pdf"), b"%PDF-1.5\n")?;
        let style = base.join("StyleSSP");
        std::fs::create_dir_all(&style)?;

        let _foreground = self
            .foreground(
                cx,
                "the Agent's folders outside the project, in a window of its own",
            )
            .await?;
        let (window, shell) = cx.update(|cx| Shell::open_window(None, cx))?;
        let second = self.for_window(shell, window);
        second.pause(cx, Duration::from_millis(300)).await;
        second.with_window(cx, {
            let paper = paper.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.open_project(paper, window, cx))
            }
        })?;
        second
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                shell.read(cx).root(cx).as_deref() == Some(paper.as_path())
            })
            .await;
        let host = cx.update(crate::confirm::install);
        let surface = cx.update(|cx| second.shell.read(cx).agent_surface(cx));
        let project = cx.update(|cx| second.shell.read(cx).project().cloned());
        let Some(project) = project else {
            steps.check("The Agent's folders: the project opened", false, json!({}));
            return Ok(());
        };
        let listed = |cx: &mut AsyncApp| cx.update(|cx| project.read(cx).read_folders().to_vec());
        let ask = |cx: &mut AsyncApp, id: u64, path: &std::path::Path| {
            let args =
                json!({ "path": path, "reason": "Read the method section.", "waitMs": 30_000 });
            cx.update(|cx| {
                surface.update(cx, |surface, cx| {
                    surface.request_folder_access(id, &args, cx)
                })
            });
        };

        ask(cx, 9_001, &zotero.join("paper.pdf"));
        let asked = second
            .wait_for(cx, Duration::from_secs(5), |_, cx| host.read(cx).is_open())
            .await;
        let (question, body) = cx.update(|cx| {
            let host = host.read(cx);
            (host.question(), host.question_body())
        });
        second.read_folders_shot(cx, "en-question").await;
        second.with_window(cx, |_, window, cx| {
            host.update(cx, |host, cx| host.choose_alternative(window, cx))
        })?;
        let granted = second
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                project.read(cx).read_folders() == [zotero.clone()]
                    && surface.read(cx).told_read_folders()
                        == [zotero.to_string_lossy().into_owned()]
            })
            .await;
        ask(cx, 9_002, &zotero.join("paper.pdf"));
        second.pause(cx, Duration::from_millis(400)).await;
        let asked_again = cx.update(|cx| host.read(cx).is_open());
        steps.check(
            "The Agent asking to read a file outside the project asks about its folder, and Always Allow grants it to the project and the Agent's page",
            asked
                && question.as_deref() == Some("Allow the Agent to read “XZNA6DVR”?")
                && body.as_deref().is_some_and(|body| {
                    body.contains(&*zotero.to_string_lossy()) && body.contains("Read the method section.")
                })
                && granted
                && !asked_again
                && project::read_folders(&paper) == [zotero.clone()],
            json!({ "question": question, "body": body, "granted": granted, "asked_again": asked_again }),
        );

        ask(cx, 9_003, &style);
        let once_asked = second
            .wait_for(cx, Duration::from_secs(5), |_, cx| host.read(cx).is_open())
            .await;
        second.with_window(cx, |_, window, cx| {
            host.update(cx, |host, cx| host.accept(window, cx))
        })?;
        second.pause(cx, Duration::from_millis(300)).await;
        ask(cx, 9_004, &style);
        let asked_after_once = second
            .wait_for(cx, Duration::from_secs(5), |_, cx| host.read(cx).is_open())
            .await;
        cx.update(|cx| host.update(cx, |host, cx| host.dismiss(cx)));
        second.pause(cx, Duration::from_millis(300)).await;
        ask(cx, 9_005, &style);
        second.pause(cx, Duration::from_millis(400)).await;
        let asked_after_denial = cx.update(|cx| host.read(cx).is_open());
        steps.check(
            "Allow Once and Don't Allow grant nothing, Allow Once asks again next time, and a refusal is not asked again",
            once_asked && asked_after_once && !asked_after_denial && listed(cx) == [zotero.clone()],
            json!({ "once_asked": once_asked, "asked_after_once": asked_after_once, "asked_after_denial": asked_after_denial }),
        );

        second.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(Some(SettingsTab::AgentDisplay), window, cx)
            })
        })?;
        second.pause(cx, Duration::from_millis(500)).await;
        let rows = cx.update(|cx| {
            second
                .shell
                .read(cx)
                .settings
                .as_ref()
                .map(|dialog| dialog.read(cx).drawn_rows())
        });
        second.read_folders_shot(cx, "en-settings").await;
        if std::env::var_os("LATTICE_E2E_SHOTS").is_some() {
            cx.update(|cx| {
                settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::ZhCn)
            });
            second.pause(cx, Duration::from_millis(300)).await;
            second.read_folders_shot(cx, "zh-settings").await;
            second.with_window(cx, |shell, _, cx| {
                shell.update(cx, |shell, cx| shell.close_settings(cx))
            })?;
            let reading = base.join("研究资料");
            std::fs::create_dir_all(&reading)?;
            ask(cx, 9_006, &reading);
            second
                .wait_for(cx, Duration::from_secs(5), |_, cx| host.read(cx).is_open())
                .await;
            second.read_folders_shot(cx, "zh-question").await;
            cx.update(|cx| host.update(cx, |host, cx| host.dismiss(cx)));
            cx.update(|cx| {
                settings::update_appearance(cx, |a| a.interface_language = InterfaceLanguage::En)
            });
        } else {
            second.with_window(cx, |shell, _, cx| {
                shell.update(cx, |shell, cx| shell.close_settings(cx))
            })?;
        }
        cx.update(|cx| {
            project.update(cx, |project, cx| {
                project.revoke_read_folder(zotero.clone(), cx)
            })
        });
        let removed = second
            .wait_for(cx, Duration::from_secs(10), |_, cx| {
                project.read(cx).read_folders().is_empty()
                    && surface.read(cx).told_read_folders().is_empty()
            })
            .await;
        steps.check(
            "Settings › Agent › Display lists the folder, and Remove takes it off the project and the Agent's page",
            rows.as_ref().is_some_and(|rows| rows.contains(&"agent-read-folders"))
                && removed
                && project::read_folders(&paper).is_empty(),
            json!({ "rows": rows, "removed": removed }),
        );

        cx.update(|cx| crate::notices::install(cx).update(cx, |stack, cx| stack.clear(cx)));
        window
            .update(cx, |_, window, _| window.remove_window())
            .ok();
        Ok(())
    }

    async fn read_folders_shot(&self, cx: &mut AsyncApp, name: &str) {
        if std::env::var_os("LATTICE_E2E_SHOTS").is_none() {
            return;
        }
        self.pause(cx, Duration::from_millis(400)).await;
        self.snapshot(cx, &format!("agent-read-folders-{name}"))
            .await;
    }
}
