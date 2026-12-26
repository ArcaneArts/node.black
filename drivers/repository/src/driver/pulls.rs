//! Pull requests: what happens to them when branches move, and what may be
//! written about them.
//!
//! Merging moves a branch and closes a pull request, and those cannot be saved
//! in one step. So the branch goes first, with the pull request's ID as the
//! reason. Then [`follow`] sees a branch that moved for that reason, the same
//! way whether it is asked by the action, or by `settle` after a crash, or
//! because somebody merged by hand and pushed the result.

use super::kind::{PULL, REVIEW};
use super::tips::Moved;
use super::{open, wait};
use crate::git::{self, Id, RefChange, Repo};
use nbk_driver::*;

/// The reason that goes with the move of a branch when a pull request goes in.
pub fn reason(pull: &str, how: &str) -> String {
    format!("pull {pull} {how}")
}

/// The commit in a field.
pub fn commit(record: &Record, field: &str) -> Option<Id> {
    record.text(field).parse().ok()
}

fn move_of<'a>(moved: &'a [Moved], branch: &str) -> Option<&'a Moved> {
    let name = |change: &RefChange| change.branch_name() == Some(branch);
    moved.iter().find(|moved| name(&moved.change))
}

/// Writes down who changed a pull request, for everything that it starts.
pub fn touched(cx: &Cx, mut out: Outcome) -> Outcome {
    let Some(me) = &cx.caller.user else {
        return out;
    };
    for change in &mut out.changes {
        if let Change::Put(it) = change
            && it.kind == PULL
        {
            it.fields.insert("touched".into(), json!(me));
            it.fields.insert(MARK.into(), json!(cx.caller.mark));
        }
    }
    out
}

/// What a device changed was changed by whoever has it, whatever it says.
pub fn by_device(cx: &Cx, edits: &[Edit]) -> Outcome {
    let mut out = Outcome::default();
    for edit in edits {
        let Some(after) = edit.after.clone().filter(|it| it.kind == PULL) else {
            continue;
        };
        let was = edit.before.as_ref().map(|before| before.text("state"));
        let ended = after.text("state") != "open" && was != Some(after.text("state"));
        let after = after.with("changed", cx.now);
        out = out.put(match &cx.caller.user {
            Some(me) if ended => after.with("by", me.as_str()),
            _ => after,
        });
    }
    touched(cx, out)
}

/// What became of one pull request.
struct News {
    after: Record,
    line: Option<&'static str>,
    by: Option<String>,
}

/// What it means for open pull requests that these branches moved.
pub async fn follow(cx: &Cx, repo: Repo, moved: &[Moved]) -> Result<Outcome> {
    if !moved.iter().any(|m| m.change.branch_name().is_some()) {
        return Ok(Outcome::default());
    }
    let open = Query::of(PULL, 0).only("state", Is::Equal, "open");
    let open = cx.all(open).await?.into_iter();
    let open: Vec<_> = open
        .filter_map(|pull| {
            let from = move_of(moved, pull.text("from")).cloned();
            let into = move_of(moved, pull.text("into")).cloned();
            (from.is_some() || into.is_some()).then_some((pull, from, into))
        })
        .collect();
    if open.is_empty() {
        return Ok(Outcome::default());
    }
    let now = cx.now;
    let news = wait(move || {
        let news = open
            .into_iter()
            .map(|(pull, from, into)| look_at(&repo, pull, from.as_ref(), into.as_ref(), now));
        news.collect::<git::Result<Vec<_>>>()
    })
    .await?;
    let mut out = Outcome::default();
    for one in news.into_iter().flatten() {
        if let Some(line) = one.line {
            out = out.say(line, &one.after);
            if let Some(said) = out.activity.last_mut() {
                said.by = one.by;
            }
            let author = To::User(one.after.text("author").to_owned());
            out = out.tell(author, line, &one.after);
        }
        let mut after = one.after;
        if cx.caller.user.as_deref() == Some(after.text("by")) {
            after = after.with(MARK, cx.caller.mark.as_str());
        }
        out = out.put(after);
    }
    Ok(out)
}

fn look_at(
    repo: &Repo,
    pull: Record,
    from: Option<&Moved>,
    into: Option<&Moved>,
    now: Time,
) -> git::Result<Option<News>> {
    let old_head = commit(&pull, "head");
    let head = from.map_or(old_head, |from| from.change.new.or(old_head));
    let Some(head) = head else {
        return Ok(None);
    };
    let id = |id: Id| id.to_string();
    let after = pull.clone().with("head", id(head)).with("changed", now);
    // Where it had split, so that what it did can still be shown.
    let ended = |state: &str, target: Option<Id>, head: Id| -> git::Result<Record> {
        let base = target.map(|t| repo.split(t, head)).transpose()?.flatten();
        let mut after = after.clone().with("state", state).with("ended", now);
        if let Some(base) = base {
            after = after.with("base", id(base));
        }
        Ok(after)
    };
    if let Some(into) = into {
        let Some(tip) = into.change.new else {
            let by = into.by().map(str::to_owned);
            let after = closed_by(ended("closed", into.change.old, head)?, by.as_deref());
            return Ok(Some(News {
                after,
                line: Some("closed"),
                by,
            }));
        };
        let ours = reason(&pull.id, "");
        let step = into.moves.iter().find(|step| step.why.starts_with(&ours));
        let merged = match step {
            Some(step) => step
                .new
                .map(|new| (new, step.old, step.why[ours.len()..].to_owned())),
            // Somebody brought it in by hand.
            None if repo.is_part_of(head, tip)? => Some((tip, into.change.old, "merge".into())),
            None => None,
        };
        if let Some((merged, before, how)) = merged {
            // What was pushed to it afterwards did not go in.
            let head = if step.is_some() {
                old_head.unwrap_or(head)
            } else {
                head
            };
            let by = step.and_then(|step| step.by.as_deref());
            let by = by.or(into.by()).map(str::to_owned);
            let mut after = ended("merged", before, head)?
                .with("head", id(head))
                .with("merged", id(merged))
                .with("how", how)
                .with("draft", false);
            if let Some(by) = &by {
                after = after.with("by", by.as_str());
            }
            return Ok(Some(News {
                after,
                line: Some("merged"),
                by,
            }));
        }
    }
    match from {
        Some(from) if from.change.new.is_none() => {
            let target = repo.branch(pull.text("into"))?;
            let by = from.by().map(str::to_owned);
            let after = closed_by(ended("closed", target, head)?, by.as_deref());
            Ok(Some(News {
                after,
                line: Some("closed"),
                by,
            }))
        }
        Some(_) => Ok(Some(News {
            after,
            line: None,
            by: None,
        })),
        None => Ok(None),
    }
}

fn closed_by(pull: Record, by: Option<&str>) -> Record {
    match by {
        Some(by) => pull.with("by", by),
        None => pull,
    }
}

/// What may be written, whoever writes it: an action, a program, or a device
/// that was offline.
pub async fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    // Undo and settling are nobody's.
    let me = cx.caller.user.as_deref();
    let of = |edit: &&Edit, kind: &str| edit.record().is_some_and(|r| r.kind == kind);
    let (mut merged, mut heads) = (Vec::new(), Vec::new());
    for edit in edits.iter().filter(|edit| of(edit, PULL)) {
        let Some(after) = &edit.after else {
            continue;
        };
        let changed = |field| {
            let before = edit.before.as_ref().map(|b| b.fields.get(field));
            before.is_some_and(|before| before != after.fields.get(field))
        };
        for field in ["number", "author", "opened"] {
            if changed(field) {
                return Err(Error::bad_input(field, "stays the way it is"));
            }
        }
        if edit.before.is_none() {
            if me.is_some_and(|me| after.text("author") != me) {
                return Err(Error::bad_input("author", "has to be you"));
            }
            let number = after.number("number").unwrap_or_default();
            let same = Query::of(PULL, 1).only("number", Is::Equal, number);
            if !cx.records(&same).await?.is_empty() {
                let what = format!("pull request {number}");
                return Err(Error::Conflict { what });
            }
        }
        let was = edit.before.as_ref().map(|b| b.text("state"));
        if after.text("state") == "open" && (edit.before.is_none() || changed("head")) {
            heads.push((after.text("from").to_owned(), commit(after, "head")));
        }
        if after.text("state") == "merged" && was != Some("merged") {
            merged.push(after.clone());
        }
    }
    for edit in edits.iter().filter(|edit| of(edit, REVIEW)) {
        let Some(after) = &edit.after else {
            continue;
        };
        if me.is_some() && after.yes("counts") && cx.caller.level < Level::Write {
            return Err(Error::NoAccess {
                needs: Level::Write,
            });
        }
        let pull = cx.find(PULL, after.text("pull")).await?;
        let pull = pull.ok_or_else(|| Error::not_found("the pull request"))?;
        let own = pull.text("author") == after.text("who");
        if own && after.text("says") != "comment" {
            return Err(Error::bad_input(
                "says",
                "you cannot judge your own pull request",
            ));
        }
    }
    if merged.is_empty() && heads.is_empty() {
        return Ok(());
    }
    // Saying where a branch is, or that something was merged, does not make it
    // so. While taking something back, the branch has moved already.
    let repo = open(cx).await?;
    let fine = wait(move || {
        for (from, head) in heads {
            if head.is_none() || repo.branch(&from)? != head {
                return Ok(false);
            }
        }
        for pull in merged {
            let (into, commit) = (repo.branch(pull.text("into"))?, commit(&pull, "merged"));
            match (into, commit) {
                (Some(into), Some(commit)) if repo.is_part_of(commit, into)? => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    })
    .await?;
    if fine {
        return Ok(());
    }
    let what = "the branch".into();
    Err(Error::Conflict { what })
}
