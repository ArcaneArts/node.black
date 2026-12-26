//! The parts that every change in the central database shares.

use crate::note::Entry;
use crate::types::{By, Line, Rev, Saved, Usage};
use crate::{Error, Result};
use nbk_driver::{Level, Undo, Value};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

/// What a change needs to know about the node it is for.
pub(super) struct Row {
    pub kind: String,
    pub rev: Rev,
    pub contents: Option<Rev>,
}

pub(super) fn row(conn: &Connection, node: &str) -> Result<Row> {
    let sql = "SELECT kind, rev, contents FROM nodes WHERE id = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([node], |r| {
        Ok(Row {
            kind: r.get(0)?,
            rev: r.get(1)?,
            contents: r.get(2)?,
        })
    });
    found
        .optional()?
        .ok_or_else(|| Error::not_found(format!("node {node}")))
}

/// The answer this request got when it was first saved, if it was. More than one
/// if it changed several nodes.
pub(super) fn first_answers(conn: &Connection, by: &By) -> Result<Option<Vec<Saved>>> {
    let Some(request) = &by.request else {
        return Ok(None);
    };
    let sql = "SELECT node, rev, reply, others FROM requests WHERE id = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([request], |r| {
        let (reply, others): (String, Option<String>) = (r.get(2)?, r.get(3)?);
        Ok((r.get::<_, String>(0)?, r.get::<_, Rev>(1)?, reply, others))
    });
    let Some((node, rev, reply, others)) = found.optional()? else {
        return Ok(None);
    };
    let saved = |node: String, rev, change, reply| Saved {
        node,
        rev,
        change,
        reply,
        repeated: true,
        shown: true,
    };
    if let Some(others) = others {
        let others: Vec<(String, Rev, Option<i64>)> = read_json(&others)?;
        let each = |(node, rev, change)| saved(node, rev, change, Value::Null);
        return Ok(Some(others.into_iter().map(each).collect()));
    }
    let change = changed_by_request(conn, request)?.pop();
    let reply = read_json(&reply)?;
    Ok(Some(vec![saved(node, rev, change, reply)]))
}

pub(crate) fn first_answer(conn: &Connection, by: &By) -> Result<Option<Saved>> {
    Ok(first_answers(conn, by)?.and_then(|mut all| all.pop()))
}

/// The answer to give, kept for if the request comes again.
pub(super) fn answer(
    conn: &Connection,
    by: &By,
    node: &str,
    (rev, change): (Rev, Option<i64>),
    reply: Value,
) -> Result<Saved> {
    if let Some(request) = &by.request {
        let sql = "INSERT INTO requests VALUES (?1, ?2, ?3, ?4, NULL)";
        let mut add = conn.prepare_cached(sql)?;
        add.execute(params![request, node, rev, reply.to_string()])?;
    }
    Ok(Saved {
        node: node.to_owned(),
        rev,
        change,
        reply,
        repeated: false,
        shown: true,
    })
}

/// The numbers of the changes a request made, also in parts. Everything that
/// starts with it and a `U+001F` sorts between that and the sign after it.
pub(crate) fn changed_by_request(conn: &Connection, request: &str) -> Result<Vec<i64>> {
    let sql = "SELECT number FROM changes
               WHERE request = ?1 OR (request > ?1 || char(31) AND request < ?1 || char(32))
               ORDER BY number";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([request], |r| r.get(0))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Something that happened to a node.
pub(super) struct Happened<'a> {
    pub node: &'a str,
    pub by: &'a By,
    pub what: &'a str,
    /// The revision before and after.
    pub revs: (Rev, Rev),
    pub was: &'a Value,
    pub only_for: Option<&'a str>,
    pub undo: Undo,
    pub needs: Option<Level>,
}

/// Adds an entry to the list of changes, and returns its number.
pub(super) fn list(conn: &Connection, it: &Happened<'_>) -> Result<i64> {
    let sql = "INSERT INTO changes (node, at, user, through, what, rev_before, rev_after, was,
                 really, only_for, request, undo, needs)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)";
    conn.prepare_cached(sql)?.execute(params![
        it.node,
        it.by.at,
        it.by.user,
        it.by.through,
        it.what,
        it.revs.0,
        it.revs.1,
        it.was.to_string(),
        it.by.really,
        it.only_for,
        it.by.request,
        word(&it.undo),
        it.needs.as_ref().map(word)
    ])?;
    Ok(conn.last_insert_rowid())
}

/// Remembers who last changed a node.
pub(super) fn changed_by(conn: &Connection, node: &str, by: &By) -> Result<()> {
    let sql = "UPDATE nodes SET changed_at = ?2, changed_user = ?3, changed_through = ?4,
                 changed_really = ?5 WHERE id = ?1";
    conn.prepare_cached(sql)?
        .execute(params![node, by.at, by.user, by.through, by.really])?;
    Ok(())
}

/// A node and everything above it.
pub(crate) fn above(conn: &Connection, node: &str) -> Result<Vec<String>> {
    let sql = "WITH RECURSIVE above (id) AS (
                 SELECT ?1 UNION SELECT parent FROM nodes JOIN above USING (id)
                 WHERE parent IS NOT NULL
               ) SELECT id FROM above";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([node], |r| r.get(0))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Sends lines on their way to the logs.
pub(super) fn say(conn: &Connection, node: &str, by: &By, lines: Vec<Line>) -> Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let above = above(conn, node)?;
    let mut add = conn.prepare_cached("INSERT INTO outbox (at, entry) VALUES (?1, ?2)")?;
    for mut line in lines {
        let by = match line.by.take() {
            Some(user) => By {
                user: Some(user),
                at: by.at,
                ..By::default()
            },
            None => by.clone(),
        };
        let entry = Entry {
            node: node.to_owned(),
            by,
            line,
            above: above.clone(),
        };
        add.execute(params![entry.by.at, write_json(&entry)?])?;
    }
    Ok(())
}

/// Who counted: the central database for contents, the node's own file for what is
/// inside, or the central database for the pictures that a node looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Counted {
    Here = 0,
    Inside = 1,
    Look = 2,
}

/// Replaces what a node uses, under every label, as far as this one counts.
pub(super) fn set_usage(
    conn: &Connection,
    node: &str,
    by: Counted,
    usage: &BTreeMap<String, Usage>,
) -> Result<()> {
    let inside = by as i64;
    conn.prepare_cached("DELETE FROM usage WHERE node = ?1 AND inside = ?2")?
        .execute(params![node, inside])?;
    let mut add = conn.prepare_cached("INSERT INTO usage VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for (label, usage) in usage {
        if *usage != Usage::default() {
            let (now, old) = (usage.now as i64, usage.old as i64);
            add.execute(params![node, inside, label, now, old])?;
        }
    }
    Ok(())
}

/// What a node uses of the contents it has here.
pub(super) fn usage_here(conn: &Connection, node: &str) -> Result<BTreeMap<String, Usage>> {
    let sql = "SELECT label, now, old FROM usage WHERE node = ?1 AND inside = 0";
    usage(conn, sql, node)
}

/// Everything a node uses. The size of its folder is under `folder`.
pub(crate) fn usage_of(conn: &Connection, node: &str) -> Result<BTreeMap<String, Usage>> {
    let sql = "SELECT label, sum(now), sum(old) FROM (
                 SELECT label, now, old FROM usage WHERE node = ?1
                 UNION ALL SELECT 'folder', bytes, 0 FROM folders WHERE node = ?1
               ) GROUP BY label";
    usage(conn, sql, node)
}

fn usage(conn: &Connection, sql: &str, node: &str) -> Result<BTreeMap<String, Usage>> {
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([node], |r| {
        let bytes = |n| r.get::<_, i64>(n).map(|b| b as u64);
        let (now, old) = (bytes(1)?, bytes(2)?);
        Ok((r.get(0)?, Usage { now, old }))
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// The word a choice is kept as, the same one as in JSON.
pub(super) fn word(choice: &impl serde::Serialize) -> String {
    let word = serde_json::to_value(choice).unwrap_or_default();
    word.as_str().unwrap_or_default().to_owned()
}

/// The choice that a word stands for.
pub(super) fn choice<T: serde::de::DeserializeOwned>(word: &str) -> Result<T> {
    serde_json::from_value(Value::from(word)).map_err(not_json)
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(not_json)
}

/// Lists in lists and groups in groups, this many deep. Whatever is written has
/// to be read again, and reading stops at 128.
const DEEP: usize = 100;

pub(crate) fn write_json(value: &impl serde::Serialize) -> Result<String> {
    let text = serde_json::to_string(value).map_err(not_json)?;
    let (mut deep, mut deepest) = (0_usize, 0);
    let (mut quoted, mut escaped) = (false, false);
    for byte in text.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = quoted,
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                deep += 1;
                deepest = deepest.max(deep);
            }
            b']' | b'}' if !quoted => deep -= 1,
            _ => {}
        }
    }
    if deepest > DEEP {
        let why = format!("this has lists inside lists more than {DEEP} deep");
        return Err(Error::refused(why));
    }
    Ok(text)
}

fn not_json(e: serde_json::Error) -> Error {
    Error::Damaged {
        file: String::new(),
        why: e.to_string(),
    }
}
