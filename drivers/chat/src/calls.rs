//! What is left of a call: one line in the conversation, with who was there and
//! for how long. The core runs this once a call is over, and nobody else can. So
//! nobody can make one up.

use crate::DIRECT;
use crate::send::last;
use nbk_driver::*;

/// The runner that hears that a call is over.
pub const RUNNER: &str = "called";

pub async fn over(cx: &Cx, told: Value) -> Result<Outcome> {
    // Started by hand it has heard of nothing.
    let Some(call) = CallOver::read(told) else {
        return Ok(Outcome::default());
    };
    let direct = cx.node.kind == DIRECT;
    // Somebody was in it alone and left. Only between a few people does anybody
    // want to know that they were called.
    if !direct && call.people.len() < 2 {
        return Ok(Outcome::default());
    }
    // The answer got lost, and it runs again.
    if cx.find("message", &call.id).await?.is_some() {
        return Ok(Outcome::default());
    }
    let n = last(cx).await? + 1;
    let message = Record::new("message", &call.id)
        .with("from", call.by.as_str())
        .with("at", cx.now)
        .with("n", n)
        .with("line", n)
        .with("text", "")
        .with(
            "call",
            json!({ "started": call.started, "ended": call.ended, "people": call.people }),
        );
    let mut out = Outcome::default().say("called", &message).put(message);
    if direct {
        let about = cx.find("about", "about").await?;
        let all = about.map_or_else(Vec::new, |about| {
            about
                .texts("people")
                .into_iter()
                .map(str::to_owned)
                .collect()
        });
        let missed = Record::new("message", &call.id).with("from", call.by.as_str());
        for user in all {
            if user != call.by && !call.people.iter().any(|was| was.user == user) {
                out = out.tell(To::User(user), "missed", &missed);
            }
        }
    }
    Ok(out)
}
