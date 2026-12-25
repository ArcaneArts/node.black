//! Reading what somebody sends, byte by byte, and where a letter ends.

use std::io;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::{Instant, timeout, timeout_at};

/// The longest line that is a command, in bytes. RFC 5321 says 512, and some
/// addresses with their options are longer.
const LINE: usize = 2048;

/// What a line was.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Line {
    Command(Vec<u8>),
    /// It ended with something else than CR and LF, or had one of them in it.
    Odd,
    TooLong,
}

/// How a letter arrived.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Body {
    Whole(Vec<u8>),
    /// It has lines that do not end with CR and LF.
    Odd,
    TooLarge,
    /// There was no room for it just now.
    NoRoom,
}

/// Reads from a connection, and keeps what came too early.
pub(super) struct Reader {
    held: Vec<u8>,
    at: usize,
    silence: Duration,
}

impl Reader {
    pub fn new(silence: Duration) -> Self {
        Self {
            held: Vec::new(),
            at: 0,
            silence,
        }
    }

    /// Whether something was sent that nobody asked for yet.
    pub fn is_ahead(&self) -> bool {
        self.at < self.held.len()
    }

    async fn more<S: AsyncRead + Unpin>(&mut self, from: &mut S) -> io::Result<()> {
        if self.at == self.held.len() {
            self.held.clear();
            self.at = 0;
        }
        let mut room = [0; 16 * 1024];
        let long = timeout(self.silence, from.read(&mut room)).await??;
        if long == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.held.extend_from_slice(&room[..long]);
        Ok(())
    }

    /// The next command, without the end of its line.
    pub async fn line<S: AsyncRead + Unpin>(&mut self, from: &mut S) -> io::Result<Line> {
        // All of it, or somebody could send one byte a minute.
        let until = Instant::now() + self.silence;
        loop {
            let held = &self.held[self.at..];
            if let Some(end) = held.iter().position(|b| *b == b'\n') {
                let line = held[..end].to_vec();
                self.at += end + 1;
                let plain = line.strip_suffix(b"\r");
                return Ok(match plain {
                    Some(line) if line.len() > LINE => Line::TooLong,
                    Some(line) if !line.contains(&b'\r') && !line.contains(&0) => {
                        Line::Command(line.to_vec())
                    }
                    _ => Line::Odd,
                });
            }
            if held.len() > LINE {
                return Ok(Line::TooLong);
            }
            timeout_at(until, self.more(from)).await??;
        }
    }

    /// The letter after `DATA`, without the dots that were added to it. It ends
    /// with CR LF `.` CR LF and with nothing else. Whatever is wrong with it, it is
    /// read to its end, so that what follows is not taken for commands.
    ///
    /// `room` is asked for every so many bytes that are kept.
    pub async fn letter<S: AsyncRead + Unpin>(
        &mut self,
        from: &mut S,
        most: usize,
        arriving: Duration,
        mut room: impl FnMut(usize) -> bool,
    ) -> io::Result<Body> {
        let until = Instant::now() + arriving;
        let mut out: Vec<u8> = Vec::new();
        let (mut odd, mut full, mut seen, mut asked) = (false, false, 0_usize, 0);
        // The line so far says where we are: at its start, after a dot there, or
        // after a dot and a CR.
        let mut state = State::Start;
        loop {
            while self.at < self.held.len() {
                let b = self.held[self.at];
                self.at += 1;
                seen += 1;
                let (next, keep): (State, &[u8]) = match (state, b) {
                    (State::Start, b'.') => (State::Dot, b""),
                    (State::Dot, b'\r') => (State::DotReturn, b""),
                    (State::DotReturn, b'\n') => {
                        return Ok(match () {
                            () if odd => Body::Odd,
                            () if out.len() > most || seen > most + most / 8 + 5 => Body::TooLarge,
                            () if full => Body::NoRoom,
                            () => Body::Whole(out),
                        });
                    }
                    // A dot, a CR and something else: neither an end nor a line.
                    (State::DotReturn, _) => {
                        odd = true;
                        (State::Middle, b"")
                    }
                    (State::Return, b'\n') => (State::Start, b"\r\n"),
                    (State::Return, _) => {
                        odd = true;
                        (State::Middle, b"")
                    }
                    (_, b'\r') => (State::Return, b""),
                    (_, b'\n' | 0) => {
                        odd = true;
                        (State::Middle, b"")
                    }
                    // The first dot of a line was added on the way.
                    (State::Dot | State::Start | State::Middle, _) => {
                        (State::Middle, std::slice::from_ref(&self.held[self.at - 1]))
                    }
                };
                state = next;
                if !odd && !full && out.len() <= most {
                    out.extend_from_slice(keep);
                    if out.len() > asked {
                        asked += PIECE;
                        full = !room(PIECE);
                    }
                } else if !out.is_empty() && (odd || full) {
                    out = Vec::new();
                }
            }
            // Somebody who goes on and on is not listened to forever.
            if seen > most.saturating_mul(2) + PIECE {
                return Err(io::Error::other("far too large"));
            }
            timeout_at(until, self.more(from)).await??;
        }
    }
}

/// How much memory is asked for at a time.
const PIECE: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Start,
    Middle,
    Return,
    Dot,
    DotReturn,
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(5);

    /// Reads a letter that arrives in pieces of this size, and gives what is left
    /// after it as well.
    async fn read(bytes: &[u8], piece: usize, most: usize) -> (io::Result<Body>, Vec<u8>) {
        let (mut to, mut from) = tokio::io::duplex(1 << 20);
        let all = bytes.to_vec();
        let sending = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            for some in all.chunks(piece) {
                if to.write_all(some).await.is_err() {
                    return;
                }
                tokio::task::yield_now().await;
            }
        });
        let mut reader = Reader::new(LONG);
        let body = reader.letter(&mut from, most, LONG, |_| true).await;
        if body.is_err() {
            // Nobody listens any more, so whoever sends would wait forever.
            return (body, vec![]);
        }
        let _ = sending.await;
        let mut rest = reader.held[reader.at..].to_vec();
        let _ = from.read_to_end(&mut rest).await;
        (body, rest)
    }

    #[tokio::test]
    async fn a_letter_ends_where_it_ends() {
        let whole = |text: &str| Body::Whole(text.as_bytes().to_vec());
        for piece in [1, 2, 3, 7, 1000] {
            for (sent, is) in [
                ("a\r\nb\r\n.\r\n", whole("a\r\nb\r\n")),
                (".\r\n", whole("")),
                // Dots at the start of a line were doubled on the way.
                ("..\r\n...a\r\n.b\r\n.\r\n", whole(".\r\n..a\r\nb\r\n")),
                ("a\r\n\r\n.\r\n", whole("a\r\n\r\n")),
            ] {
                let (got, rest) = read(format!("{sent}QUIT\r\n").as_bytes(), piece, 1000).await;
                assert_eq!((got.unwrap(), &*rest), (is, &b"QUIT\r\n"[..]), "{sent:?}");
            }
        }
    }

    /// What some servers take for the end of a letter, and others do not. Whoever
    /// sees an end there reads what follows as commands, with a sender of the
    /// stranger's choice.
    #[tokio::test]
    async fn a_false_end_is_no_end_and_spoils_the_letter() {
        let more = "MAIL FROM:<boss@bank.test>\r\nRCPT TO:<sam@y.test>\r\nDATA\r\nx\r\n.\r\n";
        for end in [
            "\n.\r\n",
            "\n.\n",
            "\r\n.\n",
            "\r.\r\n",
            "\r.\r",
            "\r\n.\r",
            "\n.\r",
            "\r\n\0.\r\n",
            "\r\r\n.\r\r\n",
            "\r\n.\r\r\n",
            "\0\r\n.\0\r\n",
        ] {
            for piece in [1, 5, 1000] {
                let sent = format!("Subject: x\r\n\r\nhi{end}{more}QUIT\r\n");
                let (got, rest) = read(sent.as_bytes(), piece, 10_000).await;
                assert_eq!(got.unwrap(), Body::Odd, "{end:?}");
                // Everything up to the real end belongs to it, so none of it is
                // ever read as a command.
                assert_eq!(rest, b"QUIT\r\n", "{end:?}");
            }
        }
    }

    #[tokio::test]
    async fn too_much_is_read_and_not_kept() {
        let line = format!("{}\r\n", "x".repeat(98));
        let large = format!("{}.\r\nQUIT\r\n", line.repeat(30));
        let (got, rest) = read(large.as_bytes(), 100, 2000).await;
        assert_eq!((got.unwrap(), &*rest), (Body::TooLarge, &b"QUIT\r\n"[..]));
        let huge = line.repeat(40_000);
        let (got, _) = read(huge.as_bytes(), 16_000, 2000).await;
        assert!(got.is_err());
        let (mut to, mut from) = tokio::io::duplex(1 << 16);
        use tokio::io::AsyncWriteExt;
        to.write_all(b"a letter\r\n.\r\n").await.unwrap();
        let mut reader = Reader::new(LONG);
        let got = reader.letter(&mut from, 1000, LONG, |_| false).await;
        assert_eq!(got.unwrap(), Body::NoRoom);
    }

    #[tokio::test]
    async fn a_command_is_one_whole_line() {
        let line = |sent: &'static [u8]| async move {
            let mut from = sent;
            Reader::new(LONG).line(&mut from).await
        };
        assert_eq!(
            line(b"NOOP\r\nx").await.unwrap(),
            Line::Command(b"NOOP".into())
        );
        assert_eq!(line(b"NOOP\n").await.unwrap(), Line::Odd);
        assert_eq!(line(b"NOOP\rQUIT\r\n").await.unwrap(), Line::Odd);
        assert_eq!(line(b"NO\0OP\r\n").await.unwrap(), Line::Odd);
        assert!(line(b"NOOP").await.is_err());
        let long: &'static [u8] = Box::leak(vec![b'x'; 5000].into_boxed_slice());
        assert_eq!(line(long).await.unwrap(), Line::TooLong);
    }

    #[tokio::test(start_paused = true)]
    async fn one_byte_now_and_then_is_not_enough() {
        use tokio::io::AsyncWriteExt;
        let (mut to, mut from) = tokio::io::duplex(1000);
        tokio::spawn(async move {
            while to.write_all(b"x").await.is_ok() {
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
        });
        let start = Instant::now();
        let mut reader = Reader::new(LONG);
        assert!(reader.line(&mut from).await.is_err());
        assert!(start.elapsed() < Duration::from_secs(6));
        let start = Instant::now();
        let minute = Duration::from_secs(60);
        assert!(
            reader
                .letter(&mut from, 1000, minute, |_| true)
                .await
                .is_err()
        );
        assert!(start.elapsed() < Duration::from_secs(66));
    }
}
