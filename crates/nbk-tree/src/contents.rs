//! Bytes on their way in and out.

use crate::acting::{From, Vetted};
use crate::drivers::{WROTE, Work};
use crate::find::Found;
use crate::people::Me;
use crate::{Inner, hold};
use nbk_core::*;
use nbk_driver::{Activity, Blob, Change, Fields, File, Outcome, Stream, SyncWay};
use nbk_store::{Base, By, Held};
use std::collections::HashMap;
use std::io::{self, Cursor, Read};
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll};
use std::time::Duration;

/// Between what was opened and how, in the access log. No ref has one in it.
pub(crate) const HOW: char = '\u{1f}';
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
use tokio::runtime::Handle;

/// Blobs that somebody uploaded and that nothing mentions yet. Only whoever
/// uploaded one can use it, so knowing the hash of a file is not enough to get
/// at it.
#[derive(Default)]
pub(crate) struct Uploads(Mutex<HashMap<(String, String), (Held, Time)>>);

/// How long an upload waits to be used.
const WAITS: Time = 24 * 60 * 60 * 1000;

/// The largest file that somebody without an account can send, in bytes.
pub(crate) const FROM_STRANGERS: u64 = 25 * 1024 * 1024;

/// The most that is sent as text inside an answer.
const LONGEST_TEXT: u64 = 1024 * 1024;

impl Uploads {
    fn add(&self, me: &Me, held: Held, now: Time) {
        let mut all = hold(&self.0);
        all.retain(|_, (_, since)| now - *since < WAITS);
        all.insert((me.holder(), held.blob().id.clone()), (held, now));
    }

    pub fn find(&self, me: &Me, blob: &str) -> Result<Held> {
        let all = hold(&self.0);
        let found = all.get(&(me.holder(), blob.to_owned()));
        let missing = || Error::bad_input("blob", "upload it first");
        Ok(found.ok_or_else(missing)?.0.clone())
    }
}

impl Inner {
    /// The contents somebody sent, in one of three ways.
    pub fn contents(
        &self,
        me: &Me,
        text: Option<String>,
        blob: Option<&str>,
        bytes: Option<Bytes>,
    ) -> Result<Option<Held>> {
        let given = [text.is_some(), blob.is_some(), bytes.is_some()];
        if given.iter().filter(|given| **given).count() > 1 {
            let why = "send bytes, text or a blob, and not several of them";
            return Err(Error::bad_input("text", why));
        }
        if let Some(blob) = blob {
            return self.uploads.find(me, blob).map(Some);
        }
        let mut from: Bytes = match (text, bytes) {
            (Some(text), _) => Box::new(Cursor::new(text.into_bytes())),
            (None, Some(bytes)) => bytes,
            (None, None) => return Ok(None),
        };
        self.keep_bytes("contents", &mut from).map(Some)
    }

    /// An older version of this very node, to write it again. Whoever may write
    /// here can read it already. Anything else has to be uploaded, or knowing a
    /// hash would be enough to get at it.
    fn older(&self, me: &Me, at: &Found, blob: &str, work: &Work) -> Result<Option<Held>> {
        if at.part.is_some() || at.entry.bytes.is_none() {
            return Ok(None);
        }
        let mut all = self.versions_for(me, at)?.into_iter();
        let Some(version) = all.find(|version| version.blob.id == blob) else {
            return Ok(None);
        };
        let mut bytes = self.bytes_of(&at.place.id, &version.blob, 0, work)?;
        self.keep_bytes("contents", &mut bytes).map(Some)
    }

    fn keep_bytes(&self, label: &str, from: &mut Bytes) -> Result<Held> {
        let held = self.storage.put_blob(label, from);
        held.map_err(|e| self.wrong(e))
    }

    pub fn upload(&self, me: &Me, ask: op::Upload, bytes: Option<Bytes>) -> Result<Blob> {
        let missing = || Error::bad_input("bytes", "send the bytes to keep");
        let mut bytes = bytes.ok_or_else(missing)?;
        let mut label = ask.label.unwrap_or_else(|| "attachments".into());
        if me.is_link() {
            bytes = Box::new(bytes.take(FROM_STRANGERS + 1));
            label = "attachments".into();
        }
        let held = self.keep_bytes(&label, &mut bytes)?;
        let blob = held.blob().clone();
        if me.is_link() && blob.bytes > FROM_STRANGERS {
            return Err(Error::bad_input("bytes", "can be 25 MB at most"));
        }
        self.uploads.add(me, held, (self.clock)());
        Ok(blob)
    }

    pub fn write(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::Write,
        bytes: Option<Bytes>,
        work: &Work,
    ) -> Result<Entry> {
        let old = match &ask.blob {
            Some(blob) if ask.text.is_none() && bytes.is_none() => {
                self.older(me, at, blob, work)?
            }
            _ => None,
        };
        let held = match old {
            Some(old) => Some(old),
            None => self.contents(me, ask.text, ask.blob.as_deref(), bytes)?,
        };
        let missing = || Error::bad_input("text", "send bytes, text or a blob");
        let held = held.ok_or_else(missing)?;
        let known = self.drivers.get(&at.entry.kind)?;
        let base = ask.base.map(Base::Touched);
        match &at.part {
            None if known.kind.sync == SyncWay::File && !known.kind.holds_nodes => {
                self.change(me, by, &at.place.id, base, work, |_, _, eyes, cx| {
                    eyes.hold(held.clone());
                    let outcome = Outcome {
                        changes: vec![Change::Contents(held.blob().clone())],
                        activity: vec![Activity {
                            id: WROTE.into(),
                            by: None,
                            values: Fields::new(),
                        }],
                        ..Outcome::default()
                    };
                    self.vet(cx, eyes, known, &known.kind, outcome, From::Driver, work)
                })?;
            }
            None => {
                let what = format!("contents in a {}", known.kind.name);
                return Err(Error::unsupported(what));
            }
            Some(Part::Path(_)) => return Err(Error::unsupported("writing here")),
            Some(Part::Record { kind, id }) => {
                let blob = self.storage.read_blob(&held.blob().id);
                let mut bytes = Vec::new();
                let read = blob.map_err(|e| self.wrong(e))?.read_to_end(&mut bytes);
                read.map_err(|e| Error::bad_input("contents", e.to_string()))?;
                self.change(
                    me,
                    by,
                    &at.place.id,
                    base,
                    work,
                    |_, now, eyes, cx| -> Result<Vetted> {
                        let shape = self.kind_of(&now.place, &now.entry)?;
                        let existing = eyes.one(kind, id)?.1;
                        let missing = || Error::not_found(format!("{kind} {id}"));
                        let existing = existing.ok_or_else(missing)?;
                        let ending = shape.record(kind).and_then(|def| def.file.clone());
                        let file = File {
                            name: format!("{id}.{}", ending.unwrap_or_default()),
                            bytes: bytes.clone(),
                        };
                        let import = known.driver.import(cx, &file, Some(&existing));
                        let outcome = work.ask(self.patience, &shape.name, import)?;
                        self.vet(cx, eyes, known, &shape, outcome, From::Driver, work)
                    },
                )?;
            }
        }
        self.entry_now(me, &at.place.id)
    }

    /// The picture that a node looks like.
    fn picture(
        &self,
        me: &Me,
        at: &Found,
        blob: &str,
        ask: &op::Read,
    ) -> Result<(Contents, Bytes)> {
        let (name, found) = self.blob_in(me, at, blob, ask.rev)?;
        let from = ask.from.unwrap_or(0);
        let bytes = self.blob(blob, from.min(found.bytes))?;
        let mut contents = of(name, None);
        contents.bytes = Some(found.bytes);
        contents.blob = Some(found);
        let bytes = part(&mut contents, bytes, ask, true)?;
        Ok((contents, bytes))
    }

    /// Opens something to read it.
    pub fn read(
        &self,
        me: &Me,
        at: &Found,
        ask: &op::Read,
        work: &Work,
    ) -> Result<(Contents, Bytes)> {
        // What stands in front of a name in every list is not what is in it. So nobody has
        // opened anything, and a link has one without a driver.
        let user = at.place.bag.user.as_ref();
        let user = user.and_then(|user| user.picture.as_ref());
        let looks = [at.place.look.picture.as_ref(), user];
        if let Some(blob) = &ask.blob
            && at.part.is_none()
            && looks.contains(&Some(blob))
        {
            return self.picture(me, at, blob, ask);
        }
        let known = self.drivers.get(&at.entry.kind)?;
        let name = at.entry.name.clone();
        if let Some(format) = ask.r#as.as_deref() {
            let format = crate::formats::ending(format)?;
            // It may be in this format already.
            let is_it = match &at.part {
                None => crate::formats::is_in(&name, &format),
                Some(Part::Path(path)) => crate::formats::is_in(path, &format),
                Some(Part::Record { .. }) => false,
            };
            if !is_it {
                let (mut contents, bytes) = self.read_as(me, at, &format, ask, work)?;
                self.was_opened(me, &at.place.id, at.part.as_ref());
                let bytes = part(&mut contents, bytes, ask, false)?;
                return Ok((contents, bytes));
            }
        }
        // Storage can start in the middle. Everything else is read from the
        // start, up to there.
        let from = ask.from.unwrap_or(0);
        let mut started = false;
        let (mut contents, bytes): (Contents, Bytes) = match (&at.part, &ask.blob) {
            (_, Some(blob)) => {
                let (name, found) = self.blob_in(me, at, blob, ask.rev)?;
                started = true;
                let bytes = self.blob(blob, from.min(found.bytes))?;
                let mut contents = of(name, None);
                contents.bytes = Some(found.bytes);
                contents.blob = Some(found);
                (contents, bytes)
            }
            (None, None) if known.kind.sync == SyncWay::File && !at.place.holds_nodes => {
                started = true;
                self.version(me, at, name, ask.rev, from, work)?
            }
            (Some(Part::Record { kind, id }), None) => {
                let (rev, record) = self.record_at(me, at, kind, id, ask.rev)?;
                let cx = self.cx(me, at)?;
                let export = known.driver.export(&cx, &record);
                let file = work.ask(self.patience, &known.kind.name, export)?;
                let mut contents = of(file.name, Some(rev));
                contents.bytes = Some(file.bytes.len() as u64);
                (contents, Box::new(Cursor::new(file.bytes)))
            }
            (part, None) => {
                let path = match part {
                    Some(Part::Path(path)) => path,
                    _ => return Err(Error::unsupported(format!("reading a {}", known.kind.name))),
                };
                let cx = self.cx(me, at)?;
                let body = match from {
                    0 => work.ask(
                        self.patience,
                        &known.kind.name,
                        known.driver.read(&cx, path),
                    )?,
                    from => {
                        started = true;
                        let read = known.driver.read_from(&cx, path, from);
                        work.ask(self.patience, &known.kind.name, read)?
                    }
                };
                let name = path.rsplit('/').next().unwrap_or_default();
                let mut contents = of(name.to_owned(), None);
                contents.bytes = body.bytes;
                let from = Slowly {
                    from: body.from,
                    patience: self.patience,
                    runtime: Handle::current(),
                };
                (contents, Box::new(from))
            }
        };
        self.looked_at(me, at, &known.kind);
        if me.is_link() {
            contents.rev = None;
        }
        let bytes = part(&mut contents, bytes, ask, started)?;
        Ok((contents, bytes))
    }

    /// Writes down for the access log that somebody read many things in a node at
    /// once, such as a week of events or everything that was said. It says nothing
    /// about what they like to open, because apps ask for this all the time.
    pub fn was_read(&self, me: &Me, at: &Found) {
        self.storage.opened(nbk_store::Opened {
            node: at.place.id.to_string(),
            item: None,
            by: me.by(None),
        });
    }

    /// Writes down what an action showed somebody, before they get it. It is on disk
    /// when this returns.
    pub fn was_shown(&self, me: &Me, at: &Found, all: &[nbk_driver::Opened]) -> Result<()> {
        let node = &at.place.id;
        for one in all {
            let of = one.about.as_deref().unwrap_or_default();
            self.storage.opened(nbk_store::Opened {
                node: node.to_string(),
                item: Some(format!("{}{of}{HOW}{}", Ref::from(node.clone()), one.id)),
                by: me.by(None),
            });
        }
        self.storage.tidy().map_err(|e| self.wrong(e))
    }

    /// Writes down for the access log that somebody opened something. Not if it is
    /// only theirs, because then that it is there is nobody else's business.
    pub fn looked_at(&self, me: &Me, at: &Found, kind: &nbk_driver::Kind) {
        let theirs = match &at.part {
            Some(Part::Record { kind: of, .. }) => kind.record(of).is_some_and(|def| def.personal),
            _ => false,
        };
        if !theirs {
            self.was_opened(me, &at.place.id, at.part.as_ref());
        }
    }

    /// The contents of a node, now or as they were.
    fn version(
        &self,
        me: &Me,
        at: &Found,
        name: String,
        rev: Option<Rev>,
        from: u64,
        work: &Work,
    ) -> Result<(Contents, Bytes)> {
        let node = at.entry.id.as_str();
        let blob = match rev {
            None => {
                let now = self.storage.contents(node);
                now.map_err(|e| self.wrong(e))?.it
            }
            // The newest that is not newer.
            Some(rev) => {
                let mut all = self.versions_for(me, at)?.into_iter();
                let found = all.find(|version| version.rev <= rev);
                if found.is_none() && self.known_since(me, &at.place)? > 0 {
                    return Err(Error::not_found("that version"));
                }
                found.map(|version| version.blob)
            }
        };
        let mut contents = of(name, Some(rev.unwrap_or(at.entry.rev)));
        let Some(mut blob) = blob else {
            contents.bytes = Some(0);
            return Ok((contents, Box::new(io::empty())));
        };
        let bytes = match self.bytes_of(&at.place.id, &blob, from, work) {
            // Somebody changed it on another server since anybody looked. Whoever
            // opens it wants what is there now.
            Err(e @ Error::Conflict { .. }) if rev.is_none() => {
                match self.look_at_it_again(&at.place.id, &blob, work)? {
                    Some(now) => {
                        contents.rev = Some(self.place(&at.place.id)?.1.rev);
                        blob = now;
                        self.bytes_of(&at.place.id, &blob, from, work)?
                    }
                    None => return Err(e),
                }
            }
            bytes => bytes?,
        };
        contents.bytes = Some(blob.bytes);
        contents.blob = Some(blob);
        Ok((contents, bytes))
    }

    fn blob(&self, id: &str, from: u64) -> Result<Bytes> {
        let bytes = match from {
            // From the start, damage is noticed.
            0 => self.storage.read_blob(id),
            from => self.storage.read_blob_from(id, from),
        };
        bytes.map_err(|e| self.wrong(e))
    }

    /// Reads something in one piece, for whoever cannot take it bit by bit.
    pub fn read_text(&self, me: &Me, at: &Found, ask: &op::Read, work: &Work) -> Result<Contents> {
        let (mut contents, bytes) = self.read(me, at, ask, work)?;
        contents.text = short_text(bytes)?;
        Ok(contents)
    }
}

fn of(name: String, rev: Option<Rev>) -> Contents {
    Contents {
        name,
        rev,
        blob: None,
        bytes: None,
        text: None,
    }
}

/// Only the part that was asked for.
fn part(contents: &mut Contents, mut bytes: Bytes, ask: &op::Read, started: bool) -> Result<Bytes> {
    let from = ask.from.unwrap_or(0);
    if ask.to.is_some_and(|to| to < from) {
        return Err(Error::bad_input("to", "is before the start"));
    }
    if from > 0 && !started {
        let skipped = io::copy(&mut bytes.by_ref().take(from), &mut io::sink());
        skipped.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
    }
    if let Some(all) = contents.bytes {
        contents.bytes = Some(ask.to.unwrap_or(all).min(all).saturating_sub(from));
    }
    Ok(match ask.to {
        Some(to) => Box::new(bytes.take(to - from)),
        None => bytes,
    })
}

/// Bytes from a driver, for a thread that may wait.
pub(crate) struct Slowly {
    pub from: Stream,
    pub patience: Duration,
    pub runtime: Handle,
}

impl Read for Slowly {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let (from, patience) = (&mut self.from, self.patience);
        let next = async { tokio::time::timeout(patience, from.read(into)).await };
        self.runtime.block_on(next)?
    }
}

/// Everything, if it is text and not too long.
pub(crate) fn short_text(bytes: Bytes) -> Result<Option<String>> {
    let mut all = Vec::new();
    let read = bytes.take(LONGEST_TEXT + 1).read_to_end(&mut all);
    read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
    let short = all.len() as u64 <= LONGEST_TEXT;
    Ok(String::from_utf8(all).ok().filter(|_| short))
}

/// Bytes from storage, for a driver. Drivers run on threads that may wait, so
/// this may too.
pub(crate) struct Waiting(pub Bytes);

impl AsyncRead for Waiting {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let read = self.0.read(into.initialize_unfilled())?;
        into.advance(read);
        Poll::Ready(Ok(()))
    }
}
