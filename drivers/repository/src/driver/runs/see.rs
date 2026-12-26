//! What happened, and which workflows it starts.
//!
//! Nothing about a run is saved together with a push. A push can be taken back, and
//! must not wait for this. So whoever pushed asks for a run of [`look`], as themselves,
//! and that compares every branch and every pull request with what was seen of it last.
//!
//! Each run belongs to whoever caused it. So somebody only finds what they did
//! themselves: a branch that they moved last, a pull request that they opened. The rest
//! waits for whoever did that.

use super::kind::*;
use super::plan::{self, Here, Settings};
use crate::driver::kind::{PULL, TIP};
use crate::driver::tips::{HEADS, TAGS};
use crate::driver::{open, wait};
use crate::git::{self, Id, Log, Repo};
use nbk_driver::*;
use nbk_workflow::cron::{Cron, written};
use nbk_workflow::when::{Happened as Sort, On};
use nbk_workflow::{Workflow, fill, workflow};
use std::collections::{BTreeMap, BTreeSet};

/// How many files of a change are looked at, to know whether a workflow cares.
const FILES: usize = 3000;
/// How many commits of a push a workflow hears of, the same as at GitHub.
const COMMITS: usize = 20;
/// Whoever writes one of these in a commit wants no runs for it.
const SKIP: [&str; 5] = [
    "[skip ci]",
    "[ci skip]",
    "[no ci]",
    "[skip actions]",
    "[actions skip]",
];

/// Something that happened, in the words of GitHub.
#[derive(Debug, Clone)]
pub struct Happened {
    pub event: &'static str,
    pub action: Option<&'static str>,
    /// `refs/heads/main`.
    pub full: String,
    /// The branch that decides about secrets. For a pull request it is its own.
    pub branch: String,
    /// What is checked out.
    pub commit: Id,
    /// Where the workflow is from.
    pub source: Id,
    /// Where the change that files are looked for in begins and ends.
    pub change: Option<(Option<Id>, Id)>,
    pub pull: Option<Record>,
    pub data: Value,
}

/// A name for somebody without spaces, as GitHub has them.
pub fn login(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join("-")
}

fn about(called: &str, main: &str) -> Value {
    let (owner, name) = called.split_once('/').unwrap_or(("node.black", called));
    json!({
        "full_name": called, "name": name, "owner": { "login": owner }, "default_branch": main,
        "private": true, "fork": false,
    })
}

fn pull_data(pull: &Record, called: &str, main: &str, base: Id) -> Value {
    let repository = about(called, main);
    let labels: Vec<_> = pull
        .texts("labels")
        .iter()
        .map(|name| json!({ "name": name }))
        .collect();
    json!({
        "number": pull.number("number"),
        "id": pull.number("number"),
        "title": pull.text("title"),
        "body": pull.text("text"),
        "draft": pull.yes("draft"),
        "state": if pull.text("state") == "open" { "open" } else { "closed" },
        "merged": pull.text("state") == "merged",
        "labels": labels,
        "user": { "login": pull.text("author") },
        "head": { "ref": pull.text("from"), "sha": pull.text("head"), "repo": repository },
        "base": { "ref": pull.text("into"), "sha": base.to_string(), "repo": repository },
    })
}

/// How a pull request was, for the next time.
fn as_seen(pull: &Record) -> Value {
    json!({
        "head": pull.text("head"), "state": pull.text("state"), "draft": pull.yes("draft"),
        "title": pull.text("title"), "text": pull.text("text"), "into": pull.text("into"),
        "labels": pull.texts("labels"), "changed": pull.number("changed"),
    })
}

/// Who is behind what is different, if anybody knows. What it starts is written by whoever
/// pushed to the branch, and runs with the access of this one. So it is never somebody who
/// only happens to be there.
fn whose<'a>(pull: &'a Record, was: Option<&Value>, mover: Option<&'a str>) -> Option<&'a str> {
    let Some(was) = was else {
        return Some(pull.text("author")).filter(|who| !who.is_empty());
    };
    // With an older time in it, somebody took a change back, and what stands there about
    // who made it is about the time before.
    let is_new = pull.number("changed") >= was["changed"].as_i64();
    let who = |field: &str| Some(pull.text(field)).filter(|who| is_new && !who.is_empty());
    let (touched, by) = (who("touched"), who("by"));
    if was["state"] != *pull.text("state") {
        return if pull.text("state") == "open" {
            touched
        } else {
            by
        };
    }
    if was["head"] != *pull.text("head") {
        return mover.filter(|who| !who.is_empty());
    }
    touched
}

/// What happened to a pull request since then.
fn news(pull: &Record, was: Option<&Value>) -> Vec<&'static str> {
    let Some(was) = was else {
        let open = pull.text("state") == "open";
        return if open { vec!["opened"] } else { vec![] };
    };
    let now = as_seen(pull);
    let mut out = Vec::new();
    if was["state"] != now["state"] {
        let open = now["state"] == "open";
        return vec![if open { "reopened" } else { "closed" }];
    }
    if now["state"] != "open" {
        return out;
    }
    if was["head"] != now["head"] {
        out.push("synchronize");
    }
    if was["draft"] != now["draft"] {
        out.push(if pull.yes("draft") {
            "converted_to_draft"
        } else {
            "ready_for_review"
        });
    }
    if ["title", "text", "into"]
        .iter()
        .any(|field| was[field] != now[field])
    {
        out.push("edited");
    }
    if was["labels"] != now["labels"] {
        out.push("labeled");
    }
    out
}

fn commit_data(repo: &Repo, id: Id) -> git::Result<Value> {
    let commit = repo.commit(id)?;
    let message = match commit.body.is_empty() {
        true => commit.title.clone(),
        false => format!("{}\n\n{}", commit.title, commit.body),
    };
    let person = |it: &git::Person| json!({ "name": it.name, "email": it.email, "username": login(&it.name) });
    Ok(json!({
        "id": id.to_string(), "message": message, "timestamp": written(commit.committer.time),
        "author": person(&commit.author), "committer": person(&commit.committer),
    }))
}

fn wants_none(repo: &Repo, id: Id) -> git::Result<bool> {
    let commit = repo.commit(id)?;
    let says = |text: &str| SKIP.iter().any(|skip| text.contains(skip));
    Ok(says(&commit.title) || says(&commit.body))
}

/// Everything there is right now, as seen. So nothing old starts anything when
/// workflows are turned on.
pub async fn all_seen(cx: &Cx, mut out: Outcome) -> Result<Outcome> {
    for tip in cx.all(Query::of(TIP, 0)).await? {
        out = out.put(Record::new(SEEN, tip.id.as_str()).with("was", json!(tip.text("commit"))));
    }
    for pull in cx.all(Query::of(PULL, 0)).await? {
        out = out.put(Record::new(SEEN, pull.id.as_str()).with("was", as_seen(&pull)));
    }
    Ok(out)
}

/// Who did something, for whoever looks at it now: a user, or nothing if nobody will go on
/// with it. `mark` is how they came in then.
///
/// Another way in to the same avatar looks for itself, so that one is somebody else here.
/// And if they left the avatar, whoever is on it now did not do it.
async fn did(cx: &Cx, user: &str, mark: &str) -> Result<String> {
    let same = mark.is_empty() || mark == cx.caller.mark;
    if same || cx.caller.user.as_deref() != Some(user) {
        return Ok(user.to_owned());
    }
    Ok(match cx.still_in(user, mark).await? {
        true => format!("{user}/{mark}"),
        false => String::new(),
    })
}

/// Finds what is new, and makes a run of every workflow that waits for it.
pub async fn look(cx: &Cx) -> Result<Outcome> {
    let settings = Settings::of(cx).await?;
    let Some(me) = cx
        .caller
        .user
        .clone()
        .filter(|_| settings.on && cx.caller.level >= Level::Write)
    else {
        return Ok(Outcome::default());
    };
    let repo = open(cx).await?;
    let seen = cx.all(Query::of(SEEN, 0)).await?;
    let seen: BTreeMap<&str, &Value> = seen
        .iter()
        .filter_map(|one| Some((&*one.id, one.fields.get("was")?)))
        .collect();
    let main = {
        let repo = repo.clone();
        wait(move || repo.default_branch()).await?
    };
    let mut out = Outcome::default();
    let mut all = Vec::new();

    let mut movers: BTreeMap<String, String> = BTreeMap::new();
    let (mut fresh, mut main_moved) = (Vec::new(), None);
    for tip in cx.all(Query::of(TIP, 0)).await? {
        let (name, commit, by) = (tip.text("name"), tip.text("commit"), tip.text("by"));
        let by = did(cx, by, tip.text(MARK)).await?;
        let is_me = by == me;
        if let Some(branch) = name.strip_prefix(HEADS) {
            movers.insert(branch.to_owned(), by);
        }
        let was = seen.get(&*tip.id).and_then(|was| was.as_str());
        if was == Some(commit) || !is_me {
            continue;
        }
        out = out.put(Record::new(SEEN, tip.id.as_str()).with("was", json!(commit)));
        fresh.push((
            name.to_owned(),
            was.and_then(|was| was.parse::<Id>().ok()),
            commit.to_owned(),
        ));
    }
    for (name, was, commit) in fresh {
        let (repo, called, main) = (repo.clone(), settings.called.clone(), main.clone());
        let me = login(&cx.caller.name);
        let found = wait(move || {
            let Ok(new) = commit.parse::<Id>() else { return Ok(None) };
            // What a job pushed with its key starts nothing. Two workflows could go on
            // for ever otherwise.
            let by_job = repo.moves(&name, was)?.last().is_some_and(|last| last.by_job);
            let top = match name.starts_with(TAGS) {
                true => repo.find(&name)?,
                false => new,
            };
            let main_moved = (name == format!("{HEADS}{main}")).then_some(new);
            if by_job || wants_none(&repo, top)? {
                return Ok(Some((None, main_moved)));
            }
            let before = was.filter(|was| repo.contains(*was));
            let log = Log { from: vec![top], without: before.into_iter().collect(), limit: COMMITS, after: None };
            let mut commits = Vec::new();
            for row in repo.log(&log)?.rows {
                commits.push(commit_data(&repo, row.commit.id)?);
            }
            commits.reverse();
            let forced = match before {
                Some(before) => !repo.is_part_of(before, top)?,
                None => false,
            };
            // A new branch is compared with where it left the main one.
            let from = match before {
                Some(before) => Some(before),
                None => repo.branch(&main)?.filter(|main| *main != top).and_then(|main| repo.split(main, top).ok().flatten()),
            };
            let data = json!({
                "ref": name, "before": was.map_or("0".repeat(40), |was| was.to_string()), "after": top.to_string(),
                "created": was.is_none(), "deleted": false, "forced": forced,
                "commits": commits, "head_commit": commit_data(&repo, top)?,
                "repository": about(&called, &main), "pusher": { "name": me }, "sender": { "login": me },
            });
            let branch = name.strip_prefix(HEADS).unwrap_or_default().to_owned();
            let one = Happened {
                event: "push", action: None, full: name, branch, commit: top, source: top,
                change: Some((from, top)), pull: None, data,
            };
            Ok(Some((Some(one), main_moved)))
        })
        .await?;
        if let Some((one, moved)) = found {
            all.extend(one);
            main_moved = main_moved.or(moved);
        }
    }

    for pull in cx.all(Query::of(PULL, 0)).await? {
        let was = seen.get(&*pull.id).copied();
        if was == Some(&as_seen(&pull)) {
            continue;
        }
        // The same for whoever touched it last. The mark is theirs, and says nothing about
        // anybody else in there.
        let mut asked = pull.clone();
        let last = pull.text("touched");
        for field in ["author", "touched", "by"] {
            if pull.text(field) == last {
                asked = asked.with(field, did(cx, last, pull.text(MARK)).await?);
            }
        }
        let mover = movers.get(pull.text("from")).map(String::as_str);
        let whose = whose(&asked, was, mover);
        // Somebody else did it, and will find it.
        if whose.is_some_and(|who| who != me) {
            continue;
        }
        let happened = match whose {
            Some(_) => news(&pull, was),
            None => vec![],
        };
        out = out.put(Record::new(SEEN, pull.id.as_str()).with("was", as_seen(&pull)));
        let (repo, called, main, me) = (
            repo.clone(),
            settings.called.clone(),
            main.clone(),
            login(&cx.caller.name),
        );
        let found = wait(move || {
            let (Ok(head), Some(into)) = (
                pull.text("head").parse::<Id>(),
                repo.branch(pull.text("into"))?,
            ) else {
                return Ok(vec![]);
            };
            if !repo.contains(head) || wants_none(&repo, head)? {
                return Ok(vec![]);
            }
            let split = repo.split(into, head)?;
            let mut out = Vec::new();
            for action in happened {
                let data = json!({
                    "action": action, "number": pull.number("number"),
                    "pull_request": pull_data(&pull, &called, &main, into),
                    "repository": about(&called, &main), "sender": { "login": me },
                });
                let full = format!(
                    "refs/pull/{}/merge",
                    pull.number("number").unwrap_or_default()
                );
                let own = Happened {
                    event: "pull_request",
                    action: Some(action),
                    full,
                    branch: pull.text("from").into(),
                    commit: head,
                    source: head,
                    change: Some((split, head)),
                    pull: Some(pull.clone()),
                    data,
                };
                // This one trusts nothing of the pull request, and checks out the branch
                // that it goes into.
                let target = Happened {
                    event: "pull_request_target",
                    full: format!("{HEADS}{}", pull.text("into")),
                    branch: pull.text("into").into(),
                    commit: into,
                    source: into,
                    ..own.clone()
                };
                out.extend([own, target]);
            }
            Ok(out)
        });
        all.extend(found.await?);
    }

    let mut maker = Maker::new(cx, &repo, &settings).await?;
    for one in all {
        out = maker.starts(cx, out, &one).await?;
    }
    if let Some(at) = main_moved {
        out = times(cx, &repo, at, out).await?;
    }
    Ok(maker.goes_on(cx, out))
}

/// The path of a workflow, and what is in it.
type File = (
    String,
    std::result::Result<Workflow, nbk_workflow::yaml::Broken>,
);

/// Makes runs, and gives them numbers.
pub struct Maker<'a> {
    repo: &'a Repo,
    settings: &'a Settings,
    vars: Value,
    last: i64,
    nth: BTreeMap<String, i64>,
    pub made: usize,
    read: BTreeMap<Id, Vec<File>>,
}

impl<'a> Maker<'a> {
    pub async fn new(cx: &Cx, repo: &'a Repo, settings: &'a Settings) -> Result<Self> {
        let last = cx.records(&Query::of(RUN, 1).down("number")).await?;
        Ok(Self {
            repo,
            settings,
            vars: plan::variables(cx).await?,
            last: last
                .first()
                .and_then(|run| run.number("number"))
                .unwrap_or(0),
            nth: BTreeMap::new(),
            made: 0,
            read: BTreeMap::new(),
        })
    }

    async fn all_at(&mut self, at: Id) -> Result<()> {
        if !self.read.contains_key(&at) {
            let repo = self.repo.clone();
            let files = wait(move || plan::files(&repo, at)).await?;
            let read = files
                .into_iter()
                .map(|(path, text)| (path, workflow(&text)));
            self.read.insert(at, read.collect());
        }
        Ok(())
    }

    /// Asks for whatever comes next, if there are new runs.
    pub fn goes_on(&self, cx: &Cx, out: Outcome) -> Outcome {
        match self.made {
            0 => out,
            _ => out.wake_me(FETCH, cx.now),
        }
    }

    /// Every workflow that waits for this.
    pub async fn starts(&mut self, cx: &Cx, mut out: Outcome, what: &Happened) -> Result<Outcome> {
        self.all_at(what.source).await?;
        let sort = match (what.event, &what.pull) {
            ("pull_request" | "pull_request_target", Some(pull)) => Sort::Pull {
                action: what.action.unwrap_or("opened"),
                into: pull.text("into"),
            },
            _ => match what.full.strip_prefix(TAGS) {
                Some(tag) => Sort::Tag(tag),
                None => Sort::Branch(what.full.strip_prefix(HEADS).unwrap_or(&what.full)),
            },
        };
        let paths = match what.change {
            None => None,
            Some((from, to)) => {
                let repo = self.repo.clone();
                wait(move || match repo.changes(from, to, 0, FILES) {
                    // With more than that, nobody knows, and it counts as touched.
                    Ok(changes) if changes.total > FILES => Ok(None),
                    Ok(changes) => Ok(Some(
                        changes
                            .files
                            .into_iter()
                            .flat_map(|file| {
                                let was = file.was.map(|was| was.to_string());
                                was.into_iter().chain([file.path.to_string()])
                            })
                            .collect::<Vec<_>>(),
                    )),
                    Err(git::Error::TooBig { .. }) => Ok(None),
                    Err(e) => Err(e),
                })
                .await?
            }
        };
        let all = self.read.get(&what.source).cloned().unwrap_or_default();
        for (path, read) in all {
            match read {
                Ok(it) => {
                    let target = what.event == "pull_request_target";
                    let fits = |on: &On| {
                        let right =
                            !matches!(on, On::Pull { target: wants, .. } if *wants != target);
                        right && on.starts(&sort, || paths.clone())
                    };
                    if it.on.iter().any(fits) {
                        out = self.makes(cx, out, &path, &it, what, Value::Null).await?;
                    }
                }
                // One that nobody can read is only worth saying when it changed.
                Err(broken)
                    if what.event == "push"
                        && paths.as_ref().is_some_and(|all| all.contains(&path)) =>
                {
                    let mut it = Workflow::default();
                    it.notes.push(nbk_workflow::Note {
                        line: broken.line,
                        job: None,
                        stops: true,
                        text: broken.why,
                    });
                    out = self.makes(cx, out, &path, &it, what, Value::Null).await?;
                }
                Err(_) => {}
            }
        }
        Ok(out)
    }

    async fn nth(&mut self, cx: &Cx, path: &str) -> Result<i64> {
        if !self.nth.contains_key(path) {
            let last = Query::of(RUN, 1)
                .only("path", Is::Equal, path)
                .down("number");
            let last = cx.records(&last).await?;
            self.nth.insert(
                path.into(),
                last.first().and_then(|run| run.number("nth")).unwrap_or(0),
            );
        }
        let nth = self.nth.entry(path.into()).or_default();
        *nth += 1;
        Ok(*nth)
    }

    /// One run, with a job for each that the file has.
    pub async fn makes(
        &mut self,
        cx: &Cx,
        mut out: Outcome,
        path: &str,
        it: &Workflow,
        what: &Happened,
        inputs: Value,
    ) -> Result<Outcome> {
        self.last += 1;
        self.made += 1;
        let nth = self.nth(cx, path).await?;
        let file = path.rsplit('/').next().unwrap_or(path);
        let name = it.name.clone().unwrap_or_else(|| file.to_owned());
        let me = cx.caller.user.clone().unwrap_or_default();
        let mut run = Record::new(RUN, cx.new_id())
            .with("number", self.last)
            .with("nth", nth)
            .with("path", path)
            .with("name", name.as_str())
            .with("event", what.event)
            .with("ref", what.full.as_str())
            .with("branch", what.branch.as_str())
            .with("commit", what.commit.to_string())
            .with("source", what.source.to_string())
            .with("state", WAITING)
            .with("who", me)
            .with(MARK, cx.caller.mark.as_str())
            .with("at", cx.now)
            .with("attempt", 1)
            .with("inputs", inputs)
            .with("event_data", what.data.clone());
        if let Some(action) = what.action {
            run = run.with("action", action);
        }
        if let Some(pull) = &what.pull {
            run = run.with("pull", pull.id.as_str());
            let (repo, into, path, head) = (
                self.repo.clone(),
                pull.text("into").to_owned(),
                path.to_owned(),
                what.commit,
            );
            let changed = wait(move || {
                let Some(into) = repo.branch(&into)? else {
                    return Ok(false);
                };
                let split = repo.split(into, head)?.unwrap_or(into);
                Ok(plan::file(&repo, split, &path)? != plan::file(&repo, head, &path)?)
            });
            run = run.with("changed", what.event == "pull_request" && changed.await?);
        }
        let scope = Here {
            contexts: BTreeMap::from([
                ("github".to_owned(), github(cx, self.settings, &run)),
                ("vars".to_owned(), self.vars.clone()),
                ("inputs".to_owned(), run.fields["inputs"].clone()),
            ]),
            foreign: BTreeSet::new(),
            so_far: None,
        };
        let usual = match (what.event, &what.pull) {
            (_, Some(pull)) => pull.text("title").to_owned(),
            ("push", _) => {
                let message = what.data["head_commit"]["message"]
                    .as_str()
                    .unwrap_or_default();
                message.lines().next().unwrap_or_default().to_owned()
            }
            _ => name.clone(),
        };
        let title = it
            .run_name
            .as_ref()
            .and_then(|title| fill::text(title, &scope).ok());
        let title = title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or(usual);
        let title: String = title
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        run = run.with(
            "title",
            if title.is_empty() {
                name.clone()
            } else {
                title
            },
        );
        run = run.with("notes", serde_json::to_value(&it.notes).unwrap_or_default());
        if let Some(line) = &it.concurrency {
            match fill::text(&line.group, &scope) {
                Ok(group) => run = run.with("group", group),
                Err(why) => run = ends_at_once(cx, run, &format!("concurrency: {why}")),
            }
        }
        if let Some(note) = it.notes.iter().find(|note| note.stops) {
            run = ends_at_once(cx, run, &format!("line {}: {}", note.line, note.text));
        } else {
            for (place, job) in it.jobs.iter().enumerate() {
                out = out.put(new_job(cx, &run, "", job, place));
            }
        }
        if run.text("state") == FAILED {
            out = out.say("run_failed", &run).tell(
                To::User(run.text("who").into()),
                "run_failed",
                &run,
            );
        }
        Ok(out.put(run))
    }
}

fn ends_at_once(cx: &Cx, run: Record, why: &str) -> Record {
    run.with("state", FAILED)
        .with("why", why)
        .with("ended", cx.now)
}

/// A job that has not begun, and that nobody knows the combinations of yet.
pub fn new_job(
    cx: &Cx,
    run: &Record,
    part_of: &str,
    job: &nbk_workflow::read::Job,
    place: usize,
) -> Record {
    let below = |id: &str| {
        if part_of.is_empty() {
            id.to_owned()
        } else {
            format!("{part_of}/{id}")
        }
    };
    let needs: Vec<_> = job.needs.iter().map(|need| below(need)).collect();
    Record::new(JOB, cx.new_id())
        .with("run", run.id.as_str())
        .with("key", below(&job.id))
        .with(
            "name",
            job.name
                .clone()
                .filter(|name| !name.contains("${{"))
                .unwrap_or(job.id.clone()),
        )
        .with("place", place as i64)
        .with("part_of", part_of)
        .with("needs", needs)
        .with("state", WAITING)
}

/// What expressions find below `github`.
pub fn github(cx: &Cx, settings: &Settings, run: &Record) -> Value {
    let (full, event) = (run.text("ref"), run.text("event"));
    let (sort, short) = match (full.strip_prefix(HEADS), full.strip_prefix(TAGS)) {
        (Some(branch), _) => ("branch", branch),
        (_, Some(tag)) => ("tag", tag),
        _ => ("branch", full.strip_prefix("refs/").unwrap_or(full)),
    };
    let short = short.strip_prefix("pull/").unwrap_or(short);
    let data = run.fields.get("event_data").cloned().unwrap_or_default();
    let pull = &data["pull_request"];
    let (owner, _) = settings.called.split_once('/').unwrap_or(("", ""));
    let who = login(&cx.caller.name);
    json!({
        "repository": settings.called, "repository_owner": owner, "repository_id": cx.node.id,
        "repository_owner_id": owner, "actor": who, "actor_id": cx.caller.user, "triggering_actor": who,
        "sha": run.text("commit"), "ref": full, "ref_name": short, "ref_type": sort, "ref_protected": false,
        "head_ref": pull["head"]["ref"].as_str().unwrap_or(""), "base_ref": pull["base"]["ref"].as_str().unwrap_or(""),
        "event_name": event, "event": data, "workflow": run.text("name"),
        "workflow_ref": format!("{}/{}@{full}", settings.called, run.text("path")), "workflow_sha": run.text("source"),
        "run_id": run.number("number").unwrap_or(0).to_string(), "run_number": run.number("nth").unwrap_or(0).to_string(),
        "run_attempt": run.number("attempt").unwrap_or(1).to_string(), "retention_days": "90",
        // The same workflow sees another address on the computer: the one that works there.
        "server_url": "", "api_url": "", "graphql_url": "", "secret_source": "Actions",
    })
}

/// Writes down when the workflows of the main branch run by the clock, for whoever
/// pushed those times last.
pub async fn times(cx: &Cx, repo: &Repo, at: Id, mut out: Outcome) -> Result<Outcome> {
    let used = repo.clone();
    let files = wait(move || plan::files(&used, at)).await?;
    let known = cx.all(Query::of(TIMES, 0)).await?;
    let mut wanted = BTreeMap::new();
    for (path, text) in files {
        let Ok(read) = workflow(&text) else { continue };
        let all = read.on.iter().filter_map(|on| match on {
            On::Times(times) => Some(times.iter().map(|(text, _)| text.clone())),
            _ => None,
        });
        let all: Vec<String> = all.flatten().collect();
        if !all.is_empty() && !read.notes.iter().any(|note| note.stops) {
            wanted.insert(path, (all, crate::driver::reviewing::id_of(&[&text])));
        }
    }
    for old in &known {
        if !wanted.contains_key(old.text("path")) {
            out = out.remove(old);
        }
    }
    let me = cx.caller.user.clone().unwrap_or_default();
    for (path, (times, file)) in wanted {
        let old = known.iter().find(|old| old.text("path") == path);
        // Whoever writes what it does is who it runs for, also at the same times.
        if old.is_some_and(|old| old.text("file") == file) {
            continue;
        }
        let id = crate::driver::reviewing::id_of(&["times", &path]);
        let new = Record::new(TIMES, id)
            .with("path", path)
            .with("times", times)
            .with("file", file)
            .with("who", me.as_str())
            .with(MARK, cx.caller.mark.as_str());
        let new = next_time(cx, new);
        if let Some(next) = new.number("next") {
            out = out.wake_me(CLOCK, next);
        }
        out = out.put(new);
    }
    Ok(out)
}

fn next_time(cx: &Cx, it: Record) -> Record {
    let times = it
        .texts("times")
        .into_iter()
        .filter_map(|text| Cron::read(text).ok());
    let next = times
        .filter_map(|cron| cron.next(cx.now.div_euclid(1000)))
        .min();
    match next {
        Some(next) => it.with("next", next * 1000),
        None => it.with("next", Value::Null),
    }
}

/// Starts what runs by the clock, for whoever is asking.
pub async fn clock(cx: &Cx) -> Result<Outcome> {
    let settings = Settings::of(cx).await?;
    if cx.caller.user.is_none() || !settings.on || cx.caller.level < Level::Write {
        return Ok(Outcome::default());
    }
    let (repo, main, at) = plan::at(cx, "").await?;
    let mut maker = Maker::new(cx, &repo, &settings).await?;
    maker.all_at(at).await?;
    let (mut out, mut soonest) = (Outcome::default(), None::<Time>);
    for one in cx.all(Query::of(TIMES, 0)).await? {
        if !cx.caller.asked_for(&one, "who") {
            continue;
        }
        let due = one.number("next").is_some_and(|next| next <= cx.now);
        let mut now = one.clone();
        if due {
            let all = maker.read.get(&at).cloned().unwrap_or_default();
            if let Some((path, Ok(it))) = all.into_iter().find(|(path, _)| path == one.text("path"))
            {
                let what = Happened {
                    event: "schedule",
                    action: None,
                    full: format!("{HEADS}{main}"),
                    branch: main.clone(),
                    commit: at,
                    source: at,
                    change: None,
                    pull: None,
                    data: json!({ "schedule": one.texts("times").first(), "repository": about(&settings.called, &main) }),
                };
                out = maker.makes(cx, out, &path, &it, &what, Value::Null).await?;
            }
            now = next_time(cx, now);
            out = out.put(now.clone());
        }
        soonest = [soonest, now.number("next")].into_iter().flatten().min();
    }
    if let Some(next) = soonest {
        out = out.wake_me(CLOCK, next);
    }
    Ok(maker.goes_on(cx, out))
}

/// Somebody takes over what runs by the clock.
pub fn take_over(cx: &Cx, it: &Record) -> Outcome {
    let it = next_time(
        cx,
        it.clone()
            .with("who", cx.caller.user.clone().unwrap_or_default())
            .with(MARK, cx.caller.mark.as_str()),
    );
    let out = Outcome::default().say("times_kept", &it);
    let out = match it.number("next") {
        Some(next) => out.wake_me(CLOCK, next),
        None => out,
    };
    out.put(it)
}

/// Runs of workflows that wait for this one to be over.
pub async fn after_run(
    cx: &Cx,
    maker: &mut Maker<'_>,
    run: &Record,
    mut out: Outcome,
) -> Result<Outcome> {
    // Not one after the other for ever.
    if run.text("event") == "workflow_run" {
        return Ok(out);
    }
    let (_, main, at) = plan::at(cx, "").await?;
    let settings = maker.settings;
    maker.all_at(at).await?;
    let conclusion = match run.text("state") {
        PASSED => "success",
        FAILED => "failure",
        STOPPED => "cancelled",
        _ => "skipped",
    };
    for (path, read) in maker.read.get(&at).cloned().unwrap_or_default() {
        let Ok(it) = read else { continue };
        let waits = it.on.iter().any(|on| {
            matches!(on, On::After { workflows, types, branches }
                if workflows.iter().any(|name| name == run.text("name"))
                    && types.iter().any(|one| one == "completed") && branches.takes(run.text("branch")))
        });
        if waits {
            // It runs what is on the main branch, whatever the first one was about.
            let what = Happened {
                event: "workflow_run",
                action: Some("completed"),
                full: format!("{HEADS}{main}"),
                branch: main.clone(),
                commit: at,
                source: at,
                change: None,
                pull: None,
                data: json!({
                    "action": "completed", "repository": about(&settings.called, &main),
                    "workflow_run": {
                        "id": run.number("number"), "name": run.text("name"), "conclusion": conclusion, "status": "completed",
                        "event": run.text("event"), "head_branch": run.text("branch"), "head_sha": run.text("commit"),
                        "run_number": run.number("nth"), "run_attempt": run.number("attempt"), "path": run.text("path"),
                    },
                }),
            };
            out = maker.makes(cx, out, &path, &it, &what, Value::Null).await?;
        }
    }
    Ok(out)
}
