//! Asking something over HTTP. One question for each connection, because these
//! are rare and go to many places.

use crate::dial::{To, gone, wrong};
use crate::pipe::Pipe;
use crate::{Allowed, How, Place, Reach, Secrets};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use bytes::{Buf, Bytes};
use http_body::{Body as _, Frame, SizeHint};
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper::header::{self, HeaderName, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use nbk_driver::{Answer, Ask, Body, Error, Result, Stream};
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
use tokio::sync::OwnedSemaphorePermit;
use tokio::task::JoinHandle;
use tokio::time::{Instant, Sleep, sleep_until, timeout_at};
use url::{Position, Url};

/// How often an answer may send us somewhere else.
const HOPS: usize = 10;
/// A body up to here is looked through for secrets.
const SMALL: u64 = 1 << 20;
/// How much of an answer that says no is kept.
const NO: u64 = 64 << 10;
/// The most that headers may take up.
const HEADERS: usize = 256 << 10;

/// What we call ourselves. Many servers want to hear something.
const AGENT: &str = "Mozilla/5.0 (compatible; node.black)";

/// Headers that say who is asking, so they stay with the server they are for.
const PERSONAL: &[&str] = &["authorization", "cookie", "proxy-authorization"];
/// Headers that belong to the connection, which is ours.
const OURS: &[&str] = &[
    "connection",
    "content-length",
    "host",
    "keep-alive",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn odd(field: &str, why: &str) -> Error {
    Error::bad_input(field, why)
}

/// A secret that must not go where it was meant to go. What it says never has the
/// secret in it.
fn kept(e: &io::Error) -> Error {
    wrong(e.to_string())
}

pub(crate) async fn fetch(
    reach: &Reach,
    ask: Ask,
    allowed: &Allowed,
    secrets: Arc<dyn Secrets>,
    most: Option<u64>,
) -> Result<Answer> {
    let start = Instant::now();
    let stranger = most.is_some();
    let until = stranger.then(|| start + reach.limits.whole);
    let permit = match stranger {
        true => reach.strangers.clone().acquire_owned().await.ok(),
        false => None,
    };
    let method = ask.method.to_ascii_uppercase();
    let mut method =
        Method::from_bytes(method.as_bytes()).map_err(|_| odd("method", "is not one of HTTP"))?;
    let mut written = ask.path;
    if !ask.query.is_empty() {
        written += if written.contains('?') { "&" } else { "?" };
        written += &ask.query;
    }
    // An address that is a secret itself says where it belongs. Nobody hears
    // which server that is.
    let hidden = secrets.address(&written);
    let mut to = Url::parse(hidden.as_deref().unwrap_or(&written))
        .map_err(|_| odd("path", "is not a web address"))?;
    let mut headers = read_headers(ask.headers)?;
    if let Some(sign_in) = sign_in(&mut to)
        && !headers
            .iter()
            .any(|(name, _)| name == header::AUTHORIZATION)
    {
        headers.push((header::AUTHORIZATION, sign_in));
    }
    let mut body = Outgoing::read(ask.body).await?;
    let mut was_private = false;
    for hop in 0..=HOPS {
        let at = Asked {
            to: &to,
            hidden: hidden.is_some(),
            // What another server says is not for us to fill in.
            fill: hop == 0 && hidden.is_none(),
        };
        let place = at.place()?;
        let dialed = reach.dial(place, allowed).await?;
        if hop > 0 && dialed.private && !was_private {
            return Err(wrong(format!(
                "{} sends us into a private network",
                place.shown
            )));
        }
        was_private = dialed.private;
        let encrypted = to.scheme() == "https";
        let safe = Place {
            host: place.host,
            safe: encrypted || dialed.private,
        };
        let request = at.request(&method, &headers, &mut body, &*secrets, safe)?;
        let pipe = match encrypted {
            true => {
                let patience = reach.limits.connect;
                reach.tls.protect(dialed.stream, place, patience).await?
            }
            false => Pipe::Open(dialed.stream),
        };
        let patience = reach.limits.answer * if request.1 { 20 } else { 1 };
        let end = Instant::now() + patience;
        let end = until.map_or(end, |until| until.min(end));
        let (answer, line) = match timeout_at(end, send(pipe, request.0)).await {
            Ok(Ok(got)) => got,
            _ => return Err(gone(place.shown)),
        };
        let Some(next) = next(&to, &answer, &mut method) else {
            let (parts, incoming) = answer.into_parts();
            let bytes = incoming.size_hint().exact();
            let quiet = Instant::now() + reach.limits.silence;
            let quiet = until.map_or(quiet, |until| until.min(quiet));
            let from = Reading {
                from: incoming,
                have: Bytes::new(),
                left: most,
                silence: reach.limits.silence,
                asleep: Box::pin(sleep_until(quiet)),
                until,
                _line: line,
                _permit: permit,
            };
            let mut body = Body {
                bytes,
                from: Box::new(from),
            };
            if parts.status.as_u16() >= 400 {
                body = without_secrets(body, &*secrets).await;
            }
            return Ok(Answer {
                status: parts.status.as_u16(),
                headers: shown(&parts.headers, &*secrets),
                body,
            });
        };
        if next.origin() != to.origin() {
            headers.retain(|(name, value)| {
                let elsewhere = Place {
                    host: "",
                    safe: false,
                };
                let secret = secrets.fill(value.as_bytes(), elsewhere, How::Plain);
                !PERSONAL.contains(&name.as_str()) && matches!(secret, Ok(None))
            });
        }
        to = next;
        body = Outgoing::default();
    }
    Err(wrong("sends us in circles"))
}

/// Where an answer sends us, if it does and we may just go there.
fn next(from: &Url, answer: &Response<Incoming>, method: &mut Method) -> Option<Url> {
    let looks = *method == Method::GET || *method == Method::HEAD;
    match answer.status() {
        StatusCode::SEE_OTHER => {}
        StatusCode::MOVED_PERMANENTLY
        | StatusCode::FOUND
        | StatusCode::TEMPORARY_REDIRECT
        | StatusCode::PERMANENT_REDIRECT
            if looks => {}
        _ => return None,
    }
    let to = answer.headers().get(header::LOCATION)?.to_str().ok()?;
    let mut to = from.join(to).ok()?;
    if !looks {
        *method = Method::GET;
    }
    // A name and password in there would be the other server's idea.
    let _ = to.set_username("");
    let _ = to.set_password(None);
    Some(to)
}

/// Takes a name and a password out of an address, as a header.
fn sign_in(to: &mut Url) -> Option<HeaderValue> {
    if to.username().is_empty() && to.password().is_none() {
        return None;
    }
    let plain = |text: &str| -> Vec<u8> { percent(text) };
    let mut both = plain(to.username());
    both.push(b':');
    both.extend(plain(to.password().unwrap_or_default()));
    let _ = to.set_username("");
    let _ = to.set_password(None);
    let mut value =
        HeaderValue::from_str(&format!("Basic {}", BASE64_STANDARD.encode(both))).ok()?;
    value.set_sensitive(true);
    Some(value)
}

/// Reads `%41`.
fn percent(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let digits = text.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        match digits.and_then(|two| u8::from_str_radix(two, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    out
}

fn read_headers(all: Vec<(String, String)>) -> Result<Vec<(HeaderName, HeaderValue)>> {
    let mut out = Vec::with_capacity(all.len() + 1);
    for (name, value) in all {
        let bad = || odd("headers", "one of them cannot be sent");
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| bad())?;
        let value = HeaderValue::from_str(&value).map_err(|_| bad())?;
        if !OURS.contains(&name.as_str()) {
            out.push((name, value));
        }
    }
    if !out.iter().any(|(name, _)| name == header::USER_AGENT) {
        out.push((header::USER_AGENT, HeaderValue::from_static(AGENT)));
    }
    Ok(out)
}

/// One question to one server.
struct Asked<'a> {
    to: &'a Url,
    hidden: bool,
    fill: bool,
}

impl<'a> Asked<'a> {
    fn place(&self) -> Result<To<'a>> {
        let not = || odd("path", "is not a web address");
        if !matches!(self.to.scheme(), "http" | "https") {
            return Err(not());
        }
        let host = self.to.host_str().ok_or_else(not)?;
        Ok(To {
            host,
            port: self.to.port_or_known_default().ok_or_else(not)?,
            shown: if self.hidden { "the server" } else { host },
        })
    }

    /// The request, and whether it may take long to send.
    fn request(
        &self,
        method: &Method,
        headers: &[(HeaderName, HeaderValue)],
        body: &mut Outgoing,
        secrets: &dyn Secrets,
        place: Place<'_>,
    ) -> Result<(Request<Outgoing>, bool)> {
        if self.hidden && !place.safe {
            return Err(wrong(
                "is not encrypted, so the address would not stay secret. It has to start with https",
            ));
        }
        let fill = |bytes: &[u8], how| secrets.fill(bytes, place, how).map_err(|e| kept(&e));
        let mut path = self.to[Position::BeforePath..Position::AfterQuery].to_owned();
        if self.fill
            && let Some(filled) = fill(path.as_bytes(), How::Address)?
        {
            path = String::from_utf8(filled).map_err(|_| odd("path", "cannot be sent"))?;
        }
        let mut out = Request::builder()
            .method(method.clone())
            .uri(path)
            .header(
                header::HOST,
                &self.to[Position::BeforeHost..Position::AfterPort],
            )
            .header(header::CONNECTION, "close");
        for (name, value) in headers {
            let value = match fill(value.as_bytes(), How::Plain)? {
                Some(filled) => {
                    let value = HeaderValue::from_bytes(&filled);
                    let mut value = value.map_err(|_| odd("headers", "one cannot be sent"))?;
                    value.set_sensitive(true);
                    value
                }
                None => value.clone(),
            };
            out = out.header(name, value);
        }
        let mut body = std::mem::take(body);
        if body.rest.is_none()
            && let Some(filled) = fill(&body.first, How::Plain)?
        {
            body = Outgoing {
                size: Some(filled.len() as u64),
                first: filled.into(),
                rest: None,
            };
        }
        let long = body.rest.is_some();
        let request = out.body(body).map_err(|_| odd("path", "cannot be sent"))?;
        Ok((request, long))
    }
}

/// Ends a connection when nobody reads from it any more.
struct Held(JoinHandle<()>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn send(pipe: Pipe, request: Request<Outgoing>) -> hyper::Result<(Response<Incoming>, Held)> {
    let mut builder = http1::Builder::new();
    builder.max_buf_size(HEADERS);
    let (mut to, line) = builder.handshake(TokioIo::new(pipe)).await?;
    let line = Held(tokio::spawn(async move {
        // What went wrong shows up where the answer is read.
        let _ = line.await;
    }));
    let answer = to.send_request(request).await?;
    Ok((answer, line))
}

/// Headers for the driver, without secrets that the server repeats.
fn shown(all: &header::HeaderMap, secrets: &dyn Secrets) -> Vec<(String, String)> {
    let one = |(name, value): (&HeaderName, &HeaderValue)| {
        let bytes = secrets.hide(value.as_bytes());
        let bytes = bytes.as_deref().unwrap_or(value.as_bytes());
        (
            name.as_str().to_owned(),
            String::from_utf8_lossy(bytes).into_owned(),
        )
    };
    all.iter().map(one).collect()
}

/// An answer that says no often repeats the question, and ends up in a message
/// for people.
async fn without_secrets(body: Body, secrets: &dyn Secrets) -> Body {
    let mut bytes = Vec::new();
    // Whatever arrived is better than nothing.
    let _ = body.from.take(NO).read_to_end(&mut bytes).await;
    Body::of(secrets.hide(&bytes).unwrap_or(bytes))
}

/// What goes out with a question.
#[derive(Default)]
struct Outgoing {
    first: Bytes,
    rest: Option<Stream>,
    size: Option<u64>,
}

impl Outgoing {
    async fn read(body: Body) -> Result<Self> {
        let mut from = body.from;
        let mut first = Vec::new();
        let read = (&mut from).take(SMALL).read_to_end(&mut first).await;
        read.map_err(|_| Error::broken("what should be sent stopped halfway"))?;
        let whole = (first.len() as u64) < SMALL;
        Ok(Self {
            size: match whole {
                true => Some(first.len() as u64),
                false => body.bytes,
            },
            first: first.into(),
            rest: (!whole).then_some(from),
        })
    }
}

impl http_body::Body for Outgoing {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        let this = self.get_mut();
        if !this.first.is_empty() {
            return Poll::Ready(Some(Ok(Frame::data(std::mem::take(&mut this.first)))));
        }
        let Some(rest) = &mut this.rest else {
            return Poll::Ready(None);
        };
        let mut room = vec![0; 32 * 1024];
        let mut some = ReadBuf::new(&mut room);
        ready!(Pin::new(rest).poll_read(cx, &mut some))?;
        let read = some.filled().len();
        if read == 0 {
            this.rest = None;
            return Poll::Ready(None);
        }
        room.truncate(read);
        Poll::Ready(Some(Ok(Frame::data(room.into()))))
    }

    fn is_end_stream(&self) -> bool {
        self.first.is_empty() && self.rest.is_none()
    }

    fn size_hint(&self) -> SizeHint {
        self.size
            .map_or_else(SizeHint::default, SizeHint::with_exact)
    }
}

/// An answer on its way in, with its limits.
struct Reading {
    from: Incoming,
    have: Bytes,
    left: Option<u64>,
    silence: Duration,
    asleep: Pin<Box<Sleep>>,
    until: Option<Instant>,
    _line: Held,
    _permit: Option<OwnedSemaphorePermit>,
}

impl AsyncRead for Reading {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if !this.have.is_empty() {
                let some = this.have.len().min(into.remaining());
                into.put_slice(&this.have[..some]);
                this.have.advance(some);
                return Poll::Ready(Ok(()));
            }
            match Pin::new(&mut this.from).poll_frame(cx) {
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Ready(Some(Err(_))) => {
                    let why = "the answer stopped halfway";
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::UnexpectedEof, why)));
                }
                Poll::Ready(Some(Ok(frame))) => {
                    let Ok(data) = frame.into_data() else {
                        continue;
                    };
                    if let Some(left) = &mut this.left {
                        *left = left.checked_sub(data.len() as u64).ok_or_else(|| {
                            io::Error::new(io::ErrorKind::FileTooLarge, "it is larger than allowed")
                        })?;
                    }
                    this.have = data;
                    let next = Instant::now() + this.silence;
                    let next = this.until.map_or(next, |until| until.min(next));
                    this.asleep.as_mut().reset(next);
                }
                Poll::Pending => {
                    ready!(this.asleep.as_mut().poll(cx));
                    let why = "the answer takes too long";
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::TimedOut, why)));
                }
            }
        }
    }
}
