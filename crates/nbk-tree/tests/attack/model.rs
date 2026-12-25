//! Who may see what, worked out in the slowest and plainest way there is. Nothing
//! is kept, and nothing is shared with the code it is compared with.

use nbk_core::{Caller, Level, name_key};
use std::collections::{BTreeMap, BTreeSet};

/// The ref of a node. A user is named by the ref of their folder.
pub type Id = String;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub level: Level,
    pub only_here: bool,
    pub until: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Folder,
    /// The folder of an avatar that a person signs in to.
    Person,
    /// And of one that nobody signs in to.
    Avatar,
    Text,
    Board,
    Link,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The number of its first name, for an order that is the same in every run
    /// with the same seed. IDs are not.
    pub born: usize,
    pub parent: Option<Id>,
    pub name: String,
    pub what: What,
    pub limited: bool,
    /// Whether it was put in the trash itself, and not a folder it is in.
    pub trashed: bool,
    pub shares: BTreeMap<Id, Share>,
    pub link: Option<Id>,
    /// The size of what is in it now, for everybody to see.
    pub bytes: u64,
    /// The words that whoever can open it may know.
    pub words: BTreeSet<String>,
    /// What it was called before, and the folder it was in then. History tells
    /// that to whoever can open that folder.
    pub past: Vec<(Id, BTreeSet<String>)>,
    /// The folders it was moved from, and when: how much was done by then.
    pub from: Vec<(Id, usize)>,
    /// The words only one user may know, by user.
    pub drafts: BTreeMap<Id, BTreeSet<String>>,
    /// What is in it right now: its text, or its notes.
    pub says: Vec<String>,
    /// And the draft of each user.
    pub drafting: BTreeMap<Id, String>,
}

/// Something that acts as a user, the way it was made.
#[derive(Clone, Debug)]
pub struct Seat {
    pub name: &'static str,
    pub caller: Caller,
    pub user: Id,
    /// Whether an AI does this. It has what its avatar has, and opens nothing to
    /// everybody.
    pub mcp: bool,
    pub most: Level,
    pub only: Option<BTreeSet<Id>>,
    /// Its connection, if somebody can cut it off.
    pub connection: Option<String>,
    /// Who it really is.
    pub really: Option<Id>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub now: i64,
    pub top: Id,
    pub nodes: BTreeMap<Id, Node>,
    /// Users that are turned off.
    pub off: BTreeSet<Id>,
    /// Connections that are cut off.
    pub cut: BTreeSet<String>,
}

impl Model {
    pub fn holds_nodes(&self, id: &str) -> bool {
        matches!(
            self.nodes[id].what,
            What::Folder | What::Person | What::Avatar
        )
    }

    /// Every node, the oldest first.
    pub fn all(&self) -> Vec<Id> {
        let mut all: Vec<_> = self.nodes.iter().collect();
        all.sort_by_key(|(_, node)| (node.born, node.name.clone()));
        all.into_iter().map(|(id, _)| id.clone()).collect()
    }

    pub fn is_user(&self, id: &str) -> bool {
        matches!(self.nodes[id].what, What::Person | What::Avatar)
    }

    /// A node and everything above it, up to the top.
    pub fn up(&self, id: &str) -> Vec<Id> {
        let mut out = vec![id.to_owned()];
        while let Some(above) = &self.nodes[out.last().unwrap()].parent {
            out.push(above.clone());
        }
        out
    }

    pub fn is_in(&self, id: &str, folder: &str) -> bool {
        self.up(id).iter().any(|above| above == folder)
    }

    /// What a user may do at a node. Every share they have above is followed down
    /// by itself, and the best one that arrives counts.
    pub fn level_of(&self, user: &str, id: &str) -> Option<Level> {
        let up = self.up(id);
        let mut best = None;
        for (steps, from) in up.iter().enumerate() {
            let at = &self.nodes[from];
            let mut given: Vec<Share> = at.shares.get(user).copied().into_iter().collect();
            if from == user {
                given.push(Share {
                    level: Level::Admin,
                    only_here: false,
                    until: None,
                });
            }
            for share in given {
                let over = share.until.is_some_and(|end| self.now >= end);
                let far = share.only_here && !(steps == 0 || steps == 1 && !self.holds_nodes(id));
                // Everything it has to get into on the way, and not where it
                // starts.
                let stopped = up[..steps].iter().any(|into| {
                    self.is_user(into) || self.nodes[into].limited && share.level < Level::Admin
                });
                if !over && !far && !stopped {
                    best = best.max(Some(share.level));
                }
            }
        }
        best
    }

    /// The same for something that acts as a user.
    pub fn level(&self, seat: &Seat, id: &str) -> Option<Level> {
        let inside = |only: &BTreeSet<Id>| self.up(id).iter().any(|above| only.contains(above));
        if !seat.only.as_ref().is_none_or(inside) {
            return None;
        }
        Some(self.level_of(&seat.user, id)?.min(seat.most))
    }

    pub fn opens(&self, seat: &Seat, id: &str) -> bool {
        self.level(seat, id).is_some()
    }

    pub fn in_trash(&self, id: &str) -> bool {
        self.up(id).iter().any(|above| self.nodes[above].trashed)
    }

    /// Whether something that was done to a node is part of a past that they do not
    /// hear of: later it was moved, or a folder it is in, from where they cannot
    /// look.
    pub fn before_their_time(&self, seat: &Seat, id: &str, at: usize) -> bool {
        let up = self.up(id);
        up.iter().any(|one| {
            let node = &self.nodes[one];
            node.from.iter().any(|(from, then)| {
                let here = node.parent.as_ref() == Some(from);
                *then > at && !here && self.nodes.contains_key(from) && !self.opens(seat, from)
            })
        })
    }

    /// Whether they may know that it is there, and what it is called.
    pub fn sees(&self, seat: &Seat, id: &str) -> bool {
        let above = self.nodes[id].parent.as_ref();
        let level = self.level(seat, id);
        // What is in the trash is gone for whoever cannot put it back. If it went
        // there with its folder, whoever can put that back still sees all the names.
        let back = |id: &str| self.level(seat, id) >= Some(Level::Write);
        let along = !self.nodes[id].trashed && above.is_some_and(|above| back(above));
        match self.in_trash(id) {
            true => back(id) || along,
            false => level.is_some() || above.is_some_and(|above| self.opens(seat, above)),
        }
    }

    /// Whether it can be used at all right now.
    pub fn works(&self, seat: &Seat) -> bool {
        let user = !self.off.contains(&seat.user);
        let really = seat.really.as_ref().is_none_or(|who| {
            !self.off.contains(who) && self.level_of(who, &self.top) == Some(Level::Admin)
        });
        let on = |id: &String| !self.cut.contains(id);
        seat.connection.as_ref().is_none_or(on) && user && really
    }

    pub fn children(&self, id: &str) -> Vec<Id> {
        let all = self.nodes.iter();
        let inside = all.filter(|(_, node)| node.parent.as_deref() == Some(id) && !node.trashed);
        let mut inside: Vec<_> = inside.map(|(id, _)| id.clone()).collect();
        inside.sort_by_key(|id| name_key(&self.nodes[id].name));
        inside
    }

    pub fn below(&self, id: &str) -> Vec<Id> {
        let all = self.nodes.keys();
        all.filter(|one| self.is_in(one, id)).cloned().collect()
    }

    /// The size with everything in it, or `None` if the number would tell.
    pub fn total(&self, seat: &Seat, id: &str) -> Option<u64> {
        let below = self.below(id);
        let all = below.iter().all(|one| self.opens(seat, one));
        // What is in the trash is gone for whoever cannot put it back.
        let reads = self.level(seat, id) < Some(Level::Write);
        let there = |one: &&Id| !reads || !self.in_trash(one);
        let there = below.iter().filter(there);
        all.then(|| there.map(|one| self.nodes[one].bytes).sum())
    }

    /// Something in a folder by its name.
    pub fn child(&self, folder: &str, name: &str) -> Option<Id> {
        let key = name_key(name);
        let mut all = self.children(folder).into_iter();
        all.find(|id| name_key(&self.nodes[id].name) == key)
    }

    /// Where a link leads for somebody. A link they cannot open leads nowhere, and
    /// neither does one in the trash that they cannot take out again. `None` is one
    /// to something that was deleted.
    pub fn follow(&self, seat: &Seat, id: &str) -> Option<Id> {
        let mut at = id.to_owned();
        while let Some(to) = &self.nodes.get(&at)?.link {
            let gone = self.in_trash(&at) && self.level(seat, &at) < Some(Level::Write);
            if !self.opens(seat, &at) || gone {
                break;
            }
            at = to.clone();
        }
        self.nodes.contains_key(&at).then_some(at)
    }

    pub fn path(&self, id: &str) -> String {
        let mut names: Vec<_> = self.up(id);
        names.pop();
        let names = names.iter().rev().map(|id| self.nodes[id].name.as_str());
        names.fold(String::new(), |path, name| path + "/" + name)
    }

    /// Whether somebody is Admin here for good, and could let others in again.
    fn holds_the_key(&self, user: &str, share: &Share) -> bool {
        share.level == Level::Admin
            && !share.only_here
            && share.until.is_none()
            && self.nodes[user].what == What::Person
            && !self.off.contains(user)
    }

    /// Whether nobody would be left to let others in, if this user was not
    /// counted.
    pub fn locks_out(&self, id: &str, without: &str) -> bool {
        let node = &self.nodes[id];
        if node.parent.is_some() && node.what != What::Avatar {
            return false;
        }
        let all: Vec<_> = node.shares.iter().collect();
        let mut left = all.iter().filter(|(user, _)| *user != without);
        let holds = |(user, share): &(&Id, &Share)| self.holds_the_key(user, share);
        all.iter().any(&holds) && !left.any(holds)
    }

    /// The way to something that somebody can open, as far up as they can. Whoever can
    /// put a thing back sees where that is, also if the folder went to the trash with
    /// it and they cannot put that back.
    pub fn above(&self, seat: &Seat, id: &str) -> Vec<Id> {
        let up = self.up(id).into_iter().skip(1);
        up.take_while(|up| self.opens(seat, up)).collect()
    }

    /// Every word somebody may know right now: names, texts and drafts. Each is
    /// used only once, so where it turns up says who told.
    pub fn words(&self, seat: &Seat) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for (id, node) in &self.nodes {
            if self.sees(seat, id) {
                out.extend(words_in(&node.name));
            }
            if self.sees(seat, id) && self.opens(seat, id) {
                for up in self.above(seat, id) {
                    out.extend(words_in(&self.nodes[&up].name));
                }
                for (there, name) in &node.past {
                    let stayed = node.parent.as_ref() == Some(there);
                    let there = self.nodes.contains_key(there).then_some(there);
                    // If that folder is gone, whoever ran the one above could look.
                    if stayed || there.is_none_or(|there| self.opens(seat, there)) {
                        out.extend(name.iter().cloned());
                    }
                }
                out.extend(node.words.iter().cloned());
                out.extend(node.drafts.get(&seat.user).into_iter().flatten().cloned());
            }
        }
        out
    }
}

/// Every ref in a text, without what comes after the node.
pub fn refs_in(text: &str) -> BTreeSet<Id> {
    let all = text.split("node:").skip(1);
    all.map(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        format!("node:{}", &rest[..end.unwrap_or(rest.len())])
    })
    .collect()
}

/// The words a test made up: `u12u`, in any letter case. No ID has a `u` in it, so
/// they are never there by chance.
pub fn words_in(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let text = text.to_lowercase();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('u') {
        rest = &rest[at + 1..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if end > 0 && rest[end..].starts_with('u') {
            out.insert(format!("u{}u", &rest[..end]));
            rest = &rest[end + 1..];
        }
    }
    out
}
