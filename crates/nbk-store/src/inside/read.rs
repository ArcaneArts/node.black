//! Questions to a node's own file.

use super::revision;
use crate::central::read_json;
use crate::types::{By, Did, Seen, Usage, Was};
use crate::{Error, Result};
use nbk_driver::{Fields, Query, Record, Value};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params_from_iter};
use std::collections::BTreeMap;

/// A record's fields, and how many bytes they take.
pub(super) fn fields(conn: &Connection, kind: &str, id: &str) -> Result<Option<(Fields, u64)>> {
    let sql = "SELECT fields FROM records WHERE kind = ?1 AND id = ?2";
    let mut find = conn.prepare_cached(sql)?;
    let found: Option<String> = find.query_row([kind, id], |r| r.get(0)).optional()?;
    found
        .map(|text| Ok((read_json(&text)?, text.len() as u64)))
        .transpose()
}

pub(super) fn record(conn: &Connection, kind: &str, id: &str) -> Result<Seen<Option<Record>>> {
    let it = fields(conn, kind, id)?.map(|(fields, _)| Record {
        kind: kind.to_owned(),
        id: id.to_owned(),
        fields,
    });
    let rev = revision(conn)?;
    Ok(Seen { rev, it })
}

/// Text inside a statement. An index is only used if the question is written
/// the same way as the index was, so these cannot be parameters.
fn text(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn path(field: &str) -> String {
    text(&format!("$.\"{field}\""))
}

/// The value of a field, as SQLite sees it.
fn value(field: &str) -> String {
    format!("json_extract(fields, {})", path(field))
}

/// The statement that makes the index for a field. Records of every type share
/// it if they have a field with the same name.
///
/// It starts with the type. An index for only one type would be smaller, but
/// SQLite then prefers the primary key, and reads and sorts everything.
pub(super) fn index(field: &str) -> String {
    let name = format!("records by {field}").replace('"', "\"\"");
    let value = value(field);
    format!("CREATE INDEX IF NOT EXISTS \"{name}\" ON records (kind, {value}, id)")
}

/// The statement for a query, and its values.
pub(super) fn question(query: &Query) -> (String, Vec<Sql>) {
    let mut sql = "SELECT id, fields FROM records WHERE kind = ?".to_owned();
    let mut values = vec![Sql::from(query.kind.clone())];
    let mut and = |condition: String, with: Vec<Sql>| {
        sql.push_str(&condition);
        values.extend(with);
    };
    let order = match &query.by {
        None => {
            if let Some(after) = &query.after {
                and(" AND id > ?".into(), vec![after.id.clone().into()]);
            }
            "id".to_owned()
        }
        Some(by) => {
            // Whole numbers only, as the contract says. SQLite alone would take
            // `true` for 1.
            let (v, path) = (value(by), path(by));
            let whole = format!("typeof({v}) = 'integer'");
            and(
                format!(" AND {whole} AND json_type(fields, {path}) = 'integer'"),
                vec![],
            );
            if let Some(from) = query.from {
                and(format!(" AND {v} >= ?"), vec![from.into()]);
            }
            if let Some(to) = query.to {
                and(format!(" AND {v} < ?"), vec![to.into()]);
            }
            if let Some(after) = &query.after
                && let Some(last) = after.value
            {
                let id = after.id.clone();
                and(
                    format!(" AND {v} >= ? AND ({v} > ? OR id > ?)"),
                    vec![last.into(), last.into(), id.into()],
                );
            }
            format!("{v}, id")
        }
    };
    let limit = i64::try_from(query.limit).unwrap_or(i64::MAX);
    and(format!(" ORDER BY {order} LIMIT ?"), vec![limit.into()]);
    (sql, values)
}

pub(super) fn records(conn: &Connection, query: &Query) -> Result<Seen<Vec<Record>>> {
    let (sql, values) = question(query);
    let mut find = conn.prepare_cached(&sql)?;
    let mut found = find.query(params_from_iter(values))?;
    let mut it = Vec::new();
    while let Some(r) = found.next()? {
        it.push(Record {
            kind: query.kind.clone(),
            id: r.get(0)?,
            fields: read_json(&r.get::<_, String>(1)?)?,
        });
    }
    let rev = revision(conn)?;
    Ok(Seen { rev, it })
}

pub(super) fn did_name(did: Did) -> &'static str {
    match did {
        Did::Added => "added",
        Did::Changed => "changed",
        Did::Removed => "removed",
    }
}

pub(super) fn history(conn: &Connection, kind: &str, id: &str) -> Result<Vec<Was>> {
    let sql = "SELECT rev, did, before, at, user, through FROM changes JOIN saves USING (rev)
               WHERE kind = ?1 AND id = ?2 ORDER BY rev DESC";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query([kind, id])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        let did = match r.get::<_, String>(1)?.as_str() {
            "added" => Did::Added,
            "changed" => Did::Changed,
            "removed" => Did::Removed,
            other => {
                let (file, why) = (String::new(), format!("a change says {other}"));
                return Err(Error::Damaged { file, why });
            }
        };
        out.push(Was {
            rev: r.get(0)?,
            by: By {
                at: r.get(3)?,
                user: r.get(4)?,
                through: r.get(5)?,
                request: None,
            },
            did,
            before: read_json(&r.get::<_, String>(2)?)?,
        });
    }
    Ok(out)
}

pub(super) fn memo(conn: &Connection, runner: &str) -> Result<Value> {
    let mut find = conn.prepare_cached("SELECT memo FROM memos WHERE runner = ?1")?;
    let found: Option<String> = find.query_row([runner], |r| r.get(0)).optional()?;
    found.map_or(Ok(Value::Null), |text| read_json(&text))
}

pub(super) fn usage(conn: &Connection) -> Result<BTreeMap<String, Usage>> {
    let mut find = conn.prepare_cached("SELECT label, now, old FROM usage")?;
    let found = find.query_map([], |r| {
        let bytes = |n| r.get::<_, i64>(n).map(|b| b as u64);
        let (now, old) = (bytes(1)?, bytes(2)?);
        Ok((r.get(0)?, Usage { now, old }))
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}
