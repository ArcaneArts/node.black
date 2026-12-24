//! Asking for records.

use crate::Inner;
use crate::find::Found;
use crate::people::Me;
use nbk_core::*;
use nbk_driver::{Kind, Query, Tally};
use std::sync::Arc;

/// The most records in one answer.
const MOST: usize = 1000;

impl Inner {
    pub fn get_record(&self, me: &Me, at: &Found) -> Result<nbk_core::Found> {
        let Some(Part::Record { kind, id }) = &at.part else {
            let why = "name a record, as in node:k29x#kind/id";
            return Err(Error::bad_input("ref", why));
        };
        self.asks_for(at, kind)?;
        let (rev, record) = self.eyes(me, at)?.one(kind, id)?;
        let missing = || Error::not_found(format!("{kind} {id}"));
        let record = record.ok_or_else(missing)?;
        self.storage.opened(nbk_store::Opened {
            node: at.entry.id.clone(),
            item: Some(at.at().to_string()),
            by: me.by(None),
        });
        Ok(nbk_core::Found { record, rev })
    }

    pub fn query(&self, me: &Me, at: &Found, mut query: Query) -> Result<Records> {
        at.whole()?;
        self.fields_exist(at, &query, &[])?;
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
        Ok(Records { items, rev, more })
    }

    pub fn tally(&self, me: &Me, at: &Found, ask: &op::CountRecords) -> Result<Vec<Tally>> {
        at.whole()?;
        let sums: Vec<_> = ask.sums.iter().map(String::as_str).collect();
        let mut named = sums.clone();
        named.extend(ask.by.as_deref());
        self.fields_exist(at, &ask.query, &named)?;
        let eyes = self.eyes(me, at)?;
        eyes.tallied(&ask.query, ask.by.as_deref(), &sums)
    }

    /// The kind, if it has records of this type.
    fn asks_for(&self, at: &Found, record: &str) -> Result<Arc<Kind>> {
        let kind = self.kind_of(&at.place, &at.entry)?;
        if kind.record(record).is_none() {
            let why = format!("a {} has no records called {record:?}", kind.name);
            return Err(Error::bad_input("kind", why));
        }
        Ok(kind)
    }

    /// A field that is not there would only ever be missing, and whoever asked
    /// would look for the mistake in the wrong place.
    fn fields_exist(&self, at: &Found, query: &Query, more: &[&str]) -> Result<()> {
        let kind = self.asks_for(at, &query.kind)?;
        let def = kind.record(&query.kind);
        let known = def.into_iter().flat_map(|def| &def.fields);
        let known: Vec<_> = known.map(|field| field.id.as_str()).collect();
        let only = query.only.iter().map(|only| only.field.as_str());
        let sort = query.sort.iter().map(|sort| sort.field.as_str());
        for field in only.chain(sort).chain(more.iter().copied()) {
            if !known.contains(&field) {
                let why = format!("there is no such field. There are {}", known.join(", "));
                return Err(Error::bad_input(field, why));
            }
        }
        Ok(())
    }
}
