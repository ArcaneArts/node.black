//! What is in a note, for the search, for what points at what, and for numbers.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Everything worth knowing about a note without reading it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Its words, without marks. One line for each paragraph.
    pub text: String,
    /// Refs to nodes it leads to, each once.
    pub links: Vec<String>,
    /// `link` and `picture`, if there are any.
    pub has: Vec<&'static str>,
    /// `#boats` in the text and `tags:` at the top, in lowercase, each once.
    pub tags: Vec<String>,
    /// Tasks that are not done.
    pub open: usize,
    /// Tasks that are.
    pub done: usize,
}

/// How notes are read here, the same way as the editor does.
pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

impl Seen {
    /// Reads a note.
    pub fn of(markdown: &str) -> Self {
        let mut out = Self::default();
        // Text in these is not what somebody wrote as words.
        let (mut settings, mut code) = (false, false);
        let mut line = String::new();
        for event in Parser::new_ext(markdown.trim_start_matches('\u{feff}'), options()) {
            match event {
                Event::Start(Tag::MetadataBlock(_)) => settings = true,
                Event::End(TagEnd::MetadataBlock(_)) => settings = false,
                Event::Text(text) if settings => out.settings(&text),
                Event::Start(Tag::CodeBlock(_)) => code = true,
                Event::Start(Tag::Link { dest_url, .. }) => out.link(&dest_url, "link"),
                Event::Start(Tag::Image { dest_url, .. }) => out.link(&dest_url, "picture"),
                Event::TaskListMarker(true) => out.done += 1,
                Event::TaskListMarker(false) => out.open += 1,
                Event::Text(text) => {
                    if !code {
                        tags(&text, &mut out.tags);
                    }
                    line.push_str(&text);
                }
                Event::Code(text) => line.push_str(&text),
                Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::TableCell) => {
                    line.push(' ');
                }
                Event::End(
                    end @ (TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::Item
                    | TagEnd::CodeBlock
                    | TagEnd::TableRow
                    | TagEnd::TableHead),
                ) => {
                    code &= end != TagEnd::CodeBlock;
                    out.end(&mut line);
                }
                // An item with another list in it ends before that list.
                Event::Start(Tag::List(_)) => out.end(&mut line),
                _ => {}
            }
        }
        out.end(&mut line);
        out
    }

    fn end(&mut self, line: &mut String) {
        if !line.trim().is_empty() {
            self.text
                .push_str(if self.text.is_empty() { "" } else { "\n" });
            self.text.push_str(line.trim());
        }
        line.clear();
    }

    fn link(&mut self, to: &str, what: &'static str) {
        // A card and a mention are links in Markdown as well.
        let what = if to.starts_with("node:") {
            "link"
        } else {
            what
        };
        if !self.has.contains(&what) {
            self.has.push(what);
        }
        if to.starts_with("node:") && !self.links.iter().any(|one| one == to) {
            self.links.push(to.to_owned());
        }
    }

    /// The tags in the settings at the top: `tags: [boats, water]`, or a list
    /// with one on each line.
    fn settings(&mut self, yaml: &str) {
        let mut inside = false;
        for line in yaml.lines() {
            let found = match line.split_once(':') {
                Some((name, rest)) if !line.starts_with([' ', '-']) => {
                    inside = ["tags", "tag", "keywords"].contains(&name.trim());
                    rest
                }
                _ => line.trim_start().trim_start_matches("- "),
            };
            if !inside {
                continue;
            }
            let words = found.trim().trim_start_matches('[').trim_end_matches(']');
            for word in words.split(',') {
                let word = word.trim().trim_matches(['"', '\'', '#']);
                add(word, &mut self.tags);
            }
        }
    }
}

fn add(tag: &str, all: &mut Vec<String>) {
    let tag = tag.to_lowercase();
    if !tag.is_empty() && !all.contains(&tag) {
        all.push(tag);
    }
}

/// `#boats` and `#boats/raft`, and not `#1` or `a#b`.
fn tags(text: &str, all: &mut Vec<String>) {
    let mut before = ' ';
    for (at, char) in text.char_indices() {
        if char == '#' && (before.is_whitespace() || before == '(') {
            let rest = &text[at + 1..];
            let end = rest.find(|c: char| !(c.is_alphanumeric() || "_-/".contains(c)));
            let word = rest[..end.unwrap_or(rest.len())].trim_end_matches(['-', '/']);
            if word.contains(char::is_alphabetic) {
                add(word, all);
            }
        }
        before = char;
    }
}

/// The words of a few lines of Markdown.
pub fn words(markdown: &str) -> String {
    Seen::of(markdown).text
}
