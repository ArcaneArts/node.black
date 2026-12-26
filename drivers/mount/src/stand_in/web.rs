//! A web server for the two protocols that are on top of one.

use super::Running;
use bytes::Bytes;
use http_body::{Frame, SizeHint};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

/// A request that has arrived as a whole.
pub struct Asked {
    pub method: String,
    /// As it was sent, written for an address.
    pub path: String,
    #[cfg_attr(not(feature = "stand-in"), expect(dead_code, reason = "for S3"))]
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Asked {
    pub fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// An answer.
pub struct Says {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// Hangs up in the middle of it.
    pub breaks: bool,
    /// Hangs up without a word.
    pub silent: bool,
    /// Waits before it says anything.
    pub after: Duration,
}

impl Says {
    pub fn only(status: u16) -> Self {
        Self::with(status, Vec::new())
    }
    pub fn with(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![],
            body: body.into(),
            breaks: false,
            silent: false,
            after: Duration::ZERO,
        }
    }
    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

/// What is sent, and whether the line breaks after it.
#[derive(Default)]
struct Body {
    body: Option<Bytes>,
    breaks: bool,
}

impl http_body::Body for Body {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        Poll::Ready(match self.body.take() {
            Some(body) => Some(Ok(Frame::data(body))),
            None if self.breaks => Some(Err(io::ErrorKind::ConnectionReset.into())),
            None => None,
        })
    }

    fn size_hint(&self) -> SizeHint {
        match (&self.body, self.breaks) {
            (Some(body), false) => SizeHint::with_exact(body.len() as u64),
            _ => SizeHint::default(),
        }
    }
}

/// The part of something that a `Range` asks for.
pub fn part(asked: &Asked, bytes: &[u8]) -> Says {
    let range = asked.header("range").and_then(|range| {
        let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
        let to = if to.is_empty() {
            usize::MAX
        } else {
            to.parse().ok()?
        };
        Some((from.parse::<usize>().ok()?, to))
    });
    match range {
        None => Says::with(200, bytes),
        Some((from, _)) if from >= bytes.len() => Says::only(416),
        Some((from, to)) => {
            let (last, all) = (to.min(bytes.len() - 1), bytes.len());
            Says::with(206, &bytes[from..=last])
                .header("content-range", format!("bytes {from}-{last}/{all}"))
        }
    }
}

/// Answers every request with what this function says.
pub async fn web(
    port: u16,
    answer: impl Fn(Asked) -> Says + Send + Sync + 'static,
) -> std::io::Result<Running> {
    let answer = Arc::new(answer);
    Running::start_at(port, move |stream| {
        let answer = answer.clone();
        async move {
            let service = service_fn(move |request: Request<Incoming>| {
                let answer = answer.clone();
                async move {
                    let (parts, body) = request.into_parts();
                    let head = parts.method == hyper::Method::HEAD;
                    let headers = parts.headers.iter().map(|(name, value)| {
                        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                        (name.as_str().to_owned(), value)
                    });
                    let headers = headers.collect();
                    let Ok(body) = body.collect().await else {
                        // It broke off, so nothing happens.
                        return Ok::<_, io::Error>(Response::new(Body::default()));
                    };
                    let says = answer(Asked {
                        method: parts.method.to_string(),
                        path: parts.uri.path().to_owned(),
                        query: parts.uri.query().unwrap_or_default().to_owned(),
                        headers,
                        body: body.to_bytes().to_vec(),
                    });
                    tokio::time::sleep(says.after).await;
                    if says.silent {
                        return Err(io::ErrorKind::ConnectionReset.into());
                    }
                    let mut out = Response::builder().status(says.status);
                    for (name, value) in says.headers {
                        out = out.header(name, value);
                    }
                    if head {
                        out = out.header("content-length", says.body.len());
                    }
                    let mut body = if head { Vec::new() } else { says.body };
                    if says.breaks {
                        out = out.header("content-length", body.len());
                        body.truncate(body.len() / 2);
                    }
                    let body = Some(Bytes::from(body));
                    let out = out.body(Body {
                        body,
                        breaks: says.breaks,
                    });
                    Ok(out.unwrap_or_else(|_| Response::new(Body::default())))
                }
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await;
        }
    })
    .await
}
