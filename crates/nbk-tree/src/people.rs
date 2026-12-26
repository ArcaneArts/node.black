//! Avatars, what lets somebody in to one, and who is calling.
//!
//! There is one kind. A person signs in to an avatar, or an AI connects to it over
//! MCP, or both. What it may do does not depend on that. What does depend on it is
//! who looks after its ways in: whoever signs in to it, and as long as nobody does,
//! the Admins of its folder.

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

/// How lately somebody must have shown who they are, to let anybody in to an avatar.
/// The same as at the door.
const FRESH: Time = 10 * 60 * 1000;

/// An avatar.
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
            person: self.account.way_in.opens(),
            since: (self.account.way_in.opens()).then_some(self.account.came),
            mcp: self.mcp().is_some(),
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

    /// What is connected to it over MCP, if that works.
    fn mcp(&self) -> Option<&Conn> {
        let mut all = self.account.connections.iter();
        all.find(|one| one.kind == ConnectionKind::Mcp && one.on)
    }

    /// Whether a person can come in by themselves, today and tomorrow. While an
    /// avatar is turned off, it still belongs to them.
    pub fn is_somebodys(&self) -> bool {
        self.account.way_in.opens()
    }

    /// The same letters as long as it is the same person who signs in, and none if
    /// nobody does.
    pub fn mark(&self) -> String {
        let way = &self.account.way_in;
        let mark = way.opens().then(|| ids::hash(&way.id)[..16].to_owned());
        mark.unwrap_or_default()
    }

    /// The same, right now.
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
            // One that went to another avatar has no key here any more.
            let known = person.account.connections.iter();
            for one in known.filter(|one| !one.key.is_empty()) {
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

    /// Whose room an avatar takes up: its own, or that of whoever made it if nobody
    /// signs in to it.
    pub fn pays_for(&self, avatar: &NodeId) -> NodeId {
        let mut at = avatar;
        // Nobody was made by one that came later, so this ends. A damaged file could say
        // so all the same.
        for _ in 0..self.all.len() {
            let person = self.all.get(at).filter(|person| !person.is_somebodys());
            match person.and_then(|person| person.account.maker.as_ref()) {
                Some(maker) if self.all.contains_key(maker) => at = maker,
                _ => break,
            }
        }
        at.clone()
    }

    /// Whether somebody turned this connection off, or its whole avatar, or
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
    /// How that one came in. See [`later`](crate::later).
    pub acting: Option<String>,
    /// Whether this came over MCP.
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
            ai: false,
            person,
            connection: None,
            late: false,
            looking: false,
            really: None,
            acting: None,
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
        connection.limits.cap(level, way)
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

    /// Whether an AI is doing this where a person signs in as well. It may do the
    /// same, and is still not them: what it looked at, they have not seen.
    pub fn beside_a_person(&self) -> bool {
        self.ai && self.person.is_somebodys()
    }

    /// The avatar that did this, which is not told of it. An AI that works as it is the
    /// same. A stranger with a link is not whoever made that, and what a node does for
    /// somebody was not them: both want to hear of it.
    pub fn did(&self) -> Option<&NodeId> {
        (!self.is_link() && !self.is_errand()).then(|| self.id())
    }

    /// An error if nobody showed a moment ago who they are. For what lets somebody in
    /// to an avatar, or whoever has a key or sits at an unlocked computer could stay
    /// after they were cut off. And for what opens the network around the server.
    pub fn is_really_them(&self) -> Result<()> {
        match self.proved() {
            Some(at) if self.now.saturating_sub(at) <= FRESH => Ok(()),
            _ => Err(Error::Prove),
        }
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

    /// For what is only about the caller's own avatar, and changes it.
    pub fn may_change_own(&self) -> Result<()> {
        match self.only_looks() {
            false => Ok(()),
            true => {
                let needs = Level::Write;
                Err(Error::NoAccess { needs })
            }
        }
    }

    /// Whether people are told what they came through: an AI, a script, or something
    /// that may do less than they may.
    pub fn is_named(&self) -> bool {
        let speaks = |c: &Conn| matches!(c.kind, ConnectionKind::Mcp | ConnectionKind::Key);
        let connection = self.connection.as_ref();
        connection.is_some_and(|c| speaks(c) || c.limits != Limits::NONE)
    }

    /// How storage writes them down.
    pub fn by(&self, request: Option<&str>) -> By {
        let through = self.connection.as_ref().filter(|_| self.is_named());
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
    /// the same ID, and must not get the answer to this one. Neither may a key that
    /// sees less than whoever it belongs to.
    pub fn request(&self, id: &str) -> String {
        if let Some(errand) = self.errand_request(id) {
            return errand;
        }
        let limited = |c: &&Conn| c.limits != Limits::NONE;
        match self.connection.as_ref().filter(limited) {
            Some(connection) => format!("{}/{}/{id}", self.id(), connection.id),
            None => format!("{}/{id}", self.id()),
        }
    }
}

/// What somebody may do about an avatar.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rights {
    None,
    /// See what is connected to it, because they manage avatars.
    Look,
    /// Everything.
    Full,
}

impl Inner {
    pub fn everybody(&self) -> Arc<Everybody> {
        hold(&self.people.now).clone()
    }

    /// Reads every avatar.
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

    /// Reads one avatar again.
    pub fn meet_again(&self, id: &NodeId) -> Result<Arc<Person>> {
        let missing = || Error::not_found("that avatar");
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

    /// Finds an avatar by ID or by the name of their folder.
    pub fn person(&self, who: &str) -> Result<Arc<Person>> {
        let found = self.everybody().find(who).cloned();
        found.ok_or_else(|| Error::not_found(format!("avatar {who}")))
    }

    /// The same, also if they were removed, for what they did before that.
    pub fn anybody(&self, who: &str) -> Result<Arc<Person>> {
        let left = |id: NodeId| self.everybody().left.get(&id).cloned();
        let found = self.person(who);
        found.or_else(|e| who.parse().ok().and_then(left).ok_or(e))
    }

    /// Changes an avatar.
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
        let done = change(account.ok_or_else(|| Error::not_found("that avatar"))?)?;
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
        let theirs = self.as_known(really, connection, late)?;
        self.needs_top(&theirs)?;
        Ok(Me {
            caller: caller.clone(),
            really: Some(really.clone()),
            acting: theirs.found_by(),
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
        if let Some(found) = connection.and_then(|kept| self.as_before(user, kept)) {
            return found;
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
        let is_ai = |c: &Conn| c.kind == ConnectionKind::Mcp;
        Ok(Me {
            caller: Caller {
                user: user.clone(),
                connection: connection.as_ref().map(|c| c.id.clone()),
                really: None,
                zone: None,
                proved: None,
            },
            ai: connection.as_ref().is_some_and(is_ai),
            person,
            connection,
            late,
            looking: false,
            really: None,
            acting: None,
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
    /// decided that strangers are on that list. And it ends with the AI or the script
    /// that made it.
    fn may_still_show(&self, person: &Person, link: &Conn, now: Time) -> bool {
        let is_there = |id: &String| {
            let maker = person.connection(id).filter(|one| works(one, now));
            maker.is_some_and(|one| {
                let may = self.may_still_connect(person, &one.made_by, now);
                may.unwrap_or(false)
            })
        };
        if !link.through.as_ref().is_none_or(is_there) {
            return false;
        }
        let to = leads_to(link).and_then(|to| self.place(to).ok());
        to.is_some_and(|(to, _)| {
            let admin = to.reach(&person.id).here.level(now) >= Some(Level::Admin);
            admin && to.lists().all(|list| link.within.contains(list))
        })
    }

    /// Whether somebody may still have what they connected to an avatar they look
    /// after. That ends when they are not its Admin any more, and when a person
    /// signs in to it. It goes on when they are again.
    fn may_still_connect(&self, person: &Person, made_by: &NodeId, now: Time) -> Result<bool> {
        if *made_by == person.id {
            return Ok(true);
        }
        let everybody = self.everybody();
        let maker = everybody.all.get(made_by);
        let gone = maker.is_none_or(|maker| maker.account.state != UserState::On);
        if person.is_somebodys() || gone {
            return Ok(false);
        }
        let (avatar, _) = self.place(&person.id)?;
        Ok(avatar.reach(made_by).here.level(now) >= Some(Level::Admin))
    }

    /// Admin on the whole organization.
    pub fn needs_top(&self, me: &Me) -> Result<()> {
        let level = me.level(&*self.top()?);
        if level < Some(Level::Admin) {
            let needs = Level::Admin;
            return Err(Error::NoAccess { needs });
        }
        Ok(())
    }

    /// Admin on the folder that every avatar is in.
    pub fn manages_users(&self, me: &Me) -> Result<bool> {
        let users = self.place(&stored::id(USERS)?)?.0;
        Ok(me.level(&users) >= Some(Level::Admin))
    }

    /// What somebody may do about an avatar.
    pub fn rights(&self, me: &Me, user: &NodeId) -> Result<Rights> {
        let (place, _) = self.place(user)?;
        let everybody = self.everybody();
        let person = everybody.all.get(user);
        // Being Admin of somebody's folder is not being them. Where nobody signs in,
        // the Admins are who it answers to.
        let theirs = me.id() == user || person.is_some_and(|p| !p.is_somebodys());
        // What has only some folders may not give itself more.
        if theirs && !me.is_small() && me.level(&place) >= Some(Level::Admin) {
            Ok(Rights::Full)
        } else if me.id() == user || self.manages_users(me)? {
            Ok(Rights::Look)
        } else {
            Ok(Rights::None)
        }
    }

    /// The avatar an operation is about: the one it names, or the caller's own.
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

    /// Makes a connection, and its key. There is one over MCP, so the one before is
    /// cut off.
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
        let is_link = new.kind == ConnectionKind::Link;
        let one = Conn {
            within,
            through: by.through.clone().filter(|_| is_link),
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
            if add.kind == ConnectionKind::Mcp {
                cut_off(account, &[ConnectionKind::Mcp]);
            }
            if account.state == UserState::New {
                account.state = UserState::On;
            }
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
        let through = through.and_then(|id| {
            let of = user.as_ref().and_then(|u| {
                let left = || everybody.left.get(&u.id);
                everybody.all.get(&u.id).or_else(left)
            });
            let one = of.and_then(|p| p.connection(id));
            // What came over MCP is what the avatar did. There is nothing to add.
            if one.is_some_and(|one| one.kind == ConnectionKind::Mcp) {
                return None;
            }
            let node = || self.signs_as(id).unwrap_or_else(|| id.to_owned());
            Some(Through {
                id: id.to_owned(),
                name: one.map_or_else(node, |c| c.name.clone()),
            })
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
            // First whether they may at all, so the answer does not tell who is
            // here. Being somebody else is not a thing that an avatar can do by
            // itself. A person does it, and is named for it.
            self.needs_top(&me)?;
            if me.ai {
                let needs = Level::Admin;
                return Err(Error::NoAccess { needs });
            }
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
        let found = found.filter(|p| self.still_invites(p));
        found.cloned().ok_or(Error::SignedOut)
    }

    /// Whether whoever made the invitation to an avatar could still make one. They
    /// have the code, so it ends with what they connected.
    fn still_invites(&self, person: &Person) -> bool {
        let Some((user, through)) = &person.account.invited_by else {
            return true;
        };
        let may = self
            .myself(user, Some(through))
            .and_then(|me| match person.is_somebodys() {
                true => self.needs_top(&me).map(|()| true),
                false => self.manages_users(&me),
            });
        may.unwrap_or(false)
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

/// Cuts off everything of some kinds that an avatar has. For one over MCP the key
/// stays known, so that whoever has it hears that it was cut off.
fn cut_off(account: &mut Account, kinds: &[ConnectionKind]) {
    let all = account.connections.iter_mut();
    for one in all.filter(|one| kinds.contains(&one.kind)) {
        one.on = false;
    }
}

/// What a person signs in with, and an AI connects through.
impl Inner {
    /// A person signs in to an avatar from now on that nobody signed in to before. It
    /// is theirs alone: nobody else can open its folder or anything in it any more, and
    /// everything that was connected to it is cut off. Otherwise whoever made it could
    /// have left a way in for themselves.
    ///
    /// With `same`, it is a person who looked after it. Then only the others who did
    /// are out. What this one connected stays, as their own, and so does what they
    /// shared with somebody.
    fn arrive_at(
        &self,
        alone: &Alone<'_>,
        avatar: &NodeId,
        by: &By,
        same: Option<&NodeId>,
    ) -> Result<()> {
        let (place, _) = self.place(avatar)?;
        let looked = |user: &NodeId| {
            let share = place.shares.get(user);
            share.is_some_and(|share| share.level == Level::Admin)
        };
        let everybody = self.everybody();
        let gone = everybody.left.keys().chain(everybody.all.keys());
        let gone = gone.filter(|user| *user != avatar && (same.is_none() || looked(user)));
        let mut edits = Vec::new();
        for user in gone {
            let shared = self.storage.shared_with(user.as_str());
            for (node, _) in shared.map_err(|e| self.wrong(e))? {
                let (at, entry) = self.place(&stored::id(&node)?)?;
                if at.up().any(|up| up.id == *avatar) {
                    edits.push(Edit {
                        node,
                        by: by.clone(),
                        base: entry.rev,
                        to: To::Share {
                            user: user.to_string(),
                            share: None,
                        },
                        said: vec![],
                        tell: vec![],
                    });
                }
            }
        }
        if !edits.is_empty() {
            self.edit_all(edits)?;
        }
        let done = self.change_account_alone(alone, avatar, by, |account| {
            for one in &mut account.connections {
                match Some(&one.made_by) == same {
                    true => one.made_by = avatar.clone(),
                    false => one.on = false,
                }
            }
            Ok(())
        });
        done.map(drop)
    }

    /// Somebody else signs in to an avatar from now on. What the last person connected
    /// to the ones they looked after ends, because they still have those keys. Whoever
    /// comes looks after them now.
    fn end_made_by(&self, alone: &Alone<'_>, avatar: &NodeId, by: &By) -> Result<()> {
        let theirs = |one: &Conn| one.on && one.made_by == *avatar;
        for other in self.everybody().all.values() {
            if other.id == *avatar || !other.account.connections.iter().any(theirs) {
                continue;
            }
            self.change_account_alone(alone, &other.id, by, |account| {
                let all = account.connections.iter_mut();
                all.filter(|one| theirs(one)).for_each(|one| one.on = false);
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Takes a way in off an avatar. It ends, or it goes to another one.
    pub fn take_way_in(&self, me: &Me, ask: op::TakeWayIn, by: &By) -> Result<User> {
        let from = self.account_of(me, ask.user.as_deref(), Rights::Full)?;
        self.as_themselves(me)?;
        me.is_really_them()?;
        let to = match ask.to.as_deref() {
            None => None,
            to => Some(self.account_of(me, to, Rights::Full)?),
        };
        let alone = self.alone();
        // Again, now that nobody else changes who has what.
        let me = &self.me_again(me)?;
        let again = |one: &Person| self.account_of(me, Some(one.id.as_str()), Rights::Full);
        let from = again(&from)?;
        let to = to.map(|to| again(&to)).transpose()?;
        if let Some(to) = &to {
            if to.id == from.id {
                return Err(Error::bad_input("to", "is the same avatar"));
            }
            if to.account.state == UserState::Off {
                return Err(Error::refused(format!("{} is turned off", to.account.name)));
            }
            let has = match ask.way {
                WayKind::Person => to.is_somebodys(),
                WayKind::Mcp => to.mcp().is_some(),
            };
            if has {
                let why = format!("{} has one already. Take that off first", to.account.name);
                return Err(Error::refused(why));
            }
        }
        let none = || {
            let why = format!("{} has no such way in", from.account.name);
            Error::refused(why)
        };
        match ask.way {
            WayKind::Person => {
                if !from.is_somebodys() {
                    return Err(none());
                }
                self.keeps_an_admin(&*self.top()?, |other| *other != from.id)?;
                self.move_person(&alone, me, &from, to.as_deref(), by)?;
            }
            WayKind::Mcp => {
                let one = from.mcp().ok_or_else(none)?.clone();
                self.move_mcp(&alone, me, &from, to.as_deref(), one, by)?;
            }
        }
        self.live.people_changed();
        Ok(self.user(&*self.person(from.id.as_str())?))
    }

    /// Whoever signed in to one signs in to the other from now on. Every browser and
    /// app that was signed in to the first is out, also where they are right now.
    fn move_person(
        &self,
        alone: &Alone<'_>,
        me: &Me,
        from: &Person,
        to: Option<&Person>,
        by: &By,
    ) -> Result<()> {
        let quiet = self.nobody();
        let way = from.account.way_in.clone();
        // Off the first one first. If this ends in between, an invitation brings
        // them back, and nothing opens two.
        self.change_account_alone(alone, &from.id, by, |account| {
            account.signs_in(WayIn::default(), by.at);
            account.invited = None;
            account.secrets.clear();
            cut_off(account, &[ConnectionKind::Browser, ConnectionKind::Device]);
            Ok(())
        })?;
        // Being Admin of somebody's folder is not being them. Now that nobody signs in
        // here, it would be, so they keep what is in the folder and no more.
        let (place, entry) = self.place(&from.id)?;
        let admins = place
            .shares
            .iter()
            .filter(|(_, share)| share.level == Level::Admin);
        let less = |(user, share): (&NodeId, &Share)| Edit {
            node: from.id.to_string(),
            by: quiet.clone(),
            base: entry.rev,
            to: To::Share {
                user: user.to_string(),
                share: Some(stored::share(Share {
                    level: Level::Write,
                    ..*share
                })),
            },
            said: vec![],
            tell: vec![],
        };
        let edits: Vec<Edit> = admins.map(less).collect();
        if !edits.is_empty() {
            self.edit_all(edits)?;
        }
        let Some(to) = to else { return Ok(()) };
        if to.account.clone().signs_in(way.clone(), by.at) {
            self.end_made_by(alone, &to.id, &quiet)?;
        }
        self.arrive_at(alone, &to.id, &quiet, Some(me.id()))?;
        let done = self.change_account_alone(alone, &to.id, &quiet, |account| {
            account.invited = None;
            account.state = UserState::On;
            Ok(account.signs_in(way, by.at))
        });
        if done?.1 {
            self.forget_choices(&to.id)?;
        }
        // The one they leave is still theirs to look after, and they answer for what
        // is connected to it. It ends when they do not look after it any more.
        self.change_account_alone(alone, &from.id, &quiet, |account| {
            for one in &mut account.connections {
                if one.made_by == from.id {
                    one.made_by = to.id.clone();
                }
            }
            Ok(())
        })?;
        let (place, entry) = self.place(&from.id)?;
        let share = Some(stored::share(Share {
            level: Level::Admin,
            only_here: false,
            until: None,
        }));
        let user = to.id.to_string();
        self.edit(&place, &quiet, entry.rev, To::Share { user, share })?;
        Ok(())
    }

    /// The key that an AI has opens the other one from now on.
    fn move_mcp(
        &self,
        alone: &Alone<'_>,
        me: &Me,
        from: &Person,
        to: Option<&Person>,
        one: Conn,
        by: &By,
    ) -> Result<()> {
        self.change_account_alone(alone, &from.id, by, |account| {
            let mut all = account.connections.iter_mut();
            if let Some(left) = all.find(|other| other.id == one.id) {
                left.on = false;
                // Its name stays for history. The key belongs to the other one, or to
                // nobody, so this one never comes back.
                left.key = String::new();
            }
            Ok(())
        })?;
        let Some(to) = to else { return Ok(()) };
        let id = format!("c{}", ids::record(by.at)?);
        let made_by = me.id().clone();
        self.change_account_alone(alone, &to.id, &self.nobody(), |account| {
            account.connections.push(Conn { id, made_by, ..one });
            if account.state == UserState::New {
                account.state = UserState::On;
            }
            Ok(())
        })?;
        Ok(())
    }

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

    /// An error if a passkey in here opens somebody else's avatar.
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
                let why = "this passkey opens another avatar. Each needs one of its own";
                Err(Error::refused(why))
            }
        }
    }

    fn change_way_in(&self, user: &NodeId, change: ChangeWayIn) -> Result<()> {
        let (alone, by) = (self.alone(), self.nobody());
        let person = self.person(user.as_str())?;
        let before = &person.account.way_in;
        let mut way = before.clone();
        change(&mut way)?;
        has_an_id(&mut way)?;
        self.opens_one_account(user, &way)?;
        if before.opens() && !way.opens() {
            self.keeps_an_admin(&*self.top()?, |other| other != user)?;
        }
        let set = |account: &mut Account| {
            account.signs_in(way, by.at);
            Ok(())
        };
        self.change_account_alone(&alone, user, &by, set).map(drop)
    }
}

/// A person is found again by this, so nobody signs in without one.
fn has_an_id(way: &mut WayIn) -> Result<()> {
    if way.opens() && way.id.is_empty() {
        way.id = ids::way_in()?;
    }
    Ok(())
}

fn works(one: &Conn, now: Time) -> bool {
    // An AI had limits once. One from then may do more now than somebody chose for
    // it, so it has to be connected again.
    let old = one.kind == ConnectionKind::Mcp && one.limits != Limits::NONE;
    one.on && !old && one.until.is_none_or(|end| now < end)
}

/// Somebody who is not there any more.
fn gone(id: &NodeId) -> UserName {
    UserName {
        id: id.clone(),
        name: "Someone who left".into(),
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
            let mut way = match person.is_somebodys() {
                true if person.account.state != UserState::New => person.account.way_in.clone(),
                // Whoever comes now is not whoever was here before.
                _ => WayIn::default(),
            };
            change(&mut way)?;
            has_an_id(&mut way)?;
            tree.opens_one_account(&person.id, &way)?;
            let by = tree.nobody();
            if person.account.clone().signs_in(way.clone(), by.at) {
                tree.end_made_by(&alone, &person.id, &by)?;
            }
            if !person.is_somebodys() {
                tree.arrive_at(&alone, &person.id, &by, None)?;
            }
            let done = tree.change_account_alone(&alone, &person.id, &by, |account| {
                account.invited = None;
                account.state = UserState::On;
                Ok(account.signs_in(way, by.at))
            });
            let (person, other) = done?;
            if other {
                tree.forget_choices(&person.id)?;
            }
            tree.live.people_changed();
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

/// The operations about avatars.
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

    pub fn users(&self, ask: op::Avatars) -> Page<User> {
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

    pub fn add_avatar(&self, me: &Me, new: op::AddAvatar, by: &By) -> Result<User> {
        me.may_change_own()?;
        if me.is_small() {
            let needs = Level::Admin;
            return Err(Error::NoAccess { needs });
        }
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
            state: UserState::New,
            never_came: false,
            left: None,
            picture: None,
            email: None,
            zone: None,
            zone_chosen: false,
            invited: None,
            invited_by: None,
            maker: Some(me.id().clone()),
            connections: vec![],
            way_in: WayIn::default(),
            came: by.at,
            before: None,
            secrets: BTreeMap::new(),
        };
        let person = self.make_user(&handle, account, Some(me.id()), by)?;
        self.live.people_changed();
        Ok(self.user(&person))
    }

    /// Makes the folder and the avatar. `admin` gets Admin on it, and so looks after
    /// it until a person signs in to it.
    pub fn make_user(
        &self,
        handle: &str,
        account: Account,
        admin: Option<&NodeId>,
        by: &By,
    ) -> Result<Arc<Person>> {
        let users = stored::id(USERS)?;
        let kind = self.kinds.user.clone();
        let bag = Bag {
            user: Some(account),
            ..Bag::default()
        };
        let account = nbk_store::Account { disabled: None };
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

    pub fn set_avatar(&self, me: &Me, ask: op::SetAvatar, by: &By) -> Result<User> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Look)?;
        // Whoever manages avatars may correct a name.
        let full = self.rights(me, &person.id)? == Rights::Full;
        if !full && !self.manages_users(me)? {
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
        self.as_themselves(me)?;
        if person.account.state == UserState::Off {
            let why = format!("{} is turned off", person.account.name);
            return Err(Error::refused(why));
        }
        // Whoever has the link can come in as them, and has all they have. So
        // managing avatars is only enough as long as that is nothing more than
        // what whoever manages them could give away anyway.
        if person.is_somebodys() || !self.gives_all(me, &person.id)? {
            self.needs_top(me)?;
        }
        me.is_really_them()?;
        let made_by = me.found_by().map(|through| (me.id().clone(), through));
        let made = self.invitation(&person.id, ask.days.unwrap_or(7), by, made_by)?;
        if person.is_somebodys() && person.id != *me.id() {
            // Whoever has the link is them, so they get to know, as when somebody acts
            // as them.
            let text = "made a link that signs somebody in as you";
            let tell = self.core_tells(NoticeKind::Impersonated, &person.id, text, Value::Null)?;
            let by = By {
                user: Some(me.id().to_string()),
                ..self.nobody()
            };
            self.tell_now(&person.id, &by, vec![tell])?;
        }
        Ok(made)
    }

    /// Whether somebody is Admin wherever an avatar was given something, and of what is
    /// in its folder, if there is anything.
    fn gives_all(&self, me: &Me, user: &NodeId) -> Result<bool> {
        let inside = self.storage.all_children(user.as_str(), None, 1);
        if !inside.map_err(|e| self.wrong(e))?.is_empty()
            && me.level(&self.place(user)?.0) < Some(Level::Admin)
        {
            return Ok(false);
        }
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
    /// `made_by` is who, and how they are found again. Nobody, if whoever runs the
    /// server did.
    pub fn invitation(
        &self,
        user: &NodeId,
        days: u32,
        by: &By,
        made_by: Option<(NodeId, String)>,
    ) -> Result<Invitation> {
        let days = i64::from(days.clamp(1, 90));
        let until = by.at + days * 24 * 60 * 60 * 1000;
        let code = ids::code()?;
        let (person, ()) = self.change_account(user, by, |account| {
            self.only_once(user, by)?;
            account.invited = Some((ids::hash_code(&code), until));
            account.invited_by = made_by;
            Ok(())
        })?;
        let user = person.user();
        Ok(Invitation { user, code, until })
    }

    pub fn turn_avatar(&self, ask: op::TurnAvatar, by: &By) -> Result<User> {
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
        // What was taken off for good is only kept for its name in history.
        let all = person.account.connections.iter();
        let all = all.filter(|one| !one.key.is_empty());
        Ok(all.map(|one| self.connection(&person, one)).collect())
    }

    /// Acting as somebody ends when one's own rights do. What was connected
    /// meanwhile would stay.
    fn as_themselves(&self, me: &Me) -> Result<()> {
        match me.really {
            None => Ok(()),
            Some(_) => {
                let why = "you are acting as somebody else. Only they can change what lets \
                           somebody in to their avatar";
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

    /// What everything that connects to an avatar has to go through. Whatever
    /// it is, the same rules hold.
    #[allow(clippy::too_many_arguments, reason = "each is what somebody asked for")]
    fn may_connect(
        &self,
        me: &Me,
        user: Option<&str>,
        name: &str,
        kind: ConnectionKind,
        level: Option<Level>,
        only: Option<Vec<Target>>,
        until: Option<Time>,
    ) -> Result<(NodeId, Admit)> {
        if kind == ConnectionKind::Link {
            return Err(Error::bad_input("kind", "cannot be a link. Use make_link"));
        }
        let person = self.account_of(me, user, Rights::Full)?;
        self.as_themselves(me)?;
        me.is_really_them()?;
        let level = level.unwrap_or(Level::Admin);
        if kind == ConnectionKind::Mcp && (level < Level::Admin || only.is_some()) {
            let why = "is only for a key. What comes over MCP can do what the avatar can. For \
                       less, make another avatar";
            let field = if only.is_some() { "only" } else { "level" };
            return Err(Error::bad_input(field, why));
        }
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
        let (kind, level) = (ConnectionKind::Key, ask.level.or(Some(Level::Write)));
        let (user, new) = self.may_connect(me, user, name, kind, level, ask.only, ask.until)?;
        let _one = hold(&self.people.ssh);
        self.is_free(&key.print, None)?;
        self.connect_with(&user, by, me.id(), new, key.print)
    }

    /// An SSH key says who somebody is, so it can only work on one avatar, and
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
        // Cutting something off never waits. Letting it back in, or giving it more, is
        // like making it: a key that was cut off could come back through another one.
        if ask.on == Some(true) || ask.level.is_some() || ask.only.is_some() {
            me.is_really_them()?;
        }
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
            let mcp = |one: &&Conn| one.kind == ConnectionKind::Mcp && one.on;
            let another = account
                .connections
                .iter()
                .find(mcp)
                .map(|one| one.id.clone());
            let another = another.is_some_and(|id| id != ask.id);
            let mut all = account.connections.iter_mut();
            let one = all.find(|c| c.id == ask.id).ok_or_else(missing)?;
            if one.kind == ConnectionKind::Link && (ask.level.is_some() || only.is_some()) {
                let why = "a link shows one thing and nothing else. Make another one";
                return Err(Error::refused(why));
            }
            let is_mcp = one.kind == ConnectionKind::Mcp;
            if is_mcp && (ask.level.is_some() || only.is_some()) {
                let why = "is only for a key. What comes over MCP can do what the avatar can";
                return Err(Error::bad_input("level", why));
            }
            // There is one at a time, and one that went elsewhere does not come back.
            if ask.on == Some(true) && (one.key.is_empty() || (is_mcp && another)) {
                let why = "something else is connected over MCP, or this was taken off for good";
                return Err(Error::refused(why));
            }
            // Whoever lets it back in answers for it from now on.
            if ask.on == Some(true) && !one.on {
                one.made_by = me.id().clone();
            }
            one.name = name.unwrap_or_else(|| one.name.clone());
            one.limits.level = ask.level.unwrap_or(one.limits.level);
            one.limits.only = only.unwrap_or_else(|| one.limits.only.clone());
            one.on = ask.on.unwrap_or(one.on);
            Ok(one.clone())
        })?;
        Ok(self.connection(&person, &one))
    }

    /// The folders somebody chose for a key. The top is everything.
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
        "avatar".into()
    }
}
