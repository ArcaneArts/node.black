//! What somebody typed, understood.
//!
//! ```text
//! harbor plan            both words, in any order, the start of a word is enough
//! "harbor master"        these words after one another
//! -draft                 not this word
//! from:dana has:file     facts about it. Any fact a driver knows works
//! kind:calendar          only in this kind of node
//! in:projects            only below a folder with this name
//! before:2026-12-01  after:2026-11  on:yesterday
//! ```
//!
//! Nothing typed is ever an error. What makes no sense is looked for as text.

use crate::expr::Expr;
use crate::source::Person;
use crate::tags;
use crate::words::{Words, tidy};
use nbk_core::{Time, UserId};

/// One word to look for, or a few that belong together.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Term {
    pub words: Vec<String>,
    /// The words in one piece.
    pub joined: String,
    /// The words have to follow each other.
    pub quoted: bool,
    /// The last word may go on.
    pub open: bool,
    /// Pairs of characters, for something without spaces.
    pub wide: bool,
    /// So short that it only helps to choose, and nothing is left out for it.
    pub soft: bool,
    /// Users who are called this.
    pub people: Vec<UserId>,
    /// What else it could have meant, and how much that counts.
    pub guesses: Vec<(Vec<String>, f32)>,
}

/// Which of the two indexes is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Table {
    Names,
    Bodies,
}

impl Table {
    pub fn name(self) -> &'static str {
        match self {
            Self::Names => "names",
            Self::Bodies => "bodies",
        }
    }
}

impl Term {
    /// What has to be there for this term, as it was typed.
    pub fn expr(&self, table: Table) -> Expr {
        let last = self.words.last().map_or(0, |word| word.chars().count());
        // The start of a word is quick to find from this many letters on.
        let enough = match table {
            Table::Names => 2,
            Table::Bodies => 3,
        };
        let open = self.open && (last >= enough || self.wide);
        let word = |word: &String, open| match open {
            true => Expr::Start(word.clone()),
            false => Expr::Word(word.clone()),
        };
        let mut any = match self.words.as_slice() {
            [one] => vec![word(one, open)],
            all => vec![Expr::Phrase(all.to_vec(), open)],
        };
        if !self.quoted && !self.wide {
            if self.words.len() > 1 {
                any.push(word(&self.joined, open));
            }
            any.extend(self.single().map(|one| Expr::Word(one.to_owned())));
            any.extend(
                self.people
                    .iter()
                    .map(|id| Expr::Word(tags::user(id.as_str()))),
            );
        }
        Expr::Any(any)
    }

    /// The word for one, if this looks like the word for several.
    pub fn single(&self) -> Option<&str> {
        let one = self.joined.strip_suffix('s')?;
        (one.len() >= 4 && !one.ends_with('s') && one.chars().all(char::is_alphabetic))
            .then_some(one)
    }

    /// The same, or anything it could have meant.
    pub fn loose(&self, table: Table) -> Expr {
        let mut any = vec![self.expr(table)];
        any.extend(
            self.guesses
                .iter()
                .map(|(words, _)| match words.as_slice() {
                    [one] => Expr::Word(one.clone()),
                    all => Expr::Phrase(all.to_vec(), false),
                }),
        );
        Expr::Any(any)
    }
}

/// Everything that was typed.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Typed {
    pub terms: Vec<Term>,
    pub not: Vec<Expr>,
    /// Facts that have to hold.
    pub facts: Vec<Expr>,
    /// Folders to look in, by name.
    pub places: Vec<String>,
    /// The start of the IDs of the kinds to look in.
    pub kinds: Vec<String>,
    pub from: Option<Time>,
    pub to: Option<Time>,
}

/// What there is to know for reading what somebody typed.
pub(crate) struct Around<'a> {
    pub people: &'a [Person],
    pub now: Time,
    /// How far their clock is ahead of UTC, in minutes.
    pub ahead: i32,
}

/// The longest question that is read, in characters. More does not make a
/// question clearer.
const LONGEST: usize = 1000;
/// The most words in one question.
const MOST: usize = 24;

pub(crate) fn read(text: &str, around: &Around<'_>) -> Typed {
    let text: String = tidy(text).chars().take(LONGEST).collect();
    let mut out = Typed::default();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (one, after) = next(rest);
        // Whoever is still typing has not come to a space yet.
        one.add(&mut out, after.is_empty(), around);
        rest = after.trim_start();
    }
    out.terms.truncate(MOST);
    out.not.truncate(MOST);
    out.facts.truncate(MOST);
    let required = out.terms.iter().filter(|term| !term.soft).count();
    if required == 0 {
        // Then the short ones are all there is.
        out.terms.iter_mut().for_each(|term| term.soft = false);
    }
    out
}

/// One thing between two spaces.
struct Chunk<'a> {
    not: bool,
    key: Option<&'a str>,
    value: &'a str,
    quoted: bool,
}

const QUOTES: [char; 5] = ['"', '\u{201c}', '\u{201d}', '\u{201e}', '\u{201f}'];

/// Takes the next thing off the front. What is left keeps the space before it.
fn next(text: &str) -> (Chunk<'_>, &str) {
    let mut rest = text;
    let mut not = false;
    if let Some(after) = rest.strip_prefix('-')
        && after.starts_with(|c: char| c.is_alphanumeric() || QUOTES.contains(&c))
    {
        (not, rest) = (true, after);
    }
    let mut key = None;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'));
    if let Some((name, after)) =
        end.and_then(|end| rest[end..].strip_prefix(':').map(|a| (&rest[..end], a)))
    {
        // `https://` and `10:30` are not facts, and neither is a ref.
        let fine = name.starts_with(char::is_alphabetic) && name.len() <= 40 && name != "node";
        if fine && !after.starts_with("//") {
            (key, rest) = (Some(name), after);
        }
    }
    if let Some(inside) = rest.strip_prefix(QUOTES) {
        let end = inside.find(QUOTES).unwrap_or(inside.len());
        let after = inside[end..].strip_prefix(QUOTES).unwrap_or("");
        let value = &inside[..end];
        // Not closed yet, so it is still being typed.
        let quoted = true;
        return (
            Chunk {
                not,
                key,
                value,
                quoted,
            },
            after,
        );
    }
    let end = rest.find(|c: char| c.is_whitespace() || QUOTES.contains(&c));
    let (value, after) = rest.split_at(end.unwrap_or(rest.len()));
    let quoted = false;
    (
        Chunk {
            not,
            key,
            value,
            quoted,
        },
        after,
    )
}

impl Chunk<'_> {
    fn add(self, out: &mut Typed, typing: bool, around: &Around<'_>) {
        let Some(key) = self.key else {
            let terms = terms(self.value, self.quoted, typing && !self.quoted, around);
            if self.not {
                let all = terms.iter().map(|term| closed(term).expr(Table::Names));
                out.not.extend(all);
            } else {
                out.terms.extend(terms);
            }
            return;
        };
        let name = key.to_lowercase();
        if self.value.is_empty() {
            // `from:` and nothing yet.
            return;
        }
        match name.as_str() {
            "in" if !self.not => out.places.push(self.value.to_owned()),
            "kind" | "type" if !self.not => out.kinds.push(self.value.to_lowercase()),
            "before" | "after" | "since" | "on" if !self.not => match day(self.value, around) {
                Some((from, to)) => {
                    let first =
                        |old: Option<Time>, new| Some(old.map_or(new, |old: Time| old.max(new)));
                    let last =
                        |old: Option<Time>, new| Some(old.map_or(new, |old: Time| old.min(new)));
                    if name != "before" {
                        out.from = first(out.from, from);
                    }
                    match name.as_str() {
                        "before" => out.to = last(out.to, from),
                        "on" => out.to = last(out.to, to),
                        _ => {}
                    }
                }
                // Half a date, while it is typed.
                None if typing => {}
                None => out.terms.extend(terms(self.value, true, false, around)),
            },
            _ => {
                let fact = self.fact(&name, typing, around);
                match (fact, self.not) {
                    (Some(fact), true) => out.not.push(fact),
                    (Some(fact), false) => out.facts.push(fact),
                    (None, _) => {}
                }
            }
        }
    }

    /// `from:dana`, or anything else like it.
    fn fact(&self, name: &str, typing: bool, around: &Around<'_>) -> Option<Expr> {
        let words = Words::of(self.value);
        let open = typing && !self.quoted;
        if matches!(name, "has" | "is") {
            let what = tags::name(self.value);
            let word = tags::has(&what);
            // `has:fi` is on its way to `has:file`.
            return (!what.is_empty()).then_some(match open && what.len() > 1 {
                true => Expr::Start(word),
                false => Expr::Word(word),
            });
        }
        if words.is_empty() {
            return None;
        }
        let people = called(self.value, around.people);
        if matches!(name, "with" | "who" | "person") {
            let mut any = vec![person(&people)];
            any.push(Expr::All(value(&tags::name("who"), &words)));
            return Some(Expr::Any(any));
        }
        let key = tags::name(if name == "by" { "from" } else { name });
        let mut any = vec![Expr::All(value(&key, &words))];
        for person in &people {
            any.push(Expr::Word(tags::fact(&key, person.id.as_str())));
            if let Some(email) = &person.email {
                any.push(Expr::All(value(&key, &Words::of(email))));
            }
        }
        const KNOWN: [&str; 4] = ["from", "to", "by", "cc"];
        if !KNOWN.contains(&name) {
            // Perhaps it was only a text with a colon in it.
            let mut both: Vec<String> = Words::of(name).iter().map(str::to_owned).collect();
            both.extend(words.iter().map(str::to_owned));
            any.push(Expr::Phrase(both, open));
        }
        Some(Expr::Any(any))
    }
}

/// Every word of a value, as a fact.
fn value(key: &str, words: &Words) -> Vec<Expr> {
    let all = words.iter().map(|word| tags::fact(key, word));
    all.map(|word| match word.chars().count() > key.len() + 2 {
        true => Expr::Start(word),
        false => Expr::Word(word),
    })
    .collect()
}

/// Whatever one user wrote, sent or made: here, or from their mail address.
pub(crate) fn by(user: &UserId, people: &[Person]) -> Expr {
    let mut any = vec![Expr::Word(tags::fact("from", user.as_str()))];
    let them = people.iter().find(|person| person.id == *user);
    if let Some(email) = them.and_then(|person| person.email.as_ref()) {
        any.push(Expr::All(value("from", &Words::of(email))));
    }
    Expr::Any(any)
}

/// Anything by or about one of these.
fn person(people: &[&Person]) -> Expr {
    let mut any = Vec::new();
    for person in people {
        any.push(Expr::Word(tags::user(person.id.as_str())));
        if let Some(email) = &person.email {
            let words = Words::of(email);
            any.extend(["from", "to"].map(|key| Expr::All(value(key, &words))));
        }
    }
    Expr::Any(any)
}

/// Everybody whose name, folder or ID this is, or the start of.
pub(crate) fn called<'a>(text: &str, people: &'a [Person]) -> Vec<&'a Person> {
    let asked = Words::of(&tidy(text));
    let asked: Vec<&str> = asked.iter().collect();
    if asked.is_empty() {
        return vec![];
    }
    let is = |person: &&Person| {
        let (name, handle) = (Words::of(&tidy(&person.name)), Words::of(&person.handle));
        let has = |word: &&str| {
            name.iter()
                .chain(handle.iter())
                .any(|it| it.starts_with(word))
        };
        person.id.as_str() == text || asked.iter().all(has)
    };
    people.iter().filter(is).collect()
}

/// The same term, already typed to its end.
fn closed(term: &Term) -> Term {
    Term {
        open: false,
        people: vec![],
        ..term.clone()
    }
}

fn terms(text: &str, quoted: bool, typing: bool, around: &Around<'_>) -> Vec<Term> {
    let words = Words::of(text);
    if quoted {
        let mut all: Vec<String> = words.iter().map(str::to_owned).collect();
        // The end of `東京都` is `都`, and in a text it would be a part of a pair.
        let wide = !words.is_empty() && words.place(words.len() - 1).wide;
        if wide && all.len() > 1 {
            all.pop();
        }
        if all.is_empty() {
            return vec![];
        }
        return vec![Term {
            joined: all.concat(),
            open: wide && all.last().is_some_and(|w| w.chars().count() == 1),
            words: all,
            quoted: true,
            ..Term::default()
        }];
    }
    let mut out = Vec::new();
    let last = words.len();
    for unit in words.units() {
        let ends = unit.end == last;
        let wide = words.place(unit.start).wide;
        let mut all: Vec<String> = unit.clone().map(|at| words.get(at).to_owned()).collect();
        if wide {
            if all.len() > 1 {
                all.pop();
            }
            let single = all.len() == 1 && all[0].chars().count() == 1;
            out.push(Term {
                joined: all.concat(),
                words: all,
                open: single,
                wide: true,
                ..Term::default()
            });
            continue;
        }
        let joined = words.joined(unit);
        let long = joined.chars().count();
        let people = match long >= 3 && all.len() == 1 {
            true => called(&joined, around.people)
                .iter()
                .map(|p| p.id.clone())
                .collect(),
            false => vec![],
        };
        out.push(Term {
            open: long >= 3 || (ends && typing),
            soft: long == 1 && joined.chars().all(char::is_alphabetic),
            words: all,
            joined,
            people,
            ..Term::default()
        });
    }
    out
}

const DAY: Time = 24 * 60 * 60 * 1000;

/// When a day, month or year starts and ends, on the clock of whoever asked.
fn day(text: &str, around: &Around<'_>) -> Option<(Time, Time)> {
    let ahead = Time::from(around.ahead) * 60_000;
    let today = (around.now + ahead).div_euclid(DAY);
    let days = |from: i64, to: i64| Some((from * DAY - ahead, to * DAY - ahead));
    match text.to_lowercase().as_str() {
        "today" => return days(today, today + 1),
        "yesterday" => return days(today - 1, today),
        "tomorrow" => return days(today + 1, today + 2),
        _ => {}
    }
    let mut parts = text.split('-');
    let mut number = |digits: usize| -> Option<Option<i64>> {
        match parts.next() {
            None => Some(None),
            Some(part) => {
                let fine = part.len() <= digits && part.bytes().all(|b| b.is_ascii_digit());
                Some(Some(part.parse().ok().filter(|_| fine)?))
            }
        }
    };
    let (year, month, date) = (number(4)??, number(2)?, number(2)?);
    if parts.next().is_some() || !(1000..=9999).contains(&year) {
        return None;
    }
    match (month, date) {
        (None, _) => days(count(year, 1, 1), count(year + 1, 1, 1)),
        (Some(month @ 1..=12), None) => {
            let next = if month == 12 {
                (year + 1, 1)
            } else {
                (year, month + 1)
            };
            days(count(year, month, 1), count(next.0, next.1, 1))
        }
        (Some(month @ 1..=12), Some(date @ 1..=31)) => {
            let day = count(year, month, date);
            days(day, day + 1)
        }
        _ => None,
    }
}

/// Days from 1970 to a day.
/// <https://howardhinnant.github.io/date_algorithms.html#days_from_civil>
fn count(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Time = 1_798_113_600_000; // 2026-12-24, noon

    fn typed(text: &str) -> Typed {
        let person = |id: &str, handle: &str, name: &str| Person {
            id: id.parse().unwrap(),
            handle: handle.into(),
            name: name.into(),
            email: Some(format!("{handle}@harbor.example")),
            off: false,
        };
        let people = [
            person("u1", "dana", "Dana Reyes"),
            person("u2", "sam", "Sam Okafor"),
        ];
        let around = Around {
            people: &people,
            now: NOW,
            ahead: 60,
        };
        read(text, &around)
    }

    fn sql(text: &str) -> String {
        let all = typed(text)
            .terms
            .iter()
            .map(|t| t.expr(Table::Bodies))
            .collect();
        Expr::All(all).sql().unwrap_or_default()
    }

    #[test]
    fn words_phrases_and_what_to_leave_out() {
        assert_eq!(sql("Harbor plan"), r#"("harbor"* AND "plan"*)"#);
        assert_eq!(
            sql(r#""harbor master" x9"#),
            r#"("harbor master" AND "x9")"#
        );
        assert_eq!(
            sql("harbor-master"),
            r#"("harbor master"* OR "harbormaster"*)"#
        );
        assert_eq!(sql("東京都"), r#""東京 京都""#);
        assert_eq!(sql("東"), r#""東"*"#);
        assert_eq!(sql("invoices"), r#"("invoices"* OR "invoice")"#);
        assert_eq!(sql("dana"), r#"("dana"* OR "u=u1")"#);
        let it = typed("harbor -draft -\"old plan\" - x-y");
        assert_eq!(it.not.len(), 2);
        assert_eq!(
            it.terms.len(),
            2,
            "a single dash is nothing: {:?}",
            it.terms
        );
        // A word that was only just begun leaves nothing out.
        assert!(typed("harbor m").terms[1].soft);
        assert!(!typed("m").terms[0].soft);
    }

    #[test]
    fn facts_kinds_and_places() {
        let it = typed("from:dana has:files in:projects kind:Cal harbor");
        assert_eq!(it.terms.len(), 1);
        assert_eq!(it.places, ["projects"]);
        assert_eq!(it.kinds, ["cal"]);
        let from = it.facts[0].sql().unwrap();
        assert!(
            from.contains(r#""from=dana"*"#) && from.contains(r#""from=u1""#),
            "{from}"
        );
        assert_eq!(it.facts[1].sql().unwrap(), r#""has=file""#);
        // Not a fact at all, so it is looked for as text as well.
        let it = typed("status:done");
        assert!(it.facts[0].sql().unwrap().contains(r#""status done"*"#));
        assert_eq!(typed("-is:done").not.len(), 1);
        assert_eq!(typed("from:").facts.len(), 0);
        assert_eq!(typed("https://harbor.example/a").facts.len(), 0);
        assert_eq!(typed("10:30 node:k29x").facts.len(), 0);
    }

    #[test]
    fn days_are_those_of_whoever_asks() {
        let midnight = NOW - 13 * 3_600_000; // It is one hour later there.
        let on = typed("on:today plan");
        assert_eq!((on.from, on.to), (Some(midnight), Some(midnight + DAY)));
        assert_eq!(typed("on:2026-12-24 ").from, Some(midnight));
        assert_eq!(typed("before:2026-12-24 ").to, Some(midnight));
        let year = typed("after:2026 before:2027 ");
        assert_eq!(year.to.unwrap() - year.from.unwrap(), 365 * DAY);
        assert_eq!(
            typed("on:2024-02 ").to.unwrap() - typed("on:2024-02 ").from.unwrap(),
            29 * DAY
        );
        assert_eq!(typed("before:2026-13-90 ").to, None);
        assert_eq!(typed("before:soon ").terms.len(), 1);
    }

    #[test]
    fn nothing_typed_is_an_error() {
        for text in [
            "",
            " ",
            "\"",
            "-",
            "-\"",
            ":",
            "::",
            "a:",
            "-a:\"",
            "\"\"",
            "from:\"dana",
            "''",
            "*",
            "( OR )",
            "\u{0}",
        ] {
            let it = typed(text);
            for term in &it.terms {
                for table in [Table::Names, Table::Bodies] {
                    let _ = (term.expr(table).sql(), term.loose(table).sql());
                }
            }
        }
        assert!(typed(&"word ".repeat(10_000)).terms.len() <= MOST);
        assert_eq!(typed("\"harbor ma").terms[0].words, ["harbor", "ma"]);
    }
}
