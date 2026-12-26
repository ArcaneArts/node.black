//! Looking at a folder on the disk, and finding out what somebody did there.
//!
//! What still has its name is the same thing, whatever is in it now. Many
//! programs save by writing a new file and giving it the old name, and that must
//! not look like one thing deleted and another made. Only what has lost its place
//! is looked for elsewhere, by the number of the file and then by its contents.

use super::disk::{Seen, Shape};
use super::names::stays_out;
use super::take_in::Found;
use super::{Root, Row, Why, own, rows_in, why};
use crate::cache::{PART, text};
use crate::device::Inner;
use crate::nodes;
use crate::{Error, Result};
use nbk_core::NodeId;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long something has to be quiet before it is taken for finished.
const QUIET: Duration = Duration::from_millis(1500);

/// How much is read in one go, before what was found is written down.
const FILES: usize = 400;
const BYTES: u64 = 512 * 1024 * 1024;

/// Fewer files than this may all go without a question.
const FEW: usize = 10;

/// What came of looking.
pub(crate) enum Looked {
    /// Everything was looked at, and is written down.
    Done,
    /// There is more, or something has to be quiet for a while first.
    Soon(Duration),
    /// Much of it is gone at once.
    Asks { gone: usize, of: usize },
}

/// Something on the disk that we do not know, or not at this place.
struct Fresh {
    parent: NodeId,
    name: String,
    path: PathBuf,
    seen: Seen,
}

/// One look at everything in a folder.
struct Look<'a> {
    it: &'a Inner,
    root: &'a Root,
    top: Seen,
    /// Files whose contents may be different.
    changed: Vec<(Row, PathBuf, Seen)>,
    fresh: Vec<Fresh>,
    /// What is not where it was.
    gone: Vec<Row>,
    /// What was found in another place.
    moved: Vec<(Row, NodeId, String, PathBuf, Seen)>,
    /// New folders, each after the one it is in.
    folders: Vec<(NodeId, NodeId, String, Seen)>,
    matched: HashSet<NodeId>,
    /// Folders that were removed and made again.
    made_again: Vec<(Row, Seen)>,
    problems: Vec<(PathBuf, Why)>,
    files: usize,
    /// What something else looks after in here. Nobody looks into those.
    own: Vec<Root>,
    /// Which of them are where they were.
    own_there: HashSet<i64>,
    /// Which are somewhere else: the folder and the name.
    own_moved: Vec<(Root, NodeId, String, PathBuf)>,
}

impl Inner {
    /// Looks at everything in a folder, and takes in what somebody did there.
    pub(crate) fn look_at_disk(&self, root: &Root, top: &Seen) -> Result<Looked> {
        let mut look = Look {
            it: self,
            root,
            top: *top,
            changed: Vec::new(),
            fresh: Vec::new(),
            gone: Vec::new(),
            moved: Vec::new(),
            folders: Vec::new(),
            matched: HashSet::new(),
            made_again: Vec::new(),
            problems: Vec::new(),
            files: 0,
            own: self.db.read(|c| own::inside(c, root.id))?,
            own_there: HashSet::new(),
            own_moved: Vec::new(),
        };
        look.walk(&root.node, &root.path)?;
        look.follow()?;
        look.take_in()
    }

    /// Reads a file and works out its hash, and puts a copy aside if that costs
    /// little. `Busy` if it changed meanwhile.
    pub(crate) fn capture(&self, path: &Path, seen: &Seen) -> Result<(String, u64, bool)> {
        let disk = &*self.disk;
        let busy = || Error::Busy {
            file: path.display().to_string(),
        };
        let about = |e: std::io::Error| Error::io(path, &e);
        // A copy that shares its bytes with the original costs nothing.
        let (mut from, at_first) = disk.open(path).map_err(about)?;
        if !at_first.untouched(seen) {
            return Err(busy());
        }
        // Reading it is what takes long, and nobody can change it meanwhile.
        let shared = match crate::cache::copies_are_free() {
            true => self.cache.put_made(|to| disk.share(path, to))?,
            false => None,
        };
        let done = if let Some((hash, bytes)) = shared {
            (hash, bytes, true)
        } else if seen.bytes <= 1024 * 1024 {
            let (hash, bytes) = self.cache.put(&mut from)?;
            (hash, bytes, true)
        } else {
            let mut hasher = Sha256::new();
            let mut part = vec![0; PART];
            let mut bytes = 0;
            loop {
                match from.read(&mut part) {
                    Ok(0) => break,
                    Ok(read) => {
                        hasher.update(&part[..read]);
                        bytes += read as u64;
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => return Err(about(e)),
                }
            }
            (text(&hasher.finalize()), bytes, false)
        };
        passed!("a file on the disk was read");
        // Somebody may have written to it, or put another one in its place.
        let still = from.look().map_err(about)?.untouched(seen);
        let there = disk.look(path).map_err(about)?;
        let same = there.is_some_and(|now| now.untouched(seen));
        let whole = still && same && done.1 == seen.bytes;
        match whole || broken!("reads a file that is being written") {
            true => Ok(done),
            false => Err(busy()),
        }
    }
}

impl Look<'_> {
    fn problem(&mut self, path: &Path, why: Why) {
        let within = path.strip_prefix(&self.root.path).unwrap_or(path);
        self.problems.push((within.to_owned(), why));
    }

    /// Looks at one folder and at everything in it that is where it was.
    fn walk(&mut self, folder: &NodeId, path: &Path) -> Result<()> {
        let rows = self.it.db.read(|c| rows_in(c, self.root.id, folder))?;
        let mut known: BTreeMap<String, Vec<Row>> = BTreeMap::new();
        for row in rows {
            if !self.matched.contains(&row.node) {
                known.entry(row.name.clone()).or_default().push(row);
            }
        }
        let listed = match self.it.disk.list(path) {
            Ok(listed) => listed,
            Err(e) => {
                // What cannot be seen is not gone.
                self.problem(path, why(&e));
                return Ok(());
            }
        };
        // In a fixed order, so that two looks at the same thing do the same.
        let mut listed = listed;
        listed.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, seen) in listed {
            if stays_out(&name) {
                continue;
            }
            let at = path.join(&name);
            let is_here = |one: &&Root| one.path == at || one.was.as_ref() == Some(&at);
            if let Some(one) = self.own.iter().find(is_here) {
                self.own_there.insert(one.id);
                continue;
            }
            let Some(name) = name.to_str().map(str::to_owned) else {
                self.problem(&at, Why::Name("is not text".into()));
                continue;
            };
            if name == ".git" {
                self.problem(path, Why::Repository);
                continue;
            }
            // Should two of ours ever be at one place, it is the one whose file this
            // is, and the other one is somewhere else.
            let mut ours = known.remove(&name).unwrap_or_default();
            let is_it = |row: &Row| row.seen.is_some_and(|was| was.file == seen.file);
            let at_first = ours.iter().position(is_it).unwrap_or(0);
            let row = (!ours.is_empty()).then(|| ours.swap_remove(at_first));
            self.gone.extend(ours);
            let why = match seen.is {
                Shape::Link => Some(Why::Link),
                Shape::Other => Some(Why::NotAFile),
                Shape::Folder if seen.disk != self.top.disk => Some(Why::AnotherDisk),
                _ if seen.away => Some(Why::InTheCloud),
                _ => None,
            };
            if let Some(why) = why {
                // If there was something of ours here, it stays as it is
                // everywhere else.
                self.problem(&at, why);
                continue;
            }
            match row {
                Some(row) if row.is_folder && seen.is == Shape::Folder => {
                    let node = row.node.clone();
                    if row.seen.is_none_or(|was| was.file != seen.file) {
                        // Somebody made it again. It has the name, so it is the same
                        // folder, on another place of the disk.
                        self.made_again.push((row, seen));
                    }
                    self.walk(&node, &at)?;
                }
                Some(row) if !row.is_folder && seen.is == Shape::File => {
                    self.files += 1;
                    if row.seen.is_none_or(|was| !was.untouched(&seen)) {
                        self.changed.push((row, at, seen));
                    }
                }
                other => {
                    self.gone.extend(other);
                    self.fresh.push(Fresh {
                        parent: folder.clone(),
                        name,
                        path: at,
                        seen,
                    });
                }
            }
        }
        self.gone.extend(known.into_values().flatten());
        Ok(())
    }

    /// Everything that was in what is gone, by the number of the file.
    fn lost(&self) -> Result<BTreeMap<u64, Row>> {
        let mut out = BTreeMap::new();
        self.it.db.read(|c| {
            let mut left: Vec<Row> = self.gone.clone();
            while let Some(row) = left.pop() {
                if self.matched.contains(&row.node) {
                    continue;
                }
                if row.is_folder {
                    left.extend(rows_in(c, self.root.id, &row.node)?);
                }
                if let Some(seen) = row.seen.filter(|seen| seen.file != 0) {
                    out.insert(seen.file, row);
                }
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// Finds what was moved, and looks into folders that are new.
    fn follow(&mut self) -> Result<()> {
        loop {
            let lost = self.lost()?;
            let mut left = Vec::new();
            let mut any = false;
            for fresh in std::mem::take(&mut self.fresh) {
                let row = lost.get(&fresh.seen.file).filter(|row| {
                    let is_folder = fresh.seen.is == Shape::Folder;
                    row.is_folder == is_folder && !self.matched.contains(&row.node)
                });
                let Some(row) = row else {
                    left.push(fresh);
                    continue;
                };
                any = true;
                self.matched.insert(row.node.clone());
                if row.is_folder {
                    self.walk(&row.node, &fresh.path)?;
                } else {
                    self.files += 1;
                }
                let (parent, name) = (fresh.parent, fresh.name);
                self.moved
                    .push((row.clone(), parent, name, fresh.path, fresh.seen));
            }
            left.append(&mut self.fresh);
            self.fresh = left;
            if any {
                continue;
            }
            // Folders that nobody has seen before can have things in them that we
            // know.
            let is_folder = |fresh: &Fresh| fresh.seen.is == Shape::Folder;
            let (folders, files) = std::mem::take(&mut self.fresh)
                .into_iter()
                .partition(is_folder);
            self.fresh = files;
            let folders: Vec<Fresh> = folders;
            if folders.is_empty() {
                return Ok(());
            }
            for folder in folders {
                let git = self.it.disk.look(&folder.path.join(".git"));
                let same = |one: &&Root| one.file == Some(folder.seen.file);
                if let Some(one) = self.own.iter().find(same).cloned()
                    && !self.own_there.contains(&one.id)
                    && matches!(self.it.disk.look(&one.path), Ok(None))
                {
                    self.own_there.insert(one.id);
                    let place = (one, folder.parent, folder.name, folder.path);
                    self.own_moved.push(place);
                    continue;
                }
                if git.is_ok_and(|git| git.is_some()) {
                    self.problem(&folder.path, Why::Repository);
                    continue;
                }
                let listed = self.it.disk.list(&folder.path).unwrap_or_default();
                if super::put::only_leftovers(&listed) {
                    self.problem(&folder.path, Why::InTheWay);
                    continue;
                }
                let node = self.it.db.read(nodes::new_id)?;
                let new = (node.clone(), folder.parent, folder.name, folder.seen);
                self.folders.push(new);
                self.walk(&node, &folder.path)?;
            }
        }
    }

    /// Whether something has been the same for a moment. If not, says how long to
    /// wait.
    fn is_quiet(&self, path: &Path, seen: &Seen) -> std::result::Result<(), Duration> {
        if broken!("does not wait until a file is quiet") {
            return Ok(());
        }
        let now = self.it.clock.running();
        let mut tended = self.it.tended();
        let Some(one) = tended.get_mut(&self.root.id) else {
            return Ok(());
        };
        let known = one.quiet.entry(path.to_owned()).or_insert((*seen, now));
        if !known.0.untouched(seen) {
            *known = (*seen, now);
        }
        let since = now.saturating_sub(known.1);
        if since < QUIET {
            return Err(QUIET - since);
        }
        Ok(())
    }

    /// Says how much was seen and not read yet, and tells people if that is new.
    fn unread(&self, now: usize) {
        let mut tended = self.it.tended();
        let Some(one) = tended.get_mut(&self.root.id) else {
            return;
        };
        let before = std::mem::replace(&mut one.unread, now);
        drop(tended);
        if (before > 0) != (now > 0) {
            self.it.tell(crate::Heard::Folder(self.root.id));
        }
    }

    fn take_in(mut self) -> Result<Looked> {
        // Reading takes a while, and until then nobody else knows of any of this.
        let is_file = |row: &Row| !row.is_folder;
        let written = |one: &&(Row, NodeId, String, PathBuf, Seen)| {
            is_file(&one.0) && !one.0.seen.is_some_and(|was| was.same_contents(&one.4))
        };
        let all = self.changed.len() + self.fresh.len() + self.moved.iter().filter(written).count();
        if !broken!("says that all is well while it has not read everything") {
            self.unread(all);
        }
        // What waits for another look.
        let waits = std::cell::Cell::new(0);
        let mut found = Found::default();
        let mut wait: Option<Duration> = None;
        let (mut files, mut bytes) = (0, 0);
        let mut more = false;
        let mut read = |look: &mut Self, path: &Path, seen: &Seen| -> Result<Option<_>> {
            if let Err(left) = look.is_quiet(path, seen) {
                wait = Some(wait.map_or(left, |wait| wait.min(left)));
                waits.set(waits.get() + 1);
                return Ok(None);
            }
            if files >= FILES || bytes >= BYTES {
                more = true;
                waits.set(waits.get() + 1);
                return Ok(None);
            }
            match look.it.capture(path, seen) {
                Ok(done) => {
                    files += 1;
                    bytes += done.1;
                    if let Some(one) = look.it.tended().get_mut(&look.root.id) {
                        one.quiet.remove(path);
                    }
                    Ok(Some(done))
                }
                Err(Error::Busy { .. }) => {
                    wait = Some(wait.map_or(QUIET, |wait| wait.min(QUIET)));
                    waits.set(waits.get() + 1);
                    Ok(None)
                }
                Err(Error::Full) => Err(Error::Full),
                Err(Error::Disk { why, .. }) => {
                    look.problem(path, Why::Disk(why));
                    Ok(None)
                }
                Err(e) => Err(e),
            }
        };
        // Until what we read is written down, nobody may clear it.
        let storing = self.it.storing.read();
        for (row, path, seen) in std::mem::take(&mut self.changed) {
            if let Some((hash, size, aside)) = read(&mut self, &path, &seen)? {
                found.changed.push((row, seen, hash, size, aside));
            }
        }
        for (row, parent, name, path, seen) in std::mem::take(&mut self.moved) {
            let same = row.is_folder || row.seen.is_some_and(|was| was.same_contents(&seen));
            let contents = match same {
                true => None,
                false => match read(&mut self, &path, &seen)? {
                    Some(contents) => Some(contents),
                    // It moved and is being written. The move alone is fine.
                    None => {
                        let was = row.seen;
                        found.moved.push((row, parent, name, was, None));
                        continue;
                    }
                },
            };
            found.moved.push((row, parent, name, Some(seen), contents));
        }
        #[cfg(test)]
        if !found.changed.is_empty() || !found.moved.is_empty() || !self.fresh.is_empty() {
            let fresh: Vec<_> = self.fresh.iter().map(|f| &f.path).collect();
            let what = (&found.changed, &found.moved, fresh, &self.gone);
            crate::tests::faults::trace(&"found", &what);
        }
        let mut unread = false;
        for fresh in std::mem::take(&mut self.fresh) {
            match read(&mut self, &fresh.path, &fresh.seen)? {
                Some((hash, size, aside)) => {
                    let Fresh {
                        parent, name, seen, ..
                    } = fresh;
                    found.files.push((parent, name, seen, hash, size, aside));
                }
                None => unread = true,
            }
        }
        // `read` holds on to these.
        let (wait, more) = (wait, more);
        found.folders = std::mem::take(&mut self.folders);
        found.made_again = std::mem::take(&mut self.made_again);
        found.problems = std::mem::take(&mut self.problems);
        found.own_moved = std::mem::take(&mut self.own_moved);
        found.whole = !more;

        let gone: Vec<Row> = std::mem::take(&mut self.gone)
            .into_iter()
            .filter(|row| !self.matched.contains(&row.node))
            .collect();
        // A new file may be what a missing one has become.
        let gone = found.match_by_contents(gone);
        // A new file that is never quiet, such as a log, does not hold this up for
        // ever.
        let after = if unread { QUIET * 10 } else { QUIET };
        let soon = match more {
            true => None,
            false => self.is_gone(gone, after, &mut found)?,
        };
        if let Some((gone, of)) = found.asks {
            return Ok(Looked::Asks { gone, of });
        }
        let soon = match more {
            true => soon,
            false => soon.into_iter().chain(self.own_is_gone(&mut found)?).min(),
        };
        let went = !found.gone.is_empty();
        self.it.take_in(self.root, found)?;
        drop(storing);
        // Not before the rest is written down, so that it is counted there or here.
        if !broken!("says that all is well while it has not read everything") {
            self.unread(waits.get());
        }
        if let Some(one) = self.it.tended().get_mut(&self.root.id) {
            one.looked = true;
        }
        if went && let Some(one) = self.it.tended().get_mut(&self.root.id) {
            // The answer was about this, and not about the next time.
            one.may_go = false;
        }
        passed!("what was found on the disk was written down");
        Ok(match (more, wait.into_iter().chain(soon).min()) {
            (true, _) => Looked::Soon(Duration::ZERO),
            (false, Some(wait)) => Looked::Soon(wait),
            (false, None) => Looked::Done,
        })
    }

    /// The same for what something else looks after. Only what was there once.
    fn own_is_gone(&self, found: &mut Found) -> Result<Option<Duration>> {
        let now = self.it.clock.running();
        let mut soon = None;
        let mut tended = self.it.tended();
        let Some(one) = tended.get_mut(&self.root.id) else {
            return Ok(None);
        };
        for own in &self.own {
            let there = self.own_there.contains(&own.id) || own.file.is_none();
            if there || !matches!(self.it.disk.look(&own.path), Ok(None)) {
                one.own_gone.remove(&own.id);
                continue;
            }
            let away = now.saturating_sub(*one.own_gone.entry(own.id).or_insert(now));
            if away >= QUIET {
                found.own_gone.push(own.id);
            } else {
                let left = QUIET - away;
                soon = Some(soon.map_or(left, |soon: Duration| soon.min(left)));
            }
        }
        Ok(soon)
    }

    /// Decides what is really gone. Something can be missing for a moment while a
    /// program saves, so it has to stay away for a while.
    fn is_gone(
        &self,
        gone: Vec<Row>,
        after: Duration,
        found: &mut Found,
    ) -> Result<Option<Duration>> {
        let now = self.it.clock.running();
        let mut soon = None;
        let mut sure = Vec::new();
        {
            let mut tended = self.it.tended();
            let Some(one) = tended.get_mut(&self.root.id) else {
                return Ok(None);
            };
            let missing: BTreeSet<&NodeId> = gone.iter().map(|row| &row.node).collect();
            one.gone.retain(|node, _| missing.contains(node));
            for row in &gone {
                let since = *one.gone.entry(row.node.clone()).or_insert(now);
                let away = now.saturating_sub(since);
                if away >= after {
                    sure.push(row.clone());
                } else {
                    let left = after - away;
                    soon = Some(soon.map_or(left, |soon: Duration| soon.min(left)));
                }
            }
        }
        if sure.is_empty() {
            return Ok(soon);
        }
        // How much that is altogether.
        let count = self.it.db.read(|c| {
            let mut left = sure.clone();
            let mut count = 0;
            while let Some(row) = left.pop() {
                if row.is_folder {
                    let inside = rows_in(c, self.root.id, &row.node)?.into_iter();
                    left.extend(inside.filter(|row| !self.matched.contains(&row.node)));
                } else {
                    count += 1;
                }
            }
            Ok(count)
        })?;
        let of = count + self.files;
        let may_go = self
            .it
            .tended()
            .get(&self.root.id)
            .is_some_and(|one| one.may_go);
        let much = count >= FEW && count * 2 >= of;
        if much && !may_go && !broken!("throws away half of a folder without asking") {
            found.asks = Some((count, of));
            return Ok(None);
        }
        found.gone = sure;
        Ok(soon)
    }
}
