//! Accounts, what is connected to them, and who is calling.

use crate::bag::{Account, Bag, Conn};
use crate::past::words;
use crate::place::Place;
use crate::tree::Alone;
use crate::{Inner, TOP, Tree, USERS, hold, ids, stored};
use nbk_core::*;
use nbk_driver::{Value, async_trait};
use nbk_store::{By, Edit, To};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// Somebody with an account.
pub(crate) struct Person {
    pub id: NodeId,
    pub handle: String,
    pub made: Time,
    pub account: Account,
}

impl Person {
    pub fn user(&self) -> User {
        User {
            id: self.id.clone(),
            handle: self.handle.clone(),
            name: self.account.name.clone(),
            avatar: self.account.avatar,
            state: match self.account.left {
                Some(_) => UserState::Gone,
                None => self.account.state,
            },
            picture: self.account.picture.clone(),
            // These depend on more than the account. See `Inner::user`.
            status: None,
            quiet: false,
            connects: vec![],
            made: self.made,
        }
    }

    pub fn name(&self) -> UserName {
        UserName {
            id: self.id.clone(),
            name: self.account.name.clone(),
            avatar: self.account.avatar,
        }
    }

    /// Where to reach them. If they gave no address, one that leads nowhere, for
    /// programs that need one.
    pub fn email(&self) -> String {
        let made_up = || format!("{}@users.invalid", self.handle);
        self.account.email.clone().unwrap_or_else(made_up)
    }

    pub fn zone(&self) -> String {
        self.account
            .zone
            .clone()
            .unwrap_or_else(|| crate::zones::UTC.into())
    }

    /// Whether they can come in by themselves, today and tomorrow.
    pub fn can_sign_in(&self) -> bool {
        self.account.state == UserState::On && self.account.way_in.opens()
    }

    fn connection(&self, id: &str) -> Option<&Conn> {
        self.account.connections.iter().find(|c| c.id == id)
    }
}

/// Everybody. Few enough to keep in memory, and asked at every call.
#[derive(Default)]
pub(crate) struct People {
    now: Mutex<Arc<Everybody>>,
    /// When each connection was last used. Not worth a write each time.
    used: Mutex<HashMap<String, Time>>,
    /// Held from looking whether an SSH key is free until it is taken.
    ssh: Mutex<()>,
}

#[derive(Default)]
pub(crate) struct Everybody {
    pub all: BTreeMap<NodeId, Arc<Person>>,
    /// Those who were removed, for their names and for what they had connected.
    pub left: BTreeMap<NodeId, Arc<Person>>,
    /// Who has a key, by its hash, and for which connection.
    keys: HashMap<String, (NodeId, String)>,
}

impl Everybody {
    fn of(mut all: BTreeMap<NodeId, Arc<Person>>) -> Self {
        let left = |_: &NodeId, person: &mut Arc<Person>| person.account.left.is_some();
        let left: BTreeMap<_, _> = all.extract_if(.., left).collect();
        // An SSH key can be there twice, if one was cut off, or if somebody was
        // removed and came back. The one that works counts, and then the newer
        // one: it was added when the older one did not work.
        let mut found = HashMap::<_, (_, (NodeId, String))>::new();
        // Also those of somebody who was removed, so that `enter` can say so.
        for person in all.values().chain(left.values()) {
            for one in &person.account.connections {
                let works = one.on && person.account.left.is_none();
                let order = (works, one.made);
                let known = found.get(&one.key);
                if known.is_none_or(|(other, _)| *other < order) {
                    let whose = (person.id.clone(), one.id.clone());
                    found.insert(one.key.clone(), (order, whose));
                }
            }
        }
        let keys = found.into_iter().map(|(key, (_, whose))| (key, whose));
        let keys = keys.collect();
        Self { all, left, keys }
    }

    /// Whether somebody turned this connection off, or its whole account, or
    /// removed who it belongs to. One that ended by itself was not.
    fn cut_off(&self, caller: &Caller) -> bool {
        self.all.get(&caller.user).is_none_or(|person| {
            let mut own = person.account.connections.iter();
            let own = own.find(|one| Some(&one.id) == caller.connection.as_ref());
            person.account.state == UserState::Off || own.is_none_or(|one| !one.on)
        })
    }

    /// What somebody is called, also if they were removed.
    pub fn name(&self, id: &NodeId) -> UserName {
        let person = self.all.get(id).or_else(|| self.left.get(id));
        person.map_or_else(|| gone(id), |person| person.name())
    }

    /// By ID, or by the name of their folder.
    pub fn find(&self, who: &str) -> Option<&Arc<Person>> {
        let by_id = who.parse().ok().and_then(|id: NodeId| self.all.get(&id));
        by_id.or_else(|| {
            let key = name_key(who);
            self.all.values().find(|p| name_key(&p.handle) == key)
        })
    }
}

/// Who is calling, looked up and allowed to.
pub(crate) struct Me {
    /// As they came in, to look them up again after something slow.
    pub caller: Caller,
    pub person: Arc<Person>,
    pub connection: Option<Conn>,
    /// Whether that may have ended since they did this.
    pub late: bool,
    /// Whether a driver looks around for them. Then nothing may change, whatever
    /// they could change themselves.
    pub looking: bool,
    pub really: Option<NodeId>,
    /// Whether an AI is doing this.
    pub ai: bool,
    /// Others this may not have more than either, if a node does this for
    /// somebody. See [`errands`](crate::errands).
    pub also: Vec<Me>,
    /// How many such nodes are behind this one.
    pub rounds: u32,
    /// The links such a node may follow. `None` for everybody else, who may follow
    /// any.
    pub links: Option<Vec<NodeId>>,
    pub now: Time,
    /// Every folder with something in it that they cannot open, once somebody
    /// asked.
    pub hidden: OnceLock<Option<HashSet<NodeId>>>,
}

impl Me {
    /// Somebody as they are, for asking what is theirs with nobody connected.
    pub fn of(person: Arc<Person>, now: Time) -> Self {
        Self {
            caller: Caller {
                user: person.id.clone(),
                connection: None,
                really: None,
                zone: None,
                proved: None,
            },
            ai: person.account.avatar,
            person,
            connection: None,
            late: false,
            looking: false,
            really: None,
            also: vec![],
            rounds: 0,
            links: None,
            now,
            hidden: OnceLock::new(),
        }
    }

    pub fn id(&self) -> &NodeId {
        &self.person.id
    }

    /// Whether this is anybody, who only has a link. The account it is on belongs
    /// to whoever made it.
    pub fn is_link(&self) -> bool {
        let connection = self.connection.as_ref();
        connection.is_some_and(|c| c.kind == ConnectionKind::Link)
    }

    /// Whose an upload is until something mentions it. Those of strangers are kept
    /// apart from those of whoever made the link.
    pub fn holder(&self) -> String {
        let link = self.connection.as_ref().filter(|_| self.is_link());
        link.map_or_else(
            || self.id().to_string(),
            |link| format!("{LINK}{}", link.id),
        )
    }

    /// What a link leads to, if this is somebody who only has one.
    pub fn link(&self) -> Option<&NodeId> {
        self.connection.as_ref().and_then(leads_to)
    }

    /// What they may do somewhere, with the limits of their connection.
    pub fn level(&self, place: &Place) -> Option<Level> {
        let level = self.could(place);
        match self.looking {
            // Refused before a driver is asked. What it does in a folder, or
            // outside, could not be stopped any more when it comes to saving.
            true => level.min(Some(Level::Read)),
            false => level,
        }
    }

    /// The same, also while a driver only looks around for them. To say what they
    /// could do there themselves.
    pub fn could(&self, place: &Place) -> Option<Level> {
        // Not what the one who made it may do, who is Admin in more places.
        if self.is_link() {
            let to = self.link().filter(|to| place.is_open_from(to));
            return to.map(|_| Level::Read);
        }
        let level = place.reach(self.id()).here.level(self.now);
        let level = self.capped(level, place.up().map(|p| &p.id));
        self.least(level, |other| other.could(place))
    }

    /// What they would have at something if it was in another folder, such as the
    /// one it came from.
    pub fn level_in(&self, place: &Place, folder: &Place) -> Option<Level> {
        let level = place.reach_in(folder, self.id()).here.level(self.now);
        let way = folder.up().map(|p| &p.id);
        let level = self.capped(level, std::iter::once(&place.id).chain(way));
        self.least(level, |other| other.level_in(place, folder))
    }

    /// No more than any of the others who are behind this.
    fn least(&self, level: Option<Level>, of: impl Fn(&Self) -> Option<Level>) -> Option<Level> {
        self.also.iter().map(of).fold(level, Option::min)
    }

    /// No more than what they came through may have. `way` leads up from where
    /// this is.
    fn capped<'a>(
        &self,
        level: Option<Level>,
        way: impl IntoIterator<Item = &'a NodeId>,
    ) -> Option<Level> {
        let Some(connection) = &self.connection else {
            return level;
        };
        let on_a_person = self.ai && !self.person.account.avatar;
        connection.limits.cap(level, on_a_person, way)
    }

    /// Whether something is there for them now. What is in the trash is gone for
    /// everybody who cannot put it back.
    pub fn sees(&self, place: &Place) -> bool {
        let needs = match place.in_trash() {
            Some(_) => Level::Write,
            None => Level::Read,
        };
        self.level(place) >= Some(needs)
    }

    /// What to call a folder in an answer to them. Somebody who was given
    /// something in it may not know its name.
    pub fn calls(&self, place: &Place) -> String {
        match self.level(place) {
            Some(_) => place.name.clone(),
            None => "a folder above it".into(),
        }
    }

    /// Whether they came through something that may only use some folders.
    pub fn is_small(&self) -> bool {
        let connection = self.connection.as_ref();
        connection.is_some_and(|c| c.limits.only.is_some())
    }

    /// Whether they came through something that was only given Read. It changes
    /// nothing, also not what is their own, such as how far they have read. That
    /// would keep them from hearing of something.
    pub fn only_looks(&self) -> bool {
        let connection = self.connection.as_ref();
        self.looking || connection.is_some_and(|c| c.limits.level < Level::Write)
    }

    /// When they last showed who they are, through what they are using now. Only
    /// a person can, and only as themselves.
    pub fn proved(&self) -> Option<Time> {
        let kinds = [ConnectionKind::Browser, ConnectionKind::Device];
        let theirs = |c: &&Conn| kinds.contains(&c.kind) && !self.ai && self.really.is_none();
        self.connection.as_ref().filter(theirs)?;
        let ago = Time::try_from(self.caller.proved?.as_millis()).ok()?;
        self.now.checked_sub(ago)
    }

    /// For what is only about the caller's own account, and changes it.
    pub fn may_change_own(&self) -> Result<()> {
        match self.only_looks() {
            false => Ok(()),
            true => {
                let needs = Level::Write;
                Err(Error::NoAccess { needs })
            }
        }
    }

    /// How storage writes them down.
    pub fn by(&self, request: Option<&str>) -> By {
        let named = |c: &&Conn| {
            let speaks = matches!(c.kind, ConnectionKind::Ai | ConnectionKind::Key);
            speaks || c.limits != Limits::NONE
        };
        let through = self.connection.as_ref().filter(named);
        // A stranger is nobody here, and least of all whoever made the link.
        if self.is_link() {
            return By {
                through: Some(self.holder()),
                at: self.now,
                request: request.map(|id| self.request(id)),
                ..By::default()
            };
        }
        By {
            user: Some(self.id().to_string()),
            through: through.map(|c| c.id.clone()),
            really: self.really.as_ref().map(NodeId::to_string),
            at: self.now,
            request: request.map(|id| self.request(id)),
            way: self.way(),
        }
    }

    /// A request of theirs, the way storage knows it. Somebody else's may have
    /// the same ID, and must not get the answer to this one. Neither may an AI
    /// that sees less than whoever it works for.
    pub fn request(&self, id: &str) -> String {
        if let Some(errand) = self.errand_request(id) {
            return errand;
        }
        let limited = |c: &&Conn| c.kind == ConnectionKind::Ai || c.limits != Limits::NONE;
        match self.connection.as_ref().filter(limited) {
            Some(connection) => format!("{}/{}/{id}", self.id(), connection.id),
            None => format!("{}/{id}", self.id()),
        }
    }
}

/// What somebody may do about an account.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rights {
    None,
    /// See what is connected to it, because they manage users.
    Look,
    /// Everything.
    Full,
}

impl Inner {
    pub fn everybody(&self) -> Arc<Everybody> {
        hold(&self.people.now).clone()
    }

    /// Reads every account.
    pub fn meet_everybody(&self) -> Result<()> {
        let mut all = BTreeMap::new();
        for id in self.storage.accounts().map_err(|e| self.wrong(e))?.keys() {
            let id = stored::id(id)?;
            if let Some(person) = self.meet(&id)? {
                all.insert(id, Arc::new(person));
            }
        }
        *hold(&self.people.now) = Arc::new(Everybody::of(all));
        Ok(())
    }

    fn meet(&self, id: &NodeId) -> Result<Option<Person>> {
        let (place, entry) = self.place(id)?;
        Ok(place.bag.user.clone().map(|account| Person {
            id: id.clone(),
            handle: entry.name,
            made: entry.made,
            account,
        }))
    }

    /// Reads one account again.
    pub fn meet_again(&self, id: &NodeId) -> Result<Arc<Person>> {
        let missing = || Error::not_found("that user");
        let person = Arc::new(self.meet(id)?.ok_or_else(missing)?);
        let mut now = hold(&self.people.now);
        let mut all = now.all.clone();
        all.extend(now.left.clone());
        all.insert(id.clone(), person.clone());
        *now = Arc::new(Everybody::of(all));
        drop(now);
        self.live.accounts_changed();
        Ok(person)
    }

    /// Finds a user by ID or by the name of their folder.
    pub fn person(&self, who: &str) -> Result<Arc<Person>> {
        let found = self.everybody().find(who).cloned();
        found.ok_or_else(|| Error::not_found(format!("user {who}")))
    }

    /// The same, also if they were removed, for what they did before that.
    pub fn anybody(&self, who: &str) -> Result<Arc<Person>> {
        let left = |id: NodeId| self.everybody().left.get(&id).cloned();
        let found = self.person(who);
        found.or_else(|e| who.parse().ok().and_then(left).ok_or(e))
    }

    /// Changes an account.
    pub fn change_account<T>(
        &self,
        id: &NodeId,
        by: &By,
        change: impl FnOnce(&mut Account) -> Result<T>,
    ) -> Result<(Arc<Person>, T)> {
        self.change_account_alone(&self.alone(), id, by, change)
    }

    /// The same for somebody who made sure already that nobody else does.
    fn change_account_alone<T>(
        &self,
        _alone: &Alone<'_>,
        id: &NodeId,
        by: &By,
        change: impl FnOnce(&mut Account) -> Result<T>,
    ) -> Result<(Arc<Person>, T)> {
        let (place, entry) = self.place(id)?;
        let mut bag = place.bag.clone();
        let account = bag.user.as_mut();
        let done = change(account.ok_or_else(|| Error::not_found("that user"))?)?;
        if bag != place.bag {
            self.set_bag(&place, by, entry.rev, &bag)?;
        }
        Ok((self.meet_again(id)?, done))
    }

    /// Replaces what the core keeps about a node. All of it is one thing in
    /// storage, so whoever does this reads it and writes it
    /// [alone](Inner::alone).
    pub fn set_bag(&self, place: &Place, by: &By, base: Rev, bag: &Bag) -> Result<Rev> {
        self.edit(place, by, base, To::Settings(bag.write()?))
    }

    /// Changes something about a node, and says so in the activity list.
    pub fn edit(&self, place: &Place, by: &By, base: Rev, to: To) -> Result<Rev> {
        Ok(self.edit_told(place, by, base, to, vec![])?.rev)
    }

    /// The same, and tells somebody.
    pub fn edit_told(
        &self,
        place: &Place,
        by: &By,
        base: Rev,
        to: To,
        tell: Vec<nbk_store::Tell>,
    ) -> Result<nbk_store::Saved> {
        let edit = Edit {
            node: place.id.to_string(),
            by: by.clone(),
            base,
            said: Vec::from_iter(words(&to, place)),
            to,
            tell,
        };
        let mut saved = self.edit_all(vec![edit])?;
        saved
            .pop()
            .ok_or_else(|| Error::broken("nothing was saved"))
    }

    /// Several edits in one step. What was remembered about places is forgotten
    /// before this returns, even if it failed: after an error from the disk nobody
    /// knows whether it was saved.
    pub fn edit_all(&self, edits: Vec<Edit>) -> Result<Vec<nbk_store::Saved>> {
        let mut ended = Vec::new();
        for edit in &edits {
            if matches!(edit.to, To::Trashed(true)) {
                ended.extend(self.end_in(&stored::id(&edit.node)?)?);
            }
        }
        let saved = self.storage.edit_all(edits);
        if saved.is_err() {
            self.not_ended(ended)?;
        }
        self.places.forget();
        let saved = saved.map_err(|e| self.wrong(e))?;
        self.tell();
        Ok(saved)
    }

    /// Looks a caller up. This happens at every call, so it ends the moment
    /// somebody is turned off or cut off.
    ///
    /// A link is nobody here. So whatever does not think of links refuses them.
    pub fn me(&self, caller: &Caller) -> Result<Me> {
        self.whoever(caller, false).and_then(no_link)
    }

    /// The same, also for somebody who only has a link.
    pub fn me_or_link(&self, caller: &Caller) -> Result<Me> {
        self.whoever(caller, false)
    }

    /// The same for something they did a moment ago, when their connection still
    /// worked.
    pub fn me_late(&self, caller: &Caller) -> Result<Me> {
        self.whoever(caller, true).and_then(no_link)
    }

    /// Looks them up again after something slow.
    pub fn me_again(&self, me: &Me) -> Result<Me> {
        let again = self.whoever(&me.caller, me.late)?;
        // Whoever came with a link was let in as that before.
        let again = match me.is_link() {
            true => again,
            false => no_link(again)?,
        };
        Ok(Me {
            // Or something that may only look could save after all.
            looking: me.looking,
            ..again
        })
    }

    fn whoever(&self, caller: &Caller, late: bool) -> Result<Me> {
        let connection = caller.connection.as_deref();
        let Some(really) = &caller.really else {
            let mut me = self.as_known(&caller.user, connection, late)?;
            me.caller.zone = caller.zone.clone();
            me.caller.proved = caller.proved;
            return Ok(me);
        };
        // Admin at the top means that their connection has no limits either.
        self.needs_top(&self.as_known(really, connection, late)?)?;
        Ok(Me {
            caller: caller.clone(),
            really: Some(really.clone()),
            ..self.as_known(&caller.user, None, late)?
        })
    }

    /// Somebody who is not acting as anybody else.
    pub fn myself(&self, user: &NodeId, connection: Option<&str>) -> Result<Me> {
        self.as_known(user, connection, false).and_then(no_link)
    }

    fn as_known(&self, user: &NodeId, connection: Option<&str>, late: bool) -> Result<Me> {
        if let Some(node) = connection.filter(|id| id.starts_with(crate::errands::NODE)) {
            return self.acting(user, node);
        }
        let now = (self.clock)();
        let everybody = self.everybody();
        let person = everybody.all.get(user);
        let person = person.filter(|p| p.account.state == UserState::On);
        let person = person.ok_or(Error::SignedOut)?.clone();
        let connection = match connection {
            None => None,
            Some(id) => {
                let found = person.connection(id);
                let found = found.filter(|c| late || works(c, now));
                let found = found.ok_or(Error::SignedOut)?;
                if !late && !self.may_still_connect(&person, &found.made_by, now)? {
                    return Err(Error::SignedOut);
                }
                if found.kind == ConnectionKind::Link && !self.may_still_show(&person, found, now) {
                    return Err(Error::SignedOut);
                }
                Some(found.clone())
            }
        };
        let is_ai = |c: &Conn| c.kind == ConnectionKind::Ai;
        Ok(Me {
            caller: Caller {
                user: user.clone(),
                connection: connection.as_ref().map(|c| c.id.clone()),
                really: None,
                zone: None,
                proved: None,
            },
            ai: person.account.avatar || connection.as_ref().is_some_and(is_ai),
            person,
            connection,
            late,
            looking: false,
            really: None,
            also: vec![],
            rounds: 0,
            links: None,
            now,
            hidden: OnceLock::new(),
        })
    }

    /// Whether a link still counts. Whoever made it let everybody in, and that ends
    /// when they could not do it any more. It also ends when what it shows gets into
    /// a folder with a list of its own, or the folder it is in gets one. Nobody
    /// decided that strangers are on that list.
    fn may_still_show(&self, person: &Person, link: &Conn, now: Time) -> bool {
        let to = leads_to(link).and_then(|to| self.place(to).ok());
        to.is_some_and(|(to, _)| {
            let admin = to.reach(&person.id).here.level(now) >= Some(Level::Admin);
            admin && to.lists().all(|list| link.within.contains(list))
        })
    }

    /// Whether somebody may still have what they connected. Whoever connects
    /// something to an avatar can see what it sees, and that ends when they are
    /// not an Admin of it any more. It goes on when they are again.
    fn may_still_connect(&self, person: &Person, made_by: &NodeId, now: Time) -> Result<bool> {
        if !person.account.avatar || *made_by == person.id {
            return Ok(true);
        }
        let everybody = self.everybody();
        let maker = everybody.all.get(made_by);
        if maker.is_none_or(|maker| maker.account.state != UserState::On) {
            return Ok(false);
        }
        let (avatar, _) = self.place(&person.id)?;
        Ok(avatar.reach(made_by).here.level(now) >= Some(Level::Admin))
    }

    /// Admin on the whole organization, as a person.
    pub fn needs_top(&self, me: &Me) -> Result<()> {
        let level = me.level(&*self.top()?);
        if me.ai || me.person.account.avatar || level < Some(Level::Admin) {
            let needs = Level::Admin;
            return Err(Error::NoAccess { needs });
        }
        Ok(())
    }

    /// Admin on the folder that everybody's account is in.
    pub fn manages_users(&self, me: &Me) -> Result<bool> {
        let users = self.place(&stored::id(USERS)?)?.0;
        Ok(me.level(&users) >= Some(Level::Admin))
    }

    /// What somebody may do about an account.
    pub fn rights(&self, me: &Me, user: &NodeId) -> Result<Rights> {
        let (place, _) = self.place(user)?;
        let everybody = self.everybody();
        let person = everybody.all.get(user);
        // Being Admin of a person's folder is not being that person. An avatar is
        // nobody else, so its Admins are who it answers to.
        let theirs = me.id() == user || person.is_some_and(|p| p.account.avatar);
        // An AI on a person's account never has Admin there, and an avatar has
        // Write on its own folder. So neither can connect another one. And what
        // has only some folders may not give itself more.
        if theirs && !me.is_small() && me.level(&place) >= Some(Level::Admin) {
            Ok(Rights::Full)
        } else if me.id() == user || self.manages_users(me)? {
            Ok(Rights::Look)
        } else {
            Ok(Rights::None)
        }
    }

    /// The account an operation is about: the one it names, or the caller's own.
    pub fn account_of(&self, me: &Me, user: Option<&str>, needs: Rights) -> Result<Arc<Person>> {
        let person = match user {
            Some(user) => self.person(user)?,
            None => me.person.clone(),
        };
        if self.rights(me, &person.id)? < needs {
            let needs = Level::Admin;
            return Err(Error::NoAccess { needs });
        }
        Ok(person)
    }

    pub fn connection(&self, person: &Person, one: &Conn) -> Connection {
        let everybody = self.everybody();
        Connection {
            id: one.id.clone(),
            user: person.name(),
            name: one.name.clone(),
            kind: one.kind,
            limits: one.limits.clone(),
            made_by: everybody.name(&one.made_by),
            made: one.made,
            used: hold(&self.people.used).get(&one.id).copied(),
            until: one.until,
            on: one.on,
            fingerprint: Some(one.key.clone()).filter(|key| crate::ssh_key::is_print(key)),
        }
    }

    /// Makes a connection, and its key.
    pub fn connect(
        &self,
        user: &NodeId,
        by: &By,
        made_by: &NodeId,
        new: Admit,
    ) -> Result<(Connection, String)> {
        // A door can tell the two apart, and lets a link in at one place only.
        let key = ids::key(match new.kind {
            ConnectionKind::Link => "link",
            _ => "nbk",
        })?;
        let connection = self.connect_with(user, by, made_by, new, ids::hash(&key))?;
        Ok((connection, key))
    }

    /// The same for a key that is there already. `key` is what is kept of it.
    fn connect_with(
        &self,
        user: &NodeId,
        by: &By,
        made_by: &NodeId,
        new: Admit,
        key: String,
    ) -> Result<Connection> {
        let to = match new.kind {
            ConnectionKind::Link => new.limits.only.iter().flatten().next(),
            _ => None,
        };
        let within = match to {
            Some(to) => self.place(to)?.0.lists().cloned().collect(),
            None => BTreeSet::new(),
        };
        let one = Conn {
            within,
            id: format!("c{}", ids::record(by.at)?),
            name: new.name,
            kind: new.kind,
            limits: new.limits,
            key,
            made_by: made_by.clone(),
            made: by.at,
            until: new.until,
            on: true,
        };
        let add = one.clone();
        let (person, ()) = self.change_account(user, by, |account| {
            self.only_once(user, by)?;
            account.connections.push(add);
            Ok(())
        })?;
        Ok(self.connection(&person, &one))
    }

    /// Who did something, with the names people have now.
    pub fn who(&self, by: &By) -> Who {
        let everybody = self.everybody();
        let name = |id: &str| Some(everybody.name(&id.parse().ok()?));
        let user = by.user.as_deref().and_then(name);
        let really = by.really.as_deref().and_then(name);
        // A runner is no app that somebody uses, and neither is a link.
        let through = by.through.as_deref();
        let by_link = through.is_some_and(|through| through.starts_with(LINK));
        let runs = crate::runs::runner_of(by).is_some();
        let through = through.filter(|_| !runs && !by_link);
        let through = through.map(|id| {
            let of = user.as_ref().and_then(|u| {
                let left = || everybody.left.get(&u.id);
                everybody.all.get(&u.id).or_else(left)
            });
            let one = of.and_then(|p| p.connection(id));
            let node = || self.signs_as(id).unwrap_or_else(|| id.to_owned());
            Through {
                id: id.to_owned(),
                name: one.map_or_else(node, |c| c.name.clone()),
            }
        });
        Who {
            user,
            through,
            really,
            name: by_link.then(|| "Somebody with a link".into()),
        }
    }

    /// By the system itself, for what no caller asked for.
    pub fn nobody(&self) -> By {
        By {
            at: (self.clock)(),
            ..By::default()
        }
    }

    /// The same for a link, which is nobody anywhere else.
    fn open_link(&self, key: &str) -> Result<Caller> {
        let everybody = self.everybody();
        let found = everybody.keys.get(&ids::hash(key));
        let (user, connection) = found.ok_or(Error::SignedOut)?.clone();
        let me = self.me_or_link(&Caller {
            user,
            connection: Some(connection.clone()),
            really: None,
            zone: None,
            proved: None,
        })?;
        if !me.is_link() {
            return Err(Error::SignedOut);
        }
        hold(&self.people.used).insert(connection, me.now);
        Ok(me.caller)
    }

    /// Whoever a key belongs to, if it works. `key` is what is kept of it.
    fn owner(&self, key: &str) -> Result<(Caller, Me)> {
        let everybody = self.everybody();
        let found = everybody.keys.get(key);
        let (user, connection) = found.ok_or(Error::SignedOut)?.clone();
        let caller = Caller {
            user,
            connection: Some(connection),
            really: None,
            zone: None,
            proved: None,
        };
        let me = match self.me(&caller) {
            // They have a real key, so they may know that it is no accident.
            Err(Error::SignedOut) if everybody.cut_off(&caller) => return Err(Error::CutOff),
            me => me?,
        };
        Ok((caller, me))
    }

    fn enter(&self, key: &str, act_as: Option<&str>) -> Result<Caller> {
        let (mut caller, me) = self.owner(key)?;
        hold(&self.people.used).extend(caller.connection.clone().map(|id| (id, me.now)));
        if let Some(other) = act_as {
            // First whether they may at all, so the answer does not tell who
            // has an account.
            self.needs_top(&me)?;
            let other = self.person(other)?.id.clone();
            let real = std::mem::replace(&mut caller.user, other);
            caller.really = Some(real.clone());
            let acted = self.me(&caller)?;
            // They get to know, once until they have seen it.
            let text = "acted as you";
            let what = NoticeKind::Impersonated;
            let mut tell = self.core_tells(what, acted.id(), text, Value::Null)?;
            tell.group = Some(format!("acted {real}"));
            let by = By {
                user: Some(real.to_string()),
                ..self.nobody()
            };
            self.tell_now(acted.id(), &by, vec![tell])?;
        }
        Ok(caller)
    }

    pub fn invited(&self, code: &str) -> Result<Arc<Person>> {
        let (hash, now) = (ids::hash_code(code), (self.clock)());
        let everybody = self.everybody();
        let mut all = everybody.all.values();
        let found = all.find(|p| {
            let invited = p.account.invited.as_ref();
            let on = p.account.state != UserState::Off;
            on && invited.is_some_and(|(code, until)| *code == hash && now < *until)
        });
        found.cloned().ok_or(Error::SignedOut)
    }
}

/// Before the ID of a link, where storage writes down who did something.
const LINK: &str = "link/";

/// What a link leads to. Nothing for any other connection.
pub(crate) fn leads_to(one: &Conn) -> Option<&NodeId> {
    let link = Some(one).filter(|one| one.kind == ConnectionKind::Link)?;
    link.limits.only.as_ref()?.first()
}

fn no_link(me: Me) -> Result<Me> {
    match me.is_link() {
        true => Err(Error::SignedOut),
        false => Ok(me),
    }
}

/// When something ends that somebody connects. A key that ends leaves nothing
/// behind that goes on. Signing in again does not count as an end.
fn ends_with(me: &Me, wanted: Option<Time>) -> Option<Time> {
    let ends = me.connection.as_ref();
    let ends = ends.filter(|c| c.kind != ConnectionKind::Browser);
    match (wanted, ends.and_then(|c| c.until)) {
        (Some(until), Some(end)) => Some(until.min(end)),
        (until, end) => until.or(end),
    }
}

/// How people sign in.
impl Inner {
    /// Whether nobody has signed in here yet.
    pub fn nobody_came(&self) -> bool {
        let everybody = self.everybody();
        let new = |p: &Arc<Person>| p.account.state == UserState::New;
        everybody.left.is_empty() && everybody.all.values().all(new)
    }

    fn who_has(&self, has: impl Fn(&WayIn) -> bool) -> Result<User> {
        let everybody = self.everybody();
        let mut all = everybody.all.values();
        let found = all.find(|p| has(&p.account.way_in));
        found.map(|p| p.user()).ok_or(Error::SignedOut)
    }

    /// An error if a passkey in here opens somebody else's account.
    fn opens_one_account(&self, user: &NodeId, way: &WayIn) -> Result<()> {
        let everybody = self.everybody();
        let mut others = everybody.all.values().filter(|p| p.id != *user);
        let theirs = |p: &Arc<Person>| {
            let other = &p.account.way_in;
            let same = |one: &Passkey| other.passkeys.iter().any(|theirs| theirs.id == one.id);
            way.passkeys.iter().any(same) || (!way.id.is_empty() && way.id == other.id)
        };
        match others.any(theirs) {
            false => Ok(()),
            true => {
                let why = "this passkey opens another account. Each needs one of its own";
                Err(Error::refused(why))
            }
        }
    }

    fn change_way_in(&self, user: &NodeId, change: ChangeWayIn) -> Result<()> {
        let alone = self.alone();
        let person = self.person(user.as_str())?;
        let before = &person.account.way_in;
        let mut way = before.clone();
        change(&mut way)?;
        self.opens_one_account(user, &way)?;
        if before.opens() && !way.opens() {
            self.keeps_an_admin(&*self.top()?, |other| other != user)?;
        }
        let set = |account: &mut Account| {
            account.way_in = way;
            Ok(())
        };
        self.change_account_alone(&alone, user, &self.nobody(), set)
            .map(drop)
    }
}

fn works(one: &Conn, now: Time) -> bool {
    one.on && one.until.is_none_or(|end| now < end)
}

/// Somebody whose account is not there any more.
fn gone(id: &NodeId) -> UserName {
    UserName {
        id: id.clone(),
        name: "Someone who left".into(),
        avatar: false,
    }
}

#[async_trait]
impl Accounts for Tree {
    fn is_in_call(&self, seat: &Seat) -> bool {
        self.0.is_in_call(seat)
    }

    async fn enter(&self, key: &str, act_as: Option<&str>) -> Result<Caller> {
        let (key, act_as) = (key.to_owned(), act_as.map(str::to_owned));
        self.wait(move |tree, _| tree.enter(&ids::hash(&key), act_as.as_deref()))
            .await
    }

    async fn enter_by_ssh_key(&self, fingerprint: &str, proven: bool) -> Result<Caller> {
        let print = fingerprint.to_owned();
        self.wait(move |tree, _| match crate::ssh_key::is_print(&print) {
            true if proven => tree.enter(&print, None),
            true => tree.owner(&print).map(|(caller, _)| caller),
            false => Err(Error::SignedOut),
        })
        .await
    }

    async fn open_link(&self, key: &str) -> Result<Caller> {
        self.0.open_link(key)
    }
    async fn account(&self, handle: &str) -> Result<User> {
        Ok(self.0.person(handle)?.user())
    }

    async fn invited(&self, code: &str) -> Result<User> {
        Ok(self.0.invited(code)?.user())
    }

    async fn is_new(&self) -> bool {
        self.0.nobody_came()
    }

    async fn begin(&self, code: &str, organization: &str, person: &str) -> Result<User> {
        let code = code.to_owned();
        let (organization, person) = (organization.to_owned(), person.to_owned());
        self.wait(move |tree, _| tree.begin(&code, &organization, &person))
            .await
    }

    async fn accept(&self, code: &str, change: ChangeWayIn) -> Result<User> {
        let code = code.to_owned();
        self.wait(move |tree, _| {
            let alone = tree.alone();
            // Looked up when nobody else can use it any more.
            let person = tree.invited(&code)?;
            let mut way = match person.account.state {
                UserState::New => WayIn::default(),
                _ => person.account.way_in.clone(),
            };
            change(&mut way)?;
            tree.opens_one_account(&person.id, &way)?;
            let by = tree.nobody();
            let done = tree.change_account_alone(&alone, &person.id, &by, |account| {
                account.invited = None;
                account.state = UserState::On;
                account.way_in = way;
                Ok(())
            });
            let (person, ()) = done?;
            Ok(person.user())
        })
        .await
    }

    async fn admit(&self, user: &UserId, new: Admit) -> Result<(Connection, String)> {
        let user = user.clone();
        self.wait(move |tree, _| tree.connect(&user, &tree.nobody(), &user, new))
            .await
    }

    async fn way_in(&self, user: &UserId) -> Result<WayIn> {
        Ok(self.0.person(user.as_str())?.account.way_in.clone())
    }

    async fn change_way_in(&self, user: &UserId, change: ChangeWayIn) -> Result<()> {
        let user = user.clone();
        self.wait(move |tree, _| tree.change_way_in(&user, change))
            .await
    }

    async fn with_way_in(&self, id: &str) -> Result<User> {
        let has = |way: &WayIn| !id.is_empty() && way.id == id;
        self.0.who_has(has)
    }

    async fn with_code(&self, hash: &str) -> Result<User> {
        self.0
            .who_has(|way| way.codes.iter().any(|code| code == hash))
    }

    async fn secret(&self, user: &UserId, name: &str) -> Result<Value> {
        let person = self.0.person(user.as_str())?;
        let found = person.account.secrets.get(name).cloned();
        Ok(found.unwrap_or_default())
    }

    async fn set_secret(&self, user: &UserId, name: &str, value: Value) -> Result<()> {
        let (user, name) = (user.clone(), name.to_owned());
        self.wait(move |tree, _| {
            let by = tree.nobody();
            let change = |account: &mut Account| {
                if value.is_null() {
                    account.secrets.remove(&name);
                } else {
                    account.secrets.insert(name, value);
                }
                Ok(())
            };
            tree.change_account(&user, &by, change).map(drop)
        })
        .await
    }
}

/// The operations about accounts.
impl Inner {
    pub fn get_me(&self, me: &Me) -> Result<nbk_core::Me> {
        let everybody = self.everybody();
        let top = self.top()?;
        let level = me.level(&top);
        let connection = me.connection.as_ref();
        let really = me.really.as_ref().and_then(|id| everybody.all.get(id));
        Ok(nbk_core::Me {
            user: self.user(&me.person),
            through: connection.map(|one| self.connection(&me.person, one)),
            really: really.map(|p| p.name()),
            top: top.crumb(),
            level,
            users: stored::id(USERS)?.into(),
            unseen: self.unseen(me)?,
            zone: me.person.zone(),
            zone_chosen: me.person.account.zone_chosen,
            ssh: None,
        })
    }

    pub fn users(&self, ask: op::Users) -> Page<User> {
        let everybody = self.everybody();
        let text = ask.text.map(|text| text.to_lowercase()).unwrap_or_default();
        let has = |text: &str, name: &str| name.to_lowercase().contains(text);
        let left = everybody.left.values().filter(|_| ask.gone);
        let found = everybody.all.values().chain(left);
        let found = found.filter(|p| has(&text, &p.account.name) || has(&text, &p.handle));
        let mut found: Vec<_> = found
            .map(|p| (format!("{} {}", name_key(&p.handle), p.id), self.user(p)))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        crate::page(found, ask.after.as_deref(), ask.limit)
    }

    pub fn add_user(&self, me: &Me, new: op::AddUser, by: &By) -> Result<User> {
        let name = said_name(&new.name)?;
        let handle = match new.handle {
            Some(handle) => handle,
            None => handle_for(&name),
        };
        if handle.chars().any(char::is_whitespace) {
            return Err(Error::bad_input("handle", "cannot have a space in it"));
        }
        let account = Account {
            name,
            avatar: new.avatar,
            // Nobody signs in as an avatar. AIs are connected to it.
            state: if new.avatar {
                UserState::On
            } else {
                UserState::New
            },
            never_came: false,
            left: None,
            picture: None,
            email: None,
            zone: None,
            zone_chosen: false,
            invited: None,
            connections: vec![],
            way_in: WayIn::default(),
            secrets: BTreeMap::new(),
        };
        let admin = new.avatar.then(|| me.id().clone());
        let person = self.make_user(&handle, account, admin.as_ref(), by)?;
        self.live.people_changed();
        Ok(self.user(&person))
    }

    /// Makes the folder and the account. `admin` gets Admin on it, which for an
    /// avatar means connecting AIs to it.
    pub fn make_user(
        &self,
        handle: &str,
        account: Account,
        admin: Option<&NodeId>,
        by: &By,
    ) -> Result<Arc<Person>> {
        let users = stored::id(USERS)?;
        let kind = self.kinds.user.clone();
        let avatar = account.avatar;
        let bag = Bag {
            user: Some(account),
            ..Bag::default()
        };
        let account = nbk_store::Account {
            avatar,
            disabled: None,
        };
        let mut also = vec![To::Settings(bag.write()?), To::Account(Some(account))];
        if let Some(admin) = admin {
            let share = Some(nbk_store::Share {
                level: Level::Admin,
                only_here: false,
                until: None,
            });
            let user = admin.to_string();
            also.push(To::Share { user, share });
        }
        let along = self.along();
        let id = self.make_plain(&users, handle, &kind, also, by, None)?;
        drop(along);
        self.meet_again(&id)
    }

    pub fn set_user(&self, me: &Me, ask: op::SetUser, by: &By) -> Result<User> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Look)?;
        // Whoever manages users may correct a name.
        let full = self.rights(me, &person.id)? == Rights::Full;
        if !full && (me.ai || !self.manages_users(me)?) {
            let needs = Level::Admin;
            return Err(Error::NoAccess { needs });
        }
        if let Some(picture) = &ask.picture {
            self.set_picture(me, &person, by, picture)?;
        }
        if let Some(handle) = &ask.handle {
            check_name(handle)?;
            if handle.chars().any(char::is_whitespace) {
                return Err(Error::bad_input("handle", "cannot have a space in it"));
            }
        }
        let name = ask.name.as_deref().map(said_name).transpose()?;
        // Nobody decides for somebody else where they are.
        let zone = match ask.zone.as_deref() {
            None => None,
            Some(_) if !full => {
                let needs = Level::Admin;
                return Err(Error::NoAccess { needs });
            }
            Some(zone) => {
                me.sets_zone()?;
                Some(
                    (!zone.is_empty())
                        .then(|| crate::zones::check(zone))
                        .transpose()?,
                )
            }
        };
        let _alone = self.alone();
        let (place, entry) = self.place(&person.id)?;
        let edit = |to| Edit {
            node: person.id.to_string(),
            by: by.clone(),
            base: entry.rev,
            to,
            said: vec![],
            tell: vec![],
        };
        // Both in one step, so that a request that comes again finds both done.
        let mut edits = Vec::new();
        if let Some(name) = ask.handle.filter(|handle| *handle != entry.name) {
            let parent = USERS.into();
            edits.push(edit(To::Place { parent, name }));
        }
        let mut bag = place.bag.clone();
        if let (Some(name), Some(account)) = (name, &mut bag.user) {
            account.name = name;
        }
        if let (Some(zone), Some(account)) = (zone, &mut bag.user) {
            account.zone_chosen = zone.is_some();
            // Without one it follows the device again, and this one is here.
            let device = me.caller.zone.as_deref().and_then(crate::zones::known);
            let device = device.filter(|_| me.id() == &person.id);
            account.zone = zone.or(device).or(account.zone.take());
        }
        if bag != place.bag {
            edits.push(edit(To::Settings(bag.write()?)));
        }
        if !edits.is_empty() {
            self.edit_all(edits)?;
        }
        let person = self.meet_again(&person.id)?;
        self.live.people_changed();
        Ok(self.user(&person))
    }

    pub fn invite(&self, me: &Me, ask: op::Invite, by: &By) -> Result<Invitation> {
        let person = self.person(&ask.user)?;
        if person.account.avatar {
            let why = "an avatar is not a person. Connect an AI to it instead";
            return Err(Error::refused(why));
        }
        // Whoever has the link can come in as them, and has all they have. So
        // managing users is only enough as long as that is nothing more than
        // what whoever manages them could give away anyway.
        if person.account.state != UserState::New || !self.gives_all(me, &person.id)? {
            self.needs_top(me)?;
        }
        self.invitation(&person.id, ask.days.unwrap_or(7), by)
    }

    /// Whether somebody is Admin wherever a user was given something.
    fn gives_all(&self, me: &Me, user: &NodeId) -> Result<bool> {
        let shared = self.storage.shared_with(user.as_str());
        for (node, _) in shared.map_err(|e| self.wrong(e))? {
            let (place, _) = self.place(&stored::id(&node)?)?;
            if me.level(&place) < Some(Level::Admin) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// An error if a request was done before. For what is answered with a key:
    /// that was shown once, and nobody has it any more.
    fn only_once(&self, user: &NodeId, by: &By) -> Result<()> {
        let Some(request) = &by.request else {
            return Ok(());
        };
        let before = self.storage.answered(user.as_str(), request);
        match before.map_err(|e| self.wrong(e))? {
            None => Ok(()),
            Some(_) => {
                let why = "this was done already, and what it made is shown once. Make a new one";
                Err(Error::refused(why))
            }
        }
    }

    /// Makes a code that lets somebody in. An earlier one stops working.
    pub fn invitation(&self, user: &NodeId, days: u32, by: &By) -> Result<Invitation> {
        let days = i64::from(days.clamp(1, 90));
        let until = by.at + days * 24 * 60 * 60 * 1000;
        let code = ids::code()?;
        let (person, ()) = self.change_account(user, by, |account| {
            self.only_once(user, by)?;
            account.invited = Some((ids::hash_code(&code), until));
            Ok(())
        })?;
        let user = person.user();
        Ok(Invitation { user, code, until })
    }

    pub fn turn_user(&self, ask: op::TurnUser, by: &By) -> Result<User> {
        let person = self.person(&ask.user)?;
        let alone = self.alone();
        if !ask.on {
            self.keeps_an_admin(&*self.top()?, |user| *user != person.id)?;
        }
        let (person, ()) = self.change_account_alone(&alone, &person.id, by, |account| {
            match (ask.on, account.state) {
                (false, state) => {
                    account.never_came |= state == UserState::New;
                    account.state = UserState::Off;
                    // The link may still be on its way to them.
                    account.invited = None;
                }
                (true, UserState::Off) => {
                    account.state = match std::mem::take(&mut account.never_came) {
                        true => UserState::New,
                        false => UserState::On,
                    };
                }
                (true, _) => {}
            }
            Ok(())
        })?;
        self.live.people_changed();
        Ok(self.user(&person))
    }

    pub fn connections(&self, me: &Me, ask: op::Connections) -> Result<Vec<Connection>> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Look)?;
        let all = person.account.connections.iter();
        Ok(all.map(|one| self.connection(&person, one)).collect())
    }

    /// Acting as somebody ends when one's own rights do. What was connected
    /// meanwhile would stay.
    fn as_themselves(&self, me: &Me) -> Result<()> {
        match me.really {
            None => Ok(()),
            Some(_) => {
                let why = "you are acting as somebody else. Only they can change what is \
                           connected to their account";
                Err(Error::refused(why))
            }
        }
    }

    /// Makes a link that shows a node to anybody who has it.
    pub fn make_link(
        &self,
        me: &Me,
        at: &crate::find::Found,
        ask: op::MakeLink,
        by: &By,
    ) -> Result<Connected> {
        at.whole()?;
        self.as_themselves(me)?;
        // Also not an avatar that is Admin here. Somebody could talk it into it
        // with a text, and then the folder is open to everybody.
        if me.ai {
            let why = "an AI cannot make a link for anybody. Ask a person to do it";
            return Err(Error::refused(why));
        }
        // Not what the node is called: whoever is Admin of one file in a folder
        // reads this name, and may not know what the folder is called.
        let name = ask.name.unwrap_or_else(|| "A link".into());
        let new = Admit {
            name: said_name(&name)?,
            kind: ConnectionKind::Link,
            limits: Limits {
                level: Level::Read,
                only: Some([at.place.id.clone()].into()),
            },
            until: ends_with(me, ask.until),
        };
        let (connection, key) = self.connect(me.id(), by, me.id(), new)?;
        Ok(Connected { connection, key })
    }

    /// Ends a link to a node, whoever made it.
    pub fn end_link(&self, at: &crate::find::Found, id: &str, by: &By) -> Result<Done> {
        let missing = || Error::not_found("that link");
        let everybody = self.everybody();
        let leads_here = |c: &Conn| c.id == id && leads_to(c) == Some(&at.place.id);
        let mut all = everybody.all.values();
        let person = all.find(|p| p.account.connections.iter().any(leads_here));
        self.change_account(&person.ok_or_else(missing)?.id, by, |account| {
            let mut all = account.connections.iter_mut();
            let one = all.find(|c| c.id == id).ok_or_else(missing)?;
            one.on = false;
            Ok(())
        })?;
        Ok(Done {})
    }

    /// The links that show a node to anybody.
    pub fn links(&self, me: &Me, place: &Place) -> Vec<OpenLink> {
        let everybody = self.everybody();
        let mut out = Vec::new();
        // In the trash nothing is shown to anybody.
        if place.in_trash().is_some() {
            return out;
        }
        // Whoever was turned off lets nobody in either.
        let on = |person: &&Arc<Person>| person.account.state == UserState::On;
        for person in everybody.all.values().filter(on) {
            for one in &person.account.connections {
                let Some(to) = leads_to(one).filter(|to| place.is_open_from(to)) else {
                    continue;
                };
                if !works(one, me.now) || !self.may_still_show(person, one, me.now) {
                    continue;
                }
                let to = place.up().find(|place| place.id == *to).unwrap_or(place);
                out.push(OpenLink {
                    id: one.id.clone(),
                    name: one.name.clone(),
                    to: me.level(to).map(|_| to.crumb()),
                    by: person.name(),
                    made: one.made,
                    used: hold(&self.people.used).get(&one.id).copied(),
                    until: one.until,
                });
            }
        }
        out
    }

    /// What everything that connects to an account has to go through. Whatever
    /// it is, the same rules hold.
    #[allow(clippy::too_many_arguments, reason = "each is what somebody asked for")]
    fn may_connect(
        &self,
        me: &Me,
        user: Option<&str>,
        name: &str,
        kind: ConnectionKind,
        level: Level,
        only: Option<Vec<Target>>,
        until: Option<Time>,
    ) -> Result<(NodeId, Admit)> {
        if kind == ConnectionKind::Link {
            return Err(Error::bad_input("kind", "cannot be a link. Use make_link"));
        }
        let person = self.account_of(me, user, Rights::Full)?;
        self.as_themselves(me)?;
        let new = Admit {
            name: said_name(name)?,
            kind,
            limits: Limits {
                level,
                only: self.limits(me, only)?,
            },
            until: ends_with(me, until),
        };
        Ok((person.id.clone(), new))
    }

    pub fn add_connection(&self, me: &Me, ask: op::Connect, by: &By) -> Result<Connected> {
        let user = ask.user.as_deref();
        let (user, new) = self.may_connect(
            me, user, &ask.name, ask.kind, ask.level, ask.only, ask.until,
        )?;
        let (connection, key) = self.connect(&user, by, me.id(), new)?;
        Ok(Connected { connection, key })
    }

    pub fn add_ssh_key(&self, me: &Me, ask: op::AddSshKey, by: &By) -> Result<Connection> {
        let key = crate::ssh_key::read(&ask.public_key)?;
        let name = ask.name.filter(|name| !name.trim().is_empty());
        let name = name.unwrap_or(key.comment);
        let name = if name.is_empty() { "SSH key" } else { &name };
        let user = ask.user.as_deref();
        // It is for programs and scripts, and never a way in for an AI. No protocol that
        // comes in like this needs more than Write.
        let (kind, level) = (ConnectionKind::Key, ask.level.unwrap_or(Level::Write));
        let (user, new) = self.may_connect(me, user, name, kind, level, ask.only, ask.until)?;
        let _one = hold(&self.people.ssh);
        self.is_free(&key.print, None)?;
        self.connect_with(&user, by, me.id(), new, key.print)
    }

    /// An SSH key says who somebody is, so it can only work on one account, and
    /// there only once. `but` is the connection that is asked about.
    fn is_free(&self, print: &str, but: Option<&str>) -> Result<()> {
        let everybody = self.everybody();
        let mut all = everybody.all.values().flat_map(|p| &p.account.connections);
        let used = |c: &Conn| c.on && c.key == print && Some(c.id.as_str()) != but;
        if all.any(used) {
            let why = "is in use already. Every computer should have a key of its own";
            return Err(Error::bad_input("public_key", why));
        }
        Ok(())
    }

    pub fn set_connection(&self, me: &Me, ask: op::SetConnection, by: &By) -> Result<Connection> {
        let everybody = self.everybody();
        let mut all = everybody.all.values();
        let missing = || Error::not_found(format!("connection {}", ask.id));
        let person = all.find(|p| p.connection(&ask.id).is_some());
        let person = person.ok_or_else(missing)?;
        if self.rights(me, &person.id)? < Rights::Full {
            // Whether it exists is nobody else's business.
            return Err(missing());
        }
        self.as_themselves(me)?;
        let name = ask.name.as_deref().map(said_name).transpose()?;
        let only = match ask.only {
            None => None,
            only => Some(self.limits(me, only)?),
        };
        // Meanwhile somebody else may have added the same SSH key.
        let _one = hold(&self.people.ssh);
        let key = person.connection(&ask.id).map(|one| &one.key);
        if let Some(print) = key.filter(|key| ask.on == Some(true) && crate::ssh_key::is_print(key))
        {
            self.is_free(print, Some(&ask.id))?;
        }
        let (person, one) = self.change_account(&person.id, by, |account| {
            let mut all = account.connections.iter_mut();
            let one = all.find(|c| c.id == ask.id).ok_or_else(missing)?;
            if one.kind == ConnectionKind::Link && (ask.level.is_some() || only.is_some()) {
                let why = "a link shows one thing and nothing else. Make another one";
                return Err(Error::refused(why));
            }
            one.name = name.unwrap_or_else(|| one.name.clone());
            one.limits.level = ask.level.unwrap_or(one.limits.level);
            one.limits.only = only.unwrap_or_else(|| one.limits.only.clone());
            one.on = ask.on.unwrap_or(one.on);
            Ok(one.clone())
        })?;
        Ok(self.connection(&person, &one))
    }

    /// The folders somebody chose for a connection. The top is everything.
    fn limits(
        &self,
        me: &Me,
        only: Option<Vec<Target>>,
    ) -> Result<Option<std::collections::BTreeSet<NodeId>>> {
        let Some(only) = only else { return Ok(None) };
        let mut out = std::collections::BTreeSet::new();
        for target in &only {
            if matches!(target, Target::Path(path) if path.names().is_empty()) {
                return Ok(None);
            }
            let found = self.find_open(me, target, false)?;
            // Access is to a node as a whole, so this would open all of it.
            found.whole()?;
            if found.place.id.as_str() == TOP {
                return Ok(None);
            }
            out.insert(found.place.id.clone());
        }
        Ok(Some(out))
    }
}

/// A name for people, not for a folder.
pub(crate) fn said_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(Error::bad_input("name", "must have 1 to 200 characters"));
    }
    if has_invisible(name) {
        return Err(Error::bad_input("name", "has invisible characters in it"));
    }
    Ok(name.to_owned())
}

/// `Mika Holm` becomes `mika-holm`.
pub(crate) fn handle_for(name: &str) -> String {
    let word = |part: &str| {
        let letters = part.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect::<String>()
    };
    let words: Vec<_> = name.split_whitespace().map(word).collect();
    let handle = words.join("-");
    if handle.chars().any(char::is_alphanumeric) {
        handle
    } else {
        "user".into()
    }
}
