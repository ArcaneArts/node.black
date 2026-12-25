//! Everything that only looks.

use super::door::leaving;
use super::kind::{self, TIP};
use super::tips::{HEADS, short};
use super::{below, open, wait};
use crate::git::{self, Branches, Draw, EntryKind, Id, Log, LogPage, Repo, RepoPath, Search, Seek};
use nbk_driver::*;
use serde::Serialize;
use std::sync::LazyLock;

/// Files up to this size are read in one go.
const SMALL: u64 = 1024 * 1024;

static LOOKS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let kinds = kind::manifest().kinds;
    let actions = kinds.into_iter().flat_map(|kind| kind.actions);
    actions
        .filter(|a| a.needs == Level::Read && a.on.is_none())
        // These know more than the folder.
        .filter(|a| !["release_notes", "unfinished"].contains(&a.id.as_str()))
        .map(|a| a.id)
        .collect()
});

pub fn is_look(action: &str) -> bool {
    LOOKS.iter().any(|look| look == action)
}

fn thing(path: String, kind: EntryKind, bytes: Option<u64>) -> Thing {
    Thing {
        path,
        what: match kind {
            EntryKind::Folder => What::Folder,
            EntryKind::File | EntryKind::Program => What::File,
            EntryKind::Link => What::Other("link".into()),
            EntryKind::Submodule => What::Other("submodule".into()),
        },
        bytes,
        changed: None,
        facts: Fields::new(),
    }
}

pub async fn list(
    repo: Repo,
    at: String,
    after: Option<String>,
    limit: usize,
) -> Result<Vec<Thing>> {
    wait(move || {
        let mut things = Vec::new();
        if at.is_empty() {
            let after = after.map(|after| format!("{HEADS}{after}"));
            let branches = repo.refs()?.into_iter();
            let branches = branches.filter(|(name, _)| name.starts_with(HEADS));
            let left = branches.filter(|(name, _)| after.as_ref().is_none_or(|a| name > a));
            for (name, id) in left.take(limit) {
                let commit = repo.commit(id)?;
                let mut branch = thing(short(&name).into(), EntryKind::Folder, None);
                branch.changed = Some(commit.committer.time.saturating_mul(1000));
                branch.facts.insert("commit".into(), id.to_string().into());
                branch.facts.insert("title".into(), commit.title.into());
                things.push(branch);
            }
            return Ok(things);
        }
        let (name, id, folder) = below(&repo, &at)?;
        let after = after.and_then(|after| after.strip_prefix(&name)?.parse::<RepoPath>().ok());
        let page = repo.folder_after(id, &folder, after.as_ref(), limit)?;
        for entry in page.entries {
            let path = format!("{name}/{}", entry.path);
            let mut found = thing(path, entry.kind, entry.bytes);
            found.facts.insert("id".into(), entry.id.to_string().into());
            if entry.kind == EntryKind::Program {
                found.facts.insert("program".into(), true.into());
            }
            things.push(found);
        }
        Ok(things)
    })
    .await
}

pub async fn read(repo: Repo, at: String) -> Result<Body> {
    enum Found {
        All(Vec<u8>),
        Parts(Box<dyn std::io::Read + Send>, u64),
    }
    let found = wait(move || {
        let (_, id, path) = below(&repo, &at)?;
        let entry = repo.entry(id, &path)?;
        let bytes = entry.bytes.ok_or_else(|| git::Error::BadInput {
            what: at,
            why: "is not a file".into(),
        })?;
        Ok(if bytes <= SMALL {
            Found::All(repo.read(entry.id, SMALL)?)
        } else {
            Found::Parts(Box::new(repo.stream(entry.id)?), bytes)
        })
    })
    .await?;
    Ok(match found {
        Found::All(bytes) => Body::of(bytes),
        Found::Parts(from, bytes) => leaving(from, Some(bytes)),
    })
}

/// The commits that changed something, the newest first. `after` is the last one
/// on the page before.
pub async fn past(
    repo: Repo,
    at: String,
    after: Option<String>,
    limit: usize,
) -> Result<Vec<Past>> {
    /// How many are looked through at once to find where the page before ended.
    const STEP: usize = 500;
    wait(move || {
        let (_, id, path) = below(&repo, &at)?;
        let mut skip = 0;
        while let Some(after) = &after {
            let (some, more) = repo.history(id, &path, skip, STEP)?;
            let last = some
                .iter()
                .position(|past| past.commit.id.to_string() == *after);
            if let Some(last) = last {
                skip += last + 1;
                break;
            }
            if !more {
                return Ok(Vec::new());
            }
            skip += STEP;
        }
        let page = repo.history(id, &path, skip, limit)?.0.into_iter();
        let line = |past: git::Past| {
            let (commit, name) = (past.commit, |name: String| match name.trim() {
                "" => "Somebody".into(),
                _ => name,
            });
            Past {
                id: commit.id.to_string(),
                at: commit.committer.time.saturating_mul(1000),
                who: Author {
                    // Anybody can write any name into a commit.
                    user: None,
                    name: name(commit.author.name),
                },
                text: commit.title,
            }
        };
        Ok(page.map(line).collect())
    })
    .await
}

/// The input of a look, read forgivingly: what is missing is empty.
struct Input(Fields);

impl Input {
    fn text(&self, field: &str) -> String {
        let text = self.0.get(field).and_then(Value::as_str);
        text.unwrap_or_default().to_owned()
    }
    fn texts(&self, field: &str) -> Vec<String> {
        let all = self.0.get(field).and_then(Value::as_array);
        let texts = all.into_iter().flatten().filter_map(Value::as_str);
        texts.map(str::to_owned).collect()
    }
    fn yes(&self, field: &str) -> bool {
        self.0.get(field).and_then(Value::as_bool) == Some(true)
    }
    fn number(&self, field: &str, usual: usize, most: usize) -> usize {
        let number = self.0.get(field).and_then(Value::as_u64);
        number
            .map_or(usual, |n| usize::try_from(n).unwrap_or(most))
            .min(most)
    }
    fn limit(&self) -> usize {
        self.number("limit", 50, 500)
    }
    fn skip(&self) -> usize {
        self.number("skip", 0, usize::MAX)
    }
    fn path(&self) -> git::Result<RepoPath> {
        self.text("path").parse()
    }
    /// The commit in a field, or the newest one on the main branch.
    fn commit(&self, repo: &Repo, field: &str) -> git::Result<Id> {
        match self.text(field).as_str() {
            "" => repo.find("HEAD"),
            name => repo.find(name),
        }
    }
    fn commits(&self, repo: &Repo, field: &str) -> git::Result<Vec<Id>> {
        self.texts(field)
            .iter()
            .map(|name| repo.find(name))
            .collect()
    }
    fn id(&self, field: &str) -> git::Result<Option<Id>> {
        let id = self.text(field);
        (!id.is_empty()).then(|| id.parse()).transpose()
    }
    fn time(&self, field: &str) -> Option<i64> {
        self.0
            .get(field)
            .and_then(Value::as_i64)
            .map(|t| t.div_euclid(1000))
    }
}

fn say(answer: impl Serialize) -> git::Result<Value> {
    serde_json::to_value(answer).map_err(|e| git::Error::Damaged { why: e.to_string() })
}

pub async fn look(cx: &Cx, call: &Call) -> Result<Outcome> {
    let (repo, action) = (open(cx).await?, call.action.clone());
    let input = Input(call.input.clone());
    let reply = wait(move || answer(&repo, &action, &input)).await?;
    Ok(Outcome::default().reply(reply))
}

fn answer(repo: &Repo, action: &str, input: &Input) -> git::Result<Value> {
    let (skip, limit) = (input.skip(), input.limit());
    match action {
        "branches" => {
            let against = input.text("against");
            let (branches, more) = repo.branches(&Branches {
                against: (!against.is_empty())
                    .then(|| repo.find(&against))
                    .transpose()?,
                named: input.text("named"),
                skip,
                limit,
            })?;
            Ok(json!({ "branches": say(branches)?, "more": more }))
        }
        "tags" => Ok(json!({ "tags": say(repo.tags()?)? })),
        "commits" => {
            let after = input.0.get("after").filter(|after| !after.is_null());
            let after = after
                .map(|after| serde_json::from_value(after.clone()))
                .transpose();
            let after = after.map_err(|_| git::Error::BadInput {
                what: "after".into(),
                why: "is not where a page ended".into(),
            })?;
            let mut from = input.commits(repo, "from")?;
            if from.is_empty() && after.is_none() {
                from.extend(repo.branch(&repo.default_branch()?)?);
            }
            let page: LogPage = repo.log(&Log {
                from,
                without: input.commits(repo, "without")?,
                limit,
                after,
            })?;
            say(page)
        }
        "commit" => say(repo.commit(input.commit(repo, "at")?)?),
        "history" => {
            let at = input.commit(repo, "at")?;
            let (past, more) = repo.history(at, &input.path()?, skip, limit)?;
            Ok(json!({ "commits": say(past)?, "more": more }))
        }
        "find_commits" => {
            let (commits, more) = repo.seek(&Seek {
                from: vec![input.commit(repo, "at")?],
                message: input.text("message"),
                author: input.text("author"),
                changed: input.text("changed"),
                path: Some(input.path()?),
                since: input.time("since"),
                until: input.time("until"),
                skip,
                limit,
            })?;
            Ok(json!({ "commits": say(commits)?, "more": more }))
        }
        "compare" => {
            let (base, head) = (input.commit(repo, "base")?, input.commit(repo, "head")?);
            let (ahead, behind) = repo.distance(base, head)?;
            Ok(json!({
                "base": base,
                "head": head,
                "ahead": ahead,
                "behind": behind,
                "split": repo.split(base, head)?,
            }))
        }
        "changes" => {
            let to = input.commit(repo, "to")?;
            let from = match input.text("from").as_str() {
                // What one commit did.
                "" => repo.commit(to)?.parents.first().copied(),
                name => Some(repo.find(name)?),
            };
            say(repo.changes(from, to, skip, limit)?)
        }
        "diff" => {
            let usual = Draw::default();
            let around = input.number("around", usual.around as usize, 10_000);
            let draw = Draw {
                around: u32::try_from(around).unwrap_or(usual.around),
                lines: input.number("lines", usual.lines, 50_000),
                ignore_spaces: input.yes("ignore_spaces"),
                ..usual
            };
            say(repo.diff(input.id("old")?, input.id("new")?, &draw)?)
        }
        "blame" => {
            let at = input.commit(repo, "at")?;
            let number = |field, usual| {
                u32::try_from(input.number(field, usual, 10_000_000)).unwrap_or(u32::MAX)
            };
            let count = number("count", 500).min(5000);
            say(repo.blame(at, &input.path()?, number("line", 1), count)?)
        }
        "search" => say(repo.search(
            input.commit(repo, "at")?,
            &Search {
                text: input.text("text"),
                pattern: input.yes("pattern"),
                exact: input.yes("exact"),
                word: input.yes("word"),
                inside: input.texts("inside"),
                skip,
                limit,
                per_file: 20,
            },
        )?),
        "find_files" => {
            let at = input.commit(repo, "at")?;
            let files = repo.files(at, &input.text("words"), limit)?;
            Ok(json!({ "files": say(files)? }))
        }
        "last_changes" => {
            let at = input.commit(repo, "at")?;
            let within = std::time::Duration::from_secs(5);
            let last = repo.last_changes(at, &input.path()?, within)?;
            let mut commits = std::collections::BTreeMap::new();
            for id in last.values() {
                if !commits.contains_key(id) {
                    commits.insert(*id, repo.commit(*id)?);
                }
            }
            Ok(json!({ "files": say(last)?, "commits": say(commits)? }))
        }
        other => Err(git::Error::NotFound { what: other.into() }),
    }
}

/// The most files that are found by their names.
const NAMES: usize = 100_000;

/// Every file on the main branch.
pub async fn names(cx: &Cx) -> Result<Vec<String>> {
    // These say what there is. So this is asked again when one of them moves.
    let known = cx.find(kind::ABOUT, kind::ABOUT).await?;
    let main = known.map(|known| known.text("main").to_owned());
    let Some(main) = main.filter(|main| !main.is_empty()) else {
        return Ok(Vec::new());
    };
    cx.count(&Query::of(TIP, 0)).await?;
    let repo = open(cx).await?;
    wait(move || {
        let Some(at) = repo.branch(&main)? else {
            return Ok(Vec::new());
        };
        let files = repo.files(at, "", NAMES)?.into_iter();
        Ok(files.map(|path| format!("{main}/{path}")).collect())
    })
    .await
}

/// A branch or tag is found by its name and by what its newest commit says.
pub async fn scrape(cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
    let Item::Record(tip) = item else {
        return Ok(Vec::new());
    };
    if let "pull" | "review" = tip.kind.as_str() {
        let (title, when) = match tip.number("number") {
            Some(number) => (format!("{} (#{number})", tip.text("title")), "opened"),
            None => ("Review".to_owned(), "at"),
        };
        return Ok(vec![Piece {
            title,
            text: tip.text("text").to_owned(),
            when: tip.number(when),
            ..Piece::default()
        }]);
    }
    let Ok(id) = tip.text("commit").parse::<Id>() else {
        return Ok(Vec::new());
    };
    if tip.kind != TIP {
        return Ok(Vec::new());
    }
    let repo = open(cx).await?;
    // A tag can be on something else than a commit.
    let commit =
        wait(move || Ok(repo.find(&id.to_string()).and_then(|id| repo.commit(id)))).await?;
    let title = short(tip.text("name")).to_owned();
    Ok(vec![match commit {
        Ok(commit) => Piece {
            title,
            text: commit.message(),
            when: Some(commit.committer.time.saturating_mul(1000)),
            ..Piece::default()
        },
        Err(_) => Piece {
            title,
            ..Piece::default()
        },
    }])
}
