//! Tries an app and says what it shows. The app cannot ask for anything by
//! itself. It ends with a list of what it wants to know, which is looked up as
//! whoever is trying it, and then it is run again from the start with the
//! answers. Once it wants nothing more, it is done.

use nbk_driver::*;
use nbk_formats::apart::Limits;
use nbk_formats::{Apart, Error as Unread, Limit};
use serde::Deserialize;
use std::time::Duration;

/// React, the components in words and the reader of apps, in one script. Made by
/// `pnpm --dir drivers/applet/web kit`.
const KIT: &str = include_str!("kit.js");
/// How often an app may want to know more. Each answer can lead to a question.
const ROUNDS: usize = 8;
/// Questions in one round.
const MOST: usize = 30;
/// The longest app. The kit says the same, in words.
const LARGEST: usize = 1 << 20;
/// The kinds of place an app can use, the same ones as in `plan.ts`.
const USABLE: [&str; 7] = [
    "calendar",
    "channel",
    "file",
    "folder",
    "note",
    "repository",
    "table",
];

/// What an app may ask about. The kit has the same rules, and says them in better
/// words. But the app runs in the same engine as the kit, and can change what the
/// language itself does under it. So what the kit says is only believed the first
/// time, when nothing of the app has run yet.
///
/// Nobody but whoever tries it reads the answers. What this keeps away is a
/// question that itself tells somebody something, such as one for a picture in a
/// mail, which is fetched from whoever sent that.
#[derive(Default)]
struct Allowed {
    /// The places it names, as refs, once they were looked up.
    places: Vec<String>,
}

impl Allowed {
    /// Whether this can be looked up. `first` is before anything of the app ran.
    fn has(&self, op: &str, input: &Value, first: bool) -> bool {
        let at = input["ref"].as_str().unwrap_or_default();
        let place = self.places.iter().any(|place| place == at);
        match op {
            "me" | "avatars" | "describe" => first,
            "query" | "read" | "list" => place,
            "call" => place && input["action"] == "look",
            _ => false,
        }
    }

    fn found(&mut self, op: &str, answer: &Value) {
        let entry = &answer["entry"];
        let kind = entry["kind"].as_str().unwrap_or_default();
        if op == "describe"
            && USABLE.contains(&kind)
            && let Some(at) = entry["ref"].as_str()
        {
            self.places.push(at.to_owned());
        }
    }
}

#[derive(Debug, Deserialize)]
struct Want {
    key: String,
    op: String,
    input: Value,
}

pub(crate) async fn look(cx: &Cx, apart: &Apart, steps: Value) -> Result<Outcome> {
    let steps = match steps {
        Value::Null => json!([]),
        Value::Array(steps) => Value::Array(steps),
        _ => return Err(Error::bad_input("steps", "has to be a list")),
    };
    let text = cx.contents().await?.unwrap_or_default();
    if text.len() > LARGEST {
        return Err(Error::unsupported("an app of more than 1 MB"));
    }
    let text = String::from_utf8(text).map_err(|_| Error::unsupported("an app that is no text"))?;
    let apart = apart.with(Limits {
        time: Duration::from_secs(5),
        memory: 256 << 20,
        ..Limits::default()
    });
    let mut answers = Fields::new();
    let mut allowed = Allowed::default();
    for round in 0..ROUNDS {
        let input = json!({
            "text": text,
            "now": cx.now,
            "ahead": ahead(&cx.caller.zone, cx.now),
            "zone": cx.caller.zone,
            "answers": answers,
            "steps": steps,
        });
        let bytes = [KIT.as_bytes(), input.to_string().as_bytes()].concat();
        let said = match apart.script(bytes, KIT.len()).await {
            Ok(said) => said,
            // It is the app that is wrong, and whoever wrote it should hear so.
            Err(Unread::Damaged { why }) => return Ok(wrong(&why)),
            Err(Unread::TooMuch { limit: Limit::Time }) => {
                return Ok(wrong("It never ends. Something in it runs in a circle."));
            }
            Err(Unread::TooMuch { .. } | Unread::Crashed { .. }) => {
                return Ok(wrong("It takes too much memory."));
            }
            Err(e) => return Err(e.into()),
        };
        let mut said: Fields = serde_json::from_str(&said)
            .map_err(|e| Error::broken(format!("the app gave no answer: {e}")))?;
        let wants = said.remove("wants").unwrap_or_default();
        let wants: Vec<Want> = serde_json::from_value(wants)
            .map_err(|e| Error::broken(format!("the app wants something strange: {e}")))?;
        if wants.is_empty() {
            said.retain(|_, value| !matches!(value, Value::Array(all) if all.is_empty()));
            said.insert("works".into(), (!said.contains_key("wrong")).into());
            return Ok(Outcome::default().reply(said.into_iter().collect()));
        }
        if wants.len() > MOST {
            return Ok(wrong("It asks too much at once."));
        }
        for Want { key, op, input } in wants {
            if !allowed.has(&op, &input, round == 0) {
                return Ok(wrong("It asks for something that no app can have."));
            }
            let answer = match cx.look(&op, input).await {
                Ok(answer) => {
                    allowed.found(&op, &answer);
                    json!({ "ok": answer })
                }
                Err(e) => json!({ "error": e.to_string() }),
            };
            answers.insert(key, answer);
        }
    }
    Ok(wrong(
        "It never stops asking. Something it asks for is different each time, such as a time to the millisecond.",
    ))
}

fn wrong(why: &str) -> Outcome {
    Outcome::default().reply(json!({ "works": false, "wrong": why }))
}

/// How many minutes a zone is before UTC at a moment.
fn ahead(zone: &str, now: Time) -> i32 {
    let at = jiff::Timestamp::from_millisecond(now).unwrap_or_default();
    let zone = jiff::tz::TimeZone::get(zone).unwrap_or(jiff::tz::TimeZone::UTC);
    zone.to_offset(at).seconds() / 60
}
