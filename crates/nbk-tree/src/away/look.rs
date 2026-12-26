//! Looking at what is over there, and bringing the tree in line with it.
//!
//! A folder is looked into when somebody opens it, and now and then while it is
//! open. Everything else is gone around slowly, with nobody waiting. What is in a
//! folder that nobody has come to yet is not in the tree, and so it costs nothing.

use super::names::{can_be_reached, shown};
use super::{FRESH, GONE, Known, KnownFile, Lane, Waits, Way, join, write};
use crate::drivers::Work;
use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, Tree, hold, ids, stored};
use nbk_core::{Error, NodeId, Result, Time, check_name, name_key};
use nbk_driver::{Blob, Change, FileThere, Outcome, There, Undo};
use nbk_store::{Base, Create, Edit, Entry as Stored, Held, Keep, Line, Save, To};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// How often a look begins again because somebody was faster.
const TRIES: usize = 5;

/// How many things of one folder come into the tree. Whatever is beyond that is
/// found by its whole name.
const MOST: usize = 100_000;
/// A page counts as so many things, whatever is on it, so that a server which sends
/// one empty page after the other does not keep us there.
const LEAST: usize = 100;
/// How many are made in one step.
const STEP: usize = 500;
/// With more than this at once, the activity list would say nothing else.
const FEW: usize = 20;
/// How much is remembered of what was gone, to find it again somewhere else.
const REMEMBERED: usize = 20_000;
/// How often it is written down that a folder was looked into.
const WRITTEN: Time = 10 * 60 * 1000;

/// How long going around waits before it starts over, for each hundred folders. So
/// it asks a server about four hundred times an hour, however much it has.
const AROUND: Time = 15 * 60 * 1000;
/// How many nodes going around finds by itself in one connected folder.
const FOUND: usize = 100_000;
/// How often a folder that somebody has open is looked into.
const OPEN: Time = 20 * 1000;

/// Something in the trash that was gone over there.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Gone {
    folder: NodeId,
    name: String,
    /// What was known about a file, or `None` for a folder.
    #[serde(default)]
    file: Option<KnownFile>,
    at: Time,
}

/// Everything that was gone, to find one of it for each thing that is new.
struct Lost {
    all: Vec<(NodeId, Gone)>,
    /// By the folder, the name, and whether it is a folder itself.
    named: HashMap<(NodeId, String, bool), usize>,
    /// By the version of a file. `None` if two are alike, because then nobody knows
    /// which it is.
    alike: HashMap<String, Option<usize>>,
}

impl Lost {
    /// The last first.
    fn new(all: Vec<(NodeId, Gone)>) -> Self {
        let (mut named, mut alike) = (HashMap::new(), HashMap::new());
        for (at, (_, gone)) in all.iter().enumerate() {
            let name = (gone.folder.clone(), gone.name.clone(), gone.file.is_none());
            named.entry(name).or_insert(at);
            if let Some(file) = &gone.file {
                let one = alike.entry(file.version.clone());
                one.and_modify(|one| *one = None).or_insert(Some(at));
            }
        }
        Self { all, named, alike }
    }

    /// What had this name in this folder, or was in another one, with the same bytes
    /// at the same time.
    fn find(&self, folder: &NodeId, thing: &There) -> Option<&(NodeId, Gone)> {
        let name = (folder.clone(), thing.name.clone(), thing.file.is_none());
        let named = self.named.get(&name).copied();
        let file = thing.file.as_ref().filter(|file| file.bytes > 0);
        let other = || *self.alike.get(&file?.version)?;
        self.all.get(named.or_else(other)?)
    }
}

/// Going around a connected folder.
#[derive(Default)]
pub(crate) struct Round {
    /// When the next one begins.
    after: Time,
    /// Somebody is at it.
    busy: bool,
}

/// A look that is over. When it began and ended is counted in looks.
#[derive(Clone)]
pub(crate) struct Ended {
    began: u64,
    ended: u64,
    why: Option<Error>,
}

/// One look into a folder.
struct Looking<'a> {
    root: &'a Place,
    folder: &'a NodeId,
    way: &'a Way,
    /// The way to the folder.
    at: &'a str,
    /// Nobody has ever looked into it.
    first: bool,
    /// It is in the trash here, and about to be removed over there.
    thrown: bool,
    /// When it began.
    start: Time,
    began: Instant,
    /// Limited folders in here, with what was known to be in each.
    closed: Vec<(NodeId, HashSet<String>)>,
}

impl Inner {
    /// Makes sure that somebody who lists a folder sees what is there. The first
    /// time they wait for it, but not for more than fits on their page. After that
    /// they get what is known at once, and the rest comes as it is found.
    pub fn look_there_for(&self, at: &Found, after: Option<&str>, limit: usize) -> Result<()> {
        if at.place.root_away().is_none() || !at.place.holds_nodes {
            return Ok(());
        }
        let folder = &at.place.id;
        if at.place.in_trash().is_some() {
            return Ok(());
        }
        let Some(known) = self.known_there(folder)? else {
            // It was made here a moment ago, and what is in it as well.
            return Ok(());
        };
        if known.looked.is_some() {
            let looked = hold(&self.away.looked).get(folder).copied();
            let fresh = looked.is_some_and(|looked| (self.clock)() - looked <= FRESH);
            if after.is_none() && !fresh {
                self.look_soon(folder);
            }
            return Ok(());
        }
        // A very long folder goes on coming in after they have their page.
        let (done, wait) = std::sync::mpsc::channel();
        let (tree, all) = (self.arc(), folder.clone());
        tokio::task::spawn_blocking(move || {
            let looked = tree.look_into(&all, Lane::Front, &Work::new());
            // They may have left with a full page.
            let _ = done.send(looked);
        });
        loop {
            match wait.recv_timeout(Duration::from_millis(20)) {
                // Something may be in it already that was put there from here.
                Ok(Err(Error::Unavailable { .. })) if self.has_so_many(folder, None, 1)? => {
                    return Ok(());
                }
                Ok(looked) => return looked,
                Err(RecvTimeoutError::Timeout) if self.has_so_many(folder, after, limit + 1)? => {
                    return Ok(());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Error::broken("looking into a folder ended without a word"));
                }
            }
        }
    }

    /// Whether so many things in a folder come after a name.
    fn has_so_many(&self, folder: &NodeId, after: Option<&str>, many: usize) -> Result<bool> {
        let some = self.storage.children(folder.as_str(), after, many);
        Ok(some.map_err(|e| self.wrong(e))?.len() >= many)
    }

    /// Looks into a folder without anybody waiting for it.
    pub(super) fn look_soon(&self, folder: &NodeId) {
        if hold(&self.away.looking).contains_key(folder) {
            return;
        }
        let (tree, folder) = (self.arc(), folder.clone());
        tokio::task::spawn_blocking(move || {
            // What is wrong is remembered, and shown with the folder.
            let _ = tree.look_into(&folder, Lane::Back, &Work::new());
        });
    }

    /// Something in a connected folder by its name, if nobody has seen it yet. For
    /// whoever knows the way to it already.
    pub fn look_up(&self, me: &Me, at: &Found, name: &str, work: &Work) -> Result<Option<Stored>> {
        let away = at.place.root_away().is_some() && at.place.holds_nodes;
        if !away || me.level(&at.place).is_none() || at.place.in_trash().is_some() {
            return Ok(None);
        }
        let Some(known) = self.known_there(&at.place.id)? else {
            return Ok(None);
        };
        let first = known.looked.is_none();
        if first {
            self.look_into(&at.place.id, Lane::Front, work)?;
            if let Some(found) = self.child(&at.place.id, name)? {
                return Ok(Some(found));
            }
        }
        // Somebody who only has a link finds what we know. They could keep the other
        // server busy with names that they make up, and nobody knows who they are.
        if me.is_link() || !can_be_reached(name) {
            return Ok(None);
        }
        // Something of ours has this name over there, and not here any more: it was
        // deleted or renamed a moment ago, and that is on its way.
        let known = self.known_in(&at.place.id)?;
        if known.iter().any(|(_, known)| known.name == name) {
            return Ok(None);
        }
        let Some((root, folder)) = self.way_there(&at.place.id)? else {
            return Ok(None);
        };
        // To some servers `private.` and `PRIVAT~1` are `private`, and with a `\\` in
        // it a name leads to another folder. If somebody has no access to all that is
        // there, only what the server lists by that name is it.
        if name.contains('\\') || self.has_limited(&root)? {
            if first {
                return Ok(None);
            }
            self.look_into(&at.place.id, Lane::Front, work)?;
            return self.child(&at.place.id, name);
        }
        let way = self.way(&root, Lane::Front)?;
        let there = join(&folder, name);
        let (place, _) = self.place(&root)?;
        let looking = self.looking(&place, &at.place.id, &way, &folder, false)?;
        let look = way.there()?.look(&way.cx, &there);
        let Some(thing) = self.ask_there(&way, work, look)? else {
            return Ok(None);
        };
        let turn = self.look_turn(&at.place.id);
        let _one = hold(&turn);
        self.bring_in(&looking, vec![thing], work)?;
        self.tell();
        self.child(&at.place.id, name)
    }

    /// Whether anything in a connected folder is limited.
    pub(super) fn has_limited(&self, root: &NodeId) -> Result<bool> {
        for limited in self.storage.all_limited().map_err(|e| self.wrong(e))? {
            let place = self.place(&stored::id(&limited)?)?.0;
            if place.is_away().is_some_and(|its| its.id == *root) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a server has something in a folder by exactly this name.
    pub(super) fn is_listed(
        &self,
        way: &Way,
        folder: &str,
        name: &str,
        work: &Work,
    ) -> Result<bool> {
        let (mut next, mut count) = (None::<String>, 0);
        loop {
            let list = way.there()?.list(&way.cx, folder, next.as_deref());
            let page = self.ask_there(way, work, list)?;
            count += page.things.len().max(LEAST);
            if page.things.iter().any(|thing| thing.name == name) {
                return Ok(true);
            }
            next = page.next;
            if next.is_none() || count >= MOST {
                return Ok(false);
            }
        }
    }

    fn look_turn(&self, folder: &NodeId) -> Arc<std::sync::Mutex<()>> {
        let mut all = hold(&self.away.looking);
        all.retain(|_, turn| Arc::strong_count(turn) > 1);
        all.entry(folder.clone()).or_default().clone()
    }

    fn looking<'a>(
        &self,
        root: &'a Place,
        folder: &'a NodeId,
        way: &'a Way,
        at: &'a str,
        first: bool,
    ) -> Result<Looking<'a>> {
        // Hardly any connected folder has one.
        let mut closed = Vec::new();
        for limited in self.storage.all_limited().map_err(|e| self.wrong(e))? {
            let id = stored::id(&limited)?;
            let place = self.place(&id)?.0;
            if !place.holds_nodes || place.is_away().is_none_or(|r| r.id != root.id) {
                continue;
            }
            let inside = self.signs_in(&id)?;
            closed.push((id, inside));
        }
        Ok(Looking {
            root,
            folder,
            way,
            at,
            first,
            thrown: self.place(folder)?.0.in_trash().is_some(),
            start: (self.clock)(),
            began: Instant::now(),
            closed,
        })
    }

    /// Looks into one folder over there.
    pub(super) fn look_into(&self, folder: &NodeId, lane: Lane, work: &Work) -> Result<()> {
        let before = self.away.looks.load(Ordering::Acquire);
        let turn = self.look_turn(folder);
        let _one = hold(&turn);
        // Somebody else looked, all of it while this one waited.
        if let Some(last) = hold(&self.away.ended).get(folder).cloned()
            && last.began >= before
            && last.ended > before
        {
            return last.why.map_or(Ok(()), Err);
        }
        let began = self.away.looks.fetch_add(1, Ordering::AcqRel) + 1;
        let mut looked = self.look_now(folder, lane, work);
        for _ in 0..TRIES {
            // Somebody changed one of these nodes at that moment, here or while looking
            // into another folder. What is there now is compared again.
            if !matches!(looked, Err(Error::Conflict { .. })) {
                break;
            }
            looked = self.look_now(folder, lane, work);
        }
        let ended = self.away.looks.fetch_add(1, Ordering::AcqRel) + 1;
        let last = Ended {
            began,
            ended,
            why: looked.as_ref().err().cloned(),
        };
        hold(&self.away.ended).insert(folder.clone(), last);
        looked
    }

    fn look_now(&self, folder: &NodeId, lane: Lane, work: &Work) -> Result<()> {
        let Some((root, at)) = self.way_there(folder)? else {
            return Ok(());
        };
        let way = self.way(&root, lane)?;
        let first = self
            .known_there(folder)?
            .is_some_and(|known| known.looked.is_none());
        let place = self.place(&root)?.0;
        let looking = self.looking(&place, folder, &way, &at, first)?;
        match self.look_through(&looking, work) {
            Err(Error::NotFound { .. }) if root == *folder => {
                // Everything in it would be gone. A disk that is not there looks
                // the same, so nothing is believed.
                let why = Error::refused("the folder that was connected is not there any more");
                self.no_way_to(&root, &why);
                Err(why)
            }
            // The folder it is in finds out what became of it.
            Err(Error::NotFound { .. }) => {
                if let Some(known) = self.known_there(folder)? {
                    self.look_soon(&known.folder);
                }
                Ok(())
            }
            Err(e) => {
                if !matches!(e, Error::Unavailable { .. }) {
                    self.no_way_to(&root, &e);
                }
                Err(e)
            }
            Ok(()) => self.has_looked(folder, first),
        }
    }

    fn has_looked(&self, folder: &NodeId, first: bool) -> Result<()> {
        let now = (self.clock)();
        hold(&self.away.looked).insert(folder.clone(), now);
        let Some(known) = self.known_there(folder)? else {
            return Ok(());
        };
        if first || known.looked.is_none_or(|looked| now - looked > WRITTEN) {
            let looked = Some(now);
            self.write_known(vec![(folder.clone(), Some(Known { looked, ..known }))])?;
        }
        Ok(())
    }

    fn look_through(&self, it: &Looking<'_>, work: &Work) -> Result<()> {
        let known = self.known_in(it.folder)?;
        // A server that has other names every time would fill the tree.
        let mut room = MOST.saturating_sub(known.len());
        let mut by_name: HashMap<String, (NodeId, Known)> = HashMap::with_capacity(known.len());
        for (id, known) in known {
            let Some((other, was)) = by_name.remove(&known.name) else {
                by_name.insert(known.name.clone(), (id, known));
                continue;
            };
            // One thing over there is one here: the one that has its name. Whoever
            // carries the other one finds out what else that is.
            let (stays, goes) = match self.has_the_name(&other, &was)? {
                true => ((other, was), id),
                false => ((id, known), other),
            };
            by_name.insert(stays.1.name.clone(), stays);
            self.write_known(vec![(goes.clone(), None)])?;
            self.write_waits(vec![(goes, Some(Waits::default()))])?;
        }
        let (mut next, mut count, mut cut) = (None::<String>, 0, false);
        let (mut fresh, mut gone) = (Vec::new(), Vec::new());
        let (mut changed, mut called) = (Vec::new(), Vec::new());
        let mut nothing = true;
        loop {
            let list = it.way.there()?.list(&it.way.cx, it.at, next.as_deref());
            let mut page = self.ask_there(it.way, work, list)?;
            nothing &= page.things.is_empty() && page.unsure.is_empty();
            for name in &page.unsure {
                by_name.remove(name);
            }
            // Some send all of it at once, however much that is.
            cut |= page.things.len() > MOST - count;
            page.things.truncate(MOST - count);
            count = MOST.min(count + page.things.len().max(LEAST));
            for thing in page.things {
                if !can_be_reached(&thing.name) {
                    continue;
                }
                match by_name.remove(&thing.name) {
                    None => fresh.push(thing),
                    Some((id, known)) if known.is_folder() != thing.file.is_none() => {
                        // Another thing has its name now.
                        gone.push((id, known));
                        fresh.push(thing);
                    }
                    Some((id, known)) => {
                        if known.shown.is_some() {
                            called.push((id.clone(), known.clone()));
                        }
                        let news = known.file.as_ref().zip(thing.file);
                        if let Some((was, is)) = news.filter(|(was, is)| was.version != is.version)
                        {
                            let was = was.clone();
                            changed.push((
                                id,
                                Known {
                                    file: Some(was),
                                    ..known
                                },
                                is,
                            ));
                        }
                    }
                }
            }
            if it.first {
                // Whoever waits sees the beginning of a long folder at once.
                fresh.truncate(room);
                room -= fresh.len();
                self.bring_in(it, std::mem::take(&mut fresh), work)?;
                self.tell();
            }
            next = page.next;
            if next.is_none() || count >= MOST {
                break;
            }
        }
        if nothing {
            self.is_really_empty(it, &by_name, work)?;
        }
        // Everything was named, so what was not is not there. Unless somebody put it
        // there after its page was read.
        if next.is_none() && !cut {
            let rest = by_name
                .into_values()
                .filter(|(_, known)| known.at < it.start);
            gone.extend(rest);
        } else {
            fresh.truncate(room);
        }
        let quiet = changed.len() + gone.len() + fresh.len() > FEW;
        for (id, known, is) in changed {
            self.has_changed(it, &id, &known, is, quiet)?;
        }
        let fresh = self.find_moved(it, &mut gone, fresh, work)?;
        for (id, known) in gone {
            self.is_gone(it, &id, &known)?;
        }
        self.bring_in(it, fresh, work)?;
        for (id, known) in called {
            self.gets_its_name(it, &id, &known)?;
        }
        self.tell();
        Ok(())
    }

    /// A list with nothing in it can also mean that something went wrong over there.
    /// So before all that was known goes to the trash, the server is asked about a
    /// few of them by name.
    fn is_really_empty(
        &self,
        it: &Looking<'_>,
        known: &HashMap<String, (NodeId, Known)>,
        work: &Work,
    ) -> Result<()> {
        let were = known.values().filter(|(_, known)| known.at < it.start);
        for (_, known) in were.take(3) {
            let at = join(it.at, &known.name);
            let look = it.way.there()?.look(&it.way.cx, &at);
            if self.ask_there(it.way, work, look)?.is_some() {
                return Err(super::silent());
            }
        }
        Ok(())
    }

    /// Whether a node is called what it is called over there, and is in its place.
    fn has_the_name(&self, id: &NodeId, known: &Known) -> Result<bool> {
        match self.place(id) {
            Err(Error::NotFound { .. }) => Ok(false),
            Ok((place, entry)) => Ok(place.in_trash().is_none()
                && known.is_in_place(&entry)
                && entry.name == known.name),
            Err(e) => Err(e),
        }
    }

    /// Something had to be called something else here, because another thing had its
    /// name. Once that is free, it gets it.
    fn gets_its_name(&self, it: &Looking<'_>, id: &NodeId, known: &Known) -> Result<()> {
        let entry = match self.place(id) {
            Err(Error::NotFound { .. }) => return Ok(()),
            found => found?.1,
        };
        let is_free = check_name(&known.name).is_ok()
            && self
                .child(it.folder, &known.name)?
                .is_none_or(|other| other.id == entry.id);
        if !is_free || !known.is_in_place(&entry) || entry.trashed.is_some() {
            return Ok(());
        }
        let to = To::Place {
            parent: it.folder.to_string(),
            name: known.name.clone(),
        };
        self.edit_there(&entry, to, vec![])?;
        // As it is known by now, and not when this look began.
        if let Some(known) = self.known_there(id)? {
            let shown = None;
            self.write_known(vec![(id.clone(), Some(Known { shown, ..known }))])?;
        }
        Ok(())
    }
}

/// What tells something apart from others with the same name, as far as a list
/// says it.
fn sign(name: &str, bytes: Option<u64>) -> String {
    match bytes {
        Some(bytes) => format!("{name}/{bytes}"),
        None => format!("{name}/"),
    }
}

/// What is different.
impl Inner {
    /// Contents that are over there and nobody has read.
    pub(super) fn mark_of(&self, node: &NodeId, file: &FileThere) -> Held {
        // With the node in it, so that two files never pass for the same one only
        // because they are as long and as old.
        let what = format!("{node}\n{}", file.version);
        self.storage.mark("elsewhere", &what, file.bytes)
    }

    /// Somebody wrote a file over there.
    fn has_changed(
        &self,
        it: &Looking<'_>,
        id: &NodeId,
        known: &Known,
        is: FileThere,
        quiet: bool,
    ) -> Result<()> {
        if hold(&self.away.carrying).contains(id) || known.at >= it.start {
            // It is on its way there, and that is what changed.
            return Ok(());
        }
        let (place, entry) = match self.place(id) {
            Err(Error::NotFound { .. }) => return Ok(()),
            found => found?,
        };
        if place.in_trash().is_some() || !known.is_written(&entry) || !known.is_in_place(&entry) {
            // Somebody changed it here as well. Whoever carries that over finds out
            // that both did.
            return Ok(());
        }
        self.take_theirs(id, &entry, known, is, quiet)
    }

    /// Gives a node the contents that are over there.
    pub(super) fn take_theirs(
        &self,
        id: &NodeId,
        entry: &Stored,
        known: &Known,
        is: FileThere,
        quiet: bool,
    ) -> Result<()> {
        let held = self.mark_of(id, &is);
        let blob = held.blob().id.clone();
        let mut by = self.there_by();
        by.at = is.changed.unwrap_or(by.at).min(by.at);
        let kind = self.drivers.get(&entry.kind)?.stored.clone();
        let mut outcome = Outcome {
            changes: vec![Change::Contents(Blob::clone(held.blob()))],
            ..Outcome::default()
        };
        if !quiet {
            outcome.activity.push(nbk_driver::Activity {
                id: crate::drivers::CHANGED_THERE.into(),
                by: None,
                values: Default::default(),
            });
        }
        let along = self.along();
        let saved = self.storage.save(Save {
            node: id.to_string(),
            kind,
            by,
            base: Base::Whole(entry.rev),
            runner: None,
            woken: None,
            outcome,
            blobs: vec![held],
            tell: vec![],
            only_for: None,
            // What was there before is not here, so nobody can bring it back.
            undo: Undo::Never,
            needs: None,
        });
        drop(along);
        match saved {
            // Somebody was faster. The next look finds the rest.
            Err(e) if Self::is_stale(&e) => return Ok(()),
            saved => saved.map_err(|e| self.wrong(e))?,
        };
        let known = Known {
            file: Some(KnownFile::new(&is.version, is.bytes, &blob)),
            at: (self.clock)(),
            ..known.clone()
        };
        self.write_known(vec![(id.clone(), Some(known))])
    }

    /// Something is not over there any more. It goes to the trash, with everything
    /// people have said about it and who may open it. So if it comes back, all of
    /// that does.
    fn is_gone(&self, it: &Looking<'_>, id: &NodeId, known: &Known) -> Result<()> {
        if hold(&self.away.carrying).contains(id) {
            return Ok(());
        }
        let (place, entry) = match self.place(id) {
            // Nobody has it any more, here either.
            Err(Error::NotFound { .. }) => return self.write_known(vec![(id.clone(), None)]),
            found => found?,
        };
        if place.is_away().is_none_or(|root| root.id != it.root.id) || !known.is_in_place(&entry) {
            // Somebody moved it here. Whoever carries that finds out.
            return Ok(());
        }
        if place.in_trash().is_some() {
            return self.write_known(vec![(id.clone(), None)]);
        }
        let changed = match known.is_folder() {
            true => self.has_waiting(id)?,
            false => !known.is_written(&entry),
        };
        if changed {
            // What somebody changed here stays, and goes back over there.
            return self.goes_back(id, known);
        }
        let gone = Gone {
            folder: it.folder.clone(),
            name: known.name.clone(),
            file: known.file.clone(),
            at: (self.clock)(),
        };
        self.keep_away(vec![Keep {
            kind: GONE.into(),
            key: id.to_string(),
            owner: Some(it.root.id.to_string()),
            value: Some(write(&gone)?),
        }])?;
        let tell = match place.limited && known.is_folder() {
            true => self.limited_is_gone(&place, &entry)?,
            false => vec![],
        };
        self.edit_there(&entry, To::Trashed(true), tell)?;
        self.write_known(vec![(id.clone(), None)])
    }

    /// A limited folder that is gone may only have another name now, and then
    /// everybody could open it. Whoever decides about access hears of it.
    fn limited_is_gone(&self, place: &Place, entry: &Stored) -> Result<Vec<nbk_store::Tell>> {
        let mut tell = Vec::new();
        for person in self.everybody().all.values() {
            let reach = place.reach(&person.id).here;
            if reach.level((self.clock)()) == Some(nbk_core::Level::Admin) {
                tell.push(self.core_tells(
                    nbk_core::NoticeKind::Away,
                    &person.id,
                    "{name} was limited, and it is gone on the other server. If somebody only \
                     renamed it there, look at who can open it now",
                    nbk_driver::json!({ "name": entry.name }),
                )?);
            }
        }
        Ok(tell)
    }

    /// Whether something in a folder still has to be carried over.
    fn has_waiting(&self, folder: &NodeId) -> Result<bool> {
        // Also what somebody changed a moment ago, and nobody has noted yet.
        self.notice_changes()?;
        let waits = self.storage.kept_by(super::WAITS, None);
        for waits in waits.map_err(|e| self.wrong(e))? {
            if let Ok((place, _)) = self.place(&stored::id(&waits.key)?)
                && place.is_in(folder)
                && place.in_trash().is_none()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Something was removed over there and changed here. It goes there again.
    fn goes_back(&self, id: &NodeId, known: &Known) -> Result<()> {
        let mut open = vec![(id.clone(), known.is_folder())];
        let (mut forget, mut waits) = (Vec::new(), Vec::new());
        while let Some((id, is_folder)) = open.pop() {
            if is_folder {
                let inside = self.known_in(&id)?.into_iter();
                open.extend(inside.map(|(id, known)| (id, known.is_folder())));
            }
            forget.push((id.clone(), None));
            waits.push((id, Some(Waits::default())));
        }
        self.write_known(forget)?;
        self.write_waits(waits)
    }

    /// An edit of what the core itself found out over there.
    pub(super) fn edit_there(
        &self,
        entry: &Stored,
        to: To,
        tell: Vec<nbk_store::Tell>,
    ) -> Result<()> {
        let place = self.place_of(entry)?;
        let _alone = self.alone();
        let edit = Edit {
            node: entry.id.clone(),
            by: self.there_by(),
            base: entry.rev,
            said: Vec::from_iter(crate::past::words(&to, &place)),
            to,
            tell,
        };
        match self.storage.edit(edit) {
            Err(e) if Self::is_stale(&e) => Err(Error::Conflict {
                what: entry.name.clone(),
                current: None,
            }),
            saved => {
                self.places.forget();
                saved.map(|_| ()).map_err(|e| self.wrong(e))
            }
        }
    }
}

/// What is new, and what only seems to be.
impl Inner {
    /// What went to the trash because it was gone, the last first.
    fn gone_in(&self, root: &NodeId) -> Result<Vec<(NodeId, Gone)>> {
        let kept = self.storage.kept_by(GONE, Some(root.as_str()));
        let kept = kept.map_err(|e| self.wrong(e))?;
        let one = |kept: nbk_store::Kept| Ok((stored::id(&kept.key)?, super::read(kept.value)?));
        let mut out: Vec<(NodeId, Gone)> = kept.into_iter().map(one).collect::<Result<_>>()?;
        out.sort_by_key(|(_, gone)| std::cmp::Reverse(gone.at));
        // Nobody misses what is older, and it would be looked through every time.
        for (id, _) in out.split_off(out.len().min(REMEMBERED)) {
            self.forget_gone(root, &id)?;
        }
        Ok(out)
    }

    fn forget_gone(&self, root: &NodeId, id: &NodeId) -> Result<()> {
        self.keep_away(vec![Keep {
            kind: GONE.into(),
            key: id.to_string(),
            owner: Some(root.to_string()),
            value: None,
        }])
    }

    /// Finds what is new here because somebody moved or renamed it over there, and
    /// takes its node along. The rest is really new.
    fn find_moved(
        &self,
        it: &Looking<'_>,
        gone: &mut Vec<(NodeId, Known)>,
        fresh: Vec<There>,
        work: &Work,
    ) -> Result<Vec<There>> {
        // What was in the folders that are gone, as far as somebody has looked.
        let mut were = HashMap::new();
        for (id, _) in gone.iter().filter(|(_, known)| known.is_folder()) {
            were.insert(id.clone(), self.signs_in(id)?);
        }
        were.retain(|_, inside| !inside.is_empty());
        let mut rest = Vec::new();
        for thing in fresh {
            let inside = match thing.file.is_none() && !were.is_empty() {
                true => self.signs_there(it, &thing, work)?,
                false => None,
            };
            // The same bytes at the same time as something that has just gone from
            // here. Two that are alike are not told apart, so then it is neither.
            // A folder has nothing of its own to compare, so it is what is in it.
            let is_it = |id: &NodeId, known: &Known| match (&known.file, &thing.file) {
                (Some(was), Some(is)) => was.version == is.version && is.bytes > 0,
                (None, None) => {
                    let was = were.get(id).zip(inside.as_ref());
                    was.is_some_and(|(was, is)| are_alike(was, is))
                }
                _ => false,
            };
            let mut alike = gone
                .iter()
                .enumerate()
                .filter(|(_, (id, known))| is_it(id, known));
            let (one, more) = (alike.next().map(|(at, _)| at), alike.next().is_some());
            match one.filter(|_| !more) {
                Some(at) => {
                    let (id, known) = gone.remove(at);
                    if !self.has_moved(it, &id, &known, &thing)? {
                        gone.push((id, known));
                        rest.push(thing);
                    }
                }
                None => rest.push(thing),
            }
        }
        Ok(rest)
    }

    /// Gives a node the place that something has now over there. `false` if it is
    /// not to be touched.
    fn has_moved(
        &self,
        it: &Looking<'_>,
        id: &NodeId,
        known: &Known,
        thing: &There,
    ) -> Result<bool> {
        let (place, entry) = match self.place(id) {
            Err(Error::NotFound { .. }) => return Ok(false),
            found => found?,
        };
        let is_here = known.is_in_place(&entry) && place.in_trash().is_none();
        if !is_here || hold(&self.away.carrying).contains(id) {
            return Ok(false);
        }
        self.has_place(it, id, &entry, known, thing)?;
        Ok(true)
    }

    /// Moves a node to where something is over there, and writes that down.
    fn has_place(
        &self,
        it: &Looking<'_>,
        id: &NodeId,
        entry: &Stored,
        known: &Known,
        thing: &There,
    ) -> Result<()> {
        let name = self.free_shown(it.folder, &thing.name, Some(id), &HashSet::new())?;
        let to = To::Place {
            parent: it.folder.to_string(),
            name: name.clone(),
        };
        self.edit_there(entry, to, vec![])?;
        let known = Known {
            folder: it.folder.clone(),
            name: thing.name.clone(),
            shown: (name != thing.name).then_some(name),
            at: (self.clock)(),
            ..known.clone()
        };
        self.write_known(vec![(id.clone(), Some(known))])
    }

    /// A name that nobody has in a folder of the tree, nor among `more`.
    fn free_shown(
        &self,
        folder: &NodeId,
        name: &str,
        it: Option<&NodeId>,
        more: &HashSet<String>,
    ) -> Result<String> {
        let mut wrong = None;
        let name = shown(name, |key| {
            more.contains(key)
                || match self.child(folder, key) {
                    Ok(found) => {
                        found.is_some_and(|f| Some(f.id.as_str()) != it.map(NodeId::as_str))
                    }
                    Err(e) => {
                        wrong = Some(e);
                        false
                    }
                }
        });
        wrong.map_or(Ok(name), Err)
    }

    /// Makes nodes for what is new over there.
    fn bring_in(&self, it: &Looking<'_>, mut fresh: Vec<There>, work: &Work) -> Result<()> {
        if fresh.is_empty() {
            return Ok(());
        }
        // Over there two names can differ only in capital letters. The same one
        // should be first every time.
        fresh.sort_by(|a, b| a.name.cmp(&b.name));
        let gone = Lost::new(self.gone_in(&it.root.id)?);
        let left: HashSet<String> = hold(&self.away.left)
            .iter()
            .filter(|(when, root, _)| *when >= it.began && *root == it.root.id)
            .map(|(_, _, at)| at.clone())
            .collect();
        let mut taken = HashSet::new();
        let mut new = Vec::new();
        for thing in fresh {
            // It was there when this look began, and we have taken it away since. If
            // somebody put another one there, the next look finds that.
            if left.contains(&join(it.at, &thing.name)) {
                continue;
            }
            // Whatever somebody made here since goes before what was there once.
            if self.is_here(it, &thing)? || self.comes_back(it, &gone, &thing)? {
                continue;
            }
            if thing.file.is_none() && self.is_a_closed_one(it, &thing, work)? {
                continue;
            }
            let name = self.free_shown(it.folder, &thing.name, None, &taken)?;
            taken.insert(name_key(&name));
            new.push((thing, name));
        }
        let quiet = it.first || new.len() > FEW;
        while !new.is_empty() {
            let rest = new.split_off(new.len().min(STEP));
            self.make_all(it, std::mem::replace(&mut new, rest), quiet)?;
        }
        Ok(())
    }

    fn make_all(&self, it: &Looking<'_>, new: Vec<(There, String)>, quiet: bool) -> Result<()> {
        let now = (self.clock)();
        let (mut creates, mut known) = (Vec::new(), Vec::new());
        for (thing, name) in new {
            let id = ids::node()?;
            let node = stored::id(&id)?;
            let kind = match &thing.file {
                None => self.kinds.top.as_str(),
                Some(_) => {
                    let kind = self.drivers.by_name(&name);
                    let kind = kind.filter(|kind| self.can_be_away(kind));
                    kind.unwrap_or(&self.kinds.file)
                }
            };
            let mut by = self.there_by();
            let mut outcome = Outcome::default();
            let mut blobs = vec![];
            let mut file = None;
            if let Some(there) = &thing.file {
                by.at = there.changed.unwrap_or(now).min(now);
                let held = self.mark_of(&node, there);
                outcome
                    .changes
                    .push(Change::Contents(Blob::clone(held.blob())));
                let blob = &held.blob().id;
                file = Some(KnownFile::new(&there.version, there.bytes, blob));
                blobs.push(held);
            }
            let said = Line {
                id: "_made".into(),
                text: "found it on the other server".into(),
                values: Default::default(),
                by: None,
            };
            creates.push(Create {
                id,
                parent: Some(it.folder.to_string()),
                name: name.clone(),
                kind: self.drivers.get(kind)?.stored.clone(),
                by,
                outcome,
                blobs,
                also: vec![],
                said: if quiet { vec![] } else { vec![said] },
                tell: vec![],
                dated: None,
            });
            known.push((
                node,
                Some(Known {
                    root: it.root.id.clone(),
                    folder: it.folder.clone(),
                    shown: (name != thing.name).then_some(name),
                    name: thing.name,
                    file,
                    at: now,
                    looked: None,
                }),
            ));
        }
        let along = self.along();
        // As long as this is held, nobody limits anything.
        if known
            .iter()
            .any(|(_, it)| it.as_ref().is_some_and(Known::is_folder))
            && self.has_new_limits(it)?
        {
            let what = it.root.name.clone();
            return Err(Error::Conflict {
                what,
                current: None,
            });
        }
        let made = self.storage.create_all(creates);
        drop(along);
        match made {
            // Somebody made something with one of these names a moment ago. All of
            // them are looked at again the next time.
            Err(nbk_store::Error::Taken { .. }) => return Ok(()),
            made => made.map_err(|e| self.wrong(e))?,
        };
        self.write_known(known)
    }

    /// Whether something has come back that was gone before. It has its name, so it
    /// is the same thing.
    fn comes_back(&self, it: &Looking<'_>, gone: &Lost, thing: &There) -> Result<bool> {
        let Some((id, was)) = gone.find(it.folder, thing) else {
            return Ok(false);
        };
        let (place, entry) = match self.place(id) {
            Err(Error::NotFound { .. }) => {
                self.forget_gone(&it.root.id, id)?;
                return Ok(false);
            }
            found => found?,
        };
        if place.trashed.is_none() || !self.was_gone(id)? {
            self.forget_gone(&it.root.id, id)?;
            return Ok(false);
        }
        let was_in = place.above.as_ref();
        let stays = was_in.is_some_and(|above| above.id == *it.folder);
        // What was said about it was for those who could open it there.
        let to = self.place(it.folder)?.0;
        if !stays && !was_in.is_some_and(|above| opens_alike(above, &to)) {
            return Ok(false);
        }
        self.wake(it, id, &entry, thing, was.file.as_ref())?;
        Ok(true)
    }

    /// Whether something is in the trash because it was gone over there, and not
    /// because somebody here put it there later.
    fn was_gone(&self, id: &NodeId) -> Result<bool> {
        let mut before = None;
        loop {
            let page = self.storage.changes_of(id.as_str(), before, 100);
            let page = page.map_err(|e| self.wrong(e))?;
            if let Some(thrown) = page.iter().find(|changed| changed.what == "trashed") {
                return Ok(thrown.by.through.as_deref() == Some(super::THERE));
            }
            before = page.last().map(|last| last.number);
            if before.is_none() {
                return Ok(false);
            }
        }
    }

    /// Takes a node out of the trash, for something that is there again.
    fn wake(
        &self,
        it: &Looking<'_>,
        id: &NodeId,
        entry: &Stored,
        thing: &There,
        was: Option<&KnownFile>,
    ) -> Result<()> {
        let name = self.free_shown(it.folder, &thing.name, Some(id), &HashSet::new())?;
        if name != entry.name || entry.parent.as_deref() != Some(it.folder.as_str()) {
            let to = To::Place {
                parent: it.folder.to_string(),
                name: name.clone(),
            };
            self.edit_there(entry, to, vec![])?;
        }
        let entry = self.place(id)?.1;
        self.edit_there(&entry, To::Trashed(false), vec![])?;
        self.forget_gone(&it.root.id, id)?;
        // What the tree has may be newer than what was there back then.
        let file = thing.file.as_ref().map(|file| {
            let blob = entry.hash.as_deref().unwrap_or_default();
            was.cloned()
                .unwrap_or_else(|| KnownFile::new("", file.bytes, blob))
        });
        let known = Known {
            root: it.root.id.clone(),
            folder: it.folder.clone(),
            shown: (name != thing.name).then_some(name),
            name: thing.name.clone(),
            file,
            at: (self.clock)(),
            // What is in a folder is looked at again.
            looked: None,
        };
        self.write_known(vec![(id.clone(), Some(known.clone()))])?;
        hold(&self.away.looked).remove(id);
        let Some(is) = &thing.file else {
            return Ok(());
        };
        let entry = self.place(id)?.1;
        if !known.is_written(&entry) {
            // Somebody wrote in it here before it was gone. That goes there now.
            return self.write_waits(vec![(id.clone(), Some(Waits::default()))]);
        }
        if was.is_none_or(|was| was.version != is.version) {
            self.take_theirs(id, &entry, &known, is.clone(), true)?;
        }
        Ok(())
    }

    /// Whether the tree has this already, and only nobody noted that. The program
    /// may have died in between.
    fn is_here(&self, it: &Looking<'_>, thing: &There) -> Result<bool> {
        let Some(entry) = self.child(it.folder, &thing.name)? else {
            return Ok(false);
        };
        let id = stored::id(&entry.id)?;
        if entry.name != thing.name {
            return Ok(false);
        }
        if let Some(known) = self.known_there(&id)? {
            // Or it is on its way to this name, or arrived after this look began.
            let arrived = known.folder == *it.folder && known.name == thing.name;
            return Ok(arrived || !known.is_in_place(&entry) && !it.thrown);
        }
        let file = match (&thing.file, self.drivers.holds_nodes(&entry.kind)) {
            (None, true) => None,
            // The one here is on its way there. Whoever carries it finds this one.
            // In the trash it stays here, and the other one is another thing.
            (Some(_), false) if entry.lies == nbk_store::Lies::Here => return Ok(!it.thrown),
            (Some(is), false) => {
                let blob = entry.hash.as_deref().unwrap_or_default();
                // The mark is made from the version, so it says whether it is this one.
                let same = self.mark_of(&id, is).blob().id == blob;
                let version = if same { &*is.version } else { "" };
                let bytes = entry.bytes.unwrap_or_default();
                Some(KnownFile::new(version, bytes, blob))
            }
            _ => return Ok(false),
        };
        let known = Known {
            root: it.root.id.clone(),
            folder: it.folder.clone(),
            name: thing.name.clone(),
            shown: None,
            file,
            at: 0,
            looked: None,
        };
        self.write_known(vec![(id.clone(), Some(known.clone()))])?;
        let was = known.file.as_ref().map(|file| &file.version);
        if let Some(is) = thing.file.as_ref().filter(|is| was != Some(&is.version)) {
            self.take_theirs(&id, &entry, &known, is.clone(), true)?;
        }
        Ok(true)
    }

    /// What is known to be in a folder, to recognize it by.
    fn signs_in(&self, folder: &NodeId) -> Result<HashSet<String>> {
        let inside = self.known_in(folder)?.into_iter();
        let inside =
            inside.map(|(_, known)| sign(&known.name, known.file.as_ref().map(|f| f.bytes)));
        Ok(inside.collect())
    }

    /// What is in a folder over there. `None` if it is gone already.
    fn signs_there(
        &self,
        it: &Looking<'_>,
        thing: &There,
        work: &Work,
    ) -> Result<Option<HashSet<String>>> {
        let at = join(it.at, &thing.name);
        let list = it.way.there()?.list(&it.way.cx, &at, None);
        let page = match self.ask_there(it.way, work, list) {
            Err(Error::NotFound { .. }) => return Ok(None),
            page => page?,
        };
        let there = page.things.iter();
        let there = there.map(|t| sign(&t.name, t.file.as_ref().map(|f| f.bytes)));
        Ok(Some(there.collect()))
    }

    /// Whether a new folder is a limited one that somebody renamed or moved over
    /// there. Going by what is in it, because nothing else tells. Then it stays
    /// limited, and nobody ever sees it open.
    fn is_a_closed_one(&self, it: &Looking<'_>, thing: &There, work: &Work) -> Result<bool> {
        if it.closed.iter().all(|(_, inside)| inside.is_empty()) {
            return Ok(false);
        }
        let at = join(it.at, &thing.name);
        let Some(there) = self.signs_there(it, thing, work)? else {
            return Ok(true);
        };
        for (id, inside) in &it.closed {
            if !could_be(inside, &there) {
                continue;
            }
            // Somebody may have made a copy of it. Then the first one is still where
            // it was, and what they do over there with it is up to them.
            if let Some((root, old)) = self.way_there(id)?
                && root == it.root.id
            {
                let look = it.way.there()?.look(&it.way.cx, &old);
                if old != at && self.ask_there(it.way, work, look)?.is_some() {
                    continue;
                }
            }
            self.closed_one_goes(it, id, thing)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Gives a limited folder the place that it has now over there. If that cannot be
    /// done at this moment, it stays where it is and the next look tries again. Until
    /// then nobody sees it in its new place, which is better than everybody.
    fn closed_one_goes(&self, it: &Looking<'_>, id: &NodeId, thing: &There) -> Result<()> {
        // Another look may find out at the same time that it is not where it was. It
        // goes to the trash first, and only after that nobody knows its place any more.
        // So whoever finds neither the one nor the other only has to look again.
        for _ in 0..TRIES {
            let (place, entry) = match self.place(id) {
                // Somebody deleted it for good a moment ago.
                Err(Error::NotFound { .. }) => return Ok(()),
                found => found?,
            };
            if entry.trashed.is_some() {
                return self.wake(it, id, &entry, thing, None);
            }
            let Some(known) = self.known_there(id)? else {
                continue;
            };
            if self.has_moved(it, id, &known, thing)? {
                return Ok(());
            }
            // The folder around it is gone, and it went to the trash with that.
            if place.in_trash().is_some() && known.is_in_place(&entry) {
                return self.has_place(it, id, &entry, &known, thing);
            }
        }
        Ok(())
    }

    /// Whether a folder in here was limited since this look began. Then something new
    /// may be that one, and nobody has compared the two.
    fn has_new_limits(&self, it: &Looking<'_>) -> Result<bool> {
        for limited in self.storage.all_limited().map_err(|e| self.wrong(e))? {
            let id = stored::id(&limited)?;
            if it.closed.iter().any(|(known, _)| *known == id) {
                continue;
            }
            let place = self.place(&id)?.0;
            if place.holds_nodes && place.is_away().is_some_and(|root| root.id == it.root.id) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Whether two folders have most of what is in either of them in common. Whoever may
/// open one of them can open the other if this is wrong, so it is strict.
fn are_alike(one: &HashSet<String>, other: &HashSet<String>) -> bool {
    one.intersection(other).count() * 2 > one.len().max(other.len())
}

/// Whether one of them could be the other, as far as there is something to compare.
/// Here a mistake only closes a folder that was open.
fn could_be(limited: &HashSet<String>, new: &HashSet<String>) -> bool {
    let same = limited.intersection(new).count();
    same > 0 && same * 2 >= limited.len().min(new.len())
}

/// Whether the same people can open what is in two folders, because the same
/// folder above decides about both.
fn opens_alike(one: &Place, other: &Place) -> bool {
    fn decides(place: &Place) -> Option<&NodeId> {
        let said = |p: &&Place| p.limited || !p.shares.is_empty() || p.bag.user.is_some();
        place.up().find(said).map(|p| &p.id)
    }
    decides(one) == decides(other)
}

/// Going around.
impl Tree {
    /// Looks into what somebody has open, and goes around every connected folder,
    /// with nobody waiting.
    pub(crate) async fn go_around(&self) {
        let next = self.wait(|tree, _| tree.next_looks()).await;
        let (folders, roots) = next.unwrap_or_default();
        for folder in folders {
            self.0.look_soon(&folder);
        }
        for root in roots {
            let tree = self.0.clone();
            tokio::task::spawn_blocking(move || {
                let went = tree.go_round(&root);
                if let Err(e) = went {
                    (tree.trouble)(&format!("going around {root} stopped: {e}"));
                }
            });
        }
    }

    /// Looks into every folder there is once, and waits for it. For tests.
    pub async fn look_everywhere(&self) -> Result<()> {
        self.wait(|tree, work| {
            for root in tree.roots_away()? {
                let mut open = vec![root];
                while let Some(folder) = open.pop() {
                    match tree.look_into(&folder, Lane::Front, work) {
                        Err(Error::Unavailable { .. } | Error::Refused { .. }) => continue,
                        looked => looked?,
                    }
                    let inside = tree.known_in(&folder)?.into_iter();
                    let folders = inside.filter(|(_, known)| known.is_folder());
                    open.extend(folders.map(|(id, _)| id));
                }
            }
            Ok(())
        })
        .await
    }
}

impl Inner {
    /// The folders that somebody has open and that were not looked into for a while,
    /// and the connected folders that it is time to go around.
    fn next_looks(&self) -> Result<(Vec<NodeId>, Vec<NodeId>)> {
        if !self.any_away()? {
            return Ok(Default::default());
        }
        let now = (self.clock)();
        self.away.cached.tidy(now);
        let mut folders = self.open_now();
        folders.retain(|folder| {
            let looked = hold(&self.away.looked).get(folder).copied();
            looked.is_some_and(|looked| now - looked > OPEN)
        });
        let mut roots = self.roots_away()?;
        let mut rounds = hold(&self.away.rounds);
        roots.retain(|root| {
            let round = rounds.entry(root.clone()).or_default();
            let goes = !round.busy && now >= round.after;
            round.busy |= goes;
            goes
        });
        Ok((folders, roots))
    }

    /// Looks into every folder of a connected one, one after the other.
    fn go_round(&self, root: &NodeId) -> Result<()> {
        let mut next = VecDeque::from([root.clone()]);
        let (mut folders, mut found) = (0, 0);
        let mut went = Ok(());
        while let Some(folder) = next.pop_front() {
            if *self.runs.stop.borrow() {
                break;
            }
            match self.look_into(&folder, Lane::Back, &Work::new()) {
                // The next round begins at the top again.
                Err(Error::Unavailable { .. } | Error::Refused { .. }) => break,
                Err(e) if folder == *root => {
                    went = Err(e);
                    break;
                }
                // One folder that nobody may look into does not stop the others.
                _ => {}
            }
            let inside = self.known_in(&folder)?;
            folders += 1;
            found += inside.len();
            // With very many things that nobody has asked for, the rest waits until
            // somebody opens it.
            let full = found > FOUND;
            let goes = |known: &Known| known.is_folder() && (!full || known.looked.is_some());
            next.extend(
                inside
                    .into_iter()
                    .filter(|(_, k)| goes(k))
                    .map(|(id, _)| id),
            );
        }
        let round = Round {
            after: (self.clock)() + AROUND * (folders / 100 + 1),
            busy: false,
        };
        hold(&self.away.rounds).insert(root.clone(), round);
        went
    }
}
