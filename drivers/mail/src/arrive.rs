//! A letter that came in at our own door, for an address of our own.
//!
//! The door has looked at who sent it and says if it does not believe them. From
//! here on it is a message like any other, with the same rules and notices.

use crate::Mail;
use crate::junk;
use crate::message;
use crate::rules;
use crate::send;
use crate::sync::in_inbox;
use crate::thread;
use crate::work::{Set, Work};
use nbk_driver::*;

/// The field of a message that says which address of ours it came to. Only one that
/// came in here has it.
pub(crate) const CAME_TO: &str = "came_to";

/// Puts it in the inbox, or among the junk. The same one can come again, if the
/// other server did not hear that we have it.
pub(crate) async fn run(mail: &Mail, cx: &Cx, told: Value) -> Result<Outcome> {
    let arrival = Arrival::read(told)?;
    let raw = cx.blob(&arrival.blob).await?;
    let read = mail.reader.mail(&raw).await?;
    let read = read.ok_or_else(|| Error::bad_input("file", "this is not a mail"))?;
    let mut work = Work::new(cx);
    let id = message::id_of(&read, raw.len() as u64);
    if let Some(mut old) = work.find("message", &id).await? {
        // Something from here that comes back, such as a letter to a list we are on,
        // or to ourselves. It is one message, in both places.
        if old.yes("mine") && old.text(CAME_TO).is_empty() && !in_inbox(&old) {
            let mut folders: Vec<String> = old
                .texts("folders")
                .into_iter()
                .map(str::to_owned)
                .collect();
            folders.push("inbox".into());
            folders.sort();
            old.set("folders", Some(folders));
            old.set(CAME_TO, Some(arrival.to.as_str()));
            old.flag("unread", true);
            work.stale.insert(old.text("thread").to_owned());
            work.put(old);
            thread::recount(&mut work).await?;
        }
        return Ok(work.take());
    }
    let looks = match &arrival.doubt {
        Some(_) => None,
        None => {
            let known = junk::Known::read(&cx.memo("learn").await?);
            known
                .is_junk(&read)
                .then_some("It looks like what was put here before")
        }
    };
    let doubt = arrival.doubt.as_deref().or(looks);
    let folder = if doubt.is_some() { "spam" } else { "inbox" };
    if doubt.is_some() {
        crate::sort::need(&mut work, "spam").await?;
    }
    let added = send::add(&mut work, &read, &raw, &arrival.blob, folder, cx.now).await?;
    let Some(mut message) = added else {
        return Ok(Outcome::default());
    };
    message.flag("unread", true);
    message.set(CAME_TO, Some(arrival.to.as_str()));
    message.set("doubt", doubt);
    work.put(message);
    rules::arrived(mail, &mut work, &[id]).await?;
    thread::recount(&mut work).await?;
    if work.all(Query::of("identity", 0)).await?.is_empty() {
        // The first one that comes tells us which address we have.
        work.wake("own", cx.now);
    }
    Ok(work.take())
}
