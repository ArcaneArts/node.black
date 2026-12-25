//! Accounts, what is connected to them, and who is calling.

use crate::bag::{Account, Bag, Conn};
use crate::past::words;
use crate::place::Place;
use crate::tree::Alone;
use crate::{Inner, TOP, Tree, USERS, hold, ids, stored};
use nbk_core::*;
use nbk_driver::{Value, async_trait};
use nbk_store::{By, Edit, To};
use std::collections::{BTreeMap, HashMap, HashSet};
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
    pub really: Option<NodeId>,
    /// Whether an AI is doing this.
    pub ai: bool,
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
            },
            ai: person.account.avatar,
            person,
            connection: None,
            late: false,
            really: None,
            now,
            hidden: OnceLock::new(),
        }
    }

    pub fn id(&self) -> &NodeId {
        &self.person.id
    }

    /// What they may do somewhere, with the limits of their connection.
    pub fn level(&self, place: &Place) -> Option<Level> {
        let level = place.reach(self.id()).here.level(self.now);
        let Some(connection) = &self.connection else {
            return level;
        };
        let on_a_person = self.ai && !self.person.account.avatar;
        let way = place.up().map(|p| &p.id);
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
        connection.is_some_and(|c| c.limits.level < Level::Write)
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
        By {
            user: Some(self.id().to_string()),
            through: through.map(|c| c.id.clone()),
            really: self.really.as_ref().map(NodeId::to_string),
            at: self.now,
            request: request.map(|id| self.request(id)),
        }
    }

    /// A request of theirs, the way storage knows it. Somebody else's may have
    /// the same ID, and must not get the answer to this one. Neither may an AI
    /// that sees less than whoever it works for.
    pub fn request(&self, id: &str) -> String {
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
        self.set_bag(&place, by, entry.rev, &bag)?;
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
        let saved = self.storage.edit_all(edits);
        self.places.forget();
        let saved = saved.map_err(|e| self.wrong(e))?;
        self.tell();
        Ok(saved)
    }

    /// Looks a caller up. This happens at every call, so it ends the moment
    /// somebody is turned off or cut off.
    pub fn me(&self, caller: &Caller) -> Result<Me> {
        self.whoever(caller, false)
    }

    /// The same for something they did a moment ago, when their connection still
    /// worked.
    pub fn me_late(&self, caller: &Caller) -> Result<Me> {
        self.whoever(caller, true)
    }

    /// Looks them up again after something slow.
    pub fn me_again(&self, me: &Me) -> Result<Me> {
        self.whoever(&me.caller, me.late)
    }

    fn whoever(&self, caller: &Caller, late: bool) -> Result<Me> {
        let connection = caller.connection.as_deref();
        let Some(really) = &caller.really else {
            let mut me = self.as_known(&caller.user, connection, late)?;
            me.caller.zone = caller.zone.clone();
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
        self.as_known(user, connection, false)
    }

    fn as_known(&self, user: &NodeId, connection: Option<&str>, late: bool) -> Result<Me> {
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
            },
            ai: person.account.avatar || connection.as_ref().is_some_and(is_ai),
            person,
            connection,
            late,
            really: None,
            now,
            hidden: OnceLock::new(),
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
        let key = ids::key("nbk")?;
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
        let one = Conn {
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
        // A runner is no app that somebody uses.
        let through = by.through.as_deref();
        let through = through.filter(|_| crate::runs::runner_of(by).is_none());
        let through = through.map(|id| {
            let of = user.as_ref().and_then(|u| {
                let left = || everybody.left.get(&u.id);
                everybody.all.get(&u.id).or_else(left)
            });
            let one = of.and_then(|p| p.connection(id));
            Through {
                id: id.to_owned(),
                name: one.map_or_else(|| id.to_owned(), |c| c.name.clone()),
            }
        });
        Who {
            user,
            through,
            really,
            name: None,
        }
    }

    /// By the system itself, for what no caller asked for.
    pub fn nobody(&self) -> By {
        By {
            at: (self.clock)(),
            ..By::default()
        }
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

    fn invited(&self, code: &str) -> Result<Arc<Person>> {
        let (hash, now) = (ids::hash(code), (self.clock)());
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

    async fn account(&self, handle: &str) -> Result<User> {
        Ok(self.0.person(handle)?.user())
    }

    async fn invited(&self, code: &str) -> Result<User> {
        Ok(self.0.invited(code)?.user())
    }

    async fn accept(&self, code: &str) -> Result<User> {
        let code = code.to_owned();
        self.wait(move |tree, _| {
            let id = tree.invited(&code)?.id.clone();
            let by = tree.nobody();
            let (person, ()) = tree.change_account(&id, &by, |account| {
                // Looked at again, because two may use it at the same moment.
                let hash = ids::hash(&code);
                let invited = account.invited.take();
                // Or they may have been turned off a moment ago.
                let off = account.state == UserState::Off;
                if off || invited.is_none_or(|(code, _)| code != hash) {
                    return Err(Error::SignedOut);
                }
                account.state = UserState::On;
                Ok(())
            })?;
            Ok(person.user())
        })
        .await
    }

    async fn admit(&self, user: &UserId, new: Admit) -> Result<(Connection, String)> {
        let user = user.clone();
        self.wait(move |tree, _| tree.connect(&user, &tree.nobody(), &user, new))
            .await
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
            user: me.person.user(),
            through: connection.map(|one| self.connection(&me.person, one)),
            really: really.map(|p| p.name()),
            top: top.crumb(),
            level,
            users: stored::id(USERS)?.into(),
            unseen: self.unseen(me)?,
            zone: me.person.zone(),
            zone_chosen: me.person.account.zone_chosen,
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
            .map(|p| (format!("{} {}", name_key(&p.handle), p.id), p.user()))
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
            secrets: BTreeMap::new(),
        };
        let admin = new.avatar.then(|| me.id().clone());
        Ok(self.make_user(&handle, account, admin.as_ref(), by)?.user())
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
        let id = self.make_plain(&users, handle, &kind, also, by)?;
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
            // Kept by the account and not by its folder.
            self.uploads.find(me.id(), picture)?;
            return Err(Error::unsupported("pictures of users, for now"));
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
        Ok(self.meet_again(&person.id)?.user())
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
        let code = ids::key("in")?;
        let (person, ()) = self.change_account(user, by, |account| {
            self.only_once(user, by)?;
            account.invited = Some((ids::hash(&code), until));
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
        Ok(person.user())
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
        let person = self.account_of(me, user, Rights::Full)?;
        self.as_themselves(me)?;
        // A key that ends leaves nothing behind that goes on. Signing in again
        // does not count as an end.
        let ends = me.connection.as_ref();
        let ends = ends.filter(|c| c.kind != ConnectionKind::Browser);
        let ends = ends.and_then(|c| c.until);
        let new = Admit {
            name: said_name(name)?,
            kind,
            limits: Limits {
                level,
                only: self.limits(me, only)?,
            },
            until: match (until, ends) {
                (Some(until), Some(end)) => Some(until.min(end)),
                (until, end) => until.or(end),
            },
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
        let (user, new) =
            self.may_connect(me, user, name, ask.kind, ask.level, ask.only, ask.until)?;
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
fn said_name(name: &str) -> Result<String> {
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
