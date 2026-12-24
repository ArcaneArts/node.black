//! Looking at nodes, making them, and moving them around.

use crate::bag::Bag;
use crate::drivers::{LINK, Work};
use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, TOP, USERS, ids, limit, not_yet, stored};
use nbk_core::*;
use nbk_driver::{Change, Fields, Kind, SyncWay, Thing, Value};
use nbk_store::{By, Create, Entry as Stored, Line, To};
use std::collections::HashSet;
use std::sync::Arc;

impl Inner {
    /// A node, as somebody may see it.
    pub fn entry(&self, me: &Me, place: &Place, stored: &Stored) -> Entry {
        let level = me.level(place);
        let mut entry = Entry {
            r#ref: place.id.clone().into(),
            name: stored.name.clone(),
            kind: stored.kind.clone(),
            holds_nodes: place.holds_nodes,
            level,
            above: vec![],
            rev: None,
            inside: None,
            bytes: None,
            total: None,
            made: None,
            changed: None,
            changed_by: None,
            limited: false,
            link: None,
            trashed: None,
            facts: Default::default(),
        };
        if level.is_none() {
            return entry;
        }
        // As far up as they can see, and no name above that.
        let above = place.up().skip(1).take_while(|p| me.level(p).is_some());
        entry.above = above.map(Place::crumb).collect();
        entry.above.reverse();
        entry.rev = Some(stored.rev);
        entry.inside = stored.inside;
        entry.bytes = stored.bytes;
        entry.made = Some(stored.made);
        entry.changed = Some(stored.changed);
        entry.limited = place.bag.limited;
        entry.link = place.bag.link.clone();
        entry
    }

    /// The same for a node that was just changed.
    pub fn entry_now(&self, me: &Me, id: &NodeId) -> Result<Entry> {
        let (place, stored) = self.place(id)?;
        Ok(self.entry(me, &place, &stored))
    }

    /// Something a driver lists, as an entry.
    fn thing(&self, me: &Me, at: &Found, thing: Thing) -> Entry {
        let name = thing.path.rsplit('/').next().unwrap_or_default().to_owned();
        let mut above = self.entry(me, &at.place, &at.entry).above;
        above.push(at.place.crumb());
        let (kind, holds_nodes) = match thing.what {
            nbk_driver::What::Folder => ("folder".into(), true),
            nbk_driver::What::File => ("file".into(), false),
            nbk_driver::What::Other(kind) => (kind, false),
        };
        Entry {
            r#ref: Ref::path(at.place.id.clone(), thing.path),
            name,
            kind,
            holds_nodes,
            level: at.level,
            above,
            rev: None,
            inside: None,
            bytes: thing.bytes,
            total: None,
            made: None,
            changed: thing.changed,
            changed_by: None,
            limited: false,
            link: None,
            trashed: None,
            facts: thing.facts,
        }
    }

    pub fn get(&self, me: &Me, at: &Found) -> Result<Entry> {
        at.whole()?;
        Ok(self.entry(me, &at.place, &at.entry))
    }

    pub fn describe(&self, me: &Me, at: &Found) -> Result<Description> {
        let kind = match self.drivers.find(&at.entry.kind) {
            Some(_) => Some(self.kind_of(&at.place, &at.entry)?),
            None => None,
        };
        let may = |needs: Level| at.level >= Some(needs);
        let above = at.place.above.as_deref().unwrap_or(&at.place);
        let fits = |op: &&&Operation| match op.needs {
            Needs::Level(needs) => may(needs),
            Needs::Action => true,
            Needs::Above => me.level(above) >= Some(Level::Admin),
            // These are not about a node.
            Needs::SignIn | Needs::Account | Needs::Users | Needs::Top => false,
        };
        let operations = OPERATIONS.iter().filter(fits);
        let operations = operations.map(|op| op.id.to_owned()).collect();
        let actions = kind.iter().flat_map(|kind| &kind.actions);
        let actions = actions.filter(|action| may(action.needs));
        Ok(Description {
            entry: self.entry(me, &at.place, &at.entry),
            operations,
            actions: actions.map(|action| action.id.clone()).collect(),
            kind: kind.map(|kind| Kind::clone(&kind)),
        })
    }

    pub fn list(&self, me: &Me, at: &Found, ask: op::List, work: &Work) -> Result<Page<Entry>> {
        let limit = limit(ask.limit);
        let after = ask.after.as_deref();
        if !at.place.holds_nodes {
            let known = self.drivers.get(&at.entry.kind)?;
            let cx = self.cx(me, at)?;
            let list = known.driver.list(&cx, at.path()?, after, limit);
            let mut things = work.ask(self.patience, &known.kind.name, list)?;
            things.truncate(limit);
            let full = things.len() == limit;
            let next = things.last().filter(|_| full).map(|t| t.path.clone());
            let items = things.into_iter().map(|t| self.thing(me, at, t));
            let items = items.collect();
            return Ok(Page { items, next });
        }
        at.whole()?;
        let found = self.storage.children(at.place.id.as_str(), after, limit);
        let found = found.map_err(|e| self.wrong(e))?;
        let full = found.len() == limit;
        let next = found.last().filter(|_| full).map(|last| last.name.clone());
        let entry = |stored: &Stored| Ok(self.entry(me, &*self.place_of(stored)?, stored));
        let items = found.iter().map(entry).collect::<Result<_>>()?;
        Ok(Page { items, next })
    }

    /// An error if a name is in use in a folder.
    pub fn is_free(&self, folder: &NodeId, name: &str) -> Result<()> {
        match self.child(folder, name)? {
            Some(taken) => Err(Error::Taken { name: taken.name }),
            None => Ok(()),
        }
    }

    /// The name something gets in a folder: this one, or a free one like it.
    fn name_in(&self, folder: &NodeId, name: &str, rename: bool) -> Result<String> {
        check_name(name)?;
        match self.is_free(folder, name) {
            Err(Error::Taken { .. }) if rename => {
                let mut taken = HashSet::new();
                self.each_child(folder, |entry| {
                    taken.insert(name_key(&entry.name));
                    Ok(())
                })?;
                Ok(free_name(name, |key| taken.contains(key)))
            }
            free => free.map(|()| name.to_owned()),
        }
    }

    /// An error if nodes cannot be put in this one.
    fn takes_nodes(&self, at: &Found) -> Result<()> {
        at.whole()?;
        if !at.place.holds_nodes {
            let why = format!("nothing can be put in {}", at.place.name);
            return Err(Error::refused(why));
        }
        if at.place.id.as_str() == USERS {
            let why = "only accounts are in here. Add a user instead";
            return Err(Error::refused(why));
        }
        Ok(())
    }

    pub fn create(
        &self,
        me: &Me,
        by: &By,
        folder: &Found,
        ask: op::Create,
        bytes: Option<Bytes>,
        work: &Work,
    ) -> Result<Made> {
        self.takes_nodes(folder)?;
        let upload = self.contents(me, ask.text, ask.blob.as_deref(), bytes)?;
        let kind = match ask.kind {
            Some(kind) => kind,
            None => {
                let known = self.drivers.by_name(&ask.name);
                known.unwrap_or(&self.kinds.file).to_owned()
            }
        };
        if kind == LINK || kind == self.kinds.user {
            let why = "nobody makes one of these by hand";
            return Err(Error::bad_input("kind", why));
        }
        let missing = |_| Error::bad_input("kind", format!("there is no kind {kind}"));
        let known = self.drivers.get(&kind).map_err(missing)?;
        if upload.is_some() && known.kind.sync != SyncWay::File {
            let why = format!("a {} has no contents of its own", known.kind.name);
            return Err(Error::bad_input("kind", why));
        }

        let id = ids::node()?;
        let folder_id = &folder.place.id;
        let name = self.name_in(folder_id, &ask.name, ask.rename)?;
        let new = nbk_driver::Node {
            id: id.clone(),
            kind: kind.clone(),
            name: name.clone(),
        };
        let level = folder.level.unwrap_or(Level::Read);
        let host = self.host(&new.id, known, Some(me), true);
        let cx = self.context(me, new, level, host.clone());
        let mut outcome = work.ask(
            self.patience,
            &known.kind.name,
            known.driver.create(&cx, ask.input),
        )?;
        if let Some(held) = upload {
            let given = |c: &Change| matches!(c, Change::Contents(_));
            if !outcome.changes.iter().any(given) {
                let contents = Change::Contents(held.blob().clone());
                outcome.changes.push(contents);
            }
            host.hold(held);
        }
        let vetted = self.vet(&cx, &host, known, &known.kind, outcome, false, work)?;
        let made = self.storage.create(Create {
            id: id.clone(),
            parent: Some(folder_id.to_string()),
            name: name.clone(),
            kind: vetted.kind,
            by: by.clone(),
            outcome: vetted.outcome,
            blobs: host.held(),
            said: vec![said("_made", "added it")],
            tell: vec![],
        });
        let made = match made {
            Ok(made) => made,
            Err(e) => {
                // Perhaps somebody took the name a moment ago.
                self.is_free(folder_id, &name)?;
                return Err(self.wrong(e));
            }
        };
        self.tell();
        let entry = self.entry_now(me, &stored::id(&made.node)?)?;
        let reply = made.reply;
        Ok(Made { entry, reply })
    }

    /// Makes a node that no driver has a say in.
    pub fn make_plain(&self, folder: &NodeId, name: &str, kind: &str, by: &By) -> Result<NodeId> {
        check_name(name)?;
        self.is_free(folder, name)?;
        let kind = match kind {
            LINK => self.drivers.link(),
            kind => self.drivers.get(kind)?.stored.clone(),
        };
        let made = self.storage.create(Create {
            id: ids::node()?,
            parent: Some(folder.to_string()),
            name: name.to_owned(),
            kind,
            by: by.clone(),
            outcome: Default::default(),
            blobs: vec![],
            said: vec![said("_made", "added it")],
            tell: vec![],
        });
        let made = made.map_err(|e| self.wrong(e))?;
        self.tell();
        stored::id(&made.node)
    }

    pub fn link(&self, me: &Me, by: &By, folder: &Found, ask: op::Link) -> Result<Entry> {
        self.takes_nodes(folder)?;
        let to = self.find(me, &ask.to, true)?;
        if to.level.is_none() {
            let needs = Level::Read;
            return Err(Error::NoAccess { needs });
        }
        let name = ask.name.unwrap_or_else(|| to.entry.name.clone());
        let name = self.name_in(&folder.place.id, &name, ask.rename)?;
        let id = self.make_plain(&folder.place.id, &name, LINK, by)?;
        let bag = Bag {
            link: Some(to.at()),
            ..Bag::default()
        };
        let quiet = By {
            request: None,
            ..by.clone()
        };
        let (_, made) = self.place(&id)?;
        self.set_bag(&id, &quiet, made.rev, &bag)?;
        self.entry_now(me, &id)
    }

    pub fn move_node(&self, me: &Me, by: &By, at: &Found, ask: op::Move) -> Result<Entry> {
        at.whole()?;
        let (place, id) = (&at.place, &at.place.id);
        if id.as_str() == TOP || id.as_str() == USERS || place.bag.user.is_some() {
            let why = format!("{} has to stay where it is", place.name);
            return Err(Error::refused(why));
        }
        let from = place.above.as_ref();
        let from = from.ok_or_else(|| Error::broken("a node that is nowhere"))?;
        let to = match &ask.to {
            None => from.clone(),
            Some(to) => {
                let to = self.find(me, to, true)?;
                if to.level < Some(Level::Write) {
                    let needs = Level::Write;
                    return Err(Error::NoAccess { needs });
                }
                self.takes_nodes(&to)?;
                if to.place.is_in(id) {
                    let why = format!("{} cannot be moved into itself", place.name);
                    return Err(Error::refused(why));
                }
                to.place
            }
        };
        let elsewhere = to.id != from.id;
        if elsewhere {
            self.may_leave(me, place)?;
        }
        let name = ask.name.unwrap_or_else(|| at.entry.name.clone());
        if !elsewhere && name == at.entry.name {
            return Ok(self.entry(me, place, &at.entry));
        }
        let name = self.name_in(&to.id, &name, ask.rename)?;
        let base = ask.base.unwrap_or(at.entry.rev);
        let to = To::Place {
            parent: to.id.to_string(),
            name,
        };
        self.edit(id, by, base, to)?;
        self.entry_now(me, id)
    }

    /// Whether somebody may take a node to another folder.
    ///
    /// Admins from above can open what is limited. So a folder that has
    /// something limited in it would open to the Admins of wherever it goes,
    /// perhaps to the very person who moves it. That is for an Admin of what is
    /// limited to decide.
    fn may_leave(&self, me: &Me, place: &Arc<Place>) -> Result<()> {
        if place.bag.limited && me.level(place) < Some(Level::Admin) {
            let why = format!(
                "{} is limited to its own list of people, and only an Admin of it can move it",
                place.name
            );
            return Err(Error::refused(why));
        }
        if place.holds_nodes {
            self.each_child(&place.id, |entry| {
                let child = self.place_of(&entry)?;
                // Without its name, because they may not know it.
                self.may_leave(me, &child).map_err(|_| {
                    Error::refused(
                        "something in it is limited, and only an Admin of that can move it",
                    )
                })
            })?;
        }
        Ok(())
    }

    pub fn settings(&self, at: &Found) -> Result<Settings> {
        at.whole()?;
        Ok(Settings {
            rev: at.entry.rev,
            quota: at.place.bag.quota,
            own: at.place.bag.own.clone(),
        })
    }

    pub fn set_settings(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::SetSettings,
    ) -> Result<Settings> {
        at.whole()?;
        let kind = &self.drivers.get(&at.entry.kind)?.kind;
        let own = match ask.own {
            Value::Object(own) => own,
            Value::Null => Fields::new(),
            _ => return Err(Error::bad_input("own", "send named values")),
        };
        let own = self.input(me, &kind.settings, own, &*self.eyes(me, at)?)?;
        let mut bag = at.place.bag.clone();
        bag.own = own.into();
        let base = ask.base.unwrap_or(at.entry.rev);
        let rev = self.set_bag(&at.place.id, by, base, &bag)?;
        Ok(Settings {
            rev,
            quota: bag.quota,
            own: bag.own,
        })
    }

    pub fn status(&self, me: &Me, at: &Found, work: &Work) -> Result<Status> {
        at.whole()?;
        let Some(known) = self.drivers.find(&at.entry.kind) else {
            return not_yet("the status of a node without a driver");
        };
        let cx = self.cx(me, at)?;
        let name = &known.kind.name;
        let health = work.ask(self.patience, name, known.driver.health(&cx));
        Ok(Status {
            // A driver that cannot say how it is doing is not doing well.
            health: health.unwrap_or_else(|e| nbk_driver::Health::Stuck {
                why: e.to_string(),
                fix: None,
            }),
            stats: work.ask(self.patience, name, known.driver.stats(&cx))?,
        })
    }
}

/// A line of the core's own for the activity list.
fn said(id: &str, text: &str) -> Line {
    Line {
        id: id.into(),
        text: text.into(),
        values: Default::default(),
    }
}
