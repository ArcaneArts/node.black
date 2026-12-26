//! Channels and direct messages.
//!
//! A channel is a node, and its messages are records. Whoever has access to it
//! is in it: Read follows, Write speaks, Admin runs it. A folder of channels
//! works like a server, and any folder can have one channel of its own.
//!
//! A direct message is the same thing under another kind. It lives in the folder
//! of whoever started it, because nobody comes into a personal folder from
//! above, and is shared with the others.
//!
//! - `send` numbers messages. That number is the order for everyone.
//! - `read` knows how far each person is, and what is new to them.
//! - `check` holds for every change: nobody speaks for somebody else.
//! - `wait` is what happens later.
//! - `bring` adds what people wrote in another service.
//! - `calls` is what is left of a call.

mod act;
mod bring;
mod calls;
mod check;
mod files;
mod manifest;
mod read;
mod send;
mod text;
mod wait;

pub use manifest::{CHANNEL, DIRECT};
use nbk_driver::*;
use send::{Draft, Sender};

/// Adds the kinds `channel` and `direct`.
pub struct Chat;

/// Sends what an action asked for.
async fn send_now(cx: &Cx, mut fields: Fields) -> Result<Outcome> {
    let id = fields.remove("id").filter(|id| !id.is_null());
    let id = id.and_then(|id| id.as_str().map(str::to_owned));
    if let Some(id) = &id {
        send::good_id(id)?;
    }
    if let Some(question) = fields.remove("question") {
        fields.insert("text".into(), question);
    }
    let mut sender = Sender::new(cx);
    let draft = Draft {
        id,
        fields,
        ai: cx.caller.ai,
        by_itself: cx.caller.by_itself,
        through: cx.caller.through.clone(),
    };
    let sent = sender.send(draft).await?;
    Ok(sender.out.reply(sent.reply()))
}

/// Keeps what somebody has not sent yet, on all of their devices.
async fn draft(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let given = |name: &str| input.get(name).and_then(Value::as_str).unwrap_or_default();
    let id = match given("thread") {
        "" => "channel",
        thread => thread,
    };
    if !given("text").trim().is_empty() {
        let draft = Record::new("draft", id).with("text", given("text"));
        return Ok(Outcome::default().put(draft.with("at", cx.now)));
    }
    let old = cx.find("draft", id).await?;
    Ok(old.map_or_else(Outcome::default, |old| Outcome::default().remove(&old)))
}

/// Changes what somebody hears. What is left out stays.
async fn hear(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let old = cx.find("hear", "hear").await?;
    let mut hear = old.unwrap_or_else(|| Record::new("hear", "hear"));
    hear.fields.extend(input.clone());
    hear.fields.retain(|_, v| !v.is_null());
    Ok(Outcome::default().put(hear))
}

#[async_trait]
impl Driver for Chat {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        act::create(cx, input, cx.node.kind == DIRECT)
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let input = &call.input;
        let on = input.get("on").and_then(Value::as_bool) != Some(false);
        match (call.action.as_str(), &call.on) {
            ("send" | "poll", None) => send_now(cx, input.clone()).await,
            ("bring_in", None) => bring::bring_in(cx, input).await,
            ("vote", Some(poll)) => act::vote(cx, poll, input).await,
            ("close", Some(poll)) => act::close(cx, poll),
            ("react", Some(message)) => act::react(cx, message, input).await,
            ("edit", Some(message)) => {
                let text = input.get("text").and_then(Value::as_str);
                act::edit(cx, message, text.unwrap_or_default()).await
            }
            ("delete", Some(message)) => act::delete(cx, message).await,
            ("pin", Some(message)) => act::pin(cx, message, input),
            ("topic", None) => act::set_up(cx, input, "topic").await,
            ("arrange", None) => act::set_up(cx, input, "arranged").await,
            ("people", None) => act::set_up(cx, input, "people").await,
            ("later", None) => wait::later(cx, input).await,
            ("cancel", Some(later)) => Ok(Outcome::default().remove(later)),
            ("read", None) => read::read(cx, input).await,
            ("unread", Some(message)) => read::unread(cx, message).await,
            ("follow", Some(message)) => read::follow(cx, message, on).await,
            ("hear", None) => hear(cx, input).await,
            ("draft", None) => draft(cx, input).await,
            ("save", Some(message)) => Ok(wait::save(cx, message, input)),
            ("unsave", Some(message)) => {
                let saved = cx.find("saved", &message.id).await?;
                Ok(saved.map_or_else(Outcome::default, |s| Outcome::default().remove(&s)))
            }
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        check::check(cx, edits).await
    }

    async fn follow(&self, cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        act::follow(cx, edits).await
    }

    async fn wants(&self, cx: &Cx, notice: &Notice) -> Result<bool> {
        // What somebody asked for themselves always arrives.
        if ["reminder", "not_sent", "poll_over"].contains(&notice.id.as_str()) {
            return Ok(true);
        }
        let value = |name: &str| notice.values.get(name).and_then(Value::as_str);
        // Their own message, which was sent for them later. What an AI wrote on
        // their account is news to them.
        let ai = notice.values.contains_key("ai");
        if !ai && value("from").is_some() && value("from") == cx.caller.user.as_deref() {
            return Ok(false);
        }
        let hear = cx.find("hear", "hear").await?;
        let hear = hear.unwrap_or_else(|| Record::new("hear", "hear"));
        if read::is_quiet(&hear, cx.now) {
            return Ok(false);
        }
        let level = match hear.text("notices") {
            "" if cx.node.kind == DIRECT => "all",
            "" => "mentions",
            chosen => chosen,
        };
        match (level, notice.id.as_str()) {
            (_, "replied") => read::hears_thread(cx, value("thread").unwrap_or_default()).await,
            (level, "said") => Ok(level == "all"),
            _ => Ok(true),
        }
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match (runner, &cx.caller.user) {
            ("later", Some(_)) => wait::send_due(cx).await,
            ("remind", Some(_)) => wait::remind_due(cx).await,
            ("polls", None) => wait::close_due(cx).await,
            (calls::RUNNER, None) => calls::over(cx, memo).await,
            ("later" | "remind" | "polls", _) => Ok(Outcome::default()),
            _ => Err(Error::unsupported(format!("runner {runner}"))),
        }
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        files::list(cx, at, after, limit).await
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        files::read(cx, at).await
    }

    async fn export(&self, cx: &Cx, record: &Record) -> Result<File> {
        files::export(cx, record)
    }

    async fn import(&self, cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
        files::import(cx, file, existing).await
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(record) = item else {
            return Ok(vec![]);
        };
        let titled = !(record.text("topic").is_empty() && record.text("description").is_empty());
        if record.kind == "about" && titled {
            return Ok(vec![Piece {
                title: record.text("topic").into(),
                text: record.text("description").into(),
                ..Piece::default()
            }]);
        }
        if record.kind != "message" || record.fields.contains_key("gone") {
            return Ok(vec![]);
        }
        let found = text::read(record.text("text"));
        let mut lines = vec![found.plain];
        lines.extend(record.texts("options").into_iter().map(str::to_owned));
        lines.extend(send::attached_names(record));
        lines.retain(|line| !line.is_empty());
        // Search can ask for these: by a person, with a file, in a thread.
        let facts = ["from", "has", "thread", "ai"].into_iter();
        let facts = facts.filter_map(|f| Some((f.to_owned(), record.fields.get(f)?.clone())));
        let mut facts: Fields = facts.collect();
        // Whoever brought it in did not write it.
        if let Some(name) = bring::written_by(record) {
            facts.insert("from".into(), name.into());
        }
        Ok(vec![Piece {
            title: text::short(lines.first().map_or("", String::as_str), 80),
            text: lines.join("\n"),
            when: record.number("at"),
            facts,
            links: found.refs,
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let new = read::new(cx).await?;
        let stat = |id: &str, name: &str, count| Stat {
            id: id.into(),
            name: name.into(),
            count,
        };
        let mut stats = vec![
            stat("unread", "Unread messages", new.unread),
            stat("mentions", "Mentions", new.mentions),
            stat(
                "threads",
                "Threads with something new",
                new.threads.len() as u64,
            ),
        ];
        // Only for whoever wants that, so a list can leave the number away.
        let hear = match cx.caller.user {
            Some(_) => cx.find("hear", "hear").await?,
            None => None,
        };
        if hear.is_some_and(|hear| read::is_quiet(&hear, cx.now)) {
            stats.push(stat("quiet", "Quiet for you", 1));
        }
        Ok(stats)
    }
}
