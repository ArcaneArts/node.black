//! A bucket or a folder over SFTP as a place for whole files with names, and nothing
//! else. Backups are kept this way.
//!
//! None of these files is ever changed, so there are no versions here and nothing to
//! compare. What it takes for a file to be there whole or not at all is different for
//! each of the two:
//!
//! - **S3** keeps a key once all of it has arrived, and never a part of it. A line that
//!   breaks leaves nothing.
//! - **SFTP** writes a file bit by bit where everybody sees it. So it is written in
//!   `new/` first, flushed, looked at, and then gets its name in one step.

use crate::http;
use crate::s3::{Call, No, S3};
use crate::settings::{Place, Way};
use crate::sftp::talk::{self, AT_ONCE, PIECE, Said, Talk, asks, open};
use crate::sftp::{self, Sftp};
use crate::words::split;
use nbk_driver::{Cx, Error, Fields, Time, Value};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// Why something was not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// There is no such file.
    Missing,
    /// The server is full.
    Full,
    /// Whoever signed in may not do that.
    NotAllowed,
    /// It did not answer, stopped halfway or is busy. Later it may work.
    Silent,
    /// Anything else, in words. Trying again does not help.
    Says(String),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("it is not there"),
            Self::Full => f.write_str("the server is full"),
            Self::NotAllowed => f.write_str("the server does not allow that"),
            Self::Silent => f.write_str("the server does not answer"),
            Self::Says(why) => f.write_str(why),
        }
    }
}

impl From<Error> for Wrong {
    fn from(e: Error) -> Self {
        match e {
            Error::NotFound { .. } => Self::Missing,
            Error::Unavailable { .. } => Self::Silent,
            Error::BadInput { why, .. } => Self::Says(why),
            e => Self::Says(e.to_string()),
        }
    }
}

type Result<T> = std::result::Result<T, Wrong>;

/// A file that is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// Its name, with the folder.
    pub name: String,
    /// How long it is.
    pub bytes: u64,
    /// When it was written, by the clock of the server. Zero if it does not say.
    pub at: Time,
}

/// Where the files are.
pub struct Flat {
    place: Place,
    pool: sftp::Pool,
    silence: Duration,
    /// Folders that were made or seen since this began.
    folders: Mutex<HashSet<String>>,
}

fn silent(_: impl fmt::Debug) -> Wrong {
    Wrong::Silent
}

impl Flat {
    /// Reads how to get there. Only S3 and SFTP are fit for this.
    pub fn read(settings: &Value) -> nbk_driver::Result<Self> {
        let place = Place::read(settings)?;
        if !matches!(place.way, Way::S3 | Way::Sftp) {
            return Err(Error::bad_input("way", "has to be s3 or sftp"));
        }
        Ok(Self {
            place,
            pool: Default::default(),
            silence: Duration::from_secs(30),
            folders: Mutex::default(),
        })
    }

    /// Waits for longer or shorter until a server says something.
    #[must_use]
    pub fn hurried(self, silence: Duration) -> Self {
        Self { silence, ..self }
    }

    /// Hangs up. Has to be called from within a runtime, because saying goodbye over
    /// SSH takes one.
    pub fn hang_up(&self) {
        self.pool.clear();
    }

    /// The server, and its port.
    pub fn server(&self) -> (&str, u16) {
        (&self.place.host, self.place.port)
    }

    /// Where it is, for people. The same place always has the same one, whichever key
    /// opens it.
    pub fn is(&self) -> String {
        let Place {
            host, port, folder, ..
        } = &self.place;
        let host = match host.contains(':') {
            true => format!("[{host}]"),
            false => host.clone(),
        };
        let at = |usual: u16| match *port == usual {
            true => host.clone(),
            false => format!("{host}:{port}"),
        };
        match (self.place.way, self.place.secure) {
            (Way::S3, true) => format!("s3://{}/{folder}", at(443)),
            (Way::S3, false) => format!("s3+http://{}/{folder}", at(80)),
            _ => {
                // From the top, or from the folder of whoever signs in.
                let folder = match folder.strip_prefix('/') {
                    Some(rest) => rest.to_owned(),
                    None if folder.is_empty() => "~".into(),
                    None => format!("~/{folder}"),
                };
                format!("sftp://{}@{}/{folder}", self.place.user, at(22))
            }
        }
    }

    /// Signs in for the first time. Gives the settings with what was found out: the
    /// region of a bucket, or the key that a server showed.
    pub async fn meet(cx: &Cx, settings: Fields) -> nbk_driver::Result<Fields> {
        let driver = crate::Folders::default();
        let mut settings = settings;
        if Self::read(&Value::Object(settings.clone()))?.place.way == Way::Sftp {
            // The folder may not be there yet. The one above it says as much.
            let folder = settings.remove("folder");
            let mut found = nbk_driver::Elsewhere::meet(&driver, cx, settings).await?;
            found.extend(folder.map(|folder| ("folder".to_owned(), folder)));
            return Ok(found);
        }
        nbk_driver::Elsewhere::meet(&driver, cx, settings).await
    }

    fn s3<'a>(&'a self, cx: &'a Cx) -> Option<S3<'a>> {
        let place = &self.place;
        (place.way == Way::S3).then_some(S3 { cx, place })
    }

    fn sftp<'a>(&'a self, cx: &'a Cx) -> Sftp<'a> {
        Sftp {
            cx,
            place: &self.place,
            pool: &self.pool,
            silence: self.silence,
        }
    }

    /// Makes the folders that have to be there before anything else. A bucket has
    /// none.
    pub async fn make(&self, cx: &Cx, inside: &[&str]) -> Result<()> {
        if self.place.way == Way::S3 {
            return Ok(());
        }
        let sftp = self.sftp(cx);
        let mut talk = sftp.talk().await?;
        let made = async {
            let top = self.place.path("");
            let mut above = String::new();
            for part in top.split('/') {
                above += part;
                if !above.is_empty() && above != "." {
                    make_folder(&mut talk, &above).await?;
                }
                above.push('/');
            }
            for name in inside {
                make_folder(&mut talk, &self.place.path(name)).await?;
            }
            Ok(())
        };
        let made = made.await;
        give(&sftp, talk, &made);
        made
    }

    /// Keeps a file. It is there as a whole when this returns, and if it fails, all
    /// of it is there or nothing. With `new`, one that has this name already stays.
    pub async fn put(&self, cx: &Cx, name: &str, bytes: &[u8], new: bool) -> Result<()> {
        if let Some(s3) = self.s3(cx) {
            return put_key(&s3, &s3.key(name), bytes, new).await;
        }
        let sftp = self.sftp(cx);
        let mut talk = sftp.talk().await?;
        let put = self.put_file(cx, &mut talk, name, bytes).await;
        give(&sftp, talk, &put);
        put
    }

    async fn put_file(&self, cx: &Cx, talk: &mut Talk, name: &str, bytes: &[u8]) -> Result<()> {
        let to = self.place.path(name);
        let folder = split(name).0;
        // The first ones were made when this began. If they are gone, so is the disk
        // they were on, and nobody may begin again beside it.
        if folder.contains('/') && !self.knows(folder) {
            make_folder(talk, &self.place.path(folder)).await?;
            self.folders
                .lock()
                .unwrap_or_else(|broken| broken.into_inner())
                .insert(folder.to_owned());
        }
        let part = self.place.path(&format!("new/{}", cx_id(cx)));
        let written = async {
            write(talk, &part, bytes).await?;
            // Refuses if the name is taken, on every server.
            let all = |p: talk::Packet| p.text(part.as_bytes()).text(to.as_bytes());
            talk.done(asks::RENAME, all).await.map_err(Wrong::from)
        };
        let Err(wrong) = written.await else {
            return Ok(());
        };
        if wrong == Wrong::Silent {
            return Err(wrong);
        }
        // An earlier try whose answer got lost, or somebody who was faster.
        let there = talk.attrs(asks::STAT, &to).await?;
        let _ = talk.done(asks::REMOVE, |p| p.text(part.as_bytes())).await;
        match there {
            Some(there) if there.is_file() => Ok(()),
            _ if wrong == Wrong::Missing => {
                let why = "a folder of the backup is not there any more";
                Err(Wrong::Says(why.into()))
            }
            _ => Err(wrong),
        }
    }

    fn knows(&self, folder: &str) -> bool {
        let known = self.folders.lock();
        known
            .unwrap_or_else(|broken| broken.into_inner())
            .contains(folder)
    }

    /// A part of a file, shorter if that ends before. A line that breaks is an error,
    /// and never a shorter part.
    pub async fn get(&self, cx: &Cx, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        if bytes == 0 {
            return Ok(Vec::new());
        }
        if let Some(s3) = self.s3(cx) {
            return get_key(&s3, &s3.key(name), from, bytes).await;
        }
        let sftp = self.sftp(cx);
        let mut talk = sftp.talk().await?;
        let got = read(&mut talk, &self.place.path(name), from, bytes).await;
        give(&sftp, talk, &got);
        got
    }

    /// Everything in a folder, also further down. Names that are no text are left out.
    pub async fn list(&self, cx: &Cx, folder: &str) -> Result<Vec<Kept>> {
        let Some(s3) = self.s3(cx) else {
            let sftp = self.sftp(cx);
            let mut talk = sftp.talk().await?;
            let listed = self.list_files(&mut talk, folder).await;
            give(&sftp, talk, &listed);
            return listed;
        };
        let (top, inside) = (s3.key(""), s3.key(&format!("{folder}/")));
        let (mut out, mut next) = (Vec::new(), None);
        loop {
            let page = s3.page(&inside, false, next.as_deref(), "1000").await?;
            out.extend(page.keys.into_iter().filter_map(|(key, file)| {
                let name = key.strip_prefix(&top)?;
                (!name.ends_with('/')).then(|| Kept {
                    name: name.to_owned(),
                    bytes: file.bytes,
                    at: file.changed.unwrap_or_default(),
                })
            }));
            // One that says the same again would never end.
            if page.next.is_none() || page.next == next {
                return Ok(out);
            }
            next = page.next;
        }
    }

    /// Asks about many folders at once. There are a few hundred of them, and over a
    /// long line each answer takes a while.
    async fn list_files(&self, talk: &mut Talk, folder: &str) -> Result<Vec<Kept>> {
        enum What {
            Opens(String),
            Reads(String, Vec<u8>),
            Closes,
        }
        let mut out = Vec::new();
        let mut folders = vec![folder.to_owned()];
        let mut waiting: BTreeMap<u32, What> = BTreeMap::new();
        while !folders.is_empty() || !waiting.is_empty() {
            let mut packets = Vec::new();
            while waiting.len() < AT_ONCE
                && let Some(folder) = folders.pop()
            {
                let (number, packet) = talk.packet(asks::OPENDIR);
                packets.push(packet.text(self.place.path(&folder).as_bytes()));
                waiting.insert(number, What::Opens(folder));
            }
            if !packets.is_empty() {
                talk.send(packets).await?;
            }
            let (number, said) = talk.hear().await?;
            let odd = || Wrong::Says("it says something that is not SFTP".into());
            let mut next = Vec::new();
            match (waiting.remove(&number).ok_or_else(odd)?, said) {
                (What::Opens(folder), Said::Handle(handle)) => {
                    let (number, packet) = talk.packet(asks::READDIR);
                    next.push(packet.text(&handle));
                    waiting.insert(number, What::Reads(folder, handle));
                }
                (What::Reads(folder, handle), Said::Names(names)) => {
                    for (name, attrs) in names {
                        let Ok(name) = String::from_utf8(name) else {
                            continue;
                        };
                        if name == "." || name == ".." || attrs.is_link() {
                            continue;
                        }
                        let name = format!("{folder}/{name}");
                        if attrs.is_folder() {
                            folders.push(name);
                        } else if attrs.is_file() {
                            let at = Time::from(attrs.written) * 1000;
                            let bytes = attrs.bytes;
                            out.push(Kept { name, bytes, at });
                        }
                    }
                    let (number, packet) = talk.packet(asks::READDIR);
                    next.push(packet.text(&handle));
                    waiting.insert(number, What::Reads(folder, handle));
                }
                // The end of a folder.
                (What::Reads(_, handle), Said::Status(1)) => {
                    let (number, packet) = talk.packet(asks::CLOSE);
                    next.push(packet.text(&handle));
                    waiting.insert(number, What::Closes);
                }
                (What::Closes, Said::Status(_)) => {}
                (_, Said::Status(why)) => return Err(refused(why)),
                _ => return Err(odd()),
            }
            if !next.is_empty() {
                talk.send(next).await?;
            }
        }
        Ok(out)
    }

    /// Removes a file. It is no mistake if it is gone already.
    pub async fn remove(&self, cx: &Cx, name: &str) -> Result<()> {
        if let Some(s3) = self.s3(cx) {
            let key = s3.key(name);
            let answer = s3.send(Call::new("DELETE", &key)).await?;
            return match answer.status {
                404 => Ok(()),
                status if status < 300 => Ok(()),
                _ => Err(said(&No::read(answer).await?)),
            };
        }
        let sftp = self.sftp(cx);
        let mut talk = sftp.talk().await?;
        let path = self.place.path(name);
        let removed = match talk.ask(asks::REMOVE, |p| p.text(path.as_bytes())).await {
            // It was not there.
            Ok(Said::Status(0 | 2)) => Ok(()),
            Ok(Said::Status(why)) => Err(refused(why)),
            Ok(_) => Err(Wrong::Silent),
            Err(e) => Err(e.into()),
        };
        give(&sftp, talk, &removed);
        removed
    }
}

/// Letters that nobody else has, for a file on its way.
fn cx_id(cx: &Cx) -> String {
    cx.new_id()
}

/// Lets the next question have the connection, unless it may be in the middle of an
/// answer.
fn give<T>(sftp: &Sftp<'_>, talk: Talk, how: &Result<T>) {
    if matches!(how, Ok(_) | Err(Wrong::Missing)) {
        sftp.pool.give(&sftp.key(), talk);
    }
}

/// What an answer of S3 means here.
fn said(no: &No) -> Wrong {
    match (&*no.code, no.status) {
        ("NoSuchKey", _) => Wrong::Missing,
        (
            "QuotaExceeded"
            | "InsufficientStorage"
            | "XMinioStorageFull"
            | "StorageFull"
            | "StorageQuotaExceeded",
            _,
        )
        | (_, 507) => Wrong::Full,
        ("AccessDenied" | "AllAccessDisabled" | "MethodNotAllowed", _) => Wrong::NotAllowed,
        ("InvalidObjectState", _) => Wrong::Says(
            "the bucket has moved this to an archive, where it cannot be read at once".into(),
        ),
        _ => match no.error() {
            // A code that nobody has words for.
            Error::NotFound { .. } if no.code.is_empty() => Wrong::Missing,
            e => e.into(),
        },
    }
}

async fn put_key(s3: &S3<'_>, key: &str, bytes: &[u8], new: bool) -> Result<()> {
    for guarded in [new, false] {
        // The hash of all of it is signed, so the server notices what changed on the way.
        let mut call = Call::new("PUT", key).body(bytes.to_vec());
        if guarded {
            call = call.header("if-none-match", "*");
        }
        let answer = s3.send(call).await?;
        if answer.status < 300 {
            return Ok(());
        }
        let why = No::read(answer).await?;
        match why.error() {
            Error::Conflict { .. } if guarded => return Ok(()),
            // Not every server knows conditions. Look, and then write.
            _ if guarded && why.is_unknown() => {
                if s3.head(key).await?.is_some() {
                    return Ok(());
                }
            }
            _ => return Err(said(&why)),
        }
    }
    Err(Wrong::Silent)
}

async fn get_key(s3: &S3<'_>, key: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
    let last = from + bytes as u64 - 1;
    let call = Call::new("GET", key).header("range", format!("bytes={from}-{last}"));
    let answer = s3.send(call).await?;
    match answer.status {
        200 | 206 => {}
        // It ends before that.
        416 => return Ok(Vec::new()),
        _ => return Err(said(&No::read(answer).await?)),
    }
    // How much there is from here on, as the server says before it sends it.
    let long = match answer.status {
        206 => {
            let range = answer.header("content-range").unwrap_or_default();
            let ends = range.strip_prefix("bytes ").and_then(|r| {
                let (first, rest) = r.split_once('-')?;
                let end = rest.split('/').next()?.parse::<u64>().ok()?;
                Some((first.parse::<u64>().ok()?, end))
            });
            let (first, end) = ends.ok_or(Wrong::Silent)?;
            if first != from || end < first {
                return Err(Wrong::Silent);
            }
            Some(end + 1 - first)
        }
        // It sent all of it.
        _ => answer.body.bytes.map(|all| all.saturating_sub(from)),
    };
    let body = http::from_there(answer, from).await?;
    let mut out = Vec::with_capacity(bytes.min(16 << 20));
    let read = body.from.take(bytes as u64).read_to_end(&mut out).await;
    read.map_err(silent)?;
    match long {
        Some(long) if (out.len() as u64) < long.min(bytes as u64) => Err(Wrong::Silent),
        _ => Ok(out),
    }
}

fn refused(why: u32) -> Wrong {
    match why {
        2 => Wrong::Missing,
        3 => Wrong::NotAllowed,
        why => talk::refused(why).into(),
    }
}

async fn make_folder(talk: &mut Talk, path: &str) -> Result<()> {
    if let Some(there) = talk.attrs(asks::STAT, path).await? {
        return match there.is_folder() {
            true => Ok(()),
            false => Err(Wrong::Says(format!("{path} is a file on this server"))),
        };
    }
    let made = talk
        .ask(asks::MKDIR, |p| p.text(path.as_bytes()).number(0))
        .await?;
    match made {
        Said::Status(0) => Ok(()),
        // Somebody else was faster.
        _ if talk.attrs(asks::STAT, path).await?.is_some() => Ok(()),
        Said::Status(2) => Err(Wrong::Says(format!(
            "the folder that {path} should be in is not there"
        ))),
        Said::Status(why) => Err(refused(why)),
        _ => Err(Wrong::Silent),
    }
}

/// Writes a file, makes sure that it is on the disk over there, and looks at it.
async fn write(talk: &mut Talk, path: &str, bytes: &[u8]) -> Result<()> {
    let opened = talk
        .ask(asks::OPEN, |p| {
            let p = p.text(path.as_bytes());
            p.number(open::WRITE | open::CREATE).number(0)
        })
        .await?;
    let handle = match opened {
        Said::Handle(handle) => handle,
        Said::Status(why) => return Err(refused(why)),
        _ => return Err(Wrong::Silent),
    };
    let mut pieces = bytes.chunks(PIECE).enumerate();
    let (mut waiting, mut end, mut wrong) = (0, false, None);
    while !end || waiting > 0 {
        let mut packets = Vec::new();
        while !end && waiting + packets.len() < AT_ONCE {
            let Some((n, piece)) = pieces.next().filter(|_| wrong.is_none()) else {
                end = true;
                break;
            };
            let (_, packet) = talk.packet(asks::WRITE);
            packets.push(packet.text(&handle).long((n * PIECE) as u64).text(piece));
        }
        waiting += packets.len();
        if !packets.is_empty() {
            talk.send(packets).await?;
        }
        if waiting > 0 {
            match talk.hear().await? {
                (_, Said::Status(0)) => {}
                // The answers to the rest still come.
                (_, Said::Status(why)) => wrong = wrong.or(Some(refused(why))),
                _ => return Err(Wrong::Silent),
            }
            waiting -= 1;
        }
    }
    if wrong.is_none() && talk.flushes {
        let name = b"fsync@openssh.com";
        let flushed = talk.done(asks::EXTENDED, |p| p.text(name).text(&handle));
        wrong = flushed.await.err().map(Wrong::from);
    }
    // A disk that is full may only say so here.
    let closed = talk.close(&handle).await.map_err(Wrong::from);
    if let Some(wrong) = wrong {
        return Err(wrong);
    }
    closed?;
    let there = talk.attrs(asks::STAT, path).await?;
    match there.is_some_and(|there| there.bytes == bytes.len() as u64) {
        true => Ok(()),
        false => Err(Wrong::Full),
    }
}

/// Reads a part of a file, with many questions on their way at once.
async fn read(talk: &mut Talk, path: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
    let opened = talk
        .ask(asks::OPEN, |p| {
            p.text(path.as_bytes()).number(open::READ).number(0)
        })
        .await?;
    let handle = match opened {
        Said::Handle(handle) => handle,
        Said::Status(why) => return Err(refused(why)),
        _ => return Err(Wrong::Silent),
    };
    // Where it ends, so that nobody asks for what is behind that.
    let long = match talk.ask(asks::FSTAT, |p| p.text(&handle)).await? {
        Said::Attrs(there) => there.bytes.saturating_sub(from).min(bytes as u64) as usize,
        Said::Status(why) => return Err(refused(why)),
        _ => return Err(Wrong::Silent),
    };
    let mut out = vec![0; long];
    let mut left: Vec<(usize, usize)> = (0..long)
        .step_by(PIECE)
        .map(|at| (at, PIECE.min(long - at)))
        .rev()
        .collect();
    let mut waiting: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    while !left.is_empty() || !waiting.is_empty() {
        let mut packets = Vec::new();
        while waiting.len() < AT_ONCE
            && let Some((at, many)) = left.pop()
        {
            let (number, packet) = talk.packet(asks::READ);
            let packet = packet.text(&handle).long(from + at as u64);
            packets.push(packet.number(many as u32));
            waiting.insert(number, (at, many));
        }
        if !packets.is_empty() {
            talk.send(packets).await?;
        }
        let (number, said) = talk.hear().await?;
        let (at, many) = waiting.remove(&number).ok_or(Wrong::Silent)?;
        match said {
            Said::Data(data) if !data.is_empty() && data.len() <= many => {
                out[at..at + data.len()].copy_from_slice(&data);
                if data.len() < many {
                    left.push((at + data.len(), many - data.len()));
                }
            }
            Said::Status(why) if why != 1 => return Err(refused(why)),
            // It says that it ends here, and said something else a moment ago.
            _ => return Err(Wrong::Silent),
        }
    }
    talk.close(&handle).await?;
    Ok(out)
}
