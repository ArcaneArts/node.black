//! What can be done to the columns of a table.

use crate::field::{self, DONE, Field, HOWS, SUBTASKS, Type};
use crate::formula::{self, Gives, Ready, Work};
use crate::look::{meet_all, shown_text};
use crate::reach::Known;
use crate::step::Step;
use crate::table::{Input, Sheet, check_name};
use crate::value::{self, Cell, No, Val};
use crate::views::place;
use nbk_driver::*;
use std::sync::Arc;

const MOST: usize = 500;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

pub(crate) async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let all = cx.all(Query::of("field", 0)).await?;
    let mut call = call.clone();
    let nothing = Record::new("field", "");
    settle_far(
        cx,
        &sheet,
        call.on.as_ref().unwrap_or(&nothing),
        &mut call.input,
    )
    .await?;
    let Some(on) = &call.on else {
        return add(cx, sheet, &all, &call.input).await;
    };
    match call.action.as_str() {
        // These change what is in the rows.
        "change_field"
            if ["time", "range"].iter().any(|key| {
                let given = call.input.there(key);
                on.text("type") == "date" && given.is_some_and(|given| *given != on.yes(key))
            }) =>
        {
            retype(cx, sheet, on, &call.input).await
        }
        "change_field" => change(cx, sheet, &all, on, &call.input).await,
        "change_type" => retype(cx, sheet, on, &call.input).await,
        "remove_field" if on.id == "title" => Err(wrong("on", "every row needs a title")),
        "remove_field" => {
            let patch = Record::new("field", &on.id).with("removed", true);
            Ok(Outcome::default().say("removed_field", on).patch(patch))
        }
        "restore_field" => {
            // Somebody may have used the name since.
            let name = free_name(on.text("name"), &sheet);
            let mut patch = Record::new("field", &on.id).with("name", name);
            patch.fields.insert("removed".into(), Value::Null);
            Ok(Outcome::default().say("restored_field", on).patch(patch))
        }
        "add_option" | "change_option" | "remove_option" => {
            option(cx, on, &call.action, &call.input).await
        }
        other => Err(Error::unsupported(format!("action {other}"))),
    }
}

pub(crate) fn free_name(name: &str, sheet: &Sheet) -> String {
    let taken = |name: &str| {
        let low = name.to_lowercase();
        sheet
            .columns()
            .any(|at| sheet.fields[at].name.to_lowercase() == low)
    };
    let mut out = name.to_owned();
    let mut n = 2;
    while taken(&out) {
        out = format!("{name} {n}");
        n += 1;
    }
    out
}

/// Whether a count goes over the rows of another table.
fn far(record: &Record, input: &Fields, sheet: &Sheet) -> bool {
    let over = input.str("over").unwrap_or(record.text("over"));
    let found = sheet.find(over).ok().filter(|_| over != SUBTASKS);
    found.is_some_and(|at| {
        let field = &sheet.fields[at];
        field.kind == Type::Relation && !field.inside()
    })
}

/// Finds the field of another table that a count looks at, and puts its ID in
/// the place of its name. Whoever adds the count has to be able to open that
/// table.
async fn settle_far(cx: &Cx, sheet: &Sheet, on: &Record, input: &mut Fields) -> Result<()> {
    let Some(what) = input
        .str("what")
        .map(str::to_owned)
        .filter(|w| !w.is_empty())
    else {
        return Ok(());
    };
    if !far(on, input, sheet) {
        return Ok(());
    }
    let over = input.str("over").unwrap_or(on.text("over"));
    let there = cx.other(&sheet.fields[sheet.find(over)?].to).await?;
    let there = Sheet::load(&there).await?;
    let at = there.find(&what).map_err(|e| match e {
        Error::BadInput { why, .. } => wrong("what", format!("in the other table, {why}")),
        other => other,
    })?;
    input.insert("what".into(), there.fields[at].id.clone().into());
    Ok(())
}

/// Writes settings into the record of a column, checked, with IDs for names.
fn write(record: &mut Record, input: &Fields, sheet: &Sheet, node: &str) -> Result<()> {
    let kind = Type::find(record.text("type")).unwrap_or(Type::Text);
    for (key, given) in input {
        let text = given.as_str().unwrap_or_default().trim();
        let value = match key.as_str() {
            "after" | "before" | "preview" | "type" | "back_name" | "mutual" => {
                continue;
            }
            _ if given.is_null() => Value::Null,
            "name" => {
                check_name(text)?;
                let low = text.to_lowercase();
                let other = |at: &usize| {
                    let f = &sheet.fields[*at];
                    f.id != record.id && f.name.to_lowercase() == low
                };
                if sheet.columns().any(|at| other(&at)) {
                    return Err(wrong(
                        key,
                        format!("there is a field called {text} already"),
                    ));
                }
                text.into()
            }
            "options" => {
                let options = field::read_options(given, &[], kind == Type::Status)?;
                Field::written_options(&options)
            }
            "to" => {
                // A relation to this table is one without a table.
                if text == format!("node:{node}") {
                    Value::Null
                } else {
                    text.into()
                }
            }
            "formula" => {
                // Checked here as well, while it is still the way it was typed.
                let read = formula::parse(text, &sheet.fields).and_then(|read| {
                    formula::check(&read.node, &sheet.fields, &sheet.gives)?;
                    Ok(read.text)
                });
                read.map_err(|p| wrong(key, p.told(text)))?.into()
            }
            "over" if text == SUBTASKS => text.into(),
            // Fields of another table are looked up there, in `settle_far`.
            "what" if far(record, input, sheet) => text.into(),
            "over" | "what" => sheet.fields[sheet.find(text)?].id.clone().into(),
            "how" if !HOWS.contains(&text) => {
                return Err(wrong(key, format!("can be {}", HOWS.join(", "))));
            }
            _ => given.clone(),
        };
        record.fields.insert(key.clone(), value);
    }
    if kind == Type::Formula && record.text("formula").is_empty() {
        return Err(wrong("formula", "is empty"));
    }
    if kind.chosen() && !record.fields.contains_key("options") {
        let first = match kind {
            Type::Status => json!(["To do", "Doing", "Done"]),
            _ => json!([]),
        };
        let options = field::read_options(&first, &[], kind == Type::Status)?;
        record
            .fields
            .insert("options".into(), Field::written_options(&options));
    }
    if kind == Type::Rollup {
        settle_rollup(record, sheet)?;
    }
    Ok(())
}

fn settle_rollup(record: &mut Record, sheet: &Sheet) -> Result<()> {
    if !record.fields.contains_key("over") {
        record.fields.insert("over".into(), SUBTASKS.into());
    }
    if !record.fields.contains_key("how") {
        record.fields.insert("how".into(), "count".into());
    }
    let over = record.text("over");
    if over != SUBTASKS {
        let at = sheet.find(over)?;
        if sheet.fields[at].kind != Type::Relation {
            return Err(wrong("over", "has to be a relation, or subtasks"));
        }
        if !sheet.fields[at].inside() {
            // The columns there are not known here.
            return Ok(());
        }
    }
    let how = record.text("how");
    let Some(what) = sheet.at(record.text("what")) else {
        return match how {
            "count" | "done" => Ok(()),
            _ => Err(wrong("what", format!("{how} needs a field to look at"))),
        };
    };
    let gives = sheet.gives[what];
    let number = ["sum", "average", "lowest", "highest"].contains(&how);
    let date = ["earliest", "latest"].contains(&how);
    let fits = match gives {
        Gives::Any => true,
        Gives::Day | Gives::Time => !number,
        Gives::Num | Gives::Yes => !date,
        _ => !number && !date,
    };
    match fits {
        true => Ok(()),
        false => Err(wrong(
            "how",
            format!("{how} does not go with {}", sheet.fields[what].name),
        )),
    }
}

/// Checks that a column that is worked out can be, now that it is in place. A
/// formula that leads back to itself only shows then.
fn check_place(sheet: &Sheet, record: &Record) -> Result<()> {
    let mut with = sheet.clone();
    with.fields.retain(|f| f.id != record.id);
    with.fields.push(Arc::new(Field::read(record)));
    with.settle();
    let at = with.at(&record.id);
    match at.map(|at| &with.ready[at]) {
        Some(Ready::Wrong(why)) => {
            let key = if record.text("type") == "formula" {
                "formula"
            } else {
                "what"
            };
            Err(wrong(key, why.clone()))
        }
        _ => Ok(()),
    }
}

/// Reads the value every new row starts with.
fn settle_default(record: &mut Record, sheet: &Sheet) -> Result<()> {
    let Some(default) = record.fields.there("default") else {
        return Ok(());
    };
    let field = Field::read(record);
    let cell = value::read(&field, default, &sheet.reader());
    // It is kept the way it was typed: "tomorrow" is another day every day.
    cell.map_err(|no| wrong("default", no.why(&field)))?;
    Ok(())
}

/// Adds a column. Also used by imports and templates.
pub(crate) async fn add(cx: &Cx, sheet: Sheet, all: &[Record], input: &Fields) -> Result<Outcome> {
    let records = build(cx, &sheet, all, input)?;
    let Some(record) = records.first() else {
        return Err(Error::broken("a new column went missing"));
    };
    let kind = Type::find(record.text("type")).unwrap_or(Type::Text);
    let mut out = Outcome::default()
        .reply(json!({ "id": record.id }))
        .say("added_field", record);
    // Rows that are there already get their number, and are not done yet.
    let start = match kind {
        Type::Counter | Type::Status => true,
        Type::Checkbox => record.id == DONE,
        _ => false,
    };
    if start {
        let field = Field::read(record);
        let first = field.first_in("todo").map(|o| o.id.clone());
        let rows = cx.all(Query::of("row", 0).up("pos")).await?;
        for (n, row) in rows.iter().enumerate() {
            let mut patch = Record::new("row", &row.id);
            if kind == Type::Counter {
                patch = patch.with(&record.id, n as i64 + 1);
            } else {
                patch = patch.with(DONE, row.yes(DONE));
                let done = field.first_in(DONE).map(|o| o.id.clone());
                let status = if row.yes(DONE) { done } else { first.clone() };
                if let Some(status) = status.filter(|_| kind == Type::Status) {
                    patch = patch.with("status", status);
                }
            }
            out = out.patch(patch);
        }
    }
    out.changes
        .splice(0..0, records.into_iter().map(Change::Put));
    Ok(out)
}

/// The record of a new column, and of the one on the other side if it is a
/// relation with two.
pub(crate) fn build(cx: &Cx, sheet: &Sheet, all: &[Record], input: &Fields) -> Result<Vec<Record>> {
    if all.len() >= MOST {
        return Err(wrong("name", format!("there are {MOST} fields already")));
    }
    let kind = Type::find(input.str("type").unwrap_or("text"));
    let kind = kind.ok_or_else(|| wrong("type", "is not a type of field"))?;
    let name = input.str("name").unwrap_or_default().trim();
    check_name(name)?;
    let known: Vec<Field> = all.iter().map(Field::read).collect();
    if kind == Type::Status && known.iter().any(|f| f.id == "status") {
        let gone = known.iter().any(|f| f.id == "status" && f.removed);
        return Err(wrong(
            "type",
            match gone {
                true => "there was a status before. Bring that one back instead",
                false => "there is a status already. Use one_of for something else",
            },
        ));
    }
    let id = field::new_id(name, kind, &known);
    let mut record = Record::new("field", &id).with("type", kind.id());
    write(&mut record, input, sheet, &cx.node.id)?;
    record
        .fields
        .insert("pos".into(), place(cx, all, input, None)?.into());
    record.fields.retain(|_, v| !v.is_null());
    // The first date is the one a calendar shows, and the first person is who a
    // row is for, unless somebody says otherwise.
    if (kind == Type::Date || kind == Type::Person) && !input.contains_key("main") {
        let first = known.iter().all(|f| f.kind != kind);
        record.fields.insert("main".into(), first.into());
    }
    let inside = kind == Type::Relation && record.text("to").is_empty();
    let mut out = Vec::new();
    if inside && input.yes("mutual") {
        // The same on both sides, such as "related to".
        record.fields.insert("back".into(), id.clone().into());
    } else if let Some(back) = input.str("back_name").filter(|_| inside) {
        let low = back.trim().to_lowercase();
        check_name(back)?;
        if low == name.to_lowercase()
            || sheet
                .columns()
                .any(|at| sheet.fields[at].name.to_lowercase() == low)
        {
            return Err(wrong(
                "back_name",
                format!("there is a field called {back} already"),
            ));
        }
        let mut with = known;
        with.push(Field::read(&record));
        let other = field::new_id(back, kind, &with);
        let after = Fields::from_iter([("after".to_owned(), Value::from(id.clone()))]);
        let mut listed = all.to_vec();
        listed.push(record.clone());
        let place = place(cx, &listed, &after, None)?;
        out.push(
            Record::new("field", &other)
                .with("type", kind.id())
                .with("name", back.trim())
                .with("many", true)
                .with("back", id)
                .with("pos", place),
        );
        record.fields.insert("back".into(), other.into());
    }
    settle_default(&mut record, sheet)?;
    if kind.worked_out() {
        check_place(sheet, &record)?;
    }
    out.insert(0, record);
    Ok(out)
}

/// Changes the name or the settings of a column, and never its values.
async fn change(
    cx: &Cx,
    sheet: Sheet,
    all: &[Record],
    on: &Record,
    input: &Fields,
) -> Result<Outcome> {
    let mut after = on.clone();
    write(&mut after, input, &sheet, &cx.node.id)?;
    if input.there("after").or(input.there("before")).is_some() {
        after
            .fields
            .insert("pos".into(), place(cx, all, input, Some(&on.id))?.into());
    }
    after.fields.retain(|_, v| !v.is_null());
    settle_default(&mut after, &sheet)?;
    let kind = Type::find(on.text("type")).unwrap_or(Type::Text);
    if kind.worked_out() {
        check_place(&sheet, &after)?;
    }
    let mut patch = Record::new("field", &on.id);
    for (key, value) in &after.fields {
        if on.fields.get(key) != Some(value) {
            patch.fields.insert(key.clone(), value.clone());
        }
    }
    for key in on
        .fields
        .keys()
        .filter(|key| !after.fields.contains_key(*key))
    {
        patch.fields.insert(key.clone(), Value::Null);
    }
    if patch.fields.is_empty() {
        return Ok(Outcome::default());
    }
    // One of a type counts at a time.
    let mut others = Vec::new();
    if patch.fields.get("main").is_some_and(|m| m == true) {
        let same =
            |r: &&Record| r.text("type") == on.text("type") && r.yes("main") && r.id != on.id;
        others.extend(all.iter().filter(same));
    }
    let renamed = patch.fields.contains_key("name");
    let line = json!({ "name": on.text("name"), "to": after.text("name") });
    let mut out = Outcome::default();
    let id = if renamed {
        "renamed_field"
    } else {
        "changed_field"
    };
    let values = crate::step::values(line);
    out.activity.push(Activity::new(id, values));
    out = out.patch(patch);
    for other in others {
        out = out.patch(Record::new("field", &other.id).with("main", false));
    }
    Ok(out)
}

/// Changes the type of a column. Every value that can be read as the new type
/// is kept. What cannot is kept as a text next to the empty cell, until
/// somebody types something there.
async fn retype(cx: &Cx, sheet: Sheet, on: &Record, input: &Fields) -> Result<Outcome> {
    let old = Field::read(on);
    let name = input.str("type").unwrap_or(on.text("type"));
    let kind = Type::find(name).ok_or_else(|| wrong("type", "is not a type of field"))?;
    let fixed = match on.id.as_str() {
        "title" => Some("the title is always a text"),
        "status" | DONE => Some("this says what is done, so its type stays"),
        _ => None,
    };
    if let Some(why) = fixed.filter(|_| kind != old.kind) {
        return Err(wrong("type", format!("{why}. Add another field instead")));
    }
    if kind == Type::Status {
        return Err(wrong(
            "type",
            "a status is a field of its own. Add one instead",
        ));
    }
    let mut after = on.clone();
    after.fields.insert("type".into(), kind.id().into());
    if kind != old.kind {
        // Settings of the old type mean nothing to the new one.
        let stay = ["name", "type", "pos", "note", "was"];
        after.fields.retain(|key, _| stay.contains(&key.as_str()));
        if kind == Type::Person || kind == Type::Relation {
            after.fields.insert("many".into(), true.into());
        }
        if kind.chosen() && old.kind.chosen() {
            let options = on.fields.get("options").cloned().unwrap_or_default();
            after.fields.insert("options".into(), options);
        }
    }
    write(&mut after, input, &sheet, &cx.node.id)?;
    after.fields.retain(|_, v| !v.is_null());
    if kind.worked_out() {
        check_place(&sheet, &after)?;
    }

    // Choices are made from what is there, if there are not too many.
    let made = kind.chosen() && !old.kind.chosen() && input.there("options").is_none();
    let mut with = sheet.clone();
    with.fields.retain(|f| f.id != on.id);
    with.fields.push(Arc::new(Field::read(&after)));
    with.settle();
    let at = with.at(&on.id).ok_or_else(|| wrong("on", "was removed"))?;
    let mut reading = Step::new(cx, with);
    reading.new_choices = made;

    let counted = old.kind.worked_out() || old.kind == Type::Relation && kind != old.kind;
    let elsewhere = sheet.at(&on.id).filter(|_| counted);
    let (mut kept, mut lost, mut examples) = (0_u64, 0_u64, Vec::new());
    let mut patches = Vec::new();
    let mut query = Query {
        limit: 1000,
        ..Query::of("row", 0)
    };
    // What people typed stays below a column that is worked out from now on, so
    // changing it back finds everything again.
    while !kind.worked_out() {
        let page = cx.records(&query).await?;
        query.after = page.last().map(|last| query.place(last));
        let full = page.len() == query.limit;
        meet_all(cx, &mut reading.sheet, page.iter().map(|r| &r.fields)).await?;
        if kind == Type::Person && !old.of_people() {
            let names = page.iter().map(|row| row.text(&old.id));
            let names = names.flat_map(|n| n.split([',', ';'])).map(str::to_owned);
            reading
                .sheet
                .people
                .meet(cx, &names.collect::<Vec<_>>())
                .await?;
        }
        // Titles, and the results of a formula, are not in the row itself.
        let mut known = Known::default();
        if let Some(old_at) = elsewhere {
            for row in &page {
                known.rows.insert(row.id.clone(), row.fields.clone());
            }
            let ids: Vec<String> = page.iter().map(|r| r.id.clone()).collect();
            known.reach(cx, &sheet, &ids, &[old_at]).await?;
        }
        for row in page {
            let given = elsewhere.map(|old_at| {
                let work = Work::new(&sheet, &known);
                match work.value(&row.id, &row.fields, old_at) {
                    Val::Bad(_) => (String::new(), Value::Null),
                    Val::Num(n) => (shown_text(&work, &row, old_at), value::plain(n)),
                    _ => (shown_text(&work, &row, old_at), Value::Null),
                }
            });
            let Some(mut patch) = converted(&old, &mut reading, at, &row, given) else {
                continue;
            };
            if reading.sheet.fields[at].inside() {
                name_rows(&mut reading, &old, &mut patch).await?;
            }
            match patch.fields.get(&old.old()).and_then(Value::as_str) {
                Some(was) => {
                    lost += 1;
                    if examples.len() < 20 {
                        let title = formula::title(&row.fields);
                        examples.push(json!({ "row": row.id, "title": title, "was": was }));
                    }
                }
                None => kept += 1,
            }
            // What the new type has no place for can only be taken out by
            // writing the whole row.
            let defined = reading.sheet.fields[at].holds();
            let gone = |key: &String| {
                patch.fields[key].is_null() && defined.iter().all(|(id, _)| id != key)
            };
            patches.push(match patch.fields.keys().any(gone) {
                true => {
                    let mut whole = row;
                    whole.fields.extend(patch.fields);
                    whole.fields.retain(|_, value| !value.is_null());
                    Change::Put(whole)
                }
                false => Change::Patch(patch),
            });
        }
        if !full {
            break;
        }
    }
    let reply = json!({ "kept": kept, "lost": lost, "examples": examples });
    if input.yes("preview") {
        return Ok(Outcome::default().reply(reply));
    }
    if let Some(options) = reading
        .fields
        .remove(&on.id)
        .and_then(|mut f| f.remove("options"))
    {
        after.fields.insert("options".into(), options);
    }
    match lost > 0 {
        true => after.fields.insert("was".into(), true.into()),
        false => None,
    };
    let line = json!({ "name": on.text("name"), "type": kind.id().replace('_', " ") });
    let mut out = Outcome::default().reply(reply).put(after);
    out.activity
        .push(Activity::new("retyped_field", crate::step::values(line)));
    out.changes.extend(patches);
    Ok(out)
}

/// Finds the rows that titles mean. If one is not there, all of the text is
/// kept instead.
async fn name_rows(step: &mut Step<'_>, field: &Field, patch: &mut Record) -> Result<()> {
    let titles = patch.fields.list(&field.id);
    let mut ids = Vec::new();
    for title in &titles {
        ids.extend(step.which(title).await?.filter(|id| *id != patch.id));
    }
    if ids.len() == titles.len() {
        if !ids.is_empty() {
            patch.fields.insert(field.id.clone(), ids.into());
        }
        return Ok(());
    }
    patch.fields.insert(field.id.clone(), Value::Null);
    patch.fields.insert(field.old(), titles.join(", ").into());
    Ok(())
}

/// What a row needs when a column gets another type. Nothing if it has nothing
/// there.
///
/// `given` is its text and its number if they are not in the row itself.
fn converted(
    old: &Field,
    step: &mut Step,
    at: usize,
    row: &Record,
    given: Option<(String, Value)>,
) -> Option<Record> {
    let new = step.sheet.fields[at].clone();
    let mut patch = Record::new("row", &row.id);
    let was = row.text(&old.old()).to_owned();
    let raw = row.fields.get(&old.id).cloned().unwrap_or_default();
    let (text, raw) = match given {
        // It did not fit the last time. Perhaps it does now.
        _ if !was.is_empty() => (was, raw),
        Some((text, number)) => (text, number),
        None => {
            let (clock, people) = (&step.sheet.clock, &step.sheet.people);
            (value::text(old, &row.fields, clock, people), raw)
        }
    };
    if text.is_empty() && raw.is_null() && !row.fields.contains_key(&old.id) {
        return None;
    }
    for key in [old.id.clone(), old.end(), old.about(), old.old()] {
        if row.fields.contains_key(&key) {
            patch.fields.insert(key, Value::Null);
        }
    }
    let both = |fits: fn(Type) -> bool| fits(old.kind) && fits(new.kind);
    let list = |t: Type| matches!(t, Type::Link | Type::Relation);
    let direct = !raw.is_null()
        && (raw.is_number() && new.kind.numeric()
            || old.kind == new.kind
            || both(Type::chosen)
            || both(list));
    let read = match direct {
        true => {
            let end = row.fields.there(&old.end()).cloned();
            let value = match end.filter(|_| old.kind == Type::Date) {
                Some(end) => json!({ "start": raw, "end": end }),
                None => raw,
            };
            step.read(at, &value)
        }
        false => step.read(at, &text.clone().into()),
    };
    match read {
        Ok(cell) => put(&new, &mut patch, cell),
        Err(_) => {
            patch.fields.insert(new.old(), text.into());
        }
    }
    Some(patch)
}

fn put(field: &Field, patch: &mut Record, cell: Cell) {
    if field.has_end() {
        let end = if cell.more.is_null() {
            &cell.main
        } else {
            &cell.more
        };
        patch.fields.insert(field.end(), end.clone());
    }
    if field.kind == Type::Files && !cell.more.is_null() {
        patch.fields.insert(field.about(), cell.more.clone());
    }
    patch.fields.insert(field.id.clone(), cell.main);
}

/// Adds, changes or removes one thing that can be chosen.
async fn option(cx: &Cx, on: &Record, action: &str, input: &Fields) -> Result<Outcome> {
    let old = Field::read(on);
    if !old.kind.chosen() {
        return Err(wrong("on", "this field has no choices"));
    }
    let status = old.kind == Type::Status;
    let written = Field::written_options(&old.options);
    let mut all = written.as_array().cloned().unwrap_or_default();
    let find = |name: &str| {
        let found = old.choose(name);
        found
            .map(|c| c.id.clone())
            .ok_or_else(|| wrong("option", No::Choice(name.into()).why(&old)))
    };
    let mut one = match input.str("option") {
        Some(name) => {
            let id = find(name)?;
            let at = all.iter().position(|o| o["id"] == *id).unwrap_or_default();
            all.remove(at)
        }
        None if action == "add_option" => json!({}),
        None => return Err(wrong("option", "is needed")),
    };
    let removed = one["id"]
        .as_str()
        .filter(|_| action == "remove_option")
        .map(str::to_owned);
    if removed.is_none() {
        for key in ["name", "color", "group"] {
            if let Some(value) = input.str(key) {
                one[key] = value.into();
            }
        }
        let after = match input.str("after") {
            Some("") => Some(0),
            Some(name) => {
                let id = find(name)?;
                all.iter().position(|o| o["id"] == *id).map(|at| at + 1)
            }
            None => one["id"]
                .as_str()
                .and_then(|id| old.options.iter().position(|o| o.id == id)),
        };
        all.insert(after.unwrap_or(all.len()).min(all.len()), one.clone());
    }
    let options = field::read_options(&all.into(), &old.options, status)?;
    let new = Field {
        options,
        ..old.clone()
    };
    let mut out = Outcome::default();

    // Rows that have it move on to another choice, or to none.
    let to = input
        .str("to")
        .filter(|_| removed.is_some())
        .map(find)
        .transpose()?;
    if to.is_some() && to == removed {
        return Err(wrong("to", "is the one being removed"));
    }
    let changed = |c: &&field::Choice| new.finished(&c.id) != old.finished(&c.id);
    let regrouped: Vec<_> = old
        .options
        .iter()
        .filter(changed)
        .map(|c| c.id.clone())
        .collect();
    let mut affected = regrouped;
    affected.extend(removed.clone());
    affected.sort();
    affected.dedup();
    for id in affected {
        let is = if old.kind == Type::SeveralOf {
            Is::Has
        } else {
            Is::Equal
        };
        let rows = cx
            .all(Query::of("row", 0).only(&old.id, is, id.as_str()))
            .await?;
        for row in rows {
            let mut patch = Record::new("row", &row.id);
            let gone = removed.as_ref() == Some(&id);
            if gone {
                let value: Value = match old.kind {
                    Type::SeveralOf => {
                        let mut left = row.fields.list(&old.id);
                        left.retain(|l| *l != id);
                        left.extend(
                            to.clone()
                                .filter(|to| !row.fields.list(&old.id).contains(to)),
                        );
                        if left.is_empty() {
                            Value::Null
                        } else {
                            left.into()
                        }
                    }
                    _ => to.clone().map_or(Value::Null, Value::from),
                };
                patch.fields.insert(old.id.clone(), value);
            }
            if status {
                let now = if gone {
                    to.as_deref()
                } else {
                    Some(id.as_str())
                };
                let done = now.is_some_and(|now| new.finished(now));
                patch.fields.insert(DONE.into(), done.into());
            }
            out = out.patch(patch);
        }
    }
    let written = Field::written_options(&new.options);
    let mine = new
        .options
        .iter()
        .find(|o| Some(o.name.as_str()) == one["name"].as_str().map(str::trim));
    out.reply = json!({ "option": mine.map(|o| o.id.clone()) });
    let line = json!({ "name": on.text("name"), "option": one["name"] });
    let done = [
        ("add_", "added_"),
        ("change_", "changed_"),
        ("remove_", "removed_"),
    ];
    let done = done
        .iter()
        .fold(action.to_owned(), |line, (a, b)| line.replace(a, b));
    out.activity
        .push(Activity::new(&done, crate::step::values(line)));
    let patch = Record::new("field", &on.id).with("options", written);
    out.changes.insert(0, Change::Patch(patch));
    Ok(out)
}
