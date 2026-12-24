//! Using actions, and checking everything a driver returns before it is saved.

use crate::drivers::{EDITED, Known, Work, stored as with_ours};
use crate::find::Found;
use crate::host::Eyes;
use crate::people::Me;
use crate::{Inner, hold, not_yet};
use nbk_core::*;
use nbk_driver::{
    Activity, Call, Change, Cx, Driver, FieldDef, Fields, Holds, Kind, Outcome, Query, Record,
    SyncWay, Value, check_fields,
};
use nbk_store::{Base, By, Save, Saved};
use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;

/// Kinds of nodes whose fields people define, with the revision they were worked
/// out at.
pub(crate) type Defined = Mutex<HashMap<NodeId, (Rev, Arc<Kind>)>>;

/// One turn for each node that several want to change at once.
pub(crate) type Turns = Mutex<HashMap<NodeId, Arc<tokio::sync::Mutex<()>>>>;

/// How often to try again when somebody else was first.
const TRIES: usize = 20;

/// Something a driver returned, checked and ready to be saved.
pub(crate) struct Vetted {
    pub outcome: Outcome,
    /// The kind it was checked with, with what the core adds.
    pub kind: Arc<Kind>,
}

impl Inner {
    /// The kind of one node, with the fields people defined in it.
    pub fn kind_of(
        &self,
        place: &crate::place::Place,
        entry: &nbk_store::Entry,
    ) -> Result<Arc<Kind>> {
        let known = self.drivers.get(&entry.kind)?;
        let Some(by) = &known.kind.defined_by else {
            return Ok(known.kind.clone());
        };
        let rev = entry.inside.unwrap_or_default();
        if let Some((at, kind)) = hold(&self.defined).get(&place.id)
            && *at == rev
        {
            return Ok(kind.clone());
        }
        let eyes = self.host(&entry.id, known, None, false);
        let kind = Arc::new(defined(known, all(&eyes, by)?)?);
        let mut kept = hold(&self.defined);
        if kept.len() > 10_000 {
            kept.clear();
        }
        kept.insert(place.id.clone(), (rev, kind.clone()));
        Ok(kind)
    }

    /// The revisions a driver is about to look at: of the contents, and of the
    /// records. They are kept apart, and one save is about one of them.
    fn revs_now(&self, node: &str) -> Result<(Rev, Rev)> {
        let contents = self.storage.contents(node).map(|seen| seen.rev);
        let records = self.storage.records(node, &Query::of("", 0));
        let records = records.map(|seen| seen.rev);
        let wrong = |e| self.wrong(e);
        Ok((contents.map_err(wrong)?, records.map_err(wrong)?))
    }

    /// Works out a change and saves it. If somebody else changes the node in the
    /// meantime, it is worked out again from what is there then.
    ///
    /// `base` is for callers who would rather hear about that.
    pub fn change(
        &self,
        me: &Me,
        by: &By,
        node: &NodeId,
        base: Option<Base>,
        mut work_out: impl FnMut(&Found, &Arc<Eyes>, &Cx) -> Result<Vetted>,
    ) -> Result<(Saved, Option<i64>)> {
        let mut turn = None;
        for tries in 0.. {
            let (place, entry) = self.place(node)?;
            // Looked at each time, because it may have been taken away.
            let level = me.level(&place);
            let at = Found {
                place,
                entry,
                part: None,
                level,
            };
            let (contents, records) = self.revs_now(node.as_str())?;
            let eyes = self.eyes(me, &at)?;
            let cx = self.cx_with(me, &at, eyes.clone());
            let Vetted { outcome, kind } = work_out(&at, &eyes, &cx)?;
            let writes = |c: &Change| matches!(c, Change::Contents(_));
            let rev = if outcome.changes.iter().any(writes) {
                contents
            } else {
                records
            };
            let saved = self.storage.save(Save {
                node: node.to_string(),
                kind,
                by: by.clone(),
                base: base.unwrap_or(Base::Whole(rev)),
                runner: None,
                woken: None,
                tell: vec![],
                outcome,
                blobs: eyes.held(),
            });
            match saved {
                Ok(saved) => {
                    self.tell();
                    // Nothing changed if the revision did not.
                    let of = |saved: &Saved| {
                        let what = ["inside", "contents"];
                        self.live.number_of(&saved.node, saved.rev, &what)
                    };
                    let change = Some(&saved).filter(|saved| saved.rev != rev).and_then(of);
                    return Ok((saved, change));
                }
                Err(e) if Self::is_stale(&e) && base.is_none() && tries < TRIES => {
                    // From now on one after the other, or with many at once
                    // nobody would get through.
                    if turn.is_none() {
                        turn = self.turn(node);
                    }
                }
                Err(e) => return Err(self.wrong(e)),
            }
        }
        Err(Error::broken("ran out of numbers"))
    }

    /// Waits for a turn at a node, but not for longer than a driver may take.
    fn turn(&self, node: &NodeId) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        let turn = {
            let mut turns = hold(&self.turns);
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            turns.entry(node.clone()).or_default().clone()
        };
        let wait = async { tokio::time::timeout(self.patience, turn.lock_owned()).await };
        Handle::current().block_on(wait).ok()
    }

    pub fn call(&self, me: &Me, by: &By, at: &Found, ask: op::Call, work: &Work) -> Result<Called> {
        let known = self.drivers.get(&at.entry.kind)?;
        let base = ask.base.map(Base::Whole);
        let node = &at.place.id;
        let (saved, change) = self.change(me, by, node, base, |now, eyes, cx| {
            let kind = self.kind_of(&now.place, &now.entry)?;
            let missing = || Error::not_found(format!("action {}", ask.action));
            let def = kind.action(&ask.action).ok_or_else(missing)?;
            if now.level < Some(def.needs) {
                let needs = def.needs;
                return Err(Error::NoAccess { needs });
            }
            let mut call = Call {
                action: ask.action.clone(),
                input: self.input(me, &def.input, ask.input.clone(), eyes)?,
                ..Call::default()
            };
            match (&def.on, &ask.on, &at.part) {
                (Some(kind), Some(id), _) => call.on = Some(there(eyes, kind, id)?),
                // `node:k29x#event/ev1` says it as well.
                (Some(kind), None, Some(Part::Record { kind: other, id })) if kind == other => {
                    call.on = Some(there(eyes, kind, id)?);
                }
                (Some(kind), None, _) => {
                    let why = format!("say which {kind}, by its ID");
                    return Err(Error::bad_input("on", why));
                }
                (None, Some(_), _) => {
                    return Err(Error::bad_input(
                        "on",
                        "this action works on the node itself",
                    ));
                }
                (None, None, Some(Part::Path(path))) if def.below => {
                    call.at = Some(path.clone());
                }
                (None, None, _) if def.below => {
                    let why = "say which one, by its path below the node";
                    return Err(Error::bad_input("ref", why));
                }
                (None, None, None) => {}
                (None, None, Some(_)) => {
                    return Err(Error::bad_input(
                        "ref",
                        "this action works on the node itself",
                    ));
                }
            }
            let act = known.driver.act(cx, &call);
            let outcome = work.ask(self.patience, &kind.name, act)?;
            self.vet(cx, eyes, known, &kind, outcome, work)
        })?;
        Ok(Called {
            change,
            reply: saved.reply,
            rev: saved.rev,
        })
    }

    /// Checks what somebody sent for an action, and puts IDs where they used
    /// names and paths.
    fn input(&self, me: &Me, defs: &[FieldDef], mut input: Fields, eyes: &Eyes) -> Result<Fields> {
        for def in defs {
            if let Some(value) = input.get_mut(&def.id).filter(|v| !v.is_null()) {
                self.value(me, &def.id, &def.holds, value, eyes)?;
            }
        }
        check_fields(defs, &input)?;
        Ok(input)
    }

    fn value(
        &self,
        me: &Me,
        field: &str,
        holds: &Holds,
        value: &mut Value,
        eyes: &Eyes,
    ) -> Result<()> {
        if let Holds::Many(one) = holds {
            let mut all = value.as_array_mut().into_iter().flatten();
            return all.try_for_each(|value| self.value(me, field, one, value, eyes));
        }
        // Anything else of the wrong type is refused right after this.
        let Some(text) = value.as_str() else {
            return Ok(());
        };
        let new = match holds {
            Holds::User => {
                let found = self.person(text);
                let wrong = |_| Error::bad_input(field, format!("there is no user {text}"));
                found.map_err(wrong)?.id.to_string()
            }
            Holds::Node => {
                let target: Target = text.parse().map_err(|e: Error| match e {
                    Error::BadInput { why, .. } => Error::bad_input(field, why),
                    e => e,
                })?;
                // Pointing at something would tell whether it is there.
                let found = self.find(me, &target, false)?;
                if found.level.is_none() {
                    let needs = Level::Read;
                    return Err(Error::NoAccess { needs });
                }
                found.at().to_string()
            }
            Holds::Blob => {
                // Not just any blob whose name somebody knows.
                eyes.hold(self.uploads.find(me.id(), text)?);
                return Ok(());
            }
            Holds::Secret => return not_yet("typing a secret"),
            _ => return Ok(()),
        };
        *value = new.into();
        Ok(())
    }

    /// Checks everything a driver wants to happen, or a device. The driver has
    /// its own say about each record as well.
    pub fn vet(
        &self,
        cx: &Cx,
        eyes: &Eyes,
        known: &Known,
        kind: &Arc<Kind>,
        mut outcome: Outcome,
        work: &Work,
    ) -> Result<Vetted> {
        let mut kind = kind.clone();
        let by = known.kind.defined_by.as_deref();
        // What people define comes first, because the rest is checked by it.
        if let Some(by) = by {
            outcome
                .changes
                .sort_by_key(|change| kind_of(change) != Some(by));
        }
        let mut after = After {
            eyes,
            changed: BTreeMap::new(),
        };
        let mut changes = Vec::new();
        let mut defining = by.is_some();
        for change in std::mem::take(&mut outcome.changes) {
            let of = kind_of(&change).map(str::to_owned);
            if defining && of.as_deref() != by {
                defining = false;
                kind = after.kind(known, &kind)?;
            }
            let personal = of.as_deref().is_some_and(|of| eyes.is_personal(of));
            if !personal && cx.caller.level < Level::Write {
                let needs = Level::Write;
                return Err(Error::NoAccess { needs });
            }
            let change = after.apply(&kind, change)?;
            if let Some((of, id)) = record_of(&change) {
                let record = after.changed.get(&(of.to_owned(), id.to_owned()));
                let record = record.and_then(Option::as_ref);
                let check = known.driver.check(cx, of, record);
                work.ask(self.patience, &kind.name, check)?;
            }
            changes.push(eyes.stored(change)?);
        }
        if defining {
            kind = after.kind(known, &kind)?;
        }
        outcome.changes = changes;
        self.vet_words(&kind, &mut outcome)?;
        // Only the kind of a node with fields of its own is different from the
        // one that is there already.
        let kind = if Arc::ptr_eq(&kind, &known.kind) {
            known.stored.clone()
        } else {
            Arc::new(with_ours(&kind))
        };
        Ok(Vetted { outcome, kind })
    }

    /// Checks what a driver wants to say, and to whom.
    fn vet_words(&self, kind: &Kind, outcome: &mut Outcome) -> Result<()> {
        let missing =
            |what: &str, id: &str| Error::broken(format!("{} has no {what} called {id}", kind.id));
        for line in &outcome.activity {
            let ours = line.id.starts_with('_');
            let def = kind.activity.iter().find(|def| def.id == line.id);
            match def {
                Some(def) => all_there(&def.text, &line.values)?,
                None if ours => {}
                None => return Err(missing("line", &line.id)),
            }
        }
        for notice in std::mem::take(&mut outcome.notices) {
            let def = kind.notices.iter().find(|def| def.id == notice.id);
            let def = def.ok_or_else(|| missing("notice", &notice.id))?;
            all_there(&def.text, &notice.values)?;
        }
        for wake in &outcome.wakes {
            if kind.runners.iter().all(|def| def.id != wake.runner) {
                return Err(missing("runner", &wake.runner));
            }
        }
        Ok(())
    }

    /// Saves changes a device made while it was away.
    pub fn merge(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::Merge,
        work: &Work,
    ) -> Result<Merged> {
        at.whole()?;
        let known = self.drivers.get(&at.entry.kind)?;
        if known.kind.sync == SyncWay::File {
            return Err(Error::unsupported("merging into a file. Write it instead"));
        }
        let mut replaced = Vec::new();
        let (saved, _) = self.change(me, by, &at.place.id, None, |now, eyes, cx| {
            replaced.clear();
            let kind = self.kind_of(&now.place, &now.entry)?;
            let mut outcome = Outcome::default();
            let mut shared = false;
            for change in ask.changes.clone() {
                shared |= !kind_of(&change).is_some_and(|of| eyes.is_personal(of));
                self.hold_blobs(me, &kind, &change, eyes)?;
                let change = self.merged(now, eyes, change, ask.base, &mut replaced)?;
                outcome.changes.extend(change);
            }
            // The driver was not asked, so it cannot say what happened.
            if shared && !outcome.changes.is_empty() {
                outcome.activity.push(Activity {
                    id: EDITED.into(),
                    values: Fields::new(),
                });
            }
            self.vet(cx, eyes, known, &kind, outcome, work)
        })?;
        let rev = saved.rev;
        Ok(Merged { rev, replaced })
    }

    /// Finds the blobs a device uploaded for a change.
    fn hold_blobs(&self, me: &Me, kind: &Kind, change: &Change, eyes: &Eyes) -> Result<()> {
        let (Change::Put(record) | Change::Patch(record)) = change else {
            return Ok(());
        };
        let Some(def) = kind.record(&record.kind) else {
            return Ok(());
        };
        for blob in def.blobs(&record.fields) {
            // One that was there before is fine too, and storage knows those.
            if let Ok(held) = self.uploads.find(me.id(), blob) {
                eyes.hold(held);
            }
        }
        Ok(())
    }

    /// One change from a device, on top of what happened since. Whatever it sets
    /// stays, field by field, because it came last.
    fn merged(
        &self,
        now: &Found,
        eyes: &Eyes,
        change: Change,
        base: Rev,
        replaced: &mut Vec<Replaced>,
    ) -> Result<Option<Change>> {
        let (Change::Put(sent) | Change::Patch(sent)) = &change else {
            if let Change::Remove { kind, id } = &change {
                // Somebody else removed it as well.
                let gone = eyes.one(kind, id)?.1.is_none();
                return Ok((!gone).then_some(change));
            }
            return Err(Error::bad_input("changes", "only records can be merged"));
        };
        let Some(there) = eyes.one(&sent.kind, &sent.id)?.1 else {
            if matches!(change, Change::Put(_)) {
                return Ok(Some(change));
            }
            // Somebody removed what was edited here. The edit is worth more, so
            // the record comes back the way it was, with the edit in it.
            let history = self.history_of(now, eyes, &sent.kind, &sent.id)?;
            let Some(last) = history.into_iter().next() else {
                let what = format!("{} {}", sent.kind, sent.id);
                return Err(Error::not_found(what));
            };
            let mut record = sent.clone();
            for (field, value) in last.before {
                record.fields.entry(field).or_insert(value);
            }
            return Ok(Some(Change::Put(record)));
        };
        // What others changed since the device last looked.
        let history = self.history_of(now, eyes, &sent.kind, &sent.id)?;
        for was in history.iter().filter(|was| was.rev > base) {
            for field in was.before.keys() {
                let (new, old) = (sent.fields.get(field), there.fields.get(field));
                let known = |r: &Replaced| r.field == *field && r.r#ref.part == part_of(sent);
                if new.is_some() && new != old && !replaced.iter().any(known) {
                    replaced.push(Replaced {
                        r#ref: Ref {
                            node: now.place.id.clone(),
                            part: part_of(sent),
                        },
                        field: field.clone(),
                        was: old.cloned().unwrap_or_default(),
                        by: self.who(&was.by),
                    });
                }
            }
        }
        Ok(Some(Change::Patch(sent.clone())))
    }

    fn history_of(
        &self,
        now: &Found,
        eyes: &Eyes,
        kind: &str,
        id: &str,
    ) -> Result<Vec<nbk_store::Was>> {
        let remove = Change::Remove {
            kind: kind.into(),
            id: id.into(),
        };
        let Change::Remove { id, .. } = eyes.stored(remove)? else {
            return Ok(vec![]);
        };
        let history = self.storage.history(&now.entry.id, kind, &id);
        let mut history = history.map_err(|e| self.wrong(e))?;
        for was in &mut history {
            was.before.remove(crate::drivers::OWNER);
        }
        Ok(history)
    }
}

fn part_of(record: &Record) -> Option<Part> {
    Some(Part::Record {
        kind: record.kind.clone(),
        id: record.id.clone(),
    })
}

/// The records as they will be, for checks that look at a whole record.
struct After<'a> {
    eyes: &'a Eyes,
    changed: BTreeMap<(String, String), Option<Record>>,
}

impl After<'_> {
    fn now(&self, kind: &str, id: &str) -> Result<Option<Record>> {
        match self.changed.get(&(kind.to_owned(), id.to_owned())) {
            Some(record) => Ok(record.clone()),
            None => Ok(self.eyes.one(kind, id)?.1),
        }
    }

    /// Checks one change and remembers what comes of it.
    fn apply(&mut self, kind: &Kind, change: Change) -> Result<Change> {
        let after = match &change {
            Change::Contents(_) => {
                if kind.sync != SyncWay::File {
                    let why = format!("{} keeps records and has no contents", kind.id);
                    return Err(Error::broken(why));
                }
                return Ok(change);
            }
            Change::Put(record) => Some(record.clone()),
            Change::Patch(patch) => {
                let missing = || Error::not_found(format!("{} {}", patch.kind, patch.id));
                let mut record = self.now(&patch.kind, &patch.id)?.ok_or_else(missing)?;
                record.fields.extend(patch.fields.clone());
                Some(record)
            }
            Change::Remove { kind, id } => {
                let missing = || Error::not_found(format!("{kind} {id}"));
                self.now(kind, id)?.ok_or_else(missing)?;
                None
            }
        };
        let after = match after {
            Some(mut record) => {
                let missing = || Error::broken(format!("{} has no {}", kind.id, record.kind));
                let def = kind.record(&record.kind).ok_or_else(missing)?;
                check_fields(&def.fields, &record.fields)?;
                for field in &def.fields {
                    if let Some(value) = record.fields.get(&field.id) {
                        points_somewhere(&field.holds, value)
                            .map_err(|why| Error::bad_input(&field.id, why))?;
                    }
                }
                record.fields.retain(|_, value| !value.is_null());
                Some(record)
            }
            None => None,
        };
        if let Some((of, id)) = record_of(&change) {
            self.changed.insert((of.to_owned(), id.to_owned()), after);
        }
        Ok(change)
    }

    /// The kind as the changes so far define it.
    fn kind(&self, known: &Known, now: &Arc<Kind>) -> Result<Arc<Kind>> {
        let Some(by) = known
            .kind
            .defined_by
            .as_deref()
            .filter(|_| !self.changed.is_empty())
        else {
            return Ok(now.clone());
        };
        let there = all(self.eyes, by)?.into_iter();
        let mut there: BTreeMap<_, _> = there.map(|r| (r.id.clone(), r)).collect();
        for ((_, id), record) in &self.changed {
            match record {
                Some(record) => drop(there.insert(id.clone(), record.clone())),
                None => drop(there.remove(id)),
            }
        }
        defined(known, there.into_values().collect()).map(Arc::new)
    }
}

/// Every record of a type, by ID. For what people define, of which there is
/// little.
fn all(eyes: &Eyes, kind: &str) -> Result<Vec<Record>> {
    let mut query = Query::of(kind, 500);
    let mut out = Vec::new();
    loop {
        let page = eyes.several(&query)?.1;
        let full = page.len() == query.limit;
        query.after = page.last().map(|last| query.place(last));
        out.extend(page);
        if !full {
            return Ok(out);
        }
    }
}

fn defined(known: &Known, records: Vec<Record>) -> Result<Kind> {
    let ask = || Driver::kind(&*known.driver, &known.kind, &records);
    match catch_unwind(AssertUnwindSafe(ask)) {
        Ok(kind) => Ok(kind?),
        Err(panic) => {
            let (kind, said) = (&known.kind.name, crate::drivers::said(&*panic));
            Err(Error::broken(format!("{kind} panicked: {said}")))
        }
    }
}

fn there(eyes: &Eyes, kind: &str, id: &str) -> Result<Record> {
    let missing = || Error::not_found(format!("{kind} {id}"));
    eyes.one(kind, id)?.1.ok_or_else(missing)
}

fn kind_of(change: &Change) -> Option<&str> {
    record_of(change).map(|(kind, _)| kind)
}

fn record_of(change: &Change) -> Option<(&str, &str)> {
    match change {
        Change::Put(record) | Change::Patch(record) => Some((&record.kind, &record.id)),
        Change::Remove { kind, id } => Some((kind, id)),
        Change::Contents(_) => None,
    }
}

/// Whether every value that should be a ref is one.
fn points_somewhere(holds: &Holds, value: &Value) -> std::result::Result<(), String> {
    match (holds, value) {
        (Holds::Node, Value::String(text)) => match text.parse::<Ref>() {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        },
        (Holds::Many(one), Value::Array(all)) => all
            .iter()
            .try_for_each(|value| points_somewhere(one, value)),
        _ => Ok(()),
    }
}

/// Whether a sentence has a value for every place in it.
fn all_there(text: &str, values: &Fields) -> Result<()> {
    for name in text.split('{').skip(1) {
        let name = name.split('}').next().unwrap_or_default();
        if values.get(name).is_none_or(Value::is_null) {
            return Err(Error::broken(format!("{text:?} has no value for {name}")));
        }
    }
    Ok(())
}
