//! Putting a form together.

use crate::question::{Choice, Question, Type, check_all, choices};
use crate::{ABOUT, about, order};
use nbk_driver::*;

/// The most questions one form can have.
const MOST: usize = 200;
/// The longest text about the form itself, in characters.
const LONGEST: usize = 10_000;

/// Every question in its order, with the record it is in.
async fn records(cx: &Cx) -> Result<Vec<Record>> {
    cx.all(Query::of("question", 0).up("pos")).await
}

/// Every question in its order.
pub(crate) async fn questions(cx: &Cx) -> Result<Vec<Question>> {
    records(cx).await?.iter().map(Question::read).collect()
}

/// A place in the list, by what somebody said comes before or after it. At the end
/// if they said nothing.
fn place(all: &[Record], input: &Fields, id: &str) -> Result<String> {
    let others: Vec<&Record> = all.iter().filter(|one| one.id != id).collect();
    let find = |field: &str| -> Result<Option<usize>> {
        let named = input.get(field).and_then(Value::as_str);
        let Some(named) = named.filter(|named| !named.is_empty()) else {
            return Ok(None);
        };
        let at = others
            .iter()
            .position(|one| one.id == named || one.text("label") == named);
        let missing = || Error::bad_input(field, "is no other question here");
        at.ok_or_else(missing).map(Some)
    };
    let at = match (find("after")?, find("before")?) {
        (Some(after), _) => after + 1,
        (None, Some(before)) => before,
        (None, None) => others.len(),
    };
    let pos = |at: usize| others.get(at).map(|one| one.text("pos"));
    let before = at.checked_sub(1).and_then(pos);
    Ok(order::between(before, pos(at), &order::salt(id)))
}

/// Puts what somebody typed into the fields of a question. Null takes something
/// out.
fn fill(cx: &Cx, fields: &mut Fields, input: &Fields) -> Result<()> {
    for (name, value) in input {
        if ["after", "before"].contains(&name.as_str()) {
            continue;
        }
        let value = match name.as_str() {
            "options" if !value.is_null() => {
                let before = fields.get("options").cloned().unwrap_or(Value::Null);
                let before: Vec<Choice> = serde_json::from_value(before).unwrap_or_default();
                let all = choices(value, &before, || cx.new_id())?;
                serde_json::to_value(all).unwrap_or_default()
            }
            // A text that is empty says nothing.
            // Only a question has to say something, and says so itself.
            "label" => value.clone(),
            _ if value.as_str().is_some_and(|text| text.trim().is_empty()) => Value::Null,
            _ => value.clone(),
        };
        fields.insert(name.clone(), value);
    }
    // What does not go with the type is only in the way.
    let of = fields
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let of = Type::ALL.into_iter().find(|one| one.id() == of);
    if !matches!(of, Some(Type::OneOf | Type::SeveralOf)) && fields.contains_key("options") {
        fields.insert("options".into(), Value::Null);
    }
    if of != Some(Type::Node) && fields.contains_key("kind") {
        fields.insert("kind".into(), Value::Null);
    }
    Ok(())
}

pub(crate) async fn add(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let all = records(cx).await?;
    if all.len() >= MOST {
        let why = format!("there are {MOST} questions already");
        return Err(Error::bad_input("label", why));
    }
    let mut question = Record::new("question", cx.new_id());
    fill(cx, &mut question.fields, input)?;
    question.fields.retain(|_, value| !value.is_null());
    let pos = place(&all, input, &question.id)?;
    question.fields.insert("pos".into(), pos.into());
    Ok(Outcome::default()
        .reply(json!({ "id": question.id }))
        .say("added_question", &question)
        .put(question))
}

pub(crate) async fn change(cx: &Cx, on: &Record, input: &Fields) -> Result<Outcome> {
    let mut now = on.clone();
    fill(cx, &mut now.fields, input)?;
    let mut patch = Record::new("question", &on.id);
    for (name, value) in &now.fields {
        if on.fields.get(name).unwrap_or(&Value::Null) != value {
            patch.fields.insert(name.clone(), value.clone());
        }
    }
    if patch.fields.is_empty() {
        return Ok(Outcome::default());
    }
    Ok(Outcome::default()
        .say("changed_question", &now)
        .patch(patch))
}

pub(crate) async fn move_to(cx: &Cx, on: &Record, input: &Fields) -> Result<Outcome> {
    let pos = place(&records(cx).await?, input, &on.id)?;
    let patch = Record::new("question", &on.id).with("pos", pos);
    Ok(Outcome::default().say("moved_question", on).patch(patch))
}

/// Takes a question out. Whatever depended on it is asked from then on, because
/// nobody could answer it any more.
pub(crate) async fn remove(cx: &Cx, on: &Record) -> Result<Outcome> {
    let mut out = Outcome::default().say("removed_question", on).remove(on);
    for other in records(cx).await?.iter().filter(|one| one.id != on.id) {
        let mut patch = Record::new("question", &other.id);
        for field in ["show", "need"] {
            let when = other.fields.get(field);
            if when.is_some_and(|when| when["question"] == on.id.as_str()) {
                patch.fields.insert(field.into(), Value::Null);
            }
        }
        if !patch.fields.is_empty() {
            out = out.patch(patch);
        }
    }
    Ok(out)
}

pub(crate) async fn form(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let mut now = about(cx).await?;
    let was_closed = now.yes("closed");
    for (name, value) in input {
        now.fields.insert(name.clone(), value.clone());
    }
    now.fields.retain(|_, value| !value.is_null());
    let line = match (was_closed, now.yes("closed")) {
        (false, true) => "closed",
        (true, false) => "opened",
        _ => "changed_form",
    };
    Ok(Outcome::default().say(line, &now).put(now))
}

/// Looks at a form as it will be, whoever changes it.
pub(crate) async fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    let after = |kind: &'static str| {
        let all = edits.iter().filter_map(|edit| edit.after.as_ref());
        all.filter(move |record| record.kind == kind)
    };
    for form in after(ABOUT) {
        for field in ["intro", "thanks", "closed_text"] {
            if form.text(field).chars().count() > LONGEST {
                let why = format!("has more than {LONGEST} characters");
                return Err(Error::bad_input(field, why));
            }
        }
    }
    let changed = |edit: &&Edit| edit.record().is_some_and(|one| one.kind == "question");
    let changed: Vec<_> = edits.iter().filter(changed).collect();
    if changed.is_empty() {
        return Ok(());
    }
    let mut all = records(cx).await?;
    all.retain(|one| {
        changed
            .iter()
            .all(|edit| edit.record().is_none_or(|it| it.id != one.id))
    });
    all.extend(changed.iter().filter_map(|edit| edit.after.clone()));
    if all.len() > MOST {
        return Err(Error::bad_input(
            "label",
            format!("there can be {MOST} questions"),
        ));
    }
    all.sort_by(|a, b| a.text("pos").cmp(b.text("pos")));
    let all: Vec<_> = all.iter().map(Question::read).collect::<Result<_>>()?;
    all.iter().try_for_each(Question::check)?;
    check_all(&all)
}
