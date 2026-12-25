//! Folders that something else keeps in step, such as a repository, which is a
//! checkout and Git's business.
//!
//! The device decides where such a folder is, what it is called and when there is
//! something to do. It never looks into one, and never removes anything in it. All
//! of that is up to an [`OwnWay`].

use super::disk::Shape;
use super::names::{System, name_for_node, name_on_disk};
use super::{Away, FolderState, Root, Tended, path_of, root, roots, rows, rows_in, set_state};
use crate::about::Out;
use crate::db::{Tx, run};
use crate::device::{Device, Inner, Job};
use crate::nodes::{self, Node, find};
use crate::{Error, Result};
use nbk_core::{NodeId, free_name, name_key};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How often there is a step if nothing says that something happened.
pub(crate) const OFTEN: Duration = Duration::from_secs(60);

/// How many can be at it at once, so that somebody's files do not wait for a large
/// clone.
pub(crate) const AT_ONCE: usize = 2;

/// Keeps the folders of one kind of node in step, in its own way.
pub trait OwnWay: Send + Sync {
    /// The kind, such as `repository`.
    fn kind(&self) -> &str;

    /// Does whatever there is to do, and says how it stands. The folder may not exist
    /// yet, and can be another one than the last time, because it was moved.
    ///
    /// This is called when the node is different, when the connection is back and
    /// about once a minute, and never twice at once for one folder. It can take as
    /// long as it needs. Once `stop` is true, somebody wants to end the program, is
    /// signed out or wants the folder gone, and it should come back soon.
    ///
    /// What it gives to `say` is shown while it is at it.
    fn step(
        &self,
        node: &NodeId,
        folder: &Path,
        stop: &dyn Fn() -> bool,
        say: &dyn Fn(OwnState),
    ) -> nbk_core::Result<OwnState>;

    /// The folder should not be on this computer any more. Takes away what the server
    /// has for certain, and says how much is still there.
    fn leave(&self, node: &NodeId, folder: &Path) -> nbk_core::Result<usize>;
}

/// How a folder stands that has a way of its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnState {
    /// How much only this computer has.
    pub unsent: usize,
    /// How many bytes are done, and how many it will be, while something is moving.
    pub moving: Option<(u64, u64)>,
    /// What is wrong, for people.
    pub trouble: Option<String>,
    /// Whatever else an app should know. The device does not look at it.
    pub about: serde_json::Value,
}

/// Writes down that a node has a folder that something else looks after.
fn add(tx: &Tx<'_>, node: &Node, path: &Path, inside: i64) -> Result<i64> {
    let id = super::add_root(tx, &node.id, path, super::Connect::Made)?;
    let sql = "UPDATE folders SET own = ?2, inside = ?3 WHERE id = ?1";
    run(tx, sql, &[&id, &node.kind, &inside])?;
    Ok(id)
}

/// Everything in a connected folder that has a way of its own.
fn in_here(conn: &Connection, outer: &Root, kinds: &HashSet<String>) -> Result<Vec<Node>> {
    let mut folders = vec![outer.node.clone()];
    for row in rows(conn, outer.id)? {
        if row.is_folder && row.parent.is_some() {
            folders.push(row.node);
        }
    }
    let mut out = Vec::new();
    for folder in folders {
        for node in nodes::children(conn, &folder)? {
            let link = node.told.as_ref().is_some_and(|told| told.link.is_some());
            if kinds.contains(&node.kind) && !node.is_closed() && !link {
                out.push(node);
            }
        }
    }
    Ok(out)
}

/// The connected folder that a node belongs in: the closest one around it that is ours
/// to look after.
fn home(conn: &Connection, node: &NodeId) -> Result<Option<Root>> {
    let all = roots(conn)?;
    for above in nodes::way_up(conn, node)?.iter().skip(1) {
        let ours = |one: &&Root| {
            one.node == above.id && one.own.is_none() && !one.state.is_over() && !one.leaving
        };
        if let Some(found) = all.iter().find(ours) {
            // If that one is about to go, there is no place in it any more.
            let stays = !above.is_closed() && nodes::is_live(conn, &above.id)?;
            return Ok(stays.then(|| found.clone()));
        }
    }
    Ok(None)
}

/// The names in a folder on the disk that something new cannot have.
fn taken(
    conn: &Connection,
    outer: &Root,
    folder: &NodeId,
    path: &Path,
    but: Option<i64>,
) -> Result<HashSet<String>> {
    let rows = rows_in(conn, outer.id, folder)?.into_iter();
    let mut out: HashSet<String> = rows.map(|row| name_key(&row.name)).collect();
    for one in roots(conn)? {
        if one.path.parent() == Some(path)
            && Some(one.id) != but
            && let Some(name) = one.path.file_name()
        {
            out.insert(name_key(&name.to_string_lossy()));
        }
    }
    Ok(out)
}

/// The names in one folder on the disk that belong to something with a way of its own.
pub(crate) fn names_in(conn: &Connection, outer: &Root, path: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for one in roots(conn)? {
        if one.inside == Some(outer.id)
            && !one.state.is_over()
            && one.path.parent() == Some(path)
            && let Some(name) = one.path.file_name()
        {
            out.push(name_key(&name.to_string_lossy()));
        }
    }
    Ok(out)
}

/// Those that came with a connected folder, and are still looked after.
pub(crate) fn inside(conn: &Connection, outer: i64) -> Result<Vec<Root>> {
    let all = roots(conn)?.into_iter();
    Ok(all
        .filter(|one| one.inside == Some(outer) && !one.state.is_over())
        .collect())
}

impl Inner {
    /// Whether somebody is at one of these right now.
    pub(crate) fn is_at_own(&self) -> bool {
        let live = self.live();
        let tended = self.tended();
        let is_own = |job: &Job| match job {
            Job::Tend(id) => tended.get(id).is_some_and(|one| one.own.is_some()),
            _ => false,
        };
        live.busy.iter().any(is_own)
    }

    fn kinds(&self) -> HashSet<String> {
        let ways = crate::hold(&self.ways);
        ways.iter().map(|way| way.kind().to_owned()).collect()
    }

    pub(crate) fn way(&self, kind: &str) -> Option<Arc<dyn OwnWay>> {
        let ways = crate::hold(&self.ways);
        ways.iter().find(|way| way.kind() == kind).cloned()
    }

    /// What is new in a connected folder and has a way of its own gets its place
    /// there. What has one already, and should be somewhere else, is woken up.
    pub(crate) fn place_own(&self, outer: &Root) -> Result<()> {
        let kinds = self.kinds();
        if kinds.is_empty() {
            return Ok(());
        }
        let (nodes, all) = self
            .db
            .read(|c| Ok((in_here(c, outer, &kinds)?, roots(c)?)))?;
        for node in nodes {
            let Some(parent) = &node.parent else { continue };
            let Some(folder) = self.db.read(|c| path_of(c, outer, parent))? else {
                continue;
            };
            let known = all.iter().find(|one| one.node == node.id);
            match known {
                // It was closed to us or thrown away, and is back.
                Some(one) if one.state == FolderState::Lost && one.inside.is_some() => {
                    self.save(|tx| forget(tx, one.id))?;
                }
                Some(one) => {
                    if one.inside.is_some() && one.path.parent() != Some(&folder) {
                        self.wake(one.id);
                    }
                    continue;
                }
                None => {}
            }
            let Some(name) = self.free_place(outer, parent, &folder, &node.name, None)? else {
                continue;
            };
            let path = folder.join(name);
            let id = self.save(|tx| add(tx, &node, &path, outer.id))?;
            let new = Tended {
                put: true,
                own: Some(node.id.clone()),
                ..Tended::default()
            };
            self.tended().insert(id, new);
            self.tell(crate::Heard::Folder(id));
        }
        Ok(())
    }

    /// The name that something gets in a folder on the disk. `it` is there already, and
    /// moves.
    fn free_place(
        &self,
        outer: &Root,
        parent: &NodeId,
        folder: &Path,
        name: &str,
        it: Option<&Root>,
    ) -> Result<Option<String>> {
        let but = it.map(|it| it.id);
        let mut taken = self.db.read(|c| taken(c, outer, parent, folder, but))?;
        let Ok(listed) = self.disk.list(folder) else {
            // It is not there yet, or not any more.
            return Ok(None);
        };
        for (there, seen) in listed {
            let at = folder.join(&there);
            if it.is_some_and(|it| it.path == at) {
                continue;
            }
            // Perhaps it is this very thing, from an earlier time. Whoever looks after
            // it finds out, and touches nothing that is something else.
            let git = matches!(self.disk.look(&at.join(".git")), Ok(Some(_)));
            let empty = self.disk.list(&at).is_ok_and(|all| all.is_empty());
            if it.is_some() || seen.is != Shape::Folder || !git && !empty {
                taken.insert(name_key(&there.to_string_lossy()));
            }
        }
        let name = name_on_disk(name, System::THIS);
        Ok(Some(free_name(&name, |key| taken.contains(key))))
    }

    pub(crate) fn wake(&self, folder: i64) {
        if let Some(one) = self.tended().get_mut(&folder) {
            one.put = true;
        }
        self.ring();
    }

    /// One piece of work for a folder that something else looks after.
    pub(crate) fn tend_own(&self, it: &Root, kind: &str) -> Result<()> {
        let now = self.clock.running();
        if let Some(one) = self.tended().get_mut(&it.id) {
            one.look_at = now + OFTEN;
        }
        let again = |after: Duration| {
            if let Some(one) = self.tended().get_mut(&it.id) {
                one.look_at = now + after;
            }
        };
        let Some(way) = self.way(kind) else {
            // This program does not know how. Another one that does has been here.
            return Ok(());
        };
        let (node, outer, home) = self.db.read(|c| {
            let node = match find(c, &it.node)? {
                Some(node) if !node.is_closed() && nodes::is_live(c, &it.node)? => Some(node),
                _ => None,
            };
            let outer = it.inside.map(|id| root(c, id)).transpose()?.flatten();
            let home = match (&node, it.inside) {
                (Some(node), Some(_)) => home(c, &node.id)?,
                _ => None,
            };
            Ok((node, outer, home))
        })?;
        if let Some(outer) = &outer
            && let FolderState::Away(why) = &outer.state
        {
            // Its disk is not there, and so this is not either.
            again(self.settings.look_often);
            return self.set_folder(it, FolderState::Away(why.clone()));
        }
        let Some(node) = node else {
            // A folder that somebody had before stays, as with every other one.
            return self.leave_own(it, &*way, it.made, |_| FolderState::Lost);
        };
        if it.leaving || it.inside.is_some() && home.is_none() {
            let online = self.live().online;
            if self.is_there(&it.path)? {
                if !online {
                    // What was changed goes out first.
                    again(self.settings.look_often);
                    return Ok(());
                }
                self.step_own(it, &*way)?;
            }
            return self.leave_own(it, &*way, true, |kept| FolderState::PutAway { kept });
        }
        let it = match &home {
            Some(outer) => match self.own_place(it, &node, outer)? {
                Some(it) => it,
                None => {
                    again(Duration::from_secs(1));
                    return Ok(());
                }
            },
            None => it.clone(),
        };
        let there = self.look_at_own(&it.path)?;
        if there.is_none() && it.file.is_some() {
            // Somebody moved or removed it. Looking at the folder around it finds out
            // which. By itself, it waits for whoever knows.
            again(self.settings.look_often);
            if let Some(outer) = &home {
                self.wake(outer.id);
            }
            return self.set_folder(&it, FolderState::Away(Away::Missing));
        }
        self.step_own(&it, &*way)
    }

    fn is_there(&self, path: &Path) -> Result<bool> {
        Ok(self.look_at_own(path)?.is_some())
    }

    /// The number of a folder on the disk, if there is one.
    fn look_at_own(&self, path: &Path) -> Result<Option<u64>> {
        let seen = self.disk.look(path).map_err(|e| Error::io(path, &e))?;
        Ok(seen
            .filter(|seen| seen.is == Shape::Folder)
            .map(|seen| seen.file))
    }

    /// Moves a folder to where it belongs, if it is not there. Nothing if that has to
    /// wait.
    fn own_place(&self, it: &Root, node: &Node, outer: &Root) -> Result<Option<Root>> {
        let Some(parent) = &node.parent else {
            return Ok(None);
        };
        let Some(folder) = self.db.read(|c| path_of(c, outer, parent))? else {
            return Ok(None);
        };
        if let Some(was) = &it.was {
            // The program ended in the middle of this.
            if self.is_there(was)? && !self.is_there(&it.path)? {
                let moved = self.disk.rename(was, &it.path);
                moved.map_err(|e| Error::io(&it.path, &e))?;
            }
            self.save(|tx| set_place(tx, it.id, &it.path, None, outer.id))?;
        }
        let mut right = it.clone();
        right.was = None;
        right.inside = Some(outer.id);
        let is_there = self.is_there(&it.path)?;
        if !is_there && it.file.is_some() {
            // The folder around it can have moved with this in it. If not, it is not up
            // to us to say where it is.
            let listed = self.disk.list(&folder).unwrap_or_default().into_iter();
            let mut same =
                listed.filter(|(_, seen)| seen.is == Shape::Folder && Some(seen.file) == it.file);
            if let Some((name, _)) = same.next() {
                right.path = folder.join(name);
                self.save(|tx| set_place(tx, it.id, &right.path, None, outer.id))?;
            }
            return Ok(Some(right));
        }
        // It can have another name on the disk, if its own does not work there. Letters
        // that are only larger or smaller are not worth moving it.
        let name = it.path.file_name().unwrap_or_default();
        let own = name_for_node(name).unwrap_or_default();
        let on_disk = name_on_disk(&node.name, System::THIS);
        let is_named = name_key(&own) == name_key(&node.name) || name == OsStr::new(&on_disk);
        if it.path.parent() == Some(&folder) && is_named {
            return Ok(Some(right));
        }
        let Some(name) = self.free_place(outer, parent, &folder, &node.name, Some(it))? else {
            return Ok(None);
        };
        let to = folder.join(name);
        if to != it.path && is_there {
            self.save(|tx| set_place(tx, it.id, &to, Some(&it.path), outer.id))?;
            passed!("a checkout is about to move");
            if let Err(e) = self.disk.rename(&it.path, &to) {
                self.save(|tx| set_place(tx, it.id, &it.path, None, outer.id))?;
                return Err(Error::io(&to, &e));
            }
            passed!("a checkout was moved");
        }
        self.save(|tx| set_place(tx, it.id, &to, None, outer.id))?;
        right.path = to;
        Ok(Some(right))
    }

    fn step_own(&self, it: &Root, way: &dyn OwnWay) -> Result<()> {
        let stop = || {
            let live = self.live();
            let out = live.stop || live.out != Out::No;
            drop(live);
            out || self.tended().get(&it.id).is_none_or(|one| one.stop)
        };
        let say = |state: OwnState| {
            // Only for whoever looks now. It is written down at the end.
            if let Some(one) = self.tended().get_mut(&it.id) {
                one.said = Some(state);
            }
            self.tell(crate::Heard::Folder(it.id));
        };
        let done = way.step(&it.node, &it.path, &stop, &say);
        passed!("a checkout did a step");
        let state = match done {
            Ok(state) => state,
            // It goes on where it was once there is a connection.
            Err(nbk_core::Error::Unavailable { .. }) => it.said.clone().unwrap_or_default(),
            Err(e) => OwnState {
                trouble: Some(e.to_string()),
                ..it.said.clone().unwrap_or_default()
            },
        };
        let file = self.look_at_own(&it.path)?;
        let news = it.said.as_ref() != Some(&state) || it.state != FolderState::Fine;
        self.note(|tx| {
            let sql = "UPDATE folders SET said = ?2, file = ?3 WHERE id = ?1";
            let said = serde_json::to_string(&state)?;
            run(tx, sql, &[&it.id, &said, &file.map(|file| file as i64)])?;
            set_state(tx, it.id, &FolderState::Fine)
        })?;
        if let Some(one) = self.tended().get_mut(&it.id) {
            one.said = None;
        }
        if news {
            self.tell(crate::Heard::Folder(it.id));
        }
        Ok(())
    }

    /// Lets one go from this computer. `may` says whether anything may go from the disk.
    pub(crate) fn leave_own(
        &self,
        it: &Root,
        way: &dyn OwnWay,
        may: bool,
        state: impl FnOnce(usize) -> FolderState,
    ) -> Result<()> {
        let kept = match self.is_there(&it.path)? {
            true if may => way.leave(&it.node, &it.path)?,
            _ => 0,
        };
        passed!("a checkout was left");
        if it.inside.is_some() && !it.leaving && kept == 0 {
            // If it is ever back in a folder that is kept in step, it comes again.
            self.save(|tx| forget(tx, it.id))?;
            self.tended().remove(&it.id);
            self.tell(crate::Heard::Folder(it.id));
            return Ok(());
        }
        self.let_folder_go(it, state(kept))
    }
}

/// Forgets one of these. What is on the disk stays as it is.
pub(crate) fn forget(tx: &Tx<'_>, folder: i64) -> Result<()> {
    run(tx, "DELETE FROM folders WHERE id = ?1", &[&folder])?;
    Ok(())
}

/// Writes down where one of these is now, and where it was if it is still on the way.
pub(crate) fn set_place(
    tx: &Tx<'_>,
    folder: i64,
    path: &Path,
    was: Option<&PathBuf>,
    inside: i64,
) -> Result<()> {
    let text = |path: &Path| {
        let text = path.to_str().map(str::to_owned);
        text.ok_or_else(|| Error::from(nbk_core::Error::refused("the path is not text")))
    };
    let was = was.map(|was| text(was)).transpose()?;
    let sql = "UPDATE folders SET path = ?2, was = ?3, inside = ?4 WHERE id = ?1";
    run(tx, sql, &[&folder, &text(path)?, &was, &inside])?;
    Ok(())
}

impl Device {
    /// Lets something else look after the folders of one kind of node, from now on.
    /// Without it, nodes of that kind are not on the disk. Call it before
    /// [`start`](Device::start).
    pub fn look_after(&self, way: Arc<dyn OwnWay>) {
        crate::hold(&self.it.ways).push(way);
        self.it.stir_all();
    }

    /// How one of the [folders](Device::folders) stands that something else looks
    /// after. Nothing if it is one of ours, or did not say anything yet.
    pub fn own_state(&self, folder: i64) -> nbk_core::Result<Option<OwnState>> {
        self.it.may_show()?;
        let now = self
            .it
            .tended()
            .get(&folder)
            .and_then(|one| one.said.clone());
        if now.is_some() {
            return Ok(now);
        }
        Ok(self.it.db.read(|c| root(c, folder))?.and_then(|it| it.said))
    }
}
