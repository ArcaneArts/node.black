//! The operations about jobs.

use crate::attend::live;
use crate::clean::{clean, plain};
use crate::engine::{tags, waiting_until};
use crate::store::{State, Turn, Wanted};
use crate::{Inner, Jobs, hold, store, wrong};
use nbk_core::op::{self, Get, Read};
use nbk_core::*;
use nbk_driver::{JobAsk, async_trait};
use nbk_link::words::jobs::{Spec, is_below};
use nbk_tree::Asked;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

/// How many jobs are on a page when nobody says, and at most.
const PAGE: usize = 50;
const LONGEST_PAGE: usize = 200;
/// How much of what a job printed goes in one answer.
const PIECE: u64 = 256 << 10;
/// The longest that somebody can wait for something new.
const LONGEST_WAIT: u32 = 25;
/// The most that one job may be, apart from its files.
const LONGEST: usize = 1 << 20;
/// The same for its files together.
const FILES: u64 = 4 << 30;
const MOST_FILES: usize = 10_000;
/// How often something can be tried, and how long it can take.
const MOST_TRIES: u32 = 100;
const LONGEST_LIMIT: u32 = 7 * 24 * 3600;
const LIMIT: u32 = 3600;
const WAIT: u32 = 10;

fn state(state: State) -> JobState {
    match state {
        State::Waiting => JobState::Waiting,
        State::Running => JobState::Running,
        State::Done => JobState::Done,
        State::Failed => JobState::Failed,
        State::Stopped => JobState::Stopped,
    }
}

/// The beginning of what a job runs, to call it by.
fn title_for(spec: &Spec) -> String {
    let run = spec.run.as_deref().unwrap_or_default();
    let line = run.lines().map(str::trim).find(|line| !line.is_empty());
    let whole = match line {
        Some(line) => line.to_owned(),
        None if !spec.args.is_empty() => spec.args.join(" "),
        None => spec.image.clone().unwrap_or_default(),
    };
    nbk_link::words::tidy(&whole)
}

/// Checks everything about a job that is the same whoever asks for it.
fn check(spec: &Spec) -> Result<()> {
    let bad = |field: &str, why: &str| Err(Error::bad_input(field, why));
    if spec.image.is_none() && spec.run.is_none() && spec.args.is_empty() && !spec.steps {
        return bad(
            "run",
            "is needed, or an image that does something by itself",
        );
    }
    if spec.run.is_some() && !spec.args.is_empty() {
        return bad("args", "are for a program, and there is a script already");
    }
    if serde_json::to_string(spec).map_err(wrong)?.len() > LONGEST {
        return bad("run", "is too long. Send it as a file");
    }
    for name in spec.env.keys().chain(spec.secrets.keys()) {
        let mut signs = name.chars();
        let first = signs
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        if !first || !signs.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            let field = if spec.secrets.contains_key(name) {
                "secrets"
            } else {
                "env"
            };
            return bad(field, "have names of letters, digits and _");
        }
    }
    let odd = |text: &String| text.contains('\0');
    if spec.env.values().chain(spec.secrets.values()).any(odd) {
        return bad("env", "cannot hold a zero byte");
    }
    for secret in spec.secrets.values() {
        if secret.trim().len() < 4 {
            return bad(
                "secrets",
                "need at least 4 letters, or they cannot be taken out of what the job prints",
            );
        }
    }
    if let Some(path) = spec.keep.iter().find(|path| !is_below(path)) {
        let why = format!("{path:?} is no path below where the job starts, such as dist/app.zip");
        return Err(Error::bad_input("keep", why));
    }
    Ok(())
}

/// Removes files that turned out to be of no use.
struct Unless(Option<PathBuf>);

impl Drop for Unless {
    fn drop(&mut self) {
        if let Some(folder) = &self.0 {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

impl Inner {
    /// Takes in the files of a job, one after the other.
    async fn take_files(
        &self,
        id: &str,
        files: Vec<(String, Bytes)>,
    ) -> Result<Vec<(String, u64)>> {
        let _turn = self.taking.acquire().await.map_err(wrong)?;
        let folder = self.store.folder(id);
        let places: Vec<_> = (0..files.len()).map(|n| self.store.file(id, n)).collect();
        let work = move || {
            std::fs::create_dir_all(&folder).map_err(wrong)?;
            let (mut out, mut sum) = (Vec::new(), 0);
            for ((to, bytes), place) in files.into_iter().zip(places) {
                let mut file = File::create(&place).map_err(wrong)?;
                let left = FILES.saturating_sub(sum);
                let long = std::io::copy(&mut bytes.take(left + 1), &mut file).map_err(wrong)?;
                if long > left {
                    return Err(Error::bad_input("files", "are too large together"));
                }
                file.flush().and_then(|()| file.sync_all()).map_err(wrong)?;
                sum += long;
                out.push((to, long));
            }
            Ok(out)
        };
        tokio::task::spawn_blocking(work).await.map_err(wrong)?
    }

    async fn start_job(
        self: &Arc<Self>,
        caller: &Caller,
        ask: op::StartJob,
        id: Option<String>,
    ) -> Result<Job> {
        let passed = self.tree().pass(caller, &ask.clone().into()).await?;
        let id = match id {
            // The same request again is the same job.
            Some(request) => {
                let who = [
                    passed.who.user.as_str(),
                    passed.who.through.as_deref().unwrap_or(""),
                ];
                let all = Sha256::digest([who[0], who[1], &request].join("\n"));
                all[..12].iter().map(|b| format!("{b:02x}")).collect()
            }
            None => new_id()?,
        };
        // The same request again is the same job, but only for somebody who may
        // still see it. It can belong to another node than this one asks about, and
        // whoever lost access to that must not get it back through the same request.
        if self.store.job(&id)?.is_some() {
            return self.one(caller, &id).await;
        }
        let mut spec = Spec {
            image: ask
                .image
                .map(|image| image.trim().to_owned())
                .filter(|it| !it.is_empty()),
            run: ask.run.filter(|run| !run.trim().is_empty()),
            args: ask.args,
            env: ask.env,
            secrets: ask
                .secrets
                .iter()
                .map(|(name, it)| (name.clone(), it.reveal().to_owned()))
                .collect(),
            keep: ask.keep,
            cores: ask.cores.unwrap_or(1).max(1),
            memory: ask.memory,
            limit: 1000 * u64::from(ask.limit.unwrap_or(LIMIT).clamp(1, LONGEST_LIMIT)),
            steps: false,
            door: None,
        };
        check(&spec)?;
        let secrets = std::mem::take(&mut spec.secrets);

        // At a computer it is for that one.
        let mut computer = match &ask.computer {
            Some(computer) => {
                let look = Get {
                    r#ref: computer.clone(),
                };
                let node = self.tree().pass(caller, &look.into()).await?.node;
                self.tree().dialer(&node).await?;
                Some(node)
            }
            None => None,
        };
        if computer.is_none() && self.tree().dialer(&passed.node).await.is_ok() {
            computer = Some(passed.node.clone());
        }
        let into = match (&ask.into, spec.keep.is_empty()) {
            (_, true) => None,
            (Some(into), false) => Some(into.clone()),
            (None, false) => Some(Target::Ref(passed.node.clone().into())),
        };
        let into = match into {
            None => None,
            Some(into) => {
                let get = Get { r#ref: into };
                let entry = nbk_core::ask(&*self.core, caller, get).await?;
                if !entry.holds_nodes {
                    let why = "is needed for what the job leaves. Say which folder";
                    return Err(Error::bad_input("into", why));
                }
                if entry.level < Some(Level::Write) {
                    let needs = Level::Write;
                    return Err(Error::NoAccess { needs });
                }
                Some(entry.r#ref.node)
            }
        };

        if ask.files.len() > MOST_FILES {
            return Err(Error::bad_input(
                "files",
                "are too many. Pack them into one",
            ));
        }
        let mut files = Vec::new();
        for file in ask.files {
            if !is_below(&file.to) {
                let why = format!("{:?} is no path for a file, such as src/main.rs", file.to);
                return Err(Error::bad_input("files", why));
            }
            let read = Read {
                r#ref: file.from,
                rev: None,
                from: None,
                to: None,
                r#as: None,
                blob: None,
            };
            let (_, bytes) = self.core.open(caller, read).await?;
            files.push((file.to, bytes));
        }
        let mut unless = Unless(Some(self.store.folder(&id)));
        let files = self.take_files(&id, files).await?;
        let title = ask.title.map(|title| nbk_link::words::tidy(&title));
        let wanted = Wanted {
            who: passed.who,
            title: title
                .filter(|it| !it.is_empty())
                .unwrap_or_else(|| title_for(&spec)),
            spec,
            tags: tags(&ask.tags)?,
            computer,
            tries: ask.tries.unwrap_or(1).clamp(1, MOST_TRIES),
            wait: 1000 * Time::from(ask.wait.unwrap_or(WAIT)),
            files,
            into,
            by_hand: true,
            over: None,
            borrowed: BTreeMap::new(),
            secrets: secrets.keys().cloned().collect(),
            door: None,
        };
        let sealed = self.seal(&id, &secrets).await?;
        self.store
            .add(&id, &passed.node, &wanted, sealed, self.now())?;
        unless.0 = None;
        self.is_new(&passed.node, &id);
        self.one(caller, &id).await
    }

    fn is_new(&self, node: &NodeId, id: &str) {
        self.tree().ring_job(node, id);
        self.bell.notify_one();
    }

    /// The same for one that a driver asked for.
    pub async fn take_in(&self, asked: &Asked) -> Result<()> {
        let id = &asked.job.id;
        let known = self.store.job(id)?;
        if asked.job.stop {
            // Only one of the same node.
            if let Some(job) = known.filter(|job| job.node == asked.node) {
                let why = format!("{} stopped it", asked.who.name);
                match hold(&self.live).get(id).cloned() {
                    Some(live) => live.stop(&why, State::Stopped),
                    None if !job.state.is_over() => {
                        self.is_over(&job, State::Stopped, Some(why))?;
                    }
                    None => {}
                }
            }
            return Ok(());
        }
        if known.is_some() {
            return Ok(());
        }
        let mut files = Vec::new();
        for file in &asked.job.files {
            if !is_below(&file.to) {
                let why = format!("{:?} is no path for a file", file.to);
                return Err(Error::bad_input("files", why));
            }
            files.push((
                file.to.clone(),
                self.tree().bytes_for_job(&file.blob).await?,
            ));
        }
        let wanted = self.wanted_by_a_driver(asked, vec![]);
        check(&wanted.spec)?;
        tags(&asked.job.tags)?;
        for named in [&asked.job.into, &asked.job.computer].into_iter().flatten() {
            let node = named
                .parse::<Ref>()
                .map_err(|_| Error::bad_input("ref", "is no ref"))?;
            if self.tree().is_gone(&node.node).await? {
                return Err(Error::not_found(named.clone()));
            }
        }
        let files = self.take_files(id, files).await?;
        let wanted = Wanted { files, ..wanted };
        self.store.add(id, &asked.node, &wanted, None, self.now())?;
        self.is_new(&asked.node, id);
        Ok(())
    }

    /// What a driver asked for, in our words.
    pub fn wanted_by_a_driver(&self, asked: &Asked, files: Vec<(String, u64)>) -> Wanted {
        let JobAsk {
            title,
            image,
            run,
            args,
            env,
            secrets,
            keep,
            into,
            tags: wants,
            computer,
            cores,
            memory,
            limit,
            tries,
            wait,
            over,
            steps,
            door,
            ..
        } = asked.job.clone();
        let node = |it: Option<String>| it.and_then(|it| it.parse::<Ref>().ok()).map(|it| it.node);
        let spec = Spec {
            image,
            run,
            args,
            env,
            secrets: BTreeMap::new(),
            keep,
            cores: cores.max(1),
            memory,
            limit: 1000 * u64::from(limit.unwrap_or(LIMIT).clamp(1, LONGEST_LIMIT)),
            steps,
            door: None,
        };
        let title = nbk_link::words::tidy(&title);
        Wanted {
            who: asked.who.clone(),
            title: if title.is_empty() {
                title_for(&spec)
            } else {
                title
            },
            spec,
            tags: tags(&wants).unwrap_or_default(),
            computer: node(computer),
            tries: tries.clamp(1, MOST_TRIES),
            wait: 1000 * Time::from(wait.unwrap_or(WAIT)),
            files,
            into: node(into),
            by_hand: false,
            over,
            secrets: secrets.keys().cloned().collect(),
            borrowed: secrets,
            door,
        }
    }

    /// A job, if the caller can open the node it belongs to. For everybody else there
    /// is none.
    async fn find(&self, caller: &Caller, id: &str, needs: Level) -> Result<store::Job> {
        let missing = || Error::not_found(format!("job {id}"));
        let job = self.store.job(id)?.ok_or_else(missing)?;
        match self.level(caller, &job.node).await? {
            None => Err(missing()),
            Some(level) if level < needs => Err(Error::NoAccess { needs }),
            Some(_) => Ok(job),
        }
    }

    /// What somebody may do at a node. One whose connection ended hears that.
    async fn level(&self, caller: &Caller, node: &NodeId) -> Result<Option<Level>> {
        nbk_core::ask(&*self.core, caller, op::GetMe {}).await?;
        self.tree().level_of(caller, node).await
    }

    async fn one(&self, caller: &Caller, id: &str) -> Result<Job> {
        let job = self.find(caller, id, Level::Read).await?;
        self.job(caller, job).await
    }

    /// A job the way somebody may see it.
    async fn job(&self, caller: &Caller, job: store::Job) -> Result<Job> {
        let level = self.tree().level_of(caller, &job.node).await?;
        let mut names = HashMap::new();
        self.shown(caller, job, level >= Some(Level::Write), &mut names)
            .await
    }

    async fn shown(
        &self,
        caller: &Caller,
        job: store::Job,
        yours: bool,
        names: &mut HashMap<NodeId, Option<Crumb>>,
    ) -> Result<Job> {
        let mut named = async |node: &NodeId| -> Result<Option<Crumb>> {
            if let Some(known) = names.get(node) {
                return Ok(known.clone());
            }
            let name = self.tree().name_for(caller, node).await?;
            names.insert(node.clone(), name.clone());
            Ok(name)
        };
        let mut turns = Vec::new();
        for Turn {
            turn,
            computer,
            began,
            ended,
            how,
        } in self.store.turns(&job.id)?
        {
            turns.push(JobTurn {
                turn,
                computer: named(&computer).await?,
                began,
                ended,
                code: how.ended.code,
                why: how.ended.why,
                lost: how.lost,
                refused: how.refused,
            });
        }
        let computer = match &job.wanted.computer {
            Some(computer) => named(computer).await?,
            None => None,
        };
        let wanted = job.wanted;
        Ok(Job {
            r#ref: job.node.clone().into(),
            title: wanted.title,
            state: state(job.state),
            why: job.why,
            who: self.tree().who_is(&wanted.who).await?,
            automatic: !wanted.by_hand,
            asked: job.asked,
            due: waiting_until(job.state, job.due, self.now(), turns.is_empty()),
            ended: job.ended,
            image: wanted.spec.image,
            run: wanted.spec.run,
            args: wanted.spec.args,
            env: wanted.spec.env,
            secrets: wanted.secrets,
            files: wanted.files.into_iter().map(|(to, _)| to).collect(),
            keep: wanted.spec.keep,
            left: job
                .left
                .iter()
                .filter_map(|left| left.parse().ok())
                .collect(),
            tags: wanted.tags,
            computer,
            cores: wanted.spec.cores,
            memory: wanted.spec.memory,
            limit: (wanted.spec.limit / 1000) as u32,
            tries: wanted.tries,
            turns,
            yours,
            id: job.id,
        })
    }

    async fn jobs(&self, caller: &Caller, ask: op::Jobs) -> Result<Page<Job>> {
        nbk_core::ask(&*self.core, caller, op::GetMe {}).await?;
        let mut only = Vec::new();
        for target in [ask.r#ref, ask.computer] {
            only.push(match target {
                None => None,
                Some(target) => {
                    let look = Get { r#ref: target };
                    Some(self.tree().pass(caller, &look.into()).await?.node)
                }
            });
        }
        let computer = only.pop().flatten();
        let node = only.pop().flatten();
        let limit = ask.limit.unwrap_or(PAGE).clamp(1, LONGEST_PAGE);
        let mut before = match &ask.after {
            None => i64::MAX,
            Some(after) => {
                let wrong = |_| Error::bad_input("after", "is not from here");
                after.parse().map_err(wrong)?
            }
        };
        let (mut levels, mut names) = (HashMap::new(), HashMap::new());
        let mut items = Vec::new();
        loop {
            let page = self.store.list(node.as_ref(), before, LONGEST_PAGE)?;
            let Some(last) = page.last() else {
                return Ok(Page { items, next: None });
            };
            let end = last.number;
            for job in page {
                before = job.number;
                if ask.state.is_some_and(|wanted| wanted != state(job.state)) {
                    continue;
                }
                if !levels.contains_key(&job.node) {
                    let level = self.tree().level_of(caller, &job.node).await?;
                    levels.insert(job.node.clone(), level);
                }
                let Some(level) = levels[&job.node] else {
                    continue;
                };
                if let Some(computer) = &computer {
                    let turns = self.store.turns(&job.id)?;
                    let there = turns.iter().any(|turn| turn.computer == *computer);
                    if !there && job.wanted.computer.as_ref() != Some(computer) {
                        continue;
                    }
                }
                items.push(
                    self.shown(caller, job, level >= Level::Write, &mut names)
                        .await?,
                );
                if items.len() >= limit {
                    // Nobody learns from this whether there is more that they cannot
                    // see: the next page may be empty.
                    let next = Some(before.to_string());
                    return Ok(Page { items, next });
                }
            }
            before = end;
        }
    }

    async fn output(&self, caller: &Caller, ask: op::JobOutput) -> Result<Printed> {
        let job = self.find(caller, &ask.id, Level::Read).await?;
        let turns = self.store.turns(&job.id)?;
        let mut tried = turns.iter().filter(|turn| !turn.how.refused);
        let turn = ask
            .turn
            .or(tried.next_back().map(|turn| turn.turn))
            .unwrap_or(0);
        let place = self.store.printed(&job.id, turn);
        let live = live(self, &job.id).filter(|live| live.turn == turn);
        let size = || place.metadata().map_or(0, |file| file.len());
        let from = match (ask.after, ask.last) {
            (Some(after), _) => after,
            (None, Some(last)) => size().saturating_sub(last),
            (None, None) => 0,
        };
        let wait = ask.wait.unwrap_or(0).min(LONGEST_WAIT);
        if size() <= from && wait > 0 && !job.state.is_over() {
            let wait = Duration::from_secs(wait.into());
            match &live {
                Some(live) => {
                    let mut printed = live.printed.subscribe();
                    let more = printed.wait_for(|long| *long > from);
                    let _ = timeout(wait, async {
                        tokio::select! {
                            _ = more => {}
                            // The end is news as well.
                            () = self.turn_ends(&job.id, turn) => {}
                        }
                    })
                    .await;
                }
                None => {
                    let _ = timeout(wait, self.until_tried(&job.id, turn)).await;
                }
            }
        }
        // Whoever waited may not see it any more.
        let job = self.find(caller, &ask.id, Level::Read).await?;
        let turns = self.store.turns(&job.id)?;
        let done = turns
            .iter()
            .any(|one| one.turn == turn && one.ended.is_some());
        let over = done || job.state.is_over();
        let (text, next) = tokio::task::spawn_blocking(move || piece(&place, from, over))
            .await
            .map_err(wrong)??;
        let all = next
            >= self
                .store
                .printed(&job.id, turn)
                .metadata()
                .map_or(0, |it| it.len());
        let text = clean(&text);
        Ok(Printed {
            turn,
            text: if ask.plain { plain(&text) } else { text },
            from,
            next,
            over: over && all,
            state: state(job.state),
        })
    }

    /// Waits until a try is over.
    async fn turn_ends(&self, job: &str, turn: u32) {
        while live(self, job).is_some_and(|live| live.turn == turn) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// Waits until there is another try than this one, or none will come. It looks
    /// at what is written down, because one that takes no time at all is over
    /// before anybody sees it running.
    async fn until_tried(&self, job: &str, turn: u32) {
        let later = || -> Result<bool> {
            let turns = self.store.turns(job)?;
            let tried = turns.iter().any(|one| one.turn > turn && !one.how.refused);
            Ok(tried || self.store.job(job)?.is_none_or(|job| job.state.is_over()))
        };
        // Whatever is wrong with it, whoever waits hears it from what comes next.
        while matches!(later(), Ok(false)) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    async fn stop(&self, caller: &Caller, id: &str) -> Result<Job> {
        let job = self.find(caller, id, Level::Write).await?;
        let who = self
            .tree()
            .pass(
                caller,
                &Get {
                    r#ref: job.node.clone().into(),
                }
                .into(),
            )
            .await?;
        let why = format!("{} stopped it", who.who.name);
        let live = hold(&self.live).get(id).cloned();
        match live {
            Some(live) => {
                live.stop(&why, State::Stopped);
                // Most of the time it is over before anybody notices the wait.
                let _ = timeout(Duration::from_secs(8), self.turn_ends(id, live.turn)).await;
            }
            None if !job.state.is_over() => self.is_over(&job, State::Stopped, Some(why))?,
            None => {}
        }
        self.one(caller, id).await
    }

    async fn again(&self, caller: &Caller, id: &str, request: Option<String>) -> Result<Job> {
        let job = self.find(caller, id, Level::Write).await?;
        if !job.state.is_over() {
            return Err(Error::refused("it is not over yet"));
        }
        if !job.wanted.secrets.is_empty() && job.wanted.borrowed.is_empty() {
            let why = "its secrets are gone. Start a new one, and enter them again";
            return Err(Error::refused(why));
        }
        let get = Get {
            r#ref: job.node.clone().into(),
        };
        let who = self.tree().pass(caller, &get.into()).await?.who;
        let new = match request {
            Some(request) => {
                let all = Sha256::digest([who.user.as_str(), id, &request].join("\n"));
                all[..12].iter().map(|b| format!("{b:02x}")).collect()
            }
            None => new_id()?,
        };
        if self.store.job(&new)?.is_none() {
            let mut unless = Unless(Some(self.store.folder(&new)));
            let (from, to) = (self.store.folder(id), self.store.folder(&new));
            let count = job.wanted.files.len();
            let copy = move || {
                std::fs::create_dir_all(&to).map_err(wrong)?;
                for number in 0..count {
                    let name = format!("in-{number}");
                    std::fs::copy(from.join(&name), to.join(&name)).map_err(wrong)?;
                }
                Ok::<_, Error>(())
            };
            tokio::task::spawn_blocking(copy).await.map_err(wrong)??;
            let wanted = Wanted {
                who,
                by_hand: true,
                ..job.wanted
            };
            self.store.add(&new, &job.node, &wanted, None, self.now())?;
            unless.0 = None;
            self.is_new(&job.node, &new);
        }
        self.one(caller, &new).await
    }
}

fn new_id() -> Result<String> {
    let mut bytes = [0_u8; 12];
    getrandom::fill(&mut bytes).map_err(wrong)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A piece of a file as text, and where it ends. Never in the middle of a letter, or
/// of something a terminal would obey, unless that is all there is.
fn piece(place: &std::path::Path, from: u64, over: bool) -> Result<(String, u64)> {
    let mut file = match File::open(place) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((String::new(), from)),
        Err(e) => return Err(wrong(e)),
    };
    file.seek(SeekFrom::Start(from)).map_err(wrong)?;
    let mut bytes = Vec::new();
    file.take(PIECE).read_to_end(&mut bytes).map_err(wrong)?;
    let whole = bytes.len();
    let last = over && whole < PIECE as usize;
    if !last && whole > 0 {
        let mut end = whole;
        // A letter has at most four bytes.
        if let Err(e) = std::str::from_utf8(&bytes)
            && e.error_len().is_none()
        {
            end = e.valid_up_to();
        }
        // A color, or worse, that is not whole yet.
        let near = end.saturating_sub(100);
        if let Some(at) = bytes[near..end].iter().rposition(|b| *b == 0x1b) {
            let rest = &bytes[near + at + 1..end];
            let done = |b: &u8| matches!(b, b'@'..=b'~') && *b != b'[' && *b != b']';
            if !rest.iter().any(|b| done(b) || *b == 7 || *b == b'\n') {
                end = near + at;
            }
        }
        // Something is always given, or nobody would get any further.
        if end > 0 || whole < 100 {
            bytes.truncate(end);
        }
    }
    let next = from + bytes.len() as u64;
    Ok((String::from_utf8_lossy(&bytes).into_owned(), next))
}

#[async_trait]
impl Core for Jobs {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let (it, id) = (&self.0, request.id.clone());
        Ok(match request.op {
            Op::StartJob(ask) => Answer::StartJob(it.start_job(caller, ask, id).await?),
            Op::Jobs(ask) => Answer::Jobs(it.jobs(caller, ask).await?),
            Op::GetJob(ask) => Answer::GetJob(it.one(caller, &ask.id).await?),
            Op::JobOutput(ask) => Answer::JobOutput(it.output(caller, ask).await?),
            Op::StopJob(ask) => Answer::StopJob(it.stop(caller, &ask.id).await?),
            Op::RunJobAgain(ask) => Answer::RunJobAgain(it.again(caller, &ask.id, id).await?),
            _ => return it.core.run(caller, request).await,
        })
    }

    async fn send(&self, caller: &Caller, request: Request, bytes: Bytes) -> Result<Answer> {
        self.0.core.send(caller, request, bytes).await
    }

    async fn write_late(
        &self,
        caller: &Caller,
        write: op::Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry> {
        self.0.core.write_late(caller, write, id, bytes).await
    }

    async fn open(&self, caller: &Caller, read: Read) -> Result<(Contents, Bytes)> {
        self.0.core.open(caller, read).await
    }

    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer> {
        self.0.core.answer(caller, node, ask).await
    }

    async fn watch(&self, caller: &Caller, watch: op::Watch) -> Result<Box<dyn Events>> {
        self.0.core.watch(caller, watch).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_never_ends_in_the_middle_of_a_letter_or_a_color() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("printed");
        let whole = "grün \u{1b}[31mrot\u{1b}[0m 日本 fertig\n";
        for cut in 0..whole.len() {
            std::fs::write(&place, &whole.as_bytes()[..cut]).unwrap();
            let (first, next) = piece(&place, 0, false).unwrap();
            std::fs::write(&place, whole).unwrap();
            let (second, end) = piece(&place, next, true).unwrap();
            assert_eq!(first + &second, whole, "cut at {cut}");
            assert_eq!(end, whole.len() as u64);
        }
        // What never becomes one is shown in the end.
        std::fs::write(&place, b"half \xe6\x97").unwrap();
        assert_eq!(piece(&place, 0, false).unwrap(), ("half ".into(), 5));
        assert_eq!(piece(&place, 5, true).unwrap().1, 7);
    }
}
