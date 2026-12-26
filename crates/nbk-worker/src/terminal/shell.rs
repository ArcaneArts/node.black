//! One terminal with a shell in it. It is here for as long as the shell runs, also
//! while nobody looks. One device looks at a time, and a newer one takes its place.

use super::family::{Everybody, Family};
use super::past::{Past, Reader, Sequence};
use super::start::Start;
use crate::Result;
use nbk_link::terminal::{AHEAD, Said, Size, Tell};
use nbk_link::words::{Open, tidy};
use nbk_link::{Error as Line, In, Out, Piece, link};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

/// How much is read from a program at once.
const PIECE: usize = 16 << 10;
/// How long a program waits for somebody who does not say that they saw what it
/// printed. After that it goes on, and they get the end of it later.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long to listen to what a shell left behind once it is over.
const LAST_WORDS: Duration = Duration::from_millis(500);
/// How long to wait until they say that they know how it ended.
const KNOWN: Duration = Duration::from_secs(10);
/// How much of what is typed may wait.
const TYPED: usize = 16;

/// How a view of a terminal ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Left {
    /// The shell is over, and they know.
    Over,
    /// The shell is over, and nobody looked. Whoever comes back can still see it.
    OverUnseen,
    /// Somebody looks from another device now.
    Taken,
    /// The line broke, or the server let go of it. They may come back.
    Gone,
    /// They ended this one terminal, from inside it. Only it and what it started go.
    Done,
    /// Somebody or something ended it, and that is why. Everything of theirs here
    /// goes, because this is losing access or being cut off.
    Ended(String),
}

/// A shell that has ended.
#[derive(Debug, Clone)]
struct Over {
    code: Option<i32>,
    why: Option<String>,
}

#[derive(Debug, Default)]
struct State {
    past: Past,
    /// Which view is the newest. The others are over.
    view: u64,
    /// How far that one has seen.
    seen: u64,
    /// When it last said so.
    said: Option<Instant>,
    /// Since when nobody looks, and why: whether the server still holds it.
    away: Option<(Instant, bool)>,
    /// Everything before this was sent to somebody.
    shown: u64,
    title: String,
    over: Option<Over>,
    /// Whether whoever looks knows that it is over.
    known: bool,
}

/// A terminal.
pub(super) struct Shell {
    pub(super) id: String,
    /// Who asked for it, and for what.
    pub(super) open: Open,
    /// Whether they had all of this computer when it began.
    pub(super) full: bool,
    pub(super) family: Arc<Family>,
    state: Mutex<State>,
    /// Counts up whenever something is different.
    news: watch::Sender<u64>,
    /// Whoever reads from the program waits here for whoever looks.
    room: Condvar,
    typed: mpsc::Sender<Vec<u8>>,
    screen: Mutex<Box<dyn MasterPty + Send>>,
}

/// Somebody looks at a terminal. When this is dropped, for whatever reason, nobody
/// does, unless another view took its place.
struct Looking<'a>(&'a Shell, u64);

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        let mut state = hold(&self.0.state);
        if state.view == self.1 {
            state.away = Some((Instant::now(), false));
        }
        drop(state);
        self.0.tell();
    }
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pty(size: Size) -> PtySize {
    let Size { rows, cols } = size.sane();
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// What a program calls itself, if this says so.
fn title(sequence: &Sequence<'_>) -> Option<String> {
    let Sequence::Long(b']', held) = sequence else {
        return None;
    };
    let title = held
        .strip_prefix(b"0;")
        .or_else(|| held.strip_prefix(b"2;"));
    title.map(|title| tidy(&String::from_utf8_lossy(title)))
}

impl State {
    /// Whether the program has to wait until more was seen.
    fn is_full(&self) -> bool {
        self.away.is_none()
            && self.over.is_none()
            && self.past.end().saturating_sub(self.seen) >= AHEAD
            && self.said.is_some_and(|said| said.elapsed() < PATIENCE)
    }
}

impl Shell {
    /// Starts one. Nobody looks at it yet.
    pub(super) fn start(
        id: String,
        open: Open,
        full: bool,
        start: Start,
        size: Size,
    ) -> Result<Arc<Self>> {
        let wrong = |e: &dyn std::fmt::Display| format!("a terminal cannot be started: {e}");
        let pair = native_pty_system()
            .openpty(pty(size))
            .map_err(|e| wrong(&e))?;
        let mut command = CommandBuilder::from_argv(start.args);
        command.env_clear();
        start
            .env
            .iter()
            .for_each(|(name, is)| command.env(name, is));
        command.cwd(start.folder);
        let mut from = pair.master.try_clone_reader().map_err(|e| wrong(&e))?;
        let mut to = pair.master.take_writer().map_err(|e| wrong(&e))?;
        let child = pair.slave.spawn_command(command);
        let mut child = child.map_err(|e| wrong(&e))?;
        drop(pair.slave);
        let (typed, mut types) = mpsc::channel::<Vec<u8>>(TYPED);
        let it = Arc::new(Self {
            family: Arc::new(Family::new(child.process_id().unwrap_or(0), &id)),
            id,
            open,
            full,
            state: Mutex::new(State {
                away: Some((Instant::now(), false)),
                ..State::default()
            }),
            news: watch::Sender::new(0),
            room: Condvar::new(),
            typed,
            screen: Mutex::new(pair.master),
        });
        std::thread::spawn(move || {
            // Letting go of this types a new line. By then everything has ended, see
            // `end`, or that would run whatever stands there.
            while let Some(bytes) = types.blocking_recv() {
                if to.write_all(&bytes).and_then(|()| to.flush()).is_err() {
                    break;
                }
            }
            while types.blocking_recv().is_some() {}
        });
        let listening = Arc::downgrade(&it);
        let (done, heard_all) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let _done = done;
            let (mut piece, mut reader) = (vec![0; PIECE], Reader::default());
            while let Ok(long @ 1..) = from.read(&mut piece) {
                let Some(it) = listening.upgrade() else { break };
                it.heard(&piece[..long], &mut reader);
            }
        });
        let waiting = Arc::downgrade(&it);
        std::thread::spawn(move || {
            let ended = child.wait();
            // Something it left running can hold this open for ever.
            let _ = heard_all.recv_timeout(LAST_WORDS);
            let Some(it) = waiting.upgrade() else { return };
            let (code, why) = match ended {
                Ok(status) => match status.signal() {
                    Some(signal) => (None, Some(format!("it was ended: {}", tidy(signal)))),
                    None => (Some(status.exit_code() as i32), None),
                },
                Err(e) => (None, Some(e.to_string())),
            };
            hold(&it.state).over.get_or_insert(Over { code, why });
            it.tell();
        });
        Ok(it)
    }

    fn tell(&self) {
        self.news.send_modify(|news| *news = news.wrapping_add(1));
        self.room.notify_all();
    }

    /// The program printed something. Waits while whoever looks is far behind.
    fn heard(&self, bytes: &[u8], reader: &mut Reader) {
        let mut state = hold(&self.state);
        state.past.push(bytes);
        for byte in bytes {
            if let Some(title) = reader.read(*byte).as_ref().and_then(title) {
                state.title = title;
            }
        }
        drop(state);
        self.tell();
        let mut state = hold(&self.state);
        while state.is_full() {
            let waited = self.room.wait_timeout(state, PATIENCE / 4);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Whether the shell has ended.
    pub(super) fn is_over(&self) -> bool {
        hold(&self.state).over.is_some()
    }

    /// Since when nobody looks, and whether the server still holds it.
    pub(super) fn away(&self) -> Option<(Instant, bool)> {
        hold(&self.state).away
    }

    fn resize(&self, size: Size) {
        // One that is over has none, and that is fine.
        let _ = hold(&self.screen).resize(pty(size));
    }

    /// Ends it with everything it started, and comes back when that is done.
    pub(super) fn end(&self, why: &str) {
        self.family.end();
        let mut state = hold(&self.state);
        state.over.get_or_insert(Over {
            code: None,
            why: Some(why.to_owned()),
        });
        drop(state);
        self.tell();
    }

    /// Shows it to somebody for as long as they look. `have` is how much of it they
    /// have already.
    pub(super) async fn show(
        &self,
        out: &Out,
        into: &mut In,
        size: Size,
        have: Option<u64>,
        away: bool,
    ) -> Result<Left> {
        let (view, quiet) = {
            let mut state = hold(&self.state);
            if away && state.away.is_none_or(|(_, held)| held) {
                return Err("somebody is looking at it already".into());
            }
            state.view += 1;
            state.seen = have.unwrap_or_default();
            state.said = Some(Instant::now());
            state.away = away.then(|| (Instant::now(), true));
            (state.view, state.shown)
        };
        let _looking = Looking(self, view);
        // Whoever looked before hears that they are not the one any more.
        self.tell();
        if !away {
            self.resize(size);
        }
        let open = Said::Open {
            id: Some(self.id.clone()),
            quiet,
        };
        Ok(match out.note(&open).await {
            Ok(()) => tokio::select! {
                left = self.prints(out, view, have) => left,
                left = self.hears(out, into, view) => left,
            },
            Err(e) => left(e),
        })
    }

    /// Sends what is printed, as fast as it is seen.
    async fn prints(&self, out: &Out, view: u64, have: Option<u64>) -> Left {
        enum Next {
            Taken,
            Title(String),
            Jump(u64, String),
            Bytes(Vec<u8>),
            /// And whether anybody saw it.
            Over(Over, bool),
            Nothing,
        }
        let mut news = self.news.subscribe();
        // Somebody with nothing begins at zero, and that is where a new one is.
        let (mut at, mut title) = (have.unwrap_or(0), String::new());
        let mut first = have.is_none();
        loop {
            news.borrow_and_update();
            let next = {
                let mut state = hold(&self.state);
                let far = at.saturating_sub(state.seen) >= AHEAD;
                if state.view != view {
                    Next::Taken
                } else if state.title != title {
                    title.clone_from(&state.title);
                    Next::Title(title.clone())
                } else if state.away.is_some() {
                    match state.over.clone() {
                        Some(over) => Next::Over(over, false),
                        None => Next::Nothing,
                    }
                } else if !state.past.has(at) || (first && state.past.begin().0 != at) {
                    let (from, first) = state.past.begin();
                    (at, state.seen) = (from, from);
                    Next::Jump(from, first)
                } else if at < state.past.end() && !far {
                    let bytes = state.past.read(at, link::PIECE);
                    at += bytes.len() as u64;
                    state.shown = state.shown.max(at);
                    Next::Bytes(bytes)
                } else if let Some(over) = state.over.clone().filter(|_| at == state.past.end()) {
                    Next::Over(over, true)
                } else {
                    Next::Nothing
                }
            };
            let sent = match next {
                Next::Taken => return Left::Taken,
                Next::Title(title) => out.note(&Said::Title(title)).await,
                Next::Jump(from, first) => out.note(&Said::Jump { from, first }).await,
                Next::Bytes(bytes) => {
                    first = false;
                    out.send(&bytes).await
                }
                Next::Over(Over { code, why }, seen) => {
                    let _ = out.note(&Said::Over { code, why }).await;
                    let known = async {
                        while !hold(&self.state).known {
                            let _ = news.changed().await;
                        }
                    };
                    // If nobody says so, whoever comes back hears it once more.
                    let known = seen && timeout(KNOWN, known).await.is_ok();
                    let _ = out.end().await;
                    return if known { Left::Over } else { Left::OverUnseen };
                }
                Next::Nothing => {
                    let _ = news.changed().await;
                    Ok(())
                }
            };
            if sent.is_err() {
                // The other direction hears why.
                return std::future::pending().await;
            }
        }
    }

    /// Takes in what is typed, and what they say about their side.
    async fn hears(&self, out: &Out, into: &mut In, view: u64) -> Left {
        loop {
            match into.next().await {
                Ok(Piece::Bytes(bytes)) => {
                    if self.typed.send(bytes.to_vec()).await.is_err() {
                        // Nobody reads any more. How it ended comes from there.
                        return std::future::pending().await;
                    }
                }
                Ok(Piece::Note(note)) => {
                    let Ok(tell) = serde_json::from_value(note) else {
                        // A newer program may say more than we know.
                        continue;
                    };
                    if let Tell::Echo(what) = tell {
                        if let Err(e) = out.note(&Said::Echo(what)).await {
                            return left(e);
                        }
                        continue;
                    }
                    let mut state = hold(&self.state);
                    if state.view != view {
                        return Left::Taken;
                    }
                    match tell {
                        Tell::Echo(_) => {}
                        Tell::Known {} => state.known = state.over.is_some(),
                        Tell::End {} => return Left::Done,
                        Tell::Seen(seen) => {
                            // Nobody has seen what was not printed yet.
                            state.seen = state.seen.max(seen.min(state.past.end()));
                            state.said = Some(Instant::now());
                        }
                        Tell::Away {} => state.away = Some((Instant::now(), true)),
                        Tell::Size(size) => {
                            drop(state);
                            self.resize(size);
                        }
                    }
                    self.tell();
                }
                // There is no end of what is typed in a terminal. They can still go,
                // or be cut off.
                Ok(Piece::End) => return left(into.stopped().await),
                Err(e) => return left(e),
            }
        }
    }
}

/// What it means that a stream is over.
pub(super) fn left(e: Line) -> Left {
    match e {
        // These come from somebody who decided it.
        Line::Stopped(why) | Line::Bye(why) => Left::Ended(tidy(&why)),
        _ => Left::Gone,
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if self.family.look(&Everybody::now()) > 0 && !self.is_over() {
            self.family.end();
        }
    }
}
