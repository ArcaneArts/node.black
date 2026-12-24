//! Nodes as the access rules see them, kept in memory for as long as they are
//! right.

use crate::bag::Bag;
use crate::{Inner, hold, stored};
use nbk_core::{Crumb, Error, Gate, NodeId, Reach, Result, Share, Spot};
use nbk_store::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// One node, with what the rules need and the way up from it. It never changes.
/// When the node does, a new one takes its place.
pub(crate) struct Place {
    pub id: NodeId,
    pub name: String,
    pub above: Option<Arc<Place>>,
    pub holds_nodes: bool,
    pub shares: BTreeMap<NodeId, Share>,
    pub bag: Bag,
    /// What each user may do here, worked out when first asked.
    reaches: Mutex<HashMap<NodeId, Reach>>,
}

impl Place {
    /// What a user may do here, apart from any limits on how they are connected.
    pub fn reach(&self, user: &NodeId) -> Reach {
        if let Some(known) = hold(&self.reaches).get(user) {
            return *known;
        }
        let above = self.above.as_ref().map(|above| above.reach(user));
        let gate = match &self.bag.user {
            Some(account) => Gate::Personal {
                owner: &self.id,
                avatar: account.avatar,
            },
            None if self.bag.limited => Gate::Limited,
            None => Gate::Open,
        };
        let spot = Spot {
            shares: &self.shares,
            gate,
            holds_nodes: self.holds_nodes,
        };
        let reach = Reach::enter(above.as_ref(), spot, user);
        hold(&self.reaches).insert(user.clone(), reach);
        reach
    }

    /// This node and every one above it, up to the top.
    pub fn up(&self) -> impl Iterator<Item = &Place> {
        std::iter::successors(Some(self), |place| place.above.as_deref())
    }

    /// Whether this is a node or somewhere below it.
    pub fn is_in(&self, node: &NodeId) -> bool {
        self.up().any(|place| place.id == *node)
    }

    /// The user whose folder this is in, or is.
    pub fn owner(&self) -> Option<&NodeId> {
        self.up().find(|p| p.bag.user.is_some()).map(|p| &p.id)
    }

    pub fn crumb(&self) -> Crumb {
        Crumb {
            r#ref: self.id.clone().into(),
            name: self.name.clone(),
        }
    }
}

/// The folders that were looked at lately. Everything that is not a folder is
/// read when it is asked for.
#[derive(Default)]
pub(crate) struct Places(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    /// Goes up whenever something is forgotten.
    turn: u64,
    folders: HashMap<NodeId, Arc<Place>>,
}

/// More than anybody uses at once, and little enough to throw away.
const MOST: usize = 50_000;

impl Places {
    fn get(&self, id: &NodeId) -> (u64, Option<Arc<Place>>) {
        let kept = hold(&self.0);
        (kept.turn, kept.folders.get(id).cloned())
    }

    /// Keeps a folder, unless something was forgotten since `turn`. What was
    /// read before that may be wrong already.
    fn keep(&self, turn: u64, place: &Arc<Place>) {
        let mut kept = hold(&self.0);
        if kept.turn == turn {
            if kept.folders.len() >= MOST {
                kept.folders.clear();
            }
            kept.folders.insert(place.id.clone(), place.clone());
        }
    }

    /// Forgets everything. Called after every change to access, or to where a
    /// folder is, before whoever made it hears that it is done.
    pub fn forget(&self) {
        let mut kept = hold(&self.0);
        kept.turn += 1;
        kept.folders.clear();
    }
}

impl Inner {
    /// One node, and the way up from it.
    pub fn place(&self, id: &NodeId) -> Result<(Arc<Place>, Entry)> {
        let (turn, kept) = self.places.get(id);
        let entry = self.storage.entry(id.as_str()).map_err(|e| self.wrong(e))?;
        let place = match kept {
            Some(place) => place,
            None => self.look(turn, id, &entry)?,
        };
        Ok((place, entry))
    }

    /// The same, for a node that storage has just listed.
    pub fn place_of(&self, entry: &Entry) -> Result<Arc<Place>> {
        let id = stored::id(&entry.id)?;
        match self.places.get(&id) {
            (_, Some(place)) => Ok(place),
            (turn, None) => self.look(turn, &id, entry),
        }
    }

    fn look(&self, turn: u64, id: &NodeId, entry: &Entry) -> Result<Arc<Place>> {
        let above = match &entry.parent {
            Some(above) => Some(self.place(&stored::id(above)?)?.0),
            None => None,
        };
        let shares = self.storage.shares(id.as_str());
        let bag = self.storage.settings(id.as_str());
        let place = Arc::new(Place {
            id: id.clone(),
            name: entry.name.clone(),
            above,
            holds_nodes: self.drivers.holds_nodes(&entry.kind),
            shares: stored::shares(shares.map_err(|e| self.wrong(e))?)?,
            bag: Bag::read(bag.map_err(|e| self.wrong(e))?)?,
            reaches: Mutex::default(),
        });
        if place.holds_nodes {
            self.places.keep(turn, &place);
        }
        Ok(place)
    }

    /// Something in a folder, by its name.
    pub fn child(&self, folder: &NodeId, name: &str) -> Result<Option<Entry>> {
        // Storage only lists what comes after a name. So this starts at a name
        // just before the right one, until storage can be asked directly.
        let mut before = name.to_owned();
        let start = before.pop().and_then(|last| {
            let less = (0..u32::from(last)).rev().find_map(char::from_u32)?;
            before.extend([less, char::MAX]);
            Some(before.as_str())
        });
        let mut after = start.map(str::to_owned);
        loop {
            let page = self
                .storage
                .children(folder.as_str(), after.as_deref(), 100);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(None);
            };
            let past = last.name.as_str() >= name;
            after = Some(last.name.clone());
            if let Some(found) = page.into_iter().find(|entry| entry.name == name) {
                return Ok(Some(found));
            }
            if past {
                return Ok(None);
            }
        }
    }

    /// Everything straight in a folder, a page at a time.
    pub fn each_child(
        &self,
        folder: &NodeId,
        mut each: impl FnMut(Entry) -> Result<()>,
    ) -> Result<()> {
        let mut after: Option<String> = None;
        loop {
            let page = self
                .storage
                .children(folder.as_str(), after.as_deref(), 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(());
            };
            after = Some(last.name.clone());
            page.into_iter().try_for_each(&mut each)?;
        }
    }

    /// The top of the tree, or an error if there is no organization yet.
    pub fn top(&self) -> Result<Arc<Place>> {
        let top = self.place(&stored::id(crate::TOP)?);
        let new = |_| Error::refused("there is no organization here yet");
        top.map(|(place, _)| place).map_err(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody reads a folder. Before they keep it, it changes and everything
    /// is forgotten. What they have is old by then, and keeping it would bring
    /// back access that was just taken away.
    #[test]
    fn what_was_read_before_a_change_is_not_kept() {
        let place = Arc::new(Place {
            id: "k".parse().unwrap_or_else(|e| panic!("{e}")),
            name: "k".into(),
            above: None,
            holds_nodes: true,
            shares: BTreeMap::new(),
            bag: Bag::default(),
            reaches: Mutex::default(),
        });
        let places = Places::default();
        let (turn, _) = places.get(&place.id);
        places.forget();
        places.keep(turn, &place);
        assert!(places.get(&place.id).1.is_none());
        let (turn, _) = places.get(&place.id);
        places.keep(turn, &place);
        assert!(places.get(&place.id).1.is_some());
        places.forget();
        assert!(places.get(&place.id).1.is_none());
    }
}
