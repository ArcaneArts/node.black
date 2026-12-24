//! The parts that every change in the central database shares.

use crate::note::Entry;
use crate::types::{By, Line, Rev, Saved, Usage};
use crate::{Error, Result};
use nbk_driver::Value;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

/// What a change needs to know about the node it is for.
pub(super) struct Row {
    pub kind: String,
    pub own_file: bool,
    pub rev: Rev,
    pub contents: Option<Rev>,
}

pub(super) fn row(conn: &Connection, node: &str) -> Result<Row> {
    let sql = "SELECT kind, own_file, rev, contents FROM nodes WHERE id = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([node], |r| {
        Ok(Row {
            kind: r.get(0)?,
            own_file: r.get(1)?,
            rev: r.get(2)?,
            contents: r.get(3)?,
        })
    });
    found
        .optional()?
        .ok_or_else(|| Error::not_found(format!("node {node}")))
}

/// The answer this request got when it was first saved, if it was.
pub(crate) fn first_answer(conn: &Connection, by: &By) -> Result<Option<Saved>> {
    let Some(request) = &by.request else {
        return Ok(None);
    };
    let sql = "SELECT node, rev, reply FROM requests WHERE id = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([request], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
    });
    let Some((node, rev, reply)) = found.optional()? else {
        return Ok(None);
    };
    Ok(Some(Saved {
        node,
        rev,
        reply: read_json(&reply)?,
        repeated: true,
        shown: true,
    }))
}

/// The answer to give, kept for if the request comes again.
pub(super) fn answer(
    conn: &Connection,
    by: &By,
    node: &str,
    rev: Rev,
    reply: Value,
) -> Result<Saved> {
    if let Some(request) = &by.request {
        let sql = "INSERT INTO requests VALUES (?1, ?2, ?3, ?4)";
        let mut add = conn.prepare_cached(sql)?;
        add.execute(params![request, node, rev, reply.to_string()])?;
    }
    Ok(Saved {
        node: node.to_owned(),
        rev,
        reply,
        repeated: false,
        shown: true,
    })
}

/// Adds an entry to the list of changes.
pub(super) fn list(
    conn: &Connection,
    node: &str,
    by: &By,
    what: &str,
    (before, after): (Rev, Rev),
    was: &Value,
) -> Result<()> {
    let sql = "INSERT INTO changes (node, at, user, through, what, rev_before, rev_after, was)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
    let mut add = conn.prepare_cached(sql)?;
    add.execute(params![
        node,
        by.at,
        by.user,
        by.through,
        what,
        before,
        after,
        was.to_string()
    ])?;
    Ok(())
}

/// Sends lines on their way to the logs.
pub(super) fn say(conn: &Connection, node: &str, by: &By, lines: Vec<Line>) -> Result<()> {
    let mut add = conn.prepare_cached("INSERT INTO outbox (at, entry) VALUES (?1, ?2)")?;
    for line in lines {
        let entry = Entry {
            node: node.to_owned(),
            by: by.clone(),
            line,
        };
        add.execute(params![by.at, write_json(&entry)?])?;
    }
    Ok(())
}

/// Replaces what a node uses, under every label.
pub(super) fn set_usage(
    conn: &Connection,
    node: &str,
    usage: &BTreeMap<String, Usage>,
) -> Result<()> {
    conn.prepare_cached("DELETE FROM usage WHERE node = ?1")?
        .execute([node])?;
    let mut add = conn.prepare_cached("INSERT INTO usage VALUES (?1, ?2, ?3, ?4)")?;
    for (label, usage) in usage {
        if *usage != Usage::default() {
            add.execute(params![node, label, usage.now as i64, usage.old as i64])?;
        }
    }
    Ok(())
}

pub(crate) fn usage_of(conn: &Connection, node: &str) -> Result<BTreeMap<String, Usage>> {
    let sql = "SELECT label, now, old FROM usage WHERE node = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([node], |r| {
        let bytes = |n| r.get::<_, i64>(n).map(|b| b as u64);
        Ok((
            r.get(0)?,
            Usage {
                now: bytes(1)?,
                old: bytes(2)?,
            },
        ))
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(not_json)
}

pub(crate) fn write_json(value: &impl serde::Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(not_json)
}

fn not_json(e: serde_json::Error) -> Error {
    Error::Damaged {
        file: String::new(),
        why: e.to_string(),
    }
}
