//! Telling whoever watches, as it happens.
//!
//! Everybody hears about everything, and each watcher works out what of it its
//! caller may know, at that moment and not when it started to watch.

use crate::find::Found;
use crate::people::Me;
use crate::{Inner, Tree, hold};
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
enum Bell {
    Changed(Arc<Changed>),
    /// An account or a connection is different now.
    Accounts,
    Here(NodeId, Vec<Present>),
    Live(Arc<Message>),
    /// These users were told something.
    Told(Arc<Vec<String>>),
}

struct Message {
    node: NodeId,
    who: Who,
    message: String,
    values: Fields,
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

    /// Rings for users who were told something.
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
                let _ = self.live.bells.send(Bell::Changed(Arc::new(changed)));
            }
        }
    }

    /// What somebody hears about one change.
    pub fn about(&self, me: &Me, on: &[NodeId], changed: &Changed) -> Result<Vec<Event>> {
        // How far somebody else has read is nobody's business.
        if changed
            .only_for
            .as_ref()
            .is_some_and(|user| *user != me.id().as_str())
        {
            return Ok(vec![]);
        }
        let id = crate::stored::id(&changed.node)?;
        let was = |field: &str| changed.was.get(field).and_then(Value::as_str);
        // Where it was, if it was moved or removed.
        let from = match was("parent").map(str::parse::<NodeId>) {
            Some(Ok(from)) => self.place(&from).ok().map(|(place, _)| place),
            _ => None,
        };
        let watched =
            |place: &crate::place::Place| on.is_empty() || on.iter().any(|node| place.is_in(node));
        let saw = from
            .as_ref()
            .is_some_and(|from| watched(from) && me.level(from).is_some());
        let old_name = was("name").unwrap_or_default().to_owned();
        // Changes to who can open what is in it.
        let opens = matches!(&*changed.what, "place" | "limited" | "trashed");
        let what = what(&changed.what);
        let mut out = Vec::new();
        match self.place(&id) {
            Ok((place, entry)) => {
                let parent = self.folder_of(me, &place);
                if watched(&place) && me.level(&place).is_some() {
                    out.push(self.changed(changed, id.into(), entry.name, what, parent));
                } else if watched(&place)
                    && parent.is_some()
                    && matches!(what, What::Made | What::Place)
                {
                    // They see that it is there, and nothing else about it.
                    out.push(self.changed(changed, id.into(), entry.name, what, parent));
                } else if saw && what == What::Place {
                    // It went somewhere they cannot follow.
                    out.push(self.changed(changed, id.into(), old_name, what, None));
                }
                let everybody = place.holds_nodes && opens;
                if everybody || was("user") == Some(me.id().as_str()) {
                    out.push(Event::Access);
                }
            }
            Err(Error::NotFound { .. }) if saw => {
                out.push(self.changed(changed, id.into(), old_name, What::Deleted, None));
            }
            Err(Error::NotFound { .. }) => {}
            Err(e) => return Err(e),
        }
        Ok(out)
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
        Event::Changed { it, parent }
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
            "made" | "contents" | "inside" | "place" | "trashed" => Some(Level::Write),
            "share" | "limited" | "settings" => Some(Level::Admin),
            _ => None,
        };
        let mut it = self.event(changed, id.into(), name, what(&changed.what));
        it.can_undo = needs.is_some_and(|needs| level >= Some(needs))
            && changed.undo == nbk_driver::Undo::Automatic;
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
            Ok(on.contains(node) && me.level(&self.place(node)?.0).is_some())
        };
        Ok(match bell {
            Bell::Changed(changed) => self.about(&me, on, changed)?,
            Bell::Accounts => vec![],
            Bell::Here(node, who) if opens(node)? => vec![Event::Here {
                r#ref: node.clone().into(),
                who: who.clone(),
            }],
            Bell::Live(it) if opens(&it.node)? => vec![Event::Live {
                r#ref: it.node.clone().into(),
                who: it.who.clone(),
                message: it.message.clone(),
                values: it.values.clone(),
            }],
            Bell::Told(users) if users.iter().any(|user| user == me.id().as_str()) => {
                let (news, last) = self.news(&me, *noticed)?;
                *noticed = last;
                let event = |it| Event::Notice { it: Box::new(it) };
                news.into_iter().map(event).collect()
            }
            Bell::Here(..) | Bell::Live(_) | Bell::Told(_) => vec![],
        })
    }

    /// Everybody who is at a node.
    fn guests(&self, node: &NodeId) -> Vec<Present> {
        let here = hold(&self.live.here);
        let guests = here.get(node).into_iter().flatten();
        guests.map(|guest| guest.present.clone()).collect()
    }

    fn ring_here(&self, node: &NodeId) -> Vec<Present> {
        let who = self.guests(node);
        let _ = self.live.bells.send(Bell::Here(node.clone(), who.clone()));
        who
    }

    pub fn here(&self, at: &Found) -> Vec<Present> {
        self.guests(&at.place.id)
    }

    pub fn arrive(&self, me: &Me, at: &Found, ask: op::Arrive) -> Vec<Present> {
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
        if news {
            // Whoever looks at something has seen what they were told about it.
            let which = nbk_store::Which::Node(node.to_string());
            let _ = self.storage.see(me.id().as_str(), which, me.now);
        }
        match news {
            true => self.ring_here(node),
            false => self.guests(node),
        }
    }

    pub fn leave(&self, me: &Me, ask: &op::Leave) -> Result<Done> {
        // Whether they can still open it does not matter for leaving.
        let node = self.find(me, &ask.r#ref, true)?.place.id.clone();
        let connection = me.connection.as_ref().map(|c| c.id.clone());
        let stays = |guest: &Guest| {
            guest.present.user.id != *me.id()
                || guest.connection != connection
                || guest.present.screen != ask.screen
        };
        if self.sweep(&node, stays) {
            self.ring_here(&node);
        }
        Ok(Done {})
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
            let found = tree.find(&me, target, true)?;
            if found.level.is_none() {
                let needs = Level::Read;
                return Err(Error::NoAccess { needs });
            }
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
                    waiting.extend(tree.about(&me, &on, changed)?);
                }
            }
        }
        let newest = tree.storage.notices(me.id().as_str(), false, None, 1);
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
        "trashed" => What::Trashed,
        "secret" => What::Settings,
        "account" => What::Account,
        "deleted" => What::Deleted,
        _ => What::Nothing,
    }
}
