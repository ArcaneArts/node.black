//! The combinations a job runs in.

use crate::expr::shown;
use serde_json::{Map, Value};

/// The most combinations of one job, the same as at GitHub.
pub const MOST: usize = 256;

type One = Map<String, Value>;

fn wrong(why: &str) -> String {
    format!("the matrix {why}")
}

fn objects(of: Option<&Value>, name: &str) -> Result<Vec<One>, String> {
    let all = match of {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Array(all)) => all,
        Some(_) => return Err(wrong(&format!("has `{name}`, which is a list"))),
    };
    let one = |one: &Value| match one {
        Value::Object(one) => Ok(one.clone()),
        _ => Err(wrong(&format!("has something in `{name}` without names"))),
    };
    all.iter().map(one).collect()
}

/// Some names, those first that stand in the file in this order.
fn sorted<'a>(names: impl Iterator<Item = &'a String>, order: &[String]) -> Vec<&'a String> {
    let mut names: Vec<_> = names.collect();
    names.sort_by_key(|name| {
        order
            .iter()
            .position(|one| one == *name)
            .unwrap_or(usize::MAX)
    });
    names
}

/// Every combination of a matrix that has no expressions in it any more. Without a
/// matrix that is one, with nothing in it. The names stand in the file in `order`.
pub fn combinations(of: &Value, order: &[String]) -> Result<Vec<One>, String> {
    let of = match of {
        Value::Null => return Ok(vec![One::new()]),
        Value::Object(of) => of,
        _ => return Err(wrong("has names, and a list for each")),
    };
    let mut all = vec![One::new()];
    let mut lists = 0;
    for name in sorted(of.keys(), order) {
        if name == "include" || name == "exclude" {
            continue;
        }
        let Value::Array(values) = &of[name] else {
            return Err(wrong(&format!("has {name}, which is no list")));
        };
        lists += 1;
        if all.len().saturating_mul(values.len()) > MOST * 16 {
            return Err(wrong("has far too many combinations"));
        }
        let with = |one: &One| {
            let one = one.clone();
            let next = values.iter().map(move |value| {
                let mut one = one.clone();
                one.insert(name.clone(), value.clone());
                one
            });
            next.collect::<Vec<_>>()
        };
        all = all.iter().flat_map(with).collect();
    }
    if lists == 0 {
        all.clear();
    }
    for out in objects(of.get("exclude"), "exclude")? {
        all.retain(|one| !out.iter().all(|(name, value)| one.get(name) == Some(value)));
    }
    // What was there first is never replaced by something included.
    let first = all.clone();
    for more in objects(of.get("include"), "include")? {
        let mut fitted = false;
        for (one, first) in all.iter_mut().zip(&first) {
            let fits =
                |(name, value): (&String, &Value)| first.get(name).is_none_or(|it| it == value);
            if more.iter().all(fits) {
                one.extend(more.clone());
                fitted = true;
            }
        }
        if !fitted {
            all.push(more);
        }
    }
    if all.len() > MOST {
        return Err(wrong(&format!(
            "has {} combinations, and {MOST} are the most",
            all.len()
        )));
    }
    Ok(all)
}

/// What people see next to the name of a job for a combination: `ubuntu, 20`.
pub fn called(one: &One, order: &[String]) -> String {
    fn leaves(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Array(all) => all.iter().for_each(|one| leaves(one, out)),
            Value::Object(all) => all.values().for_each(|one| leaves(one, out)),
            one => out.push(shown(one)),
        }
    }
    let mut out = Vec::new();
    for name in sorted(one.keys(), order) {
        leaves(&one[name], &mut out);
    }
    let whole = out.join(", ");
    match whole.char_indices().nth(100) {
        Some((end, _)) => format!("{}...", &whole[..end]),
        None => whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn all(of: Value) -> Value {
        let order = ["fruit", "animal", "os", "node"].map(str::to_owned);
        let all = combinations(&of, &order).unwrap();
        all.into_iter().map(Value::Object).collect()
    }

    #[test]
    fn the_example_from_the_manual() {
        let of = json!({
            "fruit": ["apple", "pear"],
            "animal": ["cat", "dog"],
            "include": [
                { "color": "green" },
                { "color": "pink", "animal": "cat" },
                { "fruit": "apple", "shape": "circle" },
                { "fruit": "banana" },
                { "fruit": "banana", "animal": "cat" },
            ],
        });
        let expected = json!([
            { "fruit": "apple", "animal": "cat", "color": "pink", "shape": "circle" },
            { "fruit": "apple", "animal": "dog", "color": "green", "shape": "circle" },
            { "fruit": "pear", "animal": "cat", "color": "pink" },
            { "fruit": "pear", "animal": "dog", "color": "green" },
            { "fruit": "banana" },
            { "fruit": "banana", "animal": "cat" },
        ]);
        assert_eq!(all(of), expected);
    }

    #[test]
    fn some_are_left_out() {
        let of = json!({
            "os": ["linux", "mac"], "node": [18, 20],
            "exclude": [{ "os": "mac", "node": 18 }],
        });
        assert_eq!(combinations(&of, &[]).unwrap().len(), 3);
        let only = json!({ "include": [{ "os": "linux" }, { "os": "mac" }] });
        assert_eq!(all(only), json!([{ "os": "linux" }, { "os": "mac" }]));
        assert_eq!(all(Value::Null), json!([{}]));
        assert_eq!(all(json!({ "os": [] })), json!([]));
    }

    #[test]
    fn a_matrix_cannot_be_enormous() {
        let list: Vec<_> = (0..100).collect();
        assert!(combinations(&json!({ "a": list, "b": list, "c": list }), &[]).is_err());
        assert!(combinations(&json!({ "a": list, "b": [1, 2, 3] }), &[]).is_err());
        assert!(combinations(&json!({ "a": 1 }), &[]).is_err());
        assert!(combinations(&json!("x"), &[]).is_err());
    }

    #[test]
    fn a_combination_has_a_name() {
        let one = json!({ "os": "linux", "with": { "a": 1, "b": [true] } });
        let Value::Object(one) = one else { panic!() };
        assert_eq!(called(&one, &[]), "linux, 1, true");
        // As in the file, and not by the alphabet.
        let order = ["with", "os"].map(str::to_owned);
        assert_eq!(called(&one, &order), "1, true, linux");
    }
}
