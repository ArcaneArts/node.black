//! Questions to a node's own file.

use super::{choice, revision};
use crate::Result;
use crate::central::read_json;
use crate::types::{Seen, Usage};
use nbk_driver::{Fields, ID, Is, Only, Place, Query, Record, Tally, Test, Value};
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

/// The value of a field, as SQLite sees it. Yes and no become 1 and 0, and a
/// list becomes its text, which is how the contract orders them.
pub(super) fn value(field: &str) -> String {
    if field == ID {
        return "id".into();
    }
    format!("json_extract(fields, {})", path(field))
}

/// The JSON type of a field.
fn kind_of(field: &str) -> String {
    if field == ID {
        return "'text'".into();
    }
    format!("json_type(fields, {})", path(field))
}

/// The statement that makes the index for a field. Records of every type share
/// it if they have a field with the same name.
///
/// It starts with the type. An index for only one type would be smaller, but
/// SQLite then prefers the primary key, and reads and sorts everything.
pub(super) fn index(field: &str) -> String {
    let (name, value) = (index_name(field).replace('"', "\"\""), value(field));
    format!("CREATE INDEX IF NOT EXISTS \"{name}\" ON records (kind, {value} COLLATE NOCASE, id)")
}

pub(super) fn index_name(field: &str) -> String {
    format!("records by {field}")
}

pub(super) fn sql(value: &Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Bool(yes) => i64::from(*yes).into(),
        Value::Number(n) => match n.as_i64() {
            Some(whole) => whole.into(),
            None => n.as_f64().unwrap_or_default().into(),
        },
        Value::String(text) => text.clone().into(),
        other => other.to_string().into(),
    }
}

/// The JSON types a value is equal to, as SQLite calls them. Nothing is equal to
/// null.
fn types(value: &Value) -> Option<&'static str> {
    Some(match value {
        Value::Null => return None,
        Value::Bool(true) => "'true'",
        Value::Bool(false) => "'false'",
        Value::Number(_) => "'integer', 'real'",
        Value::String(_) => "'text'",
        Value::Array(_) => "'array'",
        Value::Object(_) => "'object'",
    })
}

/// A statement being put together, with its values.
#[derive(Default)]
struct Question {
    tests: Vec<String>,
    values: Vec<Sql>,
}

impl Question {
    fn new(query: &Query) -> Self {
        let mut out = Self::default();
        out.values.push(query.kind.clone().into());
        out.tests.push("kind = ?".into());
        for test in &query.only {
            let test = out.test(test);
            out.tests.push(test);
        }
        out
    }

    fn test(&mut self, test: &Test) -> String {
        let mut several = |tests: &[Test], how: &str, none: &str| {
            let tests: Vec<_> = tests.iter().map(|t| self.test(t)).collect();
            // A test on a missing value may be unknown to SQLite. Here it is no.
            let sure = tests.iter().map(|t| format!("ifnull({t}, 0)"));
            let all = sure.collect::<Vec<_>>().join(how);
            if all.is_empty() {
                none.to_owned()
            } else {
                format!("({all})")
            }
        };
        match test {
            Test::Only(only) => self.only(only),
            Test::All { all } => several(all, " AND ", "1"),
            Test::Any { any } => several(any, " OR ", "0"),
            Test::None { none } => format!("NOT {}", several(none, " OR ", "0")),
        }
    }

    /// One of several values. The first part can use the index, which ignores
    /// letter case. The rest says what matches exactly, for each type once.
    fn one_of(&mut self, v: &str, t: &str, all: &Value) -> String {
        let mut by_type: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for value in all.as_array().into_iter().flatten() {
            if let Some(types) = types(value) {
                self.values.push(sql(value));
                let number = format!("?{}", self.values.len());
                by_type.entry(types).or_default().push(number);
            }
        }
        if by_type.is_empty() {
            return "0".into();
        }
        let every: Vec<_> = by_type.values().flatten().cloned().collect();
        let exact = by_type
            .iter()
            .map(|(types, some)| format!("({v} IN ({}) AND {t} IN ({types}))", some.join(", ")));
        format!(
            "({v} COLLATE NOCASE IN ({}) AND ({}))",
            every.join(", "),
            exact.collect::<Vec<_>>().join(" OR ")
        )
    }

    fn bind(&mut self, value: &Value) -> &'static str {
        self.values.push(sql(value));
        "?"
    }

    /// Whether something equals a value exactly. `v` is the something and `t`
    /// its JSON type.
    fn equal(&mut self, v: &str, t: &str, value: &Value) -> String {
        let Some(types) = types(value) else {
            return "0".into();
        };
        // The first comparison can use the index, which ignores letter case.
        let (a, b) = (self.bind(value), self.bind(value));
        format!("({v} = {a} COLLATE NOCASE AND {v} = {b} AND {t} IN ({types}))")
    }

    fn only(&mut self, only: &Only) -> String {
        let (v, t) = (value(&only.field), kind_of(&only.field));
        let path = path(&only.field);
        match only.is {
            // Many IDs at once is how a driver looks up what it has.
            Is::OneOf if only.field == ID => {
                let all = only.value.as_array().into_iter().flatten();
                let ids: Vec<_> = all.map(|id| self.bind(id)).collect();
                format!("id IN ({})", ids.join(", "))
            }
            Is::Missing => format!("{v} IS NULL"),
            // Only a missing value comes before minus infinity. SQLite does not
            // skip the missing ones in an index for `IS NOT NULL`, so a list
            // with fewer than its limit would read every record there is.
            Is::There => format!("{v} >= -9e999 COLLATE NOCASE"),
            Is::Equal => self.equal(&v, &t, &only.value),
            Is::Not => format!("NOT ifnull({}, 0)", self.equal(&v, &t, &only.value)),
            Is::OneOf => self.one_of(&v, &t, &only.value),
            Is::Below | Is::AtLeast => {
                let types = match &only.value {
                    Value::Null => return "0".into(),
                    Value::Bool(_) | Value::Number(_) => "'integer', 'real'",
                    _ => "'text'",
                };
                let how = if only.is == Is::Below { "<" } else { ">=" };
                let bound = self.bind(&only.value);
                format!("({v} {how} {bound} COLLATE NOCASE AND typeof({v}) IN ({types}))")
            }
            Is::Has => {
                let mut either = Vec::new();
                if only.value.is_string() {
                    let part = self.bind(&only.value);
                    either.push(format!(
                        "({t} = 'text' AND instr(lower({v}), lower({part})) > 0)"
                    ));
                }
                let one = self.equal("one.value", "one.type", &only.value);
                either.push(format!(
                    "({t} = 'array' AND EXISTS (SELECT 1 FROM json_each(fields, {path}) AS one WHERE {one}))"
                ));
                format!("({})", either.join(" OR "))
            }
        }
    }

    /// Everything after a place: further by the first field, or the same there
    /// and further by the next, and so on down to the ID.
    fn after(&mut self, query: &Query, place: &Place) {
        let null = Value::Null;
        let mut ways = Vec::new();
        // Values are numbered here, because each is used more than once.
        let first = self.values.len() + 1;
        for i in 0..query.sort.len() {
            self.bind(place.values.get(i).unwrap_or(&null));
        }
        let id = self.values.len() + 1;
        self.values.push(place.id.clone().into());
        let mut same = String::new();
        for (i, sort) in query.sort.iter().enumerate() {
            let (v, p) = (value(&sort.field), first + i);
            let missing = place.values.get(i).is_none_or(Value::is_null);
            let last = sort.down || sort.empty_last;
            let further = match (sort.down, missing) {
                (_, true) if last => "0".into(),
                (_, true) => format!("{v} IS NOT NULL"),
                (false, _) if last => format!("({v} > ?{p} COLLATE NOCASE OR {v} IS NULL)"),
                (false, _) => format!("{v} > ?{p} COLLATE NOCASE"),
                (true, _) => format!("({v} < ?{p} COLLATE NOCASE OR {v} IS NULL)"),
            };
            if i == 0 && !last && !missing {
                // Says the same once more, in a way that lets SQLite start
                // reading the index at the right place.
                self.tests.push(format!("{v} >= ?{p} COLLATE NOCASE"));
            }
            ways.push(format!("({same}{further})"));
            same += &format!("{v} IS ?{p} COLLATE NOCASE AND ");
        }
        ways.push(format!("({same}id > ?{id})"));
        self.tests.push(format!("({})", ways.join(" OR ")));
    }
}

/// The statement for a query, and its values.
pub(super) fn question(conn: &Connection, query: &Query) -> Result<(String, Vec<Sql>)> {
    let mut q = Question::new(query);
    if let Some(place) = &query.after {
        q.after(query, place);
    }
    let mut order: Vec<_> = query
        .sort
        .iter()
        .map(|s| {
            let v = value(&s.field);
            match (s.down, s.empty_last) {
                (true, _) => format!("{v} COLLATE NOCASE DESC"),
                (false, true) => format!("{v} IS NULL, {v} COLLATE NOCASE"),
                (false, false) => format!("{v} COLLATE NOCASE"),
            }
        })
        .collect();
    order.push("id".into());
    q.values
        .push(i64::try_from(query.limit).unwrap_or(i64::MAX).into());
    let sql = format!(
        "SELECT id, fields FROM records {} WHERE {} ORDER BY {} LIMIT ?",
        choice::choose(conn, query, true)?,
        q.tests.join(" AND "),
        order.join(", ")
    );
    Ok((sql, q.values))
}

/// Counts what a query finds, for each value of a field or all together.
pub(super) fn tally(
    conn: &Connection,
    query: &Query,
    by: Option<&str>,
    sums: &[&str],
) -> Result<Seen<Vec<Tally>>> {
    let q = Question::new(query);
    // As JSON, so that yes and 1 are not the same.
    let group = by.map(|by| format!("nullif(fields -> {}, 'null')", path(by)));
    let mut sql = format!("SELECT {}, count(*)", group.as_deref().unwrap_or("NULL"));
    for field in sums {
        let (v, t) = (value(field), kind_of(field));
        let number = format!("{t} IN ('integer', 'real')");
        sql += &format!(", total(CASE WHEN {number} THEN {v} END)");
    }
    let by_index = choice::choose(conn, query, false)?;
    sql += &format!(" FROM records {by_index} WHERE {}", q.tests.join(" AND "));
    if group.is_some() {
        sql += " GROUP BY 1";
    }
    let mut find = conn.prepare_cached(&sql)?;
    let mut found = find.query(params_from_iter(q.values))?;
    let mut it = Vec::new();
    while let Some(r) = found.next()? {
        let value: Option<String> = r.get(0)?;
        let sum = |i| r.get::<_, f64>(2 + i);
        it.push(Tally {
            value: value.map_or(Ok(Value::Null), |text| read_json(&text))?,
            count: r.get::<_, i64>(1)? as u64,
            sums: (0..sums.len()).map(sum).collect::<rusqlite::Result<_>>()?,
        });
    }
    Tally::sort(&mut it);
    let rev = revision(conn)?;
    Ok(Seen { rev, it })
}

pub(super) fn records(conn: &Connection, query: &Query) -> Result<Seen<Vec<Record>>> {
    let (sql, values) = question(conn, query)?;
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
