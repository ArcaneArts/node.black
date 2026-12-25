//! The web app: files that are ours, held in memory, each with its hash.

use crate::contents::WORTH_IT;
use crate::kinds;
use crate::reply::Reply;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use flate2::Compression;
use flate2::write::GzEncoder;
use nbk_core::Error;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};
use tokio::sync::OnceCell;

/// What a page of ours may do. It loads nothing from anywhere else, which also
/// means that nothing can be sent there.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; \
    font-src 'self'; connect-src 'self'; worker-src 'self' blob:; frame-src 'self' blob:; \
    manifest-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// What a page in `frames/` may do. Code that somebody else wrote runs in there,
/// such as a small app. The browser gives the page an origin of its own, so it
/// has no cookie and cannot touch the page around it, also when somebody opens it
/// by itself. It loads nothing, not even from here, so it cannot send anything
/// either. Forms are allowed only so that our own code in there hears of them. They
/// cannot be sent anywhere. `drivers/applet/web` tries to get out of it.
const LOCKED: &str = "sandbox allow-scripts allow-forms; default-src 'none'; script-src 'unsafe-inline'; \
    worker-src blob:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; \
    frame-ancestors 'self'";

const MISSING: &str = "<!doctype html><meta charset=utf-8><title>node.black</title>\
    <p>The server works. The web app is not in this build.";

#[derive(Debug)]
struct File {
    mime: &'static str,
    tag: String,
    bytes: Bytes,
    /// The same, compressed when somebody first asked for it. Anybody can ask,
    /// as often as they like, so it is done once.
    packed: [OnceCell<Bytes>; 2],
}

/// A way to compress what we send.
type Pack = fn(&[u8]) -> io::Result<Vec<u8>>;

/// The ways to compress, the better one first. Browsers only take that over a
/// protected connection.
const PACKING: [(&str, Pack); 2] = [("br", brotli), ("gzip", gzip)];

fn brotli(mut bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let how = brotli::enc::BrotliEncoderParams {
        quality: 9,
        size_hint: bytes.len(),
        ..Default::default()
    };
    brotli::BrotliCompress(&mut bytes, &mut out, &how)?;
    Ok(out)
}

fn gzip(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = GzEncoder::new(Vec::new(), Compression::best());
    out.write_all(bytes)?;
    out.finish()
}

impl File {
    /// What to send to somebody who takes these encodings, and which one it is.
    async fn packed(&self, headers: &HeaderMap) -> (Bytes, Option<&'static str>) {
        let takes = headers.get_all(header::ACCEPT_ENCODING).iter();
        let takes: Vec<&str> = takes
            .filter_map(|all| all.to_str().ok())
            .flat_map(|all| all.split(','))
            // `gzip;q=0` means that they do not want it.
            .filter(|one| !one.replace(' ', "").ends_with(";q=0"))
            .filter_map(|one| one.split(';').next())
            .map(str::trim)
            .collect();
        let worth_it = kinds::shrinks(self.mime) && self.bytes.len() as u64 >= WORTH_IT;
        let mut ways = PACKING.iter().zip(&self.packed);
        let way = ways.find(|((name, _), _)| worth_it && takes.contains(name));
        let Some(((name, pack), kept)) = way else {
            return (self.bytes.clone(), None);
        };
        let make = || async {
            let bytes = self.bytes.clone();
            let packed = crate::wait(move || pack(&bytes)).await.ok()?.ok()?;
            Some(Bytes::from(packed))
        };
        let packed = kept.get_or_try_init(|| async { make().await.ok_or(()) });
        match packed.await {
            Ok(packed) => (packed.clone(), Some(name)),
            Err(()) => (self.bytes.clone(), None),
        }
    }
}

/// The files of the web app. Empty until some are added.
#[derive(Debug, Clone, Default)]
pub struct Web(Arc<BTreeMap<String, File>>);

/// Our own files may be scripts. Nobody else's are, see [`kinds`].
fn mime(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ending)| ending) {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("webmanifest") => "application/manifest+json",
        _ => kinds::of(name).mime,
    }
}

impl Web {
    /// From files that are in the program: names such as `assets/app.js`.
    pub fn new(files: impl IntoIterator<Item = (String, Bytes)>) -> Self {
        let files = files.into_iter().map(|(name, bytes)| {
            let tag = format!("\"{}\"", crate::door::hex(&Sha256::digest(&bytes)));
            let mime = mime(&name);
            let packed = Default::default();
            let file = File {
                mime,
                tag,
                bytes,
                packed,
            };
            (name, file)
        });
        Self(Arc::new(files.collect()))
    }

    /// From a folder, as it is right now.
    pub fn from_folder(folder: &Path) -> io::Result<Self> {
        let (mut files, mut left) = (Vec::new(), vec![folder.to_owned()]);
        while let Some(next) = left.pop() {
            for entry in fs::read_dir(next)? {
                let path = entry?.path();
                if path.is_dir() {
                    left.push(path);
                } else if let Ok(name) = path.strip_prefix(folder) {
                    let name = name.to_string_lossy().replace('\\', "/");
                    files.push((name, fs::read(&path)?.into()));
                }
            }
        }
        Ok(Self::new(files))
    }

    /// A file, or the app itself for any address it draws by itself.
    pub(crate) async fn send(&self, method: &Method, uri: &Uri, headers: &HeaderMap) -> Reply {
        if !matches!(*method, Method::GET | Method::HEAD) {
            return Err(Error::not_found(uri.path()).into());
        }
        let name = uri.path().trim_start_matches('/');
        let page = |file: &File| file.mime.starts_with("text/html");
        match self.0.get(name) {
            Some(file) if name.starts_with("frames/") => {
                let mut out = answer(file, headers, "no-cache", true).await;
                let set = out.headers_mut();
                let locked = HeaderValue::from_static(LOCKED);
                set.insert(header::CONTENT_SECURITY_POLICY, locked);
                let nobody = HeaderValue::from_static("no-referrer");
                set.insert(header::REFERRER_POLICY, nobody);
                Ok(out)
            }
            Some(file) if page(file) => Ok(answer(file, headers, "no-cache", true).await),
            // The build puts a hash in these names, so they never change.
            Some(file) if name.starts_with("assets/") => {
                let keep = "public, max-age=31536000, immutable";
                Ok(answer(file, headers, keep, false).await)
            }
            Some(file) => Ok(answer(file, headers, "no-cache", false).await),
            // A script that is gone must not turn into a page.
            None if name.starts_with("assets/") || name.starts_with("frames/") => {
                Err(Error::not_found(uri.path()).into())
            }
            None => Ok(match self.0.get("index.html") {
                Some(file) => answer(file, headers, "no-cache", true).await,
                None => ours(MISSING.into_response(), "no-store", true),
            }),
        }
    }
}

async fn answer(file: &File, headers: &HeaderMap, keep: &'static str, page: bool) -> Response {
    let had = headers.get(header::IF_NONE_MATCH);
    let had = had.and_then(|tags| tags.to_str().ok()).unwrap_or_default();
    let same = had.contains(&file.tag);
    let mut out = if same {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let (bytes, packing) = file.packed(headers).await;
        let mut out = Body::from(bytes).into_response();
        let set = out.headers_mut();
        set.insert(header::CONTENT_TYPE, HeaderValue::from_static(file.mime));
        if let Some(packing) = packing {
            set.insert(header::CONTENT_ENCODING, HeaderValue::from_static(packing));
        }
        set.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
        out
    };
    // Weak, because it may be compressed on the way out.
    if let Ok(tag) = HeaderValue::from_str(&format!("W/{}", file.tag)) {
        out.headers_mut().insert(header::ETAG, tag);
    }
    ours(out, keep, page)
}

fn ours(mut out: Response, keep: &'static str, page: bool) -> Response {
    let mut set = |name, text| {
        out.headers_mut()
            .insert(name, HeaderValue::from_static(text));
    };
    set(header::CACHE_CONTROL, keep);
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if page {
        set(header::CONTENT_TYPE, "text/html; charset=utf-8");
        set(header::CONTENT_SECURITY_POLICY, POLICY);
        set(header::REFERRER_POLICY, "same-origin");
        let opener = HeaderName::from_static("cross-origin-opener-policy");
        set(opener, "same-origin");
    }
    out
}
