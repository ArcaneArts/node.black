//! Who may do what, worked out from what was shared on the way down the tree.
//!
//! The answer for a node depends on the answer for the node it is in, and on
//! nothing else above. So answers can be kept per folder. They say how long
//! each level lasts and not what applies right now, so nothing has to be thrown
//! away when the time of a share runs out.

use crate::{Level, NodeId, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What one user was given at one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Share {
    /// Their level.
    pub level: Level,
    /// Only this folder. What is straight inside is open too, and folders in it
    /// stay closed.
    #[serde(default)]
    pub only_here: bool,
    /// When it ends by itself.
    #[serde(default)]
    pub until: Option<Time>,
}

/// How long something is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Lasts {
    /// It is not.
    #[default]
    Never,
    /// Until this moment, and not at it.
    Until(Time),
    /// Until someone changes it.
    Always,
}

impl Lasts {
    /// Whether it is allowed at a moment.
    pub fn at(self, now: Time) -> bool {
        match self {
            Self::Never => false,
            Self::Until(end) => now < end,
            Self::Always => true,
        }
    }
}

/// How long each level lasts. A higher level always includes the lower ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Grant {
    /// How long they can open it.
    pub read: Lasts,
    /// How long they can change it.
    pub write: Lasts,
    /// How long they decide who has access.
    pub admin: Lasts,
}

impl Grant {
    /// Nothing at all.
    pub const NONE: Self = Self {
        read: Lasts::Never,
        write: Lasts::Never,
        admin: Lasts::Never,
    };

    /// A level, for as long as it lasts.
    pub fn new(level: Level, lasts: Lasts) -> Self {
        let from = |needs: Level| if level >= needs { lasts } else { Lasts::Never };
        Self {
            read: from(Level::Read),
            write: from(Level::Write),
            admin: from(Level::Admin),
        }
    }

    /// Whatever either of the two allows. There is nothing that takes away.
    pub fn or(self, other: Self) -> Self {
        Self {
            read: self.read.max(other.read),
            write: self.write.max(other.write),
            admin: self.admin.max(other.admin),
        }
    }

    /// Whether this allows nothing that the other does not, now or later.
    pub fn is_within(self, other: Self, now: Time) -> bool {
        let fits = |mine: Lasts, theirs: Lasts| !mine.at(now) || mine <= theirs;
        fits(self.read, other.read)
            && fits(self.write, other.write)
            && fits(self.admin, other.admin)
    }

    /// What is left of it where only Admins come in from above.
    fn admins_only(self) -> Self {
        Self::new(Level::Admin, self.admin)
    }

    /// The highest level at a moment.
    pub fn level(self, now: Time) -> Option<Level> {
        [
            (Level::Admin, self.admin),
            (Level::Write, self.write),
            (Level::Read, self.read),
        ]
        .into_iter()
        .find_map(|(level, lasts)| lasts.at(now).then_some(level))
    }
}

impl From<Share> for Grant {
    fn from(share: Share) -> Self {
        let lasts = share.until.map_or(Lasts::Always, Lasts::Until);
        Self::new(share.level, lasts)
    }
}

/// What a node lets in from above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate<'a> {
    /// Everybody who has access above.
    Open,
    /// Only Admins from above. For everybody else it has its own list.
    Limited,
    /// Nobody. This is the folder of one user, who always has it.
    Personal {
        /// The user.
        owner: &'a NodeId,
        /// Whether that is an avatar. It can change what is in its folder, and
        /// not share it or connect another AI to itself.
        avatar: bool,
    },
}

/// What the rules have to know about one node.
#[derive(Debug, Clone, Copy)]
pub struct Spot<'a> {
    /// Who was given access at this very node.
    pub shares: &'a BTreeMap<NodeId, Share>,
    /// What it lets in from above.
    pub gate: Gate<'a>,
    /// Whether other nodes can be in it.
    pub holds_nodes: bool,
}

/// What one user may do at a node, and what that means for what is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reach {
    /// At the node itself.
    pub here: Grant,
    /// What everything below it gets.
    below: Grant,
    /// What the things straight inside get as well, unless they can hold nodes
    /// themselves.
    beside: Grant,
}

impl Reach {
    /// Works out one node. `above` is the answer for the node it is in, or
    /// `None` at the top.
    pub fn enter(above: Option<&Self>, spot: Spot<'_>, user: &NodeId) -> Self {
        let mut from_above = Grant::NONE;
        if let Some(above) = above {
            from_above = above.below;
            if !spot.holds_nodes {
                from_above = from_above.or(above.beside);
            }
        }
        let below = match spot.gate {
            Gate::Open => from_above,
            Gate::Limited => from_above.admins_only(),
            Gate::Personal { owner, avatar } if owner == user => {
                let level = if avatar { Level::Write } else { Level::Admin };
                Grant::new(level, Lasts::Always)
            }
            Gate::Personal { .. } => Grant::NONE,
        };
        let (mut below, mut beside) = (below, Grant::NONE);
        match spot.shares.get(user) {
            Some(share) if share.only_here => beside = (*share).into(),
            Some(share) => below = below.or((*share).into()),
            None => {}
        }
        Self {
            here: below.or(beside),
            below,
            beside,
        }
    }

    /// What this gives in every folder inside, also one that is made later.
    /// Unless that has a list of its own.
    pub fn inside(&self) -> Grant {
        self.below
    }

    /// Walks down from the top. `None` if there is nothing to walk.
    pub fn walk<'a>(down: impl IntoIterator<Item = Spot<'a>>, user: &NodeId) -> Option<Self> {
        let mut at = None;
        for spot in down {
            at = Some(Self::enter(at.as_ref(), spot, user));
        }
        at
    }
}

/// What someone chose for one of their connections: an AI, a script or a
/// device. It never has more than the account it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Limits {
    /// The most it may do anywhere.
    pub level: Level,
    /// The folders it may use, with everything in them. `None` is everything the
    /// account can reach, now and later.
    #[serde(default)]
    pub only: Option<BTreeSet<NodeId>>,
}

impl Limits {
    /// No limits, for someone's own browser.
    pub const NONE: Self = Self {
        level: Level::Admin,
        only: None,
    };

    /// What is left of a level. `way` is every node from the top down to the one
    /// in question, itself included. An AI that acts as a person never gets
    /// Admin, whatever was chosen.
    pub fn cap<'a>(
        &self,
        level: Option<Level>,
        ai: bool,
        way: impl IntoIterator<Item = &'a NodeId>,
    ) -> Option<Level> {
        let let_in = match &self.only {
            None => true,
            Some(only) => way.into_iter().any(|node| only.contains(node)),
        };
        let most = if ai { Level::Write } else { Level::Admin };
        level
            .filter(|_| let_in)
            .map(|level| level.min(self.level).min(most))
    }
}
