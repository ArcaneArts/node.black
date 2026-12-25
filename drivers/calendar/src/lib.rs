//! The calendar of node.black.
//!
//! An event is a record with what the clock says at the place it belongs to. A
//! repeating event also has a rule, and each time of it that somebody changed is
//! a record of its own. `series.rs` explains how that keeps two people from
//! losing each other's work.
//!
//! On disk a calendar is a folder of `.ics` files, one for each event.

mod acts;
mod book;
pub mod dav;
mod days;
mod edit;
mod feed;
mod ics;
mod look;
mod manifest;
mod post;
mod remind;
mod rule;
mod series;
mod take;
mod tell;
mod timing;
mod walk;
mod whole;
mod words;
mod zones;

#[cfg(test)]
mod tests;

pub use zones::Zones;

use acts::Input;
use book::Book;
use manifest::HIDDEN;
use nbk_driver::*;
use nbk_formats::{Apart, component::Components};
use series::{Own, Part, difference, is_empty};
use std::collections::BTreeMap;
use whole::{BUSY, Whole};

/// Adds the `calendar` kind.
#[derive(Debug, Clone, Default)]
pub struct Calendars {
    zones: Zones,
    files: Files,
    known: std::sync::Arc<dav::room::Known>,
}

/// What somebody may not say or do with a record, also when a device sends it and
/// no action was used.
async fn honest(cx: &Cx, me: &str, edit: &Edit, edits: &[Edit]) -> Result<()> {
    let was = |field: &str| edit.before.as_ref().map_or("", |b| b.text(field));
    let kind = edit.record().map_or("", |r| r.kind.as_str());
    // Nobody can add anything to a calendar that follows another one, so whoever
    // decides that decides for everybody.
    if kind == "feed" && cx.caller.level < Level::Admin {
        return Err(Error::NoAccess {
            needs: Level::Admin,
        });
    }
    let Some(after) = &edit.after else {
        return Ok(());
    };
    let not_me = |field: &str| !after.text(field).is_empty() && after.text(field) != me;
    // Only whoever made it private opens it again. If somebody else could undo
    // that, everybody would read what it was before.
    let hidden = edit.before.as_ref().is_some_and(|b| b.yes("private"));
    let theirs = !was("by").is_empty() && was("by") != me;
    let opens = !after.yes("private") || after.text("by") != was("by");
    if kind == "event" && hidden && theirs && opens {
        return Err(Error::NoAccess {
            needs: Level::Admin,
        });
    }
    match kind {
        // It goes out from the inbox of whoever it says it is from.
        "letter" => honestly(!not_me("by"), "by"),
        // Somebody without access answers with a file, and whoever made the event
        // takes it in.
        "answer" if not_me("user") && after.text("answer") != was("answer") => {
            let mine = made_by(cx, after.text("event"), me, edits).await?;
            honestly(mine, "user")
        }
        // Somebody here says so in an answer of their own, and not on the list.
        "guest" if !after.text("user").is_empty() => {
            let before = edit.before.as_ref();
            let new = |field: &&str| {
                let said = after.fields.get(*field);
                said.is_some() && said != before.and_then(|b| b.fields.get(*field))
            };
            let said = ["answer", "note", "some"].into_iter().find(|f| new(f));
            honestly(said.is_none(), said.unwrap_or_default())
        }
        // A later part of a series was made by whoever made the series.
        "event" if not_me("by") && after.text("by") != was("by") => {
            let part = made_by(cx, after.text("series"), after.text("by"), edits).await?;
            honestly(part, "by")
        }
        _ => Ok(()),
    }
}

/// What is private about an event stays beside it. This holds for everybody,
/// since an undo of something older would put it back in the open.
async fn discreet(cx: &Cx, edits: &[Edit]) -> Result<()> {
    let all = || edits.iter().filter_map(|e| Some((e, e.after.as_ref()?)));
    let events = all().filter(|(_, r)| r.kind == "event");
    let mut private: BTreeMap<&str, bool> = events
        .map(|(_, r)| (r.id.as_str(), r.yes("private")))
        .collect();
    for (edit, after) in all() {
        let line = match after.kind.as_str() {
            "event" => after.id.as_str(),
            "change" => after.text("series"),
            "guest" | "letter" => after.text("event"),
            _ => continue,
        };
        if !private.contains_key(line) {
            let there = cx.find("event", line).await?;
            private.insert(line, there.is_some_and(|e| e.yes("private")));
        }
        if !private[line] {
            continue;
        }
        let was = |field: &str| edit.before.as_ref().and_then(|b| b.fields.get(field));
        let new = |field: &&str| {
            let is = after.fields.get(*field).filter(|v| !is_empty(v));
            is.is_some_and(|is| Some(is) != was(field) && is != BUSY)
        };
        let whole = ["guest", "letter"].contains(&after.kind.as_str());
        let shown = match whole {
            true => (edit.before.as_ref() != Some(after)).then_some("event"),
            false => HIDDEN.into_iter().find(new),
        };
        if let Some(field) = shown {
            return Err(Error::bad_input(
                field,
                "is private, and everybody could read it there",
            ));
        }
    }
    Ok(())
}

fn honestly(it_is: bool, field: &str) -> Result<()> {
    it_is
        .then_some(())
        .ok_or_else(|| Error::bad_input(field, "must be you"))
}

/// Whether somebody made an event, before or in this same step.
async fn made_by(cx: &Cx, event: &str, user: &str, edits: &[Edit]) -> Result<bool> {
    let theirs = |r: &Record| r.kind == "event" && r.id == event && r.text("by") == user;
    if event.is_empty() {
        return Ok(false);
    }
    // What was there counts, so that nobody first makes it theirs.
    match cx.find("event", event).await? {
        Some(there) => Ok(theirs(&there)),
        None => Ok(edits.iter().filter_map(|e| e.after.as_ref()).any(theirs)),
    }
}

/// How to take a file apart.
#[derive(Debug, Clone, Default)]
struct Files(Option<Apart>);

impl Files {
    async fn parse(&self, bytes: Vec<u8>) -> Result<Components> {
        Ok(match &self.0 {
            Some(apart) => apart.calendar(bytes).await?,
            None => nbk_formats::ics::read(&bytes)?,
        })
    }
}

/// The file that holds the whole calendar.
const FILE: &str = "calendar.ics";

impl Calendars {
    /// Reads files that came from somebody else in a process of their own.
    /// Without this they are read right here, which is only for phones and tests.
    pub fn apart(mut self, apart: Apart) -> Self {
        self.files = Files(Some(apart));
        self
    }

    /// With other time zone rules than the ones it comes with.
    pub fn with_zones(mut self, zones: Zones) -> Self {
        self.zones = zones;
        self
    }

    async fn receive(&self, book: &Book<'_>, given: &Fields) -> Result<Outcome> {
        let input = Input(given);
        let blob = input
            .text("file")
            .ok_or_else(|| Error::bad_input("file", "is required"))?;
        let file = self.files.parse(book.cx.blob(blob).await?).await?;
        let post = take::Post {
            me: input.text("me"),
            sender: input.text("sender"),
        };
        take::file(book, &file, post).await
    }

    /// Goes by the rules that came with a new version of the program.
    async fn new_rules(&self, book: &Book<'_>, memo: Value) -> Result<Outcome> {
        let version = Value::from(self.zones.version());
        let mut out = Outcome {
            memo: version.clone(),
            ..Outcome::default()
        };
        if memo == version {
            return Ok(out);
        }
        let mut count = 0;
        for kind in ["event", "change"] {
            for record in book
                .cx
                .all(Query::of(kind, 0).only("zone", Is::There, Value::Null))
                .await?
            {
                let Ok(right) = self.worked_out(&record) else {
                    continue;
                };
                let changes = difference(std::slice::from_ref(&record), &[right]);
                count += usize::from(!changes.is_empty());
                out.changes.extend(changes);
            }
        }
        if count > 0 {
            let values = Fields::from_iter([("count".into(), count.into())]);
            out.activity.push(Activity::new("rules", values));
        }
        Ok(out)
    }

    /// A record with everything that follows from the rest worked out again.
    fn worked_out(&self, record: &Record) -> Result<Record> {
        if record.kind == "event" {
            let line = match record.text("series") {
                "" => &record.id,
                line => line,
            };
            return Ok(Part::read(record, &self.zones)?.record(line));
        }
        let key = record.text("key").parse()?;
        Ok(Own::read(record, &self.zones)?.record(record.text("series"), key))
    }
}

/// Whether text has something in it that nobody can see.
fn invisible(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
}

#[async_trait]
impl Driver for Calendars {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn create(&self, cx: &Cx, _input: Fields) -> Result<Outcome> {
        // Ten minutes before, and at nine in the evening before a whole day.
        let zone = Some(cx.caller.zone.clone()).filter(|z| self.zones.find(z).is_some());
        let reminder = Record::new("reminder", "all")
            .with("before", json!([10]))
            .with("days", json!([180]))
            .with("zone", zone.unwrap_or_else(|| "UTC".into()));
        let mut out = Outcome::default();
        if cx.caller.user.is_some() {
            out = out.put(reminder);
        }
        Ok(out)
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let (book, given) = (&Book::new(cx, &self.zones), &call.input);
        match (call.action.as_str(), &call.on) {
            ("look", _) => look::look(book, given).await,
            ("open", Some(event)) => look::open(book, event, given).await,
            ("busy", _) => look::busy(book, given).await,
            ("find_time", _) => look::find_time(book, given).await,
            ("understand", _) => words::understand(book, given).await,
            ("add", _) => acts::add(book, given).await,
            ("quick_add", _) => words::quick_add(book, given).await,
            ("change" | "move", Some(event)) => acts::change(book, event, given).await,
            ("remove", Some(event)) => acts::remove(book, event, given).await,
            ("invite", Some(event)) => acts::invite(book, event, given).await,
            ("uninvite", Some(event)) => acts::uninvite(book, event, given).await,
            ("answer", Some(event)) => acts::answer(book, event, given).await,
            ("remind", Some(event)) => acts::remind(book, event, given).await,
            ("reminders", _) => remind::ahead(book, given).await,
            ("remind_all", _) => acts::remind_all(book, given).await,
            ("look_like", _) => acts::look_like(cx, given).await,
            ("receive", _) => self.receive(book, given).await,
            ("envelope", Some(letter)) => post::envelope(cx, letter, given).await,
            ("save_file", _) => {
                let text = Input(given).text("text").unwrap_or_default();
                let file = self.files.parse(text.as_bytes().to_vec()).await?;
                dav::save::save(book, given, &file).await
            }
            ("remove_file", _) => dav::save::remove(book, given).await,
            ("sent", Some(letter)) => Ok(Outcome::default().say("sent", letter).remove(letter)),
            ("subscribe", _) => feed::subscribe(cx, given).await,
            ("refresh", _) => Ok(Outcome::default().wake("fetch", cx.now)),
            ("unsubscribe", _) => feed::unsubscribe(cx).await,
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    fn answers(&self, ask: &Ask) -> Option<Level> {
        dav::room::reads(ask).then_some(Level::Read)
    }

    async fn answer(&self, cx: &Cx, ask: Ask) -> Result<Answer> {
        let room = dav::room::Room::new(cx, &self.zones, &self.known, &ask)?;
        dav::answer(&room, ask).await
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        let book = &Book::new(cx, &self.zones);
        match runner {
            "remind" => remind::run(book, memo).await,
            "fetch" => feed::fetch(book, memo, &self.files).await,
            "rules" => self.new_rules(book, memo).await,
            other => Err(Error::unsupported(format!("runner {other}"))),
        }
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        let of_feed = |e: &&Edit| {
            let kind = e.record().map(|r| r.kind.as_str());
            matches!(kind, Some("event" | "change" | "guest"))
        };
        if cx.caller.user.is_some()
            && edits.iter().any(|e| of_feed(&e))
            && cx.find("feed", "feed").await?.is_some()
        {
            return Err(Error::bad_input(
                "event",
                "comes from another calendar, and can only be changed there",
            ));
        }
        if let Some(me) = &cx.caller.user {
            for edit in edits {
                honest(cx, me, edit, edits).await?;
            }
        }
        discreet(cx, edits).await?;
        for record in edits.iter().filter_map(|e| e.after.as_ref()) {
            for field in ["title", "place", "notes", "url"] {
                if invisible(record.text(field)) {
                    return Err(Error::bad_input(field, "has invisible characters in it"));
                }
            }
            match record.kind.as_str() {
                "event" => drop(Part::read(record, &self.zones)?),
                "change" => {
                    record.text("key").parse::<series::Key>()?;
                    Own::read(record, &self.zones)?;
                }
                "guest" if record.text("user").is_empty() && record.text("email").is_empty() => {
                    return Err(Error::bad_input("email", "or a user is required"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn follow(&self, _cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        let mut out = Outcome::default();
        for edit in edits {
            let Some(after) = edit
                .after
                .as_ref()
                .filter(|r| r.kind == "event" || r.kind == "change")
            else {
                continue;
            };
            let mut wanted = after.clone();
            // Somebody who only knows moments changed those. The clock follows.
            let differs = |field: &str| {
                let before = edit.before.as_ref().and_then(|b| b.fields.get(field));
                before != after.fields.get(field)
            };
            let clock = ["from", "to", "zone", "to_zone"].iter().any(|f| differs(f));
            if !clock && (differs("start") || differs("end")) {
                for (moment, field, own) in [("start", "from", "zone"), ("end", "to", "to_zone")] {
                    let Some(at) = after.number(moment) else {
                        continue;
                    };
                    let name = Some(after.text(own))
                        .filter(|n| !n.is_empty())
                        .unwrap_or(after.text("zone"));
                    let zone = self.zones.find(name).unwrap_or_else(zones::Zone::utc);
                    wanted
                        .fields
                        .insert(field.into(), zone.clock(at).to_string().into());
                }
            }
            let right = self.worked_out(&wanted)?;
            out.changes
                .extend(difference(std::slice::from_ref(after), &[right]));
        }
        Ok(out)
    }

    async fn list(
        &self,
        _cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        if !at.is_empty() {
            return Err(Error::not_found(at));
        }
        let whole = Thing {
            path: FILE.into(),
            what: What::File,
            bytes: None,
            changed: None,
            facts: Fields::new(),
        };
        let wanted = limit > 0 && after.is_none_or(|after| after < FILE);
        Ok(wanted.then_some(whole).into_iter().collect())
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        if at != FILE {
            return Err(Error::not_found(at));
        }
        Ok(Body::of(take::as_file(&Book::new(cx, &self.zones)).await?))
    }

    async fn export(&self, cx: &Cx, record: &Record) -> Result<File> {
        if record.kind != "event" {
            return Err(Error::unsupported(format!("a file for a {}", record.kind)));
        }
        let whole = Whole::of(&Book::new(cx, &self.zones), record).await?;
        let part = whole.series.parts.iter().position(|p| p.id == record.id);
        let part = part.ok_or_else(|| Error::not_found("this event"))?;
        let sheet = whole.sheet(part);
        let part = &sheet.series.parts[0];
        let title = part
            .fields
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Untitled");
        // Short enough for every disk, also in letters that take four bytes.
        let title: String = title
            .chars()
            .take(40)
            .map(|c| if c == '/' || c == '\\' { ' ' } else { c })
            .collect();
        let name = format!(
            "{} {} {}",
            part.timing.start().date(),
            title.trim(),
            record.id
        );
        let name = nbk_formats::safe_name(&name).unwrap_or_else(|| record.id.clone());
        Ok(File {
            name: format!("{name}.ics"),
            bytes: ics::write(&sheet, None).into_bytes(),
        })
    }

    async fn import(&self, cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
        let book = Book::new(cx, &self.zones);
        let parsed = self.files.parse(file.bytes.clone()).await?;
        match existing {
            Some(event) => take::edited(&book, &parsed, event).await,
            None => take::file(&book, &parsed, take::Post::default()).await,
        }
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(record) = item else {
            return Ok(Vec::new());
        };
        if !["event", "change", "detail"].contains(&record.kind.as_str()) {
            return Ok(Vec::new());
        }
        let mut lines: Vec<&str> = ["place", "notes", "url"]
            .iter()
            .map(|f| record.text(f))
            .collect();
        lines.extend(record.texts("tags"));
        lines.retain(|line| !line.is_empty());
        let (title, text) = (record.text("title").to_owned(), lines.join("\n"));
        if title.is_empty() && text.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![Piece {
            title,
            text,
            when: record.number("first"),
            ..Piece::default()
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let to_come = Test::any(vec![
            Test::only("last", Is::AtLeast, cx.now),
            Test::only("last", Is::Missing, Value::Null),
        ]);
        let stat = |id: &str, name: &str, count| Stat {
            id: id.into(),
            name: name.into(),
            count,
        };
        Ok(vec![
            stat(
                "to_come",
                "Events to come",
                cx.count(&Query::of("event", 0).test(to_come)).await?,
            ),
            stat(
                "waiting",
                "Invitations not sent yet",
                cx.count(&Query::of("letter", 0)).await?,
            ),
        ])
    }

    async fn health(&self, cx: &Cx) -> Result<Health> {
        let feed = cx.find("feed", "feed").await?;
        let problem = feed
            .map(|f| f.text("problem").to_owned())
            .filter(|p| !p.is_empty());
        Ok(problem.map_or(Health::Fine, |why| Health::Stuck {
            why: format!("The address this calendar follows {why}."),
            fix: Some("refresh".into()),
        }))
    }
}
