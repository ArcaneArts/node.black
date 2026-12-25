//! Showing rows to somebody: what a view says, what they asked for on top of
//! that, and everything that is worked out.

use crate::field::{Field, HOWS, SUBTASKS, Type};
use crate::filter::Filter;
use crate::find::{Found, Wish, these};
use crate::formula::{Ready, Rows, Work, ids, needs, row_of, title};
use crate::reach::{Known, PAGE};
use crate::table::{Input, Sheet};
use crate::value::{self, Val};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

/// Reads what somebody wants to see: a saved view, and anything that differs
/// from it.
pub(crate) async fn wish(
    cx: &Cx,
    sheet: &mut Sheet,
    input: &Fields,
) -> Result<(Wish, Option<Record>)> {
    let view = match input.str("view") {
        Some(id) => Some(find_view(cx, id).await?),
        None => None,
    };
    let of_view = |key: &str| view.as_ref().and_then(|v| v.fields.there(key));
    let mut out = Wish::default();
    // A view must open whatever happened to its columns. What was asked for
    // right now must make sense.
    let mut parts = Vec::new();
    for (filter, lenient) in [(of_view("filter"), true), (input.there("filter"), false)] {
        if let Some(filter) = filter {
            let mut names = Vec::new();
            Filter::names(filter, sheet, &mut names);
            sheet.people.meet(cx, &names).await?;
            parts.push(Filter::read(filter, sheet, lenient)?);
        }
    }
    out.filter = (!parts.is_empty()).then_some(Filter::All(parts));
    let own = input.there("sort").is_some();
    if let Some(sort) = input.there("sort").or(of_view("sort")) {
        out.sort = read_sort(sort, sheet, !own)?;
    }
    let own = input.there("group").is_some();
    let group = input
        .str("group")
        .or(of_view("group").and_then(Value::as_str));
    if let Some(group) = group.filter(|g| !g.is_empty()) {
        match sheet.find(group) {
            Ok(at) => {
                let down = view.as_ref().is_some_and(|v| v.yes("group_down")) && !own;
                out.sort.retain(|(other, _)| *other != at);
                out.sort.insert(0, (at, down));
                out.grouped = true;
            }
            Err(why) if own => return Err(why),
            Err(_) => {}
        }
    }
    out.fields = match input.there("fields") {
        Some(_) => {
            let named = input.list("fields");
            named.iter().map(|f| sheet.find(f)).collect::<Result<_>>()?
        }
        None => shown(sheet, of_view("columns")),
    };
    let own = input.there("totals").is_some();
    if let Some(totals) = input
        .there("totals")
        .or(of_view("totals"))
        .and_then(Value::as_object)
    {
        for (name, how) in totals {
            let how = how.as_str().filter(|how| HOWS.contains(how));
            match (sheet.find(name), how) {
                (Ok(at), Some(how)) => out.totals.push((at, how.to_owned())),
                (Err(why), _) if own => return Err(why),
                (_, None) if own => {
                    let why = format!("can be {}", HOWS.join(", "));
                    return Err(Error::bad_input("totals", why));
                }
                _ => {}
            }
        }
    }
    out.search = input
        .str("search")
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    out.archived = match input.there("archived") {
        Some(value) => *value == true,
        None => view.as_ref().is_some_and(|v| v.yes("archived")),
    };
    out.hide_subtasks = view
        .as_ref()
        .is_some_and(|v| v.text("subtasks") == "hidden");
    // Sorting by people means sorting by what they are called.
    for (at, _) in &out.sort {
        let mut used = vec![*at];
        used.extend(needs(&sheet.ready[*at]));
        for at in used {
            everybody_in(cx, sheet, at).await?;
        }
    }
    Ok((out, view))
}

/// Finds out what everybody in a column of people is called.
async fn everybody_in(cx: &Cx, sheet: &mut Sheet, at: usize) -> Result<()> {
    let field = sheet.fields[at].clone();
    if !field.of_people() {
        return Ok(());
    }
    let mut ids = Vec::new();
    for tally in cx
        .tally(&Query::of("row", 0), Some(field.key()), &[])
        .await?
    {
        ids.extend(value::texts(&tally.value).unwrap_or_default());
    }
    sheet.people.meet(cx, &ids).await
}

/// Finds out what the people in these rows are called.
pub(crate) async fn meet_all<'a>(
    cx: &Cx,
    sheet: &mut Sheet,
    rows: impl Iterator<Item = &'a Fields>,
) -> Result<()> {
    let mut ids = BTreeSet::new();
    let of_people: Vec<_> = sheet
        .fields
        .iter()
        .filter(|f| f.of_people())
        .cloned()
        .collect();
    for row in rows {
        for field in &of_people {
            let found = row.get(field.key()).map(value::texts);
            ids.extend(found.and_then(|f| f.ok()).unwrap_or_default());
        }
    }
    let ids: Vec<String> = ids.into_iter().collect();
    sheet.people.meet(cx, &ids).await
}

/// A view of everyone, or one of your own.
pub(crate) async fn find_view(cx: &Cx, id: &str) -> Result<Record> {
    if let Some(view) = cx.find("view", id).await? {
        return Ok(view);
    }
    if let Some(view) = cx.find("my_view", id).await? {
        return Ok(view);
    }
    for kind in ["view", "my_view"] {
        let all = cx.all(Query::of(kind, 0)).await?;
        let low = id.to_lowercase();
        let named = all
            .into_iter()
            .find(|v| v.text("name").to_lowercase() == low);
        if let Some(view) = named {
            return Ok(view);
        }
    }
    Err(Error::not_found(format!("view {id}")))
}

pub(crate) fn read_sort(value: &Value, sheet: &Sheet, lenient: bool) -> Result<Vec<(usize, bool)>> {
    let wrong = || Error::bad_input("sort", "must be a list of fields");
    let mut out: Vec<(usize, bool)> = Vec::new();
    let all = match value {
        Value::Array(all) => all.clone(),
        one => vec![one.clone()],
    };
    for one in all.iter().take(10) {
        let name = one.as_str().or_else(|| one["field"].as_str());
        let Some(name) = name else {
            return Err(wrong());
        };
        match sheet.find(name) {
            Ok(at) if out.iter().all(|(o, _)| *o != at) => out.push((at, one["down"] == true)),
            Err(why) if !lenient => return Err(why),
            _ => {}
        }
    }
    Ok(out)
}

/// The columns a view shows, in its own order. One that was added since comes
/// at the end.
fn shown(sheet: &Sheet, columns: Option<&Value>) -> Vec<usize> {
    let listed = columns.and_then(Value::as_array);
    let Some(listed) = listed else {
        return sheet.columns().collect();
    };
    let mut out = Vec::new();
    let mut known = BTreeSet::new();
    for one in listed {
        let id = one["field"].as_str().unwrap_or_default();
        known.insert(id);
        if one["hidden"] != true {
            out.extend(sheet.at(id));
        }
    }
    let new = sheet
        .columns()
        .filter(|at| !known.contains(sheet.fields[*at].id.as_str()));
    out.extend(new);
    out
}

/// The `look` action.
pub(crate) async fn look(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let mut sheet = Sheet::load(cx).await?;
    let (wish, view) = wish(cx, &mut sheet, input).await?;
    if input.yes("order") {
        return in_order(cx, &sheet, &wish, view.as_ref()).await;
    }
    let limit = input.get("limit").and_then(Value::as_u64).unwrap_or(100);
    let limit = limit.clamp(1, PAGE as u64) as usize;
    let mut after = input.get("after").cloned().unwrap_or_default();
    let found = match input.there("rows") {
        Some(_) => {
            let ids = input.list("rows");
            let ids: Vec<&str> = ids.iter().take(PAGE).map(String::as_str).collect();
            // Only what is in them. How many there are is another question.
            after = true.into();
            Found {
                rows: these(cx, &ids).await?,
                ..Found::default()
            }
        }
        None => wish.find(cx, &sheet, &after, limit).await?,
    };

    let mut known = Known::default();
    for row in &found.rows {
        known.rows.insert(row.id.clone(), row.fields.clone());
    }
    let ids: Vec<String> = found.rows.iter().map(|r| r.id.clone()).collect();
    known.reach(cx, &sheet, &ids, &wish.fields).await?;
    meet_all(cx, &mut sheet, found.rows.iter().map(|r| &r.fields)).await?;
    let work = Work::new(&sheet, &known);
    let as_text = input.yes("as_text");
    let subtasks = subtasks(cx, &ids).await?;

    let (mut titles, mut people) = (Fields::new(), Fields::new());
    let mut rows = Vec::new();
    for row in &found.rows {
        let mut values = Fields::new();
        for at in &wish.fields {
            let field = &sheet.fields[*at];
            if field.kind == Type::Relation {
                titles.extend(names(&known, field, &row.id, &row.fields));
            } else if field.of_people() {
                let ids = row.fields.get(field.key()).map(value::texts);
                for id in ids.and_then(|ids| ids.ok()).unwrap_or_default() {
                    let name = sheet.people.name(&id).to_owned();
                    people.insert(id, name.into());
                }
            }
            let value = match as_text {
                true => shown_text(&work, row, *at).into(),
                false => work.value(&row.id, &row.fields, *at).json(),
            };
            if !value.is_null() && value != "" {
                values.insert(field.id.clone(), value);
            }
            for key in [field.end(), field.about(), field.old()] {
                if let Some(more) = row.fields.there(&key).filter(|_| !as_text) {
                    values.insert(key, more.clone());
                }
            }
        }
        let mut out = json!({ "id": row.id, "values": values });
        for key in ["parent", "done", "archived"] {
            if let Some(value) = row.fields.there(key) {
                out[key] = value.clone();
            }
        }
        if let Some((all, done)) = subtasks.get(&row.id) {
            out["subtasks"] = json!({ "count": all, "done": done });
        }
        rows.push(out);
    }
    let mut reply = json!({ "rows": rows, "next": found.next });
    if after.is_null() {
        whole(&mut reply, &sheet, &wish, &found, view.as_ref());
    }
    for (key, names) in [("titles", titles), ("people", people)] {
        if !names.is_empty() {
            reply[key] = names.into();
        }
    }
    Ok(Outcome::default().reply(reply))
}

/// What an answer says about all of the rows, and not only those on the page.
fn whole(reply: &mut Value, sheet: &Sheet, wish: &Wish, found: &Found, view: Option<&Record>) {
    let sums = |values: &[Val]| -> Value {
        let named = wish.totals.iter().zip(values);
        let named = named.map(|((at, _), v)| (sheet.fields[*at].id.clone(), v.json()));
        Value::Object(named.collect())
    };
    reply["count"] = found.count.into();
    reply["fields"] = wish.fields.iter().map(|at| about(sheet, *at)).collect();
    if !wish.totals.is_empty() {
        reply["totals"] = sums(&found.totals);
    }
    if wish.grouped {
        let group = |(value, count, totals): &(Val, u64, Vec<Val>)| {
            let name = value.shown(&sheet.clock);
            json!({ "value": value.json(), "name": name, "count": count, "totals": sums(totals) })
        };
        reply["groups"] = found.groups.iter().map(group).collect();
    }
    if let Some(view) = view {
        reply["view"] =
            json!({ "id": view.id, "name": view.text("name"), "type": view.text("type") });
    }
}

/// Only the order: the ID of every row, with subtasks below their task if the
/// view shows them there. A grid asks for this once, and then for the rows that
/// are in sight.
async fn in_order(cx: &Cx, sheet: &Sheet, wish: &Wish, view: Option<&Record>) -> Result<Outcome> {
    let (found, placed) = wish.order(cx, sheet).await?;
    let nested = view.is_none_or(|v| v.text("subtasks") != "flat");
    let here: BTreeSet<&str> = placed.iter().map(|one| one.id.as_str()).collect();
    let mut order: Vec<&str> = Vec::new();
    let mut under: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut each = vec![0_u64; found.groups.len()];
    for one in &placed {
        // One whose task is not in this list stands by itself.
        let parent = one.parent.as_deref().filter(|p| nested && here.contains(p));
        match parent {
            Some(parent) => under.entry(parent).or_default().push(&one.id),
            None => {
                order.push(&one.id);
                if let Some(count) = each.get_mut(one.group) {
                    *count += 1;
                }
            }
        }
    }
    let mut reply = json!({ "order": order, "under": under });
    whole(&mut reply, sheet, wish, &found, view);
    // How many of the rows in `order` are in each group, one after the other.
    if let Some(groups) = reply.get_mut("groups").and_then(Value::as_array_mut) {
        for (group, rows) in groups.iter_mut().zip(each) {
            group["rows"] = rows.into();
        }
    }
    Ok(Outcome::default().reply(reply))
}

/// What the rows are called that a relation leads to. Null for one that is gone
/// or cannot be opened.
fn names(known: &Known, field: &Field, id: &str, row: &Fields) -> Vec<(String, Value)> {
    let refs = match field.mirror() {
        true => known.leading_here(&field.id, id),
        false => ids(field, row),
    };
    let named = |one: &str| {
        let found = match field.inside() {
            true => known.rows.get(one),
            false => known
                .far(&field.to)
                .and_then(|far| far.rows.get(row_of(one))),
        };
        found.map_or(Value::Null, |row| title(row).into())
    };
    refs.into_iter()
        .map(|one| (one.to_owned(), named(one)))
        .collect()
}

/// How many subtasks these rows have, and how many of them are done.
async fn subtasks(cx: &Cx, ids: &[String]) -> Result<BTreeMap<String, (u64, u64)>> {
    let mut out = BTreeMap::new();
    // One question for each row, because that is a look into an index. All of
    // them in one question would test every row of the table against each.
    for id in ids {
        let below = Query::of("row", 0)
            .only("parent", Is::Equal, id.as_str())
            .only("archived", Is::Not, true);
        let (mut all, mut done) = (0, 0);
        for tally in cx.tally(&below, Some("done"), &[]).await? {
            all += tally.count;
            if tally.value == true {
                done += tally.count;
            }
        }
        if all > 0 {
            out.insert(id.clone(), (all, done));
        }
    }
    Ok(out)
}

/// A cell as people read it.
pub(crate) fn shown_text(work: &Work, row: &Record, at: usize) -> String {
    let field = &work.sheet.fields[at];
    let clock = &work.sheet.clock;
    let shape = |kind: Type| Field {
        id: "shown".into(),
        kind,
        ..Field::clone(field)
    };
    if field.kind == Type::Relation {
        return work.titles(&row.id, &row.fields, at).join(", ");
    }
    if !field.kind.worked_out() {
        return value::text(field, &row.fields, clock, &work.sheet.people);
    }
    let value = work.value(&row.id, &row.fields, at);
    match &value {
        // A result that is a number looks the way its settings say.
        Val::Num(n) => {
            let share = field.kind == Type::Rollup && field.how == "done";
            let kind = Type::find(&field.show).filter(|t| t.numeric());
            let kind = kind.unwrap_or(if share { Type::Percent } else { Type::Number });
            let row = [("shown".to_owned(), value::plain(*n))]
                .into_iter()
                .collect();
            value::text(&shape(kind), &row, clock, &work.sheet.people)
        }
        other => other.shown(clock),
    }
}

/// What somebody has to know about a column to show it or to change a cell.
fn about(sheet: &Sheet, at: usize) -> Value {
    let field = &sheet.fields[at];
    let mut out = json!({ "id": field.id, "name": field.name, "type": field.kind.id() });
    if field.kind.chosen() {
        out["options"] = Field::written_options(&field.options);
    }
    if field.kind.worked_out() {
        out["gives"] = sheet.gives[at].id().into();
    }
    if let Ready::Wrong(why) = &sheet.ready[at] {
        out["error"] = why.clone().into();
    }
    if field.kind == Type::Rollup && field.over == SUBTASKS {
        out["over"] = SUBTASKS.into();
    }
    out
}

/// Adds what is worked out to rows on their way out. What cannot be worked out
/// is left out. `look` says why.
pub(crate) async fn show(cx: &Cx, mut records: Vec<Record>) -> Result<Vec<Record>> {
    if records.iter().all(|r| r.kind != "row") {
        return Ok(records);
    }
    let mut sheet = Sheet::load(cx).await?;
    let worked_out = |at: &usize| sheet.fields[*at].kind.worked_out() || sheet.fields[*at].mirror();
    let fields: Vec<usize> = sheet.columns().filter(worked_out).collect();
    if fields.is_empty() {
        return Ok(records);
    }
    let mut known = Known::default();
    for row in records.iter().filter(|r| r.kind == "row") {
        known.rows.insert(row.id.clone(), row.fields.clone());
    }
    let ids: Vec<String> = known.rows.keys().cloned().collect();
    known.reach(cx, &sheet, &ids, &fields).await?;
    meet_all(cx, &mut sheet, records.iter().map(|r| &r.fields)).await?;
    let work = Work::new(&sheet, &known);
    for row in records.iter_mut().filter(|r| r.kind == "row") {
        for at in &fields {
            let value = work.value(&row.id, &row.fields, *at);
            if !matches!(value, Val::Bad(_) | Val::Empty) {
                row.fields
                    .insert(sheet.fields[*at].id.clone(), value.json());
            }
        }
    }
    Ok(records)
}
