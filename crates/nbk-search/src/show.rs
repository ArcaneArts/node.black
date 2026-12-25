//! The piece of a text that a result shows, with the words marked.

use crate::ask::Term;
use crate::rank;
use crate::words::Words;
use std::ops::Range;

/// How long it is at most, in characters.
const LONGEST: usize = 220;
/// How much comes before the first word that was found.
const BEFORE: usize = 50;

/// Where something is in a text: the first character and the one after the last,
/// counted the way browsers do, in units of UTF-16.
pub(crate) type Marks = Vec<(usize, usize)>;

/// A text in one line, with places in it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Shown {
    pub text: String,
    pub marks: Marks,
    /// How many characters of the whole text come before this.
    pub before: usize,
    /// The first byte of what was found in the whole text. `None` if this is only
    /// how the text begins.
    pub first: Option<usize>,
}

/// Every place in a text that was asked for, as bytes. They do not overlap.
fn found(terms: &[Term], text: &str) -> Vec<(usize, usize, usize)> {
    let words = Words::of(text);
    let mut all = Vec::new();
    for at in 0..words.len() {
        for (nr, term) in terms.iter().enumerate() {
            let Some(one) = rank::at(term, &words, at) else {
                continue;
            };
            let from = words.place(one.words.0).from as usize;
            let mut to = words.place(one.words.1 - 1).to as usize;
            // Of a longer word only what was typed, if it starts with that.
            if one.words.1 - one.words.0 == 1 && words.get(at).starts_with(&term.joined) {
                let typed = term.joined.chars().count();
                let start = text[from..to].char_indices().nth(typed);
                let same = words.get(at).chars().count() == text[from..to].chars().count();
                if let (Some((end, _)), true) = (start, same) {
                    to = from + end;
                }
            }
            all.push((from, to, nr));
        }
    }
    all.sort_by_key(|(from, to, _)| (*from, std::cmp::Reverse(*to)));
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for one in all {
        match out.last_mut() {
            Some(last) if one.0 < last.1 => last.1 = last.1.max(one.1),
            _ => out.push(one),
        }
    }
    out
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The marks in a title.
pub(crate) fn title(terms: &[Term], text: &str) -> Marks {
    let all = found(terms, text).into_iter();
    all.map(|(from, to, _)| (units(&text[..from]), units(&text[..to])))
        .collect()
}

/// The best piece of a text. If nothing in it was asked for, its start.
pub(crate) fn piece(terms: &[Term], text: &str) -> Shown {
    let found = found(terms, text);
    let at = choose(&found, text);
    // From here a little back, to the start of a line or a word.
    let start = back(text, at);
    let mut out = Shown {
        before: units(&text[..start]),
        first: (!found.is_empty()).then_some(at),
        ..Shown::default()
    };
    if start > 0 {
        out.text.push('…');
    }
    let mut count = 0;
    let mut length = units(&out.text);
    let mut marks = found.iter().filter(|(from, ..)| *from >= start).peekable();
    let mut open: Option<(usize, usize)> = None;
    let mut space = true;
    let mut more = false;
    let signs = signs(text, start);
    let mut signs = signs.iter().peekable();
    for (at, c) in text[start..].char_indices() {
        let at = start + at;
        if let Some((from, end)) = open
            && at >= end
        {
            out.marks.push((from, length));
            open = None;
        }
        if let Some((_, to, _)) = marks.next_if(|(from, ..)| *from == at) {
            open = Some((length, *to));
        }
        // How it looks and where links lead is not what it says.
        while signs.next_if(|sign| sign.end <= at).is_some() {}
        if signs.peek().is_some_and(|sign| sign.start <= at) {
            continue;
        }
        // The next page is somewhere else.
        if c == '\x0c' && count > 0 {
            more = !text[at..].trim().is_empty();
            break;
        }
        let blank = c.is_whitespace() || c.is_control();
        if count >= LONGEST && (blank || count >= LONGEST + 20) {
            more = !text[at..].trim().is_empty();
            break;
        }
        if blank && space {
            continue;
        }
        space = blank;
        let c = if blank { ' ' } else { c };
        out.text.push(c);
        length += c.len_utf16();
        count += 1;
    }
    if let Some((from, _)) = open {
        out.marks.push((from, length));
    }
    let end = out.text.trim_end().len();
    out.text.truncate(end);
    if more {
        out.text.push('…');
    }
    out
}

/// What a piece of Markdown has in it that is not words: the signs at the start of
/// a line, `**` and `` ` ``, and where links lead. Most texts are none, and there
/// this finds little.
fn signs(text: &str, start: usize) -> Vec<Range<usize>> {
    let mut end = (start + 4 * LONGEST).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut at = start;
    for line in text[start..end].split_inclusive('\n') {
        let blank = line.len() - line.trim_start().len();
        let body = line[blank..].trim_start_matches(['#', '>', '|']);
        let body = body
            .strip_prefix("- ")
            .or(body.strip_prefix("* "))
            .unwrap_or(body);
        // Without a space after them they belong to a word, such as `#4`.
        let first = line.len() - body.len();
        let first = match line[..first].ends_with([' ', '|']) || body.starts_with(' ') {
            true => first,
            false => blank,
        };
        out.push(at + blank..at + first);
        let mut rest = first;
        while let Some(found) = line[rest..].find(['*', '`', '[', ']', '|']) {
            let from = rest + found;
            let after = &line[from..];
            let to = match after.as_bytes()[0] {
                b'*' if after.starts_with("**") => from + 2,
                b'`' => from + after.len() - after.trim_start_matches('`').len(),
                b'[' if after.contains("](") => from + 1,
                b']' if after.starts_with("](") => from + after.find(')').map_or(1, |end| end + 1),
                // The sides of a cell in a table.
                b'|' if line[blank..].starts_with('|') => from + 1,
                _ => {
                    rest = from + 1;
                    continue;
                }
            };
            out.push(at + from..at + to);
            rest = to;
        }
        at += line.len();
    }
    out.retain(|sign| !sign.is_empty());
    out
}

/// The byte to show a text around: where the most different words are close to
/// each other.
fn choose(found: &[(usize, usize, usize)], text: &str) -> usize {
    let mut best = (0, 0);
    for (nr, (from, ..)) in found.iter().enumerate() {
        let near = found[nr..]
            .iter()
            .take_while(|(at, ..)| at - from < LONGEST - BEFORE);
        let (mut seen, mut count) = (0_u64, 0);
        for (.., term) in near.take(200) {
            seen |= 1 << (term % 64);
            count += 1;
        }
        let good = seen.count_ones() * 100 + count.min(20);
        if good > best.0 {
            best = (good, *from);
        }
    }
    debug_assert!(best.1 <= text.len());
    best.1
}

fn back(text: &str, at: usize) -> usize {
    let mut low = at.saturating_sub(BEFORE);
    while !text.is_char_boundary(low) {
        low -= 1;
    }
    // Not from the page before, and what the page is called is said elsewhere.
    let page = text[..at].rfind('\x0c').map_or(0, |feed| feed + 1);
    if low <= page {
        let name = text[page..at].find('\n').filter(|_| page > 0);
        return name.map_or(page, |end| page + end + 1);
    }
    let near = &text[low..at];
    for mark in ["\n", ". ", "。"] {
        if let Some(found) = near.rfind(mark) {
            return low + found + mark.len();
        }
    }
    near.find(' ').map_or(low, |space| low + space + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ask::{Around, read};

    fn terms(text: &str) -> Vec<Term> {
        let around = Around {
            people: &[],
            now: 0,
            ahead: 0,
        };
        read(text, &around).terms
    }

    /// The text with its marks in brackets.
    fn seen(shown: &Shown) -> String {
        let all: Vec<u16> = shown.text.encode_utf16().collect();
        let mut out = String::new();
        let mut at = 0;
        for (from, to) in &shown.marks {
            out += &String::from_utf16(&all[at..*from]).unwrap();
            out += &format!("[{}]", String::from_utf16(&all[*from..*to]).unwrap());
            at = *to;
        }
        out + &String::from_utf16(&all[at..]).unwrap()
    }

    fn show(ask: &str, text: &str) -> String {
        seen(&piece(&terms(ask), text))
    }

    #[test]
    fn words_are_marked_where_they_are() {
        assert_eq!(
            show("harb plan", "The Harbor  plan\nof Zoë."),
            "The [Harb]or [plan] of Zoë."
        );
        assert_eq!(show("zoe", "🎉 Zoë, and ZOE's"), "🎉 [Zoë], and [ZOE]'s");
        assert_eq!(
            show("harbormaster", "Ask HarborMaster_v2"),
            "Ask [HarborMaster]_v2"
        );
        assert_eq!(
            show("harbor-master", "the harbor master"),
            "the [harbor master]"
        );
        assert_eq!(show("京都", "東京都の"), "東[京都]の");
        assert_eq!(show("mueller", "Herr Müller"), "Herr [Müller]");
        assert_eq!(show("nothing", "Just  a text"), "Just a text");
        assert_eq!(show("x", ""), "");
    }

    #[test]
    fn a_long_text_is_shown_where_it_matters() {
        let filler = "Nothing to see in this line at all. ".repeat(80);
        let text = format!(
            "{filler}Then the harbor. {filler}The harbor master agreed on the plan. {filler}"
        );
        let shown = piece(&terms("harbor plan"), &text);
        assert!(
            seen(&shown).contains("[harbor] master agreed on the [plan]."),
            "{shown:?}"
        );
        assert!(shown.text.starts_with('…') && shown.text.ends_with('…'));
        assert!(shown.text.chars().count() < LONGEST + 30);
        let begins: String = text.chars().skip(shown.before).take(10).collect();
        assert!(shown.text[3..].starts_with(&begins), "{begins:?} {shown:?}");
        let long = "a".repeat(5000);
        assert!(piece(&terms("a"), &long).text.chars().count() < LONGEST + 30);
    }

    #[test]
    fn signs_that_say_how_a_text_looks_are_left_out() {
        assert_eq!(
            show(
                "money",
                "## Money\n- **Ines** pays the [bills](node:k29x/a%20b), `cash` or card"
            ),
            "[Money] Ines pays the bills, cash or card"
        );
        assert_eq!(
            show("ines", "| Who | What |\n| **Ines** | Money |"),
            "Who What [Ines] Money"
        );
        assert_eq!(
            show(
                "harbor",
                "see [the **harbor** plan](node:k29x) and #4, 2*3 or a|b"
            ),
            "see the [harbor] plan and #4, 2*3 or a|b"
        );
        assert_eq!(show("x", "a [ and ]( b x"), "a and ( b [x]");
        assert_eq!(show("fn", "let a = b[1]; // fn"), "let a = b[1]; // [fn]");
    }

    #[test]
    fn a_piece_ends_with_its_page() {
        let text = "\x0cPage 1\nThe pier.\n\x0cPage 2\nThe crane.\nThe rope.\n\x0cPage 3\nThe end.";
        assert_eq!(show("pier", text), "…The [pier].…");
        assert_eq!(show("crane", text), "…The [crane]. The rope.…");
        assert_eq!(show("end", text), "…The [end].");
    }

    #[test]
    fn titles_are_marked_too() {
        assert_eq!(
            title(&terms("plan harbor"), "🎉 Harbor plan.md"),
            [(3, 9), (10, 14)]
        );
    }
}
