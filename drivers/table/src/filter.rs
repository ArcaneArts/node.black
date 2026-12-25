//! Which rows somebody wants to see.
//!
//! A filter is data: `{"all": [...]}`, `{"any": [...]}`, `{"not": ...}`, or one
//! test, `{"field": "when", "is": "before", "value": "today"}`. As much of it as
//! possible is given to the store, which has indexes. The rest is looked at
//! here, row by row.

use crate::dates::{self, Clock};
use crate::field::Field;
use crate::formula::{Gives, Ready, Work};
use crate::table::Sheet;
use crate::value::{self, Val, number, stored_end, yes};
use jiff::civil::Date;
use nbk_driver::*;

/// A filter that was read.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Filter {
    All(Vec<Filter>),
    Any(Vec<Filter>),
    Not(Box<Filter>),
    Test(usize, Want),
}

/// What a value has to be like.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Want {
    Empty,
    Yes,
    Number(f64),
    /// All must hold: at least this much, or less than this.
    Numbers(Vec<(Edge, f64)>),
    /// The same for dates. The first says whether the end of a range is meant.
    Dates(Vec<Bound>),
    Text(String),
    Has(String),
    /// One of these choices, people or rows.
    AnyOf(Vec<String>),
}

/// One side of a date: whether it is about the end of a range, which side, and
/// where.
type Bound = (bool, Edge, When);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    AtLeast,
    Below,
}

/// A day, or a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum When {
    Day(Date),
    Time(Time),
}

const DEEPEST: usize = 10;
const MOST: usize = 200;

fn wrong(why: impl Into<String>) -> Error {
    Error::bad_input("filter", why)
}

impl Filter {
    /// Reads a filter. A test on a column that is gone is an error, or left out
    /// if `lenient`, because a view must still open after somebody removed a
    /// column.
    pub(crate) fn read(value: &Value, sheet: &Sheet, lenient: bool) -> Result<Self> {
        let mut count = 0;
        let read = Self::part(value, sheet, lenient, 0, &mut count)?;
        Ok(read.unwrap_or(Self::All(Vec::new())))
    }

    fn part(
        value: &Value,
        sheet: &Sheet,
        lenient: bool,
        depth: usize,
        count: &mut usize,
    ) -> Result<Option<Self>> {
        *count += 1;
        if depth > DEEPEST || *count > MOST {
            return Err(wrong("has too many parts"));
        }
        if value.is_null() {
            return Ok(None);
        }
        for (key, any) in [("all", false), ("any", true)] {
            let Some(parts) = value.get(key) else {
                continue;
            };
            let parts = parts
                .as_array()
                .ok_or_else(|| wrong(format!("{key} must be a list")))?;
            let mut out = Vec::new();
            for one in parts {
                out.extend(Self::part(one, sheet, lenient, depth + 1, count)?);
            }
            // Any of nothing: whoever is still building it wants to see rows.
            let all = !any || out.is_empty();
            return Ok(Some(if all { Self::All(out) } else { Self::Any(out) }));
        }
        if let Some(part) = value.get("not") {
            let part = Self::part(part, sheet, lenient, depth + 1, count)?;
            return Ok(part.map(|p| Self::Not(Box::new(p))));
        }
        match Self::test(value, sheet) {
            Ok(test) => Ok(Some(test)),
            Err(_) if lenient => Ok(None),
            Err(why) => Err(why),
        }
    }

    fn test(value: &Value, sheet: &Sheet) -> Result<Self> {
        let name = value["field"].as_str();
        let name = name.ok_or_else(|| wrong("needs all, any, not, or a field"))?;
        let at = sheet.find(name)?;
        let field = &sheet.fields[at];
        let is = value["is"].as_str().unwrap_or("is");
        let given = &value["value"];
        let bad = |why: String| Error::bad_input(name, why);
        let known = |all: &[&str]| all.contains(&is);
        match is {
            "empty" => return Ok(Self::Test(at, Want::Empty)),
            "filled" => return Ok(Self::not(Self::Test(at, Want::Empty))),
            _ => {}
        }
        let unknown = || bad(format!("{is} does not go with {}", field.name));
        let gives = sheet.gives[at];
        let test = if field.kind.chosen() || field.of_people() || gives == Gives::List {
            if !known(&["is", "is_not", "any_of", "none_of", "has", "has_not"]) {
                return Err(unknown());
            }
            let all = match given {
                Value::Array(all) => all.clone(),
                one => vec![one.clone()],
            };
            let ids = all.iter().map(|one| named(field, one, sheet).map_err(&bad));
            Self::Test(at, Want::AnyOf(ids.collect::<Result<_>>()?))
        } else {
            match gives {
                Gives::Yes => {
                    let yes = given.as_bool().or_else(|| given.as_str().and_then(yes));
                    let yes = yes.ok_or_else(|| bad("must be yes or no".into()))?;
                    let test = Self::Test(at, Want::Yes);
                    if yes { test } else { Self::not(test) }
                }
                Gives::Num => {
                    let read = given.as_f64().or_else(|| {
                        let (n, percent) = number(given.as_str()?, false)?;
                        Some(if percent { n / 100.0 } else { n })
                    });
                    let n = read.ok_or_else(|| bad("needs a number".into()))?;
                    let edge = |edge, n| Self::Test(at, Want::Numbers(vec![(edge, n)]));
                    match is {
                        "is" | "is_not" => Self::Test(at, Want::Number(n)),
                        "above" | "after" => edge(Edge::AtLeast, n.next_up()),
                        "at_least" => edge(Edge::AtLeast, n),
                        "below" | "before" => edge(Edge::Below, n),
                        "at_most" => edge(Edge::Below, n.next_up()),
                        _ => return Err(unknown()),
                    }
                }
                Gives::Day | Gives::Time => {
                    let found = dated(is, given, sheet).map_err(&bad)?;
                    Self::Test(at, Want::Dates(found.ok_or_else(unknown)?))
                }
                _ => {
                    let text = match given {
                        Value::String(text) => text.trim().to_owned(),
                        Value::Number(_) | Value::Bool(_) => given.to_string(),
                        _ => return Err(bad("needs a text".into())),
                    };
                    match is {
                        "is" | "is_not" => Self::Test(at, Want::Text(text.to_lowercase())),
                        "has" | "has_not" => Self::Test(at, Want::Has(text.to_lowercase())),
                        _ => return Err(unknown()),
                    }
                }
            }
        };
        let opposite = ["is_not", "none_of", "has_not"].contains(&is);
        Ok(if opposite { Self::not(test) } else { test })
    }

    fn not(self) -> Self {
        match self {
            Self::Not(inside) => *inside,
            other => Self::Not(Box::new(other)),
        }
    }

    /// Takes out what the store can do, and leaves the rest.
    pub(crate) fn split(self, sheet: &Sheet) -> (Vec<nbk_driver::Test>, Option<Self>) {
        let Self::All(parts) = self else {
            return match self.asked(sheet) {
                Some(test) => (vec![test], None),
                None => (Vec::new(), Some(self)),
            };
        };
        let (mut tests, mut rest) = (Vec::new(), Vec::new());
        for part in parts {
            let (more, left) = part.split(sheet);
            tests.extend(more);
            rest.extend(left);
        }
        (tests, (!rest.is_empty()).then_some(Self::All(rest)))
    }

    /// The same as a question to the store, if it can answer exactly this.
    fn asked(&self, sheet: &Sheet) -> Option<nbk_driver::Test> {
        use nbk_driver::Test;
        let every = |parts: &[Self]| {
            parts
                .iter()
                .map(|p| p.asked(sheet))
                .collect::<Option<Vec<_>>>()
        };
        let (at, want) = match self {
            Self::All(parts) => return Some(Test::All { all: every(parts)? }),
            Self::Any(parts) => return Some(Test::Any { any: every(parts)? }),
            Self::Not(part) => {
                return Some(Test::None {
                    none: vec![part.asked(sheet)?],
                });
            }
            Self::Test(at, want) => (*at, want),
        };
        let field = &sheet.fields[at];
        if sheet.ready[at] != Ready::Stored {
            return None;
        }
        let key = field.key();
        let list = matches!(field.holds().first(), Some((_, Holds::Many(_))));
        Some(match want {
            Want::Empty => Test::only(key, Is::Missing, Value::Null),
            Want::Yes => Test::only(key, Is::Equal, true),
            Want::Number(n) => Test::only(key, Is::Equal, value::plain(*n)),
            Want::Numbers(all) => {
                let test = |(edge, n): &(Edge, f64)| Test::only(key, edge.test(), value::plain(*n));
                let all = all.iter().map(test).collect();
                Test::All { all }
            }
            Want::Dates(all) => {
                let timed = sheet.gives[at] == Gives::Time;
                let test = |(end, edge, when): &Bound| {
                    let end = *end && field.has_end();
                    let key = if end { field.end() } else { key.to_owned() };
                    Some(Test::only(
                        &key,
                        edge.test(),
                        when.stored(timed, &sheet.clock)?,
                    ))
                };
                let all = all.iter().map(test).collect::<Option<_>>()?;
                Test::All { all }
            }
            // The store knows small letters from A to Z only.
            Want::Has(text) if text.is_ascii() && field.kind.textual() => {
                Test::only(key, Is::Has, text.clone())
            }
            Want::AnyOf(ids) if list => {
                let test = |id: &String| Test::only(key, Is::Has, id.clone());
                Test::any(ids.iter().map(test).collect())
            }
            Want::AnyOf(ids) => Test::only(key, Is::OneOf, ids.clone()),
            _ => return None,
        })
    }

    /// Names of people it mentions, which have to be looked up first.
    pub(crate) fn names(value: &Value, sheet: &Sheet, out: &mut Vec<String>) {
        if let Some(name) = value["field"].as_str() {
            if sheet
                .find(name)
                .is_ok_and(|at| sheet.fields[at].of_people())
            {
                out.extend(value::texts(&value["value"]).unwrap_or_default());
            }
            return;
        }
        for part in ["all", "any"] {
            for one in value[part].as_array().into_iter().flatten() {
                Self::names(one, sheet, out);
            }
        }
        if let Some(part) = value.get("not") {
            Self::names(part, sheet, out);
        }
    }

    /// Every column it looks at.
    pub(crate) fn fields(&self, out: &mut Vec<usize>) {
        match self {
            Self::All(all) | Self::Any(all) => all.iter().for_each(|one| one.fields(out)),
            Self::Not(one) => one.fields(out),
            Self::Test(field, _) => out.push(*field),
        }
    }

    /// Whether a row passes.
    pub(crate) fn holds(&self, work: &Work, id: &str, row: &Fields) -> bool {
        match self {
            Self::All(all) => all.iter().all(|one| one.holds(work, id, row)),
            Self::Any(all) => all.iter().any(|one| one.holds(work, id, row)),
            Self::Not(one) => !one.holds(work, id, row),
            Self::Test(field, want) => {
                let found = work.value(id, row, *field);
                let clock = &work.sheet.clock;
                let end = || match want {
                    Want::Dates(_) if work.sheet.fields[*field].has_end() => {
                        stored_end(&work.sheet.fields[*field], row, &work.sheet.people)
                    }
                    _ => found.clone(),
                };
                want.holds(&found, end, clock)
            }
        }
    }
}

impl Edge {
    fn test(self) -> Is {
        match self {
            Self::AtLeast => Is::AtLeast,
            Self::Below => Is::Below,
        }
    }
    fn holds<T: PartialOrd>(self, found: T, bound: T) -> bool {
        match self {
            Self::AtLeast => found >= bound,
            Self::Below => found < bound,
        }
    }
}

impl When {
    fn stored(self, timed: bool, clock: &Clock) -> Option<Value> {
        Some(match (self, timed) {
            (Self::Day(day), false) => day.to_string().into(),
            (Self::Day(day), true) => clock.start(day)?.into(),
            (Self::Time(at), true) => at.into(),
            (Self::Time(at), false) => clock.day_of(at)?.to_string().into(),
        })
    }
}

impl Want {
    fn holds(&self, found: &Val, end: impl Fn() -> Val, clock: &Clock) -> bool {
        let id = |v: &Val, ids: &[String]| match v {
            Val::Text(id) | Val::Pick(id, _) => ids.contains(id),
            _ => false,
        };
        match (self, found) {
            (Self::Empty, found) => found.is_empty(),
            (Self::Yes, Val::Yes(yes)) => *yes,
            (Self::Number(n), Val::Num(found)) => found == n,
            (Self::Numbers(all), Val::Num(found)) => all.iter().all(|(e, n)| e.holds(found, n)),
            (Self::Text(text), found) => found.shown(clock).to_lowercase() == *text,
            (Self::Has(text), found) => found.shown(clock).to_lowercase().contains(text),
            (Self::AnyOf(ids), Val::List(all)) => all.iter().any(|one| id(one, ids)),
            (Self::AnyOf(ids), one) => id(one, ids),
            (Self::Dates(all), found) => all.iter().all(|(of_end, edge, bound)| {
                let found = if *of_end { end() } else { found.clone() };
                match (found, bound) {
                    (Val::Day(day), When::Day(bound)) => edge.holds(day, *bound),
                    (Val::Day(day), When::Time(bound)) => clock
                        .day_of(*bound)
                        .is_some_and(|bound| edge.holds(day, bound)),
                    (Val::Time(at), When::Time(bound)) => edge.holds(at, *bound),
                    (Val::Time(at), When::Day(bound)) => clock
                        .start(*bound)
                        .is_some_and(|bound| edge.holds(at, bound)),
                    _ => false,
                }
            }),
            _ => false,
        }
    }
}

/// The ID behind a choice, a person or a row in a filter.
fn named(field: &Field, value: &Value, sheet: &Sheet) -> std::result::Result<String, String> {
    let text = value.as_str().or_else(|| value["id"].as_str());
    let text = text.ok_or("needs a choice")?;
    if field.kind.chosen() {
        let found = field.choose(text);
        return found.map(|c| c.id.clone()).ok_or_else(|| {
            let names = field.options.iter().map(|o| o.name.as_str());
            crate::formula::unknown("choice", text, names)
        });
    }
    if field.of_people() {
        let found = sheet.people.find(text);
        return found.ok_or_else(|| format!("there is nobody called {text}"));
    }
    Ok(text.to_owned())
}

/// Reads a test on a date. "Before" is about when something ends, and "after"
/// about when it starts. "On" and "in" hold as soon as they touch.
fn dated(
    is: &str,
    given: &Value,
    sheet: &Sheet,
) -> std::result::Result<Option<Vec<Bound>>, String> {
    let clock = &sheet.clock;
    if is == "in" {
        let word = given.as_str().unwrap_or_default();
        let found = dates::period(word, clock.today());
        let (first, after) = found.ok_or(format!("{word} is not a week, a month or a year"))?;
        let touches = [
            (false, Edge::Below, When::Day(after)),
            (true, Edge::AtLeast, When::Day(first)),
        ];
        return Ok(Some(touches.into()));
    }
    let typed = match given {
        Value::String(text) => dates::read(text, clock, sheet.habit),
        other => other.as_i64().and_then(|at| {
            let (day, moment) = (clock.day_of(at)?, Some(at));
            Some(dates::Typed { day, moment })
        }),
    };
    let typed = typed.ok_or(format!(
        "{} is not a date",
        given.as_str().unwrap_or("that")
    ))?;
    let next = dates::add_days(typed.day, 1).ok_or("is too far away")?;
    // The day itself, or the moment if there is one.
    let from = typed.moment.map_or(When::Day(typed.day), When::Time);
    let past = typed
        .moment
        .map_or(When::Day(next), |at| When::Time(at.saturating_add(1)));
    Ok(Some(match is {
        "is" | "is_not" | "on" => vec![
            (false, Edge::Below, When::Day(next)),
            (true, Edge::AtLeast, When::Day(typed.day)),
        ],
        "before" | "below" => vec![(true, Edge::Below, from)],
        "at_most" => vec![(true, Edge::Below, past)],
        "after" | "above" => vec![(false, Edge::AtLeast, past)],
        "at_least" => vec![(false, Edge::AtLeast, from)],
        _ => return Ok(None),
    }))
}
