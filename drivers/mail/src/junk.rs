//! Junk that is known by what people put there by hand. Each inbox learns by
//! itself, from nobody else and for nobody else.
//!
//! It counts in how many letters of each sort a word was. A new letter is junk if
//! the words in it that say the most were nearly always in junk. That is an old
//! way, and works well for one person's mail (Robinson, 2003).

use crate::Mail;
use crate::arrive::CAME_TO;
use crate::work::{Set, Work};
use nbk_driver::*;
use nbk_formats::mail::Mail as Letter;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// So many of each sort have to be known before anything is guessed.
const ENOUGH: u32 = 5;
/// How sure it has to be. A good letter among the junk is worse than the other way
/// around.
const SURE: f64 = 0.99;
/// How many words of a letter count, the ones that say the most.
const WORDS: usize = 30;
/// How many of a letter are looked at, and how many are kept in all.
const EACH: usize = 1500;
const ALL: usize = 20_000;

/// What is known: how many letters of each sort there were, and in how many of
/// them each word was. Good ones first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Known {
    letters: (u32, u32),
    words: BTreeMap<String, (u32, u32)>,
}

/// Everything in a letter that can say something about it, each once.
fn words(letter: &Letter) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(from) = letter.from.first() {
        let address = from.address.to_lowercase();
        let domain = address.rsplit('@').next().unwrap_or_default();
        out.insert(format!("from:{domain}"));
        out.insert(format!("from:{address}"));
    }
    let split = |text: &str| -> Vec<String> {
        let parts = text.split(|c: char| !(c.is_alphanumeric() || "'-$€".contains(c)));
        let parts = parts.map(|word| word.trim_matches(['\'', '-']).to_lowercase());
        let fits = |word: &String| (3..=30).contains(&word.chars().count());
        parts.filter(fits).take(EACH).collect()
    };
    out.extend(
        split(&letter.subject)
            .iter()
            .map(|word| format!("s:{word}")),
    );
    out.extend(split(&letter.text));
    // Where it wants people to go says more than its words.
    for link in letter.text.split("://").skip(1).take(100) {
        let host = link.split(|c: char| !(c.is_ascii_alphanumeric() || "-.".contains(c)));
        let host = host.into_iter().next().unwrap_or_default().to_lowercase();
        out.insert(format!("to:{host}"));
    }
    out.into_iter().take(EACH).collect()
}

impl Known {
    pub fn read(memo: &Value) -> Self {
        serde_json::from_value(memo.clone()).unwrap_or_default()
    }

    /// Counts a letter, or takes it back out.
    fn count(&mut self, letter: &Letter, junk: bool, by: i64) {
        let add = |count: &mut (u32, u32)| {
            let count = if junk { &mut count.1 } else { &mut count.0 };
            *count = u32::try_from(i64::from(*count) + by).unwrap_or(0);
        };
        add(&mut self.letters);
        for word in words(letter) {
            add(self.words.entry(word).or_default());
        }
        self.words.retain(|_, count| *count != (0, 0));
        // Those that were only seen once say the least.
        let mut least = 1;
        while self.words.len() > ALL {
            self.words.retain(|_, (good, junk)| *good + *junk > least);
            least += 1;
        }
    }

    pub fn is_junk(&self, letter: &Letter) -> bool {
        let (good, junk) = self.letters;
        if good < ENOUGH || junk < ENOUGH {
            return false;
        }
        let share = |count: u32, of: u32| f64::from(count) / f64::from(of);
        let says = |word: &String| {
            let (g, j) = self.words.get(word)?;
            let (in_good, in_junk) = (share(*g, good), share(*j, junk));
            let is = in_junk / (in_junk + in_good);
            // A word that was only seen once or twice is no proof.
            let seen = f64::from(g + j);
            Some((0.5 + seen * is) / (1.0 + seen))
        };
        let mut all: Vec<f64> = words(letter).iter().filter_map(says).collect();
        all.sort_by(|a, b| (b - 0.5).abs().total_cmp(&(a - 0.5).abs()));
        let odds: f64 = all.iter().take(WORDS).map(|p| (p / (1.0 - p)).ln()).sum();
        1.0 / (1.0 + (-odds).exp()) > SURE
    }
}

/// Notes that somebody said what a message is, for the next lesson. Only for what
/// came in at our own door. Another server has its own way of sorting.
pub(crate) fn note(work: &mut Work<'_>, message: &Record, junk: bool) {
    if message.text(CAME_TO).is_empty() {
        return;
    }
    work.put(Record::new("lesson", &message.id).with("junk", junk));
    work.wake("learn", work.cx.now);
}

/// Learns from what people did since the last time.
pub(crate) async fn learn(mail: &Mail, cx: &Cx, memo: Value) -> Result<Outcome> {
    let mut known = Known::read(&memo);
    let mut work = Work::new(cx);
    for lesson in work.all(Query::of("lesson", 0)).await? {
        work.remove("lesson", &lesson.id);
        let Some(mut message) = work.find("message", &lesson.id).await? else {
            continue;
        };
        let sort = if lesson.yes("junk") { "junk" } else { "good" };
        let before = message.text("taught").to_owned();
        if before == sort || message.text("raw").is_empty() {
            continue;
        }
        let raw = cx.blob(message.text("raw")).await?;
        let Some(letter) = mail.reader.mail(&raw).await? else {
            continue;
        };
        if !before.is_empty() {
            known.count(&letter, before == "junk", -1);
        }
        known.count(&letter, sort == "junk", 1);
        message.set("taught", Some(sort));
        work.put(message);
    }
    let mut out = work.take();
    out.memo = serde_json::to_value(&known).map_err(|e| Error::broken(e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(from: &str, subject: &str, text: &str) -> Letter {
        let text = format!("From: {from}\r\nSubject: {subject}\r\n\r\n{text}\r\n");
        nbk_formats::mail::read(text.as_bytes()).unwrap()
    }

    fn taught() -> Known {
        let mut known = Known::default();
        for n in 0..8 {
            let good = letter(
                &format!("kim{n}@yard.test"),
                "The mast",
                &format!("The mast is on the truck, number {n}. Can you be at the yard on Friday?"),
            );
            let junk = letter(
                &format!("win{n}@prize{n}.test"),
                "You have won",
                &format!("Claim your prize of $1000 now at https://prize.test/{n}, winner!"),
            );
            known.count(&good, false, 1);
            known.count(&junk, true, 1);
        }
        known
    }

    #[test]
    fn learns_from_what_people_put_there() {
        let known = taught();
        let prize = letter(
            "new@other.test",
            "Your prize",
            "Winner! Claim it at https://prize.test/x",
        );
        assert!(known.is_junk(&prize));
        assert!(!known.is_junk(&letter(
            "kim@yard.test",
            "Friday",
            "Can you bring the truck to the yard?"
        )));
        // Something it knows nothing about is not junk.
        assert!(!known.is_junk(&letter("a@b.test", "Hallo", "Ganz andere Worte hier drin.")));
        assert!(!known.is_junk(&letter("a@b.test", "", "")));
        // It says nothing before it has seen a few of both.
        let mut young = Known::default();
        for _ in 0..20 {
            young.count(&prize, true, 1);
        }
        assert!(!young.is_junk(&prize));
    }

    #[test]
    fn what_was_taught_can_be_taken_back() {
        let before = taught();
        let mut known = before.clone();
        let odd = letter("x@y.test", "Boat", "A boat like no other");
        known.count(&odd, true, 1);
        assert_ne!(known, before);
        known.count(&odd, true, -1);
        assert_eq!(known, before);
        let written = serde_json::to_value(&known).unwrap();
        assert_eq!(Known::read(&written), known);
        assert_eq!(Known::read(&Value::Null), Known::default());
    }

    #[test]
    fn it_never_grows_without_an_end() {
        let mut known = Known::default();
        for n in 0..40 {
            let text: String = (0..1400).map(|k| format!("w{n}x{k} ")).collect();
            known.count(&letter("a@b.test", "x", &text), true, 1);
        }
        assert!(known.words.len() <= ALL, "{}", known.words.len());
    }
}
