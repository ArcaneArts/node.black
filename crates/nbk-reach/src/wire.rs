//! A connection that a driver talks through, in a protocol of its own.

use crate::dial::{self, To, wrong};
use crate::pipe::Pipe;
use crate::{Allowed, How, Place, Reach, Secrets};
use nbk_driver::{Error, Result, Server, Tls, Wire, async_trait};
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use zeroize::Zeroizing;

/// The longest line that is looked through for a secret.
const LINE: usize = 16 * 1024;

struct Line {
    pipe: Option<Pipe>,
    host: String,
    safe: bool,
    /// What it takes to turn on TLS later.
    later: Option<Later>,
    secrets: Arc<dyn Secrets>,
    out: Option<Going>,
    /// A secret was in what was written last, so the server may repeat it.
    listening: bool,
    /// What came since then and has no end of a line yet.
    half: Vec<u8>,
    /// What may be read, and how much of it was.
    whole: (Vec<u8>, usize),
}

/// What still has to go out.
struct Going {
    bytes: Zeroizing<Vec<u8>>,
    sent: usize,
    /// How long it was for the driver, with stand-ins.
    all: usize,
}

struct Later {
    tls: Arc<dial::Tls>,
    patience: Duration,
    port: u16,
    /// Whoever it is.
    anybody: bool,
}

pub(crate) async fn open(
    reach: &Reach,
    to: &Server,
    allowed: &Allowed,
    secrets: Arc<dyn Secrets>,
) -> Result<Box<dyn Wire>> {
    let at = To {
        host: &to.host,
        port: to.port,
        shown: &to.host,
    };
    let dialed = reach.dial(at, allowed).await?;
    let (pipe, safe) = match to.tls {
        Tls::Always => (
            reach
                .tls
                .protect(dialed.stream, at, reach.limits.connect)
                .await?,
            true,
        ),
        Tls::Later => (Pipe::Open(dialed.stream), false),
        Tls::Never if dialed.private => (Pipe::Open(dialed.stream), true),
        // Nobody knows who is there, so no secret goes out on it, encrypted or not.
        Tls::Open => (Pipe::Open(dialed.stream), false),
        Tls::Never => {
            let why = format!(
                "{} is on the internet, where a connection has to be encrypted",
                to.host
            );
            return Err(wrong(why));
        }
    };
    let later = matches!(to.tls, Tls::Later | Tls::Open).then(|| Later {
        tls: reach.tls.clone(),
        patience: reach.limits.connect,
        port: to.port,
        anybody: to.tls == Tls::Open,
    });
    Ok(Box::new(Line {
        pipe: Some(pipe),
        host: to.host.clone(),
        safe,
        later,
        secrets,
        out: None,
        listening: false,
        half: Vec::new(),
        whole: (Vec::new(), 0),
    }))
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "it is closed")
}

impl Line {
    fn filled(&self, bytes: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let to = Place {
            host: &self.host,
            safe: self.safe,
        };
        self.secrets.fill(bytes, to, How::Plain)
    }

    /// Lets the driver read these bytes, without the secrets in them.
    fn show(&mut self, bytes: Vec<u8>) {
        let bytes = self.secrets.hide(&bytes).unwrap_or(bytes);
        self.whole = (bytes, 0);
    }
}

impl AsyncRead for Line {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            let (held, at) = &mut this.whole;
            if *at < held.len() {
                let some = &held[*at..held.len().min(*at + into.remaining())];
                into.put_slice(some);
                *at += some.len();
                return Poll::Ready(Ok(()));
            }
            let pipe = Pin::new(this.pipe.as_mut().ok_or_else(closed)?);
            if !this.listening && this.half.is_empty() {
                return pipe.poll_read(cx, into);
            }
            if !this.listening {
                // The driver went on without waiting for the end of the line.
                let half = std::mem::take(&mut this.half);
                this.show(half);
                continue;
            }
            // The answer to a line with a secret in it, line by line.
            let mut room = [0; 4096];
            let mut some = ReadBuf::new(&mut room);
            ready!(pipe.poll_read(cx, &mut some))?;
            let end = some.filled().is_empty();
            this.half.extend_from_slice(some.filled());
            let line = this.half.iter().rposition(|b| *b == b'\n');
            let cut = match line {
                _ if end && this.half.is_empty() => return Poll::Ready(Ok(())),
                _ if end || this.half.len() > LINE => this.half.len(),
                Some(at) => at + 1,
                None => continue,
            };
            let rest = this.half.split_off(cut);
            let ready = std::mem::replace(&mut this.half, rest);
            this.show(ready);
        }
    }
}

impl AsyncWrite for Line {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if this.out.is_none() {
            let filled = this.filled(bytes)?;
            this.listening = filled.is_some();
            let Some(filled) = filled else {
                return Pin::new(this.pipe.as_mut().ok_or_else(closed)?).poll_write(cx, bytes);
            };
            this.out = Some(Going {
                bytes: Zeroizing::new(filled),
                sent: 0,
                all: bytes.len(),
            });
        }
        let pipe = this.pipe.as_mut().ok_or_else(closed)?;
        while let Some(going) = &mut this.out {
            if going.sent == going.bytes.len() {
                let all = going.all;
                this.out = None;
                return Poll::Ready(Ok(all));
            }
            let sent = ready!(Pin::new(&mut *pipe).poll_write(cx, &going.bytes[going.sent..]))?;
            if sent == 0 {
                return Poll::Ready(Err(io::ErrorKind::WriteZero.into()));
            }
            going.sent += sent;
        }
        Poll::Ready(Err(closed()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(self.get_mut().pipe.as_mut().ok_or_else(closed)?).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(self.get_mut().pipe.as_mut().ok_or_else(closed)?).poll_shutdown(cx)
    }
}

#[async_trait]
impl Wire for Line {
    async fn protect(&mut self) -> Result<()> {
        let already = || Error::broken("this connection is protected already, or never will be");
        let later = self.later.take().ok_or_else(already)?;
        let Some(Pipe::Open(stream)) = self.pipe.take() else {
            return Err(already());
        };
        let to = To {
            host: &self.host,
            port: later.port,
            shown: &self.host,
        };
        let tls = &later.tls;
        self.pipe = Some(match later.anybody {
            true => tls.cover(stream, to, later.patience).await?,
            false => tls.protect(stream, to, later.patience).await?,
        });
        self.safe = !later.anybody;
        Ok(())
    }
}
