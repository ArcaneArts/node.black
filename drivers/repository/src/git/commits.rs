//! Commits, and the history they make.

use super::graph::Lanes;
use super::run::{joined, word};
use super::{Error, Id, Repo, RepoPath, Result, Strand};
use gix_object::bstr::ByteSlice;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Duration;

/// Who did something, and when.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Person {
    /// Their name, as they wrote it.
    pub name: String,
    /// Their address. Nobody checked that it is theirs.
    pub email: String,
    /// When, in seconds since 1970, UTC. As JSON it is in milliseconds, like
    /// every other time in node.black.
    #[serde(with = "milliseconds")]
    pub time: i64,
    /// How far their clock was ahead of UTC, in minutes.
    pub offset: i32,
}

mod milliseconds {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(time: &i64, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_i64(time.saturating_mul(1000))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<i64, D::Error> {
        Ok(i64::deserialize(from)?.div_euclid(1000))
    }
}

impl Person {
    /// Reads `Name <email> seconds +zone`. History has every kind of mistake in
    /// it, so whatever cannot be read is left empty.
    pub(super) fn read(line: &[u8], encoding: Option<&[u8]>) -> Self {
        let line = text(line, encoding);
        let (name, rest) = line.split_once('<').unwrap_or((&line, ""));
        let (email, when) = rest.rsplit_once('>').unwrap_or((rest, ""));
        let mut when = when.split_whitespace();
        let time = when.next().and_then(|t| t.parse().ok()).unwrap_or(0);
        let zone: i32 = when.next().and_then(|z| z.parse().ok()).unwrap_or(0);
        Self {
            name: name.trim().into(),
            email: email.trim().into(),
            time,
            offset: zone / 100 * 60 + zone % 100,
        }
    }

    /// The way it goes into a commit.
    pub(super) fn written(&self) -> String {
        let clean = |text: &str| {
            let odd = |c: char| matches!(c, '<' | '>') || c.is_control();
            text.replace(odd, "").trim().to_owned()
        };
        let (name, email) = (clean(&self.name), clean(&self.email));
        let name = if name.is_empty() { "Unknown" } else { &name };
        let sign = if self.offset < 0 { '-' } else { '+' };
        let away = self.offset.unsigned_abs() % (24 * 60);
        let time = self.time.max(0);
        format!(
            "{name} <{email}> {time} {sign}{:02}{:02}",
            away / 60,
            away % 60
        )
    }
}

/// Text from before everything was Unicode is mostly Latin-1.
fn text(bytes: &[u8], encoding: Option<&[u8]>) -> String {
    let old = encoding.is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        [&b"iso-8859-1"[..], b"iso8859-1", b"latin1", b"latin-1"].contains(&&e[..])
    });
    if old && bytes.to_str().is_err() {
        bytes.iter().map(|b| char::from(*b)).collect()
    } else {
        bytes.to_str_lossy().into_owned()
    }
}

/// A message the way Git keeps it: ordinary line ends, and one at the end.
pub(super) fn tidy_message(message: &str) -> String {
    let message = message.replace("\r\n", "\n").replace('\0', "");
    format!("{}\n", message.trim())
}

/// One commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    /// Its ID.
    pub id: Id,
    /// The commits it was made from. None for the first one, two or more for a
    /// merge.
    pub parents: Vec<Id>,
    /// The top folder as it was then.
    pub folder: Id,
    /// Who wrote it.
    pub author: Person,
    /// Who put it there, which is someone else after a rebase.
    pub committer: Person,
    /// The first line of the message.
    pub title: String,
    /// The rest of the message.
    pub body: String,
    /// Whether it carries a signature. Nobody checked it.
    pub signed: bool,
}

/// A commit or a tag, taken apart: lines with a name and a value, then an empty
/// line, then the message.
///
/// gitoxide can do this, but it refuses a commit whose author is written in an
/// unusual way. Old projects have those, and one of them must not take a whole
/// page of history with it.
pub(super) struct Headed<'a> {
    lines: Vec<(&'a [u8], &'a [u8])>,
    pub message: &'a [u8],
}

impl<'a> Headed<'a> {
    pub fn read(data: &'a [u8]) -> Self {
        let (mut lines, mut rest) = (Vec::new(), data);
        while !rest.is_empty() {
            let (line, after) = rest.split_once_str(b"\n").unwrap_or((rest, b""));
            rest = after;
            if line.is_empty() {
                break;
            }
            // A line that starts with a space belongs to the one before, such
            // as those of a signature. None of those matter here.
            if !line.starts_with(b" ") {
                lines.push(line.split_once_str(b" ").unwrap_or((line, b"")));
            }
        }
        Self {
            lines,
            message: rest,
        }
    }

    pub fn all(&self, name: &str) -> impl Iterator<Item = &'a [u8]> {
        let named = self
            .lines
            .iter()
            .filter(move |(n, _)| *n == name.as_bytes());
        named.map(|(_, value)| *value)
    }

    pub fn get(&self, name: &str) -> Option<&'a [u8]> {
        self.all(name).next()
    }

    /// An ID that has to be there.
    pub fn id(&self, name: &str) -> Result<Id> {
        let value = self.get(name).unwrap_or_default();
        word(value)
            .parse()
            .map_err(|_| Error::damaged(format!("no {name} in an object")))
    }
}

impl Commit {
    pub(super) fn read(id: Id, data: &[u8]) -> Result<Self> {
        let commit = Headed::read(data);
        let encoding = commit.get("encoding");
        let person = |name| Person::read(commit.get(name).unwrap_or_default(), encoding);
        let message = text(commit.message, encoding);
        // A title may be wrapped. It ends at the first empty line.
        let message = message
            .trim_start_matches(['\n', '\r'])
            .replace("\r\n", "\n");
        let (title, body) = message.split_once("\n\n").unwrap_or((&message, ""));
        let title: Vec<_> = title.lines().map(str::trim).collect();
        Ok(Self {
            id,
            parents: commit
                .all("parent")
                .map(|p| word(p).parse())
                .collect::<Result<_>>()?,
            folder: commit.id("tree")?,
            author: person("author"),
            committer: person("committer"),
            title: title.join(" ").trim().to_owned(),
            body: body.trim_matches('\n').trim_end().to_owned(),
            signed: commit
                .get("gpgsig")
                .or(commit.get("gpgsig-sha256"))
                .is_some(),
        })
    }

    /// The whole message.
    pub fn message(&self) -> String {
        if self.body.is_empty() {
            self.title.clone()
        } else {
            format!("{}\n\n{}", self.title, self.body)
        }
    }
}

/// Which part of history to list.
#[derive(Debug, Clone, Default)]
pub struct Log {
    /// Where to start: the tips of one branch or of many.
    pub from: Vec<Id>,
    /// Leave out these and everything before them.
    pub without: Vec<Id>,
    /// How many at most.
    pub limit: usize,
    /// Where the last page stopped. `from` does not matter then.
    pub after: Option<LogPlace>,
}

/// Where a page of history stopped. It keeps its meaning when branches move or
/// disappear.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LogPlace {
    lanes: Vec<Option<Id>>,
    tips: Vec<Id>,
}

/// A page of history.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LogPage {
    /// The commits. A commit always comes before its parents, and otherwise the
    /// newest is first.
    pub rows: Vec<Row>,
    /// Where to go on, if there is more.
    pub next: Option<LogPlace>,
}

/// One commit in a list, with its place in the drawing beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// The commit.
    pub commit: Commit,
    /// Which lane its dot is in.
    pub lane: usize,
    /// The lines from this row to the next.
    pub strands: Vec<Strand>,
}

/// One commit that changed a file, and what the file was called then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    /// The commit.
    pub commit: Commit,
    /// The file's path in that commit.
    pub path: RepoPath,
}

/// What to look for in history. Everything that is given has to fit.
#[derive(Debug, Clone, Default)]
pub struct Seek {
    /// Where to start.
    pub from: Vec<Id>,
    /// Words in the message. Capital letters do not matter.
    pub message: String,
    /// Part of the author's name or address.
    pub author: String,
    /// Text that the commit added or removed. Capital letters matter then, as
    /// they do in code, also for the message and the author.
    pub changed: String,
    /// Only commits that touched this file or folder.
    pub path: Option<RepoPath>,
    /// Not before this time, in seconds since 1970.
    pub since: Option<i64>,
    /// Not after this time.
    pub until: Option<i64>,
    /// How many to skip.
    pub skip: usize,
    /// How many at most.
    pub limit: usize,
}

impl Repo {
    /// One commit.
    pub fn commit(&self, id: Id) -> Result<Commit> {
        self.objects().commit(id)
    }

    /// A page of history, with lines that show how it hangs together.
    pub fn log(&self, which: &Log) -> Result<LogPage> {
        let (mut lanes, tips) = match &which.after {
            Some(place) => (Lanes::resume(&place.lanes), &place.tips),
            None => (Lanes::default(), &which.from),
        };
        // Everything shown so far came before what is left, so what is left is
        // exactly what can be reached from these.
        let mut left: BTreeSet<Id> = lanes.waiting().iter().flatten().copied().collect();
        left.extend(tips);
        if left.is_empty() || which.limit == 0 {
            return Ok(LogPage::default());
        }
        let mut input = String::new();
        for id in &left {
            input += &format!("{id}\n");
        }
        for id in &which.without {
            input += &format!("^{id}\n");
        }
        let run = self
            .run("rev-list")
            .args(["--date-order", "--parents", "--stdin"]);
        let run = run.arg(format!("--max-count={}", which.limit));
        let out = run.input(input.into_bytes()).output()?;

        let objects = self.objects();
        let mut tips: BTreeSet<Id> = tips.iter().copied().collect();
        let mut rows = Vec::new();
        for line in out.lines() {
            let id = word(line.split(|b| *b == b' ').next().unwrap_or_default());
            let commit = objects.commit(id.parse()?)?;
            tips.remove(&commit.id);
            let (lane, strands) = lanes.place(commit.id, &commit.parents);
            rows.push(Row {
                commit,
                lane,
                strands,
            });
        }
        let next = LogPlace {
            lanes: lanes.waiting().to_vec(),
            tips: tips.into_iter().collect(),
        };
        let over = next.tips.is_empty() && next.lanes.iter().all(Option::is_none);
        let more = rows.len() == which.limit && !over;
        Ok(LogPage {
            rows,
            next: more.then_some(next),
        })
    }

    /// The commits that changed one file or folder, the newest first. A file is
    /// followed when it was renamed. The second value is whether there are
    /// more.
    pub fn history(
        &self,
        from: Id,
        path: &RepoPath,
        skip: usize,
        limit: usize,
    ) -> Result<(Vec<Past>, bool)> {
        let folder = path.is_top() || self.is_folder(from, path)?;
        let wanted = skip.saturating_add(limit).saturating_add(1);
        // Git can follow renames by itself, but then it opens every commit there
        // is. For one name it has an index. So: one name after the other.
        let (mut all, mut from, mut path) = (Vec::new(), from, path.clone());
        loop {
            let run = self
                .run("rev-list")
                .arg(format!("--max-count={}", wanted - all.len()));
            let run = run.arg(from.to_string()).arg("--");
            let run = if path.is_top() {
                run
            } else {
                run.arg(path.as_arg())
            };
            let known = all.len();
            for id in run.output()?.lines() {
                all.push((word(id).parse::<Id>()?, path.clone()));
            }
            if folder || all.len() == wanted {
                break;
            }
            // The last one is where the file got this name.
            let Some((first, _)) = all[known..].last().cloned() else {
                break;
            };
            match self.came_from(first, &path)? {
                Some(before) => (from, path) = before,
                None => break,
            }
        }
        let more = all.len() == wanted;
        let objects = self.objects();
        let page = all.into_iter().skip(skip).take(limit);
        let page = page.map(|(id, path)| {
            let commit = objects.commit(id)?;
            Ok(Past { commit, path })
        });
        Ok((page.collect::<Result<_>>()?, more))
    }

    /// If a commit gave a file its name, the commit before and the name there.
    fn came_from(&self, commit: Id, path: &RepoPath) -> Result<Option<(Id, RepoPath)>> {
        let Some(parent) = self.commit(commit)?.parents.first().copied() else {
            return Ok(None);
        };
        let files = self.compare(parent, commit)?;
        let file = files.into_iter().find(|file| file.path == *path);
        Ok(file.and_then(|file| file.was).map(|was| (parent, was)))
    }

    /// Searches history, the newest first. The second value is whether there
    /// may be more: looking for changed text reads every version of every file,
    /// and is stopped after a while with what was found by then.
    pub fn seek(&self, what: &Seek) -> Result<(Vec<Commit>, bool)> {
        let mut run = self
            .run("log")
            .arg("--format=%H")
            .within(Duration::from_secs(20));
        run = run.arg("--fixed-strings");
        if !what.message.is_empty() {
            run = run.arg(joined("--grep=", &what.message));
        }
        if !what.author.is_empty() {
            run = run.arg(joined("--author=", &what.author));
        }
        run = if what.changed.is_empty() {
            run.arg("--regexp-ignore-case")
        } else {
            run.arg(joined("-S", &what.changed))
        };
        if let Some(since) = what.since {
            run = run.arg(format!("--since=@{}", since.max(0)));
        }
        if let Some(until) = what.until {
            run = run.arg(format!("--until=@{}", until.max(0)));
        }
        run = run.arg(format!("--skip={}", what.skip));
        run = run.arg(format!("--max-count={}", what.limit.saturating_add(1)));
        run = run.args(what.from.iter().map(Id::to_string)).arg("--");
        if let Some(path) = what.path.as_ref().filter(|p| !p.is_top()) {
            run = run.arg(path.as_arg());
        }
        if what.from.is_empty() {
            return Ok((Vec::new(), false));
        }

        let mut stream = std::io::BufReader::new(run.stream()?);
        let (mut found, mut line) = (Vec::new(), String::new());
        while matches!(std::io::BufRead::read_line(&mut stream, &mut line), Ok(1..)) {
            // The last line can be cut short when the time is up.
            if line.ends_with('\n') {
                found.push(line.trim().parse::<Id>()?);
            }
            line.clear();
        }
        let stopped = match stream.into_inner().finish() {
            Err(Error::TookTooLong { .. }) => true,
            over => over.map(|_| false)?,
        };
        let more = stopped || found.len() > what.limit;
        found.truncate(what.limit);
        let objects = self.objects();
        let commits = found.into_iter().map(|id| objects.commit(id));
        Ok((commits.collect::<Result<_>>()?, more))
    }

    /// How many commits `tip` has that `base` does not, and the other way
    /// around.
    pub fn distance(&self, base: Id, tip: Id) -> Result<(u64, u64)> {
        let run = self.run("rev-list").args(["--left-right", "--count"]);
        let out = run.arg(format!("{base}...{tip}")).output()?;
        let mut counts = word(&out).split_whitespace().map(|n| n.parse().ok());
        match (counts.next().flatten(), counts.next().flatten()) {
            (Some(behind), Some(ahead)) => Ok((ahead, behind)),
            _ => Err(Error::damaged("Git did not count")),
        }
    }

    /// The newest commit that both have, which is where they split.
    pub fn split(&self, a: Id, b: Id) -> Result<Option<Id>> {
        let run = self.run("merge-base").accepts(&[0, 1]);
        let (code, out) = run.args([a.to_string(), b.to_string()]).answer()?;
        (code == 0).then(|| word(&out).parse()).transpose()
    }

    /// Whether `old` is part of the history of `new`. If it is, moving a branch
    /// from one to the other loses nothing.
    pub fn is_part_of(&self, old: Id, new: Id) -> Result<bool> {
        let run = self.run("merge-base").accepts(&[0, 1]).arg("--is-ancestor");
        let (code, _) = run.args([old.to_string(), new.to_string()]).answer()?;
        Ok(code == 0)
    }
}
