//! Bringing two branches together without a working folder.

use super::commits::tidy_message;
use super::compare::is_binary;
use super::objects::Objects;
use super::run::{Pieces, word};
use super::scratch::Scratch;
use super::{
    Commit, Content, Edit, EntryKind, Error, Id, Person, RefChange, Repo, RepoPath, Result,
};
use gix_object::bstr::ByteSlice;
use serde::{Deserialize, Serialize};
use std::ops::Range;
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
    /// The answers are about bringing `seen` into `from`, so `ours` is what
    /// comes in. The commit is the same. Not for a rebase.
    pub turned: bool,
    /// Noted down with the move of the branch, see [`moves`](Repo::moves).
    pub why: &'a str,
}

/// The answer to a conflict: what the files should be, or which side to take.
/// With files, every path in [`Conflict::paths`] has to be in one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Solved {
    /// In a rebase, the commit where it came up. See [`Conflicts::at`].
    pub at: Option<Id>,
    /// The files.
    pub edits: Vec<Edit>,
    /// A side for all of a conflict, named by any of its paths.
    pub takes: Vec<(RepoPath, Take)>,
    /// A side for every conflict that nothing else is said about.
    pub rest: Option<Take>,
}

/// What stays where both changed the same. What only one of them changed stays
/// either way, as far as it is text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// What the branch has.
    Ours,
    /// What comes in.
    Theirs,
    /// One after the other. Only for text.
    Both,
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
    /// For text, the file cut into what is settled and what is not. There is no
    /// choice in it if only the name is in conflict.
    pub parts: Option<Vec<Part>>,
}

impl Conflict {
    /// Its name without what Git put behind it, because the two sides could not
    /// both have it: `notes` for `notes~4f0c…`.
    fn plain(&self, side: &Side) -> RepoPath {
        let is_plain = |path: &&RepoPath| {
            let rest = side.path.as_bytes().strip_prefix(path.as_bytes());
            // `~` and the commit it is from.
            rest.and_then(|rest| rest.strip_prefix(b"~"))
                .and_then(|rest| rest.get(..40))
                .is_some_and(|id| id.iter().all(u8::is_ascii_hexdigit))
        };
        self.paths
            .iter()
            .find(is_plain)
            .unwrap_or(&side.path)
            .clone()
    }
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

/// What trying gave: the folder, or what is in the way. Then the folder has
/// Git's marks in its texts.
enum Tried {
    Folder(Id),
    Conflicts(Vec<Conflict>, Id),
}

/// What a whole merge gave, before any branch changes.
enum Planned {
    Commit(Id),
    Nothing,
    Conflicts(Conflicts, Id),
}

impl Repo {
    /// Tries a merge, with the answers there are so far, and throws the result
    /// away.
    pub fn check_merge(&self, into: Id, from: Id, how: How, solved: &[Solved]) -> Result<Check> {
        self.check_merge_within(into, from, how, solved, 0..usize::MAX)
    }

    /// The same, where only some of the files are cut into parts. All of them
    /// are named. Each takes a while, and there can be thousands.
    pub fn check_merge_within(
        &self,
        into: Id,
        from: Id,
        how: How,
        solved: &[Solved],
        within: Range<usize>,
    ) -> Result<Check> {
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
            turned: false,
            why: "",
        };
        let scratch = self.scratch()?;
        Ok(match self.plan(&scratch, &merge)? {
            Planned::Commit(_) => Check::Clean,
            Planned::Nothing => Check::Nothing,
            Planned::Conflicts(mut conflicts, folder) => {
                let objects = scratch.objects();
                let some = conflicts.files.iter_mut().skip(within.start);
                for conflict in some.take(within.len()) {
                    conflict.parts = take_apart(&objects, conflict, &scratch, folder)?;
                }
                Check::Conflicts(conflicts)
            }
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
            Planned::Conflicts(conflicts, _) => return Ok(Merged::Conflicts(conflicts)),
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
        let (ours, theirs) = if merge.turned {
            (from, into)
        } else {
            (into, from)
        };
        let folder = match scratch.merge(None, ours, theirs)? {
            Tried::Folder(folder) => folder,
            Tried::Conflicts(files, folder) => {
                match scratch.solve((files, folder), None, merge.solved)? {
                    Tried::Folder(folder) => folder,
                    Tried::Conflicts(files, folder) => {
                        return Ok(Planned::Conflicts(Conflicts { at: None, files }, folder));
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
                Tried::Conflicts(files, folder) => {
                    match scratch.solve((files, folder), Some(id), merge.solved)? {
                        Tried::Folder(folder) => folder,
                        Tried::Conflicts(files, folder) => {
                            let at = Some(Box::new(commit));
                            return Ok(Planned::Conflicts(Conflicts { at, files }, folder));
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
        // The marks say what it was before, too.
        let run = run.set("merge.conflictStyle", "zdiff3");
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
        let folder = word(Pieces::of(&out).need()?).parse()?;
        let conflicts = self.describe(&out, (ours, theirs))?;
        Ok(Tried::Conflicts(conflicts, folder))
    }

    /// Reads the list of conflicts Git gives, and looks up what is needed to
    /// show them.
    fn describe(&self, out: &[u8], (ours, theirs): (Id, Id)) -> Result<Vec<Conflict>> {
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
            // If both gave a file another name, Git has tried to merge it, and
            // each side it gives is the result, with its marks in it.
            let renamed = (conflict.ours.as_ref().zip(conflict.theirs.as_ref()))
                .is_some_and(|(ours, theirs)| ours.path != theirs.path);
            if renamed {
                for (side, top) in [(&mut conflict.ours, ours), (&mut conflict.theirs, theirs)] {
                    if let Some(side) = side
                        && let Some((kind, id)) = objects.at(top, &side.path)?
                    {
                        (side.kind, side.id) = (kind, id);
                    }
                }
            }
        }
        Ok(all)
    }

    /// Uses the answers, if there is one for every conflict.
    fn solve(
        &self,
        (conflicts, folder): (Vec<Conflict>, Id),
        at: Option<Id>,
        solved: &[Solved],
    ) -> Result<Tried> {
        let solved: Vec<_> = solved.iter().filter(|s| s.at == at).collect();
        if solved.is_empty() {
            return Ok(Tried::Conflicts(conflicts, folder));
        }
        let mut edits: Vec<Edit> = solved
            .iter()
            .flat_map(|s| s.edits.iter().cloned())
            .collect();
        let takes: Vec<_> = solved.iter().flat_map(|s| &s.takes).collect();
        let rest = solved.iter().find_map(|s| s.rest);
        let about = |path: &RepoPath| conflicts.iter().any(|c| c.paths.contains(path));
        let said = edits.iter().map(|e| &e.path);
        let mut said = said.chain(takes.iter().map(|(path, _)| path));
        if let Some(path) = said.find(|path| !about(path)) {
            let why = "is not in conflict, so it cannot be part of the answer";
            return Err(Error::bad(path.to_string(), why));
        }
        let mut taken = Vec::new();
        for conflict in &conflicts {
            let is_said = |path: &RepoPath| edits.iter().any(|e| e.path == *path);
            if conflict.paths.iter().all(is_said) {
                continue;
            }
            let take = takes.iter().find(|(path, _)| conflict.paths.contains(path));
            match take.map(|(_, take)| *take).or(rest) {
                Some(take) => taken.extend(self.take(conflict, take, folder)?),
                None => return Ok(Tried::Conflicts(conflicts, folder)),
            }
        }
        edits.retain(|e| !taken.iter().any(|t: &Edit| t.path == e.path));
        edits.extend(taken);
        // A folder that was in the way of a file stays.
        let objects = self.objects();
        let mut real = Vec::new();
        for edit in edits {
            let is_folder = edit.to == Content::Gone
                && matches!(
                    objects.at(folder, &edit.path)?,
                    Some((EntryKind::Folder, _))
                );
            if !is_folder {
                real.push(edit);
            }
        }
        self.edit(folder, &real).map(Tried::Folder)
    }

    /// What the files become if one side stays. `folder` is what Git made of
    /// the two.
    fn take(&self, conflict: &Conflict, take: Take, folder: Id) -> Result<Vec<Edit>> {
        let objects = self.objects();
        let side = match take {
            Take::Ours => &conflict.ours,
            _ => &conflict.theirs,
        };
        let parts = take_apart(&objects, conflict, self, folder)?;
        if take == Take::Both && parts.is_none() {
            let path = conflict.paths.first().map(ToString::to_string);
            let why = "is not text on both sides, so only one can stay";
            return Err(Error::bad(path.unwrap_or_default(), why));
        }
        let mut edits = Vec::new();
        let mut stays = None;
        if let Some(side) = side {
            // The other one goes, so its name is free, unless a folder has it.
            let plain = conflict.plain(side);
            let folder = matches!(objects.at(folder, &plain)?, Some((EntryKind::Folder, _)));
            let path = if folder { side.path.clone() } else { plain };
            let to = match parts {
                Some(parts) => Content::Bytes(chosen(&parts, take).into_bytes()),
                None => Content::Known(side.kind, side.id),
            };
            stays = Some(path.clone());
            edits.push(Edit { path, to });
        }
        let gone = conflict
            .paths
            .iter()
            .filter(|path| Some(*path) != stays.as_ref());
        edits.extend(gone.map(|path| Edit {
            path: path.clone(),
            to: Content::Gone,
        }));
        Ok(edits)
    }
}

/// The whole text, with one side in every place.
fn chosen(parts: &[Part], take: Take) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            Part::Settled(text) => out += text,
            Part::Choice { ours, theirs, .. } => {
                if take != Take::Theirs {
                    out += ours;
                }
                if take == Take::Both && !ours.is_empty() && !ours.ends_with('\n') {
                    out.push('\n');
                }
                if take != Take::Ours {
                    out += theirs;
                }
            }
        }
    }
    out
}

/// How long the marks are that Git puts around a conflict.
const MARKS: usize = 7;

/// Cuts a text file in conflict into what is settled and what is not. `folder`
/// is what Git made of the two.
fn take_apart(
    objects: &Objects,
    conflict: &Conflict,
    scratch: &Scratch<'_>,
    folder: Id,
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
            // In another alphabet's old encoding, letters would be lost on the
            // way to a screen and back.
            Ok(text) if !is_binary(&text) && std::str::from_utf8(&text).is_ok() => {
                texts.push(text);
            }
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
    let long = marks.max().unwrap_or(0).max(MARKS - 1) + 1;

    // Git has written it down already, and starting it again takes a while. A
    // file about merge conflicts needs longer marks, and one with two names was
    // merged under each of them.
    if long == MARKS && ours.path == theirs.path {
        let merged = objects.at(folder, &ours.path)?;
        let merged = merged.map(|(_, id)| objects.contents(id, 4 * PARTS_LIMIT));
        if let Some(Ok(merged)) = merged {
            let parts = cut(&merged, long, &texts);
            if parts.iter().any(|part| matches!(part, Part::Choice { .. })) {
                return Ok(Some(parts));
            }
        }
    }

    let folder = tempfile::tempdir().map_err(|e| Error::disk(&std::env::temp_dir(), &e))?;
    let mut run = scratch.run("merge-file").needs(2, 35).accepts(FEW);
    run = run.args(["-p", "--zdiff3", &format!("--marker-size={long}")]);
    for (text, name) in texts.iter().zip(["ours", "base", "theirs"]) {
        let file = folder.path().join(name);
        std::fs::write(&file, text).map_err(|e| Error::disk(Path::new(name), &e))?;
        run = run.arg(file);
    }
    let (_, merged) = run.answer()?;
    Ok(Some(cut(&merged, long, &texts)))
}

/// Cuts a merged text at its marks. `whole` is what each side has.
fn cut(merged: &[u8], long: usize, whole: &[Vec<u8>]) -> Vec<Part> {
    let marked = |line: &[u8], byte: u8| {
        let after = line.get(long).copied();
        line.len() > long
            && line[..long].iter().all(|b| *b == byte)
            && matches!(after, Some(b' ' | b'\n' | b'\r'))
    };
    let (mut parts, mut texts, mut inside) = (Vec::new(), [const { String::new() }; 3], None);
    let mut settled = String::new();
    for line in merged.lines_with_terminator() {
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
    } else if let Some(Part::Choice { base, ours, theirs }) = parts.last_mut() {
        // Before its marks, Git ends a last line that has no end.
        for (text, whole) in [ours, base, theirs].into_iter().zip(whole) {
            if !whole.is_empty() && !whole.ends_with(b"\n") && text.ends_with('\n') {
                text.truncate(text.len() - 1);
            }
        }
    }
    parts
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
