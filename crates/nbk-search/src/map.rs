//! The tree in memory, as little of it as it takes to say who can open what.
//!
//! Every node has a number, and so does everybody's own part of a node that
//! keeps personal records. Eight bytes each: which node it is in, its kind, and
//! a few yes-or-no answers. Who was given access is kept apart, because few
//! nodes have any of their own.
//!
//! Nothing that is worked out from this is kept from one search to the next. So
//! there is nothing that could be out of date.

use crate::source::{Gate, Spot, Viewer};
use nbk_core::{NodeId, Reach, Share, Time, UserId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The number of a node. 0 is none.
pub(crate) type Num = u32;

/// How many nodes a number has room for, see [`crate::place`].
pub(crate) const MOST: Num = 1 << crate::place::NUM_BITS;

pub(crate) const HOLDS: u16 = 1;
pub(crate) const TRASHED: u16 = 2;
pub(crate) const GONE: u16 = 4;
/// It has a [`Mark`].
pub(crate) const MARKED: u16 = 8;
/// There are records in it, or other things of its own.
pub(crate) const DEEP: u16 = 16;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Node {
    pub parent: Num,
    pub kind: u16,
    pub flags: u16,
}

impl Node {
    pub fn is(self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

/// What is special about who can open a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Mark {
    /// It was shared or limited, or is somebody's folder.
    Node {
        id: NodeId,
        shares: BTreeMap<UserId, Share>,
        limited: bool,
        /// Whose folder it is not, or whether they are an avatar.
        personal: Option<bool>,
    },
    /// One person's own part of the node it is in.
    Of(UserId),
}

impl Mark {
    /// The mark a node needs, if it needs one.
    pub fn of(spot: &Spot) -> Option<Self> {
        if spot.shares.is_empty() && spot.gate == Gate::Open {
            return None;
        }
        Some(Self::Node {
            id: spot.id.clone(),
            shares: spot.shares.clone(),
            limited: spot.gate == Gate::Limited,
            personal: match spot.gate {
                Gate::Personal { avatar } => Some(avatar),
                Gate::Open | Gate::Limited => None,
            },
        })
    }

    /// Everybody it may let in.
    fn names(&self) -> impl Iterator<Item = &UserId> {
        let (shares, own) = match self {
            Self::Node {
                id,
                shares,
                personal,
                ..
            } => (Some(shares.keys()), personal.map(|_| id)),
            Self::Of(user) => (None, Some(user)),
        };
        shares.into_iter().flatten().chain(own)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Map {
    nodes: Vec<Node>,
    marks: HashMap<Num, Mark>,
    /// Where each user was given something.
    given: HashMap<UserId, BTreeSet<Num>>,
    pub kinds: Kinds,
}

/// The kinds of node there are, by number.
#[derive(Debug, Default, Clone)]
pub(crate) struct Kinds(Vec<String>);

impl Kinds {
    pub fn number(&mut self, id: &str) -> u16 {
        let at = self.0.iter().position(|kind| kind == id);
        let at = at.unwrap_or_else(|| {
            self.0.push(id.to_owned());
            self.0.len() - 1
        });
        at as u16
    }

    pub fn all(&self) -> impl Iterator<Item = (u16, &str)> {
        let all = self.0.iter().enumerate();
        all.map(|(at, id)| (at as u16, id.as_str()))
    }

    pub fn name(&self, number: u16) -> &str {
        self.0.get(number as usize).map_or("", String::as_str)
    }
}

impl Map {
    pub fn node(&self, num: Num) -> Node {
        let gone = Node {
            flags: GONE,
            ..Node::default()
        };
        self.nodes.get(num as usize).copied().unwrap_or(gone)
    }

    pub fn len(&self) -> Num {
        self.nodes.len().max(1) as Num
    }

    /// A number nobody has had. They are not used again, so that a number in an
    /// old place never means something else.
    pub fn new_num(&mut self) -> Num {
        let num = self.len();
        self.set(
            num,
            Node {
                flags: GONE,
                ..Node::default()
            },
            None,
        );
        num
    }

    /// Makes room for numbers up to this one.
    pub fn make_room(&mut self, num: Num) {
        let gone = Node {
            flags: GONE,
            ..Node::default()
        };
        let most = self.nodes.len().max(num as usize + 1);
        self.nodes.resize(most, gone);
    }

    pub fn set(&mut self, num: Num, mut node: Node, mark: Option<Mark>) {
        let at = num as usize;
        self.make_room(num);
        if let Some(old) = self.marks.remove(&num) {
            for user in old.names() {
                if let Some(places) = self.given.get_mut(user) {
                    places.remove(&num);
                }
            }
        }
        node.flags &= !MARKED;
        if let Some(mark) = mark {
            for user in mark.names() {
                self.given.entry(user.clone()).or_default().insert(num);
            }
            self.marks.insert(num, mark);
            node.flags |= MARKED;
        }
        self.nodes[at] = node;
    }

    pub fn mark(&self, num: Num) -> Option<&Mark> {
        self.marks.get(&num)
    }

    pub fn add_flags(&mut self, num: Num, flags: u16) {
        if let Some(node) = self.nodes.get_mut(num as usize) {
            node.flags |= flags;
        }
    }

    /// Where a user was given something, apart from what they have above.
    pub fn given(&self, user: &UserId) -> impl Iterator<Item = Num> {
        self.given.get(user).into_iter().flatten().copied()
    }
}

/// What is known about a node while one question is answered.
#[derive(Clone, Copy, Default)]
struct Seen {
    reach: Reach,
    /// Whether they can open it now.
    opens: bool,
    /// Whether they can open what is straight in it and has nothing special.
    leaves: bool,
    /// It is in the trash, or gone, or in something that is.
    hidden: bool,
    /// It is in a folder the caller is limited to, or is one.
    allowed: bool,
    /// It is in what was asked for, or is that.
    asked: bool,
}

/// What one viewer sees of the tree, in one question.
pub(crate) struct Sight<'a> {
    map: &'a Map,
    user: UserId,
    now: Time,
    only: Option<HashSet<Num>>,
    under: Option<HashSet<Num>>,
    /// The numbers of the kinds of node to look in.
    kinds: Option<HashSet<u16>>,
    seen: HashMap<Num, Seen>,
}

impl<'a> Sight<'a> {
    /// `only` are the numbers of [`Viewer::only`], and `under` of what to look
    /// in.
    pub fn new(
        map: &'a Map,
        viewer: &Viewer,
        only: Option<HashSet<Num>>,
        under: Option<HashSet<Num>>,
    ) -> Self {
        Self {
            map,
            user: viewer.user.clone(),
            now: viewer.now,
            only,
            under,
            kinds: None,
            seen: HashMap::new(),
        }
    }

    /// Looks only in nodes of these kinds from now on, and at what is in them.
    pub fn only_in(&mut self, kinds: HashSet<u16>) {
        self.kinds = Some(kinds);
    }

    /// The same viewer, looking everywhere.
    pub fn everywhere(&self) -> Self {
        Self {
            map: self.map,
            user: self.user.clone(),
            now: self.now,
            only: self.only.clone(),
            under: None,
            kinds: None,
            seen: HashMap::new(),
        }
    }

    pub fn map(&self) -> &'a Map {
        self.map
    }

    pub fn under(&self) -> Option<&HashSet<Num>> {
        self.under.as_ref()
    }

    pub fn only(&self) -> Option<&HashSet<Num>> {
        self.only.as_ref()
    }

    /// Whether something is to be found: they can open it, and it is where they
    /// look. `own` is for a node itself, and not for what is in it.
    pub fn finds(&mut self, num: Num, own: bool) -> bool {
        let node = self.map.node(num);
        if self
            .kinds
            .as_ref()
            .is_some_and(|all| !all.contains(&node.kind))
        {
            return false;
        }
        if node.flags & !DEEP == 0 && node.parent != 0 {
            // Nearly everything is like this, so it is not remembered.
            let above = self.look(node.parent);
            let named = |set: &Option<HashSet<Num>>| set.as_ref().is_some_and(|s| s.contains(&num));
            return above.leaves
                && !above.hidden
                && (above.allowed || named(&self.only))
                && (above.asked || (!own && named(&self.under)));
        }
        let seen = self.look(num);
        let asked = match (&self.under, own) {
            // What was asked for is not in itself.
            (Some(under), true) if under.contains(&num) => self.look(node.parent).asked,
            _ => seen.asked,
        };
        seen.opens && !seen.hidden && seen.allowed && asked
    }

    /// Whether they can open it, wherever it is.
    pub fn opens(&mut self, num: Num) -> bool {
        let seen = self.look(num);
        seen.opens && !seen.hidden && seen.allowed
    }

    /// Everything about a node that depends on what is above it.
    fn look(&mut self, num: Num) -> Seen {
        if num == 0 {
            return Seen {
                allowed: self.only.is_none(),
                asked: self.under.is_none(),
                ..Seen::default()
            };
        }
        // From here up to the first one that is known.
        let mut way = Vec::new();
        let (mut at, mut seen) = (num, None);
        while at != 0 && seen.is_none() {
            seen = self.seen.get(&at).copied();
            if seen.is_none() {
                way.push(at);
                at = self.map.node(at).parent;
            }
            if way.len() > 10_000 {
                // Only a tree that goes in circles is this deep.
                return Seen {
                    hidden: true,
                    ..Seen::default()
                };
            }
        }
        let mut above = seen.unwrap_or_else(|| self.look(0));
        for num in way.into_iter().rev() {
            above = self.enter(num, &above);
            self.seen.insert(num, above);
        }
        above
    }

    fn enter(&self, num: Num, above: &Seen) -> Seen {
        let node = self.map.node(num);
        let holds = node.is(HOLDS);
        let from_above = (node.parent != 0).then_some(&above.reach);
        let nobody = BTreeMap::new();
        let plain = |holds_nodes| nbk_core::Spot {
            shares: &nobody,
            gate: nbk_core::Gate::Open,
            holds_nodes,
        };
        let mut mine = true;
        let reach = match self.map.mark(num).filter(|_| node.is(MARKED)) {
            None => Reach::enter(from_above, plain(holds), &self.user),
            Some(Mark::Of(user)) => {
                mine = *user == self.user;
                // Whoever can open the node can open their own part of it.
                above.reach
            }
            Some(Mark::Node {
                id,
                shares,
                limited,
                personal,
            }) => {
                let gate = match (personal, limited) {
                    (Some(avatar), _) => nbk_core::Gate::Personal {
                        owner: id,
                        avatar: *avatar,
                    },
                    (None, true) => nbk_core::Gate::Limited,
                    (None, false) => nbk_core::Gate::Open,
                };
                let spot = nbk_core::Spot {
                    shares,
                    gate,
                    holds_nodes: holds,
                };
                Reach::enter(from_above, spot, &self.user)
            }
        };
        let leaf = Reach::enter(Some(&reach), plain(false), &self.user);
        let named = |set: &Option<HashSet<Num>>| set.as_ref().is_some_and(|s| s.contains(&num));
        Seen {
            reach,
            opens: mine && reach.here.read.at(self.now),
            leaves: mine && leaf.here.read.at(self.now),
            hidden: above.hidden || node.flags & (TRASHED | GONE) != 0,
            allowed: above.allowed || named(&self.only),
            asked: above.asked || named(&self.under),
        }
    }
}
