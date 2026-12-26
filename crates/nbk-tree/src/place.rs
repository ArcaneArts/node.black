//! Nodes as the access rules see them, kept in memory for as long as they are
//! right.

use crate::bag::Bag;
use crate::{Inner, hold, stored};
use nbk_core::{Crumb, Error, Gate, Look, NodeId, Reach, Ref, Result, Rev, Share, Spot, Time};
use nbk_driver::Value;
use nbk_store::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// One node, with what the rules need and the way up from it. It never changes.
/// When the node does, a new one takes its place.
pub(crate) struct Place {
    pub id: NodeId,
    /// The revision of the node this was read at.
    rev: Rev,
    pub name: String,
    pub above: Option<Arc<Place>>,
    pub holds_nodes: bool,
    /// Its kind, if what is in it is on another server.
    pub elsewhere: Option<String>,
    /// Whether only Admins come in from above.
    pub limited: bool,
    /// Where it leads, if it is a link.
    pub link: Option<Ref>,
    /// How it looks.
    pub look: Look,
    /// When it was put in the trash, if it was. Not if a folder it is in was.
    pub trashed: Option<Time>,
    pub shares: BTreeMap<NodeId, Share>,
    pub bag: Bag,
    /// What each avatar may do here, worked out when first asked.
    reaches: Mutex<HashMap<NodeId, Reach>>,
}

impl Place {
    /// What an avatar may do here, apart from any limits on how they are connected.
    pub fn reach(&self, user: &NodeId) -> Reach {
        // Up to where it is known, and down again from there. Not by calling
        // itself: anybody can make folders in folders, and with enough of them
        // that would end the program.
        let known = |place: &Self| hold(&place.reaches).get(user).copied();
        let mut above = None;
        let mut unknown = Vec::new();
        for place in self.up() {
            above = known(place);
            if above.is_some() {
                break;
            }
            unknown.push(place);
        }
        for place in unknown.into_iter().rev() {
            let reach = Reach::enter(above.as_ref(), place.spot(), user);
            hold(&place.reaches).insert(user.clone(), reach);
            above = Some(reach);
        }
        above.unwrap_or_default()
    }

    /// What the rules have to know about this one node.
    fn spot(&self) -> Spot<'_> {
        let gate = match &self.bag.user {
            Some(_) => Gate::Personal { owner: &self.id },
            None if self.limited => Gate::Limited,
            None => Gate::Open,
        };
        Spot {
            shares: &self.shares,
            gate,
            holds_nodes: self.holds_nodes,
        }
    }

    /// What an avatar would have here if it was in another folder.
    pub fn reach_in(&self, folder: &Place, user: &NodeId) -> Reach {
        Reach::enter(Some(&folder.reach(user)), self.spot(), user)
    }

    /// This node and every one above it, up to the top.
    pub fn up(&self) -> impl Iterator<Item = &Place> {
        std::iter::successors(Some(self), |place| place.above.as_deref())
    }

    /// This and all it is in that has a list of its own: what is limited, and the
    /// folders of people.
    pub fn lists(&self) -> impl Iterator<Item = &NodeId> {
        let own = self.up().filter(|p| p.limited || p.bag.user.is_some());
        own.map(|place| &place.id)
    }

    /// Whether somebody who is let in at a node gets in here as well. Something on
    /// the way with a list of its own keeps them out, and so does the folder of a
    /// person.
    pub fn is_open_from(&self, node: &NodeId) -> bool {
        let mut way = self.up().take_while(|place| place.id != *node);
        self.is_in(node) && way.all(|place| !place.limited && place.bag.user.is_none())
    }

    /// Whether this is a node or somewhere below it.
    pub fn is_in(&self, node: &NodeId) -> bool {
        self.up().any(|place| place.id == *node)
    }

    /// The avatar whose folder this is in, or is.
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

impl Drop for Place {
    /// Lets go of the folders above one by one, for the same reason.
    fn drop(&mut self) {
        let mut next = self.above.take();
        while let Some(mut place) = next.and_then(|place| Arc::try_unwrap(place).ok()) {
            next = place.above.take();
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
        // What is kept is forgotten a moment after a change is saved. Until then it
        // may be older than the entry, and whoever writes back what is in it would
        // undo that change.
        let place = match kept.filter(|kept| kept.rev == entry.rev) {
            Some(place) => place,
            None => self.look(turn, id, &entry, true)?,
        };
        Ok((place, entry))
    }

    /// The same, for a node that storage has listed. That was a moment ago, and it
    /// may have been limited or moved since. So the answer is for whoever asked
    /// then, and is not kept. Else everything in it would go by the old state from
    /// now on, because nobody looks at the revision of a folder above.
    pub fn place_of(&self, entry: &Entry) -> Result<Arc<Place>> {
        let id = stored::id(&entry.id)?;
        match self.places.get(&id) {
            (_, Some(place)) if place.rev == entry.rev => Ok(place),
            (turn, _) => self.look(turn, &id, entry, false),
        }
    }

    /// Reads a node, and every folder above it that is not known. `fresh` says
    /// whether the entry was read after `turn`, like everything that is read here.
    fn look(&self, turn: u64, id: &NodeId, entry: &Entry, fresh: bool) -> Result<Arc<Place>> {
        let mut unknown = vec![(id.clone(), entry.clone())];
        let mut next = entry.parent.clone();
        let mut above = None;
        while let Some(id) = next {
            let id = stored::id(&id)?;
            above = self.places.get(&id).1;
            if above.is_some() {
                break;
            }
            let entry = self.storage.entry(id.as_str()).map_err(|e| self.wrong(e))?;
            next = entry.parent.clone();
            unknown.push((id, entry));
        }
        while let Some((id, entry)) = unknown.pop() {
            let place = self.read_place(&id, &entry, above)?;
            if place.holds_nodes && (fresh || !unknown.is_empty()) {
                self.places.keep(turn, &place);
            }
            above = Some(place);
        }
        above.ok_or_else(|| Error::broken("a node that is nowhere"))
    }

    fn read_place(
        &self,
        id: &NodeId,
        entry: &Entry,
        above: Option<Arc<Place>>,
    ) -> Result<Arc<Place>> {
        // Said by the same look that gave the revision. So a list of files, which
        // hardly ever have either, is one question and not three for each.
        let shares = match entry.shared {
            true => self.storage.shares(id.as_str()),
            false => Ok(BTreeMap::new()),
        };
        let bag = match entry.has_settings {
            true => self.storage.settings(id.as_str()),
            false => Ok(Value::Null),
        };
        Ok(Arc::new(Place {
            id: id.clone(),
            rev: entry.rev,
            name: entry.name.clone(),
            above,
            holds_nodes: self.drivers.holds_nodes(&entry.kind),
            elsewhere: Some(&entry.kind)
                .filter(|kind| self.drivers.is_elsewhere(kind))
                .cloned(),
            limited: entry.limited,
            link: entry.link.as_deref().map(str::parse).transpose()?,
            look: crate::look::read(&entry.look),
            trashed: entry.trashed,
            shares: stored::shares(shares.map_err(|e| self.wrong(e))?)?,
            bag: Bag::read(bag.map_err(|e| self.wrong(e))?)?,
            reaches: Mutex::default(),
        }))
    }

    /// Something in a folder, by its name, or by one that counts as the same.
    pub fn child(&self, folder: &NodeId, name: &str) -> Result<Option<Entry>> {
        let found = self.storage.child(folder.as_str(), name);
        found.map_err(|e| self.wrong(e))
    }

    /// The top of the tree, or an error if there is no organization yet.
    pub fn top(&self) -> Result<Arc<Place>> {
        match self.place(&stored::id(crate::TOP)?) {
            Ok((place, _)) => Ok(place),
            // Nothing else means that. It would look as if all of it was gone.
            Err(Error::NotFound { .. }) => Err(Error::refused("there is no organization here yet")),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_core::Level;

    fn folder(id: &str, above: Option<Arc<Place>>) -> Arc<Place> {
        Arc::new(Place {
            id: id.parse().unwrap_or_else(|e| panic!("{e}")),
            rev: 1,
            name: id.into(),
            above,
            holds_nodes: true,
            elsewhere: None,
            limited: false,
            link: None,
            look: Look::default(),
            trashed: None,
            shares: BTreeMap::new(),
            bag: Bag::default(),
            reaches: Mutex::default(),
        })
    }

    /// Working out who can open something, and letting go of it, must not need
    /// more memory the deeper it is. That would end the program for everybody.
    #[test]
    fn a_very_deep_folder_is_like_any_other() {
        let sam: NodeId = "sam".parse().unwrap_or_else(|e| panic!("{e}"));
        let share = Share {
            level: Level::Write,
            only_here: false,
            until: None,
        };
        let mut top = folder("top", None);
        if let Some(top) = Arc::get_mut(&mut top) {
            top.shares.insert(sam.clone(), share);
        }
        let mut at = top;
        for _ in 0..200_000 {
            at = folder("k", Some(at));
        }
        assert_eq!(at.reach(&sam).here.level(0), Some(Level::Write));
        drop(at);
    }

    /// Somebody reads a folder. Before they keep it, it changes and everything
    /// is forgotten. What they have is old by then, and keeping it would bring
    /// back access that was just taken away.
    #[test]
    fn what_was_read_before_a_change_is_not_kept() {
        let place = folder("k", None);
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
