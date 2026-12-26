//! Doing on the disk what was done elsewhere.
//!
//! Before anything of somebody's is replaced or removed, it is moved out of the
//! way and looked at once more. If it is not what we knew, it goes back, and is
//! taken in as something they did.

use super::disk::{Seen, Shape};
use super::names::{OURS, System, is_junk, name_for_node, name_on_disk, stays_out};
use super::{Next, Root, Row, Why, forget, path_of, problem, row, rows, rows_in, store, why};
use crate::db::Tx;
use crate::device::Inner;
use crate::nodes::{self, Node, todo};
use crate::{Error, Result};
use nbk_core::{NodeId, free_name, name_key};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Something that should be on the disk.
#[derive(Debug, Clone)]
struct Want {
    node: NodeId,
    parent: NodeId,
    name: String,
    /// `None` for a folder.
    hash: Option<String>,
    changed: Option<i64>,
}

/// What should be there, each folder before what is in it, and what is there now.
struct Plan {
    wants: Vec<Want>,
    rows: HashMap<NodeId, Row>,
}

/// Whether something was done, or has to wait for something else to be out of the
/// way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Went {
    Done,
    Later,
}

fn plan(conn: &Connection, root: &Root) -> Result<Plan> {
    let rows: HashMap<NodeId, Row> = rows(conn, root.id)?
        .into_iter()
        .map(|row| (row.node.clone(), row))
        .collect();
    let mut in_the_way: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for one in super::problems(conn, root.id, -1)? {
        if let (true, Some(name)) = (one.why.stays(), one.path.file_name()) {
            let folder = one.path.parent().unwrap_or(Path::new("")).to_owned();
            let name = name_key(&name.to_string_lossy());
            in_the_way.entry(folder).or_default().push(name);
        }
    }
    let elsewhere = super::elsewhere(conn, root)?;
    let mut wants = Vec::new();
    let mut left = vec![root.node.clone()];
    let there = nodes::is_live(conn, &root.node)?;
    while let Some(folder) = left.pop().filter(|_| there) {
        let mut taken = HashSet::new();
        let inside = nodes::children(conn, &folder)?;
        let fits = |node: &&Node| {
            let link = node.told.as_ref().is_some_and(|told| told.link.is_some());
            let here = !link && !elsewhere.contains(&node.id);
            !node.is_closed() && here && (node.holds || node.hash.is_some())
        };
        let inside: Vec<&Node> = inside.iter().filter(fits).collect();
        // Whatever has a name that fits keeps it.
        let known = |node: &Node| {
            let row = rows.get(&node.id)?;
            let same = row.parent.as_ref() == Some(&folder)
                && name_for_node(OsStr::new(&row.name)).ok().as_ref() == Some(&node.name);
            same.then(|| row.name.clone())
        };
        taken.extend(
            inside
                .iter()
                .filter_map(|node| known(node))
                .map(|n| name_key(&n)),
        );
        // What is not kept in step keeps its place too, and what something else looks
        // after.
        let at = path_of(conn, root, &folder)?;
        if let Some(at) = &at {
            taken.extend(super::own::names_in(conn, root, at)?);
        }
        if let Some(path) = &at
            && let Ok(path) = path.strip_prefix(&root.path)
        {
            taken.extend(in_the_way.remove(path).into_iter().flatten());
        }
        for node in inside {
            let name = known(node).unwrap_or_else(|| {
                let name = name_on_disk(&node.name, System::THIS);
                let name = free_name(&name, |key| taken.contains(key));
                taken.insert(name_key(&name));
                name
            });
            if node.holds {
                left.push(node.id.clone());
            }
            wants.push(Want {
                node: node.id.clone(),
                parent: folder.clone(),
                name,
                hash: node.hash.clone().filter(|_| !node.holds),
                changed: node.told.as_ref().and_then(|told| told.changed),
            });
        }
    }
    Ok(Plan { wants, rows })
}

impl Inner {
    /// Makes the disk the same as the node, as far as nobody is in the way.
    pub(crate) fn put_on_disk(&self, root: &Root) -> Result<()> {
        let mut may_park = false;
        loop {
            let plan = self.db.read(|c| plan(c, root))?;
            let mut put = Put {
                it: self,
                root,
                later: false,
                did: false,
                may_park,
                parked: Vec::new(),
                full: false,
                only_here: None,
            };
            put.once(&plan)?;
            if put.full {
                self.look_in(root, Duration::from_secs(30));
                return Ok(());
            }
            if !put.later || !put.did && may_park {
                return Ok(());
            }
            // Things that only have to go one after the other do that first. What is
            // left then waits in a circle, and one of them has to step out of it.
            may_park = !put.did;
        }
    }

    /// Takes everything out of a folder that the server has just as it is here, and
    /// leaves the rest. Says how many files are still in it.
    pub(crate) fn empty(&self, root: &Root) -> Result<usize> {
        let (rows, only_here) = self
            .db
            .read(|c| Ok((rows(c, root.id)?, self.only_here(c)?)))?;
        let rows = rows.into_iter().map(|row| (row.node.clone(), row));
        let nothing = Plan {
            wants: Vec::new(),
            rows: rows.collect(),
        };
        let mut put = Put {
            it: self,
            root,
            later: false,
            did: false,
            may_park: false,
            parked: Vec::new(),
            full: false,
            only_here: Some(only_here),
        };
        put.once(&nothing)?;
        self.count(&root.path)
    }

    /// How many files there are in a folder, without ours and those of the system.
    fn count(&self, folder: &Path) -> Result<usize> {
        let mut count = 0;
        let mut left = vec![folder.to_owned()];
        while let Some(folder) = left.pop() {
            for (name, seen) in self
                .disk
                .list(&folder)
                .map_err(|e| Error::io(&folder, &e))?
            {
                if name == OURS || is_junk(&name) {
                    continue;
                }
                match seen.is {
                    Shape::Folder => left.push(folder.join(name)),
                    _ => count += 1,
                }
            }
        }
        Ok(count)
    }

    /// Looks at the disk again, after a while at the latest.
    fn look_in(&self, root: &Root, after: Duration) {
        let at = self.clock.running() + after;
        if let Some(one) = self.tended().get_mut(&root.id) {
            one.look_at = one.look_at.min(at);
            one.put = true;
        }
    }

    /// Contents from wherever they are on this device, to read from the start.
    /// Whoever reads them has to check the hash, because a file in somebody's
    /// folder can change at any time.
    pub(crate) fn find_contents(&self, hash: &str) -> Result<Option<PathBuf>> {
        if self.cache.has(hash) {
            return Ok(Some(self.cache.place(hash)));
        }
        let places = self.db.read(|c| {
            let mut out = Vec::new();
            for (folder, node) in super::with_hash(c, hash)? {
                let Some(root) = super::root(c, folder)? else {
                    continue;
                };
                let row = row(c, folder, &node)?;
                let path = path_of(c, &root, &node)?;
                out.extend(path.zip(row.and_then(|row| row.seen)));
            }
            Ok(out)
        })?;
        for (path, seen) in places {
            let now = self.disk.look(&path);
            if now.is_ok_and(|now| now.is_some_and(|now| now.untouched(&seen))) {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }
}

struct Put<'a> {
    it: &'a Inner,
    root: &'a Root,
    /// Something could not be done yet.
    later: bool,
    /// Something was done, so what could not may be possible now.
    did: bool,
    /// Whether something may be parked, because nothing moves without that.
    may_park: bool,
    /// What waits in our own folder until its place is free.
    parked: Vec<(Want, Row, PathBuf)>,
    full: bool,
    /// Set if the whole folder goes, and then only what the server has. These are the
    /// hashes of what it does not have yet.
    only_here: Option<HashSet<String>>,
}

impl Put<'_> {
    fn once(&mut self, plan: &Plan) -> Result<()> {
        let wanted: HashSet<&NodeId> = plan.wants.iter().map(|want| &want.node).collect();
        for want in &plan.wants {
            if self.is_parked(&want.node) {
                continue;
            }
            let done = match plan.rows.get(&want.node) {
                Some(row) if row.parent.is_some() => {
                    let there = row.parent.as_ref() == Some(&want.parent) && row.name == want.name;
                    if there {
                        Ok(None)
                    } else {
                        self.rename(want, row).map(Some)
                    }
                }
                _ if want.hash.is_none() => self
                    .make_room(want, plan)
                    .and_then(|()| self.make_folder(want, &wanted))
                    .map(Some),
                _ => Ok(None),
            };
            self.note_what(want, done)?;
        }
        let mut gone: Vec<&Row> = plan
            .rows
            .values()
            .filter(|row| !wanted.contains(&row.node))
            .collect();
        gone.sort_by(|a, b| a.node.cmp(&b.node));
        for row in gone {
            // Only the top of what goes. The rest goes with it.
            let within = row.parent.as_ref().filter(|p| !wanted.contains(p));
            if within.is_none_or(|parent| *parent == self.root.node) {
                self.remove(&row.node, &wanted)?;
            }
        }
        while !self.parked.is_empty() {
            let (want, row, from) = self.parked.remove(0);
            let done = self.unpark(&want, &row, &from);
            self.note_what(&want, done.map(Some))?;
        }
        for want in &plan.wants {
            let Some(hash) = &want.hash else { continue };
            if self.full {
                break;
            }
            let row = self.it.db.read(|c| row(c, self.root.id, &want.node))?;
            let done = match row.filter(|row| row.parent.is_some()) {
                Some(row) if row.hash.as_ref() == Some(hash) => Ok(None),
                Some(row) => self.replace(want, &row, hash).map(Some),
                None => self.add(want, hash).map(Some),
            };
            self.note_what(want, done)?;
        }
        Ok(())
    }

    /// Goes on after an error that is about one file, and tells people.
    fn note_what(&mut self, want: &Want, done: Result<Option<Went>>) -> Result<()> {
        let e = match done {
            Ok(None) => return Ok(()),
            Ok(Some(Went::Later)) => {
                #[cfg(test)]
                crate::tests::faults::trace(&"later", want);
                self.later = true;
                return Ok(());
            }
            Ok(Some(Went::Done)) => {
                self.did = true;
                return Ok(());
            }
            Err(e) => e,
        };
        let why = match e {
            Error::Full => {
                self.full = true;
                Why::Full
            }
            Error::Busy { .. } | Error::Damaged { .. } => {
                self.look_again();
                return Ok(());
            }
            Error::Disk { why, .. } => Why::Disk(why),
            e => return Err(e),
        };
        self.tell(want, &why)
    }

    fn tell(&self, want: &Want, why: &Why) -> Result<()> {
        let folder = self.path(&want.parent)?.unwrap_or_default();
        let path = folder.join(&want.name);
        let within = path.strip_prefix(&self.root.path).unwrap_or(&path);
        let now = self.it.clock.now();
        self.it
            .note(|tx| problem(tx, self.root.id, within, Some(why), now))
    }

    fn look_again(&self) {
        self.it.look_in(self.root, Duration::from_secs(1));
    }

    fn path(&self, node: &NodeId) -> Result<Option<PathBuf>> {
        self.it.db.read(|c| path_of(c, self.root, node))
    }

    fn ours(&self, name: &str) -> PathBuf {
        self.root.path.join(OURS).join("new").join(name)
    }

    /// Turns an error of the disk into a note, if it is about this one thing.
    fn about<T>(&self, want: &Want, done: io::Result<T>) -> Result<Option<T>> {
        let e = match done {
            Ok(done) => return Ok(Some(done)),
            Err(e) => e,
        };
        match why(&e) {
            Why::Full => Err(Error::Full),
            what => {
                self.tell(want, &what)?;
                Ok(None)
            }
        }
    }

    /// Writes down what is about to be done.
    fn intend(&self, row: &Row, want: &Want, hash: Option<&String>) -> Result<()> {
        let next = Next {
            parent: want.parent.to_string(),
            name: want.name.clone(),
            hash: hash.cloned(),
        };
        let row = Row {
            next: Some(next),
            ..row.clone()
        };
        self.it.note(|tx| store(tx, self.root.id, &row))?;
        passed!("something is about to be done on the disk");
        Ok(())
    }

    /// Writes down what is there now. `put` is what the file was right before it went
    /// there. If it is anything else by now, somebody was quick, and the next look
    /// has to see that.
    fn done(
        &self,
        want: &Want,
        path: &Path,
        hash: Option<&String>,
        put: Option<Seen>,
    ) -> Result<Went> {
        passed!("something was done on the disk");
        let seen = self.it.disk.look(path).map_err(|e| Error::io(path, &e))?;
        let Some(seen) = seen else {
            // Somebody was quick. The next look finds out.
            self.look_again();
            return Ok(Went::Done);
        };
        let careless = broken!("takes what is there now for what we put there");
        let seen = match put {
            Some(put) if !put.same_contents(&seen) && !careless => {
                self.look_again();
                put
            }
            _ => seen,
        };
        let row = Row {
            node: want.node.clone(),
            parent: Some(want.parent.clone()),
            name: want.name.clone(),
            is_folder: want.hash.is_none(),
            hash: hash.cloned(),
            seen: Some(seen),
            next: None,
        };
        let within = path.strip_prefix(&self.root.path).unwrap_or(path);
        self.it.note(|tx| {
            // Whatever kept it from being there is over.
            problem(tx, self.root.id, within, None, 0)?;
            store(tx, self.root.id, &row)
        })?;
        Ok(Went::Done)
    }

    fn give_up(&self, row: &Row) -> Result<Went> {
        self.it.note(|tx| match row.parent {
            Some(_) => store(tx, self.root.id, row),
            None => forget(tx, self.root.id, &row.node),
        })?;
        Ok(Went::Later)
    }

    /// A folder on the disk belongs to a node that is gone, and another one with
    /// the same name takes its place. So it is that one's from now on, with
    /// everything in it. What does not belong there moves or goes next.
    fn take_over(&self, want: &Want, wanted: &HashSet<&NodeId>) -> Result<bool> {
        let inside = self
            .it
            .db
            .read(|c| rows_in(c, self.root.id, &want.parent))?;
        let key = name_key(&want.name);
        let old = inside
            .into_iter()
            .find(|row| row.is_folder && name_key(&row.name) == key && !wanted.contains(&row.node));
        let Some(old) = old else { return Ok(false) };
        self.it.note(|tx| {
            for mut inside in rows_in(tx, self.root.id, &old.node)? {
                inside.parent = Some(want.node.clone());
                store(tx, self.root.id, &inside)?;
            }
            forget(tx, self.root.id, &old.node)?;
            let row = Row {
                node: want.node.clone(),
                ..old.clone()
            };
            store(tx, self.root.id, &row)
        })?;
        Ok(true)
    }

    fn make_folder(&mut self, want: &Want, wanted: &HashSet<&NodeId>) -> Result<Went> {
        let Some(folder) = self.path(&want.parent)? else {
            return Ok(Went::Later);
        };
        let path = folder.join(&want.name);
        let there = self.it.disk.look(&path).map_err(|e| Error::io(&path, &e))?;
        if let Some(there) = there {
            if there.is == Shape::Folder && self.take_over(want, wanted)? {
                self.did = true;
                return Ok(Went::Later);
            }
            if there.is == Shape::Folder && !self.is_known(want)? {
                // Somebody made the same folder here. It is that one.
                return self.done(want, &path, None, None);
            }
            self.look_again();
            return Ok(Went::Later);
        }
        if self.is_missing(want)? {
            self.look_again();
            return Ok(Went::Later);
        }
        let new = Row {
            node: want.node.clone(),
            parent: None,
            name: want.name.clone(),
            is_folder: true,
            hash: None,
            seen: None,
            next: None,
        };
        self.intend(&new, want, None)?;
        let made = self.it.disk.make_folder(&path);
        if self.about(want, made)?.is_none() {
            return self.give_up(&new);
        }
        self.done(want, &path, None, None)
    }

    /// Whether another node of ours is at the place where this should go.
    fn is_known(&self, want: &Want) -> Result<bool> {
        let (id, parent) = (self.root.id, &want.parent);
        let read = |c: &Connection| super::who_is_at(c, id, parent, &want.name);
        let there = self.it.db.read(read)?;
        // What is parked has left its place.
        Ok(there
            .iter()
            .any(|node| *node != want.node && !self.is_parked(node)))
    }

    /// Whether something of ours should be at the place where this goes, and is not on
    /// the disk. On some disks it can be there under a name that only differs in letter
    /// case, and then it is not in the way.
    fn is_missing(&self, want: &Want) -> Result<bool> {
        let (id, parent) = (self.root.id, &want.parent);
        let read = |c: &Connection| super::who_is_at(c, id, parent, &want.name);
        for node in self.it.db.read(read)? {
            if node == want.node || self.is_parked(&node) {
                continue;
            }
            let there = match self.path(&node)? {
                Some(path) => self.it.disk.look(&path).map_err(|e| Error::io(&path, &e))?,
                None => None,
            };
            if there.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn is_parked(&self, node: &NodeId) -> bool {
        self.parked.iter().any(|(parked, ..)| parked.node == *node)
    }

    /// Something of ours is where a new folder has to be, and belongs somewhere else,
    /// perhaps in that very folder. It is parked until the folder is there.
    fn make_room(&mut self, want: &Want, plan: &Plan) -> Result<()> {
        let (id, parent) = (self.root.id, &want.parent);
        let read = |c: &Connection| super::who_is_at(c, id, parent, &want.name);
        if !self.may_park {
            return Ok(());
        }
        for node in self.it.db.read(read)? {
            let other = plan.wants.iter().find(|other| other.node == node);
            let row = self.it.db.read(|c| row(c, id, &node))?;
            let (Some(other), Some(row)) = (other, row) else {
                continue;
            };
            let stays = row.parent.as_ref() == Some(&other.parent) && row.name == other.name;
            let Some(from) = self.path(&node)?.filter(|_| !stays) else {
                continue;
            };
            let now = self.it.disk.look(&from).map_err(|e| Error::io(&from, &e))?;
            let same = now.is_some_and(|now| row.seen.is_none_or(|was| was.file == now.file));
            if !same {
                self.look_again();
                continue;
            }
            self.intend(&row, other, row.hash.as_ref())?;
            self.park(other, &row, &from)?;
        }
        Ok(())
    }

    /// Puts something in our own folder until its place is free.
    fn park(&mut self, want: &Want, row: &Row, from: &Path) -> Result<Went> {
        let aside = self.ours(&format!("way-{}", want.node));
        let parked = self.it.disk.rename(from, &aside);
        if self.about(want, parked)?.is_none() {
            return self.give_up(row);
        }
        passed!("something was parked");
        self.parked.push((want.clone(), row.clone(), aside));
        Ok(Went::Later)
    }

    fn rename(&mut self, want: &Want, row: &Row) -> Result<Went> {
        let (Some(from), Some(folder)) = (self.path(&want.node)?, self.path(&want.parent)?) else {
            return Ok(Went::Later);
        };
        let to = folder.join(&want.name);
        let now = self.it.disk.look(&from).map_err(|e| Error::io(&from, &e))?;
        let same = |now: &super::Seen| row.seen.is_none_or(|was| was.file == now.file);
        if !now.is_some_and(|now| same(&now)) {
            self.look_again();
            return Ok(Went::Later);
        }
        let there = self.it.disk.look(&to).map_err(|e| Error::io(&to, &e))?;
        if there.is_none() && self.is_missing(want)? {
            // What was there is gone, and nobody has found out yet where it went.
            self.look_again();
            return Ok(Went::Later);
        }
        self.intend(row, want, row.hash.as_ref())?;
        match self.it.disk.rename(&from, &to) {
            Ok(()) => return self.renamed(want, row, &to),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => {
                self.about(want, Err::<(), _>(e))?;
                return self.give_up(row);
            }
        }
        let only_letters = from.parent() == to.parent() && {
            let there = self.it.disk.look(&to).ok().flatten();
            there.is_some_and(|there| same(&there))
        };
        if !only_letters && !self.is_known(want)? {
            // Somebody made something there that we have not seen yet.
            self.give_up(row)?;
            self.look_again();
            return Ok(Went::Later);
        }
        if !self.may_park {
            return self.give_up(row);
        }
        // Out of the way first, so that two things can change places.
        self.park(want, row, &from)
    }

    fn renamed(&self, want: &Want, row: &Row, to: &Path) -> Result<Went> {
        // What is in it did not change because of us.
        let put = row.seen.filter(|_| !row.is_folder);
        self.done(want, to, row.hash.as_ref(), put)
    }

    fn unpark(&mut self, want: &Want, row: &Row, aside: &Path) -> Result<Went> {
        if let Some(folder) = self.path(&want.parent)? {
            let to = folder.join(&want.name);
            let free = !self.is_missing(want)?;
            if free && self.it.disk.rename(aside, &to).is_ok() {
                return self.renamed(want, row, &to);
            }
        }
        // Back to where it was, and another try the next time.
        if let Some(from) = self.path(&want.node)? {
            let _ = self.it.disk.rename(aside, &from);
        }
        self.look_again();
        self.give_up(row)
    }

    /// Removes something that is gone elsewhere, with everything in it.
    fn remove(&mut self, node: &NodeId, wanted: &HashSet<&NodeId>) -> Result<bool> {
        let disk = &*self.it.disk;
        let Some(row) = self.it.db.read(|c| row(c, self.root.id, node))? else {
            return Ok(true);
        };
        let Some(path) = self.path(node)? else {
            self.it.note(|tx| forget(tx, self.root.id, node))?;
            return Ok(true);
        };
        let now = disk.look(&path).map_err(|e| Error::io(&path, &e))?;
        let Some(now) = now else {
            self.it
                .note(|tx| super::forget_below(tx, self.root.id, node))?;
            self.did = true;
            return Ok(true);
        };
        if row.is_folder {
            let mut empty = true;
            for inside in self.it.db.read(|c| rows_in(c, self.root.id, node))? {
                if self.is_parked(&inside.node)
                    && !broken!("waits for something that has left already")
                {
                    // It has left, and perhaps for the very place of this folder.
                    continue;
                }
                if wanted.contains(&inside.node) {
                    // It goes somewhere else first.
                    self.later = true;
                    empty = false;
                } else {
                    empty &= self.remove(&inside.node, wanted)?;
                }
            }
            if !empty {
                return Ok(false);
            }
            if let Ok(left) = disk.list(&path)
                && left.iter().all(|(name, _)| is_junk(name))
            {
                for (name, _) in left {
                    let _ = disk.remove_file(&path.join(name));
                }
            }
            passed!("a folder is about to be removed");
            let removed = disk.remove_folder(&path);
            let within = path.strip_prefix(&self.root.path).unwrap_or(&path);
            let now = self.it.clock.now();
            self.it.note(|tx| {
                forget(tx, self.root.id, node)?;
                if removed.is_err() {
                    let why = Some(&Why::InTheWay);
                    problem(tx, self.root.id, within, why, now)?;
                }
                Ok(())
            })?;
            if removed.is_err() {
                // Something in it is not ours. Looking again finds out what.
                self.look_again();
            }
            self.did = true;
            return Ok(removed.is_ok());
        }
        if !self.may_go(&row)? {
            return Ok(false);
        }
        let careless = broken!("removes a file without looking at it");
        if row.seen.is_none_or(|was| !was.untouched(&now)) && !careless {
            // Somebody wrote to it a moment ago.
            self.look_again();
            return Ok(false);
        }
        self.keep_safe(&row, &path, &now)?;
        let aside = self.ours(&format!("old-{node}"));
        let done = disk.rename(&path, &aside);
        done.map_err(|e| Error::io(&path, &e))?;
        passed!("a file is out of the way");
        let still = disk.look(&aside).ok().flatten();
        if !still.is_some_and(|still| still.same_contents(&now)) && !careless {
            let _ = disk.rename(&aside, &path);
            self.look_again();
            return Ok(false);
        }
        self.it.note(|tx| forget(tx, self.root.id, node))?;
        disk.remove_file(&aside)
            .map_err(|e| Error::io(&aside, &e))?;
        self.did = true;
        Ok(true)
    }

    /// Whether a file may go together with the whole folder: only if the server has it
    /// just like that.
    fn may_go(&self, row: &Row) -> Result<bool> {
        let (Some(only_here), Some(hash)) = (&self.only_here, &row.hash) else {
            return Ok(self.only_here.is_none());
        };
        if broken!("takes away what the server does not have") {
            return Ok(true);
        }
        if only_here.contains(hash) {
            return Ok(false);
        }
        self.it.db.read(|c| {
            let node = nodes::find(c, &row.node)?.and_then(|node| node.told);
            match node {
                Some(told) => Ok(told.hash.as_ref() == Some(hash)),
                // Not open to us any more. It was there the last time we saw it.
                None => is_version(c, hash),
            }
        })
    }

    /// If the only copy of something is the file that is about to go, puts one
    /// aside first.
    fn keep_safe(&self, row: &Row, path: &Path, seen: &super::Seen) -> Result<()> {
        let Some(hash) = &row.hash else { return Ok(()) };
        let safe = self.it.db.read(|c| {
            // What waits to go out is needed here, also if the server had the same
            // before.
            let needed = self.it.only_here(c)?.contains(hash);
            Ok(nodes::is_held(c, hash)? || !needed && self.it.is_known(c, hash)?)
        })?;
        if safe {
            return Ok(());
        }
        let _storing = self.it.storing.read();
        let shared = self.it.cache.put_made(|to| self.it.disk.share(path, to))?;
        let (found, bytes) = match shared {
            Some(done) => done,
            None => {
                let (mut from, _) = self.it.disk.open(path).map_err(|e| Error::io(path, &e))?;
                self.it.cache.put(&mut from)?
            }
        };
        if found != *hash || bytes != seen.bytes {
            let file = path.display().to_string();
            return Err(Error::Busy { file });
        }
        self.it.note(|tx| self.it.keep_contents(tx, hash, bytes))
    }

    /// Brings contents next to where they go, whole and safe on the disk.
    fn bring(
        &self,
        want: &Want,
        hash: &str,
        like: Option<&Path>,
    ) -> Result<Option<(PathBuf, Seen)>> {
        let disk = &*self.it.disk;
        let Some(from) = self.it.find_contents(hash)? else {
            self.it.note(|tx| todo(tx, "fetch", &want.node))?;
            self.it.ring();
            return Ok(None);
        };
        let part = self.ours(&format!("part-{}", want.node));
        let new = self.ours(&format!("new-{}", want.node));
        for old in [&part, &new] {
            if disk.look(old).map_err(|e| Error::io(old, &e))?.is_some() {
                disk.remove_file(old).map_err(|e| Error::io(old, &e))?;
            }
        }
        let copied = disk.copy(&from, &part);
        if self.about(want, copied)?.is_none() {
            let _ = disk.remove_file(&part);
            return Ok(None);
        }
        // From somebody's folder it can be something else by now.
        let (mut whole, _) = disk.open(&part).map_err(|e| Error::io(&part, &e))?;
        let (found, _) = crate::cache::copy(&mut whole, &mut io::sink(), &part)?;
        drop(whole);
        if found != *hash {
            let _ = disk.remove_file(&part);
            let file = want.name.clone();
            return Err(Error::Busy { file });
        }
        disk.dress(&part, want.changed, like)
            .and_then(|()| disk.flush(&part))
            .and_then(|()| disk.rename(&part, &new))
            .map_err(|e| Error::io(&new, &e))?;
        let seen = disk.look(&new).map_err(|e| Error::io(&new, &e))?;
        passed!("new contents are ready");
        Ok(seen.map(|seen| (new, seen)))
    }

    fn add(&mut self, want: &Want, hash: &String) -> Result<Went> {
        let Some(folder) = self.path(&want.parent)? else {
            return Ok(Went::Later);
        };
        let path = folder.join(&want.name);
        let there = self.it.disk.look(&path).map_err(|e| Error::io(&path, &e))?;
        if there.is_some() || self.is_missing(want)? {
            // Somebody has something there that we have to look at first, or took
            // away what was there.
            self.look_again();
            return Ok(Went::Later);
        }
        let Some((new, put)) = self.bring(want, hash, None)? else {
            return Ok(Went::Later);
        };
        let row = Row {
            node: want.node.clone(),
            parent: None,
            name: want.name.clone(),
            is_folder: false,
            hash: None,
            seen: None,
            next: None,
        };
        self.intend(&row, want, Some(hash))?;
        let placed = self.it.disk.rename(&new, &path);
        if let Err(e) = placed {
            let _ = self.it.disk.remove_file(&new);
            if e.kind() == ErrorKind::AlreadyExists {
                self.look_again();
            } else {
                self.about(want, Err::<(), _>(e))?;
            }
            return self.give_up(&row);
        }
        self.done(want, &path, Some(hash), Some(put))
    }

    fn replace(&mut self, want: &Want, row: &Row, hash: &String) -> Result<Went> {
        let disk = &*self.it.disk;
        let Some(path) = self.path(&want.node)? else {
            return Ok(Went::Later);
        };
        let careless = broken!("replaces a file without looking at it");
        let now = disk.look(&path).map_err(|e| Error::io(&path, &e))?;
        let Some(now) = now.filter(|now| careless || row.seen.is_some_and(|w| w.untouched(now)))
        else {
            self.look_again();
            return Ok(Went::Later);
        };
        self.keep_safe(row, &path, &now)?;
        let Some((new, put)) = self.bring(want, hash, Some(&path))? else {
            return Ok(Went::Later);
        };
        self.intend(row, want, Some(hash))?;
        match disk.swap(&new, &path) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::Unsupported => {
                let old = self.ours(&format!("old-{}", want.node));
                disk.rename(&path, &old).map_err(|e| Error::io(&path, &e))?;
                passed!("a file is out of the way");
                if let Err(e) = disk.rename(&new, &path) {
                    let _ = disk.rename(&old, &path);
                    self.about(want, Err::<(), _>(e))?;
                    return self.give_up(row);
                }
                disk.rename(&old, &new).map_err(|e| Error::io(&old, &e))?;
            }
            Err(e) => {
                self.about(want, Err::<(), _>(e))?;
                return self.give_up(row);
            }
        }
        passed!("two files changed places");
        // What came out has to be what we looked at.
        let old = disk.look(&new).ok().flatten();
        if !old.is_some_and(|old| old.same_contents(&now)) && !careless {
            let _ = disk.swap(&new, &path);
            self.look_again();
            return self.give_up(row);
        }
        let done = self.done(want, &path, Some(hash), Some(put))?;
        disk.remove_file(&new).map_err(|e| Error::io(&new, &e))?;
        Ok(done)
    }
}

/// Whether a new folder has nothing in it that could be kept in step, although it
/// is not empty. It was left behind when the rest of it went.
pub(crate) fn only_leftovers(listed: &[(std::ffi::OsString, super::Seen)]) -> bool {
    let mut real = listed.iter().filter(|(name, _)| !is_junk(name)).peekable();
    let useless = |(name, seen): &(std::ffi::OsString, super::Seen)| {
        stays_out(name) || !matches!(seen.is, Shape::File | Shape::Folder) || seen.away
    };
    real.peek().is_some() && real.all(useless)
}

/// Whether the server has or had some contents.
pub(crate) fn is_version(conn: &Connection, hash: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM versions WHERE hash = ?1";
    Ok(crate::db::one(conn, sql, &[&hash], |_| Ok(()))?.is_some())
}

/// Remembers which contents the server has or had, so that a file with them can
/// go.
pub(crate) fn note_version(tx: &Tx<'_>, hash: &str) -> Result<()> {
    let sql = "INSERT OR IGNORE INTO versions (hash) VALUES (?1)";
    crate::db::run(tx, sql, &[&hash])?;
    Ok(())
}
