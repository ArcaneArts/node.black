//! An event with everything that belongs to it: its series, who was asked, what
//! they said, what is private about it and when to remind whoever is asking.
//!
//! Every action and every file works on one of these. What is saved is the
//! difference between what was read and what came out.

use crate::book::{Book, Details};
use crate::edit::{Which, Wish};
use crate::ics::{Guest, Sheet, own_uid};
use crate::manifest::{GUESTS, HIDDEN};
use crate::series::{Key, Occurrence, Own, PLAIN, Series, change_id, is_empty};
use nbk_driver::*;
use std::collections::BTreeSet;

/// What others read in place of a private title.
pub const BUSY: &str = "Busy";

#[derive(Debug, Clone, PartialEq)]
pub struct Whole {
    pub series: Series,
    pub guests: Vec<Record>,
    pub answers: Vec<Record>,
    /// Only what the caller knows, by record.
    pub details: Details,
    /// When to remind the caller of this one.
    pub reminder: Option<Fields>,
    /// Who made it, if that is somebody here.
    pub maker: Option<Guest>,
    /// The ID of the calendar.
    pub node: String,
    /// Who is asking.
    pub me: Option<String>,
}

impl Whole {
    /// The event that a record is a part of.
    pub async fn of(book: &Book<'_>, event: &Record) -> Result<Self> {
        Self::load(book, book.series_of(event).await?).await
    }

    pub async fn load(book: &Book<'_>, series: Series) -> Result<Self> {
        let cx = book.cx;
        let of = |kind: &str| Query::of(kind, 0).only("event", Is::Equal, series.line.clone());
        let (mut guests, answers) = (cx.all(of("guest")).await?, cx.all(of("answer")).await?);
        let me = cx.caller.user.clone();
        let private = series
            .parts
            .first()
            .is_some_and(|p| p.fields.contains_key("private"));
        let details = if private && me.is_some() {
            let mut all = book.details().await?;
            let mine = format!("{}_", series.line);
            all.retain(|id, _| *id == series.line || id.starts_with(&mine));
            guests.extend(kept_guests(&mut all, &series.line));
            all
        } else {
            Details::new()
        };
        let reminder = match me {
            Some(_) => cx.find("reminder", &series.line).await?.map(|r| r.fields),
            None => None,
        };
        let maker = series
            .parts
            .first()
            .and_then(|p| p.fields.get("by")?.as_str());
        let maker = match maker {
            Some(id) => Some(somebody(cx, id).await?),
            None => None,
        };
        Ok(Self {
            series,
            guests,
            answers,
            details,
            reminder,
            maker,
            node: cx.node.id.clone(),
            me,
        })
    }

    /// Everything as records.
    pub fn records(&self) -> Vec<Record> {
        let mut out = self.series.records();
        let mut details = self.details.clone();
        if !(self.is_private() && self.is_mine()) {
            out.extend(self.guests.iter().cloned());
        } else if !self.guests.is_empty() {
            let detail = details.entry(self.series.line.clone()).or_default();
            detail.insert(GUESTS.into(), keep_guests(&self.guests));
        }
        out.extend(self.answers.iter().cloned());
        out.extend(details.into_iter().map(|(id, fields)| Record {
            fields,
            ..Record::new("detail", id)
        }));
        out.extend(self.reminder.iter().map(|fields| Record {
            fields: fields.clone(),
            ..Record::new("reminder", &self.series.line)
        }));
        out
    }

    fn first(&self, field: &str) -> Option<&Value> {
        self.series.parts.first()?.fields.get(field)
    }

    pub fn is_private(&self) -> bool {
        self.first("private") == Some(&Value::Bool(true))
    }

    /// Whether whoever asks made it, so its private side is theirs.
    pub fn is_mine(&self) -> bool {
        let by = self.first("by").and_then(Value::as_str);
        by.is_some() && by == self.me.as_deref()
    }

    /// Whether somebody else invited to it, and only they decide about it.
    pub fn is_theirs(&self) -> bool {
        self.host("organizer").is_some() || self.host("organizer_user").is_some()
    }

    /// Something about who invited, as far as whoever asks may know it.
    fn host(&self, field: &str) -> Option<&Value> {
        let own = || self.details.get(&self.series.line)?.get(field);
        self.first(field).or_else(own)
    }

    /// Notes which address was invited, so an answer comes from there.
    pub fn set_invited(&mut self, address: &str) {
        let line = self.series.line.clone();
        let fields = match self.is_private() {
            true => self.details.entry(line).or_default(),
            false => &mut self.series.parts[0].fields,
        };
        fields.insert("me".into(), address.into());
    }

    /// What an occurrence says to whoever is asking.
    pub fn fields(&self, one: &Occurrence) -> Fields {
        crate::book::fields_of(&self.series, one, &self.details)
    }

    /// Changes this one, this and later, or all.
    pub fn edit(&mut self, which: Which, one: &Occurrence, wish: &Wish) -> Result<()> {
        if !self.is_private() {
            return self.series.edit(which, one, wish);
        }
        let mut open = wish.clone();
        let secret = |field: &str| HIDDEN.contains(&field);
        open.fields.retain(|field, _| !secret(field));
        let mut hidden = wish.fields.clone();
        hidden.retain(|field, _| secret(field));
        if let Some(field) = hidden.keys().next()
            && !self.is_mine()
        {
            return Err(Error::bad_input(
                field,
                "is private, and only whoever made this event can change it",
            ));
        }
        let parts_before = self.series.parts.len();
        self.series.edit(which, one, &open)?;
        if !self.is_mine() {
            return Ok(());
        }
        let ids: Vec<String> = match which {
            Which::One if self.series.repeats() => {
                let key = one.changed.or(one.key);
                key.map(|key| change_id(&self.series.line, key))
                    .into_iter()
                    .collect()
            }
            Which::Later if self.series.repeats() => {
                let split = self.series.parts.len() > parts_before;
                let first = one.part + usize::from(split);
                self.series.parts[first..]
                    .iter()
                    .map(|p| p.id.clone())
                    .collect()
            }
            _ => {
                // For all of them, so no part may say something else.
                for fields in self.details.values_mut() {
                    fields.retain(|field, _| !hidden.contains_key(field));
                }
                vec![self.series.line.clone()]
            }
        };
        for id in ids {
            let detail = self.details.entry(id).or_default();
            for (field, value) in &hidden {
                // Empty and not missing, or the series would shine through.
                let list = field == "links" || field == "tags";
                let value = match (is_empty(value), list) {
                    (true, true) => json!([]),
                    (true, false) => json!(""),
                    _ => value.clone(),
                };
                detail.insert(field.clone(), value);
            }
        }
        self.details.retain(|_, fields| !fields.is_empty());
        Ok(())
    }

    /// Takes one, later ones or all of them out.
    pub fn remove(&mut self, which: Which, one: &Occurrence) {
        self.series.remove(which, one);
        if self.series.parts.is_empty() {
            self.guests.clear();
            self.answers.clear();
            self.details.clear();
            self.reminder = None;
        }
    }

    /// Takes one part out and leaves the others, with everything that is theirs.
    pub fn remove_part(&mut self, part: usize) {
        if self.series.parts.len() == 1 {
            self.series.parts.clear();
            self.series.own.clear();
            self.guests.clear();
            self.answers.clear();
            self.details.clear();
            self.reminder = None;
            return;
        }
        let mine: Vec<Key> = self
            .series
            .own
            .keys()
            .filter(|key| self.series.part_of(**key) == Some(part))
            .copied()
            .collect();
        self.series.own.retain(|key, _| !mine.contains(key));
        // The part before must not take over what this one had.
        self.series.cut(part.saturating_sub(1));
        self.series.parts.remove(part);
    }

    /// Hides what it is about and who comes, so others see only that somebody is
    /// busy.
    pub fn hide(&mut self) {
        if self.is_private() {
            return;
        }
        let nobody = |p: &crate::series::Part| !p.fields.contains_key("by");
        if self.series.parts.iter().all(nobody)
            && let Some(me) = &self.me
        {
            // Somebody has to keep what others do not see.
            for part in &mut self.series.parts {
                part.fields.insert("by".into(), me.clone().into());
            }
        }
        // Whoever said yes is somebody who comes.
        let me = self.me.as_deref();
        self.answers.retain(|a| Some(a.text("user")) == me);
        let line = self.series.line.clone();
        let take = |fields: &mut Fields| {
            let mut out = Fields::new();
            for field in HIDDEN {
                out.extend(fields.remove_entry(field));
            }
            out
        };
        let mut base = Fields::new();
        for (i, part) in self.series.parts.iter_mut().enumerate() {
            let mut hidden = take(&mut part.fields);
            part.fields.insert("title".into(), BUSY.into());
            part.fields.insert("private".into(), true.into());
            if i == 0 {
                base.clone_from(&hidden);
                self.details.insert(line.clone(), hidden);
            } else {
                hidden.retain(|field, value| base.get(field) != Some(value));
                if !hidden.is_empty() {
                    self.details.insert(part.id.clone(), hidden);
                }
            }
        }
        for (key, own) in &mut self.series.own {
            let mut hidden = take(&mut own.fields);
            for field in own.blank.extract_if(.., |f| HIDDEN.contains(&f.as_str())) {
                let list = field == "links" || field == "tags";
                hidden.insert(field, if list { json!([]) } else { json!("") });
            }
            if !hidden.is_empty() {
                self.details.insert(change_id(&line, *key), hidden);
            }
        }
        self.series.own.retain(|_, own| !own.is_nothing());
        // Without an owner nobody could keep the private side.
        if self.me.is_none() {
            self.details.clear();
            self.guests.clear();
        }
    }

    /// Lets everybody see again what it is about.
    pub fn show(&mut self) {
        let line = self.series.line.clone();
        let base = self.details.remove(&line).unwrap_or_default();
        for part in &mut self.series.parts {
            part.fields.remove("private");
            part.fields.extend(base.clone());
            part.fields
                .extend(self.details.remove(&part.id).unwrap_or_default());
            part.fields.retain(|_, value| !is_empty(value));
        }
        let start = format!("{line}_");
        for (id, fields) in std::mem::take(&mut self.details) {
            let Some(key) = id
                .strip_prefix(&start)
                .and_then(|key| key.parse::<Key>().ok())
            else {
                continue;
            };
            let Some(part) = self.series.part_of(key) else {
                continue;
            };
            let series = &self.series.parts[part].fields;
            let own = self.series.own.entry(key).or_default();
            for (field, value) in &fields {
                own.set(field, value, series.get(field));
            }
        }
        self.series.own.retain(|_, own| !own.is_nothing());
    }

    /// Who was asked, with what they said about all of it, or about one time.
    pub fn people(&self, key: Option<Key>) -> Vec<Guest> {
        self.guests
            .iter()
            .map(|record| self.guest(record, key))
            .collect()
    }

    fn guest(&self, record: &Record, key: Option<Key>) -> Guest {
        let text = |r: &Record, field: &str| {
            Some(r.text(field))
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        };
        let user = text(record, "user");
        let said = |key: Option<Key>| {
            let key = key.map(|k| k.to_string()).unwrap_or_default();
            let mine =
                |a: &&Record| user.as_deref() == Some(a.text("user")) && a.text("key") == key;
            self.answers.iter().find(mine)
        };
        let answer = key.and_then(|key| said(Some(key))).or_else(|| said(None));
        // An address has no answers of its own, so they are on the list. What the
        // list says about somebody here did not come from them.
        let listed = Some(record).filter(|_| user.is_none());
        let from = answer.or(listed);
        let extra = record.fields.get("extra").cloned().unwrap_or(json!([]));
        let some = |key: Key| listed?.fields.get("some")?.get(key.to_string())?.as_str();
        Guest {
            answer: key
                .and_then(some)
                .map(str::to_owned)
                .or_else(|| text(from?, "answer")),
            note: from.and_then(|from| text(from, "note")),
            email: text(record, "email"),
            name: text(record, "name"),
            optional: record.yes("optional"),
            extra: serde_json::from_value(extra).unwrap_or_default(),
            user,
        }
    }

    /// Who invites to it: the one it says, or whoever made it here.
    pub fn organizer(&self) -> Option<Guest> {
        let text = |field: &str| self.host(field).and_then(Value::as_str).map(str::to_owned);
        if self.is_theirs() {
            return Some(Guest {
                user: text("organizer_user"),
                email: text("organizer"),
                name: text("organizer_name"),
                ..Guest::default()
            });
        }
        self.maker.clone().filter(|_| !self.guests.is_empty())
    }

    /// Puts somebody on the list, or changes how they are on it.
    pub fn add_guest(&mut self, guest: &Guest) {
        let id = guest_id(
            &self.series.line,
            guest.user.as_deref(),
            guest.email.as_deref(),
        );
        let Some(id) = id else { return };
        let mut record = Record::new("guest", id);
        let mut set = |field: &str, value: Value| {
            if !is_empty(&value) && value != json!(false) {
                record.fields.insert(field.into(), value);
            }
        };
        set("event", self.series.line.clone().into());
        set("user", guest.user.clone().into());
        set("email", guest.email.clone().into());
        set("name", guest.name.clone().into());
        set("optional", guest.optional.into());
        set(
            "extra",
            serde_json::to_value(&guest.extra).unwrap_or_default(),
        );
        if guest.user.is_none() {
            set("answer", guest.answer.clone().into());
            set("note", guest.note.clone().into());
        }
        let id = record.id.clone();
        if let Some(some) = self.guests.iter().find(|g| g.id == id) {
            let some = some.fields.get("some").cloned();
            record.fields.extend(some.map(|some| ("some".into(), some)));
        }
        self.guests.retain(|g| g.id != record.id);
        self.guests.push(record);
        if let (Some(user), Some(answer)) = (&guest.user, &guest.answer) {
            self.set_answer(user, None, Some(answer), guest.note.as_deref(), None);
        }
    }

    /// Notes what somebody here said, or takes it back.
    pub fn set_answer(
        &mut self,
        user: &str,
        key: Option<Key>,
        answer: Option<&str>,
        note: Option<&str>,
        at: Option<Time>,
    ) {
        let line = &self.series.line;
        let id = match key {
            Some(key) => format!("{line}_{key}_{user}"),
            None => format!("{line}_{user}"),
        };
        self.answers.retain(|a| a.id != id);
        let Some(answer) = answer else { return };
        let mut record = Record::new("answer", id).with("event", line.clone());
        record = record.with("user", user).with("answer", answer);
        if let Some(key) = key {
            record = record.with("key", key.to_string());
        }
        if let Some(note) = note.filter(|n| !n.is_empty()) {
            record = record.with("note", note);
        }
        if let Some(at) = at {
            record = record.with("at", at);
        }
        self.answers.push(record);
    }

    /// Notes what somebody with only an address said about one time.
    pub fn set_answer_from(&mut self, guest: &Guest, key: Key, answer: Option<&str>) {
        let at = self
            .guests
            .iter()
            .position(|r| self.guest(r, None).is(guest));
        let Some(record) = at.map(|at| &mut self.guests[at]) else {
            return;
        };
        let mut some = record
            .fields
            .get("some")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        some.remove(&key.to_string());
        some.extend(answer.map(|answer| (key.to_string(), answer.into())));
        record.fields.remove("some");
        if !some.is_empty() {
            record.fields.insert("some".into(), some.into());
        }
    }

    /// Takes somebody off the list, with everything they said.
    pub fn remove_guest(&mut self, guest: &Guest) {
        let same = |r: &Record| self.guest(r, None).is(guest);
        let gone: Vec<_> = self
            .guests
            .iter()
            .filter(|r| same(r))
            .map(|r| r.id.clone())
            .collect();
        self.guests.retain(|r| !gone.contains(&r.id));
        if let Some(user) = &guest.user {
            self.answers.retain(|a| a.text("user") != user);
        }
    }

    /// Makes everybody but one answer again, because it moved.
    pub fn ask_again(&mut self, but: Option<&str>) {
        let asked: BTreeSet<&str> = self.guests.iter().map(|g| g.text("user")).collect();
        self.answers
            .retain(|a| Some(a.text("user")) == but || !asked.contains(a.text("user")));
        for guest in &mut self.guests {
            for field in ["answer", "note", "some"] {
                guest.fields.remove(field);
            }
        }
    }

    /// One part as a file knows it: an event of its own.
    pub fn sheet(&self, part: usize) -> Sheet {
        let mut series = self.series.clone();
        series.cut(part);
        let line = series.line.clone();
        let mut me = series.parts[part].clone();
        series
            .own
            .retain(|key, _| self.series.part_of(*key) == Some(part));
        if self.is_private() {
            let mut open = |id: &str| {
                me.fields
                    .extend(self.details.get(id).cloned().unwrap_or_default());
            };
            open(&line);
            open(&self.series.parts[part].id);
            me.fields.retain(|_, value| !is_empty(value));
            let start = format!("{line}_");
            for (id, fields) in &self.details {
                let Some(key) = id.strip_prefix(&start).and_then(|k| k.parse::<Key>().ok()) else {
                    continue;
                };
                if self.series.part_of(key) != Some(part) {
                    continue;
                }
                let own = series.own.entry(key).or_default();
                for (field, value) in fields {
                    own.set(field, value, me.fields.get(field));
                }
            }
        }
        let uid = me
            .fields
            .get("uid")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let mut answers = Vec::new();
        for key in self.keys_answered(part) {
            for record in &self.guests {
                let (all, one) = (self.guest(record, None), self.guest(record, Some(key)));
                if all != one {
                    answers.push((key, one));
                    series.own.entry(key).or_default();
                }
            }
        }
        let days = me.timing.is_days();
        let reminders = self.reminder.as_ref();
        let reminders =
            reminders.and_then(|r| r.get(if days { "days" } else { "before" })?.as_array());
        Sheet {
            uid: uid.unwrap_or_else(|| own_uid(&me.id, &self.node)),
            private: self.is_private(),
            organizer: self.organizer(),
            guests: self.people(None),
            answers,
            reminders: reminders
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect(),
            series: Series {
                parts: vec![me],
                ..series
            },
        }
    }

    /// Every time of a part that somebody answered by itself.
    fn keys_answered(&self, part: usize) -> BTreeSet<Key> {
        let here = self.answers.iter().map(|a| a.text("key").to_owned());
        let some = self
            .guests
            .iter()
            .filter_map(|g| g.fields.get("some")?.as_object());
        let all = here.chain(some.flat_map(|s| s.keys().cloned()));
        let all = all.filter_map(|key| key.parse::<Key>().ok());
        all.filter(|key| self.series.part_of(*key) == Some(part))
            .collect()
    }

    /// A new event from a file.
    pub fn new(sheet: &Sheet, id: &str, cx: &Cx) -> Self {
        let mut series = sheet.series.clone();
        series.line = id.to_owned();
        series.parts[0].id = id.to_owned();
        let me = cx.caller.user.clone();
        let mut out = Self {
            series,
            guests: Vec::new(),
            answers: Vec::new(),
            details: Details::new(),
            reminder: None,
            maker: None,
            node: cx.node.id.clone(),
            me: me.clone(),
        };
        let fields = &mut out.series.parts[0].fields;
        if sheet.uid == own_uid(id, &cx.node.id) {
            fields.remove("uid");
        }
        if let Some(me) = &me {
            fields.insert("by".into(), me.clone().into());
        }
        if let Some(organizer) = &sheet.organizer {
            let ours = Guest {
                user: me.clone(),
                email: Some(cx.caller.email.clone()).filter(|e| !e.is_empty()),
                ..Guest::default()
            };
            if !organizer.is(&ours) {
                for (field, value) in [
                    ("organizer", &organizer.email),
                    ("organizer_name", &organizer.name),
                    ("organizer_user", &organizer.user),
                ] {
                    if let Some(value) = value {
                        fields.insert(field.into(), value.clone().into());
                    }
                }
            }
        }
        for guest in &sheet.guests {
            out.add_guest(&out.believed(guest.clone()));
        }
        for (key, guest) in &sheet.answers {
            out.take_answer(*key, guest);
        }
        out.set_reminders(&sheet.reminders);
        if sheet.private {
            out.hide();
        }
        out
    }

    /// A guest as a file has them, without an answer that is not theirs to give.
    /// Somebody here answers for themselves, whoever writes the file. For an
    /// address the file is all there is.
    fn believed(&self, guest: Guest) -> Guest {
        match guest.user.is_none() || guest.user == self.me {
            true => guest,
            false => Guest {
                answer: None,
                note: None,
                ..guest
            },
        }
    }

    /// Takes what a guest said about one time from a file, if it counts.
    fn take_answer(&mut self, key: Key, guest: &Guest) {
        let known = self.guests.iter().map(|r| self.guest(r, None));
        let known = known.into_iter().find(|g| g.is(guest));
        let (answer, note) = (guest.answer.as_deref(), guest.note.as_deref());
        match guest.user.clone().or_else(|| known.and_then(|k| k.user)) {
            Some(user) if self.me.as_ref() == Some(&user) => {
                self.set_answer(&user, Some(key), answer, note, None);
            }
            Some(_) => {}
            None => self.set_answer_from(guest, key, answer),
        }
    }

    /// When to remind whoever is asking, or as for everything else.
    pub fn set_reminders(&mut self, before: &[i64]) {
        if self.me.is_none() {
            return;
        }
        let days = self
            .series
            .parts
            .first()
            .is_some_and(|p| p.timing.is_days());
        let field = if days { "days" } else { "before" };
        self.reminder =
            (!before.is_empty()).then(|| Fields::from_iter([(field.to_owned(), before.into())]));
    }

    /// Applies what is different between two versions of a file to one part.
    /// Everything the file did not touch stays, also if somebody else changed it
    /// here in the meantime.
    pub fn absorb(
        &mut self,
        part: usize,
        old: &Sheet,
        new: &Sheet,
        reread: impl Fn(&Sheet) -> Result<Sheet>,
    ) -> Result<()> {
        let id = self.series.parts[part].id.clone();
        let (before, after) = (&old.series.parts[0], &new.series.parts[0]);
        if old.private != new.private && (self.is_mine() || self.first("by").is_none()) {
            match new.private {
                true => self.hide(),
                false => self.show(),
            }
        }
        let people = old.guests != new.guests || old.answers != new.answers;
        if people && self.is_private() && !self.is_mine() {
            return Err(Error::bad_input(
                "guests",
                "of a private event are up to whoever made it",
            ));
        }
        let mut wish = Wish {
            fields: changed(&before.fields, &after.fields),
            timing: (before.timing != after.timing).then(|| after.timing.clone()),
            rule: (before.rule != after.rule).then(|| after.rule.clone()),
        };
        // Every program adds lines of its own, also to what says only "Busy".
        if self.is_private() && !self.is_mine() {
            wish.fields.remove("extra");
        }
        // Everything else says the same as before, so this alone is no change.
        wish.fields.remove("touched");
        wish.fields.remove("uid");
        self.alone(part, |me| {
            let one = me
                .series
                .first()
                .ok_or_else(|| Error::not_found("this event"))?;
            me.edit(Which::All, &one, &wish)
        })?;
        let part = self
            .series
            .parts
            .iter()
            .position(|p| p.id == id)
            .unwrap_or(part);
        if before.also != after.also {
            self.series.parts[part].also.clone_from(&after.also);
        }
        // If the whole series moved, so did what the file calls each time of it.
        let now = reread(&self.sheet(part))?;
        self.absorb_changes(part, &now, new);
        self.absorb_people(old, new);
        if old.reminders != new.reminders {
            self.set_reminders(&new.reminders);
        }
        Ok(())
    }

    /// Does something to one part and leaves the others alone.
    fn alone(&mut self, part: usize, work: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let mine = |key: &Key| self.series.part_of(*key) == Some(part);
        let (own, others) = self
            .series
            .own
            .clone()
            .into_iter()
            .partition(|(key, _)| mine(key));
        let mut me = self.clone();
        me.series.parts = vec![self.series.parts[part].clone()];
        me.series.own = own;
        work(&mut me)?;
        self.series.parts.splice(part..=part, me.series.parts);
        self.series.own = others;
        self.series.own.extend(me.series.own);
        self.details = me.details;
        Ok(())
    }

    fn absorb_changes(&mut self, part: usize, old: &Sheet, new: &Sheet) {
        let (before, after) = (&old.series, &new.series);
        let mut keys: Vec<Key> = before.own.keys().chain(after.own.keys()).copied().collect();
        keys.sort_unstable();
        keys.dedup();
        for file_key in keys {
            let (was, is) = (before.own.get(&file_key), after.own.get(&file_key));
            if same(was, is) {
                continue;
            }
            // From the day in the file to the key it has here.
            let at = after.parts[0].at_key(file_key);
            let here = self.series.parts[part].key(at);
            let here = self
                .series
                .find(here)
                .and_then(|one| one.changed)
                .unwrap_or(here);
            let Some(is) = is else {
                self.series.own.remove(&here);
                self.details.remove(&change_id(&self.series.line, here));
                continue;
            };
            if is.gone {
                self.series.own.insert(
                    here,
                    Own {
                        gone: true,
                        ..Own::default()
                    },
                );
                continue;
            }
            let private = self.is_private();
            let all = self.series.parts[part].fields.clone();
            let own = self.series.own.entry(here).or_default();
            own.gone = false;
            let said = |own: Option<&Own>, series: &Series, field: &str| -> Value {
                match own {
                    Some(own) if own.blank.iter().any(|f| f == field) => Value::Null,
                    Some(own) if own.fields.contains_key(field) => own.fields[field].clone(),
                    _ => series.parts[0]
                        .fields
                        .get(field)
                        .cloned()
                        .unwrap_or_default(),
                }
            };
            let mut hidden = Fields::new();
            for field in PLAIN.iter().chain(&["extra"]) {
                let (was, is) = (said(was, before, field), said(Some(is), after, field));
                if was == is {
                    continue;
                }
                match private && HIDDEN.contains(field) {
                    true => drop(hidden.insert((*field).to_owned(), is)),
                    false => own.set(field, &is, all.get(*field)),
                }
            }
            if was.and_then(|w| w.timing.as_ref()) != is.timing.as_ref() {
                own.timing.clone_from(&is.timing);
            }
            if own.is_nothing() {
                self.series.own.remove(&here);
            }
            if !hidden.is_empty() && self.is_mine() {
                let id = change_id(&self.series.line, here);
                hidden.retain(|_, value| !value.is_null());
                self.details.entry(id).or_default().extend(hidden);
            }
        }
    }

    fn absorb_people(&mut self, old: &Sheet, new: &Sheet) {
        for gone in old
            .guests
            .iter()
            .filter(|g| !new.guests.iter().any(|n| n.is(g)))
        {
            self.remove_guest(gone);
        }
        for guest in &new.guests {
            let before = old.guests.iter().find(|g| g.is(guest));
            if before != Some(guest) {
                // A program that does not know our IDs must not lose them.
                let user = guest
                    .user
                    .clone()
                    .or_else(|| before.and_then(|b| b.user.clone()));
                let taken_back =
                    guest.answer.is_none() && before.is_some_and(|b| b.answer.is_some());
                if let (true, Some(user)) = (taken_back, user.as_ref().filter(|_| user == self.me))
                {
                    self.set_answer(user, None, None, None, None);
                }
                self.add_guest(&self.believed(Guest {
                    user,
                    ..guest.clone()
                }));
            }
        }
        for (key, guest) in new
            .answers
            .iter()
            .filter(|said| !old.answers.contains(said))
        {
            self.take_answer(*key, guest);
        }
    }
}

/// The record of somebody on the list.
fn guest_id(line: &str, user: Option<&str>, email: Option<&str>) -> Option<String> {
    let who = user.map(str::to_owned);
    let who = who.or_else(|| email.map(str::to_lowercase))?;
    Some(format!("{line}_{who}"))
}

/// The list of a private event, as whoever made it keeps it.
fn keep_guests(guests: &[Record]) -> Value {
    let all = guests.iter().map(|record| {
        let mut fields = record.fields.clone();
        fields.remove("event");
        Value::Object(fields)
    });
    all.collect()
}

/// Takes that list out of the details again. Its owner can write anything there,
/// so somebody here is only a name on it.
pub fn kept_guests(details: &mut Details, line: &str) -> Vec<Record> {
    let kept = details.get_mut(line).and_then(|own| own.remove(GUESTS));
    let Some(Value::Array(all)) = kept else {
        return Vec::new();
    };
    let record = |one: Value| {
        let Value::Object(fields) = one else {
            return None;
        };
        let record = Record {
            fields,
            ..Record::new("guest", "")
        };
        let text = |field: &str| Some(record.text(field)).filter(|t| !t.is_empty());
        let id = guest_id(line, text("user"), text("email"))?;
        let here = text("user").is_some();
        let mut record = Record { id, ..record }.with("event", line);
        if here {
            for field in ["answer", "note", "some"] {
                record.fields.remove(field);
            }
        }
        Some(record)
    };
    all.into_iter().filter_map(record).collect()
}

/// What is different, with null for what is gone.
fn changed(before: &Fields, after: &Fields) -> Fields {
    let new = after
        .iter()
        .filter(|(field, value)| before.get(*field) != Some(value));
    let mut out: Fields = new
        .map(|(field, value)| (field.clone(), value.clone()))
        .collect();
    for field in before.keys().filter(|f| !after.contains_key(*f)) {
        out.insert(field.clone(), Value::Null);
    }
    out
}

/// Whether two changes say the same, whoever wrote them down when.
fn same(a: Option<&Own>, b: Option<&Own>) -> bool {
    let plain = |own: Option<&Own>| {
        let mut own = own.cloned().unwrap_or_default();
        own.fields.remove("touched");
        own.fields.remove("sequence");
        own
    };
    plain(a) == plain(b)
}

/// Somebody here, as a guest or a host.
pub async fn somebody(cx: &Cx, id: &str) -> Result<Guest> {
    let found = cx.person(id).await?;
    Ok(Guest {
        user: Some(id.to_owned()),
        email: found
            .as_ref()
            .map(|p| p.email.clone())
            .filter(|e| !e.is_empty()),
        name: found.map(|p| p.name).filter(|n| !n.is_empty()),
        ..Guest::default()
    })
}
