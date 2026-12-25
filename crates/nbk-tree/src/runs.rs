//! Work that happens with nobody looking: when a runner runs, and what happens
//! with what it returns.

use crate::acting::From;
use crate::drivers::{Known, Work};
use crate::host::Eyes;
use crate::people::Me;
use crate::{Inner, Tree, hold, stored};
use nbk_core::{Error, Level, NodeId, Result, Time};
use nbk_driver::{Cx, Outcome, Undo, Value, When};
use nbk_store::{Base, By, Changed, Save};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use tokio::sync::watch;

/// How long a run may take, unless it runs all the time.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
/// How soon a runner runs after its node changed. Several changes at once are
/// one run.
const SOON: Time = 1000;
/// The longest pause between tries, however often something fails.
const LONGEST_PAUSE: Time = 60 * 60 * 1000;
/// How often something has to fail in a row before people are told.
const STUCK: u32 = 3;

/// What writes down that a runner did something, in place of an app.
const RUNNER: char = '~';

/// One runner of one node, perhaps for one user, and through what they asked.
type Whose = (String, String, Option<String>, Option<String>);

#[derive(Default)]
pub(crate) struct Runs {
    /// One runner of a node never runs twice at once.
    running: Mutex<HashSet<Whose>>,
    /// Runners that run by the clock, all the time, or after a change.
    chores: Mutex<HashMap<(String, String), Chore>>,
    /// Runners that failed, and when to try again.
    failed: Mutex<HashMap<Whose, Failed>>,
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
    /// What it has seen, and what it saved itself.
    base: AtomicI64,
    node: nbk_driver::Node,
    caller: nbk_driver::Caller,
    /// Whoever it runs for, and what they may do, to look at again before
    /// anything is saved.
    asked: Option<(nbk_core::Caller, Level)>,
}

impl Runs {
    fn pause(times: u32) -> Time {
        let pause = 1000_i64.saturating_mul(1 << times.min(12));
        pause.min(LONGEST_PAUSE)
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

impl Inner {
    /// Finds every node that has something to do by the clock.
    pub fn find_chores(&self) -> Result<()> {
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
                When::Changed | When::Asked => continue,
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

    /// Everything that should run now.
    fn due_now(&self) -> Result<Vec<Job>> {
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
            });
        }
        for ((node, runner), chore) in &*hold(&self.runs.chores) {
            if chore.next <= now {
                jobs.push(Job {
                    node: node.clone(),
                    runner: runner.clone(),
                    user: None,
                    through: None,
                    number: None,
                    often: Some(chore.when),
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
        // Whatever is running already is still due when it is done.
        let mut running = hold(&self.runs.running);
        jobs.retain(|job| running.insert(job.whose()));
        Ok(jobs)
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
        let done = self.try_job(job);
        let now = (self.clock)();
        let whose = job.whose();
        let mut failed = hold(&self.runs.failed);
        match done {
            Ok(true) => {
                failed.remove(&whose);
                if job.often == Some(Often::Always) {
                    let key = (job.node.clone(), job.runner.clone());
                    if let Some(chore) = hold(&self.runs.chores).get_mut(&key) {
                        chore.next = now + 1000;
                    }
                }
            }
            // There is nothing to run any more.
            Ok(false) => {
                failed.remove(&whose);
                hold(&self.runs.chores).remove(&(job.node.clone(), job.runner.clone()));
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
        hold(&self.runs.running).remove(&whose);
    }

    /// `false` if there is nothing to run: the node is gone, or its kind has no
    /// such runner.
    fn try_job(&self, job: &Job) -> Result<bool> {
        let id = stored::id(&job.node)?;
        let (place, entry) = match self.place(&id) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => return Ok(false),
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
        // On a folder, everybody takes turns.
        let turn = own.then(|| self.turn_for(&id, PATIENCE).ok_or_else(busy));
        let _turn = turn.transpose()?;
        let def = known.kind.runners.iter().find(|def| def.id == job.runner);
        let me = match &job.user {
            None => None,
            Some(user) => self.runs_as(user, job.through.as_deref(), &place)?,
        };
        let by = By {
            user: job.user.clone(),
            through: match job.user {
                Some(_) => job.through.clone(),
                None => Some(format!("{RUNNER}{}", job.runner)),
            },
            at: (self.clock)(),
            ..By::default()
        };
        let base = self
            .storage
            .records(&job.node, &nbk_driver::Query::of("", 0));
        let caller = match &me {
            Some(me) => self.driver_caller(me, me.level(&place).unwrap_or(Level::Read)),
            None => nbk_driver::Caller::nobody(),
        };
        let asked = me.as_ref();
        let asked = asked.map(|me| (me.caller.clone(), caller.level));
        let run = Arc::new(Run {
            runner: job.runner.clone(),
            by,
            base: AtomicI64::new(base.map_err(|e| self.wrong(e))?.rev),
            node: nbk_driver::Node {
                id: entry.id.clone(),
                kind: entry.kind.clone(),
                name: entry.name.clone(),
            },
            caller,
            asked,
        });
        let eyes = self.host_for(&job.node, known, me.as_ref(), run.clone());
        let cx = self.run_cx(&run, &eyes);
        let nothing = def.is_none() || (job.user.is_some() && me.is_none());
        let outcome = if nothing {
            // Used up, or it would be due forever.
            Outcome::default()
        } else {
            let memo = match job.user {
                Some(_) => Value::Null,
                None => {
                    let memo = self.storage.memo(&job.node, &job.runner);
                    memo.map_err(|e| self.wrong(e))?
                }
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
                }
            };
            Work::new().ask(patience, &known.kind.name, until_the_end)?
        };
        if nothing && job.number.is_none() {
            return Ok(false);
        }
        let saved = self.save_run(&id, known, &eyes, &cx, &run, outcome, job.number);
        if own {
            match &saved {
                Ok(()) => self.measure_quietly(&id),
                Err(_) => self.settle_quietly(&id, None),
            }
        }
        saved?;
        Ok(!nothing)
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
        run: &Run,
        outcome: Outcome,
        number: Option<i64>,
    ) -> Result<()> {
        let work = Work::new();
        let (place, entry) = self.place(id)?;
        let kind = self.kind_of(&place, &entry)?;
        let vetted = self.vet(cx, eyes, known, &kind, outcome, From::Driver, &work)?;
        let tell = self.tells(None, &place, &cx.node, known, &kind, &vetted.notices, &work)?;
        let users: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
        let by = By {
            // If the program dies right after this, the run is repeated and
            // changes nothing.
            request: number.map(|number| format!("wake-{number}")),
            ..run.by.clone()
        };
        let nobody = run.by.user.is_none();
        let writes = |c: &nbk_driver::Change| matches!(c, nbk_driver::Change::Contents(_));
        let base = if vetted.outcome.changes.iter().any(writes) {
            entry.rev
        } else {
            run.base.load(Ordering::Acquire)
        };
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
            // It may have taken long, and does not depend on everything.
            base: Base::Touched(base),
            runner: nobody.then(|| run.runner.clone()),
            woken: number,
            outcome: vetted.outcome,
            blobs: eyes.held(),
            tell,
            only_for: run.by.user.clone().filter(|_| vetted.personal),
            // It may have told another server.
            undo: Undo::Never,
        });
        drop(along);
        let saved = saved.map_err(|e| self.wrong(e))?;
        run.base.fetch_max(saved.rev, Ordering::AcqRel);
        self.tell();
        self.live.told(users);
        Ok(())
    }

    /// Saves something in the middle of a run.
    pub fn save_halfway(&self, eyes: &Arc<Eyes>, run: &Run, outcome: Outcome) -> Result<()> {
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
            let jobs = self.wait(|tree, _| tree.due_now()).await;
            for job in jobs.unwrap_or_default() {
                let tree = self.0.clone();
                tokio::task::spawn_blocking(move || tree.run_job(&job));
            }
            self.keep_tidy(second).await;
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
    }

    /// Does everything that is due right now, once, and waits for it. For tests,
    /// which cannot wait for a clock.
    pub async fn tend_once(&self) -> Result<()> {
        self.0.runs.stop.send_replace(false);
        self.wait(|tree, _| tree.find_chores()).await?;
        let mut jobs = tokio::task::JoinSet::new();
        for job in self.wait(|tree, _| tree.due_now()).await? {
            let tree = self.0.clone();
            jobs.spawn_blocking(move || tree.run_job(&job));
        }
        while jobs.join_next().await.is_some() {}
        Ok(())
    }
}
