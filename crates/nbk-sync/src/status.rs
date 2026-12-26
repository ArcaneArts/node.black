//! What people see of all this: in the tray, and in the apps on a phone.

use crate::about::Out;
use crate::db::one;
use crate::device::{Device, Inner};
use crate::nodes::{self, find};
use crate::notes::{self, Note};
use crate::waiting::{self, What};
use crate::{Error, Result, about};
use nbk_core::NodeId;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// How a device is doing.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// Whether the server answered the last time.
    pub online: bool,
    /// Whether the server said that nobody is signed in here. Then nothing is shown,
    /// nothing is lost, and all of it is back once the same person signs in.
    pub signed_out: bool,
    /// Whether somebody cut this device off, or turned the account off. The copies of
    /// what the server has are gone then. What was never sent is still here, and goes
    /// out if the same person is let in again.
    pub cut_off: bool,
    /// Whether somebody paused it.
    pub paused: bool,
    /// How many changes wait to go out.
    pub waiting: usize,
    /// How many things are still to come.
    pub coming: usize,
    /// What is being transferred right now.
    pub moving: Vec<Moving>,
    /// What does not go out, and why.
    pub stuck: Vec<Stuck>,
    /// Whether some of that is only kept back because the server was put back from a
    /// backup, and forgot who lost access since. It goes with [`Device::give_back`].
    pub held: bool,
    /// What people should know, by number.
    pub notes: Vec<(i64, Note)>,
    /// The bytes on this device, without what is in connected folders.
    pub bytes: u64,
    /// Folders on this computer that are kept in step.
    pub folders: Vec<crate::Folder>,
}

/// Something on its way.
#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    /// Its number, which stays the same until it has arrived.
    pub id: u64,
    /// The node it belongs to.
    pub node: Option<NodeId>,
    /// The ID of the request that sends it, if an app made one.
    pub request: Option<String>,
    /// What it is called.
    pub name: String,
    /// Which way.
    pub way: Way,
    /// How big it is.
    pub bytes: u64,
    /// How much of that is there.
    pub done: u64,
    /// How many bytes a second, since it started or went on.
    pub speed: u64,
    began: Duration,
    from: u64,
    /// When somebody was told last.
    told: Duration,
}

/// Which way something goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// To the server.
    Up,
    /// To this device.
    Down,
}

/// Something that does not go out.
#[derive(Debug, Clone, PartialEq)]
pub struct Stuck {
    /// The node.
    pub node: Option<NodeId>,
    /// What it is called.
    pub name: String,
    /// Why.
    pub why: nbk_core::Error,
    /// Whether it only waits for somebody to say that it may go: see [`Status::held`].
    pub held: bool,
}

/// Something that happened on this device.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// A node looks different, or something in it does. Ask again for whatever
    /// you show of it.
    Node(NodeId),
    /// The connection is there, or is gone.
    Online(bool),
    /// Nobody is signed in here any more, or the same person is back. Whatever was on
    /// the screen has to go.
    SignedOut(bool),
    /// There is a new notice for whoever this device belongs to.
    Notice(Box<nbk_core::Notice>),
    /// A folder on this computer is doing something else than before. See
    /// [`Device::folders`].
    Folder(i64),
    /// Something on its way got further. A few times a second at most, and once
    /// more when all of it is there.
    Moving(Box<Moving>),
    /// Something did not work, and is tried again.
    Trouble(Error),
}

/// Something on its way, for as long as it is.
pub(crate) struct OnItsWay<'a> {
    of: &'a Inner,
    number: u64,
}

impl Inner {
    /// Shows that something is on its way.
    pub fn moving(&self, name: &str, way: Way, bytes: u64, done: u64) -> OnItsWay<'_> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let moving = Moving {
            id: number,
            node: None,
            request: None,
            told: self.clock.running(),
            name: name.to_owned(),
            way,
            bytes,
            done,
            speed: 0,
            began: self.clock.running(),
            from: done,
        };
        self.live().moving.insert(number, moving);
        OnItsWay { of: self, number }
    }
}

impl OnItsWay<'_> {
    /// Says what it belongs to.
    pub fn of(self, node: Option<&NodeId>, request: Option<&str>) -> Self {
        if let Some(it) = self.of.live().moving.get_mut(&self.number) {
            it.node = node.cloned();
            it.request = request.map(str::to_owned);
        }
        self
    }

    /// Says how far it is.
    pub fn at(&self, done: u64) {
        let now = self.of.clock.running();
        let mut tell = None;
        if let Some(it) = self.of.live().moving.get_mut(&self.number) {
            it.done = done;
            let took = now.saturating_sub(it.began).as_secs_f64();
            if took > 0.0 {
                it.speed = (done.saturating_sub(it.from) as f64 / took) as u64;
            }
            let often = now.saturating_sub(it.told) < Duration::from_millis(200);
            if !often || done >= it.bytes {
                it.told = now;
                tell = Some(Box::new(it.clone()));
            }
        }
        if let Some(tell) = tell {
            self.of.tell(Heard::Moving(tell));
        }
    }
}

impl Drop for OnItsWay<'_> {
    fn drop(&mut self) {
        self.of.live().moving.remove(&self.number);
    }
}

impl Device {
    /// Tries everything again at once that did not work: what the server did not
    /// take, and what waits for its next turn.
    pub fn again(&self) -> Result<()> {
        self.it.note(|tx| {
            crate::db::run(tx, "UPDATE waiting SET stuck = NULL", &[])?;
            Ok(())
        })?;
        self.it.live().forget_failures();
        self.nudge();
        Ok(())
    }

    /// The server was put back from a backup, and somebody looked at who can open what
    /// by now. So what only this device has may go back to it.
    pub fn give_back(&self) -> Result<()> {
        self.it.may_show()?;
        self.it.note(|tx| {
            about::set_held(tx, false)?;
            crate::db::run(tx, "UPDATE waiting SET stuck = NULL WHERE before = 1", &[])?;
            Ok(())
        })?;
        self.nudge();
        Ok(())
    }

    /// How this device is doing.
    pub fn status(&self) -> Result<Status> {
        let (online, out, moving) = {
            let live = self.it.live();
            (
                live.online,
                live.out,
                live.moving.values().cloned().collect(),
            )
        };
        let folders = match out {
            Out::No => self.folders().map_err(Error::Server)?,
            _ => Vec::new(),
        };
        let status = self.it.db.read(|c| {
            let count = |sql: &str| -> Result<i64> {
                Ok(one(c, sql, &[], |r| Ok(r.get(0)?))?.unwrap_or_default())
            };
            let mut stuck = Vec::new();
            let mut waiting = 0;
            // What the server does not take, with everything that goes into it.
            let mut stays = HashSet::new();
            let held = about::held(c)?;
            for wait in waiting::everything(c)? {
                let is_in = |id: &Option<NodeId>| id.as_ref().is_some_and(|id| stays.contains(id));
                let blocked = is_in(&wait.node) || is_in(&wait.into);
                if wait.stuck.is_some() || blocked {
                    stays.extend(wait.node.clone().filter(|_| wait.makes()));
                }
                let Some(why) = wait.stuck else {
                    waiting += usize::from(!blocked);
                    continue;
                };
                let node = match &wait.node {
                    Some(id) => find(c, id)?,
                    None => None,
                };
                stuck.push(Stuck {
                    node: wait.node,
                    name: node.map(|node| node.name).unwrap_or_default(),
                    why,
                    held: held && wait.before,
                });
            }
            Ok(Status {
                online,
                signed_out: out != Out::No,
                cut_off: out == Out::Cut,
                paused: about::paused(c)?,
                waiting,
                coming: count("SELECT count(*) FROM todo WHERE what IN ('fetch', 'records')")?
                    as usize,
                moving,
                folders,
                held: stuck.iter().any(|one| one.held),
                stuck,
                notes: notes::list(c)?,
                bytes: count("SELECT ifnull(sum(bytes), 0) FROM contents")? as u64,
            })
        })?;
        Ok(match out {
            Out::No => status,
            // How much there is may be known, and not what.
            _ => Status {
                moving: Vec::new(),
                stuck: Vec::new(),
                held: false,
                notes: Vec::new(),
                ..status
            },
        })
    }

    /// Whether a node has changes that the server has not confirmed.
    pub fn waits(&self, node: &NodeId) -> Result<bool> {
        self.it.may_show()?;
        self.it.db.read(|c| {
            let node = nodes::resolve(c, node)?;
            let waits = waiting::of_node(c, &node)?;
            Ok(waits.iter().any(|w| !matches!(w.what, What::Ask { .. })))
        })
    }

    /// Forgets a note, once somebody has read it. If it kept contents, those go
    /// too.
    pub fn dismiss(&self, note: i64) -> Result<()> {
        self.it.may_show()?;
        self.it.save(|tx| {
            tx.dropped.set(true);
            notes::remove(tx, note)
        })?;
        self.it.clear_useless()
    }

    /// The contents that a note kept.
    pub fn kept(&self, hash: &str) -> Result<std::fs::File> {
        if !crate::cache::is_hash(hash) {
            return Err(Error::broken("that is not the name of any contents"));
        }
        self.it.may_show()?;
        self.it.cache.read(hash)
    }
}
