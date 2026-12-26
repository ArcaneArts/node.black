//! Telling whoever watches, as it happens.
//!
//! Everybody hears about everything, and each watcher works out what of it its
//! caller may know, at that moment and not when it started to watch.

use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, TOP, Tree, hold};
use nbk_core::*;
use nbk_driver::{Fields, Value, async_trait};
use nbk_store::Changed;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast::{self, error::RecvError};

/// How much a watcher may be behind before it has to ask for everything again.
const BEHIND: usize = 4096;
/// How long somebody counts as here without saying so again.
const STAYS: Time = 90 * 1000;
/// The most a message that nobody keeps may say, in bytes.
const LONGEST: usize = 64 * 1024;

pub(crate) struct Live {
    bells: broadcast::Sender<Bell>,
    /// The last change that everybody heard of.
    last: Mutex<i64>,
    here: Mutex<HashMap<NodeId, Vec<Guest>>>,
    /// Who is watching right now, and how often.
    online: Mutex<HashMap<NodeId, usize>>,
}

/// Rings when something changed.
pub(crate) struct Changes(broadcast::Receiver<Bell>);

impl Changes {
    /// Waits for the next change, or for more than it could remember.
    pub async fn next(&mut self) {
        loop {
            match self.0.recv().await {
                Ok(Bell::Changed(_)) | Err(RecvError::Lagged(_)) => return,
                Ok(_) => {}
                // The tree is gone, and whoever waits finds that out.
                Err(RecvError::Closed) => return,
            }
        }
    }
}

/// Something to look into.
#[derive(Clone)]
pub(crate) enum Bell {
    Changed(Arc<Changed>),
    /// An avatar or a connection is different now.
    Accounts,
    /// People have other names, pictures or statuses now.
    People,
    Here(NodeId, Vec<Present>),
    Live(Arc<Message>),
    /// A message for one connection of one person, and nobody else.
    Between(Arc<Message>, Caller),
    /// A call at a node, or that it is over.
    Call(NodeId, Arc<Option<CallNow>>),
    /// The program that stands for a node came or left, or is used by others now.
    Program(NodeId),
    /// Nobody gets through to a connected folder any more, or somebody does again.
    Away(NodeId),
    /// Something about a job of a node is different.
    Job(NodeId, String),
    /// These avatars were told something.
    Told(Arc<Vec<String>>),
    /// This user chose something for themselves.
    Chose(NodeId),
    /// An Admin chose something for everybody.
    Defaults,
}

pub(crate) struct Message {
    pub node: NodeId,
    pub who: Who,
    pub message: String,
    pub values: Fields,
}

/// Whether it is the same person through the same connection. Their time zone may
/// have changed on the way.
fn is_same(one: &Caller, other: &Caller) -> bool {
    one.user == other.user && one.connection == other.connection
}

impl Message {
    fn event(&self) -> Event {
        Event::Live {
            r#ref: self.node.clone().into(),
            who: Box::new(self.who.clone()),
            message: self.message.clone(),
            values: self.values.clone(),
        }
    }
}

/// Somebody who is looking at a node.
#[derive(Clone)]
struct Guest {
    present: Present,
    connection: Option<String>,
    /// When they last said so.
    seen: Time,
}

impl Live {
    pub fn new() -> Self {
        Self {
            bells: broadcast::channel(BEHIND).0,
            last: Mutex::default(),
            here: Mutex::default(),
            online: Mutex::default(),
        }
    }

    /// Rings for everybody. Nobody may be listening, and that is fine.
    pub fn ring(&self, bell: Bell) {
        let _ = self.bells.send(bell);
    }

    /// Rings for avatars who were told something.
    pub fn told(&self, users: Vec<String>) {
        if !users.is_empty() {
            let _ = self.bells.send(Bell::Told(Arc::new(users)));
        }
    }

    /// Whether somebody is using node.black right now.
    pub fn is_online(&self, user: &NodeId) -> bool {
        let here = |guests: &Vec<Guest>| guests.iter().any(|g| g.present.user.id == *user);
        hold(&self.online).contains_key(user) || hold(&self.here).values().any(here)
    }

    /// Hears about everything from here on.
    pub fn listen(&self) -> Changes {
        Changes(self.bells.subscribe())
    }

    /// The number of the last change that everybody heard of.
    pub fn last(&self) -> i64 {
        *hold(&self.last)
    }

    pub fn people_changed(&self) {
        let _ = self.bells.send(Bell::People);
    }

    pub fn accounts_changed(&self) {
        // Nobody may be listening, and that is fine.
        let _ = self.bells.send(Bell::Accounts);
    }
}

impl Inner {
    /// Finds the end of the list of changes, so that only later ones are told.
    pub fn start_listening(&self) -> Result<()> {
        let is_after = |number: i64| -> Result<bool> {
            let more = self.storage.changes(number, 1);
            Ok(!more.map_err(|e| self.wrong(e))?.is_empty())
        };
        let (mut low, mut high) = (0, 1);
        while is_after(high)? {
            (low, high) = (high, high.saturating_mul(2));
        }
        // The last one is above `low` and not above `high`.
        while low < high {
            let middle = low + (high - low) / 2;
            if is_after(middle)? {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        *hold(&self.live.last) = high;
        Ok(())
    }

    /// Tells everybody what is new in the list of changes. Called after every
    /// change, by whoever made it.
    pub fn tell(&self) {
        let mut last = hold(&self.live.last);
        loop {
            let page = match self.storage.changes(*last, 500) {
                Ok(page) if page.is_empty() => return,
                Ok(page) => page,
                Err(e) => {
                    // The next change tells about these as well.
                    return (self.trouble)(&format!("nobody hears what is new: {e}"));
                }
            };
            for changed in page {
                *last = changed.number;
                self.after_change(&changed);
                // Also for those who cannot open the top, and after an undo.
                if changed.node == TOP && changed.what == "settings" {
                    self.live.ring(Bell::Defaults);
                }
                self.after_change_elsewhere(&changed);
                let _ = self.live.bells.send(Bell::Changed(Arc::new(changed)));
            }
        }
    }

    /// What somebody hears about one change, as it happens.
    pub fn about(&self, me: &Me, on: &[NodeId], changed: &Changed) -> Result<Vec<Event>> {
        self.hears(me, on, changed, false)
    }

    /// The same for something that happened while they were away. They may have
    /// been let in after it. So what is not there for them now comes without its
    /// name.
    pub fn about_late(&self, me: &Me, on: &[NodeId], changed: &Changed) -> Result<Vec<Event>> {
        self.hears(me, on, changed, true)
    }

    fn hears(&self, me: &Me, on: &[NodeId], changed: &Changed, late: bool) -> Result<Vec<Event>> {
        // How far somebody else has read is nobody's business.
        if !self.concerns(me, changed) {
            return Ok(vec![]);
        }
        let id = crate::stored::id(&changed.node)?;
        let was = |field: &str| changed.was.get(field).and_then(Value::as_str);
        // Where it was, if it was moved or removed.
        let from = match was("parent").map(str::parse::<NodeId>) {
            Some(Ok(from)) => self.place(&from).ok().map(|(place, _)| place),
            _ => None,
        };
        let watched = |place: &Place| on.is_empty() || on.iter().any(|node| place.is_in(node));
        let from = from.filter(|from| watched(from) && me.sees(from));
        let name = |name: &str| match late {
            true => String::new(),
            false => name.to_owned(),
        };
        let old_name = || name(was("name").unwrap_or_default());
        let what = what(&changed.what);
        let mut out = Vec::new();
        let (place, entry) = match self.place(&id) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => {
                // Only something in the trash is removed. So it was gone before
                // for everybody but the Admins, who heard it when it went there.
                let hears = |from: &Arc<Place>| {
                    let inside = from.reach(me.id()).inside().level(me.now);
                    let runs = me.level(from).min(inside) == Some(Level::Admin);
                    late || what == What::Deleted && runs
                };
                if from.as_ref().is_some_and(hears) && (late || !self.let_in_since(me, changed)?) {
                    out.push(self.changed(changed, id.into(), old_name(), What::Deleted, None));
                }
                return Ok(out);
            }
            Err(e) => return Err(e),
        };
        let above = place.above.as_deref();
        let parent = above.filter(|above| me.sees(above));
        let parent = parent.map(|above| above.id.clone());
        // Where it was, for whoever has that folder on a screen. It may be empty now.
        let left = || match from
            .as_ref()
            .filter(|from| Some(&from.id) != parent.as_ref())
        {
            Some(from) if self.was_there(me, changed, &place, from)? => {
                Ok::<_, Error>(Some(from.id.clone()))
            }
            _ => Ok(None),
        };
        // What they cannot see now is only news for somebody who could see it then.
        let knew = || Ok::<_, Error>(late || !self.let_in_since(me, changed)?);
        if watched(&place) && me.sees(&place) {
            let from = left()?;
            let it = Box::new(self.event(changed, id.into(), entry.name, what));
            out.push(Event::Changed { it, parent, from });
        } else if watched(&place) && me.level(&place).is_some() {
            // It is in the trash, and that is the last they hear of it.
            let now = what == What::Trashed && changed.was["trashed"].is_null();
            let first = above.is_none_or(|above| above.in_trash().is_none());
            if now && place.trashed.is_some() && first && knew()? {
                out.push(self.changed(changed, id.into(), name(&entry.name), what, parent));
            }
        } else if watched(&place)
            && parent.is_some()
            && place.in_trash().is_none()
            && matches!(what, What::Made | What::Place)
        {
            // They see that it is there, and nothing else about it.
            let mut it = self.event(changed, id.into(), entry.name, what);
            it.who = Who {
                user: None,
                through: None,
                really: None,
                name: None,
            };
            it.rev = None;
            let (it, from) = (Box::new(it), left()?);
            out.push(Event::Changed { it, parent, from });
        } else if what == What::Place
            && let Some(from) = &from
        {
            // It went somewhere they cannot follow.
            if self.was_there(me, changed, &place, from)? && knew()? {
                let it = Box::new(self.event(changed, id.into(), old_name(), what));
                let (parent, from) = (None, Some(from.id.clone()));
                out.push(Event::Changed { it, parent, from });
            }
        }
        if self.may_open(me, changed, &place)? {
            out.push(Event::Access);
        }
        Ok(out)
    }

    /// Whether a change may have opened something to somebody that was closed, or
    /// the other way.
    fn may_open(&self, me: &Me, changed: &Changed, place: &Place) -> Result<bool> {
        let was = |field: &str| changed.was.get(field).and_then(Value::as_str);
        let near = || {
            // Something closed is only there for them in a folder that is not in the
            // trash.
            let above = place.above.as_ref();
            let above = above.filter(|above| above.in_trash().is_none());
            me.sees(place) || above.is_some_and(|above| me.sees(above))
        };
        let left = || {
            let from = was("parent").and_then(|from| from.parse().ok());
            let from = from.and_then(|from| self.place(&from).ok());
            match from.filter(|(from, _)| me.sees(from)) {
                Some((from, _)) => self.was_there(me, changed, place, &from),
                None => Ok(false),
            }
        };
        // What is in the trash is there only for whoever can put it back, and not for
        // everybody who can open the folder it is in.
        let there = || me.sees(place) || place.in_trash().is_none() && near();
        Ok(match &*changed.what {
            "place" => place.holds_nodes && (there() || left()?),
            "limited" => there(),
            // Something in it may have been given to them by itself.
            "trashed" => near() || self.has_within(me, place)?,
            // Something that is over already makes no difference.
            _ if was("user") == Some(me.id().as_str()) => {
                let until = &changed.was["share"]["until"];
                let ends = until.as_i64().is_none_or(|end| changed.by.at < end);
                me.sees(place) || !changed.was["share"].is_null() && ends
            }
            _ => false,
        })
    }

    /// Whether something was there for somebody in the folder that a change moved it
    /// out of, which they can open. What is in the trash is only there for whoever
    /// can put it back. That takes Write at the thing itself, and not in the folder:
    /// with "only this folder", the folders in it are closed to them.
    fn was_there(&self, me: &Me, changed: &Changed, place: &Place, from: &Place) -> Result<bool> {
        // Taking something out of the trash to another folder is two changes: where
        // it is, and then that it is out.
        let next = self.storage.change(changed.number + 1);
        let next = next.map_err(|e| self.wrong(e))?;
        let taken_out = next.is_some_and(|next| {
            next.node == changed.node && next.what == "trashed" && !next.was["trashed"].is_null()
        });
        let thrown = taken_out || place.trashed.is_some();
        Ok(!thrown || me.level_in(place, from) >= Some(Level::Write))
    }

    /// Whether something was opened to somebody after a change. Whoever watches
    /// may be a few changes behind, and what they can open now is all that is
    /// known. If it was, they hear that, and ask again anyway.
    fn let_in_since(&self, me: &Me, changed: &Changed) -> Result<bool> {
        let last = *hold(&self.live.last);
        let mut after = changed.number;
        while after < last {
            let page = self.storage.changes(after, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            if page.is_empty() {
                break;
            }
            for changed in page {
                after = changed.number;
                if !matches!(&*changed.what, "share" | "place" | "limited" | "trashed") {
                    continue;
                }
                let place = match self.place(&crate::stored::id(&changed.node)?) {
                    Ok((place, _)) => place,
                    Err(Error::NotFound { .. }) => continue,
                    Err(e) => return Err(e),
                };
                if self.may_open(me, &changed, &place)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Whether somebody was given something in a folder by itself, which went to
    /// the trash with it, or came out again.
    fn has_within(&self, me: &Me, folder: &Place) -> Result<bool> {
        let above = folder.above.as_deref();
        if above.is_some_and(|above| above.in_trash().is_some()) {
            return Ok(false);
        }
        let shared = self.storage.shared_with(me.id().as_str());
        for (node, _) in shared.map_err(|e| self.wrong(e))? {
            let (place, _) = self.place(&crate::stored::id(&node)?)?;
            let by_it = place.in_trash().is_none_or(|thrown| thrown.id == folder.id);
            if by_it && place.is_in(&folder.id) && me.level(&place).is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn changed(
        &self,
        changed: &Changed,
        at: Ref,
        name: String,
        what: What,
        parent: Option<NodeId>,
    ) -> Event {
        let it = Box::new(self.event(changed, at, name, what));
        Event::Changed {
            it,
            parent,
            from: None,
        }
    }

    fn event(&self, changed: &Changed, at: Ref, name: String, what: What) -> Happened {
        Happened {
            change: Some(changed.number),
            r#ref: at,
            name,
            who: self.who(&changed.by),
            at: changed.by.at,
            what,
            rev: Some(changed.after),
            said: vec![],
            can_undo: false,
        }
    }

    /// One change to a node somebody can open, for its history.
    pub fn happened(&self, me: &Me, changed: &Changed, name: String) -> Result<Happened> {
        let id = crate::stored::id(&changed.node)?;
        let level = me.level(&self.place(&id)?.0);
        let needs = match &*changed.what {
            "made" | "contents" | "inside" | "place" | "trashed" | "look" => Some(Level::Write),
            "share" | "limited" | "settings" => Some(Level::Admin),
            _ => None,
        };
        let mut it = self.event(changed, id.into(), name, what(&changed.what));
        it.can_undo = needs.is_some_and(|needs| level >= Some(needs))
            && changed.undo != nbk_driver::Undo::Never;
        if changed.what == "trashed" && !changed.was["trashed"].is_null() {
            it.what = What::Restored;
        }
        Ok(it)
    }

    /// What somebody hears when a bell rings.
    fn heard(
        &self,
        caller: &Caller,
        on: &[NodeId],
        bell: &Bell,
        noticed: &mut i64,
    ) -> Result<Vec<Event>> {
        let me = self.me(caller)?;
        // Only for nodes that were named, and that they can still open.
        let opens = |node: &NodeId| -> Result<bool> {
            Ok(on.contains(node) && me.sees(&self.place(node)?.0))
        };
        Ok(match bell {
            Bell::Changed(changed) => self.about(&me, on, changed)?,
            Bell::Accounts => vec![],
            Bell::People => vec![Event::People],
            Bell::Here(node, who) if opens(node)? => vec![Event::Here {
                r#ref: node.clone().into(),
                who: who.clone(),
            }],
            Bell::Live(it) if opens(&it.node)? => vec![it.event()],
            Bell::Between(it, to) if is_same(to, caller) && opens(&it.node)? => {
                vec![it.event()]
            }
            // Without naming it, or nobody could be called.
            Bell::Call(node, call) => match self.place(node) {
                Ok((place, _)) if me.sees(&place) => vec![Event::Call {
                    r#ref: node.clone().into(),
                    call: Option::clone(call),
                }],
                Ok(_) | Err(Error::NotFound { .. }) => vec![],
                Err(e) => return Err(e),
            },
            Bell::Program(node) => match self.place(node) {
                Ok((place, _)) if me.sees(&place) => vec![Event::Program {
                    r#ref: node.clone().into(),
                }],
                Ok(_) | Err(Error::NotFound { .. }) => vec![],
                Err(e) => return Err(e),
            },
            Bell::Away(node) => match self.place(node) {
                Ok((place, _)) if me.sees(&place) => vec![Event::Away {
                    r#ref: node.clone().into(),
                }],
                Ok(_) | Err(Error::NotFound { .. }) => vec![],
                Err(e) => return Err(e),
            },
            Bell::Job(node, id) => match self.place(node) {
                Ok((place, _)) if me.sees(&place) => vec![Event::Job {
                    r#ref: node.clone().into(),
                    id: id.clone(),
                }],
                Ok(_) | Err(Error::NotFound { .. }) => vec![],
                Err(e) => return Err(e),
            },
            Bell::Told(users) if users.iter().any(|user| user == me.id().as_str()) => {
                let (news, last) = self.news(&me, *noticed)?;
                *noticed = last;
                let event = |it| Event::Notice { it: Box::new(it) };
                news.into_iter().map(event).collect()
            }
            Bell::Chose(user) if user == me.id() && !me.is_small() => vec![Event::Choices],
            Bell::Defaults if !me.is_small() => vec![Event::Choices],
            Bell::Here(..)
            | Bell::Live(_)
            | Bell::Between(..)
            | Bell::Told(_)
            | Bell::Chose(_)
            | Bell::Defaults => vec![],
        })
    }

    /// Everybody who is at a node.
    fn guests(&self, node: &NodeId) -> Vec<Present> {
        let here = hold(&self.live.here);
        let guests = here.get(node).into_iter().flatten();
        guests.map(|guest| guest.present.clone()).collect()
    }

    /// Everything that somebody has open right now.
    pub fn open_now(&self) -> Vec<NodeId> {
        hold(&self.live.here).keys().cloned().collect()
    }

    fn ring_here(&self, node: &NodeId) -> Vec<Present> {
        let who = self.guests(node);
        let _ = self.live.bells.send(Bell::Here(node.clone(), who.clone()));
        who
    }

    pub fn here(&self, at: &Found) -> Vec<Present> {
        self.guests(&at.place.id)
    }

    pub fn arrive(&self, me: &Me, at: &Found, ask: op::Arrive) -> Result<Vec<Present>> {
        // It goes to everybody who watches, each time somebody comes or moves.
        let said = serde_json::to_string(&(&ask.screen, &ask.place));
        if said.is_ok_and(|text| text.len() > LONGEST) {
            return Err(Error::bad_input("place", "is too long to pass on"));
        }
        let node = &at.place.id;
        let who = self.who(&me.by(None));
        let connection = me.connection.as_ref().map(|c| c.id.clone());
        let mut here = hold(&self.live.here);
        let guests = here.entry(node.clone()).or_default();
        let known = guests.iter_mut().find(|guest| {
            guest.present.user.id == *me.id()
                && guest.connection == connection
                && guest.present.screen == ask.screen
        });
        let news = match known {
            Some(guest) => {
                guest.seen = me.now;
                let old = std::mem::replace(&mut guest.present.place, ask.place);
                old != guest.present.place
            }
            None => {
                guests.push(Guest {
                    present: Present {
                        user: me.person.name(),
                        through: who.through,
                        screen: ask.screen,
                        place: ask.place,
                        since: me.now,
                    },
                    connection,
                    seen: me.now,
                });
                true
            }
        };
        drop(here);
        // Whoever looks at something has seen what they were told about it. An AI
        // that looks has not shown it to them, and neither has somebody who acts as
        // them.
        if news && !me.beside_a_person() && !me.only_looks() && me.really.is_none() {
            let which = nbk_store::Which::Node(node.to_string());
            let _ = self.storage.see(me.id().as_str(), which, me.now);
        }
        Ok(match news {
            true => self.ring_here(node),
            false => self.guests(node),
        })
    }

    pub fn leave(&self, me: &Me, ask: &op::Leave) -> Done {
        // Whether they can still open it does not matter for leaving. If there is
        // nothing, they are told the same.
        let Ok(found) = self.find(me, &ask.r#ref, true) else {
            return Done {};
        };
        let node = found.place.id.clone();
        let connection = me.connection.as_ref().map(|c| c.id.clone());
        let stays = |guest: &Guest| {
            guest.present.user.id != *me.id()
                || guest.connection != connection
                || guest.present.screen != ask.screen
        };
        if self.sweep(&node, stays) {
            self.ring_here(&node);
        }
        Done {}
    }

    /// Removes guests. Returns whether there were any to remove.
    fn sweep(&self, node: &NodeId, stays: impl Fn(&Guest) -> bool) -> bool {
        let mut here = hold(&self.live.here);
        let Some(guests) = here.get_mut(node) else {
            return false;
        };
        let before = guests.len();
        guests.retain(stays);
        let fewer = guests.len() < before;
        if guests.is_empty() {
            here.remove(node);
        }
        fewer
    }

    /// Says goodbye for everybody who left without saying so.
    fn sweep_everywhere(&self) {
        let now = (self.clock)();
        let nodes: Vec<_> = hold(&self.live.here).keys().cloned().collect();
        for node in nodes {
            if self.sweep(&node, |guest| now - guest.seen < STAYS) {
                self.ring_here(&node);
            }
        }
    }

    pub fn signal(&self, me: &Me, at: &Found, ask: op::Signal) -> Result<Done> {
        at.whole()?;
        let kind = &self.drivers.get(&at.entry.kind)?.kind;
        let missing = || Error::not_found(format!("message {}", ask.message));
        let mut known = kind.live.iter();
        let def = known
            .find(|def| def.id == ask.message)
            .ok_or_else(missing)?;
        if at.level < Some(def.needs) {
            let needs = def.needs;
            return Err(Error::NoAccess { needs });
        }
        if serde_json::to_string(&ask.values).is_ok_and(|text| text.len() > LONGEST) {
            return Err(Error::bad_input(
                "values",
                "are too long for a passing message",
            ));
        }
        let message = Message {
            node: at.place.id.clone(),
            who: self.who(&me.by(None)),
            message: ask.message,
            values: ask.values,
        };
        let _ = self.live.bells.send(Bell::Live(Arc::new(message)));
        Ok(Done {})
    }
}

impl Tree {
    /// Small upkeep, once a second.
    pub(crate) async fn keep_tidy(&self, second: u64) {
        if !second.is_multiple_of(10) {
            return;
        }
        let done = self.wait(move |tree, _| {
            tree.sweep_everywhere();
            if second.is_multiple_of(60) {
                tree.storage.tidy().map_err(|e| tree.wrong(e))?;
            }
            if second.is_multiple_of(24 * 60 * 60) {
                tree.storage.clean_up().map_err(|e| tree.wrong(e))?;
            }
            Ok(())
        });
        // Whoever runs the server has heard, and there is a next time.
        let _ = done.await;
    }
}

/// Somebody who watches is using node.black right now.
struct Online {
    tree: Tree,
    user: NodeId,
}

impl Online {
    fn new(tree: Tree, user: NodeId) -> Self {
        *hold(&tree.0.live.online).entry(user.clone()).or_default() += 1;
        Self { tree, user }
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        let mut online = hold(&self.tree.0.live.online);
        if let Some(times) = online.get_mut(&self.user) {
            *times -= 1;
            if *times == 0 {
                online.remove(&self.user);
            }
        }
    }
}

/// One caller who watches.
struct Watching {
    tree: Tree,
    caller: Caller,
    on: Vec<NodeId>,
    bells: broadcast::Receiver<Bell>,
    /// Changes up to this number were told already.
    told: i64,
    /// The last notice they know.
    noticed: i64,
    waiting: VecDeque<Event>,
    _online: Online,
}

/// The most changes to catch up on one by one.
const CATCH_UP: usize = 1000;

pub(crate) async fn watch(tree: Tree, caller: Caller, ask: op::Watch) -> Result<Box<dyn Events>> {
    // Before anything is read, so that nothing falls in between.
    let bells = tree.0.live.bells.subscribe();
    let from = caller.clone();
    let start = move |tree: &Inner, _: &_| {
        let me = tree.me(&from)?;
        let mut on = Vec::new();
        for target in &ask.on {
            // The same for what is closed and for what is not there.
            let found = tree.find_open(&me, target, true).map_err(|e| match e {
                Error::NotFound { .. } if matches!(target, Target::Ref(_)) => {
                    let needs = Level::Read;
                    Error::NoAccess { needs }
                }
                e => e,
            })?;
            on.push(found.place.id.clone());
        }
        let (mut waiting, mut told) = (VecDeque::new(), 0);
        if let Some(after) = ask.after {
            let missed = tree.storage.changes(after, CATCH_UP + 1);
            let missed = missed.map_err(|e| tree.wrong(e))?;
            told = missed.last().map_or(after, |last| last.number);
            if missed.len() > CATCH_UP {
                waiting.push_back(Event::Behind);
            } else {
                for changed in &missed {
                    waiting.extend(tree.about_late(&me, &on, changed)?);
                }
            }
        }
        // A call is not in the list of changes. One that began after somebody asked
        // which there are, and before now, would never ring for them.
        if on.is_empty() {
            waiting.extend(tree.calls(&me)?.into_iter().map(|call| Event::Call {
                r#ref: call.r#ref.clone(),
                call: Some(call),
            }));
        }
        let newest = tree.storage.notices(me.id().as_str(), false, None, None, 1);
        let newest = newest.map_err(|e| tree.wrong(e))?;
        let noticed = newest.first().map_or(0, |it| it.number);
        Ok((on, waiting, told, noticed))
    };
    let (on, waiting, told, noticed) = tree.wait(start).await?;
    let online = Online::new(tree.clone(), caller.user.clone());
    Ok(Box::new(Watching {
        tree,
        caller,
        on,
        bells,
        told,
        noticed,
        waiting,
        _online: online,
    }))
}

#[async_trait]
impl Events for Watching {
    async fn next(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.waiting.pop_front() {
                return Some(event);
            }
            let bell = match self.bells.recv().await {
                Ok(Bell::Changed(changed)) if changed.number <= self.told => continue,
                Ok(bell) => bell,
                Err(RecvError::Lagged(_)) => return Some(Event::Behind),
                Err(RecvError::Closed) => return None,
            };
            let (caller, on) = (self.caller.clone(), self.on.clone());
            let mut noticed = self.noticed;
            let heard = self.tree.wait(move |tree, _| {
                let events = tree.heard(&caller, &on, &bell, &mut noticed)?;
                Ok((events, noticed))
            });
            match heard.await {
                Ok((events, noticed)) => {
                    self.waiting.extend(events);
                    self.noticed = noticed;
                }
                // Cut off, or turned off.
                Err(Error::SignedOut | Error::NoAccess { .. }) => return None,
                // It could not be looked up. Then it is not known either
                // whether something was missed.
                Err(_) => return Some(Event::Behind),
            }
        }
    }
}

/// The words of storage for what changed.
fn what(text: &str) -> What {
    match text {
        "made" => What::Made,
        "contents" => What::Contents,
        "inside" => What::Records,
        "place" => What::Place,
        "settings" => What::Settings,
        "share" | "limited" => What::Access,
        "link" => What::Place,
        "look" => What::Look,
        "trashed" => What::Trashed,
        "secret" => What::Settings,
        "account" => What::Account,
        "deleted" => What::Deleted,
        _ => What::Nothing,
    }
}
