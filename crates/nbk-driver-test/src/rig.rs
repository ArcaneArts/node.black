use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::pin::pin;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;

/// One node, held in memory, with the rules the real core applies.
pub struct Rig {
    driver: Arc<dyn Driver>,
    kind: Kind,
    node: Node,
    now: Mutex<Time>,
    host: Arc<Memory>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct State {
    pub records: BTreeMap<(String, String), Record>,
    pub contents: Option<Blob>,
    memos: BTreeMap<String, Value>,
}

#[derive(Default)]
struct Memory {
    state: Mutex<State>,
    before: Mutex<Vec<State>>,
    blobs: Mutex<BTreeMap<String, (String, Vec<u8>)>>,
    activity: Mutex<Vec<String>>,
    notices: Mutex<Vec<(To, String)>>,
    jobs: Mutex<Vec<JobAsk>>,
    /// Who really got a notice, and what it said.
    told: Mutex<Vec<(String, String)>>,
    /// Everybody who can open the node.
    people: Mutex<BTreeMap<String, Level>>,
    /// Those who had access, and lost it.
    gone: Mutex<BTreeSet<String>>,
    here: Mutex<BTreeSet<String>>,
    /// The time zones of people who are not in UTC.
    zones: Mutex<BTreeMap<String, String>>,
    /// How many people signed in to an avatar before the one who does now.
    earlier: Mutex<BTreeMap<String, u32>>,
    /// When somebody last showed who they are.
    proved: Mutex<BTreeMap<String, Time>>,
    /// By runner, and by the person it runs as.
    wakes: Mutex<BTreeMap<(String, Option<String>), Time>>,
    /// The revision that last touched each record, and whether it is gone.
    moved: Mutex<BTreeMap<(String, String), (i64, bool)>>,
    rev: AtomicI64,
    /// The next thing to be saved comes from a device.
    from_device: Mutex<bool>,
    /// What the last action may add and change for somebody without an account.
    adds: Mutex<Option<String>>,
    /// Other nodes of the same driver, and who can open them.
    others: Mutex<BTreeMap<String, Other>>,
    opened: Mutex<Vec<String>>,
    /// Who was shown what, as `sam copied something #entry/e1`.
    shown: Mutex<Vec<String>>,
    secrets: Mutex<BTreeMap<String, String>>,
    folder: Mutex<Option<tempfile::TempDir>>,
    answers: Mutex<Vec<Answer>>,
    asked: Mutex<Vec<String>>,
    /// What the name servers of the world say, by type and name.
    world: Mutex<BTreeMap<String, Vec<String>>>,
    /// Records of shapes in other nodes, with the shape.
    elsewhere: Mutex<Vec<(String, Known)>>,
    /// Who stands behind the node, and everything it went by then.
    behind: Mutex<Option<(Behind, Vec<Record>)>>,
    /// What happened somewhere else.
    news: Mutex<Vec<Happening>>,
    /// What the node did somewhere else, and what comes of the next ones.
    errands: Mutex<Vec<Errand>>,
    ran: Mutex<Vec<Ran>>,
    /// Other nodes that give something to this one, by ID.
    lends: Mutex<BTreeMap<String, Arc<Memory>>>,
    /// What was left at the addresses of such a node.
    brought: Mutex<Vec<(Arrival, Vec<u8>)>>,
    acts_by: Mutex<Vec<String>>,
    personal: Mutex<BTreeSet<String>>,
    provides: std::sync::OnceLock<Vec<Provides>>,
    ids: AtomicU64,
}

impl Memory {
    fn mark(&self, user: &str) -> String {
        let nth = hold(&self.earlier).get(user).copied();
        format!("{user}-{}", nth.unwrap_or_default())
    }

    fn zone(&self, user: &str) -> String {
        let zone = hold(&self.zones).get(user).cloned();
        zone.unwrap_or_else(|| Caller::nobody().zone)
    }
}

/// Another node of the same driver, and who can open it.
type Other = (Node, Arc<Memory>, BTreeMap<String, Level>);

/// The memory, through the eyes of one person. Personal records are kept under
/// `person/id`, and nobody but that person gets them.
struct Eyes {
    of: Arc<Memory>,
    user: String,
    /// Only for a runner: where to send what it wants to save on the way.
    saves: Option<UnboundedSender<Halfway>>,
}

impl Memory {
    fn behind_now(&self) -> Option<Behind> {
        let (mut behind, was) = hold(&self.behind).clone()?;
        behind.stopped = (was != self.goes_by()).then_some(Stopped::Changed);
        Some(behind)
    }

    /// Everything the node goes by, if it acts for somebody.
    fn goes_by(&self) -> Vec<Record> {
        let by = hold(&self.acts_by);
        let state = hold(&self.state);
        let all = state.records.values().filter(|r| by.contains(&r.kind));
        all.cloned().collect()
    }
}

/// What a run has seen: everything up to where it began, and what it saved
/// itself since.
struct Seen {
    base: i64,
    own: BTreeMap<(String, String), i64>,
}

/// Something a runner saves before it is done, and where to say how that went.
type Halfway = (Outcome, oneshot::Sender<Result<()>>);

/// In front of everything that was sealed in the kit.
pub(crate) const SEALED: &str = "sealed:";

/// What a secret looks like to a driver.
pub(crate) fn stand_in(name: &str) -> String {
    secret::stand_in(name, "test")
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Rig {
    /// Makes a node of one kind, as a user with Admin.
    pub async fn create(driver: Arc<dyn Driver>, kind: &str, input: Value) -> Result<Self> {
        let found = driver.manifest().kind(kind).cloned();
        let kind = found.ok_or_else(|| Error::not_found(format!("kind {kind}")))?;
        let node = Node {
            id: "node1".into(),
            kind: kind.id.clone(),
            name: format!("My {}", kind.id),
        };
        let host = Arc::new(Memory::default());
        let mine = kind.records.iter().filter(|r| r.personal);
        hold(&host.personal).extend(mine.map(|r| r.id.clone()));
        let _ = host.provides.set(kind.provides.clone());
        hold(&host.acts_by).extend(kind.acts_by.iter().cloned());
        let rig = Self {
            driver,
            kind,
            node,
            now: Mutex::new(1_798_128_000_000),
            host,
        };
        let mut input = as_fields(input)?;
        if !rig.kind.input.is_empty() {
            rig.check_input(&rig.kind.input, &mut input)?;
        }
        let cx = rig.cx("sam", Level::Admin);
        let outcome = rig.driver.create(&cx, input).await?;
        rig.save(None, outcome).await?;
        hold(&rig.host.before).clear();
        Ok(rig)
    }

    /// A context, as the core would make it for this user.
    pub fn cx(&self, user: &str, level: Level) -> Cx {
        self.cx_for(Caller {
            user: Some(user.into()),
            name: user.into(),
            email: format!("{user}@example.com"),
            level,
            zone: self.host.zone(user),
            proved: hold(&self.host.proved).get(user).copied(),
            mark: self.host.mark(user),
            ..Caller::nobody()
        })
    }

    /// Somebody shows who they are now, with a passkey or a code. Until then they
    /// have not, and what asks for [`Cx::proved`] says no.
    pub fn proves(&self, user: &str) {
        let now = *hold(&self.now);
        hold(&self.host.proved).insert(user.into(), now);
    }

    /// Somebody else signs in to this avatar from now on. See [`Caller::mark`].
    pub fn is_somebody_else(&self, user: &str) {
        let mut earlier = hold(&self.host.earlier);
        *earlier.entry(user.into()).or_default() += 1;
    }

    /// Sets the time zone of somebody's avatar. It is UTC until then.
    pub fn lives_in(&self, user: &str, zone: &str) {
        hold(&self.host.zones).insert(user.into(), zone.into());
    }

    /// A context for any kind of caller, such as an AI on somebody's account.
    pub fn cx_for(&self, caller: Caller) -> Cx {
        self.cx_that_saves(caller, None)
    }

    fn cx_that_saves(&self, caller: Caller, saves: Option<UnboundedSender<Halfway>>) -> Cx {
        let eyes = Eyes {
            of: self.host.clone(),
            user: caller.user.clone().unwrap_or_default(),
            saves,
        };
        let now = *hold(&self.now);
        Cx::new(self.node.clone(), caller, now, Arc::new(eyes))
    }

    /// Uses an action, with every check the core makes.
    pub async fn act(
        &self,
        level: Level,
        action: &str,
        on: Option<&str>,
        input: Value,
    ) -> Result<Value> {
        self.act_as("sam", level, action, on, input).await
    }

    /// Uses an action as somebody.
    pub async fn act_as(
        &self,
        user: &str,
        level: Level,
        action: &str,
        on: Option<&str>,
        input: Value,
    ) -> Result<Value> {
        let cx = self.cx(user, level);
        let outcome = self.try_act(&cx, action, on, input).await?;
        let reply = outcome.reply.clone();
        if !outcome.opened.is_empty() {
            let mut shown = hold(&self.host.shown);
            for one in &outcome.opened {
                let line = self.kind.activity.iter().find(|def| def.id == one.id);
                let text = line.map_or("", |def| &def.text);
                let about = one.about.as_deref().unwrap_or_default();
                shown.push(format!("{user} {text} {about}").trim_end().to_owned());
            }
            return Ok(reply);
        }
        self.save_as(&cx, None, outcome).await?;
        Ok(reply)
    }

    /// Everything somebody was shown that is hidden otherwise, as it is in the log
    /// of who opened what: `sam copied something #entry/e1`.
    pub fn was_shown(&self) -> Vec<String> {
        hold(&self.host.shown).clone()
    }

    /// Everything up to saving. `on` is the ID of a record, or a path.
    pub(crate) async fn try_act(
        &self,
        cx: &Cx,
        action: &str,
        on: Option<&str>,
        input: Value,
    ) -> Result<Outcome> {
        let kind = self.kind()?;
        let def = kind
            .action(action)
            .ok_or_else(|| Error::not_found(format!("action {action}")))?;
        if cx.caller.level < def.needs {
            return Err(Error::NoAccess { needs: def.needs });
        }
        let by_link = def.by_link && cx.caller.is_stranger();
        *hold(&self.host.adds) = def.adds.clone().filter(|_| by_link);
        let mut call = Call {
            action: action.into(),
            input: as_fields(input)?,
            ..Call::default()
        };
        match (&def.on, on) {
            (Some(kind), Some(id)) => call.on = Some(cx.record(kind, id).await?),
            (Some(kind), None) => return Err(Error::bad_input("on", format!("needs a {kind}"))),
            (None, Some(path)) if def.below => call.at = Some(path.into()),
            (None, _) if def.below => return Err(Error::bad_input("at", "needs a path")),
            (None, _) => {}
        }
        self.check_input(&def.input, &mut call.input)?;
        let outcome = self.driver.act(cx, &call).await?;
        if outcome.stand.is_some() && !def.stands {
            let why = format!("action {action} does not say that it lets the node act for you");
            return Err(Error::broken(why));
        }
        for one in &outcome.opened {
            let plain = |def: &&ActivityDef| def.id == one.id && !def.text.contains('{');
            if !kind.activity.iter().any(|def| plain(&def)) {
                let why = format!("there is no line without a value called {}", one.id);
                return Err(Error::broken(why));
            }
        }
        let keeps = !outcome.changes.is_empty()
            || !outcome.activity.is_empty()
            || !outcome.notices.is_empty()
            || !outcome.wakes.is_empty();
        if !outcome.opened.is_empty() && keeps {
            let why = format!("action {action} shows something hidden, and may only reply");
            return Err(Error::broken(why));
        }
        Ok(outcome)
    }

    /// The driver never gets a secret, only something to use in its place.
    fn check_input(&self, defs: &[FieldDef], input: &mut Fields) -> Result<()> {
        check_fields(defs, input)?;
        for f in defs.iter().filter(|f| f.holds == Holds::Secret) {
            if let Some(value) = input.get_mut(&f.id).filter(|v| !v.is_null()) {
                let real = std::mem::replace(value, stand_in(&f.id).into());
                let real = real.as_str().unwrap_or_default().to_owned();
                hold(&self.host.secrets).insert(f.id.clone(), real);
            }
        }
        Ok(())
    }

    /// The kind of this node, with whatever people defined in it.
    pub fn kind(&self) -> Result<Kind> {
        self.kind_with(&hold(&self.host.state))
    }

    fn kind_with(&self, state: &State) -> Result<Kind> {
        let Some(by) = &self.kind.defined_by else {
            return Ok(self.kind.clone());
        };
        let defined = state.records.values().filter(|r| r.kind == *by);
        let defined: Vec<_> = defined.cloned().collect();
        self.driver.kind(&self.kind, &defined)
    }

    /// Saves an outcome as whoever `cx` is for, as if an action had returned it.
    pub async fn save_for_test(&self, cx: &Cx, outcome: Outcome) -> Result<()> {
        self.save_as(cx, None, outcome).await
    }

    /// A change made on a device and sent later. It skips the actions, but not
    /// the checks.
    pub async fn from_device(&self, change: Change) -> Result<()> {
        self.from_device_of("sam", change).await
    }

    /// The same, from the device of somebody else.
    pub async fn from_device_of(&self, user: &str, change: Change) -> Result<()> {
        let cx = self.cx(user, Level::Write);
        *hold(&self.host.from_device) = true;
        *hold(&self.host.adds) = None;
        self.save_as(&cx, None, Outcome::default().change(change))
            .await
    }

    /// Lets this node read another one of the same driver, for the users who are
    /// [given](Rig::give) access there. Its ID becomes `id`.
    pub fn next_to(&self, id: &str, other: &Self) {
        let node = Node {
            id: id.into(),
            ..other.node.clone()
        };
        let people = hold(&other.host.people).clone();
        let there = (node, other.host.clone(), people);
        hold(&self.host.others).insert(id.into(), there);
    }

    /// Records the way a person or a program gets them, with what the driver
    /// works out.
    pub async fn shown(&self, user: &str, query: &Query) -> Result<Vec<Record>> {
        let cx = self.cx(user, Level::Read);
        let found = cx.records(query).await?;
        self.driver.show(&cx, found).await
    }

    /// What the name servers of the world say from now on: `MX example.org` is
    /// `["10 mail.example.org."]`. Until something was set, nobody can be asked,
    /// as without the internet.
    pub fn world_says(&self, kind: &str, name: &str, answers: &[&str]) {
        let answers = answers.iter().map(|a| (*a).to_owned()).collect();
        hold(&self.host.world).insert(format!("{kind} {name}"), answers);
    }

    /// Puts a record of a shape in another node, for [`Cx::known`].
    pub fn elsewhere(&self, shape: &str, node: &str, id: &str, fields: Value) -> Result<()> {
        let known = Known {
            node: node.into(),
            id: id.into(),
            fields: as_fields(fields)?,
        };
        hold(&self.host.elsewhere).push((shape.into(), known));
        Ok(())
    }

    /// Lets another node lend this one its secrets, for [`Cx::lent`]. Addresses it
    /// has come from [`elsewhere`](Rig::elsewhere).
    pub fn lends(&self, node: &str, secrets: &[(&str, &str)]) {
        let there = Memory::default();
        let secrets = secrets.iter();
        let secrets = secrets.map(|(name, real)| ((*name).into(), (*real).into()));
        hold(&there.secrets).extend(secrets);
        *hold(&there.elsewhere) = hold(&self.host.elsewhere).clone();
        hold(&self.host.lends).insert(node.into(), Arc::new(there));
    }

    /// Everything that was left at the addresses of a node that lends.
    pub fn brought(&self, node: &str) -> Vec<(Arrival, Vec<u8>)> {
        let there = hold(&self.host.lends).get(node).cloned();
        there
            .map(|it| hold(&it.brought).clone())
            .unwrap_or_default()
    }

    /// Takes away every record that [`elsewhere`](Rig::elsewhere) put there.
    pub fn nothing_elsewhere(&self) {
        hold(&self.host.elsewhere).clear();
    }

    /// Gives somebody access to the node, or takes it away. Notices for everyone
    /// go to the people who have it, and so do runs they asked for.
    ///
    /// Also counts for a request that is still going on, when the driver asks
    /// [`Cx::still`].
    pub fn give(&self, user: &str, level: Option<Level>) {
        let mut people = hold(&self.host.people);
        let mut gone = hold(&self.host.gone);
        match level {
            Some(level) => {
                people.insert(user.into(), level);
                gone.remove(user);
            }
            None => {
                people.remove(user);
                gone.insert(user.into());
            }
        }
    }

    /// Says whether somebody is using node.black right now.
    pub fn is_here(&self, user: &str, here: bool) {
        let mut all = hold(&self.host.here);
        if here {
            all.insert(user.into());
        } else {
            all.remove(user);
        }
    }

    /// Lets a runner run once.
    pub async fn run(&self, runner: &str) -> Result<()> {
        hold(&self.host.wakes).remove(&(runner.to_owned(), None));
        self.run_with(Caller::nobody(), runner).await
    }

    /// Lets a runner run once with something that only the core can tell it, such
    /// as a [`DialNews`] or a [`CallOver`].
    pub async fn tell(&self, runner: &str, it: Value) -> Result<()> {
        hold(&self.host.state).memos.insert(runner.to_owned(), it);
        self.run_with(Caller::nobody(), runner).await
    }

    /// The same as somebody, such as how a job went that ran for them. As nobody if they
    /// have no Write.
    pub async fn tell_as(&self, user: &str, runner: &str, it: Value) -> Result<()> {
        let level = hold(&self.host.people).get(user).copied();
        let level = level.filter(|level| *level >= Level::Write);
        let caller = level.map_or_else(Caller::nobody, |level| self.cx(user, level).caller);
        self.run_told(caller, runner, Some(it)).await
    }

    /// Lets a runner run once, as the person who asked for it with
    /// [`Wake::mine`]. Nothing happens if they have no access.
    pub async fn run_as(&self, user: &str, runner: &str) -> Result<()> {
        hold(&self.host.wakes).remove(&(runner.to_owned(), Some(user.to_owned())));
        let level = hold(&self.host.people).get(user).copied();
        match level {
            Some(level) => self.run_with(self.cx(user, level).caller, runner).await,
            None => Ok(()),
        }
    }

    /// Brings something in from outside, for the runner that takes that.
    pub async fn arrives(&self, arrival: Arrival, bytes: &[u8]) -> Result<()> {
        let mut runners = self.kind.runners.iter();
        let runner = runners.find(|def| def.when == When::Arrives);
        let runner = runner.ok_or_else(|| Error::unsupported("bringing something"))?;
        let cx = self.cx_for(Caller::nobody());
        let blob = cx.put_blob("arrived", bytes.to_vec()).await?;
        let arrival = Arrival {
            blob: blob.id,
            ..arrival
        };
        let told = json!(arrival);
        self.run_told(Caller::nobody(), &runner.id, Some(told))
            .await
    }

    async fn run_with(&self, caller: Caller, runner: &str) -> Result<()> {
        self.run_told(caller, runner, None).await
    }

    /// Runs, and saves what the runner wants saved on the way.
    async fn run_told(&self, caller: Caller, runner: &str, told: Option<Value>) -> Result<()> {
        let of_node = caller.user.is_none().then_some(runner);
        let memo = of_node.and_then(|r| hold(&self.host.state).memos.get(r).cloned());
        let memo = told.or(memo);
        let (saves, mut halfway) = unbounded_channel();
        let cx = self.cx_that_saves(caller, Some(saves));
        let mut seen = Seen {
            base: self.host.rev.load(Ordering::SeqCst),
            own: BTreeMap::new(),
        };
        let mut run = pin!(self.driver.run(&cx, runner, memo.unwrap_or_default()));
        let last = loop {
            tokio::select! {
                last = &mut run => break last?,
                Some((outcome, done)) = halfway.recv() => {
                    let saved = self.save_run(&cx, of_node, outcome, &mut seen).await;
                    let _ = done.send(saved);
                }
            }
        };
        self.save_run(&cx, of_node, last, &mut seen).await
    }

    /// Saves something from a runner, unless somebody else changed one of those
    /// records since it began.
    async fn save_run(
        &self,
        cx: &Cx,
        runner: Option<&str>,
        outcome: Outcome,
        seen: &mut Seen,
    ) -> Result<()> {
        let user = cx.caller.user.as_deref();
        let keys = outcome.changes.iter().filter_map(|change| {
            let (kind, id) = match change {
                Change::Put(r) | Change::Patch(r) => (&r.kind, &r.id),
                Change::Remove { kind, id } => (kind, id),
                Change::Contents(_) => return None,
            };
            let id = match user.filter(|_| self.host.is_personal(kind)) {
                Some(user) => format!("{user}/{id}"),
                None => id.clone(),
            };
            Some((kind.clone(), id))
        });
        let keys: Vec<_> = keys.collect();
        for key in &keys {
            let known = seen.own.get(key).copied().unwrap_or(seen.base);
            let moved = hold(&self.host.moved).get(key).map(|(rev, _)| *rev);
            if moved.is_some_and(|rev| rev > known) {
                let what = format!("{} {}", key.0, key.1);
                return Err(Error::Conflict { what });
            }
        }
        self.save_from(cx, runner, outcome, true).await?;
        let now = self.host.rev.load(Ordering::SeqCst);
        seen.own.extend(keys.into_iter().map(|key| (key, now)));
        Ok(())
    }

    /// Everything in the folder: each name, and what is in it.
    pub(crate) async fn in_folder(&self) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let folder = self.cx("sam", Level::Read).folder().await?;
        let wrong = |e: std::io::Error| Error::broken(e.to_string());
        let (mut found, mut left) = (BTreeMap::new(), vec![folder]);
        while let Some(next) = left.pop() {
            for entry in std::fs::read_dir(next).map_err(wrong)? {
                let path = entry.map_err(wrong)?.path();
                if path.is_dir() {
                    left.push(path);
                } else {
                    let bytes = std::fs::read(&path).map_err(wrong)?;
                    found.insert(path, bytes);
                }
            }
        }
        Ok(found)
    }

    /// Moves the clock to each wake that comes before `until` and lets that
    /// runner run, as the core does.
    pub async fn wake_until(&self, until: Time) -> Result<()> {
        loop {
            let next = hold(&self.host.wakes)
                .iter()
                .map(|((runner, user), at)| (*at, runner.clone(), user.clone()))
                .min();
            let Some((at, runner, user)) = next.filter(|(at, _, _)| *at <= until) else {
                *hold(&self.now) = until;
                return Ok(());
            };
            let now = self.now().max(at);
            *hold(&self.now) = now;
            match user {
                Some(user) => self.run_as(&user, &runner).await?,
                None => self.run(&runner).await?,
            }
        }
    }

    /// Asks the driver to bring its records in line with its folder.
    pub async fn settle(&self) -> Result<()> {
        let cx = self.cx("sam", Level::Write);
        let outcome = self.driver.settle(&cx).await?;
        self.save_as(&cx, None, outcome).await
    }

    /// Sends a request in a protocol of the driver's own, with every check the
    /// core makes. Reads the whole answer, then settles if something may have
    /// changed.
    pub async fn ask(&self, level: Level, ask: Ask) -> Result<(u16, Vec<u8>)> {
        let needs = self.driver.answers(&ask);
        let needs = needs.ok_or_else(|| Error::not_found(&ask.path))?;
        if level < needs {
            return Err(Error::NoAccess { needs });
        }
        let mut answer = self.driver.answer(&self.cx("sam", level), ask).await?;
        let mut bytes = Vec::new();
        let read = tokio::io::copy(&mut answer.body.from, &mut bytes).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        if needs >= Level::Write {
            self.settle().await?;
        }
        Ok((answer.status, bytes))
    }

    /// Saves all of an outcome, or refuses all of it.
    pub(crate) async fn save(&self, runner: Option<&str>, outcome: Outcome) -> Result<()> {
        let cx = self.cx("sam", Level::Write);
        self.save_as(&cx, runner, outcome).await
    }

    pub(crate) async fn save_as(
        &self,
        cx: &Cx,
        runner: Option<&str>,
        outcome: Outcome,
    ) -> Result<()> {
        self.save_from(cx, runner, outcome, runner.is_some()).await
    }

    /// `by_itself` says that a runner does this, and nobody should be left out of
    /// a notice because it was them.
    async fn save_from(
        &self,
        cx: &Cx,
        runner: Option<&str>,
        mut outcome: Outcome,
        by_itself: bool,
    ) -> Result<()> {
        let from_device = std::mem::take(&mut *hold(&self.host.from_device));
        let first = self.state();
        let mut next = first.clone();
        let mut lines = Vec::new();
        self.apply(cx, &mut next, std::mem::take(&mut outcome.changes))?;
        let mut edits = self.edits(&first, &next);
        // A device has only changed records. What follows from that is the
        // driver's to say, and saved with it.
        if from_device {
            let more = self.driver.follow(cx, &edits).await?;
            self.apply(cx, &mut next, more.changes)?;
            outcome.activity.extend(more.activity);
            outcome.notices.extend(more.notices);
            outcome.wakes.extend(more.wakes);
            outcome.jobs.extend(more.jobs);
            edits = self.edits(&first, &next);
        }
        if !edits.is_empty() {
            self.driver.check(cx, &edits).await?;
        }
        for line in outcome.activity {
            lines.push(self.line(&line)?);
        }
        let mut told = Vec::new();
        for notice in &outcome.notices {
            if let Some(file) = &notice.file {
                self.has_blob(&file.id)?;
            }
            told.push((notice.to.clone(), self.notice(notice)?));
        }
        for wake in &outcome.wakes {
            if self.kind.runners.iter().all(|r| r.id != wake.runner) {
                let why = format!("runner {} is not in the manifest", wake.runner);
                return Err(Error::broken(why));
            }
            if wake.mine && cx.caller.user.is_none() {
                return Err(Error::broken("a wake of nobody"));
            }
        }
        for job in &outcome.jobs {
            let somebody = cx.caller.user.is_some() || self.host.behind_now().is_some();
            if !somebody || cx.caller.level < Level::Write {
                return Err(Error::broken("a job of somebody who may not start one"));
            }
            let asked =
                |def: &RunnerDef| job.over == Some(def.id.clone()) && def.when == When::Asked;
            if job.over.is_some() && !self.kind.runners.iter().any(asked) {
                return Err(Error::broken("a job that is over has no runner to tell"));
            }
            for file in &job.files {
                self.has_blob(&file.blob)?;
            }
        }
        if let Some(runner) = runner {
            next.memos.insert(runner.into(), outcome.memo);
        }
        let old = self.replace(next);
        hold(&self.host.before).push(old);
        if let Some(stand) = outcome.stand {
            let user = cx.caller.user.clone().unwrap_or_default();
            *hold(&self.host.behind) = match stand {
                Stand::Down => None,
                Stand::Behind { places, avatar, .. } => {
                    let behind = Behind {
                        user: avatar.unwrap_or_else(|| user.clone()),
                        by: user,
                        at: cx.now,
                        places,
                        closed: vec![],
                        stopped: None,
                    };
                    Some((behind, self.host.goes_by()))
                }
            };
        }
        hold(&self.host.activity).extend(lines);
        for wake in outcome.wakes {
            let mut wakes = hold(&self.host.wakes);
            let user = cx.caller.user.clone().filter(|_| wake.mine);
            let at = wakes.entry((wake.runner, user)).or_insert(wake.at);
            *at = wake.at.min(*at);
        }
        let did_it = cx.caller.user.as_ref();
        let did_it = did_it.filter(|_| !by_itself);
        let mut heard = BTreeSet::new();
        for (notice, (_, text)) in outcome.notices.iter().zip(&told) {
            self.deliver(notice, text, did_it, &mut heard).await;
        }
        hold(&self.host.notices).extend(told);
        hold(&self.host.jobs).extend(outcome.jobs);
        Ok(())
    }

    /// Makes changes to a state, after everything the core checks by itself.
    fn apply(&self, cx: &Cx, next: &mut State, mut changes: Vec<Change>) -> Result<()> {
        // What people define comes first, because the rest is checked by it.
        let by = self.kind.defined_by.as_ref();
        let defines = |c: &Change| by.is_some() && kind_of(c) == by;
        changes.sort_by_key(|c| !defines(c));
        let mut kind = self.kind_with(next)?;
        let mut defined = changes.first().is_some_and(defines);
        for change in changes {
            if defined && !defines(&change) {
                kind = self.kind_with(next)?;
                defined = false;
            }
            let mine = kind_of(&change).is_some_and(|k| self.host.is_personal(k));
            let adds = kind_of(&change).cloned() == *hold(&self.host.adds)
                && matches!(change, Change::Put(_) | Change::Patch(_));
            let may = mine || adds || cx.caller.level >= Level::Write;
            if !may && !self.is_of(next, &change, cx) {
                let needs = Level::Write;
                return Err(Error::NoAccess { needs });
            }
            let change = if mine {
                let user = cx.caller.user.as_deref();
                let user = user.ok_or_else(|| Error::broken("a personal record of nobody"))?;
                of_person(change, user)
            } else {
                change
            };
            match change {
                Change::Put(record) => self.put(&kind, next, record)?,
                Change::Patch(patch) => {
                    let key = (patch.kind.clone(), patch.id.clone());
                    let old = next.records.get(&key).cloned();
                    let mut record =
                        old.ok_or_else(|| Error::not_found(format!("{} {}", key.0, key.1)))?;
                    record.fields.extend(patch.fields);
                    self.put(&kind, next, record)?;
                }
                Change::Remove { kind, id } => {
                    let gone = next.records.remove(&(kind.clone(), id.clone()));
                    gone.ok_or_else(|| Error::not_found(format!("{kind} {id}")))?;
                }
                Change::Contents(blob)
                    if self.kind.sync == SyncWay::File && !self.kind.holds_nodes =>
                {
                    self.has_blob(&blob.id)?;
                    next.contents = Some(blob);
                }
                Change::Contents(_) => return Err(Error::broken("only a file kind has contents")),
            }
        }
        // The last thing could have been a definition that does not work.
        self.kind_with(next).map(|_| ())
    }

    /// Everything that is different, each record once.
    fn edits(&self, old: &State, new: &State) -> Vec<Edit> {
        let keys: BTreeSet<_> = old.records.keys().chain(new.records.keys()).collect();
        let of = |state: &State, key| {
            let found = state.records.get(key).cloned();
            found.map(|r| self.host.without_person(r))
        };
        let all = keys.into_iter().map(|key| Edit {
            before: of(old, key),
            after: of(new, key),
        });
        all.filter(|e| e.before != e.after).collect()
    }

    /// Puts a new state in place of the old one, and notes what moved.
    fn replace(&self, next: State) -> State {
        let old = std::mem::replace(&mut *hold(&self.host.state), next);
        let now = hold(&self.host.state);
        let rev = self.host.rev.fetch_add(1, Ordering::SeqCst) + 1;
        let mut moved = hold(&self.host.moved);
        for key in old.records.keys().chain(now.records.keys()) {
            if old.records.get(key) != now.records.get(key) {
                moved.insert(key.clone(), (rev, !now.records.contains_key(key)));
            }
        }
        old
    }

    /// Tells everybody a notice is for, unless they did it, do not want it, or
    /// heard something about the same thing already.
    async fn deliver(
        &self,
        notice: &Notice,
        text: &str,
        did_it: Option<&String>,
        heard: &mut BTreeSet<(String, String)>,
    ) {
        let mut people = hold(&self.host.people).clone();
        let def = self.kind.notices.iter().find(|n| n.id == notice.id);
        let mut outside = None;
        if let (Some(true), To::User(one)) = (def.map(|d| d.reaches), &notice.to)
            && !people.contains_key(one)
        {
            outside = Some(one.clone());
            people.insert(one.clone(), Level::Read);
        }
        for (user, level) in people.iter().filter(|(user, _)| Some(*user) != did_it) {
            let meant = match &notice.to {
                To::User(one) => one == user,
                To::Everyone => true,
                To::Here => hold(&self.host.here).contains(user),
                To::Admins => *level == Level::Admin,
            };
            // Somebody who cannot open the node has nothing in it to look at.
            let wants = meant
                && (outside.as_ref() == Some(user) || {
                    let asked = self.driver.wants(&self.cx(user, *level), notice).await;
                    asked.unwrap_or(true)
                });
            let about = notice.about.clone();
            let first = about.is_none_or(|about| {
                let key = (user.clone(), about);
                !wants || heard.insert(key)
            });
            if wants && first {
                hold(&self.host.told).push((user.clone(), text.to_owned()));
            }
        }
    }

    /// Whether a change is to something about the caller, before and after.
    fn is_of(&self, state: &State, change: &Change, cx: &Cx) -> bool {
        let Some(kind) = kind_of(change) else {
            return false;
        };
        let of = self.kind.record(kind).and_then(|r| r.of.as_deref());
        let (Some(of), Some(user)) = (of, cx.caller.user.as_deref()) else {
            return false;
        };
        let (id, after) = match change {
            Change::Put(r) => (&r.id, r.fields.get(of).or(Some(&Value::Null))),
            Change::Patch(r) => (&r.id, r.fields.get(of)),
            Change::Remove { id, .. } => (id, None),
            Change::Contents(_) => return false,
        };
        let before = state.records.get(&(kind.clone(), id.clone()));
        let new = before.is_none() && !matches!(change, Change::Put(_));
        !new && before.is_none_or(|r| r.text(of) == user)
            && after.is_none_or(|v| v.as_str() == Some(user))
    }

    /// Uses an action as somebody who cannot open the node, after an Admin has
    /// switched it on.
    pub async fn act_from_outside(&self, user: &str, action: &str, input: Value) -> Result<Value> {
        let def = self.kind()?.action(action).cloned();
        let def = def
            .filter(|d| d.anyone)
            .ok_or(Error::NoAccess { needs: Level::Read })?;
        // The driver is asked as if they had the level, and the core checks what
        // comes back.
        let cx = self.cx(user, def.needs);
        let outcome = self.try_act(&cx, action, None, input).await?;
        let adds = |c: &Change| match c {
            Change::Put(r) => {
                Some(&r.kind) == def.adds.as_ref()
                    && !hold(&self.host.state)
                        .records
                        .contains_key(&(r.kind.clone(), r.id.clone()))
            }
            _ => false,
        };
        if !outcome.changes.iter().all(adds) {
            let why = format!("action {action} changes something for people without access");
            return Err(Error::broken(why));
        }
        let reply = outcome.reply.clone();
        self.save(None, outcome).await?;
        Ok(reply)
    }

    /// Uses an action as somebody without an account, who has a link that leads to
    /// the node.
    pub async fn act_by_link(&self, action: &str, input: Value) -> Result<Value> {
        let def = self.kind()?.action(action).cloned();
        let def = def
            .filter(|d| d.by_link)
            .ok_or(Error::NoAccess { needs: Level::Read })?;
        let cx = self.cx_for(Caller::stranger());
        let given = as_fields(input)?;
        for field in &def.input {
            let inside = matches!(field.holds, Holds::User | Holds::Node | Holds::Secret);
            if inside && given.get(&field.id).is_some_and(|v| !v.is_null()) {
                let why = "is only for people with an account";
                return Err(Error::bad_input(&field.id, why));
            }
        }
        let outcome = self.try_act(&cx, action, None, given.into()).await?;
        let reply = outcome.reply.clone();
        self.save_as(&cx, None, outcome).await?;
        Ok(reply)
    }

    /// Something that somebody uploaded, to send along with an action.
    pub fn keep_blob(&self, id: &str, bytes: &[u8]) {
        let kept = ("attachments".to_owned(), bytes.to_vec());
        hold(&self.host.blobs).insert(id.into(), kept);
    }

    fn put(&self, kind: &Kind, next: &mut State, mut record: Record) -> Result<()> {
        let def = kind.record(&record.kind);
        let def =
            def.ok_or_else(|| Error::broken(format!("{} is not in the manifest", record.kind)))?;
        let key = (record.kind.clone(), record.id.clone());
        let old = next.records.get(&key);
        let old = old.map(|r| r.fields.clone()).unwrap_or_default();
        check_change(&def.fields, &old, &record.fields)?;
        record.fields.retain(|_, v| !v.is_null());
        for id in def.blobs(&record.fields) {
            self.has_blob(id)?;
        }
        next.records.insert(key, record);
        Ok(())
    }

    fn has_blob(&self, id: &str) -> Result<()> {
        let found = hold(&self.host.blobs).contains_key(id);
        found
            .then_some(())
            .ok_or_else(|| Error::broken(format!("blob {id} was never saved")))
    }

    fn line(&self, said: &Activity) -> Result<String> {
        let def = self.kind.activity.iter().find(|a| a.id == said.id);
        let missing = || Error::broken(format!("activity {} is not in the manifest", said.id));
        let text = &def.ok_or_else(missing)?.text;
        fill(&format!("activity {}", said.id), text, &said.values)
    }

    fn notice(&self, notice: &Notice) -> Result<String> {
        let def = self.kind.notices.iter().find(|n| n.id == notice.id);
        let missing = || Error::broken(format!("notice {} is not in the manifest", notice.id));
        let text = &def.ok_or_else(missing)?.text;
        fill(&format!("notice {}", notice.id), text, &notice.values)
    }

    /// Takes back the last change.
    pub fn undo(&self) {
        let old = hold(&self.host.before).pop();
        if let Some(old) = old {
            self.replace(old);
        }
    }

    /// Lets the driver take back the last change, for [`Undo::Driver`], as
    /// somebody with Write.
    pub async fn undo_by_driver(&self) -> Result<()> {
        self.undo_by_driver_as(Level::Write).await
    }

    /// The same as somebody with another level. A driver may let only an Admin
    /// take back what only an Admin can do.
    pub async fn undo_by_driver_as(&self, level: Level) -> Result<()> {
        let old = hold(&self.host.before).pop();
        let old = old.ok_or_else(|| Error::not_found("a change to take back"))?;
        let now = self.state();
        let gone = now.records.keys().filter(|k| !old.records.contains_key(*k));
        let gone = gone.map(|(kind, id)| Change::Remove {
            kind: kind.clone(),
            id: id.clone(),
        });
        let other = old.records.iter();
        let other = other.filter(|(k, r)| now.records.get(*k) != Some(*r));
        let back = gone.chain(other.map(|(_, r)| Change::Put(r.clone())));
        let cx = self.cx("sam", level);
        let outcome = self.driver.undo(&cx, back.collect()).await?;
        self.save_as(&cx, None, outcome).await
    }

    /// Moves the clock forward.
    pub fn wait(&self, milliseconds: i64) {
        *hold(&self.now) += milliseconds;
    }

    /// The time on the rig's clock.
    pub fn now(&self) -> Time {
        *hold(&self.now)
    }

    /// Every record of a type, by ID. Personal ones of everybody.
    pub fn records(&self, kind: &str) -> Vec<Record> {
        let state = hold(&self.host.state);
        let found = state.records.values().filter(|r| r.kind == kind).cloned();
        found.map(|r| self.host.without_person(r)).collect()
    }

    /// Everybody who was told something, and what they would read.
    pub fn notices(&self) -> Vec<(To, String)> {
        hold(&self.host.notices).clone()
    }

    /// What one person was really told, after leaving out what they did
    /// themselves and what they do not want. Only for people who were
    /// [given](Rig::give) access, or were reached without it.
    pub fn told(&self, user: &str) -> Vec<String> {
        let told = hold(&self.host.told);
        let mine = told.iter().filter(|(to, _)| to == user);
        mine.map(|(_, text)| text.clone()).collect()
    }

    /// When each runner was asked to run by itself.
    pub fn wakes(&self) -> BTreeMap<String, Time> {
        self.wakes_for(None)
    }

    /// When each runner was asked to run as this person.
    pub fn wakes_of(&self, user: &str) -> BTreeMap<String, Time> {
        self.wakes_for(Some(user))
    }

    fn wakes_for(&self, user: Option<&str>) -> BTreeMap<String, Time> {
        let wakes = hold(&self.host.wakes);
        let these = wakes.iter().filter(|((_, of), _)| of.as_deref() == user);
        these.map(|((r, _), at)| (r.clone(), *at)).collect()
    }

    /// What the next request to another server will get as its answer.
    pub fn will_answer(&self, answer: Answer) {
        hold(&self.host.answers).push(answer);
    }

    /// Keeps a secret of the node, or forgets it, as if a person had done that in
    /// its settings.
    pub fn keep_secret(&self, name: &str, real: Option<&str>) {
        let mut secrets = hold(&self.host.secrets);
        match real {
            Some(real) => secrets.insert(name.to_owned(), real.to_owned()),
            None => secrets.remove(name),
        };
    }

    /// Every request the driver made to another server, with secrets filled in
    /// as they would be on the way out.
    pub fn asked(&self) -> Vec<String> {
        hold(&self.host.asked).clone()
    }

    /// The jobs it asked for so far. Nothing runs them here. Say how one went with
    /// [`tell`](Rig::tell) and a [`JobOver`].
    pub fn jobs(&self) -> Vec<JobAsk> {
        hold(&self.host.jobs).clone()
    }

    /// Something happened at a place the node was given. Its number is the next one.
    pub fn happens(&self, mut it: Happening) {
        let mut news = hold(&self.host.news);
        it.number = news.len() as i64 + 1;
        news.push(it);
    }

    /// What comes of the next thing the node does somewhere else. Without this, all
    /// of them work and say nothing. Only `get` finds whatever it is asked for.
    pub fn will_run(&self, ran: Ran) {
        hold(&self.host.ran).push(ran);
    }

    /// Who stands behind the node, if anybody does.
    pub fn behind(&self) -> Option<Behind> {
        self.host.behind_now()
    }

    /// Everything the node did somewhere else, each once.
    pub fn errands(&self) -> Vec<Errand> {
        hold(&self.host.errands).clone()
    }

    /// The activity list, as people would read it.
    pub fn activity(&self) -> Vec<String> {
        hold(&self.host.activity).clone()
    }

    /// Bytes in use, by label. The driver is never asked.
    pub fn storage(&self) -> BTreeMap<String, u64> {
        let state = hold(&self.host.state);
        let blobs = hold(&self.host.blobs);
        let mut used = BTreeMap::new();
        let records: usize = state
            .records
            .values()
            .map(|r| Value::Object(r.fields.clone()).to_string().len())
            .sum();
        if records > 0 {
            used.insert("records".to_owned(), records as u64);
        }
        for (id, (label, bytes)) in blobs.iter() {
            let named = |r: &Record| {
                let def = self.kind.record(&r.kind);
                def.is_some_and(|d| d.blobs(&r.fields).contains(id.as_str()))
            };
            if state.contents.as_ref().is_some_and(|c| c.id == *id)
                || state.records.values().any(named)
            {
                *used.entry(label.clone()).or_default() += bytes.len() as u64;
            }
        }
        used
    }

    /// What was opened, by whom. The driver cannot avoid this or add to it.
    pub fn opened(&self) -> Vec<String> {
        hold(&self.host.opened).clone()
    }

    /// Opens one record as a user, the way every door does.
    pub fn open(&self, user: &str, kind: &str, id: &str) -> Result<Record> {
        let found = hold(&self.host.state)
            .records
            .get(&(kind.into(), id.into()))
            .cloned();
        let found = found.ok_or_else(|| Error::not_found(format!("{kind} {id}")))?;
        hold(&self.host.opened).push(format!("{user} opened {kind} {id}"));
        Ok(found)
    }

    pub(crate) fn driver(&self) -> &Arc<dyn Driver> {
        &self.driver
    }
    pub(crate) fn state(&self) -> State {
        hold(&self.host.state).clone()
    }
    pub(crate) fn reset(&self, to: State) {
        self.replace(to);
    }
    pub(crate) fn ids(&self) -> u64 {
        self.host.ids.load(Ordering::SeqCst)
    }
    pub(crate) fn set_ids(&self, to: u64) {
        self.host.ids.store(to, Ordering::SeqCst);
    }
}

/// Fills in a sentence from the manifest.
fn fill(what: &str, text: &str, values: &Fields) -> Result<String> {
    let mut rest = text;
    let mut out = String::new();
    while let Some((before, (name, after))) = rest
        .split_once('{')
        .and_then(|(b, r)| Some((b, r.split_once('}')?)))
    {
        let value = values.get(name).filter(|v| !v.is_null());
        let value =
            value.ok_or_else(|| Error::broken(format!("{what} has no value for {name}")))?;
        out.push_str(before);
        let plain = value.as_str().map(str::to_owned);
        out.push_str(&plain.unwrap_or_else(|| value.to_string()));
        rest = after;
    }
    Ok(out + rest)
}

fn kind_of(change: &Change) -> Option<&String> {
    match change {
        Change::Put(r) | Change::Patch(r) => Some(&r.kind),
        Change::Remove { kind, .. } => Some(kind),
        Change::Contents(_) => None,
    }
}

/// The same change, to this person's own record.
fn of_person(change: Change, user: &str) -> Change {
    let own = |id: String| format!("{user}/{id}");
    let mine = |r: Record| Record { id: own(r.id), ..r };
    match change {
        Change::Put(r) => Change::Put(mine(r)),
        Change::Patch(r) => Change::Patch(mine(r)),
        Change::Remove { kind, id } => Change::Remove { kind, id: own(id) },
        other => other,
    }
}

impl Memory {
    fn is_personal(&self, kind: &str) -> bool {
        hold(&self.personal).contains(kind)
    }

    /// A personal record under the ID its owner knows.
    fn without_person(&self, mut record: Record) -> Record {
        if self.is_personal(&record.kind)
            && let Some((_, id)) = record.id.split_once('/')
        {
            record.id = id.to_owned();
        }
        record
    }
}

impl Eyes {
    /// Every record this person may see that passes the tests of a query.
    fn seen(&self, query: &Query) -> Vec<Record> {
        let own = format!("{}/", self.user);
        let mine = self.of.is_personal(&query.kind);
        let state = hold(&self.of.state);
        let all = state.records.values();
        all.filter(|r| r.kind == query.kind && (!mine || r.id.starts_with(&own)))
            .cloned()
            .map(|r| self.of.without_person(r))
            .filter(|r| query.holds(r))
            .collect()
    }
}

pub(crate) fn as_fields(input: Value) -> Result<Fields> {
    match input {
        Value::Object(fields) => Ok(fields),
        Value::Null => Ok(Fields::new()),
        _ => Err(Error::bad_input("input", "must be named values")),
    }
}

#[async_trait]
impl Host for Eyes {
    async fn still_in(&self, user: &str, mark: &str) -> Result<bool> {
        Ok(self.of.mark(user) == mark)
    }

    async fn record(&self, _node: &str, kind: &str, id: &str) -> Result<Option<Record>> {
        let id = if self.of.is_personal(kind) {
            format!("{}/{id}", self.user)
        } else {
            id.to_owned()
        };
        let found = hold(&self.of.state)
            .records
            .get(&(kind.into(), id))
            .cloned();
        Ok(found.map(|r| self.of.without_person(r)))
    }

    async fn records(&self, _node: &str, q: &Query) -> Result<Vec<Record>> {
        let mut found = self.seen(q);
        found.sort_by(|a, b| q.order(&q.place(a), &q.place(b)));
        if let Some(after) = &q.after {
            found.retain(|r| q.order(&q.place(r), after).is_gt());
        }
        found.truncate(q.limit);
        Ok(found)
    }

    async fn everyones(&self, _node: &str, q: &Query) -> Result<Vec<(String, Record)>> {
        let state = hold(&self.of.state);
        let mut found: Vec<_> = state.records.values().filter(|r| q.holds(r)).collect();
        found.sort_by(|a, b| q.order(&q.place(a), &q.place(b)));
        let whose = |r: &Record| Some((r.id.split_once('/')?.0.to_owned(), r.clone()));
        let found = found.into_iter().filter_map(whose);
        let found = found.map(|(user, r)| (user, self.of.without_person(r)));
        Ok(found.take(q.limit).collect())
    }

    async fn tally(
        &self,
        _node: &str,
        q: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Vec<Tally>> {
        let mut found: Vec<Tally> = Vec::new();
        for record in self.seen(q) {
            let value = by.and_then(|by| record.fields.get(by));
            let value = value.cloned().unwrap_or_default();
            let at = found.iter().position(|t| t.value == value);
            let at = at.unwrap_or_else(|| {
                let sums = vec![0.0; sums.len()];
                found.push(Tally {
                    value,
                    count: 0,
                    sums,
                });
                found.len() - 1
            });
            found[at].count += 1;
            for (total, field) in found[at].sums.iter_mut().zip(sums) {
                let number = record.fields.get(*field).and_then(Value::as_f64);
                *total += number.unwrap_or_default();
            }
        }
        if by.is_none() && found.is_empty() {
            found.push(Tally {
                value: Value::Null,
                count: 0,
                sums: vec![0.0; sums.len()],
            });
        }
        Tally::sort(&mut found);
        Ok(found)
    }

    async fn other(&self, node: &str) -> Result<(Node, Level, Arc<dyn Host>)> {
        let found = hold(&self.of.others).get(node).cloned();
        let (node, of, people) = found.ok_or_else(|| Error::not_found(format!("node {node}")))?;
        let needs = Level::Read;
        let level = people.get(&self.user).copied();
        let level = level.ok_or(Error::NoAccess { needs })?;
        let eyes = Eyes {
            of,
            user: self.user.clone(),
            saves: None,
        };
        Ok((node, level, Arc::new(eyes)))
    }

    async fn peek(&self, node: &str) -> Result<Node> {
        let id = node.strip_prefix("node:").unwrap_or(node);
        let found = hold(&self.of.others).get(id).cloned();
        let (node, _, people) = found.ok_or_else(|| Error::not_found(format!("node {id}")))?;
        let needs = Level::Read;
        let may = people.contains_key(&self.user);
        may.then_some(node).ok_or(Error::NoAccess { needs })
    }

    async fn people(&self, text: &str) -> Result<Vec<Person>> {
        // Everybody in the made-up organization.
        let all = ["sam", "dana", "lee", "claude"];
        let text = text.to_lowercase();
        let found = all.into_iter().filter(|id| id.contains(&text));
        let found = found.map(|id| Person {
            id: id.into(),
            name: id[..1].to_uppercase() + &id[1..],
            email: format!("{id}@example.com"),
            zone: self.of.zone(id),
        });
        Ok(found.collect())
    }

    async fn changed(
        &self,
        _node: &str,
        kind: &str,
        after: i64,
        limit: usize,
    ) -> Result<Vec<Moved>> {
        let moved = hold(&self.of.moved);
        let these = moved
            .iter()
            .filter(|((k, _), (rev, _))| k == kind && *rev > after);
        let mut found: Vec<_> = these
            .map(|((_, id), (rev, removed))| Moved {
                id: id.clone(),
                rev: *rev,
                removed: *removed,
            })
            .collect();
        found.sort_by(|a, b| (a.rev, &a.id).cmp(&(b.rev, &b.id)));
        // Never ends in the middle of a revision, or the rest would be missed.
        if let Some(last) = found.get(limit.max(1) - 1).map(|m| m.rev) {
            found.retain(|m| m.rev <= last);
        }
        Ok(found)
    }

    async fn save(&self, _node: &str, outcome: Outcome) -> Result<()> {
        let not_here = || Error::broken("only a runner saves before it is done");
        let saves = self.saves.as_ref().ok_or_else(not_here)?;
        let (done, saved) = oneshot::channel();
        saves.send((outcome, done)).map_err(|_| not_here())?;
        saved.await.map_err(|_| not_here())?
    }

    async fn contents(&self, node: &str) -> Result<Option<Body>> {
        let blob = hold(&self.of.state).contents.clone();
        match blob {
            Some(blob) => self.blob(node, &blob.id).await.map(Some),
            None => Ok(None),
        }
    }

    async fn contents_from(&self, node: &str, from: u64) -> Result<Option<(Blob, Body)>> {
        let Some(blob) = hold(&self.of.state).contents.clone() else {
            return Ok(None);
        };
        let mut body = self.blob(node, &blob.id).await?;
        body.skip(from).await?;
        body.bytes = Some(blob.bytes.saturating_sub(from));
        Ok(Some((blob, body)))
    }

    async fn put_blob(&self, _node: &str, label: &str, mut body: Body) -> Result<Blob> {
        let mut bytes = Vec::new();
        let read = tokio::io::copy(&mut body.from, &mut bytes).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for b in &bytes {
            hash = (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        let blob = Blob {
            id: format!("blob{hash:016x}"),
            bytes: bytes.len() as u64,
        };
        hold(&self.of.blobs).insert(blob.id.clone(), (label.into(), bytes));
        Ok(blob)
    }

    async fn blob(&self, _node: &str, id: &str) -> Result<Body> {
        let found = hold(&self.of.blobs).get(id).map(|(_, b)| b.clone());
        found
            .map(Body::of)
            .ok_or_else(|| Error::not_found(format!("blob {id}")))
    }

    async fn settings(&self, _node: &str) -> Result<Value> {
        Ok(Value::Null)
    }

    async fn folder(&self, _node: &str) -> Result<PathBuf> {
        let mut folder = hold(&self.of.folder);
        if folder.is_none() {
            let made = tempfile::tempdir().map_err(|e| Error::broken(e.to_string()))?;
            *folder = Some(made);
        }
        let path = folder.as_ref().map(|f| f.path().to_owned());
        path.ok_or_else(|| Error::broken("there is no folder"))
    }

    async fn still(&self, _node: &str, needs: Level) -> Result<()> {
        // Somebody the test never mentioned has whatever level it gave them.
        let less = |level: &Level| *level < needs;
        let less = hold(&self.of.people).get(&self.user).is_some_and(less);
        if less || hold(&self.of.gone).contains(&self.user) {
            return Err(Error::NoAccess { needs });
        }
        Ok(())
    }

    async fn secret(&self, _node: &str, name: &str) -> Result<Option<String>> {
        let known = hold(&self.of.secrets).contains_key(name);
        Ok(known.then(|| stand_in(name)))
    }

    async fn name_secret(&self, _node: &str, field: &str, name: &str) -> Result<()> {
        let mut secrets = hold(&self.of.secrets);
        let typed = secrets.remove(field);
        let typed = typed.ok_or_else(|| Error::broken("nobody typed anything there"))?;
        secrets.insert(name.to_owned(), typed);
        Ok(())
    }

    async fn forget_secret(&self, _node: &str, name: &str) -> Result<()> {
        hold(&self.of.secrets).remove(name);
        Ok(())
    }

    async fn connect(&self, _node: &str, to: &Server) -> Result<Box<dyn Wire>> {
        // Tests start their own server on this computer.
        let what = format!("{}:{}", to.host, to.port);
        let secrets = hold(&self.of.secrets).clone();
        crate::wire::open(to, secrets)
            .await
            .map_err(|_| Error::Unavailable { what })
    }

    async fn connect_ssh(
        &self,
        _node: &str,
        _to: &Server,
        _sign_in: &SignIn,
    ) -> Result<(Box<dyn Wire>, String)> {
        Err(Error::unsupported(
            "SSH in the kit. Try it on the real core",
        ))
    }

    async fn mac_for(
        &self,
        _node: &str,
        secret: &str,
        _host: &str,
        before: &str,
        message: &[u8],
    ) -> Result<[u8; 32]> {
        // Something that depends on all of it. No server in the kit looks at it.
        let all = [secret.as_bytes(), before.as_bytes(), message];
        let mut out = [0_u8; 32];
        for (n, byte) in all.concat().iter().enumerate() {
            out[n % 32] = out[n % 32].wrapping_mul(31).wrapping_add(*byte);
        }
        Ok(out)
    }

    async fn lookup(&self, _node: &str, name: &str, kind: &str) -> Result<Vec<String>> {
        let asked = format!("{kind} {}", name.trim_end_matches('.').to_lowercase());
        hold(&self.of.asked).push(asked.clone());
        let what = "the name servers of the internet".to_owned();
        let world = hold(&self.of.world);
        if world.is_empty() {
            return Err(Error::Unavailable { what });
        }
        Ok(world.get(&asked).cloned().unwrap_or_default())
    }

    async fn known(&self, shape: &str, field: &str, value: &Value) -> Result<Vec<Known>> {
        let fits =
            |known: &&(String, Known)| known.0 == shape && known.1.fields.get(field) == Some(value);
        let mut out: Vec<_> = hold(&self.of.elsewhere)
            .iter()
            .filter(fits)
            .cloned()
            .collect();
        let state = hold(&self.of.state);
        for provides in self.of.provides.get().into_iter().flatten() {
            let Some(ours) = provides
                .fields
                .get(field)
                .filter(|_| provides.shape == shape)
            else {
                continue;
            };
            let records = state.records.values();
            let records = records.filter(|r| r.kind == provides.record);
            for record in records.filter(|r| r.fields.get(ours) == Some(value)) {
                let value = |(theirs, ours): (&String, &String)| {
                    Some((theirs.clone(), record.fields.get(ours)?.clone()))
                };
                let known = Known {
                    node: "node1".into(),
                    id: record.id.clone(),
                    fields: provides.fields.iter().filter_map(value).collect(),
                };
                out.push((shape.to_owned(), known));
            }
        }
        Ok(out.into_iter().map(|(_, known)| known).collect())
    }

    async fn mac(&self, _node: &str, secret: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        use base64::Engine as _;
        use hmac::{Hmac, KeyInit, Mac};
        let real = hold(&self.of.secrets).get(secret).cloned();
        let real = real.ok_or_else(|| Error::not_found(secret))?;
        let key = base64::engine::general_purpose::STANDARD.decode(real.trim());
        let key = key.unwrap_or_else(|_| real.into_bytes());
        let mac = Hmac::<sha2::Sha256>::new_from_slice(&key);
        let mut mac = mac.map_err(|e| Error::broken(e.to_string()))?;
        mac.update(bytes);
        Ok(mac.finalize().into_bytes().to_vec())
    }

    async fn key(&self, _node: &str, name: &str) -> Result<Vec<u8>> {
        let half = || "the half that signs".to_owned();
        hold(&self.of.secrets)
            .entry(name.into())
            .or_insert_with(half);
        Ok(format!("the public half of {name}").into_bytes())
    }

    async fn sign(&self, node: &str, name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        self.mac(node, name, bytes).await
    }

    async fn lent(&self, node: &str) -> Result<(Node, Arc<dyn Host>)> {
        let missing = || Error::not_found("a node that gives something to this one");
        let of = hold(&self.of.lends).get(node).cloned();
        let eyes = Eyes {
            of: of.ok_or_else(missing)?,
            user: String::new(),
            saves: None,
        };
        let node = Node {
            id: node.into(),
            kind: "another".into(),
            name: "another".into(),
        };
        Ok((node, Arc::new(eyes)))
    }

    async fn leave(&self, _node: &str, arrival: Arrival, bytes: Vec<u8>) -> Result<()> {
        let to = arrival.to.to_lowercase();
        let has = |(shape, known): &(String, Known)| {
            shape == "addresses" && known.fields.get("address") == Some(&to.as_str().into())
        };
        if !hold(&self.of.elsewhere).iter().any(has) {
            return Err(Error::not_found(format!("anybody at {}", arrival.to)));
        }
        hold(&self.of.brought).push((arrival, bytes));
        Ok(())
    }

    async fn memo(&self, _node: &str, runner: &str) -> Result<Value> {
        if self.saves.is_none() {
            return Err(Error::broken(
                "only a runner may ask what another one knows",
            ));
        }
        let state = hold(&self.of.state);
        Ok(state.memos.get(runner).cloned().unwrap_or_default())
    }

    // Not encrypted, but as picky as the real one about where it opens. The same
    // thing gives the same text here, because the kit asks everything twice.
    async fn seal(&self, node: &str, about: &str, bytes: &[u8]) -> Result<String> {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("{SEALED}{node}/{about}/{hex}"))
    }

    async fn unseal(&self, node: &str, about: &str, sealed: &str) -> Result<Vec<u8>> {
        let wrong = || Error::broken("something here cannot be opened");
        let hex = sealed.strip_prefix(&format!("{SEALED}{node}/{about}/"));
        let hex = hex.ok_or_else(wrong)?.as_bytes();
        let byte = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok();
        hex.chunks(2)
            .map(|two| byte(two).ok_or_else(wrong))
            .collect()
    }

    async fn fetch(&self, _node: &str, ask: Ask, most: Option<u64>) -> Result<Answer> {
        let how = if most.is_some() { " (public)" } else { "" };
        let mut line = format!("{} {}{how}", ask.method, ask.path);
        for (name, value) in &ask.headers {
            line += &format!("\n{name}: {value}");
        }
        for (name, real) in hold(&self.of.secrets).iter() {
            let filled = secret::reveal(line.as_bytes(), &stand_in(name), real);
            line = filled.map_or(line, |b| String::from_utf8_lossy(&b).into_owned());
        }
        hold(&self.of.asked).push(line);
        let mut answers = hold(&self.of.answers);
        if answers.is_empty() {
            return Err(Error::Unavailable { what: ask.path });
        }
        Ok(answers.remove(0))
    }

    async fn behind(&self, _node: &str) -> Result<Option<Behind>> {
        Ok(self.of.behind_now())
    }

    async fn happened(&self, _node: &str, after: Option<i64>, limit: usize) -> Result<News> {
        let all = hold(&self.of.news).clone();
        let after = after.unwrap_or(0);
        let mut items: Vec<_> = all.into_iter().filter(|it| it.number > after).collect();
        let more = items.len() > limit;
        items.truncate(limit);
        Ok(News {
            last: items.last().map_or(after, |last| last.number),
            items,
            more,
            left_out: 0,
        })
    }

    async fn ask(&self, _node: &str, errand: Errand) -> Result<Ran> {
        let mut errands = hold(&self.of.errands);
        if !errand.id.is_empty() && errands.iter().any(|it| it.id == errand.id) {
            // It was done, and its answer got lost.
            return Ok(Ran::default());
        }
        let mut ran = hold(&self.of.ran);
        let answer = match ran.is_empty() {
            false => ran.remove(0),
            // Whatever it asks for is there, and whoever asks may change it.
            true if errand.op == "get" => Ran {
                answer: json!({
                    "ref": errand.input.get("ref"),
                    "name": "somewhere",
                    "level": "write",
                }),
                ..Ran::default()
            },
            true => Ran::default(),
        };
        errands.push(errand);
        Ok(answer)
    }

    fn new_id(&self) -> String {
        format!("id{:06}", self.of.ids.fetch_add(1, Ordering::SeqCst))
    }
}
