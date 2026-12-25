//! What a node may be called, and when two names are the same.

use crate::{Error, Result};
use unicode_normalization::UnicodeNormalization;

/// The longest name, in bytes. Linux stops here, and a name that one of your
/// computers cannot write would never arrive there.
pub const LONGEST_NAME: usize = 255;

/// Checks a name for a node, and says what is wrong in words for the person who
/// typed it.
pub fn check_name(name: &str) -> Result<()> {
    let wrong = |why: String| Err(Error::bad_input("name", why));
    if name.trim().is_empty() {
        return wrong("cannot be empty".into());
    }
    if matches!(name, "." | "..") {
        return wrong(format!("cannot be {name:?}, which means a place"));
    }
    if name.contains('/') {
        return wrong("cannot have a slash in it".into());
    }
    if name.chars().any(|c| c.is_control() || turns(c)) {
        return wrong("has invisible characters in it".into());
    }
    if name.len() > LONGEST_NAME {
        return wrong(format!(
            "is too long. It takes {} bytes, and {LONGEST_NAME} is the most every computer can keep",
            name.len()
        ));
    }
    Ok(())
}

/// Characters that turn the direction of what follows. They can make
/// `gpj.exe` look like `exe.jpg`.
fn turns(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Two names with the same key cannot be in the same place.
///
/// Macs and Windows take `README` and `readme` for one file, and Macs do the
/// same with the two ways to write `é`. If the tree had both, one of them would
/// overwrite the other on such a computer.
///
/// Disks do not only compare small letters. To them `straße` is `STRASSE`, and
/// `ﬁle` with one letter for the first two is `file`. Going to capitals and back
/// finds all of those.
pub fn name_key(name: &str) -> String {
    let small = name.nfd().flat_map(char::to_lowercase);
    let capital = small.flat_map(char::to_uppercase);
    capital.flat_map(char::to_lowercase).nfc().collect()
}

/// A name nobody else has here: `plan.md` becomes `plan 2.md`. `taken` is asked
/// for [keys](name_key).
pub fn free_name(name: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    if !taken(&name_key(name)) {
        return name.to_owned();
    }
    // `.profile` has no ending, and neither has `v1.2 last call`.
    let dot = name.rfind('.').filter(|at| {
        let ending = &name[at + 1..];
        *at > 0 && !ending.is_empty() && ending.chars().all(char::is_alphanumeric)
    });
    let (stem, ending) = name.split_at(dot.unwrap_or(name.len()));
    let mut number = 2_u64;
    loop {
        let tail = format!(" {number}{ending}");
        let mut end = stem.len().min(LONGEST_NAME.saturating_sub(tail.len()));
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        let next = format!("{}{tail}", &stem[..end]);
        if !taken(&name_key(&next)) {
            return next;
        }
        number += 1;
    }
}
