//! Filling in a form, by somebody who may know nothing else of it.

use crate::edit::questions;
use crate::question::{Question, Type, is_empty};
use crate::{about, is_stranger};
use nbk_driver::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// How long whoever sent an answer may change it.
pub(crate) const OPEN: Time = 60 * 60 * 1000;
/// The longest answers, in characters.
const SHORT: usize = 2_000;
const LONG: usize = 20_000;
/// The most text in one answer, in bytes.
const MOST: usize = 200_000;
/// The most files with one question, and with one answer.
const FILES: usize = 10;
const ALL_FILES: usize = 20;
/// After so many from strangers in an hour, nobody is told about each one.
const NOISE: u64 = 20;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

/// What a form asks. A stranger is not asked to choose something in here, because
/// there is nothing they may see.
fn asks(all: Vec<Question>, stranger: bool) -> Vec<Question> {
    let fits = |one: &Question| !(stranger && one.of == Type::Node);
    let left: Vec<Question> = all.into_iter().filter(fits).collect();
    if !stranger {
        return left;
    }
    // Neither may a condition speak of a question they do not have.
    let known: BTreeSet<String> = left.iter().map(|one| one.id.clone()).collect();
    let there = |one: &Question| {
        let when = one.show.as_ref();
        when.is_none_or(|when| known.contains(&when.question))
    };
    let mut left: Vec<Question> = left.into_iter().filter(there).collect();
    for one in &mut left {
        one.need = one
            .need
            .take()
            .filter(|when| known.contains(&when.question));
    }
    left
}

/// What somebody sees who is about to fill it in.
pub(crate) async fn show(cx: &Cx) -> Result<Outcome> {
    let about = about(cx).await?;
    let mut reply = json!({ "name": cx.node.name });
    if about.yes("closed") {
        reply["closed"] = true.into();
        reply["text"] = about.text("closed_text").into();
        return Ok(Outcome::default().reply(reply));
    }
    reply["closed"] = false.into();
    reply["intro"] = about.text("intro").into();
    let asks = asks(questions(cx).await?, is_stranger(cx));
    reply["questions"] = serde_json::to_value(asks).map_err(|e| Error::broken(e.to_string()))?;
    Ok(Outcome::default().reply(reply))
}

/// A text from anybody, without what nobody can see. Such letters can turn a line
/// around or hide something in it.
fn plain(text: &str) -> String {
    let hides = |c: char| {
        let turns = matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
        turns || (c.is_control() && !matches!(c, '\n' | '\t'))
    };
    let text = text.replace("\r\n", "\n");
    text.chars().filter(|c| !hides(*c)).collect()
}

/// A name for a file that is nothing but a name.
fn file_name(name: &str, number: usize) -> String {
    let name = plain(name).replace(['\n', '\t'], " ");
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.trim().trim_start_matches('.').trim();
    if name.is_empty() {
        return format!("file {number}");
    }
    let count = name.chars().count();
    if count <= 120 {
        return name.to_owned();
    }
    // The ending says what it is, so that stays.
    let ending: String = match name.rsplit_once('.') {
        Some((_, ending)) if ending.chars().count() <= 10 => format!(".{ending}"),
        _ => String::new(),
    };
    let start: String = name.chars().take(120 - ending.chars().count()).collect();
    format!("{}{ending}", start.trim())
}

/// What is known about an answer while it is put together.
struct Filled {
    values: Fields,
    asked: Vec<Question>,
    /// Every blob in it.
    files: Vec<String>,
    nodes: Vec<String>,
}

/// Checks one answer, and writes it the way it is kept.
async fn clean(
    cx: &Cx,
    one: &Question,
    value: &Value,
    held: &[&str],
    out: &mut Filled,
) -> Result<Value> {
    let bad = |why: &str| wrong(&one.label, why);
    let text = |most: usize| {
        let text = value.as_str().ok_or_else(|| bad("has to be a text"))?;
        let text = plain(text);
        match text.chars().count() > most {
            true => Err(wrong(
                &one.label,
                format!("has more than {most} characters"),
            )),
            false => Ok(Value::from(text.trim_end())),
        }
    };
    let choice = |value: &Value| {
        let said = value.as_str().unwrap_or_default();
        let found = one
            .options
            .iter()
            .find(|it| it.id == said || it.name == said);
        found
            .map(|it| it.id.clone())
            .ok_or_else(|| bad("is not one of the choices"))
    };
    Ok(match one.of {
        Type::Text => Value::from(text(SHORT)?.as_str().unwrap_or_default().replace('\n', " ")),
        Type::LongText => text(LONG)?,
        Type::Number => match value.as_f64() {
            Some(number) if number.is_finite() => value.clone(),
            _ => return Err(bad("has to be a number")),
        },
        Type::Date => {
            let day = value
                .as_str()
                .and_then(|day| day.parse::<jiff::civil::Date>().ok());
            let day = day.filter(|day| (1..=9999).contains(&day.year()));
            day.ok_or_else(|| bad("has to be a day, as 2026-12-24"))?
                .to_string()
                .into()
        }
        Type::Time => {
            let at = value
                .as_i64()
                .filter(|at| jiff::Timestamp::from_millisecond(*at).is_ok());
            at.ok_or_else(|| bad("has to be a time, in milliseconds since 1970"))?
                .into()
        }
        Type::YesNo => value
            .as_bool()
            .ok_or_else(|| bad("has to be yes or no"))?
            .into(),
        Type::OneOf => choice(value)?.into(),
        Type::SeveralOf => {
            let all = value.as_array().ok_or_else(|| bad("has to be a list"))?;
            let picked: BTreeSet<_> = all.iter().map(choice).collect::<Result<_>>()?;
            // In the order of the form, however they were ticked.
            let order = one.options.iter().filter(|it| picked.contains(&it.id));
            order.map(|it| Value::from(it.id.clone())).collect()
        }
        Type::Files => {
            let all = value
                .as_array()
                .ok_or_else(|| bad("has to be a list of files"))?;
            if all.len() > FILES {
                return Err(wrong(&one.label, format!("takes at most {FILES} files")));
            }
            let mut files = Vec::new();
            for file in all {
                let blob = file.as_str().or(file["blob"].as_str()).unwrap_or_default();
                if !held.contains(&blob) {
                    return Err(bad("has a file that was not sent along in files"));
                }
                let name = file["name"].as_str().unwrap_or_default();
                files.push(json!({ "blob": blob, "name": file_name(name, out.files.len() + 1) }));
                out.files.push(blob.to_owned());
            }
            files.into()
        }
        Type::Node => {
            let said = value
                .as_str()
                .ok_or_else(|| bad("has to be something in here"))?;
            // As whoever fills it in sees it. What they cannot open is not there.
            let node = cx
                .peek(said)
                .await
                .map_err(|_| bad("is nothing that you can open"))?;
            if !one.kind.is_empty() && node.kind != one.kind {
                return Err(wrong(
                    &one.label,
                    format!("has to be a {}", one.kind.replace('_', " ")),
                ));
            }
            let at = format!("node:{}", node.id);
            out.nodes.push(at.clone());
            at.into()
        }
    })
}

/// Whether an answer says anything, once it is written the way it is kept.
async fn answers(cx: &Cx, all: Vec<Question>, input: &Fields) -> Result<Filled> {
    let given = input.get("values").and_then(Value::as_object);
    let given = given.ok_or_else(|| wrong("values", "has to be named answers"))?;
    let name = |name: &str| all.iter().find(|one| one.id == name || one.label == name);
    if let Some(unknown) = given.keys().find(|key| name(key).is_none()) {
        return Err(wrong(unknown, "is not asked here"));
    }
    let held = input.get("files").and_then(Value::as_array);
    let held: Vec<&str> = held
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if held.len() > ALL_FILES {
        return Err(wrong("files", format!("can be {ALL_FILES} at most")));
    }
    let mut out = Filled {
        values: Fields::new(),
        asked: vec![],
        files: vec![],
        nodes: vec![],
    };
    // In their order, so that a condition always finds the answer it looks at.
    for one in &all {
        if !one.is_asked(&out.values) {
            continue;
        }
        let said = given.get(&one.id).or_else(|| given.get(&one.label));
        let said = said.filter(|value| !is_empty(value));
        let value = match said {
            Some(value) => Some(clean(cx, one, value, &held, &mut out).await?),
            None => None,
        };
        match value.filter(|value| !is_empty(value)) {
            Some(value) => drop(out.values.insert(one.id.clone(), value)),
            None if one.is_needed(&out.values) => return Err(wrong(&one.label, "needs an answer")),
            None => {}
        }
        // What it was only asked for is not needed to read the answer later.
        out.asked.push(Question {
            show: None,
            need: None,
            help: String::new(),
            ..one.clone()
        });
    }
    if out.values.is_empty() {
        return Err(wrong("values", "has no answer in it"));
    }
    if serde_json::to_string(&out.values).map_or(0, |text| text.len()) > MOST {
        return Err(wrong(
            "values",
            format!("has more than {MOST} bytes of text"),
        ));
    }
    if let Some(extra) = held
        .iter()
        .find(|blob| !out.files.iter().any(|file| file == *blob))
    {
        return Err(wrong(
            "files",
            format!("has {extra}, which is in no answer"),
        ));
    }
    Ok(out)
}

/// What an answer is called in a list: how it begins.
fn label(filled: &Filled) -> String {
    let texts = filled
        .asked
        .iter()
        .filter(|one| matches!(one.of, Type::Text | Type::LongText));
    let first = texts
        .filter_map(|one| filled.values.get(&one.id)?.as_str())
        .next();
    let first: String = first
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\') || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<_> = first.split_whitespace().collect();
    let all = words.join(" ");
    match all.chars().count() > 60 {
        true => format!("{}…", all.chars().take(59).collect::<String>().trim_end()),
        false => all,
    }
}

fn hash(key: &str) -> String {
    let hash = Sha256::digest(key.as_bytes());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The answer that whoever is asking sent, as long as it can be changed. A
/// stranger has its key. Somebody with an account does not need one.
async fn own(cx: &Cx, input: &Fields) -> Result<Option<Record>> {
    let text = |name: &str| input.get(name).and_then(Value::as_str).unwrap_or_default();
    let since = cx.now - OPEN;
    let is_open = |one: &Record| one.number("sent").is_some_and(|sent| sent > since);
    match &cx.caller.user {
        Some(me) => {
            let mine = Query::of("answer", 1)
                .only("by", Is::Equal, me.clone())
                .down("at");
            let last = match text("answer") {
                "" => cx.records(&mine).await?.pop(),
                id => cx
                    .find("answer", id)
                    .await?
                    .filter(|one| one.text("by") == me),
            };
            Ok(last.filter(is_open))
        }
        None => {
            let found = cx.find("answer", text("answer")).await?;
            let right =
                |one: &Record| !one.text("key").is_empty() && one.text("key") == hash(text("key"));
            Ok(found.filter(right).filter(is_open))
        }
    }
}

/// What somebody sent a moment ago, to go on with it.
pub(crate) async fn mine(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let Some(answer) = own(cx, input).await? else {
        return Ok(Outcome::default().reply(Value::Null));
    };
    let until = answer.number("sent").unwrap_or_default() + OPEN;
    Ok(Outcome::default().reply(
        json!({ "answer": answer.id, "values": answer.fields.get("values"), "until": until }),
    ))
}

pub(crate) async fn fill_in(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let form = about(cx).await?;
    if form.yes("closed") {
        return Err(wrong("form", "takes no answers any more"));
    }
    let stranger = is_stranger(cx);
    let again = input
        .get("answer")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty());
    let before = match again {
        false => None,
        true => Some(
            own(cx, input)
                .await?
                .ok_or_else(|| wrong("answer", "cannot be changed any more. Send a new one"))?,
        ),
    };
    // Files that are in it already do not have to be sent again.
    let mut input = input.clone();
    if let Some(before) = &before {
        let kept = before
            .texts("files")
            .into_iter()
            .filter(|blob| mentions(&input, blob))
            .map(Value::from);
        let kept: Vec<Value> = kept.collect();
        let files = input.entry("files").or_insert_with(|| json!([]));
        if files.is_null() {
            *files = json!([]);
        }
        if let Some(files) = files.as_array_mut() {
            files.extend(kept);
            let mut seen = BTreeSet::new();
            files.retain(|file| seen.insert(file.to_string()));
        }
    }
    let filled = answers(cx, asks(questions(cx).await?, stranger), &input).await?;
    let label = label(&filled);
    let or_none = |value: Value| if is_empty(&value) { Value::Null } else { value };
    let asked = serde_json::to_value(&filled.asked).map_err(|e| Error::broken(e.to_string()))?;
    let said = Record::new(
        "answer",
        before
            .as_ref()
            .map_or_else(|| cx.new_id(), |one| one.id.clone()),
    )
    .with("label", or_none(label.into()))
    .with("asked", asked)
    .with("values", filled.values)
    .with("files", or_none(filled.files.into()))
    .with("nodes", or_none(filled.nodes.into()));
    let thanks = form.text("thanks").to_owned();
    if let Some(before) = before {
        let until = before.number("sent").unwrap_or_default() + OPEN;
        let reply = json!({ "answer": said.id, "until": until, "thanks": thanks });
        let said = said.with("changed", cx.now);
        return Ok(Outcome::default()
            .say("changed_answer", &said)
            .patch(said)
            .reply(reply));
    }
    // Two in one second get two numbers. They only go up, so one that was deleted
    // and comes back never meets another with its number.
    let last = cx.records(&Query::of("answer", 1).down("at")).await?;
    let last = last
        .first()
        .and_then(|one| one.number("at"))
        .unwrap_or_default();
    let at = (cx.now / 1000).max(last + 1);
    let mut said = said.with("at", at).with("sent", cx.now);
    said.fields.retain(|_, value| !value.is_null());
    let mut reply = json!({ "answer": said.id, "until": cx.now + OPEN, "thanks": thanks });
    match &cx.caller.user {
        Some(me) => said = said.with("by", me.clone()),
        None => {
            let key = format!("{}{}", cx.new_id(), cx.new_id());
            said = said.with("key", hash(&key));
            reply["key"] = key.into();
        }
    }
    let mut out = Outcome::default().say("answered", &said).reply(reply);
    let lately = Query::of("answer", 0)
        .only("at", Is::AtLeast, cx.now / 1000 - 3600)
        .only("by", Is::Missing, Value::Null);
    if !stranger || cx.count(&lately).await? < NOISE {
        out = out.tell(To::Everyone, "answered", &said);
        if let Some(notice) = out.notices.last_mut() {
            notice.values = Fields::new();
            notice
                .values
                .insert("form".into(), cx.node.name.clone().into());
        }
    }
    Ok(out.put(said))
}

/// Whether the answers somebody sent still have a file in them.
fn mentions(input: &Fields, blob: &str) -> bool {
    let values = input.get("values").and_then(Value::as_object);
    let mut files = values
        .into_iter()
        .flat_map(|all| all.values())
        .filter_map(Value::as_array)
        .flatten();
    files.any(|file| file["blob"] == blob || file == blob)
}

/// Whoever may change a form still does not change what somebody said, also not
/// from a device. They can delete it.
pub(crate) fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    // An undo asks as nobody. It only brings back what was there.
    let Some(me) = cx.caller.user.as_deref() else {
        return Ok(());
    };
    // Once it is sealed, whoever only reads the form has no say in it any more, not
    // about their own either.
    let sealed = |one: &Record| one.number("sent").unwrap_or_default() + OPEN < cx.now;
    let may_write = cx.caller.level >= Level::Write;
    for edit in edits {
        if let (Some(before), None) = (&edit.before, &edit.after)
            && before.kind == "answer"
            && sealed(before)
            && !may_write
        {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        let Some(after) = edit.after.as_ref().filter(|one| one.kind == "answer") else {
            continue;
        };
        if after.text("by") != me {
            return Err(wrong(
                "by",
                "is somebody else. What they said stays as it is",
            ));
        }
        let sent = after.number("sent").unwrap_or_default();
        let before = edit.before.as_ref();
        if before.is_some_and(|before| before.number("sent") != Some(sent)) || sent > cx.now + OPEN
        {
            return Err(wrong("sent", "is when it was sent"));
        }
        if before.is_some_and(sealed) {
            return Err(wrong(
                "answer",
                "cannot be changed any more. Send a new one",
            ));
        }
        let size = |field: &str| {
            after
                .fields
                .get(field)
                .map_or(0, |value| value.to_string().len())
        };
        if size("values") > MOST * 2 || size("asked") > MOST * 4 {
            return Err(wrong("values", "is too long"));
        }
        let asked = serde_json::from_value::<Vec<Question>>(
            after.fields.get("asked").cloned().unwrap_or_default(),
        );
        if asked.is_err() || !after.fields.get("values").is_some_and(Value::is_object) {
            return Err(wrong("asked", "does not make sense"));
        }
    }
    Ok(())
}
