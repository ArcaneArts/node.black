//! Which index to go by.
//!
//! SQLite does not know how many records each test leaves. If a list is sorted,
//! it likes to walk the index of that field, and tests every record on the way.
//! That is right if many of them match, and reads everything if few do. So the
//! ones that match are counted first, in the index, and not past the point
//! where it stops to matter.

use super::read::{index_name, sql, value};
use crate::Result;
use nbk_driver::{ID, Is, Only, Query, Test, Value};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params_from_iter};
use std::collections::BTreeMap;

/// What a query says about one field, as far as an index can use it.
#[derive(Default)]
struct Part {
    tests: Vec<String>,
    values: Vec<Sql>,
    /// It has to be one of a few values, and not only in a range.
    exact: bool,
}

/// Names the index to use, for after `FROM records`. Nothing, if SQLite may
/// choose. `sorted` is whether the order matters and only the first ones are
/// needed.
pub(super) fn choose(conn: &Connection, query: &Query, sorted: bool) -> Result<String> {
    let mut parts: BTreeMap<&str, Part> = BTreeMap::new();
    for test in &query.only {
        if let Test::Only(only) = test {
            if only.field == ID && matches!(only.is, Is::Equal | Is::OneOf) {
                return Ok(String::new()); // Nothing is quicker than that.
            }
            add(&mut parts, only);
        }
    }
    let first = query.sort.first().filter(|_| sorted);
    // These it gets right by itself: one value, sorted by ID, and a range that is
    // sorted by the same field.
    let simple = match (parts.len(), parts.first_key_value()) {
        (0, _) => true,
        (1, Some((field, part))) if sorted => match first {
            Some(sort) => sort.field == *field,
            None => part.exact && part.tests == ["="],
        },
        _ => false,
    };
    if simple {
        return Ok(String::new());
    }

    let mut there = conn.prepare_cached("SELECT 1 FROM sqlite_master WHERE name = ?1")?;
    let mut has_index = |field: &str| there.exists([index_name(field)]);
    let mut highest = conn.prepare_cached("SELECT max(rowid) FROM records")?;
    let all: Option<i64> = highest.query_row([], |r| r.get(0)).optional()?.flatten();
    let all = all.unwrap_or(0).max(1) as f64;
    // Walking in order until there are enough reads `wanted * all / matching`
    // records. Going by the match reads `matching`, and then sorts them.
    let walks = match first {
        Some(sort) => (sort.down || !sort.empty_last) && has_index(&sort.field)?,
        None => sorted,
    };
    let wanted = (query.limit as f64).clamp(1.0, all);
    let enough = if walks { (wanted * all).sqrt() } else { all };
    let enough = (enough as i64).clamp(100, 100_000);

    let mut best: Option<(i64, &str)> = None;
    for (field, part) in &parts {
        if !has_index(field)? {
            continue;
        }
        let sql = format!(
            "SELECT count(*) FROM (SELECT 1 FROM records INDEXED BY {} WHERE kind = ? AND {} LIMIT ?)",
            quoted(field),
            part.conditions(field).join(" AND "),
        );
        let limit = best.map_or(enough + 1, |(least, _)| least);
        let kind = [query.kind.clone().into()].into_iter();
        let values = kind
            .chain(part.values.iter().cloned())
            .chain([limit.into()]);
        let count = conn
            .prepare_cached(&sql)?
            .query_row(params_from_iter(values), |r| r.get::<_, i64>(0))?;
        if best.is_none_or(|(least, _)| count < least) {
            best = Some((count, field));
        }
    }
    Ok(match best {
        Some((count, field)) if count <= enough || !walks => {
            format!("INDEXED BY {}", quoted(field))
        }
        _ => String::new(),
    })
}

fn quoted(field: &str) -> String {
    format!("\"{}\"", index_name(field).replace('"', "\"\""))
}

fn add<'a>(parts: &mut BTreeMap<&'a str, Part>, only: &'a Only) {
    let all: Vec<&Value> = match only.is {
        Is::OneOf => only.value.as_array().into_iter().flatten().collect(),
        Is::Equal | Is::Below | Is::AtLeast => vec![&only.value],
        Is::There => vec![],
        Is::Not | Is::Has | Is::Missing => return,
    };
    let all: Vec<_> = all.into_iter().filter(|value| !value.is_null()).collect();
    if (all.is_empty() && only.is != Is::There) || only.field == ID {
        return; // Finds nothing, or is not in an index of ours.
    }
    let part = parts.entry(&only.field).or_default();
    part.tests.push(match only.is {
        Is::There => ">= -9e999".into(),
        Is::Below => "<".into(),
        Is::AtLeast => ">=".into(),
        Is::Equal => "=".into(),
        _ => format!("IN {}", vec!["?"; all.len()].join(", ")),
    });
    part.exact |= matches!(only.is, Is::Equal | Is::OneOf);
    part.values.extend(all.into_iter().map(sql));
}

impl Part {
    fn conditions(&self, field: &str) -> Vec<String> {
        let v = value(field);
        let one = |test: &String| match test.split_once(' ') {
            Some(("IN", all)) => format!("{v} COLLATE NOCASE IN ({all})"),
            Some((how, bound)) => format!("{v} {how} {bound} COLLATE NOCASE"),
            None => format!("{v} {test} ? COLLATE NOCASE"),
        };
        self.tests.iter().map(one).collect()
    }
}
