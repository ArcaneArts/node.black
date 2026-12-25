//! A change to a text, and what becomes of it when somebody else's came first.
//!
//! This is CodeMirror's change set, in its JSON form and with the same rules. A
//! browser and the server work out the same thing from the same changes without
//! talking about it, so the two have to agree on every single one. A test
//! compares them.
//!
//! Lengths count UTF-16 units, as JavaScript does.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::HashMap;
use std::ops::Range;

/// Why a change cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Wrong {
    /// It was made for a text of another length.
    #[error("the change is for another text")]
    Length,
    /// It begins or ends in the middle of a letter such as an emoji.
    #[error("the change cuts a letter in two")]
    Letter,
}

/// One stretch of the old text, and what it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    len: usize,
    /// What stands there now. `None` leaves it as it is.
    put: Option<String>,
}

/// What somebody did to a text, from its beginning to its end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change(Vec<Part>);

/// How long a text is for JavaScript.
pub fn length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

impl Change {
    /// Puts something in place of part of a text.
    pub fn replace(whole: usize, from: usize, to: usize, put: &str) -> Self {
        let mut out = Self::default();
        out.add(from, None);
        out.add(to - from, Some(put));
        out.add(whole - to, None);
        out
    }

    /// The length of the text it is for.
    pub fn before(&self) -> usize {
        self.0.iter().map(|part| part.len).sum()
    }

    /// The length of the text it makes.
    pub fn after(&self) -> usize {
        let long = |part: &Part| part.put.as_deref().map_or(part.len, length);
        self.0.iter().map(long).sum()
    }

    /// How many stretches of text it speaks of, which is how much work it is.
    pub fn parts(&self) -> usize {
        self.0.len()
    }

    /// Whether nothing is different after it.
    pub fn is_nothing(&self) -> bool {
        self.0.iter().all(|part| part.put.is_none())
    }

    fn add(&mut self, len: usize, put: Option<&str>) {
        if len == 0 && put.is_none_or(str::is_empty) {
            return;
        }
        if let Some(last) = self.0.last_mut() {
            match (&mut last.put, put) {
                (None, None) => return last.len += len,
                (Some(old), Some(new)) if old.is_empty() && new.is_empty() => {
                    return last.len += len;
                }
                (Some(old), Some(new)) if len == 0 && last.len == 0 => {
                    return old.push_str(new);
                }
                _ => {}
            }
        }
        self.0.push(Part {
            len,
            put: put.map(str::to_owned),
        });
    }

    /// The text after this change.
    pub fn apply(&self, text: &str) -> Result<String, Wrong> {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        for part in &self.0 {
            let (here, after) = cut(rest, part.len)?;
            out.push_str(part.put.as_deref().unwrap_or(here));
            rest = after;
        }
        if rest.is_empty() {
            Ok(out)
        } else {
            Err(Wrong::Length)
        }
    }

    /// The same change, for a text to which `other` was done first. Both were
    /// made for the same text. When both put something in the same place, this
    /// one's comes after the other's, or before it if `first`.
    ///
    /// Nothing that either of them put in is ever lost.
    pub fn over(&self, other: &Self, first: bool) -> Result<Self, Wrong> {
        let mut out = Self::default();
        let (mut a, mut b) = (Steps::new(self), Steps::new(other));
        // Which part of `a` has had its new text written already.
        let mut done = 0;
        loop {
            if (a.is_done() && b.len > 0) || (b.is_done() && a.len > 0) {
                return Err(Wrong::Length);
            }
            if a.is_done() && b.is_done() {
                return Ok(out);
            }
            if a.keeps() && b.keeps() {
                let len = a.len.min(b.len);
                out.add(len, None);
                a.forward(len);
                b.forward(len);
            } else if b.puts()
                && (!a.puts()
                    || done == a.number
                    || a.off == 0 && (b.len < a.len || b.len == a.len && !first))
            {
                // The other change comes before the next one here.
                let mut len = b.len;
                out.add(length(b.text()), None);
                while len > 0 {
                    let piece = a.len.min(len);
                    if a.puts() && done < a.number && a.len <= piece {
                        out.add(0, Some(a.text()));
                        done = a.number;
                    }
                    if a.is_done() {
                        return Err(Wrong::Length);
                    }
                    a.forward(piece);
                    len -= piece;
                }
                b.next();
            } else if a.puts() {
                // Up to where the other one puts something in.
                let (mut len, mut left) = (0, a.len);
                while left > 0 {
                    if b.keeps() {
                        let piece = left.min(b.len);
                        len += piece;
                        left -= piece;
                        b.forward(piece);
                    } else if b.puts() && b.text().is_empty() && b.len < left {
                        left -= b.len;
                        b.next();
                    } else {
                        break;
                    }
                }
                let put = if done < a.number { a.text() } else { "" };
                out.add(len, Some(put));
                done = a.number;
                a.forward(a.len - left);
            } else {
                return Err(Wrong::Length);
            }
        }
    }

    /// Where a place in the old text is afterwards. At something new it stays
    /// before it, or goes after it if `after`.
    pub fn place(&self, at: usize, after: bool) -> usize {
        let (mut old, mut new) = (0, 0);
        for part in &self.0 {
            let end = old + part.len;
            match &part.put {
                None if end > at => return new + at - old,
                None => new += part.len,
                Some(put) => {
                    if end > at || (end == at && !after && part.len == 0) {
                        let start = at == old || !after;
                        return if start { new } else { new + length(put) };
                    }
                    new += length(put);
                }
            }
            old = end;
        }
        new
    }

    /// Whether something in this stretch of the old text was taken out or
    /// replaced.
    pub fn touches(&self, from: usize, to: usize) -> bool {
        let mut old = 0;
        self.0.iter().any(|part| {
            let start = old;
            old += part.len;
            part.put.is_some() && start < to && from < old
        })
    }

    /// The smallest change we find that makes one text out of another. Something
    /// new goes between two lines or two words where it can, so that a change
    /// from somebody else does not end up inside a word.
    pub fn between(old: &str, new: &str) -> Self {
        let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
        let units = |chars: &[char]| chars.iter().copied().map(char::len_utf16).sum();
        let mut out = Self::default();
        let mut at = 0;
        for Hunk { gone, put } in hunks(&a, &b) {
            out.add(units(&a[at..gone.start]), None);
            let text: String = b[put].iter().collect();
            out.add(units(&a[gone.clone()]), Some(&text));
            at = gone.end;
        }
        out.add(units(&a[at..]), None);
        out
    }
}

/// Letters of the old text, and those of the new one that stand there now.
#[derive(Debug, Clone)]
struct Hunk {
    gone: Range<usize>,
    put: Range<usize>,
}

impl Hunk {
    /// Leaves out the letters at both ends that are the same.
    fn trim(&mut self, a: &[char], b: &[char]) {
        let Self { gone, put } = self;
        let same = |(a, b): &(&char, &char)| a == b;
        let (old, new) = (&a[gone.clone()], &b[put.clone()]);
        let first = old.iter().zip(new).take_while(same).count();
        let (old, new) = (&old[first..], &new[first..]);
        let last = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take_while(same)
            .count();
        *gone = gone.start + first..gone.end - last;
        *put = put.start + first..put.end - last;
    }

    /// Moves both ends to the best place among the signs beside them. A passage
    /// that ends in ">" before and after says nothing about that ">", and what
    /// somebody else wrote behind it must not end up in front of it.
    fn widen(&mut self, a: &[char], b: &[char], before: usize, after: usize) {
        let good = |at: usize| edge(at.checked_sub(1).map(|at| b[at]), b.get(at).copied());
        let sign = |c: &&char| !c.is_alphanumeric() && !c.is_whitespace();
        let near = a[self.gone.end..after].iter().take(SIGNS);
        let most = near.take_while(sign).count();
        let last = (0..=most)
            .max_by_key(|k| good(self.put.end + k))
            .unwrap_or(0);
        let near = a[before..self.gone.start].iter().rev().take(SIGNS);
        let most = near.take_while(sign).count();
        // The first of the best ones, which is the nearest.
        let first = (0..=most)
            .rev()
            .max_by_key(|k| good(self.put.start - k))
            .unwrap_or(0);
        self.gone = self.gone.start - first..self.gone.end + last;
        self.put = self.put.start - first..self.put.end + last;
    }
}

/// How many signs belong to a word at most.
const SIGNS: usize = 4;

/// Whether this is more than one word.
fn many(text: &[char]) -> bool {
    let start = |pair: &[char]| !pair[0].is_alphanumeric() && pair[1].is_alphanumeric();
    let first = text.first().is_some_and(|c| c.is_alphanumeric());
    text.windows(2).filter(|pair| start(pair)).count() + usize::from(first) > 1
}

/// What is different between two texts. First the lines and then the words that
/// both have, long ones before short ones, because those mean something. Empty
/// lines and signs are the same everywhere, so they only count between words that
/// belong together.
fn hunks(a: &[char], b: &[char]) -> Vec<Hunk> {
    let whole = Hunk {
        gone: 0..a.len(),
        put: 0..b.len(),
    };
    let lines = |text: &[char]| ends(text, |before, _| before == '\n');
    let words = |text: &[char]| ends(text, |x, y| !(x.is_alphanumeric() && y.is_alphanumeric()));
    let mut out: Vec<Hunk> = Vec::new();
    let all = gaps(a, b, whole, lines, LONG).into_iter();
    let all = all.flat_map(|gap| gaps(a, b, gap, words, LONG));
    let all = all.flat_map(|gap| gaps(a, b, gap, words, 1));
    for next in all.flat_map(|gap| gaps(a, b, gap, words, 0)) {
        // A bracket that both texts happen to have says nothing.
        match out.last_mut() {
            Some(last) if chance(&a[last.gone.end..next.gone.start]) => {
                last.gone.end = next.gone.end;
                last.put.end = next.put.end;
            }
            _ => out.push(next),
        }
    }
    for i in 0..out.len() {
        let before = i.checked_sub(1).map_or(0, |i| out[i].gone.end);
        let after = out.get(i + 1).map_or(a.len(), |next| next.gone.start);
        let hunk = &mut out[i];
        if !hunk.gone.is_empty() && !hunk.put.is_empty() {
            if many(&a[hunk.gone.clone()]) || many(&b[hunk.put.clone()]) {
                hunk.widen(a, b, before, after);
            } else {
                hunk.trim(a, b);
            }
        }
        let Hunk { gone, put } = hunk.clone();
        let (left, right) = (gone.start - before, after - gone.end);
        let by = if gone.is_empty() {
            slide(b, &put, left, right)
        } else if put.is_empty() {
            slide(a, &gone, left, right)
        } else {
            0
        };
        let moved = |range: Range<usize>| {
            let to = |at: usize| at.checked_add_signed(by).unwrap_or(at);
            to(range.start)..to(range.end)
        };
        out[i] = Hunk {
            gone: moved(gone),
            put: moved(put),
        };
    }
    out
}

/// Whether what two differences have between them is there by chance: a few
/// signs, with no word and no space.
fn chance(between: &[char]) -> bool {
    between.len() < 4
        && !between
            .iter()
            .any(|c| c.is_alphanumeric() || c.is_whitespace())
}

/// Cuts a text after every place where `cut` says so.
fn ends(text: &[char], cut: impl Fn(char, char) -> bool) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, pair) in text.windows(2).enumerate() {
        if cut(pair[0], pair[1]) {
            out.push(start..i + 1);
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out
}

/// How many letters make a word or a line worth finding first.
const LONG: usize = 4;

/// Where two stretches differ, when both are cut into pieces. Only pieces with at
/// least this many letters can be the same.
fn gaps(
    a: &[char],
    b: &[char],
    Hunk {
        gone: old,
        put: new,
    }: Hunk,
    cut: impl Fn(&[char]) -> Vec<Range<usize>>,
    least: usize,
) -> Vec<Hunk> {
    let (x, y) = (cut(&a[old.clone()]), cut(&b[new.clone()]));
    let counts = |text: &[char]| text.iter().filter(|c| c.is_alphanumeric()).count() >= least;
    // Numbers are quicker to compare than words.
    let mut known: HashMap<&[char], usize> = HashMap::new();
    let (mut at_x, mut xs, mut at_y, mut ys) = (vec![], vec![], vec![], vec![]);
    for (pieces, text, places, numbers) in [
        (&x, &a[old.clone()], &mut at_x, &mut xs),
        (&y, &b[new.clone()], &mut at_y, &mut ys),
    ] {
        for (i, piece) in pieces.iter().enumerate() {
            let piece = &text[piece.clone()];
            if counts(piece) {
                let next = known.len();
                places.push(i);
                numbers.push(*known.entry(piece).or_insert(next));
            }
        }
    }
    let same = common(&xs, &ys)
        .into_iter()
        .map(|(m, n)| (at_x[m], at_y[n]));
    let mut out = Vec::new();
    let (mut i, mut j) = (old.start, new.start);
    let place = |pieces: &[Range<usize>], n: usize, whole: &Range<usize>| {
        pieces
            .get(n)
            .map_or(whole.end, |piece| whole.start + piece.start)
    };
    for (m, n) in same.chain([(x.len(), y.len())]) {
        let (gone, put) = (i..place(&x, m, &old), j..place(&y, n, &new));
        if !gone.is_empty() || !put.is_empty() {
            out.push(Hunk { gone, put });
        }
        (i, j) = (place(&x, m + 1, &old), place(&y, n + 1, &new));
    }
    out
}

/// How far to move something that was put in or taken out, when the letters
/// beside it are the same as its own: "a <b> <c>" is "a " and "<b> ", and not
/// "a <" and "b> <".
fn slide(text: &[char], range: &Range<usize>, left: usize, right: usize) -> isize {
    const FAR: usize = 400;
    let back = (1..=left.min(FAR))
        .take_while(|k| text[range.start - k] == text[range.end - k])
        .count();
    let on = (0..right.min(FAR))
        .take_while(|k| text[range.start + k] == text[range.end + k])
        .count();
    let good = |start: usize| {
        let end = start + range.len();
        let edge = |at: usize| edge(at.checked_sub(1).map(|at| text[at]), text.get(at).copied());
        edge(start) + edge(end)
    };
    let places = range.start - back..=range.start + on;
    let best = places
        .max_by_key(|start| good(*start))
        .unwrap_or(range.start);
    best as isize - range.start as isize
}

/// How good a place between two letters is to put something.
fn edge(before: Option<char>, after: Option<char>) -> u32 {
    match (before, after) {
        (None | Some('\n'), _) | (_, None) => 6,
        (Some(x), Some(y)) if x.is_whitespace() || y.is_whitespace() => 4,
        (Some(x), Some(y)) if x.is_alphanumeric() && y.is_alphanumeric() => 0,
        (Some('<' | '(' | '[' | '{' | '*' | '_' | '`' | '"'), _) => 1,
        (_, Some('>' | ')' | ']' | '}' | '*' | '_' | '`' | '"')) => 1,
        _ => 2,
    }
}

/// The most steps to look for what two lists have in common. Two texts that
/// have almost nothing in common are replaced as a whole.
const STEPS: usize = 2000;

/// The longest list both have in common, as pairs of places (Myers).
fn common(a: &[usize], b: &[usize]) -> Vec<(usize, usize)> {
    let start = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let (rest_a, rest_b) = (&a[start..], &b[start..]);
    let back = rest_a.iter().rev().zip(rest_b.iter().rev());
    let end = back.take_while(|(a, b)| a == b).count();
    let (x, y) = (&rest_a[..rest_a.len() - end], &rest_b[..rest_b.len() - end]);
    let mut out: Vec<_> = (0..start).map(|i| (i, i)).collect();
    out.extend(
        middle(x, y)
            .into_iter()
            .map(|(i, j)| (i + start, j + start)),
    );
    out.extend((0..end).map(|i| (a.len() - end + i, b.len() - end + i)));
    out
}

fn middle(a: &[usize], b: &[usize]) -> Vec<(usize, usize)> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let most = (a.len() + b.len()).min(STEPS);
    let offset = most + 1;
    let mut far = vec![0usize; 2 * most + 3];
    let mut trace = Vec::new();
    for d in 0..=most {
        // Only this much of it is looked at on the way back.
        trace.push(far[offset - d - 1..offset + d + 2].to_vec());
        for k in (0..=2 * d).step_by(2) {
            // The diagonal, moved so that it is never negative.
            let at = offset + k - d;
            let down = k == 0 || (k != 2 * d && far[at - 1] < far[at + 1]);
            let mut x = if down { far[at + 1] } else { far[at - 1] + 1 };
            while let Some(y) = (x + offset).checked_sub(at) {
                if x >= a.len() || y >= b.len() || a[x] != b[y] {
                    break;
                }
                x += 1;
            }
            far[at] = x;
            if x >= a.len() && x + offset >= at + b.len() {
                return walk_back(&trace, a.len(), b.len());
            }
        }
    }
    Vec::new()
}

fn walk_back(trace: &[Vec<usize>], mut x: usize, mut y: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (d, far) in trace.iter().enumerate().rev() {
        // Where this diagonal is in what was kept. The first one is at 1.
        let at = x + d + 1 - y;
        let down = at == 1 || (at != 2 * d + 1 && far[at - 1] < far[at + 1]);
        let before = if down { at + 1 } else { at - 1 };
        let from_x = if d == 0 { 0 } else { far[before] };
        let from_y = if d == 0 { 0 } else { from_x + d + 1 - before };
        while x > from_x && y > from_y {
            (x, y) = (x - 1, y - 1);
            out.push((x, y));
        }
        (x, y) = (from_x, from_y);
    }
    out.reverse();
    out
}

/// Takes this many units off the front of a text.
fn cut(text: &str, units: usize) -> Result<(&str, &str), Wrong> {
    // Most texts are plain letters, where a unit is a byte.
    if text.len() >= units && text.as_bytes()[..units].is_ascii() {
        return Ok(text.split_at(units));
    }
    let mut left = units;
    for (at, char) in text.char_indices() {
        if left == 0 {
            return Ok(text.split_at(at));
        }
        left = left.checked_sub(char.len_utf16()).ok_or(Wrong::Letter)?;
    }
    if left == 0 {
        Ok((text, ""))
    } else {
        Err(Wrong::Length)
    }
}

/// Goes through a change part by part, or through a piece of one.
struct Steps<'a> {
    all: &'a [Part],
    /// Counted from 1.
    number: usize,
    len: usize,
    off: usize,
}

impl<'a> Steps<'a> {
    fn new(change: &'a Change) -> Self {
        let mut out = Self {
            all: &change.0,
            number: 0,
            len: 0,
            off: 0,
        };
        out.next();
        out
    }
    fn next(&mut self) {
        self.number += 1;
        self.len = self.here().map_or(0, |part| part.len);
        self.off = 0;
    }
    fn here(&self) -> Option<&'a Part> {
        self.all.get(self.number - 1)
    }
    fn is_done(&self) -> bool {
        self.here().is_none()
    }
    fn keeps(&self) -> bool {
        self.here().is_some_and(|part| part.put.is_none())
    }
    fn puts(&self) -> bool {
        self.here().is_some_and(|part| part.put.is_some())
    }
    fn text(&self) -> &'a str {
        self.here()
            .and_then(|part| part.put.as_deref())
            .unwrap_or_default()
    }
    fn forward(&mut self, len: usize) {
        if len == self.len {
            self.next();
        } else {
            self.len -= len;
            self.off += len;
        }
    }
}

impl Serialize for Change {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let part = |part: &Part| match &part.put {
            None => Value::from(part.len),
            Some(put) if put.is_empty() => Value::from(vec![part.len]),
            Some(put) => {
                let lines = put.split('\n').map(Value::from);
                Value::from_iter([Value::from(part.len)].into_iter().chain(lines))
            }
        };
        self.0.iter().map(part).collect::<Vec<_>>().serialize(to)
    }
}

impl<'de> Deserialize<'de> for Change {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let mut out = Self::default();
        let len = |value: &Value| {
            let units = value.as_u64().and_then(|len| usize::try_from(len).ok());
            // More than any text we hold, so that adding them up is safe.
            let units = units.filter(|units| *units < 1 << 40);
            units.ok_or_else(|| D::Error::custom("a length has to be a number"))
        };
        for part in Vec::<Value>::deserialize(from)? {
            let Value::Array(all) = &part else {
                out.add(len(&part)?, None);
                continue;
            };
            let (first, lines) = all
                .split_first()
                .ok_or_else(|| D::Error::custom("a part is empty"))?;
            let lines: Option<Vec<&str>> = lines.iter().map(Value::as_str).collect();
            let lines = lines.ok_or_else(|| D::Error::custom("a line has to be text"))?;
            out.add(len(first)?, Some(&lines.join("\n")));
        }
        Ok(out)
    }
}
