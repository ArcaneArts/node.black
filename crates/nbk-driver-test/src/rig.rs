use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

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
    wakes: Mutex<BTreeMap<String, Time>>,
    opened: Mutex<Vec<String>>,
    secrets: Mutex<BTreeMap<String, String>>,
    folder: Mutex<Option<tempfile::TempDir>>,
    answers: Mutex<Vec<Answer>>,
    asked: Mutex<Vec<String>>,
    personal: Mutex<BTreeSet<String>>,
    ids: AtomicU64,
}

/// The memory, through the eyes of one person. Personal records are kept under
/// `person/id`, and nobody but that person gets them.
struct Eyes {
    of: Arc<Memory>,
    user: String,
}

/// What a secret looks like to a driver.
pub(crate) fn stand_in(name: &str) -> String {
    format!("<the {name}, which only the core knows>")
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
        let rig = Self {
            driver,
            kind,
            node,
            now: Mutex::new(1_798_128_000_000),
            host,
        };
        let outcome = rig
            .driver
            .create(&rig.cx("sam", Level::Admin), as_fields(input)?)
            .await?;
        rig.save(None, outcome).await?;
        hold(&rig.host.before).clear();
        Ok(rig)
    }

    /// A context, as the core would make it for this user.
    pub fn cx(&self, user: &str, level: Level) -> Cx {
        let caller = Caller {
            user: Some(user.into()),
            through: None,
            ai: false,
            level,
        };
        self.cx_for(caller)
    }

    /// A context for any kind of caller, such as an AI on somebody's account.
    pub fn cx_for(&self, caller: Caller) -> Cx {
        let eyes = Eyes {
            of: self.host.clone(),
            user: caller.user.clone().unwrap_or_default(),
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
        self.save_as(&cx, None, outcome).await?;
        Ok(reply)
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
        check_fields(&def.input, &call.input)?;
        // The driver never gets a secret, only something to use in its place.
        for f in def.input.iter().filter(|f| f.holds == Holds::Secret) {
            if let Some(value) = call.input.get_mut(&f.id).filter(|v| !v.is_null()) {
                let real = std::mem::replace(value, stand_in(&f.id).into());
                let real = real.as_str().unwrap_or_default().to_owned();
                hold(&self.host.secrets).insert(f.id.clone(), real);
            }
        }
        self.driver.act(cx, &call).await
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

    /// A change made on a device and sent later. It skips the actions, but not
    /// the checks.
    pub async fn from_device(&self, change: Change) -> Result<()> {
        let cx = self.cx("sam", Level::Write);
        self.save_as(&cx, None, Outcome::default().change(change))
            .await
    }

    /// Lets a runner run once.
    pub async fn run(&self, runner: &str) -> Result<()> {
        let cx = self.nobody();
        hold(&self.host.wakes).remove(runner);
        let memo = hold(&self.host.state)
            .memos
            .get(runner)
            .cloned()
            .unwrap_or_default();
        let outcome = self.driver.run(&cx, runner, memo).await?;
        self.save_as(&cx, Some(runner), outcome).await
    }

    fn nobody(&self) -> Cx {
        self.cx_for(Caller {
            user: None,
            through: None,
            ai: false,
            level: Level::Write,
        })
    }

    /// Moves the clock to each wake that comes before `until` and lets that
    /// runner run, as the core does.
    pub async fn wake_until(&self, until: Time) -> Result<()> {
        loop {
            let next = hold(&self.host.wakes)
                .iter()
                .map(|(runner, at)| (*at, runner.clone()))
                .min();
            let Some((at, runner)) = next.filter(|(at, _)| *at <= until) else {
                *hold(&self.now) = until;
                return Ok(());
            };
            let now = self.now().max(at);
            *hold(&self.now) = now;
            self.run(&runner).await?;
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
        mut outcome: Outcome,
    ) -> Result<()> {
        let mut next = hold(&self.host.state).clone();
        let mut lines = Vec::new();
        // What people define comes first, because the rest is checked by it.
        if let Some(by) = &self.kind.defined_by {
            outcome.changes.sort_by_key(|c| kind_of(c) != Some(by));
        }
        for change in outcome.changes {
            let mine = kind_of(&change).is_some_and(|k| self.host.is_personal(k));
            if !mine && cx.caller.level < Level::Write {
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
            let def = self.kind_with(&next)?;
            let (kind, id) = match change {
                Change::Put(record) => self.put(&def, &mut next, record)?,
                Change::Patch(patch) => {
                    let key = (patch.kind.clone(), patch.id.clone());
                    let old = next.records.get(&key).cloned();
                    let mut record =
                        old.ok_or_else(|| Error::not_found(format!("{} {}", key.0, key.1)))?;
                    record.fields.extend(patch.fields);
                    self.put(&def, &mut next, record)?
                }
                Change::Remove { kind, id } => {
                    let gone = next.records.remove(&(kind.clone(), id.clone()));
                    gone.ok_or_else(|| Error::not_found(format!("{kind} {id}")))?;
                    (kind, id)
                }
                Change::Contents(blob) if self.kind.sync == SyncWay::File => {
                    self.has_blob(&blob.id)?;
                    next.contents = Some(blob);
                    continue;
                }
                Change::Contents(_) => return Err(Error::broken("only a file kind has contents")),
            };
            let after = next.records.get(&(kind.clone(), id)).cloned();
            let after = after.map(|r| self.host.without_person(r));
            self.driver.check(cx, &kind, after.as_ref()).await?;
        }
        for line in outcome.activity {
            lines.push(self.line(&line)?);
        }
        let mut told = Vec::new();
        for notice in outcome.notices {
            told.push((notice.to.clone(), self.notice(&notice)?));
        }
        for wake in &outcome.wakes {
            if self.kind.runners.iter().all(|r| r.id != wake.runner) {
                let why = format!("runner {} is not in the manifest", wake.runner);
                return Err(Error::broken(why));
            }
        }
        if let Some(runner) = runner {
            next.memos.insert(runner.into(), outcome.memo);
        }
        let old = std::mem::replace(&mut *hold(&self.host.state), next);
        hold(&self.host.before).push(old);
        hold(&self.host.activity).extend(lines);
        hold(&self.host.notices).extend(told);
        for wake in outcome.wakes {
            let mut wakes = hold(&self.host.wakes);
            let at = wakes.entry(wake.runner).or_insert(wake.at);
            *at = wake.at.min(*at);
        }
        Ok(())
    }

    fn put(&self, kind: &Kind, next: &mut State, mut record: Record) -> Result<(String, String)> {
        let def = kind.record(&record.kind);
        let def =
            def.ok_or_else(|| Error::broken(format!("{} is not in the manifest", record.kind)))?;
        check_fields(&def.fields, &record.fields)?;
        record.fields.retain(|_, v| !v.is_null());
        for id in def.blobs(&record.fields) {
            self.has_blob(id)?;
        }
        let key = (record.kind.clone(), record.id.clone());
        next.records.insert(key.clone(), record);
        Ok(key)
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
        if let Some(old) = hold(&self.host.before).pop() {
            *hold(&self.host.state) = old;
        }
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

    /// When each runner was asked to run.
    pub fn wakes(&self) -> BTreeMap<String, Time> {
        hold(&self.host.wakes).clone()
    }

    /// What the next request to another server will get as its answer.
    pub fn will_answer(&self, answer: Answer) {
        hold(&self.host.answers).push(answer);
    }

    /// Every request the driver made to another server, with secrets filled in
    /// as they would be on the way out.
    pub fn asked(&self) -> Vec<String> {
        hold(&self.host.asked).clone()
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
        all.filter(|r| query.holds(r) && (!mine || r.id.starts_with(&own)))
            .cloned()
            .map(|r| self.of.without_person(r))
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

    async fn contents(&self, node: &str) -> Result<Option<Vec<u8>>> {
        let blob = hold(&self.of.state).contents.clone();
        match blob {
            Some(blob) => self.blob(node, &blob.id).await.map(Some),
            None => Ok(None),
        }
    }

    async fn put_blob(&self, _node: &str, label: &str, bytes: Vec<u8>) -> Result<Blob> {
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

    async fn blob(&self, _node: &str, id: &str) -> Result<Vec<u8>> {
        let found = hold(&self.of.blobs).get(id).map(|(_, bytes)| bytes.clone());
        found.ok_or_else(|| Error::not_found(format!("blob {id}")))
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

    async fn secret(&self, _node: &str, name: &str) -> Result<Option<String>> {
        let known = hold(&self.of.secrets).contains_key(name);
        Ok(known.then(|| stand_in(name)))
    }

    async fn connect(&self, _node: &str, to: &Server) -> Result<Box<dyn Wire>> {
        // Tests start their own server on this computer.
        let what = format!("{}:{}", to.host, to.port);
        let secrets = hold(&self.of.secrets).clone();
        crate::wire::open(to, secrets)
            .await
            .map_err(|_| Error::Unavailable { what })
    }

    async fn fetch(&self, _node: &str, ask: Ask) -> Result<Answer> {
        let mut line = format!("{} {}", ask.method, ask.path);
        for (name, value) in &ask.headers {
            line += &format!("\n{name}: {value}");
        }
        for (name, real) in hold(&self.of.secrets).iter() {
            line = line.replace(&stand_in(name), real);
        }
        hold(&self.of.asked).push(line);
        let mut answers = hold(&self.of.answers);
        if answers.is_empty() {
            return Err(Error::Unavailable { what: ask.path });
        }
        Ok(answers.remove(0))
    }

    fn new_id(&self) -> String {
        format!("id{:06}", self.of.ids.fetch_add(1, Ordering::SeqCst))
    }
}
