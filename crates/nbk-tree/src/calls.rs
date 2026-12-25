//! Calls: who is in one right now, and passing on what their browsers need to
//! find each other.
//!
//! Sound and pictures go from browser to browser and never come through here.
//! Nothing in here is on disk either. When the server is started again, whoever
//! is in a call says so once more, and it goes on.
//!
//! Everybody in a call is looked at once a second. Whoever cannot open the node
//! any more, was signed out, or has not said anything for a while is out, and
//! everybody else hears it. What one browser tells another only reaches that
//! screen, because it says where somebody can be reached.

use crate::find::Found;
use crate::live::{Bell, Message};
use crate::people::Me;
use crate::{Inner, Tree, hold, ids};
use nbk_core::*;
use nbk_driver::{CallDef, CallOver, CallPerson};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

/// How many can be in one. Everybody sends to everybody else, so each one more
/// is more work for all of them.
const MOST: usize = 6;
/// How long somebody stays in a call without saying so again.
const STAYS: Time = 20 * 1000;
/// The same for somebody who is alone in it. Browsers let a window in the
/// background speak once a minute, unless there is sound.
const STAYS_ALONE: Time = 80 * 1000;
/// How long it rings.
const RINGS: Time = 30 * 1000;
/// For how long after the start of the server a call from before can go on.
const GOES_ON: Time = 2 * 60 * 1000;
/// A call from before did not start earlier than this.
const LONGEST: Time = 24 * 60 * 60 * 1000;
/// The most one browser may tell another at once, in bytes.
const SAYS: usize = 64 * 1024;
/// What such a message is called.
const MESSAGE: &str = "call";
/// How often to try to write down that a call is over.
const TRIES: u32 = 8;

#[derive(Default)]
pub(crate) struct Calls {
    going: Mutex<HashMap<NodeId, Going>>,
    /// What everybody was told last about each. It is here a second time because
    /// passing a call on looks at it for every packet, and must not wait for
    /// somebody who holds the other one.
    told: RwLock<HashMap<NodeId, CallNow>>,
    /// Calls that are over, and that their driver has not heard of yet.
    over: Mutex<Vec<Over>>,
}

/// One call.
struct Going {
    id: String,
    /// See [`CallNow::turn`]. It starts at the time, so it is also higher after
    /// the server was started again.
    turn: i64,
    by: NodeId,
    started: Time,
    rings: Option<Time>,
    guests: Vec<Guest>,
    /// Everybody who was in it, in the order they came, and for how long. Not
    /// counting the time since they came last.
    were: Vec<(NodeId, Time)>,
    /// Who will not come, or left.
    away: BTreeSet<NodeId>,
}

/// Somebody in a call.
struct Guest {
    /// As they came in, to look at what they may do again and again.
    caller: Caller,
    it: InCall,
    /// When they last said so.
    seen: Time,
}

/// A call for its driver to hear of.
pub(crate) struct Over {
    pub node: NodeId,
    pub runner: String,
    pub it: CallOver,
    pub tries: u32,
    pub next: Time,
}

impl Going {
    fn now(&self, node: &NodeId) -> CallNow {
        CallNow {
            r#ref: node.clone().into(),
            id: self.id.clone(),
            turn: self.turn,
            by: self.by.clone(),
            started: self.started,
            rings: self.rings,
            who: self.guests.iter().map(|guest| guest.it.clone()).collect(),
            away: self.away.iter().cloned().collect(),
        }
    }

    /// The same after a change that everybody hears of.
    fn changed(&mut self, node: &NodeId) -> CallNow {
        self.turn += 1;
        self.now(node)
    }

    /// Takes people out, and remembers how long they were in it. Returns whether
    /// there were any.
    fn sweep(&mut self, now: Time, stays: impl Fn(&Guest) -> bool) -> bool {
        let (stay, go): (Vec<_>, _) = self.guests.drain(..).partition(stays);
        self.guests = stay;
        for guest in &go {
            let user = &guest.it.user.id;
            if let Some((_, time)) = self.were.iter_mut().find(|(who, _)| who == user) {
                *time += now.max(guest.it.since) - guest.it.since;
            }
        }
        !go.is_empty()
    }

    fn is_in(&self, me: &Me, screen: &str) -> bool {
        self.guests
            .iter()
            .any(|guest| guest.is(me) && guest.it.screen == screen)
    }
}

impl Guest {
    /// Whether this is the same person through the same connection.
    fn is(&self, me: &Me) -> bool {
        self.caller.user == me.caller.user && self.caller.connection == me.caller.connection
    }
}

/// Whoever is in a call is in it as themselves, and may change things.
fn as_themselves(me: &Me) -> Result<()> {
    if me.really.is_some() {
        return Err(Error::refused("nobody is in a call as somebody else"));
    }
    if me.ai && !me.person.account.avatar {
        return Err(Error::refused("an AI is not in a call for a person"));
    }
    me.may_change_own()
}

/// How much of an ID proves that the call is one of ours.
const PROOF: usize = 16;

impl Inner {
    /// The ID of a call says where it was, who started it and when, in a way that
    /// only this server can write. It is all that is left of a call after a
    /// restart.
    fn call_id(&self, plain: &str, node: &NodeId, started: Time, by: &UserId) -> Result<String> {
        let proof = self.sign(&format!("call/{plain}/{node}/{started}/{by}"))?;
        Ok(format!("{plain}{}", &proof[..PROOF]))
    }

    /// Whether there was a call like this before the server was started again.
    fn was_a_call(&self, id: &str, node: &NodeId, started: Time, by: &UserId) -> Result<bool> {
        let plain = id.len().checked_sub(PROOF).and_then(|len| id.get(..len));
        match plain {
            Some(plain) => Ok(self.call_id(plain, node, started, by)? == id),
            None => Ok(false),
        }
    }

    fn calls_at(&self, at: &Found) -> Result<&CallDef> {
        at.whole()?;
        let kind = &self.drivers.get(&at.entry.kind)?.kind;
        let none = || Error::unsupported(format!("calls in a {}", kind.name));
        kind.calls.as_ref().ok_or_else(none)
    }

    /// Tells everybody who can open the node. Every change of who is in a call goes
    /// through here, while [`Calls::going`] is held.
    fn ring_call(&self, node: &NodeId, call: Option<CallNow>) {
        let mut told = self.calls.told.write();
        let told = told.as_mut().map_err(|broken| broken.get_mut());
        let told = told.unwrap_or_else(|told| told);
        match &call {
            Some(call) => told.insert(node.clone(), call.clone()),
            None => told.remove(node),
        };
        self.live.ring(Bell::Call(node.clone(), Arc::new(call)));
    }

    /// See [`Accounts::is_in_call`].
    pub fn is_in_call(&self, seat: &Seat) -> bool {
        let told = self.calls.told.read();
        let told = told.unwrap_or_else(PoisonError::into_inner);
        told.get(&seat.node).is_some_and(|call| {
            call.id == seat.call && call.who.iter().any(|one| one.screen == seat.screen)
        })
    }

    /// Every call somebody can join.
    pub fn calls(&self, me: &Me) -> Result<Vec<CallNow>> {
        let mut all: Vec<_> = {
            let going = hold(&self.calls.going);
            going.iter().map(|(node, call)| call.now(node)).collect()
        };
        all.sort_by(|a, b| (a.started, &a.id).cmp(&(b.started, &b.id)));
        let mut out = Vec::new();
        for call in all {
            match self.place(&call.r#ref.node) {
                Ok((place, _)) if me.sees(&place) && place.in_trash().is_none() => out.push(call),
                Ok(_) | Err(Error::NotFound { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    pub fn join_call(&self, me: &Me, at: &Found, ask: op::JoinCall) -> Result<Joined> {
        let def = self.calls_at(at)?;
        as_themselves(me)?;
        if ask.screen.is_empty() || ask.screen.len() > 64 {
            return Err(Error::bad_input("screen", "needs 1 to 64 characters"));
        }
        let node = &at.place.id;
        let (now, mine) = (me.now, me.id());
        let gone = || Error::not_found("that call");
        // What a new one would be, before anybody has to wait for this.
        let (id, started, by) = match (&ask.id, ask.since, &ask.by) {
            (None, ..) => {
                let id = self.call_id(&ids::record(now)?, node, now, mine)?;
                (Some(id), now, mine)
            }
            // The server was started again in the middle of it. Whoever says so has
            // to know a call that really was there.
            (Some(id), Some(since), Some(by))
                if now - self.started < GOES_ON
                    && now - since < LONGEST
                    && self.was_a_call(id, node, since, by)? =>
            {
                (Some(id.clone()), since, by)
            }
            _ => (None, now, mine),
        };
        let mut all = hold(&self.calls.going);
        let mut news = false;
        if !all.contains_key(node) {
            let id = id.ok_or_else(gone)?;
            if ask.id.is_none() && at.level < Some(def.needs) {
                let needs = def.needs;
                return Err(Error::NoAccess { needs });
            }
            let call = Going {
                rings: (def.rings && ask.id.is_none()).then_some(now + RINGS),
                id,
                turn: now,
                started,
                by: by.clone(),
                guests: vec![],
                were: vec![],
                away: BTreeSet::new(),
            };
            all.insert(node.clone(), call);
            news = true;
        }
        let call = all.get_mut(node).ok_or_else(gone)?;
        if ask.id.as_ref().is_some_and(|id| *id != call.id) {
            return Err(gone());
        }
        // Others tell a screen where they can be reached, by its name. So nobody
        // may have the name of somebody else's.
        let taken = |one: &Guest| one.it.screen == ask.screen && one.it.user.id != *mine;
        if call.guests.iter().any(taken) {
            return Err(Error::Taken { name: ask.screen });
        }
        let known = call.guests.iter().position(|one| one.it.user.id == *mine);
        let same = known.filter(|i| {
            let guest = &call.guests[*i];
            guest.is(me) && guest.it.screen == ask.screen
        });
        if known.is_some() && same.is_none() {
            // The last screen somebody joined with counts. The one before still
            // says that it is there, until it hears that.
            if ask.id.is_some() {
                return Err(Error::refused("you are in this call on another screen"));
            }
            call.sweep(now, |guest| guest.it.user.id != *mine);
        }
        match same {
            Some(i) => {
                let guest = &mut call.guests[i];
                guest.seen = now;
                let was = (guest.it.sound, guest.it.camera, guest.it.sharing);
                (guest.it.sound, guest.it.camera, guest.it.sharing) =
                    (ask.sound, ask.camera, ask.sharing);
                news |= was != (ask.sound, ask.camera, ask.sharing);
            }
            None => {
                if call.guests.len() >= MOST {
                    let what = format!("this call. {MOST} people is the most");
                    return Err(Error::Full { what });
                }
                if !call.were.iter().any(|(user, _)| user == mine) {
                    call.were.push((mine.clone(), 0));
                }
                call.away.remove(mine);
                call.guests.push(Guest {
                    caller: me.caller.clone(),
                    it: InCall {
                        user: me.person.name(),
                        through: self.who(&me.by(None)).through,
                        screen: ask.screen,
                        since: now,
                        sound: ask.sound,
                        camera: ask.camera,
                        sharing: ask.sharing,
                    },
                    seen: now,
                });
                // Somebody answered.
                if call.guests.len() > 1 {
                    call.rings = None;
                }
                news = true;
            }
        }
        if !news {
            let call = call.now(node);
            return Ok(Joined { call, relay: None });
        }
        let call = call.changed(node);
        // Under the lock, so that nobody hears of two changes the wrong way round.
        self.ring_call(node, Some(call.clone()));
        Ok(Joined { call, relay: None })
    }

    pub fn leave_call(&self, me: &Me, ask: &op::LeaveCall) -> Result<Done> {
        // Whether they can still open it does not matter for leaving. If there is
        // nothing, they are told the same.
        let Ok(found) = self.find(me, &ask.r#ref, true) else {
            return Ok(Done {});
        };
        as_themselves(me)?;
        let (node, mine) = (&found.place.id, me.id());
        let mut all = hold(&self.calls.going);
        let Some(call) = all.get_mut(node) else {
            return Ok(Done {});
        };
        let screen = ask.screen.as_deref();
        let is_it = |guest: &Guest| {
            guest.it.user.id == *mine && screen.is_none_or(|one| guest.it.screen == one)
        };
        let left = call.sweep(me.now, |guest| !is_it(guest));
        let still = call.guests.iter().any(|guest| guest.it.user.id == *mine);
        // A screen that is late with saying so must not end it on the next one.
        // Whoever cannot open it says nothing about it.
        let declines = !still && (left || screen.is_none() && found.level.is_some());
        let news = declines && call.away.insert(mine.clone());
        if left || news {
            self.after_leaving(&mut all, node, me.now);
        }
        Ok(Done {})
    }

    /// Tells everybody what a call is like now. If nobody is left in it, it is
    /// over.
    fn after_leaving(&self, all: &mut HashMap<NodeId, Going>, node: &NodeId, now: Time) {
        let Some(call) = all.get_mut(node) else {
            return;
        };
        if !call.guests.is_empty() {
            return self.ring_call(node, Some(call.changed(node)));
        }
        if let Some(call) = all.remove(node) {
            self.ring_call(node, None);
            let person = |(user, time): (NodeId, Time)| CallPerson {
                user: user.to_string(),
                time,
            };
            let it = CallOver {
                id: call.id,
                by: call.by.to_string(),
                started: call.started,
                ended: now,
                people: call.were.into_iter().map(person).collect(),
            };
            let entry = self.storage.entry(node.as_str()).ok();
            let known = entry.and_then(|entry| self.drivers.find(&entry.kind));
            if let Some(def) = known.and_then(|known| known.kind.calls.as_ref()) {
                hold(&self.calls.over).push(Over {
                    node: node.clone(),
                    runner: def.over.clone(),
                    it,
                    tries: 0,
                    next: now,
                });
            }
        }
    }

    pub fn signal_call(&self, me: &Me, at: &Found, ask: op::SignalCall) -> Result<Done> {
        self.calls_at(at)?;
        as_themselves(me)?;
        if serde_json::to_string(&ask.values).is_ok_and(|text| text.len() > SAYS) {
            return Err(Error::bad_input(
                "values",
                "are too long for a passing message",
            ));
        }
        let node = &at.place.id;
        let to = {
            let all = hold(&self.calls.going);
            let call = all.get(node).filter(|call| call.is_in(me, &ask.screen));
            let call = call.ok_or_else(|| Error::refused("you are not in this call"))?;
            let to = call.guests.iter().find(|one| one.it.screen == ask.to);
            let to = to.ok_or_else(|| Error::not_found("that screen"))?;
            to.caller.clone()
        };
        let mut values = ask.values;
        values.insert("from".into(), ask.screen.into());
        values.insert("to".into(), ask.to.into());
        self.live.ring(Bell::Between(
            Arc::new(Message {
                node: node.clone(),
                who: self.who(&me.by(None)),
                message: MESSAGE.into(),
                values,
            }),
            to,
        ));
        Ok(Done {})
    }

    /// Takes everybody out of a call who may not be in it any more, or is gone.
    pub fn sweep_calls(&self) {
        let mut all = hold(&self.calls.going);
        let now = (self.clock)();
        let nodes: Vec<_> = all.keys().cloned().collect();
        for node in nodes {
            let place = self.place(&node);
            let Some(call) = all.get_mut(&node) else {
                continue;
            };
            let time = match call.guests.len() {
                1 => STAYS_ALONE,
                _ => STAYS,
            };
            let may = |guest: &Guest| match &place {
                Ok((place, _)) if place.in_trash().is_none() => match self.me(&guest.caller) {
                    Ok(me) => me.sees(place),
                    // It could not be looked up. That is no reason to hang up.
                    Err(e) => {
                        !matches!(e, Error::SignedOut | Error::CutOff | Error::NoAccess { .. })
                    }
                },
                Ok(_) | Err(Error::NotFound { .. }) => false,
                Err(_) => true,
            };
            if call.sweep(now, |guest| now - guest.seen < time && may(guest)) {
                self.after_leaving(&mut all, &node, now);
            } else if call.rings.is_some_and(|rings| rings <= now) {
                // Nobody answered. It goes on, and does not ring any more.
                call.rings = None;
                self.ring_call(&node, Some(call.changed(&node)));
            }
        }
    }

    /// Calls that are over, for their drivers to hear of now.
    pub fn calls_over(&self) -> Vec<Over> {
        let now = (self.clock)();
        let mut over = hold(&self.calls.over);
        let (due, later) = over.drain(..).partition(|over| over.next <= now);
        *over = later;
        due
    }

    /// A driver could not write it down. It is asked again, and not forever.
    pub fn call_over_later(&self, mut over: Over, why: &Error) {
        over.tries += 1;
        if over.tries >= TRIES {
            let (node, id) = (&over.node, &over.it.id);
            return (self.trouble)(&format!("call {id} at node {node} left no line: {why}"));
        }
        over.next = (self.clock)() + (1000 << over.tries);
        hold(&self.calls.over).push(over);
    }
}

impl Tree {
    /// Once a second, next to runners. See [`Inner::sweep_calls`].
    pub(crate) async fn tend_calls(&self) {
        if hold(&self.0.calls.going).is_empty() && hold(&self.0.calls.over).is_empty() {
            return;
        }
        let over = self.wait(|tree, _| {
            tree.sweep_calls();
            Ok(tree.calls_over())
        });
        for over in over.await.unwrap_or_default() {
            let tree = self.0.clone();
            tokio::task::spawn_blocking(move || tree.end_call(over));
        }
    }
}
