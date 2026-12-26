//! Records on this device: what the server has, and what was changed here on top.

use crate::Result;
use crate::db::{Tx, all, one, run};
use crate::nodes::{self, Node, todo};
use crate::waiting::{self, What, record_of};
use nbk_core::{ChangedRecords, NodeId};
use nbk_driver::{Change, Fields, Kind, Record};
use rusqlite::Connection;

/// A record as it is here and as the server has it. `None` where there is none.
#[derive(Debug, Clone, Default, PartialEq)]
struct Both {
    here: Option<Fields>,
    told: Option<Fields>,
}

fn load(conn: &Connection, node: &NodeId, kind: &str, id: &str) -> Result<Both> {
    let sql = "SELECT fields, told, same FROM records WHERE node = ?1 AND kind = ?2 AND id = ?3";
    let read = |text: Option<String>| -> Result<Option<Fields>> {
        Ok(text.map(|text| serde_json::from_str(&text)).transpose()?)
    };
    let found = one(conn, sql, &[&node.as_str(), &kind, &id], |r| {
        let here = read(r.get(0)?)?;
        let told = if r.get(2)? {
            here.clone()
        } else {
            read(r.get(1)?)?
        };
        Ok(Both { here, told })
    })?;
    Ok(found.unwrap_or_default())
}

fn store(tx: &Tx<'_>, node: &NodeId, kind: &str, id: &str, both: &Both) -> Result<()> {
    if both.here.is_none() && both.told.is_none() {
        let sql = "DELETE FROM records WHERE node = ?1 AND kind = ?2 AND id = ?3";
        run(tx, sql, &[&node.as_str(), &kind, &id])?;
        return Ok(());
    }
    let same = both.here == both.told;
    let text = |fields: &Option<Fields>| fields.as_ref().map(serde_json::to_string).transpose();
    let told = if same { None } else { text(&both.told)? };
    let sql = "INSERT OR REPLACE INTO records (node, kind, id, fields, told, same)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    let here = text(&both.here)?;
    run(tx, sql, &[&node.as_str(), &kind, &id, &here, &told, &same])?;
    Ok(())
}

/// Makes one change. Null clears a field.
fn apply(fields: &mut Option<Fields>, change: &Change) {
    match change {
        Change::Put(record) | Change::Patch(record) => {
            let fields = fields.get_or_insert_default();
            for (field, value) in &record.fields {
                if value.is_null() {
                    fields.remove(field);
                } else {
                    fields.insert(field.clone(), value.clone());
                }
            }
        }
        Change::Remove { .. } => *fields = None,
        Change::Contents(_) => {}
    }
}

/// Works out again what the record that a change is about looks like here.
pub(crate) fn rebase(tx: &Tx<'_>, node: &NodeId, change: &Change) -> Result<()> {
    let Some((kind, id)) = record_of(change) else {
        return Ok(());
    };
    let told = load(tx, node, kind, id)?.told;
    settle(tx, node, kind, id, told)
}

/// Writes down what the server has, and puts everything that waits on top.
fn settle(tx: &Tx<'_>, node: &NodeId, kind: &str, id: &str, told: Option<Fields>) -> Result<()> {
    let mut here = told.clone();
    for wait in waiting::of_record(tx, node, kind, id)? {
        let What::Merge { changes, .. } = &wait.what else {
            continue;
        };
        for change in changes {
            if record_of(change) == Some((kind, id)) {
                apply(&mut here, change);
            }
        }
    }
    store(tx, node, kind, id, &Both { here, told })
}

/// Takes in records that changed on the server.
pub(crate) fn hear(tx: &Tx<'_>, id: &NodeId, page: ChangedRecords) -> Result<()> {
    let Some(mut node) = nodes::find(tx, id)? else {
        return Ok(());
    };
    let kind = kind_of(tx, &node)?;
    if node.have.unwrap_or(0) == 0 {
        // This is all there is, so what we sent before and is not in it was
        // removed by somebody else.
        nothing_told(tx, id)?;
        node.whole = false;
    }
    let defines = kind.as_ref().and_then(|kind| kind.defined_by.clone());
    for item in page.items {
        if Some(&item.kind) == defines.as_ref() {
            todo(tx, "kind", id)?;
        }
        let told = item.record.map(|record| without_nulls(record.fields));
        if told.is_none() {
            keep_edited(tx, id, kind.as_ref(), &item.kind, &item.id)?;
        }
        settle(tx, id, &item.kind, &item.id, told)?;
    }
    node.have = Some(page.rev);
    node.told_at = tx.tick()?;
    node.whole |= !page.more;
    if !page.more {
        nodes::done(tx, "records", id)?;
        if crate::older::has_records(tx, id)? {
            todo(tx, "compare", id)?;
        }
    }
    node.store(tx)?;
    if node.told.as_ref().and_then(|told| told.inside) > node.have {
        todo(tx, "records", id)?;
    }
    Ok(())
}

fn without_nulls(mut fields: Fields) -> Fields {
    fields.retain(|_, value| !value.is_null());
    fields
}

/// The server has none of the records of a node, as far as we know now.
pub(crate) fn nothing_told(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    let sql = "SELECT kind, id FROM records WHERE node = ?1";
    let known = all(tx, sql, &[&node.as_str()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for (kind, id) in known {
        settle(tx, node, &kind, &id, None)?;
    }
    Ok(())
}

/// What the server has of a record.
pub(crate) fn told(
    conn: &Connection,
    node: &NodeId,
    kind: &str,
    id: &str,
) -> Result<Option<Fields>> {
    Ok(load(conn, node, kind, id)?.told)
}

/// The server lost a record that we changed since. What waits for it has to bring
/// all of it. Says whether anything does wait.
pub(crate) fn complete(
    tx: &Tx<'_>,
    node: &NodeId,
    kind: &str,
    id: &str,
    had: &Fields,
) -> Result<bool> {
    let waits = !waiting::of_record(tx, node, kind, id)?.is_empty();
    if waits {
        with_all(tx, node, kind, id, had.clone())?;
        // It brings what is from before as well now.
        for wait in waiting::of_record(tx, node, kind, id)? {
            crate::older::carries(tx, wait.seq)?;
        }
        settle(tx, node, kind, id, None)?;
    }
    Ok(waits)
}

/// Somebody removed a record that was edited here. The edit is worth more, so it
/// is sent with everything the record had.
fn keep_edited(
    tx: &Tx<'_>,
    node: &NodeId,
    shape: Option<&Kind>,
    kind: &str,
    id: &str,
) -> Result<()> {
    let Some(mut fields) = load(tx, node, kind, id)?.told else {
        return Ok(());
    };
    // Nobody can set what is worked out.
    if let Some(def) = shape.and_then(|shape| shape.record(kind)) {
        let set = def.fields.iter().filter(|field| !field.worked_out);
        let set: Vec<_> = set.map(|field| field.id.as_str()).collect();
        fields.retain(|field, _| set.contains(&field.as_str()));
    }
    with_all(tx, node, kind, id, fields)
}

/// Turns the first edit of a record that waits into one that makes it, with
/// everything it had.
fn with_all(tx: &Tx<'_>, node: &NodeId, kind: &str, id: &str, mut fields: Fields) -> Result<()> {
    for mut wait in waiting::of_record(tx, node, kind, id)? {
        let What::Merge { changes, .. } = &mut wait.what else {
            continue;
        };
        for change in changes {
            if record_of(change) != Some((kind, id)) {
                continue;
            }
            // Merging either of them leaves the fields that it does not mention.
            let (Change::Patch(edit) | Change::Put(edit)) = change else {
                // It was removed here, so there is nothing to add.
                return Ok(());
            };
            fields.extend(std::mem::take(&mut edit.fields));
            *change = Change::Put(Record {
                kind: kind.into(),
                id: id.into(),
                fields,
            });
            return waiting::store(tx, &wait);
        }
    }
    Ok(())
}

/// The server took changes, and had them at a revision. They count as what it has
/// until it says so itself. If we heard of that revision before this answer came,
/// it did, and somebody may have changed the same thing since.
///
/// What it kept was not removed, because somebody else had edited it.
pub(crate) fn sent(
    tx: &Tx<'_>,
    node: &NodeId,
    changes: &[Change],
    met: &nbk_core::Merged,
) -> Result<()> {
    let mut it = nodes::find(tx, node)?;
    if let Some(it) = &mut it {
        it.told_at = tx.tick()?;
        it.store(tx)?;
    }
    let have = it.and_then(|node| node.have);
    let heard = have.is_some_and(|have| have >= met.rev);
    for change in changes {
        let Some((kind, id)) = record_of(change) else {
            continue;
        };
        let mut told = load(tx, node, kind, id)?.told;
        let kept = met
            .kept
            .contains(&nbk_core::Ref::record(node.clone(), kind, id));
        if !kept && (!heard || broken!("takes a late answer for the newest")) {
            apply(&mut told, change);
        }
        settle(tx, node, kind, id, told)?;
    }
    todo(tx, "records", node)
}

/// The kind of a node, with whatever people defined in it.
pub(crate) fn kind_of(conn: &Connection, node: &Node) -> Result<Option<Kind>> {
    let sql = "SELECT kind FROM kinds WHERE node = ?1";
    let own: Option<String> = one(conn, sql, &[&node.id.as_str()], |r| Ok(r.get(0)?))?;
    match own {
        Some(text) => Ok(Some(serde_json::from_str(&text)?)),
        None => crate::about::kind(conn, &node.kind),
    }
}
