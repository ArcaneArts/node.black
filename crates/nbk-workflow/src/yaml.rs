//! YAML, with the line that everything is on, so that a mistake can be pointed at.

use saphyr_parser::{Event, Parser, ScalarStyle};
use serde_json::{Map, Number, Value};
use std::collections::{HashMap, HashSet};

/// How many values one file can have. Aliases can make a small file enormous.
const MOST: usize = 50_000;
/// How deep it can go.
const DEEPEST: usize = 50;

/// Something in a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The line it begins on. The first one is 1.
    pub line: usize,
    /// What it is.
    pub it: It,
}

/// What something in a file is.
#[derive(Debug, Clone, PartialEq)]
pub enum It {
    /// Nothing, a number, yes or no, or a text.
    One(Value),
    /// A list.
    List(Vec<Node>),
    /// Names and what they stand for, in the order of the file.
    Map(Vec<(String, Node)>),
}

/// Why a file cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    /// The line.
    pub line: usize,
    /// What is wrong, in words.
    pub why: String,
}

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.why)
    }
}

impl std::error::Error for Broken {}

impl Node {
    /// Without the lines.
    pub fn value(&self) -> Value {
        match &self.it {
            It::One(value) => value.clone(),
            It::List(all) => all.iter().map(Node::value).collect(),
            It::Map(all) => {
                let all = all.iter().map(|(name, node)| (name.clone(), node.value()));
                Value::Object(all.collect::<Map<_, _>>())
            }
        }
    }

    /// What is below a name, if this has names.
    pub fn get(&self, name: &str) -> Option<&Node> {
        match &self.it {
            It::Map(all) => all
                .iter()
                .find(|(known, _)| known == name)
                .map(|(_, it)| it),
            _ => None,
        }
    }

    /// The names and what they stand for.
    pub fn pairs(&self) -> &[(String, Node)] {
        match &self.it {
            It::Map(all) => all,
            _ => &[],
        }
    }

    /// A text, or a number and the like written as one.
    pub fn text(&self) -> Option<String> {
        match &self.it {
            It::One(Value::Null) => Some(String::new()),
            It::One(value) => Some(crate::expr::shown(value)),
            _ => None,
        }
    }

    /// The texts of a list, or of one text by itself.
    pub fn texts(&self) -> Option<Vec<String>> {
        match &self.it {
            It::List(all) => all.iter().map(Node::text).collect(),
            It::One(Value::Null) => Some(vec![]),
            It::One(_) => self.text().map(|text| vec![text]),
            It::Map(_) => None,
        }
    }

    fn size(&self) -> usize {
        1 + match &self.it {
            It::One(_) => 0,
            It::List(all) => all.iter().map(Node::size).sum(),
            It::Map(all) => all.iter().map(|(_, it)| it.size()).sum(),
        }
    }
}

/// What a word without quotes means.
fn word(text: &str) -> Value {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return true.into(),
        "false" | "False" | "FALSE" => return false.into(),
        _ => {}
    }
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        if let Ok(whole) = text.parse::<i64>() {
            return whole.into();
        }
        let hex = digits.strip_prefix("0x");
        if let Some(whole) = hex.and_then(|hex| i64::from_str_radix(hex, 16).ok()) {
            return whole.into();
        }
        let plain = digits
            .chars()
            .all(|c| c.is_ascii_digit() || ".eE+-".contains(c));
        let number = text.parse::<f64>().ok().filter(|_| plain);
        if let Some(number) = number.and_then(Number::from_f64) {
            return number.into();
        }
    }
    text.into()
}

enum Open {
    List(usize, usize, Vec<Node>),
    Map(usize, usize, Names, Option<String>),
}

/// The names of a map, and what they stand for.
#[derive(Default)]
struct Names {
    all: Vec<(String, Node)>,
    known: HashSet<String>,
}

/// Reads the one document of a file.
pub fn read(text: &str) -> Result<Node, Broken> {
    let mut open: Vec<Open> = Vec::new();
    let mut known: HashMap<usize, Node> = HashMap::new();
    let (mut whole, mut count) = (None, 0);
    for event in Parser::new_from_str(text) {
        let (event, span) = event.map_err(|e| Broken {
            line: e.marker().line(),
            why: e.info().to_owned(),
        })?;
        let line = span.start.line();
        let wrong = |why: &str| Broken {
            line,
            why: why.into(),
        };
        let (node, anchor) = match event {
            Event::Scalar(text, style, anchor, tag) => {
                let plain = style == ScalarStyle::Plain && tag.is_none();
                let it = if plain {
                    word(&text)
                } else {
                    Value::from(&*text)
                };
                (
                    Node {
                        line,
                        it: It::One(it),
                    },
                    anchor,
                )
            }
            Event::Alias(which) => {
                let node = known.get(&which).cloned();
                (
                    node.ok_or_else(|| wrong("this name stands for nothing"))?,
                    0,
                )
            }
            Event::SequenceStart(anchor, _) => {
                open.push(Open::List(line, anchor, vec![]));
                continue;
            }
            Event::MappingStart(anchor, _) => {
                open.push(Open::Map(line, anchor, Names::default(), None));
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => match open.pop() {
                Some(Open::List(line, anchor, all)) => (
                    Node {
                        line,
                        it: It::List(all),
                    },
                    anchor,
                ),
                Some(Open::Map(line, anchor, all, _)) => (
                    Node {
                        line,
                        it: It::Map(all.all),
                    },
                    anchor,
                ),
                None => return Err(wrong("this ends something that never began")),
            },
            Event::DocumentStart(_) if whole.is_some() => {
                return Err(wrong(
                    "a second document begins here, and a workflow is one",
                ));
            }
            _ => continue,
        };
        count += node.size();
        if count > MOST * 4 || open.len() > DEEPEST {
            return Err(wrong("there is far too much in this file"));
        }
        if anchor != 0 {
            known.insert(anchor, node.clone());
        }
        match open.last_mut() {
            None => whole = Some(node),
            Some(Open::List(_, _, all)) => all.push(node),
            Some(Open::Map(_, _, all, name)) => match name.take() {
                Some(name) => all.all.push((name, node)),
                None => {
                    let text = node.text().ok_or_else(|| wrong("this cannot be a name"))?;
                    if !all.known.insert(text.clone()) {
                        return Err(wrong(&format!("{text} is here twice")));
                    }
                    *name = Some(text);
                }
            },
        }
    }
    whole.ok_or(Broken {
        line: 1,
        why: "there is nothing in this file".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn words_mean_what_they_mean_at_github() {
        let read = read(
            "on: push\nversion: 3.10\nquoted: '3.10'\nyes: true\nno: no\nnothing:\nhex: 0x1F\n\
             list: [1, a, 1.2.3]\nfold: >-\n  a\n  b\n",
        );
        let expected = json!({
            "on": "push", "version": 3.1, "quoted": "3.10", "yes": true, "no": "no",
            "nothing": null, "hex": 31, "list": [1, "a", "1.2.3"], "fold": "a b",
        });
        assert_eq!(read.unwrap().value(), expected);
    }

    #[test]
    fn a_name_stands_for_what_it_was_given_to() {
        let read = read("a: &it\n  x: 1\nb: *it\n").unwrap();
        assert_eq!(read.value(), json!({ "a": { "x": 1 }, "b": { "x": 1 } }));
        assert_eq!(read.get("a").unwrap().get("x").unwrap().line, 2);
    }

    #[test]
    fn a_small_file_cannot_become_enormous() {
        let mut text = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for n in 1..12 {
            let all = vec![format!("*a{}", n - 1); 10].join(", ");
            text += &format!("a{n}: &a{n} [{all}]\n");
        }
        assert!(read(&text).unwrap_err().why.contains("too much"));
        assert!(read(&"[".repeat(5000)).is_err());
    }

    #[test]
    fn mistakes_have_a_line() {
        assert_eq!(read("a: 1\nb: 2\na: 3\n").unwrap_err().line, 3);
        assert_eq!(read("a: 1\n b: 2\n").unwrap_err().line, 2);
        assert_eq!(read("").unwrap_err().line, 1);
    }
}
