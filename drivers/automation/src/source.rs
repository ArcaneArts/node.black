//! What started a run, as values for its steps.
//!
//! None of it is written down in the run. It is looked up when it is needed, as
//! whoever stands behind the automation. What a change did is in the history for
//! good, so it is the same each time, also after a restart.

use nbk_driver::*;

/// The most files that are looked at for one record.
const FILES: usize = 100;

/// A record in a node, as a ref. Characters that could end a word are written as
/// in a web address.
pub(crate) fn record_ref(node: &str, kind: &str, id: &str) -> String {
    let mut out = format!("{node}#");
    let plain = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c, '-' | '.' | '_' | '~' | '/' | '@' | '+' | '=' | ',')
    };
    for c in format!("{kind}/{id}").chars() {
        if plain(c) {
            out.push(c);
            continue;
        }
        let mut bytes = [0; 4];
        for byte in c.encode_utf8(&mut bytes).bytes() {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

/// Looks at something elsewhere. `None` if whoever this is for may not, or if it
/// is not there.
pub(crate) async fn look(
    cx: &Cx,
    op: &str,
    input: Value,
    with: Option<&str>,
) -> Result<Option<Value>> {
    let ran = cx
        .ask(Errand {
            op: op.into(),
            input: input.as_object().cloned().unwrap_or_default(),
            with: with.map(str::to_owned),
            ..Errand::default()
        })
        .await?;
    Ok(ran.refused.is_none().then_some(ran.answer))
}

/// What happened, as values.
pub(crate) async fn of_happening(cx: &Cx, it: &Happening) -> Result<Value> {
    let (record, before) = match &it.what {
        Done::Added { record } | Done::Removed { record } => (record, None),
        Done::Changed { record, before } => (record, Some(before)),
        _ => {
            let entry = look(cx, "get", json!({ "ref": it.node }), None).await?;
            let mut value = of_entry(&entry.unwrap_or_default());
            value.insert("ref".into(), it.node.as_str().into());
            value.insert("kind".into(), it.kind.as_str().into());
            return Ok(with_who(value, it));
        }
    };
    let mut value = of_record(&it.node, record);
    if let Some(before) = before {
        value.insert("before".into(), before.clone().into());
    }
    Ok(with_who(value, it))
}

fn with_who(mut value: Fields, it: &Happening) -> Value {
    value.insert("node".into(), it.node.as_str().into());
    value.insert("by".into(), json!(it.user));
    value.insert("happened".into(), it.at.into());
    Value::Object(value)
}

/// A record: its fields, and where it is.
pub(crate) fn of_record(node: &str, record: &Record) -> Fields {
    let mut value = record.fields.clone();
    value.insert(
        "ref".into(),
        record_ref(node, &record.kind, &record.id).into(),
    );
    value.insert("node".into(), node.into());
    value.insert("id".into(), record.id.as_str().into());
    value
}

fn of_entry(entry: &Value) -> Fields {
    let above = entry["above"].as_array().and_then(|above| above.last());
    let mut value = Fields::new();
    for (name, from) in [
        ("ref", &entry["ref"]),
        ("node", &entry["ref"]),
        ("name", &entry["name"]),
        ("kind", &entry["kind"]),
        ("bytes", &entry["bytes"]),
        ("folder", above.map_or(&Value::Null, |above| &above["ref"])),
    ] {
        value.insert(name.into(), from.clone());
    }
    value
}

/// Something somebody picked by hand. `None` if they cannot open it.
pub(crate) async fn of_item(cx: &Cx, item: &str, with: Option<&str>) -> Result<Option<Value>> {
    let Some((node, _)) = item.split_once('#') else {
        let entry = look(cx, "get", json!({ "ref": item }), with).await?;
        return Ok(entry.map(|entry| Value::Object(of_entry(&entry))));
    };
    let found = look(cx, "get_record", json!({ "ref": item }), with).await?;
    let record = found.and_then(|found| serde_json::from_value(found["record"].clone()).ok());
    Ok(record.map(|record: Record| {
        let mut value = of_record(node, &record);
        value.insert("ref".into(), item.into());
        Value::Object(value)
    }))
}

/// What a file below a record is really called. Its driver may list it with
/// something in front, so that two with one name can be told apart.
fn called<'a>(record: &'a Value, listed: &'a str) -> &'a str {
    let fields = record.as_object().into_iter().flat_map(|all| all.values());
    let names = fields.filter_map(Value::as_array).flatten();
    let names = names.filter_map(|one| one["name"].as_str());
    let same = names.filter(|name| !name.is_empty() && listed.ends_with(name));
    same.max_by_key(|name| name.len()).unwrap_or(listed)
}

/// The files that came with a record, whatever its driver calls them: what is
/// listed below it, as with a mail, or blobs in its fields. For a file, itself.
pub(crate) async fn attached(cx: &Cx, start: &Value, with: Option<&str>) -> Result<Value> {
    let at = start["ref"].as_str().unwrap_or_default();
    let Some((node, part)) = at.split_once('#') else {
        return Ok(match start["bytes"].is_null() {
            true => json!([]),
            false => json!([{ "ref": at, "name": start["name"] }]),
        });
    };
    let (kind, id) = part.split_once('/').unwrap_or_default();
    let below = json!({ "ref": format!("{node}/{id}"), "limit": FILES });
    let listed = look(cx, "list", below, with).await?;
    let mut out: Vec<Value> = listed
        .iter()
        .filter_map(|page| page["items"].as_array())
        .flatten()
        .filter(|one| one["holds_nodes"] != json!(true))
        .map(|one| {
            let name = called(start, one["name"].as_str().unwrap_or("file"));
            json!({ "ref": one["ref"], "name": name, "bytes": one["bytes"] })
        })
        .collect();
    if out.is_empty()
        && let Some(kind) = kind_at(cx, node, with)
            .await?
            .and_then(|it| it.record(kind).cloned())
    {
        for field in &kind.fields {
            let holds = |holds: &Holds| matches!(holds, Holds::Many(one) if **one == Holds::Blob);
            if field.holds != Holds::Blob && !holds(&field.holds) {
                continue;
            }
            let blobs = match &start[&field.id] {
                Value::Array(all) => all.clone(),
                Value::Null => vec![],
                one => vec![one.clone()],
            };
            for (n, blob) in blobs.iter().enumerate() {
                let name = ["attached", "names"].iter().find_map(|names| {
                    let name = &start[*names][n];
                    name["name"].as_str().or(name.as_str())
                });
                let name = name.map_or_else(|| format!("file {}", n + 1), str::to_owned);
                out.push(json!({ "ref": at, "blob": blob, "name": name }));
            }
        }
    }
    out.truncate(FILES);
    Ok(out.into())
}

/// The kind of a node, with the fields and actions it has right now.
pub(crate) async fn kind_at(cx: &Cx, node: &str, with: Option<&str>) -> Result<Option<Kind>> {
    let described = look(cx, "describe", json!({ "ref": node }), with).await?;
    Ok(described.and_then(|it| serde_json::from_value(it["kind"].clone()).ok()))
}
