//! Which computer gets which job, and what happens in between.

use crate::store::{How, Job, Next, State};
use crate::{Inner, Jobs, hold};
use nbk_core::{Error, Level, NodeId, Result, Time};
use nbk_dial::Here;
use nbk_link::words::{Having, Hello, jobs::Ask, tag, what};
use nbk_link::words::{Open, Who};
use nbk_tree::Asker;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio::time::{sleep, timeout};

/// How often to look even if nothing rings.
const LOOK: Duration = Duration::from_secs(1);
/// How often to look whether what goes on still may. A second time as often as
/// somebody would notice.
const CHECK: Time = 2 * 1000;
/// How many jobs that wait are looked at in one go.
const AT_ONCE: usize = 200;
/// How long a computer that did not want a job is not asked again, unless it says
/// something new about itself.
const ASK_AGAIN: Time = 60 * 1000;
/// How long a job that is over is kept, and how many at one node.
const KEPT: Time = 90 * 24 * 3600 * 1000;
const MOST: usize = 2000;
/// How often old ones are removed.
const TIDY: Time = 3600 * 1000;
/// The longest pause between tries.
const LONGEST_WAIT: Time = 3600 * 1000;

/// A job that a computer has.
pub(crate) struct Live {
    pub turn: u32,
    pub computer: NodeId,
    pub cores: u32,
    pub memory: u64,
    /// How much it printed so far. Whoever reads along waits for this.
    pub printed: watch::Sender<u64>,
    /// Set once somebody wants it to end, with why.
    pub stop: watch::Sender<Option<Stop>>,
}

/// Why a job has to end.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stop {
    pub why: String,
    /// What it is after that.
    pub state: State,
}

impl Live {
    pub fn stop(&self, why: &str, state: State) {
        self.stop.send_if_modified(|stop| {
            let first = stop.is_none();
            let why = why.to_owned();
            stop.get_or_insert(Stop { why, state });
            first
        });
    }
}

/// The pause before a try, after so many went wrong.
pub(crate) fn pause(first: Time, wrong: u32) -> Time {
    let doubled = first.saturating_mul(1 << wrong.saturating_sub(1).min(20));
    doubled.clamp(0, LONGEST_WAIT)
}

/// When a job is tried again, if that is what it waits for.
pub(crate) fn waiting_until(state: State, due: Time, now: Time, first: bool) -> Option<Time> {
    (state == State::Waiting && !first && due > now).then_some(due)
}

/// Ends everything that goes on when nobody looks after jobs any more.
struct Ending(Arc<Inner>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.ending.send_replace(true);
    }
}

impl Jobs {
    /// Gives out jobs, for as long as the program runs. Start it once.
    pub async fn tend(&self) {
        let it = &self.0;
        it.ending.send_replace(false);
        let _end = Ending(it.clone());
        let mut news = it.dials.listen();
        if let Err(e) = it.recover() {
            (it.trouble)(&e.to_string());
        }
        let (mut checked, mut tidied) = (0, 0);
        loop {
            let now = it.now();
            let mut done = it.take_asked().await;
            if now - checked >= CHECK {
                checked = now;
                done = done.and(it.check().await);
            }
            done = done.and(it.give_out().await);
            done = done.and(it.tell_drivers().await);
            it.drop_strays().await;
            if now - tidied >= TIDY {
                tidied = now;
                done = done.and(it.tidy().await);
            }
            if let Err(e) = done {
                (it.trouble)(&e.to_string());
            }
            let wait = async {
                loop {
                    match news.recv().await {
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => return,
                        Err(broadcast::error::RecvError::Closed) => std::future::pending().await,
                    }
                }
            };
            tokio::select! {
                () = it.bell.notified() => {}
                () = wait => {}
                () = sleep(LOOK) => {}
            }
        }
    }
}

/// What a computer has room for.
struct Room {
    here: Arc<Here>,
    hello: Hello,
    tags: BTreeSet<String>,
    cores: u32,
    memory: u64,
}

impl Inner {
    /// After a start of the server: computers may still run what they were given, so
    /// each gets the time to come back.
    fn recover(self: &Arc<Self>) -> Result<()> {
        for job in self.store.open_ones()? {
            if job.state != State::Running {
                continue;
            }
            let turns = self.store.turns(&job.id)?;
            let Some(turn) = turns.last().filter(|turn| turn.ended.is_none()) else {
                // It ended between two lines of what we wrote down.
                let next = Next::Again {
                    due: self.now(),
                    why: None,
                };
                self.store.finish(&job.id, self.now(), next)?;
                continue;
            };
            let live = self.goes_live(&job, turn.turn, &turn.computer);
            let (it, began) = (self.clone(), turn.began);
            self.until_the_end(async move { it.attend_again(job, live, began).await });
        }
        Ok(())
    }

    /// Puts a job in the list of those that a computer has.
    pub fn goes_live(&self, job: &Job, turn: u32, computer: &NodeId) -> Arc<Live> {
        let printed = self.store.printed(&job.id, turn).metadata();
        let live = Arc::new(Live {
            turn,
            computer: computer.clone(),
            cores: job.wanted.spec.cores,
            memory: job.wanted.spec.memory.unwrap_or(0),
            printed: watch::Sender::new(printed.map_or(0, |file| file.len())),
            stop: watch::Sender::new(None),
        });
        hold(&self.live).insert(job.id.clone(), live.clone());
        live
    }

    /// Every computer that takes jobs, with what is left of it.
    async fn rooms(&self) -> Vec<Room> {
        let mut used: HashMap<NodeId, (u32, u64)> = HashMap::new();
        for live in hold(&self.live).values() {
            let used = used.entry(live.computer.clone()).or_default();
            used.0 += live.cores;
            used.1 += live.memory;
        }
        let mut out = Vec::new();
        for here in self.dials.all_here() {
            let hello = here.hello();
            if !hello.gives.to.contains_key(what::JOBS) {
                continue;
            }
            let mut tags: BTreeSet<String> = hello.own_tags().into_iter().collect();
            // Those from its page, which people with Write there gave it.
            tags.extend(self.tree().tags_of(&here.node).await.unwrap_or_default());
            let (cores, memory) = used.get(&here.node).copied().unwrap_or_default();
            out.push(Room {
                cores: hello.gives.cores.saturating_sub(cores),
                memory: hello.gives.memory.saturating_sub(memory),
                here,
                hello,
                tags,
            });
        }
        out
    }

    /// Gives every job that waits to a computer that fits, as far as there is room.
    async fn give_out(self: &Arc<Self>) -> Result<()> {
        let now = self.now();
        let waiting = self.store.waiting(now, AT_ONCE)?;
        if waiting.is_empty() {
            return Ok(());
        }
        hold(&self.refused).retain(|_, until| *until > now);
        let mut rooms = self.rooms().await;
        for job in waiting {
            match self.choose(&job, &rooms).await {
                Ok(chosen) => {
                    let room = &mut rooms[chosen];
                    room.cores -= job.wanted.spec.cores;
                    room.memory -= job.wanted.spec.memory.unwrap_or(0);
                    let here = room.here.clone();
                    let Some(turn) = self.store.begin(&job.id, &here.node, now)? else {
                        continue;
                    };
                    let live = self.goes_live(&job, turn, &here.node);
                    self.tree().ring_job(&job.node, &job.id);
                    let it = self.clone();
                    self.until_the_end(async move { it.attend(job, live, here).await });
                }
                Err(why) => {
                    if self.store.waits_because(&job.id, why)? {
                        self.tree().ring_job(&job.node, &job.id);
                    }
                }
            }
        }
        Ok(())
    }

    /// The computer with the most room of those that fit. Otherwise why there is
    /// none, in words that tell nothing about any single one.
    async fn choose(&self, job: &Job, rooms: &[Room]) -> std::result::Result<usize, &'static str> {
        let (wanted, spec) = (&job.wanted, &job.wanted.spec);
        // How far the best one got.
        let mut reasons = [
            "no computer that you may use is there",
            "no computer that is there has these tags",
            "no computer that fits takes a job like this",
            "every computer that fits is too small for it",
            "every computer that fits is busy",
        ];
        if wanted.computer.is_some() {
            reasons[0] = "the computer it is for is not there";
        }
        let mut furthest = 0;
        let mut best: Option<(usize, (u32, u64))> = None;
        for (at, room) in rooms.iter().enumerate() {
            let node = &room.here.node;
            if wanted.computer.as_ref().is_some_and(|only| only != node) {
                continue;
            }
            if !self.may_use(job, node).await.unwrap_or(false) {
                continue;
            }
            furthest = furthest.max(1);
            if !wanted.tags.iter().all(|tag| room.tags.contains(tag)) {
                continue;
            }
            furthest = furthest.max(2);
            // What it says itself. It decides by itself again when it is asked.
            let takes = match spec.image {
                Some(_) => !room.hello.facts.containers.is_empty(),
                None => room.hello.gives.commands,
            };
            let key = (job.id.clone(), room.here.mark());
            if !takes || hold(&self.refused).contains_key(&key) {
                continue;
            }
            furthest = furthest.max(3);
            let memory = spec.memory.unwrap_or(0);
            if spec.cores > room.hello.gives.cores || memory > room.hello.gives.memory {
                continue;
            }
            furthest = furthest.max(4);
            if spec.cores > room.cores || memory > room.memory {
                continue;
            }
            let left = (room.cores, room.memory);
            if best.is_none_or(|(_, most)| left > most) {
                best = Some((at, left));
            }
        }
        best.map(|(at, _)| at).ok_or(reasons[furthest])
    }

    /// Whether a job may go to a computer: whoever started it has Write there.
    ///
    /// Somebody can push code that others wrote, and what runs then is not theirs.
    /// So a computer in somebody's own folder only takes what was started in that
    /// folder, or what names it.
    pub async fn may_use(&self, job: &Job, computer: &NodeId) -> Result<bool> {
        let wanted = &job.wanted;
        let level = self.tree().level_of_asker(&wanted.who, computer).await?;
        if level < Some(Level::Write) {
            return Ok(false);
        }
        if wanted.computer.as_ref() == Some(computer) {
            return Ok(true);
        }
        let theirs = self.tree().in_whose_folder(computer).await?;
        Ok(theirs.is_none() || theirs == self.tree().in_whose_folder(&job.node).await?)
    }

    /// A computer did not want it.
    pub fn did_not_want(&self, job: &str, here: &Here) {
        let until = self.now() + ASK_AGAIN;
        hold(&self.refused).insert((job.to_owned(), here.mark()), until);
    }

    /// Whether everything that is not over still may go on. Whoever started it can
    /// have lost their access, and a node can be in the trash.
    async fn check(&self) -> Result<()> {
        for job in self.store.open_ones()? {
            let who = &job.wanted.who;
            let gone = "whoever started it has no access any more";
            let mut why = None;
            if !self.tree().may_go_on(who, &job.node).await? {
                why = Some(gone);
            }
            let live = hold(&self.live).get(&job.id).cloned();
            if let (Some(live), None) = (&live, why)
                && !self.may_use(&job, &live.computer).await?
            {
                why = Some("whoever started it may not use this computer any more");
            }
            let Some(why) = why else { continue };
            match live {
                Some(live) => live.stop(why, State::Stopped),
                None => self.is_over(&job, State::Stopped, Some(why.into()))?,
            }
        }
        Ok(())
    }

    /// A job that nobody is trying is over.
    pub fn is_over(&self, job: &Job, state: State, why: Option<String>) -> Result<()> {
        let next = Next::Over { state, why };
        self.store.finish(&job.id, self.now(), next)?;
        self.tree().ring_job(&job.node, &job.id);
        self.bell.notify_one();
        Ok(())
    }

    /// Decides what comes after a try.
    pub fn after(&self, job: &Job, turn: u32, how: &How, stop: Option<Stop>) -> Result<()> {
        let now = self.now();
        let turns = self.store.turns(&job.id)?;
        let tried = turns
            .iter()
            .filter(|one| one.turn <= turn && !one.how.refused);
        // This one is not written down yet, so it counts whatever it says.
        let tried = tried.count() as u32 - u32::from(how.refused);
        let why = match (&how.ended.why, how.ended.code) {
            (Some(why), _) => Some(why.clone()),
            (None, Some(0)) => None,
            (None, Some(code)) => Some(format!("it ended with {code}")),
            (None, None) => Some("nobody knows how it ended".into()),
        };
        let next = match stop {
            // It may have been done a moment before somebody stopped it.
            _ if how.ended.code == Some(0) => Next::Over {
                state: State::Done,
                why: None,
            },
            Some(stop) => Next::Over {
                state: stop.state,
                why: Some(stop.why),
            },
            None if how.refused => Next::Again {
                due: now,
                why: None,
            },
            None if tried < job.wanted.tries => Next::Again {
                due: now + pause(job.wanted.wait, tried),
                why,
            },
            None => Next::Over {
                state: State::Failed,
                why,
            },
        };
        self.store.end(&job.id, turn, how, now, next)?;
        hold(&self.live).remove(&job.id);
        self.tree().ring_job(&job.node, &job.id);
        self.bell.notify_one();
        Ok(())
    }

    /// Tells computers to end what nobody waits for any more: a job that was given
    /// up while they were away.
    async fn drop_strays(self: &Arc<Self>) {
        for here in self.dials.all_here() {
            for Having { job, turn } in here.hello().jobs {
                let known = hold(&self.live)
                    .get(&job)
                    .is_some_and(|live| live.turn == turn);
                if known || !here.once(&format!("{job}.{turn}")) {
                    continue;
                }
                let open = Open {
                    what: what::JOBS.into(),
                    who: Who::default(),
                    ask: serde_json::to_value(Ask::Drop { job, turn }).unwrap_or_default(),
                };
                let here = here.clone();
                tokio::spawn(async move {
                    if let Ok(mut stream) = here.link.open(&open).await {
                        // Until it has ended there.
                        let gone = async {
                            while stream
                                .into
                                .next()
                                .await
                                .is_ok_and(|p| p != nbk_link::Piece::End)
                            {
                            }
                        };
                        let _ = timeout(Duration::from_secs(60), gone).await;
                    }
                });
            }
        }
    }

    /// Tells drivers how the jobs they asked for went.
    async fn tell_drivers(&self) -> Result<()> {
        for job in self.store.untold()? {
            let Some(runner) = job.wanted.over.clone() else {
                self.store.told(&job.id)?;
                continue;
            };
            let turns = self.store.turns(&job.id)?;
            let last = turns.last().map_or(0, |turn| turn.turn);
            let report = std::fs::read(self.store.report(&job.id, last)).ok();
            let (left, files) = self.left_by(&job.id)?;
            let over = nbk_driver::JobOver {
                report: report.and_then(|text| serde_json::from_slice(&text).ok()),
                left,
                id: job.id.clone(),
                state: match job.state {
                    State::Done => nbk_driver::JobState::Done,
                    State::Stopped => nbk_driver::JobState::Stopped,
                    _ => nbk_driver::JobState::Failed,
                },
                code: turns.last().and_then(|turn| turn.how.ended.code),
                why: job.why.clone(),
                tries: turns.iter().filter(|turn| !turn.how.refused).count() as u32,
                began: turns.first().map(|turn| turn.began),
                ended: job.ended.unwrap_or(job.asked),
            };
            let told = self
                .tree()
                .job_over(&job.node, &runner, &over, &job.wanted.who, files);
            match told.await {
                // It is gone, or it has no such runner any more.
                Ok(()) | Err(Error::NotFound { .. } | Error::Unsupported { .. }) => {
                    self.store.told(&job.id)?;
                }
                // Busy, or in the trash. It hears of it later.
                Err(_) => {}
            }
        }
        Ok(())
    }

    /// Takes in the jobs that drivers asked for. They were saved together with
    /// everything else the driver wanted.
    async fn take_asked(self: &Arc<Self>) -> Result<()> {
        for asked in self.tree().jobs_asked().await? {
            let id = asked.job.id.clone();
            match self.take_in(&asked).await {
                // Not something that trying again could change. The driver hears it.
                Ok(()) => {}
                Err(e @ Error::Unavailable { .. }) => return Err(e),
                Err(e) => {
                    let why = Some(e.to_string());
                    let wanted = self.wanted_by_a_driver(&asked, vec![]);
                    self.store
                        .add(&id, &asked.node, &wanted, None, self.now())?;
                    if let Some(job) = self.store.job(&id)? {
                        self.is_over(&job, State::Failed, why)?;
                    }
                }
            }
            self.tree().job_taken(&id).await?;
        }
        Ok(())
    }

    /// Removes what is old, and what belonged to a node that is gone.
    async fn tidy(&self) -> Result<()> {
        self.drop_old_files()?;
        self.drop_files_of_nobody().await?;
        for id in self.store.old_ones(self.now() - KEPT, MOST)? {
            self.store.forget(&id)?;
        }
        for node in self.store.nodes()? {
            if self.tree().is_gone(&node).await? {
                loop {
                    // What still runs there ends with the next look.
                    let some = self.store.list(Some(&node), i64::MAX, 100)?;
                    let over: Vec<_> = some.iter().filter(|job| job.state.is_over()).collect();
                    if over.is_empty() {
                        break;
                    }
                    for job in over {
                        self.store.forget(&job.id)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Tags the way they are compared.
pub(crate) fn tags(all: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for one in all {
        let one = tag(one).ok_or_else(|| {
            let why =
                format!("{one:?} is no tag. It has letters, digits, and - _ . : between them");
            Error::bad_input("tags", why)
        })?;
        out.push(one);
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// The same person, to be asked for by the core.
pub(crate) fn caller(who: &Asker) -> nbk_core::Caller {
    nbk_core::Caller {
        user: who.user.clone(),
        connection: who.through.clone(),
        really: None,
        zone: None,
        proved: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_pause_is_twice_as_long_up_to_an_hour() {
        let all: Vec<_> = (1..5).map(|n| pause(10_000, n)).collect();
        assert_eq!(all, [10_000, 20_000, 40_000, 80_000]);
        assert_eq!(pause(10_000, 40), LONGEST_WAIT);
        assert_eq!(pause(0, 3), 0);
    }
}
