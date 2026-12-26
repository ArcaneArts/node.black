//! Questions to the central database.

use super::common::{choice, read_json};
use super::save::read_lies;
use super::total::keep_up;
use crate::types::{Account, By, Changed, Entry, Rev, Seen, Share, Usage, Version};
use crate::{Error, Hash, Result};
use nbk_core::name_key;
use nbk_driver::{Blob, Time, Value};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeMap;

const ENTRY: &str = "SELECT id, parent, name, kind, nodes.rev, inside, own_file, bytes,
                            made_at, changed_at, limited, link, trashed,
                            changed_user, changed_through, changed_really,
                            total_now, total_old, total_trash, blob,
                            EXISTS (SELECT 1 FROM access WHERE access.node = nodes.id),
                            EXISTS (SELECT 1 FROM settings WHERE settings.node = nodes.id),
                            coalesce(away, 0), look,
                            EXISTS (SELECT 1 FROM nodes AS it
                                    WHERE it.parent = nodes.id AND it.trashed IS NULL)
                     FROM nodes LEFT JOIN contents
                       ON contents.node = nodes.id AND contents.rev = nodes.contents";

fn read_entry(r: &Row<'_>) -> rusqlite::Result<Entry> {
    let own_file: bool = r.get(6)?;
    let bytes: Option<i64> = r.get(7)?;
    let changed = r.get(9)?;
    Ok(Entry {
        id: r.get(0)?,
        parent: r.get(1)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        rev: r.get(4)?,
        inside: own_file.then(|| r.get(5)).transpose()?,
        bytes: bytes.map(|b| b as u64),
        hash: r.get::<_, Option<Hash>>(19)?.map(|hash| hash.to_string()),
        lies: read_lies(r.get(22)?),
        shared: r.get(20)?,
        has_settings: r.get(21)?,
        limited: r.get(10)?,
        link: r.get(11)?,
        look: read_look(r.get(23)?),
        filled: r.get(24)?,
        trashed: r.get(12)?,
        made: r.get(8)?,
        changed,
        changed_by: By {
            user: r.get(13)?,
            through: r.get(14)?,
            really: r.get(15)?,
            at: changed,
            request: None,
            way: None,
        },
        total: Usage {
            now: r.get::<_, i64>(16)? as u64,
            old: r.get::<_, i64>(17)? as u64,
        },
        in_trash: r.get::<_, i64>(18)? as u64,
    })
}

/// It is only how something looks. If it cannot be read, that is no reason not to
/// give anybody the node.
fn read_look(text: Option<String>) -> Value {
    let look = text.and_then(|text| serde_json::from_str(&text).ok());
    look.unwrap_or_default()
}

pub(crate) fn entry(conn: &Connection, node: &str) -> Result<Entry> {
    let mut find = conn.prepare_cached(&format!("{ENTRY} WHERE id = ?1"))?;
    let found = find.query_row([node], read_entry).optional()?;
    found.ok_or_else(|| Error::not_found(format!("node {node}")))
}

/// Entries that a condition finds.
fn entries(conn: &Connection, sql: &str, values: impl rusqlite::Params) -> Result<Vec<Entry>> {
    let mut find = conn.prepare_cached(&format!("{ENTRY} {sql}"))?;
    let found = find.query_map(values, read_entry)?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

fn most(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

fn by_name(after: bool) -> String {
    let and = if after {
        "AND name_key > ?3"
    } else {
        "AND ?3 IS NULL"
    };
    format!("WHERE parent = ?1 AND trashed IS NULL {and} ORDER BY name_key LIMIT ?2")
}

/// What is in a node and not in the trash, sorted by name.
pub(crate) fn children(
    conn: &Connection,
    node: &str,
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<Entry>> {
    let sql = by_name(after.is_some());
    let found = entries(conn, &sql, params![node, most(limit), after.map(name_key)])?;
    if found.is_empty() {
        entry(conn, node)?; // An error if there is no such node.
    }
    Ok(found)
}

const IN_A_NODE: &str = "WHERE parent = ?1 AND id > ?2 ORDER BY id LIMIT ?3";
const OF_A_KIND: &str = "WHERE kind = ?1 AND id > ?2 AND trashed IS NULL ORDER BY id LIMIT ?3";

/// Everything in a node, also what is in the trash, sorted by ID.
pub(crate) fn all_children(
    conn: &Connection,
    node: &str,
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<Entry>> {
    let after = after.unwrap_or("");
    entries(conn, IN_A_NODE, params![node, after, most(limit)])
}

/// The question for what is of so many kinds, which come after the first three
/// values.
fn of_kinds_in(kinds: usize) -> String {
    let kinds: Vec<_> = (4..4 + kinds).map(|n| format!("?{n}")).collect();
    let kinds = kinds.join(", ");
    format!(
        "SELECT id FROM nodes WHERE parent = ?1 AND id > ?2 AND kind IN ({kinds})
         ORDER BY id LIMIT ?3"
    )
}

/// The IDs of what is in a node and of some kinds, also what is in the trash.
pub(crate) fn ids_in(
    conn: &Connection,
    node: &str,
    kinds: &[&str],
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<String>> {
    let mut find = conn.prepare_cached(&of_kinds_in(kinds.len()))?;
    let (after, limit) = (after.unwrap_or("").to_owned(), most(limit));
    let mut values: Vec<rusqlite::types::Value> =
        vec![node.to_owned().into(), after.into(), limit.into()];
    values.extend(kinds.iter().map(|kind| (*kind).to_owned().into()));
    let found = find.query_map(rusqlite::params_from_iter(values), |r| r.get(0))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn child(conn: &Connection, node: &str, name: &str) -> Result<Option<Entry>> {
    let sql = "WHERE parent = ?1 AND name_key = ?2 AND trashed IS NULL";
    Ok(entries(conn, sql, [node, &name_key(name)])?.pop())
}

pub(crate) fn trashed(
    conn: &Connection,
    before: Option<(Time, String)>,
    limit: usize,
) -> Result<Vec<Entry>> {
    let (at, id) = before.unwrap_or((Time::MAX, String::new()));
    let sql = "WHERE trashed IS NOT NULL AND (trashed < ?1 OR trashed = ?1 AND id > ?2)
               ORDER BY trashed DESC, id LIMIT ?3";
    entries(conn, sql, params![at, id, most(limit)])
}

/// Every node of some kinds that is not in the trash, by kind and then ID.
pub(crate) fn of_kinds(
    conn: &Connection,
    kinds: &[&str],
    after: Option<(&str, &str)>,
    limit: usize,
) -> Result<Vec<Entry>> {
    let mut kinds = kinds.to_vec();
    kinds.sort_unstable();
    kinds.dedup();
    let (from, after) = after.unwrap_or(("", ""));
    let mut found = Vec::new();
    for kind in kinds.into_iter().filter(|kind| *kind >= from) {
        let after = if kind == from { after } else { "" };
        let missing = most(limit - found.len());
        found.extend(entries(conn, OF_A_KIND, params![kind, after, missing])?);
        if found.len() >= limit {
            break;
        }
    }
    Ok(found)
}

pub(crate) fn all_limited(conn: &Connection) -> Result<Vec<String>> {
    let mut find = conn.prepare_cached("SELECT id FROM nodes WHERE limited = 1 ORDER BY id")?;
    let found = find.query_map([], |r| r.get(0))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Whether a node has this blob, now or in any version.
pub(crate) fn node_mentions(conn: &Connection, node: &str, blob: Hash) -> Result<bool> {
    let sql = "SELECT 1 FROM contents WHERE blob = ?1 AND node = ?2
               UNION ALL SELECT 1 FROM attached WHERE blob = ?1 AND node = ?2
               UNION ALL SELECT 1 FROM pictured WHERE blob = ?1 AND node = ?2";
    Ok(conn.prepare_cached(sql)?.exists(params![blob, node])?)
}

pub(crate) fn settings(conn: &Connection, node: &str) -> Result<Value> {
    let sql = "SELECT value FROM settings WHERE node = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found: Option<String> = find.query_row([node], |r| r.get(0)).optional()?;
    found.map_or(Ok(Value::Null), |text| read_json(&text))
}

/// A share, from the columns `level`, `only_here` and `until`.
fn share(r: &Row<'_>) -> Result<Share> {
    Ok(Share {
        level: choice(&r.get::<_, String>("level")?)?,
        only_here: r.get("only_here")?,
        until: r.get("until")?,
    })
}

pub(crate) fn shares(conn: &Connection, node: &str) -> Result<BTreeMap<String, Share>> {
    let sql = "SELECT user, level, only_here, until FROM access WHERE node = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query([node])?;
    let mut out = BTreeMap::new();
    while let Some(r) = found.next()? {
        out.insert(r.get("user")?, share(r)?);
    }
    Ok(out)
}

/// Every node where a user was given access.
pub(crate) fn shared_with(conn: &Connection, user: &str) -> Result<Vec<(String, Share)>> {
    let sql = "SELECT node, level, only_here, until FROM access WHERE user = ?1 ORDER BY node";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query([user])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        out.push((r.get("node")?, share(r)?));
    }
    Ok(out)
}

pub(super) fn account(r: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        disabled: r.get("disabled")?,
    })
}

pub(crate) fn accounts(conn: &Connection) -> Result<BTreeMap<String, Account>> {
    let mut find = conn.prepare_cached("SELECT node, disabled FROM users")?;
    let found = find.query_map([], |r| Ok((r.get(0)?, account(r)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Changes that a condition finds.
fn list(conn: &Connection, sql: &str, values: impl rusqlite::Params) -> Result<Vec<Changed>> {
    let sql = format!(
        "SELECT number, node, user, through, at, what, rev_before, rev_after, was, really, only_for,
                undo, needs, request
         FROM changes {sql}"
    );
    let mut find = conn.prepare_cached(&sql)?;
    let mut found = find.query(values)?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        let needs: Option<String> = r.get(12)?;
        out.push(Changed {
            number: r.get(0)?,
            node: r.get(1)?,
            by: By {
                user: r.get(2)?,
                through: r.get(3)?,
                really: r.get(9)?,
                at: r.get(4)?,
                request: r.get(13)?,
                way: None,
            },
            what: r.get(5)?,
            before: r.get(6)?,
            after: r.get(7)?,
            was: read_json(&r.get::<_, String>(8)?)?,
            only_for: r.get(10)?,
            undo: choice(&r.get::<_, String>(11)?)?,
            needs: needs.map(|word| choice(&word)).transpose()?,
        });
    }
    Ok(out)
}

pub(crate) fn changes(conn: &Connection, after: i64, limit: usize) -> Result<Vec<Changed>> {
    let sql = "WHERE number > ?1 ORDER BY number LIMIT ?2";
    list(conn, sql, [after, most(limit)])
}

/// What a blob belongs to, for people: the names from the top down, and when it
/// was that. Not for whoever may not see all of them.
pub(crate) fn who_has(conn: &Connection, blob: Hash) -> Result<Vec<String>> {
    let sql = "SELECT DISTINCT node FROM contents WHERE blob = ?1
               UNION SELECT node FROM attached WHERE blob = ?1
               UNION SELECT node FROM pictured WHERE blob = ?1
               UNION SELECT node FROM notices WHERE blob = ?1";
    let mut find = conn.prepare(sql)?;
    let nodes = find.query_map([blob], |r| r.get::<_, String>(0))?;
    let nodes = nodes.collect::<rusqlite::Result<Vec<_>>>()?;
    nodes.iter().map(|node| whereabouts(conn, node)).collect()
}

/// The names of a node and of everything above it, from the top down.
pub(crate) fn whereabouts(conn: &Connection, node: &str) -> Result<String> {
    let mut up = conn.prepare_cached("SELECT name, parent FROM nodes WHERE id = ?1")?;
    let mut path: Vec<String> = Vec::new();
    let mut at = Some(node.to_owned());
    while let Some(id) = at.take() {
        let found = up.query_row([&id], |r| Ok((r.get(0)?, r.get(1)?)));
        if let Some((name, parent)) = found.optional()? {
            path.push(name);
            at = parent;
        }
    }
    path.reverse();
    Ok(match path.is_empty() {
        true => format!("something in {node}, which was deleted"),
        false => path.join("/"),
    })
}

pub(crate) fn last_change(conn: &Connection) -> Result<i64> {
    let sql = "SELECT ifnull(max(number), 0) FROM changes";
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

pub(crate) fn change(conn: &Connection, number: i64) -> Result<Option<Changed>> {
    Ok(list(conn, "WHERE number = ?1", [number])?.pop())
}

/// What happened to one node, newest first.
pub(crate) fn changes_of(
    conn: &Connection,
    node: &str,
    before: Option<i64>,
    limit: usize,
) -> Result<Vec<Changed>> {
    let sql = "WHERE node = ?1 AND number < ?2 ORDER BY number DESC LIMIT ?3";
    let before = before.unwrap_or(i64::MAX);
    list(conn, sql, params![node, before, most(limit)])
}

/// Where one node was before, the last move first.
pub(crate) fn moves(conn: &Connection, node: &str) -> Result<Vec<Changed>> {
    let sql = "WHERE node = ?1 AND what = 'place' ORDER BY number DESC";
    list(conn, sql, [node])
}

/// What one user did since a time, newest first. If `through` is given, only
/// what they did through that.
pub(crate) fn changes_by(
    conn: &Connection,
    user: &str,
    through: Option<&str>,
    since: Time,
    limit: usize,
) -> Result<Vec<Changed>> {
    let sql = "WHERE user = ?1 AND (?2 IS NULL OR through = ?2) AND at >= ?3
               ORDER BY number DESC LIMIT ?4";
    list(conn, sql, params![user, through, since, most(limit)])
}

fn blob(r: &Row<'_>) -> rusqlite::Result<Version> {
    let hash: Hash = r.get(1)?;
    Ok(Version {
        rev: r.get(0)?,
        blob: Blob {
            id: hash.to_string(),
            bytes: r.get::<_, i64>(2)? as u64,
        },
        lies: read_lies(r.get(3)?),
    })
}

pub(crate) fn contents(conn: &Connection, node: &str) -> Result<Seen<Option<Blob>>> {
    let sql = "SELECT rev FROM nodes WHERE id = ?1";
    let rev: Option<Rev> = conn
        .prepare_cached(sql)?
        .query_row([node], |r| r.get(0))
        .optional()?;
    let rev = rev.ok_or_else(|| Error::not_found(format!("node {node}")))?;
    let sql = "SELECT rev, blob, bytes, away FROM contents WHERE node = ?1
               ORDER BY rev DESC LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([node], blob).optional()?;
    let it = found.map(|version| version.blob);
    Ok(Seen { rev, it })
}

pub(crate) fn versions(conn: &Connection, node: &str) -> Result<Vec<Version>> {
    let sql = "SELECT rev, blob, bytes, away FROM contents WHERE node = ?1 ORDER BY rev DESC";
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
    keep_up(conn, node, || {
        conn.prepare_cached(sql)?
            .execute(params![node, bytes as i64])?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::super::layout::LAYOUT;
    use super::*;
    use crate::db::Step;

    /// A page has to cost as much as a page, however long the list is. If SQLite
    /// sorts, it has read the whole list first, and does so again for the next.
    #[test]
    fn no_page_reads_the_whole_list() {
        let conn = Connection::open_in_memory().unwrap();
        for step in LAYOUT.steps {
            match step {
                Step::Sql(sql) => conn.execute_batch(sql).unwrap(),
                Step::Code(code) => code(&conn).unwrap(),
            }
        }
        let entries = [IN_A_NODE, OF_A_KIND, &by_name(false), &by_name(true)];
        let entries = entries.map(|sql| format!("{ENTRY} {sql}"));
        for sql in entries.iter().chain([&of_kinds_in(2)]) {
            let sql = format!("EXPLAIN QUERY PLAN {sql}");
            let mut plan = conn.prepare(&sql).unwrap();
            let values = vec![rusqlite::types::Null; plan.parameter_count()];
            let steps = plan.query_map(rusqlite::params_from_iter(values), |r| r.get(3));
            let steps: Vec<String> = steps.unwrap().collect::<rusqlite::Result<_>>().unwrap();
            assert!(steps[0].contains("SEARCH nodes USING"), "{sql}: {steps:?}");
            let sorts = steps.iter().any(|step| step.contains("TEMP B-TREE"));
            assert!(!sorts, "{sql}: {steps:?}");
            // Whoever only wants to know about folders does not read the files.
            let covers = steps[0].contains("COVERING INDEX");
            assert!(covers || sql.contains("LEFT JOIN"), "{sql}: {steps:?}");
        }
    }
}
