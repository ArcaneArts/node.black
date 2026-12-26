use nbk_core::{Error, Needs, OPERATIONS, Op, Operation, Request, catalog, op};
use nbk_driver::{Fields, Level, Value, json};
use std::collections::BTreeSet;

/// The smallest input a description allows. Whoever reads the description, such
/// as an AI, would send something like it.
fn smallest(schema: &Value, defs: &Value) -> Value {
    if let Some(name) = schema["$ref"].as_str() {
        return smallest(&defs[name.strip_prefix("#/$defs/").unwrap()], defs);
    }
    if let Some(fixed) = schema.get("const") {
        return fixed.clone();
    }
    if let Some(first) = schema["enum"].get(0).or_else(|| schema["examples"].get(0)) {
        return first.clone();
    }
    for either in ["oneOf", "anyOf"] {
        if let Some(first) = schema[either].get(0) {
            return smallest(first, defs);
        }
    }
    let kind = schema["type"]
        .as_str()
        .or_else(|| schema["type"][0].as_str());
    match kind {
        Some("object") => {
            let required = schema["required"].as_array().cloned().unwrap_or_default();
            let fields = required.iter().filter_map(Value::as_str);
            let fill = |field: &str| smallest(&schema["properties"][field], defs);
            fields
                .map(|field| (field.to_owned(), fill(field)))
                .collect::<Fields>()
                .into()
        }
        Some("array") => json!([]),
        Some("string") => "sam".into(),
        Some("integer" | "number") => 1.into(),
        Some("boolean") => true.into(),
        _ => Value::Null,
    }
}

fn example(op: &Operation) -> Op {
    let schema = op.input_schema();
    let input = smallest(&schema, &schema["$defs"]);
    Op::parse(op.id, input.clone())
        .unwrap_or_else(|e| panic!("{} does not take what it describes, {input}: {e}", op.id))
}

/// Every name that is referred to, anywhere in a document.
fn referred(it: &Value, out: &mut BTreeSet<String>) {
    match it {
        Value::Object(fields) => {
            if let Some(Value::String(name)) = fields.get("$ref") {
                out.insert(name.trim_start_matches("#/$defs/").to_owned());
            }
            fields.values().for_each(|it| referred(it, out));
        }
        Value::Array(all) => all.iter().for_each(|it| referred(it, out)),
        _ => {}
    }
}

#[test]
fn the_list_is_in_order() {
    let mut seen = BTreeSet::new();
    for op in OPERATIONS {
        assert!(seen.insert(op.id), "{} is there twice", op.id);
        assert!(
            op.id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{}",
            op.id
        );
        assert!(
            op.about.ends_with('.') && !op.about.starts_with(' '),
            "{}: {:?}",
            op.id,
            op.about
        );
        assert_eq!(Operation::find(op.id).map(|found| found.id), Some(op.id));
    }
}

#[test]
fn every_operation_takes_what_it_describes() {
    for op in OPERATIONS {
        let it = example(op);
        assert_eq!(it.about().id, op.id);
        let again = Op::parse(op.id, it.input().unwrap()).unwrap();
        assert_eq!(again, it, "{} is different after being sent", op.id);
    }
}

/// A door asks for the level at the target. If there was none, nobody would be
/// asked for anything.
#[test]
fn an_operation_that_needs_a_level_says_where() {
    for op in OPERATIONS {
        let on_a_node = matches!(op.needs, Needs::Level(_) | Needs::Action | Needs::Above);
        assert_eq!(example(op).target().is_some(), on_a_node, "{}", op.id);
    }
}

#[test]
fn everything_in_the_catalog_is_explained() {
    let all = catalog();
    let mut names = BTreeSet::new();
    referred(&all, &mut names);
    assert!(names.contains("Entry") && names.contains("Kind") && names.contains("Error"));
    for name in &names {
        assert!(all["$defs"][name].is_object(), "{name} is not explained");
        // Two types with one name would come out as `Kind` and `Kind2`.
        assert!(
            !name.ends_with(|c: char| c.is_ascii_digit()),
            "{name} is there twice"
        );
    }
    assert_eq!(
        all["operations"].as_array().unwrap().len(),
        OPERATIONS.len()
    );
    for op in OPERATIONS {
        let alone = op.input_schema();
        let mut names = BTreeSet::new();
        referred(&alone, &mut names);
        for name in names {
            assert!(
                alone["$defs"][&name].is_object(),
                "{}: {name} is missing",
                op.id
            );
        }
    }
}

#[test]
fn a_mistake_names_the_field() {
    let wrong = |id: &str, input: Value| match Op::parse(id, input) {
        Err(Error::BadInput { field, why }) => (field, why),
        other => panic!("{other:?}"),
    };
    let (field, why) = wrong("get", json!({}));
    assert_eq!((field.as_str(), why.as_str()), ("ref", "is required"));
    let (field, why) = wrong("get", json!({ "ref": "/", "levl": 1 }));
    assert_eq!(field, "levl");
    assert!(why.starts_with("there is no such field"), "{why}");
    let (field, why) = wrong("get", json!({ "ref": "projects" }));
    assert_eq!(field, "ref");
    assert!(why.contains("starts with a slash"), "{why}");
    let (field, _) = wrong("query", json!({ "ref": "/", "query": { "kind": 1 } }));
    assert_eq!(field, "query.kind");
    let hours = json!({ "hours": [{ "days": ["monday"], "from": 1 }] });
    let (field, why) = wrong("set_quiet", hours);
    assert_eq!(
        (field.as_str(), why.as_str()),
        ("hours[0].to", "is required")
    );
    let input = json!({ "name": "x", "kind": "key", "level": "read", "only": ["/", "api"] });
    let (field, _) = wrong("connect", input);
    assert_eq!(field, "only[1]");
    let (field, _) = wrong("get", json!("/"));
    assert_eq!(field, "input");
    let unknown = Op::parse("destroy", json!({}));
    assert_eq!(unknown, Err(Error::not_found("operation destroy")));
}

#[test]
fn a_request_is_read_from_one_object() {
    let sent = json!({ "op": "share", "request": "r1", "ref": "/projects", "user": "sam", "level": "write" });
    let request = Request::from_json(sent).unwrap();
    assert_eq!(request.id.as_deref(), Some("r1"));
    let share = op::Share {
        r#ref: "/projects".parse().unwrap(),
        user: "sam".into(),
        level: Level::Write,
        only_here: false,
        until: None,
    };
    assert_eq!(request.op, share.into());
    for wrong in [
        json!([]),
        json!({ "ref": "/" }),
        json!({ "op": 1 }),
        json!({ "op": "me", "request": 1 }),
    ] {
        assert!(
            Request::from_json(wrong.clone()).is_err(),
            "{wrong} was taken"
        );
    }
}

/// An AI sees the description of a field and nothing around it.
#[test]
fn times_say_what_they_count() {
    for op in OPERATIONS {
        let schema = op.input_schema();
        let fields = schema["properties"].as_object().into_iter().flatten();
        for (name, field) in fields {
            let is_time = matches!(name.as_str(), "from" | "to" | "since" | "until" | "at")
                && field["format"] == "int64";
            let about = field["description"].as_str().unwrap_or_default();
            let says = about.replace('\n', " ").contains("milliseconds since 1970");
            assert_eq!(says, is_time, "{}.{name}: {about}", op.id);
        }
    }
}

/// They are written for people who read our code, too. A link in there leads
/// nowhere for anybody else.
#[test]
fn what_is_said_has_no_links_into_the_code() {
    for op in OPERATIONS {
        let schema = op.input_schema().to_string();
        assert!(!schema.contains("[`"), "{}: {schema}", op.id);
    }
    let all = catalog().to_string();
    assert!(!all.contains("[`") && !all.contains("](crate::"), "{all}");
    // What is said around it stays.
    assert!(all.contains("A moment, as `Time`."));
}

/// Nothing is left out of an answer, so clients need not check for it.
#[test]
fn every_field_of_an_answer_is_there() {
    let all = catalog();
    let entry = &all["$defs"]["Entry"];
    let fields = entry["properties"].as_object().unwrap().len();
    assert_eq!(entry["required"].as_array().unwrap().len(), fields);
}

#[test]
fn a_secret_is_not_printed() {
    let input = json!({ "ref": "/", "name": "password", "secret": "swordfish" });
    let op = Op::parse("set_secret", input).unwrap();
    assert!(!format!("{op:?}").contains("swordfish"));
    let Op::SetSecret(op::SetSecret { secret, .. }) = op else {
        panic!("another operation");
    };
    assert_eq!(secret.unwrap().reveal(), "swordfish");
}

/// A client reads one error list, whoever the error came from.
#[test]
fn errors_from_drivers_look_like_ours() {
    use nbk_driver::Error as Driver;
    for error in [
        Driver::not_found("x"),
        Driver::bad_input("a", "b"),
        Driver::NoAccess {
            needs: Level::Write,
        },
        Driver::Conflict { what: "x".into() },
        Driver::unsupported("x"),
        Driver::Unavailable { what: "x".into() },
        Driver::broken("x"),
    ] {
        let theirs = serde_json::to_value(&error).unwrap();
        let mut ours = serde_json::to_value(Error::from(error)).unwrap();
        if let Some(fields) = ours.as_object_mut() {
            fields.remove("current");
        }
        assert_eq!(ours, theirs);
    }
}
