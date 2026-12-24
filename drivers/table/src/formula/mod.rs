//! A small language for columns that are worked out: `{Price} * {Quantity}`.
//!
//! It has numbers, texts, dates, conditions and functions. It has no loops, no
//! way for a column to depend on itself, and a limit on how much work one cell
//! may cause, so nothing runs forever.
//!
//! A formula is stored with the IDs of the columns, so renaming one breaks
//! nothing.

mod funcs;
mod parse;
mod run;

use crate::field::{Field, SUBTASKS, Type};
pub(crate) use parse::{parse, unknown};
pub(crate) use run::{Far, Rows, Work, check, compare, ids, needs_rows, roll, row_of, title};
use std::ops::Range;
use std::sync::Arc;

/// What is wrong with a formula, and where.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Problem {
    /// The bytes it is about.
    pub at: Range<usize>,
    pub why: String,
}

impl Problem {
    fn new(at: Range<usize>, why: impl Into<String>) -> Self {
        let why = why.into();
        Self { at, why }
    }
    /// In words, with the part it is about.
    pub(crate) fn told(&self, formula: &str) -> String {
        if self.at == (0..0) {
            // It is about all of it.
            return self.why.clone();
        }
        let part = formula.get(self.at.clone()).unwrap_or_default().trim();
        let before = formula.get(..self.at.start).unwrap_or(formula);
        let place = before.chars().count() + 1;
        match part.is_empty() {
            true => format!("{} (at character {place})", self.why),
            false => format!("{} (at character {place}: {part})", self.why),
        }
    }
}

/// What a formula or a column results in, as far as that is known before
/// looking at a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gives {
    Any,
    Num,
    Text,
    Yes,
    Day,
    Time,
    List,
}

impl Gives {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Num => "number",
            Self::Text => "text",
            Self::Yes => "yes",
            Self::Day => "date",
            Self::Time => "time",
            Self::List => "list",
        }
    }
    fn a(self) -> &'static str {
        match self {
            Self::Any => "anything",
            Self::Num => "a number",
            Self::Text => "a text",
            Self::Yes => "a yes or no",
            Self::Day => "a date",
            Self::Time => "a date with a time",
            Self::List => "a list",
        }
    }
    fn dated(self) -> bool {
        matches!(self, Self::Day | Self::Time)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Add,
    Sub,
    /// A date and a number of days. Known from what the columns hold, because a
    /// row without the date only has nothing there.
    Later,
    Earlier,
    Mul,
    Div,
    Rest,
    Pow,
    Join,
    Is,
    Not,
    Below,
    AtMost,
    Above,
    AtLeast,
    And,
    Or,
}

/// A formula that was read. Columns are named by their place in the table.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    Num(f64),
    Text(String),
    Yes(bool),
    Field {
        field: usize,
        end: bool,
        at: Range<usize>,
    },
    Minus(Box<Node>, Range<usize>),
    Opposite(Box<Node>, Range<usize>),
    Two(Op, Box<Node>, Box<Node>, Range<usize>),
    /// Conditions, each with a result, and what holds otherwise.
    If(Vec<Node>, Range<usize>),
    /// The first that is there and has no error.
    Default(Vec<Node>),
    Call(&'static funcs::Func, Vec<Node>, Range<usize>),
}

impl Node {
    fn at(&self) -> Range<usize> {
        match self {
            Self::Num(_) | Self::Text(_) | Self::Yes(_) | Self::Default(_) => 0..0,
            Self::Field { at, .. }
            | Self::Minus(_, at)
            | Self::Opposite(_, at)
            | Self::Two(.., at)
            | Self::If(_, at)
            | Self::Call(.., at) => at.clone(),
        }
    }

    /// Every column it looks at.
    pub(crate) fn fields(&self, out: &mut Vec<usize>) {
        match self {
            Self::Num(_) | Self::Text(_) | Self::Yes(_) => {}
            Self::Field { field, .. } => out.push(*field),
            Self::Minus(one, _) | Self::Opposite(one, _) => one.fields(out),
            Self::Two(_, a, b, _) => {
                a.fields(out);
                b.fields(out);
            }
            Self::If(all, _) | Self::Default(all) | Self::Call(_, all, _) => {
                all.iter().for_each(|one| one.fields(out));
            }
        }
    }
}

/// A column that is worked out, ready to be used on many rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ready {
    /// It is stored, so there is nothing to work out.
    Stored,
    Formula(Node),
    Rollup {
        /// The relation, or nothing for the subtasks.
        over: Option<usize>,
        /// What to look at in the rows it leads to. Only `count` needs none.
        what: Option<usize>,
    },
    /// The same over rows of another table: the relation that leads there. The
    /// column to look at is only known to that table.
    Elsewhere(usize),
    /// Rows of another table that lead here.
    Mirror,
    /// It cannot work, and why.
    Wrong(String),
}

/// Prepares every column. A mistake in one is an error in its cells and leaves
/// the others alone.
pub(crate) fn prepare(fields: &[Arc<Field>]) -> (Vec<Ready>, Vec<Gives>) {
    let mut ready: Vec<Ready> = fields.iter().map(|f| read(f, fields)).collect();
    let mut gives = vec![Gives::Any; fields.len()];
    let mut state = vec![State::New; fields.len()];
    for i in 0..fields.len() {
        settle(i, fields, &mut ready, &mut gives, &mut state);
    }
    (ready, gives)
}

fn read(field: &Field, fields: &[Arc<Field>]) -> Ready {
    let place = |id: &str| fields.iter().position(|f| f.id == id && !f.removed);
    match field.kind {
        Type::Formula => match parse(&field.formula, fields) {
            Ok(read) => Ready::Formula(read.node),
            Err(problem) => Ready::Wrong(problem.told(&field.formula)),
        },
        Type::Rollup => {
            let over = match field.over.as_str() {
                SUBTASKS => None,
                id => {
                    let found = place(id).filter(|i| fields[*i].kind == Type::Relation);
                    let Some(over) = found else {
                        return Ready::Wrong("the relation it counts over is gone".into());
                    };
                    if !fields[over].inside() {
                        return Ready::Elsewhere(over);
                    }
                    Some(over)
                }
            };
            let what = place(&field.what);
            if what.is_none()
                && field.how != "count"
                && !(field.how == "done" && field.what.is_empty())
            {
                return Ready::Wrong("the field it looks at is gone".into());
            }
            Ready::Rollup { over, what }
        }
        _ if field.mirror() => Ready::Mirror,
        _ => Ready::Stored,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    New,
    Open,
    Settled,
}

/// Works out what a column gives, after the columns it depends on. One that
/// leads back to itself is an error in every column on the way round.
fn settle(
    i: usize,
    fields: &[Arc<Field>],
    ready: &mut Vec<Ready>,
    gives: &mut Vec<Gives>,
    state: &mut Vec<State>,
) -> bool {
    match state[i] {
        State::Settled => return true,
        State::Open => return false,
        State::New => state[i] = State::Open,
    }
    let needs = needs(&ready[i]);
    let round = needs
        .iter()
        .find(|n| !settle(**n, fields, ready, gives, state));
    if let Some(round) = round {
        let name = &fields[*round].name;
        ready[i] = Ready::Wrong(format!("depends on {name}, which leads back to it"));
    }
    gives[i] = match &ready[i] {
        Ready::Formula(node) => match run::check(node, fields, gives) {
            Ok(found) => {
                if let Ready::Formula(node) = &mut ready[i] {
                    run::mark_dates(node, fields, gives);
                }
                found
            }
            Err(problem) => {
                ready[i] = Ready::Wrong(problem.told(&fields[i].formula));
                Gives::Any
            }
        },
        Ready::Rollup { what, .. } => {
            let what = what.map_or(Gives::Any, |w| gives[w]);
            match fields[i].how.as_str() {
                "list" => Gives::List,
                "earliest" | "latest" if what == Gives::Time => Gives::Time,
                "earliest" | "latest" => Gives::Day,
                _ => Gives::Num,
            }
        }
        Ready::Stored => stored(&fields[i]),
        Ready::Mirror => Gives::List,
        // Whether the dates there have a time is not known here.
        Ready::Elsewhere(_) => match fields[i].how.as_str() {
            "list" => Gives::List,
            "earliest" | "latest" => Gives::Any,
            _ => Gives::Num,
        },
        Ready::Wrong(_) => Gives::Any,
    };
    state[i] = State::Settled;
    round.is_none()
}

/// The columns something needs to be worked out.
pub(crate) fn needs(ready: &Ready) -> Vec<usize> {
    let mut out = Vec::new();
    match ready {
        Ready::Formula(node) => node.fields(&mut out),
        Ready::Rollup { what, .. } => out.extend(what),
        _ => {}
    }
    out
}

fn stored(field: &Field) -> Gives {
    match field.kind {
        t if t.numeric() => Gives::Num,
        Type::Checkbox => Gives::Yes,
        Type::Date if field.time => Gives::Time,
        Type::Date => Gives::Day,
        Type::MadeAt | Type::ChangedAt => Gives::Time,
        Type::SeveralOf | Type::Person | Type::Link | Type::Relation | Type::Files => Gives::List,
        _ => Gives::Text,
    }
}

/// A list of every function, with how to use it, for the help next to a
/// formula.
pub(crate) fn help() -> Vec<(&'static str, &'static str, &'static str)> {
    let special = [
        (
            "if",
            "if(condition, then, otherwise)",
            "Picks one of two results",
        ),
        (
            "default",
            "default(value, other)",
            "The other one if the first is empty or an error",
        ),
    ];
    let all = funcs::FUNCS.iter().map(|f| (f.name, f.usage, f.about));
    special.into_iter().chain(all).collect()
}
