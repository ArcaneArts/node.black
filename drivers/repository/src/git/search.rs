//! Finding text in the files of a commit.

use super::compare::cut;
use super::{Error, Id, Repo, RepoPath, Result};
use gix_object::bstr::ByteSlice;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::time::Duration;

/// How much of a line to show around what was found.
const LETTERS: usize = 300;

/// What to look for in code.
#[derive(Debug, Clone, Default)]
pub struct Search {
    /// The text, or the pattern.
    pub text: String,
    /// Whether it is a pattern (an extended regular expression).
    pub pattern: bool,
    /// Whether capital letters matter.
    pub exact: bool,
    /// Whether it has to be a word of its own.
    pub word: bool,
    /// Only in these files, such as `src/**/*.rs`. None means all.
    pub inside: Vec<String>,
    /// How many lines to skip.
    pub skip: usize,
    /// How many lines at most.
    pub limit: usize,
    /// How many lines at most from one file.
    pub per_file: u32,
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Found {
    /// The files, by path.
    pub files: Vec<Matches>,
    /// Whether there may be more. A search is stopped after a while.
    pub more: bool,
}

/// What was found in one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Matches {
    /// The file.
    pub path: RepoPath,
    /// The lines.
    pub lines: Vec<FoundLine>,
}

/// A line with what was looked for in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundLine {
    /// Its number, counted from one.
    pub line: u32,
    /// Its text. Of a long line, the part around the match.
    pub text: String,
    /// How many letters of `text` come before the first match.
    pub at: usize,
}

impl Repo {
    /// Searches the files of a commit. Files that are not text are left out.
    pub fn search(&self, at: Id, what: &Search) -> Result<Found> {
        if what.text.trim().is_empty() || what.text.contains('\n') {
            return Err(Error::bad("the search", "has to be some text on one line"));
        }
        let run = self.run("grep").needs(2, 38).accepts(&[0, 1]);
        let mut run = run.args(["-I", "-z", "--line-number", "--column", "--no-color"]);
        run = run.within(Duration::from_secs(20));
        run = run.arg(format!("--max-count={}", what.per_file.max(1)));
        run = run.arg(if what.pattern { "-E" } else { "-F" });
        if !what.exact {
            run = run.arg("--ignore-case");
        }
        if what.word {
            run = run.arg("--word-regexp");
        }
        run = run.arg("-e").arg(&what.text).arg(at.to_string()).arg("--");
        if !what.inside.is_empty() {
            run = run
                .without_env("GIT_LITERAL_PATHSPECS")
                .env("GIT_GLOB_PATHSPECS", "1");
            run = run.args(&what.inside);
        }

        let mut out = BufReader::new(run.stream()?);
        let mut found = Found::default();
        let (mut seen, mut shown) = (0, 0);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            // commit:path 0 line 0 column 0 text, up to the end of the line.
            let mut ends = [0; 4];
            for (nth, end) in [0, 0, 0, b'\n'].into_iter().enumerate() {
                if out.read_until(end, &mut buffer).unwrap_or(0) == 0 {
                    break;
                }
                ends[nth] = buffer.len();
            }
            if ends[3] == 0 || !buffer.ends_with(b"\n") {
                break;
            }
            seen += 1;
            if seen <= what.skip {
                continue;
            }
            if shown == what.limit {
                // Dropping it stops the search.
                found.more = true;
                return Ok(found);
            }
            shown += 1;
            let path = RepoPath::from_git(&buffer[41..ends[0] - 1]);
            let number = |from: usize, to: usize| super::run::word(&buffer[from..to - 1]).parse();
            let line = number(ends[0], ends[1]).unwrap_or(0);
            let column = number(ends[1], ends[2]).unwrap_or(1);
            let (text, at) = window(&buffer[ends[2]..], column as usize - 1);
            let line = FoundLine { line, text, at };
            match found.files.last_mut().filter(|f| f.path == path) {
                Some(file) => file.lines.push(line),
                None => found.files.push(Matches {
                    path,
                    lines: vec![line],
                }),
            }
        }
        match out.into_inner().finish() {
            Ok(_) => Ok(found),
            Err(Error::TookTooLong { .. }) => {
                found.more = true;
                Ok(found)
            }
            // The only thing in it that can be wrong is what was typed.
            Err(Error::Git { why, .. }) if what.pattern => Err(Error::bad("the search", why)),
            Err(e) => Err(e),
        }
    }
}

/// The part of a line around the byte where the match starts, and how many
/// letters come before it there.
fn window(line: &[u8], at: usize) -> (String, usize) {
    let at = at.min(line.len());
    let mut start = at.saturating_sub(LETTERS / 3);
    if start < LETTERS / 3 {
        start = 0;
    }
    // Not in the middle of a letter.
    while start < at && line[start] & 0xc0 == 0x80 {
        start += 1;
    }
    let before = line[start..at].to_str_lossy().chars().count();
    (cut(&line[start..], LETTERS).0, before)
}
