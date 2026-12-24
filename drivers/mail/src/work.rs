//! Changes on their way. Everything a call reads and changes goes through here,
//! so that a later step sees what an earlier one did, and only what is really
//! different is saved.

use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

type Key = (String, String);

#[derive(Default)]
struct Slot {
    before: Option<Fields>,
    after: Option<Fields>,
}

/// See above.
pub(crate) struct Work<'a> {
    pub cx: &'a Cx,
    slots: BTreeMap<Key, Slot>,
    /// Conversations whose messages changed.
    pub stale: BTreeSet<String>,
    /// Everything but the changes.
    pub out: Outcome,
}

impl<'a> Work<'a> {
    pub fn new(cx: &'a Cx) -> Self {
        Self {
            cx,
            slots: BTreeMap::new(),
            stale: BTreeSet::new(),
            out: Outcome::default(),
        }
    }

    fn keep(&mut self, kind: &str, id: &str, found: Option<Record>) {
        let key = (kind.to_owned(), id.to_owned());
        self.slots.entry(key).or_insert_with(|| {
            let before = found.map(|r| r.fields);
            Slot {
                after: before.clone(),
                before,
            }
        });
    }

    fn held(&self, kind: &str, id: &str) -> Option<Option<Record>> {
        let slot = self.slots.get(&(kind.to_owned(), id.to_owned()))?;
        Some(slot.after.clone().map(|fields| Record {
            kind: kind.into(),
            id: id.into(),
            fields,
        }))
    }

    /// Reads many records at once, so that looking at each is quick.
    pub async fn load(&mut self, kind: &str, ids: impl IntoIterator<Item = String>) -> Result<()> {
        let missing: BTreeSet<String> = ids
            .into_iter()
            .filter(|id| !self.slots.contains_key(&(kind.to_owned(), id.clone())))
            .collect();
        let missing: Vec<&str> = missing.iter().map(String::as_str).collect();
        for ids in missing.chunks(500) {
            for record in self.cx.find_all(kind, ids).await? {
                let id = record.id.clone();
                self.keep(kind, &id, Some(record));
            }
            // What was not found is worth knowing too.
            for id in ids {
                self.keep(kind, id, None);
            }
        }
        Ok(())
    }

    /// One record as it is now, if there is one.
    pub async fn find(&mut self, kind: &str, id: &str) -> Result<Option<Record>> {
        if let Some(held) = self.held(kind, id) {
            return Ok(held);
        }
        let found = self.cx.find(kind, id).await?;
        self.keep(kind, id, found.clone());
        Ok(found)
    }

    /// One record, or an error.
    pub async fn get(&mut self, kind: &str, id: &str) -> Result<Record> {
        let found = self.find(kind, id).await?;
        found.ok_or_else(|| Error::not_found(format!("{kind} {id}")))
    }

    /// Every record a query finds, with what was changed here. Not in any order.
    pub async fn all(&mut self, query: Query) -> Result<Vec<Record>> {
        for record in self.cx.all(query.clone()).await? {
            let id = record.id.clone();
            self.keep(&query.kind, &id, Some(record));
        }
        let kind = query.kind.clone();
        let mine = self.slots.iter().filter(|((k, _), _)| *k == kind);
        let mine = mine.filter_map(|((_, id), slot)| {
            Some(Record {
                kind: kind.clone(),
                id: id.clone(),
                fields: slot.after.clone()?,
            })
        });
        Ok(mine.filter(|r| query.holds(r)).collect())
    }

    /// Adds a record or changes one. Look at it with [`find`](Work::find) first,
    /// so that only the difference is saved.
    pub fn put(&mut self, record: Record) {
        let slot = self.slots.entry((record.kind, record.id)).or_default();
        let mut fields = record.fields;
        fields.retain(|_, v| !v.is_null());
        slot.after = Some(fields);
    }

    /// Removes a record that is there.
    pub fn remove(&mut self, kind: &str, id: &str) {
        let slot = self.slots.entry((kind.to_owned(), id.to_owned()));
        let there = || Slot {
            before: Some(Fields::new()),
            after: None,
        };
        slot.or_insert_with(there).after = None;
    }

    /// Adds a line to the activity list, with values from a record.
    pub fn say(&mut self, id: &str, about: &Record) {
        self.out = std::mem::take(&mut self.out).say(id, about);
    }
    /// Tells somebody, with values from a record.
    pub fn tell(&mut self, to: To, id: &str, about: &Record) {
        self.out = std::mem::take(&mut self.out).tell(to, id, about);
    }
    /// Asks for a runner to run at a moment.
    pub fn wake(&mut self, runner: &str, at: Time) {
        self.out = std::mem::take(&mut self.out).wake(runner, at);
    }

    /// Whether anything is different.
    pub fn is_empty(&self) -> bool {
        let same = self.slots.values().all(|s| s.before == s.after);
        same && self.out.activity.is_empty()
            && self.out.notices.is_empty()
            && self.out.wakes.is_empty()
    }

    /// What to save, and a clean start.
    pub fn take(&mut self) -> Outcome {
        let mut out = std::mem::take(&mut self.out);
        for ((kind, id), slot) in std::mem::take(&mut self.slots) {
            match (slot.before, slot.after) {
                (None, None) => {}
                (Some(_), None) => out.changes.push(Change::Remove { kind, id }),
                (None, Some(fields)) => {
                    out.changes.push(Change::Put(Record { kind, id, fields }));
                }
                (Some(mut before), Some(after)) => {
                    let mut fields = Fields::new();
                    for (name, value) in after {
                        if before.remove(&name).as_ref() != Some(&value) {
                            fields.insert(name, value);
                        }
                    }
                    // What is left was there and is not any more.
                    fields.extend(before.into_iter().map(|(name, _)| (name, Value::Null)));
                    if !fields.is_empty() {
                        out.changes.push(Change::Patch(Record { kind, id, fields }));
                    }
                }
            }
        }
        out
    }
}

/// Small helpers for the fields of a record.
pub(crate) trait Set {
    /// Sets a yes, or leaves the field out for a no. Missing is cheaper to skip
    /// when looking for the few that say yes.
    fn flag(&mut self, field: &str, yes: bool);
    /// Sets a value, or takes the field away.
    fn set(&mut self, field: &str, value: Option<impl Into<Value>>);
}

impl Set for Record {
    fn flag(&mut self, field: &str, yes: bool) {
        self.set(field, yes.then_some(true));
    }
    fn set(&mut self, field: &str, value: Option<impl Into<Value>>) {
        match value.map(Into::into) {
            Some(value) => self.fields.insert(field.into(), value),
            None => self.fields.remove(field),
        };
    }
}
