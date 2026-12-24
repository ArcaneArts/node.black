//! Working out what a formula gives for one row.

use super::funcs::{Done, LONGEST};
use super::{Gives, Node, Op, Problem, Ready};
use crate::dates::{self, Clock, DAY};
use crate::field::{DONE, Field, Type, slug};
use crate::table::Sheet;
use crate::value::{Val, stored, stored_end};
use nbk_driver::{Fields, Value};
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Where a rollup finds the rows a relation leads to.
pub(crate) trait Rows: Sync {
    /// One row, if it is there.
    fn row(&self, id: &str) -> Option<&Fields>;
    /// The IDs of the subtasks of a row.
    fn under(&self, id: &str) -> Vec<&str>;
    /// Another table, by the ref a relation has.
    fn far(&self, to: &str) -> Option<&Far>;
    /// The rows of another table that lead to a row here, for one column.
    fn leading_here(&self, field: &str, id: &str) -> Vec<&str>;
}

/// As much of another table as is needed.
pub(crate) struct Far {
    pub sheet: Sheet,
    pub rows: HashMap<String, Fields>,
    /// Why there is nothing here, if whoever asks cannot open it.
    pub closed: Option<String>,
}

/// The ID in a ref to a row of another table.
pub(crate) fn row_of(r#ref: &str) -> &str {
    r#ref.split_once("#row/").map_or("", |(_, id)| id)
}

/// No other rows at all.
pub(crate) struct Nothing;

impl Rows for Nothing {
    fn row(&self, _: &str) -> Option<&Fields> {
        None
    }
    fn under(&self, _: &str) -> Vec<&str> {
        Vec::new()
    }
    fn far(&self, _: &str) -> Option<&Far> {
        None
    }
    fn leading_here(&self, _: &str, _: &str) -> Vec<&str> {
        Vec::new()
    }
}

/// The most work one cell may cause.
const MOST: u32 = 200_000;
/// How far formulas may lead into each other.
const DEEPEST: u32 = 800;

/// Works out cells.
pub(crate) struct Work<'a> {
    pub sheet: &'a Sheet,
    pub rows: &'a dyn Rows,
    left: Cell<u32>,
    depth: Cell<u32>,
}

impl<'a> Work<'a> {
    pub(crate) fn new(sheet: &'a Sheet, rows: &'a dyn Rows) -> Self {
        let (left, depth) = (Cell::new(0), Cell::new(0));
        Self {
            sheet,
            rows,
            left,
            depth,
        }
    }

    /// The value of one column in one row.
    pub(crate) fn value(&self, id: &str, row: &Fields, field: usize) -> Val {
        self.left.set(MOST);
        self.depth.set(0);
        self.cell(id, row, field)
    }

    fn cell(&self, id: &str, row: &Fields, field: usize) -> Val {
        let def = &self.sheet.fields[field];
        match &self.sheet.ready[field] {
            Ready::Stored => stored(def, row, &self.sheet.people),
            Ready::Formula(node) => self.run(id, row, node).unwrap_or_else(Val::Bad),
            Ready::Rollup { over, what } => {
                let rolled = self.rollup(id, row, def, *over, *what);
                rolled.unwrap_or_else(Val::Bad)
            }
            Ready::Mirror => {
                let all = self.rows.leading_here(&def.id, id).into_iter();
                Val::list(all.map(Val::text).collect())
            }
            Ready::Elsewhere(over) => {
                let rolled = self.rollup_far(id, row, def, *over);
                rolled.unwrap_or_else(Val::Bad)
            }
            Ready::Wrong(why) => Val::Bad(why.clone()),
        }
    }

    fn spend(&self) -> Result<(), String> {
        let left = self.left.get().checked_sub(1);
        self.left.set(left.ok_or("takes too long to work out")?);
        Ok(())
    }

    fn rollup(
        &self,
        id: &str,
        row: &Fields,
        def: &Field,
        over: Option<usize>,
        what: Option<usize>,
    ) -> Done {
        let ids: Vec<String> = match over {
            None => self.rows.under(id).into_iter().map(str::to_owned).collect(),
            Some(over) => {
                let ids = ids(&self.sheet.fields[over], row);
                ids.into_iter().map(str::to_owned).collect()
            }
        };
        let mut found = Vec::new();
        let mut finished = 0;
        for id in &ids {
            self.spend()?;
            // A row that is gone or archived does not count.
            let Some(row) = self.rows.row(id).filter(|r| !yes(r, "archived")) else {
                continue;
            };
            finished += usize::from(yes(row, DONE));
            found.push(match what {
                Some(what) => match self.cell(id, row, what) {
                    Val::Bad(why) => return Err(why),
                    found => found,
                },
                None => Val::Empty,
            });
        }
        roll(&def.how, &found, finished, &self.sheet.clock)
    }

    fn refs(&self, id: &str, row: &Fields, over: usize) -> Vec<String> {
        let over = &self.sheet.fields[over];
        let all = match over.mirror() {
            true => self.rows.leading_here(&over.id, id),
            false => ids(over, row),
        };
        all.into_iter().map(str::to_owned).collect()
    }

    fn rollup_far(&self, id: &str, row: &Fields, def: &Field, over: usize) -> Done {
        let refs = self.refs(id, row, over);
        let to = &self.sheet.fields[over].to;
        let far = self.rows.far(to).ok_or("the other table was not read")?;
        if let Some(why) = &far.closed {
            return Err(why.clone());
        }
        let what = match def.what.as_str() {
            "" => None,
            what => Some(far.sheet.at(what).ok_or("the field it looks at is gone")?),
        };
        if what.is_some_and(|what| needs_rows(&far.sheet, what)) {
            return Err("looks at something that is counted itself, in another table".into());
        }
        let nothing = Nothing;
        let there = Work::new(&far.sheet, &nothing);
        let (mut found, mut finished) = (Vec::new(), 0);
        for one in &refs {
            self.spend()?;
            let id = row_of(one);
            let Some(row) = far.rows.get(id).filter(|r| !yes(r, "archived")) else {
                continue;
            };
            finished += usize::from(yes(row, DONE));
            found.push(match what.map(|what| there.value(id, row, what)) {
                Some(Val::Bad(why)) => return Err(why),
                found => found.unwrap_or(Val::Empty),
            });
        }
        roll(&def.how, &found, finished, &self.sheet.clock)
    }

    /// The titles behind a relation, which is what people see in the cell.
    pub(crate) fn titles(&self, id: &str, row: &Fields, field: usize) -> Vec<String> {
        let def = &self.sheet.fields[field];
        let refs = self.refs(id, row, field);
        let named = |one: &String| match def.inside() {
            true => self.rows.row(one).map(title).map(str::to_owned),
            false => {
                let far = self.rows.far(&def.to)?;
                far.rows.get(row_of(one)).map(title).map(str::to_owned)
            }
        };
        refs.iter().filter_map(named).collect()
    }

    fn run(&self, id: &str, row: &Fields, node: &Node) -> Done {
        self.spend()?;
        let depth = self.depth.get() + 1;
        if depth > DEEPEST {
            return Err("is nested too deeply".into());
        }
        self.depth.set(depth);
        let out = self.step(id, row, node);
        self.depth.set(depth - 1);
        out
    }

    fn step(&self, id: &str, row: &Fields, node: &Node) -> Done {
        match node {
            Node::Num(n) => Ok(Val::Num(*n)),
            Node::Text(text) => Ok(Val::text(text.as_str())),
            Node::Yes(yes) => Ok(Val::Yes(*yes)),
            Node::Field { field, end, .. } => {
                let def = &self.sheet.fields[*field];
                if *end {
                    return Ok(stored_end(def, row, &self.sheet.people));
                }
                if def.kind == Type::Relation {
                    let titles = self.titles(id, row, *field).into_iter();
                    return Ok(Val::list(titles.map(Val::text).collect()));
                }
                match self.cell(id, row, *field) {
                    Val::Bad(why) => Err(why),
                    found => Ok(found),
                }
            }
            Node::Minus(one, _) => {
                let one = number(&self.run(id, row, one)?)?;
                Ok(one.map_or(Val::Empty, |n| Val::num(-n)))
            }
            Node::Opposite(one, _) => Ok(Val::Yes(!truth(&self.run(id, row, one)?)?)),
            Node::Two(Op::And, a, b, _) => {
                let both = truth(&self.run(id, row, a)?)? && truth(&self.run(id, row, b)?)?;
                Ok(Val::Yes(both))
            }
            Node::Two(Op::Or, a, b, _) => {
                let one = truth(&self.run(id, row, a)?)? || truth(&self.run(id, row, b)?)?;
                Ok(Val::Yes(one))
            }
            Node::Two(op, a, b, _) => {
                let (a, b) = (self.run(id, row, a)?, self.run(id, row, b)?);
                two(*op, &a, &b, &self.sheet.clock)
            }
            Node::If(all, _) => {
                for pair in all.chunks(2) {
                    match pair {
                        [when, then] => {
                            if truth(&self.run(id, row, when)?)? {
                                return self.run(id, row, then);
                            }
                        }
                        [other] => return self.run(id, row, other),
                        _ => {}
                    }
                }
                Ok(Val::Empty)
            }
            Node::Default(all) => {
                for one in all {
                    match self.run(id, row, one) {
                        Ok(found) if !found.is_empty() => return Ok(found),
                        _ => {}
                    }
                }
                Ok(Val::Empty)
            }
            Node::Call(func, all, _) => {
                let all = all.iter().map(|one| self.run(id, row, one));
                (func.run)(&all.collect::<Result<Vec<_>, _>>()?, &self.sheet.clock)
            }
        }
    }
}

/// One value out of many, in one of the ways a rollup or a total knows.
/// `finished` is how many of the rows are done.
pub(crate) fn roll(how: &str, found: &[Val], finished: usize, clock: &Clock) -> Done {
    let count = |n: usize| Ok(Val::Num(n as f64));
    let there = flat(found);
    let numbers = || -> Result<Vec<f64>, String> {
        let all = there.iter().map(|v| Ok(number(v)?.unwrap_or_default()));
        all.collect()
    };
    let most = |wanted: Ordering| {
        let mut best: Option<&Val> = None;
        for one in &there {
            if best.is_none_or(|best| compare(one, best, clock) == Some(wanted)) {
                best = Some(one);
            }
        }
        Ok(best.cloned().unwrap_or(Val::Empty))
    };
    match how {
        "count" => count(found.len()),
        "filled" => count(found.iter().filter(|v| !v.is_empty()).count()),
        "empty" => count(found.iter().filter(|v| v.is_empty()).count()),
        "unique" => {
            let mut all: Vec<_> = there.iter().map(|v| v.shown(clock)).collect();
            all.sort_unstable();
            all.dedup();
            count(all.len())
        }
        "sum" => Ok(Val::num(numbers()?.iter().sum())),
        "average" if there.is_empty() => Ok(Val::Empty),
        "average" => Ok(Val::num(
            numbers()?.iter().sum::<f64>() / there.len() as f64,
        )),
        "lowest" | "earliest" => most(Ordering::Less),
        "highest" | "latest" => most(Ordering::Greater),
        "done" if found.is_empty() => Ok(Val::Empty),
        "done" => Ok(Val::num(finished as f64 / found.len() as f64)),
        _ => Ok(Val::list(there.into_iter().cloned().collect())),
    }
}

fn yes(row: &Fields, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool) == Some(true)
}

/// What to call a row.
pub(crate) fn title(row: &Fields) -> &str {
    let title = row.get("title").and_then(Value::as_str);
    title.filter(|t| !t.is_empty()).unwrap_or("Untitled")
}

/// The IDs a relation leads to.
pub(crate) fn ids<'a>(field: &Field, row: &'a Fields) -> Vec<&'a str> {
    let all = row.get(&field.id).and_then(Value::as_array);
    all.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Everything that is there, with lists taken apart.
pub(super) fn flat(all: &[Val]) -> Vec<&Val> {
    let mut out = Vec::new();
    for one in all {
        match one {
            Val::Empty => {}
            Val::List(inside) => out.extend(flat(inside)),
            other => out.push(other),
        }
    }
    out
}

pub(super) fn number(v: &Val) -> Result<Option<f64>, String> {
    match v {
        Val::Empty => Ok(None),
        Val::Num(n) => Ok(Some(*n)),
        Val::Yes(yes) => Ok(Some(f64::from(u8::from(*yes)))),
        Val::Text(text) | Val::Pick(_, text) => Err(format!("{text} is not a number")),
        Val::List(_) => Err("a list is not a number".into()),
        Val::Day(_) | Val::Time(_) => Err("a date is not a number".into()),
        Val::Bad(why) => Err(why.clone()),
    }
}

fn truth(v: &Val) -> Result<bool, String> {
    match v {
        Val::Empty => Ok(false),
        Val::Yes(yes) => Ok(*yes),
        Val::Bad(why) => Err(why.clone()),
        _ => Err("a condition has to be yes or no".into()),
    }
}

/// Which comes first, if that can be said.
pub(crate) fn compare(a: &Val, b: &Val, clock: &Clock) -> Option<Ordering> {
    let word = |v: &Val| match v {
        Val::Text(text) | Val::Pick(_, text) => Some(text.to_lowercase()),
        _ => None,
    };
    match (a, b) {
        (Val::Num(_) | Val::Yes(_), Val::Num(_) | Val::Yes(_)) => {
            let (a, b) = (number(a).ok()??, number(b).ok()??);
            a.partial_cmp(&b)
        }
        (Val::Day(a), Val::Day(b)) => Some(a.cmp(b)),
        (Val::Time(a), Val::Time(b)) => Some(a.cmp(b)),
        // A moment and a day: is it before that day, on it, or after?
        (Val::Time(a), Val::Day(b)) => Some(clock.day_of(*a)?.cmp(b)),
        (Val::Day(a), Val::Time(b)) => Some(a.cmp(&clock.day_of(*b)?)),
        _ => Some(word(a)?.cmp(&word(b)?)),
    }
}

/// Whether two values are the same, as people would say it.
pub(super) fn same(a: &Val, b: &Val, clock: &Clock) -> bool {
    match (a, b) {
        // The ID of a choice is what it was called first. So a formula that
        // says "Done" still works after somebody renames that to "Finished".
        (Val::Pick(id, name), Val::Text(text)) | (Val::Text(text), Val::Pick(id, name)) => {
            name.to_lowercase() == text.to_lowercase() || *id == slug(text)
        }
        (Val::Empty, b) => b.is_empty(),
        (Val::List(a), Val::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, clock))
        }
        _ => compare(a, b, clock) == Some(Ordering::Equal),
    }
}

/// A date and a number of days, weeks, months, years, hours or minutes.
pub(super) fn add_unit(date: &Val, n: f64, unit: &str, clock: &Clock) -> Done {
    let far = || "is too far away".to_owned();
    let unit = unit.trim().to_lowercase();
    let exact = match unit.trim_end_matches('s') {
        "hour" => Some(DAY / 24),
        "minute" => Some(DAY / 24 / 60),
        _ => None,
    };
    if n.abs() > 1e7 {
        return Err(far());
    }
    if let Some(one) = exact {
        let at = match date {
            Val::Time(at) => *at,
            Val::Day(day) => clock.start(*day).ok_or_else(far)?,
            Val::Empty => return Ok(Val::Empty),
            _ => return Err("is not a date".into()),
        };
        return at
            .checked_add((n * one as f64) as i64)
            .map(Val::Time)
            .ok_or_else(far);
    }
    let n = n.trunc() as i64;
    let span = jiff::Span::new();
    let span = match unit.trim_end_matches('s') {
        "day" => span.try_days(n),
        "week" => span.try_weeks(n),
        "month" => span.try_months(n),
        "year" => span.try_years(n),
        _ => {
            return Err(format!(
                "{unit} is not days, weeks, months, years, hours or minutes"
            ));
        }
    };
    let span = span.map_err(|_| far())?;
    match date {
        Val::Empty => Ok(Val::Empty),
        Val::Day(day) => day.checked_add(span).map(Val::Day).map_err(|_| far()),
        Val::Time(at) => {
            let at = clock.civil(*at).and_then(|at| at.checked_add(span).ok());
            let at = at.and_then(|at| at.to_zoned(clock.zone.clone()).ok());
            at.map(|at| Val::Time(at.timestamp().as_millisecond()))
                .ok_or_else(far)
        }
        _ => Err("is not a date".into()),
    }
}

fn two(op: Op, a: &Val, b: &Val, clock: &Clock) -> Done {
    let none = a.is_empty() || b.is_empty();
    let dated = |v: &Val| matches!(v, Val::Day(_) | Val::Time(_));
    if matches!(op, Op::Later | Op::Earlier) {
        let (date, days) = if dated(a) || op == Op::Earlier {
            (a, b)
        } else {
            (b, a)
        };
        if !dated(date) {
            return Ok(Val::Empty);
        }
        let days = number(days)?.unwrap_or_default();
        return add_unit(
            date,
            if op == Op::Later { days } else { -days },
            "days",
            clock,
        );
    }
    match op {
        Op::Is => return Ok(Val::Yes(same(a, b, clock))),
        Op::Not => return Ok(Val::Yes(!same(a, b, clock))),
        Op::Below | Op::AtMost | Op::Above | Op::AtLeast => {
            if none {
                // Something without a date is neither early nor late.
                return Ok(Val::Yes(false));
            }
            let order = compare(a, b, clock).ok_or("cannot compare these")?;
            return Ok(Val::Yes(match op {
                Op::Below => order.is_lt(),
                Op::AtMost => order.is_le(),
                Op::Above => order.is_gt(),
                _ => order.is_ge(),
            }));
        }
        Op::Join => return join(a, b, clock),
        Op::Add | Op::Sub if a.is_empty() && b.is_empty() => return Ok(Val::Empty),
        _ => {}
    }
    let texts = |v: &Val| matches!(v, Val::Text(_) | Val::Pick(..));
    match (op, a, b) {
        (Op::Add, a, b) if texts(a) || texts(b) => return join(a, b, clock),
        // How long it is until a date that is not there, nobody knows.
        (Op::Sub, a, b) if none && (dated(a) || dated(b)) => return Ok(Val::Empty),
        (Op::Sub, Val::Day(_) | Val::Time(_), Val::Day(_) | Val::Time(_)) => {
            if let (Val::Time(a), Val::Time(b)) = (a, b) {
                return Ok(Val::num((a - b) as f64 / DAY as f64));
            }
            let (a, b) = (super::funcs::day(a, clock)?, super::funcs::day(b, clock)?);
            let days = a.zip(b).map(|(a, b)| dates::days_between(b, a));
            return Ok(days.map_or(Val::Empty, |days| Val::Num(days as f64)));
        }
        (Op::Add | Op::Sub, Val::Day(_) | Val::Time(_), n) => {
            let n = number(n)?.unwrap_or_default();
            return add_unit(a, if op == Op::Add { n } else { -n }, "days", clock);
        }
        (Op::Add, n, Val::Day(_) | Val::Time(_)) => {
            return add_unit(b, number(n)?.unwrap_or_default(), "days", clock);
        }
        _ => {}
    }
    let (a, b) = (number(a)?, number(b)?);
    if matches!(op, Op::Add | Op::Sub) {
        let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
        return Ok(Val::num(if op == Op::Add { a + b } else { a - b }));
    }
    // Two times nothing is not known, which is something else than 0.
    let (Some(a), Some(b)) = (a, b) else {
        return Ok(Val::Empty);
    };
    match op {
        Op::Div | Op::Rest if b == 0.0 => Err("divides by 0".into()),
        Op::Mul => Ok(Val::num(a * b)),
        Op::Div => Ok(Val::num(a / b)),
        Op::Rest => Ok(Val::num(a - b * (a / b).floor())),
        _ => Ok(Val::num(a.powf(b))),
    }
}

fn join(a: &Val, b: &Val, clock: &Clock) -> Done {
    let text = a.shown(clock) + &b.shown(clock);
    match text.len() > LONGEST {
        true => Err("is too long".into()),
        false => Ok(Val::text(text)),
    }
}

/// Marks every sum of a date and some days. Only after [`check`] found nothing.
pub(super) fn mark_dates(node: &mut Node, fields: &[Arc<Field>], gives: &[Gives]) {
    // A date and a text make a text, so what comes out decides.
    let dated = check(node, fields, gives).is_ok_and(Gives::dated);
    match node {
        Node::Num(_) | Node::Text(_) | Node::Yes(_) | Node::Field { .. } => {}
        Node::Minus(one, _) | Node::Opposite(one, _) => mark_dates(one, fields, gives),
        Node::Two(op, a, b, _) => {
            match op {
                Op::Add if dated => *op = Op::Later,
                Op::Sub if dated => *op = Op::Earlier,
                _ => {}
            }
            mark_dates(a, fields, gives);
            mark_dates(b, fields, gives);
        }
        Node::If(all, _) | Node::Default(all) | Node::Call(_, all, _) => {
            all.iter_mut()
                .for_each(|one| mark_dates(one, fields, gives));
        }
    }
}

/// Finds mistakes before any row is looked at, and says what comes out.
pub(crate) fn check(node: &Node, fields: &[Arc<Field>], gives: &[Gives]) -> Result<Gives, Problem> {
    let inside = |node: &Node| check(node, fields, gives);
    match node {
        Node::Num(_) => Ok(Gives::Num),
        Node::Text(_) => Ok(Gives::Text),
        Node::Yes(_) => Ok(Gives::Yes),
        Node::Field { field, .. } => Ok(gives[*field]),
        Node::Minus(one, at) => {
            takes(Gives::Num, inside(one)?, at, "a minus")?;
            Ok(Gives::Num)
        }
        Node::Opposite(one, at) => {
            takes(Gives::Yes, inside(one)?, at, "not")?;
            Ok(Gives::Yes)
        }
        Node::Two(op, a, b, at) => check_two(*op, inside(a)?, inside(b)?, at),
        Node::If(all, at) => {
            let mut out = None;
            for pair in all.chunks(2) {
                if let [when, _] = pair {
                    let at = if when.at().is_empty() {
                        at.clone()
                    } else {
                        when.at()
                    };
                    takes(Gives::Yes, inside(when)?, &at, "a condition")?;
                }
                let then = inside(&pair[pair.len() - 1])?;
                out = Some(either(out, then));
            }
            Ok(out.unwrap_or(Gives::Any))
        }
        Node::Default(all) => {
            let mut out = None;
            for one in all {
                out = Some(either(out, inside(one)?));
            }
            Ok(out.unwrap_or(Gives::Any))
        }
        Node::Call(func, all, at) => {
            let mut given = Vec::new();
            for (i, one) in all.iter().enumerate() {
                let found = inside(one)?;
                let wanted = func.takes.get(i).or(func.takes.last());
                takes(*wanted.unwrap_or(&Gives::Any), found, at, func.name)?;
                given.push(found);
            }
            // These give back what they are given.
            let same = ["min", "max", "add"].contains(&func.name);
            let first = given.first().copied().filter(|g| *g != Gives::List);
            Ok(match first {
                Some(first) if same && given.iter().all(|g| *g == first) => first,
                Some(first) if func.name == "add" && first == Gives::Time => first,
                _ => func.gives,
            })
        }
    }
}

fn either(a: Option<Gives>, b: Gives) -> Gives {
    match a {
        None => b,
        Some(a) if a == b => a,
        _ => Gives::Any,
    }
}

/// Whether something can be used where something else is wanted.
fn takes(wanted: Gives, found: Gives, at: &Range<usize>, who: &str) -> Result<(), Problem> {
    let fits = match (wanted, found) {
        // Anything can be written as a text.
        (Gives::Any | Gives::Text, _) | (_, Gives::Any) => true,
        (Gives::Num, Gives::Yes) => true,
        (a, b) if a.dated() => b.dated(),
        (a, b) => a == b,
    };
    if fits {
        return Ok(());
    }
    let why = format!("{who} needs {} and gets {}", wanted.a(), found.a());
    Err(Problem::new(at.clone(), why))
}

fn check_two(op: Op, a: Gives, b: Gives, at: &Range<usize>) -> Result<Gives, Problem> {
    use Gives::*;
    let wrong = |how: &str| {
        let why = format!("cannot {how} {} and {}", a.a(), b.a());
        Err(Problem::new(at.clone(), why))
    };
    let open = a == Any || b == Any;
    let numbers = |g: Gives| matches!(g, Num | Yes | Any);
    match op {
        Op::And | Op::Or => {
            for one in [a, b] {
                takes(Yes, one, at, if op == Op::And { "and" } else { "or" })?;
            }
            Ok(Yes)
        }
        Op::Join => Ok(Text),
        Op::Is | Op::Not | Op::Below | Op::AtMost | Op::Above | Op::AtLeast => {
            if (a == List) != (b == List) && !open {
                let why = "compares a list with one thing. Use has(list, value)";
                return Err(Problem::new(at.clone(), why));
            }
            let alike = a == b || a.dated() && b.dated() || numbers(a) && numbers(b);
            let list = a == List && op != Op::Is && op != Op::Not;
            if (alike || open) && !list {
                Ok(Yes)
            } else {
                wrong("compare")
            }
        }
        Op::Add if a == Text || b == Text => Ok(Text),
        Op::Add if a.dated() && b.dated() => wrong("add"),
        Op::Later | Op::Earlier => Ok(if a.dated() { a } else { b }),
        Op::Add | Op::Sub if a.dated() && numbers(b) => Ok(if b == Any { Any } else { a }),
        Op::Add if b.dated() && numbers(a) => Ok(if a == Any { Any } else { b }),
        Op::Sub if a.dated() && b.dated() => Ok(Num),
        Op::Sub if b.dated() && a == Any => Ok(Num),
        Op::Add | Op::Sub if a == Any || b == Any => Ok(Any),
        Op::Add if !numbers(a) || !numbers(b) => wrong("add"),
        Op::Sub if !numbers(a) || !numbers(b) => wrong("subtract"),
        Op::Mul | Op::Div | Op::Rest | Op::Pow if !numbers(a) || !numbers(b) => {
            wrong(if op == Op::Mul { "multiply" } else { "divide" })
        }
        _ => Ok(Num),
    }
}

/// Whether working out a column can need other rows.
pub(crate) fn needs_rows(sheet: &Sheet, field: usize) -> bool {
    match &sheet.ready[field] {
        Ready::Rollup { .. } | Ready::Elsewhere(_) | Ready::Mirror => true,
        Ready::Formula(node) => {
            let mut used = Vec::new();
            node.fields(&mut used);
            let relation = |f: &usize| sheet.fields[*f].kind == Type::Relation;
            used.iter().any(|f| relation(f) || needs_rows(sheet, *f))
        }
        _ => false,
    }
}
