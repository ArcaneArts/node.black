//! A tree in memory that plays the part of `nbk-tree`. The slow and plain
//! version of who can open what is in here as well.

use crate::source::*;
use crate::{Ask, Index, Progress, Results, hold};
use nbk_core::{Error, Level, NodeId, Part, Result, Share, Time, UserId};
use nbk_driver::{Fields, Piece, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

pub const MINUTE: Time = 60_000;
pub const DAY: Time = 24 * 60 * MINUTE;
/// 2026-12-24, noon.
pub const NOW: Time = 1_798_113_600_000;

pub fn id(text: &str) -> NodeId {
    text.parse().unwrap()
}

/// A thing in a node.
#[derive(Debug, Clone)]
pub struct Thing {
    pub owner: Option<UserId>,
    pub piece: Piece,
    pub people: Vec<UserId>,
    pub changed: Time,
    pub rev: i64,
    pub gone: bool,
    /// The rest of the ref of a record whose title its text starts with, as a
    /// row's with the name of its status.
    pub with: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub spot: Spot,
    pub contents: Option<Piece>,
    pub link: Option<NodeId>,
    /// By the rest of the ref and the owner.
    pub things: BTreeMap<(String, String), Thing>,
    /// The paths of files its driver lists.
    pub listed: Vec<String>,
    rev: i64,
}

#[derive(Default)]
pub struct State {
    pub nodes: BTreeMap<NodeId, Node>,
    pub changes: Vec<Change>,
    pub people: Vec<Person>,
    pub openings: Vec<Opened>,
    pub now: Time,
    /// Nodes whose driver does not answer.
    pub broken: BTreeSet<NodeId>,
    /// Says no to everything, as the last word.
    pub refuses: bool,
    pub asked: usize,
}

#[derive(Default)]
pub struct World(pub Mutex<State>);

/// A share for good.
pub fn share(level: Level) -> Share {
    Share {
        level,
        only_here: false,
        until: None,
    }
}

impl World {
    /// The top of a tree and `/avatars`, with nobody in it.
    pub fn new() -> Self {
        let world = Self::default();
        hold(&world.0).now = NOW - 400 * DAY;
        world.node("top", None, "Harbor", "folder");
        world.node("users", Some("top"), "users", "folder");
        world
    }

    pub fn with<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        work(&mut hold(&self.0))
    }

    pub fn wait(&self, time: Time) {
        self.with(|state| state.now += time);
    }

    fn changed(state: &mut State, node: &NodeId, what: Touched) {
        let change = Change {
            number: state.changes.len() as i64 + 1,
            node: node.clone(),
            at: state.now,
            what,
        };
        state.changes.push(change);
    }

    /// Makes a node. A `folder` holds others.
    pub fn node(&self, name_id: &str, parent: Option<&str>, name: &str, kind: &str) {
        self.with(|state| {
            let node = Node {
                spot: Spot {
                    id: id(name_id),
                    parent: parent.map(id),
                    name: name.into(),
                    kind: kind.into(),
                    holds_nodes: kind == "folder" || kind == "user",
                    shares: BTreeMap::new(),
                    gate: Gate::Open,
                    trashed: false,
                    changed: state.now,
                    people: vec![],
                    has_contents: false,
                    has_inside: false,
                },
                contents: None,
                link: None,
                things: BTreeMap::new(),
                listed: vec![],
                rev: 0,
            };
            state.nodes.insert(id(name_id), node);
            Self::changed(state, &id(name_id), Touched::Node);
        });
    }

    pub fn user(&self, user: &str, name: &str, avatar: bool) {
        self.node(user, Some("users"), user, "user");
        self.edit(user, |node| node.spot.gate = Gate::Personal { avatar });
        let person = Person {
            id: id(user),
            handle: user.into(),
            name: name.into(),
            email: Some(format!("{user}@harbor.example")),
            off: false,
        };
        self.with(|state| state.people.push(person));
    }

    /// Changes something about a node itself.
    pub fn edit(&self, node: &str, work: impl FnOnce(&mut Node)) {
        self.with(|state| {
            let Some(it) = state.nodes.get_mut(&id(node)) else {
                return;
            };
            work(it);
            Self::changed(state, &id(node), Touched::Node);
        });
    }

    pub fn share(&self, node: &str, user: &str, share: Option<Share>) {
        self.edit(node, |node| {
            match share {
                Some(share) => node.spot.shares.insert(id(user), share),
                None => node.spot.shares.remove(&id(user)),
            };
        });
    }

    pub fn write(&self, node: &str, title: &str, text: &str) {
        self.with(|state| {
            let now = state.now;
            let Some(it) = state.nodes.get_mut(&id(node)) else {
                return;
            };
            it.contents = Some(Piece {
                title: title.into(),
                text: text.into(),
                ..Piece::default()
            });
            (it.spot.has_contents, it.spot.changed) = (true, now);
            Self::changed(state, &id(node), Touched::Contents);
        });
    }

    /// Adds or replaces a record, with the time it has now.
    pub fn put(&self, node: &str, part: &str, owner: Option<&str>, piece: Piece) {
        self.with(|state| {
            let now = state.now;
            let Some(it) = state.nodes.get_mut(&id(node)) else {
                return;
            };
            it.rev += 1;
            it.spot.has_inside = true;
            let from = piece.facts.get("from").and_then(Value::as_str);
            let people = from
                .and_then(|from| from.parse().ok())
                .into_iter()
                .collect();
            let thing = Thing {
                owner: owner.map(id),
                piece,
                people,
                changed: now,
                rev: it.rev,
                gone: false,
                with: None,
            };
            it.things
                .insert((part.into(), owner.unwrap_or("").into()), thing);
            Self::changed(state, &id(node), Touched::Inside);
        });
    }

    /// Says which files its driver lists in it now.
    pub fn list(&self, node: &str, paths: &[&str]) {
        self.with(|state| {
            let it = state.nodes.get_mut(&id(node)).unwrap();
            it.spot.has_inside = true;
            it.listed = paths.iter().map(|path| (*path).to_owned()).collect();
            Self::changed(state, &id(node), Touched::Inside);
        });
    }

    /// Makes the text of a record start with the title of another one.
    pub fn made_with(&self, node: &str, part: &str, with: &str) {
        self.with(|state| {
            let it = state.nodes.get_mut(&id(node)).unwrap();
            let thing = it.things.get_mut(&(part.into(), String::new()));
            thing.unwrap().with = Some(with.into());
        });
    }

    /// A message with a time.
    pub fn say(&self, node: &str, part: &str, from: &str, text: &str) {
        let when = self.with(|state| state.now);
        let mut facts = Fields::new();
        facts.insert("from".into(), from.into());
        let piece = Piece {
            title: text.chars().take(60).collect(),
            text: text.into(),
            when: Some(when),
            facts,
            ..Piece::default()
        };
        self.put(node, part, None, piece);
    }

    pub fn take(&self, node: &str, part: &str, owner: Option<&str>) {
        self.with(|state| {
            let Some(it) = state.nodes.get_mut(&id(node)) else {
                return;
            };
            it.rev += 1;
            let rev = it.rev;
            if let Some(thing) = it
                .things
                .get_mut(&(part.into(), owner.unwrap_or("").into()))
            {
                (thing.rev, thing.gone) = (rev, true);
            }
            Self::changed(state, &id(node), Touched::Inside);
        });
    }

    /// Removes an empty node for good.
    pub fn delete(&self, node: &str) {
        self.with(|state| {
            state.nodes.remove(&id(node));
            Self::changed(state, &id(node), Touched::Node);
        });
    }

    pub fn viewer(&self, user: &str) -> Viewer {
        Viewer {
            user: id(user),
            only: None,
            now: self.with(|state| state.now),
        }
    }

    /// Lets the index work until there is nothing left to do.
    pub fn index(&self, index: &Index) -> Progress {
        loop {
            let progress = index.work(self).unwrap();
            if progress.waiting == 0 {
                return progress;
            }
        }
    }

    pub fn page(&self, index: &Index, user: &str, ask: &Ask) -> Results {
        index.search(self, &self.viewer(user), ask).unwrap()
    }

    /// The refs a user finds, best first.
    pub fn find(&self, index: &Index, user: &str, text: &str) -> Vec<String> {
        let ask = Ask {
            text: text.into(),
            limit: 50,
            ..Ask::default()
        };
        let page = self.page(index, user, &ask);
        page.items
            .iter()
            .map(|found| found.r#ref.to_string())
            .collect()
    }
}

impl State {
    /// The way up from a node, itself first.
    fn up<'a>(&'a self, node: &NodeId) -> impl Iterator<Item = &'a Node> {
        let first = self.nodes.get(node);
        std::iter::successors(first, |it| self.nodes.get(it.spot.parent.as_ref()?))
    }

    /// Whether somebody can open a node. This follows the words of
    /// `docs/DESIGN.md`, one after the other, and nothing in it is quick.
    pub fn opens(&self, viewer: &Viewer, node: &NodeId) -> bool {
        let user = &viewer.user;
        let Some(it) = self.nodes.get(node) else {
            return false;
        };
        if self.up(node).any(|it| it.spot.trashed) {
            return false;
        }
        if let Some(only) = &viewer.only
            && !self.up(node).any(|it| only.contains(&it.spot.id))
        {
            return false;
        }
        let mut admins_only = false;
        for (steps, above) in self.up(node).enumerate() {
            if let Some(share) = above.spot.shares.get(user) {
                // Only this folder: the folder, and the files straight in it.
                let reaches =
                    steps == 0 || !share.only_here || (steps == 1 && !it.spot.holds_nodes);
                let runs = share.until.is_none_or(|until| viewer.now < until);
                if reaches && runs && (!admins_only || share.level == Level::Admin) {
                    return true;
                }
            }
            match above.spot.gate {
                Gate::Open => {}
                Gate::Limited => admins_only = true,
                Gate::Personal { avatar } => {
                    // A person is Admin of their own folder, and an avatar is not.
                    return above.spot.id == *user && !(admins_only && avatar);
                }
            }
        }
        false
    }

    pub fn is_below(&self, node: &NodeId, above: &NodeId) -> bool {
        self.up(node).skip(1).any(|it| it.spot.id == *above)
    }
}

impl Source for World {
    fn last_change(&self) -> Result<i64> {
        Ok(self.with(|state| state.changes.len() as i64))
    }
    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Change>> {
        let page = |state: &mut State| {
            let rest = state.changes.iter().skip(after.max(0) as usize);
            rest.take(limit).cloned().collect()
        };
        Ok(self.with(page))
    }
    fn spot(&self, node: &NodeId) -> Result<Option<Spot>> {
        Ok(self.with(|state| state.nodes.get(node).map(|it| it.spot.clone())))
    }
    fn top(&self) -> Result<Option<Spot>> {
        self.spot(&id("top"))
    }
    fn inside(&self, node: &NodeId, after: Option<&NodeId>, limit: usize) -> Result<Vec<Spot>> {
        Ok(self.with(|state| {
            let all = state.nodes.values().map(|it| &it.spot);
            let inside = all.filter(|spot| spot.parent.as_ref() == Some(node));
            let rest = inside.filter(|spot| after.is_none_or(|after| spot.id > *after));
            rest.take(limit).cloned().collect()
        }))
    }
    fn moved(&self, node: &NodeId, after: &str, limit: usize) -> Result<Moves> {
        let after: i64 = after.parse().unwrap_or(0);
        Ok(self.with(|state| {
            let Some(it) = state.nodes.get(node) else {
                return Moves::default();
            };
            let mut all: Vec<_> = it
                .things
                .iter()
                .filter(|(_, thing)| thing.rev > after)
                .collect();
            all.sort_by_key(|(_, thing)| thing.rev);
            let more = all.len() > limit;
            all.truncate(limit);
            let mark = all.last().map_or(after, |(_, thing)| thing.rev).to_string();
            let moved = |((part, _), thing): (&(String, String), &Thing)| Moved {
                part: part_of(node, part),
                owner: thing.owner.clone(),
                gone: thing.gone,
            };
            let all = all.into_iter().map(moved).collect();
            Moves { all, mark, more }
        }))
    }
    fn scrape(&self, node: &NodeId, thing: Option<&Moved>) -> Result<Option<Scraped>> {
        self.with(|state| {
            state.asked += 1;
            if state.broken.contains(node) {
                return Err(Error::Unavailable {
                    what: "the driver".into(),
                });
            }
            let Some(it) = state.nodes.get(node) else {
                return Ok(None);
            };
            let stamp = stamp(it, thing).unwrap_or_default();
            let Some(moved) = thing else {
                let pieces = it.contents.clone().map(|piece| vec![piece]);
                return Ok(pieces.map(|pieces| Scraped {
                    pieces,
                    stamp,
                    ..Scraped::default()
                }));
            };
            let kind = |with: &String| with[1..].split('/').next().unwrap().to_owned();
            Ok(it.thing(moved).map(|thing| Scraped {
                pieces: vec![it.piece(thing)],
                people: thing.people.clone(),
                changed: Some(thing.changed),
                stamp,
                needs: thing.with.iter().map(kind).collect(),
            }))
        })
    }
    fn names(&self, node: &NodeId, stamp: &str) -> Result<Option<Names>> {
        self.with(|state| {
            if state.broken.contains(node) {
                return Err(Error::Unavailable {
                    what: "the driver".into(),
                });
            }
            let all = state.nodes.get(node).map(|it| it.listed.clone());
            let all = all.unwrap_or_default();
            let now = format!("{all:?}");
            Ok((now != stamp).then_some(Names { all, stamp: now }))
        })
    }
    fn still(&self, node: &NodeId, thing: Option<&Moved>, was: &str) -> Result<bool> {
        let now = self.with(|state| stamp(state.nodes.get(node)?, thing));
        Ok(now.as_deref() == Some(was))
    }
    fn people(&self) -> Result<Vec<Person>> {
        Ok(self.with(|state| state.people.clone()))
    }
    fn openings(&self, before: Time, limit: usize) -> Result<Vec<Opened>> {
        Ok(self.with(|state| {
            let mut all: Vec<_> = state
                .openings
                .iter()
                .filter(|it| it.at < before)
                .cloned()
                .collect();
            all.sort_by_key(|it| std::cmp::Reverse(it.at));
            all.truncate(limit);
            all
        }))
    }
    fn opens(&self, viewer: &Viewer, node: &NodeId) -> Result<bool> {
        Ok(self.with(|state| {
            let link = state.nodes.get(node).and_then(|it| it.link.clone());
            let leads = link.is_none_or(|to| state.opens(viewer, &to));
            !state.refuses && leads && state.opens(viewer, node)
        }))
    }
}

impl Node {
    fn thing(&self, moved: &Moved) -> Option<&Thing> {
        let owner = moved.owner.as_ref().map_or("", NodeId::as_str);
        let key = (
            crate::feed::rest(&self.spot.id, &moved.part),
            owner.to_owned(),
        );
        self.things.get(&key).filter(|thing| !thing.gone)
    }

    /// What there is to find in a record right now.
    pub fn piece(&self, thing: &Thing) -> Piece {
        let mut piece = thing.piece.clone();
        let with = thing.with.as_ref();
        let with = with.and_then(|with| self.things.get(&(with.clone(), String::new())));
        if let Some(with) = with.filter(|with| !with.gone) {
            piece.text = format!("{} {}", with.piece.title, piece.text);
        }
        piece
    }
}

fn stamp(node: &Node, thing: Option<&Moved>) -> Option<String> {
    match thing {
        None => {
            let piece = node.contents.as_ref()?;
            Some(format!("{} {piece:?}", node.spot.name))
        }
        Some(Moved {
            part: Part::Path(_),
            ..
        }) => Some(format!("{:?}", node.listed)),
        Some(moved) => node
            .thing(moved)
            .map(|thing| format!("{:?}", node.piece(thing))),
    }
}

/// `#message/m1` as a part.
pub fn part_of(node: &NodeId, part: &str) -> Part {
    let at: nbk_core::Ref = format!("node:{node}{part}").parse().unwrap();
    at.part.unwrap()
}

/// An empty index in a folder that goes away by itself.
pub fn empty() -> (tempfile::TempDir, Index) {
    let folder = tempfile::tempdir().unwrap();
    let index = Index::open(&folder.path().join("search.db")).unwrap();
    (folder, index)
}
