//! A real folder on this computer, kept in step with a node, both ways.
//!
//! What was on the disk when we last looked is written down in `files`. Whatever
//! is different now was done by somebody on this computer, and becomes a change
//! that waits to go out, as if an app had made it. Whatever is different in the
//! node was done elsewhere, and is done on the disk.
//!
//! Both are written down in the same step as the change they lead to. So a crash
//! at any moment is found out by looking again, and never looks like somebody
//! deleted something.

pub(crate) mod disk;
pub(crate) mod look;
pub(crate) mod names;
pub(crate) mod own;
pub(crate) mod put;
pub(crate) mod take_in;

pub(crate) use put::is_version;

use crate::db::{Tx, all, id, maybe_id, one, run};
use crate::device::{Device, Inner};
use crate::nodes::{self, find};
use crate::{Error, Result};
use disk::{Seen, Shape};
use names::OURS;
use nbk_core::{NodeId, Target, Time, op};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Whose folder it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connect {
    /// Somebody had it already. It stays where it is, and is never emptied, also
    /// if they cannot open the node any more.
    Existing,
    /// We put it there. If the node cannot be opened any more, what is in it goes.
    Made,
}

/// A folder on this computer that is kept in step.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    /// Its number, for as long as it is connected.
    pub id: i64,
    /// The node.
    pub node: NodeId,
    /// What the node is called.
    pub name: String,
    /// Where it is on the disk.
    pub path: PathBuf,
    /// Whether we put it there.
    pub made: bool,
    /// How it is doing.
    pub state: FolderState,
    /// How many files are still to come, or to go out.
    pub left: usize,
    /// How many of those are only seen: somebody changed them here, and they are not read
    /// yet, because they have to be quiet for a moment or there are many. The server
    /// knows nothing of them.
    pub unread: usize,
    /// Whether everything in it was looked at since this program started. Before that,
    /// nobody knows what somebody did in it meanwhile.
    pub looked: bool,
    /// What cannot be kept in step in it, and why.
    pub problems: Vec<Problem>,
    /// How it stands, if something else looks after it, such as Git.
    pub own: Option<own::OwnState>,
    /// The number of the folder that it came here with. Nobody chose it by itself then,
    /// and it goes with that one.
    pub inside: Option<i64>,
}

/// How a folder is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderState {
    /// It was not looked at yet.
    New,
    /// It is there and looked at. Whatever differs is on its way, see
    /// [`left`](Folder::left).
    Fine,
    /// It is not there, or cannot be used. Nothing is changed on either side until
    /// it is back.
    Away(Away),
    /// Much of it is gone at once. Nothing is thrown away until somebody says
    /// what to do.
    Asks {
        /// How many files are gone.
        gone: usize,
        /// Out of how many.
        of: usize,
    },
    /// The node cannot be opened any more, or was thrown away, or this device was cut
    /// off. Nothing is kept in step from here on. A folder that somebody had before
    /// is as it was. From one that we put there, everything is gone that the server
    /// has, and what it does not have is still in it.
    Lost,
    /// Somebody [put it away](Device::put_away). What was changed in it goes out
    /// first, and then everything that the server has goes from here.
    Leaving,
    /// It was put away. Nothing is kept in step any more, and
    /// [`Device::disconnect`] forgets it.
    PutAway {
        /// How many files are still in it, because the server does not have them.
        kept: usize,
    },
}

impl FolderState {
    /// Whether nothing is kept in step any more.
    fn is_over(&self) -> bool {
        matches!(self, Self::Lost | Self::PutAway { .. })
    }
}

/// Why a folder cannot be used. Nothing is changed on either side meanwhile, and
/// it goes on by itself once the reason is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Away {
    /// There is nothing at that place. Somebody moved or deleted the folder, or
    /// took its disk out. They can put the disk back, say where the folder is now
    /// with [`Device::moved`], or stop with [`Device::disconnect`].
    Missing,
    /// There is a folder, and it is not the one we knew: our mark is not in it, and
    /// most of what was in it is not there either. This is what a disk that was
    /// taken out leaves behind on some systems, or somebody made a new folder with
    /// the old name. The same can be done as for [`Missing`](Away::Missing).
    Another,
    /// This computer does not let us look inside. On a Mac, somebody has to allow it
    /// in the settings, under "Files and Folders".
    NotAllowed,
    /// Another device keeps this very folder in step, such as one on a shared disk.
    /// This is its name. Two of them would undo each other's work. It has to be
    /// disconnected there first.
    TakenBy(String),
    /// The disk does not answer the way it should. This is what it said, for
    /// whoever knows about disks.
    Broken(String),
}

/// Something in a folder that is not kept in step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Where, inside the folder.
    pub path: PathBuf,
    /// Why.
    pub why: Why,
    /// Since when, by the clock of this device.
    pub at: Time,
}

/// Why something is not kept in step. Everything else in the folder is, and each
/// of these goes away by itself once the reason is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It is only on this computer, because its name would not work everywhere. The
    /// text says what is wrong with the name, as in "is too long". Renaming it
    /// helps.
    Name(String),
    /// It is only on the server, because its whole path would be longer than this
    /// computer allows. A shorter name for a folder above it helps.
    TooLong,
    /// It is a link to another place, and stays on this computer. Links are never
    /// followed, because they can lead out of the folder.
    Link,
    /// It is a socket, a device or the like. There is nothing in it to send.
    NotAFile,
    /// Only its name is on this computer. The contents are in another cloud, such as
    /// iCloud, and reading it would bring them down. Opening it once helps.
    InTheCloud,
    /// This computer does not let us read or write it. Its permissions have to be
    /// changed.
    NotAllowed,
    /// It is a Git repository. Git keeps those in step, and copying one file by file
    /// can break it.
    Repository,
    /// Another disk begins at this folder, so what is in it is left alone.
    AnotherDisk,
    /// This folder was removed elsewhere, and still has something in it here that is
    /// not kept in step, such as a link. So the folder stays. Removing it here
    /// helps.
    InTheWay,
    /// Somebody made or changed this here, in a folder that they may not open on the
    /// server any more. It is only on this computer. They can move it somewhere
    /// else, or ask for access.
    Closed,
    /// It is only on the server, because the disk of this computer is full.
    Full,
    /// The disk said something else. This is what.
    Disk(String),
}

impl Why {
    /// Whether something is at this place on the disk and stays there, so that
    /// nothing else can go there.
    fn stays(&self) -> bool {
        matches!(
            self,
            Self::Link
                | Self::NotAFile
                | Self::InTheCloud
                | Self::Repository
                | Self::AnotherDisk
                | Self::InTheWay
        )
    }
}

/// What to do when much of a folder is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Put it back on the disk.
    PutBack,
    /// It was meant that way. It goes to the trash of the node.
    ThrowAway,
}

/// What is only true while the program runs, for each folder.
#[derive(Default)]
pub(crate) struct Tended {
    /// Look at the disk no later than this.
    pub look_at: Duration,
    /// Not again before this, so that many small changes are one piece of work.
    pub rest: Duration,
    /// Something in the node may be different from the disk.
    pub put: bool,
    /// Files that were seen to change, and since when they have been quiet.
    pub quiet: HashMap<PathBuf, (Seen, Duration)>,
    /// What was gone the last time, and since when.
    pub gone: HashMap<NodeId, Duration>,
    /// Somebody said that all of it may go.
    pub may_go: bool,
    /// See [`Folder::unread`].
    pub unread: usize,
    /// See [`Folder::looked`].
    pub looked: bool,
    /// The same for what something else looks after in there.
    pub own_gone: HashMap<i64, Duration>,
    /// The node, if something else looks after this folder.
    pub own: Option<NodeId>,
    /// Whoever looks after it should come to an end.
    pub stop: bool,
    /// What it says while it is at it.
    pub said: Option<own::OwnState>,
    /// What was left and what was wrong when people were last told to look.
    pub told: Option<(usize, Vec<Problem>)>,
}

/// A connected folder, as it is written down.
#[derive(Debug, Clone)]
pub(crate) struct Root {
    pub id: i64,
    pub node: NodeId,
    pub path: PathBuf,
    pub made: bool,
    pub mark: String,
    pub state: FolderState,
    /// Somebody wants it gone from this computer.
    pub leaving: bool,
    /// The kind of its node, if something else looks after it. The rest is only for
    /// those.
    pub own: Option<String>,
    /// The folder that it came with.
    pub inside: Option<i64>,
    /// The number the disk gave it.
    pub file: Option<u64>,
    /// Where it was, while it moves.
    pub was: Option<PathBuf>,
    /// How it stood the last time.
    pub said: Option<own::OwnState>,
}

/// Something on the disk, as it was when we last looked or put it there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub node: NodeId,
    /// The folder it is in there. `None` if it is not there yet.
    pub parent: Option<NodeId>,
    pub name: String,
    pub is_folder: bool,
    pub hash: Option<String>,
    pub seen: Option<Seen>,
    /// What we are about to do with it.
    pub next: Option<Next>,
}

/// Where something is going to be, and with what in it. Written down before it is
/// done, so that what we did ourselves is never taken for somebody else's doing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Next {
    pub parent: String,
    pub name: String,
    pub hash: Option<String>,
}

const ROOTS: &str = "SELECT id, node, path, made, mark, state, leaving,
                       own, inside, file, was, said FROM folders";

fn read_root(r: &rusqlite::Row<'_>) -> Result<Root> {
    Ok(Root {
        id: r.get(0)?,
        node: id(r, 1)?,
        path: PathBuf::from(r.get::<_, String>(2)?),
        made: r.get(3)?,
        mark: r.get(4)?,
        state: serde_json::from_str(&r.get::<_, String>(5)?)?,
        leaving: r.get(6)?,
        own: r.get(7)?,
        inside: r.get(8)?,
        file: r.get::<_, Option<i64>>(9)?.map(|file| file as u64),
        was: r.get::<_, Option<String>>(10)?.map(PathBuf::from),
        said: match r.get::<_, Option<String>>(11)? {
            Some(said) => Some(serde_json::from_str(&said)?),
            None => None,
        },
    })
}

/// Whether a node belongs into a folder, asked while going down from its top. Not if
/// it is closed to us, and not if it has a folder of its own on this computer. Those
/// are left out of every other one, so nothing is on this computer twice.
const IN_HERE: &str = "(nodes.told IS NULL OR json_extract(nodes.told, '$.level') IS NOT NULL)
    AND nodes.id NOT IN (SELECT node FROM folders WHERE id <> ?2
      AND state <> '\"lost\"' AND state NOT LIKE '{\"put_away\"%')";

/// The nodes that have a folder of their own, for all but that folder.
pub(crate) fn elsewhere(conn: &Connection, root: &Root) -> Result<HashSet<NodeId>> {
    if broken!("puts a folder of its own into the one around it") {
        return Ok(HashSet::new());
    }
    let all = roots(conn)?.into_iter();
    let others = all.filter(|other| other.id != root.id && !other.state.is_over());
    Ok(others.map(|other| other.node).collect())
}

/// How much waits to go out, or is not on the disk yet. What the server does not take,
/// and what is in it, is told as stuck.
fn left(conn: &Connection, root: &Root) -> Result<usize> {
    if root.own.is_some() {
        // Only whoever looks after it knows.
        return Ok(root.said.as_ref().map_or(0, |said| said.unsent));
    }
    let sql = format!(
        "WITH RECURSIVE below (id, stuck) AS (
                 SELECT ?1, 0 UNION ALL
                 SELECT nodes.id, below.stuck OR EXISTS (SELECT 1 FROM waiting
                   WHERE waiting.node = nodes.id AND waiting.stuck IS NOT NULL)
                 FROM nodes JOIN below ON nodes.parent = below.id
                 WHERE nodes.gone = 0 AND {IN_HERE})
               SELECT count(*) FROM below JOIN nodes USING (id)
               LEFT JOIN files ON files.folder = ?2 AND files.node = nodes.id
               WHERE nodes.id <> ?1 AND (holds = 1 OR nodes.hash IS NOT NULL)
                 AND (told IS NULL OR json_extract(told, '$.level') IS NOT NULL
                   AND json_extract(told, '$.link') IS NULL)
                 AND (files.parent IS NOT nodes.parent
                   OR files.hash IS NOT nodes.hash
                   OR NOT below.stuck AND EXISTS (SELECT 1 FROM waiting
                     WHERE waiting.node = nodes.id))"
    );
    let read = |r: &rusqlite::Row<'_>| Ok(r.get::<_, i64>(0)? as usize);
    Ok(one(conn, &sql, &[&root.node.as_str(), &root.id], read)?.unwrap_or_default())
}

/// Whether something in a node still has to go out, and can.
fn has_unsent(conn: &Connection, root: &Root) -> Result<bool> {
    let sql = format!(
        "WITH RECURSIVE below (id) AS (
                 SELECT ?1 UNION SELECT nodes.id FROM nodes JOIN below ON nodes.parent = below.id
                 WHERE {IN_HERE} AND NOT EXISTS (SELECT 1 FROM waiting
                   WHERE waiting.node = nodes.id AND waiting.stuck IS NOT NULL))
               SELECT 1 FROM below JOIN waiting ON waiting.node = below.id
               WHERE waiting.stuck IS NULL LIMIT 1"
    );
    Ok(one(conn, &sql, &[&root.node.as_str(), &root.id], |_| Ok(()))?.is_some())
}

pub(crate) fn roots(conn: &Connection) -> Result<Vec<Root>> {
    all(conn, &format!("{ROOTS} ORDER BY id"), &[], read_root)
}

pub(crate) fn root(conn: &Connection, folder: i64) -> Result<Option<Root>> {
    one(
        conn,
        &format!("{ROOTS} WHERE id = ?1"),
        &[&folder],
        read_root,
    )
}

pub(crate) fn set_state(tx: &Tx<'_>, folder: i64, state: &FolderState) -> Result<()> {
    let sql = "UPDATE folders SET state = ?2 WHERE id = ?1";
    run(tx, sql, &[&folder, &serde_json::to_string(state)?])?;
    Ok(())
}

const ROWS: &str = "SELECT node, parent, name, is_folder, hash, seen, next FROM files";

fn read_row(r: &rusqlite::Row<'_>) -> Result<Row> {
    let seen: Option<String> = r.get(5)?;
    let next: Option<String> = r.get(6)?;
    Ok(Row {
        node: id(r, 0)?,
        parent: maybe_id(r, 1)?,
        name: r.get(2)?,
        is_folder: r.get(3)?,
        hash: r.get(4)?,
        seen: seen.map(|text| serde_json::from_str(&text)).transpose()?,
        next: next.map(|text| serde_json::from_str(&text)).transpose()?,
    })
}

/// What is on the disk of one node.
pub(crate) fn row(conn: &Connection, folder: i64, node: &NodeId) -> Result<Option<Row>> {
    let sql = format!("{ROWS} WHERE folder = ?1 AND node = ?2");
    one(conn, &sql, &[&folder, &node.as_str()], read_row)
}

/// Whether a node is in any connected folder on the disk.
pub(crate) fn is_on_disk(conn: &Connection, node: &NodeId) -> Result<bool> {
    let sql = "SELECT 1 FROM folders JOIN files ON files.folder = folders.id
               WHERE files.node = ?1 AND files.parent IS NOT NULL";
    Ok(one(conn, sql, &[&node.as_str()], |_| Ok(()))?.is_some())
}

/// Everything in one folder on the disk.
pub(crate) fn rows_in(conn: &Connection, folder: i64, parent: &NodeId) -> Result<Vec<Row>> {
    let sql = format!("{ROWS} WHERE folder = ?1 AND parent = ?2");
    all(conn, &sql, &[&folder, &parent.as_str()], read_row)
}

/// What is known to be at a place on the disk, also if the letter case is different.
pub(crate) fn who_is_at(
    conn: &Connection,
    folder: i64,
    parent: &NodeId,
    name: &str,
) -> Result<Vec<NodeId>> {
    let sql = "SELECT node FROM files WHERE folder = ?1 AND parent = ?2 AND key = ?3";
    let key = nbk_core::name_key(name);
    all(conn, sql, &[&folder, &parent.as_str(), &key], |r| id(r, 0))
}

/// Everything that something was about to be done with.
pub(crate) fn unfinished(conn: &Connection, folder: i64) -> Result<Vec<Row>> {
    let sql = format!("{ROWS} WHERE folder = ?1 AND next IS NOT NULL");
    all(conn, &sql, &[&folder], read_row)
}

/// Everything in a connected folder.
pub(crate) fn rows(conn: &Connection, folder: i64) -> Result<Vec<Row>> {
    let sql = format!("{ROWS} WHERE folder = ?1");
    all(conn, &sql, &[&folder], read_row)
}

pub(crate) fn store(tx: &Tx<'_>, folder: i64, row: &Row) -> Result<()> {
    let sql = "INSERT OR REPLACE INTO files
                 (folder, node, parent, name, is_folder, hash, seen, next, key)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";
    let seen = row.seen.as_ref().map(serde_json::to_string).transpose()?;
    let next = row.next.as_ref().map(serde_json::to_string).transpose()?;
    let parent = row.parent.as_ref().map(NodeId::as_str);
    let key = nbk_core::name_key(&row.name);
    let values: [&dyn rusqlite::ToSql; 9] = [
        &folder,
        &row.node.as_str(),
        &parent,
        &row.name,
        &row.is_folder,
        &row.hash,
        &seen,
        &next,
        &key,
    ];
    run(tx, sql, &values)?;
    Ok(())
}

pub(crate) fn forget(tx: &Tx<'_>, folder: i64, node: &NodeId) -> Result<()> {
    let sql = "DELETE FROM files WHERE folder = ?1 AND node = ?2 RETURNING node";
    forget_files(tx, sql, &[&folder, &node.as_str()])?;
    Ok(())
}

/// Every file of a folder, for [`forget_files`].
const ALL_FILES: &str = "DELETE FROM files WHERE folder = ?1 RETURNING node";

/// Forgets files, and says how many. One of them may have been the only copy on this
/// device of something that has to be here. Then it has to come again.
fn forget_files(tx: &Tx<'_>, sql: &str, values: &[&dyn rusqlite::ToSql]) -> Result<usize> {
    let gone = all(tx, sql, values, |r| crate::db::id(r, 0))?;
    // Copies that were only here because of them can go too.
    tx.dropped.set(tx.dropped.get() || !gone.is_empty());
    if broken!("does not get again what went with a folder") {
        return Ok(gone.len());
    }
    for id in &gone {
        if let Some(node) = find(tx, id)?
            && nodes::is_live(tx, id)?
        {
            nodes::want(tx, &node)?;
        }
    }
    Ok(gone.len())
}

/// Forgets what is written down as being in a folder that is not. It has no place on
/// the disk then. If the file is still there, it is found like any other, and if not,
/// it is put there again.
///
/// That is whatever cannot be reached from the top. Two folders can also be written down
/// as being inside each other, after they changed places on both sides at once.
fn forget_lost(tx: &Tx<'_>, root: &Root) -> Result<()> {
    if broken!("leaves folders that are inside each other") {
        return Ok(());
    }
    let sql = "WITH RECURSIVE inside (node) AS (
                 SELECT node FROM files WHERE folder = ?1 AND parent = ?2 UNION
                 SELECT files.node FROM files JOIN inside ON files.parent = inside.node
                 WHERE files.folder = ?1)
               DELETE FROM files WHERE folder = ?1 AND parent IS NOT NULL
                 AND node NOT IN (SELECT node FROM inside)
               RETURNING node";
    forget_files(tx, sql, &[&root.id, &root.node.as_str()])?;
    Ok(())
}

/// Forgets something on the disk with everything in it.
pub(crate) fn forget_below(tx: &Tx<'_>, folder: i64, node: &NodeId) -> Result<()> {
    for inside in rows_in(tx, folder, node)? {
        forget_below(tx, folder, &inside.node)?;
    }
    forget(tx, folder, node)
}

/// One node turned out to be another one. What is on the disk is now that one.
pub(crate) fn adopt(tx: &Tx<'_>, ours: &NodeId, theirs: &NodeId) -> Result<()> {
    // The folder itself, if somebody made one like it elsewhere at the same time.
    let sql = "UPDATE folders SET node = ?2 WHERE node = ?1";
    run(tx, sql, &[&ours.as_str(), &theirs.as_str()])?;
    for root in roots(tx)? {
        if row(tx, root.id, theirs)?.is_some() {
            // Both are on the disk. What is in ours belongs to theirs now and moves
            // over, and then ours is empty and goes.
            continue;
        }
        for sql in [
            "UPDATE files SET node = ?3 WHERE folder = ?1 AND node = ?2",
            "UPDATE files SET parent = ?3 WHERE folder = ?1 AND parent = ?2",
        ] {
            run(tx, sql, &[&root.id, &ours.as_str(), &theirs.as_str()])?;
        }
    }
    Ok(())
}

/// Where contents are on the disk, as far as we know: the folder and the node.
pub(crate) fn with_hash(conn: &Connection, hash: &str) -> Result<Vec<(i64, NodeId)>> {
    let sql = "SELECT folder, node FROM files WHERE hash = ?1 AND parent IS NOT NULL";
    all(conn, sql, &[&hash], |r| Ok((r.get(0)?, id(r, 1)?)))
}

/// The path of a node on the disk. `None` if it is not there, or if nobody can say where
/// because it is written down as being inside itself. [`forget_lost`] puts that right.
pub(crate) fn path_of(conn: &Connection, root: &Root, node: &NodeId) -> Result<Option<PathBuf>> {
    let mut names = Vec::new();
    let mut at = node.clone();
    while at != root.node {
        let Some(found) = row(conn, root.id, &at)? else {
            return Ok(None);
        };
        let Some(parent) = found.parent else {
            return Ok(None);
        };
        names.push(found.name);
        at = parent;
        if names.len() > 1000 {
            return Ok(None);
        }
    }
    let mut path = root.path.clone();
    path.extend(names.iter().rev());
    Ok(Some(path))
}

/// Writes down or forgets why something is not kept in step.
pub(crate) fn problem(
    tx: &Tx<'_>,
    folder: i64,
    path: &Path,
    why: Option<&Why>,
    now: Time,
) -> Result<()> {
    let path = path.display().to_string();
    let Some(why) = why else {
        let sql = "DELETE FROM problems WHERE folder = ?1 AND path = ?2";
        run(tx, sql, &[&folder, &path])?;
        return Ok(());
    };
    let sql = "INSERT INTO problems (folder, path, why, at) VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT (folder, path) DO UPDATE SET why = ?3";
    run(
        tx,
        sql,
        &[&folder, &path, &serde_json::to_string(why)?, &now],
    )?;
    Ok(())
}

fn problems(conn: &Connection, folder: i64, most: i64) -> Result<Vec<Problem>> {
    let sql = "SELECT path, why, at FROM problems WHERE folder = ?1 ORDER BY path LIMIT ?2";
    all(conn, sql, &[&folder, &most], |r| {
        Ok(Problem {
            path: PathBuf::from(r.get::<_, String>(0)?),
            why: serde_json::from_str(&r.get::<_, String>(1)?)?,
            at: r.get(2)?,
        })
    })
}

/// What an error of the disk means for one file.
pub(crate) fn why(e: &io::Error) -> Why {
    use io::ErrorKind as Kind;
    match e.kind() {
        Kind::PermissionDenied => Why::NotAllowed,
        Kind::StorageFull | Kind::QuotaExceeded => Why::Full,
        Kind::InvalidFilename => Why::TooLong,
        _ => Why::Disk(e.to_string()),
    }
}

impl Inner {
    /// What a node inside a connected folder is on the disk.
    pub fn tended(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Tended>> {
        crate::hold(&self.folders)
    }

    /// Something in some nodes is different. Folders that have them look whether
    /// the disk is too.
    pub fn stir(&self, nodes: &std::collections::BTreeSet<NodeId>) {
        if nodes.is_empty() {
            return;
        }
        for one in self.tended().values_mut() {
            // Whatever has a way of its own only cares about itself.
            one.put |= one.own.as_ref().is_none_or(|node| nodes.contains(node));
        }
    }

    /// The same for all of them, whatever it was.
    pub fn stir_all(&self) {
        self.tended().values_mut().for_each(|one| one.put = true);
        self.ring();
    }

    /// Looks at the top of a folder: whether it is the one we know, and whether we
    /// may use it. Everything else waits until it is.
    pub(crate) fn is_it(&self, root: &Root) -> Result<std::result::Result<Seen, Away>> {
        let disk = &*self.disk;
        let broken = |e: io::Error| match e.kind() {
            io::ErrorKind::PermissionDenied => Away::NotAllowed,
            _ => Away::Broken(e.to_string()),
        };
        let top = match disk.look(&root.path) {
            Ok(Some(top)) if top.is == Shape::Folder => top,
            Ok(_) => return Ok(Err(Away::Missing)),
            Err(e) => return Ok(Err(broken(e))),
        };
        // Whether it was ever ours.
        let never = matches!(
            root.state,
            FolderState::New | FolderState::Away(Away::TakenBy(_))
        );
        let ours = root.path.join(OURS);
        let file = ours.join("folder.json");
        let mark = match disk.look(&file) {
            Ok(None) => None,
            Ok(Some(_)) => {
                let mut text = String::new();
                let read = disk.open(&file).and_then(|(mut from, _)| {
                    use std::io::Read;
                    from.read_to_string(&mut text)
                });
                if let Err(e) = read {
                    return Ok(Err(broken(e)));
                }
                serde_json::from_str::<Mark>(&text).ok()
            }
            Err(e) => return Ok(Err(broken(e))),
        };
        if let Some(mark) = mark {
            return Ok(match mark.mark == root.mark {
                true => Ok(top),
                false if never => Err(Away::TakenBy(mark.device)),
                false => Err(Away::Another),
            });
        }
        if !never {
            // Our mark is gone. Either somebody tidied up, or this is another
            // folder, such as the empty one that is left when a disk is taken out.
            let known = self.db.read(|c| rows_in(c, root.id, &root.node))?;
            let there: HashSet<String> = match disk.list(&root.path) {
                Ok(all) => all
                    .into_iter()
                    .filter_map(|(name, _)| name.into_string().ok())
                    .collect(),
                Err(e) => return Ok(Err(broken(e))),
            };
            let same = known.iter().filter(|row| there.contains(&row.name)).count();
            if same * 2 < known.len() || known.is_empty() && there.is_empty() {
                return Ok(Err(Away::Another));
            }
        }
        let made = (|| {
            for folder in [ours.clone(), ours.join("new")] {
                if disk.look(&folder)?.is_none() {
                    disk.make_folder(&folder)?;
                }
            }
            if disk.look(&file)?.is_some() {
                disk.remove_file(&file)?;
            }
            let mark = Mark {
                about: "node.black keeps this folder in step. Please leave this file.".into(),
                mark: root.mark.clone(),
                device: self.settings.name.clone(),
            };
            let mut to = disk.create(&file)?;
            to.write_all(serde_json::to_string_pretty(&mark)?.as_bytes())
        })();
        Ok(match made {
            Ok(()) => Ok(top),
            Err(e) => Err(broken(e)),
        })
    }

    /// Does everything there is to do about one folder. This is the only place
    /// that touches it, and there is only ever one of these at a time.
    pub fn tend(&self, folder: i64) -> Result<()> {
        let shows = || {
            self.db.read(|c| {
                let Some(root) = root(c, folder)? else {
                    return Ok(None);
                };
                Ok(Some((left(c, &root)?, problems(c, folder, 1000)?)))
            })
        };
        let before = shows()?;
        let began = self.clock.running();
        let done = self.tend_once(folder);
        let took = self.clock.running().saturating_sub(began);
        let now = shows()?;
        // Somebody may have looked in between, and still shows that.
        let mut news = before != now;
        if let Some(one) = self.tended().get_mut(&folder) {
            one.rest = match one.own {
                None => began + took * 4 + Duration::from_millis(300),
                // It can have been at it for an hour, and that was no work for us.
                Some(_) => began + took + (took * 10).clamp(Duration::from_secs(2), own::OFTEN),
            };
            if one.own.is_none() {
                // One with very many files is looked at less often, so that this is
                // never more than a small part of what the computer does.
                one.look_at = one.look_at.max(began + took * 10);
            }
            news |= one.told != now;
            one.told = now;
        }
        if news && !broken!("does not say when less is left") {
            self.tell(crate::Heard::Folder(folder));
        }
        done
    }

    fn tend_once(&self, folder: i64) -> Result<()> {
        if let Some(one) = self.tended().get_mut(&folder)
            && one.own.is_some()
        {
            // Before anything is read, so that whatever happens from here on counts.
            (one.put, one.stop) = (false, false);
        }
        let Some(root) = self.db.read(|c| root(c, folder))? else {
            self.tended().remove(&folder);
            return Ok(());
        };
        if root.state.is_over() {
            // Nothing is ever done for it again. Left in the list, it would be its turn
            // all the time.
            self.tended().remove(&folder);
            return Ok(());
        }
        if let Some(kind) = &root.own {
            return self.tend_own(&root, kind);
        }
        let now = self.clock.running();
        let again = |after: Duration| {
            if let Some(one) = self.tended().get_mut(&folder) {
                one.look_at = now + after;
            }
        };
        let top = match self.is_it(&root)? {
            Ok(top) => top,
            Err(away) => {
                again(self.settings.look_often);
                return self.set_folder(&root, FolderState::Away(away));
            }
        };
        if self.is_lost(&root)? {
            return Ok(());
        }
        let ready = self.db.read(|c| {
            // What is in the node has to be known first. Otherwise everything that is
            // here already would look new.
            let sql = format!(
                "WITH RECURSIVE below (id) AS (
                         SELECT ?1 UNION SELECT nodes.id FROM nodes
                         JOIN below ON nodes.parent = below.id
                         WHERE nodes.gone = 0 AND {IN_HERE})
                       SELECT 1 FROM below JOIN nodes USING (id)
                       WHERE holds = 1 AND listed = 0
                         AND json_extract(told, '$.level') IS NOT NULL LIMIT 1"
            );
            Ok(one(c, &sql, &[&root.node.as_str(), &root.id], |_| Ok(()))?.is_none())
        })?;
        if !ready {
            again(Duration::from_secs(1));
            return Ok(());
        }
        self.finish(&root)?;
        self.note(|tx| forget_lost(tx, &root))?;
        self.put_copies_aside()?;
        let looked = self.look_at_disk(&root, &top)?;
        let put = match looked {
            look::Looked::Asks { gone, of } => {
                again(self.settings.look_often);
                return self.set_folder(&root, FolderState::Asks { gone, of });
            }
            look::Looked::Soon(after) => {
                again(after);
                !root.leaving
            }
            look::Looked::Done => {
                again(self.settings.look_often);
                if root.leaving && self.db.read(|c| has_unsent(c, &root))? {
                    // It is looked at again as soon as something went out.
                    return self.set_folder(&root, FolderState::Fine);
                } else if root.leaving {
                    let inside = self.db.read(|c| own::inside(c, root.id))?;
                    if !inside.is_empty() {
                        // They go first, each in its own way.
                        inside.iter().for_each(|one| self.wake(one.id));
                        again(Duration::from_secs(1));
                        return self.set_folder(&root, FolderState::Fine);
                    }
                    let kept = self.empty(&root)?;
                    return self.let_folder_go(&root, FolderState::PutAway { kept });
                }
                true
            }
        };
        if put {
            if let Some(one) = self.tended().get_mut(&folder) {
                one.put = false;
            }
            self.put_on_disk(&root)?;
        }
        if !root.leaving {
            self.place_own(&root)?;
        }
        self.set_folder(&root, FolderState::Fine)
    }

    /// Something waits to go out, and its contents are only in a file that anybody
    /// can change. Puts a copy aside, unless it is so large that it goes out from
    /// where it is.
    fn put_copies_aside(&self) -> Result<()> {
        let only_there = self.db.read(|c| {
            let mut out = Vec::new();
            for hash in self.only_here(c)? {
                if !nodes::is_held(c, &hash)? {
                    out.push(hash);
                }
            }
            Ok(out)
        })?;
        for hash in only_there {
            let Some(path) = self.find_contents(&hash)? else {
                self.note(|tx| crate::older::forget_note(tx, &hash))?;
                continue;
            };
            let Ok(Some(seen)) = self.disk.look(&path) else {
                continue;
            };
            let _storing = self.storing.read();
            if let Ok((found, bytes, true)) = self.capture(&path, &seen)
                && found == hash
            {
                self.note(|tx| self.keep_contents(tx, &hash, bytes))?;
            }
        }
        Ok(())
    }

    /// Forgets that things were on the disk that are gone from there, so that they
    /// are put there again.
    pub(crate) fn put_back(&self, folder: i64) -> Result<()> {
        let Some(root) = self.db.read(|c| root(c, folder))? else {
            return Ok(());
        };
        let mut left = vec![(root.node.clone(), root.path.clone())];
        while let Some((node, path)) = left.pop() {
            for row in self.db.read(|c| rows_in(c, folder, &node))? {
                let at = path.join(&row.name);
                if matches!(self.disk.look(&at), Ok(None)) {
                    self.note(|tx| forget_below(tx, folder, &row.node))?;
                } else if row.is_folder {
                    left.push((row.node, at));
                }
            }
        }
        Ok(())
    }

    fn set_folder(&self, root: &Root, state: FolderState) -> Result<()> {
        if root.state != state {
            self.note(|tx| set_state(tx, root.id, &state))?;
            self.tell(crate::Heard::Folder(root.id));
        }
        Ok(())
    }

    /// Whether the node of a folder cannot be opened any more. Then what we put
    /// there goes, and what was there before stays.
    fn is_lost(&self, root: &Root) -> Result<bool> {
        let there = self.db.read(|c| {
            Ok(match find(c, &root.node)? {
                Some(node) => !node.is_closed() && nodes::is_live(c, &root.node)?,
                None => false,
            })
        })?;
        if there {
            return Ok(false);
        }
        if root.made {
            let inside = self.db.read(|c| own::inside(c, root.id))?;
            if !inside.is_empty() {
                // They go first, each in its own way.
                inside.iter().for_each(|one| self.wake(one.id));
                if let Some(one) = self.tended().get_mut(&root.id) {
                    one.look_at = self.clock.running() + Duration::from_secs(1);
                }
                return Ok(true);
            }
            self.finish(root)?;
            self.empty(root)?;
        }
        self.let_folder_go(root, FolderState::Lost)?;
        Ok(true)
    }

    /// Stops keeping a folder in step, and says why.
    fn let_folder_go(&self, root: &Root, state: FolderState) -> Result<()> {
        self.save(|tx| {
            forget_files(tx, ALL_FILES, &[&root.id])?;
            run(tx, "DELETE FROM problems WHERE folder = ?1", &[&root.id])?;
            if matches!(state, FolderState::PutAway { .. }) && find(tx, &root.node)?.is_some() {
                // Also what somebody still put in it while it was leaving.
                nodes::let_rest(tx, &root.node)?;
            }
            set_state(tx, root.id, &state)
        })?;
        // It may belong into another folder now.
        self.stir_all();
        self.tell(crate::Heard::Folder(root.id));
        Ok(())
    }

    /// This device was cut off. What we put on the disk goes, as far as the server has
    /// it. A folder that somebody had before is made of their own files, and stays.
    pub fn leave_folders(&self) -> Result<()> {
        let mut all = self.db.read(roots)?;
        // What is in another one goes first.
        all.sort_by_key(|root| root.own.is_none());
        for root in all {
            if root.state.is_over() {
                continue;
            }
            if let Some(way) = root.own.as_ref().and_then(|kind| self.way(kind)) {
                if let Err(e) = self.leave_own(&root, &*way, root.made, |_| FolderState::Lost) {
                    self.tell(crate::Heard::Trouble(e));
                }
                continue;
            }
            if root.made && root.own.is_none() && self.is_it(&root)?.is_ok() {
                let done = self.finish(&root).and_then(|()| self.empty(&root));
                // Whatever is wrong with that disk does not keep the rest here.
                if let Err(e) = done {
                    self.tell(crate::Heard::Trouble(e));
                }
            }
            self.let_folder_go(&root, FolderState::Lost)?;
        }
        Ok(())
    }
}

/// What is in our file at the top of a folder.
#[derive(Serialize, Deserialize)]
struct Mark {
    about: String,
    mark: String,
    device: String,
}

/// Writes down that a node has a folder of its own, from now on.
fn add_root(tx: &Tx<'_>, node: &NodeId, path: &Path, how: Connect) -> Result<i64> {
    let sql = "INSERT INTO folders (node, path, made, mark, state)
               VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id";
    let text = path
        .to_str()
        .ok_or_else(|| refused("the path is not text"))?;
    let values: [&dyn rusqlite::ToSql; 5] = [
        &node.as_str(),
        &text,
        &(how == Connect::Made),
        &nodes::random_id(tx)?,
        &serde_json::to_string(&FolderState::New)?,
    ];
    let id = one(tx, sql, &values, |r| Ok(r.get::<_, i64>(0)?))?;
    id.ok_or_else(|| Error::broken("a folder without a number"))
}

fn refused(why: impl Into<String>) -> nbk_core::Error {
    nbk_core::Error::refused(why)
}

impl Device {
    /// Keeps a node and a folder on this computer in step, from now on. If the node is
    /// in another one that has a folder here, it is left out there. Everything
    /// in the node comes to the folder, and everything in the folder goes to the
    /// node. What is in both and the same stays as it is. What has the same name
    /// and is different is kept twice.
    pub fn connect(&self, node: &Target, path: &Path, how: Connect) -> nbk_core::Result<i64> {
        self.it.may_show()?;
        let it = &self.it;
        let node = it.learn(node)?;
        if how == Connect::Made {
            std::fs::create_dir_all(path).map_err(|e| Error::io(path, &e))?;
        }
        let path = path.canonicalize().map_err(|e| Error::io(path, &e))?;
        self.may_connect(&path)?;
        let id = it.save(|tx| {
            let mut found = nodes::get(tx, &node)?;
            let own = it.way(&found.kind).map(|_| found.kind.clone());
            if !found.holds && own.is_none() {
                let why = format!("{} is not a folder", found.name);
                return Err(refused(why).into());
            }
            // It can be in a node that has a folder already, or have one in it. Each is
            // only in its own then. What is on the disk somewhere already is not taken
            // out of there under people's hands.
            for other in roots(tx)?
                .into_iter()
                .filter(|other| !other.state.is_over())
            {
                let there = row(tx, other.id, &node)?.is_some_and(|row| row.parent.is_some());
                if other.node == node || there {
                    let why = format!("it is already at {}", other.path.display());
                    return Err(refused(why).into());
                }
            }
            let id = add_root(tx, &node, &path, how)?;
            if own.is_some() {
                let sql = "UPDATE folders SET own = ?2 WHERE id = ?1";
                run(tx, sql, &[&id, &own])?;
            }
            found.chosen = true;
            found.store(tx)?;
            nodes::settle(tx, &node)?;
            Ok(id)
        })?;
        let own = it.db.read(|c| root(c, id))?.and_then(|root| root.own);
        let new = Tended {
            own: own.map(|_| node),
            ..Tended::default()
        };
        it.tended().insert(id, new);
        it.ring();
        Ok(id)
    }

    /// Makes a node from a folder that somebody has already, and keeps the two in
    /// step. The folder stays where it is. Without a name it gets the one of the folder,
    /// or one like it if there is one already. If a name is given, it is that or nothing.
    pub fn bring(&self, path: &Path, into: &Target, name: Option<&str>) -> nbk_core::Result<i64> {
        self.it.may_show()?;
        let path = path.canonicalize().map_err(|e| Error::io(path, &e))?;
        self.may_connect(&path)?;
        let own = path.file_name().map(names::name_for_node);
        let rename = name.is_none();
        let name = match (name, own) {
            (Some(name), _) => name.to_owned(),
            (None, Some(Ok(name))) => name,
            (None, _) => return Err(nbk_core::Error::bad_input("name", "is required")),
        };
        // The connection comes first. If the node did, it could be put into another
        // folder that it is in, before anybody knows that it has one of its own.
        let it = &self.it;
        let node = it.db.read(nodes::new_id)?;
        let id = it.save(|tx| add_root(tx, &node, &path, Connect::Existing))?;
        let create = op::Create {
            r#in: into.clone(),
            id: Some(node.clone()),
            name,
            kind: Some(self.it.settings.folder.clone()),
            input: Default::default(),
            text: None,
            blob: None,
            rename,
            dated: None,
        };
        if let Err(e) = self.run(nbk_core::Request::from(op::Op::from(create))) {
            it.save(|tx| run(tx, "DELETE FROM folders WHERE id = ?1", &[&id]))?;
            return Err(e);
        }
        it.save(|tx| {
            // It can be somebody else's by now, who made the same a moment before.
            let node = nodes::resolve(tx, &node)?;
            let mut made = nodes::get(tx, &node)?;
            made.chosen = true;
            made.store(tx)?;
            nodes::settle(tx, &node)
        })?;
        it.tended().insert(id, Tended::default());
        it.ring();
        Ok(id)
    }

    /// Whether a folder can be kept in step at all.
    fn may_connect(&self, path: &Path) -> nbk_core::Result<()> {
        if !path.is_dir() {
            return Err(refused(format!("{} is not a folder", path.display())));
        }
        #[allow(deprecated, reason = "right on every system since Rust 1.85")]
        let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
        if path.parent().is_none() || home.as_deref().is_some_and(|home| home.starts_with(path)) {
            return Err(refused(
                "this holds a whole computer. Choose a folder in it",
            ));
        }
        if path.join(".git").exists() {
            return Err(refused("this is a Git repository, which Git keeps in step"));
        }
        let own = self.it.place.canonicalize();
        let own = own.unwrap_or_else(|_| self.it.place.clone());
        if own.starts_with(path) || path.starts_with(&own) {
            return Err(refused("this is where node.black keeps its own files"));
        }
        for other in self.it.db.read(roots)? {
            if other.path.starts_with(path) || path.starts_with(&other.path) {
                let why = format!("{} is already kept in step", other.path.display());
                return Err(refused(why));
            }
        }
        Ok(())
    }

    /// Takes a folder off this computer. What was changed in it goes out first, which
    /// can take until there is a connection. Then every file goes that the server
    /// has just as it is here, and the rest stays. Until then it is
    /// [leaving](FolderState::Leaving), and after that [put
    /// away](FolderState::PutAway).
    pub fn put_away(&self, folder: i64) -> nbk_core::Result<()> {
        self.it.may_show()?;
        self.it.save(|tx| {
            let Some(root) = root(tx, folder)? else {
                return Err(nbk_core::Error::not_found("the folder").into());
            };
            run(
                tx,
                "UPDATE folders SET leaving = 1 WHERE id = ?1",
                &[&folder],
            )?;
            // It is not always synced any more either.
            if let Some(mut node) = find(tx, &root.node)? {
                node.chosen = false;
                node.store(tx)?;
                nodes::let_rest(tx, &root.node)?;
            }
            Ok(())
        })?;
        if let Some(one) = self.it.tended().get_mut(&folder) {
            one.stop = true;
        }
        self.look_now(folder);
        Ok(())
    }

    /// Stops keeping a folder in step. Both sides stay as they are.
    ///
    /// Something inside another folder that has [a way of its own](crate::OwnWay), and
    /// was put away or removed from the disk, comes again after this.
    pub fn disconnect(&self, folder: i64) -> nbk_core::Result<()> {
        let it = &self.it;
        let root = it.db.read(|c| root(c, folder))?;
        it.save(|tx| {
            // With what came along with it.
            run(
                tx,
                "DELETE FROM folders WHERE id = ?1 OR inside = ?1",
                &[&folder],
            )?;
            run(tx, "DELETE FROM problems WHERE folder = ?1", &[&folder])?;
            forget_files(tx, ALL_FILES, &[&folder]).map(|_| ())
        })?;
        let inside = it.tended().remove(&folder).is_some();
        if inside {
            // Whoever is at one of those hears that it is over.
            let left: HashSet<i64> = it.db.read(roots)?.into_iter().map(|one| one.id).collect();
            it.tended().retain(|id, _| left.contains(id));
        }
        // It may belong into another folder now.
        it.stir_all();
        if let Some(root) = root.filter(|root| root.own.is_none()) {
            // If this does not work, a hidden folder of ours stays behind.
            let _ = std::fs::remove_file(root.path.join(OURS).join("folder.json"));
            let _ = std::fs::remove_dir(root.path.join(OURS).join("new"));
            let _ = std::fs::remove_dir(root.path.join(OURS));
            if root.made {
                // Only works if there is nothing in it.
                let _ = std::fs::remove_dir(&root.path);
            }
        }
        Ok(())
    }

    /// Somebody moved a folder on this computer, and says where it is now.
    pub fn moved(&self, folder: i64, path: &Path) -> nbk_core::Result<()> {
        self.it.may_show()?;
        let path = path.canonicalize().map_err(|e| Error::io(path, &e))?;
        let text = path
            .to_str()
            .ok_or_else(|| refused("the path is not text"))?;
        self.it.save(|tx| {
            let sql = "UPDATE folders SET path = ?2 WHERE id = ?1";
            run(tx, sql, &[&folder, &text])?;
            Ok(())
        })?;
        self.look_now(folder);
        Ok(())
    }

    /// Answers a folder that [asks](FolderState::Asks).
    pub fn decide(&self, folder: i64, decision: Decision) -> nbk_core::Result<()> {
        self.it.may_show()?;
        if decision == Decision::PutBack {
            self.it.put_back(folder)?;
        } else if let Some(one) = self.it.tended().get_mut(&folder) {
            one.may_go = true;
        }
        self.look_now(folder);
        Ok(())
    }

    /// Looks at a folder on this computer now, without waiting for its turn.
    pub fn look_now(&self, folder: i64) {
        if let Some(one) = self.it.tended().get_mut(&folder) {
            one.look_at = Duration::ZERO;
            one.put = true;
        }
        self.it.ring();
    }

    /// Every folder on this computer that is kept in step.
    pub fn folders(&self) -> nbk_core::Result<Vec<Folder>> {
        self.it.may_show()?;
        // What is only known while the program runs.
        let now: HashMap<i64, (Option<own::OwnState>, usize, bool)> = {
            let tended = self.it.tended();
            let now = tended.iter();
            now.map(|(id, one)| (*id, (one.said.clone(), one.unread, one.looked)))
                .collect()
        };
        let all = self.it.db.read(|c| {
            let mut out = Vec::new();
            for root in roots(c)? {
                let node = find(c, &root.node)?;
                let (said, unread, looked) = now.get(&root.id).cloned().unwrap_or_default();
                out.push(Folder {
                    id: root.id,
                    name: node.map(|node| node.name).unwrap_or_default(),
                    left: left(c, &root)? + unread,
                    unread,
                    // Whoever looks after it by itself says how it stands.
                    looked: looked || root.own.is_some(),
                    problems: problems(c, root.id, 1000)?,
                    own: root
                        .own
                        .as_ref()
                        .map(|_| said.or_else(|| root.said.clone()).unwrap_or_default()),
                    inside: root.inside,
                    node: root.node,
                    path: root.path,
                    made: root.made,
                    state: match root.state {
                        FolderState::Fine if root.leaving => FolderState::Leaving,
                        state => state,
                    },
                });
            }
            Ok(out)
        })?;
        Ok(all)
    }
}
