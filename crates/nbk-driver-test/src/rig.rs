use nbk_driver::*;
use std::collections::BTreeMap;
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
    opened: Mutex<Vec<String>>,
    ids: AtomicU64,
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
            level,
        };
        Cx::new(
            self.node.clone(),
            caller,
            *hold(&self.now),
            self.host.clone(),
        )
    }

    /// Uses an action, with every check the core makes.
    pub async fn act(
        &self,
        level: Level,
        action: &str,
        on: Option<&str>,
        input: Value,
    ) -> Result<Value> {
        let outcome = self.try_act(level, action, on, input).await?;
        let reply = outcome.reply.clone();
        self.save(None, outcome).await?;
        Ok(reply)
    }

    pub(crate) async fn try_act(
        &self,
        level: Level,
        action: &str,
        on: Option<&str>,
        input: Value,
    ) -> Result<Outcome> {
        let def = self
            .kind
            .action(action)
            .ok_or_else(|| Error::not_found(format!("action {action}")))?;
        if level < def.needs {
            return Err(Error::NoAccess { needs: def.needs });
        }
        let cx = self.cx("sam", level);
        let on = match (&def.on, on) {
            (Some(kind), Some(id)) => Some(cx.record(kind, id).await?),
            (Some(kind), None) => return Err(Error::bad_input("on", format!("needs a {kind}"))),
            (None, _) => None,
        };
        let input = as_fields(input)?;
        check_fields(&def.input, &input)?;
        self.driver
            .act(
                &cx,
                &Call {
                    action: action.into(),
                    on,
                    input,
                },
            )
            .await
    }

    /// A change made on a device and sent later. It skips the actions, but not
    /// the checks.
    pub async fn from_device(&self, change: Change) -> Result<()> {
        self.save(None, Outcome::default().change(change)).await
    }

    /// Lets a runner run once.
    pub async fn run(&self, runner: &str) -> Result<()> {
        let mut cx = self.cx("", Level::Write);
        cx.caller.user = None;
        let memo = hold(&self.host.state)
            .memos
            .get(runner)
            .cloned()
            .unwrap_or_default();
        let outcome = self.driver.run(&cx, runner, memo).await?;
        self.save(Some(runner), outcome).await
    }

    /// Saves all of an outcome, or refuses all of it.
    pub(crate) async fn save(&self, runner: Option<&str>, outcome: Outcome) -> Result<()> {
        let mut next = hold(&self.host.state).clone();
        let mut lines = Vec::new();
        for change in outcome.changes {
            let (kind, id) = match change {
                Change::Put(record) => self.put(&mut next, record)?,
                Change::Patch(patch) => {
                    let key = (patch.kind.clone(), patch.id.clone());
                    let old = next.records.get(&key).cloned();
                    let mut record =
                        old.ok_or_else(|| Error::not_found(format!("{} {}", key.0, key.1)))?;
                    record.fields.extend(patch.fields);
                    self.put(&mut next, record)?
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
            let after = next.records.get(&(kind.clone(), id));
            self.driver
                .check(&self.cx("sam", Level::Write), &kind, after)
                .await?;
        }
        for line in outcome.activity {
            lines.push(self.line(&line)?);
        }
        if let Some(runner) = runner {
            next.memos.insert(runner.into(), outcome.memo);
        }
        let old = std::mem::replace(&mut *hold(&self.host.state), next);
        hold(&self.host.before).push(old);
        hold(&self.host.activity).extend(lines);
        Ok(())
    }

    fn put(&self, next: &mut State, mut record: Record) -> Result<(String, String)> {
        let def = self.kind.record(&record.kind);
        let def =
            def.ok_or_else(|| Error::broken(format!("{} is not in the manifest", record.kind)))?;
        check_fields(&def.fields, &record.fields)?;
        record.fields.retain(|_, v| !v.is_null());
        for f in def.fields.iter().filter(|f| f.holds == Holds::Blob) {
            if let Some(id) = record.fields.get(&f.id).and_then(Value::as_str) {
                self.has_blob(id)?;
            }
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
        let mut rest = def
            .ok_or_else(|| Error::broken(format!("activity {} is not in the manifest", said.id)))?
            .text
            .as_str();
        let mut out = String::new();
        while let Some((before, (name, after))) = rest
            .split_once('{')
            .and_then(|(b, r)| Some((b, r.split_once('}')?)))
        {
            let value = said.values.get(name).filter(|v| !v.is_null());
            let value = value.ok_or_else(|| {
                Error::broken(format!("activity {} has no value for {name}", said.id))
            })?;
            out.push_str(before);
            out.push_str(
                &value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned),
            );
            rest = after;
        }
        Ok(out + rest)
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

    /// Every record of a type, by ID.
    pub fn records(&self, kind: &str) -> Vec<Record> {
        hold(&self.host.state)
            .records
            .values()
            .filter(|r| r.kind == kind)
            .cloned()
            .collect()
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
            let named = |r: &Record| r.fields.values().any(|v| v.as_str() == Some(id));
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

pub(crate) fn as_fields(input: Value) -> Result<Fields> {
    match input {
        Value::Object(fields) => Ok(fields),
        Value::Null => Ok(Fields::new()),
        _ => Err(Error::bad_input("input", "must be named values")),
    }
}

#[async_trait]
impl Host for Memory {
    async fn record(&self, _node: &str, kind: &str, id: &str) -> Result<Option<Record>> {
        Ok(hold(&self.state)
            .records
            .get(&(kind.into(), id.into()))
            .cloned())
    }

    async fn records(&self, _node: &str, q: &Query) -> Result<Vec<Record>> {
        let mut found: Vec<_> = hold(&self.state)
            .records
            .values()
            .filter(|r| r.kind == q.kind)
            .cloned()
            .collect();
        if let Some(by) = &q.by {
            found.retain(|r| {
                r.number(by).is_some_and(|n| {
                    q.from.is_none_or(|from| n >= from) && q.to.is_none_or(|to| n < to)
                })
            });
            found.sort_by_key(|r| (r.number(by), r.id.clone()));
        }
        if let Some(after) = &q.after {
            let skip = found
                .iter()
                .position(|r| r.id == *after)
                .map_or(0, |i| i + 1);
            found.drain(..skip);
        }
        found.truncate(q.limit);
        Ok(found)
    }

    async fn contents(&self, node: &str) -> Result<Option<Vec<u8>>> {
        let blob = hold(&self.state).contents.clone();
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
        hold(&self.blobs).insert(blob.id.clone(), (label.into(), bytes));
        Ok(blob)
    }

    async fn blob(&self, _node: &str, id: &str) -> Result<Vec<u8>> {
        let found = hold(&self.blobs).get(id).map(|(_, bytes)| bytes.clone());
        found.ok_or_else(|| Error::not_found(format!("blob {id}")))
    }

    async fn settings(&self, _node: &str) -> Result<Value> {
        Ok(Value::Null)
    }

    fn new_id(&self) -> String {
        format!("id{:06}", self.ids.fetch_add(1, Ordering::SeqCst))
    }
}
