//! Reading lines and counted pieces from a connection, with limits.

use super::{Heard, Trouble};
use nbk_driver::Wire;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

/// What a server may take of us.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// How long it may say nothing at all.
    pub silence: Duration,
    /// How long to wait for the word that a sent message was taken. The standard
    /// says ten minutes, because giving up early is how things get sent twice.
    pub taken: Duration,
    /// The longest line.
    pub line: usize,
    /// The largest message.
    pub message: usize,
    /// The most memory one answer may take, once it was understood.
    pub answer: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            silence: Duration::from_secs(60),
            taken: Duration::from_secs(600),
            line: 1 << 20,
            message: 100 << 20,
            answer: 256 << 20,
        }
    }
}

pub(super) struct Talk {
    wire: Box<dyn Wire>,
    held: Vec<u8>,
    at: usize,
    /// How much of the current answer was read, and since when.
    taken: usize,
    since: Instant,
    pub limits: Limits,
}

/// What a line takes up besides its letters.
const LINE: usize = 40;
/// After ten silences, an answer has to have come faster than this, in bytes a
/// second. Otherwise a word a minute would keep us waiting for ever.
const SLOWEST: u64 = 1024;

impl Talk {
    pub fn new(wire: Box<dyn Wire>, limits: Limits) -> Self {
        Self {
            wire,
            held: Vec::new(),
            at: 0,
            taken: 0,
            since: Instant::now(),
            limits,
        }
    }

    /// A new answer starts, with its own limits.
    pub fn begin(&mut self) {
        (self.taken, self.since) = (0, Instant::now());
    }

    /// Turns on TLS. Whatever came before it in the open is thrown away, because
    /// anybody on the way could have put it there.
    pub async fn protect(&mut self) -> Heard<()> {
        self.held.clear();
        self.at = 0;
        Ok(self.wire.protect().await?)
    }

    pub async fn send(&mut self, bytes: &[u8]) -> Heard<()> {
        let write = async {
            self.wire.write_all(bytes).await?;
            self.wire.flush().await
        };
        // Large messages take a while, so the time is for each megabyte.
        let time = self.limits.silence * (1 + (bytes.len() >> 20) as u32);
        match timeout(time, write).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(gone(&e)),
            Err(_) => Err(silent()),
        }
    }

    /// Reads more, waiting at most this long. `false` if nothing came.
    async fn more(&mut self, wait: Duration) -> Heard<bool> {
        if self.at > 0 {
            self.held.drain(..self.at);
            self.at = 0;
        }
        let room = 64 * 1024;
        self.held.reserve(room);
        match timeout(wait, self.wire.read_buf(&mut self.held)).await {
            Err(_) => Ok(false),
            Ok(Ok(0)) => Err(Trouble::Gone("The server hung up.".into())),
            Ok(Ok(_)) => Ok(true),
            Ok(Err(e)) => Err(gone(&e)),
        }
    }

    /// Counts what an answer takes up.
    pub fn count(&mut self, n: usize) -> Heard<()> {
        self.taken = self.taken.saturating_add(n);
        if self.taken > self.limits.answer {
            return Err(Trouble::Nonsense("an answer without an end".into()));
        }
        let time = self.since.elapsed();
        let least = time.as_secs().saturating_mul(SLOWEST);
        if time > self.limits.silence * 10 && (self.taken as u64) < least {
            return Err(Trouble::Gone("The server answers too slowly.".into()));
        }
        Ok(())
    }

    /// The next line, without its end. `None` if nothing came in time.
    pub async fn line_within(&mut self, wait: Duration) -> Heard<Option<Vec<u8>>> {
        let mut looked = 0;
        loop {
            let held = &self.held[self.at..];
            if let Some(end) = held[looked..].iter().position(|b| *b == b'\n') {
                let end = looked + end;
                let line = held[..end].strip_suffix(b"\r").unwrap_or(&held[..end]);
                let line = line.to_vec();
                self.at += end + 1;
                self.count(end + LINE)?;
                return Ok(Some(line));
            }
            looked = held.len();
            if looked > self.limits.line {
                return Err(Trouble::Nonsense("a line without an end".into()));
            }
            if !self.more(wait).await? {
                return Ok(None);
            }
        }
    }

    pub async fn line(&mut self) -> Heard<Vec<u8>> {
        let line = self.line_within(self.limits.silence).await?;
        line.ok_or_else(silent)
    }

    /// Exactly this many bytes.
    pub async fn bytes(&mut self, n: u64) -> Heard<Vec<u8>> {
        let n = usize::try_from(n).ok();
        let n = n.filter(|n| *n <= self.limits.message);
        let n = n.ok_or_else(|| Trouble::Nonsense("a message larger than allowed".into()))?;
        self.count(n)?;
        // Only as much memory as really arrives, whatever was announced.
        while self.held.len() - self.at < n {
            if !self.more(self.limits.silence).await? {
                return Err(silent());
            }
        }
        let out = self.held[self.at..self.at + n].to_vec();
        self.at += n;
        Ok(out)
    }
}

fn gone(e: &std::io::Error) -> Trouble {
    Trouble::Gone(format!("The connection broke off: {e}."))
}

fn silent() -> Trouble {
    Trouble::Gone("The server stopped answering.".into())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use nbk_driver::Result;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, duplex};

    struct Open(DuplexStream);

    impl AsyncRead for Open {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            into: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_read(cx, into)
        }
    }
    impl AsyncWrite for Open {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            from: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            Pin::new(&mut self.0).poll_write(cx, from)
        }
        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_shutdown(cx)
        }
    }
    #[nbk_driver::async_trait]
    impl Wire for Open {
        async fn protect(&mut self) -> Result<()> {
            Ok(())
        }
    }

    /// A connection to a server that a test plays itself.
    pub fn open(limits: Limits) -> (Talk, DuplexStream) {
        let (here, there) = duplex(64 * 1024);
        (Talk::new(Box::new(Open(here)), limits), there)
    }

    /// Never silent for long, and never done.
    #[tokio::test]
    async fn a_word_now_and_then_is_not_an_answer() {
        let limits = Limits {
            silence: Duration::from_millis(200),
            ..Limits::default()
        };
        let (mut talk, mut there) = open(limits);
        tokio::spawn(async move {
            while there.write_all(b"* wait\r\n").await.is_ok() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        talk.begin();
        let end = async { while talk.line().await.is_ok() {} };
        let over = timeout(Duration::from_secs(30), end).await;
        assert!(over.is_ok(), "it waited for ever");
    }
}
