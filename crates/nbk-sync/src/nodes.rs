//! The nodes a device knows of: what the server said about each, and what it is
//! here, with everything that still waits to go out.

use crate::db::{Tx, all, id, maybe_id, one, run};
use crate::waiting::{self, What};
use crate::{Error, Result};
use nbk_core::{Crumb, Entry, Level, NodeId, Ref, Rev, name_key};
use rusqlite::Connection;

/// How much of a node this device keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Keep {
    /// You can see it. Opening it needs a connection.
    #[default]
    Online,
    /// You used it, so there is a copy. It may be cleared to make room.
    Opened,
    /// Kept until you say otherwise.
    Always,
}

/// One node, on this device.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub id: NodeId,
    /// What the server said last. `None` while it has not heard of it.
    pub told: Option<Entry>,
    pub parent: Option<NodeId>,
    pub name: String,
    pub kind: String,
    pub holds: bool,
    pub hash: Option<String>,
    pub bytes: Option<u64>,
    pub since: Rev,
    pub gone: bool,
    pub listed: bool,
    pub chosen: bool,
    pub keep: Keep,
    pub have: Option<Rev>,
    pub whole: bool,
    pub news: i64,
    pub used: i64,
    /// The tick at which the server last told us something new about it.
    pub told_at: i64,
    /// Whether `told` is from before the server was put back, see `older`.
    pub before: bool,
}

const COLUMNS: &str = "id, told, parent, name, kind, holds, hash, bytes, gone, listed, chosen, \
                       keep, have, whole, news, used, since, told_at, before";

impl Node {
    /// A node nobody has seen before.
    pub fn new(id: NodeId, parent: Option<NodeId>, name: &str, kind: &str, holds: bool) -> Self {
        Self {
            id,
            told: None,
            parent,
            name: name.into(),
            kind: kind.into(),
            holds,
            hash: None,
            bytes: None,
            since: 0,
            gone: false,
            listed: false,
            chosen: false,
            keep: Keep::Online,
            have: None,
            whole: false,
            news: 0,
            used: 0,
            told_at: 0,
            before: false,
        }
    }

    /// The folder the server has it in, if we can see that.
    pub fn told_parent(&self) -> Option<&NodeId> {
        parent_of(self.told.as_ref()?)
    }

    /// What we may do with it, as far as we know. Whatever was only made here is
    /// ours.
    pub fn level(&self) -> Option<Level> {
        match &self.told {
            Some(told) => told.level,
            None => Some(Level::Admin),
        }
    }

    /// It is there, and more than its name is none of our business.
    pub fn is_closed(&self) -> bool {
        self.level().is_none()
    }

    fn read(r: &rusqlite::Row<'_>) -> Result<Self> {
        let told: Option<String> = r.get(1)?;
        Ok(Self {
            id: id(r, 0)?,
            told: told.map(|text| serde_json::from_str(&text)).transpose()?,
            parent: maybe_id(r, 2)?,
            name: r.get(3)?,
            kind: r.get(4)?,
            holds: r.get(5)?,
            hash: r.get(6)?,
            bytes: r.get::<_, Option<i64>>(7)?.map(|n| n as u64),
            gone: r.get(8)?,
            listed: r.get(9)?,
            chosen: r.get(10)?,
            keep: match r.get(11)? {
                0 => Keep::Online,
                1 => Keep::Opened,
                _ => Keep::Always,
            },
            have: r.get(12)?,
            whole: r.get(13)?,
            news: r.get(14)?,
            used: r.get(15)?,
            since: r.get(16)?,
            told_at: r.get(17)?,
            before: r.get(18)?,
        })
    }

    /// Writes it down.
    pub fn store(&self, tx: &Tx<'_>) -> Result<()> {
        let told = self.told.as_ref().map(serde_json::to_string).transpose()?;
        let told_parent = self.told_parent().map(NodeId::as_str);
        let sql = "INSERT OR REPLACE INTO nodes (id, told, told_parent, parent, name, key, kind,
                     holds, hash, bytes, gone, listed, chosen, keep, have, whole, news, used, since,
                     told_at, before)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20, ?21)";
        run(
            tx,
            sql,
            &[
                &self.id.as_str(),
                &told,
                &told_parent,
                &self.parent.as_ref().map(NodeId::as_str),
                &self.name,
                &name_key(&self.name),
                &self.kind,
                &self.holds,
                &self.hash,
                &self.bytes.map(|n| n as i64),
                &self.gone,
                &self.listed,
                &self.chosen,
                &(self.keep as i64),
                &self.have,
                &self.whole,
                &self.news,
                &self.used,
                &self.since,
                &self.told_at,
                &self.before,
            ],
        )?;
        tx.touch(&self.id);
        Ok(())
    }
}

/// What the server calls the contents of something that is on another server and
/// that nobody has read.
pub(crate) fn mark_of(entry: &Entry) -> Option<&String> {
    entry.away.as_ref()?.mark.as_ref()
}

/// The contents that a mark stands for, if they were here before.
pub(crate) fn behind_mark(conn: &Connection, mark: &str) -> Result<Option<String>> {
    let sql = "SELECT hash FROM marks WHERE mark = ?1";
    one(conn, sql, &[&mark], |r| Ok(r.get(0)?))
}

/// Remembers that, and gives the node its real hash.
pub(crate) fn is_behind(tx: &Tx<'_>, node: &NodeId, mark: &str, hash: &str) -> Result<()> {
    let sql = "INSERT OR REPLACE INTO marks (mark, hash) VALUES (?1, ?2)";
    run(tx, sql, &[&mark, &hash])?;
    let Some(mut node) = find(tx, node)? else {
        return Ok(());
    };
    if let Some(told) = node
        .told
        .as_mut()
        .filter(|told| mark_of(told).is_some_and(|m| m == mark))
    {
        told.hash = Some(hash.to_owned());
        crate::folder::put::note_version(tx, hash)?;
        rebase(tx, &mut node)?;
    }
    Ok(())
}

/// The folder a node is in, by what the server said.
pub(crate) fn parent_of(entry: &Entry) -> Option<&NodeId> {
    entry.above.last().map(|above| &above.r#ref.node)
}

pub(crate) fn find(conn: &Connection, node: &NodeId) -> Result<Option<Node>> {
    let sql = format!("SELECT {COLUMNS} FROM nodes WHERE id = ?1");
    one(conn, &sql, &[&node.as_str()], Node::read)
}

/// A node that has to be there.
pub(crate) fn get(conn: &Connection, node: &NodeId) -> Result<Node> {
    let missing = || nbk_core::Error::not_found(format!("node:{node}"));
    Ok(find(conn, node)?.ok_or_else(missing)?)
}

/// What is in a folder here, by name.
pub(crate) fn children(conn: &Connection, folder: &NodeId) -> Result<Vec<Node>> {
    let sql =
        format!("SELECT {COLUMNS} FROM nodes WHERE parent = ?1 AND gone = 0 ORDER BY key, id");
    all(conn, &sql, &[&folder.as_str()], Node::read)
}

/// Whether there is anything in a folder, as far as this device knows. A folder that was
/// never opened here is as the server said.
fn is_filled(conn: &Connection, node: &Node) -> Result<Option<bool>> {
    if !node.holds {
        return Ok(None);
    }
    let sql = "SELECT 1 FROM nodes WHERE parent = ?1 AND gone = 0 LIMIT 1";
    let some = one(conn, sql, &[&node.id.as_str()], |_| Ok(()))?.is_some();
    let told = node.told.as_ref();
    Ok(match some || node.listed || told.is_none() {
        true => Some(some),
        false => told.and_then(|told| told.filled),
    })
}

/// Before something is heard of an entry: a folder it is in, or was in, may be empty now,
/// or not any more. If nobody ever opened that here, only the server can say.
pub(crate) fn may_have_filled(tx: &Tx<'_>, entry: &Entry) -> Result<()> {
    let before = find(tx, &entry.r#ref.node)?.and_then(|node| node.told);
    let before = before.filter(|told| told.trashed.is_none());
    let before = before.as_ref().and_then(parent_of).cloned();
    let now = parent_of(entry)
        .filter(|_| entry.trashed.is_none())
        .cloned();
    if before == now {
        return Ok(());
    }
    for (folder, comes) in [(before, false), (now, true)] {
        let Some(folder) = folder.map(|id| find(tx, &id)).transpose()?.flatten() else {
            continue;
        };
        let told = folder.told.as_ref().and_then(|told| told.filled);
        if folder.holds && !folder.listed && told.is_some_and(|told| told != comes) {
            todo(tx, "check", &folder.id)?;
        }
    }
    Ok(())
}

/// Everything in a folder here with one name, or one that a Mac would take for
/// the same.
pub(crate) fn named(conn: &Connection, folder: &NodeId, name: &str) -> Result<Vec<Node>> {
    let sql = format!("SELECT {COLUMNS} FROM nodes WHERE parent = ?1 AND key = ?2 AND gone = 0");
    let key = name_key(name);
    all(conn, &sql, &[&folder.as_str(), &key], Node::read)
}

/// What the server has in a folder, as far as we know.
pub(crate) fn told_children(conn: &Connection, folder: &NodeId) -> Result<Vec<NodeId>> {
    let sql = "SELECT id FROM nodes WHERE told_parent = ?1";
    all(conn, sql, &[&folder.as_str()], |r| id(r, 0))
}

/// Asks again for everything that is in a folder as far as we know. It can be somewhere
/// else, or shared with us by itself. And if the folder is closed to us, we only know from
/// an answer before that what is in there.
pub(crate) fn check_inside(tx: &Tx<'_>, folder: &NodeId) -> Result<()> {
    for child in told_children(tx, folder)? {
        todo(tx, "check", &child)?;
    }
    Ok(())
}

/// A node and everything below it here, also what is gone.
pub(crate) fn below(conn: &Connection, node: &NodeId) -> Result<Vec<NodeId>> {
    let sql = "WITH RECURSIVE below (id) AS (
                 SELECT ?1 UNION
                 SELECT nodes.id FROM nodes JOIN below ON nodes.parent = below.id)
               SELECT id FROM below";
    all(conn, sql, &[&node.as_str()], |r| id(r, 0))
}

/// The same as the server has it.
pub(crate) fn told_below(conn: &Connection, node: &NodeId) -> Result<Vec<NodeId>> {
    let sql = "WITH RECURSIVE below (id) AS (
                 SELECT ?1 UNION
                 SELECT nodes.id FROM nodes JOIN below ON nodes.told_parent = below.id)
               SELECT id FROM below";
    all(conn, sql, &[&node.as_str()], |r| id(r, 0))
}

/// The names that more than one thing has in the same folder, in this folder or further
/// in, each with the folder it is in.
pub(crate) fn twice_in(conn: &Connection, folder: &NodeId) -> Result<Vec<(NodeId, String)>> {
    let sql = "WITH RECURSIVE below (id) AS (
                 SELECT ?1 UNION
                 SELECT nodes.id FROM nodes JOIN below ON nodes.parent = below.id)
               SELECT parent, name FROM nodes JOIN below ON nodes.parent = below.id
               WHERE gone = 0 GROUP BY parent, key HAVING COUNT(*) > 1";
    all(conn, sql, &[&folder.as_str()], |r| {
        Ok((id(r, 0)?, r.get::<_, String>(1)?))
    })
}

/// The way up from a node, itself first. Ends where nothing more is known, and
/// if it goes in a circle.
pub(crate) fn way_up(conn: &Connection, node: &NodeId) -> Result<Vec<Node>> {
    let mut way: Vec<Node> = Vec::new();
    let mut next = Some(node.clone());
    while let Some(id) = next {
        if way.iter().any(|seen| seen.id == id) {
            break;
        }
        let Some(node) = find(conn, &id)? else { break };
        next = node.parent.clone();
        way.push(node);
    }
    Ok(way)
}

/// Whether a node can be found here: neither it nor a folder above it was thrown
/// away.
pub(crate) fn is_live(conn: &Connection, node: &NodeId) -> Result<bool> {
    let way = way_up(conn, node)?;
    Ok(!way.is_empty() && way.iter().all(|node| !node.gone))
}

/// Whether one node is another, or in it.
pub(crate) fn is_in(conn: &Connection, node: &NodeId, folder: &NodeId) -> Result<bool> {
    Ok(way_up(conn, node)?.iter().any(|above| above.id == *folder))
}

/// The node that an ID means now, after another device had made the same first.
pub(crate) fn resolve(conn: &Connection, node: &NodeId) -> Result<NodeId> {
    let mut at = node.clone();
    let sql = "SELECT now FROM alias WHERE id = ?1";
    while let Some(now) = one(conn, sql, &[&at.as_str()], |r| id(r, 0))? {
        at = now;
    }
    Ok(at)
}

/// Forgets a node.
pub(crate) fn forget(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    for sql in [
        "DELETE FROM nodes WHERE id = ?1",
        "DELETE FROM records WHERE node = ?1",
        "DELETE FROM records_before WHERE node = ?1",
        "DELETE FROM kinds WHERE node = ?1",
        "DELETE FROM todo WHERE node = ?1",
    ] {
        run(tx, sql, &[&node.as_str()])?;
    }
    tx.touch(node);
    tx.dropped.set(true);
    Ok(())
}

/// Whether something in a node still has to be looked at again, because it may be
/// different by now.
pub(crate) fn is_looked_at(conn: &Connection, node: &NodeId) -> Result<bool> {
    let sql = "SELECT 1 FROM todo WHERE what IN ('look', 'check') AND node = ?1";
    for id in below(conn, node)? {
        if one(conn, sql, &[&id.as_str()], |_| Ok(()))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Works out what a node is here: what the server said, with everything that
/// waits on top. Forgets it if there is neither.
pub(crate) fn rebase(tx: &Tx<'_>, node: &mut Node) -> Result<bool> {
    let waits = waiting::of_node(tx, &node.id)?;
    if let Some(told) = &node.told {
        node.parent = parent_of(told).cloned();
        node.name = told.name.clone();
        node.kind = told.kind.clone();
        node.holds = told.holds_nodes;
        node.hash = told.hash.clone();
        node.bytes = told.bytes;
        node.gone = told.trashed.is_some();
    } else if !waits.iter().any(|w| matches!(w.what, What::Make { .. })) {
        forget(tx, &node.id)?;
        return Ok(false);
    }
    for wait in waits {
        match wait.what {
            What::Make {
                name,
                kind,
                holds,
                hash,
                bytes,
                ..
            } => {
                if node.told.is_none() {
                    (node.name, node.kind, node.holds) = (name, kind, holds);
                    (node.hash, node.bytes) = (hash, bytes);
                    node.parent = wait.into;
                    node.gone = false;
                }
            }
            What::Write { hash, bytes, .. } => {
                (node.hash, node.bytes) = (Some(hash), Some(bytes));
            }
            What::Move { name, .. } => {
                node.name = name.unwrap_or(std::mem::take(&mut node.name));
                node.parent = wait.into.or(node.parent.take());
            }
            What::Trash { .. } => node.gone = true,
            What::Merge { .. } | What::Ask { .. } => {}
        }
    }
    node.store(tx)?;
    Ok(true)
}

/// The same for a node that is only known by its ID. Nothing if it is not here.
pub(crate) fn refresh(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    if let Some(mut node) = find(tx, node)? {
        rebase(tx, &mut node)?;
        settle(tx, &node.id)?;
    }
    Ok(())
}

/// Works out again how much of a node is kept, and of everything in it, and what
/// there is to fetch because of that.
pub(crate) fn settle(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    let mut left = vec![node.clone()];
    while let Some(id) = left.pop() {
        let Some(mut node) = find(tx, &id)? else {
            continue;
        };
        let above = match &node.parent {
            Some(parent) => find(tx, parent)?.map_or(Keep::Online, |p| p.keep),
            None => Keep::Online,
        };
        let keep = if node.chosen || above == Keep::Always {
            Keep::Always
        } else if node.used > 0 {
            Keep::Opened
        } else {
            Keep::Online
        };
        if keep != node.keep {
            if keep == Keep::Online {
                // What is in it can go.
                tx.dropped.set(true);
            }
            node.keep = keep;
            node.store(tx)?;
            let sql = "SELECT id FROM nodes WHERE parent = ?1";
            left.extend(all(tx, sql, &[&id.as_str()], |r| crate::db::id(r, 0))?);
        }
        want(tx, &node)?;
    }
    Ok(())
}

/// Nobody wants a node here any more, and nothing in it. What was opened in it, or put
/// there on this device, does not count as in use from now on.
pub(crate) fn let_rest(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    for id in below(tx, node)? {
        run(
            tx,
            "UPDATE nodes SET used = 0 WHERE id = ?1",
            &[&id.as_str()],
        )?;
        // It may stay as much here as it was, and still go now.
        settle(tx, &id)?;
    }
    Ok(())
}

/// Notes what has to be fetched for a node, so that what is kept is all there.
pub(crate) fn want(tx: &Tx<'_>, node: &Node) -> Result<()> {
    let Some(told) = &node.told else {
        return Ok(());
    };
    if node.keep == Keep::Online || node.gone || node.is_closed() {
        return Ok(());
    }
    if node.holds && node.keep == Keep::Always && !node.listed {
        todo(tx, "look", &node.id)?;
    }
    if let Some(hash) = &told.hash
        && node.hash.as_ref() == Some(hash)
        && !is_near(tx, hash)?
    {
        todo(tx, "fetch", &node.id)?;
    }
    if told.inside.is_some() && (told.inside > node.have || !node.whole) {
        todo(tx, "records", &node.id)?;
    }
    Ok(())
}

/// Whether contents are on this device.
pub(crate) fn is_held(conn: &Connection, hash: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM contents WHERE hash = ?1";
    Ok(one(conn, sql, &[&hash], |_| Ok(()))?.is_some())
}

/// Whether contents are on this device, also if only in somebody's folder.
pub(crate) fn is_near(conn: &Connection, hash: &str) -> Result<bool> {
    Ok(is_held(conn, hash)? || !crate::folder::with_hash(conn, hash)?.is_empty())
}

/// Notes something to do about a node.
pub(crate) fn todo(tx: &Tx<'_>, what: &str, node: &NodeId) -> Result<()> {
    let sql = "INSERT OR IGNORE INTO todo (what, node) VALUES (?1, ?2)";
    run(tx, sql, &[&what, &node.as_str()])?;
    Ok(())
}

pub(crate) fn done(tx: &Tx<'_>, what: &str, node: &NodeId) -> Result<()> {
    let sql = "DELETE FROM todo WHERE what = ?1 AND node = ?2";
    run(tx, sql, &[&what, &node.as_str()])?;
    Ok(())
}

/// A node the way the server would describe it, with what waits on top.
pub(crate) fn entry(conn: &Connection, node: &Node) -> Result<Entry> {
    let mut above: Vec<Crumb> = Vec::new();
    let way = way_up(conn, &node.id)?;
    for folder in way.iter().skip(1) {
        above.push(Crumb {
            r#ref: folder.id.clone().into(),
            name: folder.name.clone(),
        });
    }
    // Further up than this device knows, the server may have told.
    let last = way.last().unwrap_or(node);
    if let Some(told) = &last.told
        && last.told_parent() == last.parent.as_ref()
    {
        above.extend(told.above.iter().rev().cloned());
    }
    above.reverse();
    let mut entry = match &node.told {
        Some(told) => told.clone(),
        None => Entry {
            r#ref: Ref::from(node.id.clone()),
            name: String::new(),
            kind: node.kind.clone(),
            holds_nodes: node.holds,
            level: Some(Level::Admin),
            above: vec![],
            rev: Some(0),
            inside: None,
            bytes: None,
            hash: None,
            total: None,
            made: None,
            changed: None,
            changed_by: None,
            limited: false,
            link: None,
            look: None,
            filled: None,
            trashed: None,
            facts: Default::default(),
            away: None,
        },
    };
    // What is made here is ours as far as the folder it is in is.
    if node.told.is_none() {
        let from = way.iter().find_map(|above| above.told.as_ref());
        entry.level = from.map_or(Some(Level::Admin), |told| told.level);
    }
    entry.name = node.name.clone();
    entry.above = above;
    // A mark is for between the server and us. Nobody else can tell it from a hash.
    let mark = mark_of(&entry).cloned();
    entry.hash = node.hash.clone().filter(|hash| Some(hash) != mark.as_ref());
    entry.bytes = node.bytes;
    entry.filled = is_filled(conn, node)?;
    if !node.holds {
        entry.total = node.bytes;
    }
    if node.whole {
        entry.inside = node.have;
    }
    Ok(entry)
}

/// A new ID for a node.
pub(crate) fn new_id(conn: &Connection) -> Result<NodeId> {
    random_id(conn)?.parse().map_err(Error::Server)
}

/// 128 random bits as text, from SQLite, which gets them from the system.
pub(crate) fn random_id(conn: &Connection) -> Result<String> {
    #[cfg(test)]
    if let Some(id) = crate::tests::faults::planned_id() {
        return Ok(id);
    }
    let sql = "SELECT lower(hex(randomblob(16)))";
    let id = one(conn, sql, &[], |r| Ok(r.get(0)?))?;
    id.ok_or_else(|| Error::broken("SQLite gave no random number"))
}
