//! What somebody may have meant: typing mistakes, the second half of a compound,
//! and two words that were written as one.
//!
//! Guesses are only made when there is next to nothing for what was typed. The
//! list of words is that of the whole index. So before a guess counts for
//! anything, there has to be a text with it that the person can open. Otherwise
//! hidden words could push out the one they meant.

use crate::ask::{Table, Term};
use crate::db::Result;
use crate::expr::Expr;
use crate::find::Look;
use rusqlite::Connection;

/// Words with more letters than this are not guessed.
pub(crate) const LONGEST: usize = 24;
/// The most guesses for one word, of those that lead somewhere.
const MOST: usize = 24;

/// Adds guesses to every term that can have some.
pub(crate) fn guess(look: &mut Look<'_, '_>, terms: &mut [Term]) -> Result<()> {
    for term in terms.iter_mut().filter(|term| !term.quoted && !term.wide) {
        let word = &term.joined;
        let long = word.chars().count();
        if !(4..=LONGEST).contains(&long) || !word.chars().all(char::is_alphabetic) {
            continue;
        }
        let mut all = near(look.conn(), word, term.open)?;
        all.extend(ending(look.conn(), word)?);
        all.extend(apart(look.conn(), word)?);
        // In an order that does not depend on what else there is.
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all.dedup_by(|a, b| a.0 == b.0);
        let mut guesses = Vec::new();
        for (words, good) in all {
            let expr = match words.as_slice() {
                [one] if one == word => continue,
                [one] => Expr::Word(one.clone()),
                all => Expr::Phrase(all.to_vec(), false),
            };
            if look.leads_somewhere(&expr)? {
                guesses.push((words, good));
                if guesses.len() == MOST {
                    break;
                }
            }
        }
        term.guesses = guesses;
    }
    Ok(())
}

type Guess = (Vec<String>, f32);

/// Words that are nearly this one. People rarely get the first letter wrong, so
/// only the ones with the first or the second of what was typed are compared.
fn near(conn: &Connection, word: &str, open: bool) -> Result<Vec<Guess>> {
    let want: Vec<char> = word.chars().collect();
    let most = if want.len() < 8 { 1 } else { 2 };
    let mut firsts = vec![want[0], want[1]];
    firsts.dedup();
    let mut out = Vec::new();
    for first in firsts {
        let mut ask = conn.prepare_cached(
            "SELECT word FROM words WHERE word >= ?1 AND word < ?2 AND length(word) >= ?3",
        )?;
        let after = char::from_u32(first as u32 + 1).unwrap_or(char::MAX);
        let least = want.len() - most;
        let mut rows = ask.query((first.to_string(), after.to_string(), least as i64))?;
        let mut other = Vec::new();
        while let Some(row) = rows.next()? {
            let text = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
            other.clear();
            other.extend(text.chars());
            let fits = other.len() <= if open { LONGEST } else { want.len() + most };
            // Facts and numbers are in the same list.
            if !fits || !other.iter().all(|c| c.is_alphabetic()) {
                continue;
            }
            let whole = distance(&want, &other, most);
            if let Some(steps) = whole {
                let good = 0.72 - 0.16 * steps as f32;
                out.push((vec![text.to_owned()], good));
            } else if open && want.len() >= 5 && other.len() > want.len() {
                // The start of a longer word, with one mistake in it.
                let starts = (want.len() - 1..=want.len() + 1).filter_map(|end| other.get(..end));
                if starts
                    .filter_map(|start| distance(&want, start, 1))
                    .next()
                    .is_some()
                {
                    out.push((vec![text.to_owned()], 0.42));
                }
            }
        }
    }
    Ok(out)
}

/// Compounds that end with a word: `hafenplan` for `plan`.
fn ending(conn: &Connection, word: &str) -> Result<Vec<Guess>> {
    let back: String = word.chars().rev().collect();
    let after = format!("{back}\u{10ffff}");
    let mut ask = conn.prepare_cached("SELECT word FROM sdrow WHERE word > ?1 AND word < ?2")?;
    let rows = ask.query_map((back, after), |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push((vec![row?.chars().rev().collect()], 0.5));
    }
    Ok(out)
}

/// `harborplan` for `harbor plan`.
fn apart(conn: &Connection, word: &str) -> Result<Vec<Guess>> {
    let mut out = Vec::new();
    let mut known = conn.prepare_cached("SELECT 1 FROM words WHERE word = ?1")?;
    for (at, _) in word.char_indices().skip(3) {
        let (one, two) = word.split_at(at);
        if two.chars().count() >= 3 && known.exists([one])? && known.exists([two])? {
            out.push((vec![one.to_owned(), two.to_owned()], 0.85));
        }
    }
    Ok(out)
}

/// How many letters have to be added, left out, changed or swapped with the next
/// one. `None` if it is more than `most`.
fn distance(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut now = vec![i; b.len() + 1];
        let mut least = i;
        for j in 1..=b.len() {
            let same = a[i - 1] == b[j - 1];
            let mut steps = (last[j - 1] + usize::from(!same))
                .min(last[j] + 1)
                .min(now[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                steps = steps.min(before[j - 2] + 1);
            }
            now[j] = steps;
            least = least.min(steps);
        }
        if least > most {
            return None;
        }
        before = std::mem::replace(&mut last, now);
    }
    Some(last[b.len()]).filter(|steps| *steps <= most)
}

/// The question for one table with every term as it could have been meant, but
/// without one of them.
pub(crate) fn without(terms: &[Term], left_out: Option<usize>, table: Table) -> Expr {
    let all = terms
        .iter()
        .enumerate()
        .filter(|(at, term)| !term.soft && Some(*at) != left_out);
    Expr::All(all.map(|(_, term)| term.loose(table)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_mistakes_are_small() {
        let steps = |a: &str, b: &str| {
            let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
            distance(&a, &b, 2)
        };
        assert_eq!(steps("harbor", "harbor"), Some(0));
        assert_eq!(steps("harbro", "harbor"), Some(1), "two letters swapped");
        assert_eq!(steps("harbour", "harbor"), Some(1));
        assert_eq!(steps("habor", "harbor"), Some(1));
        assert_eq!(steps("budgte", "budget"), Some(1));
        assert_eq!(steps("invocie", "invoices"), Some(2));
        assert_eq!(steps("harbor", "budget"), None);
        assert_eq!(steps("", "ab"), Some(2));
    }
}
