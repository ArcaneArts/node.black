//! Files over SSH. The core signs in and opens the channel, this talks on it.
//!
//! A file arrives under another name and takes its place in one step. So nobody
//! over there ever sees half of one, and what was there stays until the end.

pub(crate) mod talk;

use crate::Speaks;
use crate::settings::Place;
use crate::words::{join, part_name, split};
use nbk_driver::{
    Body, Cx, Error, FileThere, Listed, Over, Put, Result, Seen, Server, SignIn, There, Tls,
    async_trait,
};
use std::collections::BTreeMap;
use std::time::Duration;
use talk::{AT_ONCE, Attrs, PIECE, Said, Talk, asks, open, refused};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub type Pool = crate::pool::Pool<Talk>;

/// How much of a folder is read, in names and in bytes of names. The core shows a
/// little less than this, and a list may have no end.
const NAMES: usize = 120_000;
const BYTES: usize = 64 << 20;

pub struct Sftp<'a> {
    pub cx: &'a Cx,
    pub place: &'a Place,
    pub pool: &'a Pool,
    /// How long the server may say nothing.
    pub silence: Duration,
}

fn thing(name: String, attrs: &Attrs) -> There {
    There {
        name,
        file: (!attrs.is_folder()).then(|| FileThere {
            bytes: attrs.bytes,
            changed: Some(i64::from(attrs.written) * 1000),
            version: attrs.version(),
        }),
    }
}

/// Signs in, and says which key the server showed.
async fn sign_in(cx: &Cx, place: &Place, silence: Duration) -> Result<(Talk, String)> {
    let to = Server {
        host: place.host.clone(),
        port: place.port,
        tls: Tls::Always,
    };
    let sign_in = SignIn {
        user: place.user.clone(),
        password: cx.secret("password").await?,
        key: cx.secret("key").await?,
        phrase: cx.secret("phrase").await?,
        known: Some(place.server_key.clone()).filter(|key| !key.is_empty()),
        subsystem: "sftp".into(),
    };
    let (wire, key) = cx.connect_ssh(&to, &sign_in).await?;
    Ok((Talk::begin(wire, silence).await?, key))
}

impl Sftp<'_> {
    pub(crate) fn key(&self) -> String {
        format!(
            "{} {} {}",
            self.cx.node.id,
            self.place.user,
            self.place.is()
        )
    }

    /// Somebody who is signed in. One that waited may have been hung up on, so a
    /// short question finds out.
    pub(crate) async fn talk(&self) -> Result<Talk> {
        while let Some(mut talk) = self.pool.take(&self.key()) {
            if talk.attrs(asks::STAT, ".").await.is_ok() {
                return Ok(talk);
            }
        }
        Ok(sign_in(self.cx, self.place, self.silence).await?.0)
    }

    /// Lets the next one have it, unless something went wrong that may have left it
    /// in the middle of an answer.
    fn give<T>(&self, talk: Talk, how: &Result<T>) {
        let clean = matches!(
            how,
            Ok(_) | Err(Error::NotFound { .. } | Error::Conflict { .. })
        );
        if clean {
            self.pool.give(&self.key(), talk);
        }
    }

    /// Connects the first time, and gives the key of the server.
    pub async fn meet(cx: &Cx, place: &Place, silence: Duration) -> Result<String> {
        let (mut talk, key) = sign_in(cx, place, silence).await?;
        match talk.attrs(asks::STAT, &place.path("")).await? {
            Some(attrs) if attrs.is_folder() => Ok(key),
            Some(_) => Err(Error::bad_input("folder", "is a file on this server")),
            None => Err(Error::bad_input("folder", "is not there on this server")),
        }
    }

    /// What is at a path. A link counts as what it leads to, if that is a file.
    async fn find(&self, talk: &mut Talk, at: &str) -> Result<Option<Attrs>> {
        let path = self.place.path(at);
        let Some(attrs) = talk.attrs(asks::LSTAT, &path).await? else {
            return Ok(None);
        };
        if !attrs.is_link() {
            return Ok(Some(attrs));
        }
        let there = talk.attrs(asks::STAT, &path).await?;
        Ok(there.filter(|there| at.is_empty() || there.is_file()))
    }

    async fn is(&self, talk: &mut Talk, at: &str, what: Seen<'_>) -> Result<bool> {
        let there = self.find(talk, at).await?;
        Ok(there.is_some_and(|attrs| match what {
            Seen::Folder => attrs.is_folder(),
            Seen::File(version) => !attrs.is_folder() && attrs.version() == version,
        }))
    }

    /// What is in a folder, and whether that is all of it.
    async fn list_all(&self, talk: &mut Talk, at: &str) -> Result<(Vec<There>, bool)> {
        let path = self.place.path(at);
        let handle = talk
            .handle(asks::OPENDIR, |p| p.text(path.as_bytes()))
            .await;
        let handle = match handle {
            // Many servers have no word of its own for this.
            Err(Error::BadInput { .. }) if self.is(talk, at, Seen::Folder).await? => handle?,
            Err(Error::BadInput { .. }) => return Err(Error::not_found("the folder")),
            handle => handle?,
        };
        let (mut out, mut links) = (Vec::new(), Vec::new());
        let (mut count, mut bytes, mut whole) = (0, 0, true);
        loop {
            if count > NAMES || bytes > BYTES {
                whole = false;
                break;
            }
            match talk.ask(asks::READDIR, |p| p.text(&handle)).await? {
                Said::Names(names) => {
                    // An answer with nothing in it counts as well.
                    count += names.len().max(1);
                    for (name, attrs) in names {
                        bytes += name.len();
                        // A name that is no text cannot be written back the same way.
                        let Ok(name) = String::from_utf8(name) else {
                            continue;
                        };
                        if name == "." || name == ".." {
                            continue;
                        }
                        if attrs.is_link() {
                            links.push(name);
                        } else if attrs.is_folder() || attrs.is_file() {
                            out.push(thing(name, &attrs));
                        }
                    }
                }
                // The end.
                Said::Status(1) => break,
                Said::Status(why) => return Err(refused(why)),
                _ => return Err(refused(5)),
            }
        }
        talk.close(&handle).await?;
        // A link to a folder could lead back up, and then there would be no end.
        for name in links {
            match self.find(talk, &join(at, &name)).await {
                Ok(Some(attrs)) => out.push(thing(name, &attrs)),
                // One that leads to itself, or to where nobody may look, is no reason
                // not to show the rest.
                Ok(None) | Err(Error::BadInput { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok((out, whole))
    }

    async fn write_all(&self, talk: &mut Talk, put: &Put) -> Result<There> {
        self.fits(talk, put).await?;
        let (folder, name) = split(&put.at);
        let part = self.place.path(&join(folder, &part_name(&put.sha256)));
        // What an earlier try got there. The name says that it is the same file.
        let have = talk.attrs(asks::STAT, &part).await?;
        let have = have.map_or(0, |attrs| attrs.bytes);
        let have = if have > put.bytes {
            0
        } else {
            have / PIECE as u64 * PIECE as u64
        };
        let handle = talk
            .handle(asks::OPEN, |p| {
                let p = p.text(part.as_bytes());
                p.number(open::WRITE | open::CREATE).number(0)
            })
            .await;
        let handle = match handle {
            Err(Error::NotFound { .. }) => return Err(Error::not_found("the folder")),
            handle => handle?,
        };
        let mut from = put.from.open(have).await?.from;
        let (mut at, mut waiting, mut end) = (have, 0, false);
        while !end || waiting > 0 {
            let mut packets = Vec::new();
            while !end && waiting + packets.len() < AT_ONCE {
                let mut piece = Vec::with_capacity(PIECE);
                let read = (&mut from).take(PIECE as u64).read_to_end(&mut piece).await;
                read.map_err(|e| Error::broken(e.to_string()))?;
                end = piece.len() < PIECE;
                if piece.is_empty() {
                    break;
                }
                let (_, packet) = talk.packet(asks::WRITE);
                packets.push(packet.text(&handle).long(at).text(&piece));
                at += piece.len() as u64;
            }
            waiting += packets.len();
            if !packets.is_empty() {
                talk.send(packets).await?;
            }
            if waiting > 0 {
                match talk.hear().await? {
                    (_, Said::Status(0)) => waiting -= 1,
                    (_, Said::Status(why)) => return Err(refused(why)),
                    _ => return Err(refused(5)),
                }
            }
        }
        if talk.flushes {
            let name = b"fsync@openssh.com";
            talk.done(asks::EXTENDED, |p| p.text(name).text(&handle))
                .await?;
        }
        talk.close(&handle).await?;
        let there = talk.attrs(asks::STAT, &part).await?;
        if there.is_none_or(|there| there.bytes != put.bytes) {
            // Somebody else wrote to it, or the disk is full. The next try starts over.
            let _ = talk.done(asks::REMOVE, |p| p.text(part.as_bytes())).await;
            return Err(Error::bad_input(
                "file",
                "it did not arrive whole. Is the disk full?",
            ));
        }
        // As late as possible, since nothing keeps others from writing meanwhile.
        let before = self.fits(talk, put).await?;
        if let Some(mode) = before.and_then(|before| before.mode) {
            // Whoever could open it before still can.
            let all = |p: talk::Packet| p.text(part.as_bytes()).number(4).number(mode & 0o7777);
            let _ = talk.done(asks::SETSTAT, all).await;
        }
        let to = self.place.path(&put.at);
        self.put_in_place(talk, &part, &to, before.is_some())
            .await?;
        let there = talk.attrs(asks::STAT, &to).await?;
        let there = there.ok_or_else(|| Error::unavailable("the server"))?;
        Ok(thing(name.to_owned(), &there))
    }

    /// Whether what is there is what may be written over, and what that is.
    async fn fits(&self, talk: &mut Talk, put: &Put) -> Result<Option<Attrs>> {
        let now = self.find(talk, &put.at).await?;
        let fits = match (&put.over, &now) {
            (Over::Nothing, None) => true,
            (Over::Version(version), Some(now)) => !now.is_folder() && now.version() == *version,
            _ => false,
        };
        match fits {
            true => Ok(now),
            false => Err(Error::conflict("the file")),
        }
    }

    async fn put_in_place(&self, talk: &mut Talk, from: &str, to: &str, over: bool) -> Result<()> {
        if !over {
            return self.rename_new(talk, from, to).await;
        }
        if talk.replaces {
            let name = b"posix-rename@openssh.com";
            let all = |p: talk::Packet| p.text(name).text(from.as_bytes()).text(to.as_bytes());
            return talk.done(asks::EXTENDED, all).await;
        }
        // This server cannot do it in one step.
        talk.done(asks::REMOVE, |p| p.text(to.as_bytes())).await?;
        self.rename_new(talk, from, to).await
    }

    /// Gives something a name that nothing has. The server refuses if that changed.
    async fn rename_new(&self, talk: &mut Talk, from: &str, to: &str) -> Result<()> {
        let all = |p: talk::Packet| p.text(from.as_bytes()).text(to.as_bytes());
        match talk.done(asks::RENAME, all).await {
            Err(Error::BadInput { .. }) if talk.attrs(asks::LSTAT, to).await?.is_some() => {
                Err(Error::conflict("it"))
            }
            done => done,
        }
    }

    /// Reads a file on its own, and passes it on as it comes. When it ends well, the
    /// connection waits for the next question.
    fn passes_on(&self, mut talk: Talk, handle: Vec<u8>, from: u64, bytes: u64) -> Body {
        let (mut to, out) = tokio::io::duplex(PIECE * 8);
        let (pool, key) = (self.pool.clone(), self.key());
        tokio::spawn(async move {
            let passed = async {
                let mut asked = from;
                let mut next = from;
                let mut waiting: BTreeMap<u32, (u64, usize)> = BTreeMap::new();
                // What came before its turn.
                let mut early: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
                while next < bytes {
                    let mut packets = Vec::new();
                    while asked < bytes && waiting.len() < AT_ONCE {
                        let long = (bytes - asked).min(PIECE as u64);
                        let (number, packet) = talk.packet(asks::READ);
                        packets.push(packet.text(&handle).long(asked).number(long as u32));
                        waiting.insert(number, (asked, long as usize));
                        asked += long;
                    }
                    if !packets.is_empty() {
                        talk.send(packets).await?;
                    }
                    let (number, said) = talk.hear().await?;
                    let (at, long) = waiting.remove(&number).ok_or_else(|| refused(5))?;
                    let data = match said {
                        Said::Data(data) if !data.is_empty() && data.len() <= long => data,
                        // It ends sooner than it did a moment ago.
                        Said::Status(1) => return Err(Error::conflict("the file")),
                        Said::Status(why) => return Err(refused(why)),
                        _ => return Err(refused(5)),
                    };
                    if data.len() < long {
                        // The rest is asked for again.
                        let rest = at + data.len() as u64;
                        let left = long - data.len();
                        let (number, packet) = talk.packet(asks::READ);
                        waiting.insert(number, (rest, left));
                        let packet = packet.text(&handle).long(rest).number(left as u32);
                        talk.send(vec![packet]).await?;
                    }
                    early.insert(at, data);
                    while let Some(data) = early.remove(&next) {
                        next += data.len() as u64;
                        // Whoever read it has gone away.
                        let sent = to.write_all(&data).await;
                        sent.map_err(|_| Error::unavailable("whoever asked"))?;
                    }
                }
                talk.close(&handle).await
            };
            if passed.await.is_ok() {
                let _ = to.shutdown().await;
                pool.give(&key, talk);
            }
            // Otherwise it ends too soon, and whoever reads it notices by the length.
        });
        Body {
            bytes: Some(bytes.saturating_sub(from)),
            from: Box::new(crate::http::Whole::new(out, bytes.saturating_sub(from))),
        }
    }
}

#[async_trait]
impl Speaks for Sftp<'_> {
    async fn list(&self, at: &str, next: Option<&str>) -> Result<Listed> {
        if next.is_some() {
            // A list cannot go on where it stopped.
            let why = "there is more in this folder than can be listed";
            return Err(Error::bad_input("file", why));
        }
        let mut talk = self.talk().await?;
        let all = self.list_all(&mut talk, at).await;
        self.give(talk, &all);
        let (things, whole) = all?;
        Ok(Listed {
            things,
            next: (!whole).then(|| "more".into()),
            ..Listed::default()
        })
    }

    async fn look(&self, at: &str) -> Result<Option<There>> {
        let mut talk = self.talk().await?;
        let found = self.find(&mut talk, at).await;
        self.give(talk, &found);
        let name = split(at).1.to_owned();
        Ok(found?
            .filter(|attrs| attrs.is_folder() || attrs.is_file())
            .map(|attrs| thing(name, &attrs)))
    }

    async fn read(&self, at: &str, version: &str, from: u64) -> Result<Body> {
        let mut talk = self.talk().await?;
        let path = self.place.path(at);
        let opened = async {
            let there = self.find(&mut talk, at).await?;
            let there = there.ok_or_else(|| Error::not_found("the file"))?;
            if there.is_folder() || there.version() != version {
                return Err(Error::conflict("the file"));
            }
            let all = |p: talk::Packet| p.text(path.as_bytes()).number(open::READ).number(0);
            Ok((talk.handle(asks::OPEN, all).await?, there.bytes))
        };
        match opened.await {
            Ok((handle, bytes)) => Ok(self.passes_on(talk, handle, from.min(bytes), bytes)),
            Err(e) => {
                let how: Result<()> = Err(e.clone());
                self.give(talk, &how);
                Err(e)
            }
        }
    }

    async fn write(&self, put: Put) -> Result<There> {
        let mut talk = self.talk().await?;
        let written = self.write_all(&mut talk, &put).await;
        self.give(talk, &written);
        written
    }

    async fn make_folder(&self, at: &str) -> Result<()> {
        let mut talk = self.talk().await?;
        let path = self.place.path(at);
        let made = async {
            match self.find(&mut talk, at).await? {
                Some(there) if there.is_folder() => return Ok(()),
                Some(_) => return Err(Error::conflict("the folder")),
                None => {}
            }
            talk.done(asks::MKDIR, |p| p.text(path.as_bytes()).number(0))
                .await
        };
        let made = made.await;
        self.give(talk, &made);
        made
    }

    async fn rename(&self, from: &str, to: &str, what: Seen<'_>) -> Result<()> {
        let mut talk = self.talk().await?;
        let (old, new) = (self.place.path(from), self.place.path(to));
        let renamed = async {
            if !self.is(&mut talk, from, what).await? {
                return Err(Error::not_found("it"));
            }
            // For some servers `Plan` and `plan` are one, and then it is in its own way.
            let only_case = old.to_lowercase() == new.to_lowercase();
            if talk.attrs(asks::LSTAT, &new).await?.is_some() {
                if !only_case {
                    return Err(Error::conflict("it"));
                }
                let replaces = talk.replaces;
                return self.put_in_place(&mut talk, &old, &new, replaces).await;
            }
            self.rename_new(&mut talk, &old, &new).await
        };
        let renamed = renamed.await;
        self.give(talk, &renamed);
        renamed
    }

    async fn remove(&self, at: &str, what: Seen<'_>) -> Result<()> {
        let mut talk = self.talk().await?;
        let path = self.place.path(at);
        let removed = async {
            if self.find(&mut talk, at).await?.is_none() {
                return Ok(());
            }
            if !self.is(&mut talk, at, what).await? {
                return Err(Error::conflict("it"));
            }
            match what {
                Seen::File(_) => talk.done(asks::REMOVE, |p| p.text(path.as_bytes())).await,
                Seen::Folder => {
                    let removed = talk.done(asks::RMDIR, |p| p.text(path.as_bytes())).await;
                    match removed {
                        // There is no word for a folder that is not empty.
                        Err(Error::BadInput { .. })
                            if !self.list_all(&mut talk, at).await?.0.is_empty() =>
                        {
                            Err(Error::conflict("the folder"))
                        }
                        removed => removed,
                    }
                }
            }
        };
        let removed = removed.await;
        self.give(talk, &removed);
        removed
    }
}
