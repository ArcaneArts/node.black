//! What people write about things: conversations about a node, a record, words in
//! a text, or something a driver lists.
//!
//! They are records in the node they are about, of types that belong to the core.
//! So they are saved, counted, undone and logged like everything else in it. No
//! driver ever sees them.

use crate::acting::Vetted;
use crate::contents::Slowly;
use crate::drivers::{Known, Work, stored as with_ours};
use crate::faces::PICTURE;
use crate::find::Found;
use crate::passage::{self, Anchor, Compared, LONGEST};
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, hold, ids, limit};
use nbk_core::*;
use nbk_driver::{
    Activity, ActivityDef, Change, FieldDef, Fields, Holds, Is, Kind, Outcome, Query, Record,
    RecordDef, Undo, Value, json,
};
use nbk_store::By;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::ops::Range;
use std::sync::{Arc, Mutex};

/// A conversation.
pub(crate) const TALK: &str = "_talk";
/// One thing that was said in one.
pub(crate) const REMARK: &str = "_remark";
/// An emoji on one of those.
const REACTION: &str = "_reaction";

/// The longest thing somebody can say, in letters.
const LONGEST_REMARK: usize = 20_000;
/// How much of it goes with a notice.
const EXCERPT: usize = 300;

/// Where passages are, by node and conversation, with the contents that is true
/// for. A passage is looked for again only when the text is another one.
pub(crate) type Passages = Mutex<HashMap<(NodeId, String), (String, Option<Span>)>>;

/// Whether a type of record is the core's own.
pub(crate) fn is_ours(kind: &str) -> bool {
    matches!(kind, TALK | REMARK | REACTION | PICTURE)
}

/// Adds the types of record that comments are made of to a kind, and what the
/// core says about them.
pub(crate) fn with_talks(kind: &mut Kind) {
    let user = || FieldDef::new("user", "User", Holds::User);
    let talk = || {
        FieldDef::new("talk", "Conversation", Holds::Text)
            .required()
            .indexed()
    };
    let text = |id: &str| FieldDef::new(id, id, Holds::Text);
    let time = |id: &str| FieldDef::new(id, id, Holds::Time);
    let any = |id: &str| FieldDef::new(id, id, Holds::Any);
    kind.records.push(RecordDef::new(
        TALK,
        vec![
            // What comes after the node in a ref, or nothing.
            text("about"),
            any("place"),
            any("words"),
            FieldDef::new("rev", "Revision", Holds::Number),
            any("done"),
        ],
    ));
    kind.records.push(RecordDef::new(
        REMARK,
        vec![
            talk(),
            user(),
            text("through"),
            text("really"),
            time("at"),
            time("edited"),
            text("text"),
            // Everything the text points at, so that it can be found from there.
            FieldDef::new("leads", "Leads to", Holds::Many(Box::new(Holds::Node))),
        ],
    ));
    kind.records.push(RecordDef::new(
        REACTION,
        vec![talk(), text("remark"), user(), text("emoji"), time("at")],
    ));
    let blob = FieldDef::new("blob", "Picture", Holds::Blob).required();
    kind.records.push(RecordDef::new(PICTURE, vec![blob]));
    for (id, text) in [
        ("_commented", "commented"),
        ("_answered", "answered a comment"),
        ("_recommented", "changed a comment"),
        ("_uncommented", "removed a comment"),
        ("_reacted", "reacted to a comment"),
        ("_unreacted", "took back a reaction to a comment"),
        ("_resolved", "marked a comment as done"),
        ("_unresolved", "opened a comment again"),
    ] {
        kind.activity.push(ActivityDef::new(id, text));
    }
}

/// A conversation, the way storage has it.
struct Talk {
    id: String,
    about: String,
    place: Value,
    words: Option<Anchor>,
    rev: Option<Rev>,
    done: Value,
}

impl From<Record> for Talk {
    fn from(mut record: Record) -> Self {
        let mut take = |field: &str| record.fields.remove(field).unwrap_or_default();
        Self {
            about: take("about").as_str().unwrap_or_default().to_owned(),
            place: take("place"),
            words: serde_json::from_value(take("words")).ok(),
            rev: take("rev").as_i64(),
            done: take("done"),
            id: record.id,
        }
    }
}

/// What a change to a conversation does.
struct Saying {
    changes: Vec<Change>,
    /// Which line for the activity list.
    said: &'static str,
    /// The conversation it is in, for the answer.
    talk: String,
    tell: Vec<nbk_store::Tell>,
}

impl Inner {
    /// Makes a change to the conversations in a node.
    fn talk(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        work: &Work,
        mut work_out: impl FnMut(&Found) -> Result<Saying>,
    ) -> Result<String> {
        let saved = self.change(me, by, &at.place.id, None, work, |_, now, _, _| {
            if now.level < Some(Level::Write) {
                let needs = Level::Write;
                return Err(Error::NoAccess { needs });
            }
            let it = work_out(now)?;
            let nothing = it.changes.is_empty();
            let line = Activity {
                id: it.said.into(),
                by: None,
                values: Fields::new(),
            };
            Ok(Vetted {
                outcome: Outcome {
                    changes: it.changes,
                    activity: Vec::from_iter((!nothing).then_some(line)),
                    reply: json!(it.talk),
                    ..Outcome::default()
                },
                kind: self.stored_kind(now)?,
                personal: false,
                notices: vec![],
                also: it.tell,
                undo: Undo::Automatic,
                needs: None,
                goes_by: vec![],
                stand: None,
            })
        })?;
        Ok(saved.reply.as_str().unwrap_or_default().to_owned())
    }

    /// The kind of a node with everything the core adds.
    fn stored_kind(&self, at: &Found) -> Result<Arc<Kind>> {
        let known = self.drivers.get(&at.entry.kind)?;
        Ok(match known.kind.defined_by {
            None => known.stored.clone(),
            Some(_) => Arc::new(with_ours(&*self.kind_of(&at.place, &at.entry)?)),
        })
    }

    fn our_record(&self, node: &NodeId, kind: &str, id: &str) -> Result<Option<Record>> {
        let found = self.storage.record(node.as_str(), kind, id);
        Ok(found.map_err(|e| self.wrong(e))?.it)
    }

    /// Every record that a query finds, however many there are.
    fn our_records(&self, node: &NodeId, mut query: Query) -> Result<Vec<Record>> {
        query.limit = 500;
        let mut out = Vec::new();
        loop {
            let page = self.storage.records(node.as_str(), &query);
            let page = page.map_err(|e| self.wrong(e))?.it;
            let full = page.len() == query.limit;
            query.after = page.last().map(|last| query.place(last));
            out.extend(page);
            if !full {
                return Ok(out);
            }
        }
    }

    fn talk_of(&self, node: &NodeId, id: &str) -> Result<Talk> {
        let missing = || Error::not_found(format!("conversation {id}"));
        let found = self.our_record(node, TALK, id)?;
        Ok(found.ok_or_else(missing)?.into())
    }

    /// The conversation that one of our records is in, to show in its place.
    pub fn talk_with(
        &self,
        node: &NodeId,
        kind: &str,
        id: &str,
    ) -> Result<Option<(String, String)>> {
        let talk = match kind {
            TALK => Some(id.to_owned()),
            REMARK => {
                let remark = self.our_record(node, REMARK, id)?;
                remark.map(|remark| remark.text("talk").to_owned())
            }
            _ => None,
        };
        Ok(talk.map(|talk| (TALK.to_owned(), talk)))
    }

    pub fn remark_of(&self, node: &NodeId, id: &str) -> Result<Record> {
        let missing = || Error::not_found(format!("remark {id}"));
        self.our_record(node, REMARK, id)?.ok_or_else(missing)
    }

    fn remarks_in(&self, node: &NodeId, talk: &str) -> Result<Vec<Record>> {
        self.our_records(node, Query::of(REMARK, 0).only("talk", Is::Equal, talk))
    }
}

/// Looking at conversations.
impl Inner {
    pub fn comments(
        &self,
        me: &Me,
        at: &Found,
        ask: &op::Comments,
        work: &Work,
    ) -> Result<Page<Thread>> {
        let limit = limit(ask.limit);
        if let Some(Part::Record { kind, id }) = &at.part
            && kind == TALK
        {
            let items = vec![self.thread(me, at, id, work)?];
            return Ok(Page { items, next: None });
        }
        let mut query = Query::of(TALK, limit + 1);
        if at.part.is_some() {
            query = query.only("about", Is::Equal, about(at));
        }
        if !ask.resolved {
            query = query.only("done", Is::Missing, Value::Null);
        }
        query.after = ask.after.as_ref().map(|after| nbk_driver::Place {
            values: vec![],
            id: after.clone(),
        });
        let found = self.storage.records(at.place.id.as_str(), &query);
        let mut found = found.map_err(|e| self.wrong(e))?.it;
        let more = found.len() > limit;
        found.truncate(limit);
        let next = found.last().filter(|_| more).map(|last| last.id.clone());
        let talks = found.into_iter().map(Talk::from).collect();
        let items = self.threads(me, at, talks, work)?;
        Ok(Page { items, next })
    }

    fn thread(&self, me: &Me, at: &Found, id: &str, work: &Work) -> Result<Thread> {
        let talk = self.talk_of(&at.place.id, id)?;
        let missing = || Error::not_found(format!("conversation {id}"));
        let mut found = self.threads(me, at, vec![talk], work)?;
        found.pop().ok_or_else(missing)
    }

    /// Conversations with everything that was said in them, and where they are
    /// now.
    fn threads(&self, me: &Me, at: &Found, talks: Vec<Talk>, work: &Work) -> Result<Vec<Thread>> {
        if talks.is_empty() {
            return Ok(vec![]);
        }
        let node = &at.place.id;
        let named: Vec<_> = talks.iter().map(|talk| talk.id.clone()).collect();
        let in_these = |kind| Query::of(kind, 0).only("talk", Is::OneOf, named.clone());
        let mut reactions = self.our_records(node, in_these(REACTION))?;
        reactions.sort_by_key(|one| one.number("at"));
        let mut emojis: BTreeMap<String, Vec<Reaction>> = BTreeMap::new();
        for one in &reactions {
            let all = emojis.entry(one.text("remark").to_owned()).or_default();
            let Some(who) = self.who_of(one).user else {
                continue;
            };
            let emoji = one.text("emoji");
            match all.iter_mut().find(|known| known.emoji == emoji) {
                Some(known) => known.who.push(who),
                None => all.push(Reaction {
                    emoji: emoji.to_owned(),
                    who: vec![who],
                }),
            }
        }
        let mut remarks: BTreeMap<String, Vec<Remark>> = BTreeMap::new();
        for one in self.our_records(node, in_these(REMARK))? {
            let text = one.text("text");
            let outside = self.mentioned(text).into_iter();
            let outside = outside.filter(|user| !self.can_open(user, &at.place, me.now));
            let everybody = self.everybody();
            let outside = outside.filter_map(|user| everybody.all.get(&user));
            let remark = Remark {
                who: self.who_of(&one),
                at: one.number("at").unwrap_or_default(),
                edited: one.number("edited"),
                text: text.to_owned(),
                cannot_open: outside.map(|person| person.name()).collect(),
                reactions: emojis.remove(&one.id).unwrap_or_default(),
                id: one.id.clone(),
            };
            remarks
                .entry(one.text("talk").to_owned())
                .or_default()
                .push(remark);
        }
        // One that nothing is left of does not count as one.
        let talks: Vec<_> = talks
            .into_iter()
            .filter(|talk| remarks.contains_key(&talk.id))
            .collect();
        let passages = self.passages(me, at, &talks, work)?;
        let threads = talks.into_iter().zip(passages).map(|(talk, passage)| {
            let about = format!("node:{node}{}", talk.about);
            Thread {
                r#ref: about.parse().unwrap_or_else(|_| node.clone().into()),
                place: talk.place,
                passage,
                rev: talk.rev,
                remarks: remarks.remove(&talk.id).unwrap_or_default(),
                resolved: talk.done.as_object().map(|done| {
                    let mut record = Record::new(TALK, "");
                    record.fields = done.clone();
                    Resolved {
                        who: self.who_of(&record),
                        at: record.number("at").unwrap_or_default(),
                    }
                }),
                id: talk.id,
            }
        });
        Ok(threads.collect())
    }

    fn who_of(&self, record: &Record) -> Who {
        let field = |name: &str| {
            let text = record.fields.get(name).and_then(Value::as_str);
            text.map(str::to_owned)
        };
        self.who(&By {
            user: field("user"),
            through: field("through"),
            really: field("really"),
            ..By::default()
        })
    }

    /// Where the words are that each conversation is about.
    fn passages(
        &self,
        me: &Me,
        at: &Found,
        talks: &[Talk],
        work: &Work,
    ) -> Result<Vec<Option<Passage>>> {
        let node = &at.place.id;
        let mut out: Vec<Option<Passage>> = Vec::new();
        let now = self.storage.contents(node.as_str());
        let now = now.map_err(|e| self.wrong(e))?;
        let hash = now.it.as_ref().map(|blob| blob.id.clone());
        let hash = hash.unwrap_or_default();
        // Read once, and only if somebody needs them.
        let mut text: Option<Option<String>> = None;
        let mut versions: BTreeMap<Rev, Option<String>> = BTreeMap::new();
        let mut listed: BTreeMap<&str, Option<String>> = BTreeMap::new();
        for talk in talks {
            let Some(anchor) = &talk.words else {
                out.push(None);
                continue;
            };
            let passage = |at: Option<Span>, rev: Option<Rev>| Passage {
                quote: anchor.quote.clone(),
                at,
                rev,
            };
            if let Some(path) = path_in(node, &talk.about) {
                if !listed.contains_key(&*talk.about) {
                    let there = self.listed_text(me, at, &path, work);
                    listed.insert(&talk.about, there.ok().flatten());
                }
                let there = listed.get(&*talk.about).and_then(Option::as_deref);
                let found = there.and_then(|text| {
                    let found = anchor.find_by_surroundings(text)?;
                    Some(span(text, found, &anchor.quote))
                });
                out.push(Some(passage(found, None)));
                continue;
            }
            let key = (node.clone(), talk.id.clone());
            let known = hold(&self.passages).get(&key).cloned();
            if let Some((_, span)) = known.filter(|(known, _)| *known == hash) {
                out.push(Some(passage(span, Some(now.rev))));
                continue;
            }
            if text.is_none() {
                text = Some(match &now.it {
                    Some(blob) => self.blob_text(node, blob, work)?,
                    None => Some(String::new()),
                });
            }
            let Some(text) = text.as_ref().and_then(Option::as_deref) else {
                // It is no text any more, or a very long one.
                out.push(Some(passage(None, Some(now.rev))));
                continue;
            };
            let rev = talk.rev.unwrap_or_default();
            if let std::collections::btree_map::Entry::Vacant(free) = versions.entry(rev) {
                free.insert(self.version_text(me, at, rev, work)?);
            }
            let was = versions.get(&rev).and_then(Option::as_deref);
            let range = anchor.from..anchor.to;
            let was = was.filter(|was| was.get(range.clone()) == Some(&*anchor.quote));
            let found = match was {
                Some(was) => Compared::new(was, text).find(&range),
                None => anchor.find_by_surroundings(text),
            };
            let found = found.map(|found| span(text, found, &anchor.quote));
            let mut kept = hold(&self.passages);
            if kept.len() > 20_000 {
                kept.clear();
            }
            kept.insert(key, (hash.clone(), found));
            out.push(Some(passage(found, Some(now.rev))));
        }
        Ok(out)
    }

    /// A blob as text, if it is one and not too long.
    fn blob_text(
        &self,
        node: &NodeId,
        blob: &nbk_driver::Blob,
        work: &Work,
    ) -> Result<Option<String>> {
        if blob.bytes > LONGEST {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        let from = match self.bytes_of(node, blob, 0, work) {
            // Whoever wants to know what was said does not have to hear that the
            // server with the file is not there.
            Err(Error::Unavailable { .. } | Error::Conflict { .. } | Error::NotFound { .. }) => {
                return Ok(None);
            }
            from => from?,
        };
        let read = std::io::Read::read_to_end(&mut { from }, &mut bytes);
        read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
        Ok(passage::text_of(bytes))
    }

    /// The text a node had at a revision, if that was where they could open it.
    fn version_text(&self, me: &Me, at: &Found, rev: Rev, work: &Work) -> Result<Option<String>> {
        let all = self.versions_for(me, at)?;
        // The newest that is not newer.
        match all.into_iter().find(|version| version.rev <= rev) {
            Some(version) => self.blob_text(&at.place.id, &version.blob, work),
            None => Ok(None),
        }
    }

    /// The text of something a driver lists.
    fn listed_text(&self, me: &Me, at: &Found, path: &str, work: &Work) -> Result<Option<String>> {
        let known = self.drivers.get(&at.entry.kind)?;
        let cx = self.cx(me, at)?;
        let read = known.driver.read(&cx, path);
        let body = work.ask(self.patience, &known.kind.name, read)?;
        let from = Slowly {
            from: body.from,
            patience: self.patience,
            runtime: tokio::runtime::Handle::current(),
        };
        let mut bytes = Vec::new();
        let read = from.take(LONGEST + 1).read_to_end(&mut bytes);
        read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
        let short = bytes.len() as u64 <= LONGEST;
        Ok(Some(bytes).filter(|_| short).and_then(passage::text_of))
    }
}

/// What comes after the node in a ref, or nothing.
fn about(at: &Found) -> String {
    let whole = Ref::from(at.place.id.clone()).to_string();
    at.at().to_string()[whole.len()..].to_owned()
}

/// The path of something a driver lists, from what comes after the node.
fn path_in(node: &NodeId, about: &str) -> Option<String> {
    let at: Ref = format!("node:{node}{about}").parse().ok()?;
    match at.part {
        Some(Part::Path(path)) => Some(path),
        _ => None,
    }
}

fn span(text: &str, at: Range<usize>, was: &str) -> Span {
    Span {
        from: passage::from_bytes(text, at.start),
        to: passage::from_bytes(text, at.end),
        line: passage::line_of(text, at.start),
        to_line: passage::line_of(text, at.end),
        changed: text[at] != *was,
    }
}

/// Writing in conversations.
impl Inner {
    pub fn comment(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::Comment,
        work: &Work,
    ) -> Result<Thread> {
        let text = said_text(&ask.text)?;
        let thread = match &at.part {
            Some(Part::Record { kind, id }) if kind == TALK => Some(id.clone()),
            _ => ask.thread,
        };
        let known = self.drivers.get(&at.entry.kind)?;
        let start = match thread {
            Some(_) => None,
            None => Some(self.start(me, at, known, ask.place, ask.rev, work)?),
        };
        let node = &at.place.id;
        let id = self.talk(me, by, at, work, |now| {
            let mut changes = Vec::new();
            let (talk, others) = match &thread {
                Some(id) => {
                    let talk = self.talk_of(node, id)?;
                    let others = self.remarks_in(node, id)?;
                    if others.is_empty() {
                        return Err(Error::not_found(format!("conversation {id}")));
                    }
                    if !talk.done.is_null() {
                        // It is not done if there is more to say.
                        let open = Record::new(TALK, id.clone()).with("done", Value::Null);
                        changes.push(Change::Patch(open));
                    }
                    (id.clone(), others)
                }
                None => {
                    let mut talk = Record::new(TALK, ids::record(by.at)?);
                    talk.fields = start.clone().unwrap_or_default();
                    let id = talk.id.clone();
                    changes.push(Change::Put(talk));
                    (id, vec![])
                }
            };
            // They are shown in the order of their IDs.
            let last = others.iter().map(|one| one.id.as_str()).max();
            let remark_id = ids::record_after(by.at, last)?;
            let mut remark = Record::new(REMARK, remark_id.clone())
                .with("talk", talk.clone())
                .with("at", by.at)
                .with("text", text.clone())
                .with("leads", leads(&text));
            signed(&mut remark.fields, by);
            changes.push(Change::Put(remark));
            let about = match others.is_empty() {
                true => self.maker_of(now, at)?,
                false => None,
            };
            let others = others
                .iter()
                .filter_map(|one| one.text("user").parse().ok());
            let hears = Hears {
                talk: &talk,
                remark: &remark_id,
                mentioned: self.mentioned(&text),
                others: others.collect(),
                maker: about,
            };
            Ok(Saying {
                changes,
                said: match &thread {
                    None => "_commented",
                    Some(_) => "_answered",
                },
                tell: self.who_hears(me, now, &hears)?,
                talk,
            })
        })?;
        self.thread(me, at, &id, work)
    }

    /// Checks what a new conversation is about, and finds the words in it.
    fn start(
        &self,
        me: &Me,
        at: &Found,
        known: &Known,
        place: Value,
        rev: Option<Rev>,
        work: &Work,
    ) -> Result<Fields> {
        let words = passage::is_about_words(&place);
        let mut fields = Fields::new();
        let text = match &at.part {
            None => {
                let rev = rev.unwrap_or(at.entry.rev).min(at.entry.rev);
                if at.entry.bytes.is_some() {
                    fields.insert("rev".into(), rev.into());
                }
                match words {
                    true => {
                        let theirs = self.versions_for(me, at)?;
                        let sees = theirs.iter().any(|version| version.rev <= rev);
                        // The same as for reading it.
                        if !sees && self.known_since(me, &at.place)? > 0 {
                            return Err(Error::not_found("that version"));
                        }
                        self.version_text(me, at, rev, work)?
                    }
                    false => None,
                }
            }
            Some(Part::Record { kind, id }) => {
                let missing = || Error::not_found(format!("{kind} {id}"));
                let eyes = self.eyes(me, at)?;
                let shape = self.kind_of(&at.place, &at.entry)?;
                shape.record(kind).ok_or_else(missing)?;
                eyes.one(kind, id)?.1.ok_or_else(missing)?;
                if eyes.is_personal(kind) {
                    let why = "only you can see this, so nobody could answer";
                    return Err(Error::refused(why));
                }
                None
            }
            Some(Part::Path(path)) => match self.listed_text(me, at, path, work) {
                Ok(text) => text,
                Err(e) => {
                    // A folder cannot be read, and is there all the same.
                    let cx = self.cx(me, at)?;
                    let list = known.driver.list(&cx, path, None, 1);
                    let list = work.ask(self.patience, &known.kind.name, list);
                    if list.is_err() {
                        return Err(e);
                    }
                    None
                }
            },
        };
        if words && let Some(text) = text {
            let anchor = Anchor::new(&text, passage::point(&text, &place)?);
            let wrong = |e| Error::broken(format!("a passage cannot be written: {e}"));
            let anchor = serde_json::to_value(anchor).map_err(wrong)?;
            fields.insert("words".into(), anchor);
        }
        let part = about(at);
        if !part.is_empty() {
            fields.insert("about".into(), part.into());
        }
        if !place.is_null() {
            fields.insert("place".into(), place);
        }
        Ok(fields)
    }

    pub fn set_comment(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: &op::SetComment,
        work: &Work,
    ) -> Result<Done> {
        let node = &at.place.id;
        let text = ask.text.as_deref().map(said_text).transpose()?;
        self.talk(me, by, at, work, |now| {
            let remark = self.remark_of(node, &ask.id)?;
            let talk = remark.text("talk").to_owned();
            let theirs = remark.text("user") == me.id().as_str();
            let mut out = Saying {
                changes: vec![],
                said: "_recommented",
                talk: talk.clone(),
                tell: vec![],
            };
            let Some(text) = &text else {
                if !theirs && now.level < Some(Level::Admin) {
                    let needs = Level::Admin;
                    return Err(Error::NoAccess { needs });
                }
                out.said = "_uncommented";
                let last = self.remarks_in(node, &talk)?.len() <= 1;
                let gone = match last {
                    true => Query::of(REACTION, 0).only("talk", Is::Equal, &*talk),
                    false => Query::of(REACTION, 0).only("talk", Is::Equal, &*talk).only(
                        "remark",
                        Is::Equal,
                        &*ask.id,
                    ),
                };
                let mut gone = self.our_records(node, gone)?;
                gone.push(remark);
                if last {
                    gone.extend(self.our_record(node, TALK, &talk)?);
                }
                let remove = |record: Record| Change::Remove {
                    kind: record.kind,
                    id: record.id,
                };
                out.changes = gone.into_iter().map(remove).collect();
                return Ok(out);
            };
            if !theirs {
                let why = "only whoever wrote it can change it";
                return Err(Error::refused(why));
            }
            if remark.text("text") == text {
                return Ok(out);
            }
            let patch = Record::new(REMARK, ask.id.clone())
                .with("text", text.clone())
                .with("leads", leads(text))
                .with("edited", by.at);
            out.changes.push(Change::Patch(patch));
            // Only those who were not in it before hear of it.
            let before = self.mentioned(remark.text("text"));
            let mentioned = self.mentioned(text);
            let hears = Hears {
                talk: &talk,
                remark: &ask.id,
                mentioned: mentioned.difference(&before).cloned().collect(),
                others: BTreeSet::new(),
                maker: None,
            };
            out.tell = self.who_hears(me, now, &hears)?;
            Ok(out)
        })?;
        Ok(Done {})
    }

    pub fn react(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: &op::React,
        work: &Work,
    ) -> Result<Thread> {
        let odd = |c: char| c.is_whitespace() || c.is_control() || c.is_ascii_alphabetic();
        let fits = !ask.emoji.is_empty() && ask.emoji.len() <= 64 && !ask.emoji.contains(odd);
        // One from before this rule can still be taken away.
        if !fits || ask.on && !crate::look::is_emoji(&ask.emoji) {
            return Err(Error::bad_input("emoji", "must be one emoji"));
        }
        let node = &at.place.id;
        let id = self.talk(me, by, at, work, |_| {
            let remark = self.remark_of(node, &ask.id)?;
            let talk = remark.text("talk").to_owned();
            // One of each from everybody.
            let key = format!("{}/{}/{}", ask.id, me.id(), ask.emoji);
            let there = self.our_record(node, REACTION, &key)?.is_some();
            let change = match ask.on {
                true => Change::Put(
                    Record::new(REACTION, key)
                        .with("talk", talk.clone())
                        .with("remark", ask.id.clone())
                        .with("user", me.id().as_str())
                        .with("emoji", ask.emoji.clone())
                        .with("at", by.at),
                ),
                false => Change::Remove {
                    kind: REACTION.into(),
                    id: key,
                },
            };
            Ok(Saying {
                changes: Vec::from_iter((there != ask.on).then_some(change)),
                said: if ask.on { "_reacted" } else { "_unreacted" },
                talk,
                tell: vec![],
            })
        })?;
        self.thread(me, at, &id, work)
    }

    pub fn resolve(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: &op::Resolve,
        work: &Work,
    ) -> Result<Thread> {
        let node = &at.place.id;
        let id = self.talk(me, by, at, work, |_| {
            let talk = self.talk_of(node, &ask.thread)?;
            let mut done = Fields::from_iter([("at".to_owned(), by.at.into())]);
            signed(&mut done, by);
            let done = if ask.on { done.into() } else { Value::Null };
            let patch = Record::new(TALK, talk.id.clone()).with("done", done);
            let differs = talk.done.is_null() == ask.on;
            Ok(Saying {
                changes: Vec::from_iter(differs.then_some(Change::Patch(patch))),
                said: if ask.on { "_resolved" } else { "_unresolved" },
                talk: talk.id,
                tell: vec![],
            })
        })?;
        self.thread(me, at, &id, work)
    }
}

fn said_text(text: &str) -> Result<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::bad_input("text", "say something"));
    }
    if text.chars().count() > LONGEST_REMARK {
        let why = format!("is too long. {LONGEST_REMARK} letters fit");
        return Err(Error::bad_input("text", why));
    }
    Ok(text.to_owned())
}

/// Writes down who does something, next to the rest of a record.
fn signed(fields: &mut Fields, by: &By) {
    for (field, value) in [
        ("user", &by.user),
        ("through", &by.through),
        ("really", &by.really),
    ] {
        if let Some(value) = value {
            fields.insert(field.into(), value.as_str().into());
        }
    }
}

/// Everything a text points at, once.
fn leads(text: &str) -> Vec<String> {
    let all: BTreeSet<String> = Ref::all_in(text).iter().map(Ref::to_string).collect();
    all.into_iter().collect()
}

/// Whom something that was said is for.
struct Hears<'a> {
    talk: &'a str,
    remark: &'a str,
    mentioned: BTreeSet<NodeId>,
    /// Who said something in the same conversation before.
    others: BTreeSet<NodeId>,
    /// Who made what it is about.
    maker: Option<NodeId>,
}

/// Telling people about conversations.
impl Inner {
    /// The avatars a text mentions.
    pub fn mentioned(&self, text: &str) -> BTreeSet<NodeId> {
        let everybody = self.everybody();
        let all = Ref::all_in(text).into_iter();
        let all = all.filter(|at| at.part.is_none() && everybody.all.contains_key(&at.node));
        all.map(|at| at.node).collect()
    }

    fn can_open(&self, user: &NodeId, place: &Place, now: Time) -> bool {
        let everybody = self.everybody();
        let person = everybody.all.get(user);
        person.is_some_and(|person| person.account.state != UserState::Off)
            && place.reach(user).here.level(now).is_some()
    }

    /// Works out who is told about something that was said. Each person once, for
    /// the best reason there is.
    fn who_hears(&self, me: &Me, now: &Found, it: &Hears) -> Result<Vec<nbk_store::Tell>> {
        let mut out: Vec<nbk_store::Tell> = Vec::new();
        let mentioned = it
            .mentioned
            .iter()
            .map(|user| (user, true, "mentioned you"));
        let in_it = "wrote in a conversation you are in";
        let others = it.others.iter().map(|user| (user, true, in_it));
        let maker = it.maker.iter().map(|user| (user, false, "commented"));
        for (user, personal, text) in mentioned.chain(others).chain(maker) {
            let doer = me.did() == Some(user);
            let everybody = self.everybody();
            let person = everybody.all.get(user);
            let on = person.is_some_and(|person| person.account.state == UserState::On);
            if doer
                || !on
                || out.iter().any(|tell| tell.user == user.as_str())
                || !self.can_open(user, &now.place, me.now)
                || !self.gets_through(user, &now.place, personal)?
            {
                continue;
            }
            let (what, group) = match text {
                "mentioned you" => (NoticeKind::Mentioned, "mention"),
                _ => (NoticeKind::Commented, "talk"),
            };
            // What was said is looked up when somebody looks at the notice. So it
            // is never shown to somebody who cannot open the node any more, or
            // after it was removed.
            let values = json!({ "remark": it.remark });
            let mut tell = self.core_tells(what, user, text, values)?;
            tell.value["about"] = format!("#{TALK}/{}", it.talk).into();
            tell.group = Some(format!("{group} {}", it.talk));
            out.push(tell);
        }
        Ok(out)
    }

    /// Adds what was said to a notice about it, if whoever looks at it can open
    /// the node.
    pub fn with_what_was_said(&self, node: &NodeId, open: bool, values: &mut Fields) {
        let Some(id) = values.remove("remark").filter(|_| open) else {
            return;
        };
        let remark = self.remark_of(node, id.as_str().unwrap_or_default());
        if let Ok(remark) = remark {
            let mut text: String = remark.text("text").chars().take(EXCERPT + 1).collect();
            if text.chars().count() > EXCERPT {
                text.pop();
                text.push('…');
            }
            values.insert("text".into(), text.into());
        }
    }

    /// Who made what a conversation is about.
    fn maker_of(&self, now: &Found, at: &Found) -> Result<Option<NodeId>> {
        let node = now.entry.id.as_str();
        let by = match &at.part {
            // Only its driver knows, and nobody asked it.
            Some(Part::Path(_)) => None,
            Some(Part::Record { kind, id }) => {
                let all = self.storage.history(node, kind, id);
                all.map_err(|e| self.wrong(e))?.pop().map(|was| was.by)
            }
            None => self.first_change(node)?.map(|changed| changed.by),
        };
        Ok(by.and_then(|by| by.user?.parse().ok()))
    }

    /// The change that made a node. There can be very many after it, so this
    /// looks for the first one the way one looks for a word in a dictionary.
    fn first_change(&self, node: &str) -> Result<Option<nbk_store::Changed>> {
        let before = |number: Option<i64>| -> Result<Option<nbk_store::Changed>> {
            let found = self.storage.changes_of(node, number, 1);
            Ok(found.map_err(|e| self.wrong(e))?.pop())
        };
        let Some(mut first) = before(None)? else {
            return Ok(None);
        };
        // There is none at or before this number.
        let mut none = 0;
        while none + 1 < first.number {
            let middle = none + (first.number - none) / 2;
            match before(Some(middle + 1))? {
                Some(found) => first = found,
                None => none = middle,
            }
        }
        Ok(Some(first))
    }
}

/// Taking back what somebody did in a conversation.
impl Inner {
    /// Whether somebody may take back changes to these records. Nobody but its
    /// writer or an Admin decides what happens to what was said.
    ///
    /// `Err` has whoever is in the way: they answered to what would be gone.
    pub fn may_unsay(
        &self,
        me: &Me,
        at: &Found,
        by: &[&By],
        gone: &[(String, String)],
    ) -> Result<std::result::Result<bool, By>> {
        let theirs = |by: &&By| by.user.as_deref() == Some(me.id().as_str());
        if at.level < Some(Level::Admin) && !by.iter().all(theirs) {
            return Ok(Ok(false));
        }
        for (_, talk) in gone.iter().filter(|(kind, _)| kind == TALK) {
            for remark in self.remarks_in(&at.place.id, talk)? {
                let goes = |(kind, id): &(String, String)| kind == REMARK && *id == remark.id;
                if !gone.iter().any(goes) {
                    let field = |name| Some(remark.text(name).to_owned()).filter(|t| !t.is_empty());
                    return Ok(Err(By {
                        user: field("user"),
                        through: field("through"),
                        really: field("really"),
                        at: remark.number("at").unwrap_or_default(),
                        ..By::default()
                    }));
                }
            }
        }
        Ok(Ok(true))
    }
}
