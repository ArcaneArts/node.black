//! The server was put back from a backup.
//!
//! Then it has forgotten what happened since, and counts from there again. So
//! what it told us before is worth nothing any more, and what it does not know
//! may be only on this device. Nobody is asked, and nothing is lost:
//!
//! - Everything the server has is right about its name and its place.
//! - Contents that are different there and here are kept side by side. The second
//!   one has the same name on every device, so there is only one of it.
//! - What the server does not have is made again, with the same ID. So links to it
//!   still work, and the next device finds it there.
//! - Records that are missing go back in. Of one that is different, the server's
//!   stays, and ours is in the list of notes.
//!
//! Until a node was asked for again, nothing about it is sent.
//!
//! The server also forgot who lost access since. Whoever that was gets in again, and
//! must not see what was written when they could not. So with each answer it says
//! whether somebody may have lost access, and we remember the last time. If it does
//! not know that change any more, everything from before stays here, in its place
//! and with the reason, until a person looked at who can open what and says that it
//! may go: see [`stays`].

use crate::clash::{self, Here};
use crate::db::{Tx, all, one, run};
use crate::nodes::{self, Node, find, is_near, todo};
use crate::waiting::{self, Unsent, Wait, What};
use crate::{NoPlace, Note, Result, about, records};
use nbk_core::{Level, NodeId, Rev};
use nbk_driver::{Change, Fields, Kind, Record, SyncWay};
use rusqlite::Connection;
use std::collections::HashSet;

/// What a second version from before is called: `plan (before the restore).md`.
const BEFORE: &str = "before the restore";

/// How many records are sent in one change.
const MOST: usize = 200;

/// Notes that what the server said so far is from before it was put back: all of
/// it, or only what is not in the changes yet that we heard of.
pub(crate) fn start_over(tx: &Tx<'_>, here: &Here, all_of_it: bool, held: bool) -> Result<()> {
    // Of what is closed to us there is only a name. What we were about to make may be
    // there without us knowing, with something in it.
    let sql = "UPDATE nodes SET before = 1
               WHERE told IS NULL OR (json_extract(told, '$.level') IS NOT NULL
                 AND (?1 OR told_at > (SELECT sure FROM about)))";
    let doubts = run(tx, sql, &[&all_of_it])?;
    let sql = "SELECT sent > sure FROM about";
    let sent = one(tx, sql, &[], |r| Ok(r.get::<_, bool>(0)?))?;
    // Perhaps it is not closed to us any more, and nobody would tell us.
    let sql = "SELECT count(*) > 0 FROM nodes, about WHERE json_extract(told, '$.level') IS NULL
                 AND told IS NOT NULL AND told_at > sure";
    let closed = one(tx, sql, &[], |r| Ok(r.get::<_, bool>(0)?))?;
    if doubts == 0 && sent != Some(true) && closed != Some(true) && !all_of_it {
        return Ok(());
    }
    about::set_again(tx, true)?;
    if held {
        about::set_held(tx, true)?;
    }
    run(tx, "UPDATE waiting SET before = 1", &[])?;
    let sql = "SELECT DISTINCT node FROM records_before JOIN nodes ON nodes.id = node
               WHERE nodes.before = 1";
    for id in all(tx, sql, &[], |r| crate::db::id(r, 0))? {
        keep_the_newer(tx, here, &id)?;
    }
    let sql = "INSERT OR IGNORE INTO records_before (node, kind, id, fields)
               SELECT node, records.kind, records.id, iif(same, fields, records.told) AS had
               FROM records JOIN nodes ON nodes.id = records.node
               WHERE nodes.before = 1 AND had IS NOT NULL";
    run(tx, sql, &[])?;
    let sql = "INSERT OR IGNORE INTO todo (what, node)
               SELECT 'records', id FROM nodes WHERE before = 1 AND
                 (have > 0 OR id IN (SELECT node FROM records_before))";
    run(tx, sql, &[])?;
    let sql = "UPDATE nodes SET have = 0 WHERE before = 1 AND have > 0";
    run(tx, sql, &[])?;
    // Contents that it had before are not safe there any more.
    run(tx, "DELETE FROM versions", &[])?;
    let sql = "INSERT OR IGNORE INTO versions (hash)
               SELECT json_extract(told, '$.hash') FROM nodes
               WHERE before = 0 AND json_extract(told, '$.hash') IS NOT NULL";
    run(tx, sql, &[])?;
    // What others put in our folders is not in any list of changes.
    let sql = "INSERT OR IGNORE INTO todo (what, node)
               SELECT 'look', id FROM nodes WHERE told IS NOT NULL AND listed = 1";
    run(tx, sql, &[])?;
    for mut wait in waiting::everything(tx)? {
        // No revision that somebody saw means anything now. From here, all that is
        // there counts as news.
        if let (Some(id), What::Merge { base, .. }) = (&wait.node, &mut wait.what)
            && find(tx, id)?.is_some_and(|node| node.before)
        {
            *base = 0;
            waiting::store(tx, &wait)?;
        }
    }
    Ok(())
}

/// Whether a change stays here for now, because of who may see it, see above. Only
/// what is taken away can go.
pub(crate) fn stays(conn: &Connection, wait: &Wait) -> Result<bool> {
    let brings = !matches!(wait.what, What::Trash { .. });
    let lets = broken!("shows what is from before to whoever got in again");
    Ok(wait.before && brings && about::held(conn)? && !lets)
}

/// Why, for people.
pub(crate) fn why_it_stays() -> nbk_core::Error {
    nbk_core::Error::refused(
        "the server was put back from a backup. Somebody may have access again who had lost it \
         since, so this stays here until you say that it may go back",
    )
}

/// While something has to stay, whatever is made out of it does too.
pub(crate) fn carries(tx: &Tx<'_>, seq: i64) -> Result<()> {
    match about::held(tx)? {
        true => waiting::is_from_before(tx, seq),
        false => Ok(()),
    }
}

/// Once nothing is left from before, nothing has to stay any more.
pub(crate) fn is_over(tx: &Tx<'_>) -> Result<()> {
    let sql = "UPDATE about SET held = 0 WHERE held = 1
                 AND NOT EXISTS (SELECT 1 FROM waiting WHERE before = 1)
                 AND NOT EXISTS (SELECT 1 FROM nodes WHERE before = 1 AND told IS NOT NULL)
                 AND NOT EXISTS (SELECT 1 FROM records_before)";
    run(tx, sql, &[])?;
    Ok(())
}

/// What has to be asked of the server again before a change can go out.
#[derive(Debug, PartialEq)]
pub(crate) enum First {
    Node(NodeId),
    Records(NodeId),
}

/// See [`First`]. Nothing, unless the server was put back.
pub(crate) fn ask_first(conn: &Connection, wait: &Wait) -> Result<Option<First>> {
    for id in [&wait.node, &wait.into].into_iter().flatten() {
        if find(conn, id)?.is_some_and(|node| node.before && node.told.is_some()) {
            return Ok(Some(First::Node(id.clone())));
        }
    }
    if let (Some(id), What::Merge { .. }) = (&wait.node, &wait.what)
        && find(conn, id)?.is_some_and(|node| node.told.is_some())
        && has_records(conn, id)?
    {
        return Ok(Some(First::Records(id.clone())));
    }
    Ok(None)
}

/// Whether somebody here threw a node away, or a folder it is in.
fn is_thrown(conn: &Connection, id: &NodeId) -> Result<bool> {
    for above in nodes::way_up(conn, id)? {
        let waits = waiting::of_node(conn, &above.id)?;
        if waits.iter().any(|w| matches!(w.what, What::Trash { .. })) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether records from before still have to be compared.
pub(crate) fn has_records(conn: &Connection, node: &NodeId) -> Result<bool> {
    let sql = "SELECT 1 FROM records_before WHERE node = ?1";
    Ok(one(conn, sql, &[&node.as_str()], |_| Ok(()))?.is_some())
}

/// The server has a node that we were about to make, because another device was
/// faster, or because we did and the answer got lost. Gives the contents it would
/// have got. If they are a change that nobody sent yet, they still are.
pub(crate) fn made_there(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<Option<(String, u64)>> {
    let mut ours = None;
    let waits = waiting::of_node(tx, id)?;
    let makes = |wait: &Wait| matches!(wait.what, What::Make { .. });
    if !waits.iter().any(makes) {
        return Ok(None);
    }
    let thrown = waits.iter().any(|w| matches!(w.what, What::Trash { .. }));
    // In the same order as before: where it goes, its contents, and all the rest.
    for wait in waits {
        waiting::remove(tx, wait.seq)?;
        let What::Make {
            name,
            hash,
            bytes,
            unsent,
            ..
        } = wait.what
        else {
            again(tx, id, &wait)?;
            continue;
        };
        // Not on its way to the trash, and not into a folder that is closed to us by now:
        // it never could.
        let open = match &wait.into {
            Some(into) => find(tx, into)?.is_some_and(|folder| !folder.is_closed()),
            None => true,
        };
        if unsent.moved && open && !thrown {
            let (name, was) = (Some(name), None);
            let what = What::Move { name, was };
            let seq = waiting::add(tx, None, Some(id), wait.into.as_ref(), &what, here.now)?;
            carries(tx, seq)?;
        }
        let bytes = bytes.unwrap_or_default();
        match (hash, unsent.on) {
            (Some(hash), Some(on)) => {
                let on = Some(on);
                let what = What::Write { hash, bytes, on };
                let seq = waiting::add(tx, None, Some(id), None, &what, here.now)?;
                carries(tx, seq)?;
            }
            (hash, _) => ours = hash.map(|hash| (hash, bytes)),
        }
    }
    Ok(ours)
}

/// Puts a change at the end of the list once more, as it was.
fn again(tx: &Tx<'_>, id: &NodeId, wait: &Wait) -> Result<()> {
    let (request, into) = (Some(wait.request.clone()), wait.into.as_ref());
    let seq = waiting::add(tx, request, Some(id), into, &wait.what, wait.at)?;
    match wait.before {
        true => waiting::is_from_before(tx, seq),
        false => Ok(()),
    }
}

/// Whether a change brings these contents, or was written on top of them.
fn goes_on(wait: &Wait, hash: &String) -> bool {
    match &wait.what {
        What::Make { hash: its, .. } => its.as_ref() == Some(hash),
        What::Write { hash: its, on, .. } => its == hash || on.as_ref() == Some(hash),
        _ => false,
    }
}

/// The server has a node that we knew from before, when it had these contents. If
/// it has others now, these may be only here.
pub(crate) fn keep_ours(
    tx: &Tx<'_>,
    here: &Here,
    id: &NodeId,
    (hash, bytes): &(String, u64),
) -> Result<()> {
    let Some(node) = find(tx, id)? else {
        return Ok(());
    };
    let Some(told) = &node.told else {
        return Ok(());
    };
    // What we wrote on top of it goes beside the server's by itself, and what we
    // threw away does not have to come back. Something that was written on another
    // version, such as in a file on the disk, says nothing about this one.
    let wrote = waiting::of_node(tx, id)?;
    let any = broken!("takes any version of ours for all of them");
    if told.hash.as_ref() == Some(hash)
        || !is_near(tx, hash)?
        || wrote
            .iter()
            .any(|wait| goes_on(wait, hash) || any && wait.contents().is_some())
        || is_thrown(tx, id)?
        || broken!("lets a restored server take what is only here")
    {
        return Ok(());
    }
    let bytes = *bytes;
    let Some(folder) = place_for(tx, here, &node)? else {
        return keep_in_a_note(tx, here, &node, hash, bytes);
    };
    // Somebody else threw it away, and never saw ours. So that comes back.
    let trashed = told.trashed.is_some();
    if told.hash.is_none() && !trashed {
        let hash = hash.clone();
        let what = What::Write {
            hash,
            bytes,
            on: None,
        };
        let seq = waiting::add(tx, None, Some(id), None, &what, here.now)?;
        carries(tx, seq)?;
        return nodes::refresh(tx, id);
    }
    let name = match trashed {
        true => node.name.clone(),
        false => clash::name_with(&node.name, BEFORE),
    };
    let there = nodes::named(tx, &folder, &name)?;
    if there.iter().any(|one| one.hash.as_ref() == Some(hash)) {
        return Ok(()); // From another device.
    }
    let make = What::Make {
        name: name.clone(),
        kind: node.kind.clone(),
        say_kind: true,
        input: Fields::new(),
        holds: false,
        hash: Some(hash.clone()),
        bytes: Some(bytes),
        unsent: Unsent::default(),
    };
    let copy = nodes::new_id(tx)?;
    let seq = waiting::add(tx, None, Some(&copy), Some(&folder), &make, here.now)?;
    carries(tx, seq)?;
    let mut new = Node::new(copy.clone(), Some(folder.clone()), "", "", false);
    new.used = tx.tick()?;
    nodes::rebase(tx, &mut new)?;
    nodes::settle(tx, &copy)?;
    if !trashed {
        let both = Note::BothKept {
            node: id.clone(),
            name: node.name.clone(),
            fresh: name.clone(),
        };
        clash::note(tx, here, &both)?;
    }
    clash::make_way(tx, here, &folder, &name)
}

/// The server does not know a node that it told us about before it was put back.
/// Makes it again from what is here, or lets go of it if there is nothing. Does
/// nothing if that is already waiting.
pub(crate) fn make_again(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    let node = nodes::get(tx, id)?;
    if node.told.is_none() {
        return Ok(());
    }
    // What is in it is asked for by itself, and finds this again.
    for child in nodes::told_children(tx, id)? {
        todo(tx, "check", &child)?;
    }
    // Only what was thrown away here may go without a word.
    let trashed = node
        .told
        .as_ref()
        .is_some_and(|told| told.trashed.is_some());
    let thrown = trashed || is_thrown(tx, id)?;
    let kind = about::kind(tx, &node.kind)?;
    if thrown || !can_make(tx, &node, kind.as_ref())? {
        return leave(tx, here, &node, thrown);
    }
    let Some(folder) = place_for(tx, here, &node)? else {
        return leave(tx, here, &node, thrown);
    };
    // It gets its last name and place at once. Every version that was written goes
    // along, and so does what was done to its records, after it is there. The
    // records themselves wait for `compare`, because another device may be faster.
    let told = node.told.as_ref();
    let mut contents = match told.and_then(|told| told.hash.clone()) {
        Some(hash) if is_near(tx, &hash)? => Some((hash, told.and_then(|told| told.bytes))),
        _ => None,
    };
    let mut unsent = Unsent::default();
    let mut later = Vec::new();
    for wait in waiting::of_node(tx, id)? {
        waiting::remove(tx, wait.seq)?;
        match &wait.what {
            What::Write { hash, bytes, on } if contents.is_none() => {
                contents = Some((hash.clone(), Some(*bytes)));
                unsent.on = on.clone();
            }
            What::Move { .. } => unsent.moved = true,
            _ => later.push(wait),
        }
    }
    let (hash, bytes) = contents.unzip();
    let make = What::Make {
        name: node.name.clone(),
        kind: node.kind.clone(),
        say_kind: true,
        input: Fields::new(),
        holds: node.holds,
        hash,
        bytes: bytes.flatten(),
        unsent,
    };
    let seq = waiting::add(tx, None, Some(id), Some(&folder), &make, here.now)?;
    carries(tx, seq)?;
    for wait in later {
        again(tx, id, &wait)?;
    }
    let mut new = node.clone();
    new.told = None;
    new.listed = new.holds;
    nodes::rebase(tx, &mut new)?;
    nodes::settle(tx, id)?;
    // Something that was to be made in it and moved out again goes right where it is
    // now. This could be in there itself, and then each would wait for the other.
    for wait in waiting::into(tx, id)? {
        if let (What::Make { .. }, Some(made)) = (&wait.what, &wait.node)
            && nodes::get(tx, made)?.parent.as_ref() != Some(id)
        {
            clash::make_it_where_it_can_be(tx, here, made)?;
        }
    }
    clash::make_way(tx, here, &folder, &node.name)
}

/// Somebody threw a node away since the server was put back, and never saw the
/// records we have of it. They stay in the list of notes.
pub(crate) fn keep_records(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    if is_thrown(tx, id)? {
        return Ok(());
    }
    let node = nodes::get(tx, id)?;
    note_had(tx, here, &node)
}

/// Puts all records of a node from before in the list of notes.
fn note_had(tx: &Tx<'_>, here: &Here, node: &Node) -> Result<()> {
    let kind = records::kind_of(tx, node)?;
    let had = take_records(tx, &node.id)?.into_iter();
    let had = had.map(|(of, id, fields)| {
        let fields = settable(kind.as_ref(), &of, fields);
        let kind = of;
        Change::Put(Record { kind, id, fields })
    });
    note_records(tx, here, node, had.collect())
}

/// The folder a node may be made in without anybody seeing it who could not
/// before. If somebody threw that away, there is a new one, as for everything that
/// was changed in it. If the server does not take the node from us by now, it
/// stays here, visible, and people can see why.
fn place_for(tx: &Tx<'_>, here: &Here, node: &Node) -> Result<Option<NodeId>> {
    let limited = node.told.as_ref().is_some_and(|told| told.limited);
    let Some(folder) = &node.parent else {
        return Ok(None);
    };
    let accounts = about::me(tx)?.is_some_and(|me| me.users.node == *folder);
    let is_open = find(tx, folder)?.is_some_and(|folder| !folder.is_closed());
    if limited || accounts || !is_open || node.level() < Some(Level::Write) {
        return Ok(None);
    }
    clash::live_folder(tx, here, folder)
}

/// Whether what is in a node is here, and an app could have made it.
fn can_make(conn: &Connection, node: &Node, kind: Option<&Kind>) -> Result<bool> {
    let told = node.told.as_ref();
    let is_link = told.is_some_and(|told| told.link.is_some());
    let Some(kind) = kind.filter(|_| !is_link) else {
        return Ok(false);
    };
    let is_empty = node.holds || told.is_none_or(|told| told.inside.is_none());
    Ok(match (&node.hash, &kind.sync) {
        (Some(hash), _) => is_near(conn, hash)?,
        (None, SyncWay::Own) => false,
        (None, SyncWay::File) => true,
        // If some are missing, whoever has them adds them.
        (None, SyncWay::Records) => is_empty || has_records(conn, &node.id)?,
    })
}

/// Lets go of a node that cannot be made again. If its contents are here, they
/// stay in the list of notes.
fn leave(tx: &Tx<'_>, here: &Here, node: &Node, thrown: bool) -> Result<()> {
    let had = node.told.as_ref().and_then(|told| told.hash.clone());
    let wrote = waiting::of_node(tx, &node.id)?;
    if let Some(hash) = had.filter(|_| !thrown)
        && !wrote.iter().any(|wait| goes_on(wait, &hash))
        && is_near(tx, &hash)?
    {
        let bytes = node.told.as_ref().and_then(|told| told.bytes);
        keep_in_a_note(tx, here, node, &hash, bytes.unwrap_or_default())?;
    }
    if !thrown {
        note_had(tx, here, node)?;
    }
    clash::let_go(tx, here, &node.id)
}

fn keep_in_a_note(tx: &Tx<'_>, here: &Here, node: &Node, hash: &str, bytes: u64) -> Result<()> {
    let kept = Note::Kept {
        why: NoPlace::Restored,
        name: clash::path(tx, node)?,
        hash: hash.to_owned(),
        bytes,
        at: here.now,
    };
    clash::note(tx, here, &kept)
}

/// Contents in the list of notes were only in a file on a disk, and somebody saved
/// over that file before we could copy it. Then there is nothing left to keep.
pub(crate) fn forget_note(tx: &Tx<'_>, hash: &str) -> Result<()> {
    if is_near(tx, hash)? {
        return Ok(());
    }
    let sql = "DELETE FROM notes WHERE json_extract(what, '$.why') = 'restored'
                 AND json_extract(what, '$.hash') = ?1";
    run(tx, sql, &[&hash])?;
    Ok(())
}

/// There are none to compare them with, and never will be.
pub(crate) fn no_records(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    let sql = "DELETE FROM records_before WHERE node = ?1";
    run(tx, sql, &[&node.as_str()])?;
    nodes::done(tx, "compare", node)
}

type Had = (String, String, Fields);

/// The records of a node from before. They are not kept for later any more.
fn take_records(tx: &Tx<'_>, node: &NodeId) -> Result<Vec<Had>> {
    let sql = "SELECT kind, id, fields FROM records_before WHERE node = ?1 ORDER BY kind, id";
    let had = all(tx, sql, &[&node.as_str()], |r| {
        let fields = serde_json::from_str(&r.get::<_, String>(2)?)?;
        Ok((r.get(0)?, r.get(1)?, fields))
    })?;
    run(
        tx,
        "DELETE FROM records_before WHERE node = ?1",
        &[&node.as_str()],
    )?;
    Ok(had)
}

/// The server was put back once more, and records from before the last time were not
/// compared yet. What it told us of them since is newer, and may be only here now. So
/// that is kept, and what was different before is in the list of notes.
fn keep_the_newer(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    let Some(node) = find(tx, id)? else {
        return Ok(());
    };
    let kind = records::kind_of(tx, &node)?;
    let mut different = Vec::new();
    for (of, record, had) in take_records(tx, id)? {
        if let Some(now) = records::told(tx, id, &of, &record)? {
            different.extend(changed_since(kind.as_ref(), &of, &record, had, now));
            continue;
        }
        let sql = "INSERT INTO records_before (node, kind, id, fields) VALUES (?1, ?2, ?3, ?4)";
        let had = serde_json::to_string(&had)?;
        run(tx, sql, &[&id.as_str(), &of, &record, &had])?;
    }
    note_records(tx, here, &node, different)
}

/// What a record had before and does not have now, as a change that would bring it back.
fn changed_since(
    shape: Option<&Kind>,
    of: &str,
    record: &str,
    had: Fields,
    now: Fields,
) -> Option<Change> {
    let now = settable(shape, of, now);
    let fields: Fields = settable(shape, of, had)
        .into_iter()
        .filter(|(field, value)| now.get(field) != Some(value))
        .collect();
    let (kind, id) = (of.to_owned(), record.to_owned());
    (!fields.is_empty()).then_some(Change::Patch(Record { kind, id, fields }))
}

/// Compares the records from before with what the server has, now that all of it
/// is here. `removed` are the ones that somebody removed since.
pub(crate) fn compare(
    tx: &Tx<'_>,
    here: &Here,
    id: &NodeId,
    removed: &HashSet<(String, String)>,
) -> Result<()> {
    let Some(node) = find(tx, id)? else {
        return Ok(());
    };
    let kind = records::kind_of(tx, &node)?;
    let (mut missing, mut different) = (Vec::new(), Vec::new());
    for (of, record, had) in take_records(tx, id)? {
        let had = settable(kind.as_ref(), &of, had);
        match records::told(tx, id, &of, &record)? {
            Some(now) => {
                different.extend(changed_since(kind.as_ref(), &of, &record, had, now));
            }
            // We do not know what the one was that somebody removed.
            None if removed.contains(&(of.clone(), record.clone())) => {
                let (kind, id, fields) = (of, record, had);
                different.push(Change::Put(Record { kind, id, fields }));
            }
            // We removed it as well.
            None if records::goes(tx, id, &of, &record)? => {}
            None => missing.push((of, record, had)),
        }
    }
    // What we did to a record since comes after the record itself, and says no more than
    // that. Somebody else may have it back by then, and change something else in it.
    let edited = missing.iter().any(|(of, record, _)| {
        let waits = waiting::of_record(tx, id, of, record);
        waits.is_ok_and(|waits| !waits.is_empty())
    });
    let waits = waiting::of_node(tx, id)?;
    put(tx, here, id, kind.as_ref(), missing)?;
    for wait in waits.iter().filter(|_| edited) {
        waiting::remove(tx, wait.seq)?;
        again(tx, id, wait)?;
    }
    note_records(tx, here, &node, different)?;
    nodes::done(tx, "compare", id)
}

/// Records are about to go back in, and these were touched since we last looked.
/// Whatever somebody did to them stays, and ours is in the list of notes. The rest
/// goes out. Says whether that is all of them.
pub(crate) fn drop_touched(
    tx: &Tx<'_>,
    here: &Here,
    wait: &Wait,
    touched: &HashSet<(String, String)>,
    rev: Rev,
) -> Result<bool> {
    let Some(mut wait) = waiting::find(tx, wait.seq)? else {
        return Ok(false);
    };
    let (Some(id), What::Merge { base, changes, .. }) = (wait.node.clone(), &mut wait.what) else {
        return Ok(false);
    };
    let is_touched = |change: &Change| {
        let record = waiting::record_of(change);
        record.is_some_and(|(kind, id)| touched.contains(&(kind.into(), id.into())))
    };
    let (gone, left): (Vec<_>, Vec<_>) = std::mem::take(changes).into_iter().partition(is_touched);
    if gone.is_empty() {
        return Ok(true);
    }
    (*base, *changes) = (rev, left.clone());
    match left.is_empty() {
        true => waiting::remove(tx, wait.seq)?,
        false => waiting::store(tx, &wait)?,
    }
    for change in &gone {
        records::rebase(tx, &id, change)?;
    }
    todo(tx, "records", &id)?;
    note_records(tx, here, &nodes::get(tx, &id)?, gone)?;
    Ok(false)
}

/// Records of ours that the server does not get, for people to see.
fn note_records(tx: &Tx<'_>, here: &Here, node: &Node, changes: Vec<Change>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let why = "the server was put back from a backup, and has something else here";
    let ours = Note::Refused {
        node: Some(node.id.clone()),
        name: node.name.clone(),
        did: "merge".into(),
        why: nbk_core::Error::refused(why),
        was: serde_json::to_value(What::Merge {
            base: 0,
            changes,
            again: false,
        })?,
        at: here.now,
    };
    clash::note(tx, here, &ours)
}

/// Without what is worked out, because nobody can set that.
fn settable(shape: Option<&Kind>, of: &str, mut fields: Fields) -> Fields {
    if let Some(def) = shape.and_then(|shape| shape.record(of)) {
        fields.retain(|field, _| def.fields.iter().any(|f| f.id == *field && !f.worked_out));
    }
    fields
}

/// Puts records back in, a few hundred at a time.
fn put(
    tx: &Tx<'_>,
    here: &Here,
    node: &NodeId,
    shape: Option<&Kind>,
    mut all: Vec<Had>,
) -> Result<()> {
    // What people defined comes first, because the rest is checked by it.
    let defines = shape.and_then(|shape| shape.defined_by.as_ref());
    all.sort_by_key(|(of, ..)| Some(of) != defines);
    let (mut whole, mut alone) = (Vec::new(), Vec::new());
    for (kind, id, fields) in all {
        let fields = settable(shape, &kind, fields);
        // With a file that may not be here, it can be refused, and must not take
        // the others with it.
        let mut files = Vec::new();
        fields
            .values()
            .for_each(|value| waiting::hashes(value, &mut files));
        let change = Change::Put(Record { kind, id, fields });
        match files.is_empty() {
            true => whole.push(change),
            false => alone.push(vec![change]),
        }
    }
    let base = nodes::get(tx, node)?.have.unwrap_or(0);
    let parts = whole.chunks(MOST).map(<[Change]>::to_vec).chain(alone);
    for changes in parts {
        let what = What::Merge {
            base,
            changes: changes.clone(),
            again: true,
        };
        let seq = waiting::add(tx, None, Some(node), None, &what, here.now)?;
        carries(tx, seq)?;
        for change in &changes {
            records::rebase(tx, node, change)?;
        }
    }
    Ok(())
}

/// Nodes from before that nobody asked for again yet, for the tests.
#[cfg(test)]
pub(crate) fn left(conn: &Connection) -> Result<Vec<NodeId>> {
    all(conn, "SELECT id FROM nodes WHERE before = 1", &[], |r| {
        crate::db::id(r, 0)
    })
}
