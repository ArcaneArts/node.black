//! What follows from a step: the next task of one that repeats, who hears about
//! it, the line in the activity list, and the outcome that is saved.

use crate::dates::{self, Repeat};
use crate::field::{DONE, Field, Type};
use crate::formula::{self, title};
use crate::reach::Known;
use crate::rules;
use crate::step::{Draft, Step, moved, values};
use crate::table::Input;
use crate::value;
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

impl Step<'_> {
    /// Brings back tasks that repeat, once they are done.
    async fn repeat(&mut self) -> Result<()> {
        let Some(date) = self.sheet.main(Type::Date).cloned() else {
            return Ok(());
        };
        for id in self.touched.clone() {
            let Some(Draft {
                before: Some(before),
                now: Some(now),
                ..
            }) = self.drafts.get(&id)
            else {
                continue;
            };
            let finished = !before.yes(DONE) && now.yes(DONE);
            let (Some(rule), Some(when), true) = (now.str("repeats"), now.get(&date.id), finished)
            else {
                continue;
            };
            let clock = self.sheet.clock.clone();
            let Ok(rule) = Repeat::read(rule) else {
                continue;
            };
            let (when, end) = (when.clone(), now.get(&date.end()).cloned());
            let day = match &when {
                Value::String(day) => dates::day(day),
                at => at.as_i64().and_then(|at| clock.day_of(at)),
            };
            let next = day.and_then(|day| rule.starting(day).next(day, clock.today()));
            self.write(&id, "repeats", Value::Null).await?;
            let Some((day, left)) = next else {
                continue;
            };
            let start: Value = match when.as_i64() {
                // At the same time of day, also when the clocks have changed.
                Some(at) => {
                    let time = clock.civil(at).map(|at| (at.hour(), at.minute()));
                    let at = time.and_then(|(h, m)| clock.at(day, h, m));
                    at.map_or(Value::Null, Value::from)
                }
                None => day.to_string().into(),
            };
            let end = end.and_then(|end| moved(&when, &end, &start, &clock));
            let new = self.copy(&id, true).await?;
            if date.has_end() {
                let end = end.unwrap_or(start.clone());
                self.write(&new, &date.end(), end).await?;
            }
            self.write(&new, &date.id, start).await?;
            self.write(&new, "repeats", left.write().into()).await?;
            for draft in self.drafts.values_mut() {
                draft.made_by_rule |= draft.before.is_none();
            }
        }
        Ok(())
    }

    /// Everything that follows from what changed, and then all of it as one
    /// outcome.
    pub(crate) async fn finish(mut self) -> Result<Outcome> {
        rules::follow(&mut self).await?;
        self.repeat().await?;
        self.tell().await?;
        self.say();
        rules::wake(&mut self).await?;

        let mut out = std::mem::take(&mut self.out);
        for (id, fields) in std::mem::take(&mut self.fields) {
            let kind = "field".into();
            out.changes.push(Change::Patch(Record { kind, id, fields }));
        }
        for id in &self.touched {
            let Some(draft) = self.drafts.remove(id) else {
                continue;
            };
            out.changes.extend(self.change(id, draft));
        }
        Ok(out)
    }

    fn change(&self, id: &str, draft: Draft) -> Option<Change> {
        let record = |fields| Record {
            kind: "row".into(),
            id: id.to_owned(),
            fields,
        };
        let changed = draft.before != draft.now;
        match (draft.base, draft.now) {
            (None, None) => None,
            (None, Some(now)) => Some(Change::Put(record(now))),
            (Some(_), None) => Some(Change::Remove {
                kind: "row".into(),
                id: id.to_owned(),
            }),
            (Some(before), Some(mut now)) => {
                if draft.by_hand && changed {
                    now.insert("changed_at".into(), self.cx.now.into());
                    match &self.cx.caller.user {
                        Some(user) => now.insert("changed_by".into(), user.clone().into()),
                        None => now.remove("changed_by"),
                    };
                }
                let mut patch = Fields::new();
                for (key, value) in &now {
                    if before.get(key) != Some(value) {
                        patch.insert(key.clone(), value.clone());
                    }
                }
                for key in before.keys().filter(|key| !now.contains_key(*key)) {
                    patch.insert(key.clone(), Value::Null);
                }
                (!patch.is_empty()).then(|| Change::Patch(record(patch)))
            }
        }
    }

    /// Tells people that something is theirs now, and that nothing is in the
    /// way any more.
    async fn tell(&mut self) -> Result<()> {
        let mut theirs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut finished = Vec::new();
        let who = self.sheet.main(Type::Person).map(|f| f.id.clone());
        let people = |row: &Fields| who.as_ref().map(|who| row.list(who)).unwrap_or_default();
        for id in &self.touched {
            let Some(Draft {
                before,
                now: Some(now),
                made_by_rule,
                ..
            }) = self.drafts.get(id)
            else {
                continue;
            };
            let old = before.as_ref().map(people).unwrap_or_default();
            for user in people(now) {
                if !old.contains(&user) && !made_by_rule {
                    theirs.entry(user).or_default().push(id.clone());
                }
            }
            let was = before.as_ref().is_some_and(|b| b.yes(DONE));
            if now.yes(DONE) && !was && before.is_some() {
                finished.push(id.clone());
            }
        }
        for (user, rows) in theirs {
            let to = To::User(user);
            if rows.len() <= 3 {
                for id in &rows {
                    let row = self.named(id);
                    self.out = std::mem::take(&mut self.out).tell(to.clone(), "yours", &row);
                }
                continue;
            }
            self.out.notices.push(Notice {
                to,
                id: "yours_many".into(),
                values: values(json!({ "count": rows.len() })),
                about: None,
                file: None,
            });
        }
        let relation = |id: &str| {
            let at = self.sheet.at(id)?;
            Some(self.sheet.fields[at].clone()).filter(|f| f.inside())
        };
        let (Some(blocks), Some(blocked)) = (relation("blocks"), relation("blocked_by")) else {
            return Ok(());
        };
        let mut free = BTreeSet::new();
        for id in finished.into_iter().take(100) {
            let next = formula::ids(&blocks, self.row(&id).await?);
            for id in next.into_iter().map(str::to_owned).collect::<Vec<_>>() {
                if !self.has(&id).await? || self.row(&id).await?.yes(DONE) {
                    continue;
                }
                let waits = formula::ids(&blocked, self.row(&id).await?);
                let mut open = false;
                for other in waits.into_iter().map(str::to_owned).collect::<Vec<_>>() {
                    open |= self.has(&other).await? && !self.row(&other).await?.yes(DONE);
                }
                if !open {
                    free.insert(id);
                }
            }
        }
        for id in free {
            let row = self.named(&id);
            for user in people(&row.fields) {
                let to = To::User(user);
                self.out = std::mem::take(&mut self.out).tell(to, "unblocked", &row);
            }
        }
        Ok(())
    }

    /// A row that is called something, for a sentence about it.
    pub(crate) fn named(&self, id: &str) -> Record {
        let draft = self.drafts.get(id);
        let row = draft.and_then(|d| d.now.as_ref().or(d.before.as_ref()));
        let mut fields = Fields::new();
        if let Some(who) = self.sheet.main(Type::Person)
            && let Some(value) = row.and_then(|r| r.get(&who.id))
        {
            fields.insert(who.id.clone(), value.clone());
        }
        let title = row.map_or("Untitled", title).to_owned();
        fields.insert("title".into(), title.into());
        Record {
            kind: "row".into(),
            id: id.to_owned(),
            fields,
        }
    }

    /// Writes a line in the activity list with these values.
    pub(crate) fn line(&mut self, id: &str, with: Value) {
        // "1 rows" is nothing anybody says.
        let id = match (id, with["count"].as_u64()) {
            ("added_many", Some(1)) => "added_one",
            ("changed_many", Some(1)) => "changed_one",
            ("copied", Some(1)) => "copied_one",
            ("imported", Some(1)) => "imported_one",
            _ => id,
        };
        self.out.activity.push(Activity::new(id, values(with)));
    }

    /// Says what happened, if the action has not done that itself.
    fn say(&mut self) {
        let changed = |d: &&Draft| d.by_hand && d.before != d.now;
        let rows: Vec<_> = self
            .touched
            .iter()
            .filter(|id| self.drafts.get(*id).as_ref().is_some_and(changed))
            .cloned()
            .collect();
        let anything = self.drafts.values().any(|d| d.before != d.now);
        if !self.out.activity.is_empty() || (!anything && self.fields.is_empty()) {
            return;
        }
        let [id] = &rows[..] else {
            let count = rows.len().max(1);
            return self.line("changed_many", json!({ "count": count }));
        };
        let title = self.named(id).text("title").to_owned();
        let Some(Draft {
            before: Some(before),
            now: Some(now),
            ..
        }) = self.drafts.get(id)
        else {
            return self.line("changed", json!({ "title": title }));
        };
        let differs = |f: &&Field| {
            let keys = [f.id.clone(), f.end()];
            keys.iter().any(|key| before.get(key) != now.get(key))
        };
        let own = |f: &&Field| !f.hidden || f.id == "text";
        let all = self.sheet.fields.iter().map(|f| &**f);
        let changed: Vec<_> = all.filter(own).filter(differs).collect();
        let [field] = changed[..] else {
            return self.line("changed", json!({ "title": title }));
        };
        let mut text = value::text(field, now, &self.sheet.clock, &self.sheet.people);
        let ids = matches!(field.kind, Type::Relation | Type::Link);
        if ids || field.kind == Type::LongText || text.chars().count() > 100 {
            // Too long for a line, or IDs that mean nothing to anybody.
            text = String::new();
        }
        let gone = now.get(&field.id).is_none();
        let name = field.name.clone();
        let (line, value) = match (gone, text.is_empty()) {
            (true, _) => ("cleared", Value::Null),
            (false, true) => ("set", Value::Null),
            (false, false) => ("set_to", text.into()),
        };
        let person = (field.kind == Type::Person).then(|| now.list(&field.id));
        // One person is shown by name.
        let value = match person.as_deref() {
            Some([one]) => one.clone().into(),
            Some(_) => return self.line("set", json!({ "title": title, "field": name })),
            None => value,
        };
        self.line(
            line,
            json!({ "title": title, "field": name, "value": value }),
        );
    }

    /// What follows from changes that came from a device: what an action would
    /// have done with them.
    pub(crate) async fn follow(mut self, edits: &[Edit]) -> Result<Outcome> {
        edits.iter().for_each(|edit| self.take_edit(edit));
        for id in self.touched.clone() {
            self.settle(&id).await?;
        }
        self.finish().await
    }

    /// Puts together what belongs together in a row that was changed without
    /// asking: a status and whether it is done, both sides of a relation, a
    /// running number, and choices that got lost when two people changed the
    /// same column.
    async fn settle(&mut self, id: &str) -> Result<()> {
        let Some(draft) = self.drafts.get(id).cloned() else {
            return Ok(());
        };
        if draft.before.is_none() && draft.now.is_some() {
            self.complete(id).await?;
        }
        let old = draft.before.unwrap_or_default();
        let now = self.drafts.get(id).and_then(|d| d.now.clone());
        let Some(now) = now else {
            return Ok(());
        };
        let changed = |key: &str| old.get(key) != now.get(key);
        for at in self.sheet.columns().collect::<Vec<_>>() {
            let field = self.sheet.fields[at].clone();
            if field.kind == Type::Counter && !now.contains_key(&field.id) {
                let number = self.count(&field.id).await?;
                self.write(id, &field.id, number.into()).await?;
            }
            if !changed(&field.id) {
                continue;
            }
            if field.kind.chosen() {
                for one in value::texts(&now[&field.id]).unwrap_or_default() {
                    if self.sheet.fields[at].choice(&one).is_none() && !one.is_empty() {
                        self.bring_back(at, &one)?;
                    }
                }
            }
            if field.kind == Type::Status {
                let status = now.str("status").unwrap_or_default();
                let done = self.sheet.fields[at].finished(status);
                self.write(id, DONE, done.into()).await?;
            }
            if field.inside() {
                // As it was, and then changed the way people change it.
                let wanted = now.get(&field.id).cloned().unwrap_or_default();
                let before = old.get(&field.id).cloned().unwrap_or_default();
                self.write(id, &field.id, before).await?;
                if self.relate(id, &field, &wanted).await?.is_err() {
                    self.write(id, &field.id, wanted).await?;
                }
            }
        }
        if changed(DONE) && !changed("status") && self.sheet.status().is_some() {
            let done = now.yes(DONE);
            let at = self.sheet.find(DONE)?;
            self.write(id, DONE, (!done).into()).await?;
            self.set(id, at, &done.into()).await?;
        }
        Ok(())
    }

    /// Gives a new row from elsewhere what `add` would have given it. Mail and
    /// calendars put a task in a table without knowing what else a row has.
    async fn complete(&mut self, id: &str) -> Result<()> {
        let row = self.row(id).await?.clone();
        let there = |key: &str| row.there(key).is_some();
        if !there("pos") {
            let gap = self.gap(None, None).await?;
            let place = self.places(gap, 1).remove(0);
            self.write(id, "pos", place.into()).await?;
        }
        if !there("made_at") {
            self.write(id, "made_at", self.cx.now.into()).await?;
        }
        if let Some(user) = self.cx.caller.user.clone().filter(|_| !there("made_by")) {
            self.write(id, "made_by", user.into()).await?;
        }
        if self.sheet.has_done() && !there(DONE) {
            self.write(id, DONE, false.into()).await?;
        }
        if let Some(status) = self.sheet.status().filter(|_| !there("status")) {
            let group = if row.yes(DONE) { DONE } else { "todo" };
            if let Some(first) = status.first_in(group).map(|c| c.id.clone()) {
                self.write(id, "status", first.into()).await?;
            }
        }
        for at in self.starts() {
            let field = self.sheet.fields[at].clone();
            if !field.default.is_null() && !there(&field.id) && field.kind != Type::Status {
                // One that does not fit any more is nobody's mistake now.
                let _ = self.try_set(id, at, &field.default).await?;
            }
        }
        Ok(())
    }

    /// Adds a choice again that a row still has. Its ID says what it was
    /// called.
    fn bring_back(&mut self, at: usize, id: &str) -> Result<()> {
        let name = id.replace('_', " ");
        let mut letters = name.chars();
        let first = letters.next().map(|c| c.to_uppercase().collect::<String>());
        self.add_choice(at, &(first.unwrap_or_default() + letters.as_str()))
    }

    /// What was read so far, for a rule that works something out.
    pub(crate) fn known_rows(&self) -> Known {
        let mut known = Known::staying();
        for (id, draft) in &self.drafts {
            if let Some(now) = &draft.now {
                known.rows.insert(id.clone(), now.clone());
            }
        }
        known
    }
}
