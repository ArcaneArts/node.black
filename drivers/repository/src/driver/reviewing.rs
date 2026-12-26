//! What people do with pull requests.

use super::access::{Gate, Rules};
use super::kind::{CHECK, PULL, REVIEW, VIEWED, WAYS};
use super::pulls::{commit, reason};
use super::runs;
use super::tips::{self, HEADS};
use super::{actions, open, person, wait};
use crate::git::{
    self, Check, Content, How, Id, Log, Merge, Merged, NewCommit, Person, RefChange, Repo,
    RepoPath, Solved, Take,
};
use nbk_driver::*;
use std::collections::BTreeMap;

fn text(input: &Fields, field: &str) -> String {
    let text = input.get(field).and_then(Value::as_str);
    text.unwrap_or_default().to_owned()
}

/// An ID that is the same whenever these are the same.
pub fn id_of(parts: &[&str]) -> String {
    let kind = gix_hash::Kind::Sha1;
    let all = parts.join("\0");
    let hash = gix_object::compute_hash(kind, gix_object::Kind::Blob, all.as_bytes());
    hash.map(|hash| hash.to_string()).unwrap_or_default()
}

fn how(input: &Fields, gate: &Gate) -> How {
    let usual = gate.ways.first().map_or("merge", String::as_str);
    match input.get("how").and_then(Value::as_str).unwrap_or(usual) {
        "squash" => How::Squash,
        "rebase" => How::Rebase,
        _ => How::Merge,
    }
}

fn way(how: How) -> &'static str {
    match how {
        How::Merge => WAYS[0],
        How::Squash => WAYS[1],
        How::Rebase => WAYS[2],
    }
}

/// The users that a text mentions with a ref to them, such as `node:k29x`.
async fn mentioned(cx: &Cx, text: &str) -> Result<Vec<String>> {
    let mut users = Vec::new();
    for rest in text.split("node:").skip(1) {
        let in_id = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
        let end = rest.find(|c| !in_id(c)).unwrap_or(rest.len());
        let id = rest[..end].trim_end_matches(['-', '_']);
        // With something after it, it points at a thing in there.
        let inside = rest[end..].starts_with(['/', '#']);
        if !id.is_empty()
            && !inside
            && !users.iter().any(|user| user == id)
            && cx.person(id).await?.is_some()
        {
            users.push(id.to_owned());
        }
    }
    Ok(users)
}

/// Tells everyone who is mentioned in `text` and was not in `before`.
async fn tell(
    cx: &Cx,
    mut out: Outcome,
    pull: &Record,
    text: &str,
    before: &str,
) -> Result<Outcome> {
    let known = mentioned(cx, before).await?;
    for user in mentioned(cx, text).await? {
        if !known.contains(&user) {
            let short: String = text.chars().take(200).collect();
            let said = said_by(cx, pull).with("text", short);
            out = out.tell(To::User(user), "mentioned", &said);
        }
    }
    Ok(out)
}

/// A pull request with who is acting on it, for a notice.
fn said_by(cx: &Cx, pull: &Record) -> Record {
    pull.clone()
        .with("who", cx.caller.user.clone().unwrap_or_default())
}

pub async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let input = &call.input;
    let pull = || {
        call.on
            .as_ref()
            .ok_or_else(|| Error::bad_input("on", "is required"))
    };
    match call.action.as_str() {
        "open_pull" => open_pull(cx, input).await,
        "change_pull" => change_pull(cx, pull()?, input).await,
        "close_pull" => close(cx, pull()?).await,
        "reopen_pull" => reopen(cx, pull()?).await,
        "review" => review(cx, pull()?, input).await,
        "view_file" => Ok(view_file(pull()?, input)),
        "merge_pull" => merge(cx, pull()?, input).await,
        "catch_up_pull" => catch_up(cx, pull()?, input).await,
        "apply_suggestions" => apply(cx, pull()?, input).await,
        "report_check" => report(cx, input).await,
        "pull_state" => state(cx, pull()?, input).await,
        "conflicts" => conflicts(cx, pull()?, input).await,
        "follow_lines" => follow_lines(cx, pull()?, input).await,
        other => Err(Error::unsupported(format!("action {other}"))),
    }
}

fn is_open(pull: &Record) -> Result<()> {
    match pull.text("state") {
        "open" => Ok(()),
        state => Err(Error::bad_input("pull", format!("is {state} already"))),
    }
}

async fn open_pull(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let (repo, from, into) = (open(cx).await?, text(input, "from"), text(input, "into"));
    let me = cx.caller.user.clone();
    let me = me.ok_or_else(|| Error::bad_input("author", "somebody has to open it"))?;
    let branch = from.clone();
    let (into, head) = wait(move || {
        let into = if into.is_empty() {
            repo.default_branch()?
        } else {
            into
        };
        let bad = |what: &str, why: &str| git::Error::BadInput {
            what: what.into(),
            why: why.into(),
        };
        let head = repo
            .branch(&branch)?
            .ok_or_else(|| bad("from", "is not a branch"))?;
        let target = repo
            .branch(&into)?
            .ok_or_else(|| bad("into", "is not a branch"))?;
        if repo.distance(target, head)?.0 == 0 {
            return Err(bad(
                "from",
                "has nothing in it that the other branch does not have",
            ));
        }
        Ok((into, head))
    })
    .await?;
    let same = Query::of(PULL, 1)
        .only("state", Is::Equal, "open")
        .only("from", Is::Equal, from.as_str())
        .only("into", Is::Equal, into.as_str());
    if let Some(same) = cx.records(&same).await?.first() {
        let number = same.number("number").unwrap_or_default();
        return Err(Error::bad_input(
            "from",
            format!("is in pull request {number} already"),
        ));
    }
    let last = Query::of(PULL, 1).down("number");
    let last = cx
        .records(&last)
        .await?
        .first()
        .and_then(|r| r.number("number"));
    let mut pull = Record {
        fields: input.clone(),
        ..Record::new(PULL, cx.new_id())
    };
    pull = pull
        .with("number", last.unwrap_or(0) + 1)
        .with("author", me)
        .with(MARK, cx.caller.mark.as_str())
        .with("into", into)
        .with("head", head.to_string())
        .with("state", "open")
        .with("opened", cx.now)
        .with("changed", cx.now);
    let out = Outcome::default()
        .reply(json!({ "id": pull.id, "number": pull.number("number") }))
        .say("opened", &pull);
    let out = ask(cx, out, &pull, &[]);
    let out = tell(cx, out, &pull, pull.text("text"), "").await?;
    Ok(out.put(pull))
}

/// Asks everyone for a review who was not asked before.
fn ask(cx: &Cx, mut out: Outcome, pull: &Record, before: &[&str]) -> Outcome {
    if pull.yes("draft") {
        return out;
    }
    for user in pull.texts("reviewers") {
        if !before.contains(&user) {
            out = out.tell(To::User(user.to_owned()), "asked", &said_by(cx, pull));
        }
    }
    out
}

async fn change_pull(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    is_open(pull)?;
    let mut after = pull.clone().with("changed", cx.now);
    after.fields.extend(input.clone());
    let into = text(input, "into");
    if !into.is_empty() {
        let (repo, name) = (open(cx).await?, into.clone());
        if wait(move || repo.branch(&name)).await?.is_none() || into == pull.text("from") {
            return Err(Error::bad_input("into", "is not another branch"));
        }
    }
    // Ready now, so those who were not told before are.
    let ready = pull.yes("draft") && !after.yes("draft");
    let asked = if ready {
        Vec::new()
    } else {
        pull.texts("reviewers")
    };
    let out = ask(
        cx,
        Outcome::default().say("changed_pull", &after),
        &after,
        &asked,
    );
    let out = tell(cx, out, &after, after.text("text"), pull.text("text")).await?;
    Ok(out.put(after))
}

async fn close(cx: &Cx, pull: &Record) -> Result<Outcome> {
    is_open(pull)?;
    let (repo, into, head) = (
        open(cx).await?,
        pull.text("into").to_owned(),
        commit(pull, "head"),
    );
    let base = wait(move || match (repo.branch(&into)?, head) {
        (Some(into), Some(head)) => repo.split(into, head),
        _ => Ok(None),
    })
    .await?;
    let mut after = pull.clone().with("state", "closed");
    after = after.with("ended", cx.now).with("changed", cx.now);
    after = after.with("by", cx.caller.user.clone().unwrap_or_default());
    if let Some(base) = base {
        after = after.with("base", base.to_string());
    }
    let author = To::User(pull.text("author").to_owned());
    Ok(Outcome::default()
        .say("closed", &after)
        .tell(author, "closed", &after)
        .put(after))
}

async fn reopen(cx: &Cx, pull: &Record) -> Result<Outcome> {
    if pull.text("state") != "closed" {
        let why = format!("is {}, not closed", pull.text("state"));
        return Err(Error::bad_input("pull", why));
    }
    let (repo, from) = (open(cx).await?, pull.text("from").to_owned());
    let head = wait(move || repo.branch(&from)).await?;
    let head =
        head.ok_or_else(|| Error::bad_input("from", "is gone. Make the branch again first"))?;
    let mut after = pull.clone().with("state", "open");
    after = after.with("changed", cx.now).with("head", head.to_string());
    for field in ["ended", "by", "base"] {
        after.fields.remove(field);
    }
    Ok(Outcome::default().say("reopened", &after).put(after))
}

async fn review(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    let me = cx.caller.user.clone();
    let me = me.ok_or_else(|| Error::bad_input("who", "somebody has to say it"))?;
    let (says, text_said) = (text(input, "says"), text(input, "text"));
    if says == "comment" && text_said.trim().is_empty() {
        return Err(Error::bad_input("text", "is empty"));
    }
    if says != "comment" {
        is_open(pull)?;
    }
    // The commit they looked at, not the one that arrived meanwhile.
    let seen = text(input, "seen");
    let seen = if seen.is_empty() {
        pull.text("head").to_owned()
    } else {
        seen
    };
    let mut review = Record::new(REVIEW, cx.new_id())
        .with("pull", pull.id.as_str())
        .with("who", me)
        .with("says", says.as_str())
        .with("commit", seen)
        .with("into", pull.text("into"))
        .with("at", cx.now)
        .with("counts", cx.caller.level >= Level::Write);
    if !text_said.is_empty() {
        review = review.with("text", text_said.as_str());
    }
    let line = match says.as_str() {
        "approved" => "approved",
        "changes" => "wants_changes",
        _ => "reviewed",
    };
    let author = To::User(pull.text("author").to_owned());
    let out = Outcome::default()
        .reply(json!({ "id": review.id }))
        .say(line, pull);
    // Being mentioned says more, so it comes first.
    let out = tell(cx, out, pull, &text_said, "").await?;
    Ok(out.tell(author, line, &said_by(cx, pull)).put(review))
}

fn view_file(pull: &Record, input: &Fields) -> Outcome {
    let path = text(input, "path");
    let viewed = Record::new(VIEWED, id_of(&[&pull.id, &path]))
        .with("pull", pull.id.as_str())
        .with("path", path)
        .with("contents", text(input, "contents"));
    if input.get("on").and_then(Value::as_bool) == Some(true) {
        Outcome::default().put(viewed)
    } else {
        Outcome::default().remove(&viewed)
    }
}

/// What a program outside found out about a commit. The same check reported
/// again replaces what it said before.
async fn report(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let (repo, commit, name) = (open(cx).await?, text(input, "commit"), text(input, "name"));
    let id = wait(move || repo.find(&commit)).await?;
    // Nobody can say something else about a job that ran here.
    let same = Query::of(CHECK, 0)
        .only("commit", Is::Equal, id.to_string())
        .only("name", Is::Equal, name.as_str());
    let waits = runs::waiting(cx, &id.to_string()).await?;
    if waits.iter().any(|job| runs::is_for(job, &name))
        || cx
            .all(same)
            .await?
            .iter()
            .any(|known| !known.text("run").is_empty())
    {
        return Err(Error::bad_input(
            "name",
            "is a job of a workflow that runs here, and says so itself",
        ));
    }
    let mut check = Record {
        fields: input.clone(),
        ..Record::new(CHECK, id_of(&[&id.to_string(), &name]))
    };
    check = check.with("commit", id.to_string()).with("at", cx.now);
    if let Some(me) = &cx.caller.user {
        check = check.with("by", me.as_str());
    }
    let mut out = Outcome::default().say("checked", &check.clone().with("short", id.short()));
    if check.text("state") == "failed" {
        let about = Query::of(PULL, 50).only("state", Is::Equal, "open").only(
            "head",
            Is::Equal,
            id.to_string(),
        );
        for pull in cx.records(&about).await? {
            let author = To::User(pull.text("author").to_owned());
            out = out.tell(author, "failed", &pull.with("name", name.as_str()));
        }
    }
    Ok(out.put(check))
}

/// Who approves and who wants changes, by what each of them said last.
async fn verdicts(cx: &Cx, pull: &Record, gate: &Gate) -> Result<(Vec<String>, Vec<String>)> {
    let reviews = Query::of(REVIEW, 0).only("pull", Is::Equal, pull.id.as_str());
    let mut reviews = cx.all(reviews).await?;
    reviews.sort_by_key(|r| (r.number("at"), r.id.clone()));
    let mut last = BTreeMap::new();
    for review in reviews
        .iter()
        .filter(|r| r.yes("counts") && r.text("says") != "comment")
    {
        last.insert(review.text("who").to_owned(), review);
    }
    let (mut approve, mut object) = (Vec::new(), Vec::new());
    for (who, review) in last {
        match review.text("says") {
            "approved" if gate.fresh && review.text("commit") != pull.text("head") => {}
            "approved" if review.text("into") != pull.text("into") => {}
            "approved" => approve.push(who),
            _ => object.push(who),
        }
    }
    Ok((approve, object))
}

/// What still stands in the way of a pull request, apart from conflicts.
async fn missing(cx: &Cx, pull: &Record, gate: &Gate, how: How) -> Result<Vec<Value>> {
    let mut missing = Vec::new();
    if pull.yes("draft") {
        missing.push(json!({ "what": "draft", "why": "it is a draft" }));
    }
    if !gate.ways.is_empty() && !gate.ways.iter().any(|w| w == way(how)) {
        let ways = gate.ways.join(" or ");
        missing.push(json!({ "what": "how", "why": format!("this branch only takes {ways}") }));
    }
    if gate.approvals > 0 {
        let (approve, object) = verdicts(cx, pull, gate).await?;
        let have = i64::try_from(approve.len()).unwrap_or(i64::MAX);
        if have < gate.approvals {
            let why = format!("{have} of {} approvals", gate.approvals);
            missing.push(json!({ "what": "approvals", "why": why }));
        }
        if !object.is_empty() {
            let why = "somebody wants changes";
            missing.push(json!({ "what": "changes", "why": why, "who": object }));
        }
    }
    if !gate.checks.is_empty() {
        let checks = Query::of(CHECK, 0).only("commit", Is::Equal, pull.text("head"));
        let checks = cx.all(checks).await?;
        // A job that has not begun has no check yet. What somebody reported under its name
        // before that does not stand for it.
        let waits = runs::waiting(cx, pull.text("head")).await?;
        for name in &gate.checks {
            // The same check can come from a push and from the pull request. All of them
            // have to pass, or the one that fails could hide behind the other.
            let states = checks
                .iter()
                .filter(|c| c.text("name") == name)
                .map(|c| c.text("state"));
            let mut states: Vec<&str> = states.collect();
            if waits.iter().any(|job| runs::is_for(job, name)) {
                states.push("waiting");
            }
            let open = states
                .iter()
                .find(|state| !matches!(**state, "passed" | "skipped"));
            if states.is_empty() || open.is_some() {
                let state = open.unwrap_or(&"not reported");
                let why = format!("{name} is {state}");
                missing.push(json!({ "what": "check", "why": why }));
            }
        }
    }
    Ok(missing)
}

/// The commits a merge is about: the branch it goes into, and what comes in.
fn sides(repo: &Repo, pull: &Record) -> git::Result<(Id, Id)> {
    let gone = |what: &str| git::Error::NotFound { what: what.into() };
    let into = repo
        .branch(pull.text("into"))?
        .ok_or_else(|| gone(pull.text("into")))?;
    let head = commit(pull, "head").ok_or_else(|| gone(pull.text("from")))?;
    Ok((into, head))
}

async fn state(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    let gate = Rules::of(cx).await?.gate(pull.text("into"));
    let how = how(input, &gate);
    let over = pull.text("state") != "open";
    let missing = if over {
        vec![]
    } else {
        missing(cx, pull, &gate, how).await?
    };
    let (approve, object) = verdicts(cx, pull, &gate).await?;
    let (repo, pull) = (open(cx).await?, pull.clone());
    let mut reply = wait(move || {
        if over {
            return Ok(json!({ "base": pull.text("base"), "head": pull.text("head") }));
        }
        let (into, head) = sides(&repo, &pull)?;
        let (ahead, behind) = repo.distance(into, head)?;
        let base = repo.split(into, head)?;
        let (merges, files) = match repo.check_merge_within(into, head, how, &[], 0..0) {
            Ok(Check::Clean) => ("clean", 0),
            Ok(Check::Nothing) => ("nothing", 0),
            Ok(Check::Conflicts(conflicts)) => ("conflicts", conflicts.files.len()),
            Err(git::Error::Unrelated) => ("unrelated", 0),
            Err(e) => return Err(e),
        };
        Ok(json!({
            "base": base, "head": head, "ahead": ahead, "behind": behind,
            "merges": merges, "conflicts": files,
        }))
    })
    .await?;
    reply["how"] = way(how).into();
    reply["ways"] = if gate.ways.is_empty() {
        json!(WAYS)
    } else {
        json!(gate.ways)
    };
    reply["missing"] = missing.into();
    reply["approved"] = json!(approve);
    reply["wants_changes"] = json!(object);
    Ok(Outcome::default().reply(reply))
}

/// Which side to take, named after the branches of the pull request.
fn take(side: &Value) -> Result<Take> {
    match side.as_str() {
        Some("into") => Ok(Take::Ours),
        Some("from") => Ok(Take::Theirs),
        Some("both") => Ok(Take::Both),
        _ => Err(Error::bad_input(
            "solved",
            "takes into, from or both, after the branches of the pull request",
        )),
    }
}

/// `[{"at": commit, "files": […], "rest": "from"}]`, where `at` is only for a
/// rebase. `files` is what `write_files` takes, or `{"path", "take": "into"}`
/// for the side of one branch. `rest` is the same for every file that is not
/// named.
async fn solved(cx: &Cx, input: &Fields) -> Result<Vec<Solved>> {
    let all = input.get("solved").and_then(Value::as_array);
    let mut solved = Vec::new();
    for one in all.into_iter().flatten() {
        let at = one
            .get("at")
            .and_then(Value::as_str)
            .map(str::parse)
            .transpose();
        let (mut files, mut takes) = (Vec::new(), Vec::new());
        for file in one["files"].as_array().into_iter().flatten() {
            match file.get("take") {
                None => files.push(file.clone()),
                Some(side) => {
                    let path = file["path"].as_str().unwrap_or_default().parse();
                    let path =
                        path.map_err(|_| Error::bad_input("solved", "has a path that is none"))?;
                    takes.push((path, take(side)?));
                }
            }
        }
        solved.push(Solved {
            at: at.map_err(|_| Error::bad_input("solved", "has an ID in it that is none"))?,
            edits: actions::edits(cx, "solved", &files.into()).await?,
            takes,
            rest: one.get("rest").map(take).transpose()?,
        });
    }
    Ok(solved)
}

/// How many files with a conflict are cut into parts at once, and at most.
const SOME: usize = 20;
const MOST: usize = 100;

/// A page of what is in conflict. `head` and `into` are the commits it is
/// about, for `seen` and `seen_into` of an answer.
async fn conflicts(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    let how = how(input, &Rules::of(cx).await?.gate(pull.text("into")));
    let number = |field| input.get(field).and_then(Value::as_u64);
    let number = |field| number(field).map(|n| usize::try_from(n).unwrap_or(usize::MAX));
    let (skip, limit) = (number("skip").unwrap_or(0), number("limit").unwrap_or(SOME));
    let end = skip.saturating_add(limit.min(MOST));
    let (solved, repo, pull) = (solved(cx, input).await?, open(cx).await?, pull.clone());
    let (into, head, found) = wait(move || {
        let (into, head) = sides(&repo, &pull)?;
        let found = repo.check_merge_within(into, head, how, &solved, skip..end)?;
        Ok((into, head, found))
    })
    .await?;
    let mut total = 0;
    let found = match found {
        Check::Conflicts(mut conflicts) => {
            total = conflicts.files.len();
            conflicts.files = conflicts
                .files
                .into_iter()
                .skip(skip)
                .take(end - skip)
                .collect();
            Some(conflicts)
        }
        Check::Clean | Check::Nothing => None,
    };
    let found = serde_json::to_value(found).map_err(|e| Error::broken(e.to_string()))?;
    Ok(Outcome::default().reply(json!({
        "conflicts": found, "total": total, "more": total > end, "head": head, "into": into,
    })))
}

/// Stops if the pull request is not what the caller was looking at.
fn unchanged(pull: &Record, input: &Fields) -> Result<()> {
    let seen = text(input, "seen");
    if seen.is_empty() || seen == pull.text("head") {
        return Ok(());
    }
    let what = pull.text("from").to_owned();
    Err(Error::Conflict { what })
}

async fn merge(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    is_open(pull)?;
    unchanged(pull, input)?;
    let gate = Rules::of(cx).await?.gate(pull.text("into"));
    let how = how(input, &gate);
    let missing = missing(cx, pull, &gate, how).await?;
    if !missing.is_empty() {
        let why: Vec<_> = missing.iter().filter_map(|m| m["why"].as_str()).collect();
        return Err(Error::bad_input("pull", why.join(", ")));
    }
    let by = person(cx);
    let writer = cx.person(pull.text("author")).await?;
    let writer = writer.map_or_else(
        || by.clone(),
        |p| Person {
            name: p.name,
            email: p.email,
            ..by.clone()
        },
    );
    let author = if how == How::Squash {
        writer
    } else {
        by.clone()
    };
    let (number, title) = (
        pull.number("number").unwrap_or_default(),
        pull.text("title"),
    );
    let usual = match how {
        How::Squash => format!("{title} (#{number})\n\n{}", pull.text("text")),
        _ => format!("Merge pull request #{number}: {title}"),
    };
    let message = Some(text(input, "message")).filter(|m| !m.trim().is_empty());
    let (message, solved) = (message.unwrap_or(usual), solved(cx, input).await?);
    // What somebody writes here is in no commit that anybody looked at.
    if !solved.is_empty() && (gate.fresh || !gate.checks.is_empty()) {
        let why = "would put something in that nobody approved or checked. Bring the branch of \
                   the pull request up to date, and choose there";
        return Err(Error::bad_input("solved", why));
    }
    let (repo, used, pull_now) = (open(cx).await?, open(cx).await?, pull.clone());
    let asked = input.clone();
    let merged = wait(move || {
        let (into, head) = sides(&used, &pull_now)?;
        still(&asked, &pull_now, into)?;
        let message = match how {
            How::Squash => with_everyone(&used, message, into, head, &author)?,
            _ => message,
        };
        used.merge(&Merge {
            into: pull_now.text("into"),
            seen: into,
            from: head,
            how,
            author: &author,
            by: &by,
            message: &message,
            solved: &solved,
            turned: false,
            why: &reason(&pull_now.id, way(how)),
        })
    })
    .await?;
    let commit = match merged {
        Merged::Done(commit) => commit,
        Merged::Nothing => return Err(Error::bad_input("pull", "everything is in already")),
        Merged::Conflicts(found) => {
            let what = format!("{} files, and somebody has to choose", found.files.len());
            return Err(Error::Conflict { what });
        }
    };
    let into = format!("{HEADS}{}", pull.text("into"));
    let out = said_now(tips::after(cx, repo, &[into]).await?);
    Ok(out.reply(json!({ "commit": commit })))
}

/// Everyone whose commits are in a squash, named the way Git hosts understand.
fn with_everyone(
    repo: &Repo,
    message: String,
    into: Id,
    head: Id,
    author: &Person,
) -> git::Result<String> {
    let commits = repo.log(&Log {
        from: vec![head],
        without: vec![into],
        limit: 250,
        after: None,
    })?;
    let mut lines = BTreeMap::new();
    for row in commits.rows {
        let who = row.commit.author;
        let line = format!("Co-authored-by: {} <{}>", who.name, who.email);
        if who.email != author.email && !message.contains(&line) {
            lines.insert(who.email, line);
        }
    }
    let lines: Vec<_> = lines.into_values().collect();
    if lines.is_empty() {
        return Ok(message);
    }
    Ok(format!("{}\n\n{}", message.trim_end(), lines.join("\n")))
}

/// Only `settle` may say who did something. In an action it is the caller.
fn said_now(mut out: Outcome) -> Outcome {
    out.activity.iter_mut().for_each(|line| line.by = None);
    out
}

/// Stops if either branch has other commits than the ones the answers are about.
fn still(input: &Fields, pull: &Record, into: Id) -> git::Result<()> {
    let seen = text(input, "seen_into");
    if seen.is_empty() || seen == into.to_string() {
        return Ok(());
    }
    let name = pull.text("into").to_owned();
    Err(git::Error::Changed {
        name,
        now: Some(into),
    })
}

/// Brings what happened on the other branch into this one.
async fn catch_up(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    is_open(pull)?;
    unchanged(pull, input)?;
    let (rules, by) = (Rules::of(cx).await?, person(cx));
    let (from, into) = (pull.text("from").to_owned(), pull.text("into").to_owned());
    let message = Some(text(input, "message")).filter(|m| !m.trim().is_empty());
    let message = message.unwrap_or_else(|| format!("Merge {into} into {from}"));
    let (solved, repo, used) = (solved(cx, input).await?, open(cx).await?, open(cx).await?);
    let (pull_now, name) = (pull.clone(), format!("{HEADS}{from}"));
    let asked = input.clone();
    let merged = wait(move || {
        let (target, head) = sides(&used, &pull_now)?;
        still(&asked, &pull_now, target)?;
        rules.check(&used, &[RefChange::branch(&from, Some(head), Some(head))])?;
        used.merge(&Merge {
            into: &from,
            seen: head,
            from: target,
            how: How::Merge,
            author: &by,
            by: &by,
            message: &message,
            solved: &solved,
            // What `conflicts` showed is about bringing this in there.
            turned: true,
            why: "catch up",
        })
    })
    .await?;
    match merged {
        Merged::Done(commit) => {
            let out = said_now(tips::after(cx, repo, &[name]).await?);
            Ok(out
                .say("caught_up", pull)
                .reply(json!({ "commit": commit })))
        }
        Merged::Nothing => Err(Error::bad_input("pull", "is up to date")),
        Merged::Conflicts(found) => {
            let what = format!("{} files, and somebody has to choose", found.files.len());
            Err(Error::Conflict { what })
        }
    }
}

/// A few lines of a file at some commit.
#[derive(Clone)]
struct Lines {
    path: RepoPath,
    commit: Id,
    first: u32,
    count: u32,
}

impl Lines {
    /// From `{"path", "commit", "line", "count"}`.
    fn read(from: &Value) -> Option<Self> {
        let number = |field: &str| from.get(field).and_then(Value::as_u64);
        Some(Self {
            path: from["path"].as_str()?.parse().ok()?,
            commit: from["commit"].as_str()?.parse().ok()?,
            first: u32::try_from(number("line")?)
                .ok()
                .filter(|line| *line > 0)?,
            count: u32::try_from(number("count").unwrap_or(1))
                .ok()?
                .clamp(1, 10_000),
        })
    }

    /// Where they are at another commit, if they are still together and the
    /// same.
    fn at(&self, repo: &Repo, commit: Id) -> git::Result<Option<Self>> {
        let lines: Vec<u32> = (0..self.count)
            .map(|n| self.first.saturating_add(n))
            .collect();
        let found = repo.follow_file(self.commit, commit, &self.path, &lines)?;
        let Some((path, lines)) = found else {
            return Ok(None);
        };
        let Some(Some(first)) = lines.first().copied() else {
            return Ok(None);
        };
        let together = (first..)
            .zip(&lines)
            .all(|(want, line)| *line == Some(want));
        Ok(together.then_some(Self {
            path,
            commit,
            first,
            count: self.count,
        }))
    }
}

/// For comments on lines: where those are now. The old side is the commit where
/// the branch split.
async fn follow_lines(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    let places = input
        .get("places")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let (repo, pull) = (open(cx).await?, pull.clone());
    let found = wait(move || {
        let over = pull.text("state") != "open";
        let (base, head) = if over {
            (commit(&pull, "base"), commit(&pull, "head"))
        } else {
            let (into, head) = sides(&repo, &pull)?;
            (repo.split(into, head)?, Some(head))
        };
        let mut found = Vec::new();
        for place in places.iter().take(1000) {
            let old = place["side"].as_str() == Some("old");
            let now = match (Lines::read(place), if old { base } else { head }) {
                (Some(lines), Some(to)) => lines.at(&repo, to)?,
                _ => None,
            };
            found.push(now.map_or(Value::Null, |now| {
                json!({ "path": now.path, "commit": now.commit, "line": now.first, "count": now.count })
            }));
        }
        Ok(found)
    })
    .await?;
    Ok(Outcome::default().reply(json!({ "places": found })))
}

/// Puts suggested lines in place of the ones they are about. Several at once are
/// one commit. `[{"path", "commit", "line", "count", "text", "by"}]`
async fn apply(cx: &Cx, pull: &Record, input: &Fields) -> Result<Outcome> {
    is_open(pull)?;
    let wrong = || Error::bad_input("suggestions", "are not lines with a text to replace them");
    let all = input.get("suggestions").and_then(Value::as_array);
    let mut suggestions = Vec::new();
    let mut writers = Vec::new();
    for one in all.into_iter().flatten() {
        let lines = Lines::read(one).ok_or_else(wrong)?;
        suggestions.push((lines, one["text"].as_str().ok_or_else(wrong)?.to_owned()));
        if let Some(by) = one["by"]
            .as_str()
            .filter(|by| Some(*by) != cx.caller.user.as_deref())
            && let Some(by) = cx.person(by).await?
        {
            writers.push(format!("Co-authored-by: {} <{}>", by.name, by.email));
        }
    }
    if suggestions.is_empty() {
        return Err(wrong());
    }
    writers.sort();
    writers.dedup();
    let message = Some(text(input, "message")).filter(|m| !m.trim().is_empty());
    let mut message = message.unwrap_or_else(|| "Apply suggestions".into());
    if !writers.is_empty() {
        message = format!("{}\n\n{}", message.trim_end(), writers.join("\n"));
    }
    let (rules, by) = (Rules::of(cx).await?, person(cx));
    let (repo, used, pull_now) = (open(cx).await?, open(cx).await?, pull.clone());
    let id = wait(move || {
        let branch = pull_now.text("from");
        let (_, head) = sides(&used, &pull_now)?;
        rules.check(&used, &[RefChange::branch(branch, Some(head), Some(head))])?;
        let edits = replaced(&used, head, suggestions)?;
        used.commit_files(&NewCommit {
            branch,
            seen: Some(head),
            author: &by,
            committer: &by,
            message: &message,
            edits: &edits,
        })
    })
    .await?;
    let name = format!("{HEADS}{}", pull.text("from"));
    let out = said_now(tips::after(cx, repo, &[name]).await?);
    Ok(out.say("applied", pull).reply(json!({ "commit": id })))
}

/// The files with every suggestion in them.
fn replaced(
    repo: &Repo,
    head: Id,
    suggestions: Vec<(Lines, String)>,
) -> git::Result<Vec<git::Edit>> {
    let mut files: BTreeMap<RepoPath, Vec<(Lines, String)>> = BTreeMap::new();
    for (lines, text) in suggestions {
        let now = lines.at(repo, head)?.ok_or_else(|| git::Error::Changed {
            name: format!("line {} of {}", lines.first, lines.path),
            now: Some(head),
        })?;
        files.entry(now.path.clone()).or_default().push((now, text));
    }
    let mut edits = Vec::new();
    for (path, mut all) in files {
        all.sort_by_key(|(lines, _)| lines.first);
        let apart = |pair: &[(Lines, String)]| pair[0].0.first + pair[0].0.count <= pair[1].0.first;
        if !all.windows(2).all(apart) {
            let what = path.to_string();
            let why = "has two suggestions for the same line".into();
            return Err(git::Error::BadInput { what, why });
        }
        let id = repo.entry(head, &path)?.id;
        let old = repo.read(id, 2 * 1024 * 1024)?;
        let lines: Vec<&[u8]> = old.split_inclusive(|b| *b == b'\n').collect();
        let (mut new, mut at) = (Vec::new(), 0);
        for (place, text) in &all {
            let first = place.first as usize - 1;
            let end = first + place.count as usize;
            new.extend(lines[at..first].concat());
            // The way lines end in this file, and no end where it had none.
            let last = lines[end - 1];
            let ending: &[u8] = match last {
                _ if last.ends_with(b"\r\n") => b"\r\n",
                _ if last.ends_with(b"\n") => b"\n",
                _ => b"",
            };
            let count = text.lines().count();
            for (nth, line) in text.lines().enumerate() {
                new.extend_from_slice(line.as_bytes());
                let inner = if ending.is_empty() {
                    &b"\n"[..]
                } else {
                    ending
                };
                new.extend_from_slice(if nth + 1 < count { inner } else { ending });
            }
            at = end;
        }
        new.extend(lines[at..].concat());
        edits.push(git::Edit {
            path,
            to: Content::Bytes(new),
        });
    }
    Ok(edits)
}
