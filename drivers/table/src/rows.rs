//! What can be done to rows, one or many at a time.

use crate::field::DONE;
use crate::formula::title;
use crate::look::wish;
use crate::step::Step;
use crate::table::{Input, Sheet};
use nbk_driver::*;

/// The most rows one action works on.
pub(crate) const MOST: usize = 100_000;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

fn named(value: &Value, key: &str) -> Result<Fields> {
    let fields = value.as_object().cloned();
    fields.ok_or_else(|| wrong(key, "must be named values"))
}

pub(crate) async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let input = &call.input;
    let sheet = Sheet::load(cx).await?;
    let mut step = Step::new(cx, sheet);
    let on = call.on.as_ref();
    match (call.action.as_str(), on) {
        ("add", _) => add(&mut step, input).await?,
        ("add_many", _) => add_many(&mut step, input).await?,
        ("set", Some(row)) => {
            step.take(row.clone());
            step.set_all(&row.id, input).await?;
        }
        ("change", _) => change(&mut step, input).await?,
        ("move", _) => shift(&mut step, input).await?,
        ("remove", _) => remove(&mut step, input).await?,
        ("archive", _) => archive(&mut step, input).await?,
        ("done", Some(row)) => {
            if !step.sheet.has_done() {
                return Err(wrong(
                    "on",
                    "nothing in this table can be done. Add a status first",
                ));
            }
            step.take(row.clone());
            let done = input.there("done").map_or(!row.yes(DONE), |d| d == true);
            let at = step.sheet.find(DONE)?;
            step.set(&row.id, at, &done.into()).await?;
            let line = if done { "finished" } else { "reopened" };
            if row.yes(DONE) != done {
                step.line(line, json!({ "title": title(&row.fields) }));
            }
        }
        ("copy", _) => {
            let mut made = Vec::new();
            for id in rows(input)? {
                made.push(step.copy(&id, false).await?);
            }
            step.line("copied", json!({ "count": made.len() }));
            step.out.reply = json!({ "ids": made });
        }
        (other, _) => return Err(Error::unsupported(format!("action {other}"))),
    }
    step.finish().await
}

fn rows(input: &Fields) -> Result<Vec<String>> {
    let mut out = input.list("rows");
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|id| seen.insert(id.clone()));
    match out.len() {
        0 => Err(wrong("rows", "needs at least one row")),
        n if n > MOST => Err(wrong("rows", format!("can be {MOST} at most"))),
        _ => Ok(out),
    }
}

/// What `add` takes next to the columns of the table.
const PLACES: &[&str] = &["parent", "after", "before", "template", "id"];

async fn add(step: &mut Step<'_>, input: &Fields) -> Result<()> {
    let gap = step.gap(input.str("after"), input.str("before")).await?;
    let place = step.places(gap, 1).remove(0);
    let id = match input.str("id") {
        Some(id) => {
            let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
            if !(8..=64).contains(&id.len()) || !id.bytes().all(plain) {
                return Err(wrong("id", "is 8 to 64 letters and digits"));
            }
            if step.has(id).await? {
                return Err(wrong("id", "belongs to another row"));
            }
            step.add_as(id.to_owned(), input.str("parent"), place)
                .await?
        }
        None => step.add(input.str("parent"), place).await?,
    };
    if let Some(template) = input.str("template") {
        let template = step.cx.record("template", template).await?;
        fill(step, &id, &template).await?;
    }
    let mut values = input.clone();
    values.retain(|key, _| !PLACES.contains(&key.as_str()));
    step.set_all(&id, &values).await?;
    let row = step.named(&id);
    step.line("added", json!({ "title": row.text("title") }));
    step.out.reply = json!({ "id": id });
    Ok(())
}

/// Puts what a template has into a new row, and its subtasks below it. A value
/// that does not fit any more is left out.
async fn fill(step: &mut Step<'_>, id: &str, template: &Record) -> Result<()> {
    let mut open = vec![(
        id.to_owned(),
        template.fields.get("row").cloned().unwrap_or_default(),
        0,
    )];
    let mut count = 0;
    while let Some((id, saved, depth)) = open.pop() {
        for (key, value) in saved["values"].as_object().into_iter().flatten() {
            let (name, end) = key.split_once("__").unwrap_or((key, ""));
            let Some(at) = step
                .sheet
                .at(name)
                .filter(|at| step.sheet.fields[*at].typed())
            else {
                continue;
            };
            match end {
                "" => {
                    let _ = step.try_set(&id, at, value).await?;
                }
                "end" => {
                    let _ = step.set_end(&id, at, value).await;
                }
                _ => {}
            }
        }
        let below = saved["subtasks"].as_array().cloned().unwrap_or_default();
        let gap = step.gap(None, None).await?;
        for (one, place) in below.iter().zip(step.places(gap, below.len())) {
            count += 1;
            if count > 500 || depth > 10 {
                return Err(wrong("template", "has too many subtasks"));
            }
            let new = step.add(Some(&id), place).await?;
            open.push((new, one.clone(), depth + 1));
        }
    }
    Ok(())
}

async fn add_many(step: &mut Step<'_>, input: &Fields) -> Result<()> {
    let given = input.there("rows").and_then(Value::as_array);
    let given = given.filter(|r| !r.is_empty() && r.len() <= MOST);
    let given = given.ok_or_else(|| wrong("rows", format!("needs 1 to {MOST} rows")))?;
    let gap = step.gap(input.str("after"), input.str("before")).await?;
    let mut ids = Vec::new();
    for (n, (one, place)) in given.iter().zip(step.places(gap, given.len())).enumerate() {
        let mut values = named(one, "rows")?;
        let parent = values.remove("parent");
        let parent = parent
            .as_ref()
            .and_then(Value::as_str)
            .or(input.str("parent"));
        let id = step.add(parent, place).await?;
        let done = step.set_all(&id, &values).await;
        done.map_err(|why| wrong("rows", format!("row {}: {why}", n + 1)))?;
        ids.push(id);
    }
    step.line("added_many", json!({ "count": ids.len() }));
    step.out.reply = json!({ "ids": ids });
    Ok(())
}

/// Changes many rows. Either the same in all of them, by ID or by a filter, or
/// something else in each. That is what filling down and dragging a block do.
async fn change(step: &mut Step<'_>, input: &Fields) -> Result<()> {
    let mut work: Vec<(String, Fields)> = Vec::new();
    if let Some(cells) = input.there("cells") {
        let cells = cells
            .as_array()
            .ok_or_else(|| wrong("cells", "must be a list"))?;
        for one in cells {
            let id = one["row"]
                .as_str()
                .ok_or_else(|| wrong("cells", "needs a row"))?;
            work.push((id.to_owned(), named(&one["set"], "cells")?));
        }
    } else {
        let set = named(input.there("set").unwrap_or(&Value::Null), "set")?;
        let ids = match input.there("rows") {
            Some(_) => rows(input)?,
            None if input.there("filter").or(input.there("view")).is_some() => {
                matching(step, input).await?
            }
            None => return Err(wrong("rows", "needs rows, a filter or a view")),
        };
        work.extend(ids.into_iter().map(|id| (id, set.clone())));
    }
    if work.len() > MOST {
        return Err(wrong("rows", format!("can be {MOST} at most")));
    }
    let count = work.len();
    for (id, set) in work {
        step.set_all(&id, &set).await?;
    }
    step.out.reply = json!({ "changed": count });
    Ok(())
}

/// The IDs of every row a filter finds.
async fn matching(step: &mut Step<'_>, input: &Fields) -> Result<Vec<String>> {
    let (mut wish, _) = wish(step.cx, &mut step.sheet, input).await?;
    (wish.grouped, wish.totals) = (false, Vec::new());
    let mut out = Vec::new();
    let mut after = Value::Null;
    loop {
        let found = wish.find(step.cx, &step.sheet, &after, 1000).await?;
        out.extend(found.rows.into_iter().map(|r| r.id));
        after = found.next;
        if after.is_null() || out.len() > MOST {
            return Ok(out);
        }
    }
}

/// Moves rows, by hand or by dragging: to another place, into another row, and
/// perhaps into another column of a board at the same time.
async fn shift(step: &mut Step<'_>, input: &Fields) -> Result<()> {
    let ids = rows(input)?;
    let (after, before) = (input.str("after"), input.str("before"));
    for near in [after, before].into_iter().flatten() {
        if ids.iter().any(|id| id == near) {
            return Err(wrong("rows", "a row cannot go next to itself"));
        }
    }
    if let Some(parent) = input.str("parent") {
        for id in &ids {
            step.row(id).await?;
            step.put_under(id, parent).await?;
        }
    }
    if after.or(before).is_some() {
        let gap = step.gap(after, before).await?;
        for (id, place) in ids.iter().zip(step.places(gap, ids.len())) {
            step.write(id, "pos", place.into()).await?;
        }
    }
    if let Some(set) = input.there("set") {
        let set = named(set, "set")?;
        for id in &ids {
            step.set_all(id, &set).await?;
        }
        // That is news by itself: "set Status of Login to Done".
        return Ok(());
    }
    let title = step.named(&ids[0]).text("title").to_owned();
    match ids.len() {
        1 => step.line("moved", json!({ "title": title })),
        n => step.line("moved_many", json!({ "count": n })),
    }
    Ok(())
}

async fn remove(step: &mut Step<'_>, input: &Fields) -> Result<()> {
    let ids = rows(input)?;
    let mut all = Vec::new();
    for id in &ids {
        step.row(id).await?;
        all.push(id.clone());
        all.extend(step.under(id).await?);
    }
    let title = step.named(&ids[0]).text("title").to_owned();
    for id in &all {
        if let Some(draft) = step.drafts.get_mut(id) {
            draft.now = None;
        }
    }
    match ids.len() {
        1 => step.line("removed", json!({ "title": title })),
        n => step.line("removed_many", json!({ "count": n })),
    }
    Ok(())
}

/// Puts rows away, with everything below them, or brings them back.
async fn archive(step: &mut Step<'_>, input: &Fields) -> Result<()> {
    let ids = rows(input)?;
    let away = !input.yes("back");
    for id in &ids {
        step.row(id).await?;
        let mut all = vec![id.clone()];
        all.extend(step.under(id).await?);
        for id in all {
            let value = if away { true.into() } else { Value::Null };
            step.write(&id, "archived", value).await?;
        }
    }
    let title = step.named(&ids[0]).text("title").to_owned();
    let line = match (away, ids.len()) {
        (true, 1) => "archived",
        (true, _) => "archived_many",
        (false, 1) => "unarchived",
        (false, _) => "unarchived_many",
    };
    step.line(line, json!({ "title": title, "count": ids.len() }));
    Ok(())
}

/// Keeps a row as a template: what is in it, and its subtasks.
pub(crate) async fn save_template(cx: &Cx, row: &Record, input: &Fields) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let mut step = Step::new(cx, sheet);
    step.take(row.clone());
    let name = input
        .str("name")
        .unwrap_or(title(&row.fields))
        .trim()
        .to_owned();
    crate::table::check_name(&name)?;
    let mut all = step.under(&row.id).await?;
    if all.len() > 500 {
        return Err(wrong("on", "has too many subtasks for a template"));
    }
    all.insert(0, row.id.clone());
    // From the inside out, so that each can take its subtasks along.
    let mut saved: std::collections::BTreeMap<String, Value> = Default::default();
    for id in all.iter().rev() {
        let row = step.row(id).await?.clone();
        let mut values = Fields::new();
        for (key, value) in &row {
            let name = key.split_once("__").map_or(key.as_str(), |(name, _)| name);
            let field = step.sheet.at(name).map(|at| &step.sheet.fields[at]);
            let kept = field.is_some_and(|f| f.typed() && !f.inside() && f.id != "parent");
            if kept && name != DONE && name != "archived" {
                values.insert(key.clone(), value.clone());
            }
        }
        let mut below: Vec<&String> = Vec::new();
        for other in &all {
            let parent = step
                .drafts
                .get(other)
                .and_then(|d| d.now.as_ref()?.str("parent"));
            if parent == Some(id) && other != id {
                below.push(other);
            }
        }
        let below: Vec<Value> = below
            .iter()
            .filter_map(|b| saved.get(*b).cloned())
            .collect();
        saved.insert(id.clone(), json!({ "values": values, "subtasks": below }));
    }
    let template = Record::new("template", cx.new_id())
        .with("name", name)
        .with("row", saved.remove(&row.id).unwrap_or_default());
    let reply = json!({ "id": template.id });
    Ok(Outcome::default()
        .reply(reply)
        .say("added_template", &template)
        .put(template))
}
