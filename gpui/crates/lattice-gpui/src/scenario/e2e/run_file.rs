//! Running a code file (`src/run_file.rs`, `shell/commands/run_file_flow.rs`,
//! `terminal/panel/run.rs`): with a shell script in front the build chip's
//! command (⌘R) types the file's command into a Terminal tab named for the
//! file, shows no PDF and no "no .tex file" notice, and Stop interrupts it;
//! a second run reuses the tab; a name full of shell characters reaches the
//! program as one argument in the writer's own zsh; a document in front
//! still builds; a command the writer kept for a file replaces the default.
//! Shell scripts stand in for most languages so the check needs no
//! interpreter; one check runs a real `.py` file with the system's `python3`.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::{Fixture, Steps};
use crate::{
    scenario::Run,
    shell::commands::{EditRunCommand, RunCurrentFile, StopRun},
};

/// What the first tab named for `file` has on screen, and its key.
fn tab_text(
    shell: &gpui::Entity<crate::shell::Shell>,
    file: &str,
    cx: &gpui::App,
) -> Option<(usize, String)> {
    let panel = shell.read(cx).terminal().read(cx);
    let session = panel
        .sessions()
        .iter()
        .find(|session| session.file.as_deref() == Some(file))?;
    let text = session
        .screen
        .as_ref()?
        .read(cx)
        .terminal()
        .read(cx)
        .get_content();
    Some((session.key, text))
}

impl Run {
    async fn run_file(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        std::fs::write(root.join("hello.sh"), "echo hello-from-run-file\n")?;
        std::fs::write(
            root.join("slow.sh"),
            "trap 'echo got-interrupt; exit 130' INT\necho slow-started\nwhile true; do sleep 1; done\n",
        )?;
        let awkward = "it's a $HOME `name` (1).sh";
        std::fs::write(
            root.join(awkward),
            "printf 'args=%s first=[%s]\\n' \"$#\" \"$0\"\n",
        )?;

        // The chip, ⌘R and the palette run the file in front.
        self.open(cx, &root.join("hello.sh"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("hello.sh")
        })
        .await;
        self.flushed(cx).await;
        let runnable = cx.update(|cx| self.shell.read(cx).runnable_file(cx).is_some());
        let tabs_before = cx.update(|cx| self.shell.read(cx).terminal().read(cx).sessions().len());
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let printed = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hello.sh", cx)
                    .is_some_and(|(_, text)| text.contains("hello-from-run-file"))
            })
            .await;
        let (labels, pdf_shown) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let labels: Vec<String> = shell
                .terminal()
                .read(cx)
                .sessions()
                .iter()
                .map(|session| session.label())
                .collect();
            (labels, shell.view_on_screen("pdf", cx))
        });
        steps.check(
            "Run on a shell script types its command into a Terminal tab named for the file and raises no PDF",
            runnable
                && printed
                && labels.iter().any(|label| label == "hello.sh")
                && labels.len() == tabs_before + 1
                && !pdf_shown,
            json!({ "runnable": runnable, "printed": printed, "tabs": labels, "pdf_shown": pdf_shown }),
        );

        // The chip is back to Run once the script has ended, and a second run
        // reuses the tab.
        let ended = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                !shell
                    .read(cx)
                    .build_panel()
                    .read(cx)
                    .is_file_running("hello.sh")
            })
            .await;
        let key = cx.update(|cx| tab_text(&self.shell, "hello.sh", cx).map(|(key, _)| key));
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let twice = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hello.sh", cx)
                    .is_some_and(|(_, text)| text.matches("hello-from-run-file").count() >= 2)
            })
            .await;
        let after = cx.update(|cx| {
            (
                self.shell.read(cx).terminal().read(cx).sessions().len(),
                tab_text(&self.shell, "hello.sh", cx).map(|(key, _)| key),
            )
        });
        steps.check(
            "a finished run leaves the chip on Run, and the next run types into the same tab",
            ended && twice && after.0 == tabs_before + 1 && after.1 == key,
            json!({ "ended": ended, "ran_twice": twice, "tabs": after.0, "key": [key, after.1] }),
        );

        // Stop: SIGINT reaches the script, which says so and ends.
        self.open(cx, &root.join("slow.sh"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("slow.sh")
        })
        .await;
        self.flushed(cx).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let started = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "slow.sh", cx)
                    .is_some_and(|(_, text)| text.contains("slow-started"))
                    && shell
                        .read(cx)
                        .build_panel()
                        .read(cx)
                        .is_file_running("slow.sh")
            })
            .await;
        self.dispatch_to_shell(cx, &StopRun)?;
        let interrupted = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                tab_text(shell, "slow.sh", cx)
                    .is_some_and(|(_, text)| text.contains("got-interrupt"))
                    && !shell
                        .read(cx)
                        .build_panel()
                        .read(cx)
                        .is_file_running("slow.sh")
            })
            .await;
        steps.check(
            "while a script runs the chip reads Stop, and Stop interrupts it and returns to Run",
            started && interrupted,
            json!({ "started": started, "interrupted": interrupted }),
        );

        // A name full of shell characters is one argument in the writer's zsh.
        self.open(cx, &root.join(awkward), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some(awkward)
        })
        .await;
        self.flushed(cx).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let one_argument = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, awkward, cx)
                    .is_some_and(|(_, text)| text.contains(&format!("args=0 first=[{awkward}]")))
            })
            .await;
        steps.check(
            "a file name with quotes, spaces, a dollar sign and backticks runs as itself in the login shell",
            one_argument,
            json!({ "awkward": awkward, "ran": one_argument }),
        );

        // The writer's own command replaces the default and is kept by
        // project and path, never read from the project.
        let key_root = root.to_string_lossy().into_owned();
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.set_run_command(
                    &key_root,
                    "hello.sh",
                    Some("echo custom-for-{file}".into()),
                )
            })
        });
        self.open(cx, &root.join("hello.sh"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("hello.sh")
        })
        .await;
        self.flushed(cx).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let custom = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hello.sh", cx)
                    .is_some_and(|(_, text)| text.contains("custom-for-hello.sh"))
            })
            .await;
        let kept = cx.update(|cx| {
            crate::settings::get(cx)
                .run_command(&key_root, "hello.sh")
                .map(str::to_owned)
        });
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.set_run_command(&key_root, "hello.sh", None)
            })
        });
        let forgotten = cx.update(|cx| {
            crate::settings::get(cx)
                .run_command(&key_root, "hello.sh")
                .is_none()
        });
        steps.check(
            "a command kept for a file runs in its place, and restoring the default forgets it",
            custom && kept.as_deref() == Some("echo custom-for-{file}") && forgotten,
            json!({ "ran_custom": custom, "kept": kept, "forgotten": forgotten }),
        );

        // A document in front is not runnable: the chip builds it.
        self.open(cx, &root.join("chapters/intro.tex"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("chapters/intro.tex")
        })
        .await;
        self.flushed(cx).await;
        let document_runs = cx.update(|cx| self.shell.read(cx).runnable_file(cx).is_some());
        steps.check(
            "a .tex file in front is not run, so the chip still builds it",
            !document_runs,
            json!({ "runnable": document_runs }),
        );
        Ok(())
    }
}

/// The chip's label as drawn, from the parity probe of its text.
fn chip_label() -> Option<String> {
    let regions = lattice_ui::parity::regions();
    let text = regions.get("build-chip")?.texts.get(&0)?;
    text.content.as_ref().map(|label| label.to_string())
}

/// Whether `label` is one the chip draws for the build, never Run or Stop:
/// Build before a build or while one runs, then the last one's time
/// ("0.3 s") or Failed (`editor_status::chip_face`).
fn build_face(label: Option<&str>) -> bool {
    label.is_some_and(|label| {
        label == "Build"
            || label == "Failed"
            || label
                .strip_suffix(" s")
                .is_some_and(|seconds| seconds.parse::<f32>().is_ok())
    })
}

impl Run {
    /// Press the build chip with the pointer, as the writer does.
    async fn press_chip(&self, cx: &mut AsyncApp) -> Result<bool> {
        self.wait_for(cx, Duration::from_secs(5), |_, _| {
            lattice_ui::parity::regions()
                .get("build-chip")
                .is_some_and(|region| region.bounds.is_some())
        })
        .await;
        self.flushed(cx).await;
        let Some(bounds) = lattice_ui::parity::regions()
            .get("build-chip")
            .and_then(|region| region.bounds)
        else {
            return Ok(false);
        };
        self.click_at(cx, bounds.center())?;
        Ok(true)
    }

    /// Replace the text of the editor in front without saving it.
    fn set_front_text(&self, cx: &mut AsyncApp, text: &'static str) -> Result<()> {
        self.with_window(cx, move |shell, window, cx| {
            if let Some(panel) = shell.read(cx).active_editor() {
                panel.update(cx, |panel, cx| {
                    panel
                        .editor()
                        .update(cx, |editor, cx| editor.set_text(text, window, cx))
                });
            }
        })
    }

    /// Open Edit run command…, put `text` in its field (`None`: press
    /// Restore default instead) and answer it.
    async fn edit_dialog(&self, cx: &mut AsyncApp, text: Option<&'static str>) -> Result<()> {
        self.dispatch_to_shell(cx, &EditRunCommand)?;
        self.wait_for(cx, Duration::from_secs(5), |_, cx| {
            crate::confirm::is_pending(cx)
        })
        .await;
        self.flushed(cx).await;
        self.with_window(cx, move |_, window, cx| {
            let host = crate::confirm::install(cx);
            match text {
                Some(text) => {
                    if let Some(input) = host.read(cx).question_input() {
                        input.update(cx, |input, cx| input.set_value(text, window, cx));
                    }
                    host.update(cx, |host, cx| host.accept(window, cx));
                }
                None => {
                    host.update(cx, |host, cx| host.choose_alternative(window, cx));
                }
            }
        })?;
        self.flushed(cx).await;
        Ok(())
    }

    async fn run_file_more(&self, cx: &mut AsyncApp, steps: &mut Steps, root: &Path) -> Result<()> {
        lattice_ui::parity::enable();
        cx.update(|cx| crate::notices::install(cx).update(cx, |stack, cx| stack.clear(cx)));
        let terminal_tabs = |cx: &mut AsyncApp| {
            cx.update(|cx| self.shell.read(cx).terminal().read(cx).sessions().len())
        };

        // A Python file: the chip reads Run, and pressing it saves the edit
        // typed but not saved and runs the saved text with python3.
        std::fs::write(root.join("hi.py"), "print('saved-text')\n")?;
        self.open(cx, &root.join("hi.py"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("hi.py")
        })
        .await;
        self.flushed(cx).await;
        self.set_front_text(cx, "print('edited-before-run')\n")?;
        let dirty = cx.update(|cx| {
            self.shell
                .read(cx)
                .active_editor()
                .is_some_and(|panel| panel.read(cx).is_dirty(cx))
        });
        // The probe holds the last chip drawn, in any panel or window, and
        // the press aims at it: wait for one that reads Run, as hi.py's does.
        // GitHub's macOS runners have still held a chip with the last build's
        // time, outside hi.py's panel, after the wait; the detail keeps where
        // that chip and the panel were.
        self.wait_for(cx, Duration::from_secs(5), |_, _| {
            chip_label().as_deref() == Some("Run")
        })
        .await;
        let label = chip_label();
        let (front, windows, chip, panel) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            let chip = lattice_ui::parity::regions()
                .get("build-chip")
                .and_then(|region| region.bounds);
            let panel = shell
                .tab_state("hi.py", cx)
                .and_then(|(panel, ..)| shell.workspace().read(cx).panel_bounds(&panel));
            (
                shell.active_editor_path(cx),
                cx.windows().len(),
                chip,
                panel,
            )
        });
        let chip_in_panel = chip
            .zip(panel)
            .map(|(chip, panel)| panel.contains(&chip.center()));
        let place = |bounds: Option<gpui::Bounds<gpui::Pixels>>| {
            bounds.map(|bounds| {
                [
                    bounds.origin.x,
                    bounds.origin.y,
                    bounds.size.width,
                    bounds.size.height,
                ]
                .map(f32::from)
            })
        };
        let tabs = terminal_tabs(cx);
        let pressed = self.press_chip(cx).await?;
        let printed = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "hi.py", cx)
                    .is_some_and(|(_, text)| text.contains("edited-before-run"))
            })
            .await;
        let (clean, on_disk) = (
            cx.update(|cx| {
                self.shell
                    .read(cx)
                    .active_editor()
                    .is_some_and(|panel| !panel.read(cx).is_dirty(cx))
            }),
            std::fs::read_to_string(root.join("hi.py"))?,
        );
        let notices = cx.update(|cx| crate::notices::install(cx).read(cx).titles());
        let pdf_shown = cx.update(|cx| self.shell.read(cx).view_on_screen("pdf", cx));
        let shown = cx.update(|cx| {
            tab_text(&self.shell, "hi.py", cx).map(|(_, text)| {
                let text = text.trim_end();
                text[text.floor_char_boundary(text.len().saturating_sub(240))..].to_string()
            })
        });
        steps.check(
            "pressing the chip on a .py file with unsaved edits saves them, runs python3 in a tab named for it, and raises no PDF or notice",
            dirty
                && label.as_deref() == Some("Run")
                && pressed
                && printed
                && clean
                && on_disk.contains("edited-before-run")
                && notices.is_empty()
                && !pdf_shown
                && terminal_tabs(cx) == tabs + 1,
            json!({ "dirty_before": dirty, "label": label, "front": front, "windows": windows,
                "chip_in_panel": chip_in_panel, "chip": place(chip), "panel": place(panel), "pressed": pressed, "printed": printed,
                "saved": clean, "notices": notices.iter().map(|title| title.to_string()).collect::<Vec<_>>(),
                "pdf_shown": pdf_shown, "shown": shown }),
        );

        // A shell that left the project folder is sent back first.
        std::fs::write(root.join("where.sh"), "echo \"cwd=$(pwd -P)\"\n")?;
        let key_root = root.to_string_lossy().into_owned();
        self.open(cx, &root.join("where.sh"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("where.sh")
        })
        .await;
        self.flushed(cx).await;
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.set_run_command(
                    &key_root,
                    "where.sh",
                    Some("cd /tmp && echo moved-away".into()),
                )
            })
        });
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let moved = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "where.sh", cx).is_some_and(|(_, text)| text.contains("moved-away"))
            })
            .await;
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            !shell
                .read(cx)
                .build_panel()
                .read(cx)
                .is_file_running("where.sh")
        })
        .await;
        cx.update(|cx| {
            crate::settings::update(cx, |settings| {
                settings.set_run_command(&key_root, "where.sh", None)
            })
        });
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let here = std::fs::canonicalize(root)?.to_string_lossy().into_owned();
        let sent_back = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, "where.sh", cx)
                    .is_some_and(|(_, text)| text.contains(&format!("cwd={here}")))
            })
            .await;
        steps.check(
            "a tab whose shell moved to another folder is sent back to the project before the file runs",
            moved && sent_back,
            json!({ "moved": moved, "sent_back": sent_back, "project": here }),
        );

        // A name with `!` and a leading dash reaches the program as one
        // argument, `./` first.
        let odd = "-dash!bang.sh";
        std::fs::write(root.join(odd), "echo \"ran-$0\"\n")?;
        self.open(cx, &root.join(odd), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some(odd)
        })
        .await;
        self.flushed(cx).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let odd_ran = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, odd, cx)
                    .is_some_and(|(_, text)| text.contains("ran-./-dash!bang.sh"))
            })
            .await;
        steps.check(
            "a name with an exclamation mark and a leading dash runs as ./name",
            odd_ran,
            json!({ "name": odd, "ran": odd_ran }),
        );

        // Edit run command…: the dialog opens for any file but a document,
        // and saving it unchanged keeps no choice.
        std::fs::write(root.join("main.c"), "int main(void) { return 0; }\n")?;
        self.open(cx, &root.join("main.c"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("main.c")
        })
        .await;
        self.flushed(cx).await;
        let (c_editable, c_runs) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            (
                shell.run_command_file(cx).is_some(),
                shell.runnable_file(cx).is_some(),
            )
        });
        self.dispatch_to_shell(cx, &EditRunCommand)?;
        let question = cx.update(|cx| {
            crate::confirm::install(cx)
                .read(cx)
                .question()
                .map(|title| title.to_string())
        });
        self.with_window(cx, |_, window, cx| {
            crate::confirm::install(cx).update(cx, |host, cx| host.accept(window, cx))
        })?;
        let kept = cx.update(|cx| {
            crate::settings::get(cx)
                .run_command(&key_root, "main.c")
                .is_some()
        });
        self.open(cx, &root.join("chapters/intro.tex"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("chapters/intro.tex")
        })
        .await;
        self.flushed(cx).await;
        let tex_editable = cx.update(|cx| self.shell.read(cx).run_command_file(cx).is_some());
        steps.check(
            "Edit run command… opens for a .c file that cannot run yet, keeps nothing when saved unchanged, and is not offered on a .tex file",
            c_editable && !c_runs && question.as_deref() == Some("Run command for main.c") && !kept && !tex_editable,
            json!({ "c_editable": c_editable, "c_runs": c_runs, "question": question, "kept": kept, "tex_editable": tex_editable }),
        );

        // The dialog keeps a command in the settings file, its one-line field
        // drops a line break typed into it, an empty field forgets the
        // choice, and Restore default too.
        let file = std::env::temp_dir().join(format!(
            "lattice-gpui-e2e-run-file-{}.json",
            std::process::id()
        ));
        cx.update(|cx| crate::settings::use_file(file.clone(), cx));
        self.open(cx, &root.join("hello.sh"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("hello.sh")
        })
        .await;
        self.flushed(cx).await;
        let kept = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                crate::settings::get(cx)
                    .run_command(&key_root, "hello.sh")
                    .map(str::to_owned)
            })
        };
        let on_disk = || std::fs::read_to_string(&file).unwrap_or_default();
        self.edit_dialog(cx, Some("echo dialog-{file}")).await?;
        let saved = (kept(cx), on_disk());
        self.edit_dialog(cx, Some("echo a\nb")).await?;
        let joined = (kept(cx), on_disk());
        self.edit_dialog(cx, Some("")).await?;
        let emptied = (kept(cx), on_disk());
        self.edit_dialog(cx, Some("echo again")).await?;
        let again = kept(cx);
        self.edit_dialog(cx, None).await?;
        let restored = (kept(cx), on_disk());
        steps.check(
            "the dialog keeps a command in settings.json, refuses a line break, and an empty field or Restore default forgets the choice",
            saved.0.as_deref() == Some("echo dialog-{file}")
                && saved.1.contains("echo dialog-{file}")
                && joined.0.as_deref() == Some("echo ab")
                && joined.1.contains("echo ab")
                && emptied.0.is_none()
                && !emptied.1.contains("dialog-{file}")
                && again.as_deref() == Some("echo again")
                && restored.0.is_none()
                && !restored.1.contains("echo again"),
            json!({ "saved": saved.0, "joined": joined.0, "emptied": emptied.0, "again": again, "restored": restored.0 }),
        );

        // A Python file with a name full of shell characters.
        let awkward_py = "it's a $HOME `name` (1)!.py";
        std::fs::write(
            root.join(awkward_py),
            "import sys\nprint('py-arg=' + sys.argv[0] + ' n=' + str(len(sys.argv) - 1))\n",
        )?;
        self.open(cx, &root.join(awkward_py), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some(awkward_py)
        })
        .await;
        self.flushed(cx).await;
        self.dispatch_to_shell(cx, &RunCurrentFile)?;
        let py_one_argument = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                tab_text(shell, awkward_py, cx)
                    .is_some_and(|(_, text)| text.contains(&format!("py-arg={awkward_py} n=0")))
            })
            .await;
        steps.check(
            "a .py name with quotes, spaces, a dollar sign and backticks runs as itself with python3",
            py_one_argument,
            json!({ "name": awkward_py, "ran": py_one_argument }),
        );

        // A Typst file is a document: the chip says Build, it does not run.
        std::fs::write(root.join("note.typ"), "= Note\n")?;
        self.open(cx, &root.join("note.typ"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("note.typ")
        })
        .await;
        self.flushed(cx).await;
        let (typ_runs, typ_editable) = cx.update(|cx| {
            let shell = self.shell.read(cx);
            (
                shell.runnable_file(cx).is_some(),
                shell.run_command_file(cx).is_some(),
            )
        });
        let typ_label = chip_label();
        // Pressing it takes the build path, with no terminal tab: a build
        // runs and, without Typst support installed, asks for it.
        let (builds_before, tabs_before) = (self.builds(cx), terminal_tabs(cx));
        let typst_installed = cx.update(|cx| crate::typst::binary(cx).is_some());
        let typ_pressed = self.press_chip(cx).await?;
        // Typst support is asked for only once the build has finished without
        // it, and the question goes up only after the download's size has
        // been looked up over the network (up to 15 s an address). Answered
        // before then, the step left it to come up in a later module, where
        // GitHub's macOS runners showed it during the Agent's project switch.
        let typ_built = self.built_after(cx, builds_before).await;
        self.wait_for(cx, Duration::from_secs(60), |_, cx| {
            crate::confirm::is_pending(cx) || crate::typst::phase(cx) != crate::typst::Phase::Asking
        })
        .await;
        let asked_for_typst = cx.update(|cx| crate::confirm::is_pending(cx));
        if asked_for_typst {
            self.with_window(cx, |_, _, cx| {
                crate::confirm::install(cx).update(cx, |host, cx| host.dismiss(cx))
            })?;
        }
        let build_path = typ_built || asked_for_typst;
        let typ_tabs = terminal_tabs(cx);
        steps.check(
            "a .typ file in front keeps the chip on Build, is neither run nor given a command, and pressing it takes the build path with no terminal tab",
            !typ_runs
                && !typ_editable
                && build_face(typ_label.as_deref())
                && typ_pressed
                && build_path
                && typ_tabs == tabs_before,
            json!({ "runs": typ_runs, "editable": typ_editable, "label": typ_label,
                "pressed": typ_pressed, "build_path": build_path, "typst_installed": typst_installed, "asked_for_typst": asked_for_typst,
                "tabs": [tabs_before, typ_tabs] }),
        );
        self.open(cx, &root.join("chapters/intro.tex"), None)?;
        self.wait_for(cx, Duration::from_secs(5), |shell, cx| {
            shell.read(cx).active_editor_path(cx).as_deref() == Some("chapters/intro.tex")
        })
        .await;
        self.flushed(cx).await;

        // The chip on a document still builds it.
        let tex_label = chip_label();
        let before = self.builds(cx);
        let tabs_before_press = terminal_tabs(cx);
        let pressed = self.press_chip(cx).await?;
        let built = pressed && self.built_after(cx, before).await;
        let tabs_after = terminal_tabs(cx);
        steps.check(
            "pressing the chip on a .tex file builds it and opens no terminal tab",
            build_face(tex_label.as_deref()) && built && tabs_after == tabs_before_press,
            json!({ "label": tex_label, "built": built, "tabs": [tabs_before_press, tabs_after] }),
        );
        Ok(())
    }
}

/// This file's registration as the e2e module `run_file` (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Terminal,
    rank: 40,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/run_file.rs",
        "gpui/crates/lattice-gpui/src/shell/commands/run_file_flow.rs",
        "gpui/crates/lattice-gpui/src/terminal/panel/run.rs",
        "src-tauri/lattice-core/src/run_file.rs",
    ],
    run: |run, cx, steps, fixture: &Fixture| {
        Box::pin(async move {
            run.run_file(cx, steps, &fixture.root).await?;
            run.run_file_more(cx, steps, &fixture.root).await
        })
    },
};
