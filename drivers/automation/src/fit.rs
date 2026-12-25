//! Making a value fit where it goes, as far as that is certain: a number into a
//! text, one thing into a list, a moment into a day. Anything else stays as it is
//! and is refused by whoever gets it, in words about that field.

use crate::times::Clock;
use crate::value::plain;
use nbk_driver::*;

/// Makes the input of an action fit what it asks for.
pub(crate) fn input(defs: &[FieldDef], input: &mut Value, clock: &Clock) {
    let Value::Object(input) = input else { return };
    for def in defs {
        if let Some(value) = input.get_mut(&def.id) {
            let old = std::mem::take(value);
            *value = one(&def.holds, old, clock);
        }
    }
}

fn one(holds: &Holds, value: Value, clock: &Clock) -> Value {
    match (holds, value) {
        // Files that are looked up on the way.
        (_, Value::Object(all)) if all.contains_key("file") || all.contains_key("files") => {
            Value::Object(all)
        }
        (Holds::Any, value) => value,
        (_, Value::Null) => Value::Null,
        (Holds::Many(each), Value::Array(all)) => all
            .into_iter()
            .map(|value| one(each, value, clock))
            .collect(),
        (Holds::Many(each), value) => match plain(&value).is_empty() {
            true => json!([]),
            false => json!([one(each, value, clock)]),
        },
        (Holds::Text, value) => plain(&value).into(),
        // An empty text is no value for anything else.
        (_, Value::String(text)) if text.trim().is_empty() => Value::Null,
        (Holds::Number | Holds::Time, Value::String(text)) => {
            let text = text.trim();
            match (text.parse::<i64>(), text.parse::<f64>()) {
                (Ok(n), _) => n.into(),
                (_, Ok(n)) if n.is_finite() => json!(n),
                _ => text.into(),
            }
        }
        (Holds::Date, Value::Number(at)) => {
            let day = at.as_i64().and_then(|at| clock.date(at));
            day.map_or(Value::Number(at), Value::from)
        }
        (Holds::Bool, Value::String(text)) => match text.to_lowercase().as_str() {
            "yes" | "true" => true.into(),
            "no" | "false" => false.into(),
            _ => text.into(),
        },
        (Holds::User | Holds::Node | Holds::Blob | Holds::OneOf(_), Value::Array(all)) => {
            let first = all.into_iter().next().unwrap_or_default();
            one(holds, first, clock)
        }
        (Holds::Node, Value::Object(all)) => all.get("ref").cloned().unwrap_or_default(),
        (_, value) => value,
    }
}

/// Takes the files out of an input. Where one was, there is nothing until the core
/// has read it.
pub(crate) fn files(input: &mut Value) -> Result<Vec<FileAt>> {
    let mut out = Vec::new();
    take(input, String::new(), &mut out)?;
    Ok(out)
}

fn take(value: &mut Value, at: String, out: &mut Vec<FileAt>) -> Result<()> {
    match value {
        // Several at once, for a field that holds several.
        Value::Object(all) if all.len() == 1 && all.contains_key("files") => {
            let all = match all.remove("files").unwrap_or_default() {
                Value::Array(all) => all,
                Value::Null => vec![],
                one => vec![one],
            };
            *value = all
                .into_iter()
                .map(|file| json!({ "file": file }))
                .collect();
            take(value, at, out)
        }
        Value::Object(all) if all.len() == 1 && all.contains_key("file") => {
            let file = all.remove("file").unwrap_or_default();
            *value = Value::Null;
            let place = match &file {
                Value::String(at) => Some((at.clone(), None)),
                Value::Object(it) => {
                    let text = |name: &str| it.get(name).and_then(Value::as_str).map(str::to_owned);
                    text("ref").map(|at| (at, text("blob")))
                }
                _ => None,
            };
            let (from, blob) = place.ok_or_else(|| Error::bad_input("file", "there is none"))?;
            out.push(FileAt {
                at: from,
                blob,
                into: at,
            });
            Ok(())
        }
        Value::Object(all) => all.iter_mut().try_for_each(|(name, one)| {
            let name = name.replace('~', "~0").replace('/', "~1");
            take(one, format!("{at}/{name}"), out)
        }),
        Value::Array(all) => {
            let mut all = all.iter_mut().enumerate();
            all.try_for_each(|(n, one)| take(one, format!("{at}/{n}"), out))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_made_to_fit_if_that_is_certain() {
        let clock = Clock::new("Europe/Berlin").unwrap();
        let many = |holds: Holds| Holds::Many(Box::new(holds));
        for (holds, from, to) in [
            (Holds::Text, json!(12), json!("12")),
            (Holds::Text, json!(["a", "b"]), json!("a, b")),
            (Holds::Number, json!(" 12 "), json!(12)),
            (Holds::Number, json!("a dozen"), json!("a dozen")),
            (
                Holds::Date,
                json!(1_798_153_200_000_i64),
                json!("2026-12-25"),
            ),
            (Holds::Date, json!(""), json!(null)),
            (many(Holds::User), json!("dana"), json!(["dana"])),
            (many(Holds::Text), json!(null), json!(null)),
            (Holds::Node, json!({ "ref": "node:x" }), json!("node:x")),
            (Holds::Bool, json!("yes"), json!(true)),
            (Holds::Any, json!([1]), json!([1])),
        ] {
            assert_eq!(one(&holds, from.clone(), &clock), to, "{from}");
        }
    }

    #[test]
    fn files_are_taken_out_wherever_they_are() {
        let file = json!({ "ref": "node:mail/m1/a.pdf", "name": "a.pdf" });
        let mut input =
            json!({ "blob": { "file": file }, "input": { "x/y": [{ "file": "node:a" }] } });
        let files = files(&mut input).unwrap();
        assert_eq!(input, json!({ "blob": null, "input": { "x/y": [null] } }));
        let into: Vec<_> = files.iter().map(|file| file.into.as_str()).collect();
        assert_eq!(into, ["/blob", "/input/x~1y/0"]);
        for file in &files {
            assert!(input.pointer(&file.into).is_some(), "{}", file.into);
        }
        assert!(super::files(&mut json!({ "blob": { "file": null } })).is_err());

        let two = json!([{ "ref": "node:a" }, { "ref": "node:b", "blob": "c" }]);
        let mut input = json!({ "input": { "files": { "files": two }, "none": { "files": [] } } });
        let files = super::files(&mut input).unwrap();
        assert_eq!(
            input,
            json!({ "input": { "files": [null, null], "none": [] } })
        );
        assert_eq!((files.len(), files[1].into.as_str()), (2, "/input/files/1"));
    }
}
