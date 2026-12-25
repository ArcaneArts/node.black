//! One conversation with another mail server.

use super::check::{Spf, domain_of};
use super::letter::{Body, Line, Reader};
use super::{Held, Letter, Shared, Whose};
use jiff::Timestamp;
use nbk_driver::Error;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::server::TlsStream;

/// A letter that went through more servers than this goes round in circles.
const HOPS: usize = 50;
/// How long an answer to somebody who guesses addresses takes.
const SLOW: Duration = Duration::from_secs(1);

/// The connection, encrypted or not.
enum Way {
    Open(TcpStream),
    Safe(Box<TlsStream<TcpStream>>),
    /// It is being encrypted right now, or that went wrong.
    Gone,
}

macro_rules! either {
    ($self:ident, $name:ident($($arg:expr),*)) => {
        match $self.get_mut() {
            Way::Open(stream) => Pin::new(stream).$name($($arg),*),
            Way::Safe(stream) => Pin::new(stream).$name($($arg),*),
            Way::Gone => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
        }
    };
}

impl AsyncRead for Way {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        either!(self, poll_read(cx, into))
    }
}

impl AsyncWrite for Way {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        from: &[u8],
    ) -> Poll<io::Result<usize>> {
        either!(self, poll_write(cx, from))
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        either!(self, poll_flush(cx))
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        either!(self, poll_shutdown(cx))
    }
}

/// Says that there is no room, in one line.
pub(super) async fn turn_away(mut stream: TcpStream, name: &str) {
    let line = format!("421 4.7.0 {name} is busy. Come again later\r\n");
    let _ = timeout(Duration::from_secs(5), stream.write_all(line.as_bytes())).await;
}

/// What was said about the letter that comes next.
#[derive(Default)]
struct Envelope {
    from: Option<String>,
    /// Each address, and whose it is.
    to: Vec<(String, String)>,
}

struct Talk<'a> {
    shared: &'a Arc<Shared>,
    way: Way,
    reader: Reader,
    ip: IpAddr,
    /// What the other one calls itself.
    helo: Option<String>,
    /// It knows the newer way of talking.
    extended: bool,
    envelope: Envelope,
    spf: Option<Spf>,
    mistakes: usize,
    /// Commands since the last letter.
    idle: usize,
}

/// What to do after a command.
enum Next {
    Go,
    HangUp,
}

/// A command that is about an address: `FROM:<sam@example.org> SIZE=100`.
#[derive(Debug, PartialEq, Eq)]
struct Path {
    address: String,
    size: Option<usize>,
}

/// Takes the address out of a command. `None` if it makes no sense.
fn path(rest: &str, word: &str) -> Option<Path> {
    let head = rest.get(..word.len())?;
    if !head.eq_ignore_ascii_case(word) {
        return None;
    }
    let rest = rest[word.len()..].trim_start();
    // With the marks around it, as every real server writes it. Without them it
    // cannot be told where a name with a space in it ends.
    let inner = rest.strip_prefix('<')?;
    let (address, more) = inner.split_once('>')?;
    let mut size = None;
    for option in more.split_whitespace() {
        let (name, value) = option.split_once('=').unwrap_or((option, ""));
        if name.eq_ignore_ascii_case("SIZE") {
            size = Some(value.parse().ok()?);
        }
    }
    let address = address.trim().to_lowercase();
    Some(Path { address, size })
}

/// Whether an address can be one. A way through other servers, as in
/// `@a,@b:sam@c`, was a thing once, and is only used to get around rules now.
fn is_address(address: &str) -> bool {
    let odd = |c: char| c.is_whitespace() || c.is_control() || "<>()[],;:\\\"".contains(c);
    let Some((name, domain)) = address.rsplit_once('@') else {
        return false;
    };
    address.len() <= 254
        && !name.is_empty()
        && name.len() <= 64
        && !domain.is_empty()
        && !address.contains(odd)
        && !name.contains('@')
        && !domain.split('.').any(str::is_empty)
}

/// Makes what somebody said fit for a header: one line, and not endless.
fn plain(text: &str) -> String {
    let fits = |c: &char| c.is_ascii_graphic() && !"()<>\\\"".contains(*c);
    text.chars().filter(fits).take(255).collect()
}

/// Talks to somebody until they go, or have to.
pub(super) async fn talk(shared: &Arc<Shared>, stream: TcpStream, ip: IpAddr) -> io::Result<()> {
    let _ = stream.set_nodelay(true);
    let limits = shared.door.limits;
    let mut talk = Talk {
        shared,
        way: Way::Open(stream),
        reader: Reader::new(limits.silence),
        ip: ip.to_canonical(),
        helo: None,
        extended: false,
        envelope: Envelope::default(),
        spf: None,
        mistakes: 0,
        idle: 0,
    };
    // Whoever talks before we said hello does not listen anyway.
    if let Way::Open(stream) = &talk.way {
        let mut one = [0];
        if timeout(limits.greeting, stream.peek(&mut one))
            .await
            .is_ok()
        {
            return talk.say("554 5.5.1 Wait for the greeting").await;
        }
    }
    let hello = format!("220 {} ESMTP", shared.door.name);
    talk.say(&hello).await?;
    loop {
        let line = talk.reader.line(&mut talk.way).await;
        let line = match line {
            Ok(line) => line,
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                return talk.say("421 4.4.2 That took too long").await;
            }
            Err(e) => return Err(e),
        };
        let next = match line {
            Line::Command(line) => match String::from_utf8(line) {
                Ok(line) => talk.command(&line).await?,
                Err(_) => talk.mistake("500 5.5.2 That is not a text").await?,
            },
            // What comes after it could be anything, and was perhaps written by
            // somebody else.
            Line::Odd => {
                talk.say("500 5.5.2 A line ends with CR and LF").await?;
                Next::HangUp
            }
            Line::TooLong => {
                talk.say("500 5.5.2 That line is too long").await?;
                Next::HangUp
            }
        };
        if matches!(next, Next::HangUp) {
            return talk.way.shutdown().await;
        }
    }
}

impl Talk<'_> {
    async fn say(&mut self, line: &str) -> io::Result<()> {
        let silence = self.shared.door.limits.silence;
        let bytes = format!("{line}\r\n");
        timeout(silence, async {
            self.way.write_all(bytes.as_bytes()).await?;
            self.way.flush().await
        })
        .await?
    }

    async fn go(&mut self, line: &str) -> io::Result<Next> {
        self.say(line).await?;
        Ok(Next::Go)
    }

    /// Says what is wrong, and hangs up after too much of it.
    async fn mistake(&mut self, line: &str) -> io::Result<Next> {
        self.mistakes += 1;
        if self.mistakes >= self.shared.door.limits.mistakes {
            self.say("421 4.7.0 Too many mistakes").await?;
            return Ok(Next::HangUp);
        }
        self.go(line).await
    }

    async fn command(&mut self, line: &str) -> io::Result<Next> {
        self.idle += 1;
        if self.idle > self.shared.door.limits.idle {
            self.say("421 4.7.0 Come again with a letter").await?;
            return Ok(Next::HangUp);
        }
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        match verb.to_ascii_uppercase().as_str() {
            "EHLO" | "HELO" if rest.is_empty() => self.mistake("501 5.5.4 Say who you are").await,
            "EHLO" => self.hello(rest, true).await,
            "HELO" => self.hello(rest, false).await,
            "STARTTLS" => self.encrypt().await,
            "MAIL" => self.from(rest).await,
            "RCPT" => self.to(rest).await,
            "DATA" => self.data().await,
            "RSET" => {
                self.envelope = Envelope::default();
                self.go("250 2.0.0 Forgotten").await
            }
            "NOOP" => self.go("250 2.0.0 Fine").await,
            // Whether there is somebody is said when there is a letter for them.
            "VRFY" | "EXPN" => self.mistake("252 2.1.5 Send a letter and see").await,
            "QUIT" => {
                self.say("221 2.0.0 Good bye").await?;
                Ok(Next::HangUp)
            }
            // There is nobody who signs in here.
            _ => self.mistake("502 5.5.1 Not here").await,
        }
    }

    async fn hello(&mut self, name: &str, extended: bool) -> io::Result<Next> {
        self.helo = Some(plain(name));
        self.extended = extended;
        self.envelope = Envelope::default();
        let door = &self.shared.door;
        if !extended {
            let line = format!("250 {}", door.name);
            return self.go(&line).await;
        }
        let mut lines = vec![
            door.name.clone(),
            "PIPELINING".into(),
            format!("SIZE {}", door.limits.letter),
            "8BITMIME".into(),
            "SMTPUTF8".into(),
            "ENHANCEDSTATUSCODES".into(),
        ];
        if door.tls.is_some() && matches!(self.way, Way::Open(_)) {
            lines.push("STARTTLS".into());
        }
        let last = lines.len() - 1;
        let lines = lines.iter().enumerate().map(|(n, line)| {
            let mark = if n == last { ' ' } else { '-' };
            format!("250{mark}{line}")
        });
        let all = lines.collect::<Vec<_>>().join("\r\n");
        self.go(&all).await
    }

    async fn encrypt(&mut self) -> io::Result<Next> {
        let Some(tls) = self.shared.door.tls.clone() else {
            return self.mistake("502 5.5.1 Not here").await;
        };
        // What came along with it was sent in the open, perhaps by somebody on the
        // way, and must not be read as if it had been encrypted.
        if self.reader.is_ahead() {
            self.say("554 5.5.1 Wait for the answer").await?;
            return Ok(Next::HangUp);
        }
        if matches!(self.way, Way::Safe(_)) {
            return self.mistake("503 5.5.1 It is encrypted already").await;
        }
        self.say("220 2.0.0 Go on").await?;
        // Whatever was said before counts for nothing now.
        self.helo = None;
        self.envelope = Envelope::default();
        self.spf = None;
        let Way::Open(stream) = std::mem::replace(&mut self.way, Way::Gone) else {
            return Err(io::ErrorKind::NotConnected.into());
        };
        let silence = self.shared.door.limits.silence;
        let safe = timeout(silence, tls.accept(stream)).await??;
        self.way = Way::Safe(Box::new(safe));
        Ok(Next::Go)
    }

    async fn from(&mut self, rest: &str) -> io::Result<Next> {
        if self.helo.is_none() {
            return self.mistake("503 5.5.1 Say hello first").await;
        }
        if self.envelope.from.is_some() {
            return self.mistake("503 5.5.1 One letter after the other").await;
        }
        let Some(path) = path(rest, "FROM:") else {
            return self.mistake("501 5.5.4 It is MAIL FROM:<address>").await;
        };
        if !path.address.is_empty() && !is_address(&path.address) {
            return self.mistake("553 5.1.7 That is not an address").await;
        }
        let limits = self.shared.door.limits;
        if path.size.is_some_and(|size| size > limits.letter) {
            return self.go("552 5.3.4 That is too large").await;
        }
        if !self.shared.gray.counts(self.ip, Instant::now()) {
            return self.go("451 4.7.1 That is a lot. Come again later").await;
        }
        self.spf = None;
        self.envelope.from = Some(path.address);
        self.go("250 2.1.0 Fine").await
    }

    async fn to(&mut self, rest: &str) -> io::Result<Next> {
        let Some(from) = self.envelope.from.clone() else {
            return self.mistake("503 5.5.1 Say who it is from first").await;
        };
        let Some(path) = path(rest, "TO:") else {
            return self.mistake("501 5.5.4 It is RCPT TO:<address>").await;
        };
        let limits = self.shared.door.limits;
        if self.envelope.to.len() >= limits.people {
            return self.go("452 4.5.3 Send the rest in another one").await;
        }
        // A notice that something did not arrive is for the one who sent it.
        if from.is_empty() && !self.envelope.to.is_empty() {
            return self.mistake("550 5.5.3 A notice is for one person").await;
        }
        let whose = match is_address(&path.address) {
            true => self.shared.office.whose(&path.address).await,
            false => Whose::Nobodys,
        };
        let inbox = match whose {
            Whose::Inbox(inbox) => inbox,
            Whose::NotNow => return self.go("451 4.3.0 Come again later").await,
            Whose::Nobodys => {
                return self
                    .mistake("550 5.7.1 We only take mail for ourselves")
                    .await;
            }
            Whose::Unknown => {
                // Whoever tries one name after the other gets slower answers.
                tokio::time::sleep(SLOW.min(limits.silence / 4) * (self.mistakes as u32)).await;
                return self
                    .mistake("550 5.1.1 There is nobody with this address")
                    .await;
            }
        };
        if !self.ip.is_loopback() {
            let helo = self.helo.clone().unwrap_or_default();
            let door = &self.shared.door;
            if self.spf.is_none() {
                let spf = door.checks.spf(self.ip, &helo, &door.name, &from).await;
                self.spf = Some(spf);
            }
            let known = self.spf.as_ref().is_some_and(|spf| spf.pass);
            let gray = &self.shared.gray;
            if !known && gray.waits(self.ip, &from, &path.address, Instant::now()) {
                return self
                    .go("451 4.7.1 We do not know you yet. Come again in a minute")
                    .await;
            }
        }
        self.envelope.to.push((path.address, inbox));
        self.go("250 2.1.5 Fine").await
    }

    async fn data(&mut self) -> io::Result<Next> {
        if self.envelope.to.is_empty() {
            return self.mistake("503 5.5.1 Say who it is for first").await;
        }
        // The same trick as with encrypting: a letter that was sent before we said
        // yes. It is not wrong, but no real server does it.
        self.say("354 Go on, and end with a dot").await?;
        let limits = self.shared.door.limits;
        let mut held: Vec<Held> = Vec::new();
        let shared = self.shared.clone();
        let body = self
            .reader
            .letter(&mut self.way, limits.letter, limits.arriving, |bytes| {
                let more = shared.hold(bytes);
                let fits = more.is_some();
                held.extend(more);
                fits
            });
        let body = body.await?;
        let envelope = std::mem::take(&mut self.envelope);
        let bytes = match body {
            Body::Whole(bytes) => bytes,
            Body::Odd => {
                return self.mistake("550 5.6.0 A line ends with CR and LF").await;
            }
            Body::TooLarge => return self.go("552 5.3.4 That is too large").await,
            Body::NoRoom => {
                return self
                    .go("452 4.3.1 There is no room. Come again later")
                    .await;
            }
        };
        let from = envelope.from.unwrap_or_default();
        self.deliver(&from, envelope.to, bytes).await
    }

    /// Whether mail for this domain comes here. What people here write to each other
    /// never comes through this door, so whoever stands at it with a name from here
    /// has to prove it, also if the domain says nothing about that.
    async fn is_ours(&self, domain: &str) -> bool {
        let anybody = format!("postmaster@{}", domain.to_lowercase());
        self.shared.office.whose(&anybody).await != Whose::Nobodys
    }

    async fn deliver(
        &mut self,
        from: &str,
        to: Vec<(String, String)>,
        bytes: Vec<u8>,
    ) -> io::Result<Next> {
        self.shared.gray.took(self.ip, bytes.len());
        if hops(&bytes) > HOPS {
            return self.go("554 5.4.6 This goes round in circles").await;
        }
        let door = &self.shared.door;
        let helo = self.helo.clone().unwrap_or_default();
        let nothing = || Spf::nothing(domain_of(from).unwrap_or(&helo));
        let spf = self.spf.clone().unwrap_or_else(nothing);
        let verdict = door
            .checks
            .judge(self.ip, &helo, &door.name, from, &spf, &bytes);
        let verdict = verdict.await;
        if verdict.refuse {
            return self
                .go("550 5.7.1 The domain it is from does not allow this")
                .await;
        }
        let junk = match (verdict.junk, verdict.unproven) {
            (None, Some(domain)) if self.is_ours(&domain).await => Some(format!(
                "It says that it is from {domain}, and it is not from here"
            )),
            (junk, _) => junk,
        };
        let mut top = format!("Return-Path: <{from}>\r\n{}", verdict.header);
        let how = match (&self.way, self.extended) {
            (Way::Safe(_), _) => "ESMTPS",
            (_, true) => "ESMTP",
            (_, false) => "SMTP",
        };
        let at = Timestamp::now().strftime("%a, %d %b %Y %H:%M:%S +0000");
        top += &format!(
            "Received: from {helo} ([{}])\r\n\tby {} with {how};\r\n\t{at}\r\n",
            self.ip, door.name
        );
        let bytes = Arc::new([top.as_bytes(), &bytes].concat());
        // One inbox gets it once, however many of its addresses are named.
        let mut done: Vec<String> = Vec::new();
        for (address, inbox) in to {
            if done.contains(&inbox) {
                continue;
            }
            let letter = Letter {
                from: from.to_owned(),
                to: address,
                bytes: bytes.clone(),
                junk: junk.clone(),
            };
            match self.shared.office.take(&inbox, letter).await {
                Ok(()) => done.push(inbox),
                Err(Error::BadInput { .. }) => {
                    return self.go("554 5.6.0 This cannot be read as a letter").await;
                }
                // The other one sends all of it again. Whoever has it already does
                // not get it twice.
                Err(_) => {
                    return self
                        .go("451 4.3.0 It could not be saved. Come again later")
                        .await;
                }
            }
        }
        self.idle = 0;
        self.go("250 2.0.0 It is here").await
    }
}

/// How many servers a letter went through.
fn hops(bytes: &[u8]) -> usize {
    let head = bytes.windows(4).position(|w| w == b"\r\n\r\n");
    let head = &bytes[..head.unwrap_or(bytes.len())];
    let lines = head.split(|b| *b == b'\n');
    let is = |line: &&[u8]| {
        let name = line.get(..9);
        name.is_some_and(|name| name.eq_ignore_ascii_case(b"received:"))
    };
    lines.filter(is).count()
}
