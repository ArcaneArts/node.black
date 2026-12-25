//! Changing a note in one place. Whatever is not meant stays as it is, to the
//! last byte: line ends, spaces, and how somebody writes their lists.

use crate::look::{options, words};
use nbk_driver::{Error, Result};
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use std::ops::Range;

/// A note as text.
#[derive(Debug, Clone)]
pub struct Note {
    text: String,
    /// What its lines end with.
    end: &'static str,
}

struct Task {
    /// The `[ ]`.
    mark: Range<usize>,
    done: bool,
    words: String,
}

impl Note {
    /// Refuses what is not text, because saving it would damage it.
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let text = String::from_utf8(bytes).map_err(|_| {
            Error::bad_input(
                "ref",
                "is not in UTF-8, so it can only be changed in the editor",
            )
        })?;
        let windows = text.matches("\r\n").count();
        let end = match windows * 2 > text.matches('\n').count() {
            true => "\r\n",
            false => "\n",
        };
        Ok(Self { text, end })
    }

    /// The file.
    pub fn save(self) -> Vec<u8> {
        self.text.into_bytes()
    }

    /// Adds something at the end, or at the end of what is under a heading. A
    /// heading that is not there yet is made.
    pub fn add(mut self, more: &str, under: Option<&str>) -> Self {
        let more = more.trim_matches(['\n', '\r']);
        let Some(under) = under else {
            return self.put_last(more);
        };
        let name = words(under.trim_start_matches('#')).to_lowercase();
        let headings = self.headings();
        let found = headings.iter().position(|(_, _, text)| *text == name);
        let Some(i) = found else {
            let heading = format!("## {}", under.trim_start_matches('#').trim());
            self = self.put_last(&heading);
            return self.put_last(more);
        };
        let level = headings[i].1;
        let next = headings[i + 1..]
            .iter()
            .find(|(_, other, _)| *other <= level);
        let at = next.map_or(self.text.len(), |(from, ..)| *from);
        self.put(at, more)
    }

    fn put_last(self, more: &str) -> Self {
        let end = self.text.len();
        self.put(end, more)
    }

    /// Puts lines before a place that is the start of a line or the end.
    fn put(mut self, at: usize, more: &str) -> Self {
        let more = more.replace("\r\n", "\n").replace('\n', self.end);
        let before = self.text[..at].trim_end();
        // Empty lines that were there stay below.
        let after = &self.text[at..];
        let last = before.lines().next_back().unwrap_or_default();
        let first = more.lines().next().unwrap_or_default();
        // One more thing in a list belongs right below it.
        let gap = match (
            before.is_empty(),
            item(last).is_some() && item(last) == item(first),
        ) {
            (true, _) => String::new(),
            (_, true) => self.end.to_owned(),
            (_, false) => self.end.repeat(2),
        };
        let below = if after.is_empty() {
            self.end.to_owned()
        } else {
            self.end.repeat(2)
        };
        self.text = format!("{before}{gap}{more}{below}{after}");
        self
    }

    /// Where each heading starts, its level, and what it says in lowercase.
    fn headings(&self) -> Vec<(usize, HeadingLevel, String)> {
        let mut out = Vec::new();
        for (event, range) in Parser::new_ext(&self.text, options()).into_offset_iter() {
            if let Event::Start(Tag::Heading { level, .. }) = event {
                let text = words(&self.text[range.clone()]).to_lowercase();
                out.push((range.start, level, text));
            }
        }
        out
    }

    fn tasks(&self) -> Vec<Task> {
        let mut out: Vec<Task> = Vec::new();
        // The words of an item end where another list begins in it.
        let mut open: Option<(Range<usize>, bool, usize)> = None;
        let mut close = |open: &mut Option<(Range<usize>, bool, usize)>, to: usize| {
            if let Some((mark, done, from)) = open.take() {
                let words = words(&self.text[from..to.max(from)]);
                out.push(Task { mark, done, words });
            }
        };
        for (event, range) in Parser::new_ext(&self.text, options()).into_offset_iter() {
            match event {
                Event::TaskListMarker(done) => {
                    let from = range.end;
                    open = Some((range, done, from));
                }
                Event::Start(Tag::List(_)) => close(&mut open, range.start),
                Event::End(TagEnd::Item) => close(&mut open, range.end),
                _ => {}
            }
        }
        out
    }

    /// Ticks a task, or opens it again. Returns what it says.
    pub fn tick(mut self, item: &str, done: bool) -> Result<(Self, String)> {
        let tasks = self.tasks();
        let name = words(item).to_lowercase();
        let named = |task: &&Task| task.words.to_lowercase() == name;
        let close = |task: &&Task| task.words.to_lowercase().contains(&name);
        let mut found: Vec<&Task> = tasks.iter().filter(named).collect();
        if found.is_empty() {
            found = tasks.iter().filter(close).collect();
        }
        // The one that is meant is most likely the one that is not like this yet.
        if found.len() > 1 && found.iter().any(|task| task.done != done) {
            found.retain(|task| task.done != done);
        }
        let task = match found[..] {
            [] => return Err(Error::bad_input("item", "is no task in this note")),
            [task] => task,
            _ => {
                let all: Vec<_> = found.iter().map(|task| task.words.as_str()).collect();
                let all = all.join("”, “");
                return Err(Error::bad_input(
                    "item",
                    format!("could be “{all}”. Say more of its words."),
                ));
            }
        };
        let (mark, words) = (task.mark.clone(), task.words.clone());
        let to = if done { "[x]" } else { "[ ]" };
        self.text.replace_range(mark, to);
        Ok((self, words))
    }

    /// Replaces words that are there exactly once, or everywhere.
    pub fn replace(mut self, old: &str, new: &str, all: bool) -> Result<Self> {
        if old.is_empty() {
            return Err(Error::bad_input("old", "is empty"));
        }
        let ends = |text: &str| text.replace("\r\n", "\n").replace('\n', self.end);
        let (old, new) = (ends(old), ends(new));
        match self.text.matches(&old).count() {
            0 => Err(Error::bad_input(
                "old",
                "is not in this note. It has to be exactly what the file says, with its marks.",
            )),
            1 => {
                self.text = self.text.replacen(&old, &new, 1);
                Ok(self)
            }
            _ if all => {
                self.text = self.text.replace(&old, &new);
                Ok(self)
            }
            many => Err(Error::bad_input(
                "old",
                format!(
                    "is in this note {many} times. Give more of the words around it, or set all."
                ),
            )),
        }
    }
}

/// What kind of list a line is in: how far to the right, and its sign.
fn item(line: &str) -> Option<(usize, char)> {
    let text = line.trim_start();
    let indent = line.len() - text.len();
    let sign = text.chars().next()?;
    if "-*+".contains(sign) && text[1..].starts_with(' ') {
        return Some((indent, sign));
    }
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    let rest = &text[digits..];
    let dot = rest.chars().next().filter(|c| ".)".contains(*c))?;
    (digits > 0 && rest[1..].starts_with(' ')).then_some((indent, dot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(text: &str, change: impl FnOnce(Note) -> Note) -> String {
        let note = Note::open(text.into()).unwrap();
        String::from_utf8(change(note).save()).unwrap()
    }

    #[test]
    fn a_windows_file_stays_one() {
        let text = "\u{feff}# A\r\n\r\n- [ ] one\r\n";
        assert_eq!(
            after(text, |note| note.add("- [ ] two\n- [ ] three", None)),
            "\u{feff}# A\r\n\r\n- [ ] one\r\n- [ ] two\r\n- [ ] three\r\n"
        );
        assert_eq!(
            after(text, |note| note.tick("one", true).unwrap().0),
            "\u{feff}# A\r\n\r\n- [x] one\r\n"
        );
        assert_eq!(
            after(text, |note| note
                .replace("A\n\n- [ ] one", "B", false)
                .unwrap()),
            "\u{feff}# B\r\n"
        );
    }

    #[test]
    fn what_is_no_text_is_not_touched() {
        assert!(Note::open(vec![0xff, 0xfe, 0x41, 0x00]).is_err());
    }
}
