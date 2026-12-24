//! Questions to the central database.

use super::common::read_json;
use super::edit::level;
use crate::types::{Account, By, Changed, Entry, Rev, Seen, Share, Version};
use crate::{Error, Hash, Result};
use nbk_driver::{Blob, Value};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeMap;

const ENTRY: &str = "SELECT id, parent, name, kind, nodes.rev, inside, own_file, bytes,
                            made_at, changed_at
                     FROM nodes LEFT JOIN contents
                       ON contents.node = nodes.id AND contents.rev = nodes.contents";

fn read_entry(r: &Row<'_>) -> rusqlite::Result<Entry> {
    let own_file: bool = r.get(6)?;
    let bytes: Option<i64> = r.get(7)?;
    Ok(Entry {
        id: r.get(0)?,
        parent: r.get(1)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        rev: r.get(4)?,
        inside: own_file.then(|| r.get(5)).transpose()?,
        bytes: bytes.map(|b| b as u64),
        made: r.get(8)?,
        changed: r.get(9)?,
    })
}

pub(crate) fn entry(conn: &Connection, node: &str) -> Result<Entry> {
    let mut find = conn.prepare_cached(&format!("{ENTRY} WHERE id = ?1"))?;
    let found = find.query_row([node], read_entry).optional()?;
    found.ok_or_else(|| Error::not_found(format!("node {node}")))
}

pub(crate) fn children(
    conn: &Connection,
    node: &str,
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<Entry>> {
    let and = if after.is_some() { "AND name > ?3" } else { "" };
    let sql = format!("{ENTRY} WHERE parent = ?1 {and} ORDER BY name LIMIT ?2");
    let mut find = conn.prepare_cached(&sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let found = match after {
        Some(after) => find.query_map(params![node, limit, after], read_entry)?,
        None => find.query_map(params![node, limit], read_entry)?,
    };
    let found = found.collect::<rusqlite::Result<Vec<_>>>()?;
    if found.is_empty() {
        entry(conn, node)?; // An error if there is no such node.
    }
    Ok(found)
}

pub(crate) fn settings(conn: &Connection, node: &str) -> Result<Value> {
    let sql = "SELECT value FROM settings WHERE node = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found: Option<String> = find.query_row([node], |r| r.get(0)).optional()?;
    found.map_or(Ok(Value::Null), |text| read_json(&text))
}

pub(crate) fn shares(conn: &Connection, node: &str) -> Result<BTreeMap<String, Share>> {
    let sql = "SELECT user, level, only_here, until FROM access WHERE node = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query([node])?;
    let mut out = BTreeMap::new();
    while let Some(r) = found.next()? {
        let share = Share {
            level: level(&r.get::<_, String>(1)?)?,
            only_here: r.get(2)?,
            until: r.get(3)?,
        };
        out.insert(r.get(0)?, share);
    }
    Ok(out)
}

pub(super) fn account(r: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        avatar: r.get("avatar")?,
        disabled: r.get("disabled")?,
    })
}

pub(crate) fn accounts(conn: &Connection) -> Result<BTreeMap<String, Account>> {
    let mut find = conn.prepare_cached("SELECT node, avatar, disabled FROM users")?;
    let found = find.query_map([], |r| Ok((r.get(0)?, account(r)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn changes(conn: &Connection, after: i64, limit: usize) -> Result<Vec<Changed>> {
    let sql = "SELECT number, node, user, through, at, what, rev_before, rev_after, was, really
               FROM changes WHERE number > ?1 ORDER BY number LIMIT ?2";
    let mut find = conn.prepare_cached(sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut found = find.query([after, limit])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        out.push(Changed {
            number: r.get(0)?,
            node: r.get(1)?,
            by: By {
                user: r.get(2)?,
                through: r.get(3)?,
                really: r.get(9)?,
                at: r.get(4)?,
                request: None,
            },
            what: r.get(5)?,
            before: r.get(6)?,
            after: r.get(7)?,
            was: read_json(&r.get::<_, String>(8)?)?,
        });
    }
    Ok(out)
}

fn blob(r: &Row<'_>) -> rusqlite::Result<Version> {
    let hash: Hash = r.get(1)?;
    Ok(Version {
        rev: r.get(0)?,
        blob: Blob {
            id: hash.to_string(),
            bytes: r.get::<_, i64>(2)? as u64,
        },
    })
}

pub(crate) fn contents(conn: &Connection, node: &str) -> Result<Seen<Option<Blob>>> {
    let sql = "SELECT rev FROM nodes WHERE id = ?1";
    let rev: Option<Rev> = conn
        .prepare_cached(sql)?
        .query_row([node], |r| r.get(0))
        .optional()?;
    let rev = rev.ok_or_else(|| Error::not_found(format!("node {node}")))?;
    let sql = "SELECT rev, blob, bytes FROM contents WHERE node = ?1 ORDER BY rev DESC LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([node], blob).optional()?;
    let it = found.map(|version| version.blob);
    Ok(Seen { rev, it })
}

pub(crate) fn versions(conn: &Connection, node: &str) -> Result<Vec<Version>> {
    let sql = "SELECT rev, blob, bytes FROM contents WHERE node = ?1 ORDER BY rev DESC";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([node], blob)?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn memo(conn: &Connection, node: &str, runner: &str) -> Result<Option<Value>> {
    let sql = "SELECT memo FROM memos WHERE node = ?1 AND runner = ?2";
    let mut find = conn.prepare_cached(sql)?;
    let found: Option<String> = find.query_row([node, runner], |r| r.get(0)).optional()?;
    found.map(|text| read_json(&text)).transpose()
}

/// A sealed secret.
pub(crate) fn sealed(conn: &Connection, node: &str, name: &str) -> Result<Option<Vec<u8>>> {
    let sql = "SELECT sealed FROM secrets WHERE node = ?1 AND name = ?2";
    let mut find = conn.prepare_cached(sql)?;
    Ok(find.query_row([node, name], |r| r.get(0)).optional()?)
}

/// What the secrets of a node are called.
pub(crate) fn secrets(conn: &Connection, node: &str) -> Result<Vec<String>> {
    let sql = "SELECT name FROM secrets WHERE node = ?1 ORDER BY name";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([node], |r| r.get(0))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Remembers how big the folder of a node was.
pub(crate) fn measured(conn: &Connection, node: &str, bytes: u64) -> Result<()> {
    entry(conn, node)?;
    let sql = "INSERT INTO folders VALUES (?1, ?2)
               ON CONFLICT DO UPDATE SET bytes = excluded.bytes";
    conn.prepare_cached(sql)?
        .execute(params![node, bytes as i64])?;
    Ok(())
}
