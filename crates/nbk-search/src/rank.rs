//! What comes first.
//!
//! A score is worked out from the thing itself, the question, and what the
//! person who asks has opened. It must never use anything else, such as how
//! rare a word is in all of the index. That would let somebody measure what is
//! in texts they cannot open.

use crate::ask::Term;
use crate::map::{HOLDS, Num};
use crate::place::Place;
use crate::sections::Sheet;
use crate::words::Words;
use nbk_core::Time;

/// Something that was found, as it is in the file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Doc {
    pub place: Place,
    pub num: Num,
    pub part: String,
    pub title: String,
    pub at: Option<Time>,
    pub time: Time,
    /// Characters of the whole text before this section.
    pub begins: i64,
    pub text: String,
    pub flags: u16,
    /// Who it is by or about, and its facts.
    pub tags: String,
    /// Who it is from, if its driver said so.
    pub author: String,
    /// The page this section starts on.
    pub sheet: Sheet,
}

/// How much of a text is looked at to choose the order, in bytes.
const LOOK: usize = 6 * 1024;

const TITLE: f64 = 10.0;
const TEXT: f64 = 3.6;
const PERSON: f64 = 3.0;
/// It was found by something that is not shown, such as the title in a PDF.
const ELSEWHERE: f64 = 1.6;

/// Where a term is, and how well it fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Match {
    /// The first word, and the one after the last.
    pub words: (usize, usize),
    pub good: f64,
}

/// Whether a term is at a place in a text.
pub(crate) fn at(term: &Term, words: &Words, at: usize) -> Option<Match> {
    let found = |count: usize, good: f64| {
        Some(Match {
            words: (at, at + count),
            good,
        })
    };
    if words.len() == at {
        return None;
    }
    if term.words.len() > 1 || term.quoted || term.wide {
        if follows(&term.words, words, at, term.open) {
            return found(term.words.len(), 1.0);
        }
        if term.quoted || term.wide {
            return guessed(term, words, at);
        }
    }
    let word = words.get(at);
    let want = term.joined.as_str();
    if word == want {
        return found(1, 1.0);
    }
    if term.open && word.starts_with(want) {
        return found(1, 0.5 + 0.4 * want.len() as f64 / word.len() as f64);
    }
    if term.single() == Some(word) {
        return found(1, 0.9);
    }
    if let Some(other) = words.other(at)
        && (other == want || (term.open && other.starts_with(want)))
    {
        return found(1, 0.9);
    }
    // `harbormaster` in `HarborMaster`.
    if let Some(mut rest) = want.strip_prefix(word) {
        let unit = words.place(at).unit;
        let mut end = at + 1;
        while end < words.len() && words.place(end).unit == unit {
            let next = words.get(end);
            end += 1;
            if let Some(after) = rest.strip_prefix(next) {
                rest = after;
                if rest.is_empty() {
                    return found(end - at, 0.95);
                }
            } else if term.open && next.starts_with(rest) {
                return found(end - at, 0.8);
            } else {
                break;
            }
        }
    }
    guessed(term, words, at)
}

fn guessed(term: &Term, words: &Words, at: usize) -> Option<Match> {
    let fits = |(guess, good): &(Vec<String>, f32)| {
        follows(guess, words, at, false).then_some((guess.len(), f64::from(*good)))
    };
    let all = term.guesses.iter().filter_map(fits);
    let (count, good) = all.max_by(|a, b| a.1.total_cmp(&b.1))?;
    let words = (at, at + count);
    Some(Match { words, good })
}

fn follows(want: &[String], words: &Words, at: usize, open: bool) -> bool {
    if at + want.len() > words.len() {
        return false;
    }
    let last = want.len() - 1;
    want.iter().enumerate().all(|(i, want)| {
        let word = words.get(at + i);
        word == want || (open && i == last && word.starts_with(want.as_str()))
    })
}

/// The best place for each term in a text, and how often it is there.
struct Best {
    first: Option<Match>,
    times: u32,
}

fn best(terms: &[Term], words: &Words) -> Vec<Best> {
    let mut all: Vec<Best> = Vec::with_capacity(terms.len());
    for term in terms {
        let mut best = Best {
            first: None,
            times: 0,
        };
        for place in 0..words.len() {
            if let Some(found) = at(term, words, place) {
                best.times += 1;
                if best.first.is_none_or(|first| found.good > first.good) {
                    best.first = Some(found);
                }
            }
        }
        all.push(best);
    }
    all
}

/// What there is to know about who asks, and when.
pub(crate) struct Whom {
    pub now: Time,
    /// Everything they typed, in one piece.
    pub whole: String,
}

const DAY: f64 = 24.0 * 3600.0 * 1000.0;

/// How good something is. `used` is how much the person uses it, `beside` how
/// much they use what it is in.
pub(crate) fn score(terms: &[Term], doc: &Doc, whom: &Whom, used: f64, beside: f64) -> f64 {
    let title = Words::of(&doc.title);
    let mut end = doc.text.len().min(LOOK);
    while !doc.text.is_char_boundary(end) {
        end -= 1;
    }
    let text = Words::of(&doc.text[..end]);
    let (in_title, in_text) = (best(terms, &title), best(terms, &text));
    let (mut sum, mut weights, mut missing) = (0.0, 0.0, 0);
    for (term, (here, there)) in terms.iter().zip(in_title.iter().zip(&in_text)) {
        // A long word says more than a short one.
        let long = term.joined.chars().count().min(8) as f64;
        let weight = if term.soft { 0.25 } else { 0.4 + long / 8.0 };
        let good = |best: &Best| best.first.map_or(0.0, |first| first.good);
        let often = 1.0 + 0.08 * f64::from(there.times.min(5));
        let mut points = (TITLE * good(here)).max(TEXT * good(there) * often);
        // In both is better than in one of them.
        points += (0.3 * TEXT * good(there)).min(0.3 * TITLE * good(here));
        if points == 0.0 && !term.soft {
            points = beyond(term, doc, end);
            missing += i32::from(points == 0.0);
        } else if term.people.iter().any(|id| is_about(doc, id.as_str())) {
            points += 0.3 * PERSON;
        }
        sum += weight * points;
        weights += weight;
    }
    let mut score = if weights > 0.0 { sum / weights } else { 0.0 };
    score -= 2.0 * f64::from(missing);
    score += closeness(&title, &in_title, 1.6) + closeness(&text, &in_text, 1.2);
    score += likeness(&title, &in_title, &whom.whole);
    let days = (whom.now - doc.time).abs() as f64 / DAY;
    score += 2.4 * 0.5_f64.powf(days / 45.0) + 0.8 * 0.5_f64.powf(days / 700.0);
    // Once is already something, and a hundred times is not a hundred times that.
    score += 3.2 * (1.0 - 0.6_f64.powf(used)) + 0.8 * (1.0 - 0.8_f64.powf(beside));
    if doc.flags & HOLDS != 0 && doc.part.is_empty() {
        score += 0.8;
    }
    score
}

/// For a term that is neither in the title nor in the part of the text that was
/// looked at.
fn beyond(term: &Term, doc: &Doc, looked: usize) -> f64 {
    if term.people.iter().any(|id| is_about(doc, id.as_str())) {
        return PERSON;
    }
    let word = |want: &str| doc.tags.split(' ').any(|tag| tag.starts_with(want));
    if !term.quoted && word(&term.joined) {
        return ELSEWHERE;
    }
    // Further down in a long text. Looking there would take too long.
    if looked < doc.text.len() {
        ELSEWHERE
    } else {
        0.0
    }
}

fn is_about(doc: &Doc, user: &str) -> bool {
    let is = |tag: &str| tag.strip_prefix("u=") == Some(user);
    doc.tags.split(' ').any(is)
}

/// Words that were asked for together count more where they are together.
fn closeness(words: &Words, best: &[Best], most: f64) -> f64 {
    let places: Vec<usize> = best
        .iter()
        .filter_map(|b| b.first.map(|m| m.words.0))
        .collect();
    if places.len() < 2 || words.is_empty() {
        return 0.0;
    }
    let (low, high) = places.iter().fold((usize::MAX, 0), |(low, high), at| {
        (low.min(*at), high.max(*at))
    });
    let between = (high - low + 1).saturating_sub(places.len());
    let sorted = places.windows(2).all(|two| two[0] < two[1]);
    let order = if sorted { 1.0 } else { 0.7 };
    most * order / (1.0 + between as f64 / 3.0)
}

/// How much of a title was asked for: all of it, its start, or a part.
fn likeness(title: &Words, best: &[Best], whole: &str) -> f64 {
    if title.is_empty() {
        return 0.0;
    }
    let mut found: Vec<usize> = Vec::new();
    for one in best.iter().filter_map(|b| b.first) {
        found.extend(one.words.0..one.words.1);
    }
    found.sort_unstable();
    found.dedup();
    let covered = 1.8 * found.len() as f64 / title.len() as f64;
    let name = title.joined(0..title.len());
    let start = if whole.is_empty() {
        0.0
    } else if name == whole {
        5.0
    } else if name.starts_with(whole) {
        // `plan` is nearly all of `plan.md`.
        let ending = title.len() == 2 && title.joined(0..1) == whole;
        if ending { 4.2 } else { 1.8 }
    } else {
        0.0
    };
    covered + start
}
