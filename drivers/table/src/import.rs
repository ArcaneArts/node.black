//! Rows from somewhere else: a CSV file, or a block that was copied in a
//! spreadsheet. And back out again.

use crate::dates::{self, Habit};
use crate::field::{Field, Type, slug};
use crate::find::Wish;
use crate::look::{find_view, meet_all, shown_text, wish};
use crate::reach::Known;
use crate::step::Step;
use crate::table::{Input, Sheet, check_name};
use crate::value::{is_email, number, web};
use crate::{columns, csv, formula::Work, rows::MOST};
use nbk_driver::*;
use std::collections::BTreeSet;
use std::sync::Arc;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

/// The rows somebody gave, as text or as an uploaded file.
async fn given(cx: &Cx, input: &Fields) -> Result<Vec<Vec<String>>> {
    let text = match (input.str("text"), input.str("file")) {
        (Some(text), _) => text.to_owned(),
        (_, Some(blob)) => csv::decode(&cx.blob(blob).await?),
        _ => return Err(wrong("text", "needs a text or a file")),
    };
    let mark = input.str("delimiter").and_then(|d| d.chars().next());
    let mut rows = csv::read(&text, mark.unwrap_or_else(|| csv::delimiter(&text)));
    rows.retain(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    if rows.is_empty() {
        return Err(wrong("text", "has nothing in it"));
    }
    if rows.len() > MOST + 1 {
        return Err(wrong("text", format!("has more than {MOST} rows")));
    }
    Ok(rows)
}

/// What a column of texts most likely is.
struct Guess {
    kind: Type,
    habit: Habit,
    comma: bool,
    currency: String,
    time: bool,
}

fn guess(name: &str, cells: &[&str], sheet: &Sheet) -> Guess {
    let mut out = Guess {
        kind: Type::Text,
        habit: Habit::default(),
        comma: false,
        currency: String::new(),
        time: false,
    };
    let low = slug(name);
    let called = |words: &[&str]| words.iter().any(|w| low.split('_').any(|part| part == *w));
    if cells.is_empty() {
        return out;
    }
    let every = |fits: &dyn Fn(&str) -> bool| cells.iter().all(|c| fits(c));
    let box_words = ["yes", "no", "true", "false", "x", "✓", "✔", "☑", "☐", "✅"];
    if every(&|c| box_words.contains(&c.to_lowercase().as_str())) {
        out.kind = Type::Checkbox;
        return out;
    }
    if every(&is_email) {
        out.kind = Type::Email;
        return out;
    }
    if every(&|c| {
        web(c).is_some() && (c.contains("://") || c.contains('/') || c.starts_with("www."))
    }) {
        out.kind = Type::Web;
        return out;
    }
    // A date that is only possible one way decides for the whole column.
    for month_first in [false, true] {
        let habit = Habit {
            month_first,
            strict: true,
        };
        let read: Vec<_> = cells
            .iter()
            .map(|c| dates::read(c, &sheet.clock, habit))
            .collect();
        if read.iter().all(Option::is_some) {
            out.kind = Type::Date;
            out.habit = Habit {
                month_first,
                strict: false,
            };
            out.time = read.iter().flatten().any(|t| t.moment.is_some());
            return out;
        }
    }
    let digits = |c: &str| c.bytes().filter(u8::is_ascii_digit).count();
    let phone = |c: &str| {
        let plain = |c: char| c.is_ascii_digit() || " +-()./".contains(c);
        c.chars().all(plain) && digits(c) >= 7
    };
    let marked = |c: &str| c.starts_with('+') || c.starts_with("00") || c.starts_with('(');
    if every(&phone) && (called(&["phone", "tel", "telephone", "mobile", "fax"]) || every(&marked))
    {
        out.kind = Type::Phone;
        return out;
    }
    // Something like 007 is a name for something and not the number 7.
    let code = |c: &str| c.len() > 1 && c.starts_with('0') && digits(c) == c.len();
    if every(&|c| number(c, false).is_some()) && !cells.iter().any(|c| code(c)) {
        out.comma = cells.iter().any(|c| {
            let bare = c.trim_end_matches(|l: char| !l.is_ascii_digit());
            let after = bare.rfind(',').map(|at| bare.len() - at - 1);
            after.is_some_and(|n| n != 3) && !bare[bare.rfind(',').unwrap_or(0)..].contains('.')
        });
        if every(&|c| c.ends_with('%')) {
            out.kind = Type::Percent;
            return out;
        }
        let signs = [
            ("$", "USD"),
            ("€", "EUR"),
            ("£", "GBP"),
            ("¥", "JPY"),
            ("₹", "INR"),
        ];
        let code = |c: &str| {
            let sign = signs
                .iter()
                .find(|(s, _)| c.contains(s))
                .map(|(_, code)| (*code).to_owned());
            sign.or_else(|| {
                let letters: String = c.chars().filter(char::is_ascii_uppercase).collect();
                (letters.len() == 3).then_some(letters)
            })
        };
        let first = cells.iter().find_map(|c| code(c));
        if let Some(currency) = first
            .filter(|_| every(&|c| code(c).is_some() || number(c, false) == Some((0.0, false))))
        {
            out.kind = Type::Money;
            out.currency = currency;
            return out;
        }
        out.kind = Type::Number;
        return out;
    }
    let long = cells
        .iter()
        .any(|c| c.contains('\n') || c.chars().count() > 200);
    if long {
        out.kind = Type::LongText;
        return out;
    }
    let short = every(&|c| c.chars().count() <= 40);
    let distinct = |all: &mut dyn Iterator<Item = &str>| {
        all.map(|c| c.trim().to_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
    };
    let names = distinct(&mut cells.iter().copied());
    if called(&["status", "state", "stage", "phase"]) && short && names <= 20 {
        out.kind = Type::Status;
        return out;
    }
    // Choices come back again and again. Names of things do not.
    if short && names <= 20 && names * 3 <= cells.len() {
        out.kind = Type::OneOf;
        return out;
    }
    let lists = cells.iter().filter(|c| c.contains([',', ';'])).count();
    let parts = || cells.iter().flat_map(|c| c.split([',', ';']));
    let several = distinct(&mut parts());
    if lists > 0
        && parts().all(|p| p.trim().chars().count() <= 30)
        && several <= 40
        && several * 2 <= parts().count()
    {
        out.kind = Type::SeveralOf;
    }
    out
}

const TITLES: &[&str] = &[
    "title",
    "name",
    "task",
    "task_name",
    "summary",
    "subject",
    "item",
    "what",
    "full_name",
];

/// Looks at a file and says what would be made of it. Nothing is changed.
pub(crate) async fn read_csv(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let rows = given(cx, input).await?;
    let (header, rows) = split_header(rows, input);
    let titled = title_column(&header);
    let mut status = sheet.status().is_some();
    let mut out = Vec::new();
    for (n, name) in header.iter().enumerate() {
        let cells: Vec<&str> = rows
            .iter()
            .take(5000)
            .filter_map(|r| r.get(n))
            .map(|c| c.trim())
            .collect();
        let cells: Vec<&str> = cells.into_iter().filter(|c| !c.is_empty()).collect();
        let mut guess = guess(name, &cells, &sheet);
        let known = match titled == Some(n) {
            true => sheet.at("title"),
            false => sheet.find(name).ok().filter(|at| {
                let field = &sheet.fields[*at];
                !field.hidden && field.typed() && field.id != "title"
            }),
        };
        // There is one status at most, and it is only one if it looks like it.
        if guess.kind == Type::Status && std::mem::replace(&mut status, true) {
            guess.kind = Type::OneOf;
        }
        let kind = known.map_or(guess.kind, |at| sheet.fields[at].kind);
        let mut one = json!({
            "name": name,
            "type": kind.id(),
            "examples": cells.iter().take(3).collect::<Vec<_>>(),
            "filled": cells.len(),
        });
        if let Some(at) = known {
            one["field"] = sheet.fields[at].id.clone().into();
        }
        if guess.time {
            one["time"] = true.into();
        }
        if guess.habit.month_first {
            one["month_first"] = true.into();
        }
        if guess.comma {
            one["comma"] = true.into();
        }
        if !guess.currency.is_empty() {
            one["currency"] = guess.currency.into();
        }
        out.push(one);
    }
    let sample: Vec<_> = rows.iter().take(5).collect();
    Ok(Outcome::default().reply(json!({ "columns": out, "rows": rows.len(), "sample": sample })))
}

fn split_header(mut rows: Vec<Vec<String>>, input: &Fields) -> (Vec<String>, Vec<Vec<String>>) {
    let widest = rows.iter().map(Vec::len).max().unwrap_or_default();
    let mut header = match input.there("header").is_some_and(|h| h == false) {
        true => Vec::new(),
        false => rows.remove(0),
    };
    header.resize(widest, String::new());
    let mut seen = BTreeSet::new();
    for (n, name) in header.iter_mut().enumerate() {
        let clean: String = name
            .replace(['{', '}'], "")
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let clean: String = clean.trim().chars().take(200).collect();
        *name = if clean.is_empty() {
            format!("Column {}", n + 1)
        } else {
            clean
        };
        let base = name.clone();
        let mut again = 2;
        while !seen.insert(name.to_lowercase()) {
            *name = format!("{base} {again}");
            again += 1;
        }
    }
    // Empty columns at the end are nothing.
    while header.len() > 1
        && rows
            .iter()
            .all(|r| r.get(header.len() - 1).is_none_or(|c| c.trim().is_empty()))
        && header.last().is_some_and(|h| h.starts_with("Column "))
    {
        header.pop();
    }
    (header, rows)
}

/// The column that says what each row is: by its name, or the first.
fn title_column(header: &[String]) -> Option<usize> {
    let find = |name: &&str| header.iter().position(|h| slug(h) == **name);
    let named = TITLES.iter().find_map(find);
    named.or((!header.is_empty()).then_some(0))
}

/// How one column of a file is brought in.
struct Column {
    at: usize,
    to: usize,
    habit: Habit,
    comma: bool,
}

/// Brings a file in. Without `columns`, the way [`read_csv`] would.
pub(crate) async fn import_csv(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let mut sheet = Sheet::load(cx).await?;
    let (header, rows) = split_header(given(cx, input).await?, input);
    let plan = match input.there("columns") {
        Some(plan) => plan.clone(),
        None => read_csv(cx, input).await?.reply["columns"].take(),
    };
    let plan = plan
        .as_array()
        .ok_or_else(|| wrong("columns", "must be a list"))?;
    let mut all = cx.all(Query::of("field", 0)).await?;
    let mut made: Vec<Record> = Vec::new();
    let mut taken: Vec<Column> = Vec::new();
    for (n, one) in plan.iter().enumerate() {
        if one["skip"] == true || n >= header.len() {
            continue;
        }
        let to = if let Some(id) = one["field"].as_str() {
            let to = sheet.find(id)?;
            if !sheet.fields[to].typed() {
                return Err(wrong(id, "is worked out and cannot be brought in"));
            }
            to
        } else {
            let name = one["name"].as_str().unwrap_or(&header[n]);
            let mut settings = Fields::new();
            for key in ["type", "time", "currency", "range", "options"] {
                if let Some(value) = one.get(key).filter(|v| !v.is_null()) {
                    settings.insert(key.into(), value.clone());
                }
            }
            let kind = settings
                .str("type")
                .and_then(Type::find)
                .unwrap_or(Type::Text);
            if kind.chosen() && !settings.contains_key("options") {
                // They come out of the cells.
                settings.insert("options".into(), json!([]));
            }
            if kind == Type::Person || kind == Type::Relation {
                settings.insert("many".into(), true.into());
            }
            check_name(name)?;
            settings.insert("name".into(), columns::free_name(name, &sheet).into());
            let record = columns::build(cx, &sheet, &all, &settings)?.remove(0);
            sheet.fields.push(Arc::new(Field::read(&record)));
            sheet.settle();
            let to = sheet.find(&record.id)?;
            all.push(record.clone());
            made.push(record);
            to
        };
        if taken.iter().any(|c| c.to == to) {
            return Err(wrong(
                "columns",
                format!("{} is used twice", sheet.fields[to].name),
            ));
        }
        taken.push(Column {
            at: n,
            to,
            habit: Habit {
                month_first: one["month_first"] == true,
                strict: false,
            },
            comma: one["comma"] == true,
        });
    }
    // Adding a column may have moved the others.
    let ids: Vec<String> = taken
        .iter()
        .map(|c| sheet.fields[c.to].id.clone())
        .collect();
    let mut step = Step::new(cx, sheet);
    step.new_choices = true;
    let gap = step.gap(None, None).await?;
    let places = step.places(gap, rows.len());
    let mut refused = Refused::default();
    let mut ids_made = Vec::new();
    for (n, (row, place)) in rows.iter().zip(places).enumerate() {
        let id = step.add(None, place).await?;
        ids_made.push(id.clone());
        for (column, field) in taken.iter().zip(&ids) {
            let cell = row
                .get(column.at)
                .map(|c| csv::unsafe_again(c.trim()))
                .unwrap_or_default();
            if cell.is_empty() {
                continue;
            }
            let at = step.sheet.find(field)?;
            (step.sheet.habit, step.sheet.comma) = (column.habit, column.comma);
            if let Err(why) = step.try_set(&id, at, &cell.into()).await? {
                refused.add(json!({ "row": n + 1, "field": field, "text": cell, "why": why }));
            }
        }
    }
    let count = rows.len();
    // New columns carry the choices that were found on the way.
    for record in &mut made {
        if let Some(found) = step.fields.remove(&record.id) {
            record.fields.extend(found);
        }
    }
    step.line("imported", json!({ "count": count }));
    step.out.reply =
        json!({ "added": count, "refused": refused.some, "refused_count": refused.count });
    if input.yes("with_ids") {
        step.out.reply["rows"] = ids_made.into();
    }
    let mut out = step.finish().await?;
    out.changes.splice(0..0, made.into_iter().map(Change::Put));
    Ok(out)
}

/// Cells that did not fit, with the first ones as examples.
#[derive(Default)]
struct Refused {
    some: Vec<Value>,
    count: usize,
}

impl Refused {
    fn add(&mut self, one: Value) {
        self.count += 1;
        if self.some.len() < 100 {
            self.some.push(one);
        }
    }
}

/// Pastes a block of cells. `rows` and `fields` are what is on the screen from
/// the first cell on, because only the screen knows how it is sorted. Lines
/// that go past the last row become new rows.
pub(crate) async fn paste(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let text = input.str("text").unwrap_or_default();
    let mut block = csv::read(text, '\t');
    let fields = input.list("fields");
    if fields.is_empty() {
        return Err(wrong("fields", "needs the fields to paste into"));
    }
    let to: Vec<usize> = fields
        .iter()
        .map(|f| sheet.find(f))
        .collect::<Result<_>>()?;
    let rows = input.list("rows");
    // One cell pasted into a block fills all of it.
    if let [only] = &block[..]
        && let [cell] = &only[..]
        && input.yes("fill")
    {
        block = vec![vec![cell.clone(); to.len()]; rows.len().max(1)];
    }
    if block.len() > MOST {
        return Err(wrong("text", format!("has more than {MOST} rows")));
    }
    let extra = block.len().saturating_sub(rows.len());
    let mut step = Step::new(cx, sheet);
    step.new_choices = true;
    let gap = step.gap(rows.last().map(String::as_str), None).await?;
    let places = step.places(gap, extra);
    let mut ids = rows;
    ids.truncate(block.len());
    let mut added = Vec::new();
    for place in places {
        let id = step.add(input.str("parent"), place).await?;
        added.push(id.clone());
        ids.push(id);
    }
    let mut refused = Refused::default();
    let mut changed = 0;
    for (id, line) in ids.iter().zip(&block) {
        for (at, cell) in to.iter().zip(line) {
            let cell = csv::unsafe_again(cell);
            match step.try_set(id, *at, &cell.into()).await? {
                Ok(()) => changed += 1,
                Err(why) => {
                    let field = &step.sheet.fields[*at].id;
                    refused.add(json!({ "row": id, "field": field, "text": cell, "why": why }));
                }
            }
        }
    }
    step.line("pasted", json!({ "count": changed }));
    step.out.reply = json!({
        "changed": changed,
        "added": added,
        "refused": refused.some,
        "refused_count": refused.count,
    });
    step.finish().await
}

/// The files a table shows below itself: every view as CSV.
pub(crate) async fn list(cx: &Cx) -> Result<Vec<(String, Option<String>)>> {
    let mut views = cx.all(Query::of("view", 0)).await?;
    views.extend(cx.all(Query::of("my_view", 0)).await?);
    let mut out = vec![("everything.csv".to_owned(), None)];
    for view in views.iter().filter(|v| v.text("type") != "form") {
        let name: String = view
            .text("name")
            .chars()
            .map(|c| if "/\\:".contains(c) { '-' } else { c })
            .collect();
        let name = name.trim_matches(['.', ' ']).to_owned();
        let name = if name.is_empty() {
            "view".to_owned()
        } else {
            name
        };
        let taken = |n: &str| {
            out.iter()
                .any(|(o, _)| o.to_lowercase() == format!("{n}.csv").to_lowercase())
        };
        let name = crate::field::free(&name, taken);
        out.push((format!("{name}.csv"), Some(view.id.clone())));
    }
    out.sort();
    Ok(out)
}

/// A view as CSV, the way people see it.
pub(crate) async fn read(cx: &Cx, path: &str) -> Result<Body> {
    let all = list(cx).await?;
    let found = all.into_iter().find(|(name, _)| name == path);
    let (_, view) = found.ok_or_else(|| Error::not_found(path))?;
    let mut sheet = Sheet::load(cx).await?;
    let mut wanted = match &view {
        Some(id) => {
            let id = find_view(cx, id).await?.id;
            wish(
                cx,
                &mut sheet,
                &Fields::from_iter([("view".to_owned(), id.into())]),
            )
            .await?
            .0
        }
        None => Wish {
            fields: sheet.columns().collect(),
            archived: true,
            ..Wish::default()
        },
    };
    (wanted.grouped, wanted.totals) = (false, Vec::new());
    let mut text = String::from("\u{feff}");
    let names: Vec<String> = wanted
        .fields
        .iter()
        .map(|at| sheet.fields[*at].name.clone())
        .collect();
    csv::write(
        &mut text,
        &names.into_iter().map(csv::safe).collect::<Vec<_>>(),
    );
    let mut after = Value::Null;
    loop {
        let found = wanted.find(cx, &sheet, &after, 1000).await?;
        let mut known = Known::default();
        for row in &found.rows {
            known.rows.insert(row.id.clone(), row.fields.clone());
        }
        let ids: Vec<String> = found.rows.iter().map(|r| r.id.clone()).collect();
        known.reach(cx, &sheet, &ids, &wanted.fields).await?;
        meet_all(cx, &mut sheet, found.rows.iter().map(|r| &r.fields)).await?;
        let work = Work::new(&sheet, &known);
        for row in &found.rows {
            let cell = |at: &usize| {
                let field = &sheet.fields[*at];
                let text = shown_text(&work, row, *at);
                // Numbers and dates start with a minus too, and are harmless.
                let plain =
                    field.kind.numeric() || field.kind == Type::Date || field.kind == Type::Phone;
                if plain { text } else { csv::safe(text) }
            };
            csv::write(
                &mut text,
                &wanted.fields.iter().map(cell).collect::<Vec<_>>(),
            );
        }
        after = found.next;
        if after.is_null() {
            return Ok(Body::of(text));
        }
    }
}
