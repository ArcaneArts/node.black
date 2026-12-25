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
use nbk_formats::mail::Mail as Letter;
use sha2::{Digest, Sha256};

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
    let looks = match &arrival.doubt {
        Some(_) => None,
        None => {
            let known = junk::Known::read(&cx.memo("learn").await?);
            known
                .is_junk(&read)
                .then_some("It looks like what was put here before")
        }
    };
    let mut id = message::id_of(&read, raw.len() as u64);
    if let Some(old) = work.find("message", &id).await? {
        // Something from here that comes back, such as a letter to a list we are on,
        // or to ourselves. It is one message, in both places. A list may have
        // written something below it.
        let comes_back = old.yes("mine") && arrival.doubt.is_none();
        let says = says(&read, &raw);
        if comes_back || is_same(mail, cx, &old, &says).await? {
            return again(mail, work, old, &arrival, looks).await;
        }
        // Everybody who got a letter knows what its ID is made of. So another one
        // that has the same is one of its own, or a forged one would be all that we
        // ever have of it.
        id = message::id("m", &[&id, &says]);
        if let Some(old) = work.find("message", &id).await? {
            return again(mail, work, old, &arrival, looks).await;
        }
    }
    let doubt = arrival.doubt.as_deref().or(looks);
    let folder = if doubt.is_some() { "spam" } else { "inbox" };
    if doubt.is_some() {
        crate::sort::need(&mut work, "spam").await?;
    }
    let blob = &arrival.blob;
    let added = send::add_as(&mut work, &id, &read, &raw, blob, folder, cx.now).await?;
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

/// Everything a letter says, and nothing that only its way here added to it.
fn says(read: &Letter, raw: &[u8]) -> String {
    let body = raw.windows(4).position(|w| w == b"\r\n\r\n");
    let mut all = Sha256::new();
    all.update(&raw[body.unwrap_or(0)..]);
    let leaves = ["List-Unsubscribe", "List-Unsubscribe-Post"].map(|name| read.header(name));
    let head = Letter {
        headers: vec![],
        ..read.clone()
    };
    all.update(json!([head, leaves]).to_string());
    all.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether we have this very letter. Of some that were fetched from elsewhere only
/// the head is here, and then that decides.
async fn is_same(mail: &Mail, cx: &Cx, old: &Record, new: &str) -> Result<bool> {
    let blob = old.text("raw");
    if blob.is_empty() {
        return Ok(true);
    }
    let raw = cx.blob(blob).await?;
    let read = mail.reader.mail(&raw).await?;
    Ok(read.is_some_and(|read| says(&read, &raw) == new))
}

/// The same letter once more.
async fn again(
    mail: &Mail,
    mut work: Work<'_>,
    mut old: Record,
    arrival: &Arrival,
    looks: Option<&str>,
) -> Result<Outcome> {
    if arrival.doubt.is_some() {
        return Ok(work.take());
    }
    let id = old.id.clone();
    if old.yes("mine") {
        if !old.text(CAME_TO).is_empty() || in_inbox(&old) {
            return Ok(work.take());
        }
        let folders = old.texts("folders").into_iter().chain(["inbox"]);
        let mut folders: Vec<_> = folders.map(str::to_owned).collect();
        folders.sort();
        old.set("folders", Some(folders));
    } else if looks.is_none() && !old.text("doubt").is_empty() && old.texts("folders") == ["spam"] {
        // Somebody passed it on before the one who wrote it brought it here.
        rules::place(&mut old, "inbox");
        old.set("doubt", None::<&str>);
    } else {
        return Ok(work.take());
    }
    old.set(CAME_TO, Some(arrival.to.as_str()));
    old.flag("unread", true);
    work.stale.insert(old.text("thread").to_owned());
    work.put(old);
    rules::arrived(mail, &mut work, &[id]).await?;
    thread::recount(&mut work).await?;
    Ok(work.take())
}
