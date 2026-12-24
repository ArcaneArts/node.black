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
        let mut it = Self::greet(cx, to, limits).await?;
        it.sign_in(user, password).await?;
        Ok(it)
    }

    /// Connects, as far as saying hello and being protected.
    pub async fn greet(cx: &Cx, to: &Server, limits: Limits) -> Heard<Self> {
        let mut it = Self {
            talk: Talk::new(cx.connect(to).await?, limits),
            can: BTreeSet::new(),
        };
        it.read().await?.good()?;
        it.hello().await?;
        if to.tls == Tls::Later {
            it.say("STARTTLS").await?.good()?;
            it.talk.protect().await?;
            it.hello().await?;
        }
        Ok(it)
    }

    async fn hello(&mut self) -> Heard<()> {
        // The name is for the server's log. It gets nothing about this computer.
        let said = self.say("EHLO localhost").await?.good()?;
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
        self.talk.taken = 0;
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

    /// Everything up to the dot that makes it final.
    async fn offer(&mut self, from: &str, to: &[String], message: &[u8]) -> Heard<()> {
        let size = match self.can.iter().any(|l| l.starts_with("SIZE")) {
            true => format!(" SIZE={}", message.len()),
            false => String::new(),
        };
        self.say(&format!("MAIL FROM:<{from}>{size}"))
            .await?
            .good()?;
        for one in to {
            let said = self.say(&format!("RCPT TO:<{one}>")).await?;
            said.good_about(one)?;
        }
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

/// A message as it travels: every line ends the same way, and one that starts
/// with a dot gets a second, because a dot by itself is the end.
fn dotted(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + message.len() / 64);
    for line in message.split_inclusive(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.starts_with(b".") {
            out.push(b'.');
        }
        out.extend(line);
        out.extend(b"\r\n");
    }
    out
}

#[test]
fn a_dot_does_not_end_it() {
    let out = dotted(b"a\n.\r\n..b\r\nc");
    assert_eq!(out, b"a\r\n..\r\n...b\r\nc\r\n");
}
