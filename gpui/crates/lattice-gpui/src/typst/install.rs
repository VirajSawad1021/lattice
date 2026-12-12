//! Where the Typst helper comes from and where it goes: the release asset
//! beside the app's own feed, checked with the updater's minisign key, and
//! unpacked into the app's data folder as one copy every project and every
//! version of the app uses.
//!
//! The store is `…/typst/lattice-typst` beside `…/typst/installed.json`, the
//! manifest that says the file is whole (its size and SHA-256) and which wire
//! protocol it speaks. Nothing in the path is stamped with the app's version:
//! an update of Lattice finds the helper the last one downloaded, and a
//! helper left by an older Lattice under `typst/<its version>/` is taken over
//! (`adopt`) rather than fetched again. A helper whose protocol this build
//! does not speak is not used: the app downloads its own over it.
//!
//! A download writes the binary and then the manifest that vouches for it, so
//! a run killed halfway leaves a file no manifest matches, which is fetched
//! again rather than trusted. The writer's yes is kept (`asked_before`), so
//! that second fetch runs without a second question. One process fetches at a
//! time: a claim file in the store keeps a second copy of the app (or a second
//! window's download) waiting for the first rather than fetching beside it.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::updater::install as fetch;

/// The helper's file name inside its archive and its folder.
pub const BINARY: &str = if cfg!(windows) {
    "lattice-typst.exe"
} else {
    "lattice-typst"
};

/// Where a download comes from: the archive's addresses, tried in order (the
/// feed's home, then the address it had before it moved), and the key its
/// `.sig` must verify against.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub urls: Vec<String>,
    pub public_key: String,
}

/// The release asset for this Mac, as release.yml (Apple silicon) and
/// macos-intel.yml (Intel, tauri-action's `x64` suffix) name it; none
/// elsewhere, where the native app does not ship.
pub fn asset() -> Option<String> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn asset_for(os: &str, arch: &str) -> Option<String> {
    let suffix = match (os, arch) {
        ("macos", "aarch64") => "aarch64",
        ("macos", "x86_64") => "x64",
        _ => return None,
    };
    Some(format!(
        "Lattice-typst_{}_{suffix}.tar.gz",
        lattice_core::VERSION
    ))
}

/// The archive's addresses beside each feed in `endpoints`: a feed that is
/// always the latest release's (`…/releases/latest/download/…`) points at
/// this version's tag instead, so the helper matches the app; any other feed
/// (Lattice Beta's fixed tag) has the archive in its own folder.
pub fn urls(endpoints: &[&str], asset: &str) -> Vec<String> {
    endpoints
        .iter()
        .filter_map(|endpoint| {
            let folder = match endpoint.split_once("/releases/latest/download/") {
                Some((repository, _)) => {
                    format!("{repository}/releases/download/v{}", lattice_core::VERSION)
                }
                None => endpoint.rsplit_once('/')?.0.to_string(),
            };
            Some(format!("{folder}/{asset}"))
        })
        .collect()
}

/// This app's source: the flavor's feeds and the updater's key, or the one
/// archive `LATTICE_TYPST_HELPER_URL` names (a local file, for rehearsing a
/// release), still checked with that key.
pub fn source() -> Option<Source> {
    let asset = asset()?;
    let public_key = crate::updater::channel()?.public_key;
    let urls = match std::env::var("LATTICE_TYPST_HELPER_URL") {
        Ok(url) if !url.is_empty() => vec![url],
        _ => urls(crate::flavor::current().endpoints, &asset),
    };
    Some(Source { urls, public_key })
}

/// The archive's size, from the first address that answers, for the
/// question that asks to download it.
pub fn size(source: &Source) -> Option<u64> {
    source.urls.iter().find_map(|url| {
        if let Some(path) = url.strip_prefix("file://") {
            return std::fs::metadata(path).ok().map(|meta| meta.len());
        }
        let client = lattice_core::http::blocking_as(
            concat!("Lattice/", env!("CARGO_PKG_VERSION"), " (GPUI)"),
            Duration::from_secs(15),
        )
        .build()
        .ok()?;
        let response = client.head(url).send().ok()?.error_for_status().ok()?;
        response.content_length().filter(|length| *length > 0)
    })
}

/// Download the archive from the first address that serves it with its
/// signature, and check one against the other.
pub fn download(source: &Source, mut progress: impl FnMut(Option<f32>)) -> Result<Vec<u8>, String> {
    let mut last = Err("Typst support has no download address".to_string());
    for url in &source.urls {
        last = fetch::fetch_text(&format!("{url}.sig")).and_then(|signature| {
            let bytes = fetch::download(url, &mut progress)?;
            fetch::verify(&bytes, &signature, &source.public_key)?;
            Ok(bytes)
        });
        if last.is_ok() {
            break;
        }
    }
    last
}

/// The manifest beside the helper: what a whole installed copy is.
pub const MANIFEST: &str = "installed.json";

/// What the writer's yes leaves in the store, so a fetch an update or a
/// failed download asks for runs without asking again.
pub const ASKED: &str = "asked";

/// The store's claim, held by the one process fetching the helper.
const FETCHING: &str = "fetching";

/// What a whole installed helper is: its size and hash as it landed, the wire
/// protocol it speaks, and the release asset it came from.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
    pub size: u64,
    pub sha256: String,
    pub protocol: u32,
    pub asset: String,
}

/// The helper in `folder`, if it is there and whole: the size and hash
/// `installed.json` vouches for, in the wire protocol this build speaks.
/// Reads the file, so call it behind a cache (`typst::binary`).
///
/// This is the only presence check, and it names no version of the app: a
/// copy an older Lattice downloaded is used as it stands.
pub fn installed(folder: &Path) -> Option<PathBuf> {
    let manifest = manifest(folder)?;
    if manifest.protocol != lattice_core::typst_wire::PROTOCOL {
        return None;
    }
    let binary = folder.join(BINARY);
    let size = std::fs::metadata(&binary)
        .ok()
        .filter(std::fs::Metadata::is_file)?
        .len();
    if size != manifest.size {
        return None;
    }
    let bytes = std::fs::read(&binary).ok()?;
    (lattice_core::util::sha256_hex(&bytes) == manifest.sha256).then_some(binary)
}

/// The installed helper, taking over one an older Lattice left under its
/// version's name (`typst/<app version>/lattice-typst`) before fetching
/// anything: an update of the app reuses it rather than downloading it again.
pub fn ready(folder: &Path) -> Option<PathBuf> {
    installed(folder).or_else(|| adopt(folder))
}

/// `folder`'s manifest, if it reads.
fn manifest(folder: &Path) -> Option<Manifest> {
    serde_json::from_str(&std::fs::read_to_string(folder.join(MANIFEST)).ok()?).ok()
}

/// Move the newest helper an older Lattice left in a version folder into the
/// store, stamped with its own size and hash, and remove the folders.
///
/// Its wire protocol is taken as this build's: a helper that speaks another
/// one says so at its first hello (`helper::start`), and the app downloads its
/// own over it, once.
fn adopt(folder: &Path) -> Option<PathBuf> {
    let mut old: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        // Only a folder named for an app version: an unpack in progress (or
        // one a killed run left) is `.unpacking-…`, and half an archive is
        // not a helper to take over.
        .filter(|path| path.is_dir() && version_folder(path))
        .filter(|path| path.join(BINARY).is_file())
        .collect();
    old.sort();
    let binary = std::fs::read(old.pop()?.join(BINARY)).ok()?;
    put(folder, &binary).ok()?;
    installed(folder)
}

/// Whether the app may fetch the helper without asking first: a helper of
/// some kind is in `folder` (a whole one, one an older Lattice left, or half
/// of one a killed run wrote), or the writer said yes before and no Remove
/// took it back.
pub fn asked_before(folder: &Path) -> bool {
    folder.join(ASKED).is_file()
        || folder.join(MANIFEST).is_file()
        || folder.join(BINARY).is_file()
        || std::fs::read_dir(folder).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().join(BINARY).is_file())
        })
}

/// Keep the writer's yes.
pub fn remember_asked(folder: &Path) {
    if std::fs::create_dir_all(folder).is_ok() {
        std::fs::write(folder.join(ASKED), b"").ok();
    }
}

/// The size the manifest vouches for: what Settings shows, once `installed`
/// has checked the file against it (reading 22 MB on every redraw would not
/// do).
pub fn manifest_size(folder: &Path) -> Option<u64> {
    manifest(folder).map(|manifest| manifest.size)
}

/// Unpack `archive` (a gzipped tar holding the helper) into `folder`, whole,
/// replacing whatever was there.
pub fn unpack(folder: &Path, archive: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let staging = tempfile::Builder::new()
        .prefix(".unpacking-")
        .tempdir_in(folder)
        .map_err(|error| error.to_string())?;
    tar::Archive::new(flate2::read::GzDecoder::new(archive))
        .unpack(staging.path())
        .map_err(|error| format!("could not unpack Typst support: {error}"))?;
    let unpacked = staging.path().join(BINARY);
    let bytes = std::fs::read(&unpacked).map_err(|_| format!("the download holds no {BINARY}"))?;
    put(folder, &bytes)
}

/// Write `bytes` in `folder` as the helper and then the manifest that
/// vouches for it, and remove every older Lattice's version folder.
///
/// The manifest comes second, so a run killed between the two leaves a file
/// the old manifest no longer matches: `installed` says no and the helper is
/// fetched again rather than trusted half-written.
fn put(folder: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let binary = folder.join(BINARY);
    // Written beside and renamed over, so a helper already running from the
    // old file keeps the file it was started from, whole.
    let staging = folder.join(format!(".{BINARY}.{}.new", std::process::id()));
    std::fs::write(&staging, bytes).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| error.to_string())?;
    }
    if std::fs::rename(&staging, &binary).is_err() {
        // Windows does not rename over a file.
        std::fs::remove_file(&binary).ok();
        std::fs::rename(&staging, &binary).map_err(|error| error.to_string())?;
    }
    let manifest = Manifest {
        size: bytes.len() as u64,
        sha256: lattice_core::util::sha256_hex(bytes),
        protocol: lattice_core::typst_wire::PROTOCOL,
        asset: asset().unwrap_or_default(),
    };
    let text = serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
    std::fs::write(folder.join(MANIFEST), text).map_err(|error| error.to_string())?;
    remove_legacy(folder);
    Ok(binary)
}

/// Remove the version folders an older Lattice left, and whatever an
/// interrupted run left: an unpack folder, a half-written helper, a claim
/// whose taker is gone.
fn remove_legacy(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if version_folder(&path) || is_staging(&path) {
                std::fs::remove_dir_all(&path).ok();
            }
        } else if is_remains(&path) {
            std::fs::remove_file(&path).ok();
        }
    }
}

/// Whether `path` is what an interrupted run left behind: a helper half
/// written (`.lattice-typst.<pid>.new`) or a claim taken over
/// (`.fetching.<pid>`).
fn is_remains(path: &Path) -> bool {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| {
            name.starts_with(&format!(".{BINARY}.")) || name.starts_with(&format!(".{FETCHING}."))
        })
}

/// Whether `path` is a folder named for an app version (`typst/0.19.3`), as
/// the store held one copy per version before it held one for all of them.
fn version_folder(path: &Path) -> bool {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| {
            !name.is_empty()
                && !name.starts_with('.')
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
        })
}

/// Whether `path` is an unpack that did not finish, or the remains of one.
fn is_staging(path: &Path) -> bool {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| name.starts_with(".unpacking-"))
}

/// Remove every installed helper, and the yes that would keep a later build
/// from asking: Settings' Remove asks again next time.
pub fn remove(folder: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// The store's one fetch, released when it is dropped.
pub struct Fetching(PathBuf);

impl Drop for Fetching {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

/// Take the store's fetch, or `None` when another process holds it.
fn claim(folder: &Path) -> Option<Fetching> {
    std::fs::create_dir_all(folder).ok()?;
    let path = folder.join(FETCHING);
    for attempt in 0..2 {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write as _;
                write!(file, "{}", std::process::id()).ok();
                return Some(Fetching(path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                // A claim its writer is gone from is a download that died
                // mid-way: taken over once, so it cannot block forever. It is
                // renamed away first, so two takers cannot both win and one
                // cannot delete the other's fresh claim.
                if attempt > 0 || fetching(&path) {
                    return None;
                }
                let stale = folder.join(format!(".{FETCHING}.{}", std::process::id()));
                if std::fs::rename(&path, &stale).is_err() {
                    return None;
                }
                std::fs::remove_file(&stale).ok();
            }
            Err(_) => return None,
        }
    }
    None
}

/// How long a claim is believed: a download takes seconds, so one older than
/// this belongs to a process that stopped answering, whatever its pid says.
const FETCH_LIFETIME: Duration = Duration::from_secs(30 * 60);

/// Whether the process that took the claim is still fetching. A claim whose
/// writer is gone, or that has sat there past `FETCH_LIFETIME`, is one a
/// download may take over.
fn fetching(path: &Path) -> bool {
    let fresh = std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age < FETCH_LIFETIME);
    let pid = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok());
    match pid {
        // Written, its pid not yet: a download beginning.
        None => fresh,
        Some(pid) if !alive(pid) => false,
        Some(_) => fresh,
    }
}

/// Whether a process is running (a fetch's claim, a run's folder in the temp
/// folder, `run_folder.rs`).
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 checks that the process exists and reaches nothing.
    let signalled = unsafe { libc::kill(pid, 0) } == 0;
    // EPERM: it runs, as another account (Linux's /tmp is shared).
    signalled || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Elsewhere a claim is believed by its age alone, and a run's folder is
/// left to its own run.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn alive(_pid: u32) -> bool {
    true
}

/// Download and install the helper, one fetch at a time: a helper another
/// process is fetching is waited for (up to `WAIT`) and taken as installed,
/// and a fetch that fails is left for the caller to ask about again.
pub fn fetch_and_install(
    source: &Source,
    folder: &Path,
    mut progress: impl FnMut(Option<f32>),
) -> Result<PathBuf, String> {
    // Well inside `FETCH_LIFETIME`: a download that is still running is
    // waited for, never taken over while it writes.
    const WAIT: Duration = Duration::from_secs(300);
    const POLL: Duration = Duration::from_millis(250);
    let waited_from = Instant::now();
    loop {
        if let Some(_fetch) = claim(folder) {
            let bytes = download(source, &mut progress)?;
            return unpack(folder, &bytes);
        }
        // Another copy of the app is downloading: its helper is this one's.
        let started = Instant::now();
        while fetching(&folder.join(FETCHING)) {
            if started.elapsed() > WAIT || waited_from.elapsed() > WAIT {
                // It may have finished in the last poll: look once more.
                return ready(folder).ok_or_else(|| {
                    "another copy of Lattice is downloading Typst support".to_string()
                });
            }
            std::thread::sleep(POLL);
        }
        if let Some(binary) = ready(folder) {
            return Ok(binary);
        }
        // It gave up without installing anything: fetch the helper here.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(name: &str, body: &[u8]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, name, body).unwrap();
        builder.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn the_archive_sits_beside_the_feed_at_this_versions_tag() {
        let urls = urls(
            &[
                "https://github.com/lattice-writer/lattice/releases/latest/download/latest-native.json",
                "https://github.com/leo1oel/lattice/releases/download/lattice-beta/latest.json",
            ],
            "Lattice-typst_1.2.3_aarch64.tar.gz",
        );
        assert_eq!(
            urls,
            [
                format!(
                    "https://github.com/lattice-writer/lattice/releases/download/v{}/Lattice-typst_1.2.3_aarch64.tar.gz",
                    lattice_core::VERSION
                ),
                "https://github.com/leo1oel/lattice/releases/download/lattice-beta/Lattice-typst_1.2.3_aarch64.tar.gz".to_string(),
            ]
        );
    }

    #[test]
    fn each_mac_downloads_the_helper_built_for_its_cpu() {
        let version = lattice_core::VERSION;
        assert_eq!(
            asset_for("macos", "aarch64"),
            Some(format!("Lattice-typst_{version}_aarch64.tar.gz"))
        );
        assert_eq!(
            asset_for("macos", "x86_64"),
            Some(format!("Lattice-typst_{version}_x64.tar.gz"))
        );
        assert_eq!(asset_for("windows", "x86_64"), None);
        assert_eq!(asset_for("linux", "aarch64"), None);
        assert_eq!(
            asset(),
            asset_for(std::env::consts::OS, std::env::consts::ARCH)
        );
    }

    #[test]
    fn the_store_is_one_copy_that_names_no_version_of_the_app() {
        let folder = tempfile::tempdir().unwrap();
        let binary = unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        assert_eq!(binary, folder.path().join(BINARY));
        assert_eq!(installed(folder.path()), Some(binary.clone()));
        assert_eq!(std::fs::read(&binary).unwrap(), b"helper");
        assert_eq!(manifest_size(folder.path()), Some(6));
        let manifest = manifest(folder.path()).unwrap();
        assert_eq!(manifest.size, 6);
        assert_eq!(manifest.sha256, lattice_core::util::sha256_hex(b"helper"));
        assert_eq!(manifest.protocol, lattice_core::typst_wire::PROTOCOL);
        // No folder named for this version sits beside the copy.
        assert!(!folder.path().join(lattice_core::VERSION).exists());
    }

    #[test]
    fn a_helper_the_last_version_of_the_app_downloaded_is_used_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let binary = unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        // What a release before this one left: the same bytes, a manifest
        // naming the asset of its own version, and no version folder.
        let mut manifest = manifest(folder.path()).unwrap();
        manifest.asset = "Lattice-typst_0.0.1_aarch64.tar.gz".to_string();
        assert_ne!(manifest.asset, asset().unwrap_or_default());
        std::fs::write(
            folder.path().join(MANIFEST),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();

        assert_eq!(installed(folder.path()), Some(binary));
        assert!(asked_before(folder.path()));
    }

    #[test]
    fn a_helper_left_under_a_versions_name_is_taken_over() {
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("0.19.3");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(BINARY), b"helper").unwrap();
        assert!(installed(folder.path()).is_none());
        assert!(asked_before(folder.path()));

        let binary = ready(folder.path()).unwrap();
        assert_eq!(binary, folder.path().join(BINARY));
        assert_eq!(std::fs::read(&binary).unwrap(), b"helper");
        assert_eq!(installed(folder.path()), Some(binary));
        assert!(!old.exists());
    }

    #[test]
    fn an_unpack_a_killed_run_left_is_not_taken_over() {
        let folder = tempfile::tempdir().unwrap();
        let staging = folder.path().join(".unpacking-halfway");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join(BINARY), b"half").unwrap();
        // Half an archive is not a helper of a version: nothing to adopt, and
        // the fetch that follows the remains does not ask again.
        assert!(ready(folder.path()).is_none());
        assert!(asked_before(folder.path()));

        // The next download takes the store whole and clears the remains.
        unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        assert!(installed(folder.path()).is_some());
        assert!(!staging.exists());
    }

    #[test]
    fn half_a_helper_is_not_installed_and_is_fetched_again_without_asking() {
        let folder = tempfile::tempdir().unwrap();
        let binary = unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        // A download cut off after the file but before its manifest, or a
        // file cut short: the manifest does not vouch for these bytes.
        std::fs::write(&binary, b"help").unwrap();
        assert!(installed(folder.path()).is_none());
        assert!(asked_before(folder.path()));

        std::fs::remove_file(folder.path().join(MANIFEST)).unwrap();
        assert!(installed(folder.path()).is_none());
        assert!(ready(folder.path()).is_none());
        assert!(asked_before(folder.path()));

        unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        assert!(installed(folder.path()).is_some());
    }

    #[test]
    fn a_helper_whose_hash_does_not_match_is_not_installed() {
        let folder = tempfile::tempdir().unwrap();
        let binary = unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        // The same size, other bytes: the hash is what catches it.
        std::fs::write(&binary, b"helped").unwrap();
        assert!(installed(folder.path()).is_none());
    }

    #[test]
    fn a_helper_of_another_wire_protocol_is_not_used() {
        let folder = tempfile::tempdir().unwrap();
        let binary = unpack(folder.path(), &archive(BINARY, b"helper")).unwrap();
        let mut manifest = manifest(folder.path()).unwrap();
        manifest.protocol = lattice_core::typst_wire::PROTOCOL + 1;
        std::fs::write(
            folder.path().join(MANIFEST),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();
        assert!(installed(folder.path()).is_none());
        assert!(binary.is_file());
        // The bytes are there, so the app downloads its own over them
        // without asking.
        assert!(asked_before(folder.path()));
    }

    #[test]
    fn a_fetch_the_writer_said_yes_to_is_remembered() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!asked_before(folder.path()));
        remember_asked(folder.path());
        assert!(asked_before(folder.path()));
        remove(folder.path()).unwrap();
        assert!(!asked_before(folder.path()));
        remove(folder.path()).unwrap();
    }

    #[test]
    fn a_download_in_progress_elsewhere_is_not_taken_over_by_this_process() {
        let folder = tempfile::tempdir().unwrap();
        let claim = crate::typst::install::claim(folder.path()).unwrap();
        assert!(crate::typst::install::claim(folder.path()).is_none());
        drop(claim);
        // Its writer is gone: the next fetch takes the claim over.
        assert!(crate::typst::install::claim(folder.path()).is_some());
    }

    #[test]
    fn an_archive_without_the_helper_installs_nothing() {
        let folder = tempfile::tempdir().unwrap();
        assert!(unpack(folder.path(), &archive("README", b"no")).is_err());
        assert!(installed(folder.path()).is_none());
        assert!(!asked_before(folder.path()));
    }

    #[test]
    fn a_download_whose_signature_does_not_verify_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("helper.tar.gz");
        std::fs::write(&file, archive(BINARY, b"helper")).unwrap();
        std::fs::write(
            folder.path().join("helper.tar.gz.sig"),
            include_str!("../updater/fixtures/signed.txt.sig"),
        )
        .unwrap();
        let source = Source {
            urls: vec![format!("file://{}", file.display())],
            public_key: include_str!("../updater/fixtures/test.pub").to_string(),
        };
        assert_eq!(
            size(&source),
            std::fs::metadata(&file).ok().map(|meta| meta.len())
        );
        let error = fetch_and_install(&source, folder.path(), |_| {}).unwrap_err();
        assert!(error.contains("signature"), "{error}");
        assert!(!asked_before(folder.path()));
    }
}
