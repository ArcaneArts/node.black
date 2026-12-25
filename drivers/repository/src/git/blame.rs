//! Who wrote which line.

use super::run::word;
use super::tree::TEXT_LIMIT;
use super::{Commit, Error, Id, Repo, RepoPath, Result};
use gix_object::bstr::ByteSlice;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Lines next to each other that came with the same commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blamed {
    /// The first of them, counted from one.
    pub line: u32,
    /// How many there are.
    pub count: u32,
    /// The commit they came with.
    pub commit: Id,
    /// What the file was called then.
    pub path: RepoPath,
    /// Where the first of them was then.
    pub was: u32,
    /// The commit and path to look at to see what was there before, if there
    /// was a before.
    pub before: Option<(Id, RepoPath)>,
}

/// Who wrote which line of a part of a file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Blame {
    /// From top to bottom.
    pub parts: Vec<Blamed>,
    /// Every commit that is mentioned.
    pub commits: Vec<Commit>,
}

impl Repo {
    /// Says for `count` lines, starting at `line`, which commit they came with.
    /// Lines past the end are ignored.
    pub fn blame(&self, at: Id, path: &RepoPath, line: u32, count: u32) -> Result<Blame> {
        let entry = self.entry(at, path)?;
        if !entry.kind.has_contents() {
            return Err(Error::bad(path.to_string(), "is not a file"));
        }
        let objects = self.objects();
        let text = objects.contents(entry.id, TEXT_LIMIT)?;
        let lines = u32::try_from(text.lines().count()).unwrap_or(u32::MAX);
        let (first, last) = (
            line.max(1),
            line.saturating_add(count.max(1) - 1).min(lines),
        );
        if first > last {
            return Ok(Blame::default());
        }
        let run = self
            .run("blame")
            .args(["--incremental", &format!("-L{first},{last}")]);
        let out = run
            .arg(at.to_string())
            .arg("--")
            .arg(path.as_arg())
            .output()?;

        let mut parts = Vec::new();
        let mut lines = out.lines();
        while let Some(head) = lines.next() {
            let mut words = head.split_str(b" ").map(word);
            let commit = words.next().unwrap_or_default().parse()?;
            let mut number = || words.next().and_then(|n| n.parse().ok());
            let (Some(was), Some(line), Some(count)) = (number(), number(), number()) else {
                return Err(Error::damaged("blame is not in order"));
            };
            let mut before = None;
            let path = loop {
                let line = lines
                    .next()
                    .ok_or_else(|| Error::damaged("blame ends early"))?;
                let (key, value) = line.split_once_str(b" ").unwrap_or((line, b""));
                match key {
                    b"previous" => {
                        let (id, path) = value.split_once_str(b" ").unwrap_or((value, b""));
                        before = Some((word(id).parse()?, RepoPath::from_quoted(path)));
                    }
                    b"filename" => break RepoPath::from_quoted(value),
                    _ => {}
                }
            };
            parts.push(Blamed {
                line,
                count,
                commit,
                path,
                was,
                before,
            });
        }
        // Git only says the first time where to look for what was before.
        let known: Vec<_> = parts
            .iter()
            .map(|p| (p.commit, p.path.clone(), p.before.clone()))
            .collect();
        for part in parts.iter_mut().filter(|p| p.before.is_none()) {
            let same = known
                .iter()
                .find(|(c, p, b)| *c == part.commit && *p == part.path && b.is_some());
            part.before = same.and_then(|(_, _, before)| before.clone());
        }
        parts.sort_by_key(|part| part.line);
        let ids: BTreeSet<_> = parts.iter().map(|part| part.commit).collect();
        let commits = ids.into_iter().map(|id| objects.commit(id));
        Ok(Blame {
            commits: commits.collect::<Result<_>>()?,
            parts,
        })
    }
}
