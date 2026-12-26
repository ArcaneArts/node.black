//! What the core keeps about a node, inside the settings that storage keeps for
//! it.

use nbk_core::{
    ConnectionKind, Error, Limits, NodeId, Result, Rev, Settings, Time, UserState, WayIn,
};
use nbk_driver::{Fields, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Everything about one node that is not in a field of its own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Bag {
    /// The most bytes that may be in it.
    #[serde(skip_serializing_if = "is_default")]
    pub quota: Option<u64>,
    /// Servers in private networks that drivers may connect to. Only at the top.
    #[serde(skip_serializing_if = "is_default")]
    pub servers: Vec<String>,
    /// What people start with, until they choose for themselves. Only at the top.
    #[serde(skip_serializing_if = "is_default")]
    pub defaults: Fields,
    /// What its driver uses as its settings.
    #[serde(skip_serializing_if = "is_default")]
    pub own: Value,
    /// What the core knows about it, if this node is an avatar.
    #[serde(skip_serializing_if = "is_default")]
    pub user: Option<Account>,
}

fn is_default<T: Default + PartialEq>(it: &T) -> bool {
    *it == T::default()
}

/// An avatar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Account {
    pub name: String,
    pub state: UserState,
    /// Whether it was turned off before it ever had a way in.
    #[serde(default)]
    pub never_came: bool,
    /// When they were removed, if they were. Only their name is left then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Time>,
    #[serde(default)]
    pub picture: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    /// Such as `Europe/Berlin`.
    #[serde(default)]
    pub zone: Option<String>,
    /// Whether they chose it, or it only follows their device.
    #[serde(default)]
    pub zone_chosen: bool,
    /// The hash of the code in their invitation, and when it ends.
    #[serde(default)]
    pub invited: Option<(String, Time)>,
    /// Who made that, and how [they are found](crate::later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invited_by: Option<(NodeId, String)>,
    /// The avatar that made this one. What is in here counts for that one as well, as
    /// long as no person signs in, or everybody had as much room as they like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<NodeId>,
    #[serde(default)]
    pub connections: Vec<Conn>,
    /// How a person signs in to it. Never shown. It is changed with
    /// [`signs_in`](Self::signs_in).
    #[serde(default)]
    pub way_in: WayIn,
    /// When that began to be somebody else, or nobody. What a person asked for before
    /// this is over.
    #[serde(default)]
    pub came: Time,
    /// The ID of what the last person signed in with, if there was one before.
    #[serde(default)]
    pub before: Option<String>,
    /// What doors remember about them. Never shown.
    #[serde(default)]
    pub secrets: BTreeMap<String, Value>,
}

impl Account {
    /// How a person signs in from now on. Says whether it is another person than the
    /// last one there was.
    pub fn signs_in(&mut self, way: WayIn, now: Time) -> bool {
        // Somebody who signed in before each way in had an ID gets one now.
        let same = way.id == self.way_in.id || (self.way_in.opens() && self.way_in.id.is_empty());
        if !same {
            self.came = now;
            if !self.way_in.id.is_empty() {
                self.before = Some(self.way_in.id.clone());
            }
        }
        let is_new = |before: &String| !way.id.is_empty() && *before != way.id;
        let other = !same && self.before.as_ref().is_some_and(is_new);
        self.way_in = way;
        other
    }
}

/// Something that acts as an avatar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Conn {
    pub id: String,
    pub name: String,
    pub kind: ConnectionKind,
    pub limits: Limits,
    /// The hash of its key, or the fingerprint of an SSH key: `SHA256:…`. A hash
    /// never looks like that, so a fingerprint does not work as a key.
    pub key: String,
    pub made_by: NodeId,
    pub made: Time,
    #[serde(default)]
    pub until: Option<Time>,
    pub on: bool,
    /// For a link: which folders with a list of their own it was in when it was
    /// made. It ends if there is another one by now.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub within: BTreeSet<NodeId>,
    /// For a link: the AI or the script that made it. It ends with that, or whoever had
    /// that could go on looking after they were cut off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<String>,
}

impl Bag {
    /// What people see of it.
    pub fn settings(&self, rev: Rev) -> Settings {
        Settings {
            rev,
            quota: self.quota,
            servers: self.servers.clone(),
            own: self.own.clone(),
        }
    }

    pub fn read(value: Value) -> Result<Self> {
        if value.is_null() {
            return Ok(Self::default());
        }
        let wrong = |e| Error::broken(format!("what is kept about a node cannot be read: {e}"));
        serde_json::from_value(value).map_err(wrong)
    }

    pub fn write(&self) -> Result<Value> {
        let wrong = |e| Error::broken(format!("what is kept about a node cannot be written: {e}"));
        serde_json::to_value(self).map_err(wrong)
    }
}
