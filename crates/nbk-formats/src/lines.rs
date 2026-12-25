//! Finding lines in a text that is far too long to hold, such as a log.
//!
//! The text comes piece by piece, from a disk or while it is unpacked, and only
//! the line that is being looked at stays in memory. A line belongs to the part
//! in which it starts, so whoever looks through parts next to each other finds
//! every line once.

use crate::{Error, Result};
use memchr::{memchr, memrchr};
use regex::bytes::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

/// What to look for, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    /// These very words. `A` and `a` are the same, unless it is `exact`.
    pub words: String,
    /// Whether the letter case matters.
    pub exact: bool,
    /// Only lines that start here or later.
    pub from: u64,
    /// Only lines that start before this.
    pub to: u64,
    /// Stop after so many lines.
    pub most: usize,
    /// Give the text of each line as well, up to so many bytes.
    pub text: usize,
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Found {
    /// Where the words are, the first time in each line.
    pub hits: Vec<u64>,
    /// The lines, if they were asked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<Line>,
    /// Every line that starts before this was looked at. If it is less than what
    /// was asked for, go on from here.
    pub looked: u64,
}

/// A line that was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Where it starts.
    pub at: u64,
    /// What it says, or its beginning.
    pub text: String,
}

/// How much is looked through at once.
const PIECE: usize = 256 << 10;
/// A line longer than this is looked through in parts.
const LONG: usize = 4 << 20;

/// Looks at one piece after the other.
pub struct Finder {
    words: Regex,
    search: Search,
    /// How much of a long line has to be looked at again with the next part of
    /// it, because the words may stand across.
    overlap: usize,
    /// What was not looked through yet.
    text: Vec<u8>,
    /// Where that starts.
    at: u64,
    /// Before the first line that counts.
    skips: bool,
    /// In the middle of a long line. True if it was found already.
    within: Option<bool>,
    out: Found,
    done: bool,
}

impl Finder {
    /// Ready for the first piece, which has to start at `search.from` or before
    /// it. If `from` is not 0, it needs the byte before that as well, to know
    /// whether a line starts there.
    pub fn new(search: &Search) -> Result<Self> {
        if search.words.is_empty() || search.words.contains('\n') {
            return Err(Error::missing("line like that"));
        }
        let words = RegexBuilder::new(&regex::escape(&search.words))
            .case_insensitive(!search.exact)
            .build();
        Ok(Self {
            words: words.map_err(|_| Error::unsupported("a search as long as this"))?,
            // A letter can be longer in its other case, and four is the most.
            overlap: search.words.chars().count() * 4,
            text: Vec::new(),
            at: 0,
            skips: search.from > 0,
            within: None,
            out: Found {
                looked: search.from,
                ..Found::default()
            },
            done: search.from >= search.to || search.most == 0,
            search: search.clone(),
        })
    }

    /// Looks at the next piece, and says whether to go on. `at` is where it
    /// starts, right after the one before.
    pub fn feed(&mut self, at: u64, piece: &[u8]) -> bool {
        if self.done {
            return false;
        }
        let mut piece = piece;
        if self.text.is_empty() {
            self.at = at;
            if self.skips {
                let before = usize::try_from((self.search.from - 1).saturating_sub(at));
                let before = before.unwrap_or(usize::MAX).min(piece.len());
                let Some(end) = memchr(b'\n', &piece[before..]) else {
                    return true;
                };
                let start = before + end + 1;
                self.skips = false;
                self.at = at + start as u64;
                piece = &piece[start..];
                if self.at >= self.search.to {
                    self.stop(self.search.to);
                    return false;
                }
            }
        }
        self.text.extend(piece);
        if self.text.len() < PIECE {
            return true;
        }
        match memrchr(b'\n', &self.text) {
            Some(end) => self.look(end + 1, true),
            None if self.text.len() < LONG => {}
            None => self.look(self.text.len(), false),
        }
        !self.done
    }

    /// The last line may have no end. `ended` says that there is nothing after
    /// the last piece. Otherwise a line without an end was not looked at.
    pub fn finish(mut self, ended: bool) -> Found {
        if self.done {
            return self.out;
        }
        if ended {
            self.look(self.text.len(), true);
            if !self.done {
                self.stop(self.search.to);
            }
        } else if let Some(end) = memrchr(b'\n', &self.text) {
            self.look(end + 1, true);
        }
        self.out
    }

    fn stop(&mut self, looked: u64) {
        self.out.looked = looked;
        self.done = true;
    }

    /// Looks through the first `end` bytes. `whole` says that a line ends there.
    fn look(&mut self, end: usize, whole: bool) {
        let bare = Bare::of(&self.text[..end]);
        let text = bare.text(&self.text[..end]);
        let mut at = 0;
        // Whether the last line here has no end yet and was found already.
        let mut open = false;
        if self.within == Some(true) {
            let end = memchr(b'\n', text);
            open = end.is_none();
            at = end.map_or(text.len(), |n| n + 1);
        }
        while let Some(hit) = self.words.find_at(text, at) {
            let start = memrchr(b'\n', &text[..hit.start()]).map_or(0, |n| n + 1);
            let line = self.at + bare.line(start) as u64;
            // The first line may have started long ago, and then it counts.
            if line >= self.search.to && (start > 0 || self.within.is_none()) {
                break;
            }
            self.out.hits.push(self.at + bare.back(hit.start()) as u64);
            let stop = memchr(b'\n', &text[hit.end()..]).map(|n| hit.end() + n);
            if self.search.text > 0 {
                let end = stop.unwrap_or(text.len()).min(start + self.search.text);
                let text = String::from_utf8_lossy(&text[start..end]);
                self.out.lines.push(Line {
                    at: line,
                    text: text.trim_end_matches('\r').to_owned(),
                });
            }
            at = stop.map_or(text.len(), |n| n + 1);
            if self.out.hits.len() == self.search.most && stop.is_some() {
                let next = self.at + bare.line(at) as u64;
                self.stop(next.min(self.search.to));
                return;
            }
            if stop.is_none() {
                open = true;
                break;
            }
        }
        let next = self.at + end as u64;
        if whole {
            self.within = None;
            self.text.drain(..end);
            self.at = next;
            self.out.looked = next.min(self.search.to);
            self.done = next >= self.search.to;
            return;
        }
        self.within = Some(open);
        let keep = self.overlap.min(end);
        self.text.drain(..end - keep);
        self.at = next - keep as u64;
    }
}

/// A text without the signs that color it in a terminal. They can stand in the
/// middle of a word, and nobody types them into a search.
struct Bare {
    /// The text without them, if it had any.
    text: Option<Vec<u8>>,
    /// Where something was left out in the bare text, and how much up to there.
    gaps: Vec<(usize, usize)>,
}

impl Bare {
    fn of(text: &[u8]) -> Self {
        if memchr(0x1b, text).is_none() {
            return Self {
                text: None,
                gaps: Vec::new(),
            };
        }
        let (mut out, mut gaps) = (Vec::with_capacity(text.len()), Vec::new());
        let (mut at, mut gone) = (0, 0);
        while let Some(next) = memchr(0x1b, &text[at..]) {
            out.extend(&text[at..at + next]);
            at += next;
            let long = sign(&text[at..]);
            match long {
                0 => {
                    out.push(0x1b);
                    at += 1;
                }
                long => {
                    at += long;
                    gone += long;
                    gaps.push((out.len(), gone));
                }
            }
        }
        out.extend(&text[at..]);
        Self {
            text: Some(out),
            gaps,
        }
    }

    fn text<'a>(&'a self, text: &'a [u8]) -> &'a [u8] {
        self.text.as_deref().unwrap_or(text)
    }

    /// Where something in the bare text really is.
    fn back(&self, at: usize) -> usize {
        let after = self.gaps.partition_point(|(gap, _)| *gap <= at);
        at + after.checked_sub(1).map_or(0, |n| self.gaps[n].1)
    }

    /// The same for the start of a line, which may begin with a sign.
    fn line(&self, at: usize) -> usize {
        let before = self.gaps.partition_point(|(gap, _)| *gap < at);
        at + before.checked_sub(1).map_or(0, |n| self.gaps[n].1)
    }
}

/// How long the sign is that starts here: `ESC [ 1 ; 31 m` and the like.
fn sign(text: &[u8]) -> usize {
    if text.get(1) != Some(&b'[') {
        return 0;
    }
    let inner = text[2..].iter().take(32);
    let inner = inner.take_while(|b| (0x20..0x40).contains(*b)).count();
    match text.get(2 + inner) {
        Some(0x40..=0x7e) => inner + 3,
        _ => 0,
    }
}
