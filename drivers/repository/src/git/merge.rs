//! Bringing two branches together without a working folder.

use super::commits::tidy_message;
use super::compare::is_binary;
use super::objects::Objects;
use super::run::{Pieces, word};
use super::scratch::Scratch;
use super::{Commit, Edit, EntryKind, Error, Id, Person, RefChange, Repo, RepoPath, Result};
use gix_object::bstr::ByteSlice;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Files bigger than this are not taken apart when they are in conflict.
const PARTS_LIMIT: u64 = 2 * 1024 * 1024;

/// How to bring a branch in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// A commit with both as its parents. Everything stays the way it was.
    Merge,
    /// One new commit with everything in it.
    Squash,
    /// Each commit again, one after the other, on top. Merges in between are
    /// left out, and so are commits that no longer change anything.
    Rebase,
}

/// A merge to make.
#[derive(Debug, Clone)]
pub struct Merge<'a> {
    /// The branch that gets the changes.
    pub into: &'a str,
    /// Its newest commit, as people saw it. If it has moved on, nothing
    /// happens.
    pub seen: Id,
    /// The newest commit of what comes in.
    pub from: Id,
    /// How.
    pub how: How,
    /// Whose work it is, for a merge or a squash. A rebase keeps the authors it
    /// finds.
    pub author: &'a Person,
    /// Who does it.
    pub by: &'a Person,
    /// The message. A rebase keeps the messages it finds.
    pub message: &'a str,
    /// Answers to conflicts that came up before.
    pub solved: &'a [Solved],
    /// Noted down with the move of the branch, see [`moves`](Repo::moves).
    pub why: &'a str,
}

/// The answer to a conflict: what the files should be. Every path in
/// [`Conflict::paths`] has to be in one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Solved {
    /// In a rebase, the commit where it came up. See [`Conflicts::at`].
    pub at: Option<Id>,
    /// The files.
    pub edits: Vec<Edit>,
}

/// How a merge ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Merged {
    /// The branch is at this commit now, and that is on disk.
    Done(Id),
    /// Everything was in there already.
    Nothing,
    /// Someone has to choose. Nothing changed.
    Conflicts(Conflicts),
}

/// Whether a merge would work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// It would.
    Clean,
    /// Everything is in there already.
    Nothing,
    /// Someone has to choose.
    Conflicts(Conflicts),
}

/// What someone has to choose between.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflicts {
    /// In a rebase, the commit that could not be put on top. The ones after it
    /// may have conflicts of their own.
    pub at: Option<Box<Commit>>,
    /// The files.
    pub files: Vec<Conflict>,
}

/// One conflict. Mostly about one file, but if both sides gave it another name,
/// about three.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// Every path that needs an answer.
    pub paths: Vec<RepoPath>,
    /// What Git calls it, such as `contents` or `modify/delete`.
    pub kind: String,
    /// The same in a sentence.
    pub why: String,
    /// The file where the two split.
    pub base: Option<Side>,
    /// The file on the branch that gets the changes.
    pub ours: Option<Side>,
    /// The file in what comes in.
    pub theirs: Option<Side>,
    /// For text, the file cut into what is settled and what is not.
    pub parts: Option<Vec<Part>>,
}

/// One version of a file in a conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    /// Its path.
    pub path: RepoPath,
    /// What it is.
    pub kind: EntryKind,
    /// The ID of its contents.
    pub id: Id,
}

/// A piece of a file in conflict. Put together in order, with one side chosen
/// for each choice, they are the whole file, line ends included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// Both agree on this, or only one of them changed it.
    Settled(String),
    /// Both changed this.
    Choice {
        /// What it was.
        base: String,
        /// What the branch has.
        ours: String,
        /// What comes in.
        theirs: String,
    },
}

/// What trying gave: the folder, or what is in the way.
enum Tried {
    Folder(Id),
    Conflicts(Vec<Conflict>),
}

/// What a whole merge gave, before any branch changes.
enum Planned {
    Commit(Id),
    Nothing,
    Conflicts(Conflicts),
}

impl Repo {
    /// Tries a merge, with the answers there are so far, and throws the result
    /// away.
    pub fn check_merge(&self, into: Id, from: Id, how: How, solved: &[Solved]) -> Result<Check> {
        let nobody = Person::default();
        let merge = Merge {
            into: "",
            seen: into,
            from,
            how,
            author: &nobody,
            by: &nobody,
            message: "",
            solved,
            why: "",
        };
        Ok(match self.plan(&self.scratch()?, &merge)? {
            Planned::Commit(_) => Check::Clean,
            Planned::Nothing => Check::Nothing,
            Planned::Conflicts(conflicts) => Check::Conflicts(conflicts),
        })
    }

    /// Merges, and moves the branch. Either all of it happens or nothing.
    pub fn merge(&self, merge: &Merge<'_>) -> Result<Merged> {
        let now = self.branch(merge.into)?;
        if now != Some(merge.seen) {
            let name = merge.into.into();
            return Err(Error::Changed { name, now });
        }
        let scratch = self.scratch()?;
        let commit = match self.plan(&scratch, merge)? {
            Planned::Commit(commit) => commit,
            Planned::Nothing => return Ok(Merged::Nothing),
            Planned::Conflicts(conflicts) => return Ok(Merged::Conflicts(conflicts)),
        };
        scratch.keep()?;
        let change = RefChange::branch(merge.into, Some(merge.seen), Some(commit));
        self.change(&[change], merge.why)?;
        Ok(Merged::Done(commit))
    }

    fn plan(&self, scratch: &Scratch<'_>, merge: &Merge<'_>) -> Result<Planned> {
        let (into, from) = (merge.seen, merge.from);
        let base = self.split(into, from)?.ok_or(Error::Unrelated)?;
        if base == from {
            return Ok(Planned::Nothing);
        }
        if merge.how == How::Rebase {
            return self.replay(scratch, merge, base);
        }
        let folder = match scratch.merge(None, into, from)? {
            Tried::Folder(folder) => folder,
            Tried::Conflicts(files) => {
                match scratch.solve(files, None, merge.solved, (None, into, from))? {
                    Tried::Folder(folder) => folder,
                    Tried::Conflicts(files) => {
                        return Ok(Planned::Conflicts(Conflicts { at: None, files }));
                    }
                }
            }
        };
        let parents = match merge.how {
            How::Merge => vec![into, from],
            _ if folder == scratch.objects().top(into)? => return Ok(Planned::Nothing),
            _ => vec![into],
        };
        let message = match tidy_message(merge.message).trim() {
            "" => format!("Merge {}", from.short()),
            message => message.to_owned(),
        };
        let commit = scratch.commit(folder, &parents, merge.author, merge.by, &message)?;
        Ok(Planned::Commit(commit))
    }

    /// Puts each commit on top of the last one.
    fn replay(&self, scratch: &Scratch<'_>, merge: &Merge<'_>, base: Id) -> Result<Planned> {
        let run = self
            .run("rev-list")
            .args(["--reverse", "--topo-order", "--parents"]);
        let out = run
            .args([merge.from.to_string(), format!("^{}", merge.seen)])
            .output()?;
        let mut commits = Vec::new();
        let mut straight = base == merge.seen;
        for line in out.lines() {
            let ids = line.split_str(b" ").map(|id| word(id).parse());
            let ids = ids.collect::<Result<Vec<Id>>>()?;
            straight &= ids.len() == 2;
            if let [commit, parent] = ids[..] {
                commits.push((commit, parent));
            }
        }
        if straight {
            // They are on top already.
            return Ok(Planned::Commit(merge.from));
        }
        let mut tip = merge.seen;
        for (id, parent) in commits {
            let objects = scratch.objects();
            let commit = objects.commit(id)?;
            let folder = match scratch.merge(Some(parent), tip, id)? {
                Tried::Folder(folder) => folder,
                Tried::Conflicts(files) => {
                    let sides = (Some(parent), tip, id);
                    match scratch.solve(files, Some(id), merge.solved, sides)? {
                        Tried::Folder(folder) => folder,
                        Tried::Conflicts(files) => {
                            let at = Some(Box::new(commit));
                            return Ok(Planned::Conflicts(Conflicts { at, files }));
                        }
                    }
                }
            };
            let was_empty = commit.folder == objects.commit(parent)?.folder;
            if folder == objects.top(tip)? && !was_empty {
                continue;
            }
            let (author, message) = (&commit.author, commit.message());
            tip = scratch.commit(folder, &[tip], author, merge.by, &message)?;
        }
        Ok(if tip == merge.seen {
            Planned::Nothing
        } else {
            Planned::Commit(tip)
        })
    }
}

/// The commits of a three-way merge. Without a base, Git finds one.
type Sides = (Option<Id>, Id, Id);

impl Scratch<'_> {
    fn merge_tree(&self, (base, ours, theirs): Sides) -> Result<(i32, Vec<u8>)> {
        let objects = self.objects();
        objects.few_enough(objects.top(ours)?, objects.top(theirs)?)?;
        let run = self.run("merge-tree").accepts(&[0, 1]);
        let mut run = run.args(["--write-tree", "-z", "--messages"]).needs(2, 38);
        if let Some(base) = base {
            run = run.needs(2, 40).arg(format!("--merge-base={base}"));
        }
        run.args([ours.to_string(), theirs.to_string()]).answer()
    }

    fn merge(&self, base: Option<Id>, ours: Id, theirs: Id) -> Result<Tried> {
        let (code, out) = self.merge_tree((base, ours, theirs))?;
        if code == 0 {
            let id = Pieces::of(&out).need()?;
            return Ok(Tried::Folder(word(id).parse()?));
        }
        self.describe(&out).map(Tried::Conflicts)
    }

    /// Reads the list of conflicts Git gives, and looks up what is needed to
    /// show them.
    fn describe(&self, out: &[u8]) -> Result<Vec<Conflict>> {
        let mut pieces = Pieces::of(out);
        pieces.need()?;
        let mut sides = Vec::new();
        for line in pieces.by_ref().take_while(|line| !line.is_empty()) {
            let (about, path) = line.split_once_str(b"\t").unwrap_or((line, b""));
            let mut words = about.split_str(b" ");
            let mut word = || words.next().unwrap_or_default();
            let (mode, id, stage) = (word(), word(), word());
            let side = EntryKind::from_git(mode).zip(Id::from_git(id)?);
            let path = RepoPath::from_git(path);
            if let Some((kind, id)) = side {
                sides.push((stage.to_vec(), Side { path, kind, id }));
            }
        }

        let mut all: Vec<Conflict> = Vec::new();
        while let Some(count) = pieces.next() {
            let count = word(count).parse().unwrap_or(0);
            let mut paths = Vec::new();
            for _ in 0..count {
                paths.push(RepoPath::from_git(pieces.need()?));
            }
            let kind = pieces.need()?.to_str_lossy().into_owned();
            let why = pieces.need()?.to_str_lossy().trim().to_owned();
            // The rest is about what went well.
            let Some(kind) = kind
                .strip_prefix("CONFLICT (")
                .and_then(|k| k.strip_suffix(')'))
            else {
                continue;
            };
            let why = why.split_once("): ").map_or(why.as_str(), |(_, why)| why);
            // Two things can be wrong with one file. It is still one answer.
            match all
                .iter_mut()
                .find(|c| c.paths.iter().any(|p| paths.contains(p)))
            {
                Some(known) => {
                    paths.retain(|p| !known.paths.contains(p));
                    known.paths.extend(paths);
                    if !known.why.contains(why) {
                        known.why = format!("{} {why}", known.why);
                    }
                    if kind == "binary" || known.kind != "binary" {
                        known.kind = kind.into();
                    }
                }
                None => all.push(Conflict {
                    paths,
                    kind: kind.into(),
                    why: why.into(),
                    base: None,
                    ours: None,
                    theirs: None,
                    parts: None,
                }),
            }
        }
        // Git always says why. If it ever does not, the file still counts.
        for (_, side) in &sides {
            if !all.iter().any(|c| c.paths.contains(&side.path)) {
                all.push(Conflict {
                    paths: vec![side.path.clone()],
                    kind: "other".into(),
                    why: format!("{} needs a decision", side.path),
                    base: None,
                    ours: None,
                    theirs: None,
                    parts: None,
                });
            }
        }
        let objects = self.objects();
        for conflict in &mut all {
            for (stage, side) in sides
                .iter()
                .filter(|(_, s)| conflict.paths.contains(&s.path))
            {
                let place = match &stage[..] {
                    b"1" => &mut conflict.base,
                    b"2" => &mut conflict.ours,
                    _ => &mut conflict.theirs,
                };
                place.get_or_insert_with(|| side.clone());
            }
            conflict.parts = take_apart(&objects, conflict, self)?;
        }
        Ok(all)
    }

    /// Uses the answers, if there is one for every conflict.
    fn solve(
        &self,
        conflicts: Vec<Conflict>,
        at: Option<Id>,
        solved: &[Solved],
        sides: Sides,
    ) -> Result<Tried> {
        let edits: Vec<Edit> = solved
            .iter()
            .filter(|s| s.at == at)
            .flat_map(|s| s.edits.iter().cloned())
            .collect();
        let answered = |path: &RepoPath| edits.iter().any(|e| e.path == *path);
        let open = conflicts.iter().any(|c| !c.paths.iter().all(answered));
        if open || edits.is_empty() {
            return Ok(Tried::Conflicts(conflicts));
        }
        let about = |path: &RepoPath| conflicts.iter().any(|c| c.paths.contains(path));
        if let Some(edit) = edits.iter().find(|e| !about(&e.path)) {
            let why = "is not in conflict, so it cannot be part of the answer";
            return Err(Error::bad(edit.path.to_string(), why));
        }
        let (_, out) = self.merge_tree(sides)?;
        let folder = word(Pieces::of(&out).need()?).parse()?;
        self.edit(folder, &edits).map(Tried::Folder)
    }
}

/// Cuts a text file in conflict into what is settled and what is not.
fn take_apart(
    objects: &Objects,
    conflict: &Conflict,
    scratch: &Scratch<'_>,
) -> Result<Option<Vec<Part>>> {
    let (Some(ours), Some(theirs)) = (&conflict.ours, &conflict.theirs) else {
        return Ok(None);
    };
    let mut texts = Vec::new();
    for side in [Some(ours), conflict.base.as_ref(), Some(theirs)] {
        let Some(side) = side else {
            texts.push(Vec::new());
            continue;
        };
        if !matches!(side.kind, EntryKind::File | EntryKind::Program) {
            return Ok(None);
        }
        match objects.contents(side.id, PARTS_LIMIT) {
            Ok(text) if !is_binary(&text) => texts.push(text),
            Ok(_) | Err(Error::TooBig { .. }) => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    // Longer marks than any line in the files starts with, so that a file about
    // merge conflicts is not a problem.
    let marks = texts.iter().flat_map(|text| text.lines()).map(|line| {
        let first = line.first().copied().filter(|b| b"<|=>".contains(b));
        first.map_or(0, |first| line.iter().take_while(|b| **b == first).count())
    });
    let long = marks.max().unwrap_or(0).max(6) + 1;

    let folder = tempfile::tempdir().map_err(|e| Error::disk(&std::env::temp_dir(), &e))?;
    let mut run = scratch.run("merge-file").needs(2, 35).accepts(FEW);
    run = run.args(["-p", "--zdiff3", &format!("--marker-size={long}")]);
    for (text, name) in texts.iter().zip(["ours", "base", "theirs"]) {
        let file = folder.path().join(name);
        std::fs::write(&file, text).map_err(|e| Error::disk(Path::new(name), &e))?;
        run = run.arg(file);
    }
    let (_, out) = run.answer()?;

    let marked = |line: &[u8], byte: u8| {
        let after = line.get(long).copied();
        line.len() > long
            && line[..long].iter().all(|b| *b == byte)
            && matches!(after, Some(b' ' | b'\n' | b'\r'))
    };
    let (mut parts, mut texts, mut inside) = (Vec::new(), [const { String::new() }; 3], None);
    let mut settled = String::new();
    for line in out.lines_with_terminator() {
        let next = [(b'<', 0), (b'|', 1), (b'=', 2)]
            .iter()
            .find(|(b, _)| marked(line, *b));
        if let Some((_, side)) = next {
            if *side == 0 && !settled.is_empty() {
                parts.push(Part::Settled(std::mem::take(&mut settled)));
            }
            inside = Some(*side);
        } else if marked(line, b'>') {
            let [ours, base, theirs] = std::mem::take(&mut texts);
            parts.push(Part::Choice { base, ours, theirs });
            inside = None;
        } else {
            let text = inside.map_or(&mut settled, |side| &mut texts[side]);
            text.push_str(&line.to_str_lossy());
        }
    }
    if !settled.is_empty() {
        parts.push(Part::Settled(settled));
    }
    Ok(Some(parts))
}

/// `merge-file` ends with the number of conflicts, up to 127.
const FEW: &[i32] = &{
    let mut codes = [0; 128];
    let mut at = 0;
    while at < 128 {
        codes[at] = at as i32;
        at += 1;
    }
    codes
};
