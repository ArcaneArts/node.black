//! Turning what somebody did on the disk into changes that go out.

use super::disk::Seen;
use super::names::name_for_node;
use super::{Next, Root, Row, Why, forget, forget_below, problem, row, rows_in, store, unfinished};
use crate::clash::{self, Here, beside_name, free_in};
use crate::db::{Tx, run};
use crate::device::Inner;
use crate::nodes::{self, Node, find, is_live};
use crate::waiting::{self, Unsent, What};
use crate::{Error, Result};
use nbk_core::{NodeId, free_name, name_key};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The hash of some contents, how long they are, and whether there is a copy of
/// them aside.
type Contents = (String, u64, bool);

/// Something that is somewhere else now: what it was, the folder it is in, its name,
/// what it is, and what is in it if that is different too.
type Moved = (Row, NodeId, String, Option<Seen>, Option<Contents>);

/// What was found on the disk.
#[derive(Default)]
pub(crate) struct Found {
    /// Files that somebody wrote to, or that were put in the place of one.
    pub changed: Vec<(Row, Seen, String, u64, bool)>,
    /// What is somewhere else now.
    pub moved: Vec<Moved>,
    /// New folders: an ID for each, the folder it is in, and its name.
    pub folders: Vec<(NodeId, NodeId, String, Seen)>,
    /// New files.
    pub files: Vec<(NodeId, String, Seen, String, u64, bool)>,
    /// Folders that are the same by their name, and are others for the disk.
    pub made_again: Vec<(Row, Seen)>,
    /// What somebody removed.
    pub gone: Vec<Row>,
    pub problems: Vec<(PathBuf, Why)>,
    /// What something else looks after, and somebody moved: the folder it is in, its
    /// name, and where that is.
    pub own_moved: Vec<(Root, NodeId, String, PathBuf)>,
    /// And what somebody removed.
    pub own_gone: Vec<i64>,
    /// Whether everything was looked at.
    pub whole: bool,
    /// Too much is gone to go on without asking: how many files, out of how many.
    pub asks: Option<(usize, usize)>,
}

impl Found {
    /// Something was copied and then removed, or moved in a way that made a new
    /// file of it. If the contents say so, it is the same.
    pub fn match_by_contents(&mut self, gone: Vec<Row>) -> Vec<Row> {
        let mut left = Vec::new();
        for row in gone {
            let same = |file: &(NodeId, String, Seen, String, u64, bool)| {
                Some(&file.3) == row.hash.as_ref() && file.4 > 0
            };
            let mut all = self.files.iter().enumerate().filter(|(_, file)| same(file));
            let first = all.next().map(|(at, _)| at);
            let named = self.files.iter().position(|f| same(f) && f.1 == row.name);
            // With several to choose from, only the one with its name.
            let at = named.or(first.filter(|_| all.next().is_none()));
            match at {
                Some(at) if !row.is_folder => {
                    let (parent, name, seen, ..) = self.files.remove(at);
                    self.moved.push((row, parent, name, Some(seen), None));
                }
                _ => left.push(row),
            }
        }
        left
    }

    fn is_empty(&self) -> bool {
        self.changed.is_empty()
            && self.moved.is_empty()
            && self.folders.is_empty()
            && self.files.is_empty()
            && self.made_again.is_empty()
            && self.gone.is_empty()
            && self.own_moved.is_empty()
            && self.own_gone.is_empty()
    }
}

/// Writing down one look at a folder.
struct Taking<'a> {
    it: &'a Inner,
    tx: &'a Tx<'a>,
    here: Here,
    root: &'a Root,
    /// New folders that turned out to be ones that exist.
    real: HashMap<NodeId, NodeId>,
}

impl Inner {
    /// Writes down what was found, together with the changes that follow from it.
    pub(crate) fn take_in(&self, root: &Root, found: Found) -> Result<()> {
        let here = self.here();
        if found.is_empty() && found.problems.is_empty() && !found.whole {
            return Ok(());
        }
        let step = |tx: &Tx<'_>| {
            let mut taking = Taking {
                it: self,
                tx,
                here: here.clone(),
                root,
                real: HashMap::new(),
            };
            taking.all(found)
        };
        // Somebody's work is in here for the first time.
        self.save(step)?;
        self.ring();
        Ok(())
    }
}

impl Taking<'_> {
    fn all(&mut self, found: Found) -> Result<()> {
        if found.whole {
            let sql = "DELETE FROM problems WHERE folder = ?1 AND why NOT IN ('\"full\"')";
            run(self.tx, sql, &[&self.root.id])?;
        }
        for (path, why) in &found.problems {
            problem(self.tx, self.root.id, path, Some(why), self.here.now)?;
        }
        for (row, seen) in found.made_again {
            let seen = Some(seen);
            store(self.tx, self.root.id, &Row { seen, ..row })?;
        }
        for (node, parent, name, seen) in found.folders {
            self.folder(node, parent, name, seen)?;
        }
        let moved = !found.moved.is_empty();
        for (row, parent, name, seen, contents) in found.moved {
            self.moved(row, parent, name, seen, contents)?;
        }
        if moved {
            clash::come_back(self.tx, &self.here)?;
        }
        for (row, seen, hash, bytes, aside) in found.changed {
            self.changed(row, seen, hash, bytes, aside)?;
        }
        for (parent, name, seen, hash, bytes, aside) in found.files {
            self.file(parent, name, seen, hash, bytes, aside)?;
        }
        for row in found.gone {
            self.gone(&row)?;
        }
        for (own, parent, name, path) in found.own_moved {
            self.own_moved(&own, &parent, &name, &path)?;
        }
        for own in found.own_gone {
            // Removing it from this computer says nothing about what everybody else
            // has. Whoever wants it here again disconnects it.
            if !broken!("throws a repository away for everybody") {
                super::set_state(self.tx, own, &super::FolderState::PutAway { kept: 0 })?;
            } else if let Some(own) = super::root(self.tx, own)? {
                let node = nodes::get(self.tx, &own.node)?;
                crate::door::throw_away(self.tx, &self.here, &node, None)?;
            }
        }
        Ok(())
    }

    /// Somebody moved or renamed something that has a way of its own.
    fn own_moved(&mut self, own: &Root, parent: &NodeId, name: &str, path: &Path) -> Result<()> {
        super::own::set_place(self.tx, own.id, path, None, self.root.id)?;
        let Some(node) = find(self.tx, &own.node)? else {
            return Ok(());
        };
        let Some(into) = self.into(parent)? else {
            return self.only_here(parent, name);
        };
        let Some(called) = self.name(&into, name)? else {
            return Ok(());
        };
        let was = own.path.file_name().map(name_for_node);
        // Only what they changed. Perhaps the folder around it was moved, or the name
        // on the disk was never the real one.
        let called = match was {
            Some(Ok(was)) if was == called => node.name.clone(),
            _ => called,
        };
        self.move_node(&node, into, called)
    }

    /// Notes that somebody moved a node to a folder, under a name.
    fn move_node(&self, node: &Node, into: NodeId, called: String) -> Result<()> {
        let from = node.parent.clone();
        let there = from.as_ref() == Some(&into) && node.name == called;
        if there || nodes::is_in(self.tx, &into, &node.id)? {
            return Ok(());
        }
        let taken = nodes::named(self.tx, &into, &called)?;
        let name = match taken.iter().all(|one| one.id == node.id) {
            true => called,
            false => free_in(self.tx, &into, &called, Some(&node.id))?,
        };
        let what = What::Move {
            name: (name != node.name).then_some(name),
            was: from.clone().map(|from| (from, node.name.clone())),
        };
        let into = Some(into).filter(|to| Some(to) != from.as_ref());
        let now = self.here.now;
        waiting::add(self.tx, None, Some(&node.id), into.as_ref(), &what, now)?;
        nodes::refresh(self.tx, &node.id)
    }

    /// The node of a folder on the disk that something is in. If somebody else
    /// threw it away, there is a new one, and the folder on the disk is that one
    /// from now on.
    fn into(&mut self, parent: &NodeId) -> Result<Option<NodeId>> {
        let parent = self.real.get(parent).unwrap_or(parent).clone();
        let parent = nodes::resolve(self.tx, &parent)?;
        if is_live(self.tx, &parent)? {
            let closed = nodes::get(self.tx, &parent)?.is_closed();
            return Ok(Some(parent).filter(|_| !closed));
        }
        let Some(live) = clash::live_folder(self.tx, &self.here, &parent)? else {
            return Ok(None);
        };
        if row(self.tx, self.root.id, &live)?.is_none()
            && let Some(mut old) = row(self.tx, self.root.id, &parent)?
        {
            forget(self.tx, self.root.id, &parent)?;
            old.node = live.clone();
            if let Some(above) = nodes::get(self.tx, &live)?.parent {
                old.parent = Some(above);
            }
            store(self.tx, self.root.id, &old)?;
            for mut inside in rows_in(self.tx, self.root.id, &parent)? {
                inside.parent = Some(live.clone());
                store(self.tx, self.root.id, &inside)?;
            }
        }
        self.real.insert(parent, live.clone());
        Ok(Some(live))
    }

    /// The name for a node, or `None` with a note about why there is none.
    fn name(&self, parent: &NodeId, name: &str) -> Result<Option<String>> {
        match name_for_node(OsStr::new(name)) {
            Ok(name) => Ok(Some(name)),
            Err(why) => {
                let folder = super::path_of(self.tx, self.root, parent)?;
                let path = folder.unwrap_or_default().join(name);
                let within = path.strip_prefix(&self.root.path).unwrap_or(&path);
                let why = Why::Name(why);
                problem(self.tx, self.root.id, within, Some(&why), self.here.now)?;
                Ok(None)
            }
        }
    }

    fn write_row(
        &self,
        node: &NodeId,
        parent: &NodeId,
        name: String,
        hash: Option<String>,
        seen: Seen,
    ) -> Result<()> {
        let row = Row {
            node: node.clone(),
            parent: Some(parent.clone()),
            name,
            is_folder: hash.is_none(),
            hash,
            seen: Some(seen),
            next: None,
        };
        store(self.tx, self.root.id, &row)
    }

    /// Whether something in the node is waiting for a place on the disk, and this
    /// could be it.
    fn is_free(&self, node: &Node) -> Result<bool> {
        if super::elsewhere(self.tx, self.root)?.contains(&node.id) {
            return Ok(false);
        }
        let row = row(self.tx, self.root.id, &node.id)?;
        Ok(row.is_none_or(|row| row.parent.is_none()))
    }

    /// Something new is in a folder that we cannot open any more. It stays on the
    /// disk, and people can see why it does not go anywhere.
    fn only_here(&self, parent: &NodeId, name: &str) -> Result<()> {
        let folder = super::path_of(self.tx, self.root, parent)?;
        let path = folder.unwrap_or_default().join(name);
        let within = path.strip_prefix(&self.root.path).unwrap_or(&path);
        let why = Some(&Why::Closed);
        problem(self.tx, self.root.id, within, why, self.here.now)
    }

    fn folder(&mut self, id: NodeId, parent: NodeId, name: String, seen: Seen) -> Result<()> {
        let was = parent;
        let Some(parent) = self.into(&was)? else {
            return self.only_here(&was, &name);
        };
        let Some(called) = self.name(&parent, &name)? else {
            return Ok(());
        };
        let there = nodes::named(self.tx, &parent, &called)?;
        for one in &there {
            if one.holds && !one.is_closed() && self.is_free(one)? {
                self.real.insert(id, one.id.clone());
                return self.write_row(&one.id, &parent, name, None, seen);
            }
        }
        let called = match there.is_empty() {
            true => called,
            false => free_in(self.tx, &parent, &called, None)?,
        };
        let what = What::Make {
            name: called,
            kind: self.it.settings.folder.clone(),
            say_kind: true,
            input: Default::default(),
            holds: true,
            hash: None,
            bytes: None,
            unsent: Unsent::default(),
        };
        self.make(&id, &parent, &what, true)?;
        self.write_row(&id, &parent, name, None, seen)
    }

    fn make(&self, id: &NodeId, parent: &NodeId, what: &What, holds: bool) -> Result<()> {
        waiting::add(self.tx, None, Some(id), Some(parent), what, self.here.now)?;
        let mut new = Node::new(id.clone(), Some(parent.clone()), "", "", holds);
        new.listed = holds;
        new.used = self.tx.tick()?;
        nodes::rebase(self.tx, &mut new)?;
        nodes::settle(self.tx, id)
    }

    fn aside(&self, hash: &str, bytes: u64, aside: bool) -> Result<()> {
        if aside {
            self.it.keep_contents(self.tx, hash, bytes)?;
        }
        Ok(())
    }

    fn file(
        &mut self,
        parent: NodeId,
        name: String,
        seen: Seen,
        hash: String,
        bytes: u64,
        aside: bool,
    ) -> Result<()> {
        let was = parent;
        let Some(parent) = self.into(&was)? else {
            return self.only_here(&was, &name);
        };
        let Some(called) = self.name(&parent, &name)? else {
            return Ok(());
        };
        let there = nodes::named(self.tx, &parent, &called)?;
        for one in &there {
            // The same thing is in the node already, and was on its way here.
            if one.hash.as_ref() == Some(&hash) && self.is_free(one)? {
                self.aside(&hash, bytes, aside)?;
                return self.write_row(&one.id, &parent, name, Some(hash), seen);
            }
        }
        self.aside(&hash, bytes, aside)?;
        let fresh = match there.is_empty() {
            true => called.clone(),
            false => {
                let beside = beside_name(&called, &self.here.device);
                free_in(self.tx, &parent, &beside, None)?
            }
        };
        if let Some(other) = there.first().filter(|one| !one.holds) {
            let note = crate::Note::BothKept {
                node: other.id.clone(),
                name: called,
                fresh: fresh.clone(),
            };
            clash::note(self.tx, &self.here, &note)?;
        }
        let id = nodes::new_id(self.tx)?;
        let what = What::Make {
            kind: self.it.kind_by_name(self.tx, &fresh)?,
            name: fresh,
            say_kind: false,
            input: Default::default(),
            holds: false,
            hash: Some(hash.clone()),
            bytes: Some(bytes),
            unsent: Unsent::default(),
        };
        self.make(&id, &parent, &what, false)?;
        self.write_row(&id, &parent, name, Some(hash), seen)
    }

    /// Somebody wrote to a file.
    fn changed(
        &mut self,
        mut row: Row,
        seen: Seen,
        hash: String,
        bytes: u64,
        aside: bool,
    ) -> Result<()> {
        let old = row.hash.replace(hash.clone());
        row.seen = Some(seen);
        row.next = None;
        if old.as_ref() == Some(&hash) {
            return store(self.tx, self.root.id, &row);
        }
        self.aside(&hash, bytes, aside)?;
        if !is_live(self.tx, &row.node)? {
            // Somebody else threw it away. What was written here is worth more.
            forget(self.tx, self.root.id, &row.node)?;
            let Some(parent) = row.parent else {
                return Ok(());
            };
            // If a new one was made from this very file already, this is its next
            // version.
            if let Ok(called) = name_for_node(OsStr::new(&row.name)) {
                for one in nodes::named(self.tx, &parent, &called)? {
                    if one.told.is_none() && one.hash == old && !one.holds && self.is_free(&one)? {
                        self.write_row(&one.id, &parent, row.name, Some(hash.clone()), seen)?;
                        return self.write(&one.id, old, hash, bytes);
                    }
                }
            }
            return self.file(parent, row.name, seen, hash, bytes, aside);
        }
        store(self.tx, self.root.id, &row)?;
        let node = nodes::get(self.tx, &row.node)?;
        if node.hash.as_ref() == Some(&hash) {
            return Ok(());
        }
        self.write(&node.id, old, hash, bytes)
    }

    /// Adds a new version, made from an old one.
    fn write(&self, node: &NodeId, on: Option<String>, hash: String, bytes: u64) -> Result<()> {
        // If the last version was only in this very file, it is gone now, and
        // this one takes its place.
        let last = waiting::of_node(self.tx, node)?.into_iter().rev();
        for mut wait in last {
            let Some((sent, _)) = wait.contents() else {
                continue;
            };
            if Some(sent) == on.as_deref() && !nodes::is_held(self.tx, sent)? {
                match &mut wait.what {
                    What::Make {
                        hash: h, bytes: b, ..
                    } => (*h, *b) = (Some(hash), Some(bytes)),
                    What::Write {
                        hash: h, bytes: b, ..
                    } => (*h, *b) = (hash, bytes),
                    _ => return Ok(()),
                }
                wait.request = nodes::random_id(self.tx)?;
                waiting::store(self.tx, &wait)?;
                return nodes::refresh(self.tx, node);
            }
            break;
        }
        let what = What::Write { hash, bytes, on };
        waiting::add(self.tx, None, Some(node), None, &what, self.here.now)?;
        nodes::refresh(self.tx, node)
    }

    /// Somebody moved or renamed something.
    fn moved(
        &mut self,
        mut row: Row,
        parent: NodeId,
        name: String,
        seen: Option<Seen>,
        contents: Option<Contents>,
    ) -> Result<()> {
        if !is_live(self.tx, &row.node)? {
            // Thrown away elsewhere. If nothing was written to it, that stands, and
            // it only has to be found to be removed.
            row.parent = Some(self.real.get(&parent).unwrap_or(&parent).clone());
            row.name = name;
            row.seen = seen;
            if let (Some((hash, bytes, aside)), Some(seen)) = (contents, seen) {
                return self.changed(row, seen, hash, bytes, aside);
            }
            return store(self.tx, self.root.id, &row);
        }
        let Some(into) = self.into(&parent)? else {
            let node = nodes::get(self.tx, &row.node)?;
            if node.is_closed() || node.parent.as_ref() == Some(&parent) {
                return self.only_here(&parent, &name);
            }
            // The folder is closed to us, and this belongs somewhere else by now. It
            // only has to be found to go there.
            row.parent = Some(parent);
            row.name = name;
            row.next = None;
            row.seen = seen.or(row.seen);
            store(self.tx, self.root.id, &row)?;
            if let (Some((hash, bytes, aside)), Some(seen)) = (contents, seen) {
                return self.changed(row, seen, hash, bytes, aside);
            }
            return Ok(());
        };
        let was = (row.parent.clone(), row.name.clone());
        let Some(called) = self.name(&into, &name)? else {
            return Ok(());
        };
        let node = nodes::get(self.tx, &row.node)?;
        row.parent = Some(into.clone());
        row.name = name;
        row.next = None;
        let old_seen = row.seen;
        row.seen = seen.or(old_seen);
        store(self.tx, self.root.id, &row)?;

        let from = node.parent.clone();
        let renamed = name_for_node(OsStr::new(&was.1)).ok().as_ref() != Some(&called);
        let elsewhere = was.0.as_ref() != Some(&into);
        let there = from.as_ref() == Some(&into) && node.name == called;
        let circle = nodes::is_in(self.tx, &into, &node.id)?;
        if (renamed || elsewhere) && !there && !circle {
            let to = if elsewhere { Some(into) } else { from.clone() };
            let folder = to.clone().unwrap_or_else(|| node.id.clone());
            let want = if renamed { called } else { node.name.clone() };
            let taken = nodes::named(self.tx, &folder, &want)?;
            let name = match taken.iter().all(|one| one.id == node.id) {
                true => want,
                false => free_in(self.tx, &folder, &want, Some(&node.id))?,
            };
            let what = What::Move {
                name: (name != node.name).then_some(name),
                was: from.clone().map(|from| (from, node.name.clone())),
            };
            let into = to.filter(|to| Some(to) != from.as_ref());
            waiting::add(
                self.tx,
                None,
                Some(&node.id),
                into.as_ref(),
                &what,
                self.here.now,
            )?;
            nodes::refresh(self.tx, &node.id)?;
        }
        if let (Some((hash, bytes, aside)), Some(seen)) = (contents, seen) {
            let row = super::row(self.tx, self.root.id, &node.id)?.unwrap_or(row);
            return self.changed(row, seen, hash, bytes, aside);
        }
        Ok(())
    }

    /// Somebody removed something. It goes to the trash, unless there is more to
    /// it than they could see.
    fn gone(&mut self, lost: &Row) -> Result<()> {
        // It may have been found again under another roof.
        let Some(row) = row(self.tx, self.root.id, &lost.node)? else {
            return Ok(());
        };
        if row.parent != lost.parent || row.name != lost.name {
            return Ok(());
        }
        let node = find(self.tx, &row.node)?;
        let Some(node) = node.filter(|node| !node.gone) else {
            return forget_below(self.tx, self.root.id, &row.node);
        };
        // Somebody else moved it meanwhile, so it was not removed from where it is.
        let moved = node.parent != row.parent;
        if moved || !is_live(self.tx, &node.id)? {
            return forget_below(self.tx, self.root.id, &row.node);
        }
        self.throw_away(&node, &row)?;
        forget_below(self.tx, self.root.id, &row.node)
    }

    /// Whether everything in a node was on the disk the way it is.
    fn was_seen(&self, node: &Node) -> Result<bool> {
        let Some(row) = row(self.tx, self.root.id, &node.id)? else {
            return Ok(false);
        };
        if row.parent != node.parent || row.hash != node.hash {
            return Ok(false);
        }
        if node.holds && !node.listed {
            return Ok(false);
        }
        for inside in nodes::children(self.tx, &node.id)? {
            if !self.was_seen(&inside)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn throw_away(&self, node: &Node, row: &Row) -> Result<()> {
        if self.was_seen(node)? || broken!("throws away what was never on the disk") {
            return crate::door::throw_away(self.tx, &self.here, node, None);
        }
        if !node.holds {
            // A newer version was on its way here. It comes back.
            return Ok(());
        }
        let _ = row;
        for inside in nodes::children(self.tx, &node.id)? {
            if let Some(row) = super::row(self.tx, self.root.id, &inside.id)?
                && row.parent == inside.parent
            {
                self.throw_away(&inside, &row)?;
            }
        }
        Ok(())
    }
}

impl Inner {
    /// Something was being done on the disk when the program ended. Finds out
    /// whether it was, so that it is not taken for somebody else's doing.
    pub(crate) fn finish(&self, root: &Root) -> Result<()> {
        for row in self.db.read(|c| unfinished(c, root.id))? {
            let Some(next) = row.next.clone() else {
                continue;
            };
            self.unpark_after_all(root, &row.node, &next)?;
            let done = self.is_done(root, &row, &next)?;
            self.note(|tx| {
                let mut row = row.clone();
                row.next = None;
                if let Some(seen) = done {
                    row.parent = Some(next.parent.parse()?);
                    row.name = next.name.clone();
                    row.hash = next.hash.clone();
                    row.seen = Some(seen);
                }
                match row.parent {
                    Some(_) => store(tx, root.id, &row),
                    None => forget(tx, root.id, &row.node),
                }
            })?;
        }
        self.empty_ours(root)
    }

    /// If something was parked in our folder when the program ended, it goes where it
    /// was going, if it can.
    fn unpark_after_all(&self, root: &Root, node: &NodeId, next: &Next) -> Result<()> {
        let aside = root.path.join(super::OURS).join("new");
        let aside = aside.join(format!("way-{node}"));
        if !matches!(self.disk.look(&aside), Ok(Some(_))) {
            return Ok(());
        }
        let parent: NodeId = next.parent.parse()?;
        if let Some(folder) = self.db.read(|c| super::path_of(c, root, &parent))? {
            // It never takes the place of anything. If this does not work, it goes back
            // to where it was.
            let _ = self.disk.rename(&aside, &folder.join(&next.name));
        }
        Ok(())
    }

    /// What is at the place where something was going to be, if it is that.
    fn is_done(&self, root: &Root, row: &Row, next: &Next) -> Result<Option<Seen>> {
        let parent: NodeId = next.parent.parse()?;
        let folder = self.db.read(|c| super::path_of(c, root, &parent))?;
        let Some(path) = folder.map(|folder| folder.join(&next.name)) else {
            return Ok(None);
        };
        let Ok(Some(seen)) = self.disk.look(&path) else {
            return Ok(None);
        };
        if row.is_folder {
            let same = row.seen.is_none_or(|was| was.file == seen.file);
            return Ok((seen.is == super::Shape::Folder && same).then_some(seen));
        }
        if seen.is != super::Shape::File {
            return Ok(None);
        }
        match self.capture(&path, &seen) {
            Ok((hash, _, _)) if Some(&hash) == next.hash.as_ref() => Ok(Some(seen)),
            _ => Ok(None),
        }
    }

    /// Goes through what we left in our own folder. Whatever is not known to be
    /// safe elsewhere is kept.
    fn empty_ours(&self, root: &Root) -> Result<()> {
        let new = root.path.join(super::OURS).join("new");
        let Ok(left) = self.disk.list(&new) else {
            return Ok(());
        };
        for (name, seen) in left {
            let path = new.join(&name);
            let text = name.to_string_lossy().into_owned();
            if let Some(node) = text.strip_prefix("way-") {
                // It was on its way from one place to another.
                self.bring_back(root, &path, node)?;
                continue;
            }
            if text.starts_with("part-") || seen.is != super::Shape::File {
                // Never finished, and we have it elsewhere.
                let _ = self.disk.remove_file(&path);
                continue;
            }
            let storing = self.storing.read();
            let Ok((hash, bytes, aside)) = self.capture(&path, &seen) else {
                continue;
            };
            let known = self.db.read(|c| self.is_known(c, &hash))?;
            if !known {
                self.note(|tx| {
                    if aside {
                        self.keep_contents(tx, &hash, bytes)?;
                    }
                    let note = crate::Note::Kept {
                        why: crate::NoPlace::Gone,
                        name: root.path.display().to_string(),
                        hash: hash.clone(),
                        bytes,
                        at: self.clock.now(),
                    };
                    clash::note(tx, &self.here(), &note)
                })?;
                if !aside {
                    continue;
                }
            }
            drop(storing);
            let _ = self.disk.remove_file(&path);
        }
        Ok(())
    }

    /// Whether contents are safe somewhere else: on the server, or here.
    pub(crate) fn is_known(&self, conn: &rusqlite::Connection, hash: &str) -> Result<bool> {
        if nodes::is_held(conn, hash)? {
            return Ok(true);
        }
        super::put::is_version(conn, hash)
    }

    /// A folder or file that was parked in our folder while others changed places.
    /// It goes to where it was, or stays where it is until that is free.
    fn bring_back(&self, root: &Root, path: &std::path::Path, node: &str) -> Result<()> {
        let Ok(node) = node.parse::<NodeId>() else {
            return Ok(());
        };
        let (place, name) = self.db.read(|c| {
            let name = find(c, &node)?.map(|node| node.name);
            Ok((super::path_of(c, root, &node)?, name))
        })?;
        let free = |place: &PathBuf| self.disk.look(place).is_ok_and(|there| there.is_none());
        let place = match place.filter(free) {
            Some(place) => place,
            // Something else is there by now. Then it goes to the top, and is found
            // there by the number of the file.
            None => {
                let name = name.unwrap_or_else(|| "moved".into());
                let name = super::names::name_on_disk(&name, super::names::System::THIS);
                let there = self
                    .disk
                    .list(&root.path)
                    .map_err(|e| Error::io(path, &e))?;
                let there = there
                    .iter()
                    .map(|(name, _)| name_key(&name.to_string_lossy()));
                let there: Vec<String> = there.collect();
                root.path
                    .join(free_name(&name, |key| there.iter().any(|one| one == key)))
            }
        };
        let _ = self.disk.rename(path, &place);
        Ok(())
    }
}
