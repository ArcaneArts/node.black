//! What a bare word means. In YAML that depends on who reads it: `no` is a word
//! today and was a "no" before 2009, and many programs still read it the old way.

use crate::What;

const PAIRS: [(&str, &str); 3] = [("true", "false"), ("yes", "no"), ("on", "off")];

/// Lower case, with a capital, or all capitals. Not `tRUE`.
fn is_like(text: &str, word: &str) -> bool {
    let mut letters = text.chars();
    let capital = letters
        .next()
        .is_some_and(|first| first.is_ascii_uppercase());
    let rest = letters.as_str();
    text.eq_ignore_ascii_case(word)
        && (rest.chars().all(|c| c.is_ascii_lowercase())
            || (capital && rest.chars().all(|c| c.is_ascii_uppercase())))
}

/// Whether a word says yes or no, and which.
pub fn truth(text: &str) -> Option<bool> {
    PAIRS.iter().find_map(|(yes, no)| match text {
        _ if is_like(text, yes) => Some(true),
        _ if is_like(text, no) => Some(false),
        _ => None,
    })
}

/// Yes or no, in the words and the letters of the one before.
pub fn yes_or_no(on: bool, like: &str) -> String {
    let used = |(yes, no): &&(&str, &str)| is_like(like, yes) || is_like(like, no);
    let (yes, no) = PAIRS.iter().find(used).unwrap_or(&PAIRS[0]);
    let word = if on { yes } else { no };
    let mut letters = like.chars();
    match (letters.next(), letters.next()) {
        (Some(a), Some(b)) if a.is_ascii_uppercase() && b.is_ascii_uppercase() => {
            word.to_ascii_uppercase()
        }
        (Some(a), _) if a.is_ascii_uppercase() => word[..1].to_ascii_uppercase() + &word[1..],
        _ => (*word).to_owned(),
    }
}

/// What a value in a format without kinds looks like.
pub fn loose(text: &str) -> What {
    if truth(text).is_some() {
        What::Bool
    } else if is_plain_number(text) {
        What::Number
    } else {
        What::Text
    }
}

/// `80`, `-1.5`. Not `007`, which is more likely a name.
fn is_plain_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let all = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    all(whole) && all(part) && (whole.len() == 1 || !whole.starts_with('0')) && text.len() < 16
}

/// What a bare word in YAML is.
pub fn yaml(text: &str) -> What {
    if is_nothing(text) {
        What::Nothing
    } else if truth(text).is_some() {
        What::Bool
    } else if is_number(text) {
        What::Number
    } else if is_date(text) {
        What::Date
    } else {
        What::Text
    }
}

/// Whether any reader of YAML could take a bare word for something else than
/// text. Then it needs quotes.
pub fn is_ambiguous(text: &str) -> bool {
    yaml(text) != What::Text
        || matches!(text, "y" | "Y" | "n" | "N" | "=" | "<<" | "-" | "?" | ":")
        || is_minutes(text)
}

fn is_nothing(text: &str) -> bool {
    matches!(text, "" | "~" | "null" | "Null" | "NULL")
}

fn unsigned(text: &str) -> &str {
    text.strip_prefix(['-', '+']).unwrap_or(text)
}

fn is_number(text: &str) -> bool {
    let text = unsigned(text);
    if matches!(text, ".inf" | ".Inf" | ".INF" | ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    let of = |rest: &str, digits: &str| {
        !rest.trim_matches('_').is_empty() && rest.chars().all(|c| c == '_' || digits.contains(c))
    };
    if let Some(rest) = text.strip_prefix("0x") {
        return of(rest, "0123456789abcdefABCDEF");
    }
    if let Some(rest) = text.strip_prefix("0o") {
        return of(rest, "01234567");
    }
    if let Some(rest) = text.strip_prefix("0b") {
        return of(rest, "01");
    }
    let (start, power) = match text.split_once(['e', 'E']) {
        Some((start, power)) => (start, Some(unsigned(power))),
        None => (text, None),
    };
    let (whole, part) = match start.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (start, None),
    };
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit() || b == b'_');
    let begins = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
    let any = begins(whole) || (whole.is_empty() && part.is_some_and(begins));
    any && digits(whole)
        && part.is_none_or(digits)
        && power.is_none_or(|power| begins(power) && power.bytes().all(|b| b.is_ascii_digit()))
}

/// `22:22` was 1342 once, as minutes and seconds.
fn is_minutes(text: &str) -> bool {
    let mut parts = unsigned(text).split(':');
    let digits =
        |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'_');
    let first = parts.next().is_some_and(digits);
    let rest: Vec<&str> = parts.collect();
    let last = rest.len().wrapping_sub(1);
    let small = |(at, text): (usize, &&str)| {
        let text = if at == last {
            text.split('.').next().unwrap_or_default()
        } else {
            text
        };
        text.len() <= 2 && digits(text) && text.parse::<u8>().is_ok_and(|n| n < 60)
    };
    first && !rest.is_empty() && rest.iter().enumerate().all(small)
}

/// `2026-12-24`, and the same with a time.
fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut digits = |least: usize, most: usize| {
        let many = bytes[at..]
            .iter()
            .take(most)
            .take_while(|b| b.is_ascii_digit())
            .count();
        at += many;
        let sign = bytes.get(at).copied();
        at += usize::from(sign.is_some());
        (many >= least).then_some((sign, at))
    };
    let Some((Some(b'-'), _)) = digits(4, 4) else {
        return false;
    };
    let Some((Some(b'-'), _)) = digits(1, 2) else {
        return false;
    };
    let Some((sign, end)) = digits(1, 2) else {
        return false;
    };
    match sign {
        None => true,
        Some(b'T' | b't' | b' ' | b'\t') => is_clock(text[end..].trim_start()),
        _ => false,
    }
}

/// `10:30:00.5Z`, `10:30:00 +02:00`.
fn is_clock(text: &str) -> bool {
    let mut parts = text.splitn(3, ':');
    let short =
        |text: &str| matches!(text.len(), 1 | 2) && text.bytes().all(|b| b.is_ascii_digit());
    let (Some(hour), Some(minute), Some(rest)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let second = rest[..end].split('.').next().unwrap_or_default();
    let zone = rest[end..].trim_start();
    let away = |zone: &str| {
        let zone = zone.strip_prefix(['-', '+']);
        zone.is_some_and(|zone| zone.split(':').all(short) && zone.split(':').count() <= 2)
    };
    short(hour) && short(minute) && short(second) && (zone.is_empty() || zone == "Z" || away(zone))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_yaml() {
        for text in [
            "1", "-1", "1.20", "0x1F", "0o17", "017", "0b11", "1_000", "1e3", "1.5E-3", ".5", "1.",
            ".inf", "-.INF", ".nan",
        ] {
            assert_eq!(yaml(text), What::Number, "{text}");
        }
        for text in [
            "2026-12-24",
            "2026-1-2",
            "2026-12-24T10:30:00Z",
            "2026-12-24 10:30:00.25 +02:00",
            "2001-12-14t21:59:43.10-05:00",
        ] {
            assert_eq!(yaml(text), What::Date, "{text}");
        }
        for text in ["true", "True", "TRUE", "no", "No", "NO", "on", "OFF"] {
            assert_eq!(yaml(text), What::Bool, "{text}");
        }
        for text in [
            "1.2.3",
            "8080:80",
            "nope",
            "tRue",
            "0x",
            "1e",
            "e3",
            ".",
            "-",
            "2026-12",
            "2026-12-24x",
            "2026-12-24T10",
            "_1",
            "1-2",
            "+",
            "0xZZ",
            "é",
        ] {
            assert_eq!(yaml(text), What::Text, "{text}");
        }
        for text in ["22:22", "1:30:00", "y", "N", "<<", "=", "", "~"] {
            assert!(is_ambiguous(text), "{text}");
        }
        for text in ["8080:80", "a:b", "1:2:x", "no way", "yes!"] {
            assert!(!is_ambiguous(text), "{text}");
        }
    }

    #[test]
    fn yes_in_the_words_of_before() {
        let all = [
            ("true", "false"),
            ("False", "False"),
            ("YES", "NO"),
            ("On", "Off"),
            ("off", "off"),
            ("7", "false"),
        ];
        for (before, after) in all {
            assert_eq!(yes_or_no(false, before), after);
        }
        assert_eq!(yes_or_no(true, "No"), "Yes");
        assert_eq!(loose("007"), What::Text);
        assert_eq!(loose("-1.5"), What::Number);
    }
}
