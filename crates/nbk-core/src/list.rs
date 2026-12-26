//! What the list of operations is made of.

use crate::op::Op;
use crate::{Error, Level, Result};
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One thing that can be done, as plain data. HTTP, MCP, the command line and
/// the TypeScript client are all made from the list of these,
/// [`OPERATIONS`](crate::OPERATIONS), so nothing can be missing from one of
/// them.
#[derive(Debug, Clone, Copy)]
pub struct Operation {
    /// Its permanent name, such as `get`.
    pub id: &'static str,
    /// What it does, for people and for AIs.
    pub about: &'static str,
    /// Whether it only looks.
    pub does: Does,
    /// What the caller needs.
    pub needs: Needs,
    /// What goes along next to the input or the answer.
    pub body: Body,
    /// Its input, described in place. Types that appear in it are collected.
    pub(crate) input: fn(&mut SchemaGenerator) -> Schema,
    /// Its answer, by name.
    pub(crate) answer: fn(&mut SchemaGenerator) -> Schema,
}

/// Whether an operation leaves anything behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    /// It only looks. Doing it twice is the same as doing it once.
    Looks,
    /// It has an effect. With a request ID it is safe to send again.
    Changes,
}

/// What a caller needs to use an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    /// To be signed in. The answer has only what they may see, and a change is
    /// checked for each thing it touches.
    SignIn,
    /// This level on the node it is about.
    Level(Level),
    /// The level that the action, message or record asks for in its manifest.
    /// Read at least.
    Action,
    /// Admin on the folder that the node is in, so that nobody lifts the limit
    /// of their own folder.
    Above,
    /// To be that avatar, or to look after it as long as nobody signs in to it.
    /// Whoever manages avatars may look.
    Account,
    /// Admin on the folder that all avatars are in.
    Users,
    /// Admin on the whole organization.
    Top,
}

/// What travels next to the input or the answer, because it can be large or
/// endless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    /// Nothing.
    None,
    /// Bytes from the caller, which may be left out.
    BytesIn,
    /// Bytes for the caller.
    BytesOut,
    /// One event after another, until the caller stops listening. The answer
    /// describes one of them.
    Events,
}

/// Describes what may be sent to us. Whatever can be left out is optional.
fn for_input() -> SchemaGenerator {
    SchemaSettings::draft2020_12().into_generator()
}

/// Describes what we send. Nothing is ever left out, so nothing is optional.
fn for_answers() -> SchemaGenerator {
    let settings = SchemaSettings::draft2020_12();
    settings.for_serialize().into_generator()
}

/// What is said about a field is written for people who read our code, too. A link into
/// it leads nowhere for anybody else, so only its words stay.
fn without_links(schema: &mut Value) {
    match schema {
        Value::Object(all) => {
            for (name, value) in all {
                match value {
                    Value::String(text) if name == "description" => *text = words_of(text),
                    value => without_links(value),
                }
            }
        }
        Value::Array(all) => all.iter_mut().for_each(without_links),
        _ => {}
    }
}

/// ``[`holds`](Query::holds)`` is `` `holds` ``, and so is ``[`holds`]``.
fn words_of(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find('[') {
        let (before, link) = rest.split_at(at);
        out.push_str(before);
        let Some(end) = link.find(']') else {
            rest = link;
            break;
        };
        let (words, after) = (&link[1..end], &link[end + 1..]);
        // Only what leads into our code. Everything else in brackets is what it says.
        let to = after.strip_prefix('(').and_then(|to| to.split_once(')'));
        let to = to.filter(|(to, _)| !to.is_empty() && !to.contains([' ', '/']));
        match to {
            Some((_, after)) => {
                out.push_str(words);
                rest = after;
            }
            None if words.starts_with('`') && words.ends_with('`') => {
                out.push_str(words);
                rest = after;
            }
            None => {
                out.push_str(&link[..=end]);
                rest = after;
            }
        }
    }
    out + rest
}

impl Operation {
    /// Finds an operation.
    pub fn find(id: &str) -> Option<&'static Self> {
        crate::OPERATIONS.iter().copied().find(|op| op.id == id)
    }

    /// The JSON Schema of its input, complete in itself. This is what an MCP
    /// tool needs.
    pub fn input_schema(&self) -> Value {
        let mut generator = for_input();
        let mut schema = (self.input)(&mut generator);
        let parts = generator.take_definitions(true);
        if !parts.is_empty() {
            schema.insert("$defs".into(), Value::Object(parts));
        }
        let mut schema = schema.into();
        without_links(&mut schema);
        schema
    }
}

/// The whole list in one piece of JSON, with every type once under `$defs`. The
/// TypeScript client is generated from this.
///
/// A type that is both sent and answered is described the way it is answered,
/// with every field there. That is also a valid way to send it.
pub fn catalog() -> Value {
    let (mut inputs, mut answers) = (for_input(), for_answers());
    let operations: Vec<Value> = crate::OPERATIONS
        .iter()
        .map(|op| {
            json!({
                "id": op.id,
                "about": op.about,
                "does": op.does,
                "needs": op.needs,
                "body": op.body,
                "input": (op.input)(&mut inputs),
                "answer": (op.answer)(&mut answers),
            })
        })
        .collect();
    let error = answers.subschema_for::<Error>();
    let mut types = inputs.take_definitions(true);
    types.extend(answers.take_definitions(true));
    let mut all = json!({
        "operations": operations,
        "error": error,
        "$defs": types,
    });
    without_links(&mut all);
    all
}

/// Something a caller sends: an operation, and an ID to recognize it by if it is
/// sent again.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// What to do.
    pub op: Op,
    /// If a request with the same ID was done before, nothing is done and the
    /// first answer is given again. Without one, sending something twice does it
    /// twice.
    pub id: Option<String>,
}

impl From<Op> for Request {
    fn from(op: Op) -> Self {
        Self { op, id: None }
    }
}

impl Request {
    /// Reads `{"op": "get", "ref": "node:k29x"}`. `request` can hold the ID.
    /// Everything else is the input.
    pub fn from_json(sent: Value) -> Result<Self> {
        let Value::Object(mut input) = sent else {
            return Err(Error::bad_input("op", "send named values, such as op"));
        };
        let mut text = |field: &str| match input.remove(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(Error::bad_input(field, "must be text")),
        };
        let id = text("request")?;
        let op = text("op")?.ok_or_else(|| Error::bad_input("op", "is required"))?;
        let op = Op::parse(&op, Value::Object(input))?;
        Ok(Self { op, id })
    }
}

/// Reads the input of an operation. An AI gets this wrong now and then, and
/// tries again with what it is told, so the answer names the field.
pub(crate) fn read_input<T: DeserializeOwned>(input: Value) -> Result<T> {
    let input = match input {
        Value::Null => json!({}),
        input => input,
    };
    serde_path_to_error::deserialize(input).map_err(|e| {
        let path = e.path().to_string();
        let why = e.into_inner().to_string();
        // Serde says these two about the thing around the field.
        for (start, says) in [
            ("missing field `", "is required"),
            ("unknown field `", "there is no such field"),
        ] {
            let Some((field, rest)) = why
                .strip_prefix(start)
                .and_then(|rest| rest.split_once('`'))
            else {
                continue;
            };
            let field = match path.as_str() {
                "." | "?" => field.to_owned(),
                // The field that is not known is on the path already.
                path if path.split('.').next_back() == Some(field) => path.to_owned(),
                path => format!("{path}.{field}"),
            };
            return Error::bad_input(field, format!("{says}{rest}"));
        }
        let field = if path == "." { "input".into() } else { path };
        Error::bad_input(field, why)
    })
}
