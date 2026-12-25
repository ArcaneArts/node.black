//! Places in a list that people arrange by hand.
//!
//! A place is a text that sorts between its neighbors, so moving a row changes
//! that row and no other. Two people who move different rows at the same time
//! never get in each other's way, and their changes merge.
//!
//! A place is read as a fraction in base 36 with the `0.` left out. It never
//! ends in a zero, so two different texts are always two different places.
//! Digits and small letters only, because records are sorted without looking at
//! the letter case.

const BASE: u32 = 36;
/// How many digits count up when something is added at the end. Room for a
/// billion of them.
const HEAD: usize = 6;

fn digit(c: u8) -> u32 {
    (c as char).to_digit(BASE).unwrap_or_default()
}

fn letter(n: u32) -> char {
    char::from_digit(n % BASE, BASE).unwrap_or('0')
}

/// Whether this is a place at all.
pub(crate) fn valid(place: &str) -> bool {
    let plain = |b: u8| b.is_ascii_digit() || b.is_ascii_lowercase();
    !place.is_empty() && place.bytes().all(plain) && !place.ends_with('0')
}

fn head(place: &str) -> u64 {
    let digits = place.bytes().chain(std::iter::repeat(b'0'));
    digits
        .take(HEAD)
        .fold(0, |n, c| n * u64::from(BASE) + u64::from(digit(c)))
}

fn from_head(mut n: u64, salt: &str) -> String {
    let mut out = vec!['0'; HEAD];
    for c in out.iter_mut().rev() {
        *c = letter((n % u64::from(BASE)) as u32);
        n /= u64::from(BASE);
    }
    let out: String = out.into_iter().collect::<String>() + salt;
    out.trim_end_matches('0').to_owned()
}

/// Halfway between two places. `a` may be empty, for the very start, and `b`
/// missing, for the very end. `a` has to come before `b`.
fn middle(a: &str, b: Option<&str>) -> String {
    let (a, mut out) = (a.as_bytes(), String::new());
    let mut b = b.map(str::as_bytes);
    let mut i = 0;
    loop {
        let low = a.get(i).map_or(0, |c| digit(*c));
        let high = b.map_or(BASE, |b| b.get(i).map_or(0, |c| digit(*c)));
        if high > low + 1 {
            out.push(letter(u32::midpoint(low, high)));
            return out;
        }
        out.push(letter(low));
        if high > low {
            // Past this digit anything goes, as long as it is more than `a`.
            b = None;
        }
        i += 1;
    }
}

/// A few digits that differ from row to row. Two people who add something in
/// the same spot at the same time then still get two different places.
pub(crate) fn salt(id: &str) -> String {
    let hash = crate::field::hash(id);
    let last = 1 + (hash / 1296) % u64::from(BASE - 1);
    let digits = [hash % 36, (hash / 36) % 36, last];
    digits.iter().map(|n| letter(*n as u32)).collect()
}

/// A place between two others. Nothing on the left means before everything, and
/// nothing on the right means after everything.
pub(crate) fn between(a: Option<&str>, b: Option<&str>, salt: &str) -> String {
    let middle_of_all = u64::from(BASE).pow(HEAD as u32) / 2;
    match (a, b) {
        (None, None) => from_head(middle_of_all, salt),
        (Some(a), None) if head(a) + 1 < middle_of_all * 2 => from_head(head(a) + 1, salt),
        (None, Some(b)) if head(b) > 1 => from_head(head(b) - 1, salt),
        (a, b) => {
            let mut place = middle(a.unwrap_or_default(), b);
            // Digits can only be added if that does not go past `b`.
            for _ in 0..4 {
                let salted = format!("{place}{salt}");
                if b.is_none_or(|b| salted.as_str() < b) {
                    return salted;
                }
                place = middle(&place, b);
            }
            place
        }
    }
}

/// Several places between two others, in order.
pub(crate) fn spread(a: Option<&str>, b: Option<&str>, salts: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(salts.len());
    if b.is_none() || a.is_none() {
        // At one of the ends, so that adding many rows keeps places short.
        let mut last = a.map(str::to_owned);
        let mut salts: Vec<_> = salts.iter().collect();
        let front = a.is_none() && b.is_some();
        if front {
            last = b.map(str::to_owned);
            salts.reverse();
        }
        for salt in salts {
            let next = match front {
                true => between(None, last.as_deref(), salt),
                false => between(last.as_deref(), None, salt),
            };
            last = Some(next.clone());
            out.push(next);
        }
        if front {
            out.reverse();
        }
        return out;
    }
    halve(a, b, salts, &mut out);
    out
}

fn halve(a: Option<&str>, b: Option<&str>, salts: &[String], out: &mut Vec<String>) {
    let half = salts.len() / 2;
    let Some(salt) = salts.get(half) else {
        return;
    };
    let place = between(a, b, salt);
    halve(a, Some(&place), &salts[..half], out);
    out.push(place.clone());
    halve(Some(&place), b, &salts[half + 1..], out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn salts(n: usize) -> Vec<String> {
        (0..n).map(|i| salt(&format!("row{i}"))).collect()
    }

    #[test]
    fn stays_between_however_often_it_is_asked() {
        // Always in the same gap, from the left, from the right and in turns.
        for way in 0..3 {
            let (mut a, mut b) = ("i00001".to_owned(), "i00002".to_owned());
            for i in 0..600 {
                let place = between(Some(&a), Some(&b), &salt(&i.to_string()));
                assert!(a < place && place < b, "{a} {place} {b}");
                assert!(valid(&place), "{place}");
                if way == 0 || (way == 2 && i % 2 == 0) {
                    a = place;
                } else {
                    b = place;
                }
            }
            assert!(a.len() < 200, "{}", a.len());
        }
    }

    #[test]
    fn neighbors_that_only_differ_in_length() {
        for (a, b) in [("1", "1001"), ("1", "11"), ("hi", "hi0001"), ("z", "zz1")] {
            let place = between(Some(a), Some(b), "k3f");
            assert!(a < place.as_str() && place.as_str() < b, "{a} {place} {b}");
        }
    }

    #[test]
    fn many_at_the_end_stay_short_and_in_order() {
        let all = spread(Some("i00001abc"), None, &salts(5000));
        assert!(all.is_sorted() && all.iter().all(|p| p.len() <= HEAD + 3 && valid(p)));
        let front = spread(None, Some("i00001abc"), &salts(500));
        assert!(front.is_sorted() && front.last().is_some_and(|p| p.as_str() < "i00001abc"));
    }

    #[test]
    fn many_in_one_gap_are_in_order() {
        let all = spread(Some("i00001"), Some("i00002"), &salts(3000));
        assert_eq!(all.len(), 3000);
        assert!(all.windows(2).all(|two| two[0] < two[1]));
        assert!(
            all.iter()
                .all(|p| p.as_str() > "i00001" && p.as_str() < "i00002")
        );
    }

    #[test]
    fn two_people_in_the_same_spot_get_two_places() {
        let place = |id| between(Some("i00001"), None, &salt(id));
        assert_ne!(place("one"), place("two"));
    }
}
