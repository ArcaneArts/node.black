//! Many streams over one line.
//!
//! Each message on the line is one frame: a byte for what it is, four for the
//! stream, and the rest. Everything a stream sends counts against the room that
//! the other end gave it, and the other end gives more as it takes things in. So
//! a terminal stays quick while a file goes over the same line, and nobody can
//! make the other end hold more than [`ROOM`] for a stream.

use crate::words::Open;
use crate::{Error, LARGEST, Pipe, Public, Result, Shaken};
use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use snow::StatelessTransportState;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout_at};

/// How much one stream may have on its way, in bytes.
pub const ROOM: usize = 256 << 10;
/// The largest piece of data in one frame. Small, so that a key somebody pressed
/// does not wait behind a large one.
pub const PIECE: usize = 16 << 10;
/// The largest note, as JSON.
pub const NOTE: usize = 60 << 10;
/// What every piece counts on top of its bytes, so that empty ones are not free.
const EACH: usize = 32;
/// How often each end says that it is there.
pub const BEAT: Duration = Duration::from_secs(10);
/// After this long without a word, the other side is gone.
pub const SILENCE: Duration = Duration::from_secs(35);
/// How long the last word may take to go out.
const LAST_WORD: Duration = Duration::from_secs(5);
/// How many things that are no stream may wait to be read.
const WAITING: usize = 64;
/// What encryption adds to a message.
const TAG: usize = 16;
const HEAD: usize = 5;

const OPEN: u8 = 1;
const DATA: u8 = 2;
const TELL: u8 = 3;
const MORE: u8 = 4;
const END: u8 = 5;
const STOP: u8 = 6;
const SAY: u8 = 7;
const PING: u8 = 8;
const PONG: u8 = 9;
const BYE: u8 = 10;

/// Which end this is. It only decides who gives out which numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The one that was called.
    Server,
    /// The one that calls.
    Computer,
}

/// Something that came over the line and is about no stream we know.
#[derive(Debug)]
#[allow(clippy::large_enum_variant, reason = "few wait at a time")]
pub enum Heard {
    /// The other side opened a stream.
    Opened(Open, Stream),
    /// The other side said something about itself.
    Said(Value),
}

/// Something that came through a stream.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Bytes. Where one piece ends means nothing.
    Bytes(Bytes),
    /// A note. It arrives whole, and in its place among the bytes.
    Note(Value),
    /// Nothing more comes. We can go on sending.
    End,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Entry {
    /// Each piece, with what it takes up.
    to: mpsc::UnboundedSender<(usize, Result<Piece>)>,
    /// Room to send, which the other end gave.
    room: Arc<Semaphore>,
    /// What came and was not read yet.
    unread: Arc<AtomicUsize>,
    ended: bool,
}

struct Shared {
    /// How much one stream may have on its way.
    room: usize,
    streams: Mutex<HashMap<u32, Entry>>,
    /// What waits its turn. Few, so that it stays short.
    usual: mpsc::Sender<Vec<u8>>,
    /// What goes first and never waits. Everything in here is small, and there is
    /// no more of it than of what the other side sent.
    urgent: mpsc::UnboundedSender<Vec<u8>>,
    over: watch::Sender<Option<Error>>,
    next: AtomicU32,
    ponging: AtomicBool,
    heard: Mutex<Instant>,
}

/// A connection. Cheap to clone. When the last one is dropped, it hangs up.
#[derive(Clone)]
pub struct Link {
    shared: Arc<Shared>,
    them: Public,
    id: Arc<str>,
    _hangs_up: Arc<HangsUp>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Link({:?})", self.them)
    }
}

struct HangsUp(Arc<Shared>);

impl Drop for HangsUp {
    fn drop(&mut self) {
        self.0.end(Error::Gone);
    }
}

fn frame(what: u8, stream: u32, rest: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEAD + rest.len());
    out.push(what);
    out.extend(stream.to_be_bytes());
    out.extend(rest);
    out
}

fn write(value: &impl Serialize) -> Result<Vec<u8>> {
    let text = serde_json::to_vec(value).map_err(|_| Error::Nonsense("that is no JSON"))?;
    match text.len() <= NOTE {
        true => Ok(text),
        false => Err(Error::Nonsense("that is too long for a note")),
    }
}

fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Error::Nonsense("that is no message"))
}

impl Shared {
    /// The first reason counts.
    fn end(&self, why: Error) {
        let first = self.over.send_if_modified(|over| {
            let first = over.is_none();
            over.get_or_insert(why);
            first
        });
        if first {
            let why = self.why();
            for (_, entry) in hold(&self.streams).drain() {
                let _ = entry.to.send((0, Err(why.clone())));
                entry.room.close();
            }
        }
    }

    fn why(&self) -> Error {
        self.over.borrow().clone().unwrap_or(Error::Gone)
    }

    fn add(self: &Arc<Self>, id: u32) -> Stream {
        let (to, from) = mpsc::unbounded_channel();
        let (room, unread) = (Arc::new(Semaphore::new(self.room)), Arc::default());
        let entry = Entry {
            to,
            room: room.clone(),
            unread: Arc::clone(&unread),
            ended: false,
        };
        let mut streams = hold(&self.streams);
        if self.over.borrow().is_some() {
            let _ = entry.to.send((0, Err(self.why())));
            room.close();
        } else {
            streams.insert(id, entry);
        }
        drop(streams);
        let open = Arc::new(Opened {
            id,
            shared: self.clone(),
            why: Mutex::default(),
            both_ended: AtomicUsize::new(0),
        });
        Stream {
            out: Out {
                open: open.clone(),
                room,
            },
            into: In {
                open,
                from,
                unread,
                owed: 0,
                over: None,
                waits: None,
            },
        }
    }

    async fn send(&self, frame: Vec<u8>) -> Result<()> {
        self.usual.send(frame).await.map_err(|_| self.why())
    }
}

/// Starts talking. `they_may_open` is how many streams the other side may have
/// open at once. Whoever reads what is [`Heard`] must not wait for a stream
/// meanwhile.
pub fn start(shaken: Shaken, side: Side, they_may_open: usize) -> (Link, mpsc::Receiver<Heard>) {
    start_with(shaken, side, they_may_open, ROOM)
}

/// The same with another [`ROOM`] for each stream. Both ends have to have the same,
/// so this is only for lines where nobody is older or newer.
pub fn start_with(
    shaken: Shaken,
    side: Side,
    they_may_open: usize,
    room: usize,
) -> (Link, mpsc::Receiver<Heard>) {
    let Shaken {
        them,
        id,
        keys,
        pipe: Pipe { to, from },
    } = shaken;
    let (usual, usually) = mpsc::channel(1);
    let (urgent, urgently) = mpsc::unbounded_channel();
    let first = match side {
        Side::Server => 2,
        Side::Computer => 1,
    };
    let shared = Arc::new(Shared {
        room,
        streams: Mutex::default(),
        usual,
        urgent,
        over: watch::Sender::new(None),
        next: AtomicU32::new(first),
        ponging: AtomicBool::new(false),
        heard: Mutex::new(Instant::now()),
    });
    let (keys, (tell, told)) = (Arc::new(keys), mpsc::channel(WAITING));
    let writing = Writing {
        shared: shared.clone(),
        keys: keys.clone(),
        to,
        count: 0,
    };
    tokio::spawn(writing.run(usually, urgently));
    let reading = Reading {
        shared: shared.clone(),
        keys,
        from,
        count: 0,
        last_opened: 0,
        theirs: match side {
            Side::Server => 1,
            Side::Computer => 0,
        },
        they_may_open,
        refused: 0,
        tell,
    };
    tokio::spawn(reading.run());
    let link = Link {
        _hangs_up: Arc::new(HangsUp(shared.clone())),
        shared,
        them,
        id: id.into(),
    };
    (link, told)
}

struct Writing {
    shared: Arc<Shared>,
    keys: Arc<StatelessTransportState>,
    to: mpsc::Sender<Vec<u8>>,
    count: u64,
}

impl Writing {
    async fn run(
        mut self,
        mut usually: mpsc::Receiver<Vec<u8>>,
        mut urgently: mpsc::UnboundedReceiver<Vec<u8>>,
    ) {
        let mut over = self.shared.over.subscribe();
        let mut beat = interval(BEAT);
        beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let next = tokio::select! {
                biased;
                Some(frame) = urgently.recv() => frame,
                _ = over.wait_for(Option::is_some) => break,
                _ = beat.tick() => frame(PING, 0, &[]),
                Some(frame) = usually.recv() => frame,
            };
            let last = next.first() == Some(&BYE);
            let mut over = self.shared.over.subscribe();
            let sent = tokio::select! {
                sent = self.write(&next) => sent,
                // Whoever takes nothing in any more does not keep us here.
                _ = async {
                    let _ = over.wait_for(Option::is_some).await;
                    tokio::time::sleep(LAST_WORD).await;
                } => Err(Error::Gone),
            };
            if let Err(why) = sent {
                return self.shared.end(why);
            }
            if last {
                return self.shared.end(Error::Gone);
            }
        }
    }

    async fn write(&mut self, frame: &[u8]) -> Result<()> {
        if frame.first() == Some(&PONG) {
            self.shared.ponging.store(false, Ordering::Release);
        }
        let mut out = vec![0; frame.len() + TAG];
        let long = self.keys.write_message(self.count, frame, &mut out);
        out.truncate(long.map_err(|_| Error::Nonsense("that is too long"))?);
        self.count += 1;
        self.to.send(out).await.map_err(|_| Error::Gone)
    }
}

struct Reading {
    shared: Arc<Shared>,
    keys: Arc<StatelessTransportState>,
    from: mpsc::Receiver<Vec<u8>>,
    count: u64,
    last_opened: u32,
    /// What is left of the numbers of their streams, divided by two.
    theirs: u32,
    they_may_open: usize,
    /// How many streams they tried to open and may not have. Too many, and the line
    /// ends, so refusals we owe them cannot pile up unbounded.
    refused: usize,
    tell: mpsc::Sender<Heard>,
}

/// How many refused opens end the line. A right program never reaches this.
const SPURNED: usize = 512;

impl Reading {
    async fn run(mut self) {
        let mut over = self.shared.over.subscribe();
        loop {
            let until = *hold(&self.shared.heard) + SILENCE;
            let heard = tokio::select! {
                _ = over.wait_for(Option::is_some) => return,
                heard = timeout_at(until, self.from.recv()) => heard,
            };
            let Ok(Some(heard)) = heard else {
                return self.shared.end(Error::Gone);
            };
            let mut over = self.shared.over.subscribe();
            let taken = tokio::select! {
                _ = over.wait_for(Option::is_some) => return,
                taken = self.take(&heard) => taken,
            };
            if let Err(why) = taken {
                return self.shared.end(why);
            }
        }
    }

    async fn take(&mut self, heard: &[u8]) -> Result<()> {
        if heard.len() > LARGEST || heard.len() < HEAD + TAG {
            return Err(Error::Nonsense("a message of an odd length"));
        }
        let mut out = vec![0; heard.len()];
        let long = self.keys.read_message(self.count, heard, &mut out);
        out.truncate(long.map_err(|_| Error::Stranger)?);
        self.count += 1;
        // Only what was really from them counts as a sign of life.
        *hold(&self.shared.heard) = Instant::now();

        let what = out[0];
        let id = u32::from_be_bytes([out[1], out[2], out[3], out[4]]);
        let rest = Bytes::from(out).slice(HEAD..);
        match what {
            OPEN => self.opened(id, &rest).await,
            DATA => self.came(id, rest.len(), Piece::Bytes(rest)),
            TELL => self.came(id, rest.len(), Piece::Note(read(&rest)?)),
            END => self.came(id, 0, Piece::End),
            MORE => {
                let more = <[u8; 4]>::try_from(&*rest);
                let more = more.map_err(|_| Error::Nonsense("that is no number"))?;
                let more = u32::from_be_bytes(more) as usize;
                if let Some(entry) = hold(&self.shared.streams).get(&id) {
                    // Nobody has more room to give than there is.
                    let most = self.shared.room;
                    if more > most || entry.room.available_permits() + more > most {
                        return Err(Error::Nonsense("more room than there is"));
                    }
                    entry.room.add_permits(more);
                }
                Ok(())
            }
            STOP => {
                let why: Option<String> = read(&rest)?;
                if let Some(entry) = hold(&self.shared.streams).remove(&id) {
                    let why = why.map_or(Error::Left, Error::Stopped);
                    let _ = entry.to.send((0, Err(why)));
                    entry.room.close();
                }
                Ok(())
            }
            SAY => self.pass_on(Heard::Said(read(&rest)?)).await,
            PING => {
                // One answer is enough for however many there are.
                if !self.shared.ponging.swap(true, Ordering::AcqRel) {
                    let _ = self.shared.urgent.send(frame(PONG, 0, &[]));
                }
                Ok(())
            }
            PONG => Ok(()),
            BYE => Err(Error::Bye(read(&rest)?)),
            _ => Err(Error::Nonsense("a message nobody knows")),
        }
    }

    async fn pass_on(&self, heard: Heard) -> Result<()> {
        self.tell.send(heard).await.map_err(|_| Error::Gone)
    }

    async fn opened(&mut self, id: u32, rest: &[u8]) -> Result<()> {
        if id % 2 != self.theirs || id <= self.last_opened {
            return Err(Error::Nonsense("that is no number for a new stream"));
        }
        self.last_opened = id;
        let open = read(rest)?;
        let theirs = |id: &&u32| **id % 2 == self.theirs;
        if hold(&self.shared.streams).keys().filter(theirs).count() >= self.they_may_open {
            // Each refusal is one small frame we owe them. Whoever opens far more than
            // they may and never reads the answers is piling those up in us, so after
            // enough of them the whole connection is over.
            self.refused += 1;
            if self.refused > SPURNED {
                return Err(Error::Nonsense("opened far more streams than allowed"));
            }
            let why = write(&"too many things are open at once")?;
            let _ = self.shared.urgent.send(frame(STOP, id, &why));
            return Ok(());
        }
        let stream = self.shared.add(id);
        self.pass_on(Heard::Opened(open, stream)).await
    }

    fn came(&self, id: u32, bytes: usize, piece: Piece) -> Result<()> {
        let mut streams = hold(&self.shared.streams);
        // One that we stopped, and they have not heard of it yet.
        let Some(entry) = streams.get_mut(&id) else {
            return Ok(());
        };
        if entry.ended {
            return Err(Error::Nonsense("something after the end of a stream"));
        }
        entry.ended = piece == Piece::End;
        let size = if entry.ended { 0 } else { bytes + EACH };
        if entry.unread.fetch_add(size, Ordering::AcqRel) + size > self.shared.room {
            return Err(Error::Nonsense("more than there was room for"));
        }
        let _ = entry.to.send((size, Ok(piece)));
        Ok(())
    }
}

impl Link {
    /// Who is at the other end.
    pub fn them(&self) -> Public {
        self.them
    }

    /// What this one connection is called, the same on both ends.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Opens a stream. The other side can stop it at once, and says why.
    pub async fn open(&self, open: &Open) -> Result<Stream> {
        let head = write(open)?;
        // Room in the line first, so that numbers go out in their order.
        let place = self.shared.usual.reserve().await;
        let place = place.map_err(|_| self.shared.why())?;
        let id = self.shared.next.fetch_add(2, Ordering::Relaxed);
        let stream = self.shared.add(id);
        place.send(frame(OPEN, id, &head));
        Ok(stream)
    }

    /// Says something that is about no stream.
    pub async fn say(&self, value: &impl Serialize) -> Result<()> {
        self.shared.send(frame(SAY, 0, &write(value)?)).await
    }

    /// Says why this is over, and hangs up.
    pub fn bye(&self, why: &str) {
        let why = write(&why).unwrap_or_default();
        let _ = self.shared.urgent.send(frame(BYE, 0, &why));
    }

    /// Hangs up without a word.
    pub fn hang_up(&self) {
        self.shared.end(Error::Gone);
    }

    /// Why it is over, if it is.
    pub fn is_over(&self) -> Option<Error> {
        self.shared.over.borrow().clone()
    }

    /// Waits until it is over, and says why.
    pub async fn over(&self) -> Error {
        let mut over = self.shared.over.subscribe();
        let _ = over.wait_for(Option::is_some).await;
        self.shared.why()
    }

    /// When the other side last said something. Nobody else can make this move.
    pub fn heard(&self) -> Instant {
        *hold(&self.shared.heard)
    }
}

/// Held by both halves of a stream.
struct Opened {
    id: u32,
    shared: Arc<Shared>,
    why: Mutex<Option<String>>,
    /// Counts the ends that were said, in either direction.
    both_ended: AtomicUsize,
}

impl Drop for Opened {
    fn drop(&mut self) {
        let was_there = hold(&self.shared.streams).remove(&self.id).is_some();
        let ended = self.both_ended.load(Ordering::Acquire) >= 2;
        if was_there && !ended {
            // Null if nobody said why.
            let why = hold(&self.why).take();
            let why = write(&why).unwrap_or_else(|_| b"null".to_vec());
            let _ = self.shared.urgent.send(frame(STOP, self.id, &why));
        }
    }
}

/// One stream. When it is dropped before both sides are done, the other side
/// hears that it was stopped.
#[derive(Debug)]
pub struct Stream {
    /// The way out.
    pub out: Out,
    /// The way in.
    pub into: In,
}

/// The way out of a stream. Clones send into the same one.
#[derive(Clone)]
pub struct Out {
    open: Arc<Opened>,
    room: Arc<Semaphore>,
}

/// The way in of a stream.
pub struct In {
    open: Arc<Opened>,
    from: mpsc::UnboundedReceiver<(usize, Result<Piece>)>,
    unread: Arc<AtomicUsize>,
    owed: usize,
    over: Option<Result<Piece>>,
    /// The next piece, if somebody looked at it before its time.
    waits: Option<Result<Piece>>,
}

impl std::fmt::Debug for Out {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Out({})", self.open.id)
    }
}

impl std::fmt::Debug for In {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "In({})", self.open.id)
    }
}

impl Out {
    async fn put(&self, what: u8, bytes: &[u8]) -> Result<()> {
        let room = self.room.acquire_many((bytes.len() + EACH) as u32).await;
        let closed = || match self.open.shared.over.borrow().clone() {
            Some(why) => why,
            None => Error::Stopped("the other side stopped it".into()),
        };
        // Comes back when they give more.
        room.map_err(|_| closed())?.forget();
        self.open
            .shared
            .send(frame(what, self.open.id, bytes))
            .await
    }

    /// Sends bytes, and waits while the other side has no room.
    pub async fn send(&self, bytes: &[u8]) -> Result<()> {
        for piece in bytes.chunks(PIECE) {
            self.put(DATA, piece).await?;
        }
        Ok(())
    }

    /// Sends a note, which arrives whole.
    pub async fn note(&self, note: &impl Serialize) -> Result<()> {
        self.put(TELL, &write(note)?).await
    }

    /// Says that nothing more comes. The other side can go on.
    pub async fn end(&self) -> Result<()> {
        self.open.both_ended.fetch_add(1, Ordering::AcqRel);
        self.open.shared.send(frame(END, self.open.id, &[])).await
    }

    /// What the other side hears when this stream is dropped.
    pub fn because(&self, why: impl Into<String>) {
        hold(&self.open.why).get_or_insert(why.into());
    }
}

impl In {
    /// The next piece. After the end, or an error, that comes again.
    pub async fn next(&mut self) -> Result<Piece> {
        if let Some(over) = &self.over {
            return over.clone();
        }
        match self.waits.take() {
            Some(waits) => waits,
            None => self.take().await,
        }
    }

    async fn take(&mut self) -> Result<Piece> {
        let gone = || (0, Err(self.open.shared.why()));
        let (size, next) = self.from.recv().await.unwrap_or_else(gone);
        if !matches!(next, Ok(Piece::Bytes(_) | Piece::Note(_))) {
            if next.is_ok() {
                self.open.both_ended.fetch_add(1, Ordering::AcqRel);
            }
            self.over = Some(next.clone());
            return next;
        }
        // In this order, or they could send more than there seems to be room for.
        self.unread.fetch_sub(size, Ordering::AcqRel);
        self.owed += size;
        if self.owed >= self.open.shared.room / 4 {
            let more = (self.owed as u32).to_be_bytes();
            self.owed = 0;
            let urgent = &self.open.shared.urgent;
            let _ = urgent.send(frame(MORE, self.open.id, &more));
        }
        next
    }

    /// Waits until the other side stops it or the line ends, and says why. What
    /// comes before that stays where it is, for [`next`](In::next). Comes back
    /// without an error if there is something to read.
    pub async fn over_early(&mut self) -> Result<()> {
        if self.over.is_none() && self.waits.is_none() {
            self.waits = Some(self.take().await);
        }
        match (&self.over, &self.waits) {
            (Some(Err(e)), _) | (None, Some(Err(e))) => Err(e.clone()),
            _ => Ok(()),
        }
    }

    /// Waits until the other side stops it or the line ends, and says why. Also after
    /// they said that nothing more comes from them, when [`next`](In::next) has
    /// nothing more to tell. What still comes before that is thrown away.
    pub async fn stopped(&mut self) -> Error {
        if let Some(Err(e)) = &self.over {
            return e.clone();
        }
        loop {
            match self.next_from_line().await {
                Some(Err(e)) => return e,
                Some(Ok(_)) => {}
                None => return self.open.shared.why(),
            }
        }
    }

    async fn next_from_line(&mut self) -> Option<Result<Piece>> {
        match self.over {
            // Nothing is left to be read, so nobody has to be told about room.
            Some(_) => self.from.recv().await.map(|(_, piece)| piece),
            None => Some(self.next().await),
        }
    }

    /// Every byte until the end, but no more than `most`.
    pub async fn all(&mut self, most: usize) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            match self.next().await? {
                Piece::Bytes(bytes) if out.len() + bytes.len() <= most => out.extend(bytes),
                Piece::Bytes(_) => return Err(Error::Nonsense("more than was asked for")),
                Piece::Note(_) => {}
                Piece::End => return Ok(out),
            }
        }
    }

    /// The next note, past any bytes. `None` at the end.
    pub async fn note<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        loop {
            match self.next().await? {
                Piece::Note(note) => {
                    let read = serde_json::from_value(note);
                    return read
                        .map(Some)
                        .map_err(|_| Error::Nonsense("that is no note"));
                }
                Piece::Bytes(_) => {}
                Piece::End => return Ok(None),
            }
        }
    }
}

impl Stream {
    /// Ends it, and says why.
    pub fn stop(self, why: impl Into<String>) {
        self.out.because(why);
    }
}
