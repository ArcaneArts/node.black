//! Finding somebody in the same network who has something, and taking it.
//!
//! All of this is on top of the server and never in place of it. Whatever does not
//! work here within a moment is left, and remembered for a while, so that the next
//! file does not wait for the same thing.

use crate::networks::{Place, within};
use crate::words::{Take, Tells, WHAT};
use crate::{Inner, ROOM, clock, hold, tcp};
use bytes::Bytes;
use nbk_core::op::{Answer, Ask, Near, PieceHashes};
use nbk_core::{Giver, NodeId, Request};
use nbk_driver::Blob;
use nbk_link::link::start_with;
use nbk_link::words::{Open, Who};
use nbk_link::{Link, Pair, Piece, Public, Side, Stream, shake};
use std::collections::{HashMap, VecDeque};
use std::io::{self, ErrorKind, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};

/// How long somebody may take to answer at all. In the same room that is a
/// thousandth of it, and a firewall that swallows everything never does.
const CONNECTS: Duration = Duration::from_millis(1200);
/// How long they may take to say whether they have something. They ask the server
/// first.
const SAYS: Duration = Duration::from_secs(4);
/// After this long, the next one is asked as well.
const NEXT: Duration = Duration::from_millis(250);
/// How long nothing at all may come.
const SILENT: Duration = Duration::from_secs(4);
/// How long somebody may say that they are waiting too.
const WAITING: Duration = Duration::from_secs(30);
/// How long a line may stay open that nobody uses.
const IDLE: Duration = Duration::from_secs(60);
/// How long somebody is left alone who could not be reached, was too slow, or gave
/// something wrong.
const AWAY: Duration = Duration::from_secs(5 * 60);
const WRONG: Duration = Duration::from_secs(30 * 60);
/// How many pieces wait here for whoever writes them down.
const PIECES: usize = 64;
/// Slower than this many bytes a second is too slow, if nobody knows how fast the
/// server is.
const SLOW: u64 = 1 << 20;
/// How long to look before anybody is called slow.
const LOOKS: Duration = Duration::from_secs(3);
/// Whoever is waiting for more too is as slow as where it comes from, and nobody can
/// say how slow that is. Below this in [`WAITING`] they only say so.
const TRICKLE: u64 = 32 << 10;

/// The ways to others, and what we know about them.
#[derive(Default)]
pub(crate) struct Ways {
    lines: Mutex<HashMap<Public, Line>>,
    /// Whom to leave alone until when.
    not: Mutex<HashMap<Public, Duration>>,
    /// How many bytes a second come from the server, the last time that could be seen.
    server: AtomicU64,
}

/// A line to somebody. Everybody who wants it at once waits for the same one.
#[derive(Clone, Default)]
struct Line {
    link: Arc<tokio::sync::Mutex<Option<Link>>>,
    used: Arc<Mutex<Option<Instant>>>,
}

impl Ways {
    /// Forgets who could not be reached. For when the networks are other ones.
    pub fn forget(&self) {
        hold(&self.not).clear();
    }

    /// Hangs up everywhere.
    pub fn hang_up(&self) {
        hold(&self.lines).clear();
    }

    /// Hangs up where nobody took anything for a while.
    pub fn tidy(&self) {
        hold(&self.lines).retain(|_, line| {
            let used = *hold(&line.used);
            // Somebody has it right now, or is about to.
            Arc::strong_count(&line.link) > 1 || used.is_none_or(|at| at.elapsed() < IDLE)
        });
        hold(&self.not).retain(|_, until| clock::now() < *until);
    }

    fn leave(&self, who: Public, long: Duration) {
        hold(&self.not).insert(who, clock::now() + long);
    }

    fn is_left(&self, who: &Public) -> bool {
        let not = hold(&self.not);
        not.get(who).is_some_and(|until| clock::now() < *until)
    }

    /// The server gave so many bytes in this time.
    fn server_gave(&self, bytes: u64, took: Duration) {
        if bytes >= 4 << 20 {
            self.server.store(pace(bytes, took), Ordering::Relaxed);
        }
    }

    /// Below this it is better to ask the server.
    fn least(&self) -> u64 {
        match self.server.load(Ordering::Relaxed) {
            0 => SLOW,
            known => known / 2,
        }
    }
}

fn pace(bytes: u64, took: Duration) -> u64 {
    let took = took.as_micros().max(1);
    u64::try_from(u128::from(bytes) * 1_000_000 / took).unwrap_or(u64::MAX)
}

/// The line to somebody, new or from before.
async fn line_to(
    ways: &Ways,
    me: &Pair,
    them: Public,
    at: Vec<std::net::SocketAddr>,
) -> Option<(Link, Line)> {
    let line = hold(&ways.lines).entry(them).or_default().clone();
    let mut link = line.link.lock().await;
    *hold(&line.used) = Some(Instant::now());
    if let Some(link) = link.as_ref().filter(|link| link.is_over().is_none()) {
        return Some((link.clone(), line.clone()));
    }
    // Somebody waited here for the same thing, and it did not work.
    if ways.is_left(&them) {
        return None;
    }
    let mut tries = JoinSet::new();
    for at in at {
        let me = me.clone();
        tries.spawn(async move {
            let connects = async {
                let socket = TcpStream::connect(at).await.ok()?;
                shake::come_back(tcp::pipe(socket), &me, &them).await.ok()
            };
            timeout(CONNECTS, connects).await.ok()?
        });
    }
    while let Some(tried) = tries.join_next().await {
        if let Ok(Some(shaken)) = tried {
            let (new, _) = start_with(shaken, Side::Computer, 0, ROOM);
            *link = Some(new.clone());
            return Some((new, line.clone()));
        }
    }
    *link = None;
    ways.leave(them, AWAY);
    None
}

/// Somebody who has it.
struct Found {
    who: Public,
    stream: Stream,
    /// Whether they have all of it. Otherwise they are waiting for more too.
    whole: bool,
    /// Nobody hangs up as long as this is there.
    line: Line,
}

/// Asks one of them.
async fn ask(it: Arc<Inner>, at: Vec<Place>, giver: Giver, from: u64) -> Option<Found> {
    let who = Public::parse(&giver.key)?;
    let (link, line) = line_to(&it.ways, &it.key, who, within(&at, &giver.at)).await?;
    let take = Take {
        permit: giver.permit,
        from,
    };
    let open = Open {
        what: WHAT.into(),
        who: Who::default(),
        ask: serde_json::to_value(take).ok()?,
    };
    let says = async {
        let mut stream = link.open(&open).await.ok()?;
        stream.out.end().await.ok()?;
        let has = stream.into.note::<Tells>().await.ok()??;
        Some((stream, has))
    };
    let (stream, has) = timeout(SAYS, says).await.ok()??;
    let whole = has.whole;
    // They began after us, and could be waiting for us.
    (whole || !giver.whole).then_some(Found {
        who,
        stream,
        whole,
        line,
    })
}

/// Finds the first who has it, in this order and without waiting long for anybody.
/// Whoever is left over can be asked later.
async fn find(
    it: Arc<Inner>,
    mut left: VecDeque<Giver>,
    from: u64,
) -> Option<(Found, VecDeque<Giver>)> {
    let at = it.networks();
    left.retain(|one| Public::parse(&one.key).is_some_and(|who| !it.ways.is_left(&who)));
    let mut tries = JoinSet::new();
    let mut asked: HashMap<tokio::task::Id, Giver> = HashMap::new();
    loop {
        if let Some(one) = left.pop_front() {
            let task = tries.spawn(ask(it.clone(), at.clone(), one.clone(), from));
            asked.insert(task.id(), one);
        }
        tokio::select! {
            done = tries.join_next_with_id() => match done {
                None if left.is_empty() => return None,
                None => {}
                Some(Ok((id, found))) => {
                    asked.remove(&id);
                    if let Some(found) = found {
                        // Those who had no time to answer are still worth asking.
                        left.extend(asked.into_values());
                        return Some((found, left));
                    }
                }
                Some(Err(e)) => drop(asked.remove(&e.id())),
            },
            () = sleep(NEXT), if !left.is_empty() => {}
        }
    }
}

/// Passes on what comes, and stops if it takes too long.
async fn pump(found: Found, it: Arc<Inner>, to: mpsc::Sender<io::Result<Bytes>>) {
    let used = found.line.used.clone();
    if let Some(why) = pass_on(found, &it.ways, &to).await {
        let _ = to.send(Err(why.into())).await;
    }
    *hold(&used) = Some(Instant::now());
}

/// Gives why it ended, unless nobody wants to know.
async fn pass_on(
    found: Found,
    ways: &Ways,
    to: &mpsc::Sender<io::Result<Bytes>>,
) -> Option<ErrorKind> {
    let Found {
        who,
        mut stream,
        whole,
        line: _line,
    } = found;
    let (mut bytes, mut waited) = (0_u64, Duration::ZERO);
    let mut last = Instant::now();
    loop {
        let began = Instant::now();
        let next = tokio::select! {
            next = timeout(SILENT, stream.into.next()) => next,
            // Nobody wants it any more.
            () = to.closed() => return None,
        };
        waited += began.elapsed();
        match next {
            Ok(Ok(Piece::Bytes(some))) => {
                bytes += some.len() as u64;
                to.send(Ok(some)).await.ok()?;
                last = Instant::now();
            }
            // They are waiting too.
            Ok(Ok(Piece::Note(_))) if last.elapsed() < WAITING => {}
            // The end is only the end if it is all there. Whoever reads it knows.
            Ok(Ok(_)) => return Some(ErrorKind::UnexpectedEof),
            Ok(Err(_)) => return Some(ErrorKind::ConnectionAborted),
            Err(_) => {
                // Perhaps they sleep, and nobody told us.
                ways.leave(who, AWAY);
                return Some(ErrorKind::TimedOut);
            }
        }
        let (long, least) = match whole {
            true => (LOOKS, ways.least()),
            false => (WAITING, TRICKLE),
        };
        if waited > long {
            if pace(bytes, waited) < least {
                ways.leave(who, AWAY);
                return Some(ErrorKind::TimedOut);
            }
            (bytes, waited) = (0, Duration::ZERO);
        }
    }
}

/// What comes from somebody, for a thread that may wait.
struct Reading {
    from: mpsc::Receiver<io::Result<Bytes>>,
    piece: Bytes,
}

impl Read for Reading {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.piece.is_empty() {
            match self.from.blocking_recv() {
                Some(piece) => self.piece = piece?,
                None => return Ok(0),
            }
        }
        let most = self.piece.len().min(into.len());
        into[..most].copy_from_slice(&self.piece.split_to(most));
        Ok(most)
    }
}

/// Looks for one file, until this is dropped.
pub(crate) struct Taking {
    it: Arc<Inner>,
    node: NodeId,
    blob: Blob,
    piece: u64,
    left: VecDeque<Giver>,
    /// Where we were when we last asked the server who has it.
    asked_at: Option<u64>,
    hashes: Vec<String>,
    last: Option<Public>,
    _arriving: crate::Arrives,
}

impl Taking {
    /// Asks the server who has it. Nothing if this way is of no use right now.
    pub fn begin(it: &Arc<Inner>, node: &NodeId, blob: &Blob) -> Option<Self> {
        let mut new = Self::new(it, node, blob);
        new.ask_who()?;
        Some(new)
    }

    /// Nobody else is there, and it comes from the server. It only hears that, without
    /// anybody waiting for it, so that whoever comes in the middle can follow.
    pub fn alone(it: &Arc<Inner>, node: &NodeId, blob: &Blob) -> Self {
        let near = Near {
            r#ref: node.clone().into(),
            hash: blob.id.clone(),
        };
        let server = it.server.clone();
        it.runtime.spawn_blocking(move || {
            let _ = server.run(Request::from(nbk_core::Op::from(near)));
        });
        Self::new(it, node, blob)
    }

    fn new(it: &Arc<Inner>, node: &NodeId, blob: &Blob) -> Self {
        // Before the server tells others that we are looking for it.
        let arriving = it.arriving.begin(&blob.id);
        Self {
            it: it.clone(),
            node: node.clone(),
            blob: blob.clone(),
            piece: 0,
            left: VecDeque::new(),
            asked_at: None,
            hashes: Vec::new(),
            last: None,
            _arriving: arriving,
        }
    }

    fn run<A: Ask>(&self, ask: A) -> Option<A::Answer> {
        let answer: Answer = self.it.server.run(Request::from(ask.into())).ok()?;
        A::answer(answer)
    }

    fn ask_who(&mut self) -> Option<()> {
        let found = self.run(Near {
            r#ref: self.node.clone().into(),
            hash: self.blob.id.clone(),
        })?;
        self.piece = found.piece;
        self.left = found.from.into();
        Some(())
    }
}

impl nbk_sync::Near for Taking {
    fn piece(&self) -> u64 {
        self.piece
    }

    fn hash(&mut self, piece: u64) -> Option<String> {
        if self.blob.bytes <= self.piece {
            return (piece == 0).then(|| self.blob.id.clone());
        }
        let piece = usize::try_from(piece).ok()?;
        let mut nothing = 0;
        while self.hashes.len() <= piece {
            let more = self.run(PieceHashes {
                r#ref: self.node.clone().into(),
                hash: self.blob.id.clone(),
                after: self.hashes.len() as u64,
            })?;
            nothing = if more.hashes.is_empty() {
                nothing + 1
            } else {
                0
            };
            self.hashes.extend(more.hashes);
            if self.hashes.len() <= piece && (!more.more || nothing > 2) {
                return None;
            }
        }
        self.hashes.get(piece).cloned()
    }

    fn next(&mut self, from: u64) -> Option<nbk_core::Bytes> {
        loop {
            if self.left.is_empty() {
                // Once more if somebody helped since, because by now others may have it.
                if self.asked_at.is_some_and(|at| from <= at) {
                    return None;
                }
                if self.asked_at.is_some() {
                    self.ask_who()?;
                }
                self.asked_at = Some(from);
                if self.left.is_empty() {
                    return None;
                }
            }
            self.asked_at.get_or_insert(from);
            let left = std::mem::take(&mut self.left);
            let (done, wait) = std::sync::mpsc::sync_channel(1);
            let finding = find(self.it.clone(), left, from);
            self.it.runtime.spawn(async move {
                let _ = done.send(finding.await);
            });
            let Some((found, left)) = wait.recv().ok()? else {
                continue;
            };
            self.left = left;
            self.last = Some(found.who);
            let (to, from) = mpsc::channel(PIECES);
            self.it.runtime.spawn(pump(found, self.it.clone(), to));
            let piece = Bytes::new();
            return Some(Box::new(Reading { from, piece }));
        }
    }

    fn lied(&mut self) {
        if let Some(who) = self.last {
            self.it.ways.leave(who, WRONG);
        }
    }
}

/// Reads from the server, and notes how fast that is. All of the time counts, also what
/// this computer needs itself. From others only the waiting does. So when in doubt they
/// are not taken for slow.
pub(crate) struct Measured {
    it: Arc<Inner>,
    from: nbk_core::Bytes,
    bytes: u64,
    began: Instant,
}

impl Measured {
    pub fn new(it: &Arc<Inner>, from: nbk_core::Bytes) -> Self {
        Self {
            it: it.clone(),
            from,
            bytes: 0,
            began: Instant::now(),
        }
    }
}

impl Read for Measured {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(into)?;
        self.bytes += read as u64;
        Ok(read)
    }
}

impl Drop for Measured {
    fn drop(&mut self) {
        let took = self.began.elapsed();
        self.it.ways.server_gave(self.bytes, took);
    }
}
