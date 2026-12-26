//! The device: what it is made of, and who does the work.

use crate::about::Out;
use crate::cache::Cache;
use crate::clash::Here;
use crate::db::{Db, Tx, all, id, one};
use crate::folder::disk::{Disk, ThisDisk};
use crate::folder::own::OwnWay;
use crate::folder::{self, Tended};
use crate::server::Server;
use crate::status::Moving;
use crate::waiting::{self, Slot};
use crate::{Error, Heard, Result, about, hold};
use nbk_core::{NodeId, Time};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::Duration;

/// What a device is told when it starts.
#[derive(Debug, Clone)]
pub struct Settings {
    /// What people call this device, such as "Sam's MacBook". It is in the name
    /// of a second version.
    pub name: String,
    /// The most room for what was opened, in bytes. What is always synced, and
    /// what the server does not have yet, is not counted against it. Null for no
    /// limit.
    pub room: Option<u64>,
    /// How much of a large file is sent at once. After a cut, at most this much
    /// is sent again.
    pub part: u64,
    /// The kind of node that is an ordinary folder, and an ordinary file.
    pub folder: String,
    /// See [`folder`](Settings::folder).
    pub file: String,
    /// How often to look at a connected folder if nobody says that something
    /// changed there.
    pub look_often: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: "another device".into(),
            room: None,
            part: 4 * 1024 * 1024,
            folder: "folder".into(),
            file: "file".into(),
            look_often: Duration::from_secs(10),
        }
    }
}

/// The clocks of a device.
pub trait Clock: Send + Sync {
    /// The time of day, which people and other computers can change. Only ever
    /// shown, and never used to decide something.
    fn now(&self) -> Time;
    /// How long this program has been running. Never goes back.
    fn running(&self) -> Duration;
}

/// The clocks of this computer.
pub(crate) struct ThisClock(std::time::Instant);

impl Clock for ThisClock {
    fn now(&self) -> Time {
        let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
        since.map_or(0, |since| since.as_millis() as Time)
    }
    fn running(&self) -> Duration {
        self.0.elapsed()
    }
}

/// What a device holds, and what keeps it in step with the server.
///
/// Reading and changing always works at once, with or without a connection.
/// Everything else is work, which happens in [`step`](Device::step). An app
/// calls [`start`](Device::start) once and forgets about it.
#[derive(Clone)]
pub struct Device {
    pub(crate) it: Arc<Inner>,
}

pub(crate) struct Inner {
    pub server: Arc<dyn Server>,
    pub db: Db,
    pub cache: Cache,
    /// The folder with all of this.
    pub place: PathBuf,
    pub disk: Arc<dyn Disk>,
    pub folders: Mutex<HashMap<i64, Tended>>,
    /// What looks after folders that are not ours to look into.
    pub ways: Mutex<Vec<Arc<dyn OwnWay>>>,
    pub clock: Arc<dyn Clock>,
    pub settings: Settings,
    /// Taken for reading while contents are stored and not yet written down, and
    /// for writing while some are cleared.
    pub storing: RwLock<()>,
    live: Mutex<Live>,
    bell: Condvar,
    listeners: Mutex<Vec<Sender<Heard>>>,
}

/// What is only true while the program runs.
#[derive(Default)]
pub(crate) struct Live {
    /// Whether the server answered the last time.
    pub online: bool,
    /// Whether it said that we are signed out or cut off. Nothing is shown then.
    pub out: Out,
    /// Whether it told us who we are since the program started. Before that,
    /// nothing is asked or sent, because it could be in somebody else's name.
    pub sure: bool,
    /// How often in a row it did not.
    silent: u32,
    /// Do not ask it again before this.
    ask_at: Duration,
    /// How often there was a reason to ask what happened on the server, and up to
    /// which of those we did.
    nudges: u64,
    asked: u64,
    heard: u64,
    /// When we last did.
    heard_at: Duration,
    /// Nobody tells us, because this server cannot.
    asks: bool,
    /// What is being worked on.
    pub busy: HashSet<Job>,
    sending: HashMap<i64, Vec<Slot>>,
    /// Something on its way may move more than itself.
    alone: bool,
    /// What did not work, how often, and when to try again.
    later: HashMap<Job, (u32, Duration)>,
    /// What is being transferred.
    pub moving: BTreeMap<u64, Moving>,
    /// When to try again what the server did not take.
    pub unstick_at: Duration,
    /// When to look for contents that nothing needs any more.
    pub clear_at: Duration,
    pub stop: bool,
    /// Somebody is signing out on this very device.
    leaves: bool,
}

/// One piece of work.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Job {
    /// Hear what happened on the server.
    CatchUp,
    /// Look at everything again, because access may have changed.
    Again,
    /// Send a change, by its number.
    Send(i64),
    /// Bring a folder on this computer in step.
    Tend(i64),
    /// Something about one node: `check`, `look`, `kind`, `records`, `compare` or
    /// `fetch`.
    Node(&'static str, NodeId),
}

/// How often to ask what happened on the server if nothing says that something
/// did.
const LISTEN: Duration = Duration::from_secs(60);
/// The same if the server has no way to say so.
const ASK: Duration = Duration::from_secs(5);

/// What there is to do about nodes, in the order that it matters.
const TODO: [&str; 6] = ["check", "look", "kind", "records", "compare", "fetch"];

/// What came of a [`step`](Device::step).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Something was done, and there may be more.
    Did,
    /// There is nothing to do right now. With a time, there will be then.
    Idle(Option<Duration>),
}

impl Device {
    /// Opens what a device holds, in a folder of its own. Makes it if this is the
    /// first time.
    ///
    /// Every person needs a folder of their own, because it holds what they can
    /// open. If the server says that somebody else is signed in, nothing in it is
    /// shown or sent.
    pub fn open(folder: &Path, server: Arc<dyn Server>, settings: Settings) -> Result<Self> {
        let clock = Arc::new(ThisClock(std::time::Instant::now()));
        Self::open_with(folder, server, settings, clock)
    }

    /// The same with other clocks.
    pub fn open_with(
        folder: &Path,
        server: Arc<dyn Server>,
        settings: Settings,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        Self::open_on(folder, server, Arc::new(ThisDisk), settings, clock)
    }

    /// The same, with another disk for the real folders.
    pub fn open_on(
        folder: &Path,
        server: Arc<dyn Server>,
        disk: Arc<dyn Disk>,
        settings: Settings,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, &e))?;
        for_its_owner(folder)?;
        // Its name has to be safe from losing power too.
        folder.parent().map_or(Ok(()), crate::cache::flush_folder)?;
        let db = Db::open(folder)?;
        // If the program ended before everything was gone, the first piece of work goes
        // on with that.
        let out = db.read(about::out)?;
        let cache = Cache::open(&folder.join("contents"))?;
        let it = Inner {
            server,
            db,
            cache,
            place: folder.to_owned(),
            disk,
            folders: Mutex::default(),
            ways: Mutex::default(),
            clock,
            settings,
            storing: RwLock::default(),
            live: Mutex::new(Live {
                nudges: 1,
                out,
                ..Live::default()
            }),
            bell: Condvar::new(),
            listeners: Mutex::default(),
        };
        it.throw_out_strays()?;
        // What somebody gave us and never used waits for a day, as on the server.
        // Not while the program runs, because clocks jump.
        let day_ago = it.clock.now() - 24 * 60 * 60 * 1000;
        it.note(|tx| crate::db::run(tx, "DELETE FROM handed WHERE at < ?1", &[&day_ago]))?;
        // Whatever the server did not take may be fine by now.
        it.note(|tx| {
            crate::db::run(tx, "UPDATE waiting SET stuck = NULL", &[])?;
            Ok(())
        })?;
        for root in it.db.read(folder::roots)? {
            let new = Tended {
                put: true,
                own: root.own.is_some().then(|| root.node.clone()),
                ..Tended::default()
            };
            it.tended().insert(root.id, new);
        }
        Ok(Self { it: Arc::new(it) })
    }

    /// Starts working in the background, on this many threads, until the device is
    /// [stopped](Device::stop). One more listens to the server.
    pub fn start(&self, threads: usize) -> Vec<std::thread::JoinHandle<()>> {
        let worker = |_| {
            let device = self.clone();
            std::thread::spawn(move || device.work())
        };
        let mut all: Vec<_> = (0..threads.max(1)).map(worker).collect();
        let device = self.clone();
        all.push(std::thread::spawn(move || device.listen()));
        self.it.server.shelf(Some(self.shelf()));
        all
    }

    /// Ends what [`start`](Device::start) started, after the piece of work that is
    /// going on. Nothing is lost by ending the program instead.
    pub fn stop(&self) {
        self.it.live().stop = true;
        self.it.bell.notify_all();
        self.it.server.shelf(None);
    }

    /// Somebody is about to sign out here. Call it before the server hears of it.
    ///
    /// To the server a key that was signed out is as over as one that somebody cut off,
    /// and it says the same about both. Only this device knows that nobody took anything
    /// away. So whatever is still being asked finds that nobody is signed in, and
    /// everything stays for when they are back. Ends the work as
    /// [`stop`](Device::stop) does.
    pub fn sign_out(&self) {
        self.it.live().leaves = true;
        self.stop();
    }

    fn work(&self) {
        loop {
            if self.it.live().stop {
                return;
            }
            let wait = match self.step() {
                Ok(Step::Did) => continue,
                Ok(Step::Idle(wait)) => wait.unwrap_or(Duration::from_secs(60)),
                Err(e) => {
                    self.it.tell(Heard::Trouble(e));
                    Duration::from_secs(5)
                }
            };
            let live = self.it.live();
            if !live.stop {
                let _ = self.it.bell.wait_timeout(live, wait);
            }
        }
    }

    /// Listens to the server, so that what others do shows up at once.
    fn listen(&self) {
        while !self.it.live().stop {
            let after = self.it.db.read(about::last).ok().flatten();
            let watch = nbk_core::op::Watch { on: vec![], after };
            let events = self.it.server.watch(watch);
            let cannot = matches!(events, Err(nbk_core::Error::Unsupported { .. }));
            if std::mem::replace(&mut self.it.live().asks, cannot) != cannot {
                self.it.bell.notify_all();
            }
            if let Ok(events) = events {
                // Whatever happened while nobody listened.
                self.nudge();
                for event in events {
                    if self.it.live().stop {
                        return;
                    }
                    let Some(event) = event else { continue };
                    match event {
                        nbk_core::Event::Changed { .. } => self.nudge(),
                        nbk_core::Event::Access | nbk_core::Event::Behind => {
                            let _ = self.it.note(|tx| about::set_again(tx, true));
                            self.nudge();
                        }
                        nbk_core::Event::Notice { it } => self.it.tell(Heard::Notice(it)),
                        nbk_core::Event::Here { .. }
                        | nbk_core::Event::Live { .. }
                        | nbk_core::Event::Call { .. }
                        | nbk_core::Event::Program { .. }
                        | nbk_core::Event::Away { .. }
                        | nbk_core::Event::Job { .. }
                        | nbk_core::Event::People
                        | nbk_core::Event::Choices => {}
                    }
                }
            }
            let live = self.it.live();
            if !live.stop {
                let _ = self.it.bell.wait_timeout(live, Duration::from_secs(5));
            }
        }
    }

    /// Something may have happened on the server, or the network is back. Asks
    /// now and does not wait for the next time.
    pub fn nudge(&self) {
        let mut live = self.it.live();
        live.nudges += 1;
        live.ask_at = Duration::ZERO;
        drop(live);
        self.it.bell.notify_all();
    }

    /// Stops all traffic, or lets it go on. What is changed meanwhile waits.
    pub fn pause(&self, on: bool) -> Result<()> {
        self.it.save(|tx| about::set_paused(tx, on))?;
        self.nudge();
        Ok(())
    }

    /// Tells what happens on this device, from now on.
    pub fn hear(&self) -> Receiver<Heard> {
        let (to, from) = channel();
        hold(&self.it.listeners).push(to);
        from
    }

    /// Does one piece of work, if there is one. An app uses
    /// [`start`](Device::start), which calls this over and over.
    pub fn step(&self) -> Result<Step> {
        let job = match self.it.next()? {
            Ok(job) => job,
            Err(wait) => return Ok(Step::Idle(wait)),
        };
        let done = self.it.work_on(&job);
        #[cfg(test)]
        crate::tests::faults::trace(&job, &done);
        self.it.finished(job, done)?;
        self.it.forget_if_cut_off()?;
        // Another thread may have waited for this one.
        self.it.bell.notify_all();
        Ok(Step::Did)
    }
}

impl Live {
    /// Everything that did not work may be tried now.
    pub fn forget_failures(&mut self) {
        self.later.clear();
    }
}

impl Inner {
    pub fn live(&self) -> MutexGuard<'_, Live> {
        hold(&self.live)
    }

    /// Wakes whoever waits for work.
    pub fn ring(&self) {
        self.bell.notify_all();
    }

    /// Tells everybody who listens.
    pub fn tell(&self, what: Heard) {
        hold(&self.listeners).retain(|to| to.send(what.clone()).is_ok());
    }

    /// See [`Db::save`].
    pub fn save<T>(&self, work: impl FnOnce(&Tx<'_>) -> Result<T>) -> Result<T> {
        let (done, touched) = self.db.save(work)?;
        self.stir(&touched);
        touched
            .into_iter()
            .for_each(|it| self.tell(Heard::Node(it)));
        Ok(done)
    }

    /// See [`Db::note`].
    pub fn note<T>(&self, work: impl FnOnce(&Tx<'_>) -> Result<T>) -> Result<T> {
        let (done, touched) = self.db.note(work)?;
        self.stir(&touched);
        touched
            .into_iter()
            .for_each(|it| self.tell(Heard::Node(it)));
        Ok(done)
    }

    pub fn here(&self) -> Here {
        Here {
            device: self.settings.name.clone(),
            now: self.clock.now(),
        }
    }

    /// Takes the next piece of work, or says how long there is none.
    fn next(&self) -> Result<std::result::Result<Job, Option<Duration>>> {
        let now = self.clock.running();
        let mut guard = self.live();
        let live = &mut *guard;
        let (paused, again) = self
            .db
            .read(|c| Ok((about::paused(c)?, about::again(c)?)))?;
        if paused {
            return Ok(Err(None));
        }
        let unsure = live.out != Out::No || !live.sure;
        // Folders on this computer do not need a connection. They rest while nobody
        // is signed in.
        let mut soonest: Option<Duration> = None;
        let tended = self.tended();
        let is_own = |job: &&Job| match job {
            Job::Tend(id) => tended.get(id).is_some_and(|one| one.own.is_some()),
            _ => false,
        };
        let enough = live.busy.iter().filter(is_own).count() >= folder::own::AT_ONCE;
        for (id, one) in tended.iter().filter(|_| live.out == Out::No) {
            if enough && one.own.is_some() {
                // Whoever is done wakes the others.
                continue;
            }
            let job = Job::Tend(*id);
            let at = live.later.get(&job).map_or(Duration::ZERO, |(_, at)| *at);
            let at = at.max(if one.put { one.rest } else { one.look_at });
            if live.busy.contains(&job) {
                continue;
            }
            if at <= now {
                live.busy.insert(job.clone());
                return Ok(Ok(job));
            }
            soonest = Some(soonest.map_or(at, |s| s.min(at)));
        }
        drop(tended);
        if !live.online && now < live.ask_at {
            let at = soonest.map_or(live.ask_at, |at| at.min(live.ask_at));
            return Ok(Err(Some(at.saturating_sub(now))));
        }
        // Also now and then for no reason, in case nobody tells us.
        let ask_at = live.heard_at + if live.asks { ASK } else { LISTEN };
        let late = now >= ask_at || unsure;
        let behind = live.heard < live.nudges || !live.online || late;
        // What did not work is not tried again at once. Otherwise everybody's devices
        // would keep a server that is in trouble from ever getting well.
        let waits = |soonest: &mut Option<Duration>, live: &Live, job: &Job| {
            let at = live.later.get(job).map(|(_, at)| *at);
            let Some(at) = at.filter(|at| *at > now) else {
                return false;
            };
            *soonest = Some(soonest.map_or(at, |s| s.min(at)));
            true
        };
        if behind && !live.busy.contains(&Job::CatchUp) && !waits(&mut soonest, live, &Job::CatchUp)
        {
            live.asked = live.nudges;
            live.busy.insert(Job::CatchUp);
            return Ok(Ok(Job::CatchUp));
        }
        if behind {
            // Another thread is finding out, or has to wait. What others did comes
            // first, so that nothing is sent on top of something we could have known,
            // and nothing is believed of a server that was put back from a backup.
            return Ok(Err(soonest.map(|at| at.saturating_sub(now))));
        }
        if again && !live.busy.contains(&Job::Again) && !waits(&mut soonest, live, &Job::Again) {
            live.busy.insert(Job::Again);
            return Ok(Ok(Job::Again));
        }
        let busy: HashSet<i64> = live.sending.keys().copied().collect();
        let taken = live.sending.values().flatten().cloned().collect();
        let soon = std::cell::Cell::new(None);
        let next = self.db.read(|c| {
            waiting::next(c, &busy, taken, live.alone, |seq| {
                let mut at = soon.get();
                let late = waits(&mut at, live, &Job::Send(seq));
                soon.set(at);
                late
            })
        })?;
        if let Some(wait) = next {
            live.alone = wait.is_large();
            live.sending.insert(wait.seq, wait.takes());
            return Ok(Ok(Job::Send(wait.seq)));
        }
        soonest = soonest.into_iter().chain(soon.get()).min();
        for what in TODO {
            let sql = "SELECT node FROM todo WHERE what = ?1 LIMIT 200";
            let nodes = self.db.read(|c| all(c, sql, &[&what], |r| id(r, 0)))?;
            for node in nodes {
                let job = Job::Node(what, node);
                if live.busy.contains(&job) || waits(&mut soonest, live, &job) {
                    continue;
                }
                live.busy.insert(job.clone());
                return Ok(Ok(job));
            }
        }
        if live.asks && ask_at > now {
            soonest = soonest.into_iter().chain([ask_at]).min();
        }
        Ok(Err(soonest.map(|at| at.saturating_sub(now))))
    }

    fn work_on(&self, job: &Job) -> Result<()> {
        match job {
            Job::CatchUp => self.catch_up(),
            Job::Again => self.look_again(),
            Job::Send(seq) => self.send(*seq),
            Job::Tend(folder) => self.tend(*folder),
            Job::Node("check", node) => self.check(node).map(|_| ()),
            Job::Node("look", node) => self.look(node),
            Job::Node("kind", node) => self.learn_kind(node),
            Job::Node("records", node) => self.fetch_records(node),
            Job::Node("compare", node) => self.compare_records(node),
            Job::Node(_, node) => self.fetch(node),
        }?;
        self.clear_useless()
    }

    /// Notes how a piece of work went, and when to try again.
    fn finished(&self, job: Job, done: Result<()>) -> Result<()> {
        let now = self.clock.running();
        let mut live = self.live();
        live.busy.remove(&job);
        if let Job::Send(seq) = &job {
            live.sending.remove(seq);
            live.alone = false;
        }
        let was_online = live.online;
        let e = match done {
            Ok(()) => {
                live.later.remove(&job);
                if let Job::Tend(_) = job {
                    // That says nothing about the connection.
                    return Ok(());
                }
                (live.online, live.silent) = (true, 0);
                if job == Job::CatchUp {
                    live.heard = live.asked;
                    live.heard_at = now;
                }
                drop(live);
                if !was_online {
                    self.tell(Heard::Online(true));
                }
                return Ok(());
            }
            Err(e) => e,
        };
        if e.is_offline() || e.is_out() {
            live.online = false;
            live.nudges += 1;
            live.ask_at = now + backoff(live.silent);
            live.silent += 1;
            drop(live);
            if was_online {
                self.tell(Heard::Online(false));
            }
            return match e.is_out() {
                true => self.signed_out(e),
                false => Ok(()),
            };
        }
        let (tries, _) = live.later.get(&job).copied().unwrap_or_default();
        live.later.insert(job, (tries + 1, now + backoff(tries)));
        drop(live);
        match e {
            // The next look puts it right.
            Error::Busy { .. } => Ok(()),
            e => {
                self.tell(Heard::Trouble(e));
                Ok(())
            }
        }
    }

    /// The server does not know us any more. Nothing is lost, and nothing is shown
    /// until the same person is back.
    pub fn signed_out(&self, why: Error) -> Result<()> {
        if broken!("shows everything to somebody who is signed out") {
            return Ok(());
        }
        let mut live = self.live();
        let by_us = live.leaves && !broken!("takes signing out for being cut off");
        let now = match why {
            Error::Server(nbk_core::Error::CutOff) if !by_us => Out::Cut,
            _ => Out::Resting,
        };
        live.sure = false;
        let before = live.out;
        live.out = before.max(now);
        drop(live);
        if now > before {
            self.save(|tx| about::set_out(tx, now))?;
        }
        if before == Out::No {
            self.tell(Heard::SignedOut(true));
            if why == Error::SomebodyElse {
                self.tell(Heard::Trouble(why));
            }
        }
        Ok(())
    }

    /// Whether anything of this device may be shown.
    pub fn may_show(&self) -> Result<()> {
        match self.live().out {
            Out::No => Ok(()),
            Out::Resting => Err(nbk_core::Error::SignedOut.into()),
            Out::Cut => Err(nbk_core::Error::CutOff.into()),
        }
    }

    /// How often a piece of work has failed.
    pub fn tries(&self, job: &Job) -> u32 {
        self.live().later.get(job).map_or(0, |(tries, _)| *tries)
    }

    /// Removes contents that nothing in the database knows of, because the
    /// program ended between storing them and writing that down.
    ///
    /// Nobody may be storing anything meanwhile.
    pub fn throw_out_strays(&self) -> Result<()> {
        let known: HashSet<String> = self
            .db
            .read(|c| all(c, "SELECT hash FROM contents", &[], |r| Ok(r.get(0)?)))?
            .into_iter()
            .collect();
        for hash in self.cache.list()? {
            if !known.contains(&hash) {
                self.cache.remove(&hash)?;
            }
        }
        Ok(())
    }

    /// The same for contents that an app gave us and that may be nowhere else.
    pub fn keep_handed(&self, tx: &Tx<'_>, hash: &str, bytes: u64) -> Result<()> {
        let sql = "INSERT OR REPLACE INTO handed (hash, tick, at) VALUES (?1, ?2, ?3)";
        crate::db::run(tx, sql, &[&hash, &tx.tick()?, &self.clock.now()])?;
        self.keep_contents(tx, hash, bytes)
    }

    /// Stores contents on this device and writes down that they are here.
    pub fn keep_contents(&self, tx: &Tx<'_>, hash: &str, bytes: u64) -> Result<()> {
        let sql = "INSERT OR IGNORE INTO contents (hash, bytes) VALUES (?1, ?2)";
        crate::db::run(tx, sql, &[&hash, &(bytes as i64)])?;
        Ok(())
    }

    /// How many bytes contents have that are here.
    pub fn held(&self, hash: &str) -> Result<Option<u64>> {
        let sql = "SELECT bytes FROM contents WHERE hash = ?1";
        let read = |r: &rusqlite::Row<'_>| Ok(r.get::<_, i64>(0)? as u64);
        if let Some(bytes) = self.db.read(|c| one(c, sql, &[&hash], read))? {
            return Ok(Some(bytes));
        }
        let Some(path) = self.find_contents(hash)? else {
            return Ok(None);
        };
        let seen = self.disk.look(&path).map_err(|e| Error::io(&path, &e))?;
        Ok(seen.map(|seen| seen.bytes))
    }
}

/// Other people who use this computer may not look into what a device holds.
fn for_its_owner(folder: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let only_mine = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(folder, only_mine).map_err(|e| Error::io(folder, &e))?;
    }
    // On Windows, what is in somebody's own folders is closed to others already.
    let _ = folder;
    Ok(())
}

/// How long to wait after so many failures in a row: a second, then twice as long
/// each time, up to five minutes.
fn backoff(failures: u32) -> Duration {
    Duration::from_secs((1_u64 << failures.min(9)).min(300))
}
