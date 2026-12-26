//! What must hold for every change, also for one that a device made by itself.
//!
//! The one that matters most: nobody can say something in somebody else's name,
//! or change what somebody else said. An AI that works as somebody can say things
//! for them, and then everybody sees that it was the AI.
//!
//! Whether the number of a new message is free is not looked at here. Somebody
//! else can be saved between choosing one and this. For an action the core then
//! refuses to save and asks again, and an error from here would reach a person
//! instead. The number that a device brings is looked at in `Sender::follow`.
//!
//! Undo asks here too, first as whoever takes something back and then as nobody.
//! The first time only `NoAccess` stops it. So everything about whose something
//! is answers with that, before anything about what is valid.

use crate::act::{CONTENT, good_emoji, good_vote, is_over, picks, reaction_id, vote_id};
use crate::bring;
use crate::send::{attached_names, good_name, spot};
use crate::text;
use nbk_driver::*;
use std::collections::BTreeSet;

/// Fields nobody can change once a message is there.
const FIXED: &[&str] = &[
    "from", "at", "n", "line", "thread", "spot", "brought", "call",
];
/// Who really wrote it. They change only when an AI puts it in other words.
const SIGNED: &[&str] = &["ai", "through", "by_itself"];
/// Fields that change when others do something with a message.
const SHARED: &[&str] = &[
    "replies",
    "last_n",
    "last_at",
    "people",
    "pinned",
    "pinned_by",
];
/// Fields a new message cannot have yet.
/// Whoever says that there was a call is the core, and never a person.
const LATER: &[&str] = &["closed", "edited", "gone", "gone_by", "call"];
/// Those of them that one from another service does have.
const BROUGHT: &[&str] = &["replies", "last_n", "last_at", "edited"];
/// Fields that change without anything being said.
const SILENT: &[&str] = &["closed", "until", "at", "why"];
/// Fields of a channel that only an Admin changes.
const ADMINS: &[&str] = &["section", "position", "main", "lines", "people"];

/// Who is asking, for rules about who may do what. `None` is a runner that works
/// by itself or somebody who takes a change back, and may do anything.
struct Asking<'a> {
    user: Option<&'a str>,
    admin: bool,
    /// Set if an AI is doing this: the name it has to sign with.
    ai: Option<&'a str>,
    /// Whether that is an automation.
    by_itself: bool,
}

impl Asking<'_> {
    fn is(&self, user: &str) -> bool {
        self.user.is_none_or(|me| me == user)
    }
    /// Whether something says that it is from the AI that is doing this.
    fn signed(&self, record: &Record) -> Result<()> {
        let Some(name) = self.ai else {
            return Ok(());
        };
        if !record.yes("ai") {
            return wrong("ai", "must say that an AI wrote this");
        }
        if record.text("through") != name {
            return wrong("through", "must be the name of this AI");
        }
        if record.yes("by_itself") != self.by_itself {
            return wrong("by_itself", "must say whether an automation wrote this");
        }
        Ok(())
    }
    fn admin(&self) -> Result<()> {
        if self.admin || self.user.is_none() {
            return Ok(());
        }
        let needs = Level::Admin;
        Err(Error::NoAccess { needs })
    }
    /// For what belongs to somebody else. Without Admin it is closed, whichever
    /// way they try. An Admin can take back what others did, and undo does not ask
    /// about that here. In any other way they cannot write as somebody else.
    fn theirs<T>(&self, field: &str, why: &str) -> Result<T> {
        self.admin()?;
        wrong(field, why)
    }
}

fn changed<'a>(old: &'a Record, new: &'a Record) -> BTreeSet<&'a str> {
    let all = old.fields.keys().chain(new.fields.keys());
    all.filter(|f| old.fields.get(*f) != new.fields.get(*f))
        .map(String::as_str)
        .collect()
}

fn wrong<T>(field: &str, why: &str) -> Result<T> {
    Err(Error::bad_input(field, why))
}

pub async fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    let asking = Asking {
        user: cx.caller.user.as_deref(),
        admin: cx.caller.level >= Level::Admin,
        ai: (cx.caller.ai).then(|| cx.caller.through.as_deref().unwrap_or_default()),
        by_itself: cx.caller.by_itself,
    };
    // Several things can be taken back in one step. One that is not valid must
    // not hide another that is closed to them.
    let mut invalid = None;
    for edit in edits {
        match one(cx, edits, &asking, edit).await {
            Err(e @ Error::NoAccess { .. }) => return Err(e),
            Err(e) => {
                invalid.get_or_insert(e);
            }
            Ok(()) => {}
        }
    }
    invalid.map_or(Ok(()), Err)
}

async fn one(cx: &Cx, edits: &[Edit], asking: &Asking<'_>, edit: &Edit) -> Result<()> {
    let kind = edit.record().map_or("", |r| r.kind.as_str());
    match (kind, &edit.before, &edit.after) {
        ("message", before, Some(after)) => {
            match before {
                Some(before) => change(asking, before, after)?,
                None if asking.user.is_some() => new(cx, edits, asking, after).await?,
                None => {}
            }
            valid(after)?;
        }
        // Deleting leaves an empty message, so a thread keeps its place.
        // Taking back that it was sent does remove it.
        ("message", Some(before), None) if asking.user.is_some() => {
            let why = "is deleted by emptying it";
            if !asking.is(before.text("from")) {
                return asking.theirs("message", why);
            }
            return wrong("message", why);
        }
        ("reaction", before, Some(after)) => {
            own(asking, after)?;
            let emoji = after.text("emoji");
            good_emoji(emoji)?;
            let id = reaction_id(after.text("message"), after.text("user"), emoji);
            if after.id != id {
                return wrong("reaction", "has the wrong ID");
            }
            if before.is_none() {
                let message = message(cx, edits, after.text("message")).await?;
                same_number(after, &message)?;
            }
            by_ai(asking, after)?;
        }
        ("vote", _, Some(after)) => {
            own(asking, after)?;
            by_ai(asking, after)?;
            if after.id != vote_id(after.text("message"), after.text("user")) {
                return wrong("vote", "has the wrong ID");
            }
            if asking.user.is_some() {
                let poll = message(cx, edits, after.text("message")).await?;
                same_number(after, &poll)?;
                still_open(cx, asking, &poll)?;
                good_vote(&poll, &picks(&after.fields), cx.now)?;
            }
        }
        ("later", before, Some(after)) => later(asking, before.as_ref(), after)?,
        ("reaction" | "vote", Some(before), None) => {
            if !asking.is(before.text("user")) {
                asking.admin()?;
            }
            if kind == "vote"
                && let Ok(poll) = message(cx, edits, before.text("message")).await
            {
                still_open(cx, asking, &poll)?;
            }
        }
        ("about", _, None) if asking.user.is_some() => {
            return wrong("about", "cannot be removed");
        }
        ("about", before, Some(after)) => {
            if after.id != "about" {
                return wrong("about", "there can only be one");
            }
            // Without one, the channel is being made.
            if let Some(before) = before {
                let changed = changed(before, after);
                if ADMINS.iter().any(|f| changed.contains(f)) {
                    asking.admin()?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// A message, also one that is only added in the same step.
async fn message(cx: &Cx, edits: &[Edit], id: &str) -> Result<Record> {
    let added = edits.iter().filter_map(|edit| edit.after.as_ref());
    let added = added.filter(|record| record.kind == "message");
    match added.into_iter().find(|record| record.id == id) {
        Some(added) => Ok(added.clone()),
        None => cx.record("message", id).await,
    }
}

/// A reaction or a vote is found by the number of its message.
fn same_number(record: &Record, message: &Record) -> Result<()> {
    if record.number("n") == message.number("n") {
        return Ok(());
    }
    wrong("n", "must be the number of the message")
}

fn own(asking: &Asking<'_>, record: &Record) -> Result<()> {
    if asking.is(record.text("user")) {
        return Ok(());
    }
    asking.theirs("user", "must be you")
}

/// What people answered stays once a poll is over, also when somebody takes back
/// that they answered. The actions say it in better words before this.
fn still_open(cx: &Cx, asking: &Asking<'_>, poll: &Record) -> Result<()> {
    if is_over(poll, cx.now) {
        return asking.admin();
    }
    Ok(())
}

/// A reaction or a vote of somebody that an AI made for them.
fn by_ai(asking: &Asking<'_>, record: &Record) -> Result<()> {
    if asking.ai.is_none() || record.yes("ai") {
        return Ok(());
    }
    wrong("ai", "must say that an AI did this")
}

/// A message for later is sent as whoever it belongs to, so the same holds for it
/// as for a message.
fn later(asking: &Asking<'_>, before: Option<&Record>, after: &Record) -> Result<()> {
    let nothing = Record::new("later", &after.id);
    let changed = changed(before.unwrap_or(&nothing), after);
    if before.is_some_and(|before| before.yes("ai")) && !after.yes("ai") {
        return wrong("ai", "cannot change");
    }
    if before.is_some() && changed.iter().all(|f| SILENT.contains(f)) {
        return Ok(());
    }
    asking.signed(after)
}

/// What holds for any message, whoever sees to it.
fn valid(message: &Record) -> Result<()> {
    if text::clean("text", message.text("text"))? != message.text("text") {
        return wrong("text", "has empty lines around it");
    }
    let left = |f: &&str| message.fields.contains_key(*f);
    if message.fields.contains_key("gone")
        && (!message.text("text").is_empty() || CONTENT.iter().any(left))
    {
        return wrong("gone", "leaves nothing of the message");
    }
    let names = attached_names(message);
    if names.len() != message.texts("blobs").len() {
        return wrong("attached", "must name each file");
    }
    for (i, name) in names.iter().enumerate() {
        good_name(name)?;
        if names[..i].contains(name) {
            return wrong("attached", "has a name twice");
        }
    }
    let n = message.number("n").unwrap_or_default();
    if message.fields.contains_key("line") && message.number("line") != Some(n) {
        return wrong("line", "must be the number of the message");
    }
    let files = ["files", "blobs"];
    let files = files.iter().any(|f| message.fields.contains_key(*f));
    if message.number("filed") != files.then_some(n) {
        return wrong("filed", "must be the number of a message with files");
    }
    let place = match message.text("thread") {
        "" if !message.fields.contains_key("line") => {
            return wrong("line", "is needed outside a thread");
        }
        "" => String::new(),
        thread => spot(thread, n),
    };
    if message.text("spot") != place {
        return wrong("spot", "must be the thread and the number");
    }
    Ok(())
}

fn change(asking: &Asking<'_>, before: &Record, after: &Record) -> Result<()> {
    let changed = changed(before, after);
    let (own, gone) = (
        asking.is(before.text("from")),
        after.fields.contains_key("gone"),
    );
    let shared = |f: &&str| SHARED.contains(f);
    if !own && !changed.iter().all(shared) {
        asking.admin()?;
    }
    if let Some(field) = FIXED.iter().find(|f| changed.contains(*f)) {
        return wrong(field, "cannot change");
    }
    let says = |f: &&str| !SHARED.contains(f) && !SILENT.contains(f);
    let reworded = changed.iter().any(|f| says(f) && !SIGNED.contains(f));
    // Who wrote it changes only when an AI puts it in other words. What an AI
    // wrote stays marked, whoever changes it.
    let ai = asking.ai.is_some() && own && reworded && !gone;
    let may_sign = asking.user.is_none() || ai;
    if let Some(field) = SIGNED.iter().find(|f| !may_sign && changed.contains(*f)) {
        return wrong(field, "cannot change");
    }
    if asking.user.is_none() || changed.iter().all(shared) {
        return Ok(());
    }
    if bring::is_brought(before) && !gone && !changed.iter().all(shared) {
        // Not even by whoever brought it, because it has somebody else's name.
        return wrong("message", "is from another service and stays as it was");
    }
    if own {
        // Editing is allowed, and never without a trace.
        if changed.contains("text") && !gone && !changed.contains("edited") {
            return wrong("edited", "must say when");
        }
        // Closing a poll and deleting say nothing for anybody.
        if !gone && reworded {
            asking.signed(after)?;
        }
        return Ok(());
    }
    let closes = changed.iter().all(|f| ["closed", "until"].contains(f));
    let deletes = changed.contains("gone") && after.text("text").is_empty();
    if closes || deletes {
        return Ok(());
    }
    wrong("message", "was written by somebody else")
}

async fn new(cx: &Cx, edits: &[Edit], asking: &Asking<'_>, after: &Record) -> Result<()> {
    if !asking.is(after.text("from")) {
        return asking.theirs("from", "must be you");
    }
    asking.signed(after)?;
    let brought = after.fields.get("brought");
    if let Some(brought) = brought {
        bring::good(brought)?;
        let calls = ["calls", "mentions"].iter();
        if let Some(field) = calls.into_iter().find(|f| after.fields.contains_key(**f)) {
            return wrong(field, "cannot be in a message from another service");
        }
    }
    let mut early = SHARED.iter().chain(LATER);
    let fine = |f: &str| brought.is_some() && BROUGHT.contains(&f);
    if let Some(field) = early.find(|f| after.fields.contains_key(**f) && !fine(f)) {
        return wrong(field, "cannot be there from the start");
    }
    if after.number("at").is_none_or(|at| at > cx.now) {
        return wrong("at", "has not come yet");
    }
    if !after.text("thread").is_empty() {
        let root = message(cx, edits, after.text("thread")).await?;
        if root.fields.contains_key("thread") {
            return wrong("thread", "is in a thread itself");
        }
    }
    Ok(())
}
