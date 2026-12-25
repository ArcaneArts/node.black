//! A calendar that follows another one, at an address. Nobody can change what is
//! in it, because the next look would put it back.

use crate::Files;
use crate::acts::stamp;
use crate::book::Book;
use crate::ics;
use crate::series::difference;
use crate::take::{everything, reread};
use crate::whole::Whole;
use nbk_driver::*;
use nbk_formats::component::Components;
use std::collections::BTreeMap;
use tokio::io::AsyncReadExt;

const HOUR: i64 = 3_600_000;
/// Far more than any calendar, and little enough to hold.
const LARGEST: u64 = 100 << 20;

fn wrong(why: impl Into<String>) -> Error {
    Error::bad_input("address", why)
}

pub async fn subscribe(cx: &Cx, given: &Fields) -> Result<Outcome> {
    let every = given.get("every").and_then(Value::as_f64).unwrap_or(6.0);
    let every = every.clamp(1.0, 24.0 * 7.0) as i64;
    let feed = Record::new("feed", "feed")
        .with("every", every)
        .with("since", cx.now);
    let mut out = Outcome::default();
    // A calendar with things of its own would lose them to the first look.
    if cx.find("feed", "feed").await?.is_none()
        && !cx.records(&Query::of("event", 1)).await?.is_empty()
    {
        return Err(wrong(
            "can only be followed by an empty calendar. Make a new one for it",
        ));
    }
    out.activity.push(Activity::new("follows", Fields::new()));
    Ok(out.put(feed).wake("fetch", cx.now))
}

pub async fn unsubscribe(cx: &Cx) -> Result<Outcome> {
    let feed = cx.record("feed", "feed").await?;
    let mut out = Outcome::default().remove(&feed);
    out.activity.push(Activity::new("stopped", Fields::new()));
    Ok(out)
}

/// Looks at the other calendar, and takes over what is different.
pub async fn fetch(book: &Book<'_>, memo: Value, files: &Files) -> Result<Outcome> {
    let cx = book.cx;
    let Some(feed) = cx.find("feed", "feed").await? else {
        return Ok(Outcome::default());
    };
    let every = feed.number("every").unwrap_or(6).max(1) * HOUR;
    let failed = memo.get("failed").and_then(Value::as_i64).unwrap_or(0);
    match look(book, &memo, files).await {
        Ok((mut out, memo)) => {
            if feed.fields.contains_key("problem") {
                let mut fine = Record::new("feed", "feed");
                fine.fields.insert("problem".into(), Value::Null);
                fine.fields.insert("since".into(), cx.now.into());
                out = out.patch(fine);
                out.activity.push(Activity::new("recovered", Fields::new()));
            }
            out.memo = memo;
            Ok(out.wake("fetch", cx.now + every))
        }
        Err(e) => {
            // Sooner at first, since most trouble is short.
            let wait = (HOUR / 4 * (1 << failed.min(6))).min(every);
            let mut out = Outcome {
                memo: json!({ "failed": failed + 1 }),
                ..Outcome::default()
            };
            let why = match e {
                Error::BadInput { why, .. } => why,
                other => other.to_string(),
            };
            // Said once, and only when it was not just a hiccup.
            if failed >= 2 && feed.text("problem") != why {
                let problem = Record::new("feed", "feed")
                    .with("problem", why)
                    .with("since", cx.now);
                out = out.patch(problem);
                out.activity.push(Activity::new("trouble", Fields::new()));
            }
            Ok(out.wake("fetch", cx.now + wait))
        }
    }
}

async fn look(book: &Book<'_>, memo: &Value, files: &Files) -> Result<(Outcome, Value)> {
    let cx = book.cx;
    let address = cx
        .secret("address")
        .await?
        .ok_or_else(|| wrong("is missing. Follow it again"))?;
    let mut headers = vec![("accept".to_owned(), "text/calendar, */*;q=0.1".to_owned())];
    let seen = |name: &str| memo.get(name).and_then(Value::as_str).map(str::to_owned);
    headers.extend(seen("etag").map(|v| ("if-none-match".to_owned(), v)));
    headers.extend(seen("modified").map(|v| ("if-modified-since".to_owned(), v)));
    let ask = Ask {
        method: "GET".into(),
        path: address,
        query: String::new(),
        headers,
        body: Body::empty(),
    };
    let answer = cx.fetch(ask).await?;
    let mut now = json!({});
    for (name, header) in [("etag", "etag"), ("modified", "last-modified")] {
        if let Some(value) = answer.header(header) {
            now[name] = value.into();
        }
    }
    match answer.status {
        200 => {}
        304 => {
            return Ok((
                Outcome::default(),
                json!({ "etag": seen("etag"), "modified": seen("modified") }),
            ));
        }
        401 | 403 => return Err(wrong("does not let us in any more")),
        404 | 410 => return Err(wrong("has no calendar any more")),
        other => return Err(wrong(format!("answers with an error, {other}"))),
    }
    let mut bytes = Vec::new();
    let read = answer
        .body
        .from
        .take(LARGEST + 1)
        .read_to_end(&mut bytes)
        .await;
    read.map_err(|_| wrong("stopped halfway"))?;
    if bytes.len() as u64 > LARGEST {
        return Err(wrong("has more in it than any calendar"));
    }
    let file = files
        .parse(bytes)
        .await
        .map_err(|_| wrong("has no calendar in it"))?;
    Ok((follow(book, &file).await?, now))
}

/// Makes this calendar the same as a file.
async fn follow(book: &Book<'_>, file: &Components) -> Result<Outcome> {
    let (cx, found) = (book.cx, ics::read(file, book.zones)?);
    let mut here: BTreeMap<String, Whole> = BTreeMap::new();
    for whole in everything(book).await? {
        if let Some(uid) = whole
            .series
            .parts
            .first()
            .and_then(|p| p.fields.get("uid")?.as_str())
        {
            here.insert(uid.to_owned(), whole);
        }
    }
    let (mut out, mut count) = (Outcome::default(), 0);
    for sheet in &found.sheets {
        let (before, mut whole) = match here.remove(&sheet.uid) {
            Some(mut whole) => {
                let before = whole.records();
                let old = reread(book, &whole.sheet(0))?;
                // What is private there says "Busy" here, and stays that way.
                if !sheet.private {
                    whole.absorb(0, &old, sheet, |sheet| reread(book, sheet))?;
                } else if old.series.parts[0].timing != sheet.series.parts[0].timing
                    || old.series.own != sheet.series.own
                {
                    whole = Whole::new(sheet, &whole.series.line.clone(), cx);
                }
                (before, whole)
            }
            None => (Vec::new(), Whole::new(sheet, &cx.new_id(), cx)),
        };
        if difference(&before, &whole.records()).is_empty() {
            continue;
        }
        stamp(&mut whole, &before, cx.now);
        out.changes.extend(difference(&before, &whole.records()));
        count += 1;
    }
    for gone in here.into_values() {
        out.changes.extend(difference(&gone.records(), &[]));
        count += 1;
    }
    if count > 0 {
        let values = Fields::from_iter([("count".into(), count.into())]);
        out.activity.push(Activity::new("fetched", values));
    }
    Ok(out)
}
