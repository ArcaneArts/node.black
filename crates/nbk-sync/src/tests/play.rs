//! Several devices and a server, and everything that can go wrong between them.
//!
//! A play is made from a number, its seed. The same number always gives the same
//! play, so one that ends badly can be watched again:
//!
//! ```text
//! NBK_SEED=17 NBK_ROUNDS=1000 cargo test -p nbk-sync one_play -- --nocapture
//! ```

use super::faults::{self, Killed};
use super::world::{Line, TOP, World, id};
use crate::cache::hash_of;
use crate::nodes::{self, Keep};
use crate::{Clock, Device, Note, Ran, Server, Settings, Step, waiting};
use nbk_core::op::{self, Op};
use nbk_core::{Error, Level, NodeId, Ref, Request, Target, Time};
use nbk_driver::{Change, Record, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Numbers that look random and are the same every time.
#[derive(Clone)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5851_f42d_4c95_7f2d)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, most: usize) -> usize {
        (self.next() % most.max(1) as u64) as usize
    }
    /// True this often out of a hundred.
    pub fn often(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        from.get(self.below(from.len()))
    }
}

/// A clock that only the test moves.
#[derive(Default)]
pub struct TestClock {
    pub now: AtomicI64,
    pub running: AtomicU64,
}

impl Clock for TestClock {
    fn now(&self) -> Time {
        self.now.load(Ordering::Relaxed)
    }
    fn running(&self) -> Duration {
        Duration::from_millis(self.running.load(Ordering::Relaxed))
    }
}

/// One device, which can be ended and started again.
pub struct Actor {
    pub name: &'static str,
    pub user: NodeId,
    pub line: Arc<Line>,
    pub clock: Arc<TestClock>,
    folder: PathBuf,
    room: Option<u64>,
    device: Option<Device>,
    /// How often time passes until everything has come to rest.
    pub naps: u32,
}

impl Actor {
    pub fn device(&mut self) -> Device {
        let device = self.device.get_or_insert_with(|| {
            let settings = Settings {
                name: self.name.into(),
                room: self.room,
                part: 64,
                ..Settings::default()
            };
            Device::open_on(
                &self.folder,
                self.line.clone(),
                Arc::new(crate::ThisDisk),
                settings,
                self.clock.clone(),
            )
            .unwrap()
        });
        // Whoever is in the same room can get something from it from now on.
        self.line.shelf(Some(device.shelf()));
        device.clone()
    }

    pub fn end(&mut self) {
        self.device = None;
    }

    /// Where the device keeps everything.
    pub fn disk(&self) -> PathBuf {
        self.folder.clone()
    }

    /// Opens the same folder while it is open.
    pub fn open_again(&self) -> crate::Result<Device> {
        let settings = Settings::default();
        Device::open(&self.folder, self.line.clone(), settings)
    }

    /// Lets the device work, perhaps to its death. Says whether it did anything.
    pub fn step(&mut self) -> Result<bool, String> {
        let done = self.step_once();
        if std::env::var("NBK_TRACE").is_ok()
            && let Some(twice) = self.twice()
        {
            faults::trace(&"TWICE", &twice);
        }
        done
    }

    /// Everything that is written in a node, and in what is in it, as this device sees it.
    /// Also the versions before that, because they go wherever it goes.
    fn inside(&mut self, node: &NodeId) -> BTreeSet<String> {
        let read = |c: &rusqlite::Connection| {
            let mut inside = BTreeSet::new();
            for id in nodes::below(c, node)? {
                if let Some(node) = nodes::find(c, &id)? {
                    inside.extend(node.told.and_then(|told| told.hash));
                    inside.extend(node.hash);
                }
                for wait in waiting::of_node(c, &id)? {
                    texts(&serde_json::to_value(&wait.what)?, &mut inside);
                    inside.extend(wait.contents().map(|(hash, _)| hash.to_owned()));
                }
                let sql = "SELECT fields FROM records WHERE node = ?1 AND fields NOT NULL";
                let all = crate::db::all(c, sql, &[&id.as_str()], |r| Ok(r.get::<_, String>(0)?));
                for fields in all? {
                    texts(&serde_json::from_str(&fields)?, &mut inside);
                }
            }
            Ok(inside)
        };
        self.device().it.db.read(read).unwrap()
    }

    /// Whoever puts something somewhere shows it to everybody there. Either they do that
    /// now, or they did before the server is put back.
    fn shows(
        &mut self,
        world: &Mutex<World>,
        what: &BTreeSet<String>,
        place: &NodeId,
        node: Option<&NodeId>,
        now: bool,
    ) {
        // The folder may be new too, and then the one around it says who. A change belongs
        // to what was changed, so it is also for whoever can open that where the server has
        // it, or where it was moved to first. It is back there if it cannot be where it is.
        let read = |c: &rusqlite::Connection| {
            // If this device has not heard that a folder was closed, it is for whoever could
            // open that before.
            let open = |id: &NodeId| {
                let told = nodes::find(c, id)?.and_then(|node| node.told);
                Ok::<_, crate::Error>(told.is_some_and(|told| !told.limited))
            };
            let ids = |way: Vec<nodes::Node>| way.into_iter().map(|up| up.id).collect::<Vec<_>>();
            let mut ways = vec![ids(nodes::way_up(c, place)?)];
            let mut told = vec![place.clone()];
            while let Some(up) = nodes::find(c, &told[told.len() - 1])?
                .and_then(|node| node.told_parent().cloned())
                .filter(|up| !told.contains(up))
            {
                told.push(up);
            }
            ways.push(told);
            for into in waiting::of_node(c, place)?
                .iter()
                .filter_map(|w| w.into.as_ref())
            {
                ways.push(ids(nodes::way_up(c, into)?));
            }
            let ways = ways.into_iter().map(|way| {
                let way = way.into_iter().map(|id| Ok((open(&id)?, id)));
                way.collect::<crate::Result<Vec<_>>>()
            });
            let ways = ways.collect::<crate::Result<Vec<_>>>()?;
            Ok((ways, crate::about::started(c)?))
        };
        let (ways, started) = self.device().it.db.read(read).unwrap();
        let mut world = crate::hold(world);
        let known = |way: &[(bool, NodeId)]| {
            let mut way = way.iter().map(|(_, id)| id);
            way.find(|up| world.nodes.contains_key(up)).cloned()
        };
        let mut places = Vec::new();
        for way in &ways {
            places.extend(known(way));
            let unheard = |(open, id): &(bool, NodeId)| *open && world.is_limited(id);
            let above = way.iter().rposition(unheard).map(|at| &way[at + 1..]);
            places.extend(above.and_then(known));
        }
        if now && places.is_empty() {
            // Both this device and the server have lost the folder. So nobody can say who
            // could open it.
            return;
        }
        for it in what {
            for node in places.iter().chain(node) {
                match now {
                    true => world.shown_in(node, it, started.as_deref()),
                    false => world.readable_in(node, it),
                }
            }
            world.wrote(it, &self.user);
        }
    }

    /// Two things with one name in one folder, which may never be. Which of them is
    /// meant, nobody could say.
    pub fn twice(&mut self) -> Option<String> {
        let device = self.device();
        let read = |c: &rusqlite::Connection| {
            let mut names = BTreeMap::new();
            for id in crate::db::all(c, "SELECT id FROM nodes", &[], |r| crate::db::id(r, 0))? {
                let node = nodes::get(c, &id)?;
                // Things from different folders that were shared by themselves may have
                // the same name.
                if !nodes::is_live(c, &id)? || node.is_closed() || node.parent.is_none() {
                    continue;
                }
                // Somebody can be given two things out of two folders that they cannot see.
                // Those can have the same name.
                if node.parent.is_none() {
                    continue;
                }
                let place = (node.parent.clone(), nbk_core::name_key(&node.name));
                if let Some(other) = names.insert(place, node.id.clone()) {
                    let waits = crate::waiting::of_node(c, &id)?;
                    return Ok(Some(format!(
                        "{} and {other} are both {:?} in {:?}, {waits:?}",
                        node.id, node.name, node.parent
                    )));
                }
            }
            Ok(None)
        };
        device.it.db.read(read).unwrap()
    }

    fn step_once(&mut self) -> Result<bool, String> {
        let device = self.device();
        faults::WHO.set(self.name);
        match catch_unwind(AssertUnwindSafe(|| device.step())) {
            Ok(Ok(Step::Did)) => Ok(true),
            Ok(Ok(Step::Idle(_))) => Ok(false),
            Ok(Err(e)) => Err(format!("{} could not go on: {e}", self.name)),
            Err(why) if why.is::<Killed>() => {
                drop(device);
                self.end();
                Ok(true)
            }
            Err(why) => std::panic::resume_unwind(why),
        }
    }

    /// Everything there is to do, with a connection.
    pub fn settle(&mut self) -> Result<(), String> {
        self.device().nudge();
        // Whatever failed is tried again after a while, so time passes twice.
        let mut naps = self.naps;
        for _ in 0..5000 {
            if self.step()? {
                continue;
            }
            if naps == 0 {
                return Ok(());
            }
            naps -= 1;
            self.clock.running.fetch_add(400_000, Ordering::Relaxed);
        }
        let status = self.device().status().map_err(|e| e.to_string())?;
        Err(format!("{} never comes to rest: {status:?}", self.name))
    }
}

/// Something that was saved on a device, and may not get lost.
#[derive(Debug, Clone)]
pub enum Saved {
    /// Contents, and what somebody saw before they wrote over it.
    Contents(String, Option<String>),
    /// The same for a file on a disk. It was only seen if it stayed for a while.
    OnDisk(String, Option<String>),
    /// One value of a field.
    Field(String),
}

pub struct Play {
    pub dice: Dice,
    pub world: Arc<Mutex<World>>,
    pub actors: Vec<Actor>,
    pub saved: Vec<(&'static str, Saved)>,
    /// Contents that somebody saw in something they threw away.
    pub thrown: BTreeSet<String>,
    /// Folders that somebody threw away without having looked into them. That
    /// means everything in them.
    unseen: BTreeSet<NodeId>,
    /// Contents that somebody wrote over.
    over: BTreeSet<String>,
    /// Values of fields that somebody wrote over or removed.
    over_fields: BTreeSet<String>,
    /// Contents and values that only devices had after the server was put back. If
    /// somebody writes over them before they are sent again, no history has them.
    loose: BTreeSet<String>,
    backup: Option<World>,
    count: u64,
    story: Vec<String>,
    _folder: tempfile::TempDir,
}

const NAMES: &[&str] = &[
    "plan.md",
    "Plan.md",
    "notes.txt",
    "a",
    "docs",
    "Docs",
    "work",
    "x.bin",
];
const EVENTS: &[&str] = &["e1", "e2", "e3"];

/// What may go wrong in a play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trouble {
    pub cuts: bool,
    pub kills: bool,
    pub access: bool,
    /// The server is put back from a backup now and then.
    pub restores: bool,
    /// Only the first device changes anything.
    pub alone: bool,
    /// Files are changed on another server too, and all that is known of them is
    /// that they are different.
    pub elsewhere: bool,
    /// All of them are in one room, and pass things to each other. Some lie.
    pub room: bool,
}

pub const EVERYTHING: Trouble = Trouble {
    cuts: true,
    kills: true,
    access: true,
    restores: false,
    alone: false,
    elsewhere: false,
    room: false,
};

/// Without changes to who has access, because then what somebody had may not come
/// back.
pub const RESTORES: Trouble = Trouble {
    access: false,
    restores: true,
    ..EVERYTHING
};

/// With them. What only a device has can be lost then, because it also has to let go
/// of what its user may not open any more. Nobody may see what they could not.
pub const RESTORES_AND_ACCESS: Trouble = Trouble {
    restores: true,
    ..EVERYTHING
};

impl Play {
    pub fn new(seed: u64) -> Self {
        faults::plan_ids(Some(seed * 1_000_000));
        faults::die_in(None);
        let folder = tempfile::tempdir().unwrap();
        let world = Arc::new(Mutex::new(World::new(&["sam", "dana"])));
        let actor = |name: &'static str, user: &str, room| Actor {
            name,
            user: id(user),
            line: Line::new(&world, user),
            clock: Arc::default(),
            folder: folder.path().join(name),
            room,
            device: None,
            naps: 2,
        };
        let actors = vec![
            actor("Sam's Mac", "sam", None),
            actor("Dana's PC", "dana", None),
            actor("Sam's phone", "sam", Some(300)),
        ];
        Self {
            dice: Dice::new(seed),
            world,
            actors,
            saved: Vec::new(),
            thrown: BTreeSet::new(),
            unseen: BTreeSet::new(),
            over: BTreeSet::new(),
            over_fields: BTreeSet::new(),
            loose: BTreeSet::new(),
            backup: None,
            count: 0,
            story: Vec::new(),
            _folder: folder,
        }
    }

    fn tell(&mut self, what: String) {
        if std::env::var("NBK_SEED").is_ok() {
            eprintln!("{what}");
        }
        self.story.push(what);
    }

    /// Everybody starts to follow the whole tree, apart from the phone.
    pub fn begin(&mut self) -> Result<(), String> {
        for i in 0..2 {
            let device = self.actors[i].device();
            let top = Target::from(id(TOP));
            device.always(&top, true).map_err(|e| e.to_string())?;
            self.actors[i].settle()?;
        }
        let device = self.actors[2].device();
        let list = op::List {
            r#ref: Target::from(id(TOP)),
            after: None,
            limit: None,
        };
        device
            .run(Request::from(Op::from(list)))
            .map_err(|e| e.to_string())?;
        self.actors[2].settle()
    }

    /// Nodes that are there, on one device.
    fn there(&mut self, who: usize, holds: Option<bool>) -> Vec<nodes::Node> {
        let device = self.actors[who].device();
        let mut all = Vec::new();
        let seen = device.it.db.read(|c| {
            for id in crate::db::all(c, "SELECT id FROM nodes", &[], |r| crate::db::id(r, 0))? {
                let node = nodes::get(c, &id)?;
                let fits = holds.is_none_or(|holds| node.holds == holds);
                if fits && nodes::is_live(c, &id)? && !node.is_closed() {
                    all.push(node);
                }
            }
            Ok(())
        });
        seen.unwrap();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    }

    fn words(&mut self) -> Vec<u8> {
        self.count += 1;
        let mut text = format!("version {} ", self.count);
        // Some are longer than what is sent at once.
        for _ in 0..self.dice.below(4) * self.dice.below(20) {
            text += "and more ";
        }
        text.into_bytes()
    }

    /// Does something on a device, the way an app would.
    fn act(&mut self, who: usize) -> Result<(), String> {
        let name = self.actors[who].name;
        let files = self.there(who, Some(false));
        let folders = self.there(who, Some(true));
        let any: Vec<_> = files
            .iter()
            .chain(&folders)
            .filter(|n| n.id != id(TOP))
            .cloned()
            .collect();
        let device = self.actors[who].device();
        let request = |op: Op| Request { op, id: None };
        // Where people can see what this is about, and what was moved there.
        let (mut place, mut moved) = (None, None);
        let what = self.dice.below(100);
        let (said, op, bytes, saved) = if what < 30 {
            // A new version of a file.
            let Some(file) = self.dice.pick(&files).cloned() else {
                return Ok(());
            };
            if file.kind == "calendar" {
                return self.change_records(who, &file);
            }
            let bytes = self.words();
            let hash = hash_of(&bytes);
            let write = op::Write {
                r#ref: Target::from(file.id.clone()),
                text: None,
                blob: None,
                base: None,
            };
            let said = format!("writes {} ({}) {}", file.name, file.id, &hash[..6]);
            place = Some(file.id);
            (said, write.into(), Some(bytes), Some((hash, file.hash)))
        } else if what < 55 {
            let Some(folder) = self.dice.pick(&folders).cloned() else {
                return Ok(());
            };
            let mut name = self.dice.pick(NAMES).unwrap().to_string();
            let kind = match self.dice.below(10) {
                0..5 => None,
                5..9 => Some("folder".to_owned()),
                _ => {
                    name = format!("{name}.cal");
                    None
                }
            };
            let is_file = kind.is_none() && !name.ends_with(".cal");
            // Now and then two people save the very same thing.
            let bytes = if self.dice.often(15) {
                b"the same everywhere".to_vec()
            } else {
                self.words()
            };
            let hash = hash_of(&bytes);
            let said = format!("makes {name} in {} {}", folder.id, &hash[..6]);
            place = Some(folder.id.clone());
            let create = op::Create {
                r#in: Target::from(folder.id),
                id: None,
                name,
                kind,
                input: Default::default(),
                text: None,
                blob: None,
                rename: self.dice.often(30),
                dated: None,
            };
            let saved = is_file.then_some((hash, None));
            (said, create.into(), is_file.then_some(bytes), saved)
        } else if what < 75 {
            let (Some(node), Some(folder)) = (
                self.dice.pick(&any).cloned(),
                self.dice.pick(&folders).cloned(),
            ) else {
                return Ok(());
            };
            let name = self.dice.pick(NAMES).unwrap().to_string();
            let to = self.dice.often(70).then(|| Target::from(folder.id.clone()));
            if to.is_some() {
                (place, moved) = (Some(folder.id.clone()), Some(node.id.clone()));
            }
            let r#move = op::Move {
                r#ref: Target::from(node.id.clone()),
                to,
                name: self.dice.often(60).then_some(name),
                base: None,
                rename: self.dice.often(50),
            };
            let said = format!(
                "moves {} ({}) to {:?} {:?}",
                node.name, node.id, r#move.to, r#move.name
            );
            (said, r#move.into(), None, None)
        } else if what < 85 {
            let Some(node) = self.dice.pick(&any).cloned() else {
                return Ok(());
            };
            let trash = op::Trash {
                r#ref: Target::from(node.id.clone()),
                base: None,
            };
            let said = format!("throws away {} ({})", node.name, node.id);
            let inside = |c: &rusqlite::Connection| {
                let mut seen = Vec::new();
                let mut unseen = Vec::new();
                let mut values = BTreeSet::new();
                for id in nodes::below(c, &node.id)? {
                    let sql = "SELECT fields FROM records WHERE node = ?1 AND fields NOT NULL
                               UNION SELECT fields FROM records_before WHERE node = ?1";
                    let had =
                        crate::db::all(c, sql, &[&id.as_str()], |r| Ok(r.get::<_, String>(0)?))?;
                    for had in had {
                        texts(&serde_json::from_str(&had)?, &mut values);
                    }
                    let node = nodes::get(c, &id)?;
                    seen.extend(node.hash);
                    unseen.extend((node.holds && !node.listed).then_some(id));
                }
                Ok((seen, unseen, values))
            };
            let (seen, mut unseen, values) = device.it.db.read(inside).unwrap();
            self.over_fields.extend(values);
            self.thrown.extend(seen);
            // Whoever throws away a folder that they never opened means what is in it now,
            // also if somebody moves a part of it somewhere else in the same moment.
            let world = crate::hold(&self.world);
            // What is closed to them goes along as well. Nobody tells them that it is there.
            let user = &self.actors[who].user;
            let closed = world.nodes.keys().filter(|id| {
                let inside = world.way(id).contains(&node.id);
                inside && world.level(user, id).is_none()
            });
            unseen.extend(closed.cloned());
            let within = |id: &NodeId| world.way(id).iter().any(|up| unseen.contains(up));
            let inside = world.nodes.iter().filter(|(id, _)| within(id));
            self.thrown
                .extend(inside.filter_map(|(_, node)| node.hash().cloned()));
            drop(world);
            self.unseen.extend(unseen);
            (said, trash.into(), None, None)
        } else {
            let calendars: Vec<_> = files
                .iter()
                .filter(|n| n.kind == "calendar")
                .cloned()
                .collect();
            let Some(calendar) = self.dice.pick(&calendars).cloned() else {
                return Ok(());
            };
            return self.change_records(who, &calendar);
        };
        let done = match bytes {
            Some(bytes) => device.send(request(op), Box::new(Cursor::new(bytes))),
            None => device.run(request(op)),
        };
        match done {
            Ok(_) => {
                self.tell(format!("{name} {said}"));
                let actor = &mut self.actors[who];
                let mut what: BTreeSet<_> = saved.iter().map(|(hash, _)| hash.clone()).collect();
                if let Some(node) = &moved {
                    what.extend(actor.inside(node));
                    // Also what others wrote in there, whether this device knows it or not.
                    let below = device.it.db.read(|c| nodes::below(c, node)).unwrap();
                    what.extend(crate::hold(&self.world).ever_in(&below));
                }
                if let Some(place) = place {
                    actor.shows(&self.world, &what, &place, moved.as_ref(), true);
                }
                self.saved
                    .extend(saved.map(|(hash, on)| (name, Saved::Contents(hash, on))));
                Ok(())
            }
            // Fine things to be told.
            Err(
                Error::Taken { .. }
                | Error::Refused { .. }
                | Error::NotFound { .. }
                | Error::Unavailable { .. }
                | Error::NoAccess { .. },
            ) => Ok(()),
            Err(e) => Err(format!("{name} {said}: {e}")),
        }
    }

    fn change_records(&mut self, who: usize, calendar: &nodes::Node) -> Result<(), String> {
        let name = self.actors[who].name;
        let device = self.actors[who].device();
        let mut changes = Vec::new();
        let mut saved = Vec::new();
        for _ in 0..1 + self.dice.below(2) {
            let event = self.dice.pick(EVENTS).unwrap().to_string();
            if self.dice.often(15) {
                let kind = "event".into();
                changes.push(Change::Remove { kind, id: event });
                continue;
            }
            let mut record = Record::new("event", &event);
            for field in ["title", "place"] {
                if self.dice.often(60) {
                    self.count += 1;
                    let mut value = format!("{field} {}", self.count);
                    if self.dice.often(4) {
                        value += " forbidden";
                    }
                    let text = Value::from(value.clone()).to_string();
                    saved.push(Saved::Field(text));
                    record = record.with(field, value);
                }
            }
            changes.push(match self.dice.often(50) {
                true => Change::Put(record),
                false => Change::Patch(record),
            });
        }
        for change in &changes {
            let Some((kind, id)) = waiting::record_of(change) else {
                continue;
            };
            let sql = "SELECT fields FROM records
                         WHERE node = ?1 AND kind = ?2 AND id = ?3 AND fields NOT NULL
                       UNION SELECT fields FROM records_before
                         WHERE node = ?1 AND kind = ?2 AND id = ?3";
            let values: [&dyn rusqlite::ToSql; 3] = [&calendar.id.as_str(), &kind, &id];
            let had = |c: &rusqlite::Connection| {
                crate::db::all(c, sql, &values, |r| Ok(r.get::<_, String>(0)?))
            };
            for had in device.it.db.read(had).unwrap() {
                let mut had: nbk_driver::Fields = serde_json::from_str(&had).unwrap();
                if let Change::Put(now) | Change::Patch(now) = change {
                    had.retain(|field, _| now.fields.contains_key(field));
                }
                had.values()
                    .for_each(|value| texts(value, &mut self.over_fields));
            }
        }
        let said = format!(
            "{name} changes {} ({}): {changes:?}",
            calendar.name, calendar.id
        );
        let merge = op::Merge {
            r#ref: Target::from(calendar.id.clone()),
            base: calendar.have.unwrap_or(0),
            mine: None,
            changes,
            at: None,
        };
        match device.run(Request::from(Op::from(merge))) {
            Ok(_) => {
                self.tell(said);
                let values = saved.iter().filter_map(|saved| match saved {
                    Saved::Field(value) => Some(value.clone()),
                    _ => None,
                });
                let actor = &mut self.actors[who];
                actor.shows(&self.world, &values.collect(), &calendar.id, None, true);
                self.saved.extend(saved.into_iter().map(|it| (name, it)));
                Ok(())
            }
            Err(Error::NotFound { .. } | Error::Unavailable { .. } | Error::NoAccess { .. }) => {
                Ok(())
            }
            Err(e) => Err(format!("{said}: {e}")),
        }
    }

    /// The server is put back from the last backup. What was confirmed since and is
    /// on no device is lost with it, and nothing else.
    fn restore(&mut self, skips: bool, access: bool) -> Result<(), String> {
        let Some(backup) = self.backup.clone() else {
            return Ok(());
        };
        let (mut hashes, mut values) = (BTreeSet::new(), BTreeSet::new());
        for actor in &mut self.actors {
            let device = actor.device();
            // One with little room may clear what it has before it hears of this.
            let keeps = actor.room.is_none();
            let mut held = BTreeSet::new();
            let read = device.it.db.read(|c| {
                for id in crate::db::all(c, "SELECT id FROM nodes", &[], |r| crate::db::id(r, 0))? {
                    let node = nodes::get(c, &id)?;
                    // The trash is lost with everything else.
                    if !nodes::is_live(c, &id)? {
                        continue;
                    }
                    let sql = "SELECT iif(same, fields, told) FROM records WHERE node = ?1";
                    let all = crate::db::all(c, sql, &[&id.as_str()], |r| {
                        Ok(r.get::<_, Option<String>>(0)?)
                    });
                    for told in all?.into_iter().flatten() {
                        texts(&serde_json::from_str(&told)?, &mut values);
                    }
                    // With an edit on top, what the server had may be cleared until the
                    // device hears of this, because it was safe there.
                    held.extend(node.hash.filter(|_| keeps));
                }
                for wait in waiting::everything(c)? {
                    held.extend(wait.contents().map(|(hash, _)| hash.to_owned()));
                    texts(&serde_json::to_value(&wait.what)?, &mut values);
                }
                Ok(())
            });
            read.map_err(|e| e.to_string())?;
            let near = |hash: &String| matches!(device.it.find_contents(hash), Ok(Some(_)));
            held.retain(near);
            hashes.extend(held);
            for (_, note) in device.status().map_err(|e| e.to_string())?.notes {
                match note {
                    Note::Kept { hash, .. } => _ = hashes.insert(hash),
                    Note::Refused { was, .. } => texts(&was, &mut values),
                    _ => {}
                }
            }
        }
        // What never got to the server was for whoever could open where it goes.
        for actor in &mut self.actors {
            let waits = actor.device().it.db.read(waiting::everything);
            for wait in waits.map_err(|e| e.to_string())? {
                let mut brings = BTreeSet::new();
                texts(&serde_json::to_value(&wait.what).unwrap(), &mut brings);
                if let (Some(_), Some(id)) = (&wait.into, &wait.node) {
                    brings.extend(actor.inside(id));
                }
                if let Some(place) = wait.into.as_ref().or(wait.node.as_ref()) {
                    actor.shows(&self.world, &brings, place, wait.node.as_ref(), false);
                }
            }
        }
        if access {
            hashes.clear();
            values.clear();
        }
        let versions = backup.nodes.values().flat_map(|node| &node.versions);
        let mut there: BTreeSet<_> = versions.map(|(_, hash)| hash.clone()).collect();
        there.extend(
            backup
                .values
                .iter()
                .map(|(_, _, _, _, value)| value.clone()),
        );
        self.saved.retain(|(_, saved)| {
            let (it, held) = match saved {
                Saved::Contents(hash, on) | Saved::OnDisk(hash, on) => {
                    self.over.extend(on.clone());
                    (hash, hashes.contains(hash))
                }
                Saved::Field(value) => (value, values.contains(value)),
            };
            if held && !there.contains(it) {
                self.loose.insert(it.clone());
            }
            held || there.contains(it)
        });
        // A device that never heard that somebody lost access cannot know it by now.
        let mut unheard = Vec::new();
        for actor in &mut self.actors {
            let db = &actor.device().it.db;
            let last = db.read(|c| Ok((crate::about::last(c)?, crate::about::mark(c)?)));
            let (last, mark) = last.map_err(|e| e.to_string())?;
            let world = crate::hold(&self.world);
            unheard.extend(world.lost_since(last.unwrap_or_default(), mark.as_deref()));
        }
        let mut world = crate::hold(&self.world);
        world.put_back(backup, skips);
        for user in &unheard {
            world.nobody_minds_that(user);
        }
        drop(world);
        self.tell(format!("the server is put back, {skips}"));
        Ok(())
    }

    /// One round: somebody does something, or something goes wrong.
    pub fn round(&mut self, trouble: Trouble) -> Result<(), String> {
        if trouble.elsewhere && self.dice.often(10) {
            let mut world = crate::hold(&self.world);
            let all = world.nodes.iter();
            let files = all.filter(|(id, node)| node.kind == "file" && !world.is_trashed(id));
            let files: Vec<_> = files.map(|(id, _)| id.clone()).collect();
            if let Some(file) = self.dice.pick(&files) {
                self.count += 1;
                let text = format!("from elsewhere {}", self.count);
                // Whoever is there has what is there in front of them.
                let on = world.nodes[file].hash().cloned();
                world.write_there(file, &text);
                drop(world);
                let saved = Saved::Contents(hash_of(text.as_bytes()), on);
                self.saved.push(("somebody elsewhere", saved));
                let said = format!("{file} is changed elsewhere: {text}");
                self.tell(said);
            }
            return Ok(());
        }
        if trouble.restores && self.dice.often(6) {
            if self.dice.often(60) {
                self.backup = Some(crate::hold(&self.world).clone());
                self.tell("a backup is made".into());
                return Ok(());
            }
            let skips = self.dice.often(50);
            self.restore(skips, trouble.access)?;
            // It was off for that, so whoever is connected notices.
            for actor in &mut self.actors {
                actor.device().nudge();
            }
            return Ok(());
        }
        let who = self.dice.below(self.actors.len());
        let what = self.dice.below(100);
        if what < 45 {
            if trouble.alone && who != 0 {
                return Ok(());
            }
            return self.act(who);
        }
        if what < 80 {
            for _ in 0..1 + self.dice.below(12) {
                if !self.actors[who].step()? {
                    break;
                }
            }
            return Ok(());
        }
        let actor = &mut self.actors[who];
        if what < 90 && trouble.cuts {
            let said = match self.dice.below(6) {
                0 => {
                    actor.line.plug(false);
                    "loses the connection"
                }
                1 => {
                    let after = self.dice.often(50);
                    actor.line.breaks_in(self.dice.below(8) as u32, after);
                    "is going to lose the connection"
                }
                2 => {
                    actor
                        .line
                        .is_short(self.dice.below(200) as u64, self.dice.often(50));
                    "gets half of something"
                }
                _ => {
                    actor.line.plug(true);
                    actor.device().nudge();
                    "has a connection"
                }
            };
            let said = format!("{} {said}", actor.name);
            self.tell(said);
            return Ok(());
        }
        if what < 94 && trouble.kills {
            let said = format!("{} is killed", actor.name);
            if self.dice.often(30) {
                actor.end();
            } else {
                faults::die_in(Some(self.dice.below(25) as u32));
                for _ in 0..20 {
                    if !actor.step()? {
                        break;
                    }
                }
                faults::die_in(None);
            }
            self.tell(said);
            return Ok(());
        }
        if what < 96 {
            // Somebody sets the clock, forward or back.
            let by = self.dice.below(100_000_000_000) as i64 - 50_000_000_000;
            actor.clock.now.fetch_add(by, Ordering::Relaxed);
            actor.clock.running.fetch_add(20_000, Ordering::Relaxed);
            return Ok(());
        }
        // Whoever starts over finds what it missed, just as when access changes.
        let cuts_off = std::env::var("NBK_NO_CUT").is_err();
        if what == 96 && cuts_off && trouble.kills && trouble.access && self.dice.often(60) {
            return self.cut_off_for_a_while(who);
        }
        let mut world = crate::hold(&self.world);
        if what == 96 {
            world.restart();
            return Ok(());
        }
        if !trouble.access {
            return Ok(());
        }
        let folders: Vec<_> = world
            .nodes
            .iter()
            .filter(|(_, n)| n.holds)
            .map(|(id, _)| id.clone())
            .collect();
        let Some(folder) = self.dice.pick(&folders).cloned() else {
            return Ok(());
        };
        let said = if self.dice.often(25) && folder != id(TOP) {
            let on = !world.nodes[&folder].limited;
            world.limit(&folder, on);
            format!("{folder} is limited: {on}")
        } else {
            let level = *self
                .dice
                .pick(&[
                    None,
                    Some(Level::Read),
                    Some(Level::Write),
                    Some(Level::Write),
                ])
                .unwrap();
            world.share(folder.as_str(), "dana", level);
            format!("dana gets {level:?} at {folder}")
        };
        drop(world);
        self.tell(said);
        Ok(())
    }

    /// Whether somebody can open something right now.
    pub fn may_open(&self, who: usize, node: &NodeId) -> bool {
        let world = crate::hold(&self.world);
        world.level(&self.actors[who].user, node).is_some()
    }

    /// Somebody turns a device off and on again. It may end in the middle of
    /// forgetting.
    fn cut_off_for_a_while(&mut self, who: usize) -> Result<(), String> {
        let actor = &mut self.actors[who];
        let said = format!("{} is cut off for a while", actor.name);
        actor.line.plug(true);
        actor.line.cut_off(true);
        actor.device().nudge();
        if self.dice.often(50) {
            faults::die_in(Some(self.dice.below(3) as u32));
        }
        actor.step()?;
        faults::die_in(None);
        actor.settle()?;
        let device = actor.device();
        let there = device.it.cache.list().map_err(|e| e.to_string())?;
        let only_here = device.it.db.read(|c| device.it.only_here(c));
        let only_here = only_here.map_err(|e| e.to_string())?;
        if let Some(left) = there.iter().find(|hash| !only_here.contains(*hash)) {
            return Err(format!("{said}, and {left} is still on its disk"));
        }
        actor.line.cut_off(false);
        actor.settle()?;
        if who < 2 {
            match device.always(&id(TOP).into(), true) {
                // Not open to them right now. It is looked at once it is.
                Ok(()) | Err(Error::NoAccess { .. } | Error::NotFound { .. }) => {}
                Err(e) => return Err(format!("{said}: {e}")),
            }
        }
        self.tell(said);
        Ok(())
    }

    /// Everybody has a connection again and all the time they need.
    pub fn end(&mut self) -> Result<(), String> {
        self.settle_all()?;
        self.look()
    }

    pub fn settle_all(&mut self) -> Result<(), String> {
        self.tell("everything calms down".into());
        self.calm(true);
        let done = self.settle_everybody();
        self.calm(false);
        done
    }

    /// Whether those in the same room leave everything as it is for a while.
    fn calm(&mut self, on: bool) {
        if let Some(room) = &mut crate::hold(&self.world).room {
            room.calm = on;
        }
    }

    fn settle_everybody(&mut self) -> Result<(), String> {
        for actor in &mut self.actors {
            actor.line.plug(true);
        }
        // Whoever lost everything and got it back wants to follow it again.
        for i in 0..2 {
            let may = crate::hold(&self.world).level(&self.actors[i].user, &id(TOP));
            if may.is_some() {
                self.actors[i].settle()?;
                let device = self.actors[i].device();
                let top = Target::from(id(TOP));
                match device.always(&top, true) {
                    // In a room, it can be taken away while something is on its way.
                    Ok(()) | Err(Error::NoAccess { .. } | Error::NotFound { .. }) => {}
                    Err(e) => return Err(format!("top: {e}")),
                }
            }
        }
        // What one sends is news for the others.
        let mut settle = || {
            for _ in 0..4 {
                for actor in &mut self.actors {
                    actor.settle()?;
                }
            }
            Ok::<_, String>(())
        };
        settle()?;
        if let Some(leak) = crate::hold(&self.world).leaks.first() {
            return Err(leak.clone());
        }
        // Then everybody looks who can open what, and lets the rest go back.
        crate::hold(&self.world).nobody_minds();
        let mut held = false;
        for actor in &mut self.actors {
            let device = actor.device();
            if device.status().map_err(|e| e.to_string())?.held {
                device.give_back().map_err(|e| e.to_string())?;
                held = true;
            }
        }
        match held {
            true => self.settle_again(),
            false => Ok(()),
        }
    }

    fn settle_again(&mut self) -> Result<(), String> {
        self.tell("everybody says that it may go back".into());
        for _ in 0..4 {
            for actor in &mut self.actors {
                actor.settle()?;
            }
        }
        Ok(())
    }

    /// Whether everything is the same everywhere, and nothing is lost.
    pub fn look(&mut self) -> Result<(), String> {
        let mut found = BTreeSet::new();
        let mut fields = BTreeSet::new();
        for who in 0..self.actors.len() {
            self.compare(who)?;
            if let Some(twice) = self.actors[who].twice() {
                return Err(format!("on {}: {twice}", self.actors[who].name));
            }
            let (name, device) = (self.actors[who].name, self.actors[who].device());
            for (_, note) in device.status().map_err(|e| e.to_string())?.notes {
                match note {
                    Note::Kept { hash, .. } => {
                        let mut bytes = Vec::new();
                        let read = device.kept(&hash).map(|mut f| f.read_to_end(&mut bytes));
                        if read.is_err() || hash_of(&bytes) != hash {
                            return Err(format!("{name} does not have what it kept"));
                        }
                        found.insert(hash);
                    }
                    Note::Refused { was, .. } => {
                        texts(&was, &mut fields);
                    }
                    _ => {}
                }
            }
            for wait in device.it.db.read(waiting::everything).unwrap() {
                texts(&serde_json::to_value(&wait.what).unwrap(), &mut fields);
                let Some((hash, _)) = wait.contents() else {
                    continue;
                };
                if !device.it.cache.has(hash) {
                    return Err(format!("{name} waits to send what it does not have"));
                }
                found.insert(hash.to_owned());
            }
        }
        let world = crate::hold(&self.world);
        if let Some(twice) = world.twice.first() {
            return Err(format!("this was done twice: {twice}"));
        }
        // What nobody wrote over is what somebody sees, and not only a version in
        // the history that nobody knows to look for.
        let mut seen = found.clone();
        seen.extend(self.thrown.iter().cloned());
        let found_by = |id: &NodeId| {
            let way = world.way(id);
            let within = way.iter().any(|up| self.unseen.contains(up));
            // Whoever threw the folder away could not open this, and nobody told them that
            // it was in there.
            let closed = way.iter().any(|up| {
                let by = world.nodes[up].trashed.as_ref();
                by.is_some_and(|(by, _)| up != id && world.level(by, id).is_none())
            });
            within || closed || !world.is_trashed(id)
        };
        let heads = world.nodes.iter().filter(|(id, _)| found_by(id));
        seen.extend(heads.filter_map(|(_, node)| node.hash().cloned()));
        let over = self.saved.iter().filter_map(|(_, saved)| match saved {
            Saved::Contents(_, on) | Saved::OnDisk(_, on) => on.as_ref(),
            Saved::Field(..) => None,
        });
        let over: BTreeSet<_> = over.chain(&self.over).collect();
        // A device that wrote over something it had not fetched, or threw it away, knew
        // it by its mark.
        let marked = world.unread.iter().filter(|(node, hash)| {
            let mark = world.mark(node, hash);
            mark.is_some_and(|mark| over.contains(&mark) || self.thrown.contains(&mark))
        });
        let marked: BTreeSet<_> = marked.map(|(_, hash)| hash).collect();
        let over: BTreeSet<_> = over.into_iter().chain(marked).collect();
        for (who, saved) in &self.saved {
            if let Saved::Contents(hash, _) | Saved::OnDisk(hash, _) = saved
                && !over.contains(hash)
                && !seen.contains(hash)
            {
                let holds = |node: &&super::world::Node| node.versions.iter().any(|v| v.1 == *hash);
                let place = world.nodes.iter().filter(|(_, node)| holds(node));
                let place = place.map(|(id, node)| {
                    let way: Vec<_> = world.way(id).iter().map(NodeId::to_string).collect();
                    let short = |hash: &String| hash[..6].to_owned();
                    let versions: Vec<_> = node.versions.iter().map(|v| short(&v.1)).collect();
                    format!("{way:?} {} {versions:?} {:?}", node.name, node.trashed)
                });
                let place: Vec<_> = place.collect();
                let short = &hash[..6];
                return Err(format!(
                    "{who} saved {short}, and nobody would find it in {place:?}"
                ));
            }
        }
        let versions = world.nodes.values().flat_map(|node| &node.versions);
        found.extend(versions.map(|(_, hash)| hash.clone()));
        fields.extend(world.values.iter().map(|(_, _, _, _, value)| value.clone()));
        for (who, saved) in &self.saved {
            let there = match saved {
                Saved::Contents(hash, _) => {
                    let over = over.contains(hash) || self.thrown.contains(hash);
                    found.contains(hash) || self.loose.contains(hash) && over
                }
                // Checked above.
                Saved::OnDisk(..) => true,
                Saved::Field(value) => {
                    let over = self.over_fields.contains(value);
                    fields.contains(value) || self.loose.contains(value) && over
                }
            };
            if !there {
                return Err(format!("{who} saved {saved:?}, and it is nowhere"));
            }
        }
        Ok(())
    }

    /// Whether a device has what its user can open, and nothing else.
    fn compare(&mut self, who: usize) -> Result<(), String> {
        let (name, user) = (self.actors[who].name, self.actors[who].user.clone());
        let device = self.actors[who].device();
        let world = crate::hold(&self.world);
        let mut wrong: Vec<String> = Vec::new();
        let seen = device.it.db.read(|c| {
            for wait in waiting::everything(c)? {
                // Only what it may not put there can still be here.
                let node = wait
                    .node
                    .as_ref()
                    .and_then(|id| nodes::find(c, id).unwrap());
                let new = node.filter(|node| node.told.is_none());
                let make = new.is_some();
                // Where it was on the way there makes no difference.
                let folder = new.map_or(wait.into.clone(), |node| node.parent);
                let may = folder.as_ref().is_some_and(|folder| {
                    let there = world.nodes.contains_key(folder);
                    there && world.level(&user, folder) >= Some(Level::Write)
                });
                if wait.stuck.is_none() && !make || may {
                    let all = waiting::everything(c)?;
                    wrong.push(format!("this still waits: {wait:?}, of {all:?}"));
                }
            }
            let sql = "SELECT id FROM nodes";
            let mut here = BTreeMap::new();
            for id in crate::db::all(c, sql, &[], |r| crate::db::id(r, 0))? {
                here.insert(id.clone(), nodes::get(c, &id)?);
            }
            for (id, node) in &here {
                let Some(told) = &node.told else { continue };
                let Some(real) = world.nodes.get(id) else {
                    wrong.push(format!("{id} does not exist: {node:?}"));
                    continue;
                };
                let level = world.level(&user, id);
                if level.is_none() && node.is_closed() {
                    // Only its name, as it was when the folder was last looked at.
                    continue;
                }
                if world.is_trashed(id) {
                    if nodes::is_live(c, id)? {
                        wrong.push(format!(
                            "{id} is in the trash and still here, in {:?}",
                            world.way(id)
                        ));
                    }
                    continue;
                }
                let parent = real.parent.as_ref();
                let parent = parent.filter(|p| level.is_some() && world.level(&user, p).is_some());
                let same = node.name == real.name
                    && node.kind == real.kind
                    && told.level == level
                    && (level.is_none() || node.hash.as_ref() == real.hash() || {
                        // It has not come here yet.
                        let mark = real.hash().and_then(|hash| world.mark(id, hash));
                        node.keep == Keep::Online && mark.is_some() && node.hash == mark
                    })
                    && (level.is_none() || node.parent.as_ref() == parent)
                    && !node.gone;
                if !same {
                    wrong.push(format!(
                        "{id} is {node:?} here and {real:?} there, {level:?}"
                    ));
                }
                if node.keep == Keep::Online || level.is_none() {
                    continue;
                }
                if let Some(hash) = real.hash() {
                    let mut bytes = Vec::new();
                    // Perhaps only as a file in somebody's folder.
                    if let Some(path) = device.it.find_contents(hash).unwrap() {
                        bytes = std::fs::read(path).unwrap();
                    }
                    if hash_of(&bytes) != *hash {
                        wrong.push(format!("{id} should be here and is not"));
                    }
                }
                let sql = "SELECT kind, id, fields FROM records WHERE node = ?1";
                let records = crate::db::all(c, sql, &[&id.as_str()], |r| {
                    let fields: Option<String> = r.get(2)?;
                    Ok(((r.get(0)?, r.get(1)?), fields.unwrap_or_default()))
                })?;
                let records: BTreeMap<(String, String), String> = records.into_iter().collect();
                let theirs = real.records.iter();
                let theirs =
                    theirs.map(|(k, (_, f))| (k.clone(), serde_json::to_string(f).unwrap()));
                let theirs: BTreeMap<_, _> = theirs.collect();
                if records != theirs {
                    wrong.push(format!(
                        "the records in {id} are {records:?} and not {theirs:?}"
                    ));
                }
            }
            // Whoever always syncs everything has everything.
            if here
                .get(&id(TOP))
                .is_some_and(|top| top.keep == Keep::Always)
            {
                for id in world.nodes.keys() {
                    let parent = world.nodes[id].parent.as_ref();
                    let listed = parent.is_none_or(|p| world.level(&user, p).is_some());
                    let within = world
                        .way(id)
                        .iter()
                        .rev()
                        .skip(1)
                        .all(|up| world.level(&user, up).is_some());
                    // Nobody hears that something closed to them was moved. They see it
                    // once they look at the folder again.
                    if world.level(&user, id).is_none() && world.was_moved(id) {
                        continue;
                    }
                    if listed && within && !world.is_trashed(id) && !here.contains_key(id) {
                        let way = world.way(id);
                        let held = way.get(1).and_then(|up| here.get(up));
                        wrong.push(format!("{id} is missing, in {way:?}, which is {held:?}"));
                    }
                }
            }
            Ok(())
        });
        seen.map_err(|e| e.to_string())?;
        match wrong.first() {
            Some(_) => Err(format!("on {name}: {}", wrong.join("\n    "))),
            None => Ok(()),
        }
    }

    /// Writes something into the story.
    pub fn also(&mut self, what: Vec<String>) {
        self.story.extend(what);
    }

    /// The last things that happened, for whoever has to find out why.
    pub fn story(&self) -> String {
        let from = self.story.len().saturating_sub(40);
        self.story[from..].join("\n")
    }
}

fn texts(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(_) => {
            out.insert(value.to_string());
        }
        Value::Array(all) => all.iter().for_each(|one| texts(one, out)),
        Value::Object(all) => all.values().for_each(|one| texts(one, out)),
        _ => {}
    }
}

/// Plays once from start to end.
pub fn play(seed: u64, rounds: usize, trouble: Trouble) -> Result<(), String> {
    let mut play = Play::new(seed);
    if trouble.room {
        let room = super::near::Room::new(seed, trouble.access);
        crate::hold(&play.world).room = Some(room);
    }
    let done = catch_unwind(AssertUnwindSafe(|| {
        play.begin()?;
        for round in 0..rounds {
            play.round(trouble)?;
            // Now and then everybody rests, so that a loss is found close to
            // where it happened.
            if round % 100 == 99 {
                play.end()?;
            }
        }
        play.end()
    }));
    let done = done.unwrap_or_else(|why| {
        faults::die_in(None);
        let text = why.downcast_ref::<String>().cloned();
        Err(text.unwrap_or_else(|| "a panic".into()))
    });
    done.map_err(|e| format!("seed {seed}, {rounds} rounds: {e}\n{}", play.story()))
}

pub fn number(name: &str, or: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(or)
}

/// Plays many times, side by side, until one ends badly. Says how many there
/// were. Stops early after `NBK_SECONDS`, for whoever looks for trouble with an
/// endless list of seeds. With `NBK_GO_ON` it only says which ones ended badly.
fn play_many(
    seeds: std::ops::Range<u64>,
    rounds: usize,
    trouble: Trouble,
    flaw: Option<&'static str>,
) -> Result<u64, String> {
    side_by_side(seeds, flaw, |seed| play(seed, rounds, trouble))
}

/// Plays anything with many seeds, a few at a time.
pub fn side_by_side(
    seeds: std::ops::Range<u64>,
    flaw: Option<&'static str>,
    play: impl Fn(u64) -> Result<(), String> + Sync,
) -> Result<u64, String> {
    let next = AtomicU64::new(seeds.start);
    let played = AtomicU64::new(0);
    let failed = Mutex::new(None);
    let seconds = Duration::from_secs(number("NBK_SECONDS", 3600) as u64);
    let began = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    let over = crate::hold(&failed).is_some() || began.elapsed() > seconds;
                    if seed >= seeds.end || over {
                        return;
                    }
                    match faults::with_flaw(flaw, || play(seed)) {
                        Ok(()) => played.fetch_add(1, Ordering::Relaxed),
                        Err(e) if std::env::var("NBK_GO_ON").is_ok() => {
                            println!("{}", e.lines().next().unwrap_or_default());
                            played.fetch_add(1, Ordering::Relaxed)
                        }
                        Err(e) => {
                            crate::hold(&failed).get_or_insert(e);
                            return;
                        }
                    };
                }
            });
        }
    });
    let played = played.into_inner();
    failed.into_inner().unwrap().map_or(Ok(played), Err)
}

/// The proof: many plays with many seeds. `NBK_FROM`, `NBK_SEEDS` and
/// `NBK_ROUNDS` choose others.
#[test]
fn many_plays() {
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 24) as u64);
    let rounds = number("NBK_ROUNDS", 120);
    match play_many(from..from + seeds, rounds, EVERYTHING, None) {
        Ok(played) => println!("{played} plays of {rounds} rounds from seed {from}"),
        Err(e) => panic!("{e}"),
    }
}

/// The same with a server that is put back from a backup now and then.
#[test]
fn many_plays_with_backups() {
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 24) as u64);
    let rounds = number("NBK_ROUNDS", 120);
    match play_many(from..from + seeds, rounds, RESTORES, None) {
        Ok(played) => println!("{played} plays of {rounds} rounds from seed {from}"),
        Err(e) => panic!("{e}"),
    }
}

/// The same while access changes. Whoever lost it, and got it back because the server
/// forgot that, does not get to see what was written meanwhile.
#[test]
fn many_plays_with_backups_and_access() {
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 24) as u64);
    let rounds = number("NBK_ROUNDS", 120);
    match play_many(from..from + seeds, rounds, RESTORES_AND_ACCESS, None) {
        Ok(played) => println!("{played} plays of {rounds} rounds from seed {from}"),
        Err(e) => panic!("{e}"),
    }
}

/// A thousand rounds in one go.
#[test]
fn a_thousand_rounds() {
    let seed = number("NBK_SEED", 7) as u64;
    play(seed, 1000, EVERYTHING).unwrap_or_else(|e| panic!("{e}"));
}

/// The same with files that others change on another server.
#[test]
fn many_plays_with_files_from_elsewhere() {
    let trouble = Trouble {
        elsewhere: true,
        ..EVERYTHING
    };
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 24) as u64);
    let rounds = number("NBK_ROUNDS", 120);
    if let Err(e) = play_many(from..from + seeds, rounds, trouble, None) {
        panic!("{e}");
    }
}

/// The same with all of them in one room, where they pass files to each other. Some
/// lie or break off, and access goes away while something is on its way.
#[test]
fn many_plays_in_one_room() {
    let trouble = Trouble {
        room: true,
        ..EVERYTHING
    };
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 24) as u64);
    let rounds = number("NBK_ROUNDS", 120);
    let before = super::near::passed_on();
    if let Err(e) = play_many(from..from + seeds, rounds, trouble, None) {
        panic!("{e}");
    }
    // Otherwise this would be the same as the others.
    let passed = super::near::passed_on() - before;
    println!("{passed} bytes went from one to another");
    assert!(passed > 0);
}

/// All of it at once: they pass files to each other, access changes, others change
/// files on another server, and ours is put back from a backup now and then.
#[test]
fn many_plays_with_everything() {
    let trouble = Trouble {
        room: true,
        elsewhere: true,
        ..RESTORES_AND_ACCESS
    };
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 24) as u64);
    let rounds = number("NBK_ROUNDS", 120);
    match play_many(from..from + seeds, rounds, trouble, None) {
        Ok(played) => println!("{played} plays of {rounds} rounds from seed {from}"),
        Err(e) => panic!("{e}"),
    }
}

/// Copies of the engine that each do one thing wrong.
const FLAWS: &[&str] = &[
    "writes over what somebody else wrote",
    "throws away what somebody else changed",
    "forgets a change before the server has it",
    "forgets what was changed in something thrown away",
    "throws away what cannot be sent",
    "clears what the server does not have",
    "does not notice that access was taken",
    "goes on from a place it has not reached",
    "takes half of the contents for all of them",
    "sends the same thing as if it was new",
];

/// The plays are worth something only if they notice a loss.
#[test]
fn every_flaw_is_noticed() {
    std::thread::scope(|scope| {
        for flaw in FLAWS {
            scope.spawn(move || {
                // A device that looks at everything again would find what it missed.
                let trouble = Trouble {
                    access: *flaw != "goes on from a place it has not reached",
                    ..EVERYTHING
                };
                let found = play_many(
                    5000..5000 + number("NBK_FLAWS", 1500) as u64,
                    120,
                    trouble,
                    Some(flaw),
                );
                let found = found.expect_err(&format!("nobody noticed: {flaw}"));
                let first = found.lines().next().unwrap_or_default();
                // It has to be because of the flaw.
                let seed = first.split(&[' ', ','][..]).nth(1);
                let seed = seed.and_then(|seed| seed.parse().ok()).unwrap();
                play(seed, 120, trouble).unwrap_or_else(|e| panic!("without a flaw: {e}"));
                println!("{flaw}: {}", first.chars().take(160).collect::<String>());
            });
        }
    });
}

/// Plays with the seed and the rounds of your choice.
#[test]
fn one_play() {
    let (seed, rounds) = (number("NBK_SEED", 1), number("NBK_ROUNDS", 200));
    let trouble = match number("NBK_RESTORES", 0) {
        0 => EVERYTHING,
        1 => RESTORES,
        _ => RESTORES_AND_ACCESS,
    };
    play(seed as u64, rounds, trouble).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn nothing_goes_wrong_when_nothing_goes_wrong() {
    let trouble = Trouble {
        cuts: false,
        kills: false,
        access: false,
        restores: false,
        alone: false,
        elsewhere: false,
        room: false,
    };
    for seed in 0..number("NBK_SEEDS", 8) as u64 {
        play(1000 + seed, 100, trouble).unwrap();
    }
}

/// A device by itself never makes a second version of anything, and everything it
/// did happened once.
#[test]
fn a_device_alone_sends_everything_once() {
    let trouble = Trouble {
        alone: true,
        access: false,
        ..EVERYTHING
    };
    for seed in 0..number("NBK_SEEDS", 8) as u64 {
        let mut play = Play::new(2000 + seed);
        let done = (|| {
            play.begin()?;
            for _ in 0..150 {
                play.round(trouble)?;
            }
            play.end()
        })();
        done.unwrap_or_else(|e: String| panic!("seed {}: {e}\n{}", 2000 + seed, play.story()));
        let world = crate::hold(&play.world);
        for (id, node) in &world.nodes {
            assert!(
                !node.name.contains("(from"),
                "seed {seed}: {id} is {}",
                node.name
            );
            let mut versions = node.versions.clone();
            versions.dedup_by_key(|(_, hash)| hash.clone());
            assert_eq!(versions, node.versions, "seed {seed}: {id} was sent twice");
        }
    }
}

/// The ref that something made on a device has, for tests that look closer.
pub fn made(ran: Ran) -> Ref {
    match ran {
        Ran::Done(op::Answer::Create(made)) => made.entry.r#ref,
        other => panic!("{other:?}"),
    }
}
