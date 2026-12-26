//! Searching, with the index that `nbk-search` keeps.
//!
//! The index asks for everything it needs through [`Reading`], which also has
//! the last word on every result. Nothing here decides who can open something:
//! that is the same place as for every other operation.

use crate::drivers::Work;
use crate::find::Found;
use crate::host::Eyes;
use crate::people::Me;
use crate::talks::{REMARK, TALK};
use crate::{Inner, Tree, hold, limit, stored};
use nbk_core::{
    Caller, Crumb, Done, Error, Hit, Hits, Level, NodeId, OnPage, Part, Result, Suggested,
    Suggestion, Time, UserId, UserName, UserState, op,
};
use nbk_driver::{
    Answer, Ask, Blob, Body, Cx, Fields, Holds, Host, Item, Outcome, Piece, Query, Record, Server,
    SignIn, Tally, Value, Wire, async_trait,
};
use nbk_search::{
    Change, Gate, Index, Moved, Moves, Names, Opened, Person, Progress, Scraped, Source, Spot,
    Touched, Viewer,
};
use nbk_store::Entry;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long to rest when there is nothing to do, or when something went wrong.
/// A change ends the first one early.
const REST: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(5);
/// How many links may lead to each other.
const LINKS: usize = 8;

impl Tree {
    /// Turns on searching, and keeps the index up to date from here on. Call it
    /// once, inside the runtime. Until the index knows everything there is,
    /// results can be missing.
    pub fn search_with(&self, index: Index) -> Result<()> {
        let again = |_| Error::refused("there is an index already");
        self.0.index.set(Arc::new(index)).map_err(again)?;
        let tree = Arc::downgrade(&self.0);
        let gone = tree.clone();
        let mut bell = self.0.live.listen();
        tokio::spawn(async move {
            loop {
                // Holds on to the tree only while it works, so that the program
                // can end.
                let Some(tree) = tree.upgrade() else { return };
                let trouble = tree.trouble.clone();
                let bite = tokio::task::spawn_blocking(move || tree.index_some());
                let rest = match bite.await {
                    Ok(Ok(progress)) if progress.waiting > 0 => continue,
                    Ok(Ok(_)) => REST,
                    // Everybody knows, and it goes on once the disk is back.
                    Ok(Err(_)) if gone.upgrade().is_none_or(|tree| tree.disk.is_gone()) => PAUSE,
                    Ok(Err(e)) => {
                        trouble(&format!("the search index is not up to date: {e}"));
                        PAUSE
                    }
                    Err(e) => {
                        trouble(&format!("the search index made a mistake: {e}"));
                        PAUSE
                    }
                };
                tokio::select! {
                    () = tokio::time::sleep(rest) => {}
                    () = bell.next(), if rest == REST => {
                        // A few changes often come together.
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        });
        Ok(())
    }

    /// How far the index is. `None` if there is none.
    pub async fn indexed(&self) -> Result<Option<Progress>> {
        self.wait(|tree, _| match tree.index.get() {
            Some(_) => tree.index_some().map(Some),
            None => Ok(None),
        })
        .await
    }
}

impl Inner {
    fn index_some(&self) -> Result<Progress> {
        self.the_index()?.work(&Reading(self))
    }

    fn the_index(&self) -> Result<&Index> {
        let none = || Error::unsupported("searching on this server");
        self.index.get().map(|index| &**index).ok_or_else(none)
    }

    pub fn search(&self, me: &Me, ask: op::Search) -> Result<Hits> {
        let index = self.the_index()?;
        let ask = nbk_search::Ask {
            text: ask.text,
            under: self.under(me, ask.under.as_ref())?,
            kind: ask.kind,
            kinds: ask.kinds,
            by: self.somebody(ask.by.as_deref())?,
            has: ask.has,
            from: ask.from,
            to: ask.to,
            ahead: ask.ahead.unwrap_or(0),
            after: ask.after,
            limit: limit(ask.limit),
        };
        let page = index.search(&Reading(self), &viewer(me), &ask)?;
        let hits = page.items.into_iter().map(|found| self.hit(me, found));
        Ok(Hits {
            items: hits.collect::<Result<_>>()?,
            next: page.next,
            reading: page.reading,
        })
    }

    /// Something that was found, with everything that is known about it here.
    fn hit(&self, me: &Me, found: nbk_search::Found) -> Result<Hit> {
        let mut at = found.r#ref;
        let (place, stored) = self.place(&at.node)?;
        let entry = self.entry(me, &place, &stored);
        let mut title = found.title;
        if let Some(Part::Record { kind, id }) = &mut at.part
            && kind == REMARK
        {
            // The conversation can be opened, and one line of it cannot.
            let remark = self.remark_of(&at.node, id)?;
            (*kind, *id) = (TALK.to_owned(), remark.text("talk").to_owned());
            title = format!("Comment on {}", entry.name);
        } else if title.is_empty() {
            title.clone_from(&entry.name);
        }
        let by = match (&at.part, found.author.parse::<NodeId>()) {
            (None, _) => entry.changed_by.as_ref().and_then(|who| who.user.clone()),
            (_, Ok(user)) => self.name_of(&user),
            _ => None,
        };
        let from = Some(found.author).filter(|from| by.is_none() && !from.is_empty());
        Ok(Hit {
            r#ref: at,
            entry,
            title,
            title_marks: found.title_marks,
            text: found.text,
            marks: found.marks,
            at: found.at,
            when: found.when,
            by,
            from,
            page: found.page.map(|(number, name)| OnPage { number, name }),
        })
    }

    fn name_of(&self, user: &UserId) -> Option<UserName> {
        let everybody = self.everybody();
        everybody.all.get(user).map(|person| person.name())
    }

    pub fn suggest(&self, me: &Me, ask: op::Suggest) -> Result<Vec<Suggestion>> {
        let index = self.the_index()?;
        let what = ask.what.unwrap_or(Suggested::All);
        let ask = nbk_search::Suggest {
            text: ask.text,
            under: self.under(me, ask.under.as_ref())?,
            kind: ask.kind,
            kinds: ask.kinds,
            folders: what == Suggested::Folders,
            nodes: what != Suggested::People,
            people: matches!(what, Suggested::All | Suggested::People),
            limit: ask.limit.unwrap_or(8),
        };
        let everybody = self.everybody();
        let suggestion = |found: nbk_search::Suggestion| {
            let id = &found.r#ref.node;
            let person = everybody.all.get(id).filter(|_| found.person);
            // It is drawn as in any list, so it needs what that takes.
            let entry = match person {
                Some(_) => None,
                None => Some(self.entry_now(me, id)?),
            };
            let (above, look, filled) = entry.map_or_else(Default::default, |entry| {
                (entry.above, entry.look, entry.filled)
            });
            Ok(Suggestion {
                user: person.map(|person| person.name()),
                r#ref: found.r#ref,
                name: found.name,
                kind: found.kind,
                look,
                filled,
                above,
                marks: found.marks,
            })
        };
        let found = index.suggest(&Reading(self), &viewer(me), &ask)?;
        found.into_iter().map(suggestion).collect()
    }

    /// The folders above something, as far up as somebody can open them.
    fn above(&self, me: &Me, id: &NodeId) -> Result<Vec<Crumb>> {
        let (place, stored) = self.place(id)?;
        Ok(self.entry(me, &place, &stored).above)
    }

    fn somebody(&self, who: Option<&str>) -> Result<Option<UserId>> {
        let found = who.map(|who| self.person(who)).transpose()?;
        Ok(found.map(|person| person.id.clone()))
    }

    /// Writes in the access log that somebody opened something, and remembers it
    /// for what they look for next.
    pub fn was_opened(&self, me: &Me, node: &NodeId, part: Option<&Part>) {
        let at = nbk_core::Ref {
            node: node.clone(),
            part: part.cloned(),
        };
        self.storage.opened(nbk_store::Opened {
            node: node.to_string(),
            item: part.map(|_| at.to_string()),
            by: me.by(None),
        });
        if let Some(index) = self.index.get().filter(|_| is_themselves(me)) {
            index.opened(me.id(), &at, me.now);
        }
    }

    /// Somebody has a node in front of them. An app reads much that nobody went to, so
    /// only it knows where a person is. This is nobody else's business, and is in no
    /// log. With only Read it changes nothing, like everything else.
    pub fn visit(&self, me: &Me, at: &Found) -> Result<Done> {
        let counts = is_themselves(me) && !me.only_looks();
        if let Some(index) = self.index.get().filter(|_| counts) {
            // Reading its contents counts already.
            let counts = at.entry.bytes.is_none();
            index.was_at(me.id(), &at.place.id, me.now, counts);
        }
        Ok(Done {})
    }
}

/// Where a person signs in, what an AI opens says nothing about what they like to open
/// themselves. Nor does what a stranger opens with a link, or a driver looks at for
/// them, or what somebody else does as them.
fn is_themselves(me: &Me) -> bool {
    let others = me.really.is_some() || me.is_link() || me.looking;
    !others && !me.beside_a_person()
}

fn viewer(me: &Me) -> Viewer {
    let limits = me.connection.as_ref().map(|connection| &connection.limits);
    Viewer {
        user: me.id().clone(),
        only: limits.and_then(|limits| limits.only.clone()),
        now: me.now,
    }
}

/// The tree, as the index asks about it.
struct Reading<'a>(&'a Inner);

impl Reading<'_> {
    fn see(&self, entry: &Entry) -> Result<Spot> {
        let tree = self.0;
        let place = tree.place_of(entry)?;
        let account = place.bag.user.as_ref();
        let gate = match account {
            Some(_) => Gate::Personal,
            None if place.limited => Gate::Limited,
            None => Gate::Open,
        };
        let has_contents = entry.bytes.is_some();
        // Something made of records changes with every one of them. That says
        // nothing about when it was made or named.
        let changed = match entry.inside.is_some() && !has_contents {
            true => entry.made,
            false => entry.changed,
        };
        let by = entry.changed_by.user.as_deref();
        Ok(Spot {
            id: place.id.clone(),
            parent: entry.parent.as_deref().map(stored::id).transpose()?,
            name: match account {
                Some(account) => account.name.clone(),
                None => entry.name.clone(),
            },
            kind: entry.kind.clone(),
            holds_nodes: place.holds_nodes,
            shares: place.shares.clone(),
            gate,
            trashed: entry.trashed.is_some(),
            changed,
            people: by.map(stored::id).transpose()?.into_iter().collect(),
            has_contents,
            has_inside: entry.inside.is_some(),
        })
    }

    fn entry(&self, node: &NodeId) -> Result<Option<Entry>> {
        match self.0.storage.entry(node.as_str()) {
            Ok(entry) => Ok(Some(entry)),
            Err(nbk_store::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(self.0.wrong(e)),
        }
    }

    /// What a text is made from in the first place, in short, and the revision of
    /// the records in the node at that moment. `None` if there is no such thing.
    fn made_from(&self, node: &NodeId, thing: Option<&Moved>) -> Result<Option<(String, i64)>> {
        let storage = &self.0.storage;
        let wrong = |e| match e {
            nbk_store::Error::NotFound { .. } => Ok(None),
            e => Err(self.0.wrong(e)),
        };
        let Some(thing) = thing else {
            let Some(entry) = self.entry(node)? else {
                return Ok(None);
            };
            let blob = match storage.contents(node.as_str()) {
                Ok(seen) => seen.it,
                Err(e) => return wrong(e),
            };
            let rev = entry.inside.unwrap_or(0);
            // The driver sees the name as well.
            let both = blob.map(|blob| format!("{}/{}", blob.id, entry.name));
            return Ok(both.map(|both| (in_short(both.as_bytes()), rev)));
        };
        let Part::Record { kind, id } = &thing.part else {
            return Ok(None);
        };
        let id = match &thing.owner {
            Some(user) => format!("{user}/{id}"),
            None => id.clone(),
        };
        let seen = match storage.record(node.as_str(), kind, &id) {
            Ok(seen) => seen,
            Err(e) => return wrong(e),
        };
        let Some(record) = seen.it else {
            return Ok(None);
        };
        let values = serde_json::to_vec(&record.fields);
        let values = values.map_err(|e| Error::broken(e.to_string()))?;
        Ok(Some((in_short(&values), seen.rev)))
    }

    /// Avatars that a record or its facts name.
    fn about(&self, scraped: &mut Scraped, record: Option<(&Record, &nbk_driver::Kind)>) {
        let everybody = self.0.everybody();
        let mut found = Vec::new();
        let mut look = |value: &Value| {
            let one = |value: &Value| value.as_str().and_then(|text| text.parse::<NodeId>().ok());
            let all = value
                .as_array()
                .map_or(std::slice::from_ref(value), Vec::as_slice);
            let known = all.iter().filter_map(one);
            found.extend(known.filter(|id| everybody.all.contains_key(id)));
        };
        if let Some((record, kind)) = record {
            let fields = kind.record(&record.kind).map(|def| def.fields.as_slice());
            for field in fields.unwrap_or_default() {
                let is_user = match &field.holds {
                    Holds::User => true,
                    Holds::Many(one) => **one == Holds::User,
                    _ => false,
                };
                if let Some(value) = record.fields.get(&field.id).filter(|_| is_user) {
                    look(value);
                }
            }
        }
        for piece in &scraped.pieces {
            piece.facts.values().for_each(&mut look);
        }
        found.sort();
        found.dedup();
        scraped.people = found;
    }

    /// A driver that is asked as nobody, by the index.
    fn as_nobody(&self, at: nbk_driver::Node, looks: Arc<Looks>) -> Cx {
        let nobody = nbk_driver::Caller {
            level: Level::Read,
            ..nbk_driver::Caller::nobody()
        };
        Cx::new(at, nobody, (self.0.clock)(), looks)
    }

    /// Whether no record of these types changed since, given as `thing@12`.
    fn unmoved<'a>(&self, node: &NodeId, kinds: impl Iterator<Item = &'a str>) -> Result<bool> {
        for (kind, rev) in kinds.filter_map(|part| part.split_once('@')) {
            let rev = rev.parse().unwrap_or(0);
            let since = self.0.storage.changed(node.as_str(), kind, rev, 1);
            if !since.map_err(|e| self.0.wrong(e))?.it.is_empty() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the names of what a driver lists are the ones that got this stamp.
    /// If it looked at no record for them, nobody knows.
    fn names_are(&self, node: &NodeId, stamp: &str) -> Result<bool> {
        Ok(!stamp.is_empty() && self.unmoved(node, stamp.split(' '))?)
    }

    /// The text of something that was said about a node or something in it. No
    /// driver knows about those.
    fn scrape_remark(
        &self,
        node: &NodeId,
        id: &str,
        thing: Option<&Moved>,
    ) -> Result<Option<Scraped>> {
        let Some((stamp, _)) = self.made_from(node, thing)? else {
            return Ok(None);
        };
        let remark = match self.0.remark_of(node, id) {
            Ok(remark) => remark,
            Err(Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(e),
        };
        let facts = [
            ("from", remark.text("user").into()),
            ("comment", true.into()),
        ];
        let mut scraped = Scraped {
            pieces: vec![Piece {
                text: plain(remark.text("text")),
                when: remark.number("at"),
                facts: Fields::from_iter(facts.map(|(name, value)| (name.to_owned(), value))),
                ..Piece::default()
            }],
            stamp,
            ..Scraped::default()
        };
        self.about(&mut scraped, None);
        let mentioned = self.0.mentioned(remark.text("text"));
        scraped.people.extend(mentioned);
        Ok(Some(scraped))
    }

    /// The last time a record changed, for one that says nothing about when it
    /// happened.
    fn changed(&self, node: &str, kind: &str, id: &str) -> Result<Option<Time>> {
        let all = self.0.storage.history(node, kind, id);
        let all = all.map_err(|e| self.0.wrong(e))?;
        Ok(all.first().map(|was| was.by.at))
    }
}

/// What somebody wrote without the signs that say how it looks and where links
/// lead.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim_start();
        let start = line.trim_start_matches(['#', '>', '-', '*', '+']);
        // Without a space after it, it is a word such as `#4`.
        words(if start.starts_with(' ') { start } else { line }, &mut out);
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out
}

fn words(line: &str, out: &mut String) {
    let mut rest = line.trim_start();
    while let Some(c) = rest.chars().next() {
        let link = rest.strip_prefix("![").or_else(|| rest.strip_prefix('['));
        let link = link.and_then(|after| {
            let (shown, after) = after.split_once("](")?;
            Some((shown, after.split_once(')')?.1))
        });
        if let Some((shown, after)) = link {
            words(shown, out);
            rest = after;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        let inside =
            out.ends_with(char::is_alphanumeric) && rest.starts_with(char::is_alphanumeric);
        // `2*3` is not how something looks.
        if !matches!(c, '*' | '`' | '~') || inside {
            out.push(c);
        }
    }
}

/// Anything in a few letters. Two that are different are the same here once in
/// more times than there will ever be records.
fn in_short(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What a driver sees while it is asked for the text of something. It keeps which
/// other records the driver looks at, because the text may have words of theirs.
struct Looks {
    eyes: Arc<Eyes>,
    /// The record it is asked about, which is no other one.
    item: Option<(String, String)>,
    kinds: Mutex<BTreeSet<String>>,
}

impl Looks {
    fn saw(&self, kind: &str) {
        let mut kinds = hold(&self.kinds);
        if !kinds.contains(kind) {
            kinds.insert(kind.to_owned());
        }
    }
}

type Answered<T> = nbk_driver::Result<T>;

/// For what has no place in a text that everybody finds, or cannot be noticed
/// when it changes.
fn not_here<T>(what: &str) -> Answered<T> {
    let what = format!("{what} while text for searching is read");
    Err(nbk_driver::Error::unsupported(what))
}

#[async_trait]
impl Host for Looks {
    async fn record(&self, node: &str, kind: &str, id: &str) -> Answered<Option<Record>> {
        let itself = self
            .item
            .as_ref()
            .is_some_and(|item| (item.0.as_str(), item.1.as_str()) == (kind, id));
        if !itself {
            self.saw(kind);
        }
        self.eyes.record(node, kind, id).await
    }
    async fn records(&self, node: &str, query: &Query) -> Answered<Vec<Record>> {
        self.saw(&query.kind);
        self.eyes.records(node, query).await
    }
    async fn everyones(&self, _: &str, _: &Query) -> Answered<Vec<(String, Record)>> {
        // It would end up in a text that others find.
        not_here("everybody's personal records")
    }
    async fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Answered<Vec<Tally>> {
        self.saw(&query.kind);
        self.eyes.tally(node, query, by, sums).await
    }
    async fn other(&self, _: &str) -> Answered<(nbk_driver::Node, Level, Arc<dyn Host>)> {
        // Somebody who can open this node may not be able to open that one.
        not_here("another node")
    }
    async fn people(&self, text: &str) -> Answered<Vec<nbk_driver::Person>> {
        self.eyes.people(text).await
    }
    async fn changed(
        &self,
        node: &str,
        kind: &str,
        after: i64,
        limit: usize,
    ) -> Answered<Vec<nbk_driver::Moved>> {
        self.saw(kind);
        self.eyes.changed(node, kind, after, limit).await
    }
    async fn save(&self, _: &str, _: Outcome) -> Answered<()> {
        not_here("saving")
    }
    async fn contents(&self, node: &str) -> Answered<Option<Body>> {
        if self.eyes.is_far_away() {
            return Ok(None);
        }
        self.eyes.contents(node).await
    }
    async fn contents_from(&self, node: &str, from: u64) -> Answered<Option<(Blob, Body)>> {
        if self.eyes.is_far_away() {
            return Ok(None);
        }
        self.eyes.contents_from(node, from).await
    }
    async fn put_blob(&self, _: &str, _: &str, _: Body) -> Answered<Blob> {
        not_here("saving bytes")
    }
    async fn blob(&self, node: &str, id: &str) -> Answered<Body> {
        self.eyes.blob(node, id).await
    }
    async fn settings(&self, node: &str) -> Answered<Value> {
        self.eyes.settings(node).await
    }
    async fn folder(&self, node: &str) -> Answered<PathBuf> {
        self.eyes.folder(node).await
    }
    async fn still(&self, node: &str, needs: Level) -> Answered<()> {
        self.eyes.still(node, needs).await
    }
    async fn secret(&self, _: &str, _: &str) -> Answered<Option<String>> {
        not_here("a secret")
    }
    async fn connect(&self, _: &str, _: &Server) -> Answered<Box<dyn Wire>> {
        not_here("another server")
    }
    async fn connect_ssh(
        &self,
        _: &str,
        _: &Server,
        _: &SignIn,
    ) -> Answered<(Box<dyn Wire>, String)> {
        not_here("another server")
    }
    async fn mac_for(&self, _: &str, _: &str, _: &str, _: &str, _: &[u8]) -> Answered<[u8; 32]> {
        not_here("a secret")
    }
    async fn lookup(&self, _: &str, _: &str, _: &str) -> Answered<Vec<String>> {
        not_here("another server")
    }
    async fn known(&self, _: &str, _: &str, _: &Value) -> Answered<Vec<nbk_driver::Known>> {
        not_here("other nodes")
    }
    async fn mac(&self, _: &str, _: &str, _: &[u8]) -> Answered<Vec<u8>> {
        not_here("a secret")
    }
    async fn key(&self, _: &str, _: &str) -> Answered<Vec<u8>> {
        not_here("a key")
    }
    async fn sign(&self, _: &str, _: &str, _: &[u8]) -> Answered<Vec<u8>> {
        not_here("a key")
    }
    async fn lent(&self, _: &str) -> Answered<(nbk_driver::Node, Arc<dyn Host>)> {
        not_here("another node")
    }
    async fn leave(&self, _: &str, _: nbk_driver::Arrival, _: Vec<u8>) -> Answered<()> {
        not_here("another node")
    }
    async fn memo(&self, _: &str, _: &str) -> Answered<Value> {
        not_here("what a runner remembers")
    }

    async fn seal(&self, _: &str, _: &str, _: &[u8]) -> Answered<String> {
        not_here("a secret")
    }
    async fn unseal(&self, _: &str, _: &str, _: &str) -> Answered<Vec<u8>> {
        not_here("a secret")
    }
    async fn fetch(&self, _: &str, _: Ask, _: Option<u64>) -> Answered<Answer> {
        not_here("another server")
    }
    fn new_id(&self) -> String {
        self.eyes.new_id()
    }
}

/// How far each type of record was read, as `{"event":12}`.
type Mark = BTreeMap<String, i64>;

impl Source for Reading<'_> {
    fn last_change(&self) -> Result<i64> {
        Ok(self.0.live.last())
    }

    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Change>> {
        let all = self.0.storage.changes(after, limit);
        let all = all.map_err(|e| self.0.wrong(e))?;
        let change = |changed: nbk_store::Changed| {
            Ok(Change {
                number: changed.number,
                node: stored::id(&changed.node)?,
                at: changed.by.at,
                what: match changed.what.as_str() {
                    "contents" => Touched::Contents,
                    "inside" => Touched::Inside,
                    _ => Touched::Node,
                },
            })
        };
        all.into_iter().map(change).collect()
    }

    fn spot(&self, node: &NodeId) -> Result<Option<Spot>> {
        self.entry(node)?.map(|entry| self.see(&entry)).transpose()
    }

    fn top(&self) -> Result<Option<Spot>> {
        self.spot(&stored::id(crate::TOP)?)
    }

    fn inside(&self, node: &NodeId, after: Option<&NodeId>, limit: usize) -> Result<Vec<Spot>> {
        let after = after.map(NodeId::as_str);
        let all = self.0.storage.all_children(node.as_str(), after, limit);
        let all = all.map_err(|e| self.0.wrong(e))?;
        all.iter().map(|entry| self.see(entry)).collect()
    }

    fn moved(&self, node: &NodeId, after: &str, limit: usize) -> Result<Moves> {
        let mut out = Moves::default();
        let mut mark: Mark = serde_json::from_str(after).unwrap_or_default();
        let entry = self.entry(node)?;
        let Some(known) = entry.and_then(|entry| self.0.drivers.find(&entry.kind)) else {
            return Ok(out);
        };
        let records = known.kind.records.iter().filter(|def| !def.closed);
        let records = records.map(|def| (def.id.as_str(), def.personal));
        // Comments are found like everything else.
        for (kind, personal) in records.chain([(REMARK, false)]) {
            let left = limit.saturating_sub(out.all.len());
            if left == 0 {
                out.more = true;
                break;
            }
            let from = mark.get(kind).copied().unwrap_or(0);
            let seen = self.0.storage.changed(node.as_str(), kind, from, left);
            let seen = seen.map_err(|e| self.0.wrong(e))?;
            let full = seen.it.len() >= left;
            out.more |= full;
            let end = match seen.it.last() {
                Some(last) if full => last.rev,
                _ => seen.rev.max(from),
            };
            mark.insert(kind.to_owned(), end);
            for moved in seen.it {
                // A personal one starts with whose it is.
                let (owner, id) = match moved.id.split_once('/') {
                    Some((owner, id)) if personal => (Some(stored::id(owner)?), id.to_owned()),
                    _ => (None, moved.id),
                };
                let kind = kind.to_owned();
                out.all.push(Moved {
                    part: Part::Record { kind, id },
                    owner,
                    gone: moved.removed,
                });
            }
        }
        let wrong = |e: serde_json::Error| Error::broken(e.to_string());
        out.mark = serde_json::to_string(&mark).map_err(wrong)?;
        Ok(out)
    }

    fn scrape(&self, node: &NodeId, thing: Option<&Moved>) -> Result<Option<Scraped>> {
        let tree = self.0;
        let Some(entry) = self.entry(node)? else {
            return Ok(None);
        };
        if let Some(Part::Record { kind, id }) = thing.map(|thing| &thing.part)
            && kind == REMARK
        {
            return self.scrape_remark(node, id, thing);
        }
        let Some(known) = tree.drivers.find(&entry.kind) else {
            return Ok(None);
        };
        // Personal records are read as their owner, and everything else as nobody.
        let owner = thing.and_then(|thing| thing.owner.as_ref());
        let me = match owner {
            Some(user) => Some(tree.me(&Caller {
                user: user.clone(),
                connection: None,
                really: None,
                zone: None,
                proved: None,
            })?),
            None => None,
        };
        let eyes: Arc<Eyes> = tree.host(&entry.id, known, me.as_ref(), false);
        let item = match thing.map(|thing| &thing.part) {
            None => Item::Contents,
            Some(Part::Record { kind, id }) => match eyes.one(kind, id)?.1 {
                Some(record) => Item::Record(record),
                None => return Ok(None),
            },
            Some(Part::Path(_)) => return Ok(None),
        };
        let at = nbk_driver::Node {
            id: entry.id.clone(),
            kind: entry.kind.clone(),
            name: entry.name.clone(),
        };
        let looks = Arc::new(Looks {
            eyes: eyes.clone(),
            item: match &item {
                Item::Record(record) => Some((record.kind.clone(), record.id.clone())),
                Item::Contents => None,
            },
            kinds: Mutex::default(),
        });
        let cx = match &me {
            Some(me) => {
                let cx = tree.context(me, at, Level::Read, eyes);
                Cx::new(cx.node, cx.caller, cx.now, looks.clone())
            }
            None => self.as_nobody(at, looks.clone()),
        };
        // Before the driver reads anything. If something changes in between, the
        // next look at it notices.
        let Some((made_from, rev)) = self.made_from(node, thing)? else {
            return Ok(None);
        };
        let asked = Work::new();
        let pieces = asked.ask(
            tree.patience,
            &known.kind.name,
            known.driver.scrape(&cx, &item),
        )?;
        let (record, text) = match &item {
            Item::Record(it) => {
                let id = match owner {
                    Some(user) => format!("{user}/{}", it.id),
                    None => it.id.clone(),
                };
                (Some((it.kind.as_str(), id)), None)
            }
            Item::Contents => (None, tree.plain_text(&entry)?),
        };
        let fields = match &item {
            Item::Record(it) => Some(&it.fields),
            Item::Contents => None,
        };
        let record = record.as_ref().map(|(kind, id)| (*kind, id.as_str()));
        tree.text_points(node, record, text.as_deref(), fields, &pieces)?;
        let needs: Vec<String> = hold(&looks.kinds).iter().cloned().collect();
        let stamp = needs
            .iter()
            .fold(made_from, |stamp, kind| format!("{stamp} {kind}@{rev}"));
        let mut scraped = Scraped {
            pieces,
            stamp,
            needs,
            ..Scraped::default()
        };
        let record = match &item {
            Item::Record(record) => Some((record, &*known.kind)),
            Item::Contents => None,
        };
        self.about(&mut scraped, record);
        if let Some((record, _)) = record
            && scraped.pieces.iter().all(|piece| piece.when.is_none())
        {
            let id = match owner {
                Some(user) => format!("{user}/{}", record.id),
                None => record.id.clone(),
            };
            scraped.changed = self.changed(&entry.id, &record.kind, &id)?;
        }
        Ok(Some(scraped))
    }

    fn names(&self, node: &NodeId, stamp: &str) -> Result<Option<Names>> {
        let tree = self.0;
        let entry = self.entry(node)?;
        let known = entry.and_then(|entry| Some((tree.drivers.find(&entry.kind)?, entry)));
        let Some((known, entry)) = known else {
            return Ok(Some(Names::default()));
        };
        if self.names_are(node, stamp)? {
            return Ok(None);
        }
        let looks = Arc::new(Looks {
            eyes: tree.host(&entry.id, known, None, false),
            item: None,
            kinds: Mutex::default(),
        });
        let at = nbk_driver::Node {
            id: entry.id.clone(),
            kind: entry.kind.clone(),
            name: entry.name.clone(),
        };
        let cx = self.as_nobody(at, looks.clone());
        let asked = Work::new();
        let all = asked.ask(tree.patience, &known.kind.name, known.driver.names(&cx))?;
        // From before the driver looked, so whatever moved since is noticed.
        let rev = entry.inside.unwrap_or(0);
        let kinds = hold(&looks.kinds);
        let stamp = kinds.iter().map(|kind| format!("{kind}@{rev}"));
        Ok(Some(Names {
            all,
            stamp: stamp.collect::<Vec<_>>().join(" "),
        }))
    }

    fn still(&self, node: &NodeId, thing: Option<&Moved>, stamp: &str) -> Result<bool> {
        if let Some(Part::Path(_)) = thing.map(|thing| &thing.part) {
            return self.names_are(node, stamp);
        }
        let mut parts = stamp.split(' ');
        let was = parts.next().unwrap_or_default();
        match self.made_from(node, thing)? {
            Some((now, _)) if now == was => {}
            _ => return Ok(false),
        }
        self.unmoved(node, parts)
    }

    fn people(&self) -> Result<Vec<Person>> {
        let everybody = self.0.everybody();
        let person = |person: &Arc<crate::people::Person>| Person {
            id: person.id.clone(),
            handle: person.handle.clone(),
            name: person.account.name.clone(),
            email: person.account.email.clone(),
            off: person.account.state == UserState::Off,
        };
        Ok(everybody.all.values().map(person).collect())
    }

    fn openings(&self, before: Time, limit: usize) -> Result<Vec<Opened>> {
        let ask = nbk_store::Ask {
            before: Some((before, 0)),
            limit,
            ..nbk_store::Ask::default()
        };
        let all = self.0.storage.openings(&ask).map_err(|e| self.0.wrong(e))?;
        let opened = |it: nbk_store::Opening| {
            let at = it
                .item
                .as_deref()
                .and_then(|at| at.parse::<nbk_core::Ref>().ok());
            Some(Opened {
                user: it.user?.parse().ok()?,
                node: it.node.parse().ok()?,
                part: at.and_then(|at| at.part),
                at: it.last,
                times: u32::try_from(it.times).unwrap_or(u32::MAX).max(1),
                been: false,
            })
        };
        Ok(all.into_iter().filter_map(opened).collect())
    }

    fn opens(&self, viewer: &Viewer, node: &NodeId) -> Result<bool> {
        let mut at = node.clone();
        for _ in 0..LINKS {
            let place = match self.0.place(&at) {
                Ok((place, _)) => place,
                Err(Error::NotFound { .. }) => return Ok(false),
                Err(e) => return Err(e),
            };
            let allowed = viewer
                .only
                .as_ref()
                .is_none_or(|only| place.up().any(|p| only.contains(&p.id)));
            let opens = place.reach(&viewer.user).here.level(viewer.now).is_some();
            if !allowed || !opens || place.up().any(|p| p.trashed.is_some()) {
                return Ok(false);
            }
            match &place.link {
                Some(link) => at = link.node.clone(),
                None => return Ok(true),
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn what_somebody_wrote_becomes_plain_words() {
        let text = "## The **plan**\n- [@Dana](node:dana), see [the _brief_](node:k29x#page/2)\n> #4 is `2*3`";
        assert_eq!(plain(text), "The plan\n@Dana, see the _brief_\n#4 is 2*3");
        assert_eq!(plain("a [ and ]( b"), "a [ and ]( b");
        assert_eq!(plain("![a boat](node:b)"), "a boat");
        assert_eq!(plain(""), "");
    }
}
