//! Finding mail by who, when and what kind. For words in the text there is the
//! search over everything, which every kind of node has.

use nbk_driver::*;
use std::collections::BTreeSet;

/// The words of a search, with quotes keeping several together.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => out.push(std::mem::take(&mut word)),
            c => word.push(c),
        }
    }
    out.push(word);
    out.retain(|w| !w.is_empty());
    out
}

fn day(text: &str) -> Result<Time> {
    let day: std::result::Result<jiff::civil::Date, _> = text.parse();
    let at = day.ok().and_then(|d| {
        let at = jiff::tz::TimeZone::UTC.to_timestamp(d.to_datetime(jiff::civil::Time::midnight()));
        at.ok()
    });
    let at = at.map(|at| at.as_millisecond());
    at.ok_or_else(|| Error::bad_input("text", format!("{text:?} is not a day like 2026-12-24")))
}

/// Turns what somebody typed into tests on messages.
async fn tests(cx: &Cx, text: &str) -> Result<Vec<Test>> {
    let has = |field: &str, value: &str| Test::only(field, Is::Has, value);
    let there = |field: &str| Test::only(field, Is::There, ());
    let mut out = Vec::new();
    for word in words(text).into_iter().take(20) {
        let (word, not) = match word.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (rest.to_owned(), true),
            _ => (word, false),
        };
        let test = match word.split_once(':').filter(|(_, v)| !v.is_empty()) {
            Some(("from", v)) => Test::any(vec![has("from", v), has("name", v)]),
            Some(("to", v)) => {
                // A list only finds what is exactly the same, so look at its text.
                Test::any(vec![has("to", v), has("cc", v), has("bcc", v)])
            }
            Some(("subject", v)) => has("subject", v),
            Some(("after", v)) => Test::only("at", Is::AtLeast, day(v)?),
            Some(("before", v)) => Test::only("at", Is::Below, day(v)?),
            Some(("has", "file" | "files" | "attachment")) => there("files"),
            Some(("has", "invite" | "invitation")) => there("invites"),
            Some(("is", "unread")) => there("unread"),
            Some(("is", "read")) => Test::only("unread", Is::Missing, ()),
            Some(("is", "starred")) => there("starred"),
            Some(("is", "answered")) => there("answered"),
            Some(("in" | "label", v)) => {
                let folders = cx.all(Query::of("folder", 0)).await?;
                let same = |f: &&Record| f.id == v || f.text("name").eq_ignore_ascii_case(v);
                let found = folders.iter().find(same);
                let found = found
                    .ok_or_else(|| Error::bad_input("text", format!("there is no folder {v}")))?;
                let field = if found.yes("label") {
                    "labels"
                } else {
                    "folders"
                };
                has(field, &found.id)
            }
            _ => Test::any(
                ["subject", "name", "from", "start"]
                    .iter()
                    .map(|f| has(f, &word))
                    .collect(),
            ),
        };
        out.push(match not {
            true => Test::None { none: vec![test] },
            false => test,
        });
    }
    Ok(out)
}

/// The conversations with a message that fits, the newest first.
pub(crate) async fn find(cx: &Cx, input: &Fields) -> Result<Value> {
    let text = input
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let limit = input.get("limit").and_then(Value::as_u64).unwrap_or(50);
    let limit = usize::try_from(limit).unwrap_or(50).clamp(1, 200);
    let mut query = Query::of("message", 200).down("at");
    query.only = tests(cx, text).await?;
    let mut seen = BTreeSet::new();
    let mut threads = Vec::new();
    while threads.len() < limit {
        let page = cx.records(&query).await?;
        query.after = page.last().map(|last| query.place(last));
        for message in &page {
            let thread = message.text("thread").to_owned();
            if threads.len() < limit && seen.insert(thread.clone()) {
                threads.push(json!({ "thread": thread, "message": message.id }));
            }
        }
        if page.len() < query.limit {
            break;
        }
    }
    Ok(json!({ "found": threads }))
}
