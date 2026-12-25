//! A random story over everything storage can do, next to a model in memory that
//! does the same with nothing but maps.
//!
//! What happens at each step follows from the seed alone. A child tells the
//! story and dies after so many places. The next child opens what is left,
//! compares all of it with the model, sends the last request again, and goes on.
//! So a failure is a seed, and running that seed again fails the same way.
//!
//! `NBK_SEED=7 cargo test -p nbk-store --lib tests::random` tells one story, and
//! `NBK_STORIES=500` tells that many.

use super::dump::recount;
use super::faults::{BROKEN, DIE_AFTER, QUICK, was_killed};
use super::kill::{Journal, journal, side_by_side, start};
use super::kinds::*;
use crate::types::*;
use crate::{Error, Hash, Held, Result, Secret, Storage, Store};
use nbk_core::name_key;
use nbk_driver::{Activity, Blob, Change, Fields, Level, Outcome, Value, Wake, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;

const SEED: &str = "NBK_SEED";
const STORIES: &str = "NBK_STORIES";
const LENGTH: &str = "NBK_LENGTH";

/// Few of each, so the same ones come and go and meet again.
const IDS: [&str; 9] = ["top", "a", "b", "c", "d", "e", "f", "g", "h"];
const NAMES: [&str; 6] = ["one", "One", "two", "caf\u{e9}", "Cafe\u{301}", "three"];
const RECORDS: [&str; 5] = ["r1", "r2", "r3", "r 4/\u{fc}", "r5"];
const KEYS: [&str; 3] = ["k1", "k2", "k3"];
const BLOBS: u64 = 9;
/// From the 30th of December 2026, seven hours at a time.
const START: i64 = 1_798_588_800_000;
const STEP: i64 = 7 * 3_600_000;

fn text(blob: u64) -> String {
    format!("blob {blob} ").repeat(1 + (blob * blob * 40) as usize)
}

fn name_of(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    Hash::from(hasher).to_string()
}

fn at(n: usize) -> i64 {
    START + n as i64 * STEP
}

struct Dice(u64);

impl Dice {
    fn new(seed: u64, n: usize) -> Self {
        let mut dice = Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (n as u64) << 20);
        for _ in 0..3 {
            dice.roll(2);
        }
        dice
    }
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }
    fn one_in(&mut self, sides: u64) -> bool {
        self.roll(sides) == 0
    }
    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.roll(all.len() as u64) as usize]
    }
}

/// What a save is based on, compared with what is there.
#[derive(Debug, Clone, Copy)]
enum Based {
    Now,
    Old,
    Touched(i64),
}

#[derive(Debug, Clone)]
struct Telling {
    user: String,
    group: Option<String>,
    value: i64,
    blob: Option<u64>,
}

/// What goes along with a save.
#[derive(Debug, Clone, Default)]
struct Along {
    /// Whether its blobs are stored first. If not, the node has to have them.
    hold: bool,
    memo: Option<i64>,
    wake: Option<(i64, bool)>,
    tell: Vec<Telling>,
    say: bool,
    only_for: Option<String>,
    /// The number of the wake it ran for.
    ran: Option<i64>,
}

#[derive(Debug, Clone)]
enum Op {
    Make {
        id: String,
        parent: String,
        name: String,
        things: bool,
        blob: Option<u64>,
        records: Vec<Change>,
        user: bool,
        along: Along,
    },
    Write {
        node: String,
        blob: u64,
        based: Based,
        along: Along,
    },
    Things {
        node: String,
        changes: Vec<Change>,
        based: Based,
        along: Along,
    },
    Edits(Vec<(String, Set)>, bool),
    Delete {
        node: String,
        stale: bool,
    },
    Folder(String),
    Fill(String, usize),
    Keep(String, Option<String>, Option<i64>),
    Tell(String, Telling),
    See(String, Option<String>),
    Point(String, Option<String>, Vec<String>),
    /// An earlier request again, with something else in it.
    Again(usize),
    Waste(u64),
    Opened(String),
    CleanUp,
    Tidy,
    Reopen,
}

/// An edit. Like [`To`], which cannot be compared once it has a secret.
#[derive(Debug, Clone)]
enum Set {
    Place(String, String),
    Settings(i64),
    Share(String, Option<Level>),
    Account(Option<bool>),
    Trashed(bool),
    Limited(bool),
    Link(Option<String>),
    Secret(String, Option<String>),
}

impl Op {
    /// Whether it can be sent again without doing it twice.
    fn has_request(&self) -> bool {
        matches!(
            self,
            Op::Make { .. }
                | Op::Write { .. }
                | Op::Things { .. }
                | Op::Edits(..)
                | Op::Delete { .. }
                | Op::Again(_)
        )
    }
}

/// Compared as text, so nothing here is ever read by name.
#[expect(dead_code, reason = "it is printed")]
#[derive(Debug, Clone, Default)]
struct Node {
    parent: Option<String>,
    name: String,
    things: bool,
    rev: i64,
    inside: Option<i64>,
    made: i64,
    changed: i64,
    trashed: Option<i64>,
    limited: bool,
    link: Option<String>,
    settings: Value,
    shares: BTreeMap<String, Level>,
    account: Option<bool>,
    secrets: BTreeMap<String, String>,
    /// The revision and the blob of each version, the oldest first.
    versions: Vec<(i64, String)>,
    records: BTreeMap<String, Fields>,
    /// What happened to each record, the oldest first.
    history: BTreeMap<String, Vec<(i64, Did, Fields)>>,
    memo: Value,
    /// Whether it has a folder, and what was measured in it.
    folder: Option<u64>,
    /// Every blob its file ever mentioned. Not to be seen from outside.
    blobs: BTreeSet<String>,
    /// Requests that its file knows, with their answers. Not to be seen either.
    answers: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq)]
struct Told {
    user: String,
    node: String,
    group: Option<String>,
    times: u64,
    value: i64,
    blob: Option<String>,
    at: i64,
    seen: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Woken {
    node: String,
    user: Option<String>,
    at: i64,
    number: i64,
    /// Whether a runner may have been started for it.
    handed: bool,
}

/// Node, what, before, after, what it was, whose, and when.
type Listed = (String, String, i64, i64, Value, Option<String>, i64);

#[derive(Debug, Clone, Default)]
struct Model {
    nodes: BTreeMap<String, Node>,
    kept: BTreeMap<String, (Option<String>, i64)>,
    /// The latest last.
    notices: Vec<Told>,
    wakes: Vec<Woken>,
    wakes_ever: i64,
    points: BTreeMap<(String, &'static str), BTreeSet<String>>,
    changes: Vec<Listed>,
    lines: Vec<(i64, String, String)>,
    /// Requests the central database knows.
    answers: BTreeMap<String, (String, i64)>,
}

/// Why something was refused.
type Refusal = &'static str;
type Told2 = std::result::Result<Option<(String, i64)>, Refusal>;

fn refusal(e: &Error) -> Refusal {
    match e {
        Error::NotFound { .. } => "not found",
        Error::Stale { .. } => "stale",
        Error::Refused { .. } | Error::NoBlob { .. } => "refused",
        Error::Taken { .. } => "taken",
        _ => "broken",
    }
}

fn blobs_in(fields: &Fields) -> BTreeSet<String> {
    let blobs = thing_def();
    blobs.blobs(fields).into_iter().map(Into::into).collect()
}

fn blobs_of(changes: &[Change]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for change in changes {
        if let Change::Put(r) | Change::Patch(r) = change {
            out.extend(blobs_in(&r.fields));
        }
    }
    out
}

fn leads(target: &str) -> Option<String> {
    let target: nbk_core::Ref = target.parse().ok()?;
    Some(target.node.to_string())
}

impl Model {
    fn top() -> Self {
        let mut model = Self::default();
        let top = Node {
            name: "My top".into(),
            rev: 1,
            made: 1,
            changed: 1,
            ..Node::default()
        };
        model.nodes.insert("top".into(), top);
        model.list("top", "made", (0, 1), Value::Null, None, 1);
        model
    }

    fn list(
        &mut self,
        node: &str,
        what: &str,
        revs: (i64, i64),
        was: Value,
        only_for: Option<String>,
        at: i64,
    ) {
        let it = (node.into(), what.into(), revs.0, revs.1, was, only_for, at);
        self.changes.push(it);
    }

    fn free(&self, parent: &str, name: &str, me: Option<&str>) -> bool {
        !self.nodes.iter().any(|(id, node)| {
            node.parent.as_deref() == Some(parent)
                && node.trashed.is_none()
                && name_key(&node.name) == name_key(name)
                && Some(id.as_str()) != me
        })
    }

    fn above(&self, node: &str) -> Vec<String> {
        let mut out = vec![node.to_owned()];
        while let Some(up) = self.nodes.get(&out[out.len() - 1]) {
            match &up.parent {
                Some(up) => out.push(up.clone()),
                None => break,
            }
        }
        out
    }

    /// Does one step, all of it or nothing. The answer is what a caller hears:
    /// the node and its revision, if it was a change.
    fn tell(&mut self, op: &Op, n: usize) -> Told2 {
        let mut next = self.clone();
        let answer = next.step(op, n)?;
        *self = next;
        Ok(answer)
    }

    fn step(&mut self, op: &Op, n: usize) -> Told2 {
        let (now, request) = (at(n), format!("r{n}"));
        match op {
            Op::Make {
                id,
                parent,
                name,
                things,
                blob,
                records,
                user,
                along,
            } => {
                if self.nodes.contains_key(id) {
                    return Err("refused");
                }
                if !self.nodes.contains_key(parent) {
                    return Err("not found");
                }
                if !self.free(parent, name, None) {
                    return Err("taken");
                }
                let mut node = Node {
                    parent: Some(parent.clone()),
                    name: name.clone(),
                    things: *things,
                    rev: 1,
                    made: now,
                    changed: now,
                    account: user.then_some(false),
                    inside: things.then_some(0),
                    ..Node::default()
                };
                if let Some(blob) = blob {
                    if !along.hold {
                        return Err("refused");
                    }
                    node.versions.push((1, name_of(&text(*blob))));
                }
                self.nodes.insert(id.clone(), node);
                self.list(id, "made", (0, 1), Value::Null, None, now);
                self.say(id, &along.say, now, n);
                if !records.is_empty() {
                    self.records(id, records, Based::Now, along, now)?;
                }
                // Whatever is told comes with the node and not with its file.
                self.tell_all(id, &along.tell, now, &|blob| {
                    along.hold && along.tell.iter().any(|t| t.blob == Some(blob))
                })?;
                self.answers.insert(request, (id.clone(), 1));
                Ok(Some((id.clone(), 1)))
            }
            Op::Write {
                node,
                blob,
                based,
                along,
            } => {
                let it = self.nodes.get(node).ok_or("not found")?;
                let last = it.versions.last().map_or(i64::MIN, |v| v.0);
                match based {
                    Based::Now => {}
                    Based::Old => return Err("stale"),
                    Based::Touched(back) if last > it.rev - back => return Err("stale"),
                    Based::Touched(_) => {}
                }
                self.told_blobs(node, along, Some(*blob))?;
                let it = self.nodes.get_mut(node).ok_or("not found")?;
                let new = name_of(&text(*blob));
                let known = it.versions.iter().any(|v| v.1 == new);
                let current = it.versions.last().cloned();
                if current.as_ref().is_none_or(|v| v.1 != new) {
                    if !known && !along.hold {
                        return Err("refused");
                    }
                    let before = it.rev;
                    it.rev += 1;
                    it.changed = now;
                    it.versions.push((it.rev, new));
                    let was = current.map_or(Value::Null, |v| json!({ "contents": v.0 }));
                    self.list(node, "contents", (before, before + 1), was, None, now);
                }
                self.along(node, along, now, n)?;
                let rev = self.nodes[node].rev;
                self.answers.insert(request, (node.clone(), rev));
                Ok(Some((node.clone(), rev)))
            }
            Op::Things {
                node,
                changes,
                based,
                along,
            } => {
                let it = self.nodes.get(node).ok_or("not found")?;
                if !it.things && changes.is_empty() {
                    // Nothing in it says that it is about records, so it is
                    // about the page.
                    let last = it.versions.last().map_or(i64::MIN, |v| v.0);
                    match based {
                        Based::Old => return Err("stale"),
                        Based::Touched(back) if last > it.rev - back => return Err("stale"),
                        _ => {}
                    }
                    let rev = it.rev;
                    self.told_blobs(node, along, None)?;
                    self.along(node, along, now, n)?;
                    self.answers.insert(request, (node.clone(), rev));
                    return Ok(Some((node.clone(), rev)));
                }
                self.records(node, changes, *based, along, now)?;
                self.along(node, along, now, n)?;
                let it = self.nodes.get_mut(node).ok_or("not found")?;
                let rev = it.inside.unwrap_or(0);
                it.inside = Some(rev);
                it.answers.insert(request, rev);
                Ok(Some((node.clone(), rev)))
            }
            Op::Edits(all, stale) => {
                let mut first = None;
                for (i, (node, set)) in all.iter().enumerate() {
                    if !self.nodes.contains_key(node) {
                        return Err("not found");
                    }
                    if *stale && i + 1 == all.len() {
                        return Err("stale");
                    }
                    self.set(node, set, now)?;
                    let rev = self.nodes[node].rev;
                    first.get_or_insert((node.clone(), rev));
                }
                let first = first.ok_or("refused")?;
                self.answers.insert(request, first.clone());
                Ok(Some(first))
            }
            Op::Delete { node, stale } => {
                let it = self.nodes.get(node).ok_or("not found")?.clone();
                if *stale {
                    return Err("stale");
                }
                if self.nodes.values().any(|n| n.parent.as_ref() == Some(node)) {
                    return Err("refused");
                }
                self.nodes.remove(node);
                self.nodes.values_mut().for_each(|n| {
                    n.shares.remove(node);
                });
                self.kept
                    .retain(|_, (owner, _)| owner.as_ref() != Some(node));
                self.points
                    .retain(|(from, _), _| leads(from).as_ref() != Some(node));
                self.notices.retain(|told| told.user != *node);
                self.wakes
                    .retain(|w| w.node != *node && w.user.as_ref() != Some(node));
                let kind = if it.things { "things" } else { "page" };
                let was = json!({ "parent": it.parent, "name": it.name, "kind": kind });
                self.list(node, "deleted", (it.rev, it.rev + 1), was, None, now);
                self.answers.insert(request, (node.clone(), it.rev + 1));
                Ok(Some((node.clone(), it.rev + 1)))
            }
            Op::Folder(node) => {
                let it = self.nodes.get_mut(node).ok_or("not found")?;
                it.folder.get_or_insert(0);
                Ok(None)
            }
            Op::Fill(node, bytes) => {
                let it = self.nodes.get_mut(node).ok_or("not found")?;
                it.folder = Some(*bytes as u64);
                Ok(None)
            }
            Op::Keep(key, owner, value) => {
                match value {
                    None => drop(self.kept.remove(key)),
                    Some(value) => {
                        if owner.as_ref().is_some_and(|o| !self.nodes.contains_key(o)) {
                            return Err("not found");
                        }
                        self.kept.insert(key.clone(), (owner.clone(), *value));
                    }
                }
                Ok(None)
            }
            Op::Tell(node, telling) => {
                if !self.nodes.contains_key(node) {
                    return Err("not found");
                }
                let along = Along::default();
                let one = std::slice::from_ref(telling);
                self.known_to(node, one, &along, None)?;
                self.tell_all(node, one, now, &|_| true)?;
                Ok(None)
            }
            Op::See(user, node) => {
                for told in &mut self.notices {
                    let is_it = node.as_ref().is_none_or(|node| told.node == *node);
                    if told.user == *user && is_it {
                        told.seen.get_or_insert(now);
                    }
                }
                Ok(None)
            }
            Op::Point(node, record, to) => {
                if !self.nodes.contains_key(node) {
                    return Err("not found");
                }
                self.point(&source(node, record.as_deref()), "text", to);
                Ok(None)
            }
            Op::Again(_) => Err("this is worked out by whoever sends it"),
            Op::Waste(_) | Op::Opened(_) | Op::CleanUp | Op::Tidy | Op::Reopen => Ok(None),
        }
    }

    fn point(&mut self, from: &str, found: &'static str, to: &[String]) {
        let to = to.iter().filter(|to| leads(to).is_some()).cloned();
        self.points.insert((from.to_owned(), found), to.collect());
    }

    fn say(&mut self, node: &str, say: &bool, now: i64, n: usize) {
        if *say {
            self.lines
                .push((now, node.to_owned(), format!("at step {n}")));
        }
    }

    /// Whether the blobs of notices are there, or come along.
    fn known_to(
        &self,
        node: &str,
        tell: &[Telling],
        along: &Along,
        _: Option<u64>,
    ) -> std::result::Result<(), Refusal> {
        let it = &self.nodes[node];
        for blob in tell.iter().filter_map(|tell| tell.blob) {
            let name = name_of(&text(blob));
            let has = it.blobs.contains(&name) || it.versions.iter().any(|v| v.1 == name);
            if !has && !along.hold {
                return Err("refused");
            }
        }
        Ok(())
    }

    fn told_blobs(
        &self,
        node: &str,
        along: &Along,
        blob: Option<u64>,
    ) -> std::result::Result<(), Refusal> {
        self.known_to(node, &along.tell, along, blob)
    }

    fn tell_all(
        &mut self,
        node: &str,
        all: &[Telling],
        now: i64,
        fine: &dyn Fn(u64) -> bool,
    ) -> std::result::Result<(), Refusal> {
        for tell in all {
            if tell.blob.is_some_and(|blob| !fine(blob)) {
                return Err("refused");
            }
            let is_it = |told: &Told| {
                told.seen.is_none()
                    && told.group.is_some()
                    && (&told.user, &told.group) == (&tell.user, &tell.group)
                    && told.node == node
            };
            let before = self.notices.iter().position(is_it);
            let times = before.map_or(0, |i| self.notices.remove(i).times);
            self.notices.push(Told {
                user: tell.user.clone(),
                node: node.to_owned(),
                group: tell.group.clone(),
                times: times + 1,
                value: tell.value,
                blob: tell.blob.map(|blob| name_of(&text(blob))),
                at: now,
                seen: None,
            });
        }
        Ok(())
    }

    /// What comes with a save: a line, notices, a memo and wakes.
    fn along(
        &mut self,
        node: &str,
        along: &Along,
        now: i64,
        n: usize,
    ) -> std::result::Result<(), Refusal> {
        self.say(node, &along.say, now, n);
        self.tell_all(node, &along.tell, now, &|_| true)?;
        if along.memo.is_some() || along.ran.is_some() {
            let it = self.nodes.get_mut(node).ok_or("not found")?;
            it.memo = json!(along.memo);
        }
        if let Some(number) = along.ran {
            let user = self.wakes.iter().find(|w| w.number == number);
            if let Some(user) = user.map(|w| w.user.clone()) {
                self.wakes
                    .retain(|w| w.node != node || w.user != user || w.number > number);
            }
        }
        if let Some((wake, mine)) = along.wake {
            let user = mine.then(|| "a".to_owned());
            let same = |w: &Woken| w.node == node && w.user == user;
            // Not one that was handed out, because its runner may have looked.
            let sooner = |w: &Woken| same(w) && !w.handed && w.at <= wake;
            if !self.wakes.iter().any(sooner) {
                self.wakes
                    .retain(|w| !(same(w) && !w.handed && w.at > wake));
                self.wakes_ever += 1;
                self.wakes.push(Woken {
                    node: node.to_owned(),
                    user,
                    at: wake,
                    number: self.wakes_ever,
                    handed: false,
                });
            }
        }
        Ok(())
    }

    fn records(
        &mut self,
        node: &str,
        changes: &[Change],
        based: Based,
        along: &Along,
        now: i64,
    ) -> std::result::Result<(), Refusal> {
        let it = &self.nodes[node];
        let current = it.inside.unwrap_or(0);
        if matches!(based, Based::Old) {
            return Err("stale");
        }
        let mut touched: BTreeMap<String, Option<Fields>> = BTreeMap::new();
        for change in changes {
            let id = match change {
                Change::Put(r) | Change::Patch(r) => r.id.clone(),
                Change::Remove { id, .. } => id.clone(),
                Change::Contents(_) => return Err("refused"),
            };
            if !touched.contains_key(&id) {
                let last = it.history.get(&id).and_then(|h| h.last()).map(|h| h.0);
                if let Based::Touched(back) = based
                    && last.is_some_and(|last| last > current - back)
                {
                    return Err("stale");
                }
                touched.insert(id.clone(), it.records.get(&id).cloned());
            }
            let now = touched.get_mut(&id).ok_or("not found")?;
            match change {
                Change::Put(r) => *now = Some(r.fields.clone()),
                Change::Patch(r) => {
                    let now = now.as_mut().ok_or("not found")?;
                    now.extend(r.fields.clone());
                }
                _ => drop(now.take().ok_or("not found")?),
            }
            if let Some(now) = now {
                now.retain(|_, value| !value.is_null());
            }
        }
        touched.retain(|id, after| it.records.get(id) != after.as_ref());
        let rev = current + 1;
        let mut points = Vec::new();
        let mut it = it.clone();
        for (id, after) in &touched {
            for blob in after.iter().flat_map(blobs_in) {
                if !it.blobs.contains(&blob) && !along.hold {
                    return Err("refused");
                }
                it.blobs.insert(blob);
            }
            let before = it.records.remove(id);
            let (did, was) = match (&before, after) {
                (None, _) => (Did::Added, Fields::new()),
                (Some(before), None) => (Did::Removed, before.clone()),
                (Some(before), Some(after)) => {
                    let fields: BTreeSet<_> = before.keys().chain(after.keys()).collect();
                    let was = fields
                        .into_iter()
                        .filter(|f| before.get(*f) != after.get(*f))
                        .map(|f| (f.clone(), before.get(f).cloned().unwrap_or_default()));
                    (Did::Changed, was.collect())
                }
            };
            let history = it.history.entry(id.clone()).or_default();
            history.push((rev, did, was));
            let to = |fields: &Fields| -> Vec<String> {
                let about = fields.get("about").and_then(Value::as_array);
                let about = about.into_iter().flatten().filter_map(Value::as_str);
                about.map(str::to_owned).collect()
            };
            points.push((id.clone(), after.as_ref().map(to)));
            if let Some(after) = after {
                it.records.insert(id.clone(), after.clone());
            }
        }
        for tell in along.tell.iter().filter_map(|t| t.blob) {
            let name = name_of(&text(tell));
            let has = it.blobs.contains(&name);
            // The file does not know what the page around it has.
            if !has && !along.hold {
                return Err("refused");
            }
        }
        let changed = !touched.is_empty();
        if changed {
            it.inside = Some(rev);
            if along.only_for.is_none() {
                it.changed = now;
            }
        }
        self.nodes.insert(node.to_owned(), it);
        for (id, to) in points {
            let from = source(node, Some(&id));
            match to {
                Some(to) => self.point(&from, "field", &to),
                None => self.points.retain(|(source, _), _| *source != from),
            }
        }
        if changed {
            let whose = along.only_for.clone();
            self.list(node, "inside", (current, rev), Value::Null, whose, now);
        }
        Ok(())
    }

    fn set(&mut self, id: &str, set: &Set, now: i64) -> std::result::Result<(), Refusal> {
        let mut node = self.nodes[id].clone();
        let mut points = None;
        let it = match set {
            Set::Place(parent, name) => {
                let Some(old) = node.parent.clone() else {
                    return Err("refused");
                };
                if old == *parent && node.name == *name {
                    None
                } else {
                    if !self.nodes.contains_key(parent) {
                        return Err("not found");
                    }
                    if node.trashed.is_none() && !self.free(parent, name, Some(id)) {
                        return Err("taken");
                    }
                    if self.above(parent).iter().any(|up| up == id) {
                        return Err("refused");
                    }
                    let was = json!({ "parent": old, "name": node.name });
                    node.parent = Some(parent.clone());
                    node.name = name.clone();
                    Some(("place", was))
                }
            }
            Set::Settings(new) => {
                let was = std::mem::replace(&mut node.settings, json!(new));
                (was != json!(new)).then(|| ("settings", json!({ "settings": was })))
            }
            Set::Share(user, level) => {
                if level.is_some() && self.nodes.get(user).is_none_or(|u| u.account.is_none()) {
                    return Err("not found");
                }
                let was = match level {
                    Some(level) => node.shares.insert(user.clone(), *level),
                    None => node.shares.remove(user),
                };
                let was_json = json!({ "user": user, "share": was.map(share) });
                (was != *level).then_some(("share", was_json))
            }
            Set::Account(new) => {
                let account = |avatar| Account {
                    avatar,
                    disabled: None,
                };
                let was = std::mem::replace(&mut node.account, *new);
                let was_json = json!({ "account": was.map(account) });
                (was != *new).then_some(("account", was_json))
            }
            Set::Trashed(new) => {
                if node.trashed.is_some() == *new {
                    None
                } else {
                    let Some(parent) = &node.parent else {
                        return Err("refused");
                    };
                    if !new && !self.free(parent, &node.name, Some(id)) {
                        return Err("taken");
                    }
                    let was = std::mem::replace(&mut node.trashed, new.then_some(now));
                    Some(("trashed", json!({ "trashed": was })))
                }
            }
            Set::Limited(new) => {
                let was = std::mem::replace(&mut node.limited, *new);
                (was != *new).then(|| ("limited", json!({ "limited": was })))
            }
            Set::Link(new) => {
                points = Some(new.iter().cloned().collect::<Vec<_>>());
                let was = std::mem::replace(&mut node.link, new.clone());
                (was != *new).then(|| ("link", json!({ "link": was })))
            }
            Set::Secret(name, new) => {
                let had = match new {
                    Some(new) => node.secrets.insert(name.clone(), new.clone()),
                    None => node.secrets.remove(name),
                };
                let had = had.is_some();
                let was = json!({ "secret": name, "had": had });
                (had || new.is_some()).then_some(("secret", was))
            }
        };
        if let Some(to) = points {
            self.point(&source(id, None), "link", &to);
        }
        if let Some((what, was)) = it {
            node.rev += 1;
            node.changed = now;
            self.list(id, what, (node.rev - 1, node.rev), was, None, now);
        }
        self.nodes.insert(id.to_owned(), node);
        Ok(())
    }

    /// Somebody asked for everything that is due.
    fn hand_out(&mut self) {
        self.wakes.iter_mut().for_each(|w| w.handed = true);
    }

    /// Everything that can be seen from outside, one thing per line.
    fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (id, node) in &self.nodes {
            let seen = Node {
                blobs: BTreeSet::new(),
                answers: BTreeMap::new(),
                records: BTreeMap::new(),
                history: BTreeMap::new(),
                ..node.clone()
            };
            out.push(format!("node {id}: {seen:?}"));
            for (record, fields) in &node.records {
                out.push(format!("{id} has {record}: {}", json!(fields)));
            }
            for (record, history) in &node.history {
                for (rev, did, was) in history {
                    out.push(format!("{id} {record} at {rev} {did:?}: {}", json!(was)));
                }
            }
        }
        out.extend(self.kept.iter().map(|kept| format!("kept {kept:?}")));
        out.extend(self.notices.iter().map(|told| format!("told {told:?}")));
        // One line for each runner that is due, as they are asked for.
        let mut due: BTreeMap<_, (i64, i64)> = BTreeMap::new();
        for woken in &self.wakes {
            let its = due.entry((&woken.node, &woken.user));
            let its = its.or_insert((woken.at, woken.number));
            *its = (its.0.min(woken.at), its.1.max(woken.number));
        }
        out.extend(due.iter().map(|due| format!("due {due:?}")));
        let mut pointers = BTreeSet::new();
        for ((from, _), to) in &self.points {
            pointers.extend(to.iter().map(|to| format!("{from} points at {to}")));
        }
        out.extend(pointers);
        for (i, change) in self.changes.iter().enumerate() {
            out.push(format!("change {}: {change:?}", i + 1));
        }
        out.extend(self.lines.iter().map(|line| format!("line {line:?}")));
        out.sort();
        out
    }
}

fn source(node: &str, record: Option<&str>) -> String {
    let node = node.parse().unwrap();
    match record {
        Some(id) => nbk_core::Ref::record(node, "thing", id).to_string(),
        None => nbk_core::Ref::from(node).to_string(),
    }
}

fn share(level: Level) -> Share {
    Share {
        level,
        only_here: false,
        until: None,
    }
}

/// The same model, read back from a store through the front door. Every blob
/// that anything mentions is read as well.
fn found(store: &Store, folder: &Path) -> Model {
    let mut out = Model::default();
    let all = usize::MAX;
    let mut blobs = BTreeSet::new();
    let mut open = vec![store.entry("top").unwrap()];
    let accounts = store.accounts().unwrap();
    while let Some(entry) = open.pop() {
        let id = entry.id.clone();
        open.extend(store.all_children(&id, None, all).unwrap());
        if let Some(parent) = entry.parent.as_ref().filter(|_| entry.trashed.is_none()) {
            let by_name = store.child(parent, &entry.name).unwrap();
            assert_eq!(by_name.map(|e| e.id), Some(id.clone()), "by its name");
        }
        let versions = store.versions(&id).unwrap().into_iter().rev();
        let versions: Vec<_> = versions.map(|v| (v.rev, v.blob.id)).collect();
        blobs.extend(versions.iter().map(|v| v.1.clone()));
        let contents = store.contents(&id).unwrap().it.map(|b| b.id);
        assert_eq!(contents.as_ref(), versions.last().map(|v| &v.1), "{id}");
        let query = nbk_driver::Query::of("thing", all);
        let records = store.records(&id, &query).unwrap().it;
        let records: BTreeMap<_, _> = records.into_iter().map(|r| (r.id, r.fields)).collect();
        blobs.extend(records.values().flat_map(blobs_in));
        let mut history = BTreeMap::new();
        for record in RECORDS {
            let its = store.history(&id, "thing", record).unwrap().into_iter();
            let its: Vec<_> = its
                .rev()
                .map(|was| (was.rev, was.did, was.before))
                .collect();
            blobs.extend(its.iter().flat_map(|was| blobs_in(&was.2)));
            if !its.is_empty() {
                history.insert(record.to_owned(), its);
            }
        }
        let names = store.secrets(&id).unwrap().into_iter();
        let secrets = names.map(|name| {
            let secret = store.secret(&id, &name).unwrap().unwrap();
            (name, String::from_utf8(secret.reveal().to_vec()).unwrap())
        });
        let shares = store.shares(&id).unwrap().into_iter();
        let measured = store.usage(&id).unwrap().get("folder").map(|u| u.now);
        let has_folder = folder.join("folders").join(&id).is_dir();
        let node = Node {
            parent: entry.parent,
            name: entry.name,
            things: entry.kind == "things",
            rev: entry.rev,
            inside: entry.inside,
            made: entry.made,
            changed: entry.changed,
            trashed: entry.trashed,
            limited: entry.limited,
            link: entry.link,
            settings: store.settings(&id).unwrap(),
            shares: shares.map(|(user, share)| (user, share.level)).collect(),
            account: accounts.get(&id).map(|a| a.avatar),
            secrets: secrets.collect(),
            versions,
            records,
            history,
            memo: store.memo(&id, "send").unwrap(),
            folder: has_folder.then(|| measured.unwrap_or(0)),
            blobs: BTreeSet::new(),
            answers: BTreeMap::new(),
        };
        out.nodes.insert(id, node);
    }
    for key in KEYS {
        if let Some(kept) = store.kept("some", key).unwrap() {
            let value = kept.value.as_i64().unwrap();
            out.kept.insert(kept.key, (kept.owner, value));
        }
    }
    for user in IDS {
        for told in store.notices(user, false, None, None, all).unwrap() {
            blobs.extend(told.blob.iter().map(|b| b.id.clone()));
            out.notices.push(Told {
                user: user.into(),
                node: told.node,
                group: told.group,
                times: told.times,
                value: told.value.as_i64().unwrap(),
                blob: told.blob.map(|b| b.id),
                at: told.by.at,
                seen: told.seen,
            });
        }
        for pointer in store.pointing_at(user, None, all).unwrap() {
            let to = out.points.entry((pointer.from, "")).or_default();
            to.insert(pointer.to);
        }
    }
    for due in store.due(i64::MAX, all).unwrap() {
        out.wakes.push(Woken {
            node: due.node,
            user: due.user,
            at: due.at,
            number: due.number,
            handed: true,
        });
    }
    for (i, it) in store.changes(0, all).unwrap().into_iter().enumerate() {
        assert_eq!(it.number, i as i64 + 1);
        let it = (
            it.node,
            it.what,
            it.before,
            it.after,
            it.was,
            it.only_for,
            it.by.at,
        );
        out.changes.push(it);
    }
    let ask = Ask {
        limit: all,
        ..Ask::default()
    };
    for line in store.activity(&ask).unwrap() {
        let what = line.line.values["what"].as_str().unwrap().to_owned();
        out.lines.push((line.by.at, line.node, what));
    }
    for blob in blobs {
        let mut bytes = Vec::new();
        let read = store
            .read_blob(&blob)
            .map(|mut b| b.read_to_end(&mut bytes));
        assert!(matches!(read, Ok(Ok(_))), "blob {blob} is gone: {read:?}");
    }
    out
}

/// What somebody does next. Mostly things that work, and some that do not.
fn plan(model: &Model, seed: u64, n: usize) -> Op {
    let dice = &mut Dice::new(seed, n);
    let there: Vec<&str> = model.nodes.keys().map(String::as_str).collect();
    let any = |dice: &mut Dice| -> String {
        let node = match dice.one_in(12) {
            true => dice.pick(&IDS),
            false => dice.pick(&there),
        };
        node.to_owned()
    };
    let refs = |dice: &mut Dice| -> Vec<String> {
        let some = 0..dice.roll(3);
        some.map(|_| match dice.roll(4) {
            0 => "nowhere".to_owned(),
            1 => source(dice.pick(&IDS), Some(dice.pick(&RECORDS))),
            _ => source(dice.pick(&IDS), None),
        })
        .collect()
    };
    let telling = |dice: &mut Dice| Telling {
        user: dice.pick(&IDS).to_owned(),
        group: (!dice.one_in(3)).then(|| format!("g{}", dice.roll(2))),
        value: n as i64,
        blob: dice.one_in(3).then(|| dice.roll(BLOBS)),
    };
    let along = |dice: &mut Dice| Along {
        hold: !dice.one_in(4),
        memo: dice.one_in(4).then_some(n as i64),
        wake: dice
            .one_in(4)
            .then(|| (at(n) + dice.roll(9) as i64 * STEP - STEP, dice.one_in(3))),
        tell: (0..dice.roll(5).saturating_sub(2))
            .map(|_| telling(dice))
            .collect(),
        say: dice.one_in(2),
        only_for: None,
        ran: None,
    };
    let based = |dice: &mut Dice| match dice.roll(12) {
        0 => Based::Old,
        1 | 2 => Based::Touched(dice.roll(4) as i64),
        _ => Based::Now,
    };
    let things = |dice: &mut Dice| -> Vec<Change> {
        let blob = |dice: &mut Dice| name_of(&text(dice.roll(BLOBS)));
        let changes = (0..=dice.roll(4)).map(|_| {
            let mut fields = Fields::new();
            for field in ["title", "rank", "cover", "files", "about"] {
                let value = match (dice.roll(3), field) {
                    (0, _) => continue,
                    (1, _) if dice.one_in(2) => Value::Null,
                    (_, "title") => format!("title {}", dice.roll(4)).into(),
                    (_, "rank") => json!(dice.roll(4)),
                    (_, "cover") => blob(dice).into(),
                    (_, "files") => (0..dice.roll(3)).map(|_| blob(dice)).collect(),
                    _ => json!(refs(dice)),
                };
                fields.insert(field.into(), value);
            }
            let id = dice.pick(&RECORDS);
            match dice.roll(9) {
                0 | 1 => remove(id),
                2..=4 => Change::Patch(thing(id, Value::Object(fields))),
                _ => Change::Put(thing(id, Value::Object(fields))),
            }
        });
        changes.collect()
    };
    let set = |dice: &mut Dice| match dice.roll(12) {
        0..=2 => Set::Place(any(dice), dice.pick(&NAMES).into()),
        3 => Set::Settings(dice.roll(3) as i64),
        4 => {
            let level = dice.pick(&[Level::Read, Level::Write, Level::Admin]);
            let users = model.nodes.iter().filter(|(_, n)| n.account.is_some());
            let users: Vec<_> = users.map(|(id, _)| id.as_str()).collect();
            let user = if users.is_empty() {
                "nobody"
            } else {
                dice.pick(&users)
            };
            Set::Share(user.into(), (!dice.one_in(3)).then_some(level))
        }
        5 => Set::Account((!dice.one_in(3)).then(|| dice.one_in(2))),
        6..=8 => Set::Trashed(!dice.one_in(3)),
        9 => Set::Limited(dice.one_in(2)),
        10 => Set::Link((!dice.one_in(3)).then(|| source(dice.pick(&IDS), None))),
        _ => {
            let secret = (!dice.one_in(3)).then(|| format!("secret {n}"));
            Set::Secret(format!("s{}", dice.roll(2)), secret)
        }
    };
    match dice.roll(100) {
        0..=17 => {
            let is_things = dice.one_in(2);
            let mut along = along(dice);
            (along.wake, along.memo) = (None, None);
            let contents = !is_things && dice.one_in(2);
            // Only one thing goes wrong at a time, or which one is told would
            // depend on the order of the checks.
            let records = if is_things && !dice.one_in(3) {
                let puts = things(dice).into_iter();
                puts.filter(|c| matches!(c, Change::Put(_))).collect()
            } else {
                vec![]
            };
            if along.tell.iter().any(|t| t.blob.is_some()) {
                along.hold = true;
            }
            Op::Make {
                id: dice.pick(&IDS).into(),
                parent: any(dice),
                name: dice.pick(&NAMES).into(),
                things: is_things,
                blob: contents.then(|| dice.roll(BLOBS)),
                records,
                user: dice.one_in(3),
                along,
            }
        }
        18..=29 => {
            let pages = model.nodes.iter().filter(|(_, n)| !n.things);
            let pages: Vec<_> = pages.map(|(id, _)| id.as_str()).collect();
            Op::Write {
                node: dice.pick(&pages).into(),
                blob: dice.roll(BLOBS),
                based: based(dice),
                along: along(dice),
            }
        }
        30..=54 => {
            let mut along = along(dice);
            if dice.one_in(8) {
                along.only_for = Some("a".into());
            }
            Op::Things {
                node: any(dice),
                changes: things(dice),
                based: based(dice),
                along,
            }
        }
        55..=59 => {
            let due: Vec<_> = model.wakes.iter().filter(|w| w.at <= at(n)).collect();
            let Some(first) = due.first() else {
                return Op::Tidy;
            };
            let same = |w: &&&Woken| (&w.node, &w.user) == (&first.node, &first.user);
            let last = due.iter().filter(same).map(|w| w.number).max();
            let along = Along {
                ran: last,
                memo: Some(n as i64),
                ..along(dice)
            };
            let along = Along {
                tell: vec![],
                ..along
            };
            Op::Things {
                node: first.node.clone(),
                changes: vec![],
                based: Based::Now,
                along,
            }
        }
        60..=72 => {
            let some = 1 + usize::from(dice.one_in(3));
            let edits = (0..some).map(|_| (any(dice), set(dice))).collect();
            Op::Edits(edits, dice.one_in(10))
        }
        73..=79 => {
            let (node, stale) = (any(dice), dice.one_in(10));
            // An empty top could be removed, and that would be the end.
            match node == "top" {
                true => Op::Tidy,
                false => Op::Delete { node, stale },
            }
        }
        80 => Op::Folder(any(dice)),
        81 | 82 => Op::Fill(any(dice), dice.roll(5000) as usize),
        83 | 84 => {
            let owner = dice.one_in(2).then(|| any(dice));
            let value = (!dice.one_in(3)).then_some(n as i64);
            Op::Keep(dice.pick(&KEYS).into(), owner, value)
        }
        85 => Op::Tell(any(dice), telling(dice)),
        86 | 87 => Op::See(dice.pick(&IDS).into(), dice.one_in(2).then(|| any(dice))),
        88 => {
            let record = dice.one_in(2).then(|| dice.pick(&RECORDS).into());
            Op::Point(any(dice), record, refs(dice))
        }
        89 | 90 => match n {
            0 => Op::Tidy,
            n => Op::Again(dice.roll(n as u64) as usize),
        },
        91 => Op::Waste(dice.roll(BLOBS)),
        92 => Op::Opened(any(dice)),
        93..=95 => Op::CleanUp,
        96 | 97 => Op::Tidy,
        _ => Op::Reopen,
    }
}

/// What the model says about sending an earlier request again, with other things
/// in it: the first answer, or nothing if the node has forgotten it.
fn again(model: &Model, seed: u64, earlier: usize) -> Option<(Op, String, i64)> {
    let request = format!("r{earlier}");
    if let Some((node, rev)) = model.answers.get(&request) {
        // Anything the central database looks after.
        let other = Set::Settings(-1);
        // Two, because the answer to several edits is the list of all of them.
        let op = Op::Edits(
            vec![("top".into(), other.clone()), ("top".into(), other)],
            false,
        );
        return Some((op, node.clone(), *rev));
    }
    let knows = |(_, node): &(&String, &Node)| node.answers.contains_key(&request);
    let (id, node) = model.nodes.iter().find(knows)?;
    let changes = vec![Change::Put(thing(
        "r1",
        json!({ "title": format!("not this, {seed}") }),
    ))];
    let op = Op::Things {
        node: id.clone(),
        changes,
        based: Based::Old,
        along: Along::default(),
    };
    Some((op, id.clone(), node.answers[&request]))
}

/// Does one step in the store. `model` is what is there before it.
fn act(
    store: &mut Option<Store>,
    folder: &Path,
    model: &Model,
    op: &Op,
    n: usize,
    request: &str,
) -> Result<Option<Saved>> {
    if matches!(op, Op::Reopen) {
        drop(store.take());
        *store = Some(Store::open(folder)?);
        return Ok(None);
    }
    let store = store.as_ref().unwrap();
    let by = By {
        user: Some("a".into()),
        ..by(at(n), request)
    };
    let kind_of = |node: &str| match model.nodes.get(node) {
        Some(node) if node.things => things(),
        _ => page_with_things(),
    };
    let put = |blob: u64| store.put_blob("files", &mut text(blob).as_bytes());
    let hold = |names: BTreeSet<String>, tell: &[Telling], also: Option<u64>| {
        let told = tell.iter().filter_map(|t| t.blob);
        let told: BTreeSet<u64> = told.chain(also).collect();
        let all = (0..BLOBS).filter(|b| told.contains(b) || names.contains(&name_of(&text(*b))));
        all.map(put).collect::<Result<Vec<Held>>>()
    };
    let tells = |all: &[Telling]| -> Vec<Tell> {
        let tell = |tell: &Telling| Tell {
            user: tell.user.clone(),
            group: tell.group.clone(),
            value: json!(tell.value),
            blob: tell.blob.map(|blob| Blob {
                id: name_of(&text(blob)),
                bytes: text(blob).len() as u64,
            }),
        };
        all.iter().map(tell).collect()
    };
    let said = |along: &Along| -> Vec<Activity> {
        let values = fields(json!({ "what": format!("at step {n}"), "title": "x" }));
        Vec::from_iter(along.say.then(|| Activity::new("said", values)))
    };
    let base = |based: Based, now: i64| match based {
        Based::Now => Base::Whole(now),
        Based::Old => Base::Whole(now - 1),
        Based::Touched(back) => Base::Touched(now - back),
    };
    let save = |node: &str, along: &Along, base: Base, changes: Vec<Change>, blobs| {
        let runs = along.memo.is_some() || along.ran.is_some();
        let wake = |(at, mine)| Wake {
            runner: "send".into(),
            at,
            mine,
        };
        store.save(Save {
            runner: runs.then(|| "send".into()),
            woken: along.ran.map(|number| ("send".into(), number)),
            outcome: Outcome {
                changes,
                memo: json!(along.memo),
                activity: said(along),
                wakes: along.wake.map(wake).into_iter().collect(),
                reply: json!({ "step": n }),
                ..Outcome::default()
            },
            blobs,
            tell: tells(&along.tell),
            only_for: along.only_for.clone(),
            ..super::kinds::save(node, kind_of(node), by.clone(), base, vec![])
        })
    };
    let done = match op {
        Op::Make {
            id,
            parent,
            name,
            things: is_things,
            blob,
            records,
            user,
            along,
        } => {
            let kind = if *is_things { things() } else { page() };
            let mut new = create(id, Some(parent), kind, by.clone());
            new.name = name.clone();
            new.outcome.changes = records.clone();
            new.outcome.activity = said(along);
            if let Some(blob) = blob {
                new.outcome.changes.push(Change::Contents(Blob {
                    id: name_of(&text(*blob)),
                    bytes: text(*blob).len() as u64,
                }));
            }
            if along.hold {
                new.blobs = hold(blobs_of(records), &along.tell, *blob)?;
            }
            new.tell = tells(&along.tell);
            if *user {
                new.also = vec![To::Account(Some(Account::default()))];
            }
            store.create(new)?
        }
        Op::Write {
            node,
            blob,
            based,
            along,
        } => {
            let blobs = if along.hold {
                hold(BTreeSet::new(), &along.tell, Some(*blob))?
            } else {
                vec![]
            };
            let now = model.nodes.get(node).map_or(0, |n| n.rev);
            let contents = Change::Contents(Blob {
                id: name_of(&text(*blob)),
                bytes: text(*blob).len() as u64,
            });
            save(node, along, base(*based, now), vec![contents], blobs)?
        }
        Op::Things {
            node,
            changes,
            based,
            along,
        } => {
            let blobs = if along.hold {
                hold(blobs_of(changes), &along.tell, None)?
            } else {
                vec![]
            };
            let now = model.nodes.get(node).map_or(0, |n| n.inside.unwrap_or(0));
            let is_page = model.nodes.get(node).is_some_and(|n| !n.things);
            if is_page && changes.is_empty() {
                // Nothing in it says that it is about records.
                let now = model.nodes[node].rev;
                save(node, along, base(*based, now), vec![], blobs)?
            } else {
                save(node, along, base(*based, now), changes.clone(), blobs)?
            }
        }
        Op::Edits(all, stale) => {
            let edits = all.iter().enumerate().map(|(i, (node, set))| {
                let to = match set.clone() {
                    Set::Place(parent, name) => To::Place { parent, name },
                    Set::Settings(value) => To::Settings(json!(value)),
                    Set::Share(user, level) => To::Share {
                        user,
                        share: level.map(share),
                    },
                    Set::Account(avatar) => To::Account(avatar.map(|avatar| Account {
                        avatar,
                        disabled: None,
                    })),
                    Set::Trashed(it) => To::Trashed(it),
                    Set::Limited(it) => To::Limited(it),
                    Set::Link(it) => To::Link(it),
                    Set::Secret(name, secret) => To::Secret {
                        name,
                        secret: secret.map(Secret::new),
                    },
                };
                let old = *stale && i + 1 == all.len();
                Edit {
                    node: node.clone(),
                    by: by.clone(),
                    base: model.nodes.get(node).map_or(0, |n| n.rev) - i64::from(old),
                    to,
                    said: vec![],
                    tell: vec![],
                }
            });
            let mut edits: Vec<Edit> = edits.collect();
            match edits.len() {
                1 => store.edit(edits.remove(0))?,
                _ => store.edit_all(edits)?.remove(0),
            }
        }
        Op::Delete { node, stale } => store.delete(Delete {
            node: node.clone(),
            by,
            base: model.nodes.get(node).map_or(0, |n| n.rev) - i64::from(*stale),
            said: vec![],
        })?,
        Op::Folder(node) => {
            store.folder(node)?;
            return Ok(None);
        }
        Op::Fill(node, bytes) => {
            let folder = store.folder(node)?;
            std::fs::write(folder.join("file"), "x".repeat(*bytes)).unwrap();
            assert_eq!(store.measure(node)?, *bytes as u64);
            return Ok(None);
        }
        Op::Keep(key, owner, value) => {
            store.keep(vec![Keep {
                kind: "some".into(),
                key: key.clone(),
                owner: owner.clone(),
                value: value.map(Into::into),
            }])?;
            return Ok(None);
        }
        Op::Tell(node, telling) => {
            store.tell(node, by, tells(std::slice::from_ref(telling)))?;
            return Ok(None);
        }
        Op::See(user, node) => {
            let which = node.clone().map_or(Which::All, Which::Node);
            store.see(user, which, at(n))?;
            return Ok(None);
        }
        Op::Point(node, record, to) => {
            store.point(&source(node, record.as_deref()), to.clone())?;
            return Ok(None);
        }
        Op::Waste(blob) => {
            drop(put(*blob)?);
            return Ok(None);
        }
        Op::Opened(node) => {
            store.opened(Opened {
                node: node.clone(),
                item: None,
                by,
            });
            return Ok(None);
        }
        Op::CleanUp => {
            store.clean_up()?;
            return Ok(None);
        }
        Op::Tidy => {
            store.tidy()?;
            return Ok(None);
        }
        Op::Again(_) | Op::Reopen => return Ok(None),
    };
    Ok(Some(done))
}

/// What is different between two lists of lines.
fn difference(found: &[String], expected: &[String]) -> Option<String> {
    let missing = |a: &[String], b: &[String]| -> Vec<String> {
        a.iter().filter(|line| !b.contains(line)).cloned().collect()
    };
    let (more, less) = (missing(found, expected), missing(expected, found));
    let same = found.len() == expected.len() && more.is_empty() && less.is_empty();
    (!same).then(|| format!("the store has {more:#?}\nand should have {less:#?}"))
}

/// Does a step in the store and in the model, and compares the answers.
fn both(store: &mut Option<Store>, folder: &Path, model: &mut Model, seed: u64, n: usize) {
    let op = plan(model, seed, n);
    if let Op::Again(earlier) = op {
        if let Some((op, node, rev)) = again(model, seed, earlier) {
            let request = format!("r{earlier}");
            let answer = act(store, folder, model, &op, n, &request)
                .unwrap()
                .unwrap();
            assert!(answer.repeated, "step {n} sent {request} again: {answer:?}");
            assert_eq!((answer.node, answer.rev), (node, rev), "step {n}");
        }
        return;
    }
    let before = model.clone();
    let expected = model.tell(&op, n);
    let answer = act(store, folder, &before, &op, n, &format!("r{n}"));
    let same = match (&answer, &expected) {
        (Ok(Some(saved)), Ok(Some(expected))) => {
            saved.shown && (&saved.node, saved.rev) == (&expected.0, expected.1)
        }
        (Ok(None), Ok(None)) => true,
        (Err(e), Err(expected)) => refusal(e) == *expected,
        _ => false,
    };
    assert!(
        same,
        "step {n}, {op:?}: {answer:?}, and expected {expected:?}"
    );
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|n| n.parse().unwrap())
}

/// In the child: looks at what is there, and goes on with the story.
pub fn scenario(folder: &Path) {
    let (seed, length) = (number(SEED).unwrap(), number(LENGTH).unwrap() as usize);
    let path = folder.join("journal");
    let steps = journal(&path);
    let done = steps.iter().filter(|(_, confirmed)| *confirmed).count();
    let journal = Journal::open(&path);
    let folder = &folder.join("store");
    let mut store = Some(Store::open(folder).unwrap());
    let mut model = Model::top();
    let top = store.as_ref().unwrap().entry("top");
    if done == 0 && steps.is_empty() {
        if top.is_err() {
            let mut top = create("top", None, page(), by(1, "top"));
            top.kind = page();
            store.as_ref().unwrap().create(top).unwrap();
        }
    } else {
        top.unwrap();
    }
    let tell = |model: &mut Model, n: usize| {
        let op = plan(model, seed, n);
        if !matches!(op, Op::Again(_)) {
            let _ = model.tell(&op, n);
        }
        op
    };
    // Looking hands out what is due, so it matters later when that was.
    let looks = folder.with_extension("looks");
    let looked = std::fs::read_to_string(&looks).unwrap_or_default();
    let looked: BTreeSet<usize> = looked.lines().map(|n| n.parse().unwrap()).collect();
    let note_look = |n: usize| {
        let mut to = std::fs::File::options();
        let mut to = to.create(true).append(true).open(&looks).unwrap();
        to.write_all(format!("{n}\n").as_bytes()).unwrap();
    };
    for n in 0..done {
        if looked.contains(&n) {
            model.hand_out();
        }
        tell(&mut model, n);
    }
    if looked.contains(&done) {
        model.hand_out();
    }
    let look = |store: &Option<Store>, model: &mut Model, n: usize, when: &str| {
        note_look(n);
        model.hand_out();
        assert_eq!(recount(folder), Vec::<String>::new(), "{when}");
        let found = found(store.as_ref().unwrap(), folder).lines();
        if let Some(wrong) = difference(&found, &model.lines()) {
            panic!("{when}: {wrong}");
        }
    };
    let mut next = done;
    if steps.len() > done {
        // Something was tried. It happened or it did not.
        let mut after = model.clone();
        let op = tell(&mut after, done);
        let found = found(store.as_ref().unwrap(), folder).lines();
        let happened = difference(&found, &after.lines());
        let did_not = difference(&found, &model.lines());
        // A folder and what is in it are made one by one.
        let by_itself = matches!(op, Op::Fill(..) | Op::Folder(_));
        if happened.is_some() && did_not.is_some() && !by_itself {
            panic!(
                "after step {done}, {op:?}, it is neither before nor after: {}",
                did_not.unwrap_or_default()
            );
        }
        // A save may leave nothing that can be seen, and then only its request
        // tells that it was made.
        let known = match &op {
            Op::Write { node, .. } | Op::Things { node, .. } => {
                let answered = store.as_ref().unwrap().answered(node, &format!("r{done}"));
                answered.is_ok_and(|answer| answer.is_some())
            }
            _ => false,
        };
        let was_made = happened.is_none() && (did_not.is_some() || known);
        // What was due was handed out after the step if it was made, and before it
        // if it is still to come.
        if !was_made {
            note_look(done);
        }
        if was_made {
            if op.has_request() && !matches!(op, Op::Again(_)) {
                let request = format!("r{done}");
                let answer = act(&mut store, folder, &model, &op, done, &request);
                assert!(
                    matches!(&answer, Ok(Some(saved)) if saved.repeated),
                    "step {done} was sent again, {op:?}: {answer:?}"
                );
            }
            note_look(done + 1);
            journal.confirmed(&json!(done));
            model = after;
            next += 1;
        }
        model.hand_out();
    }
    if next == done && steps.len() == done || next > done {
        look(&store, &mut model, next, &format!("before step {next}"));
    }
    for n in next..length {
        journal.trying(&json!(n));
        both(&mut store, folder, &mut model, seed, n);
        journal.confirmed(&json!(n));
        if n % 25 == 24 {
            look(&store, &mut model, n + 1, &format!("after step {n}"));
        }
    }
    look(&store, &mut model, length, "at the end");
    drop(store);
    assert_eq!(recount(folder), Vec::<String>::new(), "once it is closed");
}

/// Tells one story to its end, however often the program dies on the way. With a
/// flaw, somebody has to notice it.
fn story(seed: u64, length: usize, flaw: &str) -> std::result::Result<usize, String> {
    let home = tempfile::tempdir().unwrap();
    let mut dice = Dice::new(seed, 1 << 30);
    let (seed_text, length) = (seed.to_string(), length.to_string());
    let how = format!("{},{flaw}", QUICK.1);
    for deaths in 0.. {
        // Now and then while it opens the store, which passes about 20 places.
        let after = match dice.roll(5) {
            0 => 1 + dice.roll(40),
            _ => 20 + dice.roll(900),
        };
        // In the end it has to get through.
        let after = if deaths > 400 { 0 } else { after };
        let after = after.to_string();
        let extra = [
            (BROKEN, how.as_str()),
            (SEED, seed_text.as_str()),
            (LENGTH, length.as_str()),
            (DIE_AFTER, after.as_str()),
        ];
        let child = start("store: random", home.path(), &extra);
        let done = child.wait_with_output().unwrap();
        if done.status.success() {
            return Ok(deaths);
        }
        if !was_killed(done.status) {
            let said = String::from_utf8_lossy(&done.stderr);
            return Err(format!("NBK_SEED={seed}, after {deaths} deaths: {said}"));
        }
    }
    unreachable!("it goes on until it returns")
}

/// How long a story is. Most of the time goes to starting programs.
const STEPS: usize = 220;

#[test]
fn a_random_story_is_true_however_often_it_dies() {
    let seeds: Vec<u64> = match (number(SEED), number(STORIES)) {
        (Some(seed), None) => vec![seed],
        (first, stories) => {
            let first = first.unwrap_or_else(|| super::kill::chance(1 << 30) as u64);
            (first..first + stories.unwrap_or(4)).collect()
        }
    };
    println!("seeds {seeds:?}");
    let wrong = std::sync::Mutex::new(Vec::new());
    side_by_side(&seeds, |seed| {
        if let Err(said) = story(*seed, STEPS, "") {
            wrong.lock().unwrap().push(said);
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// How many stories it takes until one of them goes wrong with a flaw.
fn found_after(flaw: &str) -> Option<u64> {
    (0..20).find(|seed| story(*seed, STEPS, flaw).is_err())
}

#[test]
fn a_random_story_notices_a_broken_store() {
    let flaws = [
        "counts a repeated note twice",
        "mentions a blob before it is in place",
        "saves records and their note separately",
        "does not mark a file before changing it",
        "removes a file before its node",
        "logs a repeated line twice",
        "confirms before saving",
    ];
    let missed = std::sync::Mutex::new(Vec::new());
    side_by_side(&flaws, |flaw| match found_after(flaw) {
        Some(seed) => println!("{flaw}: seen in story {seed}"),
        None => missed.lock().unwrap().push(*flaw),
    });
    assert_eq!(missed.into_inner().unwrap(), Vec::<&str>::new());
}
