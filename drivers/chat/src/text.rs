//! What is in the text of a message: whom it mentions, what it links to, and
//! how it reads without the marks.
//!
//! A message is Markdown. `[@Dana](node:dana)` mentions somebody, and so does a
//! bare `@node:dana`, which is easier for an AI to write. Any other
//! `node:k29x` leads to a node. `@everyone` and `@here` are plain words. In
//! code and in quotes nobody is mentioned.

use nbk_driver::{Error, Result};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// The longest message, in characters.
pub const LONGEST: usize = 20_000;

/// What a text has in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The users it mentions, each once.
    pub mentions: Vec<String>,
    /// Whether it calls everyone.
    pub everyone: bool,
    /// Whether it calls everyone who is here.
    pub here: bool,
    /// Refs to nodes, each once.
    pub refs: Vec<String>,
    /// Whether it links to anything, here or on the web.
    pub links: bool,
    /// The text without marks.
    pub plain: String,
}

/// Checks a text and takes off the empty lines around it.
pub fn clean(field: &str, text: &str) -> Result<String> {
    let start = text.len() - text.trim_start_matches(['\n', '\r']).len();
    let text = text[start..].trim_end().replace("\r\n", "\n");
    if text.chars().count() > LONGEST {
        let why = format!("is longer than {LONGEST} characters");
        return Err(Error::bad_input(field, why));
    }
    no_controls(field, &text)?;
    Ok(text)
}

/// Refuses characters nobody can see and that break other programs.
pub fn no_controls(field: &str, text: &str) -> Result<()> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(Error::bad_input(field, "has invisible characters in it"));
    }
    Ok(())
}

/// One line of at most this many characters.
pub fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// The node a ref leads to, if it is a ref to a whole node.
pub fn node_of(target: &str) -> Option<&str> {
    let id = target.strip_prefix("node:")?;
    let good = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_');
    (!id.is_empty() && id.len() <= 64 && id.chars().all(good)).then_some(id)
}

fn once(all: &mut Vec<String>, one: &str) {
    if all.iter().all(|a| a != one) {
        all.push(one.to_owned());
    }
}

/// Reads a text.
pub fn read(text: &str) -> Found {
    let mut out = Found::default();
    let (mut code, mut quotes) = (false, 0);
    // The link we are in: where it leads, and what it says so far.
    let mut link: Option<(String, String)> = None;
    // Text comes in pieces, and a word such as `@node:a_b` can be in several.
    let mut words = String::new();
    for event in Parser::new_ext(text, OPTIONS) {
        if !matches!(event, Event::Text(_)) {
            out.words(&std::mem::take(&mut words), quotes > 0);
        }
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Start(Tag::BlockQuote(_)) => quotes += 1,
            Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                link = Some((dest_url.into_string(), String::new()));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some((to, says)) = link.take() {
                    out.link(&to, &says, quotes > 0);
                }
            }
            Event::Text(piece) => {
                out.plain.push_str(&piece);
                match &mut link {
                    Some((_, says)) => says.push_str(&piece),
                    None if !code => words.push_str(&piece),
                    None => {}
                }
            }
            Event::Code(piece) => out.plain.push_str(&piece),
            Event::SoftBreak | Event::HardBreak => out.plain.push('\n'),
            // Shown as text, never as HTML.
            Event::Html(piece) | Event::InlineHtml(piece) => out.plain.push_str(&piece),
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableRow,
            ) => out.plain.push('\n'),
            Event::End(TagEnd::TableCell) => out.plain.push(' '),
            _ => {}
        }
    }
    out.words(&words, quotes > 0);
    out.plain = out.plain.trim().to_owned();
    out
}

/// Names that somebody typed after an `@`, with where they are in the text. Not
/// in code, quotes or links, and not what means something already.
pub fn names(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let (mut inside, mut words) = (0, Vec::<std::ops::Range<usize>>::new());
    for (event, at) in Parser::new_ext(text, OPTIONS).into_offset_iter() {
        let closed = |tag: &TagEnd| {
            use TagEnd::{BlockQuote, CodeBlock, Image, Link};
            matches!(tag, CodeBlock | BlockQuote(_) | Link | Image)
        };
        match event {
            Event::Start(tag) if closed(&tag.to_end()) => inside += 1,
            Event::End(tag) if closed(&tag) => inside -= 1,
            Event::Text(_) if inside == 0 => match words.last_mut() {
                Some(last) if last.end == at.start => last.end = at.end,
                _ => words.push(at),
            },
            _ => {}
        }
    }
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let mut out = Vec::new();
    for at in words {
        let piece = &text[at.clone()];
        for (i, _) in piece.match_indices('@') {
            let before = piece[..i].chars().next_back();
            if before.is_some_and(|c| !c.is_whitespace() && c != '(') {
                continue;
            }
            let rest = &piece[i + 1..];
            let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches(['.', '-']);
            let is_ref = rest[end..].starts_with(':');
            if !name.is_empty() && !is_ref && !["everyone", "channel", "here"].contains(&name) {
                let start = at.start + i;
                out.push((start..start + 1 + name.len(), name.to_owned()));
            }
        }
    }
    out
}

const OPTIONS: Options = Options::ENABLE_STRIKETHROUGH
    .union(Options::ENABLE_TABLES)
    .union(Options::ENABLE_TASKLISTS);

impl Found {
    fn link(&mut self, to: &str, says: &str, quoted: bool) {
        self.links = true;
        match node_of(to) {
            Some(user) if says.starts_with('@') => {
                if !quoted {
                    once(&mut self.mentions, user);
                }
            }
            _ if to.starts_with("node:") => once(&mut self.refs, to),
            _ => {}
        }
    }

    /// Looks through words that are not in a link or in code.
    fn words(&mut self, text: &str, quoted: bool) {
        for word in text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"')) {
            let word = word.trim_end_matches(['.', ',', ':', ';', '!', '?', '/', '#', '…']);
            if let Some(to) = word.strip_prefix('@') {
                match to {
                    "everyone" | "channel" if !quoted => self.everyone = true,
                    "here" if !quoted => self.here = true,
                    _ => {
                        if let Some(user) = node_of(to).filter(|_| !quoted) {
                            once(&mut self.mentions, user);
                        }
                    }
                }
            } else if word.len() > 5 && word.starts_with("node:") {
                self.links = true;
                once(&mut self.refs, word);
            } else if ["https://", "http://"].iter().any(|s| word.starts_with(s)) {
                self.links = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_who_is_mentioned() {
        let found = read("Hi [@Dana](node:dana) and @node:le_e-2, see [Dana's page](node:dana).");
        assert_eq!(found.mentions, ["dana", "le_e-2"]);
        assert_eq!(found.refs, ["node:dana"]);
        assert_eq!(found.plain, "Hi @Dana and @node:le_e-2, see Dana's page.");
        assert!(!found.everyone && !found.here);
        assert!(read("@everyone: lunch").everyone);
        assert!(read("anyone @here?").here);
        assert!(!read("mail sam@here.example or me@everyone").everyone);
    }

    #[test]
    fn nobody_is_mentioned_in_code_or_in_a_quote() {
        for text in [
            "`@everyone` and `[@Dana](node:dana)`",
            "```\n@here @node:dana\n```",
            "> [@Dana](node:dana) @everyone\n\nI agree",
            "    @everyone",
        ] {
            let found = read(text);
            assert_eq!(found.mentions, Vec::<String>::new(), "{text}");
            assert!(!found.everyone && !found.here, "{text}");
        }
    }

    #[test]
    fn finds_links_to_parts_of_a_node_and_the_web() {
        let found = read("See node:k29x#event/ev1, node:k29x/src/main.rs and node:k29x#event/ev1.");
        assert_eq!(found.refs, ["node:k29x#event/ev1", "node:k29x/src/main.rs"]);
        assert!(found.links);
        assert!(read("https://example.com").links);
        assert!(!read("no links in here").links);
    }

    #[test]
    fn reads_well_without_marks() {
        let found = read("# Plan\n\n- **first** thing\n- `second`\n\n~~old~~ <b>x</b>");
        assert_eq!(found.plain, "Plan\nfirst thing\nsecond\nold <b>x</b>");
        assert_eq!(short("a  long\nmessage", 9), "a long m…");
        assert_eq!(short("ünï", 3), "ünï");
    }

    #[test]
    fn finds_names_typed_by_hand() {
        let text = "Hi @lee, (@dana_k. and sam@x.org) `@no` [@no](node:a)\n\n> @no\n\n**@ünal**! @everyone @node:x";
        let all: Vec<_> = names(text).into_iter().collect();
        let found: Vec<_> = all.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(found, ["lee", "dana_k", "ünal"]);
        for (at, name) in &all {
            assert_eq!(text[at.clone()], format!("@{name}"));
        }
    }

    #[test]
    fn keeps_the_text_and_refuses_what_nobody_can_see() {
        assert_eq!(clean("text", "\n\n    code\r\n  \n").unwrap(), "    code");
        assert!(clean("text", "a\u{7}b").is_err());
        assert!(clean("text", &"x".repeat(LONGEST + 1)).is_err());
    }
}
