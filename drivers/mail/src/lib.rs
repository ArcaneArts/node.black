//! An inbox: mail from an account somewhere else, kept here as well.
//!
//! The server is where the truth is. `sync` keeps both sides in line, `send` is
//! careful about never sending anything twice, and everything a
//! stranger wrote is read by a [`Reader`].

mod address;
mod arrive;
mod compose;
mod connect;
pub mod door;
mod find;
mod gmail;
mod invite;
mod junk;
mod manifest;
mod message;
mod net;
mod own;
mod page;
mod policy;
mod read;
mod rules;
mod send;
mod sign;
mod sort;
mod sync;
mod thread;
mod view;
mod work;
mod write;

pub use read::Reader;

use nbk_driver::*;
use std::time::Duration;
use work::{Set, Work};

/// Adds the `inbox` kind.
pub struct Mail {
    pub(crate) reader: Reader,
    pub(crate) limits: net::Limits,
    /// How long to wait for news on one connection.
    pub(crate) patience: Duration,
    /// How long one run of the sync may take.
    pub(crate) shift: Duration,
    /// The port that other mail servers take mail at.
    pub(crate) port: u16,
}

impl Mail {
    /// With somebody who reads what strangers wrote.
    pub fn new(reader: Reader) -> Self {
        Self {
            reader,
            limits: net::Limits::default(),
            patience: Duration::from_secs(5 * 60),
            shift: Duration::from_secs(4 * 60),
            port: 25,
        }
    }

    /// Takes mail to other servers at another port. For tests, where none of them
    /// is on the real one.
    #[must_use]
    pub fn sending_to(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Waits this long at most: for news, for a server that says nothing, and
    /// in one run. For tests, and for a demo on one computer.
    pub fn hurried(mut self, patience: Duration, silence: Duration, shift: Duration) -> Self {
        (self.patience, self.shift) = (patience, shift);
        (self.limits.silence, self.limits.taken) = (silence, silence);
        self
    }
}

#[async_trait]
impl Driver for Mail {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn create(&self, _cx: &Cx, _input: Fields) -> Result<Outcome> {
        let inbox = Record::new("folder", "inbox")
            .with("name", "Inbox")
            .with("role", "inbox");
        Ok(Outcome::default().put(inbox))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let mut work = Work::new(cx);
        let input = &call.input;
        match (call.action.as_str(), &call.on) {
            ("connect", _) => connect::connect(self, &mut work, input).await?,
            ("disconnect", _) => connect::disconnect(&mut work).await?,
            ("check_now", _) => {
                work.wake("sync", cx.now);
                work.wake("own", cx.now);
            }
            ("save_identity", _) => connect::save_identity(&mut work, input).await?,
            ("remove_identity", Some(it)) if it.yes(own::OWN) => {
                let why = "belongs to a domain that is kept here. Its page has the addresses";
                return Err(Error::bad_input("on", why));
            }
            ("remove_identity" | "remove_rule" | "drop_draft", Some(it)) => {
                work.find(&it.kind, &it.id).await?;
                work.remove(&it.kind, &it.id);
                match it.kind.as_str() {
                    "identity" => work.say("no_identity", it),
                    "rule" => work.say("no_rule", &named(it)),
                    _ => {}
                }
            }
            ("add_folder" | "rename_folder" | "remove_folder", _) => {
                sort::folder(&mut work, call).await?;
            }
            ("bring_in", _) => write::bring_in(self, &mut work, input).await?,
            ("save_draft", _) => write::save(&mut work, input).await?,
            ("answer", Some(message)) => write::answer(&mut work, message, input).await?,
            ("send_draft" | "send", draft) => {
                write::send(self, &mut work, draft.as_ref(), input).await?;
            }
            ("stop", Some(it)) => {
                work.find("outgoing", &it.id).await?;
                write::stop(&mut work, it)?;
            }
            ("edit", Some(it)) => {
                work.find("outgoing", &it.id).await?;
                write::edit(&mut work, it)?;
            }
            ("retry", Some(it)) => {
                work.find("outgoing", &it.id).await?;
                write::retry(&mut work, it)?;
            }
            ("it_arrived", Some(it)) => {
                if it.text("state") != "unknown" {
                    return Err(Error::bad_input("on", "is not in doubt"));
                }
                work.find("outgoing", &it.id).await?;
                work.say("arrived", &send::shown(it));
                let mut it = it.clone();
                if it.number("since").is_some() && own::arrived(&mut it) {
                    // The others still have to get it.
                    it.set("state", Some("waiting"));
                    it.set("at", Some(cx.now));
                    it.set("problem", None::<&str>);
                    work.put(it);
                    work.wake("send", cx.now);
                } else {
                    send::went_out(self, &mut work, it).await?;
                }
            }
            ("reply_invite", Some(message)) => {
                invite::answer(self, &mut work, message, input).await?;
            }
            ("unsubscribe", Some(message)) => self.unsubscribe(&mut work, message).await?,
            ("sender", _) => sender(&mut work, input).await?,
            ("save_rule", _) => save_rule(&mut work, input).await?,
            ("apply_rule", Some(rule)) => self.apply_rule(&mut work, rule).await?,
            ("choose", _) => {
                let old = work.find("choices", "me").await?;
                let mut mine = old.unwrap_or_else(|| Record::new("choices", "me"));
                for (field, value) in input {
                    mine.set(field, Some(value.clone()).filter(|v| !v.is_null()));
                }
                work.put(mine);
            }
            ("find", _) => work.out.reply = find::find(cx, input).await?,
            (_, Some(thread)) if thread.kind == "thread" => {
                sort::act(&mut work, call, thread).await?;
            }
            (other, _) => return Err(Error::unsupported(format!("action {other}"))),
        }
        thread::recount(&mut work).await?;
        Ok(work.take())
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match runner {
            "sync" => sync::run(self, cx, memo).await,
            "listen" => sync::listen(self, cx, memo).await,
            "notice" => sync::notice(cx, memo).await,
            "send" => send::run(self, cx, memo).await,
            "arrive" => arrive::run(self, cx, memo).await,
            "learn" => junk::learn(self, cx, memo).await,
            "own" => own::settle(cx).await,
            "return" => sort::bring_back(cx).await,
            other => Err(Error::unsupported(format!("runner {other}"))),
        }
    }

    /// Devices may mark and move mail by themselves. The conversation then shows
    /// it, and the server hears of it.
    async fn follow(&self, cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        let personal = ["draft", "choices"];
        let theirs = |e: &&Edit| {
            e.record()
                .is_some_and(|r| !personal.contains(&r.kind.as_str()))
        };
        let mut work = Work::new(cx);
        for edit in edits.iter().filter(theirs) {
            if !sort::may_change(edit) {
                let what = edit.record().map(|r| r.kind.clone()).unwrap_or_default();
                return Err(Error::bad_input(what, "can only be changed with an action"));
            }
            let Some(after) = edit.after.clone() else {
                continue;
            };
            work.find(&after.kind, &after.id).await?;
            let thread = match after.kind.as_str() {
                "message" => after.text("thread").to_owned(),
                _ => after.id.clone(),
            };
            work.stale.insert(thread);
            if let Some(at) = after.number("snoozed") {
                work.wake("return", at);
            }
            work.put(after);
        }
        if work.stale.is_empty() {
            return Ok(Outcome::default());
        }
        thread::recount(&mut work).await?;
        work.wake("sync", cx.now);
        Ok(work.take())
    }

    async fn wants(&self, cx: &Cx, notice: &Notice) -> Result<bool> {
        if notice.id != "new" {
            return Ok(true);
        }
        let choices = cx.find("choices", "me").await?;
        let tell = choices.as_ref().map(|c| c.text("tell")).unwrap_or_default();
        let mine = matches!(notice.to, To::User(_));
        let bulk = notice.values.get("bulk") == Some(&Value::Bool(true));
        Ok(match tell {
            "all" => true,
            "mine" => mine,
            "none" => false,
            _ => !bulk,
        })
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        view::list(cx, at, after, limit).await
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        view::read(self, cx, at).await
    }

    async fn export(&self, cx: &Cx, record: &Record) -> Result<File> {
        let subject = record.text("subject");
        let name = if subject.is_empty() {
            "message"
        } else {
            subject
        };
        let name = message::cut(name, 100);
        let name = nbk_formats::safe_name(&name).unwrap_or_else(|| "message".into());
        Ok(File {
            name: format!("{name}.eml"),
            bytes: view::raw(self, cx, record).await?,
        })
    }

    async fn import(&self, cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
        let mut work = Work::new(cx);
        let Some(message) = existing else {
            write::take_in(self, &mut work, file.bytes.clone(), "inbox").await?;
            thread::recount(&mut work).await?;
            return Ok(work.take());
        };
        let read = self.reader.mail(&file.bytes).await?;
        let same = read.is_some_and(|m| message::id_of(&m, file.bytes.len() as u64) == message.id);
        match same {
            true => Ok(Outcome::default()),
            false => Err(Error::bad_input("file", "a mail cannot be changed")),
        }
    }

    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(it) = item else {
            return Ok(Vec::new());
        };
        // Drafts are nobody else's business, and the rest is only for sorting.
        if it.kind != "message" {
            return Ok(Vec::new());
        }
        let raw = it.text("raw");
        let read = match raw.is_empty() {
            true => None,
            false => self.reader.mail(&cx.blob(raw).await?).await?,
        };
        let text = read.map(|m| m.text).unwrap_or_default();
        let names: Vec<_> = message::files(it)
            .iter()
            .filter_map(|f| f.get("name")?.as_str().map(str::to_owned))
            .collect();
        let people = [it.texts("to"), it.texts("cc")].concat().join(", ");
        let from = format!("{} <{}>", it.text("name"), it.text("from"));
        let mut facts = Fields::new();
        for field in ["from", "to", "cc", "folders", "labels", "thread"] {
            facts.extend(it.fields.get(field).map(|v| (field.to_owned(), v.clone())));
        }
        if !names.is_empty() {
            facts.insert("has".into(), json!(["file"]));
        }
        Ok(vec![Piece {
            title: it.text("subject").to_owned(),
            text: format!("{from}\n{people}\n{text}\n{}", names.join("\n")),
            when: it.number("at"),
            facts,
            ..Piece::default()
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let inbox = || Query::of("thread", 0).only("inbox", Is::There, ());
        let of = |id: &str, name: &str, count| Stat {
            id: id.into(),
            name: name.into(),
            count,
        };
        let unread = inbox().only("unread", Is::There, ());
        let waiting = inbox().only("waiting", Is::There, ());
        let out = Query::of("outgoing", 0);
        Ok(vec![
            of("unread", "Unread", cx.count(&unread).await?),
            of(
                "waiting",
                "Waiting for an answer",
                cx.count(&waiting).await?,
            ),
            of("outgoing", "On its way out", cx.count(&out).await?),
        ])
    }

    async fn health(&self, cx: &Cx) -> Result<Health> {
        let fix = Some("connect".to_owned());
        let Some(account) = cx.find(sync::ACCOUNT, sync::ACCOUNT).await? else {
            // Those that a domain of ours gives it need no account, and one that only
            // keeps what was brought in needs no address either.
            let own = Query::of("identity", 1).only(own::OWN, Is::Equal, true);
            let brought = Query::of("brought", 1);
            if !cx.records(&own).await?.is_empty()
                || !own::addresses(cx).await?.is_empty()
                || !cx.records(&brought).await?.is_empty()
            {
                return Ok(Health::Fine);
            }
            let why = "No address is connected yet.".into();
            return Ok(Health::Stuck { why, fix });
        };
        match account.text("state") {
            "stuck" | "refused" => Ok(Health::Stuck {
                why: account.text("problem").into(),
                fix,
            }),
            "away" => Ok(Health::Stuck {
                why: "This address is disconnected.".into(),
                fix,
            }),
            "fetching" | "new" => {
                let here = cx.count(&Query::of("message", 0)).await?;
                let total = account.number("total").unwrap_or_default();
                // How many there are is known a moment later.
                let mut what = match total > here as i64 {
                    true => format!("Fetching mail, {here} of {total}"),
                    false => "Fetching mail".to_owned(),
                };
                let why = account.text("problem").trim_end_matches('.');
                if !why.is_empty() {
                    what += &format!(". {why}");
                }
                Ok(Health::Working { what })
            }
            // It is tried again, so nobody has to do anything yet.
            _ => Ok(match account.text("problem").trim_end_matches('.') {
                "" => Health::Fine,
                why => Health::Working { what: why.into() },
            }),
        }
    }
}

fn named(rule: &Record) -> Record {
    let mut out = rule.clone();
    if out.text("name").is_empty() {
        out.set("name", Some("without a name"));
    }
    out
}

async fn sender(work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let text = input
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let email = address::plain(text);
    if let Some(why) = address::wrong(&email) {
        return Err(Error::bad_input("email", why));
    }
    let id = rules::person(&email);
    let old = work.find("person", &id).await?;
    let mut person = old.unwrap_or_else(|| Record::new("person", id).with("email", email));
    for field in ["pictures", "blocked"] {
        if let Some(yes) = input.get(field).and_then(Value::as_bool) {
            person.flag(field, yes);
        }
    }
    work.say("sender", &person);
    work.put(person);
    Ok(())
}

async fn save_rule(work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let text = |field: &str| input.get(field).and_then(Value::as_str).unwrap_or_default();
    let mut rule = match text("id") {
        "" => Record::new("rule", work.cx.new_id()),
        id => work.get("rule", id).await?,
    };
    for (field, value) in input.iter().filter(|(f, _)| *f != "id") {
        rule.set(field, Some(value.clone()).filter(|v| !v.is_null()));
    }
    // What an AI wrote waits, also when a rule sends it.
    rule.flag("ai", work.cx.caller.ai || rule.yes("ai"));
    let asks = ["if_from", "if_to", "if_subject", "if_words", "if_files"];
    if !asks.iter().any(|f| rule.fields.contains_key(*f)) {
        let why = "a rule has to say which mail it is for";
        return Err(Error::bad_input("if_from", why));
    }
    let to = rule.text("forward");
    if let Some(why) = Some(to).filter(|t| !t.is_empty()).and_then(address::wrong) {
        return Err(Error::bad_input("forward", why));
    }
    work.out.reply = json!({ "id": rule.id });
    work.say("rule", &named(&rule));
    work.put(rule);
    Ok(())
}

impl Mail {
    /// Applies a rule to what is in the inbox now, except forwarding: nobody
    /// expects old mail to be sent around.
    async fn apply_rule(&self, work: &mut Work<'_>, rule: &Record) -> Result<()> {
        let mut rule = rule.clone();
        rule.fields.remove("forward");
        let inbox = Query::of("thread", 500)
            .only("inbox", Is::There, ())
            .down("inbox");
        let mut count = 0;
        for thread in work.cx.records(&inbox).await? {
            let of = Query::of("message", 0).only("thread", Is::Equal, thread.id.as_str());
            for message in work.all(of).await? {
                let there = sync::in_inbox(&message);
                if there && rules::fits(self, work.cx, &rule, &message).await? {
                    rules::apply(self, work, &rule, &message.id).await?;
                    count += 1;
                }
            }
        }
        work.say("ruled", &named(&rule).with("count", count));
        work.out.reply = json!({ "count": count });
        work.wake("sync", work.cx.now);
        Ok(())
    }

    /// Asks a list to stop, in whichever way it offers.
    async fn unsubscribe(&self, work: &mut Work<'_>, message: &Record) -> Result<()> {
        let raw = view::raw(self, work.cx, message).await?;
        let letter = self.reader.mail(&raw).await?;
        let how = letter.as_ref().and_then(view::Unsubscribe::read);
        let nothing = || Error::bad_input("on", "does not say how to unsubscribe");
        let how = how.ok_or_else(nothing)?;
        if let Some(path) = how.press {
            let form = "application/x-www-form-urlencoded".to_owned();
            let ask = Ask {
                method: "POST".into(),
                path,
                query: String::new(),
                headers: vec![("content-type".into(), form)],
                body: Body::of("List-Unsubscribe=One-Click"),
            };
            let answer = work.cx.fetch_public(ask, 64 * 1024).await?;
            if !(200..300).contains(&answer.status) {
                let what = format!("The list said no ({}), and", answer.status);
                return Err(Error::Unavailable { what });
            }
        } else if let Some((to, subject)) = how.mail {
            let it = Record::new("draft", "")
                .with("to", json!([to]))
                .with("subject", subject)
                .with("text", "unsubscribe")
                .with("plain", true);
            send::queue(self, work, &it, send::Extra::default()).await?;
        } else {
            let why = "wants you to open its page";
            return Err(Error::bad_input("on", why));
        }
        let about = Record::new("message", &message.id).with("name", invite::name(message));
        work.say("unsubscribed", &about);
        Ok(())
    }
}
