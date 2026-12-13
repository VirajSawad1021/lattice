//! The local asset protocol every island loads from.
//!
//! An island's page is never a `file://` URL and never a server: its own
//! files (the page, its scripts and styles, compiled into the binary as a
//! [`Bundle`]) and the project files it was granted are served by the host
//! under one custom scheme, through Wry's custom protocol handler, per
//! webview. A bundle file is at `bundle/<file>`; a granted project file at
//! `asset/<project-relative path>`.
//!
//! The scheme's URLs differ by platform, as Wry maps them: `lattice://island/…`
//! on macOS and Linux, `https://lattice.island/…` on Windows (WebView2 serves
//! custom schemes as a host under `http` or, as the islands ask, `https`).
//! [`url`] and [`origin`] give the right one; nothing else in the app spells
//! either out.
//!
//! On Windows it has to be `https`: a page under `http://lattice.island` is
//! not a secure context, so it lacks the APIs only those get, and the shared
//! code the pages run calls one (`crypto.randomUUID`) as it loads. The Tauri
//! app's `http://tauri.localhost` is secure as a `localhost` name; WebKit
//! counts `lattice://` as secure on macOS and Linux.
//!
//! What a page may read is only what was granted ([`Grants`]): the HTML viewer
//! grants exactly the images and frames its document names, as the Tauri app
//! inlines exactly those (`src/canvas/html-preview.tsx`), so a script in an
//! authored page cannot walk the project through this protocol. A request
//! outside the project, through `..`, an absolute path or a symlink that leaves
//! it, is refused whatever the grants say ([`crate::files::FileScope`]).

use std::{borrow::Cow, cell::RefCell, collections::BTreeSet, rc::Rc};

use wry::http::{Request, Response, StatusCode, header};

use crate::files::FileScope;

/// The scheme's name, as registered with Wry.
pub const SCHEME: &str = "lattice";
/// The host every island's URLs are under.
const HOST: &str = "island";

/// The origin pages served by this protocol have.
pub fn origin() -> String {
    origin_of_host(HOST)
}

/// The origin of the pages served under `host`: a webview's pages share the
/// origin of its host, so a page served under a host of its own (a plugin's
/// panel) shares nothing with the islands' pages or another plugin's.
pub fn origin_of_host(host: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("https://{SCHEME}.{host}")
    } else {
        format!("{SCHEME}://{host}")
    }
}

/// The URL of `path` (relative, no leading slash) under the protocol.
pub fn url(path: &str) -> String {
    url_in(HOST, path)
}

/// The URL of `path` under `host`.
pub fn url_in(host: &str, path: &str) -> String {
    format!("{}/{}", origin_of_host(host), path.trim_start_matches('/'))
}

/// The URL a granted project file is served at.
pub fn asset_url(relative: &str) -> String {
    let encoded: Vec<String> = relative
        .split('/')
        .map(|segment| percent_encoding::utf8_percent_encode(segment, PATH_SEGMENT).to_string())
        .collect();
    url(&format!("asset/{}", encoded.join("/")))
}

/// What a path segment escapes: everything a URL path would misread.
const PATH_SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// One file an island ships in the binary.
#[derive(Clone, Copy, Debug)]
pub struct BundleFile {
    pub path: &'static str,
    pub bytes: &'static [u8],
}

/// An island's own files, served at `bundle/<path>`: compiled into the
/// binary (a small page written for the GPUI app, the HTML viewer's), or a
/// built directory on disk (the pages built from the Tauri app's modules,
/// `gpui/islands/dist`, far too large to compile in). A directory is read
/// through a [`FileScope`], so no request leaves it.
#[derive(Clone, Debug)]
pub enum Bundle {
    Static(&'static [BundleFile]),
    Directory(FileScope),
}

impl Default for Bundle {
    fn default() -> Self {
        Self::Static(&[])
    }
}

impl Bundle {
    fn get(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        match self {
            Self::Static(files) => files
                .iter()
                .find(|file| file.path == path)
                .map(|file| Cow::Borrowed(file.bytes)),
            Self::Directory(scope) => match scope.read_bytes(path) {
                Ok(bytes) => Some(Cow::Owned(bytes)),
                Err(error) => {
                    log::debug!("island bundle {path}: {error:#}");
                    None
                }
            },
        }
    }
}

/// The project files a page may load.
#[derive(Clone, Debug, Default)]
pub struct Grants {
    paths: BTreeSet<String>,
}

impl Grants {
    pub fn grant(&mut self, relative: impl Into<String>) {
        self.paths.insert(normalize_relative(&relative.into()));
    }

    pub fn contains(&self, relative: &str) -> bool {
        self.paths.contains(&normalize_relative(relative))
    }

    pub fn clear(&mut self) {
        self.paths.clear();
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

/// `a/./b` and `a//b` name `a/b`; the protocol and the grants agree on it.
fn normalize_relative(path: &str) -> String {
    path.split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// What one webview's protocol handler serves from, shared with its island.
#[derive(Clone)]
pub struct Served {
    /// The host its URLs are under; a request to another host is refused.
    pub host: String,
    /// The Content-Security-Policy every bundle response carries, for a page
    /// that is not Lattice's own (a plugin's panel).
    pub policy: Option<String>,
    pub bundle: Bundle,
    /// The project granted files come from. A page built ahead of time
    /// (`island/spare.rs`) has none until the island that takes it sets its
    /// own, before the page has been granted anything.
    pub files: Rc<RefCell<Option<FileScope>>>,
    pub grants: Rc<RefCell<Grants>>,
    /// Project files served so far, for the scripted checks.
    pub log: Rc<RefCell<Vec<String>>>,
}

impl Served {
    pub fn new(bundle: Bundle, files: Option<FileScope>) -> Self {
        Self {
            host: HOST.into(),
            policy: None,
            bundle,
            files: Rc::new(RefCell::new(files)),
            grants: Rc::default(),
            log: Rc::default(),
        }
    }
}

/// The route a request's path names.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Bundle(String),
    Asset(String),
}

/// The route in a request URI, if it is this protocol's at all. The host
/// part is ignored: Wry hands each webview only its own scheme's requests.
fn route(uri: &str) -> Option<Route> {
    let path = if let Some(rest) = uri.strip_prefix(&format!("{SCHEME}://")) {
        rest.split_once('/').map(|(_, path)| path)?
    } else {
        let rest = uri
            .strip_prefix("http://")
            .or_else(|| uri.strip_prefix("https://"))?;
        let (host, path) = rest.split_once('/')?;
        if !host.starts_with(&format!("{SCHEME}.")) {
            return None;
        }
        path
    };
    // The query (a cache-busting revision) and fragment play no part.
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?
        .into_owned();
    if let Some(file) = decoded.strip_prefix("bundle/") {
        Some(Route::Bundle(file.to_string()))
    } else {
        decoded
            .strip_prefix("asset/")
            .map(|relative| Route::Asset(relative.to_string()))
    }
}

/// The host a request URI is under (`island`, `p-0123`).
fn host_of(uri: &str) -> Option<&str> {
    let rest = uri
        .strip_prefix(&format!("{SCHEME}://"))
        .or_else(|| uri.strip_prefix(&format!("https://{SCHEME}.")))
        .or_else(|| uri.strip_prefix(&format!("http://{SCHEME}.")))?;
    rest.split(['/', '?', '#']).next()
}

/// The response to one request on the protocol.
pub fn respond(served: &Served, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri().to_string();
    if host_of(&uri).is_some_and(|host| host != served.host) {
        return status(StatusCode::NOT_FOUND);
    }
    match route(&uri) {
        Some(Route::Bundle(path)) => match served.bundle.get(&path) {
            Some(bytes) => {
                let mut response = ok(bytes, mime_for(&path));
                if let Some(policy) = served.policy.as_deref() {
                    // A policy that cannot be sent serves nothing: a page
                    // never loads without the limits its plugin was given.
                    let Ok(policy) = header::HeaderValue::from_str(policy) else {
                        return status(StatusCode::INTERNAL_SERVER_ERROR);
                    };
                    response
                        .headers_mut()
                        .insert(header::CONTENT_SECURITY_POLICY, policy);
                }
                response
            }
            None => status(StatusCode::NOT_FOUND),
        },
        Some(Route::Asset(relative)) => {
            let files = served.files.borrow();
            let Some(files) = files.as_ref() else {
                return status(StatusCode::NOT_FOUND);
            };
            if !served.grants.borrow().contains(&relative) {
                return status(StatusCode::FORBIDDEN);
            }
            match files.read_bytes(&relative) {
                Ok(bytes) => {
                    served.log.borrow_mut().push(normalize_relative(&relative));
                    // A project file is never a document of the page's: one
                    // loaded as a frame (an authored SVG) runs sandboxed.
                    let mut response = match byte_range(request, bytes.len()) {
                        Some((start, end)) => {
                            let total = bytes.len();
                            let mut partial =
                                ok(Cow::Owned(bytes[start..=end].to_vec()), mime_for(&relative));
                            *partial.status_mut() = StatusCode::PARTIAL_CONTENT;
                            if let Ok(value) = header::HeaderValue::from_str(&format!(
                                "bytes {start}-{end}/{total}"
                            )) {
                                partial.headers_mut().insert(header::CONTENT_RANGE, value);
                            }
                            partial
                        }
                        None => ok(Cow::Owned(bytes), mime_for(&relative)),
                    };
                    // A page with no origin of its own (an authored page's
                    // frame) fetches fonts with CORS; the grant already
                    // limits what it can read.
                    response.headers_mut().insert(
                        header::ACCESS_CONTROL_ALLOW_ORIGIN,
                        header::HeaderValue::from_static("*"),
                    );
                    response.headers_mut().insert(
                        header::CONTENT_SECURITY_POLICY,
                        header::HeaderValue::from_static("sandbox"),
                    );
                    response
                }
                Err(error) => {
                    log::debug!("island asset {relative}: {error:#}");
                    status(StatusCode::NOT_FOUND)
                }
            }
        }
        None => status(StatusCode::NOT_FOUND),
    }
}

/// The inclusive byte range a single-range `Range: bytes=a-b` header asks for
/// of a body of `length` bytes. Video elements seek and size themselves with
/// range requests; WebKit will not play a custom-scheme video answered whole.
fn byte_range(request: &Request<Vec<u8>>, length: usize) -> Option<(usize, usize)> {
    let value = request.headers().get(header::RANGE)?.to_str().ok()?;
    let spec = value.strip_prefix("bytes=")?;
    if spec.contains(',') || length == 0 {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let (start, end) = if first.is_empty() {
        let suffix: usize = last.parse().ok()?;
        (length.saturating_sub(suffix), length - 1)
    } else {
        let start: usize = first.parse().ok()?;
        let end = if last.is_empty() {
            length - 1
        } else {
            last.parse::<usize>().ok()?.min(length - 1)
        };
        (start, end)
    };
    (start <= end && start < length).then_some((start, end))
}

fn ok(body: Cow<'static, [u8]>, mime: &str) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        // A project file changes under the page as the writer works; the
        // page asks again with a new revision rather than trusting a cache.
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(body)
        .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

fn status(code: StatusCode) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::new(Cow::Borrowed(&[][..]));
    *response.status_mut() = code;
    response
}

/// The media type for a file name, by its extension; what the HTML viewer's
/// pages and the islands' own files use, and octet-stream otherwise.
pub fn mime_for(path: &str) -> &'static str {
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" | "tex" | "bib" | "md" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "wasm" => "application/wasm",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(uri: &str) -> Request<Vec<u8>> {
        Request::builder().uri(uri).body(Vec::new()).unwrap()
    }

    static BUNDLE: &[BundleFile] = &[BundleFile {
        path: "html-preview/index.html",
        bytes: b"<!doctype html>",
    }];

    fn served(root: &std::path::Path) -> Served {
        Served::new(Bundle::Static(BUNDLE), Some(FileScope::new(root).unwrap()))
    }

    #[test]
    fn routes_both_url_shapes_and_ignores_queries() {
        assert_eq!(
            route("lattice://island/bundle/html-preview/index.html"),
            Some(Route::Bundle("html-preview/index.html".into()))
        );
        assert_eq!(
            route("http://lattice.island/asset/figures/a%20b.png?v=3#x"),
            Some(Route::Asset("figures/a b.png".into()))
        );
        assert_eq!(route("https://example.com/asset/x.png"), None);
        assert_eq!(route("lattice://island/other/x"), None);
    }

    #[test]
    fn asset_urls_escape_each_segment() {
        let url = asset_url("figures/plot 1#.png");
        assert!(url.ends_with("/asset/figures/plot%201%23.png"), "{url}");
        assert_eq!(
            route(&url),
            Some(Route::Asset("figures/plot 1#.png".into()))
        );
    }

    #[test]
    fn serves_bundle_files_with_their_type() {
        let dir = tempfile::tempdir().unwrap();
        let served = served(dir.path());
        let response = respond(&served, &request(&url("bundle/html-preview/index.html")));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        assert_eq!(&response.body()[..], b"<!doctype html>");
        let missing = respond(&served, &request(&url("bundle/nope.js")));
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn serves_a_built_directory_and_nothing_outside_it() {
        let dir = tempfile::tempdir().unwrap();
        let dist = dir.path().join("dist");
        std::fs::create_dir_all(dist.join("sheet")).unwrap();
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(dist.join("sheet/index.html"), b"<!doctype html>").unwrap();
        std::fs::write(dist.join("assets/sheet.js"), b"export {}").unwrap();
        std::fs::write(dir.path().join("outside.js"), b"no").unwrap();
        let served = Served::new(Bundle::Directory(FileScope::new(&dist).unwrap()), None);
        let page = respond(&served, &request(&url("bundle/sheet/index.html")));
        assert_eq!(page.status(), StatusCode::OK);
        assert_eq!(&page.body()[..], b"<!doctype html>");
        // A page's relative chunk URL, `../assets/…`, resolves to this.
        let script = respond(&served, &request(&url("bundle/assets/sheet.js")));
        assert_eq!(script.status(), StatusCode::OK);
        assert_eq!(
            script.headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        for outside in [
            "bundle/../outside.js",
            "bundle/..%2Foutside.js",
            "bundle/sheet",
        ] {
            let response = respond(&served, &request(&url(outside)));
            assert_ne!(response.status(), StatusCode::OK, "{outside}");
        }
    }

    /// A project video plays in the HTML preview only if the protocol answers
    /// the media element's byte-range requests (the preview's video support).
    #[test]
    fn answers_a_byte_range_of_a_granted_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("clip.mp4"), b"0123456789").unwrap();
        let served = served(dir.path());
        served.grants.borrow_mut().grant("clip.mp4");
        let ranged = |range: &str| {
            let mut request = request(&asset_url("clip.mp4"));
            request
                .headers_mut()
                .insert(header::RANGE, range.parse().unwrap());
            respond(&served, &request)
        };

        let middle = ranged("bytes=2-5");
        assert_eq!(middle.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(&middle.body()[..], b"2345");
        assert_eq!(middle.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
        assert_eq!(middle.headers()[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(&ranged("bytes=7-").body()[..], b"789");
        assert_eq!(&ranged("bytes=-3").body()[..], b"789");
        assert_eq!(ranged("bytes=20-30").status(), StatusCode::OK);
    }

    #[test]
    fn serves_only_granted_project_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("figures")).unwrap();
        std::fs::write(dir.path().join("figures/plot.png"), b"png").unwrap();
        std::fs::write(dir.path().join("secret.tex"), b"tex").unwrap();
        let served = served(dir.path());
        served.grants.borrow_mut().grant("./figures//plot.png");

        let granted = respond(&served, &request(&asset_url("figures/plot.png")));
        assert_eq!(granted.status(), StatusCode::OK);
        assert_eq!(granted.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(&granted.body()[..], b"png");
        assert_eq!(*served.log.borrow(), vec!["figures/plot.png".to_string()]);
        assert_eq!(
            granted.headers()[header::CONTENT_SECURITY_POLICY],
            "sandbox"
        );
        let page = respond(&served, &request(&url("bundle/html-preview/index.html")));
        assert!(
            page.headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .is_none()
        );

        let refused = respond(&served, &request(&asset_url("secret.tex")));
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn a_grant_never_reaches_outside_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        std::fs::write(dir.path().join("outside.txt"), b"no").unwrap();
        let served = served(&project);
        served.grants.borrow_mut().grant("../outside.txt");
        let response = respond(&served, &request(&url("asset/..%2Foutside.txt")));
        assert_ne!(response.status(), StatusCode::OK);
        let response = respond(&served, &request(&url("asset/../outside.txt")));
        assert_ne!(response.status(), StatusCode::OK);
    }

    #[test]
    fn a_page_under_its_own_host_has_its_own_origin_and_policy() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("panel.html"), b"<!doctype html>").unwrap();
        let mut served = Served::new(Bundle::Directory(FileScope::new(dir.path()).unwrap()), None);
        served.policy = Some("default-src 'none'".into());
        served.host = "p-0123".into();
        let own = url_in("p-0123", "bundle/panel.html");
        assert_ne!(origin_of_host("p-0123"), origin());
        assert!(own.starts_with(&origin_of_host("p-0123")));
        let response = respond(&served, &request(&own));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'"
        );
        // A policy that is not a valid header serves nothing.
        served.policy = Some("default-src 'none'\n".into());
        assert_eq!(
            respond(&served, &request(&own)).status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        served.policy = Some("default-src 'none'".into());
        // No project is behind it, so no asset route answers.
        let asset = respond(&served, &request(&url_in("p-0123", "asset/panel.html")));
        assert_eq!(asset.status(), StatusCode::NOT_FOUND);
        // The host is part of the address: this page's files are not
        // served to a request that names the islands' host or another's.
        assert_eq!(respond(&served, &request(&own)).status(), StatusCode::OK);
        for other in ["island", "p-9999"] {
            let response = respond(&served, &request(&url_in(other, "bundle/panel.html")));
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{other}");
        }
    }

    #[test]
    fn media_types_by_extension() {
        assert_eq!(mime_for("a/B.SVG"), "image/svg+xml");
        assert_eq!(mime_for("x.mjs"), "text/javascript; charset=utf-8");
        assert_eq!(mime_for("clip.MP4"), "video/mp4");
        assert_eq!(mime_for("noext"), "application/octet-stream");
    }
}
