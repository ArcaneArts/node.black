//! What steps say to whoever runs them: commands in what they print, and files.

use serde::{Deserialize, Serialize};

/// A command in a line that a step printed: `::error file=a.js,line=1::Missing`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Which one, such as `error`.
    pub name: String,
    /// What comes with it.
    pub with: Vec<(String, String)>,
    /// The text after it.
    pub text: String,
}

impl Command {
    /// Reads a line. `None` if it is an ordinary one.
    pub fn read(line: &str) -> Option<Self> {
        let rest = line.trim_start().strip_prefix("::")?;
        let (head, text) = rest.split_once("::")?;
        let (name, with) = match head.split_once(' ') {
            Some((name, with)) => (name, with),
            None => (head, ""),
        };
        let fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if name.is_empty() || !name.chars().all(fine) {
            return None;
        }
        let plain = |text: &str| {
            let text = text.replace("%0D", "\r").replace("%0A", "\n");
            let text = text.replace("%3A", ":").replace("%2C", ",");
            text.replace("%25", "%")
        };
        let with = with.split(',').filter_map(|one| one.split_once('='));
        let with = with.map(|(name, value)| (name.trim().to_lowercase(), plain(value)));
        Some(Self {
            name: name.to_lowercase(),
            with: with.collect(),
            text: text
                .replace("%0D", "\r")
                .replace("%0A", "\n")
                .replace("%25", "%"),
        })
    }

    /// One of the things that come with it.
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.with.iter().find(|(known, _)| known == name);
        found
            .map(|(_, value)| &**value)
            .filter(|value| !value.is_empty())
    }
}

/// Something a step wants people to see, at a line of a file if it knows one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    /// `error`, `warning` or `notice`.
    pub level: String,
    /// What it says.
    pub text: String,
    /// A few words for it.
    pub title: Option<String>,
    /// The file, from the top of the repository.
    pub path: Option<String>,
    /// The first line.
    pub line: Option<u32>,
    /// The last line.
    pub end: Option<u32>,
    /// Which step said so.
    pub step: usize,
}

/// Reads a file such as `GITHUB_ENV`: `NAME=value`, or a value with several lines
/// between `NAME<<END` and `END`.
pub fn pairs(text: &str) -> Result<Vec<(String, String)>, String> {
    let (mut out, mut lines) = (Vec::new(), text.lines());
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let equal = line.find('=').unwrap_or(usize::MAX);
        let here = line.find("<<").unwrap_or(usize::MAX);
        if here < equal {
            let (name, end) = (&line[..here], &line[here + 2..]);
            if name.is_empty() || end.is_empty() {
                return Err(format!("{line:?} has no name, or no end"));
            }
            let mut value = Vec::new();
            loop {
                match lines.next() {
                    Some(line) if line == end => break,
                    Some(line) => value.push(line),
                    None => return Err(format!("the value of {name} does not end with {end}")),
                }
            }
            out.push((name.to_owned(), value.join("\n")));
        } else if equal != usize::MAX && equal > 0 {
            out.push((line[..equal].to_owned(), line[equal + 1..].to_owned()));
        } else {
            return Err(format!("{line:?} is not written like NAME=value"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read() {
        let one =
            Command::read("::error file=src/a.rs,line=3,title=No%2C really::It%0Abroke: 5%25");
        let one = one.unwrap();
        assert_eq!((&*one.name, &*one.text), ("error", "It\nbroke: 5%"));
        assert_eq!(
            (one.get("file"), one.get("line")),
            (Some("src/a.rs"), Some("3"))
        );
        assert_eq!(
            (one.get("title"), one.get("col")),
            (Some("No, really"), None)
        );
        assert_eq!(Command::read("  ::endgroup::").unwrap().name, "endgroup");
        for no in [
            "error::x",
            "a ::error::x",
            "::",
            ":: ::",
            "::error",
            "std::vec::Vec",
        ] {
            assert_eq!(Command::read(no), None, "{no}");
        }
    }

    #[test]
    fn files_have_one_value_or_many_lines() {
        let read = pairs("A=1\n\nB<<END\none\ntwo=2\nEND\nC=a=b<<c\r\nD=\n").unwrap();
        let all: Vec<_> = read.iter().map(|(n, v)| (&**n, &**v)).collect();
        assert_eq!(
            all,
            [("A", "1"), ("B", "one\ntwo=2"), ("C", "a=b<<c"), ("D", "")]
        );
        for no in ["A", "=x", "A<<END\nx", "<<END\nEND"] {
            assert!(pairs(no).is_err(), "{no}");
        }
    }
}
