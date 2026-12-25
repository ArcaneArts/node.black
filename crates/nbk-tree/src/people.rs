//! Accounts, what is connected to them, and who is calling.

use crate::bag::{Account, Bag, Conn};
use crate::past::words;
use crate::place::Place;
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
            state: self.account.state,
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
        self.account.zone.clone().unwrap_or_else(|| "UTC".into())
    }

    fn connection(&self, id: &str) -> Option<&Conn> {
        self.account.connections.iter().find(|c| c.id == id)
    }
}

/// Everybody. Few enough to keep in memory, and asked at every call.
#[derive(Default)]
pub(crate) struct People {
    now: Mutex<Arc<Everybody>>,
    /// Held while an account is changed, so that two changes cannot both start
    /// from the same one.
    changing: Mutex<()>,
    /// When each connection was last used. Not worth a write each time.
    used: Mutex<HashMap<String, Time>>,
}

#[derive(Default)]
pub(crate) struct Everybody {
    pub all: BTreeMap<NodeId, Arc<Person>>,
    /// Who has a key, by its hash, and for which connection.
    keys: HashMap<String, (NodeId, String)>,
}

impl Everybody {
    fn of(all: BTreeMap<NodeId, Arc<Person>>) -> Self {
        let mut keys = HashMap::new();
        for person in all.values() {
            for one in &person.account.connections {
                keys.insert(one.key.clone(), (person.id.clone(), one.id.clone()));
            }
        }
        Self { all, keys }
    }

    /// Whether somebody turned this connection off, or its whole account. One that
    /// ended by itself was not.
    fn cut_off(&self, caller: &Caller) -> bool {
        self.all.get(&caller.user).is_none_or(|person| {
            let mut own = person.account.connections.iter();
            let own = own.find(|one| Some(&one.id) == caller.connection.as_ref());
            person.account.state == UserState::Off || own.is_none_or(|one| !one.on)
        })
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
            },
            ai: person.account.avatar,
            person,
            connection: None,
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

    /// How storage writes them down.
    pub fn by(&self, request: Option<&str>) -> By {
        let named = |c: &&Conn| matches!(c.kind, ConnectionKind::Ai | ConnectionKind::Key);
        let through = self.connection.as_ref().filter(named);
        By {
            user: Some(self.id().to_string()),
            through: through.map(|c| c.id.clone()),
            really: self.really.as_ref().map(NodeId::to_string),
            at: self.now,
            // Somebody else's request may have the same ID, and must not get
            // the answer to this one.
            request: request.map(|id| format!("{}/{id}", self.id())),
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

    /// Changes an account.
    pub fn change_account<T>(
        &self,
        id: &NodeId,
        by: &By,
        change: impl FnOnce(&mut Account) -> Result<T>,
    ) -> Result<(Arc<Person>, T)> {
        let _changing = hold(&self.people.changing);
        let (place, entry) = self.place(id)?;
        let mut bag = place.bag.clone();
        let account = bag.user.as_mut();
        let done = change(account.ok_or_else(|| Error::not_found("that user"))?)?;
        self.set_bag(&place, by, entry.rev, &bag)?;
        Ok((self.meet_again(id)?, done))
    }

    /// Replaces what the core keeps about a node.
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
        let connection = caller.connection.as_deref();
        let Some(really) = &caller.really else {
            return self.myself(&caller.user, connection);
        };
        // Admin at the top means that their connection has no limits either.
        self.needs_top(&self.myself(really, connection)?)?;
        Ok(Me {
            caller: caller.clone(),
            really: Some(really.clone()),
            ..self.myself(&caller.user, None)?
        })
    }

    fn myself(&self, user: &NodeId, connection: Option<&str>) -> Result<Me> {
        let now = (self.clock)();
        let everybody = self.everybody();
        let person = everybody.all.get(user);
        let person = person.filter(|p| p.account.state == UserState::On);
        let person = person.ok_or(Error::SignedOut)?.clone();
        let connection = match connection {
            None => None,
            Some(id) => {
                let found = person.connection(id).filter(|c| works(c, now));
                Some(found.ok_or(Error::SignedOut)?.clone())
            }
        };
        let is_ai = |c: &Conn| c.kind == ConnectionKind::Ai;
        Ok(Me {
            caller: Caller {
                user: user.clone(),
                connection: connection.as_ref().map(|c| c.id.clone()),
                really: None,
            },
            ai: person.account.avatar || connection.as_ref().is_some_and(is_ai),
            person,
            connection,
            really: None,
            now,
            hidden: OnceLock::new(),
        })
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
        // An AI on a person's account never has Admin there, and an avatar has
        // Write on its own folder. So neither can connect another one.
        if me.level(&place) >= Some(Level::Admin) {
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
        let made_by = everybody.all.get(&one.made_by);
        Connection {
            id: one.id.clone(),
            user: person.name(),
            name: one.name.clone(),
            kind: one.kind,
            limits: one.limits.clone(),
            made_by: made_by.map_or_else(|| gone(&one.made_by), |p| p.name()),
            made: one.made,
            used: hold(&self.people.used).get(&one.id).copied(),
            until: one.until,
            on: one.on,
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
        let one = Conn {
            id: format!("c{}", ids::record(by.at)?),
            name: new.name,
            kind: new.kind,
            limits: new.limits,
            key: ids::hash(&key),
            made_by: made_by.clone(),
            made: by.at,
            until: new.until,
            on: true,
        };
        let add = one.clone();
        let (person, ()) = self.change_account(user, by, |account| {
            account.connections.push(add);
            Ok(())
        })?;
        Ok((self.connection(&person, &one), key))
    }

    /// Who did something, with the names people have now.
    pub fn who(&self, by: &By) -> Who {
        let everybody = self.everybody();
        let name = |id: &str| {
            let id: NodeId = id.parse().ok()?;
            Some(
                everybody
                    .all
                    .get(&id)
                    .map_or_else(|| gone(&id), |p| p.name()),
            )
        };
        let user = by.user.as_deref().and_then(name);
        let really = by.really.as_deref().and_then(name);
        // A runner is no app that somebody uses.
        let through = by.through.as_deref();
        let through = through.filter(|_| crate::runs::runner_of(by).is_none());
        let through = through.map(|id| {
            let of = user.as_ref().and_then(|u| everybody.all.get(&u.id));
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
        }
    }

    /// By the system itself, for what no caller asked for.
    pub fn nobody(&self) -> By {
        By {
            at: (self.clock)(),
            ..By::default()
        }
    }

    fn enter(&self, key: &str, act_as: Option<&str>) -> Result<Caller> {
        let everybody = self.everybody();
        let found = everybody.keys.get(&ids::hash(key));
        let (user, connection) = found.ok_or(Error::SignedOut)?.clone();
        let mut caller = Caller {
            user,
            connection: Some(connection.clone()),
            really: None,
        };
        let me = match self.me(&caller) {
            // They have a real key, so they may know that it is no accident.
            Err(Error::SignedOut) if everybody.cut_off(&caller) => return Err(Error::CutOff),
            me => me?,
        };
        hold(&self.people.used).insert(connection, me.now);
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
            invited.is_some_and(|(code, until)| *code == hash && now < *until)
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
        self.wait(move |tree, _| tree.enter(&key, act_as.as_deref()))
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
                if invited.is_none_or(|(code, _)| code != hash) {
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
            unseen: {
                let unseen = self.storage.count_unseen(me.id().as_str());
                unseen.map_err(|e| self.wrong(e))?
            },
        })
    }

    pub fn users(&self, ask: op::Users) -> Page<User> {
        let everybody = self.everybody();
        let text = ask.text.map(|text| text.to_lowercase()).unwrap_or_default();
        let has = |text: &str, name: &str| name.to_lowercase().contains(text);
        let found = everybody.all.values();
        let found = found.filter(|p| has(&text, &p.account.name) || has(&text, &p.handle));
        let mut found: Vec<_> = found.map(|p| (name_key(&p.handle), p.user())).collect();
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
            picture: None,
            email: None,
            zone: None,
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
        let id = self.make_plain(&users, handle, &kind, also, by)?;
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
            let (place, entry) = self.place(&person.id)?;
            if *handle != entry.name {
                let to = To::Place {
                    parent: USERS.into(),
                    name: handle.clone(),
                };
                self.edit(&place, by, entry.rev, to)?;
                self.meet_again(&person.id)?;
            }
        }
        let Some(name) = ask.name else {
            return Ok(self.person(person.id.as_str())?.user());
        };
        let name = said_name(&name)?;
        let (person, ()) = self.change_account(&person.id, by, |account| {
            account.name = name;
            Ok(())
        })?;
        Ok(person.user())
    }

    pub fn invite(&self, me: &Me, ask: op::Invite, by: &By) -> Result<Invitation> {
        let person = self.person(&ask.user)?;
        if person.account.avatar {
            let why = "an avatar is not a person. Connect an AI to it instead";
            return Err(Error::refused(why));
        }
        if person.account.state != UserState::New {
            self.needs_top(me)?;
        }
        self.invitation(&person.id, ask.days.unwrap_or(7), by)
    }

    /// Makes a code that lets somebody in. An earlier one stops working.
    pub fn invitation(&self, user: &NodeId, days: u32, by: &By) -> Result<Invitation> {
        let days = i64::from(days.clamp(1, 90));
        let until = by.at + days * 24 * 60 * 60 * 1000;
        let code = ids::key("in")?;
        let (person, ()) = self.change_account(user, by, |account| {
            account.invited = Some((ids::hash(&code), until));
            Ok(())
        })?;
        let user = person.user();
        Ok(Invitation { user, code, until })
    }

    pub fn turn_user(&self, ask: op::TurnUser, by: &By) -> Result<User> {
        let person = self.person(&ask.user)?;
        let _alone = self.alone();
        if !ask.on {
            self.keeps_an_admin(&*self.top()?, |user| *user != person.id)?;
        }
        let (person, ()) = self.change_account(&person.id, by, |account| {
            account.state = match (ask.on, account.state) {
                (false, _) => UserState::Off,
                // They were turned off before they ever came.
                (true, UserState::Off) if !account.avatar && account.secrets.is_empty() => {
                    UserState::New
                }
                (true, UserState::Off) => UserState::On,
                (true, state) => state,
            };
            Ok(())
        })?;
        Ok(person.user())
    }

    pub fn connections(&self, me: &Me, ask: op::Connections) -> Result<Vec<Connection>> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Look)?;
        let all = person.account.connections.iter();
        Ok(all.map(|one| self.connection(&person, one)).collect())
    }

    pub fn add_connection(&self, me: &Me, ask: op::Connect, by: &By) -> Result<Connected> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Full)?;
        let new = Admit {
            name: said_name(&ask.name)?,
            kind: ask.kind,
            limits: Limits {
                level: ask.level,
                only: self.limits(me, ask.only)?,
            },
            until: ask.until,
        };
        let (connection, key) = self.connect(&person.id, by, me.id(), new)?;
        Ok(Connected { connection, key })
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
        let name = ask.name.as_deref().map(said_name).transpose()?;
        let only = match ask.only {
            None => None,
            only => Some(self.limits(me, only)?),
        };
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
            let found = self.find(me, target, false)?;
            if found.place.id.as_str() == TOP {
                return Ok(None);
            }
            if found.level.is_none() {
                let needs = Level::Read;
                return Err(Error::NoAccess { needs });
            }
            out.insert(found.place.id.clone());
        }
        Ok(Some(out))
    }
}

/// A name for people, not for a folder.
fn said_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        return Err(Error::bad_input("name", "must have 1 to 200 characters"));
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
