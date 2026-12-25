//! Words in the index that nobody typed: facts, kinds, people and places. None of
//! them can be mistaken for a word of a text, because those have only letters and
//! digits.

use crate::map::Num;
use crate::words::{Words, tidy};
use nbk_driver::{Fields, Value};

/// The most words of one fact.
const MOST: usize = 60;

/// The kind of node. One character, so it takes little room.
pub(crate) fn kind(number: u16) -> String {
    let c = char::from_u32(0xe000 + u32::from(number.min(0x18ff)));
    c.into_iter().collect()
}

/// Something that is straight in this node.
pub(crate) fn inside(num: Num) -> String {
    number(0x10_0000, num)
}

/// This very node, or a record in it.
pub(crate) fn of(num: Num) -> String {
    number(0x10_1000, num)
}

fn number(first: u32, num: Num) -> String {
    let (high, low) = (first + (num >> 16), 0xf_0000 + (num & 0xffff));
    [high, low].into_iter().filter_map(char::from_u32).collect()
}

/// A user it is by or about.
pub(crate) fn user(id: &str) -> String {
    format!("u={id}")
}

/// The start of a word, for the ones that are too short to look up which words
/// start with them.
pub(crate) fn start(letters: &str) -> String {
    format!("~{letters}")
}

/// The start of the first word of a title.
pub(crate) fn first(letters: &str) -> String {
    format!("^{letters}")
}

/// Several words that were written together, in one piece.
pub(crate) fn join(words: &str) -> String {
    format!("+{words}")
}

/// Whether this is a word of a text, and none of what is made in here.
pub(crate) fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_alphanumeric)
}

/// Up to this many letters, the start of a word is in the index itself.
pub(crate) const SHORT: usize = 4;

/// The first so many letters of a word, if it has that many.
pub(crate) fn letters(word: &str, count: usize) -> Option<&str> {
    let mut ends = word.char_indices().map(|(at, _)| at).chain([word.len()]);
    ends.nth(count).map(|end| &word[..end])
}

/// The whole of a title in one piece, to find what is called exactly this.
pub(crate) fn whole(title: &Words) -> String {
    format!("={}", title.joined(0..title.len()))
}

/// The name of a fact, the same for one and for several.
pub(crate) fn name(text: &str) -> String {
    let text: String = tidy(text)
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .flat_map(char::to_lowercase)
        .collect();
    match text.strip_suffix('s') {
        Some(one) if one.len() > 2 && !one.ends_with('s') => one.to_owned(),
        _ => text,
    }
}

/// `from=dana` for a word of a fact.
pub(crate) fn fact(name: &str, word: &str) -> String {
    format!("{name}={word}")
}

/// `has=file` for a fact that holds, whatever it says.
pub(crate) fn has(what: &str) -> String {
    format!("has={what}")
}

/// Everything there is to ask about some facts.
pub(crate) fn facts(all: &Fields) -> Vec<String> {
    let mut out = Vec::new();
    for (key, value) in all {
        let key = name(key);
        if key.is_empty() {
            continue;
        }
        let before = out.len();
        read(&key, value, &mut out);
        if key != "has" && out.len() > before && *value != Value::Bool(false) {
            out.push(has(&key));
        }
    }
    out.sort();
    out.dedup();
    out
}

fn read(key: &str, value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Null | Value::Object(_) => {}
        Value::Bool(it) => out.push(fact(key, if *it { "true" } else { "false" })),
        Value::Number(it) if it.as_f64() == Some(0.0) && key != "has" => {}
        Value::Number(it) => {
            // `9.5` is `9 5` in a text as well.
            let text = it.to_string();
            out.extend(Words::of(&text).iter().map(|word| fact(key, word)));
        }
        Value::String(text) => {
            let text = tidy(text);
            if key == "has" {
                out.push(fact(key, &name(&text)));
                return;
            }
            let words = Words::of(&text);
            let joins = words.joins();
            let more = words
                .others()
                .chain(joins.iter().map(|(join, _)| join.as_str()));
            let all = words.iter().chain(more);
            out.extend(all.take(MOST).map(|word| fact(key, word)));
            // The ID of a user, or of anything else, in one piece.
            let id = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
            if !text.is_empty() && text.len() <= 64 && text.chars().all(id) {
                out.push(fact(key, &text));
            }
        }
        Value::Array(all) => {
            for one in all.iter().take(MOST) {
                read(key, one, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    #[test]
    fn facts_become_words_nobody_types() {
        let Value::Object(all) = json!({
            "from": "Dana Reyes <dana@harbor.example>",
            "files": ["plan.pdf"],
            "has": ["links", "file"],
            "who": "usr_9-x",
            "done": false,
            "unread": true,
            "stars": 0,
            "note": null,
        }) else {
            unreachable!()
        };
        let all = facts(&all);
        for there in [
            "from=dana",
            "from=reyes",
            "has=from",
            "file=pdf",
            "has=file",
        ] {
            assert!(all.iter().any(|t| t == there), "{there} in {all:?}");
        }
        for there in ["has=link", "who=usr_9-x", "done=false", "has=unread"] {
            assert!(all.iter().any(|t| t == there), "{there} in {all:?}");
        }
        for not in ["has=done", "has=star", "has=note"] {
            assert!(!all.iter().any(|t| t == not), "{not} in {all:?}");
        }
    }

    #[test]
    fn numbers_take_two_characters_and_are_all_different() {
        assert_eq!(kind(3).chars().count(), 1);
        let nums = [1, 65_535, 65_536, crate::map::MOST - 1];
        let mut all: Vec<_> = nums.iter().flat_map(|n| [inside(*n), of(*n)]).collect();
        assert!(all.iter().all(|t| t.chars().count() == 2));
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 8);
    }
}
