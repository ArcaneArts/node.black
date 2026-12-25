//! Activity and access, one file per month.

mod layout;
mod month;

use crate::central::{read_json, write_json};
use crate::db::{Db, IfMissing};
use crate::disk::Flush;
use crate::note::Entry;
use crate::types::{Ask, By, Logged, Opened, Opening};
use crate::{Error, Result, hold};
use nbk_driver::Time;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Opening the same thing again within this time is the same line.
const SAME_VISIT: i64 = 5 * 60 * 1000;
/// Months that stay open: this one, and the one somebody looks back at.
const OPEN: usize = 2;
const READERS: usize = 1;

pub(crate) struct Logs {
    folder: PathBuf,
    flush: Flush,
    /// Open months, the last used at the end.
    open: Mutex<Vec<(String, Arc<Db>)>>,
    /// Openings that are not in a file yet.
    visits: Mutex<HashMap<Visitor, Vec<Visit>>>,
}

/// A line on its way from the central database, with its number.
pub(crate) type Numbered = (i64, Entry);

/// Months that something went wrong with, and what. One of them does not keep
/// the others from being written or read.
pub(crate) type Failed = BTreeMap<String, Error>;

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
    pub fn new(folder: PathBuf, flush: Flush) -> Self {
        Self {
            folder,
            flush,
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
        let db = Db::open(&path, layout::LAYOUT, IfMissing::Make, READERS, self.flush)?;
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
    /// already are skipped. Returns the numbers of those that are safe now.
    pub fn add(&self, lines: Vec<Numbered>, failed: &mut Failed) -> Vec<i64> {
        let mut safe = Vec::new();
        let mut months: BTreeMap<String, Vec<Numbered>> = BTreeMap::new();
        for line in lines {
            months
                .entry(month::month(line.1.by.at))
                .or_default()
                .push(line);
        }
        for (month, lines) in months {
            let numbers = lines.iter().map(|(number, _)| *number);
            let numbers: Vec<i64> = numbers.collect();
            let added = self.month(&month);
            match added.and_then(|db| db.write(move |conn| add(conn, &lines))) {
                Ok(()) => safe.extend(numbers),
                Err(e) => drop(failed.insert(month, e)),
            }
            passed!("lines are in a log");
        }
        safe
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
    ///
    /// `above` says what a node is in, for asking about a folder later.
    pub fn write_visits(&self, above: impl Fn(&str) -> Result<Vec<String>>) -> Result<Failed> {
        // Held until it is done, so nothing is written twice.
        let mut visits = hold(&self.visits);
        let mut failed = Failed::new();
        type Group = Vec<(Visitor, Visit, Vec<String>)>;
        let mut months: BTreeMap<String, Group> = BTreeMap::new();
        for (visitor, visits) in &*visits {
            let above = above(&visitor.node)?;
            for visit in visits {
                let month = month::month(visit.first);
                let month = months.entry(month).or_default();
                month.push((visitor.clone(), *visit, above.clone()));
            }
        }
        for (name, group) in months {
            let write = move |conn: &Connection| {
                let mut group = group.iter();
                group.try_for_each(|(who, its, above)| visit(conn, who, its, above))
            };
            if let Err(e) = self.month(&name).and_then(|db| db.write(write)) {
                failed.insert(name, e);
                continue;
            }
            visits.retain(|_, visits| {
                visits.retain(|visit| month::month(visit.first) != name);
                !visits.is_empty()
            });
        }
        Ok(failed)
    }

    /// Goes through the months, newest first, until there is enough.
    ///
    /// Stops at a month that cannot be read, or that lines could not be added
    /// to. What is newer is still shown, and asking for what comes before that
    /// gives the error.
    fn look<T>(
        &self,
        ask: &Ask,
        since: Option<Time>,
        mut failed: Failed,
        read: impl Fn(&Connection, usize) -> Result<Vec<T>>,
    ) -> Result<Vec<T>> {
        let newest = ask.before.map(|(at, _)| month::month(at));
        let oldest = since.map(month::month);
        let mut out = Vec::new();
        let mut months = self.months()?;
        months.extend(failed.keys().cloned());
        months.sort_unstable_by(|a, b| b.cmp(a));
        months.dedup();
        for month in months {
            if out.len() >= ask.limit || oldest.as_ref().is_some_and(|oldest| month < *oldest) {
                break;
            }
            if newest.as_ref().is_some_and(|newest| month > *newest) {
                continue;
            }
            let missing = ask.limit - out.len();
            let found = match failed.remove(&month) {
                Some(e) => Err(e),
                None => self
                    .month(&month)
                    .and_then(|db| db.read(|conn| read(conn, missing))),
            };
            match found {
                Err(_) if !out.is_empty() => break,
                found => out.extend(found?),
            }
        }
        Ok(out)
    }

    /// `failed` are the months that lines are still waiting for.
    pub fn activity(&self, ask: &Ask, failed: Failed) -> Result<Vec<Logged>> {
        self.look(ask, ask.since, failed, |conn, limit| {
            let lines = Lines {
                table: "activity",
                time: "at",
                until: "at",
                below: "activity_below AS its JOIN activity AS line ON line.rowid = its.line",
            };
            let read = |r: &Row<'_>| -> Result<Logged> {
                let entry: Entry = read_json(&r.get::<_, String>(1)?)?;
                Ok(Logged {
                    number: r.get(0)?,
                    node: entry.node,
                    by: entry.by,
                    line: entry.line,
                    above: entry.above,
                })
            };
            let mut out = Vec::new();
            if ask.within.is_empty() {
                let (from, values) = lines.ask(ask, limit);
                let mut find = conn.prepare(&format!("SELECT line.number, entry {from}"))?;
                let mut found = find.query(params_from_iter(values))?;
                while let Some(r) = found.next()? {
                    out.push(read(r)?);
                }
                return Ok(out);
            }
            // The newest of each place, and then the newest of those. What is in
            // two of them is one line.
            let mut newest: BTreeSet<Reverse<(Time, i64, i64)>> = BTreeSet::new();
            for place in &ask.within {
                let ask = Ask {
                    below: Some(place.clone()),
                    ..ask.clone()
                };
                let (from, values) = lines.ask(&ask, limit);
                let mut find = conn
                    .prepare_cached(&format!("SELECT line.at, line.number, line.rowid {from}"))?;
                let mut found = find.query(params_from_iter(values))?;
                while let Some(r) = found.next()? {
                    newest.insert(Reverse((r.get(0)?, r.get(1)?, r.get(2)?)));
                }
                while newest.len() > limit {
                    newest.pop_last();
                }
            }
            let mut find =
                conn.prepare_cached("SELECT number, entry FROM activity WHERE rowid = ?1")?;
            for Reverse((_, _, line)) in newest {
                let mut found = find.query([line])?;
                if let Some(r) = found.next()? {
                    out.push(read(r)?);
                }
            }
            Ok(out)
        })
    }

    /// `failed` are the months that visits are still waiting for.
    pub fn openings(&self, ask: &Ask, failed: Failed) -> Result<Vec<Opening>> {
        // A visit is in the month it started in, so one month earlier as well.
        let a_month = 31 * 24 * 60 * 60 * 1000;
        let since = ask.since.map(|at| at.saturating_sub(a_month));
        self.look(ask, since, failed, |conn, limit| {
            let lines = Lines {
                table: "opens",
                time: "first",
                until: "last",
                below: "opens_below AS its JOIN opens AS line ON line.number = its.number",
            };
            let (from, values) = lines.ask(ask, limit);
            let sql = format!(
                "SELECT line.number, node, item, user, through, line.first, last, times, really {from}"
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
    let sql = "INSERT INTO activity VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    let mut add = conn.prepare_cached(sql)?;
    let sql = "INSERT INTO activity_below VALUES (?1, ?2, ?3, ?4)";
    let mut below = conn.prepare_cached(sql)?;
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
            text,
            entry.by.through
        ])?;
        let line = conn.last_insert_rowid();
        let itself = [entry.node.clone()];
        let above = if entry.above.is_empty() {
            &itself[..]
        } else {
            &entry.above
        };
        for folder in above {
            below.execute(params![folder, entry.by.at, number, line])?;
        }
    }
    Ok(())
}

/// Adds one visit to its month, or makes the last one longer.
fn visit(conn: &Connection, who: &Visitor, visit: &Visit, above: &[String]) -> Result<()> {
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
        let first = known.first;
        known.stretch(visit.first, visit.last, visit.times);
        if known.first != first {
            let sql = "UPDATE opens_below SET first = ?3 WHERE first = ?2 AND number = ?1";
            conn.execute(sql, params![number, first, known.first])?;
        }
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
    let number = conn.last_insert_rowid();
    let mut below = conn.prepare_cached("INSERT INTO opens_below VALUES (?1, ?2, ?3)")?;
    for folder in above {
        below.execute(params![folder, visit.first, number])?;
    }
    Ok(())
}

/// One of the two lists, and how to ask about it.
struct Lines {
    table: &'static str,
    /// What it is sorted by.
    time: &'static str,
    /// Until when a line goes on.
    until: &'static str,
    /// The list joined with the folders each line is in.
    below: &'static str,
}

impl Lines {
    /// Everything of a question after the columns, newest first, with its
    /// values. The list is called `line` in it.
    fn ask(&self, ask: &Ask, limit: usize) -> (String, Vec<Sql>) {
        let mut conditions = vec!["true".to_owned()];
        let mut values: Vec<Sql> = Vec::new();
        let mut only = |condition: String, value: Sql| {
            conditions.push(condition);
            values.push(value);
        };
        // The folders are sorted the same way, so a folder with few lines is
        // found without going through all of them.
        let (from, its) = match &ask.below {
            Some(folder) => {
                only("its.folder = ?".into(), folder.clone().into());
                (self.below.to_owned(), "its")
            }
            None => (format!("{} AS line", self.table), "line"),
        };
        if let Some(node) = &ask.node {
            only("node = ?".into(), node.clone().into());
        }
        if let Some(user) = &ask.user {
            only("user = ?".into(), user.clone().into());
        }
        if let Some(through) = &ask.through {
            only("through = ?".into(), through.clone().into());
        }
        if let Some(since) = ask.since {
            only(format!("line.{} >= ?", self.until), since.into());
        }
        let time = self.time;
        if let Some((at, number)) = ask.before {
            conditions.push(format!("({its}.{time}, {its}.number) < (?, ?)"));
            values.extend([at.into(), number.into()]);
        }
        values.push(i64::try_from(limit).unwrap_or(i64::MAX).into());
        let conditions = conditions.join(" AND ");
        let from = format!(
            "FROM {from} WHERE {conditions}
             ORDER BY {its}.{time} DESC, {its}.number DESC LIMIT ?"
        );
        (from, values)
    }
}
