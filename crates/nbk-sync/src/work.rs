//! Asking the server: what happened, what there is, and what is in it.

use crate::about::Out;
use crate::cache::{self, PART, is_hash};
use crate::clash;
use crate::db::{Tx, all, id, one, run};
use crate::device::Inner;
use crate::hear::{self, From};
use crate::nodes::{self, Keep, done, find, todo};
use crate::older;
use crate::records;
use crate::server::ask;
use crate::status::Way;
use crate::waiting::{Wait, What};
use crate::{Error, Result, about, query};
use nbk_core::{ChangedRecord, Entry, NodeId, Rev, Target, op};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How many of something to ask for at once.
const PAGE: usize = 500;

impl Inner {
    /// Hears everything that happened on the server since the last time.
    pub fn catch_up(&self) -> Result<()> {
        let server = &*self.server;
        if !self.live().sure {
            self.who_is_it()?;
        }
        let Some(mut after) = self.db.read(about::last)? else {
            return self.first_time();
        };
        loop {
            let limit = Some(PAGE);
            let (tick, known) = self
                .db
                .read(|c| Ok((about::tick(c)?, about::started(c)?)))?;
            let changes = op::Changes {
                after: Some(after),
                seen: self.db.read(about::mark)?.filter(|mark| !mark.is_empty()),
                limit,
            };
            let page = ask(server, changes, None)?;
            if page.restored && !broken!("does not notice that the server was put back") {
                let forgot = self.forgot_who_lost_access()?;
                self.note(|tx| {
                    older::start_over(tx, true, forgot)?;
                    about::set_started(tx, &page.started)?;
                    // Nobody tells us what happened up to here since it was put back.
                    if !broken!("takes it that nobody lost access since") {
                        about::set_closed(tx, page.last, &page.mark)?;
                    }
                    about::set_past(tx, page.last, &page.mark)
                })?;
                passed!("everything is from before");
                return Ok(());
            }
            let here = self.here();
            if broken!("goes on from a place it has not reached") {
                self.note(|tx| about::set_last(tx, page.last, &page.mark))?;
                passed!("some news was written down as read");
            }
            self.note(|tx| {
                if known.is_some_and(|known| known != page.started)
                    && !broken!("does not doubt what it heard a moment ago")
                {
                    // It knows everything that it told us about access.
                    older::start_over(tx, false, false)?;
                }
                about::set_started(tx, &page.started)?;
                if !page.more {
                    about::set_sure(tx, tick)?;
                }
                let there: HashSet<_> = page.entries.iter().map(|e| e.r#ref.clone()).collect();
                for entry in page.entries {
                    nodes::may_have_filled(tx, &entry)?;
                    if hear::follows(tx, &entry)? {
                        hear::tell(tx, &here, entry, From::Others)?;
                    }
                }
                for item in page.items {
                    let node = nbk_core::Ref::from(item.r#ref.node);
                    if !there.contains(&node) && find(tx, &node.node)?.is_some() {
                        todo(tx, "check", &node.node)?;
                    }
                }
                if page.access && !broken!("does not notice that access was taken") {
                    about::set_again(tx, true)?;
                }
                // Without a mark it was a server that does not say so yet.
                let known = about::closed(tx)?.is_some_and(|(_, mark)| !mark.is_empty());
                if page.lost_access || !known {
                    // If it is not known yet, somebody may have until now.
                    about::set_closed(tx, page.last, &page.mark)?;
                }
                if !page.more {
                    older::is_over(tx)?;
                }
                hear::sweep(tx)?;
                about::set_last(tx, page.last, &page.mark)
            })?;
            passed!("some news was taken in");
            after = page.last;
            if !page.more {
                break;
            }
        }
        self.unstick()
    }

    /// The server was put back. Whether that was from before the last time that
    /// somebody may have lost access to something here.
    fn forgot_who_lost_access(&self) -> Result<bool> {
        let closed = self.db.read(about::closed)?;
        let Some((number, mark)) = closed.filter(|(_, mark)| !mark.is_empty()) else {
            return Ok(true);
        };
        let changes = op::Changes {
            after: Some(number),
            seen: Some(mark),
            limit: Some(1),
        };
        Ok(ask(&*self.server, changes, None)?.restored)
    }

    /// Makes sure that the server takes us for the person whose things are here.
    fn who_is_it(&self) -> Result<()> {
        let me = ask(&*self.server, op::GetMe {}, None)?;
        let before = self.db.read(about::me)?;
        let other = before.is_some_and(|before| before.user.id != me.user.id);
        if other && !broken!("shows somebody what is not theirs") {
            return Err(Error::SomebodyElse);
        }
        self.note(|tx| {
            about::set_me(tx, &me)?;
            about::set_out(tx, Out::No)
        })?;
        let mut live = self.live();
        live.sure = true;
        let was_out = std::mem::take(&mut live.out);
        drop(live);
        if was_out != Out::No {
            self.tell(crate::Heard::SignedOut(false));
        }
        Ok(())
    }

    /// Now and then, what the server did not take is tried again.
    fn unstick(&self) -> Result<()> {
        let now = self.clock.running();
        {
            let mut live = self.live();
            if now < live.unstick_at {
                return Ok(());
            }
            live.unstick_at = now + Duration::from_secs(15 * 60);
        }
        self.note(|tx| {
            run(tx, "UPDATE waiting SET stuck = NULL", &[])?;
            Ok(())
        })
    }

    /// Nothing is known yet. Finds out who we are and where to begin.
    fn first_time(&self) -> Result<()> {
        let server = &*self.server;
        // First of all where the list ends now, so that nothing falls between it
        // and what we look at next.
        let changes = op::Changes {
            after: None,
            seen: None,
            limit: None,
        };
        let now = ask(server, changes, None)?;
        let me = ask(server, op::GetMe {}, None)?;
        let kinds = ask(server, op::Kinds {}, None)?;
        // We were cut off for a while, and it was put back meanwhile.
        let was_here = self.db.read(about::closed)?.is_some();
        let forgot = was_here
            && !broken!("forgets who lost access when it is cut off")
            && self.forgot_who_lost_access()?;
        self.note(|tx| {
            if forgot {
                about::set_held(tx, true)?;
                run(tx, "UPDATE waiting SET before = 1", &[])?;
            }
            about::set_me(tx, &me)?;
            about::set_kinds(tx, &kinds)?;
            about::set_started(tx, &now.started)?;
            about::set_closed(tx, now.last, &now.mark)?;
            about::set_last(tx, now.last, &now.mark)
        })
    }

    /// What we can open may have changed, and nobody can say what we lost. So
    /// looks again at everything that is known here.
    pub fn look_again(&self) -> Result<()> {
        let server = &*self.server;
        let me = ask(server, op::GetMe {}, None)?;
        self.note(|tx| {
            about::set_me(tx, &me)?;
            // Everything in a folder is seen by looking at the folder. The rest is
            // looked at one by one.
            let sql = "INSERT OR IGNORE INTO todo (what, node)
                       SELECT 'look', id FROM nodes WHERE told IS NOT NULL AND listed = 1";
            run(tx, sql, &[])?;
            let sql = "INSERT OR IGNORE INTO todo (what, node)
                       SELECT 'check', id FROM nodes WHERE told IS NOT NULL
                       AND NOT EXISTS (SELECT 1 FROM nodes AS folder
                         WHERE folder.id = nodes.told_parent AND folder.listed = 1
                           AND folder.told IS NOT NULL)";
            run(tx, sql, &[])?;
            run(tx, "UPDATE waiting SET stuck = NULL", &[])?;
            about::set_again(tx, false)
        })
    }

    /// Asks what a node is now. If we cannot open it any more, or it is gone, the
    /// device lets go of it.
    pub fn check(&self, node: &NodeId) -> Result<Option<Entry>> {
        let get = op::Get {
            r#ref: Target::from(node.clone()),
        };
        let found = ask(&*self.server, get, None);
        if matches!(&found, Err(Error::Server(nbk_core::Error::NotFound { .. })))
            && let Some(known) = self.db.read(|c| find(c, node))?
            && known.told.is_some()
            && !known.before
        {
            // Perhaps the server was put back, and this is the only copy.
            self.catch_up()?;
        }
        let here = self.here();
        self.note(|tx| {
            done(tx, "check", node)?;
            match found {
                Ok(entry) => {
                    hear::tell(tx, &here, entry.clone(), From::Others)?;
                    Ok(Some(entry))
                }
                Err(e) if is_closed(&e) => {
                    let old = find(tx, node)?;
                    let only_a_name = old.as_ref().is_some_and(nodes::Node::is_closed);
                    let gone = matches!(e, Error::Server(nbk_core::Error::NotFound { .. }));
                    if gone && old.as_ref().is_some_and(|node| node.told.is_none()) {
                        // It was never there, and still waits to be made.
                        return Ok(None);
                    }
                    if gone && old.as_ref().is_some_and(|node| node.before) {
                        older::make_again(tx, &here, node)?;
                        return Ok(None);
                    }
                    if only_a_name && !gone {
                        return Ok(None);
                    }
                    if !gone {
                        clash::spare_closed(tx, &here, node)?;
                    }
                    if gone && older::has_records(tx, node)? {
                        older::keep_records(tx, &here, node)?;
                    }
                    clash::let_go(tx, &here, node)?;
                    // Its name may still be there to see.
                    if let Some(parent) = old.as_ref().and_then(|node| node.told_parent())
                        && !gone
                        && find(tx, parent)?.is_some_and(|folder| folder.listed)
                    {
                        todo(tx, "look", parent)?;
                    }
                    Ok(None)
                }
                Err(e) => Err(e),
            }
        })
    }

    /// Everything in a folder, from the server.
    pub fn list(&self, folder: &NodeId) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut after = None;
        loop {
            let list = op::List {
                r#ref: Target::from(folder.clone()),
                after,
                limit: Some(PAGE),
            };
            let page = ask(&*self.server, list, None)?;
            out.extend(page.items);
            after = page.next;
            if after.is_none() {
                return Ok(out);
            }
        }
    }

    /// Looks at everything in a folder.
    pub fn look(&self, folder: &NodeId) -> Result<()> {
        let listed = match self.list(folder) {
            Ok(listed) => listed,
            Err(e) if is_closed(&e) => {
                self.note(|tx| instead(tx, "look", folder))?;
                return self.check(folder).map(|_| ());
            }
            Err(e) => return Err(e),
        };
        let here = self.here();
        self.note(|tx| {
            done(tx, "look", folder)?;
            let Some(node) = find(tx, folder)? else {
                return Ok(());
            };
            // Whoever threw a folder away never saw what we only find in it now. So that
            // is news even if nobody ever opened the folder here, and stays.
            let thrown_away = !nodes::is_live(tx, folder)?
                && !broken!("throws away what it does not know any more");
            let from = match node.listed || thrown_away {
                true => From::Others,
                false => From::FirstLook,
            };
            let there: HashSet<_> = listed.iter().map(|e| e.r#ref.node.clone()).collect();
            for mut entry in listed {
                if entry.level.is_none() {
                    // The server does not say where it is, but we know.
                    let folder = nbk_core::Crumb {
                        r#ref: folder.clone().into(),
                        name: node.name.clone(),
                    };
                    entry.above = vec![folder];
                }
                hear::tell(tx, &here, entry, from)?;
            }
            // Something that was here is somewhere else, gone or closed.
            for child in nodes::told_children(tx, folder)? {
                if there.contains(&child) {
                    continue;
                }
                match find(tx, &child)?.is_some_and(|node| node.is_closed()) {
                    true => nodes::forget(tx, &child)?,
                    false => todo(tx, "check", &child)?,
                }
            }
            if let Some(mut node) = find(tx, folder)? {
                node.listed = true;
                node.store(tx)?;
                nodes::settle(tx, folder)?;
            }
            Ok(())
        })
    }

    /// Learns the kind of a node in which people define the fields.
    pub fn learn_kind(&self, node: &NodeId) -> Result<()> {
        let describe = op::Describe {
            r#ref: Target::from(node.clone()),
        };
        let kind = match ask(&*self.server, describe, None) {
            Ok(it) => it.kind,
            Err(e) if is_closed(&e) => None,
            Err(e) => return Err(e),
        };
        self.note(|tx| {
            done(tx, "kind", node)?;
            let Some(kind) = kind else { return Ok(()) };
            let sql = "INSERT OR REPLACE INTO kinds (node, kind) VALUES (?1, ?2)";
            run(tx, sql, &[&node.as_str(), &serde_json::to_string(&kind)?])?;
            query::make_fast(tx, &kind)
        })
    }

    /// Gets the records that changed since the last time, or all of them.
    pub fn fetch_records(&self, node: &NodeId) -> Result<()> {
        loop {
            let Some(it) = self.db.read(|c| find(c, node))? else {
                return self.note(|tx| done(tx, "records", node));
            };
            let changes = op::RecordChanges {
                r#ref: Target::from(node.clone()),
                after: it.have.unwrap_or(0),
                limit: Some(PAGE),
            };
            let page = match ask(&*self.server, changes, None) {
                Ok(page) => page,
                Err(e) if is_closed(&e) => {
                    self.note(|tx| instead(tx, "records", node))?;
                    return self.check(node).map(|_| ());
                }
                // This kind keeps none, whatever we thought.
                Err(Error::Server(nbk_core::Error::Unsupported { .. })) => {
                    return self.note(|tx| {
                        done(tx, "records", node)?;
                        older::no_records(tx, node)
                    });
                }
                Err(e) => return Err(e),
            };
            let more = page.more;
            self.note(|tx| {
                if it.have.is_none() {
                    todo_kind(tx, node)?;
                }
                records::hear(tx, node, page)
            })?;
            passed!("some records were taken in");
            if !more {
                return Ok(());
            }
        }
    }

    /// Compares the records a node had before the server was put back with the ones
    /// it has now. The server says which ones were removed since, so that nobody
    /// brings those back.
    pub fn compare_records(&self, node: &NodeId) -> Result<()> {
        let is_whole = |c: &rusqlite::Connection| Ok(find(c, node)?.is_some_and(|n| n.whole));
        if !self.db.read(is_whole)? {
            return self.note(|tx| {
                done(tx, "compare", node)?;
                todo(tx, "records", node)
            });
        }
        // From the first revision on, because from 0 it only says what is there.
        let since = match self.touched_since(node, 1) {
            Ok((items, _)) => items,
            Err(e) if is_closed(&e) => {
                self.note(|tx| instead(tx, "compare", node))?;
                return self.check(node).map(|_| ());
            }
            Err(e) => return Err(e),
        };
        let removed = since.into_iter().filter(|item| item.record.is_none());
        let removed = removed.map(|item| (item.kind, item.id)).collect();
        let here = self.here();
        self.note(|tx| older::compare(tx, &here, node, &removed))?;
        passed!("records were compared");
        Ok(())
    }

    /// Every record that was changed or removed after a revision, and the newest one.
    fn touched_since(&self, node: &NodeId, mut after: Rev) -> Result<(Vec<ChangedRecord>, Rev)> {
        let mut out = Vec::new();
        loop {
            let changes = op::RecordChanges {
                r#ref: Target::from(node.clone()),
                after,
                limit: Some(PAGE),
            };
            let page = ask(&*self.server, changes, None)?;
            out.extend(page.items);
            after = page.rev;
            if !page.more {
                return Ok((out, after));
            }
        }
    }

    /// Whether everything in a change that puts records back in is still missing.
    /// What somebody touched since we compared them is taken out of it.
    pub fn still_missing(&self, wait: &Wait, node: &NodeId) -> Result<bool> {
        let What::Merge { base, again, .. } = &wait.what else {
            return Ok(true);
        };
        if !again || broken!("puts records back over what is newer") {
            return Ok(true);
        }
        let since = self
            .touched_since(node, *base)
            .and_then(|(mut items, rev)| {
                if *base == 0 {
                    // From 0 it only says what is there, and not what was removed.
                    items.extend(self.touched_since(node, 1)?.0);
                }
                Ok((items, rev))
            });
        let (items, rev) = match since {
            Ok(since) => since,
            Err(e) if is_closed(&e) => {
                self.check(node)?;
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        let touched = items.into_iter().map(|item| (item.kind, item.id));
        let touched = touched.collect();
        let here = self.here();
        let all_go = self.note(|tx| older::drop_touched(tx, &here, wait, &touched, rev))?;
        passed!("what goes back in was looked at once more");
        Ok(all_go)
    }

    /// Gets the contents of a node. Goes on where the last try ended.
    pub fn fetch(&self, node: &NodeId) -> Result<()> {
        let nothing = || self.note(|tx| done(tx, "fetch", node));
        let Some(it) = self.db.read(|c| find(c, node))? else {
            return nothing();
        };
        let Some(told) = it.told.as_ref().filter(|_| it.keep > Keep::Online) else {
            return nothing();
        };
        let Some(hash) = told.hash.clone().filter(|hash| is_hash(hash)) else {
            return nothing();
        };
        // In a real folder is as good as here.
        if self.held(&hash)?.is_some() || self.find_contents(&hash)?.is_some() {
            return nothing();
        }
        let size = told.bytes.unwrap_or_default();
        let mark = nodes::mark_of(told).cloned();
        let storing = self.storing.read();
        let arrived = match self.cache.has(&hash) {
            true => Some(hash.clone()),
            false => self.download(node, &it.name, &hash, mark.as_deref(), size)?,
        };
        let Some(hash) = arrived else {
            // It is something else by now. Looking may ask for that at once.
            self.note(|tx| instead(tx, "fetch", node))?;
            return self.check(node).map(|_| ());
        };
        passed!("contents arrived");
        self.note(|tx| {
            if let Some(mark) = &mark {
                nodes::is_behind(tx, node, mark, &hash)?;
            }
            self.keep_contents(tx, &hash, size)?;
            tx.touch(node);
            done(tx, "fetch", node)
        })?;
        drop(storing);
        self.make_room()
    }

    /// Brings contents to this device, and gives their hash. `None` if the node has
    /// others now. With a mark, the server does not know the hash, and there is
    /// nothing to compare it with the first time.
    fn download(
        &self,
        node: &NodeId,
        name: &str,
        hash: &str,
        mark: Option<&str>,
        size: u64,
    ) -> Result<Option<String>> {
        let called = mark.unwrap_or(hash);
        let path = self.cache.coming(called);
        let about = |e: std::io::Error| Error::io(&path, &e);
        let mut file = File::options()
            .read(true)
            .append(true)
            .create(true)
            .open(&path)
            .map_err(about)?;
        let mut have = file.metadata().map_err(about)?.len();
        if have > size {
            file.set_len(0).map_err(about)?;
            have = 0;
        }
        // What is here already goes into the hash first.
        let mut hasher = Sha256::new();
        let mut part = vec![0; PART];
        let mut left = have;
        while left > 0 {
            let most = part.len().min(left as usize);
            let read = file.read(&mut part[..most]).map_err(about)?;
            hasher.update(&part[..read]);
            left -= read as u64;
            if read == 0 {
                return Err(Error::Busy { file: name.into() });
            }
        }
        let moving = self
            .moving(name, Way::Down, size, have)
            .of(Some(node), None);
        // Held until all of it is here, so that others can wait for this computer.
        let mut near = None;
        if have < size && mark.is_none() {
            let (id, bytes) = (hash.to_owned(), size);
            near = self.server.near(node, &nbk_driver::Blob { id, bytes });
        }
        if let Some(near) = &mut near {
            let to = (&mut file, &*path);
            have = self.take_near(&mut **near, name, to, &mut hasher, (have, size), &moving)?;
        }
        if have < size || size == 0 {
            let read = op::Read {
                r#ref: Target::from(node.clone()),
                rev: None,
                blob: None,
                r#as: None,
                from: (have > 0).then_some(have),
                to: None,
            };
            let (contents, mut bytes) = match self.server.open(read) {
                Ok(open) => open,
                Err(e) if is_closed(&Error::Server(e.clone())) => return Ok(None),
                Err(nbk_core::Error::Conflict { .. }) => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            if contents.blob.is_none_or(|blob| blob.id != called) {
                return Ok(None);
            }
            loop {
                let read = match bytes.read(&mut part) {
                    Ok(0) => break,
                    Ok(read) => read,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    // The connection ended. What arrived stays for the next time.
                    Err(_) => {
                        let what = "the server".to_owned();
                        return Err(nbk_core::Error::Unavailable { what }.into());
                    }
                };
                file.write_all(&part[..read]).map_err(about)?;
                hasher.update(&part[..read]);
                have += read as u64;
                moving.at(have);
                passed!("some contents arrived");
                if self.live().stop {
                    return Err(Error::Busy { file: name.into() });
                }
            }
        }
        let found = cache::text(&hasher.finalize());
        let whole = have == size && (found == hash || mark == Some(hash));
        if !whole && !broken!("takes half of the contents for all of them") {
            if have < size {
                let what = "the server".to_owned();
                return Err(nbk_core::Error::Unavailable { what }.into());
            }
            // Not what it should be, so the next try starts over.
            drop(file);
            cache::remove(&path)?;
            return Err(Error::Damaged { file: name.into() });
        }
        cache::write_out(&file, &path)?;
        drop(file);
        self.cache.keep(&path, &found)?;
        Ok(Some(found))
    }
}

/// Asks for the kind of a node, if its fields are not the same everywhere.
fn todo_kind(tx: &crate::db::Tx<'_>, id: &NodeId) -> Result<()> {
    let Some(node) = find(tx, id)? else {
        return Ok(());
    };
    let kind = about::kind(tx, &node.kind)?;
    if kind.is_none_or(|kind| kind.defined_by.is_some()) {
        todo(tx, "kind", id)?;
    }
    Ok(())
}

/// Crosses something off the list, because the node itself has to be looked at
/// first. That is on the list then, in case we are cut off before it is done.
fn instead(tx: &Tx<'_>, what: &str, node: &NodeId) -> Result<()> {
    done(tx, what, node)?;
    todo(tx, "check", node)
}

/// Whether an error means that we cannot open something, or that it is gone.
pub(crate) fn is_closed(e: &Error) -> bool {
    use nbk_core::Error as Server;
    matches!(
        e,
        Error::Server(Server::NotFound { .. } | Server::NoAccess { .. })
    )
}

impl Inner {
    /// Makes room, by clearing what was opened and not used for the longest time.
    /// Never what is always synced, and never what the server does not have.
    pub fn make_room(&self) -> Result<()> {
        self.settings
            .room
            .map_or(Ok(()), |room| self.make_room_to(room))
    }

    #[cfg(test)]
    pub fn make_room_for_test(&self, room: u64) -> Result<()> {
        self.make_room_to(room)
    }

    fn make_room_to(&self, room: u64) -> Result<()> {
        let sql = "SELECT total(bytes) FROM contents";
        let total = self
            .db
            .read(|c| one(c, sql, &[], |r| Ok(r.get::<_, f64>(0)?)))?;
        if total.unwrap_or_default() <= room as f64 {
            return Ok(());
        }
        // Somebody is storing something right now, perhaps the very same. There is
        // always a next time.
        let Ok(_alone) = self.storing.try_write() else {
            return Ok(());
        };
        let cleared = self.note(|tx| {
            let sql = "SELECT hash, bytes FROM contents";
            let held = all(tx, sql, &[], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
            })?;
            let needed = self.needed(tx)?;
            let mut may_go: std::collections::HashMap<String, u64> = held
                .into_iter()
                .filter(|(hash, _)| !needed.contains(hash))
                .collect();
            let mut total: u64 = may_go.values().sum();
            let mut cleared = Vec::new();
            if total <= room {
                return Ok(cleared);
            }
            // The oldest first. Contents without a node are of no use.
            let sql = "SELECT id FROM nodes WHERE keep = 1 AND hash IS NOT NULL
                       ORDER BY used DESC";
            let opened = all(tx, sql, &[], |r| id(r, 0))?;
            let mut in_use: Vec<(NodeId, String)> = Vec::new();
            for id in opened {
                let hash = find(tx, &id)?.and_then(|node| node.hash);
                in_use.extend(hash.map(|hash| (id, hash)));
            }
            let with_node: HashSet<_> = in_use.iter().map(|(_, hash)| hash.clone()).collect();
            for (hash, bytes) in &may_go {
                if !with_node.contains(hash) {
                    total -= bytes;
                    cleared.push(hash.clone());
                }
            }
            while total > room {
                let Some((id, hash)) = in_use.pop() else {
                    break;
                };
                if let Some(mut node) = find(tx, &id)? {
                    node.used = 0;
                    node.keep = Keep::Online;
                    node.store(tx)?;
                    done(tx, "fetch", &id)?;
                }
                let still = in_use.iter().any(|(_, other)| *other == hash);
                if !still && let Some(bytes) = may_go.remove(&hash) {
                    total -= bytes;
                    cleared.push(hash);
                }
            }
            for hash in &cleared {
                run(tx, "DELETE FROM contents WHERE hash = ?1", &[hash])?;
            }
            Ok(cleared)
        })?;
        for hash in cleared {
            self.cache.remove(&hash)?;
        }
        Ok(())
    }

    /// The hashes of contents that may not be cleared.
    fn needed(&self, conn: &rusqlite::Connection) -> Result<HashSet<String>> {
        // The others are from before the server was put back, see `older`: what is seen
        // here, and what it had then.
        let sql = "SELECT hash FROM nodes
                   WHERE (keep = 2 OR before = 1) AND hash IS NOT NULL
                   UNION SELECT json_extract(told, '$.hash') FROM nodes
                   WHERE before = 1 AND json_extract(told, '$.hash') IS NOT NULL";
        let mut out = self.only_here(conn)?;
        out.extend(all(conn, sql, &[], |r| Ok(r.get::<_, String>(0)?))?);
        Ok(out)
    }

    /// The hashes of contents that may be nowhere else: they wait to go out, an app
    /// gave them to us a moment ago, or a note is all that is left of them.
    pub(crate) fn only_here(&self, conn: &rusqlite::Connection) -> Result<HashSet<String>> {
        let mut out = HashSet::new();
        if !broken!("clears what the server does not have") {
            for wait in crate::waiting::everything(conn)? {
                out.extend(wait.mentions());
            }
            let sql = "SELECT hash FROM handed";
            out.extend(all(conn, sql, &[], |r| Ok(r.get::<_, String>(0)?))?);
        }
        for (_, note) in crate::notes::list(conn)? {
            match note {
                crate::Note::Kept { hash, .. } => {
                    out.insert(hash);
                }
                crate::Note::Refused { was, .. } => {
                    let mut found = Vec::new();
                    crate::waiting::hashes(&was, &mut found);
                    out.extend(found);
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// After somebody cut this device off, removes every copy of what the server has.
    /// What was never sent stays, with the names of what it is about, and goes out if
    /// the same person is let in again.
    pub fn forget_if_cut_off(&self) -> Result<()> {
        if self.live().out != Out::Cut || broken!("keeps its copies after it was cut off") {
            return Ok(());
        }
        if self.is_at_own() {
            // They hear that it is over and come to an end, and then this is asked again.
            return Ok(());
        }
        self.leave_folders()?;
        // Whoever is in the middle of storing something ends first.
        let _alone = self.storing.write();
        let gone = self.save(|tx| {
            // A folder that was thrown away stays. By the time we are back, nobody could
            // tell what others put in it meanwhile, and that would go with it.
            for wait in crate::waiting::everything(tx)? {
                let folder = match &wait.node {
                    Some(id) => find(tx, id)?.is_some_and(|node| node.holds),
                    None => false,
                };
                let blind = !broken!("throws away what it does not know any more");
                if folder && blind && matches!(wait.what, What::Trash { .. }) {
                    crate::waiting::remove(tx, wait.seq)?;
                }
            }
            let mut needed = HashSet::new();
            let waits = crate::waiting::everything(tx)?;
            for wait in &waits {
                for id in [&wait.node, &wait.into].into_iter().flatten() {
                    let way = nodes::way_up(tx, id)?;
                    needed.extend(way.into_iter().map(|node| node.id));
                }
            }
            for id in all(tx, "SELECT id FROM nodes", &[], |r| id(r, 0))? {
                if !needed.contains(&id) {
                    nodes::forget(tx, &id)?;
                }
            }
            // The rest is looked at from the start.
            for sql in [
                "UPDATE nodes SET listed = 0, have = NULL, whole = 0 WHERE told IS NOT NULL",
                // Nothing is kept until somebody says so again, and then everything in it
                // is looked at.
                match broken!("takes what is left for all there is") {
                    true => "UPDATE nodes SET chosen = 0",
                    false => "UPDATE nodes SET chosen = 0, keep = 0",
                },
                // The server may be another one by then, see `older`.
                match broken!("takes what is left for all there is") {
                    true => "UPDATE nodes SET before = 0",
                    false => {
                        "UPDATE nodes SET before = 1
                         WHERE told IS NULL OR json_extract(told, '$.level') IS NOT NULL"
                    }
                },
                "DELETE FROM records_before",
                "DELETE FROM records",
                "DELETE FROM kinds",
                "DELETE FROM todo",
            ] {
                run(tx, sql, &[])?;
            }
            for wait in &waits {
                if let (Some(node), What::Merge { changes, .. }) = (&wait.node, &wait.what) {
                    for change in changes {
                        records::rebase(tx, node, change)?;
                    }
                }
            }
            about::start_over(tx)?;
            let only_here = self.only_here(tx)?;
            let mut gone: Vec<String> =
                all(tx, "SELECT hash FROM contents", &[], |r| Ok(r.get(0)?))?;
            gone.retain(|hash| !only_here.contains(hash));
            for hash in &gone {
                run(tx, "DELETE FROM contents WHERE hash = ?1", &[hash])?;
            }
            Ok(gone)
        })?;
        passed!("a device that was cut off forgot everything");
        gone.iter().try_for_each(|hash| self.cache.remove(hash))?;
        for hash in self.cache.on_the_way()? {
            cache::remove(&self.cache.coming(&hash))?;
        }
        self.throw_out_strays()?;
        self.db.scrub()
    }

    /// Removes contents that nothing here mentions any more: of something that was
    /// taken from us, of old versions, and of files that nobody used.
    pub fn clear_useless(&self) -> Result<()> {
        let now = self.clock.running();
        let late = now >= self.live().clear_at;
        if !late && !self.db.dropped.load(Ordering::Acquire) {
            return Ok(());
        }
        // Whoever stores something does not let go before it is mentioned.
        let Ok(_alone) = self.storing.try_write() else {
            return Ok(());
        };
        self.db.dropped.store(false, Ordering::Release);
        self.live().clear_at = now + Duration::from_secs(10 * 60);
        let gone = self.note(|tx| {
            let needed = self.only_here(tx)?;
            // What nobody opened and nobody keeps is of no use either. Somebody may just
            // have switched "Always sync" off, because they need the room.
            let kept = match broken!("keeps what nobody wants here any more") {
                true => "",
                false => "AND keep > 0",
            };
            // Where a copy takes no room, it stays, because it is safer than a file
            // that anybody can change.
            let near = match cache::copies_are_free() {
                true => "AND hash NOT IN (SELECT hash FROM files WHERE hash IS NOT NULL)",
                false => "OR hash IN (SELECT hash FROM files WHERE parent IS NOT NULL)",
            };
            let sql = format!(
                "SELECT hash FROM contents WHERE hash NOT IN
                   (SELECT hash FROM nodes WHERE hash IS NOT NULL {kept}) {near}"
            );
            let mut gone: Vec<String> = all(tx, &sql, &[], |r| Ok(r.get(0)?))?;
            gone.retain(|hash| !needed.contains(hash));
            for hash in &gone {
                run(tx, "DELETE FROM contents WHERE hash = ?1", &[hash])?;
            }
            // And what never came all the way.
            for hash in self.cache.on_the_way()? {
                let sql = "SELECT 1 FROM nodes WHERE json_extract(told, '$.hash') = ?1";
                if one(tx, sql, &[&hash], |_| Ok(()))?.is_none() {
                    cache::remove(&self.cache.coming(&hash))?;
                }
            }
            Ok(gone)
        })?;
        passed!("contents were forgotten");
        gone.iter().try_for_each(|hash| self.cache.remove(hash))?;
        if late {
            // Copies that were made to look into a file and then not needed.
            self.throw_out_strays()?;
        }
        Ok(())
    }
}
