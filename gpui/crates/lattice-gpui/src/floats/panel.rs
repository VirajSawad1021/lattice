//! The Floats panel: every figure and table the manuscript labels, in
//! reading order, under Figures and Tables tabs, with a filter over their
//! labels and captions.
//!
//! - A row is the float's kind, its label and its caption on one line,
//!   truncated; its section under it once the panel is wide enough (`WIDE`).
//!   Resting the pointer on a row opens the same card the editor shows for a
//!   `\ref{}` (`lattice_editor::latex::reference_card`), above the row or
//!   below it when there is no room.
//! - A click puts `\ref{label}` at the active editor's caret, as Insert
//!   reference does; a drag puts it where it is dropped in a source
//!   (`crate::editor_panel::floats`).
//! - A right-click offers Copy label and Copy `\ref{…}`.
//! - With nothing to list it says what a float needs; with a filter that
//!   matches nothing it says so.
//!
//! The tab is the window's own: the panel lives once per window
//! (`Shell::floats`), so coming back to it keeps the tab it was left on.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, anchored, canvas, deferred, div, point, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_editor::ProjectIndex;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _, TypeScale,
    components::{ContextMenu, Field, MenuAction, context_menu_trigger},
    fluid_hover::FluidHover,
    measure::measured,
    scrollbar::FluidScrollbar,
    sliding::SlidingPlate,
    tokens::FONT_WEIGHT_MEDIUM,
};

use super::{Float, FloatKind};
use crate::settings::localized::LocalizedPlaceholder as _;
use crate::{
    project::Project,
    research_art::{Drawing, research_art},
};

/// How wide the panel must be for a row to carry its section.
const WIDE: Pixels = px(340.);
/// The gap between a preview card and its row, and between the card and the
/// window's sides.
const CARD_GAP: Pixels = px(8.);
/// The card's width before it has drawn (`reference_card`).
const CARD_WIDTH: Pixels = px(360.);

/// Which floats the panel lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatTab {
    Figures,
    Tables,
}

impl FloatTab {
    pub fn kind(self) -> FloatKind {
        match self {
            Self::Figures => FloatKind::Figure,
            Self::Tables => FloatKind::Table,
        }
    }

    fn title(self) -> String {
        match self {
            Self::Figures => t!("Figures").to_string(),
            Self::Tables => t!("Tables").to_string(),
        }
    }
}

/// What the panel asks of the window.
pub enum FloatsEvent {
    /// Put `\ref{label}` at the active editor's caret.
    Insert { label: String },
}

pub struct FloatsPanel {
    focus_handle: FocusHandle,
    project: Option<Entity<Project>>,
    index: Option<Entity<ProjectIndex>>,
    _index: Option<Subscription>,
    input: Entity<InputState>,
    _input: Subscription,
    tab: FloatTab,
    /// Every float of the manuscript, in reading order.
    rows: Vec<Float>,
    scroll: ScrollHandle,
    /// The rows' menu, made as the panel draws (`ContextMenu::keyed` needs
    /// the view drawing it).
    menu: Option<Entity<ContextMenu<Float>>>,
    /// The row whose preview is open, by its label: rows move when a save adds
    /// a float above them, and the card must stay on the row it was opened on.
    preview: Option<String>,
    /// Where each row was last laid out, by its label.
    places: Rc<std::cell::RefCell<HashMap<String, Bounds<Pixels>>>>,
    /// The preview's size last frame, so it is placed above the row once it
    /// is known.
    card: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The panel's width last frame.
    width: Rc<Cell<Pixels>>,
}

impl EventEmitter<FloatsEvent> for FloatsPanel {}
impl EventEmitter<PanelEvent> for FloatsPanel {}

impl FloatsPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).localized_placeholder(
                || t!("Filter figures and tables…"),
                window,
                cx,
            )
        });
        let subscription = cx.subscribe_in(&input, window, |_, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            focus_handle: cx.focus_handle(),
            project: None,
            index: None,
            _index: None,
            input,
            _input: subscription,
            tab: FloatTab::Figures,
            rows: Vec::new(),
            scroll: ScrollHandle::new(),
            menu: None,
            preview: None,
            places: Rc::default(),
            card: Rc::default(),
            width: Rc::default(),
        }
    }

    /// The window opened a project: list its floats, and follow its labels.
    pub fn set_project(&mut self, project: Option<Entity<Project>>, cx: &mut Context<Self>) {
        self._index = project.as_ref().map(|project| {
            let index = project.read(cx).index().clone();
            self.index = Some(index.clone());
            cx.observe(&index, |this, _, cx| this.reload(cx))
        });
        self.project = project;
        self.preview = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.reload(cx);
    }

    /// The labels the panel lists, read again: the project's reference index
    /// for every label, its caption and its place, and the outline's
    /// `\input` walk for their order.
    ///
    /// The index refreshes on every save, so the rows are rebuilt under the
    /// writer's hands: the scroll and the open preview stay where they were,
    /// and only a new project or another tab puts them back to the top.
    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.rows = match (&self.project, &self.index) {
            (Some(project), Some(index)) => {
                let project = project.read(cx);
                let index = index.read(cx);
                let headings = project
                    .main_document()
                    .map(|document| crate::outline::read_outline(project.root(), document))
                    .unwrap_or_default();
                super::floats(
                    project.root(),
                    project.main_document(),
                    index.references(),
                    &headings,
                )
            }
            _ => Vec::new(),
        };
        cx.notify();
    }

    /// Show the Figures or Tables tab.
    pub fn set_tab(&mut self, tab: FloatTab, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.preview = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// The filter as typed.
    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The filter as typed, from a scenario.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
        self.preview = None;
        cx.notify();
    }

    /// The rows the panel shows now: the tab's floats the filter keeps.
    pub fn shown(&self, cx: &App) -> Vec<Float> {
        let query = self.query(cx);
        self.rows
            .iter()
            .filter(|float| float.kind == self.tab.kind() && float.matches(&query))
            .cloned()
            .collect()
    }

    /// Every float of the manuscript, in reading order.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn floats(&self) -> &[Float] {
        &self.rows
    }

    /// The tab's labels as the filter leaves them, in order: what a scenario
    /// reads to check the list.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn labels(&self, cx: &App) -> Vec<String> {
        self.shown(cx)
            .into_iter()
            .map(|float| float.label)
            .collect()
    }

    /// The words the empty state would say, when the list has one: what a
    /// scenario reads to check that a filter said so.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn empty_text(&self, cx: &App) -> Option<String> {
        self.shown(cx).is_empty().then(|| {
            self.empty_words((!self.rows.is_empty()).then_some(self.tab), cx)
                .0
        })
    }

    /// The empty state's title and the hint under it.
    fn empty_words(&self, filtered: Option<FloatTab>, cx: &App) -> (String, Option<String>) {
        match filtered {
            Some(_) if !self.query(cx).trim().is_empty() => {
                (t!("No floats match this filter").to_string(), None)
            }
            Some(FloatTab::Figures) => (t!("No figures yet").to_string(), None),
            Some(FloatTab::Tables) => (t!("No tables yet").to_string(), None),
            None => (
                t!("No figures or tables yet").to_string(),
                Some(t!("A figure or table needs a label to be listed here.").to_string()),
            ),
        }
    }

    /// Whether a row's preview card is open (the pointer resting on it).
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn preview_open(&self) -> bool {
        self.preview.is_some()
    }

    /// Where the row of `label` was last laid out, for a scenario to point
    /// at it.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn row_bounds(&self, label: &str) -> Option<Bounds<Pixels>> {
        self.places.borrow().get(label).copied()
    }

    /// Put `\ref{label}` in at the active editor's caret, as a click on its
    /// row does.
    pub fn insert(&mut self, label: &str, cx: &mut Context<Self>) {
        cx.emit(FloatsEvent::Insert {
            label: label.to_string(),
        });
    }

    fn count(&self, kind: FloatKind, query: &str) -> usize {
        self.rows
            .iter()
            .filter(|float| float.kind == kind && float.matches(query))
            .count()
    }

    fn copy(&self, float: &Float, reference: bool, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(if reference {
            format!("\\ref{{{}}}", float.label)
        } else {
            float.label.clone()
        }));
        crate::notices::copied(t!("Copied"), cx);
    }
}

impl Focusable for FloatsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for FloatsPanel {
    fn panel_name(&self) -> &'static str {
        "FloatsPanel"
    }

    fn closable(&self, _: &App) -> bool {
        true
    }
}

impl Panel for FloatsPanel {
    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(t!("Floats").into())
    }

    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        t!("Floats")
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl FloatsPanel {
    /// The Figures and Tables tabs, with what each holds, over the filter.
    fn header(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        let query = self.query(cx);
        let tabs = [FloatTab::Figures, FloatTab::Tables];
        let chosen = tabs.iter().position(|tab| *tab == self.tab);
        let plate = SlidingPlate::new("floats-tabs-plate", chosen, window, cx);
        let drawn = plate.is_drawn(cx);
        let items = tabs.into_iter().enumerate().map(|(at, tab)| {
            let on = Some(at) == chosen;
            let icon = match tab {
                FloatTab::Figures => Icon::IMAGE,
                FloatTab::Tables => Icon::TABLE_2,
            };
            let item = div()
                .id(SharedString::from(format!("floats-tab-{at}")))
                .relative()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(28.))
                .px(px(8.))
                .rounded_full()
                .cursor_pointer()
                .whitespace_nowrap()
                .text_role(TextRole::Caption, cx)
                .text_color(if on {
                    palette.text
                } else {
                    palette.text_secondary
                })
                .hover(|style| style.text_color(palette.text))
                // Until the plate has been measured the chosen tab draws its own.
                .when(on && !drawn, |tab| {
                    tab.bg(palette.raised).border_1().border_color(palette.line)
                })
                .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
                .child(icon.element(px(14.), palette.text_secondary))
                .child(tab.title())
                .child(
                    div()
                        .text_color(palette.text_secondary)
                        .child(self.count(tab.kind(), &query).to_string()),
                );
            plate.item(at, item)
        });
        let strip = plate.strip(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(2.))
                .children(plate.plate(
                    |plate| {
                        plate
                            .rounded_full()
                            .bg(palette.raised)
                            .border_1()
                            .border_color(palette.line)
                    },
                    cx,
                ))
                .children(items),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(10.))
            .py(px(10.))
            .border_b_1()
            .border_color(palette.line)
            .child(strip)
            .child(Field::new(&self.input).search().compact())
            .into_any_element()
    }

    /// The tab's floats, one row each under one fluid hover fill.
    fn list(&self, shown: &[Float], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        let hover = FluidHover::new("floats-hover", window, cx)
            .fill(palette.raised)
            .radius(lattice_ui::shape::RADIUS_TARGET);
        let wide = self.width.get() >= WIDE;
        let rows: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(at, float)| hover.item(at, self.row(float, wide, cx)))
            .collect();
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(rows)
            .child(hover.highlight())
            .into_any_element()
    }

    /// One float: its kind, label and caption, then its section when the
    /// panel has the room.
    fn row(&self, float: &Float, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        let editor_font = cx.lattice().fonts.editor.clone();
        let kind = match float.kind {
            FloatKind::Figure => t!("Figure"),
            FloatKind::Table => t!("Table"),
        };
        let icon = match float.kind {
            FloatKind::Figure => Icon::IMAGE,
            FloatKind::Table => Icon::TABLE_2,
        };
        let label = float.label.clone();
        let hovered = float.label.clone();
        let places = self.places.clone();
        let row = div()
            .id(SharedString::from(format!("floats-row-{}", float.label)))
            .relative()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .py(px(7.))
            .rounded(lattice_ui::shape::RADIUS_TARGET)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.insert(&label.clone(), cx)))
            .on_hover(cx.listener(move |this, entered: &bool, _, cx| {
                if *entered {
                    this.preview = Some(hovered.clone());
                } else if this.preview.as_deref() == Some(hovered.as_str()) {
                    this.preview = None;
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(icon.element(px(13.), palette.text_secondary))
                    .child(
                        div()
                            .flex_none()
                            .text_color(palette.text_secondary)
                            .text_size(TextRole::Micro.font_size(TypeScale::Interface, cx))
                            .font_weight(FONT_WEIGHT_MEDIUM)
                            .child(kind),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(160.))
                            .truncate()
                            .font_family(editor_font)
                            .text_color(palette.accent)
                            .text_size(TextRole::Micro.font_size(TypeScale::Interface, cx))
                            .child(float.label.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_role(TextRole::Caption, cx)
                            .text_color(if float.caption.is_empty() {
                                palette.text_secondary
                            } else {
                                palette.text
                            })
                            .child(if float.caption.is_empty() {
                                t!("No caption").to_string()
                            } else {
                                float.caption.clone()
                            }),
                    ),
            )
            .when(wide && float.section.is_some(), |row| {
                row.child(
                    div()
                        .pl(px(19.))
                        .truncate()
                        .text_role(TextRole::Micro, cx)
                        .text_color(palette.text_secondary)
                        .child(float.section.clone().unwrap_or_default()),
                )
            });
        let row = self.float_drag(row, float, cx);
        let row = match &self.menu {
            Some(menu) => context_menu_trigger(row, menu, float.clone()),
            None => row,
        };
        let key = float.label.clone();
        measured(row, move |bounds, _| {
            places.borrow_mut().insert(key, bounds);
        })
    }

    /// The card a row's pointer opens: the reference card's
    /// (`lattice_editor::latex::reference_card::card_for`), over the row or
    /// under it, kept inside the window.
    fn preview_card(
        &self,
        float: &Float,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let index = self.index.as_ref()?.downgrade();
        let row = self.places.borrow().get(&float.label).copied()?;
        let last = self.card.get().map(|card| card.size);
        let viewport = window.viewport_size();
        let width = last
            .map_or(CARD_WIDTH, |size| size.width)
            .min(viewport.width - CARD_GAP * 2.);
        let height = last.map_or(px(0.), |size| size.height);
        let above = row.top() - CARD_GAP - height >= CARD_GAP;
        let left = (row.center().x - width / 2.)
            .min(viewport.width - CARD_GAP - width)
            .max(CARD_GAP);
        let (at, anchor) = if above {
            (point(left, row.top() - CARD_GAP), gpui::Anchor::BottomLeft)
        } else {
            (point(left, row.bottom() + CARD_GAP), gpui::Anchor::TopLeft)
        };
        let card = self.card.clone();
        let panel = cx.entity().downgrade();
        let record = canvas(
            move |bounds, _, cx| {
                if card.get().map(|card| card.size) != Some(bounds.size) {
                    card.set(Some(bounds));
                    panel.update(cx, |_, cx| cx.notify()).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let body = super::card::preview(float, &index, cx.entity().entity_id(), CARD_WIDTH, cx);
        Some(
            deferred(
                anchored()
                    .position(at)
                    .anchor(anchor)
                    .snap_to_window_with_margin(CARD_GAP)
                    .child(div().relative().child(body).child(record)),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The list's empty state: `None` for a manuscript with no floats yet,
    /// `Some(tab)` for a tab with none of its kind or none the filter keeps.
    fn empty(&self, filtered: Option<FloatTab>, cx: &mut Context<Self>) -> AnyElement {
        let (title, hint) = self.empty_words(filtered, cx);
        let palette = cx.palette().clone();
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .py(px(28.))
            .px(px(12.))
            .child(div().mb(px(8.)).child(research_art(
                Drawing::AnnotationFlags,
                px(144.),
                palette.input,
                cx,
            )))
            .child(
                div()
                    .text_role(TextRole::Subtitle, cx)
                    .text_color(palette.text)
                    .text_center()
                    .child(title),
            )
            .when_some(hint, |empty, hint| {
                empty.child(
                    div()
                        .mt(px(4.))
                        .max_w(px(280.))
                        .text_role(TextRole::Caption, cx)
                        .text_color(palette.text_secondary)
                        .text_center()
                        .child(hint),
                )
            })
            .into_any_element()
    }
}

impl FloatsPanel {
    /// `row` as a drag source of `float`: dropping it in a source writes
    /// `\ref{label}` there (`crate::editor_panel::floats`).
    fn float_drag(
        &self,
        row: gpui::Stateful<gpui::Div>,
        float: &Float,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let Some(project) = self.project.as_ref() else {
            return row;
        };
        let root = project.read(cx).root().to_string_lossy().into_owned();
        row.on_drag(
            super::drag::DraggedFloat::new(root, float),
            |dragged, _, _, cx| cx.new(|_| super::drag::FloatDragPreview(dragged.clone())),
        )
    }
}

impl Render for FloatsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let menu = ContextMenu::<Float>::keyed("floats-menu", window, cx);
        self.menu = Some(menu.clone());
        let shown = self.shown(cx);
        let filtered = !self.query(cx).trim().is_empty();
        let content = if self.rows.is_empty() {
            self.empty(None, cx)
        } else if shown.is_empty() {
            self.empty(filtered.then_some(self.tab), cx)
        } else {
            self.list(&shown, window, cx)
        };
        let preview = self
            .preview
            .as_ref()
            .and_then(|label| shown.iter().find(|float| &float.label == label).cloned())
            .and_then(|float| self.preview_card(&float, window, cx));
        let panel = cx.entity().downgrade();
        let width = self.width.clone();
        div()
            .id("floats-panel")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .bg(palette.input)
            .child(
                canvas(
                    move |bounds, _, _| width.set(bounds.size.width),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.header(window, cx))
                    .child(
                        div()
                            .id("floats-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(div().p(px(6.)).child(content)),
                    )
                    .child(FluidScrollbar::vertical("floats-scrollbar", &self.scroll)),
            )
            .children(preview)
            .children(ContextMenu::layer(
                &menu,
                window,
                cx,
                move |menu, float: &Float, _, _| {
                    let copy_label = float.label.clone();
                    let copy_ref = float.label.clone();
                    fn copy(
                        panel: &gpui::WeakEntity<FloatsPanel>,
                        label: String,
                        reference: bool,
                        cx: &mut App,
                    ) {
                        if let Some(panel) = panel.upgrade() {
                            panel.update(cx, |panel, cx| {
                                if let Some(float) = panel
                                    .rows
                                    .iter()
                                    .find(|float| float.label == label)
                                    .cloned()
                                {
                                    panel.copy(&float, reference, cx);
                                }
                            });
                        }
                    }
                    let with_label = panel.clone();
                    let with_reference = panel.clone();
                    menu.item(
                        MenuAction::new(t!("Copy label"), move |_, cx| {
                            copy(&with_label, copy_label.clone(), false, cx)
                        })
                        .icon(Icon::COPY),
                    )
                    .item(
                        MenuAction::new(t!("Copy \\ref{…}"), move |_, cx| {
                            copy(&with_reference, copy_ref.clone(), true, cx)
                        })
                        .icon(Icon::LINK),
                    )
                },
            ))
    }
}
