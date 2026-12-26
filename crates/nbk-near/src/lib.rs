//! What the server does so that devices in the same network can pass files to each
//! other. `docs/DESIGN.md` has the whole of it, under "Straight from the next desk".
//!
//! [`Nears`] stands around the tree. It is a [`Core`] like the tree itself, does the
//! operations about this, and hands on everything else.
//!
//! - It never carries anything itself. It says who is there, who may have what, and
//!   what the hash of each piece is.
//! - A device only hears of others that may read the very same file, and that are in
//!   a network it is in as well. So whom it asks learns nothing new, and a permit is
//!   good for one file and one pair of devices.
//! - A permit is no right. Whoever is shown one asks here several times a second
//!   whether it still counts, and the tree is looked at every time.
//! - Nothing of this is written down. After a start, devices say again where they are.

mod core;
mod pieces;
mod place;

pub use pieces::PIECE;
pub use place::{Place, is_private};

use nbk_core::{Caller, Core, NodeId, Result, UserId};
use nbk_tree::Tree;
use pieces::Lists;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The name of what an Admin chooses for everybody.
pub const CHOICE: &str = "files/direct";

/// How long a device counts as there after it said so.
const THERE: Duration = Duration::from_secs(90);
/// How long a permit is remembered that nobody asks about.
const PERMIT: Duration = Duration::from_secs(10 * 60);
/// The most devices, permits, and files that somebody was seen with.
const DEVICES: usize = 20_000;
const PERMITS: usize = 100_000;
const FILES: usize = 20_000;
/// How many devices anybody is told about at once.
const TOLD: usize = 6;
/// How many are looked at for that.
const LOOKS: usize = 40;
/// How many networks one device can be in.
const NETWORKS: usize = 16;
/// How many permits can be asked about at once.
const ASKED: usize = 64;
/// How long something counts as going on after somebody asked about it.
const GOING: Duration = Duration::from_secs(2);

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A hash or a key: 64 letters and digits, the way we write them.
fn is_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// The tree, with devices that pass things to each other. Cheap to clone.
#[derive(Clone)]
pub struct Nears(Arc<Inner>);

struct Inner {
    core: Arc<dyn Core>,
    tree: Tree,
    /// Another one for every start, so that nobody mixes up two of our clocks.
    run: String,
    began: Instant,
    known: Mutex<Known>,
    lists: Lists,
}

/// The ID of a connection.
type Conn = String;

#[derive(Default)]
struct Known {
    devices: HashMap<Conn, Device>,
    files: HashMap<String, Seen>,
    permits: HashMap<String, Permit>,
    /// Goes up with every device that begins to look for something.
    count: u64,
}

/// A device that said where it is.
#[derive(Clone)]
struct Device {
    /// To look at what it may do now, and never to remember it.
    caller: Caller,
    key: String,
    at: Vec<Place>,
    port: Option<u16>,
    said: Instant,
}

/// Who was seen with some contents.
struct Seen {
    /// Who looks for them, or did, and in which order they began. Whoever wrote them
    /// has 0. Everybody only waits for those who began before, so nobody waits in a
    /// circle.
    by: Vec<(Conn, u64)>,
    at: Instant,
}

/// Something one device may give to another, for as long as the tree says so.
#[derive(Clone)]
struct Permit {
    giver: Conn,
    taker: Caller,
    /// The key that the taker has to come with.
    key: String,
    node: NodeId,
    hash: String,
    /// When somebody last asked about it, or it was made.
    used: Instant,
    /// How often. Somebody who was asked once and had nothing is not busy with it.
    asks: u32,
}

/// Who somebody is, without what they showed at the door a moment ago.
fn plain(caller: &Caller) -> Caller {
    Caller {
        proved: None,
        ..caller.clone()
    }
}

impl Nears {
    /// Stands around `core`. `tree` is the one in the middle of it.
    pub fn new(core: Arc<dyn Core>, tree: Tree) -> Result<Self> {
        Ok(Self(Arc::new(Inner {
            core,
            tree,
            run: random()?,
            began: Instant::now(),
            known: Mutex::default(),
            lists: Lists::default(),
        })))
    }

    /// Whose devices are there right now, for tests.
    #[doc(hidden)]
    pub fn users(&self) -> Vec<UserId> {
        let known = hold(&self.0.known);
        let all = known.devices.values();
        all.map(|one| one.caller.user.clone()).collect()
    }
}

/// Something that nobody guesses.
fn random() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|e| nbk_core::Error::broken(format!("no random numbers: {e}")))?;
    Ok(hex(&bytes))
}

impl Known {
    /// Forgets whoever and whatever has not been heard of for a while.
    fn tidy(&mut self) {
        self.devices.retain(|_, one| one.said.elapsed() < THERE);
        self.permits.retain(|_, one| one.used.elapsed() < PERMIT);
        if self.files.len() >= FILES {
            // The half that was used last stays.
            let mut all: Vec<Instant> = self.files.values().map(|one| one.at).collect();
            all.sort_unstable();
            let middle = all[all.len() / 2];
            self.files.retain(|_, one| one.at > middle);
        }
    }

    /// Somebody has these contents, or is about to.
    fn seen(&mut self, conn: &str, hash: &str, wrote: bool) -> u64 {
        self.count += 1;
        let (new, now) = (self.count, Instant::now());
        let by = |by| Seen { by, at: now };
        let file = self
            .files
            .entry(hash.to_owned())
            .or_insert_with(|| by(vec![]));
        file.at = now;
        let place = file.by.iter_mut().find(|(one, _)| one == conn);
        match place {
            Some((_, order)) if wrote => {
                *order = 0;
                0
            }
            Some((_, order)) => *order,
            None => {
                let order = if wrote { 0 } else { new };
                file.by.push((conn.to_owned(), order));
                order
            }
        }
    }

    /// How much a device is giving to others at this moment.
    fn load(&self, conn: &str) -> usize {
        let going = |one: &&Permit| {
            one.giver == conn && one.asks > 1 && one.used.elapsed() < GOING
        };
        self.permits.values().filter(going).count()
    }
}
