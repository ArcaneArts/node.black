//! What things over there are called here.
//!
//! Another server may have names that this tree cannot have: with invisible
//! characters, longer than a disk can keep, or two that differ only in capital
//! letters. Those get one that looks alike, and keep their own over there.

use nbk_core::{LONGEST_NAME, check_name, free_name, has_invisible};

/// Whether something can be named at all in a way that leads back to it.
pub(super) fn can_be_reached(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/')
}

/// The name something gets in the tree. `taken` is asked for
/// [keys](nbk_core::name_key).
pub(super) fn shown(name: &str, taken: impl FnMut(&str) -> bool) -> String {
    let mut fine = name.to_owned();
    if check_name(name).is_err() {
        // One letter at a time, because some are fine next to certain others.
        let one = |c: char| match has_invisible(c.encode_utf8(&mut [0; 4])) {
            true => '_',
            false => c,
        };
        fine = name.chars().map(one).collect();
        if fine.trim().is_empty() {
            fine = "_".repeat(fine.chars().count().max(1));
        }
        fine = shortened(&fine, LONGEST_NAME);
    }
    free_name(&fine, taken)
}

/// A name cut in the middle, so that its ending stays.
fn shortened(name: &str, most: usize) -> String {
    if name.len() <= most {
        return name.to_owned();
    }
    let ending = name.rfind('.').filter(|at| name.len() - at <= 16);
    let ending = &name[ending.unwrap_or(name.len())..];
    let mut end = most - ending.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ending}", &name[..end])
}

/// What ours is called next to theirs, if both were changed: `plan (from
/// Sam).md`. If it is called that already, only another number helps.
pub(super) fn beside(name: &str, who: &str) -> String {
    let who: String = who.chars().filter(|c| *c != '/').take(60).collect();
    let dot = name.rfind('.').filter(|at| *at > 0 && *at + 1 < name.len());
    let (stem, ending) = name.split_at(dot.unwrap_or(name.len()));
    if stem.ends_with(')') && stem.contains(" (from ") {
        return name.to_owned();
    }
    let tail = format!(" (from {who}){ending}");
    let mut end = stem.len().min(LONGEST_NAME.saturating_sub(tail.len()));
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{tail}", &stem[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_from_elsewhere_has_one_here() {
        let free = |name: &str| shown(name, |_| false);
        assert_eq!(free("plan.md"), "plan.md");
        assert_eq!(free("pl\u{7}an\u{200b}.md"), "pl_an_.md");
        assert_eq!(free("  "), "__");
        assert_eq!(free("\u{200b}"), "_");
        let long = format!("{}.jpeg", "ü".repeat(300));
        let short = free(&long);
        assert!(short.len() <= LONGEST_NAME && short.ends_with("ü.jpeg"));
        for name in ["plan.md", "a\nb", " ", &long, "…\u{202e}gpj.exe"] {
            check_name(&free(name)).unwrap_or_else(|e| panic!("{name:?}: {e}"));
        }
        assert_eq!(shown("README", |key| key == "readme"), "README 2");
    }

    #[test]
    fn ours_stands_beside_theirs() {
        assert_eq!(beside("plan.md", "Sam"), "plan (from Sam).md");
        assert_eq!(beside(".env", "Sam"), ".env (from Sam)");
        assert_eq!(beside("plan (from Sam).md", "Lee"), "plan (from Sam).md");
        assert_eq!(beside("a", "S/m"), "a (from Sm)");
        let long = beside(&format!("{}.md", "é".repeat(200)), "Sam");
        assert!(long.len() <= LONGEST_NAME && long.ends_with("é (from Sam).md"));
    }
}
