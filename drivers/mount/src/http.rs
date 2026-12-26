//! What S3 and WebDAV have in common: asking a web server something.

use nbk_driver::{Answer, Ask, Body, Cx, Error, Result};
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};

/// The longest answer that is read as a whole: a page of a list, or why not.
const LONGEST: u64 = 32 << 20;

/// One question. What it does is up to the method.
pub struct Question<'a> {
    pub method: &'a str,
    /// The whole address, written the way an address has to be.
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

pub async fn ask(cx: &Cx, question: Question<'_>) -> Result<Answer> {
    let (path, query) = match question.url.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (question.url, String::new()),
    };
    let ask = Ask {
        method: question.method.to_owned(),
        path,
        query,
        headers: question.headers,
        body: question.body,
    };
    cx.fetch(ask).await
}

/// All of an answer as text.
pub async fn text(answer: Answer) -> Result<String> {
    let mut bytes = Vec::new();
    let read = answer.body.from.take(LONGEST).read_to_end(&mut bytes).await;
    read.map_err(|_| silent())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The connection ended in the middle of something.
pub fn silent() -> Error {
    Error::unavailable("the server")
}

pub fn no(field: &str, why: &str) -> Error {
    Error::bad_input(field, why)
}

/// What a status means for everything that this has no better words for.
pub fn refused(status: u16) -> Error {
    match status {
        401 => no(
            "password",
            "the server does not know this name and password",
        ),
        403 => no("file", "the server does not allow that"),
        404 | 410 => Error::not_found("it"),
        405 | 501 => no("file", "the server cannot do that"),
        409 | 412 => Error::conflict("it"),
        413 => no("file", "it is larger than the server takes"),
        414 => no("file", "its name is longer than the server takes"),
        423 => no("file", "somebody has locked it on the server"),
        507 => no("file", "the server is full"),
        408 | 425 | 429 | 500..=599 => silent(),
        status => no(
            "file",
            &format!("the server says no, with the number {status}"),
        ),
    }
}

/// Goes on reading from a byte, from a server that may or may not have understood
/// that. `None` if it sent something else.
pub async fn from_there(answer: Answer, from: u64) -> Result<Body> {
    let range = answer.header("content-range").and_then(|range| {
        let first = range.strip_prefix("bytes ")?.split('-').next()?;
        first.parse::<u64>().ok()
    });
    match (answer.status, from) {
        (206, _) if range == Some(from) => Ok(answer.body),
        (200, 0) => Ok(answer.body),
        (200, from) => {
            // It sent all of it.
            let mut body = answer.body;
            let mut passed = (&mut body.from).take(from);
            let read = tokio::io::copy(&mut passed, &mut tokio::io::sink()).await;
            read.map_err(|_| silent())?;
            body.bytes = body.bytes.map(|all| all.saturating_sub(from));
            Ok(body)
        }
        // There is nothing after that.
        (416, _) => Ok(Body::empty()),
        _ => Err(silent()),
    }
}

/// Bytes that have to be so many. If they end sooner, that is an error and not the
/// end of the file.
pub struct Whole<R> {
    from: R,
    left: u64,
}

impl<R> Whole<R> {
    pub fn new(from: R, bytes: u64) -> Self {
        Self { from, left: bytes }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for Whole<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = into.filled().len();
        let room = into.remaining();
        ready!(Pin::new(&mut this.from).poll_read(cx, into))?;
        let read = (into.filled().len() - before) as u64;
        if read == 0 && room > 0 && this.left > 0 {
            let why = "the server stopped halfway";
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::UnexpectedEof, why)));
        }
        this.left = this.left.saturating_sub(read);
        Poll::Ready(Ok(()))
    }
}
