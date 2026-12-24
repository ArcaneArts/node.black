//! Cutting long texts, so that a result can lead to the right place, and one long
//! text does not cost more than many short ones.

/// How long a section is at most, in bytes.
pub(crate) const LONGEST: usize = 32 * 1024;

/// How long a text that meaning is worked out from should be, in bytes.
const PIECE: usize = 1200;

/// Cuts a text into parts of at most so many bytes, where it hurts least: at an
/// empty line, the end of a line, the end of a sentence, or a space.
fn cut(text: &str, longest: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while rest.len() > longest {
        let mut end = longest;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        // Not so early that there would be many small ones.
        let mut low = end / 2;
        while !rest.is_char_boundary(low) {
            low += 1;
        }
        let near = &rest[low..end];
        let after = |mark: &str| near.rfind(mark).map(|at| low + at + mark.len());
        let marks = ["\n\n", "\n", ". ", "。", " "];
        let at = marks.iter().find_map(|mark| after(mark)).unwrap_or(end);
        let (one, other) = rest.split_at(at);
        out.push(one);
        rest = other;
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(rest);
    }
    out
}

/// The sections of a text, at most so many. Each has a row of its own.
pub(crate) fn sections(text: &str, most: usize) -> Vec<&str> {
    let mut all = cut(text, LONGEST);
    all.truncate(most);
    all
}

/// Cuts a section into pieces that each fit into a small model, as `(first byte,
/// text)`. Always the same for the same text, so what was worked out for one can
/// be kept under its number.
pub fn pieces(section: &str) -> Vec<(usize, &str)> {
    let mut before = 0;
    let all = cut(section, PIECE).into_iter();
    all.map(|one| {
        let at = before;
        before += one.len();
        (at, one)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_lost_between_sections() {
        let line = "The harbor master met the crew. They agreed on a plan 東京都。\n";
        let long = line.repeat(3000) + &"x".repeat(LONGEST * 2);
        let all = sections(&long, usize::MAX);
        assert!(all.len() > 5 && all.iter().all(|s| s.len() <= LONGEST));
        assert_eq!(all.concat(), long);
        assert!(all[0].ends_with('\n'), "it is cut at the end of a line");
        assert_eq!(sections("", 9), [""]);
        assert_eq!(sections(&long, 2).len(), 2);
        let pieces = pieces(all[0]);
        assert_eq!(pieces.iter().map(|(_, t)| *t).collect::<String>(), all[0]);
        assert!(pieces.iter().all(|(at, t)| all[0][*at..].starts_with(t)));
    }
}
