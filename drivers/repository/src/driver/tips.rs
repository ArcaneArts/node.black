//! Keeping the records and the folder in line.

use super::access::Rules;
use super::kind::{ABOUT, RELEASE, TIP};
use super::{open, pulls, wait};
use crate::git::{self, Id, Move, RefChange, Repo};
use nbk_driver::*;
use std::collections::BTreeMap;

pub const HEADS: &str = "refs/heads/";
pub const TAGS: &str = "refs/tags/";
/// More changes than this at once are one line in the activity list.
const MANY: usize = 10;

/// The part of a name that people see.
pub fn short(full: &str) -> &str {
    let short = full.strip_prefix(HEADS).or(full.strip_prefix(TAGS));
    short.unwrap_or(full)
}

/// A record's ID. Names can have letters in them that do not belong in an ID.
fn id_of(full: &str) -> String {
    let kind = gix_hash::Kind::Sha1;
    let hash = gix_object::compute_hash(kind, gix_object::Kind::Blob, full.as_bytes());
    hash.map(|hash| hash.to_string()).unwrap_or_default()
}

/// One branch or tag that is not where the records say.
#[derive(Clone)]
pub struct Moved {
    pub change: RefChange,
    /// How it got there, as far as Git knows.
    pub moves: Vec<Move>,
    /// How many commits were added, and whether any were taken out.
    commits: u64,
    lost: bool,
}

impl Moved {
    /// The user who moved it last, if Git knows.
    pub fn by(&self) -> Option<&str> {
        self.moves.last().and_then(|last| last.by.as_deref())
    }
}

/// Compares some of the records with the folder, or all of them.
async fn moved(cx: &Cx, repo: Repo, only: Option<Vec<String>>) -> Result<Vec<Moved>> {
    let known: Vec<Record> = match &only {
        None => cx.all(Query::of(TIP, 0)).await?,
        Some(names) => {
            let ids: Vec<String> = names.iter().map(|name| id_of(name)).collect();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            cx.find_all(TIP, &ids).await?
        }
    };
    wait(move || {
        let mut there = match only {
            None => repo.refs()?,
            Some(names) => {
                let mut there = BTreeMap::new();
                for name in names {
                    there.extend(repo.pointer(&name)?.map(|id| (name, id)));
                }
                there
            }
        };
        let mut changes = Vec::new();
        for record in &known {
            let (name, old) = (record.text("name"), record.text("commit").parse().ok());
            let new = there.remove(name);
            if new != old {
                let name = name.to_owned();
                changes.push(RefChange { name, old, new });
            }
        }
        changes.extend(there.into_iter().map(|(name, id)| RefChange {
            name,
            old: None,
            new: Some(id),
        }));
        let many = changes.len() > MANY;
        let all = changes.into_iter().map(|change| {
            let moves = match change.new {
                Some(_) => repo.moves(&change.name, change.old)?,
                None => Vec::new(),
            };
            // Nobody reads how many commits each of a thousand branches got.
            let branch = change.branch_name().is_some() && !many;
            let (commits, lost) = match (change.old, change.new) {
                (Some(old), Some(new)) if branch => {
                    let (ahead, behind) = repo.distance(old, new)?;
                    (ahead, behind > 0)
                }
                _ => (0, false),
            };
            Ok(Moved {
                change,
                moves,
                commits,
                lost,
            })
        });
        all.collect::<git::Result<_>>()
    })
    .await
}

fn record(cx: &Cx, moved: &Moved) -> Change {
    let (name, id) = (&moved.change.name, id_of(&moved.change.name));
    let Some(new) = moved.change.new else {
        let kind = TIP.into();
        return Change::Remove { kind, id };
    };
    let mut tip = Record::new(TIP, id)
        .with("name", name.as_str())
        .with("commit", new.to_string());
    let last = moved.moves.last();
    tip = tip.with("moved", last.map_or(cx.now, |last| last.time * 1000));
    if let Some(by) = moved.by() {
        tip = tip.with("by", by);
        if cx.caller.user.as_deref() == Some(by) {
            tip = tip.with(MARK, cx.caller.mark.as_str());
        }
    }
    Change::Put(tip)
}

/// The changes to the records after an action moved these branches and tags, and
/// what that means for pull requests.
pub async fn after(cx: &Cx, repo: Repo, names: &[String]) -> Result<Outcome> {
    let moved = moved(cx, repo.clone(), Some(names.to_vec())).await?;
    let mut out = pulls::follow(cx, repo, &moved).await?;
    out.changes.extend(moved.iter().map(|m| record(cx, m)));
    Ok(out)
}

/// Everything there is, for a new repository.
pub async fn all(cx: &Cx, repo: Repo) -> Result<Outcome> {
    let main = main(cx, repo.clone()).await?;
    let mut out = Outcome::default();
    out.changes.extend(main);
    let moved = moved(cx, repo, None).await?;
    out.changes.extend(moved.iter().map(|m| record(cx, m)));
    Ok(out)
}

/// The main branch, if the record says something else.
async fn main(cx: &Cx, repo: Repo) -> Result<Option<Change>> {
    let main = wait(move || repo.default_branch()).await?;
    let known = cx.find(ABOUT, ABOUT).await?;
    if known.is_some_and(|known| known.text("main") == main) {
        return Ok(None);
    }
    Ok(Some(Change::Put(
        Record::new(ABOUT, ABOUT).with("main", main),
    )))
}

/// Tells the records what they have not heard.
pub async fn settle(cx: &Cx, repo: Repo) -> Result<Outcome> {
    let mut out = Outcome::default();
    if let Some(Change::Put(main)) = main(cx, repo.clone()).await? {
        out = out.say("set_main", &main).put(main);
    }
    let moved = moved(cx, repo.clone(), None).await?;
    out.changes.extend(moved.iter().map(|m| record(cx, m)));
    let followed = pulls::follow(cx, repo, &moved).await?;
    out.changes.extend(followed.changes);
    out.notices.extend(followed.notices);
    let me = cx.caller.user.as_deref();
    if moved.len() > MANY {
        let count = Record::new(TIP, "").with("count", moved.len() as u64);
        out = out.say("moved_many", &count);
        out.activity.extend(followed.activity);
        return Ok(out);
    }
    for one in &moved {
        let change = &one.change;
        let branch = change.branch_name().is_some();
        let line = match (branch, change.old, change.new) {
            (true, None, _) => "made_branch",
            (true, _, None) => "removed_branch",
            (true, ..) if one.lost => "rewrote",
            (true, ..) if one.commits == 1 => "pushed_one",
            (true, ..) => "pushed",
            (false, None, _) => "made_tag",
            (false, _, None) => "removed_tag",
            (false, ..) => "moved_tag",
        };
        let mut values = Record::new(TIP, "").with("name", short(&change.name));
        if line == "pushed" {
            values = values.with("count", one.commits);
        }
        out = out.say(line, &values);
        // Two people can push before the first of them is written down here. And
        // if Git knows that it was none of our users, it was not the caller.
        let other = one.by().filter(|by| Some(*by) != me);
        let nobody = (one.by().is_none() && !one.moves.is_empty()).then_some("");
        if let (Some(other), Some(line)) = (other.or(nobody), out.activity.last_mut()) {
            line.by = Some(other.to_owned());
        }
    }
    out.activity.extend(followed.activity);
    Ok(out)
}

/// Where a branch is, and who moved it there, is something that Git knows. A workflow runs
/// for whoever that was, so no device ever writes it down.
pub fn follow(edits: &[Edit]) -> Result<()> {
    let tip = edits.iter().find_map(|edit| {
        let record = edit.record();
        record.filter(|record| record.kind == TIP)
    });
    match tip {
        None => Ok(()),
        Some(tip) => Err(Error::Conflict {
            what: short(tip.text("name")).to_owned(),
        }),
    }
}

/// The records say what is in the folder. A device that was offline, or a
/// program, cannot make them say anything else.
pub async fn check(cx: &Cx, edits: &[Edit]) -> Result<()> {
    let mut names = Vec::new();
    let mut main = None;
    for edit in edits {
        let Some(record) = edit.record() else {
            continue;
        };
        match record.kind.as_str() {
            TIP => names.push((
                record.text("name").to_owned(),
                record.id.clone(),
                edit.after.as_ref().map(|r| r.text("commit").to_owned()),
            )),
            ABOUT => main = Some(edit.after.as_ref().map(|r| r.text("main").to_owned())),
            _ => {}
        }
    }
    if names.is_empty() && main.is_none() {
        return Ok(());
    }
    let repo = open(cx).await?;
    let wrong = wait(move || {
        for (name, id, commit) in names {
            let there = repo.pointer(&name)?.map(|id| id.to_string());
            // A push may have moved it since. `settle` is next then.
            let known = commit.as_ref().is_none_or(|c| {
                let id = c.parse::<Id>();
                id.is_ok_and(|id| repo.contains(id))
            });
            if id != id_of(&name) || !known || there.is_some() != commit.is_some() {
                return Ok(Some(name));
            }
        }
        match main {
            Some(main) if main.as_ref() != Some(&repo.default_branch()?) => {
                Ok(Some("the main branch".into()))
            }
            _ => Ok(None),
        }
    })
    .await?;
    match wrong {
        Some(name) => Err(Error::Conflict {
            what: short(&name).to_owned(),
        }),
        None => Ok(()),
    }
}

/// Puts branches and tags back where they were, unless they have moved on. That
/// moves a branch like anything else, so what protects it counts here too.
pub async fn undo(cx: &Cx, back: Vec<Change>) -> Result<Outcome> {
    let (mut moves, mut main) = (Vec::new(), None);
    // A release that goes away lets go of its tag.
    let mut free = Vec::new();
    for change in &back {
        let (kind, id) = match change {
            Change::Put(r) | Change::Patch(r) => (&r.kind, &r.id),
            Change::Remove { kind, id } => (kind, id),
            Change::Contents(_) => continue,
        };
        let now = cx.find(kind, id).await?;
        let then = match change {
            Change::Put(then) => Some(then),
            _ => None,
        };
        if kind == TIP {
            let name = then.or(now.as_ref()).map(|r| r.text("name").to_owned());
            let commit = |r: Option<&Record>| r.and_then(|r| r.text("commit").parse().ok());
            moves.extend(name.map(|name| RefChange {
                name,
                old: commit(now.as_ref()),
                new: commit(then),
            }));
        } else if kind == ABOUT {
            main = then.map(|then| then.text("main").to_owned());
        } else if kind == RELEASE && then.is_none() {
            free.extend(now.map(|now| now.text("tag").to_owned()));
        }
    }
    // An Admin chooses the main branch. Everybody else only takes it along when
    // it gets its old name back.
    if let Some(then) = &main
        && cx.caller.user.is_some()
        && cx.caller.level < Level::Admin
    {
        let now = cx.find(ABOUT, ABOUT).await?;
        let now = now.map(|now| format!("{HEADS}{}", now.text("main")));
        let then = format!("{HEADS}{then}");
        let left = moves
            .iter()
            .find(|m| Some(&m.name) == now.as_ref() && m.new.is_none());
        let made = moves.iter().find(|m| m.name == then && m.old.is_none());
        let renamed = left
            .zip(made)
            .is_some_and(|(left, made)| left.old == made.new);
        if !renamed {
            let needs = Level::Admin;
            return Err(Error::NoAccess { needs });
        }
    }
    let first = moves.first().map(|m: &RefChange| short(&m.name).to_owned());
    let name = first.or(main.clone()).unwrap_or_default();
    let (repo, rules) = (open(cx).await?, Rules::of(cx).await?.without(&free));
    wait(move || {
        rules.check(&repo, &moves)?;
        repo.change(&moves, "undo")?;
        main.map_or(Ok(()), |main| repo.set_default_branch(&main))
    })
    .await?;
    let out = Outcome {
        changes: back,
        ..Outcome::default()
    };
    Ok(out.say("took_back", &Record::new(TIP, "").with("name", name)))
}
