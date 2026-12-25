//! The server has to make of two changes exactly what a browser makes of them.
//! `packages/editor/tools/live-cases.ts` writes down what CodeMirror does.

use nbk_live::{Change, Wrong, length};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    text: String,
    a: Change,
    b: Change,
    after: String,
    over: serde_json::Value,
    first: serde_json::Value,
    at: usize,
    before: usize,
    behind: usize,
}

/// A text, the same text later, and what the browser finds between them.
#[derive(Deserialize)]
struct Two {
    old: String,
    now: String,
    change: serde_json::Value,
}

#[derive(Deserialize)]
struct Cases {
    changes: Vec<Case>,
    texts: Vec<Two>,
}

fn all() -> Cases {
    serde_json::from_str(include_str!("cases.json")).unwrap()
}

fn cases() -> Vec<Case> {
    all().changes
}

#[test]
fn both_sides_find_the_same_difference() {
    for (i, Two { old, now, change }) in all().texts.iter().enumerate() {
        let ours = Change::between(old, now);
        assert_eq!(ours.apply(old).as_ref(), Ok(now), "case {i}");
        assert_eq!(
            &serde_json::to_value(ours).unwrap(),
            change,
            "case {i}: {old:?} {now:?}"
        );
    }
}

#[test]
fn a_change_does_what_it_does_in_the_browser() {
    for (i, case) in cases().iter().enumerate() {
        assert_eq!(case.a.apply(&case.text).unwrap(), case.after, "case {i}");
        assert_eq!(case.a.before(), length(&case.text), "case {i}");
        assert_eq!(case.a.after(), length(&case.after), "case {i}");
        assert_eq!(
            case.a.place(case.at, false),
            case.before,
            "before, case {i}"
        );
        assert_eq!(case.a.place(case.at, true), case.behind, "after, case {i}");
    }
}

#[test]
fn a_change_after_another_is_the_same_as_in_the_browser() {
    for (i, case) in cases().iter().enumerate() {
        let json = |change: Change| serde_json::to_value(change).unwrap();
        let over = case.a.over(&case.b, false).unwrap();
        let first = case.a.over(&case.b, true).unwrap();
        // Both ways round end in the same text.
        let one = over.apply(&case.b.apply(&case.text).unwrap()).unwrap();
        let other = case.b.over(&case.a, true).unwrap();
        let two = other.apply(&case.a.apply(&case.text).unwrap()).unwrap();
        assert_eq!(one, two, "case {i}");
        assert_eq!(json(over), case.over, "over, case {i}");
        assert_eq!(json(first), case.first, "first, case {i}");
    }
}

#[test]
fn a_change_for_another_text_is_refused() {
    let change = Change::replace(3, 1, 2, "x");
    assert_eq!(change.apply("ab"), Err(Wrong::Length));
    assert_eq!(change.apply("abcd"), Err(Wrong::Length));
    assert_eq!(
        Change::replace(3, 1, 2, "x").apply("a👍"),
        Err(Wrong::Letter)
    );
    assert!(change.over(&Change::replace(4, 0, 1, ""), false).is_err());
    assert!(serde_json::from_str::<Change>("[[1,2]]").is_err());
    assert!(serde_json::from_str::<Change>("[-1]").is_err());
    assert!(serde_json::from_str::<Change>("[[]]").is_err());
    assert!(serde_json::from_str::<Change>("[18446744073709551615, 1]").is_err());
}

#[test]
fn what_is_between_two_texts() {
    let cases = cases();
    for (one, two) in cases.iter().zip(&cases[1..]) {
        let change = Change::between(&one.text, &two.text);
        assert_eq!(change.apply(&one.text).unwrap(), two.text);
    }
    let json = |old, new| serde_json::to_string(&Change::between(old, new)).unwrap();
    assert_eq!(json("a\nb\nc\n", "a\nx\nb\nc\n"), r#"[2,[0,"x",""],4]"#);
    assert_eq!(
        json("the wind is strong", "the wind was strong"),
        r#"[9,[1,"wa"],8]"#
    );
    assert_eq!(json("one two three", "one three"), r#"[4,[4],5]"#);
    assert!(Change::between("same", "same").is_nothing());
    // Between words and not inside of them, though both would give the same text.
    assert_eq!(json("a <b><c>", "a <b><x><c>"), r#"[5,[0,"<x>"],3]"#);
    assert_eq!(json("<Kim><Sam>", "<Sam>"), "[[5],5]");
    assert_eq!(
        json("> ab<Sam>", "><Kim><Lee><Sam>"),
        r#"[[4,"><Kim><Lee>"],5]"#
    );
    // The brackets in the middle are the same by chance.
    assert_eq!(json("<ab><cd>", "<ef><gh>"), r#"[[8,"<ef><gh>"]]"#);
    assert_eq!(
        json("one\n\ntwo", "one\n\nnew\n\ntwo"),
        r#"[5,[0,"new","",""],3]"#
    );
}

#[test]
fn two_texts_with_nothing_in_common_do_not_take_long() {
    let lines = |word: &str| {
        (0..20_000)
            .map(|i| format!("{word} {i}\n"))
            .collect::<String>()
    };
    let (old, new) = (lines("a"), lines("b"));
    let start = std::time::Instant::now();
    let change = Change::between(&old, &new);
    assert_eq!(change.apply(&old).unwrap(), new);
    // It takes about a second. On a computer with hundreds of other programs that
    // want to run it took 40.
    assert!(
        start.elapsed().as_secs() < 200,
        "took {:?}",
        start.elapsed()
    );
}
