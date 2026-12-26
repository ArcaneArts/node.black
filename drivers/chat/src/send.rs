//! Sending: by hand, later, and polls.

use crate::bring::is_brought;
use crate::text::{self, Found};
use nbk_driver::*;
use std::collections::BTreeMap;

/// The most files one message can have.
const FILES: usize = 20;
/// The most options a poll can have.
const OPTIONS: usize = 20;
/// How many messages AIs may write in a row, before they have to wait.
pub const TALK: usize = 6;
/// The first wait. It doubles with every message after that.
pub const PAUSE: Time = 10 * 60_000;
/// How long a message can be in a notice.
const EXCERPT: usize = 200;

/// A message that is about to be sent.
#[derive(Debug, Default)]
pub struct Draft {
    /// Its ID, if whoever sends it chose one.
    pub id: Option<String>,
    /// Everything somebody wrote: `text`, `thread`, `files` and so on.
    pub fields: Fields,
    /// Whether an AI wrote it.
    pub ai: bool,
    /// Whether an automation wrote it, and nobody.
    pub by_itself: bool,
    /// The app, AI or automation it was written with.
    pub through: Option<String>,
}

/// What came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub n: i64,
    pub at: Time,
}

impl Sent {
    pub fn reply(&self) -> Value {
        json!({ "id": self.id, "n": self.n, "at": self.at })
    }
}

/// Sends one or more messages in a single outcome.
pub struct Sender<'a> {
    cx: &'a Cx,
    pub out: Outcome,
    /// The number of the last message.
    last: Option<i64>,
    /// Messages with a thread that this changes, as they are after it.
    roots: BTreeMap<String, Record>,
}

/// The number of the last message, or 0.
pub async fn last(cx: &Cx) -> Result<i64> {
    let newest = cx.records(&Query::of("message", 1).down("n")).await?;
    Ok(newest.first().and_then(|m| m.number("n")).unwrap_or(0))
}

/// Where a reply is, as one text that sorts by thread and then by number.
pub fn spot(thread: &str, n: i64) -> String {
    format!("{thread}/{n:012}")
}

/// Only what is in a thread, starting at a number.
pub fn in_thread(query: Query, thread: &str, from: i64) -> Query {
    // `0` is the character after `/`.
    query.only("spot", Is::AtLeast, spot(thread, from)).only(
        "spot",
        Is::Below,
        format!("{thread}0"),
    )
}

/// A list of texts in some input.
pub fn list(fields: &Fields, name: &str) -> Vec<String> {
    let all = fields.get(name).and_then(Value::as_array);
    let all = all.into_iter().flatten().filter_map(Value::as_str);
    all.map(str::to_owned).collect()
}

fn word<'a>(fields: &'a Fields, name: &str) -> Option<&'a str> {
    let found = fields.get(name).and_then(Value::as_str);
    found.filter(|text| !text.is_empty())
}

fn yes(fields: &Fields, name: &str) -> bool {
    fields.get(name).and_then(Value::as_bool) == Some(true)
}

/// Sets a field if there is something to put in it.
pub fn set_list(record: &mut Record, field: &str, all: Vec<String>) {
    if !all.is_empty() {
        record.fields.insert(field.into(), all.into());
    }
}

/// What a notice about a message says. Falls back on what else is in it.
pub fn excerpt(message: &Record) -> String {
    let plain = text::read(message.text("text")).plain;
    if !plain.is_empty() {
        return text::short(&plain, EXCERPT);
    }
    let names = attached_names(message);
    if names.is_empty() {
        "a file".into()
    } else {
        text::short(&names.join(", "), EXCERPT)
    }
}

/// The names of the files a message brought from a device.
pub fn attached_names(message: &Record) -> Vec<String> {
    let all = message.fields.get("attached").and_then(Value::as_array);
    let names = all.into_iter().flatten().filter_map(|a| a.get("name"));
    names.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// What people hear of a message: who wrote it, and how it starts.
pub fn heard(message: &Record) -> Record {
    let mut out = Record::new("message", &message.id).with("text", excerpt(message));
    for field in ["from", "thread", "ai"] {
        if let Some(value) = message.fields.get(field) {
            out = out.with(field, value.clone());
        }
    }
    out
}

/// Turns a name typed by hand into a mention, if there is exactly one person it
/// can mean. An AI or a script does not know the ID, and writes `@lee`.
pub async fn with_names(cx: &Cx, mut text: String) -> Result<String> {
    let names = text::names(&text);
    for (at, name) in names.into_iter().take(20).rev() {
        let all = cx.people(&name).await?;
        let same = |text: &str| text.to_lowercase() == name.to_lowercase();
        let exact = |p: &&Person| same(&p.id) || same(&p.name);
        let first = |p: &&Person| p.name.split_whitespace().next().is_some_and(same);
        let mut found: Vec<_> = all.iter().filter(exact).collect();
        if found.is_empty() {
            found = all.iter().filter(first).collect();
        }
        if let [person] = found[..] {
            let shown: String = person
                .name
                .chars()
                .filter(|c| !"[]\\\n".contains(*c))
                .collect();
            text.replace_range(at, &format!("[@{shown}](node:{})", person.id));
        }
    }
    Ok(text)
}

/// Whom a message calls, and what it has. Everything that follows from its
/// text, so sending and editing agree.
pub fn describe(message: &mut Record, found: &Found, also_mention: &[String]) {
    let mut mentions = found.mentions.clone();
    for user in also_mention {
        if !mentions.contains(user) {
            mentions.push(user.clone());
        }
    }
    let mut calls = mentions.clone();
    if found.here {
        calls.push("here".into());
    }
    if found.everyone {
        // Everyone includes whoever is mentioned, so nobody counts it twice.
        calls = vec!["everyone".into()];
    }
    let mut has = Vec::new();
    if found.links {
        has.push("link".to_owned());
    }
    let names = attached_names(message);
    if !names.is_empty() || message.fields.contains_key("files") {
        has.push("file".into());
    }
    if names.iter().any(|name| is_picture(name)) {
        has.push("picture".into());
    }
    if message.fields.contains_key("options") {
        has.push("poll".into());
    }
    for field in ["mentions", "calls", "has"] {
        message.fields.remove(field);
    }
    set_list(message, "mentions", mentions);
    set_list(message, "calls", calls);
    set_list(message, "has", has);
}

fn is_picture(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    ending.is_some_and(|e| {
        let all = [
            "png", "jpg", "jpeg", "gif", "webp", "avif", "heic", "svg", "bmp",
        ];
        all.contains(&e.as_str())
    })
}

impl<'a> Sender<'a> {
    pub fn new(cx: &'a Cx) -> Self {
        Self {
            cx,
            out: Outcome::default(),
            last: None,
            roots: BTreeMap::new(),
        }
    }

    /// Sends one message. Nothing is added to the outcome if this fails.
    pub async fn send(&mut self, draft: Draft) -> Result<Sent> {
        let cx = self.cx;
        let from = cx.caller.user.clone();
        let from = from.ok_or_else(|| Error::broken("a message from nobody"))?;
        let fields = &draft.fields;
        if let Some(id) = &draft.id {
            // The answer got lost and it was sent again.
            if let Some(sent) = cx.find("message", id).await? {
                if sent.text("from") != from {
                    return Err(Error::bad_input("id", "is the ID of another message"));
                }
                let (n, at) = (sent.number("n"), sent.number("at"));
                return Ok(Sent {
                    id: id.clone(),
                    n: n.unwrap_or_default(),
                    at: at.unwrap_or_default(),
                });
            }
        }
        let said = text::clean("text", word(fields, "text").unwrap_or_default())?;
        let said = with_names(cx, said).await?;
        let id = draft.id.unwrap_or_else(|| cx.new_id());
        let mut message = Record::new("message", &id)
            .with("from", from.as_str())
            .with("at", cx.now)
            .with("text", said.as_str());
        if draft.ai {
            message = message.with("ai", true);
        }
        if draft.by_itself {
            message = message.with("by_itself", true);
        }
        if let Some(through) = &draft.through {
            message = message.with("through", through.as_str());
        }
        files(&mut message, fields)?;
        poll(&mut message, fields, cx.now)?;
        if said.is_empty()
            && message.fields.get("files").is_none()
            && attached_names(&message).is_empty()
        {
            return Err(Error::bad_input("text", "is empty"));
        }

        // Where it goes. An answer goes where the message it answers is.
        let mut thread = word(fields, "thread").map(str::to_owned);
        let mut answered = None;
        if let Some(id) = word(fields, "answers") {
            let to = cx.record("message", id).await?;
            thread =
                thread.or_else(|| Some(to.text("thread").to_owned()).filter(|t| !t.is_empty()));
            message = message.with("answers", id);
            answered = Some(to);
        }
        let mut root = match &thread {
            Some(id) => Some(self.root(id).await?),
            None => None,
        };
        let thread = root.as_ref().map(|r| r.id.clone());
        if draft.ai {
            self.pause(&from, draft.through.as_deref(), thread.as_deref())
                .await?;
        }

        let n = match self.last {
            Some(last) => last,
            None => last(cx).await?,
        } + 1;
        message = message.with("n", n);
        if thread.is_none() || yes(fields, "also") {
            message = message.with("line", n);
        }
        let found = text::read(&said);
        describe(&mut message, &found, &list(fields, "mentions"));
        if ["files", "blobs"]
            .iter()
            .any(|f| message.fields.contains_key(*f))
        {
            message = message.with("filed", n);
        }
        if let Some(root) = &mut root {
            message = message.with("thread", root.id.as_str());
            message = message.with("spot", spot(&root.id, n));
        }
        self.announce(&message, answered.as_ref(), root.as_mut());
        let line = match (&root, message.fields.contains_key("options")) {
            (_, true) => "asked",
            (Some(_), _) => "replied",
            _ => "wrote",
        };
        self.out.activity.push(Activity::new(line, Fields::new()));
        self.out.changes.push(Change::Put(message));
        self.last = Some(n);
        if let Some(root) = root {
            self.roots.insert(root.id.clone(), root);
        }
        Ok(Sent { id, n, at: cx.now })
    }

    /// The message a thread hangs from, given any message in it.
    async fn root(&self, id: &str) -> Result<Record> {
        if let Some(root) = self.roots.get(id) {
            return Ok(root.clone());
        }
        let found = self.cx.record("message", id).await?;
        match found.text("thread") {
            "" => Ok(found),
            root => match self.roots.get(root) {
                Some(root) => Ok(root.clone()),
                None => self.cx.record("message", root).await,
            },
        }
    }

    /// What follows from messages that a device saved by itself. Refuses one
    /// whose number is taken, because then the device has not seen the end.
    pub async fn follow(&mut self, message: &Record) -> Result<()> {
        let last = match self.last {
            Some(last) => last,
            None => last(self.cx).await?,
        };
        let n = message.number("n").unwrap_or_default();
        if n <= last {
            let what = "the end of the channel".into();
            return Err(Error::Conflict { what });
        }
        self.last = Some(n);
        let mut root = match message.text("thread") {
            "" => None,
            thread => Some(self.root(thread).await?),
        };
        if message.yes("ai") {
            let through = Some(message.text("through"));
            let thread = root.as_ref().map(|r| r.id.as_str());
            self.pause(message.text("from"), through, thread).await?;
        }
        let answered = self.cx.find("message", message.text("answers")).await?;
        // Whom it calls follows from its text, and not from what a device says.
        let mut right = message.clone();
        let beside = list(&message.fields, "mentions");
        describe(&mut right, &text::read(message.text("text")), &beside);
        if right != *message {
            let mut patch = Record::new("message", &message.id);
            for field in ["mentions", "calls", "has"] {
                let value = right.fields.get(field).cloned().unwrap_or_default();
                patch.fields.insert(field.into(), value);
            }
            self.out.changes.push(Change::Patch(patch));
        }
        self.announce(&right, answered.as_ref(), root.as_mut());
        if let Some(root) = root {
            self.roots.insert(root.id.clone(), root);
        }
        Ok(())
    }

    /// Moves the thread along, has a poll closed in time, and says who should
    /// hear of the message. Each person hears once, of the first that fits them.
    fn announce(&mut self, message: &Record, answered: Option<&Record>, root: Option<&mut Record>) {
        let threaded = root.is_some();
        if let Some(root) = root {
            self.out.changes.push(Change::Patch(hang(root, message)));
        }
        if let Some(at) = message.number("until") {
            let out = std::mem::take(&mut self.out);
            self.out = out.wake("polls", at);
        }
        let calls = message.texts("calls");
        let (everyone, here) = (calls.contains(&"everyone"), calls.contains(&"here"));
        let mut to = Vec::new();
        for user in message.texts("mentions") {
            to.push((To::User(user.to_owned()), "mentioned"));
        }
        // Whoever brought it in did not say it.
        if let Some(answered) = answered.filter(|answered| !is_brought(answered)) {
            to.push((To::User(answered.text("from").to_owned()), "answered"));
        }
        // In a thread, only the people in it are meant.
        if threaded {
            to.push((To::Everyone, "replied"));
        } else if everyone {
            to.push((To::Everyone, "everyone"));
        } else if here {
            to.push((To::Here, "here"));
        }
        if message.fields.contains_key("line") && (threaded || !everyone) {
            to.push((To::Everyone, "said"));
        }
        for (to, id) in to {
            let out = std::mem::take(&mut self.out);
            self.out = out.tell(to, id, &heard(message));
        }
    }

    /// AIs can answer each other, and would never stop. After a while they have
    /// to wait, longer every time, until a person says something. One AI by
    /// itself may write as much as it likes, for example what it is doing.
    async fn pause(&self, from: &str, through: Option<&str>, thread: Option<&str>) -> Result<()> {
        let query = Query::of("message", TALK * 2);
        let query = match thread {
            Some(thread) => in_thread(query, thread, 0).down("spot"),
            None => query.only("line", Is::There, ()).down("line"),
        };
        // What was brought in was said long ago, and somewhere else.
        let query = query.only("brought", Is::Missing, ());
        let latest = self.cx.records(&query).await?;
        let row: Vec<_> = latest.iter().take_while(|m| m.yes("ai")).collect();
        let me = (from, through.unwrap_or_default());
        let others = row
            .iter()
            .any(|m| (m.text("from"), m.text("through")) != me);
        if row.len() < TALK || !others {
            return Ok(());
        }
        let wait = PAUSE << (row.len() - TALK);
        let since = row[0].number("at").unwrap_or_default();
        let left = since.saturating_add(wait) - self.cx.now;
        if left <= 0 {
            return Ok(());
        }
        let minutes = (left + 59_999) / 60_000;
        let why = format!(
            "only AIs have been talking here. Wait {minutes} minutes, or until a person says something"
        );
        Err(Error::bad_input("text", why))
    }
}

/// Updates the message a thread hangs from, and returns only what changed.
fn hang(root: &mut Record, reply: &Record) -> Record {
    let mut people: Vec<String> = root
        .texts("people")
        .into_iter()
        .map(str::to_owned)
        .collect();
    let from = [&*root, reply].into_iter().filter(|m| !is_brought(m));
    let from: Vec<_> = from.map(|m| m.text("from").to_owned()).collect();
    let mentions = root
        .texts("mentions")
        .into_iter()
        .chain(reply.texts("mentions"));
    for user in from.into_iter().chain(mentions.map(str::to_owned)) {
        if !people.contains(&user) {
            people.push(user);
        }
    }
    let replies = root.number("replies").unwrap_or(0) + 1;
    let patch = Record::new("message", &root.id)
        .with("replies", replies)
        .with("last_n", reply.fields.get("n").cloned().unwrap_or_default())
        .with(
            "last_at",
            reply.fields.get("at").cloned().unwrap_or_default(),
        )
        .with("people", people);
    root.fields.extend(patch.fields.clone());
    patch
}

/// An ID that a client made up. Long enough that two never meet, and nothing in
/// it that means something in a ref.
pub fn good_id(id: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    if (8..=40).contains(&id.len()) && id.chars().all(plain) {
        return Ok(());
    }
    let why = "must be 8 to 40 lowercase letters and digits";
    Err(Error::bad_input("id", why))
}

/// The files of a message: refs into the tree, and blobs with their names.
fn files(message: &mut Record, fields: &Fields) -> Result<()> {
    let (refs, blobs) = (list(fields, "files"), list(fields, "blobs"));
    if refs.len() + blobs.len() > FILES {
        let why = format!("are more than {FILES}");
        return Err(Error::bad_input("files", why));
    }
    if refs.iter().any(|r| !r.starts_with("node:")) {
        return Err(Error::bad_input("files", "must be refs, such as node:k29x"));
    }
    let given = fields.get("attached").and_then(Value::as_array);
    let given = given.map(Vec::as_slice).unwrap_or_default();
    if given.len() != blobs.len() {
        let why = "needs one entry with a name for each file from a device";
        return Err(Error::bad_input("attached", why));
    }
    let mut attached: Vec<Value> = Vec::new();
    for one in given {
        let name = one.get("name").and_then(Value::as_str).unwrap_or_default();
        good_name(name)?;
        let taken = |name: &str| attached.iter().any(|a| a["name"] == name);
        let mut about = json!({ "name": free_name(name, taken) });
        for size in ["bytes", "width", "height"] {
            if let Some(size_of) = one.get(size).and_then(Value::as_u64) {
                about[size] = size_of.into();
            }
        }
        attached.push(about);
    }
    set_list(message, "files", refs);
    set_list(message, "blobs", blobs);
    if !attached.is_empty() {
        message.fields.insert("attached".into(), attached.into());
    }
    Ok(())
}

/// A name that is safe as one step of a path.
pub fn good_name(name: &str) -> Result<()> {
    text::no_controls("attached", name)?;
    if name.trim().is_empty()
        || name.len() > 255
        || name.contains(['/', '\n'])
        || [".", ".."].contains(&name)
    {
        let why = format!("{:?} cannot be the name of a file", text::short(name, 40));
        return Err(Error::bad_input("attached", why));
    }
    Ok(())
}

/// `plan.pdf`, or `plan 2.pdf` if there is one already.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, format!(".{ending}")),
        _ => (name, String::new()),
    };
    let mut tries = (2..).map(|n| format!("{stem} {n}{ending}"));
    tries.find(|name| !taken(name)).unwrap_or_default()
}

fn poll(message: &mut Record, fields: &Fields, now: Time) -> Result<()> {
    if !fields.contains_key("options") {
        return Ok(());
    }
    let mut options = Vec::new();
    for option in list(fields, "options") {
        let option = text::short(&option, 200);
        text::no_controls("options", &option)?;
        if option.is_empty() || options.contains(&option) {
            return Err(Error::bad_input(
                "options",
                "must all be there and be different",
            ));
        }
        options.push(option);
    }
    if !(2..=OPTIONS).contains(&options.len()) {
        let why = format!("must be 2 to {OPTIONS}");
        return Err(Error::bad_input("options", why));
    }
    if let Some(until) = fields.get("until").and_then(Value::as_i64) {
        if until <= now {
            return Err(Error::bad_input("until", "is over already"));
        }
        message.fields.insert("until".into(), until.into());
    }
    if yes(fields, "many") {
        message.fields.insert("many".into(), true.into());
    }
    set_list(message, "options", options);
    Ok(())
}
