//! Sending contents: files, records as files, and whatever drivers list.
//!
//! These come from anybody, and are served from the same address as the app. So
//! they get headers of their own that take away everything a page could do.

use crate::door::Door;
use crate::kinds::{self, Kind, Show};
use crate::reply::{Fail, Reply};
use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use bytes::Bytes;
use nbk_core::op::Read;
use nbk_core::{Caller, Contents, Error};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use std::io::{self, Read as _};

/// How much is read from the disk at once.
const PIECE: usize = 256 << 10;
/// The revision that was sent, to base a change on.
const REV: HeaderName = HeaderName::from_static("nbk-rev");
/// Below this, compressing is not worth it.
pub(crate) const WORTH_IT: u64 = 1024;

/// Reads something, as a browser asks for it: whole, a part of it, or only if
/// it is not the same as last time.
pub(crate) async fn send(
    door: &Door,
    caller: &Caller,
    mut read: Read,
    download: bool,
    headers: &HeaderMap,
) -> Reply {
    let wanted = wanted(headers).filter(|_| read.r#as.is_none());
    let (contents, bytes) = if let Some(wanted) = &wanted {
        let mut other = read.clone();
        other.r#as = Some(wanted.clone());
        match door.open(caller, other.clone()).await {
            // It may be that type already, and its driver offers no others.
            Err(no @ Error::Unsupported { .. }) => {
                let found = door.open(caller, read.clone()).await?;
                let mime = kinds::of(&found.0.name).mime;
                let mime = mime.split(';').next().unwrap_or_default();
                if kinds::ending(mime) != Some(wanted) {
                    return Err(Fail::with(no, StatusCode::NOT_ACCEPTABLE));
                }
                found
            }
            found => {
                read = other;
                found?
            }
        }
    } else {
        door.open(caller, read.clone()).await?
    };
    let kind = kinds::of(&contents.name);
    // A part of it was asked for in the input already, by whoever knows how.
    let whole = read.from.is_none() && read.to.is_none();
    // What a driver lists is not stored, and can be read from the middle as well,
    // such as a film in an archive.
    let size = contents.blob.as_ref().map(|blob| blob.bytes);
    let size = size.or(contents.bytes.filter(|_| whole));
    let ranged = headers.contains_key(header::RANGE);
    let squeeze = whole && !ranged && will_shrink(kind, &contents, headers);

    let mut out = Response::builder();
    let set = out.headers_mut().expect("nothing was set yet");
    describe(set, kind, &contents, download)?;
    if let (true, Some(blob)) = (whole, &contents.blob) {
        // Compressed bytes are not the same bytes, which is what W/ says.
        let weak = if squeeze { "W/" } else { "" };
        let tag = value(&format!("{weak}\"{}\"", blob.id))?;
        if same(headers, header::IF_NONE_MATCH, &blob.id) {
            set.remove(header::CONTENT_TYPE);
            set.insert(header::ETAG, tag);
            return finish(out.status(StatusCode::NOT_MODIFIED), Body::empty());
        }
        set.insert(header::ETAG, tag);
    }
    if whole && size.is_some() {
        set.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    }

    let current = !headers.contains_key(header::IF_RANGE)
        || contents
            .blob
            .as_ref()
            .is_some_and(|blob| same(headers, header::IF_RANGE, &blob.id));
    if let (true, true, Some(size)) = (whole, current, size) {
        match range(headers, size) {
            Range::All => {}
            Range::Nothing => {
                let all = value(&format!("bytes */{size}"))?;
                set.insert(header::CONTENT_RANGE, all);
                set.remove(header::CONTENT_TYPE);
                return finish(out.status(StatusCode::RANGE_NOT_SATISFIABLE), Body::empty());
            }
            Range::Part { from, to } => {
                drop(bytes);
                // The same revision, or this could be a part of something else.
                read.rev = contents.rev;
                (read.from, read.to) = (Some(from), Some(to));
                let (now, bytes) = door.open(caller, read).await?;
                // Whoever only has a link is not told a revision, so it may be another
                // one by now.
                if now.blob.map(|blob| blob.id) != contents.blob.as_ref().map(|b| b.id.clone()) {
                    return Err(Error::refused("it changed a moment ago. Ask again").into());
                }
                let part = value(&format!("bytes {from}-{}/{size}", to - 1))?;
                set.insert(header::CONTENT_RANGE, part);
                set.insert(header::CONTENT_LENGTH, HeaderValue::from(to - from));
                return finish(out.status(StatusCode::PARTIAL_CONTENT), stream(bytes));
            }
        }
    }
    if let Some(bytes) = contents.bytes {
        set.insert(header::CONTENT_LENGTH, HeaderValue::from(bytes));
    }
    finish(out, stream(bytes))
}

fn finish(out: axum::http::response::Builder, body: Body) -> Reply {
    out.body(body)
        .map_err(|e| Error::broken(format!("an answer could not be made: {e}")).into())
}

fn value(text: &str) -> Result<HeaderValue, Fail> {
    HeaderValue::from_str(text)
        .map_err(|_| Error::broken(format!("{text:?} does not fit in a header")).into())
}

/// Says what it is, and forbids it everything.
fn describe(out: &mut HeaderMap, kind: Kind, contents: &Contents, download: bool) -> Reply<()> {
    let boxed = "sandbox; default-src 'none'; img-src data:; media-src data:; font-src data:; \
                 style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; \
                 frame-ancestors 'self'";
    // What browsers draw their own pictures, films and PDFs with.
    let plain = "default-src 'none'; img-src 'self'; media-src 'self'; object-src 'self'; \
                 style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; \
                 frame-ancestors 'self'";
    let policy = match kind.show {
        Show::Plain => plain,
        Show::Boxed | Show::Save => boxed,
    };
    let fixed = [
        (header::CONTENT_TYPE, kind.mime),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        // Ask every time, because access can end. The hash makes that cheap.
        (header::CACHE_CONTROL, "private, no-cache"),
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
    ];
    for (name, text) in fixed {
        out.insert(name, HeaderValue::from_static(text));
    }
    let save = download || kind.show == Show::Save;
    out.insert(
        header::CONTENT_DISPOSITION,
        value(&named(&contents.name, save))?,
    );
    if let Some(rev) = contents.rev {
        out.insert(REV, HeaderValue::from(rev));
    }
    Ok(())
}

/// What may stay as it is in the name of a file. From RFC 8187.
const NAME: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'!')
    .remove(b'#')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'-')
    .remove(b'.')
    .remove(b'^')
    .remove(b'_')
    .remove(b'`')
    .remove(b'|')
    .remove(b'~');

/// The name twice: once for programs that only know ASCII, once as it is.
fn named(name: &str, save: bool) -> String {
    let how = if save { "attachment" } else { "inline" };
    let safe = |c: char| (c.is_ascii_graphic() || c == ' ') && !matches!(c, '"' | '\\' | '%');
    let ascii: String = name
        .chars()
        .map(|c| if safe(c) { c } else { '_' })
        .collect();
    let exact = utf8_percent_encode(name, NAME);
    format!("{how}; filename=\"{ascii}\"; filename*=UTF-8''{exact}")
}

/// The format someone asks for with `Accept`. A browser takes anything, and
/// says so, and then gets it as it is.
fn wanted(headers: &HeaderMap) -> Option<String> {
    let accept = headers.get(header::ACCEPT)?.to_str().ok()?;
    let mut types = accept.split(',').map(|one| {
        let one = one.split(';').next().unwrap_or_default();
        one.trim()
    });
    if types.clone().any(|one| one.ends_with("/*")) {
        return None;
    }
    types.find_map(kinds::ending).map(str::to_owned)
}

fn will_shrink(kind: Kind, contents: &Contents, headers: &HeaderMap) -> bool {
    let accept = headers.get(header::ACCEPT_ENCODING);
    let accept = accept.and_then(|a| a.to_str().ok()).unwrap_or_default();
    kinds::shrinks(kind.mime)
        && contents.bytes.is_none_or(|bytes| bytes >= WORTH_IT)
        && ["gzip", "br"].iter().any(|one| accept.contains(one))
}

/// Whether a header mentions these very contents.
fn same(headers: &HeaderMap, name: HeaderName, hash: &str) -> bool {
    let tags = headers.get_all(name).iter().filter_map(|t| t.to_str().ok());
    tags.flat_map(|tags| tags.split(',')).any(|tag| {
        let tag = tag.trim();
        tag == "*" || tag.trim_start_matches("W/").trim_matches('"') == hash
    })
}

#[derive(Debug, PartialEq)]
enum Range {
    All,
    Part { from: u64, to: u64 },
    Nothing,
}

/// The part that is asked for. Several parts at once, and anything that makes
/// no sense, get everything, which is always allowed.
fn range(headers: &HeaderMap, size: u64) -> Range {
    let parse = || {
        let text = headers.get(header::RANGE)?.to_str().ok()?;
        let (from, to) = text.strip_prefix("bytes=")?.trim().split_once('-')?;
        let number = |text: &str| match text {
            "" => Some(None),
            text if text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok().map(Some),
            _ => None,
        };
        match (number(from)?, number(to)?) {
            (Some(from), Some(last)) if last < from => None,
            (Some(from), last) => {
                let to = last.map_or(size, |last: u64| last.saturating_add(1).min(size));
                Some((from, to))
            }
            (None, Some(last)) => Some((size.saturating_sub(last), size)),
            (None, None) => None,
        }
    };
    match parse() {
        None => Range::All,
        Some((from, to)) if from >= to => Range::Nothing,
        Some((from, to)) => Range::Part { from, to },
    }
}

/// Reads as fast as whoever listens can take it, and no faster. A thread is
/// only busy while the disk is, so a thousand slow downloads hold up nobody.
fn stream(from: nbk_core::Bytes) -> Body {
    let pieces = futures_util::stream::try_unfold(from, |mut from| async move {
        let read = move || {
            let mut piece = Vec::with_capacity(PIECE);
            let all = (&mut from).take(PIECE as u64).read_to_end(&mut piece);
            all.map(|_| (piece, from))
        };
        let (piece, from) = tokio::task::spawn_blocking(read)
            .await
            .map_err(io::Error::other)??;
        Ok::<_, io::Error>((!piece.is_empty()).then(|| (Bytes::from(piece), from)))
    });
    Body::from_stream(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(text: &'static str) -> Range {
        let headers = [(header::RANGE, HeaderValue::from_static(text))];
        range(&headers.into_iter().collect(), 1000)
    }

    #[test]
    fn parts_of_a_file() {
        let part = |from, to| Range::Part { from, to };
        assert_eq!(asks("bytes=0-0"), part(0, 1));
        assert_eq!(asks("bytes=0-"), part(0, 1000));
        assert_eq!(asks("bytes=500-9999"), part(500, 1000));
        assert_eq!(asks("bytes=-100"), part(900, 1000));
        assert_eq!(asks("bytes=-5000"), part(0, 1000));
        assert_eq!(asks("bytes=1000-"), Range::Nothing);
        assert_eq!(asks("bytes=-0"), Range::Nothing);
        for all in [
            "bytes=5-2",
            "bytes=0-1,5-6",
            "bytes=a-b",
            "bytes=-",
            "bytes=+1-5",
            "lines=0-5",
            "bytes=99999999999999999999999-",
        ] {
            assert_eq!(asks(all), Range::All, "{all}");
        }
    }

    #[test]
    fn a_name_cannot_break_out_of_its_header() {
        let got = named("a\"; b\r\nSet-Cookie: x\\é.txt", true);
        assert!(!got.contains(['\r', '\n', '\\']), "{got}");
        assert_eq!(got.matches('"').count(), 2, "{got}");
        assert!(got.ends_with("%C3%A9.txt"), "{got}");
        assert!(HeaderValue::from_str(&got).is_ok());
    }

    #[test]
    fn a_browser_gets_things_as_they_are() {
        let accept = |text| {
            let headers = [(header::ACCEPT, HeaderValue::from_static(text))];
            wanted(&headers.into_iter().collect())
        };
        assert_eq!(accept("text/html,application/xhtml+xml,*/*;q=0.8"), None);
        assert_eq!(accept("image/avif,image/webp,image/*,*/*;q=0.8"), None);
        assert_eq!(accept("text/markdown").as_deref(), Some("md"));
        assert_eq!(accept("text/html;q=0.9").as_deref(), Some("html"));
    }
}
