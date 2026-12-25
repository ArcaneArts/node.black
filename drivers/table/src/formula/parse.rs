//! From text to a formula.

use super::{Node, Op, Problem, funcs};
use crate::field::Field;
use std::ops::Range;
use std::sync::Arc;

/// A formula, and its text with IDs in the place of names.
#[derive(Debug)]
pub(crate) struct Read {
    pub node: Node,
    pub text: String,
}

const LONGEST: usize = 5000;
const DEEPEST: usize = 50;
/// How many numbers, names and signs there can be. It also limits how deep the
/// result is, because every step down takes one.
const MOST: usize = 1000;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Text(String),
    /// A column in braces.
    Field(String),
    /// A function, a word such as `and`, or a column without braces.
    Word(String),
    Mark(&'static str),
    End,
}

const MARKS: [&str; 20] = [
    "<=", ">=", "<>", "!=", "==", "&&", "||", "+", "-", "*", "/", "%", "^", "&", "=", "<", ">",
    "(", ")", ",",
];

fn tokens(text: &str) -> Result<Vec<(Token, Range<usize>)>, Problem> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let start = at;
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        let token = if c == '{' {
            let end = rest.find('}');
            let end = end.ok_or_else(|| Problem::new(at..text.len(), "is missing a }"))?;
            at += end + 1;
            Token::Field(rest[1..end].trim().to_owned())
        } else if c == '"' || c == '“' || c == '”' {
            let mut found = String::new();
            let mut letters = rest.char_indices().skip(1).peekable();
            let mut end = None;
            while let Some((i, l)) = letters.next() {
                match l {
                    '\\' => match letters.next() {
                        Some((_, 'n')) => found.push('\n'),
                        Some((_, other)) => found.push(other),
                        None => break,
                    },
                    // Two quotes inside a text are one, as in a spreadsheet.
                    '"' if letters.peek().is_some_and(|(_, l)| *l == '"') => {
                        found.push('"');
                        letters.next();
                    }
                    '"' | '“' | '”' => {
                        end = Some(i + l.len_utf8());
                        break;
                    }
                    other => found.push(other),
                }
            }
            let end = end.ok_or_else(|| Problem::new(at..text.len(), "is missing a closing \""))?;
            at += end;
            Token::Text(found)
        } else if c.is_ascii_digit() || c == '.' {
            let digits = |b: u8| b.is_ascii_digit() || b == b'.';
            let end = rest.bytes().position(|b| !digits(b)).unwrap_or(rest.len());
            at += end;
            let number = rest[..end].parse();
            Token::Num(number.map_err(|_| Problem::new(start..at, "is not a number"))?)
        } else if c.is_alphabetic() || c == '_' {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
            at += end;
            Token::Word(rest[..end].to_owned())
        } else if let Some(mark) = MARKS.iter().find(|m| rest.starts_with(**m)) {
            at += mark.len();
            Token::Mark(mark)
        } else {
            let at = at..at + c.len_utf8();
            return Err(Problem::new(at, "does not belong here"));
        };
        out.push((token, start..at));
    }
    out.push((Token::End, text.len()..text.len()));
    Ok(out)
}

struct Parser<'a> {
    fields: &'a [Arc<Field>],
    tokens: Vec<(Token, Range<usize>)>,
    next: usize,
    depth: usize,
    /// Where columns are named, and by what ID.
    named: Vec<(Range<usize>, String)>,
}

/// Reads a formula. Columns can be named by what people call them or by ID.
pub(crate) fn parse(text: &str, fields: &[Arc<Field>]) -> Result<Read, Problem> {
    if text.trim().is_empty() {
        return Err(Problem::new(0..0, "is empty"));
    }
    if text.len() > LONGEST {
        return Err(Problem::new(
            0..0,
            format!("is longer than {LONGEST} characters"),
        ));
    }
    let tokens = tokens(text)?;
    if tokens.len() > MOST {
        return Err(Problem::new(0..0, "has too many parts"));
    }
    let mut parser = Parser {
        fields,
        tokens,
        next: 0,
        depth: 0,
        named: Vec::new(),
    };
    let node = parser.expression(0)?;
    let (token, at) = parser.peek();
    if token != Token::End {
        return Err(Problem::new(at, "does not belong here"));
    }
    let mut stored = String::new();
    let mut done = 0;
    for (at, id) in parser.named {
        stored += &text[done..at.start];
        stored += &format!("{{{id}}}");
        done = at.end;
    }
    stored += &text[done..];
    Ok(Read {
        node,
        text: stored.trim().to_owned(),
    })
}

/// A column by name or ID, and whether its end is meant: `{When.end}`.
pub(crate) fn find(name: &str, fields: &[Arc<Field>]) -> Option<(usize, bool)> {
    let by = |fits: &dyn Fn(&Field) -> bool| fields.iter().position(|f| !f.removed && fits(f));
    let low = name.to_lowercase();
    let found = by(&|f| f.name == name)
        .or_else(|| by(&|f| f.id == name))
        .or_else(|| by(&|f| f.name.to_lowercase() == low));
    if let Some(found) = found {
        return Some((found, false));
    }
    let (rest, part) = name.rsplit_once('.')?;
    let end = match part.trim().to_lowercase().as_str() {
        "end" => true,
        "start" => false,
        _ => return None,
    };
    let (found, _) = find(rest.trim(), fields)?;
    fields[found].has_end().then_some((found, end))
}

impl Parser<'_> {
    fn peek(&self) -> (Token, Range<usize>) {
        self.tokens[self.next].clone()
    }
    fn take(&mut self) -> (Token, Range<usize>) {
        let out = self.peek();
        self.next = (self.next + 1).min(self.tokens.len() - 1);
        out
    }
    fn expect(&mut self, mark: &'static str) -> Result<Range<usize>, Problem> {
        let (token, at) = self.take();
        match token == Token::Mark(mark) {
            true => Ok(at),
            false => Err(Problem::new(at, format!("is missing a {mark} here"))),
        }
    }

    /// What binds tighter has a higher number.
    fn expression(&mut self, least: u8) -> Result<Node, Problem> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Problem::new(self.peek().1, "is nested too deeply"));
        }
        let mut left = self.first()?;
        loop {
            let (token, at) = self.peek();
            let word = match &token {
                Token::Mark(mark) => (*mark).to_owned(),
                Token::Word(word) => word.to_lowercase(),
                _ => break,
            };
            let (op, binds) = match word.as_str() {
                "or" | "||" => (Op::Or, 1),
                "and" | "&&" => (Op::And, 2),
                "=" | "==" => (Op::Is, 4),
                "<>" | "!=" => (Op::Not, 4),
                "<" => (Op::Below, 4),
                "<=" => (Op::AtMost, 4),
                ">" => (Op::Above, 4),
                ">=" => (Op::AtLeast, 4),
                "&" => (Op::Join, 5),
                "+" => (Op::Add, 6),
                "-" => (Op::Sub, 6),
                "*" => (Op::Mul, 7),
                "/" => (Op::Div, 7),
                "%" => (Op::Rest, 7),
                "^" => (Op::Pow, 9),
                _ => break,
            };
            if binds < least {
                break;
            }
            self.take();
            // `2 ^ 3 ^ 2` is read from the right, everything else from the left.
            let right = self.expression(if op == Op::Pow { binds } else { binds + 1 })?;
            left = Node::Two(op, Box::new(left), Box::new(right), at);
        }
        self.depth -= 1;
        Ok(left)
    }

    fn first(&mut self) -> Result<Node, Problem> {
        let (token, at) = self.take();
        match token {
            Token::Num(n) => Ok(Node::Num(n)),
            Token::Text(text) => Ok(Node::Text(text)),
            Token::Field(name) => self.field(&name, at),
            Token::Mark("(") => {
                let inside = self.expression(0)?;
                self.expect(")")?;
                Ok(inside)
            }
            Token::Mark("-") => Ok(Node::Minus(Box::new(self.expression(8)?), at)),
            Token::Mark("+") => self.expression(8),
            Token::Word(word) => {
                if self.peek().0 == Token::Mark("(") && word.to_lowercase() != "not" {
                    return self.call(&word, at);
                }
                match word.to_lowercase().as_str() {
                    "true" | "yes" => Ok(Node::Yes(true)),
                    "false" | "no" => Ok(Node::Yes(false)),
                    "not" => Ok(Node::Opposite(Box::new(self.expression(3)?), at)),
                    _ => self.field(&word, at),
                }
            }
            Token::End => Err(Problem::new(at, "stops in the middle")),
            Token::Mark(_) => Err(Problem::new(at, "does not belong here")),
        }
    }

    fn field(&mut self, name: &str, at: Range<usize>) -> Result<Node, Problem> {
        let Some((field, end)) = find(name, self.fields) else {
            let names = self
                .fields
                .iter()
                .filter(|f| !f.removed)
                .map(|f| f.name.as_str());
            return Err(Problem::new(at, unknown("field", name, names)));
        };
        let id = &self.fields[field].id;
        let id = if end { format!("{id}.end") } else { id.clone() };
        self.named.push((at.clone(), id));
        Ok(Node::Field { field, end, at })
    }

    fn call(&mut self, name: &str, at: Range<usize>) -> Result<Node, Problem> {
        self.expect("(")?;
        let mut inputs = Vec::new();
        if self.peek().0 == Token::Mark(")") {
            self.take();
        } else {
            loop {
                inputs.push(self.expression(0)?);
                match self.take() {
                    (Token::Mark(","), _) => {}
                    (Token::Mark(")"), _) => break,
                    (_, here) => return Err(Problem::new(here, "is missing a ) or a , here")),
                }
            }
        }
        let low = name.to_lowercase();
        let count = inputs.len();
        match low.as_str() {
            "if" if count >= 2 => return Ok(Node::If(inputs, at)),
            "default" if count >= 2 => return Ok(Node::Default(inputs)),
            "if" => return Err(Problem::new(at, "needs a condition and a result")),
            "default" => return Err(Problem::new(at, "needs a value and another one")),
            _ => {}
        }
        let Some(func) = funcs::FUNCS.iter().find(|f| f.name == low) else {
            let names = funcs::FUNCS.iter().map(|f| f.name).chain(["if", "default"]);
            return Err(Problem::new(at, unknown("function", name, names)));
        };
        let most = if func.more {
            usize::MAX
        } else {
            func.takes.len()
        };
        if count < func.least || count > most {
            return Err(Problem::new(
                at,
                format!("is used like this: {}", func.usage),
            ));
        }
        Ok(Node::Call(func, inputs, at))
    }
}

/// Says that there is no such thing, and what might have been meant.
pub(crate) fn unknown<'a>(what: &str, name: &str, names: impl Iterator<Item = &'a str>) -> String {
    let low = name.to_lowercase();
    let near = names
        .map(|n| (distance(&low, &n.to_lowercase()), n))
        .min()
        .filter(|(far, _)| *far <= 1 + low.chars().count() / 4);
    match near {
        Some((_, near)) => format!("there is no {what} called {name}. Did you mean {near}?"),
        None => format!("there is no {what} called {name}"),
    }
}

/// How many letters have to change to get from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().take(60).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().take(60).enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let same = corner + usize::from(x != *y);
            corner = row[j + 1];
            row[j + 1] = same.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
