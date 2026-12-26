//! What happens later: messages, reminders, and polls that end.

use crate::act::me;
use crate::send::{Draft, Sender, excerpt};
use nbk_driver::*;

/// Puts a message aside until its time.
pub async fn later(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let at = input.get("at").and_then(Value::as_i64).unwrap_or(cx.now);
    let mut later = Record::new("later", cx.new_id());
    // Whoever writes it should hear now if it could never be sent.
    let trial = Draft {
        id: Some(later.id.clone()),
        fields: input.clone(),
        ..Draft::default()
    };
    Sender::new(cx).send(trial).await?;
    later.fields = input.clone();
    later = later.with(MARK, cx.caller.mark.as_str());
    if cx.caller.ai {
        later = later.with("ai", true);
    }
    if cx.caller.by_itself {
        later = later.with("by_itself", true);
    }
    if let Some(through) = &cx.caller.through {
        later = later.with("through", through.as_str());
    }
    let reply = json!({ "id": later.id, "at": at });
    Ok(Outcome::default()
        .put(later)
        .wake_me("later", at)
        .reply(reply))
}

/// Records of this type whose time has come, earliest first.
async fn due(cx: &Cx, kind: &str, field: &str) -> Result<Vec<Record>> {
    let due = Query::of(kind, 0).only(field, Is::Below, cx.now + 1);
    cx.all(due.up(field)).await
}

/// When the next one is.
async fn next(cx: &Cx, kind: &str, field: &str) -> Result<Option<Time>> {
    let next = Query::of(kind, 1).only(field, Is::AtLeast, cx.now + 1);
    let next = cx.records(&next.up(field)).await?;
    Ok(next.first().and_then(|r| r.number(field)))
}

/// Whether trying again could not help. After anything else, such as a disk that
/// did not answer, the core runs this again and nothing was lost.
fn for_good(e: &Error) -> bool {
    matches!(
        e,
        Error::BadInput { .. } | Error::NotFound { .. } | Error::NoAccess { .. }
    )
}

/// Sends what one person wanted to send by now, as them.
pub async fn send_due(cx: &Cx) -> Result<Outcome> {
    let mut sender = Sender::new(cx);
    let mut failed = Outcome::default();
    for later in due(cx, "later", "at").await? {
        // Something else on the same avatar wrote it, such as an AI, and sends it by
        // itself. Unless that is out, or it was a person who left the avatar.
        let mark = later.text(MARK);
        let by_them = mark.is_empty() || mark == cx.caller.mark;
        if !by_them && cx.still_in(me(cx)?, mark).await? {
            continue;
        }
        let draft = Draft {
            // The same ID, so it is never sent twice.
            id: Some(later.id.clone()),
            ai: later.yes("ai"),
            by_itself: later.yes("by_itself"),
            through: Some(later.text("through").to_owned()).filter(|t| !t.is_empty()),
            fields: later.fields.clone(),
        };
        let sent = if !by_them {
            Err("Whoever wrote it does not use this avatar any more.".to_owned())
        } else if cx.caller.level < Level::Write {
            Err("You cannot write here any more.".to_owned())
        } else {
            match sender.send(draft).await {
                Err(e) if !for_good(&e) => return Err(e),
                sent => sent.map_err(|e| e.to_string()),
            }
        };
        match sent {
            Ok(_) => sender.out.changes.push(Change::Remove {
                kind: later.kind,
                id: later.id,
            }),
            Err(why) => {
                // It is kept, so nothing somebody wrote is lost.
                let kept = Record::new("later", &later.id)
                    .with("at", Value::Null)
                    .with("why", why);
                let to = To::User(me(cx)?.to_owned());
                failed = failed.tell(to, "not_sent", &kept).patch(kept);
            }
        }
    }
    let mut out = sender.out;
    out.changes.extend(failed.changes);
    out.notices.extend(failed.notices);
    Ok(match next(cx, "later", "at").await? {
        Some(at) => out.wake_me("later", at),
        None => out,
    })
}

/// Saves a message for one person, and reminds them if they want.
pub fn save(cx: &Cx, message: &Record, input: &Fields) -> Outcome {
    let saved = Record::new("saved", &message.id).with("at", cx.now);
    match input.get("remind").and_then(Value::as_i64) {
        Some(at) => {
            let saved = saved.with("remind", at);
            Outcome::default().put(saved).wake_me("remind", at)
        }
        None => Outcome::default().put(saved),
    }
}

/// Reminds one person of what they saved.
pub async fn remind_due(cx: &Cx) -> Result<Outcome> {
    let mut out = Outcome::default();
    for saved in due(cx, "saved", "remind").await? {
        let done = Record::new("saved", &saved.id).with("remind", Value::Null);
        out = out.patch(done);
        let message = cx.find("message", &saved.id).await?;
        let Some(message) = message.filter(|m| !m.fields.contains_key("gone")) else {
            continue;
        };
        let about = Record::new("message", &message.id).with("text", excerpt(&message));
        out = out.tell(To::User(me(cx)?.to_owned()), "reminder", &about);
    }
    Ok(match next(cx, "saved", "remind").await? {
        Some(at) => out.wake_me("remind", at),
        None => out,
    })
}

/// Closes polls whose time is over.
pub async fn close_due(cx: &Cx) -> Result<Outcome> {
    let mut out = Outcome::default();
    for poll in due(cx, "message", "until").await? {
        let closed = Record::new("message", &poll.id)
            .with(
                "closed",
                poll.fields.get("until").cloned().unwrap_or_default(),
            )
            .with("until", Value::Null);
        let about = Record::new("message", &poll.id).with("text", excerpt(&poll));
        out = out
            .say("closed", &Record::new("message", ""))
            .tell(To::User(poll.text("from").to_owned()), "poll_over", &about)
            .patch(closed);
    }
    Ok(match next(cx, "message", "until").await? {
        Some(at) => out.wake("polls", at),
        None => out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_failure_does_not_give_up_on_a_message() {
        let what = || "the disk".to_owned();
        assert!(!for_good(&Error::Unavailable { what: what() }));
        assert!(!for_good(&Error::Conflict { what: what() }));
        assert!(!for_good(&Error::broken("the disk")));
        assert!(for_good(&Error::bad_input("text", "is empty")));
        assert!(for_good(&Error::not_found("message m1")));
    }
}
