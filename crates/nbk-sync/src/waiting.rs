//! What was changed here and waits to go out.
//!
//! Each change is one row, in the order they were made, with the ID it is sent
//! with. A row goes away in the same step that writes down the server's answer.
//! So if the program ends in between, it is sent again with the same ID, and the
//! server knows that it was done.

use crate::Result;
use crate::db::{Tx, all, maybe_id, one, run};
use nbk_core::{NodeId, Rev, Time, name_key};
use nbk_driver::{Change, Fields, Value};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// One change that waits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wait {
    pub seq: i64,
    pub request: String,
    /// The node it is about, if it is about one.
    pub node: Option<NodeId>,
    /// The folder it puts it in.
    pub into: Option<NodeId>,
    pub what: What,
    /// When, by the clock of this device.
    pub at: Time,
    /// When, in the order of what happens on this device.
    pub tick: i64,
    /// Why the server does not take it, if it stays here all the same.
    pub stuck: Option<nbk_core::Error>,
    /// Whether what it brings was written before the server was put back from a
    /// backup, see `older`.
    pub before: bool,
}

/// What a change does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum What {
    /// Makes a node.
    Make {
        name: String,
        /// The kind it is shown as here.
        kind: String,
        /// Whether to say the kind, or to let the server choose by the name.
        say_kind: bool,
        input: Fields,
        holds: bool,
        hash: Option<String>,
        bytes: Option<u64>,
        /// What of this was done here and never sent, see `older`.
        #[serde(default, skip_serializing_if = "Unsent::is_nothing")]
        unsent: Unsent,
    },
    /// Replaces contents.
    Write {
        hash: String,
        bytes: u64,
        /// What was there when somebody started to change it.
        on: Option<String>,
    },
    /// Moves or renames. What is `None` stays.
    Move {
        name: Option<String>,
        /// Where it was, for keeping the order of names.
        was: Option<(NodeId, String)>,
    },
    /// Puts something in the trash.
    Trash {
        /// The contents that were thrown away, to notice if they are not the
        /// same any more.
        on: Option<String>,
        was: Option<(NodeId, String)>,
    },
    /// Changes records.
    Merge {
        base: Rev,
        changes: Vec<Change>,
        /// They were on the server before it was put back, see `older`. Only the ones
        /// that nobody touched since `base` go out.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
    },
    /// Any other operation that may wait, as it is.
    Ask { op: String, input: Value },
}

/// Something is made again that the server lost, and was changed here before that
/// was known. If somebody else makes it first, these changes still have to go out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Unsent {
    /// The contents are a change to these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// It was moved to this place, or got this name.
    #[serde(default)]
    pub moved: bool,
}

impl Unsent {
    fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

impl Wait {
    /// The contents that have to be on the server before this.
    pub fn contents(&self) -> Option<(&str, u64)> {
        match &self.what {
            What::Make { hash, bytes, .. } => Some((hash.as_deref()?, bytes.unwrap_or_default())),
            What::Write { hash, bytes, .. } => Some((hash, *bytes)),
            _ => None,
        }
    }

    /// The hashes of everything that this needs and that may be nowhere else: its
    /// contents, and the files that records or an action mention. Some may be the
    /// hash of something else entirely, which does no harm.
    pub fn mentions(&self) -> Vec<String> {
        let mut found = Vec::new();
        match &self.what {
            What::Merge { changes, .. } => {
                for change in changes {
                    if let Change::Put(it) | Change::Patch(it) = change {
                        it.fields.values().for_each(|v| hashes(v, &mut found));
                    }
                }
            }
            What::Ask { input, .. } => hashes(input, &mut found),
            _ => found.extend(self.contents().map(|(hash, _)| hash.to_owned())),
        }
        found
    }

    /// Everything that no other change may touch while this one is on its way,
    /// and that what comes later has to wait for.
    pub fn takes(&self) -> Vec<Slot> {
        let mut out = Vec::new();
        out.extend(self.node.clone().map(Slot::Node));
        let place = |folder: &NodeId, name: &str| Slot::Name(folder.clone(), name_key(name));
        match (&self.what, &self.into) {
            (What::Make { name, .. }, Some(into)) => out.push(place(into, name)),
            (
                What::Move {
                    name,
                    was: Some((from, old)),
                },
                into,
            ) => {
                out.push(place(from, old));
                let into = into.as_ref().unwrap_or(from);
                out.push(place(into, name.as_ref().unwrap_or(old)));
            }
            (What::Trash { was, .. }, _) => {
                out.extend(was.iter().map(|(from, old)| place(from, old)));
            }
            _ => {}
        }
        out
    }

    /// Whether this can move or remove other nodes along with its own, so that it
    /// has to be alone.
    pub fn is_large(&self) -> bool {
        matches!(self.what, What::Move { .. } | What::Trash { .. })
    }
}

/// Something that only one change at a time may touch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    Node(NodeId),
    Name(NodeId, String),
}

/// Everything in a value that can be the hash of some contents.
pub(crate) fn hashes(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) if crate::cache::is_hash(text) => out.push(text.clone()),
        Value::Array(all) => all.iter().for_each(|one| hashes(one, out)),
        Value::Object(all) => all.values().for_each(|one| hashes(one, out)),
        _ => {}
    }
}

const COLUMNS: &str = "seq, request, node, into_, what, at, tick, stuck, before";

fn read(r: &rusqlite::Row<'_>) -> Result<Wait> {
    let stuck: Option<String> = r.get(7)?;
    Ok(Wait {
        seq: r.get(0)?,
        request: r.get(1)?,
        node: maybe_id(r, 2)?,
        into: maybe_id(r, 3)?,
        what: serde_json::from_str(&r.get::<_, String>(4)?)?,
        at: r.get(5)?,
        tick: r.get(6)?,
        stuck: stuck.map(|text| serde_json::from_str(&text)).transpose()?,
        before: r.get(8)?,
    })
}

/// Adds a change at the end.
pub(crate) fn add(
    tx: &Tx<'_>,
    request: Option<String>,
    node: Option<&NodeId>,
    into: Option<&NodeId>,
    what: &What,
    at: Time,
) -> Result<i64> {
    let request = match request {
        Some(request) => request,
        None => crate::nodes::random_id(tx)?,
    };
    let tick = tx.tick()?;
    // Whoever does this may not know yet that the server was put back.
    let sql = "INSERT INTO waiting (request, node, into_, what, at, tick, before)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6,
                 EXISTS (SELECT 1 FROM nodes WHERE id IN (?2, ?3) AND before = 1))
               RETURNING seq";
    let mut add = tx.prepare_cached(sql)?;
    let seq = add.query_row(
        rusqlite::params![
            request,
            node.map(NodeId::as_str),
            into.map(NodeId::as_str),
            serde_json::to_string(what)?,
            at,
            tick
        ],
        |r| r.get(0),
    )?;
    note_records(tx, seq, node, what)?;
    Ok(seq)
}

/// What a change brings is from before the server was put back.
pub(crate) fn is_from_before(tx: &Tx<'_>, seq: i64) -> Result<()> {
    run(tx, "UPDATE waiting SET before = 1 WHERE seq = ?1", &[&seq])?;
    Ok(())
}

/// Remembers which records a change is about.
fn note_records(tx: &Tx<'_>, seq: i64, node: Option<&NodeId>, what: &What) -> Result<()> {
    run(tx, "DELETE FROM waiting_records WHERE seq = ?1", &[&seq])?;
    let (Some(node), What::Merge { changes, .. }) = (node, what) else {
        return Ok(());
    };
    let sql = "INSERT OR IGNORE INTO waiting_records (node, kind, id, seq)
               VALUES (?1, ?2, ?3, ?4)";
    for change in changes {
        if let Some((kind, id)) = record_of(change) {
            run(tx, sql, &[&node.as_str(), &kind, &id, &seq])?;
        }
    }
    Ok(())
}

/// The record a change is about.
pub(crate) fn record_of(change: &Change) -> Option<(&str, &str)> {
    match change {
        Change::Put(record) | Change::Patch(record) => Some((&record.kind, &record.id)),
        Change::Remove { kind, id } => Some((kind, id)),
        Change::Contents(_) => None,
    }
}

/// Lets a change wait until everything that waits now is done.
pub(crate) fn put_last(tx: &Tx<'_>, wait: &Wait) -> Result<()> {
    let sql = "UPDATE waiting SET seq = (SELECT max(seq) + 1 FROM waiting) WHERE seq = ?1";
    run(tx, sql, &[&wait.seq])?;
    Ok(())
}

/// Writes a change down again after something about it is different.
pub(crate) fn store(tx: &Tx<'_>, wait: &Wait) -> Result<()> {
    let sql = "UPDATE waiting SET node = ?2, into_ = ?3, what = ?4, stuck = ?5, request = ?6
               WHERE seq = ?1";
    let stuck = wait.stuck.as_ref().map(serde_json::to_string);
    let values: [&dyn rusqlite::ToSql; 6] = [
        &wait.seq,
        &wait.node.as_ref().map(NodeId::as_str),
        &wait.into.as_ref().map(NodeId::as_str),
        &serde_json::to_string(&wait.what)?,
        &stuck.transpose()?,
        &wait.request,
    ];
    run(tx, sql, &values)?;
    note_records(tx, wait.seq, wait.node.as_ref(), &wait.what)
}

/// Takes a change off the list.
pub(crate) fn remove(tx: &Tx<'_>, seq: i64) -> Result<()> {
    run(tx, "DELETE FROM waiting WHERE seq = ?1", &[&seq])?;
    run(tx, "DELETE FROM waiting_records WHERE seq = ?1", &[&seq])?;
    Ok(())
}

/// One change, if it still waits.
pub(crate) fn find(conn: &Connection, seq: i64) -> Result<Option<Wait>> {
    let sql = format!("SELECT {COLUMNS} FROM waiting WHERE seq = ?1");
    one(conn, &sql, &[&seq], read)
}

/// Every change about a node, in order.
pub(crate) fn of_node(conn: &Connection, node: &NodeId) -> Result<Vec<Wait>> {
    let sql = format!("SELECT {COLUMNS} FROM waiting WHERE node = ?1 ORDER BY seq");
    all(conn, &sql, &[&node.as_str()], read)
}

/// Every change that puts something in a folder, in order.
pub(crate) fn into(conn: &Connection, folder: &NodeId) -> Result<Vec<Wait>> {
    let sql = format!("SELECT {COLUMNS} FROM waiting WHERE into_ = ?1 ORDER BY seq");
    all(conn, &sql, &[&folder.as_str()], read)
}

/// Every change to a record, in order.
pub(crate) fn of_record(
    conn: &Connection,
    node: &NodeId,
    kind: &str,
    id: &str,
) -> Result<Vec<Wait>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM waiting JOIN waiting_records USING (seq)
         WHERE waiting_records.node = ?1 AND waiting_records.kind = ?2 AND id = ?3 ORDER BY seq"
    );
    let sql = sql.replace(
        "SELECT seq, request, node,",
        "SELECT seq, request, waiting.node,",
    );
    all(conn, &sql, &[&node.as_str(), &kind, &id], read)
}

/// All of them, in order.
pub(crate) fn everything(conn: &Connection) -> Result<Vec<Wait>> {
    let sql = format!("SELECT {COLUMNS} FROM waiting ORDER BY seq");
    all(conn, &sql, &[], read)
}

/// Every change that does not go out for now, by number, with the reason: its own, or
/// that of something it depends on. See [`next`].
pub(crate) fn held_up(conn: &Connection) -> Result<HashMap<i64, nbk_core::Error>> {
    let all = everything(conn)?;
    let mut nodes: HashMap<NodeId, nbk_core::Error> = HashMap::new();
    let mut out = HashMap::new();
    loop {
        let before = out.len();
        for wait in &all {
            let mut on = [&wait.node, &wait.into].into_iter().flatten();
            let on = on.find_map(|id| nodes.get(id));
            let Some(why) = wait.stuck.as_ref().or(on).cloned() else {
                continue;
            };
            nodes.extend(wait.node.clone().map(|id| (id, why.clone())));
            out.insert(wait.seq, why);
        }
        // A folder can come later in the list than what goes into it.
        if out.len() == before {
            return Ok(out);
        }
    }
}

/// The next change that can go out now. `taken` is what the ones on their way
/// touch, and `alone` says that one of those has to be alone.
///
/// The order is kept wherever it matters: for one node, for one name in a folder,
/// and around everything that moves or removes more than itself.
pub(crate) fn next(
    conn: &Connection,
    busy: &HashSet<i64>,
    mut taken: HashSet<Slot>,
    alone: bool,
    later: impl Fn(i64) -> bool,
) -> Result<Option<Wait>> {
    if alone {
        return Ok(None);
    }
    let sql = format!("SELECT {COLUMNS} FROM waiting ORDER BY seq");
    let mut find = conn.prepare_cached(&sql)?;
    let mut found = find.query([])?;
    let mut first = busy.is_empty();
    // What the server does not take holds up what depends on it, and nothing
    // else. The same goes for something in a folder that is not there yet. That
    // can come later in the list, if it had to be made again.
    let mut held: HashSet<Slot> = HashSet::new();
    while let Some(row) = found.next()? {
        let wait = read(row)?;
        if busy.contains(&wait.seq) {
            continue;
        }
        let takes = wait.takes();
        let folder = match &wait.into {
            Some(into) => crate::nodes::find(conn, into)?.is_none_or(|n| n.told.is_some()),
            None => true,
        };
        let needs = wait.into.clone().map(Slot::Node);
        let touches = |slots: &HashSet<Slot>| takes.iter().chain(&needs).any(|s| slots.contains(s));
        if wait.stuck.is_some() || !folder || touches(&held) {
            // Not its name. That is only there to keep the order.
            held.extend(takes.into_iter().filter(|s| matches!(s, Slot::Node(_))));
            continue;
        }
        let free = !touches(&taken);
        if free && (first || !wait.is_large()) && !later(wait.seq) {
            return Ok(Some(wait));
        }
        if wait.is_large() {
            return Ok(None);
        }
        first = false;
        taken.extend(takes);
    }
    Ok(None)
}
