//! Pages built ahead of time ([`prewarm`]): one per entry and window, hidden,
//! which the next island of that entry built in that window takes instead
//! of building its own. Opening a Markdown file, or a `.tex` file in its
//! Visual view, spent most of its wait building the webview and loading the
//! page's scripts before the page could be sent the document; a page taken
//! here is already listening, so its island's owner hears
//! [`IslandEvent::Ready`](super::IslandEvent::Ready) at once and only the
//! document is left to draw. A page woken from hibernation takes one too.
//!
//! A spare is built as its island would build it (`build::builder_for`),
//! without the island: its project files are unset until an island takes it
//! (`Served::files`), and what the page sends, its ready message first, waits
//! in the bridge's channel until that island reads it. Every build of an
//! island whose config asks for it ([`IslandConfig::prewarm`]) starts the
//! window's next spare a moment later, once the page just opened has drawn,
//! so the two never compete.
//!
//! macOS only: on Windows the webview is built outside GPUI's updates
//! (`detached.rs`); elsewhere nothing is built ahead.

use gpui::{Context, Window};
#[cfg(not(target_os = "macos"))]
use {super::IslandConfig, gpui::App};

use super::{Island, build::BuiltWebView};

#[cfg(target_os = "macos")]
pub(super) use pool::replenish;
#[cfg(target_os = "macos")]
pub use pool::{drop_spares, prewarm, spares_in};

#[cfg(target_os = "macos")]
mod pool {
    use std::{collections::HashMap, time::Duration};

    use anyhow::Context as _;
    use gpui::{AnyWindowHandle, App, Hsla, SharedString, Subscription, Window};
    use gpui_webview::WebView;
    use lattice_ui::ActiveLattice as _;

    use super::super::{
        IslandConfig,
        build::{BuiltWebView, builder_for},
    };
    use crate::{navigation::FrameOrigins, protocol::Served};

    /// How long after an island of a prewarmed entry is built its window's
    /// next spare is: the page just opened has drawn by then.
    const REPLENISH_AFTER: Duration = Duration::from_secs(3);

    /// One page built ahead of time, with what its builder shares.
    pub(in crate::island) struct Spare {
        window: AnyWindowHandle,
        config: IslandConfig,
        /// The ground it was built on, the config's in the theme then.
        ground: Option<Hsla>,
        pub(in crate::island) served: Served,
        pub(in crate::island) frame_origins: FrameOrigins,
        pub(in crate::island) built: BuiltWebView,
    }

    #[derive(Default)]
    struct Spares {
        pages: Vec<Spare>,
        /// Bumped by [`drop_spares`], so a spare started before it is not
        /// built after it.
        generations: HashMap<SharedString, u64>,
        _closed: Option<Subscription>,
    }

    impl gpui::Global for Spares {}

    impl Spares {
        fn generation(&self, entry: &str) -> u64 {
            self.generations.get(entry).copied().unwrap_or_default()
        }
    }

    /// Build a page of `config`'s entry in `window` now, hidden, for the next
    /// island of that entry built there; nothing when the window has one.
    pub fn prewarm(config: IslandConfig, window: &mut Window, cx: &mut App) {
        let handle = window.window_handle();
        if !config.prewarm
            || cx
                .default_global::<Spares>()
                .pages
                .iter()
                .any(|spare| spare.window == handle && spare.config.entry == config.entry)
        {
            return;
        }
        watch_closed_windows(cx);
        let served = Served::new(config.bundle.clone(), None);
        let frame_origins = FrameOrigins::default();
        let ground = config.ground.map(|ground| ground(cx.palette()));
        let built = builder_for(&config, ground, &served, &frame_origins).and_then(|pending| {
            // Built hidden, as it stays until an island takes it and hides
            // it as it hides a page it builds itself. Dropped unused, it
            // leaves the keyboard with the page being typed in or dragged
            // (gpui/patches/gpui-webview-hide-leaves-keyboard.diff).
            let webview = WebView::build(pending.builder.with_visible(false), window, cx)
                .context("building a page ahead of time")?;
            Ok(BuiltWebView {
                webview,
                inbox: pending.inbox,
                token: pending.token,
            })
        });
        match built {
            Ok(built) => {
                log::debug!("{}: a page built ahead", config.name);
                cx.default_global::<Spares>().pages.push(Spare {
                    window: handle,
                    config,
                    ground,
                    served,
                    frame_origins,
                    built,
                });
            }
            Err(error) => log::warn!("{}: {error:#}", config.name),
        }
    }

    /// Drop every window's spare of `entry` (`latex/index.html`): what it
    /// stands ready for will not be opened.
    pub fn drop_spares(entry: &'static str, cx: &mut App) {
        let entry = SharedString::from(entry);
        let spares = cx.default_global::<Spares>();
        spares.pages.retain(|spare| spare.config.entry != entry);
        *spares.generations.entry(entry).or_default() += 1;
    }

    /// The entries `window` keeps a page built ahead for.
    pub fn spares_in(window: AnyWindowHandle, cx: &App) -> Vec<SharedString> {
        cx.try_global::<Spares>()
            .map(|spares| {
                spares
                    .pages
                    .iter()
                    .filter(|spare| spare.window == window)
                    .map(|spare| spare.config.entry.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The spare for an island of `config` in `window`, taken out of the
    /// pool. One built under another ground (the theme changed since) would
    /// show that colour until it draws, so it is dropped instead.
    pub(in crate::island) fn take(
        config: &IslandConfig,
        window: &Window,
        cx: &mut App,
    ) -> Option<Spare> {
        let handle = window.window_handle();
        let spares = cx.try_global::<Spares>()?;
        let index = spares.pages.iter().position(|spare| {
            spare.window == handle
                && spare.config.entry == config.entry
                && spare.config.name == config.name
        })?;
        let spare = cx.default_global::<Spares>().pages.swap_remove(index);
        let ground = config.ground.map(|ground| ground(cx.palette()));
        (spare.ground == ground).then_some(spare)
    }

    /// Build `window`'s next spare of `config`'s entry a moment from now.
    pub(in crate::island) fn replenish(config: IslandConfig, window: &mut Window, cx: &mut App) {
        let handle = window.window_handle();
        let entry = config.entry.clone();
        let generation = cx.default_global::<Spares>().generation(&entry);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(REPLENISH_AFTER).await;
            handle
                .update(cx, |_, window, cx| {
                    if cx.default_global::<Spares>().generation(&entry) == generation {
                        prewarm(config, window, cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    /// A closed window's spares go with it.
    fn watch_closed_windows(cx: &mut App) {
        if cx.default_global::<Spares>()._closed.is_some() {
            return;
        }
        let closed = cx.on_window_closed(|cx, id| {
            cx.default_global::<Spares>()
                .pages
                .retain(|spare| spare.window.window_id() != id);
        });
        cx.default_global::<Spares>()._closed = Some(closed);
    }
}

/// Nothing is built ahead off macOS.
#[cfg(not(target_os = "macos"))]
pub fn prewarm(_: IslandConfig, _: &mut Window, _: &mut App) {}

#[cfg(not(target_os = "macos"))]
pub fn drop_spares(_: &'static str, _: &mut App) {}

#[cfg(not(target_os = "macos"))]
pub fn spares_in(_: gpui::AnyWindowHandle, _: &App) -> Vec<&'static str> {
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn replenish(_: IslandConfig, _: &mut Window, _: &mut App) {}

impl Island {
    /// The window's spare of this island's entry, made this island's own:
    /// its project files, and what the owner granted or let its frames load
    /// before this build, carried over.
    #[cfg(target_os = "macos")]
    pub(super) fn take_spare(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<BuiltWebView> {
        if !self.config.prewarm || self.file_drops {
            return None;
        }
        let spare = pool::take(&self.config, window, cx)?;
        spare.served.files.replace(self.config.files.clone());
        spare.served.grants.replace(self.served.grants.take());
        spare.served.log.replace(self.served.log.take());
        if let (Ok(ours), Ok(mut theirs)) = (self.frame_origins.lock(), spare.frame_origins.lock())
        {
            theirs.extend(ours.iter().cloned());
        }
        self.served = spare.served;
        self.frame_origins = spare.frame_origins;
        self.stats.prewarmed += 1;
        log::debug!("{}: took a page built ahead", self.config.name);
        Some(spare.built)
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn take_spare(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<BuiltWebView> {
        None
    }
}
