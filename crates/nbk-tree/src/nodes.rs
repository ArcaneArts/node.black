//! Looking at nodes, making them, and moving them around.

use crate::acting::{From, Working, weight};
use crate::drivers::{Known, LINK, Work};
use crate::find::Found;
use crate::host::Eyes;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, LONGEST_PAGE, USERS, ids, limit, not_yet, stored};
use nbk_core::*;
use nbk_driver::{Change, FieldDef, Fields, Holds, Kind, SyncWay, Thing, Value};
use nbk_store::{By, Create, Entry as Stored, Lies, Line, Saved, To};
use std::collections::HashSet;
use std::sync::Arc;

/// The shortest ID a device may make up. With fewer letters, two devices could
/// come up with the same one.
const SHORTEST_ID: usize = 16;

/// How many folders can be in each other. A path on a Mac hardly holds more. Without an
/// end, somebody could make every line in the logs name thousands of folders.
pub(crate) const DEEPEST: usize = 250;

fn is_secret(holds: &Holds) -> bool {
    match holds {
        Holds::Many(one) => is_secret(one),
        one => *one == Holds::Secret,
    }
}

/// Whether a setting holds a secret. Those are kept where nobody can read them.
fn is_kept_apart(kind: &Kind, id: &str) -> bool {
    let def = kind.settings.iter().find(|def| def.id == id);
    def.is_some_and(|def: &FieldDef| is_secret(&def.holds))
}

impl Inner {
    /// A node, as somebody may see it.
    pub fn entry(&self, me: &Me, place: &Place, stored: &Stored) -> Entry {
        let level = me.level(place);
        let mut entry = Entry {
            r#ref: place.id.clone().into(),
            name: stored.name.clone(),
            kind: stored.kind.clone(),
            holds_nodes: place.holds_nodes,
            level: me.could(place),
            above: vec![],
            rev: None,
            inside: None,
            bytes: None,
            hash: None,
            total: None,
            made: None,
            changed: None,
            changed_by: None,
            limited: false,
            link: None,
            look: None,
            filled: None,
            trashed: None,
            facts: Default::default(),
            away: None,
        };
        if level.is_none() {
            return entry;
        }
        entry.name = self.called(me, place, stored);
        // As far up as they can see, and no name above that.
        let above = place.up().skip(1).take_while(|p| me.level(p).is_some());
        entry.above = above.map(Place::crumb).collect();
        entry.above.reverse();
        // Whoever only has a link learns nobody's name, and not how often something
        // changed.
        let told = !me.is_link();
        entry.rev = Some(stored.rev).filter(|_| told);
        entry.inside = stored.inside.filter(|_| told);
        entry.bytes = stored.bytes;
        // A mark is no hash, and whoever took it for one would find the contents
        // damaged.
        entry.hash = stored.hash.clone().filter(|_| stored.lies != Lies::Unread);
        entry.away = self.away(place, stored);
        // With something in it that is closed to them, the number would tell how
        // much that is.
        let hides = place.holds_nodes && self.hidden(me).is_none_or(|h| h.contains(&place.id));
        // What is in the trash is gone for whoever cannot take it out again.
        let gone = match level {
            Some(Level::Read) => stored.in_trash,
            _ => 0,
        };
        entry.total = Some(stored.total.now.saturating_sub(gone)).filter(|_| !hides);
        entry.made = Some(stored.made);
        entry.changed = Some(stored.changed);
        entry.changed_by = told.then(|| self.who(&stored.changed_by));
        entry.limited = place.limited;
        entry.link = place.link.clone();
        entry.look = Some(place.look.clone()).filter(|look| *look != Look::default());
        entry.filled = self.filled(me, place, stored, entry.away.as_ref());
        entry
    }

    /// Whether an app of its own shows it, such as a direct message.
    pub fn is_tucked(&self, stored: &Stored) -> bool {
        let known = self.drivers.find(&stored.kind);
        known.is_some_and(|known| known.kind.tucked)
    }

    /// What somebody sees as its name. Whoever starts a conversation names it after
    /// the others, so one of them would find it under their own name. For those who
    /// cannot see the folder it is in, no path has that name. They get the names of
    /// everybody else in it.
    pub fn called(&self, me: &Me, place: &Place, stored: &Stored) -> String {
        let above = place.above.as_deref();
        let has_path = above.is_none_or(|above| me.sees(above));
        if has_path || !self.is_tucked(stored) {
            return stored.name.clone();
        }
        let shared = place.shares.iter();
        let shared = shared.filter(|(_, share)| share.until.is_none_or(|until| until > me.now));
        let people: HashSet<_> = shared.map(|(id, _)| id).chain(place.owner()).collect();
        let everybody = self.everybody();
        let others = people.into_iter().filter(|id| *id != me.id());
        let mut names: Vec<_> = others
            .filter_map(|id| Some(everybody.all.get(id)?.account.name.clone()))
            .collect();
        names.sort();
        match names.is_empty() {
            true => stored.name.clone(),
            false => names.join(", "),
        }
    }

    /// The same for a node that was just changed.
    pub fn entry_now(&self, me: &Me, id: &NodeId) -> Result<Entry> {
        let (place, stored) = self.place(id)?;
        Ok(self.entry(me, &place, &stored))
    }

    /// Every folder that has something in it that somebody cannot open. Worked
    /// out once for each operation. `None` if it cannot be.
    pub fn hidden<'a>(&self, me: &'a Me) -> Option<&'a HashSet<NodeId>> {
        let work_out = || {
            let limited = self.storage.all_limited().ok()?;
            let limited = limited.iter().map(|id| stored::id(id));
            let everybody = self.everybody();
            let people = everybody.all.keys().cloned().map(Ok);
            let mut out = HashSet::new();
            for id in limited.chain(people) {
                let place = self.place(&id.ok()?).ok()?.0;
                if me.level(&place).is_none() {
                    out.extend(place.up().map(|p| p.id.clone()));
                }
            }
            // With "only this folder", the folders in it are closed.
            let shared = self.storage.shared_with(me.id().as_str()).ok()?;
            for (id, _) in shared.iter().filter(|(_, share)| share.only_here) {
                let folder = self.place(&stored::id(id).ok()?).ok()?.0;
                if self.has_closed_folder(me, &folder).ok()? {
                    out.extend(folder.up().map(|p| p.id.clone()));
                }
            }
            Some(out)
        };
        me.hidden.get_or_init(work_out).as_ref()
    }

    /// Whether a folder straight in this one is closed to somebody.
    fn has_closed_folder(&self, me: &Me, folder: &Place) -> Result<bool> {
        if folder.reach(me.id()).inside().level(me.now).is_some() {
            return Ok(false);
        }
        // Asked for by kind, because there may be thousands of files around them.
        let kinds = self.drivers.holders();
        let mut after: Option<String> = None;
        loop {
            let id = folder.id.as_str();
            let page = self.storage.ids_in(id, &kinds, after.as_deref(), 500);
            let page = page.map_err(|e| self.wrong(e))?;
            for id in &page {
                match self.place(&stored::id(id)?) {
                    Ok((child, _)) if me.level(&child).is_none() => return Ok(true),
                    // It was deleted a moment ago.
                    Ok(_) | Err(Error::NotFound { .. }) => {}
                    Err(e) => return Err(e),
                }
            }
            after = page.into_iter().next_back();
            if after.is_none() {
                return Ok(false);
            }
        }
    }

    /// Something a driver lists, as an entry.
    pub fn thing(&self, me: &Me, at: &Found, thing: Thing) -> Entry {
        let name = thing.path.rsplit('/').next().unwrap_or_default().to_owned();
        let mut above = self.entry(me, &at.place, &at.entry).above;
        above.push(at.place.crumb());
        // The folders between the node and this one.
        above.extend(thing.path.match_indices('/').map(|(end, _)| {
            let folder = &thing.path[..end];
            Crumb {
                r#ref: Ref::path(at.place.id.clone(), folder),
                name: folder.rsplit('/').next().unwrap_or_default().to_owned(),
            }
        }));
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
            level: me.could(&at.place),
            above,
            rev: None,
            inside: None,
            bytes: thing.bytes,
            hash: None,
            total: None,
            made: None,
            changed: thing.changed,
            changed_by: None,
            limited: false,
            link: None,
            look: None,
            filled: None,
            trashed: None,
            facts: thing.facts,
            away: None,
        }
    }

    pub fn get(&self, me: &Me, at: &Found, work: &Work) -> Result<Entry> {
        if let Some(Part::Path(path)) = &at.part {
            return self.get_listed(me, at, path, work);
        }
        at.whole()?;
        self.trashed_entry(me, &at.place, &at.entry)
    }

    /// Something a driver lists. A driver only gives a whole folder, so this
    /// looks for it in the one it is in.
    fn get_listed(&self, me: &Me, at: &Found, path: &str, work: &Work) -> Result<Entry> {
        let known = self.drivers.get(&at.entry.kind)?;
        let missing = || Error::not_found(at.at().to_string());
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let mut after: Option<String> = None;
        // A driver that never comes to an end is not followed forever.
        for _ in 0..1000 {
            let cx = self.cx(me, at)?;
            let list = known
                .driver
                .list(&cx, folder, after.as_deref(), LONGEST_PAGE);
            let things = work.ask(self.patience, &known.kind.name, list)?;
            let full = things.len() >= LONGEST_PAGE;
            let last = things.last().map(|thing| thing.path.clone());
            if let Some(thing) = things.into_iter().find(|thing| thing.path == path) {
                return Ok(self.thing(me, at, thing));
            }
            if !full || last == after {
                return Err(missing());
            }
            after = last;
        }
        Err(missing())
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
        // What is in the trash is there only for whoever can put it back. In a folder
        // that is not, whoever opens it sees that there is something else, and closed.
        // Somebody who only has a link does not. A page with a gap in it would say so
        // too, so it is filled up.
        let thrown = at.place.in_trash().is_some();
        self.look_there_for(at, after, limit)?;
        let (mut items, mut after) = (Vec::new(), ask.after.clone());
        loop {
            let found = self
                .storage
                .children(at.place.id.as_str(), after.as_deref(), limit);
            let found = found.map_err(|e| self.wrong(e))?;
            for stored in &found {
                let place = self.place_of(stored)?;
                let entry = self.entry(me, &place, stored);
                let closed = me.is_link() && entry.level.is_none();
                if closed || thrown && !me.sees(&place) {
                    continue;
                }
                items.push(entry);
                if items.len() == limit {
                    let next = Some(stored.name.clone());
                    return Ok(Page { items, next });
                }
            }
            if found.len() < limit {
                return Ok(Page { items, next: None });
            }
            after = found.last().map(|last| last.name.clone());
        }
    }

    /// An error unless nothing ever had this ID. What was deleted keeps its own,
    /// because links and refs in texts still have it, and so has its past.
    fn is_unused(&self, id: &NodeId) -> Result<()> {
        if id.as_str().len() < SHORTEST_ID {
            let why = format!("needs at least {SHORTEST_ID} random letters");
            return Err(Error::bad_input("id", why));
        }
        let before = self.storage.changes_of(id.as_str(), None, 1);
        let before = before.map_err(|e| self.wrong(e))?;
        if !before.is_empty() || self.storage.entry(id.as_str()).is_ok() {
            return Err(Error::refused("something else has this ID, or had it"));
        }
        Ok(())
    }

    /// The name something gets in a folder: this one, or a free one like it. `it`
    /// is a node that may be there already, and wants another name.
    pub fn name_in(
        &self,
        folder: &NodeId,
        name: &str,
        rename: bool,
        it: Option<&NodeId>,
    ) -> Result<String> {
        check_name(name)?;
        let taken = |name: &str| -> Result<Option<Stored>> {
            // Its own name is not in its way.
            let others = |found: &Stored| Some(found.id.as_str()) != it.map(NodeId::as_str);
            Ok(self.child(folder, name)?.filter(others))
        };
        let free = match taken(name)? {
            Some(taken) => Err(Error::Taken { name: taken.name }),
            None => Ok(()),
        };
        match free {
            Err(Error::Taken { .. }) if rename => {
                let mut wrong = None;
                let free = free_name(name, |key| match taken(key) {
                    Ok(found) => found.is_some(),
                    Err(e) => {
                        wrong = Some(e);
                        false
                    }
                });
                wrong.map_or(Ok(free), Err)
            }
            free => free.map(|()| name.to_owned()),
        }
    }

    /// An error if nodes cannot be put in this one.
    fn takes_nodes(&self, me: &Me, at: &Found) -> Result<()> {
        at.whole()?;
        if !at.place.holds_nodes {
            let why = format!("nothing can be put in {}", at.place.name);
            return Err(Error::refused(why));
        }
        if at.place.id.as_str() == USERS {
            let why = "only avatars are in here. Add one with add_avatar";
            return Err(Error::refused(why));
        }
        if at.place.up().count() > DEEPEST {
            let why = format!("there cannot be more than {DEEPEST} folders in each other");
            return Err(Error::refused(why));
        }
        at.in_use(me)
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
        self.takes_nodes(me, folder)?;
        if let (Some(id), Some(request)) = (&ask.id, &by.request)
            && self.storage.entry(id.as_str()).is_ok()
        {
            // Whoever asked may never have heard that it worked, and asks again.
            let before = self.storage.answered(id.as_str(), request);
            if let Some(Saved { reply, .. }) = before.map_err(|e| self.wrong(e))? {
                let entry = self.entry_now(me, id)?;
                return Ok(Made { entry, reply });
            }
        }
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
        self.fits_away(&folder.place, &kind)?;
        if upload.is_some() && known.kind.sync != SyncWay::File {
            let why = format!("a {} has no contents of its own", known.kind.name);
            return Err(Error::bad_input("kind", why));
        }

        let id = match &ask.id {
            None => ids::node()?,
            // A device made it up while it had no connection.
            Some(id) => {
                self.is_unused(id)?;
                id.to_string()
            }
        };
        let folder_id = &folder.place.id;
        let name = self.name_in(folder_id, &ask.name, ask.rename, None)?;
        if known.kind.sync == SyncWay::Own {
            return self.create_own(me, by, folder, known, id, &name, ask.input, work);
        }
        let new = nbk_driver::Node {
            id: id.clone(),
            kind: kind.clone(),
            name: name.clone(),
        };
        let level = folder.level.unwrap_or(Level::Read);
        let host = self.host(&new.id, known, Some(me), true);
        let cx = self.context(me, new, level, host.clone());
        let mut also = vec![];
        let input = match known.kind.elsewhere {
            false => self.making(me, known, ask.input, &host)?,
            true => {
                // What making one takes are its settings. They are tried first, so
                // that nobody has to find out later that a password was wrong.
                let mut own = self.input(me, &known.kind.settings, ask.input, &host)?;
                own.retain(|id, _| !is_kept_apart(&known.kind, id));
                let own = self.meet_away(known, &cx, own, None, work)?;
                let bag = crate::bag::Bag {
                    own: own.into(),
                    ..Default::default()
                };
                also.push(To::Settings(bag.write()?));
                self.read_to_the_end()?;
                Fields::new()
            }
        };
        let mut outcome = work.ask(
            self.patience,
            &known.kind.name,
            known.driver.create(&cx, input),
        )?;
        if let Some(held) = upload {
            let given = |c: &Change| matches!(c, Change::Contents(_));
            if !outcome.changes.iter().any(given) {
                let contents = Change::Contents(held.blob().clone());
                outcome.changes.push(contents);
            }
            host.hold(held);
        }
        let vetted = self.vet(&cx, &host, known, &known.kind, outcome, From::Driver, work)?;
        let more = weight(&vetted.outcome, &host.held());
        self.has_room(me, &folder.place, more)?;
        let kind = &vetted.kind;
        let notices = &vetted.notices;
        let tell = self.tells(
            me.did(),
            &folder.place,
            &cx.node,
            known,
            kind,
            notices,
            work,
        )?;
        let told: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
        // A lot can happen while a large file arrives.
        let along = self.along();
        let (me, folder) = &self.again(me, folder_id, Level::Write)?;
        self.takes_nodes(me, folder)?;
        let made = self.storage.create(Create {
            id: id.clone(),
            parent: Some(folder_id.to_string()),
            name: name.clone(),
            kind: vetted.kind,
            by: by.clone(),
            outcome: vetted.outcome,
            blobs: host.held(),
            also,
            said: vec![said("_made", "added it")],
            tell,
            // Nothing can have been changed in a time to come.
            dated: ask.dated.map(|at| at.clamp(0, by.at)),
        });
        let made = made.map_err(|e| self.wrong(e))?;
        if known.kind.elsewhere {
            self.is_connected(&stored::id(&made.node)?)?;
        }
        drop(along);
        self.tell();
        self.live.told(told);
        if !made.repeated {
            self.keep_secrets(by, &stored::id(&made.node)?, host.typed())?;
        }
        let entry = self.entry_now(me, &stored::id(&made.node)?)?;
        let reply = made.reply;
        Ok(Made { entry, reply })
    }

    /// What somebody sent to make a node with, checked if its kind says what it
    /// takes.
    fn making(&self, me: &Me, known: &Known, input: Fields, eyes: &Eyes) -> Result<Fields> {
        match &*known.kind.input {
            [] => Ok(input),
            defs => self.input(me, defs, input, eyes),
        }
    }

    /// Makes a node that has a folder of its own. The folder needs the node to be
    /// there, so this takes two steps. If the driver refuses, the node goes again.
    #[allow(clippy::too_many_arguments, reason = "it is a part of the one above")]
    fn create_own(
        &self,
        me: &Me,
        by: &By,
        folder: &Found,
        known: &Known,
        id: String,
        name: &str,
        input: Fields,
        work: &Work,
    ) -> Result<Made> {
        self.has_room(me, &folder.place, 1)?;
        // From before it is there, so that nobody finds its folder half full.
        let _turn = self.turn_for(&stored::id(&id)?, self.patience);
        let along = self.along();
        let (me, folder) = &self.again(me, &folder.place.id, Level::Write)?;
        self.takes_nodes(me, folder)?;
        let made = self.storage.create(Create {
            id,
            parent: Some(folder.place.id.to_string()),
            name: name.to_owned(),
            kind: known.stored.clone(),
            by: by.clone(),
            outcome: Default::default(),
            blobs: vec![],
            also: vec![],
            said: vec![said("_made", "added it")],
            tell: vec![],
            dated: None,
        });
        let made = made.map_err(|e| self.wrong(e))?;
        drop(along);
        let id = stored::id(&made.node)?;
        let (_, entry) = self.place(&id)?;
        if made.repeated {
            let entry = self.entry_now(me, &id)?;
            let reply = made.reply;
            return Ok(Made { entry, reply });
        }
        // The request made the node, and is not to be answered by what follows.
        let quiet = By {
            request: None,
            ..by.clone()
        };
        let making = Working::Making;
        let filled = self.change_by(me, &quiet, &id, None, making, work, |me, now, eyes, cx| {
            let input = self.making(me, known, input.clone(), eyes)?;
            let create = known.driver.create(cx, input);
            let outcome = work.ask(self.patience_with(known), &known.kind.name, create)?;
            let kind = self.kind_of(&now.place, &now.entry)?;
            self.vet(cx, eyes, known, &kind, outcome, From::Driver, work)
        });
        match filled {
            Ok(filled) => Ok(Made {
                entry: self.entry_now(me, &id)?,
                reply: filled.reply,
            }),
            Err(e) => {
                let gone = self.storage.delete(nbk_store::Delete {
                    node: id.to_string(),
                    by: quiet,
                    base: entry.rev,
                    said: vec![],
                });
                self.places.forget();
                self.tell();
                gone.map_err(|e| self.wrong(e))?;
                Err(e)
            }
        }
    }

    /// Makes a node that no driver has a say in, with all it needs in one step.
    pub fn make_plain(
        &self,
        folder: &NodeId,
        name: &str,
        kind: &str,
        also: Vec<To>,
        by: &By,
        dated: Option<Time>,
    ) -> Result<NodeId> {
        check_name(name)?;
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
            also,
            said: vec![said("_made", "added it")],
            tell: vec![],
            dated: dated.map(|at| at.clamp(0, by.at)),
        });
        let made = made.map_err(|e| self.wrong(e))?;
        self.tell();
        stored::id(&made.node)
    }

    pub fn link(&self, me: &Me, by: &By, folder: &Found, ask: op::Link) -> Result<Entry> {
        self.takes_nodes(me, folder)?;
        self.fits_away(&folder.place, LINK)?;
        let to = self.find_open(me, &ask.to, true)?;
        let along = self.along();
        let (me, folder) = &self.again(me, &folder.place.id, Level::Write)?;
        self.takes_nodes(me, folder)?;
        let name = ask.name.unwrap_or_else(|| to.entry.name.clone());
        let name = self.name_in(&folder.place.id, &name, ask.rename, None)?;
        let also = vec![To::Link(Some(to.at().to_string()))];
        let id = self.make_plain(&folder.place.id, &name, LINK, also, by, ask.dated)?;
        drop(along);
        self.entry_now(me, &id)
    }

    pub fn move_node(&self, me: &Me, by: &By, at: &Found, ask: op::Move) -> Result<Entry> {
        at.whole()?;
        // Somewhere else, other people can open it. A new name changes nothing for
        // anybody, so others can go on.
        let (_alone, _along) = match ask.to {
            Some(_) => (Some(self.alone()), None),
            None => (None, Some(self.along())),
        };
        let (me, at) = &self.again(me, &at.place.id, Level::Write)?;
        at.in_use(me)?;
        let (place, id) = (&at.place, &at.place.id);
        if place.is_fixed() {
            let why = format!("{} has to stay where it is", place.name);
            return Err(Error::refused(why));
        }
        let from = place.above.as_ref();
        let from = from.ok_or_else(|| Error::broken("a node that is nowhere"))?;
        let to = match &ask.to {
            None => from.clone(),
            Some(to) => self.goes_to(me, place, to)?,
        };
        let elsewhere = to.id != from.id;
        if elsewhere {
            self.may_go(me, place, &to, false)?;
        }
        let name = ask.name.unwrap_or_else(|| at.entry.name.clone());
        // With an ID it is remembered, or the same request would move it back later, after
        // somebody else has moved it.
        if !elsewhere && name == at.entry.name && by.request.is_none() {
            return Ok(self.entry(me, place, &at.entry));
        }
        let name = self.name_in(&to.id, &name, ask.rename, Some(id))?;
        let base = ask.base.unwrap_or(at.entry.rev);
        let to = To::Place {
            parent: to.id.to_string(),
            name,
        };
        self.edit(place, by, base, to)?;
        self.entry_now(me, id)
    }

    /// The folder somebody wants to put a node in.
    pub fn goes_to(&self, me: &Me, place: &Place, to: &Target) -> Result<Arc<Place>> {
        let to = self.find_open(me, to, true)?;
        if to.level < Some(Level::Write) {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        self.takes_nodes(me, &to)?;
        if to.place.is_in(&place.id) {
            let why = format!("{} cannot be moved into itself", place.name);
            return Err(Error::refused(why));
        }
        Ok(to.place)
    }

    /// Whether somebody may take a node to another folder, whichever way: by
    /// moving it, by putting it back from the trash, or with undo.
    ///
    /// What somebody has comes from the folders above. So a move could give them
    /// more than they were given, most of all by carrying something home. Nobody
    /// gets more by moving. An Admin has everything already, and can do it.
    /// `back` is for whoever takes back their own move and has lost nothing since:
    /// they had this.
    ///
    /// Admins from above can also open what is limited. So a folder that has
    /// something limited in it would open to the Admins of wherever it goes.
    /// That is for an Admin of what is limited to decide.
    pub fn may_go(&self, me: &Me, place: &Place, to: &Place, back: bool) -> Result<()> {
        self.has_room_for(me, place, to)?;
        self.may_go_away(me, place, to)?;
        let now = place.reach(me.id());
        let runs = |grant: Grant| grant.level(me.now) == Some(Level::Admin);
        let then = place.reach_in(to, me.id());
        let more = !then.here.is_within(now.here, me.now)
            || place.holds_nodes && !then.inside().is_within(now.inside(), me.now);
        let is_admin = me.level(place) == Some(Level::Admin);
        let is_admin = is_admin && (!place.holds_nodes || runs(now.inside()));
        // Taking their own move back must still not open what was closed since.
        let closed = || self.hidden(me).is_none_or(|h| h.contains(&place.id));
        if more && !is_admin && (!back || closed()) {
            let why = format!(
                "you would have more access to {} there than you have now. \
                 An Admin of it can move it",
                place.name
            );
            return Err(Error::refused(why));
        }
        for limited in self.storage.all_limited().map_err(|e| self.wrong(e))? {
            let limited = self.place(&stored::id(&limited)?)?.0;
            if !limited.is_in(&place.id) || me.level(&limited) >= Some(Level::Admin) {
                continue;
            }
            // Without its name, because they may not know it.
            let why = if limited.id == place.id {
                format!(
                    "{} is limited, and only an Admin of it can move it",
                    place.name
                )
            } else {
                "something in it is limited, and only an Admin of that can move it".into()
            };
            return Err(Error::refused(why));
        }
        Ok(())
    }

    pub fn settings(&self, at: &Found) -> Result<Settings> {
        at.whole()?;
        let mut out = at.place.bag.settings(at.entry.rev);
        // Those say something about the network around the server.
        if at.level < Some(Level::Admin) {
            out.servers.clear();
        }
        if self.hides_settings(&at.entry.kind, at.level) {
            out.own = Value::Null;
        }
        Ok(out)
    }

    /// An error if a node does not fit where it goes. Folders that it is in
    /// already count it.
    fn has_room_for(&self, me: &Me, place: &Place, to: &Place) -> Result<()> {
        let everybody = self.everybody();
        let before = place.owner().map(|avatar| everybody.pays_for(avatar));
        // Something that goes to another avatar of the same maker takes up no more.
        let others = |folder: &Place| {
            folder.bag.user.is_some() && before != Some(everybody.pays_for(&folder.id))
        };
        let new = |folder: &&Place| {
            !place.is_in(&folder.id) && (folder.bag.quota.is_some() || others(folder))
        };
        if !to.up().any(|folder| new(&folder)) {
            return Ok(());
        }
        let total = self.storage.total(place.id.as_str());
        let total = total.map_err(|e| self.wrong(e))?;
        let more = total.now + total.old;
        to.up().filter(new).try_for_each(|folder| {
            self.fits_in(me, folder, more)?;
            match others(folder) {
                true => self.fits_with_maker(folder, more),
                false => Ok(()),
            }
        })
    }

    pub fn set_settings(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::SetSettings,
        work: &Work,
    ) -> Result<Settings> {
        at.whole()?;
        let known = self.drivers.get(&at.entry.kind)?;
        let kind = &known.kind;
        let own = match ask.own {
            Value::Object(own) => own,
            Value::Null => Fields::new(),
            _ => return Err(Error::bad_input("own", "send named values")),
        };
        let eyes = self.eyes(me, at)?;
        let mut own = self.input(me, &kind.settings, own, &eyes)?;
        own.retain(|id, _| !is_kept_apart(kind, id));
        if kind.elsewhere {
            let cx = self.cx_with(me, at, eyes.clone());
            own = self.meet_away(known, &cx, own, Some(&at.place.bag.own), work)?;
        }
        let alone = self.alone();
        let (me, at) = &self.again(me, &at.place.id, Level::Admin)?;
        at.in_use(me)?;
        let mut bag = at.place.bag.clone();
        bag.own = own.into();
        let base = ask.base.unwrap_or(at.entry.rev);
        let rev = self.set_bag(&at.place, by, base, &bag)?;
        drop(alone);
        self.keep_secrets(by, &at.place.id, eyes.typed())?;
        Ok(bag.settings(rev))
    }

    pub fn status(&self, me: &Me, at: &Found, work: &Work) -> Result<Status> {
        at.whole()?;
        let Some(known) = self.drivers.find(&at.entry.kind) else {
            return not_yet("the status of a node without a driver");
        };
        let cx = self.cx(me, at)?;
        let name = &known.kind.name;
        let mut health = work.ask(self.patience, name, known.driver.health(&cx));
        // Nobody gets through to where it is.
        if let Some(why) = self.trouble_away_for(at) {
            health = Ok(nbk_driver::Health::Stuck { why, fix: None });
        }
        // Something that fails again and again is not fine, whatever it says.
        if let (Ok(nbk_driver::Health::Fine), Some(why)) =
            (&health, self.runs.trouble(&at.entry.id))
        {
            health = Ok(nbk_driver::Health::Stuck { why, fix: None });
        }
        Ok(Status {
            // A driver that cannot say how it is doing is not doing well.
            health: health.unwrap_or_else(|e| nbk_driver::Health::Stuck {
                why: e.to_string(),
                fix: None,
            }),
            stats: {
                let stats = work.ask(self.patience, name, known.driver.stats(&cx))?;
                self.stats_away(&at.place)?
                    .into_iter()
                    .chain(stats)
                    .collect()
            },
        })
    }
}

/// A line of the core's own for the activity list.
fn said(id: &str, text: &str) -> Line {
    Line {
        id: id.into(),
        text: text.into(),
        values: Default::default(),
        by: None,
    }
}
