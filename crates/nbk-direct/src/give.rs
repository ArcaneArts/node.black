//! Listening in our own networks, and giving to whoever may have it.
//!
//! Whoever connects has to have the half of a key that the server told us about, and
//! a permit that the server says yes to. Everybody else only learns that something
//! listens here. Whether a permit is no good, or this computer does not have what it
//! is for, sounds the same.

use crate::lease::{Lease, Leases};
use crate::networks::Place;
use crate::words::{Take, Tells, WHAT};
use crate::{Arriving, ROOM, tcp};
use nbk_core::Shown;
use nbk_link::link::{PIECE, start_with};
use nbk_link::words::Open;
use nbk_link::{Coming, Heard, Out, Pair, Side, Stream, shake};
use nbk_sync::{Held, Shelf};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::{JoinSet, spawn_blocking};
use tokio::time::{Instant, sleep, timeout};

/// How many can be connected at once, and how many of them before we know who they
/// are.
const CROWD: usize = 64;
const STRANGERS: usize = 16;
/// How long somebody may take to show who they are, and then to ask for something
/// that they may have.
const SHAKES: Duration = Duration::from_secs(5);
const ASKS: Duration = Duration::from_secs(10);
/// How long somebody may stay who asks for nothing.
const IDLE: Duration = Duration::from_secs(120);
/// How many things one of them can take at once.
const STREAMS: usize = 16;
/// How long to wait for the server to say whether somebody may have something.
const PATIENCE: Duration = Duration::from_secs(3);
/// How much is read from the disk at once.
const PART: usize = 512 << 10;
/// How long to wait for more of what is still arriving here.
const LOOKS: Duration = Duration::from_millis(30);
/// How often to say that we are waiting as well.
const WAITS: Duration = Duration::from_secs(1);
/// What everybody hears who gets nothing.
const NO: &str = "no";

/// What giving needs to know.
pub(crate) struct Gives {
    pub key: Pair,
    pub shelf: Shelf,
    pub leases: Arc<Leases>,
    pub arriving: Arriving,
}

/// Listens at each of these addresses. All of them have the same port: the one that
/// was asked for, or any other if somebody has that.
pub(crate) async fn listen(at: &[Place], port: u16) -> io::Result<Vec<TcpListener>> {
    let mut last = io::Error::from(io::ErrorKind::AddrNotAvailable);
    for port in [port, 0, 0, 0] {
        let mut all: Vec<TcpListener> = Vec::new();
        let mut taken = false;
        for one in at {
            let port = match all.first() {
                Some(first) => first.local_addr()?.port(),
                None => port,
            };
            match TcpListener::bind(SocketAddr::new(one.ip, port)).await {
                Ok(listener) => all.push(listener),
                Err(e) => {
                    // An address that went a moment ago keeps nobody from the others.
                    taken |= e.kind() == io::ErrorKind::AddrInUse;
                    last = e;
                }
            }
        }
        if !taken && !all.is_empty() {
            return Ok(all);
        }
    }
    Err(last)
}

/// Lets in whoever comes from the same network, until this is dropped.
pub(crate) async fn serve(all: Vec<TcpListener>, at: Vec<Place>, gives: Arc<Gives>) {
    let crowd = Arc::new(Semaphore::new(CROWD));
    let strangers = Arc::new(Semaphore::new(STRANGERS));
    let mut doors = JoinSet::new();
    for listener in all {
        let (at, gives) = (at.clone(), gives.clone());
        let (crowd, strangers) = (crowd.clone(), strangers.clone());
        doors.spawn(async move {
            let mut guests = JoinSet::new();
            loop {
                while guests.try_join_next().is_some() {}
                let Ok((socket, from)) = listener.accept().await else {
                    // Such as too many open files. It passes.
                    sleep(Duration::from_millis(200)).await;
                    continue;
                };
                // A router can bring somebody here from anywhere.
                let near = at.iter().any(|one| one.reaches(from.ip().to_canonical()));
                let place = crowd.clone().try_acquire_owned();
                let first = strangers.clone().try_acquire_owned();
                let (true, Ok(place), Ok(first)) = (near, place, first) else {
                    continue;
                };
                let gives = gives.clone();
                guests.spawn(async move {
                    let _place = place;
                    guest(socket, &gives, first).await;
                });
            }
        });
    }
    while doors.join_next().await.is_some() {}
}

/// Somebody connected.
async fn guest(socket: TcpStream, gives: &Arc<Gives>, first: OwnedSemaphorePermit) {
    let shaken = timeout(SHAKES, shake::answer(tcp::pipe(socket), &gives.key)).await;
    let Ok(Ok(Coming::Back(shaken))) = shaken else {
        return;
    };
    drop(first);
    let key = shaken.them.to_string();
    let (link, mut heard) = start_with(shaken, Side::Server, STREAMS, ROOM);
    let (known, busy) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicUsize::new(0)),
    );
    let mut giving = JoinSet::new();
    loop {
        while giving.try_join_next().is_some() {}
        let patience = if known.load(Ordering::Relaxed) {
            IDLE
        } else {
            ASKS
        };
        match timeout(patience, heard.recv()).await {
            Ok(Some(Heard::Opened(open, stream))) => {
                let shown = |permit| Shown {
                    permit,
                    key: key.clone(),
                };
                let Some(ask) = read(open) else {
                    stream.stop(NO);
                    continue;
                };
                let lease = gives.leases.show(shown(ask.permit));
                let (gives, known, busy) = (gives.clone(), known.clone(), busy.clone());
                busy.fetch_add(1, Ordering::Relaxed);
                giving.spawn(async move {
                    give(stream, ask.from, lease, &gives, &known).await;
                    busy.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Ok(Some(Heard::Said(_))) => {}
            Ok(None) => return,
            Err(_) if busy.load(Ordering::Relaxed) > 0 => {}
            Err(_) => return link.hang_up(),
        }
    }
}

fn read(open: Open) -> Option<Take> {
    let ours = open.what == WHAT;
    ours.then(|| serde_json::from_value(open.ask).ok())?
}

/// Gives one thing to somebody, for as long as they may have it.
async fn give(stream: Stream, from: u64, mut lease: Lease, gives: &Gives, known: &AtomicBool) {
    let Stream { out, mut into } = stream;
    out.because(NO);
    // First the server, and only then what is here. Otherwise the time this takes
    // would tell somebody without a permit whether there is something.
    let Some(blob) = lease.yes(PATIENCE).await else {
        return;
    };
    known.store(true, Ordering::Relaxed);
    let Some(held) = open(gives, &blob.id).await else {
        return;
    };
    let has = Tells {
        whole: held.is_whole(),
        have: held.bytes().unwrap_or(0),
    };
    if !has.whole && !gives.arriving.is_here(&blob.id) && has.have <= from {
        return;
    }
    let giving = async {
        out.note(&has).await.ok()?;
        pass(&out, held, (from, blob.bytes), &blob.id, &mut lease, gives).await?;
        out.end().await.ok()
    };
    // They say nothing more after they asked. Only that they had enough.
    let left = async {
        while into.next().await.is_ok_and(|it| it != nbk_link::Piece::End) {}
        into.stopped().await
    };
    tokio::select! {
        done = giving => if done.is_none() { return },
        _ = left => return,
    }
    // Both have said that nothing more comes, and only then letting go is quiet. Before
    // that it would overtake the end. Not longer than that, because there are only so many
    // places for each of them.
    let ended = async { while into.next().await.is_ok_and(|it| it != nbk_link::Piece::End) {} };
    let _ = timeout(PATIENCE, ended).await;
}

async fn open(gives: &Gives, hash: &str) -> Option<Held> {
    let (shelf, hash) = (gives.shelf.clone(), hash.to_owned());
    spawn_blocking(move || shelf.open(&hash)).await.ok()?
}

/// Sends everything from one place to another. Nothing if it had to stop.
async fn pass(
    out: &Out,
    mut held: Held,
    (mut at, end): (u64, u64),
    hash: &str,
    lease: &mut Lease,
    gives: &Gives,
) -> Option<()> {
    let mut part = vec![0; PART];
    let mut said = Instant::now();
    while at < end {
        // Reading waits for the disk, so it has a thread of its own.
        let most = PART.min(usize::try_from(end - at).unwrap_or(PART));
        let reading = spawn_blocking(move || {
            let read = held.read(at, &mut part[..most]);
            (read, held, part)
        });
        let (read, back, same) = reading.await.ok()?;
        (held, part) = (back, same);
        let read = read.ok()?;
        if read == 0 {
            if held.is_whole() {
                return None;
            }
            // It is still on its way here, or it was. A new try may have another file.
            if !gives.arriving.is_here(hash) || said.elapsed() > WAITS {
                held = open(gives, hash).await?;
                if !held.is_whole() && !gives.arriving.is_here(hash) {
                    return None;
                }
                lease.yes(PATIENCE).await?;
                let whole = held.is_whole();
                let have = held.bytes().ok()?;
                out.note(&Tells { whole, have }).await.ok()?;
                said = Instant::now();
            }
            sleep(LOOKS).await;
            continue;
        }
        for piece in part[..read].chunks(PIECE) {
            // Right before each of them, and also while they take nothing in: what waits
            // here does not go out any more once they may not have it.
            if !lease.counts() {
                lease.yes(PATIENCE).await?;
            }
            tokio::select! {
                biased;
                () = lease.ends() => return None,
                sent = out.send(piece) => sent.ok()?,
            }
        }
        at += read as u64;
        said = Instant::now();
    }
    Some(())
}
