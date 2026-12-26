//! Which drivers there are, and calling them without trusting them.

use crate::Setup;
use nbk_core::{Error, Result};
use nbk_driver::{ActivityDef, Driver, FieldDef, Holds, Kind, Manifest, SyncWay, When};
use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

/// The field that says whose a personal record is. Drivers never see it.
pub(crate) const OWNER: &str = "_owner";
/// What the core says when contents were replaced.
pub(crate) const WROTE: &str = "_wrote";
/// What the core says when a device changed records while it was away.
pub(crate) const EDITED: &str = "_edited";
/// What the core says when changes were taken back.
pub(crate) const UNDID: &str = "_undid";
/// What the core says when a file was written on another server.
pub(crate) const CHANGED_THERE: &str = "_there";
/// The kind of a node that only leads to another one.
pub(crate) const LINK: &str = "link";

/// One kind, and who brought it.
#[derive(Clone)]
pub(crate) struct Known {
    pub driver: Arc<dyn Driver>,
    /// The ID of that driver.
    pub brought_by: String,
    /// As the driver described it.
    pub kind: Arc<Kind>,
    /// The same with what the core adds. This is what storage gets.
    pub stored: Arc<Kind>,
}

pub(crate) struct Drivers {
    pub manifests: Vec<Manifest>,
    kinds: BTreeMap<String, Known>,
    /// The kind a file becomes, by its ending.
    endings: BTreeMap<String, String>,
    link: Arc<Kind>,
}

impl Drivers {
    pub fn new(setup: &Setup) -> Result<Self> {
        let mut kinds = BTreeMap::new();
        let mut endings = BTreeMap::new();
        let mut manifests = Vec::new();
        for driver in &setup.drivers {
            let manifest = driver.manifest();
            let problems = manifest.problems();
            if !problems.is_empty() {
                let why = format!("driver {}: {}", manifest.id, problems.join(", "));
                return Err(Error::broken(why));
            }
            for kind in &manifest.kinds {
                let known = Known {
                    driver: driver.clone(),
                    brought_by: manifest.id.clone(),
                    kind: Arc::new(kind.clone()),
                    stored: Arc::new(stored(kind)),
                };
                if kind.elsewhere && driver.elsewhere().is_none() {
                    let why = format!("{} is elsewhere, and has no way there", kind.id);
                    return Err(Error::broken(why));
                }
                if kind.id == LINK || kinds.insert(kind.id.clone(), known).is_some() {
                    let why = format!("there is a kind called {} already", kind.id);
                    return Err(Error::broken(why));
                }
                for ending in kind
                    .extensions
                    .iter()
                    .filter(|_| kind.sync == SyncWay::File)
                {
                    endings.insert(ending.to_lowercase(), kind.id.clone());
                }
            }
            manifests.push(manifest);
        }
        let needed = &setup.kinds;
        for kind in [&needed.top, &needed.users, &needed.user, &needed.file] {
            if !kinds.contains_key(kind) {
                let why = format!("no driver brings the kind {kind}");
                return Err(Error::broken(why));
            }
        }
        for kind in [&needed.top, &needed.users, &needed.user] {
            if !kinds.get(kind).is_some_and(|known| known.kind.holds_nodes) {
                let why = format!("nodes have to fit in the kind {kind}");
                return Err(Error::broken(why));
            }
        }
        let link = Arc::new(Kind::file(LINK, "Link"));
        Ok(Self {
            manifests,
            kinds,
            endings,
            link,
        })
    }

    pub fn get(&self, kind: &str) -> Result<&Known> {
        let missing = || Error::unsupported(format!("no driver knows the kind {kind}"));
        self.kinds.get(kind).ok_or_else(missing)
    }

    pub fn find(&self, kind: &str) -> Option<&Known> {
        self.kinds.get(kind)
    }

    pub fn link(&self) -> Arc<Kind> {
        self.link.clone()
    }

    /// The kind a new file gets, by the ending of its name.
    pub fn by_name(&self, name: &str) -> Option<&str> {
        let (_, ending) = name.rsplit_once('.')?;
        let kind = self.endings.get(&ending.to_lowercase())?;
        Some(kind)
    }

    /// The kinds with this ID, and with this shape as far as that is known before
    /// people define anything.
    pub fn fitting(&self, id: Option<&str>, shape: Option<&str>) -> Vec<String> {
        let fits = |known: &&Known| {
            let kind = &known.kind;
            id.is_none_or(|id| kind.id == id)
                && shape.is_none_or(|shape| {
                    kind.defined_by.is_some() || kind.provides.iter().any(|p| p.shape == shape)
                })
        };
        let found = self.kinds.values().filter(fits);
        found.map(|known| known.kind.id.clone()).collect()
    }

    /// The kinds that have a shape by themselves, whatever people define.
    pub fn with_shape(&self, shape: &str) -> Vec<String> {
        let has = |known: &&Known| known.kind.provides.iter().any(|p| p.shape == shape);
        let found = self.kinds.values().filter(has);
        found.map(|known| known.kind.id.clone()).collect()
    }

    /// The kinds that sync in this way.
    pub fn of_way(&self, way: SyncWay) -> Vec<String> {
        let found = self.kinds.values().filter(|known| known.kind.sync == way);
        found.map(|known| known.kind.id.clone()).collect()
    }

    /// The kinds that have a runner like this.
    pub fn with_runners(&self, like: impl Fn(&When) -> bool) -> Vec<String> {
        let has = |known: &&Known| known.kind.runners.iter().any(|def| like(&def.when));
        let found = self.kinds.values().filter(has);
        found.map(|known| known.kind.id.clone()).collect()
    }

    /// Whether nodes of a kind do things in others.
    pub fn acts(&self, kind: &str) -> bool {
        let known = self.kinds.get(kind);
        known.is_some_and(|known| !known.kind.acts_by.is_empty())
    }

    /// The kinds that do.
    pub fn that_act(&self) -> Vec<String> {
        let all = self.kinds.keys().filter(|kind| self.acts(kind));
        all.cloned().collect()
    }

    /// The kinds that a program somewhere else stands for.
    pub fn that_dial(&self) -> Vec<String> {
        let dial = self
            .kinds
            .values()
            .filter(|known| known.kind.dials.is_some());
        dial.map(|known| known.kind.id.clone()).collect()
    }

    /// The kinds that are a folder on another server.
    pub fn elsewhere(&self) -> Vec<String> {
        let found = self.kinds.values().filter(|known| known.kind.elsewhere);
        found.map(|known| known.kind.id.clone()).collect()
    }

    /// Whether this is one of those.
    pub fn is_elsewhere(&self, kind: &str) -> bool {
        self.find(kind).is_some_and(|known| known.kind.elsewhere)
    }

    /// Whether other nodes can be in one of these.
    pub fn holds_nodes(&self, kind: &str) -> bool {
        let known = self.kinds.get(kind);
        known.is_some_and(|known| known.kind.holds_nodes)
    }

    /// Every kind that other nodes can be in.
    pub fn holders(&self) -> Vec<&str> {
        let kinds = self.kinds.iter();
        let kinds = kinds.filter(|(_, known)| known.kind.holds_nodes);
        kinds.map(|(kind, _)| kind.as_str()).collect()
    }
}

/// Adds what the core keeps next to what a driver does.
pub(crate) fn stored(kind: &Kind) -> Kind {
    let mut kind = kind.clone();
    for record in kind.records.iter_mut().filter(|r| r.personal) {
        let owner = FieldDef::new(OWNER, "Owner", Holds::User);
        record.fields.push(owner.required().indexed());
    }
    for (ours, text) in [
        (WROTE, "changed it"),
        (EDITED, "changed it"),
        (UNDID, "took a change back"),
        (
            CHANGED_THERE,
            "found a new version of it on the other server",
        ),
    ] {
        if kind.activity.iter().all(|def| def.id != ours) {
            kind.activity.push(ActivityDef::new(ours, text));
        }
    }
    crate::talks::with_talks(&mut kind);
    kind
}

/// What one call is doing right now, so that whoever waits for it can tell when
/// a driver hangs.
pub(crate) struct Work {
    start: Instant,
    /// Until when the driver has time, in milliseconds since `start`, or one of
    /// the two below.
    driver: AtomicI64,
}

const NOT_ASKED: i64 = -1;
const GAVE_UP: i64 = -2;

impl Work {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            driver: AtomicI64::new(NOT_ASKED),
        }
    }

    fn now(&self) -> i64 {
        i64::try_from(self.start.elapsed().as_millis()).unwrap_or(i64::MAX)
    }

    /// Gives up on a driver that has had all of its time and this much more. From
    /// then on, nothing this call does is saved.
    pub fn give_up(&self, more: Duration) -> bool {
        let until = self.driver.load(Ordering::Acquire);
        until >= 0
            && self.now().saturating_sub(until) > millis(more)
            && self
                .driver
                .compare_exchange(until, GAVE_UP, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }

    /// Asks a driver something and waits. Whatever the driver does wrong is an
    /// error of this call and of nothing else.
    ///
    /// The driver runs on the thread of this call. So it takes no other thread
    /// away, and may wait for the disk through its context.
    pub fn ask<T>(
        &self,
        patience: Duration,
        who: &str,
        call: impl Future<Output = nbk_driver::Result<T>>,
    ) -> Result<T> {
        let slow = || Error::Unavailable { what: who.into() };
        let until = self.now().saturating_add(millis(patience));
        let start =
            self.driver
                .compare_exchange(NOT_ASKED, until, Ordering::AcqRel, Ordering::Acquire);
        if start.is_err() {
            // Somebody gave up on an earlier question.
            return Err(slow());
        }
        let answer = catch_unwind(AssertUnwindSafe(|| {
            Handle::current().block_on(async { tokio::time::timeout(patience, call).await })
        }));
        if self.driver.swap(NOT_ASKED, Ordering::AcqRel) == GAVE_UP {
            // Nobody is waiting any more. Do not go on as if they were.
            self.driver.store(GAVE_UP, Ordering::Release);
            return Err(slow());
        }
        match answer {
            Ok(Ok(answer)) => answer.map_err(Error::from),
            Ok(Err(_)) => Err(slow()),
            Err(panic) => Err(Error::broken(format!("{who} panicked: {}", said(&*panic)))),
        }
    }
}

fn millis(time: Duration) -> i64 {
    i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
}

/// The words of a panic.
pub(crate) fn said(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<&str>().copied();
    let owned = || panic.downcast_ref::<String>().map(String::as_str);
    text.or_else(owned).unwrap_or("without a word")
}
