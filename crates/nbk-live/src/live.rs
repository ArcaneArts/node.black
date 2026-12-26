//! Every text that is open, and everybody in them. Each has a thread of its own
//! that may wait for the disk.

use crate::journal::{self, Journal, Steps, Unsure};
use crate::room::{Refused, Room, State, editor_of};
use crate::say::{Ask, Join, Tell, Update, Who, Why};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The largest file people can be in together, in bytes.
const LARGEST: usize = 8 * 1024 * 1024;

/// Where the files are. The server gives this to [`Live`].
///
/// Both are called from a thread that may wait.
pub trait Files: Send + Sync + 'static {
    /// The file as it is now.
    fn read(&self, node: &str) -> Result<File, Trouble>;
    /// Saves a new version of it, and returns its revision. The same `request`
    /// again gives the same answer and saves nothing.
    fn write(&self, node: &str, save: &Save) -> Result<i64, Trouble>;
}

/// A file and which version of it this is.
#[derive(Debug, Clone)]
pub struct File {
    /// What is in it.
    pub bytes: Vec<u8>,
    /// The version.
    pub revision: i64,
    /// Who wrote it.
    pub by: String,
}

/// A new version of a file.
#[derive(Debug, Clone)]
pub struct Save {
    /// What is in it.
    pub bytes: Vec<u8>,
    /// The version it was made from. If the file has another one by now, the
    /// answer is [`Trouble::Stale`].
    pub base: i64,
    /// Everybody who changed something, the last one last.
    pub by: Vec<String>,
    /// Tells a repeated save from a new one.
    pub request: String,
}

/// Why a file could not be read or saved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    /// Somebody else saved it in the meantime.
    #[error("there is a newer version")]
    Stale,
    /// It is not there any more.
    #[error("the file is gone")]
    Gone,
    /// None of the people who changed it may save it any more, so nothing was
    /// saved. It is, once somebody else changes something.
    #[error("{0}")]
    Refused(String),
    /// Something that may work later, in words for people. It may have been saved
    /// all the same.
    #[error("{0}")]
    Other(String),
}

/// How long to wait before saving.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// After the last change.
    pub quiet: Duration,
    /// At the latest, while somebody goes on typing.
    pub most: Duration,
    /// How long a text stays open after everybody left, so that a page that is
    /// loaded again finds it as it was.
    pub linger: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            quiet: Duration::from_secs(2),
            most: Duration::from_secs(10),
            linger: Duration::from_secs(20),
        }
    }
}

/// Sends one message, as JSON, to one editor. It must not wait.
pub type Reply = Box<dyn Fn(&Arc<str>) + Send>;

enum Note {
    Join {
        seat: u64,
        join: Join,
        who: Who,
        can_write: bool,
        send: Reply,
    },
    /// The [`Turn`] ends when this has been looked at.
    Ask(u64, Ask, Turn),
    Allow(u64, bool),
    Leave(u64),
    /// The file has this version now.
    Changed(i64),
    /// Save now, and say when it is done.
    Settle(Sender<()>),
    Stop,
}

/// How many messages of one editor may wait. It sends a few in a second.
const WAITING: usize = 1000;

/// Why something an editor said was not passed on. It does not follow the rules,
/// so its connection should end.
#[derive(Debug, thiserror::Error)]
pub enum Nonsense {
    /// It is no message.
    #[error("it makes no sense: {0}")]
    Unknown(#[from] serde_json::Error),
    /// It sent changes before the answer to those it had sent.
    #[error("the changes before these have no answer yet")]
    Early,
    /// More is waiting already than anybody types.
    #[error("too much at once")]
    Many,
}

/// What one editor has waiting here.
#[derive(Default)]
struct Queue {
    many: AtomicUsize,
    pushes: AtomicBool,
}

/// One message that waits. It counts until this is dropped.
struct Turn {
    queue: Arc<Queue>,
    push: bool,
}

impl Turn {
    fn new(queue: &Arc<Queue>, push: bool) -> Result<Self, Nonsense> {
        if push && queue.pushes.swap(true, Ordering::AcqRel) {
            return Err(Nonsense::Early);
        }
        let turn = Self {
            queue: queue.clone(),
            push,
        };
        if queue.many.fetch_add(1, Ordering::AcqRel) >= WAITING {
            return Err(Nonsense::Many);
        }
        Ok(turn)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.queue.many.fetch_sub(1, Ordering::AcqRel);
        if self.push {
            self.queue.pushes.store(false, Ordering::Release);
        }
    }
}

struct Inner {
    folder: PathBuf,
    steps: Steps,
    files: Arc<dyn Files>,
    pace: Pace,
    rooms: Mutex<Rooms>,
    seats: AtomicU64,
}

#[derive(Default)]
struct Rooms {
    open: HashMap<String, Sender<Note>>,
    threads: Vec<JoinHandle<()>>,
    stopped: bool,
}

/// Every text that people are in together.
#[derive(Clone)]
pub struct Live(Arc<Inner>);

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Live {
    /// Starts, and saves whatever was not saved when the server stopped.
    /// `folder` is where changes are kept until they are in their file.
    pub fn open(folder: impl Into<PathBuf>, files: Arc<dyn Files>, pace: Pace) -> io::Result<Self> {
        Self::with(folder, files, pace, Steps::default())
    }

    pub(crate) fn with(
        folder: impl Into<PathBuf>,
        files: Arc<dyn Files>,
        pace: Pace,
        steps: Steps,
    ) -> io::Result<Self> {
        let folder = folder.into();
        std::fs::create_dir_all(&folder)?;
        let mut left = Vec::new();
        for entry in std::fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.extension().is_some_and(|end| end == "log") {
                left.extend(
                    path.file_stem()
                        .and_then(|name| name.to_str())
                        .and_then(node_of),
                );
            }
        }
        let live = Self(Arc::new(Inner {
            folder,
            steps,
            files,
            pace,
            rooms: Mutex::default(),
            seats: AtomicU64::new(1),
        }));
        for node in left {
            live.tell(&node, true, Note::Settle(mpsc::channel().0));
        }
        Ok(live)
    }

    /// Lets somebody into a text. The answer comes through `send`. They leave
    /// when the [`Seat`] is dropped.
    pub fn join(&self, node: &str, join: Join, who: Who, can_write: bool, send: Reply) -> Seat {
        let seat = self.0.seats.fetch_add(1, Ordering::Relaxed);
        let note = Note::Join {
            seat,
            join,
            who,
            can_write,
            send,
        };
        self.tell(node, true, note);
        Seat {
            live: self.clone(),
            node: node.to_owned(),
            seat,
            queue: Arc::default(),
        }
    }

    /// Says that a file has a new version, whoever saved it. Costs nothing if
    /// nobody has it open.
    pub fn changed(&self, node: &str, revision: i64) {
        self.tell(node, false, Note::Changed(revision));
    }

    /// Whether a text is open right now, or any at all.
    pub fn is_open(&self, node: Option<&str>) -> bool {
        let rooms = hold(&self.0.rooms);
        match node {
            Some(node) => rooms.open.contains_key(node),
            None => !rooms.open.is_empty(),
        }
    }

    /// Saves a text now if somebody has it open, and waits for that. Call it
    /// before anybody else reads or writes the file, so that they see what is
    /// being typed.
    pub fn settle(&self, node: &str) {
        let (done, wait) = mpsc::channel();
        if self.tell(node, false, Note::Settle(done)) {
            // An error means that the text was closed, which saves it as well.
            let _ = wait.recv();
        }
    }

    /// Saves everything and stops.
    pub fn stop(&self) {
        let threads = {
            let mut rooms = hold(&self.0.rooms);
            rooms.stopped = true;
            for room in rooms.open.values() {
                let _ = room.send(Note::Stop);
            }
            std::mem::take(&mut rooms.threads)
        };
        for thread in threads {
            let _ = thread.join();
        }
    }

    /// Passes something on to a text, and opens it first if asked to.
    fn tell(&self, node: &str, open: bool, note: Note) -> bool {
        let mut rooms = hold(&self.0.rooms);
        if let Some(room) = rooms.open.get(node) {
            // A room takes itself off the list before it goes, under this lock.
            return room.send(note).is_ok();
        }
        if !open || rooms.stopped {
            if let Note::Join { send, .. } = note {
                say(&send, &Tell::Closed { why: Why::Stopped });
            }
            return false;
        }
        let (send, receive) = mpsc::channel();
        let _ = send.send(note);
        rooms.open.insert(node.to_owned(), send);
        rooms.threads.retain(|thread| !thread.is_finished());
        let keeper = Keeper {
            inner: self.0.clone(),
            node: node.to_owned(),
            receive,
            notes: VecDeque::new(),
            sends: BTreeMap::new(),
        };
        rooms.threads.push(std::thread::spawn(move || keeper.run()));
        true
    }
}

/// Somebody's place in a text.
pub struct Seat {
    live: Live,
    node: String,
    seat: u64,
    queue: Arc<Queue>,
}

impl Seat {
    /// Passes on what their editor said. After an error, end the connection.
    pub fn ask(&self, message: &str) -> Result<(), Nonsense> {
        let ask: Ask = serde_json::from_str(message)?;
        let turn = Turn::new(&self.queue, matches!(ask, Ask::Push { .. }))?;
        self.live
            .tell(&self.node, false, Note::Ask(self.seat, ask, turn));
        Ok(())
    }

    /// Changes whether they may write. If they may not read any more, drop the
    /// seat.
    pub fn allow(&self, can_write: bool) {
        self.live
            .tell(&self.node, false, Note::Allow(self.seat, can_write));
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.live.tell(&self.node, false, Note::Leave(self.seat));
    }
}

fn say(send: &Reply, tell: &Tell) {
    if let Ok(text) = serde_json::to_string(tell) {
        send(&text.into());
    }
}

/// A file name for a node. Anything unusual is written as its number.
fn name_of(node: &str) -> String {
    let mut out = String::new();
    for byte in node.bytes() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => out.push(char::from(byte)),
            _ => out.push_str(&format!("%{byte:02x}")),
        }
    }
    out
}

fn node_of(name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = name.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        rest = after;
        if *first == b'%' {
            let (number, after) = rest.split_at_checked(2)?;
            bytes.push(u8::from_str_radix(std::str::from_utf8(number).ok()?, 16).ok()?);
            rest = after;
        } else {
            bytes.push(*first);
        }
    }
    String::from_utf8(bytes).ok()
}

/// Looks after one text, on a thread of its own.
struct Keeper {
    inner: Arc<Inner>,
    node: String,
    receive: Receiver<Note>,
    /// What arrived, and has not been looked at yet.
    notes: VecDeque<Note>,
    sends: BTreeMap<u64, Reply>,
}

/// Why a text is closed.
enum End {
    /// Everybody left, or the server stops.
    Done,
    Why(Why),
}

/// When a text was last changed and when it has to be saved.
struct Clock {
    /// A save that got no clear answer. It may be in the file, so it is asked for
    /// again, just as it was, before anything else is saved. Otherwise our own
    /// words would come back as somebody else's.
    unsure: Option<Unsure>,
    /// Somebody else saved the file while that was open.
    newer: bool,
    first: Option<Instant>,
    last: Instant,
    /// After a save that did not work.
    not_before: Option<Instant>,
    empty: Option<Instant>,
}

impl Keeper {
    fn run(mut self) {
        let why = match self.open() {
            Ok((mut room, journal)) => match self.keep(&mut room, journal) {
                End::Done => Why::Stopped,
                End::Why(why) => why,
            },
            Err(why) => why,
        };
        // From here on somebody who joins opens it again.
        let mut rooms = hold(&self.inner.rooms);
        rooms.open.remove(&self.node);
        self.notes.extend(self.receive.try_iter());
        drop(rooms);
        self.all(&Tell::Closed { why });
        for note in self.notes.drain(..) {
            if let Note::Join { send, .. } = note {
                say(&send, &Tell::Closed { why: Why::Stopped });
            }
        }
    }

    fn path(&self) -> PathBuf {
        self.inner.folder.join(name_of(&self.node) + ".log")
    }

    fn all(&self, tell: &Tell) {
        if let Ok(text) = serde_json::to_string(tell) {
            let text: Arc<str> = text.into();
            for send in self.sends.values() {
                send(&text);
            }
        }
    }

    /// Everybody who has not been welcomed yet needs an answer, so an error here
    /// first collects them.
    fn open(&mut self) -> Result<(Room, Journal), Why> {
        let opened = self.open_text();
        if opened.is_err() {
            let waiting: Vec<Note> = self.receive.try_iter().collect();
            for note in waiting {
                if let Note::Join { seat, send, .. } = note {
                    self.sends.insert(seat, send);
                }
            }
        }
        opened
    }

    fn open_text(&self) -> Result<(Room, Journal), Why> {
        let path = self.path();
        let stopped = |_| Why::Stopped;
        let gone = |trouble| match trouble {
            Trouble::Gone => Why::Gone,
            Trouble::Stale | Trouble::Refused(_) | Trouble::Other(_) => Why::Stopped,
        };
        if let Some(found) = journal::read(&path).map_err(stopped)? {
            // The server died, or its disk did.
            let mut room = Room::new(found.state, found.updates);
            if let Some(unsure) = found.unsure {
                let save = save_of(&unsure.state, unsure.request);
                match self.inner.files.write(&self.node, &save) {
                    Ok(revision) => room.saved(&unsure.state, revision),
                    Err(Trouble::Stale | Trouble::Refused(_)) => {}
                    Err(trouble) => return Err(gone(trouble)),
                }
            }
            self.catch_up(&mut room).map_err(gone)?;
            let steps = self.inner.steps.clone();
            let journal = Journal::start(path, &room.state, steps).map_err(stopped)?;
            return Ok((room, journal));
        }
        let file = self.inner.files.read(&self.node).map_err(gone)?;
        if file.bytes.len() > LARGEST {
            return Err(Why::Large);
        }
        let accepted = journal::past(&path).map_err(stopped)?;
        let state = State::new(new_session(), &file.bytes, file.revision, accepted);
        let steps = self.inner.steps.clone();
        let journal = Journal::start(path, &state, steps).map_err(stopped)?;
        Ok((Room::new(state, Vec::new()), journal))
    }

    /// Takes in what somebody else saved.
    fn catch_up(&self, room: &mut Room) -> Result<Vec<Update>, Trouble> {
        let file = self.inner.files.read(&self.node)?;
        if file.revision == room.state.revision {
            return Ok(Vec::new());
        }
        room.outside(&file.bytes, file.revision, &file.by)
            .map_err(|_| Trouble::Other("the new version does not fit".to_owned()))
    }

    fn keep(&mut self, room: &mut Room, mut journal: Journal) -> End {
        let now = Instant::now();
        let mut clock = Clock {
            first: (!room.state.is_saved()).then_some(now),
            last: now,
            not_before: None,
            empty: Some(now),
            unsure: None,
            newer: false,
        };
        loop {
            // Some may be left from the round before.
            let wait = match self.notes.is_empty() {
                true => self.wait(&clock),
                false => Some(Duration::ZERO),
            };
            match wait.map_or_else(
                || {
                    self.receive
                        .recv()
                        .map_err(|_| RecvTimeoutError::Disconnected)
                },
                |wait| self.receive.recv_timeout(wait),
            ) {
                Ok(note) => self.notes.push_back(note),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.notes.push_back(Note::Stop),
            }
            // Whatever arrived meanwhile shares one trip to the disk.
            self.notes.extend(self.receive.try_iter());
            match self.round(room, &mut journal, &mut clock) {
                Ok(false) => {}
                Ok(true) => {
                    // Everything is in the file, so the journal has done its work.
                    return match journal.end(&room.state) {
                        Ok(()) => End::Done,
                        Err(_) => End::Why(Why::Stopped),
                    };
                }
                Err(why) => return End::Why(why),
            }
        }
    }

    fn wait(&self, clock: &Clock) -> Option<Duration> {
        let pace = self.inner.pace;
        let save = clock
            .first
            .map(|first| (clock.last + pace.quiet).min(first + pace.most));
        // A text that could not be saved is not closed either. So both wait, or this
        // would go round and round until the disk is back.
        let close = clock.empty.map(|empty| empty + pace.linger);
        let due = save.into_iter().chain(close).min()?;
        let due = clock.not_before.map_or(due, |before| due.max(before));
        Some(due.saturating_duration_since(Instant::now()))
    }

    /// Goes through what arrived, up to where a version has to be saved before the
    /// text can change any further. True when the text can be closed.
    fn round(
        &mut self,
        room: &mut Room,
        journal: &mut Journal,
        clock: &mut Clock,
    ) -> Result<bool, Why> {
        let start = room.state.version;
        let mut fresh = Vec::new();
        let mut welcome = Vec::new();
        let mut lost = Vec::new();
        let mut settle = Vec::new();
        let (mut moved, mut stop, mut newer) = (false, false, false);
        let mut hands = false;
        while let Some(note) = self.notes.pop_front() {
            // Nobody waits for a disk that is away. Then what was there before is
            // saved first as well, but not what follows.
            if let (Note::Ask(seat, Ask::Push { .. }, _), None) = (&note, clock.not_before)
                && room.changes_hands(*seat)
            {
                self.notes.push_front(note);
                hands = true;
                break;
            }
            match note {
                Note::Join {
                    seat,
                    join,
                    who,
                    can_write,
                    send,
                } => {
                    let client = editor_of(&who, &join.client);
                    for old in room.seats_of(&client) {
                        room.leave(old);
                        if let Some(send) = self.sends.remove(&old) {
                            say(&send, &Tell::Closed { why: Why::Stopped });
                        }
                    }
                    self.sends.insert(seat, send);
                    room.join(seat, client, who, can_write);
                    welcome.push((seat, join.session, join.version));
                    moved = true;
                }
                Note::Ask(seat, Ask::Push { version, changes }, turn) => {
                    // Before the answer goes out, because they may send more then.
                    drop(turn);
                    match room.push(seat, version, changes) {
                        Ok(updates) => fresh.extend(updates),
                        Err(Refused::Lost) => lost.push(seat),
                        // It is over for them alone. Their words are still in
                        // their editor.
                        Err(Refused::Long) => {
                            room.leave(seat);
                            if let Some(send) = self.sends.remove(&seat) {
                                say(&send, &Tell::Closed { why: Why::Large });
                            }
                            moved = true;
                        }
                        Err(Refused::Access) => {
                            if let Some(send) = self.sends.get(&seat) {
                                say(send, &Tell::Access { can_write: false });
                            }
                        }
                    }
                }
                Note::Ask(seat, Ask::At { version, ranges }, _) => {
                    moved |= room.at(seat, version, ranges)
                }
                Note::Allow(seat, can_write) => {
                    if let (true, Some(send)) = (room.allow(seat, can_write), self.sends.get(&seat))
                    {
                        say(send, &Tell::Access { can_write });
                    }
                }
                Note::Leave(seat) => {
                    room.leave(seat);
                    self.sends.remove(&seat);
                    moved = true;
                }
                Note::Changed(revision) => newer |= revision != room.state.revision,
                Note::Settle(done) => settle.push(done),
                Note::Stop => stop = true,
            }
        }
        // Somebody else's version is compared with the one we know, so both are
        // written down in one step. Between two steps the server could die, and
        // would take the same version in twice.
        let mut whole = false;
        clock.newer |= newer;
        let now = Instant::now();
        let may = clock.not_before.is_none_or(|not_before| now >= not_before);
        if clock.newer && clock.unsure.is_none() && may {
            clock.newer = false;
            match self.catch_up(room) {
                Ok(updates) => {
                    fresh.extend(updates);
                    whole = true;
                }
                Err(Trouble::Gone) => return Err(Why::Gone),
                Err(trouble) => {
                    // Tried again later, also if nobody types.
                    clock.newer = true;
                    clock.first = clock.first.or(Some(now));
                    self.later(clock, &trouble);
                }
            }
        }
        let now = Instant::now();
        self.pass_on(room, journal, start, fresh, whole, &welcome)?;
        if room.state.version != start {
            clock.first = clock.first.or(Some(now));
            clock.last = now;
        }
        for (seat, session, version) in welcome {
            if let (Some(tell), Some(send)) = (
                room.welcome(seat, session.as_deref(), version),
                self.sends.get(&seat),
            ) {
                say(send, &tell);
            }
        }
        for seat in lost {
            if let (Some(tell), Some(send)) = (room.welcome(seat, None, 0), self.sends.get(&seat)) {
                say(send, &tell);
            }
        }
        if moved {
            let (version, here) = (room.state.version, room.here());
            self.all(&Tell::Here { version, here });
        }
        clock.empty = match (room.is_empty(), clock.empty) {
            (true, None) => Some(now),
            (true, empty) => empty,
            (false, _) => None,
        };
        let pace = self.inner.pace;
        let due = |clock: &Clock| {
            let ready = clock.not_before.is_none_or(|not_before| now >= not_before);
            ready
                && clock
                    .first
                    .is_some_and(|first| now >= clock.last + pace.quiet || now >= first + pace.most)
        };
        if stop
            || hands
            || !settle.is_empty()
            || due(clock)
            || (clock.newer && clock.not_before.is_none())
            || (room.is_empty() && clock.not_before.is_none())
        {
            self.save(room, journal, clock)?;
        }
        // Whoever waited for this may go on.
        drop(settle);
        let over = clock.empty.is_some_and(|empty| now >= empty + pace.linger);
        let saved = clock.unsure.is_none() && room.state.is_saved();
        Ok((stop || over) && saved).and_then(|closed| {
            if stop && !closed {
                Err(Why::Stopped)
            } else {
                Ok(closed)
            }
        })
    }

    /// Makes changes safe and then tells everybody about them.
    fn pass_on(
        &self,
        room: &Room,
        journal: &mut Journal,
        version: u64,
        updates: Vec<Update>,
        whole: bool,
        except: &[(u64, Option<String>, u64)],
    ) -> Result<(), Why> {
        // Nobody hears of a change that is not on disk. If it cannot be, everybody
        // starts again from what is, and their editors still have the rest.
        let written = if whole {
            journal.again(&room.state)
        } else {
            journal.add(&updates)
        };
        written.map_err(|_| Why::Stopped)?;
        if updates.is_empty() {
            return Ok(());
        }
        debug_assert_eq!(version + updates.len() as u64, room.state.version);
        let tell = Tell::Updates { version, updates };
        if let Ok(text) = serde_json::to_string(&tell) {
            let text: Arc<str> = text.into();
            // Somebody who came just now gets the whole text.
            let new = |seat: &u64| except.iter().any(|(one, ..)| one == seat);
            for (seat, send) in &self.sends {
                if !new(seat) {
                    send(&text);
                }
            }
        }
        Ok(())
    }

    /// Puts the text into its file.
    fn save(&self, room: &mut Room, journal: &mut Journal, clock: &mut Clock) -> Result<(), Why> {
        for _ in 0..5 {
            if clock.unsure.is_none() && room.state.is_saved() {
                clock.first = None;
                clock.not_before = None;
                return Ok(());
            }
            let Unsure {
                state: was,
                request,
            } = match clock.unsure.take() {
                Some(unsure) => unsure,
                None => {
                    let state = room.state.clone();
                    let request = format!(
                        "live-{}-{}-{}",
                        state.session, state.version, state.revision
                    );
                    let written = journal.saving(state.version, &request);
                    written.map_err(|_| Why::Stopped)?;
                    Unsure { state, request }
                }
            };
            let save = save_of(&was, request.clone());
            match self.inner.files.write(&self.node, &save) {
                Ok(revision) => {
                    room.saved(&was, revision);
                    journal.again(&room.state).map_err(|_| Why::Stopped)?;
                    let version = was.version;
                    self.all(&Tell::Saved { version, revision });
                }
                Err(Trouble::Stale) => {
                    let version = room.state.version;
                    match self.catch_up(room) {
                        Ok(updates) => {
                            self.pass_on(room, journal, version, updates, true, &[])?;
                        }
                        Err(Trouble::Gone) => return Err(Why::Gone),
                        Err(trouble) => {
                            self.later(clock, &trouble);
                            return Ok(());
                        }
                    }
                }
                Err(Trouble::Gone) => return Err(Why::Gone),
                Err(trouble @ Trouble::Refused(_)) => {
                    self.later(clock, &trouble);
                    return Ok(());
                }
                Err(trouble) => {
                    clock.unsure = Some(Unsure {
                        state: was,
                        request,
                    });
                    self.later(clock, &trouble);
                    return Ok(());
                }
            }
        }
        self.later(clock, &Trouble::Stale);
        Ok(())
    }

    fn later(&self, clock: &mut Clock, trouble: &Trouble) {
        clock.not_before = Some(Instant::now() + self.inner.pace.most);
        self.all(&Tell::Trouble {
            why: trouble.to_string(),
        });
    }
}

fn save_of(state: &State, request: String) -> Save {
    Save {
        bytes: state.bytes(),
        base: state.revision,
        by: state.by.clone(),
        request,
    }
}

/// A name no other session has had.
fn new_session() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{:x}-{:x}-{next:x}", since.as_nanos(), std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Away;

    impl Files for Away {
        fn read(&self, _: &str) -> Result<File, Trouble> {
            Err(Trouble::Other("the disk is away".into()))
        }
        fn write(&self, _: &str, _: &Save) -> Result<i64, Trouble> {
            Err(Trouble::Other("the disk is away".into()))
        }
    }

    /// Everybody left long ago, and what they wrote could not be saved. The next
    /// try is in a while, and until then there is nothing to do.
    #[test]
    fn a_text_that_cannot_be_saved_waits_for_the_next_try() {
        let folder = tempfile::tempdir().unwrap();
        let live = Live::open(folder.path(), Arc::new(Away), Pace::default()).unwrap();
        let keeper = Keeper {
            inner: live.0.clone(),
            node: "page".into(),
            receive: mpsc::channel().1,
            notes: VecDeque::new(),
            sends: BTreeMap::new(),
        };
        let now = Instant::now();
        let mut clock = Clock {
            unsure: None,
            newer: false,
            first: Some(now),
            last: now,
            not_before: Some(now + Duration::from_secs(3600)),
            empty: Some(now),
        };
        let long = |clock: &Clock| keeper.wait(clock).unwrap() > Duration::from_secs(3000);
        // As if the time to close it was over by now.
        clock.empty = now.checked_sub(Duration::from_secs(60)).or(clock.empty);
        assert!(long(&clock), "it goes round and round");
        clock.first = None;
        assert!(long(&clock), "it goes round and round");
        // Once it is saved, it is closed at once.
        clock.not_before = None;
        assert_eq!(keeper.wait(&clock), Some(Duration::ZERO));
    }
}
