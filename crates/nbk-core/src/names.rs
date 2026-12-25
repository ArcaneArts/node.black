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
    if has_invisible(name) {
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

/// Whether a name has something in it that nobody can see. With one, a second
/// `dana` looks exactly like the first in every dialog. Others turn the direction
/// of what follows, and make `gpj.exe` look like `exe.jpg`.
///
/// A few are allowed where they are part of how something is written: between two
/// letters of Persian, or in the emoji for a family or a flag.
pub fn has_invisible(name: &str) -> bool {
    let mut before = None;
    let mut rest = name.chars().peekable();
    while let Some(c) = rest.next() {
        let foreign = |other: Option<char>| other.is_some_and(|c| !c.is_ascii() && !is_hidden(c));
        let after = rest.peek().copied();
        let fine = match c {
            // Joins two characters, or keeps them apart.
            '\u{200c}' | '\u{200d}' => {
                let shown = |c: Option<char>| foreign(c) || c == Some('\u{fe0f}');
                shown(before) && foreign(after)
            }
            // How an emoji is drawn, also the one that is a digit on a key.
            '\u{fe0e}' | '\u{fe0f}' => foreign(before) || after == Some('\u{20e3}'),
            // Which country, after a black flag.
            '\u{e0020}'..='\u{e007f}' => {
                matches!(before, Some('\u{1f3f4}' | '\u{e0020}'..='\u{e007f}'))
            }
            c => !c.is_control() && !is_hidden(c),
        };
        if !fine {
            return true;
        }
        before = Some(c);
    }
    false
}

/// What Unicode calls default ignorable: characters that a program may leave out
/// when it draws a text.
fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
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
