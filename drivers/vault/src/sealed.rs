//! A vault that is encrypted end to end. What arrives here was encrypted by the
//! app of whoever sent it, and this only looks after who has which key, and that
//! nothing is saved with one that is over.

use crate::entry::Parts;
use crate::{ABOUT, ENTRY, PAST, Vault, changed, input};
use nbk_driver::*;

const HOLDER: &str = "holder";
const LINK: &str = "link";
/// The longest text of each sort, in bytes. Entries were filled up before.
const LONGEST_KEY: usize = 4_000;
const LONGEST_BOX: usize = 8_000;
const LONGEST_PEOPLE: usize = 512 * 1024;
const LONGEST_PART: usize = 512 * 1024;

/// A text that is there and not longer than it should be.
fn sent<'a>(fields: &'a Fields, name: &str, most: usize) -> Result<&'a str> {
    let text = fields.get(name).and_then(Value::as_str).unwrap_or_default();
    match text.len() {
        0 => Err(Error::bad_input(name, "is missing. The app makes it")),
        long if long > most => Err(Error::bad_input(name, "is too long")),
        _ => Ok(text),
    }
}

/// A public key, as age writes one.
fn public(fields: &Fields) -> Result<&str> {
    let key = sent(fields, "key", LONGEST_KEY)?;
    let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    match key.starts_with("age1") && key.chars().all(fits) {
        true => Ok(key),
        false => Err(Error::bad_input("key", "is not a public key of age")),
    }
}

fn holder(cx: &Cx, user: &str, key: &str) -> Record {
    Record::new(HOLDER, user)
        .with("user", user)
        .with("key", key)
        .with("at", cx.now)
}

/// The person who is asking. There is always one, because a runner never proved
/// anything.
fn me(cx: &Cx) -> Result<&str> {
    let nobody = || Error::broken("nobody is asking");
    cx.caller.user.as_deref().ok_or_else(nobody)
}

/// Makes one, with the first generation of its key.
pub(crate) async fn begin(cx: &Cx, about: Record, input: &Fields) -> Result<Outcome> {
    let key = public(input)?;
    let their_box = sent(input, "box", LONGEST_BOX)?;
    let people = sent(input, "people", LONGEST_PEOPLE)?;
    let about = about.with("gen", 1).with("people", people);
    let first = holder(cx, me(cx)?, key).with("box", their_box);
    let first = first.with("gen", 1).with("had", 1);
    Ok(Outcome::default().put(about).put(first))
}

/// A new key can be taken back as long as nothing was saved with it, because
/// somebody may have sent boxes that nobody can open. The next app that saves
/// something looks again at who has to be shut out.
///
/// Whoever had a key is never forgotten that way, or nobody would know that there
/// has to be a new one once they lose access.
pub(crate) async fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    let gone = |kind: &'static str| {
        let gone = edits.iter().filter(|edit| edit.after.is_none());
        let gone = gone.filter_map(|edit| edit.before.as_ref());
        gone.filter(move |it| it.kind == kind)
    };
    let nobody = cx.caller.user.is_none();
    if nobody && gone(HOLDER).any(|it| it.number("had").is_some()) {
        return Err(Error::bad_input("user", "had a key, and still knows it"));
    }
    let Some(back) = gone(LINK).filter_map(|it| it.number("gen")).min() else {
        return Ok(());
    };
    let mut left: Vec<_> = edits.iter().filter_map(|edit| edit.after.clone()).collect();
    for kind in [ENTRY, PAST] {
        for one in cx.all(Query::of(kind, 0)).await? {
            let is_it = |edit: &&Edit| {
                let it = edit.record();
                it.is_some_and(|it| it.kind == one.kind && it.id == one.id)
            };
            if !edits.iter().any(|edit| is_it(&edit)) {
                left.push(one);
            }
        }
    }
    let needs = |it: &Record| [ENTRY, PAST].contains(&&*it.kind) && it.number("gen") >= Some(back);
    match left.iter().any(needs) {
        true => Err(Error::bad_input(
            "gen",
            "is needed for what was saved with it",
        )),
        false => Ok(()),
    }
}

impl Vault<'_> {
    fn generation(&self) -> i64 {
        self.about.number("gen").unwrap_or(1)
    }

    /// Whether what was sent goes with the key there is now. If not, somebody
    /// changed it meanwhile, and the app looks again.
    fn goes_with(&self, call: &Call) -> Result<i64> {
        if !self.is_sealed() {
            let what = "keys for a vault that is not encrypted end to end";
            return Err(Error::unsupported(what));
        }
        let now = self.generation();
        match call.input.get("gen").and_then(Value::as_i64) == Some(now) {
            true => Ok(now),
            false => Err(Error::Conflict {
                what: "the key of this vault".into(),
            }),
        }
    }

    /// Whether the list of who has a key was made from the one there is now. Two who
    /// let somebody in at the same moment would take out each other's otherwise.
    fn goes_on(&self, call: &Call) -> Result<()> {
        match input(call, "seen") == self.about.text("people") {
            true => Ok(()),
            false => Err(Error::Conflict {
                what: "who has a key".into(),
            }),
        }
    }

    /// Everything about keys that whoever opens the vault needs.
    pub(crate) async fn keys(&self) -> Result<Value> {
        let user = me(self.cx)?;
        let holders = self.cx.all(Query::of(HOLDER, 0)).await?;
        let links = self.cx.all(Query::of(LINK, 0)).await?;
        let own = holders.iter().find(|one| one.id == user);
        let has = |one: &Record| !one.text("box").is_empty();
        let shown = |one: &Record| {
            json!({
                "user": one.text("user"),
                "key": one.text("key"),
                // Whether they can open it. Their box is only for them.
                "gen": one.number("gen").filter(|_| has(one)),
                // They still know that one, whatever became of the box.
                "had": one.number("had"),
                "at": one.number("at"),
            })
        };
        Ok(json!({
            "gen": self.generation(),
            "people": self.about.text("people"),
            "me": own.map(|one| json!({
                "key": one.text("key"),
                "box": one.fields.get("box"),
                "gen": one.number("gen"),
            })),
            "holders": holders.iter().map(shown).collect::<Vec<_>>(),
            "links": links.iter().map(|one| json!({
                "gen": one.number("gen"),
                "link": one.text("link"),
            })).collect::<Vec<_>>(),
            "file": self.about.fields.get("file_key").map(|key| json!({
                "key": key,
                "box": self.about.text("file_box"),
            })),
        }))
    }

    /// Somebody who has access leaves their public key, so that whoever can open
    /// the vault can let them in. Or they opened it with its file, and bring a box
    /// for themselves.
    pub(crate) async fn knock(&self, call: &Call) -> Result<Outcome> {
        let key = public(&call.input)?;
        let user = me(self.cx)?;
        let mut next = holder(self.cx, user, key);
        let opened = call.input.get("box").is_some_and(|it| !it.is_null());
        if opened {
            let now = self.goes_with(call)?;
            next = next.with("box", sent(&call.input, "box", LONGEST_BOX)?);
            next = next.with("gen", now).with("had", now);
        } else if !self.is_sealed() {
            self.goes_with(call)?;
        }
        let there = self.cx.find(HOLDER, user).await?;
        if let Some(had) = there.as_ref().and_then(|it| it.number("had"))
            && !opened
        {
            next = next.with("had", had);
        }
        let same = |it: &Record| it.text("key") == key;
        if !opened && there.as_ref().is_some_and(same) {
            return Ok(Outcome::default());
        }
        let line = if opened { "unlocked" } else { "knocked" };
        let mut out = Outcome::default().say(line, &next).put(next);
        if !opened {
            let values = json!({ "who": user, "vault": self.cx.node.name });
            let values = values.as_object().cloned().unwrap_or_default();
            let others = self.cx.all(Query::of(HOLDER, 0)).await?;
            let others = others.iter().filter(|one| !one.text("box").is_empty());
            for one in others.filter(|one| one.id != user) {
                out.notices.push(Notice {
                    to: To::User(one.id.clone()),
                    id: "knocked".into(),
                    values: values.clone(),
                    about: None,
                    file: None,
                });
            }
        }
        Ok(out)
    }

    pub(crate) async fn let_in(&self, call: &Call) -> Result<Outcome> {
        let now = self.goes_with(call)?;
        self.goes_on(call)?;
        let user = input(call, "user");
        let there = self.cx.record(HOLDER, user).await?;
        // Whoever pressed the button compared another key.
        if there.text("key") != public(&call.input)? {
            return Err(Error::Conflict {
                what: "their key".into(),
            });
        }
        let next = Record::new(HOLDER, user)
            .with("box", sent(&call.input, "box", LONGEST_BOX)?)
            .with("gen", now)
            .with("had", now);
        let people = sent(&call.input, "people", LONGEST_PEOPLE)?;
        let about = Record::new(ABOUT, ABOUT).with("people", people);
        Ok(Outcome::default()
            .say("let_in", &next)
            .patch(next)
            .patch(about))
    }

    /// A new key, because somebody who had the one before has no access any more.
    /// Whoever gets no box has to be let in again.
    pub(crate) async fn turn(&self, call: &Call) -> Result<Outcome> {
        let next = self.goes_with(call)? + 1;
        self.goes_on(call)?;
        let boxes = call.input.get("boxes").and_then(Value::as_object);
        let boxes = boxes.ok_or_else(|| Error::bad_input("boxes", "has one for each user"))?;
        if boxes.get(me(self.cx)?).is_none() {
            let why = "has none for you, and then nobody could open it";
            return Err(Error::bad_input("boxes", why));
        }
        let link = sent(&call.input, "link", LONGEST_BOX)?;
        let link = Record::new(LINK, format!("g{next}"))
            .with("gen", next)
            .with("link", link);
        let mut about = Record::new(ABOUT, ABOUT)
            .with("gen", next)
            .with("people", sent(&call.input, "people", LONGEST_PEOPLE)?);
        if self.about.fields.contains_key("file_key") {
            about = about.with("file_box", sent(&call.input, "file_box", LONGEST_BOX)?);
        }
        let mut out = Outcome::default().say("turned", &link).put(link);
        let mut known = 0;
        for one in self.cx.all(Query::of(HOLDER, 0)).await? {
            if !boxes.contains_key(&one.id) {
                out = out.remove(&one);
                continue;
            }
            known += 1;
            let their_box = sent(boxes, &one.id, LONGEST_BOX)?;
            let patch = Record::new(HOLDER, &*one.id).with("box", their_box);
            out = out.patch(patch.with("gen", next).with("had", next));
        }
        if known != boxes.len() {
            return Err(Error::Conflict {
                what: "who has a key".into(),
            });
        }
        Ok(out.patch(about))
    }

    pub(crate) async fn keep_file(&self, call: &Call) -> Result<Outcome> {
        self.goes_with(call)?;
        self.goes_on(call)?;
        let about = Record::new(ABOUT, ABOUT)
            .with("file_key", public(&call.input)?)
            .with("file_box", sent(&call.input, "box", LONGEST_BOX)?)
            .with("people", sent(&call.input, "people", LONGEST_PEOPLE)?);
        Ok(Outcome::default().say("file", &about).patch(about))
    }

    /// Entries that the app encrypted. Whoever changes one says which version they
    /// have seen.
    pub(crate) async fn write(&self, call: &Call) -> Result<Outcome> {
        let now = self.goes_with(call)?;
        let all = call.input.get("entries").and_then(Value::as_array);
        let all = all.ok_or_else(|| Error::bad_input("entries", "is a list"))?;
        self.has_room(all.len()).await?;
        let mut out = Outcome::default();
        let (mut ids, mut new) = (Vec::new(), true);
        for one in all {
            let one = one.as_object();
            let one = one.ok_or_else(|| Error::bad_input("entries", "has things in it"))?;
            let id = sent(one, "id", 64)?;
            // They are part of what is encrypted, so the app chooses them.
            let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
            if id.len() < 16 || !id.chars().all(fits) || ids.contains(&id) {
                let why = "is not one, or is there twice";
                return Err(Error::bad_input("id", why));
            }
            ids.push(id);
            let before = self.cx.find(ENTRY, id).await?;
            let seen = one.get("seen").and_then(Value::as_str);
            if before.as_ref().map(|it| it.text("stamp")) != seen {
                return Err(changed());
            }
            new &= before.is_none();
            let parts = Parts {
                show: sent(one, "show", LONGEST_PART)?.into(),
                hide: sent(one, "hide", LONGEST_PART)?.into(),
            };
            out = self
                .save(out, id, before.as_ref(), &parts, Some(now))
                .await?;
        }
        let about = Record::new(ENTRY, "");
        Ok(match (all.is_empty(), new) {
            (true, _) => out,
            (_, true) => out.say("added", &about),
            _ => out.say("changed", &about),
        }
        .reply(json!({ "ids": ids })))
    }
}
