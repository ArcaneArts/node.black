//! Computers in the same network pass files straight to each other.
//!
//! [`Direct`] stands between a [`Device`](nbk_sync::Device) and its
//! [`Server`]. Everything goes through to the server as before. Only before a large
//! file is read from there, it looks for somebody nearer who has it, and it gives to
//! others what they may have. `docs/DESIGN.md` has the whole of it, under "Straight
//! from the next desk".
//!
//! - **Who has what, and who may have it, the server says.** Here is only the way
//!   between two computers: [Noise](nbk_link::shake), with a key that is made anew at
//!   every start and that only the server hands around.
//! - **It listens in private networks alone,** and only while the server says that
//!   somebody else is there. In a café by yourself, nothing is open.
//! - **Nobody else is ever asked.** No broadcast, no name in the network, no server on
//!   the internet.
//! - **It is never in the way.** Whoever does not answer in a second is left for some
//!   minutes, and the server has everything as it always did.

mod clock;
mod give;
mod lease;
mod networks;
mod take;
mod tcp;
mod words;

pub use networks::{Place, here};

use give::Gives;
use lease::Leases;
use nbk_core::op::{self, Answer, Meet, Read, Watch};
use nbk_core::{Bytes, Contents, Error, Event, Met, NodeId, Request, Result};
use nbk_driver::Blob;
use nbk_link::Pair;
use nbk_sync::{Near, Server, Shelf};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use take::{Measured, Taking, Ways};
use tokio::runtime::Handle;
use tokio::task::{AbortHandle, spawn_blocking};
use tokio::time::sleep;

/// Where it listens, if nobody else on this computer has that already. For whoever
/// has to say it to a firewall.
pub const PORT: u16 = 4746;
/// Files below this come from the server as they always did. Asking around takes
/// about as long as to send them. `docs/SPEED.md` has what was measured.
pub const LEAST: u64 = 256 << 10;

/// How much one stream may have on its way. More than in `nbk-link`, because a whole
/// film goes through, and it may be over a slow kind of air.
const ROOM: usize = 1 << 20;
/// How often to say where we are.
pub const OFTEN: Duration = Duration::from_secs(30);
/// How often to look whether the networks are other ones by now.
const LOOKS: Duration = Duration::from_secs(5);
/// How long to wait with a server that does not know any of this.
const OLD: Duration = Duration::from_secs(60 * 60);

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hears where this computer listens.
pub type Tell = Arc<dyn Fn(&[SocketAddr]) + Send + Sync>;

/// What this is made of.
pub struct Setup {
    /// The way to the server.
    pub server: Arc<dyn Server>,
    /// Where the work happens. Threads that wait for an answer are never in it.
    pub runtime: Handle,
    /// Whether to do any of this. See [`Direct::turn`].
    pub on: bool,
    /// The networks this computer is in: [`here`], or something else in a test.
    pub networks: Arc<dyn Fn() -> Vec<Place> + Send + Sync>,
    /// The smallest file worth asking around for: [`LEAST`].
    pub least: u64,
    /// The first port to try: [`PORT`].
    pub port: u16,
    /// How often to say where this computer is: [`OFTEN`].
    pub often: Duration,
    /// Hears where this computer listens, whenever that is different. Nowhere is an
    /// empty list.
    pub tell: Tell,
}

/// How it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    /// Whether it is on here.
    pub on: bool,
    /// Whether an Admin turned it off for everybody.
    pub off_for_all: bool,
    /// Where it listens right now.
    pub listens: Vec<SocketAddr>,
}

pub(crate) struct Inner {
    server: Arc<dyn Server>,
    runtime: Handle,
    /// Who we are in this. Nobody has to know it again after a start.
    key: Pair,
    networks: Arc<dyn Fn() -> Vec<Place> + Send + Sync>,
    least: u64,
    port: u16,
    often: Duration,
    tell: Tell,
    now: Mutex<Now>,
    changed: tokio::sync::Notify,
    ways: Ways,
    arriving: Arriving,
}

#[derive(Default)]
struct Now {
    state: State,
    /// Whether somebody else was in the same network the last time.
    near: bool,
    /// Do not wait before saying again where we are.
    soon: bool,
    /// Ends the work.
    works: Option<AbortHandle>,
}

/// The way to the server, and past it.
pub struct Direct {
    it: Arc<Inner>,
}

/// What is on its way to this computer right now, by its hash.
#[derive(Clone, Default)]
pub(crate) struct Arriving(Arc<Mutex<HashMap<String, Coming>>>);

#[derive(Default)]
struct Coming {
    times: usize,
    /// Where it is on the server, if that has not heard yet that it comes here.
    untold: Option<NodeId>,
}

/// Something is on its way for as long as this is there.
pub(crate) struct Arrives {
    of: Arriving,
    hash: String,
}

impl Arriving {
    fn begin(&self, hash: &str) -> Arrives {
        hold(&self.0).entry(hash.to_owned()).or_default().times += 1;
        Arrives {
            of: self.clone(),
            hash: hash.to_owned(),
        }
    }

    /// The same, while nobody else is there.
    fn alone(&self, node: &NodeId, hash: &str) -> Arrives {
        let arrives = self.begin(hash);
        if let Some(coming) = hold(&self.0).get_mut(hash) {
            coming.untold = Some(node.clone());
        }
        arrives
    }

    /// What the server has not heard of, once.
    fn untold(&self) -> Vec<(NodeId, String)> {
        let mut all = hold(&self.0);
        let untold = |(hash, it): (&String, &mut Coming)| Some((it.untold.take()?, hash.clone()));
        all.iter_mut().filter_map(untold).collect()
    }

    pub fn is_here(&self, hash: &str) -> bool {
        hold(&self.0).contains_key(hash)
    }
}

impl Drop for Arrives {
    fn drop(&mut self) {
        let mut all = hold(&self.of.0);
        if let Some(left) = all.get_mut(&self.hash) {
            left.times -= 1;
            if left.times == 0 {
                all.remove(&self.hash);
            }
        }
    }
}

impl Direct {
    /// Stands in front of a server. It does nothing until a device
    /// [begins to work](Server::shelf) with it.
    pub fn new(setup: Setup) -> Result<Self> {
        let state = State {
            on: setup.on,
            ..State::default()
        };
        Ok(Self {
            it: Arc::new(Inner {
                server: setup.server,
                runtime: setup.runtime,
                key: Pair::new().map_err(|e| Error::broken(e.to_string()))?,
                networks: setup.networks,
                least: setup.least,
                port: setup.port,
                often: setup.often,
                tell: setup.tell,
                now: Mutex::new(Now {
                    state,
                    ..Now::default()
                }),
                changed: tokio::sync::Notify::new(),
                ways: Ways::default(),
                arriving: Arriving::default(),
            }),
        })
    }

    /// Turns it on or off on this computer. Off, it neither listens nor asks, and what
    /// is on its way ends at once and comes from the server.
    pub fn turn(&self, on: bool) {
        {
            let mut now = hold(&self.it.now);
            (now.state.on, now.soon) = (on, true);
        }
        if !on {
            self.it.ways.hang_up();
        }
        self.it.changed.notify_one();
    }

    /// How it is doing.
    pub fn state(&self) -> State {
        hold(&self.it.now).state.clone()
    }
}

/// Whoever is let in, for as long as this is there.
struct Listens {
    at: Vec<Place>,
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Listens {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Inner {
    fn networks(&self) -> Vec<Place> {
        (self.networks)()
    }

    /// Says where we are, and hears whether somebody else is there.
    async fn meet(self: &Arc<Self>, at: &[Place], port: Option<u16>) -> Result<Met> {
        let ask = Meet {
            key: self.key.public().to_string(),
            at: at.iter().map(Place::to_string).collect(),
            port,
        };
        let server = self.server.clone();
        let done = spawn_blocking(move || server.run(Request::from(nbk_core::Op::from(ask))));
        match done.await.unwrap_or_else(|_| Err(gone()))? {
            Answer::Meet(met) => Ok(met),
            _ => Err(Error::broken("asked who is there and heard something else")),
        }
    }

    /// Somebody else is there now. The server hears what is already on its way here, or
    /// it would take us for one of those who began after them, and nobody waits for
    /// those. This is before anybody can find us.
    async fn no_longer_alone(self: &Arc<Self>) {
        // Whatever begins from here on says so by itself.
        hold(&self.now).near = true;
        let it = self.clone();
        let says = move || {
            for (node, hash) in it.arriving.untold() {
                let r#ref = node.into();
                let near = nbk_core::Op::from(op::Near { r#ref, hash });
                let _ = it.server.run(Request::from(near));
            }
        };
        let _ = spawn_blocking(says).await;
    }

    fn say(&self, listens: Vec<SocketAddr>) {
        let mut now = hold(&self.now);
        if now.state.listens != listens {
            now.state.listens.clone_from(&listens);
            drop(now);
            (self.tell)(&listens);
        }
    }

    /// Goes on for as long as the device works.
    async fn work(self: Arc<Self>, shelf: Shelf) {
        // Whatever ends this, nothing is open after it.
        struct Closes(Arc<Inner>);
        impl Drop for Closes {
            fn drop(&mut self) {
                hold(&self.0.now).near = false;
                self.0.ways.hang_up();
                self.0.say(vec![]);
            }
        }
        let _closes = Closes(self.clone());
        let leases = Leases::new(self.server.clone());
        let asking = leases.clone().keep_asking();
        let gives = Arc::new(Gives {
            key: self.key.clone(),
            shelf: shelf.clone(),
            leases: leases.clone(),
            arriving: self.arriving.clone(),
        });
        let looking = async {
            let mut listens: Option<Listens> = None;
            let mut before: Vec<Place> = Vec::new();
            let mut next = Duration::ZERO;
            // The last thing the server heard was that we are somewhere.
            let mut there = false;
            // At first it looks often, so that the first files already come from others.
            let mut nap = Duration::from_millis(100);
            loop {
                let (on, soon) = {
                    let mut now = hold(&self.now);
                    (now.state.on, std::mem::take(&mut now.soon))
                };
                let on = on && !shelf.rests();
                let at = if on { self.networks() } else { Vec::new() };
                let moved = at != before;
                if moved {
                    self.ways.forget();
                    self.ways.hang_up();
                    if listens.as_ref().is_some_and(|one| one.at != at) {
                        listens = None;
                        self.say(vec![]);
                    }
                    before.clone_from(&at);
                }
                self.ways.tidy();
                nap = if there { LOOKS } else { (nap * 2).min(LOOKS) };
                if (moved || soon || clock::now() >= next) && (there || !at.is_empty()) {
                    let port = listens.as_ref().map(|one| one.port);
                    let mut met = self.meet(&at, port).await;
                    let wants = met.as_ref().is_ok_and(|met| met.on && met.near);
                    if wants && !hold(&self.now).near {
                        self.no_longer_alone().await;
                    }
                    if wants && listens.is_none() {
                        listens = self.listen(&at, &gives).await;
                        if let Some(one) = &listens {
                            met = self.meet(&at, Some(one.port)).await;
                        }
                    }
                    let (near, wait) = match &met {
                        Ok(met) => {
                            there = !at.is_empty();
                            hold(&self.now).state.off_for_all = !met.on;
                            (met.on && met.near, self.often)
                        }
                        // It does not know any of this, or does not want us to.
                        Err(Error::NotFound { .. } | Error::Unsupported { .. }) => (false, OLD),
                        // Nobody gets anything from somebody whom nobody knows. The device
                        // finds that out by itself a little later.
                        Err(Error::SignedOut | Error::CutOff) => {
                            listens = None;
                            self.say(vec![]);
                            (false, LOOKS)
                        }
                        // What was there may still be. Whoever is asked decides.
                        Err(_) => (hold(&self.now).near, LOOKS),
                    };
                    hold(&self.now).near = near;
                    if !near && met.is_ok() && listens.take().is_some() {
                        self.say(vec![]);
                    }
                    next = clock::now() + wait;
                }
                tokio::select! {
                    () = sleep(nap.min(LOOKS).min(self.often)) => {}
                    () = self.changed.notified() => {}
                    () = leases.out.notified() => next = Duration::ZERO,
                }
            }
        };
        tokio::select! {
            () = asking => {}
            () = looking => {}
        }
    }

    async fn listen(&self, at: &[Place], gives: &Arc<Gives>) -> Option<Listens> {
        // If it cannot, it takes from others all the same.
        let all = give::listen(at, self.port).await.ok()?;
        let open: Vec<_> = all.iter().filter_map(|one| one.local_addr().ok()).collect();
        let port = open.first()?.port();
        let task = tokio::spawn(give::serve(all, at.to_vec(), gives.clone()));
        self.say(open);
        let at = at.to_vec();
        Some(Listens { at, port, task })
    }
}

fn gone() -> Error {
    Error::Unavailable {
        what: "the server".into(),
    }
}

impl Server for Direct {
    fn run(&self, request: Request) -> Result<Answer> {
        self.it.server.run(request)
    }

    fn send(&self, request: Request, bytes: Bytes) -> Result<Answer> {
        self.it.server.send(request, bytes)
    }

    fn open(&self, read: Read) -> Result<(Contents, Bytes)> {
        let (contents, from) = self.it.server.open(read)?;
        Ok((contents, Box::new(Measured::new(&self.it, from))))
    }

    fn watch(&self, watch: Watch) -> Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        self.it.server.watch(watch)
    }

    fn near(&self, node: &NodeId, blob: &Blob) -> Option<Box<dyn Near>> {
        let now = hold(&self.it.now);
        if !now.state.on || now.state.off_for_all || blob.bytes < self.it.least {
            return None;
        }
        if now.near {
            drop(now);
            return Some(Box::new(Taking::begin(&self.it, node, blob)?));
        }
        // By yourself, nobody waits for anything. `now` is held until this is on the list,
        // because the list is read right after it says that somebody came.
        Some(Box::new(Taking::alone(&self.it, node, blob)))
    }

    fn shelf(&self, shelf: Option<Shelf>) {
        let works = shelf.map(|shelf| {
            let work = self.it.clone().work(shelf);
            self.it.runtime.spawn(work).abort_handle()
        });
        let ends = works.is_none();
        let before = std::mem::replace(&mut hold(&self.it.now).works, works);
        if let Some(before) = before {
            before.abort();
            if ends {
                // So that nobody waits for us. If it does not arrive, that is over in a
                // minute as well.
                let it = self.it.clone();
                self.it
                    .runtime
                    .spawn(async move { it.meet(&[], None).await });
            }
        }
    }
}

impl Drop for Direct {
    fn drop(&mut self) {
        if let Some(works) = hold(&self.it.now).works.take() {
            works.abort();
        }
    }
}
