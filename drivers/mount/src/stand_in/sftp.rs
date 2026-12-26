//! Files over SSH.

use super::disk::{Disk, Inside, No, Thing, tidy};
use super::{PASSWORD, Running, USER};
use russh::keys::{Algorithm, PrivateKey, key::safe_rng};
use russh::server::{Auth, ChannelOpenHandle, Config, Handler, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

/// Starts a server with this disk, and says which key it shows. Somebody with this
/// private key may come in as well.
pub async fn sftp(disk: Disk, theirs: Option<&str>) -> io::Result<(Running, String)> {
    sftp_at(disk, theirs, 0).await
}

/// The same on a port of one's own, to stand in for another one.
pub async fn sftp_at(disk: Disk, theirs: Option<&str>, port: u16) -> io::Result<(Running, String)> {
    let key = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519);
    let key = key.map_err(io::Error::other)?;
    let print = key.public_key().fingerprint(Default::default()).to_string();
    let theirs = theirs.map(|text| russh::keys::decode_secret_key(text, None));
    let theirs = theirs.transpose().map_err(io::Error::other)?.map(Arc::new);
    let methods = [MethodKind::Password, MethodKind::PublicKey];
    let config = Arc::new(Config {
        methods: MethodSet::from(&methods[..]),
        auth_rejection_time: Duration::from_millis(1),
        auth_rejection_time_initial: Some(Duration::ZERO),
        keys: vec![key],
        ..Config::default()
    });
    let running = Running::start_at(port, move |stream| {
        let visit = Visit {
            disk: disk.clone(),
            theirs: theirs.clone(),
            heard: Vec::new(),
            open: HashMap::new(),
            count: 0,
        };
        let config = config.clone();
        async move {
            // It talks in a task of its own, which ends when this line is gone.
            let (mut ours, its) = tokio::io::duplex(256 * 1024);
            let mut stream = stream;
            let talk = async {
                if let Ok(talk) = russh::server::run_stream(config, its, visit).await {
                    let _ = talk.await;
                }
            };
            let carry = tokio::io::copy_bidirectional(&mut stream, &mut ours);
            let _ = tokio::join!(talk, carry);
        }
    });
    Ok((running.await?, print))
}

/// A private key, for tests that come in with one.
pub fn new_key() -> io::Result<String> {
    let key = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).map_err(io::Error::other)?;
    let text = key.to_openssh(russh::keys::ssh_key::LineEnding::LF);
    Ok(text.map_err(io::Error::other)?.to_string())
}

enum Opened {
    File(String),
    Folder(Vec<(String, Thing)>),
}

/// One connection.
struct Visit {
    disk: Disk,
    theirs: Option<Arc<PrivateKey>>,
    /// What came in and is not a whole question yet.
    heard: Vec<u8>,
    open: HashMap<Vec<u8>, Opened>,
    count: u32,
}

/// An answer as it grows.
struct Says(Vec<u8>);

impl Says {
    fn new(kind: u8, number: u32) -> Self {
        Self(vec![kind]).number(number)
    }
    fn number(mut self, number: u32) -> Self {
        self.0.extend(number.to_be_bytes());
        self
    }
    fn text(mut self, bytes: &[u8]) -> Self {
        self.0.extend((bytes.len() as u32).to_be_bytes());
        self.0.extend(bytes);
        self
    }
    fn status(number: u32, code: u32) -> Self {
        Self::new(101, number).number(code).text(b"No").text(b"en")
    }
    fn attrs(self, thing: &Thing) -> Self {
        let kind = match (&thing.bytes, thing.mode) {
            (_, mode) if mode > 0o7777 => 0,
            (Some(_), _) => 0o100_000,
            (None, _) => 0o040_000,
        };
        let bytes = thing.bytes.as_ref().map_or(0, Vec::len) as u64;
        // The size, who it belongs to, the mode, and the times.
        let mut out = self.number(0b1111);
        out.0.extend(bytes.to_be_bytes());
        out.number(501)
            .number(20)
            .number(kind | thing.mode)
            .number(0)
            .number(thing.written)
    }
}

/// Reads a question. One that makes no sense is a mistake of ours, so it fails.
struct Reads<'a>(&'a [u8]);

impl<'a> Reads<'a> {
    fn take(&mut self, many: usize) -> &'a [u8] {
        let (some, rest) = self.0.split_at(many);
        self.0 = rest;
        some
    }
    fn number(&mut self) -> u32 {
        self.take(4)
            .iter()
            .fold(0, |all, byte| all << 8 | u32::from(*byte))
    }
    fn long(&mut self) -> usize {
        (self.number() as usize) << 32 | self.number() as usize
    }
    fn bytes(&mut self) -> &'a [u8] {
        let long = self.number() as usize;
        self.take(long)
    }
    fn path(&mut self) -> String {
        tidy(&String::from_utf8_lossy(self.bytes()))
    }
}

fn why(how: Result<(), No>) -> u32 {
    match how {
        Ok(()) => 0,
        Err(No::Missing) => 2,
        Err(No::There | No::NotEmpty) => 4,
    }
}

impl Inside {
    /// The path itself, or where it leads if it is a link.
    fn leads_to(&self, path: &str) -> String {
        match self.mode(path) > 0o7777 {
            true => tidy(&String::from_utf8_lossy(self.piece(path, 0, 4096))),
            false => path.to_owned(),
        }
    }

    fn follow(&self, path: &str) -> Option<Thing> {
        self.get(&self.leads_to(path))
    }
}

impl Visit {
    fn opened(&mut self, number: u32, what: Opened) -> Says {
        self.count += 1;
        let handle = format!("handle {}", self.count).into_bytes();
        let says = Says::new(102, number).text(&handle);
        self.open.insert(handle, what);
        says
    }

    /// One answer, or `None` to hang up.
    fn answer(&mut self, question: &[u8]) -> Option<Says> {
        let mut all = Reads(question);
        let kind = all.take(1)[0];
        let number = all.number();
        let shared = self.disk.clone();
        let mut disk = shared.now();
        let is_old = disk.is_old;
        let about = |thing: Option<Thing>| match thing {
            Some(thing) => Says::new(105, number).attrs(&thing),
            None => Says::status(number, 2),
        };
        Some(match kind {
            // The number is the version here.
            1 => {
                let says = Says::new(2, 3);
                match is_old {
                    true => says,
                    false => {
                        let says = says.text(b"posix-rename@openssh.com").text(b"1");
                        says.text(b"fsync@openssh.com").text(b"1")
                    }
                }
            }
            3 => {
                let (path, how) = (all.path(), all.number());
                match disk.follow(&path) {
                    Some(it) if it.bytes.is_none() => Says::status(number, 4),
                    None if how & 8 == 0 => Says::status(number, 2),
                    None => match disk.write(&path, vec![]) {
                        Ok(()) => self.opened(number, Opened::File(path)),
                        no => Says::status(number, why(no)),
                    },
                    Some(_) => self.opened(number, Opened::File(path)),
                }
            }
            4 => {
                let was = self.open.remove(all.bytes());
                Says::status(number, if was.is_some() { 0 } else { 4 })
            }
            5 => {
                let Some(Opened::File(path)) = self.open.get(all.bytes()) else {
                    return Some(Says::status(number, 4));
                };
                let (from, long) = (all.long(), all.number() as usize);
                // Some send less than was asked for.
                let long = if is_old { long.min(20_000) } else { long };
                let some = disk.piece(&disk.leads_to(path), from, long).to_vec();
                if some.is_empty() {
                    return Some(Says::status(number, 1));
                }
                if disk.breaks(some.len()) {
                    return None;
                }
                Says::new(103, number).text(&some)
            }
            6 => {
                let Some(Opened::File(path)) = self.open.get(all.bytes()) else {
                    return Some(Says::status(number, 4));
                };
                let (at, bytes) = (all.long(), all.bytes());
                if disk
                    .room
                    .is_some_and(|room| disk.size() + bytes.len() > room)
                {
                    return Some(Says::status(number, 4));
                }
                let written = disk.write_at(path, at, bytes);
                if disk.breaks(bytes.len()) {
                    return None;
                }
                Says::status(number, why(written))
            }
            7 => about(disk.get(&all.path())),
            8 => match self.open.get(all.bytes()) {
                Some(Opened::File(path)) => about(disk.follow(path)),
                _ => Says::status(number, 4),
            },
            17 => {
                let path = all.path();
                // One that leads to itself is no answer at all.
                match disk.mode(&path) > 0o7777 && disk.leads_to(&path) == path {
                    true => Says::status(number, 4),
                    false => about(disk.follow(&path)),
                }
            }
            9 => {
                let (path, has, mode) = (all.path(), all.number(), all.number());
                assert_eq!(has, 4, "only the mode is ever changed");
                Says::status(number, why(disk.change(&path, |it| it.mode = mode)))
            }
            11 => match disk.list(&all.path()) {
                Ok(names) => self.opened(number, Opened::Folder(names)),
                Err(no) => Says::status(number, why(Err(no))),
            },
            12 => {
                let Some(Opened::Folder(names)) = self.open.get_mut(all.bytes()) else {
                    return Some(Says::status(number, 4));
                };
                if disk.endless {
                    disk.listed += 100;
                    let from = disk.listed;
                    let says = Says::new(104, number).number(100);
                    let file = Thing {
                        bytes: Some(vec![]),
                        written: 1,
                        mode: 0o644,
                    };
                    return Some((from..from + 100).fold(says, |says, n| {
                        let name = format!("{n} {}", "x".repeat(200));
                        says.text(name.as_bytes()).text(b"-").attrs(&file)
                    }));
                }
                if names.is_empty() {
                    return Some(Says::status(number, 1));
                }
                let page: Vec<_> = names.drain(..names.len().min(100)).collect();
                let says = Says::new(104, number).number(page.len() as u32);
                page.iter().fold(says, |says, (name, thing)| {
                    says.text(name.as_bytes())
                        .text(b"-rw-r--r-- 1 sam")
                        .attrs(thing)
                })
            }
            13 => {
                let path = all.path();
                match disk.get(&path) {
                    Some(it) if it.bytes.is_none() => Says::status(number, 4),
                    _ => Says::status(number, why(disk.remove(&path))),
                }
            }
            14 => Says::status(number, why(disk.make_folder(&all.path()))),
            15 => Says::status(number, why(disk.remove(&all.path()))),
            18 => {
                let (from, to) = (all.path(), all.path());
                Says::status(number, why(disk.rename(&from, &to, false)))
            }
            200 => match all.bytes() {
                b"posix-rename@openssh.com" if !is_old => {
                    let (from, to) = (all.path(), all.path());
                    Says::status(number, why(disk.rename(&from, &to, true)))
                }
                b"fsync@openssh.com" if !is_old => Says::status(number, 0),
                _ => Says::status(number, 8),
            },
            _ => Says::status(number, 8),
        })
    }
}

impl Handler for Visit {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        let fits = (user, password) == (USER, PASSWORD);
        self.disk.now().entered += usize::from(fits);
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let known = self.theirs.as_ref();
        let fits = user == USER
            && known.is_some_and(|k| k.public_key().key_data() == key.public_key.key_data());
        self.disk.now().entered += usize::from(fits);
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match name {
            "sftp" => session.channel_success(channel),
            _ => session.channel_failure(channel),
        }
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.heard.extend_from_slice(data);
        while let Some((long, _)) = self.heard.split_first_chunk::<4>() {
            let end = 4 + u32::from_be_bytes(*long) as usize;
            if self.heard.len() < end {
                break;
            }
            let question: Vec<u8> = self.heard.drain(..end).skip(4).collect();
            let Some(Says(says)) = self.answer(&question) else {
                return Err(russh::Error::Disconnect);
            };
            let mut out = (says.len() as u32).to_be_bytes().to_vec();
            out.extend(says);
            session.data(channel, out)?;
        }
        Ok(())
    }
}
