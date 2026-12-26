//! The protocol: version 3, which is what every server speaks. See
//! <https://datatracker.ietf.org/doc/html/draft-ietf-secsh-filexfer-02>.
//!
//! Questions have numbers, so many can be on their way at once. That is what makes
//! reading and writing fast over a long distance.

use nbk_driver::{Error, Result, Wire};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

/// The longest answer. Nobody sends more than was asked for, and a list of a folder
/// comes in pieces much smaller than this.
const LONGEST: u32 = 4 << 20;
/// How much is read or written with one question. Every server takes this much.
pub const PIECE: usize = 32 * 1024;
/// How many of those are on their way at once.
pub const AT_ONCE: usize = 32;

mod says {
    pub const INIT: u8 = 1;
    pub const VERSION: u8 = 2;
    pub const STATUS: u8 = 101;
    pub const HANDLE: u8 = 102;
    pub const DATA: u8 = 103;
    pub const NAME: u8 = 104;
    pub const ATTRS: u8 = 105;
}
pub mod asks {
    pub const OPEN: u8 = 3;
    pub const CLOSE: u8 = 4;
    pub const READ: u8 = 5;
    pub const WRITE: u8 = 6;
    pub const LSTAT: u8 = 7;
    pub const FSTAT: u8 = 8;
    pub const SETSTAT: u8 = 9;
    pub const OPENDIR: u8 = 11;
    pub const READDIR: u8 = 12;
    pub const REMOVE: u8 = 13;
    pub const MKDIR: u8 = 14;
    pub const RMDIR: u8 = 15;
    pub const STAT: u8 = 17;
    pub const RENAME: u8 = 18;
    pub const EXTENDED: u8 = 200;
}
pub mod open {
    pub const READ: u32 = 1;
    pub const WRITE: u32 = 2;
    pub const CREATE: u32 = 8;
}

/// What is known about something.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attrs {
    pub bytes: u64,
    pub mode: Option<u32>,
    pub written: u32,
}

impl Attrs {
    const KIND: u32 = 0o170_000;
    pub fn is_folder(&self) -> bool {
        self.mode.is_some_and(|mode| mode & Self::KIND == 0o040_000)
    }
    pub fn is_link(&self) -> bool {
        self.mode.is_some_and(|mode| mode & Self::KIND == 0o120_000)
    }
    /// A file, also if the server does not say what it is.
    pub fn is_file(&self) -> bool {
        self.mode
            .is_none_or(|mode| matches!(mode & Self::KIND, 0 | 0o100_000))
    }
    /// The same as long as nobody wrote to it, as far as a disk can tell.
    pub fn version(&self) -> String {
        format!("{}-{}", self.bytes, self.written)
    }
}

/// An answer, without its number.
#[derive(Debug)]
pub enum Said {
    Status(u32),
    Handle(Vec<u8>),
    Data(Vec<u8>),
    Names(Vec<(Vec<u8>, Attrs)>),
    Attrs(Attrs),
}

/// A question as it grows.
pub struct Packet(Vec<u8>);

impl Packet {
    fn new(kind: u8, number: u32) -> Self {
        let mut out = vec![0, 0, 0, 0, kind];
        out.extend(number.to_be_bytes());
        Self(out)
    }
    pub fn number(mut self, number: u32) -> Self {
        self.0.extend(number.to_be_bytes());
        self
    }
    pub fn long(mut self, number: u64) -> Self {
        self.0.extend(number.to_be_bytes());
        self
    }
    pub fn text(mut self, bytes: &[u8]) -> Self {
        self.0.extend((bytes.len() as u32).to_be_bytes());
        self.0.extend(bytes);
        self
    }
}

/// Reads what a server sent, without believing any length in it.
struct Reader<'a>(&'a [u8]);

fn odd() -> Error {
    Error::bad_input("server", "it says something that is not SFTP")
}

impl<'a> Reader<'a> {
    fn take(&mut self, many: usize) -> Result<&'a [u8]> {
        let (some, rest) = self.0.split_at_checked(many).ok_or_else(odd)?;
        self.0 = rest;
        Ok(some)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn number(&mut self) -> Result<u32> {
        let four = self.take(4)?;
        Ok(four.iter().fold(0, |all, byte| all << 8 | u32::from(*byte)))
    }
    fn long(&mut self) -> Result<u64> {
        Ok(u64::from(self.number()?) << 32 | u64::from(self.number()?))
    }
    fn text(&mut self) -> Result<&'a [u8]> {
        let long = self.number()? as usize;
        self.take(long)
    }
    fn attrs(&mut self) -> Result<Attrs> {
        let has = self.number()?;
        let mut out = Attrs::default();
        if has & 1 != 0 {
            out.bytes = self.long()?;
        }
        if has & 2 != 0 {
            self.long()?;
        }
        if has & 4 != 0 {
            out.mode = Some(self.number()?);
        }
        if has & 8 != 0 {
            self.number()?;
            out.written = self.number()?;
        }
        if has & 0x8000_0000 != 0 {
            for _ in 0..self.number()? {
                self.text()?;
                self.text()?;
            }
        }
        Ok(out)
    }
}

/// A connection that somebody is signed in on.
pub struct Talk {
    wire: Box<dyn Wire>,
    /// How long the server may say nothing.
    silence: Duration,
    next: u32,
    /// The server can put a file in the place of another in one step.
    pub replaces: bool,
    /// It can write a file through to the disk.
    pub flushes: bool,
}

fn silent() -> Error {
    Error::unavailable("the server")
}

impl Talk {
    pub async fn begin(wire: Box<dyn Wire>, silence: Duration) -> Result<Self> {
        let mut this = Self {
            wire,
            silence,
            next: 0,
            replaces: false,
            flushes: false,
        };
        // The first message has the version in the place of the number.
        this.send(vec![Packet::new(says::INIT, 3)]).await?;
        let bytes = this.receive().await?;
        let mut from = Reader(&bytes);
        if from.byte()? != says::VERSION {
            return Err(odd());
        }
        from.number()?;
        while !from.0.is_empty() {
            let (name, _) = (from.text()?, from.text()?);
            this.replaces |= name == b"posix-rename@openssh.com";
            this.flushes |= name == b"fsync@openssh.com";
        }
        Ok(this)
    }

    pub fn packet(&mut self, kind: u8) -> (u32, Packet) {
        self.next = self.next.wrapping_add(1);
        (self.next, Packet::new(kind, self.next))
    }

    pub async fn send(&mut self, all: Vec<Packet>) -> Result<()> {
        let mut out = Vec::new();
        for Packet(mut one) in all {
            let long = (one.len() - 4) as u32;
            one[..4].copy_from_slice(&long.to_be_bytes());
            out.extend(one);
        }
        let send = async {
            self.wire.write_all(&out).await?;
            self.wire.flush().await
        };
        match timeout(self.silence, send).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(silent()),
        }
    }

    async fn receive(&mut self) -> Result<Vec<u8>> {
        let read = async {
            let long = self.wire.read_u32().await?;
            if long > LONGEST {
                return Ok(None);
            }
            let mut bytes = vec![0; long as usize];
            self.wire.read_exact(&mut bytes).await?;
            Ok::<_, std::io::Error>(Some(bytes))
        };
        match timeout(self.silence, read).await {
            Ok(Ok(Some(bytes))) => Ok(bytes),
            Ok(Ok(None)) => Err(odd()),
            _ => Err(silent()),
        }
    }

    /// The next answer, and the number of the question it is for.
    pub async fn hear(&mut self) -> Result<(u32, Said)> {
        let bytes = self.receive().await?;
        let mut from = Reader(&bytes);
        let (kind, number) = (from.byte()?, from.number()?);
        let said = match kind {
            says::STATUS => Said::Status(from.number()?),
            says::HANDLE => Said::Handle(from.text()?.to_vec()),
            says::DATA => Said::Data(from.text()?.to_vec()),
            says::ATTRS => Said::Attrs(from.attrs()?),
            says::NAME => {
                let mut all = Vec::new();
                for _ in 0..from.number()? {
                    let name = from.text()?.to_vec();
                    // The same for people, with a date that depends on the server.
                    from.text()?;
                    all.push((name, from.attrs()?));
                }
                Said::Names(all)
            }
            _ => return Err(odd()),
        };
        Ok((number, said))
    }

    /// Asks one thing and waits for the answer.
    pub async fn ask(&mut self, kind: u8, fill: impl FnOnce(Packet) -> Packet) -> Result<Said> {
        let (number, packet) = self.packet(kind);
        self.send(vec![fill(packet)]).await?;
        match self.hear().await? {
            (its, said) if its == number => Ok(said),
            _ => Err(odd()),
        }
    }

    /// The same for something that is only done or not.
    pub async fn done(&mut self, kind: u8, fill: impl FnOnce(Packet) -> Packet) -> Result<()> {
        match self.ask(kind, fill).await? {
            Said::Status(0) => Ok(()),
            Said::Status(why) => Err(refused(why)),
            _ => Err(odd()),
        }
    }

    pub async fn handle(
        &mut self,
        kind: u8,
        fill: impl FnOnce(Packet) -> Packet,
    ) -> Result<Vec<u8>> {
        match self.ask(kind, fill).await? {
            Said::Handle(handle) => Ok(handle),
            Said::Status(why) => Err(refused(why)),
            _ => Err(odd()),
        }
    }

    /// What is known about something, or `None` if it is not there.
    pub async fn attrs(&mut self, kind: u8, path: &str) -> Result<Option<Attrs>> {
        match self.ask(kind, |p| p.text(path.as_bytes())).await? {
            Said::Attrs(attrs) => Ok(Some(attrs)),
            Said::Status(2) => Ok(None),
            Said::Status(why) => Err(refused(why)),
            _ => Err(odd()),
        }
    }

    pub async fn close(&mut self, handle: &[u8]) -> Result<()> {
        self.done(asks::CLOSE, |p| p.text(handle)).await
    }
}

/// What a number in a status means.
pub fn refused(why: u32) -> Error {
    match why {
        2 => Error::not_found("it"),
        3 => Error::bad_input("file", "the server does not allow that"),
        6 | 7 => silent(),
        8 => Error::bad_input("file", "the server cannot do that"),
        // It has only this one word for a full disk, a name it does not like, and
        // everything else.
        _ => Error::bad_input("file", "the server could not do it. Is its disk full?"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn does_not_believe_a_length() {
        for bytes in [&[0, 0, 0, 9, 1][..], &[255, 255, 255, 255], &[0, 0]] {
            assert!(Reader(bytes).text().is_err(), "{bytes:?}");
        }
        let mut names = Reader(&[128, 0, 0, 0, 255, 255, 255, 255]);
        assert!(names.attrs().is_err());
    }
}
