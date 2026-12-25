//! Making a value fit where it goes, as far as that is certain: a number into a
//! text, one thing into a list, a moment into a day. Anything else stays as it is
//! and is refused by whoever gets it, in words about that field.

use crate::times::Clock;
use crate::value::plain;
use nbk_driver::*;

/// Whether a step says that a file goes here. `written` is the step, and never what
/// was put into it: whatever arrives could look like that as well.
pub(crate) fn is_file(written: &Value) -> bool {
    let one = |all: &Fields| all.contains_key("file") || all.contains_key("files");
    written
        .as_object()
        .is_some_and(|all| all.len() == 1 && one(all))
}

/// Makes the input of an action fit what it asks for. `written` is what the step
/// says there.
pub(crate) fn input(defs: &[FieldDef], written: &Value, input: &mut Value, clock: &Clock) {
    let Value::Object(input) = input else { return };
    for def in defs.iter().filter(|def| !is_file(&written[&def.id])) {
        if let Some(value) = input.get_mut(&def.id) {
            let old = std::mem::take(value);
            *value = one(&def.holds, old, clock);
        }
    }
}

fn one(holds: &Holds, value: Value, clock: &Clock) -> Value {
    match (holds, value) {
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

/// Takes the files out of an input, wherever the step says that there is one. Where
/// one was, there is nothing until the core has read it.
pub(crate) fn files(written: &Value, input: &mut Value) -> Result<Vec<FileAt>> {
    let mut out = Vec::new();
    take(written, input, String::new(), &mut out)?;
    Ok(out)
}

fn take(written: &Value, value: &mut Value, at: String, out: &mut Vec<FileAt>) -> Result<()> {
    if is_file(written) {
        let mut given = value.take();
        if written.get("files").is_none() {
            out.push(file_at(&given["file"], at)?);
            return Ok(());
        }
        // Several at once, for a field that holds several.
        let all = match given["files"].take() {
            Value::Array(all) => all,
            Value::Null => vec![],
            one => vec![one],
        };
        *value = vec![Value::Null; all.len()].into();
        for (n, file) in all.iter().enumerate() {
            out.push(file_at(file, format!("{at}/{n}"))?);
        }
        return Ok(());
    }
    match (written, value) {
        (Value::Object(written), Value::Object(all)) => {
            all.iter_mut().try_for_each(|(name, one)| {
                let written = written.get(name).unwrap_or(&Value::Null);
                let name = name.replace('~', "~0").replace('/', "~1");
                take(written, one, format!("{at}/{name}"), out)
            })
        }
        // A list that is another one by now came from a value.
        (Value::Array(written), Value::Array(all)) if written.len() == all.len() => {
            let mut all = written.iter().zip(all).enumerate();
            all.try_for_each(|(n, (written, one))| take(written, one, format!("{at}/{n}"), out))
        }
        _ => Ok(()),
    }
}

fn file_at(file: &Value, into: String) -> Result<FileAt> {
    let place = match file {
        Value::String(at) => Some((at.clone(), None)),
        Value::Object(it) => {
            let text = |name: &str| it.get(name).and_then(Value::as_str).map(str::to_owned);
            text("ref").map(|at| (at, text("blob")))
        }
        _ => None,
    };
    let (at, blob) = place.ok_or_else(|| Error::bad_input("file", "there is none"))?;
    Ok(FileAt { at, blob, into })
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
    fn files_are_taken_out_where_the_step_says_so() {
        let file = json!({ "ref": "node:mail/m1/a.pdf", "name": "a.pdf" });
        let written =
            json!({ "blob": { "file": "{each}" }, "input": { "x/y": [{ "file": "node:a" }] } });
        let mut input =
            json!({ "blob": { "file": file }, "input": { "x/y": [{ "file": "node:a" }] } });
        let files = files(&written, &mut input).unwrap();
        assert_eq!(input, json!({ "blob": null, "input": { "x/y": [null] } }));
        let into: Vec<_> = files.iter().map(|file| file.into.as_str()).collect();
        assert_eq!(into, ["/blob", "/input/x~1y/0"]);
        for file in &files {
            assert!(input.pointer(&file.into).is_some(), "{}", file.into);
        }
        let none = json!({ "blob": { "file": null } });
        assert!(super::files(&none, &mut none.clone()).is_err());

        let two = json!([{ "ref": "node:a" }, { "ref": "node:b", "blob": "c" }]);
        let written =
            json!({ "input": { "files": { "files": "{x}" }, "none": { "files": "{y}" } } });
        let mut input = json!({ "input": { "files": { "files": two }, "none": { "files": [] } } });
        let files = super::files(&written, &mut input).unwrap();
        assert_eq!(
            input,
            json!({ "input": { "files": [null, null], "none": [] } })
        );
        assert_eq!((files.len(), files[1].into.as_str()), (2, "/input/files/1"));
    }
}
