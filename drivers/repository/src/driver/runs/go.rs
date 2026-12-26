//! Which job's time has come, and what became of the ones before it.
//!
//! This is asked as whoever a run belongs to, after everything that could make a
//! difference: a new run, a job that is over, somebody who stopped it. It works out all
//! of it from the records and the file, and what it returns is saved together: the
//! records, and the jobs that begin.

use super::fetch::{packed, text_of};
use super::kind::*;
use super::plan::{self, Here, Needs, Settings, needs};
use super::see::{Maker, after_run, github, new_job};
use crate::driver::kind::CHECK;
use crate::driver::reviewing::id_of;
use crate::driver::{open, wait};
use crate::git::{Id, Repo};
use nbk_driver::*;
use nbk_workflow::expr::{is_yes, shown};
use nbk_workflow::place::{labels, place};
use nbk_workflow::read::{Caches, Container, Job, Pairs, Runs, Uses, asks, secrets};
use nbk_workflow::script::{End, FILE, Ready, Report, Script};
use nbk_workflow::{Workflow, fill, matrix, workflow};
use std::collections::{BTreeMap, BTreeSet};

/// How soon to look again for a run that waits for another one.
const IN_LINE: Time = 10 * 1000;
/// After how long a run that waits for another one is given up.
const TOO_LONG: Time = 24 * 3600 * 1000;
/// How long a job may take if it does not say, in minutes. The same as at GitHub.
const LIMIT: f64 = 360.0;
/// How long a file is kept if nobody says.
const DAYS: i64 = 90;
/// How many jobs a run can have, with all combinations and with those of every workflow
/// that it uses. Workflows can use each other, and each time there are more of them.
const MOST_JOBS: usize = 1000;
/// How much of what steps say about themselves is kept with the run.
const LONGEST_SUMMARY: usize = 200 * 1024;

fn is_over(it: &Record) -> bool {
    !matches!(it.text("state"), WAITING | RUNNING)
}

/// One of the workflows of a run: the first one, or one that another uses.
struct Part {
    it: Workflow,
    /// The project it is from, if it is not this repository.
    from: Option<(String, String)>,
    inputs: Value,
    /// Which of our secrets stands behind which name in there. `None` for all of them
    /// by their own names.
    secrets: Option<BTreeMap<String, String>>,
    pushes: Option<bool>,
}

/// One run on its way.
struct One<'a> {
    cx: &'a Cx,
    repo: &'a Repo,
    settings: &'a Settings,
    run: Record,
    jobs: Vec<Record>,
    parts: BTreeMap<String, Part>,
    vars: &'a Value,
    /// The secrets there are, and for which branches.
    known: &'a [(String, Vec<String>)],
    main: &'a str,
    asks: Vec<JobAsk>,
}

/// Goes on with every run of whoever is asking.
pub async fn go(cx: &Cx) -> Result<Outcome> {
    if cx.caller.user.is_none() || cx.caller.level < Level::Write {
        return Ok(Outcome::default());
    }
    let settings = Settings::of(cx).await?;
    let repo = open(cx).await?;
    let live = Query::of(RUN, 0).only("state", Is::OneOf, vec![WAITING, RUNNING]);
    let mut live = cx.all(live).await?;
    live.sort_by_key(|run| run.number("number"));
    // Not those of whoever was on this avatar before them.
    if !live.iter().any(|run| cx.caller.asked_for(run, "who")) {
        return Ok(Outcome::default());
    }
    let (vars, known) = (plan::variables(cx).await?, plan::secrets(cx).await?);
    let main = {
        let repo = repo.clone();
        wait(move || repo.default_branch()).await?
    };
    let mut maker = Maker::new(cx, &repo, &settings).await?;
    let (mut out, mut again) = (Outcome::default(), false);
    for at in 0..live.len() {
        let run = live[at].clone();
        if !cx.caller.asked_for(&run, "who") || !run.yes("ready") || is_over(&run) {
            continue;
        }
        let new = !matches!(run.number("began"), Some(began) if began > 0);
        if new && !run.yes("stopping") {
            // One at a time, for those with the same name.
            let (turn, others) = in_line(cx, &repo, &settings, &live, at, &vars).await?;
            for other in others {
                let why = "a newer one took its place";
                let over = stop(cx, live[other].clone(), STOPPED, why).await?;
                live[other] = over.run.clone();
                out = ends(cx, out, over);
            }
            if !turn {
                again = true;
                continue;
            }
        }
        let jobs = cx
            .all(Query::of(JOB, 0).only("run", Is::Equal, run.id.as_str()))
            .await?;
        let (run_before, before) = (run.clone(), jobs.clone());
        let mut it = One {
            cx,
            repo: &repo,
            settings: &settings,
            run,
            jobs,
            parts: BTreeMap::new(),
            vars: &vars,
            known: &known,
            main: &main,
            asks: vec![],
        };
        if let Err(why) = it.all().await? {
            let run = it.run.clone();
            out = cannot(cx, out, run, &why).await?;
            continue;
        }
        let One {
            mut run,
            jobs,
            asks,
            ..
        } = it;
        again |= jobs
            .iter()
            .any(|job| job.text("state") == WAITING && !job.text("group").is_empty());
        for old in before
            .iter()
            .filter(|old| jobs.iter().all(|job| job.id != old.id))
        {
            out = out.remove(old);
        }
        for job in &jobs {
            if before.iter().find(|old| old.id == job.id) != Some(job) {
                out = check(out, &run, job, cx.now);
                out = out.put(job.clone());
            }
        }
        for ask in asks {
            out = out.job(ask);
        }
        if new {
            run = run.with("began", cx.now).with("state", RUNNING);
        }
        if jobs.iter().all(is_over) {
            run = over(cx, run, &jobs);
            if run.text("state") == FAILED {
                out = out.say("run_failed", &run).tell(
                    To::User(run.text("who").into()),
                    "run_failed",
                    &run,
                );
            }
            out = after_run(cx, &mut maker, &run, out).await?;
        }
        if run != run_before {
            out = out.put(run.clone());
        }
        live[at] = run;
    }
    out = maker.goes_on(cx, out);
    if again {
        out = out.wake_me(GO, cx.now + IN_LINE);
    }
    Ok(out)
}

/// How a run ended, once all of its jobs have.
fn over(cx: &Cx, run: Record, jobs: &[Record]) -> Record {
    let has = |state: &str| {
        jobs.iter()
            .any(|job| job.text("state") == state && !(state == FAILED && job.yes("may_fail")))
    };
    let state = match () {
        () if run.yes("stopping") => STOPPED,
        () if has(FAILED) => FAILED,
        () if has(STOPPED) => STOPPED,
        () if has(PASSED) || jobs.iter().any(|job| job.text("state") == FAILED) => PASSED,
        () => SKIPPED,
    };
    run.with("state", state).with("ended", cx.now)
}

/// Whether a run may begin, and which others make room for it.
async fn in_line(
    cx: &Cx,
    repo: &Repo,
    settings: &Settings,
    live: &[Record],
    at: usize,
    vars: &Value,
) -> Result<(bool, Vec<usize>)> {
    let run = &live[at];
    let group = run.text("group");
    if group.is_empty() {
        return Ok((true, vec![]));
    }
    let (Ok(source), path) = (
        run.text("source").parse::<Id>(),
        run.text("path").to_owned(),
    ) else {
        return Ok((true, vec![]));
    };
    let repo = repo.clone();
    let text = wait(move || plan::file(&repo, source, &path)).await?;
    let line = text
        .and_then(|text| workflow(&text).ok()?.concurrency)
        .unwrap_or_default();
    let scope = Here {
        contexts: BTreeMap::from([
            ("github".into(), github(cx, settings, run)),
            (
                "inputs".into(),
                run.fields.get("inputs").cloned().unwrap_or_default(),
            ),
            ("vars".into(), vars.clone()),
        ]),
        so_far: None,
        foreign: BTreeSet::new(),
    };
    let cancel = fill::value(&line.cancel, &scope).is_ok_and(|yes| is_yes(&yes) && yes != "false");
    let same = |other: &&usize| {
        **other != at && !is_over(&live[**other]) && live[**other].text("group") == group
    };
    let others: Vec<usize> = (0..live.len()).collect();
    let others: Vec<usize> = others.iter().filter(same).copied().collect();
    let began = |other: &usize| live[*other].text("state") == RUNNING;
    let older = |other: &usize| *other < at;
    // One that waits is replaced by a newer one, unless all of them are wanted.
    let mut out: Vec<usize> = others
        .iter()
        .copied()
        .filter(|o| !line.all && older(o) && !began(o))
        .collect();
    if cancel {
        out.extend(others.iter().copied().filter(|other| began(other)));
    }
    let left = others.iter().filter(|other| !out.contains(other));
    let turn = left.clone().all(|other| !began(other))
        && (!line.all || left.clone().all(|other| !older(other)));
    // Those that end now still have to tell their computers.
    let ending = cancel && others.iter().any(began);
    Ok((turn && !ending, out))
}

/// Everything about a run that somebody or something ends.
pub struct Over {
    pub run: Record,
    pub jobs: Vec<Record>,
    pub asks: Vec<JobAsk>,
}

/// Ends a run. What runs on a computer is told to end, and the run is over once that has.
pub async fn stop(cx: &Cx, run: Record, state: &str, why: &str) -> Result<Over> {
    let jobs = cx
        .all(Query::of(JOB, 0).only("run", Is::Equal, run.id.as_str()))
        .await?;
    let (mut changed, mut asks, mut left) = (Vec::new(), Vec::new(), false);
    for job in jobs {
        match job.text("state") {
            WAITING => changed.push(
                job.with("state", STOPPED)
                    .with("why", why)
                    .with("ended", cx.now),
            ),
            RUNNING if !job.text("job").is_empty() => {
                left = true;
                asks.push(JobAsk {
                    id: job.text("job").to_owned(),
                    stop: true,
                    ..JobAsk::default()
                });
            }
            // It is made of others.
            RUNNING => changed.push(
                job.with("state", STOPPED)
                    .with("why", why)
                    .with("ended", cx.now),
            ),
            _ => {}
        }
    }
    let mut run = run.with("stopping", true).with("why", why);
    if !left {
        run = run.with("state", state).with("ended", cx.now);
    }
    Ok(Over {
        run,
        jobs: changed,
        asks,
    })
}

/// Puts all of that in an outcome.
pub fn ends(cx: &Cx, mut out: Outcome, over: Over) -> Outcome {
    for job in over.jobs {
        out = check(out, &over.run, &job, cx.now).put(job);
    }
    for ask in over.asks {
        out = out.job(ask);
    }
    out.put(over.run)
}

/// A run that cannot go on, because of something in its file.
async fn cannot(cx: &Cx, out: Outcome, run: Record, why: &str) -> Result<Outcome> {
    let mut over = stop(cx, run, FAILED, why).await?;
    over.run = over.run.with("stopping", false);
    let run = over.run.clone();
    let out = ends(cx, out, over);
    Ok(out
        .say("run_failed", &run)
        .tell(To::User(run.text("who").into()), "run_failed", &run))
}

pub async fn cannot_begin(cx: &Cx, run: Record, why: &str) -> Result<Outcome> {
    cannot(cx, Outcome::default(), run, why).await
}

/// Whether the jobs of a run say something about its commit. Some run something else than
/// what somebody looks at.
pub fn has_checks(run: &Record) -> bool {
    !matches!(run.text("event"), "pull_request_target" | "workflow_run")
}

/// What a job says about its commit, for pull requests and protected branches.
fn check(out: Outcome, run: &Record, job: &Record, now: Time) -> Outcome {
    // Nobody knows the names of the combinations of one that has not begun.
    if !has_checks(run) || job.text("state") == WAITING {
        return out;
    }
    if job.text("job").is_empty() && job.text("state") == RUNNING {
        return out;
    }
    let (commit, name) = (run.text("commit"), job.text("name"));
    // Two jobs can have one name, and so can two combinations. Each has a check, or the one
    // that ends last would hide how the other went.
    let matrix = job.fields.get("matrix").map(Value::to_string);
    let id = id_of(&[
        "run",
        commit,
        run.text("path"),
        run.text("event"),
        job.text("key"),
        &matrix.unwrap_or_default(),
        name,
    ]);
    let why = job.text("why");
    let state = match job.text("state") {
        STOPPED => "failed",
        // It did not run because something before it failed. That must not count as if
        // all was well.
        SKIPPED if !why.is_empty() => "failed",
        state => state,
    };
    out.put(
        Record::new(CHECK, id)
            .with("commit", commit)
            .with("name", name)
            .with("state", state)
            .with("text", why)
            .with("at", now)
            .with("run", run.id.as_str())
            .with("job", job.id.as_str()),
    )
}

/// The word of GitHub for how a job went.
fn result(job: &Record) -> &'static str {
    match job.text("state") {
        PASSED => "success",
        FAILED if job.yes("may_fail") => "success",
        FAILED => "failure",
        STOPPED => "cancelled",
        _ => "skipped",
    }
}

impl One<'_> {
    /// Goes through the jobs until nothing changes any more. The inner error is what is
    /// wrong with the file.
    async fn all(&mut self) -> Result<std::result::Result<(), String>> {
        if let Err(why) = self.load("").await? {
            return Ok(Err(why));
        }
        for _ in 0..1000 {
            let mut changed = false;
            let waiting: Vec<String> = self
                .jobs
                .iter()
                .filter(|job| job.text("state") == WAITING)
                .map(|job| job.id.clone())
                .collect();
            for id in waiting {
                match self.begins(&id).await? {
                    Ok(did) => changed |= did,
                    Err(why) => {
                        // Only this job cannot run. The others go on without it.
                        self.set(&id, |job| job.with("state", FAILED).with("why", why));
                        changed = true;
                    }
                }
            }
            changed |= self.callers().await?;
            if !changed {
                break;
            }
        }
        Ok(Ok(()))
    }

    fn set(&mut self, id: &str, change: impl FnOnce(Record) -> Record) {
        let now = self.cx.now;
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
            let changed = change(job.clone());
            *job = if is_over(&changed) && changed.number("ended").is_none() {
                changed.with("ended", now)
            } else {
                changed
            };
        }
    }

    /// Reads the workflow that some jobs are from.
    async fn load(&mut self, key: &str) -> Result<std::result::Result<(), String>> {
        if self.parts.contains_key(key) {
            return Ok(Ok(()));
        }
        let gone = || Ok(Err("its file is gone".to_owned()));
        let Ok(source) = self.run.text("source").parse::<Id>() else {
            return gone();
        };
        if key.is_empty() {
            let (repo, path) = (self.repo.clone(), self.run.text("path").to_owned());
            let text = wait(move || plan::file(&repo, source, &path)).await?;
            let Some(Ok(it)) = text.map(|text| workflow(&text)) else {
                return gone();
            };
            let part = Part {
                pushes: it.pushes,
                it,
                from: None,
                secrets: None,
                inputs: self.run.fields.get("inputs").cloned().unwrap_or_default(),
            };
            self.parts.insert(String::new(), part);
            return Ok(Ok(()));
        }
        let (above, id) = key.rsplit_once('/').unwrap_or(("", key));
        if let Err(why) = Box::pin(self.load(above)).await? {
            return Ok(Err(why));
        }
        let given = self.jobs.iter().find(|job| job.text("key") == key);
        let given = given
            .and_then(|job| job.fields.get("given"))
            .cloned()
            .unwrap_or_default();
        let parent = &self.parts[above];
        let job = parent.it.jobs.iter().find(|job| job.id == id);
        let Some(calls) = job.and_then(|job| job.calls.clone()) else {
            return gone();
        };
        let pushes = job.and_then(|job| job.pushes).or(parent.pushes);
        let found = text_of(
            self.cx,
            self.repo,
            source,
            parent.from.as_ref(),
            &calls.uses,
        )
        .await?;
        let Some((text, from)) = found else {
            return gone();
        };
        let Ok(it) = workflow(&text) else {
            return gone();
        };
        let names = given["secrets"].as_object().map(|all| {
            all.iter()
                .map(|(name, it)| (name.clone(), shown(it)))
                .collect::<BTreeMap<_, _>>()
        });
        let part = Part {
            // Another one can only take away.
            pushes: Some(pushes.unwrap_or(false) && it.pushes.unwrap_or(true)),
            inputs: given["inputs"].clone(),
            secrets: names,
            from,
            it,
        };
        self.parts.insert(key.to_owned(), part);
        Ok(Ok(()))
    }

    /// All records of a job in the file. With a matrix there are several.
    fn of(&self, key: &str) -> impl Iterator<Item = &Record> {
        self.jobs.iter().filter(move |job| job.text("key") == key)
    }

    /// How a job went that another one needs, all of its combinations together.
    fn went(&self, key: &str) -> (&'static str, Value) {
        let mut outputs = serde_json::Map::new();
        let mut all: Vec<&'static str> = Vec::new();
        for job in self.of(key) {
            all.push(result(job));
            if let Some(Value::Object(some)) = job.fields.get("outputs") {
                outputs.extend(some.clone());
            }
        }
        let worst = ["failure", "cancelled", "success"]
            .into_iter()
            .find(|one| all.contains(one));
        (worst.unwrap_or("skipped"), Value::Object(outputs))
    }

    fn scope(&self, job: &Record, status: bool) -> Here {
        let part = &self.parts[job.text("part_of")];
        let mut needed = serde_json::Map::new();
        // What somebody else wrote stays theirs, on its way through a matrix, through the
        // outputs of a job and into another workflow.
        let mut foreign = self.typed(job.text("part_of"));
        let in_matrix = |one: &&str| one.starts_with("matrix.");
        foreign.extend(
            job.texts("foreign")
                .into_iter()
                .filter(in_matrix)
                .map(str::to_owned),
        );
        for need in job.texts("needs") {
            let (result, outputs) = self.went(need);
            let id = need.rsplit('/').next().unwrap_or(need);
            foreign.extend(self.theirs(need, &format!("needs.{id}")));
            needed.insert(
                id.to_owned(),
                json!({ "result": result, "outputs": outputs }),
            );
        }
        // Everything before it, also what came before that.
        let (mut before, mut left) = (BTreeSet::new(), job.texts("needs"));
        while let Some(need) = left.pop() {
            if before.insert(need) {
                left.extend(
                    self.of(need)
                        .next()
                        .map(|job| job.texts("needs"))
                        .unwrap_or_default(),
                );
            }
        }
        let success = needed.values().all(|need| need["result"] == "success");
        let failure = before.iter().any(|need| self.went(need).0 == "failure");
        let matrix = job
            .fields
            .get("matrix")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let total = self.of(job.text("key")).count();
        Here {
            contexts: BTreeMap::from([
                ("github".into(), github(self.cx, self.settings, &self.run)),
                ("vars".into(), self.vars.clone()),
                ("inputs".into(), part.inputs.clone()),
                ("needs".into(), Value::Object(needed)),
                ("matrix".into(), matrix),
                (
                    "strategy".into(),
                    json!({ "job-index": job.number("nth").unwrap_or(0), "job-total": total }),
                ),
            ]),
            so_far: status.then_some((success, failure, self.run.yes("stopping"))),
            foreign,
        }
    }

    /// The outputs of a job that somebody else wrote something of.
    fn theirs(&self, key: &str, at: &str) -> BTreeSet<String> {
        let at = at.to_lowercase();
        let all = self.of(key).flat_map(|job| job.texts("foreign"));
        let all = all.filter(|one| one.starts_with("outputs."));
        all.map(|one| format!("{at}.{one}")).collect()
    }

    /// The inputs that somebody typed, or that another workflow handed on. What there is to
    /// choose from is in the file, and a number is only a number.
    fn typed(&self, above: &str) -> BTreeSet<String> {
        let part = &self.parts[above];
        let by_hand = self.run.text("event") == "workflow_dispatch";
        let given = part.inputs.as_object().into_iter().flatten();
        let given = given.filter(|(name, _)| {
            let known = part.it.inputs.iter().find(|input| input.name == **name);
            let safe =
                known.is_some_and(|input| matches!(&*input.kind, "boolean" | "number" | "choice"));
            !above.is_empty() || by_hand && !safe
        });
        given
            .map(|(name, _)| format!("inputs.{}", name.to_lowercase()))
            .collect()
    }

    /// Lets a job begin if its time has come. Whether anything is different now. The
    /// inner error says why it cannot run at all.
    async fn begins(&mut self, id: &str) -> Result<std::result::Result<bool, String>> {
        let Some(record) = self.jobs.iter().find(|job| job.id == id).cloned() else {
            return Ok(Ok(false));
        };
        let needs = record.texts("needs");
        if !needs.iter().all(|need| self.of(need).all(is_over)) {
            return Ok(Ok(false));
        }
        let above = record.text("part_of").to_owned();
        if let Err(why) = self.load(&above).await? {
            return Ok(Err(why));
        }
        let key = record.text("key").to_owned();
        let name = key.rsplit('/').next().unwrap_or(&key);
        let job = self.parts[&above]
            .it
            .jobs
            .iter()
            .find(|job| job.id == name)
            .cloned();
        let Some(job) = job else {
            return Ok(Err("it is not in the file any more".into()));
        };

        // Whether it runs at all is asked once, before it is several.
        let expanded = record.fields.contains_key("nth");
        if !expanded {
            let scope = self.scope(&record, true);
            let holds = match &job.when {
                None => Ok(scope.so_far.is_some_and(|(success, ..)| success)),
                Some(when) => fill::condition(when).and_then(|when| fill::holds(&when, &scope)),
            };
            match holds {
                Err(why) => return Ok(Err(why)),
                Ok(false) => {
                    // Nobody should take it for fine because something before it broke.
                    let broke = needs
                        .iter()
                        .find(|need| matches!(self.went(need).0, "failure" | "cancelled"));
                    let broke = broke.map(|need| {
                        self.of(need)
                            .next()
                            .map_or(need.to_string(), |job| job.text("name").to_owned())
                    });
                    self.set(id, |job| {
                        let job = job.with("state", SKIPPED);
                        match broke {
                            Some(name) => job.with("why", format!("{name} did not pass")),
                            None => job,
                        }
                    });
                    return Ok(Ok(true));
                }
                Ok(true) => {}
            }
            return Ok(self.expand(&record, &job, &above));
        }
        if job.calls.is_some() {
            return self.calls(&record, &job, &above).await;
        }
        let siblings: Vec<&Record> = self.of(&key).collect();
        let scope = self.scope(&record, false);
        let fast = fill::value(&job.fail_fast, &scope).unwrap_or(Value::Bool(true));
        let fast = is_yes(&fast) && fast != "false";
        if fast && siblings.iter().any(|other| result(other) == "failure") {
            self.set(id, |job| {
                job.with("state", STOPPED)
                    .with("why", "another combination failed")
            });
            return Ok(Ok(true));
        }
        let at_once = fill::value(&job.at_once, &scope).unwrap_or_default();
        let at_once = shown(&at_once)
            .parse::<usize>()
            .ok()
            .filter(|most| *most > 0);
        if at_once.is_some_and(|most| {
            siblings
                .iter()
                .filter(|other| other.text("state") == RUNNING)
                .count()
                >= most
        }) {
            return Ok(Ok(false));
        }
        if let Some(line) = &job.concurrency {
            let group = match fill::text(&line.group, &scope) {
                Ok(group) => group,
                Err(why) => return Ok(Err(why)),
            };
            let cancel =
                fill::value(&line.cancel, &scope).is_ok_and(|yes| is_yes(&yes) && yes != "false");
            if record.text("group") != group {
                let group = group.clone();
                self.set(id, |job| job.with("group", group));
            }
            if !self.its_turn(id, &group, cancel, line.all).await? {
                return Ok(Ok(false));
            }
        }
        self.starts(&record, &job, &above).await
    }

    /// Whether nothing else runs in the same line. Another run may be somebody else's, so
    /// only its jobs are ended, and the rest is up to that run.
    async fn its_turn(&mut self, id: &str, group: &str, cancel: bool, all: bool) -> Result<bool> {
        let others = cx_group(self.cx, group).await?;
        let mine = self.run.number("number").unwrap_or(0);
        let mut free = true;
        for other in others {
            // What this run did a moment ago is not saved yet.
            let now = self
                .jobs
                .iter()
                .find(|job| job.id == other.id)
                .unwrap_or(&other)
                .clone();
            if now.id == id || is_over(&now) || now.text("group") != group {
                continue;
            }
            if now.text("state") == RUNNING {
                if cancel && !now.text("job").is_empty() {
                    self.asks.push(JobAsk {
                        id: now.text("job").to_owned(),
                        stop: true,
                        ..JobAsk::default()
                    });
                }
                free = false;
            } else if all && now.text("run") != self.run.id {
                let run = self.cx.find(RUN, now.text("run")).await?;
                let first = run
                    .is_some_and(|run| !is_over(&run) && run.number("number").unwrap_or(0) < mine);
                free &= !first;
            }
        }
        Ok(free
            && !self.jobs.iter().any(|job| {
                job.id != id && job.text("group") == group && job.text("state") == RUNNING
            }))
    }

    /// Makes one record for each combination.
    fn expand(
        &mut self,
        record: &Record,
        job: &Job,
        above: &str,
    ) -> std::result::Result<bool, String> {
        let scope = self.scope(record, false);
        let all = matrix::combinations(&fill::value(&job.matrix, &scope)?, &job.order)?;
        if all.is_empty() {
            self.set(&record.id, |job| job.with("state", SKIPPED));
            return Ok(true);
        }
        if self.jobs.len() + all.len() > MOST_JOBS {
            return Err(format!(
                "a run can have {MOST_JOBS} jobs, and this one has more"
            ));
        }
        let theirs = plan::theirs(&job.matrix, &scope);
        let theirs = |one: &serde_json::Map<String, Value>| -> Vec<String> {
            let is = |name: &&String| theirs.contains("*") || theirs.contains(&name.to_lowercase());
            let names = one.keys().filter(is);
            names
                .map(|name| format!("matrix.{}", name.to_lowercase()))
                .collect()
        };
        let many = !job.matrix.is_null();
        let prefix = self
            .jobs
            .iter()
            .find(|job| job.text("key") == above)
            .map(|job| format!("{} / ", job.text("name")));
        let mut new = Vec::new();
        for (nth, one) in all.into_iter().enumerate() {
            let called = matrix::called(&one, &job.order);
            let mut it = record.clone();
            if nth > 0 {
                it.id = self.cx.new_id();
            }
            it = it
                .with("foreign", theirs(&one))
                .with("matrix", Value::Object(one))
                .with("nth", nth as i64);
            let scope = self.scope(&it, false);
            let name = match &job.name {
                Some(name) => {
                    let text = fill::text(name, &scope)?;
                    // A name that does not tell them apart gets the rest behind it.
                    if many && !name.contains("${{") {
                        format!("{text} ({called})")
                    } else {
                        text
                    }
                }
                None if many && !called.is_empty() => format!("{} ({called})", job.id),
                None => job.id.clone(),
            };
            let name: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
            let may_fail = fill::value(&job.may_fail, &scope)?;
            it = it.with("may_fail", is_yes(&may_fail) && may_fail != "false");
            new.push(it.with(
                "name",
                format!("{}{name}", prefix.clone().unwrap_or_default()),
            ));
        }
        let at = self
            .jobs
            .iter()
            .position(|job| job.id == record.id)
            .unwrap_or(0);
        self.jobs.splice(at..=at, new);
        Ok(true)
    }

    /// Begins a job that is another workflow.
    async fn calls(
        &mut self,
        record: &Record,
        job: &Job,
        above: &str,
    ) -> Result<std::result::Result<bool, String>> {
        if record.text("key").matches('/').count() > 8 {
            return Ok(Err("workflows use each other too deeply".into()));
        }
        if self.of(record.text("key")).count() > 1 {
            return Ok(Err("a workflow that is used by another one cannot run in several combinations here yet".into()));
        }
        let Some(calls) = &job.calls else {
            return Ok(Ok(false));
        };
        let scope = self.scope(record, false);
        let mut inputs = serde_json::Map::new();
        for (name, value) in &calls.with {
            match fill::value(value, &scope) {
                Ok(value) => inputs.insert(name.clone(), value),
                Err(why) => return Ok(Err(why)),
            };
        }
        let mut names = serde_json::Map::new();
        for (name, value) in calls.secrets.iter().flatten() {
            // Nobody here ever sees a secret, so it can only be handed on as it is.
            let of = value
                .trim()
                .strip_prefix("${{")
                .and_then(|rest| rest.strip_suffix("}}"));
            let of = of
                .and_then(|of| of.trim().strip_prefix("secrets."))
                .map(str::trim);
            let plain = |of: &&str| of.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let Some(of) = of.filter(plain) else {
                return Ok(Err(format!(
                    "the secret {name} for another workflow has to be written as ${{{{ secrets.NAME }}}}"
                )));
            };
            names.insert(name.to_uppercase(), json!(of.to_uppercase()));
        }
        let key = record.text("key").to_owned();
        let given = match &calls.secrets {
            Some(_) => json!({ "inputs": inputs, "secrets": names }),
            None => json!({ "inputs": inputs, "secrets": null }),
        };
        self.set(&record.id, |job| job.with("given", given));
        self.parts.remove(&key);
        if let Err(why) = self.load(&key).await? {
            return Ok(Err(format!("{}: {why}", calls.uses)));
        }
        let part = &self.parts[&key];
        if self.jobs.len() + part.it.jobs.len() > MOST_JOBS {
            let why = format!("a run can have {MOST_JOBS} jobs, and this one has more");
            return Ok(Err(why));
        }
        let mut taken = serde_json::Map::new();
        for input in &part.it.called.inputs {
            match input.take(inputs.get(&input.name)) {
                Ok(value) => taken.insert(input.name.clone(), value),
                Err(why) => return Ok(Err(why)),
            };
        }
        let (now, run) = (self.cx.now, self.run.clone());
        let inside: Vec<Record> = part
            .it
            .jobs
            .iter()
            .enumerate()
            .map(|(place, job)| {
                let place = record.number("place").unwrap_or(0) as usize * 100 + place;
                new_job(self.cx, &run, &key, job, place)
            })
            .collect();
        if let Some(part) = self.parts.get_mut(&key) {
            part.inputs = Value::Object(taken.clone());
        }
        self.set(&record.id, |job| {
            let mut given = job.fields.get("given").cloned().unwrap_or_default();
            given["inputs"] = Value::Object(taken);
            job.with("given", given)
                .with("state", RUNNING)
                .with("began", now)
        });
        self.jobs.extend(inside);
        let _ = above;
        Ok(Ok(true))
    }

    /// Jobs that are other workflows are over once everything in those is.
    async fn callers(&mut self) -> Result<bool> {
        let mut changed = false;
        let open: Vec<Record> = self
            .jobs
            .iter()
            .filter(|job| job.text("state") == RUNNING && job.text("job").is_empty())
            .cloned()
            .collect();
        for job in open {
            let key = job.text("key");
            let inside: Vec<&Record> = self
                .jobs
                .iter()
                .filter(|other| other.text("part_of") == key)
                .collect();
            if inside.is_empty() || !inside.iter().all(|job| is_over(job)) {
                continue;
            }
            let has = |state: &str| inside.iter().any(|job| result(job) == state);
            let state = match () {
                () if has("failure") => FAILED,
                () if has("cancelled") => STOPPED,
                () => PASSED,
            };
            let ids: BTreeSet<String> = inside
                .iter()
                .map(|job| job.text("key").to_owned())
                .collect();
            let (mut outputs, mut foreign) = (serde_json::Map::new(), Vec::new());
            if self.load(key).await?.is_ok() {
                let went = ids.iter().map(|full| {
                    let (result, outputs) = self.went(full);
                    (
                        full.rsplit('/').next().unwrap_or(full).to_owned(),
                        json!({ "result": result, "outputs": outputs }),
                    )
                });
                let mut scope = self.scope(&job, false);
                scope.foreign.extend(self.typed(key));
                for full in &ids {
                    let id = full.rsplit('/').next().unwrap_or(full);
                    scope
                        .foreign
                        .extend(self.theirs(full, &format!("jobs.{id}")));
                }
                scope
                    .contexts
                    .insert("jobs".into(), Value::Object(went.collect()));
                scope
                    .contexts
                    .insert("inputs".into(), self.parts[key].inputs.clone());
                for (name, value) in &self.parts[key].it.called.outputs {
                    let found = fill::found(value, &scope).ok();
                    if found.as_ref().is_some_and(|found| found.foreign) {
                        foreign.push(format!("outputs.{}", name.to_lowercase()));
                    }
                    let value = found.map(|found| shown(&found.value));
                    outputs.insert(name.clone(), json!(value.unwrap_or_default()));
                }
            }
            self.set(&job.id, |job| {
                job.with("state", state)
                    .with("foreign", foreign)
                    .with("outputs", Value::Object(outputs))
            });
            changed = true;
        }
        Ok(changed)
    }

    /// The secrets that a job may have, by the name it uses, and those it does not get.
    fn secrets(&self, job: &Job, above: &str) -> (BTreeMap<String, String>, Vec<String>) {
        let part = &self.parts[above];
        let mut all = asks(&job.raw);
        all.extend(asks(&json!(
            part.it
                .env
                .iter()
                .map(|(_, value)| value)
                .collect::<Vec<_>>()
        )));
        let wants = secrets(&all);
        let wants: Vec<String> = match wants {
            Some(these) => these.into_iter().collect(),
            None => self.known.iter().map(|(name, _)| name.clone()).collect(),
        };
        let (mut out, mut missing) = (BTreeMap::new(), Vec::new());
        for name in wants.into_iter().filter(|name| name != "GITHUB_TOKEN") {
            // Through every workflow on the way, each with its own names.
            let (mut real, mut at) = (Some(name.clone()), above.to_owned());
            while let (Some(now), false) = (&real, at.is_empty()) {
                if let Some(names) = &self.parts[&at].secrets {
                    real = names.get(&now.to_uppercase()).cloned();
                }
                at = at
                    .rsplit_once('/')
                    .map_or(String::new(), |(above, _)| above.to_owned());
            }
            let known = real.and_then(|real| {
                self.known
                    .iter()
                    .find(|(known, _)| known.eq_ignore_ascii_case(&real))
            });
            match known {
                Some((real, branches)) if self.may_have(branches) => {
                    out.insert(name, real.clone());
                }
                _ => missing.push(name),
            }
        }
        (out, missing)
    }

    /// Whether a secret is for this run.
    fn may_have(&self, branches: &[String]) -> bool {
        // It runs in the place of the main branch, and hears what others wrote. At
        // GitHub that has given away the secrets of a great many projects.
        if self.run.text("event") == "pull_request_target" {
            return false;
        }
        let branch = self.run.text("branch");
        if branch.is_empty() {
            // A tag. Whoever can make one can make it on any commit.
            let tag = self
                .run
                .text("ref")
                .strip_prefix("refs/tags/")
                .unwrap_or_default();
            return branches.iter().any(|one| {
                one == "*"
                    || one
                        .strip_prefix("tag:")
                        .is_some_and(|one| crate::driver::access::fits(one, tag))
            });
        }
        match branches.is_empty() {
            true => branch == self.main,
            false => branches
                .iter()
                .any(|one| crate::driver::access::fits(one, branch)),
        }
    }

    /// Gives a job to the computers.
    async fn starts(
        &mut self,
        record: &Record,
        job: &Job,
        above: &str,
    ) -> Result<std::result::Result<bool, String>> {
        match self.asks_for(record, job, above).await? {
            Err(why) => Ok(Err(why)),
            Ok((ask, missing)) => {
                let (id, now) = (ask.id.clone(), self.cx.now);
                self.asks.push(ask);
                self.set(&record.id, |job| {
                    let job = job
                        .with("state", RUNNING)
                        .with("job", id)
                        .with("began", now);
                    if missing.is_empty() {
                        job
                    } else {
                        job.with("missing", missing)
                    }
                });
                Ok(Ok(true))
            }
        }
    }

    async fn asks_for(
        &self,
        record: &Record,
        job: &Job,
        above: &str,
    ) -> Result<std::result::Result<(JobAsk, Vec<String>), String>> {
        let part = &self.parts[above];
        let scope = self.scope(record, false);
        let runs_on = match fill::value(&job.runs_on, &scope) {
            Ok(value) => value,
            Err(why) => return Ok(Err(format!("runs-on: {why}"))),
        };
        let where_to = place(
            &labels(&runs_on),
            job.container.is_some(),
            &self.settings.images,
        );
        let machine = job.container.is_none() && where_to.image.is_some();
        let container = job.container.clone().or_else(|| {
            where_to.image.clone().map(|image| Container {
                image,
                ..Container::default()
            })
        });
        // Only to show it. The computer works it out again, with what only it knows.
        let image = container
            .as_ref()
            .map(|it| fill::text(&it.image, &scope).unwrap_or(it.image.clone()));
        if image.as_ref().is_some_and(String::is_empty) {
            return Ok(Err("its container has no image".into()));
        }
        let commit = self
            .run
            .text("commit")
            .parse::<Id>()
            .map_err(|_| Error::broken("a run without a commit"))?;
        let source = self
            .run
            .text("source")
            .parse::<Id>()
            .map_err(|_| Error::broken("a run without a commit"))?;
        let mut steps = job.steps.clone();
        if let Some((project, at)) = &part.from {
            for step in &mut steps {
                if let Some(Ok(Uses::Same(path))) = step.uses.as_deref().map(Uses::read) {
                    step.uses = Some(format!("{project}/{path}@{at}"));
                }
            }
        }
        let Needs {
            missing,
            there,
            same,
            ours,
        } = needs(self.cx, self.repo, &steps, commit, self.settings.github).await?;
        if let Some((project, _, at)) = missing.first() {
            return Ok(Err(format!(
                "{project}@{at} is not here. Press \"Run again\" to get it"
            )));
        }
        let (mut actions, mut files) = (BTreeMap::new(), BTreeMap::new());
        for (uses, (pin, path, action)) in there {
            let commit = pin.text("commit").to_owned();
            let file = format!("nbk/{commit}.tgz");
            // One that is made of steps only needs its files too: they can be scripts.
            files.insert(file.clone(), pin.text("file").to_owned());
            actions.insert(
                uses,
                Ready {
                    file,
                    path,
                    commit,
                    action,
                },
            );
        }
        for (uses, (path, action)) in same {
            let blob = packed(self.cx, self.repo, source, &path).await?;
            let commit = format!(
                "{}-{}",
                &source.to_string()[..12],
                &blob.id[..12.min(blob.id.len())]
            );
            let file = format!("nbk/{commit}.tgz");
            files.insert(file.clone(), blob.id);
            actions.insert(
                uses,
                Ready {
                    file,
                    path,
                    commit,
                    action,
                },
            );
        }
        for uses in ours {
            let action = nbk_workflow::read::Action {
                runs: Runs::Steps(vec![]),
                ..Default::default()
            };
            actions.insert(
                uses,
                Ready {
                    action,
                    ..Ready::default()
                },
            );
        }
        let (given, not_given) = self.secrets(job, above);
        let caches = job.caches.or(part.it.caches);
        // Nothing in a file that another one uses gives more than that other one has.
        let pushes = match above.is_empty() {
            true => job.pushes.or(part.pushes),
            false => Some(part.pushes == Some(true) && job.pushes != Some(false)),
        };
        let door = self.door(caches, pushes);
        let mut contexts = scope.contexts;
        contexts.insert("github".into(), {
            let mut github = contexts["github"].clone();
            github["job"] = json!(job.id);
            github["cache_mode"] = json!(match (door.reads, door.writes) {
                (true, true) => "write",
                (true, false) => "read",
                (false, true) => "write-only",
                _ => "none",
            });
            github
        });
        let script = Script {
            contexts,
            foreign: scope.foreign.into_iter().collect(),
            env: vec![part.it.env.clone(), job.env.clone()] as Vec<Pairs>,
            defaults: nbk_workflow::read::Defaults {
                shell: job
                    .defaults
                    .shell
                    .clone()
                    .or(part.it.defaults.shell.clone()),
                folder: job
                    .defaults
                    .folder
                    .clone()
                    .or(part.it.defaults.folder.clone()),
            },
            container,
            machine,
            services: job.services.clone(),
            steps,
            outputs: job.outputs.clone(),
            actions,
            repository: self.settings.called.clone(),
        };
        let minutes = fill::value(&job.limit, &self.scope(record, false)).unwrap_or_default();
        let minutes = shown(&minutes)
            .parse::<f64>()
            .ok()
            .filter(|minutes| *minutes > 0.0)
            .unwrap_or(LIMIT);
        let text = serde_json::to_vec(&script).map_err(|e| Error::broken(e.to_string()))?;
        let blob = self.cx.put_blob("workflows", text).await?;
        files.insert(FILE.into(), blob.id);
        let mut borrowed = BTreeMap::new();
        for (name, real) in given {
            if let Some(secret) = self.cx.secret(&plan::secret_name(&real)).await? {
                borrowed.insert(name, secret);
            }
        }
        let ask = JobAsk {
            id: self.cx.new_id(),
            title: format!("{}, {}", self.run.text("name"), record.text("name")),
            cores: if image.is_some() {
                self.settings.cores
            } else {
                1
            },
            image,
            steps: true,
            door: Some(door),
            secrets: borrowed,
            files: files
                .into_iter()
                .map(|(to, blob)| JobFile { to, blob })
                .collect(),
            tags: where_to.tags,
            limit: Some((minutes * 60.0).min(7.0 * 24.0 * 3600.0) as u32),
            tries: 1,
            over: Some(WENT.into()),
            ..JobAsk::default()
        };
        Ok(Ok((ask, not_given)))
    }

    /// What the key of a job opens.
    fn door(&self, caches: Option<Caches>, pushes: Option<bool>) -> JobDoor {
        let run = &self.run;
        let main = format!("refs/heads/{}", self.main);
        let into = run
            .fields
            .get("event_data")
            .and_then(|data| data["pull_request"]["base"]["ref"].as_str());
        let mut scopes = vec![run.text("ref").to_owned()];
        scopes.extend(into.map(|into| format!("refs/heads/{into}")));
        scopes.push(main);
        scopes.dedup();
        // These run in the place of a branch and hear what others wrote.
        let careful = matches!(run.text("event"), "pull_request_target" | "workflow_run");
        let caches = caches.unwrap_or(Caches {
            reads: true,
            writes: true,
        });
        JobDoor {
            name: self.settings.called.clone(),
            write: pushes.unwrap_or(false) && run.text("event") != "pull_request_target",
            run: format!("{}-{}", run.number("number").unwrap_or(0), run.id),
            scope: run.text("ref").to_owned(),
            scopes,
            reads: caches.reads,
            writes: caches.writes && !careful,
        }
    }
}

/// Every job in a line with this name.
async fn cx_group(cx: &Cx, group: &str) -> Result<Vec<Record>> {
    let these = Query::of(JOB, 0).only("group", Is::Equal, group);
    cx.all(these.only("state", Is::OneOf, vec![WAITING, RUNNING]))
        .await
}

/// Ends runs that never began within a day: what they waited for did not end, or nobody
/// is left who could go on with them.
pub async fn give_up(cx: &Cx, mut out: Outcome) -> Result<Outcome> {
    for run in cx
        .all(Query::of(RUN, 0).only("state", Is::Equal, WAITING))
        .await?
    {
        if run.number("at").is_some_and(|at| cx.now - at > TOO_LONG) {
            out = ends(
                cx,
                out,
                stop(cx, run, STOPPED, "it waited for more than a day").await?,
            );
        }
    }
    Ok(out)
}

/// Hears how a job went, and lets the run go on.
pub async fn went(cx: &Cx, over: Value) -> Result<Outcome> {
    if over.is_null() {
        return Ok(Outcome::default());
    }
    let over: JobOver = serde_json::from_value(over).map_err(|e| Error::broken(e.to_string()))?;
    let found = Query::of(JOB, 1).only("job", Is::Equal, over.id.as_str());
    let Some(job) = cx.records(&found).await?.into_iter().next() else {
        return Ok(Outcome::default());
    };
    let Some(run) = cx.find(RUN, job.text("run")).await? else {
        return Ok(Outcome::default());
    };
    if is_over(&job) {
        return Ok(Outcome::default().wakes_if(cx));
    }
    let report = over
        .report
        .and_then(|report| serde_json::from_value::<Report>(report).ok());
    let state = match (over.state, &report) {
        (JobState::Done, _) => PASSED,
        (JobState::Stopped, _) => STOPPED,
        (_, Some(report)) if report.end == End::Cancelled => FAILED,
        _ => FAILED,
    };
    let mut now = job.clone().with("state", state).with("ended", over.ended);
    if let Some(began) = over.began {
        now = now.with("began", began);
    }
    if let Some(why) = over.why.filter(|_| state != PASSED) {
        now = now.with("why", why);
    }
    if let Some(report) = report {
        let outputs: serde_json::Map<_, _> = report
            .outputs
            .into_iter()
            .map(|(name, value)| (name, json!(value)))
            .collect();
        let mut foreign: Vec<String> = now
            .texts("foreign")
            .into_iter()
            .map(str::to_owned)
            .collect();
        foreign.retain(|one| one.starts_with("matrix."));
        let theirs = report.foreign.iter();
        foreign.extend(theirs.map(|name| format!("outputs.{}", name.to_lowercase())));
        now = now.with("foreign", foreign);
        now = now.with("outputs", Value::Object(outputs));
        now = now.with(
            "steps",
            serde_json::to_value(&report.steps).unwrap_or_default(),
        );
        now = now.with(
            "marks",
            serde_json::to_value(&report.marks).unwrap_or_default(),
        );
        let summary: String = report.summary.chars().take(LONGEST_SUMMARY).collect();
        if !summary.trim().is_empty() {
            now = now.with("summary", summary);
        }
    }
    let mut out = check(Outcome::default(), &run, &now, cx.now);
    for left in over.left {
        let days = i64::from(left.days.unwrap_or(DAYS as u32)).clamp(1, 400);
        let id = id_of(&["left", &run.id, &left.name]);
        out = out.put(
            Record::new(LEFT, id)
                .with("run", run.id.as_str())
                .with("name", left.name)
                .with("file", left.blob.id)
                .with("at", cx.now)
                .with("until", cx.now + days * 24 * 3600 * 1000),
        );
    }
    out = out.put(now.clone());
    if cx.caller.user.is_some() && cx.caller.level >= Level::Write {
        return Ok(out.wake_me(GO, cx.now));
    }
    // Nobody is left who could go on with it.
    let over = stop(
        cx,
        run,
        FAILED,
        "whoever this runs for cannot write here any more",
    )
    .await?;
    let others = over
        .jobs
        .iter()
        .filter(|other| other.id != now.id)
        .cloned()
        .collect();
    // This one is over, so it is not waited for.
    let asks: Vec<JobAsk> = over
        .asks
        .into_iter()
        .filter(|ask| ask.id != now.text("job"))
        .collect();
    let mut run = over.run;
    if asks.is_empty() && !is_over(&run) {
        run = run.with("state", FAILED).with("ended", cx.now);
    }
    // A job of nobody cannot be told anything. Each of them ends by itself, because
    // whoever it runs for is gone.
    Ok(ends(
        cx,
        out,
        Over {
            run,
            jobs: others,
            asks: vec![],
        },
    ))
}

trait Wakes {
    fn wakes_if(self, cx: &Cx) -> Self;
}

impl Wakes for Outcome {
    /// Asks for whatever comes next, if there is somebody to do it as.
    fn wakes_if(self, cx: &Cx) -> Self {
        match cx.caller.user {
            Some(_) => self.wake_me(GO, cx.now),
            None => self,
        }
    }
}
