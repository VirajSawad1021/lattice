//! What a background project's Agent asks the writer, for `agent_projects`
//! (`agent/surface/away.rs`, `notices.rs`, `read_folders.rs`): its approval
//! notice names the project; two confirmations and a question about a
//! folder outside the project wait, each announced by a notice naming the
//! project, instead of asking over the front project; answering the
//! approval notice brings the project forward on the same page, where the
//! questions are asked one at a time, in the order asked.

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_webview::Island;
use serde_json::json;

use super::{post, shots::page_facts};
use crate::{agent::SynaraSurface, scenario::Run};

/// The project behind the other tab, its Agent waiting on the writer.
pub(super) struct Background<'a> {
    pub(super) root: &'a PathBuf,
    pub(super) agent: &'a Entity<SynaraSurface>,
    pub(super) page: &'a Entity<Island>,
    /// Its tab's name.
    pub(super) name: &'a str,
    /// The page's builds so far: coming forward builds it no more.
    pub(super) builds: usize,
    /// The page's hibernations so far: waiting behind the tab adds none.
    pub(super) hibernations: usize,
}

const CONFIRMS: [(&str, &str); 2] = [
    ("Run latexmk on main.tex?", "Run"),
    ("Delete the build folder?", "Delete"),
];
/// The folder question, for a file in a folder named `Notes`.
const FOLDER_QUESTION: &str = "Allow the Agent to read “Notes”?";

impl Run {
    pub(super) async fn background_questions(
        &self,
        cx: &mut AsyncApp,
        steps: &mut super::super::Steps,
        back: &Background<'_>,
    ) -> Result<()> {
        // The approval notice, as Synara's frame sends it.
        let approval = json!({
            "id": "e2e-background-approval",
            "level": "warning",
            "title": "Tighten the related work",
            "detail": "Command approval requested.",
            "primaryActionLabel": "Open",
        });
        self.evaluate(cx, back.page, &post("agent:notify", &approval))
            .await;
        let confirms = serde_json::to_string(&CONFIRMS)?;
        self.evaluate(
            cx,
            back.page,
            &format!(
                "window.__e2eConfirms = []; for (const [title, confirmLabel] of {confirms}) \
                 window.latticeHost.request('island:confirm', {{ title, message: 'The Agent asks first.', confirmLabel }})\
                 .then((answer) => {{ window.__e2eConfirms.push(title + ' ' + answer); }}); null"
            ),
        )
        .await;
        // The Agent asks to read a file outside the project; its call hears
        // "pending" after two seconds, and the question stays.
        let outside = tempfile::tempdir()?;
        let notes = outside.path().canonicalize()?.join("Notes");
        std::fs::create_dir_all(&notes)?;
        std::fs::write(notes.join("reviews.pdf"), b"%PDF-1.5\n")?;
        let args = json!({ "path": notes.join("reviews.pdf"), "reason": "Read the reviews.", "waitMs": 2_000 });
        cx.update(|cx| {
            back.agent.update(cx, |surface, cx| {
                surface.request_folder_access(9_101, &args, cx)
            })
        });

        let titled = format!("{}: Tighten the related work", back.name);
        let held = format!("The Agent in “{}” is waiting for you", back.name);
        let questions: Vec<&str> = CONFIRMS
            .iter()
            .map(|(title, _)| *title)
            .chain([FOLDER_QUESTION])
            .collect();
        let notices = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                let stack = crate::notices::install(cx);
                let stack = stack.read(cx);
                (stack.titles(), stack.details())
            })
        };
        let announced = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                let stack = crate::notices::install(cx);
                let (titles, details) = (stack.read(cx).titles(), stack.read(cx).details());
                titles.iter().any(|title| *title == titled)
                    && titles.iter().filter(|title| **title == held).count() == 3
                    && questions
                        .iter()
                        .all(|question| details.iter().any(|detail| detail == question))
            })
            .await;
        self.real_time(
            cx,
            Duration::from_millis(2_300),
            "notices wait, no dialog opens",
        )
        .await;
        let (titles, details) = notices(cx);
        let dialog = cx.update(|cx| crate::confirm::is_pending(cx));
        steps.check(
            "a background Agent's approval notice names its project, and its two confirmations and its question about a folder outside the project wait, each announced by a notice naming the project, instead of asking over the front project",
            announced && !dialog,
            json!({ "titles": format!("{titles:?}"), "details": format!("{details:?}"), "dialog": dialog }),
        );
        self.projects_shot(cx, "agent-projects-notice").await;
        // The approval notice keeps the 9 s of one with a choice
        // (`agent/surface/notices.rs`), on a clock that runs only while a
        // window of the app is active (`notices.rs`): where the run's window
        // stays active, the waits and shots above outlast it. The frame sends
        // it again under its id, which puts it back up for the answer below.
        self.evaluate(cx, back.page, &post("agent:notify", &approval))
            .await;
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            let stack = crate::notices::install(cx);
            stack.read(cx).titles().iter().any(|title| *title == titled)
        })
        .await;

        // Answering the notice brings the project forward, where what waited
        // is asked one question at a time: the first confirmed, the second
        // refused, then the folder, refused.
        let answered = self.with_window(cx, |_, window, cx| {
            crate::notices::install(cx)
                .update(cx, |stack, cx| stack.answer(&titled, "Open", window, cx))
        })?;
        let forward = self
            .wait_for(cx, Duration::from_secs(8), |shell, cx| {
                let shell = shell.read(cx);
                shell.root(cx).as_ref() == Some(back.root)
                    && shell.agent_surface(cx) == *back.agent
                    && shell
                        .placement("agent", cx)
                        .is_some_and(|(_, _, visible)| visible)
            })
            .await;
        let mut asked = Vec::new();
        for accept in [true, false, false] {
            self.wait_for(cx, Duration::from_secs(3), |_, cx| {
                crate::confirm::is_pending(cx)
            })
            .await;
            let question = self.with_window(cx, |_, window, cx| {
                let host = crate::confirm::install(cx);
                let question = host.read(cx).question().map(|title| title.to_string());
                host.update(cx, |host, cx| {
                    if accept {
                        host.accept(window, cx);
                    } else {
                        host.dismiss(cx);
                    }
                });
                question
            })?;
            asked.push(question.unwrap_or_default());
            self.flushed(cx).await;
        }
        let answers = self.evaluate(cx, back.page, "window.__e2eConfirms").await;
        let expected = json!([
            format!("{} confirm", CONFIRMS[0].0),
            format!("{} cancel", CONFIRMS[1].0),
        ]);
        let (titles, _) = notices(cx);
        let page = page_facts(back.agent, back.page, cx);
        steps.check(
            "answering the notice brings its project forward with the Agent shown on the same page, never rebuilt, and asks what waited one question at a time, in the order asked, its notices gone",
            answered
                && forward
                && asked == questions
                && answers == expected
                && !titles.iter().any(|title| *title == held)
                && page["builds"] == back.builds
                && page["hibernations"] == back.hibernations
                && page["away"] == false,
            json!({ "answered": answered, "forward": forward, "asked": asked, "answers": answers, "page": page }),
        );
        drop(outside);
        Ok(())
    }
}
