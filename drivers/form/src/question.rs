//! What a form can ask, and when it does.

use nbk_driver::*;
use serde::{Deserialize, Serialize};

/// The kinds of question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Type {
    Text,
    LongText,
    Number,
    Date,
    Time,
    YesNo,
    OneOf,
    SeveralOf,
    Files,
    Node,
}

impl Type {
    pub const ALL: [Self; 10] = [
        Self::Text,
        Self::LongText,
        Self::Number,
        Self::Date,
        Self::Time,
        Self::YesNo,
        Self::OneOf,
        Self::SeveralOf,
        Self::Files,
        Self::Node,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::LongText => "long_text",
            Self::Number => "number",
            Self::Date => "date",
            Self::Time => "time",
            Self::YesNo => "yes_no",
            Self::OneOf => "one_of",
            Self::SeveralOf => "several_of",
            Self::Files => "files",
            Self::Node => "node",
        }
    }

    fn chosen(self) -> bool {
        matches!(self, Self::OneOf | Self::SeveralOf)
    }
}

/// One thing to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    pub id: String,
    pub name: String,
}

/// How an earlier answer is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Test {
    Is,
    IsNot,
    /// For several of a list.
    Has,
    Above,
    Below,
    Filled,
    Empty,
}

/// What has to be so of an earlier answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct If {
    /// The ID of that question.
    pub question: String,
    pub is: Test,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub value: Value,
}

/// A question, the way it is shown, and kept with every answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Question {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub of: Type,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    #[serde(default)]
    pub must: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    /// The kind of node to choose. Any, if it is empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<If>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<If>,
}

/// The longest a question, its help or a choice can be, in characters.
const LONGEST: usize = 2_000;
const MOST_CHOICES: usize = 200;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

/// Whether nothing was answered.
pub(crate) fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    }
}

impl If {
    /// Whether it holds for what was answered so far. A question that was not
    /// asked has no answer.
    pub fn holds(&self, answers: &Fields) -> bool {
        let value = answers.get(&self.question).unwrap_or(&Value::Null);
        let compared = || {
            let number = |v: &Value| v.as_f64();
            match (number(value), number(&self.value)) {
                (Some(a), Some(b)) => a.partial_cmp(&b),
                // Days are written so that the later one comes later.
                _ => Some(value.as_str()?.cmp(self.value.as_str()?)),
            }
        };
        let same = || match (value, &self.value) {
            (Value::String(a), Value::String(b)) => {
                a.trim().to_lowercase() == b.trim().to_lowercase()
            }
            (Value::Number(_), Value::Number(_)) => compared().is_some_and(|o| o.is_eq()),
            // Nobody has to say no to a yes or no.
            (Value::Null, Value::Bool(false)) => true,
            (a, b) => a == b,
        };
        match self.is {
            Test::Is => same(),
            Test::IsNot => !same(),
            Test::Has => value
                .as_array()
                .is_some_and(|all| all.contains(&self.value)),
            Test::Above => compared().is_some_and(|o| o.is_gt()),
            Test::Below => compared().is_some_and(|o| o.is_lt()),
            Test::Filled => !is_empty(value),
            Test::Empty => is_empty(value),
        }
    }
}

impl Question {
    pub fn read(record: &Record) -> Result<Self> {
        let mut all = record.fields.clone();
        all.remove("pos");
        all.insert("id".into(), record.id.clone().into());
        serde_json::from_value(Value::Object(all))
            .map_err(|e| wrong("question", format!("does not make sense: {e}")))
    }

    /// Whether it is asked at all, going by the answers before it.
    pub fn is_asked(&self, answers: &Fields) -> bool {
        self.show.as_ref().is_none_or(|when| when.holds(answers))
    }

    /// Whether it has to be answered.
    pub fn is_needed(&self, answers: &Fields) -> bool {
        self.must || self.need.as_ref().is_some_and(|when| when.holds(answers))
    }

    /// The name of a choice, for people.
    pub fn choice(&self, id: &str) -> String {
        let found = self.options.iter().find(|one| one.id == id);
        found.map_or_else(|| id.to_owned(), |one| one.name.clone())
    }

    /// Everything that can be wrong with it alone.
    pub fn check(&self) -> Result<()> {
        if self.label.trim().is_empty() {
            return Err(wrong("label", "has to ask something"));
        }
        let texts = [
            ("label", &self.label),
            ("help", &self.help),
            ("kind", &self.kind),
        ];
        let choices = self.options.iter().map(|one| ("options", &one.name));
        for (field, text) in texts.into_iter().chain(choices) {
            if text.chars().count() > LONGEST {
                return Err(wrong(field, format!("has more than {LONGEST} characters")));
            }
            if text.chars().any(|c| c.is_control() && c != '\n') {
                return Err(wrong(field, "has invisible characters in it"));
            }
        }
        if self.of.chosen() {
            if self.options.is_empty() {
                return Err(wrong("options", "needs at least one choice"));
            }
            if self.options.len() > MOST_CHOICES {
                return Err(wrong(
                    "options",
                    format!("has more than {MOST_CHOICES} choices"),
                ));
            }
            let mut seen = std::collections::BTreeSet::new();
            for one in &self.options {
                if one.name.trim().is_empty() {
                    return Err(wrong("options", "has a choice without a name"));
                }
                if one.id.is_empty() || !seen.insert(&one.id) {
                    return Err(wrong("options", "has the same choice twice"));
                }
            }
        }
        Ok(())
    }

    /// Whether a condition on this question makes sense.
    fn check_test(&self, field: &str, when: &If) -> Result<()> {
        let fits = match when.is {
            Test::Filled | Test::Empty => return Ok(()),
            Test::Is | Test::IsNot => match self.of {
                Type::YesNo => when.value.is_boolean(),
                Type::OneOf => self.has_choice(&when.value),
                Type::Number | Type::Time => when.value.is_number(),
                Type::Text | Type::Date => when.value.is_string(),
                Type::LongText | Type::SeveralOf | Type::Files | Type::Node => false,
            },
            Test::Has => self.of == Type::SeveralOf && self.has_choice(&when.value),
            Test::Above | Test::Below => match self.of {
                Type::Number | Type::Time => when.value.is_number(),
                Type::Date => when.value.is_string(),
                _ => false,
            },
        };
        match fits {
            true => Ok(()),
            false => {
                let why = format!("cannot look at “{}” like that", self.label);
                Err(wrong(field, why))
            }
        }
    }

    fn has_choice(&self, value: &Value) -> bool {
        self.options
            .iter()
            .any(|one| Some(one.id.as_str()) == value.as_str())
    }
}

/// Everything that can be wrong with all of them together, in their order.
pub(crate) fn check_all(all: &[Question]) -> Result<()> {
    for (at, question) in all.iter().enumerate() {
        for (field, when) in [("show", &question.show), ("need", &question.need)] {
            let Some(when) = when else { continue };
            let earlier = all[..at].iter().find(|one| one.id == when.question);
            let Some(earlier) = earlier else {
                let name = all.iter().find(|one| one.id == when.question);
                let why = match name {
                    Some(name) => format!(
                        "“{}” depends on “{}”, so it has to come after it",
                        question.label, name.label
                    ),
                    None => format!(
                        "“{}” depends on a question that is not there",
                        question.label
                    ),
                };
                return Err(wrong(field, why));
            };
            earlier.check_test(field, when)?;
        }
    }
    Ok(())
}

/// What people gave as choices. A name is enough, and one that is known already
/// stays the choice it was.
pub(crate) fn choices(
    given: &Value,
    before: &[Choice],
    new_id: impl Fn() -> String,
) -> Result<Vec<Choice>> {
    let all = given
        .as_array()
        .ok_or_else(|| wrong("options", "has to be a list"))?;
    let known = |name: &str| before.iter().find(|one| one.name == name).cloned();
    let one = |value: &Value| {
        if let Some(name) = value.as_str() {
            let name = name.trim();
            let fresh = || Choice {
                id: new_id(),
                name: name.into(),
            };
            return Ok(known(name).unwrap_or_else(fresh));
        }
        let name = value["name"]
            .as_str()
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        match value["id"].as_str() {
            Some(id) => Ok(Choice {
                id: id.into(),
                name,
            }),
            None if value.is_object() => {
                Ok(known(&name).unwrap_or_else(|| Choice { id: new_id(), name }))
            }
            None => Err(wrong("options", "has to be names")),
        }
    };
    all.iter().map(one).collect()
}
