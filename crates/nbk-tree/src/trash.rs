//! The trash: something in it is still a node, in the place it was, and only
//! people who may change it still see it.

use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, TOP, USERS, limit, stored};
use nbk_core::*;
use nbk_store::{By, Delete, Edit, Entry as Stored, To};

impl Place {
    /// The node that was put in the trash: this one, or a folder it is in.
    pub fn in_trash(&self) -> Option<&Place> {
        self.up().find(|place| place.trashed.is_some())
    }

    /// Whether this is a part of how the organization is built.
    pub fn is_fixed(&self) -> bool {
        self.id.as_str() == TOP || self.id.as_str() == USERS || self.bag.user.is_some()
    }
}

impl Inner {
    pub fn trash(&self, me: &Me, by: &By, at: &Found, base: Option<Rev>) -> Result<Done> {
        at.whole()?;
        let alone = self.alone();
        let (_, at) = &self.again(me, &at.place.id, Level::Write)?;
        if at.place.is_fixed() {
            let why = format!("{} has to stay where it is", at.place.name);
            return Err(Error::refused(why));
        }
        if at.place.trashed.is_none() {
            self.may_throw_away(at)?;
            let base = base.unwrap_or(at.entry.rev);
            self.edit(&at.place, by, base, To::Trashed(true))?;
        }
        // A run may be saving something, and needs this lock to get to its end.
        drop(alone);
        self.rest_in_trash();
        Ok(Done {})
    }

    pub fn list_trash(&self, me: &Me, ask: &op::ListTrash) -> Result<Page<Entry>> {
        let under = self.under(me, ask.under.as_ref())?;
        let limit = limit(ask.limit);
        let mut before = match &ask.after {
            None => None,
            Some(after) => {
                let (at, id) = after.split_once('/').unwrap_or_default();
                let wrong = |_| Error::bad_input("after", "is not from this list");
                Some((at.parse::<Time>().map_err(wrong)?, id.to_owned()))
            }
        };
        let mut items = Vec::new();
        loop {
            let page = self.storage.trashed(before.clone(), 200);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(Page { items, next: None });
            };
            before = Some((last.trashed.unwrap_or_default(), last.id.clone()));
            for stored in &page {
                let place = self.place_of(stored)?;
                let theirs = me.level(&place) >= Some(Level::Write);
                let is_other = ask.kinds.as_ref();
                let is_other = is_other.is_some_and(|kinds| !kinds.contains(&stored.kind));
                if !theirs || is_other || under.as_ref().is_some_and(|u| !place.is_in(u)) {
                    continue;
                }
                items.push(self.trashed_entry(me, &place, stored)?);
                if items.len() == limit {
                    let at = stored.trashed.unwrap_or_default();
                    let next = Some(format!("{at}/{}", stored.id));
                    return Ok(Page { items, next });
                }
            }
        }
    }

    /// An entry that says who put it in the trash, if it is there. Whatever is in
    /// a folder went there with it.
    pub fn trashed_entry(&self, me: &Me, place: &Place, stored: &Stored) -> Result<Entry> {
        let mut entry = self.entry(me, place, stored);
        if entry.level.is_none() {
            return Ok(entry);
        }
        if let Some(thrown) = place.in_trash() {
            let at = thrown.trashed.unwrap_or_default();
            let changes = self.storage.changes_of(thrown.id.as_str(), None, 50);
            let changes = changes.map_err(|e| self.wrong(e))?;
            let it = changes.iter().find(|change| change.what == "trashed");
            let by = it.map_or(&stored.changed_by, |change| &change.by);
            let by = self.who(by);
            entry.trashed = Some(Trashed { by, at });
        }
        Ok(entry)
    }

    pub fn restore(&self, me: &Me, by: &By, at: &Found, ask: &op::Restore) -> Result<Entry> {
        at.whole()?;
        let _alone = self.alone();
        let (me, at) = &self.again(me, &at.place.id, Level::Write)?;
        let place = &at.place;
        if place.trashed.is_none() {
            let why = format!("{} is not in the trash", place.name);
            return Err(Error::refused(why));
        }
        let missing = || Error::broken("a node that is nowhere");
        let old = place.above.clone().ok_or_else(missing)?;
        let to = match &ask.to {
            Some(to) => {
                let to = self.goes_to(me, place, to)?;
                if to.id != old.id {
                    self.may_go(me, place, &to, false)?;
                }
                to
            }
            None if old.in_trash().is_some() => {
                let why = "the folder it was in is in the trash too. Say where to put it";
                return Err(Error::refused(why));
            }
            None => old.clone(),
        };
        self.may_come_back(at)?;
        // Something else may have its name by now.
        let name = self.name_in(&to.id, &at.entry.name, true, Some(&place.id))?;
        let edit = |to| Edit {
            node: place.id.to_string(),
            by: by.clone(),
            base: at.entry.rev,
            to,
            said: vec![],
            tell: vec![],
        };
        let mut edits = vec![edit(To::Trashed(false))];
        if to.id != old.id || name != at.entry.name {
            let parent = to.id.to_string();
            edits.insert(0, edit(To::Place { parent, name }));
        }
        self.edit_all(edits)?;
        self.entry_now(me, &place.id)
    }

    /// Removes something in the trash for good, from the inside out. If this is
    /// interrupted, what is left is still in the trash.
    pub fn delete(&self, me: &Me, by: &By, at: &Found) -> Result<Done> {
        at.whole()?;
        // On another server there may be things that are too large to be kept in
        // the trash.
        let at_once = at.place.trashed.is_none() && self.goes_at_once(&at.place);
        if at.place.trashed.is_none() && !at_once {
            let why = format!("{} is not in the trash. Put it there first", at.place.name);
            return Err(Error::refused(why));
        }
        self.runs_all(me, at)?;
        self.is_unwanted(at)?;
        // The request is the one for the node itself.
        let quiet = By {
            request: None,
            ..by.clone()
        };
        let mut open = vec![(at.entry.clone(), false)];
        while let Some((entry, emptied)) = open.pop() {
            if emptied {
                // Somebody may have taken it out of the trash meanwhile. Then the
                // rest of it stays.
                let along = self.along();
                let (_, still) = self.again(me, &at.place.id, Level::Admin)?;
                if still.place.trashed.is_none() && !at_once {
                    let why = format!("{} is not in the trash any more", still.place.name);
                    return Err(Error::refused(why));
                }
                let is_it = entry.id == at.entry.id;
                let gone = self.storage.delete(Delete {
                    node: entry.id.clone(),
                    by: if is_it { by.clone() } else { quiet.clone() },
                    base: entry.rev,
                    said: vec![],
                });
                self.places.forget();
                drop(along);
                gone.map_err(|e| self.wrong(e))?;
                continue;
            }
            let id = entry.id.clone();
            open.push((entry, true));
            let mut after: Option<String> = None;
            loop {
                let page = self.storage.all_children(&id, after.as_deref(), 500);
                let page = page.map_err(|e| self.wrong(e))?;
                let Some(last) = page.last() else { break };
                after = Some(last.id.clone());
                open.extend(page.into_iter().map(|child| (child, false)));
            }
        }
        self.tell();
        Ok(Done {})
    }

    /// An error unless somebody is Admin of everything in something. It would end
    /// what others made there, and nobody could bring it back.
    fn runs_all(&self, me: &Me, at: &Found) -> Result<()> {
        let mut open = vec![at.place.id.to_string()];
        while let Some(folder) = open.pop() {
            let mut after: Option<String> = None;
            loop {
                let page = self.storage.all_children(&folder, after.as_deref(), 500);
                let page = page.map_err(|e| self.wrong(e))?;
                let Some(last) = page.last() else { break };
                after = Some(last.id.clone());
                for child in page {
                    let place = self.place_of(&child)?;
                    if me.level(&place) < Some(Level::Admin) {
                        // Without its name, because they may not know it.
                        let why = "only an Admin of everything in it can delete it for good";
                        return Err(Error::refused(why));
                    }
                    if place.holds_nodes {
                        open.push(child.id);
                    }
                }
            }
        }
        Ok(())
    }

    /// A folder to limit a list to. It has to be one they can open.
    pub fn under(&self, me: &Me, under: Option<&Target>) -> Result<Option<NodeId>> {
        let Some(under) = under else { return Ok(None) };
        let found = self.find_open(me, under, true)?;
        found.whole()?;
        Ok(Some(found.place.id.clone()))
    }
}

impl Inner {
    /// Every node of a kind or shape that somebody can open.
    pub fn find_nodes(&self, me: &Me, ask: &op::Find) -> Result<Page<Entry>> {
        let under = self.under(me, ask.under.as_ref())?;
        let limit = limit(ask.limit);
        let kinds = self
            .drivers
            .fitting(ask.kind.as_deref(), ask.shape.as_deref());
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let mut after = ask.after.clone();
        let mut items = Vec::new();
        loop {
            let from = after.as_deref().and_then(|after| after.split_once('/'));
            let page = self.storage.of_kinds(&kinds, from, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(Page { items, next: None });
            };
            after = Some(format!("{}/{}", last.kind, last.id));
            for stored in &page {
                let place = self.place_of(stored)?;
                if me.level(&place).is_none()
                    || place.in_trash().is_some()
                    || under.as_ref().is_some_and(|u| !place.is_in(u))
                    || !self.fits(&place, stored, ask.shape.as_deref())?
                {
                    continue;
                }
                items.push(self.entry(me, &place, stored));
                if items.len() == limit {
                    let next = Some(format!("{}/{}", stored.kind, stored.id));
                    return Ok(Page { items, next });
                }
            }
        }
    }

    /// Whether one node fits a shape. Where people define the fields, that is
    /// different for each.
    fn fits(&self, place: &Place, stored: &Stored, shape: Option<&str>) -> Result<bool> {
        let Some(shape) = shape else { return Ok(true) };
        let kind = self.kind_of(place, stored)?;
        Ok(kind.provides.iter().any(|provides| provides.shape == shape))
    }

    /// What was shared with somebody and is in no folder they can open.
    pub fn shared(&self, me: &Me, ask: &op::Shared) -> Result<Page<Entry>> {
        let shared = self.storage.shared_with(me.id().as_str());
        let mut found = Vec::new();
        for (id, _) in shared.map_err(|e| self.wrong(e))? {
            let (place, stored) = self.place(&stored::id(&id)?)?;
            let above = place.above.as_deref();
            let elsewhere = above.is_none_or(|above| me.level(above).is_some());
            if elsewhere
                || self.is_tucked(&stored)
                || place.in_trash().is_some()
                || me.level(&place).is_none()
            {
                continue;
            }
            let key = format!("{}/{id}", name_key(&stored.name));
            found.push((key, self.entry(me, &place, &stored)));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(crate::page(found, ask.after.as_deref(), ask.limit))
    }
    /// What somebody was given, and where. Whoever can open a place can see there who
    /// else can, so this says nothing they could not look up.
    pub fn given(&self, me: &Me, ask: &op::Given) -> Result<Page<Given>> {
        let user = match &ask.user {
            Some(user) => self.person(user)?.id.clone(),
            None => me.id().clone(),
        };
        let shared = self.storage.shared_with(user.as_str());
        let mut found = Vec::new();
        for (id, share) in shared.map_err(|e| self.wrong(e))? {
            let (place, stored) = self.place(&stored::id(&id)?)?;
            let over = share.until.is_some_and(|end| end <= me.now);
            let gone = place.in_trash().is_some();
            if over || gone || self.is_tucked(&stored) || me.level(&place).is_none() {
                continue;
            }
            let entry = self.entry(me, &place, &stored);
            // By its way from the top, so that what is in a place comes right after it:
            // no name begins with a space.
            let way = entry.above.iter().map(|up| name_key(&up.name));
            let mut key: Vec<_> = way.collect();
            key.push(name_key(&entry.name));
            let share = Share {
                level: share.level,
                only_here: share.only_here,
                until: share.until,
            };
            found.push((format!("{}/ {id}", key.join("/")), Given { entry, share }));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(crate::page(found, ask.after.as_deref(), ask.limit))
    }
}
