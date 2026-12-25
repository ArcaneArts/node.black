use crate::{Record, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Which records to fetch, in what order.
///
/// Every store answers a query the way [`holds`](Query::holds) and
/// [`order`](Query::order) say, however it gets there. A test on, or a sort by,
/// an indexed field is fast. Anything else looks at every record of the type.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Query {
    /// The type of record.
    pub kind: String,
    /// All of these must hold.
    pub only: Vec<Test>,
    /// Sorted by the first, then the next, and by ID in the end.
    pub sort: Vec<Sort>,
    /// Skip everything up to and including this place. For the next page, use
    /// the [`place`](Query::place) of the last record on this one.
    pub after: Option<Place>,
    /// How many at most.
    pub limit: usize,
}

/// Something that holds for a record or not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Test {
    /// A test on one field.
    Only(Only),
    /// All of these hold. Always does if there are none.
    All {
        /// The tests.
        all: Vec<Test>,
    },
    /// At least one of these holds. Never does if there are none.
    Any {
        /// The tests.
        any: Vec<Test>,
    },
    /// None of these holds.
    None {
        /// The tests.
        none: Vec<Test>,
    },
}

/// The name to test or sort by a record's ID instead of a field.
pub const ID: &str = "@id";

/// One test on a field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Only {
    /// The field, or `@id` for the ID of the record.
    pub field: String,
    /// How to compare.
    pub is: Is,
    /// What to compare with. Not used by `missing` and `there`.
    #[serde(default)]
    pub value: Value,
}

/// How a field is compared with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    /// The same. Text has to match exactly.
    Equal,
    /// Not the same, or not there.
    Not,
    /// One of the values in a list.
    OneOf,
    /// Less than a number or time, or before a text. Never holds for a field
    /// that is missing or holds something else.
    Below,
    /// This much or more. As picky as `below`.
    AtLeast,
    /// A text that has this text in it, in any letter case of A to Z. Or a list
    /// that has this value in it.
    Has,
    /// There is no value.
    Missing,
    /// There is a value.
    There,
}

/// One field to sort by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sort {
    /// The field.
    pub field: String,
    /// Highest or newest first. What has no value comes last then.
    #[serde(default)]
    pub down: bool,
    /// What has no value comes last, also when sorting upward. Otherwise it
    /// comes first there.
    #[serde(default)]
    pub empty_last: bool,
}

/// Where a record stood in sorted results. It stays valid when that record is
/// changed or removed, so reading page by page never starts over, and never
/// skips or repeats a record that stayed where it was.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Place {
    /// The values of the fields the results are sorted by.
    pub values: Vec<Value>,
    /// The record's ID.
    pub id: String,
}

/// How many records have one value, and what some of their numbers add up to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Tally {
    /// The value they share. Null for those without one, and for everything
    /// together when nothing was asked to group by.
    pub value: Value,
    /// How many there are.
    pub count: u64,
    /// The sums, in the order they were asked for. Anything that is not a
    /// number counts as nothing.
    pub sums: Vec<f64>,
}

impl Tally {
    /// Puts them in the order everybody gives them in: by value.
    pub fn sort(all: &mut [Self]) {
        all.sort_by(|a, b| {
            let exact = || a.value.to_string().cmp(&b.value.to_string());
            compare(&a.value, &b.value).then_with(exact)
        });
    }
}

impl Query {
    /// All records of a type, by ID.
    pub fn of(kind: &str, limit: usize) -> Self {
        Self {
            kind: kind.into(),
            limit,
            ..Self::default()
        }
    }
    /// Adds a test on a field.
    pub fn only(self, field: &str, is: Is, value: impl Into<Value>) -> Self {
        self.test(Test::only(field, is, value))
    }
    /// Adds any test.
    pub fn test(mut self, test: Test) -> Self {
        self.only.push(test);
        self
    }
    /// Adds a field to sort by, lowest first.
    pub fn up(mut self, field: &str) -> Self {
        self.sort.push(Sort {
            field: field.into(),
            down: false,
            empty_last: false,
        });
        self
    }
    /// Adds a field to sort by, highest first.
    pub fn down(mut self, field: &str) -> Self {
        self.sort.push(Sort {
            field: field.into(),
            down: true,
            empty_last: true,
        });
        self
    }
    /// Whatever has no value comes last for the field that was added last.
    pub fn empty_last(mut self) -> Self {
        if let Some(sort) = self.sort.last_mut() {
            sort.empty_last = true;
        }
        self
    }

    /// Where a record stands in the results of this query.
    pub fn place(&self, record: &Record) -> Place {
        let value = |s: &Sort| match s.field.as_str() {
            ID => record.id.clone().into(),
            field => record.fields.get(field).cloned().unwrap_or_default(),
        };
        Place {
            values: self.sort.iter().map(value).collect(),
            id: record.id.clone(),
        }
    }

    /// Which of two places comes first.
    pub fn order(&self, a: &Place, b: &Place) -> Ordering {
        let null = Value::Null;
        for (i, sort) in self.sort.iter().enumerate() {
            let (x, y) = (a.values.get(i), b.values.get(i));
            let (x, y) = (x.unwrap_or(&null), y.unwrap_or(&null));
            if x.is_null() != y.is_null() && sort.empty_last {
                return x.is_null().cmp(&y.is_null());
            }
            let found = compare(x, y);
            if found != Ordering::Equal {
                return if sort.down { found.reverse() } else { found };
            }
        }
        a.id.cmp(&b.id)
    }

    /// Whether a record is of the right type and passes every test.
    pub fn holds(&self, record: &Record) -> bool {
        record.kind == self.kind && self.only.iter().all(|one| one.holds(record))
    }
}

impl Test {
    /// A test on one field.
    pub fn only(field: &str, is: Is, value: impl Into<Value>) -> Self {
        Self::Only(Only {
            field: field.into(),
            is,
            value: value.into(),
        })
    }
    /// At least one of these.
    pub fn any(any: Vec<Test>) -> Self {
        Self::Any { any }
    }
    /// Whether it holds for a record.
    pub fn holds(&self, record: &Record) -> bool {
        match self {
            Self::Only(only) => only.holds(record),
            Self::All { all } => all.iter().all(|t| t.holds(record)),
            Self::Any { any } => any.iter().any(|t| t.holds(record)),
            Self::None { none } => !none.iter().any(|t| t.holds(record)),
        }
    }
}

impl Only {
    /// Whether a record passes this test.
    pub fn holds(&self, record: &Record) -> bool {
        let id = Value::from(record.id.as_str());
        let found = match self.field.as_str() {
            ID => Some(&id),
            field => record.fields.get(field).filter(|v| !v.is_null()),
        };
        let same = |v: &Value| compare_exact(v, &self.value);
        match self.is {
            Is::Missing => found.is_none(),
            Is::There => found.is_some(),
            Is::Equal => found.is_some_and(same),
            Is::Not => !found.is_some_and(same),
            Is::OneOf => found.is_some_and(|v| {
                let all = self.value.as_array();
                all.is_some_and(|all| all.iter().any(|one| compare_exact(v, one)))
            }),
            Is::Below => found.is_some_and(|v| {
                rank(v) == rank(&self.value) && compare(v, &self.value) == Ordering::Less
            }),
            Is::AtLeast => found.is_some_and(|v| {
                rank(v) == rank(&self.value) && compare(v, &self.value) != Ordering::Less
            }),
            Is::Has => match (found, &self.value) {
                (Some(Value::String(text)), Value::String(part)) => text
                    .to_ascii_lowercase()
                    .contains(&part.to_ascii_lowercase()),
                (Some(Value::Array(all)), _) => all.iter().any(same),
                _ => false,
            },
        }
    }
}

/// Nothing comes before numbers, and numbers before text. Yes and no are 1 and
/// 0. Lists and the like count as the text they are written as.
fn rank(value: &Value) -> u8 {
    match value {
        Value::Null => 0,
        Value::Bool(_) | Value::Number(_) => 1,
        _ => 2,
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Bool(yes) => f64::from(u8::from(*yes)),
        other => other.as_f64().unwrap_or_default(),
    }
}

fn text(value: &Value) -> String {
    let written = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    written.to_ascii_lowercase()
}

/// The order of two values when sorting. Text is compared without looking at
/// the letter case of A to Z.
fn compare(a: &Value, b: &Value) -> Ordering {
    match (rank(a), rank(b)) {
        (1, 1) => match (a.as_i64(), b.as_i64()) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => number(a).total_cmp(&number(b)),
        },
        (2, 2) => text(a).cmp(&text(b)),
        (x, y) => x.cmp(&y),
    }
}

/// Whether two values are the same. 1 and 1.0 are.
fn compare_exact(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(_), Value::Number(_)) => compare(a, b) == Ordering::Equal,
        _ => a == b,
    }
}
