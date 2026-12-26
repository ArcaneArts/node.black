//! Several devices in one room, which pass each other what they have. Some of them
//! lie, and some of them leave in the middle.
//!
//! The server is still asked about everything. Here that is a look into the world
//! before every few bytes, as `nbk-direct` does it with the real one.

use super::cases::Case;
use super::play::Dice;
use super::world::{Line, TOP, World, id};
use crate::cache::hash_of;
use crate::tests::faults;
use crate::{Held, Near, Shelf};
use nbk_core::{Bytes, Level, NodeId, UserId};
use nbk_driver::Blob;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// How long a piece is in here.
const PIECE: usize = 64;

/// How many bytes went from one device to another, in every play together.
static PASSED: AtomicU64 = AtomicU64::new(0);

pub fn passed_on() -> u64 {
    PASSED.load(Ordering::Relaxed)
}

/// The network that all of them are in.
#[derive(Clone)]
pub struct Room {
    shelves: BTreeMap<usize, (UserId, Shelf)>,
    pub dice: Dice,
    /// Whether access changes while something is on its way.
    access: bool,
    /// Everything comes to rest, and nobody changes anything any more.
    pub calm: bool,
    /// What the next ones do, for a test that wants to know. After that they are
    /// honest.
    pub next: Option<Vec<Does>>,
    /// How many bytes came from others, and how often somebody was found lying.
    pub given: u64,
    pub lies: u32,
}

/// What somebody does who is asked for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Gives it.
    Gives,
    /// Gives something else from this byte on.
    Lies(u64),
    /// Gives so much and then leaves.
    Leaves(u64),
    /// Gives so much, and then somebody takes the access away from whoever asked.
    LosesAccess(u64),
}

impl Room {
    pub fn new(seed: u64, access: bool) -> Self {
        Self {
            shelves: BTreeMap::new(),
            dice: Dice::new(seed ^ 0x0a11),
            access,
            calm: false,
            next: None,
            given: 0,
            lies: 0,
        }
    }

    fn does(&mut self) -> Does {
        if let Some(next) = &mut self.next {
            return if next.is_empty() {
                Does::Gives
            } else {
                next.remove(0)
            };
        }
        let at = self.dice.below(400) as u64;
        match self.dice.below(10) {
            0..5 => Does::Gives,
            5..7 => Does::Lies(at),
            7..9 => Does::Leaves(at),
            _ if self.access && !self.calm => Does::LosesAccess(at),
            _ => Does::Gives,
        }
    }
}

fn number(line: &Line) -> usize {
    std::ptr::from_ref(line) as usize
}

/// A device is there, or not any more.
pub fn put_out(line: &Line, shelf: Option<Shelf>) {
    let mut world = crate::hold(&line.world);
    let Some(room) = &mut world.room else { return };
    match shelf {
        Some(shelf) => room
            .shelves
            .insert(number(line), (line.user.clone(), shelf)),
        None => room.shelves.remove(&number(line)),
    };
}

/// What is in a file for somebody, if they may read it right now.
fn may(world: &World, user: &UserId, node: &NodeId) -> Option<String> {
    let it = world.nodes.get(node)?;
    let fine = world.level(user, node).is_some() && !world.is_trashed(node);
    it.hash().filter(|_| fine).cloned()
}

pub fn look(line: &Line, node: &NodeId, blob: &Blob) -> Option<Box<dyn Near>> {
    let world = crate::hold(&line.world);
    let hash = may(&world, &line.user, node).filter(|hash| *hash == blob.id)?;
    let room = world.room.as_ref()?;
    // Only those who may read it as well.
    let others = room.shelves.iter().filter(|(other, (user, _))| {
        **other != number(line) && may(&world, user, node).as_ref() == Some(&hash)
    });
    let others = others.map(|(_, one)| one.clone()).collect();
    let bytes = &world.blobs[&hash];
    Some(Box::new(Looking {
        world: line.world.clone(),
        user: line.user.clone(),
        node: node.clone(),
        hashes: bytes.chunks(PIECE).map(hash_of).collect(),
        hash,
        others,
    }))
}

struct Looking {
    world: Arc<Mutex<World>>,
    user: UserId,
    node: NodeId,
    hash: String,
    hashes: Vec<String>,
    others: Vec<(UserId, Shelf)>,
}

impl Near for Looking {
    fn piece(&self) -> u64 {
        PIECE as u64
    }

    fn hash(&mut self, piece: u64) -> Option<String> {
        self.hashes.get(piece as usize).cloned()
    }

    fn next(&mut self, from: u64) -> Option<Bytes> {
        while let Some((giver, shelf)) = self.others.pop() {
            // What it does with its own faults is for its own turn.
            let Some(held) = shelf.open(&self.hash) else {
                continue;
            };
            let does = crate::hold(&self.world).room.as_mut()?.does();
            return Some(Box::new(Passes {
                world: self.world.clone(),
                taker: self.user.clone(),
                giver,
                node: self.node.clone(),
                hash: self.hash.clone(),
                held,
                at: from,
                sent: 0,
                does,
            }));
        }
        None
    }

    fn lied(&mut self) {
        if let Some(room) = &mut crate::hold(&self.world).room {
            room.lies += 1;
        }
    }
}

/// Bytes on their way from one to another.
struct Passes {
    world: Arc<Mutex<World>>,
    taker: UserId,
    giver: UserId,
    node: NodeId,
    hash: String,
    held: Held,
    at: u64,
    sent: u64,
    does: Does,
}

impl Read for Passes {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let most = into.len().min(40);
        let into = &mut into[..most];
        match self.does {
            Does::Leaves(after) if self.sent >= after => {
                return Err(ErrorKind::ConnectionReset.into());
            }
            Does::LosesAccess(after) if self.sent >= after => {
                let mut world = crate::hold(&self.world);
                let folder = world.nodes[&self.node].parent.clone();
                let folder = folder.unwrap_or_else(|| id(TOP));
                if self.taker == id("dana") {
                    world.share(TOP, "dana", None);
                    world.share(folder.as_str(), "dana", None);
                } else {
                    // Somebody else throws it away.
                    world.limit(&folder, true);
                }
                self.does = Does::Gives;
            }
            _ => {}
        }
        {
            let world = crate::hold(&self.world);
            let has = |user| may(&world, user, &self.node).as_ref() == Some(&self.hash);
            if !has(&self.taker) || !has(&self.giver) {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
        let read = self.held.read(self.at, into)?;
        if let Does::Lies(after) = self.does
            && self.sent + read as u64 > after
        {
            into[..read].iter_mut().for_each(|byte| *byte ^= 1);
        }
        self.at += read as u64;
        self.sent += read as u64;
        PASSED.fetch_add(read as u64, Ordering::Relaxed);
        if let Some(room) = &mut crate::hold(&self.world).room {
            room.given += read as u64;
        }
        Ok(read)
    }
}

const SAM: usize = 0;
const DANA: usize = 1;

/// Sam and Dana in one room, and a film that Sam has.
fn room(film: &str) -> (Case, NodeId, String) {
    let mut case = Case::new();
    let mut room = Room::new(1, false);
    room.next = Some(vec![]);
    crate::hold(&case.play.world).room = Some(room);
    case.play.actors[DANA].line.plug(false);
    std::fs::write(case.at("film.mp4"), film).unwrap();
    // Only Sam. Dana has no connection yet.
    for _ in 0..2 {
        case.play.actors[SAM].settle().unwrap();
    }
    let hash = hash_of(film.as_bytes());
    let world = crate::hold(&case.play.world);
    let found = world.nodes.iter();
    let mut found = found.filter(|(_, node)| node.hash() == Some(&hash));
    let node = found.next().expect("it is on the server").0.clone();
    drop(world);
    (case, node, hash)
}

/// Dana gets everything, and says how much of it came from the server.
fn dana_gets(case: &mut Case, hash: &str) -> u64 {
    let read = |case: &Case| crate::hold(&case.play.world).read;
    let before = read(case);
    case.play.actors[DANA].line.plug(true);
    let device = case.device(DANA);
    device.always(&id(TOP).into(), true).unwrap();
    case.play.actors[DANA].settle().unwrap();
    let device = case.device(DANA);
    let there = std::fs::read(device.it.cache.place(hash)).unwrap();
    assert_eq!(hash_of(&there), hash);
    read(case) - before
}

fn film() -> String {
    // Four pieces and a bit.
    (0..70).map(|i| format!("{i:03} ")).collect()
}

fn says(case: &Case, next: Vec<Does>) {
    crate::hold(&case.play.world).room.as_mut().unwrap().next = Some(next);
}

#[test]
fn what_somebody_else_has_does_not_come_from_the_server() {
    let film = film();
    let (mut case, _, hash) = room(&film);
    assert_eq!(dana_gets(&mut case, &hash), 0);
}

/// Whatever another one does, all of it is right in the end, and the server only
/// brings what is missing.
#[test]
fn whoever_lies_or_leaves_costs_one_piece() {
    let film = film();
    let (all, piece) = (film.len() as u64, PIECE as u64);
    for (does, most) in [
        (Does::Lies(0), all),
        (Does::Lies(2 * piece), all - 2 * piece),
        (Does::Lies(2 * piece + 5), all - 2 * piece),
        (Does::Leaves(0), all),
        (Does::Leaves(3 * piece + 1), all - 3 * piece),
        (Does::Lies(all - 1), all - 4 * piece),
    ] {
        let (mut case, _, hash) = room(&film);
        says(&case, vec![does]);
        assert_eq!(dana_gets(&mut case, &hash), most, "{does:?}");
        let world = crate::hold(&case.play.world);
        let lies = world.room.as_ref().unwrap().lies;
        assert_eq!(lies, u32::from(matches!(does, Does::Lies(_))), "{does:?}");
    }
}

/// This is what the check of each piece is for. Without it a lie only shows at the end,
/// and then all of it was for nothing.
#[test]
fn a_lie_that_nobody_checks_is_noticed() {
    let film = film();
    let (mut case, _, hash) = room(&film);
    says(&case, vec![Does::Lies(0)]);
    let flaw = Some("believes what another computer says");
    let all = faults::with_flaw(flaw, || dana_gets(&mut case, &hash));
    let world = crate::hold(&case.play.world);
    let given = world.room.as_ref().unwrap().given;
    let wasted = given + all > film.len() as u64 + PIECE as u64;
    assert!(wasted, "{given} from Sam and {all} from the server");
}

/// The server had sent a part, and the connection broke in the middle of a piece.
#[test]
fn it_goes_on_where_the_server_left_off() {
    let film = film();
    let (mut case, _, hash) = room(&film);
    says(&case, vec![Does::Leaves(0)]);
    case.play.actors[DANA].line.plug(true);
    let device = case.device(DANA);
    device.always(&id(TOP).into(), true).unwrap();
    case.play.actors[DANA].line.is_short(100, false);
    let before = crate::hold(&case.play.world).read;
    case.play.actors[DANA].settle().unwrap();
    let place = case.device(DANA).it.cache.place(&hash);
    assert_eq!(std::fs::read(place).unwrap(), film.as_bytes());
    let read = crate::hold(&case.play.world).read - before;
    // A hundred bytes from the server. The rest from Sam, who was there again.
    assert_eq!(read, 100);
}

/// Dana loses access with half of it there. Nothing more comes, from nobody, and what
/// had come goes.
#[test]
fn access_that_goes_in_the_middle_ends_it() {
    let film = film();
    let (mut case, node, hash) = room(&film);
    says(&case, vec![Does::LosesAccess(PIECE as u64 + 10)]);
    let before = crate::hold(&case.play.world).read;
    case.play.actors[DANA].line.plug(true);
    let device = case.device(DANA);
    device.always(&id(TOP).into(), true).unwrap();
    case.play.actors[DANA].settle().unwrap();
    let world = crate::hold(&case.play.world);
    assert_eq!(world.level(&id("dana"), &node), None::<Level>);
    assert_eq!(world.read, before, "nothing came from the server");
    let given = world.room.as_ref().unwrap().given;
    assert!(given <= 2 * PIECE as u64, "{given} bytes came");
    drop(world);
    let device = case.device(DANA);
    assert!(!device.it.cache.has(&hash));
    assert!(device.it.cache.on_the_way().unwrap().is_empty());
}

/// A device only gives while somebody is signed in, and nobody paused it.
#[test]
fn nothing_goes_out_while_nobody_is_signed_in() {
    let film = film();
    let (mut case, _, hash) = room(&film);
    let device = case.device(SAM);
    let shelf = device.shelf();
    let gives = |shelf: &Shelf| shelf.open(&hash).is_some();
    assert!(gives(&shelf) && !shelf.rests());
    device.pause(true).unwrap();
    assert!(!gives(&shelf) && shelf.rests(), "it is paused");
    device.pause(false).unwrap();
    assert!(gives(&shelf));
    // Knowing half of a hash, or a path, opens nothing.
    for wrong in [&hash[..63], "../../device.db", ""] {
        assert!(shelf.open(wrong).is_none(), "{wrong}");
    }
    case.play.actors[SAM].line.sign_out(true);
    device.nudge();
    case.play.actors[SAM].settle().unwrap();
    assert!(!gives(&shelf) && shelf.rests(), "nobody is signed in");
    let flaw = Some("gives while it is signed out");
    assert!(faults::with_flaw(flaw, || gives(&shelf)));
    case.play.actors[SAM].line.sign_out(false);
    device.nudge();
    case.play.actors[SAM].settle().unwrap();
    assert!(gives(&shelf));
    drop(device);
    case.play.actors[SAM].end();
    assert!(shelf.open(&hash).is_none() && shelf.rests(), "it is closed");
}

/// Somebody works on a file while it goes out. Nobody gets what they have not saved.
#[test]
fn a_file_that_changes_is_not_given_any_more() {
    faults::on_a_plain_disk(|| {
        let film = film();
        let (mut case, _, hash) = room(&film);
        let device = case.device(SAM);
        assert!(!device.it.cache.has(&hash), "it is only in the folder");
        let shelf = device.shelf();
        let mut held = shelf.open(&hash).expect("it is there");
        assert!(held.is_whole());
        let mut some = [0; 50];
        assert_eq!(held.read(10, &mut some).unwrap(), 50);
        assert_eq!(some, film.as_bytes()[10..60]);
        // It is written to in its place, and has the same length.
        let mut new = film.clone().into_bytes();
        new[100..110].copy_from_slice(b"my secret!");
        std::thread::sleep(std::time::Duration::from_millis(5));
        std::fs::write(case.at("film.mp4"), &new).unwrap();
        assert!(held.read(60, &mut some).is_err());
        assert_eq!(some, [0; 50], "and nothing of it is handed out");
        assert!(shelf.open(&hash).is_none());
        let flaw = Some("gives a file that somebody is changing");
        assert!(faults::with_flaw(flaw, || held.read(60, &mut some)).is_ok());
    });
}

/// What is still on its way can be passed on as far as it is here.
#[test]
fn half_of_something_is_given_as_far_as_it_goes() {
    let film = film();
    let (mut case, _, hash) = room(&film);
    says(&case, vec![Does::Leaves(0)]);
    case.play.actors[DANA].line.plug(true);
    let device = case.device(DANA);
    device.always(&id(TOP).into(), true).unwrap();
    case.play.actors[DANA].line.is_short(100, false);
    device.nudge();
    let half = loop {
        case.play.actors[DANA].step().unwrap();
        if let Some(held) = device.shelf().open(&hash) {
            break held;
        }
    };
    let mut held = half;
    assert!(!held.is_whole());
    assert_eq!(held.bytes().unwrap(), 100);
    let mut some = [0; 80];
    assert_eq!(held.read(60, &mut some).unwrap(), 40);
    assert_eq!(some[..40], film.as_bytes()[60..100]);
    assert_eq!(held.read(100, &mut some).unwrap(), 0);
}
