//! Folders that are on another server.
//!
//! What is in one are ordinary nodes: files and folders in the tree, with
//! everything a node has. So access, comments, links, search, history and syncing
//! are the same as anywhere, and there is no second way in that could forget to
//! check something.
//!
//! The tree says how things should be. For each node this remembers how it was
//! over there when somebody last looked, which is a [`Known`]. From the two
//! follows everything else, whatever happened in between:
//!
//! | Compared with what was known | Means | So |
//! | --- | --- | --- |
//! | Over there is something else | Somebody changed it there | [`look`] brings the tree in line |
//! | The tree says something else | Somebody changed it here | [`carry`] brings it over there |
//! | Both | Both did | Theirs keeps the name, and ours stands beside it |
//!
//! Nothing here is done in one step with what is over there. So each step can be
//! done twice, and after a crash looking again finds out what is left to do. Two
//! rules keep that from ever costing something:
//!
//! - Contents are saved in the tree before they are known to be over there. So
//!   what is not known counts as changed, and is compared before it is replaced.
//! - Something is only removed over there because somebody removed it here, and
//!   never because a node or what is remembered about it is missing.

mod carry;
mod keep;
mod look;
mod names;
mod read;
mod rules;

pub(crate) use read::Cached;

use crate::drivers::{Known as Kind, Work};
use crate::find::Found;
use crate::live::Bell;
use crate::place::Place;
use crate::{Inner, hold, stored};
use nbk_core::{Away, Error, Level, NodeId, Result, Time};
use nbk_driver::{Caller, Cx, Elsewhere, Node, Promises, Stat, Value};
use nbk_store::{By, Entry as Stored, Keep, Lies};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// What storage keeps this under: what is known of a node over there, by the node.
/// It goes with the folder it is in over there.
const KNOWN: &str = "away";
/// Nodes that may have to be carried over, by the node.
const WAITS: &str = "away-waits";
/// Things that were deleted for good, and still are over there.
const UNWANTED: &str = "away-unwanted";
/// Nodes in the trash because they were gone over there.
const GONE: &str = "away-gone";
/// Up to where the list of changes was read.
const READ_TO: &str = "away-read-to";

/// Who did something that was done over there. Nobody knows more.
const THERE: &str = "~elsewhere";

/// How many things at once are asked of one server. The rest stands in line. So a
/// slow or dead one never has more than so many threads, and a small one is not
/// overrun. These are for somebody who waits.
const FRONT: usize = 6;
/// For looking around with nobody waiting.
const BACK: usize = 1;
/// For carrying over what is quickly done,
const LIGHT: usize = 2;
/// and what is not, so that a film does not hold up a line of text.
const HEAVY: usize = 1;
/// From how many bytes on something is heavy.
const IS_HEAVY: u64 = 32 << 20;
/// How long somebody stands in that line.
const IN_LINE: Duration = Duration::from_secs(10);
/// How long a list of a folder counts as fresh.
const FRESH: Time = 3_000;

/// What is known about a node over there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Known {
    /// The connected folder.
    root: NodeId,
    /// The node of the folder it is in over there. For the connected folder, itself.
    folder: NodeId,
    /// Its name over there.
    name: String,
    /// What it is called here, if it cannot have that name in the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shown: Option<String>,
    /// About a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<KnownFile>,
    /// When this was noted.
    at: Time,
    /// For a folder: when somebody first looked into it, or later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    looked: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KnownFile {
    /// Empty if nobody knows which one it is, because the program ended before that
    /// was noted. Then it is compared and never asked for.
    version: String,
    bytes: u64,
    /// The contents that are over there, as the tree names them.
    blob: String,
    /// The hash of those, if they were brought here since and the tree names them by
    /// that now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read: Option<String>,
}

impl KnownFile {
    fn new(version: &str, bytes: u64, blob: &str) -> Self {
        Self {
            version: version.to_owned(),
            bytes,
            blob: blob.to_owned(),
            read: None,
        }
    }

    /// Whether some contents of the tree are the ones over there.
    fn is(&self, blob: &str) -> bool {
        self.blob == blob || self.read.as_deref() == Some(blob)
    }
}

impl Known {
    fn is_folder(&self) -> bool {
        self.file.is_none()
    }

    /// Whether a node is over there where it is in the tree.
    fn is_in_place(&self, entry: &Stored) -> bool {
        let shown = self.shown.as_ref().unwrap_or(&self.name);
        entry.parent.as_deref() == Some(self.folder.as_str()) && entry.name == *shown
    }

    /// Whether the contents of a node are the ones over there.
    fn is_written(&self, entry: &Stored) -> bool {
        match (&self.file, &entry.hash) {
            (Some(file), Some(hash)) => file.is(hash),
            (None, None) => true,
            _ => false,
        }
    }
}

/// A node that may have to be carried over.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Waits {
    /// Who changed it, to tell them if it does not work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user: Option<String>,
    /// Whether it came out of the trash. Then everything in it is looked at, because
    /// some of it may have been removed over there meanwhile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    back: bool,
    /// How often it did not work.
    #[serde(default)]
    tries: u32,
    /// How often others had to go first.
    #[serde(default, skip_serializing_if = "is_zero")]
    later: u32,
    /// Not before this.
    #[serde(default)]
    until: Time,
    /// What was in the way the last time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    /// What a try that was interrupted left over there.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    so_far: Value,
}

fn is_zero(number: &u32) -> bool {
    *number == 0
}

/// What is remembered while the program runs.
#[derive(Default)]
pub(crate) struct Aways {
    /// Whether there is any such folder. Most organizations have none, and then
    /// nothing in here does anything.
    any: Mutex<Option<bool>>,
    lanes: Mutex<HashMap<NodeId, Lanes>>,
    /// Folders somebody is looking into right now.
    looking: Mutex<HashMap<NodeId, Arc<Mutex<()>>>>,
    /// The last look into each folder. So everybody who waited for it has the same
    /// answer, and nobody waits again for a server that did not answer the one before.
    ended: Mutex<HashMap<NodeId, look::Ended>>,
    looks: AtomicU64,
    /// When each folder was looked into.
    looked: Mutex<HashMap<NodeId, Time>>,
    /// What is wrong with a server.
    trouble: Mutex<HashMap<NodeId, String>>,
    /// Paths that something of ours has left over there a moment ago, by the connected
    /// folder. A look that began before that still finds it there.
    left: Mutex<Vec<(Instant, NodeId, String)>>,
    /// Nodes on their way right now.
    carrying: Mutex<HashSet<NodeId>>,
    /// Nodes that can go next, and how many are at work on that.
    ready: Mutex<VecDeque<NodeId>>,
    hands: AtomicUsize,
    /// Held while somebody works out what there is to carry.
    noticing: Mutex<()>,
    /// Where going around each connected folder has got to.
    rounds: Mutex<HashMap<NodeId, look::Round>>,
    cached: Cached,
}

#[derive(Clone)]
struct Lanes {
    front: Arc<Semaphore>,
    back: Arc<Semaphore>,
    light: Arc<Semaphore>,
    heavy: Arc<Semaphore>,
}

/// Which line somebody stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    /// Somebody waits for it.
    Front,
    /// Nobody does.
    Back,
    /// They are through, and hold their place for all that they do.
    Held,
}

/// The way to one connected folder, with a place in its line.
struct Way {
    root: NodeId,
    kind: Kind,
    cx: Cx,
    settings: Value,
    _line: Option<OwnedSemaphorePermit>,
}

impl Way {
    fn there(&self) -> Result<&dyn Elsewhere> {
        let missing = || Error::broken("a folder elsewhere without a way there");
        self.kind.driver.elsewhere().ok_or_else(missing)
    }
    /// Whether nobody gets in until an Admin changes something in the settings, such as
    /// a password that is another one by now. Then everything waits as if nobody was
    /// there. Why, is told to the Admins, since it can name the server.
    fn is_shut(&self, why: &Error) -> bool {
        let Error::BadInput { field, .. } = why else {
            return false;
        };
        // What is wrong with the connection itself is about its `host`: nobody allowed
        // the server any more, or its certificate has ended.
        let mut settings = self.kind.kind.settings.iter();
        field == "host" || settings.any(|def| def.id == *field)
    }

    fn promises(&self) -> Promises {
        let there = self.kind.driver.elsewhere();
        there.map_or_else(Promises::default, |it| it.promises(&self.settings))
    }
}

/// Puts a name after the way to its folder.
fn join(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

impl Place {
    /// The connected folder that this is, or is in.
    pub fn root_away(&self) -> Option<&Place> {
        self.up().find(|place| place.elsewhere.is_some())
    }

    /// The one that this is in.
    pub fn is_away(&self) -> Option<&Place> {
        self.root_away().filter(|root| root.id != self.id)
    }
}

/// What is remembered.
impl Inner {
    /// Whether anything is on another server at all.
    fn any_away(&self) -> Result<bool> {
        if let Some(any) = *hold(&self.away.any) {
            return Ok(any);
        }
        let any = !self.roots_away()?.is_empty();
        *hold(&self.away.any) = Some(any);
        Ok(any)
    }

    /// Every connected folder that is not in the trash.
    fn roots_away(&self) -> Result<Vec<NodeId>> {
        let kinds = self.drivers.elsewhere();
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let found = self.storage.of_kinds(&kinds, None, 10_000);
        let found = found.map_err(|e| self.wrong(e))?;
        found.iter().map(|entry| stored::id(&entry.id)).collect()
    }

    fn known_there(&self, node: &NodeId) -> Result<Option<Known>> {
        let kept = self.storage.kept(KNOWN, node.as_str());
        let kept = kept.map_err(|e| self.wrong(e))?;
        kept.map(|kept| read(kept.value)).transpose()
    }

    /// What is known to be in a folder over there.
    fn known_in(&self, folder: &NodeId) -> Result<Vec<(NodeId, Known)>> {
        let kept = self.storage.kept_by(KNOWN, Some(folder.as_str()));
        let kept = kept.map_err(|e| self.wrong(e))?;
        // A connected folder is not in itself.
        let others = kept.into_iter().filter(|kept| kept.key != folder.as_str());
        let one = |kept: nbk_store::Kept| Ok((stored::id(&kept.key)?, read(kept.value)?));
        others.map(one).collect()
    }

    fn write_known(&self, all: Vec<(NodeId, Option<Known>)>) -> Result<()> {
        let one = |(node, known): (NodeId, Option<Known>)| {
            // The connected folder is in no other. It goes with itself.
            let owner = known.as_ref().map(|known| known.folder.to_string());
            Ok(Keep {
                kind: KNOWN.into(),
                key: node.to_string(),
                owner,
                value: known.map(|known| write(&known)).transpose()?,
            })
        };
        self.keep_away(all.into_iter().map(one).collect::<Result<_>>()?)
    }

    fn keep_away(&self, all: Vec<Keep>) -> Result<()> {
        if all.is_empty() {
            return Ok(());
        }
        match self.storage.keep(all) {
            // The folder it goes with was deleted a moment ago, and so was this.
            Err(nbk_store::Error::NotFound { .. }) => Ok(()),
            kept => kept.map_err(|e| self.wrong(e)),
        }
    }

    fn waits(&self, node: &NodeId) -> Result<Option<Waits>> {
        let kept = self.storage.kept(WAITS, node.as_str());
        let kept = kept.map_err(|e| self.wrong(e))?;
        kept.map(|kept| read(kept.value)).transpose()
    }

    fn write_waits(&self, all: Vec<(NodeId, Option<Waits>)>) -> Result<()> {
        let one = |(node, waits): (NodeId, Option<Waits>)| {
            Ok(Keep {
                kind: WAITS.into(),
                key: node.to_string(),
                owner: None,
                value: waits.map(|waits| write(&waits)).transpose()?,
            })
        };
        self.keep_away(all.into_iter().map(one).collect::<Result<_>>()?)
    }

    /// Where a node is over there: the connected folder, and the way from it.
    /// `None` if it is not there, as far as anybody knows.
    fn way_there(&self, node: &NodeId) -> Result<Option<(NodeId, String)>> {
        let mut names = Vec::new();
        let mut at = node.clone();
        // As many as folders can be in each other. More would be a circle.
        for _ in 0..=crate::nodes::DEEPEST {
            let Some(known) = self.known_there(&at)? else {
                return Ok(None);
            };
            if known.root == at {
                names.reverse();
                return Ok(Some((at, names.join("/"))));
            }
            names.push(known.name);
            at = known.folder;
        }
        Ok(None)
    }

    fn there_by(&self) -> By {
        By {
            through: Some(THERE.into()),
            ..self.nobody()
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    let wrong = |e| Error::broken(format!("what is known elsewhere cannot be read: {e}"));
    serde_json::from_value(value).map_err(wrong)
}

fn write(value: &impl Serialize) -> Result<Value> {
    let wrong = |e| Error::broken(format!("what is known elsewhere cannot be written: {e}"));
    serde_json::to_value(value).map_err(wrong)
}

/// Asking the server.
impl Inner {
    /// Takes a place in the line of one connected folder.
    fn way(&self, root: &NodeId, lane: Lane) -> Result<Way> {
        Handle::current().block_on(self.way_to(root, lane))
    }

    fn lanes(&self, root: &NodeId) -> Lanes {
        let line = |places| Arc::new(Semaphore::new(places));
        let mut all = hold(&self.away.lanes);
        let lanes = all.entry(root.clone()).or_insert_with(|| Lanes {
            front: line(FRONT),
            back: line(BACK),
            light: line(LIGHT),
            heavy: line(HEAVY),
        });
        lanes.clone()
    }

    async fn way_to(&self, root: &NodeId, lane: Lane) -> Result<Way> {
        let (place, entry) = self.place(root)?;
        let busy = || Error::Unavailable {
            what: entry.name.clone(),
        };
        if place.in_trash().is_some() {
            return Err(busy());
        }
        let kind = self.drivers.get(&entry.kind)?.clone();
        let host = self.host(&entry.id, &kind, None, false);
        let node = Node {
            id: entry.id.clone(),
            kind: entry.kind.clone(),
            name: entry.name.clone(),
        };
        let lanes = self.lanes(root);
        let line = match lane {
            Lane::Front => Some(lanes.front),
            Lane::Back => Some(lanes.back),
            Lane::Held => None,
        };
        let line = match line {
            Some(line) => {
                let line = tokio::time::timeout(IN_LINE, line.acquire_owned()).await;
                Some(line.map_err(|_| busy())?.map_err(|_| busy())?)
            }
            None => None,
        };
        Ok(Way {
            root: root.clone(),
            cx: Cx::new(node, Caller::nobody(), (self.clock)(), host),
            settings: place.bag.own.clone(),
            kind,
            _line: line,
        })
    }

    /// Waits for an answer from over there, and remembers whether the server is
    /// there at all.
    fn ask_there<T>(
        &self,
        way: &Way,
        work: &Work,
        call: impl Future<Output = nbk_driver::Result<T>>,
    ) -> Result<T> {
        self.ask_long(way, work, self.patience, call)
    }

    /// The same for something that may take long.
    fn ask_long<T>(
        &self,
        way: &Way,
        work: &Work,
        patience: Duration,
        call: impl Future<Output = nbk_driver::Result<T>>,
    ) -> Result<T> {
        self.hear_back(way, work.ask(patience, &way.cx.node.name, call))
    }

    /// Remembers whether anybody gets through, going by an answer.
    fn hear_back<T>(&self, way: &Way, answer: Result<T>) -> Result<T> {
        match answer {
            Err(e) if matches!(e, Error::Unavailable { .. }) || way.is_shut(&e) => {
                self.no_way_to(&way.root, &e);
                Err(silent())
            }
            answer => {
                // Also a no is an answer.
                self.way_is_clear(&way.root);
                answer
            }
        }
    }

    /// Remembers why nobody gets through to a connected folder.
    fn no_way_to(&self, root: &NodeId, why: &Error) {
        let why = why.to_string();
        let was = hold(&self.away.trouble).insert(root.clone(), why.clone());
        if was != Some(why) {
            self.live.ring(Bell::Away(root.clone()));
        }
    }

    /// Whatever kept us out does not any more.
    fn way_is_clear(&self, root: &NodeId) {
        if hold(&self.away.trouble).remove(root).is_some() {
            self.live.ring(Bell::Away(root.clone()));
        }
    }

    /// Remembers for a while that something was removed or renamed over there.
    fn has_left(&self, root: &NodeId, at: &str) {
        /// No look takes longer.
        const WHILE: Duration = Duration::from_secs(10 * 60);
        let mut left = hold(&self.away.left);
        left.retain(|(when, ..)| when.elapsed() < WHILE);
        left.push((Instant::now(), root.clone(), at.to_owned()));
    }

    /// Why nobody gets through, in the words of whoever tried. It can name the
    /// server, so it is only for an Admin of the connected folder.
    fn trouble_away(&self, root: &NodeId) -> Option<String> {
        hold(&self.away.trouble).get(root).cloned()
    }

    /// The same for whoever asks how a connected folder is doing.
    pub fn trouble_away_for(&self, at: &Found) -> Option<String> {
        let why = self.trouble_away(&at.place.id)?;
        Some(match at.level >= Some(Level::Admin) {
            true => why,
            false => silent().to_string(),
        })
    }

    /// Numbers about a connected folder: what still has to go there, and how much is
    /// kept of what was replaced. Nothing for any other node.
    pub fn stats_away(&self, place: &Place) -> Result<Vec<Stat>> {
        if place.elsewhere.is_none() {
            return Ok(vec![]);
        }
        let mut waiting = 0;
        for kept in self
            .storage
            .kept_by(WAITS, None)
            .map_err(|e| self.wrong(e))?
        {
            let node = self.place(&stored::id(&kept.key)?);
            let its = node.is_ok_and(|(node, _)| node.is_in(&place.id));
            waiting += u64::from(its);
        }
        let stat = |id: &str, name: &str, count| Stat {
            id: id.into(),
            name: name.into(),
            count,
        };
        Ok(vec![
            stat("waiting", "Still on the way there", waiting),
            stat(
                "copies",
                "Bytes kept to take things back",
                self.copied(place)?,
            ),
        ])
    }
}

/// What everybody hears when a server does not answer. Which one it is, is only
/// for those who connected it.
fn silent() -> Error {
    Error::Unavailable {
        what: "the server that this is on".into(),
    }
}

/// What people see of it.
impl Inner {
    /// How something in a connected folder is doing. `None` for everything else.
    pub fn away(&self, place: &Place, entry: &Stored) -> Option<Away> {
        let root = place.root_away()?;
        // It is only something to show. If it cannot be read, that is found out
        // where it matters.
        let known = self.known_there(&place.id).ok().flatten();
        let waits = self.waits(&place.id).ok().flatten();
        let is_root = root.id == place.id;
        let thrown = place.in_trash().is_some();
        let done = match &known {
            Some(_) if is_root => true,
            Some(known) if thrown => known.is_folder() && waits.is_none(),
            Some(known) => {
                known.is_in_place(entry) && (place.holds_nodes || known.is_written(entry))
            }
            None => thrown,
        };
        let looked = hold(&self.away.looked).get(&place.id).copied();
        let looked = looked.or_else(|| known.as_ref().and_then(|known| known.looked));
        let why = waits.and_then(|waits| waits.why);
        let is_unread = entry.lies == Lies::Unread;
        Some(Away {
            looked: looked.filter(|_| place.holds_nodes),
            waiting: !done,
            trouble: why.or_else(|| {
                let trouble = self.trouble_away(&root.id);
                trouble.map(|_| silent().to_string())
            }),
            mark: entry.hash.clone().filter(|_| is_unread),
            no_way_back: !place.holds_nodes && !self.would_keep(root, entry),
        })
    }
}
