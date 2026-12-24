//! Activity and access, one file per month.

mod layout;
mod month;

use crate::central::{read_json, write_json};
use crate::db::{Db, IfMissing};
use crate::note::Entry;
use crate::types::{Ask, By, Logged, Opened, Opening};
use crate::{Error, Result, hold};
use nbk_driver::Time;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Opening the same thing again within this time is the same line.
const SAME_VISIT: i64 = 5 * 60 * 1000;
/// Months that stay open: this one, and the one somebody looks back at.
const OPEN: usize = 2;
const READERS: usize = 1;

pub(crate) struct Logs {
    folder: PathBuf,
    /// Open months, the last used at the end.
    open: Mutex<Vec<(String, Arc<Db>)>>,
    /// Openings that are not in a file yet.
    visits: Mutex<HashMap<Visitor, Vec<Visit>>>,
}

/// A line on its way from the central database, with its number.
pub(crate) type Numbered = (i64, Entry);

/// Who opened what.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Visitor {
    node: String,
    item: String,
    user: Option<String>,
    through: Option<String>,
    really: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct Visit {
    first: Time,
    last: Time,
    times: i64,
}

impl Logs {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            open: Mutex::default(),
            visits: Mutex::default(),
        }
    }

    fn month(&self, name: &str) -> Result<Arc<Db>> {
        let mut open = hold(&self.open);
        if let Some(i) = open.iter().position(|(month, _)| month == name) {
            let used = open.remove(i);
            let db = used.1.clone();
            open.push(used);
            return Ok(db);
        }
        let path = self.folder.join(format!("{name}.db"));
        let db = Db::open(&path, layout::LAYOUT, IfMissing::Make, READERS)?;
        let db = Arc::new(db);
        if open.len() >= OPEN {
            open.remove(0);
        }
        open.push((name.to_owned(), db.clone()));
        Ok(db)
    }

    /// The months there are, newest first.
    fn months(&self) -> Result<Vec<String>> {
        let about = |e| Error::io(&self.folder, &e);
        let mut months = Vec::new();
        for file in std::fs::read_dir(&self.folder).map_err(about)? {
            let name = file.map_err(about)?.file_name();
            if let Some(month) = name.to_str().and_then(|n| n.strip_suffix(".db")) {
                months.push(month.to_owned());
            }
        }
        months.sort_unstable_by(|a, b| b.cmp(a));
        Ok(months)
    }

    /// Adds lines, each to the month it happened in. Lines that are there
    /// already are skipped.
    pub fn add(&self, lines: Vec<Numbered>) -> Result<()> {
        let mut months: BTreeMap<String, Vec<Numbered>> = BTreeMap::new();
        for line in lines {
            months
                .entry(month::month(line.1.by.at))
                .or_default()
                .push(line);
        }
        for (month, lines) in months {
            self.month(&month)?.write(move |conn| add(conn, &lines))?;
            passed!("lines are in a log");
        }
        Ok(())
    }

    /// Notes that something was opened. Not in a file yet.
    pub fn opened(&self, opened: Opened) {
        let By {
            user,
            through,
            really,
            at,
            ..
        } = opened.by;
        let visitor = Visitor {
            node: opened.node,
            item: opened.item.unwrap_or_default(),
            user,
            through,
            really,
        };
        let mut visits = hold(&self.visits);
        let visits = visits.entry(visitor).or_default();
        match visits.last_mut() {
            Some(visit) if visit.is_same(at) => visit.stretch(at, at, 1),
            _ => visits.push(Visit {
                first: at,
                last: at,
                times: 1,
            }),
        }
    }

    /// Writes down everything that was opened. If that fails it is kept, to be
    /// tried again.
    pub fn write_visits(&self) -> Result<()> {
        // Held until it is done, so nothing is written twice.
        let mut visits = hold(&self.visits);
        let mut months: BTreeMap<String, Vec<(Visitor, Visit)>> = BTreeMap::new();
        for (visitor, visits) in &*visits {
            for visit in visits {
                let month = month::month(visit.first);
                let month = months.entry(month).or_default();
                month.push((visitor.clone(), *visit));
            }
        }
        for (name, group) in months {
            self.month(&name)?
                .write(move |conn| group.iter().try_for_each(|(who, v)| visit(conn, who, v)))?;
            visits.retain(|_, visits| {
                visits.retain(|visit| month::month(visit.first) != name);
                !visits.is_empty()
            });
        }
        Ok(())
    }

    /// Goes through the months, newest first, until there is enough.
    fn look<T>(
        &self,
        ask: &Ask,
        read: impl Fn(&Connection, usize) -> Result<Vec<T>>,
    ) -> Result<Vec<T>> {
        let newest = ask.before.map(|(at, _)| month::month(at));
        let mut out = Vec::new();
        for month in self.months()? {
            if out.len() >= ask.limit {
                break;
            }
            if newest.as_ref().is_some_and(|newest| month > *newest) {
                continue;
            }
            let missing = ask.limit - out.len();
            out.extend(self.month(&month)?.read(|conn| read(conn, missing))?);
        }
        Ok(out)
    }

    pub fn activity(&self, ask: &Ask) -> Result<Vec<Logged>> {
        self.look(ask, |conn, limit| {
            let (ending, values) = ending(ask, "at", limit);
            let mut find = conn.prepare(&format!("SELECT number, entry FROM activity {ending}"))?;
            let mut found = find.query(params_from_iter(values))?;
            let mut out = Vec::new();
            while let Some(r) = found.next()? {
                let entry: Entry = read_json(&r.get::<_, String>(1)?)?;
                out.push(Logged {
                    number: r.get(0)?,
                    node: entry.node,
                    by: entry.by,
                    line: entry.line,
                });
            }
            Ok(out)
        })
    }

    pub fn openings(&self, ask: &Ask) -> Result<Vec<Opening>> {
        self.look(ask, |conn, limit| {
            let (ending, values) = ending(ask, "first", limit);
            let sql = format!(
                "SELECT number, node, item, user, through, first, last, times, really
                 FROM opens {ending}"
            );
            let mut find = conn.prepare(&sql)?;
            let found = find.query_map(params_from_iter(values), |r| {
                let item: String = r.get(2)?;
                Ok(Opening {
                    number: r.get(0)?,
                    node: r.get(1)?,
                    item: (!item.is_empty()).then_some(item),
                    user: r.get(3)?,
                    through: r.get(4)?,
                    first: r.get(5)?,
                    last: r.get(6)?,
                    times: r.get(7)?,
                    really: r.get(8)?,
                })
            })?;
            Ok(found.collect::<rusqlite::Result<_>>()?)
        })
    }
}

impl Visit {
    fn is_same(&self, at: Time) -> bool {
        at >= self.first - SAME_VISIT && at <= self.last + SAME_VISIT
    }

    fn stretch(&mut self, first: Time, last: Time, times: i64) {
        self.first = self.first.min(first);
        self.last = self.last.max(last);
        self.times += times;
    }
}

/// Adds lines to one month.
///
/// The same line is the same number and the same text. The number alone is not
/// enough: if an older central database is put back, it gives numbers out again
/// that are in the logs already.
fn add(conn: &Connection, lines: &[Numbered]) -> Result<()> {
    let sql = "SELECT 1 FROM activity WHERE number = ?1 AND entry = ?2";
    let mut find = conn.prepare_cached(sql)?;
    let sql = "INSERT INTO activity VALUES (?1, ?2, ?3, ?4, ?5)";
    let mut add = conn.prepare_cached(sql)?;
    for (number, entry) in lines {
        let text = write_json(entry)?;
        if find.exists(params![number, text])? && !broken!("logs a repeated line twice") {
            continue;
        }
        add.execute(params![
            number,
            entry.by.at,
            entry.node,
            entry.by.user,
            text
        ])?;
    }
    Ok(())
}

/// Adds one visit to its month, or makes the last one longer.
fn visit(conn: &Connection, who: &Visitor, visit: &Visit) -> Result<()> {
    let sql = "SELECT number, first, last, times FROM opens
               WHERE node = ?1 AND item = ?2 AND user IS ?3 AND through IS ?4 AND really IS ?5
               ORDER BY first DESC LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    let key = params![who.node, who.item, who.user, who.through, who.really];
    let known = find.query_row(key, |r| {
        let visit = Visit {
            first: r.get(1)?,
            last: r.get(2)?,
            times: r.get(3)?,
        };
        Ok((r.get::<_, i64>(0)?, visit))
    });
    if let Some((number, mut known)) = known.optional()?
        && known.is_same(visit.first)
    {
        known.stretch(visit.first, visit.last, visit.times);
        let sql = "UPDATE opens SET first = ?2, last = ?3, times = ?4 WHERE number = ?1";
        conn.prepare_cached(sql)?
            .execute(params![number, known.first, known.last, known.times])?;
        return Ok(());
    }
    let sql = "INSERT INTO opens (node, item, user, through, first, last, times, really)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
    conn.prepare_cached(sql)?.execute(params![
        who.node,
        who.item,
        who.user,
        who.through,
        visit.first,
        visit.last,
        visit.times,
        who.really
    ])?;
    Ok(())
}

/// The part of a question that both lists share: which lines, newest first.
fn ending(ask: &Ask, time: &str, limit: usize) -> (String, Vec<Sql>) {
    let mut conditions = vec!["true".to_owned()];
    let mut values: Vec<Sql> = Vec::new();
    if let Some(node) = &ask.node {
        conditions.push("node = ?".into());
        values.push(node.clone().into());
    }
    if let Some(user) = &ask.user {
        conditions.push("user = ?".into());
        values.push(user.clone().into());
    }
    if let Some((at, number)) = ask.before {
        conditions.push(format!("({time}, number) < (?, ?)"));
        values.extend([at.into(), number.into()]);
    }
    values.push(i64::try_from(limit).unwrap_or(i64::MAX).into());
    let conditions = conditions.join(" AND ");
    let ending = format!("WHERE {conditions} ORDER BY {time} DESC, number DESC LIMIT ?");
    (ending, values)
}
