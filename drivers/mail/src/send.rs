//! Mail on its way out.
//!
//! A message waits in the outbox until its time comes, so that it can be
//! stopped. Then the runner first saves that it is sending, and only after that
//! talks to the server. So if anything breaks in between, the next run finds a
//! message that says "sending", and knows that nobody knows. It is never sent
//! again by itself.

use crate::Mail;
use crate::address;
use crate::compose::{Attached, Letter, Quote, without_bcc};
use crate::message;
use crate::net::smtp::{Sent, Smtp};
use crate::net::{Heard, Trouble};
use crate::own;
use crate::rules::person;
use crate::sync::{self, ACCOUNT, account};
use crate::thread;
use crate::work::{Set, Work};
use nbk_driver::*;
use nbk_formats::mail::Person;
use std::collections::BTreeSet;
use std::time::Instant;

/// How long mail from an AI waits, so that somebody can stop it.
const AI_WAITS: i64 = 60_000;
/// How long there is to undo sending, unless somebody chose otherwise.
const UNDO: i64 = 10;
/// Most servers refuse more than 25 MB, and Base64 makes it a third larger.
const LARGEST: usize = 25 << 20;
const MANY: usize = 500;
/// After this many tries, over two days, it did not work.
const TRIES: i64 = 30;

/// Everything about a message that is not in its fields.
#[derive(Default)]
pub(crate) struct Extra {
    /// Not before this.
    pub at: Option<Time>,
    /// A calendar file and what it is for.
    pub invite: Option<(String, Vec<u8>)>,
    /// The rule that sends it.
    pub rule: Option<Record>,
}

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

fn time_of(at: Time) -> Time {
    at / 1000 * 1000
}

/// Reads the addresses in a field, each once.
fn addresses(it: &Record, field: &str, seen: &mut BTreeSet<String>) -> Result<Vec<Person>> {
    let mut out = Vec::new();
    for text in it.texts(field) {
        let person = address::read(text);
        if person.address.is_empty() && person.name.is_none() {
            continue;
        }
        if let Some(why) = address::wrong(&person.address) {
            return Err(wrong(field, format!("{text:?} {why}")));
        }
        if seen.insert(person.address.to_lowercase()) {
            out.push(person);
        }
    }
    Ok(out)
}

/// The sender: one of the addresses of this inbox, and never another.
async fn sender(work: &mut Work<'_>, account: Option<&Record>, from: &str) -> Result<Person> {
    let ours = own::addresses(work.cx).await?;
    let identities = work.all(Query::of("identity", 0)).await?;
    let choices = match work.cx.caller.user.is_some() {
        true => work.find("choices", "me").await?,
        false => None,
    };
    let chosen = choices.as_ref().map(|c| c.text("from")).unwrap_or_default();
    let mut wanted = address::plain(if from.is_empty() { chosen } else { from });
    if wanted.is_empty() {
        let first = identities.iter().find(|i| i.yes("first"));
        let first = first.or(account).map(|i| i.text("address").to_lowercase());
        let plain = || ours.iter().find(|one| !one.starts_with('*')).cloned();
        wanted = first.or_else(plain).unwrap_or_default();
    }
    let is_ours = own::may_send(work.cx, &ours, &wanted).await?;
    let known = identities
        .iter()
        .find(|i| i.text("address").to_lowercase() == wanted);
    let of_account = account.filter(|a| a.text("address").to_lowercase() == wanted);
    let (address, name) = match (known, of_account) {
        // One that a domain gave and took away again, or of an account that is gone.
        (Some(it), None) if !is_ours && (account.is_none() || it.yes(own::OWN)) => {
            return Err(wrong("from", "is not an address of this inbox any more"));
        }
        (Some(identity), _) => (identity.text("address"), identity.text("name")),
        (None, Some(account)) => (account.text("address"), account.text("name")),
        (None, None) if is_ours => (wanted.as_str(), ""),
        (None, None) if wanted.is_empty() => {
            return Err(wrong("from", "this inbox has no address yet"));
        }
        (None, None) => return Err(wrong("from", "is not an address of this inbox")),
    };
    let own_name = choices.as_ref().map(|c| c.text("name")).unwrap_or_default();
    let name = if own_name.is_empty() { name } else { own_name };
    Ok(Person {
        name: (!name.is_empty()).then(|| name.to_owned()),
        address: address.to_owned(),
    })
}

/// Checks a message, writes it, and puts it in the outbox.
pub(crate) async fn queue(
    mail: &Mail,
    work: &mut Work<'_>,
    it: &Record,
    extra: Extra,
) -> Result<Record> {
    let cx = work.cx;
    let account = account(cx).await?;
    let mut seen = BTreeSet::new();
    let to = addresses(it, "to", &mut seen)?;
    let cc = addresses(it, "cc", &mut seen)?;
    let bcc = addresses(it, "bcc", &mut seen)?;
    if seen.is_empty() {
        return Err(wrong("to", "needs at least one address"));
    }
    if seen.len() > MANY {
        return Err(wrong("to", format!("has more than {MANY} addresses")));
    }
    let from = sender(work, account.as_ref(), it.text("from")).await?;

    // What it answers.
    let answers = match it.text("answers") {
        "" => None,
        id => work.find("message", id).await?,
    };
    let forward = it.text("how") == "forward";
    let mut refs = Vec::new();
    let mut quote = None;
    let mut files = Vec::new();
    if let Some(old) = &answers {
        if !forward {
            refs.extend(old.texts("refs").into_iter().map(str::to_owned));
        }
        refs.extend(Some(old.text("mid").to_owned()).filter(|m| !m.is_empty() && !forward));
        if it.yes("quote") && !old.text("raw").is_empty() {
            let raw = cx.blob(old.text("raw")).await?;
            if let Some(read) = mail.reader.mail(&raw).await? {
                quote = Some(quoted(old, &read.text, forward));
                if forward {
                    for file in read.attachments() {
                        files.push(Attached {
                            name: message::file_name(file),
                            bytes: mail.reader.part(&raw, file.index).await?,
                        });
                    }
                }
            }
        }
    }
    let names = it.texts("names");
    for (i, blob) in it.texts("files").into_iter().enumerate() {
        let name = names.get(i).copied().filter(|n| !n.trim().is_empty());
        files.push(Attached {
            name: nbk_formats::safe_name(name.unwrap_or("file")).unwrap_or_else(|| "file".into()),
            bytes: cx.blob(blob).await?,
        });
    }
    if files.iter().map(|f| f.bytes.len()).sum::<usize>() > LARGEST {
        return Err(wrong(
            "files",
            "are larger than 25 MB together, which mail servers refuse. Share a link instead.",
        ));
    }

    let ai = cx.caller.ai || extra.rule.as_ref().is_some_and(|r| r.yes("ai"));
    let undo = match cx.caller.user.is_some() {
        true => {
            let choices = work.find("choices", "me").await?;
            let chosen = choices.and_then(|c| c.number("undo"));
            chosen.unwrap_or(UNDO).clamp(0, 120) * 1000
        }
        false => 0,
    };
    let soonest = cx.now + if ai { undo.max(AI_WAITS) } else { undo };
    let at = extra.at.unwrap_or(soonest).max(soonest);

    let id = cx.new_id();
    let domain = from.address.rsplit('@').next().unwrap_or_default();
    // Our own IDs say how many messages there are, so others get a hash.
    let mid = message::id("", &[&cx.node.id, &id, &cx.now.to_string()]);
    let letter = Letter {
        from: from.clone(),
        to,
        cc,
        bcc,
        subject: it.text("subject").to_owned(),
        // The time it goes out, as far as we know now.
        at: time_of(at),
        mid: format!("{mid}@{domain}"),
        refs,
        text: it.text("text").to_owned(),
        plain: it.yes("plain"),
        quote,
        files,
        invite: extra.invite,
        automatic: extra.rule.is_some(),
    };
    let raw = cx.put_blob("messages", letter.write()).await?;

    let mut out = Record::new("outgoing", id);
    let keep = [
        "subject", "text", "plain", "files", "names", "answers", "how", "quote",
    ];
    for field in keep {
        out.set(field, it.fields.get(field).cloned());
    }
    for (field, all) in [("to", &letter.to), ("cc", &letter.cc), ("bcc", &letter.bcc)] {
        let all: Vec<_> = all.iter().map(address::write).collect();
        out.set(field, (!all.is_empty()).then_some(all));
    }
    out.set("from", Some(address::write(&from)));
    // Two machines would answer each other for good. So somebody has to look at what
    // nobody wrote, and send it.
    let held = cx.caller.by_itself;
    out.set("state", Some(if held { "stopped" } else { "waiting" }));
    out.set("at", Some(at));
    out.set("who", cx.caller.user.clone());
    out.set("through", cx.caller.through.clone());
    out.flag("ai", ai);
    out.set("rule", extra.rule.as_ref().map(rule_name));
    out.set("mid", Some(letter.mid));
    out.set("thread", answers.as_ref().map(|a| a.text("thread")));
    out.set("raw", Some(raw.id));
    work.put(out.clone());

    let mut about = shown(&out);
    if !held {
        work.wake("send", at);
    }
    if ai {
        let by = match (&cx.caller.through, &extra.rule) {
            (_, Some(rule)) => rule_name(rule),
            (Some(through), None) => through.clone(),
            (None, None) if !cx.caller.name.is_empty() => cx.caller.name.clone(),
            (None, None) => "An AI".into(),
        };
        about.set("by", Some(by));
        // A notice says the same to everybody, so it cannot name an hour.
        let notice = match at - cx.now <= AI_WAITS {
            _ if held => "held",
            true => "ai",
            false => "ai_later",
        };
        work.tell(To::Everyone, notice, &about);
    }
    Ok(out)
}

fn rule_name(rule: &Record) -> String {
    match rule.text("name") {
        "" => "A rule".into(),
        name => name.to_owned(),
    }
}

/// An outgoing message as a sentence can use it.
pub(crate) fn shown(it: &Record) -> Record {
    let mut out = Record::new(&it.kind, &it.id);
    let subject = it.text("subject").trim();
    let subject = if subject.is_empty() {
        "(no subject)"
    } else {
        subject
    };
    out.set("subject", Some(subject));
    let all = ["to", "cc", "bcc"].iter().flat_map(|f| it.texts(f));
    let all: Vec<_> = all.map(|t| address::short(&address::read(t))).collect();
    out.set(
        "to",
        Some(match all.len() {
            0..=3 => all.join(", "),
            n => format!("{} and {} others", all[..2].join(", "), n - 2),
        }),
    );
    out.set("at", it.number("at"));
    out.set("problem", it.fields.get("problem").cloned());
    out
}

fn quoted(old: &Record, text: &str, forward: bool) -> Quote {
    let name = match old.text("name") {
        "" => old.text("from"),
        name => name,
    };
    // In Markdown these would mean something.
    let plain = |text: &str| text.replace(['*', '_', '`', '<', '>', '[', ']'], " ");
    let intro = match forward {
        false => format!("{} wrote:", plain(name)),
        true => format!(
            "Forwarded message from {} ({}): {}",
            plain(name),
            plain(old.text("from")),
            plain(old.text("subject"))
        ),
    };
    Quote {
        intro,
        text: text.to_owned(),
    }
}

/// The signature that goes under something new: your own, or else the one of the
/// address.
pub(crate) async fn signature(work: &mut Work<'_>, from: &str) -> Result<String> {
    let mine = match work.cx.caller.user.is_some() {
        true => work.find("choices", "me").await?,
        false => None,
    };
    if let Some(mine) = mine.filter(|c| !c.text("signature").is_empty()) {
        return Ok(mine.text("signature").to_owned());
    }
    let all = work.all(Query::of("identity", 0)).await?;
    let same = |i: &&Record| i.text("address").eq_ignore_ascii_case(from);
    let found = all.iter().find(same);
    let found = found.or_else(|| all.iter().find(|i| i.yes("first")));
    Ok(found
        .map(|i| i.text("signature").to_owned())
        .unwrap_or_default())
}

/// A rule passes a message on. Not one that was passed on by a rule itself, or
/// two of them would send mail in circles forever.
pub(crate) async fn pass_on(
    mail: &Mail,
    work: &mut Work<'_>,
    rule: &Record,
    message: &Record,
    to: &str,
) -> Result<()> {
    let raw = message.text("raw");
    if raw.is_empty() {
        return Ok(());
    }
    let read = mail.reader.mail(&work.cx.blob(raw).await?).await?;
    let circles = read.is_none_or(|m| {
        let auto = m.header("Auto-Submitted").unwrap_or("no");
        m.header("X-Node-Black").is_some() || !auto.trim().eq_ignore_ascii_case("no")
    });
    if circles {
        return Ok(());
    }
    let it = Record::new("draft", "")
        .with("to", json!([to]))
        .with("subject", format!("Fwd: {}", message.text("subject")))
        .with("answers", message.id.as_str())
        .with("how", "forward")
        .with("quote", true);
    let extra = Extra {
        rule: Some(rule.clone()),
        ..Extra::default()
    };
    match queue(mail, work, &it, extra).await {
        Ok(_) => Ok(()),
        // Too large, say. The message itself still has to arrive.
        Err(Error::BadInput { .. }) => Ok(()),
        Err(other) => Err(other),
    }
}

/// Sends what is due: from our own addresses straight to whoever it is for, and
/// everything else through the account.
pub(crate) async fn run(mail: &Mail, cx: &Cx, memo: Value) -> Result<Outcome> {
    let of = |state: &str| Query::of("outgoing", 0).only("state", Is::Equal, state);
    let mut daily = own::Daily::read(&memo, cx.now);
    let done = |mut out: Outcome, daily: &own::Daily| {
        out.memo = daily.write();
        Ok(out)
    };
    let ours = own::addresses(cx).await?;
    // A run that takes too long is cut off, wherever it is. So the rest waits for the
    // next one.
    let until = Instant::now() + mail.shift;
    let mut others = Vec::new();
    for state in ["sending", "sent", "waiting"] {
        for it in cx.all(of(state)).await? {
            let from = address::read(it.text("from")).address;
            // One that was begun stays on the way it began.
            let begun = it.number("since").is_some();
            match begun || own::may_send(cx, &ours, &from).await? {
                false => others.push(it),
                true => match state {
                    "sent" => file(mail, cx, it).await?,
                    "sending" if it.texts("trying").is_empty() => {
                        own::finish(mail, cx, it).await?;
                    }
                    "sending" => own::in_doubt(cx, it).await?,
                    _ if it.number("at").unwrap_or_default() > cx.now => {}
                    _ if Instant::now() > until => {}
                    _ => own::deliver(mail, cx, it, &mut daily).await?,
                },
            }
        }
    }
    let Some(account) = account(cx).await? else {
        return done(next(cx, &ours).await?, &daily);
    };
    let of = |state: &str| -> Vec<Record> {
        let these = others.iter().filter(|it| it.text("state") == state);
        these.cloned().collect()
    };
    for it in of("sending") {
        // The last run was cut off in the middle of this one.
        let filed = in_sent(mail, cx, &account, it.text("mid")).await;
        let mut work = Work::new(cx);
        work.find("outgoing", &it.id).await?;
        match filed {
            Ok(true) => went_out(mail, &mut work, it).await?,
            _ => unknown(&mut work, it),
        }
        thread::recount(&mut work).await?;
        cx.save(work.take()).await?;
    }
    for it in of("sent") {
        // It went out, and only putting it among the others was cut off.
        file(mail, cx, it).await?;
    }

    let mut waiting = of("waiting");
    waiting.sort_by_key(|it| (it.number("at"), it.id.clone()));
    let due = |it: &Record| it.number("at").unwrap_or_default() <= cx.now;
    let mut smtp = None;
    for it in waiting.iter().filter(|it| due(it)) {
        if smtp.is_none() {
            smtp = match connect(mail, cx, &account).await {
                Ok(it) => Some(it),
                Err(Trouble::Ours(e)) => return Err(e),
                // Nothing was tried, so nothing is lost by waiting.
                Err(trouble) => return done(postpone(cx, &waiting, &trouble).await?, &daily),
            };
        }
        let Some(server) = &mut smtp else {
            break;
        };
        // Somebody may have stopped it while the one before was on its way.
        let now = cx.find("outgoing", &it.id).await?;
        let Some(mut it) = now.filter(|now| now.text("state") == "waiting") else {
            continue;
        };
        let raw = cx.blob(it.text("raw")).await?;
        let mut work = Work::new(cx);
        work.find("outgoing", &it.id).await?;
        it.set("state", Some("sending"));
        it.set("problem", None::<&str>);
        work.put(it.clone());
        // From here on it counts as sent until we know better.
        match cx.save(work.take()).await {
            Ok(()) => {}
            Err(Error::NotFound { .. } | Error::Conflict { .. }) => continue,
            Err(other) => return Err(other),
        }

        let from = address::read(it.text("from")).address;
        let all = ["to", "cc", "bcc"].iter().flat_map(|f| it.texts(f));
        let to: Vec<_> = all.map(|t| address::read(t).address).collect();
        let sent = server.send(&from, &to, &without_bcc(&raw)).await;
        if sent != Sent::Yes {
            // Whatever state the connection is in, start over with the next.
            smtp = None;
        }
        work.find("outgoing", &it.id).await?;
        match sent {
            Sent::Yes => {
                // This first, by itself. Nothing that goes wrong after it may
                // put it in doubt.
                it.set("state", Some("sent"));
                work.put(it.clone());
                cx.save(work.take()).await?;
                file(mail, cx, it).await?;
                continue;
            }
            Sent::Unknown => match in_sent(mail, cx, &account, it.text("mid")).await {
                Ok(true) => went_out(mail, &mut work, it).await?,
                _ => unknown(&mut work, it),
            },
            Sent::Later(why) => {
                let tries = it.number("tries").unwrap_or_default() + 1;
                it.set("tries", Some(tries));
                it.set("problem", Some(why));
                if tries > TRIES {
                    failed(&mut work, it);
                } else {
                    it.set("state", Some("waiting"));
                    it.set("at", Some(cx.now + pause(tries)));
                    work.put(it);
                }
            }
            Sent::Never(why) => {
                it.set("problem", Some(why));
                failed(&mut work, it);
            }
        }
        thread::recount(&mut work).await?;
        cx.save(work.take()).await?;
    }
    done(next(cx, &ours).await?, &daily)
}

async fn file(mail: &Mail, cx: &Cx, it: Record) -> Result<()> {
    let mut work = Work::new(cx);
    work.find("outgoing", &it.id).await?;
    went_out(mail, &mut work, it).await?;
    thread::recount(&mut work).await?;
    cx.save(work.take()).await
}

/// One minute, then two, four and so on up to three hours.
pub(crate) fn pause(tries: i64) -> i64 {
    (60_000_i64 << tries.clamp(1, 9).saturating_sub(1)).min(3 * 60 * 60_000)
}

/// Wakes this again for the next one that waits, if there is a way for it.
async fn next(cx: &Cx, ours: &BTreeSet<String>) -> Result<Outcome> {
    let waiting = Query::of("outgoing", 0).only("state", Is::Equal, "waiting");
    let has_account = account(cx).await?.is_some();
    let mut next: Option<Time> = None;
    for it in cx.all(waiting).await? {
        let from = address::read(it.text("from")).address;
        if has_account || own::may_send(cx, ours, &from).await? {
            let at = it.number("at");
            next = next.map_or(at, |next| at.map(|at| at.min(next)));
        }
    }
    Ok(match next {
        Some(at) => Outcome::default().wake("send", at.max(cx.now)),
        None => Outcome::default(),
    })
}

async fn connect(mail: &Mail, cx: &Cx, account: &Record) -> Heard<Smtp> {
    let password = cx.secret("password").await?;
    let password = password.ok_or_else(|| Trouble::SignIn(String::new()))?;
    let to = sync::server(account, "smtp");
    Smtp::open(cx, &to, account.text("user"), &password, mail.limits).await
}

async fn postpone(cx: &Cx, waiting: &[Record], trouble: &Trouble) -> Result<Outcome> {
    let mut work = Work::new(cx);
    let mut tries = 0;
    for it in waiting {
        if it.number("at").unwrap_or_default() > cx.now {
            continue;
        }
        let Some(mut it) = work.find("outgoing", &it.id).await? else {
            continue;
        };
        tries = it.number("tries").unwrap_or_default() + 1;
        it.set("tries", Some(tries));
        it.set("problem", Some(trouble.words()));
        if tries > TRIES {
            failed(&mut work, it);
        } else {
            it.set("at", Some(cx.now + pause(tries)));
            work.put(it);
        }
    }
    Ok(work.take().wake("send", cx.now + pause(tries.max(1))))
}

/// Whether the server has a message among the ones that were sent.
async fn in_sent(mail: &Mail, cx: &Cx, account: &Record, mid: &str) -> Heard<bool> {
    let Some(folder) = cx.find("folder", "sent").await? else {
        return Ok(false);
    };
    let mut imap = sync::connect(mail, cx, account).await?;
    imap.select(folder.text("path"), false).await?;
    let found = imap.by_message_id(mid).await?;
    imap.close().await;
    Ok(!found.is_empty())
}

fn failed(work: &mut Work<'_>, mut it: Record) {
    it.set("state", Some("failed"));
    let mut about = shown(&it);
    if about.text("problem").is_empty() {
        about.set("problem", Some("The server did not say why."));
    }
    work.tell(who(&it), "failed", &about);
    work.put(it);
}

fn unknown(work: &mut Work<'_>, mut it: Record) {
    it.set("state", Some("unknown"));
    let why = "The connection broke off before the server said whether it took this.";
    it.set("problem", Some(why));
    work.tell(who(&it), "unknown", &shown(&it));
    work.put(it);
}

pub(crate) fn who(it: &Record) -> To {
    match it.text("who") {
        "" => To::Everyone,
        user => To::User(user.to_owned()),
    }
}

/// Turns something from the outbox into a message like any other, among the
/// ones that were sent. The sync puts it on the server.
pub(crate) async fn went_out(mail: &Mail, work: &mut Work<'_>, it: Record) -> Result<()> {
    let cx = work.cx;
    let raw = cx.blob(it.text("raw")).await?;
    let read = mail.reader.mail(&raw).await?;
    let read = read.ok_or_else(|| Error::broken("wrote a message that cannot be read"))?;
    let message = add(work, &read, &raw, it.text("raw"), "sent", cx.now).await?;
    if let Some(mut message) = message {
        message.flag("mine", true);
        work.put(message);
    }
    if let Some(mut old) = work.find("message", it.text("answers")).await? {
        match it.text("how") {
            "forward" => old.flag("forwarded", true),
            _ => old.flag("answered", true),
        }
        if it.text("how") != "forward" {
            // Nobody answers junk.
            crate::junk::note(work, &old, false);
        }
        work.stale.insert(old.text("thread").to_owned());
        work.put(old);
    }
    if it.text("rule").is_empty() {
        for text in ["to", "cc", "bcc"].iter().flat_map(|f| it.texts(f)) {
            let one = address::read(text);
            let id = person(&one.address);
            let old = work.find("person", &id).await?;
            let mut known = old.unwrap_or_else(|| {
                Record::new("person", id).with("email", one.address.to_lowercase())
            });
            if let Some(name) = one.name {
                known.set("name", Some(name));
            }
            known.set(
                "written",
                Some(known.number("written").unwrap_or_default() + 1),
            );
            known.set("last", Some(cx.now));
            work.put(known);
        }
    }
    work.remove("outgoing", &it.id);
    work.wake("sync", cx.now);
    Ok(())
}

/// Adds a message that is not on the server yet. Without a server it only stays
/// here. `None` if we have it already.
pub(crate) async fn add(
    work: &mut Work<'_>,
    read: &nbk_formats::mail::Mail,
    raw: &[u8],
    blob: &str,
    folder: &str,
    at: Time,
) -> Result<Option<Record>> {
    let id = message::id_of(read, raw.len() as u64);
    add_as(work, &id, read, raw, blob, folder, at).await
}

/// The same with an ID of its own, for one that only looks like another.
pub(crate) async fn add_as(
    work: &mut Work<'_>,
    id: &str,
    read: &nbk_formats::mail::Mail,
    raw: &[u8],
    blob: &str,
    folder: &str,
    at: Time,
) -> Result<Option<Record>> {
    let got = crate::net::imap::Got {
        at: Some(at),
        size: raw.len() as u64,
        ..Default::default()
    };
    let mut message = message::from_head(read, &got, work.cx.now);
    message.id = id.to_owned();
    if work.find("message", &message.id).await?.is_some() {
        return Ok(None);
    }
    message::fill(&mut message, read);
    message.set("raw", Some(blob));
    message.set("folders", Some(json!([folder])));
    let account = work.find(ACCOUNT, ACCOUNT).await?;
    message.flag("upload", account.is_some());
    let thread = thread::find(work, &message, None).await?;
    message.set("thread", Some(thread));
    work.put(message.clone());
    Ok(Some(message))
}
