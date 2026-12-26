//! Reading the input of an operation from an address, such as
//! `?ref=/projects&limit=10`. What each value has to become is in the
//! operation's schema, so nothing here knows any operation.

use nbk_core::{Error, OPERATIONS, Operation, Result};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// What the text in an address turns into.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Text,
    Bool,
    Number,
    List(Box<Shape>),
    /// Anything else is written as JSON.
    Json,
}

type Shapes = BTreeMap<String, Shape>;

static INPUTS: LazyLock<BTreeMap<&'static str, Shapes>> = LazyLock::new(|| {
    let all = OPERATIONS.iter();
    all.map(|op| (op.id, shapes(&op.input_schema()))).collect()
});

fn shapes(schema: &Value) -> Shapes {
    let fields = schema.get("properties").and_then(Value::as_object);
    let fields = fields.into_iter().flatten();
    fields
        .map(|(name, field)| (name.clone(), shape(field, schema, 0)))
        .collect()
}

fn shape(field: &Value, whole: &Value, depth: u8) -> Shape {
    // A type that contains itself is JSON.
    if depth > 8 {
        return Shape::Json;
    }
    let inner = |field| shape(field, whole, depth + 1);
    if let Some(name) = field.get("$ref").and_then(Value::as_str) {
        let found = name.strip_prefix("#/$defs/");
        let found = found.and_then(|name| whole.get("$defs")?.get(name));
        return found.map_or(Shape::Json, inner);
    }
    for several in ["anyOf", "oneOf"] {
        if let Some(all) = field.get(several).and_then(Value::as_array) {
            let null = |one: &&Value| one.get("type").and_then(Value::as_str) != Some("null");
            let mut all: Vec<Shape> = all.iter().filter(null).map(inner).collect();
            all.dedup();
            return match (all.pop(), all.is_empty()) {
                (Some(one), true) => one,
                _ => Shape::Json,
            };
        }
    }
    let types: Vec<&str> = match field.get("type") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).collect(),
        // `enum` and `const` need no type.
        _ if field.get("const").or(field.get("enum")).is_some() => vec!["string"],
        _ => Vec::new(),
    };
    let types: Vec<&str> = types.into_iter().filter(|t| *t != "null").collect();
    match types[..] {
        ["string"] => Shape::Text,
        ["boolean"] => Shape::Bool,
        ["integer" | "number"] => Shape::Number,
        ["array"] => {
            let one = field.get("items").map_or(Shape::Json, inner);
            Shape::List(Box::new(one))
        }
        _ => Shape::Json,
    }
}

fn read(name: &str, text: &str, shape: &Shape) -> Result<Value> {
    let wrong = |why: &str| Err(Error::bad_input(name, why));
    match shape {
        Shape::Text => Ok(text.into()),
        Shape::Bool => match text {
            "true" | "" => Ok(true.into()),
            "false" => Ok(false.into()),
            _ => wrong("must be true or false"),
        },
        Shape::Number => match serde_json::from_str(text) {
            Ok(Value::Number(number)) => Ok(Value::Number(number)),
            _ => wrong("must be a number"),
        },
        Shape::List(one) => read(name, text, one),
        Shape::Json => serde_json::from_str(text)
            .or_else(|e| wrong(&format!("must be JSON in an address: {e}"))),
    }
}

/// Whether an operation has input that it cannot do without.
pub fn needs_some(op: &Operation) -> bool {
    let schema = op.input_schema();
    let required = schema.get("required").and_then(Value::as_array);
    required.is_some_and(|all| !all.is_empty())
}

/// The input of an operation from names and values that somebody typed, such as
/// `ref=/projects limit=10`. A list repeats its name.
pub fn read_input(op: &Operation, pairs: &[(&str, &str)]) -> Result<Map<String, Value>> {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    from_query(op, &query.extend_pairs(pairs).finish())
}

/// The input of an operation from the part of an address after the `?`. Names
/// that nobody knows stay in, for the core to refuse by name.
pub(crate) fn from_query(op: &Operation, query: &str) -> Result<Map<String, Value>> {
    let shapes = INPUTS.get(op.id);
    let mut out = Map::new();
    for (name, text) in url::form_urlencoded::parse(query.as_bytes()) {
        let shape = shapes.and_then(|all| all.get(&*name));
        let shape = shape.unwrap_or(&Shape::Text);
        let value = read(&name, &text, shape)?;
        match (shape, out.get_mut(&*name)) {
            (Shape::List(_), Some(Value::Array(all))) => all.push(value),
            (Shape::List(_), _) => {
                out.insert(name.into_owned(), Value::Array(vec![value]));
            }
            (_, Some(_)) => return Err(Error::bad_input(name, "is there twice")),
            (_, None) => {
                out.insert(name.into_owned(), value);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(op: &str, query: &str) -> Result<Value> {
        let op = Operation::find(op).expect("there is such an operation");
        from_query(op, query).map(Value::Object)
    }

    #[test]
    fn values_get_the_type_the_operation_asks_for() {
        let got = parse("list", "ref=/projects%2Fa&limit=10").unwrap();
        assert_eq!(got, json!({"ref": "/projects/a", "limit": 10}));
        let got = parse("share", "ref=/a&user=sam&level=read&only_here=true").unwrap();
        let want = json!({"ref": "/a", "user": "sam", "level": "read", "only_here": true});
        assert_eq!(got, want);
        // A name that looks like a number stays a name.
        let got = parse("create", "in=/&name=2026&input={\"a\":1}").unwrap();
        assert_eq!(got, json!({"in": "/", "name": "2026", "input": {"a": 1}}));
    }

    #[test]
    fn a_list_is_the_same_name_several_times() {
        let got = parse("see_notices", "ids=a&ids=b").unwrap();
        assert_eq!(got, json!({"ids": ["a", "b"]}));
        let got = parse("see_notices", "ids=a").unwrap();
        assert_eq!(got, json!({"ids": ["a"]}));
        assert!(parse("list", "ref=/a&ref=/b").is_err());
    }

    #[test]
    fn what_does_not_fit_is_refused_by_name() {
        for (query, field) in [("ref=/&limit=ten", "limit"), ("ref=/&limit=[1]", "limit")] {
            match parse("list", query) {
                Err(Error::BadInput { field: found, .. }) => assert_eq!(found, field),
                other => panic!("{query} gave {other:?}"),
            }
        }
    }

    /// If a new operation has a field this cannot tell apart, it silently wants
    /// JSON. This says which ones do, so that somebody looks.
    #[test]
    fn only_these_fields_want_json() {
        let mut json = Vec::new();
        for (op, fields) in &*INPUTS {
            for (field, shape) in fields {
                let bare = matches!(shape, Shape::Json);
                let list = matches!(shape, Shape::List(one) if **one == Shape::Json);
                if bare || list {
                    json.push(format!("{op}.{field}"));
                }
            }
        }
        let want = [
            "arrive.place",
            "call.input",
            "call_all.calls",
            "comment.place",
            "create.input",
            "customize.color",
            "may_give.permits",
            "merge.changes",
            "query.query",
            "set_choices.values",
            "set_defaults.values",
            "set_quiet.hours",
            "set_settings.own",
            "signal.values",
            "signal_call.values",
            "start_job.env",
            "start_job.files",
            "start_job.secrets",
            "tally.query",
            "use_screen.acts",
        ];
        assert_eq!(json, want);
    }
}
