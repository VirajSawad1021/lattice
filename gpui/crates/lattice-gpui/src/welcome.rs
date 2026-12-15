//! The welcome screen, the home page a window shows with no project open:
//! over the lattice field, a 520px column centred in the window. "Lattice"
//! is written in pointed-pen lettering about 400px wide (`lettering`) in the
//! ocean gradient, once, over about three seconds on one eased clock; then
//! the lede, the two ways in (New project, a menu of Blank project, Guided
//! tutorial, Clone Git repository… and Import ZIP…, and Open folder) and the
//! projects to go back to fade in (why the last one could not reopen, then
//! the desk of up to three, `desk`). A click or a key skips the writing;
//! with Reduce Motion the page is simply finished. Every visit to the page writes it
//! again.
//!
//! A new install adds under the buttons "First time? Take the guided
//! tutorial"; the first launch after an update adds the "Updated to Lattice"
//! chip that opens What's new (`plan` decides which, and that a version shows
//! it once). Its 48px top strip drags the window and holds Settings at the
//! right. A window shorter than 620px drops the desk.
//!
//! ⌘1 to ⌘3 open the desk's projects, as in the app.

pub mod clone;
mod desk;

pub(crate) use desk::{age, parent_folder_label};
mod field;
pub mod lettering;
pub mod local_templates;
pub mod new_manuscript;
pub mod new_project;
pub mod plan;
pub mod save_template;

use lattice_i18n::t;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task, Window,
    WindowControlArea, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::InteractiveElementExt as _;
use lattice_ui::{
    ActiveLattice as _, Icon, Motion, TextRole, TextRoleStyle as _,
    components::{Button, IconButton, MenuAction, MenuPopover},
    icons::ICON_LARGE,
    parity,
};

use crate::{
    first_pages::{FirstPages, ShownPage},
    recents::{RecentProject, RecentProjects, now_ms},
    shell::commands::{SwitchWorkspace1, SwitchWorkspace2, SwitchWorkspace3},
};
use field::LatticeField;
use plan::{Owing, Variant};

/// What the welcome screen asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum WelcomeEvent {
    NewProject,
    OpenFolder,
    Tutorial,
    OpenRecent(PathBuf),
    CloneRepository,
    ImportZip,
    /// The "Updated to Lattice" chip: What's new.
    WhatsNew,
    Settings,
}

/// A recent project launch could not reopen, with lattice-core's reason.
#[derive(Clone, Debug)]
pub struct Unopened {
    pub project: RecentProject,
    pub reason: String,
}

pub struct Welcome {
    focus: FocusHandle,
    field: Entity<LatticeField>,
    /// Which page: set when the launch owes a welcome (`plan`); none on
    /// later visits.
    variant: Option<Variant>,
    /// The welcome this page owes the writer, recorded seen once it has
    /// written through and the writer leaves.
    owing: Option<Owing>,
    /// When the pen began, while it is still writing; none once finished.
    writing: Option<Instant>,
    /// Whether the lettering has finished (written through or skipped).
    written: bool,
    /// Bumped by each replay, so the fades of the page start over.
    generation: u32,
    _clock: Task<()>,
    unopened: Option<Unopened>,
    /// What the window is doing meanwhile ("Creating project…").
    busy: Option<String>,
    /// When the desk's ages are read against: when it was laid out.
    now: u64,
    /// The desk's first pages, once read (none until then).
    pages: Option<HashMap<PathBuf, ShownPage>>,
    _pages_task: Task<()>,
}

impl EventEmitter<WelcomeEvent> for Welcome {}

impl Welcome {
    pub fn new(unopened: Option<Unopened>, cx: &mut Context<Self>) -> Self {
        let skipped = unopened
            .as_ref()
            .map(|unopened| unopened.project.path.clone());
        let roots: Vec<PathBuf> = RecentProjects::list(cx)
            .iter()
            .filter(|project| Some(&project.path) != skipped.as_ref())
            .take(desk::DESK_SIZE)
            .map(|project| project.path.clone())
            .collect();
        RecentProjects::refresh(cx);
        let load = FirstPages::load(&roots, cx);
        let pages_task = cx.spawn(async move |this, cx| {
            let pages = load.await;
            this.update(cx, |this, cx| {
                this.pages = Some(pages);
                cx.notify();
            })
            .ok();
        });
        let mut welcome = Self {
            pages: None,
            _pages_task: pages_task,
            focus: cx.focus_handle(),
            field: cx.new(LatticeField::new),
            variant: None,
            owing: None,
            writing: None,
            written: false,
            generation: 0,
            _clock: Task::ready(()),
            unopened,
            busy: None,
            now: now_ms(),
        };
        welcome.write(cx);
        welcome
    }

    /// The page this launch owes, with the state folder that records it
    /// seen.
    pub fn owe(&mut self, owing: Owing, cx: &mut Context<Self>) {
        self.variant = Some(owing.variant);
        self.owing = Some(owing);
        cx.notify();
    }

    /// Write the word from the start (nothing but the word, finished, with
    /// Reduce Motion).
    pub fn write(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        if cx.reduce_motion() {
            self.writing = None;
            self.written = true;
            self._clock = Task::ready(());
            cx.notify();
            return;
        }
        self.writing = Some(Instant::now());
        self.written = false;
        self._clock = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(lettering::WRITE_SECS))
                .await;
            this.update(cx, |this, cx| this.finish(cx)).ok();
        });
        cx.notify();
    }

    /// The pen is done: the lede, buttons and projects fade in.
    fn finish(&mut self, cx: &mut Context<Self>) {
        if self.writing.take().is_some() {
            self.written = true;
            self._clock = Task::ready(());
            cx.notify();
        }
    }

    /// Whether the pen is still writing.
    pub fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    /// Which page this is, for a scenario.
    pub fn variant(&self) -> Option<Variant> {
        self.variant
    }

    pub fn set_busy(&mut self, busy: Option<String>, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    /// The recent projects the screen offers, in order: never the one
    /// launch could not reopen.
    fn offered_projects(&self, cx: &App) -> Vec<RecentProject> {
        RecentProjects::others(
            self.unopened
                .as_ref()
                .map(|unopened| unopened.project.path.as_path()),
            cx,
        )
    }

    /// The projects the desk lays out, in order.
    fn desk_projects(&self, cx: &App) -> Vec<RecentProject> {
        let mut projects = self.offered_projects(cx);
        projects.truncate(desk::DESK_SIZE);
        projects
    }

    fn open_at(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if let Some(project) = self.desk_projects(cx).get(ix) {
            cx.emit(WelcomeEvent::OpenRecent(project.path.clone()));
        }
    }

    /// The desk's projects' names, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn desk_names(&self, cx: &App) -> Vec<String> {
        self.desk_projects(cx)
            .into_iter()
            .map(|project| project.name)
            .collect()
    }
}

/// The folder is gone (lattice-core's not-found errors), or it failed for
/// another reason, which is quoted.
fn unopened_message(unopened: &Unopened) -> String {
    let reason = &unopened.reason;
    let name = &unopened.project.name;
    if reason.contains(lattice_core::project::FOLDER_NOT_FOUND)
        || reason.to_lowercase().contains("not a folder")
    {
        t!(
            "Couldn’t reopen “{unopenedName}”. Its folder may have been moved or renamed",
            unopenedName = name
        )
    } else {
        t!(
            "Couldn’t reopen “{unopenedName}”: {unopenedReason}",
            unopenedName = name,
            unopenedReason = unopened.reason
        )
    }
}

/// Rise 6px into place and fade in on the slow tier, `delay_ms` late;
/// with motion reduced it is simply there.
fn rise(
    id: impl Into<ElementId>,
    delay_ms: f32,
    content: impl IntoElement,
    cx: &App,
) -> AnyElement {
    if cx.reduce_motion() {
        return content.into_any_element();
    }
    let slow = Motion::Slow.duration().as_secs_f32() * 1000.;
    let total = slow + delay_ms;
    div()
        .relative()
        .child(content)
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_secs_f32(total / 1000.)),
            move |this, t| {
                let local = ((t * total - delay_ms) / slow).clamp(0., 1.);
                let eased = Motion::Slow.sample(local);
                this.top(px(6. * (1. - eased))).opacity(local)
            },
        )
        .into_any_element()
}

impl Drop for Welcome {
    /// Leaving the page after the pen has written through is what makes the
    /// welcome seen (`plan`); leaving earlier owes it again next launch.
    fn drop(&mut self) {
        if let Some(owing) = self.owing.take().filter(|_| self.written)
            && let Some(folder) = &owing.state_dir
        {
            plan::mark_seen(folder, &owing.version);
        }
    }
}

impl Welcome {
    /// Part of the page that follows the writing: not there (but holding its
    /// room, and never catching a click) while the pen writes, then fading
    /// in `delay_ms` late.
    fn reveal(
        &self,
        name: &'static str,
        delay_ms: f32,
        content: impl IntoElement,
        writing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if writing {
            // The cover catches the click that skips the writing, so a
            // button not yet shown is not pressed.
            return div()
                .relative()
                .child(div().opacity(0.).child(content))
                .child(
                    div()
                        .id(ElementId::named_usize(name, 0))
                        .absolute()
                        .size_full()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| this.skip(cx)),
                        ),
                )
                .into_any_element();
        }
        rise(
            ElementId::named_usize(name, self.generation as usize),
            delay_ms,
            content,
            cx,
        )
    }

    /// A click or a key while the pen writes: it is done.
    fn skip(&mut self, cx: &mut Context<Self>) {
        self.finish(cx);
    }
}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let viewport = window.viewport_size();
        let busy = self.busy.is_some();
        let column = px(520.).min(viewport.width - px(48.));
        let recents_width = px(720.).min(viewport.width - px(64.));
        let offered = self.offered_projects(cx);
        let desk_projects: Vec<RecentProject> =
            offered.iter().take(desk::DESK_SIZE).cloned().collect();
        let show_desk = !desk_projects.is_empty() && viewport.height >= px(620.);
        let weak = cx.entity().downgrade();
        let desk = show_desk.then(|| {
            desk::desk(
                &desk_projects,
                self.pages.as_ref(),
                recents_width,
                self.now,
                busy,
                move |path: &Path, _, cx| {
                    let path = path.to_path_buf();
                    weak.update(cx, |_, cx| cx.emit(WelcomeEvent::OpenRecent(path)))
                        .ok();
                },
                window,
                cx,
            )
        });
        let unopened = self.unopened.as_ref().map(|unopened| {
            let message = unopened_message(unopened);
            div()
                .relative()
                .children(parity::probe("welcome/unopened"))
                .flex()
                .items_start()
                .gap(px(6.))
                .px(px(2.))
                .text_role(TextRole::Caption, cx)
                .text_color(palette.text_secondary)
                .child(
                    div()
                        .flex_none()
                        .pt(px(1.5))
                        .child(Icon::CIRCLE_ALERT.element(px(13.), palette.warning)),
                )
                .child(
                    div()
                        .relative()
                        .min_w_0()
                        .children(parity::text_probe("welcome/unopened", 0, message.clone()))
                        .child(message),
                )
        });
        let has_recents = unopened.is_some() || desk.is_some();
        let writing = self.writing.is_some();
        let weak_menu = cx.entity().downgrade();
        // The same quiet look for both ways in: the raised, hairline-edged
        // secondary button, never the black primary.
        let actions = div()
            .relative()
            .children(parity::probe("welcome/actions"))
            .mt(px(24.))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(8.))
            .child(MenuPopover::new(
                "welcome-new-project",
                Button::new("welcome-new-project-button", t!("New project"))
                    .icon(Icon::PLUS)
                    .trailing_icon(Icon::CHEVRON_DOWN)
                    .disabled(busy),
                // Built afresh at each opening: a `MenuAction` is not
                // `Clone`, so one set of items cannot serve every opening.
                move |menu, _, _| {
                    let item = |label: &'static str, icon: Icon, event: WelcomeEvent| {
                        let weak = weak_menu.clone();
                        MenuAction::new(label, move |_, cx| {
                            weak.update(cx, |_, cx| cx.emit(event.clone())).ok();
                        })
                        .icon(icon)
                    };
                    menu.min_w(px(220.))
                        .item(item(
                            t!("Blank project"),
                            Icon::FILE_PLUS,
                            WelcomeEvent::NewProject,
                        ))
                        .item(item(
                            t!("Guided tutorial"),
                            Icon::SPARKLES,
                            WelcomeEvent::Tutorial,
                        ))
                        .item(item(
                            t!("Clone Git repository…"),
                            Icon::GIT_BRANCH,
                            WelcomeEvent::CloneRepository,
                        ))
                        .item(item(
                            t!("Import ZIP…"),
                            Icon::FILE_ARCHIVE,
                            WelcomeEvent::ImportZip,
                        ))
                },
            ))
            .child(
                Button::new("welcome-open-folder", t!("Open folder"))
                    .icon(Icon::FOLDER)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(WelcomeEvent::OpenFolder))),
            );
        let lede = div()
            .mt(px(14.))
            .text_role(TextRole::Body, cx)
            .text_color(palette.text_secondary)
            .child(t!(
                "Write your papers on your own machine, with the PDF beside you."
            ));
        let extra = match self.variant {
            Some(Variant::NewUser) => Some(
                div()
                    .id("welcome-first-time")
                    .mt(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_role(TextRole::Caption, cx)
                    .text_color(palette.text_secondary)
                    .child(t!("First time?"))
                    .child(
                        div()
                            .id("welcome-tutorial-link")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .cursor_pointer()
                            .text_color(palette.text)
                            .border_b_1()
                            .border_color(palette.line_strong)
                            .hover(move |style| style.border_color(palette.text))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(WelcomeEvent::Tutorial)))
                            .child(t!("Take the guided tutorial"))
                            .child(Icon::ARROW_RIGHT.element(px(13.), palette.text)),
                    )
                    .into_any_element(),
            ),
            Some(Variant::Updated) => Some(
                div()
                    .id("welcome-updated")
                    .mt(px(18.))
                    .h(px(28.))
                    .px(px(12.))
                    .rounded(lattice_ui::tokens::RADIUS_PILL)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .bg(palette.raised)
                    .border_1()
                    .border_color(palette.line_strong)
                    .text_role(TextRole::Caption, cx)
                    .text_color(palette.text)
                    .cursor_pointer()
                    .hover(move |style| style.bg(palette.hover))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(WelcomeEvent::WhatsNew)))
                    .child(Icon::SPARKLES.element(px(14.), palette.text_secondary))
                    .child(t!(
                        "Updated to Lattice {running}",
                        running = crate::help::whats_new::short_version()
                    ))
                    .child(div().text_color(palette.text_secondary).child("·"))
                    .child(t!("See what’s new"))
                    .into_any_element(),
            ),
            None => None,
        };
        let content = div()
            .relative()
            .w(column)
            .h_full()
            .mx_auto()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .pb(px(20.))
            .child(
                div()
                    .relative()
                    .children(parity::probe("welcome/title"))
                    .child(lettering::lettering(self.writing, palette.appearance)),
            )
            .child(self.reveal("welcome-lede-in", 0., lede, writing, cx))
            .child(self.reveal("welcome-actions-in", 60., actions, writing, cx))
            .children(extra.map(|extra| self.reveal("welcome-extra-in", 90., extra, writing, cx)))
            .when(has_recents, |this| {
                this.child(
                    self.reveal(
                        "welcome-recents-in",
                        120.,
                        div()
                            .w(recents_width)
                            .mt(px(32.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.))
                            .children(unopened.map(|message| div().w_full().child(message)))
                            .children(desk),
                        writing,
                        cx,
                    ),
                )
            })
            .children(self.busy.clone().map(|busy| {
                div()
                    .mt(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_role(TextRole::Micro, cx)
                    .text_color(palette.text_secondary)
                    .child(lattice_ui::loading::loader(
                        "welcome-loader",
                        px(15.),
                        palette.text_secondary,
                        cx,
                    ))
                    .child(busy)
            }));
        div()
            .id("welcome")
            .key_context("LatticeWelcome")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            // `--surface-backdrop`: the window's colour, or part of it over
            // the vibrancy.
            .bg(palette.backdrop)
            .on_action(cx.listener(|this, _: &SwitchWorkspace1, _, cx| this.open_at(0, cx)))
            .on_action(cx.listener(|this, _: &SwitchWorkspace2, _, cx| this.open_at(1, cx)))
            .on_action(cx.listener(|this, _: &SwitchWorkspace3, _, cx| this.open_at(2, cx)))
            .on_key_down(cx.listener(|this, _, _, cx| this.skip(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus.focus(window, cx);
                    this.skip(cx);
                }),
            )
            .child(self.field.clone())
            .child(content)
            .child(
                div()
                    .id("welcome-titlebar")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(48.))
                    .flex()
                    .justify_end()
                    .items_center()
                    .px(px(14.))
                    .window_control_area(WindowControlArea::Drag)
                    .on_double_click(|_, window, _| window.titlebar_double_click())
                    .child(
                        div()
                            .relative()
                            .children(parity::probe("welcome/settings"))
                            .child(
                                IconButton::new("welcome-settings", Icon::SETTINGS)
                                    .frame(px(32.), px(32.))
                                    .icon_size(ICON_LARGE)
                                    .tooltip(t!("Settings"))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(WelcomeEvent::Settings)),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unopened(reason: &str) -> Unopened {
        Unopened {
            project: RecentProject {
                name: "Thesis draft".into(),
                path: "/Users/writer/Moved/thesis-draft".into(),
                opened_at: None,
                ..Default::default()
            },
            reason: reason.into(),
        }
    }

    #[test]
    fn a_vanished_folder_says_it_may_have_moved() {
        assert_eq!(
            unopened_message(&unopened(lattice_core::project::FOLDER_NOT_FOUND)),
            "Couldn’t reopen “Thesis draft”. Its folder may have been moved or renamed"
        );
        assert_eq!(
            unopened_message(&unopened("permission denied")),
            "Couldn’t reopen “Thesis draft”: permission denied"
        );
    }
}
