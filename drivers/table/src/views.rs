//! Saved ways to look at a table, for everyone or for one person, and forms.

use crate::field::{Field, HOWS, Type};
use crate::filter::Filter;
use crate::look::read_sort;
use crate::step::Step;
use crate::table::{Input, Sheet, check_name};
use crate::{order, rules};
use nbk_driver::*;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

/// A filter with IDs in the place of names, so renaming something does not
/// change what a view shows. In a rule, "me" is whoever wrote it.
pub(crate) fn with_ids(filter: &Value, sheet: &Sheet, fix_me: bool) -> Value {
    if let Some(name) = filter["field"].as_str() {
        let mut out = filter.clone();
        let Ok(at) = sheet.find(name) else {
            return out;
        };
        let field = &sheet.fields[at];
        out["field"] = field.id.clone().into();
        let one = |value: &Value| match value.as_str() {
            // In a view, "me" is whoever looks at it.
            Some(name) if field.of_people() && (name != "me" || fix_me) => {
                sheet.people.find(name).map_or(value.clone(), Value::from)
            }
            Some(name) if field.kind.chosen() => field
                .choose(name)
                .map_or(value.clone(), |c| c.id.clone().into()),
            _ => value.clone(),
        };
        out["value"] = match &filter["value"] {
            Value::Array(all) => all.iter().map(one).collect(),
            value => one(value),
        };
        return out;
    }
    match filter {
        Value::Object(parts) => {
            let settled = |(key, part): (&String, &Value)| {
                let part = match part {
                    Value::Array(all) => all.iter().map(|p| with_ids(p, sheet, fix_me)).collect(),
                    one => with_ids(one, sheet, fix_me),
                };
                (key.clone(), part)
            };
            Value::Object(parts.iter().map(settled).collect())
        }
        other => other.clone(),
    }
}

/// Checks what somebody wants a view to be, and writes it into its record.
fn write(record: &mut Record, input: &Fields, sheet: &Sheet) -> Result<()> {
    for (key, value) in input {
        if ["after", "before"].contains(&key.as_str()) {
            continue;
        }
        if value.is_null() {
            record.fields.insert(key.clone(), Value::Null);
            continue;
        }
        let id = |name: &str| sheet.find(name).map(|at| sheet.fields[at].id.clone());
        let text = value.as_str().unwrap_or_default();
        let settled = match key.as_str() {
            "name" => {
                check_name(text)?;
                text.trim().into()
            }
            "filter" => {
                Filter::read(value, sheet, false)?;
                with_ids(value, sheet, false)
            }
            "sort" => {
                let sort = read_sort(value, sheet, false)?;
                let one = |(at, down): &(usize, bool)| json!({ "field": sheet.fields[*at].id, "down": down });
                sort.iter().map(one).collect()
            }
            "group" | "date" | "cover" | "color" if !text.is_empty() => id(text)?.into(),
            "columns" => {
                let all = value
                    .as_array()
                    .ok_or_else(|| wrong(key, "must be a list"))?;
                let mut out: Vec<Value> = Vec::new();
                for one in all {
                    let name = one.as_str().or_else(|| one["field"].as_str());
                    let id = id(name.ok_or_else(|| wrong(key, "needs fields"))?)?;
                    if out.iter().any(|o| o["field"] == *id) {
                        continue;
                    }
                    let mut settled = json!({ "field": id });
                    if let Some(width) = one["width"].as_f64() {
                        settled["width"] = (width.clamp(40.0, 2000.0) as i64).into();
                    }
                    if one["hidden"] == true {
                        settled["hidden"] = true.into();
                    }
                    out.push(settled);
                }
                out.into()
            }
            "totals" => {
                let all = value
                    .as_object()
                    .ok_or_else(|| wrong(key, "must be named"))?;
                let mut out = Fields::new();
                for (name, how) in all {
                    let how = how.as_str().filter(|h| HOWS.contains(h));
                    let how =
                        how.ok_or_else(|| wrong(key, format!("can be {}", HOWS.join(", "))))?;
                    out.insert(id(name)?, how.into());
                }
                out.into()
            }
            "questions" => {
                let all = value
                    .as_array()
                    .ok_or_else(|| wrong(key, "must be a list"))?;
                let mut out = Vec::new();
                for one in all {
                    let name = one.as_str().or_else(|| one["field"].as_str());
                    let at = sheet.find(name.ok_or_else(|| wrong(key, "needs fields"))?)?;
                    let field = &sheet.fields[at];
                    if !can_ask(field) {
                        return Err(wrong(key, format!("cannot ask for {}", field.name)));
                    }
                    let mut settled = json!({ "field": field.id });
                    for part in ["label", "help"] {
                        if let Some(text) = one[part].as_str() {
                            settled[part] = text.into();
                        }
                    }
                    if one["must"] == true {
                        settled["must"] = true.into();
                    }
                    out.push(settled);
                }
                out.into()
            }
            _ => value.clone(),
        };
        record.fields.insert(key.clone(), settled);
    }
    Ok(())
}

/// The kind of record an action on views is about.
fn kind(action: &str) -> &'static str {
    if action.contains("my_view") {
        "my_view"
    } else {
        "view"
    }
}

/// A place in a short list: after or before another one, or at the end.
pub(crate) fn place(cx: &Cx, all: &[Record], input: &Fields, me: Option<&str>) -> Result<String> {
    let mut all: Vec<&Record> = all.iter().filter(|r| Some(r.id.as_str()) != me).collect();
    all.sort_by_key(|r| (r.text("pos"), r.id.as_str()));
    let find = |key: &str| {
        let Some(id) = input.str(key) else {
            return Ok(None);
        };
        let at = all.iter().position(|r| r.id == id || r.text("name") == id);
        at.map(Some)
            .ok_or_else(|| wrong(key, format!("there is no {id}")))
    };
    let at = match (find("after")?, find("before")?) {
        (Some(at), _) => at + 1,
        (_, Some(at)) => at,
        _ => all.len(),
    };
    let pos = |at: usize| all.get(at).map(|r| r.text("pos"));
    let a = at.checked_sub(1).and_then(pos);
    Ok(order::between(
        a,
        pos(at).filter(|b| a < Some(b)),
        &order::salt(&cx.new_id()),
    ))
}

pub(crate) async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let kind = kind(&call.action);
    let shared = kind == "view";
    let mut sheet = Sheet::load(cx).await?;
    let all = cx.all(Query::of(kind, 0)).await?;
    let input = call.input.clone();
    if let Some(filter) = input.there("filter") {
        let mut names = Vec::new();
        Filter::names(filter, &sheet, &mut names);
        sheet.people.meet(cx, &names).await?;
    }
    let done = |out: Outcome, line: &str, view: &Record| match shared {
        true => out.say(line, view),
        // Nobody else needs to hear about it.
        false => out,
    };
    match &call.on {
        None => {
            if all.len() >= 200 {
                return Err(wrong("name", "there are 200 views already"));
            }
            let mut view = Record::new(kind, cx.new_id());
            write(&mut view, &input, &sheet)?;
            view.fields
                .insert("pos".into(), place(cx, &all, &input, None)?.into());
            view.fields.retain(|_, v| !v.is_null());
            let reply = json!({ "id": view.id });
            Ok(done(Outcome::default().reply(reply), "added_view", &view).put(view))
        }
        Some(view) if call.action.starts_with("remove") => {
            Ok(done(Outcome::default(), "removed_view", view).remove(view))
        }
        Some(view) => {
            let mut patch = Record::new(kind, &view.id);
            write(&mut patch, &input, &sheet)?;
            for key in ["name", "type"] {
                if patch.fields.get(key).is_some_and(Value::is_null) {
                    return Err(wrong(key, "is needed"));
                }
            }
            if input.there("after").or(input.there("before")).is_some() {
                let place = place(cx, &all, &input, Some(&view.id))?;
                patch.fields.insert("pos".into(), place.into());
            }
            if patch.fields.is_empty() {
                return Ok(Outcome::default());
            }
            let mut named = view.clone();
            named.fields.extend(patch.fields.clone());
            Ok(done(Outcome::default(), "changed_view", &named).patch(patch))
        }
    }
}

/// Whether a form can ask for this. Whoever fills it in may not be able to open
/// the table, so an answer can only make a new row and never change another.
fn can_ask(field: &Field) -> bool {
    field.typed() && field.id != "parent" && field.kind != Type::Relation
}

/// The questions of a form: the column, whether it has to be answered, and what
/// is asked. Without any, it asks for everything somebody can type in.
fn questions(view: &Record, sheet: &Sheet) -> Vec<(usize, bool, Value)> {
    let listed = view.fields.get("questions").and_then(Value::as_array);
    match listed {
        Some(all) => {
            let one = |q: &Value| {
                let at = sheet.at(q["field"].as_str()?)?;
                can_ask(&sheet.fields[at]).then(|| (at, q["must"] == true, q.clone()))
            };
            all.iter().filter_map(one).collect()
        }
        None => {
            let all = sheet.columns().filter(|at| can_ask(&sheet.fields[*at]));
            all.map(|at| (at, sheet.fields[at].id == "title", Value::Null))
                .collect()
        }
    }
}

async fn open_form(cx: &Cx, input: &Fields) -> Result<Record> {
    let named = input.str("view").unwrap_or_default();
    // Not one of somebody's own views: a form is for others.
    let forms = cx
        .all(Query::of("view", 0).only("type", Is::Equal, "form"))
        .await?;
    let low = named.to_lowercase();
    let same = |v: &&Record| v.id == named || v.text("name").to_lowercase() == low;
    let view = forms.iter().find(same).cloned();
    let view = view.ok_or_else(|| Error::not_found("this form"))?;
    match view.yes("closed") {
        true => Err(wrong("view", "this form is closed")),
        false => Ok(view),
    }
}

/// What a form asks, for somebody who may not see anything else of the table.
pub(crate) async fn show_form(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let view = open_form(cx, input).await?;
    let ask = |(at, must, question): &(usize, bool, Value)| {
        let field = &sheet.fields[*at];
        let label = question["label"].as_str().unwrap_or(&field.name);
        let mut out = json!({
            "field": field.id, "type": field.kind.id(), "label": label, "must": must,
        });
        if let Some(help) = question["help"].as_str() {
            out["help"] = help.into();
        }
        if field.kind.chosen() {
            out["options"] = Field::written_options(&field.options);
        }
        for (key, on) in [
            ("many", field.many),
            ("time", field.time),
            ("range", field.range),
        ] {
            if on {
                out[key] = true.into();
            }
        }
        out
    };
    let asks: Vec<Value> = questions(&view, &sheet).iter().map(ask).collect();
    Ok(Outcome::default().reply(json!({
        "name": view.text("name"),
        "intro": view.fields.get("intro"),
        "questions": asks,
    })))
}

/// Somebody filled in a form.
pub(crate) async fn fill_in(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let view = open_form(cx, input).await?;
    let answers = input.there("values").and_then(Value::as_object);
    let answers = answers.ok_or_else(|| wrong("values", "must be named values"))?;
    let questions = questions(&view, &sheet);
    let mut given = vec![Value::Null; questions.len()];
    for (name, value) in answers {
        let at = sheet.find(name)?;
        let n = questions.iter().position(|(q, ..)| *q == at);
        given[n.ok_or_else(|| wrong(name, "is not asked for in this form"))?] = value.clone();
    }
    let empty = |v: &Value| v.is_null() || v == "" || v.as_array().is_some_and(Vec::is_empty);
    for ((at, must, _), value) in questions.iter().zip(&given) {
        if *must && empty(value) {
            let field = &sheet.fields[*at];
            return Err(wrong(&field.id, format!("{} needs an answer", field.name)));
        }
    }
    let mut step = Step::new(cx, sheet);
    let gap = step.gap(None, None).await?;
    let place = step.places(gap, 1).remove(0);
    let id = step.add(None, place).await?;
    for ((at, ..), value) in questions.iter().zip(&given) {
        if !empty(value) {
            step.set(&id, *at, value).await?;
        }
    }
    let row = step.named(&id);
    let line = json!({ "title": row.text("title"), "form": view.text("name") });
    step.line("filled_in", line);
    step.out.reply = json!({ "id": id, "thanks": view.fields.get("thanks") });
    let mut out = step.finish().await?;
    // Rules may want to change more than this. From a form, they cannot.
    out.changes
        .retain(|c| matches!(c, Change::Put(r) if r.kind == "row"));
    Ok(out)
}

/// Actions on rules.
pub(crate) async fn act_on_rule(cx: &Cx, call: &Call) -> Result<Outcome> {
    if let (Some(rule), "remove_rule") = (&call.on, call.action.as_str()) {
        return Ok(Outcome::default().say("removed_rule", rule).remove(rule));
    }
    let mut sheet = Sheet::load(cx).await?;
    let views = cx.all(Query::of("view", 0)).await?;
    let all = cx.all(Query::of("rule", 0)).await?;
    let new = Record::new("rule", cx.new_id()).with("on", true);
    let old = call.on.as_ref();
    let mut rule = old.cloned().unwrap_or(new);
    if old.is_none() && all.len() >= 100 {
        return Err(wrong("name", "there are 100 rules already"));
    }
    let was_on = old.is_some_and(|r| r.yes("on"));
    for (key, value) in &call.input {
        if !["after", "before"].contains(&key.as_str()) {
            rule.fields.insert(key.clone(), value.clone());
        }
    }
    rule.fields.retain(|_, v| !v.is_null());
    check_name(rule.text("name"))?;
    if rule.yes("on")
        && (!was_on || call.input.contains_key("when") || call.input.contains_key("field"))
    {
        // It starts from now, and does not run for dates that have passed.
        rule.fields.insert("since".into(), cx.now.into());
    }
    rule.fields.remove("trouble");
    if rule.text("when") == "date" && !rule.fields.contains_key("zone") {
        // "At nine" is where whoever made it lives.
        rule.fields
            .insert("zone".into(), cx.caller.zone.clone().into());
    }
    rules::meet(cx, &mut sheet, &rule).await?;
    rules::settle(&mut rule, &views, &sheet)?;
    let places = call.input.there("after").or(call.input.there("before"));
    if old.is_none() || places.is_some() {
        let place = place(cx, &all, &call.input, Some(&rule.id))?;
        rule.fields.insert("pos".into(), place.into());
    }
    let next = rules::next_of(cx, sheet, &rule, &views).await?;
    let line = if old.is_none() {
        "added_rule"
    } else {
        "changed_rule"
    };
    let mut out = Outcome::default()
        .reply(json!({ "id": rule.id }))
        .say(line, &rule);
    if let Some(at) = next {
        out = out.wake("dates", at);
    }
    Ok(match old {
        None => out.put(rule),
        Some(old) => {
            let mut patch = Record::new("rule", &rule.id);
            for (key, value) in &rule.fields {
                if old.fields.get(key) != Some(value) {
                    patch.fields.insert(key.clone(), value.clone());
                }
            }
            for key in old.fields.keys().filter(|k| !rule.fields.contains_key(*k)) {
                patch.fields.insert(key.clone(), Value::Null);
            }
            if patch.fields.is_empty() {
                return Ok(Outcome::default().reply(out.reply));
            }
            out.patch(patch)
        }
    })
}
