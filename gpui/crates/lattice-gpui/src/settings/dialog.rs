//! Settings, the dialog (`src/settings/settings-dialog.tsx`; dialogs.css
//! `.settings-*`): a dialog of 860 × 640 (the window less 20px a side) on
//! the dialog corner, rising in as every dialog does.
//!
//! The left column (200px, the chrome surface, the hairline at its right)
//! holds the search and the sections, grouped under micro labels; the
//! pointer's fill glides between the sections on the fast tier as the Tauri
//! app's fluid hover does, and leaves the chosen section, which wears the
//! accent wash and the accent ink at semibold, alone. While the search holds
//! a query its results replace the sections: each names the setting and
//! where it lives, the arrows move through them and Enter opens one, which
//! brings its row into view and washes it for a moment. The page scrolls on
//! the panel surface, back to its top whenever the section changes. There is
//! no title bar: each page's title names it, and the X floats in the corner.
//!
//! At 560px of dialog or less the two columns take turns: the sections are
//! a list of cards with chevrons under a "Settings" title, a section opens
//! as a page with a way back, and Escape goes back before it closes.
//!
//! The sections are the Tauri app's, in its order (`nav.rs`); which page
//! each draws, and what a page keeps once drawn, is `pages.rs`.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, WeakEntity, Window, canvas, div, point, prelude::FluentBuilder as _, px,
    svg,
};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_i18n::t;
use lattice_settings::SettingsTab;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _, TypeScale,
    components::{LayerPlacement, ModalLayer, rise_in},
};

use super::localized::LocalizedPlaceholder as _;
use super::{
    controls::PageWidth,
    over_synara::CARD_RADIUS,
    search::{self, Entry},
};
use crate::{project::Project, shell::Shell};

/// The dialog's largest size (`--dialog-large-*`).
const DIALOG_WIDTH: Pixels = px(860.);
const DIALOG_HEIGHT: Pixels = px(640.);
/// At or below this dialog width the sections and the page take turns.
const NARROW_WIDTH: Pixels = px(560.);
pub(super) const NAV_WIDTH: Pixels = px(200.);
/// How long a revealed row stays washed (`settings-row-reveal`).
const REVEAL: Duration = Duration::from_millis(1600);

/// What the dialog asks of the window.
pub enum SettingsEvent {
    Close,
    /// Settings › Editor & builds › Auxiliary files › Clean.
    CleanBuildFiles,
}

/// The editable state a page keeps while Settings is open.
pub struct Fields {
    pub search: Entity<InputState>,
    pub author_name: Entity<InputState>,
    pub source_font_name: Entity<InputState>,
    pub prose_font_name: Entity<InputState>,
    /// Each settings page's sliders, made as Settings opens (`sliders`).
    pub sliders: super::sliders::Sliders,
    /// Settings › Terminal's sliders, fields and lists.
    pub terminal: super::terminal_pane::TerminalFields,
    /// Whether a face is being typed by name ("Other font…").
    pub source_other: bool,
    /// Whether the Open tabs row shows its slider ("Custom…"), kept while the
    /// slider is dragged across the presets it passes.
    pub open_tabs_custom: bool,
    pub prose_other: bool,
    /// The custom accent's popover is open.
    pub custom_accent_open: bool,
    pub custom_accent: Entity<InputState>,
    /// The themes the Palette row offers (`theme_files::load`).
    pub themes: Vec<super::theme_files::ThemeEntry>,
    /// Why the last theme install, removal or folder reveal failed.
    pub theme_error: Option<SharedString>,
}

pub struct SettingsDialog {
    pub(super) tab: SettingsTab,
    pub(super) fields: Fields,
    /// Settings › Logs (`logs_pane`), which keeps its search and level.
    pub(crate) logs: Entity<super::logs_pane::LogsPane>,
    shell: WeakEntity<Shell>,
    /// Settings › Providers' page, the window's Agent settings surface.
    providers: Entity<crate::agent::SynaraSurface>,
    pub(super) project: Option<Entity<Project>>,
    /// The Git or Overleaf name that signs comments ahead of "Your name".
    pub(super) known_author: Option<String>,
    /// The window's live preview, for its rows in Editor & builds.
    live_preview: Option<Entity<crate::live_preview::LivePreview>>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    pub(super) query: String,
    /// The result the arrows have reached.
    pub(super) result: usize,
    /// The row a result opened, and when, washed for a moment.
    pub(super) reveal: Option<(Entry, Instant)>,
    /// Each row's place in the page, written as it is drawn, for revealing.
    pub(super) rows: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    viewport: Rc<RefCell<Bounds<Pixels>>>,
    /// The close button's place in the window, as last laid out.
    pub(super) close_button: Rc<Cell<Bounds<Pixels>>>,
    /// In the narrow form, a section's page is open (not the list).
    pub(super) narrow_page: bool,
    /// The search result the pointer's fill was on as last adopted, so only
    /// a new one moves the arrows' place.
    pub(super) results_adopted: Option<usize>,
    /// The sections' fluid hover as last drawn, for a scripted check.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(super) nav_hover: Option<lattice_ui::fluid_hover::FluidHover>,
    /// Settings › Overleaf's view of the account, once the page is drawn.
    pub(super) overleaf: Option<Entity<super::overleaf_pane::OverleafConnection>>,
    /// What the other pages keep once drawn.
    pub(super) pages: super::pages::PageStates,
    _reveal_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsDialog {}

impl Focusable for SettingsDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsDialog {
    pub fn new(
        shell: WeakEntity<Shell>,
        providers: Entity<crate::agent::SynaraSurface>,
        project: Option<Entity<Project>>,
        live_preview: Option<Entity<crate::live_preview::LivePreview>>,
        tab: Option<SettingsTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = super::get(cx).clone();
        let appearance = &settings.appearance;
        let input = |value: &str,
                     placeholder: SharedString,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let value = value.to_owned();
            cx.new(move |cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let search = cx.new(|cx| {
            InputState::new(window, cx).localized_placeholder(|| t!("Search"), window, cx)
        });
        // The name Git or Overleaf signs comments with ahead of this one,
        // read as Settings opens (where a writer goes after signing in).
        let root = project
            .as_ref()
            .map(|project| project.read(cx).root().to_path_buf());
        let known_author = crate::annotations::store::known_name(root.as_deref());
        let author_name = cx.new(|cx| {
            let known = known_author.clone();
            let mut state = InputState::new(window, cx).localized_placeholder(
                move || known.clone().unwrap_or_else(|| t!("Anonymous").to_string()),
                window,
                cx,
            );
            state.set_value(settings.author_name.clone(), window, cx);
            state
        });
        let listed_source = super::appearance_pane::SOURCE_FACES
            .iter()
            .any(|(family, _)| *family == appearance.source_font);
        let listed_prose = super::appearance_pane::PROSE_FACES
            .iter()
            .any(|(family, _)| *family == appearance.prose_font);
        let source_other = !appearance.source_font.is_empty() && !listed_source;
        let prose_other = !appearance.prose_font.is_empty() && !listed_prose;
        let source_font_name = input(
            if source_other {
                &appearance.source_font
            } else {
                ""
            },
            "Fira Code".into(),
            window,
            cx,
        );
        let prose_font_name = input(
            if prose_other {
                &appearance.prose_font
            } else {
                ""
            },
            "Fira Code".into(),
            window,
            cx,
        );
        let custom_accent = input(
            appearance
                .accent
                .custom_rgb()
                .map_or("", |_| appearance.accent.tag()),
            "#3D7AF2".into(),
            window,
            cx,
        );
        let sliders = super::sliders::Sliders::new(appearance, cx);
        let terminal = super::terminal_pane::TerminalFields::new(&settings.terminal, window, cx);

        let mut subscriptions = vec![
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.result = 0;
                    cx.notify();
                }
            }),
            cx.subscribe(&author_name, |_, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let name = input.read(cx).value().to_string();
                    super::update(cx, |settings| settings.author_name = name);
                }
            }),
            cx.subscribe(&source_font_name, |_, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let name = lattice_settings::normalize_font_name(Some(
                        &serde_json::Value::String(input.read(cx).value().to_string()),
                    ));
                    super::update_appearance(cx, |appearance| appearance.source_font = name);
                }
            }),
            cx.subscribe(&prose_font_name, |_, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let name = lattice_settings::normalize_font_name(Some(
                        &serde_json::Value::String(input.read(cx).value().to_string()),
                    ));
                    super::update_appearance(cx, |appearance| appearance.prose_font = name);
                }
            }),
            cx.subscribe(&custom_accent, |_, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().trim().to_string();
                    let text = if text.starts_with('#') {
                        text
                    } else {
                        format!("#{text}")
                    };
                    if let Some(accent @ lattice_settings::Accent::Custom(_)) =
                        lattice_settings::Accent::parse(&text)
                    {
                        super::update_appearance(cx, |appearance| appearance.accent = accent);
                    }
                }
            }),
        ];
        subscriptions.extend(sliders.subscribe(cx));
        subscriptions.extend(terminal.subscribe(cx));
        // What MCP's page asks of the MCP host, from its section under
        // Synara's connections.
        subscriptions.push(cx.subscribe(
            &providers,
            |this, _, action: &crate::agent::McpHostAction, cx| {
                super::mcp_host_pane::act(this, action.clone(), cx)
            },
        ));
        // An edit from outside (the file, another window) moves the sliders.
        subscriptions.push(cx.observe_global_in::<super::AppSettings>(
            window,
            |this, window, cx| {
                this.sync_sliders(window, cx);
                cx.notify();
            },
        ));
        if let Some(project) = &project {
            subscriptions.push(cx.observe(project, |_, _, cx| cx.notify()));
        }
        // The live preview's rows follow its download, its state and a
        // removal.
        if let Some(live) = &live_preview {
            subscriptions.push(cx.observe(live, |_, _, cx| cx.notify()));
        }
        subscriptions.push(cx.on_release(|this: &mut Self, cx| {
            this.providers
                .update(cx, |surface, cx| surface.set_shown(false, cx));
        }));

        let tab = super::pages::drawn(tab.unwrap_or(settings.settings_tab));
        let logs = cx.new(|cx| super::logs_pane::LogsPane::new(window, cx));
        Self {
            tab,
            logs,
            fields: Fields {
                search,
                author_name,
                source_font_name,
                prose_font_name,
                sliders,
                terminal,
                source_other,
                open_tabs_custom: appearance.max_open_tabs != 0
                    && !super::appearance_pane::TAB_LIMIT_PRESETS
                        .contains(&appearance.max_open_tabs),
                prose_other,
                custom_accent_open: false,
                custom_accent,
                themes: super::theme_files::load(),
                theme_error: None,
            },
            shell,
            providers,
            project,
            known_author,
            live_preview,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            query: String::new(),
            result: 0,
            reveal: None,
            rows: Rc::default(),
            viewport: Rc::default(),
            close_button: Rc::default(),
            narrow_page: false,
            results_adopted: None,
            nav_hover: None,
            overleaf: None,
            pages: Default::default(),
            _reveal_task: None,
            _subscriptions: subscriptions,
        }
    }

    /// The search box's placeholder as it draws.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn search_placeholder(&self, cx: &App) -> SharedString {
        self.fields
            .search
            .read(cx)
            .presentation()
            .placeholder()
            .clone()
    }

    /// Put the keyboard in the search, as Settings opens: typing is how most
    /// people look for a setting. Called once the modal layer, which takes
    /// focus as it first draws, has drawn.
    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.fields
            .search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    /// The page on screen.
    /// Settings › Overleaf's view of the account, once the page has drawn.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn overleaf_connection(&self) -> Option<Entity<super::overleaf_pane::OverleafConnection>> {
        self.overleaf.clone()
    }

    /// The Synara settings surface the Agent pages show.
    pub(super) fn providers(&self) -> Entity<crate::agent::SynaraSurface> {
        self.providers.clone()
    }

    /// The window Settings is open in.
    pub(super) fn shell(&self) -> WeakEntity<Shell> {
        self.shell.clone()
    }

    pub fn tab(&self) -> SettingsTab {
        self.tab
    }

    /// The row a search result revealed, while it is washed.
    pub fn revealed_row(&self) -> Option<&'static str> {
        self.reveal.as_ref().and_then(|(entry, _)| entry.id)
    }

    /// The search results' labels, for a scenario.
    pub fn result_labels(&self, cx: &App) -> Vec<String> {
        self.results(cx)
            .into_iter()
            .map(|entry| entry.label)
            .collect()
    }

    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let appearance = super::get(cx).appearance.clone();
        // A face set elsewhere (Undo, the file) shows as typed when unlisted;
        // not while its name is being typed, nor an empty one.
        for (other, name, face, faces) in [
            (
                &mut self.fields.source_other,
                &self.fields.source_font_name,
                &appearance.source_font,
                super::appearance_pane::SOURCE_FACES,
            ),
            (
                &mut self.fields.prose_other,
                &self.fields.prose_font_name,
                &appearance.prose_font,
                super::appearance_pane::PROSE_FACES,
            ),
        ] {
            if face.is_empty() || name.read(cx).focus_handle(cx).is_focused(window) {
                continue;
            }
            *other = !faces.iter().any(|(family, _)| family == face);
            if *other && name.read(cx).value().trim() != face {
                name.update(cx, |input, cx| input.set_value(face.clone(), window, cx));
            }
        }
        self.fields.sliders.sync(&appearance, window, cx);
        let terminal = super::get(cx).terminal.clone();
        self.fields.terminal.sync(&terminal, window, cx);
    }

    /// Settings › Providers' page is shown while its tab is open.
    pub fn sync_providers(&self, cx: &mut App) {
        // Providers, MCP, Skills, Usage & limits and Archived threads share the one page.
        let shown = super::providers_pane::section(self.tab).is_some();
        self.providers
            .update(cx, |surface, cx| surface.set_shown(shown, cx));
    }

    /// Scroll the page to its end, for a scenario's screenshot.
    #[cfg(target_os = "macos")]
    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        let max = self.scroll.max_offset().y;
        self.scroll.set_offset(point(px(0.), -max));
        cx.notify();
    }

    /// Open a section's page; Settings reopens on it next time.
    pub fn open_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        let tab = super::pages::drawn(tab);
        if tab != self.tab {
            self.tab = tab;
            self.sync_providers(cx);
            // Every page shares the viewport, which starts at its top.
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.rows.borrow_mut().clear();
        }
        self.narrow_page = true;
        super::update(cx, |settings| settings.settings_tab = tab);
        cx.notify();
    }

    /// Open a search result: its page, its row brought into view and washed.
    pub fn open_entry(&mut self, entry: Entry, cx: &mut Context<Self>) {
        self.open_tab(entry.tab, cx);
        // A row on Synara's page (MCP's host section) is the page's to
        // scroll to and wash; the dialog has no row of its own there.
        if let Some(row) = entry.id
            && super::providers_pane::section(entry.tab).is_some()
        {
            self.providers
                .update(cx, |surface, cx| surface.reveal_row(row, cx));
        } else if entry.id.is_some() {
            self.reveal = Some((entry, Instant::now()));
            // Scrolled once the page has drawn and its rows are measured.
            self._reveal_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                this.update(cx, |this, cx| this.scroll_to_reveal(cx)).ok();
                // Redraw while the wash fades.
                let start = Instant::now();
                while start.elapsed() < REVEAL {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
                this.update(cx, |this, cx| {
                    this.reveal = None;
                    cx.notify();
                })
                .ok();
            }));
        }
        cx.notify();
    }

    /// Centre the revealed row in the page.
    fn scroll_to_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.reveal.as_ref().and_then(|(entry, _)| entry.id) else {
            return;
        };
        let Some(row) = self.rows.borrow().get(id).copied() else {
            return;
        };
        let viewport = *self.viewport.borrow();
        let offset = self.scroll.offset();
        // The row's place in the page, wherever the page is scrolled to.
        let in_page = row.top() - viewport.top() - offset.y;
        let target = in_page - (viewport.size.height - row.size.height) / 2.;
        let max = self.scroll.max_offset().y;
        self.scroll
            .set_offset(point(px(0.), -target.clamp(px(0.), max.max(px(0.)))));
        cx.notify();
    }

    /// How washed a row is now: 1 as it is revealed, fading to 0.
    pub(super) fn revealed(&self, id: &str) -> f32 {
        match &self.reveal {
            Some((entry, at)) if entry.id == Some(id) => {
                let t = at.elapsed().as_secs_f32() / REVEAL.as_secs_f32();
                // `settings-row-reveal`: the wash holds, then eases away.
                if t < 0.25 {
                    1.
                } else {
                    (1. - (t - 0.25) / 0.75).clamp(0., 1.)
                }
            }
            _ => 0.,
        }
    }

    /// A row's place, recorded as it is drawn.
    pub(super) fn measure(&self, id: &'static str) -> AnyElement {
        let rows = self.rows.clone();
        canvas(
            move |bounds, _, _| {
                rows.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    pub(super) fn clean(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::CleanBuildFiles);
    }

    /// The window is cleaning its build files or building.
    pub(super) fn busy(&self, cx: &App) -> (bool, bool) {
        self.shell
            .upgrade()
            .map(|shell| shell.read(cx).settings_busy(cx))
            .unwrap_or((false, false))
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }

    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        self.narrow_page = false;
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let searching = !self.query().trim().is_empty();
        let narrow = self.is_narrow(window);
        match key {
            "escape" if narrow && self.narrow_page => {
                self.back(cx);
                cx.stop_propagation();
            }
            "down" | "up" | "enter" if searching => {
                let results = self.results(cx);
                if results.is_empty() {
                    return;
                }
                match key {
                    "down" => self.result = (self.result + 1).min(results.len() - 1),
                    "up" => self.result = self.result.saturating_sub(1),
                    _ => {
                        let entry = results[self.result.min(results.len() - 1)].clone();
                        self.open_entry(entry, cx);
                    }
                }
                cx.stop_propagation();
                cx.notify();
            }
            _ => {}
        }
    }

    /// The window's live preview, for its rows in Editor & builds.
    pub(super) fn live_preview(&self) -> Option<Entity<crate::live_preview::LivePreview>> {
        self.live_preview.clone()
    }

    fn query(&self) -> String {
        self.query.clone()
    }

    pub(super) fn results(&self, cx: &App) -> Vec<Entry> {
        let mut entries = search::entries(self.project.is_some(), self.known_author.as_deref());
        if self
            .live_preview()
            .is_some_and(|live| live.read(cx).available())
        {
            entries = search::with_live_preview(entries);
        }
        search::search(&entries, &self.fields.search.read(cx).value())
    }

    fn dialog_size(window: &Window) -> (Pixels, Pixels) {
        let viewport = window.viewport_size();
        (
            DIALOG_WIDTH.min(viewport.width - px(40.)),
            DIALOG_HEIGHT.min(viewport.height - px(40.)),
        )
    }

    fn is_narrow(&self, window: &Window) -> bool {
        Self::dialog_size(window).0 <= NARROW_WIDTH
    }

    /// The page on the right.
    fn content(
        &mut self,
        narrow: bool,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let page_width = PageWidth {
            narrow_dialog: narrow,
            width,
        };
        // The log fills the page and scrolls inside its card instead.
        if self.tab == SettingsTab::Logs {
            return self.logs_page(page_width, narrow, cx);
        }
        let page = super::pages::draw(self, page_width, window, cx);
        let viewport = self.viewport.clone();
        div()
            .relative()
            .children(lattice_ui::parity::probe("settings/content"))
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(palette.panel)
            .child(
                canvas(
                    move |bounds, _, _| *viewport.borrow_mut() = bounds,
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .id("settings-page")
                    .size_full()
                    .when(super::providers_pane::section(self.tab).is_some(), |this| {
                        this.flex().flex_col()
                    })
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .when(narrow, |this| this.child(self.back_button(cx)))
                    .child(page),
            )
            .into_any_element()
    }

    /// Settings › Logs: the title over the pane, which takes the rest of the
    /// page's height, its bottom inset matching the sides.
    fn logs_page(&self, width: PageWidth, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        let inset = width.inset();
        div()
            .relative()
            .children(lattice_ui::parity::probe("settings/content"))
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(palette.panel)
            .flex()
            .flex_col()
            .when(narrow, |this| this.child(self.back_button(cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .pt(if narrow { px(8.) } else { px(32.) })
                    .px(inset)
                    .pb(inset)
                    .flex()
                    .flex_col()
                    .child(
                        div().flex().mb(px(24.)).child(
                            div()
                                .relative()
                                .text_role_in(TextRole::Title, TypeScale::Settings, cx)
                                .text_color(palette.text)
                                .children(lattice_ui::parity::probe("settings/title"))
                                .children(lattice_ui::parity::text_probe(
                                    "settings/title",
                                    0,
                                    t!("Logs"),
                                ))
                                .child(t!("Logs")),
                        ),
                    )
                    .child(div().flex_1().min_h_0().child(self.logs.clone())),
            )
            .into_any_element()
    }

    fn back_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette().clone();
        div()
            .id("settings-back")
            .flex()
            .items_center()
            .gap(px(2.))
            .w_full()
            .h(px(44.))
            .pl(px(8.))
            .pr(px(10.))
            .bg(palette.panel)
            .cursor_pointer()
            .text_role_in(TextRole::BodyCompact, TypeScale::Settings, cx)
            .line_height(gpui::relative(1.))
            .text_color(palette.accent)
            .child(
                svg()
                    .path(Icon::CHEVRON_LEFT.path())
                    .size(px(15.))
                    .text_color(palette.accent),
            )
            .child(t!("Settings"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.back(cx)))
            .into_any_element()
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let (width, height) = Self::dialog_size(window);
        let narrow = width <= NARROW_WIDTH;
        let show_nav = !narrow || !self.narrow_page;
        let show_page = !narrow || self.narrow_page;
        let content_width = if narrow { width } else { width - NAV_WIDTH };
        let nav = show_nav.then(|| self.nav(narrow, window, cx));
        let page = show_page.then(|| self.content(narrow, content_width, window, cx));
        let card = div()
            .id("settings-modal")
            .children(lattice_ui::parity::probe("settings/modal"))
            .key_context("SettingsDialog")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .w(width)
            .h(height)
            .rounded(CARD_RADIUS)
            .overflow_hidden()
            .bg(palette.panel)
            .shadow(lattice_ui::Elevation::Dialog.shadows(&palette))
            .children(nav)
            .children(page)
            .child(self.card_shape(cx))
            .child(self.close_button(cx));
        let this = cx.entity();
        let sheet = super::pages::sheet(self, cx);
        let layer = ModalLayer::new(
            "settings-layer",
            LayerPlacement::Center,
            div()
                .w(width)
                .h(height)
                .child(rise_in("settings-rise", card)),
            move |_, cx| this.update(cx, |this, cx| this.close(cx)),
        );
        // A page's sheet stands over the whole window, as a layer of its own
        // beside Settings', so Escape closes it before Settings.
        div().absolute().inset_0().child(layer).children(sheet)
    }
}
