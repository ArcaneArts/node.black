//! Nodes that act for somebody, such as one that does something elsewhere when
//! something happens: for whom, where, and once.
//!
//! This is all the core knows about them. What they do is up to their driver,
//! and nothing a driver says is taken for granted here:
//!
//! - Somebody **stands behind** a node, for the places it names. That is kept
//!   beside the tree and not in it. So no driver can write it, no device can send
//!   it, and no undo brings it back.
//! - It counts only while everything the node goes by is exactly what it was
//!   then. That is looked up at every errand and once more right before anything
//!   is saved, and not at every change. So it does not matter how it was changed.
//! - Whoever acts is a [`Me`] like any other, with a connection that has limits.
//!   So all of it goes through the one gate that everything goes through.

use crate::acting::all;
use crate::bag::Conn;
use crate::drivers::{Known, Work};
use crate::find::Found;
use crate::people::{Me, Rights};
use crate::place::Place;
use crate::runs::runner_of;
use crate::{Inner, hold, ids, stored};
use nbk_core::*;
use nbk_driver::{
    Behind, Done as Did, Errand, Fields, FileAt, Happening, News, Ran, Record, Refused, Stand,
    Stopped, Value,
};
use nbk_store::{By, Changed, Did as Store, Entry as Stored, Keep, Was};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What storage keeps this under, by node.
const GRANT: &str = "acts";
/// What a connection starts with that is a node acting for somebody. No other
/// one has it.
pub(crate) const NODE: char = '=';
/// Between the parts of such a connection.
const THEN: char = '|';
/// How many nodes that act by themselves can be behind each other. A driver
/// should stop sooner, and say so in better words.
const ROUNDS: u32 = 16;
/// The most records of one change that a driver hears of.
const MOST: usize = 1000;
/// How many changes are looked through for one question.
const FAR: usize = 5000;

/// What a node may ask for, and nothing else. Not who has access, not accounts,
/// not what is gone for good, and nothing that is about the one who asks and not
/// about a node.
const MAY: &[&str] = &[
    "get",
    "describe",
    "list",
    "read",
    "get_record",
    "query",
    "tally",
    "comments",
    "create",
    "link",
    "move",
    "trash",
    "restore",
    "write",
    "call",
    "comment",
    "react",
    "resolve",
];

/// Somebody who stands behind a node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Grant {
    /// Whom it acts as.
    user: NodeId,
    /// Who said so. The same, unless it acts as an avatar.
    by: NodeId,
    /// The AI or script they said it through. It ends with that.
    through: Option<String>,
    at: Time,
    places: Vec<NodeId>,
    /// The links that led there, and no others.
    #[serde(default)]
    links: Vec<NodeId>,
    /// What the node went by.
    of: String,
    /// The revision of the records with that. If any of them was changed after it,
    /// also back to what it was, they have to look again.
    #[serde(default)]
    rev: Rev,
    /// Whether it went to the trash since.
    #[serde(default)]
    over: bool,
    /// The last change there was. What happened before is none of its business.
    since: i64,
    /// The change that they turned it on with. It ends when that is taken back.
    change: Option<i64>,
}

/// Which time it was that somebody turned a node on. What a run has read belongs
/// to the time it began in.
pub(crate) type Stood = (Rev, Option<i64>);

impl Grant {
    fn stood(&self) -> Stood {
        (self.rev, self.change)
    }
}

/// What a driver wants to change about who stands behind its node, once it was
/// looked at.
pub(crate) enum Standing {
    Behind(Box<Grant>),
    Down,
}

/// Who wants something done.
pub(crate) enum Asker {
    /// Whoever uses an action.
    Caller(Caller),
    /// A runner, with the time it began in.
    Runner(Option<Stood>),
}

/// One errand, the way it is written in the place of a connection:
/// `=k29x|2|ask/a1`. Everything that keeps who did something keeps this along
/// with it, and it is worked out again from there each time.
struct Way {
    node: NodeId,
    rounds: u32,
    /// The record whose writers it is limited by.
    with: Option<(String, String)>,
}

impl Way {
    fn parse(connection: &str) -> Option<Self> {
        let mut parts = connection.strip_prefix(NODE)?.splitn(3, THEN);
        let node = parts.next()?.parse().ok()?;
        let rounds = parts.next().map_or(Some(0), |n| n.parse().ok())?;
        let with = match parts.next() {
            None => None,
            Some(with) => {
                let (kind, id) = with.split_once('/')?;
                Some((kind.to_owned(), id.to_owned()))
            }
        };
        Some(Self { node, rounds, with })
    }

    fn text(&self) -> String {
        let Self { node, rounds, with } = self;
        let with = with.iter().map(|(kind, id)| format!("{THEN}{kind}/{id}"));
        format!("{NODE}{node}{THEN}{rounds}{}", with.collect::<String>())
    }
}

/// The node that acts for somebody, if this is how.
pub(crate) fn acts_as(through: Option<&str>) -> Option<NodeId> {
    Way::parse(through?).map(|way| way.node)
}

/// The node behind a change that was made for somebody.
pub(crate) fn node_of(by: &By) -> Option<NodeId> {
    by.through.as_deref()?.strip_prefix(NODE)?.parse().ok()
}

/// The request with which a wake is used up. If a node had asked for it, it says
/// how many were behind that, like every other request of such a node.
pub(crate) fn woken(by: &By, number: i64) -> String {
    let id = format!("wake-{number}");
    match by.way.as_deref().and_then(Way::parse) {
        Some(way) => request(&way.node, way.rounds, &id),
        None => id,
    }
}

/// The ID of a request that a node makes. It says how many were behind it, so
/// that whoever hears of the change knows. It does not say for whom, because the
/// next one to stand behind the node must not do the same thing twice.
fn request(node: &NodeId, rounds: u32, id: &str) -> String {
    format!("{NODE}{node}/{rounds}~{id}")
}

/// How many nodes that act by themselves are behind a change, itself included.
fn rounds_of(by: &By) -> u32 {
    if node_of(by).is_none() {
        return 0;
    }
    let request = by.request.as_deref().unwrap_or_default();
    let rounds = request.split_once('/').map(|(_, rest)| rest);
    let rounds = rounds.and_then(|rest| rest.split_once('~')?.0.parse::<u32>().ok());
    rounds.unwrap_or(0).saturating_add(1)
}

/// Everything a node goes by, in a few letters. The same records give the same
/// ones, in any order.
fn signature(mut records: Vec<Record>) -> Result<String> {
    records.sort_by(|a, b| (&a.kind, &a.id).cmp(&(&b.kind, &b.id)));
    let mut text = String::new();
    for record in &records {
        // By name, whatever order they came in.
        let fields: BTreeMap<_, _> = record.fields.iter().filter(|(_, v)| !v.is_null()).collect();
        let one = (&record.kind, &record.id, fields);
        let one = serde_json::to_string(&one);
        text += &one.map_err(|e| Error::broken(format!("a record cannot be written: {e}")))?;
        text.push('\n');
    }
    Ok(ids::hash(&text))
}

impl Inner {
    fn grant(&self, node: &NodeId) -> Result<Option<Grant>> {
        let kept = self.storage.kept(GRANT, node.as_str());
        let Some(kept) = kept.map_err(|e| self.wrong(e))? else {
            return Ok(None);
        };
        let wrong = |e| Error::broken(format!("who stands behind a node cannot be read: {e}"));
        serde_json::from_value(kept.value).map(Some).map_err(wrong)
    }

    /// Whom a job runs for that a node starts by itself: whoever stands behind it, with
    /// no more than they gave it. Nobody, if nobody does by now.
    pub fn job_for(&self, node: &NodeId) -> Result<Option<nbk_driver::JobFor>> {
        let Some(grant) = self.grant(node)? else {
            return Ok(None);
        };
        let way = Way {
            node: node.clone(),
            rounds: 0,
            with: None,
        };
        match self.acting(&grant.user, &way.text()) {
            Ok(_) => Ok(Some(nbk_driver::JobFor {
                user: grant.user.to_string(),
                through: Some(way.text()),
            })),
            Err(Error::CutOff | Error::SignedOut) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// What a node goes by right now.
    fn goes_by(&self, node: &str, known: &Known) -> Result<String> {
        let eyes = self.host(node, known, None, false);
        let mut records = Vec::new();
        for kind in &known.kind.acts_by {
            records.extend(all(&eyes, kind)?);
        }
        signature(records)
    }

    /// Looks at what a driver wants to change about who stands behind its node,
    /// before anything is saved. `after` is everything the node goes by the way it
    /// will be.
    pub fn may_stand(
        &self,
        me: &Me,
        node: &NodeId,
        stand: Stand,
        after: Vec<Record>,
    ) -> Result<Standing> {
        let (places, changes, avatar) = match stand {
            Stand::Down => return Ok(Standing::Down),
            Stand::Behind {
                places,
                changes,
                avatar,
            } => (places, changes, avatar),
        };
        if me.really.is_some() {
            // It would go on after they stopped, with everything Sam has.
            let why = "nobody can stand behind something while they act as somebody else";
            return Err(Error::refused(why));
        }
        if me.is_errand() {
            let why = "a node that acts for somebody cannot let another one do so";
            return Err(Error::refused(why));
        }
        me.may_change_own()?;
        let user = match avatar {
            None => me.id().clone(),
            Some(avatar) => {
                let person = self.person(&avatar)?;
                if !person.account.avatar {
                    let why = "only an avatar can stand in for you";
                    return Err(Error::bad_input("avatar", why));
                }
                // The same as for connecting an AI to it.
                if self.rights(me, &person.id)? != Rights::Full {
                    let needs = Level::Admin;
                    return Err(Error::NoAccess { needs });
                }
                person.id.clone()
            }
        };
        let (mut open, mut links) = (Vec::new(), Vec::new());
        for place in places {
            let target = place.parse()?;
            links.extend(self.links_from(me, &target)?);
            let at = self.find_open(me, &target, true)?;
            if at.place.id == *node {
                let why = "it cannot be one of its own places";
                return Err(Error::refused(why));
            }
            if !open.contains(&at.place.id) {
                open.push(at.place.id.clone());
            }
        }
        // Whoever it will be, and not whoever chooses them.
        let acts = match user == *me.id() {
            true => None,
            false => Some(self.myself(&user, None)?),
        };
        for place in changes {
            let at = self.find_open(me, &place.parse()?, true)?;
            let level = acts.as_ref().unwrap_or(me).level(&at.place);
            if !open.contains(&at.place.id) {
                return Err(Error::broken("it changes something in no place of its own"));
            }
            if level < Some(Level::Write) {
                let needs = Level::Write;
                return Err(Error::NoAccess { needs });
            }
        }
        let since = self.storage.last_change();
        Ok(Standing::Behind(Box::new(Grant {
            user,
            by: me.id().clone(),
            through: me.by(None).through,
            at: me.now,
            places: open,
            links,
            of: signature(after)?,
            // Known once it is saved.
            rev: 0,
            over: false,
            since: since.map_err(|e| self.wrong(e))?,
            change: None,
        })))
    }

    /// An error if anything a node goes by was changed after a revision.
    pub fn goes_by_the_same(&self, known: &Known, now: &Found, base: Rev) -> Result<()> {
        let node = now.entry.id.as_str();
        let changed = |current| Error::Conflict {
            what: now.entry.name.clone(),
            current: Some(current),
        };
        let (_, current) = self.revs_now(node)?;
        // A revision that was never there says nothing about what they saw.
        if base > current {
            return Err(changed(current));
        }
        for kind in &known.kind.acts_by {
            let moved = self.storage.changed(node, kind, base, 1);
            if !moved.map_err(|e| self.wrong(e))?.it.is_empty() {
                return Err(changed(current));
            }
        }
        Ok(())
    }

    /// Nobody stands behind a node any more, if somebody takes back the change that
    /// they turned it on with. Taking that back in turn does not turn it on again.
    pub fn not_turned_on(&self, node: &NodeId, back: &[Changed]) -> Result<()> {
        if let Some(newest) = back.iter().map(|changed| changed.number).max() {
            // Whoever turned it on with one of these may not be kept yet.
            hold(&self.listening).turned(node, newest);
        }
        let with = self.grant(node)?.and_then(|grant| grant.change);
        match back.iter().any(|changed| Some(changed.number) == with) {
            true => self.stand(node, Standing::Down, (0, None)),
            false => Ok(()),
        }
    }

    /// Keeps who stands behind a node, and with which change they said so. When
    /// this returns, nothing is saved any more for whoever did before.
    ///
    /// `rev` is the revision of the records that they said so with.
    pub fn stand(&self, node: &NodeId, standing: Standing, (rev, change): Stood) -> Result<()> {
        // Two changes are saved one after the other, and can arrive here the other
        // way round. The later one counts. Otherwise it would go on after somebody
        // turned it off.
        let _alone = self.alone();
        let before = hold(&self.listening).last_turned(node);
        let late = change.is_some_and(|change| match standing {
            Standing::Behind(_) => before >= Some(change),
            Standing::Down => before > Some(change),
        });
        let standing = match late {
            false => standing,
            true => {
                // Taken back before it got here. That turns it off, also if somebody
                // stood behind it before.
                let older = self.grant(node)?.is_some_and(|grant| grant.change < change);
                if !older {
                    return Ok(());
                }
                Standing::Down
            }
        };
        let grant = match standing {
            Standing::Behind(grant) => {
                // Somebody who was removed since must not be found here later.
                self.myself(&grant.by, grant.through.as_deref())?;
                Some(Grant {
                    rev,
                    change,
                    ..*grant
                })
            }
            Standing::Down => None,
        };
        self.keep_grant(node, grant.as_ref())?;
        let places = grant.map(|grant| grant.places);
        let mut listening = hold(&self.listening);
        listening.set(node, places.unwrap_or_default());
        if let Some(change) = change {
            listening.turned(node, change);
        }
        Ok(())
    }

    fn keep_grant(&self, node: &NodeId, grant: Option<&Grant>) -> Result<()> {
        let wrong = |e| Error::broken(format!("who stands behind a node cannot be kept: {e}"));
        let value = grant.map(serde_json::to_value);
        let value = value.transpose().map_err(wrong)?;
        let kept = self.storage.keep(vec![Keep {
            kind: GRANT.into(),
            key: node.to_string(),
            owner: Some(node.to_string()),
            value,
        }]);
        kept.map_err(|e| self.wrong(e))
    }

    /// Something is about to go to the trash, and everything in it with it. Whoever
    /// takes it out again does not say that it may go on for somebody, so that ends
    /// here. Gives what it was, in case it stays where it is.
    ///
    /// Before it does. If the program ends in between, it is still there and off.
    pub fn end_in(&self, id: &NodeId) -> Result<Vec<(NodeId, Grant)>> {
        let mut out = Vec::new();
        for node in self.all_acting()? {
            let Some(grant) = self.grant(&node)? else {
                continue;
            };
            if self.place(&node)?.0.is_in(id) {
                let over = Grant {
                    over: true,
                    ..grant.clone()
                };
                self.keep_grant(&node, Some(&over))?;
                out.push((node, grant));
            }
        }
        Ok(out)
    }

    /// It did not go there after all.
    pub fn not_ended(&self, all: Vec<(NodeId, Grant)>) -> Result<()> {
        let mut all = all.into_iter();
        all.try_for_each(|(node, grant)| self.keep_grant(&node, Some(&grant)))
    }

    /// Which time it was that somebody turned this on, if it is.
    pub fn stood(&self, node: &NodeId) -> Result<Option<Stood>> {
        Ok(self.grant(node)?.map(|grant| grant.stood()))
    }

    /// Every node of a kind that acts for somebody.
    fn all_acting(&self) -> Result<Vec<NodeId>> {
        let kinds = self.drivers.that_act();
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let (mut out, mut after) = (Vec::new(), None::<(String, String)>);
        while !kinds.is_empty() {
            let from = after
                .as_ref()
                .map(|(kind, id)| (kind.as_str(), id.as_str()));
            let page = self.storage.of_kinds(&kinds, from, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else { break };
            after = Some((last.kind.clone(), last.id.clone()));
            for entry in &page {
                out.push(stored::id(&entry.id)?);
            }
        }
        Ok(out)
    }

    /// Nothing acts for somebody who was removed, also not once they are back.
    /// Whoever calls this makes sure that nobody else changes who may do what.
    pub fn let_go(&self, user: &NodeId) -> Result<()> {
        for node in self.all_acting()? {
            let theirs = |grant: &Grant| grant.user == *user || grant.by == *user;
            if !self.grant(&node)?.is_some_and(|grant| theirs(&grant)) {
                continue;
            }
            self.keep_grant(&node, None)?;
            hold(&self.listening).set(&node, vec![]);
        }
        Ok(())
    }

    /// An error if this would change another node that acts for somebody, or take
    /// it away with the folder it is in. What it does is for people to decide.
    fn leaves_others(&self, op: &Op, at: Option<&Found>) -> Result<()> {
        let Some(at) = at.filter(|_| op.about().does == Does::Changes) else {
            return Ok(());
        };
        let refused = || {
            Err(Error::refused(
                "only a person can change something like this",
            ))
        };
        if self.drivers.acts(&at.entry.kind) {
            return refused();
        }
        if at.place.holds_nodes && matches!(op, Op::Trash(_) | Op::Restore(_) | Op::Move(_)) {
            for other in self.all_acting()? {
                if self.place(&other)?.0.is_in(&at.place.id) {
                    return refused();
                }
            }
        }
        Ok(())
    }

    /// From now on, a node hears of the places it was given.
    pub fn hears_of(&self, node: &NodeId) -> Result<()> {
        let places = self.grant(node)?.map(|grant| grant.places);
        hold(&self.listening).set(node, places.unwrap_or_default());
        Ok(())
    }

    /// Whoever a node acts for, with what is left of what they may do.
    /// [`Error::SignedOut`] if nobody stands behind it any more, and
    /// [`Error::CutOff`] if it is not what they stood behind.
    pub fn acting(&self, user: &NodeId, connection: &str) -> Result<Me> {
        let way = Way::parse(connection).ok_or(Error::SignedOut)?;
        let grant = self.grant(&way.node)?.filter(|grant| grant.user == *user);
        let grant = grant.ok_or(Error::SignedOut)?;
        let (place, entry) = match self.place(&way.node) {
            Err(Error::NotFound { .. }) => return Err(Error::SignedOut),
            found => found?,
        };
        if place.in_trash().is_some() {
            return Err(Error::SignedOut);
        }
        let known = self.drivers.get(&entry.kind)?;
        if known.kind.acts_by.is_empty() || grant.over {
            return Err(Error::CutOff);
        }
        // By revision, because somebody can change it and change it back, and a
        // driver may have looked in between. And what is there, because a file from
        // a backup may know less than it did.
        for kind in &known.kind.acts_by {
            let moved = self.storage.changed(&entry.id, kind, grant.rev, 1);
            if !moved.map_err(|e| self.wrong(e))?.it.is_empty() {
                return Err(Error::CutOff);
            }
        }
        if self.goes_by(&entry.id, known)? != grant.of {
            return Err(Error::CutOff);
        }
        let behind = self.myself(&grant.by, grant.through.as_deref())?;
        // They have to be able to open it. Whoever cannot see what it does any
        // more cannot answer for it.
        if !behind.sees(&place) {
            return Err(Error::SignedOut);
        }
        let limits = behind.connection.as_ref();
        let limits = limits.map_or(Limits::NONE, |one| one.limits.clone());
        let me = match grant.user == grant.by {
            true => behind,
            false if self.rights(&behind, &grant.user)? == Rights::Full => {
                self.myself(&grant.user, None)?
            }
            false => return Err(Error::SignedOut),
        };
        let also = match &way.with {
            None => vec![],
            Some((kind, id)) => self.writers(&way.node, kind, id)?,
        };
        let limits = Limits {
            level: limits.level.min(Level::Write),
            only: Some(self.within(&grant.places, limits.only.as_ref())?),
        };
        Ok(Me {
            caller: Caller {
                user: user.clone(),
                connection: Some(way.text()),
                really: None,
                // There is no device. It goes by the zone of the account.
                zone: None,
                // Nobody is there to show anything.
                proved: None,
            },
            connection: Some(Conn {
                id: format!("{NODE}{}", way.node),
                name: entry.name,
                kind: ConnectionKind::Ai,
                limits,
                key: String::new(),
                made_by: grant.by,
                made: grant.at,
                until: None,
                on: true,
                within: BTreeSet::new(),
            }),
            // What it does was not them. So they hear of it, it is signed with the
            // name of the node, and what goes outside waits. That is about this node
            // and not about an AI, and stays when there are only avatars (S52, A129).
            ai: true,
            rounds: way.rounds,
            links: Some(grant.links),
            also,
            ..me
        })
    }

    /// Everybody who had a hand in a record, as they are now.
    fn writers(&self, node: &NodeId, kind: &str, id: &str) -> Result<Vec<Me>> {
        let history = self.storage.history(node.as_str(), kind, id);
        let history = history.map_err(|e| self.wrong(e))?;
        let mut all: Vec<(NodeId, Option<String>)> = Vec::new();
        for was in history.iter().filter(|was| runner_of(&was.by).is_none()) {
            let user = was.by.user.as_deref().ok_or(Error::SignedOut)?;
            let mut hands = vec![(stored::id(user)?, was.by.through.clone())];
            // Whoever acted as them had a hand in it too, for as long as they may.
            if let Some(really) = &was.by.really {
                hands.push((stored::id(really)?, None));
            }
            for one in hands {
                if !all.contains(&one) {
                    all.push(one);
                }
            }
        }
        if all.is_empty() {
            // Nobody wrote it. Then nobody asked for this either.
            return Err(Error::SignedOut);
        }
        let look_up = |(user, through): (NodeId, Option<String>)| {
            // One node setting off another by hand would hide who did it.
            match through.as_deref() {
                Some(through) if through.starts_with(NODE) => Err(Error::SignedOut),
                through => self.myself(&user, through),
            }
        };
        all.into_iter().map(look_up).collect()
    }

    /// What is in some places and, if there are limits, also in one of those.
    fn within(
        &self,
        places: &[NodeId],
        only: Option<&BTreeSet<NodeId>>,
    ) -> Result<BTreeSet<NodeId>> {
        let Some(only) = only else {
            return Ok(places.iter().cloned().collect());
        };
        let mut out = BTreeSet::new();
        for (inner, outer) in places
            .iter()
            .flat_map(|place| only.iter().flat_map(move |o| [(place, o), (o, place)]))
        {
            match self.place(inner) {
                Ok((found, _)) if found.is_in(outer) => drop(out.insert(inner.clone())),
                Ok(_) | Err(Error::NotFound { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// Who a node acts for. A runner asks as of the time it began in, because what
    /// it has read since may be from before somebody turned the node on again.
    pub fn behind(&self, node: &NodeId, began: Option<Option<Stood>>) -> Result<Option<Behind>> {
        let Some(grant) = self.grant(node)? else {
            return Ok(None);
        };
        let other = began.is_some_and(|began| began != Some(grant.stood()));
        let way = Way {
            node: node.clone(),
            rounds: 0,
            with: None,
        };
        let (me, stopped) = match self.acting(&grant.user, &way.text()) {
            Ok(_) if other => (None, Some(Stopped::Changed)),
            Ok(me) => (Some(me), None),
            Err(Error::CutOff) => (None, Some(Stopped::Changed)),
            Err(Error::SignedOut) => (None, Some(Stopped::Gone)),
            Err(e) => return Err(e),
        };
        let mut closed = Vec::new();
        for id in grant.places.iter().filter(|_| me.is_some()) {
            let open = match self.place(id) {
                Ok((place, _)) => me.as_ref().is_some_and(|me| me.sees(&place)),
                Err(Error::NotFound { .. }) => false,
                Err(e) => return Err(e),
            };
            if !open {
                closed.push(format!("node:{id}"));
            }
        }
        Ok(Some(Behind {
            user: grant.user.to_string(),
            by: grant.by.to_string(),
            at: grant.at,
            places: grant.places.iter().map(|id| format!("node:{id}")).collect(),
            closed,
            stopped,
        }))
    }

    /// Does one thing in another node. `asker` is whoever uses an action, who can
    /// only look. In place of one there is the time in which a runner began, and it
    /// does this for whoever stood behind the node then.
    pub fn errand(&self, node: &NodeId, asker: Asker, errand: Errand) -> Result<Ran> {
        let runs = matches!(asker, Asker::Runner(_));
        let done = self.try_errand(node, asker, errand);
        let (error, stopped) = match done {
            Ok(ran) => return Ok(ran),
            // Nobody knows, so it can be asked again.
            Err(e @ (Error::Unavailable { .. } | Error::Conflict { .. })) => return Err(e),
            Err(Error::SignedOut) if runs => (Error::SignedOut, Some(Stopped::Gone)),
            Err(Error::CutOff) => (Error::CutOff, Some(Stopped::Changed)),
            Err(e) => (e, None),
        };
        let code = serde_json::to_value(&error).unwrap_or_default();
        let text = |of: &str| code[of].as_str().map(str::to_owned);
        Ok(Ran {
            refused: Some(Refused {
                error: text("error").unwrap_or_default(),
                field: text("field"),
                why: error.to_string(),
                stopped,
            }),
            ..Ran::default()
        })
    }

    fn try_errand(&self, node: &NodeId, asker: Asker, errand: Errand) -> Result<Ran> {
        let mut input = Value::Object(errand.input);
        let mut op = Op::parse(&errand.op, input.clone())?;
        let looks = op.about().does == Does::Looks;
        let only_looks = matches!(asker, Asker::Caller(_));
        if !MAY.contains(&op.about().id) || only_looks && !looks {
            let why = format!("a node cannot do this for somebody: {}", errand.op);
            return Err(Error::refused(why));
        }
        let me = match asker {
            Asker::Caller(asker) => Me {
                looking: true,
                ..self.me(&asker)?
            },
            Asker::Runner(began) => {
                if errand.rounds > ROUNDS {
                    return Err(Error::refused("this goes round in circles"));
                }
                let grant = self.grant(node)?.ok_or(Error::SignedOut)?;
                if began != Some(grant.stood()) {
                    return Err(Error::CutOff);
                }
                let with = match &errand.with {
                    None => None,
                    Some(with) => {
                        let wrong = || Error::broken("a record is named by its type and its ID");
                        let (kind, id) = with.split_once('/').ok_or_else(wrong)?;
                        Some((kind.to_owned(), id.to_owned()))
                    }
                };
                let way = Way {
                    node: node.clone(),
                    rounds: errand.rounds,
                    with,
                };
                self.acting(&grant.user, &way.text())?
            }
        };
        if !looks && errand.id.is_empty() {
            return Err(Error::broken(
                "an errand that changes something needs an ID",
            ));
        }
        let by = me.by((!looks).then_some(errand.id.as_str()));
        let work = Work::new();
        let answer = match self.done_before(&me, &by, &op)? {
            Some(before) => before,
            None => {
                for file in &errand.files {
                    let missing = || Error::bad_input(&file.into, "is not in the input");
                    let into = input.pointer_mut(&file.into).ok_or_else(missing)?;
                    *into = self.fetch_file(&me, file, &work)?.into();
                }
                if !errand.files.is_empty() {
                    op = Op::parse(&errand.op, input)?;
                }
                let at = self.gate(&me, &op)?;
                self.leaves_others(&op, at.as_ref())?;
                self.act(&me, &by, op, at, None, &work)?
            }
        };
        let changes = match &by.request {
            Some(request) => self.storage.changed_by_request(request),
            None => Ok(vec![]),
        };
        let changes = changes.map_err(|e| self.wrong(e))?;
        let wrong = |e| Error::broken(format!("an answer cannot be written: {e}"));
        Ok(Ran {
            answer: serde_json::to_value(&answer).map_err(wrong)?,
            made: self.made_by(&changes)?,
            changes,
            refused: None,
        })
    }

    /// The nodes and records that some changes added.
    fn made_by(&self, changes: &[i64]) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for number in changes {
            let changed = self.storage.change(*number);
            let Some(changed) = changed.map_err(|e| self.wrong(e))? else {
                continue;
            };
            let id = stored::id(&changed.node)?;
            if changed.what == "made" {
                out.push(Ref::from(id).to_string());
            } else if changed.what == "inside" && changed.only_for.is_none() {
                let (place, entry) = self.place(&id)?;
                let kind = self.kind_of(&place, &entry)?;
                let touched = self.storage.changed_in(&entry.id, changed.after);
                for (of, record, was) in touched.map_err(|e| self.wrong(e))? {
                    let open = kind.open_record(&of).is_some_and(|def| !def.personal);
                    if open && was.did == Store::Added {
                        out.push(Ref::record(id.clone(), of, record).to_string());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Reads a file where it is, so that it can be used in something else, and
    /// gives the ID of its blob. The same as somebody who opens it and uploads it
    /// again.
    fn fetch_file(&self, me: &Me, file: &FileAt, work: &Work) -> Result<String> {
        let read = op::Read {
            r#ref: file.at.parse()?,
            rev: None,
            blob: file.blob.clone(),
            r#as: None,
            from: None,
            to: None,
        };
        let ask = Op::from(read.clone());
        let missing = || Error::broken("reading nothing");
        let found = self.gate(me, &ask)?.ok_or_else(missing)?;
        let (_, bytes) = self.read(me, &found, &read, work)?;
        Ok(self.upload(me, op::Upload { label: None }, Some(bytes))?.id)
    }

    /// What happened at the places a node was given, as far as whoever stands
    /// behind it may know.
    pub fn heard_elsewhere(&self, node: &NodeId, after: Option<i64>, limit: usize) -> Result<News> {
        let last = self.storage.last_change().map_err(|e| self.wrong(e))?;
        let nothing = |last| News {
            last,
            ..News::default()
        };
        let Some(grant) = self.grant(node)? else {
            return Ok(nothing(last));
        };
        let way = Way {
            node: node.clone(),
            rounds: 0,
            with: None,
        };
        let me = match self.acting(&grant.user, &way.text()) {
            Ok(me) => me,
            // It does nothing now, and what it missed stays missed.
            Err(Error::SignedOut | Error::CutOff) => return Ok(nothing(last)),
            Err(e) => return Err(e),
        };
        let mut news = nothing(after.unwrap_or(0).max(grant.since));
        let mut since = HashMap::new();
        let mut far = 0;
        while far < FAR {
            let page = self.storage.changes(news.last, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            if page.is_empty() {
                return Ok(news);
            }
            far += page.len();
            for changed in page {
                if news.items.len() >= limit {
                    news.more = true;
                    return Ok(news);
                }
                news.last = changed.number;
                // Its own work is no news to it, and what is personal is nobody
                // else's.
                let own =
                    changed.node == node.as_str() || node_of(&changed.by).as_ref() == Some(node);
                if changed.only_for.is_some() || own {
                    continue;
                }
                self.about_change((&me, &grant.places), &changed, &mut since, &mut news)?;
            }
        }
        news.more = true;
        Ok(news)
    }

    fn about_change(
        &self,
        (me, places): (&Me, &[NodeId]),
        changed: &Changed,
        since: &mut HashMap<NodeId, i64>,
        news: &mut News,
    ) -> Result<()> {
        let id = stored::id(&changed.node)?;
        let (place, entry) = match self.place(&id) {
            Err(Error::NotFound { .. }) => return Ok(()),
            found => found?,
        };
        if !me.sees(&place) {
            return Ok(());
        }
        // What another one of these writes down about its own work. Two in a
        // folder that both wait for anything in it would never come to rest.
        if self.drivers.acts(&entry.kind) && runner_of(&changed.by).is_some() {
            return Ok(());
        }
        // Moving something here does not bring its past along.
        let since = match since.get(&id) {
            Some(since) => *since,
            None => {
                let from = self.known_since(me, &place)?;
                since.insert(id, from);
                from
            }
        };
        // The move itself is when it came, and that is news here.
        if changed.number < since {
            return Ok(());
        }
        let within = places.iter().filter(|given| place.is_in(given));
        let within: Vec<_> = within.map(|given| format!("node:{given}")).collect();
        let was = &changed.was;
        let what = match changed.what.as_str() {
            "made" => Did::Made,
            "contents" => Did::Wrote,
            "place" => Did::Moved,
            "share" => Did::Shared,
            "trashed" if was["trashed"].is_null() => Did::Trashed,
            "trashed" => Did::Restored,
            "inside" => return self.about_records(changed, (&place, &within), &entry, news),
            _ => return Ok(()),
        };
        news.items.push(happening(changed, &entry, &within, what));
        Ok(())
    }

    /// What one change did to records.
    fn about_records(
        &self,
        changed: &Changed,
        (place, within): (&Place, &[String]),
        entry: &Stored,
        news: &mut News,
    ) -> Result<()> {
        let kind = self.kind_of(place, entry)?;
        let node = &entry.id;
        let touched = self.storage.changed_in(node, changed.after);
        let touched = touched.map_err(|e| self.wrong(e))?;
        // What the core keeps in there, and what is personal, is for nobody else.
        let open = |of: &str| kind.open_record(of).is_some_and(|def| !def.personal);
        let touched: Vec<_> = touched.into_iter().filter(|(of, ..)| open(of)).collect();
        news.left_out += touched.len().saturating_sub(MOST) as u64;
        for (of, id, was) in touched.into_iter().take(MOST) {
            let Some(what) = self.as_it_was(node, &of, &id, was)? else {
                continue;
            };
            news.items.push(happening(changed, entry, within, what));
        }
        Ok(())
    }

    /// One change to a record, with the record as it was then.
    fn as_it_was(&self, node: &str, kind: &str, id: &str, was: Was) -> Result<Option<Did>> {
        let record = |fields: Fields| Record {
            kind: kind.to_owned(),
            id: id.to_owned(),
            fields,
        };
        if was.did == Store::Removed {
            let record = record(was.before);
            return Ok(Some(Did::Removed { record }));
        }
        let now = self.storage.record(node, kind, id);
        let mut fields = now
            .map_err(|e| self.wrong(e))?
            .it
            .map(|record| record.fields);
        let later = self.storage.history(node, kind, id);
        // Back from how it is now, up to this change and without it.
        for later in later.map_err(|e| self.wrong(e))? {
            if later.rev <= was.rev {
                break;
            }
            match later.did {
                Store::Added => fields = None,
                Store::Removed => fields = Some(later.before),
                Store::Changed => {
                    let fields = fields.get_or_insert_default();
                    for (field, value) in later.before {
                        match value.is_null() {
                            true => drop(fields.remove(&field)),
                            false => drop(fields.insert(field, value)),
                        }
                    }
                }
            }
        }
        Ok(fields.map(|fields| match was.did {
            Store::Added => Did::Added {
                record: record(fields),
            },
            _ => Did::Changed {
                record: record(fields),
                before: was.before,
            },
        }))
    }
}

fn happening(changed: &Changed, entry: &Stored, within: &[String], what: Did) -> Happening {
    Happening {
        number: changed.number,
        at: changed.by.at,
        node: format!("node:{}", entry.id),
        kind: entry.kind.clone(),
        places: within.to_vec(),
        what,
        user: changed.by.user.clone(),
        rounds: rounds_of(&changed.by),
        through: node_of(&changed.by).map(|node| format!("node:{node}")),
    }
}

impl Me {
    /// Whether this is a node that acts for somebody.
    pub fn is_errand(&self) -> bool {
        let id = self.connection.as_ref().map(|one| one.id.as_str());
        id.is_some_and(|id| id.starts_with(NODE))
    }

    /// The ID of a request of theirs, if this is such a node.
    pub fn errand_request(&self, id: &str) -> Option<String> {
        let connection = self.connection.as_ref()?;
        let node = connection.id.strip_prefix(NODE)?.parse().ok()?;
        // Whoever set it off by hand gets no answer that was for somebody else.
        let id = self
            .also
            .iter()
            .fold(id.to_owned(), |id, other| other.request(&id));
        Some(request(&node, self.rounds, &id))
    }

    /// All there is to say about who this is, if it is such a node.
    pub fn way(&self) -> Option<String> {
        self.caller.connection.clone().filter(|_| self.is_errand())
    }
}

/// The name of a node that acted for somebody, to sign what it did with. Whoever
/// sees that it did something sees its name, like that of an AI on an account.
impl Inner {
    pub fn signs_as(&self, through: &str) -> Option<String> {
        let node = through.strip_prefix(NODE)?.parse().ok()?;
        match self.place(&node) {
            Ok((_, entry)) => Some(entry.name),
            Err(_) => Some("something that is gone".into()),
        }
    }
}

/// Which nodes hear of a place, by the place.
#[derive(Default)]
pub(crate) struct Listening {
    by_place: HashMap<NodeId, BTreeSet<NodeId>>,
    places: HashMap<NodeId, Vec<NodeId>>,
    /// Everybody who was ever asked, also those with no places.
    known: BTreeSet<NodeId>,
    /// The last change that decided who stands behind a node, since the program
    /// started.
    turned: HashMap<NodeId, i64>,
}

impl Listening {
    pub fn set(&mut self, node: &NodeId, places: Vec<NodeId>) {
        self.known.insert(node.clone());
        for place in self.places.remove(node).unwrap_or_default() {
            if let Some(all) = self.by_place.get_mut(&place) {
                all.remove(node);
                if all.is_empty() {
                    self.by_place.remove(&place);
                }
            }
        }
        for place in &places {
            let all = self.by_place.entry(place.clone()).or_default();
            all.insert(node.clone());
        }
        if !places.is_empty() {
            self.places.insert(node.clone(), places);
        }
    }

    /// Whether somebody stands behind a node was decided with this change.
    pub fn turned(&mut self, node: &NodeId, change: i64) {
        let last = self.turned.entry(node.clone()).or_insert(change);
        *last = change.max(*last);
    }

    pub fn last_turned(&self, node: &NodeId) -> Option<i64> {
        self.turned.get(node).copied()
    }

    pub fn knows(&self, node: &NodeId) -> bool {
        self.known.contains(node)
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Everybody who hears of something here.
    pub fn at(&self, place: &Place) -> BTreeSet<NodeId> {
        let here = place.up().filter_map(|up| self.by_place.get(&up.id));
        here.flatten().cloned().collect()
    }
}
