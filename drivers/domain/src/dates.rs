//! When a domain runs out, and saying so in time.

use crate::{DOMAIN, put, registry};
use jiff::Timestamp;
use jiff::civil::Date;
use nbk_driver::*;
use serde::{Deserialize, Serialize};

/// How many days before it runs out people hear of it.
const DAYS: [i64; 7] = [60, 30, 14, 7, 3, 1, 0];
/// The same for one that renews by itself. That costs something, and works only
/// if the card is still good.
const RENEWS: [i64; 2] = [30, 7];
const WEEK: Time = 7 * 24 * 60 * 60 * 1000;

/// What was said already, for the next run.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memo {
    /// The day it was about.
    of: String,
    /// How many days there were left.
    said: Option<i64>,
}

/// How many days are left, less than none if it ran out. In UTC, as registries
/// count.
pub(crate) fn days(domain: &Record, now: Time) -> Option<i64> {
    let end: Date = domain.text("runs_out").parse().ok()?;
    let today = Timestamp::from_millisecond(now).ok()?;
    let today = jiff::tz::TimeZone::UTC.to_datetime(today).date();
    let left = today.until((jiff::Unit::Day, end)).ok()?;
    Some(left.get_days().into())
}

/// The price, in the middle of a sentence.
fn cost(domain: &Record) -> String {
    let cost = domain.fields.get("cost").and_then(Value::as_f64);
    match cost {
        None => String::new(),
        Some(cost) => {
            let cost = format!(" for {cost:.2} {}", domain.text("currency"));
            cost.trim_end().to_owned()
        }
    }
}

/// Asks the registry, because somebody wanted that.
pub(crate) async fn ask(cx: &Cx) -> Result<Outcome> {
    let mut domain = cx.record(DOMAIN, DOMAIN).await?;
    let known = registry::ask(cx, domain.text("name")).await?;
    let reply = json!({ "runs_out": known.runs_out, "registrar": known.registrar });
    learn(&mut domain, known, cx.now);
    Ok(Outcome::default()
        .reply(reply)
        .say("registry", &domain)
        .put(domain))
}

fn learn(domain: &mut Record, known: registry::Known, now: Time) {
    put(domain, "runs_out", known.runs_out.map(Value::from));
    if domain.text("registrar").is_empty() {
        put(domain, "registrar", known.registrar.map(Value::from));
    }
    put(domain, "asked", Some(now.into()));
}

/// Looks at the calendar, and once a week at the registry if somebody switched
/// that on.
pub(crate) async fn run(cx: &Cx, memo: Value) -> Result<Outcome> {
    let mut memo: Memo = serde_json::from_value(memo).unwrap_or_default();
    let mut out = Outcome::default();
    let Some(mut domain) = cx.find(DOMAIN, DOMAIN).await? else {
        return Ok(out);
    };
    let asked = domain.number("asked").unwrap_or_default();
    if domain.yes("weekly") && cx.now - asked >= WEEK {
        // If it does not work, it is asked again in a few hours. What is known
        // stays as it is.
        if let Ok(known) = registry::ask(cx, domain.text("name")).await {
            learn(&mut domain, known, cx.now);
            out = out.put(domain.clone());
        }
    }
    let day = domain.text("runs_out").to_owned();
    if memo.of != day {
        memo = Memo {
            of: day,
            said: None,
        };
    }
    if let Some(left) = days(&domain, cx.now) {
        let renews = domain.yes("renews");
        let steps = if renews { &RENEWS[..] } else { &DAYS[..] };
        // The closest one that has come. Only that is said, even if nobody looked
        // for a while.
        let now = steps.iter().filter(|step| left <= **step).min().copied();
        let is_new = |now: i64| memo.said.is_none_or(|said| now < said);
        if let Some(now) = now.filter(|now| is_new(*now)) {
            let about = domain.clone().with("cost", cost(&domain));
            let id = match (renews, left) {
                (true, _) => "renews",
                (false, ..0) => "over",
                (false, _) => "soon",
            };
            // One that renewed itself has another day by now, or nobody typed it in.
            if !(renews && left < 0) {
                out = out.tell(To::Admins, id, &about);
            }
            memo.said = Some(now);
        }
    }
    let wrong = |e: serde_json::Error| Error::broken(e.to_string());
    out.memo = serde_json::to_value(memo).map_err(wrong)?;
    Ok(out)
}
