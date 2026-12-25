//! Asking for records.

use crate::Inner;
use crate::drivers::Work;
use crate::find::Found;
use crate::people::Me;
use nbk_core::*;
use nbk_driver::{ID, Is, Kind, Query, Record, Tally, Test, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The most records in one answer.
const MOST: usize = 1000;

impl Inner {
    pub fn get_record(&self, me: &Me, at: &Found, work: &Work) -> Result<nbk_core::Found> {
        let Some(Part::Record { kind, id }) = &at.part else {
            let why = "name a record, as in node:k29x#kind/id";
            return Err(Error::bad_input("ref", why));
        };
        let shape = self.asks_for(at, kind)?;
        let (rev, record) = self.eyes(me, at)?.one(kind, id)?;
        let missing = || Error::not_found(format!("{kind} {id}"));
        let record = vec![record.ok_or_else(missing)?];
        let mut shown = self.shown(me, at, &shape, kind, record, work)?;
        let record = shown.pop().ok_or_else(missing)?;
        self.looked_at(me, at, &shape);
        Ok(nbk_core::Found { record, rev })
    }

    pub fn query(&self, me: &Me, at: &Found, mut query: Query, work: &Work) -> Result<Records> {
        at.whole()?;
        let kind = self.fields_exist(at, &query, &[])?;
        // Nothing for a limit that was forgotten would look like there is
        // nothing.
        let limit = match query.limit {
            0 => 100,
            limit => limit.min(MOST),
        };
        query.limit = limit + 1;
        let (rev, mut items) = self.eyes(me, at)?.several(&query)?;
        let more = items.len() > limit;
        items.truncate(limit);
        if !items.is_empty() && !is_theirs(&kind, &query.kind) {
            self.was_read(me, at);
        }
        let items = self.shown(me, at, &kind, &query.kind, items, work)?;
        Ok(Records { items, rev, more })
    }

    pub fn tally(&self, me: &Me, at: &Found, ask: &op::CountRecords) -> Result<Vec<Tally>> {
        at.whole()?;
        let sums: Vec<_> = ask.sums.iter().map(String::as_str).collect();
        let mut named = sums.clone();
        named.extend(ask.by.as_deref());
        self.fields_exist(at, &ask.query, &named)?;
        let eyes = self.eyes(me, at)?;
        let found = eyes.tallied(&ask.query, ask.by.as_deref(), &sums)?;
        let kind = self.kind_of(&at.place, &at.entry)?;
        if found.iter().any(|it| it.count > 0) && !is_theirs(&kind, &ask.query.kind) {
            self.was_read(me, at);
        }
        Ok(found)
    }

    /// What changed since a revision, for a device that keeps a copy.
    pub fn record_changes(
        &self,
        me: &Me,
        at: &Found,
        ask: &op::RecordChanges,
        work: &Work,
    ) -> Result<ChangedRecords> {
        at.whole()?;
        let limit = crate::limit(ask.limit);
        let kind = self.kind_of(&at.place, &at.entry)?;
        let eyes = self.eyes(me, at)?;
        let own = format!("{}/", me.id());
        // The revision before anything is read. What is saved meanwhile comes
        // with the next question.
        let mut rev = at.entry.inside.unwrap_or(0).max(ask.after);
        let mut all = Vec::new();
        let mut more = false;
        for def in kind.records.iter().filter(|def| !def.closed) {
            let (of, node) = (&def.id, &at.entry.id);
            let changed = self.storage.changed(node, of, ask.after, limit);
            let changed = changed.map_err(|e| self.wrong(e))?.it;
            if changed.len() >= limit
                && let Some(last) = changed.last()
            {
                // There may be more of this type after that.
                rev = rev.min(last.rev);
                more = true;
            }
            for mut moved in changed {
                if def.personal {
                    match moved.id.strip_prefix(&own) {
                        Some(id) => moved.id = id.to_owned(),
                        None => continue,
                    }
                }
                all.push((moved, of.clone()));
            }
        }
        all.retain(|(moved, _)| moved.rev <= rev && (ask.after > 0 || !moved.removed));
        all.sort_by_key(|(moved, _)| moved.rev);
        let mut found = BTreeMap::new();
        for def in &kind.records {
            let there = all.iter().filter(|(m, of)| *of == def.id && !m.removed);
            let ids: Vec<Value> = there.map(|(m, _)| m.id.as_str().into()).collect();
            for ids in ids.chunks(500) {
                let query = Query::of(&def.id, ids.len()).only(ID, Is::OneOf, ids.to_vec());
                let records = eyes.several(&query)?.1;
                for record in self.shown(me, at, &kind, &def.id, records, work)? {
                    found.insert((record.kind.clone(), record.id.clone()), record);
                }
            }
        }
        let kind_of = kind.clone();
        let items = all.into_iter().map(|(moved, kind)| ChangedRecord {
            record: found.remove(&(kind.clone(), moved.id.clone())),
            kind,
            id: moved.id,
            rev: moved.rev,
        });
        let items: Vec<_> = items.collect();
        if items.iter().any(|item| !is_theirs(&kind_of, &item.kind)) {
            self.was_read(me, at);
        }
        Ok(ChangedRecords { items, rev, more })
    }

    /// The kind, if it has records of this type.
    fn asks_for(&self, at: &Found, record: &str) -> Result<Arc<Kind>> {
        let kind = self.kind_of(&at.place, &at.entry)?;
        if kind.record(record).is_none() {
            let why = format!("a {} has no records called {record:?}", kind.name);
            return Err(Error::bad_input("kind", why));
        }
        self.only_open(&kind, record)?;
        Ok(kind)
    }

    /// An error for a type of record that only the driver reads.
    pub fn only_open(&self, kind: &Kind, record: &str) -> Result<()> {
        match kind.record(record).is_some_and(|def| def.closed) {
            true => Err(Error::unsupported(format!(
                "reading or changing what is in a {} from outside. It has actions for that",
                kind.name
            ))),
            false => Ok(()),
        }
    }

    /// A field that is not there would only ever be missing, and whoever asked
    /// would look for the mistake in the wrong place.
    fn fields_exist(&self, at: &Found, query: &Query, more: &[&str]) -> Result<Arc<Kind>> {
        let kind = self.asks_for(at, &query.kind)?;
        let def = kind.record(&query.kind);
        let known = def.into_iter().flat_map(|def| &def.fields);
        // What is worked out is not stored, so nothing can be found by it.
        let known = known.filter(|field| !field.worked_out);
        let known: Vec<_> = known.map(|field| field.id.as_str()).collect();
        let mut asked = more.to_vec();
        query.only.iter().for_each(|test| named(test, &mut asked));
        asked.extend(query.sort.iter().map(|sort| sort.field.as_str()));
        for field in asked {
            if field != ID && !known.contains(&field) {
                let why = format!("there is no such field. There are {}", known.join(", "));
                return Err(Error::bad_input(field, why));
            }
        }
        Ok(kind)
    }

    /// Adds what the driver works out, and takes nothing else from it.
    fn shown(
        &self,
        me: &Me,
        at: &Found,
        kind: &Kind,
        of: &str,
        mut records: Vec<Record>,
        work: &Work,
    ) -> Result<Vec<Record>> {
        let def = kind.record(of);
        let fields = def.into_iter().flat_map(|def| &def.fields);
        let worked_out: Vec<_> = fields.filter(|f| f.worked_out).collect();
        if worked_out.is_empty() || records.is_empty() {
            return Ok(records);
        }
        let known = self.drivers.get(&at.entry.kind)?;
        let cx = self.cx(me, at)?;
        let show = known.driver.show(&cx, records.clone());
        let shown = work.ask(self.patience, &kind.name, show)?;
        for (record, mut shown) in records.iter_mut().zip(shown) {
            for field in worked_out.iter().filter(|_| record.id == shown.id) {
                if let Some(value) = shown.fields.remove(&field.id) {
                    record.fields.insert(field.id.clone(), value);
                }
            }
        }
        Ok(records)
    }
}

/// The fields a test looks at.
fn named<'a>(test: &'a Test, out: &mut Vec<&'a str>) {
    match test {
        Test::Only(only) => out.push(&only.field),
        Test::All { all: tests } | Test::Any { any: tests } | Test::None { none: tests } => {
            tests.iter().for_each(|test| named(test, out));
        }
    }
}

/// Whether records of a type are only ever their owner's. That those are there is
/// nobody else's business, so reading them is in no log.
fn is_theirs(kind: &Kind, record: &str) -> bool {
    kind.record(record).is_some_and(|def| def.personal)
}
