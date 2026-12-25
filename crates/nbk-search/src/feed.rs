//! Keeping up with the tree.
//!
//! [`Index::follow`] reads the list of changes to its end and takes what it says
//! about nodes into the map in memory: where they are, and who can open them.
//! That is quick, so every search does it first, and a change of access counts at
//! once. It only notes down which texts have to be read again.
//!
//! [`Index::work`] does the rest, a bite at a time: it writes down what was
//! followed, and then reads texts. How far it got is saved in the same step as
//! what it read. So it can be killed anywhere, and goes on from there.

use crate::db::{Db, Fault, Result, fact, set_fact};
use crate::map::{DEEP, GONE, HOLDS, MARKED, MOST, Map, Mark, Node, Num, TRASHED};
use crate::place::{self, Place, SLOTS, minute};
use crate::sections::{self, Sheet, sections};
use crate::source::{Moved, Names, Opened, Scraped, Source, Spot, Touched};
use crate::words::{Words, tidy};
use crate::{Index, guess, hold, tags};
use nbk_core::{NodeId, Part, Ref, Time, UserId};
use nbk_driver::Value;
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// How far the index is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    /// Whether it still has to find out which nodes there are. Until then, names
    /// can be missing from results.
    pub looking_around: bool,
    /// Nodes it knows.
    pub nodes: u64,
    /// How many of them have text that was not read yet. While this is not 0,
    /// there is something to do.
    pub waiting: u64,
    /// How many texts were read since the index was opened.
    pub read: u64,
}

/// What has to be looked at. The order is the order to do it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
enum What {
    /// It is gone, and so is everything that was in it.
    Remove = 0,
    /// Which nodes are in it.
    List = 1,
    /// Its contents changed just now, or something in it did.
    Contents = 2,
    Inside = 3,
    /// A record changed that other texts in the node were made with.
    MadeWith = 4,
    /// The same for what was there before the index was.
    OldContents = 5,
    OldInside = 6,
}

impl What {
    fn read(number: u8) -> Self {
        match number {
            0 => Self::Remove,
            1 => Self::List,
            2 => Self::Contents,
            3 => Self::Inside,
            4 => Self::MadeWith,
            5 => Self::OldContents,
            _ => Self::OldInside,
        }
    }
}

/// What the map knows and the file does not.
#[derive(Default)]
pub(crate) struct New {
    /// The last change that was followed, and when it was made. `None` before the
    /// first.
    last: Option<(i64, Time)>,
    /// Whether it was compared with the list of changes since the index was
    /// opened.
    checked: bool,
    /// Whether what people opened before the index was made is in it.
    used: bool,
    /// How the last ones to change are now. `None` if they are gone.
    nodes: BTreeMap<Num, Option<Arc<Spot>>>,
    /// Their numbers, because the file does not have those either.
    nums: HashMap<NodeId, Num>,
    /// What has to be looked at, each with a number of its own. It stays in here
    /// until the file has it as well, so that it is always in one of the two.
    looks: BTreeMap<(What, Num), u64>,
    turn: u64,
}

impl New {
    /// The nodes whose rows in the file may be out of date.
    pub fn unsettled(&self) -> impl Iterator<Item = Num> {
        self.nodes.keys().copied()
    }

    pub fn num(&self, id: &NodeId) -> Option<Num> {
        self.nums.get(id).copied()
    }

    pub fn nums(&self) -> HashMap<NodeId, Num> {
        self.nums.clone()
    }

    fn look(&mut self, what: What, num: Num) {
        self.turn += 1;
        self.looks.insert((what, num), self.turn);
    }

    /// What nodes are called now, where the file may still have an old name.
    pub fn names(&self) -> HashMap<Num, String> {
        let nodes = self.nodes.iter();
        let named = nodes.filter_map(|(num, spot)| Some((*num, tidy(&spot.as_ref()?.name))));
        named.collect()
    }

    /// Nodes that something is still to be read of.
    pub fn waiting(&self) -> HashSet<Num> {
        let looks = self.looks.keys().filter(|(what, _)| *what != What::Remove);
        looks.map(|(_, num)| *num).collect()
    }

    /// Nodes with something in them that may be different from what was read.
    pub fn late(&self) -> HashSet<Num> {
        let late = |what: What| matches!(what, What::Contents | What::Inside);
        let looks = self.looks.keys().filter(|(what, _)| late(*what));
        looks.map(|(_, num)| *num).collect()
    }
}

/// What only whoever works needs.
#[derive(Default)]
pub(crate) struct Worker {
    /// Words that are in the file already, as hashes.
    known: HashSet<u64>,
    kinds: usize,
    read: u64,
    /// Where the next free minute is, for nodes where very much happened in one.
    crowded: HashMap<(Num, i64), i64>,
    /// How far what could not be read before was tried again, since the index
    /// was opened. `None` at the end.
    again: Option<(Num, String, String)>,
    tried_again: bool,
}

/// How many nodes, changes or records to ask for at a time.
const PAGE: usize = 500;
/// How many new nodes are written in one step.
const MANY: usize = 4000;
/// How long one bite of work takes, more or less.
const BITE: Duration = Duration::from_millis(200);
/// How many bytes of text go into one step.
const MEAL: usize = 4 * 1024 * 1024;
/// How far back openings are read when the index is made again.
const OPENINGS: usize = 20_000;

/// Reads the tree back into memory.
pub(crate) fn load(conn: &Connection) -> Result<(Map, New)> {
    let mut map = Map::default();
    let mut kinds = conn.prepare("SELECT id FROM kinds ORDER BY num")?;
    for id in kinds.query_map((), |row| row.get::<_, String>(0))? {
        map.kinds.number(&id?);
    }
    let mut marks: HashMap<Num, Mark> = HashMap::new();
    let mut marked =
        conn.prepare("SELECT num, mark FROM nodes INDEXED BY nodes_marked WHERE mark IS NOT NULL")?;
    let mut rows = marked.query(())?;
    while let Some(row) = rows.next()? {
        let mark = serde_json::from_str(row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?);
        marks.insert(row.get(0)?, mark.map_err(|_| Fault::Damaged)?);
    }
    // The highest number first, so that the map grows once.
    let most: Option<Num> = conn.query_row("SELECT max(num) FROM nodes", (), |row| row.get(0))?;
    if let Some(most) = most {
        map.make_room(most);
    }
    let mut nodes =
        conn.prepare("SELECT num, parent, kind, flags FROM nodes INDEXED BY nodes_in_short")?;
    let mut rows = nodes.query(())?;
    while let Some(row) = rows.next()? {
        let node = Node {
            parent: row.get(1)?,
            kind: row.get(2)?,
            flags: row.get(3)?,
        };
        let num = row.get(0)?;
        map.set(num, node, marks.remove(&num));
    }
    // Numbers that were given out and are gone are not given out again.
    let past: i64 = fact(conn, "nums")?.unwrap_or(0);
    while i64::from(map.len()) < past {
        map.new_num();
    }
    let last = fact(conn, "last")?.zip(fact(conn, "last_at")?);
    let new = New {
        last,
        used: fact(conn, "used")?.is_some(),
        ..New::default()
    };
    Ok((map, new))
}

/// The number of a node in the file.
pub(crate) fn num_in_file(conn: &Connection, id: &str, owner: &str) -> Result<Option<Num>> {
    let mut ask = conn.prepare_cached("SELECT num FROM nodes WHERE id = ?1 AND owner = ?2")?;
    Ok(ask.query_row((id, owner), |row| row.get(0)).optional()?)
}

/// The rest of a ref, after the node.
pub(crate) fn rest(node: &NodeId, part: &Part) -> String {
    let at = Ref {
        node: node.clone(),
        part: Some(part.clone()),
    };
    let start = "node:".len() + node.as_str().len();
    at.to_string().split_off(start)
}

/// Something in a node, from the rest of its ref and whose it is.
pub(crate) fn thing(id: &NodeId, part: &str, owner: &str) -> Result<Moved> {
    let at: Ref = format!("node:{id}{part}")
        .parse()
        .map_err(|_| Fault::Damaged)?;
    Ok(Moved {
        part: at.part.ok_or(Fault::Damaged)?,
        owner: owner.parse().ok(),
        gone: false,
    })
}

impl Index {
    /// Reads the list of changes to its end. Every search does this first, so
    /// that access is always up to date. Nothing is written.
    pub fn follow(&self, source: &dyn Source) -> nbk_core::Result<()> {
        let done = self.try_to_follow(source);
        self.noticed(done)
    }

    fn try_to_follow(&self, source: &dyn Source) -> Result<()> {
        let _alone = hold(&self.following);
        if self.damaged.load(Ordering::Relaxed) {
            return Err(Fault::Damaged);
        }
        let (last, checked) = {
            let new = hold(&self.new);
            (new.last, new.checked)
        };
        let mut last = match last {
            None => return self.begin(source),
            Some(last) => last,
        };
        if !checked {
            // An older copy of the tree may have been put back. Then the same
            // numbers stand for other changes.
            let same = last.0 == 0 || {
                let there = source.changes(last.0 - 1, 1)?;
                there.first().is_some_and(|c| (c.number, c.at) == last)
            };
            if !same {
                return Err(Fault::Damaged);
            }
            let used = {
                let mut new = hold(&self.new);
                new.checked = true;
                new.used
            };
            if !used {
                self.read_openings(source)?;
            }
        }
        loop {
            let changes = source.changes(last.0, PAGE)?;
            let Some(end) = changes.last() else {
                return Ok(());
            };
            last = (end.number, end.at);
            let full = changes.len() == PAGE;
            let mut touched: BTreeMap<NodeId, BTreeSet<Touched>> = BTreeMap::new();
            for change in changes {
                touched.entry(change.node).or_default().insert(change.what);
            }
            for (id, what) in touched {
                self.touch(source, &id, &what)?;
            }
            hold(&self.new).last = Some(last);
            if !full {
                return Ok(());
            }
        }
    }

    /// Starts an index that knows nothing yet.
    fn begin(&self, source: &dyn Source) -> Result<()> {
        // First where the list of changes ends, then what there is. What changes
        // in between is read twice, and never missed.
        let end = source.last_change()?;
        let at = match end {
            0 => 0,
            _ => source.changes(end - 1, 1)?.first().map_or(0, |c| c.at),
        };
        if let Some(top) = source.top()? {
            self.put(top, true)?;
        }
        self.read_openings(source)?;
        let mut new = hold(&self.new);
        (new.last, new.checked) = (Some((end, at)), true);
        Ok(())
    }

    /// What people opened before this index was made.
    fn read_openings(&self, source: &dyn Source) -> Result<()> {
        let mut before = Time::MAX;
        let mut openings = Vec::new();
        while openings.len() < OPENINGS {
            let page = source.openings(before, PAGE)?;
            let Some(oldest) = page.last() else { break };
            if oldest.at >= before {
                break;
            }
            before = oldest.at;
            openings.extend(page);
        }
        openings.reverse();
        self.used.was_opened(openings);
        Ok(())
    }

    fn num(&self, id: &NodeId) -> Result<Option<Num>> {
        let new = hold(&self.new).num(id);
        match new {
            Some(num) => Ok(Some(num)),
            None => self.db().read(|conn| num_in_file(conn, id.as_str(), "")),
        }
    }

    fn touch(&self, source: &dyn Source, id: &NodeId, what: &BTreeSet<Touched>) -> Result<()> {
        let known = self.num(id)?;
        if known.is_none() || what.iter().any(|what| *what != Touched::Inside) {
            match (source.spot(id)?, known) {
                (Some(spot), _) => self.put_with_above(source, spot)?,
                (None, Some(num)) => return self.lose(num),
                (None, None) => return Ok(()),
            }
        }
        let Some(num) = self.num(id)? else {
            return Ok(());
        };
        let mut new = hold(&self.new);
        for what in what {
            match what {
                Touched::Node => {}
                Touched::Contents => new.look(What::Contents, num),
                Touched::Inside => new.look(What::Inside, num),
            }
        }
        Ok(())
    }

    /// A node is gone for good.
    fn lose(&self, num: Num) -> Result<()> {
        let mut map = self.map.write().unwrap_or_else(|e| e.into_inner());
        let node = Node {
            flags: GONE,
            ..map.node(num)
        };
        map.set(num, node, None);
        let mut new = hold(&self.new);
        new.nodes.insert(num, None);
        new.look(What::Remove, num);
        Ok(())
    }

    /// Takes in how a node is now, after whatever it is in.
    fn put_with_above(&self, source: &dyn Source, spot: Spot) -> Result<()> {
        let mut way = vec![spot];
        while let Some(parent) = way.last().and_then(|spot| spot.parent.clone()) {
            let circles = way.iter().any(|spot| spot.id == parent);
            if circles || self.num(&parent)?.is_some() {
                break;
            }
            match source.spot(&parent)? {
                Some(above) => way.push(above),
                // It is just being removed, and the list will say so.
                None => return Ok(()),
            }
        }
        for spot in way.into_iter().rev() {
            self.put(spot, false)?;
        }
        Ok(())
    }

    fn put(&self, spot: Spot, old: bool) -> Result<()> {
        let parent = match &spot.parent {
            Some(parent) => self.num(parent)?.unwrap_or(0),
            None => 0,
        };
        let known = self.num(&spot.id)?;
        let mut map = self.map.write().unwrap_or_else(|e| e.into_inner());
        if known.is_none() && map.len() >= MOST {
            // More nodes than there are numbers were made and removed. Starting
            // over gives them out anew.
            return Err(Fault::Damaged);
        }
        let num = known.unwrap_or_else(|| map.new_num());
        let kind = map.kinds.number(&spot.kind);
        let mut flags = map.node(num).flags & DEEP;
        for (flag, on) in [
            (HOLDS, spot.holds_nodes),
            (TRASHED, spot.trashed),
            (DEEP, spot.has_inside),
        ] {
            flags |= if on { flag } else { 0 };
        }
        let node = Node {
            parent,
            kind,
            flags,
        };
        map.set(num, node, Mark::of(&spot));
        let mut new = hold(&self.new);
        if known.is_none() {
            let (contents, inside) = match old {
                true => (What::OldContents, What::OldInside),
                false => (What::Contents, What::Inside),
            };
            for (what, on) in [
                (What::List, spot.holds_nodes),
                (contents, spot.has_contents),
                (inside, spot.has_inside),
            ] {
                if on {
                    new.look(what, num);
                }
            }
        }
        new.nums.insert(spot.id.clone(), num);
        new.nodes.insert(num, Some(Arc::new(spot)));
        Ok(())
    }

    /// Does one bite of what there is to do: a fifth of a second, or as long as
    /// one driver takes to read one thing. Call it again until nothing is
    /// waiting, from a thread that may wait.
    ///
    /// An error is about the index or the source as a whole. If it is damaged,
    /// the next call starts a new one.
    pub fn work(&self, source: &dyn Source) -> nbk_core::Result<Progress> {
        let mut worker = hold(&self.working);
        if self.damaged.load(Ordering::Relaxed) {
            let done = self.start_over(&mut worker);
            self.noticed(done)?;
        }
        let done = self.try_to_work(source, &mut worker);
        if done.is_err() {
            // What was not saved may not be known.
            worker.known.clear();
            worker.kinds = 0;
        }
        self.noticed(done)
    }

    fn start_over(&self, worker: &mut Worker) -> Result<()> {
        let _alone = hold(&self.following);
        let mut map = self.map.write().unwrap_or_else(|e| e.into_inner());
        Db::remove(&self.path)?;
        let db = Db::open(&self.path)?;
        *self.db.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(db);
        *map = Map::default();
        *hold(&self.new) = New::default();
        *worker = Worker::default();
        self.used.forget();
        self.damaged.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn try_to_work(&self, source: &dyn Source, worker: &mut Worker) -> Result<Progress> {
        let started = Instant::now();
        loop {
            self.try_to_follow(source)?;
            self.settle(worker)?;
            let next = self.db().read(next)?;
            let Some((what, num)) = next else {
                if !self.try_again(source, worker)? {
                    break;
                }
                continue;
            };
            match what {
                What::Remove => self.remove(num)?,
                What::List => self.list(source, worker)?,
                What::Contents | What::OldContents => self.contents(source, what, worker)?,
                What::Inside | What::OldInside => self.inside(source, what, num, worker)?,
                What::MadeWith => self.made_with(source, num, worker)?,
            }
            if started.elapsed() >= BITE {
                break;
            }
        }
        self.settle(worker)?;
        let read = worker.read;
        let count = |conn: &Connection, ask: &str| -> Result<u64> {
            Ok(conn.query_row(ask, (), |row| row.get::<_, i64>(0))? as u64)
        };
        let nodes = u64::from(self.map().len() - 1);
        self.db().read(|conn| {
            Ok(Progress {
                looking_around: count(conn, "SELECT count(*) FROM waiting WHERE what = 1")? > 0,
                nodes,
                waiting: count(conn, "SELECT count(*) FROM waiting")?,
                read,
            })
        })
    }

    /// Writes down what was followed.
    fn settle(&self, worker: &mut Worker) -> Result<()> {
        let (nodes, looks, last) = {
            let new = hold(&self.new);
            (new.nodes.clone(), new.looks.clone(), new.last)
        };
        let mut used = self.used.take();
        let done = self.db().write(|conn| {
            let map = self.map();
            for (num, id) in map.kinds.all().skip(worker.kinds) {
                conn.execute("INSERT OR REPLACE INTO kinds VALUES (?1, ?2)", (num, id))?;
            }
            let kinds = map.kinds.all().count();
            let nums = i64::from(map.len());
            drop(map);
            // In the order of the index, or it would be written in many small
            // pieces.
            let mut sorted: Vec<_> = nodes.iter().collect();
            let when = |spot: &Option<Arc<Spot>>| spot.as_ref().map(|s| minute(s.changed));
            sorted.sort_by_key(|(num, spot)| (when(spot), **num));
            for (num, spot) in sorted {
                match spot {
                    Some(spot) => self.write_node(conn, *num, spot, worker)?,
                    None => forget_node(conn, *num)?,
                }
            }
            for (what, num) in looks.keys() {
                wait_for(conn, *what, *num, "")?;
            }
            let list = conn
                .prepare_cached("SELECT 1 FROM waiting WHERE what = 1 LIMIT 1")?
                .exists(())?;
            if list {
                // What was opened may not be known yet.
                used.clear();
            } else {
                self.used.write(conn, &used, &find_part)?;
                if fact(conn, "used")?.is_none() {
                    set_fact(conn, "used", 1)?;
                }
            }
            if let Some((number, at)) = last
                && fact(conn, "last")? != Some(number)
            {
                set_fact(conn, "last", number)?;
                set_fact(conn, "last_at", at)?;
            }
            if fact(conn, "nums")? != Some(nums) {
                set_fact(conn, "nums", nums)?;
            }
            Ok(kinds)
        });
        let mut new = hold(&self.new);
        match done {
            Ok(kinds) => {
                worker.kinds = kinds;
                self.used.written(used.len());
                // Whatever has to be looked at again since then stays.
                new.looks.retain(|look, turn| looks.get(look) != Some(turn));
                for (num, was) in nodes {
                    let same = match (new.nodes.get(&num), &was) {
                        (Some(Some(now)), Some(was)) => Arc::ptr_eq(now, was),
                        (Some(None), None) => true,
                        _ => false,
                    };
                    if same {
                        new.nodes.remove(&num);
                        if let Some(spot) = was {
                            new.nums.remove(&spot.id);
                        }
                    }
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Writes a node's row, and its place in the index if that is different now.
    fn write_node(
        &self,
        conn: &Connection,
        num: Num,
        spot: &Spot,
        worker: &mut Worker,
    ) -> Result<()> {
        let (node, mark) = {
            let map = self.map();
            (map.node(num), map.mark(num).cloned())
        };
        let mark = mark.map(|mark| serde_json::to_string(&mark));
        let mark = mark.transpose().map_err(|e| Fault::Broken(e.to_string()))?;
        let mut people: Vec<&str> = spot.people.iter().map(NodeId::as_str).collect();
        people.sort();
        people.dedup();
        let row = Row {
            num,
            node,
            name: tidy(&spot.name),
            changed: spot.changed,
            at: None,
            people: people.join(" "),
            tags: String::new(),
            place: 0,
        };
        let old = Row::read(conn, num)?;
        if spot.has_contents && old.as_ref().is_some_and(|old| old.name != row.name) {
            // Its driver knew it by its old name when it read the contents.
            wait_for(conn, What::Contents, num, "")?;
        }
        let same = |old: &Row| {
            // Its time to the minute, unless it has one of its own.
            let when = old.at.is_some() || minute(old.changed) == minute(row.changed);
            let what = (&old.name, &old.people, old.node.parent, old.node.kind);
            when && what == (&row.name, &row.people, row.node.parent, row.node.kind)
        };
        let (place, tags) = match old {
            Some(old) if same(&old) => (old.place, old.tags),
            old => {
                let tags = old.as_ref().map(|old| old.tags.clone()).unwrap_or_default();
                let at = old.as_ref().and_then(|old| old.at);
                let texts = own_text(conn, num)?;
                if let Some(old) = &old {
                    drop_rows(conn, &[(old.place, false)], num, "")?;
                }
                let row = Row { tags, at, ..row };
                (row.index(conn, &texts, worker)?, row.tags)
            }
        };
        let mut put = conn.prepare_cached(
            "INSERT INTO nodes (num, id, owner, parent, kind, flags, name, changed, people, place, tags, mark)
             VALUES (?1, ?2, '', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (num) DO UPDATE SET parent = ?3, kind = ?4, flags = ?5, name = ?6,
               changed = ?7, people = ?8, place = ?9, tags = ?10, mark = ?11",
        )?;
        put.execute(rusqlite::params![
            num,
            spot.id.as_str(),
            node.parent,
            node.kind,
            node.flags & !MARKED,
            tidy(&spot.name),
            spot.changed,
            people.join(" "),
            place,
            tags,
            mark
        ])?;
        Ok(())
    }

    /// Takes everything out that was in a node that is gone.
    fn remove(&self, num: Num) -> Result<()> {
        self.db().write(|conn| {
            let mut ask =
                conn.prepare_cached("SELECT place, text <> '' FROM texts WHERE num = ?1 LIMIT ?2")?;
            let rows = ask.query_map((num, PAGE as i64), |row| Ok((row.get(0)?, row.get(1)?)))?;
            let mut rows: Vec<(Place, bool)> = rows.collect::<rusqlite::Result<_>>()?;
            // In the order of the index, see `settle`.
            rows.sort();
            for (place, _) in &rows {
                conn.prepare_cached("DELETE FROM names WHERE rowid = ?1")?
                    .execute([place])?;
            }
            for (place, _) in rows.iter().filter(|(_, body)| *body) {
                conn.prepare_cached("DELETE FROM bodies WHERE rowid = ?1")?
                    .execute([place])?;
            }
            for (place, _) in &rows {
                conn.prepare_cached("DELETE FROM texts WHERE place = ?1")?
                    .execute([place])?;
            }
            if rows.len() < PAGE {
                for table in ["marks", "waiting", "failed", "needs"] {
                    conn.execute(&format!("DELETE FROM {table} WHERE num = ?1"), [num])?;
                }
            }
            Ok(())
        })
    }

    /// Finds out which nodes are in the next few nodes.
    fn list(&self, source: &dyn Source, worker: &mut Worker) -> Result<()> {
        type Next = (Num, Option<NodeId>, Option<NodeId>);
        let next: Vec<Next> = self.db().read(|conn| {
            let mut ask = conn.prepare_cached(
                "SELECT num, mark FROM waiting WHERE what = ?1 ORDER BY num LIMIT 64",
            )?;
            let rows = ask.query_map([What::List as u8], |row| Ok((row.get(0)?, row.get(1)?)))?;
            let rows: Vec<(Num, String)> = rows.collect::<rusqlite::Result<_>>()?;
            let all = rows.into_iter();
            all.map(|(num, mark)| Ok((num, node_id(conn, num)?, mark.parse().ok())))
                .collect()
        })?;
        let (started, mut count) = (Instant::now(), 0);
        let mut ends = Vec::new();
        for (num, id, after) in next {
            let page = match &id {
                Some(id) => source.inside(id, after.as_ref(), PAGE)?,
                None => vec![],
            };
            let last = page.last().filter(|_| page.len() == PAGE);
            ends.push((num, last.map(|spot| spot.id.clone())));
            count += page.len();
            {
                // Nobody may follow a change while these are taken in, because
                // they may be older than that change.
                let _alone = hold(&self.following);
                for spot in page {
                    if self.num(&spot.id)?.is_none() {
                        self.put(spot, true)?;
                    }
                }
            }
            if count >= MANY || started.elapsed() >= BITE {
                break;
            }
        }
        // What was just found is written before this counts as done.
        self.settle(worker)?;
        self.db().write(|conn| {
            for (num, end) in &ends {
                match end {
                    Some(end) => set_mark(conn, What::List, *num, end.as_str())?,
                    None => done_with(conn, What::List, *num)?,
                }
            }
            Ok(())
        })
    }

    /// Reads the contents of the next few nodes.
    fn contents(&self, source: &dyn Source, what: What, worker: &mut Worker) -> Result<()> {
        let nums: Vec<(Num, Option<NodeId>)> = self.db().read(|conn| {
            let mut ask = conn
                .prepare_cached("SELECT num FROM waiting WHERE what = ?1 ORDER BY num LIMIT 64")?;
            let nums = ask.query_map([what as u8], |row| row.get(0))?;
            let nums: Vec<Num> = nums.collect::<rusqlite::Result<_>>()?;
            nums.into_iter()
                .map(|num| Ok((num, node_id(conn, num)?)))
                .collect()
        })?;
        let (started, mut bytes) = (Instant::now(), 0);
        let mut read = Vec::new();
        for (num, id) in nums {
            let text = match &id {
                Some(id) => scrape(source, id, None)?,
                None => Answer::Nothing,
            };
            bytes += text.bytes();
            read.push((num, text));
            if bytes > MEAL || started.elapsed() > BITE {
                break;
            }
        }
        self.db().write(|conn| {
            for (num, text) in &read {
                done_with(conn, what, *num)?;
                match text {
                    // What it said before is not true any more either.
                    Answer::Failed => {
                        failed(conn, *num, "", "")?;
                        write_contents(conn, *num, None, worker)?;
                    }
                    Answer::Nothing => write_contents(conn, *num, None, worker)?,
                    Answer::Text(text) => {
                        write_contents(conn, *num, Some(text), worker)?;
                        add_needs(conn, *num, true, text)?;
                    }
                }
            }
            worker.read += read.len() as u64;
            Ok(())
        })
    }

    /// Reads what changed in a node, a page of it.
    fn inside(&self, source: &dyn Source, what: What, num: Num, worker: &mut Worker) -> Result<()> {
        let (id, mark, stamp) = self.db().read(|conn| {
            let mut ask = conn.prepare_cached("SELECT mark FROM marks WHERE num = ?1")?;
            let mark: Option<String> = ask.query_row([num], |row| row.get(0)).optional()?;
            let stamp = names_stamp(conn, num)?;
            Ok((node_id(conn, num)?, mark.unwrap_or_default(), stamp))
        })?;
        let Some(id) = id else {
            return self.db().write(|conn| done_with(conn, what, num));
        };
        // As much as fits in one step, because many small steps cost more.
        let (started, mut bytes) = (Instant::now(), 0);
        let mut read = Vec::new();
        let mut moves = source.moved(&id, &mark, PAGE)?;
        loop {
            for moved in std::mem::take(&mut moves.all) {
                let text = match moved.gone {
                    true => Answer::Nothing,
                    false => scrape(source, &id, Some(&moved))?,
                };
                bytes += text.bytes();
                read.push((moved, text));
            }
            if !moves.more || bytes > MEAL || started.elapsed() > BITE {
                break;
            }
            moves = source.moved(&id, &moves.mark, PAGE)?;
        }
        // Once the records are known. If its driver cannot say what there is, then
        // nothing is, or old names would be found.
        let names = match moves.more {
            true => None,
            false => source
                .names(&id, &stamp)
                .unwrap_or_else(|_| Some(Names::default())),
        };
        // Something that changed while this went on can be in there twice, and
        // then only the last time counts.
        let mut last = HashMap::new();
        for (at, (moved, _)) in read.iter().enumerate() {
            last.insert((rest(&id, &moved.part), moved.owner.clone()), at);
        }
        let last: HashSet<usize> = last.into_values().collect();
        let mut at = 0..;
        read.retain(|_| at.next().is_some_and(|at| last.contains(&at)));
        // In the order of the index, see `settle`.
        read.sort_by_key(|(_, text)| text.time());
        self.db().write(|conn| {
            let mut made = Vec::new();
            for (moved, text) in &read {
                let home = match &moved.owner {
                    Some(user) => self.part_of(conn, num, &id, user)?,
                    None => num,
                };
                let part = rest(&id, &moved.part);
                match text {
                    Answer::Text(text) => {
                        write_part(conn, home, &part, text, worker)?;
                        made.push(text);
                    }
                    Answer::Failed => {
                        let owner = moved.owner.as_ref().map_or("", NodeId::as_str);
                        failed(conn, num, &part, owner)?;
                        drop_part(conn, home, &part)?;
                    }
                    Answer::Nothing => drop_part(conn, home, &part)?,
                }
            }
            // First for the texts from before. The ones that were just read know of
            // these changes.
            let kinds = read.iter().filter_map(|(moved, _)| match &moved.part {
                Part::Record { kind, .. } => Some(kind.as_str()),
                Part::Path(_) => None,
            });
            changed_for_others(conn, num, &kinds.collect())?;
            for text in made {
                add_needs(conn, num, false, text)?;
            }
            self.is_deep(conn, num)?;
            let mut put = conn.prepare_cached(
                "INSERT INTO marks (num, mark) VALUES (?1, ?2)
                 ON CONFLICT (num) DO UPDATE SET mark = ?2",
            )?;
            put.execute((num, &moves.mark))?;
            if let Some(names) = &names {
                write_names(conn, num, &id, names, worker)?;
            }
            if !moves.more {
                done_with(conn, what, num)?;
            }
            worker.read += read.len() as u64;
            Ok(())
        })
    }

    /// Reads what was made with a record that changed since, a page of it.
    fn made_with(&self, source: &dyn Source, num: Num, worker: &mut Worker) -> Result<()> {
        type Next = (Num, String, String, String);
        let (id, next) = self.db().read(|conn| {
            let mut ask =
                conn.prepare_cached("SELECT mark FROM waiting WHERE what = ?1 AND num = ?2")?;
            let mark = ask.query_row((What::MadeWith as u8, num), |row| row.get(0));
            let mark: String = mark.optional()?.unwrap_or_default();
            let (home, part) = mark.split_once(' ').unwrap_or_default();
            let Some(id) = node_id(conn, num)? else {
                return Ok((None, vec![]));
            };
            // Everybody's own part of the node is in here as well.
            let mut ask = conn.prepare_cached(
                "SELECT t.num, n.owner, t.part, t.stamp FROM nodes n JOIN texts t ON t.num = n.num
                 WHERE n.id = ?1 AND t.section = 0 AND t.needs <> '' AND (t.num, t.part) > (?2, ?3)
                 ORDER BY t.num, t.part LIMIT ?4",
            )?;
            let after = home.parse::<Num>().unwrap_or(0);
            let rows = ask.query_map((id.as_str(), after, part, PAGE as i64), |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
            let rows: Vec<Next> = rows.collect::<rusqlite::Result<_>>()?;
            Ok((Some(id), rows))
        })?;
        let Some(id) = id else {
            return self.db().write(|conn| done_with(conn, What::MadeWith, num));
        };
        let (started, mut bytes) = (Instant::now(), 0);
        let (mut read, mut end) = (Vec::new(), None);
        let count = next.len();
        for (at, (home, owner, part, stamp)) in next.into_iter().enumerate() {
            let thing = thing(&id, &part, &owner)?;
            // Some were read after that change already.
            if !source.still(&id, Some(&thing), &stamp)? {
                let text = scrape(source, &id, Some(&thing))?;
                bytes += text.bytes();
                read.push((home, part.clone(), owner, text));
            }
            let last = at + 1 == count && count < PAGE;
            end = (!last).then(|| format!("{home} {part}"));
            if bytes > MEAL || started.elapsed() > BITE {
                break;
            }
        }
        // In the order of the index, see `settle`.
        read.sort_by_key(|(.., text)| text.time());
        self.db().write(|conn| {
            for (home, part, owner, text) in &read {
                match text {
                    Answer::Text(text) => {
                        write_part(conn, *home, part, text, worker)?;
                        add_needs(conn, num, false, text)?;
                    }
                    Answer::Failed => {
                        failed(conn, num, part, owner)?;
                        drop_part(conn, *home, part)?;
                    }
                    Answer::Nothing => drop_part(conn, *home, part)?,
                }
            }
            worker.read += read.len() as u64;
            match &end {
                Some(end) => set_mark(conn, What::MadeWith, num, end),
                None => done_with(conn, What::MadeWith, num),
            }
        })
    }

    /// Asks once more for something that could not be read before. Says whether
    /// there was anything.
    fn try_again(&self, source: &dyn Source, worker: &mut Worker) -> Result<bool> {
        if worker.tried_again {
            return Ok(false);
        }
        let after = worker.again.take().unwrap_or_default();
        let next = self.db().read(|conn| {
            let mut ask = conn.prepare_cached(
                "SELECT num, part, owner FROM failed WHERE (num, part, owner) > (?1, ?2, ?3)
                 ORDER BY num, part, owner LIMIT 1",
            )?;
            let row = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
            Ok(ask
                .query_row((after.0, &after.1, &after.2), row)
                .optional()?)
        })?;
        let Some((num, part, owner)): Option<(Num, String, String)> = next else {
            worker.tried_again = true;
            return Ok(false);
        };
        worker.again = Some((num, part.clone(), owner.clone()));
        let id = self.db().read(|conn| node_id(conn, num))?;
        let thing = match &id {
            Some(id) if !part.is_empty() => Some(thing(id, &part, &owner)?),
            _ => None,
        };
        let text = match &id {
            Some(id) => scrape(source, id, thing.as_ref())?,
            None => Answer::Nothing,
        };
        self.db().write(|conn| {
            if matches!(text, Answer::Failed) {
                return Ok(());
            }
            conn.execute(
                "DELETE FROM failed WHERE num = ?1 AND part = ?2 AND owner = ?3",
                (num, &part, &owner),
            )?;
            let home = match (&id, thing.and_then(|thing| thing.owner)) {
                (Some(id), Some(user)) => self.part_of(conn, num, id, &user)?,
                _ => num,
            };
            if let Answer::Text(text) = &text {
                add_needs(conn, num, part.is_empty(), text)?;
            }
            match &text {
                Answer::Text(text) if part.is_empty() => {
                    write_contents(conn, num, Some(text), worker)
                }
                Answer::Text(text) => write_part(conn, home, &part, text, worker),
                _ if part.is_empty() => write_contents(conn, num, None, worker),
                _ => drop_part(conn, home, &part),
            }
        })?;
        Ok(true)
    }

    /// Remembers that a node has something in it, for whoever looks from the top
    /// down.
    fn is_deep(&self, conn: &Connection, num: Num) -> Result<()> {
        if !self.map().node(num).is(DEEP) {
            let mut map = self.map.write().unwrap_or_else(|e| e.into_inner());
            map.add_flags(num, DEEP);
            drop(map);
            let mut set =
                conn.prepare_cached("UPDATE nodes SET flags = flags | ?2 WHERE num = ?1")?;
            set.execute((num, DEEP))?;
        }
        Ok(())
    }

    /// The number for one person's own part of a node.
    fn part_of(&self, conn: &Connection, num: Num, id: &NodeId, user: &UserId) -> Result<Num> {
        if let Some(part) = num_in_file(conn, id.as_str(), user.as_str())? {
            return Ok(part);
        }
        let mark = Mark::Of(user.clone());
        let json = serde_json::to_string(&mark).map_err(|e| Fault::Broken(e.to_string()))?;
        let mut map = self.map.write().unwrap_or_else(|e| e.into_inner());
        let kind = map.node(num).kind;
        let part = map.new_num();
        let node = Node {
            parent: num,
            kind,
            flags: DEEP,
        };
        map.set(part, node, Some(mark));
        let nums = i64::from(map.len());
        drop(map);
        set_fact(conn, "nums", nums)?;
        conn.execute(
            "INSERT INTO nodes (num, id, owner, parent, kind, flags, name, changed, people, place, tags, mark)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', 0, '', 0, '', ?7)",
            rusqlite::params![part, id.as_str(), user.as_str(), num, kind, DEEP, json],
        )?;
        Ok(part)
    }

    /// Remembers that somebody opened something, so that they find it sooner.
    /// Nobody else is told, and nobody else's results change.
    pub fn opened(&self, user: &UserId, at: &Ref, when: Time) {
        self.used.was_opened([Opened {
            user: user.clone(),
            node: at.node.clone(),
            part: at.part.clone(),
            at: when,
            times: 1,
            been: false,
        }]);
    }

    /// Somebody was at a node. `counts` is false if opening it is told by itself,
    /// so that being there once does not count twice.
    pub fn was_at(&self, user: &UserId, node: &NodeId, when: Time, counts: bool) {
        self.used.was_opened([Opened {
            user: user.clone(),
            node: node.clone(),
            part: None,
            at: when,
            times: counts.into(),
            been: true,
        }]);
    }
}

/// What the names of everything that is listed below a node were made from.
pub(crate) fn names_stamp(conn: &Connection, num: Num) -> Result<String> {
    let mut ask = conn.prepare_cached("SELECT names FROM marks WHERE num = ?1")?;
    let stamp: Option<String> = ask.query_row([num], |row| row.get(0)).optional()?;
    Ok(stamp.unwrap_or_default())
}

/// Adds the names that are new, and takes out those that are gone. Most stay as
/// they are, however many there are.
fn write_names(
    conn: &Connection,
    num: Num,
    id: &NodeId,
    names: &Names,
    worker: &mut Worker,
) -> Result<()> {
    let mut old: HashSet<String> = {
        let mut ask = conn.prepare_cached(
            "SELECT part FROM texts WHERE num = ?1 AND part >= '/' AND part < '0'",
        )?;
        let rows = ask.query_map([num], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for path in &names.all {
        let part = rest(id, &Part::Path(path.clone()));
        if old.remove(&part) {
            continue;
        }
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let text = Text {
            title: tidy(name),
            text: String::new(),
            author: String::new(),
            at: None,
            // Nobody says when each of them changed.
            time: 0,
            // The folders it is in count as words that are not shown.
            tags: Words::of(&tidy(folder)).iter().map(str::to_owned).collect(),
            people: vec![],
            stamp: String::new(),
            needs: vec![],
        };
        write_part(conn, num, &part, &text, worker)?;
    }
    for part in &old {
        drop_part(conn, num, part)?;
    }
    conn.prepare_cached("UPDATE marks SET names = ?2 WHERE num = ?1")?
        .execute((num, &names.stamp))?;
    Ok(())
}

/// Remembers which other records a text was made with.
fn add_needs(conn: &Connection, num: Num, own: bool, text: &Text) -> Result<()> {
    let mut add = conn.prepare_cached("INSERT OR IGNORE INTO needs VALUES (?1, ?2, ?3)")?;
    for kind in &text.needs {
        add.execute((num, kind, own))?;
    }
    Ok(())
}

/// Some types of record in a node changed. Texts that were made with one of them
/// are read again, from the start if that was going on already.
fn changed_for_others(conn: &Connection, num: Num, kinds: &BTreeSet<&str>) -> Result<()> {
    let mut ask = conn.prepare_cached("SELECT kind, own FROM needs WHERE num = ?1")?;
    let rows = ask.query_map([num], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let rows: Vec<(String, bool)> = rows.collect::<rusqlite::Result<_>>()?;
    for (_, own) in rows
        .iter()
        .filter(|(kind, _)| kinds.contains(kind.as_str()))
    {
        if *own {
            wait_for(conn, What::Contents, num, "")?;
        } else {
            conn.prepare_cached("INSERT OR REPLACE INTO waiting VALUES (?1, ?2, '')")?
                .execute((What::MadeWith as u8, num))?;
        }
    }
    Ok(())
}

/// The number under which something in a node is found, for one user.
pub(crate) fn find_part(
    conn: &Connection,
    id: &NodeId,
    part: &str,
    user: &UserId,
) -> Result<Option<Num>> {
    if !part.is_empty()
        && let Some(own) = num_in_file(conn, id.as_str(), user.as_str())?
        && there(conn, own, part)?
    {
        return Ok(Some(own));
    }
    num_in_file(conn, id.as_str(), "")
}

/// Nodes with something in them that is to be read again, as far as the file
/// knows.
pub(crate) fn late(conn: &Connection) -> Result<HashSet<Num>> {
    let mut ask = conn.prepare_cached("SELECT num FROM waiting WHERE what IN (?1, ?2, ?3)")?;
    let whats = [What::Contents, What::Inside, What::MadeWith].map(|what| what as u8);
    let nums = ask.query_map(whats, |row| row.get(0))?;
    Ok(nums.collect::<rusqlite::Result<_>>()?)
}

fn there(conn: &Connection, num: Num, part: &str) -> Result<bool> {
    let mut ask =
        conn.prepare_cached("SELECT 1 FROM texts WHERE num = ?1 AND part = ?2 LIMIT 1")?;
    Ok(ask.exists((num, part))?)
}

/// The next thing to do.
fn next(conn: &Connection) -> Result<Option<(What, Num)>> {
    let mut ask =
        conn.prepare_cached("SELECT what, num FROM waiting ORDER BY what, num LIMIT 1")?;
    let row = |row: &rusqlite::Row<'_>| Ok((What::read(row.get(0)?), row.get(1)?));
    Ok(ask.query_row((), row).optional()?)
}

fn wait_for(conn: &Connection, what: What, num: Num, mark: &str) -> Result<()> {
    let mut put = conn.prepare_cached("INSERT OR IGNORE INTO waiting VALUES (?1, ?2, ?3)")?;
    put.execute((what as u8, num, mark))?;
    Ok(())
}

fn set_mark(conn: &Connection, what: What, num: Num, mark: &str) -> Result<()> {
    let mut set =
        conn.prepare_cached("UPDATE waiting SET mark = ?3 WHERE what = ?1 AND num = ?2")?;
    set.execute((what as u8, num, mark))?;
    Ok(())
}

/// A driver could not read something. It is asked again after the next start, and
/// whenever the thing changes.
fn failed(conn: &Connection, num: Num, part: &str, owner: &str) -> Result<()> {
    let mut put = conn.prepare_cached("INSERT OR IGNORE INTO failed VALUES (?1, ?2, ?3)")?;
    put.execute((num, part, owner))?;
    Ok(())
}

fn done_with(conn: &Connection, what: What, num: Num) -> Result<()> {
    let mut remove = conn.prepare_cached("DELETE FROM waiting WHERE what = ?1 AND num = ?2")?;
    remove.execute((what as u8, num))?;
    Ok(())
}

pub(crate) fn node_id(conn: &Connection, num: Num) -> Result<Option<NodeId>> {
    let mut ask = conn.prepare_cached("SELECT id FROM nodes WHERE num = ?1")?;
    let id: Option<String> = ask.query_row([num], |row| row.get(0)).optional()?;
    id.map(|id| id.parse().map_err(|_| Fault::Damaged))
        .transpose()
}

/// What a driver said, ready to be written.
struct Text {
    title: String,
    text: String,
    author: String,
    at: Option<Time>,
    time: Time,
    tags: Vec<String>,
    people: Vec<UserId>,
    stamp: String,
    needs: Vec<String>,
}

enum Answer {
    Text(Text),
    Nothing,
    /// Its driver could not say. Everything else goes on.
    Failed,
}

impl Answer {
    fn bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.text.len(),
            _ => 0,
        }
    }
    fn time(&self) -> Time {
        match self {
            Self::Text(text) => text.time,
            _ => 0,
        }
    }
}

fn scrape(source: &dyn Source, id: &NodeId, thing: Option<&Moved>) -> Result<Answer> {
    Ok(match source.scrape(id, thing) {
        Ok(Some(scraped)) => match read(scraped) {
            Some(text) => Answer::Text(text),
            None => Answer::Nothing,
        },
        Ok(None) => Answer::Nothing,
        Err(_) => Answer::Failed,
    })
}

/// Puts the pieces of one thing together. `None` if there is nothing to find.
fn read(scraped: Scraped) -> Option<Text> {
    let mut out = Text {
        title: String::new(),
        text: String::new(),
        author: String::new(),
        at: None,
        time: 0,
        tags: vec![],
        people: scraped.people,
        stamp: scraped.stamp,
        needs: scraped.needs,
    };
    let mut any = false;
    for piece in scraped.pieces {
        any |= !piece.title.trim().is_empty() || !piece.text.trim().is_empty();
        if out.title.is_empty() {
            out.title = tidy(piece.title.trim());
        }
        if !out.text.is_empty() && !piece.text.is_empty() {
            out.text.push_str("\n\n");
        }
        out.text.push_str(&tidy(&piece.text));
        out.at = out.at.or(piece.when);
        if let (true, Some(from)) = (out.author.is_empty(), piece.facts.get("from")) {
            let one = from.as_array().map_or(Some(from), |all| all.first());
            let one = one.and_then(Value::as_str).unwrap_or_default();
            out.author = tidy(one.trim());
        }
        out.tags.extend(tags::facts(&piece.facts));
    }
    out.time = out.at.or(scraped.changed).unwrap_or(0);
    out.tags.sort();
    out.tags.dedup();
    any.then_some(out)
}

/// The row of a node itself.
struct Row {
    num: Num,
    node: Node,
    name: String,
    changed: Time,
    /// When its contents say that they are from, such as a photo.
    at: Option<Time>,
    people: String,
    tags: String,
    place: Place,
}

/// A section of text, with where it is in the whole of it.
#[derive(PartialEq)]
struct Section {
    /// How many characters come before it.
    begins: i64,
    /// The page it starts on.
    sheet: Sheet,
    text: String,
}

impl Section {
    /// From a row with these four in this order, from `first` on.
    fn read(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            begins: row.get(first)?,
            sheet: Sheet {
                number: row.get(first + 1)?,
                name: row.get(first + 2)?,
            },
            text: row.get(first + 3)?,
        })
    }
}

impl Row {
    fn read(conn: &Connection, num: Num) -> Result<Option<Self>> {
        let mut ask = conn.prepare_cached(
            "SELECT parent, kind, flags, name, changed, people, tags, place, at FROM nodes WHERE num = ?1",
        )?;
        let row = ask.query_row([num], |row| {
            Ok(Self {
                num,
                node: Node {
                    parent: row.get(0)?,
                    kind: row.get(1)?,
                    flags: row.get(2)?,
                },
                name: row.get(3)?,
                changed: row.get(4)?,
                people: row.get(5)?,
                tags: row.get(6)?,
                place: row.get(7)?,
                at: row.get(8)?,
            })
        });
        Ok(row.optional()?)
    }

    /// The time that counts.
    fn time(&self) -> Time {
        self.at.unwrap_or(self.changed)
    }

    /// Puts the node's name and its own text into the index. What was there
    /// before has to be gone.
    fn index(&self, conn: &Connection, texts: &[Section], worker: &mut Worker) -> Result<Place> {
        let shared = format!(
            "{} {} {} {} {}",
            tags::kind(self.node.kind),
            tags::inside(self.node.parent),
            tags::of(self.num),
            users(self.people.split(' ')),
            self.tags
        );
        let by = self.people.split(' ').filter(|user| !user.is_empty());
        let shared = by.fold(shared, |all, user| all + " " + &tags::fact("from", user));
        let place = place::first(minute(self.time()), self.num, true);
        let item = Item {
            num: self.num,
            part: "",
            title: &self.name,
            at: self.at,
            time: self.time(),
            tags: &self.tags,
            shared,
            stamp: "",
            needs: "",
            author: "",
        };
        item.write(conn, place, texts, worker)?;
        Ok(place)
    }
}

fn users<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    let all = all.into_iter().filter(|user| !user.is_empty());
    all.map(tags::user).collect::<Vec<_>>().join(" ")
}

/// Something that is in the index under a place of its own.
struct Item<'a> {
    num: Num,
    part: &'a str,
    title: &'a str,
    at: Option<Time>,
    time: Time,
    tags: &'a str,
    /// Everything it is found by besides its words.
    shared: String,
    /// What a record was made from. For a node it is in its own row.
    stamp: &'a str,
    /// The types of other records it was made with.
    needs: &'a str,
    /// Who it is from. Of a node that is known anyway.
    author: &'a str,
}

impl Item<'_> {
    fn write(
        &self,
        conn: &Connection,
        place: Place,
        texts: &[Section],
        worker: &mut Worker,
    ) -> Result<()> {
        let title = Words::of(self.title);
        let of_title = spaced(title.iter());
        let mut more = More::new(2);
        more.words(&title);
        more.name(&title);
        more.shared(&self.shared);
        let mut put =
            conn.prepare_cached("INSERT INTO names (rowid, title, more) VALUES (?1, ?2, ?3)")?;
        put.execute((place, &of_title, &more.out))?;
        worker.learn(conn, &title)?;
        worker.learn_shared(conn, &self.shared)?;
        for (at, one) in texts.iter().enumerate() {
            let (text, sheet) = (&one.text, &one.sheet);
            let place = place + at as i64;
            let mut put = conn.prepare_cached(
                "INSERT INTO texts
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            )?;
            put.execute(rusqlite::params![
                place,
                self.num,
                self.part,
                at as i64,
                one.begins,
                self.title,
                self.at,
                self.time,
                self.tags,
                text,
                self.stamp,
                self.needs,
                self.author,
                sheet.number,
                sheet.name
            ])?;
            let words = Words::of(text);
            if words.is_empty() {
                continue;
            }
            let mut more = More::new(3);
            more.words(&title);
            more.words(&words);
            more.shared(&self.shared);
            let mut put = conn.prepare_cached(
                "INSERT INTO bodies (rowid, title, body, more) VALUES (?1, ?2, ?3, ?4)",
            )?;
            put.execute((place, &of_title, spaced(words.iter()), &more.out))?;
            worker.learn(conn, &words)?;
        }
        Ok(())
    }
}

/// What a row is found by besides its words as they are.
struct More {
    out: String,
    /// The shortest start of a word to keep.
    least: usize,
    starts: HashSet<String>,
}

impl More {
    fn new(least: usize) -> Self {
        Self {
            out: String::new(),
            least,
            starts: HashSet::new(),
        }
    }

    fn add(&mut self, word: &str) {
        self.out.push_str(word);
        self.out.push(' ');
    }

    /// The starts of all words, other ways to write them, and what was written
    /// together.
    fn words(&mut self, words: &Words) {
        for other in words.others() {
            self.add(other);
        }
        for (join, _) in words.joins() {
            self.add(&tags::join(&join));
        }
        for at in 0..words.len() {
            // Of a pair of characters, somebody may type the first alone.
            match words.place(at).wide {
                true => self.starts(words.get(at), 1, 1),
                false => self.starts(words.get(at), self.least, tags::SHORT),
            }
        }
        for other in words.others() {
            self.starts(other, self.least, tags::SHORT);
        }
    }

    fn starts(&mut self, word: &str, from: usize, to: usize) {
        for letters in (from..=to).filter_map(|count| tags::letters(word, count)) {
            if !self.starts.contains(letters) {
                self.starts.insert(letters.to_owned());
                self.add(&tags::start(letters));
            }
        }
    }

    /// Facts, and words that are not shown, such as the title in a PDF.
    fn shared(&mut self, shared: &str) {
        self.add(shared);
        for word in shared.split(' ').filter(|word| tags::is_word(word)) {
            self.starts(word, self.least, tags::SHORT);
        }
    }

    /// The name as a whole, and what it starts with.
    fn name(&mut self, title: &Words) {
        if title.is_empty() {
            return;
        }
        let first = title.get(0);
        for letters in (1..=tags::SHORT).filter_map(|count| tags::letters(first, count)) {
            self.add(&tags::first(letters));
        }
        self.add(&tags::whole(title));
    }
}

fn spaced<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for word in words {
        out.push_str(word);
        out.push(' ');
    }
    out
}

impl Worker {
    /// Whether something is not in the file yet, as far as this knows.
    fn is_new(&mut self, word: &str) -> bool {
        if self.known.len() > 1_000_000 {
            self.known.clear();
        }
        let mut hash = DefaultHasher::new();
        word.hash(&mut hash);
        self.known.insert(hash.finish())
    }

    /// Remembers words: the longer ones to know which start with what somebody
    /// typed, and all that have only letters for typing mistakes.
    fn learn(&mut self, conn: &Connection, words: &Words) -> Result<()> {
        let plain = (0..words.len()).filter(|at| !words.place(*at).wide);
        for word in plain.map(|at| words.get(at)).chain(words.others()) {
            self.learn_word(conn, word)?;
        }
        for (join, first) in words.joins() {
            // The same can be put together in two ways. Then the one with the
            // shorter first part says when it has to be looked at.
            if self.is_new(&format!("{first}+{join}")) {
                conn.prepare_cached(
                    "INSERT INTO joins VALUES (?1, ?2)
                     ON CONFLICT (word) DO UPDATE SET first = min(first, ?2)",
                )?
                .execute((join, first as i64))?;
            }
        }
        Ok(())
    }

    fn learn_word(&mut self, conn: &Connection, word: &str) -> Result<()> {
        let long = word.chars().count();
        let letters = long >= 3 && word.chars().all(char::is_alphabetic);
        if (long <= tags::SHORT && !letters) || !self.is_new(word) {
            return Ok(());
        }
        conn.prepare_cached("INSERT OR IGNORE INTO words VALUES (?1)")?
            .execute([word])?;
        if letters && long <= guess::LONGEST {
            let back: String = word.chars().rev().collect();
            conn.prepare_cached("INSERT OR IGNORE INTO sdrow VALUES (?1)")?
                .execute([back])?;
        }
        Ok(())
    }

    /// The same for facts, such as `from=dana`, and words that are not shown.
    fn learn_shared(&mut self, conn: &Connection, shared: &str) -> Result<()> {
        for one in shared.split(' ') {
            if tags::is_word(one) {
                self.learn_word(conn, one)?;
            } else if one.contains('=') && self.is_new(one) {
                conn.prepare_cached("INSERT OR IGNORE INTO words VALUES (?1)")?
                    .execute([one])?;
            }
        }
        Ok(())
    }
}

/// Takes rows out of the index, given by place and whether they have text.
fn drop_rows(conn: &Connection, extra: &[(Place, bool)], num: Num, part: &str) -> Result<()> {
    let mut ask = conn
        .prepare_cached("SELECT place FROM texts WHERE num = ?1 AND part = ?2 ORDER BY section")?;
    let rows = ask.query_map((num, part), |row| row.get(0))?;
    let rows: Vec<Place> = rows.collect::<rusqlite::Result<_>>()?;
    let first = extra
        .first()
        .map(|(place, _)| *place)
        .or(rows.first().copied());
    if let Some(first) = first {
        conn.prepare_cached("DELETE FROM names WHERE rowid = ?1")?
            .execute([first])?;
    }
    for place in &rows {
        conn.prepare_cached("DELETE FROM bodies WHERE rowid = ?1")?
            .execute([place])?;
    }
    conn.prepare_cached("DELETE FROM texts WHERE num = ?1 AND part = ?2")?
        .execute((num, part))?;
    Ok(())
}

fn drop_part(conn: &Connection, num: Num, part: &str) -> Result<()> {
    drop_rows(conn, &[], num, part)
}

/// A node is gone. What was in it is removed later, and is not found anymore.
fn forget_node(conn: &Connection, num: Num) -> Result<()> {
    let Some(row) = Row::read(conn, num)? else {
        return Ok(());
    };
    drop_rows(conn, &[(row.place, false)], num, "")?;
    // Also everybody's own part of it.
    let parts =
        "SELECT num FROM nodes WHERE owner <> '' AND id = (SELECT id FROM nodes WHERE num = ?1)";
    let mut ask = conn.prepare_cached(parts)?;
    let parts = ask.query_map([num], |row| row.get(0))?;
    let parts: Vec<Num> = parts.collect::<rusqlite::Result<_>>()?;
    for part in parts {
        wait_for(conn, What::Remove, part, "")?;
        conn.execute("DELETE FROM nodes WHERE num = ?1", [part])?;
        conn.execute("DELETE FROM used WHERE num = ?1", [part])?;
    }
    conn.execute("DELETE FROM nodes WHERE num = ?1", [num])?;
    conn.execute("DELETE FROM used WHERE num = ?1", [num])?;
    Ok(())
}

fn own_text(conn: &Connection, num: Num) -> Result<Vec<Section>> {
    let mut ask = conn.prepare_cached(
        "SELECT begins, page, sheet, text FROM texts WHERE num = ?1 AND part = '' ORDER BY section",
    )?;
    let rows = ask.query_map([num], |row| Section::read(row, 0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The sections of a text, each with what comes before it.
fn in_sections(text: &str) -> Vec<Section> {
    let (mut before, mut sheet) = (0, Sheet::default());
    let all = sections(text, SLOTS as usize).into_iter();
    all.map(|section| {
        let begins = before;
        before += section.encode_utf16().count() as i64;
        let next = sheet.at(section, section.len());
        Section {
            begins,
            sheet: std::mem::replace(&mut sheet, next),
            text: section.to_owned(),
        }
    })
    .collect()
}

/// Writes what a node's contents say, if that is different now.
fn write_contents(
    conn: &Connection,
    num: Num,
    text: Option<&Text>,
    worker: &mut Worker,
) -> Result<()> {
    let Some(old) = Row::read(conn, num)? else {
        return Ok(());
    };
    let (mut texts, mut words) = (vec![], vec![]);
    let at = text.and_then(|text| text.at);
    if let Some(text) = text {
        if !text.text.trim().is_empty() {
            texts = in_sections(&text.text);
        }
        words = text.tags.clone();
        // A title in the file, such as that of a PDF. The node is still called
        // what it is called.
        if text.title != old.name {
            let title = Words::of(&text.title);
            words.extend(title.iter().map(str::to_owned));
        }
    }
    let tags = words.join(" ");
    let stamp = text.map_or("", |text| text.stamp.as_str());
    conn.prepare_cached("UPDATE nodes SET stamp = ?2 WHERE num = ?1")?
        .execute((num, stamp))?;
    if tags == old.tags && at == old.at && texts == own_text(conn, num)? {
        return Ok(());
    }
    drop_rows(conn, &[(old.place, false)], num, "")?;
    let row = Row { tags, at, ..old };
    let place = row.index(conn, &texts, worker)?;
    let mut set =
        conn.prepare_cached("UPDATE nodes SET place = ?2, tags = ?3, at = ?4 WHERE num = ?1")?;
    set.execute((num, place, &row.tags, at))?;
    Ok(())
}

/// Writes a record, or something else in a node, if it is different now.
fn write_part(
    conn: &Connection,
    num: Num,
    part: &str,
    text: &Text,
    worker: &mut Worker,
) -> Result<()> {
    let mut tags = text.tags.clone();
    let mut people: Vec<&str> = text.people.iter().map(NodeId::as_str).collect();
    people.sort();
    people.dedup();
    tags.extend(people.into_iter().map(tags::user));
    let tags = tags.join(" ");
    let needs = text.needs.join(" ");
    let texts = in_sections(&text.text);
    let mut ask = conn.prepare_cached(
        "SELECT title, at, time, tags, author, begins, page, sheet, text FROM texts
         WHERE num = ?1 AND part = ?2 ORDER BY section",
    )?;
    let mut rows = ask.query((num, part))?;
    let (mut same, mut count) = (true, 0);
    while let Some(row) = rows.next()? {
        let (title, at, time): (String, Option<Time>, Time) =
            (row.get(0)?, row.get(1)?, row.get(2)?);
        let was: (String, String) = (row.get(3)?, row.get(4)?);
        same &= (title, at, time) == (text.title.clone(), text.at, text.time);
        same &= (&was.0, &was.1) == (&tags, &text.author);
        same &= texts.get(count) == Some(&Section::read(row, 5)?);
        count += 1;
    }
    drop(rows);
    if same && count == texts.len() {
        // It says the same, but may be made from something else now.
        conn.prepare_cached(
            "UPDATE texts SET stamp = ?3, needs = ?4
             WHERE num = ?1 AND part = ?2 AND (stamp, needs) <> (?3, ?4)",
        )?
        .execute((num, part, &text.stamp, &needs))?;
        return Ok(());
    }
    if count > 0 {
        drop_part(conn, num, part)?;
    }
    let kind: u16 = {
        let mut ask = conn.prepare_cached("SELECT kind FROM nodes WHERE num = ?1")?;
        ask.query_row([num], |row| row.get(0))
            .optional()?
            .unwrap_or(0)
    };
    // What the core itself keeps in a node, such as a comment, is not of its kind.
    let kind = match part.starts_with("#_") {
        true => String::new(),
        false => tags::kind(kind),
    };
    let shared = format!("{kind} {} {tags}", tags::of(num));
    let place = worker.free(conn, num, minute(text.time), texts.len() as i64)?;
    let item = Item {
        num,
        part,
        title: &text.title,
        at: text.at,
        time: text.time,
        tags: &tags,
        shared,
        stamp: &text.stamp,
        needs: &needs,
        author: &text.author,
    };
    item.write(conn, place, &texts, worker)
}

impl Worker {
    /// A place in a minute of a node with room for so many sections, or in the
    /// first minute after it that has.
    fn free(&mut self, conn: &Connection, num: Num, at: i64, count: i64) -> Result<Place> {
        let mut last =
            conn.prepare_cached("SELECT max(place) FROM texts WHERE place BETWEEN ?1 AND ?2")?;
        let mut minute = self.crowded.get(&(num, at)).copied().unwrap_or(at);
        loop {
            let first = place::first(minute, num, false);
            let taken: Option<Place> = last.query_row((first, first + SLOTS - 1), |r| r.get(0))?;
            let place = taken.map_or(first, |taken| taken + 1);
            if place + count <= first + SLOTS {
                if minute != at {
                    if self.crowded.len() > 100_000 {
                        self.crowded.clear();
                    }
                    self.crowded.insert((num, at), minute);
                    // Whoever asks for a time has to look this much further.
                    if fact(conn, "late")?.unwrap_or(0) < minute - at {
                        set_fact(conn, "late", minute - at)?;
                    }
                }
                return Ok(place);
            }
            // After the year 2225 there are no more minutes.
            minute = place::later(minute)
                .ok_or_else(|| Fault::Broken("the search index is full".into()))?;
        }
    }
}

const _: () = assert!(sections::LONGEST * (SLOTS as usize) >= 16 * 1024 * 1024);
