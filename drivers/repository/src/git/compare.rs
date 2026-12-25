//! What changed between two commits.

use super::objects::Objects;
use super::run::Pieces;
use super::{EntryKind, Error, Id, Repo, RepoPath, Result};
use gix_object::bstr::ByteSlice;
use gix_object::tree::Entry;
use imara_diff::{Algorithm, Diff, InternedInput, TokenSource};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// With more files than this, a rename is only noticed if the file stayed
/// exactly the same.
const RENAMES: usize = 1000;
/// More files than this are not compared, merged or put in an archive. The
/// largest projects have some hundred thousand. Ten folders in ten folders in
/// ten folders can claim any number, and take up a few hundred bytes.
const FILES: usize = 500_000;
/// Git looks at this much to decide whether a file is text.
const FIRST: usize = 8000;

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// It is new.
    Added,
    /// It is gone.
    Removed,
    /// Its contents or its mode changed.
    Changed,
    /// It has another path, and maybe other contents too.
    Renamed,
    /// It became something else, such as a file that is now a link.
    Replaced,
}

/// A file that is different.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// What happened to it.
    pub what: What,
    /// Its path now, or the last one it had.
    pub path: RepoPath,
    /// Its path before, if that was another.
    pub was: Option<RepoPath>,
    /// What it was, and the ID of its contents.
    pub old: Option<(EntryKind, Id)>,
    /// What it is now.
    pub new: Option<(EntryKind, Id)>,
    /// Lines added and removed. `None` if it is not text, or too big to count.
    pub lines: Option<(u32, u32)>,
}

/// A page of the files that differ.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Changes {
    /// The files, by path.
    pub files: Vec<FileChange>,
    /// How many there are in all.
    pub total: usize,
}

/// How much of a file to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draw {
    /// Lines to show around each change.
    pub around: u32,
    /// Stop after this many lines.
    pub lines: usize,
    /// Cut a line after this many letters. Some files are one endless line.
    pub letters: usize,
    /// Do not look at files bigger than this.
    pub bytes: u64,
    /// Ignore differences that are only spaces and tabs.
    pub ignore_spaces: bool,
}

impl Default for Draw {
    fn default() -> Self {
        Self {
            around: 3,
            lines: 2000,
            letters: 2000,
            bytes: 2 * 1024 * 1024,
            ignore_spaces: false,
        }
    }
}

/// How two versions of one file differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
    /// What there is to see.
    pub shown: Shown,
}

/// What there is to see of a difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// Lines.
    Lines {
        /// The changed places, from top to bottom.
        hunks: Vec<Hunk>,
        /// Whether there is more than was drawn.
        more: bool,
    },
    /// At least one side is not text.
    Binary,
    /// At least one side is bigger than [`Draw::bytes`].
    TooBig,
}

/// One changed place, with a few lines around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    /// The first line in the old version, counted from one.
    pub old: u32,
    /// The first line in the new version.
    pub new: u32,
    /// The line above that says where this is, such as the start of a function.
    pub heading: String,
    /// The lines.
    pub lines: Vec<Line>,
}

/// What a line in a [`Hunk`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    /// It is in both.
    Same,
    /// It is only in the new version.
    Added,
    /// It is only in the old version.
    Removed,
}

/// One line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Which side it is on.
    pub kind: LineKind,
    /// Its number in the old version.
    pub old: Option<u32>,
    /// Its number in the new version.
    pub new: Option<u32>,
    /// Its text, without the line end.
    pub text: String,
    /// Whether the text was cut off.
    pub cut: bool,
    /// Whether the file ends here without a line end.
    pub open: bool,
}

/// Lines of a file, as something to compare.
struct Lines<'a> {
    text: &'a [u8],
    ignore_spaces: bool,
}

/// A line, equal to others by `key`.
#[derive(Clone, Copy)]
struct Cut<'a> {
    whole: &'a [u8],
    ignore_spaces: bool,
}

impl Cut<'_> {
    fn key(&self) -> impl Iterator<Item = u8> + '_ {
        let skip = |b: &u8| self.ignore_spaces && b.is_ascii_whitespace();
        self.whole.iter().copied().filter(move |b| !skip(b))
    }
}

impl PartialEq for Cut<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key().eq(other.key())
    }
}
impl Eq for Cut<'_> {}
impl std::hash::Hash for Cut<'_> {
    fn hash<H: std::hash::Hasher>(&self, to: &mut H) {
        self.key().for_each(|byte| to.write_u8(byte));
        to.write_u8(0xff);
    }
}
impl AsRef<[u8]> for Cut<'_> {
    fn as_ref(&self) -> &[u8] {
        self.whole
    }
}

impl<'a> TokenSource for Lines<'a> {
    type Token = Cut<'a>;
    type Tokenizer = Box<dyn Iterator<Item = Cut<'a>> + 'a>;
    fn tokenize(&self) -> Self::Tokenizer {
        let ignore_spaces = self.ignore_spaces;
        Box::new(self.text.lines_with_terminator().map(move |whole| Cut {
            whole,
            ignore_spaces,
        }))
    }
    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.text.len() / 40).unwrap_or(u32::MAX)
    }
}

fn compare<'a>(
    old: &'a [u8],
    new: &'a [u8],
    ignore_spaces: bool,
) -> (InternedInput<Cut<'a>>, Diff) {
    let lines = |text| Lines {
        text,
        ignore_spaces,
    };
    let input = InternedInput::new(lines(old), lines(new));
    // The one Git uses unless told otherwise.
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    (input, diff)
}

pub(super) fn is_binary(text: &[u8]) -> bool {
    text[..text.len().min(FIRST)].contains(&0)
}

/// The same folder on both sides, or on one of them.
type Both = (Option<Id>, Option<Id>);

/// A folder that is being counted.
struct Counting {
    both: Both,
    /// What differs directly in it, and in the folders that were counted.
    count: usize,
    /// The folders that are left.
    left: Vec<Both>,
}

impl Objects {
    /// Counts what differs between two folders, and is an error if that is too
    /// much. Git finds all of it before it says a word, and holds it in memory
    /// until then.
    pub fn few_enough(&self, from: Id, to: Id) -> Result<()> {
        let many = || {
            let why = format!("is about more than {FILES} files, which is too many");
            Err(Error::bad("this", why))
        };
        // Each pair is read once, however many places it is in.
        let mut known: HashMap<Both, usize> = HashMap::new();
        let mut read = 0;
        // A list and not a function that calls itself, since folders can be in
        // each other as deep as somebody likes.
        let mut open = vec![self.differing((Some(from), Some(to)), &mut read)?];
        while let Some(now) = open.last_mut() {
            if now.count > FILES || read > FILES {
                return many();
            }
            let Some(next) = now.left.pop() else {
                known.insert(now.both, now.count);
                let count = now.count;
                open.pop();
                if let Some(above) = open.last_mut() {
                    above.count += count;
                }
                continue;
            };
            match known.get(&next) {
                Some(count) => now.count += count,
                None => open.push(self.differing(next, &mut read)?),
            }
        }
        Ok(())
    }

    /// Reads one folder on both sides. `read` counts how much that was, because
    /// long lists are work also if hardly anything differs.
    fn differing(&self, both: Both, read: &mut usize) -> Result<Counting> {
        let list = |id: Option<Id>| id.map_or(Ok(Vec::new()), |id| self.entries(id));
        let (old, new) = (list(both.0)?, list(both.1)?);
        *read += 1 + (old.len() + new.len()) / 100;
        let folder = |entry: &Entry| entry.mode.is_tree().then_some(Id(entry.oid));
        let (mut count, mut left) = (0, Vec::new());
        let mut differs = |old: Option<&Entry>, new: Option<&Entry>| {
            count += 1;
            let inside = (old.and_then(folder), new.and_then(folder));
            if inside != (None, None) {
                left.push(inside);
            }
        };
        let named = |entry: Entry| (entry.filename.clone(), entry);
        let mut old: HashMap<_, _> = old.into_iter().map(named).collect();
        for entry in &new {
            match old.remove(&entry.filename) {
                Some(same) if same.oid == entry.oid && same.mode == entry.mode => {}
                before => differs(before.as_ref(), Some(entry)),
            }
        }
        old.values().for_each(|entry| differs(Some(entry), None));
        Ok(Counting { both, count, left })
    }
}

impl Repo {
    /// The files that differ between two commits. `from` is `None` for the
    /// first commit, where everything is new. To see what a branch did since it
    /// split, start from [`split`](Repo::split).
    pub fn changes(&self, from: Option<Id>, to: Id, skip: usize, limit: usize) -> Result<Changes> {
        let all = self.compare(from.unwrap_or(Id::empty_folder()), to)?;
        let total = all.len();
        let mut files: Vec<_> = all.into_iter().skip(skip).take(limit).collect();
        for file in &mut files {
            file.lines = self.count(file)?;
        }
        Ok(Changes { files, total })
    }

    /// Every file that differs, without counting lines.
    pub(super) fn compare(&self, from: Id, to: Id) -> Result<Vec<FileChange>> {
        let objects = self.objects();
        let (from, to) = (objects.top(from)?, objects.top(to)?);
        objects.few_enough(from, to)?;
        let run = self
            .run("diff-tree")
            .args(["-r", "-z", "--raw", "--no-abbrev", "-M"]);
        let run = run.arg(format!("-l{RENAMES}"));
        let out = run.args([from.to_string(), to.to_string()]).output()?;
        let mut pieces = Pieces::of(&out);
        let mut all = Vec::new();
        while let Some(head) = pieces.next() {
            let mut words = head.trim_start_with(|c| c == ':').split_str(b" ");
            let mut word = || words.next().unwrap_or_default();
            let (old_mode, new_mode, old, new, how) = (word(), word(), word(), word(), word());
            let side =
                |mode, id| -> Result<_> { Ok(EntryKind::from_git(mode).zip(Id::from_git(id)?)) };
            let first = RepoPath::from_git(pieces.need()?);
            let (what, path, was) = match how.first() {
                Some(b'A') => (What::Added, first, None),
                Some(b'D') => (What::Removed, first, None),
                Some(b'T') => (What::Replaced, first, None),
                Some(b'R') => (
                    What::Renamed,
                    RepoPath::from_git(pieces.need()?),
                    Some(first),
                ),
                _ => (What::Changed, first, None),
            };
            all.push(FileChange {
                what,
                path,
                was,
                old: side(old_mode, old)?,
                new: side(new_mode, new)?,
                lines: None,
            });
        }
        Ok(all)
    }

    fn count(&self, file: &FileChange) -> Result<Option<(u32, u32)>> {
        let draw = Draw {
            lines: 0,
            ..Draw::default()
        };
        let diff = self.diff(contents(file.old), contents(file.new), &draw)?;
        let text = matches!(diff.shown, Shown::Lines { .. });
        Ok(text.then_some((diff.added, diff.removed)))
    }

    /// How two versions of a file differ, line by line. `None` is a file that
    /// is not there. The IDs are those of the contents, so any two versions can
    /// be compared.
    pub fn diff(&self, old: Option<Id>, new: Option<Id>, draw: &Draw) -> Result<FileDiff> {
        let nothing = |shown| FileDiff {
            added: 0,
            removed: 0,
            shown,
        };
        let objects = self.objects();
        let mut sides = [Vec::new(), Vec::new()];
        for (side, id) in sides.iter_mut().zip([old, new]) {
            match id.map(|id| objects.contents(id, draw.bytes)).transpose() {
                Ok(text) => *side = text.unwrap_or_default(),
                Err(Error::TooBig { .. }) => return Ok(nothing(Shown::TooBig)),
                Err(e) => return Err(e),
            }
        }
        let [old, new] = &sides;
        if is_binary(old) || is_binary(new) {
            return Ok(nothing(Shown::Binary));
        }
        let (input, diff) = compare(old, new, draw.ignore_spaces);
        let (hunks, more) = draw_hunks(&input, &diff, draw);
        Ok(FileDiff {
            added: diff.count_additions(),
            removed: diff.count_removals(),
            shown: Shown::Lines { hunks, more },
        })
    }

    /// Where a file of one commit is in another, and where some of its lines are
    /// there. `None` if the file is gone, or is not one that can be compared.
    pub fn follow_file(
        &self,
        from: Id,
        to: Id,
        path: &RepoPath,
        lines: &[u32],
    ) -> Result<Option<(RepoPath, Vec<Option<u32>>)>> {
        let same = |id: Id, path: &RepoPath| match self.entry(id, path) {
            Ok(entry) => Ok(entry.kind.has_contents().then_some(entry.id)),
            Err(Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        };
        let Some(old) = same(from, path)? else {
            return Ok(None);
        };
        let (path, new) = match same(to, path)? {
            Some(new) => (path.clone(), new),
            None => {
                let files = self.compare(from, to)?.into_iter();
                let moved = files
                    .filter(|f| f.was.as_ref() == Some(path))
                    .find_map(|f| {
                        let new = contents(f.new)?;
                        Some((f.path, new))
                    });
                match moved {
                    Some(moved) => moved,
                    None => return Ok(None),
                }
            }
        };
        match self.follow(old, new, lines) {
            Err(Error::TooBig { .. }) => Ok(None),
            lines => Ok(Some((path, lines?))),
        }
    }

    /// Where lines of an old version are in a new one, counted from one. `None`
    /// for a line that was removed or changed. This is how a comment follows
    /// the code it is about.
    pub fn follow(&self, old: Id, new: Id, lines: &[u32]) -> Result<Vec<Option<u32>>> {
        let objects = self.objects();
        let limit = Draw::default().bytes;
        let (old, new) = (objects.contents(old, limit)?, objects.contents(new, limit)?);
        let (input, diff) = compare(&old, &new, false);
        let find = |line: u32| {
            let at = line
                .checked_sub(1)
                .filter(|at| (*at as usize) < input.before.len())?;
            let mut moved = i64::from(at);
            for hunk in diff.hunks().take_while(|h| h.before.start <= at) {
                if hunk.before.contains(&at) {
                    return None;
                }
                moved += i64::from(hunk.after.end - hunk.after.start);
                moved -= i64::from(hunk.before.end - hunk.before.start);
            }
            u32::try_from(moved + 1).ok()
        };
        Ok(lines.iter().map(|line| find(*line)).collect())
    }
}

/// The ID of contents that are here.
fn contents(side: Option<(EntryKind, Id)>) -> Option<Id> {
    side.filter(|(kind, _)| kind.has_contents())
        .map(|(_, id)| id)
}

fn draw_hunks(input: &InternedInput<Cut<'_>>, diff: &Diff, draw: &Draw) -> (Vec<Hunk>, bool) {
    let old_lines = u32::try_from(input.before.len()).unwrap_or(u32::MAX);
    let mut left = draw.lines;
    let (mut hunks, mut more) = (Vec::new(), false);
    let mut changes = diff.hunks().peekable();
    while let Some(first) = changes.next() {
        if left == 0 {
            more = true;
            break;
        }
        // Changes that are close together are drawn as one.
        let mut group = vec![first];
        while let Some(next) = changes.peek()
            && next.before.start - group[group.len() - 1].before.end
                <= draw.around.saturating_mul(2)
        {
            group.extend(changes.next());
        }
        let start = group[0].before.start.saturating_sub(draw.around);
        let above = group[0].before.start - start;
        let (mut old, mut new) = (start, group[0].after.start - above);
        let mut hunk = Hunk {
            old: old + 1,
            new: new + 1,
            heading: heading(input, start),
            lines: Vec::new(),
        };
        let last = group[group.len() - 1].before.end;
        let end = last.saturating_add(draw.around).min(old_lines);
        let mut steps = Vec::new();
        for change in &group {
            steps.extend((old..change.before.start).map(|_| LineKind::Same));
            steps.extend(change.before.clone().map(|_| LineKind::Removed));
            steps.extend(change.after.clone().map(|_| LineKind::Added));
            old = change.before.end;
        }
        steps.extend((old..end).map(|_| LineKind::Same));
        old = start;
        if steps.len() > left {
            steps.truncate(left);
            more = true;
        }
        left -= steps.len();
        for kind in steps {
            let token = match kind {
                LineKind::Removed => input.before[old as usize],
                _ => input.after[new as usize],
            };
            let whole = input.interner[token].whole;
            let (text, cut) = cut(whole, draw.letters);
            hunk.lines.push(Line {
                kind,
                old: (kind != LineKind::Added).then_some(old + 1),
                new: (kind != LineKind::Removed).then_some(new + 1),
                text,
                cut,
                open: !whole.ends_with(b"\n"),
            });
            old += u32::from(kind != LineKind::Added);
            new += u32::from(kind != LineKind::Removed);
        }
        hunks.push(hunk);
    }
    (hunks, more)
}

/// A line's text without its end, and no longer than wanted.
pub(super) fn cut(line: &[u8], letters: usize) -> (String, bool) {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    // A letter is at most four bytes, so there is no need to look further.
    let near = &line[..line.len().min(letters.saturating_mul(4))];
    let text = near.to_str_lossy();
    match text.char_indices().nth(letters) {
        Some((end, _)) => (text[..end].to_owned(), true),
        None => (text.into_owned(), near.len() < line.len()),
    }
}

/// The nearest line above that starts at the left with a letter. It is what Git
/// shows for languages it does not know.
fn heading(input: &InternedInput<Cut<'_>>, start: u32) -> String {
    let above = input.before[..start as usize].iter().rev();
    let mut lines = above.map(|token| input.interner[*token].whole);
    let first = |line: &&[u8]| {
        line.first()
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$'))
    };
    lines
        .find(first)
        .map_or_else(String::new, |line| cut(line, 80).0.trim_end().to_owned())
}
