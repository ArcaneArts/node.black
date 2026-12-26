//! What a workflow waits for.

use crate::cron::Cron;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Names to take, or names to leave out.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Only {
    /// Patterns. One that begins with `!` takes something out again.
    pub these: Option<Vec<String>>,
    /// Patterns for what does not count.
    pub not: Option<Vec<String>>,
}

impl Only {
    /// Whether a name counts.
    pub fn takes(&self, name: &str) -> bool {
        let by = |patterns: &[String]| {
            let mut taken = false;
            for pattern in patterns {
                match pattern.strip_prefix('!') {
                    Some(pattern) if fits(pattern, name) => taken = false,
                    None if fits(pattern, name) => taken = true,
                    _ => {}
                }
            }
            taken
        };
        self.these.as_deref().is_none_or(by) && !self.not.as_deref().is_some_and(by)
    }

    fn says_something(&self) -> bool {
        self.these.is_some() || self.not.is_some()
    }
}

/// Something that can start a workflow.
#[derive(Debug, Clone, PartialEq)]
pub enum On {
    /// A branch or a tag moved.
    Push {
        /// Which branches.
        branches: Only,
        /// Which tags.
        tags: Only,
        /// Only if one of these files is different.
        paths: Only,
    },
    /// Something happened to a pull request.
    Pull {
        /// What: `opened`, `synchronize` and so on.
        types: Vec<String>,
        /// Which branches it goes into.
        branches: Only,
        /// Only if one of these files is different.
        paths: Only,
        /// Whether the file of the branch it goes into counts, and not its own.
        target: bool,
    },
    /// Somebody presses a button.
    Hand,
    /// The clock.
    Times(Vec<(String, Cron)>),
    /// Another workflow uses it.
    Called,
    /// Another workflow is over.
    After {
        /// What those are called.
        workflows: Vec<String>,
        /// `requested`, `in_progress` or `completed`.
        types: Vec<String>,
        /// On which branches.
        branches: Only,
    },
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Happened<'a> {
    /// A branch moved.
    Branch(&'a str),
    /// A tag was made or moved.
    Tag(&'a str),
    /// Something happened to a pull request.
    Pull {
        /// What, in the word GitHub has for it.
        action: &'a str,
        /// The branch it goes into.
        into: &'a str,
    },
}

impl On {
    /// Whether this starts it. `paths` gives the files that are different, and is only
    /// asked if they matter. With `None` nobody knows, and then it counts.
    pub fn starts(&self, what: &Happened, paths: impl FnOnce() -> Option<Vec<String>>) -> bool {
        let touched = |only: &Only| {
            !only.says_something()
                || paths().is_none_or(|all| {
                    // With names to leave out, one file that is not left out is enough.
                    all.iter().any(|path| only.takes(path))
                })
        };
        match (self, what) {
            (
                Self::Push {
                    branches,
                    tags,
                    paths,
                },
                Happened::Branch(name),
            ) => {
                // With only tags in it, no branch counts.
                let meant = branches.says_something() || !tags.says_something();
                meant && branches.takes(name) && touched(paths)
            }
            (Self::Push { branches, tags, .. }, Happened::Tag(name)) => {
                let meant = tags.says_something() || !branches.says_something();
                // Files say nothing about a tag.
                meant && tags.takes(name)
            }
            (
                Self::Pull {
                    types,
                    branches,
                    paths,
                    ..
                },
                Happened::Pull { action, into },
            ) => types.iter().any(|one| one == action) && branches.takes(into) && touched(paths),
            _ => false,
        }
    }
}

/// An input for somebody who starts it by hand, or for a workflow that uses it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Input {
    /// What it is called.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// `string`, `boolean`, `number`, `choice` or `environment`.
    pub kind: String,
    /// Whether it cannot be left out.
    pub required: bool,
    /// What it is if it is left out.
    pub default: Value,
    /// What there is to choose from.
    pub options: Vec<String>,
}

impl Input {
    /// What somebody said, as what the workflow gets. An error says what is wrong.
    pub fn take(&self, said: Option<&Value>) -> Result<Value, String> {
        let name = &self.name;
        let said = said.filter(|said| !said.is_null() && **said != "");
        let Some(said) = said else {
            return match (self.required && self.default.is_null(), &*self.kind) {
                (true, _) => Err(format!("{name} is needed")),
                (_, "boolean") if self.default.is_null() => Ok(false.into()),
                (_, "number") if self.default.is_null() => Ok(0.into()),
                (_, "boolean" | "number") => self.typed(&self.default),
                _ if self.default.is_null() => Ok("".into()),
                _ => Ok(crate::expr::shown(&self.default).into()),
            };
        };
        self.typed(said)
    }

    fn typed(&self, said: &Value) -> Result<Value, String> {
        let (name, text) = (&self.name, crate::expr::shown(said));
        match &*self.kind {
            "boolean" => match &*text {
                "true" => Ok(true.into()),
                "false" => Ok(false.into()),
                _ => Err(format!("{name} is true or false")),
            },
            "number" => {
                let number = text.parse::<f64>().ok().filter(|n| n.is_finite());
                let number = number.ok_or_else(|| format!("{name} is a number"))?;
                Ok(match number.fract() == 0.0 {
                    true => (number as i64).into(),
                    false => number.into(),
                })
            }
            "choice" if !self.options.contains(&text) => {
                Err(format!("{name} is one of {}", self.options.join(", ")))
            }
            _ => Ok(text.into()),
        }
    }
}

/// Whether a name fits a pattern the way GitHub reads one: `*` is anything but a
/// slash, `**` is anything, `?` and `+` are about the sign before them, and `[a-z]` is
/// one of several.
pub fn fits(pattern: &str, name: &str) -> bool {
    let signs: Vec<char> = pattern.chars().collect();
    let mut parts = Vec::new();
    let mut at = 0;
    while at < signs.len() {
        let one = match signs[at] {
            '*' if signs.get(at + 1) == Some(&'*') => {
                at += 1;
                // `docs/**/x` also fits `docs/x`.
                let whole = at == 1 || signs[at - 2] == '/';
                if whole && signs.get(at + 1) == Some(&'/') {
                    at += 1;
                    Part::Folders
                } else {
                    Part::Anything
                }
            }
            '*' => Part::InStep,
            '\\' if at + 1 < signs.len() => {
                at += 1;
                Part::One(signs[at])
            }
            '[' => match signs[at..].iter().position(|sign| *sign == ']') {
                Some(end) if end > 1 => {
                    let inside = signs[at + 1..at + end].to_vec();
                    at += end;
                    Part::OneOf(inside)
                }
                _ => Part::One('['),
            },
            sign => Part::One(sign),
        };
        at += 1;
        let single = matches!(one, Part::One(_) | Part::OneOf(_));
        let one = match signs.get(at) {
            Some('?') if single => {
                at += 1;
                Part::Maybe(one.into())
            }
            Some('+') if single => {
                at += 1;
                Part::More(one.into())
            }
            _ => one,
        };
        parts.push(one);
    }
    let name: Vec<char> = name.chars().collect();
    // Which places in the name can be reached with the parts so far. So a pattern
    // that somebody made to be slow is not.
    let mut here = vec![false; name.len() + 1];
    here[0] = true;
    for part in &parts {
        here = part.goes(&here, &name);
    }
    here[name.len()]
}

enum Part {
    One(char),
    OneOf(Vec<char>),
    InStep,
    Anything,
    Folders,
    Maybe(Box<Part>),
    More(Box<Part>),
}

impl Part {
    fn is(&self, sign: char) -> bool {
        match self {
            Self::One(one) => *one == sign,
            Self::OneOf(all) => {
                let mut at = 0;
                while at < all.len() {
                    if all.get(at + 1) == Some(&'-') && at + 2 < all.len() {
                        if (all[at]..=all[at + 2]).contains(&sign) {
                            return true;
                        }
                        at += 3;
                    } else {
                        if all[at] == sign {
                            return true;
                        }
                        at += 1;
                    }
                }
                false
            }
            Self::InStep => sign != '/',
            _ => true,
        }
    }

    fn goes(&self, from: &[bool], name: &[char]) -> Vec<bool> {
        let mut to = vec![false; from.len()];
        match self {
            Self::One(_) | Self::OneOf(_) => {
                for (at, sign) in name.iter().enumerate() {
                    to[at + 1] = from[at] && self.is(*sign);
                }
            }
            Self::InStep | Self::Anything => {
                for at in 0..to.len() {
                    to[at] = from[at] || at > 0 && to[at - 1] && self.is(name[at - 1]);
                }
            }
            Self::Folders => {
                let mut open = false;
                for at in 0..to.len() {
                    open |= from[at];
                    to[at] = from[at] || open && at > 0 && name[at - 1] == '/';
                }
            }
            Self::Maybe(one) => {
                to = one.goes(from, name);
                to.iter_mut().zip(from).for_each(|(to, from)| *to |= from);
            }
            Self::More(one) => {
                for (at, sign) in name.iter().enumerate() {
                    to[at + 1] = (from[at] || to[at]) && one.is(*sign);
                }
            }
        }
        to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(these: &[&str]) -> Only {
        Only {
            these: Some(these.iter().map(|one| (*one).to_owned()).collect()),
            not: None,
        }
    }

    #[test]
    fn patterns_from_the_manual() {
        let yes = [
            ("feature/*", "feature/my-branch"),
            ("feature/**", "feature/beta-a/my-branch"),
            ("main", "main"),
            ("*", "releases"),
            ("**", "any/branch/name"),
            ("*feature", "feature"),
            ("*feature", "ver-10-feature"),
            ("v2*", "v2.0"),
            ("v[12].[0-9]+.[0-9]+", "v1.10.1"),
            ("*.jsx?", "page.js"),
            ("*.jsx?", "page.jsx"),
            ("**.js", "src/js/app.js"),
            ("docs/*", "docs/README.md"),
            ("docs/**", "docs/mona/octocat.txt"),
            ("docs/**/*.md", "docs/mona/hello-world.md"),
            ("docs/**/*.md", "docs/a.md"),
            ("**/docs/**", "dir/docs/my-file.txt"),
            ("**/docs/**", "docs/hello.md"),
            ("**/README.md", "README.md"),
            ("**/*src/**", "my-src/code/js/app.js"),
        ];
        let no = [
            ("feature/*", "feature/a/b"),
            ("main", "mainly"),
            ("*", "all/the/branches"),
            ("v[12].[0-9]+.[0-9]+", "v3.1.1"),
            ("v[12].[0-9]+.[0-9]+", "v1..1"),
            ("docs/*", "docs/a/b.md"),
            ("**/README.md", "js/NOT-README.md"),
            ("*.md", "docs/a.md"),
        ];
        for (pattern, name) in yes {
            assert!(fits(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in no {
            assert!(!fits(pattern, name), "{pattern} {name}");
        }
        assert!(!fits(&"**a".repeat(200), &"b".repeat(5000)));
    }

    #[test]
    fn a_later_pattern_takes_something_out() {
        let some = only(&["releases/**", "!releases/**-alpha"]);
        assert!(some.takes("releases/10"));
        assert!(!some.takes("releases/10-alpha"));
        let docs = Only {
            these: None,
            not: Some(vec!["docs/**".into()]),
        };
        assert!(docs.takes("src/a.rs") && !docs.takes("docs/a.md"));
    }

    #[test]
    fn tags_and_branches_are_told_apart() {
        let push = |branches: Only, tags: Only| On::Push {
            branches,
            tags,
            paths: Only::default(),
        };
        let (branch, tag) = (Happened::Branch("main"), Happened::Tag("v1"));
        let none = || None;
        let all = push(Only::default(), Only::default());
        assert!(all.starts(&branch, none) && all.starts(&tag, none));
        let tags = push(Only::default(), only(&["v*"]));
        assert!(!tags.starts(&branch, none) && tags.starts(&tag, none));
        let branches = push(only(&["main"]), Only::default());
        assert!(branches.starts(&branch, none) && !branches.starts(&tag, none));
    }

    #[test]
    fn files_decide_if_they_are_named() {
        let push = On::Push {
            branches: Only::default(),
            tags: Only::default(),
            paths: only(&["crates/**", "!crates/**/*.md"]),
        };
        let files = |all: &[&str]| Some(all.iter().map(|one| (*one).to_owned()).collect());
        let main = Happened::Branch("main");
        assert!(push.starts(&main, || files(&["README.md", "crates/a/b.rs"])));
        assert!(!push.starts(&main, || files(&["crates/a/b.md", "docs/x"])));
        assert!(push.starts(&main, || None));
    }
}
