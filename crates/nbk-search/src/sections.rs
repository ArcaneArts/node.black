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

/// Which page something is on, and what that is called. A page starts with a form
/// feed, and its name is the line after that.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Sheet {
    /// 0 before the first one.
    pub number: u32,
    pub name: String,
}

/// The longest name of a page, in letters.
const NAME: usize = 60;

impl Sheet {
    /// Goes on from here to a byte of the text that follows.
    pub fn at(&self, text: &str, at: usize) -> Self {
        let mut starts = text[..at].match_indices('\x0c').map(|(at, _)| at);
        let Some(last) = starts.next_back() else {
            return self.clone();
        };
        let name = text[last + 1..].lines().next().unwrap_or_default().trim();
        Self {
            number: self.number + 1 + u32::try_from(starts.count()).unwrap_or(u32::MAX - 1),
            name: name.chars().take(NAME).collect(),
        }
    }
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

    #[test]
    fn a_page_goes_on_until_the_next_one_starts() {
        let text = "Lease\n\x0cPage 1\nThe pier\n\x0cPage 2\nThe crane";
        let at = |word: &str| Sheet::default().at(text, text.find(word).unwrap());
        let sheet = |number, name: &str| Sheet {
            number,
            name: name.into(),
        };
        assert_eq!(at("Lease"), sheet(0, ""));
        assert_eq!(at("pier"), sheet(1, "Page 1"));
        assert_eq!(at("Page 2"), sheet(2, "Page 2"));
        assert_eq!(at("crane"), sheet(2, "Page 2"));
        // The next section of the same text.
        let two = at("crane");
        assert_eq!(two.at("goes on\n\x0cCosts\nmoney", 4), two);
        assert_eq!(two.at("goes on\n\x0cCosts\nmoney", 16), sheet(3, "Costs"));
        assert_eq!(two.at("\x0c", 1), sheet(3, ""));
    }
}
