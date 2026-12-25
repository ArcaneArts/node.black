//! Sending mail. The one thing that must be right here is knowing whether a
//! message went out.

use super::talk::Talk;
use super::{Heard, Limits, Trouble, tidy};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nbk_driver::{Cx, Server, Tls};
use std::collections::BTreeSet;

/// What became of a message.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sent {
    /// The server has it.
    Yes,
    /// It certainly does not, and trying again may work.
    Later(String),
    /// It certainly does not, and will not take it.
    Never(String),
    /// Nobody knows. The server got all of it, and never said whether it took
    /// it.
    Unknown,
}

/// What to call ourselves where nobody has to know who we are.
pub(crate) const NOBODY: &str = "localhost";

/// A connection that is signed in and can send.
pub(crate) struct Smtp {
    talk: Talk,
    can: BTreeSet<String>,
}

/// An answer: its number, and its words.
struct Said(u16, String);

impl Smtp {
    /// Connects and signs in.
    pub async fn open(
        cx: &Cx,
        to: &Server,
        user: &str,
        password: &str,
        limits: Limits,
    ) -> Heard<Self> {
        // The name is for the server's log. It gets nothing about this computer.
        let mut it = Self::greet(cx, to, NOBODY, limits).await?;
        it.sign_in(user, password).await?;
        Ok(it)
    }

    /// Connects, as far as saying hello and being protected. `name` is what we call
    /// ourselves.
    pub async fn greet(cx: &Cx, to: &Server, name: &str, limits: Limits) -> Heard<Self> {
        let mut it = Self::begin(cx, to, name, limits).await?;
        if to.tls == Tls::Later {
            it.say("STARTTLS").await?.good()?;
            it.talk.protect().await?;
            it.hello(name).await?;
        }
        Ok(it)
    }

    async fn begin(cx: &Cx, to: &Server, name: &str, limits: Limits) -> Heard<Self> {
        let mut it = Self {
            talk: Talk::new(cx.connect(to).await?, limits),
            can: BTreeSet::new(),
        };
        it.read().await?.good()?;
        it.hello(name).await?;
        Ok(it)
    }

    /// Connects to the server of somebody we do not know. If it can encrypt, it
    /// does, whoever it is. If that goes wrong it is done in the open, as everybody
    /// did until recently. A letter that does not arrive helps nobody, and somebody
    /// on the way who wants to read it could keep the two from encrypting anyway.
    pub async fn meet(cx: &Cx, to: &Server, name: &str, limits: Limits) -> Heard<Self> {
        let mut it = Self::begin(cx, to, name, limits).await?;
        if !it.can.contains("STARTTLS") {
            return Ok(it);
        }
        let safe = async {
            it.say("STARTTLS").await?.good()?;
            it.talk.protect().await?;
            it.hello(name).await?;
            Ok::<_, Trouble>(it)
        };
        match safe.await {
            Ok(it) => Ok(it),
            Err(_) => Self::begin(cx, to, name, limits).await,
        }
    }

    async fn hello(&mut self, name: &str) -> Heard<()> {
        let said = self.say(&format!("EHLO {name}")).await?.good()?;
        self.can = said.lines().map(str::to_uppercase).collect();
        Ok(())
    }

    /// Ways to sign in.
    fn can_sign_in(&self, how: &str) -> bool {
        let mut lines = self.can.iter().filter_map(|l| l.strip_prefix("AUTH"));
        lines.any(|l| l.split([' ', '=']).any(|w| w == how))
    }

    async fn sign_in(&mut self, user: &str, password: &str) -> Heard<()> {
        let said = if self.can_sign_in("PLAIN") {
            let plain = STANDARD.encode(format!("\0{user}\0{password}"));
            self.say(&format!("AUTH PLAIN {plain}")).await?
        } else if self.can_sign_in("LOGIN") {
            self.say("AUTH LOGIN").await?;
            self.say(&STANDARD.encode(user)).await?;
            self.say(&STANDARD.encode(password)).await?
        } else {
            let why = "it offers no way to sign in with a password";
            return Err(Trouble::SignIn(why.into()));
        };
        match said {
            Said(200..300, _) => Ok(()),
            Said(400..500, why) => Err(Trouble::Gone(format!("The server is busy: {why}."))),
            Said(_, why) => Err(Trouble::SignIn(why)),
        }
    }

    async fn read(&mut self) -> Heard<Said> {
        self.talk.begin();
        let mut text = String::new();
        loop {
            let line = self.talk.line().await?;
            let line = String::from_utf8_lossy(&line).into_owned();
            let number = line.get(..3).and_then(|n| n.parse().ok());
            let number = number.ok_or_else(|| Trouble::Nonsense(line.clone()))?;
            text.push_str(line.get(4..).unwrap_or_default());
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(Said(number, text));
            }
            text.push('\n');
        }
    }

    async fn say(&mut self, line: &str) -> Heard<Said> {
        if line.contains(['\r', '\n']) {
            return Err(Trouble::Refused("a line break in an address".into()));
        }
        self.talk.send(format!("{line}\r\n").as_bytes()).await?;
        self.read().await
    }

    /// Sends one message to everybody, or to nobody: if one address is refused,
    /// nothing goes out, and the person can put it right.
    pub async fn send(&mut self, from: &str, to: &[String], message: &[u8]) -> Sent {
        match self.offer(from, to, message).await {
            Ok(()) => {}
            Err(Trouble::Refused(why)) => return Sent::Never(why),
            Err(other) => return Sent::Later(other.words()),
        }
        self.end().await
    }

    /// Says that this was all of it.
    async fn end(&mut self) -> Sent {
        // From here on the server may have it.
        self.talk.limits.silence = self.talk.limits.taken;
        if self.talk.send(b".\r\n").await.is_err() {
            return Sent::Unknown;
        }
        match self.read().await {
            Ok(Said(200..300, _)) => Sent::Yes,
            Ok(Said(400..500, why)) => Sent::Later(tidy(&why)),
            Ok(Said(_, why)) => Sent::Never(tidy(&why)),
            Err(_) => Sent::Unknown,
        }
    }

    /// Sends one message to as many as the server takes, and says what became of
    /// each. For a server that is only one of several, where nobody can put an
    /// address right for all of them.
    pub async fn each(&mut self, from: &str, to: &[String], message: &[u8]) -> Vec<(String, Sent)> {
        let all = |sent: Sent| to.iter().map(|one| (one.clone(), sent.clone())).collect();
        let no = |trouble: Trouble| match trouble {
            Trouble::Refused(why) => Sent::Never(why),
            other => Sent::Later(other.words()),
        };
        if let Err(trouble) = self.from(from, message).await {
            return all(no(trouble));
        }
        let (mut out, mut taken) = (Vec::new(), Vec::new());
        for one in to {
            match self.say(&format!("RCPT TO:<{one}>")).await {
                // It has to stay the same connection, or the others get nothing.
                Err(gone) => return all(no(gone)),
                Ok(said) => match said.good() {
                    Ok(_) => taken.push(one.clone()),
                    Err(trouble) => out.push((one.clone(), no(trouble))),
                },
            }
        }
        if taken.is_empty() {
            return out;
        }
        let sent = match self.body(message).await {
            Err(trouble) => no(trouble),
            Ok(()) => self.end().await,
        };
        out.extend(taken.into_iter().map(|one| (one, sent.clone())));
        out
    }

    /// Everything up to the dot that makes it final.
    async fn offer(&mut self, from: &str, to: &[String], message: &[u8]) -> Heard<()> {
        self.from(from, message).await?;
        for one in to {
            let said = self.say(&format!("RCPT TO:<{one}>")).await?;
            said.good_about(one)?;
        }
        self.body(message).await
    }

    async fn from(&mut self, from: &str, message: &[u8]) -> Heard<()> {
        let size = match self.can.iter().any(|l| l.starts_with("SIZE")) {
            true => format!(" SIZE={}", message.len()),
            false => String::new(),
        };
        let said = self.say(&format!("MAIL FROM:<{from}>{size}")).await?;
        said.good().map(drop)
    }

    async fn body(&mut self, message: &[u8]) -> Heard<()> {
        match self.say("DATA").await? {
            Said(354, _) => {}
            other => {
                other.good()?;
                return Err(Trouble::Nonsense("it did not wait for the message".into()));
            }
        }
        self.talk.send(&dotted(message)).await
    }
}

impl Said {
    fn good(self) -> Heard<String> {
        match self.0 {
            200..400 => Ok(self.1),
            400..500 => Err(Trouble::Gone(tidy(&self.1))),
            _ => Err(Trouble::Refused(tidy(&self.1))),
        }
    }
    fn good_about(self, who: &str) -> Heard<()> {
        let Self(number, why) = self;
        let why = format!("{who}: {}", tidy(&why));
        Self(number, why).good().map(drop)
    }
}

/// A message in which every line ends with CR and LF, and neither is anywhere
/// else. Servers do not agree on what one of them by itself means, and somebody
/// could use that to end a message where we did not.
pub(crate) fn lines(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + message.len() / 64);
    let mut rest = message.iter().copied().peekable();
    while let Some(b) = rest.next() {
        match b {
            b'\r' => {
                rest.next_if_eq(&b'\n');
                out.extend(b"\r\n");
            }
            b'\n' => out.extend(b"\r\n"),
            b => out.push(b),
        }
    }
    if !out.is_empty() && !out.ends_with(b"\r\n") {
        out.extend(b"\r\n");
    }
    out
}

/// A message as it travels: a line that starts with a dot gets a second one,
/// because a dot by itself is the end.
fn dotted(message: &[u8]) -> Vec<u8> {
    let message = lines(message);
    let mut out = Vec::with_capacity(message.len() + message.len() / 64);
    for line in message.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b".") {
            out.push(b'.');
        }
        out.extend(line);
    }
    out
}

#[test]
fn a_dot_does_not_end_it() {
    let out = dotted(b"a\n.\r\n..b\r\nc");
    assert_eq!(out, b"a\r\n..\r\n...b\r\nc\r\n");
    // Not where somebody else would see an end either.
    for odd in ["a\r.\r\nMAIL", "a\n.\nMAIL", "a\n.\rMAIL", "a\r.\rMAIL"] {
        assert_eq!(dotted(odd.as_bytes()), b"a\r\n..\r\nMAIL\r\n", "{odd:?}");
    }
    assert_eq!(dotted(b""), b"");
}
