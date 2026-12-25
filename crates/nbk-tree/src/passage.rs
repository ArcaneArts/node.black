//! Finding a passage again after the text around it, or in it, was changed.
//!
//! Nothing is written down when a text changes. The text a passage was chosen in
//! is kept anyway, as every version is, so where the passage is now is worked out
//! by comparing the two. That is also why a passage comes back when somebody
//! takes back that they removed it.
//!
//! Texts are compared as an editor has them: without the mark some files start
//! with, and with one letter at the end of a line, whatever the file has there.
//! Positions in here are bytes in that text. Outside they are counted the way
//! JavaScript does.

use imara_diff::{Algorithm, Diff, InternedInput};
use nbk_core::{Error, Result};
use nbk_driver::Value;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// The longest text in which a passage can be pointed at, in bytes.
pub(crate) const LONGEST: u64 = 8 * 1024 * 1024;
/// The longest passage, in letters.
const LONGEST_PASSAGE: usize = 20_000;
/// How much is kept from around a passage, on either side.
const AROUND: usize = 1000;

/// A text as an editor has it. `None` if it is not text.
pub(crate) fn text_of(bytes: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(bytes).ok()?;
    if text.contains('\0') {
        return None;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Some(text.replace("\r\n", "\n"))
}

/// A position as JavaScript counts, in bytes. `None` if it is after the end.
fn to_bytes(text: &str, at: usize) -> Option<usize> {
    let mut passed = 0;
    for (byte, c) in text.char_indices() {
        if passed >= at {
            return Some(byte);
        }
        passed += c.len_utf16();
    }
    (passed >= at).then_some(text.len())
}

/// The other way round.
pub(crate) fn from_bytes(text: &str, at: usize) -> usize {
    text[..at].chars().map(char::len_utf16).sum()
}

/// The number of the line a position is in, from 1.
pub(crate) fn line_of(text: &str, at: usize) -> usize {
    text[..at].bytes().filter(|byte| *byte == b'\n').count() + 1
}

/// Whether somebody means words with a place, and not a point in a picture.
pub(crate) fn is_about_words(place: &Value) -> bool {
    place.get("quote").is_some_and(Value::is_string)
        || place.get("line").is_some_and(Value::is_u64)
        || (place.get("from").is_some_and(Value::is_u64)
            && place.get("to").is_some_and(Value::is_u64))
}

/// The passage somebody means.
pub(crate) fn point(text: &str, place: &Value) -> Result<Range<usize>> {
    let wrong = |why: &str| Error::bad_input("place", why);
    let number = |field: &str| {
        let number = place.get(field).and_then(Value::as_u64);
        number.map(|n| usize::try_from(n).unwrap_or(usize::MAX))
    };
    let from = number("from").map(|at| to_bytes(text, at).unwrap_or(text.len()));
    let found = if let Some(quote) = place.get("quote").and_then(Value::as_str) {
        let quote = quote.replace("\r\n", "\n");
        find_quote(text, &quote, from).map_err(wrong)?
    } else if let (Some(from), Some(to)) = (from, number("to")) {
        let to = to_bytes(text, to).ok_or_else(|| wrong("ends after the end of the text"))?;
        if to <= from {
            return Err(wrong("ends before it starts"));
        }
        from..to
    } else {
        let line = number("line").unwrap_or_default();
        let last = number("to_line").unwrap_or(line);
        lines(text, line, last).ok_or_else(|| wrong("there is no such line"))?
    };
    if text[found.clone()].chars().count() > LONGEST_PASSAGE {
        let why = "is too much. Choose less, or write about the whole";
        return Err(wrong(why));
    }
    Ok(found)
}

/// Whole lines, without the end of the last one.
fn lines(text: &str, first: usize, last: usize) -> Option<Range<usize>> {
    let count = last.checked_sub(first)? + 1;
    let mut at = 0;
    let mut all = text.split('\n').map(|line| {
        let start = at;
        at += line.len() + 1;
        start..start + line.len()
    });
    let start = all.nth(first.checked_sub(1)?)?;
    let end = match count {
        1 => start.end,
        more => all.nth(more - 2)?.end,
    };
    Some(start.start..end)
}

/// The words somebody copied. Next to `near`, if they are there several times.
fn find_quote(
    text: &str,
    quote: &str,
    near: Option<usize>,
) -> std::result::Result<Range<usize>, &'static str> {
    if quote.trim().is_empty() {
        return Err("quote some words");
    }
    let exact = text.match_indices(quote);
    let mut all: Vec<_> = exact.map(|(at, it)| at..at + it.len()).collect();
    if all.is_empty() {
        // An AI often quotes what it read without the marks around the words.
        all = loosely(text, quote);
    }
    match (near, all.len()) {
        (_, 0) => Err("these words are not in the text"),
        (None, 1) => Ok(all.remove(0)),
        (None, _) => Err("these words are there more than once. Say near where, with from"),
        (Some(near), _) => {
            let found = all.into_iter().min_by_key(|one| one.start.abs_diff(near));
            found.ok_or("these words are not in the text")
        }
    }
}

/// Every place with the same letters and digits, whatever is between them.
fn loosely(text: &str, quote: &str) -> Vec<Range<usize>> {
    let letters = |text: &str| {
        let all = text.char_indices().filter(|(_, c)| c.is_alphanumeric());
        all.map(|(at, c)| (at, c)).collect::<Vec<_>>()
    };
    let (text, quote) = (letters(text), letters(quote));
    let Some((_, first)) = quote.first().copied() else {
        return vec![];
    };
    let mut out = Vec::new();
    for from in 0..=text.len().saturating_sub(quote.len()) {
        if text.get(from).is_none_or(|(_, c)| *c != first) {
            continue;
        }
        let here = &text[from..from + quote.len()];
        if here.iter().zip(&quote).all(|((_, a), (_, b))| a == b)
            && let Some((last, c)) = here.last()
        {
            out.push(here[0].0..last + c.len_utf8());
        }
    }
    out
}

/// What is kept about a passage, next to the version it was chosen in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Anchor {
    /// The words.
    pub quote: String,
    /// Where they were, in bytes.
    pub from: usize,
    /// Where they ended.
    pub to: usize,
    /// The text around them, in case the version cannot be read again. What a
    /// driver lists has none here.
    pub around: String,
    /// Where the words are in that.
    pub at: usize,
    /// Whether they were nowhere else in the text.
    pub alone: bool,
}

impl Anchor {
    pub fn new(text: &str, passage: Range<usize>) -> Self {
        let quote = &text[passage.clone()];
        let mut start = passage.start.saturating_sub(AROUND);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        // Whole lines are easier to recognize than half of one.
        if start > 0
            && let Some(line) = text[start..passage.start].find('\n')
        {
            start += line + 1;
        }
        let mut end = (passage.end + AROUND).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if end < text.len()
            && let Some(line) = text[passage.end..end].rfind('\n')
        {
            end = passage.end + line + 1;
        }
        Self {
            quote: quote.to_owned(),
            from: passage.start,
            to: passage.end,
            around: text[start..end].to_owned(),
            at: passage.start - start,
            alone: !quote.is_empty() && text.matches(quote).nth(1).is_none(),
        }
    }

    /// Where the passage is in a text of which only its surroundings are known
    /// from before.
    pub fn find_by_surroundings(&self, now: &str) -> Option<Range<usize>> {
        let compared = Compared::new(&self.around, now);
        let was = self.at..self.at + self.quote.len();
        compared.stayed(&was).or_else(|| {
            // Everything else in the text looks new from here. So a passage that
            // looks the same may be another one, unless there was only one.
            let mut all = now.match_indices(&*self.quote);
            let found = all
                .next()
                .filter(|_| self.alone && weight(&self.quote) >= 8)?;
            all.next()
                .is_none()
                .then(|| found.0..found.0 + self.quote.len())
        })
    }
}

/// A piece that is the same in two texts.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Same {
    old: usize,
    new: usize,
    len: usize,
}

/// Two versions of a text, and what is the same in them.
pub(crate) struct Compared<'a> {
    old: &'a str,
    new: &'a str,
    same: Vec<Same>,
    /// What was put in the place of what.
    other: Vec<(Range<usize>, Range<usize>)>,
}

/// How much of a text means something. Spaces and signs are everywhere, so that
/// they are still there says little.
fn weight(text: &str) -> usize {
    match text.chars().filter(|c| c.is_alphanumeric()).count() {
        0 => text.chars().filter(|c| !c.is_whitespace()).count(),
        letters => letters,
    }
}

/// Words, spaces, and every other sign by itself.
fn words(text: &str) -> Vec<&str> {
    #[derive(PartialEq, Clone, Copy)]
    enum Sort {
        Word,
        Space,
        Alone,
    }
    let sort = |c: char| match c {
        // From here on there are scripts that put no spaces between words.
        c if c.is_alphanumeric() && c < '\u{2e80}' => Sort::Word,
        c if c.is_whitespace() => Sort::Space,
        _ => Sort::Alone,
    };
    let (mut out, mut start, mut before) = (Vec::new(), 0, None);
    for (at, c) in text.char_indices() {
        let now = sort(c);
        if at > start && (before != Some(now) || now == Sort::Alone) {
            out.push(&text[start..at]);
            start = at;
        }
        before = Some(now);
    }
    out.extend(Some(&text[start..]).filter(|rest| !rest.is_empty()));
    out
}

fn whole_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn letters(text: &str) -> Vec<&str> {
    let all = text.char_indices();
    all.map(|(at, c)| &text[at..at + c.len_utf8()]).collect()
}

/// Compares two pieces, cut up in some way. Gives what is the same, and what
/// took the place of what.
#[allow(clippy::type_complexity, reason = "they are two lists of ranges")]
fn compare(
    (old, old_at): (&str, usize),
    (new, new_at): (&str, usize),
    cut: fn(&str) -> Vec<&str>,
) -> (Vec<Same>, Vec<(Range<usize>, Range<usize>)>) {
    let (before, after) = (cut(old), cut(new));
    let mut input = InternedInput::default();
    input.update_before(before.iter().copied());
    input.update_after(after.iter().copied());
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    let starts = |all: &[&str], at: usize| {
        let mut starts = vec![at];
        let mut end = at;
        for piece in all {
            end += piece.len();
            starts.push(end);
        }
        starts
    };
    let (old_starts, new_starts) = (starts(&before, old_at), starts(&after, new_at));
    let (mut same, mut other) = (Vec::new(), Vec::new());
    let (mut old_end, mut new_end) = (old_at, new_at);
    let mut equal = |old: usize, new: usize, len: usize| {
        if len > 0 {
            same.push(Same { old, new, len });
        }
    };
    for hunk in diff.hunks() {
        let of = |range: &Range<u32>, starts: &[usize]| {
            starts[range.start as usize]..starts[range.end as usize]
        };
        let (was, is) = (of(&hunk.before, &old_starts), of(&hunk.after, &new_starts));
        equal(old_end, new_end, was.start - old_end);
        (old_end, new_end) = (was.end, is.end);
        other.push((was, is));
    }
    equal(old_end, new_end, old_at + old.len() - old_end);
    (same, other)
}

impl<'a> Compared<'a> {
    pub fn new(old: &'a str, new: &'a str) -> Self {
        // Most changes are in one place, so most of both texts is quickly out of
        // the way. In whole lines, or half a word would count as the same.
        let pairs = old.bytes().zip(new.bytes());
        let start = pairs.take_while(|(a, b)| a == b).count();
        let start = match start == old.len() && start == new.len() {
            true => start,
            false => {
                let same = &old.as_bytes()[..start];
                same.iter()
                    .rposition(|b| *b == b'\n')
                    .map_or(0, |at| at + 1)
            }
        };
        let (old_rest, new_rest) = (&old[start..], &new[start..]);
        let pairs = old_rest.bytes().rev().zip(new_rest.bytes().rev());
        let end = pairs.take_while(|(a, b)| a == b).count();
        let tail = &old_rest.as_bytes()[old_rest.len() - end..];
        let end = tail.iter().position(|b| *b == b'\n');
        let end = end.map_or(0, |at| tail.len() - at - 1);

        let old_middle = &old_rest[..old_rest.len() - end];
        let new_middle = &new_rest[..new_rest.len() - end];
        let (lines, changed) = compare((old_middle, start), (new_middle, start), whole_lines);
        let (mut same, mut other) = (lines, Vec::new());
        for (was, is) in changed {
            if was.is_empty() || is.is_empty() {
                other.push((was, is));
                continue;
            }
            let was = (&old[was.clone()], was.start);
            let (more, changed) = compare(was, (&new[is.clone()], is.start), words);
            same.extend(more);
            other.extend(changed);
        }
        let whole = |old: usize, new: usize, len: usize| Same { old, new, len };
        same.extend((start > 0).then(|| whole(0, 0, start)));
        same.extend((end > 0).then(|| whole(old.len() - end, new.len() - end, end)));
        same.sort_by_key(|same| same.old);
        Self {
            old,
            new,
            same,
            other,
        }
    }

    /// Where a passage is now, or `None` if it is gone.
    pub fn find(&self, was: &Range<usize>) -> Option<Range<usize>> {
        self.stayed(was).or_else(|| self.moved(was))
    }

    /// Where it is if it was not taken somewhere else.
    fn stayed(&self, was: &Range<usize>) -> Option<Range<usize>> {
        if was.is_empty() {
            // An empty line. It is there as long as what is around it is.
            let holds = |same: &&Same| same.old <= was.start && was.start <= same.old + same.len;
            let same = self.same.iter().find(holds)?;
            let at = same.new + was.start - same.old;
            return Some(at..at);
        }
        let mut kept: Vec<Same> = self
            .same
            .iter()
            .filter_map(|same| part(same, was))
            .collect();
        let whole = weight(&self.old[was.clone()]);
        let left = |kept: &[Same]| {
            let pieces = kept.iter().map(|k| &self.old[k.old..k.old + k.len]);
            pieces.map(weight_of_part).sum::<usize>()
        };
        let enough = |kept: &[Same]| match whole {
            0 => !kept.is_empty(),
            whole => left(kept) * 3 >= whole,
        };
        if !enough(&kept) {
            kept.extend(self.respelled(was));
        }
        if !enough(&kept) {
            return None;
        }
        // What took the place of a word at its edge belongs to it as well, unless
        // that is a lot more than the word was.
        let replaced = self.other.iter().filter(|(old, new)| {
            let inside = !old.is_empty() && was.start <= old.start && old.end <= was.end;
            inside && !new.is_empty() && new.len() <= 2 * old.len() + 20
        });
        let kept = kept.iter().map(|k| k.new..k.new + k.len);
        let all: Vec<_> = kept.chain(replaced.map(|(_, new)| new.clone())).collect();
        let from = all.iter().map(|range| range.start).min()?;
        let to = all.iter().map(|range| range.end).max()?;
        // A space at the end stayed when the word after it went.
        let now = &self.new[from..to];
        let (start, end) = (now.trim_start(), now.trim_end());
        let was = &self.old[was.clone()];
        let from = match was.starts_with(char::is_whitespace) {
            true => from,
            false => from + now.len() - start.len(),
        };
        let to = match was.ends_with(char::is_whitespace) {
            true => to,
            false => to - (now.len() - end.len()),
        };
        (from < to).then_some(from..to)
    }

    /// Letters that are still there of words that were written differently, such
    /// as after correcting a mistake. Only if most of them are.
    fn respelled(&self, was: &Range<usize>) -> Vec<Same> {
        let mut out = Vec::new();
        for (old, new) in &self.other {
            let start = old.start.max(was.start);
            let end = old.end.min(was.end);
            if start >= end || new.is_empty() || old.len() > 2000 || new.len() > 2000 {
                continue;
            }
            let was = (&self.old[old.clone()], old.start);
            let (same, _) = compare(was, (&self.new[new.clone()], new.start), letters);
            let same: Vec<_> = same
                .iter()
                .filter_map(|same| part(same, &(start..end)))
                .collect();
            let there = same.iter().map(|s| &self.old[s.old..s.old + s.len]);
            let there: usize = there.map(weight_of_part).sum();
            if there * 2 >= weight(&self.old[start..end]) {
                out.extend(same);
            }
        }
        out
    }

    /// Where it is if somebody cut it out and put it in somewhere else.
    fn moved(&self, was: &Range<usize>) -> Option<Range<usize>> {
        const NEAR: usize = 40;
        let quote = &self.old[was.clone()];
        if quote.trim().is_empty() {
            return None;
        }
        // The same words that were always there are another passage.
        let is_new = |at: &usize| {
            let here = *at..*at + quote.len();
            let old = self.same.iter().map(|same| {
                let (start, end) = (
                    same.new.max(here.start),
                    (same.new + same.len).min(here.end),
                );
                end.saturating_sub(start)
            });
            old.sum::<usize>() * 2 <= quote.len()
        };
        let before: Vec<_> = self.old[..was.start].chars().rev().take(NEAR).collect();
        let after: Vec<_> = self.old[was.end..].chars().take(NEAR).collect();
        let fits = |at: usize| {
            let here = self.new[..at].chars().rev();
            let there = self.new[at + quote.len()..].chars();
            let alike = |known: &[char], found: &mut dyn Iterator<Item = char>| {
                known.iter().zip(found).take_while(|(a, b)| *a == b).count()
            };
            alike(&before, &mut here.into_iter()) + alike(&after, &mut there.into_iter())
        };
        let all = self.new.match_indices(quote).map(|(at, _)| at);
        let all = all.filter(is_new).map(|at| (fits(at), at));
        let (fits, at) = all.max_by_key(|(fits, at)| (*fits, std::cmp::Reverse(*at)))?;
        // One short word somewhere else is a coincidence.
        (weight(quote) >= 8 || fits >= 8).then(|| at..at + quote.len())
    }
}

/// The part of a piece that is in a range of the old text.
fn part(same: &Same, was: &Range<usize>) -> Option<Same> {
    let start = same.old.max(was.start);
    let end = (same.old + same.len).min(was.end);
    (start < end).then(|| Same {
        old: start,
        new: same.new + start - same.old,
        len: end - start,
    })
}

/// Letters only, because signs count for nothing where there are letters.
fn weight_of_part(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    /// Where a passage is after a change, with `[` and `]` around it.
    fn after(old: &str, new: &str) -> String {
        let from = old.find('[').unwrap();
        let to = old.find(']').unwrap() - 1;
        let old = old.replace(['[', ']'], "");
        match Compared::new(&old, new).find(&(from..to)) {
            None => "gone".into(),
            Some(at) => format!(
                "{}[{}]{}",
                &new[..at.start],
                &new[at.clone()],
                &new[at.end..]
            ),
        }
    }

    #[test]
    fn it_stays_where_the_words_are() {
        for (what, old, new, then) in [
            ("nothing", "a [boat] b", "a boat b", "a [boat] b"),
            (
                "a line above",
                "One\nthe [red boat] is in\n",
                "Zero\nOne\nthe red boat is in\n",
                "Zero\nOne\nthe [red boat] is in\n",
            ),
            (
                "words in the same line",
                "the [red boat] is in",
                "today the red boat is not in",
                "today the [red boat] is not in",
            ),
            (
                "something in it",
                "see the [red boat with sails] now",
                "see the red old boat with sails now",
                "see the [red old boat with sails] now",
            ),
            (
                "its last word",
                "see the [big red boat] now",
                "see the big red ship now",
                "see the [big red ship] now",
            ),
            (
                "a mistake in it",
                "see [teh] boat",
                "see the boat",
                "see [the] boat",
            ),
            (
                "removed",
                "One.\nTwo is [here to stay].\nThree.\n",
                "One.\nTwo is.\nThree.\n",
                "gone",
            ),
            (
                "its whole line removed",
                "One.\n[Two is here.]\nThree.\n",
                "One.\nThree.\n",
                "gone",
            ),
            (
                "something else in its place",
                "Lunch is at [the harbor cafe] today",
                "Lunch is at Dana's today",
                "gone",
            ),
            (
                "its paragraph moved down",
                "The [harbor opens] at six.\n\nBring a coat.\n\nAnd a map.\n",
                "Bring a coat.\n\nAnd a map.\n\nThe harbor opens at six.\n",
                "Bring a coat.\n\nAnd a map.\n\nThe [harbor opens] at six.\n",
            ),
            (
                "removed, and the same words are somewhere else",
                "The [harbor opens] at six.\nWhen the harbor opens, we go.\n",
                "When the harbor opens, we go.\n",
                "gone",
            ),
            (
                "everything",
                "The [harbor opens] at six.",
                "Nothing left of it",
                "gone",
            ),
            ("all of it", "The [boat]", "", "gone"),
            (
                "a script without spaces",
                "会議は[金曜日]です",
                "次の会議は金曜日になりました",
                "次の会議は[金曜日]になりました",
            ),
        ] {
            assert_eq!(after(old, new), then, "{what}");
        }
    }

    /// Whatever somebody else does before or after a passage, it keeps its words.
    #[test]
    fn changes_around_it_never_move_it() {
        let words = [
            "boat", "harbor", "the", "a", "map.", "\n", "\n\n", "é", "🚢", "x",
        ];
        for seed in 0..2000_u64 {
            let mut dice = seed;
            let mut roll = move |sides: usize| {
                dice = dice
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                (dice >> 33) as usize % sides
            };
            let mut some = |most: usize| {
                let count = roll(most);
                (0..count)
                    .map(|_| words[roll(words.len())])
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let passage = "this one passage";
            let (a, b, c, d) = (some(30), some(30), some(30), some(30));
            let old = format!("{a}\n{passage}\n{b}");
            let new = format!("{c}\n{passage}\n{d}");
            let from = a.len() + 1;
            let found = Compared::new(&old, &new).find(&(from..from + passage.len()));
            assert_eq!(found.map(|at| at.start), Some(c.len() + 1), "seed {seed}");
        }
    }

    #[test]
    fn comparing_covers_both_texts() {
        for (old, new) in [
            ("", ""),
            ("a", ""),
            ("", "a"),
            ("a b c", "a x c"),
            ("a\nb\n", "a\nb\nc"),
            ("é\nü", "é\nö"),
            ("a\na\na\n", "a\na\n"),
        ] {
            let compared = Compared::new(old, new);
            for same in &compared.same {
                let was = &old[same.old..same.old + same.len];
                assert_eq!(was, &new[same.new..same.new + same.len]);
            }
            let covered: usize = compared.same.iter().map(|same| same.len).sum();
            let changed: usize = compared.other.iter().map(|(old, _)| old.len()).sum();
            assert_eq!(covered + changed, old.len(), "{old:?} {new:?}");
        }
    }

    #[test]
    fn the_surroundings_are_enough() {
        let line = |n: usize| format!("    let value_{n} = {n};\n}}\n");
        let text: String = (0..400).map(line).collect();
        let quote = "let value_200 = 200;";
        let from = text.find(quote).unwrap();
        let anchor = Anchor::new(&text, from..from + quote.len());
        assert!(anchor.around.len() < 2100 && anchor.alone);
        let found = |now: &str| {
            anchor
                .find_by_surroundings(now)
                .map(|at| now[at].to_owned())
        };

        let more = format!("use std;\n\n{text}");
        assert_eq!(found(&more).as_deref(), Some(quote));
        let renamed = text.replace("value_200", "price");
        assert_eq!(found(&renamed).as_deref(), Some("let price = 200;"));
        let gone = text.replace(&line(200), "");
        assert_eq!(found(&gone), None);
        // A sign that is on every second line is not found again just anywhere.
        let at = from + quote.len() + 1;
        let brace = Anchor::new(&text, at..at + 1);
        assert_eq!(brace.quote, "}");
        assert_eq!(brace.find_by_surroundings("fn main() {\n}\n"), None);
    }

    #[test]
    fn a_place_can_be_said_in_several_ways() {
        let text = "Ahoy 🚢 there\nthe **red** boat\n\nthe end";
        let at = |place: Value| point(text, &place).map(|range| text[range].to_owned());
        let fine = |place: Value| at(place).unwrap();
        // The ship counts as two, as in JavaScript.
        assert_eq!(fine(json!({ "from": 8, "to": 13 })), "there");
        assert_eq!(fine(json!({ "line": 2 })), "the **red** boat");
        assert_eq!(fine(json!({ "line": 3 })), "");
        assert_eq!(fine(json!({ "line": 2, "to_line": 4 })), &text[16..]);
        assert_eq!(fine(json!({ "quote": "red** boat" })), "red** boat");
        // Without the marks, as somebody reads it.
        assert_eq!(fine(json!({ "quote": "the red boat" })), "the **red** boat");
        let the = |from: usize| point(text, &json!({ "quote": "the", "from": from })).unwrap();
        assert_eq!(the(0).start, 10);
        assert_eq!(the(17).start, 16);
        assert_eq!(the(999).start, text.len() - 7);
        for wrong in [
            json!({ "quote": "the" }),
            json!({ "quote": "submarine", "from": 3 }),
            json!({ "quote": " " }),
            json!({ "from": 3, "to": 3 }),
            json!({ "from": 3, "to": 999 }),
            json!({ "line": 0 }),
            json!({ "line": 5 }),
            json!({ "line": 3, "to_line": 2 }),
        ] {
            let answer = at(wrong.clone());
            let named = matches!(&answer, Err(Error::BadInput { field, .. }) if field == "place");
            assert!(named, "{wrong}: {answer:?}");
        }
        assert!(!is_about_words(&json!({ "x": 0.5, "y": 0.5 })));
    }

    #[test]
    fn windows_files_are_counted_like_others() {
        let text = text_of(b"\xef\xbb\xbfone\r\ntwo\r\n".to_vec()).unwrap();
        assert_eq!(text, "one\ntwo\n");
        assert_eq!(text_of(vec![0xff, 0xfe]), None);
        assert_eq!(text_of(b"a\0b".to_vec()), None);
        assert_eq!(line_of(&text, 4), 2);
        assert_eq!(from_bytes("🚢 é", 7), 4);
    }
}
