//! Text from a page, with lines where a person would see them.

use super::tree::Element;

/// Collects text the way it reads on the screen.
#[derive(Debug, Default)]
pub struct Words {
    out: String,
    /// How many line breaks have to come before the next word.
    lines: usize,
    /// Whether a space has to.
    space: bool,
    /// For each list around us, the next number, or none if it has dots.
    lists: Vec<Option<i64>>,
    quotes: usize,
    /// How many there were at the last word.
    quoted: usize,
    /// Nothing came after the dot of a list yet, so it stays on its line.
    dot: bool,
}

impl Words {
    /// Starts an element.
    pub fn enter(&mut self, name: &str, element: &Element) {
        match name {
            "br" => self.lines += 1,
            "ul" | "ol" => {
                self.lines = self.lines.max(1);
                let start = element.get("start").and_then(|s| s.parse().ok());
                self.lists.push((name == "ol").then(|| start.unwrap_or(1)));
            }
            "li" => {
                self.lines = self.lines.max(1);
                let deep = self.lists.len().saturating_sub(1).min(10);
                let dot = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        *number = number.saturating_add(1);
                        format!("{}. ", *number - 1)
                    }
                    _ => "- ".to_owned(),
                };
                self.word(&format!("{}{dot}", "  ".repeat(deep)));
                self.dot = true;
            }
            "td" | "th" => self.space = true,
            "blockquote" => {
                self.lines = self.lines.max(2);
                self.quotes += 1;
            }
            _ => self.lines = self.lines.max(around(name)),
        }
    }

    /// Ends one.
    pub fn leave(&mut self, name: &str) {
        match name {
            "ul" | "ol" => {
                self.lists.pop();
                self.lines = self.lines.max(1);
            }
            "td" | "th" => self.space = true,
            "blockquote" => {
                self.lines = self.lines.max(2);
                self.quotes = self.quotes.saturating_sub(1);
            }
            "li" => self.lines = self.lines.max(1),
            _ => self.lines = self.lines.max(around(name)),
        }
    }

    /// Adds text. `spaces` keeps its spaces and line breaks as they are.
    pub fn add(&mut self, text: &str, spaces: bool) {
        if spaces {
            for (i, line) in text.split('\n').enumerate() {
                self.lines += usize::from(i > 0);
                if !line.is_empty() {
                    self.word(line);
                }
            }
            return;
        }
        let blank = |c: char| c.is_whitespace() || c == '\u{a0}';
        self.space |= text.starts_with(blank);
        // Joiners by themselves are only there to fill a line.
        let filler = |c: char| matches!(c, '\u{200c}'..='\u{200f}' | '\u{fe0f}');
        for word in text.split(blank).filter(|w| !w.chars().all(filler)) {
            self.word(word);
            self.space = true;
        }
        if !text.is_empty() {
            self.space = text.ends_with(blank);
        }
    }

    fn word(&mut self, word: &str) {
        // No more than one empty line at a time.
        let lines = if self.dot { 0 } else { self.lines.min(2) };
        if lines > 0 && !self.out.is_empty() {
            for line in 1..=lines {
                // The empty line around a quote is not part of it.
                let quotes = match line == lines {
                    true => self.quotes,
                    false => self.quotes.min(self.quoted),
                };
                self.out.truncate(self.out.trim_end_matches(' ').len());
                self.out.push('\n');
                self.out.push_str(&"> ".repeat(quotes.min(10)));
            }
        } else if self.out.is_empty() {
            self.out.push_str(&"> ".repeat(self.quotes.min(10)));
        } else if self.space && !self.out.ends_with(' ') {
            self.out.push(' ');
        }
        (self.lines, self.space, self.dot) = (0, false, false);
        self.quoted = self.quotes;
        self.out.push_str(word);
    }

    /// The whole text.
    pub fn done(self) -> String {
        self.out.trim_end().to_owned()
    }
}

/// How many line breaks stand around an element.
fn around(name: &str) -> usize {
    match name {
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "table" | "dl" | "hr" => 2,
        "address" | "article" | "aside" | "body" | "caption" | "center" | "dd" | "div" | "dt"
        | "figcaption" | "figure" | "footer" | "form" | "header" | "main" | "nav" | "section"
        | "tr" => 1,
        _ => 0,
    }
}
