//! One step: everything that changes in rows because of one action.
//!
//! Changes are gathered in memory first. A change to one row can lead to others:
//! the other side of a relation, the next task of one that repeats, what the
//! rules say. All of it becomes one outcome, so it is saved together and undone
//! together.

use crate::dates::{self, Repeat};
use crate::field::{DONE, Field, Type};
use crate::formula;
use crate::order;
use crate::reach::directly_under;
use crate::table::{Input, Sheet};
use crate::value::{self, Cell, No, before};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The most choices that are made up while pasting or importing. A column with
/// more different values than this is not a list of choices.
const CHOICES: usize = 200;

/// One row in the middle of being changed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Draft {
    /// As it was. Nothing for a new one.
    pub before: Option<Fields>,
    /// As it is saved without this step doing anything. The same as before,
    /// except for what a device has changed already.
    pub base: Option<Fields>,
    /// As it will be. Nothing if it is removed.
    pub now: Option<Fields>,
    /// Whether a person changed it, and not only something that followed.
    pub by_hand: bool,
    /// Whether a rule or a repeating task made it. Such a row does not set off
    /// rules for new rows, or two rules could go on forever.
    pub made_by_rule: bool,
}

/// Everything that changes in one step.
pub(crate) struct Step<'a> {
    pub cx: &'a Cx,
    pub sheet: Sheet,
    pub drafts: BTreeMap<String, Draft>,
    /// The rows in the order they were first touched.
    pub touched: Vec<String>,
    /// Columns that changed, such as one that got a new choice.
    pub fields: BTreeMap<String, Fields>,
    pub out: Outcome,
    /// Whether a choice nobody has heard of is added to the column.
    pub new_choices: bool,
    counters: BTreeMap<String, i64>,
}

impl<'a> Step<'a> {
    pub(crate) fn new(cx: &'a Cx, sheet: Sheet) -> Self {
        Self {
            cx,
            sheet,
            drafts: BTreeMap::new(),
            touched: Vec::new(),
            fields: BTreeMap::new(),
            out: Outcome::default(),
            new_choices: false,
            counters: BTreeMap::new(),
        }
    }

    fn draft(&mut self, id: &str, draft: Draft) -> &mut Draft {
        if !self.drafts.contains_key(id) {
            self.touched.push(id.to_owned());
        }
        self.drafts.entry(id.to_owned()).or_insert(draft)
    }

    /// Whether there is such a row, now that everything so far has happened.
    pub(crate) async fn has(&mut self, id: &str) -> Result<bool> {
        if let Some(draft) = self.drafts.get(id) {
            return Ok(draft.now.is_some());
        }
        let Some(row) = self.cx.find("row", id).await? else {
            return Ok(false);
        };
        self.take(row);
        Ok(true)
    }

    /// Starts from a row that was read already.
    pub(crate) fn take(&mut self, row: Record) {
        let draft = Draft {
            before: Some(row.fields.clone()),
            base: Some(row.fields.clone()),
            now: Some(row.fields),
            ..Draft::default()
        };
        self.draft(&row.id, draft);
    }

    /// Starts from a row that somebody changed on a device.
    pub(crate) fn take_edit(&mut self, edit: &Edit) {
        let Some(id) = edit
            .record()
            .filter(|r| r.kind == "row")
            .map(|r| r.id.clone())
        else {
            return;
        };
        let fields = |row: &Option<Record>| row.as_ref().map(|r| r.fields.clone());
        let draft = Draft {
            before: fields(&edit.before),
            base: fields(&edit.after),
            now: fields(&edit.after),
            by_hand: true,
            made_by_rule: false,
        };
        self.draft(&id, draft);
    }

    /// The row as it is at this point.
    pub(crate) async fn row(&mut self, id: &str) -> Result<&mut Fields> {
        let missing = || Error::not_found(format!("row {id}"));
        if !self.has(id).await? {
            return Err(missing());
        }
        let draft = self.drafts.get_mut(id);
        draft.and_then(|d| d.now.as_mut()).ok_or_else(missing)
    }

    fn by_hand(&mut self, id: &str) {
        if let Some(draft) = self.drafts.get_mut(id) {
            draft.by_hand = true;
        }
    }

    /// Changes something a row has, whatever it is.
    pub(crate) async fn write(&mut self, id: &str, key: &str, value: Value) -> Result<()> {
        let row = self.row(id).await?;
        match value.is_null() {
            true => row.remove(key),
            false => row.insert(key.to_owned(), value),
        };
        Ok(())
    }

    /// Changes a cell to what somebody typed.
    pub(crate) async fn set(&mut self, id: &str, at: usize, value: &Value) -> Result<()> {
        self.try_set(id, at, value).await?.map_err(|why| {
            let field = &self.sheet.fields[at];
            Error::bad_input(&field.id, why)
        })
    }

    /// The same, where a value that does not fit is not the end of it.
    pub(crate) async fn try_set(
        &mut self,
        id: &str,
        at: usize,
        value: &Value,
    ) -> Result<std::result::Result<(), String>> {
        if self.sheet.fields[at].of_people() {
            let names = value::texts(value).unwrap_or_default();
            self.sheet.people.meet(self.cx, &names).await?;
        }
        let mut cell = match self.read(at, value) {
            Ok(cell) => cell,
            Err(why) => return Ok(Err(why)),
        };
        let field = self.sheet.fields[at].clone();
        if let Some(rule) = cell.main.as_str().filter(|_| field.id == "repeats") {
            // Other apps read this one, so it is always an RRULE.
            match Repeat::read(rule) {
                Ok(rule) => cell.main = rule.write().into(),
                Err(why) => return Ok(Err(why)),
            }
        }
        if field.id == "parent" {
            return Ok(Err("changes by moving the row".into()));
        }
        self.row(id).await?;
        self.by_hand(id);
        if field.inside() {
            return self.relate(id, &field, &cell.main).await;
        }
        self.put(id, &field, cell).await?;
        Ok(Ok(()))
    }

    /// Reads what somebody typed for a column. A choice that is new is added,
    /// where that is wanted.
    pub(crate) fn read(&mut self, at: usize, value: &Value) -> std::result::Result<Cell, String> {
        loop {
            let field = &self.sheet.fields[at];
            match value::read(field, value, &self.sheet.reader()) {
                Err(No::Choice(name)) if self.new_choices && field.options.len() < CHOICES => {
                    self.add_choice(at, &name).map_err(|e| e.to_string())?;
                }
                other => return other.map_err(|no| no.why(field)),
            }
        }
    }

    pub(crate) fn add_choice(&mut self, at: usize, name: &str) -> Result<()> {
        let field = Arc::make_mut(&mut self.sheet.fields[at]);
        let written = Field::written_options(&field.options);
        let mut all = written.as_array().cloned().unwrap_or_default();
        all.push(name.into());
        let status = field.kind == Type::Status;
        field.options = crate::field::read_options(&all.into(), &field.options, status)?;
        let options = Field::written_options(&field.options);
        let id = field.id.clone();
        self.fields
            .entry(id)
            .or_default()
            .insert("options".into(), options);
        Ok(())
    }

    /// Changes a cell to a value that was read, and what goes with it.
    async fn put(&mut self, id: &str, field: &Field, cell: Cell) -> Result<()> {
        // Only for what needs them. This runs for every cell of an import.
        let status = match field.id == DONE {
            true => self.sheet.status().cloned(),
            false => None,
        };
        let zone = field.has_end().then(|| self.sheet.clock.clone());
        let row = self.row(id).await?;
        let write = |row: &mut Fields, key: &str, value: Value| match value.is_null() {
            true => row.remove(key),
            false => row.insert(key.to_owned(), value),
        };
        row.remove(&field.old());
        if let Some(status) = status {
            // Ticking a task off is the same as giving it the first status that
            // counts as done.
            let done = cell.main == true;
            if row.yes(DONE) != done {
                let choice = status.first_in(if done { DONE } else { "todo" });
                let choice =
                    choice.or_else(|| status.options.iter().find(|o| (o.group == DONE) == done));
                let id = choice.map_or(Value::Null, |c| c.id.clone().into());
                write(row, "status", id);
                write(row, DONE, done.into());
            }
            return Ok(());
        }
        if field.id == DONE {
            write(row, DONE, (cell.main == true).into());
            return Ok(());
        }
        if field.kind == Type::Status {
            let done = cell.main.as_str().is_some_and(|id| field.finished(id));
            write(row, DONE, done.into());
        }
        if field.has_end() {
            let old = (row.get(&field.id).cloned(), row.get(&field.end()).cloned());
            let end = match (&cell.more, old) {
                _ if cell.main.is_null() => Value::Null,
                (more, _) if !more.is_null() => more.clone(),
                // Something that is moved stays as long as it was.
                (_, (Some(start), Some(end))) => {
                    let end = zone.and_then(|zone| moved(&start, &end, &cell.main, &zone));
                    end.unwrap_or_else(|| cell.main.clone())
                }
                _ => cell.main.clone(),
            };
            write(row, &field.end(), end);
        }
        if field.kind == Type::Files {
            write(row, &field.about(), cell.more);
        }
        write(row, &field.id, cell.main);
        Ok(())
    }

    /// Changes only the end of a range.
    pub(crate) async fn set_end(&mut self, id: &str, at: usize, value: &Value) -> Result<()> {
        let field = self.sheet.fields[at].clone();
        let key = field.end();
        let wrong = |why: &str| Error::bad_input(&key, why);
        let cell = self.read(at, value).map_err(|why| wrong(&why))?;
        self.row(id).await?;
        self.by_hand(id);
        let row = self.row(id).await?;
        let start = row.get(&field.id).cloned();
        let end = match (cell.main, start) {
            (Value::Null, None) => return Ok(()),
            (Value::Null, Some(start)) => start,
            (end, None) => {
                row.insert(field.id.clone(), end.clone());
                end
            }
            (end, Some(start)) if before(&end, &start) => {
                return Err(wrong("is before the start"));
            }
            (end, _) => end,
        };
        row.insert(key, end);
        Ok(())
    }

    /// Changes several cells of a row: columns by name or ID, and `due__end`.
    pub(crate) async fn set_all(&mut self, id: &str, values: &Fields) -> Result<()> {
        // The start of a range comes first, because the end is checked by it.
        let ends = values.iter().filter(|(key, _)| key.contains("__"));
        let rest = values.iter().filter(|(key, _)| !key.contains("__"));
        for (key, value) in rest {
            let at = self.sheet.find(key)?;
            let field = &self.sheet.fields[at];
            // Names of files may come next to the files.
            let names = values
                .get(&field.about())
                .filter(|_| field.kind == Type::Files);
            let value = match (names, value) {
                (Some(names), Value::Array(ids)) => with_names(ids, names),
                _ => value.clone(),
            };
            self.set(id, at, &value).await?;
        }
        for (key, value) in ends {
            let (name, part) = key.split_once("__").unwrap_or((key, ""));
            let at = self.sheet.find(name)?;
            match part {
                "end" if self.sheet.fields[at].has_end() => self.set_end(id, at, value).await?,
                "about" => {}
                _ => return Err(Error::bad_input(key, "there is no such field")),
            }
        }
        Ok(())
    }

    /// Changes a relation, on both sides if it has two.
    pub(crate) async fn relate(
        &mut self,
        id: &str,
        field: &Field,
        value: &Value,
    ) -> Result<std::result::Result<(), String>> {
        let given: Vec<&str> = value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let old = formula::ids(field, self.row(id).await?);
        let old: Vec<String> = old.into_iter().map(str::to_owned).collect();
        let mut new: Vec<String> = Vec::new();
        for one in given {
            // What was there already may stay, even if the row is gone.
            let found = match old.iter().any(|o| o == one) {
                true => Some(one.to_owned()),
                false => self.which(one).await?,
            };
            let Some(found) = found else {
                return Ok(Err(format!("there is no row called {one}")));
            };
            if found == id {
                return Ok(Err("cannot lead to the same row".into()));
            }
            if !new.contains(&found) {
                new.push(found);
            }
        }
        let other = self.sheet.other_side(field).cloned();
        self.put(id, field, listed(&new).into()).await?;
        let Some(other) = other else {
            return Ok(Ok(()));
        };
        for gone in old.iter().filter(|o| !new.contains(o)) {
            self.unlink(gone, &other, id).await?;
        }
        for added in new.iter().filter(|n| !old.contains(n)) {
            if !self.has(added).await? {
                continue;
            }
            let row = self.row(added).await?;
            let there = formula::ids(&other, row).into_iter().map(str::to_owned);
            let mut there: Vec<String> = there.filter(|t| t != id).collect();
            if !other.many {
                // It belonged to another row until now.
                for before in std::mem::take(&mut there) {
                    self.unlink(&before, field, added).await?;
                }
            }
            there.push(id.to_owned());
            self.write(added, &other.id, listed(&there)).await?;
        }
        Ok(Ok(()))
    }

    async fn unlink(&mut self, id: &str, field: &Field, from: &str) -> Result<()> {
        if self.has(id).await? {
            let row = self.row(id).await?;
            let left = formula::ids(field, row).into_iter().filter(|i| *i != from);
            let left: Vec<String> = left.map(str::to_owned).collect();
            self.write(id, &field.id, listed(&left)).await?;
        }
        Ok(())
    }

    /// The row somebody means, by its ID or its title.
    pub(crate) async fn which(&mut self, one: &str) -> Result<Option<String>> {
        match self.has(one).await? {
            true => Ok(Some(one.to_owned())),
            false => self.by_title(one).await,
        }
    }

    async fn by_title(&mut self, title: &str) -> Result<Option<String>> {
        let same = |row: &Fields| row.str("title") == Some(title);
        let new = self
            .drafts
            .iter()
            .find(|(_, d)| d.now.as_ref().is_some_and(same));
        if let Some((id, _)) = new {
            return Ok(Some(id.clone()));
        }
        let query = Query::of("row", 1).only("title", Is::Equal, title);
        let found = self.cx.records(&query).await?.pop();
        Ok(found.map(|row| row.id))
    }

    /// Adds a row with what every new row in this table starts with.
    pub(crate) async fn add(&mut self, parent: Option<&str>, pos: String) -> Result<String> {
        self.add_as(self.cx.new_id(), parent, pos).await
    }

    /// The same with an ID that was chosen already.
    pub(crate) async fn add_as(
        &mut self,
        id: String,
        parent: Option<&str>,
        pos: String,
    ) -> Result<String> {
        let mut row = Fields::new();
        row.insert("pos".into(), pos.into());
        row.insert("made_at".into(), self.cx.now.into());
        if let Some(user) = &self.cx.caller.user {
            row.insert("made_by".into(), user.clone().into());
        }
        if let Some(parent) = parent.filter(|p| !p.is_empty()) {
            if !self.has(parent).await? {
                return Err(Error::bad_input(
                    "parent",
                    format!("there is no row {parent}"),
                ));
            }
            row.insert("parent".into(), parent.into());
        }
        if self.sheet.has_done() {
            row.insert(DONE.into(), false.into());
        }
        let draft = Draft {
            now: Some(row),
            by_hand: true,
            ..Draft::default()
        };
        self.draft(&id, draft);
        for at in self.starts() {
            let field = self.sheet.fields[at].clone();
            if field.kind == Type::Counter {
                let number = self.count(&field.id).await?;
                self.write(&id, &field.id, number.into()).await?;
            } else if !field.default.is_null() {
                // A default that does not fit any more is nobody's mistake now.
                let default = field.default.clone();
                let _ = self.try_set(&id, at, &default).await?;
            } else if let Some(first) = field
                .first_in("todo")
                .filter(|_| field.kind == Type::Status)
            {
                let first = Cell::from(Value::from(first.id.clone()));
                self.put(&id, &field, first).await?;
            }
        }
        Ok(id)
    }

    /// The columns that have something in a new row.
    pub(crate) fn starts(&self) -> Vec<usize> {
        let starts = |at: &usize| {
            let field = &self.sheet.fields[*at];
            !field.default.is_null() || matches!(field.kind, Type::Counter | Type::Status)
        };
        self.sheet.columns().filter(starts).collect()
    }

    /// The next running number.
    pub(crate) async fn count(&mut self, field: &str) -> Result<i64> {
        if !self.counters.contains_key(field) {
            let last = Query::of("row", 1)
                .only(field, Is::There, Value::Null)
                .down(field);
            let last = self.cx.records(&last).await?.pop();
            let last = last.and_then(|row| row.number(field)).unwrap_or_default();
            self.counters.insert(field.to_owned(), last);
        }
        let last = self.counters.entry(field.to_owned()).or_default();
        *last += 1;
        Ok(*last)
    }

    /// The two places something has to go between. Without a row to go by, that
    /// is the end of the table.
    pub(crate) async fn gap(
        &mut self,
        after: Option<&str>,
        before: Option<&str>,
    ) -> Result<(Option<String>, Option<String>)> {
        let place = |row: &Fields| row.str("pos").unwrap_or_default().to_owned();
        if let Some(id) = after {
            let mine = place(self.row(id).await?);
            let query = Query::of("row", 1)
                .only("pos", Is::AtLeast, mine.clone())
                .up("pos");
            let after = Some(Place {
                values: vec![mine.clone().into()],
                id: id.to_owned(),
            });
            let next = self.cx.records(&Query { after, ..query }).await?.pop();
            let next = next.map(|row| place(&row.fields));
            if next.as_ref() != Some(&mine) {
                return Ok((Some(mine), next));
            }
            // Two rows in the same place, which only a device can bring about.
            // Whatever comes after this one moves on.
            let next = self.apart(id, &mine).await?;
            return Ok((Some(mine), Some(next)));
        }
        if let Some(id) = before {
            let mine = place(self.row(id).await?);
            let query = Query::of("row", 1)
                .only("pos", Is::Below, mine.clone())
                .down("pos");
            let last = self.cx.records(&query).await?.pop();
            return Ok((last.map(|row| place(&row.fields)), Some(mine)));
        }
        let last = self
            .cx
            .records(&Query::of("row", 1).down("pos"))
            .await?
            .pop();
        // Rows that are new in this very step count as well.
        let new = self.drafts.values().filter(|d| d.before.is_none());
        let new = new.filter_map(|d| d.now.as_ref()).map(place).max();
        Ok((last.map(|row| place(&row.fields)).max(new), None))
    }

    async fn apart(&mut self, id: &str, place: &str) -> Result<String> {
        let same = Query::of("row", 0).only("pos", Is::Equal, place).up("pos");
        let same = self.cx.all(same).await?;
        let later: Vec<String> = same
            .into_iter()
            .map(|r| r.id)
            .filter(|r| r.as_str() > id)
            .collect();
        let next = Query::of("row", 1)
            .only("pos", Is::AtLeast, format!("{place}0"))
            .up("pos");
        let next = self.cx.records(&next).await?.pop();
        let next = next.map(|row| row.text("pos").to_owned());
        let salts: Vec<_> = later.iter().map(|id| order::salt(id)).collect();
        let places = order::spread(Some(place), next.as_deref(), &salts);
        for (id, place) in later.iter().zip(&places) {
            self.write(id, "pos", place.clone().into()).await?;
        }
        let first = places.into_iter().next();
        first.ok_or_else(|| Error::broken("two rows share a place and neither was found"))
    }

    /// Several places in a gap, in order.
    pub(crate) fn places(
        &self,
        gap: (Option<String>, Option<String>),
        count: usize,
    ) -> Vec<String> {
        let salts: Vec<String> = match count {
            1 => vec![order::salt(&self.cx.new_id())],
            // One new ID is enough to be different from somebody else's.
            _ => vec![order::salt(&self.cx.new_id()); count],
        };
        order::spread(gap.0.as_deref(), gap.1.as_deref(), &salts)
    }

    /// Everything below a row, in order, each after what it is in.
    pub(crate) async fn under(&mut self, id: &str) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let mut open = vec![id.to_owned()];
        let mut seen = BTreeSet::from([id.to_owned()]);
        while let Some(next) = open.pop() {
            if next != id {
                out.push(next.clone());
            }
            let mut found = Vec::new();
            for row in directly_under(self.cx, &next).await? {
                let known = row.id.clone();
                if seen.insert(known.clone()) {
                    if !self.drafts.contains_key(&known) {
                        self.take(row);
                    }
                    found.push(known);
                }
            }
            found.reverse();
            open.extend(found);
        }
        Ok(out)
    }

    /// Puts a row below another, or at the top. A row cannot end up inside
    /// itself.
    pub(crate) async fn put_under(&mut self, id: &str, parent: &str) -> Result<()> {
        if parent.is_empty() {
            return self.write(id, "parent", Value::Null).await;
        }
        let mut above = parent.to_owned();
        for _ in 0..DEEPEST {
            if above == id {
                let why = "is inside this row already, so this row cannot go in there";
                return Err(Error::bad_input("parent", why));
            }
            let next = self.parent(&above).await?;
            if next.is_empty() || !self.has(&next).await? {
                return self.write(id, "parent", parent.into()).await;
            }
            above = next;
        }
        Err(Error::bad_input("parent", "is too deep already"))
    }

    async fn parent(&mut self, id: &str) -> Result<String> {
        Ok(self
            .row(id)
            .await?
            .str("parent")
            .unwrap_or_default()
            .to_owned())
    }

    /// Copies a row and everything below it. `fresh` starts it over: nothing is
    /// done yet.
    pub(crate) async fn copy(&mut self, id: &str, fresh: bool) -> Result<String> {
        let mut all = vec![id.to_owned()];
        all.extend(self.under(id).await?);
        let gap = self.gap(Some(id), None).await?;
        let places = self.places(gap, all.len());
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for (old, place) in all.iter().zip(places) {
            let row = self.row(old).await?.clone();
            let parent = row
                .str("parent")
                .map(|p| names.get(p).cloned().unwrap_or(p.to_owned()));
            let parent = match parent {
                Some(parent) if self.has(&parent).await? => Some(parent),
                _ => None,
            };
            let new = self.add(parent.as_deref(), place).await?;
            names.insert(old.clone(), new.clone());
            for (key, value) in row {
                let own = [
                    "pos",
                    "parent",
                    "made_by",
                    "made_at",
                    "changed_by",
                    "changed_at",
                ];
                let started = fresh && ["status", DONE].contains(&key.as_str());
                let field = self.sheet.at(&key).map(|at| &self.sheet.fields[at]);
                let once = field.is_some_and(|f| f.kind == Type::Counter || f.inside());
                if !own.contains(&key.as_str()) && !started && !once {
                    self.write(&new, &key, value).await?;
                }
            }
        }
        let first = names.remove(id);
        first.ok_or_else(|| Error::broken("a copy of a row went missing"))
    }
}

/// How many rows can be inside each other.
pub(crate) const DEEPEST: usize = 30;

pub(crate) fn values(value: Value) -> Fields {
    match value {
        Value::Object(fields) => fields.into_iter().filter(|(_, v)| !v.is_null()).collect(),
        _ => Fields::new(),
    }
}

/// A list as it is stored: nothing, if there is nothing in it.
fn listed(all: &[String]) -> Value {
    match all.is_empty() {
        true => Value::Null,
        false => all.into(),
    }
}

fn with_names(ids: &[Value], names: &Value) -> Value {
    let one = |id: &Value| {
        let Some(blob) = id.as_str() else {
            return id.clone();
        };
        let mut out = names[blob].clone();
        if !out.is_object() {
            out = json!({});
        }
        out["blob"] = blob.into();
        out
    };
    ids.iter().map(one).collect()
}

/// Where something ends that started and ended here, and now starts there.
pub(crate) fn moved(start: &Value, end: &Value, to: &Value, clock: &dates::Clock) -> Option<Value> {
    if let (Some(start), Some(end), Some(to)) = (start.as_i64(), end.as_i64(), to.as_i64()) {
        return Some(to.checked_add(end.checked_sub(start)?)?.into());
    }
    let day = |v: &Value| match v {
        Value::String(day) => dates::day(day),
        at => clock.day_of(at.as_i64()?),
    };
    let days = dates::days_between(day(start)?, day(end)?);
    let end = dates::add_days(day(to)?, days)?;
    match to.is_string() {
        true => Some(end.to_string().into()),
        false => clock.start(end).map(Value::from),
    }
}
