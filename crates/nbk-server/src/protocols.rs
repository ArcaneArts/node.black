//! Where programs come in that speak a protocol of their own: Git, and calendar
//! apps with CalDAV.
//!
//! ```text
//! https://files.example.org/git/booking/boathouse.git    a repository, by its path
//! https://files.example.org/git/node:k29x.git            the same one, whatever its name is
//! https://files.example.org/dav/                         all calendars somebody can open
//! ```
//!
//! This finds out who it is, which node they mean, and carries the bytes both
//! ways as they come. What they say to each other is between the program and
//! the driver, and who may do it is the core's business.
//!
//! These programs know a name and a password and nothing else, so this has its
//! own way of signing in, in `basic`. Browsers are sent away: one that was given
//! a key here would send it along for any other site, like a cookie.

mod basic;
mod shelf;

pub(crate) use basic::Keys;

use crate::arriving::Arriving;
use crate::door::Door;
use crate::reply::{Fail, Reply};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyper::body::Body as _;
use nbk_calendar::dav::Dav;
use nbk_core::{Caller, Error, Level, Target};
use nbk_driver::{Answer, Ask};
use percent_encoding::percent_decode_str;
use std::io;
use std::sync::Arc;
use tokio_util::io::{ReaderStream, StreamReader};

/// Where repositories are.
const GIT: &str = "/git";
/// Where calendar apps begin.
const DAV: &str = "/dav";
/// How much is on its way to somebody at once.
const PIECE: usize = 64 << 10;

/// `/git/{a repository}.git/{what Git wants of it}`
pub(crate) async fn git(State(door): State<Arc<Door>>, request: Request) -> Response {
    let answer = async {
        let (caller, ask) = let_in(&door, request, GIT).await?;
        let (node, path) = repository(&ask.path)?;
        Ok(ask_git(&door, &caller, &node, Ask { path, ..ask }).await?)
    };
    send(answer.await)
}

/// Asks a repository, for Git over HTTP and over SSH.
///
/// One answer for what is closed, what is not there, and what is no repository, or
/// somebody could find out which it is.
pub(crate) async fn ask_git(
    door: &Door,
    caller: &Caller,
    node: &Target,
    ask: Ask,
) -> Result<Answer, Error> {
    match door.core.answer(caller, node, ask).await {
        Err(
            Error::NotFound { .. }
            | Error::NoAccess { needs: Level::Read }
            | Error::Unsupported { .. },
        ) => Err(nothing()),
        answer => answer,
    }
}

/// `/dav/{…}`
pub(crate) async fn dav(State(door): State<Arc<Door>>, request: Request) -> Response {
    let answer = async {
        let (caller, ask) = let_in(&door, request, DAV).await?;
        let shelf = shelf::Shelf::of(&door, caller).await?;
        Ok(Dav::new(DAV).answer(&shelf, ask).await)
    };
    send(answer.await)
}

/// Where a calendar app looks that was only told the name of the server.
pub(crate) async fn well_known() -> Response {
    let to = [(header::LOCATION, "/dav/")];
    (StatusCode::MOVED_PERMANENTLY, to).into_response()
}

/// What every request passes first. Nobody hears anything about what is here
/// before we know who they are.
async fn let_in(door: &Door, request: Request, base: &str) -> Reply<(Caller, Ask)> {
    let (parts, body) = request.into_parts();
    if from_a_page(&parts.headers) {
        let why = "this address is for Git and for calendar apps, not for a browser";
        return Err(Fail::with(Error::refused(why), StatusCode::FORBIDDEN));
    }
    let caller = door.enter_by_name(&parts).await?;
    let path = parts.uri.path();
    let headers = parts.headers.iter().filter(|(name, _)| !is_ours(name));
    let ask = Ask {
        method: parts.method.to_string(),
        path: path.strip_prefix(base).unwrap_or(path).to_owned(),
        query: parts.uri.query().unwrap_or_default().to_owned(),
        headers: headers
            .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
            .collect(),
        body: incoming(body),
    };
    Ok((caller, ask))
}

/// Whether a browser sends this for a page. No page can change that, and
/// programs do not say it.
fn from_a_page(headers: &HeaderMap) -> bool {
    let says = |name: &HeaderName| {
        let name = name.as_str();
        name == "origin" || name.starts_with("sec-fetch-")
    };
    headers.keys().any(says)
}

/// What a driver never gets to see: how somebody signed in, and headers that
/// only we may set.
fn is_ours(name: &HeaderName) -> bool {
    let known = [
        header::AUTHORIZATION,
        header::PROXY_AUTHORIZATION,
        header::COOKIE,
    ];
    known.contains(name) || name.as_str().starts_with("nbk-")
}

pub(crate) fn nothing() -> Error {
    Error::not_found("a repository that you can open")
}

/// Finds the repository in `/booking/boathouse.git/info/refs`, and what Git
/// wants of it.
///
/// The end decides, since a folder on the way can have any name. One `.git` is
/// taken off, and it may be left out.
///
/// Below the address by ID, `/node:k29x.git/unfinished`, everybody finds their own
/// unfinished work. Not below a path, because there it could be the name of a
/// repository.
fn repository(path: &str) -> Result<(Target, String), Error> {
    const WANTED: [&str; 3] = ["/info/refs", "/git-upload-pack", "/git-receive-pack"];
    const UNFINISHED: &str = ".git/unfinished";
    let found = WANTED.iter().find_map(|end| {
        let node = path.strip_suffix(end)?;
        Some((node, &end[1..]))
    });
    let (node, wants) = found.ok_or_else(nothing)?;
    if let Some(id) = node
        .strip_prefix("/node:")
        .and_then(|id| id.strip_suffix(UNFINISHED))
        && !id.contains('/')
    {
        let node = format!("node:{id}").parse().map_err(|_| nothing())?;
        return Ok((node, format!("unfinished/{wants}")));
    }
    let node = node.strip_suffix(".git").unwrap_or(node);
    let names = node.split('/').skip(1).map(|name| {
        let name = percent_decode_str(name).decode_utf8().ok()?;
        // Or a name could be two.
        (!name.contains(['/', '\0'])).then(|| name.into_owned())
    });
    let names: Option<Vec<String>> = names.collect();
    let node = names.and_then(|names| node_at(&names.join("/")));
    Ok((node.ok_or_else(nothing)?, wants.to_owned()))
}

/// Where a path without its first slash leads: `booking/boathouse`, or a permanent
/// one such as `node:k29x`.
pub(crate) fn node_at(path: &str) -> Option<Target> {
    let node = match path.starts_with("node:") {
        true => path.to_owned(),
        false => format!("/{path}"),
    };
    node.parse().ok()
}

/// What somebody sends, for a driver to read at its own pace.
fn incoming(body: Body) -> nbk_driver::Body {
    let bytes = body.size_hint().exact();
    let pieces = futures_util::stream::try_unfold(Arriving(body), |mut body| async move {
        let piece = body.next().await.map_err(io::Error::other)?;
        Ok::<_, io::Error>(piece.map(|piece| (piece, body)))
    });
    nbk_driver::Body {
        bytes,
        from: Box::new(StreamReader::new(Box::pin(pieces))),
    }
}

/// Headers a driver may set. Everything else is up to us, above all cookies.
const THEIRS: [HeaderName; 7] = [
    header::ALLOW,
    header::CACHE_CONTROL,
    header::CONTENT_TYPE,
    HeaderName::from_static("dav"),
    header::ETAG,
    header::LAST_MODIFIED,
    header::LOCATION,
];

/// Whether a driver may say this. It answers from the same address as the app,
/// so nothing it sends may ever be a page, a script or a way to somewhere else.
fn may_say(name: &HeaderName, value: &str) -> bool {
    if *name == header::CONTENT_TYPE {
        let mime = value.split(';').next().unwrap_or_default();
        let mime = mime.trim().to_ascii_lowercase();
        let known = ["text/calendar", "text/plain", "text/xml", "application/xml"];
        return mime.starts_with("application/x-git-") || known.contains(&&*mime);
    }
    if *name == header::LOCATION {
        // Two slashes would lead to another host, and browsers read a backslash
        // as a slash.
        return value.starts_with('/') && !value[1..].starts_with(['/', '\\']);
    }
    THEIRS.contains(name)
}

/// Sends an answer, or says in words why there is none.
fn send(answer: Reply<Answer>) -> Response {
    answer.and_then(outgoing).unwrap_or_else(Fail::in_words)
}

fn outgoing(answer: Answer) -> Reply {
    let mut out = Response::builder().status(answer.status);
    // Unless the driver knows better: nobody keeps it, because access can end,
    // and it is bytes to save.
    let mut headers = HeaderMap::from_iter([
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        ),
    ]);
    for (name, value) in &answer.headers {
        let Ok(name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        if let (true, Ok(says)) = (may_say(&name, value), HeaderValue::from_str(value)) {
            headers.insert(name, says);
        }
    }
    // If a browser gets to see it after all, it can do nothing there.
    let fixed = [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'; frame-ancestors 'none'",
        ),
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
    ];
    for (name, text) in fixed {
        headers.insert(name, HeaderValue::from_static(text));
    }
    let body = match answer.body.bytes {
        Some(0) => Body::empty(),
        bytes => {
            if let Some(bytes) = bytes {
                headers.insert(header::CONTENT_LENGTH, HeaderValue::from(bytes));
            }
            Body::from_stream(ReaderStream::with_capacity(answer.body.from, PIECE))
        }
    };
    if let Some(set) = out.headers_mut() {
        *set = headers;
    }
    out.body(body)
        .map_err(|e| Error::broken(format!("an answer could not be made: {e}")).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str) -> Option<(String, String)> {
        let (node, wants) = repository(path).ok()?;
        Some((node.to_string(), wants))
    }

    #[test]
    fn a_driver_cannot_make_a_page_of_ours() {
        for (name, value, may) in [
            ("content-type", "text/calendar; charset=utf-8", true),
            ("content-type", "application/x-git-upload-pack-result", true),
            ("content-type", "text/html", false),
            ("content-type", "TEXT/HTML; charset=utf-8", false),
            ("content-type", "application/xhtml+xml", false),
            ("content-type", "image/svg+xml", false),
            ("content-type", "text/javascript", false),
            ("content-type", "text/css", false),
            ("content-type", "", false),
            ("location", "/dav/calendars/k29x/", true),
            ("location", "/", true),
            ("location", "//evil.example/", false),
            ("location", "/\\evil.example/", false),
            ("location", "https://evil.example/", false),
            ("location", "", false),
            ("etag", "\"1\"", true),
            ("set-cookie", "nbk=1", false),
            ("refresh", "0; url=https://evil.example/", false),
            ("access-control-allow-origin", "*", false),
            ("content-security-policy", "default-src *", false),
        ] {
            let name = HeaderName::from_static(name);
            assert_eq!(may_say(&name, value), may, "{name}: {value}");
        }
    }

    #[test]
    fn the_repository_in_an_address() {
        let refs = |node: &str| Some((node.to_owned(), "info/refs".to_owned()));
        for (path, node) in [
            ("/booking/boathouse.git/info/refs", "/booking/boathouse"),
            ("/booking/boathouse/info/refs", "/booking/boathouse"),
            ("/node:k29x.git/info/refs", "node:k29x"),
            ("/Two%20words/caf%C3%A9.git/info/refs", "/Two words/café"),
            // Names that look like something else.
            ("/old.git/new.git/info/refs", "/old.git/new"),
            ("/a/info/refs.git/info/refs", "/a/info/refs"),
            ("/a.git.git/info/refs", "/a.git"),
        ] {
            assert_eq!(found(path), refs(node), "{path}");
        }
        let push = found("/a.git/git-receive-pack");
        assert_eq!(push, Some(("/a".into(), "git-receive-pack".into())));
        // Their own unfinished work. By a path it is a repository with that name.
        let own = |wants: &str| Some(("node:k29x".to_owned(), format!("unfinished/{wants}")));
        for wants in ["info/refs", "git-receive-pack", "git-upload-pack"] {
            let path = format!("/node:k29x.git/unfinished/{wants}");
            assert_eq!(found(&path), own(wants));
        }
        for (path, node) in [
            ("/a.git/unfinished/info/refs", "/a.git/unfinished"),
            ("/a.git/unfinished.git/info/refs", "/a.git/unfinished"),
        ] {
            assert_eq!(found(path), refs(node), "{path}");
        }
        for nothing in [
            "",
            "/",
            "/a.git",
            "/a.git/",
            "/a.git/HEAD",
            "/a.git/objects/info/packs",
            "/a%2Fb.git/info/refs",
            "/a/../b.git/info/refs",
            "/a/%2e%2e/b.git/info/refs",
            "/a//b.git/info/refs",
            "/a%00.git/info/refs",
            "/%ff.git/info/refs",
        ] {
            assert_eq!(found(nothing), None, "{nothing}");
        }
    }
}
