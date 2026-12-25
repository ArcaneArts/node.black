//! Keeping the inbox here and the account on the server in line.
//!
//! For each message we remember what the server last said about it. What is
//! different here is ours to pass on, and what is different there is news. So
//! it makes no difference whether somebody used an action, took it back, or
//! changed something on a plane.
//!
//! One runner does all of it over one connection, in small steps. Each step is
//! saved together with how far it got, so it goes on from there after a crash.

mod folders;
mod news;
mod older;
mod push;

pub(crate) use news::in_inbox;

use crate::Mail;
use crate::message::{self, Folders};
use crate::net::imap::{Imap, SignIn, Status};
use crate::net::{Heard, Trouble};
use crate::thread;
use crate::work::{Set, Work};
use nbk_driver::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// What one run leaves for the next: what the server said, and how far we got.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memo {
    /// Everything here up to this revision was passed on.
    rev: i64,
    folder_rev: i64,
    /// When we last asked which folders there are.
    listed: Time,
    /// Some servers put every folder below the inbox.
    prefix: String,
    between: String,
    folders: BTreeMap<String, Base>,
    /// Messages that were nowhere on the server when we last looked. They may
    /// be on their way from one folder to another.
    lost: BTreeSet<String>,
    /// Folders to remove from the server, once nothing is in them any more.
    drops: BTreeSet<String>,
    /// Messages that still have to be put on the server.
    uploads: BTreeSet<String>,
    /// How often in a row it did not work.
    fails: u32,
    /// How often in a row we asked for what the server owes us.
    asked: u32,
}

/// A folder as the server last described it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Base {
    path: String,
    /// It is only a label, or one that stands for a folder, and is never opened.
    label: bool,
    /// The numbers of messages only mean something together with this.
    validity: u32,
    /// The first number we have not seen.
    next: u32,
    said: Option<Said>,
    /// Older messages below this number are still to come.
    low: Option<u32>,
    /// How far to look at once.
    step: u32,
    /// Numberings from before, still to be forgotten.
    old: Vec<u32>,
    /// Messages that the server lists and did not give us so far, and whether
    /// they are new.
    owed: BTreeMap<u32, bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Said {
    count: u64,
    next: u32,
    modseq: Option<u64>,
}

impl From<&Status> for Said {
    fn from(s: &Status) -> Self {
        Self {
            count: s.count,
            next: s.next,
            modseq: s.modseq,
        }
    }
}

/// How often in a row something may go wrong before people hear of it.
const PATIENT: u32 = 5;

/// How many messages share one page of numbers. A new message rewrites one page,
/// and history keeps what it was, so it should be small.
const PAGE: u32 = 128;

struct Sync<'a> {
    mail: &'a Mail,
    cx: &'a Cx,
    work: Work<'a>,
    imap: Imap,
    memo: Memo,
    saved: Memo,
    folders: Folders,
    /// Our own addresses.
    mine: BTreeSet<String>,
    /// Messages that just arrived, for rules and notices.
    fresh: Vec<String>,
    /// Something the server would not do.
    refused: Option<String>,
    until: Instant,
}

/// The account of this inbox.
pub(crate) const ACCOUNT: &str = "account";

pub(crate) async fn account(cx: &Cx) -> Result<Option<Record>> {
    let found = cx.find(ACCOUNT, ACCOUNT).await?;
    Ok(found.filter(|a| a.text("state") != "away"))
}

pub(crate) fn server(account: &Record, which: &str) -> Server {
    let tls = match account.text(&format!("{which}_tls")) {
        "later" => Tls::Later,
        "never" => Tls::Never,
        _ => Tls::Always,
    };
    let port = account.number(&format!("{which}_port")).unwrap_or_default();
    Server {
        host: account.text(&format!("{which}_host")).into(),
        port: u16::try_from(port).unwrap_or_default(),
        tls,
    }
}

pub(crate) async fn connect(mail: &Mail, cx: &Cx, account: &Record) -> Heard<Imap> {
    let password = cx.secret("password").await?;
    let password = password.ok_or_else(|| Trouble::SignIn(String::new()))?;
    let who = SignIn {
        user: account.text("user"),
        password: &password,
    };
    Imap::open(cx, &server(account, "imap"), &who, mail.limits).await
}

/// One run: everything that is new on either side, and then older mail until the
/// time is up.
pub(crate) async fn run(mail: &Mail, cx: &Cx, memo: Value) -> Result<Outcome> {
    let mut memo: Memo = serde_json::from_value(memo).unwrap_or_default();
    let Some(mut account) = account(cx).await? else {
        return done(Outcome::default(), &memo);
    };
    // The account can be there a moment before its password. That is no reason to
    // tell anybody that it is wrong.
    if cx.secret("password").await?.is_none() && memo.fails < PATIENT {
        memo.fails += 1;
        return done(Outcome::default().wake("sync", cx.now + 1000), &memo);
    }
    let before = owing(&memo);
    let (trouble, more, gmail) = match Sync::start(mail, cx, &account, memo.clone()).await {
        Ok(mut sync) => {
            let gmail = sync.folders.gmail;
            let more = sync.all().await;
            memo = sync.saved.clone();
            let refused = sync.refused.take().map(Trouble::Refused);
            let trouble = more.as_ref().err().cloned().or(refused);
            if more.is_ok() {
                sync.imap.close().await;
            }
            (trouble, more, gmail)
        }
        Err(trouble) => (Some(trouble.clone()), Err(trouble), false),
    };
    // Somebody else changed the same thing. What was saved is fine, so start
    // over from there.
    if let Err(Trouble::Ours(Error::Conflict { .. })) = more {
        return done(Outcome::default().wake("sync", cx.now), &memo);
    }
    if let Err(Trouble::Ours(e)) = more {
        return Err(e);
    }

    let mut work = Work::new(cx);
    if let Some(now) = work.find(ACCOUNT, ACCOUNT).await? {
        account = now;
    }
    account.flag("gmail", gmail || account.yes("gmail"));
    let mut out;
    match &more {
        Ok(more) => {
            memo.fails = 0;
            let owed = owing(&memo);
            let state = match *more || !owed.is_empty() {
                true => "fetching",
                false => "fine",
            };
            if account.text("state") != state {
                account.set("since", Some(cx.now));
            }
            account.set("state", Some(state));
            let asked = match owed.is_subset(&before) && !owed.is_empty() {
                true => memo.asked + 1,
                false => 0,
            };
            let problem = trouble.map(|t| t.words()).or_else(|| {
                let n = owed.len();
                let all = if n == 1 { "a message" } else { "messages" };
                (asked >= PATIENT).then(|| {
                    format!("The server lists {all} it does not hand over ({n}). We keep asking.")
                })
            });
            account.set("problem", problem);
            let counts = memo.folders.values().filter_map(|f| f.said);
            account.set("total", Some(counts.map(|s| s.count).sum::<u64>()));
            work.put(account);
            out = work.take();
            if *more {
                out = out.wake("sync", cx.now);
            } else if !owed.is_empty() {
                // Soon at first, and then once an hour for as long as it takes.
                let pause = (5_i64 << asked.min(10)).min(60 * 60);
                out = out.wake("sync", cx.now + pause * 1000);
            }
            memo.asked = asked;
        }
        Err(trouble) => {
            memo.fails += 1;
            let password = matches!(trouble, Trouble::SignIn(_));
            // Servers are restarted, and trains go through tunnels.
            let bad = password || memo.fails >= PATIENT;
            let was = account.text("state").to_owned();
            // It stays refused until signing in works, whatever else breaks.
            let state = match password || was == "refused" {
                true => "refused",
                false => "stuck",
            };
            if bad && was != state {
                account.set("state", Some(state));
                account.set("since", Some(cx.now));
            }
            account.set("problem", Some(trouble.words()));
            work.put(account.clone());
            out = work.take();
            if password && was != "refused" {
                out = out.tell(To::Admins, "stuck", &account);
            }
            let pause = match password {
                // Asking again and again with a wrong password locks accounts.
                true => 60 * 60,
                false => 15_i64 << memo.fails.min(6),
            };
            out = out.wake("sync", cx.now + pause * 1000);
        }
    }
    done(out, &memo)
}

/// What the server lists and did not give us, by folder.
fn owing(memo: &Memo) -> BTreeSet<(String, u32)> {
    let all = memo.folders.iter();
    all.flat_map(|(id, base)| base.owed.keys().map(|uid| (id.clone(), *uid)))
        .collect()
}

fn done(mut out: Outcome, memo: &Memo) -> Result<Outcome> {
    out.memo = written(memo)?;
    Ok(out)
}

fn written(memo: &Memo) -> Result<Value> {
    serde_json::to_value(memo).map_err(|e| Error::broken(e.to_string()))
}

impl<'a> Sync<'a> {
    async fn start(mail: &'a Mail, cx: &'a Cx, account: &Record, memo: Memo) -> Heard<Self> {
        let imap = connect(mail, cx, account).await?;
        let mut folders = Folders {
            gmail: imap.is_gmail(),
            labels: BTreeMap::new(),
        };
        for (id, base) in memo.folders.iter().filter(|(_, b)| b.label) {
            folders.labels.insert(base.path.clone(), id.clone());
        }
        let mut mine: BTreeSet<_> = [account.text("address").to_lowercase()].into();
        let identities = cx.all(Query::of("identity", 0)).await?;
        mine.extend(identities.iter().map(|i| i.text("address").to_lowercase()));
        Ok(Self {
            mail,
            cx,
            work: Work::new(cx),
            imap,
            saved: memo.clone(),
            memo,
            folders,
            mine,
            fresh: Vec::new(),
            refused: None,
            until: Instant::now() + mail.shift,
        })
    }

    /// Everything there is to do. Returns whether there is more.
    async fn all(&mut self) -> Heard<bool> {
        // Folders first, because what is new may be in a new one. Messages are
        // passed on before we listen, so that we do not hear our own past.
        if self.cx.now - self.memo.listed > 10 * 60_000 || self.memo.folders.is_empty() {
            self.list().await?;
        }
        self.push().await?;
        self.news(false).await?;
        // What rules did with new mail.
        self.push().await?;
        loop {
            if Instant::now() >= self.until {
                return self.has_more().await;
            }
            let step = self.older().await? || self.bodies().await?;
            if !step {
                return Ok(false);
            }
            self.save().await?;
            // Nobody should wait for an import: what people do now goes first.
            self.push().await?;
            self.news(true).await?;
        }
    }

    async fn has_more(&mut self) -> Heard<bool> {
        let older = self.memo.folders.values().any(|f| f.low.is_some());
        let wanted = Query::of("message", 1).only("wanted", Is::There, ());
        Ok(older || !self.cx.records(&wanted).await?.is_empty())
    }

    /// Saves what was done, and how far we are.
    async fn save(&mut self) -> Heard<()> {
        thread::recount(&mut self.work).await?;
        if self.work.is_empty() && self.memo == self.saved {
            return Ok(());
        }
        let mut out = self.work.take();
        out.memo = written(&self.memo)?;
        self.cx.save(out).await?;
        self.saved = self.memo.clone();
        Ok(())
    }

    fn base(&mut self, folder: &str) -> &mut Base {
        self.memo.folders.entry(folder.to_owned()).or_default()
    }

    /// The folders that hold messages, the inbox first.
    fn real(&self) -> Vec<(String, String)> {
        let order = ["inbox", "archive", "sent", "drafts"];
        let all = self.memo.folders.iter().filter(|(_, b)| !b.label);
        let mut all: Vec<_> = all.map(|(id, b)| (id.clone(), b.path.clone())).collect();
        all.sort_by_key(|(id, _)| {
            let last = usize::from(id == "trash" || id == "spam") * 2 + order.len();
            order.iter().position(|o| o == id).unwrap_or(last)
        });
        all
    }

    /// Remembers which message has a number in a folder, or forgets it.
    async fn number(&mut self, folder: &str, uid: u32, id: Option<&str>) -> Heard<()> {
        let validity = self.base(folder).validity;
        let page = page(folder, validity, uid);
        let found = self.work.find("page", &page).await?;
        let mut record = found.unwrap_or_else(|| {
            Record::new("page", &page).with("of", format!("{folder}.{validity}"))
        });
        let mut uids = match record.fields.remove("uids") {
            Some(Value::Object(uids)) => uids,
            _ => Fields::new(),
        };
        match id {
            Some(id) => uids.insert(uid.to_string(), id.into()),
            None => uids.remove(&uid.to_string()),
        };
        if uids.is_empty() {
            self.work.remove("page", &page);
        } else {
            record.set("uids", Some(Value::Object(uids)));
            self.work.put(record);
        }
        Ok(())
    }

    /// Reads the pages for some numbers at once.
    async fn load_pages(&mut self, folder: &str, uids: &[u32]) -> Heard<()> {
        let validity = self.base(folder).validity;
        let pages: BTreeSet<_> = uids.iter().map(|u| page(folder, validity, *u)).collect();
        Ok(self.work.load("page", pages).await?)
    }

    /// The message with a number in a folder.
    async fn message_at(&mut self, folder: &str, uid: u32) -> Heard<Option<String>> {
        let page = page(folder, self.base(folder).validity, uid);
        let found = self.work.find("page", &page).await?;
        let uids = found.as_ref().and_then(|p| p.fields.get("uids"));
        let id = uids.and_then(|u| u.get(uid.to_string()));
        Ok(id.and_then(Value::as_str).map(str::to_owned))
    }

    /// Lets a message no longer be in a place on the server.
    async fn gone(&mut self, id: &str, place: &str) -> Heard<()> {
        let Some(mut message) = self.work.find("message", id).await? else {
            return Ok(());
        };
        let mut there = message::there(&message);
        if there.remove(place).is_none() {
            return Ok(());
        }
        message::heard(&mut message, &there, &self.folders);
        if there.is_empty() && !message.yes("upload") {
            self.memo.lost.insert(id.to_owned());
        }
        self.work.stale.insert(message.text("thread").to_owned());
        self.work.put(message);
        Ok(())
    }
}

fn page(folder: &str, validity: u32, uid: u32) -> String {
    format!("{folder}.{validity}.{}", uid / PAGE)
}

/// How often to look whether an account is there now.
const LOOK: Duration = Duration::from_secs(1);

/// Waits for news from the server, and wakes the sync when there is some.
pub(crate) async fn listen(mail: &Mail, cx: &Cx, memo: Value) -> Result<Outcome> {
    // An inbox is made before it is connected. Whoever connects it should not
    // wait for the next look.
    let end = Instant::now() + mail.patience.min(Duration::from_secs(60));
    let account = loop {
        let found = account(cx).await?;
        if let Some(account) = found.filter(|a| a.text("state") != "refused") {
            break account;
        }
        if Instant::now() >= end {
            return Ok(Outcome {
                memo,
                ..Outcome::default()
            });
        }
        tokio::time::sleep(LOOK.min(mail.patience)).await;
    };
    match hear(mail, cx, &account, &memo).await {
        Ok(out) => Ok(out),
        // The first time the sync has a look, and says what is wrong. After that
        // it is tried less and less often. Without a memo the first time that it
        // works again counts as news.
        Err(trouble) if !matches!(trouble, Trouble::Ours(_)) && !memo.is_null() => {
            Ok(Outcome::default().wake("sync", cx.now))
        }
        Err(trouble) => Err(as_error(trouble)),
    }
}

async fn hear(mail: &Mail, cx: &Cx, account: &Record, memo: &Value) -> Heard<Outcome> {
    let mut imap = connect(mail, cx, account).await?;
    let path = "INBOX";
    let status = imap.status(&[path]).await?;
    // Whatever came in before we started to listen.
    let now = status
        .get(path)
        .map(|s| json!([s.validity, s.next, s.count]));
    let now = now.unwrap_or_default();
    if now != *memo {
        let mut out = Outcome::default().wake("sync", cx.now);
        out.memo = now;
        return Ok(out);
    }
    let news = if imap.can("IDLE") {
        imap.select(path, false).await?;
        // And whatever came between counting and listening.
        let next = status.get(path).map_or(0, |s| s.next);
        let new = match next {
            0 => vec![],
            next => imap.numbers(next, u32::MAX).await?,
        };
        !new.is_empty() || imap.wait(mail.patience).await?
    } else {
        tokio::time::sleep(mail.patience.min(Duration::from_secs(30))).await;
        true
    };
    imap.close().await;
    let mut out = Outcome::default();
    if news {
        out = out.wake("sync", cx.now);
    }
    out.memo = now;
    Ok(out)
}

pub(crate) fn as_error(trouble: Trouble) -> Error {
    match trouble {
        Trouble::Ours(e) => e,
        other => Error::Unavailable {
            what: other.words(),
        },
    }
}

/// Runs soon after anything changed. Wakes the sync if there is something to
/// pass on, which an undo or a device does not do by itself.
pub(crate) async fn notice(cx: &Cx, memo: Value) -> Result<Outcome> {
    let mut rev = memo.as_i64().unwrap_or_default();
    let mut out = Outcome::default();
    // Without a server there is nobody to pass anything on to. If one comes later,
    // everything is looked at then.
    if cx.find(ACCOUNT, ACCOUNT).await?.is_none() {
        return Ok(Outcome {
            memo,
            ..Outcome::default()
        });
    }
    let known = cx.all(Query::of("folder", 0)).await?;
    let gmail = account(cx).await?.is_some_and(|a| a.yes("gmail"));
    let labels = known.iter().filter(|f| f.yes("label"));
    let folders = Folders {
        gmail,
        labels: labels
            .map(|f| (f.text("path").to_owned(), f.id.clone()))
            .collect(),
    };
    loop {
        let moved = cx.changed("message", rev, 500).await?;
        let Some(last) = moved.last() else {
            break;
        };
        rev = last.rev;
        let ids = moved.iter().filter(|m| !m.removed);
        let ids: Vec<_> = ids.map(|m| m.id.as_str()).collect();
        let found = cx.find_all("message", &ids).await?;
        let differs = |m: &Record| {
            let ours = message::Side::here(m).tidy(&folders);
            m.yes("upload") || ours != message::Side::there(&message::there(m), &folders)
        };
        if found.iter().any(differs) && out.wakes.is_empty() {
            out = out.wake("sync", cx.now);
        }
    }
    if known.iter().any(|f| f.text("path").is_empty()) && out.wakes.is_empty() {
        out = out.wake("sync", cx.now);
    }
    out.memo = rev.into();
    Ok(out)
}
