//! A vault: passwords, passkeys, authenticator codes and environment variables.
//!
//! `docs/VAULT.md` says what it protects against and how. In short: every record
//! is closed, so the actions here are the only way in and out. What people wrote
//! is sealed with the key of the server before it goes into one. And everything
//! but the first public key asks who somebody is, unless there are only variables.
//!
//! In a vault that is encrypted end to end, the same two parts of an entry arrive
//! encrypted already. This driver keeps them and cannot read them.

mod code;
mod entry;
mod env;
mod manifest;
mod sealed;

use code::Codes;
use entry::{Entry, Parts, Sort};
use nbk_driver::*;
use std::time::Duration;

/// The one record about the vault itself.
const ABOUT: &str = "about";
const ENTRY: &str = "entry";
const PAST: &str = "past";
/// Not again for so many seconds, at least and at most.
const SHORTEST: i64 = 60;
const LONGEST: i64 = 60 * 60;
/// How many entries there can be, and how many of them in one request.
const MOST: usize = 10_000;
const MOST_AT_ONCE: usize = 2_000;
/// So many earlier versions of an entry are kept.
const KEPT: usize = 50;
/// With more than this, the log says that all of it was exported.
const MOST_LINES: usize = 200;

/// Adds the `vault` kind.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vaults;

/// The vault that a call is about.
pub(crate) struct Vault<'a> {
    cx: &'a Cx,
    about: Record,
}

fn input<'a>(call: &'a Call, name: &str) -> &'a str {
    let value = call.input.get(name).and_then(Value::as_str);
    value.unwrap_or_default()
}

/// How somebody wants to be asked again, in seconds.
fn within(input: &Fields) -> Result<Option<i64>> {
    let Some(value) = input.get("within").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let seconds = value.as_i64().filter(|n| (SHORTEST..=LONGEST).contains(n));
    let why = "is between 60 seconds and an hour";
    seconds
        .map(Some)
        .ok_or_else(|| Error::bad_input("within", why))
}

/// Where a part of an entry belongs. It opens nowhere else.
fn place(entry: &str, part: &str) -> String {
    format!("{ENTRY}/{entry}/{part}")
}

impl<'a> Vault<'a> {
    async fn of(cx: &'a Cx) -> Result<Self> {
        let about = cx.record(ABOUT, ABOUT).await?;
        Ok(Self { cx, about })
    }

    fn is_sealed(&self) -> bool {
        self.about.yes("sealed")
    }

    fn asks(&self) -> bool {
        // One that says nothing asks.
        self.about.fields.get("asks") != Some(&Value::Bool(false))
    }

    fn window(&self) -> i64 {
        let within = self.about.number("within").unwrap_or(SHORTEST);
        within.clamp(SHORTEST, LONGEST)
    }

    /// Whoever is asking showed who they are not long ago.
    fn proved(&self) -> Result<()> {
        let seconds = u64::try_from(self.window()).unwrap_or(60);
        self.cx.proved(Duration::from_secs(seconds))
    }

    /// The same, if this vault asks for it.
    fn may(&self) -> Result<()> {
        match self.asks() {
            true => self.proved(),
            false => Ok(()),
        }
    }

    /// How long that lasts, in milliseconds.
    fn left(&self) -> Option<Time> {
        let since = self.cx.caller.proved.filter(|_| self.asks())?;
        Some((since + self.window() * 1000 - self.cx.now).max(0))
    }

    fn is_ordinary(&self) -> Result<()> {
        match self.is_sealed() {
            false => Ok(()),
            true => Err(Error::unsupported(
                "this in a vault that is encrypted end to end. The server cannot read it, so the app does it",
            )),
        }
    }

    /// The two parts of an entry, or of an earlier version, as they were sent.
    async fn parts(&self, record: &Record, hidden: bool) -> Result<Parts> {
        let id = match record.kind.as_str() {
            PAST => record.text("entry"),
            _ => record.id.as_str(),
        };
        let open = async |part: &str| -> Result<Value> {
            let bytes = self.cx.unseal(&place(id, part), record.text(part)).await?;
            let wrong = |_| Error::broken("something here cannot be read back");
            serde_json::from_slice(&bytes).map_err(wrong)
        };
        Ok(Parts {
            show: open("show").await?,
            hide: match hidden {
                true => open("hide").await?,
                false => Value::Null,
            },
        })
    }

    async fn entry(&self, record: &Record) -> Result<Entry> {
        Entry::join(self.parts(record, true).await?)
    }

    /// An entry with new parts, and what it was as an earlier version.
    async fn save(
        &self,
        mut out: Outcome,
        id: &str,
        before: Option<&Record>,
        parts: &Parts,
        generation: Option<i64>,
    ) -> Result<Outcome> {
        let cx = self.cx;
        let mut next = Record::new(ENTRY, id)
            .with("stamp", cx.new_id())
            .with("changed", cx.now)
            .with(
                "made",
                before.and_then(|b| b.number("made")).unwrap_or(cx.now),
            );
        if let Some(user) = &cx.caller.user {
            next = next.with("by", user.as_str());
        }
        if let Some(generation) = generation {
            next = next.with("gen", generation);
        }
        for (part, value) in [("show", &parts.show), ("hide", &parts.hide)] {
            let (at, value) = (place(id, part), value.to_string());
            next = next.with(part, cx.seal(&at, value.as_bytes()).await?);
        }
        if let Some(before) = before {
            let mut was = Record::new(PAST, format!("{id}-{}", before.text("stamp")));
            for field in ["show", "hide", "gen", "stamp", "changed", "by"] {
                if let Some(value) = before.fields.get(field) {
                    was = was.with(field, value.clone());
                }
            }
            out = out.put(was.with("entry", id));
            for old in self.earlier(id).await?.iter().skip(KEPT - 1) {
                out = out.remove(old);
            }
        }
        Ok(out.put(next))
    }

    /// Earlier versions, the latest first.
    async fn earlier(&self, id: &str) -> Result<Vec<Record>> {
        let query = Query::of(PAST, 0).only("entry", Is::Equal, id);
        let mut all = self.cx.all(query).await?;
        all.sort_by_key(|past| std::cmp::Reverse((past.number("changed"), past.id.clone())));
        Ok(all)
    }

    async fn has_room(&self, more: usize) -> Result<()> {
        if more > MOST_AT_ONCE {
            let why = format!("are too many. Send {MOST_AT_ONCE} at most, and then the next");
            return Err(Error::bad_input("entries", why));
        }
        let there = self.cx.count(&Query::of(ENTRY, 0)).await?;
        if there as usize + more > MOST {
            let why = format!("do not fit. A vault has room for {MOST}");
            return Err(Error::bad_input("entries", why));
        }
        Ok(())
    }

    /// Entries about to be saved. The first one that is more than a variable makes
    /// the vault ask, and is not saved for somebody who has not shown who they are.
    fn takes(&self, out: Outcome, entries: &[Entry]) -> Result<Outcome> {
        if self.asks() || entries.iter().all(|entry| entry.sort == Sort::Variable) {
            return Ok(out);
        }
        self.proved()?;
        Ok(out.patch(Record::new(ABOUT, ABOUT).with("asks", true)))
    }

    async fn add(&self, entries: Vec<Entry>) -> Result<Outcome> {
        self.is_ordinary()?;
        self.has_room(entries.len()).await?;
        let mut out = self.takes(Outcome::default(), &entries)?;
        let mut ids = Vec::new();
        for entry in &entries {
            let id = self.cx.new_id();
            out = self.save(out, &id, None, &entry.split(), None).await?;
            ids.push(id);
        }
        let many = Record::new(ENTRY, "");
        Ok(match ids.len() {
            0 => out,
            _ => out.say("added", &many),
        }
        .reply(json!({ "ids": ids })))
    }

    async fn open(&self) -> Result<Outcome> {
        let mut entries = Vec::new();
        let every = Query::of(PAST, 0);
        let earlier = self.cx.tally(&every, Some("entry"), &[]).await?;
        for record in self.cx.all(Query::of(ENTRY, 0)).await? {
            let show = self.parts(&record, false).await?.show;
            let many = earlier.iter().find(|one| one.value == record.id.as_str());
            entries.push(json!({
                "id": record.id,
                "show": show,
                "stamp": record.text("stamp"),
                "made": record.number("made"),
                "changed": record.number("changed"),
                "by": record.fields.get("by"),
                "gen": record.number("gen"),
                "earlier": many.map_or(0, |one| one.count),
            }));
        }
        let mut reply = json!({
            "sealed": self.is_sealed(),
            "asks": self.asks(),
            "within": self.window(),
            "left": self.left(),
            "entries": entries,
        });
        if self.is_sealed() {
            reply["keys"] = self.keys().await?;
        }
        Ok(Outcome::default().opened("opened", None).reply(reply))
    }

    async fn reveal(&self, entry: &Record, call: &Call) -> Result<Outcome> {
        let past = input(call, "past");
        let record = match past {
            "" => entry.clone(),
            past => {
                let found = self.cx.find(PAST, past).await?;
                let found = found.filter(|found| found.text("entry") == entry.id);
                found.ok_or_else(|| Error::not_found("that version"))?
            }
        };
        let why = match input(call, "why") {
            "copied" => "copied",
            _ => "shown",
        };
        let out = Outcome::default().opened(why, Some(entry));
        let parts = self.parts(&record, true).await?;
        if self.is_sealed() {
            let gen_of = record.number("gen");
            return Ok(out.reply(json!({ "hide": parts.hide, "gen": gen_of })));
        }
        let entry = Entry::join(parts)?;
        let field = input(call, "field");
        let none = || Error::not_found("anything hidden by that name");
        Ok(match field {
            "all" => out.reply(json!({ "entry": entry })),
            "code" if entry.totp.is_empty() => return Err(none()),
            "code" => {
                let code = Codes::read(&entry.totp)?.at(self.cx.now);
                out.reply(json!({
                    "value": code.digits,
                    // The clock of a screen may be wrong, so this counts from now.
                    "left": code.until - self.cx.now,
                    "every": code.every,
                }))
            }
            field => out.reply(json!({ "value": entry.hidden(field).ok_or_else(none)? })),
        })
    }

    async fn past(&self, entry: &Record) -> Result<Outcome> {
        let mut all = Vec::new();
        for past in self.earlier(&entry.id).await? {
            all.push(json!({
                "id": past.id,
                "show": self.parts(&past, false).await?.show,
                "changed": past.number("changed"),
                "by": past.fields.get("by"),
                "gen": past.number("gen"),
            }));
        }
        let out = Outcome::default().opened("past", Some(entry));
        Ok(out.reply(json!({ "versions": all })))
    }

    async fn export(&self, call: &Call) -> Result<Outcome> {
        let chosen = call.input.get("entries").filter(|v| !v.is_null());
        let mut records = self.cx.all(Query::of(ENTRY, 0)).await?;
        if let Some(chosen) = chosen {
            let chosen: Vec<_> = chosen.as_array().into_iter().flatten().collect();
            records.retain(|record| chosen.iter().any(|id| **id == record.id.as_str()));
            if records.len() < chosen.len() {
                return Err(Error::not_found("one of these entries"));
            }
        }
        let mut out = Outcome::default();
        if input(call, "as") == "env" {
            self.is_ordinary()?;
            let mut all = Vec::new();
            for record in std::mem::take(&mut records) {
                // Whether it is a variable is known without looking at the rest.
                if self.parts(&record, false).await?.show["sort"] == "variable" {
                    let entry = self.entry(&record).await?;
                    all.push((record, entry));
                }
            }
            all.sort_by(|(_, a), (_, b)| (&a.section, &a.title).cmp(&(&b.section, &b.title)));
            let text = env::write(all.iter().map(|(_, it)| (&*it.title, &*it.value)));
            out = out.reply(json!({ "text": text }));
            records = all.into_iter().map(|(record, _)| record).collect();
        } else {
            let mut all = Vec::new();
            for record in &records {
                let parts = self.parts(record, true).await?;
                all.push(match self.is_sealed() {
                    true => json!({
                        "id": record.id, "gen": record.number("gen"),
                        "show": parts.show, "hide": parts.hide,
                    }),
                    false => json!({ "id": record.id, "entry": Entry::join(parts)? }),
                });
            }
            out = out.reply(json!({ "entries": all }));
        }
        // What left is in the log one by one, unless that would be all there is in
        // the log.
        if chosen.is_none() || records.len() > MOST_LINES {
            return Ok(out.opened("exported", None));
        }
        let each = |out: Outcome, record: &Record| out.opened("exported", Some(record));
        Ok(match records.is_empty() {
            true => out.opened("exported", None),
            false => records.iter().fold(out, each),
        })
    }

    async fn change(&self, record: &Record, call: &Call) -> Result<Outcome> {
        self.is_ordinary()?;
        let mut changes = call.input.clone();
        let seen = changes.remove("seen").unwrap_or_default();
        if seen
            .as_str()
            .is_some_and(|seen| seen != record.text("stamp"))
        {
            return Err(changed());
        }
        let before = self.entry(record).await?;
        let next = before.with(&changes)?;
        if next == before {
            return Ok(Outcome::default().reply(json!({ "id": record.id })));
        }
        let (out, parts) = (Outcome::default().say("changed", record), next.split());
        let out = self
            .save(out, &record.id, Some(record), &parts, None)
            .await?;
        Ok(out.reply(json!({ "id": record.id })))
    }

    /// Changes the variable with this name, or adds it.
    async fn set(&self, call: &Call) -> Result<Outcome> {
        self.is_ordinary()?;
        let (name, section) = (input(call, "name"), input(call, "section"));
        let mut changes = Fields::new();
        changes.insert("value".into(), input(call, "value").into());
        for record in self.cx.all(Query::of(ENTRY, 0)).await? {
            let show = self.parts(&record, false).await?.show;
            let there = show["section"].as_str().unwrap_or_default();
            let same = show["sort"] == "variable" && show["title"] == name;
            if same && (section.is_empty() || section == there) {
                let change = Call {
                    input: changes,
                    ..Call::default()
                };
                return self.change(&record, &change).await;
            }
        }
        let new = json!({
            "sort": "variable", "title": name, "section": section, "value": input(call, "value"),
        });
        self.add(vec![Entry::read(new)?]).await
    }

    async fn remove(&self, record: &Record, call: &Call) -> Result<Outcome> {
        let also = call.input.get("also").and_then(Value::as_array);
        let mut ids: Vec<_> = also
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        ids.push(&record.id);
        ids.sort_unstable();
        ids.dedup();
        let mut out = Outcome::default().say("removed", record);
        for id in ids {
            out = out.remove(&self.cx.record(ENTRY, id).await?);
            for past in self.earlier(id).await? {
                out = out.remove(&past);
            }
        }
        Ok(out)
    }

    fn rules(&self, call: &Call) -> Result<Outcome> {
        let mut next = Record::new(ABOUT, ABOUT);
        if let Some(within) = within(&call.input)? {
            next = next.with("within", within);
        }
        match call.input.get("ask").and_then(Value::as_bool) {
            Some(true) if !self.asks() => next = next.with("asks", true),
            Some(false) if self.asks() => {
                let why = "cannot be taken back. Make another vault for variables that anybody with access may read";
                return Err(Error::bad_input("ask", why));
            }
            _ => {}
        }
        if next.fields.is_empty() {
            return Ok(Outcome::default());
        }
        Ok(Outcome::default().say("rules", &next).patch(next))
    }
}

/// Somebody else was faster.
fn changed() -> Error {
    let what = "this entry".into();
    Error::Conflict { what }
}

#[async_trait]
impl Driver for Vaults {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        let yes = |name: &str| input.get(name).and_then(Value::as_bool);
        let sealed = yes("sealed") == Some(true);
        let asks = yes("ask").unwrap_or(true);
        if sealed && !asks {
            let why = "has to be on for one that is encrypted end to end";
            return Err(Error::bad_input("ask", why));
        }
        let about = Record::new(ABOUT, ABOUT)
            .with("sealed", sealed)
            .with("asks", asks)
            .with("within", within(&input)?.unwrap_or(SHORTEST));
        match sealed {
            false => Ok(Outcome::default().put(about)),
            true => sealed::begin(cx, about, &input).await,
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let vault = Vault::of(cx).await?;
        // Before anything else, so that no answer says more than that.
        vault.may()?;
        let missing = || Error::bad_input("on", "say which entry");
        let on = || call.on.as_ref().ok_or_else(missing);
        match call.action.as_str() {
            "open" => vault.open().await,
            "reveal" => vault.reveal(on()?, call).await,
            "past" => vault.past(on()?).await,
            "export" => vault.export(call).await,
            "add" => {
                let entry = Entry::read(Value::Object(call.input.clone()))?;
                vault.add(vec![entry]).await
            }
            "add_all" => {
                let all = call.input.get("entries").and_then(Value::as_array);
                let all = all.ok_or_else(|| Error::bad_input("entries", "is a list"))?;
                let read = |(i, one): (usize, &Value)| {
                    let which = |e| match e {
                        Error::BadInput { field, why } => {
                            Error::bad_input(format!("entries[{i}].{field}"), why)
                        }
                        e => e,
                    };
                    Entry::read(one.clone()).map_err(which)
                };
                let all: Result<Vec<_>> = all.iter().enumerate().map(read).collect();
                vault.add(all?).await
            }
            "change" => vault.change(on()?, call).await,
            "set" => vault.set(call).await,
            "remove" => vault.remove(on()?, call).await,
            "rules" => vault.rules(call),
            "knock" => vault.knock(call).await,
            "write" => vault.write(call).await,
            "let_in" => vault.let_in(call).await,
            "turn" => vault.turn(call).await,
            "keep_file" => vault.keep_file(call).await,
            other => Err(Error::unsupported(other)),
        }
    }

    /// Only undo can get here with something an action would not do.
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        // Every action asks for proof. Taking one back does not, and an AI could put
        // the password from before in the place of the one that somebody just set.
        let by = &cx.caller;
        if (by.ai || by.by_itself || by.through.is_some())
            && let Some(about) = cx.find(ABOUT, ABOUT).await?
            && (Vault { cx, about }).asks()
        {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        sealed::check(cx, edits).await
    }
}
