//! What a step has changed so far, before any of it is saved. So the second call
//! of a step finds what the first one did.

use nbk_driver::{Change, ID, Is, Query, Record, Tally, Test, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Records as they will be, the way storage knows them. `None` is one that will
/// be gone.
#[derive(Default)]
pub(crate) struct Ahead(BTreeMap<(String, String), Option<Record>>);

impl Ahead {
    /// Takes in a change. `now` is the record before all of this, for one that was
    /// not touched yet.
    pub fn take(&mut self, change: &Change, now: impl FnOnce() -> Option<Record>) {
        let (kind, id) = match change {
            Change::Put(record) | Change::Patch(record) => (&record.kind, &record.id),
            Change::Remove { kind, id } => (kind, id),
            Change::Contents(_) => return,
        };
        let key = (kind.clone(), id.clone());
        let after = match change {
            Change::Put(record) => Some(record.clone()),
            Change::Patch(patch) => {
                let there = self.0.remove(&key).unwrap_or_else(now);
                there.map(|mut record| {
                    record.fields.extend(patch.fields.clone());
                    record
                })
            }
            _ => None,
        };
        let after = after.map(|mut record| {
            record.fields.retain(|_, value| !value.is_null());
            record
        });
        self.0.insert(key, after);
    }

    /// One record, if this step has touched it.
    pub fn one(&self, kind: &str, id: &str) -> Option<Option<Record>> {
        self.0.get(&(kind.to_owned(), id.to_owned())).cloned()
    }

    /// The same query without what this step has touched, or `None` if it has
    /// touched nothing of that type.
    pub fn others(&self, query: &Query) -> Option<Query> {
        let of_kind = self.0.keys().filter(|(kind, _)| *kind == query.kind);
        let ids: Vec<_> = of_kind.map(|(_, id)| Value::from(id.as_str())).collect();
        if ids.is_empty() {
            return None;
        }
        let none = vec![Test::only(ID, Is::OneOf, ids)];
        Some(query.clone().test(Test::None { none }))
    }

    fn found<'a>(&'a self, query: &'a Query) -> impl Iterator<Item = &'a Record> {
        let there = self.0.values().flatten();
        there.filter(move |record| query.holds(record))
    }

    /// Puts what this step has touched among the others.
    pub fn among(&self, query: &Query, mut others: Vec<Record>) -> Vec<Record> {
        let ours = self.found(query).filter(|record| {
            let after = query.after.as_ref();
            after.is_none_or(|after| query.order(&query.place(record), after) == Ordering::Greater)
        });
        others.extend(ours.cloned());
        others.sort_by(|a, b| query.order(&query.place(a), &query.place(b)));
        others.truncate(query.limit);
        others
    }

    /// Counts what this step has touched along with the others.
    pub fn counted(
        &self,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
        mut others: Vec<Tally>,
    ) -> Vec<Tally> {
        for record in self.found(query) {
            let field = |name: &str| record.fields.get(name).cloned().unwrap_or_default();
            let value = by.map(field).unwrap_or_default();
            let at = others.iter().position(|one| one.value == value);
            let at = at.unwrap_or_else(|| {
                others.push(Tally {
                    value,
                    count: 0,
                    sums: vec![0.0; sums.len()],
                });
                others.len() - 1
            });
            others[at].count += 1;
            for (sum, name) in others[at].sums.iter_mut().zip(sums) {
                *sum += field(name).as_f64().unwrap_or_default();
            }
        }
        Tally::sort(&mut others);
        others
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(id: &str, count: i64) -> Record {
        Record::new("thing", id).with("count", count)
    }

    /// What storage would answer.
    fn ask(all: &BTreeMap<String, Record>, query: &Query) -> Vec<Record> {
        let mut found: Vec<_> = all.values().filter(|r| query.holds(r)).cloned().collect();
        found.sort_by(|a, b| query.order(&query.place(a), &query.place(b)));
        found.retain(|record| {
            let after = query.after.as_ref();
            after.is_none_or(|after| query.order(&query.place(record), after) == Ordering::Greater)
        });
        found.truncate(query.limit);
        found
    }

    fn tally(all: &BTreeMap<String, Record>, query: &Query) -> Vec<Tally> {
        let empty = Ahead::default();
        let mut out = Vec::new();
        for record in all.values().filter(|record| query.holds(record)) {
            let mut one = Ahead::default();
            one.take(&Change::Put(record.clone()), || None);
            out = one.counted(query, Some("count"), &["count"], out);
        }
        empty.counted(query, Some("count"), &["count"], out)
    }

    /// Whatever a step has done so far, asking now gives the same as asking after
    /// it was saved.
    #[test]
    fn asking_before_a_save_is_like_asking_after_it() {
        for seed in 0..3000_u64 {
            let mut dice = seed;
            let mut roll = move |sides: u64| {
                dice = dice
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                (dice >> 33) % sides
            };
            let id = |n: u64| format!("t{n}");
            let there = (0..roll(8)).map(|_| thing(&id(roll(10)), roll(5) as i64));
            let before: BTreeMap<_, _> = there.map(|r| (r.id.clone(), r)).collect();
            let (mut after, mut ahead) = (before.clone(), Ahead::default());
            for _ in 0..roll(6) {
                let id = id(roll(10));
                let count = roll(5) as i64;
                let change = match (roll(3), after.contains_key(&id)) {
                    (0, true) => Change::Remove {
                        kind: "thing".into(),
                        id: id.clone(),
                    },
                    (1, true) => Change::Patch(thing(&id, count).with("more", 1)),
                    _ => Change::Put(thing(&id, count)),
                };
                ahead.take(&change, || before.get(&id).cloned());
                match change {
                    Change::Remove { .. } => drop(after.remove(&id)),
                    Change::Patch(patch) => {
                        let one = after.get_mut(&id).unwrap();
                        one.fields.extend(patch.fields);
                    }
                    Change::Put(record) => drop(after.insert(id, record)),
                    Change::Contents(_) => {}
                }
            }
            let mut query = Query::of("thing", 1 + roll(5) as usize);
            if roll(2) == 0 {
                query = query.only("count", Is::AtLeast, 2);
            }
            query = match roll(3) {
                0 => query,
                1 => query.up("count"),
                _ => query.down("count"),
            };
            if roll(3) == 0 {
                query.after = Some(query.place(&thing(&id(roll(10)), roll(5) as i64)));
            }
            let others = |query: &Query| ahead.others(query).unwrap_or_else(|| query.clone());
            let found = ahead.among(&query, ask(&before, &others(&query)));
            assert_eq!(found, ask(&after, &query), "seed {seed}");
            for (id, record) in &before {
                let one = ahead.one("thing", id).unwrap_or(Some(record.clone()));
                assert_eq!(one.as_ref(), after.get(id), "seed {seed}");
            }
            let counted = tally(&before, &others(&query));
            let counted = ahead.counted(&query, Some("count"), &["count"], counted);
            assert_eq!(counted, tally(&after, &query), "seed {seed}");
        }
    }
}
