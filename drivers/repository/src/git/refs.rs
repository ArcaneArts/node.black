//! Branches and tags.

use super::commits::Headed;
use super::{Commit, Error, Id, Person, Repo, Result, disk, run};
use gix_object::Kind;
use gix_object::bstr::ByteSlice;
use gix_ref::FullName;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

const HEADS: &str = "refs/heads/";
const TAGS: &str = "refs/tags/";

/// One branch or tag that changes: what a push asks for, what happened, and
/// what to change by hand. Turned around, it undoes itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RefChange {
    /// The full name, such as `refs/heads/main` or `refs/tags/v1`.
    pub name: String,
    /// Where it pointed, or `None` if it did not exist. The change only happens
    /// if this is still so.
    pub old: Option<Id>,
    /// Where it will point, or `None` to remove it.
    pub new: Option<Id>,
}

impl RefChange {
    /// A change to a branch, by its short name.
    pub fn branch(name: &str, old: Option<Id>, new: Option<Id>) -> Self {
        let name = format!("{HEADS}{name}");
        Self { name, old, new }
    }
    /// A change to a tag, by its short name.
    pub fn tag(name: &str, old: Option<Id>, new: Option<Id>) -> Self {
        let name = format!("{TAGS}{name}");
        Self { name, old, new }
    }
    /// The short name, if this is a branch.
    pub fn branch_name(&self) -> Option<&str> {
        self.name.strip_prefix(HEADS)
    }
    /// The short name, if this is a tag.
    pub fn tag_name(&self) -> Option<&str> {
        self.name.strip_prefix(TAGS)
    }
    /// The change that takes this one back.
    pub fn undone(&self) -> Self {
        Self {
            name: self.name.clone(),
            old: self.new,
            new: self.old,
        }
    }
}

/// One time a branch or tag moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    /// Where it was.
    pub old: Option<Id>,
    /// Where it went.
    pub new: Option<Id>,
    /// Who did it, as [`used_by`](Repo::used_by) said. `None` if it said nothing,
    /// or if somebody moved it with a Git of their own, right in the folder.
    pub by: Option<String>,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The reason that was given.
    pub why: String,
    /// Whether a job of a workflow did it for them, see
    /// [`by_job`](Repo::by_job).
    pub by_job: bool,
}

/// A branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    /// Its short name, such as `main`.
    pub name: String,
    /// Its newest commit.
    pub commit: Commit,
    /// Whether people start on this one.
    pub default: bool,
    /// Commits it has that the other one does not, if there was one to compare
    /// with.
    pub ahead: Option<u64>,
    /// Commits the other one has that it does not.
    pub behind: Option<u64>,
}

/// Which branches to list. The one that changed last comes first.
#[derive(Debug, Clone, Default)]
pub struct Branches {
    /// What to count ahead and behind against.
    pub against: Option<Id>,
    /// Only names with this in them. Capital letters do not matter.
    pub named: String,
    /// How many to skip.
    pub skip: usize,
    /// How many at most.
    pub limit: usize,
}

/// A tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    /// Its short name, such as `v1.0`.
    pub name: String,
    /// What it points to: the tag itself if it has a message, or else the
    /// commit.
    pub id: Id,
    /// The commit it marks. Git also allows tags on other things.
    pub commit: Option<Commit>,
    /// Who made it and when, if it has a message.
    pub by: Option<Person>,
    /// Its message.
    pub message: Option<String>,
}

impl Repo {
    /// The names that were put together in one file. Opened anew for every
    /// question, so what one thread remembers cannot mislead another.
    fn packed(&self) -> Result<Option<gix_ref::packed::Buffer>> {
        let store = gix_ref::file::Store::at(self.folder.clone(), gix_hash::Kind::Sha1);
        store.open_packed_buffer().map_err(Error::damaged)
    }

    /// What a name has in a file of its own. `None` if there is no such file.
    fn loose(&self, name: &str) -> Result<Option<Target>> {
        use std::io::ErrorKind::{IsADirectory, NotADirectory, NotFound};
        let file = self.folder.join(name);
        let text = match std::fs::read(&file) {
            Err(e) if matches!(e.kind(), NotFound | IsADirectory | NotADirectory) => {
                return Ok(None);
            }
            text => text.map_err(|e| Error::disk(&file, &e))?,
        };
        let text = run::word(&text);
        Ok(Some(match text.strip_prefix("ref:") {
            Some(name) => Target::Name(name.trim().to_owned()),
            None => {
                let id = text.parse();
                Target::Id(id.map_err(|_| Error::damaged(format!("{name} is unreadable")))?)
            }
        }))
    }

    /// The branch people start on. It may not exist yet, as in an empty
    /// repository.
    pub fn default_branch(&self) -> Result<String> {
        match self.loose("HEAD")? {
            Some(Target::Name(name)) => Ok(name.strip_prefix(HEADS).unwrap_or(&name).to_owned()),
            _ => Err(Error::damaged("HEAD is not a branch")),
        }
    }

    /// Chooses the branch people start on.
    pub fn set_default_branch(&self, name: &str) -> Result<()> {
        let full = full_name(&format!("{HEADS}{name}"))?;
        self.run("symbolic-ref").args(["HEAD", &full]).output()?;
        disk::flush(&self.folder)
    }

    /// The newest commit of a branch, if there is such a branch.
    pub fn branch(&self, name: &str) -> Result<Option<Id>> {
        self.pointer(&format!("{HEADS}{name}"))
    }

    /// Where a ref with this full name points.
    pub fn pointer(&self, full: &str) -> Result<Option<Id>> {
        let mut name = full.to_owned();
        // A ref can point to another by name. Nobody nests these.
        for _ in 0..5 {
            let Ok(valid) = FullName::try_from(name.as_str()) else {
                return Ok(None);
            };
            // Git moves names from their own files into the packed one, and
            // removes the file last. So first look there, then in the packed
            // one, and then once more in case it moved back.
            let mut found = self.loose(&name)?;
            if found.is_none()
                && let Some(packed) = self.packed()?
                && let Some(line) = packed.try_find(valid.as_ref()).map_err(Error::damaged)?
            {
                found = Some(Target::Id(Id(line.target())));
            }
            if found.is_none() {
                found = self.loose(&name)?;
            }
            match found {
                Some(Target::Id(id)) => return Ok(Some(id)),
                Some(Target::Name(next)) => name = next,
                None => return Ok(None),
            }
        }
        Err(Error::damaged(format!("{full} points in a circle")))
    }

    /// Finds the commit someone means: a branch, a tag, a full name such as
    /// `refs/heads/main`, `HEAD`, or an ID of at least four letters. If a branch
    /// and a tag have the same name, it is the branch.
    pub fn find(&self, name: &str) -> Result<Id> {
        let nothing = || Error::not_found(if name.is_empty() { "nothing" } else { name });
        let mut found = match name {
            "HEAD" => self.branch(&self.default_branch()?)?,
            _ if name.starts_with("refs/") => self.pointer(name)?,
            _ => None,
        };
        for kind in [HEADS, TAGS] {
            if found.is_none() {
                found = self.pointer(&format!("{kind}{name}"))?;
            }
        }
        let objects = self.objects();
        let id = match found {
            Some(id) => id,
            None => {
                let part = gix_hash::Prefix::from_hex(name).map_err(|_| nothing())?;
                match objects
                    .0
                    .lookup_prefix(part, None)
                    .map_err(Error::damaged)?
                {
                    Some(Ok(id)) => Id(id),
                    Some(Err(())) => {
                        return Err(Error::bad(name, "is the start of more than one ID"));
                    }
                    None => return Err(nothing()),
                }
            }
        };
        let id = objects.peel(id)?;
        match objects.header(id)?.0 {
            Kind::Commit => Ok(id),
            other => Err(Error::bad(name, format!("is a {other}, not a commit"))),
        }
    }

    /// Lists branches. The second value is whether there are more.
    pub fn branches(&self, which: &Branches) -> Result<(Vec<Branch>, bool)> {
        let objects = self.objects();
        let default = self.default_branch()?;
        let named = which.named.to_lowercase();
        let mut all = Vec::new();
        for (name, id) in self.names(HEADS)? {
            if name.to_lowercase().contains(&named) {
                all.push((name, objects.commit(id)?));
            }
        }
        all.sort_by(|(a, x), (b, y)| y.committer.time.cmp(&x.committer.time).then(a.cmp(b)));
        let more = all.len() > which.skip.saturating_add(which.limit);
        let page = all.into_iter().skip(which.skip).take(which.limit);
        let mut page: Vec<_> = page
            .map(|(name, commit)| Branch {
                default: name == default,
                name,
                commit,
                ahead: None,
                behind: None,
            })
            .collect();
        if let Some(against) = which.against
            && !page.is_empty()
        {
            self.count_against(against, &mut page)?;
        }
        Ok((page, more))
    }

    /// All in one go, because one walk through history can answer for many
    /// branches.
    fn count_against(&self, against: Id, page: &mut [Branch]) -> Result<()> {
        let format = format!("--format=%(refname)%00%(ahead-behind:{against})");
        let mut ask = self.run("for-each-ref").needs(2, 41).arg(format);
        ask = ask.args(page.iter().map(|b| format!("{HEADS}{}", b.name)));
        let out = ask.output()?;
        for line in out.lines() {
            let mut pieces = run::Pieces::of(line);
            let name = pieces
                .need()?
                .strip_prefix(HEADS.as_bytes())
                .unwrap_or_default();
            let mut counts = run::word(pieces.need()?).split(' ').map(|n| n.parse().ok());
            if let Some(branch) = page.iter_mut().find(|b| b.name.as_bytes() == name) {
                branch.ahead = counts.next().flatten();
                branch.behind = counts.next().flatten();
            }
        }
        Ok(())
    }

    /// Every tag, the newest first.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let objects = self.objects();
        let mut all = Vec::new();
        for (name, id) in self.names(TAGS)? {
            let target = objects.peel(id)?;
            let commit = match objects.header(target)?.0 {
                Kind::Commit => Some(objects.commit(target)?),
                _ => None,
            };
            let (mut by, mut message) = (None, None);
            if target != id {
                let data = objects.expect(id, Kind::Tag, super::tree::TEXT_LIMIT)?;
                let tag = Headed::read(&data);
                by = tag.get("tagger").map(|t| Person::read(t, None));
                // A signature sits at the end of the message.
                let text = tag.message.to_str_lossy();
                let text = text.split("-----BEGIN ").next().unwrap_or_default();
                message = Some(text.trim_end().to_owned());
            }
            all.push(Tag {
                name,
                id,
                commit,
                by,
                message,
            });
        }
        let when = |tag: &Tag| {
            let commit = tag.commit.as_ref().map(|c| c.committer.time);
            tag.by.as_ref().map(|b| b.time).or(commit)
        };
        all.sort_by(|a, b| when(b).cmp(&when(a)).then(b.name.cmp(&a.name)));
        Ok(all)
    }

    /// The short names below a prefix, and what each points to. A name that is
    /// not Unicode has no place in a screen or an address, and is left out.
    ///
    /// Others may change them at the same time. Whatever stays the same is
    /// always listed.
    fn names(&self, prefix: &str) -> Result<Vec<(String, Id)>> {
        let mut loose = Vec::new();
        self.walk(&self.folder.join(prefix), &mut |path, about| {
            let inside = path.strip_prefix(&self.folder).ok();
            let names = inside
                .into_iter()
                .flat_map(|p| p.iter())
                .map(|n| n.to_str());
            if let Some(names) = names.collect::<Option<Vec<_>>>()
                && about.is_file()
                && !names.last().is_some_and(|name| name.ends_with(".lock"))
            {
                loose.push(names.join("/"));
            }
            Ok(true)
        })?;
        // After looking for files, for the reason above.
        let mut all = BTreeMap::new();
        if let Some(packed) = self.packed()? {
            let lines = packed
                .iter_prefixed(prefix.into())
                .map_err(Error::damaged)?;
            for line in lines {
                let line = line.map_err(Error::damaged)?;
                if let Ok(name) = line.name.as_bstr().to_str() {
                    all.insert(name.to_owned(), Id(line.target()));
                }
            }
        }
        for name in loose {
            // One that cannot be read must not hide the others. `check` has it.
            if let Ok(Some(id)) = self.pointer(&name) {
                all.insert(name, id);
            }
        }
        let short = |name: &str| name.strip_prefix(prefix).map(str::to_owned);
        Ok(all
            .into_iter()
            .filter_map(|(name, id)| Some((short(&name)?, id)))
            .collect())
    }

    /// Every branch and tag by its full name, and what it points to.
    pub fn refs(&self) -> Result<BTreeMap<String, Id>> {
        let mut all = BTreeMap::new();
        for prefix in [HEADS, TAGS] {
            let names = self.names(prefix)?.into_iter();
            all.extend(names.map(|(name, id)| (format!("{prefix}{name}"), id)));
        }
        Ok(all)
    }

    /// How a branch or tag got from `since` to where it is, the latest move at
    /// the end. Everything Git remembers if it was never at `since`, and nothing
    /// for one that is gone.
    pub fn moves(&self, full: &str, since: Option<Id>) -> Result<Vec<Move>> {
        let name = full_name(full)?;
        let file = self.folder.join("logs").join(name);
        let text = match std::fs::read(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            text => text.map_err(|e| Error::disk(&file, &e))?,
        };
        let mut moves = Vec::new();
        for line in text.lines().rev() {
            // Two IDs, a person, and then why.
            let (about, why) = line.split_once_str(b"\t").unwrap_or((line, b""));
            let (Some(old), Some(new)) = (about.get(..40), about.get(41..81)) else {
                continue;
            };
            let (old, new) = (Id::from_git(old)?, Id::from_git(new)?);
            if new.is_some() && new == since {
                break;
            }
            let person = Person::read(about.get(82..).unwrap_or_default(), None);
            moves.push(Move {
                old,
                new,
                by_job: person.name == run::JOB,
                by: ([run::US, run::JOB].contains(&&*person.name) && person.email != run::NOBODY)
                    .then_some(person.email),
                time: person.time,
                why: why.to_str_lossy().into_owned(),
            });
        }
        moves.reverse();
        Ok(moves)
    }

    /// Every name there is, to compare new ones with.
    pub(super) fn known(&self) -> Result<Known> {
        let mut known = Known::default();
        for (name, _) in self.names("refs/")? {
            known.add(&format!("refs/{name}"));
        }
        Ok(known)
    }

    /// Makes, moves and removes branches and tags. Either all of it happens or
    /// nothing, and nothing happens if one of them is not where `old` says.
    /// When this returns, it is on disk.
    pub fn change(&self, changes: &[RefChange], why: &str) -> Result<()> {
        let (mut input, mut known) = (Vec::new(), self.known()?);
        for change in changes {
            let name = full_name(&change.name)?;
            if let Some(by) = known.alike(&name) {
                return Err(Error::Taken { name, by });
            }
            known.add(&name);
            let (old, new) = (Id::or_zeros(change.old), Id::or_zeros(change.new));
            let line = match (change.old, change.new) {
                (None, None) => {
                    return Err(Error::bad(name, "has to exist before or after"));
                }
                (Some(_), None) => format!("delete {name}\0{old}\0"),
                _ => format!("update {name}\0{new}\0{old}\0"),
            };
            input.extend(line.into_bytes());
        }
        if input.is_empty() {
            return Ok(());
        }
        // Nearly without a time limit. Git moves many names one after the other,
        // and stopping it in the middle would leave half of them moved.
        let run = self.run("update-ref").within(run::LONG).args([
            "--create-reflog",
            "-m",
            why,
            "-z",
            "--stdin",
        ]);
        match run.input(input).output() {
            Ok(_) => self.flush_refs(changes),
            Err(e @ Error::Git { .. }) => Err(self.why_not(changes)?.unwrap_or(e)),
            Err(e) => Err(e),
        }
    }

    /// Looks for what stood in the way of a change that failed.
    fn why_not(&self, changes: &[RefChange]) -> Result<Option<Error>> {
        for change in changes {
            let now = self.pointer(&change.name)?;
            if now != change.old {
                let name = change.name.clone();
                return Ok(Some(match (change.old, now) {
                    (None, Some(_)) => Error::Taken {
                        by: name.clone(),
                        name,
                    },
                    _ => Error::Changed { name, now },
                }));
            }
        }
        for change in changes.iter().filter(|c| c.old.is_none()) {
            let inside = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
            for prefix in [HEADS, TAGS] {
                for (short, _) in self.names(prefix)? {
                    let by = format!("{prefix}{short}");
                    if inside(&by, &change.name) || inside(&change.name, &by) {
                        let name = change.name.clone();
                        return Ok(Some(Error::Taken { name, by }));
                    }
                }
            }
        }
        Ok(None)
    }

    pub(super) fn flush_refs(&self, changes: &[RefChange]) -> Result<()> {
        let files = changes.iter().map(|c| self.folder.join(&c.name));
        disk::flush_names(&self.folder, files)
    }

    /// Makes a tag. With a message it is a thing of its own, with a time and a
    /// name on it. Gives what the tag points to.
    pub fn tag(&self, name: &str, on: Id, message: Option<&str>, by: &Person) -> Result<Id> {
        let change = |id| RefChange::tag(name, None, Some(id));
        full_name(&change(on).name)?;
        let kind = self.objects().header(on)?.0;
        let id = match message {
            None => on,
            Some(message) => {
                let scratch = self.scratch()?;
                let by = by.written();
                let message = super::commits::tidy_message(message);
                let text =
                    format!("object {on}\ntype {kind}\ntag {name}\ntagger {by}\n\n{message}");
                let id = scratch.write(Kind::Tag, text.as_bytes())?;
                scratch.keep()?;
                id
            }
        };
        self.change(&[change(id)], "tag")?;
        Ok(id)
    }
}

/// What a name leads to: something, or another name.
enum Target {
    Id(Id),
    Name(String),
}

/// Names that exist, to find those that are almost the same.
///
/// On the disks of most Macs and Windows computers, `main` and `MAIN` are one
/// file, and so are two ways to write `é`. A push to `MAIN` would then move
/// `main`, and whoever decides about pushes would only hear of `MAIN`. So a name
/// like that is refused, on every computer, because a repository can move.
#[derive(Default)]
pub(super) struct Known {
    exact: HashSet<String>,
    folded: HashMap<String, String>,
}

impl Known {
    /// Every folder on the way counts too: `Fix/a` is a problem next to
    /// `fix/b`.
    fn parts(name: &str) -> impl Iterator<Item = &str> {
        name.match_indices('/')
            .map(|(at, _)| &name[..at])
            .chain([name])
    }

    fn fold(name: &str) -> String {
        // Twice, because an accent and its letter can change places when the
        // case does.
        let big: String = name
            .nfc()
            .collect::<String>()
            .to_uppercase()
            .nfc()
            .collect();
        big.to_lowercase().nfc().collect()
    }

    pub fn add(&mut self, name: &str) {
        for part in Self::parts(name) {
            if self.exact.insert(part.to_owned()) {
                self.folded
                    .entry(Self::fold(part))
                    .or_insert_with(|| part.to_owned());
            }
        }
    }

    /// The name that is almost the same as this one, if this one does not exist
    /// itself.
    pub fn alike(&self, name: &str) -> Option<String> {
        let new = Self::parts(name).find(|part| !self.exact.contains(*part))?;
        self.folded.get(&Self::fold(new)).cloned()
    }
}

/// Checks a full name the way Git does.
pub(super) fn full_name(name: &str) -> Result<String> {
    let short = name
        .strip_prefix(HEADS)
        .or(name.strip_prefix(TAGS))
        .unwrap_or(name);
    let fine = name.starts_with("refs/") && !short.starts_with('-') && short != "HEAD";
    match FullName::try_from(name) {
        Ok(_) if fine => Ok(name.to_owned()),
        _ => Err(Error::bad(short, "cannot be the name of a branch or tag")),
    }
}
