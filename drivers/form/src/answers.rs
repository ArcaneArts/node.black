//! Looking at answers: in the tree, as text, as a table and in a search.

use crate::csv;
use crate::edit::questions;
use crate::question::{Question, Type};
use nbk_driver::*;
use std::collections::BTreeMap;

/// All answers, as a table.
const TABLE: &str = "answers.csv";

/// The questions an answer was given to, as they were.
fn asked(answer: &Record) -> Vec<Question> {
    let asked = answer.fields.get("asked").cloned().unwrap_or_default();
    serde_json::from_value(asked).unwrap_or_default()
}

fn value<'a>(answer: &'a Record, question: &str) -> &'a Value {
    let values = answer.fields.get("values");
    values
        .and_then(|all| all.get(question))
        .unwrap_or(&Value::Null)
}

/// A number as short text, and back.
fn short(mut number: i64) -> String {
    let mut out = Vec::new();
    while number > 0 {
        out.push(char::from_digit((number % 36) as u32, 36).unwrap_or('0'));
        number /= 36;
    }
    out.iter().rev().collect()
}

/// What an answer is called below the form: how it begins, and its number, which no
/// other one has.
fn name(answer: &Record) -> String {
    let label = match answer.text("label") {
        "" => "Answer",
        label => label,
    };
    format!("{label} {}", short(answer.number("at").unwrap_or_default()))
}

/// Finds an answer by its name. Only the number counts, so an old name still leads
/// there after whoever sent it has changed how it begins.
async fn named(cx: &Cx, name: &str) -> Result<Record> {
    let missing = || Error::not_found(name);
    let number = name.rsplit(' ').next().unwrap_or_default();
    let fine = !number.is_empty()
        && number
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
    let at = Some(number)
        .filter(|_| fine)
        .and_then(|text| i64::from_str_radix(text, 36).ok());
    let query = Query::of("answer", 1).only("at", Is::Equal, at.ok_or_else(missing)?);
    cx.records(&query).await?.pop().ok_or_else(missing)
}

/// The files that came with an answer, each with a name of its own.
fn files(answer: &Record) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for one in asked(answer).iter().filter(|one| one.of == Type::Files) {
        for file in value(answer, &one.id).as_array().into_iter().flatten() {
            let (Some(blob), Some(name)) = (file["blob"].as_str(), file["name"].as_str()) else {
                continue;
            };
            let taken = |name: &str| out.iter().any(|(had, _)| had.eq_ignore_ascii_case(name));
            let mut free = name.to_owned();
            let mut n = 2;
            while taken(&free) {
                free = format!("{n} {name}");
                n += 1;
            }
            out.push((free, blob.to_owned()));
        }
    }
    out
}

pub(crate) async fn list(
    cx: &Cx,
    at: &str,
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<Thing>> {
    if at.is_empty() {
        let mut query = Query::of("answer", limit).down("at");
        if let Some(after) = after {
            let last = named(cx, after).await?.number("at").unwrap_or_default();
            query = query.only("at", Is::Below, last);
        }
        let one = |answer: &Record| {
            let mut facts = Fields::new();
            facts.insert("answer".into(), answer.id.clone().into());
            let count = files(answer).len();
            if count > 0 {
                facts.insert("files".into(), count.into());
            }
            Thing {
                path: name(answer),
                what: What::Other("answer".into()),
                bytes: None,
                changed: answer.number("changed").or(answer.number("sent")),
                facts,
            }
        };
        return Ok(cx.records(&query).await?.iter().map(one).collect());
    }
    if at.contains('/') {
        return Err(Error::not_found(at));
    }
    let answer = named(cx, at).await?;
    let all = files(&answer)
        .into_iter()
        .map(|(name, blob)| (format!("{at}/{name}"), blob));
    let all: Vec<_> = all.collect();
    let from = match after {
        None => 0,
        Some(after) => all
            .iter()
            .position(|(path, _)| path == after)
            .map_or(all.len(), |at| at + 1),
    };
    let mut out = Vec::new();
    for (path, blob) in all.into_iter().skip(from).take(limit) {
        out.push(Thing {
            path,
            what: What::File,
            bytes: cx.open_blob(&blob).await?.bytes,
            changed: answer.number("sent"),
            facts: Fields::new(),
        });
    }
    Ok(out)
}

pub(crate) async fn read(cx: &Cx, at: &str) -> Result<Body> {
    if [TABLE, "text.csv"].contains(&at) {
        return Ok(Body::of(table(cx).await?));
    }
    if at == "text.md" {
        return Ok(Body::of(form(cx).await?));
    }
    // The text of a record is asked for below its type and ID.
    let id = at
        .strip_prefix("answer/")
        .and_then(|rest| rest.strip_suffix("/text.md"));
    if let Some(id) = id.filter(|id| !id.contains('/')) {
        return Ok(Body::of(page(cx, &cx.record("answer", id).await?).await?));
    }
    let Some((of, file)) = at.split_once('/') else {
        return Ok(Body::of(page(cx, &named(cx, at).await?).await?));
    };
    let answer = named(cx, of).await?;
    if file == "text.md" {
        return Ok(Body::of(page(cx, &answer).await?));
    }
    let found = files(&answer).into_iter().find(|(name, _)| name == file);
    let (_, blob) = found.ok_or_else(|| Error::not_found(at))?;
    cx.open_blob(&blob).await
}

/// A moment, where whoever reads it lives.
fn moment(at: i64, zone: &str) -> String {
    let zone = jiff::tz::TimeZone::get(zone).unwrap_or(jiff::tz::TimeZone::UTC);
    let at = jiff::Timestamp::from_millisecond(at);
    at.map_or_else(
        |_| String::new(),
        |at| {
            at.to_zoned_datetime(zone)
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

/// What somebody answered, in words, and whether they wrote it themselves.
fn words(one: &Question, value: &Value, zone: &str) -> (String, bool) {
    let list = |all: &Value, say: &dyn Fn(&Value) -> String| -> String {
        let all = all.as_array().into_iter().flatten().map(say);
        all.collect::<Vec<_>>().join(", ")
    };
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    match (one.of, value) {
        (_, Value::Null) => (String::new(), false),
        (Type::YesNo, _) => (if *value == true { "Yes" } else { "No" }.into(), false),
        (Type::Time, _) => (
            value
                .as_i64()
                .map_or_else(String::new, |at| moment(at, zone)),
            false,
        ),
        (Type::Number, _) => (value.to_string(), false),
        (Type::OneOf, _) => (one.choice(&text(value)), true),
        (Type::SeveralOf, _) => (list(value, &|it| one.choice(&text(it))), true),
        (Type::Files, _) => (list(value, &|it| text(&it["name"])), true),
        (Type::Date | Type::Node, _) => (text(value), false),
        (Type::Text | Type::LongText, _) => (text(value), true),
    }
}

/// What people with an account are called.
async fn people(cx: &Cx, answers: &[Record]) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for by in answers
        .iter()
        .map(|one| one.text("by"))
        .filter(|by| !by.is_empty())
    {
        if !out.contains_key(by) {
            let person = cx.person(by).await?;
            out.insert(
                by.to_owned(),
                person.map(|one| one.name).unwrap_or_default(),
            );
        }
    }
    Ok(out)
}

/// Every answer, the first one first. A column for each question there is, and then
/// for those that are not asked any more.
async fn table(cx: &Cx) -> Result<String> {
    let answers = cx.all(Query::of("answer", 0).up("at")).await?;
    let mut columns = questions(cx).await?;
    for one in answers.iter().flat_map(asked) {
        if !columns.iter().any(|had| had.id == one.id) {
            columns.push(one);
        }
    }
    let people = people(cx, &answers).await?;
    let zone = &cx.caller.zone;
    let mut head = vec!["Sent".to_owned(), "By".to_owned()];
    head.extend(columns.iter().map(|one| csv::cell(&one.label, true)));
    // So that a spreadsheet reads letters from everywhere the right way.
    let mut out = format!("\u{feff}{}", csv::line(&head));
    for answer in &answers {
        let then = asked(answer);
        let by = people.get(answer.text("by")).map_or("", String::as_str);
        let sent = moment(answer.number("sent").unwrap_or_default(), zone);
        let mut cells = vec![sent, csv::cell(by, true)];
        for column in &columns {
            // With the choices as they were called when it was given.
            let one = then.iter().find(|it| it.id == column.id).unwrap_or(column);
            let (text, said) = words(one, value(answer, &column.id), zone);
            cells.push(csv::cell(&text, said));
        }
        out.push_str(&csv::line(&cells));
    }
    Ok(out)
}

/// Words from anybody as a quote, so that nothing in them looks like a part of the
/// page around them.
fn quote(text: &str) -> String {
    text.lines().map(|line| format!("> {line}\n")).collect()
}

/// One answer to read.
async fn page(cx: &Cx, answer: &Record) -> Result<String> {
    let people = people(cx, std::slice::from_ref(answer)).await?;
    let by = people
        .get(answer.text("by"))
        .map(|name| format!(" by {name}"));
    let zone = &cx.caller.zone;
    let sent = moment(answer.number("sent").unwrap_or_default(), zone);
    let mut out = format!(
        "# {}\n\nSent {sent}{}\n",
        cx.node.name,
        by.unwrap_or_default()
    );
    for one in asked(answer) {
        let (text, _) = words(&one, value(answer, &one.id), zone);
        let text = if text.is_empty() {
            "No answer\n".into()
        } else {
            quote(&text)
        };
        out.push_str(&format!("\n## {}\n\n{text}", one.label.replace('\n', " ")));
    }
    Ok(out)
}

/// What the form asks, to read.
async fn form(cx: &Cx) -> Result<String> {
    let about = crate::about(cx).await?;
    let mut out = format!("# {}\n", cx.node.name);
    if !about.text("intro").is_empty() {
        out.push_str(&format!("\n{}\n", about.text("intro")));
    }
    for one in questions(cx).await? {
        out.push_str(&format!("\n- {}", one.label.replace('\n', " ")));
        if one.must {
            out.push_str(" (has to be answered)");
        }
        for choice in &one.options {
            out.push_str(&format!("\n  - {}", choice.name));
        }
    }
    let count = cx.count(&Query::of("answer", 0)).await?;
    out.push_str(&format!(
        "\n\nAnswers: {count}. All of them are in {TABLE}.\n"
    ));
    Ok(out)
}

pub(crate) async fn scrape(cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
    let Item::Record(record) = item else {
        return Ok(vec![]);
    };
    if record.kind == "question" {
        let choices = record
            .fields
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let mut text = vec![record.text("help").to_owned()];
        text.extend(choices.filter_map(|one| one["name"].as_str().map(str::to_owned)));
        text.retain(|one| !one.is_empty());
        return Ok(vec![Piece {
            title: record.text("label").to_owned(),
            text: text.join("\n"),
            ..Piece::default()
        }]);
    }
    if record.kind != "answer" {
        return Ok(vec![]);
    }
    let mut text = Vec::new();
    for one in asked(record) {
        let (said, _) = words(&one, value(record, &one.id), "UTC");
        if !said.is_empty() {
            text.push(format!("{}\n{said}", one.label));
        }
    }
    let mut facts = Fields::new();
    if !record.text("by").is_empty() {
        facts.insert("from".into(), record.text("by").into());
    }
    if !record.texts("files").is_empty() {
        facts.insert("has".into(), json!(["file"]));
    }
    let title = match record.text("label") {
        "" => format!("Answer to {}", cx.node.name),
        label => label.to_owned(),
    };
    Ok(vec![Piece {
        title,
        text: text.join("\n\n"),
        when: record.number("sent"),
        facts,
        ..Piece::default()
    }])
}
