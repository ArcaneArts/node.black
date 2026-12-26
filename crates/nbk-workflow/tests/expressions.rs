//! Expressions come to what they come to at GitHub.

use nbk_workflow::expr::{Scope, read, shown};
use serde_json::{Value, json};

struct Here;

impl Scope for Here {
    fn context(&self, name: &str) -> Option<Value> {
        Some(match name {
            "github" => json!({ "event_name": "push", "ref": "refs/heads/Main", "event": {
                "commits": [{ "id": 1, "tags": ["a", "b"] }, { "id": 2 }, { "id": 3, "tags": ["c"] }] } }),
            "matrix" => json!({ "node": 20, "os": "ubuntu-latest" }),
            "steps" => {
                json!({ "a-b": { "outputs": { "x": "1" }, "conclusion": "failure" }, "c": { "conclusion": "success" } })
            }
            "env" => json!({ "EMPTY": "", "ZERO": "0", "N": "10" }),
            _ => return None,
        })
    }
    fn status(&self, which: &str) -> Option<bool> {
        Some(which == "success")
    }
    fn hash_files(&self, all: &[String]) -> Option<Result<String, String>> {
        Some(Ok(all.join("+")))
    }
}

fn come_to(text: &str) -> Value {
    let read = read(text).unwrap_or_else(|e| panic!("{e}"));
    read.find(&Here)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
        .value
}

#[test]
fn they_come_to_the_same_as_at_github() {
    for (text, expected) in [
        ("1 + 0", None),
        ("github.event_name == 'PUSH'", Some(json!(true))),
        ("GitHub.Event_Name", Some(json!("push"))),
        ("github['event_name']", Some(json!("push"))),
        ("github.nothing.at.all", Some(json!(null))),
        ("github.event.commits[1].id", Some(json!(2))),
        ("github.event.commits.*.id", Some(json!([1, 2, 3]))),
        (
            "github.event.commits.*.tags",
            Some(json!([["a", "b"], ["c"]])),
        ),
        (
            "github.event.commits.*.tags.*",
            Some(json!(["a", "b", "c"])),
        ),
        ("steps.*.conclusion", Some(json!(["failure", "success"]))),
        ("contains(steps.*.conclusion, 'failure')", Some(json!(true))),
        ("steps.a-b.outputs.x", Some(json!("1"))),
        (
            "matrix.node >= 18 && matrix.os || 'none'",
            Some(json!("ubuntu-latest")),
        ),
        (
            "matrix.node < 18 && matrix.os || 'none'",
            Some(json!("none")),
        ),
        ("!env.EMPTY", Some(json!(true))),
        ("!env.ZERO", Some(json!(false))),
        ("env.N == 10", Some(json!(true))),
        ("env.N > '9'", Some(json!(false))),
        ("env.N > 9", Some(json!(true))),
        ("null == 0", Some(json!(true))),
        ("null == ''", Some(json!(true))),
        ("true == 1", Some(json!(true))),
        ("'a' < 1", Some(json!(false))),
        ("'it''s'", Some(json!("it's"))),
        ("0xff", Some(json!(255))),
        ("-2.5e1", Some(json!(-25))),
        ("format('{0}-{1}{{}}', 'a', 1.50)", Some(json!("a-1.5{}"))),
        ("join(github.event.commits.*.id, '/')", Some(json!("1/2/3"))),
        ("startsWith(github.ref, 'REFS/HEADS/')", Some(json!(true))),
        ("endsWith(github.ref, 'main')", Some(json!(true))),
        ("fromJSON('{\"a\":[1,2]}').a[1]", Some(json!(2))),
        (
            "toJSON(fromJSON('{\"b\":1,\"a\":null}'))",
            // At GitHub in the order they were written.
            Some(json!("{\n  \"a\": null,\n  \"b\": 1\n}")),
        ),
        ("hashFiles('a', 'b')", Some(json!("a+b"))),
        ("success() && !cancelled()", Some(json!(true))),
        (
            "case(false, 'a', matrix.node == 20, 'b', 'c')",
            Some(json!("b")),
        ),
        ("(1 == 1) == true", Some(json!(true))),
        ("contains('Hello', 'ELL')", Some(json!(true))),
        (
            "contains(fromJSON('[\"push\", \"x\"]'), github.event_name)",
            Some(json!(true)),
        ),
    ] {
        match expected {
            Some(expected) => assert_eq!(come_to(text), expected, "{text}"),
            None => assert!(read(text).is_err(), "{text}"),
        }
    }
}

#[test]
fn numbers_are_shown_the_way_people_write_them() {
    assert_eq!(shown(&json!(20)), "20");
    assert_eq!(shown(&json!(3.1)), "3.1");
    assert_eq!(shown(&json!(1e3)), "1000");
    assert_eq!(shown(&json!(null)), "");
    assert_eq!(shown(&json!([1])), "Array");
}

#[test]
fn what_is_no_expression_says_why() {
    for (text, why) in [
        ("a ==", "missing at its end"),
        ("'a", "no end"),
        ("\"a\"", "like this"),
        ("nope()", "no function"),
        ("contains('a')", "given 1"),
        ("a b", "left after its end"),
        ("a[1", "] is missing"),
        ("a & b", "means nothing"),
        ("", "missing"),
    ] {
        let said = read(text).unwrap_err();
        assert!(said.contains(why), "{text}: {said}");
    }
    assert!(read(&"(".repeat(100_000)).is_err());
    assert!(read(&"!".repeat(100_000)).is_err());
    let missing = read("secrets.X").unwrap().find(&Here).unwrap_err();
    assert!(missing.contains("secrets is not known"), "{missing}");
}
