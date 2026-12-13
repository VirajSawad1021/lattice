#![cfg(target_os = "macos")]
//! An outside agent over the MCP host, with several projects open
//! (`mcp/`, `shell/mcp_host/`), through the real socket and the real bridge:
//!
//! - the PDF's selection and the sheet's selected cells are readable;
//! - with two windows, one holding two project tabs, `list_open` lists every
//!   window, project and open document, and says which is in front;
//! - a call that names the project in the background tab reads its
//!   annotations, and is told the rest of it is not on screen;
//! - a call that names no project follows the window used last;
//! - a project that is not open is refused;
//! - a reveal opens the file in the window that shows the project;
//! - two clients are listed in the title bar, and Disconnect cuts off one;
//! - a bridge registered once finds the app again after it restarts.
//!
//! With `LATTICE_E2E_SHOTS=DIR` the window is saved with two clients
//! connected as `mcp-clients.png`.

mod bridge;
mod clients;

use std::{
    os::unix::fs::PermissionsExt as _,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context as _, Result};
use gpui::{AppContext as _, AsyncApp, Focusable as _};
use lattice_i18n::t;
use lattice_ui::components::{menu_snapshot, record_menus};
use serde_json::{Value, json};

use self::clients::{Client, Conn};
use super::{Steps, drops::PointerStep};
use crate::{
    mcp::session,
    native,
    scenario::Run,
    shell::{Shell, mcp_host},
};

const SHEET: &str = include_str!(
    "../../../../../../../src-tauri/templates/tutorial/attention-results.lattice-sheet"
);

impl Run {
    /// One tool call, run off the main thread: the host answers on it.
    pub(in crate::scenario::e2e) async fn mcp_tool(
        &self,
        cx: &mut AsyncApp,
        client: &Client,
        tool: &str,
        arguments: Value,
    ) -> (bool, Value) {
        let client = client.clone();
        let tool = tool.to_string();
        let done = cx
            .background_spawn(async move {
                let mut conn = client.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                conn.tool(&tool, &arguments)
            })
            .await;
        done.unwrap_or_else(|error| (true, json!({ "io": format!("{error:#}") })))
    }

    pub(in crate::scenario::e2e) async fn mcp_connect(
        &self,
        cx: &mut AsyncApp,
        name: &'static str,
    ) -> Result<Client> {
        let data = crate::structured::resources::app_dirs().data;
        let file = session::read(&session::path_in(&data)).map_err(anyhow::Error::msg)?;
        let conn = cx
            .background_spawn(async move { Conn::open(&file.socket, &file.token, name) })
            .await?;
        Ok(Arc::new(Mutex::new(conn)))
    }

    async fn mcp_shot(&self, cx: &mut AsyncApp, name: &str) {
        let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") else {
            return;
        };
        self.flushed(cx).await;
        let path = Path::new(&dir).join(format!("{name}.png"));
        if let Err(error) = self.capture(cx, &path.to_string_lossy()).await {
            log::warn!("no shot {name}: {error:#}");
        }
    }

    async fn mcp_projects(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        let was_on = cx.update(|cx| crate::settings::get(cx).mcp_host);
        cx.update(|cx| mcp_host::set_enabled(true, cx));
        self.real_time(cx, Duration::from_millis(300), "bridge server starts")
            .await;
        let result = self.mcp_projects_steps(cx, steps, root).await;
        cx.update(|cx| mcp_host::set_enabled(was_on, cx));
        result
    }

    async fn mcp_projects_steps(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let data = crate::structured::resources::app_dirs().data;
        let file = session::read(&session::path_in(&data)).map_err(anyhow::Error::msg)?;
        let mode = std::fs::metadata(session::path_in(&data))?
            .permissions()
            .mode()
            & 0o777;
        steps.check(
            "the host writes its session file for its owner alone",
            mode == 0o600 && file.pid == std::process::id(),
            json!({ "mode": format!("{mode:o}"), "pid": file.pid }),
        );

        let agent = self.mcp_connect(cx, "e2e-agent").await?;
        let other = self.mcp_connect(cx, "e2e-other").await?;
        let first = cx
            .update(|cx| self.shell.read(cx).root(cx))
            .context("a project")?;
        let first_key = first.to_string_lossy().into_owned();

        // The PDF's selection, with the PDF in focus.
        self.open(cx, &root.join("main.tex"), Some(1))?;
        self.wait_for_pdf(cx).await;
        self.with_window(cx, |shell, window, cx| {
            let panel = shell.read(cx).pdf().clone();
            let view = panel.read(cx).live_view().clone();
            view.update(cx, |view, cx| view.select((0, 0), (0, 40), cx));
            let focus = panel.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        })?;
        self.real_time(
            cx,
            Duration::from_millis(300),
            "PDF focus and selection reach the host's surface state",
        )
        .await;
        let (refused, selection) = self.mcp_tool(cx, &agent, "read_selection", json!({})).await;
        steps.check(
            "read_selection returns the text selected in the PDF, from the PDF surface",
            !refused
                && selection["source"] == "pdf"
                && selection["surface"] == "pdf"
                && selection["text"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
            json!({ "selection": selection }),
        );
        self.with_window(cx, |shell, _, cx| {
            let view = shell.read(cx).pdf().read(cx).live_view().clone();
            view.update(cx, |view, cx| view.select((0, 0), (0, 0), cx));
        })?;

        // The selected cell of a sheet in front, with its value.
        let sheet = root.join("e2e-mcp.lattice-sheet");
        std::fs::write(&sheet, SHEET)?;
        if let Some((panel, island)) = self
            .open_structured(cx, &sheet, Duration::from_secs(40))
            .await?
        {
            if let Some(bounds) = cx.update(|cx| island.read(cx).bounds(cx)) {
                let native = self.native(cx)?;
                native::send_click(native, bounds.center())?;
                self.flushed(cx).await;
            }
            let (refused, selected) = self.mcp_tool(cx, &agent, "read_selection", json!({})).await;
            let cell = &selected["sheet"];
            let expected = expected_cell(cell["range"].as_str().unwrap_or_default());
            steps.check(
                "read_selection returns the cell selected in a sheet with the value the file holds there",
                !refused
                    && selected["kind"] == "sheet"
                    && cell["values"][0][0] == expected
                    && cell["sheet"].is_string(),
                json!({ "selected": selected, "expected": expected }),
            );
            let (refused, open) = self.mcp_tool(cx, &agent, "list_open", json!({})).await;
            let documents = open["windows"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|window| window["projects"].as_array().into_iter().flatten())
                .filter(|project| project["onScreen"] == true)
                .flat_map(|project| project["documents"].as_array().into_iter().flatten())
                .map(|document| {
                    (
                        document["path"].as_str().unwrap_or_default().to_string(),
                        document["kind"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect::<Vec<_>>();
            steps.check(
                "list_open lists the open documents of every kind with their kind, a sheet beside a LaTeX file",
                !refused
                    && documents.contains(&("e2e-mcp.lattice-sheet".to_string(), "sheet".to_string()))
                    && documents.contains(&("main.tex".to_string(), "latex".to_string())),
                json!({ "documents": documents }),
            );
            self.close_panel(cx, &panel).await?;
        } else {
            steps.check("a sheet opens for the MCP check", false, json!({}));
        }
        std::fs::remove_file(&sheet).ok();
        self.open(cx, &root.join("main.tex"), Some(1))?;

        // A note in the first project, read from disk once it is a background
        // tab.
        let notes = root.join(".research/annotations.json");
        let kept = std::fs::read_to_string(&notes).ok();
        std::fs::create_dir_all(root.join(".research"))?;
        std::fs::write(
            &notes,
            json!({ "schemaVersion": 2, "annotations": [{
                "id": "e2e-note", "number": 1, "path": "main.tex", "from": 0, "to": 14,
                "quote": "\\documentclass", "prefix": "", "suffix": "", "body": "Check the class.",
                "authorId": "a", "authorName": "Ada", "resolved": false, "replies": [],
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
            }], "rounds": [] })
            .to_string(),
        )?;

        // Two windows, one with two project tabs: the first project is the
        // background tab of this window, the second project is in front, and
        // a third project is alone in a window of its own, used last.
        let second_root = root.with_file_name("mcp-second-project");
        let third_root = root.with_file_name("mcp-third-project");
        for dir in [&second_root, &third_root] {
            std::fs::create_dir_all(dir)?;
            std::fs::write(
                dir.join("main.tex"),
                "\\documentclass{article}\n\\begin{document}\nLine two.\n\\end{document}\n",
            )?;
        }
        let second_root = second_root.canonicalize()?;
        let third_root = third_root.canonicalize()?;
        self.with_window(cx, {
            let second_root = second_root.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| shell.open_project(second_root, window, cx))
            }
        })?;
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell.read(cx).root(cx).as_deref() == Some(second_root.as_path())
        })
        .await;
        let _foreground = self
            .foreground(cx, "two windows' projects over MCP")
            .await?;
        let (window, shell) = cx.update(|cx| Shell::open_window(Some(third_root.clone()), cx))?;
        let there = self.for_window(shell, window);
        there
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                shell.read(cx).root(cx).as_deref() == Some(third_root.as_path())
            })
            .await;
        there.flushed(cx).await;
        let _there_foreground = there.foreground(cx, "the second window in front").await?;

        let (refused, listed) = self.mcp_tool(cx, &agent, "list_open", json!({})).await;
        let windows = listed["windows"].as_array().cloned().unwrap_or_default();
        let projects: Vec<(String, bool, bool)> = windows
            .iter()
            .flat_map(|window| {
                let front = window["lastUsed"].as_bool().unwrap_or(false);
                window["projects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(move |project| {
                        (
                            project["root"].as_str().unwrap_or_default().to_string(),
                            project["onScreen"].as_bool().unwrap_or(false),
                            front,
                        )
                    })
            })
            .collect();
        let has = |path: &Path, shown: bool| {
            projects
                .iter()
                .any(|(root, is_shown, _)| Path::new(root) == path && *is_shown == shown)
        };
        steps.check(
            "list_open lists both windows and all three projects, the tab on screen in each window marked, and the window used last in front",
            !refused
                && windows.len() == 2
                && projects.len() == 3
                && has(&first, false)
                && has(&second_root, true)
                && has(&third_root, true)
                && projects
                    .iter()
                    .any(|(root, _, front)| Path::new(root) == third_root && *front),
            json!({ "listed": listed }),
        );

        let (refused, notes_listed) = self
            .mcp_tool(
                cx,
                &agent,
                "list_annotations",
                json!({ "project": first_key }),
            )
            .await;
        steps.check(
            "a call naming the background tab's project lists its annotations",
            !refused
                && notes_listed["count"] == 1
                && notes_listed["annotations"][0]["id"] == "e2e-note"
                && notes_listed["annotations"][0]["line"] == 1,
            json!({ "listed": notes_listed }),
        );
        let (refused, background) = self
            .mcp_tool(
                cx,
                &agent,
                "read_selection",
                json!({ "project": first_key }),
            )
            .await;
        steps.check(
            "the background tab's caret and selection are refused, naming it a background tab",
            refused
                && background
                    .as_str()
                    .is_some_and(|text| text.contains("background tab")),
            json!({ "answer": background }),
        );
        let (refused, unknown) = self
            .mcp_tool(
                cx,
                &agent,
                "read_file",
                json!({ "project": "/nowhere", "path": "main.tex" }),
            )
            .await;
        steps.check(
            "a project that is not open is refused, with the open ones named",
            refused
                && unknown.as_str().is_some_and(|text| {
                    text.contains("no open project")
                        && text.contains(&*third_root.to_string_lossy())
                }),
            json!({ "answer": unknown }),
        );

        let (_, last) = self.mcp_tool(cx, &agent, "read_document", json!({})).await;
        steps.check(
            "a call with no project goes to the window used last and its project",
            last["project"] == "mcp-third-project",
            json!({ "answer": last }),
        );
        // Every window of a run counts as active (`GPUI_LAB_ASSUME_KEY`), and
        // a run without it cannot make a window key here (the app never
        // becomes active under the harness), so bringing a window to the
        // front changes nothing the host could follow. This is the call the
        // window's activation observer makes.
        let entity = self.shell.entity_id();
        cx.update(|cx| mcp_host::window_used(entity, cx));
        let (_, now) = self.mcp_tool(cx, &agent, "read_document", json!({})).await;
        steps.check(
            "after the first window is used, a call with no project follows it, to the tab in front there",
            now["project"] == "mcp-second-project",
            json!({ "answer": now }),
        );

        let (refused, revealed) = self
            .mcp_tool(
                cx,
                &agent,
                "reveal",
                json!({ "project": second_root.to_string_lossy(), "path": "main.tex", "line": 3 }),
            )
            .await;
        let (_, document) = self
            .mcp_tool(
                cx,
                &agent,
                "read_document",
                json!({ "project": second_root.to_string_lossy() }),
            )
            .await;
        steps.check(
            "reveal opens the file at its line in the window that shows the project",
            !refused && document["path"] == "main.tex" && document["caret"]["line"] == 3,
            json!({ "revealed": revealed, "document": document }),
        );

        // Writes land in the project a call names, and nowhere else. The
        // second project is on screen in this window with main.tex open; the
        // first is a background tab.
        let rewritten =
            "\\documentclass{article}\n\\begin{document}\nWritten over MCP.\n\\end{document}\n";
        let (refused_front, _) = self
            .mcp_tool(
                cx,
                &agent,
                "write_file",
                json!({ "project": "mcp-second-project", "path": "main.tex", "content": rewritten }),
            )
            .await;
        let (refused_back, _) = self
            .mcp_tool(
                cx,
                &agent,
                "write_file",
                json!({ "project": first_key, "path": "chapters/over-mcp.tex", "content": "background" }),
            )
            .await;
        let mut editor_text = Value::Null;
        for _ in 0..24 {
            self.real_time(cx, Duration::from_millis(250), "poll the editor text again")
                .await;
            let (_, document) = self
                .mcp_tool(
                    cx,
                    &agent,
                    "read_document",
                    json!({ "project": "mcp-second-project" }),
                )
                .await;
            editor_text = document["text"].clone();
            if editor_text == rewritten {
                break;
            }
        }
        let on_disk = |dir: &Path, name: &str| std::fs::read_to_string(dir.join(name)).ok();
        steps.check(
            "write_file puts the text in the named project's folder only, and the open editor takes it in",
            !refused_front
                && !refused_back
                && on_disk(&second_root, "main.tex").as_deref() == Some(rewritten)
                && editor_text == rewritten
                && on_disk(&first, "chapters/over-mcp.tex").as_deref() == Some("background")
                && !second_root.join("chapters/over-mcp.tex").exists()
                && !third_root.join("chapters/over-mcp.tex").exists()
                && on_disk(&third_root, "main.tex").is_some_and(|text| !text.contains("Written over MCP")),
            json!({ "editor": editor_text }),
        );
        std::fs::remove_file(first.join("chapters/over-mcp.tex")).ok();
        let bib_before = std::fs::read_to_string(first.join("references.bib")).ok();
        let research_before =
            std::fs::read_to_string(first.join(".research/annotations.json")).ok();
        let mut refusals = Vec::new();
        for path in [
            "references.bib",
            ".research/annotations.json",
            ".RESEARCH/annotations.json",
            "../outside-mcp.tex",
        ] {
            let (refused, _) = self
                .mcp_tool(
                    cx,
                    &agent,
                    "write_file",
                    json!({ "project": first_key, "path": path, "content": "overwritten" }),
                )
                .await;
            refusals.push((path, refused));
        }
        self.real_time(
            cx,
            Duration::from_millis(500),
            "refused writes change nothing",
        )
        .await;
        steps.check(
            "write_file refuses a bibliography, .research in any case and a path outside the project, and changes nothing",
            refusals.iter().all(|(_, refused)| *refused)
                && std::fs::read_to_string(first.join("references.bib")).ok() == bib_before
                && std::fs::read_to_string(first.join(".research/annotations.json")).ok() == research_before
                && !first.parent().is_some_and(|parent| parent.join("outside-mcp.tex").exists()),
            json!({ "refusals": refusals }),
        );

        // An outside agent makes a table and a board as the Agent panel does:
        // the second project is the one on screen.
        let on_screen = "mcp-second-project";
        let (made_sheet, _) = self
            .mcp_tool(
                cx,
                &agent,
                "create_document",
                json!({ "project": on_screen, "path": "made.lattice-sheet" }),
            )
            .await;
        let (set_failed, _) = self
            .mcp_tool(
                cx,
                &agent,
                "edit_document",
                json!({ "project": on_screen, "path": "made.lattice-sheet", "action": "batch_update",
                    "args": { "operations": [{ "type": "set_values", "range": "A1:B2", "values": [["k", "v"], ["x", 2]] }] } }),
            )
            .await;
        let (read_failed, read) = self
            .mcp_tool(
                cx,
                &agent,
                "edit_document",
                json!({ "project": on_screen, "path": "made.lattice-sheet", "action": "read", "args": { "range": "A1:B2" } }),
            )
            .await;
        let (made_board, _) = self
            .mcp_tool(
                cx,
                &agent,
                "create_document",
                json!({ "project": on_screen, "path": "made.excalidraw" }),
            )
            .await;
        let (shape_failed, _) = self
            .mcp_tool(
                cx,
                &agent,
                "edit_document",
                json!({ "project": on_screen, "path": "made.excalidraw", "action": "create",
                    "args": { "shapes": [{ "type": "rectangle", "x": 0, "y": 0, "width": 120, "height": 60, "text": "idea" }] } }),
            )
            .await;
        let (list_failed, listed) = self
            .mcp_tool(
                cx,
                &agent,
                "edit_document",
                json!({ "project": on_screen, "path": "made.excalidraw", "action": "list" }),
            )
            .await;
        let text_of = |value: &Value| value.to_string();
        steps.check(
            "create_document and edit_document make a table and a board in the project on screen, and read back what was put in",
            !made_sheet
                && !set_failed
                && !read_failed
                && text_of(&read).contains("x")
                && !made_board
                && !shape_failed
                && !list_failed
                && text_of(&listed).contains("idea")
                && second_root.join("made.lattice-sheet").is_file()
                && second_root.join("made.excalidraw").is_file(),
            json!({ "read": read, "listed": listed }),
        );

        // Two clients, listed in the title bar, one cut off.
        let names: Vec<String> = cx.update(|cx| {
            mcp_host::clients(cx)
                .iter()
                .map(|client| client.label())
                .collect()
        });
        self.mcp_shot(cx, "mcp-clients").await;
        cx.update(record_menus);
        // Press the plug button, then Disconnect on the row naming e2e-other.
        let button = cx.update(|_| {
            lattice_ui::parity::regions()
                .get("titlebar/mcp-clients")
                .and_then(|region| region.bounds)
        });
        let wanted = t!("Disconnect {name}", name = "e2e-other").to_string();
        let mut row = None;
        if let Some(button) = button {
            self.pointer(cx, PointerStep::Move, button.center()).await?;
            self.pointer(cx, PointerStep::Down, button.center()).await?;
            self.pointer(cx, PointerStep::Up, button.center()).await?;
            self.flushed(cx).await;
            row = cx.update(|cx| {
                menu_snapshot(&wanted, cx).and_then(|menu| {
                    menu.rows
                        .into_iter()
                        .find(|(_, label, _)| *label == wanted)
                        .map(|(_, _, bounds)| bounds.center())
                })
            });
            if let Some(row) = row {
                // The pointer on the row takes the button's tooltip away
                // from the menu's top edge before the picture.
                self.pointer(cx, PointerStep::Move, row).await?;
                self.flushed(cx).await;
                self.mcp_shot(cx, "mcp-clients-menu").await;
                self.pointer(cx, PointerStep::Down, row).await?;
                self.pointer(cx, PointerStep::Up, row).await?;
            }
        }
        self.flushed(cx).await;
        let (cut, _) = self.mcp_tool(cx, &other, "list_open", json!({})).await;
        let (refused, _) = self.mcp_tool(cx, &agent, "list_open", json!({})).await;
        let after: Vec<String> = cx.update(|cx| {
            mcp_host::clients(cx)
                .iter()
                .map(|client| client.label())
                .collect()
        });
        steps.check(
            "two clients are listed by name, and Disconnect cuts one off while the other keeps working",
            names.contains(&"e2e-agent".to_string())
                && names.contains(&"e2e-other".to_string())
                && cut
                && !refused
                && after == ["e2e-agent"],
            json!({ "before": names, "after": after, "button": button.is_some(), "row": row.is_some() }),
        );

        self.mcp_bridge(cx, steps, &second_root).await?;

        // Back to the run's own project in this window.
        let notes_back = kept;
        match notes_back {
            Some(text) => std::fs::write(&notes, text)?,
            None => {
                std::fs::remove_file(&notes).ok();
            }
        }
        self.with_window(cx, {
            let second_root = second_root.clone();
            move |shell, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.close_project(&second_root, window, cx)
                })
            }
        })?;
        self.flushed(cx).await;
        there.with_window(cx, |_, window, _| window.remove_window())?;
        self.flushed(cx).await;
        for dir in [&second_root, &third_root] {
            std::fs::remove_dir_all(dir).ok();
        }
        Ok(())
    }
}

/// What the tutorial sheet holds at the first cell of `range` (`B3:C4`), read
/// from its file as the sheet's own format keeps it.
fn expected_cell(range: &str) -> Value {
    let first = range.split(':').next().unwrap_or_default();
    let letters: String = first
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect();
    let digits: String = first.chars().skip(letters.len()).collect();
    let column = letters.bytes().fold(0usize, |total, letter| {
        total * 26 + usize::from(letter - b'A') + 1
    }) - 1;
    let row = digits.parse::<usize>().unwrap_or(1) - 1;
    let file: Value = serde_json::from_str(SHEET).unwrap_or_default();
    let sheet = &file["workbook"]["sheets"];
    sheet
        .as_object()
        .and_then(|sheets| sheets.values().next())
        .map(|sheet| sheet["cellData"][row.to_string()][column.to_string()]["v"].clone())
        .unwrap_or(Value::Null)
}

/// This file's registration as the e2e module `mcp_projects` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 104,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/mcp/",
        "gpui/crates/lattice-gpui/src/shell/mcp_host/",
        "gpui/crates/lattice-gpui/src/titlebar/mcp_clients.rs",
        "gpui/crates/lattice-gpui/src/bin/lattice-mcp-bridge.rs",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.mcp_projects(cx, steps, &fixture.root)),
};
