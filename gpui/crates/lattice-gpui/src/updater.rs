//! The app updater: a check at launch, on system wake and app activation, and
//! every hour by wall-clock time, an offer ("New version {version}",
//! Update now), the download with its progress, the install, and the restart
//! into it; Lattice ▸ Check for Updates… checks at once and says when nothing
//! is new. A restart that would stop a build asks first ("Restart Lattice
//! now?"), and every window saves its open edits before it (`on_app_quit`).
//! The offer to restart later ("Lattice {version} is ready") comes with the
//! automatic mode's Settings row.
//!
//! Its channel is the flavor's (`crate::flavor`). Lattice reads its own
//! `latest-native.json` beside the Tauri app's `latest.json`, always, as the
//! Tauri app reads its own. Lattice Beta reads
//! its own channel, apart from the Tauri app's, and only once the writer turns
//! on Settings › Editor & builds › Beta updates (`appUpdates`): until then it
//! checks nothing, the menu has no Check for Updates…, and Report a problem
//! files at once. Both are signed with the Tauri updater's key
//! (`scripts/gpui-bundle.mjs` signs them, as tauri-action signs the Tauri
//! app's). `LATTICE_GPUI_UPDATER_ENDPOINT` names another manifest (a local
//! feed, for rehearsing a release); what it offers is still checked against
//! that key and installed only when newer.
//!
//! From 0.20.0 Lattice is the only app on a Mac: the classic (Tauri) app's
//! feed hands every Mac the native archive, and there is no way back to the
//! classic version from here.

pub mod install;
pub mod manifest;
#[cfg(target_os = "macos")]
mod relaunch;
mod schedule;

use std::time::SystemTime;

use gpui::{App, AppContext as _, Context, Entity, Global, MenuItem, Task};
use lattice_i18n::{t, tc};
use lattice_ui::components::{ToastLevel, ToastProgress};

use crate::{
    app_log::{self, Level, NewEntry},
    notices::{self, Notice, NoticeAction},
};

/// Where a release channel's manifest is, asked in order until one answers,
/// and the minisign public key its archives are signed with (base64, as
/// `tauri.conf.json` keeps it).
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub endpoints: Vec<String>,
    pub public_key: String,
}

/// The channel this run updates from: the flavor's manifest, or the one
/// `LATTICE_GPUI_UPDATER_ENDPOINT` names, checked with the Tauri updater's
/// public key (`plugins.updater.pubkey` in tauri.conf.json).
pub fn channel() -> Option<Channel> {
    channel_from(
        "LATTICE_GPUI_UPDATER_ENDPOINT",
        crate::flavor::current()
            .endpoints
            .iter()
            .map(ToString::to_string)
            .collect(),
    )
}

/// The Tauri app's updater settings (`plugins.updater` in tauri.conf.json),
/// read at build time.
fn tauri_updater() -> Option<serde_json::Value> {
    let mut config: serde_json::Value =
        serde_json::from_str(include_str!("../../../../src-tauri/tauri.conf.json")).ok()?;
    Some(config["plugins"]["updater"].take())
}

/// `endpoints`, or only the one the variable `env` names, with the
/// updater's key.
fn channel_from(env: &str, endpoints: Vec<String>) -> Option<Channel> {
    let public_key = tauri_updater()?["pubkey"].as_str()?.to_string();
    let endpoints = std::env::var(env)
        .ok()
        .filter(|endpoint| !endpoint.is_empty())
        .map_or(endpoints, |endpoint| vec![endpoint]);
    Some(Channel {
        endpoints,
        public_key,
    })
}

use self::schedule::{
    DismissedOffer, LastCheck, LastCheckOutcome, WAKE_SETTLE, next_poll_delay, should_check,
    should_check_after_wake, should_offer,
};

const NOTICE_KEY: &str = "app-update";

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available(manifest::Release),
    Downloading {
        version: String,
        progress: Option<f32>,
    },
    Installing(String),
    /// Installed on disk, used from the next launch or a restart.
    Ready(String),
    Error(String),
}

pub struct Updater {
    channel: Option<Channel>,
    pub phase: Phase,
    automatic: bool,
    last_check: Option<LastCheck>,
    dismissed: Option<DismissedOffer>,
    _task: Option<Task<()>>,
    _schedule: Option<Task<()>>,
    _wake: Option<Task<()>>,
    #[cfg(target_os = "macos")]
    _activation: Option<Task<()>>,
}

struct UpdaterGlobal(Entity<Updater>);
impl Global for UpdaterGlobal {}

/// Make the updater; with a channel, check at launch, on system wake and app
/// activation, and every hour by wall-clock time while it is on.
pub fn install(scripted: bool, cx: &mut App) -> Entity<Updater> {
    let updater = cx.new(|cx| {
        let mut updater = Updater {
            channel: channel(),
            phase: Phase::Idle,
            automatic: !scripted,
            last_check: None,
            dismissed: None,
            _task: None,
            _schedule: None,
            _wake: None,
            #[cfg(target_os = "macos")]
            _activation: None,
        };
        if updater.channel.is_some() && !scripted {
            updater._schedule = Some(cx.spawn(
                async move |this: gpui::WeakEntity<Updater>, cx: &mut gpui::AsyncApp| {
                    loop {
                        let delay = match this.update(cx, |this, cx| {
                            this.check_if_due(cx);
                            next_poll_delay(SystemTime::now(), this.last_check)
                        }) {
                            Ok(delay) => delay,
                            Err(_) => return,
                        };
                        cx.background_executor().timer(delay).await;
                    }
                },
            ));
            let mut wakes = crate::overleaf::network::wakes();
            updater._wake = Some(cx.spawn(
                async move |this: gpui::WeakEntity<Updater>, cx: &mut gpui::AsyncApp| {
                    use futures::StreamExt as _;
                    while wakes.next().await.is_some() {
                        let woke_at = SystemTime::now();
                        // Give Wi-Fi and DNS a moment to come back after wake before fetching.
                        cx.background_executor().timer(WAKE_SETTLE).await;
                        while wakes.try_recv().is_ok() {}
                        if this
                            .update(cx, |this, cx| this.check_after_wake(woke_at, cx))
                            .is_err()
                        {
                            return;
                        }
                    }
                },
            ));
            #[cfg(target_os = "macos")]
            {
                let mut activations = app_activations();
                updater._activation = Some(cx.spawn(
                    async move |this: gpui::WeakEntity<Updater>, cx: &mut gpui::AsyncApp| {
                        use futures::StreamExt as _;
                        while activations.next().await.is_some() {
                            while activations.try_recv().is_ok() {}
                            if this.update(cx, |this, cx| this.check_if_due(cx)).is_err() {
                                return;
                            }
                        }
                    },
                ));
            }
        }
        updater
    });
    cx.set_global(UpdaterGlobal(updater.clone()));
    updater
}

/// Run an automatic update check if enough real time has elapsed since the
/// last one (called when a window comes to the front).
pub fn check_if_due(cx: &mut App) {
    if let Some(updater) = global(cx) {
        updater.update(cx, |updater, cx| updater.check_if_due(cx));
    }
}

pub fn global(cx: &App) -> Option<Entity<Updater>> {
    cx.try_global::<UpdaterGlobal>()
        .map(|global| global.0.clone())
}

/// Beta updates was turned on or off: check at once when it comes on,
/// and add or take away Check for Updates….
pub fn setting_changed(cx: &mut App) {
    if let Some(updater) = global(cx) {
        updater.update(cx, |updater, cx| updater.check(false, cx));
    }
    crate::shell::menus::refresh(cx);
}

/// Lattice ▸ Check for Updates…, or Restart to Update… once one is
/// installed; nothing while the updater is off.
pub fn menu_item(cx: &App) -> Option<MenuItem> {
    // Off without a channel: no Check for Updates… at all.
    let updater = global(cx)?;
    let updater = updater.read(cx);
    updater.active_channel(cx)?;
    Some(match updater.phase {
        Phase::Ready(_) => {
            MenuItem::action(tc!("macOS menu bar", "Restart to Update…"), CheckForUpdates)
        }
        _ => MenuItem::action(tc!("macOS menu bar", "Check for Updates…"), CheckForUpdates),
    })
}

gpui::actions!(lattice, [CheckForUpdates]);

/// The newer release the updater knows of, for Report a problem and a
/// failure's hint.
pub fn known_update(cx: &App) -> Option<String> {
    match &global(cx)?.read(cx).phase {
        Phase::Available(release) => Some(release.version.clone()),
        Phase::Ready(version) => Some(version.clone()),
        _ => None,
    }
}

/// Update now from outside the updater (Report a problem's offer).
pub fn update_now(cx: &mut App) {
    if let Some(updater) = global(cx) {
        updater.update(cx, |updater, cx| updater.update_now(cx));
    }
}

fn source() -> String {
    t!("App updater").to_string()
}

impl Updater {
    /// The channel, while updates are on: always for Lattice, and while
    /// Beta updates is on for Lattice Beta.
    fn active_channel(&self, cx: &App) -> Option<Channel> {
        self.channel.clone().filter(|_| {
            crate::flavor::current().native_lattice || crate::settings::get(cx).app_updates
        })
    }

    fn check_if_due(&mut self, cx: &mut Context<Self>) {
        if !self.automatic {
            return;
        }
        if should_check(SystemTime::now(), self.last_check) {
            self.check(false, cx);
        }
    }

    fn check_after_wake(&mut self, woke_at: SystemTime, cx: &mut Context<Self>) {
        if !self.automatic {
            return;
        }
        if should_check_after_wake(SystemTime::now(), woke_at, self.last_check) {
            self.check(false, cx);
        }
    }

    fn record_dismissed(&mut self, version: String, at: SystemTime) {
        self.dismissed = Some(DismissedOffer { version, at });
    }

    /// Check the channel; `announce` (the menu) also says when nothing is
    /// new or the check failed.
    pub fn check(&mut self, announce: bool, cx: &mut Context<Self>) {
        let Some(channel) = self.active_channel(cx) else {
            return;
        };
        if let Phase::Ready(_) = self.phase {
            if announce {
                self.restart(false, cx);
            }
            return;
        }
        if matches!(
            self.phase,
            Phase::Checking | Phase::Downloading { .. } | Phase::Installing(_)
        ) {
            return;
        }
        self.phase = Phase::Checking;
        cx.notify();
        let running = lattice_core::VERSION.to_string();
        let found = cx.background_spawn(async move {
            install::fetch_first(&channel.endpoints)
                .and_then(|text| manifest::newer_release(&text, &running))
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let checked_at = SystemTime::now();
            this.update(cx, |this, cx| match found {
                Ok(Some(release)) => {
                    this.last_check = Some(LastCheck {
                        at: checked_at,
                        outcome: LastCheckOutcome::Succeeded,
                    });
                    this.phase = Phase::Available(release.clone());
                    crate::shell::menus::refresh(cx);
                    if should_offer(
                        &release.version,
                        checked_at,
                        this.dismissed.as_ref(),
                        announce,
                    ) {
                        this.dismissed = None;
                        this.offer(&release.version, cx);
                    }
                }
                Ok(None) => {
                    this.last_check = Some(LastCheck {
                        at: checked_at,
                        outcome: LastCheckOutcome::Succeeded,
                    });
                    this.phase = Phase::UpToDate;
                    if announce {
                        show(
                            ToastLevel::Success,
                            t!("Lattice is up to date").to_string(),
                            t!("Version {version}", version = lattice_core::VERSION).to_string(),
                            Vec::new(),
                            cx,
                        );
                    }
                }
                Err(error) => {
                    this.last_check = Some(LastCheck {
                        at: checked_at,
                        outcome: LastCheckOutcome::Failed,
                    });
                    this.phase = Phase::Error(error.clone());
                    let title = t!("Couldn’t check for Lattice updates").to_string();
                    if announce {
                        show(ToastLevel::Error, title, error, Vec::new(), cx);
                    } else {
                        app_log::global(cx).update(cx, |log, cx| {
                            log.add(
                                NewEntry {
                                    level: Level::Error,
                                    source: source(),
                                    title,
                                    detail: error,
                                    context: None,
                                },
                                None,
                                false,
                                cx,
                            );
                        });
                    }
                }
            })
            .ok();
        }));
    }

    fn offer(&mut self, version: &str, cx: &mut Context<Self>) {
        let install = cx.weak_entity();
        let dismiss = cx.weak_entity();
        let version_for_dismiss = version.to_string();
        // The click answers the card, which then carries the download:
        // `install` shows "Downloading update…" under the same key, so
        // taking the card down after the click would take that down.
        let notice = Notice::new(
            ToastLevel::Info,
            t!("New version {version}", version = version).to_string(),
        )
        .source(source())
        .key(NOTICE_KEY)
        .action(
            NoticeAction::new(t!("Update now"), move |_, cx| {
                install.update(cx, |this, cx| this.install(cx)).ok();
            })
            .keep_open(),
        )
        .persistent()
        .on_dismiss(move |cx| {
            let version = version_for_dismiss.clone();
            dismiss
                .update(cx, |this, _| {
                    this.record_dismissed(version, SystemTime::now());
                })
                .ok();
        });
        notices::show(notice, cx);
    }

    pub fn update_now(&mut self, cx: &mut Context<Self>) {
        match self.phase {
            Phase::Available(_) => self.install(cx),
            Phase::Ready(_) => self.restart(false, cx),
            _ => self.check(true, cx),
        }
    }

    /// Download, check and install the release offered, then restart into it.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        let (Phase::Available(release), Some(channel)) =
            (self.phase.clone(), self.active_channel(cx))
        else {
            return;
        };
        self.install_release(release, channel.public_key, cx);
    }

    /// Download `release`, check it against `public_key`, put it in place of
    /// this bundle and restart into it.
    fn install_release(
        &mut self,
        release: manifest::Release,
        public_key: String,
        cx: &mut Context<Self>,
    ) {
        let version = release.version.clone();
        let version_line = t!("Version {version}", version = version).to_string();
        self.phase = Phase::Downloading {
            version: version.clone(),
            progress: None,
        };
        show_running(
            t!("Downloading update…").to_string(),
            version_line.clone(),
            cx,
        );
        let (progress_tx, mut progress_rx) = futures::channel::mpsc::unbounded::<Option<f32>>();
        let work = cx.background_spawn(async move {
            let bytes = {
                let progress_tx = progress_tx;
                install::download(&release.platform.url, |share| {
                    progress_tx.unbounded_send(share).ok();
                })?
            };
            install::verify(&bytes, &release.platform.signature, &public_key)?;
            let bundle = install::running_bundle()
                .ok_or_else(|| "Lattice is not running from an app bundle".to_string())?;
            install::replace_bundle(&bytes, &bundle)
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(share) = progress_rx.next().await {
                this.update(cx, |this, cx| {
                    if let Phase::Downloading { progress, .. } = &mut this.phase {
                        *progress = share;
                        cx.notify();
                        notices::update_progress(
                            NOTICE_KEY,
                            share.map_or(ToastProgress::Indeterminate, ToastProgress::Fraction),
                            cx,
                        );
                    }
                })
                .ok();
            }
            this.update(cx, |this, cx| {
                this.phase = Phase::Installing(version.clone());
                show_running(t!("Installing…").to_string(), version_line.clone(), cx);
            })
            .ok();
            let installed = work.await;
            this.update(cx, |this, cx| match installed {
                Ok(()) => {
                    this.phase = Phase::Ready(version.clone());
                    crate::shell::menus::refresh(cx);
                    this.restart(false, cx);
                }
                Err(error) => {
                    this.phase = Phase::Error(error.clone());
                    show(
                        ToastLevel::Error,
                        t!("Lattice update failed").to_string(),
                        error,
                        Vec::new(),
                        cx,
                    );
                }
            })
            .ok();
        }));
    }

    /// Restart into the installed release; a build under way asks first
    /// unless `confirmed`.
    fn restart(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        let Phase::Ready(version) = self.phase.clone() else {
            return;
        };
        let builds = crate::shell::windows::running_builds(cx);
        if !confirmed && builds > 0 {
            let running = if builds == 1 {
                t!("a compile").to_string()
            } else {
                t!("{builds} compiles", builds = builds).to_string()
            };
            let this = cx.weak_entity();
            show(
                ToastLevel::Warning,
                t!("Restart Lattice now?").to_string(),
                t!("Restarting now stops {running}.", running = running).to_string(),
                vec![
                    NoticeAction::new(t!("Restart anyway"), move |_, cx| {
                        this.update(cx, |this, cx| this.restart(true, cx)).ok();
                    })
                    .keep_open(),
                ],
                cx,
            );
            return;
        }
        show_running(
            t!("Restarting…").to_string(),
            t!("Version {version}", version = version).to_string(),
            cx,
        );
        // Each window writes its open edits as the app quits.
        cx.defer(relaunch_app);
    }
}

/// Quit and reopen this app: through a script that logs how the reopening
/// went on macOS, and otherwise (or when it cannot start) the platform's own
/// restart.
fn relaunch_app(cx: &mut App) {
    #[cfg(target_os = "macos")]
    if let Some(bundle) = install::running_bundle() {
        let log = relaunch::log_file(crate::app_log::global(cx).read(cx).log_folder());
        match relaunch::spawn(&bundle, &log) {
            Ok(()) => return cx.quit(),
            Err(error) => {
                eprintln!("could not start the relaunch script: {error}");
            }
        }
    }
    cx.restart();
}

fn show(
    level: ToastLevel,
    title: String,
    detail: String,
    actions: Vec<NoticeAction>,
    cx: &mut App,
) {
    let mut notice = Notice::new(level, title).source(source()).key(NOTICE_KEY);
    if !detail.is_empty() {
        notice = notice.detail(detail);
    }
    let waits = !actions.is_empty();
    for action in actions {
        notice = notice.action(action);
    }
    if waits {
        notice = notice.persistent();
    }
    notices::show(notice, cx);
}

fn show_running(title: String, detail: String, cx: &mut App) {
    let mut notice = Notice::new(ToastLevel::Info, title)
        .source(source())
        .key(NOTICE_KEY)
        .running();
    if !detail.is_empty() {
        notice = notice.detail(detail);
    }
    notices::show(notice, cx);
}

/// The app-wide handler for Check for Updates… (and Restart to Update…).
pub fn register_actions(cx: &mut App) {
    cx.on_action(|_: &CheckForUpdates, cx| {
        if let Some(updater) = global(cx) {
            updater.update(cx, |updater, cx| updater.check(true, cx));
        }
    });
}

#[cfg(target_os = "macos")]
fn app_activations() -> futures::channel::mpsc::UnboundedReceiver<()> {
    use std::sync::{Mutex, OnceLock};

    use block2::RcBlock;
    use futures::channel::mpsc;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::NSString;

    static LISTENERS: Mutex<Vec<mpsc::UnboundedSender<()>>> = Mutex::new(Vec::new());
    static WATCHING: OnceLock<()> = OnceLock::new();

    WATCHING.get_or_init(|| {
        let activated = RcBlock::new(|_: *mut AnyObject| {
            if let Ok(mut listeners) = LISTENERS.lock() {
                listeners.retain(|listener| listener.unbounded_send(()).is_ok());
            }
        });
        let name = NSString::from_str("NSApplicationDidBecomeActiveNotification");
        // SAFETY: NSNotificationCenter's default center posts app activation
        // on the main thread; with no queue the block runs right there and
        // only sends on channels. The observer is kept for the app's lifetime.
        unsafe {
            let center: Retained<AnyObject> =
                msg_send![class!(NSNotificationCenter), defaultCenter];
            let observer: Option<Retained<AnyObject>> = msg_send![
                &*center,
                addObserverForName: &*name,
                object: std::ptr::null::<AnyObject>(),
                queue: std::ptr::null::<AnyObject>(),
                usingBlock: &*activated
            ];
            std::mem::forget(observer);
        }
    });

    let (sender, receiver) = mpsc::unbounded();
    if let Ok(mut listeners) = LISTENERS.lock() {
        listeners.push(sender);
    }
    receiver
}

/// Point the updater at `channel` and turn Beta updates on, for a
/// scenario (a run's env is set before it starts).
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(crate) fn use_channel(channel: Channel, cx: &mut App) {
    if let Some(updater) = global(cx) {
        updater.update(cx, |updater, cx| {
            updater.channel = Some(channel);
            updater.phase = Phase::Idle;
            updater.last_check = None;
            updater.dismissed = None;
            cx.notify();
        });
    }
    crate::settings::update(cx, |settings| settings.app_updates = true);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_channel_is_the_flavors_feed_checked_with_the_tauri_updaters_key() {
        let channel = super::channel().unwrap();
        assert_eq!(channel.endpoints, crate::flavor::current().endpoints);
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../../src-tauri/tauri.conf.json")).unwrap();
        assert_eq!(channel.public_key, config["plugins"]["updater"]["pubkey"]);
    }
}
