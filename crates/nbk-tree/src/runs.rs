//! Work that happens with nobody looking: when a runner runs, and what happens
//! with what it returns.

use crate::acting::{From, record_of};
use crate::calls::Over;
use crate::drivers::{Known, Work};
use crate::errands::Stood;
use crate::host::Eyes;
use crate::own::QUEUE;
use crate::people::Me;
use crate::{Inner, Tree, hold, stored};
use nbk_core::{Error, Level, NodeId, Result, Rev, Time};
use nbk_driver::{Arrival, Change, Cx, Outcome, Undo, Value, When};
use nbk_store::{Base, By, Changed, Save};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::watch;

/// How long a run may take, unless it runs all the time.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
/// How soon a runner runs after its node changed. Several changes at once are
/// one run.
const SOON: Time = 1000;
/// The longest pause between tries, however often something fails.
const LONGEST_PAUSE: Time = 60 * 60 * 1000;
/// How often a run that depends on the whole node is worked out again at once,
/// while others keep changing it. After that it waits like one that failed.
const FASTER: u32 = 30;
/// How long something that comes in waits for its turn at a node. Whoever brings
/// it tries again later.
const LINE: Duration = Duration::from_secs(60);
/// How many changed records to look through at a time.
const PAGE: usize = 500;
/// How often something has to fail in a row before people are told.
const STUCK: u32 = 3;

/// What writes down that a runner did something, in place of an app.
const RUNNER: char = '~';

/// One runner of one node, perhaps for one avatar, and through what they asked.
type Whose = (String, String, Option<String>, Option<String>);

#[derive(Default)]
pub(crate) struct Runs {
    /// One runner of a node never runs twice at once.
    running: Mutex<HashSet<Whose>>,
    /// Held while somebody looks for what is due.
    looking: Mutex<()>,
    /// Runners that run by the clock, all the time, or after a change.
    chores: Mutex<HashMap<(String, String), Chore>>,
    /// Runners that somebody outside gave a reason to run, by node.
    pub asked: Mutex<HashSet<(String, String)>>,
    /// Runners that failed, and when to try again.
    failed: Mutex<HashMap<Whose, Failed>>,
    /// Runs that go on beside the turns at a folder.
    beside: watch::Sender<Vec<Arc<Run>>>,
    /// Folders that have to be still, and how many want that.
    still: Mutex<HashMap<String, usize>>,
    /// Ends every run when the program ends.
    pub stop: watch::Sender<bool>,
}

#[derive(Clone, Copy)]
struct Chore {
    when: Often,
    next: Time,
}

#[derive(Clone, Copy, PartialEq)]
enum Often {
    Every(Time),
    Always,
    /// Once, because the node changed.
    Once,
}

struct Failed {
    times: u32,
    until: Time,
    why: String,
}

/// Something to run now.
struct Job {
    node: String,
    runner: String,
    user: Option<String>,
    through: Option<String>,
    /// Its number in the list of what is due, if somebody asked for it.
    number: Option<i64>,
    often: Option<Often>,
    /// What to tell it in place of its memo.
    told: Option<About>,
    /// What must not run twice at once.
    slot: Whose,
}

/// Something that only the core can tell a runner.
pub(crate) struct Told {
    pub node: String,
    pub runner: String,
    pub it: Value,
    /// Whom it runs as, if not as nobody, and through what they asked.
    pub user: Option<(String, Option<String>)>,
    /// Files that go with it, each with the place in `it` where its blob goes.
    pub files: Vec<(String, std::path::PathBuf)>,
}

/// What a run is about, for one that is not about what it did before.
enum About {
    /// Something is over, or a program somewhere else said it. With the files that
    /// belong to it.
    Said(Value, Vec<(String, std::path::PathBuf)>),
    /// Something came in. Its bytes are not saved yet.
    Came(Arrival, Arc<Vec<u8>>),
}

/// How a run went.
#[derive(PartialEq)]
enum Done {
    Ran,
    /// There is nothing to run: the node is gone, or its kind has no such
    /// runner.
    Nothing,
    /// The folder has to be still. That is no mistake of the runner, and it is
    /// asked again.
    Later,
    /// Somebody changed something it depends on. It has to work it out again.
    Faster,
}

impl Job {
    fn whose(&self) -> Whose {
        let (user, through) = (self.user.clone(), self.through.clone());
        (self.node.clone(), self.runner.clone(), user, through)
    }
}

/// What a runner is doing, for what it saves on the way.
pub(crate) struct Run {
    runner: String,
    by: By,
    /// The revision of the records when it began.
    base: Rev,
    /// The same for the contents, or when it wrote them itself.
    contents: AtomicI64,
    /// The records it saved itself, and up to when it knows them.
    seen: Mutex<HashMap<(String, String), Rev>>,
    node: nbk_driver::Node,
    caller: nbk_driver::Caller,
    /// Whoever it runs for, and what they may do, to look at again before
    /// anything is saved.
    asked: Option<(nbk_core::Caller, Level)>,
    /// For one beside the turns at a folder: set once it has to end.
    end: Option<watch::Sender<bool>>,
    /// It depends on everything in the node.
    whole: bool,
    /// Who stood behind the node when it began, by which time that was.
    stood: Option<Stood>,
}

impl Run {
    pub fn stood(&self) -> Option<Stood> {
        self.stood
    }

    fn has_to_end(&self) -> bool {
        self.end.as_ref().is_some_and(|end| *end.borrow())
    }

    /// Waits until it has to end, or forever.
    async fn ended(&self) {
        match &self.end {
            Some(end) => {
                let _ = end.subscribe().wait_for(|end| *end).await;
            }
            None => std::future::pending().await,
        }
    }
}

/// Keeps a run on the list of those that whoever wants a folder still waits for.
struct Listed<'a>(&'a Runs, Arc<Run>);

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        self.0.beside.send_modify(|all| {
            if let Some(at) = all.iter().position(|run| Arc::ptr_eq(run, &self.1)) {
                all.swap_remove(at);
            }
        });
    }
}

/// While this is there, nothing runs beside the turns at a folder.
pub(crate) struct Still<'a>(&'a Runs, String);

impl Drop for Still<'_> {
    fn drop(&mut self) {
        let mut still = hold(&self.0.still);
        if let Some(wanted) = still.get_mut(&self.1) {
            *wanted -= 1;
            if *wanted == 0 {
                still.remove(&self.1);
            }
        }
    }
}

impl Runs {
    fn pause(times: u32) -> Time {
        let pause = 1000_i64.saturating_mul(1 << times.min(12));
        pause.min(LONGEST_PAUSE)
    }

    /// Puts a run on the list, unless its folder has to be still.
    fn list(&self, run: &Arc<Run>) -> Option<Listed<'_>> {
        let still = hold(&self.still);
        if still.contains_key(&run.node.id) {
            return None;
        }
        self.beside.send_modify(|all| all.push(run.clone()));
        Some(Listed(self, run.clone()))
    }

    /// What is wrong with a node's runners, if they fail again and again.
    pub fn trouble(&self, node: &str) -> Option<String> {
        let failed = hold(&self.failed);
        let mut all = failed.iter().filter(|((n, ..), _)| n == node);
        let found = all.find(|(_, failed)| failed.times >= STUCK);
        found.map(|(_, failed)| failed.why.clone())
    }
}

/// Whether a change was made by a runner, and by which.
pub(crate) fn runner_of(by: &By) -> Option<&str> {
    by.through.as_deref()?.strip_prefix(RUNNER)
}

/// Runs beside the turns at a folder, and whoever needs it to be still.
impl Inner {
    /// Ends what runs beside the turns at the folder of a node, waits until it
    /// is gone, and lets nothing new begin until the answer is dropped. For
    /// whoever has to see a folder and its records at one moment.
    ///
    /// Whoever calls this may have the turn there or not.
    pub fn still(&self, node: &NodeId) -> Result<Still<'_>> {
        *hold(&self.runs.still).entry(node.to_string()).or_default() += 1;
        let still = Still(&self.runs, node.to_string());
        self.end_runs(|run| run.node.id == node.as_str())?;
        Ok(still)
    }

    /// Ends the runs beside of everything that is in the trash by now, and waits
    /// until they are gone.
    pub fn rest_in_trash(&self) {
        let ended = self.end_runs(|run| {
            let place = stored::id(&run.node.id).and_then(|id| self.place(&id));
            place.is_ok_and(|(place, _)| place.in_trash().is_some())
        });
        // It is in the trash either way, and such a run cannot save any more.
        if let Err(e) = ended {
            (self.trouble)(&format!("something in the trash is still at work: {e}"));
        }
    }

    fn end_runs(&self, which: impl Fn(&Run) -> bool) -> Result<()> {
        // Not under the lock, because `which` may look things up.
        let mut ending = self.runs.beside.borrow().clone();
        ending.retain(|run| which(run));
        if ending.is_empty() {
            return Ok(());
        }
        for run in &ending {
            run.end.as_ref().map(|end| end.send_replace(true));
        }
        let mut list = self.runs.beside.subscribe();
        let gone = list.wait_for(|all| {
            let is_ending = |run: &Arc<Run>| ending.iter().any(|it| Arc::ptr_eq(it, run));
            !all.iter().any(is_ending)
        });
        let wait = async { tokio::time::timeout(QUEUE, gone).await.is_ok() };
        match Handle::current().block_on(wait) {
            true => Ok(()),
            false => Err(Error::Unavailable {
                what: "a runner that does not end".into(),
            }),
        }
    }

    /// Waits for a turn at a folder, or until the run has to end.
    fn turn_beside(&self, node: &NodeId, run: &Run) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        let turn = self.turn_of(node);
        Handle::current().block_on(async {
            tokio::select! {
                // First, or it would save once more after it had to end.
                biased;
                () = run.ended() => None,
                turn = turn.lock_owned() => Some(turn),
            }
        })
    }

    /// Refuses to save over what somebody else changed since a run began. What
    /// it saved itself is no news to it. Gives the revision up to which that is
    /// certain.
    fn nothing_new(&self, run: &Run, changes: &[Change]) -> Result<Rev> {
        let node = &run.node.id;
        let now = self.storage.records(node, &nbk_driver::Query::of("", 0));
        let now = now.map_err(|e| self.wrong(e))?.rev;
        if now == run.base {
            return Ok(now);
        }
        let mut touched: HashMap<&str, HashSet<&str>> = HashMap::new();
        for (kind, id) in changes.iter().filter_map(record_of) {
            touched.entry(kind).or_default().insert(id);
        }
        let seen = hold(&run.seen);
        for (kind, ids) in touched {
            let known = |id: &str| seen.get(&(kind.to_owned(), id.to_owned()));
            let mut after = run.base;
            loop {
                let page = self.storage.changed(node, kind, after, PAGE);
                let page = page.map_err(|e| self.wrong(e))?.it;
                for moved in page.iter().filter(|moved| ids.contains(&*moved.id)) {
                    if known(&moved.id).is_none_or(|known| moved.rev > *known) {
                        return Err(Error::Conflict {
                            what: format!("{kind} {}", moved.id),
                            current: Some(moved.rev),
                        });
                    }
                }
                match page.last() {
                    Some(last) if page.len() >= PAGE => after = last.rev,
                    _ => break,
                }
            }
        }
        Ok(now)
    }
}

impl Inner {
    /// Finds every node that waits for something to happen elsewhere, and lets it
    /// look for what it missed. Once for each.
    fn find_listeners(&self) -> Result<()> {
        let kinds = self.drivers.with_runners(|when| *when == When::Elsewhere);
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let mut after: Option<(String, String)> = None;
        while !kinds.is_empty() {
            let from = after
                .as_ref()
                .map(|(kind, id)| (kind.as_str(), id.as_str()));
            let page = self.storage.of_kinds(&kinds, from, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else { break };
            after = Some((last.kind.clone(), last.id.clone()));
            for entry in &page {
                let id = stored::id(&entry.id)?;
                if !hold(&self.listening).knows(&id) {
                    self.hears_of(&id)?;
                    self.wakes_for_news(&id);
                }
            }
        }
        Ok(())
    }

    /// Something happened. Whoever waits for that hears of it soon.
    pub fn after_change_elsewhere(&self, changed: &Changed) {
        if changed.only_for.is_some() || hold(&self.listening).is_empty() {
            return;
        }
        let place = stored::id(&changed.node).and_then(|id| self.place(&id));
        let Ok((place, _)) = place else { return };
        let mut listeners = hold(&self.listening).at(&place);
        listeners.remove(&place.id);
        if let Some(own) = crate::errands::node_of(&changed.by) {
            listeners.remove(&own);
        }
        for node in listeners {
            self.wakes_for_news(&node);
        }
    }

    fn wakes_for_news(&self, node: &NodeId) {
        let Ok(entry) = self.storage.entry(node.as_str()) else {
            return;
        };
        let known = self.drivers.find(&entry.kind);
        let runners = known.into_iter().flat_map(|known| &known.kind.runners);
        let (when, next) = (Often::Once, (self.clock)() + SOON);
        for def in runners.filter(|def| def.when == When::Elsewhere) {
            let key = (node.to_string(), def.id.clone());
            let mut chores = hold(&self.runs.chores);
            // One that is waiting stays, or something that happens all the time
            // would put it off forever.
            chores.entry(key).or_insert(Chore { when, next });
        }
    }

    /// Finds every node that has something to do by the clock.
    pub fn find_chores(&self) -> Result<()> {
        self.find_listeners()?;
        let kinds = self
            .drivers
            .with_runners(|when| matches!(when, When::Every(_) | When::Always));
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let mut after: Option<(String, String)> = None;
        loop {
            let from = after
                .as_ref()
                .map(|(kind, id)| (kind.as_str(), id.as_str()));
            let page = self.storage.of_kinds(&kinds, from, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(());
            };
            after = Some((last.kind.clone(), last.id.clone()));
            for entry in &page {
                self.has_chores(&entry.id, &entry.kind);
            }
        }
    }

    fn has_chores(&self, node: &str, kind: &str) {
        let Some(known) = self.drivers.find(kind) else {
            return;
        };
        let now = (self.clock)();
        for def in &known.kind.runners {
            let when = match def.when {
                When::Every(seconds) => Often::Every(Time::from(seconds.max(1)) * 1000),
                When::Always => Often::Always,
                When::Changed | When::Asked | When::Elsewhere | When::Arrives => continue,
            };
            let mut chores = hold(&self.runs.chores);
            let known = chores.entry((node.to_owned(), def.id.clone()));
            known.or_insert(Chore { when, next: now });
        }
    }

    /// Something in a node changed, and perhaps it has a runner for that.
    pub fn after_change(&self, changed: &Changed) {
        let what = changed.what.as_str();
        if !matches!(what, "made" | "inside" | "contents") || changed.only_for.is_some() {
            return;
        }
        let Ok(entry) = self.storage.entry(&changed.node) else {
            return;
        };
        let Some(known) = self.drivers.find(&entry.kind) else {
            return;
        };
        if what == "made" {
            self.has_chores(&entry.id, &entry.kind);
        }
        let next = (self.clock)() + SOON;
        for def in &known.kind.runners {
            // What a runner did itself is no news to it, or it would never end.
            if def.when != When::Changed || runner_of(&changed.by) == Some(&def.id) {
                continue;
            }
            let when = Often::Once;
            let key = (entry.id.clone(), def.id.clone());
            hold(&self.runs.chores).insert(key, Chore { when, next });
        }
    }

    /// What should run now, and is at it already. Not what runs all the time.
    fn at_it(&self) -> Vec<Whose> {
        let chores = hold(&self.runs.chores);
        let always = |slot: &Whose| {
            let chore = chores.get(&(slot.0.clone(), slot.1.clone()));
            chore.is_some_and(|chore| chore.when == Often::Always)
        };
        let running = hold(&self.runs.running).clone();
        running.into_iter().filter(|slot| !always(slot)).collect()
    }

    /// Everything that should run now.
    fn due_now(&self) -> Result<Vec<Job>> {
        let _one = hold(&self.runs.looking);
        // From before the list is read. What is done a moment later is still on
        // it, and would run once more.
        let were_running = hold(&self.runs.running).clone();
        let now = (self.clock)();
        let mut jobs = Vec::new();
        for due in self.storage.due(now, 200).map_err(|e| self.wrong(e))? {
            jobs.push(Job {
                node: due.node,
                runner: due.runner,
                user: due.user,
                through: due.through,
                number: Some(due.number),
                often: None,
                told: None,
                slot: Whose::default(),
            });
        }
        let asked = std::mem::take(&mut *hold(&self.runs.asked));
        for ((node, runner), chore) in &mut *hold(&self.runs.chores) {
            if asked.contains(&(node.clone(), runner.clone())) {
                chore.next = now;
            }
            if chore.next <= now {
                jobs.push(Job {
                    node: node.clone(),
                    runner: runner.clone(),
                    user: None,
                    through: None,
                    number: None,
                    often: Some(chore.when),
                    told: None,
                    slot: Whose::default(),
                });
            }
        }
        // Whatever failed waits longer each time.
        let failed = hold(&self.runs.failed);
        jobs.retain(|job| {
            failed
                .get(&job.whose())
                .is_none_or(|failed| failed.until <= now)
        });
        drop(failed);
        for job in &mut jobs {
            job.slot = job.whose();
            // Runs for different people can overlap, but not in one folder.
            if self.runs_in_a_folder(job) {
                (job.slot.2, job.slot.3) = (None, None);
            }
        }
        // Whatever is running already is still due when it is done.
        let mut running = hold(&self.runs.running);
        jobs.retain(|job| !were_running.contains(&job.slot) && running.insert(job.slot.clone()));
        Ok(jobs)
    }

    fn runs_in_a_folder(&self, job: &Job) -> bool {
        job.user.is_some()
            && self
                .storage
                .entry(&job.node)
                .is_ok_and(|entry| self.is_own(&entry.kind))
    }

    /// Runs one runner and saves what it returns.
    fn run_job(&self, job: &Job) {
        // Before it runs, so that a change during the run leads to another one.
        if let Some(often) = job.often {
            let key = (job.node.clone(), job.runner.clone());
            let mut chores = hold(&self.runs.chores);
            match (often, chores.get_mut(&key)) {
                (Often::Every(time), Some(chore)) => chore.next = (self.clock)() + time,
                (Often::Once, _) => drop(chores.remove(&key)),
                _ => {}
            }
        }
        let mut tries = 0;
        let done = loop {
            match self.try_job(job) {
                Ok(Done::Faster) if tries < FASTER => tries += 1,
                Ok(Done::Faster) => {
                    let what = "a node that keeps changing".into();
                    break Err(Error::Unavailable { what });
                }
                done => break done,
            }
        };
        let now = (self.clock)();
        let whose = job.whose();
        let mut failed = hold(&self.runs.failed);
        match done {
            Ok(Done::Ran) => {
                failed.remove(&whose);
                if job.often == Some(Often::Always) {
                    let key = (job.node.clone(), job.runner.clone());
                    if let Some(chore) = hold(&self.runs.chores).get_mut(&key) {
                        chore.next = now + 1000;
                    }
                }
            }
            Ok(Done::Nothing) => {
                failed.remove(&whose);
                hold(&self.runs.chores).remove(&(job.node.clone(), job.runner.clone()));
            }
            // What somebody asked for is still on the list of what is due.
            Ok(Done::Later | Done::Faster) => {
                if let Some(when) = job.often {
                    let key = (job.node.clone(), job.runner.clone());
                    let next = now + SOON;
                    hold(&self.runs.chores).insert(key, Chore { when, next });
                }
            }
            Err(e) => {
                let times = failed.get(&whose).map_or(0, |failed| failed.times) + 1;
                if times == STUCK {
                    let (runner, node) = (&job.runner, &job.node);
                    (self.trouble)(&format!("{runner} of node {node} keeps failing: {e}"));
                }
                let until = now + Runs::pause(times);
                let why = e.to_string();
                failed.insert(whose.clone(), Failed { times, until, why });
                if job.often == Some(Often::Once) {
                    // It still has to hear about the change.
                    let (when, next) = (Often::Once, until);
                    let mut chores = hold(&self.runs.chores);
                    let key = (job.node.clone(), job.runner.clone());
                    chores.entry(key).or_insert(Chore { when, next });
                }
            }
        }
        drop(failed);
        hold(&self.runs.running).remove(&job.slot);
    }

    /// Gives something to a node that came in for it from outside. It is saved
    /// when this returns.
    pub fn arrives(&self, node: &str, arrival: &Arrival, bytes: &Arc<Vec<u8>>) -> Result<()> {
        let entry = self.storage.entry(node).map_err(|e| self.wrong(e))?;
        let kind = &self.drivers.get(&entry.kind)?.kind;
        let runner = kind.runners.iter().find(|def| def.when == When::Arrives);
        let nothing = || Error::unsupported(format!("bringing something to {}", kind.name));
        let mut job = Job {
            node: entry.id.clone(),
            runner: runner.ok_or_else(nothing)?.id.clone(),
            user: None,
            through: None,
            number: None,
            often: None,
            told: Some(About::Came(arrival.clone(), bytes.clone())),
            slot: Whose::default(),
        };
        job.slot = job.whose();
        let place = self.place(&stored::id(node)?)?.0;
        self.has_room_for_door(&place, bytes.len() as u64)?;
        let until = Instant::now() + LINE;
        let busy = || Error::Unavailable {
            what: "a node that is busy".into(),
        };
        loop {
            // One after the other, or two of a conversation would not see each
            // other.
            if !hold(&self.runs.running).insert(job.slot.clone()) {
                if Instant::now() > until {
                    return Err(busy());
                }
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            let done = self.try_job(&job);
            hold(&self.runs.running).remove(&job.slot);
            match done {
                Ok(Done::Ran) => return Ok(()),
                Ok(Done::Nothing) => return Err(Error::not_found(format!("node {node}"))),
                // Somebody changed the same thing at that moment.
                Ok(Done::Later | Done::Faster) | Err(Error::Conflict { .. })
                    if Instant::now() < until => {}
                Ok(_) => return Err(busy()),
                Err(e) => return Err(e),
            }
        }
    }

    /// Tells the driver of a node that a call there is over.
    pub fn end_call(&self, over: Over) {
        let it = match serde_json::to_value(&over.it) {
            Ok(it) => it,
            Err(e) => return (self.trouble)(&format!("a call that cannot be written: {e}")),
        };
        let told = Told {
            node: over.node.to_string(),
            runner: over.runner.clone(),
            it,
            user: None,
            files: vec![],
        };
        if let Err(e) = self.tell_runner(told) {
            self.call_over_later(over, &e);
        }
    }

    /// Runs a runner by itself, right now, with something that only the core can
    /// tell it. An error if it is busy, and whoever asked tries again.
    pub fn tell_runner(&self, told: Told) -> Result<()> {
        let (user, through) = told.user.unzip();
        let mut job = Job {
            node: told.node,
            runner: told.runner,
            user,
            through: through.flatten(),
            number: None,
            often: None,
            told: Some(About::Said(told.it, told.files)),
            slot: Whose::default(),
        };
        job.slot = job.whose();
        if !hold(&self.runs.running).insert(job.slot.clone()) {
            // Another one there was told something at the same moment.
            return Err(Error::Unavailable {
                what: "the runner".into(),
            });
        }
        let done = self.try_job(&job);
        hold(&self.runs.running).remove(&job.slot);
        done.map(drop)
    }

    fn try_job(&self, job: &Job) -> Result<Done> {
        let id = stored::id(&job.node)?;
        let (place, entry) = match self.place(&id) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => return Ok(Done::Nothing),
            Err(e) => return Err(e),
        };
        if place.in_trash().is_some() {
            // It goes on if somebody takes it out again.
            return Err(Error::refused("it is in the trash"));
        }
        let known = self.drivers.get(&entry.kind)?;
        let own = self.is_own(&entry.kind);
        let busy = || Error::Unavailable {
            what: "a node that is busy".into(),
        };
        let def = known.kind.runners.iter().find(|def| def.id == job.runner);
        let beside = own && def.is_some_and(|def| def.beside);
        // On a folder, everybody else takes turns.
        let turn = (own && !beside).then(|| self.turn_for(&id, PATIENCE).ok_or_else(busy));
        let _turn = turn.transpose()?;
        let me = match &job.user {
            None => None,
            Some(user) => self.runs_as(user, job.through.as_deref(), &place)?,
        };
        let by = By {
            user: job.user.clone(),
            through: match (&job.user, &me) {
                (Some(_), Some(me)) => me.by(None).through,
                (Some(_), None) => {
                    let through = job.through.clone();
                    through.filter(|through| !crate::later::is_no_connection(through))
                }
                (None, _) => Some(format!("{RUNNER}{}", job.runner)),
            },
            way: me.as_ref().and_then(Me::way),
            at: (self.clock)(),
            ..By::default()
        };
        let (contents, base) = self.revs_now(&job.node)?;
        let caller = match &me {
            Some(me) => self.driver_caller(me, me.level(&place).unwrap_or(Level::Read)),
            None => nbk_driver::Caller::nobody(),
        };
        let asked = me.as_ref();
        let asked = asked.map(|me| (me.caller.clone(), caller.level));
        let run = Arc::new(Run {
            runner: job.runner.clone(),
            by,
            base,
            contents: AtomicI64::new(contents),
            seen: Mutex::default(),
            end: beside.then(|| watch::Sender::new(false)),
            whole: def.is_some_and(|def| def.whole),
            // Before it reads anything.
            stood: match known.kind.acts_by.is_empty() {
                true => None,
                false => self.stood(&id)?,
            },
            node: nbk_driver::Node {
                id: entry.id.clone(),
                kind: entry.kind.clone(),
                name: entry.name.clone(),
            },
            caller,
            asked,
        });
        let _listed = match beside {
            false => None,
            true => match self.runs.list(&run) {
                None => return Ok(Done::Later),
                listed => listed,
            },
        };
        // Once more, now that whoever puts it there would find this run.
        if beside && self.place(&id)?.0.in_trash().is_some() {
            return Err(Error::refused("it is in the trash"));
        }
        let eyes = self.host_for(&job.node, known, me.as_ref(), run.clone());
        let cx = self.run_cx(&run, &eyes);
        let nothing = def.is_none() || (job.user.is_some() && me.is_none());
        let outcome = if nothing {
            // Used up, or it would be due forever.
            Outcome::default()
        } else {
            let memo = match (&job.user, &job.told) {
                (Some(_), None) => Value::Null,
                (_, told) => match told {
                    Some(About::Said(told, files)) => {
                        let mut told = told.clone();
                        for (place, file) in files {
                            let file = std::fs::File::open(file).map_err(|e| {
                                Error::broken(format!("a file that goes with this: {e}"))
                            })?;
                            let mut file = std::io::BufReader::new(file);
                            let held = self.storage.put_blob("left by jobs", &mut file);
                            let held = held.map_err(|e| self.wrong(e))?;
                            if let Some(place) = told.pointer_mut(place) {
                                *place = serde_json::to_value(held.blob())
                                    .map_err(|e| Error::broken(e.to_string()))?;
                            }
                            eyes.hold(held);
                        }
                        told
                    }
                    Some(About::Came(arrival, bytes)) => {
                        let mut bytes = bytes.as_slice();
                        let held = self.storage.put_blob("messages", &mut bytes);
                        let held = held.map_err(|e| self.wrong(e))?;
                        let arrival = Arrival {
                            blob: held.blob().id.clone(),
                            ..arrival.clone()
                        };
                        eyes.hold(held);
                        let told = serde_json::to_value(arrival);
                        told.map_err(|e| Error::broken(e.to_string()))?
                    }
                    None => {
                        let memo = self.storage.memo(&job.node, &job.runner);
                        memo.map_err(|e| self.wrong(e))?
                    }
                },
            };
            let patience = match job.often {
                Some(Often::Always) => Duration::from_secs(u64::from(u32::MAX)),
                _ => PATIENCE,
            };
            let mut stop = self.runs.stop.subscribe();
            let running = known.driver.run(&cx, &job.runner, memo);
            let until_the_end = async {
                tokio::select! {
                    done = running => done,
                    _ = stop.wait_for(|stop| *stop) => Err(nbk_driver::Error::Unavailable {
                        what: "the program".into(),
                    }),
                    () = run.ended() => Err(nbk_driver::Error::Unavailable {
                        what: "a folder that has to be still".into(),
                    }),
                }
            };
            match Work::new().ask(patience, &known.kind.name, until_the_end) {
                Err(_) if run.has_to_end() => return Ok(Done::Later),
                done => done?,
            }
        };
        if nothing && job.number.is_none() {
            return Ok(Done::Nothing);
        }
        let saved = self.save_run(&id, known, &eyes, &cx, &run, outcome, job.number);
        if saved.is_err() && run.has_to_end() {
            return Ok(Done::Later);
        }
        if run.whole && matches!(saved, Err(Error::Conflict { .. })) {
            return Ok(Done::Faster);
        }
        if own && !beside {
            match &saved {
                Ok(()) => self.measure_quietly(&id),
                Err(_) => self.settle_quietly(&id, None),
            }
        }
        saved?;
        Ok(if nothing { Done::Nothing } else { Done::Ran })
    }

    /// The person a run was asked for, if they can still open the node. If they
    /// asked through an AI, it runs with what that may do, as long as it works.
    fn runs_as(
        &self,
        user: &str,
        through: Option<&str>,
        place: &crate::place::Place,
    ) -> Result<Option<Me>> {
        match self.myself(&stored::id(user)?, through) {
            Ok(me) => Ok(Some(me).filter(|me| me.sees(place))),
            Err(Error::SignedOut) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Saves what a runner returned, at the end or on the way.
    #[allow(clippy::too_many_arguments, reason = "a run has as many parts")]
    fn save_run(
        &self,
        id: &NodeId,
        known: &Known,
        eyes: &Arc<Eyes>,
        cx: &Cx,
        run: &Arc<Run>,
        outcome: Outcome,
        number: Option<i64>,
    ) -> Result<()> {
        // Whoever works on the folder must not find the records changed. The run
        // may be over by now and only this left of it, so it is listed again.
        let _listed = run.end.as_ref().map(|_| {
            let runs = &self.runs;
            runs.beside.send_modify(|all| all.push(run.clone()));
            Listed(runs, run.clone())
        });
        let _turn = match &run.end {
            None => None,
            Some(_) => {
                let ended = || Error::Unavailable {
                    what: "a folder that has to be still".into(),
                };
                Some(self.turn_beside(id, run).ok_or_else(ended)?)
            }
        };
        let work = Work::new();
        let (place, entry) = self.place(id)?;
        let kind = self.kind_of(&place, &entry)?;
        let vetted = self.vet(cx, eyes, known, &kind, outcome, From::Driver, &work)?;
        let tell = self.tells(None, &place, &cx.node, known, &kind, &vetted.notices, &work)?;
        let users: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
        let by = By {
            // If the program dies right after this, the run is repeated and
            // changes nothing.
            request: number.map(|number| crate::errands::woken(&run.by, number)),
            ..run.by.clone()
        };
        let nobody = run.by.user.is_none();
        let writes = |c: &nbk_driver::Change| matches!(c, nbk_driver::Change::Contents(_));
        let writes = vetted.outcome.changes.iter().any(writes);
        let base = if writes {
            Base::Touched(run.contents.load(Ordering::Acquire))
        } else if run.whole {
            Base::Whole(run.base)
        } else {
            // It may have taken long, and does not depend on everything.
            Base::Touched(self.nothing_new(run, &vetted.outcome.changes)?)
        };
        let touched = vetted.outcome.changes.iter().filter_map(record_of);
        let touched: Vec<_> = touched
            .map(|(kind, id)| (kind.to_owned(), id.to_owned()))
            .collect();
        // A run may take minutes. Whoever it is for may have less by now, and then
        // it is tried again with that.
        let along = self.along();
        if let Some((caller, level)) = &run.asked {
            let now = self.again(&self.me(caller)?, id, *level)?.1;
            if now.place.in_trash().is_some() {
                return Err(Error::refused("it is in the trash"));
            }
        }
        let saved = self.storage.save(Save {
            node: id.to_string(),
            kind: vetted.kind,
            by,
            base,
            runner: nobody.then(|| run.runner.clone()),
            woken: number.map(|number| (run.runner.clone(), number)),
            outcome: vetted.outcome,
            blobs: eyes.held(),
            tell,
            only_for: run.by.user.clone().filter(|_| vetted.personal),
            // It may have told another server.
            undo: Undo::Never,
            needs: None,
        });
        drop(along);
        let saved = saved.map_err(|e| self.wrong(e))?;
        if writes {
            run.contents.store(saved.rev, Ordering::Release);
        }
        hold(&run.seen).extend(touched.into_iter().map(|key| (key, saved.rev)));
        self.tell();
        self.live.told(users);
        Ok(())
    }

    /// Saves something in the middle of a run.
    pub fn save_halfway(&self, eyes: &Arc<Eyes>, run: &Arc<Run>, outcome: Outcome) -> Result<()> {
        if run.whole {
            let why = "a runner that depends on the whole node saves only at its end";
            return Err(Error::broken(why));
        }
        let id = stored::id(&run.node.id)?;
        let known = self.drivers.get(&run.node.kind)?;
        let cx = self.run_cx(run, eyes);
        self.save_run(&id, known, eyes, &cx, run, outcome, None)
    }

    fn run_cx(&self, run: &Run, eyes: &Arc<Eyes>) -> Cx {
        let (node, caller) = (run.node.clone(), run.caller.clone());
        Cx::new(node, caller, (self.clock)(), eyes.clone())
    }
}

/// Ends every run when nobody looks after the tree any more.
struct UntilTheEnd(Tree);

impl Drop for UntilTheEnd {
    fn drop(&mut self) {
        self.0.0.runs.stop.send_replace(true);
    }
}

impl Tree {
    /// Does what has to happen with nobody asking, for as long as the program
    /// runs: runners, and small upkeep. Start it once, next to the doors. When it
    /// is dropped, every run is cut off, wherever it is.
    pub async fn tend(&self) {
        let _end = UntilTheEnd(self.clone());
        self.0.runs.stop.send_replace(false);
        let found = self.wait(|tree, _| tree.find_chores()).await;
        if let Err(e) = found {
            (self.0.trouble)(&format!("runners could not be found: {e}"));
        }
        // Next to everything else, because it can take long.
        let tree = self.0.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = tree.settle_all() {
                (tree.trouble)(&format!("folders could not be settled: {e}"));
            }
        });
        for second in 1_u64.. {
            // Nothing works without it, and it would all be tried every second.
            if self.wait_for_the_disk().await {
                tokio::time::sleep(Duration::from_millis(1000)).await;
                continue;
            }
            let jobs = self.wait(|tree, _| tree.due_now()).await;
            for job in jobs.unwrap_or_default() {
                let tree = self.0.clone();
                tokio::task::spawn_blocking(move || tree.run_job(&job));
            }
            self.tend_calls().await;
            self.carry_on().await;
            // Each time, or a folder that somebody has open waits for longer than it
            // should, most of all where one round of this takes more than a second.
            self.go_around().await;
            self.keep_tidy(second).await;
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
    }

    /// Does everything that is due right now, once, and waits for it. For tests,
    /// which cannot wait for a clock.
    pub async fn tend_once(&self) -> Result<()> {
        self.0.runs.stop.send_replace(false);
        self.wait(|tree, _| tree.find_chores()).await?;
        // From another time, when somebody did not wait for the end.
        let before = self.0.at_it();
        let end = tokio::time::Instant::now() + Duration::from_secs(30);
        let at_it = |slot: &Whose| hold(&self.0.runs.running).contains(slot);
        for slot in &before {
            while at_it(slot) && tokio::time::Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        let mut jobs = tokio::task::JoinSet::new();
        for job in self.wait(|tree, _| tree.due_now()).await? {
            let tree = self.0.clone();
            jobs.spawn_blocking(move || tree.run_job(&job));
        }
        self.wait(|tree, _| {
            tree.sweep_calls();
            tree.calls_over()
                .into_iter()
                .for_each(|over| tree.end_call(over));
            Ok(())
        })
        .await?;
        while jobs.join_next().await.is_some() {}
        Ok(())
    }
}
