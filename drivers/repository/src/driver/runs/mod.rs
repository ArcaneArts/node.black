//! Workflows of a repository, and the runs of them. `docs/COMPUTERS.md` says whose
//! access a run has and what it may do. That decides most of what is in here.
//!
//! - `see.rs` finds out what happened and makes a run for each workflow that waits for
//!   it. A run belongs to whoever caused it.
//! - `fetch.rs` gets ready-made steps from GitHub, once, and pins them.
//! - `go.rs` starts every job whose time has come, and hears how it went.
//! - `plan.rs` is what all of them know about files and expressions.
//! - `github.rs` answers the few questions of GitHub's API that steps ask.

mod fetch;
pub mod github;
mod go;
pub mod kind;
mod pack;
mod plan;
mod see;

use super::kind::{CHECK, PULL, TIP};
use super::open;
use super::tips::HEADS;
use kind::*;
use nbk_driver::*;
use nbk_workflow::when::On;
use nbk_workflow::workflow;
use plan::Settings;
use see::{Happened, Maker};
use std::collections::BTreeSet;

/// How many runs are kept, with everything about them.
const KEPT: usize = 1000;

fn text(input: &Fields, field: &str) -> String {
    let text = input.get(field).and_then(Value::as_str);
    text.unwrap_or_default().trim().to_owned()
}

/// Asks for a look at what is new, if anything in this could start a workflow.
pub async fn after(cx: &Cx, out: Outcome) -> Result<Outcome> {
    let matters = |change: &Change| match change {
        Change::Put(it) | Change::Patch(it) => it.kind == TIP || it.kind == PULL,
        _ => false,
    };
    if cx.caller.user.is_none() || !out.changes.iter().any(matters) || !Settings::of(cx).await?.on {
        return Ok(out);
    }
    Ok(out.wake_me(LOOK, cx.now))
}

/// The names of the jobs that wait to begin for a commit.
pub async fn waiting(cx: &Cx, commit: &str) -> Result<Vec<String>> {
    let runs = Query::of(RUN, 0).only("commit", Is::Equal, commit).only(
        "state",
        Is::OneOf,
        vec![WAITING, RUNNING],
    );
    let mut out = Vec::new();
    for run in cx.all(runs).await?.iter().filter(|run| go::has_checks(run)) {
        let jobs = Query::of(JOB, 0).only("run", Is::Equal, run.id.as_str());
        let jobs = cx.all(jobs).await?;
        let jobs = jobs.iter().filter(|job| job.text("state") == WAITING);
        out.extend(jobs.map(|job| job.text("name").to_owned()));
    }
    Ok(out)
}

/// Whether a job that has not begun could become a check with this name. Its combinations,
/// and the jobs of a workflow that it uses, have more behind its own.
pub fn is_for(job: &str, name: &str) -> bool {
    let rest = name.strip_prefix(job);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(" (") || rest.starts_with(" / "))
}

/// Nothing about runs is written by a device. What they did would not be true, and a
/// check that passed because somebody says so is none.
pub fn follow(edits: &[Edit]) -> Result<()> {
    let ours =
        |it: &Record| OURS.contains(&&*it.kind) || it.kind == CHECK && !it.text("run").is_empty();
    let any = edits.iter().any(|edit| {
        edit.before.as_ref().is_some_and(ours) || edit.after.as_ref().is_some_and(ours)
    });
    match any {
        true => Err(Error::bad_input(
            "changes",
            "about workflows are made with their actions",
        )),
        false => Ok(()),
    }
}

pub fn is_runner(runner: &str) -> bool {
    [LOOK, FETCH, GO, WENT, CLOCK].contains(&runner)
}

pub async fn run(cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
    match runner {
        LOOK => see::look(cx).await,
        FETCH => fetch::run(cx).await,
        GO => go::go(cx).await,
        WENT => go::went(cx, memo).await,
        _ => see::clock(cx).await,
    }
}

pub fn is_action(action: &str) -> bool {
    kind::actions().iter().any(|def| def.id == action)
}

pub async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let input = &call.input;
    let on = || {
        call.on
            .clone()
            .ok_or_else(|| Error::bad_input("on", "is required"))
    };
    match &*call.action {
        "workflows" => workflows(cx, &text(input, "at")).await,
        "set_runs" => set(cx, input).await,
        "set_secret" => set_secret(cx, input).await,
        "remove_secret" => {
            let it = on()?;
            cx.forget_secret(&plan::secret_name(it.text("name")))
                .await?;
            Ok(Outcome::default().say("secret_removed", &it).remove(&it))
        }
        "set_variable" => {
            let name = variable_name(&text(input, "name"))?;
            let id = super::reviewing::id_of(&["variable", &name]);
            let value = input
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let it = Record::new(VARIABLE, id)
                .with("name", name)
                .with("value", value);
            Ok(Outcome::default().say("variable_set", &it).put(it))
        }
        "remove_variable" => {
            let it = on()?;
            Ok(Outcome::default().say("variable_removed", &it).remove(&it))
        }
        "run_workflow" => by_hand(cx, input).await,
        "run_again" => again(cx, &on()?, input).await,
        "stop_run" => {
            let run = on()?;
            if !matches!(run.text("state"), WAITING | RUNNING) {
                return Err(Error::bad_input("run", "is over already"));
            }
            let why = format!("{} stopped it", cx.caller.name);
            let over = go::stop(cx, run.clone(), STOPPED, &why).await?;
            Ok(go::ends(
                cx,
                Outcome::default().say("run_stopped", &run),
                over,
            ))
        }
        // The next run gets the newest.
        "update_step" => {
            let it = on()?;
            Ok(Outcome::default().say("step_updated", &it).remove(&it))
        }
        "keep_times" => Ok(see::take_over(cx, &on()?)),
        other => Err(Error::unsupported(format!("action {other}"))),
    }
}

/// A name for a secret or a variable, the way GitHub wants it.
fn variable_name(name: &str) -> Result<String> {
    let name = name.to_uppercase();
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let first = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if !first || !name.chars().all(fine) || name.len() > 100 {
        return Err(Error::bad_input(
            "name",
            "has letters, digits and _ in it, such as NPM_TOKEN",
        ));
    }
    if name.starts_with("GITHUB_") {
        return Err(Error::bad_input(
            "name",
            "cannot begin with GITHUB_, because those are there already",
        ));
    }
    Ok(name)
}

async fn set(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let before = cx.find(RUNS, RUNS).await?;
    let was_on = before.as_ref().is_some_and(|it| it.yes("on"));
    let mut it = before.unwrap_or_else(|| Record::new(RUNS, RUNS));
    let called = text(input, "called");
    if !called.is_empty() && plan::full_name(&called).is_none() {
        return Err(Error::bad_input("called", "is written like owner/name"));
    }
    if let Some(images) = input.get("images").filter(|images| !images.is_null()) {
        let one = |it: &Value| {
            let fits = |field: &str| {
                it[field]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty() && !text.starts_with('-'))
            };
            fits("label") && fits("image")
        };
        if !images
            .as_array()
            .is_some_and(|all| all.len() <= 50 && all.iter().all(one))
        {
            return Err(Error::bad_input(
                "images",
                "is a list, each with a label and an image",
            ));
        }
    }
    if input
        .get("cores")
        .and_then(Value::as_i64)
        .is_some_and(|cores| !(1..=256).contains(&cores))
    {
        return Err(Error::bad_input("cores", "is a number from 1 on"));
    }
    it.fields.extend(input.clone());
    let on = it.yes("on");
    let line = match (was_on, on) {
        (false, true) => "runs_on",
        (true, false) => "runs_off",
        _ => "runs_set",
    };
    let mut out = Outcome::default().say(line, &it).put(it);
    if on && !was_on {
        // What is there by now starts nothing.
        out = see::all_seen(cx, out).await?;
        if let Ok((repo, _, at)) = plan::at(cx, "").await {
            out = see::times(cx, &repo, at, out).await?;
        }
    }
    if was_on && !on {
        for one in cx.all(Query::of(TIMES, 0)).await? {
            out = out.remove(&one);
        }
    }
    Ok(out)
}

async fn set_secret(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let name = variable_name(&text(input, "name"))?;
    cx.name_secret("value", &plan::secret_name(&name)).await?;
    let branches: Vec<String> = input
        .get("branches")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|one| Some(one.as_str()?.trim().to_owned()))
        .filter(|one| !one.is_empty())
        .collect();
    let mut it = Record::new(SECRET, super::reviewing::id_of(&["secret", &name]))
        .with("name", name)
        .with("branches", branches)
        .with("at", cx.now);
    if let Some(me) = &cx.caller.user {
        it = it.with("by", me.as_str());
    }
    Ok(Outcome::default().say("secret_set", &it).put(it))
}

/// The workflows of a branch, what starts each, and what of it will not happen.
async fn workflows(cx: &Cx, at: &str) -> Result<Outcome> {
    let (repo, name, id) = match plan::at(cx, at).await {
        Ok(found) => found,
        // Nothing was pushed yet.
        Err(Error::NotFound { .. }) if at.is_empty() => {
            return Ok(Outcome::default().reply(json!({ "at": null, "workflows": [] })));
        }
        Err(e) => return Err(e),
    };
    let used = repo.clone();
    let files = super::wait(move || plan::files(&used, id)).await?;
    let settings = Settings::of(cx).await?;
    let mut all = Vec::new();
    for (path, text) in files {
        let read = match workflow(&text) {
            Ok(read) => read,
            Err(broken) => {
                let note = json!({ "line": broken.line, "stops": true, "text": broken.why });
                all.push(json!({ "path": path, "name": path, "on": [], "by_hand": false, "inputs": [], "notes": [note], "jobs": [], "uses": [] }));
                continue;
            }
        };
        let mut on: Vec<&str> = read
            .on
            .iter()
            .map(|on| match on {
                On::Push { .. } => "push",
                On::Pull { target: false, .. } => "pull_request",
                On::Pull { .. } => "pull_request_target",
                On::Hand => "workflow_dispatch",
                On::Times(_) => "schedule",
                On::Called => "workflow_call",
                On::After { .. } => "workflow_run",
            })
            .collect();
        on.dedup();
        let uses: BTreeSet<&str> = read
            .jobs
            .iter()
            .flat_map(|job| {
                job.steps
                    .iter()
                    .filter_map(|step| step.uses.as_deref())
                    .chain(job.calls.as_ref().map(|calls| &*calls.uses))
            })
            .collect();
        let mut notes: Vec<Value> = read
            .notes
            .iter()
            .filter_map(|note| serde_json::to_value(note).ok())
            .collect();
        for job in &read.jobs {
            notes.extend(expects(job, &settings).map(
                |text| json!({ "line": job.line, "job": job.id, "stops": false, "text": text }),
            ));
        }
        all.push(json!({
            "path": path, "name": read.name.clone().unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).to_owned()),
            "on": on, "by_hand": read.on.contains(&On::Hand), "notes": notes, "uses": uses,
            "inputs": serde_json::to_value(&read.inputs).unwrap_or_default(),
            "jobs": read.jobs.iter().map(|job| job.name.clone().unwrap_or_else(|| job.id.clone())).collect::<Vec<_>>(),
        }));
    }
    Ok(Outcome::default().reply(json!({ "at": name, "commit": id, "workflows": all })))
}

/// What a job expects of a machine of GitHub that it will not find here.
fn expects(job: &nbk_workflow::read::Job, settings: &Settings) -> Option<String> {
    let labels = nbk_workflow::place::labels(&job.runs_on);
    let place = nbk_workflow::place::place(&labels, job.container.is_some(), &settings.images);
    if place.tags.iter().any(|tag| tag == "windows") {
        return Some("steps on Windows itself were never tried here".into());
    }
    let contained = place.image.is_some() || job.container.is_some();
    let docker = |step: &nbk_workflow::read::Step| {
        let word = |text: &String| {
            text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                .any(|word| word == "docker" || word == "docker-compose")
        };
        step.run.as_ref().is_some_and(word)
            || step
                .uses
                .as_deref()
                .is_some_and(|uses| uses.starts_with("docker/"))
    };
    (contained && job.steps.iter().any(docker)).then(|| {
        "it wants to use Docker by itself, and there is none inside a container here. Let it run on a computer itself, with `runs-on: self-hosted`".into()
    })
}

/// Somebody presses the button.
async fn by_hand(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let settings = Settings::of(cx).await?;
    if !settings.on {
        return Err(Error::bad_input(
            "path",
            "runs once an Admin has turned workflows on here",
        ));
    }
    let path = text(input, "path");
    let (repo, branch, at) = plan::at(cx, &text(input, "at")).await?;
    let (used, file) = (repo.clone(), path.clone());
    let read = super::wait(move || plan::file(&used, at, &file)).await?;
    let is_one = path.ends_with(".yml") || path.ends_with(".yaml");
    let read = read
        .filter(|_| is_one)
        .ok_or_else(|| Error::not_found(path.clone()))?;
    let it = workflow(&read).map_err(|broken| Error::bad_input("path", broken.to_string()))?;
    if !it.on.contains(&On::Hand) {
        let why = "does not run by hand. It needs `workflow_dispatch` below `on`";
        return Err(Error::bad_input("path", why));
    }
    let said = input.get("inputs").cloned().unwrap_or_default();
    let mut inputs = serde_json::Map::new();
    for one in &it.inputs {
        let value = one
            .take(said.get(&one.name))
            .map_err(|why| Error::bad_input("inputs", why))?;
        inputs.insert(one.name.clone(), value);
    }
    let unknown = said
        .as_object()
        .into_iter()
        .flatten()
        .find(|(name, _)| !inputs.contains_key(*name));
    if let Some((name, _)) = unknown {
        return Err(Error::bad_input(
            "inputs",
            format!("has {name}, which this workflow does not know"),
        ));
    }
    let what = Happened {
        event: "workflow_dispatch",
        action: None,
        full: format!("{HEADS}{branch}"),
        branch,
        commit: at,
        source: at,
        change: None,
        pull: None,
        data: json!({ "inputs": inputs, "workflow": path }),
    };
    let mut maker = Maker::new(cx, &repo, &settings).await?;
    let out = maker
        .makes(
            cx,
            Outcome::default(),
            &path,
            &it,
            &what,
            Value::Object(inputs),
        )
        .await?;
    let run = out.changes.iter().find_map(|change| match change {
        Change::Put(it) if it.kind == RUN => Some(it.clone()),
        _ => None,
    });
    let run = run.ok_or_else(|| Error::broken("a run that was not made"))?;
    let out = out
        .say("run_started", &run)
        .reply(json!({ "id": run.id, "number": run.number("number") }));
    Ok(maker.goes_on(cx, out))
}

/// Runs something once more, for whoever presses the button. So this is also how
/// somebody lets a run go on that another person could not.
async fn again(cx: &Cx, run: &Record, input: &Fields) -> Result<Outcome> {
    if matches!(run.text("state"), WAITING | RUNNING) {
        return Err(Error::bad_input("run", "is not over yet"));
    }
    if !Settings::of(cx).await?.on {
        return Err(Error::bad_input(
            "run",
            "needs an Admin to turn workflows on here",
        ));
    }
    let failed = input.get("failed").and_then(Value::as_bool) == Some(true);
    let jobs = cx
        .all(Query::of(JOB, 0).only("run", Is::Equal, run.id.as_str()))
        .await?;
    let mut now = run.clone();
    for field in ["ended", "began", "why", "stopping", "ready"] {
        now.fields.remove(field);
    }
    let attempt = run.number("attempt").unwrap_or(1) + 1;
    now = now.with("state", WAITING).with("attempt", attempt);
    now = now
        .with("who", cx.caller.user.clone().unwrap_or_default())
        .with(MARK, cx.caller.mark.as_str());
    let mut out = Outcome::default().say("run_again", run);
    // Those that passed stay, unless something they needed runs again.
    let mut redo: BTreeSet<String> = jobs
        .iter()
        .filter(|job| !failed || job.text("state") != PASSED)
        .map(|job| job.text("key").to_owned())
        .collect();
    loop {
        let more: Vec<String> = jobs
            .iter()
            .filter(|job| !redo.contains(job.text("key")))
            .filter(|job| {
                job.texts("needs").iter().any(|need| redo.contains(*need))
                    || jobs.iter().any(|inner| {
                        inner.text("part_of") == job.text("key") && redo.contains(inner.text("key"))
                    })
            })
            .map(|job| job.text("key").to_owned())
            .collect();
        if more.is_empty() {
            break;
        }
        redo.extend(more);
    }
    let mut nothing_left = true;
    let mut fresh = BTreeSet::new();
    for job in &jobs {
        let key = job.text("key");
        // With a combination that passed, only the others run again.
        let passed = failed
            && job.text("state") == PASSED
            && !job.texts("needs").iter().any(|need| redo.contains(*need));
        let caller = jobs.iter().any(|inner| inner.text("part_of") == key);
        if passed && !caller {
            nothing_left = false;
            continue;
        }
        let mut new = job.clone();
        for field in [
            "ended", "began", "why", "job", "outputs", "steps", "marks", "summary", "missing",
        ] {
            new.fields.remove(field);
        }
        let part = job.text("part_of");
        if caller || !part.is_empty() {
            // What another workflow is made of is worked out again.
            if !part.is_empty() {
                out = out.remove(job);
                continue;
            }
            new.fields.remove("given");
        }
        let once = failed && job.fields.contains_key("nth") && !caller;
        if !once {
            // Its combinations are worked out again, from the first of them.
            for field in ["nth", "matrix", "foreign"] {
                new.fields.remove(field);
            }
            if !fresh.insert(key.to_owned()) {
                out = out.remove(job);
                continue;
            }
        }
        out = out.put(new.with("state", WAITING));
    }
    if jobs.is_empty() || nothing_left && jobs.iter().all(|job| !job.text("part_of").is_empty()) {
        // It never came to have any.
        out = fresh_jobs(cx, &now, out).await?;
    }
    Ok(out.put(now).wake_me(FETCH, cx.now))
}

/// The jobs of a run whose file could not be read the first time. It cannot be another
/// one now, so this ends the same way, and says so again.
async fn fresh_jobs(cx: &Cx, run: &Record, mut out: Outcome) -> Result<Outcome> {
    let repo = open(cx).await?;
    let (Ok(source), path) = (run.text("source").parse(), run.text("path").to_owned()) else {
        return Ok(out);
    };
    let text = super::wait(move || plan::file(&repo, source, &path)).await?;
    let read = text.and_then(|text| workflow(&text).ok());
    let stops = read
        .as_ref()
        .is_none_or(|it| it.notes.iter().any(|note| note.stops));
    if stops {
        return Err(Error::bad_input(
            "run",
            "cannot run, whatever happens. Change its file and push it",
        ));
    }
    for (place, job) in read.iter().flat_map(|it| &it.jobs).enumerate() {
        out = out.put(see::new_job(cx, run, "", job, place));
    }
    Ok(out)
}

/// Removes what nobody can use any more: old runs, and files whose time is over.
pub async fn tidy(cx: &Cx, mut out: Outcome) -> Result<Outcome> {
    let over = Query::of(LEFT, 0);
    for file in cx.all(over).await? {
        if file.number("until").is_some_and(|until| until < cx.now) {
            out = out.remove(&file);
        }
    }
    out = go::give_up(cx, out).await?;
    let newest = cx.records(&Query::of(RUN, KEPT).down("number")).await?;
    let Some(last) = newest
        .last()
        .filter(|_| newest.len() == KEPT)
        .and_then(|run| run.number("number"))
    else {
        return Ok(out);
    };
    for run in cx
        .records(&Query::of(RUN, 100).only("number", Is::Below, last))
        .await?
    {
        if matches!(run.text("state"), WAITING | RUNNING) {
            continue;
        }
        for job in cx
            .all(Query::of(JOB, 0).only("run", Is::Equal, run.id.as_str()))
            .await?
        {
            out = out.remove(&job);
        }
        for file in plan::left(cx, &run.id).await? {
            out = out.remove(&file);
        }
        out = out.remove(&run);
    }
    Ok(out)
}
